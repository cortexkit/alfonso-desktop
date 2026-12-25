//! Live words and notices: two watches that restart independently of the
//! stored messages, and stand only while something shows the chat.
//!
//! Each opens again when it ends or falls behind, and a failure is retried
//! with a growing pause. Reopening after a watch that ends straight after
//! opening also waits longer each time: only a watch that stayed open for
//! [`WATCH_HELD`], or sent more than its opening, starts the pause over at a
//! second. A daemon that answers every watch with its first notice and then
//! ends it would otherwise be asked again every second.

use super::{
    Millis, Refusal, Turn, WatchId, Watched, describe, log_route_dead, not_readable,
    pause::{CapacityPause, Pause, after},
    watch_capacity,
};
use crate::{
    notices,
    transcript::{Admitted, Key, Update, WatchSeq, display_params},
};
use std::time::Duration;

/// How long a display or notices watch must stay open for the pause before
/// the next reopening to start over at a second.
const WATCH_HELD: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub(super) struct Live {
    key: Key,
    what: Watched,
    at: At,
    pause: Pause,
    capacity_pause: CapacityPause,
    /// The failure logged last, so one that repeats is logged once.
    last_failure: Option<String>,
}

#[derive(Debug)]
enum At {
    Watching {
        id: WatchId,
        opened: Option<Millis>,
        /// How many notices this watch sent.
        heard: usize,
        /// Frame numbers count within this watch alone.
        seq: WatchSeq,
    },
    Pause {
        until: Millis,
    },
}

/// What a notice means for the watch that sent it.
#[derive(Default)]
struct Heard {
    /// A reply ended, which the stored messages may wait for.
    ends_a_reply: bool,
    /// The watch can't go on from here, though the service may think it can.
    start_over: bool,
}

impl Live {
    /// Opens the watch `what`, which is [`Watched::Display`] or
    /// [`Watched::Notices`].
    pub(super) fn start(key: Key, what: Watched, turn: &mut Turn<'_>) -> Self {
        Self {
            at: Self::open(&key, what, turn),
            key,
            what,
            pause: Pause::default(),
            capacity_pause: CapacityPause::default(),
            last_failure: None,
        }
    }

    fn open(key: &Key, what: Watched, turn: &mut Turn<'_>) -> At {
        let params = match what {
            Watched::Notices => notices::watch_params(key),
            Watched::Display | Watched::Transcript => display_params(&key.0, &key.1),
        };
        At::Watching {
            id: turn.watch(what, params),
            opened: None,
            heard: 0,
            seq: WatchSeq::default(),
        }
    }

    pub(super) fn stop(self, turn: &mut Turn<'_>) {
        if let At::Watching { id, .. } = self.at {
            turn.close(id);
        }
    }

    pub(super) fn due(&self) -> Option<Millis> {
        match self.at {
            At::Pause { until } => Some(until),
            At::Watching { .. } => None,
        }
    }

    pub(super) fn tick(&mut self, turn: &mut Turn<'_>) {
        if self.due().is_some_and(|due| turn.now >= due) {
            self.at = Self::open(&self.key, self.what, turn);
        }
    }

    pub(super) fn opened(&mut self, id: WatchId, turn: &Turn<'_>) {
        if let At::Watching {
            id: open, opened, ..
        } = &mut self.at
            && *open == id
        {
            *opened = Some(turn.now);
        }
    }

    /// Takes one notice, and returns whether it ends a reply.
    pub(super) fn notice(&mut self, id: WatchId, bytes: &[u8], turn: &mut Turn<'_>) -> bool {
        let At::Watching {
            id: open,
            opened,
            heard,
            seq,
        } = &mut self.at
        else {
            return false;
        };
        if *open != id {
            return false;
        }
        *heard += 1;
        let (heard, opened) = (*heard, *opened);
        let said = match self.what {
            Watched::Notices => self.named(heard, bytes, turn),
            Watched::Display | Watched::Transcript => {
                // Only a stream that delivers ends a run of failures: a
                // refusal arrives after subscribing succeeded.
                self.last_failure = None;
                self.capacity_pause.reset();
                if heard == 2 {
                    self.pause.reset();
                }
                let (harness, session) = &self.key;
                if heard == 1 {
                    turn.log(format!("display: watching {harness} session {session}"));
                }
                words(seq, bytes, turn)
            }
        };
        if said.start_over {
            // Only wait for the end when the sender closed the stream. If the
            // reader needs a new baseline, the sender may still be waiting
            // for more events, so close the watch before the pause instead.
            turn.close(id);
            if self.what == Watched::Display {
                self.rested(opened, turn);
            }
            self.wait(None, turn);
        }
        said.ends_a_reply
    }

    fn named(&mut self, heard: usize, bytes: &[u8], turn: &mut Turn<'_>) -> Heard {
        let update = match notices::hint(bytes) {
            Ok(_) if heard == 1 => Update::NoticesListening,
            Ok(calls) => {
                // Opening always sends an empty notice, even if the stream
                // closes immediately. Only real activity or a sustained
                // connection should reset the pause.
                if !calls.is_empty() {
                    self.pause.reset();
                }
                Update::NoticesNamed(calls)
            }
            Err(reason) => {
                turn.log(format!("notices: {}: {reason}", self.key.1));
                return Heard {
                    start_over: true,
                    ..Heard::default()
                };
            }
        };
        self.last_failure = None;
        self.capacity_pause.reset();
        turn.say(update);
        Heard::default()
    }

    pub(super) fn ended(&mut self, id: WatchId, result: Result<(), Refusal>, turn: &mut Turn<'_>) {
        let At::Watching {
            id: open, opened, ..
        } = self.at
        else {
            return;
        };
        if open != id {
            return;
        }
        self.rested(opened, turn);
        match &result {
            Ok(()) => {}
            Err(Refusal::RouteDead(words)) => log_route_dead(words, &mut turn.out.log),
            Err(refusal) => {
                if let Some(refusal) = not_readable(self.what.name(), refusal) {
                    return turn.over(Update::NotReadable(refusal), ());
                }
                let reason = describe(refusal, true, &mut turn.out.log);
                if self.last_failure.as_ref() != Some(&reason) {
                    turn.log(match self.what {
                        Watched::Notices => format!("notices: {}: {reason}", self.key.1),
                        Watched::Display | Watched::Transcript => format!("display: {reason}"),
                    });
                    self.last_failure = Some(reason);
                }
            }
        }
        self.wait(result.as_ref().err(), turn);
    }

    /// Starts the pause over after a watch that stood long enough.
    fn rested(&mut self, opened: Option<Millis>, turn: &Turn<'_>) {
        if opened.is_some_and(|opened| turn.now >= after(opened, WATCH_HELD)) {
            self.pause.reset();
        }
    }

    fn wait(&mut self, refusal: Option<&Refusal>, turn: &Turn<'_>) {
        let pause = if refusal.is_some_and(watch_capacity) {
            self.capacity_pause.next().0
        } else {
            self.capacity_pause.reset();
            self.pause.next()
        };
        self.at = At::Pause {
            until: after(turn.now, pause),
        };
    }
}

/// Applies one notice of the live words.
fn words(seq: &mut WatchSeq, bytes: &[u8], turn: &mut Turn<'_>) -> Heard {
    let Admitted { notice, recover } = match seq.receive(bytes) {
        Ok(admitted) => admitted,
        Err(reason) => {
            turn.log(format!("display: {reason}"));
            return Heard {
                start_over: true,
                ..Heard::default()
            };
        }
    };
    let ends_a_reply = notice.as_ref().is_some_and(|notice| notice.ends_a_reply());
    if let Some(notice) = notice {
        turn.say(Update::Display(notice));
    }
    // Frames were lost: what follows can't be placed until a fresh watch's
    // baseline says where the reply stands.
    if recover {
        turn.log("display: frames were lost; watching again".into());
    }
    Heard {
        ends_a_reply,
        start_over: recover,
    }
}
