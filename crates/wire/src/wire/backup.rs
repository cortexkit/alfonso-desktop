//! Backup and Restore's (engram's) app operations, which the Backup & Restore
//! place reads and writes: how backups stand (`backup.overview` and its
//! watch), storage (`backup.usage`), the account's computers and this
//! computer's past runs, restore points and what one holds (in `points`),
//! pausing and resuming backups, restores and exports, which run as jobs
//! (in `jobs`), deleting restore points and changing the storage limit
//! (in `delete`), and what seals the account's recovery copy, moving it to
//! the vault's recovery key, and the account's credit (in `recovery`), and
//! turning on backup for a computer (in `setup`).
//!
//! On every reply engram leaves out a member it doesn't know or that doesn't
//! apply, rather than sending `null`. So every member a reply may leave out
//! is an `Option` here, and `None` means engram didn't say: never zero, and
//! never an empty list. Times are Unix epoch milliseconds and sizes bytes.
//!
//! A unary reply comes as `{"result": …}`, while a watch's events carry the
//! value bare. Each decoder takes either shape (see [`unwrap`]), so a module
//! that changes its envelope does not blank the place.

mod delete;
mod jobs;
mod points;
mod recovery;
mod removal;
pub mod setup;
#[cfg(test)]
mod setup_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_v5;

pub use delete::*;
pub use jobs::*;
pub use points::*;
pub use recovery::*;
pub use removal::*;
pub use setup::*;

use std::time::Duration;

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use subc_client_rs::{CallError, CallOptions};

use super::Op;
use crate::gate::Operation;

/// How many rows a page of restore points, of a restore point's contents or
/// of past runs asks for. engram takes 1 to 100 and pages with a cursor that
/// is valid only with the same limit, so every page of a list asks for the
/// same number.
pub const PAGE: u32 = 50;

/// How long a write waits for engram's answer when engram asks this
/// computer's check (Touch ID, Windows Hello or the password) before it
/// answers: a restore's or an export's start, a deletion, a lower limit.
/// The check alone may take 290 s and engram asks its callers to wait at
/// least 300 s; a write given up sooner would be said to be lost while the
/// person is still answering the check.
pub const CHECKED_WAIT: Duration = Duration::from_secs(330);

/// Options for a write engram may ask this computer's check for.
pub fn checked_options() -> CallOptions {
    CallOptions {
        timeout: CHECKED_WAIT,
        ..Default::default()
    }
}

/// engram's refusal of a request: its code, which the app words itself, its
/// own sentence, and details such as the job that holds the run slot.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Refusal {
    pub code: String,
    // A refusal relayed from elsewhere may carry no sentence. A restore
    // point conflict carries wording that can be shown as it is.
    #[serde(default)]
    pub message: String,
    pub detail: Option<Value>,
}

impl Refusal {
    /// The job that holds the shared run slot, which a `busy` refusal names
    /// when one does.
    pub fn job_id(&self) -> Option<&str> {
        self.detail.as_ref()?.get("jobId")?.as_str()
    }

    /// Whether the job a `busy` refusal names is a restore or an export.
    /// engram's sentence names the run that holds the slot ("another engram
    /// run is already active: restore"); a restore is taken where it doesn't
    /// say.
    pub fn busy_kind(&self) -> JobKind {
        let said = self.detail_message().unwrap_or(&self.message);
        if said.trim_end().ends_with("export") {
            JobKind::Export
        } else {
            JobKind::Restore
        }
    }

    /// The sentence engram put in the refusal's details, if any.
    pub fn detail_message(&self) -> Option<&str> {
        detail_message(self.detail.as_ref())
    }
}

/// `detail.message` of a refusal or of a job's status, when it is text.
pub(crate) fn detail_message(detail: Option<&Value>) -> Option<&str> {
    detail?.get("message")?.as_str()
}

/// Who the place's words name as the module answering.
pub const WHO: &str = crate::module_names::ENGRAM;

/// Why a call brought back no usable answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// engram answered with a refusal.
    Refused(Refusal),
    /// No answer came. `maybe_sent` when the request may have reached engram,
    /// so a write tried again keeps its request key; `words` say why in
    /// plain words, the transport's own wording having gone to the log.
    Unanswered { maybe_sent: bool, words: String },
    /// An answer came that this app can't read.
    Unreadable,
}

impl Failure {
    /// Whether the request may have been carried out although no answer
    /// says so: a write tried again must then go under the same key.
    pub fn may_have_landed(&self) -> bool {
        matches!(
            self,
            Self::Unanswered {
                maybe_sent: true,
                ..
            } | Self::Unreadable
        )
    }

    pub fn refusal(&self) -> Option<&Refusal> {
        match self {
            Self::Refused(refusal) => Some(refusal),
            _ => None,
        }
    }

    /// The code of a refusal, if engram refused.
    pub fn code(&self) -> Option<&str> {
        self.refusal().map(|refusal| refusal.code.as_str())
    }
}

/// What a call's transport answered, as a [`Failure`] when it isn't a body.
pub fn failure_of(error: CallError) -> Failure {
    match error {
        CallError::Module(body) => {
            log_line!("backup: refused ({})", body.code);
            Failure::Refused(Refusal {
                code: body.code,
                message: body.message,
                detail: body.detail,
            })
        }
        other => Failure::Unanswered {
            maybe_sent: super::maybe_sent(&other),
            words: super::out_of_reach("engram", &other),
        },
    }
}

/// The value inside a body: a unary reply's `{"result": …}` envelope holds it,
/// and a watch event is the value itself. Only an object whose one member is
/// `result` is an envelope, because a job's own status carries a `result`
/// member beside its phase.
pub fn unwrap(mut value: Value) -> Value {
    match &mut value {
        Value::Object(object) if object.len() == 1 && object.contains_key("result") => {
            object.remove("result").unwrap()
        }
        _ => value,
    }
}

/// Reads one body as `T`, either shape.
pub fn body<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Failure> {
    let value: Value = serde_json::from_slice(bytes).map_err(|error| {
        log_line!("backup: {what} is not JSON: {error}");
        Failure::Unreadable
    })?;
    from_value(unwrap(value), what)
}

pub(crate) fn from_value<T: DeserializeOwned>(value: Value, what: &str) -> Result<T, Failure> {
    serde_json::from_value(value).map_err(|error| {
        log_line!("backup: {what} could not be read: {error}");
        Failure::Unreadable
    })
}

/// Reads a call's answer as `T`.
pub fn answer<T: DeserializeOwned>(
    result: Result<Vec<u8>, CallError>,
    what: &str,
) -> Result<T, Failure> {
    body(&result.map_err(failure_of)?, what)
}

/// A request: the operation and its parameters.
pub type Request = (Op, Value);

/// How backups stand, from `backup.overview` or an event of its watch.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub state: State,
    /// The health code beside a `failing` or `paused` state.
    pub code: Option<String>,
    /// engram's own plain sentence about a `failing` or `paused` state, shown
    /// as it comes even for a code this app doesn't know.
    pub sentence: Option<String>,
    /// When a folder named in the notice was read for a still-restorable backup.
    pub last_saved_at: Option<i64>,
    /// Present while backups are paused, whatever the state.
    pub paused: Option<Paused>,
    /// What the backup that runs is doing. Beside a pause it stays until that
    /// backup has stopped. Only this much of engram's `progress` is kept: its
    /// figures aren't shown, and holding them would draw the page again at
    /// each one.
    #[serde(default, rename = "progress", deserialize_with = "running")]
    pub running: Option<Running>,
    pub last_backup_at: Option<i64>,
    /// When the next backup is due; left out while paused or failing.
    pub next_backup_at: Option<i64>,
    /// Known only after engram has read the account's cloud usage.
    pub used_bytes: Option<u64>,
    pub limit_bytes: Option<u64>,
    pub full_by: Option<i64>,
    /// What seals the recovery copy. Added in engram's v5 samples; engram
    /// also leaves it out when it can't vouch for the copy it has cached,
    /// so a reply without it still decodes and the card says nothing.
    #[serde(default)]
    pub recovery_key: Option<RecoveryKey>,
    /// Only on a cloud account still sealed with the old Backup and Restore
    /// code once the vault holds a recovery key, until the move: absent on
    /// every other reply, and on replies from before engram's v5 samples.
    #[serde(default)]
    pub recovery_move: Option<RecoveryMove>,
    /// The account's credit, which engram sends only when it has read the
    /// account's billing; absent on replies from before its v5 samples.
    #[serde(default)]
    pub credit: Option<Credit>,
    /// How turning on backup stands on the computer that answers. Only an
    /// engram that can turn it on sends this, so its presence is what lets
    /// the place offer it.
    #[serde(default, deserialize_with = "setup::member")]
    pub setup: Option<setup::Setup>,
}

/// The phase of the backup that runs, from the overview's `progress`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Running {
    /// It uploads what was read, which a pause stops within a minute.
    Uploading,
    /// It still reads the modules, or is in a phase this app doesn't know.
    Other,
}

/// Reads `progress` down to its phase. One this app can't read still says that
/// a backup runs, and the rest of the overview stays.
fn running<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Running>, D::Error> {
    let Some(progress) = Option::<Value>::deserialize(from)? else {
        return Ok(None);
    };
    Ok(Some(match progress["phase"].as_str() {
        Some("uploading") => Running::Uploading,
        Some("reading") => Running::Other,
        phase => {
            log_line!("backup: a phase of a running backup this app doesn't know: {phase:?}");
            Running::Other
        }
    }))
}

/// The first of these that applies is the overview's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    BackingUp,
    Failing,
    /// A prepaid account ran out of credit, so nothing uploads; engram's
    /// sentence says when the cloud deletes the backups.
    OutOfCredit,
    Paused,
    Behind,
    UpToDate,
    /// A state this app doesn't know: engram's sentence says what it is.
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Paused {
    /// When the pause ends by itself; none when it lasts until resumed.
    pub until: Option<i64>,
}

/// The account's backup storage, from `backup.usage`. An unreadable keystore
/// answers `{}`, so every member may be absent. The parts need not add up to
/// `used_bytes`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub used_bytes: Option<u64>,
    pub limit_bytes: Option<u64>,
    /// What an account may set its limit to now, which can be below an old limit.
    pub max_quota_bytes: Option<u64>,
    /// What the current restore points hold.
    pub live_bytes: Option<u64>,
    /// What is being deleted and is freed within days.
    pub deleting_bytes: Option<u64>,
    /// Uploads not yet claimed by a restore point.
    pub claimed_bytes: Option<u64>,
    /// What older restore points still keep.
    pub abandoned_kept_bytes: Option<u64>,
    /// The copy of the keys that a new computer opens to recover the
    /// backups.
    pub recovery_copy_bytes: Option<u64>,
    pub forecast: Option<Forecast>,
    /// Why there is no forecast, such as `too_few_samples`.
    pub forecast_unavailable: Option<String>,
}

/// When the storage fills at the last week's pace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Forecast {
    /// The daily growth, which can be negative.
    pub bytes_per_day: i64,
    /// When it fills; none while it doesn't grow, unless already full.
    pub full_by: Option<i64>,
}

/// One computer of the account, from `backup.computers`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Computer {
    pub computer: String,
    pub this_computer: bool,
    pub added_at: Option<i64>,
    /// The computer's own name, shown wherever the place names it. Absent
    /// for a computer that hasn't written its name yet, or whose name is
    /// sealed under a newer backup key this computer doesn't hold; a row
    /// without it still decodes, and those computers show the added-date
    /// fallback instead.
    #[serde(default)]
    pub name: Option<String>,
    pub last_backup_at: Option<i64>,
    pub last_generation: Option<u64>,
    /// How many restore points it keeps.
    pub restore_points: Option<u64>,
    pub state: Option<ComputerState>,
    /// The fleet's id for the computer, which a project's list of computers
    /// names too, so a folder's computer can be found in the account. Null
    /// for a computer engram can't tie to the fleet, and absent from replies
    /// of an engram older than this member: either way the computer can't
    /// be told apart from another by it.
    #[serde(default)]
    pub machine: Option<String>,
    /// Older engram versions do not say whether account removal also removes
    /// this computer from the backup, so absence cannot establish that it does.
    #[serde(default)]
    pub leaves_with_account: Option<bool>,
    /// The Connected Devices key, absent on older replies and removed rows.
    /// Invalid fingerprints cannot identify a computer.
    #[serde(default, deserialize_with = "computer_fingerprint")]
    pub fingerprint: Option<String>,
    /// The computer is no member of the backup any more. Absent for every
    /// other one, and from an engram older than this member. Such a row has
    /// no `state` and no `added_at`.
    #[serde(default)]
    pub removed: bool,
    /// Its removal went through or was begun, but the backup keys haven't
    /// changed since, and engram waits for a person to finish it with
    /// [`finish_removal`]. Absent otherwise.
    #[serde(default)]
    pub key_change_owed: bool,
    /// This row is the old entry of the computer that answers, which lost its
    /// backup keys and has a new entry with this id. Engram takes the old one
    /// away by itself. Only that computer says it, and only of itself.
    #[serde(default)]
    pub replaced_by: Option<String>,
}

fn computer_fingerprint<'de, D: serde::Deserializer<'de>>(
    from: D,
) -> Result<Option<String>, D::Error> {
    let value = Option::<String>::deserialize(from)?;
    Ok(value.filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())))
}

impl Computer {
    /// Whether only its restore points are left: it was removed from the
    /// backup and no person has to finish that, or the same computer has a new
    /// entry. It is no computer to choose, to pair with or to turn backup on
    /// for.
    pub fn only_points_left(&self) -> bool {
        (self.removed || self.replaced_by.is_some()) && !self.key_change_owed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComputerState {
    UpToDate,
    Behind,
    #[serde(other)]
    Unknown,
}

/// One past backup run of this computer, from `backup.history`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub trigger: Trigger,
    pub outcome: Outcome,
    pub bytes_uploaded: Option<u64>,
    pub objects_uploaded: Option<u64>,
    pub generation: Option<u64>,
    pub code: Option<String>,
    /// engram's plain words for why a run failed or was skipped.
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    Scheduled,
    Manual,
    Retry,
    Skipped,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Published,
    Staged,
    Skipped,
    Failed,
    #[serde(other)]
    Unknown,
}

/// A page of a list: the rows this app could read, in engram's order, and
/// the cursor of the next page when there is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<String>,
}

/// Reads a page row by row: a row this app can't read is logged and left
/// out, and the rest show.
pub fn page<T: DeserializeOwned>(
    result: Result<Vec<u8>, CallError>,
    what: &str,
) -> Result<Page<T>, Failure> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Raw {
        items: Vec<Value>,
        next_cursor: Option<String>,
    }
    let raw: Raw = answer(result, what)?;
    let items = raw
        .items
        .into_iter()
        .filter_map(|row| match serde_json::from_value(row.clone()) {
            Ok(item) => Some(item),
            Err(error) => {
                log_line!("backup: left out a {what} row this app cannot read ({error}): {row}");
                None
            }
        })
        .collect();
    Ok(Page {
        items,
        next: raw.next_cursor,
    })
}

/// The account's computers from one `backup.computers` read, for a step
/// that must know every one of them, such as finding which of them a
/// project folder's computer is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Roster {
    /// The read gave the whole list, in engram's order.
    Complete(Vec<Computer>),
    /// The reply names a further page, so its rows are not every computer
    /// of the account, whichever rows they are.
    Incomplete,
}

/// Reads a `backup.computers` answer as a [`Roster`]. A reply that names a
/// further page, as `next` or as the `nextCursor` engram's other lists use,
/// is incomplete before any of its rows is looked at. Unlike [`page`],
/// which shows the rows it can, a row this app can't read fails the whole
/// read: the row left out could be the computer a step looks for, or a
/// second row naming the same one. Only rows of which restore points are all
/// that is left ([`Computer::only_points_left`]) are left out, readable or
/// not: they are no computers of the account.
pub fn roster(result: Result<Vec<u8>, CallError>) -> Result<Roster, Failure> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Raw {
        items: Vec<Value>,
        // A null cursor names no further page, as absent does.
        #[serde(default)]
        next: Option<Value>,
        #[serde(default)]
        next_cursor: Option<Value>,
    }
    let raw: Raw = answer(result, "computer list")?;
    if raw.next.is_some() || raw.next_cursor.is_some() {
        log_line!("backup: the computer list names a further page, so it is not the whole account");
        return Ok(Roster::Incomplete);
    }
    let left = |row: &Value| {
        (row["removed"] == true || !row["replacedBy"].is_null()) && row["keyChangeOwed"] != true
    };
    raw.items
        .into_iter()
        .filter(|row| !left(row))
        .map(|row| from_value(row, "computer"))
        .collect::<Result<_, _>>()
        .map(Roster::Complete)
}

fn paged(mut params: Value, cursor: Option<&str>) -> Value {
    params["limit"] = json!(PAGE);
    if let Some(cursor) = cursor {
        params["cursor"] = json!(cursor);
    }
    params
}

pub fn overview() -> Request {
    (Op::BackupOverview, json!({}))
}

pub fn overview_watch() -> Request {
    (Op::BackupOverviewWatch, json!({}))
}

pub fn usage() -> Request {
    (Op::BackupUsage, json!({}))
}

/// The account's computers, and those removed from the backup for as long as
/// a restore point of theirs exists. An engram that doesn't know the member
/// ignores it and leaves the removed ones out, so it goes with every read.
pub fn computers() -> Request {
    (Op::BackupComputers, json!({"includeRemoved": true}))
}

/// A page of this computer's past runs, newest first.
pub fn history(cursor: Option<&str>) -> Request {
    (Op::BackupHistory, paged(json!({}), cursor))
}

/// Pauses backups until they are resumed.
pub fn pause(request_key: &str) -> Request {
    (Op::BackupPause, json!({"requestKey": request_key}))
}

pub fn resume(request_key: &str) -> Request {
    (Op::BackupResume, json!({"requestKey": request_key}))
}

/// What a press on Pause backups authorises.
pub fn pause_operation() -> Operation {
    Operation {
        kind: Op::BackupPause.name(),
        target: "backups".into(),
        choice: String::new(),
    }
}

/// What a press on Resume backups authorises.
pub fn resume_operation() -> Operation {
    Operation {
        kind: Op::BackupResume.name(),
        target: "backups".into(),
        choice: String::new(),
    }
}

/// `backup.pause` answers how backups are paused now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct PauseAnswer {
    pub paused: Paused,
}

/// `backup.resume` answers an empty object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct ResumeAnswer {}
