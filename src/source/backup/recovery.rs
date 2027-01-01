//! Moving the account's recovery copy to the vault's recovery key, for the
//! Backup & Restore place's Recovery card: the move goes out once, after the
//! person's press passed the input gate, and waits for this computer's
//! check, which engram asks for. Whatever it answers, the overview is read
//! once afterwards, because the overview's watch need not say what the move
//! changed. Nothing is sent again by itself.

use alfonso_core::panes::backup::recovery::{self as rules, After};
use alfonso_core::panes::backup::setup;
use alfonso_core::wire::backup::{self, Failure, Moved, Overview, checked_options};
use alfonso_core::wire::outbox;

use super::{Event, Held, Prompt, call, call_with, jobs, replace};
use crate::shown::Shown;
use crate::state::App;

/// The person's move of the recovery copy: under way, or what its answer
/// came to until the overview read after it answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moving {
    /// Matches an answer to the press that sent it. engram's move takes no
    /// request key, so this one never leaves the app: a move pressed again
    /// after a lost answer is safe, because engram answers an account
    /// already moved with `moved: true` and asks nothing.
    key: String,
    /// Waiting for engram and this computer's check.
    pub out: bool,
    /// What the last answer came to, when it moved nothing.
    pub after: Option<After>,
    /// What the person saw when pressing Move. The card keeps its geometry
    /// while the check is open; presses still use the current recovery state.
    pub drawn: Option<rules::Card>,
    /// As for [`super::Writing::cannot_ask`].
    pub cannot_ask: bool,
}

impl Moving {
    /// The move as a scene shows it: out, or answered with `after`.
    pub fn seeded(out: bool, after: Option<After>) -> Self {
        Self {
            key: String::new(),
            out,
            after,
            drawn: None,
            cannot_ask: false,
        }
    }
}

/// Sends the move. The caller has let the person's press through the input
/// gate.
pub fn recovery_move(s: &mut App, drawn: rules::Card) {
    if Shown::peek(&s.data.backup)
        .recovery
        .as_ref()
        .is_some_and(|moving| moving.out)
    {
        return;
    }
    let key = outbox::new_id();
    s.data.backup.recovery = Some(Moving {
        key: key.clone(),
        out: true,
        after: None,
        drawn: Some(drawn),
        cannot_ask: false,
    });
    call_with(
        s,
        backup::recovery_move(),
        checked_options(),
        move |result| Event::Moved(key, backup::answer(result, "move")),
    );
}

/// Reads the overview once, after a move or a failed recovery-key check.
pub fn read_overview(s: &mut App) {
    call(s, backup::overview(), |result| {
        Event::Reread(backup::answer(result, "overview"))
    });
}

/// Whether `event` answers the move held, so the overview is read again.
pub(super) fn answers_move(held: &Held, event: &Event) -> bool {
    matches!(event, Event::Moved(key, _)
        if held.recovery.as_ref().is_some_and(|moving| &moving.key == key))
}

/// The move answered; true when what a window draws changed.
pub(super) fn moved(
    held: &mut Held,
    key: String,
    result: Result<Moved, Failure>,
    prompt: Prompt,
) -> bool {
    let Some(moving) = held.recovery.as_mut().filter(|moving| moving.key == key) else {
        return false;
    };
    moving.out = false;
    moving.drawn = None;
    moving.after = match result {
        Ok(_) => None,
        Err(failure) => Some(match rules::after(&failure) {
            After::Said(first) => {
                moving.cannot_ask = jobs::cannot_ask(&failure);
                After::Said(jobs::with_prompt(first, &failure, prompt))
            }
            after => after,
        }),
    };
    true
}

/// The overview read after the move answered; true when what a window
/// draws changed. Once it has, it says whether the move waits or was
/// declined, so the press's own word on that is put away; words for any
/// other refusal stay until the next press.
pub(super) fn reread(held: &mut Held, result: Result<Overview, Failure>) -> bool {
    let overview = match result {
        Ok(overview) => overview,
        Err(failure) => {
            return replace(
                &mut held.overview_failure,
                jobs::read_failure("how backups stand", &failure),
            );
        }
    };
    let mut changed = held.setup.notice(setup::shown(overview.setup.clone()));
    changed |= replace(&mut held.overview, overview);
    changed |= held.overview_failure.take().is_some();
    changed |= held.overview_damage.take().is_some();
    if let Some(moving) = held.recovery.as_mut().filter(|moving| {
        !moving.out && matches!(moving.after, Some(After::Waiting | After::Declined))
    }) {
        moving.after = None;
        changed = true;
    }
    changed
}
