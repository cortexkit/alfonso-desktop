use std::time::{Duration, Instant};

use super::computer::Origin;
use super::{CANCEL, Operation, Reading, Request, TRY_AGAIN, refusal, wire};
use crate::panes::flows::{NameClock, instant};
use crate::panes::persona_config::copies::RetirementFlows;
use crate::wire::archive::TargetProtection;
use wire::{Disposed, Failure, OpenWork};

mod paired;
pub use paired::*;

pub const CHECK_AFTER: Duration = Duration::from_secs(3);
pub const CHECK_AGAIN: &str = "Check again";
pub const CHECKING: &str = "Checking its open work…";
pub const WORK_FAILED: &str = "Its open work can't be read right now.";
pub const ASKS_FAILED: &str = "Its open asks can't be read right now.";
pub const CHAT_CLOSED: &str = "Its chat is closed and can’t be opened again.";
/// Model Runner and Magic Context delete the chat within a minute or two, and
/// nothing brings it back.
pub const WHAT_GOES: &str = "Its messages, summaries and notes are deleted from this computer. The project memories and smart notes it wrote stay with the project.";
pub const HOLD_HINT: &str = "Hold for 1.5 seconds";
pub const ASSISTIVE_READY: &str = "Activate again to retire";
pub const CANCEL_RETIRE: &str = CANCEL;

pub fn question(name: &str) -> String {
    format!("Retire {name}?")
}

pub fn permanent(name: &str) -> String {
    format!(
        "Retiring is permanent. {name} can’t start new sessions or move to another computer, and its name is freed for another Fonso."
    )
}

/// "Eve reports to Cleo.", with every name; none for no names.
fn who_reports(name: &str, reports: &[&str]) -> Option<String> {
    Some(match reports {
        [] => return None,
        [one] => format!("{one} reports to {name}."),
        [one, two] => format!("{one} and {two} report to {name}."),
        [one, two, rest @ ..] => {
            format!("{one}, {two} and {} more report to {name}.", rest.len())
        }
    })
}

/// What changes for the hired Fonsos that report to the one named, by their
/// names. A later head of its project doesn't take them over.
pub fn left_without(name: &str, hires: &[&str]) -> Option<String> {
    let who = who_reports(name, hires)?;
    let whose = if hires.len() == 1 { "Its" } else { "Their" };
    Some(format!(
        "{who} {whose} questions come to you once {name} is retired."
    ))
}

/// What keeps the one named from being retired: Entorhinal refuses it while
/// heads report to it.
pub fn heads_first(name: &str, heads: &[&str]) -> Option<String> {
    let who = who_reports(name, heads)?;
    let where_to = match heads {
        [one] => format!("{one}\u{2019}s"),
        _ => "their".to_owned(),
    };
    Some(format!(
        "{who} Before you retire {name}, change that at Place in {where_to} details."
    ))
}

pub fn still_open(name: &str) -> String {
    format!("Still open for {name}")
}

pub fn nothing_open(name: &str) -> String {
    format!("Nothing is open for {name}: no delegated work, no asks, no chat, no automations.")
}

pub fn retired(name: &str) -> String {
    format!("{name} is retired.")
}

pub fn cancelling(total: usize) -> String {
    format!(
        "{module} is still cancelling its work: {total} left.",
        module = crate::module_names::PREFRONTAL
    )
}

pub fn hold_words(name: &str) -> String {
    format!("Hold to retire {name}")
}

#[derive(Debug, PartialEq, Eq)]
pub struct OpenLine {
    pub words: String,
    pub outcome: Option<&'static str>,
}

/// A read's total includes items beyond its first page. An unanswered
/// source contributes a notice, not an empty count.
pub fn open_lines(work: &Reading<OpenWork>, asks: Option<usize>, chat: bool) -> Vec<OpenLine> {
    let counted = |words, outcome| OpenLine {
        words,
        outcome: Some(outcome),
    };
    let unknown = |words: &str| OpenLine {
        words: words.into(),
        outcome: None,
    };
    let work = match work {
        Reading::Read(work) => match work.total {
            0 => None,
            1 => Some(counted(
                "1 piece of delegated work is open".into(),
                "cancelled",
            )),
            total => Some(counted(
                format!("{total} pieces of delegated work are open"),
                "cancelled",
            )),
        },
        _ => Some(unknown(WORK_FAILED)),
    };
    let asks = match asks {
        Some(0) => None,
        Some(1) => Some(counted("1 ask waits on you".into(), "withdrawn")),
        Some(total) => Some(counted(format!("{total} asks wait on you"), "withdrawn")),
        None => Some(unknown(ASKS_FAILED)),
    };
    work.into_iter()
        .chain(asks)
        .chain(chat.then(|| counted("1 chat is open".into(), "ended")))
        .collect()
}

/// Keep the preview useful even when its automation list is not available.
pub fn automation_lines(flows: Option<RetirementFlows>, clock: NameClock) -> Vec<OpenLine> {
    let Some(flows) = flows else {
        return vec![OpenLine {
            words: "Its reminders and automations are removed, too.".into(),
            outcome: None,
        }];
    };
    let removed = |words| OpenLine {
        words,
        outcome: Some("removed"),
    };
    let mut lines: Vec<_> = flows
        .reminders
        .iter()
        .take(3)
        .map(|&at| {
            let words = instant(at, clock).map_or_else(
                || "A reminder".into(),
                |when| format!("A reminder for {}", when.replace("Tomorrow", "tomorrow")),
            );
            removed(words)
        })
        .collect();
    match flows.reminders.len().saturating_sub(3) {
        0 => {}
        1 => lines.push(removed("1 more reminder".into())),
        more => lines.push(removed(format!("{more} more reminders"))),
    }
    match flows.automations {
        0 => {}
        1 => lines.push(removed("1 automation".into())),
        more => lines.push(removed(format!("{more} automations"))),
    }
    lines
}

#[derive(Default)]
pub struct Retirement {
    pub work: Reading<OpenWork>,
    sent: bool,
    attempt: Option<Request>,
    result: RetireResult,
    /// For an Alfonso a paired computer holds: how that computer would
    /// protect an archive of it, read only while it could archive it, for
    /// Archive instead.
    pub protection: Reading<TargetProtection>,
    /// The open work, and the protection, were last asked of a paired
    /// holder rather than of this computer.
    there: bool,
    /// The paired computer that held the Alfonso when its retirement was
    /// sent: the cleanup is read there, whoever holds it now.
    origin: Option<Origin>,
    /// The sending under way repeats one whose answer was lost.
    retry: bool,
    /// The preview and the protection stopped standing for where the
    /// Alfonso is shown from while a retirement was on its way.
    lapsed: bool,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub enum RetireResult {
    #[default]
    Ready,
    Sending,
    Failed(Failure),
    Retired(Cleanup),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Cleanup {
    Due(Instant),
    Check(Reading<usize>),
}

impl Retirement {
    pub fn sent(&self) -> bool {
        self.sent
    }

    pub fn result(&self) -> &RetireResult {
        &self.result
    }

    pub fn can_send(&self, local: bool) -> bool {
        match self.result {
            RetireResult::Ready => local,
            RetireResult::Failed(Failure::Unanswered) => true,
            RetireResult::Failed(_) => local,
            _ => false,
        }
    }

    /// The request is fixed before a hold authorizes it, then held unchanged
    /// through both the hold and a retry after an answer failed to arrive.
    pub fn request(
        &self,
        agent: &str,
        local: bool,
        key: impl FnOnce() -> String,
    ) -> Option<(Operation, Request)> {
        if !self.can_send(local) {
            return None;
        }
        Some(self.next(agent, key))
    }

    /// The request a send would make now: the one whose answer was lost
    /// again, or a new one.
    fn next(&self, agent: &str, key: impl FnOnce() -> String) -> (Operation, Request) {
        let request = match (&self.result, &self.attempt) {
            (RetireResult::Failed(failure), Some(was)) if failure.retries() => was.clone(),
            _ => wire::dispose(agent, &key()),
        };
        (request.operation(), request)
    }

    pub fn start(&mut self, request: Request) {
        self.sent = true;
        self.retry = self.result == RetireResult::Failed(Failure::Unanswered)
            && self.attempt.as_ref() == Some(&request);
        self.attempt = Some(request);
        self.result = RetireResult::Sending;
        // A retirement sent through this computer's own page is read back
        // here; one sent for a paired holder names its computer again.
        self.origin = None;
        self.lapsed = false;
    }

    pub fn finish(
        &mut self,
        req: &Request,
        result: Result<Disposed, Failure>,
        now: Instant,
    ) -> bool {
        if self.result != RetireResult::Sending || self.attempt.as_ref() != Some(req) {
            return false;
        }
        self.result = match result {
            Ok(_) => RetireResult::Retired(Cleanup::Due(now + CHECK_AFTER)),
            Err(error) => RetireResult::Failed(error.after(self.retry)),
        };
        true
    }

    pub fn deadline(&self) -> Option<Instant> {
        match self.result {
            RetireResult::Retired(Cleanup::Due(when)) => Some(when),
            _ => None,
        }
    }

    pub fn check_due(&self, now: Instant) -> bool {
        self.deadline().is_some_and(|when| now >= when)
            || matches!(
                self.result,
                RetireResult::Retired(Cleanup::Check(Reading::Queued))
            )
    }

    pub fn start_check(&mut self, now: Instant) -> bool {
        if !self.check_due(now) {
            return false;
        }
        self.result = RetireResult::Retired(Cleanup::Check(Reading::InFlight));
        true
    }

    pub fn finish_check(&mut self, result: Result<OpenWork, Failure>) -> bool {
        let RetireResult::Retired(Cleanup::Check(check @ Reading::InFlight)) = &mut self.result
        else {
            return false;
        };
        check.finish(result.map(|work| work.total));
        true
    }

    /// Queues again the reads on their way whose answers will never land.
    /// A cleanup read at the paired computer the Alfonso was retired from
    /// goes over that computer's own link, which the Alfonso's binding
    /// doesn't decide, so it isn't one of them.
    pub fn requeue(&mut self) {
        self.work.requeue();
        self.protection.requeue();
        if self.origin.is_none()
            && let RetireResult::Retired(Cleanup::Check(check)) = &mut self.result
        {
            check.requeue();
        }
    }

    pub fn check_again(&mut self) -> bool {
        let RetireResult::Retired(Cleanup::Check(read)) = &mut self.result else {
            return false;
        };
        if matches!(read, Reading::Read(n) if *n > 0) || *read == Reading::Failed {
            *read = Reading::Queued;
            return true;
        }
        false
    }

    pub fn button(&self, name: &str) -> String {
        match &self.result {
            RetireResult::Failed(failure) if failure.retries() => TRY_AGAIN.into(),
            RetireResult::Sending => "Retiring…".into(),
            _ => hold_words(name),
        }
    }

    pub fn note(&self) -> Option<&'static str> {
        match &self.result {
            RetireResult::Failed(error) => Some(refusal(error, false)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
