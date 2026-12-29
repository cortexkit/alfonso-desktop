//! Keeping a saved key or a secret on this computer alone while the vault
//! keeps keys and secrets in step across the person's computers: the mark
//! in a kept row's quiet line, the row's button that changes it, the
//! question before keeping a synced one here, and the sentence under a
//! secret's row after the vault refused (a key's goes in its row notice).
//! Core words and decides each (`alfonso_core::sign_ins::this_computer_only`).

use std::rc::Rc;

use alfonso_core::sign_ins::this_computer_only::{self as rules, Change};
use rune::{El, Tx, row};

use super::{list::command, note};
use crate::dialog::{CONFIRM, Confirmation, Dialog};
use crate::icons::LAPTOP;
use crate::state::{App, Which};
use crate::ui::action::{Size, Weight};
use crate::ui::icon;
use crate::ui::scale::{S4, S6, S12};

/// The mark at the start of a kept row's quiet line: a laptop, then the
/// words, in the line's own size and ink.
pub(super) fn mark(s: &App) -> El {
    let p = &s.palette;
    row()
        .center_y()
        .gap(S4)
        .a11y_hidden()
        .child(icon(&LAPTOP, 13., p.ink_3))
        .child(note(s, rules::MARK).nowrap())
}

/// Sends the change through the input gate, for the press on the control
/// whose key the `&str` argument names.
pub(super) type Send = Rc<dyn Fn(&mut App, &str, &mut Tx)>;

/// What a press on a row's button acts on, as the row showed it.
pub(super) struct Press {
    pub change: Change,
    /// The name the question calls it by.
    pub name: String,
    /// The vault lists synced values for it.
    pub synced: bool,
    pub send: Send,
}

/// The row's button for `press.change`, keyed `key`, among the row's other
/// buttons and drawn as they are. Its parent is keyed by the change and by
/// `drawn`, the row as the button was drawn for it: Rune releases a held
/// pointer on the current handler at the pressed path, so a press held
/// while the row changes (another choice, another value of a synced name,
/// another entry under the name) is released on no button. The button's
/// own key stays the same, so the keyboard stays on it.
pub(super) fn button(s: &App, key: String, drawn: &impl std::fmt::Debug, press: Press) -> El {
    let held = held_key(&key, &(press.change, drawn));
    let label = press.change.label();
    let control = key.clone();
    row().key(held).min_w(0.).child(
        command(
            s,
            label,
            Weight::Plain,
            Size::Compact,
            true,
            move |s: &mut App, tx: &mut Tx| pressed(s, &press, &control, tx),
        )
        .key(key),
    )
}

/// The key of the parent of the button keyed `key`, which goes with what the
/// button was `drawn` for.
pub(super) fn held_key(key: &str, drawn: &impl std::fmt::Debug) -> String {
    use std::hash::{Hash, Hasher};
    let mut revision = std::collections::hash_map::DefaultHasher::new();
    format!("{drawn:?}").hash(&mut revision);
    format!("{key}-held-{:x}", revision.finish())
}

/// Keeping a synced key or secret here asks first, in the app's standard
/// question, whose Keep only here sends it. Anything else is sent at once.
fn pressed(s: &mut App, press: &Press, control: &str, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    if rules::asks_first(press.change, press.synced) {
        let window = s.windows.id_of(tx.window_key());
        ask(s, window, &press.name, press.send.clone());
    } else {
        (press.send)(s, control, tx);
    }
}

/// Opens the question before keeping the synced `name` on this computer
/// alone over the window `which`. Its Keep only here calls `send` with its
/// own press, and only while the read that proved keys and secrets sync
/// when it opened still stands: a question left open while that read was
/// set aside never regains its authority, even when the next read says the
/// same. `send` checks the row as it is now. Opening it sends nothing.
pub(super) fn ask(s: &mut App, which: impl Which, name: &str, send: Send) {
    let question = rules::question(name);
    let reviewed = super::sync_setting::proof(s);
    s.open_dialog(
        which,
        Dialog::Confirm(Confirmation {
            title: question.title,
            detail: question.lines.join("\n").into(),
            cancel: rules::CANCEL,
            confirm: rules::CONFIRM,
            action: Box::new(move |s, tx| {
                if reviewed.is_some() && super::sync_setting::proof(s) == reviewed {
                    send(s, CONFIRM, tx);
                }
            }),
        }),
    );
}

/// The sentence under a row after the vault refused its change, in the
/// place and words of the row notices.
pub(super) fn refusal(s: &App, words: &str) -> El {
    note(s, words).px(S12).pb(S6)
}
