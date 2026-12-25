use serde::Deserialize;
use serde_json::Value;

use super::{Awaits, optional_awaits};

/// When the hold began and when Occipital gives up, in epoch milliseconds.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HoldWindow {
    pub since_ms: i64,
    pub until_ms: i64,
}

/// One of the sends Occipital lists in `queuedSends`: one still waiting, or
/// one that ended without being delivered. An ended one stays listed for 48
/// hours, so a send refused when its turn came is never lost without a word.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QueuedSend {
    /// The id the app sent the message with.
    pub client_message_id: String,
    /// `queued` while it waits for the agent, `unsent` once it ended
    /// undelivered, `unknown` once the runner handed it on but can't confirm
    /// it ran. Open: a state this app doesn't know is none of these.
    pub state: String,
    /// Absent when the send isn't held, including on older replies.
    #[serde(default)]
    pub held: Option<HoldWindow>,
    /// Older readers and ordinary queues omit the wait. An unreadable wait
    /// is ignored so the send's queue or delivery status can still show.
    #[serde(default, deserialize_with = "optional_awaits")]
    pub awaits: Option<Awaits>,
    /// On `unsent`: why it ended, such as `error` or `hold_expired`. Open.
    pub reason: Option<String>,
    /// On `unsent`: when it ended, in milliseconds since the epoch.
    pub ended_at_ms: Option<i64>,
    /// The code the runner ended the send's turn with, when the runner
    /// contract names it, such as `account_limit_exhausted`.
    pub runner_code: Option<String>,
    /// On `account_limit_exhausted` or `account_selection_refused`: how many
    /// milliseconds after `ended_at_ms` the words may go again.
    pub retry_after_ms: Option<u64>,
    /// On reason `host_refused`: why the agent's host refused it, one of the
    /// runner contract's named causes (`phone-reader-send-host-refused-v1`).
    /// Absent when the host named none this app's host knows. On runner code
    /// `catalog_withdrawn`: what is wrong with the list of AI models, absent
    /// when it is withdrawn ([`super::ModelList`]).
    pub cause: Option<String>,
}

impl QueuedSend {
    pub fn held(&self) -> bool {
        self.state == "queued" && self.held.is_some()
    }

    pub fn runner_queued(&self) -> bool {
        self.state == "queued" && self.held.is_none()
    }

    pub fn waits_for_runner_restart(&self) -> bool {
        self.runner_queued()
            && self.awaits.as_ref().is_some_and(|wait| {
                wait.party == "runner" && wait.reason.as_deref() == Some("runner_restart")
            })
    }

    /// Whether the send ended without being delivered.
    pub fn unsent(&self) -> bool {
        self.state == "unsent"
    }

    /// Whether the runner handed it on but can't confirm it ran. It is
    /// never sent again, by Occipital or by this app.
    pub fn unconfirmed(&self) -> bool {
        self.state == "unknown"
    }
}

/// The sends a `queuedSends` member lists, read one by one: an entry this
/// app can't read is left out and logged, so the others still show.
pub(super) fn queued_sends(rows: Option<Vec<Value>>) -> Option<Vec<QueuedSend>> {
    Some(
        rows?
            .into_iter()
            .filter_map(|row| match serde_json::from_value(row) {
                Ok(send) => Some(send),
                Err(error) => {
                    log_line!("transcript: skipped a queued send this app cannot read, {error}");
                    None
                }
            })
            .collect(),
    )
}

/// The list in a watch notice that carries only `queuedSends`, which
/// Occipital sends a watch that asked for it (`acceptQueuedSends`) when only
/// the list changed; `[]` says it emptied. `None` for any other notice,
/// including an `unchanged` answer, which carries the list among the rest
/// of the session's facts.
pub fn queued_notice(body: &[u8]) -> Option<Vec<QueuedSend>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Bare {
        queued_sends: Vec<Value>,
        claim: Option<Value>,
        #[serde(default)]
        unchanged: bool,
    }
    let bare: Bare = serde_json::from_slice(body).ok()?;
    if bare.claim.is_some() || bare.unchanged {
        return None;
    }
    queued_sends(Some(bare.queued_sends))
}
