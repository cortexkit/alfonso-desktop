//! Prefrontal's import of chats and project knowledge from Magic Context
//! 0.49 (`import.start`, `import.retry`, `import.status`, `import.list` and
//! `import.watch`). One press on Import starts a run; Prefrontal then makes
//! each Alfonso and brings its chat over row by row, and the app follows
//! the run while its sheet is open. A failed row stops alone, and its Try
//! again is one more press.
//!
//! Prefrontal admits these operations only from the desktop app's own
//! routes. Unary replies come wrapped in `{"result": …}` and watch frames
//! bare, as Prefrontal's other operations send them.
//!
//! The shapes here follow Prefrontal's samples recorded from its real
//! handlers, pinned byte for byte in `fixtures/import-run-app-v1`, which the
//! tests decode. A watch frame also carries a `kind` (`resync`, `row` or
//! `import`); the decoder reads a frame by the member it carries instead, so
//! a kind this app doesn't know costs nothing. Step names, stop codes, row
//! and run states are open sets: a word this app doesn't know is kept as it
//! came and shown as itself.

use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::Op;
use super::agent_details::{Failure, Request, reply};
use super::head_model::Selection;

/// A chat as Magic Context's scan names it: its harness (`opencode2`, `pi`
/// or `oh-my-pi`) and the harness's own id.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
pub struct ChatRef {
    pub harness: String,
    pub session: String,
}

/// A new avatar: one of the avatar library's types and the genome drawn
/// for it, with the generator version when known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewAvatar {
    pub kind: String,
    pub genome: std::sync::Arc<[u8]>,
    pub version: Option<u32>,
}

impl NewAvatar {
    /// Check the types and byte lengths accepted by Fonsos and Projects
    /// independently of the library that supplies the picker's choices.
    #[cfg(any(test, feature = "test-support"))]
    pub fn importable(&self) -> bool {
        match self.kind.as_str() {
            "creature.classic" => self.genome.len() == 1_024,
            "creature.wild"
            | "creature.wild-plus"
            | "creature.sprouts"
            | "creature.pixel-critters"
            | "creature.knitted-toys"
            | "creature.folded-paper"
            | "creature.small-robots"
            | "creature.drawn-heads" => self.genome.len() == 16_384,
            _ => false,
        }
    }

    /// The `avatar` member as `import.start` and `agent.hire` both take it:
    /// the type, the genome in lowercase hex, and its generator version.
    pub fn wire(&self) -> Value {
        let mut avatar = json!({"type": self.kind, "genome": hex::encode(&self.genome)});
        if let Some(version) = self.version {
            avatar["version"] = json!(version);
        }
        avatar
    }
}

/// One Alfonso an import makes: the chat it continues, the folder that chat
/// works in, its name (whose capitals are its tag, its handle in rooms and
/// messages), its model and its avatar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewAlfonso {
    pub chat: ChatRef,
    /// The chat's own folder, as Magic Context's scan gives it. Prefrontal
    /// refuses a start whose Alfonso names no absolute folder.
    pub folder: String,
    pub name: String,
    /// With its effort, and with its speed only for a Prefrontal that takes
    /// one ([`MODEL_SERVICE_TIER`]).
    pub model: Selection,
    pub avatar: NewAvatar,
}

/// The chats of one project of an import, as the Alfonsos they become.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectChats {
    pub head: NewAlfonso,
    pub hires: Vec<NewAlfonso>,
}

/// What a Prefrontal that takes a project without a chat, for its memories
/// and notes only, declares in its manifest. An older one refuses such a
/// project with `invalid_params`.
pub const KNOWLEDGE_ONLY: &str = "import-knowledge-only/v1";

/// What a Prefrontal declares that takes a `service_tier` in the model of an
/// import's Fonso. An older one refuses it with `invalid_params`.
pub const MODEL_SERVICE_TIER: &str = "import-model-service-tier/v1";

/// What a module declares that brings an old project's memories by the id Magic
/// Context gives it ([`ProjectStart::old_projects`]). An older one refuses the
/// member with `invalid_params`.
pub const OLD_PROJECTS: &str = "import-old-projects/v1";

/// One project of an import: the project, already registered in a workspace,
/// and the chats it comes with. Without chats only its memories, notes and
/// indexed commits come, and no Alfonso is made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectStart {
    pub project_id: String,
    pub chats: Option<ProjectChats>,
    /// The old projects whose memories and notes come into this one although
    /// none of its folders leads to them, by Magic Context's ids. At most 200,
    /// each in one project of the import only.
    pub old_projects: Vec<String>,
}

fn alfonso(one: &NewAlfonso) -> Value {
    json!({
        "chat": {"harness": one.chat.harness, "session": one.chat.session},
        "folder": one.folder,
        "name": one.name,
        // The tag is the name in capitals, as Prefrontal's own sample of an
        // accepted start has it; Prefrontal needs it non-blank and at most
        // 256 bytes, and not unique.
        "tag": one.name.to_uppercase(),
        "model": one.model,
        "avatar": one.avatar.wire(),
    })
}

/// The start of an import under `key`, which one press on Import
/// authorises. Prefrontal answers the same key with the same body with the
/// same run, so an answer lost on its way can be asked for again.
pub fn start(key: &str, projects: &[ProjectStart]) -> Request {
    let projects: Vec<Value> = projects
        .iter()
        .map(|project| {
            let mut entry = match &project.chats {
                Some(chats) => json!({
                    "projectId": project.project_id,
                    "head": alfonso(&chats.head),
                    "hires": chats.hires.iter().map(alfonso).collect::<Vec<_>>(),
                }),
                // Prefrontal refuses hires without a head.
                None => json!({"projectId": project.project_id}),
            };
            if !project.old_projects.is_empty() {
                entry["oldProjects"] = json!(project.old_projects);
            }
            entry
        })
        .collect();
    Request::new(
        Op::CoreImportStart,
        key,
        json!({"requestKey": key, "projects": projects}),
    )
}

/// Prefrontal's answer to an accepted start.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Started {
    #[serde(rename = "importId")]
    pub import_id: String,
}

/// Why Prefrontal didn't start an import: its code, its own sentence, and
/// the project or run the refusal names, when it names one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartFailure {
    Refused {
        code: String,
        /// Prefrontal's sentence for the refusal, kept for diagnostics.
        message: String,
        project: Option<String>,
        import: Option<String>,
        cannot_ask: bool,
    },
    Unanswered,
}

/// An accepted start, or Prefrontal's refusal: `import_in_progress` names
/// the run already going, and `project_not_found` and `project_head_pending`
/// name the project.
pub fn start_reply(result: Result<Vec<u8>, CallError>) -> Result<Started, StartFailure> {
    let named = |detail: Option<&Value>, member: &str| {
        detail
            .and_then(|detail| detail.get(member))
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let refused = match &result {
        Err(CallError::Module(refusal)) => Some((
            refusal.message.clone(),
            named(refusal.detail.as_ref(), "projectId"),
            named(refusal.detail.as_ref(), "importId"),
        )),
        _ => None,
    };
    reply(Op::CoreImportStart, result).map_err(|failure| match (failure, refused) {
        (Failure::Refused(code), Some((message, project, import))) => StartFailure::Refused {
            code,
            message,
            project,
            import,
            cannot_ask: false,
        },
        (Failure::CannotAsk, Some((message, project, import))) => StartFailure::Refused {
            code: super::projects::PRESENCE_UNAVAILABLE.into(),
            message,
            project,
            import,
            cannot_ask: true,
        },
        _ => StartFailure::Unanswered,
    })
}

/// Starting row `row` of run `import` again from its failed step, which one
/// press on its Try again authorises. Only include the replacements the
/// sheet allows for the stop.
pub fn retry(
    import: &str,
    row: &str,
    name: Option<&str>,
    tag: Option<&str>,
    model: Option<&RetryModel>,
) -> Request {
    let mut params = json!({"importId": import, "rowId": row});
    if let Some(name) = name {
        params["name"] = json!(name);
    }
    if let Some(tag) = tag {
        params["tag"] = json!(tag);
    }
    if let Some(model) = model {
        params["model"] = json!(model);
    }
    Request::new(Op::CoreImportRetry, row, params)
}

/// Why Try again didn't go: Prefrontal's code and its own sentence, or no
/// answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RetryFailure {
    Refused {
        code: String,
        message: String,
        cannot_ask: bool,
    },
    Unanswered,
}

impl RetryFailure {
    /// Whether the row may be going on all the same, which only a read of
    /// the import can tell. Prefrontal starts the row before it answers, so an
    /// answer that got lost says nothing of it, nor does a store that failed,
    /// which can be the read after the start; and a row that "hasn't stopped"
    /// is one that an earlier try started or that is done by now.
    pub fn may_go_on(&self) -> bool {
        match self {
            Self::Unanswered => true,
            Self::Refused { code, .. } => {
                matches!(code.as_str(), "row_not_failed" | "store_unavailable")
            }
        }
    }
}

/// What a read of the import says of row `row`'s Try again after a failure
/// that [may have started it](RetryFailure::may_go_on): it went through
/// unless the row still stands as stopped.
pub fn retry_went_through(run: &Run, row: &str) -> bool {
    run.rows
        .iter()
        .find(|one| one.row_id == row)
        .is_none_or(|one| one.state != RowState::Failed)
}

/// The row as Try again left it, which Prefrontal sends under `row`, or a
/// refusal such as `row_not_failed`, `row_not_retryable` or
/// `name_not_allowed`.
pub fn retry_reply(result: Result<Vec<u8>, CallError>) -> Result<Row, RetryFailure> {
    #[derive(Deserialize)]
    struct Held {
        row: Row,
    }
    let refused = match &result {
        Err(CallError::Module(refusal)) => Some(refusal.message.clone()),
        _ => None,
    };
    reply::<Held>(Op::CoreImportRetry, result)
        .map(|held| held.row)
        .map_err(|failure| match (failure, refused) {
            (Failure::Refused(code), Some(message)) => RetryFailure::Refused {
                code,
                message,
                cannot_ask: false,
            },
            (Failure::CannotAsk, Some(message)) => RetryFailure::Refused {
                code: super::projects::PRESENCE_UNAVAILABLE.into(),
                message,
                cannot_ask: true,
            },
            _ => RetryFailure::Unanswered,
        })
}

/// One read of run `import`.
pub fn status(import: &str) -> Request {
    Request::new(Op::CoreImportStatus, import, json!({"importId": import}))
}

pub fn status_reply(result: Result<Vec<u8>, CallError>) -> Result<Run, Failure> {
    #[derive(Deserialize)]
    struct Held {
        import: Run,
    }
    reply::<Held>(Op::CoreImportStatus, result).map(|held| held.import)
}

/// The runs Prefrontal holds: the one running first, then the last ten that
/// ended, newest first.
pub fn list() -> Request {
    Request::new(Op::CoreImportList, "", json!({}))
}

pub fn list_reply(result: Result<Vec<u8>, CallError>) -> Result<Vec<Run>, Failure> {
    #[derive(Deserialize)]
    struct Held {
        #[serde(deserialize_with = "readable_list")]
        imports: Vec<Run>,
    }
    reply::<Held>(Op::CoreImportList, result).map(|held| held.imports)
}

pub fn watch_params(import: &str) -> Value {
    json!({"importId": import})
}

/// How a run stands.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RunState {
    Running,
    /// Every row is done.
    Done,
    /// Every row ended, and at least one failed.
    Stopped,
    Other(String),
}

impl RunState {
    /// Whether the run has ended: only `done` and `stopped` end it, so a
    /// word this app doesn't know reads as still going.
    pub fn ended(&self) -> bool {
        matches!(self, Self::Done | Self::Stopped)
    }
}

/// How a row, or one step of it, stands.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RowState {
    Pending,
    /// Waiting on another row, which `waiting_on` names.
    Waiting,
    Running,
    Done,
    Failed,
    Other(String),
}

/// What a row brings: a project's knowledge, or one chat.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RowKind {
    Project,
    Chat,
    Other(String),
}

/// A chat row's place in its project.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Head,
    Hire,
    Other(String),
}

macro_rules! words {
    ($kind:ident { $($word:literal => $variant:ident),* $(,)? }) => {
        impl<'de> Deserialize<'de> for $kind {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                Ok(match String::deserialize(d)?.as_str() {
                    $($word => Self::$variant,)*
                    other => Self::Other(other.into()),
                })
            }
        }
    };
}

words!(RunState { "running" => Running, "done" => Done, "stopped" => Stopped });
words!(RowState {
    "pending" => Pending,
    "waiting" => Waiting,
    "running" => Running,
    "done" => Done,
    "failed" => Failed,
});
words!(RowKind { "project" => Project, "chat" => Chat });
words!(Role { "head" => Head, "hire" => Hire });

/// One step of a row, by Prefrontal's name for it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct Step {
    pub name: String,
    pub state: RowState,
}

/// Why a row stopped. The app words the codes it knows itself, and shows
/// Prefrontal's `message` for the others.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct Stopped {
    pub code: String,
    /// Prefrontal pairs each code with a sentence. A stop without one still
    /// reads.
    #[serde(default)]
    pub message: Option<String>,
    /// Whether Try again can help; a stop that doesn't say offers it.
    #[serde(default)]
    pub retryable: Option<bool>,
    #[serde(
        default,
        rename = "retryWith",
        deserialize_with = "retry_model_offered"
    )]
    pub retry_model: bool,
    /// What the stop names, when it names anything (null otherwise).
    #[serde(default)]
    pub detail: Option<StopDetail>,
    /// Why it stopped, the nearest cause first. An older Prefrontal sends none.
    #[serde(default)]
    pub causes: Vec<StopCause>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct StopCause {
    pub code: String,
}

fn retry_model_offered<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(Value::deserialize(d)?
        .as_array()
        .is_some_and(|choices| choices.iter().any(|choice| choice == "model")))
}

/// A stopped import can replace the model and effort, but not the service tier.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize, serde::Serialize)]
pub struct RetryModel {
    pub provider: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
}

impl From<&Selection> for RetryModel {
    fn from(selection: &Selection) -> Self {
        Self {
            provider: selection.provider.clone(),
            model: selection.model.clone(),
            variant: selection.variant.clone(),
        }
    }
}

/// The members of a stop's detail this app reads; others are passed over.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
pub struct StopDetail {
    /// Only some stops carry a runner code.
    #[serde(default, deserialize_with = "optional_string")]
    pub code: Option<String>,
    /// For `name_conflict`: the Alfonso that already holds the name, by id.
    #[serde(default)]
    pub holder: Option<String>,
    /// For a program that isn't on this computer: the harness it is, by the
    /// name its chats carry.
    #[serde(default, rename = "subject", deserialize_with = "subject_harness")]
    pub harness: Option<String>,
    /// For `persona_install_failed`: why installing the persona's package
    /// stopped, such as `publisher_trust_required`.
    #[serde(default, deserialize_with = "optional_string")]
    pub reason: Option<String>,
    /// For `persona_install_failed`: the persona package that couldn't be
    /// installed, without its version.
    #[serde(default, deserialize_with = "optional_string")]
    pub package: Option<String>,
    /// The model the service couldn't start, which can be absent even when
    /// the row offers another model.
    #[serde(default, deserialize_with = "optional_model")]
    pub model: Option<RetryModel>,
}

fn optional_model<'de, D: Deserializer<'de>>(d: D) -> Result<Option<RetryModel>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).ok())
}

fn subject_harness<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(Value::deserialize(d)?
        .get("harness")
        .and_then(Value::as_str)
        .map(str::to_owned))
}

/// A detail member that is optional and only meaningful as a string. An
/// unfamiliar shape reads as absent rather than failing `StopDetail`, which
/// would cost the row its place in the run or change the service's retry
/// decision.
fn optional_string<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(text) => Some(text),
        _ => None,
    })
}

/// How many memories and notes a project holds once its knowledge came, each
/// where the row names it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Brought {
    pub memories: Option<u64>,
    pub notes: Option<u64>,
}

/// A `brought` of an unexpected shape leaves its counts unknown; the row is
/// still read.
fn brought<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Brought>, D::Error> {
    let value = Value::deserialize(d)?;
    let count = |member: &str| value.get(member).and_then(Value::as_u64);
    Ok(value.is_object().then(|| Brought {
        memories: count("memories"),
        notes: count("notes"),
    }))
}

/// How far converting a chat has got, in messages. Neither is known while the
/// chat waits for another one's conversion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Converting {
    pub done: Option<u64>,
    pub all: Option<u64>,
}

/// A `converting` of an unexpected shape leaves its counts unknown; the row is
/// still read.
fn converting<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Converting>, D::Error> {
    let value = Value::deserialize(d)?;
    let count = |member: &str| value.get(member).and_then(Value::as_u64);
    Ok(value.is_object().then(|| Converting {
        done: count("done_messages"),
        all: count("all_messages"),
    }))
}

/// One row of a run.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub row_id: String,
    pub kind: RowKind,
    /// The project the row belongs to. Every row the contract shows names
    /// it; one that doesn't is shown apart from the projects.
    #[serde(default)]
    pub project_id: Option<String>,
    /// Only a chat row has a role, a name, a chat and an Alfonso.
    #[serde(default)]
    pub role: Option<Role>,
    #[serde(default)]
    pub name: Option<String>,
    /// The tag the Alfonso is made with: the one the start sent, or the one
    /// a Try again replaced it with.
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub chat: Option<ChatRef>,
    /// Null until the row's `create` step has made the Alfonso.
    #[serde(default)]
    pub agent_id: Option<String>,
    /// For a hire under a head the project already had, that head, by
    /// agent id: the head at the start, or the one that took its place
    /// since. Absent for a head, and for a hire under a head this import
    /// makes, which reports to its project's head row.
    #[serde(default)]
    pub supervisor_agent_id: Option<String>,
    pub state: RowState,
    /// The row a waiting row waits on; null otherwise.
    #[serde(default)]
    pub waiting_on: Option<String>,
    /// The step under way. A row without it is shown from its steps.
    #[serde(default)]
    pub step: Option<String>,
    /// One step this app can't read is left out, not the whole row.
    #[serde(default, deserialize_with = "readable_steps")]
    pub steps: Vec<Step>,
    /// Present once the row failed.
    #[serde(default)]
    pub stopped: Option<Stopped>,
    /// Only a project's row has it, once it is done. Older versions of
    /// Prefrontal leave it out.
    #[serde(default, deserialize_with = "brought")]
    pub brought: Option<Brought>,
    /// Whether the computer is installing the package of the persona the
    /// Fonso is made with, which its `create` step waits for. The service
    /// names the package only while that goes on; older ones never do.
    #[serde(default, deserialize_with = "is_present")]
    pub installing: bool,
    /// Only while the row's `prepare` step converts a chat of an older
    /// program. The service leaves it out before and after, and so do older
    /// versions of it.
    #[serde(default, deserialize_with = "converting")]
    pub converting: Option<Converting>,
}

/// Whether a member is there at all, whatever it holds: its form may grow,
/// and one that this app can't read must not cost the row.
fn is_present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    Ok(!Value::deserialize(deserializer)?.is_null())
}

impl Row {
    /// The step under way: the one Prefrontal names, else the first that
    /// hasn't finished.
    pub fn current(&self) -> Option<&str> {
        self.step.as_deref().or_else(|| {
            self.steps
                .iter()
                .find(|step| step.state != RowState::Done)
                .map(|step| step.name.as_str())
        })
    }

    /// The step that failed, when one did.
    pub fn failed(&self) -> Option<&str> {
        self.steps
            .iter()
            .find(|step| step.state == RowState::Failed)
            .map(|step| step.name.as_str())
            .or_else(|| (self.state == RowState::Failed).then(|| self.current())?)
    }
}

/// One import run.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub import_id: String,
    pub state: RunState,
    /// Older reports can omit the time. The import is still identified by ID.
    #[serde(default)]
    pub started_at_ms: Option<i64>,
    /// A running import has no end time yet.
    #[serde(default)]
    pub ended_at_ms: Option<i64>,
    /// One row this app can't read is left out, not the whole run.
    #[serde(deserialize_with = "readable_rows")]
    pub rows: Vec<Row>,
}

fn readable<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned>(
    d: D,
    what: &str,
) -> Result<Vec<T>, D::Error> {
    let values: Option<Vec<Value>> = Option::deserialize(d)?;
    Ok(values
        .unwrap_or_default()
        .into_iter()
        .filter_map(|value| {
            serde_json::from_value(value)
                .inspect_err(|error| log_line!("import run: skipped {what}: {error}"))
                .ok()
        })
        .collect())
}

fn readable_steps<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Step>, D::Error> {
    readable(d, "a step")
}

fn readable_rows<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Row>, D::Error> {
    readable(d, "a row")
}

fn readable_list<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Run>, D::Error> {
    readable(d, "a run")
}

/// One frame of `import.watch`, which Prefrontal sends bare.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// The whole run: first when the watch opens, and again whenever the
    /// run's own state changes.
    Run(Run),
    /// One row after it changed.
    Row(Box<Row>),
    /// A frame this app doesn't know, which it passes over.
    Other,
}

/// A watch frame, read by the member it carries: the whole run under
/// `import` (the first frame, kind `resync`, and each change of the run's
/// own state, kind `import`), or one row under `row` (kind `row`).
pub fn notice(bytes: &[u8]) -> Result<Notice, String> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("an import notice this app cannot read: {error}"))?;
    let read = |member: &str| value.get(member).filter(|one| !one.is_null()).cloned();
    if let Some(run) = read("import") {
        return serde_json::from_value(run)
            .map(Notice::Run)
            .map_err(|error| format!("an import run this app cannot read: {error}"));
    }
    if let Some(row) = read("row") {
        return serde_json::from_value(row)
            .map(|row| Notice::Row(Box::new(row)))
            .map_err(|error| format!("an import row this app cannot read: {error}"));
    }
    Ok(Notice::Other)
}

/// The run the app holds while it follows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Followed {
    pub run: Option<Run>,
}

impl Followed {
    /// Takes one notice. A run replaces what was held; a row replaces the
    /// row with its id, or joins the run. Returns whether anything changed.
    pub fn apply(&mut self, notice: Notice) -> bool {
        match notice {
            Notice::Run(run) => self.take(run),
            Notice::Row(row) => self.take_row(*row),
            Notice::Other => false,
        }
    }

    /// Takes the run as a read or a frame gives it.
    pub fn take(&mut self, run: Run) -> bool {
        if self.run.as_ref() == Some(&run) {
            return false;
        }
        self.log_stops(&run.rows);
        self.run = Some(run);
        true
    }

    /// Takes one row, as Try again's answer or a frame gives it.
    pub fn take_row(&mut self, row: Row) -> bool {
        let Some(run) = &mut self.run else {
            return false;
        };
        match run.rows.iter_mut().find(|held| held.row_id == row.row_id) {
            Some(held) if *held == row => return false,
            Some(held) => {
                if row.stopped.is_some() && held.stopped != row.stopped {
                    log_stop(&row);
                }
                *held = row;
            }
            None => {
                log_stop(&row);
                run.rows.push(row);
            }
        }
        true
    }

    fn log_stops(&self, rows: &[Row]) {
        let held = self.run.as_ref().map(|run| run.rows.as_slice());
        for row in rows {
            let before = held.and_then(|rows| rows.iter().find(|one| one.row_id == row.row_id));
            if before.map(|one| &one.stopped) != Some(&row.stopped) {
                log_stop(row);
            }
        }
    }
}

/// Puts a row's stop in the log, with the code, which no row shows.
fn log_stop(row: &Row) {
    if let Some(stopped) = &row.stopped {
        let holder = stopped
            .detail
            .as_ref()
            .and_then(|detail| detail.holder.as_deref())
            .map_or_else(String::new, |holder| format!(" (held by {holder})"));
        log_line!(
            "import row {} stopped: {}{holder}: {}",
            row.row_id,
            stopped.code,
            stopped.message.as_deref().unwrap_or("")
        );
    }
}

#[cfg(test)]
mod tests;
