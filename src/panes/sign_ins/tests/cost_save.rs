//! Window tests of the cost dialog's Save: the one exact request a fresh
//! press sends through the input gate, what the vault's answer does, and
//! every way a press, a check or an answer that no longer holds sends
//! nothing. Requests are recorded and answered here; none goes anywhere.

use alfonso_core::gate::{DWELL, Press};
use alfonso_core::sign_ins::cost::{Choice, SAVE_COST, face};
use alfonso_core::wire::{self, Op, Request};
use rune::accesskit::Action;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use super::super::{cost_dialog, cost_edit, route};
use super::cost_dialog::{
    change_cost, choice, dialog, listed, lookup, open, press, request_rates, units, words,
};
use super::cost_transport::{
    KEY, RecordedRequest, bytes, failed_call, issue_list, list, listed_key, transport,
};
use crate::screen_tests::{click, physical_return, press_return, rect_of, settle};
use crate::shown::Shown;
use crate::source::screen_reader::Recorder;
use crate::state::App;
use alfonso_core::wire::Link;

const COVERED: &str = "key-cost-choice-covered";
const SAVE: &str = cost_edit::SAVE;

/// The reply `name` from the vault's recorded charge-basis samples.
pub(super) fn sample(name: &str) -> Vec<u8> {
    let samples: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/charge-basis-v1.1/admin.json"
    ))
    .unwrap();
    bytes(samples[name]["reply"].clone())
}

/// The one request Save may send for "Covered by a plan" on the listed key:
/// the operator's charge-basis edit naming the key's id and saving.
fn covered_request() -> Request {
    wire::request(
        Op::VaultOperator,
        &json!({
            "op": "admin.set_charge_basis",
            "v": 3,
            "credential_id": KEY,
            "incarnation": "00000000000000000000000000000001",
            "charge_basis": "subscription_included",
        }),
    )
}

/// Takes the one save sent, which must be exactly `expected`.
fn saved(rt: &mut Runtime<App>, expected: &Request) -> RecordedRequest {
    let saves = &mut transport(&mut rt.state).saves;
    assert_eq!(saves.len(), 1, "exactly one save went");
    let save = saves.remove(0);
    let (target, identity, body) = save.request();
    assert_eq!(*target, expected.0);
    assert_eq!(*identity, expected.1);
    let json = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).unwrap();
    assert_eq!(json(body), json(&expected.2));
    save
}

fn sent(rt: &mut Runtime<App>) -> usize {
    transport(&mut rt.state).saves.len()
}

fn editors(rt: &Runtime<App>) -> (usize, usize) {
    Shown::peek(&rt.state.panes.sign_ins).cost.editors()
}

/// Polls the place so a recorded answer is taken, then draws.
pub(super) fn take_answers(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        route::poll(s, tx);
    });
    settle(rt, 3);
}

/// The dialog open with "Covered by a plan" picked, ready to save.
fn covered() -> Runtime<App> {
    let (mut rt, _) = listed();
    open(&mut rt);
    press(&mut rt, COVERED);
    assert_eq!(choice(&rt), Choice::CoveredByPlan);
    assert!(dialog(&rt).unwrap().ready);
    let _ = crate::gate::take_authorized();
    rt
}

fn authorized_saves() -> usize {
    let passed = crate::gate::take_authorized();
    assert!(passed.iter().all(|operation| operation.kind == SAVE_COST));
    passed.len()
}

fn answer_under_another_dialog(reply: Result<Vec<u8>, subc_client_rs::CallError>) -> Runtime<App> {
    use crate::dialog::Dialog;
    let mut rt = covered();
    press(&mut rt, SAVE);
    let save = saved(&mut rt, &covered_request());
    rt.update(|s, tx| {
        s.cover_with_reader(
            tx.window_key(),
            Dialog::SettingsProtection("lock".into()),
            None,
        );
    });
    assert!(save.answer(reply));
    take_answers(&mut rt);
    assert!(matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::SettingsProtection(_))
    ));
    rt.update(|s, tx| s.close_dialog(tx.window_key()));
    take_answers(&mut rt);
    assert_eq!(sent(&mut rt), 0);
    assert_eq!(authorized_saves(), 1);
    rt
}

#[test]
fn a_covered_cost_save_closes_only_its_own_dialog_on_success() {
    let rt = answer_under_another_dialog(Ok(sample("careful_desktop_confirmed")));
    assert!(
        dialog(&rt).is_none(),
        "a completed save must not return as Saving"
    );
    assert_eq!(editors(&rt), (0, 0));
}

#[test]
fn a_covered_cost_save_stays_editable_after_a_decline() {
    let rt = answer_under_another_dialog(Ok(sample("careful_desktop_declined")));
    let opened = dialog(&rt).unwrap();
    assert_eq!(opened.phase, cost_edit::Phase::Editing);
    assert!(opened.ready);
    assert_eq!(
        opened.notice,
        Some("The change was declined. Nothing changed.")
    );
}

#[test]
fn a_covered_cost_save_surfaces_a_lost_reply() {
    let rt = answer_under_another_dialog(Err(failed_call()));
    let opened = dialog(&rt).unwrap();
    assert_eq!(opened.phase, cost_edit::Phase::Ended);
    assert!(opened.notice.unwrap().contains("didn’t confirm"));
    assert!(rect_of(&rt, SAVE).is_none());
}

/// Covers the first window's cost dialog with another dialog, which stays
/// on top until [`uncover`].
fn cover(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        s.cover_with_reader(
            tx.window_key(),
            crate::dialog::Dialog::SettingsProtection("lock".into()),
            None,
        );
    });
    settle(rt, 2);
}

fn uncover(rt: &mut Runtime<App>) {
    assert!(matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(crate::dialog::Dialog::SettingsProtection(_))
    ));
    rt.update(|s, tx| s.close_dialog(tx.window_key()));
    take_answers(rt);
}

/// Sign-ins & keys' route to the vault moves to another connection.
fn reconnect(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        transport(s).epoch = Some(2);
        route::poll(s, tx);
    });
    settle(rt, 2);
}

#[test]
fn a_covered_save_hears_a_connection_change_once_it_is_on_top_again() {
    let mut rt = covered();
    press(&mut rt, SAVE);
    let save = saved(&mut rt, &covered_request());
    cover(&mut rt);
    reconnect(&mut rt);
    uncover(&mut rt);
    let opened = dialog(&rt).unwrap();
    assert_eq!(opened.phase, cost_edit::Phase::Ended);
    assert_eq!(
        opened.notice,
        Some(
            "The vault didn\u{2019}t confirm the change. Check the key\u{2019}s current cost before trying again."
        )
    );
    assert!(rect_of(&rt, SAVE).is_none());
    // The answer from the old connection settles nothing again.
    assert!(transport(&mut rt.state).answer_late(save, Ok(sample("careful_desktop_confirmed"))));
    take_answers(&mut rt);
    assert!(dialog(&rt).is_some());
    assert_eq!(editors(&rt), (0, 0));
    assert_eq!(sent(&mut rt), 0);
    assert_eq!(authorized_saves(), 1);
}

#[test]
fn a_covered_dialog_with_nothing_saved_closes_after_a_connection_change() {
    let (mut rt, _) = listed();
    open(&mut rt);
    press(&mut rt, COVERED);
    cover(&mut rt);
    reconnect(&mut rt);
    assert_eq!(editors(&rt), (0, 0), "the old connection's opening is gone");
    uncover(&mut rt);
    assert!(
        dialog(&rt).is_none(),
        "nothing it showed can be saved on the new connection"
    );
    assert_eq!(sent(&mut rt), 0);
}

#[test]
fn a_held_save_does_not_follow_the_choice_away_and_back() {
    let mut rt = covered();
    let rect = rect_of(&rt, SAVE).unwrap();
    let [x, y, w, h] = rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    assert_eq!(sent(&mut rt), 0);
    rt.update(|s, tx| cost_edit::pick(s, cost_edit::Pick::Default, tx));
    settle(&mut rt, 2);
    assert_eq!(choice(&rt), Choice::Default);
    rt.update(|s, tx| cost_edit::pick(s, cost_edit::Pick::Covered, tx));
    settle(&mut rt, 2);
    assert_eq!(choice(&rt), Choice::CoveredByPlan);
    assert!(dialog(&rt).unwrap().ready);
    assert_eq!(rect_of(&rt, SAVE), Some(rect));
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert_eq!(sent(&mut rt), 0);
    assert_eq!(authorized_saves(), 0);
    rt.frame(1.);
    press(&mut rt, SAVE);
    saved(&mut rt, &covered_request());
    assert_eq!(authorized_saves(), 1);
}

#[test]
fn closing_while_saving_keeps_the_key_reserved_until_a_new_list_answers() {
    let mut rt = covered();
    press(&mut rt, SAVE);
    let save = saved(&mut rt, &covered_request());
    press(&mut rt, cost_dialog::CANCEL);
    assert!(dialog(&rt).is_none());
    assert_eq!(editors(&rt), (0, 1));
    rt.update(|s, tx| cost_edit::open(s, KEY, String::new(), tx));
    settle(&mut rt, 2);
    assert!(dialog(&rt).is_none());
    assert!(save.answer(Ok(sample("careful_desktop_confirmed"))));
    take_answers(&mut rt);
    assert!(dialog(&rt).is_none());
    assert!(transport(&mut rt.state).has_list());
    assert!(rect_of(&rt, &change_cost(&rt)).is_none());
    let mut row = listed_key();
    row["charge_basis"] = json!("subscription_included");
    row.as_object_mut().unwrap().remove("charge_allowance");
    list(&mut rt.state, vec![row]);
    take_answers(&mut rt);
    open(&mut rt);
    assert_eq!(choice(&rt), Choice::CoveredByPlan);
    assert!(!dialog(&rt).unwrap().ready);
    assert_eq!(sent(&mut rt), 0);
    assert_eq!(authorized_saves(), 1);
}

#[test]
fn a_fresh_save_sends_its_exact_request_once_and_rereads_the_list() {
    let mut rt = covered();
    press(&mut rt, SAVE);
    let save = saved(&mut rt, &covered_request());
    assert_eq!(authorized_saves(), 1, "the press passed the gate once");
    let opened = dialog(&rt).unwrap();
    assert_eq!(opened.phase, cost_edit::Phase::Saving);
    assert_eq!(words(&rt, SAVE).as_deref(), Some(face::SAVING));
    assert_eq!(
        words(&rt, cost_dialog::CANCEL).as_deref(),
        Some(face::CLOSE),
        "closing leaves the save to finish"
    );
    assert!(
        rect_of(&rt, &change_cost(&rt)).is_none(),
        "the row offers no change while the save is unanswered"
    );

    // Neither another press nor a poll sends it again.
    press(&mut rt, SAVE);
    take_answers(&mut rt);
    assert_eq!(sent(&mut rt), 0);
    assert!(!transport(&mut rt.state).has_list());

    assert!(save.answer(Ok(sample("careful_desktop_confirmed"))));
    take_answers(&mut rt);
    assert!(
        dialog(&rt).is_none(),
        "an acknowledged save closes its dialog"
    );
    assert_eq!(editors(&rt), (0, 0));
    assert!(
        transport(&mut rt.state).has_list(),
        "only the list says what the vault kept"
    );
    assert!(
        rect_of(&rt, &change_cost(&rt)).is_none(),
        "a list issued before the answer can't show the saved setting"
    );
    let mut row = listed_key();
    row["charge_basis"] = json!("subscription_included");
    row.as_object_mut().unwrap().remove("charge_allowance");
    list(&mut rt.state, vec![row]);
    take_answers(&mut rt);
    assert!(rect_of(&rt, &change_cost(&rt)).is_some());
    assert_eq!(sent(&mut rt), 0);
    assert_eq!(authorized_saves(), 0);
}

#[test]
fn a_physical_return_saves_and_a_held_one_or_a_double_click_sends_nothing_more() {
    let mut rt = covered();
    rt.update(|_, tx| crate::ui::focus(tx, SAVE));
    settle(&mut rt, 1);
    // A key held down repeats: a repeat is no press.
    held_return(&mut rt);
    assert_eq!(sent(&mut rt), 0);
    physical_return(&mut rt);
    settle(&mut rt, 2);
    let save = saved(&mut rt, &covered_request());
    held_return(&mut rt);
    assert_eq!(sent(&mut rt), 0);
    assert_eq!(authorized_saves(), 1);

    // The vault's check was declined: the dialog takes a fresh press.
    assert!(save.answer(Ok(sample("careful_desktop_declined"))));
    take_answers(&mut rt);
    assert!(dialog(&rt).unwrap().ready);
    let rect = rect_of(&rt, SAVE).unwrap();
    click(&mut rt, rect);
    click(&mut rt, rect);
    settle(&mut rt, 2);
    saved(&mut rt, &covered_request());
    assert_eq!(authorized_saves(), 1, "a double click is one press");
}

/// Return held down on the person's keyboard: a repeat only.
fn held_return(rt: &mut Runtime<App>) {
    let event = KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    rt.physical_key_input(
        rune::PhysicalInput::Key {
            key: rune::PhysicalKeyCode::Enter,
            mods: Mods::default(),
            text: None,
            consumed_mods: Mods::default(),
            pressed: true,
            repeat: true,
        },
        event,
        None,
    );
    rt.frame(0.);
}

/// Has the first window's computer checks go to a recorded connection on
/// the place's own epoch.
fn record_checks(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 4,
            ready: 4,
        };
        s.data.sign_ins_transport_epoch = Some(1);
        s.screen_reader.recorded = Some(Recorder::new(1));
    });
    settle(rt, 2);
}

fn recorder(rt: &mut Runtime<App>) -> &mut Recorder {
    rt.state.screen_reader.recorded.as_mut().unwrap()
}

fn asked(rt: &mut Runtime<App>) -> Vec<String> {
    recorder(rt)
        .asks
        .iter()
        .map(|asked| asked.summary.clone())
        .collect()
}

/// The computer check takes the keyboard while it confirms; the window
/// then comes back and waits out the gate's dwell before it may save.
fn confirm(rt: &mut Runtime<App>) -> bool {
    rt.update(|s, tx| {
        s.windows.first_mut().gate.unsettle();
        crate::gate::focus(s, false, tx);
    });
    let now = crate::gate::now(&rt.state);
    let waiting = recorder(rt).asks[0].answer(Outcome::Confirmed { window_ms: 0 }, now);
    rt.frame(0.);
    rt.update(|s, tx| crate::gate::focus(s, true, tx));
    rt.frame(DWELL.as_secs_f64() + 0.1);
    settle(rt, 3);
    waiting
}

#[test]
fn a_screen_readers_save_waits_for_the_computer_check_then_saves_once() {
    let mut rt = covered();
    record_checks(&mut rt);
    assert!(rt.accessibility_action(SAVE, Action::Click, None));
    settle(&mut rt, 2);
    assert_eq!(asked(&mut rt), [face::SAVE_CHECK]);
    assert_eq!(sent(&mut rt), 0, "nothing goes before the check confirms");
    assert!(confirm(&mut rt));
    saved(&mut rt, &covered_request());
    assert_eq!(recorder(&mut rt).admitted, [Press::Assistive]);
    assert_eq!(authorized_saves(), 1);
}

#[test]
fn a_logical_return_asks_the_check_and_an_edit_meanwhile_ends_it() {
    let mut rt = covered();
    record_checks(&mut rt);
    rt.update(|_, tx| crate::ui::focus(tx, SAVE));
    settle(&mut rt, 1);
    // A key with no physical code behind it is checked as a screen
    // reader's press is.
    press_return(&mut rt, false);
    settle(&mut rt, 2);
    assert_eq!(asked(&mut rt), [face::SAVE_CHECK]);
    // The person changes the choice and changes it back: the press was
    // for an earlier edit, which no longer stands.
    press(&mut rt, cost_dialog::choice_key(cost_edit::Pick::Default));
    press(&mut rt, COVERED);
    assert!(dialog(&rt).unwrap().ready);
    confirm(&mut rt);
    assert_eq!(sent(&mut rt), 0);
    assert!(recorder(&mut rt).admitted.is_empty());
    assert_eq!(authorized_saves(), 0);
}

#[test]
fn a_changed_key_shows_the_changed_notice_with_only_close() {
    let (mut rt, _) = listed();
    open(&mut rt);
    rt.update(|s, tx| issue_list(s, tx, 2));
    let mut row = listed_key();
    row["incarnation"] = json!("00000000000000000000000000000002");
    list(&mut rt.state, vec![row]);
    take_answers(&mut rt);
    let opened = dialog(&rt).unwrap();
    assert_eq!(opened.phase, cost_edit::Phase::Ended);
    assert_eq!(opened.notice, Some(face::CHANGED));
    assert_eq!(
        words(&rt, cost_dialog::NOTICE).as_deref(),
        Some(face::CHANGED)
    );
    assert!(rect_of(&rt, SAVE).is_none(), "a changed key has no Save");
    assert_eq!(
        words(&rt, cost_dialog::CANCEL).as_deref(),
        Some(face::CLOSE)
    );
    press(&mut rt, cost_dialog::CANCEL);
    assert!(dialog(&rt).is_none());
    assert_eq!(editors(&rt), (0, 0));
    assert_eq!(sent(&mut rt), 0);
}

#[test]
fn a_late_units_answer_for_an_earlier_opening_changes_nothing() {
    let (mut rt, _) = listed();
    open(&mut rt);
    press(&mut rt, cost_dialog::CANCEL);
    open(&mut rt);
    let first = transport(&mut rt.state).take_exact(&lookup());
    let second = transport(&mut rt.state).take_exact(&lookup());
    assert!(first.answer(Ok(bytes(request_rates()))));
    take_answers(&mut rt);
    assert_eq!(units(&rt), ["US dollars"], "the closed opening's answer");
    assert!(second.answer(Ok(bytes(request_rates()))));
    take_answers(&mut rt);
    assert_eq!(units(&rt), ["US dollars", "Requests"]);
}

#[test]
fn a_lost_answer_says_the_vault_didnt_confirm_and_nothing_goes_again() {
    let mut rt = covered();
    press(&mut rt, SAVE);
    let save = saved(&mut rt, &covered_request());
    assert!(save.answer(Err(failed_call())));
    take_answers(&mut rt);
    let opened = dialog(&rt).unwrap();
    assert_eq!(opened.phase, cost_edit::Phase::Ended);
    assert_eq!(
        opened.notice,
        Some(
            "The vault didn\u{2019}t confirm the change. Check the key\u{2019}s current cost before trying again."
        )
    );
    assert!(rect_of(&rt, SAVE).is_none());
    assert!(transport(&mut rt.state).has_list());
    // The list that answers after the barrier lets the row offer a change
    // again; nothing was sent again meanwhile.
    press(&mut rt, cost_dialog::CANCEL);
    list(&mut rt.state, vec![listed_key()]);
    take_answers(&mut rt);
    assert!(rect_of(&rt, &change_cost(&rt)).is_some());
    rt.frame(400.);
    settle(&mut rt, 2);
    assert_eq!(sent(&mut rt), 0);
    assert_eq!(authorized_saves(), 1);
}

#[test]
fn a_declined_check_keeps_the_dialog_editable_and_rereads_nothing() {
    let mut rt = covered();
    press(&mut rt, SAVE);
    let save = saved(&mut rt, &covered_request());
    assert!(save.answer(Ok(sample("careful_desktop_declined"))));
    take_answers(&mut rt);
    let opened = dialog(&rt).unwrap();
    assert_eq!(opened.phase, cost_edit::Phase::Editing);
    assert_eq!(
        opened.notice,
        Some("The change was declined. Nothing changed.")
    );
    assert!(opened.ready, "a fresh press may save it");
    assert!(!transport(&mut rt.state).has_list());
    assert_eq!(sent(&mut rt), 0, "nothing went again by itself");
}

#[test]
fn a_stale_name_says_the_key_is_gone() {
    let mut rt = covered();
    press(&mut rt, SAVE);
    let save = saved(&mut rt, &covered_request());
    assert!(save.answer(Ok(sample("desktop_stale_incarnation"))));
    take_answers(&mut rt);
    let opened = dialog(&rt).unwrap();
    assert_eq!(opened.phase, cost_edit::Phase::Ended);
    assert_eq!(
        opened.notice,
        Some("This key is no longer available. Close this window and check the list.")
    );
    assert!(transport(&mut rt.state).has_list());
}

#[test]
fn a_replacement_window_never_takes_a_closed_windows_save() {
    let (mut rt, b) = listed();
    record_checks(&mut rt);
    crate::screen_tests::window_draws::in_window(&mut rt, &b, |s, tx| {
        *s.windows.get_mut(tx.window_key()).gate =
            alfonso_core::gate::Gate::settled(crate::gate::now(s));
        cost_edit::open(s, KEY, String::new(), tx);
    });
    rt.with_window(&b, |window| {
        settle(window, 2);
        let rect = rect_of(window, COVERED).unwrap();
        click(window, rect);
        settle(window, 2);
        assert!(window.accessibility_action(SAVE, Action::Click, None));
        settle(window, 2);
    })
    .unwrap();
    assert_eq!(asked(&mut rt), [face::SAVE_CHECK]);
    // The change isn't saved yet, so its window asks before it closes.
    assert!(!rt.request_close_window(&b));
    rt.with_window(&b, |window| {
        settle(window, 3);
        let close = rect_of(window, crate::dialog::before_closing::CLOSE_ANYWAY).unwrap();
        click(window, close);
        settle(window, 2);
    });
    settle(&mut rt, 2);
    assert!(!rt.shared_window_keys().contains(&b.as_str()), "it closed");
    rt.key(KeyEvent {
        key: Key::Command('n'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(&mut rt, 3);
    let now = crate::gate::now(&rt.state);
    recorder(&mut rt).asks[0].answer(Outcome::Confirmed { window_ms: 0 }, now);
    rt.frame(DWELL.as_secs_f64() + 0.1);
    settle(&mut rt, 3);
    assert_eq!(sent(&mut rt), 0);
    assert_eq!(editors(&rt), (0, 0));
    assert!(recorder(&mut rt).admitted.is_empty());
    assert_eq!(authorized_saves(), 0);
}

#[test]
fn a_look_only_window_opens_the_dialog_but_reads_and_saves_nothing() {
    let (mut rt, _) = listed();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    open(&mut rt);
    assert!(
        !transport(&mut rt.state).has_exact(&lookup()),
        "a window that only looks reads nothing"
    );
    press(&mut rt, COVERED);
    press(&mut rt, SAVE);
    assert_eq!(sent(&mut rt), 0);
    assert_eq!(authorized_saves(), 0);
}

#[test]
fn a_new_connection_settles_an_unanswered_save_and_ignores_its_late_answer() {
    let mut rt = covered();
    press(&mut rt, SAVE);
    let save = saved(&mut rt, &covered_request());
    rt.update(|s, tx| {
        transport(s).epoch = Some(2);
        route::poll(s, tx);
    });
    settle(&mut rt, 2);
    let opened = dialog(&rt).unwrap();
    assert_eq!(opened.phase, cost_edit::Phase::Ended);
    assert_eq!(
        opened.notice,
        Some(
            "The vault didn\u{2019}t confirm the change. Check the key\u{2019}s current cost before trying again."
        )
    );
    assert_eq!(editors(&rt), (0, 0));
    assert!(transport(&mut rt.state).answer_late(save, Ok(sample("careful_desktop_confirmed"))));
    take_answers(&mut rt);
    assert!(
        dialog(&rt).is_some(),
        "an answer from the old connection closes nothing"
    );
    assert_eq!(sent(&mut rt), 0);
}

/// The question how a key that was just saved is paid, over a key the vault
/// knows nothing about, answered with `pick`. Returns the one save it sent.
fn asked_how(pick: cost_edit::Pick, basis: &str) -> (Runtime<App>, RecordedRequest) {
    let (mut rt, _) = super::cost_transport::windows();
    rt.update(|s, tx| {
        super::cost_transport::expand_row(s, tx, unknown_key());
        *s.windows.first_mut().window_active = true;
        let window = s.windows.first_id();
        assert!(cost_edit::ask(s, window, KEY, "OpenAI".into()));
    });
    settle(&mut rt, 3);
    let opened = dialog(&rt).unwrap();
    assert!(opened.asks() && !opened.ready, "nothing is picked");
    press(&mut rt, SAVE);
    assert_eq!(sent(&mut rt), 0, "Save is off until one is");
    let _ = crate::gate::take_authorized();
    press(&mut rt, cost_dialog::choice_key(pick));
    press(&mut rt, SAVE);
    assert_eq!(authorized_saves(), 1);
    let expected = wire::request(
        Op::VaultOperator,
        &json!({
            "op": "admin.set_charge_basis",
            "v": 3,
            "credential_id": KEY,
            "incarnation": "00000000000000000000000000000001",
            "charge_basis": basis,
        }),
    );
    let save = saved(&mut rt, &expected);
    (rt, save)
}

fn unknown_key() -> Value {
    let mut row = listed_key();
    let members = row.as_object_mut().unwrap();
    for cost in ["charge_basis", "charge_basis_source", "charge_allowance"] {
        members.remove(cost);
    }
    row
}

#[test]
fn a_saved_key_said_to_be_covered_by_a_plan_is_asked_nothing_more() {
    let (mut rt, save) = asked_how(cost_edit::Pick::Covered, "subscription_included");
    assert!(save.answer(Ok(sample("careful_desktop_confirmed"))));
    take_answers(&mut rt);
    assert!(rt.state.windows.first().dialog.is_none());
}

/// The dialog waits for what routing has to ask, says nothing else
/// meanwhile, and goes when nothing came within five seconds.
#[test]
fn a_saved_key_said_to_be_paid_per_use_waits_for_routing_and_no_longer() {
    let (mut rt, save) = asked_how(cost_edit::Pick::PayPerUse, "metered_api");
    assert!(save.answer(Ok(sample("desktop_metered_without_confirmation"))));
    take_answers(&mut rt);
    assert!(dialog(&rt).unwrap().asks());
    // The vault lists the key with its new cost.
    let mut row = unknown_key();
    row["charge_basis"] = json!("metered_api");
    row["charge_basis_source"] = json!("override");
    list(&mut rt.state, vec![row]);
    take_answers(&mut rt);
    let opened = dialog(&rt).unwrap();
    assert_eq!(opened.notice, None);
    assert_eq!(opened.phase, cost_edit::Phase::Saving);
    rt.frame(5.);
    take_answers(&mut rt);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(sent(&mut rt), 0, "nothing goes again");
}
