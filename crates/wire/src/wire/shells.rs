//! AFT's local command rows and byte-addressed output. The transcript and
//! call id together identify the shell; the task id addresses its output.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use tokio::sync::mpsc::UnboundedSender;

use super::{Op, REOPEN_AFTER, conn::Conn, retry_wait};

#[derive(Serialize)]
struct WatchParams<'a> {
    agent_ids: [&'a str; 1],
    #[serde(skip_serializing_if = "Option::is_none")]
    include_workers: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cursor: Option<&'a str>,
}

#[derive(Serialize)]
struct OutputParams<'a> {
    task_id: &'a str,
    from_offset: Offsets,
    ansi: &'static str,
}

impl<'a> OutputParams<'a> {
    fn new(task_id: &'a str, delivered: Offsets) -> Self {
        Self {
            task_id,
            from_offset: delivered,
            ansi: "strip",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Offsets {
    pub stdout: u64,
    pub stderr: u64,
}

impl Offsets {
    fn accept(&mut self, stream: Stream, end: u64) -> bool {
        let current = match stream {
            Stream::Stdout => &mut self.stdout,
            Stream::Stderr => &mut self.stderr,
        };
        if end <= *current {
            return false;
        }
        *current = end;
        true
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Row {
    pub task_id: String,
    pub revision: u64,
    pub holder: Holder,
    /// An unattributed process may have neither transcript identifier.
    pub session: Option<String>,
    pub call_id: Option<String>,
    /// The description the call gave its command. A process no call
    /// started has none.
    pub title: Option<String>,
    /// The command line, with any secret in it already masked by AFT.
    /// Optional so that a row without one still shows its state.
    pub command: Option<String>,
    pub kind: String,
    /// Present only for a command sent to a build server; a command run on
    /// this computer has none.
    pub remote: Option<Remote>,
    pub state: String,
    pub started_at_ms: u64,
    pub ended_at_ms: Option<u64>,
    pub output_bytes: Offsets,
    pub exit: Option<Exit>,
    pub end_reason: Option<String>,
    /// Who stopped the command, when a person did: AFT's one value is
    /// `person`. Optional because only a row whose command a person stopped
    /// carries it, and AFT before Stop never sends it; `end_reason` still
    /// says how such a command ended (`killed`, or `lost` when AFT couldn't
    /// confirm it stopped).
    pub stopped_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Holder {
    /// `agent` for an Alfonso's own command, `worker` for one its delegated
    /// worker ran, `unattributed` for a process no agent started.
    pub kind: String,
    pub agent_id: Option<String>,
    /// Only a worker's command carries these: the worker's scope, and the
    /// id of its run, the same id Prefrontal gives the delegated work's
    /// execution.
    pub scope_ref: Option<String>,
    pub execution_id: Option<String>,
}

/// The build server a remote command was sent to.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Remote {
    pub job_id: String,
    /// The server's name. A job still waiting for a server may have none.
    pub host: Option<String>,
    pub phase: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Exit {
    pub code: Option<i64>,
    pub signal: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    Code(i64),
    Stopped,
    TimedOut,
    Unknown,
}

impl Row {
    pub fn running(&self) -> bool {
        self.state == "running"
    }

    /// Whether the command has not ended yet: running, or a build server's
    /// job still queued.
    pub fn in_progress(&self) -> bool {
        self.state != "ended"
    }

    /// Whether a person stopped the command, from this app's Stop, whatever
    /// its end then was.
    pub fn stopped_by_person(&self) -> bool {
        self.stopped_by.as_deref() == Some("person")
    }

    /// Whether a person's stop ended the command without AFT confirming that
    /// it stopped: AFT ends it as `lost`, and nothing more can be done to it.
    pub fn stop_unconfirmed(&self) -> bool {
        self.stopped_by_person()
            && self.state == "ended"
            && self.end_reason.as_deref() == Some("lost")
    }

    pub fn ending(&self) -> Option<Ending> {
        (self.state == "ended").then(|| {
            if let Some(code) = self.exit.as_ref().and_then(|exit| exit.code) {
                return Ending::Code(code);
            }
            match self.end_reason.as_deref() {
                Some("killed" | "cancelled" | "canceled" | "interrupted") => Ending::Stopped,
                Some("timed_out" | "timeout") => Ending::TimedOut,
                _ => Ending::Unknown,
            }
        })
    }

    /// The shell module (AFT) keeps the call key the agent runner sent with
    /// the tool call. For an OpenCode chat, the runner for third-party
    /// harnesses (Thalamus) makes that key `<message id>/<tool call id>`,
    /// while the chat names the same call by its tool call id alone, so a row
    /// matches either form within the call's own session and message.
    pub fn matches(&self, session: &str, message: &str, call_id: &str) -> bool {
        self.session.as_deref() == Some(session)
            && self
                .call_id
                .as_deref()
                .is_some_and(|key| names_call(key, message, call_id))
    }
}

/// Whether AFT's call key `key` names the tool call `call_id` of message
/// `message`: the bare call id, or `<message id>/<tool call id>` as the
/// runner for third-party harnesses sends it (see [`Row::matches`]).
pub fn names_call(key: &str, message: &str, call_id: &str) -> bool {
    key == call_id
        || key
            .split_once('/')
            .is_some_and(|(at, id)| at == message && id == call_id)
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WatchFrame {
    Resync {
        part: u64,
        #[serde(rename = "final")]
        final_part: bool,
        #[serde(deserialize_with = "decode_rows")]
        rows: Vec<Row>,
        cursor: Option<String>,
    },
    Upsert {
        #[serde(deserialize_with = "decode_row")]
        row: Option<Box<Row>>,
        cursor: String,
    },
    Remove {
        task_id: String,
        cursor: String,
    },
    Status {
        cursor: String,
    },
    /// Never on the wire: the app's own note that the watch could not be
    /// opened or broke off, in the words the person reads. The watch keeps
    /// trying again.
    #[serde(skip)]
    Unreachable {
        reason: String,
    },
    #[serde(other)]
    Other,
}

impl WatchFrame {
    fn cursor(&self) -> Option<&str> {
        match self {
            Self::Resync {
                cursor,
                final_part: true,
                ..
            } => cursor.as_deref(),
            Self::Upsert { cursor, .. } | Self::Remove { cursor, .. } | Self::Status { cursor } => {
                Some(cursor)
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stream {
    Stdout,
    Stderr,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OutputFrame {
    Start {
        task_id: String,
        ansi: String,
        truncated_before: Option<Offsets>,
    },
    Chunk {
        stream: Stream,
        offset: u64,
        end_offset: u64,
        text: String,
    },
    End {
        #[serde(deserialize_with = "decode_row")]
        row: Option<Box<Row>>,
    },
    /// A pseudo-terminal screen is not part of the command's printed text.
    Screen,
    #[serde(other)]
    Other,
}

fn row(value: Value) -> Option<Row> {
    let task = value
        .get("task_id")
        .and_then(Value::as_str)
        .map(str::to_owned);
    match serde_json::from_value(value) {
        Ok(row) => Some(row),
        Err(error) => {
            let task = task.as_deref().unwrap_or("unknown task");
            crate::log_line!("shells: skipped unreadable row for {task}: {error}");
            None
        }
    }
}

fn decode_rows<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Vec<Row>, D::Error> {
    Ok(Vec::<Value>::deserialize(input)?
        .into_iter()
        .filter_map(row)
        .collect())
}

fn decode_row<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<Box<Row>>, D::Error> {
    Ok(row(Value::deserialize(input)?).map(Box::new))
}

pub fn watch_frame(bytes: &[u8]) -> serde_json::Result<WatchFrame> {
    serde_json::from_slice(bytes)
}

pub fn output_frame(bytes: &[u8]) -> serde_json::Result<OutputFrame> {
    serde_json::from_slice(bytes)
}

#[derive(Serialize)]
struct StopParams<'a> {
    task_id: &'a str,
}

/// The parameters of `shells.stop` for the command whose task id is `task`.
pub fn stop_params(task: &str) -> Value {
    serde_json::to_value(StopParams { task_id: task }).expect("shell stop parameters encode")
}

/// How `shells.stop` says the stop went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stopped {
    /// AFT confirmed the command stopped.
    Stopped,
    /// The command had ended before the stop came; the row keeps its own
    /// end.
    AlreadyFinished,
    /// The stop is on its way but not confirmed yet: a build server hasn't
    /// confirmed its cancel, or an earlier kill hasn't settled. The watch
    /// shows the command's end when it comes.
    #[serde(rename = "stop_pending")]
    Pending,
    /// AFT signalled the command but couldn't confirm it stopped. It ends
    /// the command as `lost`; another stop could do nothing more.
    #[serde(rename = "stop_unconfirmed")]
    Unconfirmed,
    /// AFT holds no command by this id on this computer.
    NotFound,
}

/// `shells.stop`'s answer.
#[derive(Debug, Deserialize)]
pub struct StopAnswer {
    pub result: Stopped,
    /// The command's row as it stands after the stop, the same row the
    /// watch sends next. Defaults to none because `not_found` gives none; a
    /// row this app can't read is left out, as the watch leaves it out.
    #[serde(default, deserialize_with = "decode_row")]
    pub row: Option<Box<Row>>,
}

/// Decodes `shells.stop`'s answer from a success body. The management
/// route wraps a one-shot answer as `{"result": <answer>}`, and the answer
/// names its outcome in a `result` field of its own, so a `result` that is
/// an object is the wrapped answer, and one that is a word is the answer
/// itself, bare, as AFT's contract writes its samples.
pub fn stop_answer(body: &[u8]) -> serde_json::Result<StopAnswer> {
    let mut answer: Value = serde_json::from_slice(body)?;
    if let Some(inner) = answer.get_mut("result").filter(|inner| inner.is_object()) {
        answer = inner.take();
    }
    serde_json::from_value(answer)
}

/// Asks AFT to stop the command whose task id is `task`, once. Called only
/// when the person's hold on Stop has run its course through the input
/// gate; nothing sends it again on its own.
pub async fn stop(conn: Conn, task: String) -> Result<Vec<u8>, subc_client_rs::CallError> {
    conn.call(Op::ShellsStop, &stop_params(&task), super::call_options())
        .await
}

/// Only used to decode recorded one-shot replies; the dialog never lists shells.
#[cfg(test)]
#[derive(Deserialize)]
struct List {
    #[serde(deserialize_with = "decode_rows")]
    rows: Vec<Row>,
    /// Only returned when the request named agents that do not exist.
    #[serde(default)]
    unknown_agent_ids: Vec<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Target {
    Call {
        session: String,
        message: String,
        call_id: String,
    },
    Task(String),
}

impl Target {
    fn matches(&self, row: &Row) -> bool {
        match self {
            Self::Call {
                session,
                message,
                call_id,
            } => row.matches(session, message, call_id),
            Self::Task(task_id) => row.task_id == *task_id,
        }
    }
}

/// A subscription reports all of an agent's shells, but the dialog needs only one.
pub struct Selection {
    target: Target,
    row: Option<Row>,
    resync: Option<Resync>,
}

struct Resync {
    next: u64,
    row: Option<Row>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionChange {
    None,
    Found,
    Missing,
}

impl Selection {
    pub fn target(&self) -> &Target {
        &self.target
    }

    pub fn new(target: Target) -> Self {
        Self {
            target,
            row: None,
            resync: None,
        }
    }

    pub fn row(&self) -> Option<&Row> {
        self.row.as_ref()
    }

    pub fn apply(&mut self, frame: WatchFrame) -> SelectionChange {
        match frame {
            WatchFrame::Resync {
                part,
                final_part,
                rows,
                ..
            } => {
                if part == 0 {
                    self.resync = Some(Resync { next: 0, row: None });
                }
                let Some(sync) = &mut self.resync else {
                    return SelectionChange::None;
                };
                if sync.next != part {
                    self.resync = None;
                    return SelectionChange::None;
                }
                sync.next = part.saturating_add(1);
                if let Some(row) = rows.into_iter().find(|r| self.target.matches(r)) {
                    sync.row = Some(row);
                }
                if final_part {
                    let row = self.resync.take().and_then(|sync| sync.row);
                    if let Some(row) = row {
                        self.apply_row(row)
                    } else {
                        self.row = None;
                        SelectionChange::Missing
                    }
                } else {
                    SelectionChange::None
                }
            }
            WatchFrame::Upsert { row: Some(row), .. } => self.apply_row(*row),
            WatchFrame::Remove { task_id, .. }
                if self.row().is_some_and(|r| r.task_id == task_id) =>
            {
                self.row = None;
                SelectionChange::Missing
            }
            _ => SelectionChange::None,
        }
    }

    pub fn apply_row(&mut self, row: Row) -> SelectionChange {
        if !self.target.matches(&row)
            || self
                .row
                .as_ref()
                .is_some_and(|old| old.task_id == row.task_id && old.revision >= row.revision)
        {
            return SelectionChange::None;
        }
        self.row = Some(row);
        SelectionChange::Found
    }

    /// Picks the target's row from what one Alfonso's shared watch lists.
    /// Nothing changes before the watch first answers in full; after that,
    /// a list without the target says it is missing.
    pub fn follow(&mut self, listed: &Listed) -> SelectionChange {
        if !listed.answered() {
            return SelectionChange::None;
        }
        match listed.rows().iter().find(|row| self.target.matches(row)) {
            Some(row)
                if self.row.as_ref().is_some_and(|old| {
                    old.task_id == row.task_id && old.revision >= row.revision
                }) =>
            {
                SelectionChange::None
            }
            Some(row) => {
                self.row = Some(row.clone());
                SelectionChange::Found
            }
            None => {
                self.row = None;
                SelectionChange::Missing
            }
        }
    }
}

/// Every row one watch lists, as its frames leave them: the commands an
/// Alfonso (and, when asked, its workers) runs or ran, as long as AFT keeps
/// listing them. AFT drops a finished row on its own.
#[derive(Debug, Default)]
pub struct Listed {
    rows: Vec<Row>,
    answered: bool,
    resync: Option<(u64, Vec<Row>)>,
}

impl Listed {
    /// Only a complete snapshot can stand in for the new watch's first list.
    pub fn for_revisit(mut self) -> Option<Self> {
        self.resync = None;
        self.answered.then_some(self)
    }

    /// Whether a complete list has arrived. Before that, an empty list says
    /// nothing about whether anything runs.
    pub fn answered(&self) -> bool {
        self.answered
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Applies one frame. Returns whether the rows changed. A resync in
    /// parts replaces the list only once its final part arrives, and only
    /// when its parts came in order.
    pub fn apply(&mut self, frame: WatchFrame) -> bool {
        match frame {
            WatchFrame::Resync {
                part,
                final_part,
                rows,
                ..
            } => {
                if part == 0 {
                    self.resync = Some((0, Vec::new()));
                }
                let Some((next, held)) = &mut self.resync else {
                    return false;
                };
                if *next != part {
                    self.resync = None;
                    return false;
                }
                *next = part.saturating_add(1);
                held.extend(rows);
                if !final_part {
                    return false;
                }
                let rows = self.resync.take().map(|(_, rows)| rows).unwrap_or_default();
                let changed = !self.answered || self.rows != rows;
                self.rows = rows;
                self.answered = true;
                changed
            }
            WatchFrame::Upsert { row: Some(row), .. } => self.upsert(*row),
            WatchFrame::Remove { task_id, .. } => {
                let before = self.rows.len();
                self.rows.retain(|row| row.task_id != task_id);
                self.rows.len() != before
            }
            _ => false,
        }
    }

    /// Takes in `row` as the watch's upsert does: the row Stop's answer
    /// gives is the one the watch sends next, so the list need not wait for
    /// it. A row no newer than the one held changes nothing. Returns whether
    /// the rows changed.
    pub fn upsert(&mut self, row: Row) -> bool {
        match self.rows.iter_mut().find(|old| old.task_id == row.task_id) {
            Some(old) if old.revision >= row.revision => false,
            Some(old) => {
                *old = row;
                true
            }
            None => {
                self.rows.push(row);
                true
            }
        }
    }
}

/// The printed text and the independent byte positions it covers. Display
/// length cannot be used as a resume position: AFT removes escapes and masks
/// secrets without changing the raw byte addresses.
#[derive(Default)]
pub struct Printed {
    delivered: Offsets,
    text: String,
}

impl Printed {
    pub fn delivered(&self) -> Offsets {
        self.delivered
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn append(&mut self, stream: Stream, end: u64, text: &str) -> bool {
        if !self.delivered.accept(stream, end) || text.is_empty() {
            return false;
        }
        self.text.push_str(text);
        true
    }
}

/// Follow one agent's rows locally. A clean transport end is not a shell ending:
/// a new watch resumes from the last complete notice's cursor.
pub async fn watch(
    conn: Conn,
    agent: String,
    include_workers: bool,
    updates: UnboundedSender<WatchFrame>,
    wake: impl Fn(),
) {
    follow(
        &conn,
        Op::ShellsWatch,
        (None::<String>, false),
        |(cursor, _)| {
            serde_json::to_value(WatchParams {
                agent_ids: [&agent],
                include_workers: include_workers.then_some(true),
                cursor: cursor.as_deref(),
            })
            .expect("shell watch parameters encode")
        },
        watch_frame,
        |(cursor, _), frame| {
            if let Some(next) = frame.cursor() {
                *cursor = Some(next.to_owned());
            }
            frame.cursor().is_some()
        },
        // The pane that lists the rows says why it has none to show.
        |error| {
            Some(WatchFrame::Unreachable {
                reason: super::out_of_reach("aft", error),
            })
        },
        updates,
        wake,
    )
    .await;
}

/// Hold one output subscription until the dialog drops it or AFT finishes
/// the shell. A transport reopen continues each stream after its last chunk.
pub async fn output(
    conn: Conn,
    task: String,
    delivered: Offsets,
    updates: UnboundedSender<OutputFrame>,
    wake: impl Fn(),
) {
    follow(
        &conn,
        Op::ShellsOutput,
        (delivered, false),
        |(offsets, _)| {
            serde_json::to_value(OutputParams::new(&task, *offsets))
                .expect("shell output parameters encode")
        },
        output_frame,
        advance_output,
        // The open call already says what it knows of the command.
        |_| None,
        updates,
        wake,
    )
    .await;
}

fn advance_output((offsets, terminal): &mut (Offsets, bool), frame: &OutputFrame) -> bool {
    match frame {
        OutputFrame::Chunk {
            stream, end_offset, ..
        } => offsets.accept(*stream, *end_offset),
        OutputFrame::End { .. } => {
            *terminal = true;
            true
        }
        _ => false,
    }
}

/// Holds `op` open until the receiver is dropped, opening it again after a
/// clean end or a failure. A failure to open or keep the subscription is
/// also sent on as the frame `unreachable` makes of it, when it makes one.
#[allow(clippy::too_many_arguments)]
async fn follow<T, S>(
    conn: &Conn,
    op: Op,
    mut progress: (S, bool),
    params: impl Fn(&(S, bool)) -> Value,
    decode: fn(&[u8]) -> serde_json::Result<T>,
    advance: impl Fn(&mut (S, bool), &T) -> bool,
    unreachable: impl Fn(&subc_client_rs::CallError) -> Option<T>,
    updates: UnboundedSender<T>,
    wake: impl Fn(),
) {
    let mut failures = 0u32;
    let mut last_refusal = None;
    loop {
        let body = params(&progress);
        let opened = tokio::select! {
            () = updates.closed() => return,
            opened = conn.watch(op, &body, subc_client_rs::SubscribeOptions::default()) => opened,
        };
        let failed = |error: subc_client_rs::CallError| (error.to_string(), unreachable(&error));
        let stopped = match opened {
            Err(error) => Err(failed(error)),
            Ok(mut subscription) => loop {
                let bytes = tokio::select! {
                    () = updates.closed() => return,
                    bytes = subscription.next() => bytes,
                };
                let Some(bytes) = bytes else {
                    break tokio::select! {
                        () = updates.closed() => return,
                        result = subscription.ended() => result.map_err(failed),
                    };
                };
                let frame = match decode(&bytes) {
                    Ok(frame) => frame,
                    Err(error) => break Err((error.to_string(), None)),
                };
                if advance(&mut progress, &frame) {
                    failures = 0;
                }
                if updates.send(frame).is_err() {
                    return;
                }
                wake();
            },
        };
        let wait = match stopped {
            Ok(()) => REOPEN_AFTER,
            Err((reason, note)) => {
                if last_refusal.as_ref() != Some(&reason) {
                    crate::log_line!("{}: {reason}", op.name());
                    last_refusal = Some(reason);
                }
                if let Some(note) = note {
                    if updates.send(note).is_err() {
                        return;
                    }
                    wake();
                }
                failures = failures.saturating_add(1);
                retry_wait(failures)
            }
        };
        if progress.1 {
            return;
        }
        tokio::select! {
            () = updates.closed() => return,
            () = tokio::time::sleep(wait) => {}
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod stop_tests;
