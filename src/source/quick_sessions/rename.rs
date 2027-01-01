//! A rename is reviewed and sent on the connection the editor opened on.
//! Replies and any read after a lost reply are shared by all windows.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use alfonso_core::gate::Operation;
use alfonso_core::panes::quick_sessions::{RenameFailure, RenameState, RenameTicket, RowKey};
use alfonso_core::wire::call_options;
use alfonso_core::wire::conn::Write;
use rune::Tx;
use subc_client_rs::CallError;

use super::deletes::Asked;
use super::{App, Host, Shown, Which, chats, proof, readiness};
use crate::source::reach::QuickReached;

const SAVE: &str = "quick-session-save-name";

#[derive(Clone)]
pub(crate) struct Draft {
    pub(crate) asked: Asked,
    pub(crate) initial: String,
    pub(crate) before: Option<String>,
    pub(crate) automatic: String,
    pub(crate) retrying: bool,
    route: QuickReached,
}

impl Draft {
    /// A menu item for a replacement connection is a different target for
    /// a pointer release, even if its words have not changed.
    pub(crate) fn reset_key(&self) -> String {
        format!(
            "quick-session-auto-name-{:?}",
            (
                self.route.model_scope(),
                &self.asked.shown.row.id,
                self.asked.visit_at()
            )
        )
    }
}

struct Answer {
    ticket: RenameTicket,
    reply: Result<Vec<u8>, CallError>,
}

#[derive(Default)]
pub(super) struct Renames {
    answers: Vec<Answer>,
    hidden: BTreeSet<(RowKey, u64)>,
    looks: Shown<BTreeMap<RowKey, Look>>,
}

#[derive(PartialEq, Eq)]
pub(crate) enum Look {
    Saving(String),
    Failed(RenameFailure),
}

impl Look {
    pub(crate) fn failure(&self) -> Option<&'static str> {
        match self {
            Self::Saving(_) => None,
            Self::Failed(RenameFailure::BeingDeleted) => {
                Some("This chat is being deleted, so it can’t get a new name.")
            }
            Self::Failed(RenameFailure::InvalidTitle) => {
                Some("The name must be one line of 1 to 120 characters.")
            }
            Self::Failed(RenameFailure::NoSession) => Some("This session is no longer available."),
            Self::Failed(RenameFailure::NotChecked) => {
                Some("Couldn’t check whether the name was saved.")
            }
            Self::Failed(RenameFailure::Refused | RenameFailure::NotSaved) => {
                Some("The name wasn’t saved.")
            }
        }
    }
}

pub(crate) fn look<'a>(s: &'a App, row: &RowKey) -> Option<&'a Look> {
    s.data.quick_sessions.renames.looks.get(row)
}

pub(crate) fn looks_version(s: &App) -> u64 {
    let looks = &s.data.quick_sessions.renames.looks;
    let _ = &**looks;
    Shown::version(looks)
}

pub(crate) fn offers(s: &App, row: &RowKey) -> bool {
    readiness::rename_offered(s, &row.owner)
}

pub(crate) fn state(s: &App, row: &RowKey) -> Option<RenameState> {
    s.data
        .quick_sessions
        .engine
        .rename_change(row)
        .map(|change| change.state)
}

pub(crate) fn saving(s: &App, row: &RowKey) -> bool {
    state(s, row).is_some_and(RenameState::pending)
}

pub(crate) fn personally_named(s: &App, row: &RowKey) -> bool {
    s.data
        .quick_sessions
        .engine
        .row(row)
        .is_some_and(|row| row.title_by.as_deref() == Some("person"))
}

pub(crate) fn review_reset(s: &App, which: impl Which, asked: &Asked) -> Option<Draft> {
    personally_named(s, &asked.shown.row)
        .then(|| review(s, which, asked))
        .flatten()
}

pub(crate) fn reset(s: &mut App, draft: &Draft, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if personally_named(s, &draft.asked.shown.row) {
        press(s, window, draft, None, tx);
    }
}

pub(crate) fn review(s: &App, which: impl Which, asked: &Asked) -> Option<Draft> {
    let shown = &asked.shown;
    let host = &s.data.quick_sessions;
    if !asked.stands(s, which)
        || !offers(s, &shown.row)
        || !host.engine.can_rename(&shown.row, &shown.chat)
    {
        return None;
    }
    let route = proof::route(s, shown)?;
    let row = host.engine.row(&shown.row)?;
    let displayed = chats::head(s, shown)?.title;
    let automatic = row.auto_title.clone().unwrap_or_else(|| {
        if row.title_by.as_deref() == Some("person") {
            String::new()
        } else {
            displayed.clone()
        }
    });
    let failed = host
        .engine
        .rename_change(&shown.row)
        .filter(|change| matches!(change.state, RenameState::Failed(_)));
    let initial = failed.map_or_else(
        || displayed.clone(),
        |change| change.title.clone().unwrap_or_default(),
    );
    Some(Draft {
        asked: asked.clone(),
        initial,
        before: Some(displayed),
        automatic,
        retrying: failed.is_some(),
        route,
    })
}

pub(crate) fn stands(s: &App, which: impl Which, draft: &Draft) -> bool {
    let shown = &draft.asked.shown;
    draft.asked.stands(s, which)
        && offers(s, &shown.row)
        && proof::route(s, shown).is_some_and(|current| current.same_route(&draft.route))
}

pub(crate) fn press(
    s: &mut App,
    which: impl Which,
    draft: &Draft,
    title: Option<String>,
    tx: &mut Tx,
) -> bool {
    let shown = &draft.asked.shown;
    if s.live.is_none()
        || !stands(s, which, draft)
        || !s
            .data
            .quick_sessions
            .engine
            .can_rename(&shown.row, &shown.chat)
    {
        return false;
    }
    let operation = Operation {
        kind: "session.rename",
        target: format!(
            "quick-row:{:?}",
            (
                shown.row.owner.as_str(),
                &shown.row.id,
                draft.route.model_scope()
            )
        ),
        choice: serde_json::to_string(&title).expect("a string or null is JSON"),
    };
    if !s.allows(SAVE, &operation, tx) {
        return false;
    }
    let Some((ticket, request)) = s.data.quick_sessions.engine.press_rename(
        &shown.row,
        &shown.chat,
        title,
        alfonso_core::wire::outbox::new_id(),
    ) else {
        return false;
    };
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let write = Write::new(draft.route.conn.clone(), Arc::default());
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let reply = write
            .call(request.op(), request.params(), call_options())
            .await;
        out.change(move |data| {
            data.quick_sessions
                .renames
                .answers
                .push(Answer { ticket, reply })
        });
    });
    sync(&mut s.data.quick_sessions);
    s.wake_for_poll();
    true
}

impl Host {
    pub(super) fn answer_renames(&mut self) -> bool {
        let mut changed = false;
        for Answer { ticket, reply } in std::mem::take(&mut self.renames.answers) {
            changed |= self
                .engine
                .rename_reply(&ticket, reply.as_ref().map(Vec::as_slice));
        }
        changed
    }
}

/// A successful read or receipt takes over from the optimistic title in the
/// same pass. A refusal has the real row underneath it already.
pub(super) fn sync(host: &mut Host) -> bool {
    let mut looks = BTreeMap::new();
    let mut hidden = BTreeSet::new();
    for (row, change) in host.engine.rename_changes() {
        match change.state {
            RenameState::Sending | RenameState::Reading => {
                let automatic = host
                    .engine
                    .row(row)
                    .and_then(|row| row.auto_title.as_ref().or(row.title.as_ref()));
                let title = change
                    .title
                    .as_ref()
                    .or(automatic)
                    .cloned()
                    .unwrap_or_default();
                looks.insert(row.clone(), Look::Saving(title));
            }
            RenameState::Failed(failure) => {
                let identity = (row.clone(), change.number());
                if host.renames.hidden.contains(&identity) {
                    hidden.insert(identity);
                } else {
                    looks.insert(row.clone(), Look::Failed(failure));
                }
            }
        }
    }
    host.renames.hidden = hidden;
    if Shown::peek(&host.renames.looks) == &looks {
        return false;
    }
    *host.renames.looks = looks;
    true
}

pub(crate) fn dismiss_failures(s: &mut App) {
    let host = &mut s.data.quick_sessions;
    if !Shown::peek(&host.renames.looks)
        .values()
        .any(|look| matches!(look, Look::Failed(_)))
    {
        return;
    }
    // Hide the note, not the failed words or the key needed to try them again.
    host.renames.hidden.extend(
        host.engine
            .rename_changes()
            .filter(|(_, change)| matches!(change.state, RenameState::Failed(_)))
            .map(|(row, change)| (row.clone(), change.number())),
    );
    sync(host);
}
