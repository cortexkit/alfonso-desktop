//! One subscription to a computer's quick-session changes and the list
//! pages read under it. The engine names each subscription by a watch epoch;
//! when the engine stops treating that epoch as current, dropping this
//! stops the subscription and every page still on its way.

use std::time::Duration;

use subc_client_rs::{CallError, SubscribeOptions};
use tokio::{runtime::Handle, time::Instant};

use super::{Event, Kind, Sink, tasks::Tasks};
use crate::{
    quick_sessions::{PageTicket, WatchId},
    wire::{
        call_options,
        conn::{Conn, not_offered_code},
        quick_sessions::Request,
    },
};

/// How long a new subscription may take to deliver its first notice, from
/// the moment it is sent. A subscription that never opens and one that
/// opens but stays silent are both abandoned then.
const OPENING: Duration = Duration::from_secs(20);

/// How a subscription ended. Both kinds count alike for the pause before
/// subscribing again; only a refusal is worth a line in the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    /// The computer closed the stream cleanly.
    Clean,
    /// The computer refused the subscription, it could not be opened, or the
    /// stream broke off with an error.
    Refused,
    /// The computer or its router explicitly did not recognize the operation.
    NotOffered,
}

impl End {
    fn of(result: &Result<(), CallError>) -> Self {
        match result {
            Ok(()) => Self::Clean,
            Err(error) => Self::refusal(error),
        }
    }

    fn refusal(error: &CallError) -> Self {
        if not_offered_code(error).is_some() {
            Self::NotOffered
        } else {
            Self::Refused
        }
    }

    /// Log a refusal with a fixed line. It names no computer and carries
    /// none of the refusal's own words, which may hold the computer's text;
    /// the growing pause after each end keeps these lines few.
    pub(super) fn report(self) {
        if self != Self::Clean {
            crate::log_line!(
                "quick sessions: a computer's session watch was refused or could not open; \
                 subscribing again after a pause"
            );
        }
    }
}

pub(super) struct Epoch {
    pub(super) id: WatchId,
    /// When the first notice must have arrived; `None` once it has.
    pub(super) opening_until: Option<Instant>,
    /// When the first notice arrived.
    pub(super) baseline: Option<Instant>,
    tasks: Tasks,
}

impl Epoch {
    /// Send the subscription the engine issued as `id` and forward its
    /// notices, then its end, to the sink.
    pub(super) fn start(
        runtime: &Handle,
        sink: &Sink,
        conn: Conn,
        id: WatchId,
        request: Request,
        now: Instant,
    ) -> Self {
        let mut tasks = Tasks::default();
        let sink = sink.clone();
        let watch = id.clone();
        tasks.spawn(runtime, async move {
            let opened = conn
                .watch(request.op(), request.params(), SubscribeOptions::default())
                .await;
            let end = match opened {
                Ok(mut stream) => {
                    while let Some(body) = stream.next().await {
                        sink(Event(Kind::Notice {
                            watch: watch.clone(),
                            body,
                        }));
                    }
                    // Asked only once the frames stop: a refusal arrives as
                    // the way the stream ended, never as a frame.
                    End::of(&stream.ended().await)
                }
                Err(error) => End::refusal(&error),
            };
            sink(Event(Kind::Ended { watch, end }));
        });
        Self {
            id,
            opening_until: Some(now + OPENING),
            baseline: None,
            tasks,
        }
    }

    /// Send one list page the engine issued under this subscription.
    pub(super) fn page(
        &mut self,
        runtime: &Handle,
        sink: &Sink,
        conn: Conn,
        ticket: PageTicket,
        request: Request,
    ) {
        let sink = sink.clone();
        self.tasks.spawn(runtime, async move {
            let reply = conn
                .call(request.op(), request.params(), call_options())
                .await;
            sink(Event(Kind::Page { ticket, reply }));
        });
    }
}
