use super::*;
use crate::commands_holochain::test_entry;
use serde_json::json;

const SAGE: &str = "uhSage";

fn conv(hash: &str) -> Conv {
    Conv { hash: hash.into(), agent_key: SAGE.into(), ai_id: SAGE.into(), ai_name: "Sage".into(), project: "git:1".into() }
}

fn record(files: Value) -> Value {
    json!({ "v": 1, "person": "me", "ai": SAGE, "ai_name": "Sage", "start": true, "complete": true, "files": files, "instructions": [] })
}

fn turn(reply: &str, at: i64, record: Option<Value>) -> Row {
    Row::Turn(Box::new(Turn { reply: reply.into(), seq: at as u32, at, model: "m".into(), model_hash: None, asked: "Do it".into(), record, edits: vec![], folder: None, steps: vec![] }))
}

fn file(path: &str, was: Option<&str>, now: Option<&str>) -> Value {
    json!({ "path": path, "was": was, "now": now, "how": "edited", "lines": [2, 1] })
}

fn brought(at: i64, copy: &str, files: &[(&str, &str)], undone: bool) -> Row {
    let files = files.iter().map(|(p, n)| (p.to_string(), Some(n.to_string()))).collect();
    Row::Note(Note { about: "r".into(), at, review: None, brought: Some(Brought { copy: copy.into(), files, undone }), undone: false })
}

fn undo(about: &str, at: i64) -> Row {
    Row::Note(Note { about: about.into(), at, review: None, brought: None, undone: true })
}

/// Path, state, and each change's reply with whether it was undone.
fn short(all: &[FileHistory]) -> Vec<(String, State, Vec<(String, bool)>)> {
    all.iter().map(|f| (f.path.clone(), f.state, f.changes.iter().map(|c| (c.reply.clone(), c.undone)).collect())).collect()
}

fn row(path: &str, state: State, changes: &[(&str, bool)]) -> (String, State, Vec<(String, bool)>) {
    (path.into(), state, changes.iter().map(|(r, u)| (r.to_string(), *u)).collect())
}

#[test]
fn each_file_says_how_it_stands_against_its_last_change() {
    let all = [
        (conv("c1"), vec![
            turn("r1", 1, Some(record(json!([file("same.txt", Some("a"), Some("b")), file("since.txt", None, Some("x")), file("old.jpg", Some("p"), None), file("back.txt", Some("1"), Some("2"))])))),
            turn("r2", 2, Some(record(json!([file("same.txt", Some("b"), Some("c")), file("taken.txt", Some("t"), Some("u")), file("left.txt", None, Some("l"))])))),
            undo("r1", 3),
        ]),
    ];
    let here = |p: &str| match p { "same.txt" => Some("c".to_string()), "since.txt" => Some("y".into()), "back.txt" => Some("1".into()), _ => None };
    let got = histories(&all, Some("me"), "/p", here);
    assert_eq!(short(&got), [
        row("left.txt", State::Gone, &[("r2", false)]),
        row("same.txt", State::Same, &[("r2", false), ("r1", false)]),
        row("taken.txt", State::Gone, &[("r2", false)]),
        row("back.txt", State::Undone, &[("r1", true)]),
        row("old.jpg", State::Deleted, &[("r1", false)]),
        row("since.txt", State::Since, &[("r1", false)]),
    ], "the file changed last is first");
    assert!(got.iter().flat_map(|f| &f.changes).all(|c| c.mine && !c.from_before && c.ai_name == "Sage"));
}

#[test]
fn a_change_that_was_undone_before_the_next_one_says_so() {
    let all = [(conv("c"), vec![
        turn("r1", 1, Some(record(json!([file("a", Some("1"), Some("2"))])))),
        undo("r1", 2),
        turn("r2", 2, Some(record(json!([file("a", Some("1"), Some("3"))])))),
    ])];
    assert_eq!(short(&histories(&all, None, "/p", |_| Some("3".into()))), [row("a", State::Same, &[("r2", false), ("r1", true)])]);
    // The same by hand: nobody pressed Undo, so it is not said.
    let by_hand = [(conv("c"), vec![turn("r1", 1, Some(record(json!([file("a", None, Some("2"))]))))])];
    assert_eq!(short(&histories(&by_hand, None, "/p", |_| None)), [row("a", State::Gone, &[("r1", false)])]);
    // How the file was before the turn is not known: nothing is said of it.
    let mut unknown = record(json!([file("a", None, Some("2"))]));
    unknown["start"] = false.into();
    assert_eq!(short(&histories(&[(conv("c"), vec![turn("r1", 1, Some(unknown))])], None, "/p", |_| None)), [row("a", State::Gone, &[("r1", false)])]);
}

#[test]
fn what_was_done_in_a_copy_is_listed_once_it_is_in_the_project() {
    let in_copy = |now: &str| {
        let mut r = record(json!([file("a", Some("1"), Some(now))]));
        r["copy"] = "k1".into();
        r
    };
    let state = |rows: Vec<Row>, here: &str| short(&histories(&[(conv("c"), rows)], None, "/p", |_| Some(here.to_string())));
    let (t1, t2) = (turn("r1", 1, Some(in_copy("2"))), turn("r2", 5, Some(in_copy("3"))));
    assert!(state(vec![t1.clone()], "1").is_empty(), "still in the copy");
    assert!(state(vec![t1.clone(), brought(2, "other", &[("a", "2")], false)], "1").is_empty(), "another copy's");
    assert!(state(vec![t1.clone(), brought(2, "k1", &[("b", "2")], false)], "1").is_empty(), "the file was put back before it was brought in");
    // Put together with the person's own change: compared with what came in.
    assert_eq!(state(vec![t1.clone(), brought(2, "k1", &[("a", "2m")], false)], "2m"), [row("a", State::Same, &[("r1", false)])]);
    assert_eq!(state(vec![t1.clone(), brought(2, "k1", &[("a", "2")], false)], "9"), [row("a", State::Since, &[("r1", false)])]);
    // Undoing takes back what came in last, and that alone.
    assert!(state(vec![t1.clone(), brought(2, "k1", &[("a", "2")], false), brought(3, "k1", &[], true)], "1").is_empty());
    // Undoing left this one in: the person had changed it since.
    assert_eq!(state(vec![t1.clone(), brought(2, "k1", &[("a", "2")], false), brought(3, "k1", &[("a", "")], true)], "9"), [row("a", State::Since, &[("r1", false)])]);
    let both = vec![t1, brought(2, "k1", &[("a", "2")], false), t2, brought(6, "k1", &[("a", "3")], false), brought(7, "k1", &[], true)];
    assert_eq!(state(both, "2"), [row("a", State::Same, &[("r1", false)])]);
}

#[test]
fn turns_from_before_there_were_records_are_known_from_their_steps() {
    let mut e = test_entry("r0", 4, 40);
    e.role = "assistant".into();
    e.folder_path = Some("/home/me/site".into());
    e.agent_log = Some(json!({ "surface": "project", "items": [
        { "id": "1", "type": "action", "action": { "label": "Editing", "kind": "edit", "status": "completed", "diff": { "path": "/home/me/site/src/a.ts", "added": 3, "removed": 1 } } },
        { "id": "2", "type": "action", "action": { "label": "Editing", "kind": "edit", "status": "completed", "diff": { "path": "src/a.ts", "added": 1, "removed": 0 } } },
        { "id": "3", "type": "action", "action": { "label": "Editing", "kind": "edit", "status": "failed", "locations": ["/home/me/site/no.ts"] } },
        { "id": "4", "type": "thought", "text": "hm" },
        { "id": "5", "type": "action", "action": { "label": "Running", "kind": "execute", "status": "completed", "detail": "x".repeat(900) } },
    ] }));
    let t = turn_of(&e, "Fix it").expect("it edited a file");
    assert_eq!((t.asked.as_str(), t.steps.len(), t.steps[3]["action"]["detail"].as_str().map(str::len)), ("Fix it", 4, Some(DETAIL_AT_MOST + 2)));
    let got = histories(&[(conv("c"), vec![Row::Turn(Box::new(t))])], Some("me"), "/work/site", |_| Some("z".into()));
    assert_eq!(short(&got), [row("src/a.ts", State::Unknown, &[("r0", false)])]);
    assert!(got[0].changes[0].from_before && got[0].changes[0].lines == Some((4, 1)) && got[0].changes[0].ai_name == "Sage");

    // A turn of an AI's tools in chat, and one that changed nothing.
    e.agent_log.as_mut().unwrap()["surface"] = "tools".into();
    assert!(turn_of(&e, "").is_none());
    e.agent_log = Some(json!({ "surface": "project", "items": [], "changes": record(json!([])) }));
    assert!(turn_of(&e, "").is_none());
    // A newer version's record is never dropped.
    e.agent_log = Some(json!({ "surface": "project", "items": [], "changes": { "v": 2, "files": [file("a", None, Some("1"))] } }));
    let newer = histories(&[(conv("c"), vec![Row::Turn(Box::new(turn_of(&e, "").unwrap()))])], None, "/p", |_| None);
    assert!(newer[0].changes[0].newer);
}

#[test]
fn paths_start_from_the_projects_top_on_every_system() {
    assert_eq!(from_top(r"C:\work\site\src\a.ts", &["C:/work/site", ""]), "src/a.ts");
    assert_eq!(from_top("/home/me/site/src/a.ts", &["/elsewhere", "/home/me/site/"]), "src/a.ts");
    assert_eq!(from_top("/home/me/site-two/a.ts", &["/home/me/site"]), "/home/me/site-two/a.ts");
    assert_eq!(from_top("./src/a.ts", &["/p"]), "src/a.ts");
}

#[test]
fn what_is_kept_reads_back_sealed_and_a_first_stretch_replaces_it() {
    let key = [7u8; 32];
    let mut cache = Connection::open_in_memory().unwrap();
    cache.execute_batch(TABLES).unwrap();
    let c = conv("c");
    let k = keyed(&key, "c");
    let mut asked = String::new();
    let reply = |hash: &str, seq: u32| {
        let mut e = test_entry(hash, seq, i64::from(seq) * 10);
        e.role = "assistant".into();
        e.content = "Done".into();
        e.agent_log = Some(json!({ "surface": "project", "items": [], "changes": record(json!([file("a", None, Some(hash))])) }));
        e
    };
    let question = |seq: u32, text: &str| {
        let mut e = test_entry(&format!("q{seq}"), seq, i64::from(seq) * 10);
        e.content = text.into();
        e
    };
    let at = |after: i64, whole: bool, seen: i64| Place { after: Some(after), whole, touched: 0, seen };
    // The question on one page, its reply on the next.
    let p = keep_stretch(&mut cache, &key, &c, &mut [reply("r1", 2), question(1, "First"), question(3, "Second")], vec![], &mut asked, true, at(30, false, 9)).unwrap();
    assert_eq!(p.seen, 3, "counted from the start");
    keep_stretch(&mut cache, &key, &c, &mut [reply("r2", 4)], vec![brought(50, "k", &[], false)], &mut asked, false, at(40, true, p.seen)).unwrap();
    assert_eq!(place_of(&cache, &k), Some(at(40, true, 4)));
    let asked_of = |cache: &Connection| {
        let mut all: Vec<_> = rows_of(cache, &key, &k).unwrap().into_iter().filter_map(|r| if let Row::Turn(t) = r { Some((t.reply, t.asked)) } else { None }).collect();
        all.sort();
        all
    };
    assert_eq!(asked_of(&cache), [("r1".to_string(), "First".to_string()), ("r2".into(), "Second".into())]);
    assert_eq!(convs_in(&cache, &key).unwrap(), [(k.clone(), c.clone())]);
    let raw: Vec<u8> = cache.query_row("SELECT blob_enc FROM change_rows LIMIT 1", [], |r| r.get(0)).unwrap();
    assert!(!String::from_utf8_lossy(&raw).contains("First"));
    keep_stretch(&mut cache, &key, &c, &mut [reply("r3", 2)], vec![], &mut String::new(), true, at(20, true, 0)).unwrap();
    assert_eq!(asked_of(&cache).len(), 1, "the first stretch replaces what was held");
    drop_conv(&cache, &k);
    assert!(place_of(&cache, &k).is_none() && rows_of(&cache, &key, &k).unwrap().is_empty());
}
