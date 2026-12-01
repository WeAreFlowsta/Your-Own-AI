//! How fast each local model reads on this computer, and what that allows
//! memory to put ahead of a question.
//!
//! A model reads everything it is given before it writes its first word.
//! What memory found is the largest part of that, so on a slow computer a
//! full set of results is minutes of silence. The engine reports how fast
//! it read each turn; the latest figure per model file is kept here, and
//! what memory gives a turn is sized so that reading it adds no more than
//! `WAIT_SECS` before the first word. The best result is always given.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use tauri::Manager;

/// The most that reading what memory found may add before the first word.
pub(crate) const WAIT_SECS: f64 = 10.0;
/// About three characters to a token, as the block's own room is counted.
const CHARS_PER_TOKEN: f64 = 3.0;
/// A reading figure from a turn that read less than this is too noisy to
/// keep (a turn whose beginning the engine already held reads a few tokens).
const READ_AT_LEAST: u64 = 200;
/// Results given to a model whose reading speed is not known yet.
pub(crate) const UNKNOWN_SPEED_AT_MOST: usize = 3;

/// A reading figure and the length of the read it came from. A model reads
/// a long text slower than a short one (a Mac's graphics read 488 tokens at
/// 427 a second and 2,300 at 200), and what memory gives is a long text:
/// the figure from a long read is the one to size it by.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub(crate) struct Seen {
    pub tps: f64,
    pub read: u64,
}

impl<'de> serde::Deserialize<'de> for Seen {
    /// The file once held the bare figure: read as a figure from a short read.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum Either {
            Bare(f64),
            Whole { tps: f64, read: u64 },
        }
        Ok(match Either::deserialize(d)? {
            Either::Bare(tps) => Seen { tps, read: 0 },
            Either::Whole { tps, read } => Seen { tps, read },
        })
    }
}

/// Whether a new figure takes the kept one's place (pure). It does when it
/// comes from a read at least half as long, or when it is slower: a figure
/// from a much shorter read that says the model got FASTER is the short
/// read talking, and would have memory hand over more than can be read
/// inside the wait.
pub(crate) fn replaces(kept: Option<Seen>, new: Seen) -> bool {
    match kept {
        None => true,
        Some(k) if k == new => false,
        Some(k) => new.read * 2 >= k.read || new.tps < k.tps,
    }
}

static SPEEDS: OnceLock<Mutex<HashMap<String, Seen>>> = OnceLock::new();

fn file(app: &tauri::AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("read-speeds.json"))
}

fn speeds(app: &tauri::AppHandle) -> &'static Mutex<HashMap<String, Seen>> {
    SPEEDS.get_or_init(|| {
        let kept = file(app).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Mutex::new(kept)
    })
}

/// The engine's figure for a turn: tokens a second over `read` tokens.
pub(crate) fn note(app: &tauri::AppHandle, model: &str, per_second: Option<f64>, read: Option<u64>) {
    let Some(tps) = per_second.filter(|t| t.is_finite() && *t > 0.0) else { return };
    if read.unwrap_or(0) < READ_AT_LEAST || !is_local_file(model) {
        return;
    }
    let Ok(mut all) = speeds(app).lock() else { return };
    let new = Seen { tps: (tps * 10.0).round() / 10.0, read: read.unwrap_or(0) };
    if !replaces(all.get(model).copied(), new) {
        return;
    }
    all.insert(model.to_string(), new);
    if let (Some(p), Ok(s)) = (file(app), serde_json::to_string_pretty(&*all)) {
        let _ = std::fs::write(p, s);
    }
}

/// A model file on this computer, not an online model or a way of choosing one.
pub(crate) fn is_local_file(model: &str) -> bool {
    !model.is_empty() && model != "remote" && model != "auto" && !model.contains(':')
}

/// The reading speed last seen for a model file on this computer.
pub(crate) fn of(app: &tauri::AppHandle, model: &str) -> Option<f64> {
    // The UI harness tests what a slow computer is given on a fast one: a
    // debug build may be told a reading speed. A release build never reads it.
    #[cfg(debug_assertions)]
    if let Some(s) = std::env::var("YOAI_TEST_READ_SPEED").ok().and_then(|v| v.trim().parse::<f64>().ok()) {
        return Some(s);
    }
    speeds(app).lock().ok()?.get(model).map(|s| s.tps)
}

/// The characters memory may put ahead of a question for a model that
/// reads at `per_second`.
pub(crate) fn wait_chars(per_second: f64) -> usize {
    (per_second * WAIT_SECS * CHARS_PER_TOKEN).max(0.0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wait_sets_the_characters() {
        // A processor-only computer reading 22 tokens a second, and a
        // graphics card reading 130.
        assert_eq!(wait_chars(22.0), 660);
        assert_eq!(wait_chars(130.0), 3_900);
        assert_eq!(wait_chars(0.0), 0);
    }

    #[test]
    fn a_figure_from_a_long_read_is_not_replaced_by_a_faster_one_from_a_short_read() {
        let long = Seen { tps: 200.0, read: 2_300 };
        // The next question's short read says 427: the long read's figure stays.
        assert!(!replaces(Some(long), Seen { tps: 427.0, read: 488 }));
        // A read of comparable length is believed, faster or slower.
        assert!(replaces(Some(long), Seen { tps: 260.0, read: 1_800 }));
        assert!(replaces(Some(long), Seen { tps: 150.0, read: 2_500 }));
        // Slower is always believed (the graphics went away; the computer is busy).
        assert!(replaces(Some(long), Seen { tps: 40.0, read: 300 }));
        // The first figure, and a figure kept by an older version (no length), give way.
        assert!(replaces(None, Seen { tps: 427.0, read: 488 }));
        assert!(replaces(Some(Seen { tps: 100.0, read: 0 }), Seen { tps: 427.0, read: 488 }));
        assert!(!replaces(Some(long), long));
    }

    #[test]
    fn the_kept_file_reads_in_both_shapes() {
        let kept: HashMap<String, Seen> = serde_json::from_str(r#"{"old.gguf": 130.5, "new.gguf": {"tps": 200.0, "read": 2300}}"#).unwrap();
        assert_eq!(kept["old.gguf"], Seen { tps: 130.5, read: 0 });
        assert_eq!(kept["new.gguf"], Seen { tps: 200.0, read: 2_300 });
    }

    #[test]
    fn only_a_model_file_has_a_speed() {
        assert!(is_local_file("Qwen3.8-4B-Q4_K_M.gguf"));
        assert!(!is_local_file("remote"));
        assert!(!is_local_file("online:some-model"));
        assert!(!is_local_file("auto"));
        assert!(!is_local_file("auto:offline"));
        assert!(!is_local_file(""));
    }
}
