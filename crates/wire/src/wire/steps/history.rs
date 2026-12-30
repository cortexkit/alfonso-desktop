//! Astrocyte's stored step history for a single harness session.

use std::collections::HashMap;

use cortexkit_usage_steps::{Cause, Verdict, feed_host_for_harness};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use subc_client_rs::CallError;

use super::{Bar, Shared};
use crate::wire::{
    Op, call_options, conn::Conn, out_of_reach, read_refusal, request, residence, result_or_bare,
};

mod bars;
mod compact;
mod loaded;
#[cfg(test)]
mod tests;

pub use bars::{BarPage, BarsRequest};
pub use compact::{Compact, CompactAnswer, CompactRead};
pub use loaded::{Edge, Loaded};

/// How many of the newest steps the first read asks for.
const NEWEST: u16 = 1_000;
/// How many steps each read of older ones asks for.
pub const PAGE: u16 = 200;
/// The harness name Model Runner's chats go by. It is a runner of its own,
/// so the feed's list of harness programs doesn't have it.
const MODEL_RUNNER: &str = "broca";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Session {
    pub harness: String,
    pub session: String,
}

impl Session {
    /// Astrocyte names both OpenCode variants by the same harness.
    pub fn for_home(home: &residence::Session) -> Option<Self> {
        Self::for_chat(&home.harness, home.session.as_deref()?)
    }

    /// The same for a chat named by its harness and id, as a paired
    /// computer's sessions watch names an Alfonso's home there.
    pub fn for_chat(harness: &str, session: &str) -> Option<Self> {
        let harness = match harness {
            MODEL_RUNNER => MODEL_RUNNER,
            other => feed_host_for_harness(other)?,
        };
        Some(Self {
            harness: harness.into(),
            session: Some(session).filter(|id| !id.is_empty())?.to_owned(),
        })
    }

    pub fn matches_home(&self, home: &residence::Session) -> bool {
        Self::for_home(home).as_ref() == Some(self)
    }

    fn params(&self, before: Option<i64>) -> Params<'_> {
        Params {
            harness: &self.harness,
            session: &self.session,
            limit: if before.is_some() { PAGE } else { NEWEST },
            before_cursor: before,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Params<'a> {
    pub harness: &'a str,
    pub session: &'a str,
    pub limit: u16,
    /// The cursor of the oldest step held, to be given the steps before it.
    /// Left out of the first read: a Spending Tracker that doesn't know the
    /// member refuses the whole request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before_cursor: Option<i64>,
}

/// A claim on one read, distinct from an older read for the same home after
/// a window leaves and returns or the connection is restored.
#[derive(Debug, Eq, PartialEq)]
pub struct Read {
    pub agent: String,
    pub session: Session,
    /// The cursor older steps are read before; none for the newest steps.
    before: Option<i64>,
    serial: u64,
}

impl Read {
    /// The Alfonso whose steps it reads.
    pub fn agent(&self) -> &str {
        &self.agent
    }

    pub fn request(&self) -> crate::wire::Request {
        request(Op::UsageCacheSteps, &self.session.params(self.before))
    }

    pub async fn fetch(&self, conn: &Conn) -> Result<Reply, Refusal> {
        ask(conn, &self.session, self.before).await
    }
}

/// Why no steps came. The two refusals an older Spending Tracker gives to
/// what it doesn't know yet are told apart from a read that failed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Refusal {
    /// It stores no steps under the harness asked for.
    UnknownHarness(String),
    /// It couldn't read the request: it doesn't know one of its members.
    Malformed(String),
    Failed(String),
}

impl Refusal {
    fn of(code: &str, message: &str) -> Self {
        let words = read_refusal("astrocyte", "the model steps", code, message, false, None);
        match code {
            "unknown_harness" => Self::UnknownHarness(words),
            "malformed" => Self::Malformed(words),
            _ => Self::Failed(words),
        }
    }

    pub fn into_words(self) -> String {
        match self {
            Self::UnknownHarness(words) | Self::Malformed(words) | Self::Failed(words) => words,
        }
    }
}

/// The newest stored steps of `session`, for a chat that is no Alfonso's
/// home. Asked once, over `conn` alone; the caller keeps track of whose
/// answer it waits for, as [`History`] does for an Alfonso's.
pub async fn fetch(conn: &Conn, session: &Session) -> Result<Loaded, String> {
    ask(conn, session, None)
        .await
        .map_err(Refusal::into_words)
        .and_then(|reply| Loaded::new(session, reply))
}

/// The stored steps of `session` before the one at the cursor `before`, for
/// [`Loaded::add_older`].
pub async fn fetch_older(conn: &Conn, session: &Session, before: i64) -> Result<Reply, Refusal> {
    ask(conn, session, Some(before)).await
}

async fn ask(conn: &Conn, session: &Session, before: Option<i64>) -> Result<Reply, Refusal> {
    let bytes = conn
        .call(Op::UsageCacheSteps, &session.params(before), call_options())
        .await
        .map_err(|error| match error {
            CallError::Module(refusal) => Refusal::of(&refusal.code, &refusal.message),
            other => Refusal::Failed(out_of_reach("astrocyte", &other)),
        })?;
    decode(&bytes)
}

/// Unlike feed rows these inherit the reply's session and harness. Optional
/// measurements and evidence are absent when the harness did not report them
/// or the evidence expired. Do not treat either case as a count of zero.
#[derive(Debug, Deserialize)]
pub struct Row {
    pub cursor: i64,
    pub step_ref: String,
    /// Only steps linked to a recorded turn have a run. File-only calls can
    /// lack that link even when the surrounding steps belong to one run.
    pub run_id: Option<String>,
    pub occurred_at_ms: u64,
    pub prompt: u64,
    pub verdict: Verdict,
    pub prompt_dropped: bool,
    pub retention: Option<f64>,
    pub input: Option<u64>,
    pub cache_read: Option<u64>,
    pub cache_write: Option<u64>,
    pub output: Option<u64>,
    pub reasoning: Option<u64>,
    /// The counts the producer estimated for a stopped step, by the usage
    /// feed's counter names. History stored before the marks has no member,
    /// which says nothing either way: its counts are not known to be
    /// reported, only not marked.
    #[serde(default)]
    pub estimated: Option<Vec<String>>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub service_tier_applied: Option<String>,
    pub service_tier_served: Option<String>,
    pub finish: Option<String>,
    pub context_limit: Option<i64>,
    pub request_body_len: Option<u64>,
    pub request_size: Option<String>,
    pub cause: Option<Cause>,
    pub started_at_ms: Option<u64>,
    pub finished_at_ms: Option<u64>,
    pub account_ref: Option<String>,
    pub cache_ttl_ms: Option<u64>,
    pub cache_implicit: Option<bool>,
    pub warm_up: Option<bool>,
    pub view_version: Option<u64>,
    pub tools_digest: Option<String>,
    pub system_digest: Option<String>,
    pub signed_floor: Option<String>,
}

#[derive(Debug)]
pub struct Reply {
    pub session: Session,
    pub earlier_steps: bool,
    pub undated_steps: u64,
    pub steps: Vec<Row>,
}

impl Reply {
    /// The steps as the charts draw them, or why there are none: the answer
    /// must be about `asked`, the session that was asked about. Each keeps
    /// its cursor as its order.
    fn bars(self, asked: &Session) -> Result<Vec<Bar>, String> {
        if self.session != *asked {
            return Err(concat!(
                crate::module_name!(ASTROCYTE),
                " answered with a different session’s steps."
            )
            .into());
        }
        let mut shared = Shared::default();
        Ok(self
            .steps
            .into_iter()
            .map(|row| {
                let order = u64::try_from(row.cursor).unwrap_or(0);
                Bar {
                    step: shared.stored_step(&self.session, row, order),
                }
            })
            .collect())
    }
}

#[derive(Deserialize)]
struct Envelope {
    harness: String,
    session: String,
    earlier_steps: bool,
    undated_steps: u64,
    steps: Vec<Value>,
}

pub fn decode(body: &[u8]) -> Result<Reply, Refusal> {
    let value = result_or_bare(body).map_err(unreadable)?;
    if let Some((code, message)) = super::refusal(&value) {
        return Err(Refusal::of(code, message));
    }
    let envelope: Envelope = serde_json::from_value(value).map_err(unreadable)?;
    let steps = envelope
        .steps
        .into_iter()
        .enumerate()
        .filter_map(|(index, row)| match serde_json::from_value(row) {
            Ok(row) => Some(row),
            Err(error) => {
                crate::log_line!("cache history: unreadable step {}: {error}", index + 1);
                None
            }
        })
        .collect();
    Ok(Reply {
        session: Session {
            harness: envelope.harness,
            session: envelope.session,
        },
        earlier_steps: envelope.earlier_steps,
        undated_steps: envelope.undated_steps,
        steps,
    })
}

fn unreadable(error: serde_json::Error) -> Refusal {
    crate::log_line!("cache history: unreadable reply: {error}");
    Refusal::Failed(
        concat!(
            crate::module_name!(ASTROCYTE),
            "’s model steps could not be read."
        )
        .into(),
    )
}

pub enum State {
    Reading,
    Read(Loaded),
    /// This Spending Tracker stores no steps of Model Runner's chats.
    Unsupported,
    Failed(String),
}

struct Load {
    session: Session,
    /// The read of the newest steps still waited for.
    newest_out: Option<u64>,
    /// The read of a page of older steps still waited for.
    older_out: Option<u64>,
    /// The connection was replaced since the newest steps were read: they
    /// stay to be shown until they are read once more.
    again: bool,
    state: State,
}

/// Settled answers stay with the home session, even while no pane shows it.
/// A pending answer is only eligible while that same home stays in sight.
#[derive(Default)]
pub struct History {
    loads: HashMap<String, Load>,
    compact: HashMap<String, Compact>,
    serial: u64,
    disconnected: bool,
}

impl History {
    pub fn compact(&self, agent: &str) -> Option<&Compact> {
        self.compact.get(agent)
    }

    pub fn begin_compact(
        &mut self,
        agent: String,
        session: Session,
        at_edge: bool,
    ) -> Option<CompactRead> {
        if self.disconnected {
            return None;
        }
        let held = self
            .compact
            .entry(agent.clone())
            .or_insert_with(|| Compact::new(session.clone()));
        if held.session.session != session.session {
            return None;
        }
        if held.session.harness != session.harness {
            held.session.harness.clone_from(&session.harness);
            held.reopen();
        }
        let kind = held.next(at_edge)?;
        self.serial += 1;
        held.begin(self.serial, &kind);
        Some(CompactRead {
            agent,
            session,
            kind,
            serial: self.serial,
        })
    }

    pub fn finish_compact(&mut self, read: CompactRead, answer: CompactAnswer) -> bool {
        self.compact
            .get_mut(&read.agent)
            .is_some_and(|held| held.finish(read, answer))
    }

    pub fn of(&self, agent: &str, session: &Session) -> Option<&State> {
        let load = self.loads.get(agent)?;
        (load.session == *session).then_some(&load.state)
    }

    /// The steps held of the Alfonso, in whichever session it was at home
    /// when they were read. Those of a home it left are forgotten at the
    /// next poll.
    pub fn held(&self, agent: &str) -> Option<&Loaded> {
        match &self.loads.get(agent)?.state {
            State::Read(loaded) => Some(loaded),
            _ => None,
        }
    }

    /// The steps held of the Alfonso's session `session`.
    pub fn loaded(&self, agent: &str, session: &Session) -> Option<&Loaded> {
        match self.of(agent, session)? {
            State::Read(loaded) => Some(loaded),
            _ => None,
        }
    }

    /// Whether the Alfonso's newest steps are to be read.
    pub fn due(&self, agent: &str) -> bool {
        !self.disconnected
            && self
                .loads
                .get(agent)
                .is_none_or(|load| load.again && load.newest_out.is_none())
    }

    /// Whether the Alfonso's newest steps couldn't be read, and none are
    /// held.
    pub fn failed(&self, agent: &str) -> bool {
        self.loads
            .get(agent)
            .is_some_and(|load| matches!(load.state, State::Failed(_)))
    }

    /// Makes the newest steps that couldn't be read due once more. When that
    /// is, the caller decides: nothing here asks by itself.
    pub fn ask_again(&mut self, agent: &str) {
        if let Some(load) = self.loads.get_mut(agent)
            && matches!(load.state, State::Failed(_))
        {
            load.again = true;
        }
    }

    /// Whether anything is held or on its way for the Alfonso.
    pub fn of_agent(&self, agent: &str) -> bool {
        self.loads.contains_key(agent) || self.compact.contains_key(agent)
    }

    /// Whether the Alfonso's short bars are being read.
    pub fn compact_waits(&self, agent: &str) -> bool {
        self.compact.get(agent).is_some_and(Compact::waits)
    }

    /// Drops everything held or on its way for the Alfonso: it was read from a
    /// computer that no longer has it.
    pub fn forget(&mut self, agent: &str) -> bool {
        self.loads.remove(agent).is_some() | self.compact.remove(agent).is_some()
    }

    pub fn begin(&mut self, agent: String, session: Session) -> Option<Read> {
        if !self.due(&agent) {
            return None;
        }
        self.serial += 1;
        let load = self.loads.entry(agent.clone()).or_insert_with(|| Load {
            session: session.clone(),
            newest_out: None,
            older_out: None,
            again: false,
            state: State::Reading,
        });
        if load.session != session {
            return None;
        }
        load.newest_out = Some(self.serial);
        Some(Read {
            agent,
            session,
            before: None,
            serial: self.serial,
        })
    }

    /// Whether a page of older steps of the Alfonso can be asked for now.
    pub fn older_due(&self, agent: &str) -> bool {
        !self.disconnected
            && self.loads.get(agent).is_some_and(|load| {
                !load.again
                    && matches!(&load.state, State::Read(loaded) if loaded.edge() == Edge::More)
            })
    }

    pub fn begin_older(&mut self, agent: &str) -> Option<Read> {
        if !self.older_due(agent) {
            return None;
        }
        let load = self.loads.get_mut(agent)?;
        let State::Read(loaded) = &mut load.state else {
            return None;
        };
        let before = loaded.begin_older()?;
        self.serial += 1;
        load.older_out = Some(self.serial);
        Some(Read {
            agent: agent.to_owned(),
            session: load.session.clone(),
            before: Some(before),
            serial: self.serial,
        })
    }

    /// The person asks again for the older steps that couldn't be read.
    pub fn retry_older(&mut self, agent: &str) -> bool {
        let full = match self.loads.get_mut(agent).map(|load| &mut load.state) {
            Some(State::Read(loaded)) => loaded.retry_older(),
            _ => false,
        };
        self.compact.get_mut(agent).is_some_and(Compact::retry) || full
    }

    /// Forgets a home that changed, and forgets a claim on a still-unanswered
    /// read when the last window showing its pane goes away.
    pub fn retain(&mut self, mut keep: impl FnMut(&str, &Session, bool) -> bool) -> bool {
        let before = self.loads.len();
        self.loads
            .retain(|agent, load| keep(agent, &load.session, matches!(load.state, State::Reading)));
        self.loads.len() != before
    }

    /// Compact history belongs to the chat, even if its current harness changes.
    pub fn retain_compact(&mut self, keep: impl Fn(&str, &str) -> bool) -> bool {
        let before = self.compact.len();
        self.compact
            .retain(|agent, held| keep(agent, &held.session.session));
        before != self.compact.len()
    }

    /// Lets go of the older steps, and of a read of more on its way, of each
    /// Alfonso `shown` doesn't name. The newest ones stay.
    pub fn release_older(&mut self, shown: impl Fn(&str) -> bool) -> bool {
        let before = self.compact.len();
        self.compact.retain(|agent, _| shown(agent));
        let mut changed = before != self.compact.len();
        for (agent, load) in &mut self.loads {
            if let State::Read(loaded) = &mut load.state
                && !shown(agent)
            {
                load.older_out = None;
                changed |= loaded.release_older();
            }
        }
        changed
    }

    pub fn finish(&mut self, read: Read, result: Result<Reply, Refusal>) -> bool {
        let Some(load) = self.loads.get_mut(&read.agent) else {
            return false;
        };
        let out = match read.before {
            None => &mut load.newest_out,
            Some(_) => &mut load.older_out,
        };
        if *out != Some(read.serial) {
            return false;
        }
        *out = None;
        if read.before.is_some() {
            if let State::Read(loaded) = &mut load.state {
                loaded.add_older(&load.session, result);
            }
            return true;
        }
        load.again = false;
        let session = &load.session;
        let answer = match result {
            Err(Refusal::UnknownHarness(_)) if session.harness == MODEL_RUNNER => {
                Ok(State::Unsupported)
            }
            other => other
                .map_err(Refusal::into_words)
                .and_then(|reply| Loaded::new(session, reply))
                .map(State::Read),
        };
        let held = std::mem::replace(&mut load.state, State::Reading);
        load.state = match (held, answer) {
            (State::Read(held), Ok(State::Read(mut read))) => {
                load.older_out = None;
                read.keep_from(&held);
                State::Read(read)
            }
            // What was read over the connection before stays to be shown.
            (State::Read(held), _) => State::Read(held),
            (_, Ok(state)) => state,
            (_, Err(reason)) => State::Failed(reason),
        };
        true
    }

    /// The computer the Alfonso is read from has another link: its newest
    /// steps are read again, and those held stand until then. Returns
    /// whether anything shown changed.
    pub fn read_over(&mut self, agent: &str) -> bool {
        let compact = self.compact.get_mut(agent).is_some_and(Compact::reopen);
        let Some(load) = self.loads.get_mut(agent) else {
            return compact;
        };
        load.newest_out = None;
        load.older_out = None;
        load.again = true;
        compact
            | match &mut load.state {
                State::Read(loaded) => loaded.connection_changed(true),
                State::Reading => self.loads.remove(agent).is_some(),
                // Why there are no steps stands until the next answer.
                State::Unsupported | State::Failed(_) => false,
            }
    }

    pub fn connection_changed(&mut self, restored: bool) -> bool {
        self.disconnected = !restored;
        // A dropped link can't complete an outstanding read. After it comes
        // back, visible sessions can read anew, including those read before;
        // what was read of those, or why it couldn't be, stays to be shown
        // meanwhile.
        let mut changed = self.retain(|_, _, pending| !pending);
        for held in self.compact.values_mut() {
            changed |= held.reopen();
        }
        for load in self.loads.values_mut() {
            load.newest_out = None;
            load.older_out = None;
            load.again |= restored;
            if let State::Read(loaded) = &mut load.state {
                changed |= loaded.connection_changed(restored);
            }
        }
        changed
    }
}
