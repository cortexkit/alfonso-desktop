//! Owner reads from Magic Context's `mc-app-read` service. Requests retain
//! their filters across pages; replies retain unknown values as absence,
//! rather than claiming empty content or zero counts before a read answers.

use std::{collections::BTreeMap, marker::PhantomData};

use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use subc_client_rs::{CallError, SubcConsumer};

use super::{Op, call_options, context::SessionRef, context::result_of, request};

pub mod fit;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefusalKind {
    BadCursor,
    ProjectUnknown,
    MemoryNotFound,
    RunNotFound,
    InvalidParams,
    ReplyTooLarge,
    StoreUnavailable,
    Other(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Refused { kind: RefusalKind, message: String },
    Unreadable(String),
    Transport(String),
}

impl Failure {
    pub fn project_unknown(&self) -> bool {
        matches!(
            self,
            Self::Refused {
                kind: RefusalKind::ProjectUnknown,
                ..
            }
        )
    }

    pub fn session_moved(&self) -> bool {
        matches!(self, Self::Refused { kind: RefusalKind::Other(code), .. } if code == "session_moved")
    }

    pub fn refusal(code: &str, message: &str) -> Self {
        let kind = match code {
            "bad_cursor" => RefusalKind::BadCursor,
            "project_unknown" => RefusalKind::ProjectUnknown,
            "memory_not_found" => RefusalKind::MemoryNotFound,
            "run_not_found" => RefusalKind::RunNotFound,
            "invalid_params" => RefusalKind::InvalidParams,
            "reply_too_large" => RefusalKind::ReplyTooLarge,
            "store_unavailable" => RefusalKind::StoreUnavailable,
            other => RefusalKind::Other(other.into()),
        };
        Self::Refused {
            kind,
            message: message.into(),
        }
    }

    pub fn from_call(error: &CallError) -> Self {
        match error {
            CallError::Module(error) => Self::refusal(&error.code, &error.message),
            other => Self::Transport(other.to_string()),
        }
    }
}

/// A request paired with its reply type. Parameters are private so a paging
/// continuation cannot accidentally reuse a cursor with different filters.
#[derive(Clone, Debug)]
pub struct Read<T> {
    op: Op,
    params: Value,
    reply: PhantomData<T>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Reply<T> {
    pub schema: u32,
    pub op: String,
    pub as_of_ms: i64,
    #[serde(flatten)]
    pub data: T,
}

impl<T: DeserializeOwned> Read<T> {
    pub fn op(&self) -> Op {
        self.op
    }
    pub fn params(&self) -> &Value {
        &self.params
    }

    pub fn decode(&self, bytes: &[u8]) -> Result<Reply<T>, Failure> {
        #[derive(Deserialize)]
        struct ErrorBody {
            code: String,
            message: String,
        }
        #[derive(Deserialize)]
        struct Refused {
            error: ErrorBody,
        }
        if let Ok(refused) = serde_json::from_slice::<Refused>(bytes) {
            return Err(Failure::refusal(
                &refused.error.code,
                &refused.error.message,
            ));
        }
        let inner = result_of(bytes).map_err(Failure::Unreadable)?;
        let reply: Reply<T> = serde_json::from_slice(&inner)
            .map_err(|error| Failure::Unreadable(error.to_string()))?;
        if reply.schema != 1 || reply.op != self.op.name() {
            return Err(Failure::Unreadable(
                concat!(
                    "unexpected ",
                    crate::module_name!(MAGIC_CONTEXT),
                    " schema or operation"
                )
                .into(),
            ));
        }
        Ok(reply)
    }

    pub async fn fetch(&self, consumer: &SubcConsumer) -> Result<Reply<T>, Failure> {
        let (target, identity, body) = request(self.op, &self.params);
        let bytes = super::call(consumer, target, identity, body, call_options())
            .await
            .map_err(|error| Failure::from_call(&error))?;
        self.decode(&bytes)
    }
}

pub(super) fn read<T>(op: Op, mut params: Value) -> Read<T> {
    params.sort_all_objects();
    Read {
        op,
        params,
        reply: PhantomData,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Project,
    Workspace,
    Global,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Owner {
    pub level: Level,
    /// Global reads may omit `self`; projects and workspaces name their id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Paging {
    /// None uses the producer's default, not a client-side truncation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// Opaque continuation returned by this read with these filters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct MemoryFilter {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct SessionFilter {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct NoteFilter {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionRef>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

fn extend(params: &mut Value, fields: impl Serialize) {
    let Value::Object(fields) = serde_json::to_value(fields).expect("request fields encode") else {
        unreachable!("request fields are objects")
    };
    params
        .as_object_mut()
        .expect("request parameters are an object")
        .extend(fields);
}

/// What the log may say of a read with `params`: whose memories, and which
/// one. Never the rest, which holds the words of the person's search.
pub fn for_log(params: &Value) -> String {
    let named = ["level", "owner", "project", "id"].into_iter();
    let said = named.filter_map(|name| Some(format!("{name} {}", params.get(name)?)));
    said.collect::<Vec<_>>().join(", ")
}

pub fn stats(owner: Owner) -> Read<Stats> {
    read(Op::McMemoriesStats, json!(owner))
}

pub fn page(owner: Owner, filter: MemoryFilter, paging: Paging) -> Read<MemoryPage> {
    let mut params = json!(owner);
    extend(&mut params, filter);
    extend(&mut params, paging);
    read(Op::McMemoriesPage, params)
}

pub fn get(id: u64) -> Read<MemoryGet> {
    read(Op::McMemoriesGet, json!({"id": id}))
}

pub fn observations(paging: Paging) -> Read<ObservationPage> {
    read(Op::McObservationsPage, json!(paging))
}

pub fn facts(project: &str, paging: Paging) -> Read<FactPage> {
    fact_page(project, None, paging)
}

pub fn facts_for_session(project: &str, session: &SessionRef, paging: Paging) -> Read<FactPage> {
    fact_page(project, Some(session), paging)
}

fn fact_page(project: &str, session: Option<&SessionRef>, paging: Paging) -> Read<FactPage> {
    let mut params = json!({"project": project});
    if let Some(session) = session {
        params["session"] = json!(session);
    }
    extend(&mut params, paging);
    read(Op::McFactsPage, params)
}

pub fn dreamer_status(project: &str) -> Read<DreamerStatus> {
    read(Op::McDreamerStatus, json!({"project": project}))
}

pub fn dreamer_docs_proposal(project: &str) -> Read<DocsProposal> {
    read(Op::McDreamerDocsProposal, json!({"project": project}))
}

pub fn dreamer_runs(project: &str, task: Option<&str>, paging: Paging) -> Read<RunPage> {
    let mut params = json!({"project": project});
    if let Some(task) = task {
        params["task"] = json!(task);
    }
    extend(&mut params, paging);
    read(Op::McDreamerRuns, params)
}

pub fn dreamer_run(id: u64) -> Read<RunGet> {
    read(Op::McDreamerRun, json!({"id": id}))
}

pub fn sessions(project: &str, filter: SessionFilter, paging: Paging) -> Read<SessionPage> {
    let mut params = json!({"project": project});
    extend(&mut params, filter);
    extend(&mut params, paging);
    read(Op::McSessionsPage, params)
}

pub fn notes(project: &str, filter: NoteFilter, paging: Paging) -> Read<NotePage> {
    let mut params = json!({"project": project});
    extend(&mut params, filter);
    extend(&mut params, paging);
    read(Op::McNotesPage, params)
}

pub fn notes_for_home(project: &str, session: &SessionRef, paging: Paging) -> Read<NotePage> {
    // Magic Context reads a session as the whole reference, runner included,
    // and refuses one without it (`invalid_params`, field `runner`).
    let mut params = json!({
        "project": project,
        "session": session,
        "type": "session",
        "status": "active",
    });
    extend(&mut params, paging);
    read(Op::McNotesPage, params)
}

/// Malformed rows do not erase their readable neighbours. The array itself
/// remains required, so a renamed list member is not mistaken for no rows.
pub(super) fn rows<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    Ok(decode_rows(Vec::<Value>::deserialize(d)?))
}

fn optional_rows<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Array(values) => decode_rows(values),
        _ => Vec::new(),
    })
}

fn decode_rows<T: DeserializeOwned>(values: Vec<Value>) -> Vec<T> {
    values
        .into_iter()
        .filter_map(|value| match serde_json::from_value(value) {
            Ok(row) => Some(row),
            Err(error) => {
                crate::log_line!("magic-context: skipped unreadable row: {error}");
                None
            }
        })
        .collect()
}

fn optional_field<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    d: D,
) -> Result<Option<T>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).ok())
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct CategoryCount {
    pub active: u64,
    pub permanent: u64,
    pub archived: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Stats {
    pub level: Level,
    pub owner: String,
    pub by_category: BTreeMap<String, CategoryCount>,
    pub total: u64,
    /// Only global owners report observations awaiting review.
    pub pending_observations: Option<u64>,
}

impl Stats {
    /// The counts of a project Magic Context has no chat in. It answers
    /// `project_unknown` for such a project, and a project nothing was ever
    /// said in has no memories, so the app shows it as empty rather than as a
    /// read that failed.
    pub fn none_for(project: &str) -> Self {
        Self {
            level: Level::Project,
            owner: project.into(),
            by_category: BTreeMap::new(),
            total: 0,
            pending_observations: None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Source {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub session: Option<String>,
    /// Only shared memories name their project of origin.
    pub project: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Memory {
    pub id: u64,
    pub content: String,
    pub category: String,
    pub level: Level,
    pub owner: String,
    pub status: String,
    /// Unranked memories have no importance.
    pub importance: Option<i64>,
    pub shareable: bool,
    /// Absence means never assessed, not assessed safe.
    pub safety_critical: Option<bool>,
    pub sensitive: bool,
    pub source: Source,
    pub seen_count: u64,
    pub retrieval_count: u64,
    pub first_seen_at: i64,
    pub last_seen_at: i64,
    pub created_at: i64,
    /// When the row was last touched: an edit, but also a search hit, a
    /// summary seeing it again or a share arriving. Pages are ordered by it.
    pub updated_at: i64,
    /// When the memory's words last changed. Null when Magic Context recorded
    /// no change of its words, and absent from Magic Context builds older
    /// than this field, which then date a card by when it was made.
    pub text_changed_at: Option<i64>,
    pub expires_at: Option<i64>,
    /// Unknown without the project's folder and embedding settings.
    pub embedded: Option<bool>,
    pub revision: u64,
    pub cue: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Writer {
    Person,
    Agent,
    Summary,
    Dreamer,
    #[serde(untagged)]
    Other(String),
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct History {
    pub at: i64,
    pub reason: String,
    pub revision: Option<u64>,
    pub before: Option<String>,
    pub after: Option<String>,
    /// Old store entries may not record a writer.
    pub writer: Option<Writer>,
    /// Old dreamer history has a task but no recorded run id.
    pub run_id: Option<u64>,
    pub task: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct MemoryDetail {
    #[serde(flatten)]
    pub memory: Memory,
    #[serde(deserialize_with = "rows")]
    pub merged_from: Vec<u64>,
    pub superseded_by: Option<u64>,
    #[serde(deserialize_with = "rows")]
    pub history: Vec<History>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct MemoryGet {
    pub memory: MemoryDetail,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct MemoryPage {
    pub level: Level,
    pub owner: String,
    #[serde(deserialize_with = "rows")]
    pub memories: Vec<Memory>,
    pub next: Option<String>,
}

impl MemoryPage {
    pub fn none_for(project: &str) -> Self {
        Self {
            level: Level::Project,
            owner: project.into(),
            memories: Vec::new(),
            next: None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Observation {
    pub id: u64,
    pub content: String,
    pub proposed_category: Option<String>,
    pub session: String,
    pub project: Option<String>,
    pub created_at: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct ObservationPage {
    #[serde(deserialize_with = "rows")]
    pub observations: Vec<Observation>,
    pub next: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Fact {
    pub id: u64,
    pub content: String,
    /// Omitted when the producer cannot identify the originating chat.
    #[serde(default, deserialize_with = "optional_field")]
    pub session: Option<SessionRef>,
    pub category: String,
    pub state: String,
    pub attempts: u64,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct FactPage {
    #[serde(deserialize_with = "rows")]
    pub facts: Vec<Fact>,
    pub next: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct DreamerStatus {
    pub project: String,
    pub config_source: String,
    pub enabled: bool,
    /// Whether Magic Context's list of maintenance projects covers this
    /// project. Absent from a module older than samples v30, and from one
    /// with no settings attached, so absent says nothing either way.
    pub included: Option<bool>,
    pub health: String,
    /// Absent when no writer holds a current lock.
    pub lock: Option<DreamerLock>,
    #[serde(deserialize_with = "rows")]
    pub tasks: Vec<Task>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct DocsProposal {
    /// A known project with no pending proposal returns null.
    pub proposal: Option<PendingDocsProposal>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct PendingDocsProposal {
    pub id: u64,
    pub created_at_ms: i64,
    /// Keep future status words visible instead of rejecting the proposal.
    pub status: String,
    #[serde(deserialize_with = "rows")]
    pub documents: Vec<ProposedDocument>,
    #[serde(deserialize_with = "rows")]
    pub dropped: Vec<DroppedDocumentChange>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct ProposedDocument {
    pub name: String,
    pub diff: String,
    #[serde(deserialize_with = "rows")]
    pub changes: Vec<DocumentChange>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct DocumentChange {
    /// Keep future action words visible instead of dropping the change.
    pub action: String,
    pub heading: String,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct DroppedDocumentChange {
    pub file: String,
    /// Rejected changes can also name actions the app does not yet know.
    pub action: String,
    pub heading: String,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct DreamerLock {
    pub task: String,
    pub since: i64,
    pub run_id: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Task {
    pub task: String,
    /// Old replies can omit both title and description; the row then uses the task name.
    #[serde(default, deserialize_with = "optional_field")]
    pub title: Option<String>,
    #[serde(default, deserialize_with = "optional_field")]
    pub description: Option<String>,
    /// Without a kind there is no argument to send for Run now.
    #[serde(default, deserialize_with = "optional_field")]
    pub kind: Option<String>,
    pub enabled: bool,
    /// Disabled tasks have neither a schedule nor a due time.
    pub schedule: Option<Schedule>,
    pub next_due_at: Option<i64>,
    pub overdue: bool,
    pub last: Option<LastRun>,
    pub failures_in_a_row: u64,
    /// When the task tries again after its model's account refused it. This
    /// can come well before the account's limit resets, so it reads as "tries
    /// again at", never as a reset time.
    pub waiting_until: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct LastRun {
    pub status: String,
    pub at: Option<i64>,
    pub failure_class: Option<String>,
    pub error: Option<String>,
    /// Why the task was skipped, in one sentence for the person. `error`
    /// gives the same in the service's own terms.
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Schedule {
    pub time_zone: String,
    pub form: ScheduleForm,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Day {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScheduleForm {
    Hourly {
        minute: u8,
    },
    Daily {
        at: String,
    },
    Weekly {
        days: Vec<Day>,
        at: String,
    },
    /// Raw expression, or the full JSON of a future form we cannot word yet.
    Cron(String),
}

impl<'de> Deserialize<'de> for Schedule {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            time_zone: String,
            #[serde(flatten)]
            form: Value,
        }
        #[derive(Deserialize)]
        #[serde(tag = "every")]
        enum Known {
            #[serde(rename = "hour")]
            Hour { minute: u8 },
            #[serde(rename = "day")]
            Day { at: String },
            #[serde(rename = "week")]
            Week { days: Vec<Day>, at: String },
        }
        let raw = Raw::deserialize(d)?;
        let form = match serde_json::from_value::<Known>(raw.form.clone()) {
            Ok(Known::Hour { minute }) => ScheduleForm::Hourly { minute },
            Ok(Known::Day { at }) => ScheduleForm::Daily { at },
            Ok(Known::Week { days, at }) => ScheduleForm::Weekly { days, at },
            // Keep the task visible even when the producer adds a schedule form.
            Err(_) => ScheduleForm::Cron(
                raw.form
                    .get("cron")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| raw.form.to_string()),
            ),
        };
        Ok(Self {
            time_zone: raw.time_zone,
            form,
        })
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Changes {
    pub written: u64,
    pub merged: u64,
    pub archived: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Run {
    pub id: u64,
    pub task: String,
    pub kind: String,
    pub started_at: i64,
    /// Running tasks have not ended, so their duration is also unknown.
    pub ended_at: Option<i64>,
    pub duration_ms: Option<u64>,
    pub outcome: String,
    pub failure_class: Option<String>,
    pub error: Option<String>,
    pub tokens: Tokens,
    pub proposed: u64,
    pub applied: u64,
    pub changes: Changes,
    #[serde(deserialize_with = "rows")]
    pub models: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct RunPage {
    pub project: String,
    #[serde(deserialize_with = "rows")]
    pub runs: Vec<Run>,
    pub next: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Batch {
    pub model: String,
    pub runner: Option<String>,
    pub child_session: Option<String>,
    pub tokens: Tokens,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Dropped {
    pub reason: String,
    pub memory_id: Option<u64>,
    /// Older runs did not classify reasons, and some reasons still fit no kind.
    #[serde(default, deserialize_with = "optional_field")]
    pub kind: Option<String>,
    /// Older runs did not record summaries, and unclassified reasons have none.
    #[serde(default, deserialize_with = "optional_field")]
    pub summary: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct RunDetail {
    #[serde(flatten)]
    pub run: Run,
    pub project: String,
    #[serde(deserialize_with = "rows")]
    pub batches: Vec<Batch>,
    #[serde(deserialize_with = "rows")]
    pub dropped: Vec<Dropped>,
    #[serde(deserialize_with = "rows")]
    pub changed_memory_ids: Vec<u64>,
    /// An older reply can still name changed memories without classifying them.
    #[serde(default, deserialize_with = "optional_rows")]
    pub changed_memories: Vec<ChangedMemory>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub struct ChangedMemory {
    pub id: u64,
    #[serde(default, deserialize_with = "optional_field")]
    pub action: Option<ChangeAction>,
    #[serde(default, deserialize_with = "optional_field")]
    pub into: Option<u64>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ChangeAction {
    Merged,
    Rewritten,
    Archived,
    Added,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct RunGet {
    pub run: RunDetail,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Session {
    pub session: SessionRef,
    pub preset: String,
    /// Old replies do not report the count. The UI leaves that cell blank.
    #[serde(default, deserialize_with = "optional_field")]
    pub note_count: Option<u64>,
    /// No activity time exists before the first message.
    pub last_activity_at: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct SessionPage {
    #[serde(deserialize_with = "rows")]
    pub sessions: Vec<Session>,
    pub next: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct NoteSession {
    /// A stored note lacks a runner unless one matching session is known.
    pub runner: Option<String>,
    pub harness: String,
    pub session: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Note {
    pub id: u64,
    #[serde(rename = "type")]
    pub kind: String,
    pub status: String,
    pub content: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub session: Option<NoteSession>,
    /// Only smart notes have conditions and reasons for being ready.
    pub condition: Option<String>,
    pub ready_reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct NotePage {
    #[serde(deserialize_with = "rows")]
    pub notes: Vec<Note>,
    pub next: Option<String>,
}

pub trait Page: DeserializeOwned + Clone {
    type Row;
    fn into_rows(self) -> (Vec<Self::Row>, Option<String>);
}

macro_rules! paged {
    ($page:ty, $row:ty, $field:ident) => {
        impl Page for $page {
            type Row = $row;
            fn into_rows(self) -> (Vec<Self::Row>, Option<String>) {
                (self.$field, self.next)
            }
        }
    };
}
paged!(MemoryPage, Memory, memories);
paged!(ObservationPage, Observation, observations);
paged!(FactPage, Fact, facts);
paged!(RunPage, Run, runs);
paged!(SessionPage, Session, sessions);
paged!(NotePage, Note, notes);

/// The rows shown so far and the next request, bound to the original read.
/// `None` rows means no reply yet; `Some([])` means a known empty page.
pub struct Pages<P: Page> {
    first: Read<P>,
    pub rows: Option<Vec<P::Row>>,
    pub failure: Option<Failure>,
    next: Option<String>,
}

impl<P: Page> Pages<P> {
    pub fn new(first: Read<P>) -> Self {
        Self {
            first,
            rows: None,
            failure: None,
            next: None,
        }
    }

    pub fn next_read(&self) -> Option<Read<P>> {
        let mut read = self.first.clone();
        if self.rows.is_some() {
            read.params["cursor"] = json!(self.next.as_ref()?);
            read.params.sort_all_objects();
        }
        Some(read)
    }

    /// Call only for the current page's answer. Refusal leaves the rows
    /// already read intact; the caller decides whether to retry or restart.
    pub fn accept(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        let Some(read) = self.next_read() else {
            return Err(Failure::Unreadable("no page is pending".into()));
        };
        match read.decode(bytes) {
            Ok(reply) => {
                let (rows, next) = reply.data.into_rows();
                self.rows.get_or_insert_with(Vec::new).extend(rows);
                self.next = next;
                self.failure = None;
                Ok(())
            }
            Err(error) => {
                self.failure = Some(error.clone());
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests;
