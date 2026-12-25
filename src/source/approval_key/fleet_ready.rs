//! Asks a paired computer whether it takes this desktop's approval key, for
//! the fleet cards its list serves that a review shows waiting on nothing
//! else (`callosum.consent_key_status`, the same background status read the
//! poll makes of each paired computer, [`ApprovalKeys::reads_due`]).
//!
//! A card shown that way for the first time, as its list's watch delivery
//! served it, needs a read sent from then on, over the link that served
//! it: a read already out when it was shown, or one that answered before,
//! says nothing about it ([`ApprovalKeys::fleet_shown`]). One read covers
//! every card shown before it was sent, in any window, so a second window
//! showing the same card asks for nothing more, and cards shown while a
//! read is out share one read after it. So do cards shown while a set-up
//! is under way there: the status read that set-up ends with covers them
//! ([`ApprovalKeys::fleet_rules_read_sent`]). Nothing is asked again until
//! a card is shown that no read covers, or a call planned for that computer
//! makes what it answered out of date; a read that fails is tried again
//! only as the poll tries any failed read, after a pause.
//!
//! Nothing is asked while the app answers no fleet card, in a window a
//! script drives or for a picture.

use alfonso_core::approval_registration::LiveRoute;
use alfonso_core::fleet_secret_card::paired::Served;
use alfonso_core::wire::conn::Conn;

use super::{ApprovalKeys, StatusRead};
use crate::dialog::Dialog;
use crate::shown::Shown;
use crate::state::App;

/// Notes the paired fleet cards reviews show waiting on readiness, and
/// sends each paired computer whose shown cards no read covers one status
/// read, when nothing else is being read or changed there. Run by the poll
/// after the frame's arrivals.
pub(super) fn poll(s: &mut App, now: i64) {
    let keys = &s.data.approval_keys;
    if !alfonso_core::fleet_secret_card::allow_enabled()
        || s.run().looks_only()
        || s.run().draws_pictures()
        || keys.look_only
        || keys.fleet.supplied()
        || Shown::peek(&s.live).is_none()
    {
        return;
    }
    #[cfg(test)]
    if keys.manual_replies {
        return;
    }
    let shown = shown(s, now);
    let data = &mut s.data;
    let approvals = &data.approvals;
    data.approval_keys
        .fleet_shown(&shown, |id| approvals.fleet_paired_served(id).cloned());
    let mut due: Vec<String> = shown
        .iter()
        .filter(|(id, served)| !data.approval_keys.fleet_covered(id, served))
        .map(|(_, served)| served.computer().to_owned())
        .collect();
    due.dedup();
    for computer in due {
        let Some(binding) = data.computer_bindings.get(&computer) else {
            continue;
        };
        let number = binding.number;
        let Some(conn) = crate::source::computer_lists::paired_conn(data, binding) else {
            continue;
        };
        // Only the link that served the cards counts for them.
        if !shown
            .iter()
            .any(|(_, served)| served.computer() == computer && serves(served, number, &conn))
        {
            continue;
        }
        let keys = &mut data.approval_keys;
        if !keys.fleet_read_may_go(&computer) {
            continue;
        }
        let read = keys.fleet_read(&computer, number, &conn);
        if let Some(live) = Shown::peek(&s.live).as_ref() {
            live.read_status_there(&computer, read, conn);
        }
    }
}

/// The paired fleet cards each window that can send shows, by id, as their
/// lists' watch deliveries served them, whose signed Allow waits on
/// nothing but this desktop's readiness there.
fn shown(s: &App, now: i64) -> Vec<(String, Served)> {
    let mut shown: Vec<(String, Served)> = Vec::new();
    for which in s.windows.ids() {
        let window = s.windows.get(which);
        if !window.on_screen || window.gate.looks_only() {
            continue;
        }
        let Some(Dialog::Ask(opened)) = Shown::peek(&window.dialog) else {
            continue;
        };
        if let Some(served) = opened.paired_fleet_awaiting(s, which, now)
            && !shown
                .iter()
                .any(|(id, held)| *id == opened.id && *held == served)
        {
            shown.push((opened.id.clone(), served));
        }
    }
    shown.sort_by(|(_, a), (_, b)| a.computer().cmp(b.computer()));
    shown
}

/// Whether `served` came over the link `conn` is, under binding `number`.
fn serves(served: &Served, number: u64, conn: &Conn) -> bool {
    LiveRoute::paired(number, conn.clone()).is_some_and(|live| served.came_over(&live))
}

impl ApprovalKeys {
    /// Whether a status read of `computer` may go now: this desktop's
    /// account key is known, no background read of it is out, and the
    /// registration rules are neither reading nor changing anything there.
    fn fleet_read_may_go(&self, computer: &str) -> bool {
        self.current_device().is_some()
            && !self.background_read_out(computer)
            && !self.rules_read_waiting(computer)
            && !self.rules_writing(computer)
    }

    /// Marks a background status read of `computer`, over the link its
    /// binding numbered `number` holds as `conn`, as out, as the poll's own
    /// reads are ([`Self::reads_due`]), and gives its number.
    fn fleet_read(&mut self, computer: &str, number: u64, conn: &Conn) -> u64 {
        self.reads += 1;
        let read = self.reads;
        let held = self.computers.entry(computer.to_owned()).or_default();
        held.reading = Some(StatusRead {
            number: read,
            link: number,
            writes: held.writes,
        });
        // Until it answers, what that computer holds is unanswered.
        self.registration_changed(|rules| rules.observe_status_read(computer, number));
        self.fleet_read_sent(computer, read, number, conn);
        read
    }
}

#[cfg(all(test, tests_in = "source"))]
mod tests;
