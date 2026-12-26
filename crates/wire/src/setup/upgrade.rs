//! Updating this computer with `ck upgrade`: what the app starts it with,
//! the plan it gives before anything changes (`ck.upgrade/v1`), how the
//! newest run stands (`ck.upgrade.last/v1`), and the words an update adds to
//! setup's stream. The app only reads what `ck` prints. A run belongs to
//! nobody: `ck` starts a process of its own for it, and every `ck` the app
//! starts here only prints what that process wrote.
//!
//! These commands stay as they are from the first public version on, and
//! newer ones may add to them, so a word or a member the app doesn't know is
//! passed over. A member it does know and can't read refuses the answer: a
//! plan shown with something left out is worse than none.

use serde::Deserialize;
use serde_json::Value;

use crate::doctor::{nullable, objects, words};

use super::PlanPart;

pub const PLAN_SCHEMA: &str = "ck.upgrade/v1";
pub const LAST_SCHEMA: &str = "ck.upgrade.last/v1";

/// The signed list moved on after the plan was read. Nothing has changed.
pub const PLAN_STALE: &str = "plan_stale";
/// There is no room for the backup any more. Nothing has changed.
pub const BACKUP_NOT_POSSIBLE: &str = "backup_not_possible";
/// An update or a setup was cut off, and nothing can be planned until that is
/// finished or undone.
pub(crate) const RECOVERY_NEEDED: &str = "recovery_needed";

// What finishing a part's update takes.
words!(Finish {
    ServiceRestart = "service_restart",
    ModuleRestart = "module_restart",
    AppRestart = "app_restart",
});

words!(Phase {
    Download = "download",
    Backup = "backup",
    Install = "install",
    Restart = "restart",
    Check = "check",
    Sharing = "sharing",
});

words!(NoChange {
    UpToDate = "up_to_date",
    NotApproved = "not_approved",
    AppNeedsNewerSystem = "app_needs_newer_system",
    NeedsApproval = "needs_approval",
});

words!(Outcome {
    Updated = "updated",
    Partly = "partly",
    NothingChanged = "nothing_changed",
    Failed = "failed",
    Interrupted = "interrupted",
});

words!(AppState {
    Waiting = "waiting",
    Placed = "placed",
    Failed = "failed",
});

words!(RunState {
    Running = "running",
    Succeeded = "succeeded",
    Failed = "failed",
    Interrupted = "interrupted",
});

/// Where the app's own new version stands. `waiting` is installed at the
/// next restart.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AppVersion {
    pub version: String,
    pub state: AppState,
    /// Why it couldn't be put in place. A run's own end has no such member.
    #[serde(default, deserialize_with = "nullable")]
    pub error: Option<PlaceError>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PlaceError {
    pub code: String,
    /// The service's own words. For `app_needs_newer_system` this is the
    /// sentence written for the person; for other codes it can be a technical cause.
    #[serde(default, deserialize_with = "nullable")]
    pub message: Option<String>,
}

impl AppVersion {
    /// Whether a restart would put it in place. A version that couldn't be
    /// moved there still waits, and a restart tries again; after any other
    /// failure it is gone.
    pub fn waits(&self) -> bool {
        let still_here = |error: &PlaceError| error.code == "place_failed";
        self.state == AppState::Waiting
            || (self.state == AppState::Failed && self.error.as_ref().is_some_and(still_here))
    }
}

/// How an update ended, as its last line says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    pub result: Outcome,
    /// Alfonso's own new version, when the update brought one.
    pub app: Option<AppVersion>,
    /// Parts that stay as they are until the person approves their new file.
    pub needs_approval: Vec<NeedsApproval>,
}

impl Ended {
    /// Reads the member of the stream's last line. The result decides
    /// everything the person is told, so without one there is no ending.
    /// The app's version only adds an offer to restart: one that can't be
    /// read falls away alone. So does the list of parts that wait for
    /// approval: each of them has its sentence on its own line, too.
    pub(super) fn read(value: Value) -> Option<Self> {
        Some(Self {
            result: serde_json::from_value(value.get("result")?.clone()).ok()?,
            app: value
                .get("app")
                .and_then(|app| serde_json::from_value(app.clone()).ok()),
            needs_approval: value
                .get("needs_approval")
                .and_then(|parts| serde_json::from_value(parts.clone()).ok())
                .unwrap_or_default(),
        })
    }
}

/// A module the update leaves as it is, because settings approval is on and
/// the service wouldn't start its new file. That is no failure.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct NeedsApproval {
    pub module_id: String,
    pub name: String,
    /// What happens to it and what helps, as a sentence the person reads.
    pub sentence: String,
}

/// `ck`'s arguments for the plan. It changes nothing.
pub fn plan_args() -> Vec<String> {
    ["--json", "upgrade", "--dry-run"].map(String::from).into()
}

/// `ck`'s arguments that start an update of exactly the plan `digest`
/// names. `parent_window` is the app window's handle on Windows, which
/// parents the system prompt `ck` raises; other systems pass none.
pub fn start_args(digest: &str, backup: bool, parent_window: Option<usize>) -> Vec<String> {
    let mut args: Vec<String> = [
        "upgrade",
        "--stream",
        "--plan",
        digest,
        if backup { "--backup" } else { "--no-backup" },
    ]
    .map(String::from)
    .into();
    super::inputs::parent_arg(&mut args, parent_window);
    args
}

/// `ck`'s arguments that print a run again from its first line and stay
/// with it to its last. It starts nothing. None for an id that isn't one, so
/// that no word from a stream ever reaches `ck` as an option.
pub fn follow_args(run_id: &str) -> Option<Vec<String>> {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.');
    (run_id.starts_with(|first: char| first.is_ascii_alphanumeric())
        && run_id.len() <= 128
        && run_id.bytes().all(plain))
    .then(|| ["upgrade", "--follow", run_id].map(String::from).into())
}

/// `ck`'s arguments for how the newest run stands.
pub fn last_args() -> Vec<String> {
    ["--json", "upgrade", "--last"].map(String::from).into()
}

/// A part named beside the plan: one that stays off, or starts again.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Named {
    pub module_id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Backup {
    #[serde(deserialize_with = "nullable")]
    pub bytes: Option<u64>,
    /// Whether there is room for it.
    pub possible: bool,
    /// Why there can't be one, as a sentence the person reads.
    #[serde(deserialize_with = "nullable")]
    pub reason: Option<String>,
}

/// What an update would do to this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    /// Names exactly this plan. Starting an update names it again, and `ck`
    /// refuses once its list has moved on.
    pub digest: String,
    /// Only what changes.
    pub parts: Vec<PlanPart>,
    pub total_download_bytes: u64,
    pub backup: Backup,
    /// Parts that are off now and stay off.
    pub stays_off: Vec<Named>,
    /// Parts that are off now and start because the service restarts.
    pub starts_again: Vec<Named>,
    /// Parts among `parts` that stay as they are until the person approves
    /// their new file.
    pub needs_approval: Vec<NeedsApproval>,
    /// Whether the person is asked "Verify it's you" before anything changes.
    /// Only a computer that asks before a module stops does so.
    pub asks: bool,
    /// Whether the person is asked "Verify it's you" once more after the
    /// service has restarted.
    pub asks_again: bool,
    /// What this update does before its own work, as a sentence the person
    /// reads: it finishes the last one, which stopped halfway.
    pub note: Option<String>,
}

/// An update or a setup that was cut off, which stands in the way of a plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CutOff {
    /// What helps, in `ck`'s words.
    pub sentence: String,
    /// Starting an update with this digest finishes it. None when it can't be
    /// finished from here.
    pub digest: Option<String>,
    /// How many of its parts are installed, and how many it had, when the run
    /// left a file that tells.
    pub installed: Option<(u64, u64)>,
}

/// What `ck` answered when asked for the plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Planned {
    Ready(Box<Preview>),
    /// It couldn't plan, and this is its sentence.
    Refused(String),
    /// The last update has to be finished first.
    CutOff(CutOff),
    /// A `ck` from before the app could update this computer.
    TooOld,
    /// No answer the app can read.
    Unreadable,
}

#[derive(Deserialize)]
struct PlanMember {
    digest: String,
    #[serde(deserialize_with = "objects")]
    parts: Vec<PlanPart>,
    total_download_bytes: u64,
    backup: Backup,
    #[serde(deserialize_with = "objects")]
    stays_off: Vec<Named>,
    #[serde(deserialize_with = "objects")]
    starts_again: Vec<Named>,
    /// Absent when no part waits, and from an older `ck`, which doesn't ask
    /// the service before it stops a module.
    #[serde(default, deserialize_with = "objects")]
    needs_approval: Vec<NeedsApproval>,
    /// A `ck` that doesn't say so asks at most where it asks twice, and a
    /// promised window that never comes is the worse mistake.
    #[serde(default)]
    asks: bool,
    /// A `ck` from before the app could be told so asks no second time.
    #[serde(default)]
    asks_again: bool,
    /// The same `ck` gives no note, which is the same as having none.
    #[serde(default, deserialize_with = "nullable")]
    note: Option<String>,
}

/// Reads the one object the plan's command prints.
pub fn read_plan(stdout: &[u8]) -> Planned {
    let Ok(answer) = serde_json::from_slice::<Value>(stdout) else {
        return Planned::Unreadable;
    };
    if answer.get("schema").and_then(Value::as_str) != Some(PLAN_SCHEMA) {
        return Planned::Unreadable;
    }
    match answer.get("plan") {
        None => Planned::TooOld,
        Some(Value::Null) => {
            let error = answer.get("error");
            cut_off(error).map_or_else(
                || sentence(error).map_or(Planned::Unreadable, Planned::Refused),
                Planned::CutOff,
            )
        }
        Some(plan) => match serde_json::from_value::<PlanMember>(plan.clone()) {
            Ok(plan) if is_digest(&plan.digest) => Planned::Ready(Box::new(Preview {
                digest: plan.digest,
                parts: plan.parts,
                total_download_bytes: plan.total_download_bytes,
                backup: plan.backup,
                stays_off: plan.stays_off,
                starts_again: plan.starts_again,
                asks: plan.asks || plan.asks_again,
                needs_approval: plan.needs_approval,
                asks_again: plan.asks_again,
                note: plan.note,
            })),
            _ => Planned::Unreadable,
        },
    }
}

/// What `error` says of an update or a setup that was cut off, when it says
/// that. A digest that isn't one counts as none: the person then reads what
/// helps, and no press names it to `ck`.
fn cut_off(error: Option<&Value>) -> Option<CutOff> {
    let said = error?;
    if said.get("code").and_then(Value::as_str) != Some(RECOVERY_NEEDED) {
        return None;
    }
    let count = |member: &str| said.get(member).and_then(Value::as_u64);
    Some(CutOff {
        sentence: sentence(error)?,
        digest: said
            .get("plan_digest")
            .and_then(Value::as_str)
            .filter(|digest| is_digest(digest))
            .map(str::to_owned),
        installed: count("installed").zip(count("of")),
    })
}

fn is_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// The words of an error `ck` gives with an answer: some of its errors call
/// them `sentence`, others `message`.
fn sentence(error: Option<&Value>) -> Option<String> {
    let error = error?;
    ["sentence", "message"]
        .iter()
        .find_map(|member| error.get(member)?.as_str())
        .filter(|words| !words.trim().is_empty())
        .map(str::to_owned)
}

/// How the newest run stands, after its lines stopped short.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Last {
    pub run_id: String,
    pub plan_digest: Option<String>,
    pub state: RunState,
    /// What the run came to and why nothing changed. Look at these before
    /// `state`: a run the person declined has state `failed` and result
    /// `nothing_changed`, and one that left the app out has state `succeeded`.
    pub result: Option<Outcome>,
    pub reason: Option<NoChange>,
    /// Why it failed, in `ck`'s words.
    pub sentence: Option<String>,
    /// Alfonso's own new version, when one waits or was put in place.
    pub app: Option<AppVersion>,
}

/// Reads the one object the newest run's command prints. None when there is
/// no run, or no answer the app can read.
pub fn read_last(stdout: &[u8]) -> Option<Last> {
    let answer: Value = serde_json::from_slice(stdout).ok()?;
    if answer.get("schema").and_then(Value::as_str) != Some(LAST_SCHEMA) {
        return None;
    }
    let run = answer.get("run")?;
    Some(Last {
        run_id: run.get("run_id")?.as_str()?.to_owned(),
        plan_digest: run
            .get("plan_digest")
            .and_then(Value::as_str)
            .map(str::to_owned),
        state: serde_json::from_value(run.get("state")?.clone()).ok()?,
        result: run
            .get("result")
            .and_then(|value| serde_json::from_value(value.clone()).ok()),
        reason: run
            .get("reason")
            .and_then(|value| serde_json::from_value(value.clone()).ok()),
        sentence: sentence(run.get("error")),
        app: answer
            .get("app_placement")
            .and_then(|app| serde_json::from_value(app.clone()).ok()),
    })
}

#[cfg(test)]
mod tests;
