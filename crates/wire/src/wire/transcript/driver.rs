//! Does what the chat's rules ask for: sends the requests, holds the watches
//! and the clock, and hands whatever comes back to [`Follow`].

use super::{
    CallError, Conn, Duration, Held, Key, Op, PAGE, Readable, Update, call_options,
    call_refusal_of, mpsc, refusal_of,
};
use crate::wire::conn;
use alfonso_chat::follow::{
    Asked, Event, Follow, Limits, Millis, Output, Request, RequestId, WatchId, Watched,
};
use std::{
    future::{Future, pending, poll_fn},
    pin::Pin,
    task::Poll,
};
use subc_client_rs::SubscribeOptions;
use tokio::{
    sync::watch,
    time::{Instant, sleep_until},
};

pub(super) struct Driver {
    conn: Conn,
    follow: Follow,
    /// Whether the rules may read the chat. Until then it doesn't matter
    /// whether something shows it.
    ready: bool,
    shown: watch::Receiver<bool>,
    tx: mpsc::UnboundedSender<Update>,
    /// What the times handed to the rules count from.
    start: Instant,
    wake_at: Option<Millis>,
    open: Open,
}

impl Driver {
    pub(super) fn new(
        conn: Conn,
        key: Key,
        resume: Option<Held>,
        shown: watch::Receiver<bool>,
        tx: mpsc::UnboundedSender<Update>,
    ) -> Self {
        Self {
            conn,
            follow: Follow::new(key, resume, Limits { page: PAGE }),
            ready: false,
            shown,
            tx,
            start: Instant::now(),
            wake_at: None,
            open: Open::default(),
        }
    }

    /// Says who runs the chat. Returns whether the follow goes on.
    pub(super) fn readable(&mut self, readable: Readable) -> bool {
        self.ready = readable == Readable::Ready;
        let shown = *self.shown.borrow_and_update();
        let goes_on = self.take(Event::Shown(shown)) && self.take(Event::Readable(readable));
        if !self.ready {
            // The rules close their watches, but have no word for a request
            // they gave up.
            self.open = Open::default();
        }
        goes_on
    }

    /// Goes on until nobody takes the updates any more, nothing can say
    /// whether the chat is shown, or the chat may not be read. Stopped in
    /// between, it goes on from there when it is run again.
    pub(super) async fn run(&mut self) {
        loop {
            let floor = self.follow.watched_floor().cloned();
            let wake = self
                .wake_at
                .map(|at| self.start + Duration::from_millis(at));
            let event = tokio::select! {
                // A chat hidden while a pause ran out asks nothing any more.
                // The watches come last, or a busy one would keep the rest
                // from being heard.
                biased;
                () = self.tx.closed() => return,
                changed = self.shown.changed(), if self.ready => {
                    if changed.is_err() {
                        return;
                    }
                    Event::Shown(*self.shown.borrow_and_update())
                }
                () = async {
                    match wake {
                        Some(wake) => sleep_until(wake).await,
                        None => pending().await,
                    }
                } => Event::Tick,
                () = async {
                    match &floor {
                        Some(floor) => floor.reread_requested().await,
                        None => pending().await,
                    }
                } => Event::Reread,
                event = self.open.next() => event,
            };
            if !self.take(event) {
                return;
            }
        }
    }

    /// Hands one event to the rules and does what comes out. Returns whether
    /// the follow goes on.
    fn take(&mut self, event: Event) -> bool {
        let now = self.start.elapsed().as_millis() as Millis;
        let Output {
            updates,
            close,
            requests,
            wake_at,
            log,
        } = self.follow.handle(event, now);
        for line in log {
            log_line!("{line}");
        }
        for update in updates {
            let over = matches!(update, Update::NotReadable(_));
            if self.tx.send(update).is_err() || over {
                return false;
            }
        }
        for id in close {
            self.open.close(id);
        }
        for request in requests {
            self.open.send(self.conn.clone(), request);
        }
        self.wake_at = wake_at;
        true
    }
}

/// The requests and watches under way. Dropping one closes it.
#[derive(Default)]
struct Open(Vec<(Id, NextEvent)>);

type NextEvent = Pin<Box<dyn Future<Output = Arrived> + Send>>;

#[derive(Clone, Copy, PartialEq)]
enum Id {
    Call(RequestId),
    Watch(WatchId),
}

/// One event, and the watch that sent it, unless that was its last.
struct Arrived(Event, Option<(WatchId, conn::Watch)>);

impl Open {
    fn close(&mut self, id: WatchId) {
        self.0.retain(|(open, _)| *open != Id::Watch(id));
    }

    fn send(&mut self, conn: Conn, request: Request) {
        match request {
            Request::Call { id, what, params } => {
                let Asked::Page = what;
                self.0.push((
                    Id::Call(id),
                    Box::pin(async move {
                        let result = conn
                            .call(Op::OccipitalTranscriptPage, &params, call_options())
                            .await
                            .map_err(|error| call_refusal_of(&error));
                        Arrived(Event::Reply(id, result), None)
                    }),
                ));
            }
            Request::Watch { id, what, params } => {
                let (op, options) = watched(what);
                self.0.push((
                    Id::Watch(id),
                    Box::pin(async move {
                        match conn.watch(op, &params, options).await {
                            Ok(watch) => Arrived(Event::Opened(id), Some((id, watch))),
                            Err(error) => Arrived(ended(id, Err(error)), None),
                        }
                    }),
                ));
            }
        }
    }

    async fn next(&mut self) -> Event {
        let Arrived(event, watch) = poll_fn(|cx| {
            for at in 0..self.0.len() {
                if let Poll::Ready(arrived) = self.0[at].1.as_mut().poll(cx) {
                    // Its next event waits behind the others', so that a
                    // watch that always has one more can't hold them up.
                    drop(self.0.remove(at));
                    return Poll::Ready(arrived);
                }
            }
            Poll::Pending
        })
        .await;
        if let Some((id, mut watch)) = watch {
            self.0.push((
                Id::Watch(id),
                Box::pin(async move {
                    match watch.next().await {
                        Some(bytes) => Arrived(Event::Notice(id, bytes), Some((id, watch))),
                        None => Arrived(ended(id, watch.ended().await), None),
                    }
                }),
            ));
        }
        event
    }
}

fn ended(id: WatchId, result: Result<(), CallError>) -> Event {
    Event::Ended(id, result.map_err(|error| refusal_of(&error)))
}

fn watched(what: Watched) -> (Op, SubscribeOptions) {
    let op = match what {
        Watched::Transcript => Op::OccipitalTranscriptWatch,
        Watched::Display => Op::OccipitalDisplayWatch,
        Watched::Notices => return (Op::OccipitalNoticesWatch, SubscribeOptions::default()),
    };
    let options = SubscribeOptions {
        event_buffer: 64,
        ..Default::default()
    };
    (op, options)
}
