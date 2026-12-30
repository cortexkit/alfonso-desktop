//! What the outbox learns from the chat's list.
//!
//! Chat Views serves a chat as one list of entries, and a message sent from
//! this app is the entry whose name is the message's own `clientMessageId`.
//! So whether a message arrived is never a question of its words, its time or
//! its place: the entry of its name says it, or Chat Views says that it never
//! had one.
//!
//! # The rules
//!
//! 1. **The entry is the message.** A message whose entry the list has was
//!    taken by its host, whatever became of the answer to its request
//!    ([`Outbox::settle_from`]).
//! 2. **While its request is out** an entry changes only one thing about a
//!    message: it goes when it arrived or was withdrawn. For everything else
//!    the answer is awaited, because the answer belongs to that request. Until
//!    then the list draws the entry anyway.
//! 3. **No entry says something only when the list reaches the chat's end** and
//!    is up to date. Even then the message can stand far above what is held. So
//!    Chat Views is asked for it by name ([`Outbox::asks_for`]).
//! 4. **What Chat Views never had goes again** under the same id
//!    ([`Outbox::never_seen`]), but only while the host can still recognise
//!    a repeat of an unanswered request under that id.
//! 5. **A message stays here** with its words, quotes and files until it
//!    arrived, was withdrawn, or the person deletes it or takes it back to edit.
//!    So one that was refused after its host took it can still be edited and
//!    sent again.
//! 6. **What was never delivered goes along with its Fonso.** A Fonso that gets
//!    another harness begins a new session, and Chat Views puts the messages that
//!    the last one refused, or that nobody can say arrived, into the new one's
//!    list under their own names. Such a message then belongs to the new session
//!    here, too ([`Outbox::follow`]).

use std::time::Duration;

use alfonso_chat::list::shared::{Held, Kind, State, View};

use super::moving::Wait;
use super::{
    Behind, Choice, Key, Outbox, QueuedSend, SendState, Sent, Upload, Zone, now_ms,
    standing as stands,
};
use crate::module_names::OCCIPITAL;
use crate::wire::unsent::CLOSED_WHILE_SENDING;

mod model_retry;
#[cfg(test)]
mod tests;
pub use model_retry::QuotaRetry;

/// How many entries one read asks for by name at most.
const ASKED_AT_ONCE: usize = 100;

/// What a message remembers of the chat's list.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Listed {
    /// Chat Views was asked for it by name, and the answer isn't in.
    asked: Option<Asked>,
    /// Chat Views never had it, and still the app may not send it again by
    /// itself. It isn't asked for again until it was sent again.
    never_seen: bool,
    /// The ending that its state was made from. An entry stays as it is for
    /// days, and must not undo what happened to the message since.
    ended: Option<QueuedSend>,
    /// The list had an entry of it that waited or ended. If that entry is gone
    /// from a list that is up to date, somebody may have withdrawn it.
    had_entry: bool,
}

/// What was known of a message when it was asked for by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    /// The answer to its request was lost.
    Lost,
    /// Its host had taken it, and may have ended it since.
    Accepted,
}

impl Listed {
    pub(super) fn quota_refused(&self) -> bool {
        self.ended.as_ref().is_some_and(|entry| {
            entry.unsent()
                && entry.reason.as_deref() == Some("error")
                && entry.runner_code.as_deref() == Some("account_limit_exhausted")
        })
    }

    pub(super) fn restored(never_seen: bool, had_entry: bool) -> Self {
        Self {
            never_seen,
            had_entry,
            ..Self::default()
        }
    }

    pub(super) fn had_entry(&self) -> bool {
        self.had_entry
    }

    pub(super) fn never_seen(&self) -> bool {
        self.never_seen
    }

    /// Another request for the message was answered or lost, so what was said
    /// before about its arrival is over.
    pub(super) fn went_again(&mut self) {
        self.never_seen = false;
    }
}

/// What [`Outbox::settle_from`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settled {
    /// The messages the chat has now. They are still in the outbox, for the
    /// caller to keep their pictures first and then let them go
    /// ([`Outbox::drop_ids`]). They are named again until it does.
    pub arrived: Vec<Arrived>,
    /// How long until Send again comes back on a message whose refusal named
    /// a time. The caller draws again then.
    pub wait: Option<Duration>,
    /// Something in the outbox is different: a message stands differently, or
    /// one that was withdrawn is gone.
    pub changed: bool,
}

/// A message that the chat has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrived {
    /// Its name in the outbox and in the list.
    pub id: String,
    /// The name it is stored under, which alerts, search and links use.
    pub message: Option<String>,
}

/// Where a Fonso's messages go now.
#[derive(Clone, Copy, Debug)]
pub struct Home<'a> {
    pub agent: &'a str,
    pub chat: &'a Key,
    /// The runner that has the chat, if that is known.
    pub runner: Option<&'a str>,
    /// The paired computer it is on, by its fingerprint and the number of the link
    /// to it. None for this computer.
    pub computer: Option<&'a str>,
    pub binding: Option<u64>,
}

impl Sent {
    /// Whether its request is under way. One that is ready has it still before it.
    fn is_out(&self) -> bool {
        self.state == SendState::Sending && !self.ready
    }

    /// It is one of this chat's from here on.
    fn move_to(&mut self, home: &Home<'_>) {
        (self.harness, self.session) = home.chat.clone();
        self.runner = home.runner.map(str::to_owned);
        self.computer = home.computer.map(str::to_owned);
        self.binding = home.binding;
        // What the last session was given of its files, the new one hasn't.
        self.uploads.fill(Upload::NotDone);
        self.attempted = None;
        self.listed = Listed::default();
    }

    fn is_of(&self, session: &str, harness: &str) -> bool {
        !session.is_empty() && self.session == session && self.harness == harness
    }

    /// What was known of it, for a message whose arrival only its entry can
    /// tell.
    fn open(&self) -> Option<Asked> {
        match self.state {
            _ if self.listed.never_seen => None,
            _ if self.cached_account().is_some() => Some(Asked::Accepted),
            SendState::Unknown(_) => Some(Asked::Lost),
            SendState::Taken | SendState::Held => Some(Asked::Accepted),
            SendState::Sending => None,
            _ => self.listed.had_entry.then_some(Asked::Accepted),
        }
    }

    /// Whether its entry says something that its state doesn't yet.
    fn is_news(&self, entry: &QueuedSend) -> bool {
        if self.is_out() {
            false
        } else if let Some(code) = self.cached_account() {
            entry.unsent()
                && entry.runner_code.as_deref() == Some(code)
                && entry.ended_at_ms.is_some()
        } else if entry.held() {
            self.state != SendState::Held
        } else if entry.runner_queued() {
            self.state != SendState::Taken
        } else {
            self.listed.ended.as_ref() != Some(entry)
        }
    }

    /// Chat Views can correct the pool snapshot on an existing refusal. Only
    /// replace its display evidence; the message has not been refused again.
    fn take_pool_update(&mut self, entry: &QueuedSend) -> bool {
        let Some(previous) = &self.listed.ended else {
            return false;
        };
        if previous.pool_reset == entry.pool_reset
            || (previous.account_limit_reset().is_none() && entry.account_limit_reset().is_none())
        {
            return false;
        }
        let mut corrected = previous.clone();
        corrected.pool_reset.clone_from(&entry.pool_reset);
        if corrected != *entry {
            return false;
        }
        self.evidence = super::refusal::Evidence::queued(entry, self);
        self.listed.ended = Some(corrected);
        true
    }

    /// Its host has it, whatever this app made of the answer. Nothing sends it
    /// again from here on, also not a try that was due or a move that ends.
    fn accepted(&mut self) {
        self.state = SendState::Taken;
        self.refusal = None;
        self.evidence = None;
        self.not_before = None;
        self.renew = false;
        self.model_list = None;
        self.uncertain = false;
        self.waiting = None;
        self.movement = None;
        self.ready = false;
        self.listed.never_seen = false;
        self.listed.ended = None;
    }

    /// Whether it may be in the chat under an id this app has forgotten. A
    /// message whose files the model refuses goes a second time under a new id,
    /// with the files named by their paths. The drafts file has that id before the
    /// message leaves, unless its disk doesn't answer or an older version of the
    /// app wrote it. So if the app closed in between, that nobody has seen the
    /// first id proves nothing.
    fn may_go_by_another_id(&self) -> bool {
        !self.files.is_empty()
            && matches!(&self.state, SendState::Unknown(why) if why == CLOSED_WHILE_SENDING)
    }
}

impl Outbox {
    /// Brings every message of a chat to where the chat's list has it. Called
    /// after each change of the list and after each answer to a send.
    ///
    /// A runner that took over a session keeps the session's id, and a message
    /// sent during the change can land in its chat. So a message counts as
    /// arrived in either of the two. How one waits or ended is told only by the
    /// chat it went to.
    pub fn settle_from(&mut self, session: &str, harness: &str, held: &Held) -> Settled {
        self.settle_from_at(session, harness, held, now_ms())
    }

    /// [`Self::settle_from`] at `now`, in Unix milliseconds.
    pub fn settle_from_at(
        &mut self,
        session: &str,
        harness: &str,
        held: &Held,
        now: i64,
    ) -> Settled {
        let mut settled = Settled::default();
        let mut news = Vec::new();
        let mut withdrawn = Vec::new();
        self.sent.retain_mut(|sent| {
            if session.is_empty() || sent.session != session {
                return true;
            }
            let is_here = sent.harness == harness;
            if is_here && held.is_withdrawn(&sent.id) {
                if sent.replacement.is_some() {
                    withdrawn.push(sent.id.clone());
                }
                crate::log_line!("message {}: withdrawn from the chat", sent.id);
                settled.changed = true;
                return false;
            }
            let Some(entry) = held.entry(&sent.id) else {
                return true;
            };
            if entry.kind != Kind::Person {
                return true;
            }
            if sent.is_listed_retry() {
                // This device has no local copy to reconcile with a refusal
                // of the replacement. Its own entry now tells the whole story.
                settled.arrived.push(Arrived {
                    id: sent.id.clone(),
                    message: entry.message.clone(),
                });
                return true;
            }
            match QueuedSend::of_entry(entry) {
                None => settled.arrived.push(Arrived {
                    id: sent.id.clone(),
                    message: entry.message.clone(),
                }),
                Some(entry) if is_here && sent.is_news(&entry) => {
                    if sent.take_pool_update(&entry) {
                        settled.changed = true;
                    } else {
                        news.push(entry);
                    }
                }
                Some(_) => {}
            }
            true
        });
        for id in withdrawn {
            self.stop_replacements(&id);
        }
        // A watch can establish acceptance before a delayed response, or
        // after reopening with the first request still unconfirmed.
        for arrived in &settled.arrived {
            settled.changed |= self.accepted_replacement(&arrived.id);
        }
        for entry in news {
            let id = &entry.client_message_id;
            let wait = self.hear(id, &entry, now);
            if entry.held() || entry.runner_queued() {
                self.accepted_replacement(id);
            } else {
                self.stop_replacements(id);
            }
            settled.changed = true;
            settled.wait = settled.wait.into_iter().chain(wait).min();
        }
        settled
    }

    /// Has the messages of a Fonso that its last session never delivered belong to
    /// the chat it has now, as far as that chat's list, `held`, has them as such.
    /// Returns whether there was one. Nothing is sent by this, and
    /// [`Self::settle_from`] then says how each of them stands.
    ///
    /// One whose request is under way waits for its answer, and one that the list
    /// has as waiting or read stays where it went.
    pub fn follow(&mut self, home: &Home<'_>, held: &Held) -> bool {
        let mut changed = false;
        for sent in &mut self.sent {
            let is_elsewhere = !sent.session.is_empty() && !sent.is_of(&home.chat.1, &home.chat.0);
            if sent.agent != home.agent
                || !is_elsewhere
                || sent.is_out()
                || sent.replacement.is_some()
                || sent.cached_account().is_some()
            {
                continue;
            }
            let is_undelivered = held.entry(&sent.id).is_some_and(|entry| {
                entry.kind == Kind::Person && matches!(entry.state, State::Refused | State::Unknown)
            });
            if is_undelivered {
                crate::log_line!("message {}: goes along to {}", sent.id, home.chat.1);
                sent.move_to(home);
                changed = true;
            }
        }
        changed
    }

    /// Takes in what a message's entry says of its way.
    fn hear(&mut self, id: &str, entry: &QueuedSend, now: i64) -> Option<Duration> {
        let sent = self.sent.iter_mut().find(|sent| sent.id == id)?;
        if !matches!(sent.state, SendState::Taken | SendState::Held) {
            sent.accepted();
        }
        sent.listed.had_entry = true;
        let is_over = entry.unsent() || entry.unconfirmed();
        sent.listed.ended = is_over.then(|| entry.clone());
        self.apply_queue_entry(id, entry, now)
    }

    /// The messages of a chat to ask Chat Views for by name: those whose
    /// answer was lost and those it took, also when they ended since, if the
    /// list has no entry of their name although it reaches the chat's end and
    /// is up to date. The oldest first, leaving room in the read for the
    /// original id of each retry from another device.
    ///
    /// The caller says when it asks ([`Self::asked`]) and when the answer is in
    /// ([`Self::answered`]). It must ask the computer the message went to: that
    /// another one never had it proves nothing.
    pub fn asks_for(&self, session: &str, harness: &str, held: &Held) -> Vec<String> {
        // What is held of the whole chat counts for the Simple view as well.
        if held.resume(View::Simple).is_none() {
            return Vec::new();
        }
        self.sent
            .iter()
            .filter(|sent| sent.is_of(session, harness))
            .filter(|sent| sent.open().is_some() && sent.listed.asked.is_none())
            .filter(|sent| held.entry(&sent.id).is_none() && !held.is_withdrawn(&sent.id))
            .scan(0, |entries, sent| {
                *entries += 1 + usize::from(sent.is_listed_retry());
                (*entries <= ASKED_AT_ONCE).then(|| sent.id.clone())
            })
            .collect()
    }

    /// Chat Views is being asked for the messages `ids`.
    pub fn asked(&mut self, ids: &[String]) {
        for sent in self.sent.iter_mut().filter(|sent| ids.contains(&sent.id)) {
            sent.listed.asked = sent.open();
        }
    }

    /// The answer to that is in, or none will come. Called last, after the
    /// answer went into the list and through [`Self::settle_from`] and
    /// [`Self::never_seen`]: from here on a message that is still open is asked
    /// for again.
    pub fn answered(&mut self, ids: &[String]) {
        for sent in self.sent.iter_mut().filter(|sent| ids.contains(&sent.id)) {
            sent.listed.asked = None;
        }
    }

    /// Chat Views never had the messages `ids`. Returns whether one of them
    /// stands differently now.
    ///
    /// One whose answer was lost never arrived. It goes again by itself under
    /// its id, from its place among the Fonso's messages, like one that surely
    /// hasn't left. One that has moved on since it was asked for, because the
    /// person sent it again or its entry came, stays as it is.
    ///
    /// Two are left to the person, as messages that may have arrived: one that
    /// Chat Views had said it took, and one with files that was on its way when
    /// the app closed, which can be in the chat under a second id. One that had
    /// ended without being delivered stays as it is.
    pub fn never_seen(&mut self, ids: &[String]) -> bool {
        let mut changed = false;
        for id in ids {
            let Some(index) = self.sent.iter().position(|sent| sent.id == *id) else {
                continue;
            };
            let sent = &mut self.sent[index];
            let asked = sent.listed.asked.take();
            match sent.open() {
                Some(Asked::Lost) if sent.is_listed_retry() => {}
                Some(Asked::Lost) if sent.replacement.is_some() => {
                    // This is a replacement, not a first send. Only an explicit
                    // retry with its saved ids can resolve a missing receipt.
                    sent.listed.never_seen = true;
                }
                Some(Asked::Lost) if sent.may_go_by_another_id() => {
                    crate::log_line!("message {id}: never seen, but it may have a second id");
                    sent.listed.never_seen = true;
                }
                Some(Asked::Lost) => {
                    crate::log_line!("message {id}: never seen, so it goes again");
                    self.go_again(index);
                    changed = true;
                }
                Some(Asked::Accepted)
                    if sent.is_listed_retry() && asked == Some(Asked::Accepted) =>
                {
                    // A missing entry cannot undo a positive receipt or allow a repeat.
                    sent.state = SendState::Unconfirmed;
                    changed = true;
                }
                Some(Asked::Accepted) if asked == Some(Asked::Accepted) => {
                    crate::log_line!("message {id}: {OCCIPITAL} took it and says it never had it");
                    sent.listed.never_seen = true;
                    if matches!(sent.state, SendState::Taken | SendState::Held) {
                        sent.state = SendState::Unknown(format!("{OCCIPITAL} lost it"));
                        sent.uncertain = true;
                        changed = true;
                    }
                }
                _ => {}
            }
        }
        changed
    }

    /// A lost listed retry can go again only after the same read shows the
    /// original still refused and its replacement never seen.
    pub fn confirm_missing_listed_retries(&mut self, ids: &[String], held: &Held) -> bool {
        let mut changed = false;
        for sent in &mut self.sent {
            if sent.is_listed_retry()
                && sent.listed.asked == Some(Asked::Lost)
                && sent.open() == Some(Asked::Lost)
                && ids.contains(&sent.id)
                && held.entry(&sent.id).is_none()
                && !held.is_withdrawn(&sent.id)
                && sent
                    .replacing()
                    .and_then(|id| held.entry(id))
                    .is_some_and(QuotaRetry::can_retry_listed)
            {
                sent.listed.never_seen = true;
                changed = true;
            }
        }
        changed
    }

    /// Lets a message that never arrived go again by itself. While others to
    /// the same Fonso wait for a move to end, it waits with them, in its own
    /// place among them. Otherwise the later ones would all go before it.
    fn go_again(&mut self, index: usize) {
        let moving = self.has_move_queue(&self.sent[index].agent);
        let sent = &mut self.sent[index];
        sent.uncertain = false;
        sent.repeat_after_lost = true;
        sent.refusal = None;
        sent.evidence = None;
        sent.not_before = None;
        if moving && sent.computer.is_none() {
            sent.state = SendState::DeferredByMove;
            sent.movement = Some(Wait::default());
            sent.ready = true;
            return;
        }
        sent.state = SendState::TryLater(format!("it never reached {OCCIPITAL}"));
        sent.wait_on(false, None, None, now_ms());
    }

    /// What the person can do with the message `id`, in the order it is drawn.
    /// Nothing for a message that this app didn't send, or that it has let go.
    ///
    /// Two of them also hang on the chat, and the caller leaves them out where
    /// it doesn't allow them. Send now needs a running turn that this app may
    /// add to ([`promotable_ids`]). Send again on a file that couldn't be placed
    /// ([`Sent::placement_offer`]) needs the chat to be where it was.
    ///
    /// [`promotable_ids`]: alfonso_chat::list::now::Now::promotable_ids
    pub fn offers(&self, id: &str) -> Vec<Choice> {
        self.offers_at(id, now_ms())
    }

    /// [`Self::offers`] at `now`, in Unix milliseconds.
    pub fn offers_at(&self, id: &str, now: i64) -> Vec<Choice> {
        let Some(sent) = self.sent.iter().find(|sent| sent.id == id) else {
            return Vec::new();
        };
        let waits = !sent.steer && sent.state == SendState::Taken;
        let behind = waits.then(|| Behind {
            name: String::new(),
            send_now: true,
        });
        // The choices hang on none of the words, so no name and no time is
        // looked up for them.
        let nobody = || None;
        let no_time = |_| String::new();
        let at = (now, || now);
        let standing = stands(
            sent,
            behind.as_ref(),
            nobody,
            nobody,
            no_time,
            at,
            Zone::Utc,
        );
        standing.choices().collect()
    }
}
