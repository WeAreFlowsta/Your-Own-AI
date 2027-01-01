//! Checks after edits - the project's own check command (typecheck, lint,
//! cargo check, ruff, go vet) run when the agent thinks a turn is done,
//! with failures fed straight back so it fixes them before finishing.
//!
//! Built on the Build agent's Stop hook: a global hook under the agent's
//! home (`~/.your-own-ai-build/hooks/`) runs a small script that detects
//! the check command for the session's folder, runs it, and on failure
//! exits 2 with the errors on stderr - the agent's stop gate turns that
//! into "keep working: <errors>". At most two such rounds per turn (the
//! script counts them by session; the agent itself caps at eight). Every
//! run writes `your-own-ai-checks.last.json`, which the rail reads to say
//! "Checks: passed" or "Checks: failed" honestly - the hook's own output
//! never reaches the app.
//!
//! The hook files are (re)written on every agent start, so an app update
//! updates the script; nothing is installed into the project.
//!
//! What to run is settled here, not in the script: the person's own command
//! from Project settings, else the one found in the folder. It is handed to
//! the script in a small file that is there only while the project is open
//! (the choice itself is kept sealed, `project_setup.rs`). The script runs
//! it only after a turn that did something to the folder, and never looks
//! for a command itself. One that was found is handed over only once the
//! person agreed to it on this computer; their own needs no question.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::AppHandle;

/// Bump when the script or hook JSON changes; written into the files so a
/// stale copy is recognized and replaced.
const CHECKS_VERSION: &str = "3";
const HOOK_JSON: &str = "your-own-ai-checks.json";
const SCRIPT_SH: &str = "your-own-ai-checks.sh";
const SCRIPT_PS1: &str = "your-own-ai-checks.ps1";
pub const LAST_JSON: &str = "your-own-ai-checks.last.json";
/// What the open project's check is: folder, `run` or `off`, the command,
/// the seconds it may take; one a line.
const SET_FILE: &str = "your-own-ai-checks.set";
/// There once the turn did something that may have changed the folder.
const WORKED_FILE: &str = "your-own-ai-checks.worked";
/// The person's own command may be a whole test suite.
const OWN_LIMIT_SECS: u32 = 600;
const FOUND_LIMIT_SECS: u32 = 180;

fn hooks_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = crate::agent_bridge::helper_home(app)?.join("hooks");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create hooks folder: {e}"))?;
    Ok(dir)
}

/// POSIX sh. Reads the hook envelope on stdin (cwd, session id, whether
/// this Stop follows an earlier block), runs the command the app handed
/// over for this folder with a time limit, records the outcome, blocks on failure.
const SCRIPT_SH_BODY: &str = r#"#!/bin/sh
# Your Own AI - checks after edits (version __VERSION__). Rewritten by the app; do not edit.
IN=$(cat)
field() { printf '%s' "$IN" | sed -n "s/.*\"$1\":\"\([^\"]*\)\".*/\1/p" | head -n 1; }
CWD=$(field cwd)
SID=$(field session_id)
ACTIVE=$(printf '%s' "$IN" | grep -o '"stopHookActive":true' | head -n 1)
HOOKS_DIR=$(cd "$(dirname "$0")" && pwd)
LAST="$HOOKS_DIR/your-own-ai-checks.last.json"
[ -n "$CWD" ] && [ -d "$CWD" ] || exit 0
cd "$CWD" || exit 0
json_escape() { printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g' | awk '{ printf "%s\\n", $0 }' | sed 's/\\n$//'; }
write_last() {
  printf '{"version":"__VERSION__","folder":"%s","status":"%s","command":"%s","summary":"%s","at":%s}\n' \
    "$(json_escape "$CWD")" "$1" "$(json_escape "$2")" "$(json_escape "$3")" "$(date +%s)" > "$LAST"
}
# The app says what to run and where. Nothing said: nothing runs.
SET="$HOOKS_DIR/your-own-ai-checks.set"
[ -f "$SET" ] || exit 0
SAID=$(sed -n 1p "$SET")
# The same folder may be written another way (a link on the way to it).
[ -n "$SAID" ] && [ "$(cd "$SAID" 2>/dev/null && pwd -P)" = "$(pwd -P)" ] || exit 0
CWD=$SAID
[ "$(sed -n 2p "$SET")" = run ] || { write_last none "" ""; exit 0; }
[ -f "$HOOKS_DIR/your-own-ai-checks.worked" ] || exit 0
CMD=$(sed -n 3p "$SET")
LIMIT=$(sed -n 4p "$SET")
if [ -z "$CMD" ]; then write_last none "" ""; exit 0; fi
# Rounds: a second failure after the agent already tried once is reported, not blocked again.
ROUNDS_FILE="$HOOKS_DIR/.checks-rounds-$(printf '%s' "$SID" | tr -c 'A-Za-z0-9' '_')"
ROUNDS=0
if [ -n "$ACTIVE" ] && [ -f "$ROUNDS_FILE" ]; then ROUNDS=$(cat "$ROUNDS_FILE" 2>/dev/null || echo 0); fi
[ -z "$ACTIVE" ] && rm -f "$ROUNDS_FILE"
write_last running "$CMD" ""
# The command's own output goes to a file: a program it leaves running
# would otherwise hold this script open. Its time is counted here (macOS
# has no `timeout`).
OUTFILE="$HOOKS_DIR/.checks-out-$$"
sh -c "$CMD" > "$OUTFILE" 2>&1 < /dev/null &
PID=$!
trap 'kill $PID 2>/dev/null; rm -f "$OUTFILE"; exit 143' TERM INT HUP
SPENT=0
while kill -0 "$PID" 2>/dev/null && [ "$SPENT" -lt "$LIMIT" ]; do sleep 1; SPENT=$((SPENT + 1)); done
if kill -0 "$PID" 2>/dev/null; then
  kill "$PID" 2>/dev/null
  rm -f "$OUTFILE"
  # Too slow is not a fault in the work: said to the person, not to the AI.
  write_last slow "$CMD" "$LIMIT"
  exit 0
fi
wait "$PID"
CODE=$?
OUT=$(cat "$OUTFILE"); rm -f "$OUTFILE"
if [ "$CODE" -eq 0 ]; then
  write_last passed "$CMD" "$(printf '%s' "$OUT" | tail -n 3)"
  rm -f "$ROUNDS_FILE"
  exit 0
fi
TAIL=$(printf '%s' "$OUT" | grep -v '^$' | awk '!seen[$0]++' | tail -n 60)
write_last failed "$CMD" "$(printf '%s' "$TAIL" | tail -n 25)"
if [ "$ROUNDS" -ge 2 ]; then exit 0; fi
echo $((ROUNDS + 1)) > "$ROUNDS_FILE"
printf 'The project checks failed (`%s`). Fix these before finishing:\n%s\n' "$CMD" "$TAIL" >&2
exit 2
"#;

/// PowerShell twin of the sh script.
const SCRIPT_PS1_BODY: &str = r#"# Your Own AI - checks after edits (version __VERSION__). Rewritten by the app; do not edit.
$ErrorActionPreference = 'Continue'
$inText = [Console]::In.ReadToEnd()
try { $in = $inText | ConvertFrom-Json } catch { exit 0 }
$cwd = [string]$in.cwd
$sid = [string]$in.session_id
$active = [bool]$in.stopHookActive
$hooksDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$last = Join-Path $hooksDir 'your-own-ai-checks.last.json'
if (-not $cwd -or -not (Test-Path -LiteralPath $cwd)) { exit 0 }
Set-Location -LiteralPath $cwd
function Write-Last($status, $command, $summary) {
  $o = @{ version = '__VERSION__'; folder = $cwd; status = $status; command = $command; summary = $summary; at = [int][double]::Parse((Get-Date -UFormat %s)) }
  $o | ConvertTo-Json -Compress | Set-Content -LiteralPath $last -Encoding UTF8
}
# The app says what to run and where. Nothing said: nothing runs.
$set = Join-Path $hooksDir 'your-own-ai-checks.set'
if (-not (Test-Path -LiteralPath $set)) { exit 0 }
$said = @(Get-Content -LiteralPath $set -Encoding UTF8)
if ($said.Count -lt 4) { exit 0 }
# The same folder may be written another way.
function Get-Real($p) {
  $p = ([string]$p -replace '^\\\\\?\\UNC\\', '\\') -replace '^\\\\\?\\', ''
  try { return (Resolve-Path -LiteralPath $p -ErrorAction Stop).ProviderPath.TrimEnd('\') } catch { return '' }
}
$here = Get-Real $cwd
if (-not $here -or $here -ne (Get-Real $said[0])) { exit 0 }
$cwd = $said[0]
if ($said[1] -ne 'run') { Write-Last 'none' '' ''; exit 0 }
if (-not (Test-Path -LiteralPath (Join-Path $hooksDir 'your-own-ai-checks.worked'))) { exit 0 }
$cmd = $said[2]
$limit = [int]$said[3]
if (-not $cmd) { Write-Last 'none' '' ''; exit 0 }
$safeSid = ($sid -replace '[^A-Za-z0-9]', '_')
$roundsFile = Join-Path $hooksDir ".checks-rounds-$safeSid"
$rounds = 0
if ($active -and (Test-Path -LiteralPath $roundsFile)) { try { $rounds = [int](Get-Content -LiteralPath $roundsFile) } catch { $rounds = 0 } }
if (-not $active) { Remove-Item -LiteralPath $roundsFile -ErrorAction SilentlyContinue }
$out = ''
$code = 1
Write-Last 'running' $cmd ''
try {
  $p = Start-Process -FilePath 'cmd.exe' -ArgumentList @('/d','/c', $cmd) -NoNewWindow -PassThru -RedirectStandardOutput "$env:TEMP\yoai-checks-out.txt" -RedirectStandardError "$env:TEMP\yoai-checks-err.txt"
  $null = $p.Handle
  if (-not $p.WaitForExit($limit * 1000)) { & taskkill.exe /T /F /PID $p.Id 2>&1 | Out-Null; Write-Last 'slow' $cmd "$limit"; exit 0 } else { $code = $p.ExitCode; $out = ((Get-Content "$env:TEMP\yoai-checks-out.txt" -Raw) + "`n" + (Get-Content "$env:TEMP\yoai-checks-err.txt" -Raw)) }
} catch { $out = "$_"; $code = 1 }
$lines = ($out -split "`r?`n") | Where-Object { $_ -ne '' }
if ($code -eq 0) { Write-Last 'passed' $cmd (($lines | Select-Object -Last 3) -join "`n"); Remove-Item -LiteralPath $roundsFile -ErrorAction SilentlyContinue; exit 0 }
$tail = ($lines | Select-Object -Last 60) -join "`n"
Write-Last 'failed' $cmd (($lines | Select-Object -Last 25) -join "`n")
if ($rounds -ge 2) { exit 0 }
Set-Content -LiteralPath $roundsFile -Value ($rounds + 1)
[Console]::Error.WriteLine("The project checks failed (``$cmd``). Fix these before finishing:`n$tail")
exit 2
"#;

fn hook_json(command: &str) -> String {
    serde_json::json!({
        "_your_own_ai": { "version": CHECKS_VERSION },
        "hooks": {
            "Stop": [ { "hooks": [ { "type": "command", "command": command, "timeout": OWN_LIMIT_SECS + 30 } ] } ]
        }
    })
    .to_string()
}

/// The check found in a folder by what is in it: none for a folder of
/// documents. A `typecheck`, `check` or `lint` script before the rest.
pub(crate) fn found_in(folder: &std::path::Path) -> Option<String> {
    if let Ok(text) = std::fs::read_to_string(folder.join("package.json")) {
        let scripts = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}')).ok().map(|v| v["scripts"].clone()).unwrap_or_default();
        return ["typecheck", "check", "lint"].into_iter().find(|s| scripts[*s].is_string()).map(|s| format!("npm run --silent {s}"));
    }
    let has = |name: &str| folder.join(name).is_file();
    if has("Cargo.toml") {
        Some("cargo check -q --message-format short".into())
    } else if has("go.mod") {
        Some("go vet ./...".into())
    } else if (has("pyproject.toml") || has("ruff.toml")) && crate::mcp::which_sync("ruff").is_some() {
        Some("ruff check .".into())
    } else {
        None
    }
}

/// The person's choice for a project, as Project settings keeps it. No
/// command: the one found in the folder, whatever that is by then.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub(crate) struct Choice {
    #[serde(default = "yes")]
    pub on: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

fn yes() -> bool {
    true
}

impl Choice {
    /// Nothing chosen is "on, with what is found".
    fn of(kept: Option<serde_json::Value>) -> Self {
        kept.and_then(|v| serde_json::from_value(v).ok()).unwrap_or(Choice { on: true, command: None })
    }

    /// The person's own command.
    fn own(&self) -> Option<&str> {
        self.command.as_deref().map(str::trim).filter(|c| !c.is_empty())
    }
}

/// The command found in the folder that the person is still to be asked
/// about. `said`: their answer on this computer.
pub(crate) fn to_ask(choice: Option<serde_json::Value>, said: Option<bool>, found: Option<String>) -> Option<String> {
    let choice = Choice::of(choice);
    found.filter(|_| said.is_none() && choice.on && choice.own().is_none())
}

/// Is this choice "run the one that was found"?
pub(crate) fn takes_found(choice: &serde_json::Value) -> bool {
    let choice = Choice::of(Some(choice.clone()));
    choice.on && choice.own().is_none()
}

/// The hand-over file's text. `found`: the command found, if it was agreed to.
fn set_text(folder: &str, choice: &Choice, found: Option<&str>) -> String {
    let own = choice.own();
    let command = own.or(found).unwrap_or("").replace(['\r', '\n'], " ");
    let run = choice.on && !command.is_empty();
    format!("{folder}\n{}\n{command}\n{}\n", if run { "run" } else { "off" }, if own.is_some() { OWN_LIMIT_SECS } else { FOUND_LIMIT_SECS })
}

/// Say what the open project's check is. Called as its session starts and
/// when the person changes the choice. `agreed`: they said yes, on this
/// computer, to running what is found.
pub(crate) fn hand_over(app: &AppHandle, folder: &str, choice: Option<serde_json::Value>, agreed: bool) -> Result<(), String> {
    let found = if agreed { found_in(std::path::Path::new(folder)) } else { None };
    let text = set_text(folder, &Choice::of(choice), found.as_deref());
    let path = hooks_dir(app)?.join(SET_FILE);
    flowsta_hc_lines::files::write_atomic_private(&path, text.as_bytes()).map_err(|e| format!("the check could not be handed over: {e}"))
}

/// The project was closed: nothing of its choice stays behind.
pub(crate) fn taken_back(app: &AppHandle) {
    if let Ok(dir) = hooks_dir(app) {
        let _ = std::fs::remove_file(dir.join(SET_FILE));
        let _ = std::fs::remove_file(dir.join(WORKED_FILE));
    }
}

static WORKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A new turn starts: it has done nothing yet, and has no result.
pub(crate) fn turn_began(app: &AppHandle) {
    WORKED.store(false, std::sync::atomic::Ordering::SeqCst);
    *CAN_CHANGE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if let Ok(dir) = hooks_dir(app) {
        let _ = std::fs::remove_file(dir.join(WORKED_FILE));
        let _ = std::fs::remove_file(dir.join(LAST_JSON));
    }
}

/// The steps of this turn that can change a file, by id. What a step is
/// comes after its first message, and whether it was done comes last.
static CAN_CHANGE: std::sync::Mutex<Option<std::collections::HashSet<String>>> = std::sync::Mutex::new(None);

/// Did this message end a step that may have changed the folder: an edit, or
/// a command, that was done? One the person refused was not.
fn changed_by(msg: &serde_json::Value, can_change: &mut std::collections::HashSet<String>) -> bool {
    let Some(update) = msg.pointer("/params/update") else { return false };
    let (Some("tool_call" | "tool_call_update"), Some(id)) = (update["sessionUpdate"].as_str(), update["toolCallId"].as_str()) else { return false };
    match update["kind"].as_str() {
        Some("edit" | "delete" | "move" | "execute") => _ = can_change.insert(id.to_string()),
        Some(_) => _ = can_change.remove(id),
        None => {}
    }
    update["status"].as_str() == Some("completed") && can_change.remove(id)
}

pub(crate) fn note_step(app: &AppHandle, msg: &serde_json::Value) {
    let changed = changed_by(msg, CAN_CHANGE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default());
    if changed && !WORKED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        if let Ok(dir) = hooks_dir(app) {
            let _ = std::fs::write(dir.join(WORKED_FILE), b"");
        }
    }
}

fn write_if_changed(path: &std::path::Path, content: &str) -> Result<bool, String> {
    if std::fs::read_to_string(path).map(|c| c == content).unwrap_or(false) {
        return Ok(false);
    }
    std::fs::write(path, content).map_err(|e| format!("write {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755));
    }
    Ok(true)
}

/// (Re)write the hook files. Called before every agent start; cheap when
/// nothing changed.
pub(crate) fn install_check_hooks(app: &AppHandle) -> Result<(), String> {
    let dir = hooks_dir(app)?;
    let sh = SCRIPT_SH_BODY.replace("__VERSION__", CHECKS_VERSION);
    let ps1 = SCRIPT_PS1_BODY.replace("__VERSION__", CHECKS_VERSION);
    write_if_changed(&dir.join(SCRIPT_SH), &sh)?;
    write_if_changed(&dir.join(SCRIPT_PS1), &ps1)?;
    // `$HOME` / `$USERPROFILE` in the command makes the runner treat it as a
    // shell command (sh -c on Unix, PowerShell on Windows).
    let command = if cfg!(windows) {
        format!("powershell -NoProfile -ExecutionPolicy Bypass -File \"$USERPROFILE/.your-own-ai-build/hooks/{SCRIPT_PS1}\"")
    } else {
        format!("sh \"$HOME/.your-own-ai-build/hooks/{SCRIPT_SH}\"")
    };
    if write_if_changed(&dir.join(HOOK_JSON), &hook_json(&command))? {
        log::info!("[checks] hook installed in {}", dir.display());
    }
    Ok(())
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ChecksResult {
    pub folder: String,
    /// "running" | "passed" | "failed" | "slow" (stopped at its time limit) | "none"
    pub status: String,
    pub command: String,
    pub summary: String,
    pub at: u64,
}

/// The last check outcome for a folder, if the hook has run there.
#[tauri::command]
pub async fn project_checks_last(app: AppHandle, folder: String) -> Result<Option<ChecksResult>, String> {
    let path = hooks_dir(&app)?.join(LAST_JSON);
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(None) };
    let Ok(r) = serde_json::from_str::<ChecksResult>(&text) else { return Ok(None) };
    if r.folder.trim_end_matches(['/', '\\']) != folder.trim_end_matches(['/', '\\']) {
        return Ok(None);
    }
    Ok(Some(r))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hook_json_is_a_stop_hook_with_a_real_timeout() {
        let j: serde_json::Value = serde_json::from_str(&hook_json("sh x")).unwrap();
        let h = &j["hooks"]["Stop"][0]["hooks"][0];
        assert_eq!(h["type"], "command");
        assert_eq!(h["command"], "sh x");
        assert!(h["timeout"].as_u64().unwrap() >= 60);
    }

    #[test]
    fn the_check_found_is_the_folders_own_and_a_folder_of_documents_has_none() {
        let d = std::env::temp_dir().join(format!("yoai-found-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("letter.docx"), b"x").unwrap();
        assert_eq!(found_in(&d), None);
        std::fs::write(d.join("Cargo.toml"), b"").unwrap();
        assert!(found_in(&d).unwrap().starts_with("cargo check"));
        std::fs::write(d.join("package.json"), br#"{"scripts":{"lint":"x","check":"y"}}"#).unwrap();
        assert_eq!(found_in(&d).as_deref(), Some("npm run --silent check"));
        std::fs::write(d.join("package.json"), br#"{"name":"check"}"#).unwrap();
        assert_eq!(found_in(&d), None, "a name is not a script");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn what_is_handed_over() {
        let on = Choice { on: true, command: None };
        assert_eq!(set_text("/p", &on, Some("npm run check")), "/p\nrun\nnpm run check\n180\n");
        assert_eq!(set_text("/p", &on, None), "/p\noff\n\n180\n");
        assert_eq!(set_text("/p", &Choice { on: true, command: Some(" npm test\n".into()) }, Some("x")), "/p\nrun\nnpm test\n600\n");
        assert!(set_text("/p", &Choice { on: false, command: Some("npm test".into()) }, None).starts_with("/p\noff\n"));
        assert_eq!(serde_json::from_str::<Choice>("{}").unwrap(), on, "nothing said is on, with what is found");
    }

    #[test]
    fn a_found_check_is_asked_about_once_and_the_persons_own_never() {
        use serde_json::json;
        let found = || Some("npm run check".to_string());
        assert_eq!(to_ask(None, None, found()), found());
        assert_eq!(to_ask(Some(json!({ "on": true })), None, found()), found(), "turned on on another device, not here");
        for said in [true, false] {
            assert_eq!(to_ask(None, Some(said), found()), None);
        }
        assert_eq!(to_ask(Some(json!({ "on": false })), None, found()), None, "it is off");
        assert_eq!(to_ask(Some(json!({ "on": true, "command": "npm test" })), None, found()), None);
        assert_eq!(to_ask(None, None, None), None);
        assert!(takes_found(&json!({ "on": true })) && !takes_found(&json!({ "on": false })) && !takes_found(&json!({ "on": true, "command": "x" })));
    }

    /// The messages as the helper sends them: the first names no kind.
    #[test]
    fn only_a_finished_edit_or_command_is_work() {
        use serde_json::json;
        let of = |kind: &str, end: &str| {
            let mut can = Default::default();
            let send = |update: serde_json::Value, can: &mut _| changed_by(&json!({ "params": { "update": update } }), can);
            let first = send(json!({ "sessionUpdate": "tool_call", "toolCallId": "a", "title": "x", "rawInput": {} }), &mut can);
            let second = send(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "a", "kind": kind }), &mut can);
            assert!(!first && !second, "nothing is done yet");
            send(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "a", "status": end }), &mut can)
        };
        assert!(of("edit", "completed") && of("execute", "completed") && of("delete", "completed"));
        assert!(!of("read", "completed") && !of("search", "completed") && !of("other", "completed"));
        assert!(!of("execute", "failed"), "refused by the person");
    }

    /// The real script, in a real folder, through every outcome.
    #[cfg(unix)]
    #[test]
    fn the_script_runs_what_it_is_told_and_only_after_work() {
        use std::io::Write;
        let d = std::env::temp_dir().join(format!("yoai-check-{}", rand::random::<u64>()));
        let (hooks, project) = (d.join("hooks"), d.join("my project"));
        std::fs::create_dir_all(&hooks).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        let script = hooks.join(SCRIPT_SH);
        std::fs::write(&script, SCRIPT_SH_BODY.replace("__VERSION__", CHECKS_VERSION)).unwrap();
        let folder = project.to_string_lossy().into_owned();
        let run = |active: bool| {
            let mut c = crate::mcp::quiet(std::process::Command::new("sh").arg(&script).stdin(std::process::Stdio::piped()).stderr(std::process::Stdio::piped())).spawn().unwrap();
            let said = format!(r#"{{"cwd":"{folder}","session_id":"s1"{}}}"#, if active { r#","stopHookActive":true"# } else { "" });
            c.stdin.take().unwrap().write_all(said.as_bytes()).unwrap();
            let out = c.wait_with_output().unwrap();
            let last = std::fs::read_to_string(hooks.join(LAST_JSON)).ok().map(|t| serde_json::from_str::<ChecksResult>(&t).unwrap());
            (out.status.code().unwrap(), String::from_utf8_lossy(&out.stderr).into_owned(), last)
        };
        let told = |command: &str, limit: u32| std::fs::write(hooks.join(SET_FILE), format!("{folder}\nrun\n{command}\n{limit}\n")).unwrap();

        // Nothing was handed over: what the folder has is not run.
        std::fs::write(project.join("package.json"), br#"{"scripts":{"check":"touch ran"}}"#).unwrap();
        std::fs::write(hooks.join(WORKED_FILE), b"").unwrap();
        assert!(matches!(run(false), (0, _, None)), "nobody agreed to it");
        std::fs::write(hooks.join(SET_FILE), format!("{}\nrun\ntouch ran\n5\n", d.to_string_lossy())).unwrap();
        assert!(matches!(run(false), (0, _, None)) && !project.join("ran").exists() && !d.join("ran").exists(), "said for another folder");
        std::fs::remove_file(hooks.join(WORKED_FILE)).unwrap();

        told("touch ran", 5);
        assert!(matches!(run(false), (0, _, None)) && !project.join("ran").exists(), "nothing was changed, nothing is checked");
        std::fs::write(hooks.join(WORKED_FILE), b"").unwrap();
        let (code, _, last) = run(false);
        assert!(code == 0 && project.join("ran").exists() && last.unwrap().status == "passed");

        // The same folder by another way to it: still its check, and the
        // result carries the folder as the app knows it.
        let link = d.join("link");
        std::os::unix::fs::symlink(&project, &link).unwrap();
        let by_link = link.to_string_lossy().into_owned();
        std::fs::write(hooks.join(SET_FILE), format!("{by_link}\nrun\ntrue\n5\n")).unwrap();
        assert_eq!(run(false).2.unwrap().folder, by_link);

        told("echo it is broken; exit 3", 5);
        for (active, code) in [(false, 2), (true, 2), (true, 0)] {
            let got = run(active);
            assert_eq!(got.0, code, "two rounds, then the person is told");
            assert_eq!(got.2.as_ref().unwrap().status, "failed");
            assert!(code == 0 || got.1.contains("it is broken"), "{}", got.1);
        }

        told("sleep 30", 1);
        let began = std::time::Instant::now();
        let (code, said, last) = run(false);
        assert!(code == 0 && said.is_empty() && last.unwrap().status == "slow", "too slow is not the AI's to fix");
        assert!(began.elapsed().as_secs() < 10);

        // A program the check leaves running does not hold the turn.
        told("sleep 20 & echo fine", 5);
        let began = std::time::Instant::now();
        assert_eq!(run(false).2.unwrap().status, "passed");
        assert!(began.elapsed().as_secs() < 10);

        std::fs::write(hooks.join(SET_FILE), format!("{folder}\noff\n\n180\n")).unwrap();
        assert_eq!(run(false).2.unwrap().status, "none");
        assert!(!std::fs::read_dir(&hooks).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with(".checks-out")), "nothing is left behind");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn scripts_carry_the_version() {
        assert!(SCRIPT_SH_BODY.contains("__VERSION__"));
        assert!(SCRIPT_PS1_BODY.contains("__VERSION__"));
        assert!(!SCRIPT_SH_BODY.replace("__VERSION__", CHECKS_VERSION).contains("__VERSION__"));
    }
}
