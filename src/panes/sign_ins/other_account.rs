//! The page a sign-in made again shows when the person used another account
//! than the saved one: whose sign-in Alfonso keeps, whether the new account
//! may take its place, and the two answers. It stands where the sign-in's
//! own steps stood, under the row in Sign-ins & keys or under an install
//! card's row. Core decides when it is asked and words it
//! (`alfonso_core::sign_ins::state::Panel::account_question`).
//!
//! Keeping the saved account is the answer everything careless leads to: it
//! has the keyboard first, and Escape means it.

use alfonso_core::sign_ins::state::{PanelPhase, WriteId};
use alfonso_core::sign_ins::words::AccountQuestion;
use rune::{El, Key, Mods, Tx, row};

use super::{actions, connect, more_access, note, session};
use crate::panes::flows::line;
use crate::state::{App, WindowId};
use crate::ui::REGULAR;
use crate::ui::scale::{BODY, S8};

/// The button that keeps the saved account.
pub(super) const KEEP: &str = "sign-ins-keep-account";
/// The button that lets the account just used replace it.
pub(super) const REPLACE: &str = "sign-ins-replace-account";

/// The page for the panel `id` in pane `pane`.
pub(super) fn draw(s: &App, pane: u64, id: WriteId, question: &AccountQuestion) -> El {
    let p = &s.palette;
    let body = |words: &str| {
        line(words, BODY.size, REGULAR, p.ink)
            .min_w(0.)
            .wrap_anywhere()
            .role("status")
    };
    session::step_box(s, page_key(pane, id), question.title)
        .child(body(&question.text))
        .child(body(question.permissions))
        .child(note(s, question.again))
        .child(
            row()
                .min_w(0.)
                .flex_wrap()
                .center_y()
                .gap(S8)
                .child(session::action(
                    s,
                    &question.keep,
                    KEEP,
                    session::DISMISSES,
                    Some("Esc"),
                    false,
                    move |s, tx| keep(s, pane, id, tx),
                ))
                .child(session::action(
                    s,
                    question.replace,
                    REPLACE,
                    session::ENDS,
                    None,
                    false,
                    move |s, tx| {
                        actions::control(s, REPLACE, tx, |state, input| {
                            state.vault.replace_account(id, input)
                        });
                    },
                )),
        )
        // In a dialog Escape would close the whole dialog; here it answers only
        // this question.
        .on_key(move |s: &mut App, event, tx| {
            if event.key != Key::Escape || event.mods != Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                keep(s, pane, id, tx);
            }
            true
        })
}

fn page_key(pane: u64, id: WriteId) -> String {
    format!("sign-ins-{pane}-account-{id:?}")
}

/// Gives Keep the keyboard as the page of the panel `id` appears in pane
/// `pane`, and brings the whole page into sight: it is taller than the step
/// it replaces, and a key must not answer what the person can't see.
pub(super) fn take_keyboard(pane: u64, id: WriteId, tx: &mut Tx) {
    crate::ui::focus_when_shown(tx, KEEP);
    tx.scroll_into_view(page_key(pane, id));
}

/// Keep, or Escape: the question goes and nothing was changed.
fn keep(s: &mut App, pane: u64, id: WriteId, tx: &mut Tx) {
    let asked = s
        .panes
        .sign_ins
        .vault
        .panel()
        .is_some_and(|panel| panel.id() == id && panel.account_question().is_some());
    if asked {
        actions::cancel_panel(s, pane, tx);
    }
}

/// The panel whose page a card's row or button shows in the dialog over
/// `window`.
pub(super) fn in_dialog(s: &App, window: WindowId) -> Option<WriteId> {
    let panel = s.panes.sign_ins.vault.panel()?;
    (*panel.phase() == PanelPhase::AccountChanged
        && (more_access::shows(s, window, panel)
            || connect::window_needs(s, window).contains(panel.connect()?)))
    .then(|| panel.id())
}
