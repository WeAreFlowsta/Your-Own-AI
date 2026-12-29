/**
 * The activity tray: one bottom-right card for every background job, on
 * every page (mounted in the root layout).
 *
 * Rows come from four places and stack in the order they started:
 *  - downloads: models, the CUDA engine and the Projects helper all report
 *    through `model-download-progress` / `-complete` / `-failed`;
 *  - document reading: `corpus-progress`, with the pieces inside the
 *    current document and a Stop;
 *  - card writing after an import: documentSummaries' progress listener;
 *  - notes: `announceActivity(...)` from any feature (the first model's
 *    "is ready" line, a vision download's outcome).
 * The vision download keeps its own retry/dismiss through its context, so
 * its row is drawn from there and the matching download rows are hidden.
 *
 * Finished rows linger briefly, then clear; an error stays until dismissed.
 * Past three rows the oldest fold behind a "+N more" line, and the card
 * scrolls inside itself on a short window.
 */
import { component$, useStore, useSignal, useVisibleTask$, $ } from "@builder.io/qwik";
import { useLocation, useNavigate } from "@builder.io/qwik-city";
import { useTurns } from "../contexts/TurnsContext";
import { abortTurn, answerPermission, engineHolder, isLive, pendingPermission, permissionSubject, requestOpen, type Turn } from "../utils/turns";
import { listen } from "@tauri-apps/api/event";
import { useVisionDownload } from "../contexts/VisionDownloadContext";
import { useAiData } from "../contexts/AiDataContext";
import { ActionIcon } from "./ActionIcon";
import { ACTIVITY_EVENT, labelForFile, formatBytes, homeForFile, type ActivityNote } from "../utils/activity";
import { firstModelInFlight, agentModelQueued } from "../utils/firstModel";
import type { CorpusProgress } from "../utils/corpus";
import type { DownloadProgress, DownloadComplete } from "../utils/modelManager";
import { machineStatus, runsWhen, waitNote } from "../utils/machine";

interface Row {
  id: string;
  kind: "download" | "read" | "cards" | "note";
  title: string;
  detail: string;
  percent: number | null;
  state: "running" | "done" | "error";
  stoppable: boolean;
  startedAt: number;
  /** The page that shows this work itself; the row is hidden there. */
  home?: string;
  /** One button: a backend command run when pressed. */
  action?: { label: string; command: string };
}

const LINGER_MS = 8000;

/** A row's text as drawn now. A plain call, so the text is read on every
 *  draw: a bare `{r.detail}` stayed bound to the row object it was first
 *  drawn with, and an update after another row came or went never showed
 *  (e2e tray-download). */
const drawn = (v: string | number | null | undefined): string => (v == null ? "" : String(v));
/** A finished turn's row ("X answered · Open") stays this long. */
const TURN_LINGER_MS = 60_000;
const SHOWN = 3;

export const ActivityTray = component$(() => {
  const store = useStore<{ rows: Row[] }>({ rows: [] });
  const expanded = useSignal(false);
  const loc = useLocation();
  // The tray never covers a page's own controls: a page with a bottom bar
  // (the chat composer) marks it `data-bottom-bar`, and the tray floats
  // above it by that bar's height. Measured while the tray is visible,
  // re-measured when the route or the rows change (the composer appears
  // only once a conversation has started).
  const bottomInset = useSignal(0);
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track, cleanup }) => {
    track(() => loc.url.pathname);
    track(() => store.rows.length);
    let ro: ResizeObserver | null = null;
    const measure = () => {
      const bar = document.querySelector<HTMLElement>("[data-bottom-bar]");
      const h = bar ? Math.ceil(bar.getBoundingClientRect().height) : 0;
      if (h !== bottomInset.value) bottomInset.value = h;
      if (bar && !ro && typeof ResizeObserver !== "undefined") {
        ro = new ResizeObserver(measure);
        ro.observe(bar);
      }
    };
    measure();
    const t = setInterval(measure, 1000);
    cleanup(() => {
      clearInterval(t);
      ro?.disconnect();
    });
  });
  const stopping = useSignal(false);
  const vision = useVisionDownload();
  const aiData = useAiData();
  // Turn rows: the replies running at the app root (ALWAYS_ON_AND_THREADS.md
  // step 2) - where an AI "returns" when you are not looking at its chat.
  const turnsState = useTurns();
  const nav = useNavigate();
  const dismissedTurns = useSignal<string[]>([]);
  // "Background work is still waiting": why it waits now, and the reason
  // the person closed the note for. It stays away while the reason is the
  // same (on battery in a cafe); a new reason says it again.
  const waitReason = useSignal("");
  const waitClosedFor = useSignal<string | null>(null);
  // Finished rows expire by time: a slow tick re-reads the clock.
  const tick = useSignal(0);
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ cleanup }) => {
    const t = setInterval(() => { tick.value++; }, 15_000);
    cleanup(() => clearInterval(t));
  });
  const openTurn = $(async (t: Turn) => {
    requestOpen(t);
    if (loc.url.pathname.replace(/\/$/, "") !== "/chat") await nav("/chat/");
  });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ cleanup }) => {
    const timers = new Map<string, ReturnType<typeof setTimeout>>();
    const upsert = (id: string, patch: Partial<Row> & Pick<Row, "kind" | "title">) => {
      const i = store.rows.findIndex((r) => r.id === id);
      if (i >= 0) {
        // A new list with a new object for this row, every time: once
        // another row had come or gone, an update made in place drew the
        // state but left the text as it was - "11% · 80 MB of 728 MB" next
        // to Dismiss after the CUDA engine had installed (Windows, 10-17;
        // e2e tray-download). Before that, swapping only the row object
        // left the bar moving and the text still (Windows, 0.7.2).
        store.rows = store.rows.map((r) => (r.id === id ? { ...r, ...patch } : r));
      } else {
        store.rows = [
          ...store.rows,
          { id, detail: "", percent: null, state: "running", stoppable: false, startedAt: Date.now(), ...patch },
        ];
      }
    };
    const remove = (id: string) => {
      store.rows = store.rows.filter((r) => r.id !== id);
      const t = timers.get(id);
      if (t) clearTimeout(t);
      timers.delete(id);
    };
    const linger = (id: string, ms: number) => {
      const t = timers.get(id);
      if (t) clearTimeout(t);
      if (ms > 0) timers.set(id, setTimeout(() => remove(id), ms));
    };

    const first = () => firstModelInFlight();
    // After an app update that brought a newer NVIDIA engine, the app
    // fetches it by itself: the row says what it is part of.
    let engineArriving = false;
    let engineZip = "";
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      const st = await invoke<{ arriving?: boolean; tag?: string }>("engine_status");
      engineArriving = !!st.arriving;
      engineZip = `llama-server-cuda-${(st.tag ?? "").replace(/^llama-/, "")}.zip`;
    } catch { /* not arriving */ }
    const downloadTitle = (filename: string) => {
      const f = first();
      if (engineArriving && filename.toLowerCase().startsWith("llama-server-cuda-")) return "Finishing the update: NVIDIA engine";
      if (f && f.filename === filename) return `Your first model: ${f.label}`;
      const q = agentModelQueued();
      return q && q.filename === filename ? `For agent work: ${q.label}` : labelForFile(filename);
    };

    // Already on its way when this page opened (the fetch starts with the
    // app, and its unpacking sends no progress): the row is there from the
    // start, and the events below carry it on.
    if (engineArriving && engineZip) {
      upsert(`dl:${engineZip}`, { kind: "download", home: homeForFile(engineZip), title: downloadTitle(engineZip), percent: null, state: "running", detail: "Downloading and installing..." });
    }

    const unProgress = await listen<DownloadProgress>("model-download-progress", (e) => {
      const p = e.payload;
      const f = first();
      const isFirst = !!f && f.filename === p.filename;
      upsert(`dl:${p.filename}`, {
        kind: "download",
        home: homeForFile(p.filename),
        title: downloadTitle(p.filename),
        percent: p.percent,
        state: "running",
        detail:
          (p.total ? `${p.percent}% · ${formatBytes(p.downloaded)} of ${formatBytes(p.total)}` : "Starting...") +
          (isFirst ? " · your AIs answer the moment it lands" : ""),
      });
    });
    const unComplete = await listen<DownloadComplete>("model-download-complete", (e) => {
      const id = `dl:${e.payload.filename}`;
      const f = first();
      // The first model's own finisher announces "is ready" once the model
      // is loaded and assigned; its download row simply goes.
      if (f && f.filename === e.payload.filename) {
        remove(id);
        return;
      }
      // The NVIDIA engine and the Projects helper are unpacked next
      // (engine-installed / build-install-done).
      const fl = e.payload.filename.toLowerCase();
      if (fl.startsWith("llama-server-cuda-") || fl.startsWith("your-own-ai-build-")) {
        upsert(id, { kind: "download", title: downloadTitle(e.payload.filename), percent: null, state: "running", detail: "Installing..." });
        return;
      }
      upsert(id, { kind: "download", title: downloadTitle(e.payload.filename), percent: 100, state: "done", detail: "Downloaded" });
      linger(id, LINGER_MS);
    });
    // The NVIDIA engine and the Projects helper are unpacked and put in use
    // after their download. The row says so, not "Downloaded" while the
    // page beside it says "Installing".
    const engineRow = () => store.rows.find((r) => r.id.startsWith("dl:llama-server-cuda-"))?.id;
    const helperRow = () => store.rows.find((r) => r.id.startsWith("dl:your-own-ai-build-"))?.id;
    const unHelperDone = await listen<{ updated?: boolean; ahead?: boolean }>("build-install-done", (e) => {
      const id = helperRow();
      if (!id) return;
      // Fetched ahead for an update that waits: nothing is in use yet.
      // Replaced by itself after an app update: said once, nothing to do.
      const detail = e.payload?.ahead ? "Ready for the update" : e.payload?.updated ? "Updated" : "Installed - open a project folder to use it";
      upsert(id, { kind: "download", title: "Projects helper", percent: 100, state: "done", detail });
      linger(id, LINGER_MS);
    });
    // A background fetch that did not finish is tried again later and says
    // nothing: its row goes.
    const unHelperPutOff = await listen("build-install-put-off", () => {
      const id = helperRow();
      if (id) remove(id);
    });
    const unHelperFailed = await listen<{ error?: string }>("build-install-failed", (e) => {
      const id = helperRow();
      if (!id) return;
      upsert(id, { kind: "download", title: "Projects helper", state: "error", detail: e.payload?.error ?? "The install did not finish" });
    });
    const unEngineArriving = await listen("engine-arriving", () => { engineArriving = true; });
    const unEnginePutOff = await listen("engine-install-put-off", () => {
      engineArriving = false;
      const id = engineRow();
      if (id) remove(id);
    });
    // An engine fetched ahead for an update that waits: its own row, by
    // name (this version's engine may be arriving beside it).
    const unEngineAhead = await listen<{ filename?: string }>("engine-fetched-ahead", (e) => {
      const id = `dl:${e.payload?.filename ?? ""}`;
      if (!store.rows.some((r) => r.id === id)) return;
      upsert(id, { kind: "download", title: "NVIDIA engine", percent: 100, state: "done", detail: "Ready for the update" });
      linger(id, LINGER_MS);
    });
    const unEngineDone = await listen<string>("engine-installed", (e) => {
      // This version's own engine, by the name of its download when that
      // row is there; else whichever engine row there is.
      const own = `dl:llama-server-cuda-${String(e.payload ?? "").replace(/^llama-/, "")}.zip`;
      const id = store.rows.some((r) => r.id === own) ? own : engineRow();
      const wasUpdate = engineArriving;
      engineArriving = false;
      if (!id) return;
      upsert(id, { kind: "download", title: wasUpdate ? "Finishing the update: NVIDIA engine" : "CUDA engine", percent: 100, state: "done", detail: wasUpdate ? "Done - your models use it now" : "Installed - your models use it now" });
      linger(id, LINGER_MS);
    });
    const unEngineFailed = await listen<string>("engine-install-failed", (e) => {
      const id = engineRow();
      if (!id) return;
      upsert(id, { kind: "download", title: "CUDA engine", state: "error", detail: e.payload });
    });
    // A background fetch that did not finish says nothing: its row goes.
    const unPutOff = await listen<{ filename: string }>("model-download-put-off", (e) => {
      remove(`dl:${e.payload.filename}`);
    });
    const unFailed = await listen<{ filename: string; error: string }>("model-download-failed", (e) => {
      const id = `dl:${e.payload.filename}`;
      upsert(id, { kind: "download", title: downloadTitle(e.payload.filename), state: "error", detail: e.payload.error });
    });

    const unCorpus = await listen<CorpusProgress>("corpus-progress", (e) => {
      const p = e.payload;
      const forAi = p.ai_id ? aiData.userDefinedAis.find((a) => a.id === p.ai_id)?.name : null;
      const readTitle = forAi ? `Reading documents for ${forAi}` : "Reading documents";
      if (p.phase === "done") {
        if (p.added > 0 || p.failed > 0) {
          const parts: string[] = [];
          if (p.added > 0) parts.push(`${p.added} document${p.added === 1 ? "" : "s"} in`);
          if (p.failed > 0) parts.push(`${p.failed} couldn't be read`);
          upsert("read", { kind: "read", home: "/memory", title: readTitle, state: "done", percent: 100, stoppable: false, detail: parts.join(" · ") });
          linger("read", LINGER_MS);
        } else {
          remove("read");
        }
        return;
      }
      const where = p.total > 1 ? `${p.done + 1} of ${p.total}: ` : "";
      const pieces =
        p.phase === "embedding" && p.pieces_total
          ? ` · ${(p.pieces_done ?? 0).toLocaleString()} of ${p.pieces_total.toLocaleString()} pieces`
          : "";
      const percent =
        p.phase === "embedding" && p.pieces_total
          ? Math.round((((p.done + (p.pieces_done ?? 0) / p.pieces_total) / Math.max(1, p.total)) * 100))
          : p.total > 0
            ? Math.round((p.done / p.total) * 100)
            : null;
      upsert("read", {
        kind: "read",
        home: "/memory",
        title: readTitle,
        state: "running",
        stoppable: true,
        percent,
        detail: `${p.phase === "reading" ? "Reading" : "Remembering"} ${where}${p.file}${pieces}`,
      });
    });

    const { onCardProgress } = await import("../utils/documentSummaries");
    const unCards = onCardProgress((done, total, file, partDone, partTotal) => {
      if (done >= total) {
        upsert("cards", { kind: "cards", home: "/memory", title: "Writing document cards", state: "done", percent: 100, detail: `${total} card${total === 1 ? "" : "s"} written` });
        linger("cards", LINGER_MS);
        return;
      }
      const within = partTotal ? Math.min(1, (partDone ?? 0) / partTotal) : 0;
      upsert("cards", {
        kind: "cards",
        home: "/memory",
        title: "Writing document cards",
        state: "running",
        percent: total ? Math.round(((done + within) / total) * 100) : null,
        detail: `${done + 1} of ${total}: ${file}${partTotal && partTotal > 1 ? ` · part ${Math.min(partTotal, (partDone ?? 0) + 1)} of ${partTotal}` : ""}`,
      });
    });

    const onNote = (ev: Event) => {
      const n = (ev as CustomEvent<ActivityNote>).detail;
      if (!n?.id) return;
      upsert(`note:${n.id}`, { kind: "note", home: n.home, title: n.title, detail: n.detail ?? "", state: n.state, percent: null, action: n.action });
      linger(`note:${n.id}`, n.ttlMs ?? 0);
    };
    window.addEventListener(ACTIVITY_EVENT, onNote);
    // A helper on the processor gave its memory back because the computer
    // ran short; it returns on its own when there is room.
    const unGaveBack = await listen<{ what: string; held_gb: number; free_gb: number }>("helper-gave-back", (e) => {
      const p = e.payload;
      upsert("note:helper-gave-back", {
        kind: "note",
        title: "Helper model paused",
        detail: `Memory ran short (${p.free_gb.toFixed(1)} GB free), so it gave back ${p.held_gb.toFixed(1)} GB. It returns when there is room.`,
        state: "done",
        percent: null,
      });
      linger("note:helper-gave-back", LINGER_MS * 2);
    });

    // Syncing with the person's other devices (device_sync.rs): ONE row
    // that changes in place - syncing, restart, bringing, done.
    const unDeviceSync = await listen<{ stage: string; devices: string }>("device-sync", (e) => {
      const { stage, devices } = e.payload;
      const id = "note:device-sync";
      if (stage === "syncing") {
        upsert(id, { kind: "note", title: `Syncing with ${devices}`, detail: "Your AIs, their pictures and your memory", state: "running", percent: null, action: undefined });
        linger(id, 0);
      } else if (stage === "restart") {
        upsert(id, {
          kind: "note",
          title: `Your AIs from ${devices} are here`,
          detail: "Restart to bring in their conversations",
          state: "done",
          percent: null,
          action: { label: "Restart", command: "vault_escrow_island_join" },
        });
        linger(id, 0);
      } else if (stage === "bringing") {
        upsert(id, { kind: "note", title: `Bringing in your conversations from ${devices}`, detail: "They open here as they arrive", state: "running", percent: null, action: undefined });
        linger(id, 0);
      } else if (stage === "done") {
        upsert(id, { kind: "note", title: `In sync with ${devices}`, detail: "", state: "done", percent: null, action: undefined });
        linger(id, LINGER_MS);
      }
    });

    // Work held back for the person's computer (src-tauri/src/machine.rs).
    // Waiting for them to step away is normal and asks nothing of them, so
    // the tray stays quiet; only work that has waited a day (a computer never
    // left alone) is said here. Settings names what waits at any time.
    const DAY_MS = 24 * 60 * 60 * 1000;
    let heldSince = 0;
    const machineTick = async () => {
      const st = await machineStatus();
      const held = st?.held ?? [];
      if (held.length === 0) {
        heldSince = 0;
        waitClosedFor.value = null;
        remove("machine-wait");
        return;
      }
      const why = held[0][1] ?? "";
      waitReason.value = why;
      const note = waitNote(why, waitClosedFor.value);
      waitClosedFor.value = note.closedFor;
      if (!note.show) {
        remove("machine-wait");
        return;
      }
      if (!heldSince) heldSince = Date.now();
      if (Date.now() - heldSince < DAY_MS) {
        remove("machine-wait");
        return;
      }
      const jobs = held.map(([job]) => job);
      const what = jobs[0].charAt(0).toUpperCase() + jobs[0].slice(1) + (jobs.length > 1 ? ` and ${jobs.length - 1} more` : "");
      upsert("machine-wait", { kind: "note", title: "Background work is still waiting", detail: `${what}. ${runsWhen(held[0][1])}`, state: "running", percent: null, action: undefined });
    };
    void machineTick();
    const machineTimer = setInterval(() => void machineTick(), 15_000);

    cleanup(() => {
      clearInterval(machineTimer);
      unDeviceSync();
      unProgress();
      unComplete();
      unFailed();
      unEngineDone();
      unEngineAhead();
      unEngineFailed();
      unHelperDone();
      unHelperPutOff();
      unEngineArriving();
      unEnginePutOff();
      unPutOff();
      unHelperFailed();
      unCorpus();
      unCards();
      window.removeEventListener(ACTIVITY_EVENT, onNote);
      unGaveBack();
      for (const t of timers.values()) clearTimeout(t);
    });
  });

  const dismiss = $((id: string) => {
    if (id === "machine-wait") waitClosedFor.value = waitReason.value;
    store.rows = store.rows.filter((r) => r.id !== id);
  });

  // A row's one button: run its backend command (the device-sync Restart).
  const runAction = $(async (id: string, command: string) => {
    const row = store.rows.find((r) => r.id === id);
    if (row) row.action = undefined;
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke(command);
    } catch (e) {
      const msg = String(e);
      if (row) {
        row.state = "error";
        row.detail = msg.includes("vault_locked")
          ? "Unlock your Vault, then restart Your Own AI."
          : "Couldn't restart just now. It happens the next time Your Own AI opens.";
      }
      console.warn(`[tray] ${command} failed:`, msg);
    }
  });

  const stopReading = $(async () => {
    stopping.value = true;
    try {
      const { corpusCancel } = await import("../utils/corpus");
      await corpusCancel();
    } finally {
      stopping.value = false;
    }
  });

  // The vision download draws from its context (it owns retry and dismiss);
  // the raw download rows for its files are hidden so it shows once.
  const vis = vision.state.active;
  const visionFiles = new Set(vis ? vis.files.map((f) => f.filename) : []);
  // The tray never repeats the page the person is on: a row whose home is
  // this page is hidden (the page shows the work itself), whatever its state.
  const here = loc.url.pathname.replace(/\/$/, "") || "/";
  const rows = store.rows.filter(
    (r) => !(r.kind === "download" && visionFiles.has(r.id.slice(3))) && !(r.home && (here === r.home || here.startsWith(r.home + "/"))),
  );
  void tick.value;
  const onChat = here === "/chat";
  const now = Date.now();
  const turnRows = turnsState.turns.filter((t) => {
    if (dismissedTurns.value.includes(t.id)) return false;
    // On screen already: the chat page shows that conversation - and a turn
    // with no conversation yet is the one that page is sending (its records
    // answer a few seconds in; the row used to flash until then).
    if (onChat && (!t.conversationHash || t.conversationHash === turnsState.openConversation)) return false;
    if (isLive(t)) return true;
    if (t.state === "stopped") return false;
    // Watched to the end, or opened since: not news (10-17: two
    // "answered" rows after New, for replies the person had just watched finish).
    if (t.seen) return false;
    return (t.endedAt ?? 0) > now - TURN_LINGER_MS;
  });
  const total = rows.length + turnRows.length + (vis ? 1 : 0);
  if (total === 0) return null;
  // The welcome wizard reports its own download in its header pill, and its
  // primary buttons sit exactly where the tray would land at the default
  // window size (seen on a Mac walkthrough, 2026-10-08): never show here.
  if (loc.url.pathname.startsWith("/welcome")) return null;

  const hidden = !expanded.value && rows.length > SHOWN ? rows.length - SHOWN : 0;
  const shown = hidden ? rows.slice(rows.length - SHOWN) : rows;
  const visFile = vis ? vis.files[vis.currentIndex] : null;

  return (
    <div
      class="fixed right-4 z-[60] w-80 max-w-[calc(100vw-2rem)] max-h-[calc(100vh-5rem)] overflow-y-auto rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-card)] shadow-lg p-3 space-y-3"
      style={{ bottom: `calc(1rem + ${bottomInset.value}px)` }}
      data-testid="activity-tray"
      role="status"
      aria-live="polite"
    >
      {hidden > 0 && (
        <button
          type="button"
          class="text-xs text-[var(--text-link)] hover:underline"
          onClick$={() => (expanded.value = true)}
        >
          +{hidden} more
        </button>
      )}

      {vis && (
        <div>
          {vis.status === "downloading" && (
            <>
              <div class="flex items-center gap-2 mb-1.5">
                <span class="inline-block w-2 h-2 rounded-full bg-[var(--highlight-solid)] animate-pulse" />
                <span class="text-sm font-medium text-[var(--text-primary)]">Downloading vision model</span>
              </div>
              <p class="text-xs text-[var(--text-muted)] mb-1.5 truncate">
                {drawn(visFile?.label)}
                {drawn(vis.files.length > 1 ? ` (${vis.currentIndex + 1} of ${vis.files.length})` : "")}
              </p>
              <div class="w-full h-2 rounded-full bg-[var(--bg-main)] overflow-hidden">
                <div class="h-full highlight-fill transition-all duration-200" style={{ width: drawn(`${vis.percent}%`) }} />
              </div>
              <p class="text-xs text-[var(--text-muted)] mt-1">
                {drawn(`${vis.percent}%${vis.total ? ` · ${formatBytes(vis.downloaded)} of ${formatBytes(vis.total)}` : ""}`)}
              </p>
            </>
          )}
          {vis.status === "done" && (
            <div class="flex items-center justify-between gap-2">
              <span class="text-sm text-[var(--text-primary)]">Vision model ready</span>
              <button type="button" onClick$={vision.dismiss$} class="text-xs text-[var(--text-muted)] hover:text-[var(--text-secondary)]">
                Dismiss
              </button>
            </div>
          )}
          {vis.status === "error" && (
            <>
              <p class="text-sm text-red-400 mb-1">Vision download failed</p>
              <p class="text-xs text-[var(--text-muted)] mb-2 break-words">{vis.error}</p>
              <div class="flex items-center gap-3">
                <button type="button" onClick$={vision.retry$} class="text-sm text-[var(--text-link)] hover:underline">
                  Try again
                </button>
                <button type="button" onClick$={vision.dismiss$} class="text-sm text-[var(--text-muted)] hover:text-[var(--text-secondary)]">
                  Dismiss
                </button>
              </div>
            </>
          )}
        </div>
      )}

      {turnRows.map((t) => {
        const holder = t.state === "queued" ? engineHolder(t.id, t.model) : null;
        const ask = t.state === "waiting" ? pendingPermission(t) : null;
        const title =
          t.state === "queued" ? `${t.aiLabel} is waiting`
          : t.state === "waiting" ? (ask ? `${t.aiLabel} needs you: ${permissionSubject(ask)}` : `${t.aiLabel} needs you`)
          : t.state === "running" ? (t.kind === "chat" ? `${t.aiLabel} is answering..` : `${t.aiLabel} is working..`)
          : t.state === "error" ? `${t.aiLabel}'s reply failed`
          : `${t.aiLabel} answered`;
        const detail =
          t.state === "queued" && holder ? `${holder.aiLabel} is answering first`
          : t.state === "waiting" ? (ask && ask.command ? ask.title : "A permission card is waiting for your answer")
          : t.question;
        const live = isLive(t);
        return (
          <div key={`turn:${t.id}`} data-testid="turn-row" data-turn-state={t.state} data-turn-kind={t.kind}>
            <div class="flex items-start justify-between gap-2">
              <div class="min-w-0 flex items-center gap-2">
                {/* The AI's own picture, small: the row is about that AI. A
                    mark on it says how the reply stands (running, waiting
                    for the person, failed); a reply that ended has none. */}
                <span class="relative flex-shrink-0" data-testid="turn-ai" data-ai={t.aiLabel}>
                  {t.assistant.aiImageUrl ? (
                    <img
                      src={t.assistant.aiImageUrl}
                      alt={t.aiLabel}
                      width={20}
                      height={20}
                      class={`h-5 w-5 rounded-full object-cover ${t.state === "error" ? "ring-1 ring-red-400" : ""}`}
                    />
                  ) : (
                    <span class={`flex h-5 w-5 items-center justify-center rounded-full bg-[var(--bg-button-secondary)] text-[10px] font-medium text-[var(--text-primary)] ${t.state === "error" ? "ring-1 ring-red-400" : ""}`}>
                      {(t.aiLabel || "?").charAt(0).toUpperCase()}
                    </span>
                  )}
                  {(t.state === "running" || t.state === "queued" || t.state === "waiting") && (
                    <span
                      class={`absolute -right-0.5 -bottom-0.5 h-2 w-2 rounded-full ring-2 ring-[var(--bg-card)] ${
                        t.state === "waiting" ? "bg-amber-400" : `bg-[var(--highlight-solid)] ${t.state === "running" ? "animate-pulse" : ""}`
                      }`}
                    />
                  )}
                </span>
                <span class={`text-sm font-medium truncate ${t.state === "error" ? "text-red-400" : "text-[var(--text-primary)]"}`}>
                  {title}
                </span>
              </div>
              <div class="flex-shrink-0 flex items-center gap-3">
                {ask && (
                  <>
                    <button
                      type="button"
                      onClick$={() => { answerPermission(t.id, ask.requestId, "allow"); }}
                      class="text-xs text-[var(--text-link)] hover:underline"
                      title="Allow this once - a standing grant is on the card itself"
                    >
                      Allow
                    </button>
                    <button
                      type="button"
                      onClick$={() => { answerPermission(t.id, ask.requestId, "reject"); }}
                      class="text-xs text-[var(--text-muted)] hover:text-[var(--text-secondary)]"
                    >
                      Don't allow
                    </button>
                  </>
                )}
                <button
                  type="button"
                  onClick$={() => openTurn(t)}
                  class="text-xs text-[var(--text-link)] hover:underline"
                >
                  Open
                </button>
                {live ? (
                  <button
                    type="button"
                    onClick$={() => { abortTurn(t.id); }}
                    class="text-xs text-[var(--text-muted)] hover:text-[var(--text-secondary)]"
                  >
                    Stop
                  </button>
                ) : (
                  <button
                    type="button"
                    onClick$={() => { dismissedTurns.value = [...dismissedTurns.value, t.id]; }}
                    class="text-xs text-[var(--text-muted)] hover:text-[var(--text-secondary)]"
                  >
                    Dismiss
                  </button>
                )}
              </div>
            </div>
            <p class="text-xs text-[var(--text-muted)] mt-0.5 truncate">{detail}</p>
          </div>
        );
      })}

      {shown.map((r) => (
        <div key={r.id}>
          <div class="flex items-start justify-between gap-2">
            <div class="min-w-0 flex items-center gap-2">
              <ActionIcon
                icon={r.kind === "download" ? "web" : r.kind === "read" ? "read" : r.kind === "cards" ? "edit" : "tool"}
                status={r.state === "running" ? "in_progress" : r.state === "error" ? "failed" : "completed"}
              />
              <span class={`text-sm font-medium truncate ${r.state === "error" ? "text-red-400" : "text-[var(--text-primary)]"}`}>
                {drawn(r.title)}
              </span>
            </div>
            {r.state === "running" && r.stoppable && (
              <button
                type="button"
                disabled={stopping.value}
                onClick$={stopReading}
                class="flex-shrink-0 text-xs text-[var(--text-muted)] hover:text-[var(--text-secondary)] disabled:opacity-60"
              >
                {stopping.value ? "Stopping..." : "Stop"}
              </button>
            )}
            {r.action && (
              <button
                type="button"
                onClick$={() => runAction(r.id, r.action!.command)}
                class="flex-shrink-0 text-xs font-medium text-[var(--text-link)] hover:underline"
              >
                {r.action.label}
              </button>
            )}
            {(r.state !== "running" || r.id === "machine-wait") && (
              <button
                type="button"
                data-testid={r.id === "machine-wait" ? "machine-wait-dismiss" : undefined}
                onClick$={() => dismiss(r.id)}
                class="flex-shrink-0 text-xs text-[var(--text-muted)] hover:text-[var(--text-secondary)]"
              >
                Dismiss
              </button>
            )}
          </div>
          <p class="text-xs text-[var(--text-muted)] mt-0.5 break-words">{drawn(r.detail)}</p>
          {r.state === "running" && r.percent !== null && (
            <div class="w-full h-2 mt-1.5 rounded-full bg-[var(--bg-main)] overflow-hidden">
              <div class="h-full highlight-fill transition-all duration-200" style={{ width: drawn(`${r.percent}%`) }} />
            </div>
          )}
          {r.kind === "read" && r.state === "running" && (
            <p class="text-[11px] text-[var(--text-muted)] mt-1">
              Keeps reading while the app is open. Your AIs draw on each document as soon as it is in.
            </p>
          )}
        </div>
      ))}
    </div>
  );
});
