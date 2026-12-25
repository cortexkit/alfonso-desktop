//! An Alfonso's Shells pane: the commands it runs and ran, and those its
//! delegated workers run, as AFT's shell watch lists them. A finished
//! command stays as long as AFT lists it, an hour after it ends; the app
//! keeps no copy of its own.
//!
//! The pane has two tabs, the Alfonso's own commands and its workers'. Each
//! lists the commands still going first, then the finished ones, newest
//! first in each.

use std::collections::HashMap;
use std::time::Instant;

use subc_client_rs::CallError;

use crate::gate::Operation;
use crate::model::{Execution, Work, ago};
use crate::panes::empty::Empty;
use crate::wire::Op;
use crate::wire::health::ModuleNames;
use crate::wire::shells::{Ending, Listed, Row, StopAnswer, Stopped, names_call, stop_answer};
use crate::wire::stop::StopControl;
use crate::wire::transcript::{Message, Part, Readable, State as Reading, Transcript};

pub const TITLE: &str = "Shells";

/// The letter that switches between the two tabs.
pub const SWITCH_KEY: &str = "w";

/// What a screen reader calls the switch between the tabs.
pub const SWITCH_LABEL: &str = "Whose commands to show";

/// What the pane says before the watch has answered in full.
pub const READING: &str = "Reading the commands\u{2026}";

/// What the pane says for an Alfonso read from another computer: AFT's
/// shell watch is offered only on the computer it runs on.
pub const ELSEWHERE: &str = "Commands show only for a Fonso on this computer.";

/// Whose commands the pane lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    /// The Alfonso's own.
    #[default]
    Own,
    /// Those its delegated workers run.
    Workers,
}

impl Tab {
    pub const ALL: [Tab; 2] = [Tab::Own, Tab::Workers];

    pub fn words(self) -> &'static str {
        match self {
            Tab::Own => "Its own",
            Tab::Workers => "Its workers",
        }
    }

    /// The tab's place in the switch.
    pub fn index(self) -> usize {
        match self {
            Tab::Own => 0,
            Tab::Workers => 1,
        }
    }

    pub fn at(index: usize) -> Self {
        if index == 1 { Tab::Workers } else { Tab::Own }
    }

    pub fn other(self) -> Self {
        match self {
            Tab::Own => Tab::Workers,
            Tab::Workers => Tab::Own,
        }
    }

    /// Whether the tab lists `row`. AFT says whose a command is in its
    /// holder: the Alfonso's own (`agent`) or a worker's (`worker`). A
    /// process no agent started is in neither.
    pub fn admits(self, row: &Row) -> bool {
        row.holder.kind
            == match self {
                Tab::Own => "agent",
                Tab::Workers => "worker",
            }
    }

    /// What the tab says while it lists nothing.
    pub fn empty(self) -> Empty {
        Empty::new(
            "No commands in the last hour",
            match self {
                Tab::Own => "Commands this Fonso runs show here until an hour after they end.",
                Tab::Workers => "Commands its workers run show here until an hour after they end.",
            },
            "No commands in the last hour.",
        )
    }
}

/// What the pane shows in place of its list, or the list.
#[derive(Debug, PartialEq)]
pub enum Body<'a> {
    /// One plain line: the watch has not answered yet, AFT can't be reached,
    /// or the Alfonso is on another computer.
    Line(&'a str),
    /// The tab lists nothing.
    Empty(Empty),
    /// The tab's rows, in the order they show.
    Rows(Vec<&'a Row>),
}

/// What the pane shows for `tab`. `listed` is what the Alfonso's watch
/// lists, when the app holds one; `unreachable` is why the watch failed,
/// while it does; `elsewhere` says the Alfonso is read from another
/// computer. Rows that may be out of date are not shown while AFT can't be
/// reached, and an empty list is never shown before the watch has answered.
pub fn body<'a>(
    listed: Option<&'a Listed>,
    unreachable: Option<&'a str>,
    elsewhere: bool,
    tab: Tab,
) -> Body<'a> {
    if elsewhere {
        return Body::Line(ELSEWHERE);
    }
    if let Some(reason) = unreachable {
        return Body::Line(reason);
    }
    let Some(listed) = listed.filter(|listed| listed.answered()) else {
        return Body::Line(READING);
    };
    let rows = shown(listed.rows(), tab);
    if rows.is_empty() {
        Body::Empty(tab.empty())
    } else {
        Body::Rows(rows)
    }
}

/// The rows `tab` lists: the commands still going first, then the finished
/// ones, newest first in each. A command still going is as new as its
/// start, a finished one as its end.
pub fn shown(rows: &[Row], tab: Tab) -> Vec<&Row> {
    let mut shown: Vec<_> = rows.iter().filter(|row| tab.admits(row)).collect();
    let newest = |row: &Row| {
        if row.in_progress() {
            row.started_at_ms
        } else {
            row.ended_at_ms.unwrap_or(row.started_at_ms)
        }
    };
    shown.sort_by(|a, b| {
        (b.in_progress(), newest(b))
            .cmp(&(a.in_progress(), newest(a)))
            .then_with(|| a.task_id.cmp(&b.task_id))
    });
    shown
}

/// The count in the pane's head: how many of the tab's commands are still
/// going, and nothing when none is.
pub fn head(rows: &[&Row]) -> Option<String> {
    let going = rows.iter().filter(|row| row.in_progress()).count();
    (going > 0).then(|| format!("{going} running"))
}

/// What a row's glyph shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Still going, or a build server's job still queued.
    Running,
    /// Exited with 0.
    Done,
    /// Exited with another code, or was stopped or timed out.
    Failed,
    /// Ended without saying how.
    Ended,
}

impl State {
    pub fn of(row: &Row) -> Self {
        match row.ending() {
            None => State::Running,
            // A command the person stopped ended as they asked: it takes the
            // plain ended mark, not a failure's.
            Some(_) if row.stopped_by_person() => State::Ended,
            Some(Ending::Code(0)) => State::Done,
            Some(Ending::Code(_) | Ending::Stopped | Ending::TimedOut) => State::Failed,
            Some(Ending::Unknown) => State::Ended,
        }
    }

    /// The state in words, for a screen reader: the glyph says it only to
    /// the eye.
    fn spoken(self) -> &'static str {
        match self {
            State::Running => "running",
            State::Done => "done",
            State::Failed => "failed",
            State::Ended => "ended",
        }
    }
}

/// The words of one row, as it draws them.
#[derive(Debug, PartialEq, Eq)]
pub struct Line {
    pub state: State,
    /// The call's own description, or the command when it gave none.
    pub description: String,
    /// For a worker's command, the title of the delegated work it runs in,
    /// when the app holds it.
    pub worker: Option<String>,
    /// How long the command has run, or ran.
    pub time: String,
    /// The command, on one line.
    pub command: String,
    /// Where it runs, then how it ended once it has.
    pub place: String,
    /// Whether the place reads in red: the command failed.
    pub failed: bool,
    /// Stop, while the command runs: ready to be held, or dimmed while a
    /// stop of it is on its way. None once the command has ended.
    pub stop: Option<StopControl>,
    /// A line under the row: why a stop didn't go through, or that a
    /// stop's end wasn't confirmed.
    pub under: Option<Under>,
    /// The row's name for a screen reader.
    pub label: String,
}

/// A line drawn under a row, about a stop the person asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Under {
    /// AFT ended the command as lost after the stop: it couldn't confirm
    /// that the command stopped.
    Unconfirmed,
    /// The stop didn't go through: why, in words. Stop is offered again.
    Failed(String),
}

impl Under {
    pub fn words(&self) -> &str {
        match self {
            Under::Unconfirmed => UNCONFIRMED,
            Under::Failed(reason) => reason,
        }
    }
}

/// The words of `row`, with `now` the model's clock in milliseconds, `work`
/// the Alfonso's delegated work, when the app holds it, and `asked` the
/// person's stop of the command, while the app holds one.
pub fn line(row: &Row, now: i64, work: Option<&[Work]>, asked: Option<&Asked>) -> Line {
    let state = State::of(row);
    let command = one_line(row.command.as_deref().unwrap_or_default());
    let description = row
        .title
        .as_deref()
        .map(one_line)
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| command.clone());
    let worker = work
        .and_then(|work| worker_title(row, work))
        .map(str::to_owned);
    let time = time(row, now);
    let stopping = row.in_progress() && asked == Some(&Asked::Stopping);
    let place = if stopping {
        stopping_words(row)
    } else if row.ending().is_some() && row.stopped_by_person() {
        STOPPED_BY_YOU.to_owned()
    } else {
        place(row)
    };
    let stop = row.in_progress().then_some(if stopping {
        StopControl::Stopping
    } else {
        StopControl::Ready
    });
    let under = match asked {
        Some(Asked::Failed(reason)) if row.in_progress() => Some(Under::Failed(reason.clone())),
        _ => row.stop_unconfirmed().then_some(Under::Unconfirmed),
    };
    let label = [
        Some(description.as_str()),
        worker.as_deref(),
        Some(state.spoken()),
        Some(time.as_str()).filter(|time| !time.is_empty()),
        Some(place.as_str()),
        under.as_ref().map(Under::words),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    Line {
        state,
        description,
        worker,
        time,
        command,
        failed: state == State::Failed,
        place,
        stop,
        under,
        label,
    }
}

/// Text that may hold line breaks, as one line.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where a command runs: this computer for one with no build server, else
/// the server's name, or "Build server" while the job names none. Once it
/// ended, how it ended follows.
pub fn place(row: &Row) -> String {
    let at = at(row).unwrap_or("This computer");
    match row.ending() {
        Some(Ending::Code(code)) => format!("{at} \u{b7} exit {code}"),
        Some(Ending::Stopped) => format!("{at} \u{b7} stopped"),
        Some(Ending::TimedOut) => format!("{at} \u{b7} timed out"),
        Some(Ending::Unknown) | None => at.to_owned(),
    }
}

/// The build server a command was sent to, by name, or "Build server"
/// while the job names none; none for a command run on this computer.
fn at(row: &Row) -> Option<&str> {
    row.remote.as_ref().map(|remote| {
        remote
            .host
            .as_deref()
            .filter(|host| !host.trim().is_empty())
            .unwrap_or("Build server")
    })
}

/// Where a command reads while the person's stop of it is on its way: the
/// build server it stops on, when the job names one.
fn stopping_words(row: &Row) -> String {
    match row
        .remote
        .as_ref()
        .and_then(|remote| remote.host.as_deref())
        .map(str::trim)
        .filter(|host| !host.is_empty())
    {
        Some(host) => format!("Stopping on {host}\u{2026}"),
        None => STOPPING.to_owned(),
    }
}

/// How long a command has run, by the model's clock `now`, which moves a
/// minute at a time, so it reads as an age ("now", "19m"). A finished
/// command's run time is exact and never changes, so it shows its seconds.
pub fn time(row: &Row, now: i64) -> String {
    let started = i64::try_from(row.started_at_ms).unwrap_or(i64::MAX);
    if row.ending().is_none() {
        return ago(now, started);
    }
    row.ended_at_ms
        .map(|ended| ran(ended.saturating_sub(row.started_at_ms)))
        .unwrap_or_default()
}

/// A finished command's run time: "41s", "6m", "2h 5m".
fn ran(ms: u64) -> String {
    let seconds = ms / 1000;
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m", seconds / 60),
        _ => match seconds / 60 % 60 {
            0 => format!("{}h", seconds / 3600),
            minutes => format!("{}h {minutes}m", seconds / 3600),
        },
    }
}

/// The delegated work a worker's command runs in, by the worker's run id.
fn worker_run<'a>(row: &Row, work: &'a [Work]) -> Option<(&'a Work, &'a Execution)> {
    if row.holder.kind != "worker" {
        return None;
    }
    let id = row.holder.execution_id.as_deref()?;
    work.iter().find_map(|item| {
        item.executions
            .iter()
            .find(|execution| execution.execution_id.as_deref() == Some(id))
            .map(|execution| (item, execution))
    })
}

/// The title of the delegated work a worker's command runs in, when the app
/// holds that work.
pub fn worker_title<'a>(row: &Row, work: &'a [Work]) -> Option<&'a str> {
    worker_item(row, work).map(|item| item.title.as_str())
}

/// The delegated work a worker's command runs in, when the app holds it.
pub fn worker_item<'a>(row: &Row, work: &'a [Work]) -> Option<&'a Work> {
    worker_run(row, work).map(|(item, _)| item)
}

/// The chat a command's call is in, as harness and session, when it can be
/// named. An Alfonso's own command is in its own chat, `home`, when the row
/// names that chat's session. A worker's is in the session the delegated
/// work lists for that worker's run.
pub fn chat(row: &Row, home: Option<&(String, String)>, work: &[Work]) -> Option<(String, String)> {
    match row.holder.kind.as_str() {
        "agent" => home
            .filter(|home| row.session.as_deref() == Some(home.1.as_str()))
            .cloned(),
        "worker" => {
            let (item, execution) = worker_run(row, work)?;
            // A revived worker's command may belong to a different session
            // from its current one. Never open today's chat for an old call.
            let key = (execution.harness.clone()?, execution.session.clone());
            item.tasks()
                .into_iter()
                .find(|task| !task.released && task.key == key)
                .map(|task| task.key)
        }
        _ => None,
    }
}

/// The cursor's next row: by one, or to an end, starting at the end the
/// person moves away from.
pub fn step(cursor: Option<usize>, by: isize, count: usize) -> Option<usize> {
    super::work::step(cursor, by, count)
}

/// What the call dialog says when the call a command ran from was not found
/// in its chat, read back past the command's start.
pub const CALL_GONE: &str = "This command\u{2019}s call isn\u{2019}t in its chat any more.";

/// The call AFT's call key `key` names among `messages`: its message, its
/// part's place in that message, and the part.
pub fn find_call<'a>(messages: &'a [Message], key: &str) -> Option<(&'a Message, usize, &'a Part)> {
    messages.iter().find_map(|message| {
        message
            .parts
            .iter()
            .enumerate()
            .find(|(_, part)| {
                matches!(part, Part::Tool { call_id: Some(id), .. }
                    if names_call(key, &message.message_id, id))
            })
            .map(|(at, part)| (message, at, part))
    })
}

/// What a call dialog opened by a call key does while the call isn't found
/// in what its chat holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seek {
    /// The chat's newest page, or an older one, is still on its way, or the
    /// last older page failed and the chat may still hold the call.
    Wait,
    /// Read the page before the oldest message held.
    ReadOlder,
    /// The chat reaches back before the command started, or has nothing
    /// older, and the call is not in it.
    Gone,
}

/// What to do for a call not found in `transcript`, whose command started
/// at `started_ms`.
pub fn seek(transcript: &Transcript, started_ms: u64) -> Seek {
    if transcript.readable != Readable::Ready
        || !matches!(transcript.state, Reading::Live | Reading::Empty(_))
        || transcript.reading_older
    {
        return Seek::Wait;
    }
    let oldest = transcript
        .messages
        .first()
        .and_then(|message| message.created_at_ms);
    let reached = oldest.is_some_and(|at| at <= i64::try_from(started_ms).unwrap_or(i64::MAX));
    match (&transcript.older, &transcript.older_error) {
        (Some(_), None) if !reached => Seek::ReadOlder,
        // Reading the page again would fail again at once, round after
        // round; the dialog keeps reading the chat as it was.
        (Some(_), Some(_)) if !reached => Seek::Wait,
        _ => Seek::Gone,
    }
}

/// The key that, held on the picked row, stops its command.
pub const STOP_KEY: &str = "x";

/// What Stop says of itself when pointed at.
pub const STOP_TOOLTIP: &str = "Hold to stop the command";

/// What a screen reader hears of Stop after its first activation: the
/// second one stops the command, since a screen reader can't hold.
pub const STOP_READY: &str = "Activate again to stop";

/// Where a running command reads while the person's stop of it is on its
/// way, unless it stops on a named build server.
pub const STOPPING: &str = "Stopping\u{2026}";

/// Where an ended command reads once the person stopped it.
pub const STOPPED_BY_YOU: &str = "Stopped by you";

/// The line under a command AFT ended as lost after the person's stop.
pub const UNCONFIRMED: &str = "Couldn\u{2019}t confirm it stopped. It may still be running.";

/// Why a stop did nothing when AFT holds no command by the row's id: it
/// never signals a process it can't prove is its own, so the row may still
/// show the command running.
pub const NOT_FOUND: &str =
    "Couldn\u{2019}t stop it. This computer doesn\u{2019}t hold this command any more.";

/// The stop of the command `task`, as the input gate records it: a press
/// authorizes this stop and no other.
pub fn stop_operation(task: &str) -> Operation {
    Operation {
        kind: Op::ShellsStop.name(),
        target: task.to_owned(),
        choice: String::new(),
    }
}

/// The name of the hold on Stop for the command `task`, so its progress
/// shows on that command's Stop alone.
pub fn stop_hold_key(task: &str) -> String {
    format!("shells-stop:{task}")
}

/// The name of the module that runs the commands, as the person reads it.
pub fn module_name(names: &ModuleNames) -> String {
    crate::panes::flows::module_name(names, Op::ShellsStop.module())
}

/// A stop the person asked for, as the app holds it until the command's
/// row shows how it ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Sent and not answered yet, or answered as on its way: Stop stays
    /// dimmed until the row ends.
    Stopping,
    /// The stop didn't go through: why, in words. Stop is offered again.
    Failed(String),
}

/// The person's stops, by the command's task id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stops(HashMap<String, Asked>);

impl Stops {
    pub fn of(&self, task: &str) -> Option<&Asked> {
        self.0.get(task)
    }

    /// Whether Stop can be held for `row`: its command runs and no stop of
    /// it is on its way.
    pub fn offered(&self, row: &Row) -> bool {
        row.in_progress() && self.of(&row.task_id) != Some(&Asked::Stopping)
    }

    /// The stop of `task` was sent: it is on its way, and a reason a stop
    /// before it failed for goes.
    pub fn begin(&mut self, task: &str) {
        self.0.insert(task.to_owned(), Asked::Stopping);
    }

    /// AFT answered the stop of `task`. Returns the row the answer gives,
    /// for the list to take in before the watch sends it.
    pub fn answer(&mut self, task: &str, answer: Result<StopAnswer, String>) -> Option<Row> {
        let StopAnswer { result, row } = match answer {
            Ok(answer) => answer,
            Err(reason) => {
                self.0.insert(task.to_owned(), Asked::Failed(reason));
                return None;
            }
        };
        let row = row.map(|row| *row).filter(|row| row.task_id == task);
        match result {
            Stopped::NotFound => {
                self.0
                    .insert(task.to_owned(), Asked::Failed(NOT_FOUND.to_owned()));
            }
            // The row says how the command ended: stopped, its own end, or
            // lost.
            Stopped::Stopped | Stopped::AlreadyFinished | Stopped::Unconfirmed
                if row.as_ref().is_some_and(|row| !row.in_progress()) =>
            {
                self.0.remove(task);
            }
            // On its way, or an answer with no row this app can read: Stop
            // stays dimmed until the watch shows the command's end.
            _ => {
                self.0.insert(task.to_owned(), Asked::Stopping);
            }
        }
        row
    }

    /// Lets go of the stops of commands `ended` says have ended: their rows
    /// say how. Returns whether any went.
    pub fn settle(&mut self, ended: impl Fn(&str) -> bool) -> bool {
        let before = self.0.len();
        self.0.retain(|task, _| !ended(task));
        self.0.len() != before
    }
}

/// The stop's answer as the app holds it: AFT's answer, or why there is
/// none to act on, in words, with `module` the name of the module that runs
/// the commands.
pub fn stop_outcome(reply: Result<Vec<u8>, CallError>, module: &str) -> Result<StopAnswer, String> {
    match reply {
        Ok(body) => stop_answer(&body).map_err(|error| {
            crate::log_line!("shells.stop: unreadable answer: {error}");
            format!("Couldn\u{2019}t stop it. {module}\u{2019}s answer couldn\u{2019}t be read.")
        }),
        Err(error) => Err(stop_failure(&error, module)),
    }
}

/// Why a stop didn't go through, in words, for a refusal or a call
/// `module` never answered.
fn stop_failure(error: &CallError, module: &str) -> String {
    let CallError::Module(refusal) = error else {
        return format!(
            "Couldn\u{2019}t stop it. {}",
            crate::wire::out_of_reach(module, error)
        );
    };
    let code = refusal.code.as_str();
    crate::log_line!(
        "shells.stop refused: code={code:?} message={:?}",
        refusal.message
    );
    let transient = refusal
        .detail
        .as_ref()
        .and_then(|detail| detail.get("class"))
        .and_then(|class| class.as_str())
        == Some("transient");
    if transient {
        return crate::wire::BUSY_WRITE.to_owned();
    }
    match code {
        "not_found" | "shell_not_found" => NOT_FOUND.to_owned(),
        // The route isn't the trusted desktop's, or it may only read
        // commands.
        "shells_read_only" | "forbidden" | "not_admitted" | "permission_denied"
        | "unauthorized" => NOT_LET.to_owned(),
        _ if code.ends_with("_required") => NOT_LET.to_owned(),
        "invalid_request" | "invalid_params" => {
            format!("Couldn\u{2019}t stop it. {module} didn\u{2019}t understand the request.")
        }
        _ if crate::wire::not_offered(code) => {
            format!(
                "Couldn\u{2019}t stop it. {module} on this computer can\u{2019}t stop commands yet."
            )
        }
        _ => format!("Couldn\u{2019}t stop it. {module} refused."),
    }
}

/// Why a stop did nothing when this computer doesn't let the app stop
/// commands.
const NOT_LET: &str =
    "Couldn\u{2019}t stop it. This computer didn\u{2019}t let this app stop commands.";

/// The Stop a screen reader activated once, waiting for its second
/// activation. A screen reader sends no release, so it can't hold: its
/// first activation readies Stop and says so, and only a second one on the
/// same command, in time, passes the input gate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StopReady(Option<(String, Instant)>);

/// What a screen reader's activation of a command's Stop does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activation {
    /// Nothing: the command can't be stopped now, or the input gate doesn't
    /// count the activation.
    Ignored,
    /// Stop is ready and says so; nothing is sent.
    Ready,
    /// The second activation: the gate has taken the stop's operation, and
    /// the caller sends it.
    Submit,
}

impl StopReady {
    /// Whether `task`'s Stop waits for its second activation. Its label
    /// says so until another activation or a stop changes it.
    pub fn is(&self, task: &str) -> bool {
        self.0.as_ref().is_some_and(|(ready, _)| ready == task)
    }

    /// A screen reader activated `task`'s Stop at `now`; `offered` says the
    /// command can still be stopped. The first activation readies it for as
    /// long as the gate keeps an authorization, since a screen reader has
    /// to speak the new label before the person acts on it. The gate has the
    /// computer ask the person at the second one, and the activation after
    /// that sends, with no other before it.
    pub fn activate(
        &mut self,
        task: &str,
        offered: bool,
        gate: &mut crate::gate::Gate,
        now: Instant,
    ) -> Activation {
        use crate::gate::{EXPIRY, Press};
        if !offered || gate.check_press(Press::Assistive, now).is_err() {
            return Activation::Ignored;
        }
        let ready = self
            .0
            .as_ref()
            .is_some_and(|(ready, until)| ready == task && now < *until);
        if !ready && !gate.confirms(&stop_operation(task), now) {
            self.0 = Some((task.to_owned(), now + EXPIRY));
            return Activation::Ready;
        }
        if gate
            .press(&stop_operation(task), Press::Assistive, now)
            .is_err()
        {
            return Activation::Ignored;
        }
        self.0 = None;
        Activation::Submit
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod stop_tests;
