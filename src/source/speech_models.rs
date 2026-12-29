//! Reads the models that turn speech into text on this computer, and sends the
//! download, stop or removal a press asked for. When to read and what an answer
//! means is decided in [`alfonso_core::wire::speech_models`]. The chosen model
//! is a separate setting of Voice and Media.
//!
//! What is read lives here and not in the dialog, so that a download goes on
//! being known while the dialog is closed. The list is read while the dialog
//! is in sight, and nothing is ever downloaded or removed without a press.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use alfonso_core::panes::speech_model::{Choice, Here, Next, View, view};
use alfonso_core::wire::speech_models::{self as wire, Answer, Ask, Followed, Models, Write};

use super::Data;
use crate::dialog::Dialog;
use crate::shown::Shown;
use crate::state::{App, WindowId};

mod personal;

/// The models and their downloads, for every window.
#[derive(Default)]
pub(crate) struct Held {
    pub(crate) models: Models,
    /// The windows that showed the dialog at the last poll, each with whether
    /// it was the active one.
    seen: BTreeSet<(u64, bool)>,
    /// What a settings read proved, or what a sample or test supplied.
    choice: Choice,
    personal: personal::Settings,
    /// The same for the engine that voice messages go to without a model.
    next: Option<Next>,
    /// The same for the disk's free space.
    free: Option<u64>,
    /// In a test, the calls that would have left, in order. None leaves.
    #[cfg(test)]
    pub(crate) sent: Option<Vec<Sent>>,
}

/// One call, as it would have gone.
#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Sent {
    Read(Ask),
    Write(String, Write),
    /// The person's choice, which is a setting and no call to the engine.
    Choice(String),
}

/// Which model the person chose, or the default Voice and Media declared.
pub(crate) fn choice(s: &App) -> &Choice {
    &s.data.speech_models.choice
}

pub(crate) use personal::{choice_failure, choice_revision, saving, want_choice};
pub(super) use personal::{settings_watch, settings_watch_lost, wants_watch};

/// Starts the one settings write after the window has authorized this model's button press.
pub(crate) fn choose(s: &mut App, window: WindowId, opening: u64, id: &str) {
    let simulated = s.sample();
    #[cfg(test)]
    let simulated = simulated || Shown::peek(&s.data.speech_models).sent.is_some();
    if simulated {
        // A sample has no settings file. Keep its choice in memory only.
        Shown::apply(&mut s.data.speech_models, |held| {
            if held.choice == Choice::NotDeclared {
                return false;
            }
            held.choice = Choice::Model(id.to_owned());
            held.personal.given_choice();
            #[cfg(test)]
            if let Some(sent) = &mut held.sent {
                sent.push(Sent::Choice(id.to_owned()));
            }
            true
        });
        return;
    }
    personal::choose(s, window, opening, id);
}

/// What the dialog shows now, with the model `picked` in it and the one it
/// `asks` about.
pub(crate) fn shown(s: &App, picked: Option<&str>, asks: Option<&str>) -> View {
    let held = &*s.data.speech_models;
    // Which engine would take the voice messages is routing's to say, and
    // nobody asks it for this yet: without an answer the dialog says nothing
    // about it.
    let here = Here {
        choice: Some(choice(s)),
        next: held.next.as_ref(),
        // The model folder need not be on the service's data volume.
        free: held.free,
    };
    let mut shown = view(&held.models, picked, asks, here);
    if held.personal.checking() {
        shown.await_choice();
    }
    shown
}

/// Whether the window `window` shows the dialog.
fn shows(s: &App, window: WindowId) -> bool {
    opening_number(s, window).is_some()
}

fn opening_number(s: &App, window: WindowId) -> Option<u64> {
    match Shown::peek(&s.windows.get(window).dialog) {
        Some(Dialog::SpeechModel(opened)) => Some(opened.opening),
        _ => None,
    }
}

/// The dialog is opened in a window: what earlier presses came to is no answer
/// to it, unless another window still shows it.
pub(crate) fn opening(s: &mut App) {
    if !s.windows.ids().into_iter().any(|window| shows(s, window)) {
        Shown::quiet(&mut s.data.speech_models).models.put_away();
    }
}

/// The person asks to have the list read again.
pub(crate) fn look_again(s: &mut App) {
    s.data.speech_models.models.look_again();
    want_choice(s);
}

/// Notes which windows show the dialog, starts the reads that are due and says
/// when to look again.
pub(crate) fn poll(s: &mut App) -> Option<Duration> {
    let mut seen = BTreeSet::new();
    for window in s.windows.ids() {
        if shows(s, window) {
            let active = *Shown::peek(&s.windows.get(window).window_active);
            seen.insert((s.windows.number(window), active));
        }
    }
    let now = crate::gate::now(s);
    let held = Shown::quiet(&mut s.data.speech_models);
    // A window that comes forward asks again: the person may have installed a
    // driver meanwhile. One that goes to the back asks for nothing.
    let came = seen.iter().any(|(window, active)| {
        !held.seen.contains(&(*window, *active))
            && (*active || !held.seen.contains(&(*window, true)))
    });
    let in_sight = !seen.is_empty();
    held.seen = seen;
    if came {
        held.models.look();
    }
    let asks = held.models.next_reads(in_sight, now);
    let due = held.models.due_in(in_sight, now);
    Shown::apply(&mut s.data.speech_models, |held| held.models.grew_slow(now));
    for ask in asks {
        read(s, ask);
    }
    personal::poll(s, in_sight, came);
    due
}

fn read(s: &mut App, ask: Ask) {
    #[cfg(test)]
    if let Some(sent) = &mut Shown::quiet(&mut s.data.speech_models).sent {
        sent.push(Sent::Read(ask));
        return;
    }
    let asked = ask.clone();
    let started = Shown::peek(&s.live).as_ref().and_then(|live| {
        let consumer = live.consumer.get()?.clone();
        let out = live.out.clone();
        live.runtime.spawn(async move {
            match asked {
                Ask::List(ticket) => {
                    let answer = wire::read(&consumer).await;
                    out.change(move |data| list_answered(data, ticket, answer));
                }
                Ask::Job { id, job } => {
                    let answer = wire::follow(&consumer, &job).await;
                    out.change(move |data| job_answered(data, &id, &job, answer, Instant::now()));
                }
            }
        });
        Some(())
    });
    if started.is_none() {
        let now = crate::gate::now(s);
        match ask {
            Ask::List(ticket) => list_answered(&mut s.data, ticket, Err(wire::Unread)),
            Ask::Job { id, job } => job_answered(&mut s.data, &id, &job, Followed::Unread, now),
        }
    }
}

pub(crate) fn list_answered(
    data: &mut Data,
    ticket: wire::Ticket,
    answer: Result<Vec<wire::Model>, wire::Unread>,
) {
    Shown::apply(&mut data.speech_models, |held| {
        held.models.list_answered(ticket, answer)
    });
}

pub(crate) fn job_answered(data: &mut Data, id: &str, job: &str, answer: Followed, now: Instant) {
    Shown::apply(&mut data.speech_models, |held| {
        held.models.job_answered(id, job, answer, now)
    });
}

/// Sends the write that `begin` notes for the model `id`, once, for a press
/// the input gate let through. False, sending nothing, where the model's state
/// has no such write now.
pub(crate) fn send(
    s: &mut App,
    id: &str,
    begin: impl FnOnce(&mut Models) -> Option<Write>,
) -> bool {
    let Some(write) = begin(&mut s.data.speech_models.models) else {
        return false;
    };
    #[cfg(test)]
    if let Some(sent) = &mut Shown::quiet(&mut s.data.speech_models).sent {
        sent.push(Sent::Write(id.to_owned(), write));
        return true;
    }
    let started = Shown::peek(&s.live).as_ref().and_then(|live| {
        let consumer = live.consumer.get()?.clone();
        let out = live.out.clone();
        let (id, write) = (id.to_owned(), write.clone());
        live.runtime.spawn(async move {
            let answer = wire::send(&consumer, &write, &id).await;
            out.change(move |data| answered(data, &id, answer));
        });
        Some(())
    });
    if started.is_none() {
        let answer = wire::answer(&write, Err(alfonso_core::wire::no_link()));
        answered(&mut s.data, id, answer);
        s.wake_for_poll();
    }
    true
}

pub(crate) fn answered(data: &mut Data, id: &str, answer: Answer) {
    data.speech_models.models.answered(id, answer);
}

/// The connection to this computer's daemon came back.
pub(super) fn connection_changed(data: &mut Data) {
    Shown::quiet(&mut data.speech_models).models.look();
    personal::connection_changed(data);
}

/// What stands in for the answers of other modules, for a picture or a test.
pub(crate) fn scene(
    s: &mut App,
    models: Models,
    choice: Choice,
    next: Option<Next>,
    free: Option<u64>,
) {
    let held = &mut *s.data.speech_models;
    held.models = models;
    held.choice = choice;
    held.personal.given_choice();
    held.next = next;
    held.free = free;
}
