//! Only the installed command knows whether a key opened the vault. Its
//! last event is not a substitute for reading the current computer status.

use std::time::{Duration, Instant};

use crate::stack::machine::stream::{Again, Event, Outcome, Question};

pub const SWITCHING: &str = "Switching to this computer";
pub const SWITCHING_REASON: &str = "Your Fonsos start here as soon as your saved keys are open.";
pub const WORDS_TITLE: &str = "Type your recovery key";
pub const WORDS_REASON: &str = "Your saved keys are here, but what opens them stayed on the old computer. The 24 words of your recovery key open them, too.";
pub const NO_WORDS: &str = "I don’t have the words";
pub const NO_WORDS_NOTE: &str =
    "Without the words, nothing changes, and your Fonsos stay paused here.";
pub const PASSWORD_TITLE: &str = "Type your vault’s password";
pub const PASSWORD_LINK: &str = "Use the vault’s password";
pub const NEEDS_UPDATE: &str = "Update CortexKit first: ck upgrade";
pub const CLOSE_NOTE: &str = "Closing Alfonso keeps your choice.";

const PHASE_DWELL: Duration = Duration::from_millis(400);

pub fn retry_reason(again: Again) -> &'static str {
    match again {
        Again::WrongRecoveryKey => {
            "These words don’t open your saved keys. Check each word and its place."
        }
        Again::WrongPassword => {
            "This password doesn’t open your saved keys. Check it and try again."
        }
        Again::StillClosed | Again::Other => "Your saved keys are still closed.",
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Notice {
    pub sentence: String,
    pub update: bool,
    pub use_terminal: bool,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Run {
    start_seen: bool,
    replaces_old: bool,
    pub question: Option<Question>,
    /// The command's id addresses the pipe; each fresh prompt also gets a
    /// local revision so a late edit cannot alter a repeated question.
    pub question_revision: u64,
    /// Keep the masked word fields across the opening-vault phase only.
    /// The fields themselves belong to the window, not to the app-wide run.
    pub keep_fields: bool,
    pub field_generation: u64,
    pub phase: Option<String>,
    pending_phase: Option<(String, Instant)>,
    notice: Option<Notice>,
    pub ended: Option<Outcome>,
}

impl Run {
    pub fn event(&mut self, event: Event, at: Instant) {
        if self.ended.is_some() {
            return;
        }
        match event {
            Event::Start { choice } if !self.start_seen => {
                self.start_seen = true;
                self.replaces_old = choice.as_deref() == Some("replaces_old");
            }
            Event::Phase { phase, text } => {
                self.question = None;
                if phase != "opening_vault" {
                    self.wipe_fields();
                }
                let words = phase_words(&phase, text);
                if self.phase.as_deref() == Some(&words) {
                    self.pending_phase = None;
                } else if self
                    .pending_phase
                    .as_ref()
                    .is_none_or(|(line, _)| line != &words)
                {
                    self.pending_phase = Some((words, at + PHASE_DWELL));
                }
            }
            Event::Question(question) if self.replaces_old && question.opens_vault() => {
                self.pending_phase = None;
                self.keep_fields = true;
                self.question_revision += 1;
                self.question = Some(question);
            }
            Event::Error {
                code,
                sentence,
                next,
            } if code != "bad_command" => {
                let use_terminal = code == "machine_vault_not_opened";
                let sentence = match (use_terminal, next) {
                    (true, Some(command)) => format!("{sentence} In Terminal, run {command}."),
                    (true, None) => format!("{sentence} Finish in Terminal."),
                    _ => sentence,
                };
                self.notice = Some(Notice {
                    sentence,
                    update: code == "machine_vault_too_old",
                    use_terminal,
                });
                self.wipe_fields();
                self.question = None;
            }
            Event::Ended { outcome, text } => {
                self.ended = Some(outcome);
                self.question = None;
                self.wipe_fields();
                self.pending_phase = None;
                if outcome == Outcome::TakenBack
                    && let Some(sentence) = text
                {
                    self.notice = Some(Notice {
                        sentence,
                        update: false,
                        use_terminal: false,
                    });
                }
            }
            _ => {}
        }
    }

    pub fn answered(&mut self, no_key: bool) {
        self.question = None;
        if no_key {
            self.wipe_fields();
        }
    }

    fn wipe_fields(&mut self) {
        if std::mem::take(&mut self.keep_fields) {
            self.field_generation += 1;
        }
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.pending_phase.as_ref().map(|(_, at)| *at)
    }

    pub fn settle(&mut self, now: Instant) -> bool {
        if self.deadline().is_some_and(|at| at <= now) {
            self.phase = self.pending_phase.take().map(|(line, _)| line);
            return true;
        }
        false
    }

    /// A broken pipe ends the prompt as surely as an explicit final event.
    pub fn finish(mut self) -> Option<Notice> {
        self.notice.take()
    }
}

fn phase_words(phase: &str, fallback: String) -> String {
    match phase {
        "verifying" => "Confirm in the window that asks you.",
        "checking_vault" => "Checking whether your saved keys open on this computer…",
        "opening_vault" => "Opening your saved keys…",
        "finishing" => "Taking the old computer’s place…",
        "starting_modules" => "Starting your Fonsos…",
        _ => return fallback,
    }
    .into()
}

#[cfg(test)]
mod tests;
