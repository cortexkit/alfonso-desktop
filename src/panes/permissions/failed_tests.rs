//! A failed removal keeps the warning and the remaining computer states visible,
//! without offering a second removal or leaving the ordinary answer times on the card.

use super::*;
use crate::holder::pane_key;
use crate::panes::device_approvals::calls::{Calls, requests};
use crate::screen_tests::{settle, window_at_scale};
use alfonso_core::gate::Gate;
use alfonso_core::model::Source;
use alfonso_core::panes::permissions::FAILED_ELSEWHERE;
use alfonso_core::wire::permissions::inventory;
use rune::{ElementInfo, Runtime};
use serde_json::{Value, json};

/// The local Desktop's recorded read of a removal everywhere that ended as
/// failed: Cedar, this computer, and Juniper, which applied the grant.
const FAILED: &str = include_str!(
    "../../../fixtures/permissions-fleet-v1.7/served-list-kept-failed-local-desktop.json"
);

/// The same failure over five computers whose answers to the grant differ.
const MIXED: &str = include_str!(
    "../../../fixtures/permissions-fleet-v1.7/served-list-kept-failed-mixed-local-desktop.json"
);

/// What the failed card says about the removal this computer confirmed.
const SUMMARY: &str = "Removed on this computer.";

/// The usual window and a narrow one.
const SIZES: [(f32, f32); 2] = [(1280., 800.), (420., 800.)];

fn recording(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// A window `size` points big at `scale` showing the Permissions pane
/// alone over `reply` from `fixture`'s time, with requests recorded and
/// the pane holding the keyboard, drawn until the failure's summary shows.
fn failed_pane(fixture: &Value, reply: Value, size: (f32, f32), scale: f32) -> Runtime<App> {
    let now = fixture["now_ms"].as_i64().unwrap();
    let mut rt = window_at_scale(size, scale);
    rt.update(move |s, tx| {
        s.model.source = Source::Live;
        s.model.now = now;
        s.data.apply_permission_inventory(inventory(&reply));
        crate::pane_outside(s, Component::Permissions);
        s.computer_calls = Some(Calls::default());
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(2), false);
    });
    for _ in 0..90 {
        if count(&rt, SUMMARY) > 0 {
            break;
        }
        rt.frame(1. / 60.);
    }
    assert_eq!(
        count(&rt, SUMMARY),
        1,
        "{size:?}: the summary is drawn once"
    );
    // One more frame, for a list that lays its rows out for the width its
    // first frame measured.
    settle(&mut rt, 2);
    rt
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn element(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// The drawn elements that read exactly `words`.
fn reading(rt: &Runtime<App>, words: &str) -> Vec<ElementInfo> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .collect()
}

fn count(rt: &Runtime<App>, words: &str) -> usize {
    reading(rt, words).len()
}

/// Whether any drawn words or spoken label contain `part`.
fn mentions(rt: &Runtime<App>, part: &str) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting
            && [&e.text, &e.label, &e.description]
                .into_iter()
                .any(|words| words.as_deref().is_some_and(|words| words.contains(part)))
    })
}

/// The identity of the first permission listed.
fn first(rt: &Runtime<App>) -> Identity {
    rt.state.data.permissions.inventory.as_ref().unwrap().grants[0]
        .identity()
        .unwrap()
}

/// Nothing was sent and no review opened.
fn assert_nothing_done(rt: &Runtime<App>, what: &str) {
    assert!(requests(rt).is_empty(), "{what}: {:?}", requests(rt));
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "{what}: a dialog opened"
    );
}

#[test]
fn permission_card_failed_removal_names_the_computers_that_may_keep_access() {
    let fixture = recording(FAILED);
    for size in SIZES {
        let rt = failed_pane(&fixture, fixture["reply"].clone(), size, 1.);
        let summary = reading(&rt, SUMMARY);
        let message = reading(&rt, FAILED_ELSEWHERE);
        assert_eq!((summary.len(), message.len()), (1, 1), "{size:?}");
        assert!(!summary[0].text_cut && !message[0].text_cut, "{size:?}");
        assert!(mentions(&rt, "Juniper may still have access"));
        assert!(!mentions(&rt, "Applied"));
        assert!(!mentions(&rt, "Answered at"));
        assert!(element(&rt, &shared::disclosure_key(2, &first(&rt))).is_none());
        assert!(element(&rt, &shared::review_key(2, &first(&rt))).is_none());
        assert_nothing_done(&rt, "failed removal");
    }
}

#[test]
fn permission_card_failed_removal_keeps_unknown_and_ended_computers_distinct() {
    let fixture = recording(MIXED);
    for size in SIZES {
        let rt = failed_pane(&fixture, fixture["reply"].clone(), size, 1.);
        for words in [
            "Juniper: Expired",
            "Birch: Superseded",
            "Maple may still have access",
            "Alder hasn’t answered yet",
        ] {
            assert!(mentions(&rt, words), "{size:?}: {words}");
        }
        assert!(!mentions(&rt, "Answered at"));
        assert_nothing_done(&rt, "mixed failed removal");
    }
}

#[test]
fn permission_card_return_and_revoke_shortcuts_do_nothing_on_failed_removal() {
    let fixture = recording(FAILED);
    let mut rt = failed_pane(&fixture, fixture["reply"].clone(), SIZES[0], 1.);
    let key = shared::card_key(2, &first(&rt));
    let before = element(&rt, &key).unwrap().rect;
    press(&mut rt, Key::Down);
    for key in [
        Key::Enter,
        Key::Text(" ".into()),
        Key::Text("x".into()),
        Key::Delete,
        Key::Backspace,
    ] {
        press(&mut rt, key);
    }
    assert_eq!(element(&rt, &key).unwrap().rect, before);
    assert!(mentions(&rt, "Juniper may still have access"));
    assert_nothing_done(&rt, "after the keys");
}

#[test]
fn an_ordinary_permission_beside_a_failure_keeps_its_revoke() {
    let fixture = recording(FAILED);
    let mut reply = fixture["reply"].clone();
    reply["modules"][0]["grants"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id": "notes", "module": "plexus",
            "holder": {"kind": "agent", "agent_id": "agent-alf"},
            "subject_label": "Notes", "scope_label": "read your notes",
            "granted_at_ms": 1_000_000,
        }));
    let rt = failed_pane(&fixture, reply, SIZES[0], 1.);
    let revoke: Vec<ElementInfo> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("permission-revoke-2-"))
        })
        .collect();
    assert_eq!(
        revoke.len(),
        1,
        "only the ordinary permission offers Revoke"
    );
    assert_eq!(revoke[0].role, "button");
    let label = revoke[0].label.as_deref().unwrap();
    assert_eq!(label, "Revoke: Notes, Read your notes");
    assert!(!mentions(&rt, "Revoke\u{2026}"));
    assert_nothing_done(&rt, "beside an ordinary permission");
}
