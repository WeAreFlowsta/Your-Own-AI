//! "Draft it for me": a first version of a project's instructions, written
//! by one of the person's AIs from what is in the folder.
//!
//! The app reads the folder (names, the README, the files that say how the
//! project is built and run) and asks the AI once, through the app's own
//! endpoint, so the AI's own rules hold: an Offline Only AI writes it on
//! this computer. Nothing the person told their AI is given, because the
//! file may be shared with others, and nothing of it is recorded. What
//! comes back is shown as a draft; only the person's Save writes it.

use crate::project_instructions::{changed, read_groups, Change, Instructions, Kind, OpenedFile, Saved, NEW_FILE};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

/// Names listed, folders and files together.
const MOST_NAMES: usize = 120;
/// Files looked at to make that list.
const MOST_FILES: usize = 20_000;
const MOST_INSTRUCTIONS: usize = 14;
/// A large model on a slow computer reads and writes this in minutes.
const LONGEST: Duration = Duration::from_secs(15 * 60);
/// Never walked: made by tools, not by people.
const MADE: &[&str] = &["node_modules", "target", "dist", "build", "out", "vendor", "venv", "__pycache__", "coverage"];

/// What the AI is told of the folder.
struct Facts {
    text: String,
    /// Scripts of package.json; none when there is no such file.
    scripts: Option<BTreeSet<String>>,
}

fn walked(top: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut next = vec![(top.to_path_buf(), 0)];
    while let Some((dir, depth)) = next.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            // A link may lead anywhere, and round again.
            let Ok(kind) = e.file_type() else { continue };
            if name.starts_with('.') || kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                if depth < 4 && !MADE.contains(&name.as_str()) {
                    next.push((e.path(), depth + 1));
                }
            } else if let Ok(rel) = e.path().strip_prefix(top) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
            if out.len() >= MOST_FILES {
                return out;
            }
        }
    }
    out
}

/// The project's files: what git knows, where there is git, so nothing the
/// project ignores is named.
fn files_in(folder: &Path) -> Vec<String> {
    let by_git = || -> Option<Vec<String>> {
        if !crate::project_instructions::in_git(folder) {
            return None;
        }
        let out = crate::mcp::git_in(folder)?.args(["-c", "core.quotepath=off", "ls-files", "--cached", "--others", "--exclude-standard"]).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).lines().take(MOST_FILES).map(String::from).collect())
    };
    by_git().unwrap_or_else(|| walked(folder))
}

/// The top of the folder, and each folder one and two steps down with how
/// many files are in it.
fn outline(files: &[String]) -> Vec<String> {
    let mut folders: BTreeMap<String, usize> = BTreeMap::new();
    let mut top = BTreeSet::new();
    for f in files {
        let parts: Vec<&str> = f.split('/').collect();
        if parts.len() == 1 {
            top.insert(f.clone());
        }
        for depth in 1..parts.len().min(3) {
            *folders.entry(parts[..depth].join("/")).or_default() += 1;
        }
    }
    let folders = folders.into_iter().map(|(f, n)| format!("{f}/ ({n} {})", if n == 1 { "file" } else { "files" }));
    folders.chain(top).take(MOST_NAMES).collect()
}

/// A link can lead to a file that is not the project's.
fn is_link(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink())
}

fn start_of(path: &Path, most: usize) -> Option<String> {
    use std::io::Read;
    if is_link(path) {
        return None;
    }
    let mut raw = Vec::new();
    std::fs::File::open(path).ok()?.take((most * 4) as u64).read_to_end(&mut raw).ok()?;
    let text: String = String::from_utf8_lossy(&raw).chars().take(most).collect();
    (!text.trim().is_empty()).then_some(text)
}

fn package(folder: &Path) -> Option<(String, BTreeSet<String>)> {
    if is_link(&folder.join("package.json")) {
        return None;
    }
    let v: Value = serde_json::from_str(std::fs::read_to_string(folder.join("package.json")).ok()?.trim_start_matches('\u{feff}')).ok()?;
    let names = |k: &str| -> Vec<String> { v[k].as_object().map(|o| o.keys().take(40).cloned().collect()).unwrap_or_default() };
    let scripts = v["scripts"].as_object().cloned().unwrap_or_default();
    let mut say = String::new();
    for k in ["name", "description"] {
        if let Some(t) = v[k].as_str().filter(|t| !t.is_empty()) {
            say.push_str(&format!("{k}: {t}\n"));
        }
    }
    say.push_str("scripts:\n");
    for (k, c) in &scripts {
        say.push_str(&format!("  npm run {k}: {}\n", c.as_str().unwrap_or_default().chars().take(160).collect::<String>()));
    }
    say.push_str(&format!("uses: {}\n", names("dependencies").into_iter().chain(names("devDependencies")).collect::<Vec<_>>().join(", ")));
    Some((say, scripts.keys().cloned().collect()))
}

fn facts_of(folder: &Path) -> Facts {
    let files = files_in(folder);
    let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut text = format!("Folder: {name}\n\nWhat is in it:\n{}\n", outline(&files).join("\n"));
    let scripts = package(folder).map(|(say, scripts)| {
        text.push_str(&format!("\npackage.json:\n{say}"));
        scripts
    });
    for (starts, most) in [("readme", 3_000), ("contributing", 2_000), ("cargo.toml", 1_500), ("pyproject.toml", 1_500), ("go.mod", 600), ("makefile", 1_500), (".editorconfig", 400)] {
        let found = files.iter().filter(|f| !f.contains('/')).find(|f| f.to_lowercase().starts_with(starts));
        if let Some(part) = found.and_then(|f| Some(format!("\n{f} (its beginning):\n{}\n", start_of(&folder.join(f), most)?))) {
            text.push_str(&part);
        }
    }
    Facts { text: crate::secret_mask::mask(&text, &Default::default()).text, scripts }
}

const ASK: &str = "You write the project instructions (AGENTS.md) of the folder described below. Every AI that works in this folder reads them first.

Write only what the description shows. Leave out what you would have to guess. Write each instruction as one short, plain sentence that says what to know or what to do.

Answer with the file's text and nothing else, in this shape:

## About this project
One or two sentences: what it is and who it is for.

## How to work here
- where things are and which tools, languages or styles are used

## Before you finish
- which command to run to check the work, and what never to change

Leave out a heading you have nothing for. At most 12 instructions. Name a command only if it is in the description.";

/// The reply as a file: its headings and instructions, without what a model
/// puts around them, and without a script the project does not have.
fn tidied(reply: &str, name: &str, scripts: Option<&BTreeSet<String>>) -> Result<String, String> {
    let reply = reply.rsplit_once("</think>").map_or(reply, |(_, r)| r).trim();
    let reply = match reply.strip_prefix("```") {
        Some(rest) => rest.split_once('\n').map_or("", |(_, r)| r).trim_end().trim_end_matches("```"),
        None => reply,
    };
    let (mut out, mut kept, mut begun) = (format!("# {name}\n"), 0, false);
    for group in read_groups(reply) {
        // Words before the first heading are the model talking.
        begun |= !group.heading.is_empty();
        if !begun || kept >= MOST_INSTRUCTIONS {
            continue;
        }
        let pieces: Vec<String> = group
            .pieces
            .iter()
            .filter(|p| scripts_exist(&p.text, scripts))
            .take(MOST_INSTRUCTIONS - kept)
            .map(|p| match p.kind {
                Kind::Item => format!("- {}\n", p.text.trim().replace('\n', "\n  ")),
                Kind::Text => format!("{}\n\n", p.text.trim()),
                Kind::Code => format!("```\n{}\n```\n\n", p.text.trim_end()),
            })
            .collect();
        if !pieces.is_empty() {
            kept += pieces.len();
            out.push_str(&format!("\n## {}\n\n{}\n", group.heading, pieces.concat().trim_end()));
        }
    }
    if kept == 0 {
        return Err("Your AI did not come up with a first version this time. Try again, or write your own.".into());
    }
    Ok(out)
}

/// Every `npm run x` in it is one the project has.
fn scripts_exist(text: &str, scripts: Option<&BTreeSet<String>>) -> bool {
    let words: Vec<&str> = text.split(|c: char| c.is_whitespace() || matches!(c, '`' | '"' | '\'' | ',' | '(' | ')')).filter(|w| !w.is_empty()).collect();
    words.windows(3).filter(|w| matches!(w[0], "npm" | "pnpm" | "yarn" | "bun") && w[1] == "run").all(|w| scripts.is_some_and(|s| s.contains(w[2].trim_end_matches(['.', ';', ':']))))
}

/// A text that is in no file yet, in the shape the page shows a file in.
fn shown(folder: &Path, text: String) -> Instructions {
    let groups = read_groups(&text);
    let count = groups.iter().map(|g| g.pieces.len()).sum();
    Instructions {
        files: Vec::new(),
        open: OpenedFile { path: folder.join(NEW_FILE).to_string_lossy().into_owned(), name: NEW_FILE.into(), editable: true, ignored: false, fingerprint: String::new(), text, groups, count },
        news: None,
    }
}

static STOP: tokio::sync::Notify = tokio::sync::Notify::const_new();

#[tauri::command]
pub async fn draft_project_instructions(app: tauri::AppHandle, folder: String, ai: String) -> Result<Instructions, String> {
    let _ = &app;
    let at = folder.clone();
    let facts = tauri::async_runtime::spawn_blocking(move || facts_of(Path::new(&at))).await.map_err(|e| e.to_string())?;
    let started = std::time::Instant::now();
    log::info!("[instructions] {}: a draft was asked for, from {} characters about the folder", crate::report_scrub::nth("project", &folder), facts.text.chars().count());
    let ask = async {
        let client = reqwest::Client::builder().timeout(LONGEST).build().map_err(|e| e.to_string())?;
        let got = client
            .post(format!("http://127.0.0.1:{}/v1/chat/completions", crate::inference_server::port()))
            .header("X-Your-Own-AI-Record", "off")
            .header("X-Your-Own-AI-Memory", "off")
            .json(&json!({
                "model": format!("{ai}:plan"),
                "messages": [{"role": "system", "content": ASK}, {"role": "user", "content": facts.text}],
                "temperature": 0.2,
                "max_tokens": 6_000,
                "stream": false,
            }))
            .send()
            .await
            .map_err(|e| {
                log::warn!("[instructions] the draft got no answer: {e}");
                "Your AI did not answer. Try again.".to_string()
            })?;
        let status = got.status();
        let body: Value = got.json().await.map_err(|e| {
            log::warn!("[instructions] the draft's answer could not be read: {e}");
            "Your AI's answer could not be read. Try again.".to_string()
        })?;
        if !status.is_success() {
            return Err(body["error"]["message"].as_str().unwrap_or("Your AI could not write it just now.").to_string());
        }
        Ok(body["choices"][0]["message"]["content"].as_str().unwrap_or_default().to_string())
    };
    let reply = tokio::select! {
        r = ask => r?,
        _ = STOP.notified() => return Err("stopped".into()),
    };
    let dir = Path::new(&folder);
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "This project".into());
    let text = tidied(&reply, &name, facts.scripts.as_ref());
    log::info!("[instructions] the draft took {} s: {}", started.elapsed().as_secs(), if text.is_ok() { "written" } else { "nothing usable in the reply" });
    Ok(shown(dir, text?))
}

/// The person pressed Cancel: the call ends, and the model with it.
#[tauri::command]
pub fn stop_instructions_draft() {
    STOP.notify_waiters();
}

/// A change to the draft, in no file yet.
#[tauri::command]
pub fn change_instructions_draft(folder: String, text: String, change: Change) -> Result<Saved, String> {
    let next = changed(&text, &change)?;
    Ok(Saved { saved: true, before: text, now: shown(Path::new(&folder), next) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn a_reply_becomes_a_file_without_what_a_model_puts_around_it() {
        let want = "# site\n\n## About this project\n\nA recipe site.\n\n## Before you finish\n\n- Run `npm run check`.\n";
        let body = "## About this project\nA recipe site.\n\n## Before you finish\n* Run `npm run check`.\n* Run `npm run deploy-all`.\n";
        for reply in [body.to_string(), format!("Here is the file:\n\n{body}"), format!("```markdown\n{body}```"), format!("<think>## Not this\n- no</think>\n{body}")] {
            assert_eq!(tidied(&reply, "site", Some(&set(&["check"]))).unwrap(), want, "{reply}");
        }
    }

    #[test]
    fn a_reply_with_nothing_in_it_is_said_to_be_so() {
        assert!(tidied("I cannot see the folder.", "site", None).is_err());
        assert!(tidied("", "site", None).is_err());
        assert!(tidied("## Commands\n- `npm run x`\n", "site", None).is_err(), "no package.json: no npm script exists");
    }

    #[test]
    fn a_long_reply_is_kept_short() {
        let many = format!("## Rules\n{}", "- do this well\n".repeat(60));
        assert_eq!(tidied(&many, "site", None).unwrap().matches("- do this").count(), MOST_INSTRUCTIONS);
    }

    #[test]
    fn what_is_told_names_the_folder_and_holds_no_key_and_nothing_ignored() {
        let d = std::env::temp_dir().join(format!("yoai-draft-{}", rand::random::<u64>()));
        for p in ["src/pages", "node_modules/left", ".secret"] {
            std::fs::create_dir_all(d.join(p)).unwrap();
        }
        let key = "sk-proj-Ab3dEf6hIj9kLm2nOp5qRs8tUv1wXy4zAb3dEf6hIj9k";
        for (p, t) in [
            ("README.md", format!("# Recipes\nFor old phones. OPENAI_API_KEY={key}\n")),
            ("package.json", r#"{"name":"recipes","scripts":{"check":"tsc"},"dependencies":{"qwik":"1"}}"#.into()),
            (".env", "PASSWORD=hunter2hunter2".into()),
            ("src/pages/home.ts", "x".into()),
            ("node_modules/left/a.js", "x".into()),
            (".secret/b", "x".into()),
        ] {
            std::fs::write(d.join(p), t).unwrap();
        }
        // A link leads to a file that is not the project's.
        #[cfg(unix)]
        {
            let outside = d.with_extension("outside");
            std::fs::write(&outside, "the person's own notes").unwrap();
            std::os::unix::fs::symlink(&outside, d.join("CONTRIBUTING.md")).unwrap();
            assert!(!facts_of(&d).text.contains("own notes"));
            let _ = std::fs::remove_file(&outside);
        }
        let f = facts_of(&d);
        for has in ["src/ (1 file)", "src/pages/ (1 file)", "README.md", "npm run check: tsc", "uses: qwik", "For old phones"] {
            assert!(f.text.contains(has), "{has}: {}", f.text);
        }
        for no in [key, "node_modules", ".secret", ".env", "hunter2"] {
            assert!(!f.text.contains(no), "{no}: {}", f.text);
        }
        assert_eq!(f.scripts, Some(set(&["check"])));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_draft_is_changed_like_a_file_and_writes_nothing() {
        let d = std::env::temp_dir().join("yoai-draft-none");
        let text = "# site\n\n## Rules\n\n- one\n- two\n".to_string();
        let one = shown(&d, text.clone()).open.groups[1].pieces[0].clone();
        let got = change_instructions_draft(d.to_string_lossy().into(), text.clone(), Change::Delete { start: one.start, end: one.end }).unwrap();
        assert_eq!((got.before, got.now.open.count), (text, 1));
        assert!(!got.now.open.text.contains("one") && !d.exists());
    }
}
