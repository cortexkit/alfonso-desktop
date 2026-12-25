//! Return on the person's keyboard in an approval card. On an answer row
//! that has the keyboard it answers exactly as that row's number key does;
//! in the field for a typed answer it still sends that answer.

use rune::{PhysicalInput, PhysicalKeyCode};

use super::*;
use crate::panes::ask_dialog::approval_view::SECRET_FIELD;
use crate::screen_tests::physical_return;

/// The key of the element that has the keyboard.
pub(in crate::panes::ask_dialog) fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| !element.exiting && element.focused)
        .and_then(|element| element.key)
}

/// Presses Tab until the element `key` has the keyboard.
pub(in crate::panes::ask_dialog) fn tab_to(rt: &mut Runtime<App>, key: &str) {
    for _ in 0..16 {
        if focused(rt).as_deref() == Some(key) {
            return;
        }
        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        });
        settle(rt, 2);
    }
    panic!("Tab never reached {key}");
}

/// Number key `digit` on the person's keyboard, pressed and let go.
pub(in crate::panes::ask_dialog) fn physical_number(rt: &mut Runtime<App>, digit: char) {
    let code = match digit {
        '1' => PhysicalKeyCode::Digit1,
        '2' => PhysicalKeyCode::Digit2,
        '3' => PhysicalKeyCode::Digit3,
        _ => panic!("no answer here has the number {digit}"),
    };
    for pressed in [true, false] {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: code,
                mods: Mods::default(),
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat: false,
            },
            KeyEvent::from(Key::Text(digit.to_string())),
            Some(digit),
        );
        rt.frame(0.);
    }
    settle(rt, 2);
}

/// Tab to the answer row `row`, then Return on the person's keyboard.
pub(in crate::panes::ask_dialog) fn return_on(rt: &mut Runtime<App>, row: &str) {
    tab_to(rt, row);
    physical_return(rt);
    settle(rt, 2);
}

/// The ordinary card's first answer pressed twice by `press`, the first
/// press readying it: the choices sent, the operation the dialog answered
/// with, and the operations the window's gate passed.
fn allow_twice(
    press: impl Fn(&mut Runtime<App>),
) -> (Vec<String>, Option<Operation>, Vec<Operation>) {
    let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
    open_in_dialog(&mut rt, &id);
    let _ = crate::gate::take_authorized();
    press(&mut rt);
    press(&mut rt);
    let choices = wire
        .borrow()
        .iter()
        .map(|request| request.choice().to_owned())
        .collect();
    (
        choices,
        rt.state.panes.ask_dialog.last_answer_operation.clone(),
        crate::gate::take_authorized(),
    )
}

#[test]
fn return_on_a_focused_approval_answer_answers_as_its_number_key_does() {
    let by_number = allow_twice(|rt| physical_number(rt, '1'));
    assert_eq!(by_number.0, ["allow_30m"], "two number keys answer once");
    assert!(by_number.1.is_some());
    let by_return = allow_twice(|rt| return_on(rt, &send::option_key(0)));
    assert_eq!(by_return, by_number, "Return on the focused first answer");
}

/// The typed card's grant (`grant`) or its Decline: where it stands in the
/// card's options, and its label.
fn typed_option(rt: &Runtime<App>, grant: bool) -> (usize, String) {
    let options = &opened(rt).taken.options;
    let at = options
        .iter()
        .position(|option| option.grant == grant)
        .unwrap();
    (at, options[at].label.clone())
}

/// Types `text` into the typed card's field, which then has the keyboard.
fn type_secret(rt: &mut Runtime<App>, text: &str) {
    hit(rt, SECRET_FIELD, 0.);
    press(rt, Key::Text(text.into()));
    assert_eq!(focused(rt).as_deref(), Some(SECRET_FIELD));
}

// Answer rows taking Return leave the card's other Return as it was: in the
// field for the typed text, Return still sends the grant with that text,
// and only a row that has the keyboard takes Return for itself.
#[test]
fn return_in_the_typed_field_still_sends_the_grant_and_a_focused_row_takes_its_own() {
    let (mut rt, id, wire) = window(ApprovalScene::Typed, true);
    open_in_dialog(&mut rt, &id);
    let (_, grant) = typed_option(&rt, true);
    type_secret(&mut rt, "quillobant");
    physical_return(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(wire.borrow().len(), 1, "Return in the field sends at once");
    assert_eq!(
        rt.state.panes.ask_dialog.last_answer_operation,
        Some(approval::operation(&id, &grant))
    );

    let (mut rt, id, wire) = window(ApprovalScene::Typed, true);
    open_in_dialog(&mut rt, &id);
    let (decline, label) = typed_option(&rt, false);
    type_secret(&mut rt, "quillobant");
    let row = send::option_key(decline);
    for _ in 0..2 {
        if wire.borrow().is_empty() {
            return_on(&mut rt, &row);
        }
    }
    assert_eq!(wire.borrow().len(), 1, "Return on Decline answers");
    assert_eq!(
        rt.state.panes.ask_dialog.last_answer_operation,
        Some(approval::operation(&id, &label)),
        "the focused row answered, not the typed text"
    );
}
