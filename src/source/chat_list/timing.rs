//! Timings and watermarks for the chat feed. Only counts, versions and elapsed
//! times leave this module; no reply contents or row names go to the log.

use super::*;

const SLOW: Duration = Duration::from_millis(100);

pub(super) struct Turnaround {
    wire: Duration,
    queue: Duration,
}

impl Turnaround {
    pub(super) fn new(since: Instant, sent: Instant) -> Self {
        Self {
            wire: sent.elapsed(),
            queue: sent - since,
        }
    }
}

pub(super) struct Water {
    watch: AskId,
    log: String,
    as_of: u64,
}

pub(super) struct Early {
    pub(super) id: AskId,
    as_of: u64,
    received: Instant,
    ahead: bool,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Header {
    log: String,
    as_of: u64,
    after: Option<u64>,
    #[serde(default)]
    stretches: Vec<alfonso_chat::list::shared::Stretch>,
    #[serde(default)]
    entries: Vec<serde::de::IgnoredAny>,
}

impl Header {
    fn read(bytes: &[u8]) -> Option<Self> {
        #[derive(serde::Deserialize)]
        struct Wrapped {
            result: Header,
        }
        serde_json::from_slice(bytes)
            .or_else(|_| serde_json::from_slice::<Wrapped>(bytes).map(|wrapped| wrapped.result))
            .ok()
    }

    fn moved(&self, before: &str) -> bool {
        self.stretches.iter().any(|stretch| {
            stretch.before.as_deref().is_none_or(|edge| edge >= before)
                && stretch.from.as_deref().is_none_or(|edge| edge < before)
        })
    }
}

pub(super) enum Trace {
    Notice(AskId, Header),
    Read(AskId, Option<Header>, Turnaround, What, bool, bool),
}

impl Lists {
    pub(super) fn trace(
        &self,
        key: &(Key, AskId),
        event: &Event,
        timing: Option<Turnaround>,
        ahead: bool,
    ) -> Option<Trace> {
        let task = self.tasks.get(key)?;
        match event {
            Event::Notice(id, bytes) => {
                Header::read(bytes).map(|header| Trace::Notice(*id, header))
            }
            Event::Answer(id, answer) => Some(Trace::Read(
                *id,
                answer.as_deref().ok().and_then(Header::read),
                timing?,
                task.what.clone(),
                task.dropped,
                ahead,
            )),
            _ => None,
        }
    }

    pub(super) fn note_trace(&mut self, chat: &Key, trace: Option<Trace>, steps: &[Step]) -> bool {
        let Some(record) = self.by.get_mut(chat) else {
            return false;
        };
        let dropped = |id| {
            steps
                .iter()
                .any(|step| step.chat == *chat && step.output.drop.contains(&id))
        };
        let session = listed_session(chat);
        match trace {
            Some(Trace::Notice(id, header)) if !dropped(id) => {
                let same = record.water.as_ref().is_some_and(|water| water.watch == id);
                if same
                    && !record.water.as_ref().is_some_and(|water| {
                        water.log == header.log && header.after == Some(water.as_of)
                    })
                {
                    return false;
                }
                record.water = Some(Water {
                    watch: id,
                    log: header.log,
                    as_of: header.as_of,
                });
                if !same {
                    record.early.clear();
                }
                let mut copy = false;
                record.early.retain(|early| {
                    if dropped(early.id) { return false }
                    if early.as_of > header.as_of { return true }
                    let waited = early.received.elapsed();
                    if waited >= SLOW {
                        log_line!("chat list: {session}: early read taken as_of={} watch_as_of={} waited_ms={}",
                            early.as_of, header.as_of, waited.as_millis());
                    }
                    copy |= early.ahead;
                    false
                });
                copy
            }
            Some(Trace::Read(
                id,
                header,
                time,
                What::Read { view, entries, of },
                was_dropped,
                ahead,
            )) => {
                let water = record.water.as_ref();
                let status = match (&header, water) {
                    (None, _) => "failed",
                    _ if was_dropped => "late",
                    (Some(header), Some(water)) if header.log != water.log => "other_log",
                    (Some(header), Some(water)) if header.as_of > water.as_of => {
                        record.early.push(Early {
                            id,
                            as_of: header.as_of,
                            received: Instant::now(),
                            ahead,
                        });
                        "early"
                    }
                    (_, Some(_)) if !dropped(id) => "taken",
                    _ => "late",
                };
                if time.wire + time.queue >= SLOW {
                    let number =
                        |n: Option<u64>| n.map_or_else(|| "none".into(), |n| n.to_string());
                    let moved = matches!((&of, &header), (Of::Before(before), Some(header)) if header.moved(before));
                    let direction = match of {
                        Of::Before(_) => "before",
                        Of::From(_) => "from",
                        Of::Around(_) => "around",
                        Of::Entries(_) => "entries",
                    };
                    log_line!(
                        "chat list: {session}: read {view:?} {direction} count={entries} entries={} answer_ms={} queue_ms={} as_of={} watch_as_of={} {status} beginning_moved={moved}",
                        header.as_ref().map_or(0, |header| header.entries.len()),
                        time.wire.as_millis(),
                        time.queue.as_millis(),
                        number(header.as_ref().map(|header| header.as_of)),
                        number(water.map(|water| water.as_of))
                    );
                }
                false
            }
            _ => false,
        }
    }
}

pub(super) fn note_watch(chat: &Key, what: &What, sent: Instant, answer: &[u8]) {
    let elapsed = sent.elapsed();
    if elapsed >= SLOW
        && let What::Watch { view, .. } = what
    {
        log_line!(
            "chat list: {}: watch {view:?} entries={} first_ms={}",
            listed_session(chat),
            Header::read(answer).map_or(0, |header| header.entries.len()),
            elapsed.as_millis()
        );
    }
}
