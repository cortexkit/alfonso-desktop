//! The notice in place of the panes while the CortexKit service refuses this
//! copy of Alfonso on every route. When it does, and what the notice says, are
//! core's rules ([`alfonso_core::wire::copy_refused`]). The panes behind it
//! stay as they are and come back once a route opens.

use alfonso_core::panes::doctor::CalledFrom;
use alfonso_core::panes::settings::updates;
use alfonso_core::wire::Link;
use alfonso_core::wire::copy_refused::{self as rules, Button, Refusal};
use alfonso_core::wire::recognition::{self, CHECK_COMPUTER};
use rune::{El, Tx};

use super::{DOCTOR_BUTTON, ServiceButton, notice_box, recovery};
use crate::dialog::doctor::ReturnTo;
use crate::icons;
use crate::shown::Shown;
use crate::state::{App, InWindow, Which};

#[cfg(test)]
mod tests;

/// Check again, or Restart Alfonso… while a newer version waits.
pub(crate) const PRIMARY: &str = "copy-refused-primary";
/// Wide enough for the title to stand on one line.
const WIDTH: f32 = 480.;

/// The refusal the notice stands for. A copy that Subconscious doesn't
/// recognise as it connects has the page of [`recovery`] instead.
pub(crate) fn stands(s: &App) -> Option<&Refusal> {
    match &*s.data.link {
        Link::Connected { .. } => s.data.copy_refused.as_ref(),
        _ => None,
    }
}

/// Whether the notice stands where window `which` would show its panes. A page
/// that works without the modules stays.
pub(crate) fn replaces_view(s: &App, which: impl Which) -> bool {
    stands(s).is_some() && !s.view_of(which).works_alone()
}

/// What the status bar says in place of the link, also beside a page that
/// stays.
pub(crate) fn status(s: &App) -> Option<String> {
    stands(s).map(|_| rules::TITLE.into())
}

/// Whether a newer version of Alfonso waits that a restart puts in place.
fn newer_waits(s: &App) -> bool {
    (s.data.updates.as_ref()).is_some_and(|source| source.facts.restarts_into().is_some())
}

pub(super) fn notice(s: &InWindow) -> Option<El> {
    let refusal = stands(s).filter(|_| replaces_view(s, s.id()))?;
    let notice = refusal.notice(newer_waits(s));
    let p = &s.palette;
    let check = recognition::Button::CheckAgain.label();
    let first = match notice.button {
        Button::CheckAgain if *s.data.trying_link => ServiceButton::busy(check, PRIMARY),
        Button::CheckAgain => ServiceButton::main(check, PRIMARY, check_again),
        Button::Restart => ServiceButton::main(updates::RESTART, PRIMARY, restart),
    };
    Some(notice_box(
        p,
        WIDTH,
        (&icons::CIRCLE_ALERT, p.danger),
        rules::TITLE,
        notice.line,
        (notice.command).map(|words| (words, recovery::command(s, words, copy))),
        vec![
            first,
            ServiceButton::plain((CHECK_COMPUTER, DOCTOR_BUTTON, check_computer)),
        ],
    ))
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
/// called from has no words for this notice.
fn check_computer(s: &mut App, tx: &mut Tx) {
    if stands(s).is_some() {
        s.open_doctor(
            tx.window_key(),
            CalledFrom::CommandList,
            None,
            Some(ReturnTo::Notice),
        );
    }
}

/// What the service says of a released copy it doesn't accept.
#[cfg(any(feature = "tooling", test))]
pub(crate) const RELEASED: &str = "CortexKit doesn't accept this copy of Alfonso: it is older \
    than version 0.2.0, or it was changed after it was signed. Install Alfonso again with `ck \
    setup alfonso-desktop`.";

/// The notice for a refusal with a command, for one without a message, and
/// while a newer version waits; and Settings, which stays, beside it.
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
