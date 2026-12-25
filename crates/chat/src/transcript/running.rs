//! The newest tool call still running in a chat, as Occipital's Chat Views
//! names it (`running`), so the open chat can say what the agent does now.
//!
//! Chat Views sends the fact only to a read that asks for it
//! (`acceptRunning`), and only beside the session's other facts. This app
//! asks on the reads that bring the chat's newest state: the newest page,
//! the transcript watch, and the claims they carry, an empty page's
//! included. Older pages, exact reads, session details and the list of
//! queued sends never carry it, so they never change what is held.
//!
//! In an answer that carries the session's facts, no `running` means no
//! call is known to run, which is not the same as idle: the agent may be
//! thinking. An `unchanged` answer says the rows the app holds still stand
//! and carries the session's facts alone; it is applied only when it
//! answers the claim the app made.

use occipital_lang::chat;
use serde_json::Value;

use super::Claimed;

/// The member a page or watch request names to be told the running call.
pub(super) fn ask_for_running(params: &mut Value) {
    params["acceptRunning"] = true.into();
}

/// The newest call still running in a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Running {
    /// The call's key in its chat, by which its record is found.
    pub call_key: String,
    pub tool: String,
    /// The view the runner named for the call, when it named one. Without
    /// it there is no view and so no summary.
    pub pin: Option<String>,
    pub started_at_ms: Option<u64>,
}

impl Running {
    /// The call `value` names, or `None` when it has no key or no tool: a
    /// call the app couldn't look up is never named.
    pub(super) fn of(value: &Value) -> Option<Self> {
        let text = |name: &str| {
            value
                .get(name)
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        Some(Self {
            call_key: text("callKey")?,
            tool: text("tool")?,
            pin: text("pin"),
            started_at_ms: value.get("startedAtMs").and_then(Value::as_u64),
        })
    }
}

/// What an answer says of the running call: `None` when it says nothing,
/// because it carries none of the session's facts, and `Some(None)` when it
/// carries them without a call it can name.
pub(super) fn said(running: Option<&Value>, facts: bool) -> Option<Option<Running>> {
    match running {
        Some(running) => Some(Running::of(running)),
        None => facts.then_some(None),
    }
}

/// Whether `claimed`, an `unchanged` answer, answers the claim `sent` the
/// app made for history `version`. It must name that version, as the
/// version it answers or the one it holds now, and must name no other; and
/// each member of the claim it repeats under `answers` must be the one the
/// app sent. An answer that names no version can't be told from an answer
/// to another claim, so it isn't applied.
pub fn answers_claim(claimed: &Claimed, sent: &Value, version: &str) -> bool {
    let echoed = claimed.answers.as_ref();
    let answered = echoed
        .and_then(|answers| answers.get("heldVersion"))
        .map(|answered| answered.as_str() == Some(version));
    let now = claimed.version.as_deref().map(|now| now == version);
    let versions: Vec<bool> = answered.into_iter().chain(now).collect();
    let members = match echoed {
        None => true,
        Some(Value::Object(members)) => members
            .iter()
            .all(|(name, value)| sent.get(name) == Some(value)),
        Some(_) => false,
    };
    !versions.is_empty() && versions.iter().all(|same| *same) && members
}

/// Where a running call's words come from. Each lookup answers for the
/// exact call it is asked about, from what the app already holds, and lends
/// it rather than copying it: the view's `summary` for the pin the call
/// names, and the call's own record, or its start record while it has none,
/// for its key in this chat. Nothing is read to answer.
pub trait CallFacts {
    fn summary(&self, pin: &str) -> Option<&Value>;
    fn record(&self, call_key: &str) -> Option<&Value>;
    fn start(&self, call_key: &str) -> Option<&Value>;
}

/// Facts for a chat whose calls the app holds nothing about.
pub struct NoFacts;

impl CallFacts for NoFacts {
    fn summary(&self, _: &str) -> Option<&Value> {
        None
    }
    fn record(&self, _: &str) -> Option<&Value> {
        None
    }
    fn start(&self, _: &str) -> Option<&Value> {
        None
    }
}

/// The moving line's words for `running`, in the shared chat library's
/// wording: "Reading fold.rs", "Using bash" for a call with no summary to
/// word it, or "Thinking" while no call is known to run. The line adds the
/// one trailing ellipsis, so the words end without one, even where the
/// library cut a long name short with its own.
pub fn moving_words(running: Option<&Running>, facts: &dyn CallFacts) -> String {
    let words = running.map(|call| {
        chat::call_words(
            &call.tool,
            call.pin.as_deref().and_then(|pin| facts.summary(pin)),
            facts.record(&call.call_key),
            facts.start(&call.call_key),
        )
    });
    let line = chat::moving_line(words.as_ref());
    let whole = match line.what {
        Some(what) => format!("{} {what}", line.now),
        None => line.now,
    };
    whole
        .trim_end()
        .trim_end_matches('\u{2026}')
        .trim_end()
        .to_owned()
}
