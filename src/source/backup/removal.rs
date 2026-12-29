//! Finishing the removal of a computer from the backup, for the Backup &
//! Restore place's Computers card: it goes out once, after the person's press
//! passed the input gate, and waits for this computer's check, which engram
//! asks for. Whatever it answers, the overview and the computers are read once
//! afterwards. Nothing is sent again by itself.

use alfonso_core::panes::backup::{jobs, removal as rules};
use alfonso_core::wire::backup::{self, Failure, Finished, checked_options};
use alfonso_core::wire::outbox;

use super::{Event, Held, Prompt, call_with};
use crate::shown::Shown;
use crate::state::App;

/// The person's press on one computer's row: under way, or what it came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finishing {
    /// Matches an answer to the press that sent it; it never leaves the app.
    key: String,
    /// The computer's id in the backup.
    pub computer: String,
    /// Waiting for engram and this computer's check.
    pub out: bool,
    /// Why nothing changed, when nothing did.
    pub said: Option<String>,
    /// As for [`super::Writing::cannot_ask`].
    pub cannot_ask: bool,
}

impl Finishing {
    /// The press as a scene shows it.
    pub fn seeded(computer: &str, out: bool, said: Option<String>) -> Self {
        Self {
            key: String::new(),
            computer: computer.into(),
            out,
            said,
            cannot_ask: false,
        }
    }
}

/// Sends it for `computer`. The caller has let the person's press through the
/// input gate.
pub fn finish_removal(s: &mut App, computer: &str) {
    if under_way(s) {
        return;
    }
    let key = outbox::new_id();
    s.data.backup.removal = Some(Finishing {
        key: key.clone(),
        computer: computer.to_owned(),
        out: true,
        said: None,
        cannot_ask: false,
    });
    call_with(
        s,
        backup::finish_removal(computer),
        checked_options(),
        move |result| Event::Removed(key, backup::answer(result, "removal")),
    );
}

/// Whether a press waits for its answer. One runs at a time: each asks this
/// computer's check.
pub fn under_way(s: &App) -> bool {
    Shown::peek(&s.data.backup)
        .removal
        .as_ref()
        .is_some_and(|finishing| finishing.out)
}

/// Whether `event` answers the press held, so the lists are read again.
pub(super) fn answers(held: &Held, event: &Event) -> bool {
    matches!(event, Event::Removed(key, _)
        if held.removal.as_ref().is_some_and(|finishing| &finishing.key == key))
}

/// The press was answered; true when what a window draws changed.
pub(super) fn answered(
    held: &mut Held,
    key: String,
    result: Result<Finished, Failure>,
    prompt: Prompt,
) -> bool {
    let Some(finishing) = held
        .removal
        .as_mut()
        .filter(|finishing| finishing.key == key)
    else {
        return false;
    };
    finishing.out = false;
    if let Err(failure) = result {
        let first = rules::after(&failure);
        finishing.said = Some(jobs::with_prompt(first, &failure, prompt));
        finishing.cannot_ask = jobs::cannot_ask(&failure);
    }
    true
}
