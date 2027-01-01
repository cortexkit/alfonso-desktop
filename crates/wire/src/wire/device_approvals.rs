//! Device approvals from callosum: a device asking to join the person's
//! account, or one being removed from it, which this computer can approve or
//! cancel.
//!
//! `callosum.device_approvals_read {}` fetches the pending cards with this
//! computer's own credential; callosum rebuilds each card's fingerprint and
//! its 12-digit code from the devices' full keys.
//! `callosum.device_approval_answer {kind, id, decision, code, revision}`
//! approves or cancels one. Callosum checks the card's revision and the code
//! the person typed before it signs or sends anything. Cancelling a join may
//! leave the code out, and this app does, since it only refuses entry and
//! the joins worth cancelling come from devices the person cannot see;
//! callosum still checks a code that is given.
//! Approving shows the daemon's prompt; cancelling does not. Account merges
//! cannot be answered here and are not listed.
//!
//! The matching watch sends full snapshots only while the cards are on
//! screen. Every read goes to the cloud, so timed reads run every [`REREAD`]
//! only while the watch is down; explicit checks and answers still read at
//! once. A read that fails keeps what was read before. Once an answer has
//! been sent, a lost reply
//! cannot prove the account did not apply it, so the app never sends it
//! again by itself and says the answer may have landed. Callosum sends its
//! replies bare. The contract is Connected Devices'
//! [push-wire.md](https://github.com/cortexkit/callosum), "Local
//! device approvals", pinned by its `device-approval-ops-v1.6` vectors.

use std::{
    sync::{Arc, atomic::AtomicI64},
    time::{Duration, Instant},
};

use serde_json::Value;
use subc_client_rs::{CallError, CallOptions, SubcConsumer};
use tokio::sync::mpsc;

use super::{Op, SnapshotEvent, SnapshotWatch, call_options, request};

/// How often visible cards are read while the watch is down.
pub const REREAD: Duration = Duration::from_secs(30);

/// What a card asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A device joining the account, possibly replacing another.
    Join,
    /// A device being removed from the account.
    Removal,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Join => "join",
            Kind::Removal => "removal",
        }
    }
}

/// One pending device approval.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub kind: Kind,
    pub id: String,
    /// Callosum uses this to refuse answers to a card that has changed since
    /// it was shown. Older cards do not carry a revision.
    pub revision: Option<String>,
    /// As whoever enrolled the device named it.
    pub device_name: String,
    /// Such as "macos" or "linux".
    pub platform: String,
    /// The device key's digest. Callosum derives a join's 12-digit code from
    /// it, so the app never computes or shows a join's code, and shows at
    /// most a short prefix of the fingerprint.
    pub fingerprint: String,
    /// The 12 digits callosum computed for a removal. A join's card carries
    /// none: its code must come from the joining device's own screen, which
    /// is what proves it is the device asking. The one exception is this
    /// app's own request to join, whose code the app holds itself.
    pub code: Option<String>,
    pub created_at: Option<i64>,
    /// When it joins, or the removal happens, unless cancelled.
    pub due_at: Option<i64>,
    /// Why the account holds it past `due_at`, when it does; `due_at` is
    /// then only the earliest time.
    pub hold: Option<String>,
    /// A join that replaces another device.
    pub replaces: bool,
    /// A computer joining with one sign-in, so the account and Connected
    /// Devices learn it in one approval. Only a join carries it.
    pub computer_pair: bool,
}

/// A decision on a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Approve,
    Cancel,
}

impl Decision {
    fn name(self) -> &'static str {
        match self {
            Decision::Approve => "approve",
            Decision::Cancel => "cancel",
        }
    }
}

/// Cloud times come as decimal strings; a number is read too.
fn time(value: &Value, key: &str) -> Option<i64> {
    match value.get(key)? {
        Value::String(text) => text.parse().ok(),
        other => other.as_i64(),
    }
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

/// One card, or why this app cannot read it.
fn card(value: &Value) -> Result<Card, String> {
    let id = text(value, "id").ok_or("a device approval without its id")?;
    let kind = match value.get("kind").and_then(Value::as_str) {
        Some("join") => Kind::Join,
        Some("removal") => Kind::Removal,
        other => {
            return Err(format!(
                "device approval {id} is waiting, of a kind this version doesn’t show: {other:?}"
            ));
        }
    };
    let computer_pair = value.get("computer_pair").and_then(Value::as_bool) == Some(true);
    if computer_pair && kind != Kind::Join {
        return Err(format!(
            "device approval {id} marks a computer joining on a card that isn’t a join"
        ));
    }
    let code =
        text(value, "code").filter(|c| c.len() == 12 && c.bytes().all(|b| b.is_ascii_digit()));
    if kind == Kind::Removal && code.is_none() {
        return Err(format!(
            "device approval {id} has no code this app can read"
        ));
    }
    Ok(Card {
        revision: text(value, "revision"),
        device_name: text(value, "device_name")
            .ok_or_else(|| format!("device approval {id} has no device name"))?,
        platform: text(value, "platform").unwrap_or_default(),
        fingerprint: text(value, "fingerprint").unwrap_or_default(),
        code,
        created_at: time(value, "created_at_ms"),
        due_at: time(value, "activate_after_ms").or_else(|| time(value, "execute_after_ms")),
        hold: text(value, "automatic_hold"),
        replaces: value.get("predecessor").is_some_and(|p| !p.is_null()),
        computer_pair,
        kind,
        id,
    })
}

/// A list from either an account read or its watch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub cards: Vec<Card>,
    /// Requests the service counted but couldn't list. Older services omit
    /// the count as well, so absence does not prove that the count is zero.
    pub unreadable: Option<u64>,
}

impl From<Vec<Card>> for Listing {
    fn from(cards: Vec<Card>) -> Self {
        Self {
            cards,
            unreadable: None,
        }
    }
}

/// A `callosum.device_approvals_read` reply, with a log line for each card
/// that was sent but this app could not read.
pub fn cards(reply: &Value) -> Result<(Listing, Vec<String>), String> {
    let reply = reply.get("result").unwrap_or(reply);
    let mut cards = Vec::new();
    let mut unreadable = Vec::new();
    for value in reply
        .get("approvals")
        .and_then(Value::as_array)
        .ok_or("device approvals without their list")?
    {
        match card(value) {
            Ok(card) => cards.push(card),
            Err(line) => unreadable.push(line),
        }
    }
    Ok((
        Listing {
            cards,
            unreadable: reply.get("unreadable").and_then(Value::as_u64),
        },
        unreadable,
    ))
}

/// A read reply and each watch notice carry the same list directly in the body.
fn list_reply(bytes: &[u8]) -> Result<(Listing, Vec<String>), String> {
    serde_json::from_slice::<Value>(bytes)
        .map_err(|error| format!("Device approvals this app cannot read: {error}"))
        .and_then(|reply| cards(&reply))
}

/// The code as the person typed it, without the hyphens and spaces the CLI
/// also accepts, when it is 12 digits.
pub fn typed_code(typed: &str) -> Option<String> {
    let digits: String = typed
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    (digits.len() == 12 && digits.bytes().all(|b| b.is_ascii_digit())).then_some(digits)
}

/// Whether `decision` on `card` needs a code typed: every answer does except
/// cancelling a join.
pub fn needs_code(card: &Card, decision: Decision) -> bool {
    !(card.kind == Kind::Join && decision == Decision::Cancel)
}

/// The params of `callosum.device_approval_answer`; include only a code the
/// person gave and a revision that came with the card being answered.
pub fn answer_params(card: &Card, decision: Decision, code: Option<&str>) -> Value {
    let mut params =
        serde_json::json!({ "decision": decision.name(), "id": card.id, "kind": card.kind.name() });
    if let Some(code) = code {
        params["code"] = code.into();
    }
    if let Some(revision) = &card.revision {
        params["revision"] = revision.as_str().into();
    }
    params
}

/// Why a read failed, in words for the person.
fn read_failure(error: &CallError, retries: bool) -> String {
    match error {
        CallError::Module(refusal) => match refusal.code.as_str() {
            "fed_not_ready" => "This computer isn\u{2019}t set up for device approvals yet.".into(),
            "fed_not_authorized" => concat!(
                crate::module_name!(CALLOSUM),
                " doesn\u{2019}t share device approvals with this app."
            )
            .into(),
            code => super::read_refusal(
                "callosum",
                "the device approvals",
                code,
                &refusal.message,
                retries,
                None,
            ),
        },
        other => super::out_of_reach("callosum", other),
    }
}

/// Distinguishes a refusal from an answer the account may already have taken.
pub fn answer_failure(error: &CallError, kind: Kind, decision: Decision) -> Answer {
    match error {
        CallError::Module(refusal) => {
            super::log_write_refusal("callosum", Op::CallosumDeviceApprovalAnswer.name(), refusal);
            if unconfirmed(&refusal.code, refusal.detail.as_ref(), kind, decision) {
                Answer::Unconfirmed
            } else if let Some(sentence) = super::operator_confirmation::sentence(refusal) {
                if super::operator_confirmation::setup_required(refusal) {
                    Answer::RefusedSetup(sentence)
                } else {
                    Answer::Refused(sentence)
                }
            } else {
                Answer::Refused(refused(&refusal.code, refusal.detail.as_ref()))
            }
        }
        // The request may have reached callosum and the account before the
        // route was lost.
        other => lost_answer(other),
    }
}

/// The account may have taken the answer before the call stopped.
pub fn lost_answer(error: impl std::fmt::Display) -> Answer {
    log_line!(
        "callosum {}: {error}",
        Op::CallosumDeviceApprovalAnswer.name()
    );
    Answer::Unknown(
        "Your answer may have reached your account. Check again before answering.".into(),
    )
}

/// Approving a new device when the account holds as many as it may. Nothing
/// was decided, and the request keeps waiting; the phone says the same.
pub const ACCOUNT_FULL: &str = "Your account has no room for another device. Remove one you don\u{2019}t use, then approve this one again.";

/// Used while rereading an answer that the service said was sent.
pub const UNCONFIRMED: &str = "The answer went out, but nobody confirmed it. It may have counted.";

fn reason(detail: Option<&Value>) -> Option<&str> {
    detail?.get("reason")?.as_str()
}

fn cloud_code(detail: Option<&Value>) -> Option<&str> {
    detail?.get("cloud_code")?.as_str()
}

fn unconfirmed(code: &str, detail: Option<&Value>, kind: Kind, decision: Decision) -> bool {
    match code {
        "fed_target_unavailable" => reason(detail) == Some("unconfirmed"),
        "fed_device_approval_refused" => match cloud_code(detail) {
            // The account could have stored the decision even though the
            // service could not get a usable answer for it.
            Some("approval_unavailable") => true,
            // The removal is already recorded; another answer must not be
            // offered until the new list says whether it still waits.
            Some("removal_conflict") => kind == Kind::Removal && decision == Decision::Approve,
            _ => false,
        },
        _ => false,
    }
}

/// Why callosum refused an answer, in words for the person.
fn refused(code: &str, detail: Option<&Value>) -> String {
    let number = |key: &str| detail.and_then(|d| d.get(key)).and_then(Value::as_i64);
    match code {
        // One code covers several refusals; `detail.reason` tells them apart.
        // Without a reason the answer itself was malformed.
        "fed_bad_request" => match reason(detail) {
            Some("code_mismatch") => "That code doesn\u{2019}t match. Nothing was sent.".into(),
            Some("card_changed") => {
                "This request changed since you opened it. Read it again; nothing was sent.".into()
            }
            Some("not_found") => "This request is no longer waiting. Nothing was sent.".into(),
            Some("unreadable") => {
                "This request needs a newer Alfonso to be shown. Nothing was sent.".into()
            }
            _ => concat!(
                crate::module_name!(CALLOSUM),
                " couldn\u{2019}t read this answer. Nothing was sent."
            )
            .into(),
        },
        "fed_operator_confirmation_refused" => {
            "The prompt was declined or couldn\u{2019}t be shown. Nothing was sent.".into()
        }
        "fed_operator_confirmation_backoff" => match number("retry_after_ms") {
            Some(ms) => format!(
                "Too many prompts in a row. Try again in {} s.",
                (ms + 999) / 1000
            ),
            None => "Too many prompts in a row. Try again shortly.".into(),
        },
        // The account's own code says when waiting doesn't help, although a
        // time to try again may stand beside it.
        "fed_device_approval_refused" if cloud_code(detail) == Some("activation_pending") => {
            ACCOUNT_FULL.into()
        }
        "fed_device_approval_refused" => match number("retry_after_s") {
            Some(s) => format!("Your account is busy. Try again in {s} s."),
            None => super::refusal_words(detail, "Your account refused this.").into(),
        },
        "fed_target_unavailable" => {
            super::refusal_words(detail, "Couldn’t reach your account. Nothing changed.").into()
        }
        "fed_not_ready" => "This computer isn\u{2019}t set up for device approvals yet.".into(),
        "fed_not_authorized" => concat!(
            crate::module_name!(CALLOSUM),
            " doesn\u{2019}t take device approvals from this app."
        )
        .into(),
        _ => super::refusal_words(detail, "This computer refused it. Nothing was sent.").into(),
    }
}

/* ---------------------------------------------------------------- state */

/// How the last answer ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Sending {
        /// Keep the last refusal in sight until the new answer replaces it.
        refusal: Option<(String, bool)>,
    },
    /// The account took it.
    Taken(Decision),
    /// Refused before or without changing anything.
    Refused(String),
    /// Refused with `detail.reason` `setup_required`: this computer's
    /// confirmation setup is missing. Carries Callosum's sentence apart
    /// from that fact so places can offer setting that check up without
    /// searching the sentence's text.
    RefusedSetup(String),
    /// Tried, with no reply to say whether the account applied it. A route
    /// lost on the way may have failed before the request reached the
    /// account, or after it did; the app cannot tell which.
    Unknown(String),
    /// Callosum sent it, but the account did not confirm whether it counted.
    Unconfirmed,
}

/// The pending device approvals, as last read.
#[derive(Default)]
pub struct DeviceApprovals {
    pub read: Option<Result<Listing, String>>,
    /// All panes share the watch and its read/notice arrival queue.
    pub watch: SnapshotWatch<Listing>,
    /// The last read failed; the cards read before stay.
    pub failed: Option<String>,
    /// The last answer sent on each card, by card id, with the card as it
    /// was. One the account took, or may have, outlives its card leaving the
    /// list, so the pane can say how it ended.
    pub answers: std::collections::HashMap<String, (Card, Answer)>,
    /// The person asked to check again: the next read that lands lets a card
    /// whose answer may have landed be answered again, if it is still listed.
    recheck: bool,
    reading: bool,
    asked: Option<Instant>,
}

impl DeviceApprovals {
    /// Forgets refusals that happened only because this computer's check
    /// setup was missing, once the service says it can ask now. Returns
    /// whether any were forgotten.
    pub fn clear_setup_refusals(&mut self) -> bool {
        let before = self.answers.len();
        self.answers
            .retain(|_, (_, answer)| !matches!(answer, Answer::RefusedSetup(_)));
        self.answers.len() != before
    }
    /// Whether the person asked to check again and no successful read has
    /// landed since.
    #[cfg(any(test, feature = "test-support"))]
    pub fn rechecking(&self) -> bool {
        self.recheck
    }

    /// An explicit read is due or in flight. A failed read leaves the card
    /// blocked, but does not stop someone from asking to check again.
    pub fn checking_again(&self) -> bool {
        self.recheck && (self.asked.is_none() || self.reading)
    }

    /// The cards still waiting, as last read; none before a read answers.
    pub fn pending(&self) -> Vec<Card> {
        self.pending_cards().to_vec()
    }

    pub fn pending_cards(&self) -> &[Card] {
        match &self.read {
            Some(Ok(list)) => &list.cards,
            _ => &[],
        }
    }

    /// Reads only when none is in flight: explicit checks go at once, and
    /// timed fallback reads run only while the watch is down.
    pub fn due(&self) -> bool {
        self.due_after(REREAD)
    }

    /// [`Self::due`] with the caller's own gap between timed fallback reads.
    /// An app that keeps this watch open on every page (its title bar counts
    /// the cards) reads more often than one that watches on one page only,
    /// so it asks for a longer gap. An explicit check and the read after an
    /// answer still go at once.
    pub fn due_after(&self, fallback: Duration) -> bool {
        !self.reading
            && (self.asked.is_none()
                || (!self.watch.live() && self.asked.is_some_and(|at| at.elapsed() >= fallback)))
    }

    /// Records a read as under way.
    pub fn begin_read(&mut self) {
        self.reading = true;
        self.asked = Some(Instant::now());
    }

    /// Lets the next read go out however recently the last one did.
    pub fn ask_now(&mut self) {
        self.asked = None;
    }

    /// Notes that the person asked to check again: the next read that lands
    /// lets a card whose answer may have landed be answered again, if it is
    /// still listed.
    pub fn want_recheck(&mut self) {
        self.recheck = true;
    }

    /// Records an answer to `card` as sending.
    pub fn sending(&mut self, card: &Card) {
        let refusal = self
            .answers
            .get(&card.id)
            .and_then(|(_, answer)| match answer {
                Answer::Refused(reason) => Some((reason.clone(), false)),
                Answer::RefusedSetup(reason) => Some((reason.clone(), true)),
                _ => None,
            });
        self.answers
            .insert(card.id.clone(), (card.clone(), Answer::Sending { refusal }));
    }

    /// Records how an answer to `card` went, and lets the next read go out at
    /// once.
    pub fn answered(&mut self, card: Card, answer: Answer) {
        self.answers.insert(card.id.clone(), (card, answer));
        self.asked = None;
    }

    /// Takes a read that landed.
    pub fn landed(&mut self, result: Result<(Listing, Vec<String>), String>) {
        // An answer clears `asked` for the follow-up read. A read already
        // under way then cannot settle that answer, even if it arrives later.
        let fresh = self.reading && self.asked.is_some();
        self.reading = false;
        let recheck = result.is_ok() && std::mem::take(&mut self.recheck);
        self.apply_snapshot(result, recheck, fresh);
    }

    fn apply_snapshot(
        &mut self,
        result: Result<(Listing, Vec<String>), String>,
        recheck: bool,
        fresh: bool,
    ) {
        match result {
            Ok((list, unreadable)) => {
                for line in unreadable {
                    // Every read lists it again while it waits.
                    if alfonso_chat::log::is_news(&line, "") {
                        log_line!("device approvals: skipped {line}");
                    }
                }
                // A refusal is kept only for a card still listed; how a card
                // the person answered ended stays. After a check again, a
                // card still listed is still waiting, so an answer that may
                // have landed did not, and it can be answered again.
                self.answers.retain(|id, (_, answer)| {
                    let listed = list.cards.iter().any(|c| c.id == *id);
                    match answer {
                        Answer::Unknown(_) if recheck => !listed,
                        Answer::Unconfirmed => !fresh,
                        Answer::Taken(_) | Answer::Unknown(_) => true,
                        Answer::Sending { .. } | Answer::Refused(_) | Answer::RefusedSetup(_) => {
                            listed
                        }
                    }
                });
                if self.read.as_ref().and_then(|read| read.as_ref().ok()) != Some(&list) {
                    self.read = Some(Ok(list));
                }
                self.failed = None;
            }
            Err(reason) => {
                log_line!("device approvals: {reason}");
                if matches!(self.read, Some(Ok(_))) {
                    self.failed = Some(reason);
                } else {
                    self.read = Some(Err(reason));
                }
            }
        }
    }

    /// Watch notices use the read's snapshot application without consuming
    /// an explicit recheck or clearing an in-flight read.
    pub fn apply(&mut self, event: SnapshotEvent<Listing>) {
        self.watch.status(&event);
        match event {
            SnapshotEvent::Read(result) | SnapshotEvent::HintRead(_, _, result) => {
                self.landed(result)
            }
            SnapshotEvent::Notice(list, unreadable)
            | SnapshotEvent::Versioned(_, list, unreadable, _) => {
                self.apply_snapshot(Ok((list, unreadable)), false, false);
            }
            SnapshotEvent::Down(Some(reason)) | SnapshotEvent::WatchDown(_, Some(reason)) => {
                log_line!("device approvals: the watch ended: {reason}");
            }
            SnapshotEvent::Down(None)
            | SnapshotEvent::WatchDown(_, None)
            | SnapshotEvent::Stopped
            | SnapshotEvent::WatchStopped(_)
            | SnapshotEvent::WatchNotOffered(_)
            | SnapshotEvent::Hint(..) => {}
        }
    }

    /// Answers for cards no longer listed: those the account took, or may
    /// have taken.
    pub fn ended(&self) -> Vec<(Card, Answer)> {
        let pending = self.pending();
        let mut ended: Vec<(Card, Answer)> = self
            .answers
            .values()
            .filter(|(card, _)| !pending.iter().any(|c| c.id == card.id))
            .cloned()
            .collect();
        ended.sort_by(|a, b| a.0.id.cmp(&b.0.id));
        ended
    }
}

/// Reads the pending cards from callosum.
pub async fn fetch(consumer: &SubcConsumer) -> Result<(Listing, Vec<String>), String> {
    let (target, identity, body) = request(Op::CallosumDeviceApprovalsRead, &read_params());
    read_outcome(super::call(consumer, target, identity, body, call_options()).await)
}

/// A read fetches all pending device approvals, without selecting a device.
pub fn read_params() -> Value {
    serde_json::json!({})
}

/// Reads the approvals reply in the form Callosum sends, or explains a refusal.
pub fn read_outcome(reply: Result<Vec<u8>, CallError>) -> Result<(Listing, Vec<String>), String> {
    match reply {
        Ok(bytes) => list_reply(&bytes),
        Err(error) => Err(read_failure(&error, false)),
    }
}

/// One watch for every pane showing approvals. Dropping its subscription
/// after the idle grace lets callosum stop its shared cloud refresher.
pub async fn watch_approvals(
    consumer: Arc<SubcConsumer>,
    wanted: Arc<AtomicI64>,
    tx: mpsc::UnboundedSender<SnapshotEvent<Listing>>,
) {
    super::watch_snapshots(
        consumer,
        Op::CallosumDeviceApprovalsWatch,
        wanted,
        tx,
        list_reply,
        |error| read_failure(error, true),
    )
    .await;
}

/// Sends `decision` on `card` with the code the person typed, and says how
/// it went. An answer that wasn't plainly taken is logged.
pub async fn send_answer(
    consumer: &SubcConsumer,
    card: &Card,
    decision: Decision,
    code: Option<String>,
) -> Answer {
    let params = answer_params(card, decision, code.as_deref());
    let (target, identity, body) = request(Op::CallosumDeviceApprovalAnswer, &params);
    answer_outcome(
        card,
        decision,
        super::call(
            consumer,
            target,
            identity,
            body,
            answer_options(card.kind, decision),
        )
        .await,
    )
}

/// How long an answer waits: Callosum asks the person at this computer before it
/// sends an approval. Its newer versions ask before a removal is called off, too,
/// because that keeps a device in the account. Turning a new device away asks
/// nothing.
fn answer_options(kind: Kind, decision: Decision) -> CallOptions {
    super::operation_options(
        Op::CallosumDeviceApprovalAnswer,
        call_options(),
        Some(!matches!((kind, decision), (Kind::Join, Decision::Cancel))),
    )
}

/// Says whether an answer was taken, refused, or may have reached the account.
pub fn answer_outcome(
    card: &Card,
    decision: Decision,
    reply: Result<Vec<u8>, CallError>,
) -> Answer {
    let answer = match reply {
        Ok(_) => Answer::Taken(decision),
        Err(error) => answer_failure(&error, card.kind, decision),
    };
    if !matches!(answer, Answer::Taken(_)) {
        log_line!("device approvals: {}: {answer:?}", card.id);
    }
    answer
}

#[cfg(any(test, feature = "test-support"))]
pub mod tests {
    use super::*;

    /// Every recorded approval asked the person at the computer once
    /// (`operator_prompts`), and turning a new device away didn't.
    #[test]
    fn an_answer_that_asks_the_person_waits_for_them() {
        let waits = |kind, decision| answer_options(kind, decision).timeout.as_secs();
        assert_eq!(waits(Kind::Join, Decision::Approve), 300);
        assert_eq!(waits(Kind::Removal, Decision::Approve), 300);
        assert_eq!(waits(Kind::Removal, Decision::Cancel), 300);
        assert_eq!(waits(Kind::Join, Decision::Cancel), 20);
    }

    #[test]
    fn local_management_approval_notices_replace_the_full_snapshot() {
        let all: Value =
            serde_json::from_str(fixture!("local-management-watches-v3/cases.json")).unwrap();
        let case = &all["cases"][1];
        assert_eq!(case["id"], "device_approvals_watch_resolved");
        assert_eq!(case["caller"], "direct");
        assert_eq!(
            case["request"]["method"],
            Op::CallosumDeviceApprovalsWatch.name()
        );
        assert_eq!(case["request"]["params"], serde_json::json!({}));
        assert_eq!(Op::CallosumDeviceApprovalsWatch.module(), "callosum");
        let notices = case["notices"].as_array().unwrap();
        assert_eq!(notices.len(), 2);
        let mut state = DeviceApprovals::default();
        for (i, notice) in notices.iter().enumerate() {
            let (cards, unreadable) = list_reply(&serde_json::to_vec(notice).unwrap()).unwrap();
            assert!(unreadable.is_empty());
            state.apply(SnapshotEvent::Notice(cards, unreadable));
            assert_eq!(state.pending().len(), 1 - i);
            if i == 0 {
                assert_eq!(
                    state.pending()[0],
                    Card {
                        kind: Kind::Join,
                        id: "01ARZ3NDEKTSV4RRFFQ69G5FAW".into(),
                        revision: Some("1".into()),
                        device_name: "Office computer".into(),
                        platform: "macos".into(),
                        // Join cards carry no fingerprint since the v2.1 samples.
                        fingerprint: String::new(),
                        code: None,
                        created_at: Some(1000),
                        due_at: Some(172801000),
                        hold: Some("coverage_incomplete".into()),
                        replaces: false,
                        computer_pair: false,
                    }
                );
                state.apply(SnapshotEvent::Down(Some("refused".into())));
                state.landed(Err("unreachable".into()));
                assert_eq!(
                    state.pending().len(),
                    1,
                    "failures retain the last good cards"
                );
            }
        }
    }

    #[test]
    fn local_management_approval_notices_preserve_reads_and_explicit_rechecks() {
        let mut state = DeviceApprovals::default();
        let mut rx = state.watch.receiver().unwrap();
        assert!(state.watch.receiver().is_none());
        let tx = state.watch.sender();
        let cards = sample_cards();
        state.answered(cards[0].clone(), Answer::Unknown("lost".into()));
        state.want_recheck();
        state.begin_read();
        tx.send(SnapshotEvent::Notice(cards.clone().into(), Vec::new()))
            .unwrap_or_else(|_| panic!("queue closed"));
        tx.send(SnapshotEvent::Read(Ok((cards.clone().into(), Vec::new()))))
            .unwrap_or_else(|_| panic!("queue closed"));
        state.apply(rx.try_recv().unwrap());
        assert!(state.reading && state.rechecking());
        assert!(state.answers.contains_key(&cards[0].id));
        state.apply(rx.try_recv().unwrap());
        assert!(!state.reading && !state.rechecking());
        assert!(!state.answers.contains_key(&cards[0].id));
        state.asked = Some(Instant::now() - REREAD);
        assert!(!state.due(), "healthy watches suppress timed reads");
        state.ask_now();
        assert!(state.due());
        state.begin_read();
        state.answered(cards[0].clone(), Answer::Taken(Decision::Cancel));
        assert!(
            !state.due(),
            "a read already in flight still finishes first"
        );
        state.landed(Ok((cards.into(), Vec::new())));
        assert!(
            state.due(),
            "an answer requires another fresh read even with a live watch"
        );
        state.begin_read();
        state.landed(Ok((Vec::new().into(), Vec::new())));
        state.asked = Some(Instant::now() - REREAD);
        state.apply(SnapshotEvent::Down(None));
        assert!(state.due(), "a down watch retains the timed fallback");
    }

    pub fn case(id: &str) -> Value {
        recorded_case(fixture!("device-approval-ops-v1.6/cases.json"), id)
    }

    #[cfg(test)]
    fn legacy_case(id: &str) -> Value {
        recorded_case(fixture!("device-approval-ops-v1/cases.json"), id)
    }

    fn recorded_case(fixture: &str, id: &str) -> Value {
        let all: Value = serde_json::from_str(fixture).unwrap();
        all["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
            .unwrap_or_else(|| panic!("no case {id}"))
            .clone()
    }

    /// The approval fingerprint of the samples' synthetic join keys, as this
    /// app derives it from its own keys. Callosum stopped putting it on join
    /// cards (device-approval-ops-v1.3), so tests that play this app supply it.
    pub const OWN_FINGERPRINT: &str =
        "8b5391699779104ad11d3b6f1eac7bd57ff27610650560a3177a3da8b9dc8dd9";

    /// The cards of callosum's first sample: a join and a removal.
    pub fn sample_cards() -> Vec<Card> {
        cards(&case("read_each_answerable_kind")["reply"])
            .unwrap()
            .0
            .cards
    }

    #[test]
    fn a_read_gives_a_join_and_a_removal_with_their_times_and_hold() {
        let read = case("read_each_answerable_kind");
        assert_eq!(
            read["request"]["method"],
            Op::CallosumDeviceApprovalsRead.name()
        );
        let (Listing { cards, .. }, unreadable) = cards(&read["reply"]).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let join = &cards[0];
        assert_eq!(
            (join.kind, join.device_name.as_str(), join.platform.as_str()),
            (Kind::Join, "Office computer", "macos")
        );
        assert_eq!(
            (join.created_at, join.due_at),
            (Some(4000000000000), Some(4000172800000)),
            "string times are read"
        );
        assert_eq!(join.hold.as_deref(), Some("coverage_incomplete"));
        assert!(!join.replaces);
        let removal = &cards[1];
        assert_eq!(
            (removal.kind, removal.due_at, removal.hold.as_ref()),
            (Kind::Removal, Some(4000172800000), None)
        );
    }

    /// Two accounts that will be linked wait like a join does, but the person
    /// can only stop that, and this version has no page for it. Taken for a
    /// join, it could be approved.
    #[test]
    fn a_link_of_two_accounts_is_neither_shown_nor_counted_and_logged_once() {
        let mut reply = case("read_each_answerable_kind")["reply"].clone();
        let mut link = reply["approvals"][0].clone();
        link["kind"] = "link".into();
        link["id"] = "01ARZ3NDEKTSV4RRFFQ69G5LNK".into();
        reply["approvals"].as_array_mut().unwrap().push(link);
        let mut state = DeviceApprovals::default();
        let logged = crate::log::capture(|| {
            for _ in 0..3 {
                state.landed(cards(&reply));
            }
        });
        let shown: Vec<_> = state.pending().iter().map(|card| card.kind).collect();
        assert_eq!(shown, [Kind::Join, Kind::Removal]);
        let [line] = logged.as_slice() else {
            panic!("three reads of the same card gave {logged:?}");
        };
        assert!(
            line.contains(
                "01ARZ3NDEKTSV4RRFFQ69G5LNK is waiting, of a kind this version doesn’t show"
            ),
            "{line}"
        );
    }

    #[test]
    fn an_answer_sends_what_callosum_recorded_for_each_kind_and_decision() {
        let (Listing { cards, .. }, _) =
            cards(&legacy_case("read_each_answerable_kind")["reply"]).unwrap();
        for (name, card, decision, code) in [
            (
                "approve_success",
                &cards[0],
                Decision::Approve,
                Some("877037854794"),
            ),
            (
                "cancel_success",
                &cards[0],
                Decision::Cancel,
                Some("877037854794"),
            ),
            (
                "join_cancel_without_code",
                &cards[0],
                Decision::Cancel,
                None,
            ),
            (
                "removal_approve_success",
                &cards[1],
                Decision::Approve,
                Some("877037854794"),
            ),
            (
                "removal_cancel_success",
                &cards[1],
                Decision::Cancel,
                Some("877037854794"),
            ),
        ] {
            let recorded = case(name);
            assert_eq!(
                recorded["request"]["method"],
                Op::CallosumDeviceApprovalAnswer.name()
            );
            assert_eq!(
                answer_params(card, decision, code),
                recorded["request"]["params"],
                "{name}"
            );
            assert!(recorded.get("reply").is_some(), "{name} succeeded");
        }
        // Only cancelling a join goes without a code.
        assert!(!needs_code(&cards[0], Decision::Cancel));
        assert!(
            needs_code(&cards[0], Decision::Approve) && needs_code(&cards[1], Decision::Cancel)
        );
        assert_eq!(cards[0].code, None, "callosum sends no code on a join card");
    }

    /// A computer joining with one sign-in is a join card marked
    /// `computer_pair`, answered with the code from its own screen like any
    /// join; the mark is refused on any other kind of card.
    #[test]
    fn a_computer_joining_with_one_sign_in_is_a_marked_join() {
        let (Listing { cards: read, .. }, unreadable) =
            cards(&case("pair_read_marks_a_computer")["reply"]).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert!(!read[0].computer_pair && !read[1].computer_pair);
        let pair = &read[2];
        assert_eq!(
            (pair.kind, pair.device_name.as_str(), pair.computer_pair),
            (Kind::Join, "Studio computer", true)
        );
        assert_eq!((pair.code.as_deref(), pair.replaces), (None, false));
        let (Listing { cards: legacy, .. }, _) =
            cards(&legacy_case("pair_read_marks_a_computer")["reply"]).unwrap();
        for (name, decision) in [
            ("pair_approve_success", Decision::Approve),
            ("pair_cancel_success", Decision::Cancel),
        ] {
            let recorded = case(name);
            assert_eq!(
                answer_params(&legacy[2], decision, Some("672945872477")),
                recorded["request"]["params"],
                "{name}"
            );
            let (answered, _) =
                cards(&serde_json::json!({"approvals": [recorded["reply"]["approval"]]})).unwrap();
            assert!(answered.cards[0].computer_pair, "{name}");
        }
        let mut removal = case("pair_read_marks_a_computer")["reply"]["approvals"][1].clone();
        removal["computer_pair"] = serde_json::json!(true);
        let (none, unreadable) = cards(&serde_json::json!({"approvals": [removal]})).unwrap();
        assert!(none.cards.is_empty());
        assert_eq!(unreadable.len(), 1);
    }

    #[test]
    fn a_device_approval_answer_omits_revision_for_an_older_card() {
        let (Listing { cards, .. }, unreadable) =
            cards(&legacy_case("pair_read_marks_a_computer")["reply"]).unwrap();
        assert!(unreadable.is_empty());
        let params = &case("pair_approve_success")["request"]["params"];
        let answer = answer_params(&cards[2], Decision::Approve, params["code"].as_str());
        assert!(answer.get("revision").is_none(), "sent {answer}");
        assert_eq!(&answer, params);
    }

    #[test]
    fn each_recorded_refusal_reads_in_plain_words() {
        let read = |error: Value| {
            let refusal = serde_json::from_value(error).unwrap();
            match answer_failure(&CallError::Module(refusal), Kind::Join, Decision::Approve) {
                Answer::Refused(words) | Answer::RefusedSetup(words) => words,
                other => panic!("a refusal read as {other:?}"),
            }
        };
        let words = |name: &str| read(case(name)["error"].clone());
        assert_eq!(
            words("bad_code_nothing_sent"),
            "That code doesn\u{2019}t match. Nothing was sent."
        );
        assert_eq!(
            words("removal_bad_code_nothing_sent"),
            "That code doesn\u{2019}t match. Nothing was sent."
        );
        // The dialog never sends a join's approval without its code, so this
        // malformed answer reads as one Callosum couldn't read.
        assert_eq!(
            words("join_approve_without_code"),
            "Connected Devices couldn\u{2019}t read this answer. Nothing was sent."
        );
        assert_eq!(
            words("pair_approve_stale_revision"),
            "This request changed since you opened it. Read it again; nothing was sent."
        );
        assert_eq!(words("operator_refusal"), "You declined. Nothing was sent.");
        // The same refusal as v1.5 of the samples recorded it, with no reason.
        assert_eq!(
            read(serde_json::json!({
                "code": "fed_operator_confirmation_refused",
                "message": "operator confirmation declined or unavailable; nothing sent",
            })),
            "The prompt was declined or couldn\u{2019}t be shown. Nothing was sent."
        );
        assert_eq!(
            words("answer_not_direct"),
            "Connected Devices doesn\u{2019}t take device approvals from this app."
        );
        let busy = serde_json::json!({ "retry_after_s": 30 });
        assert_eq!(
            refused("fed_device_approval_refused", Some(&busy)),
            "Your account is busy. Try again in 30 s."
        );
        // A full account gives a time as well, and waiting doesn't help it.
        let full = serde_json::json!({
            "cloud_code": "activation_pending", "http_status": 503, "retry_after_s": 60
        });
        assert_eq!(
            refused("fed_device_approval_refused", Some(&full)),
            ACCOUNT_FULL
        );
    }

    /// Why the person's confirmation is missing shows in Callosum's own
    /// sentence, with no second line about waiting; an older Callosum's
    /// refusal keeps the words it had.
    #[test]
    fn a_missing_confirmation_shows_callosums_sentence() {
        use crate::wire::operator_confirmation::samples::{older, refusals};
        let words =
            |refusal| answer_failure(&CallError::Module(refusal), Kind::Join, Decision::Approve);
        let refusals = refusals("Nothing was sent.");
        for refusal in &refusals {
            let expected = if crate::wire::operator_confirmation::setup_required(refusal) {
                Answer::RefusedSetup(refusal.message.clone())
            } else {
                Answer::Refused(refusal.message.clone())
            };
            assert_eq!(words(refusal.clone()), expected);
        }
        for (at, today) in [
            (
                0,
                "The prompt was declined or couldn\u{2019}t be shown. Nothing was sent.",
            ),
            (4, "Too many prompts in a row. Try again in 5 s."),
            (5, "Too many prompts in a row. Try again shortly."),
        ] {
            assert_eq!(words(older(&refusals[at])), Answer::Refused(today.into()));
        }
    }

    #[test]
    fn a_typed_code_drops_hyphens_and_spaces_and_must_be_twelve_digits() {
        assert_eq!(
            typed_code(" 8770-3785-4794 ").as_deref(),
            Some("877037854794")
        );
        assert_eq!(
            typed_code("8770 3785 4794").as_deref(),
            Some("877037854794")
        );
        assert_eq!(typed_code("87703785479"), None, "eleven digits");
        assert_eq!(typed_code("yes"), None);
    }

    #[test]
    fn a_join_without_its_code_reads_and_a_removal_without_one_does_not() {
        let mut reply = case("read_each_answerable_kind")["reply"].clone();
        reply["approvals"][0]
            .as_object_mut()
            .unwrap()
            .remove("code");
        reply["approvals"][1]
            .as_object_mut()
            .unwrap()
            .remove("code");
        let (Listing { cards, .. }, unreadable) = cards(&reply).unwrap();
        assert_eq!(
            (cards.len(), cards[0].kind, cards[0].code.as_ref()),
            (1, Kind::Join, None)
        );
        assert_eq!(
            unreadable.len(),
            1,
            "a removal's code is what the person retypes"
        );
    }

    #[test]
    fn checking_again_frees_only_a_card_the_read_still_lists() {
        let cards = sample_cards();
        let mut state = DeviceApprovals::default();
        state.landed(Ok((cards.clone().into(), Vec::new())));
        for card in &cards {
            state.answers.insert(
                card.id.clone(),
                (card.clone(), Answer::Unknown("lost".into())),
            );
        }
        // A plain read keeps both: neither answer is known not to have landed.
        state.landed(Ok((cards.clone().into(), Vec::new())));
        assert_eq!(state.answers.len(), 2);
        // After a check again the join is still listed, so it is still
        // waiting; the removal is gone, so its answer most likely landed.
        state.recheck = true;
        state.landed(Ok((vec![cards[0].clone()].into(), Vec::new())));
        assert!(
            !state.answers.contains_key(&cards[0].id),
            "a card still waiting can be answered again"
        );
        assert!(matches!(
            state.answers.get(&cards[1].id),
            Some((_, Answer::Unknown(_)))
        ));
        assert_eq!(state.ended().len(), 1);
    }

    #[test]
    fn callosum_recordings_unconfirmed_answer_waits_for_a_read_started_after_it() {
        let cards = sample_cards();
        let id = &cards[1].id;
        let read = || Ok((cards.clone().into(), Vec::new()));
        let mut state = DeviceApprovals::default();
        state.begin_read();
        state.answered(cards[1].clone(), Answer::Unconfirmed);
        assert!(!state.due(), "only one read may be in flight");
        state.landed(read());
        assert!(
            state.due(),
            "the read begun before the answer is not enough"
        );
        assert!(matches!(state.answers[id].1, Answer::Unconfirmed));

        state.begin_read();
        state.apply(SnapshotEvent::Notice(cards.clone().into(), Vec::new()));
        assert!(matches!(state.answers[id].1, Answer::Unconfirmed));
        state.landed(Err("the read did not answer".into()));
        assert!(matches!(state.answers[id].1, Answer::Unconfirmed));
        state.ask_now();
        state.begin_read();
        state.landed(read());
        assert!(!state.answers.contains_key(id));
        assert_eq!(state.pending_cards()[1].id, *id);
    }

    #[test]
    fn callosum_recordings_unavailable_without_a_reason_is_still_a_refusal() {
        let body = serde_json::from_value(serde_json::json!({
            "code": "fed_target_unavailable",
            "message": "the request did not reach the service"
        }))
        .unwrap();
        assert_eq!(
            answer_failure(&CallError::Module(body), Kind::Removal, Decision::Approve),
            Answer::Refused("Couldn’t reach your account. Nothing changed.".into())
        );
    }

    #[test]
    fn a_cloud_conflict_or_missing_confirmation_can_mean_a_decision_was_stored() {
        for (code, status) in [("removal_conflict", 409), ("approval_unavailable", 503)] {
            // Written by hand from the Callosum error reply built by
            // `cloud_failure`. Its client also uses approval_unavailable when
            // it has no usable reply.
            let body = serde_json::from_value(serde_json::json!({
                "code": "fed_device_approval_refused",
                "message": "the account could not confirm the decision",
                "detail": {"cloud_code": code, "http_status": status, "retry_after_s": 30}
            }))
            .unwrap();
            let error = CallError::Module(body);
            for kind in [Kind::Join, Kind::Removal] {
                for decision in [Decision::Approve, Decision::Cancel] {
                    let got = answer_failure(&error, kind, decision);
                    if code == "approval_unavailable"
                        || (kind == Kind::Removal && decision == Decision::Approve)
                    {
                        assert_eq!(got, Answer::Unconfirmed);
                    } else {
                        assert_eq!(
                            got,
                            Answer::Refused("Your account is busy. Try again in 30 s.".into())
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn callosum_recordings_the_watch_and_read_share_the_unreadable_count() {
        let all: Value =
            serde_json::from_str(fixture!("device-approval-ops-v1.8/cases.json")).unwrap();
        let reply = &all["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["id"] == "read_counts_what_it_cannot_read")
            .unwrap()["reply"];
        let (listed, skipped) = list_reply(&serde_json::to_vec(reply).unwrap()).unwrap();
        assert_eq!((listed.cards.len(), listed.unreadable), (2, Some(1)));
        assert!(skipped.is_empty());
        let wrapped = serde_json::json!({"result": reply});
        let wrapped = read_outcome(Ok(serde_json::to_vec(&wrapped).unwrap())).unwrap();
        assert_eq!(wrapped, (listed.clone(), skipped.clone()));

        let mut state = DeviceApprovals::default();
        state.apply(SnapshotEvent::Notice(listed.clone(), skipped));
        state.landed(Err("the read did not answer".into()));
        assert_eq!(state.read, Some(Ok(listed)));
        let older = case("read_each_answerable_kind");
        state.landed(cards(&older["reply"]));
        assert_eq!(state.read.unwrap().unwrap().unreadable, None);
    }

    #[test]
    fn a_card_of_an_unknown_kind_leaves_the_rest() {
        let mut reply = case("read_each_answerable_kind")["reply"].clone();
        reply["approvals"][0]["kind"] = "merge".into();
        let (cards, unreadable) = cards(&reply).unwrap();
        assert_eq!((cards.cards.len(), unreadable.len()), (1, 1));
    }
}
