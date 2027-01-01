//! A project's identity (the design notes §13.1, decided
//! 2026-10-11): what makes "the same folder on two machines" one project,
//! so its memory rows meet. A git repo is its ROOT COMMIT hash - the same
//! on every clone, unmoved by renames, moves, remote changes or branches
//! (only a rewritten history changes it). A plain folder carries a small id
//! file, `.your-own-ai/project.json`, made on first use, which travels with
//! the folder. A folder that cannot be written falls back to a hash of its
//! path. Never the remote URL: a rename on the host changes it.

use std::path::Path;

const ID_FILE_DIR: &str = ".your-own-ai";
const ID_FILE: &str = "project.json";

/// The id, with its origin as a prefix: `git:<root commit>`, `id:<hex>`,
/// `path:<hash>`.
pub fn project_identity(folder: &Path) -> String {
    if let Some(root) = git_root_commit(folder) {
        return format!("git:{root}");
    }
    if let Some(id) = read_or_make_id_file(folder) {
        return format!("id:{id}");
    }
    format!("path:{}", path_hash(folder))
}

/// The earliest root commit of the repo the folder is in, if git says so.
fn git_root_commit(folder: &Path) -> Option<String> {
    let out = crate::mcp::git_in(folder)?
        .args(["rev-list", "--max-parents=0", "HEAD"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    pick_root(&String::from_utf8_lossy(&out.stdout))
}

/// Several root commits (an orphan branch merged in) - the smallest hash
/// is the stable choice on every clone.
pub(crate) fn pick_root(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .map(str::trim)
        .filter(|l| l.len() == 40 && l.bytes().all(|b| b.is_ascii_hexdigit()))
        .min()
        .map(String::from)
}

/// The id in the folder's id file, when it has one.
fn read_id_file(folder: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(folder.join(ID_FILE_DIR).join(ID_FILE)).ok()?;
    let v = serde_json::from_str::<serde_json::Value>(&raw).ok()?;
    v["id"].as_str().filter(|s| s.len() >= 16 && s.bytes().all(|b| b.is_ascii_hexdigit())).map(String::from)
}

/// The project's identity without writing anything into the folder: for a
/// folder the person has not opened as a project here (a session another
/// program ran in it). A git repo and a folder that already has its id
/// file answer as `project_identity` does; any other folder is named by
/// its path, on this computer.
pub fn identity_without_writing(folder: &Path) -> String {
    if let Some(root) = git_root_commit(folder) {
        return format!("git:{root}");
    }
    if let Some(id) = read_id_file(folder) {
        return format!("id:{id}");
    }
    format!("path:{}", path_hash(folder))
}

/// One at a time: a new folder is asked about from several sides at once,
/// and each making an id of its own would leave what was kept under all but
/// the last of them behind.
fn read_or_make_id_file(folder: &Path) -> Option<String> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    if let Some(id) = read_id_file(folder) {
        return Some(id);
    }
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(id) = read_id_file(folder) {
        return Some(id);
    }
    use rand::RngCore;
    let mut b = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut b);
    write_id_file(folder, &hex::encode(b))
}

fn write_id_file(folder: &Path, id: &str) -> Option<String> {
    let dir = folder.join(ID_FILE_DIR);
    let path = dir.join(ID_FILE);
    std::fs::create_dir_all(&dir).ok()?;
    let body = serde_json::json!({
        "_readme": "Your Own AI: this folder's id, so its project memory is the same project on every machine. Keep it with the folder; safe to commit.",
        "id": id,
        "made_at": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
    });
    // Whole or not at all: half a file reads as a folder without an id.
    let new = dir.join(format!("{ID_FILE}.{}", std::process::id()));
    let done = std::fs::write(&new, serde_json::to_string_pretty(&body).ok()?).and_then(|()| std::fs::rename(&new, &path));
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
        return None;
    }
    Some(id.to_string())
}

/// Is this folder the project the person says it is? A copy that came
/// without the hidden id file says nothing of its own, and becomes that
/// project here by being chosen. A folder that is another project stays so.
fn is_this_project(folder: &Path, project: &str) -> bool {
    let own = identity_without_writing(folder);
    if own == project {
        return true;
    }
    match project.strip_prefix("id:") {
        Some(id) if own.starts_with("path:") && !crate::project_instructions::in_git(folder) => write_id_file(folder, id).is_some(),
        _ => false,
    }
}

/// The person pointed at a project's folder on this computer.
#[tauri::command]
pub async fn is_project_folder(folder: String, project: String) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || is_this_project(Path::new(&folder), &project)).await.map_err(|e| e.to_string())
}

fn path_hash(folder: &Path) -> String {
    use sha2::Digest;
    let canonical = folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
    hex::encode(sha2::Sha256::digest(canonical.to_string_lossy().as_bytes()))[..32].to_string()
}

/// The folder's project id, for the front end (its memory scope is
/// `project:<id>`).
#[tauri::command]
pub fn project_identity_for(folder: String) -> String {
    project_identity(Path::new(&folder))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_folder_asked_about_from_many_sides_at_once_gets_one_id() {
        for _ in 0..20 {
            let folder = tempfile::tempdir().unwrap();
            let start = std::sync::Barrier::new(8);
            let ids: std::collections::HashSet<String> = std::thread::scope(|s| {
                let asks: Vec<_> = (0..8).map(|_| s.spawn(|| { start.wait(); project_identity(folder.path()) })).collect();
                asks.into_iter().map(|a| a.join().unwrap()).collect()
            });
            assert_eq!(ids.len(), 1, "{ids:?}");
            assert_eq!(ids.into_iter().next().unwrap(), identity_without_writing(folder.path()));
            assert_eq!(std::fs::read_dir(folder.path().join(ID_FILE_DIR)).unwrap().count(), 1, "nothing is left beside it");
        }
    }

    #[test]
    fn a_chosen_folder_is_the_project_only_when_nothing_says_otherwise() {
        let top = std::env::temp_dir().join(format!("yoai-chosen-{}", rand::random::<u64>()));
        let (copy, other) = (top.join("copy"), top.join("other"));
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let project = "id:00112233445566778899aabbccddeeff";
        // A copy without its id file becomes the project, once and for good.
        assert!(is_this_project(&copy, project));
        assert_eq!(identity_without_writing(&copy), project);
        // A folder with an id of its own keeps it.
        let own = project_identity(&other);
        assert!(!is_this_project(&other, project));
        assert_eq!(identity_without_writing(&other), own);
        // A git project is never taken for a folder, and a folder never for a git one.
        assert!(!is_this_project(&copy, "git:0123456789abcdef0123456789abcdef01234567"));
        let fresh = top.join("fresh");
        std::fs::create_dir_all(fresh.join(".git")).unwrap();
        assert!(!is_this_project(&fresh, project) && !fresh.join(ID_FILE_DIR).exists());
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn the_smallest_root_commit_wins_and_noise_is_ignored() {
        let out = "ffffffffffffffffffffffffffffffffffffffff\n0123456789abcdef0123456789abcdef01234567\nnot a hash\n";
        assert_eq!(pick_root(out).as_deref(), Some("0123456789abcdef0123456789abcdef01234567"));
        assert!(pick_root("").is_none());
    }

    #[test]
    fn naming_a_folder_without_writing_leaves_it_untouched_and_reads_an_id_file_that_is_there() {
        let dir = std::env::temp_dir().join(format!("yoai-pid-ro-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let named = identity_without_writing(&dir);
        assert!(named.starts_with("path:"), "{named}");
        assert!(!dir.join(".your-own-ai").exists(), "nothing was written into the folder");
        let made = project_identity(&dir);
        assert_eq!(identity_without_writing(&dir), made, "once the folder has its id file, that is its name");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_plain_folder_gets_an_id_file_once_and_reads_it_back_a_path_hash_never() {
        let dir = std::env::temp_dir().join(format!("yoai-pid-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = project_identity(&dir);
        let b = project_identity(&dir);
        assert!(a.starts_with("id:"), "{a}");
        assert_eq!(a, b, "the id file is read back");
        assert!(dir.join(".your-own-ai/project.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn this_repo_is_identified_by_its_root_commit() {
        // The app's own source tree is a git repo on the dev box; elsewhere
        // (a tarball) the id file path is taken instead - both are ids.
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let id = project_identity(here);
        assert!(id.starts_with("git:") || id.starts_with("id:"), "{id}");
        if id.starts_with("git:") {
            assert_eq!(id.len(), 4 + 40);
        }
    }
}
