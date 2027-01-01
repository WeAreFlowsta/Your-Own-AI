//! Add-ons > Tools: MCP servers an AI may use in a project session.
//!
//! An MCP server is a program (or a local HTTP endpoint) that offers tools -
//! Blender, a browser, a 3D printer, a smart home. The list lives in
//! `~/.your-own-ai-build/mcp-servers.json`; which servers an AI carries is
//! chosen on the AI (like skills), and the bridge hands exactly those to the
//! agent on `session/new` next to our own project-memory server. Nothing
//! here starts a server: the agent launches it for the session and every
//! tool call goes through the same approval step as a file edit.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

/// A setting a tool asks for. The listing describes it; the person fills it
/// in on Add; the app keeps it on this device (secrets encrypted with the
/// same key that protects transcripts). `where_` says how the value reaches
/// the server: "env" (default), "arg" (replaces `${KEY}` in args/command/url),
/// or "header:<Name>" for the http transport.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ConfigField {
    pub key: String,
    #[serde(default)]
    pub label: String,
    /// "url" | "secret" | "text" | "path" | "toggle" (stored "on" / "off";
    /// on stands for `on_value`, off for nothing)
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub hint: String,
    #[serde(default, rename = "where")]
    pub where_: String,
    /// Put in front of the value on the way out ("Bearer " for a token header).
    #[serde(default)]
    pub prefix: String,
    /// What a "toggle" stands for when it is on (an argument such as
    /// `--read-only`, or an env value such as `true`).
    #[serde(default)]
    pub on_value: String,
    /// The value used until the person sets one ("on" for a toggle that
    /// ships on - a safety switch does).
    #[serde(default)]
    pub default: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct McpServer {
    /// Key the AI refers to; lowercase `a-z0-9-`.
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// "stdio" (a program we launch) | "http" (a local streamable-HTTP endpoint)
    pub transport: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Settings the tool asks for (from its listing).
    #[serde(default)]
    pub config: Vec<ConfigField>,
    /// Filled-in values for non-secret settings; secrets live encrypted apart.
    #[serde(default)]
    pub values: HashMap<String, String>,
    /// Where it came from: "manual" | "directory:<id>" | a preset id.
    #[serde(default)]
    pub source: String,
    /// How to use it well, from the listing - handed to the agent at the
    /// start of every project session that carries this tool.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub guidance: String,
    /// The clone this tool runs from (`~/<dest>`), when the app fetched it -
    /// what "Check for updates" looks at. Never checked without a click.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetch_dir: Option<String>,
    /// Which of its settings mean "also keep this folder in the AI's
    /// documents": the CARD says so, the app does not know key names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<SyncDecl>,
    /// Checks the card declares for its Set up list (is something listening
    /// on a local port, a named built-in helper). Opaque here: the page reads
    /// them and calls the matching generic command.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<serde_json::Value>,
    /// What the person should know about the tool's own download when there
    /// is no fetch step (a launcher fetches it on first use).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub first_use: String,
    /// Things a person says when they want this tool - the chat's tools
    /// gate compares a message with these (a card's data; a hand-added
    /// tool's from its form).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub examples: Vec<String>,
    #[serde(default)]
    pub added_at: u64,
}

/// The two settings of a tool that together mean "keep this folder in sync".
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SyncDecl {
    /// The setting that holds the folder.
    pub path: String,
    /// The toggle that switches it on.
    pub switch: String,
}

fn store_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = crate::agent_bridge::helper_home(app)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create agent folder: {e}"))?;
    Ok(dir.join("mcp-servers.json"))
}

pub(crate) fn load(app: &AppHandle) -> Result<Vec<McpServer>, String> {
    let p = store_path(app)?;
    if !p.is_file() {
        return Ok(vec![]);
    }
    let text = std::fs::read_to_string(&p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
    let mut list = serde_json::from_str::<Vec<McpServer>>(&text).map_err(|e| format!("mcp-servers.json is not valid: {e}"))?;
    // Entries saved before the program/arguments split existed.
    for s in &mut list {
        split_program_line(s);
    }
    Ok(list)
}

/// A whole line pasted as the program ("npx -y @playwright/mcp@latest") is
/// the natural thing to do: the first word is the program and the rest
/// lead the arguments. Left as one string, the launcher check reads
/// "mcp@latest" and the program lookup fails on a name with spaces.
fn split_program_line(server: &mut McpServer) {
    if server.transport != "stdio" {
        return;
    }
    let line = server.command.clone().unwrap_or_default();
    if !line.trim().contains(char::is_whitespace) {
        return;
    }
    let mut words: Vec<String> = line.split_whitespace().map(String::from).collect();
    if words.is_empty() {
        return;
    }
    let program = words.remove(0);
    words.extend(server.args.drain(..));
    server.command = Some(program);
    server.args = words;
}

fn save(app: &AppHandle, list: &[McpServer]) -> Result<(), String> {
    let p = store_path(app)?;
    let text = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    std::fs::write(&p, text).map_err(|e| format!("cannot write {}: {e}", p.display()))
}

// --- secrets: `<app data>/mcp-secrets.json` = secretbox of a JSON map
// "<server>:<KEY>" -> value, under the user's transcript data key.
fn secrets_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = crate::profile::root(&app).map_err(|e| format!("cannot resolve app data dir: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create app data dir: {e}"))?;
    Ok(dir.join("mcp-secrets.json"))
}
fn secrets_key(app: &AppHandle) -> Result<[u8; 32], String> {
    let dir = crate::profile::root(&app).map_err(|e| format!("cannot resolve app data dir: {e}"))?;
    crate::transcript_crypto::ensure_recovery_material(&dir)?.data_key()
}
fn secrets_load(app: &AppHandle) -> Result<HashMap<String, String>, String> {
    let p = secrets_path(app)?;
    if !p.is_file() {
        return Ok(HashMap::new());
    }
    #[derive(Deserialize)]
    struct Sealed { nonce: String, cipher: String }
    let sealed: Sealed = serde_json::from_str(&std::fs::read_to_string(&p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::STANDARD;
    let nonce = b64.decode(sealed.nonce).map_err(|e| e.to_string())?;
    let cipher = b64.decode(sealed.cipher).map_err(|e| e.to_string())?;
    let plain = crate::transcript_crypto::decrypt(&secrets_key(app)?, &nonce, &cipher)?;
    serde_json::from_slice(&plain).map_err(|e| e.to_string())
}
fn secrets_save(app: &AppHandle, map: &HashMap<String, String>) -> Result<(), String> {
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::STANDARD;
    let plain = serde_json::to_vec(map).map_err(|e| e.to_string())?;
    let (nonce, cipher) = crate::transcript_crypto::encrypt(&secrets_key(app)?, &plain)?;
    let text = serde_json::to_string(&json!({ "nonce": b64.encode(nonce), "cipher": b64.encode(cipher) })).map_err(|e| e.to_string())?;
    std::fs::write(secrets_path(app)?, text).map_err(|e| e.to_string())
}

/// `${KEY}` -> value, for every known value.
fn fill(template: &str, vals: &HashMap<String, String>) -> String {
    let mut out = template.to_string();
    for (k, v) in vals {
        out = out.replace(&format!("${{{k}}}"), v);
    }
    out
}

/// `~/x` -> the user's home; presets store paths that way so one entry
/// works on every machine.
fn expand_home(app: &AppHandle, v: &str) -> String {
    if let Some(rest) = v.strip_prefix("~/") {
        if let Ok(home) = app.path().home_dir() {
            return home.join(rest).to_string_lossy().to_string();
        }
    }
    v.to_string()
}

/// A bare program name -> its full path when we can find it (see
/// `mcp_which`); otherwise unchanged and the agent's own PATH decides.
fn resolve_program(cmd: &str) -> String {
    if cmd.contains('/') || cmd.contains('\\') {
        return cmd.to_string();
    }
    which_sync(cmd).unwrap_or_else(|| cmd.to_string())
}

/// A fingerprint of how these tools would be launched RIGHT NOW: program,
/// arguments, address, settings (secrets included, hashed - never returned).
/// The agent fixes its tools when a session starts, so a session remembers
/// the fingerprint it started with; when it no longer matches - a switch
/// flipped, a folder changed, a token replaced - the next message opens a
/// fresh session instead of talking to tools set up the old way.
#[tauri::command]
pub fn mcp_tools_signature(app: AppHandle, names: Vec<String>) -> String {
    use sha2::{Digest, Sha256};
    let (entries, skipped) = acp_entries_checked(&app, &names);
    let mut h = Sha256::new();
    h.update(serde_json::to_vec(&entries).unwrap_or_default());
    for t in &skipped {
        h.update(t.name.as_bytes());
        h.update(t.reason.as_bytes());
    }
    hex::encode(&h.finalize()[..8])
}

/// Would this tool join a session started right now - and if not, why? The
/// same decision a session makes (`entry_for`), without starting one, so a
/// Set up list can end on an honest "Ready" or say exactly what is missing.
#[derive(Serialize, Clone, Debug)]
pub struct Readiness {
    pub ready: bool,
    pub reason: String,
    /// Its program was found on this computer (stdio tools).
    pub program_found: bool,
    /// The tool's own download is on this computer (true for a tool that has
    /// none). Adding a tool fetches nothing; its Set up list does.
    pub fetched: bool,
}

#[tauri::command]
pub fn mcp_readiness(app: AppHandle, name: String) -> Result<Readiness, String> {
    let list = load(&app)?;
    let Some(server) = list.iter().find(|s| s.name == name) else { return Err("no such tool".into()) };
    let secrets = secrets_load(&app).unwrap_or_default();
    let program_found = match (server.transport.as_str(), server.command.as_deref()) {
        ("stdio", Some(cmd)) => which_sync(&expand_home(&app, cmd)).is_some(),
        _ => true,
    };
    let fetched = match server.fetch_dir.as_deref() {
        Some(dir) => PathBuf::from(expand_home(&app, dir)).is_dir(),
        None => true,
    };
    Ok(match entry_for(server, &secrets) {
        Err(reason) => Readiness { ready: false, reason, program_found, fetched },
        Ok(_) if !fetched => Readiness { ready: false, reason: "the tool is not fetched yet".into(), program_found, fetched },
        Ok(_) if !program_found => Readiness {
            ready: false,
            reason: format!("{} was not found on this computer", server.command.clone().unwrap_or_default()),
            program_found,
            fetched,
        },
        Ok(_) => Readiness { ready: true, reason: String::new(), program_found, fetched },
    })
}

/// Is something listening on this port ON THIS COMPUTER? A card's declared
/// check ("the program is open with its add-on loaded"). Loopback only - the
/// port is the card's, the host never is.
#[tauri::command]
pub fn mcp_check_port(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        std::time::Duration::from_millis(400),
    )
    .is_ok()
}

/// A tool that was asked for but cannot join the session, and why - said on
/// the turn, not only in the log (a tool that silently is not there reads as
/// an AI that cannot do what its card promises).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SkippedTool {
    pub name: String,
    pub reason: String,
}

/// ACP `session/new` entries for the named servers (unknown names are
/// skipped, never an error - an AI may reference a server that was removed).
/// A tool in the log: ours and the well-known ones by name, one the person
/// added and named as a number.
pub(crate) fn name_for_the_log(name: &str) -> String {
    const KNOWN: &[&str] = &["project-memory", "page-reader", "playwright", "blender", "obsidian", "logseq"];
    if KNOWN.contains(&name) { name.to_string() } else { crate::report_scrub::nth("tool", name) }
}

pub(crate) fn acp_entries(app: &AppHandle, names: &[String]) -> Vec<Value> {
    acp_entries_checked(app, names).0
}

pub(crate) fn acp_entries_checked(app: &AppHandle, names: &[String]) -> (Vec<Value>, Vec<SkippedTool>) {
    let Ok(list) = load(app) else { return (vec![], vec![]) };
    let secrets = secrets_load(app).unwrap_or_default();
    let mut skipped = Vec::new();
    let entries = names
        .iter()
        .filter_map(|n| list.iter().find(|s| &s.name == n))
        .filter_map(|s| match entry_for(s, &secrets) {
            Ok(mut e) => {
                if let Some(cmd) = e.get("command").and_then(Value::as_str).map(str::to_string) {
                    e["command"] = json!(resolve_program(&expand_home(app, &cmd)));
                }
                if let Some(args) = e.get("args").and_then(Value::as_array).cloned() {
                    e["args"] = json!(args.iter().filter_map(Value::as_str).map(|a| expand_home(app, a)).collect::<Vec<_>>());
                }
                Some(e)
            }
            Err(reason) => {
                log::warn!("[mcp] {} left out of the session: {reason}", name_for_the_log(&s.name));
                skipped.push(SkippedTool { name: s.name.clone(), reason });
                None
            }
        })
        .collect();
    (entries, skipped)
}

/// One server's session entry, settings filled in. Pure: no disk, no app.
fn entry_for(s: &McpServer, secrets: &HashMap<String, String>) -> Result<Value, String> {
    // Every value the tool asked for: what the person set, else the default.
    let mut vals = s.values.clone();
    for f in &s.config {
        if f.kind == "secret" {
            if let Some(v) = secrets.get(&format!("{}:{}", s.name, f.key)) {
                vals.insert(f.key.clone(), v.clone());
            }
        }
        if !vals.contains_key(&f.key) && !f.default.is_empty() {
            vals.insert(f.key.clone(), f.default.clone());
        }
        // A toggle is stored as "on" / "off" (an empty value cannot be
        // stored, and "never set" must mean the default, not off). On stands
        // for `on_value`; off fills its `${KEY}` with nothing.
        if f.kind == "toggle" {
            let on = vals.get(&f.key).map(|v| v == "on").unwrap_or(false);
            vals.insert(f.key.clone(), if on { f.on_value.clone() } else { String::new() });
        }
    }
    if let Some(missing) = s.config.iter().find(|f| f.required && vals.get(&f.key).map(|v| v.trim().is_empty()).unwrap_or(true)) {
        let label = if missing.label.is_empty() { missing.key.as_str() } else { missing.label.as_str() };
        return Err(format!("it needs a setting first: {label}"));
    }
    let mut env: Vec<Value> = s.env.iter().map(|(k, v)| json!({ "name": k, "value": v })).collect();
    let mut headers: Vec<Value> = vec![];
    for f in &s.config {
        let Some(v) = vals.get(&f.key) else { continue };
        if v.is_empty() {
            continue;
        }
        let v = format!("{}{}", f.prefix, v);
        if let Some(h) = f.where_.strip_prefix("header:") {
            headers.push(json!({ "name": h, "value": v }));
        } else if f.where_ != "arg" && f.where_ != "app" {
            // "app" = a setting for this app about the tool (keep the vault
            // in sync), never handed to the tool.
            env.push(json!({ "name": f.key, "value": v }));
        }
    }
    match s.transport.as_str() {
        "stdio" => Ok(json!({
            "name": s.name,
            "command": fill(&s.command.clone().unwrap_or_default(), &vals),
            // An argument that filled to nothing (a toggle that is off) is
            // not passed as an empty argument.
            "args": s.args.iter().map(|a| fill(a, &vals)).filter(|a| !a.trim().is_empty()).collect::<Vec<_>>(),
            "env": env,
        })),
        "http" => {
            let url = fill(&s.url.clone().unwrap_or_default(), &vals);
            // The rule is checked again on the address as it will be USED: a
            // template passes at add time because its value is not known yet.
            if url.contains("${") || !is_local_or_lan(&url) {
                return Err("its address is not on this computer or your own network".into());
            }
            Ok(json!({ "type": "http", "name": s.name, "url": url, "headers": headers }))
        }
        other => Err(format!("unknown transport {other}")),
    }
}

/// Local, LAN, or a template the person's settings fill in - never the
/// open internet (a tool server is something on your machine or your network).
fn is_local_or_lan(url: &str) -> bool {
    if url.contains("${") {
        return true;
    }
    let Some(rest) = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://")) else { return false };
    let host = rest.split(['/', ':']).next().unwrap_or("").to_lowercase();
    host == "localhost"
        || host.ends_with(".local")
        || host.ends_with(".lan")
        || host.ends_with(".home")
        || host.starts_with("127.")
        || host.starts_with("10.")
        || host.starts_with("192.168.")
        || (host.starts_with("172.") && host.split('.').nth(1).and_then(|s| s.parse::<u8>().ok()).map(|n| (16..=31).contains(&n)).unwrap_or(false))
}

#[tauri::command]
pub async fn mcp_list(app: AppHandle) -> Result<Vec<McpServer>, String> {
    load(&app)
}

#[tauri::command]
pub async fn mcp_add(app: AppHandle, server: McpServer) -> Result<Vec<McpServer>, String> {
    let name = crate::skills::normalize_name(&server.name);
    if name.is_empty() {
        return Err("give the server a name".into());
    }
    match server.transport.as_str() {
        "stdio" => {
            if server.command.as_deref().unwrap_or("").trim().is_empty() {
                return Err("a program to run is needed".into());
            }
        }
        "http" => {
            let url = server.url.as_deref().unwrap_or("").trim();
            if !is_local_or_lan(url) {
                return Err("only servers on this computer or your own network can be added here".into());
            }
        }
        _ => return Err("transport must be stdio or http".into()),
    }
    let mut list = load(&app)?;
    let previous_values = list.iter().find(|s| s.name == name).map(|s| s.values.clone()).unwrap_or_default();
    list.retain(|s| s.name != name);
    let mut server = server;
    split_program_line(&mut server);
    for (k, v) in previous_values {
        server.values.entry(k).or_insert(v);
    }
    let added_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    list.push(McpServer { name, added_at, ..server });
    list.sort_by(|a, b| a.name.cmp(&b.name));
    save(&app, &list)?;
    Ok(list)
}

#[tauri::command]
pub async fn mcp_remove(app: AppHandle, name: String) -> Result<Vec<McpServer>, String> {
    let mut list = load(&app)?;
    list.retain(|s| s.name != name);
    save(&app, &list)?;
    Ok(list)
}

/// Is `program` on this machine's PATH (or an existing path)? The page uses
/// it to say "needs uv - install it" before anyone hits a dead session.
#[tauri::command]
pub async fn mcp_which(program: String) -> Result<Option<String>, String> {
    Ok(which_sync(&program))
}

/// A tool call (git, powershell, cmd, Blender) that must not flash a console
/// window on Windows: the app is a GUI process, so every console child gets
/// a window of its own unless told otherwise.
pub(crate) fn quiet(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    // Nor does it inherit the webview's platform fix (Linux, NVIDIA).
    crate::webview_env::strip(cmd)
}

/// git in a person's folder. A folder's own settings can name a program for
/// git to start at every look at its files (`core.fsmonitor`); ours never do.
pub(crate) const GIT_PLAIN: [&str; 2] = ["-c", "core.fsmonitor=false"];

pub(crate) fn git_in(folder: &std::path::Path) -> Option<std::process::Command> {
    let mut command = std::process::Command::new(which_sync("git")?);
    quiet(&mut command).args(GIT_PLAIN).arg("-C").arg(folder);
    Some(command)
}

pub(crate) fn which_sync(program: &str) -> Option<String> {
    let p = program.trim();
    if p.is_empty() {
        return None;
    }
    if std::path::Path::new(p).is_file() {
        return Some(p.to_string());
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|v| std::env::split_paths(&v).collect()).unwrap_or_default();
    // Installers put things where a freshly started app may not look yet.
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home = PathBuf::from(home);
        for extra in [".local/bin", ".cargo/bin", ".bun/bin"] {
            dirs.push(home.join(extra));
        }
    }
    for extra in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
        dirs.push(PathBuf::from(extra));
    }
    if cfg!(windows) {
        if let Ok(lad) = std::env::var("LOCALAPPDATA") {
            dirs.push(PathBuf::from(&lad).join("Programs").join("Git").join("cmd"));
            dirs.push(PathBuf::from(&lad).join("Microsoft").join("WinGet").join("Links"));
            dirs.push(PathBuf::from(&lad).join("Programs").join("uv"));
            dirs.push(PathBuf::from(&lad).join("uv"));
            dirs.push(PathBuf::from(&lad).join("Programs").join("Python").join("Launcher"));
        }
        if let Some(up) = std::env::var_os("USERPROFILE") {
            dirs.push(PathBuf::from(&up).join(".local").join("bin"));
            dirs.push(PathBuf::from(&up).join(".cargo").join("bin"));
        }
        if let Ok(pf) = std::env::var("ProgramFiles") {
            dirs.push(PathBuf::from(&pf).join("Git").join("cmd"));
            dirs.push(PathBuf::from(&pf).join("nodejs"));
        }
    }
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT".into())
            .split(';')
            .map(|s| s.to_lowercase())
            .collect()
    } else {
        vec![String::new()]
    };
    for dir in dirs {
        for ext in &exts {
            let cand = dir.join(format!("{p}{ext}"));
            if cand.is_file() {
                return Some(cand.to_string_lossy().to_string());
            }
        }
    }
    None
}

/// Fetch a server's source with git into `~/<dest>` (a preset's one download,
/// always behind a button that says what and from where). Returns the path.
#[tauri::command]
pub async fn mcp_fetch_git(app: AppHandle, url: String, dest: String) -> Result<String, String> {
    if !(url.starts_with("https://") && !url.contains("..")) {
        return Err("only https git URLs".into());
    }
    let dest = dest.trim().trim_start_matches("~/").to_string();
    if dest.is_empty() || dest.contains("..") || dest.starts_with('/') {
        return Err("destination must be a folder name under your home".into());
    }
    let home = app.path().home_dir().map_err(|e| format!("cannot resolve home dir: {e}"))?;
    let target = home.join(&dest);
    let target_s = target.to_string_lossy().to_string();
    // Just-installed Git is not on the PATH this process was launched with;
    // the same lookup that gave the green tick finds it.
    let git = which_sync("git").ok_or("git was not found - install it, then try again")?;
    let out = if target.join(".git").is_dir() {
        quiet(std::process::Command::new(&git).args(["-C", &target_s, "pull", "--ff-only"])).output()
    } else {
        quiet(std::process::Command::new(&git).args(["clone", "--depth", "1", &url, &target_s])).output()
    }
    .map_err(|e| format!("git could not run: {e}"))?;
    if !out.status.success() {
        return Err(format!("git failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(target_s)
}

/// How this machine can get a program a tool needs. `run` = the app can do
/// it here (an official installer script, or the system's package manager);
/// `terminal` = we open the person's terminal with the exact command (it
/// needs their password or an interactive step); `link` = a download page.
#[derive(Serialize, Clone, Debug)]
pub struct RequirementPlan {
    pub mode: String,
    pub command: String,
    pub note: String,
}

fn has(program: &str) -> bool {
    which_sync(program).is_some()
}

#[tauri::command]
pub async fn mcp_requirement_plan(program: String) -> Result<RequirementPlan, String> {
    let p = program.trim().to_lowercase();
    let plan = |mode: &str, command: &str, note: &str| RequirementPlan { mode: mode.into(), command: command.into(), note: note.into() };
    let winget = cfg!(windows) && has("winget");
    let brew = cfg!(target_os = "macos") && has("brew");
    let apt = cfg!(target_os = "linux") && has("apt-get");
    let dnf = cfg!(target_os = "linux") && has("dnf");
    let pacman = cfg!(target_os = "linux") && has("pacman");
    Ok(match p.as_str() {
        "uv" | "uvx" => {
            if cfg!(windows) {
                plan("run", "powershell -NoProfile -ExecutionPolicy ByPass -c \"irm https://astral.sh/uv/install.ps1 | iex\"", "Runs uv's official installer from astral.sh into your user folder. No admin rights needed.")
            } else {
                plan("run", "curl -LsSf https://astral.sh/uv/install.sh | sh", "Runs uv's official installer from astral.sh into ~/.local/bin. No admin rights needed.")
            }
        }
        "git" => {
            if winget { plan("run", "winget install --id Git.Git -e --source winget --accept-package-agreements --accept-source-agreements", "Installs Git with winget, Windows' own package manager.") }
            else if cfg!(target_os = "macos") { plan("terminal", "xcode-select --install", "macOS installs Git with its command line tools - a system dialog asks you to confirm.") }
            else if apt { plan("terminal", "sudo apt-get install -y git", "Needs your password, so it runs in your terminal.") }
            else if dnf { plan("terminal", "sudo dnf install -y git", "Needs your password, so it runs in your terminal.") }
            else if pacman { plan("terminal", "sudo pacman -S --noconfirm git", "Needs your password, so it runs in your terminal.") }
            else { plan("link", "https://git-scm.com/downloads", "Download Git from git-scm.com.") }
        }
        "node" | "npx" | "npm" => {
            if winget { plan("run", "winget install --id OpenJS.NodeJS.LTS -e --source winget --accept-package-agreements --accept-source-agreements", "Installs Node.js LTS with winget, Windows' own package manager.") }
            else if brew { plan("run", "brew install node", "Installs Node.js with Homebrew.") }
            else if apt { plan("terminal", "sudo apt-get install -y nodejs npm", "Needs your password, so it runs in your terminal.") }
            else if dnf { plan("terminal", "sudo dnf install -y nodejs npm", "Needs your password, so it runs in your terminal.") }
            else if pacman { plan("terminal", "sudo pacman -S --noconfirm nodejs npm", "Needs your password, so it runs in your terminal.") }
            else { plan("link", "https://nodejs.org/en/download", "Download Node.js from nodejs.org.") }
        }
        "python" | "python3" => {
            if winget { plan("run", "winget install --id Python.Python.3.12 -e --source winget --accept-package-agreements --accept-source-agreements", "Installs Python 3.12 with winget, Windows' own package manager.") }
            else if brew { plan("run", "brew install python", "Installs Python with Homebrew.") }
            else if apt { plan("terminal", "sudo apt-get install -y python3 python3-venv python3-pip", "Needs your password, so it runs in your terminal.") }
            else if dnf { plan("terminal", "sudo dnf install -y python3 python3-pip", "Needs your password, so it runs in your terminal.") }
            else if pacman { plan("terminal", "sudo pacman -S --noconfirm python python-pip", "Needs your password, so it runs in your terminal.") }
            else { plan("link", "https://www.python.org/downloads/", "Download Python from python.org.") }
        }
        "docker" => {
            if winget { plan("run", "winget install --id Docker.DockerDesktop -e --source winget --accept-package-agreements --accept-source-agreements", "Installs Docker Desktop with winget; it asks you to sign out and in once.") }
            else if brew { plan("run", "brew install --cask docker", "Installs Docker Desktop with Homebrew; open it once to finish setup.") }
            else if apt { plan("terminal", "sudo apt-get install -y docker.io && sudo usermod -aG docker $USER", "Needs your password, so it runs in your terminal; sign out and in afterwards.") }
            else if dnf { plan("terminal", "sudo dnf install -y docker && sudo systemctl enable --now docker && sudo usermod -aG docker $USER", "Needs your password, so it runs in your terminal.") }
            else if pacman { plan("terminal", "sudo pacman -S --noconfirm docker && sudo systemctl enable --now docker && sudo usermod -aG docker $USER", "Needs your password, so it runs in your terminal.") }
            else { plan("link", "https://docs.docker.com/get-docker/", "Get Docker from docker.com.") }
        }
        _ => plan("link", "", "No installer known for this program."),
    })
}

/// Run a `run`-mode plan here and report the tail of its output. The
/// button that calls this shows the exact command first.
#[tauri::command]
pub async fn mcp_requirement_install(program: String) -> Result<String, String> {
    let plan = mcp_requirement_plan(program.clone()).await?;
    if plan.mode != "run" {
        return Err("this one runs in your terminal".into());
    }
    let out = tauri::async_runtime::spawn_blocking(move || {
        if cfg!(windows) {
            // PowerShell directly - a quoted pipe inside `cmd /C` is not the
            // same command the person was shown.
            if let Some(rest) = plan.command.strip_prefix("powershell ") {
                let args: Vec<String> = shell_words(rest);
                quiet(std::process::Command::new("powershell").args(args)).output()
            } else {
                quiet(std::process::Command::new("cmd").args(["/C", &plan.command])).output()
            }
        } else {
            crate::webview_env::strip(std::process::Command::new("sh").args(["-c", &plan.command])).output()
        }
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("could not run the installer: {e}"))?;
    let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let tail: String = text.lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
    if !out.status.success() {
        return Err(format!("installer failed: {}", tail.trim()));
    }
    if !has(&program) {
        return Err(format!(
            "the installer finished but {program} was not found in the usual places - its last lines: {} - open a new terminal or restart the app, then Check again",
            tail.trim()
        ));
    }
    Ok(tail.trim().to_string())
}

/// Split a command line the way a shell would for our own plans: words,
/// double-quoted strings kept whole (quotes removed).
fn shell_words(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    for c in s.chars() {
        match c {
            '"' => quoted = !quoted,
            ' ' if !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Save the settings a tool asked for. Secret-kind fields go to the
/// encrypted store; the rest sit with the server entry. An empty value
/// clears the setting.
#[tauri::command]
pub async fn mcp_set_config(app: AppHandle, name: String, values: HashMap<String, String>) -> Result<Vec<McpServer>, String> {
    let mut list = load(&app)?;
    let Some(server) = list.iter_mut().find(|s| s.name == name) else { return Err("no such tool".into()) };
    let mut secrets = secrets_load(&app).unwrap_or_default();
    for f in &server.config {
        let Some(v) = values.get(&f.key) else { continue };
        let v = v.trim().to_string();
        if f.kind == "secret" {
            let k = format!("{}:{}", server.name, f.key);
            if v.is_empty() { secrets.remove(&k); } else { secrets.insert(k, v); }
        } else if v.is_empty() {
            server.values.remove(&f.key);
        } else {
            server.values.insert(f.key.clone(), v);
        }
    }
    secrets_save(&app, &secrets)?;
    save(&app, &list)?;
    Ok(list)
}

/// Which of a tool's settings are filled in (secrets reported as present,
/// never returned). The page uses it for the "needs its settings" line.
#[tauri::command]
pub async fn mcp_config_status(app: AppHandle, name: String) -> Result<HashMap<String, bool>, String> {
    let list = load(&app)?;
    let Some(server) = list.iter().find(|s| s.name == name) else { return Err("no such tool".into()) };
    let secrets = secrets_load(&app).unwrap_or_default();
    Ok(server
        .config
        .iter()
        .map(|f| {
            let present = if f.kind == "secret" {
                secrets.get(&format!("{}:{}", server.name, f.key)).map(|v| !v.is_empty()).unwrap_or(false)
            } else {
                server.values.get(&f.key).map(|v| !v.trim().is_empty()).unwrap_or(false)
            };
            (f.key.clone(), present)
        })
        .collect())
}

#[derive(Serialize, Clone, Debug)]
pub struct SourceStatus {
    pub behind: bool,
    pub local: String,
    pub remote: String,
}

fn fetch_dir_of(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    let list = load(app)?;
    let s = list.iter().find(|s| s.name == name).ok_or("no such tool")?;
    let d = s.fetch_dir.clone().ok_or("this tool was not fetched by the app")?;
    let dir = PathBuf::from(expand_home(app, &d));
    if !dir.join(".git").is_dir() {
        return Err("the tool's source folder is missing - fetch it again".into());
    }
    Ok(dir)
}

/// One explicit network call: fetch the tool's source and say whether the
/// local copy is behind. Only ever on a click.
#[tauri::command]
pub async fn mcp_source_check(app: AppHandle, name: String) -> Result<SourceStatus, String> {
    let dir = fetch_dir_of(&app, &name)?;
    let d = dir.to_string_lossy().to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let git = which_sync("git").ok_or("git was not found")?;
        let run = |args: &[&str]| -> Result<String, String> {
            let out = quiet(std::process::Command::new(&git).arg("-C").arg(&d).args(args)).output().map_err(|e| format!("git could not run: {e}"))?;
            if !out.status.success() {
                return Err(format!("git failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
            }
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        };
        run(&["fetch", "--quiet"])?;
        let local = run(&["rev-parse", "HEAD"])?;
        let remote = run(&["rev-parse", "@{u}"])?;
        Ok(SourceStatus { behind: local != remote, local: local[..7.min(local.len())].to_string(), remote: remote[..7.min(remote.len())].to_string() })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Bring the fetched source up to date (fast-forward only).
#[tauri::command]
pub async fn mcp_source_update(app: AppHandle, name: String) -> Result<String, String> {
    let dir = fetch_dir_of(&app, &name)?;
    let d = dir.to_string_lossy().to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let git = which_sync("git").ok_or("git was not found")?;
        let out = quiet(std::process::Command::new(&git).args(["-C", &d, "pull", "--ff-only", "--quiet"])).output().map_err(|e| format!("git could not run: {e}"))?;
        if !out.status.success() {
            return Err(format!("update failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        let head = quiet(std::process::Command::new(&git).args(["-C", &d, "rev-parse", "--short", "HEAD"])).output().map_err(|e| e.to_string())?;
        Ok(String::from_utf8_lossy(&head.stdout).trim().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    #[test]
    fn pasted_line_splits_into_program_and_arguments() {
        let mut s = super::McpServer {
            name: "playwright".into(),
            transport: "stdio".into(),
            command: Some("npx -y @playwright/mcp@latest".into()),
            args: vec!["--headless".into()],
            ..Default::default()
        };
        super::split_program_line(&mut s);
        assert_eq!(s.command.as_deref(), Some("npx"));
        assert_eq!(s.args, vec!["-y", "@playwright/mcp@latest", "--headless"]);
        let mut plain = super::McpServer { command: Some("uv".into()), transport: "stdio".into(), ..Default::default() };
        super::split_program_line(&mut plain);
        assert_eq!(plain.command.as_deref(), Some("uv"));
    }

    use super::*;

    #[test]
    fn fill_replaces_every_known_key() {
        let mut v = HashMap::new();
        v.insert("HASS_URL".to_string(), "http://ha.local:8123".to_string());
        assert_eq!(fill("${HASS_URL}/api/mcp", &v), "http://ha.local:8123/api/mcp");
        assert_eq!(fill("${OTHER}/x", &v), "${OTHER}/x");
    }

    #[test]
    fn local_and_lan_only() {
        for ok in ["http://127.0.0.1:9191/mcp", "http://localhost/mcp", "http://homeassistant.local:8123/api/mcp", "http://192.168.1.5/", "http://10.0.0.2:3000/mcp", "http://172.16.0.9/", "${HASS_URL}/api/mcp", "https://printer.lan/"] {
            assert!(is_local_or_lan(ok), "{ok}");
        }
        for bad in ["https://example.com/mcp", "http://172.32.0.1/", "ftp://127.0.0.1/", "http://evil.example/x"] {
            assert!(!is_local_or_lan(bad), "{bad}");
        }
    }

    #[test]
    fn requirement_plan_knows_the_common_programs() {
        for p in ["uv", "git", "npx", "python3", "docker"] {
            let plan = tauri::async_runtime::block_on(mcp_requirement_plan(p.to_string())).unwrap();
            assert!(["run", "terminal", "link"].contains(&plan.mode.as_str()), "{p}: {}", plan.mode);
            assert!(!plan.command.is_empty() || plan.mode == "link", "{p} has no command");
        }
        let unknown = tauri::async_runtime::block_on(mcp_requirement_plan("nonesuch".to_string())).unwrap();
        assert_eq!(unknown.mode, "link");
    }

    #[test]
    fn which_finds_a_shell_and_not_nonsense() {
        assert!(which_sync("sh").is_some() || cfg!(windows));
        assert!(which_sync("definitely-not-a-program-xyz").is_none());
        assert!(which_sync("").is_none());
    }

    #[test]
    fn add_validates_transport_and_urls() {
        // pure checks mirrored from mcp_add: the LAN rule and the launcher shape
        assert!(!is_local_or_lan("http://example.com/"));
        assert!(is_local_or_lan("http://127.0.0.1:3000/mcp"));
        assert_eq!(crate::skills::normalize_name("My Tool!"), "my-tool");
    }
}

// --- Blender's own add-on (the Lab server talks to it inside Blender).
// Blender ships an extension CLI: build the package from the clone we
// fetched, then install + enable it. Only behind a button that says so.

fn blender_binary() -> Option<String> {
    if let Some(p) = which_sync("blender") {
        return Some(p);
    }
    let mut cands: Vec<PathBuf> = vec![PathBuf::from("/snap/bin/blender"), PathBuf::from("/Applications/Blender.app/Contents/MacOS/Blender")];
    if let Ok(pf) = std::env::var("ProgramFiles") {
        if let Ok(rd) = std::fs::read_dir(PathBuf::from(&pf).join("Blender Foundation")) {
            let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            dirs.sort();
            for d in dirs.into_iter().rev() {
                cands.push(d.join("blender.exe"));
            }
        }
    }
    cands.into_iter().find(|c| c.is_file()).map(|c| c.to_string_lossy().to_string())
}

/// Blender's per-version config roots that may hold user extensions.
fn blender_extension_dirs() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = vec![];
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        roots.push(home.join(".config").join("blender"));
        roots.push(home.join("snap").join("blender").join("current").join(".config").join("blender"));
        roots.push(home.join("Library").join("Application Support").join("Blender"));
    }
    if let Ok(ad) = std::env::var("APPDATA") {
        roots.push(PathBuf::from(ad).join("Blender Foundation").join("Blender"));
    }
    let mut out = vec![];
    for r in roots {
        if let Ok(rd) = std::fs::read_dir(&r) {
            for e in rd.flatten() {
                let p = e.path().join("extensions").join("user_default");
                if p.is_dir() {
                    out.push(p);
                }
            }
        }
    }
    out
}

#[derive(Serialize, Clone, Debug)]
pub struct BlenderAddonStatus {
    pub blender: Option<String>,
    pub installed: bool,
    pub source_present: bool,
    /// The add-on's socket answers on 127.0.0.1:9876 - Blender is open with
    /// the add-on loaded. False after an install into a running Blender.
    pub listening: bool,
}

#[tauri::command]
pub async fn mcp_blender_addon_status(app: AppHandle) -> Result<BlenderAddonStatus, String> {
    let installed = blender_extension_dirs().iter().any(|d| d.join("mcp").is_dir());
    let src = PathBuf::from(expand_home(&app, "~/blender_mcp/addon/blender_mcp_addon"));
    let listening = std::net::TcpStream::connect_timeout(&"127.0.0.1:9876".parse().unwrap(), std::time::Duration::from_millis(400)).is_ok();
    Ok(BlenderAddonStatus { blender: blender_binary(), installed, source_present: src.join("blender_manifest.toml").is_file(), listening })
}

/// Build the add-on package from the fetched clone and install + enable it
/// with Blender's extension CLI. Blender must be closed or it will not see
/// the new add-on until restarted - the page says so.
#[tauri::command]
pub async fn mcp_blender_addon_install(app: AppHandle) -> Result<String, String> {
    let blender = blender_binary().ok_or("Blender was not found on this computer")?;
    log::info!("[blender] add-on install: blender at {blender}");
    let src = PathBuf::from(expand_home(&app, "~/blender_mcp/addon/blender_mcp_addon"));
    if !src.join("blender_manifest.toml").is_file() {
        return Err("fetch the Blender tool first - the add-on's source comes with it".into());
    }
    let out_dir = std::env::temp_dir().join("your-own-ai-blender-addon");
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    let s = src.to_string_lossy().to_string();
    let o = out_dir.to_string_lossy().to_string();
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
        let run = |args: &[&str]| -> Result<String, String> {
            let out = quiet(std::process::Command::new(&blender).arg("-b").arg("--command").arg("extension").args(args)).output().map_err(|e| format!("Blender could not run: {e}"))?;
            let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
            if !out.status.success() {
                return Err(format!("Blender's installer failed: {}", text.lines().filter(|l| !l.trim().is_empty()).last().unwrap_or("").trim()));
            }
            Ok(text)
        };
        run(&["build", "--source-dir", &s, "--output-dir", &o])?;
        let zip = std::fs::read_dir(&o).map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x == "zip").unwrap_or(false))
            .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
            .ok_or("the add-on package was not built")?;
        log::info!("[blender] add-on built: {}", zip.display());
        run(&["install-file", &zip.to_string_lossy(), "--repo=user_default", "--enable"])?;
        log::info!("[blender] add-on installed; enabling + Allow Online Access + save prefs");
        // `--enable` in a headless run installs the files but the GUI does not
        // see the enabled flag until preferences are saved: enable + save.
        let out = quiet(std::process::Command::new(&blender)
            // Blender gates the add-on's LOCAL socket behind its own "Allow
            // Online Access" preference (off on a fresh install) - the add-on
            // refuses to start without it. The card says so before this runs.
            .args(["-b", "--python-expr", "import bpy; bpy.context.preferences.system.use_online_access = True; bpy.ops.preferences.addon_enable(module='bl_ext.user_default.mcp'); bpy.ops.wm.save_userpref()"])
            ).output()
            .map_err(|e| format!("Blender could not run: {e}"))?;
        if !out.status.success() {
            return Err("the add-on installed but could not be enabled - enable MCP under Edit > Preferences > Extensions".into());
        }
        Ok("installed".into())
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(result)
}

/// The scratch workspace a chat "tools session" runs in - the agent needs a
/// folder, the conversation is not about one. Per AI, under app data, kept
/// between turns (a tool may leave files there; the person can find them).
#[tauri::command]
pub async fn tool_session_dir(app: AppHandle, ai_id: String) -> Result<String, String> {
    let safe: String = ai_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    if safe.is_empty() {
        return Err("no AI id".into());
    }
    let dir = crate::profile::root(&app)
        .map_err(|e| format!("cannot resolve app data dir: {e}"))?
        .join("tool-sessions")
        .join(safe);
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create the tools workspace: {e}"))?;
    Ok(dir.to_string_lossy().to_string())
}

#[derive(Serialize, Clone, Debug)]
pub struct StartFailure {
    pub name: String,
    pub tail: String,
}

/// Which of the named servers failed to start in the last minute, judged
/// from the agent's per-server stderr logs (`~/.your-own-ai-build/logs/mcp/
/// <name>.stderr.log`). The only place a dead server shows up otherwise.
#[tauri::command]
pub async fn mcp_start_failures(names: Vec<String>) -> Result<Vec<StartFailure>, String> {
    let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from) else { return Ok(vec![]) };
    let dir = crate::agent_bridge::helper_home_from(std::env::var_os(crate::agent_bridge::HELPER_HOME_VAR), &home).join("logs").join("mcp");
    let mut out = vec![];
    for name in names {
        let p = dir.join(format!("{name}.stderr.log"));
        let Ok(meta) = std::fs::metadata(&p) else { continue };
        let fresh = meta.modified().ok().and_then(|m| m.elapsed().ok()).map(|d| d.as_secs() < 90).unwrap_or(false);
        if !fresh {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        let recent: Vec<&str> = text.lines().rev().take(40).collect::<Vec<_>>().into_iter().rev().collect();
        let failed = recent.iter().any(|l| l.contains("Traceback") || l.contains("Error:") || l.contains("error:") || l.contains("ModuleNotFoundError") || l.contains("command not found") || l.contains("No such file"));
        if failed {
            let tail = recent.iter().rev().filter(|l| !l.trim().is_empty()).take(3).collect::<Vec<_>>().into_iter().rev().map(|l| l.trim()).collect::<Vec<_>>().join(" | ");
            out.push(StartFailure { name, tail: tail.chars().take(300).collect() });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod entry_tests {
    use super::*;

    fn obsidian(values: &[(&str, &str)]) -> McpServer {
        McpServer {
            name: "obsidian".into(),
            transport: "stdio".into(),
            command: Some("npx".into()),
            args: vec!["-y".into(), "@bitbonsai/mcpvault@0.16.0".into(), "${VAULT_PATH}".into(), "${READ_ONLY}".into()],
            config: vec![
                ConfigField { key: "VAULT_PATH".into(), label: "Vault folder".into(), kind: "path".into(), required: true, where_: "arg".into(), ..Default::default() },
                ConfigField { key: "READ_ONLY".into(), kind: "toggle".into(), where_: "arg".into(), on_value: "--read-only".into(), default: "on".into(), ..Default::default() },
                ConfigField { key: "KEEP_IN_SYNC".into(), kind: "toggle".into(), where_: "app".into(), on_value: "yes".into(), default: "on".into(), ..Default::default() },
            ],
            values: values.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            ..Default::default()
        }
    }

    fn args(v: &Value) -> Vec<String> {
        v["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_string()).collect()
    }

    #[test]
    fn a_safety_toggle_ships_on_and_an_off_toggle_passes_no_empty_argument() {
        let none = HashMap::new();
        let e = entry_for(&obsidian(&[("VAULT_PATH", "/home/me/My Notes")]), &none).unwrap();
        assert_eq!(args(&e), ["-y", "@bitbonsai/mcpvault@0.16.0", "/home/me/My Notes", "--read-only"]);
        let e = entry_for(&obsidian(&[("VAULT_PATH", "/home/me/My Notes"), ("READ_ONLY", "off")]), &none).unwrap();
        assert_eq!(args(&e), ["-y", "@bitbonsai/mcpvault@0.16.0", "/home/me/My Notes"], "switched off = the argument is gone, not empty");
        assert!(e["env"].as_array().unwrap().is_empty(), "arg settings are not also exported as env");
    }

    #[test]
    fn a_missing_required_setting_is_said_by_its_label() {
        let err = entry_for(&obsidian(&[]), &HashMap::new()).unwrap_err();
        assert_eq!(err, "it needs a setting first: Vault folder");
    }

    #[test]
    fn the_network_rule_holds_on_the_address_as_used() {
        let mut s = McpServer {
            name: "logseq".into(),
            transport: "http".into(),
            url: Some("${BASE}/mcp".into()),
            config: vec![
                ConfigField { key: "BASE".into(), kind: "url".into(), required: true, where_: "arg".into(), ..Default::default() },
                ConfigField { key: "TOKEN".into(), kind: "secret".into(), required: true, where_: "header:Authorization".into(), prefix: "Bearer ".into(), ..Default::default() },
            ],
            ..Default::default()
        };
        let secrets: HashMap<String, String> = [("logseq:TOKEN".to_string(), "abc".to_string())].into();
        s.values = [("BASE".to_string(), "http://127.0.0.1:12315".to_string())].into();
        let e = entry_for(&s, &secrets).unwrap();
        assert_eq!(e["url"], "http://127.0.0.1:12315/mcp");
        assert_eq!(e["headers"][0]["value"], "Bearer abc");
        s.values = [("BASE".to_string(), "https://notes.example.com".to_string())].into();
        assert!(entry_for(&s, &secrets).unwrap_err().contains("not on this computer"));
    }
}


// ── Tool icons ────────────────────────────────────────────────────────────
// A hand-added tool has no mark of its own. On the person's click (the
// consent), its site's icon is fetched once - the apple-touch-icon, else
// what the homepage names, else the favicon - and kept in the app's data
// folder, never in mcp-servers.json (the harness reads that file). Served
// to the page as a data URL.

fn icons_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("cannot resolve app data dir: {e}"))?
        .join("tool-icons");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create tool-icons: {e}"))?;
    Ok(dir)
}

fn icon_mime(ext: &str) -> &'static str {
    match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        _ => "image/x-icon",
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

fn icon_file_name(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

fn data_url(path: &std::path::Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let bytes = std::fs::read(path).ok()?;
    Some(format!("data:{};base64,{}", icon_mime(&ext), base64_encode(&bytes)))
}

/// Every fetched tool icon, by tool name, as data URLs.
#[tauri::command]
pub async fn mcp_icons(app: AppHandle) -> Result<HashMap<String, String>, String> {
    let dir = icons_dir(&app)?;
    let mut out = HashMap::new();
    for entry in std::fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten() {
        let path = entry.path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        if let Some(url) = data_url(&path) {
            out.insert(stem.to_string(), url);
        }
    }
    Ok(out)
}

/// Fetch a tool's site icon (its `url`'s origin) and keep it. Returns the
/// data URL. The click on "Get its icon" is the consent.
#[tauri::command]
pub async fn mcp_fetch_icon(app: AppHandle, name: String) -> Result<String, String> {
    let list = load(&app)?;
    let server = list.iter().find(|s| s.name == name).ok_or("tool not found")?;
    let url = server.url.clone().ok_or("this tool has no web address to fetch an icon from")?;
    let parsed = reqwest::Url::parse(&url).map_err(|e| format!("not a web address: {e}"))?;
    let origin = format!(
        "{}://{}{}",
        parsed.scheme(),
        parsed.host_str().ok_or("no host in the address")?,
        parsed.port().map(|p| format!(":{p}")).unwrap_or_default()
    );
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .user_agent("Your Own AI")
        .build()
        .map_err(|e| e.to_string())?;
    const MAX: usize = 512 * 1024;
    let mut candidates = vec![
        format!("{origin}/apple-touch-icon.png"),
        format!("{origin}/apple-touch-icon-precomposed.png"),
    ];
    // What the homepage names, if it names one.
    if let Ok(resp) = client.get(format!("{origin}/")).send().await {
        if let Ok(html) = resp.text().await {
            let head: String = html.chars().take(200_000).collect();
            for tag in head.split('<').filter(|t| t.starts_with("link")) {
                let tag = tag.split('>').next().unwrap_or("");
                let lower = tag.to_ascii_lowercase();
                if lower.contains("apple-touch-icon") || lower.contains("rel=\"icon\"") || lower.contains("rel='icon'") || lower.contains("rel=\"shortcut icon\"") {
                    if let Some(i) = lower.find("href=") {
                        let rest = &tag[i + 5..];
                        let quote = rest.chars().next().unwrap_or('"');
                        let href: String = rest.chars().skip(1).take_while(|c| *c != quote).collect();
                        if let Ok(abs) = parsed.join(&href) {
                            let s = abs.to_string();
                            if lower.contains("apple-touch-icon") { candidates.insert(0, s) } else { candidates.push(s) }
                        }
                    }
                }
            }
        }
    }
    candidates.push(format!("{origin}/favicon.ico"));
    for cand in candidates {
        let Ok(resp) = client.get(&cand).send().await else { continue };
        if !resp.status().is_success() {
            continue;
        }
        let ctype = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
        let Ok(bytes) = resp.bytes().await else { continue };
        if bytes.is_empty() || bytes.len() > MAX {
            continue;
        }
        let ext = if ctype.contains("png") || bytes.starts_with(b"\x89PNG") {
            "png"
        } else if ctype.contains("jpeg") || ctype.contains("jpg") || bytes.starts_with(&[0xFF, 0xD8]) {
            "jpg"
        } else if ctype.contains("svg") || bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml") {
            "svg"
        } else if ctype.contains("webp") {
            "webp"
        } else if ctype.contains("icon") || bytes.starts_with(&[0, 0, 1, 0]) {
            "ico"
        } else {
            continue;
        };
        let dir = icons_dir(&app)?;
        // One icon per tool: drop an older one of another type.
        for old in ["png", "jpg", "svg", "webp", "ico"] {
            let _ = std::fs::remove_file(dir.join(format!("{}.{old}", icon_file_name(&name))));
        }
        let path = dir.join(format!("{}.{ext}", icon_file_name(&name)));
        std::fs::write(&path, &bytes).map_err(|e| format!("cannot keep the icon: {e}"))?;
        log::info!("[mcp] icon kept for {} ({} bytes)", name_for_the_log(&name), bytes.len());
        return data_url(&path).ok_or("cannot read the icon back".to_string());
    }
    Err(format!("no icon found at {origin}"))
}
