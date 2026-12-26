//! Drive the chat follower with the daemon's answers and its own wake times.

use std::{collections::HashMap, sync::Arc, time::Duration};

use alfonso_chat::{
    list::{
        chats::{Chats, Room, Step},
        follow::{Ask, AskId, Event, Failure, Limits, Of, Screen, Sees, What},
        now::Now,
        shared::{Entry, State, View},
        wire,
    },
    transcript::Key,
};
use alfonso_core::wire::{
    Op, call_options, chat_list_failure,
    conn::{Conn, SubscribeOptions},
};
use tokio::{
    sync::{Semaphore, mpsc},
    task::{AbortHandle, JoinSet},
    time::Instant,
};

use super::{
    Args, READS,
    checks::{Problem, Snapshot},
};

pub const HEADROOM: usize = 3000;

#[path = "report.rs"]
mod report;
pub use report::{Report, Restart};

#[derive(Default)]
struct Chat {
    report: Report,
    wake: Option<u64>,
    screen_top: Option<String>,
    // Measure the scroll above the original end, not above the ever-moving tail.
    original_first: Option<String>,
    next_restart: Option<Restart>,
    now: Now,
    previous_notice: Option<Instant>,
}

struct Pending {
    number: u64,
    read: bool,
    started: Instant,
    first: bool,
    task: AbortHandle,
}

struct Arrival {
    of: usize,
    id: AskId,
    number: u64,
    at: Instant,
    event: Event,
}

struct Feed<'a> {
    args: &'a Args,
    conn: &'a Conn,
    since: Instant,
    chats: Chats,
    keys: HashMap<Key, usize>,
    records: Vec<Chat>,
    send: mpsc::Sender<Arrival>,
    tasks: JoinSet<()>,
    active: HashMap<AskId, Pending>,
    waiting: Vec<(usize, Ask)>,
    read_slots: Arc<Semaphore>,
    number: u64,
}

pub async fn follow(args: &Args, conn: &Conn) -> Vec<Report> {
    let (send, mut receive) = mpsc::channel(64);
    let since = Instant::now();
    let mut feed = Feed {
        args,
        conn,
        since,
        chats: Chats::new(Room {
            watched: args.chats.len(),
            held: args.chats.len(),
            chat: Limits {
                read: 60,
                ahead: 30,
                held: args.back + HEADROOM,
            },
        }),
        keys: args
            .chats
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, key)| (key, i))
            .collect(),
        records: args
            .chats
            .iter()
            .map(|key| Chat {
                report: Report {
                    chat: key.clone(),
                    ..Report::default()
                },
                ..Chat::default()
            })
            .collect(),
        send,
        tasks: JoinSet::new(),
        active: HashMap::new(),
        waiting: Vec::new(),
        read_slots: Arc::new(Semaphore::new(READS)),
        number: 0,
    };
    for i in 0..args.chats.len() {
        feed.show(i);
    }
    let (halfway, until) = (since + args.time / 2, since + args.time);
    let mut returned = false;
    loop {
        feed.send_reads();
        let next = feed
            .records
            .iter()
            .filter_map(|chat| chat.wake)
            .min()
            .map_or(until, |at| since + Duration::from_millis(at))
            .min(until);
        tokio::select! {
            biased;
            () = tokio::time::sleep_until(until) => break,
            () = tokio::time::sleep_until(halfway), if !returned => {
                for i in 0..args.chats.len() {
                    feed.leave_and_return(i);
                }
                returned = true;
            }
            () = tokio::time::sleep_until(next) => feed.tick(),
            arrival = receive.recv() => {
                if let Some(arrival) = arrival {
                    feed.arrived(arrival);
                }
            }
            _ = feed.tasks.join_next(), if !feed.tasks.is_empty() => {}
        }
    }
    feed.tasks.shutdown().await;
    for (chat, key) in feed.records.iter_mut().zip(&args.chats) {
        let refused = feed.chats.of(key).and_then(|chat| chat.refused()).is_some();
        chat.report.list_unreadable = if refused {
            Some("Chat Views refused this chat")
        } else if chat.report.list.end().is_none() {
            Some("no fresh list at the chat's end")
        } else {
            None
        };
        chat.report.back_incomplete = chat.more_back(args.back) > 0;
    }
    feed.records.into_iter().map(|chat| chat.report).collect()
}

impl Chat {
    fn older_entries(&self) -> impl Iterator<Item = &Entry> {
        self.report
            .list
            .end()
            .into_iter()
            .flat_map(|(_, entries)| entries)
            .filter(|entry| {
                placed(entry)
                    && self
                        .original_first
                        .as_ref()
                        .is_some_and(|first| entry.place < *first)
            })
    }

    fn more_back(&self, requested: usize) -> usize {
        if self
            .report
            .list
            .end()
            .is_some_and(|(span, _)| span.from.is_none())
        {
            0
        } else {
            requested.saturating_sub(self.older_entries().count())
        }
    }
}

fn placed(entry: &Entry) -> bool {
    !entry.place.is_empty()
        && !matches!(
            entry.state,
            State::Waiting | State::Unknown | State::Refused
        )
}

impl Feed<'_> {
    fn now(&self) -> u64 {
        self.since.elapsed().as_millis() as u64
    }

    fn show(&mut self, i: usize) {
        let between = self.records[i]
            .screen_top
            .as_ref()
            .map(|id| (id.clone(), id.clone()));
        let steps = self.chats.show(
            Screen(i as u64),
            &self.args.chats[i],
            Sees {
                view: View::Full,
                at_end: between.is_none(),
                between,
            },
            || None,
            self.now(),
        );
        self.steps(steps);
    }

    fn leave_and_return(&mut self, i: usize) {
        let before = self.records[i].report.list.clone();
        let watches = self.records[i].report.metrics.watches;
        let steps = self.chats.leave(Screen(i as u64), self.now());
        self.steps(steps);
        self.records[i].next_restart.get_or_insert(Restart::Return);
        self.show(i);
        let chat = &mut self.records[i];
        if chat.next_restart == Some(Restart::Return) {
            chat.next_restart = None;
        }
        let after = self
            .chats
            .of(&self.args.chats[i])
            .map(|follow| Snapshot::from(follow.held()));
        if after.as_ref() != Some(&before) {
            chat.report.checks.fault(Problem::ReturnChanged, None);
        }
        if chat.report.metrics.watches != watches {
            chat.report.checks.fault(Problem::ReturnOpenedWatch, None);
        }
    }

    fn scroll(&mut self, i: usize) {
        let chat = &mut self.records[i];
        let Some((_, entries)) = chat.report.list.end() else {
            return;
        };
        let first = entries.iter().find(|entry| placed(entry));
        if let Some(entry) = first {
            chat.original_first
                .get_or_insert_with(|| entry.place.clone());
        }
        chat.report.back_entries = chat.older_entries().count();
        let top = if chat.more_back(self.args.back) > 0 {
            first.map(|entry| entry.id.clone())
        } else {
            None
        };
        if top != chat.screen_top {
            chat.screen_top = top;
            self.show(i);
        }
    }

    fn give(&mut self, i: usize, event: Event) {
        let steps = self.chats.handle(&self.args.chats[i], event, self.now());
        self.steps(steps);
        self.scroll(i);
    }

    fn tick(&mut self) {
        let now = self.now();
        for i in 0..self.records.len() {
            if self.records[i].wake.is_some_and(|at| at <= now) {
                self.give(i, Event::Tick);
            }
        }
    }

    fn steps(&mut self, steps: Vec<Step>) {
        for Step { chat: key, output } in steps {
            let i = self.keys[&key];
            for id in output.drop {
                self.waiting.retain(|(_, ask)| ask.id != id);
                if let Some(task) = self.active.remove(&id) {
                    task.task.abort();
                }
            }
            let record = &mut self.records[i];
            record.wake = output.wake_at;
            for line in &output.log {
                // Follower logs can include refusal details and decoder errors.
                // Only recognize fixed messages here, never print the log.
                if let Some(reason) = Restart::from_log(line) {
                    record.next_restart = Some(reason);
                }
            }
            if let Some(follow) = self.chats.of(&key) {
                let held = follow.held();
                if output.draw {
                    let now = Snapshot::from(held);
                    if matches!((&record.report.list.resume, &now.resume), (Some((a, _)), Some((b, _))) if a != b)
                    {
                        record.original_first = None;
                    }
                    record
                        .report
                        .checks
                        .changed(&record.report.list, &now, |id| held.is_withdrawn(id));
                    record.report.list = now;
                    record.now.take(held, &held.runs(View::Full), None);
                } else {
                    record.report.list.resume =
                        held.resume(View::Full).map(|(log, n)| (log.to_owned(), n));
                }
            }
            for ask in output.asks {
                if matches!(ask.what, What::Watch { .. }) {
                    let record = &mut self.records[i];
                    if record.report.metrics.watches > 0 {
                        record
                            .report
                            .metrics
                            .restarts
                            .push(record.next_restart.unwrap_or(Restart::Other));
                    }
                    record.next_restart = None;
                    record.report.metrics.watches += 1;
                    self.start(i, ask);
                } else {
                    self.waiting.push((i, ask));
                }
            }
        }
    }

    fn arrived(&mut self, arrival: Arrival) {
        let Arrival {
            of,
            id,
            number,
            at,
            event,
        } = arrival;
        let Some(pending) = self
            .active
            .get_mut(&id)
            .filter(|pending| pending.number == number)
        else {
            return;
        };
        let began = Instant::now();
        let record = &mut self.records[of];
        let metrics = &mut record.report.metrics;
        match &event {
            Event::Notice(_, bytes) => {
                let first = std::mem::replace(&mut pending.first, false);
                if first {
                    metrics.travel(at - pending.started);
                } else {
                    metrics.notices += 1;
                }
                metrics.bytes += bytes.len();
                if record.now.calls_run()
                    && let Some(previous) = record.previous_notice
                {
                    metrics.working_gap(at - previous);
                }
                record.previous_notice = Some(at);
                if let Ok(answer) = wire::answer(bytes) {
                    record
                        .report
                        .checks
                        .live_versions(&record.report.list, &answer, first);
                }
            }
            Event::Answer(_, answer) => {
                if let Ok(bytes) = answer {
                    metrics.travel(at - pending.started);
                    metrics.bytes += bytes.len();
                }
                self.active.remove(&id);
            }
            Event::Ended(_, result) => {
                record.next_restart = Some(match result {
                    Ok(()) => Restart::Ended,
                    Err(Failure::RouteDead) => Restart::RouteDead,
                    Err(Failure::Refused { .. }) => Restart::Refused,
                    Err(Failure::Other(_)) => Restart::Failed,
                });
                self.active.remove(&id);
            }
            _ => return,
        }
        self.give(of, event);
        self.records[of].report.metrics.took(began.elapsed());
    }

    fn send_reads(&mut self) {
        while self.active.values().filter(|task| task.read).count() < READS {
            let Some((at, _)) = self
                .waiting
                .iter()
                .enumerate()
                .min_by_key(|(_, (_, ask))| ask.need)
            else {
                return;
            };
            let (i, mut ask) = self.waiting.remove(at);
            if let What::Read {
                entries,
                of: Of::Before(_),
                ..
            } = &mut ask.what
            {
                let remaining = self.records[i].more_back(self.args.back);
                if remaining == 0 {
                    // A pane prefetches at an edge; the probe has a caller's limit.
                    continue;
                }
                *entries = (*entries as usize).min(remaining) as u32;
            }
            self.start(i, ask);
        }
    }

    fn start(&mut self, of: usize, ask: Ask) {
        self.number += 1;
        let number = self.number;
        let Ask { id, what, .. } = ask;
        let (name, mut params) = wire::request(&what);
        let key = &self.args.chats[of];
        params.insert("harness".into(), key.0.as_str().into());
        params.insert("session".into(), key.1.as_str().into());
        let read = matches!(what, What::Read { .. });
        let op = if read {
            Op::OccipitalChatRead
        } else {
            Op::OccipitalChatWatch
        };
        debug_assert_eq!(name, op.name());
        let conn = self.conn.clone();
        let send = self.send.clone();
        let slots = self.read_slots.clone();
        let started = Instant::now();
        let task = self.tasks.spawn(async move {
            let tell = |event| {
                send.send(Arrival {
                    of,
                    id,
                    number,
                    at: Instant::now(),
                    event,
                })
            };
            let failure = |error| chat_list_failure(&error).0;
            if read {
                // A cancelled read still holds its slot until its task drops.
                let Ok(_slot) = slots.acquire().await else {
                    return;
                };
                let answer = conn
                    .call(op, &params, call_options())
                    .await
                    .map_err(failure);
                let _ = tell(Event::Answer(id, answer)).await;
            } else {
                let options = SubscribeOptions {
                    event_buffer: 64,
                    ..Default::default()
                };
                let ended = match conn.watch(op, &params, options).await {
                    Ok(mut watch) => {
                        while let Some(notice) = watch.next().await {
                            if tell(Event::Notice(id, notice)).await.is_err() {
                                return;
                            }
                        }
                        watch.ended().await
                    }
                    Err(error) => Err(error),
                };
                let _ = tell(Event::Ended(id, ended.map_err(failure))).await;
            }
        });
        self.active.insert(
            id,
            Pending {
                number,
                read,
                started,
                first: true,
                task,
            },
        );
    }
}
