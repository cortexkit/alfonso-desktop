//! The models Settings offers for a setting that names models: the exact
//! provider and model pairs this computer's AI Model Routing lists for its
//! two runners, read afresh for each opening of the choice and each Try
//! again, and what the choice shows once both have answered.
//!
//! Only Routing's own lists count. The model catalog lists far more models
//! than this computer can run, and some models Routing lists have no entry
//! in it, so the catalog is never used to add, remove or stand in for a
//! choice, not even when Routing can't answer.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

use crate::wire::head_model::{self, Billing, Choices, ChoicesError};
use crate::wire::{model_names, out_of_reach};

/// The module id of AI Model Routing, which lists the models each runner
/// may use; [`out_of_reach`] names it by this id.
pub const ROUTING_MODULE: &str = "striatum";

/// The runners Settings asks Routing about, in the order their failures
/// are reported. Routing is asked about both every time: nothing this app
/// holds proves that a runner is missing from this computer.
pub const RUNNERS: [&str; 2] = ["broca", "thalamus-harness"];

/// What the list says while a request of the attempt is unanswered.
pub const LOADING: &str = "Loading models\u{2026}";
/// What the list says when Routing answered for both runners and listed
/// nothing usable for either.
pub const NO_MODELS: &str = "No models available on this computer.";
/// The note over a list that holds only the models of the runners Routing
/// answered for.
pub const SOME_UNCHECKED: &str = "Some models couldn\u{2019}t be checked.";
/// Why there is no list when Routing answered but gave nothing usable: it
/// refused, sent a reply this app can't read, answered about another
/// runner, or listed only rows that name no model properly.
pub const UNUSABLE: &str = "AI Model Routing couldn\u{2019}t provide the model list.";

/// One model Settings may offer: a provider and model pair exactly as
/// Routing spells them, and how using it is paid for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub provider: String,
    pub model: String,
    /// Known only when every listing of this exact pair in the attempt says
    /// the same; otherwise [`Billing::Unknown`].
    pub billing: Billing,
}

impl Offer {
    /// What a setting stores for this model, as a value or as a key: the
    /// provider, a slash, then the model unchanged. A model whose own name
    /// starts with its provider keeps both, so `p` with `m` and `p` with
    /// `p/m` stay two different values.
    pub fn value(&self) -> String {
        format!("{}/{}", self.provider, self.model)
    }

    /// The id to look the model's name up by in the model catalog. Two
    /// different pairs can share it, so it is only ever used for names,
    /// never to tell offers apart or to write a setting.
    pub fn name_id(&self) -> String {
        model_names::id(&self.model, Some(&self.provider))
    }
}

pub use head_model::usable;

/// Why one runner's list could not be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Routing could not be asked or did not answer in time. The words for
    /// the person, from [`out_of_reach`].
    Unreached(String),
    /// Routing refused. Its message went to the log.
    Refused,
    /// Routing's reply could not be read. The decoder's words went to the
    /// log.
    Unreadable,
    /// Routing answered about a different runner than the one asked for.
    OtherRunner,
    /// Routing listed models, but none named a model properly.
    NoUsableRows,
}

/// How one runner's request ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Settled {
    /// Routing answered. The usable rows, as it listed them; empty when it
    /// lists nothing for the runner.
    Listed(Vec<Offer>),
    Failed(Failure),
}

/// One runner's read as Settings uses it: Routing's list checked against
/// the runner asked for and against [`usable`]. Refusal messages and
/// decoder words are written to the log, never shown.
pub fn settle(runner: &str, read: Result<Choices, ChoicesError>) -> Settled {
    let choices = match read {
        Ok(choices) => choices,
        Err(ChoicesError::Unreached(error)) => {
            return Settled::Failed(Failure::Unreached(out_of_reach(ROUTING_MODULE, &error)));
        }
        Err(ChoicesError::Refused(refusal)) => {
            crate::log_line!(
                "{ROUTING_MODULE}: model list for {runner} refused: code={:?} message={:?}",
                refusal.code,
                refusal.message
            );
            return Settled::Failed(Failure::Refused);
        }
        Err(ChoicesError::Unreadable(words)) => {
            crate::log_line!("{ROUTING_MODULE}: model list for {runner}: {words}");
            return Settled::Failed(Failure::Unreadable);
        }
    };
    if choices.runner_module != runner {
        crate::log_line!(
            "{ROUTING_MODULE}: model list asked for {runner} answered for {:?}",
            choices.runner_module
        );
        return Settled::Failed(Failure::OtherRunner);
    }
    let listed = choices.models.len();
    let offers: Vec<Offer> = choices
        .models
        .into_iter()
        .filter(|choice| usable(&choice.provider, &choice.model))
        .map(|choice| Offer {
            provider: choice.provider,
            model: choice.model,
            billing: choice.billing,
        })
        .collect();
    if offers.len() < listed {
        crate::log_line!(
            "{ROUTING_MODULE}: model list for {runner}: skipped {} of {listed} rows that name no model properly",
            listed - offers.len()
        );
    }
    if listed > 0 && offers.is_empty() {
        return Settled::Failed(Failure::NoUsableRows);
    }
    Settled::Listed(offers)
}

/// The request Routing is sent for `runner`: the runner alone, with no
/// harness, so Routing lists everything the runner can run.
pub fn params(runner: &str) -> Value {
    serde_json::json!({ "runner_module": runner })
}

/// Reads one runner's list through a supplied sender.
pub async fn read_runner_using<F, Fut>(runner: &str, call: F) -> Settled
where
    F: FnMut(Value) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<u8>, CallError>>,
{
    settle(
        runner,
        head_model::read_choices_typed_using(runner, None, call).await,
    )
}

/// Reads one runner's list from this computer's Routing, within the usual
/// deadline of a Routing call.
pub async fn read_runner(consumer: &SubcConsumer, runner: &str) -> Settled {
    settle(
        runner,
        head_model::read_choices_typed(consumer, runner, None).await,
    )
}

/// Reads both runners' lists at once through a supplied sender, one
/// request each, in the order of [`RUNNERS`].
pub async fn read_all_using<F, Fut>(call: F) -> [Settled; 2]
where
    F: Fn(Value) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<u8>, CallError>>,
{
    let [first, second] = RUNNERS;
    let (a, b) = tokio::join!(
        read_runner_using(first, &call),
        read_runner_using(second, &call)
    );
    [a, b]
}

/// Reads both runners' lists from this computer's Routing at once.
pub async fn read_all(consumer: &SubcConsumer) -> [Settled; 2] {
    let [first, second] = RUNNERS;
    let (a, b) = tokio::join!(read_runner(consumer, first), read_runner(consumer, second));
    [a, b]
}

/// What the list of models shows for an attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome<'a> {
    /// A request is still unanswered: [`LOADING`], and nothing to pick.
    Loading,
    /// Every request was answered with a list, and these are the models.
    Listed(&'a [Offer]),
    /// Some request failed; these are the models of the ones that answered,
    /// under [`SOME_UNCHECKED`].
    Partial(&'a [Offer]),
    /// No usable model, and some request failed: the reason to show.
    Failed(&'a str),
    /// Both runners were answered and neither lists a usable model:
    /// [`NO_MODELS`].
    NoModels,
}

/// Where attempt ids come from: one counter for the whole app, so an id
/// never repeats, even across two windows or a closed and reopened choice.
static NEXT_ATTEMPT: AtomicU64 = AtomicU64::new(1);

/// One attempt at listing the models: the two requests started together on
/// opening the choice or on Try again, and their answers. A new attempt
/// replaces the old one whole, so nothing an earlier attempt listed comes
/// back, and an answer carrying an earlier attempt's id is dropped.
#[derive(Debug)]
pub struct Attempt {
    id: u64,
    settled: [Option<Settled>; 2],
    /// Worked out once both requests have settled.
    offers: Vec<Offer>,
    reason: Option<String>,
}

impl Attempt {
    /// A new attempt, with neither request answered. Its id goes with both
    /// requests and comes back with their answers.
    pub fn start() -> Self {
        Self {
            id: NEXT_ATTEMPT.fetch_add(1, Ordering::Relaxed),
            settled: [None, None],
            offers: Vec::new(),
            reason: None,
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    /// Takes `runner`'s answer for attempt `id`. An answer for another
    /// attempt, for a runner not asked, or for a runner already answered
    /// changes nothing; the return says whether this one counted.
    pub fn settle(&mut self, id: u64, runner: &str, settled: Settled) -> bool {
        let Some(at) = RUNNERS.iter().position(|r| *r == runner) else {
            return false;
        };
        if id != self.id || self.settled[at].is_some() {
            return false;
        }
        self.settled[at] = Some(settled);
        if self.settled.iter().all(Option::is_some) {
            self.offers = merge(self.settled.iter().flatten());
            self.reason = reason(self.settled.iter().flatten()).map(str::to_owned);
        }
        true
    }

    /// Whether every request of the attempt has been answered, refused or
    /// run out of time. Nothing may be picked before.
    pub fn settled(&self) -> bool {
        self.settled.iter().all(Option::is_some)
    }

    /// The models offered, by provider then model; empty until the attempt
    /// has settled.
    pub fn offers(&self) -> &[Offer] {
        &self.offers
    }

    /// The offer for the exact pair, if this attempt offers it.
    pub fn offer(&self, provider: &str, model: &str) -> Option<&Offer> {
        self.offers
            .binary_search_by(|offer| {
                (offer.provider.as_str(), offer.model.as_str()).cmp(&(provider, model))
            })
            .ok()
            .map(|at| &self.offers[at])
    }

    pub fn outcome(&self) -> Outcome<'_> {
        if !self.settled() {
            return Outcome::Loading;
        }
        match (&self.reason, self.offers.is_empty()) {
            (None, false) => Outcome::Listed(&self.offers),
            (Some(_), false) => Outcome::Partial(&self.offers),
            (Some(reason), true) => Outcome::Failed(reason),
            (None, true) => Outcome::NoModels,
        }
    }
}

/// Every usable pair the answered runners list, once each, by provider then
/// model as the model dialog orders routing's list. A pair listed more than
/// once keeps its billing only where every listing agrees.
fn merge<'a>(settled: impl Iterator<Item = &'a Settled>) -> Vec<Offer> {
    let mut pairs: BTreeMap<(&str, &str), Billing> = BTreeMap::new();
    for offer in settled.flat_map(|settled| match settled {
        Settled::Listed(offers) => offers.as_slice(),
        Settled::Failed(_) => &[],
    }) {
        pairs
            .entry((&offer.provider, &offer.model))
            .and_modify(|billing| {
                if *billing != offer.billing {
                    *billing = Billing::Unknown;
                }
            })
            .or_insert(offer.billing);
    }
    pairs
        .into_iter()
        .map(|((provider, model), billing)| Offer {
            provider: provider.to_owned(),
            model: model.to_owned(),
            billing,
        })
        .collect()
}

/// Why some request failed, in words for the person, or None when none
/// did. A runner that could not be reached says so first, the first runner
/// of [`RUNNERS`] before the second, so the words never depend on which
/// answer came first; any other failure reads as [`UNUSABLE`].
fn reason<'a>(settled: impl Iterator<Item = &'a Settled> + Clone) -> Option<&'a str> {
    let failures = settled.filter_map(|settled| match settled {
        Settled::Failed(failure) => Some(failure),
        Settled::Listed(_) => None,
    });
    let unreached = failures.clone().find_map(|failure| match failure {
        Failure::Unreached(words) => Some(words.as_str()),
        _ => None,
    });
    unreached.or_else(|| failures.clone().next().map(|_| UNUSABLE))
}

#[cfg(test)]
mod tests;
