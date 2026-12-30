//! One guarded replacement, never a normal enqueue followed by a deletion.
//! The old id, the selected model and the new id survive a lost reply. Chat
//! Views verifies the old receipt and the contents before accepting a new one.

use super::{Delivery, Home, Listed, Op, Outbox, Promote, SendState, Sent, Write, new_id, size};
use crate::wire::head_model::Selection;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use subc_client_rs::CallError;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replacement {
    previous: String,
    model: Selection,
    /// Only a reviewed model change sends the selection to Chat Views.
    #[serde(default = "reviewed_model")]
    on_change: bool,
    /// A retry of another device's message owns no local message content.
    #[serde(default)]
    listed_only: bool,
    /// Only a positive receipt for the preceding replacement releases this
    /// request. An empty queue or the absence of an entry is not a receipt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) after: Option<String>,
}

fn reviewed_model() -> bool {
    true
}

impl Sent {
    pub fn replacing_on(&self) -> Option<&Selection> {
        self.replacement.as_ref().map(|r| &r.model)
    }

    /// Reserve ids without copying a listed message's caption or files into an outbox message.
    pub fn retry_listed(mut self, previous: &str, model: &Selection) -> Self {
        self.replacement = Some(Box::new(Replacement {
            previous: previous.into(),
            model: model.clone(),
            on_change: false,
            listed_only: true,
            after: None,
        }));
        self
    }

    pub fn is_listed_retry(&self) -> bool {
        self.replacement.as_ref().is_some_and(|r| r.listed_only)
    }

    /// Only a readback for both ids can let another press repeat a lost request.
    pub fn can_repeat_listed_retry(&self, now: i64) -> bool {
        self.is_listed_retry()
            && matches!(self.state, SendState::Unknown(_))
            && self.listed.never_seen()
            && !self.late_repeat(now)
    }

    pub fn unsaved_replacement(&self) -> Delivery {
        Replacement::delivery(
            self,
            SendState::NotSent("the retry couldn’t be saved on this computer".into()),
        )
    }
    pub fn replacing(&self) -> Option<&str> {
        self.replacement.as_ref().map(|r| r.previous.as_str())
    }
}

impl Outbox {
    /// Repeat only the request whose ids were just checked, never a new message.
    pub fn repeat_listed_retry(&mut self, id: &str, home: &Home<'_>, now: i64) -> bool {
        let Some(sent) = self.sent.iter_mut().find(|sent| sent.id == id) else {
            return false;
        };
        if !sent.can_repeat_listed_retry(now)
            || sent.agent != home.agent
            || !sent.can_retry_at(home.computer, home.chat)
            || sent.runner() != home.runner
        {
            return false;
        }
        sent.state = SendState::Sending;
        sent.listed = Listed::default();
        sent.binding = home.binding;
        sent.pressed = Some(now);
        true
    }

    /// Reserve every id in the reviewed order before the first request. The
    /// caller persists this single outbox snapshot before dispatching its head.
    pub fn replace_in_order(
        &mut self,
        review: &super::QuotaRetry,
        model: &Selection,
        now: i64,
    ) -> Option<String> {
        if !review.automatic()
            || review
                .messages()
                .any(|sent| !self.can_replace(sent, model) || self.sent_as(&sent.id) != Some(sent))
        {
            return None;
        }
        let mut first = None;
        let mut after = None;
        for original in review.messages() {
            let id = self.reserve(original, model, now, true)?;
            let next = self.sent.iter_mut().find(|sent| sent.id == id)?;
            next.replacement.as_mut()?.after = after;
            first.get_or_insert_with(|| id.clone());
            after = Some(id);
        }
        first
    }

    /// Accepting one message for delivery makes exactly its successor ready.
    /// A duplicate answer finds no such link. No receipt ever releases two.
    pub(super) fn accepted_replacement(&mut self, id: &str) -> bool {
        let Some(next) = self
            .sent
            .iter_mut()
            .find(|sent| sent.replacement.as_ref().and_then(|r| r.after.as_deref()) == Some(id))
        else {
            return false;
        };
        if !next.missing.is_empty() || next.state != SendState::Sending {
            self.stop_replacements(id);
            return true;
        }
        let Some(replacement) = &mut next.replacement else {
            return false;
        };
        replacement.after = None;
        next.ready = true;
        true
    }

    /// A definitive failure before acceptance, or discarding an uncertain
    /// request, leaves all later messages on their original quota rows. They
    /// never went out, so there is no replacement receipt to look up for them.
    pub(super) fn stop_replacements(&mut self, id: &str) {
        let mut prior = std::borrow::Cow::Borrowed(id);
        while let Some(next) = self.sent.iter_mut().find(|sent| {
            sent.replacement.as_ref().and_then(|r| r.after.as_deref()) == Some(prior.as_ref())
        }) {
            let Some(replacement) = next.replacement.take() else {
                break;
            };
            prior = std::borrow::Cow::Owned(std::mem::replace(&mut next.id, replacement.previous));
            if next.missing.is_empty() {
                next.state = SendState::TryLater("an earlier message couldn’t be retried".into());
            }
            next.renew = true;
            next.ready = false;
        }
    }

    fn can_replace(&self, reviewed: &Sent, model: &Selection) -> bool {
        !self.has_move_queue(&reviewed.agent)
            && reviewed.renew
            && !reviewed.uncertain
            && reviewed.missing.is_empty()
            && reviewed.replacement.is_none()
            && matches!(reviewed.state, SendState::TryLater(_))
            && reviewed.listed.quota_refused()
            && reviewed.uploads.len() == reviewed.files.len()
            && !model.model.is_empty()
            && !model.provider.is_empty()
    }

    /// The caller checks the exact reviewed message against the live chat.
    /// Allocate the new id once, before the drafts snapshot, not per attempt.
    pub fn replace_quota(
        &mut self,
        reviewed: &Sent,
        model: &Selection,
        now: i64,
    ) -> Option<String> {
        if !self.can_replace(reviewed, model) {
            return None;
        }
        self.reserve(reviewed, model, now, false)
    }

    /// The caller matched the refusal in the live list. Only an ended local
    /// send can make way for that original without losing a pending request.
    pub fn replace_refusal(
        &mut self,
        reviewed: &Sent,
        model: &Selection,
        now: i64,
    ) -> Option<String> {
        if self.has_move_queue(&reviewed.agent)
            || !reviewed.goes_as_new()
            || reviewed.uncertain
            || reviewed.replacement.is_some()
            || reviewed.waiting(|| now)
        {
            return None;
        }
        self.reserve(reviewed, model, now, false)
    }

    fn reserve(
        &mut self,
        reviewed: &Sent,
        model: &Selection,
        now: i64,
        on_change: bool,
    ) -> Option<String> {
        let sent = self.sent.iter_mut().find(|sent| **sent == *reviewed)?;
        let previous = std::mem::replace(&mut sent.id, new_id());
        sent.replacement = Some(Box::new(Replacement {
            previous,
            model: model.clone(),
            on_change,
            listed_only: false,
            after: None,
        }));
        sent.state = SendState::Sending;
        sent.at = now;
        sent.pressed = Some(now);
        sent.steer = false;
        sent.into_turn = false;
        sent.not_before = None;
        sent.promote = Promote::Not;
        sent.refusal = None;
        sent.renew = false;
        sent.attempted = None;
        sent.ready = false;
        sent.listed = Listed::default();
        sent.earlier_ids.clear();
        Some(sent.id.clone())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Receipt {
    ok: bool,
    client_message_id: String,
    /// Once the runner takes it, Chat Views omits the local hold.
    #[serde(default)]
    held: bool,
    /// Only a reply confirming this retry was already accepted may omit
    /// the hold. A matching id alone cannot release the next message.
    #[serde(default)]
    duplicate: bool,
}

impl Replacement {
    fn params(&self, sent: &Sent) -> Value {
        // Chat Views owns the original contents, even when this device has a copy.
        let mut body = json!({
            "session": sent.session, "harness": sent.harness,
            "previousClientMessageId": self.previous, "clientMessageId": sent.id,
        });
        if self.on_change {
            let mut model = json!({
                "provider": self.model.provider,
                "model": self.model.model,
                "serviceTier": self.model.tier(),
            });
            if let Some(variant) = &self.model.variant {
                model["variant"] = variant.clone().into();
            }
            body["model"] = model;
        }
        body
    }

    /// Only a receipt for the new id counts. The list, not a local acceptance,
    /// will say whether the message actually reached a turn.
    pub(super) fn answer(sent: &Sent, result: Result<Vec<u8>, CallError>) -> SendState {
        match result {
            Ok(bytes) => {
                if let Ok(receipt) = crate::wire::decode::<Receipt>(&bytes)
                    && receipt.ok
                    && receipt.client_message_id == sent.id
                    && (receipt.held || receipt.duplicate)
                {
                    return if receipt.held {
                        SendState::Held
                    } else {
                        SendState::Taken
                    };
                }
            }
            Err(CallError::Module(reply)) => match reply.code.as_str() {
                // The service could have accepted our first attempt and
                // retired the original. A later refusal cannot rule that
                // out, so keep both ids and the order of the batch intact.
                "retry_claimed" | "retry_stale" if sent.uncertain => {}
                "retry_claimed"
                | "retry_stale"
                | "client_message_id_conflict"
                | "replaced_send_unproven"
                | "send_id_reuse" => return SendState::Unconfirmed,
                "retry_incomplete" | "invalid_request" if !sent.uncertain => {
                    return SendState::NotSent(
                        "the chat couldn’t verify the original message and its attachments".into(),
                    );
                }
                "selection_changed" if !sent.uncertain => {
                    return SendState::NotSent("the selected model changed again".into());
                }
                _ => {}
            },
            Err(_) => {}
        }
        SendState::Unknown("The chat hasn’t confirmed the retry.".into())
    }

    async fn attempt(
        &self,
        sent: &Sent,
        write: &Write,
        limit: &size::Limit,
        now: impl Fn() -> i64,
    ) -> SendState {
        if sent.id == self.previous
            || self.after.is_some()
            || self.previous.is_empty()
            || sent.steer
            || sent.into_turn
        {
            return SendState::Unconfirmed;
        }
        let params = self.params(sent);
        if sent.late_repeat(now()) {
            return SendState::Unconfirmed;
        }
        match size::send_op(write, Op::OccipitalRetryUnsent, &params, limit, now).await {
            Ok(result) => Self::answer(sent, result),
            Err(over) => SendState::TooLong(over),
        }
    }

    pub(super) async fn deliver(
        &self,
        sent: &Sent,
        write: &Write,
        limit: &size::Limit,
        now: impl Fn() -> i64,
    ) -> Delivery {
        let state = self.attempt(sent, write, limit, now).await;
        Self::delivery(sent, state)
    }

    pub(super) fn delivery(sent: &Sent, state: SendState) -> Delivery {
        Delivery {
            state,
            id: sent.id.clone(),
            uploads: sent.uploads.clone(),
            refusal: None,
            wait: None,
            renew: false,
            holder_changed: false,
            unreachable: false,
            for_now: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::outbox::Upload;
    use alfonso_chat::list::shared::Held;

    #[test]
    fn a_listed_retry_needs_readback_for_both_ids_and_cannot_repeat_after_47_hours() {
        let model = Selection {
            provider: "sample".into(),
            model: "green".into(),
            variant: None,
            service_tier: None,
        };
        let mut sent = Sent::for_test("", SendState::Sending).retry_listed("phone", &model);
        sent.at = 1_000;
        sent.computer = Some("workshop".into());
        let key = (sent.harness.clone(), sent.session.clone());
        let agent = sent.agent.clone();
        let home = Home {
            agent: &agent,
            chat: &key,
            runner: None,
            computer: Some("workshop"),
            binding: Some(12),
        };
        sent.runner = None;
        let id = sent.id.clone();
        let ids = [id.clone()];
        let deadline = sent.at + 47 * 60 * 60 * 1_000;
        let mut outbox = Outbox::default();
        outbox.sent.push(sent);
        let lose = |outbox: &mut Outbox| {
            let sent = outbox.get(&id).unwrap();
            let state = Replacement::answer(&sent, Ok(b"{}".to_vec()));
            outbox.apply_delivery_at(&id, Replacement::delivery(&sent, state), 2_000);
        };
        lose(&mut outbox);
        assert!(!outbox.repeat_listed_retry(&id, &home, deadline - 1));
        outbox.asked(&ids);
        assert!(!outbox.confirm_missing_listed_retries(&ids, &Held::new()));
        assert!(!outbox.never_seen(&ids));
        assert!(!outbox.repeat_listed_retry(&id, &home, deadline - 1));

        let mut held = Held::new();
        held.opened(&serde_json::from_value(json!({
            "log":"same", "asOf":1, "stretches":[{}], "entries":[{
                "id":"phone", "kind":"person", "state":"refused", "simple":true,
                "rev":1, "place":"~00001", "content":{"state":"unsent", "reason":"error", "text":"Caption"}
            }]
        })).unwrap());
        assert_eq!(outbox.asks_for(&key.1, &key.0, &held), ids);
        outbox.asked(&ids);
        assert!(outbox.confirm_missing_listed_retries(&ids, &held));
        outbox.answered(&ids);
        assert!(!outbox.repeat_listed_retry(
            &id,
            &Home {
                computer: Some("shed"),
                ..home
            },
            deadline - 1
        ));
        assert!(!outbox.repeat_listed_retry(&id, &home, deadline));
        assert!(outbox.repeat_listed_retry(&id, &home, deadline - 1));
        assert!(!outbox.repeat_listed_retry(&id, &home, deadline - 1));
        assert_eq!(outbox.get(&id).unwrap().replacing(), Some("phone"));
    }

    #[test]
    fn recorded_retry_receipts_and_refusals() {
        let mut sent = Sent::for_test("hello", SendState::Sending);
        sent.harness = "broca".into();
        sent.session = "s".into();
        sent.id = "replacement".into();
        let retry = Replacement {
            after: None,
            previous: "first".into(),
            on_change: true,
            listed_only: false,
            model: Selection {
                provider: "sample".into(),
                model: "green".into(),
                variant: Some("high".into()),
                service_tier: Some("fast".into()),
            },
        };
        let expected: Value =
            serde_json::from_str(fixture!("chat-retry-unsent-v2/08-desktop.request.json")).unwrap();
        assert_eq!(
            expected,
            json!({"method":Op::OccipitalRetryUnsent.name(),"params":retry.params(&sent)})
        );
        assert_eq!(
            Replacement::answer(
                &sent,
                Ok(fixture!("chat-retry-unsent-v2/08-desktop.json")
                    .as_bytes()
                    .to_vec())
            ),
            SendState::Held
        );
        sent.id = "retry".into();
        let retry = Replacement {
            on_change: false,
            ..retry
        };
        for raw in [
            fixture!("chat-retry-unsent-v2/05-file-only.request.json"),
            fixture!("chat-retry-unsent-v2/07-lost-receipt.request.json"),
        ] {
            let expected: Value = serde_json::from_str(raw).unwrap();
            assert_eq!(expected["params"], retry.params(&sent));
        }
        let incomplete = || {
            Err(CallError::Module(
                serde_json::from_str(fixture!("chat-retry-unsent-v2/02-missing.json")).unwrap(),
            ))
        };
        assert!(matches!(
            Replacement::answer(&sent, incomplete()),
            SendState::NotSent(_)
        ));
        sent.uncertain = true;
        assert!(matches!(
            Replacement::answer(&sent, incomplete()),
            SendState::Unknown(_)
        ));
        sent.uncertain = false;
        for (raw, expected) in [
            (
                fixture!("chat-retry-unsent-v2/05-file-only.json"),
                SendState::Held,
            ),
            (
                fixture!("chat-retry-unsent-v2/07-lost-receipt.json"),
                SendState::Taken,
            ),
        ] {
            assert_eq!(
                Replacement::answer(&sent, Ok(raw.as_bytes().to_vec())),
                expected
            );
        }
        for raw in [
            fixture!("chat-retry-unsent-v2/01-reordered.json"),
            fixture!("chat-retry-unsent-v2/03-invalid-model.json"),
            fixture!("chat-retry-unsent-v2/04-stale.json"),
            fixture!("chat-retry-unsent-v2/06-claimed.json"),
        ] {
            let reply = Err(CallError::Module(serde_json::from_str(raw).unwrap()));
            assert!(!matches!(
                Replacement::answer(&sent, reply),
                SendState::Taken | SendState::Held | SendState::Sending
            ));
        }
    }

    #[test]
    fn a_model_retry_never_sends_a_steer_text_paths_or_files() {
        let model = Selection {
            provider: "other".into(),
            model: "chosen".into(),
            variant: Some("high".into()),
            service_tier: None,
        };
        let retry = Replacement {
            after: None,
            previous: "old".into(),
            on_change: true,
            listed_only: false,
            model,
        };
        let mut sent = Sent::for_test("Original words", SendState::Sending);
        sent.uploads = vec![
            Upload::Done("/work/file.txt".into()),
            Upload::NotDone,
            Upload::NotDone,
        ];
        let params = retry.params(&sent);
        assert_eq!(Op::OccipitalRetryUnsent.name(), "session.retry_unsent");
        assert_eq!(
            params,
            json!({
                "harness":"opencode", "session":"ses_a", "clientMessageId":"client-1",
                "previousClientMessageId":"old",
                "model":{"provider":"other","model":"chosen","variant":"high","serviceTier":"standard"}
            })
        );
        let receipt = |answer: Value| {
            Replacement::answer(
                &sent,
                Ok(serde_json::to_vec(&json!({"result":answer})).unwrap()),
            )
        };
        assert_eq!(
            receipt(json!({"ok":true,"clientMessageId":"client-1","held":true})),
            SendState::Held
        );
        assert_eq!(
            receipt(json!({"ok":true,"clientMessageId":"client-1","duplicate":true})),
            SendState::Taken
        );
        assert!(matches!(
            receipt(json!({"ok":true,"clientMessageId":"old"})),
            SendState::Unknown(_)
        ));
        assert!(matches!(receipt(json!({"ok":true})), SendState::Unknown(_)));
    }
}
