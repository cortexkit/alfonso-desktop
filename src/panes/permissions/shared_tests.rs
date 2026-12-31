//! Shared permissions in the pane: the disclosure and its computers, the
//! notice a removal leaves, one record of removals for every window, and
//! the reads and the connection under them.

use super::tests::{SUMMARY, WAITS, confirm_last, hardware_key, record_checks, spoken, summaries};
use super::*;
use crate::holder::pane_key;
use crate::panes::device_approvals::calls::{Calls, land, requests};
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::source::permission_reads::ListCall;
use alfonso_core::gate::Gate;
use alfonso_core::model::Source;
use alfonso_core::panes::permissions::NOT_CONFIRMED;
use alfonso_core::wire::permissions::{InventoryRead, NO_LINK, RemovalScope, Scoped, inventory};
use alfonso_core::wire::{Op, call_options};
use rune::{ElementInfo, PhysicalKeyCode, Runtime};
use serde_json::{Value, json};
use subc_client_rs::ConnectionState;

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

/// The pinned list with one permission shared by two computers: "My
/// Computer", this one, hasn't confirmed it, and Juniper applied it.
fn applied() -> Value {
    serde_json::from_str(include_str!(
        "../../../fixtures/permissions-fleet-v1.7/served-list-applied.json"
    ))
    .unwrap()
}

/// Juniper's machine id in [`applied`].
const JUNIPER: &str = "0000000000000000000000000000000b";

/// The pane alone, holding the keyboard, over `reply`, with requests
/// recorded and an open gate.
fn shared_pane(reply: &Value) -> Runtime<App> {
    let fixture = applied();
    let mut rt = window_of((900., 700.));
    let reply = reply.clone();
    rt.update(move |s, tx| {
        s.model.source = Source::Live;
        s.model.now = fixture["now_ms"].as_i64().unwrap();
        s.data.apply_permission_inventory(inventory(&reply));
        crate::pane_outside(s, Component::Permissions);
        s.computer_calls = Some(Calls::default());
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    rt
}

fn element(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// The identity of the first permission listed.
fn first(rt: &Runtime<App>) -> Identity {
    rt.state.data.permissions.inventory.as_ref().unwrap().grants[0]
        .identity()
        .unwrap()
}

/// The press of the review's red button for `identity` on every computer,
/// and what its reply came to, as a send records them.
fn sent(s: &mut App, outcome: Scoped) {
    let grant = s.data.permissions.inventory.as_ref().unwrap().grants[0].clone();
    let identity = grant.identity().unwrap();
    let frozen = grant.shared.as_ref().unwrap().computers.iter();
    let frozen = frozen.map(|computer| computer.machine_id.clone()).collect();
    s.data
        .permission_removals
        .press(&grant, RemovalScope::AllComputers, frozen);
    let sequence = s.data.permissions.read_sequence();
    s.data
        .permission_removals
        .answer(&identity, outcome, sequence);
}

/// The control's words, then which permission it is about, then its state.
fn says(control: &ElementInfo, words: &str, state: &str) {
    let label = control.label.as_deref().unwrap_or_default();
    let about = label
        .strip_prefix(words)
        .and_then(|label| label.strip_suffix(state));
    assert!(
        about.is_some_and(|about| about.contains(" for ")),
        "{label:?}"
    );
}

#[test]
fn remote_waiting_signer_names_the_remote_computer() {
    let fixture = applied();
    let mut reply = fixture["reply"].clone();
    let remote = &mut reply["modules"][0]["grants"][0]["fleet"]["computers"][1];
    remote["state"] = "waiting".into();
    remote["reason"] = "signer_unknown".into();
    let mut rt = shared_pane(&reply);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    let sentence = "Juniper doesn’t recognize who signed the approval.";
    let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while top_of(&rt, sentence).is_none() {
        assert!(std::time::Instant::now() < until, "waiting for {sentence}");
        rt.frame(0.);
    }
    assert!(top_of(&rt, "Waiting").is_some());
    assert!(top_of(&rt, "1 of 2 computers confirmed").is_none());
}

#[test]
fn a_shared_row_unfolds_its_computers_by_enter_space_or_pointer_and_says_so() {
    let fixture = applied();
    let mut rt = shared_pane(&fixture["reply"]);
    let id = first(&rt);
    let disclosure = shared::disclosure_key(2, &id);
    let folded = element(&rt, &disclosure).expect("the disclosure is drawn");
    assert_eq!(folded.role, "button");
    assert!(folded.focusable, "a key reaches it");
    assert_eq!(folded.expanded, Some(false));
    says(&folded, "1 of 2 computers confirmed, ", ", collapsed");
    assert!(
        !rt.elements().iter().any(|e| e
            .key
            .as_deref()
            .is_some_and(|key| key.starts_with("permission-revoke-"))),
        "a shared row has no single-target Revoke"
    );
    let juniper = shared::computer_key(2, &id, JUNIPER);
    assert!(
        element(&rt, &juniper).is_none(),
        "its computers start folded"
    );

    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    let open = element(&rt, &disclosure).unwrap();
    assert_eq!(open.expanded, Some(true));
    says(&open, "1 of 2 computers confirmed, ", ", expanded");
    let line = element(&rt, &juniper).expect("each computer is a row of the list");
    assert_eq!(line.role, "listitem");
    for words in [
        "My Computer \u{b7} This computer",
        "Juniper",
        "No confirmation yet",
        "Applied",
    ] {
        assert!(top_of(&rt, words).is_some(), "{words} is drawn");
    }
    assert!(
        rt.state.windows.first().panes.permissions.open[&2].contains(&id),
        "the fold is this window's and this pane's"
    );

    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(element(&rt, &disclosure).unwrap().expanded, Some(false));
    assert!(element(&rt, &juniper).is_none());

    let rect = element(&rt, &disclosure).unwrap().rect;
    click(&mut rt, rect);
    assert_eq!(element(&rt, &disclosure).unwrap().expanded, Some(true));
    assert!(
        element(&rt, &juniper).is_some(),
        "the pointer unfolds it too"
    );

    for key in [Key::Text("x".into()), Key::Delete, Key::Backspace] {
        press(&mut rt, key);
    }
    assert!(requests(&rt).is_empty(), "no key removes a shared row");
}

/// The disclosure holds the keyboard itself too: Enter and Space on it
/// unfold and fold it.
#[test]
fn the_focused_disclosure_takes_enter_and_space() {
    let fixture = applied();
    let mut rt = shared_pane(&fixture["reply"]);
    let disclosure = shared::disclosure_key(2, &first(&rt));
    let key = disclosure.clone();
    rt.update(move |_, tx| tx.focus(key, false));
    rt.frame(0.);
    assert!(element(&rt, &disclosure).unwrap().focused);
    press(&mut rt, Key::Enter);
    assert_eq!(element(&rt, &disclosure).unwrap().expanded, Some(true));
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(element(&rt, &disclosure).unwrap().expanded, Some(false));
}

/// A row with the same provider row under another approved grant is
/// another permission: it starts folded, the cursor doesn't stand on it,
/// and Enter unfolds nothing until the arrows reach it.
#[test]
fn a_replacement_row_inherits_neither_the_fold_nor_the_cursor() {
    let fixture = applied();
    let mut rt = shared_pane(&fixture["reply"]);
    let id = first(&rt);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(
        element(&rt, &shared::disclosure_key(2, &id))
            .unwrap()
            .expanded,
        Some(true)
    );
    let mut replaced = fixture["reply"].clone();
    replaced["version"] = "replaced".into();
    replaced["modules"][0]["grants"][0]["fleet"]["record_digest"] = json!("f".repeat(64));
    rt.update(move |s, _| s.data.apply_permission_inventory(inventory(&replaced)));
    rt.frame(0.);
    let new = first(&rt);
    assert_ne!(new, id);
    let disclosure = shared::disclosure_key(2, &new);
    assert_eq!(element(&rt, &disclosure).unwrap().expanded, Some(false));
    let unreached = Some(rt.state.palette.rule);
    let card = shared::card_key(2, &new);
    assert_eq!(element(&rt, &card).unwrap().border_color, unreached);
    press(&mut rt, Key::Enter);
    assert_eq!(element(&rt, &disclosure).unwrap().expanded, Some(false));
    press(&mut rt, Key::Down);
    assert_ne!(element(&rt, &card).unwrap().border_color, unreached);
    press(&mut rt, Key::Enter);
    assert_eq!(element(&rt, &disclosure).unwrap().expanded, Some(true));
}

/// A removal the service took whose row then left the list stays in its
/// holder's group as a notice: not a card, so the keyboard never stops on
/// it and nothing counts it, and the empty list's sentence isn't shown.
#[test]
fn a_removal_whose_row_left_stays_as_a_notice_in_its_group() {
    let fixture = applied();
    let mut rt = shared_pane(&fixture["reply"]);
    let id = first(&rt);
    rt.update(|s, _| sent(s, Scoped::Accepted(None)));
    let mut gone = fixture["reply"].clone();
    gone["version"] = "gone".into();
    gone["modules"][0]["grants"] = json!([]);
    rt.update(move |s, _| s.data.apply_permission_inventory(inventory(&gone)));
    rt.frame(0.);
    let notice = element(&rt, &shared::notice_key(2, &id)).expect("its notice");
    assert!(top_of(&rt, NOT_CONFIRMED).is_some());
    assert!(top_of(&rt, "Hire helpers").is_some());
    let holder = rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("permission-holder-2-"))
        })
        .expect("its holder's heading");
    assert!(holder.rect[1] < notice.rect[1]);
    assert!(
        top_of(
            &rt,
            "No standing permissions. Fonsos ask each time they need one."
        )
        .is_none()
    );
    press(&mut rt, Key::Down);
    assert_eq!(
        rt.state.windows.first().panes.permissions.cursor.get(&2),
        Some(&None),
        "the keyboard doesn't stop on a notice"
    );
}

/// A shared removal answered with words of its own shows them over the list,
/// as a single revoke does, until the list has the removal complete. One
/// answered without shows no notice, as before.
#[test]
fn a_shared_removals_own_words_are_a_notice_until_it_is_complete() {
    let list = |text: &str| -> Value { serde_json::from_str(text).unwrap() };
    let unfinished = list(include_str!(
        "../../../fixtures/permissions-fleet-v1.7/served-list-kept-pending-local-desktop.json"
    ));
    let complete = list(include_str!(
        "../../../fixtures/permissions-fleet-v1.7/served-list-kept-complete-local-desktop.json"
    ));
    let answer = |list: &Value| {
        let reply = json!({ "result": list["reply"] });
        Ok(serde_json::to_vec(&reply).unwrap())
    };
    for message in [Some(WAITS), None] {
        let mut rt = shared_pane(&applied()["reply"]);
        let grant = rt.state.data.permissions.inventory.as_ref().unwrap().grants[0].clone();
        let id = grant.identity().unwrap();
        let computers = &grant.shared.as_ref().unwrap().computers;
        let frozen = computers.iter().map(|c| c.machine_id.clone()).collect();
        rt.update(|s, _| {
            assert!(s.revoke_shared_permission(&grant, RemovalScope::AllComputers, frozen));
        });
        let mut result = json!({
            "module": id.module,
            "id": id.id,
            "row_key": id.row_key,
            "outcome": "pending",
        });
        if let Some(message) = message {
            result["message"] = message.into();
        }
        let reply = json!({"result": {"results": [result]}});
        land(&mut rt, Ok(serde_json::to_vec(&reply).unwrap()));
        settle(&mut rt, 2);
        let notice = |rt: &Runtime<App>| element(rt, "permission-saved-2-0").and_then(|el| el.text);
        assert_eq!(notice(&rt).as_deref(), message);
        land(&mut rt, answer(&unfinished));
        assert_eq!(notice(&rt).as_deref(), message, "unfinished");
        rt.update(|s, _| s.data.force_permission_read(true));
        settle(&mut rt, 2);
        land(&mut rt, answer(&complete));
        assert_eq!(notice(&rt), None, "complete");
        let sent = requests(&rt);
        let revokes = sent.iter().filter(|(op, _)| *op == Op::PermissionsRevoke);
        assert_eq!(revokes.count(), 1);
    }
}

/// Each window folds its own rows, both read one record of removals, and
/// closing a window drops none of it.
#[test]
fn each_window_folds_its_own_rows_over_one_record_that_outlives_a_window() {
    let (mut rt, b) = two_windows();
    let reply = applied()["reply"].clone();
    rt.update(move |s, _| {
        s.data.apply_permission_inventory(inventory(&reply));
        crate::pane_outside(s, Component::Permissions);
    });
    let page = rt.state.windows.get(None::<&str>).pages.shown.clone();
    in_window(&mut rt, &b, |s, tx| s.open_view(&page, tx));
    settle(&mut rt, 3);
    let id = first(&rt);
    let disclosure = shared::disclosure_key(2, &id);
    rt.with_window(&b, |window| {
        settle(window, 3);
        let rect = rect_of(window, &disclosure).expect("B draws the row");
        click(window, rect);
        settle(window, 3);
    })
    .expect("window B is open");
    let open = |rt: &Runtime<App>, which: Option<&str>| {
        let state = &rt.state.windows.get(which).panes.permissions;
        state.open.get(&2).is_some_and(|open| open.contains(&id))
    };
    assert!(open(&rt, Some(b.as_str())), "B unfolded it");
    assert!(!open(&rt, None), "A keeps its own fold");

    rt.update(|s, _| sent(s, Scoped::Unknown));
    settle(&mut rt, 3);
    assert!(top_of(&rt, NOT_CONFIRMED).is_some(), "A reads the record");
    rt.with_window(&b, |window| {
        settle(window, 3);
        assert!(top_of(window, NOT_CONFIRMED).is_some(), "B reads it too");
    })
    .expect("window B is open");
    assert!(rt.request_close_window(&b));
    settle(&mut rt, 3);
    assert!(top_of(&rt, NOT_CONFIRMED).is_some());
    assert!(rt.state.data.permission_removals.blocks(&id));
}

fn connection(rt: &mut Runtime<App>, state: ConnectionState) {
    rt.update(move |s, _| crate::source::connection::connection_changed(&mut s.data, state));
    settle(rt, 3);
}

/// The ordinary pinned list, with requests recorded, an open gate and the
/// computer check on a recorded connection.
fn ordinary_pane() -> Runtime<App> {
    let mut rt = window_of((900., 700.));
    rt.update(|s, tx| {
        crate::live_permission_readings(s);
        crate::pane_outside(s, Component::Permissions);
        s.computer_calls = Some(Calls::default());
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    record_checks(&mut rt);
    rt
}

const UNKNOWN: &str = "The module didn\u{2019}t answer, so this may not be revoked.";
const UNAVAILABLE: &str =
    "This computer can\u{2019}t confirm the action right now. Nothing was sent.";

/// A revoke pressed while the connection is down sends nothing: a key with
/// no physical key behind it can't even ask the computer check, and the
/// person's own key finds no connection to send on. One on its way when it
/// drops ends unknown at once, never stays "Revoking…", is never sent
/// again, and its late reply is dropped. The read owed for it runs on the
/// next connection though no pane shows the list.
#[test]
fn a_dropped_connection_ends_a_revoke_unknown_and_reads_on_the_next_one() {
    let mut rt = ordinary_pane();
    connection(&mut rt, ConnectionState::Dropped);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Delete);
    assert_eq!(summaries(&mut rt), [], "a check asked without a connection");
    assert_eq!(
        spoken(&mut rt),
        [(rt.state.windows.first_id(), UNAVAILABLE)]
    );
    assert!(top_of(&rt, NO_LINK).is_none());
    hardware_key(&mut rt, Key::Delete, PhysicalKeyCode::Delete);
    assert!(
        requests(&rt).is_empty(),
        "nothing goes while the link is down"
    );
    assert!(top_of(&rt, NO_LINK).is_some());

    let mut rt = ordinary_pane();
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Delete);
    confirm_last(&mut rt, SUMMARY);
    let revoke = (
        Op::PermissionsRevoke,
        json!({"method":"permissions.revoke", "params":{"id":"grt_02","module":"cerebellum"}}),
    );
    assert_eq!(requests(&rt), std::slice::from_ref(&revoke));
    assert!(top_of(&rt, "Revoking\u{2026}").is_some());
    connection(&mut rt, ConnectionState::Dropped);
    assert!(top_of(&rt, "Revoking\u{2026}").is_none());
    assert!(top_of(&rt, UNKNOWN).is_some());
    land(&mut rt, Ok(br#"{"result":{"outcome":"revoked"}}"#.to_vec()));
    assert!(top_of(&rt, UNKNOWN).is_some(), "the late reply is dropped");
    assert_eq!(
        permission_requests(&rt),
        std::slice::from_ref(&revoke),
        "no read while down"
    );
    rt.update(|s, _| crate::pane_alone(s, Component::DeviceApprovals));
    settle(&mut rt, 3);
    connection(&mut rt, ConnectionState::Restored { epoch: 2 });
    assert_eq!(
        permission_requests(&rt),
        [
            revoke,
            (
                Op::PermissionsList,
                json!({"method":"permissions.list_all", "params":{"clientFeatures":["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions", "permissions-catalog-state", "permissions-went-back", "permissions-sign"]}})
            ),
        ],
        "one whole read on the new connection, and no revoke sent again"
    );
}

/// With list calls recorded, the pane in sight reads through the typed
/// call with the list's options; the read owed after a revoke's reply
/// waits for the one on its way, then follows it; a hidden pane reads
/// nothing more.
#[test]
fn every_list_read_goes_through_one_schedule_with_its_options() {
    let mut rt = ordinary_pane();
    rt.update(|s, _| s.data.permission_calls = Some(Default::default()));
    settle(&mut rt, 3);
    let version = rt
        .state
        .data
        .permissions
        .inventory
        .as_ref()
        .unwrap()
        .version
        .clone();
    let read = ListCall {
        since: Some(version.clone()),
        options: call_options(),
    };
    let sent = |rt: &Runtime<App>| {
        rt.state
            .data
            .permission_calls
            .as_ref()
            .unwrap()
            .sent
            .clone()
    };
    assert_eq!(
        sent(&rt),
        std::slice::from_ref(&read),
        "the pane in sight reads once"
    );
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Delete);
    confirm_last(&mut rt, SUMMARY);
    land(&mut rt, Ok(br#"{"result":{"outcome":"revoked"}}"#.to_vec()));
    assert_eq!(sent(&rt).len(), 1, "no second read while one is on its way");
    let answer = |rt: &mut Runtime<App>| {
        let version = version.clone();
        rt.update(move |s, _| {
            let ticket = s.data.permission_calls.as_mut().unwrap().take(0);
            let read = Ok((
                InventoryRead::Unchanged {
                    version,
                    catalog_incomplete: false,
                },
                Vec::new(),
            ));
            s.data.permission_read_landed(ticket, read);
        });
        settle(rt, 3);
    };
    answer(&mut rt);
    assert_eq!(
        sent(&rt),
        [read.clone(), read.clone()],
        "the owed read follows"
    );
    answer(&mut rt);
    rt.update(|s, _| crate::pane_alone(s, Component::DeviceApprovals));
    settle(&mut rt, 3);
    assert_eq!(sent(&rt).len(), 2, "a hidden pane reads nothing");
    assert!(
        permission_requests(&rt)
            .iter()
            .all(|(op, _)| *op == Op::PermissionsRevoke),
        "every list read went through the schedule"
    );
}

/// The requests to the permissions service, leaving out the reads other
/// panes shown along the way make.
fn permission_requests(rt: &Runtime<App>) -> Vec<(Op, Value)> {
    requests(rt)
        .into_iter()
        .filter(|(op, _)| matches!(op, Op::PermissionsRevoke | Op::PermissionsList))
        .collect()
}

fn replace_first(rt: &mut Runtime<App>) {
    let mut list: Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-v1/list-all-unreachable.json"
    ))
    .unwrap();
    let reply = &mut list["reply"];
    reply["version"] = "replacement".into();
    let row = reply["modules"][0]["grants"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["id"] == "grt_02")
        .unwrap();
    row["id"] = "grt_92".into();
    rt.update(|s, _| s.data.apply_permission_inventory(inventory(reply)));
    settle(rt, 3);
    let held = &rt.state.data.permissions;
    let first = rules::picked(held, None, Default::default(), Some(0)).unwrap();
    assert_eq!(first.id, "grt_92");
    assert!(rules::revocable(held, &first));
}

#[test]
fn ordinary_replacement_needs_a_fresh_key_selection() {
    let mut rt = ordinary_pane();
    press(&mut rt, Key::Down);
    assert_eq!(
        rt.state.windows.first().panes.permissions.cursor[&2],
        Some(0)
    );
    replace_first(&mut rt);
    press(&mut rt, Key::Delete);
    assert!(
        requests(&rt).is_empty(),
        "the previous selection removed another grant: {:?}",
        requests(&rt)
    );
    assert_eq!(summaries(&mut rt), [], "the previous selection asked");
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Delete);
    confirm_last(&mut rt, SUMMARY);
    assert_eq!(
        requests(&rt),
        [(
            Op::PermissionsRevoke,
            json!({"method":"permissions.revoke","params":{"module":"cerebellum","id":"grt_92"}})
        )]
    );
}

#[test]
fn ordinary_replacement_cannot_take_a_held_click() {
    let mut rt = ordinary_pane();
    press(&mut rt, Key::Down);
    let key = "permission-revoke-2-0";
    let [x, y, w, h] = rect_of(&rt, key).unwrap();
    let (a, b) = (x + w / 2., y + h / 2.);
    rt.pointer_move(a, b);
    rt.pointer_down(a, b);
    rt.frame(0.);
    replace_first(&mut rt);
    let rect = rect_of(&rt, key).unwrap();
    assert_eq!(rect, [x, y, w, h]);
    rt.pointer_up(a, b);
    rt.frame(0.);
    assert!(
        requests(&rt).is_empty(),
        "the old click removed a new permission: {:?}",
        requests(&rt)
    );
    click(&mut rt, rect);
    assert_eq!(
        requests(&rt),
        [(
            Op::PermissionsRevoke,
            json!({"method":"permissions.revoke","params":{"module":"cerebellum","id":"grt_92"}})
        )]
    );
}

#[test]
fn ordinary_replacement_is_not_selected_between_inventory_and_paint() {
    let mut rt = ordinary_pane();
    press(&mut rt, Key::Down);
    let mut list: Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-v1/list-all-unreachable.json"
    ))
    .unwrap();
    let reply = &mut list["reply"];
    reply["version"] = "new".into();
    let grant = reply["modules"][0]["grants"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["id"] == "grt_02")
        .unwrap();
    grant["id"] = "grt_93".into();
    rt.state.data.apply_permission_inventory(inventory(reply));
    press(&mut rt, Key::Delete);
    assert!(
        requests(&rt).is_empty(),
        "a grant never selected was removed: {:?}",
        requests(&rt)
    );
    assert_eq!(
        summaries(&mut rt),
        [],
        "a grant never selected was asked about"
    );
    press(&mut rt, Key::Home);
    press(&mut rt, Key::Delete);
    confirm_last(&mut rt, SUMMARY);
    assert_eq!(
        requests(&rt),
        [(
            Op::PermissionsRevoke,
            json!({"method":"permissions.revoke","params":{"id":"grt_93","module":"cerebellum"}})
        )]
    );
}
