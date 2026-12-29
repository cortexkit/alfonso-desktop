//! What Magic Context knows about a session's context, from its app read
//! service (`mc-app-read`, version 1): the token breakdown of the context,
//! and what each message is in it now (as written, dropped, summarized into a
//! compartment, or outside Magic Context's reach).
//!
//! The replies are decoded as the service's recorded samples pin them,
//! vendored under `fixtures/mc-app-read`. A count the service does not know
//! is `None`, never zero, and message rows are decoded one at a time, so one
//! row this app cannot read is reported and skipped rather than losing the
//! rest.
//!
//! Each is read when a pane first shows the session, and again only when
//! Magic Context's `context.watch` says the session changed: the watch
//! announces every change to them, such as a model step, a new breakdown,
//! Magic Context starting or finishing a compartment (its summary of older
//! messages), or a stamp (marking a message's tool output to be dropped from
//! the context).

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use serde::{Deserialize, Deserializer};
use serde_json::Value;
use subc_client_rs::{CallError, SubscribeOptions};
use tokio::sync::mpsc;

use super::map_states::{Holds, Revision};
use super::{Op, call_options, conn::Conn};

mod moves;
pub use alfonso_chat::context::*;

/// Keep errors from the shared reader in the same language as the desktop pages.
pub fn result_of(body: &[u8]) -> Result<Vec<u8>, String> {
    alfonso_chat::context::result_of(body, sentences::Language::English)
}
pub use moves::{SessionMoves, WindowMoves};

/* ------------------------------------------------------ token breakdown */

/// A token count and what measured it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Count {
    pub tokens: Option<u64>,
    /// Such as "provider" for a count the model's provider reported.
    pub source: Option<String>,
}

/// One kind of content in the context, such as the system prompt or the
/// raw history, with its size.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Part {
    /// Magic Context's name for the kind, such as `system_prompt`; open, so a
    /// new kind reaches the app as it is.
    pub part: String,
    pub tokens: Option<u64>,
    /// The size is an estimate rather than counted.
    pub estimate: bool,
    /// How many items it holds, for kinds made of items, such as memories.
    pub count: Option<u64>,
}

#[derive(Deserialize)]
struct Managed {
    value: bool,
}

/// What a session's context is made of, as of its last model step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Breakdown {
    /// Whether Magic Context manages the session at all. An unmanaged one
    /// has no totals and no parts.
    pub managed: bool,
    /// Absent for an unmanaged session.
    pub total: Option<Count>,
    pub window: Option<Count>,
    pub parts: Vec<Part>,
    /// Tokens of the total no part accounts for.
    pub unattributed: Option<u64>,
    /// What stands before the live messages, item by item: the system
    /// prompt, tool definitions, memories, project docs, the user profile,
    /// and each summary shown. None when Magic Context doesn't list them, as
    /// its builds before `mc-app-read-samples-v6` didn't; empty for a
    /// session it doesn't manage.
    pub items: Option<Vec<HeadItem>>,
}

/// One item before a session's live messages, with what it costs.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct HeadItem {
    /// Such as `system_prompt`, `tool_definitions`, `memory`, `project_docs`,
    /// `user_profile`, `summary` or `stretch` (a super summary: one text
    /// standing for a long stretch of the oldest history, in place of that
    /// stretch's summaries); open, so a new kind reaches the app.
    pub item: String,
    /// Its tokens, counted in the model's tokenizer; none when not known.
    pub tokens: Option<u64>,
    /// Who counted them: `runner`, `counted` (Magic Context counted the
    /// text) or `estimate`.
    pub source: String,
    /// The compartment a summary item shows, and its tier.
    pub compartment_id: Option<String>,
    pub tier: Option<u64>,
    /// The first and the last message a `stretch` item stands for, by their
    /// place in the chat. Only a stretch has them.
    pub first_message: Option<u64>,
    pub last_message: Option<u64>,
}

#[derive(Deserialize)]
struct BreakdownReply {
    row: RawBreakdown,
}

#[derive(Deserialize)]
struct RawBreakdown {
    managed: Managed,
    total: Option<Count>,
    context_window: Option<Count>,
    parts: Vec<Part>,
    unattributed: Option<u64>,
    items: Option<Vec<HeadItem>>,
}

/// The breakdown in a `session_data.read` reply for section `token_breakdown`.
pub fn breakdown(body: &[u8]) -> Result<Breakdown, String> {
    let reply: BreakdownReply = serde_json::from_slice(body)
        .map_err(|error| format!("a breakdown this app cannot read: {error}"))?;
    let raw = reply.row;
    Ok(Breakdown {
        managed: raw.managed.value,
        total: raw.total,
        window: raw.context_window,
        parts: raw.parts,
        unattributed: raw.unattributed,
        items: raw.items,
    })
}

/// What Magic Context keeps about a session besides its messages, from
/// `session_data.read` section `meta`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Meta {
    pub compartment_count: u64,
    /// Absent when the session has no compartments.
    pub newest_compartment_at_ms: Option<i64>,
    /// Parts stamped to drop that have not been dropped yet.
    pub queued_stamp_count: u64,
    /// Magic Context's historian, which summarizes older messages into
    /// compartments, is writing one now.
    pub compartment_in_progress: bool,
    /// Every failed summary run the session ever had. It is never reset, so
    /// by itself it cannot say whether the historian is failing now.
    pub historian_failure_count: u64,
    /// The failed summary runs since the last summary the historian stored:
    /// the failures that are current. Zero once a summary is stored again.
    /// Absent from a Magic Context that doesn't report it, which is not the
    /// same as none.
    pub historian_failures_since_success: Option<u64>,
    pub historian_last_error: Option<String>,
    /// When `historian_last_error` happened. Absent when there is no error,
    /// when its time isn't known (every error recorded before Magic Context
    /// kept the time), and from a Magic Context that doesn't report it.
    pub historian_last_error_at_ms: Option<i64>,
    pub memory_block_count: u64,
    /// The prompt cache's time to live as Magic Context spells it ("5m",
    /// "300s", "never"), when the session sets one.
    pub cache_ttl: Option<String>,
    /// When the last response came, which restarts the cache's time to live.
    pub last_response_time_ms: Option<i64>,
    /// Where Magic Context starts reducing the session's context. Absent from
    /// a Magic Context that doesn't report it.
    pub execute_threshold: Option<Threshold>,
    /// The memory packs Magic Context applies to the session. Absent from a
    /// Magic Context that doesn't report them, as its earlier builds didn't.
    pub memory_packs: Option<MemoryPacks>,
}

/// The memory packs Magic Context applies to a session, from its meta row.
/// Members this app doesn't know, such as a later one for the agent, are
/// left unread.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MemoryPacks {
    /// The pack for the session's project. Absent when Magic Context names
    /// none for it.
    pub project: Option<MemoryPack>,
}

/// A memory pack Magic Context applies, or why it applies none.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MemoryPack {
    pub state: MemoryPackState,
    /// The pack's name, such as `@cortexkit/memory-swe`. Magic Context sends
    /// it only when it knows which pack it is.
    pub name: Option<String>,
    /// Sent, like the name, only when known.
    pub version: Option<String>,
    /// Why the pack isn't used, as a sentence to show. Absent for a chosen
    /// pack.
    pub reason: Option<String>,
}

/// Whether Magic Context uses a memory pack. Every state but `Chosen` means
/// the pack is refused, and a session under a refused pack saves no new
/// memories.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemoryPackState {
    /// The pack is in use.
    Chosen,
    /// No pack is installed for the project's kind.
    Unresolved,
    /// More than one pack claims the session.
    Conflict,
    /// The pack's version is blocked.
    Blocked,
    /// The pack isn't on this computer.
    Unavailable,
    /// A state this app does not recognize, read as a refusal like every
    /// state but `Chosen`.
    Other(String),
}

impl<'de> Deserialize<'de> for MemoryPackState {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "chosen" => Self::Chosen,
            "unresolved" => Self::Unresolved,
            "conflict" => Self::Conflict,
            "blocked" => Self::Blocked,
            "unavailable" => Self::Unavailable,
            other => Self::Other(other.to_string()),
        })
    }
}

/// Where Magic Context starts reducing a session's context. It is the value
/// Magic Context last worked the session's context under, which it does each
/// time the session's runner tells it of new messages; a session it hasn't
/// heard about since Magic Context restarted reports the default.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Threshold {
    /// A share of the usable window, from 0 to 100.
    pub percentage: f64,
    /// That share in tokens, of the same usable window `token_breakdown`
    /// reports as `context_window`. Absent when the window isn't known.
    pub tokens: Option<u64>,
    /// Where the share is set: `model_tokens`, `model_percentage`,
    /// `user_percentage`, `project_percentage` or `default`.
    pub source: String,
}

#[derive(Deserialize)]
struct MetaReply {
    row: Meta,
}

/// The row of a `session_data.read` reply for section `meta`.
pub fn meta(body: &[u8]) -> Result<Meta, String> {
    serde_json::from_slice::<MetaReply>(body)
        .map(|reply| reply.row)
        .map_err(|error| format!("session state this app cannot read: {error}"))
}

/// The milliseconds `ttl` lasts, as Magic Context reads it: a number of
/// milliseconds, or a number of seconds, minutes or hours ("300s", "5m",
/// "1h"). `None` for "never" or a spelling it does not accept.
pub fn ttl_ms(ttl: &str) -> Option<i64> {
    let ttl = ttl.trim();
    if !ttl.is_empty() && ttl.chars().all(|c| c.is_ascii_digit()) {
        return ttl.parse().ok();
    }
    let unit = match ttl.chars().last()? {
        's' => 1_000.,
        'm' => 60_000.,
        'h' => 3_600_000.,
        _ => return None,
    };
    let number: f64 = ttl[..ttl.len() - 1]
        .parse()
        .ok()
        .filter(|n: &f64| n.is_finite() && *n >= 0.)?;
    Some((number * unit) as i64)
}

/// One section of the focused Alfonso's session, as last read.
pub struct SessionRead<T> {
    by: HashMap<SessionRef, Section<T>>,
    parked: Option<(SessionRef, Result<T, String>)>,
}

/// One session's section as last read.
struct Section<T> {
    /// A read was sent and the watch has not said the session changed since.
    asked_at: Option<SessionRef>,
    /// The section, or why there is none.
    read: Option<Result<T, String>>,
    /// The last failure, even when the pane still shows a good reading.
    failure: Option<String>,
}

impl<T> Default for SessionRead<T> {
    fn default() -> Self {
        Self {
            by: HashMap::new(),
            parked: None,
        }
    }
}

impl<T> SessionRead<T> {
    pub fn has_session(&self, session: &SessionRef) -> bool {
        self.by.contains_key(session)
    }

    /// The sessions a section is held or asked for.
    pub fn sessions(&self) -> impl Iterator<Item = &SessionRef> {
        self.by
            .keys()
            .chain(self.parked.iter().map(|(session, _)| session))
    }

    /// `session`'s section, or why there is none, once a read has answered.
    pub fn of(&self, session: &SessionRef) -> Option<&Result<T, String>> {
        self.by
            .get(session)
            .and_then(|section| section.read.as_ref())
            .or_else(|| {
                self.parked
                    .as_ref()
                    .filter(|(key, _)| key == session)
                    .map(|(_, read)| read)
            })
    }

    /// Whether a read of `session`'s section was sent and the watch has not
    /// said the session changed since.
    pub fn asked(&self, session: &SessionRef) -> bool {
        self.by
            .get(session)
            .is_some_and(|section| section.asked_at.is_some())
    }

    /// Records a read of `session`'s section as sent.
    pub fn set_asked(&mut self, session: &SessionRef) {
        self.set_asked_at(session, session);
    }

    pub fn set_asked_at(&mut self, session: &SessionRef, at: &SessionRef) {
        self.by
            .entry(session.clone())
            .or_insert_with(|| Section {
                asked_at: None,
                read: None,
                failure: None,
            })
            .asked_at = Some(at.clone());
    }

    /// A read that followed a move already covers the new name.
    pub fn answer_at(&mut self, session: &SessionRef, sent: &SessionRef, at: &SessionRef) {
        if let Some(held) = self.by.get_mut(session)
            && held.asked_at.as_ref() == Some(sent)
        {
            held.asked_at = Some(at.clone());
        }
    }

    pub fn read_if_moved(&mut self, session: &SessionRef, at: &SessionRef) {
        if let Some(held) = self.by.get_mut(session)
            && held.asked_at.as_ref() != Some(at)
        {
            held.asked_at = None;
        }
    }

    /// Forgets the sections of sessions `keep` turns down, as when no pane
    /// shows them any more.
    pub fn keep(&mut self, keep: impl Fn(&SessionRef) -> bool) {
        self.by.retain(|session, _| keep(session));
        self.parked.take_if(|(session, _)| !keep(session));
    }

    /// Keep one good section that left sight. Demand and any unfinished read
    /// still end when that session leaves, so returning asks again.
    pub fn keep_for_revisit(&mut self, visible: impl Fn(&SessionRef) -> bool) {
        if let Some((session, read)) = self.parked.take_if(|(session, _)| visible(session)) {
            self.by.entry(session).or_insert(Section {
                asked_at: None,
                read: Some(read),
                failure: None,
            });
        }
        for (session, section) in self.by.extract_if(|session, _| !visible(session)) {
            if let Some(read @ Ok(_)) = section.read {
                self.parked = Some((session, read));
            }
        }
    }

    /// Gives `session` what was read of it under another runner's name, until
    /// a read under this name answers. Returns whether anything was.
    pub fn carry(&mut self, session: &SessionRef) -> bool {
        if self.of(session).is_some() {
            return false;
        }
        let same =
            |held: &SessionRef| held.harness == session.harness && held.session == session.session;
        let held = self.by.iter_mut().find_map(|(name, section)| {
            let good = same(name) && matches!(section.read, Some(Ok(_)));
            good.then(|| section.read.take()).flatten()
        });
        let read = match held {
            Some(read) => read,
            None => match self.parked.take_if(|(name, _)| same(name)) {
                Some((_, read)) => read,
                None => return false,
            },
        };
        self.by
            .entry(session.clone())
            .or_insert(Section {
                asked_at: None,
                read: None,
                failure: None,
            })
            .read = Some(read);
        true
    }

    /// Marks `session`'s section to be read again, keeping what was read
    /// until the new answer comes. A session not held is left unheld.
    pub fn read_again(&mut self, session: &SessionRef) {
        if let Some(section) = self.by.get_mut(session) {
            section.asked_at = None;
        }
    }

    /// Holds the answer to a read of `session`'s section. An answer for a
    /// session no pane shows any more is dropped. Reports whether the pane's
    /// reading changed; a failed refresh keeps any good reading on screen.
    pub fn apply(&mut self, session: &SessionRef, result: Result<T, String>) -> bool
    where
        T: PartialEq,
    {
        let Some(held) = self.by.get_mut(session) else {
            return false;
        };
        match &result {
            Ok(_) => held.failure = None,
            Err(reason) => {
                if held.failure.as_ref() != Some(reason) {
                    if reason != moves::FAILED {
                        log_line!("context: {}: {reason}", session.session);
                    }
                    held.failure = Some(reason.clone());
                }
                if matches!(held.read, Some(Ok(_))) {
                    return false;
                }
            }
        }
        if held.read.as_ref() == Some(&result) {
            return false;
        }
        held.read = Some(result);
        true
    }
}

/// The token breakdown of each session a pane shows.
pub type Breakdowns = SessionRead<Breakdown>;
/// What Magic Context keeps about each session a pane shows.
pub type Metas = SessionRead<Meta>;

/// Why a section read got no answer: the words for the person, and, when
/// Magic Context refused the session because another runner serves it than
/// the one it was named by, the runner it names as serving it, if it names
/// one.
pub struct SectionFailure {
    pub reason: String,
    pub moved: Option<Option<String>>,
}

/// Reads `section` of `session` from Magic Context, decoded by `decode`.
pub async fn fetch_section<T>(
    conn: &Conn,
    moves: &SessionMoves,
    section: &'static str,
    decode: fn(&[u8]) -> Result<T, String>,
    session: &SessionRef,
) -> (SessionRef, Result<T, SectionFailure>) {
    let params = serde_json::json!({ "section": section, "session": session });
    match moves.read(conn, Op::McSessionData, params).await {
        Ok((bytes, at)) => (
            at.unwrap_or_else(|| session.clone()),
            section_of(&bytes, decode),
        ),
        Err(error) => (moves.current(session), Err(section_refused(&error))),
    }
}

/// Reads `section` of exactly `session`, for a session whose runner is known
/// and must never be guessed. When Magic Context answers that the session is
/// somewhere else now, that refusal is the answer: nothing is asked for under
/// another name, and no record of moves is read or written.
pub async fn fetch_section_exact<T>(
    conn: &Conn,
    section: &'static str,
    decode: fn(&[u8]) -> Result<T, String>,
    session: &SessionRef,
) -> Result<T, SectionFailure> {
    let params = serde_json::json!({ "section": section, "session": session });
    match conn.call(Op::McSessionData, &params, call_options()).await {
        Ok(bytes) => section_of(&bytes, decode),
        Err(error) => Err(section_refused(&error)),
    }
}

fn section_of<T>(
    bytes: &[u8],
    decode: fn(&[u8]) -> Result<T, String>,
) -> Result<T, SectionFailure> {
    result_of(bytes)
        .and_then(|inner| decode(&inner))
        .map_err(|reason| SectionFailure {
            reason,
            moved: None,
        })
}

fn section_refused(error: &CallError) -> SectionFailure {
    SectionFailure {
        reason: describe(error),
        moved: other_runner(error),
    }
}

/// When Magic Context refused a session because another runner serves it
/// than the one it was named by, as when the head has moved: the runner the
/// refusal names as serving it, if it names one.
fn other_runner(error: &CallError) -> Option<Option<String>> {
    match error {
        CallError::Module(refusal) if refusal.code == "session_runner_mismatch" => Some(
            refusal
                .detail
                .as_ref()
                .and_then(|detail| detail.get("runner"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_string),
        ),
        _ => None,
    }
}

/* ---------------------------------------------------------------- watch */

/// The most sessions one `context.watch` may name.
const MAX_WATCHED: usize = 32;

/// A `context.watch` notice: the sessions whose Magic Context state changed
/// since the cursor before it, or every watched session when Magic Context
/// cannot say what changed. It carries none of their content; the app reads
/// each named session again.
#[cfg(test)]
#[derive(Debug, PartialEq, Eq, Deserialize)]
struct Notice {
    cursor: String,
    sessions: Vec<SessionRef>,
}

/// A notice from `mc-app-read`, as [`result_of`] takes it out of its body.
#[cfg(test)]
fn notice(bytes: &[u8]) -> Result<Notice, String> {
    serde_json::from_slice(bytes)
        .map_err(|error| format!("a context notice this app cannot read: {error}"))
}

/// Owners watched alongside sessions. Empty fields are omitted so an
/// existing session-only watch sends exactly its original parameters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchOwners {
    pub projects: Vec<String>,
    pub workspaces: Vec<String>,
    pub global: bool,
}

pub fn watch_params(sessions: &[SessionRef], owners: &WatchOwners, cursor: Option<&str>) -> Value {
    let mut params = serde_json::json!({});
    if !sessions.is_empty()
        || (owners.projects.is_empty() && owners.workspaces.is_empty() && !owners.global)
    {
        params["sessions"] = serde_json::json!(&sessions[..sessions.len().min(MAX_WATCHED)]);
    }
    if !owners.projects.is_empty() {
        params["projects"] =
            serde_json::json!(&owners.projects[..owners.projects.len().min(MAX_WATCHED)]);
    }
    if !owners.workspaces.is_empty() {
        params["workspaces"] =
            serde_json::json!(&owners.workspaces[..owners.workspaces.len().min(MAX_WATCHED)]);
    }
    if owners.global {
        params["global"] = Value::Bool(true);
    }
    if let Some(cursor) = cursor {
        params["cursor"] = Value::from(cursor);
    }
    params.sort_all_objects();
    params
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Watched {
    pub sessions: Vec<SessionRef>,
    /// Owner members are absent in a session-only notice, not known empty.
    pub projects: Option<Vec<String>>,
    pub workspaces: Option<Vec<String>>,
    pub global: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum WatchChange {
    Resync(Watched),
    Changes(Watched),
    Memories {
        level: super::memories::Level,
        owner: String,
    },
    Dreamer {
        project: String,
    },
    Notes {
        project: String,
        session: Option<SessionRef>,
    },
    /// A kind of notice newer than this app. Its cursor is still taken, so
    /// the watch moves past it: refusing it would end the watch, and the
    /// watch would reopen at the same cursor and meet the same notice again.
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct WatchNotice {
    pub cursor: String,
    #[serde(flatten)]
    pub change: WatchChange,
}

pub fn watch_notice(bytes: &[u8]) -> Result<WatchNotice, String> {
    serde_json::from_slice(&result_of(bytes)?)
        .map_err(|error| format!("a context notice this app cannot read: {error}"))
}

/// Magic Context's watch over the sessions panes show: the sessions the open
/// watch covers, the last cursor a notice carried, a count raised each time
/// the covered sessions change, and the task following the open watch.
#[derive(Default)]
pub struct ContextWatch {
    sessions: Vec<SessionRef>,
    owners: WatchOwners,
    cursor: Arc<Mutex<Option<String>>>,
    generation: Arc<AtomicU64>,
    /// Stopped as soon as another set of sessions replaces it, which closes
    /// its watch on Magic Context's side at once. Left to notice the change
    /// itself, it kept its watch open for up to 5 s, and Magic Context, which
    /// limits how many watches one app holds, refused the new ones while
    /// several old ones were still open.
    task: Option<tokio::task::AbortHandle>,
}

impl ContextWatch {
    /// Whether the open watch covers exactly `sessions`, once they are cut to
    /// the [`MAX_WATCHED`] a watch may name.
    pub fn covers(&self, sessions: &[SessionRef]) -> bool {
        self.covers_scopes(sessions, &WatchOwners::default())
    }

    pub fn covers_scopes(&self, sessions: &[SessionRef], owners: &WatchOwners) -> bool {
        self.sessions.as_slice() == &sessions[..sessions.len().min(MAX_WATCHED)]
            && self.owners.global == owners.global
            && self.owners.projects == owners.projects[..owners.projects.len().min(MAX_WATCHED)]
            && self.owners.workspaces
                == owners.workspaces[..owners.workspaces.len().min(MAX_WATCHED)]
    }

    /// Replaces the open watch with one over `sessions`, cut to
    /// [`MAX_WATCHED`]; the old one stops at once. Returns the new watch to
    /// follow, which starts from the last cursor so a change made while it
    /// opens still arrives, or `None` when there are no sessions to watch.
    pub fn replace(&mut self, sessions: Vec<SessionRef>) -> Option<Follow> {
        self.replace_scopes(sessions, WatchOwners::default())
    }

    /// An owner-only watch is useful even without any open session panes.
    pub fn replace_scopes(
        &mut self,
        mut sessions: Vec<SessionRef>,
        mut owners: WatchOwners,
    ) -> Option<Follow> {
        sessions.truncate(MAX_WATCHED);
        owners.projects.truncate(MAX_WATCHED);
        owners.workspaces.truncate(MAX_WATCHED);
        let mine = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.sessions = sessions.clone();
        self.owners = owners.clone();
        if let Some(old) = self.task.take() {
            old.abort();
        }
        if sessions.is_empty()
            && owners.projects.is_empty()
            && owners.workspaces.is_empty()
            && !owners.global
        {
            return None;
        }
        Some(Follow {
            sessions,
            owners,
            cursor: self.cursor.clone(),
            generation: self.generation.clone(),
            mine,
        })
    }

    /// Keeps the task following the open watch, so the next
    /// [`replace`](Self::replace) can stop it.
    pub fn set_task(&mut self, task: tokio::task::AbortHandle) {
        self.task = Some(task);
    }
}

/// A watch to follow, as [`ContextWatch::replace`] opened it.
pub struct Follow {
    sessions: Vec<SessionRef>,
    owners: WatchOwners,
    cursor: Arc<Mutex<Option<String>>>,
    generation: Arc<AtomicU64>,
    mine: u64,
}

impl Follow {
    /// Follows the watch until a newer set of sessions replaces it, sending
    /// the sessions each notice names to `tx`.
    pub async fn run(
        self,
        conn: Conn,
        moves: SessionMoves,
        tx: mpsc::UnboundedSender<Vec<SessionRef>>,
    ) {
        follow(
            conn,
            self,
            &moves,
            |notice| match notice.change {
                WatchChange::Resync(watched) | WatchChange::Changes(watched) => tx
                    .send(
                        watched
                            .sessions
                            .iter()
                            .flat_map(|session| moves.aliases(session))
                            .collect(),
                    )
                    .is_ok(),
                _ => true,
            },
            |sessions| {
                let _ = tx.send(sessions.to_vec());
            },
        )
        .await
    }
}

/// How a watch ended.
#[derive(Debug, PartialEq, Eq)]
enum End {
    RouteDead,
    Clean,
    /// It fell behind; Magic Context asks to reopen it from the last cursor.
    Lagged,
    Moved,
    FailedMove,
    Failed(String),
}

async fn end_watch(error: &CallError, conn: &Conn, moves: &SessionMoves, params: &Value) -> End {
    if let Some(moved) = moves.watch_refused(conn, params, error).await {
        return if moved { End::Moved } else { End::FailedMove };
    }
    end_of(error)
}

fn end_of(error: &CallError) -> End {
    match error {
        CallError::RouteDead(_) => {
            super::watch_route_dead("magic-context", error);
            End::RouteDead
        }
        CallError::Module(refusal) if refusal.code == "lagged" => End::Lagged,
        other => End::Failed(describe_for(other, true)),
    }
}

/// The watch over one set of sessions: each notice's sessions go to the
/// window, until a newer set replaces this one. An ended watch opens again
/// from the last cursor: at once after `lagged`, a second after a clean end,
/// and after a growing wait when Magic Context refused it or was out of
/// reach. Each new reason is logged once, and so is the first notice after
/// one, so the log shows the watch coming back after a daemon restart.
async fn follow(
    conn: Conn,
    watch: Follow,
    moves: &SessionMoves,
    emit: impl Fn(WatchNotice) -> bool,
    moved: impl Fn(&[SessionRef]),
) {
    let Follow {
        sessions,
        owners,
        cursor,
        generation,
        mine,
    } = watch;
    let current = || generation.load(Ordering::SeqCst) == mine;
    let (mut failures, mut logged) = (0, None::<String>);
    while current() {
        let params = watch_params(
            &sessions,
            &owners,
            cursor.lock().expect("the cursor lock").as_deref(),
        );
        let options = SubscribeOptions {
            event_buffer: 16,
            ..Default::default()
        };
        let end = match conn.watch(Op::McContextWatch, &params, options).await {
            Err(error) => end_watch(&error, &conn, moves, &params).await,
            Ok(mut watch) => loop {
                // Dropping the subscription closes it on Magic Context's side.
                if !current() {
                    return;
                }
                match tokio::time::timeout(Duration::from_secs(5), watch.next()).await {
                    Err(_) => continue,
                    Ok(None) => {
                        break match watch.ended().await {
                            Ok(()) => End::Clean,
                            Err(error) => end_watch(&error, &conn, moves, &params).await,
                        };
                    }
                    Ok(Some(bytes)) => match watch_notice(&bytes) {
                        Ok(notice) => {
                            *cursor.lock().expect("the cursor lock") = Some(notice.cursor.clone());
                            if logged.is_some() {
                                log_line!("context: following again");
                            }
                            (failures, logged) = (0, None);
                            if !emit(notice) {
                                return;
                            }
                        }
                        Err(reason) => break End::Failed(reason),
                    },
                }
            },
        };
        match end {
            End::Clean => tokio::time::sleep(super::REOPEN_AFTER).await,
            End::Lagged => {}
            End::Moved => {
                moved(&sessions);
                return;
            }
            End::RouteDead | End::FailedMove => {
                failures += 1;
                tokio::time::sleep(super::retry_wait(failures)).await;
            }
            End::Failed(reason) => {
                failures += 1;
                if logged.as_ref() != Some(&reason) {
                    log_line!("context: the watch ended: {reason}");
                    logged = Some(reason);
                }
                tokio::time::sleep(super::retry_wait(failures)).await;
            }
        }
    }
}

/// Why a read got no answer, in words for the person. Each known reason is
/// at most 40 characters, so it fits whole in the one-line Context strip.
pub(crate) fn describe(error: &CallError) -> String {
    describe_for(error, false)
}

fn describe_for(error: &CallError, retries: bool) -> String {
    match error {
        CallError::Module(refusal) => match refusal.code.as_str() {
            "app_op_unavailable" => "Magic Context doesn\u{2019}t offer this yet.".into(),
            "session_moved" => moves::FAILED.into(),
            "session_not_found" => "No context data for this session.".into(),
            // An imported or moved chat that hasn't gone on yet: Magic Context
            // takes it over with its next message, whoever writes it, and a
            // `context.watch` notice names the session then.
            "store_unavailable" if waits_for_next_message(refusal) => {
                "Context shows after the next message.".into()
            }
            // Magic Context holds the session but hasn't built what it serves
            // apps yet, as for a moved session before its first step. Once it
            // has, a `context.watch` notice names the session and the app
            // reads it again.
            "session_resyncing" | "store_unavailable" => "Magic Context is catching up.".into(),
            "read_budget_exceeded" => "Magic Context didn\u{2019}t answer in time.".into(),
            _ => super::read_refusal(
                "magic-context",
                "the context",
                &refusal.code,
                &refusal.message,
                retries,
                None,
            ),
        },
        other => super::out_of_reach("magic-context", other),
    }
}

/// Whether nothing is on its way until the chat goes on. Any other delay names
/// no reason, and an older Magic Context names none for this one either.
fn waits_for_next_message(refusal: &subc_protocol::ErrorBody) -> bool {
    let reason = refusal.detail.as_ref().and_then(|d| d.get("reason"));
    reason.and_then(Value::as_str) == Some("waits_for_next_message")
}

/* ------------------------------------------------------ message states */

/* -------------------------------------------- the transcript's overlay */

/// The most message ids one `context.states` read may name.
const MAX_IDS: usize = 100;

/// What Magic Context says about the messages of each session a transcript
/// holds, by session.
#[derive(Default)]
pub struct Overlays {
    by: HashMap<SessionRef, Overlay>,
}

impl Overlays {
    pub fn of(&self, session: &SessionRef) -> Option<&Overlay> {
        self.by.get(session)
    }

    /// The sessions an overlay is held or asked for.
    pub fn sessions(&self) -> impl Iterator<Item = &SessionRef> {
        self.by.keys()
    }

    /// Forgets the overlays of sessions `keep` turns down, as when no
    /// transcript holds them any more.
    pub fn keep(&mut self, keep: impl Fn(&SessionRef) -> bool) {
        self.by.retain(|session, _| keep(session));
    }

    /// Marks `session`'s states to be asked about again, keeping what was
    /// read until the new answer comes.
    pub fn read_again(&mut self, session: &SessionRef) {
        if let Some(overlay) = self.by.get_mut(session) {
            overlay.asked = None;
            overlay.checked_revision = None;
        }
    }

    /// What a read of the states of `session` asks for: the newest
    /// [`MAX_IDS`] messages held, with the version held for those ids so
    /// an unchanged answer costs no rows. `None` when there are none, or the
    /// last read was for the same ids and the watch has not said the session
    /// changed since.
    pub fn states_request<'a>(
        &mut self,
        session: &SessionRef,
        held: impl Into<Holds<'a>>,
    ) -> Option<StatesRequest> {
        let held = held.into();
        let revision = held.revision;
        let mut overlay = self.by.get_mut(session);
        if held.names.is_empty()
            || overlay
                .as_ref()
                .is_some_and(|o| o.checked_revision == Some(revision))
        {
            return None;
        }
        let above = held.names.len().saturating_sub(MAX_IDS);
        let newest = || held.names.iter().skip(above);
        if let Some(o) = overlay.as_deref_mut()
            && o.asked.as_ref().is_some_and(|ids| newest().eq(ids))
        {
            o.checked_revision = Some(revision);
            return None;
        }
        let ids: Vec<String> = newest().cloned().collect();
        let if_version = overlay
            .and_then(|o| o.version.as_ref())
            .filter(|(held, _)| *held == ids)
            .map(|(_, version)| version.clone());
        let mut params = serde_json::json!({ "session": session, "message_ids": ids });
        if let Some(version) = if_version {
            params["if_version"] = Value::from(version);
        }
        Some(StatesRequest {
            session: session.clone(),
            revision,
            ids,
            params,
        })
    }

    /// Records `request` as sent.
    pub fn begin_states(&mut self, request: &StatesRequest) {
        let overlay = self.by.entry(request.session.clone()).or_default();
        overlay.asked = Some(request.ids.clone());
        overlay.checked_revision = Some(request.revision);
    }

    /// Applies the answer to `request`, unless the ids asked about changed
    /// since it was sent. Returns whether it applied; the compartments the
    /// states name may then be read.
    pub fn apply_states(&mut self, request: StatesRequest, result: Result<States, String>) -> bool {
        let Some(overlay) = self.by.get_mut(&request.session) else {
            return false;
        };
        if overlay.asked.as_ref() != Some(&request.ids) {
            return false;
        }
        match result {
            // Nothing changed: what the app holds stands.
            Ok(States::Unchanged { .. }) => overlay.failed = None,
            Ok(States::Ready {
                version,
                messages,
                unreadable,
                ..
            }) => {
                for line in unreadable {
                    log_line!("context: skipped a message state this app cannot read, {line}");
                }
                overlay.states = messages
                    .into_iter()
                    .map(|m| (m.message_id.clone(), m))
                    .collect();
                overlay.version = Some((request.ids, version));
                overlay.failed = None;
            }
            Err(reason) => overlay.failed = Some(reason),
        }
        true
    }
}

/// A read of what Magic Context says about a session's messages, as
/// [`Overlays::states_request`] built it.
#[derive(Clone)]
pub struct StatesRequest {
    session: SessionRef,
    revision: Revision,
    ids: Vec<String>,
    params: Value,
}

/// Reads the states `asked` asks for.
pub async fn fetch_states(
    conn: &Conn,
    moves: &SessionMoves,
    asked: &StatesRequest,
) -> Result<States, String> {
    match moves
        .read(conn, Op::McContextStates, asked.params.clone())
        .await
    {
        Ok((bytes, _)) => result_of(&bytes).and_then(|inner| states(&inner)),
        Err(error) => Err(describe(&error)),
    }
}

/// What Magic Context says about the messages one session's transcript
/// holds.
#[derive(Default)]
pub struct Overlay {
    /// The message ids last asked about. The same ids are asked about again
    /// only when the watch says the session changed, which clears this.
    asked: Option<Vec<String>>,
    /// The last revision of the messages whose newest ids match `asked`.
    checked_revision: Option<Revision>,
    /// The version the last full answer named, for those ids: a re-check
    /// that sends it back costs no rows when nothing changed.
    version: Option<(Vec<String>, String)>,
    pub states: HashMap<String, MessageState>,
    /// Why the last read got no states.
    pub failed: Option<String>,
}

impl Overlay {
    /// Whether Magic Context manages the session: some message it was asked
    /// about is not outside what it has ever managed.
    pub fn manages(&self) -> bool {
        self.states.values().any(|m| {
            !(m.state == State::Outside && m.outside_reason.as_deref() == Some("never_managed"))
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_missing_session_has_no_context_figures_but_may_still_have_a_chat() {
        let refusal = subc_protocol::ErrorBody::new("session_not_found", "x");
        assert_eq!(
            describe(&CallError::Module(refusal)),
            "No context data for this session."
        );
    }

    #[test]
    fn each_known_refusal_fits_the_context_strip() {
        for code in [
            "app_op_unavailable",
            "session_moved",
            "session_not_found",
            "session_resyncing",
            "store_unavailable",
            "read_budget_exceeded",
        ] {
            let refusal = subc_protocol::ErrorBody::new(code, "x");
            let words = describe(&CallError::Module(refusal));
            assert!(words.chars().count() <= 40, "{code}: {words:?}");
        }
    }

    #[test]
    fn a_chat_that_waits_for_its_next_message_does_not_say_it_catches_up() {
        let words = |detail: Option<Value>| {
            let mut refusal = subc_protocol::ErrorBody::new("store_unavailable", "x");
            refusal.detail = detail;
            describe(&CallError::Module(refusal))
        };
        for recorded in [
            fixture!("mc-app-read-waiting-v1/meta-waits.json"),
            fixture!("mc-app-read-waiting-v1/token-breakdown-waits.json"),
            fixture!("mc-app-read-waiting-v1/cache-why-waits.json"),
        ] {
            let mut recorded: Value = serde_json::from_str(recorded).unwrap();
            let refusal = serde_json::from_value(recorded["response"]["error"].take()).unwrap();
            let waits = describe(&CallError::Module(refusal));
            assert_eq!(waits, "Context shows after the next message.");
            assert!(waits.chars().count() <= 40, "{waits:?}");
        }
        let busy = "Magic Context is catching up.";
        for other in [
            None,
            Some(serde_json::json!({})),
            Some(serde_json::json!({"reason": "of_next_year"})),
        ] {
            assert_eq!(words(other), busy);
        }
    }

    use super::*;

    /// A sample's reply body, as the service served it.
    fn served(sample: &str) -> Vec<u8> {
        let value: Value = serde_json::from_str(sample).unwrap();
        serde_json::to_vec(&value["response"]).unwrap()
    }

    fn s() -> SessionRef {
        SessionRef {
            harness: "opencode".into(),
            runner: "opencode".into(),
            session: "s".into(),
        }
    }

    #[test]
    fn a_context_section_keeps_one_good_revisit_without_keeping_demand() {
        let a = s();
        let b = SessionRef {
            session: "b".into(),
            ..s()
        };
        let mut read = SessionRead::default();
        read.set_asked(&a);
        read.apply(&a, Ok(42));
        read.keep_for_revisit(|_| false);
        assert_eq!(read.of(&a), Some(&Ok(42)));
        assert!(!read.asked(&a));
        assert!(!read.apply(&a, Ok(0)), "a late hidden answer is dropped");
        read.set_asked(&b);
        read.apply(&b, Ok(17));
        read.keep_for_revisit(|session| session == &a);
        read.set_asked(&a);
        assert!(!read.apply(&a, Err("offline".into())));
        assert_eq!(read.of(&a), Some(&Ok(42)));
        assert_eq!(read.of(&b), Some(&Ok(17)));
        read.keep_for_revisit(|_| false);
        assert_eq!(read.of(&b), None, "there is only one hidden answer");
    }

    #[test]
    fn a_section_goes_along_when_another_runner_serves_the_session() {
        let old = s();
        let new = SessionRef {
            runner: "thalamus-harness".into(),
            ..s()
        };
        let mut read = SessionRead::default();
        assert!(!read.carry(&new));
        read.set_asked(&old);
        read.apply(&old, Ok(42));
        assert!(read.carry(&new));
        assert!(!read.carry(&new));
        assert_eq!(read.of(&new), Some(&Ok(42)));
        assert!(!read.asked(&new), "it is still to be read under this name");
        read.set_asked(&new);
        assert!(!read.apply(&new, Err("offline".into())));
        assert_eq!(read.of(&new), Some(&Ok(42)));
        // One that is out of sight goes along as well, and a failure doesn't.
        read.keep_for_revisit(|_| false);
        assert!(read.carry(&old));
        assert_eq!(read.of(&old), Some(&Ok(42)));
        let mut read = SessionRead::<u32>::default();
        read.set_asked(&old);
        read.apply(&old, Err("offline".into()));
        assert!(!read.carry(&new));
        let other = SessionRef {
            session: "other".into(),
            ..s()
        };
        assert!(!read.carry(&other));
    }

    #[test]
    fn a_watch_notice_names_the_sessions_to_read_again_and_keeps_its_cursor() {
        let first = notice(&served(fixture!(
            "mc-app-read/context.watch/first-no-cursor.json"
        )))
        .unwrap();
        assert_eq!(
            first,
            Notice {
                cursor: "abc:0".into(),
                sessions: vec![s()]
            }
        );
        let changes = notice(&served(fixture!("mc-app-read/context.watch/changes.json"))).unwrap();
        assert_eq!(changes.cursor, "abc:1");
        assert_eq!(changes.sessions, vec![s()]);
        // A watch already current still answers, naming nothing to read.
        let current = notice(&served(fixture!(
            "mc-app-read/context.watch/first-current-cursor.json"
        )))
        .unwrap();
        assert!(current.sessions.is_empty());
        // The management surface wraps its notices; the app's route does not.
        assert!(
            notice(&served(fixture!(
                "mc-app-read/context.watch/management-changes.json"
            )))
            .is_err()
        );
    }

    #[test]
    fn a_lagged_watch_reopens_at_once_and_other_refusals_wait() {
        let refusal = |sample: &str| {
            let value: Value = serde_json::from_str(sample).unwrap();
            CallError::Module(serde_json::from_value(value["refusal"].clone()).unwrap())
        };
        let lagged = refusal(fixture!("mc-app-read/context.watch/refusal-lagged.json"));
        assert_eq!(end_of(&lagged), End::Lagged);
        let limit = refusal(fixture!("mc-app-read/context.watch/refusal.json"));
        assert_eq!(
            end_of(&limit),
            End::Failed("Context and Memory Manager couldn’t give the context.".into())
        );
    }

    #[test]
    fn context_section_reports_only_changed_answers_for_still_held_sessions() {
        let session = SessionRef {
            runner: "broca".into(),
            harness: "broca".into(),
            session: "home".into(),
        };
        let mut read = SessionRead::default();
        assert!(!read.apply(&session, Ok(vec![1])));
        read.set_asked(&session);
        assert!(read.apply(&session, Ok(vec![1])));
        assert!(!read.apply(&session, Ok(vec![1])));
        assert!(read.apply(&session, Ok(vec![])));
        assert!(!read.apply(&session, Ok(vec![])));
    }

    #[test]
    fn context_section_keeps_its_last_good_reading_and_logs_changed_failures() {
        let session = s();
        let mut read = SessionRead::default();
        let unavailable = || Err("Magic Context isn’t running right now.".to_owned());
        let timeout = || Err("Magic Context didn’t answer in time.".to_owned());
        let lines = crate::log::capture(|| {
            read.set_asked(&session);
            assert!(read.of(&session).is_none());
            assert!(read.apply(&session, unavailable()));
            assert_eq!(read.of(&session), Some(&unavailable()));
            assert!(!read.apply(&session, unavailable()));
            assert!(read.apply(&session, Ok(42)));

            let changed = read.apply(&session, unavailable());
            assert_eq!(
                read.of(&session),
                Some(&Ok(42)),
                "a failed refresh must leave the last good figures on screen"
            );
            assert!(!changed, "an invisible failure doesn't rebuild a pane");
            assert!(!read.apply(&session, unavailable()));
            assert!(!read.apply(&session, timeout()));
            assert!(!read.apply(&session, timeout()));
            assert_eq!(read.of(&session), Some(&Ok(42)));
            assert!(!read.apply(&session, Ok(42)));
            assert!(!read.apply(&session, timeout()));
            assert!(read.apply(&session, Ok(97)));
            assert_eq!(read.of(&session), Some(&Ok(97)));
        });
        let logged: Vec<_> = lines
            .iter()
            .map(|line| line.split_once("context: s: ").unwrap().1.trim_end())
            .collect();
        assert_eq!(
            logged,
            [
                unavailable().unwrap_err(),
                unavailable().unwrap_err(),
                timeout().unwrap_err(),
                timeout().unwrap_err()
            ]
        );
    }

    #[test]
    fn reading_again_marks_only_sections_already_held() {
        let mut reads = Metas::default();
        reads.read_again(&s());
        assert!(reads.by.is_empty(), "a session not held stays unheld");
        reads.set_asked(&s());
        assert!(reads.asked(&s()));
        reads.read_again(&s());
        assert!(!reads.asked(&s()));
    }

    #[test]
    fn the_meta_row_reads_its_counts_and_its_cache_time() {
        let meta = meta(&served(fixture!("mc-app-read/session_data.read/meta.json"))).unwrap();
        assert_eq!(
            (
                meta.compartment_count,
                meta.newest_compartment_at_ms,
                meta.queued_stamp_count
            ),
            (1, Some(20), 1)
        );
        assert!(!meta.compartment_in_progress);
        assert_eq!(
            (meta.historian_failure_count, meta.memory_block_count),
            (0, 0)
        );
        // The sample's session sets no time to live and has had no response.
        assert_eq!((meta.cache_ttl, meta.last_response_time_ms), (None, None));
    }

    #[test]
    fn a_cache_time_to_live_reads_as_magic_context_spells_it() {
        assert_eq!(ttl_ms("5m"), Some(300_000));
        assert_eq!(ttl_ms("300s"), Some(300_000));
        assert_eq!(ttl_ms("1h"), Some(3_600_000));
        assert_eq!(ttl_ms("1.5m"), Some(90_000));
        // Bare digits are milliseconds.
        assert_eq!(ttl_ms("1500"), Some(1_500));
        for unreadable in ["never", "5x", "m", "-1m", ""] {
            assert_eq!(ttl_ms(unreadable), None, "{unreadable:?}");
        }
    }

    #[test]
    fn a_breakdown_keeps_unknown_sizes_unknown() {
        let provider = breakdown(&served(fixture!(
            "mc-app-read/session_data.read/token-breakdown-provider.json"
        )))
        .unwrap();
        assert!(provider.managed);
        assert_eq!(
            provider.total,
            Some(Count {
                tokens: Some(80),
                source: Some("provider".into())
            })
        );
        assert_eq!(
            provider.window,
            Some(Count {
                tokens: None,
                source: None
            })
        );
        assert_eq!(provider.unattributed, Some(80));
        let tools = provider
            .parts
            .iter()
            .find(|p| p.part == "tool_definitions")
            .unwrap();
        assert_eq!(
            (tools.tokens, tools.estimate),
            (None, true),
            "an unknown size is not zero"
        );
        let memory = provider.parts.iter().find(|p| p.part == "memory").unwrap();
        assert_eq!((memory.tokens, memory.count), (Some(0), Some(0)));

        let unmanaged = breakdown(&served(fixture!(
            "mc-app-read/session_data.read/token-breakdown-unmanaged.json"
        )))
        .unwrap();
        assert!(!unmanaged.managed);
        assert!(unmanaged.parts.is_empty());
        assert_eq!((unmanaged.total, unmanaged.window), (None, None));
    }

    #[test]
    fn a_session_magic_context_never_managed_is_not_managed() {
        let session = SessionRef {
            harness: "opencode".into(),
            runner: "opencode".into(),
            session: "s".into(),
        };
        let overlay_of = |sample: &str| {
            let States::Ready { messages, .. } = states(&served(sample)).unwrap() else {
                panic!("ready")
            };
            Overlay {
                states: messages
                    .into_iter()
                    .map(|m| (m.message_id.clone(), m))
                    .collect(),
                ..Overlay::default()
            }
        };
        let never = overlay_of(fixture!("mc-app-read/context.states/never-managed.json"));
        assert!(!never.manages());
        let managed = overlay_of(fixture!(
            "mc-app-read/context.states/matrix-standalone.json"
        ));
        assert!(managed.manages());
        // Each session has its own overlay, so states about one say nothing
        // about another.
        let mut all = Overlays::default();
        all.by.insert(session.clone(), managed);
        let other = SessionRef {
            session: "other".into(),
            ..session.clone()
        };
        assert!(all.of(&session).is_some_and(Overlay::manages));
        assert!(all.of(&other).is_none(), "states are about one session");
    }

    /// The set's two new token breakdowns read through the reader the
    /// Context pane uses: the one beside the unsent parts, and the one whose
    /// history holds a stretch item (a super summary), with the messages it
    /// stands for.
    #[test]
    fn the_tagged_breakdowns_beside_unsent_parts_and_stretches_read() {
        for raw in [
            fixture!("mc-app-read-samples-v26/token-breakdown-not-sent.json"),
            fixture!("mc-app-read-samples-v26/token-breakdown-stretches.json"),
        ] {
            let sample: Value = serde_json::from_str(raw).unwrap();
            let body = result_of(&serde_json::to_vec(&sample["response"]).unwrap()).unwrap();
            let read = breakdown(&body).unwrap();
            assert!(!read.parts.is_empty(), "the breakdown has parts");
            if raw.contains("\"stretch\"") {
                let items = read.items.unwrap();
                let stretch = items.iter().find(|item| item.item == "stretch").unwrap();
                assert_eq!(
                    (stretch.first_message, stretch.last_message, stretch.tokens),
                    (Some(1), Some(14), Some(20))
                );
                let summary = items.iter().find(|item| item.item == "summary").unwrap();
                assert_eq!(summary.first_message, None, "only a stretch has a span");
            }
        }
    }

    #[test]
    fn breakdown_keeps_user_messages_and_notices_by_name() {
        let sample: Value =
            serde_json::from_str(fixture!("mc-app-read-samples-v18/token-breakdown.json")).unwrap();
        let body = result_of(&serde_json::to_vec(&sample["response"]).unwrap()).unwrap();
        let mut read = breakdown(&body).unwrap();
        read.parts.reverse();
        let part = |name: &str| read.parts.iter().find(|part| part.part == name).unwrap();
        assert_eq!(
            (part("user_messages").tokens, part("user_messages").estimate),
            (Some(3), false)
        );
        // Notices count other agents' words too, never the person's.
        assert_eq!(
            (part("notices").tokens, part("notices").estimate),
            (Some(9), false)
        );
        assert_eq!(
            (part("history_raw").tokens, part("history_raw").estimate),
            (Some(3), false)
        );
        assert_eq!(part("last_user_message").tokens, Some(0));
        assert_eq!(read.total.and_then(|total| total.tokens), Some(80));
    }

    #[test]
    fn every_part_and_every_item_before_the_messages_has_its_tokens() {
        let wrapped = |sample: &str| -> Vec<u8> {
            let sample: Value = serde_json::from_str(sample).unwrap();
            result_of(&serde_json::to_vec(&sample["response"]).unwrap()).unwrap()
        };
        let States::Ready { messages, .. } =
            states(&wrapped(fixture!("mc-app-read-samples-v18/states.json"))).unwrap()
        else {
            panic!("ready states");
        };
        let m2 = messages.iter().find(|m| m.message_id == "m2").unwrap();
        let items = m2.items.as_ref().expect("m2 lists its parts");
        let tool = items.iter().find(|item| item.kind == "tool").unwrap();
        assert_eq!(
            (
                &tool.part_ref,
                tool.tool.as_deref(),
                tool.tokens,
                tool.source.as_str(),
                tool.state.as_str()
            ),
            (
                &PartRef::PartKey("tool".into()),
                Some("read"),
                Some(700),
                "runner",
                "live"
            )
        );
        let breakdown = breakdown(&wrapped(fixture!(
            "mc-app-read-samples-v18/token-breakdown.json"
        )))
        .unwrap();
        // The reasoning the model is shown again is a part of its own, found
        // by name: its place in the list moved the last message along.
        let reasoning = breakdown.parts.iter().find(|p| p.part == "reasoning");
        assert_eq!(reasoning.and_then(|p| p.tokens), Some(1001));
        let items = breakdown.items.expect("the head's items");
        let kinds: Vec<&str> = items.iter().map(|item| item.item.as_str()).collect();
        assert_eq!(
            kinds,
            [
                "system_prompt",
                "tool_definitions",
                "notes",
                "memory",
                "project_docs",
                "user_profile",
                "summary"
            ]
        );
        assert_eq!(items[1].tokens, None, "an estimate with no count");
        // The runner's notes, which v10 added beside the tool definitions.
        assert_eq!(
            (items[2].tokens, items[2].source.as_str()),
            (Some(11), "runner")
        );
        assert_eq!(
            (
                items[6].compartment_id.as_deref(),
                items[6].tier,
                items[6].tokens
            ),
            (Some("1"), Some(1), Some(9))
        );
    }

    #[test]
    fn replies_are_read_from_inside_result_and_a_bare_one_is_not() {
        // Magic Context wraps every reply and notice.
        let wrapped = |sample: &str| -> Vec<u8> {
            let sample: Value = serde_json::from_str(sample).unwrap();
            let body = serde_json::to_vec(&sample["response"]).unwrap();
            assert!(
                sample["response"].get("result").is_some(),
                "a wrapped sample"
            );
            result_of(&body).unwrap()
        };
        let meta = meta(&wrapped(fixture!("mc-app-read-samples-v18/meta.json"))).unwrap();
        assert_eq!(
            (
                meta.compartment_count,
                meta.queued_stamp_count,
                meta.last_response_time_ms
            ),
            (1, 1, Some(30))
        );
        let breakdown = breakdown(&wrapped(fixture!(
            "mc-app-read-samples-v18/token-breakdown.json"
        )))
        .unwrap();
        assert!(breakdown.managed);
        assert_eq!(breakdown.window.and_then(|w| w.tokens), Some(99_000));
        let States::Ready { messages, .. } =
            states(&wrapped(fixture!("mc-app-read-samples-v18/states.json"))).unwrap()
        else {
            panic!("ready states");
        };
        assert_eq!(messages[0].state, State::Summarized);
        assert_eq!(
            messages[1].stamped_parts[0].part_ref,
            PartRef::PartKey("p".into())
        );
        let first = notice(&wrapped(fixture!("mc-app-read-samples-v18/watch.json"))).unwrap();
        assert_eq!(first.cursor, "abc:0");
        // A bare reply, as Magic Context sent before it wrapped them, isn't
        // taken for a reply.
        let bare = served(fixture!("mc-app-read/session_data.read/meta.json"));
        assert!(result_of(&bare).is_err());
    }

    /// A session's meta row can carry `memory_packs`, which says whether the
    /// project's memory pack is in use and why not when it isn't. The details
    /// dialog's Memory row says what it holds when Entorhinal records no pack
    /// for the project. The row must read whole in every state Magic Context
    /// sends, with its other figures as they are without one, and the pack
    /// as each sample pins it.
    #[test]
    fn meta_reads_whole_with_a_memory_pack_in_any_state() {
        let read = |sample: &str| {
            let sample: Value = serde_json::from_str(sample).unwrap();
            let packs = sample["response"]["result"]["row"]["memory_packs"].clone();
            let body = serde_json::to_vec(&sample["response"]).unwrap();
            (meta(&result_of(&body).unwrap()), packs)
        };
        let (plain, none) = read(fixture!("mc-app-read-samples-v26/meta.json"));
        assert!(none.is_null(), "the plain sample carries no memory pack");
        let plain = plain.unwrap();
        assert_eq!(plain.memory_packs, None, "absent, not an empty pack");
        let pack =
            |state, name: Option<&str>, version: Option<&str>, reason: Option<&str>| MemoryPack {
                state,
                name: name.map(Into::into),
                version: version.map(Into::into),
                reason: reason.map(Into::into),
            };
        for (state, sample, expected) in [
            (
                "chosen",
                fixture!("mc-app-read-samples-v26/meta-memory-pack-chosen.json"),
                pack(
                    MemoryPackState::Chosen,
                    Some("@cortexkit/memory-swe"),
                    Some("1.1.0"),
                    None,
                ),
            ),
            (
                "unresolved",
                fixture!("mc-app-read-samples-v26/meta-memory-pack-unresolved.json"),
                pack(
                    MemoryPackState::Unresolved,
                    None,
                    None,
                    Some("This project's category has no memory pack on this computer"),
                ),
            ),
            (
                "conflict",
                fixture!("mc-app-read-samples-v26/meta-memory-pack-conflict.json"),
                pack(
                    MemoryPackState::Conflict,
                    None,
                    None,
                    Some("More than one memory pack claims this session"),
                ),
            ),
            (
                "blocked",
                fixture!("mc-app-read-samples-v26/meta-memory-pack-blocked.json"),
                pack(
                    MemoryPackState::Blocked,
                    Some("example-pack"),
                    Some("2.0.0"),
                    Some("This session's memory pack is blocked"),
                ),
            ),
            (
                "unavailable",
                fixture!("mc-app-read-samples-v26/meta-memory-pack-unavailable.json"),
                pack(
                    MemoryPackState::Unavailable,
                    Some("example-pack"),
                    Some("2.0.0"),
                    Some("This session's memory pack is not on this computer"),
                ),
            ),
        ] {
            let (row, packs) = read(sample);
            assert_eq!(packs["project"]["state"], state, "the sample's own state");
            let row = row.unwrap_or_else(|error| panic!("{state}: {error}"));
            assert_eq!(
                row.historian_failure_count, plain.historian_failure_count,
                "{state}"
            );
            assert_eq!(
                row.memory_packs,
                Some(MemoryPacks {
                    project: Some(expected)
                }),
                "{state}"
            );
        }
    }

    /// A state this app doesn't know reads as the word Magic Context sent,
    /// not as a failure that would lose the whole row; a member it doesn't
    /// know is left unread; and `memory_packs` with no project pack is told
    /// apart from no `memory_packs` at all.
    #[test]
    fn a_memory_pack_reads_an_unknown_state_and_tells_absent_from_empty() {
        let mut sample: Value = serde_json::from_str(fixture!(
            "mc-app-read-samples-v26/meta-memory-pack-conflict.json"
        ))
        .unwrap();
        let packs = &mut sample["response"]["result"]["row"]["memory_packs"];
        packs["project"]["state"] = "paused".into();
        packs["agent"] = serde_json::json!({"state": "chosen", "name": "@example/agent"});
        let body = serde_json::to_vec(&sample["response"]).unwrap();
        let row = meta(&result_of(&body).unwrap());
        let project = row
            .as_ref()
            .ok()
            .and_then(|row| row.memory_packs.as_ref()?.project.clone());
        assert_eq!(
            project.as_ref().map(|project| &project.state),
            Some(&MemoryPackState::Other("paused".into())),
            "{row:?}"
        );
        assert_eq!(
            project.and_then(|project| project.reason).as_deref(),
            Some("More than one memory pack claims this session")
        );

        sample["response"]["result"]["row"]["memory_packs"] = serde_json::json!({});
        let body = serde_json::to_vec(&sample["response"]).unwrap();
        let row = meta(&result_of(&body).unwrap()).unwrap();
        assert_eq!(row.memory_packs, Some(MemoryPacks { project: None }));
    }

    /// Magic Context counts every failure a session ever had, and since its
    /// `mc-app-read-samples-v22` build also the failures since the last stored
    /// summary and when the last error happened. A session that failed and
    /// recovered keeps its old count and error text while its current
    /// failures are zero; an older Magic Context reports neither new member,
    /// which reads as not known, never as zero.
    #[test]
    fn meta_tells_the_historians_current_failures_from_its_old_ones() {
        let read = |sample: &str| {
            let sample: Value = serde_json::from_str(sample).unwrap();
            let body = serde_json::to_vec(&sample["response"]).unwrap();
            let meta = meta(&result_of(&body).unwrap()).unwrap();
            (
                meta.historian_failure_count,
                meta.historian_failures_since_success,
                meta.historian_last_error,
                meta.historian_last_error_at_ms,
            )
        };
        assert_eq!(
            read(fixture!("mc-app-read-samples-v26/meta.json")),
            (0, Some(0), None, None),
            "never failed"
        );
        assert_eq!(
            read(fixture!(
                "mc-app-read-samples-v26/meta-historian-recovered.json"
            )),
            (
                3,
                Some(0),
                Some("summary timed out".into()),
                Some(1_699_999_800_000)
            ),
            "failed three times, then stored a summary"
        );
        assert_eq!(
            read(fixture!(
                "mc-app-read-samples-v26/meta-historian-failing.json"
            )),
            (
                3,
                Some(2),
                Some("summary timed out".into()),
                Some(1_699_999_950_000)
            ),
            "failing now"
        );
        // The same row as an older Magic Context sent it.
        assert_eq!(
            read(fixture!("mc-app-read-samples-v18/meta.json")),
            (0, None, None, None)
        );
    }

    /// Magic Context's meta says where it starts reducing the context, in the
    /// same usable window the breakdown reports; one that doesn't say has no
    /// threshold.
    #[test]
    fn meta_carries_the_threshold_where_context_is_reduced() {
        let sample: Value =
            serde_json::from_str(fixture!("mc-app-read-samples-v18/meta.json")).unwrap();
        let body = serde_json::to_vec(&sample["response"]).unwrap();
        let read = meta(&result_of(&body).unwrap()).unwrap();
        assert_eq!(
            read.execute_threshold,
            Some(Threshold {
                percentage: 65.,
                tokens: Some(64_350),
                source: "default".into(),
            })
        );
        // An older Magic Context's meta, sent before it reported a threshold.
        let older = served(fixture!("mc-app-read/session_data.read/meta.json"));
        assert_eq!(meta(&older).unwrap().execute_threshold, None);
    }
}
