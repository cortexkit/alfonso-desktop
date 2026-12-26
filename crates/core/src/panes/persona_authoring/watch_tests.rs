//! Rules for lists pushed by `persona.list_watch` into the list pages show and
//! into open persona editors, replayed from the recorded watch samples and
//! from made-up lists for versions a watch report needs to tell apart.

use serde_json::{Value, json};

use super::*;
use crate::panes::catalog::Chip;
use crate::panes::persona_editor::shown_private;
use crate::wire::persona_authoring::private::{
    KeptVersion, decode_list_snapshot, list_params, list_reply, read_reply,
};
use crate::wire::{Op, SnapshotEvent, read_snapshot};

const ALPHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BRAVO: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const CHARLIE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

fn watch_fixture(name: &str) -> Value {
    let text = match name {
        "snapshot" => {
            fixture!("app-read-watch-v1/persona.list_watch-snapshot.json")
        }
        "hint" => fixture!("app-read-watch-v1/persona.list_watch-hint.json"),
        "refused" => {
            fixture!("app-read-watch-v1/persona.list_watch-refused.json")
        }
        other => panic!("{other}"),
    };
    serde_json::from_str(text).unwrap()
}

fn snapshot_of(notice: &Value) -> (PersonaList, String) {
    let bytes = serde_json::to_vec(notice).unwrap();
    match read_snapshot(Op::CorePersonaListWatch, &bytes, decode_list_snapshot).unwrap() {
        SnapshotEvent::Versioned(op, list, _, digest) => {
            assert_eq!(op, Op::CorePersonaListWatch);
            (list, digest)
        }
        _ => panic!("snapshot frame must decode as Versioned"),
    }
}

fn hint_digest(notice: &Value) -> String {
    let bytes = serde_json::to_vec(notice).unwrap();
    match read_snapshot(Op::CorePersonaListWatch, &bytes, decode_list_snapshot).unwrap() {
        SnapshotEvent::Hint(op, digest) => {
            assert_eq!(op, Op::CorePersonaListWatch);
            digest
        }
        _ => panic!("hint frame must decode as Hint"),
    }
}

fn digest(text: &str) -> crate::wire::persona_authoring::Digest {
    crate::wire::persona_authoring::Digest::parse(text).unwrap()
}

fn slot(name: &str, at: &str) -> SlotReference {
    SlotReference {
        slug: crate::wire::persona_authoring::Slug::parse(name).unwrap(),
        digest: digest(at),
    }
}

fn computer() -> ComputerId {
    ComputerId::new("this-computer")
}

fn row(name: &str, at: &str, version: u64, latest: bool) -> Value {
    let local = format!("local:persona-{name}");
    json!({
        "created_at_ms": 0, "updated_at_ms": 0, "description": "A persona.",
        "digest": at, "id": local, "name": local, "latest": latest,
        "lineage": format!("lineage-{name}"), "extends": null, "forked_from": null,
        "selectable": true, "selector": {"package": local, "version": at},
        "slot": format!("{local}@{at}"), "source": {"digest": at, "kind": "local"},
        "title": name, "version": version,
    })
}

fn renewed_row(name: &str, at: &str, version: u64, latest: bool) -> Value {
    let mut row = row(name, at, version, latest);
    row["renewed"] = json!(true);
    row
}

fn listed(rows: &[Value]) -> PersonaList {
    let bytes = serde_json::to_vec(&json!({"result": {"personas": rows}})).unwrap();
    list_reply(Ok(&bytes)).unwrap()
}

fn read_of(name: &str, at: &str, version: u64, latest: bool) -> KeptVersion {
    let body = serde_json::to_vec(&json!({"result": {
        "body": {
            "capabilities": [], "flows": [], "options": [],
            "prompt": "prompt.md", "skills": [],
        },
        "created_at_ms": 0, "digest": at, "edited_from": null, "extends": null,
        "forked_from": null, "latest": latest, "lineage": format!("lineage-{name}"),
        "message_tool_snapshot": {}, "name": format!("local:persona-{name}"),
        "prompt": format!("Read prompt of {name} v{version}.\n"),
        "requires": {"packages": {}}, "summary": "A persona.",
        "title": name, "updated_at_ms": 0, "version": version,
    }}))
    .unwrap();
    read_reply(&digest(at), Ok(&body)).unwrap()
}

/// An editor opened on `name`'s version `at` over generation 1, with its list
/// and read landed and `prompt` typed over what the read gave.
fn typing_on(
    owner: &WriteOwner,
    token: u64,
    list: PersonaList,
    read: KeptVersion,
    prompt: &str,
) -> Opening {
    let mut opening = Opening::new(OpeningToken(token), computer(), 1);
    opening.select(Some(read.base().slot().clone()));
    let lt = opening.issue_list(owner);
    assert_eq!(opening.list_landed(&lt, Ok(list)), Landed::Installed);
    let rt = opening.issue_read(owner).unwrap();
    assert_eq!(opening.read_landed(&rt, Ok(read)), Landed::Installed);
    assert!(opening.edit(|text| text.prompt = prompt.to_owned()));
    opening
}

fn key(text: &str) -> crate::wire::persona_authoring::private::RequestKey {
    crate::wire::persona_authoring::private::RequestKey::new(text).unwrap()
}

// --- Recorded samples ------------------------------------------------------

#[test]
fn recorded_snapshots_replay_and_an_equal_frame_writes_nothing() {
    let fixture = watch_fixture("snapshot");
    assert_eq!(fixture["request"]["method"], "persona.list_watch");
    assert_eq!(fixture["request"]["params"], list_params());

    let (first_list, first_digest) = snapshot_of(&fixture["snapshot"]);
    // The frame's body is byte for byte what the mirrored read answered.
    let read_body = serde_json::to_vec(&json!({"result": fixture["read"]})).unwrap();
    assert_eq!(&first_list, &list_reply(Ok(&read_body)).unwrap());

    let mut watch = ListWatch::default();
    assert!(watch.wants(true, true));
    let first = watch.snapshot(first_list.clone(), &first_digest, None);
    assert!(first.changed);
    assert_eq!(first.list.as_ref(), Some(&first_list));
    let shown = shown_private(first.list.as_ref().unwrap(), Chip::Personas, "");
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].slot().slug.as_str(), "trail-guide");

    // An equal snapshot on a list pages already show writes nothing.
    let equal = watch.snapshot(first_list.clone(), &first_digest, Some(&first_list));
    assert!(!equal.changed);
    assert!(
        equal.list.is_some(),
        "bookkeeping still sees the current frame"
    );

    let (next_list, next_digest) = snapshot_of(&fixture["changed"]);
    let changed = watch.snapshot(next_list.clone(), &next_digest, Some(&first_list));
    assert!(changed.changed);
    let shown = shown_private(changed.list.as_ref().unwrap(), Chip::Personas, "");
    assert_eq!(shown.len(), 2, "open page now lists both personas");
    assert!(
        shown
            .iter()
            .any(|row| row.slot().slug.as_str() == "ridge-guide")
    );

    // The mirrored read of the second state agrees with the snapshot.
    let changed_read = serde_json::to_vec(&json!({"result": fixture["changedRead"]})).unwrap();
    assert_eq!(&next_list, &list_reply(Ok(&changed_read)).unwrap());
}

#[test]
fn recorded_hints_replay_to_one_read_with_one_catch_up() {
    let fixture = watch_fixture("hint");
    assert_eq!(fixture["request"]["params"], list_params());
    let d1 = hint_digest(&fixture["hint"]);
    let d2 = hint_digest(&fixture["changedHint"]);
    assert_ne!(d1, d2);

    let mut watch = ListWatch::default();
    let first = watch.hint(&d1);
    let Some((t1, _)) = first.read else {
        panic!("first hint must ask for a read")
    };
    assert!(watch.hint_reading());
    // More hints while that read is out start none of their own.
    assert!(watch.hint(&d2).read.is_none());
    assert!(watch.hint(&d2).read.is_none());
    assert!(watch.hint_reading(), "still only the one read");

    let a = listed(&[row("one", ALPHA, 1, true)]);
    let b = listed(&[row("two", BRAVO, 1, true)]);
    let landed = watch.hint_landed(t1, &d1, Ok(a.clone()), None);
    assert_eq!(landed.list.as_ref(), Some(&a));
    assert!(landed.changed);
    let Some((t2, _)) = landed.read else {
        panic!("a newer hint digest during the read gets one follow-up read")
    };
    // A stale answer for the superseded read is ignored.
    assert!(
        watch
            .hint_landed(t1, &d1, Ok(b.clone()), None)
            .list
            .is_none()
    );
    let done = watch.hint_landed(t2, &d2, Ok(b.clone()), landed.list.as_ref());
    assert!(done.read.is_none(), "nothing left to catch up on");
    assert_eq!(done.list.as_ref(), Some(&b));

    // A hint for a digest the watch already applied starts no read.
    assert!(watch.hint(&d2).read.is_none());
}

#[test]
fn recorded_refusal_is_a_failure_and_down_keeps_the_list_and_retry() {
    let fixture = watch_fixture("refused");
    let error = crate::wire::persona_authoring::private::list_reply(Err(
        &subc_client_rs::CallError::Module(
            serde_json::from_value(fixture["error"].clone()).unwrap(),
        ),
    ));
    assert!(error.is_err());

    let mut watch = ListWatch::default();
    let list = listed(&[row("one", ALPHA, 1, true)]);
    watch.snapshot(list, "d1", None);
    // A refused or failed stream end is reported by the driver as watch down;
    // the rules keep the held list and keep wanting the watch (the driver
    // reopens after its pause).
    let down = watch.watch_down();
    assert!(down.list.is_none() && !down.changed);
    assert!(watch.wants(true, true));
}

// --- ListWatch rules --------------------------------------------------------

#[test]
fn an_older_module_stops_the_watch_until_a_new_link_and_shows_no_error() {
    let mut watch = ListWatch::default();
    let list = listed(&[row("one", ALPHA, 1, true)]);
    watch.snapshot(list.clone(), "d1", None);

    let refused = watch.watch_unsupported();
    assert!(watch.unsupported());
    assert!(
        refused.list.is_none() && !refused.changed,
        "nothing written on screen"
    );
    assert!(!watch.wants(true, true), "no loop of tries on this link");
    // Stream stops or clean ends meanwhile don't re-enable it.
    watch.watch_stopped();
    assert!(!watch.wants(true, true));
    assert!(!watch.wants(false, true));

    // A new link tries the watch afresh.
    watch.relink();
    assert!(!watch.unsupported());
    assert!(watch.wants(true, true));
}

#[test]
fn a_hint_for_held_digest_or_snapshot_arrival_starts_no_second_read() {
    let mut watch = ListWatch::default();
    let list = listed(&[row("one", ALPHA, 1, true)]);
    watch.snapshot(list.clone(), "same", None);
    assert!(
        watch.hint("same").read.is_none(),
        "already held digest skipped"
    );

    let (t, _) = watch.hint("other").read.unwrap();
    assert!(watch.hint_reading());
    // Snapshot arrives before the hint read's answer: read is let go.
    let other = listed(&[row("two", BRAVO, 1, true)]);
    let snap = watch.snapshot(other.clone(), "other", Some(&list));
    assert!(snap.changed && snap.stop_hint_read);
    assert!(!watch.hint_reading());
    assert!(
        watch
            .hint_landed(t, "other", Ok(other.clone()), Some(&other))
            .list
            .is_none(),
        "late hint answer dropped after snapshot"
    );
}

#[test]
fn renewal_after_a_base_update_reaches_the_page_list_and_edit_basis() {
    let v3 = row("meal-planner", ALPHA, 3, true);
    let v3_old = {
        let mut row = row("meal-planner", ALPHA, 3, false);
        row["extends"] = json!("@fixture/persona-assistant");
        row
    };
    let before = listed(&[v3]);
    let mut after_rows = vec![v3_old, renewed_row("meal-planner", BRAVO, 4, true)];
    // The renewed version also names the same base lineage and update; give
    // the row the base it builds on so list rows name a catalog base.
    after_rows[1]["extends"] = json!("@fixture/persona-assistant");
    let after = listed(&after_rows);
    assert!(after.is_complete() && after.rows().len() == 2);

    let mut watch = ListWatch::default();
    let first = watch.snapshot(before.clone(), "d3", None);
    let shown_before = shown_private(first.list.as_ref().unwrap(), Chip::Personas, "");
    assert_eq!(shown_before.len(), 1);
    assert_eq!(shown_before[0].version(), 3);

    // A frame from the watch arrives on its own: the page's list now has v4.
    let second = watch.snapshot(after.clone(), "d4", first.list.as_ref());
    assert!(second.changed);
    let shown_after = shown_private(second.list.as_ref().unwrap(), Chip::Personas, "");
    assert_eq!(shown_after.len(), 1);
    assert_eq!(shown_after[0].version(), 4);
    assert!(shown_after[0].is_renewed());

    // An editor that was already editing v3 stays on v3's text and loaded
    // version, and its edit now replaces the service's v4.
    let owner = WriteOwner::new();
    let mut opening = typing_on(
        &owner,
        5,
        before,
        read_of("meal-planner", ALPHA, 3, true),
        "Typed\n",
    );
    assert!(opening.list_from_watch(&owner, after));
    let eligible = opening.may_edit(&owner).unwrap();
    assert_eq!(eligible.version(), 3);
    assert_eq!(eligible.replaces(), 4);
    assert_eq!(opening.text().unwrap().prompt, "Typed\n");
}

// --- Openings from a watch list --------------------------------------------

#[test]
fn a_frame_while_typing_keeps_text_selection_revision_and_basis() {
    let owner = WriteOwner::new();
    let before = listed(&[row("sorter", ALPHA, 1, true)]);
    let mut opening = typing_on(
        &owner,
        11,
        before,
        read_of("sorter", ALPHA, 1, true),
        "Mine\n",
    );
    let text = opening.text().unwrap().clone();
    let loaded = opening.loaded().unwrap().clone();
    let selected = opening.selection().unwrap().clone();
    let revision = opening.revision();

    let after = listed(&[
        row("sorter", ALPHA, 1, true),
        row("other", CHARLIE, 1, true),
    ]);
    assert!(opening.list_from_watch(&owner, after.clone()));
    assert_eq!(opening.text(), Some(&text));
    assert_eq!(opening.loaded(), Some(&loaded));
    assert_eq!(opening.selection(), Some(&selected));
    assert_eq!(opening.revision(), revision);
    let eligible = opening.may_edit(&owner).unwrap();
    assert_eq!((eligible.version(), eligible.replaces()), (1, 1));

    // Same list again: writes nothing.
    assert!(!opening.list_from_watch(&owner, after));
}

#[test]
fn an_equal_frame_keeps_an_open_review_valid_but_a_changed_one_retires_it() {
    // Equal list: the reservation the person reviewed still releases, and
    // sends exactly the write that was reviewed.
    let mut owner = WriteOwner::new();
    let before = listed(&[row("sorter", ALPHA, 1, true)]);
    let mut opening = typing_on(
        &owner,
        21,
        before.clone(),
        read_of("sorter", ALPHA, 1, true),
        "Typed\n",
    );
    let reservation = opening.reserve_edit(&owner, key("equal-keep")).unwrap();
    assert!(!opening.list_from_watch(&owner, before.clone()));
    assert!(opening.holds(&owner, &reservation).is_ok());
    let dispatch = opening.release(&mut owner, &reservation).unwrap();
    assert_eq!(dispatch.write().params()["digest"], json!(ALPHA));
    assert_eq!(dispatch.write().params()["prompt"], json!("Typed\n"));

    // Changed list (another persona saved): a held review's reservation no
    // longer releases, nothing is sent and its key is unspent.
    let mut owner = WriteOwner::new();
    let mut opening = typing_on(
        &owner,
        22,
        before.clone(),
        read_of("sorter", ALPHA, 1, true),
        "Typed\n",
    );
    let reservation = opening.reserve_edit(&owner, key("changed-drop")).unwrap();
    let after = listed(&[
        row("sorter", ALPHA, 1, true),
        row("other", CHARLIE, 1, true),
    ]);
    assert!(opening.list_from_watch(&owner, after));
    assert_eq!(
        opening.holds(&owner, &reservation),
        Err(NotReserved::Changed)
    );
    assert_eq!(
        opening.release(&mut owner, &reservation),
        Err(NotReserved::Changed)
    );
    assert!(owner.is_free(&computer()));
    assert!(!owner.is_spent(&key("changed-drop")));
}

#[test]
fn a_version_saved_by_someone_else_blocks_the_press_and_keeps_text() {
    let before = listed(&[
        row("sorter", ALPHA, 1, false),
        row("sorter", BRAVO, 2, true),
    ]);
    let newer = listed(&[
        row("sorter", ALPHA, 1, false),
        row("sorter", BRAVO, 2, false),
        row("sorter", CHARLIE, 3, true),
    ]);

    for reserve_first in [false, true] {
        let mut owner = WriteOwner::new();
        let mut opening = typing_on(
            &owner,
            31,
            before.clone(),
            read_of("sorter", BRAVO, 2, true),
            "Draft in progress\n",
        );
        let reservation =
            reserve_first.then(|| opening.reserve_edit(&owner, key("stale-edit")).unwrap());

        assert!(opening.list_from_watch(&owner, newer.clone()));
        assert_eq!(opening.text().unwrap().prompt, "Draft in progress\n");
        assert_eq!(opening.selection(), Some(&slot("sorter", BRAVO)));
        assert_eq!(opening.loaded().unwrap().version(), 2);
        assert_eq!(opening.may_edit(&owner), Err(NotEligible::NotLatest));
        assert_eq!(
            opening.reserve_edit(&owner, key("fresh-edit")),
            Err(NotReserved::NotEligible(NotEligible::NotLatest))
        );
        assert!(!owner.is_spent(&key("fresh-edit")));
        if let Some(reservation) = reservation {
            assert!(opening.release(&mut owner, &reservation).is_err());
            assert!(owner.is_free(&computer()));
            assert!(!owner.is_spent(&key("stale-edit")));
        }
    }
}

#[test]
fn a_persona_deleted_elsewhere_blocks_the_press_and_keeps_text() {
    let before = listed(&[
        row("sorter", ALPHA, 1, false),
        row("sorter", BRAVO, 2, true),
        row("other", CHARLIE, 1, true),
    ]);
    let deleted = listed(&[row("other", CHARLIE, 1, true)]);

    for reserve_first in [false, true] {
        let mut owner = WriteOwner::new();
        let mut opening = typing_on(
            &owner,
            41,
            before.clone(),
            read_of("sorter", BRAVO, 2, true),
            "Still mine\n",
        );
        let reservation =
            reserve_first.then(|| opening.reserve_edit(&owner, key("delete-edit")).unwrap());

        assert!(opening.list_from_watch(&owner, deleted.clone()));
        assert_eq!(opening.text().unwrap().prompt, "Still mine\n");
        assert_eq!(opening.selection(), Some(&slot("sorter", BRAVO)));
        assert_eq!(opening.may_edit(&owner), Err(NotEligible::NotSelectable));
        assert_eq!(
            opening.may_fork_private(&owner, &slot("sorter", BRAVO)),
            Err(NotEligible::NotSelectable)
        );
        assert_eq!(
            opening.reserve_edit(&owner, key("after-delete")),
            Err(NotReserved::NotEligible(NotEligible::NotSelectable))
        );
        assert!(!owner.is_spent(&key("after-delete")));
        if let Some(reservation) = reservation {
            assert!(opening.release(&mut owner, &reservation).is_err());
            assert!(owner.is_free(&computer()));
            assert!(!owner.is_spent(&key("delete-edit")));
        }
    }
}

/// An unreadable row in a pushed list makes it incomplete: pages keep the rows
/// that read, but the editor authorizes no edit from that incomplete list.
#[test]
fn an_incomplete_watch_list_stops_authorizing_edits() {
    let owner = WriteOwner::new();
    let before = listed(&[row("sorter", ALPHA, 1, true)]);
    let mut opening = typing_on(
        &owner,
        51,
        before,
        read_of("sorter", ALPHA, 1, true),
        "Text\n",
    );
    let incomplete = listed(&[row("sorter", ALPHA, 1, true), json!(["bad"])]);
    assert!(!incomplete.is_complete());
    assert!(opening.list_from_watch(&owner, incomplete));
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NoList));
    assert_eq!(opening.text().unwrap().prompt, "Text\n");
}

/// A write epoch moving (another write dispatched or settled on this computer)
/// isn't undone by a watch list taken before that epoch: list authority needs
/// a list asked under the current epoch.
#[test]
fn watch_lists_carry_the_current_write_epoch() {
    let mut owner = WriteOwner::new();
    let before = listed(&[row("sorter", ALPHA, 1, true)]);
    let mut opening = typing_on(
        &owner,
        61,
        before,
        read_of("sorter", ALPHA, 1, true),
        "Text\n",
    );
    owner.write_dispatched(&computer());
    assert_eq!(opening.may_edit(&owner), Err(NotEligible::NoList));
    // A list pushed after the write started carries the new epoch; text is
    // still what the person typed, and the read basis check still applies.
    assert!(opening.list_from_watch(&owner, listed(&[row("sorter", ALPHA, 1, true)])));
    assert_eq!(opening.text().unwrap().prompt, "Text\n");
}
