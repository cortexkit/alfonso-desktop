//! The GitHub row: whether the Fonso writes there as the person or through a
//! bot of its own, with the one button that helps. Its words are core's
//! ([`alfonso_core::panes::own_bot`]).

use alfonso_core::panes::own_bot::{self as rules, RowButton};
use rune::{Cursor, El, Tx, row as flex_row, text};

use super::{Opened, draw};
use crate::dialog::own_bot;
use crate::state::{App, InWindow};
use crate::ui::action::{self, Weight};
use crate::ui::scale::BODY;

pub(in crate::dialog) const BUTTON: &str = "details-github";

/// The most a button takes. It has the Fonso's name in it, so it may be wider
/// than the details' other buttons before its words are cut short.
const BUTTON_WIDTH: f32 = 320.;

fn shown(s: &App, opened: &Opened) -> Option<rules::Row> {
    let bot = s.data.own_bots.bots.get(opened.agent())?;
    rules::row(rules::offered(s.sample()), bot.standing.as_ref())
}

/// The row's button, for the arrows that go through the details' controls.
pub(super) fn button(s: &App, opened: &Opened) -> Option<RowButton> {
    shown(s, opened)?.button
}

pub(super) fn row_of(s: &InWindow, opened: &Opened, name: &str, tab: i32) -> Option<El> {
    let p = &s.palette;
    let row = shown(s, opened)?;
    let words = |words: String, ink| {
        text(words)
            .font(BODY)
            .color(ink)
            .min_w(0.)
            .shrink()
            .wrap()
            .wrap_anywhere()
    };
    let value = flex_row()
        .min_w(0.)
        .flex_wrap()
        .child(words(row.words, if row.needs { p.ask_ink } else { p.ink }))
        .children(
            row.quiet
                .map(|quiet| words(format!("\u{a0}· {quiet}"), p.ink_3)),
        );
    let button = row.button.map(|button| {
        let (face, _) = action::draw(
            p,
            &button.label(name),
            Weight::Plain,
            action::Size::Form,
            None,
            BUTTON_WIDTH,
        );
        face.key(BUTTON)
            .focusable(true)
            .tab_index(tab)
            .keyboard_focus_only()
            .press_on_return()
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut App, tx: &mut Tx| press(s, button, tx))
    });
    Some(
        draw::base_row(s, "details-github-row", rules::GITHUB, value, button)
            // As high with its button as without.
            .min_h(58.),
    )
}

fn press(s: &mut App, button: RowButton, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    match button {
        RowButton::Give | RowButton::Continue => {
            let Some(agent) =
                super::opened(s, tx.window_key()).map(|opened| opened.agent().to_owned())
            else {
                return;
            };
            own_bot::open(s, &agent, BUTTON, tx);
        }
        // These open a page of GitHub's or the request's card, or ask the
        // vault again, which the row can't do yet.
        RowButton::ShowRequest
        | RowButton::OpenOnGitHub
        | RowButton::ChooseRepositories
        | RowButton::TryAgain => {}
    }
}
