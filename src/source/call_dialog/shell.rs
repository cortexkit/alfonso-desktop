//! The open call's output stream is held here, tied to the open call. Its
//! row comes from the Alfonso's shared command list
//! ([`crate::source::shells`]), which this asks for while it follows the
//! command.

use alfonso_core::{
    panes::{call_dialog as rules, call_view::aft},
    step_log::ExactRead,
    wire::{
        shells::{
            self, Ending, Offsets, OutputFrame, Printed, Row, Selection, SelectionChange, Target,
            WatchFrame,
        },
        tool_display,
        transcript::{Key, Part},
    },
};
use tokio::sync::mpsc::{self, UnboundedReceiver, error::TryRecvError};

use super::Reaching;
use crate::source::shells::Held;

pub(super) fn target(
    session: &str,
    id: &rules::CallId,
    part: &Part,
    read: Option<&ExactRead>,
) -> Option<Target> {
    let Part::Tool { tool, call_id, .. } = part else {
        return None;
    };
    if aft::is_bash(tool) {
        return Some(Target::Call {
            session: session.into(),
            message: id.message.clone(),
            call_id: call_id.as_deref()?.into(),
        });
    }
    if !aft::is_shell_task_tool(tool)
        || rules::outcome(part).is_some_and(|outcome| !outcome.running)
    {
        return None;
    }
    let input = rules::raw(id, part, read)?.input;
    aft::shell_task_id(&input).map(Target::Task)
}

/// Whether the open call follows a shell row, from what the dialog holds of
/// it: `None` when it follows none, else the task AFT handed a bash call to
/// when it moved to the background, if it did. A bash call follows the row
/// of its command unless AFT's record already says how the command ended,
/// whatever result the runner gave the call: the row, while AFT lists it,
/// says how the command went. A record that says the command was killed
/// still leaves the row to tell whether the person stopped it. A call that
/// waits on or checks a background command follows that command until it
/// has its own result.
pub(super) fn plan<'a>(
    chat: &Key,
    id: &rules::CallId,
    part: &'a Part,
    reads: &'a super::Reads,
) -> Option<Option<&'a str>> {
    let Part::Tool { tool, .. } = part else {
        return None;
    };
    let bash = aft::is_bash(tool);
    if !bash && !aft::is_shell_task_tool(tool) {
        return None;
    }
    let text = rules::result_text(id, part, reads.exact.as_ref());
    let record =
        tool_display::Call::of(part).and_then(|call| reads.display.record(chat, &call.key));
    let launch = bash
        .then(|| aft::background_task(record.and_then(|r| r.record.as_ref()), text))
        .flatten();
    let ended = record
        .and_then(|r| r.completion.as_ref())
        .is_some_and(|value| {
            (launch.is_none() || aft::is_background_completion(value))
                && !aft::row_tells_the_end(value)
        });
    let answered = !bash && text.is_some();
    (!ended && !answered).then_some(launch)
}

/// What a call that follows a shell row starts following: the task AFT
/// handed it to, else the row of its own command. A call that waits on or
/// checks a command names it in its input, which is read whole first.
pub(super) fn begin(
    chat: &Key,
    id: &rules::CallId,
    part: &Part,
    read: Option<&ExactRead>,
    launch: Option<&str>,
) -> Option<Following> {
    let bash = matches!(part, Part::Tool { tool, .. } if aft::is_bash(tool));
    let target = match launch {
        Some(task) => Target::Task(task.into()),
        None if !bash && matches!(read, Some(ExactRead::Reading)) => return None,
        None => target(&chat.1, id, part, read)?,
    };
    Some(Following::new(target))
}

pub(crate) struct Following {
    selection: Selection,
    page: bool,
    printed: Printed,
    task: Option<String>,
    /// The Alfonso whose shared command list the row is picked from, while
    /// the call still follows its command.
    follows: Option<String>,
    output: Option<Output>,
    missing_logged: bool,
    refreshed: bool,
    /// Whether the command list has told whether AFT keeps a row for the
    /// call: it listed the row or answered without it, or it can't be
    /// asked from this computer. Until then the call's state is not shown
    /// from what the runner says of it.
    answered: bool,
    /// Whether the row was seen running while the dialog followed it, so
    /// its end may have come after the call's stored result was read.
    saw_running: bool,
}

/// The stream of what the followed command prints, and how much of it has
/// arrived, for the lines the log keeps of it: the first frame, then how
/// the stream ended and how many frames it brought.
struct Output {
    frames: UnboundedReceiver<OutputFrame>,
    task: String,
    received: usize,
    /// Whether how the stream ended is already logged: AFT ended the
    /// output, or the stream closed. Otherwise letting go of it logs that.
    ended: bool,
}

impl Drop for Output {
    fn drop(&mut self) {
        if !self.ended {
            alfonso_core::log_line!(
                "call output: stopped reading the output of {} after {} frames",
                self.task,
                self.received
            );
        }
    }
}

/// How a command stands, in the words of the log.
fn standing(row: &Row) -> String {
    match row.ending() {
        Some(Ending::Code(code)) => format!("ended with exit {code}"),
        Some(Ending::Stopped) => "was stopped".into(),
        Some(Ending::TimedOut) => "timed out".into(),
        Some(Ending::Unknown) => "ended".into(),
        None => format!("is {}", row.state),
    }
}

impl Following {
    pub(crate) fn new(target: Target) -> Self {
        Self {
            selection: Selection::new(target),
            page: false,
            printed: Printed::default(),
            task: None,
            follows: None,
            output: None,
            missing_logged: false,
            refreshed: false,
            answered: false,
            saw_running: false,
        }
    }

    pub(super) fn for_page(target: Target) -> Self {
        let mut following = Self::new(target);
        following.page = true;
        following
    }

    pub(super) fn page_target(&self) -> Option<&Target> {
        self.page.then(|| self.selection.target())
    }

    /// The Alfonso whose command list the open call wants held.
    pub(crate) fn follows(&self) -> Option<&str> {
        self.follows.as_deref()
    }

    /// Follows the row in `agent`'s command list, for a picture whose
    /// window polls nothing: a live dialog follows it once its poll finds
    /// the Alfonso on this computer.
    pub(crate) fn follow_for_picture(&mut self, agent: &str) {
        self.follows = Some(agent.to_owned());
    }

    pub(super) fn pause(&mut self) {
        self.follows = None;
        self.output = None;
    }

    pub(super) fn view(&self) -> Option<aft::LiveShell<'_>> {
        Some(aft::LiveShell {
            row: self.selection.row()?,
            text: self.printed.text(),
        })
    }

    /// The row, or that it is still awaited; `None` once the command list
    /// has answered without it.
    pub(super) fn row(&self) -> Option<aft::ShellRow<'_>> {
        match self.view() {
            Some(shell) => Some(aft::ShellRow::Held(shell)),
            None => (!self.answered).then_some(aft::ShellRow::Awaited),
        }
    }

    /// Whether the call's stored result is due to be read again now that
    /// its command has ended. A call that already holds its own result
    /// (`has_result`) needs it only when the dialog saw the command running.
    pub(super) fn refresh_due(&self, has_result: bool) -> bool {
        !self.refreshed
            && (!has_result || self.saw_running)
            && self
                .selection
                .row()
                .is_some_and(|row| row.ending().is_some())
    }

    pub(super) fn mark_refresh(&mut self) {
        self.refreshed = true;
    }

    pub(super) fn stop_ended_watch(&mut self) {
        if self
            .selection
            .row()
            .is_some_and(|row| row.ending().is_some())
        {
            self.unfollow();
        }
    }

    pub(super) fn finish_refresh(&mut self) {
        if self.refreshed {
            // Nothing else on the row can change the stored answer we just
            // read. The output stream can still finish draining on its own.
            self.unfollow();
        }
    }

    /// Stops asking for the command list once the command has ended.
    fn unfollow(&mut self) {
        if self.follows.take().is_some()
            && let Some(row) = self.selection.row()
        {
            alfonso_core::log_line!(
                "call output: stopped following {}: the command {}",
                row.task_id,
                standing(row)
            );
        }
    }

    fn missing(&mut self, reason: &str) {
        if !self.missing_logged {
            self.missing_logged = true;
            alfonso_core::log_line!("call output: {reason}");
        }
    }

    /// Applies one watch frame to the open call's row directly, as a
    /// recorded scene, which follows no shared list, does.
    pub(crate) fn watch_frame(&mut self, frame: WatchFrame) -> bool {
        let held = self.selection.row().is_some();
        let change = self.selection.apply(frame);
        self.selection_changed(held, change)
    }

    /// Acts on a change to the open call's row. `held` says whether the
    /// call held a row before it.
    fn selection_changed(&mut self, held: bool, change: SelectionChange) -> bool {
        match change {
            SelectionChange::None => false,
            SelectionChange::Found => {
                self.answered = true;
                self.saw_running |= self.selection.row().is_some_and(Row::running);
                self.select_task();
                true
            }
            SelectionChange::Missing => {
                let answered = self.answer();
                self.output = None;
                self.missing("no local shell matched the open call");
                held || answered
            }
        }
    }

    /// Notes that whether AFT keeps a row for the call is now known, or
    /// can't be. Returns whether that changes what the call shows.
    fn answer(&mut self) -> bool {
        !std::mem::replace(&mut self.answered, true)
    }

    fn select_task(&mut self) {
        if let Some(row) = self.selection.row()
            && self.task.as_deref() != Some(&row.task_id)
        {
            alfonso_core::log_line!(
                "call output: found {} for the open call; the command {}",
                row.task_id,
                standing(row)
            );
            self.output = None;
            self.printed = Printed::default();
            self.task = Some(row.task_id.clone());
        }
    }

    pub(crate) fn output_frame(&mut self, frame: OutputFrame) -> bool {
        match frame {
            OutputFrame::Chunk {
                stream,
                end_offset,
                text,
                ..
            } => self.printed.append(stream, end_offset, &text),
            OutputFrame::End { row: Some(row) } if self.task.as_deref() == Some(&row.task_id) => {
                self.selection.apply_row(*row) == SelectionChange::Found
            }
            _ => false,
        }
    }

    /// Follows the open call's command: picks its row from `shells`, the
    /// command list of the Alfonso `agent`, asking for that list while the
    /// command may still change, and streams its output while it runs.
    /// `here` says whether the call's chat and Alfonso are read from this
    /// computer, the only one whose shells AFT lists.
    pub(super) fn poll(
        &mut self,
        shells: &Held,
        local: &Reaching<'_>,
        agent: Option<&str>,
        here: bool,
        #[cfg(test)] recorded: Option<&mut Vec<super::Recorded>>,
    ) -> bool {
        let mut changed = false;
        if self.follows.is_none()
            && !self.refreshed
            && self
                .selection
                .row()
                .is_none_or(|row| row.ending().is_none())
        {
            match agent {
                Some(agent) if here => self.follows = Some(agent.to_owned()),
                Some(_) => {
                    changed |= self.answer();
                    self.missing("the open call's shell is not reachable on this computer");
                }
                None => {
                    changed |= self.answer();
                    self.missing("the open call does not name a known agent");
                }
            }
        }
        if let Some(followed) = self.follows.as_deref().and_then(|agent| shells.of(agent)) {
            // A list that can't be had says nothing of the row; the call
            // shows what its runner says until the list answers.
            if followed.unreachable().is_some() {
                changed |= self.answer();
            }
            let held = self.selection.row().is_some();
            let change = self.selection.follow(followed.listed());
            changed |= self.selection_changed(held, change);
        }
        if self.output.is_none()
            && let Some(row) = self.selection.row().filter(|row| row.running())
        {
            self.output = output(
                local,
                &row.task_id,
                self.printed.delivered(),
                #[cfg(test)]
                recorded,
            )
            .map(|frames| Output {
                frames,
                task: row.task_id.clone(),
                received: 0,
                ended: false,
            });
        }
        while let Some(frame) = self.next_frame() {
            changed |= self.output_frame(frame);
        }
        // A stream AFT has ended brings nothing more: let go of it once
        // its command no longer runs.
        if self.output.as_ref().is_some_and(|output| output.ended)
            && self.selection.row().is_none_or(|row| !row.running())
        {
            self.output = None;
        }
        changed
    }

    /// The next frame the output stream holds, noting in the log its
    /// first frame and how the stream ended.
    fn next_frame(&mut self) -> Option<OutputFrame> {
        let output = self.output.as_mut()?;
        match output.frames.try_recv() {
            Ok(frame) => {
                output.received += 1;
                if output.received == 1 {
                    alfonso_core::log_line!("call output: first output frame for {}", output.task);
                }
                if let OutputFrame::End { row } = &frame {
                    output.ended = true;
                    alfonso_core::log_line!(
                        "call output: aft ended the output of {} after {} frames; the command {}",
                        output.task,
                        output.received,
                        row.as_deref()
                            .map_or_else(|| "was not named".into(), standing)
                    );
                }
                Some(frame)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                if !output.ended {
                    output.ended = true;
                    alfonso_core::log_line!(
                        "call output: the output stream of {} closed after {} frames before aft ended it",
                        output.task,
                        output.received
                    );
                }
                None
            }
        }
    }
}

fn output(
    local: &Reaching<'_>,
    task: &str,
    delivered: Offsets,
    #[cfg(test)] recorded: Option<&mut Vec<super::Recorded>>,
) -> Option<UnboundedReceiver<OutputFrame>> {
    #[cfg(test)]
    if let Some(recorded) = recorded {
        let (send, receive) = mpsc::unbounded_channel();
        recorded.push(super::Recorded::ShellOutput(task.into(), delivered, send));
        return Some(receive);
    }
    let (live, conn) = local.as_ref()?;
    let (send, receive) = mpsc::unbounded_channel();
    let wake = live.poll_waker();
    live.launch(shells::output(
        conn.clone(),
        task.into(),
        delivered,
        send,
        move || wake(),
    ));
    Some(receive)
}

#[cfg(test)]
mod plan_tests {
    use alfonso_core::wire::tool_display::Read;
    use serde_json::{Value, json};

    use super::*;

    /// Whether a finished bash call whose AFT record ended its command with
    /// `completion` follows its command's row.
    fn follows(completion: Value) -> bool {
        let chat: Key = ("opencode2".into(), "ses_plan".into());
        let part: Part = serde_json::from_value(json!({
            "type": "tool", "tool": "bash", "callId": "toolu_plan", "callKey": "ck_plan",
            "schemaPin": "pin_plan", "input": {"command": "sleep 90"},
            "status": "error", "arguments": {"command": "sleep 90"}
        }))
        .unwrap();
        let mut reads = super::super::Reads::default();
        let records = json!({"result": {"calls": {"ck_plan": {
            "detail": false, "record": {"command": "sleep 90"}, "completion": completion
        }}, "loadingWindowMs": 5000}});
        reads.display.land_bytes(
            &Read::Records(chat.clone(), vec!["ck_plan".into()]),
            Ok(&serde_json::to_vec(&records).unwrap()),
        );
        assert!(
            tool_display::Call::of(&part)
                .and_then(|call| reads.display.record(&chat, &call.key))
                .is_some(),
            "the call's record is held"
        );
        let id = rules::CallId {
            message: "msg_plan".into(),
            part: 0,
        };
        plan(&chat, &id, &part, &reads).is_some()
    }

    /// A command AFT's record calls killed may be one the person stopped,
    /// which only its row says: the call follows the row while AFT lists
    /// it. Any other ending is the record's to tell.
    #[test]
    fn a_killed_command_follows_its_row_and_other_endings_their_record() {
        assert!(follows(json!({"reason": "killed"})));
        assert!(follows(json!({"endReason": "killed", "exitCode": 137})));
        assert!(!follows(json!({"reason": "exited", "exitCode": 0})));
    }
}
