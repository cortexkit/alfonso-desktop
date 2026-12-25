//! `memories.fit` on Magic Context's `mc-app-read` service: which of a
//! project's memories a newly built context would hold, for one of its
//! Alfonsos (its model counts the tokens) or for any Alfonso at a given
//! limit (Magic Context estimates them). Magic Context runs its own choosing
//! for the read, so the app keeps no copy of the rule.
//!
//! The reply is paged in rank order, and every page repeats the header (the
//! limit, the shared pool, the totals). Each candidate row is read on its
//! own: a row this app can't read is left out and logged, and its
//! neighbours still show. A member the reply leaves out is unknown, never
//! zero or empty; where Magic Context gives `null` a meaning (an unscored
//! importance, a set chosen before it recorded when) that meaning is kept
//! apart from a member that is missing altogether.

use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Failure, Level, Paging, Read, Reply, extend, read, rows};
use crate::wire::{Op, context::SessionRef};

/// The lowest and the highest limit Magic Context takes, in tokens: any
/// whole number from 500 up to the largest a 32-bit count holds.
pub const LOWEST: u32 = 500;
pub const HIGHEST: u32 = u32::MAX;

/// The folder under `fixtures/` with Magic Context's recorded answers to
/// this read, which the tests decode. It is named only here, so moving to a
/// newer sample set changes one line.
#[doc(hidden)]
pub const SAMPLES: &str = "mc-app-read-samples-v41";

/// The read for `project`. Without `budget` Magic Context uses the limit
/// that applies to the project now; without `session` it estimates sizes.
pub fn fit(
    project: &str,
    budget: Option<u32>,
    session: Option<&SessionRef>,
    paging: Paging,
) -> Read<Fit> {
    let mut params = json!({ "project": project });
    if let Some(budget) = budget {
        params["budget_tokens"] = json!(budget);
    }
    if let Some(session) = session {
        params["session"] = json!(session);
    }
    extend(&mut params, paging);
    read(Op::McMemoriesFit, params)
}

/// One page of the answer.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Fit {
    pub project: String,
    /// The session whose model counted the tokens; `None` for an estimate.
    pub session: Option<SessionRef>,
    pub limit: Limit,
    pub tokenizer: Tokenizer,
    pub pool: Pool,
    pub used_tokens: Used,
    pub counts: Counts,
    pub mural: Mural,
    pub memory: Switch,
    /// When the session's present set was chosen. Magic Context sends it
    /// only with a session; see [`Current`].
    #[serde(default, deserialize_with = "present")]
    pub current: Option<Option<Current>>,
    #[serde(deserialize_with = "rows")]
    pub candidates: Vec<Candidate>,
    pub next: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Limit {
    pub tokens: u64,
    pub source: LimitSource,
}

/// Where the limit came from. It is a setting for the person, a workspace
/// or a project, never one session's.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LimitSource {
    /// The `budget_tokens` the read asked for.
    Override,
    Setting,
    /// Magic Context doesn't know the project's folder right now (it learns
    /// it when one of the project's chats starts and forgets it on a
    /// restart), so a limit set for the project alone can't apply and the
    /// limit is the wider setting.
    SettingWithoutProjectFolder,
    #[serde(untagged)]
    Other(String),
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Tokenizer {
    pub kind: TokenizerKind,
    pub model: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TokenizerKind {
    /// Counted with the session model's own tokens.
    Exact,
    /// No model to count with; sizes are Magic Context's estimate.
    Estimate,
    #[serde(untagged)]
    Other(String),
}

/// The one pool the memories about the person, the workspace's and the
/// project's share: the limit plus a fixed part for what the Alfonso knows
/// about the person. Each level has a guaranteed minimum.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Pool {
    pub total_tokens: u64,
    pub profile_fixed_tokens: u64,
    pub minimum_tokens: Levels,
    /// Room kept for the short list of memories added or changed after the
    /// set was chosen.
    pub updates_allowance_tokens: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Levels {
    pub global: u64,
    pub workspace: u64,
    pub project: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Used {
    pub global: u64,
    pub workspace: u64,
    pub project: u64,
    pub total: u64,
}

/// How many candidates are in each state across every page. A count the
/// reply leaves out is unknown, not zero.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Counts {
    #[serde(default)]
    pub shown: Option<u64>,
    #[serde(default)]
    pub left_out: Option<u64>,
    #[serde(default)]
    pub on_mural: Option<u64>,
    /// Expired or replaced memories, which are never listed.
    #[serde(default)]
    pub hidden: Option<u64>,
}

/// Whether memories left out can show as cues on the memory picture.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mural {
    Drawn,
    Off,
    /// The session's model doesn't take pictures.
    ModelWithoutImages,
    /// No session, so no model to ask.
    ModelUnknown,
    #[serde(untagged)]
    Other(String),
}

/// Whether Magic Context gives the project's Alfonsos memories at all.
/// Off answers no candidates.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Switch {
    On,
    Off,
    #[serde(untagged)]
    Other(String),
}

/// The session's present set. `chosen_at_ms` is `None` for a context built
/// before Magic Context recorded when, so the time isn't known yet.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Current {
    #[serde(default, deserialize_with = "present")]
    pub chosen_at_ms: Option<Option<i64>>,
}

impl Current {
    /// When the set was chosen, if Magic Context knows.
    pub fn chosen_at(&self) -> Option<i64> {
        self.chosen_at_ms.flatten()
    }
}

/// One memory in rank order. Headings and wrappers are charged to the first
/// memory that needs them, so `tokens` can be more than its words alone.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Candidate {
    pub id: u64,
    pub level: Level,
    pub category: String,
    /// `Some(None)` is a memory Magic Context hasn't scored; `None` is a
    /// reply that left the member out, so whether it has one is unknown.
    #[serde(default, deserialize_with = "present")]
    pub importance: Option<Option<i64>>,
    pub tokens: u64,
    pub state: State,
    /// The memory's words. When a ranking leaves them out, the app reads
    /// them with `memories.get` instead.
    #[serde(default)]
    pub text: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// In the context.
    Shown,
    /// Didn't fit in what was left.
    LeftOut,
    /// Didn't fit as words, but shows as a cue on the memory picture.
    OnMural,
    #[serde(untagged)]
    Other(String),
}

/// Keeps a member that is present, `null` included, apart from one that is
/// missing: with `#[serde(default)]` a missing member is `None`, a `null`
/// one `Some(None)`.
fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// Why the read gave no page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FitFailure {
    /// Magic Context is still ranking a large project and keeps at it; ask
    /// again after this many milliseconds. Not an error to show.
    NotReady {
        retry_after_ms: u64,
    },
    /// A memory changed between pages, so the cursor no longer holds; start
    /// again from the first page.
    StaleCursor,
    /// No session of the project has been set up with Magic Context.
    UnknownProject {
        message: String,
    },
    /// The limit asked for is outside what Magic Context takes.
    InvalidBudget {
        message: String,
    },
    /// The session isn't one of the project's Alfonsos with a context of
    /// its own (another project's, or a worker's).
    InvalidSession {
        message: String,
    },
    Other(Failure),
}

impl FitFailure {
    /// The module's own words, for the log.
    pub fn logged(&self) -> String {
        match self {
            Self::NotReady { retry_after_ms } => format!("not ready, retry in {retry_after_ms} ms"),
            Self::StaleCursor => "the cursor no longer holds".into(),
            Self::UnknownProject { message }
            | Self::InvalidBudget { message }
            | Self::InvalidSession { message } => message.clone(),
            Self::Other(failure) => format!("{failure:?}"),
        }
    }
}

/// How long to wait when Magic Context says it isn't ready but names no
/// time.
const DEFAULT_RETRY_MS: u64 = 2_000;

fn refusal(code: &str, message: &str, detail: Option<&Value>) -> FitFailure {
    let field = detail.and_then(|detail| detail.get("field")?.as_str());
    match (code, field) {
        ("transient", _) => FitFailure::NotReady {
            retry_after_ms: detail
                .and_then(|detail| detail.get("retry_after_ms")?.as_u64())
                .unwrap_or(DEFAULT_RETRY_MS),
        },
        ("bad_cursor", _) => FitFailure::StaleCursor,
        ("project_unknown", _) => FitFailure::UnknownProject {
            message: message.into(),
        },
        ("invalid_params", Some("budget_tokens")) => FitFailure::InvalidBudget {
            message: message.into(),
        },
        ("invalid_params", Some("session")) => FitFailure::InvalidSession {
            message: message.into(),
        },
        _ => FitFailure::Other(Failure::refusal(code, message)),
    }
}

/// Reads the answer to `read`: a page, or why there is none. A refusal can
/// arrive as the module's error frame or as an `{"error": …}` body; a page
/// comes wrapped in `{"result": …}`, as every `mc-app-read` reply does.
pub fn answer(
    read: &Read<Fit>,
    answer: Result<Vec<u8>, CallError>,
) -> Result<Reply<Fit>, FitFailure> {
    let bytes = match answer {
        Ok(bytes) => bytes,
        Err(CallError::Module(body)) => {
            return Err(refusal(&body.code, &body.message, body.detail.as_ref()));
        }
        Err(other) => return Err(FitFailure::Other(Failure::from_call(&other))),
    };
    #[derive(Deserialize)]
    struct ErrorBody {
        code: String,
        message: String,
        #[serde(default)]
        detail: Option<Value>,
    }
    #[derive(Deserialize)]
    struct Refused {
        error: ErrorBody,
    }
    if let Ok(Refused { error }) = serde_json::from_slice::<Refused>(&bytes) {
        return Err(refusal(&error.code, &error.message, error.detail.as_ref()));
    }
    read.decode(&bytes).map_err(FitFailure::Other)
}

#[cfg(test)]
mod tests;
