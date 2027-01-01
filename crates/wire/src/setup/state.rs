//! One run of `ck setup --stream` as the app keeps it: the plan, each part's
//! latest state, the one question or secret request open, and how it ended.

use crate::doctor::{Completion, ErrorEvent, Run};

use super::{
    AddComputerWay, BAD_COMMAND, Ended, Event, Id, InstalledApp, Line, Mode, NoChange, PartState,
    Phase, Plan, PlanPart, Question, QuestionKind, SecretRequest, Start, Summary, SummaryNote,
};

/// How a run that wrote `end` ended, by its exit code and what it said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Outcome {
    /// Exit 0 after the changes were made.
    #[default]
    Finished,
    /// Exit 0 after the person declined the plan or left its question.
    NothingChanged,
    /// Exit 1: a part failed, or setup stopped part-way.
    Failed,
    /// Exit 2: refused before any change.
    Refused,
    /// Exit 130: stopped as Ctrl+C stops it.
    Stopped,
    /// Any other exit code.
    Other,
}

/// One row of the parts list: what the plan said of it, then what setup
/// last said it is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub plan: PlanPart,
    /// None until setup reports on the part.
    pub state: Option<PartState>,
    pub text: Option<String>,
    pub done_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    /// Why the last report ended `limited`, when `ck` gave a reason code.
    pub reason: Option<String>,
    /// The administrator's shell command from that report, if it gave one.
    /// Shown and copied only; nothing in setup ever runs it.
    pub command: Option<String>,
}

/// What setup waits on the person for. Only one is open at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Open {
    Question(Question),
    Secret(SecretRequest),
}

impl Open {
    pub fn id(&self) -> &Id {
        match self {
            Self::Question(question) => &question.id,
            Self::Secret(request) => &request.id,
        }
    }
}

#[derive(Debug, Default)]
pub struct SetupState {
    pub run: Run<Outcome>,
    pub download: Option<super::Download>,
    pub start: Option<Start>,
    pub plan: Option<Plan>,
    pub parts: Vec<Part>,
    open: Option<Open>,
    /// The open request the app has written an answer for. Setup goes on
    /// with its next line; until then the request no longer takes input.
    answered: Option<Id>,
    /// Setup has gone on past the plan's question, or reported on a part:
    /// the person agreed to the plan, and setup is carrying it out.
    confirmed: bool,
    /// The row of the part setup reported on last.
    latest: Option<usize>,
    /// The sentence of a system prompt `ck` raised and the person has not
    /// answered yet.
    pub prompt: Option<String>,
    pub notices: Vec<String>,
    /// The suffix of notices waiting for the next stream event to place them.
    unplaced_notices: usize,
    working_notices: Vec<usize>,
    question_notices: std::ops::Range<usize>,
    pub add_computer: Option<AddComputerWay>,
    pub notes: Vec<SummaryNote>,
    pub nothing_changed: bool,
    /// Why an update changed nothing.
    pub no_change: Option<NoChange>,
    /// The stage an update is at, with its sentence.
    pub phase: Option<(Phase, String)>,
    /// How much of that stage is through, and how much there is, where `ck`
    /// says so.
    pub phase_bytes: Option<(u64, u64)>,
    /// How often an update came to the stage that restarts CortexKit.
    pub restarts: u32,
    /// How an update ended, once its `end` has come.
    pub upgrade: Option<Ended>,
    /// The newest explicit permission from `ck`; older versions never send it.
    pub can_stop: Option<bool>,
    pub stopping: bool,
    pub summary: Option<Summary>,
    installed_app: Option<InstalledApp>,
    /// What setup said about the rejected input or why it could not continue.
    /// A rejected input line is only an error for the request still open.
    pub error: Option<ErrorEvent>,
    /// Input lines setup refused. The app writes only lines it built from
    /// what setup asked, so a count here points at a fault in the app.
    pub refused_lines: u64,
}

impl SetupState {
    /// Applies one stdout line. Returns whether anything the sheet shows
    /// changed.
    pub fn apply(&mut self, line: Line) -> bool {
        if let Ok(line) = &line
            && let Event::Download(progress) = line.event
        {
            // These lines all have sequence zero. They don't advance the
            // numbered stream or answer a question in the installer it starts.
            self.run.health.lines += 1;
            if line.seq != 0 || !self.running() || self.last_seq() != 0 || self.start.is_some() {
                return false;
            }
            let next = (progress.total_bytes > 0 && progress.done_bytes <= progress.total_bytes)
                .then_some(progress);
            return std::mem::replace(&mut self.download, next) != next;
        }
        let can_stop = line.as_ref().ok().and_then(|line| line.can_stop);
        let Some(event) = self.run.observe_with(line, |event| match event {
            Event::Error(error) => Some(error),
            _ => None,
        }) else {
            return false;
        };
        // Most lines mean Setup has gone on past its open request. The offer
        // to add this computer runs alongside Setup and does not answer it.
        let refused =
            matches!(&event, Event::Error(error) if error.code.as_deref() == Some(BAD_COMMAND));
        let mut changed = self.download.take().is_some();
        // A start replaces the old run below, so apply its permission there.
        if !matches!(&event, Event::Start(_) | Event::End { .. }) && can_stop.is_some() {
            changed |= std::mem::replace(&mut self.can_stop, can_stop) != can_stop;
        }
        // Only notices immediately before an input request belong to it.
        // Keep the full list independently for the last page and for updates.
        if !matches!(event, Event::Notice { .. }) {
            let end = self.notices.len();
            let pending = self.unplaced_notices..end;
            changed |= !pending.is_empty();
            if matches!(event, Event::Question(_) | Event::SecretNeeded(_)) {
                self.question_notices = pending;
            } else {
                self.working_notices.extend(pending);
            }
            self.unplaced_notices = end;
        }
        let beside_request = matches!(event, Event::AddComputer(AddComputerWay::Code))
            || (self.add_computer == Some(AddComputerWay::Code)
                && self.answered.is_none()
                && self
                    .open
                    .as_ref()
                    .is_some_and(|open| !is_plan_question(open))
                && matches!(event, Event::Part(_) | Event::Notice { .. }));
        if !refused
            && !beside_request
            && !matches!(
                event,
                Event::Unknown { .. }
                    | Event::CanStop
                    | Event::Waiting(_)
                    | Event::WaitingOver { .. }
            )
            && let Some(open) = self.open.take()
        {
            self.answered = None;
            changed = true;
            if self.error.as_ref().and_then(|error| error.code.as_deref()) == Some(BAD_COMMAND) {
                self.error = None;
            }
            if is_plan_question(&open) && goes_on_from_plan(&event) {
                self.confirmed = true;
            }
        }
        changed |= match event {
            Event::Start(start) => {
                // An update that finds another one running says so, and then
                // sends that run's lines from its first: what it said of
                // itself before belongs to no run.
                if start.mode == Mode::Upgrade {
                    let run = std::mem::take(&mut self.run);
                    *self = Self {
                        run,
                        can_stop,
                        ..Self::default()
                    };
                }
                self.start = Some(start);
                true
            }
            Event::Plan(plan) => {
                self.parts = plan
                    .parts
                    .iter()
                    .map(|part| Part {
                        plan: part.clone(),
                        state: None,
                        text: None,
                        done_bytes: None,
                        total_bytes: None,
                        reason: None,
                        command: None,
                    })
                    .collect();
                self.plan = Some(plan);
                // A new plan waits for the person's agreement again.
                self.confirmed = false;
                self.latest = None;
                true
            }
            Event::Part(update) => {
                // Setup reports on a part only while it carries the plan
                // out, whichever question came before.
                changed |= !std::mem::replace(&mut self.confirmed, true);
                // Setup reports only the parts its plan listed; a report on
                // any other has no row to go in.
                let Some(at) = self
                    .parts
                    .iter()
                    .position(|part| part.plan.component == update.component)
                else {
                    return changed;
                };
                self.latest = Some(at);
                let part = &mut self.parts[at];
                let next = (
                    Some(update.state),
                    Some(update.text.clone()),
                    update.done_bytes,
                    update.total_bytes,
                    update.reason.clone(),
                    update.command.clone(),
                );
                let now = (
                    part.state.clone(),
                    part.text.clone(),
                    part.done_bytes,
                    part.total_bytes,
                    part.reason.clone(),
                    part.command.clone(),
                );
                if next == now {
                    return changed;
                }
                (
                    part.state,
                    part.text,
                    part.done_bytes,
                    part.total_bytes,
                    part.reason,
                    part.command,
                ) = next;
                true
            }
            Event::Question(question) => {
                self.open = Some(Open::Question(question));
                true
            }
            Event::SecretNeeded(request) => {
                self.open = Some(Open::Secret(request));
                true
            }
            Event::Prompt { sentence } => {
                self.prompt = Some(sentence);
                true
            }
            Event::PromptEnd => self.prompt.take().is_some(),
            Event::Phase { phase, text, bytes } => {
                self.confirmed = true;
                self.restarts += u32::from(phase == Phase::Restart);
                // `ck` doesn't say that a part's download is through. When
                // the next stage starts, a part whose bytes are all here
                // waits for its turn again.
                for part in &mut self.parts {
                    if part.state == Some(PartState::Working)
                        && part.total_bytes.is_some()
                        && part.done_bytes == part.total_bytes
                    {
                        part.state = Some(PartState::Waiting);
                        (part.text, part.done_bytes, part.total_bytes) = (None, None, None);
                    }
                }
                self.latest = None;
                self.phase = Some((phase, text));
                self.phase_bytes = bytes;
                true
            }
            Event::Notice { text } => {
                self.notices.push(text);
                true
            }
            Event::AddComputer(way) => self.add_computer.replace(way) != Some(way),
            Event::SummaryNote(note) => {
                self.notes.push(note);
                true
            }
            Event::NothingChanged { reason } => {
                self.no_change = reason;
                !std::mem::replace(&mut self.nothing_changed, true)
            }
            Event::Stopping => !std::mem::replace(&mut self.stopping, true),
            Event::Summary(summary) => {
                self.summary = Some(summary);
                true
            }
            Event::Error(error) if refused => {
                self.refused_lines += 1;
                if self.open.is_some() {
                    // Setup is still waiting for this request. Only a fresh
                    // press can send the corrected answer.
                    let reopened = self.answered.take().is_some();
                    let changed = self.error.as_ref() != Some(&error);
                    if changed {
                        self.error = Some(error);
                    }
                    reopened || changed
                } else {
                    false
                }
            }
            Event::Error(error) => {
                self.error = Some(error);
                true
            }
            Event::End {
                exit_code,
                installed_app,
                upgrade,
            } => {
                self.can_stop = Some(false);
                self.upgrade = upgrade;
                let stopped = self
                    .upgrade
                    .as_ref()
                    .is_some_and(|end| end.result == super::upgrade::Outcome::Stopped);
                let outcome = match exit_code {
                    _ if stopped => Outcome::NothingChanged,
                    0 if self.nothing_changed => Outcome::NothingChanged,
                    0 => Outcome::Finished,
                    1 => Outcome::Failed,
                    2 => Outcome::Refused,
                    130 => Outcome::Stopped,
                    _ => Outcome::Other,
                };
                self.prompt = None;
                if outcome == Outcome::Finished {
                    self.installed_app = installed_app;
                }
                self.run.end(exit_code, outcome);
                true
            }
            Event::Download(_)
            | Event::CanStop
            | Event::Unknown { .. }
            | Event::Waiting(_)
            | Event::WaitingOver { .. } => false,
        };
        changed
    }

    /// Call once the process has ended and its last stdout line is applied.
    pub fn process_ended(&mut self, exit_code: Option<i32>) -> bool {
        self.download = None;
        let before = self.run.completion.clone();
        self.run.process_ended(exit_code);
        if !matches!(self.run.completion, Completion::Ended { .. }) {
            self.open = None;
            self.prompt = None;
        }
        self.run.completion != before
    }

    /// The same run's lines come again, from another `ck` that reads them
    /// back after the first one was lost. What is known of the run stays;
    /// the caller passes on only the lines after the last one seen here.
    pub fn followed_again(&mut self) {
        self.run.completion = Completion::Running;
    }

    /// The `seq` of the last line applied.
    pub fn last_seq(&self) -> u64 {
        self.run.health.last_seq()
    }

    /// The question or secret request open now, unless the app has already
    /// answered it.
    pub fn open(&self) -> Option<&Open> {
        self.open
            .as_ref()
            .filter(|open| self.answered.as_ref() != Some(open.id()))
    }

    /// Notes that the app wrote an answer to request `id`, so it takes no
    /// second one. Returns whether that was the open request. An error
    /// setup sent about an earlier answer to the same question goes with it.
    pub fn answered(&mut self, id: &Id) -> bool {
        if self.open().is_some_and(|open| open.id() == id) {
            self.answered = Some(id.clone());
            self.error = None;
            true
        } else {
            false
        }
    }

    pub fn running(&self) -> bool {
        matches!(self.run.completion, Completion::Running)
    }

    pub fn question_notices(&self) -> impl Iterator<Item = &str> {
        self.open()
            .into_iter()
            .flat_map(|_| &self.notices[self.question_notices.clone()])
            .map(String::as_str)
    }

    pub fn working_notices(&self) -> impl Iterator<Item = &str> {
        self.working_notices
            .iter()
            .map(|&at| self.notices[at].as_str())
    }

    /// Whether the person agreed to the plan and setup went on to carry it
    /// out. A dry run, or a plan declined or left, never gets here.
    pub fn confirmed(&self) -> bool {
        self.confirmed
    }

    /// The row of the part setup reported on last, if it has reported on
    /// any.
    pub fn latest_part(&self) -> Option<usize> {
        self.latest
    }

    /// The ending's outcome, once `end` has come.
    pub fn outcome(&self) -> Option<Outcome> {
        match self.run.completion {
            Completion::Ended { outcome, .. } => Some(outcome),
            _ => None,
        }
    }

    /// The app this finished run placed, for Continue to open. None unless
    /// it was a first install that the small downloaded Alfonso started.
    pub fn installed_app(&self) -> Option<&InstalledApp> {
        self.installed_app.as_ref()
    }

    /// The log setup writes, as its summary or its start named it.
    pub fn log_path(&self) -> Option<&str> {
        self.summary
            .as_ref()
            .and_then(|summary| summary.log_path.as_deref())
            .or_else(|| self.start.as_ref()?.log_path.as_deref())
    }

    /// The first part that failed, if any did.
    pub fn failed_part(&self) -> Option<&Part> {
        self.parts
            .iter()
            .find(|part| part.state == Some(PartState::Failed))
    }
}

/// Whether `open` is the question that asks the person to agree to the plan.
fn is_plan_question(open: &Open) -> bool {
    matches!(open, Open::Question(question) if question.kind == QuestionKind::ConfirmPlan)
}

/// Whether `event`, coming after the plan's question, means setup went on
/// to carry the plan out. Declining the plan ends setup with nothing
/// changed; a refused answer either ends setup or asks the plan's question
/// again; neither has agreed to anything.
fn goes_on_from_plan(event: &Event) -> bool {
    match event {
        Event::NothingChanged { .. }
        | Event::Download(_)
        | Event::Stopping
        | Event::Error(_)
        | Event::End { .. }
        | Event::CanStop
        | Event::Unknown { .. } => false,
        Event::Question(question) => question.kind != QuestionKind::ConfirmPlan,
        _ => true,
    }
}
