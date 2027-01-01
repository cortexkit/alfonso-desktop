//! The doctor's talk column: transcript order, words, and the writes a press names.

use super::CalledFrom;
use crate::doctor::agent::{
    AgentOutcome, AgentState, AgentStep, AnswerPart, CommandStatus, NestedFixUpdate,
};
use crate::doctor::fix::Confirmation;
use crate::doctor::inputs::{AgentInput, stdin_line};
use crate::doctor::{Completion, Event, Line};
use crate::gate::Operation;

#[cfg(test)]
mod tests;

pub const ASK: &str = "Ask the doctor";
pub const KEY_PLACEHOLDER: &str = "Paste the key";
pub const TERMINAL: &str =
    "With a Claude, ChatGPT or Copilot subscription, sign in once in a terminal:";
pub const KEY_LEAD: &str = "Or give it an API key:";
pub const PREVIEW_FAILURE: &str = "The text can’t be shown.";
pub const PREVIEW_LIMIT: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Control {
    Setup,
    Copy,
    Provider(usize),
    Key,
    UseKey,
    Start,
    Decline,
    Preview,
    Restart,
    Suggestion(usize),
    Message,
    Send,
    Stop,
}

impl Control {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Setup => "Set it up",
            Self::Copy => "Copy",
            Self::Provider(_) => "API key provider",
            Self::Key => "API key",
            Self::UseKey => "Use this key",
            Self::Start => "Start the talk",
            Self::Decline => "Not now",
            Self::Preview => "Show what is sent",
            Self::Restart => "Start again",
            Self::Suggestion(_) => "Suggested question",
            Self::Message => ASK,
            Self::Send => "Send",
            Self::Stop => "Stop",
        }
    }

    pub const fn spoken(self) -> &'static str {
        match self {
            Self::Copy => "Copy the command",
            Self::Stop => "Stop the answer",
            _ => self.label(),
        }
    }
}

/// The identity distinguishes two talks even when the same words are sent in both.
/// An API key authorises its named provider, not the secret in the secure field.
pub fn operation(talk: &str, input: &AgentInput<'_>) -> Operation {
    let (kind, choice) = match input {
        AgentInput::Setup => ("doctor.setup", "setup"),
        AgentInput::ApiKey { provider, .. } => ("doctor.api_key", *provider),
        AgentInput::Consent { accept: true } => ("doctor.consent", "start"),
        AgentInput::Consent { accept: false } => ("doctor.consent", "not now"),
        AgentInput::Ask { text } => ("doctor.ask", *text),
        AgentInput::Stop => ("doctor.stop", "stop"),
    };
    Operation {
        kind,
        target: talk.to_owned(),
        choice: choice.to_owned(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Provider {
    pub id: String,
    pub name: String,
}

/// A provider the doctor can work with, by the name it has everywhere, or by its id
/// where the app has none: the person picks among them. The doctor signs in to
/// OpenAI under an id of its own.
pub fn provider_name(id: &str) -> String {
    let listed = if id == "openai-codex" { "openai" } else { id };
    crate::provider_names::known(listed).unwrap_or_else(|| id.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub path: String,
    pub bytes: u64,
}

impl Preview {
    pub fn limit(&self) -> u64 {
        self.bytes.min(PREVIEW_LIMIT)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Card {
    Setup {
        size: Option<String>,
        progress: Option<Progress>,
    },
    Signin {
        command: String,
        providers: Vec<Provider>,
        refusal: Option<String>,
    },
    Consent {
        destination: String,
        preview: Preview,
    },
    Ended {
        declined: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub words: String,
    /// Completed bytes and total; the bar is omitted when the size is unknown.
    pub fraction: Option<(u64, u64)>,
}

impl Card {
    pub const fn title(&self) -> &'static str {
        match self {
            Self::Setup { .. } => "The doctor’s assistant isn’t set up yet",
            Self::Signin { .. } => "The assistant needs a sign-in of its own",
            Self::Consent { .. } => "Before the talk starts",
            Self::Ended { declined: true } => "The talk didn’t start. Nothing was sent.",
            Self::Ended { declined: false } => "The talk ended.",
        }
    }

    pub const fn sentences(&self) -> &'static [&'static str] {
        match self {
            Self::Setup { .. } => &[
                "It is a small separate program, so it still works when CortexKit doesn’t.",
                "Setting it up downloads it once, into CortexKit’s own folder.",
            ],
            Self::Signin { .. } => &[
                "It keeps this sign-in for itself, apart from your Fonsos’ accounts, so it still works when they can’t.",
            ],
            Self::Consent { .. } => &[
                "The assistant reads this computer’s report: what the doctor found, and the last lines of CortexKit’s logs. Those lines can hold names of your files and Fonsos.",
            ],
            Self::Ended { .. } => &[],
        }
    }

    pub fn controls(&self) -> Vec<Control> {
        match self {
            Self::Setup { progress: None, .. } => vec![Control::Setup],
            Self::Setup { .. } => Vec::new(),
            Self::Signin { providers, .. } => {
                let mut keys = vec![Control::Copy];
                if providers.len() > 1 {
                    keys.push(Control::Provider(0));
                }
                if !providers.is_empty() {
                    keys.extend([Control::Key, Control::UseKey]);
                }
                keys
            }
            Self::Consent { .. } => vec![Control::Start, Control::Decline, Control::Preview],
            Self::Ended { .. } => vec![Control::Restart],
        }
    }

    pub fn label(&self, control: Control) -> &'static str {
        if matches!(self, Self::Ended { declined: true }) && control == Control::Restart {
            "Ask again"
        } else {
            control.label()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Question(String),
    Text { markdown: String, writing: bool },
    Command { command: String, ending: Ending },
    Error(String),
    Card(Card),
}

impl Entry {
    pub fn spoken(&self) -> String {
        match self {
            Self::Question(words) => format!("Your question: {words}"),
            // Keep the name stable as new words arrive. The text itself is read from
            // the formatted reply, without re-announcing its live status per word.
            Self::Text { writing: true, .. } => "The doctor is writing".into(),
            Self::Text { .. } => "The doctor’s answer".into(),
            Self::Command { command, ending } => format!("{command}: {}", ending.spoken()),
            Self::Error(words) => format!("Error: {words}"),
            Self::Card(card) => card.title().into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    Confirming,
    Running,
    Done,
    Failed,
}

impl Ending {
    pub const fn words(self) -> &'static str {
        match self {
            Self::Confirming => {
                crate::computer_check::waiting_with("Waiting for you to verify it\u{2019}s you")
            }
            Self::Running => "Running…",
            Self::Done => "Done",
            Self::Failed => "Failed",
        }
    }

    const fn spoken(self) -> &'static str {
        match self {
            Self::Confirming => crate::computer_check::waiting_with(
                "Waiting for you to verify it\u{2019}s you. If you don’t see the prompt, look for it behind this window.",
            ),
            _ => self.words(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendState {
    Off,
    Empty,
    Held,
    TooLong,
    Ready,
}

impl SendState {
    pub const fn reason(self) -> Option<&'static str> {
        match self {
            Self::Off => Some("The talk isn’t ready for a question."),
            Self::Empty => Some("Type a question first."),
            Self::Held => Some("The doctor is still answering."),
            Self::TooLong => Some("The question is too long."),
            Self::Ready => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Neither,
    Send(SendState),
    Stop { next: SendState },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Composer {
    pub typing: bool,
    pub button: Button,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Column {
    pub caption: Option<String>,
    pub entries: Vec<Entry>,
    pub show_box: bool,
    typing: bool,
    can_ask: bool,
    can_stop: bool,
    suggest: bool,
}

impl Column {
    pub fn card(&self) -> Option<&Card> {
        match self.entries.last() {
            Some(Entry::Card(card)) => Some(card),
            _ => None,
        }
    }

    pub fn composer(&self, text: &str) -> Composer {
        let text = text.trim();
        let send = if self.can_stop && !text.is_empty() {
            SendState::Held
        } else if !self.can_ask {
            SendState::Off
        } else if text.is_empty() {
            SendState::Empty
        } else if stdin_line(&AgentInput::Ask { text }).is_err() {
            SendState::TooLong
        } else {
            SendState::Ready
        };
        Composer {
            typing: self.typing,
            button: if self.can_stop {
                Button::Stop { next: send }
            } else if self.show_box {
                Button::Send(send)
            } else {
                Button::Neither
            },
        }
    }

    pub fn suggestions(&self, attention: u64, from: &CalledFrom) -> Vec<String> {
        if !self.suggest {
            return Vec::new();
        }
        let mut questions = Vec::new();
        if attention > 0 {
            questions.push("What is wrong with this computer?".into());
        }
        if attention > 1 {
            questions.push("What should I do first?".into());
        }
        match from {
            CalledFrom::RefusedMessage { alfonso, .. } => {
                questions.push(format!("Why was my message to {alfonso} refused?"));
            }
            CalledFrom::CantReach => questions.push("Why can’t Alfonso reach CortexKit?".into()),
            CalledFrom::CommandList | CalledFrom::DamagedRead { .. } => (),
        }
        questions
    }

    pub fn controls(&self, suggestions: usize, text: &str) -> Vec<Control> {
        let mut controls = self.card().map_or_else(Vec::new, Card::controls);
        controls.extend((0..suggestions).map(Control::Suggestion));
        let composer = self.composer(text);
        if composer.typing {
            controls.push(Control::Message);
        }
        match composer.button {
            Button::Send(SendState::Ready) => controls.push(Control::Send),
            Button::Stop { .. } => controls.push(Control::Stop),
            _ => (),
        }
        controls
    }

    pub fn key_hints(
        &self,
        in_box: bool,
        on_provider: bool,
        narrow: bool,
        results: bool,
        can_check: bool,
    ) -> Vec<(&'static [&'static str], &'static str)> {
        let mut hints = super::key_hints(
            narrow && !on_provider,
            results && !in_box,
            can_check && !in_box,
        );
        if on_provider {
            hints.push((&["←", "→"], "Choose a provider"));
        }
        if in_box {
            if self.can_ask {
                hints.push((&["Return"], "Send the question"));
            }
            hints.push((&["Shift+Return"], "New line"));
        }
        hints
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Talk {
    agent: AgentState,
    caption: Option<String>,
    offered: bool,
    asked: bool,
    retry_wait: bool,
    errors: Vec<(usize, String)>,
}

impl Talk {
    pub fn approved_fix_unfinished(&self) -> bool {
        self.agent.approved_fix_unfinished()
    }

    pub fn step(&self) -> &AgentStep {
        &self.agent.step
    }

    pub fn allows(&self, input: &AgentInput<'_>) -> bool {
        self.agent.allows(input)
    }

    pub fn record_sent(&mut self, input: &AgentInput<'_>) -> bool {
        if !self.agent.record_sent(input) {
            return false;
        }
        self.asked |= matches!(input, AgentInput::Ask { .. });
        self.retry_wait = false;
        true
    }

    pub fn nested_fix_running(&self) -> bool {
        self.agent
            .nested_fixes()
            .any(|row| row.status == CommandStatus::Running)
    }

    pub fn apply(&mut self, line: Line) -> Option<NestedFixUpdate> {
        // Run keeps only the last diagnostic. Keep retry sentences at their
        // place in the conversation so later questions don't displace them.
        if self.agent.run.completion == Completion::Running
            && let Ok(line) = &line
            && let Event::Error(error) = &line.event
            && error.retry == Some(true)
            && error.code.as_deref() != Some("busy")
        {
            self.retry_wait = true;
            self.errors
                .push((self.agent.turns.len(), error.sentence.clone()));
        }
        let result = self.agent.apply(line);
        if self.agent.step != AgentStep::Waiting {
            self.offered = true;
            self.retry_wait = false;
        }
        if let AgentStep::NeedsConsent(consent) = &self.agent.step {
            self.caption = Some(format!(
                "{} · {}",
                consent.model,
                provider_name(&consent.provider)
            ));
        }
        result
    }

    pub fn process_ended(&mut self, exit_code: Option<i32>) {
        self.agent.process_ended(exit_code);
        self.offered = true;
        self.retry_wait = false;
    }

    pub fn column(&self) -> Column {
        let mut entries = Vec::new();
        let mut errors = self.errors.iter().peekable();
        let mut append_errors = |index, entries: &mut Vec<Entry>| {
            while errors.peek().is_some_and(|(at, _)| *at == index) {
                if let Some((_, words)) = errors.next() {
                    entries.push(Entry::Error(words.clone()));
                }
            }
        };
        append_errors(0, &mut entries);
        for (index, turn) in self.agent.turns.iter().enumerate() {
            if let Some(question) = &turn.question {
                entries.push(Entry::Question(question.clone()));
            }
            entries.extend(turn.answer.parts.iter().map(|part| match part {
                AnswerPart::Text { markdown, closed } => Entry::Text {
                    markdown: markdown.clone(),
                    writing: !closed,
                },
                AnswerPart::Command(row) => Entry::Command {
                    command: row.command.clone(),
                    ending: match row.status {
                        CommandStatus::Running
                            if row.fix.as_ref().is_some_and(|fix| {
                                matches!(fix.confirmation, Confirmation::Waiting { .. })
                            }) =>
                        {
                            Ending::Confirming
                        }
                        CommandStatus::Running => Ending::Running,
                        CommandStatus::Ended { exit_code: Some(0) } => Ending::Done,
                        CommandStatus::Ended { .. } => Ending::Failed,
                    },
                },
            }));
            append_errors(index + 1, &mut entries);
        }
        if let Some(card) = self.card() {
            entries.push(Entry::Card(card));
        }
        let can_ask = self.allows(&AgentInput::Ask { text: "" });
        let can_stop = self.allows(&AgentInput::Stop);
        Column {
            caption: self.caption.clone(),
            entries,
            show_box: self.offered,
            typing: can_ask || can_stop || self.retry_wait,
            can_ask,
            can_stop,
            suggest: can_ask && !self.asked,
        }
    }

    fn card(&self) -> Option<Card> {
        match &self.agent.step {
            AgentStep::NeedsSetup { download_bytes } => Some(Card::Setup {
                size: download_bytes.map(|bytes| format!("The download is {} MB.", mb(bytes))),
                progress: None,
            }),
            AgentStep::SettingUp {
                done_bytes,
                total_bytes,
            } => Some(Card::Setup {
                size: total_bytes.map(|bytes| format!("The download is {} MB.", mb(bytes))),
                progress: Some(progress(*done_bytes, *total_bytes)),
            }),
            AgentStep::NeedsSignin(signin) => Some(Card::Signin {
                command: signin.terminal_command.clone(),
                providers: signin
                    .api_key_providers
                    .iter()
                    .map(|id| Provider {
                        id: id.clone(),
                        name: provider_name(id),
                    })
                    .collect(),
                refusal: signin.sentence.clone(),
            }),
            AgentStep::NeedsConsent(consent) => Some(Card::Consent {
                destination: format!(
                    "That text goes to {}, the provider you signed in with. Nothing is sent until you start.",
                    provider_name(&consent.provider),
                ),
                preview: Preview {
                    path: consent.text_path.clone(),
                    bytes: consent.bytes,
                },
            }),
            AgentStep::Ended => Some(Card::Ended {
                declined: matches!(
                    self.agent.run.completion,
                    Completion::Ended {
                        outcome: AgentOutcome::ConsentDeclined,
                        ..
                    }
                ),
            }),
            AgentStep::Waiting | AgentStep::Ready | AgentStep::Answering => None,
        }
    }
}

fn mb(bytes: u64) -> String {
    let mb = bytes as f64 / 1_000_000.;
    if mb < 10. {
        format!("{mb:.1}")
    } else {
        format!("{mb:.0}")
    }
}

fn progress(done: Option<u64>, total: Option<u64>) -> Progress {
    match done.zip(total).filter(|&(_, total)| total > 0) {
        Some((done, total)) => Progress {
            words: format!("Downloading… {} of {} MB", mb(done), mb(total)),
            fraction: Some((done.min(total), total)),
        },
        None => Progress {
            words: "Setting it up…".into(),
            fraction: None,
        },
    }
}
