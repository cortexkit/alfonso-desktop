//! What becomes of a hire after Prefrontal answered that a step failed.
//!
//! `agent.hire` answers once, but Prefrontal goes on by itself with a Fonso
//! whose chat or first note didn't come through. The fleet watch of the
//! computer the hire went to says how that stands, in the `status` of the
//! Fonso's row, and takes the status away once the Fonso runs. A row also has
//! no status before the start is under way, for a failure Prefrontal doesn't
//! report there, and from a Prefrontal that reports none. So a row without
//! one means that the hire went through only when the watch says it after the
//! failed answer came, and only when the row had one before.

use crate::wire::agent_details::Failure;
use crate::wire::hire::Hired;
use crate::wire::start_status::{StartNews, StartStatus};

use super::{Making, State};

/// The Fonso of one failed answer, and what the fleet says of its start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Follow {
    /// The paired computer the hire went to, by its pairing's fingerprint;
    /// none for this one.
    computer: Option<String>,
    agent: String,
    /// What holds the start up, or that the Fonso runs.
    news: Option<StartNews>,
    /// The row had a status that said what holds the start up.
    held_up: bool,
}

impl Follow {
    /// Follows the Fonso a failed answer names; none for any other answer.
    /// `held` is what the fleet row said when the answer came. That it
    /// hasn't started still stands then. That it runs says nothing: the row
    /// may be older than the failure.
    pub fn after(
        answer: &Result<Hired, Failure>,
        computer: Option<&str>,
        held: impl FnOnce(&str) -> Option<StartNews>,
    ) -> Option<Self> {
        let Ok(Hired::Failed {
            agent: Some(agent), ..
        }) = answer
        else {
            return None;
        };
        let news = held(agent).filter(|news| matches!(news, StartNews::Not(_)));
        Some(Self {
            computer: computer.map(str::to_owned),
            agent: agent.clone(),
            held_up: news.is_some(),
            news,
        })
    }

    pub fn computer(&self) -> Option<&str> {
        self.computer.as_deref()
    }

    pub fn agent(&self) -> &str {
        &self.agent
    }

    pub fn news(&self) -> Option<&StartNews> {
        self.news.as_ref()
    }

    /// The watch said `news` of the Fonso, after the answer came; none when
    /// what it said can't be read, or no longer counts.
    pub fn told(&mut self, news: Option<StartNews>) {
        self.held_up |= matches!(news, Some(StartNews::Not(_)));
        self.news = match news {
            Some(StartNews::Absent) => self.held_up.then_some(StartNews::Runs),
            news => news,
        };
    }
}

/// What the news of a Fonso's start means for the steps shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    Nothing,
    /// The line under the steps changed.
    Changed,
    /// The Fonso runs: the hire went through, as if the answer had said so.
    Runs,
}

impl Making {
    /// Takes what the fleet says of `agent`'s start. It counts only beside
    /// the failed answer that names `agent`: while the hire is on its way
    /// again, and after any other answer, the answer decides.
    pub fn hear(&mut self, agent: &str, news: Option<&StartNews>) -> Heard {
        if self.failed_agent() != Some(agent) {
            return Heard::Nothing;
        }
        let retrying = match news {
            Some(StartNews::Runs) => return Heard::Runs,
            Some(StartNews::Not(StartStatus::Failed { retrying, .. })) => *retrying == Some(true),
            Some(StartNews::Not(StartStatus::Waiting { .. }) | StartNews::Absent) | None => false,
        };
        if std::mem::replace(&mut self.retrying, retrying) == retrying {
            Heard::Nothing
        } else {
            Heard::Changed
        }
    }

    /// The Fonso the failed answer shown names.
    pub(super) fn failed_agent(&self) -> Option<&str> {
        match &self.state {
            State::Answered(Hired::Failed { agent, .. }) => agent.as_deref(),
            _ => None,
        }
    }

    /// Whether news of its Fonso can still matter to these steps.
    pub fn listens(&self) -> bool {
        self.state == State::Sending || self.failed_agent().is_some()
    }
}
