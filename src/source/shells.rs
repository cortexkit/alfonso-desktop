//! Each Alfonso's commands, from AFT's shell watch: one watch per Alfonso,
//! covering its workers too, held while a Shells pane shows that Alfonso
//! or an open call dialog follows one of its commands, and let go once
//! neither does. The pane lists the rows; the call dialog picks its own
//! command's row from the same list, so the two never open a second watch
//! for one Alfonso.
//!
//! AFT's shell watch is offered only on the computer AFT runs on, so an
//! Alfonso read from a paired computer gets none.
//!
//! The person's Stop on a command is sent from here too, once its hold has
//! run its course through the input gate, and its answer is kept with the
//! lists until the command's row shows how it ended.

use std::collections::HashMap;

use alfonso_core::panes::revisit::Revisit;
use alfonso_core::panes::shells::{self as rules, Stops};
use alfonso_core::wire::shells::{self, Listed, WatchFrame};
use subc_client_rs::CallError;
use tokio::sync::mpsc::{self, UnboundedReceiver, error::TryRecvError};

use crate::dialog::Dialog;
use crate::shown::Shown;
use crate::state::{App, WindowId, add_new};

/// The watches held, by Alfonso id.
#[derive(Default)]
pub(crate) struct Held {
    by_agent: HashMap<String, Followed>,
    parked: Revisit<String, Listed>,
    /// The person's stops, by command, until each command's row shows how
    /// it ended.
    stops: Stops,
    /// Tests record each watch the store would open, and play its frames
    /// back through the sender.
    #[cfg(test)]
    pub(crate) recorded: Option<Vec<(String, mpsc::UnboundedSender<WatchFrame>)>>,
    /// Tests record each stop sent and answer it from a recorded reply,
    /// or leave it unanswered.
    #[cfg(test)]
    pub(crate) stop_calls: Option<StopCalls>,
}

/// The stops a test window sent, as the parameters each went with, and the
/// reply each gets, by task id: none leaves the stop unanswered.
#[cfg(test)]
pub(crate) struct StopCalls {
    pub(crate) sent: Vec<serde_json::Value>,
    pub(crate) reply: StopReply,
}

#[cfg(test)]
pub(crate) type StopReply = Box<dyn FnMut(&str) -> Option<Result<Vec<u8>, CallError>>>;

/// One Alfonso's watch and what it lists.
#[derive(Default)]
pub(crate) struct Followed {
    listed: Listed,
    previous: Option<Listed>,
    /// Why the watch can't be held now, in the words the person reads,
    /// until it lists again.
    unreachable: Option<String>,
    watch: Option<UnboundedReceiver<WatchFrame>>,
}

impl Followed {
    pub(crate) fn listed(&self) -> &Listed {
        &self.listed
    }

    pub(crate) fn unreachable(&self) -> Option<&str> {
        self.unreachable.as_deref()
    }

    /// Applies one frame. Returns whether what a reader draws changed.
    fn apply(&mut self, frame: WatchFrame) -> bool {
        if let WatchFrame::Unreachable { reason } = frame {
            if self.unreachable.as_ref() == Some(&reason) {
                return false;
            }
            self.unreachable = Some(reason);
            return true;
        }
        // Any frame from AFT says the watch is held again.
        let reached = self.unreachable.take().is_some();
        let changed = self.listed.apply(frame);
        if self.listed.answered() {
            self.previous = None;
        }
        changed || reached
    }
}

impl Held {
    /// What the watch for `agent` holds, while one is held.
    pub(crate) fn of(&self, agent: &str) -> Option<&Followed> {
        self.by_agent.get(agent)
    }

    /// The pane can draw the old list, but call dialogs only use the live list
    /// so they never start following a command from a stale row.
    pub(crate) fn for_pane(&self, agent: &str) -> (Option<&Listed>, Option<&str>) {
        if let Some(active) = self.of(agent) {
            let listed = active.previous.as_ref().unwrap_or(&active.listed);
            return (Some(listed), active.unreachable());
        }
        (self.parked.get(agent), None)
    }

    fn start(&mut self, agent: String, watch: UnboundedReceiver<WatchFrame>) {
        let previous = self.parked.take(&agent);
        self.by_agent.insert(
            agent,
            Followed {
                previous,
                watch: Some(watch),
                ..Followed::default()
            },
        );
    }

    pub(crate) fn stops(&self) -> &Stops {
        &self.stops
    }

    /// Holds a stop as if `answer` had come for it, for a picture drawn from
    /// recorded rows: nothing is sent.
    pub(crate) fn hold_recorded_stop(
        &mut self,
        agent: &str,
        task: &str,
        answer: Option<Result<shells::StopAnswer, String>>,
    ) {
        self.stops.begin(task);
        if let Some(answer) = answer {
            self.answered(agent, task, answer);
        }
    }

    /// Keeps the answer to the stop of `task`, and takes the row it gives
    /// into `agent`'s list.
    fn answered(&mut self, agent: &str, task: &str, answer: Result<shells::StopAnswer, String>) {
        if let Some(row) = self.stops.answer(task, answer)
            && let Some(followed) = self.by_agent.get_mut(agent)
        {
            followed.listed.upsert(row);
        }
    }

    /// Holds `frames` as `agent`'s list with no watch behind it, for a
    /// picture drawn from recorded rows: a window drawn with no screen
    /// sends nothing.
    pub(crate) fn hold_recorded(
        &mut self,
        agent: &str,
        frames: impl IntoIterator<Item = WatchFrame>,
    ) {
        let followed = self.by_agent.entry(agent.to_owned()).or_default();
        for frame in frames {
            followed.apply(frame);
        }
    }
}

/// The Alfonsos whose commands are wanted: each one a Shells pane shows in
/// any window, then each one whose command an open call dialog follows,
/// leaving out any read from another computer.
fn wanted(s: &App) -> Vec<String> {
    let mut agents = s.shells_in_sight();
    add_new(&mut agents, s.in_sight(|window| following(s, window)));
    agents.retain(|agent| !s.data.elsewhere(agent));
    agents
}

/// The Alfonso whose command the call dialog open in `window` follows.
fn following(s: &App, window: WindowId) -> Option<String> {
    let Some(Dialog::Call(opened)) = Shown::peek(&s.windows.get(window).dialog) else {
        return None;
    };
    opened.reads.shell.as_ref()?.follows().map(str::to_owned)
}

/// Opens the watches newly wanted, lets go of the others, and applies what
/// arrived. Returns whether what a reader draws changed.
pub(crate) fn poll(s: &mut App) -> bool {
    let wanted = wanted(s);
    let held = Shown::quiet(&mut s.data.shells);
    for agent in &wanted {
        if held.by_agent.contains_key(agent) {
            continue;
        }
        #[cfg(test)]
        if let Some(recorded) = &mut held.recorded {
            let (send, receive) = mpsc::unbounded_channel();
            recorded.push((agent.clone(), send));
            held.start(agent.clone(), receive);
            continue;
        }
        let Some((live, conn)) = Shown::peek(&s.live)
            .as_ref()
            .and_then(|live| Some((live, live.here_conn()?)))
        else {
            continue;
        };
        let (send, receive) = mpsc::unbounded_channel();
        let wake = live.poll_waker();
        live.launch(shells::watch(conn, agent.clone(), true, send, move || {
            wake()
        }));
        held.start(agent.clone(), receive);
    }
    // Drop the receivers to stop their watches, after a returning pane has
    // reclaimed its snapshot from the slot shared by panes out of sight.
    for (agent, old) in held.by_agent.extract_if(|agent, _| !wanted.contains(agent)) {
        if let Some(list) = old.listed.for_revisit().or(old.previous) {
            held.parked.save(agent, list);
        }
    }
    let mut changed = false;
    Shown::apply(&mut s.data.shells, |held| {
        let mut ended = Vec::new();
        for (agent, followed) in &mut held.by_agent {
            while let Some(watch) = &mut followed.watch {
                match watch.try_recv() {
                    Ok(frame) => changed |= followed.apply(frame),
                    Err(TryRecvError::Empty) => break,
                    // The connection that ran the watch is gone. The next
                    // poll opens it again, from a fresh list.
                    Err(TryRecvError::Disconnected) => {
                        ended.push(agent.clone());
                        break;
                    }
                }
            }
        }
        for agent in ended {
            changed |= held
                .by_agent
                .remove(&agent)
                .is_some_and(|followed| followed.listed.answered() || followed.previous.is_some());
        }
        // A command whose row has ended says how itself: the stop the
        // person asked for is done with.
        let Held {
            by_agent, stops, ..
        } = held;
        changed |= stops.settle(|task| {
            by_agent.values().any(|followed| {
                followed
                    .listed
                    .rows()
                    .iter()
                    .any(|row| row.task_id == task && !row.in_progress())
            })
        });
        changed
    });
    changed
}

/// Sends the person's stop of `task`, a command in `agent`'s list, once:
/// its hold ran its course and the input gate let it through. Nothing sends
/// it again; the answer, or why there is none, shows on the command's row.
pub(crate) fn stop(s: &mut App, agent: &str, task: &str) {
    Shown::apply(&mut s.data.shells, |held| {
        held.stops.begin(task);
        true
    });
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.data.shells).stop_calls {
        calls.sent.push(shells::stop_params(task));
        if let Some(reply) = (calls.reply)(task) {
            stopped(&mut s.data, agent, task, reply);
        }
        return;
    }
    let Some((live, conn)) = Shown::peek(&s.live)
        .as_ref()
        .and_then(|live| Some((live, live.here_conn()?)))
    else {
        let reply = Err(alfonso_core::wire::no_link());
        stopped(&mut s.data, agent, task, reply);
        return;
    };
    let out = live.out.clone();
    let (agent, task) = (agent.to_owned(), task.to_owned());
    live.launch(async move {
        let reply = shells::stop(conn, task.clone()).await;
        out.change(move |data| stopped(data, &agent, &task, reply));
    });
}

/// AFT's reply to the stop of `task`, or why there is none, taken in.
fn stopped(
    data: &mut crate::source::Data,
    agent: &str,
    task: &str,
    reply: Result<Vec<u8>, CallError>,
) {
    let module = rules::module_name(&data.module_names);
    let answer = rules::stop_outcome(reply, &module);
    Shown::apply(&mut data.shells, |held| {
        held.answered(agent, task, answer);
        true
    });
}
