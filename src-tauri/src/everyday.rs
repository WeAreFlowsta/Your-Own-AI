//! The everyday order: which installed model answers ordinary questions.
//!
//! Two things are measured for a model file: how many of our harder
//! questions it gets right (`local_results`), and how well it answers from
//! the person's own conversations where it runs (`memory_answers`). An
//! ordinary question needs both, so the two are added. Scores that are
//! close are not a difference (a slower model's result moves by a few
//! points from run to run), and what decides between close models is, in
//! order: whether the model may keep memory, a clearly faster one on this
//! computer, the newer release, the larger.
//!
//! A model nobody measured is placed by its grade in the capability table,
//! at about where measured models of that grade stand. Our questions do
//! not tell the strongest models apart, so a grade above anything the set
//! can show stays above the measured ones.

use std::cmp::Ordering;

/// Scores this close are not a difference.
pub(crate) const CLOSE: i32 = 3;
/// A measured speed counts as clearly faster from this much.
const CLEARLY_FASTER: f64 = 1.25;
/// Project results this close are not a difference (of 11 marks).
pub(crate) const CLOSE_PROJECT: i32 = 2;
/// A model with no project result stands here (of 11 marks).
const UNMEASURED_PROJECT: i32 = 9;

/// Where a model of a grade (0 to 10) stands on each measure when it has
/// not been measured: harder questions right of 36, and the score for
/// answers from memory (stated on 46).
fn estimate(grade: u8) -> (i32, i32) {
    match grade {
        10.. => (36, 42),
        9 => (36, 38),
        8 => (35, 31),
        7 => (32, 22),
        6 => (28, 22),
        5 => (23, 21),
        _ => (18, 18),
    }
}

/// The everyday score: harder questions right (stated on 36) plus the
/// score for answers from memory. `grade` stands in for a part that was
/// not measured.
pub(crate) fn score(questions: Option<(u16, u16)>, grade: u8, answers: Option<i32>) -> i32 {
    let (q_est, a_est) = estimate(grade);
    let q = questions.filter(|(_, of)| *of > 0).map_or(q_est, |(right, of)| (i32::from(right) * 36 + i32::from(of) / 2) / i32::from(of));
    q + answers.unwrap_or(a_est)
}

/// The places whose answers-from-memory result stands for `place` in the
/// everyday score, nearest first. Nothing is measured on a processor
/// alone for most models: a result from a graphics card says more about a
/// model there than its grade does.
pub(crate) fn answer_places(place: &str) -> Vec<&'static str> {
    let mut all = crate::memory_answers::stands_for(place).to_vec();
    if !all.contains(&"card") {
        all.push("card");
    }
    all
}

/// One installed model, as the order sees it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Candidate {
    /// How it fits here: 2 runs fully fast, 1 runs, 0 does not fit.
    pub tier: u8,
    pub score: i32,
    /// May keep memory (the built-in check).
    pub keeps: bool,
    /// Tokens a second measured on this computer.
    pub tps: Option<f64>,
    /// The day the model came out (ISO), where the catalog knows it.
    pub released: Option<&'static str>,
    pub params_b: f64,
}

fn clearly_faster(a: Option<f64>, b: Option<f64>) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) if x >= y * CLEARLY_FASTER => Ordering::Greater,
        (Some(x), Some(y)) if y >= x * CLEARLY_FASTER => Ordering::Less,
        _ => Ordering::Equal,
    }
}

fn larger(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

/// What decides between models whose scores are close (greater = better).
fn among_close(a: &Candidate, b: &Candidate) -> Ordering {
    a.keeps.cmp(&b.keeps).then(clearly_faster(a.tps, b.tps)).then(a.released.cmp(&b.released)).then(larger(a.params_b, b.params_b)).then(a.score.cmp(&b.score))
}

/// The best of the candidates: its place in the list. The models that fit
/// best here, the top score among them, and of those close to the top the
/// one `among_close` prefers. `quality_first` (the person asked for the
/// strongest model that runs): the highest score outright, a model that
/// only partly fits included.
pub(crate) fn best(quality_first: bool, all: &[Candidate]) -> Option<usize> {
    if quality_first {
        return (0..all.len()).max_by(|&a, &b| all[a].score.cmp(&all[b].score).then(larger(all[a].params_b, all[b].params_b)).then(all[a].tier.cmp(&all[b].tier)));
    }
    let tier = all.iter().map(|c| c.tier).max()?;
    let top = all.iter().filter(|c| c.tier == tier).map(|c| c.score).max()?;
    // The last of equals in the list wins, as the list's own order had it.
    (0..all.len()).filter(|&i| all[i].tier == tier && all[i].score >= top - CLOSE).max_by(|&a, &b| among_close(&all[a], &all[b]))
}

/// Is `a` as good a choice as `b`, or better? Used to say whether a model
/// in hand is itself the best: it is when nothing in the order puts the
/// other first.
pub(crate) fn no_worse(quality_first: bool, a: &Candidate, b: &Candidate) -> bool {
    best(quality_first, &[*b, *a]) == Some(1)
}

/// A project result as marks of 11: the right tool on each of 8 tasks and
/// each of 3 required calls made.
pub(crate) fn project_marks(t: Option<crate::project_tasks::Tasks>) -> i32 {
    match t {
        Some(t) if t.of > 0 && t.forced_of > 0 => (i32::from(t.right) * 8 + i32::from(t.of) / 2) / i32::from(t.of) + (i32::from(t.forced) * 3 + i32::from(t.forced_of) / 2) / i32::from(t.forced_of),
        _ => UNMEASURED_PROJECT,
    }
}

/// One installed model, as the order for project work sees it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ProjectCandidate {
    /// How well it drives tools and does the task (the capability table).
    pub cap: u8,
    pub marks: i32,
    pub released: Option<&'static str>,
    pub params_b: f64,
    pub tier: u8,
}

/// The best for project work: the highest grade, and of those the best
/// measured on the project tasks; results that are close leave it to the
/// newer release, then the larger, then the better fit.
pub(crate) fn best_for_projects(all: &[ProjectCandidate]) -> Option<usize> {
    let cap = all.iter().map(|c| c.cap).max()?;
    let top = all.iter().filter(|c| c.cap == cap).map(|c| c.marks).max()?;
    (0..all.len())
        .filter(|&i| all[i].cap == cap && all[i].marks >= top - CLOSE_PROJECT)
        .max_by(|&a, &b| all[a].released.cmp(&all[b].released).then(larger(all[a].params_b, all[b].params_b)).then(all[a].tier.cmp(&all[b].tier)))
}

/// Does a loaded model stay for project work: when it has the best grade
/// and its project result is close to the best. A session keeps its model
/// unless another is measurably better.
pub(crate) fn stays_for_projects(loaded: &ProjectCandidate, all: &[ProjectCandidate]) -> bool {
    let Some(cap) = all.iter().map(|c| c.cap).max() else { return true };
    let top = all.iter().filter(|c| c.cap == cap).map(|c| c.marks).max().unwrap_or(0);
    loaded.cap >= cap && loaded.marks >= top - CLOSE_PROJECT
}

const RELEASED: &str = include_str!("model_released.json");

/// The day a model file's family came out, as the catalog has it. None for
/// a file the catalog does not list.
pub(crate) fn released(name: &str) -> Option<&'static str> {
    static ALL: std::sync::OnceLock<std::collections::HashMap<String, String>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| serde_json::from_str(RELEASED).unwrap_or_default()).get(&name.to_lowercase()).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(score: i32, keeps: bool, tps: Option<f64>, released: Option<&'static str>) -> Candidate {
        Candidate { tier: 2, score, keeps, tps, released, params_b: 4.0 }
    }

    #[test]
    fn a_clearly_higher_score_wins_whatever_else() {
        // An older, slower model that may not keep memory, four points up.
        let all = [c(65, true, Some(60.0), Some("2026-09-01")), c(69, false, Some(20.0), Some("2026-04-01"))];
        assert_eq!(best(false, &all), Some(1));
    }

    #[test]
    fn close_scores_go_to_the_keeper_then_the_clearly_faster_then_the_newer() {
        // One point apart: the one that may keep memory.
        assert_eq!(best(false, &[c(55, false, None, Some("2026-09-01")), c(54, true, None, Some("2026-01-01"))]), Some(1));
        // Neither keeps: the one that writes five times as fast, though older and a point down.
        assert_eq!(best(false, &[c(69, false, Some(14.0), Some("2026-09-01")), c(68, false, Some(70.0), Some("2026-04-01"))]), Some(1));
        // Speeds a little apart are no difference: the newer.
        assert_eq!(best(false, &[c(69, false, Some(60.0), Some("2026-04-01")), c(68, false, Some(55.0), Some("2026-09-01"))]), Some(1));
        // A speed nobody measured decides nothing.
        assert_eq!(best(false, &[c(69, false, Some(60.0), Some("2026-04-01")), c(68, false, None, Some("2026-09-01"))]), Some(1));
        // A file the catalog does not know is older than any it does.
        assert_eq!(best(false, &[c(68, false, None, None), c(68, false, None, Some("2025-01-01"))]), Some(1));
    }

    #[test]
    fn close_is_measured_from_the_top_score_only() {
        // 69, 66 and 63: the last is close to the middle one, not to the top, and is out though it keeps.
        let all = [c(69, false, None, None), c(66, false, None, None), c(63, true, None, None)];
        assert!(matches!(best(false, &all), Some(0 | 1)));
    }

    #[test]
    fn a_model_that_fits_fully_comes_before_a_stronger_one_that_does_not() {
        let fits = Candidate { tier: 2, ..c(50, false, None, None) };
        let partly = Candidate { tier: 1, ..c(70, true, None, None) };
        assert_eq!(best(false, &[partly, fits]), Some(1));
        // Asked for the strongest that runs: the score decides.
        assert_eq!(best(true, &[partly, fits]), Some(0));
    }

    #[test]
    fn the_model_in_hand_is_the_best_only_when_nothing_puts_another_first() {
        let newer = c(68, false, None, Some("2026-09-01"));
        let older = c(69, false, None, Some("2026-04-01"));
        assert!(no_worse(false, &newer, &older));
        assert!(!no_worse(false, &older, &newer), "a tie does not keep the older model");
        assert!(no_worse(false, &older, &older));
    }

    #[test]
    fn an_unmeasured_model_stands_where_its_grade_puts_it() {
        // Fully measured: the sum.
        assert_eq!(score(Some((35, 36)), 8, Some(34)), 69);
        // Half the set asked: stated on 36 all the same.
        assert_eq!(score(Some((9, 18)), 5, Some(10)), 28);
        // Nothing measured: a grade of 8 near the measured 8s, a 9 above every measured model.
        assert!((score(None, 8, None) - 69).abs() <= CLOSE);
        assert!(score(None, 9, None) > 69 + CLOSE);
        // The questions measured, the answers not: the grade stands in for the answers only.
        assert_eq!(score(Some((33, 36)), 7, None), 33 + 22);
    }

    #[test]
    fn project_work_goes_by_grade_then_the_project_tasks_then_the_newer() {
        let p = |cap, marks, released, params_b| ProjectCandidate { cap, marks, released, params_b, tier: 2 };
        // The grade first.
        assert_eq!(best_for_projects(&[p(70, 11, Some("2026-09-01"), 4.0), p(80, 6, None, 4.0)]), Some(1));
        // The same grade: clearly better on the tasks.
        assert_eq!(best_for_projects(&[p(70, 7, Some("2026-09-01"), 9.0), p(70, 11, Some("2026-01-01"), 4.0)]), Some(1));
        // Close on the tasks: the newer, then the larger.
        assert_eq!(best_for_projects(&[p(70, 11, Some("2026-01-01"), 4.0), p(70, 10, Some("2026-09-01"), 4.0)]), Some(1));
        assert_eq!(best_for_projects(&[p(70, 11, Some("2026-04-01"), 2.0), p(70, 10, Some("2026-04-01"), 4.0)]), Some(1));
        // A loaded model stays while it is close to the best, and gives way when it is not.
        let all = [p(70, 11, Some("2026-09-01"), 4.0), p(70, 10, Some("2026-01-01"), 4.0), p(70, 7, None, 4.0), p(60, 11, None, 4.0)];
        assert!(stays_for_projects(&all[1], &all));
        assert!(!stays_for_projects(&all[2], &all));
        assert!(!stays_for_projects(&all[3], &all));
        // Marks: 8 of 8 and 3 of 3 is 11; no result stands a little under.
        assert_eq!(project_marks(Some(crate::project_tasks::Tasks { right: 8, of: 8, forced: 3, forced_of: 3 })), 11);
        assert_eq!(project_marks(Some(crate::project_tasks::Tasks { right: 6, of: 8, forced: 2, forced_of: 3 })), 8);
        assert_eq!(project_marks(None), UNMEASURED_PROJECT);
    }

    /// `model_released.json` is the catalog's release day for every file
    /// it lists, written from here, never by hand:
    /// `UPDATE_MODEL_RELEASED=1 cargo test --lib model_released_file`.
    #[test]
    fn model_released_file_is_current() {
        let catalog = include_str!("../../src/data/recommended-models.ts");
        let mut rows = std::collections::BTreeMap::new();
        let mut day: Option<String> = None;
        let mut families = 0;
        for l in catalog.lines() {
            // A family opens with its id at this depth; its day, when it has one, follows.
            if l.starts_with("    id: '") {
                day = None;
                families += 1;
            }
            if let Some(rest) = l.strip_prefix("    released: '") {
                day = Some(rest.split('\'').next().unwrap_or("").to_string());
            }
            let Some(rest) = l.trim_start().strip_prefix("filename: '") else { continue };
            let file = rest.split('\'').next().unwrap_or("");
            if let (true, Some(d)) = (file.ends_with(".gguf"), &day) {
                rows.insert(file.to_lowercase(), d.clone());
            }
        }
        assert!(families > 20 && rows.len() > 20, "the catalog's shape changed");
        assert!(rows.values().all(|d| d.len() == 10 && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-'), "a release day is not a date");
        let want = serde_json::to_string_pretty(&rows).unwrap() + "\n";
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/model_released.json");
        if std::env::var_os("UPDATE_MODEL_RELEASED").is_some() {
            std::fs::write(&path, &want).unwrap();
        }
        let have = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
        assert!(have == want, "src-tauri/src/model_released.json is out of date: run UPDATE_MODEL_RELEASED=1 cargo test --lib model_released_file");
        assert!(released("gemma-4-E4B_q4_0-it.gguf").is_some());
        assert!(released("a-file-of-my-own.gguf").is_none());
    }
}
