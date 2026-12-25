use alfonso_core::panes::persona_config::abilities::{
    BatchBefore, Change, Checked, batch_refusal_words,
};
use alfonso_core::wire::ability_access::{GrantResult, Refusal};
use rune::Tx;

use super::{Opened, ability_place, ability_read, opened, opening_mut, source};
use crate::dialog::Dialog;
use crate::state::{App, WindowId};

pub(super) const CHECK_AGAIN: &str = "Check again";
const UNKNOWN: &str = "Couldn\u{2019}t tell whether the changes were saved.";

pub(super) enum Progress {
    Sending(BatchBefore),
    Checking(BatchBefore),
    Unknown(BatchBefore),
    Refused(Refusal),
    NotSaved,
    Unreadable,
}

impl Progress {
    pub(super) fn unresolved(&self) -> bool {
        matches!(self, Self::Checking(_) | Self::Unknown(_))
    }

    /// Whether the grant is over and only its words are left. They were
    /// about the choices it named, so they go once the person changes one:
    /// kept, they would cover what the foot says of the new choices.
    pub(super) fn over(&self) -> bool {
        matches!(self, Self::Refused(_) | Self::NotSaved | Self::Unreadable)
    }

    pub(super) fn note(&self, s: &App, opened: &Opened) -> Option<String> {
        let note = match self {
            Self::Sending(_) => return None,
            Self::Checking(_) => "Checking what was saved\u{2026}",
            Self::Unknown(_) => UNKNOWN,
            Self::NotSaved => "Nothing was saved.",
            Self::Unreadable => "The answer couldn\u{2019}t be read.",
            Self::Refused(reason) => {
                let place = ability_place(s, opened);
                let (read, _) = ability_read(s, opened, place.as_ref());
                return Some(batch_refusal_words(reason, read.computer, read.place));
            }
        };
        Some(note.into())
    }
}

#[derive(Default)]
pub(super) struct Effects {
    pub failed: bool,
    pub refresh: bool,
    pub check: bool,
    pub choices: Vec<String>,
}

/// Takes the answer to a grant of several abilities. `started` is the
/// number of the last read started by now, as for each other answer.
pub(super) fn answered(
    opened: &mut Opened,
    changes: Vec<Change>,
    result: GrantResult,
    started: u64,
) -> Effects {
    let before = opened.grant.take();
    match result {
        GrantResult::Granted(may_change) => Effects {
            refresh: true,
            ..saved(opened, changes, may_change, started)
        },
        GrantResult::Refused { reason, abilities } => {
            opened.abilities.refuse_batch(&changes, &reason, &abilities);
            let refresh = reason == Refusal::Changed;
            if abilities.is_empty() {
                opened.grant = Some(Progress::Refused(reason));
            }
            Effects {
                failed: true,
                refresh,
                choices: if refresh { abilities } else { Vec::new() },
                ..Effects::default()
            }
        }
        GrantResult::Unreadable | GrantResult::Lost => {
            if result == GrantResult::Lost
                && let Some(Progress::Sending(before)) = before
            {
                opened.grant = Some(Progress::Checking(before));
                return Effects {
                    check: true,
                    ..Effects::default()
                };
            }
            opened
                .abilities
                .refuse_batch(&changes, &Refusal::Other, &[]);
            opened.grant = Some(Progress::Unreadable);
            Effects {
                failed: true,
                refresh: true,
                ..Effects::default()
            }
        }
    }
}

/// Takes a grant that was saved. `may_change` says of each of its `changes`
/// whether the Alfonso may make changes now, where that is known. An ability
/// asked to that may not leaves the page open, for its row to say so.
fn saved(
    opened: &mut Opened,
    changes: Vec<Change>,
    may_change: Vec<Option<bool>>,
    started: u64,
) -> Effects {
    let mut effects = Effects::default();
    let said = may_change.into_iter().chain(std::iter::repeat(None));
    for (change, may_change) in changes.into_iter().zip(said) {
        let finished = opened.abilities.granted_after(&change, may_change, started);
        if let Some(finished) = finished {
            effects.failed |= !finished.done;
            if finished.read_choices {
                effects.choices.push(change.ability);
            }
        }
    }
    effects
}

pub(super) fn checked(opened: &mut Opened, outcome: Checked, started: u64) -> Option<Effects> {
    if !matches!(opened.grant, Some(Progress::Checking(_))) {
        return None;
    }
    let Some(Progress::Checking(before)) = opened.grant.take() else {
        unreachable!()
    };
    Some(match outcome {
        Checked::Saved(may_change) => saved(opened, before.changes, may_change, started),
        Checked::NotSaved => {
            opened
                .abilities
                .refuse_batch(&before.changes, &Refusal::Other, &[]);
            opened.grant = Some(Progress::NotSaved);
            Effects {
                failed: true,
                ..Effects::default()
            }
        }
        Checked::Unknown => {
            opened.grant = Some(Progress::Unknown(before));
            Effects::default()
        }
    })
}

pub(super) fn check(s: &mut App, here: WindowId, opening: &str) {
    let Some(page) = opening_mut(s, here, opening) else {
        return;
    };
    let Some(Progress::Checking(before)) = &page.grant else {
        return;
    };
    let (Some(agent), at, before) = (
        page.agent.clone(),
        page.abilities_at.clone(),
        before.clone(),
    ) else {
        return;
    };
    if !source::check_grant(&mut s.data, &agent, opening.to_owned(), at, before)
        && let Some(page) = opening_mut(s, here, opening)
    {
        checked(page, Checked::Unknown, 0);
    }
}

pub(super) fn check_again(s: &mut App, tx: &mut Tx) {
    let here = s.windows.id_of(tx.window_key());
    let Some(page) = opened(s, here) else { return };
    let Some(Progress::Unknown(before)) = &page.grant else {
        return;
    };
    let (opening, before) = (page.opening.clone(), before.clone());
    if let Some(page) = opening_mut(s, here, &opening) {
        page.grant = Some(Progress::Checking(before));
        check(s, here, &opening);
        tx.instant();
    }
}

/// A move or a changed pairing can cancel a read without an answer. Don't
/// leave the dialog waiting, or use a different computer's list as proof.
pub(super) fn route_changed(s: &mut App, here: WindowId) -> bool {
    let window = s.windows.get(here);
    let changed: Vec<String> = window
        .dialog
        .as_ref()
        .into_iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .filter_map(|dialog| match dialog {
            Dialog::PersonaConfig(page)
                if matches!(page.grant, Some(Progress::Checking(_)))
                    && ability_place(s, page).as_ref().map(|place| &place.at)
                        != Some(&page.abilities_at) =>
            {
                Some(page.opening.clone())
            }
            _ => None,
        })
        .collect();
    for opening in &changed {
        if let Some(page) = opening_mut(s, here, opening) {
            checked(page, Checked::Unknown, 0);
        }
    }
    !changed.is_empty()
}
