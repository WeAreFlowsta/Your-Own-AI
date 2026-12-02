//! What each local model file did on our own questions and on the built-in
//! memory check, measured by us and shipped with the release, as new
//! local models are: nothing is fetched. A result belongs to a model FILE
//! (its name and, where it matters, its hash), not to a computer: the same
//! file gives the same answers everywhere, and speed is measured on each
//! computer separately.
//!
//! The data is `local_model_results.json` beside this file. Results come
//! from the matrix's grading part: ours first, then anyone's who sends the
//! report's block. A model with no result is treated as it always was.

use serde::Deserialize;
use std::sync::OnceLock;

/// The harder questions (`matrix::QUALITY_HARD`): how many were right.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct Questions {
    /// The version of the question set the result is for.
    pub set: u32,
    pub right: u16,
    pub of: u16,
}

/// The built-in memory check's result (`memory_check`).
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct Memory {
    /// The version of the check's example set.
    pub set: u32,
    pub may_keep: bool,
    pub may_close: bool,
    pub may_tidy: bool,
    /// Right answers on the judging part, in its worst run.
    #[serde(default)]
    pub judge_right: u32,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub(crate) struct LocalResult {
    /// The model file's name.
    pub file: String,
    /// The file's hash when it was measured.
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub questions: Option<Questions>,
    #[serde(default)]
    pub memory: Option<Memory>,
    /// How it did on the project tasks (project_tasks).
    #[serde(default)]
    pub project: Option<crate::project_tasks::Tasks>,
    /// How it answered from memory, by where it ran (memory_answers).
    #[serde(default)]
    pub answers: Vec<crate::memory_answers::Answers>,
}

const DATA: &str = include_str!("local_model_results.json");

pub(crate) fn all() -> &'static [LocalResult] {
    static ALL: OnceLock<Vec<LocalResult>> = OnceLock::new();
    ALL.get_or_init(|| parse(DATA))
}

fn parse(text: &str) -> Vec<LocalResult> {
    #[derive(Deserialize)]
    struct File {
        results: Vec<LocalResult>,
    }
    serde_json::from_str::<File>(text).map(|f| f.results).unwrap_or_default()
}

/// Every result shipped under a file's name. One name can be more than
/// one file (a maker puts a new file up under the old name): each is
/// listed by its own hash.
fn named(name: &str) -> impl Iterator<Item = &'static LocalResult> + '_ {
    all().iter().filter(move |r| r.file.eq_ignore_ascii_case(name))
}

/// The results shipped under a file's name, the one for this exact file
/// first when its hash is known and has one. Two files under one name do
/// not answer alike: the file that is on the computer is read by its own
/// result, and another file's stands in only where its own has nothing.
fn named_for<'a>(name: &'a str, sha256: Option<&'a str>) -> impl Iterator<Item = &'static LocalResult> + 'a {
    let own = move |r: &&'static LocalResult| sha256.is_some_and(|h| r.sha256.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(h)));
    named(name).filter(own).chain(named(name).filter(move |r| !own(r)))
}

/// The harder questions' result shipped under a file's name (`sha256`:
/// the file's own hash, when known).
pub(crate) fn questions_for(name: &str, sha256: Option<&str>) -> Option<&'static Questions> {
    named_for(name, sha256).find_map(|r| r.questions.as_ref())
}

/// How a file answered from memory in a place, as shipped.
pub(crate) fn answers_for(name: &str, sha256: Option<&str>, place: &str) -> Option<&'static crate::memory_answers::Answers> {
    named_for(name, sha256).find_map(|r| r.answers.iter().find(|a| a.place == place))
}

/// How a file did on the project tasks, as shipped.
pub(crate) fn project_for(name: &str, sha256: Option<&str>) -> Option<crate::project_tasks::Tasks> {
    named_for(name, sha256).find_map(|r| r.project)
}

/// A share of the harder questions answered right, on the scale the
/// capability table uses (0 to 10). The marks are set against what the
/// table already says of models measured both ways: nearly all right is
/// an 8, and each step down is about a seventh of the set.
pub(crate) fn score_from_questions(right: u16, of: u16) -> u8 {
    if of == 0 {
        return 0;
    }
    match u32::from(right) * 36 / u32::from(of) {
        34.. => 8,
        31..=33 => 7,
        26..=30 => 6,
        21..=25 => 5,
        _ => 4,
    }
}

/// The measured score for a model on the kind of question our set tests
/// (general questions, reasoning, sums), for this version of the set.
/// None for coding, vision and medical work, which the set does not test,
/// and for a model with no result: the capability table decides those.
pub(crate) fn measured_score(name: &str, sha256: Option<&str>, task: &str, set: u32) -> Option<u8> {
    if matches!(task, "code" | "vision" | "medical") {
        return None;
    }
    let q = questions_for(name, sha256).filter(|q| q.set == set)?;
    Some(score_from_questions(q.right, q.of))
}

/// May a file under this name keep memory, as shipped for this version of
/// the check: for a catalog file that is not on the computer yet, whose
/// hash cannot be read.
pub(crate) fn keeps_by_name(name: &str, set: u32) -> bool {
    named(name).filter_map(|r| r.memory.as_ref()).any(|m| m.set == set && m.may_keep)
}

/// The everyday score (`everyday::score`) of a catalog file from what
/// ships, where models run on `place`; `grade` stands in for what was not
/// measured.
pub(crate) fn everyday_by_name(name: &str, grade: u8, place: &str) -> i32 {
    // Two files can ship under one name: the one whose answers are read
    // gives the questions too, where it has them.
    let places = crate::everyday::answer_places(place);
    let entry = places.iter().find_map(|p| named(name).find(|r| r.answers.iter().any(|a| a.place == *p)).map(|r| (r, *p)));
    let answers = entry.and_then(|(r, p)| r.answers.iter().find(|a| a.place == p)).map(crate::memory_answers::Answers::score);
    let questions = entry.and_then(|(r, _)| r.questions.as_ref()).or_else(|| questions_for(name, None)).map(|q| (q.right, q.of));
    crate::everyday::score(questions, questions.map_or(grade, |(r, of)| score_from_questions(r, of)), answers)
}

/// The memory check's result shipped for this exact file (its hash must
/// match) and this version of the check's examples.
pub(crate) fn memory_for(name: &str, sha256: Option<&str>, set: u32) -> Option<&'static Memory> {
    let sha256 = sha256?;
    named(name).filter(|r| r.sha256.as_deref().is_some_and(|h| h.eq_ignore_ascii_case(sha256))).find_map(|r| r.memory.as_ref()).filter(|m| m.set == set)
}

/// What ships as measured for one model file, as the Models page shows it
/// (pure): our harder questions, its answers from the person's own
/// conversations where `place` has a result (a Mac goes by a graphics
/// card's when it has none of its own), the project tasks, and the memory
/// work it may do. A name that is two files gives each part from the first
/// file that has it. None when nothing was measured.
pub(crate) fn measured_for(name: &str, place: &str) -> Option<serde_json::Value> {
    let questions = questions_for(name, None);
    let answers = crate::memory_answers::stands_for(place).iter().find_map(|p| answers_for(name, None, p));
    let project = project_for(name, None);
    let memory = named(name).find_map(|r| r.memory.as_ref());
    if questions.is_none() && answers.is_none() && project.is_none() && memory.is_none() {
        return None;
    }
    Some(serde_json::json!({
        "file": name,
        "questions": questions.map(|q| serde_json::json!({ "right": q.right, "of": q.of })),
        "answers": answers.map(|a| serde_json::json!({ "asked": a.asked, "right": a.right, "wrong": a.bad, "missed": a.missed + a.refused })),
        "project": project.map(|t| serde_json::json!({ "right": t.right, "of": t.of })),
        "memory": memory.map(|m| serde_json::json!({ "keep": m.may_keep, "close": m.may_close, "tidy": m.may_tidy })),
    }))
}

/// Everything measured that ships with this version, one entry a model
/// file, with the answers-from-memory result that stands for this computer.
#[tauri::command]
pub async fn model_measurements(app: tauri::AppHandle) -> Vec<serde_json::Value> {
    let place = crate::memory_answers::place_here(&app).await;
    let mut seen = std::collections::HashSet::new();
    all()
        .iter()
        .filter(|r| seen.insert(r.file.to_lowercase()))
        .filter_map(|r| measured_for(&r.file, place))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_models_page_shows_comes_from_what_ships() {
        // Every shipped file has something to show, each part with whole numbers that add up.
        for r in all() {
            let m = measured_for(&r.file, "card").or_else(|| measured_for(&r.file, "processor")).unwrap_or_else(|| panic!("{}", r.file));
            if let Some(q) = m["questions"].as_object() {
                assert!(q["right"].as_u64() <= q["of"].as_u64(), "{}", r.file);
            }
            if let Some(a) = m["answers"].as_object() {
                assert!(a["right"].as_u64().unwrap() + a["wrong"].as_u64().unwrap() + a["missed"].as_u64().unwrap() <= a["asked"].as_u64().unwrap(), "{}", r.file);
            }
        }
        // A Mac with no result of its own for a file goes by the card's; a file nobody measured has nothing.
        let on_card = all().iter().find(|r| r.answers.iter().any(|a| a.place == "card") && !r.answers.iter().any(|a| a.place == "apple")).expect("a card-only result");
        assert_eq!(measured_for(&on_card.file, "apple").unwrap()["answers"], measured_for(&on_card.file, "card").unwrap()["answers"]);
        assert!(measured_for("nobody-measured-this.gguf", "card").is_none());
    }

    #[test]
    fn a_file_is_read_by_its_own_result_when_two_ship_under_one_name() {
        // Two files ship under one name with different results.
        let mut by_name: std::collections::HashMap<String, Vec<&LocalResult>> = std::collections::HashMap::new();
        for r in all() {
            by_name.entry(r.file.to_lowercase()).or_default().push(r);
        }
        let (name, two) = by_name.iter().find(|(_, v)| v.len() == 2 && v.iter().all(|r| r.sha256.is_some() && r.questions.is_some()) && v[0].questions.as_ref().map(|q| q.right) != v[1].questions.as_ref().map(|q| q.right)).expect("a name with two files whose results differ");
        for r in two {
            let q = questions_for(name, r.sha256.as_deref()).unwrap();
            assert_eq!(q.right, r.questions.as_ref().unwrap().right, "{name} {:?}", r.sha256);
        }
        // A file nobody hashed, or a hash nothing ships for, reads the first.
        let first = two[0].questions.as_ref().unwrap().right;
        assert_eq!(questions_for(name, None).unwrap().right, first);
        assert_eq!(questions_for(name, Some("0000")).unwrap().right, first);
        // What only the other file has still stands in.
        let with_project = two.iter().find(|r| r.project.is_some());
        if let Some(w) = with_project {
            let other = two.iter().find(|r| r.sha256 != w.sha256).unwrap();
            assert_eq!(project_for(name, other.sha256.as_deref()).map(|t| t.right), w.project.map(|t| t.right));
        }
    }

    #[test]
    fn the_shipped_results_parse_and_name_each_file_once() {
        let all = all();
        assert!(serde_json::from_str::<serde_json::Value>(DATA).is_ok(), "the results file is JSON");
        // Once for each file: two files may share a name, never a name and a hash.
        let mut names: Vec<(String, String)> = all.iter().map(|r| (r.file.to_lowercase(), r.sha256.clone().unwrap_or_default().to_lowercase())).collect();
        names.sort();
        let before = names.len();
        names.dedup();
        assert_eq!(before, names.len(), "a file is listed once");
        // A second file under a name is told apart by its hash.
        for (name, _) in &names {
            let same: Vec<&(String, String)> = names.iter().filter(|(n, _)| n == name).collect();
            assert!(same.len() == 1 || same.iter().all(|(_, h)| h.len() == 64), "{name}: files that share a name each carry a hash");
        }
        for r in all {
            assert!(r.file.to_lowercase().ends_with(".gguf"), "{}", r.file);
            if let Some(q) = &r.questions {
                assert!(q.of > 0 && q.right <= q.of, "{}", r.file);
            }
            if r.memory.is_some() {
                assert!(r.sha256.as_deref().is_some_and(|h| h.len() == 64), "a memory result names its file by hash: {}", r.file);
            }
        }
    }

    #[test]
    fn a_share_of_right_answers_becomes_a_score() {
        assert_eq!(score_from_questions(36, 36), 8);
        assert_eq!(score_from_questions(34, 36), 8);
        assert_eq!(score_from_questions(33, 36), 7);
        assert_eq!(score_from_questions(28, 36), 6);
        assert_eq!(score_from_questions(25, 36), 5);
        assert_eq!(score_from_questions(21, 36), 5);
        assert_eq!(score_from_questions(12, 36), 4);
        assert_eq!(score_from_questions(0, 0), 0);
        // Another length of set is read by its share.
        assert_eq!(score_from_questions(17, 18), 8);
    }

    #[test]
    fn a_result_is_used_only_where_it_applies() {
        let text = r#"{"results":[{"file":"Made-Up-4B-Q4_K_M.gguf","sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","questions":{"set":1,"right":33,"of":36},"memory":{"set":3,"may_keep":true,"may_close":true,"may_tidy":false,"judge_right":21}}]}"#;
        let all = parse(text);
        assert_eq!(all.len(), 1);
        let r = &all[0];
        assert_eq!(r.questions.as_ref().map(|q| score_from_questions(q.right, q.of)), Some(7));
        assert!(r.memory.as_ref().is_some_and(|m| m.may_keep && !m.may_tidy));
        // A file that is not listed has no measured score, whatever the task.
        assert_eq!(measured_score("not-a-listed-file.gguf", None, "general", 1), None);
        // Coding, vision and medical are the table's.
        for task in ["code", "vision", "medical"] {
            assert_eq!(measured_score("anything.gguf", None, task, 1), None, "{task}");
        }
        assert_eq!(memory_for("not-a-listed-file.gguf", Some("aa"), 3), None);
    }

    #[test]
    fn two_files_under_one_name_each_keep_their_own_memory_result() {
        for r in all().iter().filter(|r| r.memory.is_some()) {
            let set = r.memory.as_ref().unwrap().set;
            assert_eq!(memory_for(&r.file, r.sha256.as_deref(), set), r.memory.as_ref(), "{}", r.file);
            assert_eq!(memory_for(&r.file, Some("0000000000000000000000000000000000000000000000000000000000000000"), set), None, "{}: another file under the name has no result", r.file);
            assert_eq!(memory_for(&r.file, None, set), None, "{}", r.file);
        }
    }
}
