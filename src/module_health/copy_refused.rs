//! Pages for a copy of Alfonso that CortexKit is still checking or has refused.

use alfonso_core::panes::doctor::CalledFrom;
use alfonso_core::panes::settings::updates;
use alfonso_core::wire::Link;
use alfonso_core::wire::copy_refused::{self as rules, Button, Refusal};
use alfonso_core::wire::recognition::{self, CHECK_COMPUTER};
use rune::{El, Tx};

use super::welcome::tile;
use super::whole::{self, Sheet};
use super::{DOCTOR_BUTTON, recovery};
use crate::dialog::doctor::ReturnTo;
use crate::icons;
use crate::shown::Shown;
use crate::state::{App, InWindow};

#[cfg(test)]
mod tests;

/// Check again, or Restart Alfonso… while a newer version waits.
pub(crate) const PRIMARY: &str = "copy-refused-primary";
/// The page.
pub(crate) const REFUSED: &str = "copy-refused";
pub(crate) const STILL_CHECKING: &str = "copy-still-checking";

/// The refusal the page stands for. A copy that Subconscious doesn't
/// recognise as it connects has the page of [`recovery`] instead.
pub(crate) fn stands(s: &App) -> Option<&Refusal> {
    match &*s.data.link {
        Link::Connected { .. } => s.data.copy_refused.as_ref(),
        _ => None,
    }
}

/// Whether a newer version of Alfonso waits that a restart puts in place.
fn newer_waits(s: &App) -> bool {
    (s.data.updates.as_ref()).is_some_and(|source| source.facts.restarts_into().is_some())
}

pub(super) fn draw(s: &InWindow, refusal: &Refusal) -> El {
    let notice = refusal.notice(newer_waits(s));
    let p = &s.palette;
    let check = recognition::Button::CheckAgain.label();
    let first = match notice.button {
        Button::CheckAgain if *s.data.trying_link => whole::busy(p, check, PRIMARY),
        Button::CheckAgain => whole::main(p, check, PRIMARY, check_again),
        Button::Restart => whole::main(p, updates::RESTART, PRIMARY, restart),
    };
    let sheet = Sheet {
        command: (notice.command)
            .map(|words| (words.to_owned(), recovery::command(s, words, copy))),
        buttons: vec![
            first,
            whole::plain(p, CHECK_COMPUTER, DOCTOR_BUTTON, check_computer),
        ],
        first: Some(PRIMARY),
        ..Sheet::new(tile(p, &icons::CIRCLE_ALERT), rules::TITLE, notice.line)
    };
    whole::draw(s, REFUSED, Some(sheet), Vec::new(), true)
}

pub(super) fn draw_still_checking(s: &InWindow) -> El {
    let sheet = Sheet::new(
        tile(&s.palette, &icons::CIRCLE_ALERT),
        "CortexKit is still checking this copy of Alfonso",
        "If a question about Alfonso is open on this computer, answer it there. Alfonso goes on by itself after that.",
    );
    whole::draw(s, STILL_CHECKING, Some(sheet), Vec::new(), true)
}

fn check_again(s: &mut App, tx: &mut Tx) {
    // Connecting needs no write authorization, but a window running a script
    // for pictures must not touch the connection.
    if stands(s).is_some()
        && !*s.data.trying_link
        && !s.windows.get(tx.window_key()).gate.looks_only()
        && let Some(live) = &*s.live
        && live.connect_anew()
    {
        *s.data.trying_link = true;
    }
}

/// Opens the question that comes before a restart.
fn restart(s: &mut App, tx: &mut Tx) {
    if stands(s).is_some() {
        crate::dialog::restart::open(s, tx);
    }
}

fn copy(s: &mut App, tx: &mut Tx) {
    let command = (Shown::peek(&s.data.copy_refused).as_ref())
        .and_then(|refusal| refusal.notice(false).command.map(str::to_owned));
    if let Some(command) = command {
        crate::panes::document::copy_text(s, command, tx);
    }
}

/// Opens the doctor as the command list does: its line about where it was
/// called from has no words for this page.
fn check_computer(s: &mut App, tx: &mut Tx) {
    if stands(s).is_some() {
        s.press_doctor(CalledFrom::CommandList, None, Some(ReturnTo::Notice), tx);
    }
}

/// What the service says of a released copy it doesn't accept.
#[cfg(any(feature = "tooling", test))]
pub(crate) const RELEASED: &str = "CortexKit doesn’t accept this copy of Alfonso: it is older \
    than version 0.2.0, or it was changed after it was signed. Install Alfonso again with `ck \
    setup alfonso-desktop`.";

/// The page for a refusal with a command, for one without a message, and while
/// a newer version waits; and in place of Settings.
#[cfg(any(feature = "tooling", test))]
pub(crate) const SCENES: &[crate::Scene] = &[
    ("copy-refused", |s| refused(s, RELEASED)),
    ("copy-refused-no-message", |s| refused(s, "")),
    ("copy-refused-newer-waits", |s| {
        crate::panes::settings::restart_page(s);
        refused(s, RELEASED);
    }),
    ("copy-refused-settings", |s| {
        refused(s, RELEASED);
        s.show_view_keyed(crate::views::SETTINGS_PLACE);
    }),
    ("copy-still-checking", |s| {
        s.show_view_keyed("Fleet");
        *s.data.link = Link::Connected {
            modules: 12,
            ready: 12,
        };
        *s.data.copy_still_checking = true;
    }),
];
#[cfg(not(any(feature = "tooling", test)))]
pub(crate) const SCENES: &[crate::Scene] = &[];

#[cfg(any(feature = "tooling", test))]
fn refused(s: &mut App, message: &str) {
    s.show_view_keyed("Fleet");
    *s.data.link = Link::Connected {
        modules: 12,
        ready: 12,
    };
    *s.data.copy_refused = Some(Refusal::read(message));
}
