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
    assert!(copy.theirs(&[]).unwrap().contains_key("old.txt"), "in the project");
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
    let why = copy.put_all_back(Before { base: copy.base().unwrap(), files: vec![BeforeFile { path: "src/other.txt".into(), kept: Some("0".into()), print: None }] }).unwrap_err();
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

/// A copy whose "Bring changes in" stopped after `written` files: the
/// computer went off.
fn stopped_halfway(w: &World, id: &str, written: usize) -> WorkCopy {
    let copy = WorkCopy::make(&w.project, &w.copies, id).unwrap();
    write(&copy.files(), "a-new.txt", "new\n");
    write(&copy.files(), "src/home.txt", "from the copy\n");
    write(&copy.files(), "src/theme.txt", "blue\n");
    let work: BTreeMap<String, (Option<Entry>, Option<Entry>)> = copy.work().unwrap().into_iter().map(|(p, was, now)| (p, (was, now))).collect();
    let wanted: Vec<Wanted> = work.iter().map(|(p, e)| (p.as_str(), e)).collect();
    copy.keep_first(&wanted).unwrap();
    for (path, _) in wanted.iter().take(written) {
        put_whole(&copy.files().join(path), None, &w.project.join(path), None).unwrap();
    }
    write(&w.project, &format!("src/{PART}"), "half a fi");
    copy
}

#[test]
fn what_a_crash_left_half_done_is_put_back_by_whatever_comes_next() {
    for (n, next) in ["bring in", "undo", "discard"].into_iter().enumerate() {
        for written in 0..=3 {
            let w = world();
            let before = what_git_sees(&w.project);
            let copy = stopped_halfway(&w, &format!("d{n}{written}"), written);
            assert!(copy.can_undo(std::time::Duration::ZERO), "never tidied away like this");
            match next {
                "bring in" => {
                    assert_eq!(copy.bring_in().unwrap(), Brought::Done { files: 3 });
                    assert_eq!(read(&w.project, "src/theme.txt"), "blue\n");
                    assert_eq!(copy.undo().unwrap(), Undone { files: 3, left: vec![] });
                }
                "undo" => assert!(copy.undo().is_err(), "nothing came in, so nothing is undone"),
                _ => copy.discard().unwrap(),
            }
            assert_eq!(what_git_sees(&w.project), before, "{next} after {written}");
            assert_eq!(read(&w.project, "src/theme.txt"), "dark red\n");
            assert!(read(&w.project, "src/home.txt").starts_with("one\n"));
            assert!(!w.project.join("src").join(PART).exists());
        }
    }
}

#[test]
fn what_the_person_did_after_a_crash_stays() {
    let w = world();
    let copy = stopped_halfway(&w, "d4", 3);
    write(&w.project, "src/theme.txt", "my own since\n");
    std::fs::remove_file(w.project.join("src/home.txt")).unwrap();
    copy.discard().unwrap();
    assert_eq!(read(&w.project, "src/theme.txt"), "my own since\n");
    assert!(!w.project.join("src/home.txt").exists());
    assert!(!w.project.join("a-new.txt").exists());
}

#[test]
fn nothing_is_written_when_your_own_version_cannot_be_kept_first() {
    let w = world();
    let copy = WorkCopy::make(&w.project, &w.copies, "d5").unwrap();
    write(&copy.files(), "a-new.txt", "new\n");
    write(&copy.files(), "src/home.txt", "changed\n");
    // Something that cannot be taken away stands where it would be kept.
    write(&copy.place, "before-new", "in the way\n");
    let why = copy.bring_in().unwrap_err();
    assert!(why.contains("kept safe first") && why.contains("nothing was brought in"), "{why}");
    assert!(!w.project.join("a-new.txt").exists());
    assert!(read(&w.project, "src/home.txt").starts_with("one\n"));
}

#[test]
fn your_own_version_of_an_ignored_or_set_aside_file_is_seen() {
    let w = world();
    let copy = WorkCopy::make(&w.project, &w.copies, "d6").unwrap();
    write(&copy.files(), "local.conf", "the AI's\n");
    write(&copy.files(), "src/theme.txt", "blue\n");
    write(&copy.files(), "old.txt", "new words\n");
    // Here git ignores the first, and takes the others for unchanged.
    std::fs::write(w.project.join(".git/info/exclude"), "local.conf\n").unwrap();
    write(&w.project, "local.conf", "mine, with a password\n");
    sh(&w.project, &["update-index", "--skip-worktree", "src/theme.txt"]);
    write(&w.project, "src/theme.txt", "green\n");
    sh(&w.project, &["update-index", "--assume-unchanged", "old.txt"]);
    write(&w.project, "old.txt", "my words\n");
    // The exclude file is shared with the copy, where the AI's own is hidden too.
    std::fs::write(w.project.join(".git/info/exclude"), "").unwrap();
    let work = copy.work().unwrap().len();
    assert_eq!(work, 3);
    write(&w.project, ".gitignore", "node_modules/\n.env\ndist/\nlocal.conf\n");
    let Brought::Both { files, .. } = copy.bring_in().unwrap() else { panic!("it came in over the person's own") };
    assert_eq!(files, ["local.conf", "old.txt", "src/theme.txt"]);
    assert_eq!(read(&w.project, "local.conf"), "mine, with a password\n");
    assert_eq!(read(&w.project, "src/theme.txt"), "green\n");
    assert!(sh(&w.project, &["ls-files", "-v"]).contains("S src/theme.txt"), "what the person told git stays");
}

#[test]
fn a_file_the_copy_ignores_now_is_not_deleted_in_the_project() {
    let w = world();
    let copy = WorkCopy::make(&w.project, &w.copies, "d7").unwrap();
    write(&copy.files(), ".gitignore", "node_modules/\n.env\ndist/\nnotes.txt\n");
    write(&copy.files(), "extra.txt", "x\n");
    assert_eq!(copy.bring_in().unwrap(), Brought::Done { files: 2 });
    assert_eq!(read(&w.project, "notes.txt"), "mine, not in git yet\n");
}

#[test]
fn a_file_keeps_the_line_endings_it_has_in_the_project() {
    let w = world();
    write(&w.project, ".gitattributes", "*.txt text=auto eol=lf\n");
    write(&w.project, "src/win.txt", "one\r\ntwo\r\nthree\r\nfour\r\nfive\r\n");
    let copy = WorkCopy::make(&w.project, &w.copies, "d8").unwrap();
    assert_eq!(read(&copy.files(), "src/win.txt"), "one\ntwo\nthree\nfour\nfive\n", "git gives the copy the other kind");
    write(&copy.files(), "src/win.txt", "ONE\ntwo\nthree\nfour\nfive\n");
    assert_eq!(copy.bring_in().unwrap(), Brought::Done { files: 1 });
    assert_eq!(read(&w.project, "src/win.txt"), "ONE\r\ntwo\r\nthree\r\nfour\r\nfive\r\n");
    // Changed in both: only the lines that were changed differ.
    write(&copy.files(), "src/win.txt", "ONE\ntwo\nthree\nfour\nFIVE\n");
    write(&w.project, "src/win.txt", "one again\r\ntwo\r\nthree\r\nfour\r\nfive\r\n");
    assert_eq!(copy.bring_in().unwrap(), Brought::Done { files: 1 });
    assert_eq!(read(&w.project, "src/win.txt"), "one again\r\ntwo\r\nthree\r\nfour\r\nFIVE\r\n");
    assert_eq!(copy.undo().unwrap(), Undone { files: 1, left: vec![] });
    assert_eq!(read(&w.project, "src/win.txt"), "one again\r\ntwo\r\nthree\r\nfour\r\nfive\r\n");
}

#[cfg(unix)]
#[test]
fn who_may_run_a_file_comes_in_and_goes_back_and_the_persons_own_stays() {
    use std::os::unix::fs::PermissionsExt;
    let w = world();
    let mode = |at: &Path, name: &str| at.join(name).metadata().unwrap().permissions().mode() & 0o777;
    let set = |at: &Path, name: &str, mode: u32| std::fs::set_permissions(at.join(name), std::fs::Permissions::from_mode(mode)).unwrap();
    set(&w.project, "notes.txt", 0o600);
    let copy = WorkCopy::make(&w.project, &w.copies, "d9").unwrap();
    write(&copy.files(), "notes.txt", "private still\n");
    set(&copy.files(), "old.txt", 0o755);
    write(&copy.files(), "src/home.txt", "one\nTWO\nthree\nfour\nfive\nsix\nseven\n");
    // The person makes this one a program meanwhile, and changes it too.
    write(&w.project, "src/home.txt", "one\ntwo\nthree\nfour\nfive\nsix\nSEVEN\n");
    set(&w.project, "src/home.txt", 0o755);
    let was = mode(&w.project, "old.txt");
    assert_eq!(copy.bring_in().unwrap(), Brought::Done { files: 3 });
    assert_eq!(mode(&w.project, "notes.txt"), 0o600, "nobody else may read it now either");
    assert_eq!(mode(&w.project, "old.txt") & 0o100, 0o100);
    assert_eq!(mode(&w.project, "src/home.txt"), 0o755);
    copy.undo().unwrap();
    assert_eq!(mode(&w.project, "old.txt"), was);
    assert_eq!(mode(&w.project, "src/home.txt"), 0o755);
}

#[test]
fn what_git_ignores_in_the_copy_is_named() {
    let w = world();
    let copy = WorkCopy::make(&w.project, &w.copies, "e1").unwrap();
    assert_eq!(copy.stays_behind().unwrap(), Vec::<String>::new(), "what came along is no news");
    write(&copy.files(), ".env", "PORT=2\n");
    write(&copy.files(), "dist/out.js", "built\n");
    write(&copy.files(), ".gitignore", "node_modules/\n.env\ndist/\nuploads/\n*.key\n*.log\n");
    write(&copy.files(), "uploads/logo.svg", "drawn\n");
    write(&copy.files(), "site.key", "made\n");
    write(&copy.files(), "run.log", "said\n");
    let mut said = copy.stays_behind().unwrap();
    said.sort();
    assert_eq!(said, [".env", "site.key", "uploads/"]);
}

#[test]
fn a_project_with_another_inside_or_only_a_part_of_it_gets_no_copy() {
    let w = world();
    let other = w.project.join("tool");
    write(&other, "x.txt", "x\n");
    sh(&other, &["init", "-q"]);
    sh(&other, &["add", "-A"]);
    sh(&other, &["-c", "user.name=Sam", "-c", "user.email=sam@example.com", "commit", "-q", "-m", "its own"]);
    assert_eq!(why_not(&w.project), Some("This project has other git projects inside it."));
    std::fs::remove_dir_all(&other).unwrap();
    assert_eq!(why_not(&w.project), None);
    // Deeper, in a folder that is all new.
    write(&w.project, "new/deep/x.txt", "x\n");
    sh(&w.project.join("new/deep"), &["init", "-q"]);
    sh(&w.project.join("new/deep"), &["add", "-A"]);
    sh(&w.project.join("new/deep"), &["-c", "user.name=Sam", "-c", "user.email=sam@example.com", "commit", "-q", "-m", "its own"]);
    assert!(WorkCopy::make(&w.project, &w.copies, "e2").is_err());
    std::fs::remove_dir_all(w.project.join("new")).unwrap();
    sh(&w.project, &["config", "core.sparseCheckout", "true"]);
    assert_eq!(why_not(&w.project), Some("Only a part of this project is in its folder."));
}

#[test]
fn a_copy_goes_without_taking_git_s_note_of_another_worktree() {
    let w = world();
    let away = w.copies.with_file_name("on a drive");
    sh(&w.project, &["worktree", "add", "-q", "--detach", away.to_str().unwrap()]);
    std::fs::rename(&away, w.copies.with_file_name("not connected now")).unwrap();
    let copy = WorkCopy::make(&w.project, &w.copies, "e3").unwrap();
    // git does not take it away itself when its folder is gone.
    std::fs::remove_dir_all(copy.files()).unwrap();
    copy.discard().unwrap();
    std::fs::rename(w.copies.with_file_name("not connected now"), &away).unwrap();
    assert_eq!(sh(&w.project, &["worktree", "list"]).lines().count(), 2);
    assert!(Git::at(&away).run(&["status"]).is_ok());
}

#[test]
fn a_copy_can_go_when_its_project_is_gone() {
    let w = world();
    let copy = stopped_halfway(&w, "e4", 1);
    std::fs::remove_dir_all(&w.project).unwrap();
    copy.discard().unwrap();
    assert!(!w.copies.join("e4").exists());
}
