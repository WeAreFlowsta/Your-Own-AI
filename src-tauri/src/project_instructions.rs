//! Project instructions: the files that tell an AI how to work in a folder
//! (`AGENTS.md`, and the names other tools use), read as single
//! instructions a person can change one at a time.
//!
//! The file is the person's. Only the lines of the instruction that was
//! changed are written again; every other byte stays as it was, and a save
//! made against an older copy of the file writes nothing.

use serde::{Deserialize, Serialize};
use sha2::Digest;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// The names the projects helper reads in each folder, the app's own first.
const NAMES: &[&str] = &["AGENTS.md", "Agents.md", "AGENT.md", "CLAUDE.md", "Claude.md", "CLAUDE.local.md", ".claude/CLAUDE.md", ".claude/CLAUDE.local.md"];
/// Folders whose `*.md` files it reads as rules, in each project folder.
const RULES_DIRS: &[&str] = &[".your-own-ai-build/rules", ".grok/rules", ".claude/rules", ".cursor/rules"];
/// Folders in the person's home it reads for every project.
const HOME_DIRS: &[&str] = &[".your-own-ai-build", ".claude", ".cursor"];
pub(crate) const NEW_FILE: &str = "AGENTS.md";
/// A file above this is not an instructions file; it is not opened here.
const TOO_LARGE: u64 = 1024 * 1024;

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// One point of a list.
    Item,
    /// A paragraph.
    Text,
    /// A block shown as it is: commands, code, a table.
    Code,
}

/// One instruction, and where it stands in the file (bytes).
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Piece {
    pub kind: Kind,
    /// As a person reads and edits it: no list mark, no code fence.
    pub text: String,
    pub start: usize,
    pub end: usize,
}

/// The instructions under one heading. The first may have none.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub heading: String,
    /// Where a new instruction at the end of this group goes (bytes).
    pub at: usize,
    pub pieces: Vec<Piece>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    /// In the opened folder, or above it in the same git project.
    Project,
    /// The person's own, given in every project on this computer.
    Computer,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InstructionFile {
    pub path: String,
    /// Its name as the person sees it: from the project's top folder, or from home.
    pub name: String,
    pub scope: Scope,
    /// The one the page opens and new instructions go to.
    pub main: bool,
    pub editable: bool,
    /// Git ignores it, so the helper does not give it to the AI.
    pub ignored: bool,
    pub count: usize,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OpenedFile {
    pub path: String,
    pub name: String,
    pub editable: bool,
    pub ignored: bool,
    /// Of the file's bytes; empty when there is no file yet.
    pub fingerprint: String,
    pub text: String,
    pub groups: Vec<Group>,
    pub count: usize,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Instructions {
    /// Every file the AI is given here, the main one first.
    pub files: Vec<InstructionFile>,
    /// The file asked for, else the main one, else an empty new one.
    pub open: OpenedFile,
    /// What changed in the opened one since the person last saw it here.
    pub news: Option<crate::project_seen::News>,
}

/// What the person did. Places are those of the text with `fingerprint`.
#[derive(Deserialize, Clone, Debug)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Change {
    Edit { start: usize, end: usize, text: String },
    Delete { start: usize, end: usize },
    Add { at: usize, text: String },
    Whole { text: String },
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    /// False when the file had changed since it was read: nothing was written.
    pub saved: bool,
    /// The file before this save, for Undo.
    pub before: String,
    pub now: Instructions,
}

// ── reading the text ───────────────────────────────────────────────────────

struct Line<'a> {
    start: usize,
    /// Without its line ending.
    text: &'a str,
    /// After its line ending.
    next: usize,
}

fn lines_of(text: &str) -> Vec<Line<'_>> {
    let mut out = Vec::new();
    let mut at = 0;
    for raw in text.split_inclusive('\n') {
        let bare = raw.strip_suffix('\n').unwrap_or(raw);
        let bare = bare.strip_suffix('\r').unwrap_or(bare);
        out.push(Line { start: at, text: bare, next: at + raw.len() });
        at += raw.len();
    }
    out
}

fn indent_of(line: &str) -> usize {
    line.chars().take_while(|c| *c == ' ' || *c == '\t').map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

fn blank(line: &str) -> bool {
    line.trim().is_empty()
}

/// The fence a line opens: its character and length.
fn fence_of(line: &str) -> Option<(char, usize)> {
    let t = line.trim_start();
    let c = t.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let n = t.chars().take_while(|x| *x == c).count();
    (n >= 3 && !(c == '`' && t[n..].contains('`'))).then_some((c, n))
}

fn closes(line: &str, (c, n): (char, usize)) -> bool {
    let t = line.trim();
    t.chars().count() >= n && t.chars().all(|x| x == c)
}

fn heading_of(line: &str) -> Option<String> {
    if indent_of(line) > 3 {
        return None;
    }
    let t = line.trim();
    let n = t.chars().take_while(|c| *c == '#').count();
    if n == 0 || n > 6 || !(t.len() == n || t[n..].starts_with([' ', '\t'])) {
        return None;
    }
    Some(t[n..].trim().trim_end_matches('#').trim().to_string())
}

/// The list mark a line opens with: bytes up to the words, and the mark.
fn mark_of(line: &str) -> Option<(usize, &str)> {
    let lead = line.len() - line.trim_start().len();
    let t = &line[lead..];
    let mark = if t.starts_with(['-', '*', '+']) {
        1
    } else {
        let digits = t.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 || digits > 9 || !t[digits..].starts_with(['.', ')']) {
            return None;
        }
        digits + 1
    };
    let rest = &t[mark..];
    if rest.is_empty() {
        return Some((line.len(), &t[..mark]));
    }
    if !rest.starts_with([' ', '\t']) {
        return None;
    }
    let gap = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    Some((lead + mark + gap.min(4), &t[..mark]))
}

fn break_line(line: &str) -> bool {
    let t: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3 && ['-', '*', '_'].iter().any(|m| t.chars().all(|c| c == *m))
}

/// How many instructions there are. A block of commands belongs to what is
/// written around it; only where there is nothing else does it count.
fn how_many(groups: &[Group]) -> usize {
    let of = |code: bool| groups.iter().flat_map(|g| &g.pieces).filter(|p| (p.kind == Kind::Code) == code).count();
    match of(false) {
        0 => of(true),
        n => n,
    }
}

/// The file as groups of single instructions. What is no instruction (the
/// settings block some tools put on top, a line across the page) is in no
/// group, and stays where it is.
pub fn read_groups(text: &str) -> Vec<Group> {
    let lines = lines_of(text);
    let mut groups = vec![Group { heading: String::new(), at: 0, pieces: Vec::new() }];
    let mut i = 0;
    if lines.first().is_some_and(|l| l.text.trim_start_matches('\u{feff}').trim_end() == "---") {
        if let Some(close) = lines.iter().skip(1).position(|l| l.text.trim_end() == "---") {
            i = close + 2;
            groups[0].at = lines[close + 1].next;
        }
    }
    while i < lines.len() {
        let line = lines[i].text;
        if blank(line.trim_start_matches('\u{feff}')) {
            i += 1;
            continue;
        }
        if let Some(h) = heading_of(line.trim_start_matches('\u{feff}')) {
            groups.push(Group { heading: h, at: lines[i].next, pieces: Vec::new() });
            i += 1;
            continue;
        }
        if break_line(line) {
            i += 1;
            continue;
        }
        let from = i;
        let kind = if let Some(f) = fence_of(line) {
            i += 1;
            while i < lines.len() && !closes(lines[i].text, f) {
                i += 1;
            }
            i = (i + 1).min(lines.len());
            Kind::Code
        } else if mark_of(line).is_some() && indent_of(line) < 4 {
            i = end_of_item(&lines, i);
            Kind::Item
        } else if line.trim_start().starts_with("<!--") {
            // A note in the file, one piece however many gaps it has.
            while i < lines.len() && !lines[i].text.contains("-->") {
                i += 1;
            }
            i = (i + 1).min(lines.len());
            Kind::Text
        } else if indent_of(line) >= 4 {
            while i < lines.len() && !blank(lines[i].text) {
                i += 1;
            }
            Kind::Code
        } else {
            i += 1;
            let mut heading = false;
            while i < lines.len() {
                let l = lines[i].text;
                // A line of = or - under words makes them a heading.
                if i == from + 1 && !l.trim().is_empty() && (l.trim().bytes().all(|b| b == b'=') || (l.trim().len() > 1 && l.trim().bytes().all(|b| b == b'-'))) {
                    heading = true;
                    break;
                }
                if blank(l) || heading_of(l).is_some() || fence_of(l).is_some() || mark_of(l).is_some() {
                    break;
                }
                i += 1;
            }
            if heading {
                groups.push(Group { heading: line.trim().to_string(), at: lines[i].next, pieces: Vec::new() });
                i += 1;
                continue;
            }
            if line.trim_start().starts_with('|') { Kind::Code } else { Kind::Text }
        };
        let (start, last) = (lines[from].start, &lines[i - 1]);
        let end = last.start + last.text.len();
        let g = groups.last_mut().expect("there is always a group");
        g.at = last.next;
        // A mark with no words after it is not an instruction.
        let words = shown(kind, &text[start..end]);
        if !words.trim().is_empty() {
            g.pieces.push(Piece { kind, text: words, start, end });
        }
    }
    if groups[0].pieces.is_empty() && groups.len() > 1 {
        groups.remove(0);
    }
    groups
}

/// The line after the item that starts at `from`: its own further lines,
/// and everything set under it.
fn end_of_item(lines: &[Line<'_>], from: usize) -> usize {
    let under = indent_of(lines[from].text) + 2;
    let mut i = from + 1;
    let mut fence = None;
    while i < lines.len() {
        let l = lines[i].text;
        if let Some(f) = fence {
            if closes(l, f) {
                fence = None;
            }
            i += 1;
            continue;
        }
        if blank(l) {
            // A gap belongs to the item only when more of it follows.
            let next = (i..lines.len()).find(|n| !blank(lines[*n].text));
            match next {
                Some(n) if indent_of(lines[n].text) >= under => i = n,
                _ => break,
            }
            continue;
        }
        if indent_of(l) >= under {
            fence = fence_of(l);
            i += 1;
            continue;
        }
        let after_gap = blank(lines[i - 1].text);
        if after_gap || heading_of(l).is_some() || fence_of(l).is_some() || mark_of(l).is_some() || break_line(l) {
            break;
        }
        i += 1;
    }
    i
}

fn unindent(line: &str, by: usize) -> &str {
    let mut left = by;
    let mut at = 0;
    for c in line.chars() {
        let w = match c {
            ' ' => 1,
            '\t' => 4,
            _ => break,
        };
        if w > left {
            break;
        }
        left -= w;
        at += 1;
    }
    &line[at..]
}

fn plain_lines(raw: &str) -> Vec<&str> {
    lines_of(raw).into_iter().map(|l| l.text).collect()
}

/// A piece as the person reads it.
fn shown(kind: Kind, raw: &str) -> String {
    let lines = plain_lines(raw);
    let first = lines.first().copied().unwrap_or("");
    match kind {
        Kind::Text => lines.join("\n"),
        Kind::Item => {
            let (width, _) = mark_of(first).unwrap_or((0, ""));
            let mut out = vec![&first[width..]];
            out.extend(lines[1..].iter().map(|l| unindent(l, width)));
            out.join("\n")
        }
        Kind::Code => match fence_of(first) {
            Some(f) => {
                let inner = &lines[1..];
                let inner = if inner.last().is_some_and(|l| closes(l, f)) { &inner[..inner.len() - 1] } else { inner };
                inner.join("\n")
            }
            None => lines.iter().map(|l| unindent(l, 4)).collect::<Vec<_>>().join("\n"),
        },
    }
}

// ── changing the text ──────────────────────────────────────────────────────

/// The file's own line ending: what new lines are written with.
fn ending_of(text: &str) -> &'static str {
    match text.find('\n') {
        Some(at) if at > 0 && text.as_bytes()[at - 1] == b'\r' => "\r\n",
        _ => "\n",
    }
}

fn tidy(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").trim_matches('\n').trim_end().to_string()
}

fn as_item(mark: &str, words: &str) -> String {
    let pad = " ".repeat(mark.chars().count() + 1);
    let mut lines = words.split('\n');
    let mut out = format!("{mark} {}", lines.next().unwrap_or("").trim_start());
    for l in lines {
        out.push('\n');
        if !l.trim().is_empty() {
            out.push_str(&pad);
            out.push_str(l);
        }
    }
    out
}

/// The new wording in the shape the old piece had.
fn reshaped(kind: Kind, raw: &str, words: &str) -> String {
    let first = plain_lines(raw).first().copied().unwrap_or("").to_string();
    match kind {
        Kind::Text => words.to_string(),
        Kind::Item => {
            let (_, mark) = mark_of(&first).unwrap_or((0, "-"));
            let lead = &first[..first.len() - first.trim_start().len()];
            as_item(mark, words).split('\n').map(|l| if l.is_empty() { String::new() } else { format!("{lead}{l}") }).collect::<Vec<_>>().join("\n")
        }
        Kind::Code => match fence_of(&first) {
            Some((c, n)) => {
                // A fence longer than any in the new text, so it cannot end early.
                let need = words.lines().filter_map(fence_of).filter(|(x, _)| *x == c).map(|(_, n)| n + 1).max().unwrap_or(n).max(n);
                let lead = &first[..first.len() - first.trim_start().len()];
                let info = &first.trim_start()[n..];
                let fence = c.to_string().repeat(need);
                format!("{lead}{fence}{info}\n{words}\n{lead}{fence}")
            }
            None if first.trim_start().starts_with('|') => words.to_string(),
            None => words.split('\n').map(|l| if l.is_empty() { String::new() } else { format!("    {l}") }).collect::<Vec<_>>().join("\n"),
        },
    }
}

fn piece_at(groups: &[Group], r: &Range<usize>) -> Option<Piece> {
    groups.iter().flat_map(|g| &g.pieces).find(|p| p.start == r.start && p.end == r.end).cloned()
}

/// An instruction's words for telling whether two are the same one.
pub(crate) fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches('.').to_lowercase()
}

/// The headings a rule kept from elsewhere goes under, when the file has one.
const RULE_HEADINGS: &[&str] = &["rules", "how to work here", "how we work here", "how we work", "instructions", "project instructions"];

/// The file with one more instruction, kept from outside the page: under
/// its own heading for rules, or under a new one at the end, never under a
/// heading about something else. None: it is there already.
pub fn with_rule(text: &str, words: &str) -> Result<Option<String>, String> {
    let groups = read_groups(text);
    let same = plain(words);
    if groups.iter().flat_map(|g| &g.pieces).any(|p| plain(&p.text) == same) {
        return Ok(None);
    }
    let home = groups.iter().rev().find(|g| RULE_HEADINGS.contains(&plain(&g.heading).as_str()));
    let next = match home {
        Some(g) => changed(text, &Change::Add { at: g.at, text: words.into() })?,
        None if text.trim().is_empty() => changed(text, &Change::Add { at: 0, text: words.into() })?,
        None => {
            let eol = ending_of(text);
            let gap = if text.ends_with('\n') { "" } else { eol };
            let with_heading = format!("{text}{gap}{eol}## Rules{eol}");
            let at = with_heading.len();
            changed(&with_heading, &Change::Add { at, text: words.into() })?
        }
    };
    // A file that ends inside an open code block would swallow it.
    let there = read_groups(&next).iter().flat_map(|g| &g.pieces).any(|p| p.kind != Kind::Code && plain(&p.text) == same);
    if there { Ok(Some(next)) } else { Err("The instruction could not be added to this file.".into()) }
}

/// The text after the change, or why it cannot be made.
pub fn changed(text: &str, change: &Change) -> Result<String, String> {
    let gone = || "That instruction is not where it was. Open the page again.".to_string();
    let eol = ending_of(text);
    let own = |s: &str| if eol == "\n" { s.to_string() } else { s.replace('\n', eol) };
    let groups = read_groups(text);
    match change {
        Change::Edit { start, end, text: words } => {
            let p = piece_at(&groups, &(*start..*end)).ok_or_else(gone)?;
            let words = tidy(words);
            if words.trim().is_empty() {
                return Err("An instruction needs words. Delete it instead.".into());
            }
            if words == tidy(&p.text) {
                return Ok(text.to_string());
            }
            Ok(format!("{}{}{}", &text[..p.start], own(&reshaped(p.kind, &text[p.start..p.end], &words)), &text[p.end..]))
        }
        Change::Delete { start, end } => {
            let p = piece_at(&groups, &(*start..*end)).ok_or_else(gone)?;
            let lines = lines_of(text);
            let mut until = lines.iter().find(|l| l.next > p.end || l.start + l.text.len() == p.end).map(|l| l.next).unwrap_or(text.len());
            let gap_before = lines.iter().rev().find(|l| l.next <= p.start).is_none_or(|l| blank(l.text));
            if gap_before {
                // One gap is left where two would meet.
                while let Some(l) = lines.iter().find(|l| l.start == until && l.next > l.start && blank(l.text)) {
                    until = l.next;
                }
            }
            // Two paragraphs a block stood between stay two.
            let joins = p.kind != Kind::Item && !gap_before && lines.iter().find(|l| l.start == until).is_some_and(|l| !blank(l.text));
            Ok(format!("{}{}{}", &text[..p.start], if joins { eol } else { "" }, &text[until..]))
        }
        Change::Add { at, text: words } => {
            let words = tidy(words);
            if words.trim().is_empty() {
                return Err("An instruction needs words.".into());
            }
            if text.trim().is_empty() {
                return Ok(format!("# Project instructions\n\n{}\n", as_item("-", &words)));
            }
            let g = groups.iter().find(|g| g.at == *at).ok_or_else(gone)?;
            let last = g.pieces.last();
            let item = match last.filter(|p| p.kind == Kind::Item) {
                Some(p) => {
                    let first = plain_lines(&text[p.start..p.end]).first().copied().unwrap_or("").to_string();
                    let (_, mark) = mark_of(&first).unwrap_or((0, "-"));
                    let next = mark.trim_end_matches(['.', ')']).parse::<u32>().ok().map(|n| format!("{}{}", n + 1, &mark[mark.len() - 1..]));
                    as_item(next.as_deref().unwrap_or(mark), &words)
                }
                None => format!("\n{}", as_item("-", &words)),
            };
            let (head, tail) = text.split_at(*at);
            let mut out = head.to_string();
            if !out.is_empty() && !out.ends_with('\n') {
                out.push_str(eol);
            }
            out.push_str(&own(&item));
            out.push_str(eol);
            // What follows keeps its distance.
            if !tail.is_empty() && !blank(tail.lines().next().unwrap_or("")) {
                out.push_str(eol);
            }
            out.push_str(tail);
            Ok(out)
        }
        Change::Whole { text: whole } => Ok(whole_kept(text, whole)),
    }
}

/// The person's whole text, where every line they left alone keeps the
/// bytes it had (a text field gives back one kind of line ending).
fn whole_kept(before: &str, whole: &str) -> String {
    let eol = ending_of(before);
    let old = lines_of(before);
    let whole = whole.replace("\r\n", "\n");
    let new = lines_of(&whole);
    let top = old.iter().zip(&new).take_while(|(a, b)| a.text == b.text && (a.next - a.start > a.text.len()) == (b.next - b.start > b.text.len())).count();
    let most = old.len().min(new.len()) - top;
    let foot = old.iter().rev().zip(new.iter().rev()).take(most).take_while(|(a, b)| a.text == b.text && (a.next - a.start > a.text.len()) == (b.next - b.start > b.text.len())).count();
    let mut out = String::with_capacity(whole.len());
    out.push_str(&before[..old.get(top).map_or(before.len(), |l| l.start)]);
    for l in &new[top..new.len() - foot] {
        out.push_str(l.text);
        if l.next - l.start > l.text.len() {
            out.push_str(eol);
        }
    }
    if foot > 0 {
        out.push_str(&before[old[old.len() - foot].start..]);
    }
    out
}

// ── finding and writing the files ──────────────────────────────────────────

pub(crate) fn fingerprint(bytes: &[u8]) -> String {
    hex::encode(sha2::Sha256::digest(bytes))
}

/// The opened folder and those above it, up to the git project's top.
fn folders_of(folder: &Path) -> (PathBuf, Vec<PathBuf>) {
    let up: Vec<PathBuf> = folder.ancestors().map(Path::to_path_buf).collect();
    match up.iter().position(|d| d.join(".git").exists()) {
        Some(n) => (up[n].clone(), up[..=n].to_vec()),
        None => (folder.to_path_buf(), vec![folder.to_path_buf()]),
    }
}

/// Is the folder in a git project, which brings its files along itself?
pub(crate) fn in_git(folder: &Path) -> bool {
    folder.ancestors().any(|d| d.join(".git").exists())
}

fn rules_in(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("md"))).collect())
        .unwrap_or_default();
    out.sort();
    out
}

fn git_ignores(top: &Path, file: &Path) -> bool {
    if !top.join(".git").exists() {
        return false;
    }
    let Some(git) = crate::mcp::which_sync("git") else { return false };
    crate::mcp::quiet(std::process::Command::new(git).arg("-C").arg(top).args(["check-ignore", "-q", "--"]).arg(file))
        .status()
        .is_ok_and(|s| s.success())
}

struct Found {
    path: PathBuf,
    file: InstructionFile,
}

fn slashes(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// Every instructions file the helper reads for this folder, the main one
/// first. `home`: the person's home folder.
fn find_files(folder: &Path, home: Option<&Path>) -> Vec<Found> {
    let (top, dirs) = folders_of(folder);
    let real_top = top.canonicalize().unwrap_or_else(|_| top.clone());
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<Found> = Vec::new();
    let mut take = |path: PathBuf, scope: Scope, base: &Path, shown_from: &str| {
        let Ok(real) = path.canonicalize() else { return };
        if !real.is_file() || !seen.insert(real.clone()) {
            return;
        }
        // A disk that ignores case answers to other spellings: show the file's own.
        let linked = path.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink());
        let path = match (linked, real.file_name()) {
            (false, Some(own)) => path.with_file_name(own),
            _ => path,
        };
        let name = path.strip_prefix(base).map(slashes).unwrap_or_else(|_| slashes(&path));
        let count = read_text(&path).map(|t| how_many(&read_groups(&t))).unwrap_or(0);
        let inside = real.starts_with(&real_top);
        out.push(Found {
            file: InstructionFile {
                path: path.to_string_lossy().into_owned(),
                name: format!("{shown_from}{name}"),
                scope,
                main: false,
                editable: scope == Scope::Project && inside,
                ignored: scope == Scope::Project && git_ignores(&top, &path),
                count,
            },
            path,
        });
    };
    for name in NAMES {
        for dir in &dirs {
            take(dir.join(name), Scope::Project, &top, "");
        }
    }
    for dir in &dirs {
        for rules in RULES_DIRS {
            for p in rules_in(&dir.join(rules)) {
                take(p, Scope::Project, &top, "");
            }
        }
    }
    for dir in home.into_iter().flat_map(|h| HOME_DIRS.iter().map(move |d| h.join(d))) {
        for name in NAMES {
            take(dir.join(name), Scope::Computer, home.unwrap_or(&dir), "~/");
        }
        for p in rules_in(&dir.join("rules")) {
            take(p, Scope::Computer, home.unwrap_or(&dir), "~/");
        }
    }
    // The main one: an AGENTS.md before a CLAUDE.md, the nearest first
    // (the order they were taken in). A rules file or a local one never is.
    let main = out.iter().position(|f| f.file.scope == Scope::Project && is_main_name(&f.path));
    if let Some(at) = main {
        out[at].file.main = true;
        out[..=at].rotate_right(1);
    }
    out
}

fn is_main_name(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let in_rules = path.parent().and_then(Path::file_name).is_some_and(|d| d == "rules");
    !in_rules && matches!(name.as_str(), "agents.md" | "agent.md" | "claude.md")
}

fn read_text(path: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|_| "The file could not be read.".to_string())?;
    if meta.len() > TOO_LARGE {
        return Err("This file is too large to open here.".into());
    }
    let bytes = std::fs::read(path).map_err(|_| "The file could not be read.".to_string())?;
    String::from_utf8(bytes).map_err(|_| "This file is not plain text.".to_string())
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
}

fn open_file(found: &[Found], folder: &Path, asked: Option<&str>) -> Result<OpenedFile, String> {
    let pick = match asked {
        Some(p) => found.iter().find(|f| f.file.path == p),
        None => found.iter().find(|f| f.file.main),
    };
    let Some(f) = pick else {
        let path = folder.join(NEW_FILE);
        // Only the new file itself may be asked for when it is not there.
        if asked.is_some_and(|p| Path::new(p) != path) {
            return Err("That file is not one your AIs are given in this project.".into());
        }
        return Ok(OpenedFile { path: path.to_string_lossy().into_owned(), name: NEW_FILE.into(), editable: true, ignored: false, fingerprint: String::new(), text: String::new(), groups: Vec::new(), count: 0 });
    };
    let text = read_text(&f.path)?;
    let groups = read_groups(&text);
    Ok(OpenedFile {
        path: f.file.path.clone(),
        name: f.file.name.clone(),
        editable: f.file.editable,
        ignored: f.file.ignored,
        fingerprint: fingerprint(text.as_bytes()),
        count: how_many(&groups),
        groups,
        text,
    })
}

/// One file as the helper gives it to the AI.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GivenFile {
    pub path: String,
    pub name: String,
    pub text: String,
}

/// Every instructions file an AI working in this folder is given, with
/// what it says now.
pub(crate) fn given_files(folder: &Path) -> Vec<GivenFile> {
    find_files(folder, home_dir().as_deref())
        .into_iter()
        .filter(|f| !f.file.ignored)
        .filter_map(|f| Some(GivenFile { text: read_text(&f.path).ok()?, path: f.file.path, name: f.file.name }))
        .collect()
}

fn load(folder: &Path, home: Option<&Path>, asked: Option<&str>) -> Result<Instructions, String> {
    if !folder.is_dir() {
        return Err("This project's folder is not on this computer.".into());
    }
    let found = find_files(folder, home);
    let open = open_file(&found, folder, asked)?;
    Ok(Instructions { files: found.into_iter().map(|f| f.file).collect(), open, news: None })
}

/// The instructions of a folder as they are now.
pub(crate) fn read_now(folder: &str, path: Option<&str>) -> Result<Instructions, String> {
    load(Path::new(folder), home_dir().as_deref(), path)
}

/// How many single instructions a text holds.
pub(crate) fn count_in(text: &str) -> usize {
    read_groups(text).iter().map(|g| g.pieces.len()).sum()
}

/// Put a whole text into the file that is open.
pub(crate) fn write_whole(open: &OpenedFile, text: &str) -> Result<(), String> {
    if !open.editable {
        return Err("This file is outside the project, so it can be read here but not changed.".into());
    }
    write_over(Path::new(&open.path), text)
}

/// Written beside the file and moved over it, so a stop midway leaves the
/// old one whole. A link is followed: the file it leads to is written.
fn write_over(path: &Path, text: &str) -> Result<(), String> {
    use std::io::Write;
    let say = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => "This folder cannot be written to, so nothing was saved.".to_string(),
        std::io::ErrorKind::StorageFull => "The disk is full, so nothing was saved.".to_string(),
        _ => format!("The file could not be saved: {e}"),
    };
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let keep = std::fs::metadata(&real).ok().map(|m| m.permissions());
    if keep.as_ref().is_some_and(std::fs::Permissions::readonly) {
        return Err("This file is set to read only, so nothing was saved.".into());
    }
    let beside = real.with_file_name(format!(".{}.{:08x}.tmp", real.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(), rand::random::<u32>()));
    let written = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&beside)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        if let Some(p) = keep {
            std::fs::set_permissions(&beside, p)?;
        }
        std::fs::rename(&beside, &real)
    })();
    written.map_err(|e| {
        let _ = std::fs::remove_file(&beside);
        say(e)
    })
}

fn save(folder: &Path, home: Option<&Path>, path: &str, seen: &str, change: &Change) -> Result<Saved, String> {
    let found = find_files(folder, home);
    let open = open_file(&found, folder, Some(path))?;
    if !open.editable {
        return Err("This file is outside the project, so it can be read here but not changed.".into());
    }
    if open.fingerprint != seen {
        return Ok(Saved { saved: false, before: String::new(), now: load(folder, home, Some(path))? });
    }
    let next = changed(&open.text, change)?;
    if next != open.text || open.fingerprint.is_empty() {
        write_over(Path::new(path), &next)?;
    }
    Ok(Saved { saved: true, before: open.text, now: load(folder, home, Some(path))? })
}

/// The project's instructions: every file its AIs are given, and one opened.
#[tauri::command]
pub async fn project_instructions(app: tauri::AppHandle, folder: String, path: Option<String>) -> Result<Instructions, String> {
    tauri::async_runtime::spawn_blocking(move || Ok(crate::project_seen::with_news(&app, &folder, read_now(&folder, path.as_deref())?))).await.map_err(|e| e.to_string())?
}

/// One change by the person. `seen` is the fingerprint of the text they
/// were looking at; a file that changed since is not written.
#[tauri::command]
pub async fn change_project_instructions(app: tauri::AppHandle, folder: String, path: String, seen: String, change: Change) -> Result<Saved, String> {
    let (to, at) = (app.clone(), folder.clone());
    let out = tauri::async_runtime::spawn_blocking(move || {
        let mut out = save(Path::new(&folder), home_dir().as_deref(), &path, &seen, &change)?;
        log::info!(
            "[instructions] {}: {}, {} instruction(s)",
            crate::report_scrub::nth("project", &folder),
            if out.saved { "saved" } else { "not saved, the file had changed" },
            out.now.open.count
        );
        if out.saved {
            crate::project_seen::mark_seen(&app, &folder, &out.now.open.name, &out.now.open.text);
        }
        out.now = crate::project_seen::with_news(&app, &folder, out.now);
        Ok::<_, String>(out)
    })
    .await
    .map_err(|e| e.to_string())??;
    if out.saved {
        tauri::async_runtime::spawn(crate::project_seen::share(to, at));
    }
    Ok(out)
}

#[cfg(test)]
#[path = "project_instructions_tests.rs"]
mod tests;

/// A rule kept for a project from outside its page.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RuleAdded {
    pub path: String,
    pub name: String,
    /// False: the file had it already.
    pub added: bool,
    /// For Undo: the file before, whether there was one, and its
    /// fingerprint with the rule in it.
    pub before: String,
    pub made: bool,
    pub fingerprint: String,
}

/// None: this project's file is not one a rule can go into here (git keeps
/// it from the AI, or it is outside the project), so the rule stays in memory.
fn add_rule(folder: &Path, home: Option<&Path>, words: &str) -> Result<Option<RuleAdded>, String> {
    if !folder.is_dir() {
        return Ok(None);
    }
    let open = open_file(&find_files(folder, home), folder, None)?;
    let path = Path::new(&open.path);
    let made = open.fingerprint.is_empty();
    if !open.editable || open.ignored || (made && git_ignores(&folders_of(folder).0, path)) {
        return Ok(None);
    }
    let next = with_rule(&open.text, words)?;
    if let Some(next) = &next {
        write_over(path, next)?;
    }
    let fingerprint = fingerprint(next.as_ref().unwrap_or(&open.text).as_bytes());
    Ok(Some(RuleAdded { added: next.is_some(), path: open.path, name: open.name, before: open.text, made, fingerprint }))
}

/// Take a rule just added out again: the file is exactly as it was, and
/// gone when the rule made it. False: the file has changed since.
fn take_rule_back(folder: &Path, home: Option<&Path>, was: &RuleBack) -> Result<bool, String> {
    let open = open_file(&find_files(folder, home), folder, Some(&was.path))?;
    if !open.editable || open.fingerprint != was.fingerprint {
        return Ok(false);
    }
    if was.made {
        std::fs::remove_file(&was.path).map_err(|e| format!("The file could not be removed: {e}"))?;
    } else {
        write_over(Path::new(&was.path), &was.before)?;
    }
    Ok(true)
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RuleBack {
    path: String,
    before: String,
    made: bool,
    fingerprint: String,
}

/// Keep a rule in the project's instructions: in `folder`, or in the
/// folder this computer has for `project`.
#[tauri::command]
pub async fn add_project_rule(app: tauri::AppHandle, folder: Option<String>, project: Option<String>, text: String) -> Result<Option<(String, RuleAdded)>, String> {
    let to = app.clone();
    let out = tauri::async_runtime::spawn_blocking(move || {
        let Some(folder) = folder.or_else(|| project.and_then(|p| crate::memory_subjects::project_folder(&app, &p))) else { return Ok(None) };
        let out = add_rule(Path::new(&folder), home_dir().as_deref(), &text)?;
        log::info!("[instructions] {}: a rule {}", crate::report_scrub::nth("project", &folder), match &out { Some(r) if r.added => "added to the file", Some(_) => "was in the file already", None => "has no file it can go into here" });
        if let Some(r) = out.as_ref().filter(|r| r.added) {
            let after = with_rule(&r.before, &text)?.unwrap_or_else(|| r.before.clone());
            crate::project_seen::saw_rule(&app, &folder, &r.name, &r.before, &after, Some(&text));
        }
        Ok::<_, String>(out.map(|r| (folder, r)))
    })
    .await
    .map_err(|e| e.to_string())??;
    if let Some((folder, _)) = out.as_ref().filter(|(_, r)| r.added) {
        tauri::async_runtime::spawn(crate::project_seen::share(to, folder.clone()));
    }
    Ok(out)
}

#[tauri::command]
pub async fn undo_project_rule(app: tauri::AppHandle, folder: String, rule: RuleBack) -> Result<bool, String> {
    let (to, at) = (app.clone(), folder.clone());
    let back = tauri::async_runtime::spawn_blocking(move || {
        let was = read_now(&folder, Some(&rule.path))?.open;
        let back = take_rule_back(Path::new(&folder), home_dir().as_deref(), &rule)?;
        if back {
            crate::project_seen::saw_rule_undone(&app, &folder, &was.name, &was.text, (!rule.made).then_some(rule.before));
        }
        Ok::<_, String>(back)
    })
    .await
    .map_err(|e| e.to_string())??;
    if back {
        tauri::async_runtime::spawn(crate::project_seen::share(to, at));
    }
    Ok(back)
}
