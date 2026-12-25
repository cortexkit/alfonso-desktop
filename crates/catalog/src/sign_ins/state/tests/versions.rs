//! A synced name whose computers saved different values: its row offers
//! only the choice, Keep sends one `sync.resolve` over exactly the listed
//! set, and a change to a synced name carries the set its row listed.

use super::*;
use crate::sign_ins::rows::{RowAction, row_buttons};
use crate::sign_ins::versions::CHANGED;

fn listing() -> Value {
    serde_json::from_str(fixture!("sync-conflict-listing-v1.2/cases.json")).unwrap()
}

/// The recorded key with two values, as `connectors.list` lists it.
fn conflicted() -> Value {
    listing()["duplicates"][1]["response"]["result"]["rows"][0].clone()
}

/// The recorded key with one synced value.
fn single() -> Value {
    let changes: Value =
        serde_json::from_str(fixture!("sync-change-sets-v1/changes.json")).unwrap();
    changes["single_version"]["credential"]["result"]["rows"][0].clone()
}

const ID: &str = "apikey:sync-listing";

fn names(owner: &str) -> Option<String> {
    match owner.chars().next()? {
        'a' => Some("Laptop".into()),
        'b' => Some("Studio".into()),
        _ => None,
    }
}

fn second() -> crate::wire::sync::Item {
    crate::wire::sync::Item {
        item_id: "2".repeat(32),
        version: 1,
    }
}

/// Keep pressed on the chooser as it reads now.
fn keep(route: &mut Route) -> Option<WriteId> {
    let drawn = route
        .state
        .versions()?
        .face(&names, crate::clock::Zone::Utc);
    route.action(Press::Direct, |s, i| {
        s.keep_version(&names, crate::clock::Zone::Utc, &drawn, i)
    })
}

fn resolve_reply(route: &mut Route, id: WriteId, value: &Value) {
    route.effects.extend(
        route
            .state
            .resolve_reply(id, Ok(&serde_json::to_vec(value).unwrap())),
    );
    route.flush();
}

fn list_reads(route: &Route) -> usize {
    route
        .reads
        .iter()
        .filter(|read| read.kind == ReadKind::List)
        .count()
}

#[test]
fn closing_the_chooser_cannot_release_an_unanswered_keep() {
    let mut route = Route::new();
    route.list(vec![conflicted()]);
    assert!(route.state.open_versions(ID));
    assert!(
        route
            .state
            .pick_version(&second(), &names, crate::clock::Zone::Utc)
    );
    let first = keep(&mut route).unwrap();
    assert_eq!(route.writes.len(), 1);
    route.state.close_versions();
    if route.state.open_versions(ID) {
        route
            .state
            .pick_version(&second(), &names, crate::clock::Zone::Utc);
        keep(&mut route);
    }
    assert_eq!(
        route.writes.len(),
        1,
        "another Keep was issued before the first answer"
    );
    let before = list_reads(&route);
    resolve_reply(&mut route, first, &listing()["resolve"][1]["response"]);
    assert_eq!(list_reads(&route), before + 1);
}

#[test]
fn a_conflicted_key_offers_only_its_choice_and_keep_sends_the_listed_set_once() {
    let cases = listing();
    let mut route = Route::new();
    route.list(vec![conflicted()]);
    let row = &route.state.rows().unwrap()[0];
    // Neither closed nor open does the row offer a change.
    assert!(row_buttons(row, false, None).is_empty());
    assert!(row_buttons(row, true, None).is_empty());
    route.state.open_row(ID);
    let key = route.state.row_key(ID).unwrap();
    assert!(
        route
            .action(Press::Direct, |s, i| s.press_row(&key, RowWrite::Remove, i))
            .is_none()
    );
    assert!(
        route
            .action(Press::Direct, |s, i| s.start_row(
                &key,
                RowAction::ReplaceKey,
                i
            ))
            .is_none()
    );

    assert!(route.state.open_versions(ID));
    assert!(!route.state.open_versions(ID), "one chooser at a time");
    assert_eq!(route.state.versions_row(), Some(ID));
    // Nothing is chosen, so Keep sends nothing.
    assert!(keep(&mut route).is_none());
    assert!(
        route
            .state
            .pick_version(&second(), &names, crate::clock::Zone::Utc)
    );
    let id = keep(&mut route).unwrap();
    assert_eq!(
        route.writes,
        [(
            id.generation,
            WriteKind::Resolve,
            cases["resolve"][1]["request"].clone()
        )]
    );
    // One press, one send: nothing more goes while it is on its way.
    assert!(keep(&mut route).is_none());
    let reads = list_reads(&route);
    resolve_reply(&mut route, id, &cases["resolve"][1]["response"]);
    assert!(route.state.versions().is_none(), "kept: the chooser closed");
    assert_eq!(list_reads(&route), reads + 1, "the list is read again");
    route.list(vec![
        cases["resolved"][1]["response"]["result"]["rows"][0].clone(),
    ]);
    assert_eq!(route.writes.len(), 1);
}

#[test]
fn candidates_that_change_while_the_person_chooses_reset_the_choice_and_send_nothing() {
    let cases = listing();
    for after in [
        &cases["stale_resolve"]["listed_after_refusal"],
        &cases["edited_resolve"]["listed_after_refusal"],
    ] {
        let mut route = Route::new();
        route.list(vec![conflicted()]);
        assert!(route.state.open_versions(ID));
        assert!(
            route
                .state
                .pick_version(&second(), &names, crate::clock::Zone::Utc)
        );
        route.notice();
        route.list(vec![after["response"]["result"]["rows"][0].clone()]);
        let face = route
            .state
            .versions()
            .unwrap()
            .face(&names, crate::clock::Zone::Utc);
        assert_eq!(face.notice.as_deref(), Some(CHANGED));
        assert!(face.choices.iter().all(|choice| !choice.picked));
        assert!(!face.can_keep);
        assert!(keep(&mut route).is_none());
        assert!(route.writes.is_empty());
    }
}

#[test]
fn a_refused_resolve_keeps_the_chooser_resets_the_choice_and_needs_a_fresh_press() {
    let cases = listing();
    let mut route = Route::new();
    route.list(vec![conflicted()]);
    assert!(route.state.open_versions(ID));
    assert!(
        route
            .state
            .pick_version(&second(), &names, crate::clock::Zone::Utc)
    );
    let id = keep(&mut route).unwrap();
    assert_eq!(
        route.writes[0].2,
        cases["stale_resolve"]["resolve"]["request"]
    );
    let reads = list_reads(&route);
    resolve_reply(
        &mut route,
        id,
        &cases["stale_resolve"]["resolve"]["response"],
    );
    let chooser = route.state.versions().expect("the chooser stays open");
    let face = chooser.face(&names, crate::clock::Zone::Utc);
    assert_eq!(face.notice.as_deref(), Some(CHANGED));
    assert!(!face.can_keep);
    assert_eq!(list_reads(&route), reads + 1);
    route.list(vec![
        cases["stale_resolve"]["listed_after_refusal"]["response"]["result"]["rows"][0].clone(),
    ]);
    let face = route
        .state
        .versions()
        .unwrap()
        .face(&names, crate::clock::Zone::Utc);
    assert_eq!(face.choices.len(), 3, "the new value is listed");
    assert_eq!(route.writes.len(), 1, "nothing was sent again by itself");
    // The same reply again changes nothing.
    resolve_reply(
        &mut route,
        id,
        &cases["stale_resolve"]["resolve"]["response"],
    );
    assert_eq!(route.writes.len(), 1);
}

#[test]
fn a_chooser_closes_when_its_name_has_nothing_left_to_choose_or_the_route_goes() {
    let cases = listing();
    let mut route = Route::new();
    route.list(vec![conflicted()]);
    assert!(route.state.open_versions(ID));
    route.notice();
    route.list(vec![
        cases["resolved"][1]["response"]["result"]["rows"][0].clone(),
    ]);
    assert!(route.state.versions().is_none());
    route.notice();
    route.list(vec![conflicted()]);
    assert!(route.state.open_versions(ID));
    route.state.route_lost();
    assert!(route.state.versions().is_none());
}

#[test]
fn a_plan_press_cannot_adopt_a_newer_version_of_the_same_key() {
    let mut route = Route::new();
    let mut key = single();
    key["fusiform_provider_id"] = json!("openai");
    route.list(vec![key.clone()]);
    route.state.open_row(ID);
    let prices_read = route.read(ReadKind::Prices("openai".into()));
    route.reply(&prices_read, prices("openai", true));
    let before = route.state.row_key(ID).unwrap();
    assert!(route.state.open_plan_picker(&before));
    key["sync"]["items"][0]["version"] = json!(2);
    route.notice();
    route.list(vec![key]);
    assert!(route.state.plan_picker_row().is_none());
    route.action(Press::Direct, |s, i| s.pick_plan(&before, Some("pro"), i));
    assert!(route.writes.is_empty());
    let fresh = route.state.row_key(ID).unwrap();
    assert!(route.state.open_plan_picker(&fresh));
    route
        .action(Press::Direct, |s, i| s.pick_plan(&fresh, Some("pro"), i))
        .unwrap();
    assert_eq!(route.writes.len(), 1);
    assert_eq!(
        route.writes[0].2,
        json!({"method":"operator.op", "params":{
            "op":"admin.set_plan", "v":2,"credential_id":ID,"plan_tier":"pro",
            "items":[{"item_id":"1".repeat(32),"version":2}]
        }})
    );
}

#[test]
fn a_plan_picker_needs_a_resolved_name_and_a_nonempty_set_when_synced() {
    let mut empty = single();
    empty["sync"]["items"] = json!([]);
    for mut key in [empty, conflicted()] {
        let mut route = Route::new();
        key["fusiform_provider_id"] = json!("openai");
        route.list(vec![key]);
        route.state.open_row(ID);
        let listed = route.state.row_key(ID).unwrap();
        assert!(!route.state.open_plan_picker(&listed));
        assert!(route.writes.is_empty());
    }
}

#[test]
fn removing_and_replacing_a_synced_key_carry_the_set_its_row_listed() {
    let mut route = Route::new();
    let mut row = single();
    // A labelled key, as the person's own keys are named.
    row["id"] = json!("apikey:openai:work");
    row["provider"] = json!("openai");
    route.list(vec![row.clone()]);
    route.state.open_row("apikey:openai:work");
    let key = route.state.row_key("apikey:openai:work").unwrap();
    route
        .action(Press::Direct, |s, i| {
            s.start_row(&key, RowAction::ReplaceKey, i)
        })
        .unwrap();
    let set = json!([{"item_id": "1".repeat(32), "version": 1}]);
    assert_eq!(
        route.writes[0].2,
        json!({"method": "login.start", "params": {
            "id": "apikey:openai:work", "provider": "openai", "replace": true, "items": set,
        }})
    );

    let mut route = Route::new();
    route.list(vec![row.clone()]);
    route.state.open_row("apikey:openai:work");
    let key = route.state.row_key("apikey:openai:work").unwrap();
    route.action(Press::Assistive, |s, i| {
        s.press_row(&key, RowWrite::Remove, i)
    });
    route.action(Press::Assistive, |s, i| {
        s.press_row(&key, RowWrite::Remove, i)
    });
    route.confirm();
    route.action(Press::Assistive, |s, i| {
        s.press_row(&key, RowWrite::Remove, i)
    });
    assert_eq!(
        route.writes[0].2,
        json!({"method": "operator.op", "params": {
            "op": "admin.remove", "v": 1, "id": "apikey:openai:work", "items": set,
        }})
    );
}

#[test]
fn a_held_removal_lets_go_when_the_listed_set_changes_and_a_conflict_refusal_rereads() {
    let mut route = Route::new();
    route.list(vec![single()]);
    route.state.open_row(ID);
    let key = route.state.row_key(ID).unwrap();
    route.action(Press::Direct, |s, i| s.press_row(&key, RowWrite::Remove, i));
    let timer = route.state.hold_timer().unwrap();
    let mut raised = single();
    raised["sync"]["items"][0]["version"] = json!(2);
    route.notice();
    route.list(vec![raised]);
    run_hold(&mut route, timer);
    assert!(route.writes.is_empty(), "the set changed under the hold");

    // The vault refuses a removal of a name whose computers now disagree:
    // the row says the vault's sentence and the list is read again.
    let mut route = Route::new();
    route.list(vec![single()]);
    route.state.open_row(ID);
    let key = route.state.row_key(ID).unwrap();
    for _ in 0..2 {
        route.action(Press::Assistive, |s, i| {
            s.press_row(&key, RowWrite::Remove, i)
        });
    }
    route.confirm();
    let id = route
        .action(Press::Assistive, |s, i| {
            s.press_row(&key, RowWrite::Remove, i)
        })
        .unwrap();
    let changes: Value =
        serde_json::from_str(fixture!("sync-change-sets-v1/changes.json")).unwrap();
    let reads = list_reads(&route);
    route.operator_reply(id, changes["conflict"]["response"].clone());
    assert_eq!(
        route.state.row_notice(ID),
        Some("Resolve the different synced values before making this change.")
    );
    assert_eq!(list_reads(&route), reads + 1);
}

#[test]
fn an_answer_reaches_only_the_opening_that_kept_and_frees_a_later_one() {
    let cases = listing();
    let mut route = Route::new();
    route.list(vec![conflicted()]);
    assert!(route.state.open_versions(ID));
    let zone = crate::clock::Zone::Utc;
    assert!(route.state.pick_version(&second(), &names, zone));
    let first = keep(&mut route).unwrap();
    route.state.close_versions();
    // Opened again while the first Keep waits: it can neither choose nor
    // keep.
    assert!(route.state.open_versions(ID));
    let waiting = route.state.versions().unwrap().face(&names, zone);
    assert!(!waiting.can_pick && !waiting.can_keep);
    assert!(!route.state.pick_version(&second(), &names, zone));
    // The vault refuses the first for a changed set: the answer doesn't
    // reset or close the later opening, which may choose again, and the
    // list is read again.
    let reads = list_reads(&route);
    resolve_reply(
        &mut route,
        first,
        &cases["stale_resolve"]["resolve"]["response"],
    );
    assert_eq!(list_reads(&route), reads + 1);
    let freed = route.state.versions().expect("the later opening stays");
    let face = freed.face(&names, zone);
    assert_eq!(face.notice, None, "the earlier answer said nothing here");
    assert!(face.can_pick);
    // The list as read again: the values the person chose among.
    route.list(vec![conflicted()]);
    // Positive control: the later opening keeps once, over the listed set.
    assert!(route.state.pick_version(&second(), &names, zone));
    let second_keep = keep(&mut route).unwrap();
    assert_ne!(second_keep, first);
    assert_eq!(route.writes.len(), 2);
    assert_eq!(route.writes[1].2, cases["resolve"][1]["request"]);
}

#[test]
fn a_lost_answer_reads_the_list_again_and_sends_nothing_again() {
    let mut route = Route::new();
    route.list(vec![conflicted()]);
    assert!(route.state.open_versions(ID));
    let zone = crate::clock::Zone::Utc;
    assert!(route.state.pick_version(&second(), &names, zone));
    let id = keep(&mut route).unwrap();
    let reads = list_reads(&route);
    let lost = subc_client_rs::CallError::OutcomeUnknown("lost".into());
    route
        .effects
        .extend(route.state.resolve_reply(id, Err(&lost)));
    route.flush();
    assert_eq!(list_reads(&route), reads + 1, "the list is checked");
    assert_eq!(route.writes.len(), 1, "nothing is sent again by itself");
    let face = route.state.versions().unwrap().face(&names, zone);
    assert!(
        face.notice.is_some(),
        "the chooser says the vault didn't answer"
    );
}

#[test]
fn keep_sends_nothing_once_the_computers_names_no_longer_read_as_drawn() {
    let mut route = Route::new();
    route.list(vec![conflicted()]);
    assert!(route.state.open_versions(ID));
    let zone = crate::clock::Zone::Utc;
    assert!(route.state.pick_version(&second(), &names, zone));
    let drawn = route.state.versions().unwrap().face(&names, zone);
    let swapped = |owner: &str| match owner.chars().next()? {
        'a' => Some("Studio".to_owned()),
        'b' => Some("Laptop".to_owned()),
        _ => None,
    };
    assert!(
        route
            .action(Press::Direct, |s, i| s
                .keep_version(&swapped, zone, &drawn, i))
            .is_none()
    );
    assert!(route.writes.is_empty());
    let redrawn = route.state.versions().unwrap().face(&swapped, zone);
    assert!(
        route
            .action(Press::Direct, |s, i| s
                .keep_version(&swapped, zone, &redrawn, i))
            .is_some(),
        "a press drawn for the names as they read now keeps"
    );
}
