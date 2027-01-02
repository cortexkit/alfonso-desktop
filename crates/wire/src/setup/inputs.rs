//! What the app starts `ck setup` with, and the lines it writes on setup's
//! input. The caller owns the process and its pipes.

use std::fmt;

use serde::Serialize;
use zeroize::Zeroizing;

use crate::doctor::inputs::encode_line;
pub use crate::doctor::inputs::{InputError, StdinLine};

use super::Id;

/// The ways the app starts setup: one for each of Settings' rows, one only
/// Alfonso Setup has, and one for this computer's own check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Entry {
    /// Asks setup's questions again: `ck setup --stream`.
    RunAgain,
    /// Lists the parts to tick or untick first: `ck setup --stream --choose`.
    Choose,
    /// Installs Alfonso itself, or puts it right again:
    /// `ck setup alfonso-desktop --stream`. It keeps an intact Alfonso and
    /// replaces a damaged one. Alfonso Setup offers it on a computer that
    /// has CortexKit already.
    Alfonso,
    /// Sets up only the part that lets this computer ask whether it's the
    /// person: `ck setup operator-prompt --stream`. Always runs the
    /// installed `ck`, never a fetched one.
    OperatorPrompt,
}

/// Which `ck` the app starts. One is never tried in place of the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ck {
    /// The current one, which Alfonso Setup fetches for a first install.
    Fetched,
    /// The one CortexKit's setup installed, at the place it puts it.
    Installed,
}

/// The `ck` that carries out `entry` and its arguments. `setup_program` is
/// whether this is Alfonso Setup, which installs CortexKit with the `ck` it
/// fetched; adding or repairing Alfonso, and setting up this computer's check,
/// are for the CortexKit already there.
pub fn command(
    setup_program: bool,
    entry: Entry,
    parent_window: Option<usize>,
) -> (Ck, Vec<String>) {
    if setup_program && !matches!(entry, Entry::Alfonso | Entry::OperatorPrompt) {
        (Ck::Fetched, bootstrap_args(parent_window))
    } else {
        (Ck::Installed, args(entry, parent_window))
    }
}

impl Entry {
    /// How the input gate names this entry's start.
    pub fn name(self) -> &'static str {
        match self {
            Self::RunAgain => "run_again",
            Self::Choose => "choose",
            Self::Alfonso => "alfonso",
            Self::OperatorPrompt => "operator_prompt",
        }
    }
}

/// The arguments after the installed `ck`'s path. `parent_window` is the
/// app window's handle on Windows, which parents the system prompts `ck`
/// raises itself; other systems pass none.
pub fn args(entry: Entry, parent_window: Option<usize>) -> Vec<String> {
    let mut argv = vec!["setup".to_owned()];
    match entry {
        Entry::Alfonso => argv.push(super::open_app::APP.into()),
        Entry::OperatorPrompt => argv.push("operator-prompt".into()),
        Entry::RunAgain | Entry::Choose => {}
    }
    argv.push("--stream".into());
    if entry == Entry::Choose {
        argv.push("--choose".into());
    }
    parent_arg(&mut argv, parent_window);
    argv
}

/// The arguments the setup program ([`super::program`]) starts the `ck` it
/// fetched with. `--bootstrap-desktop` tells that `ck` it runs before
/// CortexKit is installed, for a person who wants Alfonso as well, which a
/// plain `ck setup` leaves out.
pub fn bootstrap_args(parent_window: Option<usize>) -> Vec<String> {
    let mut argv = args(Entry::RunAgain, None);
    argv.push("--bootstrap-desktop".into());
    parent_arg(&mut argv, parent_window);
    argv
}

pub(super) fn parent_arg(argv: &mut Vec<String>, parent_window: Option<usize>) {
    if let Some(handle) = parent_window {
        argv.extend(["--parent-window".into(), handle.to_string()]);
    }
}

/// The recovery words as typed or pasted, joined by single spaces. Neither
/// copied by `Clone` nor shown by debug formatting, and wiped when dropped.
pub struct RecoveryWords {
    words: Zeroizing<String>,
    count: usize,
}

impl RecoveryWords {
    /// Joins what the person typed in each field. A field may hold several
    /// words, as a paste of all of them in one field does.
    pub fn from_fields<'a>(fields: impl IntoIterator<Item = &'a str> + Clone) -> Self {
        let words = || fields.clone().into_iter().flat_map(str::split_whitespace);
        // Size the buffer first so joining leaves no partial copies behind.
        let size = words().map(|word| word.len() + 1).sum::<usize>();
        let mut joined = Zeroizing::new(String::with_capacity(size));
        let mut count = 0;
        for word in words() {
            if count > 0 {
                joined.push(' ');
            }
            joined.push_str(word);
            count += 1;
        }
        Self {
            words: joined,
            count,
        }
    }

    /// How many words there are.
    pub fn count(&self) -> usize {
        self.count
    }

    /// The words, joined, for a request body that erases itself.
    pub(crate) fn as_str(&self) -> &str {
        &self.words
    }
}

impl fmt::Debug for RecoveryWords {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RecoveryWords(<{} redacted>)", self.count)
    }
}

/// A line the app writes on setup's input.
#[derive(Debug)]
pub enum Input<'a> {
    /// The choice picked on a question that takes one, or none to leave it.
    Answer { id: &'a Id, choice: Option<usize> },
    /// Every ticked row of a checklist, or none to leave it.
    Choices {
        id: &'a Id,
        choices: Option<&'a [usize]>,
    },
    /// The recovery words, or none to skip them.
    Words {
        id: &'a Id,
        words: Option<RecoveryWords>,
    },
    /// Stops setup as Ctrl+C does in a terminal.
    Stop,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Object<'a> {
    Answer {
        #[serde(rename = "type")]
        kind: &'static str,
        id: &'a Id,
        choice: Option<usize>,
    },
    Choices {
        #[serde(rename = "type")]
        kind: &'static str,
        id: &'a Id,
        choices: Option<&'a [usize]>,
    },
    Words {
        #[serde(rename = "type")]
        kind: &'static str,
        id: &'a Id,
        words: Option<&'a str>,
    },
    Stop {
        #[serde(rename = "type")]
        kind: &'static str,
    },
}

/// Encodes `input` once into a buffer that is wiped when dropped. Debug
/// formatting never shows it, as a line may hold the recovery words.
pub fn stdin_line(input: &Input<'_>) -> Result<StdinLine, InputError> {
    let object = match input {
        Input::Answer { id, choice } => Object::Answer {
            kind: "answer",
            id,
            choice: *choice,
        },
        Input::Choices { id, choices } => Object::Choices {
            kind: "answer",
            id,
            choices: *choices,
        },
        Input::Words { id, words } => Object::Words {
            kind: "secret",
            id,
            words: words.as_ref().map(|words| words.words.as_str()),
        },
        Input::Stop => Object::Stop { kind: "stop" },
    };
    encode_line(&object)
}
