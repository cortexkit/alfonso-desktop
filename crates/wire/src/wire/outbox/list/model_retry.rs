//! Evidence for a model change that includes a refused message. Only the chat
//! service can confirm it is still available at dispatch: another device
//! can withdraw it or send it again before the next list update.

use super::{Held, Home, Kind, Outbox, QueuedSend, SendState, Sent, State, View};
use crate::wire::head_model::{Changed, Selection};
use alfonso_chat::list::{shared::Entry, thing::can_retry_refusal};

/// A selection and the exact local messages it can replace, in send order.
/// Kept only for the lifetime of the model change, not across app restarts.
#[derive(Clone, PartialEq)]
pub struct QuotaRetry {
    log: String,
    from: Selection,
    to: Selection,
    messages: Vec<(u64, Sent)>,
    guarded: bool,
}

impl QuotaRetry {
    /// The caller checks the live sender separately. The shared row also
    /// withholds the action while it shows only the beginning of the text.
    pub fn can_retry_listed(entry: &Entry) -> bool {
        can_retry_refusal(entry, true)
            && entry
                .content
                .get("length")
                .and_then(serde_json::Value::as_u64)
                .is_none_or(|length| length <= entry.text().map_or(0, str::len) as u64)
    }

    pub fn refused(list: &Held, id: &str) -> bool {
        list.entry(id)
            .filter(|e| e.kind == Kind::Person && e.state == State::Refused)
            .and_then(QueuedSend::of_entry)
            .is_some_and(|entry| {
                entry.client_message_id == id
                    && entry.unsent()
                    && entry.reason.as_deref() == Some("error")
                    && entry.runner_code.as_deref() == Some("account_limit_exhausted")
            })
    }

    pub fn supported(list: &Held) -> bool {
        list.chat()
            .and_then(|row| row.content.get("sender")?.get("retryUnsent")?.as_bool())
            == Some(true)
    }

    /// Only an older Chat Views omits the member on a current sender. An
    /// explicit false means that replacing a message is unavailable now.
    pub fn older_sender(list: &Held) -> bool {
        list.chat()
            .and_then(|row| row.content.get("sender")?.as_object())
            .is_some_and(|sender| !sender.contains_key("retryUnsent"))
    }

    pub fn automatic(&self) -> bool {
        self.guarded
    }

    pub fn messages(&self) -> impl ExactSizeIterator<Item = &Sent> {
        self.messages.iter().map(|(_, sent)| sent)
    }

    /// The account wait belongs to the provider and model, not to an effort
    /// or speed setting. A preference change alone cannot lift it.
    pub fn reviewed(
        outbox: &Outbox,
        home: &Home<'_>,
        list: &Held,
        from: &Selection,
        to: &Selection,
    ) -> Option<Self> {
        if (from.provider == to.provider && from.model == to.model)
            || [&from.provider, &from.model, &to.provider, &to.model]
                .into_iter()
                .any(|s| s.trim().is_empty())
            || home.runner.is_none()
            || home.chat.1.is_empty()
            || home.computer.is_some() != home.binding.is_some()
        {
            return None;
        }
        let guarded = Self::supported(list);
        if !guarded && !Self::older_sender(list) {
            return None;
        }
        let (log, _) = list.resume(View::Simple)?;
        let mut messages: Vec<_> = outbox
            .sent
            .iter()
            .filter_map(|sent| {
                if sent.agent != home.agent
                    || !sent.is_of(&home.chat.1, &home.chat.0)
                    || sent.computer.as_deref() != home.computer
                    || sent.binding != home.binding
                    || sent.runner() != home.runner
                    || !sent.renew
                    || sent.waiting.is_some()
                    || !sent.missing.is_empty()
                    || sent.uncertain
                    || !matches!(sent.state, SendState::TryLater(_))
                    || sent.listed.asked.is_some()
                    || list.is_withdrawn(&sent.id)
                {
                    return None;
                }
                let entry = list.entry(&sent.id)?;
                if entry.kind != Kind::Person || entry.state != State::Refused {
                    return None;
                }
                let refused = QueuedSend::of_entry(entry)?;
                // Neither the general last-run error nor a saved local timer is a
                // receipt for these words. Match the terminal entry by its own id.
                (refused.client_message_id == sent.id
                    && sent.listed.quota_refused()
                    && sent.listed.ended.as_ref() == Some(&refused))
                .then(|| (entry.place.clone(), entry.rev, sent.clone()))
            })
            .collect();
        // Chat Views orders at acceptance and breaks ties by client id.
        // Neither the time a refusal arrived nor the outbox order need match.
        messages.sort_by(|a, b| (&a.0, &a.2.id).cmp(&(&b.0, &b.2.id)));
        (!messages.is_empty()).then(|| Self {
            log: log.to_owned(),
            from: from.clone(),
            to: to.clone(),
            messages: messages
                .into_iter()
                .map(|(_, rev, sent)| (rev, sent))
                .collect(),
            guarded,
        })
    }

    /// If the review changed while waiting, leave the original outbox untouched.
    pub fn confirmed(
        self,
        reply: &Changed,
        outbox: &Outbox,
        home: &Home<'_>,
        list: &Held,
    ) -> Option<Self> {
        if !reply.changed
            || reply.agent_id.as_deref() != Some(home.agent)
            || !reply.model.same_as(&self.to)
        {
            return None;
        }
        (Self::reviewed(outbox, home, list, &self.from, &self.to)? == self).then_some(self)
    }

    /// Without an atomic replacement, only lift
    /// the wait. The original id and files stay put until a separate Send again.
    pub fn offer_manual_retry(self, outbox: &mut Outbox) -> bool {
        let mut changed = false;
        for (_, original) in self.messages {
            if let Some(sent) = outbox.sent.iter_mut().find(|sent| **sent == original) {
                changed |= sent.not_before.take().is_some();
            }
        }
        changed
    }
}
