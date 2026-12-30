//! What may leave the computer in a report a person sends us by hand.
//!
//! The truth matrix (its grading part too) and the diagnostic report each
//! write one text file. Every line passes through `Scrub::line` (a line of
//! the app's log through `Scrub::log_line`) before it is written, whatever
//! the code that wrote the line put in it: a second net under code that is
//! written to carry no private data in the first place. It removes the home
//! folder, the OS account's name and the computer's, any path (the app's own
//! folders are named by what they are), any address that is not this
//! computer's own, email addresses, keys and hashes, and the names of model
//! files that are not in our catalog (a model the person made or named
//! themselves).
//!
//! The log itself holds no names: an AI, a project, a document or another
//! device is written as "AI 2" (`nth`), numbered as this run meets them.

use std::sync::Mutex;

static NAMED: Mutex<Vec<(&'static str, String)>> = Mutex::new(Vec::new());

/// What the log calls something the person named: its kind and a number,
/// the same one for as long as the app runs.
pub(crate) fn nth(kind: &'static str, name: &str) -> String {
    let name = name.trim();
    if name.is_empty() || matches!(name, "the AI" | "another device" | "?") {
        return format!("one {kind}");
    }
    let Ok(mut named) = NAMED.lock() else { return format!("one {kind}") };
    if !named.iter().any(|(k, n)| *k == kind && n == name) {
        named.push((kind, name.to_string()));
    }
    let n = named.iter().filter(|(k, _)| *k == kind).position(|(_, n)| n == name).unwrap_or(0) + 1;
    format!("{kind} {n}")
}

/// What this computer would otherwise give away, gathered once per report.
pub struct Scrub {
    /// The home folder as the OS spells it, and with the other slash.
    homes: Vec<String>,
    /// The OS account name (and the home folder's own name), lower case.
    users: Vec<String>,
    /// A model file that is not in the catalog, and what the report calls it.
    own_models: Vec<(String, String)>,
    /// The computer's name on its network, lower case.
    computers: Vec<String>,
    /// The app's own folders, the longest first: where, what the report
    /// calls it, and how much of what follows may be read.
    folders: Vec<(String, String, Tail)>,
}

/// How much of a path inside one of the app's own folders a report shows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Tail {
    /// All of it: only our own files are there.
    Whole,
    /// Its first folder or file, which the app names.
    First,
}

fn catalog_holds(name: &str) -> bool {
    include_str!("../../src/data/recommended-models.ts").contains(&format!("'{name}'"))
}

impl Scrub {
    /// For this computer: the home folder and account from the environment,
    /// and `model_names` (files and folders in the models folder) checked
    /// against the catalog.
    pub fn for_this_computer(model_names: &[String]) -> Self {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let home = env("USERPROFILE").or_else(|| env("HOME")).unwrap_or_default();
        let mut users: Vec<String> = ["USER", "USERNAME", "LOGNAME"].iter().filter_map(|k| env(k)).collect();
        if let Some(last) = home.rsplit(['/', '\\']).next() {
            users.push(last.to_string());
        }
        let mut s = Self::new(&home, &users, model_names);
        s.name_computer(env("COMPUTERNAME").into_iter().chain(sysinfo::System::host_name()));
        s
    }

    fn name_computer(&mut self, names: impl Iterator<Item = String>) {
        // A name every such computer has says nothing, and it stands in
        // lines that matter ("OS: Fedora 45").
        const COMMON: &[&str] = &["localhost", "fedora", "ubuntu", "debian", "linux", "windows", "desktop", "laptop", "computer", "mac", "macbook"];
        for n in names {
            let n = n.trim().to_lowercase();
            for n in [n.split('.').next().unwrap_or("").to_string(), n] {
                if n.chars().count() >= 3 && !COMMON.contains(&n.as_str()) {
                    self.computers.push(n);
                }
            }
        }
        self.computers.sort_by_key(|n| std::cmp::Reverse(n.len()));
        self.computers.dedup();
    }

    /// The app's own folders, so that a path in one of them says which.
    pub(crate) fn with_folders(mut self, folders: Vec<(std::path::PathBuf, &str, Tail)>) -> Self {
        for (path, label, tail) in folders {
            let at = path.to_string_lossy().trim_end_matches(['/', '\\']).to_string();
            if at.len() < 4 {
                continue;
            }
            let label = match drive_of(&at) {
                Some(d) if d != 'C' => format!("<{label} on {d}:>"),
                _ => format!("<{label}>"),
            };
            for spelled in [at.clone(), at.replace('\\', "/"), at.replace('\\', "\\\\")] {
                if !self.folders.iter().any(|(p, _, _)| *p == spelled) {
                    self.folders.push((spelled, label.clone(), tail));
                }
            }
        }
        self.folders.sort_by_key(|(p, _, _)| std::cmp::Reverse(p.len()));
        self
    }

    pub fn new(home: &str, users: &[String], model_names: &[String]) -> Self {
        let mut homes = Vec::new();
        if home.len() > 3 {
            homes.push(home.to_string());
            let flipped = if home.contains('\\') { home.replace('\\', "/") } else { home.replace('/', "\\") };
            if flipped != home {
                homes.push(flipped);
            }
        }
        let mut users: Vec<String> = users.iter().map(|u| u.trim().to_lowercase()).filter(|u| u.chars().count() >= 3).collect();
        users.sort();
        users.dedup();
        let mut own: Vec<&String> = model_names.iter().filter(|n| !catalog_holds(n)).collect();
        own.sort();
        own.dedup();
        // The longest name first: one own name may contain another.
        let mut own_models: Vec<(String, String)> = own
            .iter()
            .enumerate()
            .map(|(i, n)| ((*n).clone(), format!("your-own-model-{}{}", i + 1, if n.to_lowercase().ends_with(".gguf") { ".gguf" } else { "" })))
            .collect();
        own_models.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        Scrub { homes, users, own_models, computers: Vec::new(), folders: Vec::new() }
    }

    /// One report line, safe to send.
    pub fn line(&self, line: &str) -> String {
        self.clean(line, false)
    }

    /// One line of the app's log, safe to send. More is taken out than of a
    /// line written for a report: an error can quote what it was given.
    pub(crate) fn log_line(&self, line: &str) -> String {
        if line.contains("[ui] [page] ") {
            return crate::matrix::page_error_line(line).unwrap_or_else(|| "(an error of the page)".into());
        }
        // What reads a document says what it met in it.
        if let Some(at) = ["[pdf_extract", "[lopdf"].iter().find_map(|m| line.find(m)) {
            return format!("{}[reading a document] (left out)", &line[..at]);
        }
        self.clean(&hide_model_facts(line), true)
    }

    fn clean(&self, line: &str, log: bool) -> String {
        // What may be read is set aside while the rest is looked at.
        let mut kept: Vec<String> = Vec::new();
        let mut s: String = line.chars().filter(|c| !matches!(c, '\u{e000}' | '\u{e001}' | '\u{e002}')).collect();
        for (n, (at, _, _)) in self.folders.iter().enumerate() {
            s = replace_folder(&s, at, &format!("\u{e002}{n}\u{e002}"));
        }
        for h in &self.homes {
            s = replace_ignoring_case(&s, h, "~");
        }
        for (name, alias) in &self.own_models {
            s = s.replace(name.as_str(), alias);
        }
        // An engine message can cut a file name short ("...-00003-of-0000]"):
        // the whole name is then not there to find, and its beginning is as
        // telling as the whole.
        for (name, alias) in &self.own_models {
            s = replace_cut_name(&s, name, alias);
        }
        s = self.hide_paths(&s, &mut kept);
        if log {
            s = hide_quoted(&s);
        }
        // The engine's own words are full of dotted names that are not hosts.
        let engine = log && ["[llama-server]", "[embed-server]", "[util-server]", "[swiftlm]"].iter().any(|t| s.contains(t));
        // Word by word, the spacing kept (the report's columns are padded).
        s = s.split(' ').map(|w| scrub_word(w, engine)).collect::<Vec<_>>().join(" ");
        for (n, k) in kept.iter().enumerate() {
            s = s.replace(&format!("\u{e000}{n}\u{e001}"), k);
        }
        for c in &self.computers {
            s = replace_whole_word(&s, c, "<computer>");
        }
        for u in &self.users {
            s = replace_whole_word(&s, u, "<user>");
        }
        if log {
            s = hide_named(&s);
        }
        s
    }

    /// Every path in the line, to its end: a folder's name can hold spaces,
    /// so a path runs on to a mark that ends it, not to the next space.
    fn hide_paths(&self, s: &str, kept: &mut Vec<String>) -> String {
        let mut out = String::with_capacity(s.len());
        let mut i = 0;
        while i < s.len() {
            let c = s[i..].chars().next().unwrap_or(' ');
            let before = s[..i].chars().next_back();
            let own = c == '\u{e002}';
            if !(own || begins_path(s, i, before)) {
                out.push(c);
                i += c.len_utf8();
                continue;
            }
            let end = path_end(s, i, before);
            let path = &s[i..end];
            let shown = if own {
                self.own_folder_shown(path)
            } else if of_the_system(path) {
                path.to_string()
            } else {
                let place = match drive_of(path) {
                    Some(d) => format!("<path on {d}:>"),
                    None => "<path>".to_string(),
                };
                match path.rsplit(['/', '\\']).next().filter(|f| catalog_holds(f) || f.starts_with("your-own-model-")) {
                    Some(file) => format!("{place}/{file}"),
                    None => place,
                }
            };
            out.push_str(&format!("\u{e000}{}\u{e001}", kept.len()));
            kept.push(shown);
            i = end;
        }
        out
    }

    fn own_folder_shown(&self, path: &str) -> String {
        let mut parts = path.trim_start_matches('\u{e002}').splitn(2, '\u{e002}');
        let n: usize = parts.next().and_then(|n| n.parse().ok()).unwrap_or(usize::MAX);
        let Some((_, label, tail)) = self.folders.get(n) else { return "<path>".into() };
        let rest: Vec<&str> = parts.next().unwrap_or("").split(['/', '\\']).filter(|p| !p.is_empty()).collect();
        match (rest.as_slice(), tail) {
            ([], _) => label.clone(),
            (all, Tail::Whole) => format!("{label}/{}", all.join("/")),
            ([one], Tail::First) => format!("{label}/{one}"),
            ([first, .., last], Tail::First) if catalog_holds(last) => format!("{label}/{first}/{last}"),
            ([first, ..], Tail::First) => format!("{label}/{first}/…"),
        }
    }
}

/// `C:\\x` or `C:/x`: its drive, in capitals.
fn drive_of(path: &str) -> Option<char> {
    let b = path.as_bytes();
    (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/')).then(|| b[0].to_ascii_uppercase() as char)
}

fn begins_path(s: &str, i: usize, before: Option<char>) -> bool {
    if before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '/' | '\\' | '_' | '-' | '.' | '~' | '>' | '\u{e001}')) {
        return false;
    }
    let rest = &s[i..];
    let next = rest.chars().nth(1);
    // A model's own mark ("</s>").
    if before == Some('<') && rest.starts_with('/') {
        return false;
    }
    match rest.chars().next() {
        Some('~') => matches!(next, Some('/' | '\\')),
        Some('\\') => next == Some('\\'),
        Some('/') => next.is_some_and(|c| c.is_alphanumeric() || matches!(c, '.' | '_')) && !is_engine_address(rest),
        _ => drive_of(rest).is_some(),
    }
}

/// Where the path that begins at `from` ends.
fn path_end(s: &str, from: usize, before: Option<char>) -> usize {
    let rest = &s[from..];
    if let Some(q) = before.filter(|c| matches!(c, '"' | '`' | '\'')) {
        if let Some(at) = rest.find(q) {
            return from + at;
        }
    }
    const MARKS: &[&str] = &["\"", "`", ": ", ", ", "; ", " (", ")", " -> ", " → ", " - ", " | ", " › ", "]", "' "];
    let mark = |after: usize| MARKS.iter().filter_map(|m| rest[after..].find(m).map(|at| (after + at, m.len()))).min();
    let (mut end, _) = mark(0).unwrap_or((rest.len(), 0));
    // What follows a mark is still this path when it goes on with a slash
    // ("Work - Acme (old)/plan.txt"), unless something else begins there.
    let mut look = end;
    while let Some((at, len)) = mark(look) {
        let from = at + len;
        let to = mark(from).map_or(rest.len(), |(at, _)| at);
        let part = &rest[from..to];
        let mut p = from;
        let another = part.contains("://")
            || part.split(' ').any(|w| {
                let here = p;
                p += w.len() + 1;
                begins_path(rest, here, rest[..here].chars().next_back().filter(|c| *c != ')'))
            });
        if another && !(part.starts_with(['/', '\\']) && rest[..from].ends_with(')')) {
            break;
        }
        if part.split(' ').any(|w| w.contains('\\') || (w.contains('/') && !is_figure(w))) {
            end = to;
        }
        look = from;
    }
    // A file's ending ends the path: "x.gguf with 4096 tokens" goes on after it.
    const ENDINGS: &[&str] = &[".gguf ", ".exe ", ".dll ", ".so ", ".dylib ", ".json ", ".sqlite ", ".log ", ".sock "];
    let last_slash = rest[..end].rfind(['/', '\\']).unwrap_or(0);
    let cut = ENDINGS.iter().filter_map(|e| rest[last_slash..end].find(e).map(|at| last_slash + at + e.len() - 1)).min();
    from + cut.unwrap_or(end)
}

/// "31.2 tok/s", "3/4": a slash that is not a path's.
fn is_figure(w: &str) -> bool {
    let w = w.trim_end_matches(|c: char| !c.is_alphanumeric());
    w.ends_with("/s") || w.chars().all(|c| c.is_ascii_digit() || matches!(c, '/' | '.' | '%'))
}

/// The engine's own addresses ("POST /v1/chat/completions").
fn is_engine_address(s: &str) -> bool {
    ["/v1/", "/health", "/props", "/slots", "/completion", "/tokenize", "/embedding", "/infill"].iter().any(|p| s.starts_with(p))
}

/// Folders every computer of its kind has.
fn of_the_system(path: &str) -> bool {
    let p = path.to_lowercase().replace('\\', "/").replace("//", "/");
    !p.contains(' ') && !p.contains("/../") && (p.starts_with("c:/windows/") || ["/usr/", "/lib/", "/lib64/", "/system/library/", "/proc/"].iter().any(|d| p.starts_with(d)))
}

/// Text in quotes that is more than one word: an error quotes what it was
/// given, and that can be the person's own.
fn hide_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find(['"', '`']) {
        let q = if rest[at..].starts_with('"') { '"' } else { '`' };
        out.push_str(&rest[..=at]);
        rest = &rest[at + 1..];
        // What the records' program says of itself is worth reading, unless it
        // quotes something in turn.
        let its_own = out.ends_with("InternalError(\"") || out.ends_with("Skipped(\"");
        let end = rest.find(q);
        let inner = &rest[..end.unwrap_or(rest.len())];
        if its_own && end.is_some() && !inner.ends_with('\\') {
            out.push_str(inner);
            out.push(q);
            rest = &rest[inner.len() + 1..];
            continue;
        }
        if inner.ends_with('\\') {
            // Quotes inside quotes: where they end cannot be told.
            out.push('…');
            rest = "";
            break;
        }
        out.push_str(if inner.contains(char::is_whitespace) || inner.len() > 80 { "…" } else { inner });
        match end {
            Some(e) => {
                out.push(q);
                rest = &rest[e + 1..];
            }
            None => rest = "",
        }
    }
    out.push_str(rest);
    out
}

/// The engine prints what a model file says about itself. The kind and size
/// matter; its name, author and addresses can be the person's own.
fn hide_model_facts(line: &str) -> String {
    let Some(at) = line.find("general.") else { return line.to_string() };
    let key: String = line[at + "general.".len()..].chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.')).collect();
    if matches!(key.as_str(), "architecture" | "type" | "file_type" | "quantization_version" | "size_label") {
        return line.to_string();
    }
    format!("{}general.{key} (left out)", &line[..at])
}

/// Names this run has met, should a line still carry one as it is.
fn hide_named(s: &str) -> String {
    let named = NAMED.lock().map(|n| n.clone()).unwrap_or_default();
    let mut s = s.to_string();
    for (kind, name) in named.iter().filter(|(_, n)| n.chars().count() >= 4) {
        if s.contains(name.as_str()) {
            s = replace_exact_word(&s, name, &nth(kind, name));
        }
    }
    s
}

fn replace_exact_word(s: &str, word: &str, with: &str) -> String {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while let Some(at) = s[i..].find(word) {
        let (start, end) = (i + at, i + at + word.len());
        let inside = s[..start].chars().next_back().is_some_and(is_word) || s[end..].chars().next().is_some_and(is_word);
        out.push_str(&s[i..start]);
        out.push_str(if inside { word } else { with });
        i = end;
    }
    out.push_str(&s[i..]);
    out
}

/// A folder where it stands, not a longer name that begins alike.
fn replace_folder(s: &str, folder: &str, with: &str) -> String {
    let (ls, lf) = (s.to_lowercase(), folder.to_lowercase());
    if ls.len() != s.len() || lf.is_empty() {
        return s.replace(folder, with);
    }
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while let Some(at) = ls[i..].find(&lf) {
        let (start, end) = (i + at, i + at + lf.len());
        let more = s[end..].chars().next().is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'));
        out.push_str(&s[i..start]);
        out.push_str(if more { &s[start..end] } else { with });
        i = end;
    }
    out.push_str(&s[i..]);
    out
}

/// A key, token or hash written out: a long run of letters and digits.
fn holds_secret(w: &str) -> bool {
    let long = |min: usize, ok: fn(char) -> bool| w.split(|c: char| !ok(c)).any(|r| r.len() >= min && r.chars().any(|c| c.is_ascii_digit()));
    long(32, |c| c.is_ascii_hexdigit()) || long(40, |c| c.is_ascii_alphanumeric()) || w.starts_with("eyJ") || (w.starts_with("sk-") && w.len() > 20)
}

/// An IPv6 address or a network card's number.
fn is_hardware_or_ipv6(w: &str) -> bool {
    let host = w.split(']').next().unwrap_or("").split('%').next().unwrap_or("");
    let six: Vec<&str> = host.split([':', '-']).collect();
    let card = six.len() == 6 && six.iter().all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()));
    card || (host.parse::<std::net::Ipv6Addr>().is_ok_and(|a| !a.is_loopback() && !a.is_unspecified()))
}

/// The shortest beginning of a name that is still treated as the name.
const CUT_NAME_LEAST: usize = 12;

/// A name of the person's own that was cut short: its longest beginning
/// of `CUT_NAME_LEAST` characters or more that stands in `s` with no more
/// of a file name after it, replaced by the alias. A beginning that a
/// catalog file's name shares is left: that line may be about the catalog's
/// file.
fn replace_cut_name(s: &str, name: &str, alias: &str) -> String {
    let in_file_name = |c: char| c.is_alphanumeric() || matches!(c, '.' | '_' | '-');
    let ends: Vec<usize> = name.char_indices().map(|(i, _)| i).skip(CUT_NAME_LEAST).collect();
    for end in ends.into_iter().rev() {
        let part = &name[..end];
        if !s.contains(part) || catalog_holds_beginning(part) {
            continue;
        }
        let short = alias.strip_suffix(".gguf").unwrap_or(alias);
        let mut out = String::with_capacity(s.len());
        let mut i = 0;
        let mut changed = false;
        while let Some(at) = s[i..].find(part) {
            let (start, stop) = (i + at, i + at + part.len());
            let more = s[stop..].chars().next().map(in_file_name).unwrap_or(false);
            out.push_str(&s[i..start]);
            if more {
                out.push_str(part);
            } else {
                out.push_str(short);
                changed = true;
            }
            i = stop;
        }
        out.push_str(&s[i..]);
        if changed {
            return out;
        }
    }
    s.to_string()
}

fn catalog_holds_beginning(part: &str) -> bool {
    include_str!("../../src/data/recommended-models.ts").contains(&format!("'{part}"))
}

fn replace_ignoring_case(s: &str, needle: &str, with: &str) -> String {
    let (ls, ln) = (s.to_lowercase(), needle.to_lowercase());
    // Lower-casing can change a string's byte length in rare alphabets:
    // then only the exact spelling is replaced.
    if ls.len() != s.len() || ln.is_empty() {
        return s.replace(needle, with);
    }
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while let Some(at) = ls[i..].find(&ln) {
        out.push_str(&s[i..i + at]);
        out.push_str(with);
        i += at + ln.len();
    }
    out.push_str(&s[i..]);
    out
}

fn replace_whole_word(s: &str, word_lower: &str, with: &str) -> String {
    let ls = s.to_lowercase();
    if ls.len() != s.len() {
        return s.to_string();
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while let Some(at) = ls[i..].find(word_lower) {
        let (start, end) = (i + at, i + at + word_lower.len());
        let before = s[..start].chars().next_back().map(is_word).unwrap_or(false);
        let after = s[end..].chars().next().map(is_word).unwrap_or(false);
        out.push_str(&s[i..start]);
        out.push_str(if before || after { &s[start..end] } else { with });
        i = end;
    }
    out.push_str(&s[i..]);
    out
}

/// A Holochain key or hash: `uhC` and at least thirty more base64url characters.
fn holds_holochain_id(w: &str) -> bool {
    w.match_indices("uhC").any(|(at, _)| w[at..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').count() >= 33)
}

fn is_ipv4(w: &str) -> bool {
    let host = w.split(':').next().unwrap_or("");
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.len() <= 3 && p.chars().all(|c| c.is_ascii_digit()))
}

fn own_computer(host: &str) -> bool {
    let h = host.split(':').next().unwrap_or("");
    matches!(h, "127.0.0.1" | "localhost" | "0.0.0.0") || host.starts_with("[::1]")
}

/// A bare host name (`news.example.org`, with a port or not): dotted parts
/// of letters, digits and hyphens ending in letters, that is not a file
/// name the report prints and not one of our own public servers.
fn is_host_name(w: &str) -> bool {
    let host = w.split(':').next().unwrap_or("").to_lowercase();
    let parts: Vec<&str> = host.split('.').collect();
    let Some(last) = parts.last() else { return false };
    if parts.len() < 2 || !(2..=12).contains(&last.len()) || !last.chars().all(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    if !parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')) {
        return false;
    }
    const FILE_ENDINGS: &[&str] = &["gguf", "js", "json", "md", "txt", "rs", "ts", "tsx", "py", "exe", "dll", "so", "dylib", "log", "yaml", "yml", "toml", "gitignore", "bin", "safetensors", "png", "pdf", "html", "css"];
    if FILE_ENDINGS.contains(last) {
        return false;
    }
    !is_ours(&host)
}

/// One of our own public servers.
fn is_ours(host: &str) -> bool {
    let h = host.split(':').next().unwrap_or("");
    ["flowsta.com", "yourownai.net"].iter().any(|d| h.strip_suffix(d).is_some_and(|before| before.is_empty() || before.ends_with('.')))
}

fn scrub_word(word: &str, engine: bool) -> String {
    // Brackets, quotes and sentence marks around a word stay where they are.
    let trim: &[char] = &['(', ')', '[', ']', '{', '}', '"', '\'', '`', ',', ';', '<', '>'];
    let core = word.trim_matches(trim).trim_end_matches(['.', ':', '!', '?']);
    if core.is_empty() {
        return word.to_string();
    }
    let put = |with: &str| word.replacen(core, with, 1);
    if let Some(at) = core.find("://") {
        let rest = &core[at + 3..];
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        return if own_computer(host) || is_ours(host) { put(&format!("{}://{host}", &core[..at])) } else { put("<address>") };
    }
    if let Some(at) = core.find("external:") {
        return put(&format!("{}external:<model>", &core[..at]));
    }
    if holds_holochain_id(core) || holds_secret(core) {
        return put("<key>");
    }
    if let Some(at) = core.find('@') {
        if at > 0 && core[at + 1..].contains('.') {
            return put("<email>");
        }
    }
    // The engine begins its lines with a time in four parts ("7.38.698.663").
    if (is_ipv4(core) && !own_computer(core) && (!engine || core.contains(':'))) || is_hardware_or_ipv6(core) {
        return put("<address>");
    }
    if !engine && is_host_name(core) {
        return put("<address>");
    }
    if is_engine_address(core) || word.contains("</") {
        return word.to_string();
    }
    let b = core.as_bytes();
    let drive = b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/');
    let slashes = core.matches('/').count();
    if core.contains('\\') || drive || core.starts_with("~/") || (core.starts_with('/') && core.len() > 1 && core[1..].chars().any(|c| c.is_alphabetic())) || slashes >= 2 {
        return put("<path>");
    }
    word.to_string()
}

#[cfg(test)]
mod tests {
    use super::Scrub;

    fn scrub() -> Scrub {
        let mut s = without_computer();
        s.name_computer(["Erins-Den.local".to_string(), "fedora".into()].into_iter());
        s
    }

    fn without_computer() -> Scrub {
        Scrub::new(
            "/home/erin",
            &["erin".into()],
            &["gemma-4-E2B-it-Q4_K_M.gguf".into(), "erin-diary-tune-Q4.gguf".into()],
        )
    }

    /// Everything that names the person or where they are is gone; what the
    /// report is for (figures, catalog model names, this computer's own
    /// port) stays.
    #[test]
    fn a_report_line_carries_nothing_that_names_the_person() {
        let s = scrub();
        let gone = |line: &str, secret: &str| {
            let out = s.line(line);
            assert!(!out.to_lowercase().contains(&secret.to_lowercase()), "{secret:?} left in: {out}");
            out
        };
        gone("models: /home/erin/Models/big (3 GGUF)", "erin");
        gone("models: /HOME/Erin/Models", "erin");
        gone("models: /media/erin/SSD/models (3 GGUF)", "erin");
        gone("models: /run/media/erin/T7/models", "media");
        gone("could not open D:\\Erin\\Models\\x.gguf", "Erin");
        gone("could not open C:/Users/erin/models/x.gguf", "users");
        gone("could not open C:\\Users\\ERINDO~1\\AppData\\Local\\Temp\\x", "ERINDO");
        gone("Bundled engine missing at D:\\Apps\\Your Own AI\\bin", "Apps");
        let key = "uhCAk7x1Q2w3E4r5T6y7U8i9O0pAsDfGhJkLzXcVbNm1234567890abcd";
        let out = gone(&format!("other devices: not read (vault unreachable: error sending request for url (http://127.0.0.1:27777/backup/list?expected_identity={key}))"), key);
        assert!(out.contains("http://127.0.0.1:27777"), "this computer's own port stays: {out}");
        gone(&format!("Zome call failed: agent {key} not found"), key);
        gone("news.example.org answered 403 at https://news.example.org/a/b?token=abc", "example");
        gone("signed in as erin.d@example.com", "example.com");
        gone("peer 203.0.113.9:4433 did not answer", "203.0.113.9");
        gone("FAIL r1 | auto | open | online | external:/srv/erin/models/tune.gguf | no plan", "srv");
        gone("erin-diary-tune-Q4.gguf: 18/20 points", "diary");
        gone("the host ERIN-PC did not answer", "erin");
        gone("the server on ERINS-DEN did not answer", "den");
        gone("erins-den.local: refused", "den");
        // A folder's name can hold spaces, brackets and marks.
        gone("could not open /srv/My Divorce Papers/letter to Ann.pdf: denied", "Papers");
        gone("could not open /srv/My Divorce Papers/letter to Ann.pdf: denied", "Ann");
        gone("could not open D:\\Work - Acme (old)\\plan one.txt, skipped", "Acme");
        gone("could not open D:\\Work - Acme (old)\\plan one.txt, skipped", "plan");
        gone("read \"/srv/a b/c d.txt\" in 3 ms", "c d");
        assert_eq!(s.line("read /srv/a b/c.bin, 31.2 tok/s, 3/4 done"), "read <path>, 31.2 tok/s, 3/4 done");
        assert_eq!(s.line("moved /srv/a b, /srv/c d: ok"), "moved <path>, <path>: ok");
        gone("peer [fe80::1c2b:3aff:fe4d:5e6f]:4433 did not answer", "fe80");
        gone("card 3c:22:fb:0a:1b:2c", "3c:22");
        gone("agent 84202499a1b2c3d4e5f60718293a4b5c6d7e8f90 gone", "84202499");
        assert_eq!(s.line("OS: Fedora 45"), "OS: Fedora 45");
        assert_eq!(s.line("Faulting module path: C:\\WINDOWS\\System32\\nvoglv64.dll"), "Faulting module path: C:\\WINDOWS\\System32\\nvoglv64.dll");
        assert_eq!(s.line("loaded /srv/erin/gemma-4-E2B-it-Q4_K_M.gguf with 4096 tokens"), "loaded <path>/gemma-4-E2B-it-Q4_K_M.gguf with 4096 tokens");
    }

    /// Support has to see which of the app's own folders a line is about.
    #[test]
    fn the_apps_own_folders_are_named_by_what_they_are() {
        use super::Tail;
        let s = Scrub::new("C:\\Users\\erin", &["erin".into()], &["erin-tune.gguf".into()]).with_folders(vec![
            ("D:\\Programs\\Your Own AI".into(), "install folder", Tail::Whole),
            ("C:\\Users\\erin\\AppData\\Roaming\\com.solar.yourowai".into(), "app data", Tail::First),
            ("C:\\Users\\erin\\AppData\\Roaming\\com.solar.yourowai\\models".into(), "models folder", Tail::First),
        ]);
        assert_eq!(s.line("engine missing at D:\\Programs\\Your Own AI\\bin\\x.exe"), "engine missing at <install folder on D:>/bin/x.exe");
        assert_eq!(s.log_line("[x][INFO] Some(\"D:\\\\Programs\\\\Your Own AI\\\\resources\")"), "[x][INFO] Some(\"<install folder on D:>/resources\")");
        assert_eq!(s.line("opened C:\\Users\\erin\\AppData\\Roaming\\com.solar.yourowai\\documents\\My will.pdf"), "opened <app data>/documents/…");
        assert_eq!(s.line("loading c:/users/erin/appdata/roaming/com.solar.yourowai/models/erin-tune.gguf now"), "loading <models folder>/your-own-model-1.gguf now");
        assert_eq!(s.line("not D:\\Programs\\Your Own AI-old\\x"), "not <path on D:>");
    }

    #[test]
    fn a_log_line_keeps_what_happened_and_none_of_the_persons_words() {
        let s = scrub();
        assert_eq!(s.log_line("[t][app_lib][WARN] bad answer: invalid type: string \"Dear Ann, about the house\", expected u64"), "[t][app_lib][WARN] bad answer: invalid type: string \"…\", expected u64");
        assert_eq!(s.log_line("[t][app_lib][WARN] [agent] permission asked: tool \"run_command\", kind \"execute\""), "[t][app_lib][WARN] [agent] permission asked: tool \"run_command\", kind \"execute\"");
        assert_eq!(s.log_line("[t][app_lib][INFO] [llama-server] llama_model_loader: - kv 2: general.name str = Erin Diary"), "[t][app_lib][INFO] [llama-server] llama_model_loader: - kv 2: general.name (left out)");
        for line in [
            "[2026-12-30][23:51:07][app_lib::llm][INFO] [llama-server] llama_model_loader: - kv 0: general.architecture str = qwen35moe",
            "[2026-12-30][23:51:07][app_lib::llm][INFO] [llama-server] srv log_server_r: done request: POST /v1/chat/completions 127.0.0.1 200",
            "[2026-12-30][23:51:07][app_lib::llm][INFO] [LLM] prompt 812 tok/s, gen 31.2 tok/s, window 16384",
            "[2026-12-30][23:51:07][app_lib::agent_bridge][INFO] [agent] condensing the session: 13926 of 16384 tokens in use (85%)",
        ] {
            assert_eq!(s.log_line(line), line);
        }
        assert_eq!(s.log_line("[t] Error(\"invalid type: string \\\"Dear Ann, hello\\\", expected u64\", line: 1)"), "[t] Error(\"…");
        assert_eq!(s.log_line("[t] InternalError(\"the cell is not running\")"), "[t] InternalError(\"the cell is not running\")");
        assert_eq!(s.log_line("[t] rendezvous https://bootstrap.flowsta.com/x and https://notflowsta.com/x"), "[t] rendezvous https://bootstrap.flowsta.com and <address>");
        let engine = "[t] [embed-server] 7.38.698.663 I slot release: control-looking token '</s>'";
        assert_eq!(s.log_line(engine), engine);
        // A page's error keeps where in our code it was, none of its words.
        let page = s.log_line("[2026-10-21][10:33:34][app_lib::commands_holochain][ERROR] [ui] [page] error: TypeError: Ann is not iterable at q-BC92XIMX.js:2");
        assert!(page.contains("TypeError") && !page.contains("Ann"), "{page}");
    }

    #[test]
    fn what_the_person_named_is_a_number_in_the_log() {
        let first = super::nth("AI", "Granny Weatherwax");
        assert_eq!(super::nth("AI", "Granny Weatherwax"), first);
        assert_ne!(super::nth("AI", "Nanny Ogg"), first);
        assert!(!first.contains("Granny"));
        assert_eq!(super::nth("AI", " "), "one AI");
        assert_eq!(scrub().log_line("[t] the turn for Granny Weatherwax ended"), format!("[t] the turn for {first} ended"));
    }

    #[test]
    fn what_the_report_is_for_stays() {
        let s = scrub();
        for line in [
            "quality: gemma-4-E2B-it-Q4_K_M.gguf: 45/48 points (q1 2, q2 2) | registry overall 7 | 1075 tokens at 30.6 tok/s in 35 s",
            "RAM: 15.0 GB | models: in your home folder (3 GGUF, 0 MLX)",
            "gemma-4-E2B-it-Q4_K_M.gguf                 ok (2 scenarios)",
            "Your Own AI 0.9.1 | linux x86_64 | vulkan | llama-server-x86_64-unknown-linux-gnu",
            "Vault: on port 27777",
            "this device: 3 AI(s) | AIs backed up 4 min ago",
            "agent grade 6; project tasks 7/8 right tool (8/8 called one); required calls 3/3",
            "keeper: bootstrap.flowsta.com | reached 3 of 3",
            "figure: {\"first_reply_s\":2.2,\"kind\":\"first_reply\",\"model\":\"gemma-4-E2B-it-Q4_K_M.gguf\",\"place\":\"card\",\"read_tps\":349.0,\"write_tps\":47.8}",
            "figure: {\"app\":\"0.9.1\",\"cpu\":\"Intel(R) Core(TM) i7-8750H CPU @ 2.20GHz\",\"gpus\":\"NVIDIA GeForce GTX 1050 Ti (4096 MiB free)\",\"kind\":\"machine\",\"os_version\":\"Linux (Ubuntu 26.04)\"}",
            "CPU: Intel(R) Core(TM) i7-8750H CPU @ 2.20GHz | 6 cores, 12 threads | OS: Linux (Ubuntu 26.04)",
            "first reply: gemma-4-E2B-it-Q4_K_M.gguf | card | 2.7 s | writes 38.9 tok/s | reads 260 tok/s (498 tokens of instructions) | loaded in 2 s",
            "\"Show me what is in README.md.\" -> read_file",
            "2026-10-21 10:33:34  unhandled ReferenceError @ q-BC92XIMX.js:2:28375",
            "Hi Sam, I'm sorry you're feeling this way. e.g. try a walk at 7.30 a.m.",
        ] {
            assert_eq!(s.line(line), line);
        }
        assert_eq!(s.line("erin-diary-tune-Q4.gguf: ok"), "your-own-model-1.gguf: ok");
    }

    #[test]
    fn a_name_cut_short_by_the_engine_is_still_the_persons_own() {
        let s = Scrub::new("/home/erin", &["erin".into()], &["nightowl-diary-tune-Q4-00003-of-00003.gguf".into(), "gemma-4-E2B-it-Q4_K_M.gguf".into()]);
        assert_eq!(s.line("failed to load model 'nightowl-diary-tune-Q4-00003-of-0000]"), "failed to load model 'your-own-model-1]");
        assert_eq!(s.line("cut at the end: nightowl-diary-tune"), "cut at the end: your-own-model-1");
        // Too short a beginning says nothing, and a longer file name that
        // merely starts alike is another file.
        assert_eq!(s.line("nightowl-d is a folder"), "nightowl-d is a folder");
        assert_eq!(s.line("nightowl-diary-tune-Q4-other.bin: ok"), "nightowl-diary-tune-Q4-other.bin: ok");
        // A catalog file is never renamed by a neighbor that starts like it.
        let t = Scrub::new("/home/erin", &[], &["gemma-4-E2B-it-Q4_K_M-mine.gguf".into()]);
        assert_eq!(t.line("first reply: gemma-4-E2B-it-Q4_K_M.gguf | card"), "first reply: gemma-4-E2B-it-Q4_K_M.gguf | card");
    }
}
