//! Messages Occipital couldn't take for now: it couldn't be reached, was
//! starting or restarting, or was busy, and nothing was taken. Each waits
//! and goes again by itself under its first `clientMessageId`, so Occipital
//! takes it at most once, until a try settles it. Its line reads as on its
//! way for [`MARK_AFTER`], and then says what it waits for.
//!
//! One that Occipital or the runner keeps refusing for now ends as not sent
//! [`GIVE_UP_AFTER`] the first refusal, and waits for the person's Send
//! again. One that can't reach Occipital at all waits without an end.

use std::time::Duration;

use serde_json::Value;
use subc_client_rs::CallError;

use super::{ACCOUNT_WAIT_FLOOR, ACCOUNT_WAITS, Outbox, SendState, Sent, now_ms, runner_code};
use crate::wire::transcript::{MODEL_LIST_WITHDRAWN, ModelList};
use crate::wire::unsent::{MARK_AFTER, resend_wait};

#[cfg(test)]
mod tests;

/// How long the app tries a message again by itself that Occipital or the
/// runner keeps refusing for now, counted from the first refusal, or from
/// the time that refusal named. It counts while the app is closed, too.
pub const GIVE_UP_AFTER: Duration = Duration::from_secs(10 * 60);

/// Why a waiting message no longer goes by itself: its Alfonso left the
/// computer the person sent it to.
pub const MOVED_SINCE: &str = "This Fonso has moved to another computer since you sent this";
/// The same, for an Alfonso whose session or runner on that computer is
/// another one now.
pub const CHAT_CHANGED_SINCE: &str = "This Fonso\u{2019}s chat has changed since you sent this";

/// A refusal of a message, by Occipital or by the runner through it, that
/// can pass by itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForNow {
    /// What is wrong with the list of AI models, when the refusal says that
    /// is why.
    pub model_list: Option<ModelList>,
    /// The refusal is about the model's accounts: none is free to take the
    /// message now.
    pub account: bool,
    /// How long the refusal asked to be left alone. With none, how long the
    /// message is left alone is the app's own choice: the person may still
    /// send it sooner, and nothing else makes the wait shorter.
    pub named: Option<Duration>,
}

impl ForNow {
    /// What a refusal in `result` says, when that is what it is.
    pub(super) fn of(result: &Result<Vec<u8>, CallError>) -> Option<Self> {
        let Err(CallError::Module(refusal)) = result else {
            return None;
        };
        Some(Self::of_refusal(refusal))
    }

    /// What `refusal` says, for one already known to pass by itself.
    pub(in crate::wire) fn of_refusal(refusal: &subc_protocol::ErrorBody) -> Self {
        let detail = refusal.detail.as_ref();
        let withdrawn = runner_code(refusal) == Some(MODEL_LIST_WITHDRAWN);
        Self {
            model_list: withdrawn.then(|| ModelList::of_refusal(detail)).flatten(),
            account: runner_code(refusal).is_some_and(|code| ACCOUNT_WAITS.contains(&code)),
            named: detail
                .and_then(|detail| detail.get("retryAfterMs"))
                .and_then(Value::as_u64)
                .map(Duration::from_millis),
        }
    }
}

/// Why a message waits and how long it has.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Waiting {
    /// Occipital or this computer couldn't be reached, rather than being
    /// busy or starting.
    pub(super) unreachable: bool,
    /// How long Occipital or the runner last asked to be left alone, when
    /// it said.
    pub(super) retry_after: Option<Duration>,
    /// Why Occipital or the runner refused it on the last try. None when
    /// the last try never reached Occipital.
    pub(super) refused: Option<String>,
    /// The last refusal was about the model's accounts
    /// ([`ForNow::account`]).
    pub(super) account: bool,
    /// The last refusal named no time ([`ForNow::named`]).
    pub(super) own_wait: bool,
    /// When [`GIVE_UP_AFTER`] begins to count, in Unix milliseconds: at the
    /// first refusal, or at the time it named. Tries that never reached
    /// Occipital leave it as it is.
    pub(super) counts_from: Option<i64>,
    /// When the message first waited, on the caller's clock.
    since: Option<f64>,
    /// It has waited long enough for its line to say so.
    marked: bool,
    /// When it goes again by itself, on the caller's clock.
    retry_at: Option<f64>,
}

impl Waiting {
    /// A wait restored from the drafts file: it starts again from the
    /// app's first look at it.
    pub(super) fn restored(
        unreachable: bool,
        refused: Option<String>,
        account: bool,
        own_wait: bool,
        counts_from: Option<i64>,
    ) -> Self {
        Self {
            unreachable,
            refused,
            account,
            own_wait,
            counts_from,
            retry_after: own_wait.then_some(ACCOUNT_WAIT_FLOOR),
            ..Self::default()
        }
    }

    /// When the app stops trying, in Unix milliseconds: none while the last
    /// try never reached Occipital.
    fn ends_at(&self) -> Option<i64> {
        self.refused.as_ref()?;
        Some(self.counts_from? + millis(GIVE_UP_AFTER))
    }

    /// Takes in a refusal for `reason` at `now`, in Unix milliseconds. Only
    /// the first one starts the count, so a later one doesn't move the end,
    /// except to wait for a time it names past that end which is further off
    /// than [`GIVE_UP_AFTER`], such as an account's reset in three hours. A
    /// shorter wait named each time would otherwise move the end for ever:
    /// each answer comes a moment after its try, so the last one before the
    /// end names a time just past it.
    fn refuse(&mut self, reason: String, for_now: &ForNow, now: i64) {
        self.refused = Some(reason);
        self.account = for_now.account;
        self.own_wait = for_now.named.is_none();
        if self.own_wait {
            self.retry_after = Some(ACCOUNT_WAIT_FLOOR);
            self.counts_from.get_or_insert(now);
            return;
        }
        let wait = resend_wait(for_now.named);
        let until = now + millis(wait);
        if self
            .counts_from
            .is_none_or(|from| wait > GIVE_UP_AFTER && until > from + millis(GIVE_UP_AFTER))
        {
            self.counts_from = Some(until);
        }
    }
}

fn millis(wait: Duration) -> i64 {
    i64::try_from(wait.as_millis()).unwrap_or(i64::MAX / 4)
}

/// What [`Outbox::due_retries`] found.
#[derive(Debug, Default, PartialEq)]
pub struct Retries {
    /// The messages that go again now, by id, each ready to be handed on.
    pub due: Vec<String>,
    /// When the next wait ends or the next line changes, on the caller's
    /// clock.
    pub next: Option<f64>,
    /// A message's line began to say that it waits, or that it wasn't sent
    /// because the app stopped trying.
    pub marked: bool,
}

impl Sent {
    /// Whether its line says it waits for Occipital, and whether that is
    /// because Occipital or this computer couldn't be reached; none while it
    /// hasn't waited [`MARK_AFTER`] yet, or doesn't wait. A try the app makes
    /// by itself leaves the line as it was.
    pub fn waits(&self) -> Option<bool> {
        let waiting = self.waiting.as_ref().filter(|waiting| waiting.marked)?;
        matches!(self.state, SendState::TryLater(_) | SendState::Sending)
            .then_some(waiting.unreachable)
    }

    /// Whether the app sends it again by itself, under its first id: it
    /// waits for Occipital, which couldn't take it for now.
    pub fn resends(&self) -> bool {
        self.waiting.is_some() && matches!(self.state, SendState::TryLater(_))
    }

    /// Starts or keeps the wait of a message that ended as `state` says:
    /// one Occipital couldn't take for now waits, when it may go again
    /// under its id; any other stops waiting. `retry_after` is how long
    /// Occipital or the runner asked to be left alone, and `for_now` their
    /// refusal, when that is how it ended.
    pub(super) fn wait_on(
        &mut self,
        unreachable: bool,
        retry_after: Option<Duration>,
        for_now: Option<ForNow>,
        now: i64,
    ) {
        let may_wait = !self.renew && self.movement.is_none() && !self.session.is_empty();
        let SendState::TryLater(reason) = &self.state else {
            self.waiting = None;
            return;
        };
        if !may_wait {
            self.waiting = None;
            return;
        }
        let waiting = self.waiting.get_or_insert_with(Waiting::default);
        waiting.unreachable = unreachable;
        waiting.retry_after = retry_after;
        waiting.retry_at = None;
        let Some(for_now) = for_now else {
            waiting.refused = None;
            waiting.account = false;
            waiting.own_wait = false;
            return;
        };
        waiting.refuse(reason.clone(), &for_now, now);
        if waiting.own_wait {
            // Only a time the runner named holds back the person's Try now.
            self.not_before = None;
        }
        self.end_wait(now);
    }

    /// Why Occipital or the runner refused it for now, and until when the
    /// app keeps trying, in Unix milliseconds: while it waits, also during
    /// a try, and only when the last answer was such a refusal.
    pub(super) fn keeps_trying(&self) -> Option<(&str, i64)> {
        let waiting = self.waiting.as_ref()?;
        Some((waiting.refused.as_deref()?, waiting.ends_at()?))
    }

    /// Whether the app stops trying before the time it may go again, so
    /// that a line that names that time would promise a try that never comes.
    pub(super) fn ends_before_its_next_try(&self) -> bool {
        self.keeps_trying()
            .is_some_and(|(_, end)| self.not_before.is_some_and(|next| end <= next))
    }

    /// Whether it waits for one of the model's accounts to be free: the last
    /// answer said that none could take it.
    pub(super) fn waits_for_account(&self) -> bool {
        self.waiting.as_ref().is_some_and(|waiting| waiting.account)
    }

    /// Ends the wait of a message the app has tried long enough by `wall`,
    /// in Unix milliseconds; whether it did. It keeps its id, so the
    /// person's Send again can't make it arrive twice.
    fn end_wait(&mut self, wall: i64) -> bool {
        let over = self.resends()
            && self
                .waiting
                .as_ref()
                .and_then(Waiting::ends_at)
                .is_some_and(|end| end <= wall);
        if over {
            crate::log_line!("message {}: refused for too long, not tried again", self.id);
            self.waiting = None;
            self.not_before = None;
        }
        over
    }
}

impl Outbox {
    /// Takes every waiting message whose wait is over at `now` to go again
    /// by itself under its first id, starts the wait of each that has none,
    /// and marks each that has waited [`MARK_AFTER`]. `now` is in seconds on
    /// a clock that only moves forward, the same at every call. A message
    /// that goes is left on its way and ready, for the next advance to
    /// hand it on.
    pub fn due_retries(&mut self, now: f64) -> Retries {
        self.due_retries_at(now, now_ms())
    }

    /// [`Self::due_retries`], with `wall` the time in Unix milliseconds:
    /// a wait the runner named for the model's accounts holds a message
    /// until then ([`Sent::not_before`]), whatever the other clock says.
    pub fn due_retries_at(&mut self, now: f64, wall: i64) -> Retries {
        let mut retries = Retries::default();
        let mut soonest = |at: f64| {
            retries.next = Some(retries.next.map_or(at, |next: f64| next.min(at)));
        };
        for sent in &mut self.sent {
            // Before its next try: none goes out once the end has come.
            if sent.end_wait(wall) {
                retries.marked = true;
                continue;
            }
            let Some(waiting) = sent.waiting.as_mut() else {
                continue;
            };
            let since = *waiting.since.get_or_insert(now);
            if !waiting.marked {
                let at = since + MARK_AFTER.as_secs_f64();
                if at <= now {
                    waiting.marked = true;
                    retries.marked = true;
                } else {
                    soonest(at);
                }
            }
            if !matches!(sent.state, SendState::TryLater(_)) {
                continue;
            }
            if let Some(end) = waiting.ends_at() {
                soonest(now + (end - wall) as f64 / 1000.);
            }
            let wait = resend_wait(waiting.retry_after).as_secs_f64();
            let mut at = *waiting.retry_at.get_or_insert(now + wait);
            if at <= now
                && let Some(until) = sent.not_before.filter(|&until| wall < until)
            {
                at = now + (until - wall) as f64 / 1000.;
                waiting.retry_at = Some(at);
            }
            if at <= now {
                waiting.retry_at = None;
                sent.state = SendState::Sending;
                sent.not_before = None;
                sent.ready = true;
                retries.due.push(sent.id.clone());
            } else {
                soonest(at);
            }
        }
        retries
    }

    /// Lets message `id`, which the app sends again by itself, go over the
    /// link its computer has now, numbered `binding`. The number it held is
    /// that of the link the person pressed Send on, which a restart of the
    /// app or a new link ends. The caller has checked that the computer, the
    /// session and the runner are still those of that press. Only a message
    /// that waits, and so never got through, is changed: one that may have
    /// arrived goes again on a press alone. Returns whether it was.
    pub fn resend_over(&mut self, id: &str, binding: Option<u64>) -> bool {
        let Some(sent) = self
            .sent
            .iter_mut()
            .find(|sent| sent.id == id && sent.waiting.is_some() && !sent.uncertain)
        else {
            return false;
        };
        sent.binding = binding;
        true
    }

    /// Makes every waiting message's wait over, so the next
    /// [`Self::due_retries`] sends it: the link to Occipital came back, or
    /// the person came back to a window. A wait the runner named still
    /// holds, and so does the app's own after a refusal that named none.
    pub fn retry_waiting_now(&mut self) {
        for sent in &mut self.sent {
            if sent.resends()
                && let Some(waiting) = sent.waiting.as_mut().filter(|waiting| !waiting.own_wait)
            {
                waiting.retry_at = Some(f64::NEG_INFINITY);
            }
        }
    }
}
