//! The person's chat messages Occipital hasn't taken. Each stays in its
//! chat, and in the drafts file, from before its first request leaves
//! until Occipital takes it, or the person deletes it or takes it back to
//! edit, so a restart loses none of its words. One Occipital couldn't take
//! for now goes again by itself under its first `clientMessageId`, so
//! Occipital takes it at most once (`Outbox::due_retries`), unless it is
//! refused for ten minutes; the line under it says how it stands and what
//! the person can do (`outbox::standing`).

use alfonso_core::wire::{
    outbox::{self, SendState, Sent},
    unsent,
};
use rune::{Tx, WakeKey};

use super::App;
use crate::chat::items::Item;
use crate::shared_clock;
use crate::shown::Shown;
use crate::source::{Data, reach::WritePlace};

/// Each window's one wake for the next waiting message's try or line. Any
/// number no other wake in the window uses.
const WAKE: WakeKey = WakeKey::new(0x4348_4154_5741_4954);

/// Takes back, at the app's start, the messages the drafts file kept
/// because Occipital hadn't taken them, after the sends a move deferred.
pub(super) fn restore(data: &mut Data, drafts: &crate::drafts::DraftsFile) {
    let mut agents: Vec<_> = drafts.sent().iter().collect();
    agents.sort_by_key(|(agent, _)| *agent);
    for (agent, sent) in agents {
        for saved in sent {
            let outbox = if saved.is_quick_session() {
                &mut data.quick_sessions.chats.sent
            } else {
                &mut data.outbox
            };
            outbox.restore_kept(
                agent,
                std::slice::from_ref(saved),
                unsent::CLOSED_WHILE_SENDING,
            );
        }
    }
}

/// Sends every waiting message at the next frame: the link to Occipital
/// came back, or the person came back to a window.
pub(crate) fn try_waiting_now(data: &mut Data) {
    Shown::quiet(&mut data.outbox).retry_waiting_now();
}

/// Where a waiting message would go if the app sent it again now.
#[derive(Debug, PartialEq)]
pub(crate) enum Onward {
    /// To the computer, session and runner the person sent it to, over the
    /// link of that number; none for this computer.
    Same(Option<u64>),
    /// It isn't known yet: the computer's link or its list of sessions
    /// hasn't answered. The message waits on.
    Unknown,
    /// Somewhere else, so only the person can send it. How it then stands.
    Changed(SendState),
}

impl Data {
    /// Ask about the same chat and link at the press and at the reply. A
    /// list for a moved chat can still contain the old refused message.
    pub(crate) fn with_quota_chat<R>(
        &self,
        agent: &str,
        check: impl FnOnce(&outbox::Home<'_>, &alfonso_chat::list::shared::Held) -> Option<R>,
    ) -> Option<R> {
        let at = self.chat_at(agent);
        let chat = at.key.as_ref()?;
        if matches!(at.place, WritePlace::Waiting(_))
            || self.waiting_to_write(agent)
            || self.arrival_note(agent).is_some()
        {
            return None;
        }
        let follow = self.retry_chat(chat)?;
        let runner = self.chat_runner(agent, chat);
        let home = outbox::Home {
            agent,
            chat,
            runner: runner.as_deref(),
            computer: at.place.fingerprint(),
            binding: at.place.number(),
        };
        check(&home, follow.held())
    }

    /// Where waiting message `sent` would go now. A link's number changes
    /// with every restart of the app and every new link, so for a paired
    /// computer it says nothing of where the message was meant to go: the
    /// computer, the session and the runner do.
    pub(crate) fn onward(&self, sent: &Sent) -> Onward {
        let agent = sent.agent.as_str();
        let to = self.write_place(agent);
        let same_computer = to.computer() == sent.computer.as_deref();
        if same_computer && !matches!(to, WritePlace::Waiting(_)) && to.number() == sent.binding {
            return Onward::Same(sent.binding);
        }
        let place = self.place_of(agent).filter(|place| !place.stale);
        if place.is_some_and(|place| place.is_archived()) {
            return Onward::Changed(SendState::Archived);
        }
        let changed = |why: &str| Onward::Changed(SendState::NotSent(why.into()));
        let number = match to {
            WritePlace::Paired { number, .. } if same_computer => number,
            WritePlace::Waiting(_) if same_computer => return Onward::Unknown,
            // Without a link to give, an Alfonso held elsewhere reads as one
            // of this computer. Only its confirmed place says that it is.
            WritePlace::Here if place.is_none_or(|place| place.status != "held_here") => {
                return Onward::Unknown;
            }
            _ if place.is_none() => return Onward::Unknown,
            _ => return changed(outbox::MOVED_SINCE),
        };
        let Some(key) = self.chat_of(agent) else {
            return Onward::Unknown;
        };
        if (&key.0, &key.1) != (&sent.harness, &sent.session) {
            return changed(outbox::CHAT_CHANGED_SINCE);
        }
        // Over a new link the chats held before are kept until its first list
        // arrives, which alone says who runs them now.
        let Some(runner) = self.runner_now(agent, &key) else {
            return Onward::Unknown;
        };
        if runner.as_deref() != sent.runner() {
            return changed(outbox::CHAT_CHANGED_SINCE);
        }
        Onward::Same(Some(number))
    }

    /// Whether Send again can do nothing for `sent`, because it may have arrived
    /// and its runner is another one, or isn't known.
    pub(crate) fn out_of_reach(&self, sent: &Sent) -> bool {
        matches!(sent.state, SendState::Unknown(_)) && self.runner_changed(sent) != Some(false)
    }

    /// `item`, the row of `sent`, with the reason why it offers no Send again
    /// where the chat's runner is another one.
    pub(crate) fn with_changed_runner(&self, sent: &Sent, mut item: Item) -> Item {
        if matches!(sent.state, SendState::Unknown(_))
            && self.runner_changed(sent) == Some(true)
            && let Item::User(user) = &mut item
            && let Some(sending) = &mut user.sending
        {
            sending.reason = Some(format!("{}.", outbox::CHAT_CHANGED_SINCE));
        }
        item
    }
}

impl App {
    pub(crate) fn offer_quota_retry(
        &mut self,
        agent: &str,
        quota: outbox::QuotaRetry,
        reply: &alfonso_core::wire::head_model::Changed,
    ) {
        let Some(confirmed) = self.data.with_quota_chat(agent, |home, list| {
            quota.confirmed(reply, &self.data.outbox, home, list)
        }) else {
            return;
        };
        if confirmed
            .messages()
            .any(|sent| self.withdrawals.busy(agent, &sent.id))
        {
            return;
        }
        if !self.person_sleeping(agent)
            && let Some(id) =
                self.data
                    .outbox
                    .replace_in_order(&confirmed, &reply.model, self.clock.now())
        {
            self.keep_chat_sent();
            Shown::quiet(&mut self.drafts).flush_pending(false);
            self.data.outbox.ready(&id);
            self.show_sent();
            return;
        }
        let mut changed = false;
        Shown::apply(&mut self.data.outbox, |outbox| {
            changed = confirmed.offer_manual_retry(outbox);
            changed
        });
        if changed {
            self.keep_chat_sent();
            self.show_sent();
        }
    }

    /// Keeps the outgoing messages of Fonsos and quick sessions together so
    /// the same snapshot holds their ids, state and original files.
    pub(crate) fn keep_chat_sent(&mut self) {
        let mut kept = self.data.outbox.kept();
        let quick = &self.data.quick_sessions.chats;
        for (chat, messages) in quick.sent.kept() {
            kept.entry(chat).or_default().extend(messages);
        }
        self.withdrawals.keep(&mut kept);
        quick.forget_retired(&mut kept);
        let drafts = Shown::quiet(&mut self.drafts);
        let gone: Vec<String> = drafts
            .sent()
            .keys()
            .filter(|agent| !kept.contains_key(*agent))
            .cloned()
            .collect();
        for agent in gone {
            drafts.set_sent(&agent, Vec::new());
        }
        for (agent, sent) in kept {
            drafts.set_sent(&agent, sent);
        }
    }

    /// Lets the messages that leave a second time go, now that the drafts file
    /// was asked to hold their new ids. Called after the drafts were saved.
    pub(crate) fn say_goes_again_kept(&mut self) {
        for goes in std::mem::take(&mut self.data.goes_again) {
            _ = goes.send(self.drafts.queued());
        }
    }

    /// At each frame of a window no script drives: readies each waiting
    /// message whose wait is over to go again, under its first id, for the
    /// advance that follows to hand on, marks the line of each that has
    /// waited long enough, and wakes the window for the next, or for when
    /// Send again on a refused placement stops being offered, so an idle
    /// chat takes it away on time. Returns whether a line changed or a
    /// message went again.
    pub(super) fn due_chat_retries(&mut self, tx: &mut Tx) -> bool {
        let clock = shared_clock::now(self, tx);
        let now = clock.seconds();
        for agent in Shown::peek(&self.data.outbox).wait_for_accounts() {
            // What the chat says, else the Fonso's details. Without either,
            // which one it is isn't known yet.
            let (hosted, reader) = self.data.chat_model_inputs(&agent);
            let model = reader
                .map(|next| format!("{}/{}", next.provider, next.model))
                .or_else(|| hosted.map(|now| format!("{}/{}", now.provider, now.model)));
            if let Some(model) = model {
                Shown::quiet(&mut self.data.outbox).model_is(&agent, &model);
            }
        }
        let mut retries = None;
        Shown::apply(&mut self.data.outbox, |held| {
            let due = held.due_retries(now);
            let changed = due.marked || !due.due.is_empty();
            retries = Some(due);
            changed
        });
        let retries = retries.expect("the retries were taken");
        for id in &retries.due {
            self.send_on(id);
        }
        let wall = self.clock.now();
        let offer_ends = self
            .data
            .outbox
            .placement_deadline(wall)
            .map(|until| now + (until - wall) as f64 / 1000.);
        let next = [retries.next, offer_ends]
            .into_iter()
            .flatten()
            .reduce(f64::min);
        tx.wake_at_key(WAKE, clock.wake(next.unwrap_or(f64::INFINITY)));
        retries.marked || !retries.due.is_empty()
    }

    /// Readies message `id`, which the app is about to send again by itself,
    /// for where it goes now, or leaves it to the person when that is no
    /// longer where they sent it.
    fn send_on(&mut self, id: &str) {
        let Some(sent) = self.data.outbox.get(id) else {
            return;
        };
        match self.data.onward(&sent) {
            // Without a link the dispatch puts it back to wait.
            Onward::Unknown => {}
            Onward::Same(binding) => {
                if let Some(over) =
                    sent.text_too_long(self.data.fonso_chat_limit(&sent.agent, self.clock.now()))
                {
                    self.data.outbox.set_state(id, SendState::TooLong(over));
                } else if binding != sent.binding {
                    Shown::quiet(&mut self.data.outbox).resend_over(id, binding);
                }
            }
            Onward::Changed(state) => {
                alfonso_core::log_line!("message {id}: not sent again by itself: {state:?}");
                self.data.outbox.set_state(id, state);
            }
        }
    }
}
