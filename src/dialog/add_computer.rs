//! The one dialog that shows a local computer addition. The dialog owns the
//! secure field; its attempt lives with the local Connected Devices reads.

use alfonso_core::panes::computers::add_computer::{Attempt, Button, Key, Next, Press};
use rune::{KeyEvent, Mods, Tx};

use super::{Dialog, Frame, one_holder::Held as Holds};
use crate::source::computer_add as source;
use crate::state::{App, InWindow, Which};

mod code;
mod draw;
pub(super) use draw::QUESTION_WIDTH;
pub(crate) mod scenes;
#[cfg(test)]
tests_in! { computers: mod tests; }

const FIELD: &str = "computer-add-code";
const MAIN: &str = "computer-add-main";
const SECOND: &str = "computer-add-second";

pub struct Opened {
    id: u64,
    code: code::Code,
}

pub(crate) fn open(s: &mut App, tx: &mut Tx) {
    if !s.data.computer_add.offered() {
        return;
    }
    let here = s.windows.id_of(tx.window_key());
    if s.window_holds(&Holds::AddComputer, here) || s.forward_to_holder(&Holds::AddComputer, tx) {
        return;
    }
    let id = source::open(s);
    s.place_dialog(
        here,
        Dialog::AddComputer(Box::new(Opened {
            id,
            code: code::Code::default(),
        })),
    );
    tx.instant();
}

fn in_window(s: &App, which: impl Which) -> Option<&Opened> {
    match s.windows.get(which).dialog.as_ref() {
        Some(Dialog::AddComputer(opened)) => Some(opened),
        _ => None,
    }
}

fn in_window_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match s.windows.get_mut(which).dialog.as_mut() {
        Some(Dialog::AddComputer(opened)) => Some(opened),
        _ => None,
    }
}

fn submit(s: &mut App, id: u64, tx: &mut Tx) {
    if !in_window(s, tx.window_key()).is_some_and(|open| open.id == id && open.code.ready()) {
        return;
    }
    let Some(attempt) = s.data.computer_add.attempt(id) else {
        return;
    };
    if attempt.page().field.is_none() {
        return;
    }
    let operation = attempt.open_operation(id);
    if !s.allows(MAIN, &operation, tx) {
        return;
    }
    let Some(opened) = in_window_mut(s, tx.window_key()) else {
        return;
    };
    let text = opened.code.take();
    source::enter(s, id, tx, move |attempt, now| attempt.submit(now, text));
    tx.instant();
}

fn press(s: &mut App, id: u64, key: Key, control: &'static str, tx: &mut Tx) {
    if !in_window(s, tx.window_key()).is_some_and(|open| open.id == id) {
        return;
    }
    let Some(attempt) = s.data.computer_add.attempt(id) else {
        return;
    };
    if let Some(operation) = attempt.press_operation(key) {
        if !s.allows(control, &operation, tx) {
            return;
        }
    } else if crate::gate::strays(s, tx) {
        return;
    }
    source::enter(s, id, tx, |attempt, now| attempt.press(now, key));
    tx.instant();
}

fn takes_return(button: Button, code_ready: bool) -> bool {
    button.works
        && !matches!(
            button.press,
            Press::Add
                | Press::Connect
                | Press::AddAnyway
                | Press::ConnectAnyway
                | Press::PressAgainToAdd
                | Press::PressAgainToConnect
        )
        && (button.press != Press::Continue || code_ready)
}

pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != rune::Key::Enter || ev.mods != Mods::default() {
        return false;
    }
    if tx.key_repeat() {
        return true;
    }
    // Code entry and any focused button take their own Return.
    if tx.focused() != Some(super::SURFACE) {
        return false;
    }
    let Some(opened) = in_window(s, tx.window_key()) else {
        return false;
    };
    let Some(attempt) = s.data.computer_add.attempt(opened.id) else {
        return false;
    };
    if let Some(button) = attempt
        .page()
        .main
        .filter(|button| takes_return(*button, opened.code.ready()))
    {
        if button.press == Press::Continue {
            submit(s, opened.id, tx);
        } else {
            press(s, opened.id, attempt.key(button), MAIN, tx);
        }
        return true;
    }
    false
}

/// A real close of a drawn question is its No. Closing a dialog after the
/// yes was sent does not try to reverse it.
pub(super) fn closing(s: &mut App, tx: &mut Tx) -> bool {
    let Some(opened) = in_window(s, tx.window_key()) else {
        return false;
    };
    let id = opened.id;
    let operation = s
        .data
        .computer_add
        .attempt(id)
        .and_then(Attempt::close_operation);
    if let Some(operation) = operation
        && !s.allows(SECOND, &operation, tx)
    {
        return true;
    }
    source::enter(s, id, tx, |attempt, now| attempt.close(now));
    s.close_dialog(tx.window_key());
    tx.instant();
    true
}

pub(crate) fn follow(s: &mut App, id: u64, next: Next, tx: &mut Tx) {
    if matches!(next, Next::Close) {
        let windows = s.windows.ids();
        for window in windows {
            if in_window(s, window).is_some_and(|open| open.id == id) {
                s.close_dialog(window);
            }
        }
        return;
    }
    if !in_window(s, tx.window_key()).is_some_and(|open| open.id == id) {
        return;
    }
    let removing = matches!(next, Next::OpenRemoval(_));
    match next {
        Next::OpenComputers => {
            s.close_dialog(tx.window_key());
            crate::panes::computers::open_list(s, tx);
        }
        Next::OpenComputer(request) | Next::OpenRemoval(request) => {
            let adding = &s.data.computer_add;
            let fingerprint = adding
                .adds
                .as_ref()
                .and_then(|adds| adds.adds.iter().find(|row| row.request == request))
                .and_then(|row| row.fingerprint.as_deref())
                .or_else(|| {
                    adding
                        .attempt(id)
                        .and_then(|attempt| attempt.fingerprint(&request))
                })
                .map(str::to_owned);
            s.close_dialog(tx.window_key());
            if let Some(fingerprint) = fingerprint {
                if removing {
                    crate::panes::computers::added::open_removal(s, Some(&fingerprint), tx);
                } else {
                    crate::panes::computers::open_on(s, &fingerprint, tx);
                }
            } else {
                crate::panes::computers::open_list(s, tx);
            }
        }
        Next::SignIn => {
            s.close_dialog(tx.window_key());
            crate::panes::computers::open_account(s, tx);
        }
        // The shared page opens settings only when its camera is forbidden.
        Next::OpenSettings | Next::Read | Next::Write(_) | Next::Close => {}
    }
}

pub(super) fn draw(s: &InWindow, opened: &Opened, width: f32) -> Frame {
    let empty = Attempt::default();
    draw::page(
        s,
        opened,
        s.data.computer_add.attempt(opened.id).unwrap_or(&empty),
        width,
    )
}
