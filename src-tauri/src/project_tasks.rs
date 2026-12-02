//! How each model file did on the project tasks, as measured: the truth
//! matrix gives every chat model eight project tasks with tools on offer
//! and three calls it is required to make, and counts the right ones.
//! Results measured on this computer are kept here; results measured
//! elsewhere ship with the app (local_results). Routing reads them when it
//! picks the model for work in a project.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tauri::Manager;

const FILE: &str = "project-tasks.json";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Tasks {
    /// Tasks where it called the tool the task needs.
    pub right: u8,
    pub of: u8,
    /// Required calls it made as required.
    pub forced: u8,
    pub forced_of: u8,
}

impl Tasks {
    /// Every required call made, and the right tool on three tasks of four.
    pub(crate) fn able(&self) -> bool {
        self.forced == self.forced_of && u16::from(self.right) * 4 >= u16::from(self.of) * 3
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct KeptOne {
    sha256: Option<String>,
    #[serde(flatten)]
    tasks: Tasks,
}

fn path(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join(FILE))
}

fn load(app: &tauri::AppHandle) -> HashMap<String, KeptOne> {
    path(app).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// A result measured on this computer: kept, replacing the earlier one.
pub(crate) fn note(app: &tauri::AppHandle, model: &str, sha256: Option<String>, tasks: Tasks) {
    let Some(p) = path(app) else { return };
    let mut kept = load(app);
    kept.insert(model.to_string(), KeptOne { sha256, tasks });
    if let Ok(s) = serde_json::to_string_pretty(&kept) {
        let _ = std::fs::write(p, s);
    }
}

/// What a model file did: measured on this computer (for the file as it is
/// now), else what ships with the app. None for a model nobody measured.
pub(crate) fn of(app: &tauri::AppHandle, model: &str) -> Option<Tasks> {
    let now = crate::model_hash::get(app, model);
    load(app).get(model).filter(|k| k.sha256.is_none() || now.is_none() || k.sha256 == now).map(|k| k.tasks).or_else(|| crate::local_results::project_for(model, now.as_deref()))
}

/// The models to choose from for project work: those measured unable are
/// set aside when another is there. A model nobody measured stays; and when
/// every model is measured unable, all stay (working beats refusing).
pub(crate) fn able_ones<T>(models: Vec<T>, measured: impl Fn(&T) -> Option<Tasks>) -> Vec<T> {
    if models.iter().all(|m| measured(m).is_some_and(|t| !t.able())) {
        return models;
    }
    models.into_iter().filter(|m| measured(m).is_none_or(|t| t.able())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(right: u8, forced: u8) -> Tasks {
        Tasks { right, of: 8, forced, forced_of: 3 }
    }

    #[test]
    fn able_is_every_required_call_and_three_tasks_of_four() {
        assert!(t(8, 3).able() && t(6, 3).able());
        assert!(!t(5, 3).able(), "five of eight is under three of four");
        assert!(!t(8, 2).able(), "a required call it did not make");
        assert!(!t(0, 0).able());
    }

    #[test]
    fn a_model_measured_unable_gives_way_only_when_another_is_there() {
        let all = vec![("able", Some(t(8, 3))), ("unable", Some(t(8, 2))), ("new", None)];
        let names = |v: Vec<(&'static str, Option<Tasks>)>| v.into_iter().map(|(n, _)| n).collect::<Vec<_>>();
        assert_eq!(names(able_ones(all, |m| m.1)), vec!["able", "new"]);
        assert_eq!(names(able_ones(vec![("unable", Some(t(8, 2)))], |m| m.1)), vec!["unable"], "the only model stays");
        assert_eq!(names(able_ones(vec![("new", None)], |m| m.1)), vec!["new"]);
    }
}
