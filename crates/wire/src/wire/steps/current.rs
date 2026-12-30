//! A computer's current chats at one position in its step feed. The bars
//! are enough for the fleet. They aren't full step records and must not
//! replace the rows that the step log joins to messages.

use std::collections::{BTreeSet, HashSet};

use cortexkit_usage_steps::{Cause, Cursor, StepSource, Verdict};
use serde::{Deserialize, Serialize};

use super::{Bar, Session, Shared, decode};

mod changes;
mod feed;
pub use changes::{Changed, Changes, Hosts, Interval};
pub use feed::{follow, local_offer, paired_operation};

const DEFAULT_BARS: usize = 50;
const MAX_SESSIONS: usize = 200;
const MAX_BARS: usize = 1_000;
const MAX_TOTAL: usize = 10_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Version {
    #[default]
    V1,
    V2,
}

impl Version {
    pub const fn capability(self) -> &'static str {
        match self {
            Self::V1 => "usage-steps-summary/v1",
            Self::V2 => "usage-steps-summary/v2",
        }
    }

    fn parameter(self) -> Option<u8> {
        match self {
            // Older trackers do not recognise the version member at all.
            Self::V1 => None,
            Self::V2 => Some(2),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Request {
    sessions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<u8>,
}

impl Request {
    /// One batch even without session IDs: the empty reply gives the position
    /// the subscribed feed should continue from, not a request for all steps.
    pub fn batches(ids: BTreeSet<String>, bars: usize) -> Vec<Self> {
        let bars = bars.clamp(1, MAX_BARS);
        let count = MAX_SESSIONS.min(MAX_TOTAL / bars);
        let limit = (bars != DEFAULT_BARS).then_some(bars);
        let mut ids = ids.into_iter();
        let mut requests = Vec::new();
        loop {
            let sessions = ids.by_ref().take(count).collect();
            requests.push(Self {
                sessions,
                limit,
                version: None,
            });
            if ids.len() == 0 {
                return requests;
            }
        }
    }

    pub fn with_version(mut self, version: Version) -> Self {
        self.version = version.parameter();
        self
    }

    /// Check the entire selection before taking its position. A missing
    /// session is not the empty row the service sends for a quiet chat.
    pub fn read(&self, bytes: &[u8]) -> Result<Snapshot, String> {
        let reply: Reply = read_reply(bytes)?;
        let mut wanted: HashSet<_> = self.sessions.iter().map(String::as_str).collect();
        let mut sessions = Vec::with_capacity(wanted.len());
        let mut bounds = Vec::with_capacity(wanted.len());
        if reply.newest_ms.is_some() != reply.newest_valid_until_ms.is_some() {
            return Err("incomplete expiry for newest step".into());
        }
        let mut shared = Shared::default();
        for row in reply.sessions {
            if !wanted.remove(row.session.as_str())
                || row.steps.len() > self.limit.unwrap_or(DEFAULT_BARS)
            {
                return Err("unexpected session or step count".into());
            }
            let Some(latest) = row.latest else {
                if row.steps.is_empty() && row.valid_until_ms.is_none() && row.oldest_ms.is_none() {
                    continue;
                }
                return Err("steps without a latest session header".into());
            };
            let (Some(oldest_ms), Some(valid_until_ms)) = (row.oldest_ms, row.valid_until_ms)
            else {
                return Err("missing expiry for current chat".into());
            };
            if row.steps.is_empty()
                || latest.harness.is_empty()
                || oldest_ms > latest.occurred_at_ms
                || latest.model_at_ms.is_some() != latest.model_order.is_some()
                || reply.newest_ms.is_none_or(|ms| ms < latest.occurred_at_ms)
            {
                return Err("inconsistent latest session header".into());
            }
            let mut last = None;
            let mut seen = HashSet::new();
            for step in &row.steps {
                let position = (step.occurred_at_ms, step.order);
                if step.prompt == 0
                    || step.step_ref.is_empty()
                    || step.harness.is_empty()
                    || step.occurred_at_ms < oldest_ms
                    || position > (latest.occurred_at_ms, latest.order)
                    || !seen.insert((step.harness.as_str(), step.step_ref.as_str()))
                    || last.is_some_and(|p| p >= position)
                {
                    return Err("invalid or unordered step in current chat".into());
                }
                last = Some(position);
            }
            let bars = row
                .steps
                .into_iter()
                .map(|step| Bar {
                    step: shared.current_step(&row.session, step),
                })
                .collect();
            bounds.push(Bounds {
                oldest_ms,
                valid_until_ms,
                latest: (latest.occurred_at_ms, latest.order),
                model: latest.model.as_ref().map(|_| {
                    latest
                        .model_at_ms
                        .zip(latest.model_order)
                        .unwrap_or((latest.occurred_at_ms, latest.order))
                }),
            });
            sessions.push(Session {
                session: row.session,
                harness: latest.harness,
                model: latest.model,
                provider: latest.provider,
                bars,
            });
        }
        if !wanted.is_empty() {
            return Err("incomplete selection of current chats".into());
        }
        Ok(Snapshot {
            through: reply.through,
            newest_ms: reply.newest_ms,
            as_of_ms: reply.as_of_ms,
            newest_valid_until_ms: reply.newest_valid_until_ms,
            bounds,
            sessions,
        })
    }
}

#[derive(Debug)]
pub struct Snapshot {
    pub through: Cursor,
    pub as_of_ms: u64,
    pub newest_valid_until_ms: Option<u64>,
    pub newest_ms: Option<u64>,
    pub sessions: Vec<Session>,
    /// One per nonempty session in the same order, including rows the
    /// service needed to decide the header but did not put on the chart.
    pub bounds: Vec<Bounds>,
}

#[derive(Debug)]
pub struct Bounds {
    pub oldest_ms: u64,
    pub valid_until_ms: u64,
    pub latest: (u64, u64),
    pub model: Option<(u64, u64)>,
}

#[derive(Deserialize)]
struct Reply {
    through: Cursor,
    as_of_ms: u64,
    newest_valid_until_ms: Option<u64>,
    // Absent if the computer has no retained steps at all.
    newest_ms: Option<u64>,
    sessions: Vec<Selected>,
}

#[derive(Deserialize)]
struct Selected {
    session: String,
    oldest_ms: Option<u64>,
    valid_until_ms: Option<u64>,
    latest: Option<Latest>,
    steps: Vec<Mini>,
}

#[derive(Deserialize)]
struct Latest {
    harness: String,
    occurred_at_ms: u64,
    order: u64,
    model_at_ms: Option<u64>,
    model_order: Option<u64>,
    model: Option<String>,
    provider: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Mini {
    pub harness: String,
    pub step_ref: String,
    pub source: StepSource,
    pub occurred_at_ms: u64,
    pub order: u64,
    pub prompt: u64,
    pub cache_read: Option<u64>,
    // Omitted for a step without estimated counts.
    #[serde(default)]
    pub estimated: Vec<String>,
    pub verdict: Verdict,
    #[serde(flatten)]
    pub(super) detail: Detail,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct Detail {
    pub turn: Option<String>,
    pub service_tier_applied: Option<String>,
    pub service_tier_served: Option<String>,
    pub cause: Option<Cause>,
    pub view_version: Option<u64>,
}

fn read_reply<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    decode(bytes).map_err(|error| {
        crate::wire::result_or_bare(bytes)
            .ok()
            .and_then(|value| {
                super::refusal(&value).map(|(code, message)| format!("{code}: {message}"))
            })
            .unwrap_or_else(|| error.to_string())
    })
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod v2_preview;
