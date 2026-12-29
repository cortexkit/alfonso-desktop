//! Messages Occipital couldn't take for now: it couldn't be reached, was
//! starting or restarting, or was busy, and nothing was taken. Each waits
//! and goes again by itself under its first `clientMessageId`, so Occipital
//! takes it at most once, until a try settles it. Its line reads as on its
//! way for [`MARK_AFTER`], and then says what it waits for.
//!
//! One that Occipital or the runner keeps refusing for now ends as not sent
//! [`GIVE_UP_AFTER`] the first refusal, and waits for the person's Send
//! again. One that can't reach Occipital at all waits without an end, and so
//! does one whose runner can't take it yet, because the Credential Vault is
//! locked, the chat isn't back from the backup, or its last reply is paused for
//! the person or an account: each can take hours.
//!
//! The messages of one chat arrive in the order they were written: while one
//! waits, those after it wait behind it, also a new one and one the person
//! sends again. Such a press tries the first one at once, and each goes as
//! soon as the one before it was taken, ended as not sent or was deleted.

use std::time::Duration;

use serde_json::Value;
use subc_client_rs::CallError;

use super::{ACCOUNT_WAIT_FLOOR, ACCOUNT_WAITS, Outbox, SendState, Sent, now_ms, runner_code};
use crate::wire::transcript::{
    KEY_UNAVAILABLE, MODEL_LIST_WITHDRAWN, ModelList, RUN_PAUSED, Restoring, Until,
};
use crate::wire::unsent::{MARK_AFTER, resend_wait};

#[cfg(test)]
mod order_tests;
#[cfg(test)]
mod tests;

/// How long the app tries a message again by itself that Occipital or the
/// runner keeps refusing for now, counted from the first refusal, or from
/// the time that refusal named. It counts while the app is closed, too.
pub const GIVE_UP_AFTER: Duration = Duration::from_secs(10 * 60);

/// What a message that got this refusal waits for without an end. None where a try
/// after a while is enough.
fn waits_until(refusal: &subc_protocol::ErrorBody) -> Option<Until> {
    let detail = refusal.detail.as_ref();
    let cause = detail
        .and_then(|detail| detail.get("cause"))
        .and_then(Value::as_str);
    if [runner_code(refusal), cause].contains(&Some(KEY_UNAVAILABLE)) {
        Some(Until::VaultOpens)
    } else if runner_code(refusal) == Some(RUN_PAUSED) {
        Until::of_pause(cause)
    } else {
        Restoring::from_refusal(refusal).map(|_| Until::ChatIsBack)
    }
}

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
    /// What has to happen before the runner can take it, when that is
    /// something no number of tries brings nearer.
    pub until: Option<Until>,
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
            until: waits_until(refusal),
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
    /// What the last refusal said it waits for ([`ForNow::until`]).
    pub(super) until: Option<Until>,
    /// The model the chat had when it began to wait for an account, as
    /// [`Outbox::model_is`] was told. Not kept over a restart.
    model: Option<String>,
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
    /// It goes only once the message before it in its chat has: no time of
    /// its own sends it. What it says is what that message waits for.
    behind: bool,
}

/// What the first waiting message of a chat waits for, for those behind it.
struct Lead {
    reason: Option<String>,
    not_before: Option<i64>,
    model_list: Option<ModelList>,
    waiting: Waiting,
}

impl Waiting {
    /// A wait restored from the drafts file: it starts again from the
    /// app's first look at it.
    pub(super) fn restored(
        unreachable: bool,
        refused: Option<String>,
        account: bool,
        until: Option<Until>,
        own_wait: bool,
        counts_from: Option<i64>,
    ) -> Self {
        Self {
            unreachable,
            refused,
            account,
            until,
            own_wait,
            counts_from,
            retry_after: own_wait.then_some(ACCOUNT_WAIT_FLOOR),
            ..Self::default()
        }
    }

    /// When the app stops trying, in Unix milliseconds: none while the last
    /// try never reached Occipital, or waits for something without an end.
    fn ends_at(&self) -> Option<i64> {
        self.refused.as_ref().filter(|_| self.until.is_none())?;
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
        if !self.account {
            self.model = None;
        }
        self.until = for_now.until;
        if self.until.is_some() {
            // Nothing counts until then, and coming back to a window tries at
            // once.
            self.own_wait = false;
            self.retry_after = Some(for_now.named.unwrap_or(ACCOUNT_WAIT_FLOOR));
            self.counts_from = None;
            return;
        }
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

    /// Whether it goes before the later messages of its chat: it waits, or is
    /// on a try the app made by itself.
    fn goes_first(&self) -> bool {
        self.waiting.is_some() && matches!(self.state, SendState::TryLater(_) | SendState::Sending)
    }

    fn same_chat(&self, other: &Sent) -> bool {
        (&self.agent, &self.computer, &self.harness, &self.session)
            == (
                &other.agent,
                &other.computer,
                &other.harness,
                &other.session,
            )
    }

    /// Waits behind `lead`, and says what that one waits for. A message that
    /// waited already keeps its own time to give up, unless the first one is
    /// tried for longer. Returns whether its line may read differently.
    fn wait_behind(&mut self, lead: Lead) -> bool {
        let own = self.waiting.take().unwrap_or_default();
        let waiting = Waiting {
            counts_from: own.counts_from.max(lead.waiting.counts_from),
            since: own.since,
            marked: own.marked || lead.waiting.marked,
            retry_at: None,
            behind: true,
            ..lead.waiting
        };
        // The first one's state holds no reason during a try.
        let reason = lead.reason.or_else(|| match &self.state {
            SendState::TryLater(reason) => Some(reason.clone()),
            _ => waiting.refused.clone(),
        });
        let state = SendState::TryLater(reason.unwrap_or_default());
        let changed = own != waiting || self.state != state || self.model_list != lead.model_list;
        self.state = state;
        self.not_before = lead.not_before;
        self.model_list = lead.model_list;
        self.waiting = Some(waiting);
        changed
    }

    /// Goes at the next look: no message of its chat is before it now.
    fn comes_first(&mut self) {
        if let Some(waiting) = self.waiting.as_mut().filter(|waiting| waiting.behind) {
            waiting.behind = false;
            waiting.retry_at = Some(f64::NEG_INFINITY);
            self.not_before = None;
        }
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
            waiting.until = None;
            waiting.own_wait = false;
            return;
        };
        waiting.refuse(reason.clone(), &for_now, now);
        if waiting.own_wait || waiting.until.is_some() {
            // Only a time the runner named holds back the person's Try now, and
            // nobody can say when a vault is unlocked or a chat is back.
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

    /// What it waits for without an end, as the last answer said it.
    pub(super) fn waits_until(&self) -> Option<Until> {
        self.waiting.as_ref()?.until
    }

    /// Why the last answer didn't take it, while it waits.
    pub(super) fn refused_for(&self) -> Option<&str> {
        self.waiting.as_ref()?.refused.as_deref()
    }

    /// Goes at the next look, whatever time a refusal named.
    fn try_now_for_new_account(&mut self) {
        self.not_before = None;
        if let Some(waiting) = &mut self.waiting {
            waiting.retry_at = Some(f64::NEG_INFINITY);
        }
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
    /// The first message before number `index` that waits in the same chat.
    fn first_before(&self, index: usize) -> Option<usize> {
        let sent = &self.sent[index];
        self.sent[..index]
            .iter()
            .position(|earlier| earlier.goes_first() && earlier.same_chat(sent))
    }

    fn lead(&self, first: usize) -> Lead {
        let first = &self.sent[first];
        Lead {
            reason: match &first.state {
                SendState::TryLater(reason) => Some(reason.clone()),
                _ => None,
            },
            not_before: first.not_before,
            model_list: first.model_list,
            waiting: first.waiting.clone().unwrap_or_default(),
        }
    }

    /// Lets message number `index`, whose press was let through at `now`, in
    /// Unix milliseconds, wait behind an earlier one of its chat, and lets
    /// that one try at once, whatever wait it was given: the person may have
    /// picked another model since. Returns whether there is one. A message
    /// that may have arrived already, and one that goes as a new one, are
    /// never sent again without a press, so they don't wait here.
    pub(super) fn stand_behind(&mut self, index: usize, now: i64) -> bool {
        let sent = &self.sent[index];
        if sent.uncertain || sent.renew || sent.movement.is_some() || sent.session.is_empty() {
            return false;
        }
        let Some(first) = self.first_before(index) else {
            return false;
        };
        let mut lead = self.lead(first);
        lead.not_before = None;
        let ahead = &mut self.sent[first];
        if ahead.resends() {
            ahead.not_before = None;
            if let Some(waiting) = &mut ahead.waiting {
                waiting.retry_at = Some(f64::NEG_INFINITY);
            }
        }
        let sent = &mut self.sent[index];
        sent.ready = false;
        sent.waiting = Some(Waiting {
            counts_from: Some(now),
            ..Waiting::default()
        });
        sent.wait_behind(lead);
        true
    }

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
        for index in 0..self.sent.len() {
            // Those before it were looked at already, so one that has just
            // ended lets the next one go now.
            let first = self.sent[index]
                .resends()
                .then(|| self.first_before(index))
                .flatten()
                .map(|first| self.lead(first));
            let sent = &mut self.sent[index];
            match first {
                Some(lead) => retries.marked |= sent.wait_behind(lead),
                None => sent.comes_first(),
            }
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
            if waiting.behind {
                continue;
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

    /// The Fonsos a message of whose chat waits for one of the model's
    /// accounts.
    pub fn wait_for_accounts(&self) -> Vec<String> {
        let mut agents: Vec<String> = self
            .sent
            .iter()
            .filter(|sent| sent.resends() && sent.waits_for_account())
            .map(|sent| sent.agent.clone())
            .collect();
        agents.dedup();
        agents
    }

    /// Takes `model`, what the chat of `agent` answers with now. The time a
    /// refusal named belongs to the accounts of the model it was about, so a
    /// message that waited for it tries once when the model is another one. It
    /// keeps its id, so it still arrives at most once. Returns whether one goes.
    pub fn model_is(&mut self, agent: &str, model: &str) -> bool {
        let mut goes = false;
        for sent in &mut self.sent {
            if sent.agent != agent || !sent.resends() || !sent.waits_for_account() {
                continue;
            }
            let Some(waiting) = &mut sent.waiting else {
                continue;
            };
            let before = waiting.model.replace(model.to_owned());
            if before.is_some_and(|before| before != model) && !waiting.behind {
                sent.try_now_for_new_account();
                goes = true;
            }
        }
        goes
    }

    /// The person signed in somewhere: every message that waits for an account
    /// tries once, as the new one may be free.
    pub fn accounts_changed(&mut self) -> bool {
        let mut goes = false;
        for sent in &mut self.sent {
            if sent.resends()
                && sent.waits_for_account()
                && sent.waiting.as_ref().is_some_and(|waiting| !waiting.behind)
            {
                sent.try_now_for_new_account();
                goes = true;
            }
        }
        goes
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
