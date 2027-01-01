//! Revoking this computer's email rows keeps the path every permission
//! takes: the reached row, the input gate and its computer check, and the
//! one `permissions.revoke` by module and id. A press stands only for the
//! row it was made on: a list that replaces, changes, doubles or drops that
//! row before the check answers sends nothing, and a revoke still on its
//! way never touches the row that took its place.

use super::tests::{SUMMARY, confirm_last, record_checks, summaries};
use super::*;
use crate::holder::pane_key;
use crate::panes::device_approvals::calls::{Calls, land, requests};
use crate::screen_tests::{click, rect_of, settle, window_of};
use alfonso_core::gate::Gate;
use alfonso_core::model::Source;
use alfonso_core::wire::Op;
use alfonso_core::wire::permissions::inventory;
use rune::Runtime;
use serde_json::{Value, json};

/// The pinned email list: two Apple Mail rows and three Gmail rows, on
/// two connections that share one sign-in.
fn served() -> Value {
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-email-scope-v1/served-list-new-reader.json"
    ))
    .unwrap();
    recorded["reply"].clone()
}

/// `reply` with the Gmail row `id` changed by `change`.
fn changing(reply: &Value, id: &str, change: impl FnOnce(&mut Value)) -> Value {
    let mut reply = reply.clone();
    reply["version"] = "a later list".into();
    let row = reply["modules"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .flat_map(|module| module["grants"].as_array_mut().unwrap().iter_mut())
        .find(|row| row["id"] == id)
        .unwrap();
    change(row);
    reply
}

fn plexus(reply: &mut Value) -> &mut Value {
    reply["modules"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|module| module["module"] == "plexus")
        .unwrap()
}

/// The email list in the pane alone, holding the keyboard, with requests
/// recorded, a settled gate and the computer check on a recorded link.
fn with_email_rows() -> Runtime<App> {
    let mut rt = window_of((900., 700.));
    rt.update(|s, tx| {
        s.model.source = Source::Live;
        s.data.permissions.apply_read(inventory(&served()));
        crate::pane_outside(s, Component::Permissions);
        s.computer_calls = Some(Calls::default());
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    record_checks(&mut rt);
    rt
}

/// Where the pane lists the row `id` now.
fn place(rt: &Runtime<App>, id: &str) -> usize {
    let held = &rt.state.data.permissions;
    (0..)
        .map_while(|at| {
            rules::picked(held, None, Default::default(), Some(at)).map(|row| (at, row))
        })
        .find(|(_, row)| row.id == id)
        .map(|(at, _)| at)
        .unwrap_or_else(|| panic!("the pane lists {id}"))
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

/// The arrows reach the row `id`.
fn reach(rt: &mut Runtime<App>, id: &str) {
    let at = place(rt, id);
    press(rt, Key::Home);
    for _ in 0..at {
        press(rt, Key::Down);
    }
}

fn revoke_of(id: &str) -> (Op, Value) {
    (
        Op::PermissionsRevoke,
        json!({"method": "permissions.revoke", "params": {"id": id, "module": "plexus"}}),
    )
}

#[test]
fn email_replies_row_and_revoke_check_name_the_inbox() {
    let mut rt = with_email_rows();
    rt.update(|s, _| {
        s.data
            .permissions
            .apply_read(inventory(&super::scenes::replies()));
    });
    let title = "Reply to emails sent to billing@example.test";
    let has_title = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(title))
    };
    for _ in 0..120 {
        if has_title(&rt) {
            break;
        }
        rt.frame(1. / 60.);
    }
    assert!(has_title(&rt), "the replies title is drawn");
    reach(&mut rt, "gmail-replies");
    press(&mut rt, Key::Delete);
    assert_eq!(
        summaries(&mut rt),
        [(format!("Revoke permission: {title}"), false)]
    );
    assert!(requests(&rt).is_empty());
}

/// How a later list differs from the pinned one.
type Later = Box<dyn Fn(&Value) -> Value>;

/// A Gmail row's revoke is pressed, and before its computer check answers
/// a list arrives that replaces the row with another id, changes it under
/// the same id, adds a row Plexus sent with the same id that can't be read,
/// or comes without Plexus. The check's answer then sends nothing, and a
/// row that took the place needs a press of its own.
#[test]
fn a_press_on_an_email_row_never_reaches_what_a_later_list_shows() {
    let cases: [(&str, Later); 4] = [
        (
            "superseded",
            Box::new(|reply| {
                changing(reply, "gmail-exact", |row| row["id"] = "gmail-later".into())
            }),
        ),
        (
            "stale",
            Box::new(|reply| {
                changing(reply, "gmail-exact", |row| {
                    row["email_scope"]["recipients"]["value"] = "Other.Reader@example.test".into();
                })
            }),
        ),
        (
            "duplicate",
            Box::new(|reply| {
                let mut reply = changing(reply, "gmail-exact", |_| {});
                plexus(&mut reply)["grants"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id": "gmail-exact", "scope": "action_rule"}));
                reply
            }),
        ),
        (
            "unavailable",
            Box::new(|reply| {
                let mut reply = changing(reply, "gmail-exact", |_| {});
                let module = plexus(&mut reply);
                module["status"] = "unavailable".into();
                module.as_object_mut().unwrap().remove("grants");
                reply
            }),
        ),
    ];
    for (what, later) in cases {
        let mut rt = with_email_rows();
        reach(&mut rt, "gmail-exact");
        press(&mut rt, Key::Delete);
        assert_eq!(
            summaries(&mut rt).len(),
            1,
            "{what}: the press asks its check"
        );
        let reply = later(&served());
        rt.update(move |s, _| {
            s.data.permissions.apply_read(inventory(&reply));
        });
        settle(&mut rt, 3);
        crate::gate::take_authorized();
        // The answer may find the check already given up: either way it
        // stands for the row it was asked for, which is no longer there.
        super::tests::answer(&mut rt, 0, super::tests::confirmed());
        settle(&mut rt, 3);
        assert_eq!(requests(&rt), [], "{what}: nothing is sent");
        assert!(crate::gate::take_authorized().is_empty(), "{what}");
        let held = &rt.state.data.permissions;
        if let Some(grant) = (0..)
            .map_while(|at| rules::picked(held, None, Default::default(), Some(at)))
            .find(|grant| grant.id == "gmail-exact")
        {
            assert!(
                what != "duplicate" || !rules::revocable(held, &grant),
                "a row another row shares its id with is never revoked alone"
            );
        }
        if what == "superseded" {
            crate::gate::take_attempted();
            reach(&mut rt, "gmail-later");
            press(&mut rt, Key::Delete);
            confirm_last(&mut rt, SUMMARY);
            assert_eq!(requests(&rt), [revoke_of("gmail-later")]);
        }
    }
}

/// A revoke of one id that is still on its way never touches the row a
/// later list shows in its place under a new id: that row has its own
/// Revoke, and the earlier revoke's answer leaves it as it is.
#[test]
fn a_revoke_on_its_way_never_touches_the_row_that_replaced_it() {
    let mut rt = with_email_rows();
    let at = place(&rt, "gmail-exact");
    reach(&mut rt, "gmail-exact");
    let button = rect_of(&rt, &format!("permission-revoke-2-{at}")).expect("Revoke");
    click(&mut rt, button);
    assert_eq!(requests(&rt), [revoke_of("gmail-exact")]);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.description.as_deref() == Some("Revoking…"))
    );
    let reply = changing(&served(), "gmail-exact", |row| {
        row["id"] = "gmail-later".into()
    });
    rt.update(move |s, _| {
        s.data.permissions.apply_read(inventory(&reply));
    });
    settle(&mut rt, 3);
    let later = |rt: &Runtime<App>| {
        let held = &rt.state.data.permissions;
        rules::picked(
            held,
            None,
            Default::default(),
            Some(place(rt, "gmail-later")),
        )
        .unwrap()
    };
    let replacement = later(&rt);
    assert!(rules::revocable(&rt.state.data.permissions, &replacement));
    assert_eq!(rt.state.data.permissions.revoke_of(&replacement), None);
    land(&mut rt, Ok(br#"{"result":{"outcome":"revoked"}}"#.to_vec()));
    settle(&mut rt, 3);
    let held = &rt.state.data.permissions;
    assert_eq!(held.revoke_of(&replacement), None);
    assert!(rules::revocable(held, &later(&rt)));
    let version = "a later list";
    assert_eq!(
        requests(&rt),
        [
            revoke_of("gmail-exact"),
            (
                Op::PermissionsList,
                json!({"method": "permissions.list_all", "params": {
                    "clientFeatures": ["email-scope", "email-scope-replies", "last-read-permissions", "incomplete-permissions", "permissions-catalog-state", "permissions-went-back", "permissions-sign"], "since_version": version,
                }}),
            ),
        ],
        "one read of what changed, never a second revoke"
    );
    assert!(
        rect_of(
            &rt,
            &format!("permission-revoke-2-{}", place(&rt, "gmail-later"))
        )
        .is_some(),
        "the replacement has its own Revoke"
    );
}
