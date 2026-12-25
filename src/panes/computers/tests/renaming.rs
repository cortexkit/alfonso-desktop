//! Renaming this computer from its row, in a window with no daemon:
//! recorded replies stand in for Callosum.

use std::{cell::RefCell, rc::Rc};

use alfonso_core::gate::Gate;
use alfonso_core::panes::computers::rename as words;
use alfonso_core::wire::{
    Op,
    computers::{Candidate, Candidates, Inventory},
};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;
use crate::panes::computers::rename::{action_key, field_key};

const HERE: &str = "11111111111111111111111111111111";
const NOT_SIGNED_IN: &str =
    "This computer isn’t signed in to your account, so it can’t be renamed.";

type Answer = Option<Result<Vec<u8>, CallError>>;
/// One call the window made: the operation and the request's bytes.
type Call = (Op, Vec<u8>);

/// Every call the window made, in order.
#[derive(Clone, Default)]
struct Sent(Rc<RefCell<Vec<Call>>>);

impl Sent {
    fn ops(&self) -> Vec<Op> {
        self.0.borrow().iter().map(|(op, _)| *op).collect()
    }

    fn body(&self, at: usize) -> Vec<u8> {
        self.0.borrow()[at].1.clone()
    }
}

/// A window on Computers alone, with this computer named "Test station",
/// its row open and the pane focused, in a window settled for presses.
/// `answer` stands in for Callosum.
fn window(sent: &Sent, mut answer: impl FnMut(Op) -> Answer + 'static) -> Runtime<App> {
    let mut rt = window_of((1220., 1100.));
    let seen = sent.clone();
    rt.update(|s, _| {
        crate::pane_alone(s, Component::Computers);
        s.data.computers.apply_read(Ok((
            Candidates {
                registry: "synced".into(),
                automatic_shares: None,
                devices: vec![Candidate {
                    fingerprint: "cccccccccccccccccccccccccccccccc".into(),
                    name: "Test workshop".into(),
                    platform: "linux".into(),
                    state: "paired".into(),
                    online: None,
                    last_seen_ms: None,
                }],
            },
            vec![],
        )));
        s.data.computers.inventory = Some(Inventory {
            fingerprint: Some(HERE.into()),
            name: Some("Test station".into()),
            devices: vec![],
            unpaired_hub: None,
            local_network_refused: false,
            ..Inventory::default()
        });
        s.computer_call = Some(Box::new(move |op, body, _| {
            seen.0.borrow_mut().push((op, body));
            answer(op)
        }));
    });
    rt.window_focus(true);
    let pane = pane_id(&rt);
    rt.update(|s, tx| {
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(pane), false);
    });
    settle(&mut rt, 4);
    // The cursor starts on this computer; Right opens its row.
    press(&mut rt, Key::Right);
    settle(&mut rt, 2);
    rt
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

/// The words the field holds.
fn typed(rt: &Runtime<App>) -> String {
    rt.state.panes.computers.rename.edit.text.clone()
}

/// Opens the field with `r` and types `more` after the name it holds.
fn open_and_type(rt: &mut Runtime<App>, more: &str) {
    let pane = pane_id(rt);
    press(rt, Key::Text("r".into()));
    settle(rt, 2);
    assert_eq!(
        focused(rt).as_deref(),
        Some(field_key(pane).as_str()),
        "r didn't give the field the keyboard"
    );
    assert_eq!(typed(rt), "Test station", "the field didn't hold the name");
    press(rt, Key::Text(more.into()));
    settle(rt, 2);
    assert_eq!(typed(rt), format!("Test station{more}"));
}

/// The keys the status bar names for the Computers pane.
fn hints(rt: &Runtime<App>) -> alfonso_core::pane_keys::Hints {
    let window = crate::state::InWindow::new(&rt.state, rt.state.windows.first_id());
    crate::panes::computers::hints(&window, pane_id(rt))
}

fn renamed(name: &str) -> Answer {
    Some(Ok(
        serde_json::to_vec(&serde_json::json!({ "name": name })).unwrap()
    ))
}

#[test]
fn renaming_passes_the_gate_once_and_shows_the_name_callosum_holds() {
    let sent = Sent::default();
    let mut rt = window(&sent, |_| renamed("Test station two"));
    let pane = pane_id(&rt);
    assert!(labelled(&rt, words::ACTION_LABEL).is_some(), "no Rename…");
    assert!(top_of(&rt, words::ACTION).is_some());
    assert_eq!(
        hints(&rt),
        alfonso_core::pane_keys::COMPUTERS_RENAMEABLE,
        "the status bar doesn't name r"
    );
    crate::gate::take_authorized();
    open_and_type(&mut rt, " two");
    assert!(
        top_of(&rt, words::HINT).is_some(),
        "no hint under the field"
    );
    assert!(sent.ops().is_empty(), "typing sent something");
    press(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert_eq!(sent.ops(), [Op::CallosumRename]);
    assert_eq!(
        sent.body(0),
        br#"{"method":"callosum.rename","params":{"name":"Test station two"}}"#
    );
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "callosum.rename");
    assert_eq!(passed[0].target, HERE);
    assert_eq!(passed[0].choice, "Test station two");
    // Done: back at rest, with Callosum's name in the row's heading line
    // (beside "This computer") and beside "Name".
    assert!(rect_of(&rt, &field_key(pane)).is_none());
    assert!(
        top_of(&rt, words::DONE).is_some(),
        "no line after the rename"
    );
    assert!(top_of(&rt, "Test station two").is_some());
    assert!(
        rt.elements()
            .into_iter()
            .any(
                |element| element.label.as_deref() == Some("Test station two, This computer")
                    && !element.exiting
            ),
        "the row's head kept the old name"
    );
    assert_eq!(
        focused(&rt),
        Some(action_key(pane)),
        "the keyboard didn't come back to Rename…"
    );
    for _ in 0..50 {
        rt.frame(0.1);
    }
    assert_eq!(sent.ops(), [Op::CallosumRename], "the rename went again");
}

#[test]
fn a_refusal_keeps_the_field_open_with_its_line_and_never_sends_again() {
    let sent = Sent::default();
    let mut rt = window(&sent, |_| {
        Some(Err(CallError::Module(ErrorBody::new(
            "fed_rename_not_signed_in",
            "this computer is not signed in to an account",
        ))))
    });
    let pane = pane_id(&rt);
    open_and_type(&mut rt, " two");
    press(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert_eq!(sent.ops(), [Op::CallosumRename]);
    assert!(
        rect_of(&rt, &field_key(pane)).is_some(),
        "a refusal closed the field"
    );
    assert_eq!(typed(&rt), "Test station two");
    assert!(
        top_of(&rt, NOT_SIGNED_IN).is_some(),
        "the refusal isn't shown"
    );
    assert!(top_of(&rt, words::HINT).is_none());
    assert!(top_of(&rt, "Test station").is_some(), "the name changed");
    for _ in 0..50 {
        rt.frame(0.1);
    }
    assert_eq!(
        sent.ops(),
        [Op::CallosumRename],
        "the app tried again by itself"
    );
    // Trying again is the person's own press.
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert_eq!(sent.ops(), [Op::CallosumRename; 2]);
}

#[test]
fn while_the_name_is_on_its_way_rename_is_off_and_sends_nothing_more() {
    let sent = Sent::default();
    // No answer comes.
    let mut rt = window(&sent, |_| None);
    let pane = pane_id(&rt);
    open_and_type(&mut rt, " two");
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert_eq!(sent.ops(), [Op::CallosumRename]);
    assert!(
        top_of(&rt, words::RENAMING).is_some(),
        "Rename didn't say Renaming…"
    );
    let send = rect_of(&rt, &format!("computers-{pane}-rename-send")).unwrap();
    click(&mut rt, send);
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert_eq!(sent.ops(), [Op::CallosumRename], "a second rename went out");
    assert!(
        rect_of(&rt, &field_key(pane)).is_some(),
        "Esc closed the field while the name was on its way"
    );
}

#[test]
fn esc_closes_the_field_and_gives_the_keyboard_back_to_rename() {
    let sent = Sent::default();
    let mut rt = window(&sent, |_| renamed("Test station two"));
    let pane = pane_id(&rt);
    open_and_type(&mut rt, " two");
    assert_eq!(
        hints(&rt),
        alfonso_core::pane_keys::COMPUTERS_RENAMING,
        "the status bar doesn't name the field's keys"
    );
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert!(rect_of(&rt, &field_key(pane)).is_none());
    assert_eq!(
        focused(&rt),
        Some(action_key(pane)),
        "Esc didn't give the keyboard back to Rename…"
    );
    assert!(top_of(&rt, "Test station").is_some());
    assert!(sent.ops().is_empty(), "Esc sent the name");
    // The keyboard goes on from Rename…: Return opens the field again,
    // holding the name Callosum holds.
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert_eq!(typed(&rt), "Test station");
    assert_eq!(
        focused(&rt),
        Some(field_key(pane)),
        "Return on Rename… didn't open the field"
    );
}
