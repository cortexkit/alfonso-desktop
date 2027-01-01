//! Reads `ck setup --stream` (`ck.setup.event/v1`): what setup plans, does
//! and asks, and the lines the app writes back on its input. `ck upgrade`
//! writes the same lines with a few of its own ([`upgrade`]). It shares the
//! doctor stream's envelope, its start and end, and its reading of a process
//! that ends without `end` ([`crate::doctor::Run`]). No process lives here.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::doctor::{ErrorEvent, Fields, Line as AnyLine, envelope, nullable, objects, words};

pub mod hub_move;
pub mod inputs;
pub mod join;
pub mod members;
pub mod open_app;
pub mod program;
#[cfg(any(test, feature = "test-support"))]
pub mod samples;
pub mod state;
#[cfg(test)]
mod tests;
pub mod upgrade;
pub mod waiting;

pub const SCHEMA: &str = "ck.setup.event/v1";

pub use members::{Now, Point, Protection};
pub use open_app::InstalledApp;
pub use upgrade::{Ended, Finish, NoChange, Phase};

/// One decoded line of the setup stream.
pub type Line = AnyLine<Event>;

words!(Mode {
    Install = "install",
    Remove = "remove",
    Upgrade = "upgrade",
    OperatorPrompt = "operator_prompt",
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddComputerWay {
    Code,
    SignIn,
}

words!(Action {
    Install = "install",
    Update = "update",
    Keep = "keep",
    Configure = "configure",
    Remove = "remove",
});

words!(PartState {
    Waiting = "waiting",
    Working = "working",
    ModelDownload = "model_download",
    Done = "done",
    Skipped = "skipped",
    // The person said no to it, or closed the window it asked in.
    NotNow = "not_now",
    Limited = "limited",
    Failed = "failed",
});

words!(QuestionKind {
    ConfirmPlan = "confirm_plan",
    Computer = "computer",
    SafetyLevel = "safety_level",
    SearchModels = "search_models",
    SearchUnavailable = "search_unavailable",
    OperatorPrompt = "operator_prompt",
    Components = "components",
    // The two questions of a join ([`join`]).
    ConfirmJoin = "confirm_join",
    ConfirmReport = "confirm_report",
});

words!(Tone { Danger = "danger" });

words!(NoteKind {
    RecoveryKey = "recovery_key",
    JoinComputers = "join_computers",
    SafetyLevel = "safety_level",
    Text = "text",
});

words!(SecretKind {
    RecoveryWords = "recovery_words",
});

// How many choices a question takes. A question without `select` takes
// one; `many` is a checklist answered with every ticked index.
words!(Select { Many = "many" });

/// A question's or a secret request's id, unique within one run, which the
/// answer names again exactly as it came.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Id {
    Number(u64),
    Text(String),
}

impl std::fmt::Display for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Number(number) => write!(f, "{number}"),
            Self::Text(text) => f.write_str(text),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Start {
    pub mode: Mode,
    pub dry_run: bool,
    /// Null on a refusal before setup started.
    #[serde(deserialize_with = "nullable")]
    pub log_path: Option<String>,
    /// The CortexKit release this run installs or removes; null until known.
    #[serde(deserialize_with = "nullable")]
    pub version: Option<String>,
    /// An update's run, which `ck` follows again by this id. Setup's own
    /// runs have none.
    #[serde(default, deserialize_with = "nullable")]
    pub run_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Plan {
    #[serde(deserialize_with = "objects")]
    pub parts: Vec<PlanPart>,
    pub total_download_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PlanPart {
    pub component: String,
    /// The row's label, the part's plain name, such as "Credential Vault".
    pub name: String,
    /// The id of the CortexKit module the part is, such as "claustrum"
    /// ("subconscious" for the daemon); null when the part is no module.
    /// Never shown: the sheet names a part by `name` alone. A `ck` from
    /// before the member existed leaves it out and folded the id into
    /// `name` instead, so an absent one reads as null rather than refusing
    /// the plan over a value the sheet doesn't use.
    #[serde(default, deserialize_with = "nullable")]
    pub module_id: Option<String>,
    pub action: Action,
    /// The version the part will have; null when absent or unknown.
    #[serde(deserialize_with = "nullable")]
    pub version: Option<String>,
    /// The version installed now; null when not installed or unknown.
    #[serde(deserialize_with = "nullable")]
    pub from_version: Option<String>,
    /// The terminal's short phrase for the part, such as "would install".
    pub planned: String,
    pub download_bytes: u64,
    #[serde(deserialize_with = "nullable")]
    pub limit: Option<String>,
    /// What finishing the part's update takes. Only an update's plan says.
    #[serde(default, deserialize_with = "nullable")]
    pub finish: Option<Finish>,
}

/// A part's progress or result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartUpdate {
    pub component: String,
    pub state: PartState,
    /// The working phrase, the result, or the plain reason.
    pub text: String,
    /// Sent with `working` and `model_download`; null when unknown.
    pub done_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    /// Why a part ended `limited`, when `ck` gives a short code such as
    /// `needs_administrator` (this account is no administrator).
    pub reason: Option<String>,
    /// A shell command an administrator can run on this computer to finish
    /// the part, sent with `reason` `needs_administrator`. Only shown and
    /// copied by the app, never run by it.
    pub command: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Question {
    pub id: Id,
    pub kind: QuestionKind,
    pub title: String,
    pub body: Vec<String>,
    /// Which entries of `body` are headings of what follows them, by their
    /// places. None from a `ck` that doesn't mark them.
    #[serde(default, deserialize_with = "members::places")]
    pub headings: Option<Vec<usize>>,
    #[serde(deserialize_with = "objects")]
    pub choices: Vec<Choice>,
    /// The recommended choice's index, or the starting cursor's index for
    /// a checklist. The checklist's ticks come from each choice instead.
    #[serde(default, deserialize_with = "nullable")]
    pub selected: Option<usize>,
    /// The way out's label; null when the question can't be left. Read as
    /// null when absent too (`#[serde(default)]`): the field may be left
    /// out, and a question the reader refused would leave setup waiting on
    /// an answer that never comes.
    #[serde(default, deserialize_with = "nullable")]
    pub leave: Option<String>,
    /// Absent on a question that takes one choice (`#[serde(default)]`:
    /// the contract leaves the field out there rather than sending null).
    #[serde(default, deserialize_with = "nullable")]
    pub select: Option<Select>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Choice {
    pub label: String,
    /// Sentences about the choice. A safety level has two, what it is for
    /// and what that means. A choice whose name says enough leaves it out.
    #[serde(default, deserialize_with = "members::strings")]
    pub detail: Vec<String>,
    #[serde(deserialize_with = "nullable")]
    pub tone: Option<Tone>,
    /// A checklist row's part; whether it is installed now, which says what
    /// a change to it does (add or remove); whether its box starts ticked;
    /// whether it must stay; the rows it needs by index; and its download.
    /// A part installed now that needs one that isn't starts with that need
    /// ticked, so the run repairs it. Absent on other questions' choices, so
    /// each is defaulted rather than required.
    #[serde(default, deserialize_with = "nullable")]
    pub component: Option<String>,
    #[serde(default)]
    pub installed: bool,
    #[serde(default)]
    pub ticked: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub requires: Vec<usize>,
    #[serde(default, deserialize_with = "nullable")]
    pub download_bytes: Option<u64>,
    /// Whether CortexKit suggests this safety level. Only the safety
    /// question marks one, and a `ck` from before the mark sends none.
    #[serde(default, deserialize_with = "members::truth")]
    pub recommended: bool,
    /// How this safety level stands to the computer's settings now. Absent
    /// or null on a level that is neither theirs nor the closest, on every
    /// level of a computer set up for the first time, and from an older `ck`.
    #[serde(default, deserialize_with = "members::now")]
    pub now: Option<Now>,
    /// What this safety level means here, by module. Only the safety
    /// question has it, and an older `ck` sends none.
    #[serde(default, deserialize_with = "members::points")]
    pub points: Vec<Point>,
    /// Every setting this safety level writes, as the settings file words
    /// it. Absent from an older `ck`, and empty when it can't be listed.
    #[serde(default, deserialize_with = "members::strings")]
    pub every_setting: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SecretRequest {
    pub id: Id,
    pub kind: SecretKind,
    pub title: String,
    pub body: Vec<String>,
    pub word_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SummaryNote {
    pub kind: NoteKind,
    pub text: String,
    /// Sentences under `text`, such as what the safety level means. Most
    /// notes are one sentence and leave it out.
    #[serde(default, deserialize_with = "members::strings")]
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Summary {
    #[serde(deserialize_with = "nullable")]
    pub settings_path: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub log_path: Option<String>,
    /// Whether settings protection is on, after a run that ended well. None
    /// from a `ck` that doesn't say.
    #[serde(default, deserialize_with = "members::protection")]
    pub settings_protection: Option<Protection>,
}

/// The error codes the contract names. Any other code is read by its
/// sentence and `retry`.
pub const BAD_COMMAND: &str = "bad_command";
/// This Mac's macOS is older than CortexKit supports. Nothing is downloaded
/// or changed and `retry` is false: starting again can't help until macOS
/// itself is updated. Setup and an update both refuse with this code.
pub const MACOS_TOO_OLD: &str = "macos_too_old";

/// Bytes received by the small installer before it starts the full setup.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub struct Download {
    pub done_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Download(Download),
    Start(Start),
    Plan(Plan),
    Part(PartUpdate),
    Waiting(waiting::Waiting),
    WaitingOver {
        module_id: String,
    },
    /// Says only what every line may carry ([`Line::can_stop`]): whether the
    /// update can still be stopped changed between two other lines.
    CanStop,
    Question(Question),
    /// A system prompt `ck` itself raises is about to show.
    Prompt {
        sentence: String,
    },
    PromptEnd,
    /// An update has come to its next stage. Stages can repeat.
    Phase {
        phase: Phase,
        /// What the stage does, as a sentence the person reads.
        text: String,
        /// How much of the stage is through, and how much there is. Only a
        /// backup says it, from CortexKit 0.25.69 on.
        bytes: Option<(u64, u64)>,
    },
    SecretNeeded(SecretRequest),
    /// The parts needed for adding this computer are available. The code
    /// itself comes from the account program, not from Setup.
    AddComputer(AddComputerWay),
    Notice {
        text: String,
    },
    SummaryNote(SummaryNote),
    /// `reason` comes only from an update.
    NothingChanged {
        reason: Option<NoChange>,
    },
    Stopping,
    Summary(Summary),
    Error(ErrorEvent),
    End {
        exit_code: i32,
        /// Only a first install run by the small downloaded Alfonso names
        /// the app it placed.
        installed_app: Option<InstalledApp>,
        /// How an update ended. Setup's own end has none.
        upgrade: Option<Ended>,
    },
    Unknown {
        kind: String,
        fields: Map<String, Value>,
    },
}

/// Decodes one stdout line of `ck setup --stream`.
pub fn decode_line(bytes: &[u8]) -> Line {
    let mut can_stop = None;
    let mut line = envelope(SCHEMA, bytes, |kind, mut fields, unreadable| {
        can_stop = fields.0.remove("can_stop").map(|value| {
            value.as_bool().unwrap_or_else(|| {
                unreadable.push("can_stop");
                false
            })
        });
        event(kind, fields)
    });
    if let Ok(line) = &mut line {
        line.can_stop = can_stop;
    }
    line
}

pub(crate) fn event(kind: String, mut fields: Fields) -> serde_json::Result<Event> {
    Ok(match kind.as_str() {
        "download" => Event::Download(fields.decode()?),
        "start" => Event::Start(fields.decode()?),
        "plan" => Event::Plan(fields.decode()?),
        "part" => Event::Part(part(fields)?),
        "waiting" => Event::Waiting(fields.decode()?),
        "waiting_over" => Event::WaitingOver {
            module_id: fields.take("module_id")?,
        },
        "can_stop" => Event::CanStop,
        "question" => Event::Question(fields.decode()?),
        "prompt" => Event::Prompt {
            sentence: fields.take("sentence")?,
        },
        "prompt_end" => Event::PromptEnd,
        "phase" => Event::Phase {
            phase: fields.take("phase")?,
            text: fields.take("text")?,
            bytes: fields
                .optional::<u64>("done_bytes")?
                .zip(fields.optional::<u64>("total_bytes")?)
                .filter(|(done, total)| *total > 0 && done <= total),
        },
        "secret_needed" => Event::SecretNeeded(fields.decode()?),
        "add_computer" => match fields.optional::<String>("way")?.as_deref() {
            Some("code") => Event::AddComputer(AddComputerWay::Code),
            Some("sign_in") => Event::AddComputer(AddComputerWay::SignIn),
            _ => Event::Unknown {
                kind,
                fields: Map::new(),
            },
        },
        "notice" => Event::Notice {
            text: fields.take("text")?,
        },
        "summary_note" => Event::SummaryNote(fields.decode()?),
        "nothing_changed" => Event::NothingChanged {
            reason: fields.optional("reason")?,
        },
        "stopping" => Event::Stopping,
        "summary" => Event::Summary(fields.decode()?),
        "error" => Event::Error(ErrorEvent {
            code: Some(fields.take("code")?),
            sentence: fields.take("sentence")?,
            retry: Some(fields.take("retry")?),
            recovered: fields.optional::<String>("recovered")?.is_some(),
        }),
        "end" => Event::End {
            exit_code: fields.take("exit_code")?,
            installed_app: fields
                .optional("installed_app")?
                .and_then(InstalledApp::read),
            upgrade: fields.optional("upgrade")?.and_then(Ended::read),
        },
        _ => Event::Unknown {
            kind,
            fields: fields.0,
        },
    })
}

/// What the app's own log keeps of an `event` read from `line`: an error, a
/// part that failed, and where `ck` writes its own log. The exit code alone
/// says nothing of the reason once the window is closed.
pub fn log_note(event: &Event, line: &[u8]) -> Option<String> {
    match event {
        Event::Error(error) => {
            // `ck` may add a detail no page shows, so it is taken as it came.
            let detail = serde_json::from_slice::<serde_json::Value>(line)
                .ok()
                .and_then(|mut line| line.get_mut("detail").map(serde_json::Value::take))
                .filter(|detail| !detail.is_null())
                .map_or_else(String::new, |detail| format!(", detail {detail}"));
            let code = error.code.as_deref().unwrap_or("no code");
            Some(format!("error {code}: {:?}{detail}", error.sentence))
        }
        Event::Part(part) if part.state == PartState::Failed => {
            Some(format!("{} failed: {:?}", part.component, part.text))
        }
        Event::Start(Start { log_path, .. }) | Event::Summary(Summary { log_path, .. }) => {
            log_path.as_ref().map(|path| format!("its log is {path:?}"))
        }
        _ => None,
    }
}

fn part(mut fields: Fields) -> serde_json::Result<PartUpdate> {
    let component = fields.take("component")?;
    let state: PartState = fields.take("state")?;
    let text = fields.take("text")?;
    // Byte counts come only with the two states that move bytes.
    let (done_bytes, total_bytes) = match state {
        PartState::Working | PartState::ModelDownload => (
            fields.take::<Option<u64>>("done_bytes")?,
            fields.take::<Option<u64>>("total_bytes")?,
        ),
        _ => (None, None),
    };
    Ok(PartUpdate {
        component,
        state,
        text,
        done_bytes,
        total_bytes,
        reason: fields.optional("reason")?,
        command: fields.optional("command")?,
    })
}
