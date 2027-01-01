// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config_sync;          // AI configs across the person's devices (sibling manifests)
mod device_sync;          // the tray notice for what syncs with the other devices
mod memory_rows;          // typed, dated, sealed memory rows at scope anchors (the memory design)
#[cfg(test)]
mod spawn_guard;          // no program start without the no-window flag (Windows consoles)
mod project_identity;     // a folder's project id: git root commit / id file / path hash
mod project_copy; // a conversation works in a copy, and its changes are brought in
mod project_copies; // which conversation has one, and when one is made
mod project_look; // what a project's files are at one moment, as fingerprints
mod request_look; // what the disk knows about a permission request, for the card's sentence
mod project_turn; // the change record of a project turn
mod project_changes; // what was changed in a project and who did it, read back from the records
mod project_told; // What an open session was told of the instructions
mod project_setup; // What a person chose for one project
mod project_brings; // What a project brings along (tool servers, hooks), used once the person said so
mod project_asks; // What is always asked about in a project, and what was allowed for good
mod project_draft; // a first version of them, written by one of the person's AIs
mod project_instructions; // AGENTS.md and the files like it, one instruction at a time
mod project_seen; // did they change since the person last saw them, here or on another device
mod project_overview;     // a project at a glance for its menu: recent conversations and kept items, from what this computer holds
mod memory_delete;        // what goes with a conversation, an AI, and all of memory
mod memory_health;        // health turns are never given to an AI that answers off this computer
mod machine;              // the whole-machine check every background job asks
mod project_tasks;        // how each model file did on the project tasks, as measured; read by routing
mod memory_answers;       // how well each model file answers from memory, as measured; read by routing
mod memory_slot;          // which local model does the memory work (the memory design §7)
mod conversation_cache;   // last-known-good conversation lists (encrypted)
mod ports;                 // every fixed local port, shifted together by YOAI_PORT_OFFSET
mod embedding_model;       // THE embedding model: file, prefixes, pooling, index marker
mod corpus;               // the person's document library (SQLite, row-encrypted; per-AI grants)
mod model_hash;
mod read_speed;           // how fast each local model reads here, and what memory may give for it
mod model_stats;         // per-machine measured tok/s + load time, shared by router + UI           // sha256 per model artifact (provenance for records)
mod conversation_import;  // bring-your-history: parse + archive exported chats
mod tool_sessions;  // another program's sessions, taken into an AI's conversations and kept level
mod tool_import;    // which programs' sessions are brought in: once, or by realtime sync
mod tool_stores;    // where other programs keep their sessions, and how each is read
mod tool_memory;    // another program's notes for a project, brought into that project's memory and kept level
mod persona_greeting; // a personality's greeting line, given only when greeted
mod memory_fixture;       // dev builds: a file of made-up conversations written as ordinary records
mod memory_prompt;        // everything memory adds to a request, built in one place
mod secret_mask;          // passwords and keys are hidden before text leaves its conversation
mod memory_index;         // memory's search index: vectors and pointers for every conversation, never text
mod memory_reading;       // the background job that keeps the index level with the conversations
mod memory_block;         // the search results placed ahead of the question: exchanges, the report, the rule
mod memory_quotes;        // the quote check, and which line shows under a reply
mod memory_items;         // the memory item: what was kept, its state, who may use it, and the log of changes
mod memory_tidy;          // tidying's rules: which pairs are judged, what a verdict changes, undo, the pause
mod memory_keeping;       // keeping without being asked: what an exchange settled, looked at in idle time
mod memory_session;       // memory in a project or tools session: found once per turn, given on each of its steps
mod memory_state;         // what memory holds to be true now beside a question: the note, and what is left out as replaced
mod memory_tidying;       // the tidying job: judges queued pairs in idle time, on a model that passed the check
mod memory_subjects;      // subjects: where a kept item belongs, names, merge offers
mod memory_migrate;       // the update path: what the older stores become
mod memory_rule_offers;   // when a rule is offered: the second time an instruction is given, and never after an answer
mod memory_use;
mod memory_notes;         // notes in memory: the line that answered, following the file, "Do not use this" and its reach
mod memory_rules;         // when an instruction becomes an offer to keep it as a rule
mod memory_check;         // the built-in check's marks: may this model do memory's judging
mod memory_reply_check;   // a made-up history and questions: does a model answer from what memory gives it
mod diagnostics;          // one-click diagnostic report (Settings > Help & diagnostics)
mod llm;                  // llama-server module
mod tuning;               // per-model fine-tune overrides (FINE_TUNE_PANEL layer 2)
mod matrix;               // in-app truth matrix (Help & diagnostics, every build)
mod doc_reader;           // the optional document reader (a picture of a document -> text)
mod report_scrub;         // what may leave the computer in a report sent by hand
mod engine;               // optional inference engines (pinned tag; CUDA backend later)
mod ocr;                  // OCR for scanned PDFs (pdfium render + ocrs)
mod mlx_artifacts;      // MLX model artifacts (safetensors dirs) download/status
mod mlx_engine;         // Apple Silicon MLX engine (preview) - SwiftLM
mod conductor;            // the Holochain key store + conductor, through flowsta-hc-lines
pub mod dna;              // DNA installation per AI personality (pub for bin/census)
pub mod flowsta;          // Sign in with Flowsta via Vault + online-model proxy
mod holochain;            // Multi-agent manager
mod transcript_crypto;    // User data key + per-user seed (Phase A privacy)
mod transcript_ids;       // record ids, and the 0.7 line's anchors and keys derived from them
mod hc07;                 // the transcript cells on the 0.7 line (DNA v2)
mod kits;                 // the kit cache: each bundled Holochain line set aside for a later release
mod move_07;              // the move of a profile's records to the 0.7 line
mod line_facts;           // where each of the person's devices is on the move, and the 0.6 stop's facts
mod watch;                // the lines' watch: dead conductors, offline starts, 0.7 memory
mod commands_holochain;   // Tauri commands for transcript operations
mod memory;               // Phase A persistent memory (encrypted profile facts)
mod transcript_pages;     // Conversation records read a page at a time
mod transcript_search;    // full-text search over the records (encrypted cache + in-memory FTS)
mod transcript_memory;    // Per-AI episodic memory (embedded conversation turns)
mod gpu_safety;           // GPU crash-loop → CPU fallback (safe mode)
mod agent_bridge;         // Your Own AI Build coding agent over ACP (stdio JSON-RPC)
mod build_install;       // Your Own AI Build install-on-demand
mod terminal;             // open a suggested command in the user's own terminal
mod inference_server;     // OpenAI-compatible local server (external apps use custom AIs)
mod web_fetch;            // reads a web page for an AI, on this computer, under the address rules
mod web_gate;             // the exfiltration gate: which addresses an agent may read without asking
mod download_grant;       // a download the person can allow by site, per project
mod inference_memory;     // backend memory assembly for the inference server
mod router;               // Auto-mode model routing (offline / online+offline)
mod gguf;                  // minimal GGUF header reader (model metadata for fit)
mod fit;                   // VRAM/RAM fit grading per downloaded model
mod profile;               // identity profiles: one data set per Flowsta identity
mod identity_watch;        // the Vault's identity changing under a running app
mod reset;                 // factory reset (wipe local AIs/transcripts/memory, relaunch)
mod vault_escrow;          // transcript-key escrow in the user's Flowsta Vault
mod vault_restore;         // replay conversations from the Vault backup onto this device
mod model_caps;            // capability registry (benchmark-informed scores)
mod local_results;         // what each local model did on our questions and the memory check, shipped with the release
mod everyday;              // the everyday order: which installed model answers ordinary questions
mod process_ext;           // sidecar spawn and stop (flowsta-hc-lines): hidden consoles, tied to the app
mod instance_guard;        // single-instance port lock + orphan-process sweep
mod updater;               // the app's own updates: signed manifest, download, restart to update
mod parts;                 // the parts a release needs beside the app: fetched ahead of an update
mod clipboard;
mod skills;               // Add-ons > Skills: SKILL.md folders the AIs read
mod webview_env;          // the webview's platform fix (Linux, NVIDIA) never reaches a child program
mod mcp;                  // Add-ons > Tools: MCP servers an AI carries into a project session
mod card_lost;
mod review;
mod checks;               // Projects: the project's own checks run before a turn ends (agent Stop hook)             // Rust-side copy (WebView2 denies navigator.clipboard)

use llm::LLMState;
use holochain::HolochainManager;
use tauri::{AppHandle, Emitter, Manager, RunEvent};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

/// Resolve a sidecar binary path.
///
/// In production (bundled app), binaries are next to the main executable
/// (e.g. Contents/MacOS/holochain on macOS). In development, the
/// downloaded binaries in `src-tauri/binaries/` are preferred (same binaries
/// production ships — keeps dev and prod on the same conductor version),
/// falling back to PATH if absent.
pub fn resolve_sidecar_bin(name: &str) -> PathBuf {
    if cfg!(debug_assertions) {
        // Dev mode: the sidecars live in two folders under src-tauri -
        // `bin/` (llama-server, per tauri.conf externalBin) and `binaries/`
        // (the Holochain pair) - as target-suffixed files, e.g.
        // llama-server-x86_64-unknown-linux-gnu. Tauri also copies each
        // to the plain name beside the debug executable. Every caller that
        // checks `is_file()` on the result (tune, matrix) needs a real
        // path, so try all of those before the bare-name PATH fallback.
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        // THIS machine's triple only: bin/ carries every platform's build
        // (a Windows .exe picked first killed the embed server with "Exec
        // format error" - and the chat server hid it behind the CUDA
        // engine).
        let triple = {
            let arch = std::env::consts::ARCH;
            match std::env::consts::OS {
                "linux" => format!("{arch}-unknown-linux-gnu"),
                "macos" => format!("{arch}-apple-darwin"),
                "windows" => format!("{arch}-pc-windows-msvc"),
                os => format!("{arch}-{os}"),
            }
        };
        let ext = if cfg!(target_os = "windows") { ".exe" } else { "" };
        for folder in ["bin", "binaries"] {
            let dir = manifest.join(folder);
            for candidate in [dir.join(format!("{name}-{triple}{ext}")), dir.join(format!("{name}{ext}"))] {
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let beside = dir.join(name);
                if beside.is_file() {
                    return beside;
                }
            }
        }
        // Fallback: strip app-specific prefix to find a PATH binary
        // e.g. "yourowai-holochain" → "holochain"
        let base_name = name
            .strip_prefix("yourowai-")
            .unwrap_or(name);
        return PathBuf::from(base_name);
    }
    // Production: binary is next to our executable
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = if cfg!(target_os = "windows") {
                dir.join(format!("{}.exe", name))
            } else {
                dir.join(name)
            };
            if candidate.exists() {
                return candidate;
            }
        }
    }
    // Fallback to PATH
    PathBuf::from(name)
}

// ============================================================================
// AI Thumbnail Management Functions
// ============================================================================

/// Get the thumbnails directory path
fn get_thumbnails_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let app_data_dir = crate::profile::root(app)?;

    let thumbnails_dir = app_data_dir.join("thumbnails");
    
    // Create directory if it doesn't exist
    if !thumbnails_dir.exists() {
        fs::create_dir_all(&thumbnails_dir)
            .map_err(|e| format!("Failed to create thumbnails directory: {}", e))?;
    }
    
    Ok(thumbnails_dir)
}

/// Save an AI thumbnail to the filesystem. `is_default` marks a character's
/// default face: a picture the AI's other devices or a restore may replace
/// with its own (any other save is the AI's own picture).
#[tauri::command]
async fn save_ai_thumbnail(
    app: AppHandle,
    ai_id: String,
    thumbnail_data: Vec<u8>,
    is_default: Option<bool>,
) -> Result<String, String> {
    let thumbnails_dir = get_thumbnails_dir(&app)?;
    let thumbnail_path = thumbnails_dir.join(format!("{}.jpg", ai_id));
    
    fs::write(&thumbnail_path, thumbnail_data)
        .map_err(|e| format!("Failed to write thumbnail: {}", e))?;
    config_sync::mark_picture(&thumbnails_dir, &ai_id, is_default.unwrap_or(false));
    // A picture the person chose travels to their other devices in the
    // backup; a seeded default face is not worth a backup of its own.
    if is_default != Some(true) {
        vault_escrow::schedule_ai_backup(&app);
    }
    
    Ok(thumbnail_path
        .to_str()
        .ok_or("Invalid path")?
        .to_string())
}

/// Get an AI thumbnail from the filesystem
#[tauri::command]
async fn get_ai_thumbnail(
    app: AppHandle,
    ai_id: String,
) -> Result<Vec<u8>, String> {
    let thumbnails_dir = get_thumbnails_dir(&app)?;
    let thumbnail_path = thumbnails_dir.join(format!("{}.jpg", ai_id));
    
    if !thumbnail_path.exists() {
        return Err("Thumbnail not found".to_string());
    }
    
    fs::read(&thumbnail_path)
        .map_err(|e| format!("Failed to read thumbnail: {}", e))
}

/// Delete an AI thumbnail from the filesystem
#[tauri::command]
async fn delete_ai_thumbnail(
    app: AppHandle,
    ai_id: String,
) -> Result<(), String> {
    let thumbnails_dir = get_thumbnails_dir(&app)?;
    let thumbnail_path = thumbnails_dir.join(format!("{}.jpg", ai_id));
    
    if thumbnail_path.exists() {
        fs::remove_file(&thumbnail_path)
            .map_err(|e| format!("Failed to delete thumbnail: {}", e))?;
    }
    config_sync::mark_picture(&thumbnails_dir, &ai_id, false);
    vault_escrow::schedule_ai_backup(&app);
    
    Ok(())
}

/// The UI saved an AI (new, changed or deleted): the AIs travel to the
/// person's other devices in the Vault backup, which until 0.9.0 only a
/// conversation write, an import or the daily check scheduled - a new AI
/// with no conversation yet never left the device (found 2026-10-19).
#[tauri::command]
fn note_ai_configs_changed(app: AppHandle) {
    vault_escrow::schedule_ai_backup(&app);
}

// ============================================================================
// File Context Functions — read local files for AI context
// ============================================================================

/// Plain text / code extensions (read directly as UTF-8)
const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "md", "csv", "json", "xml", "yaml", "yml", "toml", "log", "ini", "cfg",
    "py", "js", "ts", "tsx", "jsx", "rs", "go", "java", "c", "cpp", "h", "hpp",
    "cs", "rb", "php", "swift", "kt", "scala", "sh", "bash", "zsh", "fish",
    "css", "scss", "less", "html", "htm", "sql", "r", "m", "lua", "pl", "ex",
    "exs", "hs", "clj", "erl", "elm", "vue", "svelte", "astro", "env", "gitignore",
    "dockerfile", "makefile", "cmake", "rtf",
];

/// Document extensions (need special parsing)
const DOCUMENT_EXTENSIONS: &[&str] = &[
    "pdf", "docx", "doc", "xlsx", "xls", "ods", "odt",
];

/// Max extracted text we'll keep (~256 KB of text). Larger content gets truncated.
const MAX_TEXT_CHARS: usize = 256 * 1024;
/// The most one entry of a user-supplied archive (DOCX, ODT) is inflated.
const MAX_ARCHIVE_ENTRY_BYTES: u64 = 256 * 1024 * 1024;

/// Extract text from a DOCX file (ZIP archive with word/document.xml)
pub(crate) fn extract_docx_text(path: &std::path::Path) -> Result<String, String> {
    let file = fs::File::open(path)
        .map_err(|e| format!("Failed to open DOCX: {}", e))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Failed to read DOCX archive: {}", e))?;

    let mut xml_content = String::new();
    {
        let doc_xml = archive.by_name("word/document.xml")
            .map_err(|_| "Not a valid DOCX file (missing word/document.xml)".to_string())?;
        // Bounded: a crafted archive cannot inflate past this.
        std::io::Read::read_to_string(&mut std::io::Read::take(doc_xml, MAX_ARCHIVE_ENTRY_BYTES), &mut xml_content)
            .map_err(|e| format!("Failed to read document.xml: {}", e))?;
    }

    // Extract text from <w:t> tags and add paragraph breaks at </w:p>
    let mut text = String::new();
    let mut in_tag = false;
    let mut tag_name = String::new();
    let mut capturing = false;

    for ch in xml_content.chars() {
        if ch == '<' {
            in_tag = true;
            tag_name.clear();
        } else if ch == '>' {
            in_tag = false;
            if tag_name.contains("w:t") && !tag_name.starts_with('/') {
                capturing = true;
            } else if tag_name.contains("/w:t") {
                capturing = false;
            } else if tag_name.contains("/w:p") {
                text.push('\n');
            }
        } else if in_tag {
            tag_name.push(ch);
        } else if capturing {
            text.push(ch);
        }
    }

    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        return Err("No text content found in DOCX file".to_string());
    }
    Ok(trimmed)
}

/// Extract text from an ODT file (ZIP archive with content.xml)
pub(crate) fn extract_odt_text(path: &std::path::Path) -> Result<String, String> {
    let file = fs::File::open(path)
        .map_err(|e| format!("Failed to open ODT: {}", e))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("Failed to read ODT archive: {}", e))?;

    let mut xml_content = String::new();
    {
        let content_xml = archive.by_name("content.xml")
            .map_err(|_| "Not a valid ODT file (missing content.xml)".to_string())?;
        std::io::Read::read_to_string(&mut std::io::Read::take(content_xml, MAX_ARCHIVE_ENTRY_BYTES), &mut xml_content)
            .map_err(|e| format!("Failed to read content.xml: {}", e))?;
    }

    // Extract text content, add newlines at paragraph boundaries
    let mut text = String::new();
    let mut in_tag = false;
    let mut tag_name = String::new();

    for ch in xml_content.chars() {
        if ch == '<' {
            in_tag = true;
            tag_name.clear();
        } else if ch == '>' {
            in_tag = false;
            if tag_name.contains("/text:p") || tag_name.contains("/text:h") {
                text.push('\n');
            }
        } else if in_tag {
            tag_name.push(ch);
        } else if !in_tag {
            text.push(ch);
        }
    }

    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        return Err("No text content found in ODT file".to_string());
    }
    Ok(trimmed)
}

/// Extract text from a PDF file
pub(crate) fn extract_pdf_text(path: &std::path::Path) -> Result<String, String> {
    let text = pdf_extract::extract_text(path)
        .map_err(|e| format!("Failed to extract text from PDF: {}", e))?;

    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        return Err("No text content found in PDF (may be image-based/scanned)".to_string());
    }
    Ok(trimmed)
}

/// Extract text from an Excel/ODS spreadsheet
/// A date or time cell as a person reads it: `2026-03-14`, with the time
/// when the cell has one; a length of time as hours, minutes and seconds.
/// (It reached the chat as "[unsupported]" before.)
pub(crate) fn spreadsheet_date_text(d: &calamine::ExcelDateTime) -> String {
    if d.is_duration() {
        let secs = (d.as_f64() * 86_400.0).round() as i64;
        let (sign, secs) = if secs < 0 { ("-", -secs) } else { ("", secs) };
        return format!("{sign}{}:{:02}:{:02}", secs / 3600, secs % 3600 / 60, secs % 60);
    }
    let (y, mo, day, h, mi, sec, _) = d.to_ymd_hms_milli();
    // A time of day with no date: the serial number is under one day.
    if d.as_f64() < 1.0 {
        return format!("{h:02}:{mi:02}:{sec:02}");
    }
    if h == 0 && mi == 0 && sec == 0 {
        format!("{y:04}-{mo:02}-{day:02}")
    } else {
        format!("{y:04}-{mo:02}-{day:02} {h:02}:{mi:02}:{sec:02}")
    }
}

pub(crate) fn extract_spreadsheet_text(path: &std::path::Path) -> Result<String, String> {
    use calamine::{Reader, open_workbook_auto};

    let mut workbook = open_workbook_auto(path)
        .map_err(|e| format!("Failed to open spreadsheet: {}", e))?;

    let mut text = String::new();

    for sheet_name in workbook.sheet_names().to_vec() {
        if let Ok(range) = workbook.worksheet_range(&sheet_name) {
            if !text.is_empty() {
                text.push_str(&format!("\n\n--- Sheet: {} ---\n", sheet_name));
            } else {
                text.push_str(&format!("--- Sheet: {} ---\n", sheet_name));
            }

            for row in range.rows() {
                let cells: Vec<String> = row.iter().map(|cell| {
                    match cell {
                        calamine::Data::Empty => String::new(),
                        calamine::Data::String(s) => s.clone(),
                        calamine::Data::Float(f) => f.to_string(),
                        calamine::Data::Int(i) => i.to_string(),
                        calamine::Data::Bool(b) => b.to_string(),
                        calamine::Data::Error(e) => format!("#ERR:{:?}", e),
                        calamine::Data::DateTime(d) => spreadsheet_date_text(d),
                        calamine::Data::DateTimeIso(s) | calamine::Data::DurationIso(s) => s.clone(),
                    }
                }).collect();

                // Skip entirely empty rows
                if cells.iter().all(|c| c.is_empty()) { continue; }

                text.push_str(&cells.join("\t"));
                text.push('\n');
            }
        }
    }

    let trimmed = text.trim().to_string();
    if trimmed.is_empty() {
        return Err("No data found in spreadsheet".to_string());
    }
    Ok(trimmed)
}

/// Read an image into a base64 data URL for vision turns. Unlike
/// `read_file_for_context` (which extracts *text*), images are passed to the
/// model as image data via the multimodal content array. Capped at ~10 MB.
#[tauri::command]
async fn read_image_for_context(file_path: String) -> Result<serde_json::Value, String> {
    use base64::Engine;
    let path = std::path::Path::new(&file_path);
    if !path.is_file() {
        return Err("Not a file".to_string());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        // NOTE: no WebP — llama.cpp (stb_image) can't decode it; the model would
        // get no image. Convert to PNG first if WebP support is ever needed.
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        _ => return Err(format!("Unsupported image type: .{}", ext)),
    };
    let bytes = std::fs::read(path).map_err(|e| format!("Failed to read image: {}", e))?;
    const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(format!(
            "Image too large ({} MB) — max 10 MB",
            bytes.len() / (1024 * 1024)
        ));
    }
    let size_bytes = bytes.len() as u64;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("image")
        .to_string();
    Ok(serde_json::json!({
        "filename": filename,
        "data_url": format!("data:{};base64,{}", mime, b64),
        "size_bytes": size_bytes,
    }))
}

/// Read a file for AI context. Supports text files, DOCX, PDF, XLSX, ODT.
#[tauri::command]
async fn read_file_for_context(
    file_path: String,
) -> Result<serde_json::Value, String> {
    let path = std::path::Path::new(&file_path);

    if !path.exists() {
        return Err("File not found".to_string());
    }

    if !path.is_file() {
        return Err("Not a file".to_string());
    }

    let ext = path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    let filename = path.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown")
        .to_string();

    let known_names = ["makefile", "dockerfile", "gemfile", "rakefile", "procfile"];
    let is_text = TEXT_EXTENSIONS.contains(&ext.as_str())
        || known_names.contains(&filename.to_lowercase().as_str());
    let is_document = DOCUMENT_EXTENSIONS.contains(&ext.as_str());

    if !is_text && !is_document {
        return Err(format!(
            "Unsupported file type: .{}. Supported: text, code, PDF, DOCX, XLSX, ODT.",
            ext
        ));
    }

    let metadata = fs::metadata(path)
        .map_err(|e| format!("Failed to read file metadata: {}", e))?;
    let size_bytes = metadata.len();

    // Extract content based on file type
    let content = if is_document {
        match ext.as_str() {
            "docx" | "doc" => extract_docx_text(path)?,
            "odt" => extract_odt_text(path)?,
            "pdf" => extract_pdf_text(path)?,
            "xlsx" | "xls" | "ods" => extract_spreadsheet_text(path)?,
            _ => return Err(format!("Document type .{} not yet supported", ext)),
        }
    } else {
        fs::read_to_string(path)
            .map_err(|e| format!("Failed to read file (may be binary): {}", e))?
    };

    // Truncate if too large
    let truncated = content.len() > MAX_TEXT_CHARS;
    let final_content = if truncated {
        let truncated_content: String = content.chars().take(MAX_TEXT_CHARS).collect();
        format!("{}\n\n(Content truncated — showing first {} of {} characters)", truncated_content, MAX_TEXT_CHARS, content.len())
    } else {
        content
    };

    // Exact when a local model is up (its own tokenizer); a safe ratio otherwise.
    let estimated_tokens = llm::count_tokens_text(&final_content).await;

    Ok(serde_json::json!({
        "filename": filename,
        "path": file_path,
        "size_bytes": size_bytes,
        "content": final_content,
        "truncated": truncated,
        "estimated_tokens": estimated_tokens,
    }))
}

/// The running local model's context in tokens; the RAM-tier baseline
/// before any model has loaded.
#[tauri::command]
async fn get_context_window_size() -> Result<u64, String> {
    let live = crate::llm::SEAT_FLAGS[crate::llm::FIRST].ctx_size.load(std::sync::atomic::Ordering::Relaxed);
    if live > 0 {
        return Ok(live as u64);
    }
    let sys = sysinfo::System::new_with_specifics(
        sysinfo::RefreshKind::nothing().with_memory(sysinfo::MemoryRefreshKind::everything()),
    );
    let total_ram_gb = sys.total_memory() as f64 / (1024.0 * 1024.0 * 1024.0);
    let ctx = if total_ram_gb >= 32.0 {
        16384
    } else if total_ram_gb >= 12.0 {
        8192
    } else {
        4096
    };
    Ok(ctx)
}

// ============================================================================
// Main Application Entry Point
// ============================================================================

/// What the webview's platform fix did at startup; logged once the logger is up.
static WEBVIEW_FIX: std::sync::OnceLock<flowsta_hc_lines::webview::Outcome> = std::sync::OnceLock::new();

/// Set as the quit sequence begins; the log filter reads it.
static CLOSING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The quit sequence has begun. A helper process is not started from here
/// on, and one whose start was already under way is stopped as soon as it
/// is held: a memory search in the same second as the quit left an
/// embedding helper running with no app (12-28).
pub(crate) fn is_closing() -> bool {
    CLOSING.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Started as the library's stop helper (`--hc-lines-interrupt <pid>`,
    // Windows): raise Ctrl-C in that sidecar's console and exit, before
    // anything of the app starts. Otherwise this notes that the executable
    // can be that helper, and a conductor is asked to shut down before it
    // is ended on Windows too.
    flowsta_hc_lines::process::interrupt_helper_or_continue();
    // Started as a sidecar's watcher (`--watch-sidecar <app pid> <sidecar
    // pid>`, macOS): wait for either to end, stop the sidecar if the app
    // went first, and exit, before anything of the app starts. Otherwise
    // this turns the watchers on: on a Mac nothing else ends the conductor
    // and the key store when the app is force-quit or crashes.
    flowsta_hc_lines::sidecar_watcher::run_as_sidecar_watcher_if_asked();
    // First, before anything starts a thread: on Linux with the NVIDIA driver
    // loaded, WebKitGTK 2.52 segfaults on a page change when NVIDIA's EGL
    // draws the window. The fix sets one or two environment variables for
    // the webview only (webview_env.rs takes them out of every child).
    let _ = WEBVIEW_FIX.set(flowsta_hc_lines::webview::apply());
    let builder = tauri::Builder::default();
    // UI test harness (e2e/README.md): the embedded WebDriver
    // server that @wdio/tauri-service drives. Compiled in ONLY with the
    // `e2e` feature - never in a release build.
    #[cfg(feature = "e2e")]
    let builder = builder.plugin(tauri_plugin_wdio_webdriver::init());
    // A second instance on shifted ports (YOAI_PORT_OFFSET - the two-device
    // harness) is a different app to this one: the single-instance hand-off
    // below is for the normal install only. instance_guard still locks the
    // shifted port set, so two instances on the SAME offset still exclude.
    let builder = if crate::ports::offset() == 0 {
        builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            use tauri::{Emitter, Manager};
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.set_focus();
            }
            // A yourownai:// link opened while the app runs arrives here as
            // the second instance's argument (Linux / Windows).
            if let Some(url) = args.iter().find(|a| a.starts_with("yourownai://")) {
                log::info!("[deep-link] a link was opened");
                let _ = app.emit("deep-link", url.clone());
            }
        }))
    } else {
        builder
    };
    builder
        // One instance only: two copies (e.g. a dev build beside the
        // installed release - same identifier, same models, same GPU, same
        // llama-server port) fight over everything; routing inside the
        // second instance sees a machine already occupied and picks
        // pathologically. A second launch focuses the existing window.
        // Registered FIRST per the plugin docs, so a losing instance exits
        // before any other plugin does work. NOT sufficient on its own: the
        // Windows impl silently lets the loser continue whenever the
        // winner's hidden message window isn't findable (simultaneous
        // double-launch, or a hung zombie) - instance_guard in setup() is
        // the authoritative lock.
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_http::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_window_state::Builder::new()
            // Remembers size/position/maximized on Windows, macOS, and Linux/X11.
            // NOTE: restore is a no-op on GNOME Wayland (the compositor owns window
            // geometry; saved size isn't honoured on creation, position can't be set
            // at all). An accepted limitation.
            .with_state_flags(tauri_plugin_window_state::StateFlags::all())
            .build())
        .plugin(tauri_plugin_log::Builder::new()
            .level(log::LevelFilter::Info)
            // The machine check asks the session bus once a minute, and zbus
            // logs every connection it opens at info: eight lines a minute.
            .level_for("zbus", log::LevelFilter::Warn)
            // Once the app is closing, the key store's clients warn that
            // each of their connections ended (about forty lines): that is
            // the stop the app asked for, said once by the quit sequence.
            .filter(|meta| !(CLOSING.load(std::sync::atomic::Ordering::Relaxed) && meta.target().starts_with("lair_keystore_api") && meta.level() == log::Level::Warn))
            // Keep rotated logs instead of discarding them - a support
            // case's history must survive an app restart (a beta failure's
            // log was lost to single-file rotation on 2026-08-06).
            .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepAll)
            .max_file_size(5_000_000)
            .build())
        .manage(LLMState::new())
        .manage(agent_bridge::AgentBridgeState::new())
        .invoke_handler(tauri::generate_handler![
            updater::update_status,
            updater::set_update_prefs,
            updater::dismiss_updated,
            updater::restart_to_update,
            updater::download_update_now,
            profile::profile_store_path,
            identity_watch::identity_switched,
            identity_watch::restart_after_identity_switch,
            inference_server::lan_access_status,
            inference_server::lan_access_set,
            inference_server::lan_access_regenerate_key,
            flowsta::flowsta_vault_status,
            flowsta::vault_sign,
            flowsta::verify_pack_signature,
            flowsta::flowsta_sign_in,
            flowsta::flowsta_sign_out,
            flowsta::flowsta_session,
            flowsta::flowsta_usage,
            flowsta::flowsta_link_url,
            flowsta::flowsta_handoff_url,
            flowsta::flowsta_account_url,
            flowsta::list_online_models,
            flowsta::list_online_providers,
            flowsta::vault_sign_document,
            vault_escrow::vault_lock_kind,
            vault_escrow::vault_escrow_sync,
            config_sync::config_sync_status,
            config_sync::devices_view,
            config_sync::config_sync_now,
            config_sync::fold_twins_now,
            config_sync::ai_lookalikes,
            config_sync::ai_pairing,
            config_sync::ai_pair_merge,
            config_sync::ai_pair_keep_apart,
            line_facts::line_status,
            line_facts::line_stop_waiting,
            line_facts::line_wait_again,
            commands_holochain::get_copy_transcript,
            memory_rows::save_memory_row,
            memory_rows::list_memory_rows,
            memory_rows::list_memory_rows_cached,
            memory_rows::list_memory_revisions,
            memory_rows::memory_would_replace,
            machine::machine_status,
            machine::machine_may_run,
            machine::machine_done,
            memory_slot::memory_slot_pick,
            memory_slot::memory_grades_set,
            memory_slot::memory_grades,
            memory_slot::memory_helper_needed,
            project_identity::project_identity_for,
            project_identity::is_project_folder,
            project_overview::project_overview,
            project_setup::project_setup,
            project_setup::set_project_choice,
            project_setup::answer_found_check,
            project_setup::project_level,
            project_setup::projects_elsewhere,
            project_setup::set_project_level,
            project_setup::carry_project_levels,
            project_asks::project_allowed,
            project_brings::project_brings,
            project_brings::set_project_brings,
            project_asks::project_ask_again,
            project_asks::project_next_time,
            request_look::request_look,
            project_instructions::project_instructions,
            project_instructions::change_project_instructions,
            project_instructions::add_project_rule,
            project_instructions::undo_project_rule,
            project_seen::answer_project_instructions,
            project_draft::draft_project_instructions,
            review::review_changes,
            review::stop_review,
            project_draft::stop_instructions_draft,
            project_draft::change_instructions_draft,
            project_overview::open_project_folder,
            tool_sessions::conversation_project_folder,
            tool_sessions::conversation_project,
            vault_escrow::vault_escrow_restore,
            vault_escrow::vault_escrow_keep_local,
            vault_escrow::vault_escrow_island_join,
            vault_escrow::vault_escrow_island_later,
            vault_escrow::vault_backup_now,
            vault_escrow::last_backup_outcome,
            vault_restore::vault_restore_conversations,
            vault_restore::vault_restore_pending,
            vault_restore::memory_reembed_pending,
            embedding_model::embedding_index_stale,
            embedding_model::embedding_index_mark_current,
            embedding_model::memory_mark_reembed_pending,
            corpus::corpus_reembed_all,
            vault_restore::memory_reembed_done,
            llm::get_system_info,
            llm::list_local_models,
            llm::register_model_draft,
            tuning::tuning_get,
            tuning::tuning_set,
            tuning::tuning_set_engine_threads,
            tuning::tuning_apply_now,
            tuning::tune_run,
            tuning::tune_cancel,
            tuning::tune_profiles_get,
            matrix::matrix_run,
            matrix::matrix_cancel,
            model_stats::model_stats,
            model_caps::model_caps_for,
            engine::engine_status,
            engine::download_cuda_engine,
            engine::remove_cuda_engine,
            engine::set_external_engine,
            engine::set_external_engine_key,
            engine::external_engine_info,
            engine::remove_external_engine,
            router::route_model,
            router::agent_best_local,
            router::everyday_model,
            router::live_web_cue,
            router::live_info_need,
            router::is_medical_query,
            router::routing_specialist_tasks,
            router::routing_defaults,
            router::routing_online_share_recent,
            router::routing_feedback,
            router::routing_feedback_reset,
            fit::assess_model_fit,
            fit::grade_catalog,
            reset::reset_to_defaults,
            llm::download_model,
            llm::warm_chat_prompt,
            llm::download_status,
            ocr::is_ocr_ready,
            ocr::ocr_scanned_pdf,
            ocr::read_picture_as_document,
            ocr::is_document_reader_ready,
            llm::delete_model,
            llm::get_models_directory,
            llm::models_disk_info,
            mlx_artifacts::download_mlx_artifact,
            mlx_artifacts::mlx_artifact_status,
            mlx_artifacts::delete_mlx_artifact,
            mlx_artifacts::retire_unlisted_mlx,
            mlx_engine::mlx_engine_status,
            mlx_engine::download_mlx_engine,
            mlx_engine::remove_mlx_engine,
            llm::set_models_directory,
            llm::is_model_downloaded,
            llm::load_model,
            llm::ensure_context,
            llm::context_room,
            llm::count_tokens,
            llm::ensure_vision,
            llm::is_model_too_big,
            llm::is_model_rejected,
            llm::get_current_model,
            llm::get_loaded_models,
            llm::get_answering_model,
            llm::is_model_ready,
            llm::second_seat_gives_way_dev,
            llm::is_llama_server_running,
            llm::is_llama_server_ready,
            llm::model_thinks_natively,
            inference_server::inference_port,
            llm::is_vision_ready,
            llm::find_vision_model,
            llm::start_llama_server,
            llm::engine_start_check,
            llm::stop_llama_server,
            llm::embed_texts,
            llm::stop_embedding_server,
            llm::utility_chat,
            llm::helper_step_aside,
            llm::stop_utility_server,
            agent_bridge::start_build_agent,
            project_turn::project_turn_changed,
            project_turn::project_turn_undone,
            project_changes::project_changes,
            project_changes::project_changes_fill,
            project_changes::project_change,
            project_copies::project_copy_place,
            project_copies::project_copy_belongs,
            project_copies::project_copy_now,
            project_copies::project_copy_bring_in,
            project_copies::project_copy_undo,
            project_copies::project_copy_put_together,
            project_copies::project_copy_choose,
            project_copies::project_copy_discard,
            project_copies::project_copies,
            project_copies::project_copies_of,
            project_copies::project_copy_conversation_deleted,
            agent_bridge::send_agent_prompt,
            agent_bridge::cancel_agent_turn,
            agent_bridge::respond_agent_permission,
            agent_bridge::download_sites,
            agent_bridge::forget_download_site,
            agent_bridge::set_agent_permission_mode,
            agent_bridge::stop_build_agent,
            web_fetch::web_read_page,
            web_fetch::web_read_page_full,
            inference_server::web_search_once_cmd,
            agent_bridge::build_agent_status,
            agent_bridge::read_agent_task_logs,
            build_install::build_install_status,
            build_install::download_build_agent,
            build_install::ensure_build_agent,
            build_install::uninstall_build_agent,
            agent_bridge::path_is_dir,
            agent_bridge::path_is_file,
            agent_bridge::agent_undo_turn,
            agent_bridge::agent_context_info,
            agent_bridge::agent_room,
            agent_bridge::agent_interject,
            agent_bridge::agent_stop_task,
            mcp::mcp_tools_signature,
            mcp::mcp_readiness,
            mcp::mcp_check_port,
            checks::project_checks_last,
            terminal::open_in_terminal,
            model_caps::agent_capability,
            model_caps::offline_agent_readiness,
            router::recent_routing_decisions,
            router::set_agent_online_override,
            router::alternate_online_agent,
            local_results::model_measurements,
            router::agent_stand_in_after_decline,
            router::online_fallback,
            router::online_when_device_did_not_know,
            router::online_auto_allowed,
            router::routing_breakdown,
            llm::stream_chat_completion,
            llm::cancel_chat_completion,
            save_ai_thumbnail,
            note_ai_configs_changed,
            get_ai_thumbnail,
            delete_ai_thumbnail,
            read_file_for_context,
            read_image_for_context,
            get_context_window_size,
            // Holochain transcript commands
            commands_holochain::provision_ai_agent,
            commands_holochain::cell_lineage_report,
            commands_holochain::cell_tidy,
            commands_holochain::get_conversations_cached,
            commands_holochain::provision_all_agents,
            commands_holochain::start_conversation,
            commands_holochain::record_transcript_entry,
            commands_holochain::record_grounding_annotation,
            commands_holochain::record_review,
            commands_holochain::record_brought,
            commands_holochain::record_undone,
            commands_holochain::holochain_ready,
            commands_holochain::get_my_transcript_turns,
            commands_holochain::get_conversations,
            commands_holochain::history_arrival,
            commands_holochain::conversation_arrival,
            commands_holochain::vault_is_locked,
            llm::e2e_lose_the_card,
            flowsta::e2e_set_online_failure,
            commands_holochain::project_memory_get,
            commands_holochain::project_memory_index_merge,
            commands_holochain::project_memory_save,
            commands_holochain::project_memory_note,
            commands_holochain::get_conversation_transcript,
            commands_holochain::ui_log,
            commands_holochain::get_ai_holochain_status,
            commands_holochain::purge_ai_app,
            commands_holochain::save_text_download,
            memory::get_memory_facts,
            memory_prompt::memory_for_turn,
            memory_prompt::memory_related,
            secret_mask::mask_text,
            memory_reading::memory_reading_status,
            memory_reading::memory_read_now,
            memory_quotes::memory_check_quotes,
            memory_quotes::memory_reply_checked,
            memory_reading::memory_given_texts,
            memory_reading::memory_conversation_at,
            memory_delete::memory_delete_preview,
            memory_delete::memory_conversation_deleted,
            memory_delete::memory_ai_delete_preview,
            memory_delete::memory_ai_deleted,
            memory_delete::memory_delete_all_preview,
            memory_delete::memory_delete_all,
            memory_delete::memory_deleted_all_at,
            memory_items::memory_items,
            memory_items::memory_keep,
            memory_items::memory_item_change,
            memory_items::memory_keep_words,
            memory_subjects::memory_map,
            memory_subjects::memory_map_conversations,
            memory_subjects::memory_subject_rename,
            memory_items::memory_changes,
            memory_items::memory_undo,
            memory_items::memory_not_replaced,
            memory_items::memory_replaces,
            memory_items::memory_said,
            memory_prompt::memory_in_replies,
            memory_prompt::memory_in_replies_set,
            memory_session::memory_session_given,
            memory_use::memory_conversation_use,
            memory_use::memory_conversation_use_set,
            memory_use::memory_conversations_not_used,
            memory_notes::memory_note_answered,
            memory_notes::memory_notes_follow,
            vault_restore::memory_restore_note,
            vault_restore::memory_restore_note_seen,
            memory_notes::memory_note_do_not_use,
            memory_notes::memory_notes_not_used,
            memory_notes::memory_note_use_again,
            memory_rule_offers::memory_rule_heard,
            memory_rule_offers::memory_rule_offer_answered,
            memory_rule_offers::memory_rule_offers_declined,
            memory_rule_offers::memory_rule_offer_forget,
            memory_migrate::memory_update_run,
            memory_migrate::memory_update_report,
            memory_items::memory_set_aside_remove_all,
            memory_items::memory_questions,
            memory_items::memory_question_answer,
            memory_items::memory_keep_quoted,
            memory_items::memory_keep_message,
            memory_items::memory_done_said,
            memory_check::memory_check_status,
            memory_tidying::memory_tidy_status,
            memory_tidying::memory_may_be_done,
            memory_tidying::memory_still_waiting,
            memory_tidying::memory_tidy_set,
            memory_tidying::memory_tidy_start_again,
            memory::save_memory_facts,
            transcript_memory::get_transcript_embeddings,
            corpus::corpus_import,
            corpus::corpus_cancel,
            corpus::corpus_busy,
            corpus::corpus_reread,
            corpus::corpus_relink,
            corpus::corpus_import_prepared,
            corpus::corpus_documents,
            corpus::corpus_grant,
            corpus::corpus_delete,
            corpus::sync::corpus_folder_add,
            corpus::sync::corpus_folders,
            corpus::sync::corpus_folder_map,
            corpus::sync::corpus_folder_notes_find,
            corpus::sync::corpus_folder_remove,
            corpus::sync::corpus_folder_sync,
            corpus::sync::corpus_folder_sync_cancel,
            corpus::sync::corpus_relink_one,
            corpus::sync::corpus_read_again,
            corpus::sync::corpus_locate,
            corpus::sync::corpus_search_missing,
            corpus::sync::corpus_check_one,
            transcript_search::transcript_search,
            transcript_search::transcript_search_all,
            transcript_search::transcript_search_build,
            transcript_search::transcript_search_status,
            transcript_search::transcript_search_cancel,
            transcript_search::conversation_text_state,
            transcript_search::conversation_text_page,
            transcript_search::conversation_text_fill,
            transcript_search::conversation_newest,
            corpus::corpus_set_mine,
            corpus::corpus_set_summary,
            corpus::corpus_recall,
            corpus::corpus_document_text,
            transcript_memory::save_transcript_embeddings,
            gpu_safety::gpu_safe_mode_status,
            gpu_safety::gpu_retry,
            diagnostics::export_diagnostics,
            diagnostics::copy_diagnostics,
            clipboard::copy_text,
            conversation_import::import_conversations_scan,
            conversation_import::import_detect_claude_code,
            conversation_import::import_detect_opencode,
            conversation_import::import_detect_codex,
            conversation_import::import_detect_cursor,
            conversation_import::import_archives_list,
            conversation_import::import_archive_get,
            conversation_import::import_archive_adopt,
            tool_sessions::tool_session_take_dev,
            tool_import::tool_import_status,
            tool_import::tool_import_set,
            tool_import::tool_projects,
            conversation_import::import_adopt_status,
            commands_holochain::delete_conversation,
            conversation_import::import_archive_delete,
            skills::skills_list,
            skills::skills_add_folder,
            skills::skills_add_zip,
            skills::skills_add_link,
            skills::skills_remove,
            skills::skills_skill_md,
            skills::skills_prompt_block,
            skills::skills_check_update,
            skills::skills_update,
            skills::skills_in_folder,
            mcp::mcp_list,
            mcp::mcp_add,
            mcp::mcp_icons,
            mcp::mcp_fetch_icon,
            mcp::mcp_remove,
            mcp::mcp_which,
            mcp::mcp_fetch_git,
            mcp::mcp_requirement_plan,
            mcp::mcp_requirement_install,
            mcp::mcp_set_config,
            mcp::mcp_config_status,
            mcp::mcp_source_check,
            mcp::mcp_source_update,
            mcp::mcp_blender_addon_status,
            mcp::mcp_blender_addon_install,
            mcp::tool_session_dir,
            mcp::mcp_start_failures,
            skills::skills_pack_zip,
            flowsta::share_submit,
        ])
        .setup(|app| {
            if let Some(fix) = WEBVIEW_FIX.get() {
                log::info!("[webview] Linux NVIDIA fix: {fix:?}");
            }
            // The system asking the app to quit (a logout, a session manager,
            // a closed terminal): say so in the log and quit the clean way, so
            // the model servers and helpers stop with it. Before 10-20 such an
            // exit left no line and orphaned its children. A hard kill still
            // leaves no trace - nothing can catch it.
            #[cfg(unix)]
            {
                let quit_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    use tokio::signal::unix::{signal, SignalKind};
                    let (Ok(mut term), Ok(mut hup)) = (signal(SignalKind::terminate()), signal(SignalKind::hangup())) else { return };
                    let which = tokio::select! {
                        _ = term.recv() => "SIGTERM",
                        _ = hup.recv() => "SIGHUP",
                    };
                    log::warn!("[exit] the system asked Your Own AI to quit ({which}) - shutting down cleanly");
                    quit_handle.exit(0);
                });
            }
            // UI test harness only: the driven window must be in front and
            // focused, or the compositor withholds frame callbacks and the
            // webview stops painting (no requestAnimationFrame, no
            // IntersectionObserver, so Qwik's visible tasks never run).
            #[cfg(feature = "e2e")]
            {
                use tauri::Manager;
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.set_always_on_top(true);
                    let _ = w.unminimize();
                    let _ = w.show();
                    let _ = w.set_focus();
                    log::info!("[e2e] window raised: visible={:?} focused={:?} minimized={:?}", w.is_visible(), w.is_focused(), w.is_minimized());
                }
            }
            // Identity profiles: pick (or create) the profile for the Flowsta
            // identity the Vault has unlocked right now, else the last one
            // used; a pre-profiles install is moved into a profile first.
            // Before anything opens a store or a data file.
            {
                let device_dir = app.path().app_data_dir().expect("Failed to get app data dir");
                let _ = std::fs::create_dir_all(&device_dir);
                let live = tauri::async_runtime::block_on(flowsta::vault_identity_quick())
                    .and_then(|(unlocked, key)| if unlocked { key } else { None });
                let root = profile::init(&device_dir, live.as_deref());
                log::info!("Profile root: {:?}", root);
                // After "Restart" into another identity's profile the OS
                // leaves focus behind the old window; come to the front now
                // and again once the conductor is ready.
                if identity_watch::take_relaunch_marker(&device_dir) {
                    log::info!("[identity] relaunched into this profile - bringing the window to the front");
                    identity_watch::bring_to_front(app.handle());
                }
            }

            // yourownai:// links (Add to Your Own AI on the site). Registered
            // at runtime so a dev build answers too; a first launch by link
            // arrives through on_open_url, a later one via single-instance.
            {
                use tauri::Emitter;
                use tauri_plugin_deep_link::DeepLinkExt;
                #[cfg(any(target_os = "linux", windows))]
                if let Err(e) = app.deep_link().register_all() {
                    log::warn!("[deep-link] register: {e}");
                }
                let handle = app.handle().clone();
                app.deep_link().on_open_url(move |event| {
                    for url in event.urls() {
                        log::info!("[deep-link] a link was opened");
                        let _ = handle.emit("deep-link", url.to_string());
                    }
                });
            }
            // Backfill model-artifact hashes for files downloaded before
            // hashing existed - delayed well past the launch grind, one
            // file at a time (model_hash module; provenance in records).
            {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(180)).await;
                    crate::model_hash::backfill_async(handle);
                });
            }
            // Surface which online-model endpoint is in use (prod vs a dev
            // override) so it's obvious at a glance in dev logs.
            log::info!(
                "Your Own AI {} starting ({} {})",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            // A run that closes says so as its last line; the diagnostic
            // report shows the end of the last run that did not.
            log::info!("{}", diagnostics::RUN_SAYS_WHEN_IT_CLOSES);
            log::info!("{}", diagnostics::RUN_KEEPS_NAMES_OUT);
            log::info!("[flowsta] online-model proxy: {}", flowsta::proxy_url());

            // Instance lock FIRST - before anything spawns. Exits here if
            // another live instance holds the port; clears zombie sessions
            // and orphaned sidecars (stale conductor/lair/llama-server from
            // a crashed run) so they can't poison this one.
            let inference_listener = instance_guard::acquire_or_exit(app.handle());
            // The app's own updates: the first check 90 s after start.
            if let Ok(device) = profile::device_root(app.handle()) {
                updater::spawn(app.handle().clone(), device);
            }
            // Windows: a console window titled with one of these is hidden.
            process_ext::register_title_markers(&["yourowai-holochain", "yourowai-lair-keystore", "llama-server"]); // a title containing one: the -07 sidecars too

            // Prime the CUDA compute-capability read (subprocess; done off
            // the startup path so no spawn decision ever waits on it).
            // ...and after an update that pins a newer engine, fetch it for
            // someone who has the NVIDIA engine, before the page asks for a
            // model (engine.rs, "The engine as an update's last step"). The
            // capability read comes first: an engine the card cannot run is
            // not fetched.
            // A helper the version before this one fetched ahead of the
            // update goes into place now, before any project can open.
            build_install::adopt_fetched_ahead(app.handle());
            parts::fetch_named_by_the_test(app.handle());
            {
                engine::expect_due_update(app.handle());
                let app_for_engine = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let _ = tauri::async_runtime::spawn_blocking(engine::prime_compute_cap).await;
                    engine::fetch_due_update(&app_for_engine);
                });
            }

            // Keep that proxy warm for signed-in users (cold start ≈ 3.5s).
            flowsta::spawn_proxy_keepalive(app.handle().clone());

            // Start the OpenAI-compatible inference server (external apps use
            // the user's custom AIs) on the listener the instance lock bound.
            inference_server::spawn(app.handle().clone(), inference_listener);

            // No eager llama-server start: with no model to serve it would sit
            // in "router mode" (b10355) answering every chat with a 400. The
            // server starts on the first model load instead (chat page ensures
            // the remembered model on mount).

            // Reconnect to Vault on launch if a prior link was wiped (e.g. Vault
            // was reset): re-link so YOAI reappears in Vault's connected apps,
            // matching ProofPoll. No-op when signed out; retries briefly so an
            // unlock shortly after launch still reconnects.
            // The Vault's identity changing under the running app.
            identity_watch::spawn(app.handle().clone());

            let link_app_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                flowsta::reconcile_vault_link_on_launch(link_app_handle.clone()).await;
                // With the link settled, reconcile the transcript-key escrow
                // too (write-if-absent only; conflicts wait for the user in
                // Settings). Covers signed-in users who never open Settings.
                let status = vault_escrow::vault_escrow_sync(link_app_handle.clone()).await;
                log::info!("[escrow] launch sync: {}", status.state);
                // A join waiting since the last session (its tray notice was
                // dismissed, or the app closed first) happens now, at launch,
                // before anything is in use: the swap relaunches in seconds.
                if status.state == "island_pending" {
                    match vault_escrow::vault_escrow_island_join(link_app_handle.clone()).await {
                        Ok(_) => return,
                        Err(e) => {
                            log::warn!("[escrow] join at launch did not run: {}", e);
                            if let Ok(port) = vault_escrow::escrow_port(&link_app_handle, true).await {
                                if let Some(devices) = device_sync::sibling_names(port).await {
                                    device_sync::report(&link_app_handle, &status.state, &devices);
                                }
                            }
                        }
                    }
                }
                // A Vault that is locked at launch is the common case for
                // someone who opens the app first: back up when it unlocks,
                // and once a day regardless of writes.
                if status.state == "vault_locked" {
                    vault_escrow::backup_when_vault_unlocks(&link_app_handle);
                }
                vault_escrow::start_daily_backup_check(&link_app_handle);
                vault_escrow::start_startup_escrow_sync(&link_app_handle);
                config_sync::start_config_sync_rounds(&link_app_handle);
                memory_rows::start_person_memory_sync(&link_app_handle);
                machine::start(&link_app_handle);
                llm::start_idle_unload(&link_app_handle);
                // The older idle tidy-up (merging rows by word overlap) is not
                // started any more: a merge it made came back after an undo.
                // Memory's own tidying takes its place.
                memory_reading::start(&link_app_handle);
                tool_import::start(&link_app_handle);
                memory_tidying::start(&link_app_handle);
                memory_keeping::start(&link_app_handle);
                memory_check::start(&link_app_handle);
                corpus::sync::start_folder_sync(&link_app_handle);
                tuning::refresh_gpu_choices(&link_app_handle);
                llm::start_memory_pressure_watch(&link_app_handle);
            });

            // Register Holochain state synchronously (manager filled when conductor starts)
            let hc_state = Arc::new(commands_holochain::HolochainState::new());
            app.manage(hc_state.clone());

            // Start Holochain conductor in background
            let hc_app_handle = app.handle().clone();
            // Identity-scoped data lives in the profile chosen at the top of
            // setup; the bundled resources resolve against the app data dir.
            let data_dir = profile::root(app.handle()).expect("Failed to get the profile root");
            let device_dir = profile::device_root(app.handle()).expect("Failed to get app data dir");
            let resource_dir = resolve_resource_dir(app.handle(), &device_dir);

            tauri::async_runtime::spawn(async move {
                log::info!("Starting Holochain conductor...");

                // Phase A: user data key + per-user network seed,
                // generated on first launch (standalone — no account).
                // A signed-in profile with no material yet joins the identity's
                // network (the Vault knows it) rather than founding its own.
                if vault_escrow::resolve_material_from_identity(&hc_app_handle, &data_dir).await.is_some() {
                    log::info!("Transcript material comes from the identity");
                }
                let recovery = match transcript_crypto::ensure_recovery_material(&data_dir) {
                    Ok(r) => r,
                    Err(e) => {
                        log::error!("Failed to prepare recovery material: {}", e);
                        return;
                    }
                };

                // A profile that knows nothing yet of the identity's other
                // devices reads where they are first (bounded): unknown
                // facts start the 0.6 line alone.
                line_facts::learn_before_first_start(&hc_app_handle, &data_dir).await;

                // The 0.7 line starts beside the 0.6 one for the move, from a
                // freshly prepared key store; its passes run once it joins.
                let fresh_on_07 = line_facts::fresh_starts_on_07(&hc_app_handle, &data_dir);
                let line_07 = move_07::line_07_for_start(&data_dir, &recovery, &resource_dir, fresh_on_07).await;
                match conductor::start_holochain(hc_app_handle.clone(), data_dir.clone(), line_07).await {
                    Ok(_session) => {
                        let resource_dir_for_watch = resource_dir.clone();
                        let manager = HolochainManager::new(resource_dir, recovery);

                        // With 0.6 leading: hot-swap its coordinator zomes to
                        // this build's version (no-op once applied; new
                        // externs reach existing cells without touching the
                        // DNA hash) and reconnect the agents of previous
                        // sessions. A 0.6 line that joins beside 0.7 does
                        // both when it joins.
                        if conductor::leading() == flowsta_hc_lines::Line::V06 {
                            if let Err(e) = dna::update_coordinators_sweep(
                                manager.admin_port(),
                                &manager.resource_dir,
                                &data_dir,
                            )
                            .await
                            {
                                log::warn!("Coordinator sweep failed: {}", e);
                            }
                            if let Err(e) = manager.reconnect_existing_agents().await {
                                log::warn!("Failed to reconnect existing agents: {}", e);
                            }
                        }

                        // Fill the OnceCell
                        let _ = hc_state.manager.set(manager);
                        log::info!("Holochain conductor ready");
                        // Keep each line's agents listed on its rendezvous when the
                        // conductor's own registration stalls (flowsta-hc-lines keeper).
                        conductor::supervisor().start_keeper([conductor::rendezvous_servers(), conductor::rendezvous_servers_07()]);
                        watch::start(hc_app_handle.clone(), data_dir.clone(), resource_dir_for_watch.clone());
                        if identity_watch::RELAUNCHED_INTO_IDENTITY.load(std::sync::atomic::Ordering::Relaxed) {
                            identity_watch::bring_to_front(&hc_app_handle);
                        }
                    }
                    Err(e) => {
                        log::error!("Failed to start Holochain conductor: {}", e);
                        log::error!("Transcripts will not be recorded this session");
                        let _ = hc_app_handle.emit(
                            "conductor-status",
                            conductor::ConductorStatus::Error {
                                message: e.clone(),
                            },
                        );
                    }
                }
            });

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app_handle, event| {
            // macOS: the slow start (identity probe, profiles, sidecars) can
            // finish after another app took the front, leaving the new window
            // behind it. Launching an app means using it: come forward once.
            #[cfg(target_os = "macos")]
            {
                if let RunEvent::Ready = event {
                    if let Some(w) = app_handle.get_webview_window("main") {
                        let _ = w.unminimize();
                        let _ = w.show();
                        let _ = w.set_focus();
                    }
                }
            }
            // Handle app exit - stop llama-server
            if let RunEvent::ExitRequested { .. } = event {
                // Clean exit → clear the GPU crash sentinel so this run isn't
                // counted as a hard crash by safe mode.
                gpu_safety::mark_clean_exit(app_handle);
                llm::clear_load_sentinel(app_handle);
                // A waiting update installs on quit where that asks no one
                // (Windows, macOS); everything stops first.
                updater::install_on_quit(app_handle, &profile::device_root(app_handle).unwrap_or_default());
                stop_everything(app_handle);
                // Linux: the page's processes end here, not in their own
                // clean-up (see `end_page_processes`).
                let ended = webview_env::end_page_processes();
                if ended > 0 {
                    log::info!("[exit] ended {} page process(es)", ended);
                }
            }
        });
}

/// Stop every process the app runs: the agents, the engine servers, then
/// the conductor and key store (asked and given their graces). At quit, and
/// before an update installs (Windows cannot replace a file in use).
pub(crate) fn stop_everything(app_handle: &AppHandle) {
    log::info!("[exit] Your Own AI is closing: stopping what it runs (the key store's connections end with it)");
    CLOSING.store(true, std::sync::atomic::Ordering::Relaxed);
    println!("[Exit] Stopping llama-server...");
    agent_bridge::kill_on_exit(app_handle);
    let llm_state = app_handle.state::<LLMState>();

    // Use blocking lock since we're in sync context
    let mut server_process = llm_state.first().server_process.blocking_lock();
    let mut is_running = llm_state.first().is_server_running.blocking_lock();

    if let Some(child) = server_process.take() {
        if let Err(e) = child.kill() {
            eprintln!("[Exit] Failed to stop llama-server: {}", e);
        } else {
            println!("[Exit] llama-server stopped");
        }
        *is_running = false;
    }
    drop(server_process);
    drop(is_running);

    // Stop the embedding server too, if it was started.
    if let Some(child) = llm_state.embed_process.blocking_lock().take() {
        let _ = child.kill();
        *llm_state.embed_running.blocking_lock() = false;
        println!("[Exit] embedding server stopped");
    }

    // The document reader's engine, when a read is under way.
    doc_reader::stop_engine();

    // Stop the utility server too, if it was started.
    if let Some(child) = llm_state.util_process.blocking_lock().take() {
        let _ = child.kill();
        *llm_state.util_running.blocking_lock() = false;
        println!("[Exit] utility server stopped");
    }

    // Stop the conductor, then the key store: each is asked and given its
    // grace, a start under way ends first.
    println!("[Exit] Stopping Holochain conductor...");
    conductor::stop_for_good();
    println!("[Exit] Holochain stopped");
    log::info!("{}", diagnostics::RUN_CLOSED);
}

/// Where the bundled resources (hApp bundle, pdfium) live. `resource_dir()`
/// can fail outright on some Windows boxes (seen in the field: custom-drive
/// install, AV interference - same failure Vault hit and fixed). A panic
/// here killed the app at startup with no window; fall back to the
/// exe-relative resources dir, then the data dir - loudly, so the log
/// names the real problem.
#[cfg(debug_assertions)]
pub(crate) fn resolve_resource_dir(
    _app_handle: &tauri::AppHandle,
    _data_dir: &std::path::Path,
) -> std::path::PathBuf {
    // Dev mode: Tauri doesn't copy resources to target/debug/, point at the
    // source resources/ folder.
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources")
}

#[cfg(not(debug_assertions))]
pub(crate) fn resolve_resource_dir(
    app_handle: &tauri::AppHandle,
    data_dir: &std::path::Path,
) -> std::path::PathBuf {
    use tauri::Manager;
    match app_handle.path().resource_dir() {
        Ok(d) => return d.join("resources"),
        Err(e) => log::warn!(
            "[resources] resource_dir() failed: {} - trying exe-relative resources",
            e
        ),
    }
    match std::env::current_exe() {
        Ok(exe) => {
            if let Some(dir) = exe.parent() {
                let candidate = dir.join("resources");
                if candidate.is_dir() {
                    log::warn!("[resources] using exe-relative resources at {:?}", candidate);
                    return candidate;
                }
                log::warn!(
                    "[resources] exe-relative resources missing at {:?}",
                    candidate
                );
            }
        }
        Err(e) => log::warn!("[resources] current_exe() failed: {}", e),
    }
    log::warn!(
        "[resources] falling back to data dir {:?} - bundled resources will only be found if copied there",
        data_dir
    );
    data_dir.to_path_buf()
}

#[cfg(test)]
mod multi_device_live; // two real conductors, one seed (the design notes §9)

#[cfg(test)]
mod spreadsheet_date_tests {
    use super::spreadsheet_date_text;
    use calamine::{ExcelDateTime, ExcelDateTimeType};

    #[test]
    fn a_date_cell_reads_as_a_date() {
        // 46095 is 2026-03-14 in the 1900 system.
        let d = ExcelDateTime::new(46095.0, ExcelDateTimeType::DateTime, false);
        assert_eq!(spreadsheet_date_text(&d), "2026-03-14");
        let d = ExcelDateTime::new(46095.75, ExcelDateTimeType::DateTime, false);
        assert_eq!(spreadsheet_date_text(&d), "2026-03-14 18:00:00");
    }

    #[test]
    fn a_time_and_a_length_of_time() {
        let t = ExcelDateTime::new(0.5, ExcelDateTimeType::DateTime, false);
        assert_eq!(spreadsheet_date_text(&t), "12:00:00");
        let d = ExcelDateTime::new(1.5, ExcelDateTimeType::TimeDelta, false);
        assert_eq!(spreadsheet_date_text(&d), "36:00:00");
    }
}

#[cfg(test)]
mod attachment_extractor_smoke {
    //! Real-file smoke for the attachment extractors - the crates under them
    //! (pdf-extract/lopdf, calamine/quick-xml) parse USER input, so every
    //! bump must be proven against real documents, not just compiled.
    //! `#[ignore]` because the files live on a developer machine: run with
    //! `YOAI_SMOKE_PDF=/path/a.pdf YOAI_SMOKE_XLSX=/path/b.xlsx cargo test
    //! --lib attachment_extractor_smoke -- --ignored --nocapture`.
    use super::{extract_pdf_text, extract_spreadsheet_text};

    #[test]
    #[ignore]
    fn pdf_extracts_real_text() {
        let Ok(p) = std::env::var("YOAI_SMOKE_PDF") else { return };
        let text = extract_pdf_text(std::path::Path::new(&p)).expect("pdf extraction");
        assert!(text.len() > 200, "expected substantial text, got {} chars", text.len());
        eprintln!("pdf: {} chars, starts: {:?}", text.len(), &text[..text.len().min(120)]);
    }

    #[test]
    #[ignore]
    fn spreadsheet_extracts_real_cells() {
        let Ok(p) = std::env::var("YOAI_SMOKE_XLSX") else { return };
        let text = extract_spreadsheet_text(std::path::Path::new(&p)).expect("spreadsheet extraction");
        assert!(text.len() > 20, "expected cell data, got {} chars", text.len());
        eprintln!("xlsx: {} chars, starts: {:?}", text.len(), &text[..text.len().min(120)]);
    }
}
