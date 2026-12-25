//! One run of `ck hub join --stream` as the app keeps it: what this computer
//! has, the steps so far, the question that is open, and how it ended.

use crate::doctor::{Completion, Run};
use crate::setup::{BAD_COMMAND, Event as Shared, Id, Question};

use super::{Before, Done, Event, Failed, Line, Phase, Report, Start};

/// A step the run has come to, with the program's sentence for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub phase: Phase,
    pub text: String,
}

/// How a run ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done(Done),
    Stays,
    AlreadyJoined(String),
    Continues,
    /// "Not now", after the hub was chosen when `changed`.
    NotNow {
        changed: bool,
    },
    NothingToJoin,
    Failed(Failed),
    /// Stopped as Ctrl+C stops it.
    Stopped {
        changed: bool,
    },
    /// The program ended without saying how the join stands.
    Lost,
    /// This `ck` is from before the stream.
    TooOld,
}

#[derive(Debug, Default)]
pub struct JoinState {
    pub run: Run<()>,
    pub start: Option<Start>,
    pub before: Option<Before>,
    pub report: Option<Report>,
    /// The sentence of a system prompt that is open now.
    pub prompt: Option<String>,
    steps: Vec<Step>,
    question: Option<Question>,
    /// The question the app has written an answer for. The program goes on
    /// with its next line; until then the question takes no second answer.
    answered: Option<Id>,
    outcome: Option<Outcome>,
}

impl JoinState {
    /// Applies one stdout line. Returns whether anything the app shows
    /// changed.
    pub fn apply(&mut self, line: Line) -> bool {
        let Some(event) = self.run.observe_with(line, |event| match event {
            Event::Shared(Shared::Error(error)) => Some(error),
            _ => None,
        }) else {
            return false;
        };
        match event {
            // A line the program refused leaves the question open for a
            // correct one. Only a fresh press sends it.
            Event::Shared(Shared::Error(error)) if error.code.as_deref() == Some(BAD_COMMAND) => {
                return self.question.is_some() && self.answered.take().is_some();
            }
            Event::Shared(
                Shared::Unknown { .. }
                | Shared::Start(_)
                | Shared::Plan(_)
                | Shared::Part(_)
                | Shared::Phase { .. }
                | Shared::SecretNeeded(_)
                | Shared::Notice { .. }
                | Shared::SummaryNote(_)
                | Shared::NothingChanged { .. }
                | Shared::Stopping
                | Shared::Summary(_),
            ) => return false,
            _ => {}
        }
        // The program waits for the open question's answer, so any other
        // line means that it has gone on past it.
        self.question = None;
        self.answered = None;
        match event {
            Event::Start(start) => self.start = Some(start),
            Event::Before(before) => self.before = Some(before),
            Event::Phase { phase, text } => self.come_to(phase, text),
            Event::Report(report) => self.report = Some(report),
            Event::Stopping { changed } => self.outcome = Some(Outcome::Stopped { changed }),
            Event::Done(done) => self.outcome = Some(Outcome::Done(done)),
            Event::Stays { .. } => self.outcome = Some(Outcome::Stays),
            Event::AlreadyJoined { text } => self.outcome = Some(Outcome::AlreadyJoined(text)),
            Event::Continues { .. } => self.outcome = Some(Outcome::Continues),
            Event::NotNow { changed, .. } => self.outcome = Some(Outcome::NotNow { changed }),
            Event::NothingToJoin { .. } => self.outcome = Some(Outcome::NothingToJoin),
            Event::Failed(failed) => self.outcome = Some(Outcome::Failed(failed)),
            Event::Shared(shared) => match shared {
                Shared::Question(question) => self.question = Some(question),
                Shared::Prompt { sentence } => self.prompt = Some(sentence),
                Shared::PromptEnd => self.prompt = None,
                Shared::End { exit_code, .. } => {
                    self.prompt = None;
                    self.outcome.get_or_insert(Outcome::Lost);
                    self.run.end(exit_code, ());
                }
                _ => {}
            },
        }
        true
    }

    /// Notes a step. One that comes again right away has new words, and one
    /// that comes again later is where the run has gone back to.
    fn come_to(&mut self, phase: Phase, text: String) {
        if let Some(at) = self.steps.iter().position(|step| step.phase == phase) {
            self.steps.truncate(at);
        }
        self.steps.push(Step { phase, text });
    }

    /// Call once the process has ended and its last stdout line is applied.
    pub fn process_ended(&mut self, exit_code: Option<i32>) {
        self.run.process_ended(exit_code);
        match self.run.completion {
            Completion::TooOld => self.outcome = Some(Outcome::TooOld),
            Completion::Unknown { .. } => {
                self.question = None;
                self.prompt = None;
                self.outcome.get_or_insert(Outcome::Lost);
            }
            Completion::Running | Completion::Ended { .. } => {}
        }
    }

    /// The question open now, unless the app has answered it.
    pub fn question(&self) -> Option<&Question> {
        self.question
            .as_ref()
            .filter(|question| self.answered.as_ref() != Some(&question.id))
    }

    /// Notes that the app wrote an answer to the question `id`. Returns
    /// whether that was the open one.
    pub fn answered(&mut self, id: &Id) -> bool {
        let open = self.question().is_some_and(|question| question.id == *id);
        if open {
            self.answered = Some(id.clone());
        }
        open
    }

    /// How the run ended, once the program has said its last word.
    pub fn outcome(&self) -> Option<&Outcome> {
        if matches!(self.run.completion, Completion::Running) {
            return None;
        }
        self.outcome.as_ref()
    }

    pub fn running(&self) -> bool {
        matches!(self.run.completion, Completion::Running)
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// The step the run is at.
    pub fn phase(&self) -> Option<&Phase> {
        self.steps.last().map(|step| &step.phase)
    }

    /// The run came to choosing the other computer's hub, so something may
    /// have changed.
    pub fn may_have_changed(&self) -> bool {
        self.steps.iter().any(|step| {
            !matches!(
                step.phase,
                Phase::WaitingForComputer | Phase::WaitingToBeJoined | Phase::Other(_)
            )
        })
    }
}
