use std::future::Future;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::{CallError, SubcConsumer};
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep_until, timeout_at};

use super::{Op, call_options, request};

mod settle;
pub(super) use settle::PendingToggle;
pub use settle::ToggleAttempt;

/// Said of a flow whose change got no answer and that couldn't be read either.
pub(super) const UNCHECKED: &str = "Couldn’t check how the automation stands.";

/// The actions Automations allows on one row. Unknown actions are ignored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AllowedActions {
    pub pause: bool,
    pub resume: bool,
    pub uninstall: bool,
}

impl AllowedActions {
    pub(super) fn of(value: &Value) -> Self {
        let mut allowed = Self::default();
        for action in value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            match action {
                "pause" => allowed.pause = true,
                "resume" => allowed.resume = true,
                "uninstall" => allowed.uninstall = true,
                _ => {}
            }
        }
        allowed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    Pause,
    Resume,
}

impl Toggle {
    pub fn op(self) -> Op {
        match self {
            Self::Pause => Op::BasalFlowDisable,
            Self::Resume => Op::BasalFlowEnable,
        }
    }

    /// Send once, and only over the daemon connection open when the person pressed the button.
    pub async fn send(self, consumer: &SubcConsumer, epoch: u64, id: &str) -> ToggleReply {
        self.send_using(id, async |op, params| {
            let replaced = || CallError::OutcomeUnknown("the daemon connection changed".into());
            if consumer.current_epoch() != epoch {
                return Err(replaced());
            }
            let (target, identity, body) = request(op, &params);
            let options = call_options();
            let route = consumer
                .open_route(target, identity, options.clone())
                .await?;
            if consumer.current_epoch() != epoch {
                return Err(replaced());
            }
            consumer.request(&route, body, options).await
        })
        .await
    }

    pub async fn send_using(
        self,
        id: &str,
        call: impl AsyncFnOnce(Op, Value) -> Result<Vec<u8>, CallError>,
    ) -> ToggleReply {
        self.outcome(call(self.op(), json!({"flow_id": id})).await)
    }

    pub fn outcome(self, reply: Result<Vec<u8>, CallError>) -> ToggleReply {
        match reply {
            Ok(bytes) => match super::super::decode::<Receipt>(&bytes) {
                Ok(Receipt { changed }) => ToggleReply::Accepted { changed },
                Err(error) => {
                    crate::log_line!("basal {}: unreadable reply: {error}", self.op().name());
                    ToggleReply::Unanswered
                }
            },
            Err(CallError::Module(refusal)) => {
                super::super::log_write_refusal("basal", self.op().name(), &refusal);
                let fallback = match self {
                    Self::Pause => "This computer refused to pause the automation.",
                    Self::Resume => "This computer refused to resume the automation.",
                };
                ToggleReply::Refused(match refusal.code.as_str() {
                    "not_found" => "This automation is gone.".into(),
                    code => still_paused(self, code).map_or_else(
                        || super::super::refusal_words(refusal.detail.as_ref(), fallback).into(),
                        str::to_owned,
                    ),
                })
            }
            Err(error) => {
                crate::log_line!("basal {}: {error}", self.op().name());
                ToggleReply::Unanswered
            }
        }
    }
}

/// What became of Resume on an automation that came back from a backup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResumeWait {
    /// Its approval waits in Approvals.
    ForApproval,
    /// It was approved and waits for access to a saved key.
    ForKey,
    Declined,
    Expired,
    KeyNotGranted,
}

impl ResumeWait {
    /// Reads it from an automation's row. Only a paused one can wait for its
    /// Resume: a first install that waits names the same causes in a state of
    /// its own, and an update names what it waits for beside the row.
    pub(super) fn of(row: &Value) -> Option<Self> {
        if row["state"] != "disabled" {
            return None;
        }
        row["causes"].as_array()?.iter().find_map(|cause| {
            Some(match cause["code"].as_str()? {
                "waiting_for_card" => Self::ForApproval,
                "waiting_for_key" => Self::ForKey,
                "approval_declined" => Self::Declined,
                "approval_expired" => Self::Expired,
                "key_not_granted" => Self::KeyNotGranted,
                _ => return None,
            })
        })
    }
}

/// Why an automation brought back from a backup is still paused after Resume:
/// it has to be approved again there, or lacks a key. The computer refused
/// nothing, so the sentence says what helps.
fn still_paused(toggle: Toggle, code: &str) -> Option<&'static str> {
    if toggle != Toggle::Resume {
        return None;
    }
    Some(match code {
        "waiting_for_card" => "It’s still paused. Open Approvals to review it.",
        "approval_delivery_unknown" => "It’s still paused. Check Approvals before you try again.",
        "waiting_for_key" => "It’s still paused, because it needs a saved key.",
        "consent_unavailable" => "It’s still paused. Try Resume again.",
        _ => return None,
    })
}

#[derive(Deserialize)]
struct Receipt {
    changed: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ToggleReply {
    Accepted { changed: bool },
    Refused(String),
    Unanswered,
}

pub const TOGGLE_WAIT: Duration = Duration::from_secs(10);

#[derive(Debug, PartialEq, Eq)]
pub enum ToggleFollowup {
    Confirmed,
    Refused(String),
    Read,
}

/// A successful reply doesn't update the row. Give the overview until the
/// deadline to show the change, then read it once. A lost reply reads at once.
pub async fn follow_toggle(
    deadline: Instant,
    settled: oneshot::Receiver<()>,
    sent: impl Future<Output = ToggleReply>,
) -> ToggleFollowup {
    tokio::select! {
        biased;
        _ = settled => ToggleFollowup::Confirmed,
        result = async {
            match timeout_at(deadline, sent).await {
                Ok(ToggleReply::Refused(reason)) => ToggleFollowup::Refused(reason),
                Ok(ToggleReply::Accepted { .. }) => {
                    sleep_until(deadline).await;
                    ToggleFollowup::Read
                }
                Ok(ToggleReply::Unanswered) | Err(_) => ToggleFollowup::Read,
            }
        } => result,
    }
}

#[cfg(test)]
mod recorded;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::flows::{body, details, overview_reply};

    // Missing and unknown actions exercise older and newer producers, not
    // the set of action names the recorded replies use today.
    #[test]
    fn flow_toggle_actions_decode_in_overview_and_details() {
        for (member, expected) in [
            (None, None),
            (Some(json!([])), Some(AllowedActions::default())),
            (
                Some(json!(["uninstall", "unknown", "pause", "resume", "pause"])),
                Some(AllowedActions {
                    pause: true,
                    resume: true,
                    uninstall: true,
                }),
            ),
            (Some(json!(["unknown"])), Some(AllowedActions::default())),
            (Some(Value::Null), Some(AllowedActions::default())),
        ] {
            let mut row = json!({"flow_id": "morning", "state": "enabled", "title": "Morning"});
            if let Some(member) = member {
                row["allowed_actions"] = member;
            }
            let list = json!({"result": {"flows": [row]}}).to_string();
            let full = json!({"result": row}).to_string();
            assert_eq!(
                overview_reply(list.as_bytes()).unwrap().0.flows[0].allowed_actions,
                expected
            );
            assert_eq!(
                details(&body(full.as_bytes()).unwrap())
                    .unwrap()
                    .0
                    .flow
                    .allowed_actions,
                expected
            );
        }
    }

    #[test]
    fn flow_toggle_a_restored_automation_says_what_it_waits_for() {
        let refused = |toggle: Toggle, code: &str| {
            let refusal = subc_protocol::ErrorBody {
                code: code.into(),
                message: "Words of the module".into(),
                detail: Some(json!({"causes": [{"code": code, "group": "wait"}]})),
            };
            match toggle.outcome(Err(CallError::Module(refusal))) {
                ToggleReply::Refused(words) => words,
                other => panic!("{other:?}"),
            }
        };
        for (code, words) in [
            (
                "waiting_for_card",
                "It’s still paused. Open Approvals to review it.",
            ),
            (
                "approval_delivery_unknown",
                "It’s still paused. Check Approvals before you try again.",
            ),
            (
                "waiting_for_key",
                "It’s still paused, because it needs a saved key.",
            ),
            (
                "consent_unavailable",
                "It’s still paused. Try Resume again.",
            ),
            // The module's own words name its parts, so they are never shown.
            (
                "consent_refused",
                "This computer refused to resume the automation.",
            ),
        ] {
            assert_eq!(refused(Toggle::Resume, code), words);
        }
        assert_eq!(
            refused(Toggle::Pause, "waiting_for_card"),
            "This computer refused to pause the automation."
        );
    }

    #[test]
    fn flow_toggle_an_unreadable_or_lost_reply_is_not_a_refusal() {
        assert_eq!(
            Toggle::Pause.outcome(Ok(br#"{"result":{}}"#.to_vec())),
            ToggleReply::Unanswered
        );
        assert_eq!(
            Toggle::Resume.outcome(Err(CallError::OutcomeUnknown("lost".into()))),
            ToggleReply::Unanswered
        );
    }

    #[tokio::test(start_paused = true)]
    async fn flow_toggle_waits_at_most_ten_seconds_for_the_watch() {
        use std::future::{pending, ready};

        let accepted = ToggleReply::Accepted { changed: false };
        let (show, settled) = oneshot::channel();
        let at = Instant::now();
        assert_eq!(
            follow_toggle(at + TOGGLE_WAIT, settled, ready(accepted)).await,
            ToggleFollowup::Read
        );
        assert_eq!(at.elapsed(), Duration::from_secs(10));
        drop(show);

        let (show, settled) = oneshot::channel();
        let at = Instant::now();
        assert_eq!(
            follow_toggle(at + TOGGLE_WAIT, settled, pending()).await,
            ToggleFollowup::Read
        );
        assert_eq!(at.elapsed(), Duration::from_secs(10));
        drop(show);

        let (_show, settled) = oneshot::channel();
        let at = Instant::now();
        assert_eq!(
            follow_toggle(at + TOGGLE_WAIT, settled, ready(ToggleReply::Unanswered)).await,
            ToggleFollowup::Read
        );
        assert_eq!(at.elapsed(), Duration::ZERO);

        let (show, settled) = oneshot::channel();
        let at = Instant::now();
        let (next, ()) = tokio::join!(
            follow_toggle(
                at + TOGGLE_WAIT,
                settled,
                ready(ToggleReply::Accepted { changed: true })
            ),
            async {
                tokio::time::sleep(Duration::from_secs(2)).await;
                drop(show);
            },
        );
        assert_eq!(next, ToggleFollowup::Confirmed);
        assert_eq!(at.elapsed(), Duration::from_secs(2));
    }
}
