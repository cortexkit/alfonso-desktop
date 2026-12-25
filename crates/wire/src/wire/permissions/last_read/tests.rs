//! Lists made up from the recorded list whose `plexus` can't be reached, for
//! the cases the recordings (`recorded_tests`) don't hold.

use serde_json::{Value, json};

use super::super::*;

/// When the made-up lists say the module was last read.
const READ_AT: i64 = 1_797_962_400_000;

fn recorded() -> Value {
    let list: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/permissions-v1/list-all-unreachable.json"
    ))
    .unwrap();
    list["reply"].clone()
}

/// The recorded list, in which `cerebellum` answered with its five rows.
fn answered() -> Inventory {
    read(&recorded()).0
}

/// The recorded list with `cerebellum` out of reach too, its entry giving
/// `last_read` when there is one.
fn away(last_read: Option<Value>) -> Value {
    let mut list = recorded();
    list["version"] = "away".into();
    list["modules"][0] = json!({"module": "cerebellum", "status": "unreachable"});
    if let Some(last_read) = last_read {
        list["modules"][0]["last_read"] = last_read;
    }
    list
}

/// `cerebellum`'s five recorded rows as its last read.
fn kept() -> Value {
    json!({"read_at_ms": READ_AT, "grants": recorded()["modules"][0]["grants"]})
}

fn read(reply: &Value) -> (Inventory, Vec<String>) {
    match super::super::inventory(reply).unwrap() {
        (InventoryRead::Full(inventory), lines) => (inventory, lines),
        (other, _) => panic!("not a whole list: {other:?}"),
    }
}

fn land(held: &mut Permissions, reply: &Value) {
    held.begin_read();
    held.apply_read(super::super::inventory(reply));
}

fn ids<'a>(rows: impl IntoIterator<Item = &'a Grant>) -> Vec<&'a str> {
    rows.into_iter().map(|row| row.id.as_str()).collect()
}

/// A module out of reach keeps its rows on the page, apart from the rows
/// the modules gave now.
#[test]
fn an_unreachable_modules_last_rows_are_shown_and_are_no_part_of_the_grants() {
    let (inventory, lines) = read(&away(Some(kept())));
    assert_eq!(lines, Vec::<String>::new());
    assert!(inventory.grants.is_empty(), "no module gave a row now");
    assert_eq!(
        inventory.missing,
        read(&away(None)).0.missing,
        "the module still counts as one that couldn't be read"
    );
    let kept = inventory.last_read_of("cerebellum").unwrap();
    assert_eq!(kept.read_at_ms, READ_AT);
    assert_eq!(kept.grants, answered().grants, "read as any row is");
    assert!(inventory.last_read_of("plexus").is_none());
    assert_eq!(
        ids(inventory.shown()),
        ["grt_01", "grt_02", "grt_03", "grt_04", "grt_05"]
    );
    assert!(!inventory.has_unique_grant_id("cerebellum", "grt_01"));
}

/// Two modules last read at different times each keep their own time, and
/// their rows stand where the list names them, among those that answered.
#[test]
fn two_modules_out_of_reach_keep_their_own_times_and_places() {
    let row = |module: &str, id: &str| {
        let mut row = recorded()["modules"][0]["grants"][0].clone();
        row["module"] = module.into();
        row["id"] = id.into();
        row
    };
    let answered = |module: &str| {
        json!({"module": module, "status": "ok",
            "grants": [row(module, &format!("{module}-1")), row(module, &format!("{module}-2"))]})
    };
    let away = |module: &str, at: i64| {
        json!({"module": module, "status": "unreachable", "last_read":
            {"read_at_ms": at, "grants": [row(module, &format!("{module}-1"))]}})
    };
    let list = json!({"version": "v", "modules": [
        away("a", READ_AT), answered("b"), away("c", READ_AT + 60_000),
        {"module": "d", "status": "unreachable"}, answered("e"),
    ]});
    let (mut inventory, _) = read(&list);
    assert_eq!(
        ids(inventory.shown()),
        ["a-1", "b-1", "b-2", "c-1", "e-1", "e-2"]
    );
    assert_eq!(ids(&inventory.grants), ["b-1", "b-2", "e-1", "e-2"]);
    let at = |module| inventory.last_read_of(module).map(|kept| kept.read_at_ms);
    assert_eq!(
        (at("a"), at("b"), at("c"), at("d")),
        (Some(READ_AT), None, Some(READ_AT + 60_000), None)
    );
    inventory.grants.clear();
    assert_eq!(ids(inventory.shown()), ["a-1", "c-1"]);
}

/// A row that can't be read is left out with a line, as in the ordinary
/// list. A last read that can't be read as a whole, or of which no row can,
/// is as good as none: it is never one that held no permissions.
#[test]
fn an_unreadable_row_is_left_out_and_an_unreadable_last_read_counts_as_none() {
    let mut some = kept();
    some["grants"][1].as_object_mut().unwrap().remove("id");
    some["grants"][3]["module"] = "plexus".into();
    let (inventory, lines) = read(&away(Some(some)));
    assert_eq!(ids(inventory.shown()), ["grt_01", "grt_03", "grt_05"]);
    assert_eq!(lines.len(), 2, "{lines:?}");

    let mut nothing = kept();
    for row in nothing["grants"].as_array_mut().unwrap() {
        row.as_object_mut().unwrap().remove("id");
    }
    let whole = [
        nothing,
        Value::Null,
        json!([]),
        json!({"grants": []}),
        json!({"read_at_ms": READ_AT}),
        json!({"read_at_ms": "yesterday", "grants": []}),
        json!({"read_at_ms": 0, "grants": []}),
        json!({"read_at_ms": i64::MAX, "grants": []}),
        json!({"read_at_ms": READ_AT, "grants": {}}),
    ];
    for last_read in whole {
        let (inventory, lines) = read(&away(Some(last_read.clone())));
        assert_eq!(
            inventory,
            read(&away(None)).0,
            "{last_read} reads as no last read"
        );
        assert!(!lines.is_empty(), "{last_read} is logged");
    }
    let empty = json!({"read_at_ms": READ_AT, "grants": []});
    let (inventory, _) = read(&away(Some(empty)));
    assert_eq!(
        inventory
            .last_read_of("cerebellum")
            .map(|kept| kept.grants.len()),
        Some(0),
        "a module that held none says so"
    );
}

/// Only an unreachable module's last read counts, and none does once the
/// same list reads the module.
#[test]
fn a_last_read_counts_only_for_a_module_the_list_could_not_reach() {
    for status in [json!("unsupported"), json!("later"), Value::Null] {
        let mut list = away(Some(kept()));
        list["modules"][0]["status"] = status.clone();
        assert!(read(&list).0.last_read.is_empty(), "{status}");
    }
    let mut both = away(Some(kept()));
    both["modules"]
        .as_array_mut()
        .unwrap()
        .push(recorded()["modules"][0].clone());
    let (inventory, _) = read(&both);
    assert!(inventory.last_read.is_empty());
    assert_eq!(inventory.shown().count(), 5, "each row once");
}

/// Everything that settles an ordinary removal, over the same lists with
/// and without the rows of a last read, comes out the same.
#[test]
fn the_last_read_settles_nothing_that_waits() {
    let row = answered().grants[1].clone();
    let other = answered().grants[2].clone();
    let mut marked = kept();
    marked["grants"][1]["revoke_pending"] = json!({"requested_at_ms": READ_AT});
    let mut without = marked.clone();
    without["grants"].as_array_mut().unwrap().remove(1);
    // The row unmarked, marked and gone: none of it says what became of
    // the removal while its module can't be reached.
    for last_read in [kept(), marked, without] {
        let mut run = [Permissions::default(), Permissions::default()];
        for (held, last_read) in run.iter_mut().zip([None, Some(last_read)]) {
            land(held, &recorded());
            held.revoked(&row, Revoke::Pending(None), None);
            held.revoked(&other, Revoke::Sending, None);
            for _ in 0..2 {
                land(held, &away(last_read.clone()));
            }
        }
        let [plain, with] = run;
        assert_eq!(with.saved, plain.saved);
        assert_eq!(with.saved.len(), 1, "it waits for its module");
        assert_eq!(with.revoking, plain.revoking);
        assert_eq!(with.revoke_of(&other), Some(&Revoke::Sending));
        let (with, plain) = (with.inventory.unwrap(), plain.inventory.unwrap());
        assert_eq!(with.grants, plain.grants);
        assert_eq!(with.missing, plain.missing);
    }
}

/// A removal saved on a row of a module out of reach stays on the row
/// through every list without the module. The first list that reads the
/// module again settles it: gone with its row, or waiting while the row
/// says so, or, when the row is back unmarked, open to a new removal.
#[test]
fn a_saved_removal_stays_on_the_row_until_the_module_is_read_again() {
    let row = answered().grants[1].clone();
    let mut gone = recorded();
    gone["modules"][0]["grants"]
        .as_array_mut()
        .unwrap()
        .remove(1);
    let mut waits = recorded();
    waits["modules"][0]["grants"][1]["revoke_pending"] = json!({"requested_at_ms": READ_AT});
    for (back, saved, marked) in [(gone, 0, false), (waits, 1, true), (recorded(), 0, false)] {
        let mut held = Permissions::default();
        land(&mut held, &recorded());
        land(&mut held, &away(Some(kept())));
        held.revoked(&row, Revoke::Sending, None);
        land(&mut held, &away(Some(kept())));
        assert_eq!(held.revoke_of(&row), Some(&Revoke::Sending));
        held.revoked(&row, Revoke::Pending(None), None);
        held.read_whole_next();
        for _ in 0..3 {
            land(&mut held, &away(Some(kept())));
            assert_eq!(held.revoke_of(&row), Some(&Revoke::Pending(None)));
            assert_eq!(held.saved.len(), 1);
        }
        // A read that failed changes nothing.
        let before = held.inventory.clone();
        held.begin_read();
        held.apply_read(Err("no answer".into()));
        assert_eq!(held.inventory, before);
        assert_eq!(held.revoke_of(&row), Some(&Revoke::Pending(None)));

        land(&mut held, &back);
        let inventory = held.inventory.as_ref().unwrap();
        assert!(inventory.last_read.is_empty(), "only this list counts");
        assert_eq!(held.revoke_of(&row), None);
        assert_eq!(held.saved.len(), saved);
        assert_eq!(inventory.shown().any(|row| row.revoke_pending), marked);
    }
}

/// What the module or the computer's check said of a removal stays beside
/// the row while the module is out of reach, and never carries over to the
/// list that reads the module again.
#[test]
fn an_answer_ends_with_the_last_read_it_was_shown_beside() {
    let row = answered().grants[1].clone();
    for outcome in [Revoke::Revoked, Revoke::Unknown, Revoke::CheckNotCompleted] {
        let mut held = Permissions::default();
        land(&mut held, &away(Some(kept())));
        held.revoked(&row, outcome.clone(), None);
        for _ in 0..2 {
            land(&mut held, &away(Some(kept())));
            assert_eq!(held.revoke_of(&row), Some(&outcome));
        }
        land(&mut held, &recorded());
        assert_eq!(held.revoke_of(&row), None);
        land(&mut held, &away(None));
        land(&mut held, &away(Some(kept())));
        assert_eq!(held.revoke_of(&row), None, "nothing of it is left");
    }
}
