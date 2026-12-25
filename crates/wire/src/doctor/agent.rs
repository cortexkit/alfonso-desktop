//! State and input availability for the interactive doctor stream.

use serde::Deserialize;

use super::check::{CheckGroups, FromModule, GroupLine};
use super::fix::{ConfirmOutcome, ConfirmationEvent, FixEvent, FixProgress, FixRow};
use super::inputs::AgentInput;
use super::{Completion, Event, Line, Run, Start};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Signin {
    pub providers: Vec<String>,
    pub api_key_providers: Vec<String>,
    pub terminal_command: String,
    pub sentence: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Consent {
    pub provider: String,
    pub model: String,
    pub bytes: u64,
    pub text_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentEvent {
    SetupNeeded {
        download_bytes: Option<u64>,
    },
    SetupProgress {
        done_bytes: Option<u64>,
        total_bytes: Option<u64>,
    },
    SetupDone,
    SigninNeeded(Signin),
    SigninDone {
        provider: String,
    },
    SigninFailed {
        sentence: String,
    },
    ConsentNeeded(Consent),
    Ready,
    ReplyDelta {
        answer_id: u64,
        text: String,
    },
    ReplyEnd {
        answer_id: u64,
    },
    CommandStart {
        answer_id: u64,
        id: String,
        command: String,
        is_fix: bool,
    },
    CommandEnd {
        id: String,
        exit_code: Option<i32>,
    },
    CheckAfter {
        command_id: Option<String>,
        line: Box<GroupLine>,
    },
    Idle {
        answer_id: u64,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AgentStep {
    #[default]
    Waiting,
    NeedsSetup {
        download_bytes: Option<u64>,
    },
    SettingUp {
        done_bytes: Option<u64>,
        total_bytes: Option<u64>,
    },
    NeedsSignin(Signin),
    NeedsConsent(Consent),
    Ready,
    Answering,
    Ended,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandStatus {
    Running,
    Ended { exit_code: Option<i32> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandRow {
    pub id: String,
    pub command: String,
    pub is_fix: bool,
    pub status: CommandStatus,
    pub fix: Option<FixProgress>,
    // A fix result can replace `Started` before the command has finished.
    approved_fix_unfinished: bool,
    after: Option<CheckGroups>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum NestedFixUpdate {
    Result(FixRow),
    CheckAfter(CheckGroups),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnswerPart {
    Text { markdown: String, closed: bool },
    Command(CommandRow),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    // `ck` assigns the id; it need not be known when the question is sent.
    pub id: Option<u64>,
    pub parts: Vec<AnswerPart>,
    pub unassigned_fix: Option<FixProgress>,
    pub idle: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    pub question: Option<String>,
    pub answer: Answer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentOutcome {
    Closed,
    ConsentDeclined,
    Failed,
    Refused,
    OtherExit,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentState {
    pub run: Run<AgentOutcome>,
    pub from: Option<FromModule>,
    pub step: AgentStep,
    pub turns: Vec<Turn>,
    pub signed_in_provider: Option<String>,
    signin: Option<Signin>,
    signin_failure: Option<String>,
    consent_declined: bool,
}

impl AgentState {
    /// Each fix command owns its confirmation and results, even after it ends.
    pub fn nested_fixes(&self) -> impl Iterator<Item = &CommandRow> {
        self.turns
            .iter()
            .flat_map(|turn| &turn.answer.parts)
            .filter_map(|part| match part {
                AnswerPart::Command(row) if row.is_fix => Some(row),
                _ => None,
            })
    }

    /// An approved nested fix is allowed to finish even if the talk closes.
    /// Only the matching command's explicit ending releases that protection.
    pub fn approved_fix_unfinished(&self) -> bool {
        self.turns
            .iter()
            .flat_map(|turn| &turn.answer.parts)
            .any(|part| matches!(part, AnswerPart::Command(row) if row.approved_fix_unfinished))
    }

    pub fn allows(&self, input: &AgentInput<'_>) -> bool {
        match (&self.step, input) {
            (AgentStep::NeedsSetup { .. }, AgentInput::Setup)
            | (AgentStep::NeedsConsent(_), AgentInput::Consent { .. })
            | (AgentStep::Ready, AgentInput::Ask { .. })
            | (AgentStep::Answering, AgentInput::Stop) => true,
            (AgentStep::NeedsSignin(signin), AgentInput::ApiKey { provider, .. }) => {
                signin.api_key_providers.iter().any(|p| p == provider)
            }
            _ => false,
        }
    }

    /// Call when an allowed command has been sent successfully. In particular,
    /// a question owns the next answer before the first delta arrives.
    pub fn record_sent(&mut self, input: &AgentInput<'_>) -> bool {
        if !self.allows(input) {
            return false;
        }
        match input {
            AgentInput::Ask { text } => {
                self.turns.push(Turn {
                    question: Some((*text).to_owned()),
                    ..Turn::default()
                });
                self.step = AgentStep::Answering;
            }
            AgentInput::Consent { accept } => {
                self.consent_declined = !accept;
                self.step = AgentStep::Waiting;
            }
            AgentInput::Setup => {
                self.step = AgentStep::SettingUp {
                    done_bytes: None,
                    total_bytes: None,
                };
            }
            AgentInput::ApiKey { .. } => self.step = AgentStep::Waiting,
            // Late text still belongs to the stopped answer until idle.
            AgentInput::Stop => {}
        }
        true
    }

    /// Return each result as it arrives, but hold the check after a fix until
    /// the matching command ends so the findings column never sees half a check.
    pub fn apply(&mut self, line: Line) -> Option<NestedFixUpdate> {
        match self.run.observe(line) {
            Some(Event::Start(Start::Agent { from })) => self.from = from,
            Some(Event::Agent(event)) => return self.apply_agent(event),
            Some(Event::Fix { command_id, event }) => {
                return self
                    .apply_fix(command_id.as_deref(), event)
                    .map(NestedFixUpdate::Result);
            }
            Some(Event::Error(error)) if error.retry == Some(true) => {
                self.step = AgentStep::Waiting
            }
            Some(Event::End(end)) => {
                self.run.end(
                    end.exit_code,
                    match end.exit_code {
                        0 if self.consent_declined => AgentOutcome::ConsentDeclined,
                        0 => AgentOutcome::Closed,
                        1 => AgentOutcome::Failed,
                        2 => AgentOutcome::Refused,
                        _ => AgentOutcome::OtherExit,
                    },
                );
                self.finish();
            }
            _ => {}
        }
        None
    }

    pub fn process_ended(&mut self, exit_code: Option<i32>) {
        self.run.process_ended(exit_code);
        if !matches!(self.run.completion, Completion::Running) {
            self.finish();
        }
    }

    fn finish(&mut self) {
        self.step = AgentStep::Ended;
        for turn in &mut self.turns {
            turn.answer.close_text();
            for part in &mut turn.answer.parts {
                if let AnswerPart::Command(row) = part
                    && row.status == CommandStatus::Running
                {
                    row.status = CommandStatus::Ended { exit_code: None };
                    row.after = None;
                }
            }
        }
    }

    fn apply_agent(&mut self, event: AgentEvent) -> Option<NestedFixUpdate> {
        match event {
            AgentEvent::SetupNeeded { download_bytes } => {
                self.step = AgentStep::NeedsSetup { download_bytes }
            }
            AgentEvent::SetupProgress {
                done_bytes,
                total_bytes,
            } => {
                self.step = AgentStep::SettingUp {
                    done_bytes,
                    total_bytes,
                }
            }
            AgentEvent::SetupDone => self.step = AgentStep::Waiting,
            AgentEvent::SigninNeeded(mut signin) => {
                signin.sentence = signin.sentence.or_else(|| self.signin_failure.take());
                self.signin_failure = None;
                self.signin = Some(signin.clone());
                self.step = AgentStep::NeedsSignin(signin);
            }
            AgentEvent::SigninDone { provider } => {
                self.signed_in_provider = Some(provider);
                self.signin_failure = None;
                self.step = AgentStep::Waiting;
            }
            AgentEvent::SigninFailed { sentence } => {
                self.signin_failure = Some(sentence.clone());
                if let Some(mut signin) = self.signin.clone() {
                    signin.sentence = Some(sentence);
                    self.step = AgentStep::NeedsSignin(signin);
                }
            }
            AgentEvent::ConsentNeeded(consent) => self.step = AgentStep::NeedsConsent(consent),
            AgentEvent::Ready => self.step = AgentStep::Ready,
            AgentEvent::ReplyDelta { answer_id, text } => {
                let index = self.answer_index(answer_id);
                self.turns[index].answer.push_text(text);
                self.follow_answer(index);
            }
            AgentEvent::ReplyEnd { answer_id } => {
                let index = self.answer_index(answer_id);
                self.turns[index].answer.close_text();
                self.follow_answer(index);
            }
            AgentEvent::CommandStart {
                answer_id,
                id,
                command,
                is_fix,
            } => {
                let index = self.answer_index(answer_id);
                self.turns[index]
                    .answer
                    .parts
                    .push(AnswerPart::Command(CommandRow {
                        id,
                        command,
                        is_fix,
                        status: CommandStatus::Running,
                        fix: None,
                        approved_fix_unfinished: false,
                        after: None,
                    }));
                self.follow_answer(index);
            }
            AgentEvent::CommandEnd { id, exit_code } => {
                if let Some(row) = self.command_mut(&id) {
                    row.status = CommandStatus::Ended { exit_code };
                    row.approved_fix_unfinished = false;
                    return row.after.take().map(NestedFixUpdate::CheckAfter);
                }
            }
            AgentEvent::CheckAfter { command_id, line } => {
                if let Some(id) = command_id
                    && let Some(row) = self.command_mut(&id)
                    && row.is_fix
                    && row.status == CommandStatus::Running
                {
                    row.after
                        .get_or_insert_with(CheckGroups::default)
                        .apply(*line);
                }
            }
            AgentEvent::Idle { answer_id } => {
                let index = self.answer_index(answer_id);
                self.turns[index].answer.idle = true;
                self.turns[index].answer.close_text();
                if index + 1 == self.turns.len() {
                    self.step = AgentStep::Ready;
                }
            }
        }
        None
    }

    fn answer_index(&mut self, id: u64) -> usize {
        if let Some(index) = self
            .turns
            .iter()
            .position(|turn| turn.answer.id == Some(id))
        {
            return index;
        }
        if !self
            .turns
            .last()
            .is_some_and(|turn| turn.answer.id.is_none())
        {
            self.turns.push(Turn::default());
        }
        let index = self.turns.len() - 1;
        self.turns[index].answer.id = Some(id);
        index
    }

    fn follow_answer(&mut self, index: usize) {
        if index + 1 == self.turns.len() && !self.turns[index].answer.idle {
            self.step = AgentStep::Answering;
        }
    }

    fn command_mut(&mut self, id: &str) -> Option<&mut CommandRow> {
        self.turns
            .iter_mut()
            .rev()
            .flat_map(|turn| turn.answer.parts.iter_mut().rev())
            .find_map(|part| match part {
                AnswerPart::Command(row) if row.id == id => Some(row),
                _ => None,
            })
    }

    fn apply_fix(&mut self, command_id: Option<&str>, event: FixEvent) -> Option<FixRow> {
        if let Some(id) = command_id {
            if let Some(row) = self.command_mut(id) {
                let mut result_key = None;
                if row.status == CommandStatus::Running {
                    row.approved_fix_unfinished |= matches!(
                        event,
                        FixEvent::Started { .. }
                            | FixEvent::Confirmation(ConfirmationEvent::Result {
                                outcome: ConfirmOutcome::Approved,
                            })
                    );
                    if row.is_fix
                        && let FixEvent::Result { key, .. } | FixEvent::Skipped { key, .. } = &event
                    {
                        result_key = Some(key.clone());
                    }
                }
                let progress = row.fix.get_or_insert_with(FixProgress::default);
                progress.apply(event);
                let key = result_key?;
                return progress.rows.iter().find(|row| row.key == key).cloned();
            }
        } else if let Some(turn) = self.turns.last_mut() {
            turn.answer
                .unassigned_fix
                .get_or_insert_with(FixProgress::default)
                .apply(event);
        }
        None
    }
}

impl Answer {
    fn open_text(&mut self) -> Option<(&mut String, &mut bool)> {
        self.parts.iter_mut().rev().find_map(|part| match part {
            AnswerPart::Text { markdown, closed } if !*closed => Some((markdown, closed)),
            _ => None,
        })
    }

    fn push_text(&mut self, text: String) {
        if let Some((markdown, _)) = self.open_text() {
            markdown.push_str(&text);
        } else {
            self.parts.push(AnswerPart::Text {
                markdown: text,
                closed: self.idle,
            });
        }
    }

    fn close_text(&mut self) {
        if let Some((_, closed)) = self.open_text() {
            *closed = true;
        }
    }
}
