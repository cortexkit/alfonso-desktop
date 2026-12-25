//! The dialog in which the person confirms permissions that count on
//! several of their computers and wait for them on this one, or lifts a
//! "no" that holds on several. It says every sentence that would be signed
//! and names the computers before its main button, which asks this computer
//! to check that it's the person. Core has its words
//! (`alfonso_core::panes::permissions::everywhere`).
//!
//! Nothing signs or publishes yet, so the main button does nothing. The
//! Permissions page opens the dialog only for the rows it marks, and it
//! marks none but a sample's.

use alfonso_core::panes::computer_check;
use alfonso_core::panes::permissions::everywhere::{Asks, Group, Review, RowId};
use alfonso_core::panes::permissions::{CANCEL as CANCEL_WORDS, CLOSE as CLOSE_WORDS};
use rune::{Cursor, El, Tx, col, el, row};

use super::permission_review::{button, footer, plain};
use super::{BODY_TAB, Dialog, Foot, Frame, Ground, Head, Weight, foot_action};
use crate::icons;
use crate::panes::catalog::mark;
use crate::state::{App, InWindow, Which};
use crate::ui::faces::faces;
use crate::ui::icon;
use crate::ui::scale::{RADIUS_CARD, S2, S6, S8, S10, S12, S16};

/// Cancel, which closes the dialog and signs nothing.
pub(crate) const CANCEL: &str = "permission-confirm-cancel";
/// Close, the only button once nothing is left to sign.
pub(crate) const CLOSE: &str = "permission-confirm-close";
/// Confirm, or Allow again.
pub(crate) const CONFIRM: &str = "permission-confirm-main";

const WIDTH: f32 = 500.;
const MARK: f32 = 14.;
/// The logo of the service a sentence names.
const LOGO: f32 = 18.;

pub struct Opened {
    /// The Permissions pane whose button opened it, which has the keyboard
    /// back once it closes.
    pane: u64,
    review: Review,
}

impl Opened {
    pub(super) fn pane(&self) -> u64 {
        self.pane
    }
}

/// Opens the dialog `asks` for the rows `rows` of the Permissions pane
/// `pane`, for the press `tx` handles. Nothing opens on a key's repeat,
/// under another dialog or menu, or for rows that no longer ask for it.
pub(crate) fn open(s: &mut App, pane: u64, asks: Asks, rows: &[RowId], tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let state = s.windows.get(window);
    if state.dialog.is_some() || state.menu.is_some() {
        return;
    }
    let Some(review) = state
        .panes
        .permissions
        .everywhere()
        .and_then(|held| held.review(asks, rows))
    else {
        return;
    };
    let opened = Dialog::PermissionConfirm(Box::new(Opened { pane, review }));
    s.open_dialog(window, opened);
    tx.instant();
}

/// Takes the rows `changed` out of the dialog open in window `which`: what
/// the person read isn't what would be signed for them any more. The press
/// is then made again on what is left.
pub(crate) fn leave_out(s: &mut App, which: impl Which, changed: &[RowId]) {
    if let Some(Dialog::PermissionConfirm(opened)) = &mut *s.windows.get_mut(which).dialog {
        opened.review.leave_out(changed);
    }
}

pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let view = opened.review.view();
    let head = Head::new(s, view.title.clone());
    let body = col()
        .w_full()
        .min_w(0.)
        .padding(S16)
        .gap(S12)
        .children(view.changed.as_deref().map(|line| {
            signed_line(&icons::INFO, line, p.warn, p.ink)
                .key("permission-confirm-changed")
                .role("status")
        }))
        .children(view.together.map(|line| plain(line, p.ink_2)))
        .children(view.groups.iter().map(|group| permissions(s, group)))
        .children(view.after.map(|line| plain(line, p.ink_2)));
    let mut foot = Foot::new([]);
    foot.cancel = true;
    foot.hide_escape_hint();
    match view.button {
        Some(words) => {
            foot.leading = Some(button(s, CANCEL, CANCEL_WORDS, |s, tx| {
                super::close(s, tx);
            }));
            // The button's spoken label says it, so the note is silent.
            let check = computer_check::badge();
            foot.actions
                .push(footer(s, check).bind(|note| note.a11y_hidden()));
            let spoken = format!("{words}, {}", computer_check::badge_spoken(check));
            foot.actions.push(
                foot_action(s, CONFIRM, words, Weight::Primary).bind(|button| {
                    button
                        .label(spoken)
                        .cursor(Cursor::Pointer)
                        .focusable(true)
                        .tab_index(BODY_TAB)
                        .press_on_return()
                        .on_press(|_: &mut App, _: &mut Tx| {})
                }),
            );
        }
        None => foot.actions.push(button(s, CLOSE, CLOSE_WORDS, |s, tx| {
            super::close(s, tx);
        })),
    }
    Frame {
        width: WIDTH,
        label: view.title,
        ground: Ground::Flat(p.sheet_2),
        // The keyboard starts on the dialog itself, never on its main
        // button, so a Return meant for something else confirms nothing.
        focus_surface: true,
        scroll: true,
        head,
        body,
        foot,
    }
}

/// A small sign and the line it stands before.
fn signed_line(glyph: &'static rune::Icon, line: &str, mark: rune::Color, ink: rune::Color) -> El {
    row()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S6)
        .child(el().pt(S2).child(icon(glyph, MARK, mark)).a11y_hidden())
        .child(plain(line, ink).grow(1.).shrink())
}

/// The sentences that count on the same computers, each with the Fonso it is
/// about before it and the logo of the service it names at its end, and
/// those computers.
fn permissions(s: &InWindow, group: &Group) -> El {
    let p = &s.palette;
    let count = group.sentences.len();
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            col()
                .role("list")
                .w_full()
                .min_w(0.)
                .radius(RADIUS_CARD)
                .fill(p.sheet)
                .border(1., p.rule)
                .border_layout()
                .children(group.sentences.iter().enumerate().map(|(at, sentence)| {
                    row()
                        .role("listitem")
                        .w_full()
                        .min_w(0.)
                        .px(S12)
                        .py(S8)
                        .border_sides([0., 0., if at + 1 < count { 1. } else { 0. }, 0.], p.rule)
                        .border_layout()
                        .center_y()
                        .gap(S10)
                        .children(sentence.who.as_ref().and_then(|who| faces(s, who)))
                        .child(plain(&sentence.words, p.ink).grow(1.).shrink())
                        .children(
                            sentence
                                .service
                                .as_deref()
                                .map(|package| mark::service(s, package, LOGO)),
                        )
                })),
        )
        .child(signed_line(
            &icons::MONITOR,
            &group.computers,
            p.ink_3,
            p.ink_2,
        ))
}
