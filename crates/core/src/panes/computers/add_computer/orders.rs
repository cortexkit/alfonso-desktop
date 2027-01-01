//! Orders answered locally, or held until the service reports their result.

use std::collections::VecDeque;

use super::wire::{AnsweredNetwork, Confirm};
use super::{Attempt, Next, Now, Permit, Row, Step, Write, page, row};
use page::{Checked, Decision, Do, Event, Prepared, Sent, TakenBack};

impl Attempt {
    pub(super) fn page_time(&self, now: Now) -> page::Steady {
        self.paused_at
            .unwrap_or(now.steady)
            .saturating_sub(self.slept_in_service)
    }

    pub(super) fn feed(&mut self, now: Now, event: Event, permit: Permit) -> Vec<Next> {
        let mut orders = VecDeque::from(self.adding.handle(self.page_time(now), event));
        let mut out = Vec::new();
        while let Some(order) = orders.pop_front() {
            let answer = match order {
                Do::Prepare { number, .. } => Some(Event::Prepared(number, Prepared::Ready)),
                Do::Check { number, decision } => {
                    if let Some(confirmed) = self.shown.as_ref().map(Row::confirmation)
                        && matches!(permit, Permit::Confirm)
                        && self.awaits.check.is_none()
                        && matches(&confirmed, &decision)
                    {
                        self.awaits.check = Some(number);
                        self.paused_at = Some(now.steady);
                        out.push(Next::Write(Write::Confirm(confirmed)));
                        None
                    } else {
                        Some(Event::Checked(number, Checked::Cancelled))
                    }
                }
                Do::Store { number, .. } => Some(Event::Stored(number, true)),
                Do::Send { number, .. } => {
                    self.awaits.send = Some(number);
                    None
                }
                Do::AwaitReceipt { number, .. } => {
                    self.awaits.receipt = Some(number);
                    None
                }
                Do::Approve { number, .. } => {
                    self.awaits.approve = Some(number);
                    None
                }
                Do::HandOut { number, .. } => {
                    self.awaits.hand_out = Some(number);
                    None
                }
                Do::Decline { number, request } => {
                    if matches!(permit, Permit::Decline)
                        && let Some(request) =
                            request.filter(|request| self.request() == Some(request.as_str()))
                    {
                        out.push(Next::Write(Write::Decline(request)));
                    }
                    Some(Event::Declined(number, Sent::Arrived))
                }
                Do::TakeBack { number, request } => {
                    if matches!(permit, Permit::TakeBack)
                        && self.awaits.take_back.is_none()
                        && self
                            .latest
                            .as_ref()
                            .is_some_and(|row| row.request == request && row.can_take_back)
                    {
                        self.awaits.take_back = Some(number);
                        out.push(Next::Write(Write::TakeBack(request)));
                        None
                    } else {
                        Some(Event::TakenBack(number, TakenBack::NotSent))
                    }
                }
                Do::Close => {
                    self.closed = true;
                    out.push(Next::Close);
                    None
                }
                Do::OpenComputers => {
                    out.push(Next::OpenComputers);
                    None
                }
                Do::OpenComputer { request } => {
                    out.push(Next::OpenComputer(request));
                    None
                }
                Do::OpenRemoval { request } => {
                    out.push(Next::OpenRemoval(request));
                    None
                }
                Do::OpenSettings => {
                    out.push(Next::OpenSettings);
                    None
                }
                Do::SignIn => {
                    out.push(Next::SignIn);
                    None
                }
                // This machine never owns the record or makes introductions.
                Do::TakeIn { .. } | Do::TakeOut { .. } | Do::Forget { .. } => None,
                // Look-up and exchange share one call. The card for another
                // device's addition has its own read.
                Do::LookUp { .. } | Do::Exchange { .. } | Do::ReadAdds { .. } => None,
                // A phone's pairing code, which only a phone can use. This page
                // is given no text that somebody typed, so it never asks this.
                Do::PairInstead(_) => None,
            };
            if let Some(answer) = answer {
                orders.extend(self.adding.handle(self.page_time(now), answer));
            }
        }
        out
    }

    pub(super) fn advance(&mut self, now: Now) -> Vec<Next> {
        let Some(row) = self.latest.clone() else {
            return Vec::new();
        };
        // A late observation of a service receipt isn't a late receipt. The
        // service owns that deadline; don't expire a confirmed addition here.
        if matches!(
            row.step,
            Step::Added | Step::Failed | Step::TakingBack | Step::TakenBack
        ) && let Some(started) = self.paused_at.take()
        {
            self.slept_in_service = self
                .slept_in_service
                .saturating_add(now.steady.saturating_sub(started));
        }
        let mut out = Vec::new();
        if let Some(receipt) = row::receipt(&row) {
            if let Some(number) = self.awaits.send.take() {
                out.extend(self.feed(now, Event::Sent(number, Sent::Arrived), Permit::None));
            }
            if let Some(number) = self.awaits.receipt.take() {
                out.extend(self.feed(now, Event::Receipt(number, receipt), Permit::None));
            }
        }
        // The shared page gives Approve only once HandOut has its answer, so
        // this one comes first. An existing member skips Approve. Both orders
        // are one call here, and its row says how that ended.
        let handed = match row.step {
            Step::Added => Some(Sent::Arrived),
            Step::Failed | Step::TakenBack => Some(Sent::Refused(page::Refusal::NoRequest)),
            _ => None,
        };
        if let Some(sent) = handed
            && let Some(number) = self.awaits.hand_out.take()
        {
            if row.in_account && row.step == Step::Failed {
                self.sentence = row::service_sentence(row.message.as_deref());
            }
            out.extend(self.feed(now, Event::HandedOut(number, sent), Permit::None));
        }
        if let Some(approved) = row::approved(&row, now)
            && let Some(number) = self.awaits.approve.take()
        {
            self.sentence = row::failed_message(&row);
            out.extend(self.feed(now, Event::Approved(number, approved), Permit::None));
        }
        if let Some(answer) = super::take_back_standing(&row)
            && let Some(number) = self.awaits.take_back.take()
        {
            out.extend(self.feed(now, Event::TakenBack(number, answer), Permit::None));
        }
        out
    }
}

fn matches(confirmed: &Confirm, decision: &Decision) -> bool {
    if confirmed.request != decision.request
        || confirmed.replaces != decision.replaces
        || (confirmed.network == AnsweredNetwork::Other) != decision.from_other_network
    {
        return false;
    }
    let mut expected = confirmed.computers.iter().collect::<Vec<_>>();
    let mut actual = decision.computers.iter().collect::<Vec<_>>();
    expected.sort_unstable();
    actual.sort_unstable();
    expected == actual
}
