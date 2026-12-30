//! Reading a fleet filing's own list again after an answer whose reply
//! proved nothing: a Decline that was lost or came back doubtful, or a
//! vault commit or choice on this computer whose outcome nobody can know.
//!
//! The read is the ordinary pending list (`consent.list_pending`, with the
//! list's own features), page by page, over the route the filing was
//! served on and never another. It sends nothing and frees nothing: what
//! it can tell is only whether the original filing still waits there, or
//! is gone from it. A [`Fold`] takes the pages in order; the app issues
//! each one over that route and checks, before it asks for a page and
//! after each one comes back, that the route and its generation are still
//! the ones the read started on.
//!
//! - **Pending**: the filing is listed once, exactly as it was served.
//! - **Absent**: every page was read whole, the list ended, no record
//!   carries the card's id, and the read declared `secret-use-envelope`.
//!   A list read without that feature hides fleet cards, so their absence
//!   from it proves nothing.
//! - **Unknown**: anything else. A record under the id that is another
//!   filing, two records under the id anywhere in the list, a page that
//!   can't be read whole, a repeated continuation, too many pages, a read
//!   that ran too long, or a failed call.

use std::sync::Arc;

use serde_json::{Map, Value};
use subc_client_rs::CallError;

use super::Filing;
use crate::wire::consent::{CHOICES_FEATURE, Features, UniqueJson, features_on};

/// The feature a list must declare for its silence about a fleet card to
/// mean anything: without it the service leaves fleet cards out.
pub const ENVELOPE_FEATURE: &str = "secret-use-envelope";

/// The most pages one read takes before it gives up knowing.
pub const MOST_PAGES: usize = 64;

/// The longest one read may run, from its first page asked to its last
/// page read, on the app's clock: the limit one list call has.
pub const MOST_MS: i64 = 20_000;

/// The filing a read looks for: the card's id and the filing exactly as
/// Approvals served it when the answer was made.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    card: String,
    filing: Arc<Filing>,
}

impl Target {
    pub fn new(card: &str, filing: &Filing) -> Self {
        Self {
            card: card.to_owned(),
            filing: Arc::new(filing.clone()),
        }
    }

    pub fn card(&self) -> &str {
        &self.card
    }

    /// The card's round as the app numbers it: an omitted one is the
    /// initial filing's zero.
    pub fn round(&self) -> u64 {
        self.filing
            .round()
            .and_then(Value::as_u64)
            .unwrap_or_default()
    }

    /// Whether `filing` is the one this read looks for.
    pub fn is(&self, filing: &Filing) -> bool {
        *self.filing == *filing
    }
}

/// What a read of the filing's list could tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readback {
    /// The original filing still waits, listed once and unchanged.
    Pending,
    /// The original filing is gone from a list read whole.
    Absent,
    /// Nothing can be told for sure.
    Unknown,
}

/// What the read does next.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Ask for the next page with these parameters.
    Page(Value),
    /// The read is over.
    Done(Readback),
}

/// One read of a filing's list, a page at a time.
#[derive(Debug)]
pub struct Fold {
    target: Target,
    features: Vec<&'static str>,
    started_at_ms: i64,
    pages: usize,
    continuations: Vec<Value>,
    /// The records under the card's id so far, and whether the one seen
    /// was the original filing waiting.
    found: usize,
    original: bool,
}

impl Fold {
    /// A read for `target` started at `now_ms` on the app's clock, with the
    /// list's own features.
    pub fn new(target: Target, now_ms: i64, features: Features) -> Self {
        Self::declaring(target, now_ms, &features_on(features))
    }

    /// A read declaring `features` in place of the list's own: only tests
    /// read a list with other features, to show what a list that leaves
    /// `secret-use-envelope` out can't prove.
    #[cfg(any(test, feature = "test-support"))]
    pub fn declaring_for_tests(target: Target, now_ms: i64, features: &[&'static str]) -> Self {
        Self::declaring(target, now_ms, features)
    }

    fn declaring(target: Target, now_ms: i64, features: &[&'static str]) -> Self {
        Self {
            target,
            features: features.to_vec(),
            started_at_ms: now_ms,
            pages: 0,
            continuations: Vec::new(),
            found: 0,
            original: false,
        }
    }

    pub fn target(&self) -> &Target {
        &self.target
    }

    /// Whether the read declares what Approvals needs to list such a card.
    fn lists_the_filing(&self) -> bool {
        self.features.contains(&ENVELOPE_FEATURE)
            && (!self.target.filing.offers_choice() || self.features.contains(&CHOICES_FEATURE))
    }

    /// The parameters of the first page.
    pub fn first(&self) -> Value {
        self.params(None)
    }

    fn params(&self, continuation: Option<&Value>) -> Value {
        let mut params = serde_json::json!({ "clientFeatures": self.features });
        if let Some(next) = continuation {
            params["continuation"] = next.clone();
        }
        params
    }

    /// Takes the reply to the page last asked for, as it came back at
    /// `now_ms`, and says what comes next.
    pub fn page(&mut self, reply: &Result<Vec<u8>, CallError>, now_ms: i64) -> Step {
        self.pages += 1;
        let in_time =
            now_ms >= self.started_at_ms && now_ms.saturating_sub(self.started_at_ms) < MOST_MS;
        let Some((records, next)) = reply.as_ref().ok().and_then(|body| page_of(body)) else {
            return Step::Done(Readback::Unknown);
        };
        if !in_time {
            return Step::Done(Readback::Unknown);
        }
        for record in &records {
            let Some(id) = record
                .get("elicitationId")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
            else {
                // A record whose id can't be read may be this filing.
                return Step::Done(Readback::Unknown);
            };
            if id == self.target.card {
                self.found += 1;
                let record = Value::Object(record.clone());
                self.original = record.get("state").and_then(Value::as_str) == Some("pending")
                    && Filing::read(&record).is_some_and(|filing| self.target.is(&filing));
            }
        }
        match next {
            Some(next) => {
                if self.continuations.contains(&next) || self.pages >= MOST_PAGES {
                    return Step::Done(Readback::Unknown);
                }
                self.continuations.push(next.clone());
                Step::Page(self.params(Some(&next)))
            }
            None => Step::Done(match (self.found, self.original) {
                (0, _) if self.lists_the_filing() => Readback::Absent,
                (1, true) => Readback::Pending,
                _ => Readback::Unknown,
            }),
        }
    }
}

/// A page's records, in order, and the continuation that reads the next.
type Page = (Vec<Map<String, Value>>, Option<Value>);

/// A page's records and its continuation, when the page reads whole: an
/// object, bare or inside the one `result` member, with no member repeated
/// at any depth, a `records` array of objects, at most a string revision,
/// no `unchanged: true`, and nothing else.
fn page_of(body: &[u8]) -> Option<Page> {
    let UniqueJson(outer) = serde_json::from_slice(body).ok()?;
    let mut page = match outer {
        Value::Object(fields) => fields,
        _ => return None,
    };
    if let Some(result) = page.remove("result") {
        if !page.is_empty() {
            return None;
        }
        page = match result {
            Value::Object(fields) => fields,
            _ => return None,
        };
    }
    let known = page.keys().all(|key| {
        matches!(
            key.as_str(),
            "records" | "continuation" | "revision" | "unchanged"
        )
    });
    if !known
        || page
            .get("revision")
            .is_some_and(|revision| !revision.is_string())
        || page
            .get("unchanged")
            .is_some_and(|unchanged| unchanged != &Value::Bool(false))
    {
        return None;
    }
    let records = match page.remove("records")? {
        Value::Array(records) => records
            .into_iter()
            .map(|record| match record {
                Value::Object(fields) => Some(fields),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?,
        _ => return None,
    };
    let next = page.remove("continuation").filter(|next| !next.is_null());
    Some((records, next))
}
