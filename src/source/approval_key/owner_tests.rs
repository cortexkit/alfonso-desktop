//! Who may finish a set-up's typed confirmation: only the Computers row,
//! card or dialog that started it, in its own window. Every other surface
//! points back to it and offers nothing for it; a stale, covered or
//! look-only press does nothing; and when the owner goes, the confirmation
//! goes with it and no other surface inherits it.
//!
//! The first window is drawn and pressed as the person would. A second
//! window is registered for its state only, as a headless runtime can't
//! draw it: what it would show and do is asked of the same functions its
//! draw and presses use. The key store is in memory and nothing leaves the
//! test: the planned calls are read and answered here.

use std::cell::Cell;
use std::rc::Rc;

use alfonso_core::approval_registration::{Action, ConnectedDevices, Failure, LocalTarget};
use alfonso_core::gate::{Gate, Press};
use alfonso_core::panes::approval_key::{Observer, RowAction, System};
use alfonso_core::panes::computers::LOCAL_ROW;
use alfonso_core::views::{Axis, Child, Component, Extent, Node};
use alfonso_core::wire::paired_approval::PairingFacts;
use alfonso_core::wire::paired_approval::local::LocalStatus;
use alfonso_core::wire::paired_approval::registration::{ConfirmReply, RegisteredFacts};
use rune::Runtime;

use super::owner::{Chain, RowPress, Seat, Surface, card_observer, dialog_observer, row_observer};
use super::tests::{TYPED_SUMMARY, typed_refusal};
use super::{LocalAction, Planned, presses};
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::state::{App, WindowId};

/// Test VM, as the Computers scene lists it.
const VM: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";
/// This computer, as the scene's inventory names it.
const HERE: &str = "a94e3b17c0d258f671ab9e04d3c5620f";
/// The two Computers panes a window shows side by side.
const LEFT: u64 = 11;
const RIGHT: u64 = 12;
/// The second window's key.
const B: &str = "b";

const SAME_WINDOW: &str = "Finish setup where you started it.";
const OTHER_WINDOW: &str = "Finish setup in the other window.";

fn facts() -> PairingFacts {
    PairingFacts {
        computer: "01".repeat(32),
        device_fingerprint: super::TEST_DEVICE_FINGERPRINT.into(),
        pairing_id: "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:0".into(),
    }
}

/// A window on Computers with `panes` side by side and the row `row` open
/// in each, this desktop paired with Test VM but not set up there, and
/// presses let through.
fn computers(panes: &[u64], row: &str) -> Runtime<App> {
    let mut rt = window_of((1600., 1100.));
    let panes = panes.to_vec();
    let split = panes.clone();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.test_clock = Some(Rc::new(Cell::new(1_800_000_000_000)));
        crate::panes::computers::storyboard(s, crate::panes::computers::Storyboard::Rest);
        s.set_shown_root(Node::Split {
            axis: Axis::Row,
            children: split
                .iter()
                .map(|&pane| Child {
                    node: Node::pane(pane, Component::Computers),
                    size: Extent::Fr(1.),
                })
                .collect(),
        });
        let keys = &mut s.data.approval_keys;
        keys.test_bind(VM, &facts(), false);
        keys.system = System::Mac;
    });
    settle(&mut rt, 3);
    for pane in panes {
        press(&mut rt, &format!("computers-{pane}-computer-{row}"));
    }
    rt
}

fn button_key(pane: u64) -> String {
    format!("computers-{pane}-approvals-{VM}")
}

fn cancel_key(pane: u64) -> String {
    format!("computers-{pane}-approvals-cancel-{VM}")
}

/// Clicks the control keyed `key` in the first window, a second after the
/// last press, and lets the window settle.
fn press(rt: &mut Runtime<App>, key: &str) {
    rt.frame(1.);
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is not drawn"));
    click(rt, rect);
    settle(rt, 2);
}

/// The words drawn in pane `pane` of the first window, joined.
fn words_in(rt: &Runtime<App>, pane: u64) -> String {
    let pane = format!("pane-{pane}");
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.split('/').any(|part| part == pane))
        .filter_map(|e| e.text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The spoken label of the control keyed `key`, while it is drawn.
fn label_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.label)
}

/// Answers the planned set-up confirmation with the sample's typed
/// confirmation, and gives that confirmation's attempt.
fn typed(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let Some(Action::Confirm(ticket, _)) = keys.test_take_action() else {
            panic!("set-up confirms first: {:?}", keys.test_planned());
        };
        keys.test_confirmed(&ticket, Err(Failure::Refused(typed_refusal())));
    });
    settle(rt, 2);
}

fn waiting(rt: &Runtime<App>) -> bool {
    rt.state
        .data
        .approval_keys
        .registration
        .confirmation_summary(VM)
        .is_some()
}

fn planned(rt: &Runtime<App>) -> Vec<&'static str> {
    rt.state.data.approval_keys.test_planned()
}

fn first(rt: &Runtime<App>) -> WindowId {
    rt.state.windows.first_id()
}

/// Registers a second window on the first window's page, its presses let
/// through.
fn second_window(rt: &mut Runtime<App>) -> WindowId {
    rt.update(|s, _| {
        s.open_test_window(B);
        let b = s.windows.id_of(Some(B));
        *s.windows.get_mut(b).gate = Gate::settled(crate::gate::now(s));
    });
    rt.state.windows.id_of(Some(B))
}

/// Lists Test VM's vault access card and opens it in `which`, over what
/// is open there; gives the card's id.
fn vault_card(rt: &mut Runtime<App>, which: WindowId) -> String {
    let card = alfonso_core::wire::consent::card(
        &crate::panes::ask_dialog::vault_access_scenes::record("grant"),
    )
    .unwrap();
    let id = card.id.clone();
    let at = card.expires_at.unwrap() - 9 * 60_000;
    let opened = id.clone();
    rt.update(move |s, _| {
        s.test_clock.as_ref().unwrap().set(at);
        s.model.now = at;
        s.data.approvals.apply_there(
            VM,
            alfonso_core::wire::consent::Update::All(vec![card.clone()]),
        );
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        assert!(crate::panes::ask_dialog::open(
            s,
            crate::dialog::one_holder::By::Itself(which),
            &opened
        ));
    });
    id
}

/// Two Computers panes in one window: only the pane whose row started
/// set-up shows the typed confirmation's words with Confirm and Cancel. The
/// other pane says where to finish and draws neither; a Confirm or Cancel
/// made for it does nothing, and Confirm in the owning pane sends once.
#[test]
fn a_second_computers_pane_points_back_to_the_row_that_started_set_up() {
    let mut rt = computers(&[LEFT, RIGHT], VM);
    press(&mut rt, &button_key(LEFT));
    assert_eq!(planned(&rt), ["confirm"]);
    typed(&mut rt);
    assert!(words_in(&rt, LEFT).contains(TYPED_SUMMARY));
    assert_eq!(
        label_of(&rt, &button_key(LEFT)).as_deref(),
        Some(alfonso_core::panes::approval_key::CONFIRM)
    );
    assert!(
        rect_of(&rt, &cancel_key(LEFT)).is_some(),
        "Cancel beside Confirm"
    );
    let other = words_in(&rt, RIGHT);
    assert!(other.contains(SAME_WINDOW), "{other}");
    assert!(
        !other.contains(TYPED_SUMMARY),
        "the observer shows the words"
    );
    assert!(rect_of(&rt, &button_key(RIGHT)).is_none());
    assert!(rect_of(&rt, &cancel_key(RIGHT)).is_none());
    let w = first(&rt);
    assert_eq!(row_observer(&rt.state, w, VM, LEFT), None);
    assert_eq!(
        row_observer(&rt.state, w, VM, RIGHT),
        Some(Observer::SameWindow)
    );
    // Confirm and Cancel as the other pane would have them do nothing.
    rt.frame(1.);
    rt.update(|s, _| {
        for action in [Some(RowAction::Confirm), None] {
            let w = s.windows.first_id();
            let made = RowPress::capture(s, w, VM, RIGHT, action);
            made.press(s, w, &button_key(RIGHT), Press::Direct);
        }
    });
    assert!(waiting(&rt), "the other pane cleared the confirmation");
    assert!(planned(&rt).is_empty(), "the other pane sent something");
    press(&mut rt, &button_key(LEFT));
    assert_eq!(planned(&rt), ["confirm"], "Confirm sends once");
    assert!(!waiting(&rt));
}

#[test]
fn holding_set_up_across_an_unchanged_status_still_starts_setup() {
    let mut rt = computers(&[LEFT], VM);
    rt.frame(1.);
    let [x, y, w, h] = rect_of(&rt, &button_key(LEFT)).unwrap();
    let at = (x + w / 2., y + h / 2.);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.update(|s, _| {
        s.data
            .approval_keys
            .test_status_over(VM, 1, super::StatusReply::None(facts()));
    });
    settle(&mut rt, 3);
    assert!(planned(&rt).is_empty());
    rt.pointer_up(at.0, at.1);
    settle(&mut rt, 3);
    assert_eq!(planned(&rt), ["confirm"]);
}

#[test]
fn a_pointer_on_set_up_cannot_finish_on_the_replacement_pairing() {
    let mut rt = computers(&[LEFT], VM);
    rt.frame(1.);
    let button = button_key(LEFT);
    let [x, y, w, h] = rect_of(&rt, &button).unwrap();
    let at = (x + w / 2., y + h / 2.);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.update(|s, _| {
        let mut next = facts();
        next.pairing_id = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:1".into();
        s.data
            .approval_keys
            .test_status_over(VM, 2, super::StatusReply::None(next));
    });
    settle(&mut rt, 3);
    assert_eq!(
        label_of(&rt, &button).as_deref(),
        Some(alfonso_core::panes::approval_key::SET_UP)
    );
    assert!(planned(&rt).is_empty());
    rt.pointer_up(at.0, at.1);
    settle(&mut rt, 3);
    assert!(
        planned(&rt).is_empty(),
        "the new pairing received the release: {:?}",
        planned(&rt)
    );
    press(&mut rt, &button);
    assert_eq!(planned(&rt), ["confirm"]);
}

#[test]
fn a_press_drawn_before_repairing_cannot_start_setup_on_the_new_pairing() {
    let mut rt = computers(&[LEFT], VM);
    let w = first(&rt);
    let old = RowPress::capture(&rt.state, w, VM, LEFT, Some(RowAction::SetUp));
    let label = label_of(&rt, &button_key(LEFT));
    assert_eq!(
        label.as_deref(),
        Some(alfonso_core::panes::approval_key::SET_UP)
    );
    rt.frame(1.);
    rt.update(|s, _| {
        let mut next = facts();
        next.pairing_id = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:1".into();
        let keys = &mut s.data.approval_keys;
        keys.test_status_over(VM, 2, super::StatusReply::None(next.clone()));
        assert_eq!(keys.pairing_id(VM), Some(next.pairing_id.as_str()));
        assert!(keys.test_planned().is_empty());
        old.press(s, w, &button_key(LEFT), Press::Direct);
    });
    assert!(
        planned(&rt).is_empty(),
        "earlier press started setup for the replacement pairing: {:?}",
        planned(&rt)
    );
    settle(&mut rt, 3);
    assert_eq!(label_of(&rt, &button_key(LEFT)), label);
    press(&mut rt, &button_key(LEFT));
    assert_eq!(planned(&rt), ["confirm"]);
}

#[test]
fn check_again_made_for_an_old_link_never_reads_from_the_new_one() {
    let mut rt = computers(&[LEFT], VM);
    let w = first(&rt);
    let old = RowPress::capture(&rt.state, w, VM, LEFT, Some(RowAction::CheckAgain));
    rt.frame(1.);
    rt.update(|s, _| {
        s.data
            .approval_keys
            .test_status_over(VM, 2, super::StatusReply::None(facts()));
        assert!(s.data.approval_keys.test_planned().is_empty());
        old.press(s, w, &button_key(LEFT), Press::Direct);
    });
    assert!(
        planned(&rt).is_empty(),
        "an old Check again started a new read: {:?}",
        planned(&rt)
    );
    rt.update(|s, _| {
        RowPress::capture(s, w, VM, LEFT, Some(RowAction::CheckAgain)).press(
            s,
            w,
            &button_key(LEFT),
            Press::Direct,
        );
    });
    assert_eq!(planned(&rt), ["status", "look"]);
}

#[test]
fn a_replaced_approval_key_needs_a_fresh_press_even_if_setup_still_looks_the_same() {
    let mut rt = computers(&[LEFT], VM);
    let w = first(&rt);
    let old = RowPress::capture(&rt.state, w, VM, LEFT, Some(RowAction::SetUp));
    rt.frame(1.);
    rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let original = keys.test_fingerprint();
        // The store caches the open handle. Replace it as well as the
        // in-memory opener so this observation really sees a new key.
        keys.store = super::store::Store::default();
        keys.test_bind(VM, &facts(), false);
        assert_ne!(keys.test_fingerprint(), original);
        assert!(keys.test_planned().is_empty());
        old.press(s, w, &button_key(LEFT), Press::Direct);
    });
    assert!(
        planned(&rt).is_empty(),
        "the new key was not the one shown: {:?}",
        planned(&rt)
    );
    settle(&mut rt, 3);
    press(&mut rt, &button_key(LEFT));
    assert_eq!(planned(&rt), ["confirm"]);
}

/// The owner collapsing its row forgets the confirmation with nothing
/// sent, and the other pane inherits nothing: it offers set-up afresh.
#[test]
fn collapsing_the_owning_row_forgets_its_confirmation() {
    let mut rt = computers(&[LEFT, RIGHT], VM);
    press(&mut rt, &button_key(LEFT));
    typed(&mut rt);
    assert!(waiting(&rt));
    press(&mut rt, &format!("computers-{LEFT}-computer-{VM}"));
    assert!(!waiting(&rt), "a collapsed row's confirmation stayed");
    let other = words_in(&rt, RIGHT);
    assert!(!other.contains(SAME_WINDOW) && !other.contains(TYPED_SUMMARY));
    assert_eq!(
        label_of(&rt, &button_key(RIGHT)).as_deref(),
        Some(alfonso_core::panes::approval_key::SET_UP)
    );
    assert!(planned(&rt).is_empty(), "{:?}", planned(&rt));
}

/// Another window points back to the row that started set-up and can
/// neither confirm nor cancel it; closing that window leaves the owner its
/// confirmation, which it then sends once.
#[test]
fn another_window_points_back_and_closing_it_leaves_the_owner_its_confirmation() {
    let mut rt = computers(&[LEFT], VM);
    let b = second_window(&mut rt);
    press(&mut rt, &button_key(LEFT));
    typed(&mut rt);
    assert!(words_in(&rt, LEFT).contains(TYPED_SUMMARY));
    let s = &rt.state;
    assert_eq!(row_observer(s, b, VM, LEFT), Some(Observer::OtherWindow));
    assert_eq!(card_observer(s, b, VM, "card"), Some(Observer::OtherWindow));
    let request = (VM.to_owned(), "r1".to_owned());
    assert_eq!(dialog_observer(s, b, &request), Some(Observer::OtherWindow));
    assert_eq!(Observer::OtherWindow.words(), OTHER_WINDOW);
    let attempt = s
        .data
        .approval_keys
        .attempt(&Chain::SetUp(VM.into()))
        .flatten()
        .expect("the row's attempt");
    rt.update(|s, _| {
        // Neither Cancel nor Confirm from the other window, on its row or
        // on a card there, acts.
        for surface in [Surface::Row(LEFT), Surface::Card("card".into())] {
            let seat = Seat {
                window: b,
                surface,
                control: button_key(LEFT),
            };
            presses::cancel(
                s,
                seat.clone(),
                &Chain::SetUp(VM.into()),
                &attempt,
                Press::Direct,
            );
            presses::set_up(s, seat, VM, Press::Direct);
        }
        RowPress::capture(s, b, VM, LEFT, None).press(s, b, &cancel_key(LEFT), Press::Direct);
    });
    assert!(waiting(&rt));
    assert!(planned(&rt).is_empty());
    rt.update(|s, _| crate::placement::forget_window(s, Some(B)));
    settle(&mut rt, 2);
    assert!(
        waiting(&rt),
        "closing the observer cancelled the confirmation"
    );
    press(&mut rt, &button_key(LEFT));
    assert_eq!(planned(&rt), ["confirm"]);
}

/// A card in another window that started set-up owns its confirmation:
/// this window's row points there and draws no Confirm, Cancel or words.
/// Closing that window forgets the confirmation, and this row inherits
/// nothing: it offers set-up afresh, and nothing was sent.
#[test]
fn closing_the_owners_window_leaves_the_other_window_nothing() {
    let mut rt = computers(&[LEFT], VM);
    let b = second_window(&mut rt);
    let card = vault_card(&mut rt, b);
    rt.update(|s, _| {
        // Set up approvals on that card, as its press runs it.
        let seat = Seat {
            window: b,
            surface: Surface::Card(card.clone()),
            control: "option-1".into(),
        };
        presses::set_up(s, seat, VM, Press::Direct);
    });
    assert_eq!(planned(&rt), ["confirm"], "the card's set-up");
    typed(&mut rt);
    assert!(waiting(&rt));
    let row = words_in(&rt, LEFT);
    assert!(row.contains(OTHER_WINDOW), "{row}");
    assert!(!row.contains(TYPED_SUMMARY));
    assert!(rect_of(&rt, &button_key(LEFT)).is_none());
    assert!(rect_of(&rt, &cancel_key(LEFT)).is_none());
    rt.update(|s, _| crate::placement::forget_window(s, Some(B)));
    settle(&mut rt, 2);
    assert!(!waiting(&rt), "the closed window's confirmation stayed");
    let row = words_in(&rt, LEFT);
    assert!(!row.contains(OTHER_WINDOW) && !row.contains(TYPED_SUMMARY));
    assert_eq!(
        label_of(&rt, &button_key(LEFT)).as_deref(),
        Some(alfonso_core::panes::approval_key::SET_UP)
    );
    assert!(planned(&rt).is_empty(), "{:?}", planned(&rt));
}

/// A Cancel or Confirm drawn for an earlier confirmation can't consume or
/// clear the one waiting now; nor can one pressed while a dialog covers
/// the row, twice in a click, or in a window a script drives.
#[test]
fn stale_covered_repeated_and_look_only_presses_do_nothing() {
    let mut rt = computers(&[LEFT], VM);
    press(&mut rt, &button_key(LEFT));
    typed(&mut rt);
    let w = first(&rt);
    let old_cancel = RowPress::capture(&rt.state, w, VM, LEFT, None);
    let old_confirm = RowPress::capture(&rt.state, w, VM, LEFT, Some(RowAction::Confirm));
    press(&mut rt, &cancel_key(LEFT));
    assert!(!waiting(&rt));
    assert!(planned(&rt).is_empty(), "Cancel sends nothing");
    press(&mut rt, &button_key(LEFT));
    typed(&mut rt);
    assert!(waiting(&rt), "a second set-up's confirmation");
    rt.frame(1.);
    rt.update(|s, _| {
        old_cancel.press(s, w, &cancel_key(LEFT), Press::Direct);
        old_confirm.press(s, w, &button_key(LEFT), Press::Direct);
    });
    assert!(
        waiting(&rt),
        "an earlier Cancel cleared the new confirmation"
    );
    assert!(
        planned(&rt).is_empty(),
        "an earlier Confirm sent the new one"
    );
    let cancel = RowPress::capture(&rt.state, w, VM, LEFT, None);
    rt.update(|s, _| cancel.press(s, w, &cancel_key(LEFT), Press::Refused));
    assert!(waiting(&rt), "the second click of a double click cancelled");
    // A dialog over the window covers the row.
    vault_card(&mut rt, w);
    settle(&mut rt, 2);
    rt.update(|s, _| cancel.press(s, w, &cancel_key(LEFT), Press::Direct));
    assert!(waiting(&rt), "a covered Cancel acted");
    rt.update(|s, _| s.close_dialog(w));
    settle(&mut rt, 2);
    rt.update(|s, _| {
        s.windows.get_mut(w).gate.look_only();
        cancel.press(s, w, &cancel_key(LEFT), Press::Direct);
        RowPress::capture(s, w, VM, LEFT, Some(RowAction::CheckAgain)).press(
            s,
            w,
            &button_key(LEFT),
            Press::Direct,
        );
    });
    assert!(waiting(&rt), "a look-only window cancelled");
    assert!(planned(&rt).is_empty(), "a look-only window read");
}

/// The owner leaving Computers after the first send stops set-up where it
/// stands: the confirmation it sent may have applied, so the keys stay
/// protected until a read says whether it did, and neither its typed
/// confirmation nor a receipt leads anywhere when it answers. Another
/// window showing the same computer inherits nothing.
#[test]
fn an_owner_leaving_computers_after_the_first_send_leaves_nothing_to_inherit() {
    for answer in [
        Err(Failure::Refused(typed_refusal())),
        Ok(ConfirmReply::Registered(RegisteredFacts {
            pairing: facts(),
            approval_key_fingerprint: String::new(),
        })),
    ] {
        let mut rt = computers(&[LEFT], VM);
        let b = second_window(&mut rt);
        press(&mut rt, &button_key(LEFT));
        let mut sent = None;
        rt.update(|s, _| sent = s.data.approval_keys.test_take_action());
        let Some(Action::Confirm(ticket, _)) = sent else {
            panic!("set-up confirms first");
        };
        rt.update(|s, _| crate::pane_alone(s, Component::Fleet));
        settle(&mut rt, 2);
        let answer = match answer {
            Ok(ConfirmReply::Registered(facts)) => Ok(ConfirmReply::Registered(RegisteredFacts {
                approval_key_fingerprint: rt.state.data.approval_keys.test_fingerprint(),
                ..facts
            })),
            other => other,
        };
        rt.update(|s, _| s.data.approval_keys.test_confirmed(&ticket, answer));
        settle(&mut rt, 2);
        let keys = &rt.state.data.approval_keys;
        assert!(!waiting(&rt), "a confirmation arrived for a gone owner");
        assert!(keys.test_planned().is_empty(), "{:?}", keys.test_planned());
        assert_eq!(
            keys.registration.connected_devices(VM),
            Some(ConnectedDevices::ConfirmOutcomeUnknown)
        );
        assert_eq!(row_observer(&rt.state, b, VM, LEFT), None);
        rt.update(|s, _| {
            let rules = &mut s.data.approval_keys.registration;
            assert!(
                rules.queue_cleanup([VM]).is_none(),
                "the keys lost protection"
            );
        });
    }
}

/// The "Confirm it's you" dialog over a Computers row that started set-up
/// says where to finish, with neither the confirmation's words nor any
/// set-up, Confirm or Cancel; the request's own Decline stays.
#[test]
fn a_dialog_over_the_owning_row_points_back_to_it() {
    let mut rt = computers(&[LEFT], VM);
    press(&mut rt, &button_key(LEFT));
    typed(&mut rt);
    let expires = rt.state.app_clock_ms() + 120_000;
    let at = rt.state.app_clock_ms();
    rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let watch = keys.test_open_watch(VM);
        let facts = facts();
        let notice = serde_json::json!({
            "request_id": "r1",
            "asked_by": "Fonsos and Projects",
            "summary": "Confirm this action \u{2713}",
            "summary_sha256":
                "sha256:91b87a27a43ca72a9fe473883bbc5360c15918fde268a1eb8b4e7cde3bfb2ddf",
            "expires_at_ms": expires,
            "computer": facts.computer,
            "device_fingerprint": facts.device_fingerprint,
            "pairing_id": facts.pairing_id,
        });
        keys.test_notice(&watch, &notice, at);
    });
    settle(&mut rt, 3);
    // Drawn anywhere but the owning row's pane, under the dialog.
    let drawn = |rt: &Runtime<App>, words: &str| {
        let pane = format!("pane-{LEFT}");
        rt.elements().iter().any(|e| {
            !e.exiting
                && !e.path.split('/').any(|part| part == pane)
                && e.text.as_deref().is_some_and(|t| t.contains(words))
        })
    };
    assert!(drawn(&rt, SAME_WINDOW), "the dialog doesn't point back");
    assert!(!drawn(&rt, TYPED_SUMMARY), "the dialog shows the words");
    assert!(words_in(&rt, LEFT).contains(TYPED_SUMMARY));
    assert!(
        rect_of(&rt, "presence-approve").is_none(),
        "set-up or Confirm drawn"
    );
    assert!(rect_of(&rt, "presence-cancel").is_none(), "Cancel drawn");
    assert!(
        rect_of(&rt, "presence-decline").is_some(),
        "the request's own Decline"
    );
    rt.key(rune::KeyEvent {
        key: rune::Key::Enter,
        mods: rune::Mods::default(),
    });
    settle(&mut rt, 2);
    assert!(waiting(&rt));
    assert!(planned(&rt).is_empty(), "Return confirmed from the dialog");
}

/// Check again reads once, and looks at the key with no prompt, only for
/// a single press on the row it is drawn on, as it was drawn: a paired
/// computer's row reads that computer, and this computer's row reads its
/// own Connected Devices.
#[test]
fn check_again_reads_only_for_the_row_it_was_drawn_on() {
    let mut rt = computers(&[LEFT], VM);
    let w = first(&rt);
    rt.frame(1.);
    rt.update(|s, _| {
        let check = RowPress::capture(s, w, VM, LEFT, Some(RowAction::CheckAgain));
        check.press(s, w, &button_key(LEFT), Press::Refused);
        assert!(
            s.data.approval_keys.test_planned().is_empty(),
            "a repeated press read"
        );
        // Another pane's Check again, drawn where no Computers pane is.
        RowPress::capture(s, w, VM, RIGHT, Some(RowAction::CheckAgain)).press(
            s,
            w,
            &button_key(RIGHT),
            Press::Direct,
        );
        assert!(
            s.data.approval_keys.test_planned().is_empty(),
            "a pane not shown read"
        );
        check.press(s, w, &button_key(LEFT), Press::Direct);
        assert_eq!(s.data.approval_keys.test_planned(), ["status", "look"]);
    });

    let mut rt = computers(&[LEFT], LOCAL_ROW);
    connect_here(&mut rt);
    rt.frame(1.);
    rt.update(|s, _| {
        let w = s.windows.first_id();
        // What the row was drawn from changes before the press: it is stale.
        let stale = RowPress::capture(s, w, LOCAL_ROW, LEFT, Some(RowAction::CheckAgain));
        s.data.approval_keys.registration.observe_local_check(false);
        stale.press(s, w, "check", Press::Direct);
        assert!(
            s.data.approval_keys.test_planned().is_empty(),
            "a stale press read"
        );
        let fresh = RowPress::capture(s, w, LOCAL_ROW, LEFT, Some(RowAction::CheckAgain));
        fresh.press(s, w, "check", Press::Direct);
        assert_eq!(
            s.data.approval_keys.test_planned(),
            ["local status", "look"]
        );
    });
}

/// This computer's own set-up: the row that pressed Set up owns the typed
/// confirmation Connected Devices asks for. The other pane and another
/// window point back to it and can neither confirm nor cancel it; the
/// owner's Cancel sends nothing and ends it. A registration still queued
/// when the owning row collapses never goes out.
#[test]
fn this_computers_confirmation_belongs_to_the_row_that_pressed_set_up() {
    let mut rt = computers(&[LEFT, RIGHT], LOCAL_ROW);
    let b = second_window(&mut rt);
    connect_here(&mut rt);
    let w = first(&rt);
    rt.frame(1.);
    rt.update(|s, _| {
        RowPress::capture(s, w, LOCAL_ROW, LEFT, Some(RowAction::SetUp)).press(
            s,
            w,
            "set-up",
            Press::Direct,
        );
    });
    let register = take_local_register(&mut rt);
    rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let next = keys.registration.local_register_finished(
            &register,
            Err(Failure::Refused(typed_refusal())),
            std::time::Instant::now(),
        );
        keys.plan_local(next);
    });
    settle(&mut rt, 2);
    let local_waits = |rt: &Runtime<App>| {
        rt.state
            .data
            .approval_keys
            .registration
            .local_confirmation()
            .is_some()
    };
    assert!(local_waits(&rt));
    let s = &rt.state;
    assert_eq!(row_observer(s, w, LOCAL_ROW, LEFT), None);
    assert_eq!(
        row_observer(s, w, LOCAL_ROW, RIGHT),
        Some(Observer::SameWindow)
    );
    assert_eq!(
        row_observer(s, b, LOCAL_ROW, LEFT),
        Some(Observer::OtherWindow)
    );
    rt.frame(1.);
    rt.update(|s, _| {
        for action in [Some(RowAction::Confirm), None] {
            RowPress::capture(s, w, LOCAL_ROW, RIGHT, action).press(s, w, "x", Press::Direct);
            RowPress::capture(s, b, LOCAL_ROW, LEFT, action).press(s, b, "x", Press::Direct);
        }
    });
    assert!(local_waits(&rt), "an observer ended the confirmation");
    assert!(planned(&rt).is_empty(), "an observer sent something");
    rt.update(|s, _| {
        RowPress::capture(s, w, LOCAL_ROW, LEFT, None).press(s, w, "cancel", Press::Direct);
    });
    assert!(!local_waits(&rt), "the owner's Cancel did nothing");
    assert!(planned(&rt).is_empty(), "Cancel sent something");

    // Set up again from the same row; the row collapses while the
    // registration waits to go: it never goes.
    let mut rt = computers(&[LEFT], LOCAL_ROW);
    connect_here(&mut rt);
    rt.frame(1.);
    rt.update(|s, _| {
        let w = s.windows.first_id();
        RowPress::capture(s, w, LOCAL_ROW, LEFT, Some(RowAction::SetUp)).press(
            s,
            w,
            "set-up",
            Press::Direct,
        );
    });
    let register = queued_local_register(&rt);
    press(&mut rt, &format!("computers-{LEFT}-computer-{LOCAL_ROW}"));
    assert!(
        rt.state.data.approval_keys.orphaned(&register),
        "a registration whose row went may still go"
    );
}

/// This computer's own Connected Devices answers over connection 1 that
/// nothing is registered, and this computer can confirm it is the person
/// (Touch ID, Windows Hello or a password) over that connection.
fn connect_here(rt: &mut Runtime<App>) {
    connect_here_at(rt, 1);
}

/// This computer's own Connected Devices answers over connection `epoch`
/// that nothing is registered, and this computer can confirm it is the
/// person over that connection.
fn connect_here_at(rt: &mut Runtime<App>, epoch: u64) {
    rt.update(move |s, _| {
        let keys = &mut s.data.approval_keys;
        keys.observe_here(
            Some(LocalTarget {
                computer: HERE.into(),
                epoch,
            }),
            true,
        );
        let Some(Planned::Local(LocalAction::Status(ticket, _))) = keys.planned.pop() else {
            panic!("a new connection reads this computer once");
        };
        keys.registration
            .local_status_finished(&ticket, Ok(LocalStatus::Absent { computer: None }));
        keys.changed();
    });
    settle(rt, 2);
}

/// Takes the registration this computer's Set up queued, as the poll
/// would send it.
fn take_local_register(rt: &mut Runtime<App>) -> alfonso_core::approval_registration::Ticket {
    let ticket = queued_local_register(rt);
    rt.update(|s, _| {
        s.data
            .approval_keys
            .planned
            .retain(|work| !matches!(work, Planned::Local(LocalAction::Register(..))))
    });
    ticket
}

/// The registration this computer's Set up queued.
fn queued_local_register(rt: &Runtime<App>) -> alfonso_core::approval_registration::Ticket {
    let keys = &rt.state.data.approval_keys;
    keys.planned
        .iter()
        .find_map(|work| match work {
            Planned::Local(LocalAction::Register(ticket, _)) => Some(ticket.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("Set up registers: {:?}", keys.test_planned()))
}

/// A background read that answers the same over the same link changes
/// nothing a drawn control acts on: the Set up drawn before it still sets
/// up, once.
#[test]
fn a_read_that_answers_the_same_keeps_a_drawn_set_up_live() {
    let mut rt = computers(&[LEFT], VM);
    let w = first(&rt);
    let drawn = RowPress::capture(&rt.state, w, VM, LEFT, Some(RowAction::SetUp));
    rt.frame(1.);
    rt.update(|s, _| {
        s.data
            .approval_keys
            .test_status_over(VM, 1, super::StatusReply::None(facts()));
        drawn.press(s, w, &button_key(LEFT), Press::Direct);
    });
    assert_eq!(planned(&rt), ["confirm"]);
}

/// A Turn off drawn before the computer was paired again, under another
/// pairing that looks the same on the row, removes nothing there; the row
/// drawn afresh turns off the new pairing's key once.
#[test]
fn a_turn_off_drawn_before_repairing_removes_nothing() {
    let mut rt = computers(&[LEFT], VM);
    rt.update(|s, _| s.data.approval_keys.test_bind(VM, &facts(), true));
    settle(&mut rt, 3);
    // Permission eligibility is unknown here. The primary button checks it;
    // the separate Turn off button acts on the existing registration.
    let turn_off = format!("computers-{LEFT}-approvals-turn-off-{VM}");
    let label = label_of(&rt, &turn_off);
    assert_eq!(
        label.as_deref(),
        Some(alfonso_core::panes::approval_key::TURN_OFF)
    );
    let w = first(&rt);
    let old = RowPress::capture(&rt.state, w, VM, LEFT, Some(RowAction::TurnOff));
    rt.frame(1.);
    rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let mut next = facts();
        next.pairing_id = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:1".into();
        let registered = super::StatusReply::Registered(RegisteredFacts {
            pairing: next,
            approval_key_fingerprint: keys.test_fingerprint(),
        });
        keys.test_status_over(VM, 2, registered);
        old.press(s, w, &turn_off, Press::Direct);
    });
    assert!(
        planned(&rt).is_empty(),
        "a Turn off drawn for the old pairing went: {:?}",
        planned(&rt)
    );
    settle(&mut rt, 3);
    assert_eq!(label_of(&rt, &turn_off), label);
    press(&mut rt, &turn_off);
    assert_eq!(planned(&rt), ["remove"]);
}

/// Check again and Set up drawn over one connection to this computer do
/// nothing once that connection is replaced, even when the new one answers
/// the same; drawn afresh, Check again reads once.
#[test]
fn this_computers_check_again_drawn_before_a_reconnection_reads_nothing() {
    let mut rt = computers(&[LEFT], LOCAL_ROW);
    connect_here(&mut rt);
    let w = first(&rt);
    let old = RowPress::capture(&rt.state, w, LOCAL_ROW, LEFT, Some(RowAction::CheckAgain));
    let old_setup = RowPress::capture(&rt.state, w, LOCAL_ROW, LEFT, Some(RowAction::SetUp));
    let before = rt.state.data.approval_keys.registration.local_state();
    connect_here_at(&mut rt, 2);
    assert_eq!(
        rt.state.data.approval_keys.registration.local_state(),
        before,
        "the new connection answers the same"
    );
    rt.frame(1.);
    rt.update(|s, _| {
        old.press(s, w, "check", Press::Direct);
        old_setup.press(s, w, "set-up", Press::Direct);
    });
    assert!(
        planned(&rt).is_empty(),
        "a press drawn for the old connection acted: {:?}",
        planned(&rt)
    );
    rt.update(|s, _| {
        RowPress::capture(s, w, LOCAL_ROW, LEFT, Some(RowAction::CheckAgain)).press(
            s,
            w,
            "check",
            Press::Direct,
        );
    });
    assert_eq!(planned(&rt), ["local status", "look"]);
}

/// This computer has no key store: Connected Devices answered `status` and
/// the vault `held`.
fn without_a_store(
    rt: &mut Runtime<App>,
    status: LocalStatus,
    held: alfonso_core::wire::paired_approval::vault_kept::KeyState,
) {
    rt.update(move |s, _| {
        let keys = &mut s.data.approval_keys;
        keys.system = System::Linux;
        // The store opened first is kept, and this window already opened one.
        keys.store = super::store::Store::default();
        let memory = alfonso_approval_key::memory::MemoryStore::default();
        memory.have_no_store(true).unwrap();
        keys.opener = super::store::Opener::Memory(
            memory,
            alfonso_approval_key::KeyForm::P256,
            alfonso_approval_key::GuardKind::PasswordOnly,
        );
        keys.test_look();
        let read = keys.registration.read_local_status();
        let Some(LocalAction::Status(ticket, _)) = read else {
            panic!("a status read")
        };
        keys.registration.local_status_finished(&ticket, Ok(status));
        let read = keys.registration.read_vault_key();
        let Some(LocalAction::VaultStatus(ticket, _)) = read else {
            panic!("a question to the vault")
        };
        keys.registration.vault_key_finished(&ticket, Ok(held));
        assert!(keys.registration.no_key_store());
        keys.planned.clear();
        keys.changed();
    });
    settle(rt, 2);
}

/// The row on a computer whose key the vault keeps: Set up again for a key
/// nobody here has, and Turn off, each one operation at the gate.
#[test]
fn the_row_of_a_key_the_vault_keeps_starts_one_step_for_a_press() {
    use alfonso_core::wire::paired_approval::local::LocalRegistration;
    use alfonso_core::wire::paired_approval::vault_kept::KeyState;
    let samples: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/approver-key-v1/samples.json"
    ))
    .unwrap();
    let registered = |fingerprint: &str| {
        LocalStatus::Registered(LocalRegistration {
            fingerprint: fingerprint.into(),
            registered_at_ms: 100,
            computer: None,
        })
    };
    let pressed = |rt: &mut Runtime<App>, action: RowAction| {
        rt.frame(1.);
        let _ = crate::gate::take_authorized();
        rt.update(|s, _| {
            let w = s.windows.first_id();
            RowPress::capture(s, w, LOCAL_ROW, LEFT, Some(action)).press(
                s,
                w,
                "row",
                Press::Direct,
            );
        });
        let used = crate::gate::take_authorized();
        assert_eq!(used.len(), 1, "one press: {used:?}");
        (used[0].kind, used[0].choice.clone())
    };

    let mut rt = computers(&[LEFT], LOCAL_ROW);
    connect_here(&mut rt);
    without_a_store(&mut rt, registered(&"ab".repeat(32)), KeyState::None);
    assert_eq!(
        pressed(&mut rt, RowAction::SetUpAgain),
        ("approval_key.vault_replace", "ab".repeat(32))
    );
    assert_eq!(planned(&rt), ["local look"]);

    let mut rt = computers(&[LEFT], LOCAL_ROW);
    connect_here(&mut rt);
    let ours = samples["key_fingerprint"].as_str().unwrap();
    let key = {
        use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
        let text = samples["public_key_b64url"].as_str().unwrap();
        URL_SAFE_NO_PAD.decode(text).unwrap().try_into().unwrap()
    };
    without_a_store(&mut rt, registered(ours), KeyState::Held(Box::new(key)));
    assert_eq!(
        pressed(&mut rt, RowAction::TurnOff),
        ("approval_key.vault_turn_off", ours.to_owned())
    );
    assert_eq!(planned(&rt), ["vault key delete"]);
    assert!(rt.state.data.approval_keys.test_is_turned_off());
}
