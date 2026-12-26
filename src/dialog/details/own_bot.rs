//! The GitHub row: whether the Fonso writes there as the person or through a
//! bot of its own, with the one button that helps. Its words are core's
//! ([`alfonso_core::panes::own_bot`]).

use alfonso_core::panes::own_bot::{self as rules, RowButton};
use rune::{Cursor, El, Tx};

use super::Opened;
use crate::state::{App, InWindow};
use crate::ui::action::{self, Weight};

pub(in crate::dialog) const BUTTON: &str = "details-github";

/// The most a button takes. It has the Fonso's name in it, so it may be wider
/// than the details' other buttons before its words are cut short.
const BUTTON_WIDTH: f32 = 320.;
/// As high as the row is with a line under its words, so that nothing moves as
/// the button or that line comes and goes.
const ROW_HEIGHT: f32 = 63.;

pub(super) fn shown(s: &App, opened: &Opened) -> Option<rules::Row> {
    let bot = s.data.own_bots.bots.get(opened.agent())?;
    rules::row(rules::offered(s.sample()), bot.standing.as_ref())
}

/// The row's button, for the arrows that go through the details' controls.
pub(super) fn button(s: &App, opened: &Opened) -> Option<RowButton> {
    shown(s, opened)?.button
}

/// The row on the window's GitHub page. Its icon has a coloured ground while
/// the bot's setup waits for the person.
pub(super) fn card_row(s: &InWindow, opened: &Opened, name: &str, tab: i32) -> Option<El> {
    use super::window::cards::{fact, glyph, under};
    let row = shown(s, opened)?;
    let button = row.button.map(|button| face(s, button, name, tab));
    let quiet = row.quiet.map(|quiet| under(s, quiet));
    let p = &s.palette;
    let sign = if row.needs {
        glyph(s, &crate::icons::GITHUB).fill(p.ask_wash)
    } else {
        glyph(s, &crate::icons::GITHUB)
    };
    Some(fact(s, "details-github-row", sign, row.words, quiet, button).min_h(ROW_HEIGHT))
}

fn face(s: &App, button: RowButton, name: &str, tab: i32) -> El {
    let (face, _) = action::draw(
        &s.palette,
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
}

fn press(s: &mut App, button: RowButton, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    match button {
        RowButton::Give | RowButton::Continue => {
            super::window::open_bot(s, tx);
        }
        // These open a page of GitHub's or the request's card, or ask the
        // vault again, which the row can't do yet.
        RowButton::ShowRequest
        | RowButton::OpenOnGitHub
        | RowButton::ChooseRepositories
        | RowButton::TryAgain => {}
    }
}
