//! Window tests of the cost of a key that is shared with the person's other
//! computers: the exact request, the versions of a key that began to sync
//! while its dialog was open, every refusal, and the sentence that says what
//! the key's calls do to the spending limits. Requests are recorded and
//! answered here; none goes anywhere.

use alfonso_core::sign_ins::cost::{Choice, SAVE_COST, face};
use alfonso_core::views::Component;
use alfonso_core::wire::connectors::cost::Unit;
use rune::{Key, Runtime};
use serde_json::{Value, json};

use super::super::{cost_dialog, cost_edit, wants_limits};
use super::cost_dialog::{
    change_cost, choice, dialog, element, focused, key, metered, open, press, words,
};
use super::cost_save::take_answers;
use super::cost_transport::{
    KEY, bytes, expand_row, issue_list, list, listed_key, transport, windows,
};
use super::uncounted::report;
use crate::holder::pane_key;
use crate::screen_tests::{physical_return, rect_of, settle};
use crate::state::App;

const COVERED: &str = "key-cost-choice-covered";
const SAVE: &str = cost_edit::SAVE;

/// The listed key as a shared one whose cost nobody has said, with one
/// version for each of `versions`.
fn shared(versions: &[(&str, u64)]) -> Value {
    let mut row = unshared();
    let items: Vec<_> = versions
        .iter()
        .map(|(item, version)| {
            json!({
                "item_id": item.repeat(32), "version": version, "owner": "a".repeat(32),
                "created_at_ms": 1, "in_use": true,
            })
        })
        .collect();
    row["sync"] = json!({"items": items});
    row
}

fn unshared() -> Value {
    let mut row = listed_key();
    let members = row.as_object_mut().unwrap();
    for cost in ["charge_basis", "charge_basis_source", "charge_allowance"] {
        members.remove(cost);
    }
    row
}

fn costing(mut row: Value, amount: &str) -> Value {
    row["charge_basis"] = json!("metered_api");
    row["charge_basis_source"] = json!("override");
    row["charge_allowance"] = json!({"amount": amount, "unit": "usd"});
    row
}

/// The key's row, open in the first window.
fn row(listed: Value) -> Runtime<App> {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        expand_row(s, tx, listed);
    });
    settle(&mut rt, 3);
    rt
}

/// The dialog over the shared key with "Covered by a plan" saved once.
fn saved() -> Runtime<App> {
    let mut rt = row(shared(&[("1", 1)]));
    open(&mut rt);
    press(&mut rt, COVERED);
    let _ = crate::gate::take_authorized();
    press(&mut rt, SAVE);
    rt
}

fn sent(rt: &mut Runtime<App>) -> usize {
    transport(&mut rt.state).saves.len()
}

/// Answers the one save that went with `reply`, and returns what it asked.
fn answer(rt: &mut Runtime<App>, reply: Value) -> Value {
    let save = transport(&mut rt.state).saves.remove(0);
    assert_eq!(sent(rt), 0, "one save went");
    let params = serde_json::from_slice::<Value>(&save.request().2).unwrap()["params"].clone();
    assert!(save.answer(Ok(bytes(reply))));
    take_answers(rt);
    params
}

/// The vault's recorded refusal of a shared key's allowance.
fn recorded(code: &str) -> Value {
    let samples: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/sync-change-sets-v1.2/billing.json"
    ))
    .unwrap();
    samples["allowance"][code]["response"].clone()
}

fn covered(items: Value) -> Value {
    json!({
        "op": "admin.set_charge_basis", "v": 3, "credential_id": KEY,
        "charge_basis": "subscription_included", "items": items,
    })
}

fn item(item: &str, version: u64) -> Value {
    json!({"item_id": item.repeat(32), "version": version})
}

/// Presses Tab until the keyboard is on `target`.
fn tab_to(rt: &mut Runtime<App>, target: &str) {
    for _ in 0..80 {
        if focused(rt).as_deref() == Some(target) {
            return;
        }
        key(rt, Key::Tab);
    }
    panic!("Tab never reached {target}, but {:?}", focused(rt));
}

#[test]
fn a_shared_keys_cost_goes_from_its_row_to_the_vault_by_keyboard_alone() {
    let (mut rt, _) = windows();
    rt.update(|s, _| list(s, vec![shared(&[("2", 3), ("1", 1)])]));
    take_answers(&mut rt);
    let window = rt.state.windows.first_id();
    let (pane, _) = rt
        .state
        .shown_panes(window)
        .into_iter()
        .find(|(_, component)| *component == Component::SignIns)
        .expect("the first window shows Sign-ins & keys");
    tab_to(&mut rt, &pane_key(pane));
    key(&mut rt, Key::Home);
    key(&mut rt, Key::Enter);
    let button = change_cost(&rt);
    tab_to(&mut rt, &button);
    key(&mut rt, Key::Enter);
    assert_eq!(
        words(&rt, cost_dialog::EVERYWHERE).as_deref(),
        Some("This also changes it on your other computers.")
    );
    tab_to(&mut rt, COVERED);
    key(&mut rt, Key::Text(" ".into()));
    assert_eq!(choice(&rt), Choice::CoveredByPlan);
    tab_to(&mut rt, SAVE);
    let _ = crate::gate::take_authorized();
    physical_return(&mut rt);
    settle(&mut rt, 2);
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, SAVE_COST);
    let reply = json!({"result": {"charge_basis": "subscription_included"}});
    // Every version of the row, by its id and not in the row's order.
    assert_eq!(
        answer(&mut rt, reply),
        covered(json!([item("1", 1), item("2", 3)]))
    );
    assert!(dialog(&rt).is_none());
}

#[test]
fn a_key_kept_here_alone_says_nothing_of_other_computers() {
    let mut rt = row(unshared());
    open(&mut rt);
    assert_eq!(words(&rt, cost_dialog::EVERYWHERE), None);
}

/// The vault lists a new key first and starts to sync it a moment later.
#[test]
fn a_new_key_that_began_to_sync_under_its_question_is_saved_with_its_versions() {
    let mut rt = row(unshared());
    rt.update(|s, _| {
        let window = s.windows.first_id();
        assert!(cost_edit::ask(s, window, KEY, "OpenAI".into()));
    });
    settle(&mut rt, 3);
    press(&mut rt, COVERED);
    let drawn = dialog(&rt).unwrap().revision;
    rt.update(|s, tx| {
        issue_list(s, tx, 2);
        list(s, vec![shared(&[("1", 1)])]);
    });
    take_answers(&mut rt);
    let opened = dialog(&rt).unwrap();
    assert!(opened.asks() && opened.ready && opened.notice.is_none());
    assert_eq!(opened.phase, cost_edit::Phase::Editing);
    assert_ne!(opened.revision, drawn, "an older press saves nothing");
    assert_eq!(choice(&rt), Choice::CoveredByPlan);
    press(&mut rt, SAVE);
    let reply = json!({"result": {"charge_basis": "subscription_included"}});
    assert_eq!(answer(&mut rt, reply), covered(json!([item("1", 1)])));
}

#[test]
fn a_key_that_moved_on_at_the_same_cost_asks_for_one_more_press() {
    for code in ["not_found", "statement_outdated"] {
        let mut rt = saved();
        answer(&mut rt, recorded(code));
        let opened = dialog(&rt).unwrap();
        assert_eq!(opened.phase, cost_edit::Phase::Rereading);
        assert_eq!(opened.notice, None);
        press(&mut rt, SAVE);
        assert_eq!(sent(&mut rt), 0, "nothing goes before the list is read");
        list(&mut rt.state, vec![shared(&[("1", 2)])]);
        take_answers(&mut rt);
        assert_eq!(
            words(&rt, cost_dialog::NOTICE).as_deref(),
            Some("This key has just changed. Press Save once more.")
        );
        assert_eq!(choice(&rt), Choice::CoveredByPlan);
        assert!(dialog(&rt).unwrap().ready);
        rt.frame(400.);
        take_answers(&mut rt);
        assert_eq!(sent(&mut rt), 0, "the app sends nothing again by itself");
        let _ = crate::gate::take_authorized();
        press(&mut rt, SAVE);
        assert_eq!(crate::gate::take_authorized().len(), 1);
        assert_eq!(words(&rt, cost_dialog::NOTICE), None);
        let reply = json!({"result": {"charge_basis": "subscription_included"}});
        assert_eq!(answer(&mut rt, reply), covered(json!([item("1", 2)])));
        assert!(dialog(&rt).is_none());
    }
}

#[test]
fn a_cost_changed_on_another_computer_is_shown_and_not_overwritten() {
    for code in ["not_found", "statement_outdated"] {
        let mut rt = saved();
        answer(&mut rt, recorded(code));
        list(&mut rt.state, vec![costing(shared(&[("1", 2)]), "7.50")]);
        take_answers(&mut rt);
        assert_eq!(
            words(&rt, cost_dialog::NOTICE).as_deref(),
            Some("This key\u{2019}s cost was changed on another computer.")
        );
        assert_eq!(choice(&rt), metered("7.50"));
        let opened = dialog(&rt).unwrap();
        assert_eq!(opened.amount.text, "7.50");
        assert_eq!(cost_edit::unit(opened), Unit::Usd);
        assert!(!opened.ready, "the new cost is no change to save");
        press(&mut rt, SAVE);
        assert_eq!(sent(&mut rt), 0);
    }
}

/// What the other computer said can be more than the question can show.
#[test]
fn a_question_answered_on_another_computer_becomes_the_cost_dialog() {
    let mut rt = row(shared(&[("1", 1)]));
    rt.update(|s, _| {
        let window = s.windows.first_id();
        assert!(cost_edit::ask(s, window, KEY, "OpenAI".into()));
    });
    settle(&mut rt, 3);
    press(&mut rt, COVERED);
    press(&mut rt, SAVE);
    answer(&mut rt, recorded("not_found"));
    list(&mut rt.state, vec![costing(shared(&[("1", 2)]), "7.50")]);
    take_answers(&mut rt);
    let opened = dialog(&rt).unwrap();
    assert!(!opened.asks());
    assert_eq!(choice(&rt), metered("7.50"));
    assert!(rect_of(&rt, cost_dialog::AMOUNT).is_some());
}

#[test]
fn a_refusal_that_leaves_nothing_to_save_ends_the_dialog_with_its_words() {
    let error = |code: &str| {
        json!({"result": {"error": {
            "code": code, "class": "permanent", "message": "Update CortexKit on Studio first."
        }}})
    };
    for (reply, words_said) in [
        (
            error("sync_conflict_unresolved"),
            "This key\u{2019}s copies differ between your computers. Close this window and choose which copy to keep first.",
        ),
        (
            error("sync_update_needed"),
            "Update CortexKit on Studio first.",
        ),
    ] {
        let mut rt = saved();
        answer(&mut rt, reply);
        assert_eq!(words(&rt, cost_dialog::NOTICE).as_deref(), Some(words_said));
        assert_eq!(dialog(&rt).unwrap().phase, cost_edit::Phase::Ended);
        assert!(rect_of(&rt, SAVE).is_none());
        assert!(transport(&mut rt.state).has_list(), "the row is read again");
    }

    let mut rt = saved();
    answer(&mut rt, recorded("not_found"));
    list(&mut rt.state, vec![]);
    take_answers(&mut rt);
    assert_eq!(dialog(&rt).unwrap().notice, Some(face::GONE));
    assert!(rect_of(&rt, SAVE).is_none());

    // The list can't be read: nothing says what the key is now.
    let mut rt = saved();
    answer(&mut rt, recorded("not_found"));
    list(&mut rt.state, vec![json!(false)]);
    take_answers(&mut rt);
    assert_eq!(dialog(&rt).unwrap().notice, Some(face::VERSIONS_CHANGED));
}

/// The sentence under "Unknown" comes once Spending Tracker has answered, and
/// nothing on the page moves when it does.
#[test]
fn the_sentence_about_the_limits_comes_without_moving_anything() {
    let mut rt = row(shared(&[("1", 1)]));
    let button = change_cost(&rt);
    let fact = button.replace("-change-cost", "-cost");
    let sentence = button.replace("-change-cost", "-cost-warning");
    assert!(wants_limits(&rt.state));
    let place = rect_of(&rt, &fact).unwrap();
    // The label, the value and the button stand on one line, whether or not
    // the sentence below them has come.
    let line = |rt: &Runtime<App>| {
        let within = |rect: [f32; 4]| {
            rect[1] >= place[1] - 0.5 && rect[1] + rect[3] <= place[1] + place[3] + 0.5
        };
        let text = |words: &str| {
            let mut all = rt.elements().into_iter();
            all.find(|e| e.text.as_deref() == Some(words) && within(e.rect))
                .unwrap_or_else(|| panic!("no {words:?} in the row"))
                .rect
        };
        [text("Cost"), text("Unknown"), rect_of(rt, &button).unwrap()]
    };
    let before = line(&rt);
    let middles = before.map(|[_, y, _, h]| y + h / 2.);
    assert!(
        middles
            .iter()
            .all(|middle| (middle - middles[0]).abs() < 1.),
        "label, value and button are apart: {before:?}"
    );
    assert_eq!(words(&rt, &sentence), None);
    for (keys, said) in [
        (
            json!([{"credential_id": KEY, "calls_this_month": 12}]),
            "Calls through this key don\u{2019}t count toward your spending limits until you say how it is paid.",
        ),
        (
            json!([]),
            "Until you say how this key is paid, calls to a known provider\u{2019}s models count toward your spending limits at the public price.",
        ),
    ] {
        rt.update(|s, _| report(s, keys));
        settle(&mut rt, 3);
        let shown = element(&rt, &sentence);
        assert_eq!(shown.text.as_deref(), Some(said));
        assert_eq!(rect_of(&rt, &fact), Some(place));
        assert_eq!(line(&rt), before);
        assert!(shown.rect[1] >= before[1][1] + before[1][3], "{shown:?}");
        let bottom = |rect: [f32; 4]| rect[1] + rect[3];
        assert!(
            bottom(shown.rect) <= bottom(place) + 0.5,
            "it stays in its row"
        );
    }
}

#[test]
fn a_question_says_the_same_about_the_limits() {
    let mut rt = row(shared(&[("1", 1)]));
    rt.update(|s, _| {
        let window = s.windows.first_id();
        assert!(cost_edit::ask(s, window, KEY, "OpenAI".into()));
    });
    settle(&mut rt, 3);
    assert_eq!(words(&rt, cost_dialog::LIMITS), None);
    let place = rect_of(&rt, COVERED);
    rt.update(|s, _| report(s, json!([])));
    settle(&mut rt, 3);
    let said = words(&rt, cost_dialog::LIMITS).expect("the limits were read");
    assert!(said.starts_with("Until you say how this key is paid"));
    assert_eq!(rect_of(&rt, COVERED), place);
}

/// The limits are read only while the page says something of them.
#[test]
fn the_limits_are_read_for_a_key_with_an_unknown_cost_alone() {
    let mut rt = row(costing(shared(&[("1", 1)]), "5.00"));
    assert!(!wants_limits(&rt.state), "its cost is known");
    rt.update(|s, tx| {
        issue_list(s, tx, 2);
        list(s, vec![shared(&[("1", 2)])]);
    });
    take_answers(&mut rt);
    assert!(wants_limits(&rt.state));
    rt.update(|s, _| {
        for id in s.windows.ids() {
            s.show_view_in(id, "Analytics");
        }
    });
    settle(&mut rt, 2);
    assert!(!wants_limits(&rt.state), "the page is out of sight");
}
