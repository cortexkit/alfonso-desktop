//! What each Alfonso is doing, from Prefrontal's fleet view: whether
//! its session is in a turn, its board's status line and lanes, its running
//! work, how many of its asks wait on the person, and which session it lives
//! in.
//!
//! The app follows `fleet.status_watch`. Opened with no cursor to resume
//! from, its first notice is a `resync` carrying every row; opened from a
//! usable cursor, it starts with `changes`. A `changes` notice carries, per
//! Alfonso, its whole row when it entered, `{agentId, removed: true}` when it
//! left, or a patch with only the fields that changed, where `null` means the
//! field is now absent. A batch too large for one notice comes in parts that
//! share one cursor, and only its last part has `final: true`; the app moves
//! its cursor only then. A resync split this way sends only its first part
//! as `resync` and the rest as `changes`, so from a resync until a `final`
//! part, every part belongs to the resync. When the watch ends or fails, the
//! app opens it again from that cursor, after a growing pause, and gets the
//! changes since, or a new resync if Prefrontal restarted or the cursor is too
//! old. A resync that arrived only in part is dropped then; the rows held stay
//! meanwhile.
//!
//! The rows' rules (Agent Coordination's fleet two-call contract): an absent
//! field keeps the meaning the contract gives it, so an absent
//! `pendingAskCount` means Prefrontal cannot tell, never zero; rows are
//! decoded one at a time, so one row this app cannot read is reported and left
//! out rather than losing the rest.

use std::{collections::HashMap, sync::Arc, time::Duration};

use serde::Deserialize;
use serde_json::{Map, Value};
use subc_client_rs::{SubcConsumer, SubscribeOptions};
use tokio::sync::mpsc;

use super::conn::Conn;
use super::released::{self, ReleasedHere};
use super::start_status::StartNews;
use super::{Op, describe_core};

pub mod plans;

pub use alfonso_chat::activity::Activity;

/// The status line an Alfonso last posted on its board.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub struct BoardStatus {
    /// Optional; the contract does not say what its absence means, so the
    /// app then shows no status line.
    pub status_text: Option<String>,
    /// Its own word for its state, such as "working" or "waiting"; open, so
    /// a new word reaches the app as it is.
    pub status_state: Option<String>,
    pub updated_at_ms: Option<i64>,
    /// Its live lanes in board order, at most 20, each summed up. Absent from
    /// a Prefrontal older than the summary, which is not the same as no lanes.
    /// A lane this app cannot read is left out, not the whole row.
    #[serde(default, deserialize_with = "readable_lanes")]
    pub lanes: Option<Vec<LaneSummary>>,
    /// Whether it has more lanes than `lanes` holds.
    #[serde(default)]
    pub truncated: bool,
}

/// One board lane, summed up: how many of its items are in each state, and
/// how many of its blocked items wait on the person.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub struct LaneSummary {
    pub lane_id: String,
    pub title: String,
    pub pending: u32,
    pub active: u32,
    pub blocked: u32,
    pub done: u32,
    /// Counted among `blocked`.
    pub on_user: u32,
}

/// How many pieces of delegated work an Alfonso has running now, by kind.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Hash)]
pub struct RunningWork {
    pub masons: u32,
    pub sidekicks: u32,
    pub consults: u32,
    pub campaigns: u32,
}

/// The lanes of a board summary, leaving out each lane this app cannot read.
fn readable_lanes<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Vec<LaneSummary>>, D::Error> {
    let lanes: Option<Vec<Value>> = Option::deserialize(d)?;
    Ok(lanes.map(|lanes| {
        lanes
            .into_iter()
            .filter_map(|lane| match serde_json::from_value(lane) {
                Ok(lane) => Some(lane),
                Err(error) => {
                    log_line!("fleet: skipped a lane: {error}");
                    None
                }
            })
            .collect()
    }))
}

/// An Alfonso's project, or none when this app cannot read it: it only adds
/// links, so it must never cost the row it rides on.
pub(crate) fn readable_project<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<crate::references::Project>, D::Error> {
    let project: Option<Value> = Option::deserialize(d)?;
    Ok(project.and_then(|project| read_project(project, "fleet")))
}

/// Reads a project Prefrontal sent, logging and leaving out one this app can't
/// read; `from` names the read for the log.
pub(crate) fn read_project(project: Value, from: &str) -> Option<crate::references::Project> {
    match serde_json::from_value(project) {
        Ok(project) => Some(project),
        Err(error) => {
            log_line!("{from}: skipped a project: {error}");
            None
        }
    }
}

/// A running-work summary, or none when this app cannot read it, so the rest
/// of the row still reads.
fn readable_work<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<RunningWork>, D::Error> {
    let work: Option<Value> = Option::deserialize(d)?;
    Ok(work.and_then(|work| match serde_json::from_value(work) {
        Ok(work) => Some(work),
        Err(error) => {
            log_line!("fleet: skipped running work: {error}");
            None
        }
    }))
}

fn readable_release<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<ReleasedHere>, D::Error> {
    let release = Value::deserialize(d)?;
    Ok(released::read(&release, "fleet"))
}

/// The session an Alfonso lives in.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Session {
    pub harness: String,
    /// "active" today. Older builds of Prefrontal also sent "sleeping" for a
    /// parked harness. The app keeps the word as it comes and gives no value
    /// of it a meaning: a held Alfonso is known by its hold layers.
    pub state: String,
    /// Absent when Prefrontal does not know the session's id.
    pub session: Option<String>,
}

/// A workspace as Prefrontal identifies it on a fleet row or in details.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Workspace {
    pub id: String,
    /// Null or absent before Prefrontal knows the workspace's display name.
    #[serde(default)]
    pub name: Option<String>,
}

/// A failure on the last finished turn of a chat.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct LastTurnFailed {
    pub at_ms: i64,
    pub code: String,
    pub message: String,
    pub in_a_row: u64,
}

pub(super) fn readable_last_turn_failed<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<LastTurnFailed>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).ok())
}

/// A turn held until something outside the Fonso changes. The next try is
/// optional and does not promise that work will resume then.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct TurnPause {
    pub reason: String,
    pub since_ms: i64,
    pub next_ms: Option<i64>,
}

fn readable_pause<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<TurnPause>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).ok())
}

/// One Alfonso's row.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Residence {
    pub agent_id: String,
    #[serde(default, deserialize_with = "super::start_status::fleet_status")]
    pub status: Option<super::start_status::StartStatus>,
    /// Absent for workspace agents or before Prefrontal knows their project.
    /// One this app can't read is left out, so the rest of the row
    /// still reads.
    #[serde(default, deserialize_with = "readable_project")]
    pub project: Option<crate::references::Project>,
    /// Null when the Alfonso has no resident session.
    pub residence: Option<Session>,
    /// Absent when Prefrontal has no recorded local release. An unreadable
    /// release is left out so the rest of the row still reads.
    #[serde(default, deserialize_with = "readable_release")]
    pub released_here: Option<ReleasedHere>,
    pub board: Option<BoardStatus>,
    /// The newest of its pending asks to the person and its board update.
    pub latest_activity_ms: Option<i64>,
    /// Absent when Prefrontal cannot tell which asks are this Alfonso's, which
    /// is not the same as none.
    pub pending_ask_count: Option<u64>,
    /// The notices it sent the person that they haven't read. Absent when
    /// Prefrontal gives no count, which is not the same as none.
    pub unread_notice_count: Option<u64>,
    pub activity: Activity,
    /// When `activity` last changed; absent while it is unknown.
    pub activity_at_ms: Option<i64>,
    /// Omitted by older services and by a full row with no pause. The watch
    /// merges this field before decoding the row, so a patch can leave it alone.
    #[serde(default, deserialize_with = "readable_pause")]
    pub paused: Option<TurnPause>,
    /// Omitted after a successful turn and by older services. An unreadable
    /// failure is left out so the rest of the row still reads.
    #[serde(
        rename = "last_turn_failed",
        default,
        deserialize_with = "readable_last_turn_failed"
    )]
    pub last_turn_failed: Option<LastTurnFailed>,
    /// Its delegated work running now. Absent when Prefrontal gives no count,
    /// or one this app cannot read, which is not the same as none running.
    #[serde(default, deserialize_with = "readable_work")]
    pub work: Option<RunningWork>,
    /// The parts of the row Prefrontal couldn't read this time: `board`, `asks`
    /// or `work`. Their fields keep the last value Prefrontal sent (see
    /// [`merge`]). Prefrontal leaves it out of a row it read whole, so absent
    /// means none.
    #[serde(default)]
    pub unavailable_groups: Vec<String>,
    /// Its do-not-disturb holds in force. Prefrontal names them in snake case
    /// and leaves the field out when none applies, so absent means none.
    #[serde(rename = "dnd_layers", default)]
    pub dnd_layers: Vec<crate::model::DndLayer>,
    /// Its move to another harness while one is open, stuck included.
    /// Prefrontal leaves the member out when none is open; one this app
    /// can't read is left out too, so the rest of the row still reads.
    #[serde(
        default,
        deserialize_with = "super::harness_switch::readable_fleet_switch"
    )]
    pub switch: Option<super::harness_switch::FleetSwitch>,
    /// The Alfonso it reports to, when it was hired into a project under
    /// one. Prefrontal leaves it out for every other Alfonso, and a Prefrontal
    /// older than hiring sends none.
    #[serde(default)]
    pub supervisor_agent_id: Option<String>,
    #[serde(flatten)]
    pub reporting: super::reporting::ReportingLinks,
    /// Its workspace seat, such as `workspace_head`. Absent when Prefrontal
    /// reports no seat; unrecognized seat values are kept as sent.
    #[serde(default)]
    pub seat: Option<String>,
    /// The workspace for its seat; absent when Prefrontal does not report one.
    #[serde(default)]
    pub workspace: Option<Workspace>,
    /// A newer plan that waits for this Alfonso's runner to take it.
    /// Prefrontal omits model-only changes. One this app can't read is
    /// left out too, so the rest of the row still reads.
    #[serde(default, deserialize_with = "super::plan_change::readable_waiting")]
    pub plan: Option<super::plan_change::Waiting>,
}

/// The row fields Prefrontal leaves out while a group it names in
/// `unavailableGroups` can't be read. `latestActivityMs` comes from the board
/// and the asks, so it goes with either.
fn group_fields(group: &str) -> &'static [&'static str] {
    match group {
        "board" => &["board", "latestActivityMs"],
        "asks" => &["pendingAskCount", "latestActivityMs"],
        "work" => &["work"],
        _ => &[],
    }
}

/// The fields `entry` says Prefrontal couldn't read, which keep their
/// last value.
fn unreadable_fields(entry: &Map<String, Value>) -> Vec<&'static str> {
    entry
        .get("unavailableGroups")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .flat_map(group_fields)
        .copied()
        .collect()
}

/// The fleet's rows by agent id, as Prefrontal's fleet view last said.
#[derive(Default)]
pub struct Residences {
    pub rows: HashMap<String, Residence>,
    /// Whether a whole resync has arrived, so an empty fleet is known to be
    /// empty rather than not read yet.
    pub read: bool,
    /// Each Alfonso's row as Prefrontal sent it, which patches merge into.
    held: HashMap<String, Map<String, Value>>,
    /// The rows of a resync whose final part has not arrived yet, which then
    /// replace `held`.
    resync: Option<HashMap<String, Map<String, Value>>>,
    /// How many of the notices to the person they haven't read, across the
    /// fleet, as the last notice that carried a count said; none before one
    /// has, or from a Prefrontal that doesn't count notices.
    pub unread_notices: Option<u64>,
    /// How many Alfonsos had a session, of how many, when the log last said.
    residents_said: Option<(usize, usize)>,
    /// Whether that count stays out of the log: a paired computer's fleet,
    /// followed only for the plans waiting there, isn't this computer's.
    quiet: bool,
}

/// What a notice says to do with the rows.
#[derive(Debug, PartialEq)]
enum Kind {
    /// Every row, replacing those held.
    Resync,
    /// Rows that entered, changed or left.
    Changes,
    /// A kind this app does not know, which it passes over.
    Other(String),
}

/// One notice of `fleet.status_watch`, or one part of a batch.
#[derive(Debug)]
pub struct Notice {
    kind: Kind,
    /// Where the fleet view stands once the whole batch is applied.
    cursor: String,
    /// Whether this is its batch's last part.
    last: bool,
    agents: Vec<Map<String, Value>>,
    unread_notices: Option<u64>,
}

#[derive(Deserialize)]
struct RawNotice {
    kind: String,
    cursor: String,
    #[serde(rename = "final")]
    last: bool,
    agents: Vec<Value>,
    /// Absent from a Prefrontal that doesn't count notices to the person.
    #[serde(rename = "unreadNoticeCount", default)]
    unread_notices: Option<u64>,
}

/// A notice's body, keeping only the `agents` entries that are objects with a
/// string `agentId`.
fn notice(bytes: &[u8]) -> Result<Notice, String> {
    let raw: RawNotice = serde_json::from_slice(bytes)
        .map_err(|error| format!("a notice this app cannot read: {error}"))?;
    let agents = raw
        .agents
        .into_iter()
        .filter_map(|entry| match entry {
            Value::Object(row) if row.get("agentId").is_some_and(Value::is_string) => Some(row),
            other => {
                log_line!("fleet: skipped an entry without a Fonso: {other}");
                None
            }
        })
        .collect();
    Ok(Notice {
        kind: match raw.kind.as_str() {
            "resync" => Kind::Resync,
            "changes" => Kind::Changes,
            _ => Kind::Other(raw.kind),
        },
        cursor: raw.cursor,
        last: raw.last,
        agents,
        unread_notices: raw.unread_notices,
    })
}

/// A notice body as [`notice`] reads it, for other modules' tests.
#[cfg(any(test, feature = "test-support"))]
pub fn notice_for_tests(bytes: &[u8]) -> Notice {
    notice(bytes).unwrap()
}

/// The agent id of an entry [`notice`] kept.
fn agent_id(row: &Map<String, Value>) -> String {
    row.get("agentId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// `raw` as a row, or none when this app cannot read it, which is reported.
fn decoded(id: &str, raw: &Map<String, Value>) -> Option<Residence> {
    match serde_json::from_value(Value::Object(raw.clone())) {
        Ok(row) => Some(row),
        Err(error) => {
            log_line!("fleet: skipped a row this app cannot read, {id}: {error}");
            None
        }
    }
}

/// What the watch sends the window.
#[derive(Debug)]
pub enum Update {
    Notice(Notice),
    /// The watch is opening, so a resync received only in part is dropped.
    Reopened,
    /// The watch ended or failed and opens again only from nothing
    /// ([`Reopen::Afresh`]): what it said so far no longer counts, and only
    /// the whole resync it opens with counts again. A resync received only
    /// in part is dropped.
    Ended,
}

#[derive(Debug, Default)]
pub struct Changes {
    pub agents: Vec<String>,
    /// Old and new home chats, even when board and activity times stayed put.
    pub homes: Vec<HomeChange>,
    /// The unread notice count or completion of the first resync changed.
    pub fleet: bool,
    /// A resync's last part arrived, so the rows held are the whole fleet
    /// as the watch reported it, whether or not any of them changed.
    pub resynced: bool,
    /// The Fonsos whose start this notice said something of, changed or not:
    /// their row entered, or a patch named its status. A patch of another
    /// field says nothing of it. A resync says it of every row, and lists
    /// none here.
    starts: Vec<String>,
}

#[derive(Debug)]
pub struct HomeChange {
    pub agent: String,
    pub previous: Option<super::transcript::Key>,
    pub current: Option<super::transcript::Key>,
}

impl Changes {
    fn compare_home(&mut self, id: &str, old: Option<&Residence>, new: Option<&Residence>) {
        fn home(row: &Residence) -> Option<(&str, &str)> {
            let chat = row.residence.as_ref()?;
            Some((&chat.harness, chat.session.as_deref()?))
        }
        let (previous, current) = (old.and_then(home), new.and_then(home));
        if previous != current {
            let key = |(harness, session): (&str, &str)| (harness.to_owned(), session.to_owned());
            self.homes.push(HomeChange {
                agent: id.to_owned(),
                previous: previous.map(key),
                current: current.map(key),
            });
        }
    }

    pub fn is_empty(&self) -> bool {
        self.agents.is_empty() && !self.fleet
    }

    /// Whether the notice said anything of `agent`'s start, which
    /// [`Residences::start_news`] then holds.
    pub fn says_start(&self, agent: &str) -> bool {
        self.resynced || self.starts.iter().any(|said| said == agent)
    }
}

impl Residences {
    /// What `agent`'s row says of its start; none while no row is held, or
    /// when its status can't be read. A decoded row shows an unreadable
    /// status as none, which must not be taken for one that was cleared.
    pub fn start_news(&self, agent: &str) -> Option<StartNews> {
        super::start_status::news(self.held.get(agent)?.get("status"))
    }

    /// Reports changes to decoded rows and fleet metadata. Partial resyncs
    /// and raw rows kept for later patches are not visible on their own.
    pub fn apply(&mut self, update: Update) -> Changes {
        let notice = match update {
            Update::Reopened | Update::Ended => {
                self.resync = None;
                return Changes::default();
            }
            Update::Notice(notice) => notice,
        };
        let mut changed = Changes::default();
        if notice.unread_notices.is_some() {
            changed.fleet = self.unread_notices != notice.unread_notices;
            self.unread_notices = notice.unread_notices;
        }
        match notice.kind {
            // A resync's parts gather apart from the fleet held, which shows
            // until the last of them arrives.
            Kind::Resync => {
                self.resync.get_or_insert_with(HashMap::new);
            }
            Kind::Changes => {}
            Kind::Other(kind) => {
                log_line!("fleet: passed over a notice of kind {kind}");
                return changed;
            }
        }
        // From a resync until its final part, every part belongs to the
        // resync, whatever its kind; otherwise a notice changes the fleet held.
        let Some(parts) = self.resync.as_mut() else {
            changed.starts = notice
                .agents
                .iter()
                .filter(|entry| {
                    entry.contains_key("status") || !self.held.contains_key(&agent_id(entry))
                })
                .map(agent_id)
                .collect();
            for id in merge(&mut self.held, notice.agents, None) {
                let row = self.held.get(&id).and_then(|raw| decoded(&id, raw));
                if self.rows.get(&id) != row.as_ref() {
                    changed.compare_home(&id, self.rows.get(&id), row.as_ref());
                    changed.agents.push(id.clone());
                    match row {
                        Some(row) => self.rows.insert(id, row),
                        None => self.rows.remove(&id),
                    };
                }
            }
            self.say_residents();
            return changed;
        };
        merge(parts, notice.agents, Some(&self.held));
        if notice.last {
            self.held = self.resync.take().unwrap_or_default();
            let rows: HashMap<_, _> = self
                .held
                .iter()
                .filter_map(|(id, raw)| Some((id.clone(), decoded(id, raw)?)))
                .collect();
            changed.fleet |= !self.read;
            changed.resynced = true;
            for (id, old) in &self.rows {
                if rows.get(id) != Some(old) {
                    changed.compare_home(id, Some(old), rows.get(id));
                    changed.agents.push(id.clone());
                }
            }
            for (id, row) in rows.iter().filter(|(id, _)| !self.rows.contains_key(*id)) {
                changed.compare_home(id, None, Some(row));
                changed.agents.push(id.clone());
            }
            self.rows = rows;
            self.read = true;
            self.say_residents();
        }
        changed
    }

    /// How many Alfonsos have a session, of how many, when that differs
    /// from what the log last said.
    fn residents_changed(&mut self) -> Option<(usize, usize)> {
        let residents = self
            .rows
            .values()
            .filter(|row| row.residence.is_some())
            .count();
        let now = (residents, self.rows.len());
        (self.residents_said.replace(now) != Some(now)).then_some(now)
    }

    /// Logs how many Alfonsos have a session whenever that changes. A fleet
    /// that loses every session at once then shows in the log as that, at
    /// the second it happened; each pane alone only shows its own Alfonso
    /// without a chat.
    fn say_residents(&mut self) {
        if self.quiet {
            return;
        }
        if let Some((residents, all)) = self.residents_changed() {
            log_line!("fleet: {all} agents, {residents} with a session");
        }
    }
}

/// Applies a notice's `entries` to `rows`, and returns the ids they touched.
/// `{agentId, removed: true}` takes an Alfonso away; any other entry is its
/// whole row, when it entered, or a patch into the row held, where null takes
/// the field away.
///
/// A field of a group the entry names in `unavailableGroups` keeps its last
/// value: a patch's null for it is passed over, and a whole row that leaves
/// it out takes it from `before`, the rows held before a resync, so a board
/// Prefrontal couldn't read this time doesn't show as no board.
fn merge(
    rows: &mut HashMap<String, Map<String, Value>>,
    entries: Vec<Map<String, Value>>,
    before: Option<&HashMap<String, Map<String, Value>>>,
) -> Vec<String> {
    let mut touched = Vec::with_capacity(entries.len());
    for entry in entries {
        let id = agent_id(&entry);
        if entry.get("removed") == Some(&Value::Bool(true)) {
            rows.remove(&id);
        } else {
            let kept = unreadable_fields(&entry);
            let raw = rows.entry(id.clone()).or_default();
            if let Some(old) = before.and_then(|before| before.get(&id)) {
                for field in &kept {
                    if let (false, Some(value)) = (raw.contains_key(*field), old.get(*field)) {
                        raw.insert((*field).to_string(), value.clone());
                    }
                }
            }
            for (field, value) in entry {
                if value.is_null() {
                    if !kept.contains(&field.as_str()) {
                        raw.remove(&field);
                    }
                } else {
                    raw.insert(field, value);
                }
            }
        }
        touched.push(id);
    }
    touched
}

/// The cursor to open the watch from after `notice`: its batch's cursor once
/// the batch's last part has arrived, else the one `held` before it.
fn next_cursor(held: Option<String>, notice: &Notice) -> Option<String> {
    if notice.last {
        Some(notice.cursor.clone())
    } else {
        held
    }
}

/// The longest pause before watching again after the watch ended or failed.
const BACKOFF_MAX: Duration = Duration::from_secs(60);

/// What the log last said was wrong with the fleet watch. The watch tries
/// again every few seconds while Prefrontal is away, so a failure that
/// repeats is said once. The watch's return is said too: without that line
/// the log ends on the failure, and nothing in it tells a watch that
/// recovered from one that never did.
#[derive(Default)]
struct Trouble(Option<String>);

impl Trouble {
    /// The line to log for a failure, unless it only repeats the last one.
    fn failed(&mut self, reason: String) -> Option<String> {
        if self.0.as_ref() == Some(&reason) {
            return None;
        }
        let line = format!("fleet: {reason}");
        self.0 = Some(reason);
        Some(line)
    }

    /// The line to log when the watch delivers a notice, if a failure was
    /// said since it last did. The failure is forgotten, so the same one is
    /// said again when it comes back.
    fn delivered(&mut self) -> Option<&'static str> {
        self.0.take().map(|_| "fleet: following again")
    }
}

/// Where the fleet watch opens from again after it ended or failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reopen {
    /// From the last batch it finished, for the changes since: this
    /// computer's own fleet, whose rows stay on screen meanwhile.
    FromCursor,
    /// From nothing, so that it opens with a whole resync: a paired
    /// computer's report stops counting when its watch ends
    /// ([`Update::Ended`]), and counts again only once a new resync is whole.
    Afresh,
}

/// Follows this computer's fleet view for as long as the app runs, opening
/// the watch again from the last batch it finished whenever the watch ends.
pub async fn watch(consumer: Arc<SubcConsumer>, tx: mpsc::UnboundedSender<Update>) {
    follow(Conn::Here(consumer), Reopen::FromCursor, tx).await;
}

/// Follows the fleet view over `conn` until `tx` is dropped, opening the
/// watch again after a growing pause whenever it ends, from where `reopen`
/// says.
pub async fn follow(conn: Conn, reopen: Reopen, tx: mpsc::UnboundedSender<Update>) {
    let mut cursor: Option<String> = None;
    let mut delay = Duration::from_secs(1);
    let mut trouble = Trouble::default();
    fn say(line: Option<impl std::fmt::Display>) {
        if let Some(line) = line {
            log_line!("{line}");
        }
    }
    loop {
        if tx.send(Update::Reopened).is_err() {
            return;
        }
        let params = match &cursor {
            Some(cursor) => serde_json::json!({ "cursor": cursor }),
            None => serde_json::json!({}),
        };
        let options = SubscribeOptions {
            event_buffer: 64,
            ..Default::default()
        };
        match conn.watch(Op::CoreFleetStatusWatch, &params, options).await {
            Ok(mut stream) => {
                let mut unreadable = false;
                while let Some(bytes) = stream.next().await {
                    // Only a stream that delivers ends a run of failures: a
                    // refusal arrives after subscribing succeeded.
                    delay = Duration::from_secs(1);
                    match notice(&bytes) {
                        Ok(notice) => {
                            say(trouble.delivered());
                            cursor = next_cursor(cursor, &notice);
                            if tx.send(Update::Notice(notice)).is_err() {
                                return;
                            }
                        }
                        Err(reason) => {
                            say(trouble.failed(reason));
                            unreadable = true;
                            break;
                        }
                    }
                }
                // A stream that sent what this app can't read may still be
                // open: waiting for its end would wait for as long as it
                // stays open, so it is dropped and opened again.
                if !unreadable
                    && let Err(error) = stream.ended().await
                    && !super::watch_route_dead("prefrontal", &error)
                {
                    say(trouble.failed(describe_core(&error, "the fleet’s status", true)));
                }
            }
            Err(error) if super::watch_route_dead("prefrontal", &error) => {}
            Err(error) => say(trouble.failed(describe_core(&error, "the fleet’s status", true))),
        }
        if reopen == Reopen::Afresh {
            cursor = None;
            if tx.send(Update::Ended).is_err() {
                return;
            }
        }
        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(BACKOFF_MAX);
    }
}

#[cfg(test)]
mod tests {
    mod last_turn;
    mod paused;
    use super::*;
    use crate::wire::released::ReleaseReason;
    use serde_json::json;

    /// One of Prefrontal's fleet watch notices, as served.
    fn served(name: &str) -> Vec<u8> {
        match name {
            "resync" => fixture_bytes!("fleet-status-watch/resync.json").to_vec(),
            "changes" => fixture_bytes!("fleet-status-watch/changes.json").to_vec(),
            "removed" => fixture_bytes!("fleet-status-watch/removed.json").to_vec(),
            "degraded-resync" => fixture_bytes!("fleet-status-watch/degraded-resync.json").to_vec(),
            "degraded-changes" => {
                fixture_bytes!("fleet-status-watch/degraded-changes.json").to_vec()
            }
            "recovered-changes" => {
                fixture_bytes!("fleet-status-watch/recovered-changes.json").to_vec()
            }
            "dnd-set" => fixture_bytes!("fleet-status-watch/dnd-set.json").to_vec(),
            "dnd-partial-expiry" => {
                fixture_bytes!("fleet-status-watch/dnd-partial-expiry.json").to_vec()
            }
            "dnd-clear" => fixture_bytes!("fleet-status-watch/dnd-clear.json").to_vec(),
            "dnd-full-expiry" => fixture_bytes!("fleet-status-watch/dnd-full-expiry.json").to_vec(),
            "dnd-move-hold-set" => {
                fixture_bytes!("fleet-status-watch/dnd-move-hold-set.json").to_vec()
            }
            "dnd-move-hold-clear" => {
                fixture_bytes!("fleet-status-watch/dnd-move-hold-clear.json").to_vec()
            }
            _ => unreachable!(),
        }
    }

    fn apply(held: &mut Residences, bytes: &[u8]) {
        held.apply(Update::Notice(notice(bytes).unwrap()));
    }

    const RESYNC_AGENT: &str = "agent_0000000000000001";

    /// The resync was captured for a different agent than the patch and
    /// removal. Start with the resync row's fields under the patch's ID so
    /// the recorded changes apply to a row the app already holds.
    fn resync_for_recorded_changes() -> (Residences, String) {
        let changes: Value = serde_json::from_slice(&served("changes")).unwrap();
        let id = changes["agents"][0]["agentId"].as_str().unwrap();
        let mut resync: Value = serde_json::from_slice(&served("resync")).unwrap();
        resync["agents"][0]["agentId"] = id.into();
        let mut held = Residences::default();
        apply(&mut held, &serde_json::to_vec(&resync).unwrap());
        (held, id.into())
    }

    const RELEASED_ROW: &str = fixture!("session-ended-v1/fleet-held-elsewhere.json");
    const LIVE_AGAIN_ROW: &str = fixture!("session-ended-v1/fleet-live-again.json");
    const RELEASED_AGENT: &str = "agent_00000001";

    fn release_sample_row(sample: &str) -> Value {
        let mut fixture: Value = serde_json::from_str(sample).unwrap();
        fixture["row"].take()
    }

    fn resync_release_row(row: Value) -> Residences {
        let resync = json!({"kind": "resync", "cursor": "e:1", "final": true, "agents": [row]});
        let mut held = Residences::default();
        apply(&mut held, &serde_json::to_vec(&resync).unwrap());
        held
    }

    #[test]
    fn residence_change_counts_decoded_rows_and_first_resync() {
        let update = |row, count| {
            Update::Notice(
                notice(
                    &serde_json::to_vec(&json!({
                        "kind": "resync", "cursor": "e:1", "final": true,
                        "agents": [row], "unreadNoticeCount": count,
                    }))
                    .unwrap(),
                )
                .unwrap(),
            )
        };
        let mut held = Residences::default();
        let live = release_sample_row(LIVE_AGAIN_ROW);
        let first = held.apply(update(live.clone(), 1));
        assert_eq!(first.agents, [RELEASED_AGENT]);
        assert!(first.fleet);
        assert!(held.read);
        let rows = held.rows.clone();
        let unread = held.unread_notices;
        assert!(held.apply(update(live.clone(), 1)).is_empty());
        assert_eq!(held.rows, rows);
        assert_eq!(held.unread_notices, unread);
        let count = held.apply(update(live, 2));
        assert!(count.agents.is_empty());
        assert!(count.fleet);
        assert_eq!(held.unread_notices, Some(2));
        let replaced = held.apply(update(release_sample_row(RELEASED_ROW), 2));
        assert_eq!(replaced.agents, [RELEASED_AGENT]);
        assert!(!replaced.fleet);
        assert_ne!(held.rows, rows);
        assert!(held.apply(Update::Reopened).is_empty());
        let notice = |rows| {
            Update::Notice(
                notice(
                    json!({
                        "kind": "changes", "cursor": "e:2", "final": true, "agents": rows,
                    })
                    .to_string()
                    .as_bytes(),
                )
                .unwrap(),
            )
        };
        let updated = held.apply(notice(
            json!([{"agentId": RELEASED_AGENT, "activity": "busy"}]),
        ));
        assert_eq!(
            updated.agents,
            [RELEASED_AGENT],
            "patch must report the changed row"
        );
        let removed = held.apply(notice(
            json!([{"agentId": RELEASED_AGENT, "removed": true}]),
        ));
        assert_eq!(
            removed.agents,
            [RELEASED_AGENT],
            "deletion must report the removed row"
        );
    }

    #[test]
    fn released_here_fleet_samples_distinguish_a_release_from_a_live_session() {
        let held = resync_release_row(release_sample_row(RELEASED_ROW));
        let row = &held.rows[RELEASED_AGENT];
        assert_eq!(row.residence, None);
        assert_eq!(
            row.released_here,
            Some(ReleasedHere {
                at_ms: 1_700_000_000_100,
                end_confirmed: false,
                reason: ReleaseReason::HeldElsewhere,
                holder_box: Some("22222222222222222222222222222222".into()),
            })
        );

        let held = resync_release_row(release_sample_row(LIVE_AGAIN_ROW));
        let row = &held.rows[RELEASED_AGENT];
        assert!(row.residence.is_some());
        assert_eq!(row.released_here, None);
    }

    #[test]
    fn released_here_fleet_watch_sets_a_release() {
        let mut held = resync_release_row(release_sample_row(LIVE_AGAIN_ROW));
        assert_eq!(held.rows[RELEASED_AGENT].released_here, None);
        let patch = json!({
            "kind": "changes", "cursor": "e:2", "final": true,
            "agents": [{
                "agentId": RELEASED_AGENT,
                "releasedHere": release_sample_row(RELEASED_ROW)["releasedHere"],
                "residence": null,
            }],
        });
        apply(&mut held, &serde_json::to_vec(&patch).unwrap());
        let row = &held.rows[RELEASED_AGENT];
        assert_eq!(row.residence, None);
        assert_eq!(
            row.released_here.as_ref().map(|release| &release.reason),
            Some(&ReleaseReason::HeldElsewhere)
        );
    }

    #[test]
    fn released_here_fleet_watch_clears_a_release_on_null() {
        let mut held = resync_release_row(release_sample_row(RELEASED_ROW));
        assert!(held.rows[RELEASED_AGENT].released_here.is_some());
        let patch = json!({
            "kind": "changes", "cursor": "e:2", "final": true,
            "agents": [{"agentId": RELEASED_AGENT, "releasedHere": null}],
        });
        apply(&mut held, &serde_json::to_vec(&patch).unwrap());
        assert_eq!(
            held.rows[RELEASED_AGENT].released_here, None,
            "a null patch must clear the release"
        );
    }

    #[test]
    fn fleet_watch_patches_reporting_links_without_losing_omitted_fields() {
        use crate::wire::reporting::ReportLink;

        let mut held = Residences::default();
        apply(&mut held, &served("resync"));
        assert_eq!(held.rows[RESYNC_AGENT].reporting, Default::default());

        let patch = |held: &mut Residences, mut row: Value| {
            row["agentId"] = json!(RESYNC_AGENT);
            let notice =
                json!({"kind": "changes", "cursor": "e:2", "final": true, "agents": [row]});
            apply(held, &serde_json::to_vec(&notice).unwrap());
        };
        patch(
            &mut held,
            json!({"reports_to": {"agent_id": "lead", "name": "Workspace head"}}),
        );
        let supervisor = Some(ReportLink {
            agent_id: "lead".into(),
            name: "Workspace head".into(),
        });
        assert_eq!(held.rows[RESYNC_AGENT].reporting.reports_to, supervisor);
        assert_eq!(held.rows[RESYNC_AGENT].reporting.reports, None);

        patch(&mut held, json!({"reports": []}));
        assert_eq!(held.rows[RESYNC_AGENT].reporting.reports_to, supervisor);
        assert_eq!(held.rows[RESYNC_AGENT].reporting.reports, Some(Vec::new()));

        patch(&mut held, json!({"reports_to": null}));
        assert_eq!(held.rows[RESYNC_AGENT].reporting.reports_to, None);
        assert_eq!(held.rows[RESYNC_AGENT].reporting.reports, Some(Vec::new()));

        patch(&mut held, json!({"reports": [{"name": "missing id"}]}));
        assert_eq!(held.rows[RESYNC_AGENT].reporting.reports, None);
        assert_eq!(held.rows[RESYNC_AGENT].pending_ask_count, Some(0));
    }

    #[test]
    fn released_here_fleet_row_preserves_an_unknown_reason() {
        let mut row = release_sample_row(RELEASED_ROW);
        row["releasedHere"]["reason"] = json!("something_new");
        let held = resync_release_row(row);
        let release = held.rows[RELEASED_AGENT].released_here.as_ref().unwrap();
        assert_eq!(release.reason, ReleaseReason::Other("something_new".into()));
    }

    #[test]
    fn released_here_fleet_row_still_reads_if_the_release_is_unreadable() {
        let mut row = release_sample_row(RELEASED_ROW);
        row["releasedHere"]["atMs"] = json!("1700000000100");
        let held = resync_release_row(row);
        let row = &held.rows[RELEASED_AGENT];
        assert_eq!(row.pending_ask_count, Some(0));
        assert_eq!(row.released_here, None);
    }

    /// A project only adds links, so one this app can't read is left out and
    /// the Alfonso's row still reads, as with an unreadable board lane
    /// summary.
    #[test]
    fn an_unreadable_project_leaves_the_row_readable() {
        let row: Residence = serde_json::from_value(serde_json::json!({
            "agentId": "agent_a",
            "activity": "unknown",
            "project": {"name": "no id"},
        }))
        .unwrap();
        assert_eq!(row.agent_id, "agent_a");
        assert_eq!(row.project, None);
        let row: Residence = serde_json::from_value(serde_json::json!({
            "agentId": "agent_a",
            "activity": "unknown",
            "project": {"id": "pj", "repository": {"host": "github.com", "owner": "o", "name": "r"}},
        }))
        .unwrap();
        assert_eq!(row.project.unwrap().repository.unwrap().name, "r");
    }

    #[test]
    fn a_fleet_row_keeps_a_seat_the_app_does_not_know() {
        let row: Residence = serde_json::from_value(json!({
            "agentId": "agent_a",
            "activity": "unknown",
            "seat": "later_seat",
            "workspace": {"id": "ws-a"},
        }))
        .unwrap();
        assert_eq!(row.seat.as_deref(), Some("later_seat"));
        assert_eq!(
            row.workspace,
            Some(Workspace {
                id: "ws-a".into(),
                name: None,
            })
        );
    }

    /// Prefrontal's full fleet read as one resync notice, so every row of its
    /// recorded fleet is held.
    fn whole_fleet() -> Residences {
        let full: Value =
            serde_json::from_str(fixture!("fleet-two-call-v3/core-served.json")).unwrap();
        let resync = serde_json::json!({
            "kind": "resync",
            "cursor": "e:1",
            "final": true,
            "agents": full["full"]["result"]["agents"],
        });
        let mut held = Residences::default();
        apply(&mut held, &serde_json::to_vec(&resync).unwrap());
        held
    }

    /// A move hold shows its end time, both with a recorded claim and in
    /// the older form without claims. Lifting the hold removes its chip.
    #[test]
    fn a_move_hold_shows_a_time_until_core_lifts_it() {
        let id = "agent_0000000000000004";
        let resync = serde_json::json!({
            "kind": "resync", "cursor": "e:1", "final": true,
            "agents": [{"agentId": id, "residence": null, "activity": "idle"}],
        });
        let chip = |held: &Residences| {
            let mut agent: crate::model::Agent = serde_json::from_value(serde_json::json!({
                "id": id, "tint": "", "project": "", "harness": "", "status": "",
                "accent": "", "model": "", "mc": false, "state": "idle", "since": 0
            }))
            .unwrap();
            agent.dnd = held.rows[id].dnd_layers.clone();
            agent
                .dnd_chip(0, crate::clock::Zone::Utc)
                .map(|(hold, said)| (hold.layer.clone(), said))
        };
        let recorded = served("dnd-move-hold-set");
        let mut legacy: Value = serde_json::from_slice(&recorded).unwrap();
        legacy["agents"][0]["dnd_layers"][0]
            .as_object_mut()
            .unwrap()
            .remove("held_by");
        for (set, claims) in [
            (
                recorded,
                vec![crate::model::HoldClaim {
                    claim: "person".into(),
                    until_ms: Some(1_700_000_060_000),
                }],
            ),
            (serde_json::to_vec(&legacy).unwrap(), Vec::new()),
        ] {
            let mut held = Residences::default();
            apply(&mut held, &serde_json::to_vec(&resync).unwrap());
            assert_eq!(chip(&held), None, "no hold to begin with");
            apply(&mut held, &set);
            assert_eq!(held.rows[id].dnd_layers[0].held_by, claims);
            assert_eq!(chip(&held), Some(("move_hold".into(), "22:14".into())));
            apply(&mut held, &served("dnd-move-hold-clear"));
            assert_eq!(chip(&held), None, "the lifted hold stayed");
        }
    }

    /// Prefrontal's recorded do-not-disturb notices, in order, on an Alfonso
    /// held with none: a hold is set, a second joins it, then both
    /// are cleared.
    #[test]
    fn do_not_disturb_holds_follow_core_s_notices() {
        let id = "agent_0000000000000005";
        let mut held = Residences::default();
        let resync = serde_json::json!({
            "kind": "resync", "cursor": "e:1", "final": true,
            "agents": [{"agentId": id, "residence": null, "activity": "idle"}],
        });
        apply(&mut held, &serde_json::to_vec(&resync).unwrap());
        assert!(held.rows[id].dnd_layers.is_empty(), "no hold to begin with");
        let holds = |held: &Residences| -> Vec<(String, i64)> {
            held.rows[id]
                .dnd_layers
                .iter()
                .map(|hold| (hold.layer.clone(), hold.until_ms.expect("these holds end")))
                .collect()
        };
        apply(&mut held, &served("dnd-set"));
        assert_eq!(holds(&held), [("user_agent".into(), 1_700_000_120_000)]);
        apply(&mut held, &served("dnd-partial-expiry"));
        assert_eq!(
            holds(&held),
            [
                ("user_agent".into(), 1_700_000_120_000),
                ("agent_self".into(), 1_700_000_180_000)
            ]
        );
        apply(&mut held, &served("dnd-clear"));
        assert!(holds(&held).is_empty(), "a cleared hold stayed");
        apply(&mut held, &served("dnd-set"));
        apply(&mut held, &served("dnd-full-expiry"));
        assert!(holds(&held).is_empty(), "an expired hold stayed");
    }

    /// Do not disturb held until the person turns it off: Prefrontal's row
    /// lists the person's layers with no `until_ms` (its
    /// `fleet-user-layers-indefinite` sample). A watch change that sets a
    /// deadline replaces the list, a later one with no deadline takes the
    /// deadline away again, and the list's null removes every layer.
    #[test]
    fn do_not_disturb_with_no_deadline_follows_the_watch() {
        let pinned: Value =
            serde_json::from_str(fixture!("agent-dnd-v1/fleet-user-layers-indefinite.json"))
                .unwrap();
        let row = &pinned["result"]["agents"][0];
        let id = row["agentId"].as_str().unwrap().to_owned();
        let mut held = Residences::default();
        let resync = serde_json::json!({
            "kind": "resync", "cursor": "e:1", "final": true, "agents": [row],
        });
        apply(&mut held, &serde_json::to_vec(&resync).unwrap());
        let holds = |held: &Residences| -> Vec<(String, Option<i64>)> {
            held.rows[&id]
                .dnd_layers
                .iter()
                .map(|hold| (hold.layer.clone(), hold.until_ms))
                .collect()
        };
        assert_eq!(
            holds(&held),
            [("user_fleet".into(), None), ("user_agent".into(), None)]
        );
        let change = |layers: Value, until: Value| {
            serde_json::to_vec(&serde_json::json!({
                "kind": "changes", "cursor": "e:2", "final": true,
                "agents": [{"agentId": id, "dnd_layers": layers, "dnd_until_ms": until}],
            }))
            .unwrap()
        };
        let deadline = 1_700_000_120_000_i64;
        apply(
            &mut held,
            &change(
                serde_json::json!([{"layer": "user_agent", "until_ms": deadline}]),
                deadline.into(),
            ),
        );
        assert_eq!(holds(&held), [("user_agent".into(), Some(deadline))]);
        apply(
            &mut held,
            &change(serde_json::json!([{"layer": "user_agent"}]), Value::Null),
        );
        assert_eq!(holds(&held), [("user_agent".into(), None)]);
        apply(&mut held, &change(Value::Null, Value::Null));
        assert!(holds(&held).is_empty(), "a cleared hold stayed");
    }

    /// A sleep the person set has no end: Prefrontal sends its hold with no
    /// `until_ms`, on the layer and on the claim. The row must still be read,
    /// or a sleeping Alfonso would stop updating in the window. The entries
    /// are the ones Prefrontal's handler writes (its `fleet-person-hold` and
    /// `dnd-move-hold-set` samples).
    #[test]
    fn a_hold_with_no_end_keeps_its_alfonso_s_row_readable() {
        let id = "agent_0123456789abcdef";
        let mut held = Residences::default();
        let notice = |layers: serde_json::Value| {
            serde_json::to_vec(&serde_json::json!({
                "kind": "resync", "cursor": "e:1", "final": true,
                "agents": [{
                    "agentId": id, "residence": null, "activity": "idle",
                    "dnd_layers": layers,
                }],
            }))
            .unwrap()
        };
        apply(
            &mut held,
            &notice(serde_json::json!([
                {"held_by": [{"claim": "person"}], "layer": "move_hold"}
            ])),
        );
        let row = held
            .rows
            .get(id)
            .expect("the sleeping Fonso's row was set aside");
        let [hold] = &row.dnd_layers[..] else {
            panic!("one hold, got {:?}", row.dnd_layers);
        };
        assert_eq!((hold.layer.as_str(), hold.until_ms), ("move_hold", None));
        assert_eq!(
            hold.held_by,
            [crate::model::HoldClaim {
                claim: "person".into(),
                until_ms: None
            }]
        );
        // A restart window's hold beside the person's: each claim keeps its
        // own end, and a claim this app has no name for is kept as it came.
        apply(
            &mut held,
            &notice(serde_json::json!([
                {"layer": "user_agent", "until_ms": 1_700_000_120_000_i64},
                {
                    "held_by": [
                        {"claim": "person"},
                        {"claim": "restart", "until_ms": 1_700_000_060_000_i64},
                        {"claim": "a_later_kind"}
                    ],
                    "layer": "move_hold"
                }
            ])),
        );
        let layers = &held.rows[id].dnd_layers;
        assert_eq!(
            layers[0],
            crate::model::DndLayer::until("user_agent", 1_700_000_120_000)
        );
        assert_eq!(
            layers[1]
                .held_by
                .iter()
                .map(|claim| (claim.claim.as_str(), claim.until_ms))
                .collect::<Vec<_>>(),
            [
                ("person", None),
                ("restart", Some(1_700_000_060_000)),
                ("a_later_kind", None)
            ]
        );
    }

    #[test]
    fn a_row_keeps_unknown_apart_from_none() {
        let held = whole_fleet();
        // No resident session: residence is null, activity unknown, and no
        // ask count, which is unknown rather than zero.
        let lone = &held.rows["agent_0000000000000001"];
        assert_eq!(
            (&lone.residence, &lone.activity, lone.pending_ask_count),
            (&None, &Activity::Unknown, None)
        );
        let busy = &held.rows["agent_0000000000000003"];
        assert_eq!(busy.activity, Activity::Busy);
        assert_eq!(busy.activity_at_ms, Some(12000));
        assert_eq!(busy.pending_ask_count, Some(1));
        // A state word this app has no meaning for arrives as it is.
        assert_eq!(
            busy.board.as_ref().and_then(|b| b.status_state.as_deref()),
            Some("focused")
        );
        let session = busy.residence.as_ref().unwrap();
        assert_eq!(
            (session.harness.as_str(), session.session.as_deref()),
            ("opencode", Some("session-current"))
        );
        let parked = &held.rows["agent_0000000000000004"];
        assert_eq!(
            parked.residence.as_ref().map(|s| s.state.as_str()),
            Some("active")
        );
        let board = parked.board.as_ref().unwrap();
        assert_eq!(
            (board.status_text.as_deref(), board.lanes.as_deref()),
            (None, Some(&[][..])),
            "a board with no status line and no lanes"
        );
    }

    #[test]
    fn a_row_sums_up_its_lanes_and_its_running_work() {
        let held = whole_fleet();
        let busy = &held.rows["agent_0000000000000003"];
        let board = busy.board.as_ref().unwrap();
        let lanes = board.lanes.as_deref().unwrap();
        assert_eq!(lanes.len(), 1);
        assert_eq!(
            (lanes[0].blocked, lanes[0].on_user),
            (3, 2),
            "waits on the person are counted among the blocked"
        );
        assert!(!board.truncated);
        assert_eq!(
            busy.work,
            Some(RunningWork {
                masons: 1,
                sidekicks: 2,
                consults: 1,
                campaigns: 0,
            })
        );
        // One lane or one work summary this app cannot read leaves the rest
        // of the row, and the other lanes.
        let mut raw = held.held["agent_0000000000000003"].clone();
        let lane = raw["board"]["lanes"][0].clone();
        raw["board"]["lanes"] = serde_json::json!([{ "title": 7 }, lane]);
        raw.insert("work".into(), serde_json::json!({ "masons": "many" }));
        let read = decoded("agent_0000000000000003", &raw).unwrap();
        assert_eq!(read.board.unwrap().lanes.unwrap().len(), 1);
        assert_eq!(read.work, None);
        assert_eq!(read.activity, Activity::Busy);
    }

    #[test]
    fn one_unreadable_row_does_not_lose_the_others() {
        let full: Value =
            serde_json::from_str(fixture!("fleet-two-call-v3/core-served.json")).unwrap();
        let mut agents = full["full"]["result"]["agents"].clone();
        let total = agents.as_array().unwrap().len();
        agents[0]["activity"] = Value::from(7);
        let resync = serde_json::json!({ "kind": "resync", "cursor": "e:1", "final": true, "agents": agents });
        let mut held = Residences::default();
        apply(&mut held, &serde_json::to_vec(&resync).unwrap());
        assert_eq!(held.rows.len(), total - 1);
    }

    #[test]
    fn a_resync_then_a_patch_then_a_removal() {
        let (mut held, agent) = resync_for_recorded_changes();
        assert!(held.read);
        let row = &held.rows[&agent];
        assert_eq!(
            row.board.as_ref().and_then(|b| b.status_text.as_deref()),
            None
        );
        assert_eq!(row.pending_ask_count, Some(0));
        // The patch changes the board and adds a time; the rest of the row,
        // such as its session and ask count, stays as held.
        apply(&mut held, &served("changes"));
        let row = &held.rows[&agent];
        assert_eq!(
            row.board.as_ref().and_then(|b| b.status_text.as_deref()),
            Some("Watching")
        );
        assert_eq!(row.latest_activity_ms, Some(1700000000000));
        assert_eq!(row.pending_ask_count, Some(0));
        assert_eq!(
            row.residence.as_ref().and_then(|s| s.session.as_deref()),
            Some("ses_caller")
        );
        apply(&mut held, &served("removed"));
        assert!(held.rows.is_empty());
    }

    /// The log's count of Alfonsos with a session follows the fleet: said
    /// when the fleet is first read, again when an Alfonso loses its
    /// session, and not when a notice leaves the count as it was.
    #[test]
    fn the_count_of_alfonsos_with_a_session_is_said_when_it_changes() {
        let (mut held, agent) = resync_for_recorded_changes();
        let all = held.rows.len();
        let residents = held
            .rows
            .values()
            .filter_map(|row| row.residence.as_ref())
            .count();
        assert!(residents > 0, "the sample has a Fonso with a session");
        assert_eq!(held.residents_said, Some((residents, all)));
        assert_eq!(held.residents_changed(), None, "said once");

        // A patch that leaves every session alone says nothing more.
        apply(&mut held, &served("changes"));
        assert_eq!(held.residents_said, Some((residents, all)));

        // An Alfonso whose session ends is one fewer.
        let ended = serde_json::json!({
            "kind": "changes", "cursor": "e:3", "final": true,
            "agents": [{ "agentId": agent, "residence": null }],
        });
        apply(&mut held, &serde_json::to_vec(&ended).unwrap());
        assert_eq!(held.residents_said, Some((residents - 1, all)));
    }

    #[test]
    fn a_null_in_a_patch_takes_the_field_away() {
        let mut held = Residences::default();
        apply(&mut held, &served("resync"));
        let agent = RESYNC_AGENT;
        let patch = serde_json::json!({
            "kind": "changes", "cursor": "e:2", "final": true,
            "agents": [{ "agentId": agent, "pendingAskCount": null }],
        });
        apply(&mut held, &serde_json::to_vec(&patch).unwrap());
        assert_eq!(
            held.rows[agent].pending_ask_count, None,
            "an absent count is unknown, not the zero held before"
        );
        // A null and an absent field read the same, so the row held is what
        // shows the field gone, ready for later patches to merge into.
        assert!(!held.held[agent].contains_key("pendingAskCount"));
    }

    /// When Prefrontal can't read part of a row, it says so in
    /// `unavailableGroups` and nulls that part's fields. The row keeps their
    /// last value until the part reads again; a null for any other field still
    /// takes it away.
    #[test]
    fn a_group_core_couldnt_read_keeps_its_last_value() {
        let mut held = Residences::default();
        apply(&mut held, &served("resync"));
        let agent = RESYNC_AGENT;
        let patch = |agents: Value| {
            serde_json::to_vec(&serde_json::json!({
                "kind": "changes", "cursor": "e:2", "final": true, "agents": agents,
            }))
            .unwrap()
        };
        apply(
            &mut held,
            &patch(serde_json::json!([{ "agentId": agent, "pendingAskCount": 3, "work": null }])),
        );
        apply(
            &mut held,
            &patch(serde_json::json!([{
                "agentId": agent, "pendingAskCount": null, "latestActivityMs": null,
                "unavailableGroups": ["asks"],
            }])),
        );
        let row = &held.rows[agent];
        assert_eq!(
            row.pending_ask_count,
            Some(3),
            "the count Agent Coordination couldn't read"
        );
        assert_eq!(row.unavailable_groups, ["asks"]);
        // It reads again: the new count, and nothing marked unreadable.
        apply(
            &mut held,
            &patch(serde_json::json!([{
                "agentId": agent, "pendingAskCount": 1, "unavailableGroups": null,
            }])),
        );
        let row = &held.rows[agent];
        assert_eq!(row.pending_ask_count, Some(1));
        assert!(row.unavailable_groups.is_empty());
        // A null outside the named groups still takes the field away.
        apply(
            &mut held,
            &patch(serde_json::json!([{
                "agentId": agent, "pendingAskCount": null, "unavailableGroups": ["board"],
            }])),
        );
        assert_eq!(held.rows[agent].pending_ask_count, None);
    }

    /// Prefrontal's recorded notices for a row it couldn't read whole: a
    /// resync that leaves out agent-a's board and asks, a patch that recovers
    /// them, a patch that loses them again, and a resync over what is held.
    /// The board and asks read last stay through both degraded notices.
    #[test]
    fn cores_recorded_degraded_rows_keep_what_was_read_last() {
        let mut held = Residences::default();
        apply(&mut held, &served("degraded-resync"));
        let (a, b) = (held.rows["agent-a"].clone(), held.rows["agent-b"].clone());
        // Nothing was read before, so there is nothing to keep.
        assert_eq!((a.board, a.pending_ask_count), (None, None));
        assert_eq!(a.unavailable_groups, ["board", "asks"]);
        assert!(b.unavailable_groups.is_empty() && b.pending_ask_count == Some(1));
        let status = |held: &Residences| {
            held.rows["agent-a"]
                .board
                .as_ref()
                .and_then(|b| b.status_text.clone())
        };
        apply(&mut held, &served("recovered-changes"));
        assert_eq!(status(&held).as_deref(), Some("ses-a"));
        assert!(held.rows["agent-a"].unavailable_groups.is_empty());
        for degraded in ["degraded-changes", "degraded-resync"] {
            apply(&mut held, &served(degraded));
            let a = &held.rows["agent-a"];
            assert_eq!(status(&held).as_deref(), Some("ses-a"), "{degraded}");
            assert_eq!(a.pending_ask_count, Some(1), "{degraded}");
            assert_eq!(a.latest_activity_ms, Some(1_700_000_000_000), "{degraded}");
            assert_eq!(a.unavailable_groups, ["board", "asks"], "{degraded}");
        }
        apply(&mut held, &served("recovered-changes"));
        assert!(held.rows["agent-a"].unavailable_groups.is_empty());
    }

    /// A resync's whole row leaves out what Prefrontal couldn't read; the row
    /// takes it from the row held before the resync.
    #[test]
    fn a_resync_row_core_couldnt_read_whole_keeps_the_rows_before() {
        let (mut held, agent) = resync_for_recorded_changes();
        apply(&mut held, &served("changes"));
        let before = held.rows[&agent].clone();
        assert!(before.board.is_some() && before.pending_ask_count.is_some());
        let mut row = held.held[&agent].clone();
        for field in ["board", "pendingAskCount", "latestActivityMs"] {
            row.remove(field);
        }
        row.insert(
            "unavailableGroups".into(),
            serde_json::json!(["board", "asks"]),
        );
        let resync = serde_json::json!({
            "kind": "resync", "cursor": "f:1", "final": true, "agents": [row],
        });
        apply(&mut held, &serde_json::to_vec(&resync).unwrap());
        let after = &held.rows[&agent];
        assert_eq!(after.board, before.board);
        assert_eq!(after.pending_ask_count, before.pending_ask_count);
        assert_eq!(after.latest_activity_ms, before.latest_activity_ms);
        assert_eq!(after.unavailable_groups, ["board", "asks"]);
    }

    #[test]
    fn a_split_resync_replaces_the_rows_only_with_its_last_part() {
        let mut held = Residences::default();
        apply(&mut held, &served("resync"));
        let parts: Vec<Value> =
            serde_json::from_slice(fixture_bytes!("fleet-status-watch/split.json")).unwrap();
        assert_eq!(parts.len(), 2);
        // The recorded split batch as Prefrontal splits a resync: its first
        // part says resync, and the rest stay changes.
        let resync = |part: &Value| {
            let mut part = part.clone();
            part["kind"] = "resync".into();
            serde_json::to_vec(&part).unwrap()
        };
        let as_sent = |part: &Value| serde_json::to_vec(part).unwrap();
        assert_eq!(parts[1]["kind"], "changes");
        let (first, last) = (
            parts[0]["agents"].as_array().unwrap().len(),
            parts[1]["agents"].as_array().unwrap().len(),
        );
        apply(&mut held, &resync(&parts[0]));
        assert!(
            held.rows.contains_key(RESYNC_AGENT),
            "the fleet held stays until the resync's last part"
        );
        assert_eq!(held.rows.len(), 1, "no part of the resync shows early");
        apply(&mut held, &as_sent(&parts[1]));
        assert_eq!(held.rows.len(), first + last);
        assert!(!held.rows.contains_key(RESYNC_AGENT));
        // The next changes apply to the fleet the resync left.
        let left = serde_json::json!({ "kind": "changes", "cursor": "e:9", "final": true,
            "agents": [{ "agentId": parts[0]["agents"][0]["agentId"], "removed": true }] });
        apply(&mut held, &serde_json::to_vec(&left).unwrap());
        assert_eq!(held.rows.len(), first + last - 1);
        // A resync interrupted by the watch opening again is dropped.
        let mut held = Residences::default();
        apply(&mut held, &resync(&parts[0]));
        held.apply(Update::Reopened);
        apply(&mut held, &served("resync"));
        assert_eq!(held.rows.len(), 1);
    }

    #[test]
    fn a_split_batch_moves_the_cursor_only_on_its_last_part() {
        let parts: Vec<Value> =
            serde_json::from_slice(fixture_bytes!("fleet-status-watch/split.json")).unwrap();
        let notices: Vec<Notice> = parts
            .iter()
            .map(|part| notice(&serde_json::to_vec(part).unwrap()).unwrap())
            .collect();
        assert_eq!(
            notices[0].cursor, notices[1].cursor,
            "one batch, one cursor"
        );
        let before = Some("00000000000000000000000000000000:3".to_string());
        let after_first = next_cursor(before.clone(), &notices[0]);
        assert_eq!(
            after_first, before,
            "a batch's first part leaves the cursor"
        );
        assert_eq!(
            next_cursor(after_first, &notices[1]).as_deref(),
            Some(notices[1].cursor.as_str()),
            "its last part moves it"
        );
        let watched: Value =
            serde_json::from_str(fixture!("fleet-two-call-v3/core-served.json")).unwrap();
        assert_eq!(watched["op"], "fleet.status");
        assert_eq!(Op::CoreFleetStatusWatch.name(), "fleet.status_watch");
    }

    /// A restart of Prefrontal as the fleet watch's log tells it: the
    /// failure once however often the watch tries, then that the watch is
    /// back, and the same failure again when it comes back later.
    #[test]
    fn the_log_says_a_failure_once_and_says_when_the_watch_is_back() {
        let gone = || "Agent Coordination isn\u{2019}t running right now.".to_string();
        let late = || "Agent Coordination didn\u{2019}t answer in time.".to_string();
        let mut trouble = Trouble::default();
        assert_eq!(
            trouble.delivered(),
            None,
            "nothing to say while all is well"
        );
        assert_eq!(
            trouble.failed(gone()).as_deref(),
            Some("fleet: Agent Coordination isn\u{2019}t running right now.")
        );
        assert_eq!(
            trouble.failed(gone()),
            None,
            "the next try says nothing new"
        );
        assert_eq!(
            trouble.failed(late()).as_deref(),
            Some("fleet: Agent Coordination didn\u{2019}t answer in time."),
            "another failure is said"
        );
        assert_eq!(trouble.delivered(), Some("fleet: following again"));
        assert_eq!(trouble.delivered(), None, "said once, not on every notice");
        assert!(
            trouble.failed(late()).is_some(),
            "after the watch was back, the same failure is news again"
        );
    }
}
