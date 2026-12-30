//! Reads the fate of a vault card once it has left this computer's list.
//! The read neither answers the card nor changes what the watch has served.

use alfonso_core::panes::ask_dialog::approval;
use alfonso_core::wire::consent::Answered;
use alfonso_core::wire::vault_answer::{Status, StatusOutcome, StatusTarget, Stopped};

use super::super::{Opened, State, sender};
use crate::state::App;

fn statuses(state: &State) -> impl Iterator<Item = &Status> {
    state
        .vault_answers
        .statuses()
        .chain(state.fleet_attempts.statuses())
}

fn status_mut<'a>(state: &'a mut State, target: &StatusTarget) -> Option<&'a mut Status> {
    if target.is_fleet() {
        state.fleet_attempts.status_mut(target)
    } else {
        state.vault_answers.status_mut(target)
    }
}

fn epoch(s: &App) -> Option<u64> {
    #[cfg(test)]
    if s.panes.ask_dialog.vault_status_wire.is_some() {
        return s.data.sign_ins_transport_epoch.filter(|epoch| *epoch != 0);
    }
    s.live.as_ref()?.vault_status_epoch(&s.data)
}

pub(in crate::panes::ask_dialog) fn poll(s: &mut App) -> bool {
    let epoch = epoch(s);
    let due: Vec<_> = statuses(&s.panes.ask_dialog)
        .filter(|status| {
            status.due(epoch) && !s.data.approvals.cards.contains_key(status.target().id())
        })
        .map(|status| status.target().clone())
        .collect();
    let changed = !due.is_empty();
    for target in due {
        let state = &mut s.panes.ask_dialog;
        state.next_vault_status += 1;
        let serial = state.next_vault_status;
        let Some(status) = status_mut(state, &target) else {
            continue;
        };
        let asked = status.begin(serial, epoch);
        if let Some(epoch) = epoch.filter(|_| asked)
            && !read(s, epoch, serial, target.params())
        {
            landed(s, serial, None, false);
        }
    }
    changed
}

fn read(s: &mut App, epoch: u64, serial: u64, params: serde_json::Value) -> bool {
    #[cfg(test)]
    if let Some(wire) = s.panes.ask_dialog.vault_status_wire.clone() {
        use alfonso_core::wire::{Op, request};
        let (_, _, body) = request(Op::ConsentGet, &params);
        let reply = wire(Op::ConsentGet, body);
        s.panes.ask_dialog.vault_calls.push(Box::pin(async move {
            crate::source::VaultReply::Status {
                serial,
                body: reply.await.ok().and_then(Result::ok),
                connected: true,
            }
        }));
        return true;
    }
    s.live
        .as_ref()
        .is_some_and(|live| live.read_vault_status(epoch, serial, params))
}

pub(in crate::panes::ask_dialog) fn landed(
    s: &mut App,
    serial: u64,
    body: Option<&[u8]>,
    connected: bool,
) {
    let Some(status) = statuses(&s.panes.ask_dialog).find(|status| status.reading(serial)) else {
        return;
    };
    let target = status.target().clone();
    let epoch = connected.then(|| epoch(s)).flatten();
    let still_gone = !s.data.approvals.cards.contains_key(target.id());
    let Some(status) = status_mut(&mut s.panes.ask_dialog, &target) else {
        return;
    };
    status.finish(serial, epoch, body.filter(|_| still_gone));
    if target.is_fleet() || status.outcome() != Some(&StatusOutcome::Allowed) {
        return;
    }
    // An ordinary Allow closes the card (or shows its access confirmation).
    // Only windows still showing that exact round take the result.
    for window in s.windows.ids() {
        if sender::in_window(&s.windows, window, target.id())
            .is_some_and(|opened| shows(opened, &target))
        {
            super::apply_approval_outcome(
                s,
                window,
                target.id(),
                target.round(),
                approval::outcome(Ok(Answered::Taken)),
                false,
                true,
            );
        }
    }
}

fn shows(opened: &Opened, target: &StatusTarget) -> bool {
    opened.card_computer().is_none()
        && opened.approval_round == Some(target.round())
        && opened
            .approval_card
            .borrow()
            .as_ref()
            .is_some_and(|card| target.matches(card))
}

pub(in crate::panes::ask_dialog) fn held<'a>(s: &'a App, opened: &Opened) -> Option<&'a Status> {
    statuses(&s.panes.ask_dialog).find(|status| shows(opened, status.target()))
}

/// A gone card's single footer line. The outer option distinguishes a read
/// in flight (nothing to say yet) from a card that had no lost vault reply.
pub(in crate::panes::ask_dialog) fn line(s: &App, opened: &Opened) -> Option<Option<String>> {
    let status = held(s, opened)?;
    Some(status.outcome().map(|outcome| match outcome {
        StatusOutcome::Pending => Stopped::Unconfirmed.message(),
        StatusOutcome::Allowed => alfonso_core::wire::consent::ALLOWED_HERE.into(),
        StatusOutcome::Closed(words) => words.clone(),
        StatusOutcome::Unknown => alfonso_core::vault_view::LOOK_IN_PERMISSIONS.into(),
    }))
}
