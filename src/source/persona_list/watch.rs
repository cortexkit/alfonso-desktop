//! Runs `persona.list_watch` on this computer's connection, one watch for
//! all windows, while something in sight shows or edits a person's own
//! private personas: Catalog's All or Personas pages, a private persona's
//! card on the side, an open persona editor on this computer, an open
//! deletion confirmation for one of its versions, or an open hire form or
//! Fonso's details that offers one (`in_sight` below). A page
//! a quick session covers is not in sight (`App::panes_in_sight`).
//!
//! The watch is additive. Page-open, post-write, installed-package and
//! after-refusal reads of `persona.list` keep going as they did, so a list
//! from the watch only adds currency between them, and on an older Agent
//! Coordination (`unknown_method`) nothing changes at all: the watch stops
//! until a new link, logs one line, and shows no error.
//!
//! Watch tasks never touch `Shown` cells. They push their frames into a plain
//! queue on `Held`, which the window's poll drains: only a list that differs
//! from what pages show is written, so an equal frame or a stream event
//! rebuilds nothing.

use alfonso_core::panes::catalog::{Chip, Pick};
use alfonso_core::panes::persona_authoring::ListChange;
use alfonso_core::wire::conn::watch_persona_list;
use alfonso_core::wire::persona_authoring::private::{PersonaList, list_params, list_reply};
use alfonso_core::wire::{Op, SnapshotEvent, call_options};
#[cfg(test)]
use alfonso_core::wire::{persona_authoring::private::decode_list_snapshot, read_snapshot};
use tokio::task::JoinHandle;

use super::{Held, Reading};
use crate::shown::Shown;
use crate::state::App;
use crate::views::Component;

const OP: Op = Op::CorePersonaListWatch;

pub(super) struct WatchRun {
    generation: u64,
    visit: u64,
    /// `None` for a test's stand-in connection, which has no task to spawn.
    handle: Option<JoinHandle<()>>,
}

pub(super) enum Pending {
    Event(SnapshotEvent<PersonaList>),
    HintRead {
        ticket: u64,
        digest: String,
        result: Result<PersonaList, String>,
    },
}

impl Held {
    /// Stops the watch task and any hint read of this run, forgetting their
    /// queued arrivals. The list held is left as it was, and `unsupported`
    /// stays set if the module said it lacks the watch.
    pub(super) fn stop_watch(&mut self) {
        self.watch_visit += 1;
        if let Some(run) = self.watch_run.take()
            && let Some(handle) = run.handle
        {
            handle.abort();
        }
        self.abort_hint();
        self.watch_pending.clear();
        self.watch.watch_stopped();
    }

    pub(super) fn abort_hint(&mut self) {
        if let Some(task) = self.hint_task.take() {
            task.abort();
        }
    }
}

/// Whether a window in sight shows this computer's private personas from
/// `persona.list`, or edits them through an editor or deletion confirmation.
fn in_sight(s: &App) -> bool {
    if crate::dialog::persona_save::source::watch_lists_wanted(s) || super::offered_in_a_dialog(s) {
        return true;
    }
    for window in s.windows.ids() {
        let own = &s.windows.get(window).panes.catalog;
        if !matches!(own.chip, Chip::All | Chip::Personas) {
            continue;
        }
        let panes = s.panes_in_sight(window);
        let list_shown = panes
            .iter()
            .any(|(_, component)| *component == Component::Catalog);
        let side_shown = panes
            .iter()
            .any(|(_, component)| *component == Component::Package)
            && matches!(own.pick, Some(Pick::Private(_)));
        if list_shown || side_shown {
            return true;
        }
    }
    false
}

/// Starts, stops and drains the watch as the windows' sight and this
/// computer's link stand now. True when a delivered list changed what is held.
pub(super) fn poll(s: &mut App, connected: bool) -> bool {
    // Drain first, so an event in the queue that stops the watch (`WatchNotOffered`,
    // sent when the module doesn't offer `persona.list_watch`) takes effect before
    // start/stop below.
    let changed = drain(s);
    let sight = in_sight(s);
    let generation = Shown::peek(&s.data.persona_list).generation;
    let wants = {
        let held = Shown::peek(&s.data.persona_list);
        held.watch.wants(sight, connected && !held.down)
    };
    let can_live = s
        .live
        .as_ref()
        .is_some_and(|live| live.here_conn().is_some());
    #[cfg(test)]
    let stand_in = !can_live && Shown::peek(&s.data.persona_list).calls.is_some();
    #[cfg(not(test))]
    let stand_in = false;
    let active = wants && (can_live || stand_in);

    let finished_or_unwanted = {
        let held = Shown::peek(&s.data.persona_list);
        held.watch_run.as_ref().is_some_and(|run| {
            !active
                || run.generation != generation
                || run.handle.as_ref().is_some_and(JoinHandle::is_finished)
        })
    };
    if finished_or_unwanted {
        Shown::quiet(&mut s.data.persona_list).stop_watch();
    } else if !active {
        Shown::quiet(&mut s.data.persona_list).abort_hint();
    }

    let should_start = active && Shown::peek(&s.data.persona_list).watch_run.is_none();
    if should_start {
        let visit = {
            let held = Shown::quiet(&mut s.data.persona_list);
            held.watch_visit += 1;
            held.watch_visit
        };
        if can_live {
            let live = s.live.as_ref().expect("can_live");
            let Some(conn) = live.here_conn() else {
                return false;
            };
            let runtime = live.runtime.handle().clone();
            let out = live.out.clone();
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<SnapshotEvent<PersonaList>>();
            let handle = runtime.spawn(async move {
                let forward = async move {
                    while let Some(event) = rx.recv().await {
                        let sent = out.change(move |data| {
                            Shown::quiet(&mut data.persona_list)
                                .watch_pending
                                .push_back((generation, visit, Pending::Event(event)));
                        });
                        if !sent {
                            break;
                        }
                    }
                };
                tokio::join!(watch_persona_list(conn, tx), forward);
            });
            Shown::quiet(&mut s.data.persona_list).watch_run = Some(WatchRun {
                generation,
                visit,
                handle: Some(handle),
            });
        } else {
            Shown::quiet(&mut s.data.persona_list).watch_run = Some(WatchRun {
                generation,
                visit,
                handle: None,
            });
        }
    }

    changed
}

/// Applies queued watch frames and hint answers in arrival order, also those
/// a test's hint read appends while the drain is under way.
fn drain(s: &mut App) -> bool {
    let mut changed = false;
    loop {
        let next: Option<(Pending, u64)> = {
            let held = Shown::quiet(&mut s.data.persona_list);
            match held.watch_pending.pop_front() {
                None => None,
                Some((item_gen, visit, item))
                    if item_gen == held.generation
                        && !held.down
                        && held.watch_run.as_ref().is_some_and(|r| r.visit == visit) =>
                {
                    Some((item, visit))
                }
                Some(_) => continue,
            }
        };
        let Some((item, _visit)) = next else {
            break;
        };
        match item {
            Pending::Event(event) => changed |= apply_event(s, event),
            Pending::HintRead {
                ticket,
                digest,
                result,
            } => changed |= apply_hint_answer(s, ticket, &digest, result),
        }
    }
    changed
}

/// Gives `change`'s list (when it carries one) to `data.persona_list` and to
/// every open editor's and confirmation's opening. Returns whether anything
/// readers can see changed. Runs outside any `Shown` borrow of `persona_list`
/// for the dialog step.
fn apply_change(s: &mut App, change: ListChange) -> bool {
    let ListChange {
        list,
        stop_hint_read,
        read,
        ..
    } = change;
    let list_for_editors = list.clone();
    let mut cell_changed = false;
    if let Some(list) = list {
        Shown::apply(&mut s.data.persona_list, |held| {
            let differs = held.list() != Some(&list);
            held.renewals.keep(&list);
            held.reading = Reading::Read(list);
            held.before = None;
            // A read that failed is made good by the watch's own list.
            held.failures = 0;
            if differs {
                held.unfollowed = true;
            }
            cell_changed = differs;
            differs
        });
    }
    if stop_hint_read || read.is_some() {
        Shown::quiet(&mut s.data.persona_list).abort_hint();
    }
    let mut changed = cell_changed;
    if let Some(list) = list_for_editors {
        changed |= crate::dialog::persona_save::source::watch_list_landed(s, &list);
    }
    if let Some((ticket, digest)) = read {
        start_hint_read(s, ticket, digest);
    }
    changed
}

fn apply_event(s: &mut App, event: SnapshotEvent<PersonaList>) -> bool {
    let change = match event {
        SnapshotEvent::Versioned(op, list, _, digest) if op == OP => {
            let current = Shown::peek(&s.data.persona_list).list().cloned();
            Shown::quiet(&mut s.data.persona_list)
                .watch
                .snapshot(list, &digest, current.as_ref())
        }
        SnapshotEvent::Hint(op, digest) if op == OP => {
            Shown::quiet(&mut s.data.persona_list).watch.hint(&digest)
        }
        SnapshotEvent::WatchDown(op, reason) if op == OP => {
            // Logged for the log alone; `watch_down` never writes screen state.
            if let Some(reason) = reason {
                alfonso_core::log_line!("prefrontal {}: {reason}", OP.name());
            }
            Shown::quiet(&mut s.data.persona_list).watch.watch_down()
        }
        SnapshotEvent::WatchStopped(op) if op == OP => {
            Shown::quiet(&mut s.data.persona_list).watch.watch_stopped()
        }
        SnapshotEvent::WatchNotOffered(op) if op == OP => Shown::quiet(&mut s.data.persona_list)
            .watch
            .watch_unsupported(),
        _ => return false,
    };
    apply_change(s, change)
}

fn apply_hint_answer(
    s: &mut App,
    ticket: u64,
    digest: &str,
    result: Result<PersonaList, String>,
) -> bool {
    let current = Shown::peek(&s.data.persona_list).list().cloned();
    let change = Shown::quiet(&mut s.data.persona_list).watch.hint_landed(
        ticket,
        digest,
        result,
        current.as_ref(),
    );
    apply_change(s, change)
}

fn start_hint_read(s: &mut App, ticket: u64, digest: String) {
    let visit = Shown::peek(&s.data.persona_list)
        .watch_run
        .as_ref()
        .map(|run| run.visit);
    let Some(visit) = visit else {
        return;
    };
    #[cfg(test)]
    if s.live.is_none() {
        let result = {
            let held = Shown::quiet(&mut s.data.persona_list);
            match &mut held.calls {
                Some(calls) => {
                    let reply = calls(Op::CorePersonaList, list_params());
                    list_reply(reply.as_deref()).map_err(|f| format!("{f:?}"))
                }
                None => Err("no connection to read persona.list".to_owned()),
            }
        };
        let generation = Shown::peek(&s.data.persona_list).generation;
        Shown::quiet(&mut s.data.persona_list)
            .watch_pending
            .push_back((
                generation,
                visit,
                Pending::HintRead {
                    ticket,
                    digest,
                    result,
                },
            ));
        return;
    }
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let Some(conn) = live.here_conn() else {
        return;
    };
    let runtime = live.runtime.handle().clone();
    let out = live.out.clone();
    let generation = Shown::peek(&s.data.persona_list).generation;
    let task = runtime.spawn(async move {
        let reply = conn
            .call(Op::CorePersonaList, &list_params(), call_options())
            .await;
        let result = list_reply(reply.as_deref()).map_err(|failure| format!("{failure:?}"));
        out.change(move |data| {
            Shown::quiet(&mut data.persona_list)
                .watch_pending
                .push_back((
                    generation,
                    visit,
                    Pending::HintRead {
                        ticket,
                        digest,
                        result,
                    },
                ));
        });
    });
    Shown::quiet(&mut s.data.persona_list).hint_task = Some(task);
}

/// Plays one recorded `persona.list_watch` frame into the running watch as
/// the window's test drives it: decoded by the production frame and list
/// readers, queued as a watch event, then drained by the watch's poll step.
#[cfg(test)]
pub(crate) fn play_frame_for_test(s: &mut App, frame: &serde_json::Value) -> bool {
    let bytes = serde_json::to_vec(frame).expect("frame encodes");
    let event = read_snapshot(OP, &bytes, decode_list_snapshot)
        .expect("recorded frame decodes by the production reader");
    play_event_for_test(s, event)
}

/// Hands an event from the watch itself (`WatchDown`, `WatchNotOffered`…) to
/// the running watch in a test.
#[cfg(test)]
pub(crate) fn play_event_for_test(s: &mut App, event: SnapshotEvent<PersonaList>) -> bool {
    let (generation, visit) = {
        let held = Shown::peek(&s.data.persona_list);
        let Some(run) = &held.watch_run else {
            return false;
        };
        (held.generation, run.visit)
    };
    Shown::quiet(&mut s.data.persona_list)
        .watch_pending
        .push_back((generation, visit, Pending::Event(event)));
    poll(s, true)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use alfonso_core::wire::Link;
    use serde_json::{Value, json};

    use super::*;

    const A1: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B2: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn row(name: &str, digest: &str, version: u64, latest: bool) -> Value {
        let local = format!("local:persona-{name}");
        json!({
            "created_at_ms": 0, "updated_at_ms": 0, "description": "Desc",
            "digest": digest, "id": local, "name": local, "latest": latest,
            "lineage": format!("lineage-{name}"), "extends": null, "forked_from": null,
            "selectable": true, "selector": {"package": local, "version": digest},
            "slot": format!("{local}@{digest}"), "source": {"digest": digest, "kind": "local"},
            "title": name, "version": version,
            "used_by": {"agents": [], "slots": []},
        })
    }

    fn list_reply_bytes(rows: &[Value]) -> Vec<u8> {
        serde_json::to_vec(&json!({"result": {"personas": rows}})).unwrap()
    }

    fn snapshot_frame(rows: &[Value], digest: &str) -> Value {
        json!({
            "frame": "snapshot",
            "digest": digest,
            "body": {"personas": rows},
        })
    }

    fn hint_frame(digest: &str) -> Value {
        json!({"frame": "hint", "digest": digest})
    }

    /// Connected Catalog on Personas with `rows` answered to ordinary list
    /// reads and every call recorded.
    fn connected(rows: &[Value]) -> (rune::Runtime<App>, Rc<RefCell<Vec<Op>>>) {
        let mut rt = crate::screen_tests::buttons::scene("persona-editor-private", (1280., 800.));
        let asked: Rc<RefCell<Vec<Op>>> = Rc::default();
        let record = asked.clone();
        let bytes = list_reply_bytes(rows);
        rt.update(move |s, _| {
            s.data.persona_list.calls = Some(Box::new(move |op, _params| {
                record.borrow_mut().push(op);
                Ok(bytes.clone())
            }));
            *s.data.link = Link::Connected {
                modules: 1,
                ready: 1,
            };
            super::super::poll(s, true);
        });
        (rt, asked)
    }

    fn list_reads(asked: &Rc<RefCell<Vec<Op>>>) -> usize {
        asked
            .borrow()
            .iter()
            .filter(|op| **op == Op::CorePersonaList)
            .count()
    }

    #[test]
    fn the_watch_runs_only_while_a_persona_list_view_is_in_sight() {
        let rows = vec![row("one", A1, 1, true)];
        let (mut rt, asked) = connected(&rows);
        rt.update(|s, _| {
            assert!(
                Shown::peek(&s.data.persona_list).watch_run.is_some(),
                "watch runs on open personas page"
            );
            // Switching to MCP servers shows no private persona: watch closes.
            s.windows.first_mut().panes.catalog.chip = Chip::McpServers;
            s.windows.first_mut().panes.catalog.pick = None;
            super::super::poll(s, true);
            assert!(Shown::peek(&s.data.persona_list).watch_run.is_none());
            let reads = list_reads(&asked);

            // Back on Personas: watch opens again without an extra list read.
            s.windows.first_mut().panes.catalog.chip = Chip::Personas;
            super::super::poll(s, true);
            assert!(Shown::peek(&s.data.persona_list).watch_run.is_some());
            assert_eq!(
                list_reads(&asked),
                reads,
                "watch did not replace ordinary reads"
            );
        });
    }

    #[test]
    fn an_equal_frame_writes_nothing_and_hints_coalesce() {
        let rows_a = vec![row("one", A1, 1, true)];
        let rows_b = vec![row("one", A1, 1, true), row("two", B2, 1, true)];
        let (mut rt, asked) = connected(&rows_a);
        let before = rows_a.clone();
        rt.update(move |s, _| {
            // Explicit first read already landed rows_a; deliver watch snapshot of same.
            let _ = super::play_frame_for_test(s, &snapshot_frame(&before, "d-a"));
            let version = Shown::version(&s.data.persona_list);
            let reads = list_reads(&asked);

            // Same list again: no write to the list cell and no read.
            super::play_frame_for_test(s, &snapshot_frame(&before, "d-a"));
            assert_eq!(
                Shown::version(&s.data.persona_list),
                version,
                "equal frame wrote"
            );
            assert_eq!(list_reads(&asked), reads);

            // Hint for digest already held by the watch starts no read.
            super::play_frame_for_test(s, &hint_frame("d-a"));
            assert_eq!(list_reads(&asked), reads, "held digest hint skipped");

            // New digest hint reads persona.list once through the stand-in.
            let stand_rows = list_reply_bytes(&rows_b);
            let record2 = asked.clone();
            // Swap stand-in to answer with rows_b for hint reads.
            s.data.persona_list.calls = Some(Box::new(move |op, _| {
                record2.borrow_mut().push(op);
                Ok(stand_rows.clone())
            }));
            super::play_frame_for_test(s, &hint_frame("d-b"));
            assert_eq!(list_reads(&asked), reads + 1, "one hint, one read");
            assert_eq!(
                Shown::peek(&s.data.persona_list)
                    .list()
                    .unwrap()
                    .rows()
                    .len(),
                2,
                "hint read's list is shown"
            );
            let version_b = Shown::version(&s.data.persona_list);
            // Same hint digest again: already held, no second read.
            super::play_frame_for_test(s, &hint_frame("d-b"));
            assert_eq!(list_reads(&asked), reads + 1);
            assert_eq!(Shown::version(&s.data.persona_list), version_b);
        });
    }

    #[test]
    fn an_older_module_falls_back_without_error_or_loop_until_a_new_link() {
        let rows = vec![row("one", A1, 1, true)];
        let (mut rt, asked) = connected(&rows);
        rt.update(|s, _| {
            let held_list = Shown::peek(&s.data.persona_list).list().cloned();
            assert!(held_list.is_some());
            assert!(Shown::peek(&s.data.persona_list).watch_run.is_some());

            super::play_event_for_test(s, SnapshotEvent::WatchNotOffered(OP));
            {
                let held = Shown::peek(&s.data.persona_list);
                assert!(held.watch.unsupported());
                assert!(held.watch_run.is_none(), "watch driver stopped");
                assert_eq!(held.list(), held_list.as_ref(), "held list kept");
                assert!(
                    matches!(held.reading, Reading::Read(_)),
                    "no error on screen"
                );
            }

            let reads = list_reads(&asked);
            for _ in 0..5 {
                super::super::poll(s, true);
            }
            assert_eq!(
                list_reads(&asked),
                reads,
                "no read loop added by watch failure"
            );
            assert!(
                Shown::peek(&s.data.persona_list).watch_run.is_none(),
                "not restarted"
            );

            // Over a new link the watch is tried again.
            *s.data.link = Link::Connecting;
            super::super::poll(s, true);
            *s.data.link = Link::Connected {
                modules: 1,
                ready: 1,
            };
            super::super::poll(s, true);
            assert!(!Shown::peek(&s.data.persona_list).watch.unsupported());
            assert!(
                Shown::peek(&s.data.persona_list).watch_run.is_some(),
                "new link tries watch"
            );
        });
    }

    #[test]
    fn nothing_runs_when_disconnected() {
        let rows = vec![row("one", A1, 1, true)];
        let (mut rt, _asked) = connected(&rows);
        rt.update(|s, _| {
            *s.data.link = Link::Connecting;
            super::super::poll(s, true);
            assert!(Shown::peek(&s.data.persona_list).watch_run.is_none());
        });
    }
}
