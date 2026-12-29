//! What Sign-ins & keys says about the program a sign-in works through,
//! such as Claude Code: Add's last page when the sign-in it just finished
//! needs one that isn't ready, and the quiet line under the row of such a
//! sign-in. Which sign-in needs which program comes from the service's own
//! rows, never from a list here.

use std::time::{Duration, Instant};

use alfonso_core::panes::harness_install::{self as rules, Opens};
use alfonso_core::sign_ins::state::Finished;
use alfonso_core::sign_ins::uses::Listing;
use alfonso_core::sign_ins::words;
use alfonso_core::spoken;
use alfonso_core::wire::connectors::Connector;
use alfonso_core::wire::harness_programs::Write;
use rune::{El, Tx, row, text};

use super::add;
use crate::dialog::{Frame, SURFACE};
use crate::shown::Shown;
use crate::state::{App, InWindow};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{QUESTION, S6, S8, S10, S12};

/// How long Add waits for the programs to be read before it closes as it
/// does after any other sign-in.
const WAITS: Duration = Duration::from_secs(3);

/// The button that closes Add while it waits.
pub(super) const DONE: &str = "sign-ins-add-done";

/// A sign-in Add finished, whose program isn't known yet.
pub(super) struct Waiting {
    finished: Finished,
    since: Instant,
    /// How many status reads were answered when the sign-in ended.
    answers: u64,
}

/// What becomes of Add once a sign-in it started ended.
enum Next {
    /// Nothing more to ask: it closes.
    Close,
    /// It asks to install this program, or shows that it is being installed.
    Asks(String),
    Waits,
}

fn next(s: &App, waiting: &Waiting) -> Next {
    let programs = &s.data.harness_programs.programs;
    let id = &waiting.finished.id;
    match (
        programs.needed_by(id),
        rules::asked_after_sign_in(programs, id),
    ) {
        (_, Some(harness)) => Next::Asks(harness.to_owned()),
        // Ready, or one this app can't install, which the row says.
        (Some(_), None) => Next::Close,
        // The rows say which sign-ins need a program, and this isn't one.
        (None, None) if programs.names_sign_ins() => Next::Close,
        _ if programs.answers() > waiting.answers
            || crate::gate::now(s).duration_since(waiting.since) >= WAITS =>
        {
            Next::Close
        }
        _ => Next::Waits,
    }
}

/// Takes the sign-in the vault finished since the last poll, whoever began
/// it, and settles what Add shows next. Whether anything changed.
pub(super) fn update(s: &mut App, tx: &mut Tx) -> bool {
    // This runs at every poll, so it marks nothing as changed unless a
    // sign-in has just finished.
    let finished = Shown::quiet(&mut s.panes.sign_ins).vault.take_finished();
    if let Some(finished) = finished {
        crate::source::harness_programs::signed_in(s);
        Shown::quiet(&mut s.data.outbox).accounts_changed();
        s.wake_for_poll();
        // Only Add's own flow, while its dialog still shows, goes on to ask.
        if finished.added && open_window(s).is_some() {
            s.panes.sign_ins.program = Some(Waiting {
                finished,
                since: crate::gate::now(s),
                answers: s.data.harness_programs.programs.answers(),
            });
        }
    }
    let Some(waiting) = &s.panes.sign_ins.program else {
        return false;
    };
    let window = open_window(s);
    match next(s, waiting) {
        Next::Waits if window.is_some() => return false,
        Next::Asks(harness) => {
            let name = waiting.finished.name.clone();
            s.panes.sign_ins.program = None;
            if let Some(window) = window {
                crate::dialog::harness_program::follow_sign_in(
                    s,
                    window,
                    &harness,
                    name.as_deref(),
                );
                // The step's control that had the keyboard is gone. The
                // question itself takes it, so Return installs nothing.
                if s.windows.id_of(tx.window_key()) == window {
                    crate::ui::focus_when_shown(tx, SURFACE);
                }
            }
        }
        Next::Waits | Next::Close => s.panes.sign_ins.program = None,
    }
    true
}

/// How long until Add stops waiting.
pub(crate) fn due(s: &App) -> Option<Duration> {
    let waiting = s.panes.sign_ins.program.as_ref()?;
    Some((waiting.since + WAITS).saturating_duration_since(crate::gate::now(s)))
}

/// The window whose dialog is Add.
fn open_window(s: &App) -> Option<crate::state::WindowId> {
    s.windows
        .ids()
        .into_iter()
        .find(|&window| add::shown_in(s, window))
}

/// Add while the programs are being read: what is done already, and a way
/// out.
pub(super) fn waiting_frame(s: &App, waiting: &Waiting) -> Frame {
    let done = add::primary_button(s, DONE, rules::DONE, true, |s: &mut App, tx: &mut Tx| {
        crate::dialog::close(s, tx);
    });
    add::ended_frame(
        s,
        words::add_step_title(false, &waiting.finished.service),
        add::body([
            add::body_line(s, &rules::signed_in(waiting.finished.name.as_deref())).role("status"),
        ]),
        done,
    )
}

/// The key of the button in the line under the listing `at`.
pub(super) fn button_key(pane: u64, at: &Listing) -> String {
    format!("{}-program", super::row_key(pane, at))
}

/// The line under the row of `connector`, a sign-in of this computer whose
/// program isn't ready, with its button.
pub(super) fn under_row(
    s: &InWindow,
    pane: u64,
    connector: &Connector,
    at: &Listing,
) -> Option<El> {
    if connector.home_computer.is_some() {
        return None;
    }
    let programs = &s.data.harness_programs.programs;
    let says = rules::sign_in_line(programs, &connector.id)?;
    let harness = programs.needed_by(&connector.id)?.harness.clone();
    let key = button_key(pane, at);
    let button = says.button.map(|(label, opens)| {
        let from = key.clone();
        super::list::command(
            s,
            &label,
            Weight::Plain,
            Size::Compact,
            true,
            move |s: &mut App, tx: &mut Tx| match opens {
                Opens::Install => {
                    crate::dialog::harness_program::open(
                        s,
                        &harness,
                        Write::Install,
                        true,
                        &from,
                        tx,
                    );
                }
                Opens::Remove => {}
                Opens::Settings => crate::dialog::harness_program::open_settings(s, tx),
            },
        )
        .key(key.clone())
        .label(spoken::about(
            &label,
            &super::list::called(s, connector, at),
            sentences::Language::English,
        ))
    });
    Some(
        row()
            .w_full()
            .min_w(0.)
            .flex_wrap()
            .center_y()
            .gap(S8)
            // Under the row's name, past its arrow and its tile.
            .pl(S12 + 13. + S8 + 27. + S8)
            .pr(S12)
            .pb(S10)
            .child(
                text(says.words)
                    .font(QUESTION)
                    .color(s.palette.ink_3)
                    .key(format!("{}-line", button_key(pane, at)))
                    .min_w(0.)
                    .shrink()
                    .wrap_anywhere()
                    .role("status"),
            )
            .children(button.map(|button| button.py(0.).gap(S6))),
    )
}
