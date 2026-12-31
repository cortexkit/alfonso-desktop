//! This app's own card under the computer list: pairing it with this
//! computer's computers in one step, which this computer confirms. Offered
//! only while `SAME_COMPUTER_ONE_STEP` is on and never on Linux.

use alfonso_core::panes::computers::desktop::Joining;
use alfonso_core::panes::computers::one_step::{
    self as rules, Again, Computer, LeftOut, Standing, Step, Who,
};
use alfonso_core::wire::remote_pairing_batch::{Reply, State as BatchState, WriteStatus};

use super::{Owner, View};
use crate::state::App;

/// The computers this app isn't paired with that pairing with all leaves out.
fn left_out(s: &App) -> Vec<LeftOut> {
    let mut left_out = rules::left_out(&s.data.computers, None);
    left_out.retain(|out| !s.panes.computers.account.paired(&out.fingerprint));
    left_out
}

fn view<'a>(step: Step, computers: Vec<Computer>, s: &'a App) -> View<'a> {
    View {
        owner: Owner::ThisApp,
        who: Who::ThisApp,
        step,
        computers,
        left_out: left_out(s),
        cancelling: matches!(s.data.one_step.cancel(), Some((_, WriteStatus::Sending))),
        problem: s.data.one_step.watch_failure.clone(),
        words: s.panes.computers.account.batch.failed.clone(),
    }
}

/// The step once the run reports, or once this computer's batch moved on.
fn running(s: &App, computers: &[Computer]) -> Step {
    let ended = s.panes.computers.account.batch_ended()
        || s.data
            .one_step
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| matches!(snapshot.state, BatchState::Ended(_)));
    if !ended {
        return Step::Pairing;
    }
    if !computers.is_empty()
        && computers
            .iter()
            .all(|c| matches!(c.standing, Standing::Cancelled))
    {
        Step::Again(Again::Cancelled)
    } else {
        Step::Ended
    }
}

/// This app's card, if it has one now.
pub(in crate::panes::computers) fn card(s: &App, pane: u64) -> Option<View<'_>> {
    let held = &s.panes.computers.one_step;
    if let Some(story) = held
        .story
        .as_ref()
        .filter(|story| story.owner == Owner::ThisApp)
    {
        return Some(view(story.step.clone(), story.computers.clone(), s));
    }
    let account = &s.panes.computers.account;
    let batch = &s.data.one_step;
    if held.owner == Some(Owner::ThisApp)
        && let Some((_, status)) = batch.open()
    {
        let opened = match status {
            WriteStatus::Sending => return Some(view(Step::Confirming, Vec::new(), s)),
            WriteStatus::Answered(Err(failure)) => {
                return Some(view(
                    Step::Again(Again::Refused(failure.clone())),
                    Vec::new(),
                    s,
                ));
            }
            WriteStatus::Answered(Ok(Reply::Cancelled)) => return None,
            WriteStatus::Answered(Ok(Reply::Opened(opened))) => opened,
        };
        if let Some(snapshot) = &batch.snapshot
            && rules::step_of(snapshot) == Step::Again(Again::NotConfirmed)
        {
            return Some(view(Step::Again(Again::NotConfirmed), Vec::new(), s));
        }
        // The run names each computer from this app's own copy of the
        // account list. Until it reports, the computers are the ones this
        // computer offered, named from that same list.
        if let Some(computers) = account.computers() {
            return Some(view(running(s, &computers), computers, s));
        }
        let offered = account.offered(opened);
        let step = match batch.snapshot.as_ref().map(|snapshot| snapshot.state) {
            None | Some(BatchState::Confirming) => Step::Confirming,
            Some(_) => running(s, &[]),
        };
        return Some(view(step, offered, s));
    }
    if !held.offered.this_app || (held.owner.is_some() && !batch.ended()) {
        return None;
    }
    if !matches!(
        super::super::desktop::joining(s),
        Some(Joining::Joined { .. })
    ) {
        return None;
    }
    let list = s
        .data
        .computers
        .read
        .as_ref()
        .and_then(|read| read.as_ref().ok())
        .map_or(&[][..], |list| list.devices.as_slice());
    let mut pairable = super::super::desktop::addable(s, list);
    let _ = pane;
    let left_out = left_out(s);
    pairable.retain(|computer| {
        !left_out
            .iter()
            .any(|out| out.fingerprint == computer.fingerprint)
    });
    let others = pairable.len();
    let name = match pairable.as_slice() {
        [computer] => Some(super::super::called(s, &computer.fingerprint).to_owned()),
        _ => None,
    };
    (others > 0 || !left_out.is_empty()).then(|| view(Step::Rest { others, name }, Vec::new(), s))
}
