//! A computer that was removed from the backup and left restore points: where
//! it stands and what is said of it, and what can still be done with it, from
//! the keyboard alone.

use alfonso_core::wire::backup as wire;
use alfonso_desktop::test_support::{names, tree};

use super::*;

/// The page over engram's recorded account with a computer that was removed,
/// whose one restore point the list has after this computer's.
fn left(engram: &Engram) -> Runtime<App> {
    engram.computers("computers-removed-computer");
    let read = |name: &str| -> Value { serde_json::from_slice(&scenes::v5_reply(name)).unwrap() };
    let computers = read("computers-removed-computer");
    let mut points = read("restore-points");
    let mut theirs = read("restore-points-removed-computer")["result"]["items"][0].clone();
    theirs["computer"] = computers["result"]["items"][1]["computer"].clone();
    let items = points["result"]["items"].as_array_mut().unwrap();
    // engram lists by computer, and the other one's id can come first.
    items.insert(0, theirs);
    *engram.point_reply.lock().unwrap() = Some(points);
    let mut rt = live(engram);
    until(&mut rt, |rt| shows(rt, "Removed \u{b7} 1 restore point"));
    rt
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 4);
}

/// Where the row stands that a screen reader is told `words` of. The marks
/// that keep a name's own direction are left out of what it is told.
fn row_of(rt: &Runtime<App>, words: &str) -> f32 {
    let plain = |label: String| label.replace(['\u{2066}', '\u{2069}'], "");
    let mut elements = rt.elements().into_iter().filter(|e| !e.exiting);
    let row = elements.find(|e| e.label.clone().map(plain).as_deref() == Some(words));
    row.unwrap_or_else(|| panic!("no {words:?} in {:#?}", names::said(rt)))
        .rect[1]
}

/// What a screen reader is told of every heading.
fn headings(node: &Value, found: &mut Vec<String>) {
    if node["role"]
        .as_str()
        .is_some_and(|role| role.eq_ignore_ascii_case("heading"))
    {
        found.push(spoken(node));
    }
    for child in tree::children(node) {
        headings(child, found);
    }
}

fn spoken(node: &Value) -> String {
    let own = tree::name(node).to_owned();
    if !own.is_empty() {
        return own;
    }
    let inside: Vec<_> = tree::children(node).map(spoken).collect();
    inside.join(" ").trim().to_owned()
}

#[test]
fn backup_a_removed_computer_is_asked_for_and_offers_nothing_of_a_member() {
    let engram = Engram::default();
    let rt = left(&engram);
    assert_eq!(
        engram.sent(Op::BackupComputers),
        [json!({"includeRemoved": true})]
    );
    // Its row is spoken whole and stands after this computer's.
    let row = row_of(&rt, "Example peer. Removed \u{b7} 1 restore point");
    let here = "Example computer, this computer. Last backup today at 08:00 \u{b7} 1 restore point";
    assert!(row_of(&rt, here) < row);
    // The row has no button, and no press of its own.
    for id in [
        "button:finish-removal",
        "button:setup-other",
        "row:setup-other",
    ] {
        assert_eq!(boxed(&rt, id), None, "{id}");
    }
    // Its restore points are counted once, after this computer's.
    assert!(shows(
        &rt,
        "2 kept \u{b7} the newest 7 of each computer stay, older ones 7 days"
    ));
    let mut said = Vec::new();
    headings(&rt.accessibility_json(), &mut said);
    let at = |start: &str| said.iter().position(|heading| heading.starts_with(start));
    let theirs = at("Example peer").unwrap_or_else(|| panic!("{said:?}"));
    assert_eq!(said[theirs], "Example peer Removed");
    assert!(at("Example computer").unwrap() < theirs, "{said:?}");
}

#[test]
fn backup_a_removed_computers_point_opens_with_the_keys_to_restore_and_delete_alone() {
    let engram = Engram::default();
    let mut rt = left(&engram);
    // The first row is this computer's; the next one is the removed one's.
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| boxed(rt, "opened").is_some());
    let opened = own(&rt.state, FIRST).open.clone().unwrap();
    assert_eq!(
        (opened.computer.starts_with('3'), opened.generation),
        (true, 5)
    );
    until(&mut rt, |rt| boxed(rt, "button:delete").is_some());
    assert_eq!(boxed(&rt, "button:export"), None);
    let pane = pane(&rt);
    let mut stops = Vec::new();
    loop {
        key(&mut rt, Key::Tab);
        let at = keyboard_at(&rt).unwrap();
        if at == pane_key(pane) || stops.contains(&at) {
            break;
        }
        stops.push(at);
    }
    let of_the_point = [format!("backup-{pane}-back"), boxes::delete_key(pane)];
    assert!(
        stops.windows(2).any(|pair| pair == of_the_point.as_slice()),
        "{stops:?}"
    );
    // Delete… reads engram's preview, which says that nothing is left then.
    engram.answer(Ok(scenes::v5_reply("delete-preview-removed-computer")));
    while keyboard_at(&rt).as_deref() != Some(&boxes::delete_key(pane)) {
        key(&mut rt, Key::Tab);
    }
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| boxed(rt, "delete-box").is_some());
    let sent = engram.sent(Op::BackupDeleteRestorePoints);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["computer"], opened.computer);
    assert!(shows(
        &rt,
        "This is the last restore point of Example peer. Once it\u{2019}s deleted, nothing of Example peer is left in your backups, and you can\u{2019}t restore anything from it."
    ));
}

/// Restore… stands on each part it holds, as for any other computer.
#[test]
fn backup_a_removed_computers_parts_are_restored_from_the_dialog() {
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| scenes::removed(s, true));
    until(&mut rt, |rt| boxed(rt, "button:restore:0").is_some());
    assert!(shows(&rt, "Removed \u{b7} 6 restore points"));
    let pane = pane(&rt);
    rt.update(move |_, tx| tx.focus(pane_key(pane), false));
    settle(&mut rt, 2);
    key(&mut rt, Key::Text("r".into()));
    until(&mut rt, |rt| boxed(rt, "button:restore").is_some());
    assert!(shows(
        &rt,
        "From today 08:00 \u{b7} Example peer \u{b7} 96 KB"
    ));
}

/// One that is still paired, and whose backup can be turned on again, has that
/// on a row of its own. The row of what it left never offers it.
#[test]
fn backup_a_removed_computer_that_is_paired_is_turned_on_from_another_row() {
    use alfonso_core::panes::backup::attempt::Standing;
    use alfonso_core::panes::backup::setup::Setup;
    use alfonso_desktop::source::backup::Peer;
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        scenes::removed(s, false);
        let listed = s.data.backup.computers.iter_mut().flatten();
        listed.last().unwrap().machine = Some("their-machine".into());
        let off = Peer {
            machine: Some("their-machine".into()),
            name: "Example peer".into(),
            reachable: true,
            standing: Standing::seeded(Setup::default(), false),
        };
        s.data.backup.peers.insert("their-fingerprint".into(), off);
    });
    let rows = super::super::setup::computer_rows(&rt.state);
    let shape: Vec<_> = rows
        .iter()
        .map(|(row, other)| (row.line.as_str(), other.is_some()))
        .collect();
    assert_eq!(
        shape[1..],
        [
            ("Removed \u{b7} 6 restore points", false),
            ("Backup is off", true),
        ]
    );
}

/// The page over a removed computer whose point holds the last copy of some files.
fn held(engram: &Engram) -> Runtime<App> {
    let mut rt = left(engram);
    let mut points = engram.point_reply.lock().unwrap().clone().unwrap();
    let recorded: Value = serde_json::from_slice(&scenes::v5_reply(
        "restore-points-removed-computer-last-copies",
    ))
    .unwrap();
    let mut held = recorded["result"]["items"][0].clone();
    // Keep the computer and generation of the surrounding recorded account.
    held["computer"] = points["result"]["items"][0]["computer"].clone();
    held["generation"] = points["result"]["items"][0]["generation"].clone();
    points["result"]["items"][0] = held;
    *engram.point_reply.lock().unwrap() = Some(points);
    rt.update(|s, _| {
        let mut overview = s.data.backup.overview.clone().unwrap();
        overview.used_bytes = Some(overview.used_bytes.unwrap_or_default() + 1);
        deliver_for_test(s, Event::Overview(overview));
    });
    until(&mut rt, |rt| boxed(rt, "button:older").is_none());
    rt
}

/// The deletions sent, their previews and the deletions proper.
fn deletions(engram: &Engram, preview: bool) -> Vec<Value> {
    let sent = engram.sent(Op::BackupDeleteRestorePoints);
    let of = |params: &Value| params["dryRun"] == json!(preview);
    sent.into_iter().filter(of).collect()
}

#[test]
fn backup_the_last_points_of_a_removed_computer_go_only_together() {
    let engram = Engram::default();
    let mut rt = held(&engram);
    // Nothing of it can go alone, and all of it can.
    assert!(boxed(&rt, "button:all").is_some());
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| boxed(rt, "opened").is_some());
    let longer = "It holds the only copy of some files. It goes only together with all others of Example peer.";
    until(&mut rt, |rt| shows(rt, longer));
    assert_eq!(boxed(&rt, "button:delete"), None);
    key(&mut rt, Key::Escape);
    until(&mut rt, |rt| boxed(rt, "points").is_some());

    // From the keyboard: its box reads the preview of every point until now.
    let pane = pane(&rt);
    let theirs = rt.state.data.backup.computers.as_ref().unwrap()[1]
        .computer
        .clone();
    let all = boxes::all_key(pane, &theirs);
    for _ in 0..6 {
        if keyboard_at(&rt).as_ref() == Some(&all) {
            break;
        }
        key(&mut rt, Key::Tab);
    }
    assert_eq!(keyboard_at(&rt), Some(all.clone()));
    engram.answer(Ok(scenes::v5_reply("delete-preview-removed-computer")));
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| boxed(rt, "all-box").is_some());
    assert_shows(
        &rt,
        &[
            "Delete all restore points of Example peer?",
            "Deletes 1 restore point, all that is left of Example peer.",
            "Nothing of Example peer is left in your backups afterwards.",
            "Delete 1 restore point",
        ],
    );
    assert_eq!(rect_of(&rt, &boxes::spans_key(pane)), None);
    let previews = deletions(&engram, true);
    assert_eq!(previews.len(), 1);
    assert_eq!(previews[0]["computer"], theirs);
    assert_eq!(previews[0]["olderThan"], json!(scenes::NOW));
    // Cancel gives the keyboard back to the button that opened it.
    key(&mut rt, Key::Escape);
    until(&mut rt, |rt| boxed(rt, "all-box").is_none());
    assert_eq!(keyboard_at(&rt), Some(all));

    engram.answer(Ok(scenes::v5_reply("delete-preview-removed-computer")));
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| boxed(rt, "button:older-confirm").is_some());
    take_authorized();
    engram.answer(Ok(scenes::v5_reply("delete-committed")));
    rt.update(|s, _| gate_later(s, 1.));
    let at = boxed(&rt, "button:older-confirm").unwrap();
    rt.frame(1.);
    click(&mut rt, at);
    until(&mut rt, |rt| boxed(rt, "all-box").is_none());
    let sent = deletions(&engram, false);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["olderThan"], json!(scenes::NOW));
    let deletion = wire::Deletion {
        computer: theirs,
        selector: wire::Selector::OlderThan(scenes::NOW),
    };
    let digest = sent[0]["viewDigest"].as_str().unwrap();
    assert_eq!(take_authorized(), [deletion.operation(digest)]);
}

/// A computer in the account has neither that button nor the longer sentence
/// for the same reason, and nor has this computer's own old entry.
#[test]
fn backup_only_a_removed_computer_offers_to_delete_all() {
    for old_entry in [false, true] {
        let mut rt = window_of((1400., 900.));
        rt.update(move |s, _| {
            scenes::removed_held(s);
            let listed = s.data.backup.computers.as_mut().unwrap();
            listed[1].removed = old_entry;
            if old_entry {
                listed[1].replaced_by = Some(listed[0].computer.clone());
            }
        });
        let short = "It holds the only copy of some files.";
        until(&mut rt, |rt| shows(rt, short));
        rt.update(|s, tx| {
            super::super::back(s, tx.window_key());
        });
        until(&mut rt, |rt| boxed(rt, "points").is_some());
        assert!(boxed(&rt, "button:older").is_some(), "{old_entry}");
        assert_eq!(boxed(&rt, "button:all"), None, "{old_entry}");
        let goes = "Old entry of this computer, goes away by itself";
        assert_eq!(shows(&rt, goes), old_entry);
        // The old entry is no second computer of this one's name, which would
        // have both carry their ids.
        assert!(shows(&rt, "Example computer"), "{old_entry}");
        assert_eq!(shows(&rt, "Example peer"), !old_entry);
    }
}
