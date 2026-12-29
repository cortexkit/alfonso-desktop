//! The model choices open in Settings read this computer's AI Model Routing
//! for the models of one task or both its runners, once for each attempt a
//! choice starts, by opening or by Try again, and never again for that
//! attempt. A choice that closes or starts again stops the reads it no
//! longer waits for. The models' names come through the app's one cache of
//! model names, in its bounded batches, while a choice offers the models.
//! A window that only looks asks for neither.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use alfonso_core::panes::settings::models::{RUNNERS, Settled};
use alfonso_core::wire::ladder_choices::{Choices, Query};
use alfonso_core::wire::model_names::Names;
use alfonso_core::wire::voice::engines::Engines;
use tokio::task::AbortHandle;

use super::{Data, Demand, Driver, Live, Request};
use crate::shown::Shown;

/// A setting with a closed list of voice models needs only their readiness,
/// never the language models of either chat runner.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Runners,
    Task(String),
    Speech,
}

/// One answer for an attempt, until the window whose choice
/// started the attempt takes it.
#[derive(Clone, Debug)]
pub(crate) struct Answer {
    pub(crate) attempt: u64,
    pub(crate) list: List,
}

#[derive(Clone, Debug)]
pub(crate) enum List {
    Runner(&'static str, Settled),
    Task(Option<Choices>),
    Speech(Option<Engines>),
}

/// What the driver keeps of the reads: which attempts have been asked
/// about, and the requests still running.
#[derive(Default)]
pub(super) struct Reads {
    /// Every attempt whose requests went out. An attempt is asked about
    /// once, however long or often a window waits for it.
    sent: BTreeSet<u64>,
    /// The requests sent for each attempt, so those of a choice that
    /// closed or started again can be stopped.
    running: BTreeMap<u64, Vec<AbortHandle>>,
}

impl Reads {
    /// Stops every request still running.
    pub(super) fn stop(&mut self) {
        for task in std::mem::take(&mut self.running).into_values().flatten() {
            task.abort();
        }
    }

    pub(super) fn running(&mut self, attempt: u64, task: AbortHandle) {
        self.running.entry(attempt).or_default().push(task);
    }
}

/// What has come back and not yet been taken: Routing's answers, and the
/// names read for the models offered.
#[derive(Default)]
pub(super) struct Inbox {
    answers: Vec<Answer>,
    /// A batch of names is being read for a choice.
    naming: bool,
    named: Option<Result<Names, String>>,
}

impl Inbox {
    /// The connection changed: an answer over the old one is for a choice
    /// that closes with it.
    pub(super) fn disconnect(&mut self) {
        self.answers.clear();
    }
}

/// Routing's answer about `runner` for `attempt`. It waits for the window
/// whose choice started the attempt; any other is dropped there.
pub(crate) fn take_model_offers(
    data: &mut Data,
    attempt: u64,
    runner: &'static str,
    settled: Settled,
) {
    Shown::quiet(&mut data.settings_reads)
        .model_offers
        .answers
        .push(Answer {
            attempt,
            list: List::Runner(runner, settled),
        });
}

pub(crate) fn take_task_models(data: &mut Data, attempt: u64, list: Option<Choices>) {
    Shown::quiet(&mut data.settings_reads)
        .model_offers
        .answers
        .push(Answer {
            attempt,
            list: List::Task(list),
        });
}

pub(crate) fn take_speech_models(data: &mut Data, attempt: u64, list: Option<Engines>) {
    Shown::quiet(&mut data.settings_reads)
        .model_offers
        .answers
        .push(Answer {
            attempt,
            list: List::Speech(list),
        });
}

/// The answer to the batch of names asked for the models offered.
pub(crate) fn take_model_names(data: &mut Data, reply: Result<Names, String>) {
    Shown::quiet(&mut data.settings_reads).model_offers.named = Some(reply);
}

impl Driver {
    /// Every answer from Routing not yet taken, for the windows' choices
    /// to take those of their own attempts.
    pub(crate) fn take_model_answers(data: &mut Data) -> Vec<Answer> {
        if data.settings_reads.model_offers.answers.is_empty() {
            return Vec::new();
        }
        std::mem::take(&mut Shown::quiet(&mut data.settings_reads).model_offers.answers)
    }

    /// Sends the requests of each attempt a window waits for that haven't
    /// gone out, stops those no window waits for, and reads the next batch
    /// of names. Asks for the poll again at once while an answer waits for
    /// its window.
    pub(super) fn poll_model_offers(
        &mut self,
        live: Option<&Live>,
        data: &mut Data,
        demand: &Demand,
        linked: bool,
        now: Instant,
    ) -> Option<Duration> {
        let waited = demand.model_offers();
        let ended: Vec<u64> = self
            .offers
            .running
            .keys()
            .filter(|attempt| !waited.contains_key(attempt))
            .copied()
            .collect();
        for attempt in ended {
            for task in self.offers.running.remove(&attempt).unwrap_or_default() {
                task.abort();
            }
        }
        if linked {
            for (attempt, source) in waited {
                if !self.offers.sent.insert(attempt) {
                    continue;
                }
                match source {
                    Source::Task(consumer) => self.send(
                        live,
                        Request::TaskModels {
                            attempt,
                            query: Query {
                                consumer: consumer.to_owned(),
                            },
                        },
                    ),
                    Source::Speech => self.send(live, Request::SpeechModels { attempt }),
                    Source::Runners => {
                        for runner in RUNNERS {
                            self.send(live, Request::ModelOffers { attempt, runner });
                        }
                    }
                }
            }
        }
        let named = self.poll_model_names(live, data, demand, linked, now);
        let waiting = !data.settings_reads.model_offers.answers.is_empty();
        (waiting || named).then_some(Duration::ZERO)
    }

    /// Takes the last batch of names into the app's cache, and asks for
    /// the next while a choice offers models the cache hasn't named. The
    /// cache asks for each model once, at most 64 at a time, and after a
    /// batch fails waits before it asks again. Says whether names came.
    fn poll_model_names(
        &mut self,
        live: Option<&Live>,
        data: &mut Data,
        demand: &Demand,
        linked: bool,
        now: Instant,
    ) -> bool {
        let mut named = false;
        if data.settings_reads.model_offers.named.is_some() {
            let inbox = &mut Shown::quiet(&mut data.settings_reads).model_offers;
            inbox.naming = false;
            if let Some(reply) = inbox.named.take() {
                if let Err(why) = &reply {
                    alfonso_core::log_line!("settings: model names: {why}");
                }
                named = data.finish_model_names(reply, now);
            }
        }
        if !linked || data.settings_reads.model_offers.naming {
            return named;
        }
        let wanted = demand.model_names();
        if wanted.is_empty() {
            return named;
        }
        if let Some(batch) = data.begin_model_names(&wanted, now) {
            Shown::quiet(&mut data.settings_reads).model_offers.naming = true;
            self.send(live, Request::ModelNames(batch));
        }
        named
    }
}

#[cfg(test)]
tests_in! { source: mod tests; }
