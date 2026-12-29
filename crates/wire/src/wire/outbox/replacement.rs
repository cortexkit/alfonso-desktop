//! One guarded replacement, never a normal enqueue followed by a deletion.
//! The old id, the selected model and the new id survive a lost reply. Chat
//! Views verifies the old receipt and the contents before accepting a new one.

use super::{
    Delivery, Listed, Op, Outbox, Promote, SendState, Sent, Upload, Write, file_part, new_id, size,
    upload,
};
use crate::wire::head_model::Selection;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use subc_client_rs::CallError;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replacement {
    previous: String,
    model: Selection,
    /// Only a positive receipt for the preceding replacement releases this
    /// request. An empty queue or the absence of an entry is not a receipt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) after: Option<String>,
}

impl Sent {
    pub fn replacing_on(&self) -> Option<&Selection> {
        self.replacement.as_ref().map(|r| &r.model)
    }

    /// A message from another device has no local outbox entry. Chat Views still
    /// checks for the exact original content before accepting this retry.
    pub fn replace_words(mut self, previous: &str, model: &Selection) -> Self {
        self.steer = false;
        self.into_turn = false;
        self.replacement = Some(Box::new(Replacement {
            previous: previous.into(),
            model: model.clone(),
            after: None,
        }));
        self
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
    /// Reserve every id in the reviewed order before the first upload. The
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
            let id = self.replace_quota(original, model, now)?;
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
        let sent = self.sent.iter_mut().find(|sent| **sent == *reviewed)?;
        let previous = std::mem::replace(&mut sent.id, new_id());
        sent.replacement = Some(Box::new(Replacement {
            previous,
            model: model.clone(),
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
        // A project path is already part of the original text. The matching
        // bytes of a prompt file, on the other hand, need a fresh upload.
        for upload in &mut sent.uploads {
            if !matches!(upload, Upload::Done(_)) {
                *upload = Upload::NotDone;
            }
        }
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
    fn params(&self, sent: &Sent, parts: Vec<Value>) -> Value {
        let paths = sent
            .uploads
            .iter()
            .filter_map(|u| match u {
                Upload::Done(path) => Some(path.clone()),
                _ => None,
            })
            .collect::<Vec<_>>();
        let mut model = json!({
            "provider": self.model.provider,
            "model": self.model.model,
            "serviceTier": self.model.tier(),
        });
        if let Some(variant) = &self.model.variant {
            model["variant"] = variant.clone().into();
        }
        let mut body = json!({
            "session": sent.session, "harness": sent.harness,
            "previousClientMessageId": self.previous, "clientMessageId": sent.id,
            "model": model, "text": upload::text_naming(&sent.text,&paths),
        });
        if !parts.is_empty() {
            body["parts"] = parts.into();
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
                "upload_unknown" | "upload_expired" | "invalid_request" if !sent.uncertain => {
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
            || sent.files.len() != sent.uploads.len()
            || !sent.missing.is_empty()
        {
            return SendState::Unconfirmed;
        }
        let mut parts = Vec::new();
        for (file, upload) in sent.files.iter().zip(&sent.uploads) {
            if matches!(upload, Upload::Done(_)) {
                continue;
            }
            let Ok(id) = upload::retry_attachment(
                write,
                &sent.harness,
                &sent.session,
                file,
                sent.text.is_empty(),
            )
            .await
            else {
                return SendState::NotSent(
                    "the original attachment couldn’t be sent to this model".into(),
                );
            };
            parts.push(file_part(file, &id));
        }
        let params = self.params(sent, parts);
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

    #[test]
    fn recorded_retry_receipts_and_refusals() {
        let mut sent = Sent::for_test("hello", SendState::Sending);
        sent.harness = "broca".into();
        sent.session = "s".into();
        sent.id = "replacement".into();
        let retry = Replacement {
            after: None,
            previous: "first".into(),
            model: Selection {
                provider: "sample".into(),
                model: "green".into(),
                variant: Some("high".into()),
                service_tier: Some("fast".into()),
            },
        };
        let expected: Value =
            serde_json::from_str(fixture!("chat-retry-unsent-v1/08-desktop.request.json")).unwrap();
        assert_eq!(
            expected,
            json!({"method":Op::OccipitalRetryUnsent.name(),"params":retry.params(&sent,vec![])})
        );
        assert_eq!(
            Replacement::answer(
                &sent,
                Ok(fixture!("chat-retry-unsent-v1/08-desktop.json")
                    .as_bytes()
                    .to_vec())
            ),
            SendState::Held
        );
        sent.id = "retry".into();
        for (raw, expected) in [
            (
                fixture!("chat-retry-unsent-v1/05-file-only.json"),
                SendState::Held,
            ),
            (
                fixture!("chat-retry-unsent-v1/07-lost-receipt.json"),
                SendState::Taken,
            ),
        ] {
            assert_eq!(
                Replacement::answer(&sent, Ok(raw.as_bytes().to_vec())),
                expected
            );
        }
        for raw in [
            fixture!("chat-retry-unsent-v1/01-reordered.json"),
            fixture!("chat-retry-unsent-v1/02-missing.json"),
            fixture!("chat-retry-unsent-v1/03-invalid-model.json"),
            fixture!("chat-retry-unsent-v1/04-stale.json"),
            fixture!("chat-retry-unsent-v1/06-claimed.json"),
        ] {
            let reply = Err(CallError::Module(serde_json::from_str(raw).unwrap()));
            assert!(!matches!(
                Replacement::answer(&sent, reply),
                SendState::Taken | SendState::Held | SendState::Sending
            ));
        }
    }

    #[test]
    fn a_retry_never_sends_a_steer_and_keeps_paths_and_prompt_parts_in_order() {
        let model = Selection {
            provider: "other".into(),
            model: "chosen".into(),
            variant: Some("high".into()),
            service_tier: None,
        };
        let retry = Replacement {
            after: None,
            previous: "old".into(),
            model,
        };
        let mut sent = Sent::for_test("Original words", SendState::Sending);
        sent.uploads = vec![
            Upload::Done("/work/file.txt".into()),
            Upload::NotDone,
            Upload::NotDone,
        ];
        let files = vec![
            json!({"attachment_id":"one"}),
            json!({"attachment_id":"two"}),
        ];
        let params = retry.params(&sent, files.clone());
        assert_eq!(Op::OccipitalRetryUnsent.name(), "session.retry_unsent");
        assert_eq!(
            params,
            json!({
                "harness":"opencode", "session":"ses_a", "clientMessageId":"client-1",
                "previousClientMessageId":"old", "parts":files,
                "text":"Original words\n\nUploaded file: /work/file.txt",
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
