//! What a project's folder brings along for the helper: tool servers, hooks,
//! rules about what needs no question. Such things can start programs, so
//! the helper leaves them out until the person said yes for the project.
//! The helper keeps the yes; that the person was asked, and about what, is
//! kept on this computer (`projects-here.enc`). Something of another kind
//! that came since is asked about before it is used.

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

/// As the helper tells it.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub(crate) struct Brings {
    pub kinds: Vec<String>,
    pub used: bool,
}

/// The kinds the person answered for.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub(crate) struct Answered {
    pub kinds: Vec<String>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Shown {
    kinds: Vec<String>,
    used: bool,
    /// The person has not been asked about all of these.
    ask: bool,
}

fn shown(brings: Option<Brings>, answered: Option<&Answered>) -> Option<Shown> {
    let b = brings.filter(|b| !b.kinds.is_empty())?;
    let ask = answered.is_none_or(|a| b.kinds.iter().any(|k| !a.kinds.contains(k)));
    Some(Shown { used: b.used && !ask, ask, kinds: b.kinds })
}

/// Before a session starts: what was not asked about is left out of it.
pub(crate) async fn before_session(app: &AppHandle, binary: &str, folder: &str, brings: Option<Brings>) -> Result<(), String> {
    if !brings.as_ref().is_some_and(|b| b.used) {
        return Ok(());
    }
    // An answer that cannot be read is none.
    let answered = crate::project_setup::answered(app, folder).unwrap_or_else(|e| {
        log::warn!("[projects] {e}");
        None
    });
    if shown(brings, answered.as_ref()).is_none_or(|s| s.ask) {
        crate::project_asks::about_folder(app, binary, folder, "leave-out-folder").await?;
        log::info!("[projects] this project brings something new along: it is left out until the person answers");
    }
    Ok(())
}

/// What the project brings along. None: nothing that needs an answer, or a
/// helper from before this.
#[tauri::command]
pub async fn project_brings(app: AppHandle, binary: String, folder: String) -> Result<Option<Shown>, String> {
    let brings = match crate::project_asks::about_folder(&app, &binary, &folder, "list").await {
        Ok(b) => b,
        Err(e) => {
            log::info!("[projects] what the project brings along is not known: {e}");
            return Ok(None);
        }
    };
    Ok(shown(brings, crate::project_setup::answered(&app, &folder)?.as_ref()))
}

/// The person's answer. It goes from the next session on.
#[tauri::command]
pub async fn set_project_brings(app: AppHandle, binary: String, folder: String, on: bool) -> Result<Option<Shown>, String> {
    let off = || crate::project_asks::about_folder(&app, &binary, &folder, "leave-out-folder");
    let now = if on { crate::project_asks::about_folder(&app, &binary, &folder, "use-folder").await? } else { off().await? };
    let Some(now) = now else { return Err("this projects helper does not know it yet".into()) };
    if now.used != on {
        return Err("the projects helper did not keep the answer".into());
    }
    if let Err(e) = crate::project_setup::set_answered(&app, &folder, Answered { kinds: now.kinds.clone() }) {
        // A yes nobody can see is not left standing.
        if on {
            let _ = off().await;
        }
        return Err(e);
    }
    log::info!("[projects] what this project brings along is {}: {}", if on { "used" } else { "left out" }, now.kinds.join(", "));
    Ok(shown(Some(now.clone()), Some(&Answered { kinds: now.kinds })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_asked_once_and_again_only_about_something_new() {
        let of = |kinds: &[&str]| kinds.iter().map(|k| k.to_string()).collect::<Vec<_>>();
        let brings = |kinds: &[&str], used| Some(Brings { kinds: of(kinds), used });
        let said = |kinds: &[&str]| Answered { kinds: of(kinds) };
        assert_eq!(shown(None, None), None, "a helper from before this");
        assert_eq!(shown(brings(&[], false), None), None, "nothing that needs an answer");
        assert!(shown(brings(&["mcp"], false), None).unwrap().ask);
        let no = shown(brings(&["mcp"], false), Some(&said(&["mcp"]))).unwrap();
        assert!(!no.ask && !no.used);
        assert!(shown(brings(&["mcp"], true), Some(&said(&["mcp", "hooks"]))).unwrap().used, "less than before is no question");
        let more = shown(brings(&["mcp", "hooks"], true), Some(&said(&["mcp"]))).unwrap();
        assert!(more.ask && !more.used);
        // Used, and nobody was ever asked.
        assert!(shown(brings(&["mcp"], true), None).unwrap().ask);
    }
}
