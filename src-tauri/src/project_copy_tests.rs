use super::*;

const DAY: std::time::Duration = std::time::Duration::from_secs(86_400);

struct World {
    _dir: tempfile::TempDir,
    project: PathBuf,
    copies: PathBuf,
}

fn sh(at: &Path, args: &[&str]) -> String {
    Git::at(at).line(args).unwrap_or_else(|e| panic!("{args:?}: {e}"))
}

fn write(at: &Path, name: &str, text: &str) {
    let file = at.join(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn read(at: &Path, name: &str) -> String {
    std::fs::read_to_string(at.join(name)).unwrap_or_else(|_| "(not there)".into())
}

/// A project with a commit, work not committed yet, a new file, an ignored
/// one and installed packages.
fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("my site");
    std::fs::create_dir_all(&project).unwrap();
    sh(&project, &["init", "-q", "-b", "main"]);
    write(&project, ".gitignore", "node_modules/\n.env\ndist/\n");
    write(&project, "src/home.txt", "one\ntwo\nthree\nfour\nfive\nsix\nseven\n");
    write(&project, "src/theme.txt", "red\n");
    write(&project, "old.txt", "old\n");
    std::fs::write(project.join("photo.bin"), [0u8, 159, 146, 150, 255, 0]).unwrap();
    sh(&project, &["add", "-A"]);
    sh(&project, &["-c", "user.name=Sam", "-c", "user.email=sam@example.com", "commit", "-q", "-m", "first"]);
    write(&project, "src/theme.txt", "dark red\n");
    write(&project, "notes.txt", "mine, not in git yet\n");
    write(&project, ".env", "PORT=1\n");
    write(&project, "node_modules/left/index.js", "left\n");
    write(&project, "dist/out.js", "built\n");
    let copies = dir.path().join("copies of work");
    World { _dir: dir, project, copies }
}

fn what_git_sees(project: &Path) -> String {
    [sh(project, &["status", "--porcelain"]), sh(project, &["log", "--all", "--oneline"]), sh(project, &["branch", "-a"]), sh(project, &["stash", "list"]), sh(project, &["rev-parse", "HEAD"])].join("\n--\n")
}

#[test]
fn a_copy_is_the_project_as_it_is_now_and_the_project_shows_nothing_of_it() {
    let w = world();
    let status = sh(&w.project, &["status", "--porcelain"]);
    let branches = sh(&w.project, &["branch", "-a"]);
    let copy = WorkCopy::make(&w.project.join("src"), &w.copies, "a1").unwrap();
    let files = copy.files();
    assert_eq!(copy.folder(), files.join("src"));
    assert_eq!(read(&files, "src/theme.txt"), "dark red\n", "work not committed yet comes along");
    assert_eq!(read(&files, "notes.txt"), "mine, not in git yet\n");
    assert_eq!(read(&files, ".env"), "PORT=1\n");
    assert_eq!(read(&files, "node_modules/left/index.js"), "left\n");
    assert!(!files.join("dist").exists());
    // The AI sees the person's own commit, with the same things open.
    assert_eq!(sh(&files, &["rev-parse", "HEAD"]), sh(&w.project, &["rev-parse", "HEAD"]));
    assert!(sh(&files, &["status", "--porcelain", "--", "src", "notes.txt"]).contains("theme.txt"));
    assert_eq!(sh(&w.project, &["status", "--porcelain"]), status);
    assert_eq!(sh(&w.project, &["branch", "-a"]), branches);
    assert_eq!(sh(&w.project, &["log", "--oneline"]).lines().count(), 1);
    assert_eq!(copy.changes().unwrap(), vec![], "the links and the ignored files are no change");
    assert_eq!(WorkCopy::open(&w.copies.join("a1")), Some(copy));
}

#[test]
fn changes_come_in_to_the_byte_and_are_undone() {
    let w = world();
    let before = what_git_sees(&w.project);
    let copy = WorkCopy::make(&w.project, &w.copies, "a2").unwrap();
    let files = copy.files();
    write(&files, "src/search.txt", "find\nit\n");
    write(&files, "src/home.txt", "one\nTWO\nthree\nfour\nfive\nsix\nseven\n");
    std::fs::remove_file(files.join("old.txt")).unwrap();
    std::fs::write(files.join("photo.bin"), [0u8, 1, 2, 255, 254]).unwrap();
    write(&files, ".env", "PORT=2\n");

    let said: Vec<(String, Kind, Option<(u32, u32)>, bool)> = copy.changes().unwrap().into_iter().map(|c| (c.path, c.kind, c.lines, c.both)).collect();
    assert_eq!(
        said,
        vec![
            ("old.txt".into(), Kind::Deleted, Some((0, 1)), false),
            ("photo.bin".into(), Kind::Changed, None, false),
            ("src/home.txt".into(), Kind::Changed, Some((1, 1)), false),
            ("src/search.txt".into(), Kind::New, Some((2, 0)), false),
        ]
    );
    assert_eq!(what_git_sees(&w.project), before, "nothing came in yet");

    assert_eq!(copy.bring_in().unwrap(), Brought::Done { files: 4 });
    assert_eq!(read(&w.project, "src/search.txt"), "find\nit\n");
    assert!(read(&w.project, "src/home.txt").contains("TWO"));
    assert!(!w.project.join("old.txt").exists());
    assert_eq!(std::fs::read(w.project.join("photo.bin")).unwrap(), [0u8, 1, 2, 255, 254]);
    assert_eq!(read(&w.project, "src/theme.txt"), "dark red\n");
    assert_eq!(read(&w.project, ".env"), "PORT=1\n", "what git ignores never comes in");
    assert_eq!(sh(&w.project, &["log", "--oneline"]).lines().count(), 1, "nothing was committed");
    assert_eq!(copy.changes().unwrap(), vec![], "what came in is the new beginning");

    assert!(copy.can_undo(DAY));
    assert_eq!(copy.undo().unwrap(), Undone { files: 4, left: vec![] });
    assert_eq!(what_git_sees(&w.project), before);
    assert_eq!(read(&w.project, "old.txt"), "old\n");
    assert_eq!(std::fs::read(w.project.join("photo.bin")).unwrap(), [0u8, 159, 146, 150, 255, 0]);
    assert!(!copy.can_undo(DAY));
    assert_eq!(copy.changes().unwrap().len(), 4, "and can be brought in again");
}

#[test]
fn undo_leaves_what_the_person_changed_since() {
    let w = world();
    let copy = WorkCopy::make(&w.project, &w.copies, "a3").unwrap();
    write(&copy.files(), "src/home.txt", "all new\n");
    write(&copy.files(), "src/search.txt", "find\n");
    copy.bring_in().unwrap();
    write(&w.project, "src/home.txt", "all new, and mine\n");
    assert_eq!(copy.undo().unwrap(), Undone { files: 1, left: vec!["src/home.txt".into()] });
    assert_eq!(read(&w.project, "src/home.txt"), "all new, and mine\n");
    assert!(!w.project.join("src/search.txt").exists());
}

#[test]
fn changes_in_different_places_of_a_text_go_together_by_themselves() {
    let w = world();
    let copy = WorkCopy::make(&w.project, &w.copies, "a4").unwrap();
    write(&copy.files(), "src/home.txt", "one\nTWO\nthree\nfour\nfive\nsix\nseven\n");
    write(&w.project, "src/home.txt", "one\ntwo\nthree\nfour\nfive\nsix\nSEVEN\n");
    assert!(copy.changes().unwrap()[0].both);
    assert_eq!(copy.bring_in().unwrap(), Brought::Done { files: 1 });
    assert_eq!(read(&w.project, "src/home.txt"), "one\nTWO\nthree\nfour\nfive\nsix\nSEVEN\n");
    copy.undo().unwrap();
    assert_eq!(read(&w.project, "src/home.txt"), "one\ntwo\nthree\nfour\nfive\nsix\nSEVEN\n");
}

#[test]
fn a_file_changed_in_both_stops_all_of_it_until_it_is_settled() {
    let w = world();
    let copy = WorkCopy::make(&w.project, &w.copies, "a5").unwrap();
    write(&copy.files(), "src/theme.txt", "blue\n");
    write(&copy.files(), "src/search.txt", "find\n");
    std::fs::write(copy.files().join("photo.bin"), [0u8, 7]).unwrap();
    write(&w.project, "src/theme.txt", "green\n");
    std::fs::write(w.project.join("photo.bin"), [0u8, 8]).unwrap();
    let both = vec!["photo.bin".to_string(), "src/theme.txt".to_string()];
    assert_eq!(copy.bring_in().unwrap(), Brought::Both { files: both, ready: 1 });
    assert_eq!(read(&w.project, "src/theme.txt"), "green\n");
    assert!(!w.project.join("src/search.txt").exists(), "nothing was written");

    // Put together: the text is marked in the copy, the picture is asked about.
    assert_eq!(copy.put_together().unwrap(), (vec!["src/theme.txt".into()], vec!["photo.bin".into()]));
    let marked = read(&copy.files(), "src/theme.txt");
    assert!(marked.contains("green") && marked.contains("blue") && marked.contains("changed in the copy"), "{marked}");
    assert_eq!(read(&w.project, "src/theme.txt"), "green\n");
    copy.choose("photo.bin", true).unwrap();
    assert_eq!(copy.bring_in().unwrap(), Brought::Unfinished { files: vec!["src/theme.txt".into()] });
    assert_eq!(read(&w.project, "src/theme.txt"), "green\n", "both versions never come in, marked");
    write(&copy.files(), "src/theme.txt", "blue green\n");
    assert!(copy.choose("src/search.txt", true).is_err());
    assert_eq!(copy.bring_in().unwrap(), Brought::Done { files: 2 });
    assert_eq!(read(&w.project, "src/theme.txt"), "blue green\n");
    assert_eq!(std::fs::read(w.project.join("photo.bin")).unwrap(), [0u8, 8]);
}

#[test]
fn deleted_here_and_changed_there_is_a_choice() {
    let w = world();
    let copy = WorkCopy::make(&w.project, &w.copies, "a6").unwrap();
    std::fs::remove_file(copy.files().join("old.txt")).unwrap();
    write(&w.project, "old.txt", "still wanted\n");
    assert_eq!(copy.put_together().unwrap(), (vec![], vec!["old.txt".into()]));
    copy.choose("old.txt", false).unwrap();
    assert_eq!(copy.bring_in().unwrap(), Brought::Done { files: 1 });
    assert!(!w.project.join("old.txt").exists());
    copy.undo().unwrap();
    assert_eq!(read(&w.project, "old.txt"), "still wanted\n");
}

#[test]
fn the_same_change_in_both_is_no_question() {
    let w = world();
    let copy = WorkCopy::make(&w.project, &w.copies, "a7").unwrap();
    write(&copy.files(), "src/theme.txt", "blue\n");
    write(&w.project, "src/theme.txt", "blue\n");
    assert_eq!(copy.changes().unwrap(), vec![]);
    assert_eq!(copy.bring_in().unwrap(), Brought::Done { files: 0 });
}

#[test]
fn a_file_in_place_of_a_folder_comes_in_and_goes_back() {
    let w = world();
    let copy = WorkCopy::make(&w.project, &w.copies, "a8").unwrap();
    std::fs::remove_dir_all(copy.files().join("src")).unwrap();
    write(&copy.files(), "src", "one file now\n");
    assert_eq!(copy.bring_in().unwrap(), Brought::Done { files: 3 });
    assert_eq!(read(&w.project, "src"), "one file now\n");
    copy.undo().unwrap();
    assert_eq!(read(&w.project, "src/theme.txt"), "dark red\n");
    assert!(read(&w.project, "src/home.txt").starts_with("one\n"));
}

#[cfg(unix)]
#[test]
fn nothing_comes_in_when_one_file_cannot_be_written() {
    use std::os::unix::fs::PermissionsExt;
    let w = world();
    let copy = WorkCopy::make(&w.project, &w.copies, "a9").unwrap();
    write(&copy.files(), "a-first.txt", "first\n");
    write(&copy.files(), "src/home.txt", "changed\n");
    std::fs::set_permissions(w.project.join("src/home.txt"), std::fs::Permissions::from_mode(0o444)).unwrap();
    let why = copy.bring_in().unwrap_err();
    assert!(why.contains("src/home.txt") && why.contains("nothing was brought in"), "{why}");
    assert!(!w.project.join("a-first.txt").exists());
    assert!(read(&w.project, "src/home.txt").starts_with("one\n"));
    assert!(!copy.can_undo(DAY));
    assert_eq!(copy.changes().unwrap().len(), 2);
}

#[cfg(unix)]
#[test]
fn a_change_never_lands_outside_the_project() {
    let w = world();
    let outside = w.copies.with_file_name("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let copy = WorkCopy::make(&w.project, &w.copies, "b1").unwrap();
    write(&copy.files(), "dist2/x.txt", "in\n");
    // The person made a link of that name meanwhile, and git ignores it.
    std::fs::write(w.project.join(".git/info/exclude"), "/dist2\n").unwrap();
    std::os::unix::fs::symlink(&outside, w.project.join("dist2")).unwrap();
    let _ = copy.bring_in();
    assert!(!outside.join("x.txt").exists());
}

#[test]
fn discard_takes_the_copy_and_leaves_the_project_and_its_packages() {
    let w = world();
    let before = what_git_sees(&w.project);
    let copy = WorkCopy::make(&w.project, &w.copies, "b2").unwrap();
    write(&copy.files(), "src/home.txt", "gone with it\n");
    write(&copy.files(), "src/new.txt", "gone with it\n");
    copy.discard().unwrap();
    assert!(!w.copies.join("b2").exists());
    assert_eq!(read(&w.project, "node_modules/left/index.js"), "left\n");
    assert_eq!(what_git_sees(&w.project), before);
    assert_eq!(sh(&w.project, &["worktree", "list"]).lines().count(), 1);
    assert_eq!(sh(&w.project, &["for-each-ref", "refs/your-own-ai"]), "");
    assert_eq!(WorkCopy::open(&w.copies.join("b2")), None);
}

#[test]
fn a_hook_of_the_project_does_not_run() {
    let w = world();
    write(&w.project, ".git/hooks/post-checkout", "#!/bin/sh\necho ran >> \"$(git rev-parse --git-common-dir)/ran\"\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(w.project.join(".git/hooks/post-checkout"), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    WorkCopy::make(&w.project, &w.copies, "b3").unwrap();
    assert!(!w.project.join(".git/ran").exists());
}

#[test]
fn the_beginning_outlives_gits_own_cleaning() {
    let w = world();
    let copy = WorkCopy::make(&w.project, &w.copies, "b5").unwrap();
    write(&copy.files(), "src/home.txt", "changed\n");
    sh(&w.project, &["gc", "-q", "--prune=now"]);
    sh(&copy.files(), &["add", "-A", "--", "src"]);
    sh(&copy.files(), &["-c", "user.name=AI", "-c", "user.email=ai@example.com", "commit", "-q", "-m", "the AI commits in its copy"]);
    assert_eq!(copy.changes().unwrap().len(), 1, "a commit in the copy changes nothing about what comes in");
    assert_eq!(copy.bring_in().unwrap(), Brought::Done { files: 1 });
    assert_eq!(sh(&w.project, &["log", "--oneline"]).lines().count(), 1);
}

#[test]
fn where_a_copy_cannot_be_made_it_says_why() {
    let w = world();
    let plain = w.copies.with_file_name("plain");
    std::fs::create_dir_all(&plain).unwrap();
    assert_eq!(why_not(&plain), Some("This project does not use git."));
    sh(&plain, &["init", "-q"]);
    assert_eq!(why_not(&plain), Some("This project has no commit yet."));
    assert_eq!(why_not(&w.project.join("src")), None);
    std::fs::write(w.project.join(".git/MERGE_HEAD"), sh(&w.project, &["rev-parse", "HEAD"])).unwrap();
    assert_eq!(why_not(&w.project), Some("A merge or rebase is not finished in this project."));
    assert!(WorkCopy::make(&w.project, &w.copies, "b4").is_err());
    assert!(!w.copies.join("b4").exists());
}

#[test]
fn a_change_within_the_same_second_is_seen() {
    let w = world();
    // By its time and size a file will look as it was: what is left to tell
    // by is that it is as new as the index.
    sh(&w.project, &["config", "core.trustctime", "false"]);
    let copy = WorkCopy::make(&w.project, &w.copies, "a1").unwrap();
    let then = std::time::SystemTime::now() - std::time::Duration::from_secs(10);
    let at_then = |file: &Path| std::fs::File::options().write(true).open(file).unwrap().set_modified(then).unwrap();
    for (top, text) in [(copy.files(), "new\n"), (w.project.clone(), "own\n")] {
        let file = top.join("old.txt");
        at_then(&file);
        sh(&top, &["update-index", "-q", "--refresh"]);
        at_then(&top.join(sh(&top, &["rev-parse", "--git-path", "index"])));
        std::fs::write(&file, text).unwrap();
        at_then(&file);
    }
    assert!(copy.theirs().unwrap().contains_key("old.txt"), "in the project");
    assert_eq!(copy.changes().unwrap().iter().map(|c| (c.path.as_str(), c.both)).collect::<Vec<_>>(), [("old.txt", true)], "in the copy");
}

#[test]
fn what_could_not_be_put_back_is_said_kept_and_put_back_first_the_next_time() {
    let w = world();
    let copy = WorkCopy::make(&w.project, &w.copies, "c1").unwrap();
    write(&copy.files(), "src/home.txt", "from the copy\n");
    let kept = copy.place.join("before");
    write(&kept, "0", "one\n");
    // A folder stands where the file has to go: it cannot be written.
    write(&w.project, "src/other.txt/in the way.txt", "x\n");
    let why = copy.put_all_back(vec![BeforeFile { path: "src/other.txt".into(), kept: Some("0".into()), after: None }]).unwrap_err();
    assert!(why.contains("src/other.txt") && why.contains("kept in"), "{why}");
    assert!(copy.can_undo(std::time::Duration::ZERO), "a copy that owes a file is never tidied away");
    let why = copy.bring_in().unwrap_err();
    assert!(why.contains("src/other.txt"), "{why}");
    assert!(read(&w.project, "src/home.txt").starts_with("one\n"), "nothing new comes in before that");
    std::fs::remove_dir_all(w.project.join("src/other.txt")).unwrap();
    assert_eq!(copy.bring_in().unwrap(), Brought::Done { files: 1 });
    assert_eq!(read(&w.project, "src/other.txt"), "one\n");
    assert_eq!(read(&w.project, "src/home.txt"), "from the copy\n");
}

#[test]
fn any_line_left_of_two_versions_keeps_a_file_out() {
    let w = world();
    let copy = WorkCopy::make(&w.project, &w.copies, "c2").unwrap();
    write(&copy.files(), "src/theme.txt", "Title\n=======\nblue\n");
    write(&w.project, "src/theme.txt", "Title\n=======\ngreen\n");
    assert!(matches!(copy.bring_in().unwrap(), Brought::Both { .. }));
    assert_eq!(copy.put_together().unwrap().0, ["src/theme.txt"]);
    let marked = read(&copy.files(), "src/theme.txt");
    let without = |gone: &[&str]| marked.lines().filter(|l| !gone.iter().any(|g| l.starts_with(g))).map(|l| format!("{l}\n")).collect::<String>();
    for left in [without(&["<<<<<<<"]), without(&["<<<<<<<", "|||||||", ">>>>>>>"]), without(&["<<<<<<<", "======="])] {
        write(&copy.files(), "src/theme.txt", &left);
        assert!(matches!(copy.bring_in().unwrap(), Brought::Unfinished { .. }), "{left}");
    }
    // The heading's own line is the person's.
    write(&copy.files(), "src/theme.txt", "Title\n=======\ngreen and blue\n");
    assert_eq!(copy.bring_in().unwrap(), Brought::Done { files: 1 });
}

#[test]
fn a_file_deleted_in_the_project_and_changed_in_the_copy_is_said_to_be() {
    let w = world();
    let copy = WorkCopy::make(&w.project, &w.copies, "c3").unwrap();
    write(&copy.files(), "old.txt", "new words\n");
    std::fs::remove_file(w.project.join("old.txt")).unwrap();
    let change = copy.changes().unwrap().remove(0);
    assert!(change.both && change.gone && change.kind == Kind::Changed);
}
