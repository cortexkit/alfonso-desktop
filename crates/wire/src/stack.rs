//! `ck stack status --json` and `ck stack start --json`: whether CortexKit's
//! background service runs on this computer when the app can't reach it,
//! and starting it. Each prints one JSON object (`ck.stack.status/v1`,
//! `ck.stack.result/v1`), not a stream. Also the files that hint, before
//! either answers, whether CortexKit is set up here at all ([`hint`]). No
//! process lives here.

use serde::Deserialize;

use crate::doctor::inputs::System;
use crate::doctor::{nullable, words};

pub mod machine;

pub const STATUS_SCHEMA: &str = "ck.stack.status/v1";
pub const RESULT_SCHEMA: &str = "ck.stack.result/v1";

/// The arguments after the installed `ck`'s path for a status read.
pub fn status_args() -> Vec<String> {
    ["stack", "status", "--json"].map(str::to_owned).to_vec()
}

/// The arguments of a status read that only wants to know whether the
/// service runs: `ck` then leaves out its look for [`Unfinished`] things,
/// which starts programs of the modules. A `ck` older than 0.25.37 refuses
/// the flag and prints no report; the caller then asks with
/// [`status_args`], where that `ck` looks for nothing either.
pub fn quick_status_args() -> Vec<String> {
    status_args()
        .into_iter()
        .chain(["--quick".to_owned()])
        .collect()
}

/// The arguments for a start. `ck` waits for the daemon and its modules,
/// 120 seconds by default.
pub fn start_args() -> Vec<String> {
    ["stack", "start", "--json"].map(str::to_owned).to_vec()
}

words!(Source {
    Daemon = "daemon",
    ManagerAndRoster = "manager+roster",
});

words!(Manager {
    Loaded = "loaded",
    Running = "running",
    NotLoaded = "not_loaded",
    Unknown = "unknown",
});

/// The parts of a status report the app reads; the rest is ignored.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Status {
    schema: String,
    /// `daemon` when the daemon answered; otherwise the report comes from
    /// the service manager and the roster.
    pub source: Source,
    /// What the service manager says of the daemon's service.
    pub manager: Manager,
    /// Older reports omit this, and a manager that cannot tell may send
    /// null. Only a positive answer changes the wording of a stopped service.
    pub stopped_by_person: Option<bool>,
    #[serde(deserialize_with = "nullable")]
    pub daemon_pid: Option<u64>,
    /// How many modules the report lists: the daemon's own, or the
    /// roster's when the daemon didn't answer. What each says isn't read.
    #[serde(deserialize_with = "count")]
    pub modules: usize,
    /// Why the roster couldn't be read; null when it was, or when there is
    /// none.
    #[serde(deserialize_with = "nullable")]
    pub roster_error: Option<serde_json::Value>,
    /// What a setup left undone. None when `ck` can't say: it wasn't asked
    /// to look, a setup is at work, something couldn't be read, or it is
    /// older than 0.25.37 and leaves the member out. An empty list says that
    /// nothing is missing.
    #[serde(default, deserialize_with = "unfinished")]
    pub unfinished: Option<Vec<Unfinished>>,
}

/// One thing a setup left undone, in `ck`'s own words.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Unfinished {
    /// The setup stream's id for the same thing
    /// ([`crate::setup::PlanPart::component`]). Several can share one.
    pub component: String,
    /// What to call it, such as "Saved keys".
    pub name: String,
    /// What doesn't work now, and where the person changes it when setup
    /// doesn't take it up.
    pub text: String,
    /// Whether another run of setup takes it up.
    #[serde(default)]
    pub in_setup: bool,
}

/// The rows that can be read and say something. The rest of the report
/// counts even when none can.
fn unfinished<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Vec<Unfinished>>, D::Error> {
    let serde_json::Value::Array(rows) = serde_json::Value::deserialize(d)? else {
        return Ok(None);
    };
    Ok(Some(
        rows.into_iter()
            .filter_map(|row| serde_json::from_value::<Unfinished>(row).ok())
            .filter(|row| !row.name.trim().is_empty() && !row.text.trim().is_empty())
            .collect(),
    ))
}

fn count<'de, D: serde::Deserializer<'de>>(d: D) -> Result<usize, D::Error> {
    Ok(Vec::<serde::de::IgnoredAny>::deserialize(d)?.len())
}

impl Status {
    /// Whether CortexKit isn't set up on this computer, as Subconscious's
    /// `status-not-set-up` sample records it: no daemon answered, the
    /// service manager has no service registered, and the roster lists no
    /// module without having failed to be read. A computer that is set up
    /// but whose service isn't registered still lists its modules, so it
    /// reads as not running; a roster that couldn't be read says nothing
    /// either way.
    pub fn not_set_up(&self) -> bool {
        self.source == Source::ManagerAndRoster
            && self.daemon_pid.is_none()
            && self.manager == Manager::NotLoaded
            && self.roster_error.is_none()
            && self.modules == 0
    }
}

/// The parts of a start's completion report the app reads.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Report {
    schema: String,
    /// The process exit code, which the report repeats.
    pub exit: i32,
    #[serde(deserialize_with = "nullable")]
    pub message: Option<String>,
}

/// Reads a status report: one JSON object, pretty-printed or not.
pub fn decode_status(stdout: &[u8]) -> Option<Status> {
    serde_json::from_slice::<Status>(stdout)
        .ok()
        .filter(|status| status.schema == STATUS_SCHEMA)
}

pub fn decode_report(stdout: &[u8]) -> Option<Report> {
    serde_json::from_slice::<Report>(stdout)
        .ok()
        .filter(|result| result.schema == RESULT_SCHEMA)
}

/// What the app can tell of CortexKit on this computer while it has no
/// link to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Here {
    /// Not read yet, or the read said nothing the app can go on. As the
    /// files' [`hint`]: they look set up, or the app can't tell.
    #[default]
    Unknown,
    /// No `ck` at the fixed places setup installs it.
    NotInstalled,
    /// `ck` is installed, but nothing is set up: no service, no modules
    /// ([`Status::not_set_up`]).
    NotSetUp,
    /// Set up, and the service manager says the daemon doesn't run.
    NotRunning,
    /// The service is stopped and will stay stopped until explicitly started.
    StoppedByPerson,
    /// The daemon runs, or the service manager says it does: it may only
    /// be slow to answer.
    Running,
}

impl Here {
    /// What a status read says. Only the service manager's word that the
    /// service is loaded but stopped, or not loaded on a computer that is
    /// set up, counts as not running; a manager that can't tell leaves the
    /// app's usual notice.
    pub fn of_status(status: &Status) -> Self {
        match (&status.source, &status.manager) {
            (Source::Daemon, _) | (_, Manager::Running) => Self::Running,
            _ if status.not_set_up() => Self::NotSetUp,
            (Source::ManagerAndRoster, Manager::Loaded | Manager::NotLoaded) => {
                if status.stopped_by_person == Some(true) {
                    Self::StoppedByPerson
                } else {
                    Self::NotRunning
                }
            }
            _ => Self::Unknown,
        }
    }
}

/// Where CortexKit's setup writes the daemon's service definition, the file
/// `ck` itself goes by to tell whether this computer is set up: setup writes
/// it when it installs the daemon, and `ck setup --uninstall` removes it.
/// Places for the requested system, not the compiler's host; none when the
/// folder they are made from isn't known. `home` is USERPROFILE on Windows
/// and HOME elsewhere. `settings` is the folder the system keeps a person's
/// program files in: LOCALAPPDATA on Windows, and XDG_CONFIG_HOME on Linux,
/// where only an absolute path counts; macOS has none.
pub fn service_files(system: System, home: Option<&str>, settings: Option<&str>) -> Vec<String> {
    let home = home.filter(|home| !home.is_empty());
    match system {
        // Setup writes it to the cortexkit folder of LOCALAPPDATA since core
        // 0.25.8. An installation from before that keeps it in the profile
        // folder.
        System::Windows => {
            let home = home.map(|home| home.trim_end_matches(['\\', '/']));
            let settings = settings
                .filter(|folder| !folder.is_empty())
                .map(|folder| folder.trim_end_matches(['\\', '/']).to_owned())
                .or_else(|| home.map(|home| format!(r"{home}\AppData\Local")));
            settings
                .map(|folder| format!(r"{folder}\cortexkit\cortexkit-subc-daemon.xml"))
                .into_iter()
                .chain(home.map(|home| format!(r"{home}\cortexkit-subc-daemon.xml")))
                .collect()
        }
        System::MacOs => home
            .map(|home| {
                let home = home.trim_end_matches('/');
                vec![format!("{home}/Library/LaunchAgents/cortexkit.subc.plist")]
            })
            .unwrap_or_default(),
        System::Linux => {
            let config = match settings.filter(|dir| dir.starts_with('/')) {
                Some(dir) => dir.trim_end_matches('/').to_owned(),
                None => match home {
                    Some(home) => format!("{}/.config", home.trim_end_matches('/')),
                    None => return Vec::new(),
                },
            };
            vec![format!("{config}/systemd/user/cortexkit-subc.service")]
        }
    }
}

/// What two file checks say of CortexKit on this computer before the link
/// or `ck` has answered, so the window knows from its first frame whether
/// to open on the welcome. `ck` is whether one of the fixed places setup
/// installs `ck` holds something; `service` whether any of
/// [`service_files`] does, or none when no place for it could be named,
/// which says nothing. It is only a hint: a link that connects, and a
/// status read's answer, both win over it (`alfonso_core::panes::welcome`).
pub fn hint(ck: bool, service: Option<bool>) -> Here {
    match (ck, service) {
        (false, _) => Here::NotInstalled,
        (true, Some(false)) => Here::NotSetUp,
        // Set up, or the app can't tell: the usual frame, as before any
        // read.
        (true, Some(true) | None) => Here::Unknown,
    }
}

/// How a start ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Started {
    /// Exit 0: the daemon and its modules came up. A module `ck` hadn't
    /// health-checked by its deadline (`not_health_checked`) doesn't fail
    /// a start, so a start that ran out of time on one still reads as up.
    Yes,
    /// Exit 2: refused before anything changed, for example when the
    /// person declined the computer's approval prompt, or the daemon's
    /// service file is missing and setup has to repair it.
    Refused,
    /// Anything else, including a start that wrote no report.
    Failed,
}

impl Started {
    /// From the report, or the process's exit code when there is none.
    pub fn of(result: Option<&Report>, exit_code: Option<i32>) -> Self {
        match result.map(|result| result.exit).or(exit_code) {
            Some(0) => Self::Yes,
            Some(2) => Self::Refused,
            _ => Self::Failed,
        }
    }
}

/// What the page that takes the window shows when the app can't reach
/// CortexKit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    /// The usual "No link" page: CortexKit runs but doesn't answer, or
    /// the app can't tell.
    Usual,
    /// CortexKit isn't set up on this computer: no `ck`, or a `ck` with
    /// nothing set up. There is nothing to start, so it never offers
    /// Start CortexKit. The welcome takes the window in place of that
    /// page (`alfonso_core::panes::welcome`), on both computers alike.
    NotSetUp,
    NotRunning,
    StoppedByPerson,
    Starting,
    /// A start ran but the service isn't up.
    DidntStart,
    /// `ck` refused a start before anything changed. Shown as a start that
    /// didn't happen, without the failure's sentence about the service
    /// stopping again.
    Refused,
}

/// Where a start the person asked for stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Start {
    #[default]
    None,
    /// Waiting for `ck stack start`'s report.
    Waiting,
    /// It came back, but the daemon isn't up.
    Failed,
    /// It came back refused before anything changed.
    Refused,
}

impl Start {
    /// Where the start the window waited for stands once it ended. One
    /// that brought the service up leaves nothing to show: the window
    /// connects.
    pub fn after(started: Started) -> Self {
        match started {
            Started::Yes => Self::None,
            Started::Refused => Self::Refused,
            Started::Failed => Self::Failed,
        }
    }
}

pub fn case(here: Here, start: Start) -> Case {
    match (start, here) {
        // Nothing to start on a computer CortexKit isn't set up on, so no
        // start or its Try again is ever offered there.
        (_, Here::NotInstalled | Here::NotSetUp) => Case::NotSetUp,
        (Start::Waiting, _) => Case::Starting,
        (Start::Failed, _) => Case::DidntStart,
        (Start::Refused, _) => Case::Refused,
        (Start::None, Here::NotRunning) => Case::NotRunning,
        (Start::None, Here::StoppedByPerson) => Case::StoppedByPerson,
        (Start::None, _) => Case::Usual,
    }
}

/// How a finished `ck stack start` ended, from its stdout and its exit
/// code. `ck`'s own sentence about it (`message`) goes to the app log and
/// never on screen: it names files and commands the person doesn't need,
/// and the page offers the doctor instead.
pub fn start_ended(stdout: &[u8], exit_code: Option<i32>) -> Started {
    let report = decode_report(stdout);
    let started = Started::of(report.as_ref(), exit_code);
    if let Some(message) = report.as_ref().and_then(|report| report.message.as_deref()) {
        log_line!("stack: start ended ({started:?}): {message}");
    }
    started
}

pub const NOT_RUNNING: &str = "CortexKit isn’t running";
pub const STOPPED: &str = "CortexKit is stopped";
pub const STOPPED_REASON: &str =
    "CortexKit will stay stopped until you start it again, even if you restart this computer.";
pub const NOT_RUNNING_REASON: &str = "CortexKit is installed on this computer, but its background service isn’t running, so Alfonso has nothing to show.";
pub const START: &str = "Start CortexKit";
pub const STARTING_TITLE: &str = "Starting CortexKit…";
pub const STARTING_REASON: &str = "Alfonso connects as soon as it answers. Right after this computer starts, that can take a minute.";
pub const STARTING: &str = "Starting…";
pub const CANCEL: &str = "Cancel";
pub const DIDNT_START: &str = "CortexKit didn’t start";
pub const DIDNT_START_REASON: &str = "Its background service stopped again right after it started. The doctor can find out why and fix it.";
/// A refused start's reason: only the doctor's part of a failed start's,
/// since the service never started to stop again.
pub const REFUSED_REASON: &str = "The doctor can find out why and fix it.";
pub const TRY_AGAIN: &str = "Try again";
pub const OPEN_DOCTOR: &str = "Open the doctor";

/// The operation the input gate admits for Start CortexKit and its Try
/// again. It covers two steps: one run of `ck stack start` and, only if
/// Subconscious's first answer about this copy of Alfonso after that is that it
/// doesn't recognise it and the installed one can open, quitting this copy and
/// one request to open the installed one, as a press on Open Alfonso again
/// does. It is one operation, so the second step never needs a press of its
/// own and can't be let through without the first.
pub fn start_operation() -> crate::gate::Operation {
    crate::gate::Operation {
        kind: "stack.start",
        target: "this computer".into(),
        choice: "start, then open the installed Alfonso if this copy isn’t recognised".into(),
    }
}

#[cfg(test)]
mod tests;
