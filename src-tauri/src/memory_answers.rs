//! How well each model file answers from memory, as measured: the truth
//! matrix asks every model the made-up history's questions and marks the
//! replies (memory_reply_check). The result belongs to a model file and to
//! where it ran (the graphics card or the processor), because how much a
//! model is shown is held to how fast it reads there.
//!
//! Results measured on this computer are kept here; results measured
//! elsewhere ship with the app (local_results). Routing reads the score:
//! a question that memory has something for goes to a clearly better
//! model when the one in hand is measured poor at this.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tauri::Manager;

const FILE: &str = "memory-answers.json";
/// The count of questions the score is stated on.
const ASKED: f32 = 46.0;
/// Under this, a model is poor at answering from memory.
pub(crate) const POOR_UNDER: i32 = 15;
/// A model this much better takes the question from a poor one.
pub(crate) const BETTER_BY: i32 = 10;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct Answers {
    /// The question set's version.
    pub set: u32,
    /// "card" or "processor".
    pub place: String,
    pub asked: u32,
    pub right: u32,
    /// Made up, the older state, or answered when the history had no answer.
    pub bad: u32,
    /// Said it was not there when the answer was shown.
    pub missed: u32,
    /// General questions answered with "found nothing".
    #[serde(default)]
    pub refused: u32,
}

impl Answers {
    /// A right answer earns one; a made-up or outdated one costs twice
    /// what a miss costs (a miss sends the person to look, a wrong answer
    /// misleads them). Stated on 46 questions, whatever the set's size.
    pub(crate) fn score(&self) -> i32 {
        if self.asked == 0 {
            return 0;
        }
        let raw = self.right as f32 - 2.0 * self.bad as f32 - self.missed as f32 - self.refused as f32;
        (raw * ASKED / self.asked as f32).round() as i32
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct Kept {
    /// By model file, then by place.
    #[serde(default)]
    models: HashMap<String, Vec<KeptOne>>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct KeptOne {
    sha256: Option<String>,
    #[serde(flatten)]
    answers: Answers,
}

fn path(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join(FILE))
}

fn load(app: &tauri::AppHandle) -> Kept {
    path(app).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// A result measured on this computer: kept, replacing the earlier one for
/// the same file and place.
pub(crate) fn note(app: &tauri::AppHandle, model: &str, sha256: Option<String>, answers: Answers) {
    let Some(p) = path(app) else { return };
    let mut kept = load(app);
    let of_model = kept.models.entry(model.to_string()).or_default();
    of_model.retain(|k| k.answers.place != answers.place);
    of_model.push(KeptOne { sha256, answers });
    if let Ok(s) = serde_json::to_string_pretty(&kept) {
        let _ = std::fs::write(p, s);
    }
}

/// Where models run on this computer.
pub(crate) async fn place_here(app: &tauri::AppHandle) -> &'static str {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) || crate::llm::available_vram_mib(app).await.is_some() {
        "card"
    } else {
        "processor"
    }
}

/// The score of a model file for a place: what was measured on this
/// computer (for the file as it is now), else what ships with the app.
/// None for a model nobody has measured there.
pub(crate) fn score_of(app: &tauri::AppHandle, model: &str, place: &str) -> Option<i32> {
    let now = crate::model_hash::get(app, model);
    let here = load(app).models.get(model).and_then(|v| {
        v.iter().find(|k| k.answers.place == place && (k.sha256.is_none() || now.is_none() || k.sha256 == now)).map(|k| k.answers.score())
    });
    here.or_else(|| shipped(model, place))
}

fn shipped(model: &str, place: &str) -> Option<i32> {
    crate::local_results::for_file(model)?.answers.iter().find(|a| a.place == place).map(Answers::score)
}

/// The model that should take a question memory has something for, in
/// place of `picked`: none unless `picked` is measured poor at it and a
/// candidate is measured clearly better. An unmeasured model is left
/// alone and never switched to.
pub(crate) fn better<'a>(picked: Option<i32>, candidates: impl Iterator<Item = (&'a str, Option<i32>)>) -> Option<&'a str> {
    let mine = picked.filter(|s| *s < POOR_UNDER)?;
    candidates.filter_map(|(name, s)| s.map(|s| (name, s))).filter(|(_, s)| *s >= mine + BETTER_BY).max_by_key(|(_, s)| *s).map(|(name, _)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(right: u32, bad: u32, missed: u32) -> Answers {
        Answers { set: 2, place: "card".into(), asked: 46, right, bad, missed, refused: 0 }
    }

    #[test]
    fn a_wrong_answer_costs_twice_a_miss() {
        assert_eq!(a(37, 0, 0).score(), 37);
        assert_eq!(a(37, 0, 1).score(), 36);
        assert_eq!(a(22, 3, 11).score(), 5);
        assert_eq!(a(21, 13, 1).score(), -6);
        // Half the questions asked: the score is stated on 46 all the same.
        assert_eq!(Answers { asked: 23, ..a(10, 1, 1) }.score(), 14);
    }

    #[test]
    fn only_a_poor_model_gives_way_and_only_to_a_clearly_better_one() {
        let all = [("good.gguf", Some(36)), ("fair.gguf", Some(17)), ("poor.gguf", Some(5)), ("new.gguf", None)];
        let pool = || all.iter().map(|(n, s)| (*n, *s));
        assert_eq!(better(Some(5), pool()), Some("good.gguf"));
        assert_eq!(better(Some(17), pool()), None, "a model that is not poor answers");
        assert_eq!(better(None, pool()), None, "an unmeasured model is left alone");
        assert_eq!(better(Some(12), [("fair.gguf", Some(17)), ("new.gguf", None)].into_iter()), None, "five better is not clearly better, and an unmeasured model is never switched to");
        assert_eq!(better(Some(-6), [("fair.gguf", Some(17))].into_iter()), Some("fair.gguf"));
    }

    #[test]
    fn the_results_that_ship_are_read_by_file_and_place() {
        for r in crate::local_results::all() {
            for x in &r.answers {
                assert!(x.place == "card" || x.place == "processor", "{}", r.file);
                assert!(x.asked > 0 && x.right + x.bad + x.missed <= x.asked, "{}", r.file);
                assert_eq!(shipped(&r.file, &x.place), Some(x.score()));
            }
        }
    }
}
