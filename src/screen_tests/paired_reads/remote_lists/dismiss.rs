//! Dismiss on a question the paired computer Shed lists. It goes there as
//! the checked dismissal with the revision shown. A computer whose catalog
//! says it lacks the checked Dismiss shows Dismiss turned off and is sent
//! nothing, and one that refuses it as unknown is sent nothing more. Either
//! way the dialog names Shed in the sentence that says why. A computer whose
//! catalog isn't known yet keeps Dismiss as it is.

use alfonso_core::gate::Gate;
use alfonso_core::wire::Op;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode};

use super::windows::named;
use super::*;
use crate::dialog::one_holder::By;
use crate::panes::ask_dialog;
use crate::screen_tests::settle;

const ID: &str = "ask-resolve";
const CHECKED: &str = "ask.resolve_user_ask_checked";
const SHED_NEEDS: &str =
    "Shed needs an update before it can dismiss this question safely. The question stays open.";

/// What Shed's catalog says of the checked Dismiss.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Catalog {
    /// Shed's link holds no catalog yet.
    NotApplied,
    Offers,
    Lacks,
}

/// A window with the question Shed lists at revision 13 open, Shed named
/// in the computer list, and Shed's catalog as `catalog` says.
fn shed_lists(catalog: Catalog) -> (Paired, Arc<Recorder>) {
    let mut list = asks_of(&focus_agent(), "");
    let row = list["result"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["requestID"] == ID)
        .unwrap();
    row["revision"] = json!(13);
    let (mut w, _, shed) = two_computers(&json!({"result":[]}), &list);
    match catalog {
        Catalog::NotApplied => {}
        Catalog::Offers => shed.offer(&[Op::AgentMoves, Op::CoreAskDismissChecked]),
        Catalog::Lacks => shed.offer(&[Op::AgentMoves]),
    }
    w.rt.update(|s, _| s.data.computers.inventory = Some(named("Shed")));
    w.until("Shed lists the question", |rt| {
        rt.state.model.asks.iter().any(|ask| ask.id == ID)
    });
    let known = match catalog {
        Catalog::NotApplied => None,
        Catalog::Offers => Some(true),
        Catalog::Lacks => Some(false),
    };
    w.until("Shed's catalog as it is", |rt| {
        rt.state.data.offers_checked_dismiss(SHED) == known
    });
    w.rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        assert!(ask_dialog::open(s, By::Itself(s.windows.first_id()), ID));
    });
    w.until("the dialog", |rt| {
        crate::screen_tests::rect_of(rt, "dismiss").is_some()
    });
    (w, shed)
}

/// The `d` key from the person's own keyboard, down and up.
fn physical_d(w: &mut Paired) {
    for pressed in [true, false] {
        w.rt.physical_key_input(
            PhysicalInput::Key {
                key: PhysicalKeyCode::KeyD,
                mods: Mods::default(),
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat: false,
            },
            KeyEvent {
                key: Key::Text("d".into()),
                mods: Mods::default(),
            },
            Some('d'),
        );
        w.rt.frame(0.);
    }
    settle(&mut w.rt, 2);
}

/// Dismiss's two presses from the person's own keyboard.
fn dismiss_twice(w: &mut Paired) {
    physical_d(w);
    physical_d(w);
    w.idle();
}

/// Whether Dismiss is drawn and can be pressed.
fn dismiss_enabled(w: &Paired) -> bool {
    w.rt.elements()
        .iter()
        .any(|element| element.key.as_deref() == Some("dismiss") && element.focusable)
}

/// The unchecked dismissal never left for any computer.
fn no_unchecked(w: &Paired, shed: &Recorder) {
    for asked in shed.asked().into_iter().chain(w.here.asked()) {
        assert_ne!(asked.method, "ask.resolve_user_ask", "{asked:?}");
    }
}

/// Shed refuses the checked Dismiss as unknown: one request went, nothing
/// went after it, and the dialog stays open naming Shed.
#[test]
fn a_paired_computer_too_old_to_check_a_dismiss_is_named_and_sent_nothing_more() {
    let (mut w, shed) = shed_lists(Catalog::NotApplied);
    shed.replace_with_refusal(
        CHECKED,
        json!({}),
        br#"{"code":"unknown_method","message":"unknown method 'ask.resolve_user_ask_checked'"}"#,
    );
    assert!(dismiss_enabled(&w));
    dismiss_twice(&mut w);
    w.until("the refusal", |rt| drawn(rt, SHED_NEEDS));
    w.idle();
    assert_eq!(writes(&shed), [(CHECKED.into(), ID.into())]);
    let request = shed.asked().into_iter().find(|call| call.write).unwrap();
    assert_eq!(request.params["expectedRevision"], 13);
    no_unchecked(&w, &shed);
    assert!(drawn(&w.rt, SHED_NEEDS));
    assert!(matches!(
        &*w.rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::Ask(opened)) if opened.id == ID
    ));
    assert!(w.rt.state.model.asks.iter().any(|ask| ask.id == ID));
}

/// Shed's catalog lacks the checked Dismiss: Dismiss is turned off, the
/// sentence names Shed, and its key sends nothing.
#[test]
fn a_paired_catalog_without_the_checked_dismiss_turns_dismiss_off() {
    let (mut w, shed) = shed_lists(Catalog::Lacks);
    w.until("the sentence", |rt| drawn(rt, SHED_NEEDS));
    assert!(!dismiss_enabled(&w), "Dismiss can be pressed");
    dismiss_twice(&mut w);
    assert!(writes(&shed).is_empty(), "{:?}", writes(&shed));
    no_unchecked(&w, &shed);
    assert!(drawn(&w.rt, SHED_NEEDS));
}

/// Shed's catalog offers the checked Dismiss, or isn't known yet: Dismiss
/// is as it always was, and goes as the checked dismissal at revision 13.
#[test]
fn a_paired_catalog_offering_it_or_not_yet_known_keeps_dismiss() {
    for catalog in [Catalog::Offers, Catalog::NotApplied] {
        let (mut w, shed) = shed_lists(catalog);
        assert!(dismiss_enabled(&w), "{catalog:?}");
        assert!(!drawn(&w.rt, SHED_NEEDS), "{catalog:?}");
        dismiss_twice(&mut w);
        w.until("the Dismiss at Shed", |_| !writes(&shed).is_empty());
        w.idle();
        assert_eq!(writes(&shed), [(CHECKED.into(), ID.into())], "{catalog:?}");
        let request = shed.asked().into_iter().find(|call| call.write).unwrap();
        assert_eq!(request.params["expectedRevision"], 13, "{catalog:?}");
        no_unchecked(&w, &shed);
    }
}
