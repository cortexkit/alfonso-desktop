//! Window tests of the cost dialog while Model Catalog has withdrawn its
//! list of AI models and prices: what it says and still offers, that Save
//! sends the request it always sends, and what an open dialog lets go of and
//! gets back. The catalog's refusals are its recorded ones. Requests are
//! recorded and answered here; none goes anywhere.

use alfonso_core::sign_ins::cost::Choice;
use alfonso_core::sign_ins::state::ReadKind;
use alfonso_core::wire::Request;
use alfonso_core::wire::connectors::cost::Unit;
use rune::{Key, Runtime};
use serde_json::{Value, json};

use super::super::cost_edit::Pick;
use super::super::route::Arrival;
use super::super::scenes::withdrawn::refusal;
use super::super::{cost_dialog, cost_edit};
use super::cost_dialog::{
    choice, dialog, element, focused, key, listed, lookup, metered, open, press, request_rates,
    units, words,
};
use super::cost_save::{sample, take_answers};
use super::cost_transport::{
    KEY, bytes, expand_row, issue_list, list, listed_key, listed_key_as, transport, windows,
};
use super::mount_scene;
use crate::screen_tests::{rect_of, settle};
use crate::shown::Shown;
use crate::state::App;

const SIZES: [(f32, f32); 2] = [(980., 640.), (1280., 800.)];
const SET: &str = "CortexKit no longer trusts its list of AI models and prices. You can still set the cost and enter an allowance in US dollars.";
const REMOVED: &str = "If you remove this setting, the cost will be unknown until CortexKit has a verified model list.";
const RECOVERED: &str =
    include_str!("../../../../fixtures/fusiform-plan-prices-trust-v1/recovered.json");

fn prices() -> ReadKind {
    ReadKind::Prices("openai".into())
}

/// Model Catalog refuses the read of the key's provider's prices.
fn withdraw(rt: &mut Runtime<App>) {
    let transport = transport(&mut rt.state);
    let read = transport.take_read(prices());
    transport.enqueue(Arrival::Read(read, Err(refusal())));
    take_answers(rt);
}

/// Model Catalog answers that read, from a list it trusts.
fn trust(rt: &mut Runtime<App>) {
    let transport = transport(&mut rt.state);
    let read = transport.take_read(prices());
    transport.enqueue(Arrival::Read(read, Ok(RECOVERED.as_bytes().to_vec())));
    take_answers(rt);
}

/// The vault's list changes, which asks for the prices again.
fn list_changes(rt: &mut Runtime<App>, notice: u64, row: Value) {
    rt.update(move |s, tx| {
        issue_list(s, tx, notice);
        list(s, vec![row]);
    });
    take_answers(rt);
}

fn withdrawn(rt: &Runtime<App>) -> bool {
    Shown::peek(&rt.state.panes.sign_ins)
        .vault
        .model_list_withdrawn()
}

/// What the window last had a screen reader say.
fn said(rt: &Runtime<App>) -> Option<String> {
    rt.accessibility_tree()
        .nodes
        .iter()
        .filter(|(_, node)| node.live().is_some())
        .find_map(|(_, node)| node.label().map(str::to_owned))
}

/// The unit beside the amount, which stands as words: no menu opens from it
/// and no key reaches it.
fn assert_plain_unit(rt: &Runtime<App>, name: &str) {
    let unit = element(rt, cost_dialog::UNIT);
    assert_eq!(unit.role, "label");
    assert!(!unit.focusable);
    assert_eq!(unit.label, Some(format!("Allowance unit: {name}")));
}

#[test]
fn both_withdrawn_states_fit_both_windows() {
    for size in SIZES {
        for (scene, notice, default_picked) in [
            ("key-cost-withdrawn", SET, false),
            ("key-cost-withdrawn-remove", REMOVED, true),
        ] {
            let mut rt = mount_scene(scene, size);
            settle(&mut rt, 30);
            assert_eq!(words(&rt, cost_dialog::NOTICE).as_deref(), Some(notice));
            let default = element(&rt, cost_dialog::choice_key(Pick::Default));
            assert_eq!(
                default.label.as_deref(),
                Some("Use the default, Remove the cost setting for this key.")
            );
            assert_eq!(choice(&rt) == Choice::Default, default_picked);
            if default_picked {
                assert!(rect_of(&rt, cost_dialog::UNIT).is_none());
            } else {
                assert_plain_unit(&rt, "US dollars");
            }
            for part in [cost_dialog::NOTICE, cost_edit::SAVE] {
                let [x, y, w, h] = rect_of(&rt, part).unwrap();
                assert!(
                    x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1,
                    "{scene} at {size:?}: {part} is out of sight"
                );
            }
        }
    }
}

/// What Save sends for `edit`, made in a dialog opened while the list is
/// withdrawn or trusted, in a window of `size`.
fn saves(is_withdrawn: bool, size: (f32, f32), edit: fn(&mut Runtime<App>)) -> Request {
    let (mut rt, _) = listed();
    rt.set_viewport(size, 1.);
    settle(&mut rt, 2);
    if is_withdrawn {
        withdraw(&mut rt);
    }
    open(&mut rt);
    edit(&mut rt);
    let default_picked = choice(&rt) == Choice::Default;
    assert_eq!(
        words(&rt, cost_dialog::NOTICE).as_deref(),
        match (is_withdrawn, default_picked) {
            (false, _) => None,
            (true, true) => Some(REMOVED),
            (true, false) => Some(SET),
        }
    );
    press(&mut rt, cost_edit::SAVE);
    let saves = &transport(&mut rt.state).saves;
    assert_eq!(saves.len(), 1, "one press saves once");
    let request = saves[0].request().clone();
    let _ = crate::gate::take_authorized();
    request
}

#[test]
fn a_cost_set_by_hand_saves_the_same_request_as_with_a_trusted_list() {
    let edits: [fn(&mut Runtime<App>); 3] = [
        |rt| press(rt, cost_dialog::choice_key(Pick::Covered)),
        |rt| press(rt, cost_dialog::choice_key(Pick::Default)),
        |rt| {
            let amount = cost_dialog::AMOUNT;
            rt.update(move |_, tx| crate::ui::focus(tx, amount));
            settle(rt, 1);
            key(rt, Key::Backspace);
            assert_eq!(choice(rt), metered("1.2"));
        },
    ];
    for size in SIZES {
        for edit in edits {
            assert!(saves(true, size, edit) == saves(false, size, edit));
        }
    }
}

#[test]
fn a_withdrawal_under_an_open_dialog_drops_the_unsaved_unit_and_its_amount() {
    let (mut rt, _) = listed();
    open(&mut rt);
    let rates = transport(&mut rt.state).take_exact(&lookup());
    assert!(rates.answer(Ok(bytes(request_rates()))));
    take_answers(&mut rt);
    assert_eq!(units(&rt), ["US dollars", "Requests"]);
    let window = rt.state.windows.first_id();
    rt.update(move |s, _| cost_edit::pick_unit(s, window, Unit::Request));
    settle(&mut rt, 2);
    press(&mut rt, cost_dialog::UNIT);
    assert!(rt.state.windows.first().menu.is_some());

    withdraw(&mut rt);
    assert_eq!(words(&rt, cost_dialog::NOTICE).as_deref(), Some(SET));
    assert!(said(&rt).is_some_and(|said| said.starts_with(SET)));
    assert_plain_unit(&rt, "US dollars");
    assert!(rt.state.windows.first().menu.is_none(), "the menu stayed");
    assert_eq!(focused(&rt).as_deref(), Some(cost_dialog::AMOUNT));
    assert_eq!(choice(&rt), metered(""), "the amount meant requests");
    assert!(!dialog(&rt).unwrap().ready);
    // A menu that was already on its way to a pick changes nothing.
    rt.update(move |s, _| cost_edit::pick_unit(s, window, Unit::Request));
    settle(&mut rt, 2);
    assert_eq!(choice(&rt), metered(""));

    // Another refusal is no news to say.
    let before = said(&rt);
    list_changes(&mut rt, 2, listed_key());
    withdraw(&mut rt);
    assert_eq!(said(&rt), before);
    assert_eq!(words(&rt, cost_dialog::NOTICE).as_deref(), Some(SET));

    // Trusted again: the dialog asks for the units once and has its menu
    // back. The amount stays empty.
    assert!(!transport(&mut rt.state).has_exact(&lookup()));
    list_changes(&mut rt, 3, listed_key());
    trust(&mut rt);
    assert!(!withdrawn(&rt));
    assert!(rect_of(&rt, cost_dialog::NOTICE).is_none());
    let rates = transport(&mut rt.state).take_exact(&lookup());
    assert!(!transport(&mut rt.state).has_exact(&lookup()));
    assert!(rates.answer(Ok(bytes(request_rates()))));
    take_answers(&mut rt);
    assert_eq!(units(&rt), ["US dollars", "Requests"]);
    assert_eq!(element(&rt, cost_dialog::UNIT).role, "button");
    assert_eq!(choice(&rt), metered(""));
}

#[test]
fn a_saved_allowance_keeps_its_units_words_and_its_amount_can_be_saved() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        expand_row(s, tx, listed_key_as(KEY, "1000", "request"));
    });
    settle(&mut rt, 3);
    withdraw(&mut rt);
    open(&mut rt);
    assert_plain_unit(&rt, "Requests");
    let amount = cost_dialog::AMOUNT;
    rt.update(move |_, tx| crate::ui::focus(tx, amount));
    settle(&mut rt, 1);
    key(&mut rt, Key::Text("0".into()));
    assert!(dialog(&rt).unwrap().ready);
    press(&mut rt, cost_edit::SAVE);
    let saves = &transport(&mut rt.state).saves;
    let body: Value = serde_json::from_slice(&saves[0].request().2).unwrap();
    assert_eq!(
        body["params"]["allowance"],
        json!({"amount": "10000", "unit": "request"})
    );
    assert_eq!(saves.len(), 1);
    let _ = crate::gate::take_authorized();
}

/// The read an opening sends of its own is a read of the catalog like any
/// other: its refusal withdraws the list for the whole page.
#[test]
fn the_dialogs_own_read_can_be_the_one_refused() {
    let (mut rt, _) = listed();
    open(&mut rt);
    let read = transport(&mut rt.state).take_exact(&lookup());
    assert!(read.answer(Err(refusal())));
    take_answers(&mut rt);
    assert!(withdrawn(&rt));
    assert_eq!(words(&rt, cost_dialog::NOTICE).as_deref(), Some(SET));

    // The price read asked before that refusal can't undo it.
    trust(&mut rt);
    assert!(withdrawn(&rt));
}

#[test]
fn a_refused_saves_own_notice_stands_in_place_of_the_withdrawals() {
    let (mut rt, _) = listed();
    open(&mut rt);
    press(&mut rt, cost_dialog::choice_key(Pick::Covered));
    press(&mut rt, cost_edit::SAVE);
    let save = transport(&mut rt.state).saves.remove(0);
    assert!(save.answer(Ok(sample("careful_desktop_declined"))));
    take_answers(&mut rt);
    let declined = Some("The change was declined. Nothing changed.");
    assert_eq!(words(&rt, cost_dialog::NOTICE).as_deref(), declined);
    let before = said(&rt);

    withdraw(&mut rt);
    assert!(withdrawn(&rt));
    assert_eq!(words(&rt, cost_dialog::NOTICE).as_deref(), declined);
    assert_eq!(said(&rt), before, "a notice that isn't shown was said");
    assert!(dialog(&rt).unwrap().ready, "the choice can still be saved");
    let _ = crate::gate::take_authorized();
}
