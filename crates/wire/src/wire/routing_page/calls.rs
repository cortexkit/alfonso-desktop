//! The page's requests and how they are sent. They go to this computer's
//! own AI Model Routing module by its id, never to whichever module
//! provides routing at the moment, and never to a paired computer. None of
//! them saves, reserves or runs anything, so asking again is always safe.

use std::fmt;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use subc_client_rs::{CallError, SubcConsumer};

use super::{Base, Change, Edits, InvalidReason, Number, Page, Simulation, SuggestedChange};
use crate::wire::account_choices::Category;
use crate::wire::{self, Op, Request, call_options, ladder_choices, request, result_or_bare};

/// The settings a request is about: the saved ones and the edits on top.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Draft {
    pub base: Base,
    pub edits: Edits,
}

/// The change a request adds to a draft: one of this page's own, or one
/// routing offered.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum AskedChange {
    Own(Change),
    Suggested(SuggestedChange),
}

/// What `route.settings_page` is asked for.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum PageQuery {
    /// The page as saved, asked for with `{}`.
    Saved {},
    /// The page as a draft would leave it.
    Draft(Draft),
    /// The same after one more change, which routing adds to the edits.
    Change {
        #[serde(flatten)]
        draft: Draft,
        change: AskedChange,
    },
}

impl PageQuery {
    pub fn request(&self) -> Request {
        request(Op::RoutingSettingsPage, self)
    }
}

/// What `route.settings_simulate` is asked for: one job of a task, under
/// the settings the page shows.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SimulationQuery {
    #[serde(flatten)]
    pub draft: Draft,
    pub task: String,
    pub iq: Number,
    pub eq: Number,
    /// The plans to treat as out of quota, by id.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub out_of_quota: Vec<String>,
}

impl SimulationQuery {
    pub fn request(&self) -> Request {
        request(Op::RoutingSettingsSimulate, self)
    }
}

pub async fn read_page(consumer: &SubcConsumer, query: &PageQuery) -> Result<Page, Failure> {
    read_page_by(query, |request| send(consumer, request)).await
}

/// [`read_page`] over any way of sending the request, so that a test can
/// answer with a recorded reply.
pub async fn read_page_by<R>(
    query: &PageQuery,
    send: impl FnOnce(Request) -> R,
) -> Result<Page, Failure>
where
    R: Future<Output = Result<Vec<u8>, CallError>>,
{
    let bytes = send(query.request())
        .await
        .map_err(|error| Failure::of_call(&error))?;
    page_reply(&bytes)
}

pub async fn read_simulation(
    consumer: &SubcConsumer,
    query: &SimulationQuery,
) -> Result<Simulation, Failure> {
    read_simulation_by(query, |request| send(consumer, request)).await
}

/// [`read_simulation`] over any way of sending the request.
pub async fn read_simulation_by<R>(
    query: &SimulationQuery,
    send: impl FnOnce(Request) -> R,
) -> Result<Simulation, Failure>
where
    R: Future<Output = Result<Vec<u8>, CallError>>,
{
    let bytes = send(query.request())
        .await
        .map_err(|error| Failure::of_call(&error))?;
    simulation_reply(&bytes)
}

/// The models and thinking levels a task's order can hold. The page asks
/// the same module as for everything else on it, unlike
/// [`ladder_choices::Query::read`], which asks whichever provides routing.
pub async fn read_choices(
    consumer: &SubcConsumer,
    query: &ladder_choices::Query,
) -> Result<ladder_choices::Choices, ladder_choices::Failure> {
    read_choices_by(query, |request| send(consumer, request)).await
}

/// [`read_choices`] over any way of sending the request.
pub async fn read_choices_by<R>(
    query: &ladder_choices::Query,
    send: impl FnOnce(Request) -> R,
) -> Result<ladder_choices::Choices, ladder_choices::Failure>
where
    R: Future<Output = Result<Vec<u8>, CallError>>,
{
    let bytes = send(request(Op::RoutingLadderChoices, query))
        .await
        .map_err(|error| match error {
            CallError::Module(refusal) => ladder_choices::Failure::Refused(refusal.code),
            _ => ladder_choices::Failure::Unreachable,
        })?;
    let module = Op::RoutingLadderChoices.module();
    ladder_choices::Query::accept(module, module, &bytes)
}

/// Sends a request to the module it names, over this computer's own link.
async fn send(
    consumer: &SubcConsumer,
    (target, identity, body): Request,
) -> Result<Vec<u8>, CallError> {
    wire::call(consumer, target, identity, body, call_options()).await
}

/// The page in a `route.settings_page` success body.
pub fn page_reply(bytes: &[u8]) -> Result<Page, Failure> {
    let page: Page = decode(bytes)?;
    if !page.edits.is_empty() && page.changes.is_none() {
        return Err(Failure::Malformed(Malformed::NoChanges));
    }
    Ok(page)
}

/// The answer in a `route.settings_simulate` success body.
pub fn simulation_reply(bytes: &[u8]) -> Result<Simulation, Failure> {
    decode(bytes)
}

/// A live reply is `{"result": …}`, and a sample is the bare result.
fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Failure> {
    result_or_bare(bytes)
        .and_then(serde_json::from_value)
        .map_err(|error| Failure::Malformed(Malformed::Shape(error.classify().into())))
}

/// Why a request got no answer the page can use. The words are for the log:
/// they quote neither the reply nor the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The saved settings are no longer the ones the request started from.
    /// Holds the current ones, where routing named them.
    SettingsChanged(Option<Base>),
    /// Routing can't make this change. The draft is as it was.
    InvalidChange(Option<InvalidReason>),
    /// Routing refused with another code.
    Refused(String),
    /// The call didn't reach routing, or no answer came.
    Unreachable,
    /// The reply doesn't have the shape of one.
    Malformed(Malformed),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Malformed {
    /// The JSON is broken, or a member is missing or has another type. Only
    /// the kind of error is kept, since its text can quote the reply.
    Shape(Category),
    /// Edits without a word about what they change.
    NoChanges,
}

impl Failure {
    /// A call that ended without a success body.
    pub fn of_call(error: &CallError) -> Self {
        let CallError::Module(refusal) = error else {
            return Self::Unreachable;
        };
        let detail = |member: &str| refusal.detail.as_ref()?.get(member);
        match refusal.code.as_str() {
            "settings_changed" => {
                Self::SettingsChanged(detail("base").and_then(|base| Base::deserialize(base).ok()))
            }
            "invalid_change" => Self::InvalidChange(
                detail("reason").and_then(|reason| InvalidReason::deserialize(reason).ok()),
            ),
            code => Self::Refused(code.to_owned()),
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SettingsChanged(_) => f.write_str("the settings changed since they were read"),
            Self::InvalidChange(Some(reason)) => {
                write!(f, "routing can’t make the change ({})", reason.code())
            }
            Self::InvalidChange(None) => f.write_str("routing can’t make the change"),
            Self::Refused(code) => write!(f, "routing refused the request ({code})"),
            Self::Unreachable => f.write_str("routing gave no answer"),
            Self::Malformed(why) => write!(f, "a reply this app cannot read: {why:?}"),
        }
    }
}
