//! A visible lasting approval needs a status read tied to its computer's
//! current link. An ordinary discovery read can tell us that the key is
//! eligible, but cannot supply that binding.

use std::{collections::BTreeSet, time::Duration};

use alfonso_core::approval_registration::{LiveRoutes, PairingStamp, Permission, Ticket};

use super::{ApprovalKeys, LONGEST_PAUSE};
use crate::{dialog::Dialog, shown::Shown, state::App};

const FIRST_PAUSE: Duration = Duration::from_secs(5);

/// Retry one computer's read, not each opening of a card on that computer.
pub(super) struct Retry {
    ticket: Ticket,
    pairing: PairingStamp,
    losses: u64,
    writes: u64,
    pause: Duration,
    due: Option<i64>,
    wake_queued: bool,
    failed: bool,
}

impl Retry {
    /// Once another status read answers, a failure is no longer ours to retry.
    pub(super) fn supersede_failure(&mut self) {
        self.failed = false;
    }
}

/// Runs after status replies settle, in the live card demand poll.
pub(super) fn poll(s: &mut App, now: i64) {
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    #[cfg(test)]
    if s.data.approval_keys.manual_replies {
        return;
    }
    let shown = shown(s, now);
    let data = &mut s.data;
    for computer in shown {
        let keys = &data.approval_keys;
        if keys.background_read_out(&computer)
            || keys.rules_read_waiting(&computer)
            || keys.rules_writing(&computer)
        {
            continue;
        }
        let Some(device) = keys.current_device() else {
            continue;
        };
        let routes = live.routes(
            &data.sign_ins_transport_epoch,
            Shown::peek(&data.computers),
            Shown::peek(&data.computer_bindings),
            Some(&device),
        );
        let (Some(route), Some(identity), Some(held)) = (
            routes.paired(&computer),
            keys.registration.pairing_identity(&computer),
            keys.computers.get(&computer),
        ) else {
            continue;
        };
        let (losses, writes) = (held.losses, held.writes);
        let pairing = identity.stamp();
        let bound = keys.registration.grant_binding(&route, &routes).is_some();
        let permission = keys.registration.permission(&computer);
        let retry = &mut data
            .approval_keys
            .computers
            .get_mut(&computer)
            .unwrap()
            .lasting_retry;
        if bound
            || retry.as_ref().is_some_and(|retry| {
                retry.pairing != *pairing || retry.losses != losses || retry.writes != writes
            })
        {
            *retry = None;
        }
        // Keep the failure wording, and only retry a failure of this poll's
        // own current read. A failure from another read is not card demand.
        let needs_read = match permission {
            Some(Permission::Eligible | Permission::Reading) => true,
            Some(Permission::CheckFailed) => retry.as_ref().is_some_and(|retry| retry.failed),
            _ => false,
        };
        if bound || !needs_read {
            continue;
        }
        let mut pause = FIRST_PAUSE;
        if let Some(retry) = retry {
            if let Some(due) = retry.due.filter(|due| now < *due) {
                if !retry.wake_queued {
                    live.wake_in(Duration::from_millis((due - now) as u64));
                    retry.wake_queued = true;
                }
                continue;
            }
            pause = (retry.pause * 2).min(LONGEST_PAUSE);
        }
        if live.read_review_status(data, &route, Some((pairing, losses)), false)
            && let Some(held) = data.approval_keys.computers.get_mut(&computer)
            && let Some(ticket) = &held.card_read
        {
            held.lasting_retry = Some(Retry {
                ticket: ticket.clone(),
                pairing: pairing.clone(),
                losses,
                writes,
                pause,
                due: None,
                wake_queued: false,
                failed: false,
            });
        }
    }
}

fn shown(s: &App, now: i64) -> BTreeSet<String> {
    let approvals = &s.data.approvals;
    s.windows
        .numbered()
        .filter_map(|(_, window)| {
            if !window.on_screen || window.gate.looks_only() || Shown::peek(&window.menu).is_some()
            {
                return None;
            }
            let Some(Dialog::Ask(opened)) = Shown::peek(&window.dialog) else {
                return None;
            };
            let card = approvals.cards.get(&opened.id)?;
            let computer = approvals.computer_of(&opened.id)?;
            let there = approvals.clock_on(Some(computer)).their_time(now);
            (opened.is_approval()
                && card.state == "pending"
                && card.lasting.as_ref().is_some_and(Result::is_ok)
                && card.expires_at.is_none_or(|end| there < end))
            .then(|| computer.to_owned())
        })
        .collect()
}

impl ApprovalKeys {
    /// Start the pause when the link-bound read ends, not when it was sent.
    /// A discarded reply can leave the card waiting, but cannot make a
    /// CheckFailed status from another source eligible for retry.
    pub(super) fn lasting_status_finished(
        &mut self,
        ticket: &Ticket,
        now: i64,
        failed: Option<bool>,
        routes: &dyn LiveRoutes,
    ) {
        let computer = ticket.computer();
        let Some(held) = self.computers.get_mut(computer) else {
            return;
        };
        let Some(retry) = &mut held.lasting_retry else {
            return;
        };
        if failed.is_some()
            && routes
                .paired(computer)
                .is_some_and(|route| self.registration.grant_binding(&route, routes).is_some())
        {
            held.lasting_retry = None;
        } else if retry.ticket == *ticket {
            retry.failed = failed == Some(true);
            retry.due = Some(now.saturating_add(retry.pause.as_millis() as i64));
        } else if failed.is_some() {
            retry.supersede_failure();
        }
    }
}
