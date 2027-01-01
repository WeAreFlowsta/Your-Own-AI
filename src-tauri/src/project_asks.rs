//! The two lists under a project's permission level:
//!
//! - "Always ask me before": what the person wants to be asked about even
//!   with Everything on. Kept with the project's other choices
//!   (`project_setup.rs`, choice `ask`), so it follows them to their other
//!   devices. The projects helper holds the line: it is given the commands
//!   before a session starts and again at every change, and asks in every
//!   mode, ahead of anything allowed before.
//! - "Allowed without asking": what was allowed for good here. The helper
//!   keeps commands and add-on tools (on this computer, by folder), the app
//!   keeps download sites (`download_grant.rs`). Both are shown as one list
//!   and taken back one at a time. What a card refused for good before
//!   0.9.9 is shown under it, and taken back the same way.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::Path;
use tauri::{AppHandle, Manager};

/// What each switch covers. The page reads the same file for the names.
const FAMILIES: &str = include_str!("../../src/utils/askFamilies.json");

#[derive(Deserialize)]
struct Family {
    commands: Vec<String>,
}

fn families() -> BTreeMap<String, Family> {
    serde_json::from_str(FAMILIES).unwrap_or_default()
}

/// The commands a choice stands for: those of each switch that is on, and
/// the person's own.
pub(crate) fn commands_of(choice: Option<&Value>) -> Vec<String> {
    let Some(choice) = choice else { return Vec::new() };
    let mut out: Vec<String> = families().into_iter().filter(|(id, _)| choice.get(id).and_then(Value::as_bool) == Some(true)).flat_map(|(_, f)| f.commands).collect();
    out.extend(own(choice));
    out.sort();
    out.dedup();
    out
}

fn own(choice: &Value) -> Vec<String> {
    choice.get("commands").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(tidy).filter(|c| !c.is_empty()).collect()).unwrap_or_default()
}

fn tidy(command: &str) -> String {
    command.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The commands in a line, each without what only goes before it (`cd web
/// &&`, `sudo`, `A=1`). Plain reading, for naming what was asked about; what
/// is asked about is decided by the helper.
fn commands_in(line: &str) -> Vec<Vec<String>> {
    line.split(['\n', ';', '|', '&'])
        .map(|part| {
            let words: Vec<String> = part.split_whitespace().map(|w| w.trim_matches(['"', '\'']).to_string()).filter(|w| !w.is_empty()).collect();
            let skip = words.iter().take_while(|w| *w == "sudo" || (w.contains('=') && !w.starts_with('-'))).count();
            words[skip..].to_vec()
        })
        .filter(|w| !w.is_empty() && !matches!(w[0].as_str(), "cd" | "export" | "set" | "echo" | "true"))
        .collect()
}

fn begins(words: &[String], command: &str) -> bool {
    let want: Vec<&str> = command.split(' ').collect();
    let head = words[0].rsplit(['/', '\\']).next().unwrap_or_default();
    head.trim_end_matches(".exe").eq_ignore_ascii_case(want[0]) && want[1..].iter().enumerate().all(|(i, w)| if w.starts_with('-') { words.iter().any(|x| x == w) } else { words.get(i + 1).is_some_and(|x| x == w) })
}

/// What to put on the list for a command on a request card: the switch that
/// covers it, or the command by its first words.
enum Listed {
    Family(String),
    Command(String),
}

fn listed_as(line: &str) -> Option<Listed> {
    let commands = commands_in(line);
    for (id, family) in families() {
        if commands.iter().any(|words| family.commands.iter().any(|c| begins(words, c))) {
            return Some(Listed::Family(id));
        }
    }
    let words = commands.first()?;
    // `npm run deploy` is one command, `npm test` another, and what follows
    // them is what they are told.
    let takes_a_name = matches!(words.get(1).map(String::as_str), Some("run" | "exec" | "compose" | "pip" | "x"));
    let most = if takes_a_name { 3 } else { 2 };
    let plain = |w: &&String| !w.starts_with('-') && !w.contains(['/', '\\', '.', '"', '\'', '$', '<', '>', '(', ')', '*', ':', '=']);
    let mut kept = vec![words[0].clone()];
    kept.extend(words[1..].iter().take_while(plain).take(most - 1).cloned());
    Some(Listed::Command(kept.join(" ")))
}

/// The choice after one answer on a request card. `entry` is the one the
/// helper named as the reason it asked, when it was on the list already.
pub(crate) fn after_answer(choice: Option<Value>, line: &str, entry: Option<&str>, ask: bool) -> Option<Value> {
    let mut map: Map<String, Value> = choice.and_then(|c| c.as_object().cloned()).unwrap_or_default();
    let mut commands = own(&Value::Object(map.clone()));
    if ask {
        match listed_as(line)? {
            Listed::Family(id) => {
                map.insert(id, json!(true));
            }
            Listed::Command(c) => commands.push(c),
        }
    } else {
        let entry = tidy(entry?);
        commands.retain(|c| *c != entry);
        for (id, family) in families() {
            if family.commands.contains(&entry) {
                map.remove(&id);
            }
        }
    }
    commands.sort();
    commands.dedup();
    if commands.is_empty() {
        map.remove("commands");
    } else {
        map.insert("commands".into(), json!(commands));
    }
    Some(Value::Object(map))
}

// ───────────── the helper's side ─────────────

/// One thing allowed for good. `kind`: `command`, `pattern`, `site`, `tool`,
/// `addon` are the helper's, `download` is the app's.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Kept {
    pub kind: String,
    pub value: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Answer {
    allowed: Vec<Kept>,
    refused: Vec<Kept>,
    brings: Option<crate::project_brings::Brings>,
}

/// One question about what the folder brings along, or the answer to it.
pub(crate) async fn about_folder(app: &AppHandle, binary: &str, folder: &str, what: &str) -> Result<Option<crate::project_brings::Brings>, String> {
    Ok(ask_helper(app, binary, folder, None, vec![what.into()]).await?.brings)
}

/// Ask the helper about a folder's permissions. An error when this helper
/// does not know the question yet.
fn helper(app: &AppHandle, binary: &str, folder: &str, copy_of: Option<&str>, what: &[&str]) -> Result<Answer, String> {
    if binary.is_empty() {
        return Err("the projects helper is not installed".into());
    }
    let mut command = std::process::Command::new(binary);
    command
        .args(["permissions", "--folder", folder, "--client", crate::agent_bridge::CLIENT_IDENTIFIER])
        .args(what)
        .env(crate::agent_bridge::HELPER_HOME_VAR, crate::agent_bridge::helper_home(app)?)
        .stdin(std::process::Stdio::null());
    if let Some(project) = copy_of {
        command.env(crate::agent_bridge::COPY_OF_VAR, project);
    }
    let out = crate::mcp::quiet(&mut command).output().map_err(|e| format!("the projects helper did not start: {e}"))?;
    if !out.status.success() {
        return Err("this projects helper cannot list permissions".into());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let last = text.lines().rev().find(|l| l.starts_with('{')).unwrap_or_default();
    serde_json::from_str(last).map_err(|e| format!("the projects helper's answer could not be read: {e}"))
}

async fn ask_helper(app: &AppHandle, binary: &str, folder: &str, copy_of: Option<&str>, what: Vec<String>) -> Result<Answer, String> {
    let (app, binary, folder, copy_of) = (app.clone(), binary.to_string(), folder.to_string(), copy_of.map(String::from));
    tokio::task::spawn_blocking(move || helper(&app, &binary, &folder, copy_of.as_deref(), &what.iter().map(String::as_str).collect::<Vec<_>>())).await.map_err(|e| e.to_string())?
}

/// Tell the helper what to always ask about in this folder. Nothing chosen
/// is told too: another device may have taken the last one off. `copy`: the
/// copy of the project the session works in. It is named with the project,
/// so a helper that keeps one list for both and one that keeps a list per
/// folder both ask in it. Answers what the folder brings along.
pub(crate) async fn hand_over(app: &AppHandle, binary: &str, folder: &str, copy: Option<&str>, choice: Option<Value>) -> Result<Option<crate::project_brings::Brings>, String> {
    let commands = commands_of(choice.as_ref());
    // Every download asks now, so a site allowed before is taken back with it.
    if commands.iter().any(|c| c == "curl") {
        let dir = crate::profile::root(app)?;
        for site in crate::download_grant::sites(&dir, folder) {
            crate::download_grant::forget(&dir, folder, &site)?;
        }
    }
    let (n, mut what) = (commands.len(), vec!["ask-first".to_string(), "--".to_string()]);
    what.extend(commands);
    match ask_helper(app, binary, copy.unwrap_or(folder), copy.map(|_| folder), what).await {
        Ok(answer) => Ok(answer.brings),
        // A helper from before this has nothing to take off.
        Err(_) if n == 0 => Ok(None),
        Err(e) => Err(e),
    }
}

// ───────────── commands ─────────────

#[derive(Serialize)]
pub struct Allowed {
    /// The helper on this computer can list, take back and always ask.
    supported: bool,
    allowed: Vec<Kept>,
    /// Refused for good, which a card could do before 0.9.9.
    refused: Vec<Kept>,
}

async fn all(app: &AppHandle, folder: &str, answer: Result<Answer, String>) -> Result<Allowed, String> {
    let sites = crate::download_grant::sites(&crate::profile::root(app)?, folder);
    let supported = answer.is_ok();
    if let Err(e) = &answer {
        log::info!("[projects] {e}");
    }
    let mut allowed: Vec<Kept> = sites.into_iter().map(|value| Kept { kind: "download".into(), value }).collect();
    let answer = answer.unwrap_or_default();
    allowed.extend(answer.allowed);
    Ok(Allowed { supported, allowed, refused: answer.refused })
}

/// What is allowed without asking in a project's folder.
#[tauri::command]
pub async fn project_allowed(app: AppHandle, binary: String, folder: String) -> Result<Allowed, String> {
    let answer = ask_helper(&app, &binary, &folder, None, vec!["list".into()]).await;
    all(&app, &folder, answer).await
}

/// Ask again about one of them, from the next time on, in an open session too.
#[tauri::command]
pub async fn project_ask_again(app: AppHandle, binary: String, folder: String, kept: Kept) -> Result<Allowed, String> {
    let answer = if kept.kind == "download" {
        crate::download_grant::forget(&crate::profile::root(&app)?, &folder, &kept.value)?;
        ask_helper(&app, &binary, &folder, None, vec!["list".into()]).await
    } else {
        Ok(ask_helper(&app, &binary, &folder, None, vec!["take-back".into(), format!("--kind={}", kept.kind), format!("--value={}", kept.value)]).await?)
    };
    log::info!("[projects] one {} is asked about again in this project", kept.kind);
    all(&app, &folder, answer).await
}

/// "Next time" on a request card: always ask about this command here, or no
/// longer. `entry`: the entry of the list that made the helper ask. False:
/// it is saved, but the open session could not be told.
#[tauri::command]
pub async fn project_next_time(app: AppHandle, command: String, entry: Option<String>, ask: bool) -> Result<bool, String> {
    let folder = app.state::<crate::agent_bridge::AgentBridgeState>().open_folder().await.ok_or("no project is open")?;
    let id = {
        let folder = folder.clone();
        tokio::task::spawn_blocking(move || crate::project_identity::project_identity(Path::new(&folder))).await.map_err(|e| e.to_string())?
    };
    let now = crate::project_setup::chosen(&app, &id, "ask");
    let Some(next) = after_answer(now, &command, entry.as_deref(), ask) else { return Ok(true) };
    let value = next.as_object().filter(|m| !m.is_empty()).map(|_| next.clone());
    crate::project_setup::set_project_choice(app, id, "ask".into(), value, None).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_stands_for_its_commands_and_the_persons_own_come_with_it() {
        assert!(commands_of(None).is_empty());
        let got = commands_of(Some(&json!({"publish": true, "delete": false, "commands": ["  npm   run deploy ", "", "git push"]})));
        assert!(got.contains(&"git push".to_string()) && got.contains(&"npm publish".to_string()) && got.contains(&"npm run deploy".to_string()));
        assert!(!got.contains(&"rm".to_string()));
        assert_eq!(got.iter().filter(|c| *c == "git push").count(), 1);
        for (id, f) in families() {
            assert!(!f.commands.is_empty(), "{id}");
            assert!(f.commands.iter().all(|c| tidy(c) == *c), "{id}: written as it is compared");
        }
        assert_eq!(families().len(), 3);
    }

    fn next(choice: Value, line: &str) -> Value {
        after_answer(Some(choice), line, None, true).unwrap()
    }

    #[test]
    fn always_ask_on_a_card_turns_on_the_switch_that_covers_it_or_lists_the_command() {
        assert_eq!(next(json!({}), "git push origin main"), json!({"publish": true}));
        assert_eq!(next(json!({}), "cd web && sudo /bin/rm -rf build"), json!({"delete": true}));
        assert_eq!(next(json!({}), "git add . && git commit -m x && git push"), json!({"publish": true}));
        assert_eq!(next(json!({}), "find . -name '*.tmp' -delete"), json!({"delete": true}));
        assert_eq!(next(json!({"publish": true}), "npm run deploy -- --prod"), json!({"publish": true, "commands": ["npm run deploy"]}));
        assert_eq!(next(json!({"commands": ["npm run deploy"]}), "npm run deploy"), json!({"commands": ["npm run deploy"]}));
        assert_eq!(next(json!({}), "docker compose up -d"), json!({"commands": ["docker compose up"]}));
        assert_eq!(next(json!({}), "A=1 make release"), json!({"commands": ["make release"]}));
        assert_eq!(next(json!({}), "python3 tools/send.py --all"), json!({"commands": ["python3"]}));
        assert_eq!(next(json!({}), "curl -s https://example.org/a | head -3"), json!({"commands": ["curl"]}));
        assert!(after_answer(None, "cd web", None, true).is_none());
    }

    #[test]
    fn following_the_permissions_setting_takes_off_exactly_what_made_it_ask() {
        let choice = json!({"publish": true, "delete": true, "commands": ["make release", "npm run deploy"]});
        let off = |entry: &str| after_answer(Some(choice.clone()), "whatever", Some(entry), false).unwrap();
        assert_eq!(off("git push"), json!({"delete": true, "commands": ["make release", "npm run deploy"]}));
        assert_eq!(off("npm run deploy"), json!({"publish": true, "delete": true, "commands": ["make release"]}));
        assert!(after_answer(Some(choice.clone()), "git push", None, false).is_none(), "nothing made it ask: nothing to take off");
        assert_eq!(after_answer(Some(json!({"commands": ["make"]})), "make", Some("make"), false), Some(json!({})));
    }

    #[test]
    fn a_choice_of_a_newer_version_is_kept() {
        assert_eq!(next(json!({"later": {"a": 1}}), "git push"), json!({"later": {"a": 1}, "publish": true}));
    }
}
