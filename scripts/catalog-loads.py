#!/usr/bin/env python3
"""Does every model in the catalog load on an engine? For an engine update.

  python3 scripts/catalog-loads.py <llama-server> <out.tsv> [--part 1/8] [--only text]

The engine checks the name and the shape of every tensor from a file's first
part, before it reads a weight. So 64 MB of each file is fetched and stretched
to the full size with a hole, and "will this load?" is answered in seconds,
also for a model that fits no computer we have. What a model answers is not
looked at: the headless matrix does that, on real files.

A draft model loads beside its model, a picture part beside the first model
its name starts with, an embedding model in its own mode. Exit 1 when any
file does not load.
"""
import argparse
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

CATALOG = Path(__file__).resolve().parent.parent / "src" / "data" / "recommended-models.ts"
HEAD = 64 * 1024 * 1024
PORT = 8096
WAIT = 240  # seconds for one file's verdict
DONE = re.compile(
    rb"model loaded|error loading model|failed to load model|failed to create context"
    rb"|check_tensor_dims|unknown model architecture"
)


def catalog(text):
    """The catalog's files: (kind, file name, address, (draft type, its model))."""
    lines, out, in_draft, draft_type, last = text.split("\n"), [], False, None, None

    def name_near(i):
        for d in (1, -1, 2, -2, 3, -3, 4, -4):
            if 0 <= i + d < len(lines):
                m = re.search(r"filename:\s*'([^']+\.gguf)'", lines[i + d])
                if m:
                    return m.group(1)
        return None

    for i, line in enumerate(lines):
        if re.search(r"\bdraft:\s*\{", line):
            in_draft, draft_type = True, None
        m = re.search(r"type:\s*'(draft-[a-z0-9-]+)'", line)
        if m and in_draft:
            draft_type = m.group(1)
        m = re.search(r"'(https://huggingface\.co/[^']+\.gguf)'", line)
        if not (m and re.search(r"(downloadUrl|url)\s*:", line + lines[i - 1])):
            continue
        url = m.group(1)
        name = name_near(i) or url.rsplit("/", 1)[1]
        low = name.lower()
        if in_draft:
            out.append(("draft", name, url, (draft_type or "draft-mtp", last)))
            in_draft = False
        elif "mmproj" in low:
            out.append(("picture part", name, url, None))
        elif "embedding" in low or low.startswith("bge"):
            out.append(("embedding", name, url, None))
        else:
            out.append(("model", name, url, None))
            last = (name, url)
    return out


def checks(entries):
    """One check per file: (label, model address, draft address, draft type, picture part, embedding)."""
    models = [(n, u) for kind, n, u, _ in entries if kind == "model"]
    seen, out = set(), []
    for kind, name, url, extra in entries:
        if kind == "model":
            one = (f"model {name}", url, None, None, None, False)
        elif kind == "embedding":
            one = (f"embedding {name}", url, None, None, None, True)
        elif kind == "draft":
            draft_type, parent = extra
            one = (f"draft {name} + {parent[0]}", parent[1], url, draft_type, None, False)
        else:
            key = name.lower().split("-mmproj")[0]
            pair = next(((n, u) for n, u in models if n.lower().startswith(key)), None)
            one = (f"picture part {name} + {pair[0] if pair else '?'}", pair and pair[1], None, None, url, False)
        if one[0] not in seen:
            seen.add(one[0])
            out.append(one)
    return out


def sparse(url, out):
    """The first part of a file, stretched to its full size."""
    for attempt in range(4):
        try:
            ask = urllib.request.Request(url, headers={"Range": f"bytes=0-{HEAD - 1}", "User-Agent": "catalog-loads"})
            with urllib.request.urlopen(ask, timeout=120) as r:
                size = int(r.headers["Content-Range"].rsplit("/", 1)[1])
                with open(out, "wb") as f:
                    shutil.copyfileobj(r, f)
            os.truncate(out, size)
            return
        except Exception:  # noqa: BLE001 - asked again, then said
            if attempt == 3:
                raise
            time.sleep(10 * (attempt + 1))


def model_at(url, folder):
    """The model's file; every part of one that comes in parts."""
    m = re.search(r"-00001-of-(\d{5})\.gguf$", url)
    if not m:
        sparse(url, folder / "model.gguf")
        return folder / "model.gguf"
    for i in range(1, int(m.group(1)) + 1):
        sparse(url.replace("-00001-of-", f"-{i:05d}-of-"), folder / f"model-{i:05d}-of-{m.group(1)}.gguf")
    return folder / f"model-00001-of-{m.group(1)}.gguf"


def load(engine, check):
    _, url, draft, draft_type, picture, embedding = check
    if not url:
        return False, "no model in the catalog has this picture part's name"
    with tempfile.TemporaryDirectory(dir=os.environ.get("RUNNER_TEMP")) as tmp:
        folder = Path(tmp)
        args = [engine, "-m", str(model_at(url, folder)), "-ngl", "0", "--ctx-size", "256", "-np", "1",
                "--port", str(PORT), "--no-webui", "--fit", "off", "--no-warmup", "--no-repack"]
        if embedding:
            args += ["--embedding"]
        if draft:
            sparse(draft, folder / "draft.gguf")
            args += ["--spec-type", draft_type, "--spec-draft-model", str(folder / "draft.gguf")]
        if picture:
            sparse(picture, folder / "picture.gguf")
            args += ["--mmproj", str(folder / "picture.gguf"), "--no-mmproj-offload"]
        log = folder / "load.log"
        with open(log, "wb") as f:
            p = subprocess.Popen(args, stdout=f, stderr=subprocess.STDOUT, start_new_session=True)
        until = time.time() + WAIT
        while time.time() < until and p.poll() is None and not DONE.search(log.read_bytes()):
            time.sleep(0.5)
        ended = p.poll()
        if ended is None:
            os.killpg(p.pid, signal.SIGKILL)
            p.wait()
        said = log.read_bytes()
        if b"model loaded" in said:
            return True, "loads"
        # Every check of the file passed; only its memory did not fit here.
        if b"failed to create context" in said:
            return True, "loads (its context is larger than this computer's memory)"
        lines = [x.strip() for x in said.decode(errors="replace").split("\n") if x.strip()]
        why = [x for x in lines if re.search(r"error|failed|unknown|check_tensor", x, re.I)] or lines
        return False, f"{'no verdict in time' if ended is None and not why else 'does not load'} (exit {ended}): " + " / ".join(why[-4:])[:600]


def main():
    a = argparse.ArgumentParser()
    a.add_argument("engine")
    a.add_argument("out")
    a.add_argument("--part", default="1/1", help="this share of the list, such as 2/8")
    a.add_argument("--only", default="", help="only labels with this text in them")
    a.add_argument("--list", action="store_true", help="name the checks and stop")
    o = a.parse_args()
    part, of = (int(x) for x in o.part.split("/"))
    todo = [c for c in checks(catalog(CATALOG.read_text())) if o.only.lower() in c[0].lower()][part - 1::of]
    if o.list:
        print("\n".join(c[0] for c in todo))
        return 0
    bad = 0
    with open(o.out, "w") as f:
        for c in todo:
            try:
                ok, what = load(o.engine, c)
            except Exception as e:  # noqa: BLE001
                ok, what = False, f"not fetched: {e}"
            bad += not ok
            line = f"{'ok' if ok else 'NOT OK'}\t{c[0]}\t{what}"
            print(line, flush=True)
            f.write(line + "\n")
            f.flush()
    print(f"{len(todo)} checked, {bad} not ok")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
