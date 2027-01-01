//! A module that can't be reached, whose permissions the list gives as they
//! were last read. No recording of that exists yet: the lists are made up
//! from the recorded one, in the shape agreed with the service.

use super::tests::{hardware_key, record_checks};
use super::*;
use crate::holder::pane_key;
use crate::panes::device_approvals::calls::{Calls, land, requests};
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use alfonso_core::gate::Gate;
use alfonso_core::wire::Op;
use alfonso_core::wire::permissions::inventory;
use rune::{PhysicalKeyCode, Runtime};
use serde_json::{Value, json};

/// The recorded list, in which one module answers and another can't be
/// reached.
fn answered() -> Value {
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-v1/list-all-unreachable.json"
    ))
    .unwrap();
    recorded["reply"].clone()
}

/// That list with neither module in reach. The one whose rows were recorded
/// gives them as last read at [`READ_AT`], once `rows` changed them.
fn away(rows: impl FnOnce(&mut Value)) -> Value {
    let mut list = answered();
    let mut grants = list["modules"][0]["grants"].take();
    rows(&mut grants);
    list["version"] = "away".into();
    list["modules"][0] = json!({
        "module": "cerebellum",
        "status": "unreachable",
        "last_read": {"read_at_ms": READ_AT, "grants": grants},
    });
    list
}

/// 20 December 2026, 18:05 UTC.
const READ_AT: i64 = 1_797_789_900_000;
const UNREAD: &str = "Service Connections couldn\u{2019}t be read, so its permissions \
                      aren\u{2019}t shown.";

/// The pane alone, holding the keyboard, over `list`, at the time the
/// module was last read, with requests recorded and an open gate.
fn pane_over(list: &Value) -> Runtime<App> {
    let mut rt = window_of((900., 700.));
    let list = list.clone();
    rt.update(move |s, tx| {
        s.model.source = alfonso_core::model::Source::Live;
        s.model.now = READ_AT;
        s.data.apply_permission_inventory(inventory(&list));
        crate::pane_outside(s, Component::Permissions);
        s.computer_calls = Some(Calls::default());
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    record_checks(&mut rt);
    rt
}

fn line(rt: &Runtime<App>, on: &str) -> String {
    let at = alfonso_core::model::clock(READ_AT, rt.state.zone());
    format!(
        "Browser and Computer Use can\u{2019}t be reached{on} right now. These are its \
         permissions as read at {at}. What you revoke now takes effect when it\u{2019}s back."
    )
}

#[test]
fn a_module_out_of_reach_keeps_its_rows_under_a_line_that_says_when_they_were_read() {
    let mut rt = pane_over(&answered());
    let rows = ["Whole computer", "TextEdit", "github.com"];
    let places = |rt: &Runtime<App>| {
        let mut tops: Vec<_> = rows
            .iter()
            .map(|row| (top_of(rt, row).unwrap(), row))
            .collect();
        tops.sort_by(|a, b| a.0.total_cmp(&b.0));
        tops.into_iter().map(|(_, row)| *row).collect::<Vec<_>>()
    };
    let before = places(&rt);
    let here = line(&rt, " on Studio");
    let line = line(&rt, "");
    assert!(top_of(&rt, &line).is_none(), "the module answered");

    let away = away(|_| {});
    rt.update(move |s, _| s.data.apply_permission_inventory(inventory(&away)));
    settle(&mut rt, 2);
    let at = top_of(&rt, &line).expect("the line says when the rows were read");
    assert_eq!(places(&rt), before, "the rows stay in their order");
    assert!(rows.iter().all(|row| at < top_of(&rt, row).unwrap()));
    assert!(top_of(&rt, "Given to workers \u{b7} 1").is_some());
    assert!(
        top_of(&rt, UNREAD).is_some(),
        "a module that gives no earlier rows keeps its line"
    );

    let clock = alfonso_core::model::clock(READ_AT, rt.state.zone());
    let mark = format!("Not checked since {clock}");
    let amber = |rt: &Runtime<App>| {
        let texts = rt.elements();
        let marks = texts
            .iter()
            .filter(|e| !e.exiting && e.text.as_deref() == Some(&mark));
        marks.count()
    };
    assert_eq!(amber(&rt), 4, "each row in sight says it wasn't checked");

    // With another computer paired, the line says which one it means.
    rt.update(|s, _| {
        s.data.links.stand_in(&[("fp-juniper", "box-juniper")], []);
        *s.data.this_computer = Some("Studio".into());
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, &here).is_some());
    assert!(top_of(&rt, &line).is_none());

    rt.update(|s, _| s.data.apply_permission_inventory(inventory(&answered())));
    settle(&mut rt, 2);
    assert!(top_of(&rt, &here).is_none(), "the module is read again");
    assert_eq!(amber(&rt), 0);
    assert_eq!(places(&rt), before);
}

/// Revoke on such a row is any row's: by the pointer or the key it sends
/// the one request, and the row then waits, also in the lists after it.
#[test]
fn revoking_a_row_as_last_read_sends_one_request_and_leaves_it_waiting() {
    let list = away(|_| {});
    for pointer in [true, false] {
        let mut rt = pane_over(&list);
        rt.key(KeyEvent {
            key: Key::Down,
            mods: Mods::default(),
        });
        rt.frame(0.);
        let button = rect_of(&rt, "permission-revoke-2-0").expect("Revoke on the reached row");
        let revoke = |rt: &mut Runtime<App>| {
            if pointer {
                click(rt, button);
            } else {
                hardware_key(rt, Key::Delete, PhysicalKeyCode::Delete);
            }
        };
        revoke(&mut rt);
        let request = (
            Op::PermissionsRevoke,
            json!({"method":"permissions.revoke", "params":{"id":"grt_02","module":"cerebellum"}}),
        );
        assert_eq!(requests(&rt), std::slice::from_ref(&request));
        assert_eq!(crate::gate::take_authorized().len(), 1);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.description.as_deref() == Some("Revoking…"))
        );

        land(&mut rt, Ok(br#"{"result":{"outcome":"pending"}}"#.to_vec()));
        assert!(top_of(&rt, "Revoke pending").is_some());
        let read = (
            Op::PermissionsList,
            json!({"method":"permissions.list_all",
                "params":{"clientFeatures":["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions", "permissions-catalog-state", "permissions-went-back", "permissions-sign"]}}),
        );
        assert_eq!(requests(&rt), [request.clone(), read.clone()]);
        let after = away(|rows| {
            rows[1]["revoke_pending"] = json!({"requested_at_ms": READ_AT});
        });
        land(
            &mut rt,
            Ok(serde_json::to_vec(&json!({"result": after})).unwrap()),
        );
        assert!(top_of(&rt, "Whole computer").is_some(), "the row stays");
        assert!(
            rect_of(&rt, "permission-saved-2-0").is_none(),
            "the line over the rows already says that the revoke waits"
        );
        assert!(top_of(&rt, "Revoke pending").is_some());
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("permission-revoke-2-0") && !e.focusable)
        );
        revoke(&mut rt);
        assert_eq!(requests(&rt), [request, read], "nothing goes twice");
    }
}
