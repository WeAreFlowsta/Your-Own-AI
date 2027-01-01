use super::*;

const FILE: &str = "# recipe-site\n\nA website for family recipes.\nIt must work on old phones.\n\n## How we write code\n\n- Use TypeScript, never plain JavaScript.\n- Keep files short:\n  - 300 lines at most\n  - one part per file\n\n  Ask when unsure.\n- Use the colors in theme.css.\n\n## Commands\n\n```sh\nnpm run dev\n\nnpm test\n```\n\n1. Build\n2. Ship\n";

fn words(text: &str) -> Vec<(String, Vec<(Kind, String)>)> {
    read_groups(text).into_iter().map(|g| (g.heading, g.pieces.into_iter().map(|p| (p.kind, p.text)).collect())).collect()
}

fn find(text: &str, has: &str) -> Piece {
    read_groups(text).into_iter().flat_map(|g| g.pieces).find(|p| p.text.contains(has)).unwrap_or_else(|| panic!("no instruction with {has:?}"))
}

fn edit(text: &str, has: &str, to: &str) -> String {
    let p = find(text, has);
    changed(text, &Change::Edit { start: p.start, end: p.end, text: to.into() }).unwrap()
}

fn delete(text: &str, has: &str) -> String {
    let p = find(text, has);
    changed(text, &Change::Delete { start: p.start, end: p.end }).unwrap()
}

fn add(text: &str, heading: &str, new: &str) -> String {
    let at = read_groups(text).into_iter().find(|g| g.heading == heading).map_or(0, |g| g.at);
    changed(text, &Change::Add { at, text: new.into() }).unwrap()
}

#[test]
fn a_file_reads_as_single_instructions_under_its_headings() {
    let got = words(FILE);
    assert_eq!(got.len(), 3);
    assert_eq!(got[0], ("recipe-site".into(), vec![(Kind::Text, "A website for family recipes.\nIt must work on old phones.".into())]));
    assert_eq!(got[1].1.len(), 3, "a nested list and its further words stay one instruction: {:?}", got[1].1);
    assert_eq!(got[1].1[1].1, "Keep files short:\n- 300 lines at most\n- one part per file\n\nAsk when unsure.");
    assert_eq!(got[2].1, vec![(Kind::Code, "npm run dev\n\nnpm test".into()), (Kind::Item, "Build".into()), (Kind::Item, "Ship".into())]);
}

#[test]
fn an_edit_writes_only_its_own_lines() {
    let out = edit(FILE, "TypeScript", "Use TypeScript.\nAlways.");
    assert_eq!(out, FILE.replace("- Use TypeScript, never plain JavaScript.", "- Use TypeScript.\n  Always."));
    assert_eq!(edit(FILE, "Build", "Build it"), FILE.replace("1. Build", "1. Build it"));
    assert_eq!(edit(FILE, "npm test", "npm run dev\n\nnpm t"), FILE.replace("npm test", "npm t"));
    assert_eq!(edit(FILE, "A website", "A site."), FILE.replace("A website for family recipes.\nIt must work on old phones.", "A site."));
}

#[test]
fn saving_an_instruction_unchanged_changes_nothing() {
    for text in [FILE.to_string(), FILE.replace('\n', "\r\n"), FILE.trim_end().to_string(), "* a\n\t* b\n* c".into(), "1)  wide\n    more\n2)  next\n".into()] {
        for p in read_groups(&text).into_iter().flat_map(|g| g.pieces) {
            assert_eq!(changed(&text, &Change::Edit { start: p.start, end: p.end, text: p.text.clone() }).unwrap(), text, "{:?}", p.text);
        }
        assert_eq!(changed(&text, &Change::Whole { text: text.replace("\r\n", "\n") }).unwrap(), text);
    }
}

#[test]
fn a_nested_instruction_reads_back_as_it_was_written() {
    let new = "Keep files short:\n- 200 lines\n\n```\n- not a point\n```\n\nAsk.";
    let out = edit(FILE, "Keep files short", new);
    assert_eq!(find(&out, "200 lines").text, new);
    assert_eq!(read_groups(&out)[1].pieces.len(), 3);
}

#[test]
fn a_fence_in_new_commands_cannot_end_the_block_early() {
    let out = edit(FILE, "npm run dev", "```\nnpm test\n```");
    assert_eq!(find(&out, "npm test").text, "```\nnpm test\n```");
    assert!(out.contains("2. Ship\n"));
}

#[test]
fn deleting_takes_its_lines_and_one_gap() {
    assert_eq!(delete(FILE, "TypeScript"), FILE.replace("- Use TypeScript, never plain JavaScript.\n", ""));
    assert_eq!(delete(FILE, "npm test"), FILE.replace("```sh\nnpm run dev\n\nnpm test\n```\n\n", ""));
    assert_eq!(delete("- one\n- two", "two"), "- one\n");
    assert_eq!(delete("Run:\n```\nmake\n```\nThen wait.\n", "make"), "Run:\n\nThen wait.\n", "two paragraphs stay two");
    assert_eq!(delete("- only\n", "only"), "");
}

#[test]
fn a_new_instruction_joins_its_group() {
    assert_eq!(add(FILE, "How we write code", "No new colors."), FILE.replace("theme.css.\n", "theme.css.\n- No new colors.\n"));
    assert_eq!(add(FILE, "Commands", "Tell people"), format!("{FILE}3. Tell people\n"));
    assert_eq!(add(FILE, "recipe-site", "Be kind"), FILE.replace("old phones.\n", "old phones.\n\n- Be kind\n"));
    assert_eq!(add("", "", "Be kind\nAlways"), "# Project instructions\n\n- Be kind\n  Always\n");
    assert_eq!(add("# A\n## B\n- x", "A", "y"), "# A\n\n- y\n\n## B\n- x", "a heading with nothing under it, and no gap after");
    assert_eq!(add("# A\n## B\n- x", "B", "y"), "# A\n## B\n- x\n- y\n", "a file with no line ending at its end");
}

#[test]
fn windows_line_endings_are_kept_and_used() {
    let win = FILE.replace('\n', "\r\n");
    assert_eq!(edit(&win, "TypeScript", "Use TypeScript.\nAlways."), edit(FILE, "TypeScript", "Use TypeScript.\nAlways.").replace('\n', "\r\n"));
    assert_eq!(add(&win, "recipe-site", "Be kind"), add(FILE, "recipe-site", "Be kind").replace('\n', "\r\n"));
    assert_eq!(delete(&win, "npm test"), delete(FILE, "npm test").replace('\n', "\r\n"));
    assert_eq!(words(&win), words(FILE));
}

#[test]
fn whole_text_leaves_the_lines_it_did_not_touch() {
    let mixed = "a\r\nb\nc\r\nd\n";
    assert_eq!(changed(mixed, &Change::Whole { text: "a\nb\nX\nd\n".into() }).unwrap(), "a\r\nb\nX\r\nd\n");
    assert_eq!(changed(mixed, &Change::Whole { text: "a\nb\nc\nd\ne".into() }).unwrap(), "a\r\nb\nc\r\nd\ne");
    assert_eq!(changed(mixed, &Change::Whole { text: String::new() }).unwrap(), "");
    assert_eq!(changed("x\nx\nx\n", &Change::Whole { text: "x\nx\n".into() }).unwrap(), "x\nx\n");
}

#[test]
fn what_is_no_instruction_is_not_listed_and_stays() {
    let text = "---\ndescription: x\nglobs: \"*\"\n---\n\nTitle\n=====\n\n***\n<!-- a note\n\nwith a gap -->\n\n| a | b |\n|---|---|\n\n#hashtag is no heading\n";
    let got = words(text);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].0, "Title");
    assert_eq!(got[0].1, vec![(Kind::Text, "<!-- a note\n\nwith a gap -->".into()), (Kind::Code, "| a | b |\n|---|---|".into()), (Kind::Text, "#hashtag is no heading".into())]);
    assert!(edit(text, "hashtag", "Words").starts_with("---\ndescription: x\nglobs: \"*\"\n---\n\nTitle\n=====\n"));
}

#[test]
fn a_place_that_is_no_instruction_is_refused() {
    assert!(changed(FILE, &Change::Edit { start: 1, end: 5, text: "x".into() }).is_err());
    assert!(changed(FILE, &Change::Delete { start: 0, end: FILE.len() }).is_err());
    assert!(changed(FILE, &Change::Add { at: 3, text: "x".into() }).is_err());
    let p = find(FILE, "Build");
    assert!(changed(FILE, &Change::Edit { start: p.start, end: p.end, text: " \n".into() }).is_err());
}

#[test]
fn letters_of_any_script_are_safe() {
    let text = "# Größe 🍲\n\n- Schreibe auf Deutsch – immer.\n- 日本語で書く\n\u{a0}\n- ok\n";
    assert_eq!(read_groups(text)[0].pieces.len(), 3);
    assert_eq!(edit(text, "日本語", "日本語 🍜"), text.replace("日本語で書く", "日本語 🍜"));
    assert_eq!(words("\u{feff}# A\n- x\n")[0].0, "A");
}

fn put(at: &Path, text: &str) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, text).unwrap();
}

fn names(i: &Instructions) -> Vec<(&str, bool, bool)> {
    i.files.iter().map(|f| (f.name.as_str(), f.main, f.editable)).collect()
}

#[test]
fn every_file_the_ai_is_given_is_listed_the_main_one_first() {
    let dir = tempfile::tempdir().unwrap();
    let (home, top) = (dir.path().join("home"), dir.path().join("home/work/site"));
    std::fs::create_dir_all(top.join(".git")).unwrap();
    put(&top.join("CLAUDE.md"), "- a\n");
    put(&top.join("app/AGENTS.md"), "- a\n- b\n");
    put(&top.join(".cursor/rules/style.md"), "- a\n");
    put(&home.join("work/AGENTS.md"), "- above the project, never given\n");
    put(&home.join(".claude/CLAUDE.md"), "- mine\n");
    let got = load(&top.join("app"), Some(&home), None).unwrap();
    assert_eq!(names(&got), vec![("app/AGENTS.md", true, true), ("CLAUDE.md", false, true), (".cursor/rules/style.md", false, true), ("~/.claude/CLAUDE.md", false, false)]);
    assert_eq!((got.open.name.as_str(), got.open.count), ("app/AGENTS.md", 2));
    let other = load(&top, Some(&home), None).unwrap();
    assert_eq!(other.open.name, "CLAUDE.md", "with no AGENTS.md a CLAUDE.md is the one");
    let mine = got.files[3].path.clone();
    assert_eq!(load(&top, Some(&home), Some(&mine)).unwrap().open.groups[0].pieces[0].text, "mine");
    assert!(save(&top, Some(&home), &mine, &fingerprint(b"- mine\n"), &Change::Whole { text: "x".into() }).is_err(), "a file for all projects is read only here");
    assert!(load(&top, Some(&home), Some(&slashes(&home.join("work/AGENTS.md")))).is_err(), "no other file can be asked for");
}

#[test]
fn a_save_writes_the_file_and_undo_puts_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("AGENTS.md");
    put(&file, FILE);
    let open = load(dir.path(), None, None).unwrap().open;
    let p = find(FILE, "TypeScript");
    let done = save(dir.path(), None, &open.path, &open.fingerprint, &Change::Delete { start: p.start, end: p.end }).unwrap();
    assert!(done.saved && !std::fs::read_to_string(&file).unwrap().contains("TypeScript"));
    let back = save(dir.path(), None, &open.path, &done.now.open.fingerprint, &Change::Whole { text: done.before }).unwrap();
    assert!(back.saved);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), FILE);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "nothing is left beside it");
}

#[test]
fn a_file_that_changed_since_is_never_written_over() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("AGENTS.md");
    put(&file, "- one\n");
    let open = load(dir.path(), None, None).unwrap().open;
    put(&file, "- one\n- from a pull\n");
    let out = save(dir.path(), None, &open.path, &open.fingerprint, &Change::Whole { text: "- mine\n".into() }).unwrap();
    assert!(!out.saved);
    assert_eq!(out.now.open.count, 2, "the newer text is what the person now sees");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "- one\n- from a pull\n");
}

#[test]
fn a_first_instruction_makes_the_file_and_never_over_one_that_appeared() {
    let dir = tempfile::tempdir().unwrap();
    let open = load(dir.path(), None, None).unwrap().open;
    assert!(open.fingerprint.is_empty() && open.groups.is_empty());
    let add = Change::Add { at: 0, text: "Be kind".into() };
    assert!(save(dir.path(), None, &open.path, "", &add).unwrap().saved);
    assert!(!save(dir.path(), None, &open.path, "", &add).unwrap().saved, "it is there now, and was not when the page was read");
    assert_eq!(std::fs::read_to_string(dir.path().join("AGENTS.md")).unwrap(), "# Project instructions\n\n- Be kind\n");
}

#[test]
fn text_that_cannot_be_opened_says_so() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("AGENTS.md"), [0xff, 0xfe, 0x00]).unwrap();
    assert!(load(dir.path(), None, None).unwrap_err().contains("plain text"));
    assert!(load(&dir.path().join("gone"), None, None).is_err());
}

#[test]
fn a_file_git_ignores_is_marked() {
    let Some(git) = crate::mcp::which_sync("git") else { return };
    let dir = tempfile::tempdir().unwrap();
    assert!(crate::mcp::quiet(std::process::Command::new(git).args(["init", "-q"]).arg(dir.path())).status().unwrap().success());
    put(&dir.path().join(".gitignore"), "CLAUDE.md\n");
    put(&dir.path().join("CLAUDE.md"), "- a\n");
    put(&dir.path().join("AGENTS.md"), "- a\n");
    let got = load(dir.path(), None, None).unwrap();
    assert_eq!(got.files.iter().map(|f| f.ignored).collect::<Vec<_>>(), vec![false, true]);
}

#[cfg(unix)]
#[test]
fn links_are_one_file_and_lead_out_of_the_project_read_only() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let dir = tempfile::tempdir().unwrap();
    let top = dir.path().join("p");
    put(&top.join("AGENTS.md"), "- a\n");
    std::fs::set_permissions(top.join("AGENTS.md"), std::fs::Permissions::from_mode(0o640)).unwrap();
    symlink("AGENTS.md", top.join("CLAUDE.md")).unwrap();
    let got = load(&top, None, None).unwrap();
    assert_eq!(names(&got), vec![("AGENTS.md", true, true)], "two names, one file");
    save(&top, None, &got.open.path, &got.open.fingerprint, &Change::Whole { text: "- b\n".into() }).unwrap();
    assert!(top.join("CLAUDE.md").symlink_metadata().unwrap().file_type().is_symlink());
    assert_eq!(std::fs::metadata(top.join("AGENTS.md")).unwrap().permissions().mode() & 0o777, 0o640);
    put(&dir.path().join("shared.md"), "- team\n");
    std::fs::remove_file(top.join("AGENTS.md")).unwrap();
    symlink("../shared.md", top.join("AGENTS.md")).unwrap();
    let out = load(&top, None, None).unwrap();
    assert_eq!(names(&out), vec![("AGENTS.md", true, false)]);
    assert!(save(&top, None, &out.open.path, &out.open.fingerprint, &Change::Whole { text: "x".into() }).is_err());
}

#[test]
fn a_mark_with_no_words_is_not_an_instruction() {
    let groups = read_groups("- one\n- \n- two\n");
    assert_eq!(groups[0].pieces.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["one", "two"]);
}

#[test]
fn a_rule_kept_elsewhere_goes_under_rules_and_never_under_another_matter() {
    let add = |t: &str, w: &str| with_rule(t, w).unwrap();
    assert_eq!(add("", "Be kind.").unwrap(), "# Project instructions\n\n- Be kind.\n");
    assert_eq!(add("# Project instructions\n\n- Be kind.\n", "Be brief.").unwrap(), "# Project instructions\n\n- Be kind.\n- Be brief.\n");
    assert_eq!(add("# Site\n\nAbout.\n\n## Commands\n\n- make\n", "Be kind.").unwrap(), "# Site\n\nAbout.\n\n## Commands\n\n- make\n\n## Rules\n\n- Be kind.\n");
    assert_eq!(add("# A\n\n## How to work here\n\n* one\n\n## Notes\n\ntext", "two").unwrap(), "# A\n\n## How to work here\n\n* one\n* two\n\n## Notes\n\ntext");
    assert_eq!(add("# A\r\n\r\nText", "two").unwrap(), "# A\r\n\r\nText\r\n\r\n## Rules\r\n\r\n- two\r\n");
}

#[test]
fn a_rule_the_file_has_already_is_not_written_twice() {
    assert_eq!(with_rule("- Use  TypeScript\n", "use typescript.").unwrap(), None);
}

#[test]
fn a_rule_is_never_lost_inside_an_open_code_block() {
    assert!(with_rule("# A\n\n```\nmake\n", "Be kind.").is_err());
}

#[test]
fn a_rule_is_added_and_taken_back_leaving_the_folder_as_it_was() {
    let d = std::env::temp_dir().join(format!("yoai-rule-{}", rand::random::<u64>()));
    std::fs::create_dir_all(&d).unwrap();
    let file = d.join("AGENTS.md");
    let back = |r: &RuleAdded| RuleBack { path: r.path.clone(), before: r.before.clone(), made: r.made, fingerprint: r.fingerprint.clone() };
    // No file before: Undo leaves none.
    let first = add_rule(&d, None, "Be kind.").unwrap().unwrap();
    assert!(first.added && first.made && file.exists());
    assert!(take_rule_back(&d, None, &back(&first)).unwrap() && !file.exists());
    // A file of the person's: back to the same bytes.
    std::fs::write(&file, "# Mine\r\n\r\ntext").unwrap();
    let second = add_rule(&d, None, "Be kind.").unwrap().unwrap();
    assert!(!second.made && std::fs::read_to_string(&file).unwrap().contains("- Be kind."));
    assert!(take_rule_back(&d, None, &back(&second)).unwrap());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "# Mine\r\n\r\ntext");
    // Changed in between: Undo writes nothing.
    let third = add_rule(&d, None, "Be kind.").unwrap().unwrap();
    std::fs::write(&file, "another program's").unwrap();
    assert!(!take_rule_back(&d, None, &back(&third)).unwrap());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "another program's");
    assert!(add_rule(&d.join("not-here"), None, "x").unwrap().is_none(), "no folder here: the rule stays in memory");
    let _ = std::fs::remove_dir_all(&d);
}
