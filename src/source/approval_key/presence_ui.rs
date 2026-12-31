//! What the window does with a paired computer's presence requests: the
//! one-press rule, the "Confirm it's you" dialog's state, and its presses.
//!
//! A request that follows the person's own press, on that computer's card
//! or on a change in an Alfonso's details, within the input gate's wait for
//! it, opens the system's check at once. That holds only while that press
//! is the one unanswered press on the request's pairing, in every window
//! and among those a closed window left, and the request is the only one
//! from that pairing to arrive at once: a request names its pairing, not
//! the press it follows. A press stays unanswered until its answer comes
//! back readable or a later read settles it, its card's own list says the
//! card left, or the pairing or its watch goes; an answer that couldn't be
//! read only stops it letting a request through. Any other request, or one
//! whose check was cancelled, opens the dialog in the window the person is
//! in. Closing a targeted request leaves it in Approvals. A request shared
//! with other devices needs its own press. Close hides the request on
//! this desktop without answering it on the other devices.

use std::time::Instant;

use alfonso_core::gate::{Awaiting, Operation, PresenceFacts, Press};
use alfonso_core::panes::approval_key::{self as words, System};
use alfonso_core::presence_approval::{
    self as presence, AnswerError, Availability, Decision, ExitReason, ReviewAnswerStatus,
    SignError, hard_end_ms,
};
use alfonso_core::wire::consent::served_time::Clock;
use alfonso_core::wire::paired_approval::presence::PresenceRequest;
use rune::Tx;

use super::{ApprovalKeys, Planned, filing_now, store};
use crate::state::{App, Which, WindowId};

/// How long a request that ended stays in sight, saying why, before it goes.
const ENDED_FOR: i64 = 10_000;

/// One presence request, as the window shows it.
#[derive(Clone, Debug)]
pub(crate) struct Request {
    /// The asking computer's transport fingerprint.
    pub(crate) computer: String,
    pub(crate) request: PresenceRequest,
    pub(crate) phase: Phase,
    pub(crate) refusal: Option<words::Refusal>,
    pub(crate) details_open: bool,
    /// Once shown, the same dialog reports errors and cancellations. Only
    /// a check made directly from the card can still need its first dialog.
    pub(crate) offered: bool,
    /// The paired card whose press this request follows, when its check
    /// opened straight from that press; that card alone waits for it.
    pub(crate) card: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    Open,
    /// The system's check is open: straight from the card's press
    /// (`direct`), or from the dialog's Approve.
    Checking {
        direct: bool,
    },
    Sending {
        decline: bool,
    },
    /// It left; the words say why until `until`, then it goes.
    Ended {
        words: &'static str,
        until: i64,
    },
    NotCounted(words::AnswerFailure),
    /// This computer no longer answers for the asking computer (Turn off):
    /// it shows nowhere, and is kept until the request's hard end, only so
    /// the rules' copy isn't taken for a new request.
    Dropped,
}

pub(super) fn answer_outcome(keys: &mut ApprovalKeys, outcome: presence::AnswerOutcome) {
    let failure = (!outcome.counted).then(|| words::AnswerFailure::from_causes(&outcome.causes));
    if failure.is_some() {
        alfonso_core::log_line!(
            "approval key: answer from {} did not count: {:?}",
            outcome.computer,
            outcome.causes
        );
    }
    match outcome.answer_for {
        presence::AnswerFor::Short(request) => {
            let key = (outcome.computer.clone(), request.request_id.clone());
            if keys
                .requests
                .get(&key)
                .is_some_and(|held| held.request != *request || held.phase == Phase::Dropped)
            {
                return;
            }
            if let Some(failure) = failure {
                keys.requests.insert(
                    key,
                    Request {
                        computer: outcome.computer,
                        request: *request,
                        phase: Phase::NotCounted(failure),
                        refusal: None,
                        details_open: false,
                        offered: false,
                        card: None,
                    },
                );
            } else {
                keys.requests.remove(&key);
            }
        }
        presence::AnswerFor::Review(facts) => review_gate::answer_outcome(keys, &facts, failure),
    }
}

pub(super) fn exited(
    keys: &mut ApprovalKeys,
    key: (String, String),
    reason: &ExitReason,
    now: i64,
) {
    // Its id and why, never its words, so that a check across devices can
    // tell what this one was shown and when it closed.
    alfonso_core::log_line!(
        "approval key: request {} from {} ended: {reason:?}",
        key.1,
        key.0
    );
    // Withdrawn because this computer was turned off there: the person did
    // that themselves, so the request leaves without a word.
    let turned_off = keys.registration.connected_devices(&key.0)
        != Some(alfonso_core::approval_registration::ConnectedDevices::Registered)
        || keys.registration.busy(&key.0)
            == Some(alfonso_core::approval_registration::Busy::TurningOff);
    let words = match reason {
        ExitReason::Answered | ExitReason::Expired => {
            keys.requests.remove(&key);
            return;
        }
        ExitReason::Watch(alfonso_core::wire::paired_approval::presence::EndReason::Withdrawn)
            if turned_off =>
        {
            keys.requests.remove(&key);
            return;
        }
        ExitReason::Watch(alfonso_core::wire::paired_approval::presence::EndReason::Withdrawn)
            if keys
                .requests
                .get(&key)
                .is_some_and(|held| held.request.broadcast_name().is_some()) =>
        {
            words::SHARED_ENDED
        }
        ExitReason::Watch(reason) => words::ended(reason),
        ExitReason::UnknownRequest => words::ALREADY_ANSWERED,
    };
    if let Some(held) = keys.requests.get_mut(&key) {
        held.phase = Phase::Ended {
            words,
            until: now + ENDED_FOR,
        };
    }
}

pub(super) fn sending(keys: &mut ApprovalKeys, key: &(String, String)) {
    if let Some(held) = keys.requests.get_mut(key)
        && matches!(held.phase, Phase::Checking { .. })
    {
        held.phase = Phase::Sending { decline: false };
    }
}

/// The answer came back without ending the request: it was not sent, the
/// other computer refused it, or its result never came. Core has reopened
/// the request or holds it until it learns the result; the screen says
/// which and sends nothing again. A request answered straight from a card's
/// press is offered in the dialog now, so its outcome is never hidden.
pub(super) fn answer_returned(keys: &mut ApprovalKeys, key: &(String, String), not_sent: bool) {
    if let Some(held) = keys.requests.get_mut(key)
        && matches!(held.phase, Phase::Sending { .. })
    {
        held.phase = Phase::Open;
        held.refusal = not_sent.then(|| plain(words::UNSENT));
    }
}

/// The request ended while its answer was on its way, with `words` for
/// why, shown until ten seconds from now.
pub(super) fn ended_with(
    keys: &mut ApprovalKeys,
    key: &(String, String),
    words: &'static str,
    now: i64,
) {
    if let Some(held) = keys.requests.get_mut(key)
        && held.phase != Phase::Dropped
    {
        held.phase = Phase::Ended {
            words,
            until: now + ENDED_FOR,
        };
    }
}

pub(super) fn not_signed(
    keys: &mut ApprovalKeys,
    key: &(String, String),
    error: AnswerError,
    unsigned: Option<store::Unsigned>,
    system: System,
    (now, clock): (i64, Clock),
) {
    let Some(held) = keys.requests.get_mut(key) else {
        return;
    };
    // Only a request whose check this computer opened goes back to waiting
    // for an answer: one that ended, was withdrawn, or this computer no
    // longer answers for while the check was open stays as it is.
    let Phase::Checking { .. } = held.phase else {
        return;
    };
    if held.request.broadcast_name().is_some() && matches!(error, AnswerError::Sign(_)) {
        keys.dismiss_shared(key, now, clock);
        return;
    }
    held.phase = Phase::Open;
    held.refusal = match (error, unsigned) {
        // The daemon's own check (Linux) said no: nothing was sent.
        (AnswerError::Sign(SignError::Cancelled), Some(store::Unsigned::Declined))
            if system == System::Linux =>
        {
            Some(plain(words::DECLINED_APPROVAL))
        }
        // The system's check was cancelled: the dialog offers it again, or
        // Decline.
        (AnswerError::Sign(SignError::Cancelled), _) => None,
        (AnswerError::Sign(SignError::Failed), Some(store::Unsigned::Unavailable)) => {
            Some(plain(words::CHECK_UNAVAILABLE))
        }
        (AnswerError::Sign(SignError::Failed), _) => Some(coded(words::UNSENT, "signing failed")),
        (AnswerError::SignatureDoesNotVerify, _) => {
            Some(coded(words::UNSENT, "signature didn’t verify"))
        }
        // The request changed or left while the check was open; its own
        // state says so.
        (AnswerError::Stale | AnswerError::Gate(_) | AnswerError::Unavailable(_), _) => None,
    };
}

fn plain(words: &str) -> words::Refusal {
    words::Refusal {
        words: words.into(),
        code: None,
        waits: false,
    }
}

fn coded(words: &str, code: &str) -> words::Refusal {
    words::Refusal {
        words: words.into(),
        code: Some(code.into()),
        waits: false,
    }
}

fn facts(request: &PresenceRequest, computer: &str) -> PresenceFacts {
    PresenceFacts {
        computer: computer.into(),
        remote: request.pairing.computer.clone(),
        device_fingerprint: request.pairing.device_fingerprint.clone(),
        pairing_id: request.pairing.pairing_id.clone(),
    }
}

/// Signs for `key`'s request, with the check's reason naming the computer
/// and what is asked.
fn signer(s: &App, key: &(String, String)) -> Option<store::Signer> {
    let keys = &s.data.approval_keys;
    let held = keys.requests.get(key)?;
    let name = s.data.confirmation_name(&key.0, &held.request);
    let summary = &held.request.summary;
    store::Signer::new(
        keys.store.clone(),
        keys.opener.clone(),
        keys.system,
        keys.daemon.clone(),
        alfonso_core::wire::app_confirm::approve_for_computer(&name, summary),
        Some((&name, summary)),
    )
}

/// Starts the signature the consumed press authorized.
fn start(s: &mut App, which: impl Which, key: &(String, String), direct: bool) -> bool {
    let now = filing_now(s.data.approvals.clock_on(Some(&key.0)), s.app_clock_ms());
    let Some(signer) = signer(s, key) else {
        return false;
    };
    let unsigned = signer.unsigned.clone();
    let gate_now = crate::gate::now(s);
    let keys = &mut s.data.approval_keys;
    let Ok(prepared) =
        keys.presence
            .prepare(&keys.registration, &key.0, &key.1, Decision::Approve, now)
    else {
        return false;
    };
    let gate = &mut s.windows.get_mut(which).gate;
    match keys
        .presence
        .start_approve(&keys.registration, prepared, gate, gate_now, now, signer)
    {
        Ok(job) => {
            keys.planned.push(Planned::Sign {
                job,
                unsigned,
                key: key.clone(),
            });
            if let Some(held) = keys.requests.get_mut(key) {
                held.phase = Phase::Checking { direct };
                held.refusal = None;
                held.offered |= !direct;
            }
            keys.changed();
            true
        }
        Err(error) => {
            alfonso_core::log_line!("approval key: approve didn't start: {error:?}");
            false
        }
    }
}

/// The operation Approve on `key`'s request would authorize now.
pub(crate) fn approve_operation(s: &App, key: &(String, String)) -> Option<Operation> {
    let keys = &s.data.approval_keys;
    let now = filing_now(s.data.approvals.clock_on(Some(&key.0)), s.app_clock_ms());
    keys.presence
        .prepare(&keys.registration, &key.0, &key.1, Decision::Approve, now)
        .ok()
        .map(|prepared| prepared.operation())
}

/// Lets the press through to the rules, which use it once.
pub(crate) fn authorize(
    s: &mut App,
    which: impl Which,
    control: &str,
    operation: &Operation,
    press: Press,
) -> bool {
    let now = crate::gate::now(s);
    let gate = s.gate_for(which, operation);
    match gate.authorize(operation.clone(), press, now) {
        Ok(()) => {
            #[cfg(test)]
            crate::gate::passed(operation.clone());
            true
        }
        Err(refusal) => {
            alfonso_core::log_line!("gate: the press on {control} did nothing: {refusal:?}");
            false
        }
    }
}

/// Approve in the dialog, or Return there.
pub(crate) fn approve(
    s: &mut App,
    which: impl Which,
    key: &(String, String),
    control: &str,
    press: Press,
) {
    let which = s.windows.id_of(which);
    // Where the system leaves the check to the daemon and it doesn't offer
    // one, nothing is signed, and the press says why.
    if s.data.approval_keys.system == System::Linux && s.data.approval_keys.daemon.is_none() {
        if let Some(held) = s.data.approval_keys.requests.get_mut(key) {
            held.refusal = Some(plain(words::CHECK_UNAVAILABLE));
            s.data.approval_keys.changed();
        }
        return;
    }
    let Some(operation) = approve_operation(s, key) else {
        return;
    };
    if authorize(s, which, control, &operation, press) {
        start(s, which, key, false);
    }
}

/// Decline in the dialog: an answer with no signature and no check.
pub(crate) fn decline(
    s: &mut App,
    which: impl Which,
    key: &(String, String),
    control: &str,
    press: Press,
) {
    let which = s.windows.id_of(which);
    let now = filing_now(s.data.approvals.clock_on(Some(&key.0)), s.app_clock_ms());
    let keys = &s.data.approval_keys;
    let Ok(prepared) =
        keys.presence
            .prepare(&keys.registration, &key.0, &key.1, Decision::Decline, now)
    else {
        return;
    };
    if !authorize(s, which, control, &prepared.operation(), press) {
        return;
    }
    let gate_now = crate::gate::now(s);
    let keys = &mut s.data.approval_keys;
    let gate = &mut s.windows.get_mut(which).gate;
    match keys
        .presence
        .decline(&keys.registration, prepared, gate, gate_now, now)
    {
        Ok(send) => {
            let (plan, receipt) = send.into_parts();
            let link = keys.watch_link(&key.0);
            keys.planned
                .push(Planned::Answer(plan, receipt, key.clone(), link));
            if let Some(held) = keys.requests.get_mut(key) {
                held.phase = Phase::Sending { decline: true };
                held.refusal = None;
            }
            keys.changed();
        }
        Err(error) => alfonso_core::log_line!("approval key: decline didn't go: {error:?}"),
    }
}

/// Opens or closes the Details fold under a refusal.
pub(crate) fn toggle_details(s: &mut App, key: &(String, String)) {
    let keys = &mut s.data.approval_keys;
    if let Some(held) = keys.requests.get_mut(key) {
        held.details_open = !held.details_open;
        keys.changed();
    }
}

/// The window the person is in: the active one, or else the first.
fn window_in_use(s: &App) -> crate::state::WindowId {
    s.windows
        .ids()
        .into_iter()
        .find(|&window| *s.windows.get(window).window_active)
        .unwrap_or_else(|| s.windows.first_id())
}

/// Takes new requests from the rules, settles ended ones, and moves the
/// countdown. A new request opens the system's check at once only when a
/// single press on a card or in Details waits for it. Otherwise it opens the dialog.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    // Windows Hello's prompt belongs to a window: the store is opened with
    // this one's handle once it has one.
    #[cfg(windows)]
    if matches!(
        s.data.approval_keys.opener,
        store::Opener::System { window: None }
    ) && let Some(handle) = native_handle(s)
    {
        s.data.approval_keys.opener = store::Opener::System {
            window: Some(handle),
        };
    }
    keep_waits(s);
    let review_arrivals = close_review_waits(s);
    let now = s.app_clock_ms();
    let approvals = &*s.data.approvals;
    let now_on = |computer: &str| filing_now(approvals.clock_on(Some(computer)), now);
    let keys = &mut s.data.approval_keys;
    let mut changed = false;
    let monotonic = Instant::now();
    if let Some(until) = keys.presence.expire_answer_results(monotonic) {
        tx.wake_at(tx.clock() + until.saturating_duration_since(monotonic).as_secs_f64());
    }
    for exit in keys.presence.expire(now_on) {
        keys.exited(exit, now);
        changed = true;
    }
    let before = keys.requests.len();
    keys.requests.retain(|_, held| match held.phase {
        Phase::Ended { until, .. } => now < until,
        Phase::Dropped => now_on(&held.computer) < hard_end_ms(&held.request),
        _ => true,
    });
    changed |= keys.requests.len() != before;
    let rows: Vec<(String, PresenceRequest)> = keys
        .presence
        .rows(&keys.registration, now_on)
        .map(|row| (row.computer.to_owned(), row.request.clone()))
        .collect();
    // A disconnected device has no say in a shared request. Remove its
    // dialog before closing it so this isn't recorded as the person's Close.
    let before = keys.requests.len();
    keys.requests.retain(|(computer, id), held| {
        held.request.broadcast_name().is_none()
            || matches!(
                held.phase,
                Phase::Ended { .. } | Phase::NotCounted(_) | Phase::Dropped
            )
            || rows
                .iter()
                .any(|(source, request)| source == computer && request.request_id == *id)
    });
    changed |= keys.requests.len() != before;
    let mut new = Vec::new();
    for (computer, request) in rows {
        let key = (computer.clone(), request.request_id.clone());
        if !keys.requests.contains_key(&key) {
            alfonso_core::log_line!(
                "approval key: request {} from {} arrived, for {}",
                key.1,
                key.0,
                if request.broadcast_name().is_some() {
                    "any device"
                } else {
                    "this one"
                }
            );
            keys.requests.insert(
                key.clone(),
                Request {
                    computer,
                    request,
                    phase: Phase::Open,
                    refusal: None,
                    details_open: false,
                    offered: false,
                    card: None,
                },
            );
            new.push(key);
        }
    }
    if !new.is_empty() {
        // The first signature is a need for the key store.
        keys.need_keys();
        changed = true;
    }
    // Requests from one pairing arriving together can't be told apart by
    // when they came, so none of them is taken for a press.
    let pairings: Vec<PresenceFacts> = new
        .iter()
        .filter_map(|key| {
            let held = s.data.approval_keys.requests.get(key)?;
            Some(facts(&held.request, &key.0))
        })
        .collect();
    for key in new {
        let fresh = s.data.approval_keys.requests.get(&key).map_or(0, |held| {
            let mine = facts(&held.request, &key.0);
            pairings.iter().filter(|other| **other == mine).count()
                + usize::from(review_arrivals.contains(&mine))
        });
        if !one_press(s, &key, fresh) {
            offer(s, &key);
        }
    }
    // Only a failed or cancelled direct check needs its first dialog.
    // If the person answered in a dialog, show the error there instead
    // of opening a second copy, even when another dialog is on top.
    let again: Vec<_> = s
        .data
        .approval_keys
        .requests
        .iter()
        .filter(|(_, held)| {
            !held.offered && matches!(held.phase, Phase::Open | Phase::NotCounted(_))
        })
        .map(|(key, _)| key.clone())
        .collect();
    for key in again {
        offer(s, &key);
        changed = true;
    }
    if s.data.approval_keys.requests.is_empty() {
        crate::dialog::presence::close_gone(s);
        return update_waiting(s, now) || changed;
    }
    wake_for_countdown(s, tx, now);
    if changed {
        s.data.approval_keys.changed();
    }
    crate::dialog::presence::close_gone(s);
    update_waiting(s, now) || changed
}

fn wake_for_countdown(s: &mut App, tx: &mut Tx, now: i64) {
    let keys = &mut s.data.approval_keys;
    let before = *crate::shown::Shown::peek(&keys.cells.clock);
    let mut redraw = false;
    let mut wake_in = None;
    for held in keys.requests.values() {
        let clock = s.data.approvals.clock_on(Some(&held.computer));
        let left =
            |local| i128::from(held.request.expires_at_ms) - i128::from(clock.their_time(local));
        let remaining = left(now);
        let delay = match held.phase {
            Phase::Ended { until, .. } => i128::from(until) - i128::from(now),
            Phase::NotCounted(_) => continue,
            _ if remaining > 0 && held.phase != Phase::Dropped => {
                // The countdown rounds up, so its next tick is measured back
                // from the filing computer's deadline, not a local second.
                redraw |= (left(before).max(0) + 999) / 1000 != (remaining + 999) / 1000;
                (remaining - 1) % 1000 + 1
            }
            _ => {
                redraw |= remaining <= 0 && left(before) > 0;
                i128::from(hard_end_ms(&held.request)) - i128::from(clock.their_time(now))
            }
        };
        if delay > 0 {
            wake_in = Some(wake_in.map_or(delay, |earliest: i128| earliest.min(delay)));
        }
    }
    if redraw && before != now {
        *keys.cells.clock = now;
    }
    if let Some(delay) = wake_in {
        tx.wake_at(tx.clock() + delay as f64 / 1000.);
    }
}

/// The requests closed without an answer, for Approvals in the title bar:
/// whose dialog was opened once and then closed, still unanswered and not
/// yet expired, and in no window's dialog now. Returns whether the list
/// changed.
fn update_waiting(s: &mut App, now: i64) -> bool {
    use alfonso_core::visible_text::confirmation;
    let shown: Vec<(String, String)> = s
        .windows
        .ids()
        .into_iter()
        .flat_map(|window| {
            let state = s.windows.get(window);
            state
                .dialog
                .iter()
                .chain(state.covered_dialogs.iter().map(|(dialog, _)| dialog))
        })
        .filter_map(|dialog| match dialog {
            crate::dialog::Dialog::Presence(opened) => Some(opened.key.clone()),
            _ => None,
        })
        .collect();
    let waiting: Vec<_> = s
        .data
        .approval_keys
        .requests
        .iter()
        .filter(|(key, held)| {
            held.offered
                && held.request.broadcast_name().is_none()
                && held.phase == Phase::Open
                && filing_now(s.data.approvals.clock_on(Some(&key.0)), now)
                    < held.request.expires_at_ms
                && !shown.contains(key)
        })
        .map(
            |((computer, id), held)| alfonso_core::panes::approvals_panel::PresenceRow {
                computer: computer.clone(),
                request_id: id.clone(),
                who: format!(
                    "{} on {}",
                    confirmation(&held.request.asked_by),
                    confirmation(&s.data.confirmation_name(computer, &held.request))
                ),
                summary: confirmation(&held.request.summary),
                expires_at_ms: held.request.expires_at_ms as i64,
                clock: s.data.approvals.clock_on(Some(computer)),
            },
        )
        .collect();
    let waiting = [waiting, review_gate::live::waiting(s, &shown)].concat();
    let keys = &mut s.data.approval_keys;
    let changed = *crate::shown::Shown::peek(&keys.cells.waiting) != waiting;
    if changed {
        *keys.cells.waiting = waiting;
    }
    changed
}

/// This window's native handle, which Windows Hello's prompt belongs to.
#[cfg(windows)]
fn native_handle(s: &App) -> Option<usize> {
    use rune::raw_window_handle::RawWindowHandle;
    s.window_place
        .native_window()?
        .with_raw_handle(|raw| match raw.as_raw() {
            RawWindowHandle::Win32(win32) => Some(win32.hwnd.get() as usize),
            _ => None,
        })
        .ok()
        .flatten()
}

/// Spends the wait a press left for this request, and opens the system's
/// check with no dialog. That happens only while the press is the one
/// unanswered press on the request's pairing, in every window and among
/// those closed windows left, and the request is the only one from that
/// pairing among those that arrived with it (`fresh` counts them, this one
/// included). Otherwise every press on that pairing stops letting a request
/// through, and each request is approved in the dialog.
fn one_press(s: &mut App, key: &(String, String), fresh: usize) -> bool {
    let Some(held) = s.data.approval_keys.requests.get(key) else {
        return false;
    };
    // A broadcast can arrive from an unrelated action on the same computer.
    // It never spends a press on a card or a change in Details.
    if held.request.broadcast_name().is_some() {
        return false;
    }
    let facts = facts(&held.request, &key.0);
    let gate_now = crate::gate::now(s);
    if unanswered(s, &facts, gate_now) > 1 || fresh > 1 {
        overlap(s, &facts);
        return false;
    }
    let Some((which, awaiting)) = s.windows.ids().into_iter().find_map(|window| {
        s.windows
            .get(window)
            .gate
            .awaited_presence(&facts, gate_now)
            .map(|awaiting| (window, awaiting.clone()))
    }) else {
        return false;
    };
    let Some(operation) = approve_operation(s, key) else {
        return false;
    };
    if s.windows
        .get_mut(which)
        .gate
        .spend_presence(&facts, operation.clone(), gate_now)
        .is_err()
    {
        return false;
    }
    #[cfg(test)]
    crate::gate::passed(operation);
    // The card whose press this follows waits for it, and no other. A
    // change made in an Alfonso's details shows its check on no card.
    let card = match awaiting {
        Awaiting::Card { id, .. } => Some(id),
        Awaiting::Details(_) => None,
    };
    let keys = &mut s.data.approval_keys;
    if let Some(card) = &card {
        keys.pressed
            .take_if(|(computer, pressed)| *computer == key.0 && pressed == card);
    }
    if let Some(held) = keys.requests.get_mut(key) {
        held.card = card;
    }
    start(s, which, key, true)
}

/// Opens the dialog for `key` in the window the person is in.
fn offer(s: &mut App, key: &(String, String)) {
    if let Some(held) = s.data.approval_keys.requests.get_mut(key) {
        held.offered = true;
    }
    let which = window_in_use(s);
    crate::dialog::presence::open(s, crate::dialog::one_holder::By::Itself(which), key.clone());
}

/// The pairing this computer is set up to answer `computer`'s presence
/// requests under, as those requests name it; none while it isn't.
fn bound_facts(keys: &ApprovalKeys, computer: &str) -> Option<PresenceFacts> {
    let binding = keys.registration.presence_binding(computer)?;
    let pairing = &binding.facts.pairing;
    Some(PresenceFacts {
        computer: computer.into(),
        remote: pairing.computer.clone(),
        device_fingerprint: pairing.device_fingerprint.clone(),
        pairing_id: pairing.pairing_id.clone(),
    })
}

/// How many presses on the pairing `facts` names are unanswered: in every
/// open window, and those a closed window left.
fn unanswered(s: &App, facts: &PresenceFacts, now: Instant) -> usize {
    let open: usize = s
        .windows
        .ids()
        .into_iter()
        .map(|window| s.windows.get(window).gate.awaiting_presence(facts))
        .sum();
    let keys = &s.data.approval_keys;
    let left = keys
        .orphans
        .iter()
        .filter(|held| held.facts == *facts)
        .count();
    let reviews = if review_pairing(keys, &facts.computer).as_ref() == Some(facts) {
        keys.presence
            .review_rows(&keys.registration, now)
            .filter(|row| {
                row.computer == facts.computer
                    && !matches!(
                        row.availability,
                        Availability::WrongFacts | Availability::Expired
                    )
                    && row.answer_status != Some(ReviewAnswerStatus::Acknowledged)
            })
            .count()
    } else {
        0
    };
    open + left + reviews
}

/// A verified full notice binds this pairing even if there is no approval
/// key yet. A waiting press uses the same identifiers, not a display name.
pub(super) fn review_pairing(keys: &ApprovalKeys, computer: &str) -> Option<PresenceFacts> {
    let pairing = keys.registration.pairing_identity(computer)?;
    Some(PresenceFacts {
        computer: computer.into(),
        remote: pairing.remote_static_key().into(),
        device_fingerprint: pairing.device_fingerprint().into(),
        pairing_id: pairing.pairing_id().into(),
    })
}

/// A full review never takes a waiting press, even if it ended before the
/// window saw it. The pairing is counted once when considering short arrivals.
fn close_review_waits(s: &mut App) -> Vec<PresenceFacts> {
    let arrivals = std::mem::take(&mut s.data.approval_keys.review_arrivals);
    for pairing in &arrivals {
        overlap(s, pairing);
    }
    arrivals
}

/// Two presses on the pairing `facts` names are unanswered, or two of its
/// requests arrived at once: no press on it, in any window, lets a request
/// through any more.
fn overlap(s: &mut App, facts: &PresenceFacts) {
    for window in s.windows.ids() {
        s.windows.get_mut(window).gate.overlap_presence(facts);
    }
}

/// A press on a control whose `operation` may make paired computer
/// `computer` ask this desktop for the person's presence: Approve on its
/// card, or a confirmed change to an Alfonso it holds, as `awaiting` says.
/// The press is used for `operation` and waits for that request under the
/// pairing this computer is set up with there. None, with nothing pressed,
/// while this computer isn't set up to answer that computer. A press on a
/// pairing where another press, in any window or left by a closed one, is
/// still unanswered lets no request through, and that other press neither.
pub(crate) fn press_expecting(
    s: &mut App,
    which: impl Which,
    control: &str,
    operation: &Operation,
    press: Press,
    computer: &str,
    awaiting: Awaiting,
) -> Option<bool> {
    let facts = bound_facts(&s.data.approval_keys, computer)?;
    close_review_waits(s);
    let now = crate::gate::now(s);
    let which = s.windows.id_of(which);
    let gate = s.gate_for(which, operation);
    if let Err(refusal) =
        gate.press_expecting_presence(operation, press, facts.clone(), awaiting, now)
    {
        alfonso_core::log_line!("gate: the press on {control} did nothing: {refusal:?}");
        return Some(false);
    }
    #[cfg(test)]
    crate::gate::passed(operation.clone());
    if unanswered(s, &facts, now) > 1 {
        overlap(s, &facts);
    }
    Some(true)
}

/// The card's own press on Approve: it answers the card and leaves the
/// gate waiting for the presence request that answer makes the computer
/// send. `card` names the card, which alone shows the wait. The press is
/// for the card's round as `computer` lists it now.
pub(crate) fn allows_expecting(
    s: &mut App,
    which: impl Which,
    control: &str,
    operation: &Operation,
    press: Press,
    computer: &str,
    card: &str,
) -> Option<bool> {
    let approvals = crate::shown::Shown::peek(&s.data.approvals);
    let round = approvals
        .cards
        .get(card)
        .filter(|_| approvals.computer_of(card) == Some(computer))
        .map(|listed| listed.round);
    let awaiting = Awaiting::Card {
        id: card.to_owned(),
        round,
    };
    let allowed = press_expecting(s, which, control, operation, press, computer, awaiting)?;
    if allowed {
        s.data.approval_keys.pressed = Some((computer.to_owned(), card.to_owned()));
    }
    Some(allowed)
}

/// A checked answer to a temporary preview still waits for the paired
/// computer to verify the person, using the reviewed text's prepared answer.
pub(crate) fn allows_preview_expecting<T>(
    s: &mut App,
    window: WindowId,
    control: &str,
    operation: &Operation,
    computer: &str,
    card: &str,
    read: crate::gate::ReadPreview<T>,
) -> Option<T> {
    let approvals = crate::shown::Shown::peek(&s.data.approvals);
    let round = approvals
        .cards
        .get(card)
        .filter(|_| approvals.computer_of(card) == Some(computer))?
        .round;
    let awaiting = Awaiting::Card {
        id: card.to_owned(),
        round: Some(round),
    };
    let facts = bound_facts(&s.data.approval_keys, computer)?;
    close_review_waits(s);
    let now = crate::gate::now(s);
    let answer = s.admit_read_preview(
        window,
        control,
        operation,
        crate::gate::PreviewPress::ExpectPresence(facts.clone(), awaiting),
        read,
    )?;
    if unanswered(s, &facts, now) > 1 {
        overlap(s, &facts);
    }
    s.data.approval_keys.pressed = Some((computer.to_owned(), card.to_owned()));
    Some(answer)
}

/// Round `round` of card `card` on paired computer `computer` is over: its
/// answer came back final, or a read of the card found it no longer
/// waiting. The press on that round, under the pairing this computer is set
/// up with there, waits for nothing now, in whichever window it was made or
/// if its window closed. No other press is touched: not one on another
/// round of the card, nor under another pairing.
pub(crate) fn card_answered(s: &mut App, computer: &str, card: &str, round: u64) {
    let Some(facts) = bound_facts(&s.data.approval_keys, computer) else {
        return;
    };
    let this = Awaiting::Card {
        id: card.to_owned(),
        round: Some(round),
    };
    let other = |held: &PresenceFacts, awaiting: &Awaiting| *held != facts || *awaiting != this;
    for window in s.windows.ids() {
        s.windows.get_mut(window).gate.keep_presence(other);
    }
    s.data
        .approval_keys
        .orphans
        .retain(|held| other(&held.facts, &held.awaiting));
}

/// The answer to round `round` of card `card` came back but couldn't be
/// read, so its computer, `computer` when the card is still listed, may
/// have taken it and may still ask. The press on that round lets no request
/// through any more, but counts as unanswered until a read of the card
/// settles it.
pub(crate) fn card_uncertain(s: &mut App, computer: Option<&str>, card: &str, round: u64) {
    let this = Awaiting::Card {
        id: card.to_owned(),
        round: Some(round),
    };
    for window in s.windows.ids() {
        s.windows
            .get_mut(window)
            .gate
            .close_presence(|facts, awaiting| {
                *awaiting == this && computer.is_none_or(|computer| facts.computer == computer)
            });
    }
}

/// The window `which` is closing: none of its presses can let a request
/// through any more, but each one still unanswered keeps counting against
/// its pairing until it is over, so a press elsewhere can't take its
/// request. A set-up it started stops where it stands, and another window
/// inherits none of it.
pub(crate) fn window_closing(s: &mut App, which: impl Which) {
    if !s.windows.has(which) {
        return;
    }
    let id = s.windows.id_of(which);
    s.data.approval_keys.window_closing(id);
    let taken = s.windows.get_mut(which).gate.take_presence();
    s.data.approval_keys.orphans.extend(taken);
}

/// Ends each press's wait once no presence request can answer it any more,
/// and stops a change's press from letting one through once the details
/// page it was made on is gone or its change's answer couldn't be read.
fn keep_waits(s: &mut App) {
    let news = std::mem::take(&mut s.data.approval_keys.cards_left);
    let windows = s.windows.ids();
    if s.data.approval_keys.orphans.is_empty()
        && !windows
            .iter()
            .any(|&window| s.windows.get(window).gate.holds_presence())
    {
        return;
    }
    crate::source::agent_dialogs::details::change::settle_awaited(s);
    for (window, number) in crate::source::agent_dialogs::details::change::closed_waits(s) {
        s.windows
            .get_mut(window)
            .gate
            .close_presence(|_, awaiting| *awaiting == Awaiting::Details(number));
    }
    // A card its own list said left, and that list hasn't listed again
    // since.
    let approvals = crate::shown::Shown::peek(&s.data.approvals);
    let left: Vec<(String, String)> = news
        .into_iter()
        .filter(|(computer, card)| approvals.computer_of(card) != Some(computer.as_str()))
        .collect();
    let data = &s.data;
    let keep =
        |facts: &PresenceFacts, awaiting: &Awaiting| still_awaited(data, &left, facts, awaiting);
    for window in windows {
        s.windows.get_mut(window).gate.keep_presence(keep);
    }
    let orphans: Vec<_> = data
        .approval_keys
        .orphans
        .iter()
        .filter(|held| keep(&held.facts, &held.awaiting))
        .cloned()
        .collect();
    if orphans.len() != s.data.approval_keys.orphans.len() {
        s.data.approval_keys.orphans = orphans;
    }
}

/// Whether a presence request naming `facts` may still come for the press
/// made for `awaiting`: the pairing is the one this computer is set up with
/// there and its watch is open, and the change hasn't come back or the
/// card's list hasn't said it left (`left`, by computer and card).
fn still_awaited(
    data: &crate::source::Data,
    left: &[(String, String)],
    facts: &PresenceFacts,
    awaiting: &Awaiting,
) -> bool {
    let keys = &data.approval_keys;
    let bound = bound_facts(keys, &facts.computer).as_ref() == Some(facts)
        && keys.watch_open(&facts.computer);
    bound
        && match awaiting {
            Awaiting::Details(number) => {
                crate::shown::Shown::peek(&data.details_actions).awaits(*number)
            }
            Awaiting::Card { id, .. } => !left
                .iter()
                .any(|(computer, card)| *computer == facts.computer && card == id),
        }
}

// What a full review's dialog answers through, in every window.
pub(crate) mod review_gate;

// Hands a paired review's answer over. The caller must spend the press on
// Approve or Decline before it hands over a review, and check that the same
// dialog is still on top when verification returns.
pub(super) mod review_answers {
    use std::{
        cell::Cell,
        sync::{Arc, Weak},
        time::Instant,
    };

    use alfonso_core::{
        approval_registration::PresenceBinding,
        operator_review::{ReviewDeadline, ReviewIdentity},
        presence_approval::{
            ReviewAnswerError, ReviewAnswerReceipt, ReviewAnswerStatus, ReviewAuthority, ReviewRow,
            ReviewSend, ReviewSigningJob, ReviewSigningResult,
        },
        wire::{
            call_options,
            conn::{CancelWrite, PairedError, PairedFailure, PresenceReplyRoute, Write},
        },
    };
    use subc_client_rs::CallError;

    use super::{ApprovalKeys, store};
    use crate::source::approval_key::request;

    #[derive(Clone)]
    struct Route {
        computer: String,
        identity: ReviewIdentity,
        reply_route: PresenceReplyRoute,
        visit: Arc<()>,
        link: u64,
        binding: PresenceBinding,
    }

    impl Route {
        fn capture(
            keys: &ApprovalKeys,
            authority: &ReviewAuthority,
            now: Instant,
        ) -> Result<Self, ReviewAnswerError> {
            let (row, binding) = keys
                .presence
                .review_for_answer(authority, &keys.registration, now)
                .ok_or(ReviewAnswerError::Stale)?;
            let run = keys
                .computers
                .get(row.computer)
                .and_then(|held| held.watch.as_ref())
                .filter(|run| run.ready && run.may_carry_reviews())
                .ok_or(ReviewAnswerError::Stale)?;
            Ok(Self {
                computer: row.computer.into(),
                identity: row.facts.identity().clone(),
                reply_route: authority
                    .reply_route()
                    .cloned()
                    .ok_or(ReviewAnswerError::Stale)?,
                visit: run.visit.clone(),
                link: run.link,
                binding: binding.clone(),
            })
        }

        fn current(&self, keys: &ApprovalKeys) -> bool {
            keys.computers
                .get(&self.computer)
                .and_then(|held| held.watch.as_ref())
                .is_some_and(|run| run.link == self.link && Arc::ptr_eq(&run.visit, &self.visit))
                && keys.registration.presence_binding(&self.computer).as_ref()
                    == Some(&self.binding)
        }

        fn row<'a>(&self, keys: &'a ApprovalKeys, now: Instant) -> Option<ReviewRow<'a>> {
            self.current(keys).then_some(())?;
            keys.presence
                .review_rows(&keys.registration, now)
                .find(|row| *row.facts.identity() == self.identity)
        }
    }

    pub(crate) struct ReviewCheck {
        route: Route,
        job: ReviewSigningJob,
        pub(super) signer: store::ReviewSigner,
    }

    impl ReviewCheck {
        pub(crate) fn begin(
            keys: &mut ApprovalKeys,
            authority: &ReviewAuthority,
            now: Instant,
        ) -> Result<Self, ReviewAnswerError> {
            let route = Route::capture(keys, authority, now)?;
            let job = keys
                .presence
                .start_review_approve(authority, &keys.registration, now)?;
            let signer = store::ReviewSigner {
                store: keys.store.clone(),
                opener: keys.opener.clone(),
                system: keys.system,
                daemon: keys.daemon.clone().map(|daemon| {
                    let epoch = daemon.consumer.current_epoch();
                    (daemon, epoch)
                }),
                prompt: job.prompt().clone(),
            };
            keys.changed();
            Ok(Self { route, job, signer })
        }

        /// The worker must ask the window whether the handoff still belongs
        /// to its opening and reservation before it opens a system check.
        pub(crate) fn verify(
            self,
            still_current: impl FnOnce(ReviewVerification) -> bool,
        ) -> ReviewChecked {
            let gate = Cell::new(Some(still_current));
            let revoked = Cell::new(false);
            let result = self.job.run(&self.signer.with_check(|| {
                let current = gate
                    .take()
                    .is_some_and(|check| check(ReviewVerification(self.route.clone())));
                revoked.set(!current);
                current
            }));
            ReviewChecked {
                route: self.route,
                result,
                revoked: revoked.get(),
            }
        }
    }

    pub(crate) struct ReviewVerification(Route);

    impl ReviewVerification {
        pub(crate) fn can_verify(&self, keys: &ApprovalKeys, now: Instant) -> bool {
            self.0
                .row(keys, now)
                .is_some_and(|row| row.answer_status == Some(ReviewAnswerStatus::Checking))
        }
    }

    pub(crate) struct ReviewChecked {
        route: Route,
        result: ReviewSigningResult,
        revoked: bool,
    }

    impl ReviewChecked {
        /// The check is over even when its result cannot be sent. A reply is
        /// tracked separately by core's receipt, not by the system-check slot.
        pub(crate) fn finish(
            self,
            keys: &mut ApprovalKeys,
            still_current: bool,
            now: Instant,
        ) -> Result<ReviewDispatch, ReviewAnswerError> {
            let result = if still_current && !self.revoked && self.route.current(keys) {
                keys.presence
                    .finish_review_signing(&keys.registration, self.result, now)
            } else {
                self.result.abandon(&mut keys.presence);
                Err(ReviewAnswerError::Stale)
            };
            keys.changed();
            result.map(|send| ReviewDispatch {
                route: self.route,
                send,
            })
        }
    }

    pub(crate) struct ReviewDispatch {
        route: Route,
        send: ReviewSend,
    }

    impl ReviewDispatch {
        pub(crate) fn decline(
            keys: &mut ApprovalKeys,
            authority: &ReviewAuthority,
            now: Instant,
        ) -> Result<Self, ReviewAnswerError> {
            let route = Route::capture(keys, authority, now)?;
            let send = keys
                .presence
                .dispatch_review_decline(authority, &keys.registration, now)?;
            keys.changed();
            Ok(Self { route, send })
        }

        pub(crate) fn route(&self) -> (&str, u64) {
            (&self.route.computer, self.route.link)
        }

        /// Use the original write route, and take its deadline again in case
        /// the watch shortened it before this one handoff. The answer can
        /// still wait for its turn on the link after this, so `keys` keeps
        /// the means to stop it ([`Waiting`]).
        pub(crate) fn bind(
            self,
            keys: &mut ApprovalKeys,
            write: Option<Write>,
            now: Instant,
        ) -> ReviewCall {
            let (plan, receipt) = self.send.into_parts();
            let call = self
                .route
                .row(keys, now)
                .filter(|row| row.answer_status == Some(ReviewAnswerStatus::Sending))
                .zip(write)
                .and_then(|(row, write)| {
                    let (op, params) = request(&plan, write.conn())?;
                    if op != alfonso_core::wire::Op::CallosumPresenceAnswer {
                        return None;
                    }
                    let (_, _, body) = alfonso_core::wire::request(op, &params);
                    Some((
                        PreparedCall {
                            deadline: row.deadline,
                            write,
                            reply_route: self.route.reply_route.clone(),
                            body,
                        },
                        params,
                    ))
                });
            let call = call.map(|(call, params)| {
                keys.presence
                    .review_answer_dispatched(&receipt, &params, &keys.registration, now);
                keys.full_reviews
                    .waiting
                    .0
                    .push((self.route, call.write.canceller()));
                call
            });
            ReviewCall { call, receipt }
        }
    }

    /// Answers handed over that may still wait for their computer's catalog
    /// or for another change to finish.
    #[derive(Default)]
    pub(in crate::source::approval_key) struct Waiting(Vec<(Route, Weak<CancelWrite>)>);

    /// Stops each waiting answer whose review is no longer listed as open on
    /// the connection and key it was made for. An answer that already went
    /// out is left alone: its computer decides, and its reply still counts.
    /// With no `now`, only a gone connection or key counts, as when a watch
    /// goes; a review's own time limit already bounds the wait.
    pub(in crate::source::approval_key) fn stop_ended(
        keys: &mut ApprovalKeys,
        now: Option<Instant>,
    ) {
        let mut waiting = std::mem::take(&mut keys.full_reviews.waiting.0);
        waiting.retain(|(route, cancel)| {
            let Some(cancel) = cancel.upgrade() else {
                return false;
            };
            let open = match now {
                Some(now) => route.row(keys, now).is_some(),
                None => route.current(keys),
            };
            if !open {
                cancel.cancel();
            }
            open
        });
        keys.full_reviews.waiting.0 = waiting;
    }

    struct PreparedCall {
        deadline: ReviewDeadline,
        write: Write,
        reply_route: PresenceReplyRoute,
        body: Vec<u8>,
    }

    pub(crate) struct ReviewCall {
        call: Option<PreparedCall>,
        receipt: ReviewAnswerReceipt,
    }

    impl ReviewCall {
        pub(crate) async fn send(self, now: impl FnOnce() -> Instant) -> ReviewReply {
            let not_sent = || Err(PairedError::NotSent(PairedFailure::CannotBeReached).into());
            let reply = if let Some(PreparedCall {
                deadline,
                write,
                reply_route,
                body,
            }) = self.call
            {
                let now = now();
                // A paired call can wait for the other computer's catalog or
                // mutation slot. Those waits must not outlast the review.
                let remaining = call_options().timeout.min(deadline.remaining(now));
                if remaining.is_zero() {
                    not_sent()
                } else {
                    write
                        .answer_presence(&reply_route, body, now + remaining)
                        .await
                }
            } else {
                not_sent()
            };
            ReviewReply {
                receipt: self.receipt,
                reply,
            }
        }
    }

    pub(crate) struct ReviewReply {
        receipt: ReviewAnswerReceipt,
        reply: Result<Vec<u8>, CallError>,
    }

    impl ReviewReply {
        pub(crate) fn settle(
            self,
            keys: &mut ApprovalKeys,
            now: Instant,
        ) -> Option<ReviewAnswerStatus> {
            let status = keys
                .presence
                .review_answer_finished(&self.receipt, self.reply, now);
            if status.is_some() {
                keys.changed();
            }
            status
        }
    }
}

#[cfg(test)]
mod paired_review_driver_tests {
    use std::{
        sync::{
            Arc, LazyLock, Mutex,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };

    use alfonso_core::{
        gate::Gate,
        operator_review::ReceiptClock,
        presence_approval::{PresenceWatchMode, ReviewAnswerError, ReviewAuthority, ReviewRow},
        wire::{
            conn::{
                CancelWrite, Conn, PairedError, PairedFailure, PairedFuture, PairedLink,
                PairedStream, PresenceReplyRoute, Write,
            },
            paired_approval::{
                PairingFacts, presence::ReviewAnswerRefusal, registration::StatusReply,
            },
        },
    };
    use serde_json::{Value, json};
    use subc_protocol::FrameType;

    use super::{review_answers::*, *};
    use crate::{
        dialog::{one_holder::By, presence_review},
        screen_tests::window_of,
        source::approval_key::{PresenceRun, TEST_DEVICE_FINGERPRINT, operator_local::tests::Wire},
    };

    const PEER: &str = "fixture-peer";
    const OTHER: &str = "another-fixture-peer";
    const WALL: i64 = 1_796_687_700_000;
    static VECTORS: LazyLock<Value> = LazyLock::new(|| {
        serde_json::from_str(include_str!(
            "../../../fixtures/presence-review-vectors-v1.0/cases.json"
        ))
        .unwrap()
    });

    fn cases() -> [&'static Value; 2] {
        [&VECTORS["any_approve"], &VECTORS["signed_decisions"][1]]
    }

    fn notice(case: &Value) -> Value {
        let mut value = case["notice"].clone();
        value["device_fingerprint"] = json!(TEST_DEVICE_FINGERPRINT);
        value
    }

    fn pairing(notice: &Value) -> PairingFacts {
        PairingFacts {
            computer: notice["computer"].as_str().unwrap().into(),
            device_fingerprint: notice["device_fingerprint"].as_str().unwrap().into(),
            pairing_id: notice["pairing_id"].as_str().unwrap().into(),
        }
    }

    fn watch(keys: &mut ApprovalKeys, peer: &str) -> Arc<()> {
        keys.retire_presence(peer);
        let task = tokio::spawn(async {}).abort_handle();
        let visit = Arc::new(());
        keys.computers.get_mut(peer).unwrap().watch = Some(PresenceRun {
            visit: visit.clone(),
            link: 1,
            task,
            started: WALL,
            ready: true,
            watch: None,
        });
        visit
    }

    fn feed(keys: &mut ApprovalKeys, peer: &str, visit: &Arc<()>, notice: &Value, now: Instant) {
        let route = PresenceReplyRoute::from_transport(now);
        keys.presence_received(
            peer,
            visit,
            PresenceWatchMode::Reviews,
            &serde_json::to_vec(notice).unwrap(),
            (ReceiptClock::new(WALL, now), Some(route)),
            (WALL, now, Clock::default()),
        );
    }

    fn open(case: &Value, now: Instant) -> (ApprovalKeys, Arc<()>) {
        let mut keys = ApprovalKeys::default();
        let notice = notice(case);
        keys.test_bind(PEER, &pairing(&notice), true);
        keys.system = System::Linux;
        let visit = watch(&mut keys, PEER);
        feed(&mut keys, PEER, &visit, &notice, now);
        (keys, visit)
    }

    fn row(keys: &ApprovalKeys, now: Instant) -> ReviewRow<'_> {
        keys.presence
            .review_rows(&keys.registration, now)
            .next()
            .unwrap()
    }

    fn authority(keys: &ApprovalKeys, now: Instant) -> ReviewAuthority {
        row(keys, now).authority.unwrap().clone()
    }

    #[derive(Clone)]
    enum Answer {
        Bytes(&'static [u8]),
        Refusal(&'static str, Option<Value>),
        NotSent,
        Lost,
    }

    struct Peer(Answer, Mutex<Vec<(Value, Duration)>>);

    impl PairedLink for Peer {
        fn call(
            &self,
            _: &'static str,
            _: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
            panic!("a review answer must be a paired change, not a read");
        }

        fn watch(
            &self,
            _: &'static str,
            _: &'static str,
            _: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
            panic!("an answer must never open another paired watch");
        }

        fn answer_presence<'a>(
            &'a self,
            route: &'a PresenceReplyRoute,
            head: Vec<u8>,
            cutoff: Instant,
            cancel: &'a CancelWrite,
        ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
            Box::pin(async move {
                assert!(!cancel.cancelled());
                let deadline = cutoff.duration_since(*route.for_transport::<Instant>().unwrap());
                let request = serde_json::from_slice::<Value>(&head).unwrap();
                assert_eq!(request["method"], "callosum.presence_answer");
                let mut calls = self.1.lock().unwrap();
                assert!(calls.is_empty(), "the answer was repeated");
                calls.push((request, deadline));
                match &self.0 {
                    Answer::Bytes(bytes) => Ok(bytes.to_vec()),
                    Answer::Refusal(code, detail) => Err(PairedError::Refused {
                        code: (*code).into(),
                        message: "untrusted reply detail".into(),
                        detail: detail.clone(),
                    }),
                    Answer::NotSent => Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
                    Answer::Lost => Err(PairedError::Failed(PairedFailure::TimedOut)),
                }
            })
        }
    }

    fn write(peer: &Arc<Peer>) -> Write {
        Write::new(
            Conn::Paired {
                fingerprint: PEER.into(),
                link: peer.clone(),
                name: None,
            },
            Arc::default(),
        )
    }

    async fn challenge(
        wire: &mut Wire,
        keys: &mut ApprovalKeys,
        now: Instant,
    ) -> (tokio::task::JoinHandle<ReviewChecked>, subc_protocol::Frame) {
        keys.daemon = Some(store::DaemonCheck {
            runtime: tokio::runtime::Handle::current(),
            consumer: wire.consumer.clone(),
        });
        let authority = authority(keys, now);
        let active = row(keys, now);
        let expected = json!({
            "op":"app.confirm", "action":"approve_review",
            "computer":"Example Computer", "check_code":active.facts.presentation().check_code(),
        });
        let check = ReviewCheck::begin(keys, &authority, now).unwrap();
        let (asked, hear) = tokio::sync::oneshot::channel();
        let (permit, allowed) = tokio::sync::oneshot::channel();
        let result = tokio::task::spawn_blocking(move || {
            check.verify(|verify| {
                asked.send(verify).is_ok() && matches!(allowed.blocking_recv(), Ok(true))
            })
        });
        let verify = tokio::time::timeout(Duration::from_secs(8), hear)
            .await
            .unwrap()
            .unwrap();
        assert!(verify.can_verify(keys, now));
        permit.send(true).unwrap();
        let frame = wire.next().await;
        assert_eq!(frame.header.ty, FrameType::Request);
        assert!(
            serde_json::from_slice::<Value>(&frame.body).unwrap() == expected,
            "the check did not carry the typed action and verified facts"
        );
        (result, frame)
    }

    fn expected_statement(case: &Value) -> String {
        case["answer"]["request"]["params"]["statement"]
            .as_str()
            .unwrap()
            .replace(
                case["notice"]["device_fingerprint"].as_str().unwrap(),
                TEST_DEVICE_FINGERPRINT,
            )
    }

    #[tokio::test]
    async fn paired_review_driver_sends_one_exact_answer_and_classifies_each_reply_in_both_scopes()
    {
        use ReviewAnswerStatus::*;
        let mut wire = Wire::connect().await;
        let replies = [
            (Answer::Bytes(b"{}"), Acknowledged, false),
            (Answer::Bytes(br#"{"result":{}}"#), Acknowledged, false),
            (Answer::NotSent, NotSent, true),
            (
                Answer::Refusal("fed_presence_expired", None),
                Expired,
                false,
            ),
            (
                Answer::Refusal("fed_presence_unknown", None),
                NoLongerOpen,
                false,
            ),
            (
                Answer::Refusal("fed_presence_already_answered", None),
                NoLongerOpen,
                false,
            ),
            (
                Answer::Refusal("fed_outcome_unknown", None),
                OutcomeUnknown,
                false,
            ),
            (
                Answer::Bytes(br#"{"not":"an acknowledgement"}"#),
                OutcomeUnknown,
                false,
            ),
            (Answer::Lost, OutcomeUnknown, false),
            (
                Answer::Refusal(
                    "fed_presence_bad_statement",
                    Some(json!({"reason":"signature"})),
                ),
                Refused(ReviewAnswerRefusal::BadSignature),
                true,
            ),
            (
                Answer::Refusal("untrusted code", None),
                Refused(ReviewAnswerRefusal::Unrecognized),
                true,
            ),
        ];
        for case in cases() {
            for (reply, status, retry) in replies.clone() {
                let now = Instant::now();
                let (mut keys, visit) = open(case, now);
                let (signed, frame) = challenge(&mut wire, &mut keys, now).await;
                wire.send(
                    &frame,
                    FrameType::Response,
                    &json!({"op":"app.confirm", "outcome":"confirmed"}),
                )
                .await;
                let dispatch = signed.await.unwrap().finish(&mut keys, true, now).unwrap();
                assert_eq!(dispatch.route(), (PEER, 1));
                let mut shortened = notice(case);
                shortened["remaining_ms"] = json!(1_000);
                feed(&mut keys, PEER, &visit, &shortened, now);
                let peer = Arc::new(Peer(reply, Mutex::default()));
                let answer = dispatch
                    .bind(&mut keys, Some(write(&peer)), now)
                    .send(|| now)
                    .await;
                assert_eq!(answer.settle(&mut keys, now), Some(status));
                assert_eq!(row(&keys, now).authority.is_some(), retry);
                {
                    let calls = peer.1.lock().unwrap();
                    let (request, timeout) = &calls[0];
                    assert_eq!(*timeout, Duration::from_secs(1));
                    let params = &request["params"];
                    assert!(
                        params["statement"] == expected_statement(case),
                        "the answer did not sign the recorded review statement"
                    );
                    assert_eq!(params["request_id"], case["notice"]["request_id"]);
                    use base64::Engine as _;
                    let signature = base64::engine::general_purpose::STANDARD
                        .decode(params["signature"].as_str().unwrap())
                        .unwrap();
                    let registered = keys.registration.presence_binding(PEER).unwrap();
                    let public = alfonso_approval_key::ApprovalPublic::from_sec1(
                        registered.approval_key.public().try_into().unwrap(),
                    )
                    .unwrap();
                    assert!(public.verify(expected_statement(case).as_bytes(), &signature));
                }
                if status == OutcomeUnknown {
                    let fresh = watch(&mut keys, PEER);
                    assert_eq!(
                        keys.presence.review_rows(&keys.registration, now).count(),
                        0
                    );
                    feed(&mut keys, PEER, &fresh, &notice(case), now);
                    assert_eq!(row(&keys, now).answer_status, Some(OutcomeUnknown));
                    assert!(row(&keys, now).authority.is_none());
                    feed(&mut keys, PEER, &fresh, &case["ended"], now);
                } else {
                    feed(&mut keys, PEER, &visit, &case["ended"], now);
                }
                assert_eq!(
                    keys.presence.review_rows(&keys.registration, now).count(),
                    0
                );
            }
        }
        wire.quiet().await;
    }

    #[tokio::test]
    async fn paired_review_driver_cancelled_or_unavailable_checks_leave_a_live_review() {
        let mut wire = Wire::connect().await;
        for case in cases() {
            for (file, error, status) in [
                (
                    include_str!(
                        "../../../fixtures/subc-app-confirm-v1.3/app-confirm-operator-declined.json"
                    ),
                    ReviewAnswerError::CheckCancelled,
                    ReviewAnswerStatus::CheckCancelled,
                ),
                (
                    include_str!(
                        "../../../fixtures/subc-app-confirm-v1.3/app-confirm-no-presence.json"
                    ),
                    ReviewAnswerError::SigningFailed,
                    ReviewAnswerStatus::SigningFailed,
                ),
            ] {
                let now = Instant::now();
                let (mut keys, _) = open(case, now);
                let (signed, frame) = challenge(&mut wire, &mut keys, now).await;
                wire.send(
                    &frame,
                    FrameType::Error,
                    &serde_json::from_str(file).unwrap(),
                )
                .await;
                assert!(
                    matches!(signed.await.unwrap().finish(&mut keys, true, now), Err(actual) if actual == error)
                );
                let review = row(&keys, now);
                assert_eq!(review.answer_status, Some(status));
                assert!(
                    review.authority.is_some(),
                    "a refused check did not close the review"
                );
                assert!(
                    keys.requests.is_empty(),
                    "a full review did not use short-request state"
                );
                if status == ReviewAnswerStatus::CheckCancelled {
                    let mut rt = window_of((980., 640.));
                    rt.update(|s, _| {
                        let which = s.windows.first_id();
                        presence_review::open(
                            s,
                            By::Itself(which),
                            (PEER.into(), review.facts.identity().request_id().into()),
                            presence_review::Card::verified(review.facts.presentation()),
                            presence_review::Standing {
                                when: presence_review::When::Left(review.deadline.remaining(now)),
                                cancelled: review.answer_status
                                    == Some(ReviewAnswerStatus::CheckCancelled),
                                refusal: None,
                                status: None,
                                approve: Some(1),
                                decline: Some(1),
                                answering: None,
                            },
                            std::rc::Rc::new(|_, _, _| panic!("a picture must not send an answer")),
                        );
                    });
                    rt.frame(0.);
                    assert!(
                        rt.elements().iter().any(|element| element.key.as_deref()
                            == Some("review-cancelled")
                            && element.text.as_deref()
                                == Some("Verifying it’s you didn’t complete. You can try again."))
                    );
                }

                // Distinct Decline press: no system check or signature.
                let ready = review.authority.unwrap().clone();
                let dispatch = ReviewDispatch::decline(&mut keys, &ready, now).unwrap();
                let peer = Arc::new(Peer(Answer::Bytes(b"{}"), Mutex::default()));
                let reply = dispatch
                    .bind(&mut keys, Some(write(&peer)), now)
                    .send(|| now)
                    .await;
                assert_eq!(
                    reply.settle(&mut keys, now),
                    Some(ReviewAnswerStatus::Acknowledged)
                );
                assert_eq!(
                    peer.1.lock().unwrap()[0].0["params"],
                    json!({
                        "answer":"decline", "request_id":case["notice"]["request_id"],
                    })
                );
            }
        }
        wire.quiet().await;
    }

    #[tokio::test]
    async fn paired_review_driver_never_sends_after_a_lost_system_check_reply() {
        for case in cases() {
            let now = Instant::now();
            let (mut keys, _) = open(case, now);
            let mut wire = Wire::connect().await;
            let (checked, _) = challenge(&mut wire, &mut keys, now).await;
            drop(wire);
            let result = tokio::time::timeout(Duration::from_secs(8), checked)
                .await
                .expect("the disconnected SDK check ended")
                .unwrap();
            assert!(matches!(
                result.finish(&mut keys, true, now),
                Err(ReviewAnswerError::SigningFailed)
            ));
            assert_eq!(
                row(&keys, now).answer_status,
                Some(ReviewAnswerStatus::SigningFailed)
            );
            assert!(row(&keys, now).authority.is_some());
        }
    }

    #[tokio::test]
    async fn paired_review_driver_rejects_stale_check_results_in_both_scopes() {
        let mut wire = Wire::connect().await;
        for case in cases() {
            for change in ["cover", "withdrawal", "watch", "registration", "deadline"] {
                let now = Instant::now();
                let (mut keys, visit) = open(case, now);
                let deadline = now + row(&keys, now).deadline.remaining(now);
                let (signed, frame) = challenge(&mut wire, &mut keys, now).await;
                match change {
                    "withdrawal" => feed(&mut keys, PEER, &visit, &case["ended"], now),
                    "watch" => {
                        let new = watch(&mut keys, PEER);
                        feed(&mut keys, PEER, &new, &notice(case), now);
                    }
                    "registration" => {
                        let registered = keys
                            .registration
                            .presence_binding(PEER)
                            .unwrap()
                            .facts
                            .clone();
                        keys.registration_changed(|rules| {
                            rules.observe_status(
                                PEER,
                                &StatusReply::None(registered.pairing.clone()),
                            )
                        });
                        keys.registration_changed(|rules| {
                            rules.observe_status(PEER, &StatusReply::Registered(registered))
                        });
                        let new = watch(&mut keys, PEER);
                        feed(&mut keys, PEER, &new, &notice(case), now);
                    }
                    _ => {}
                }
                wire.send(
                    &frame,
                    FrameType::Response,
                    &json!({"op":"app.confirm", "outcome":"confirmed"}),
                )
                .await;
                let finish_at = if change == "deadline" { deadline } else { now };
                assert!(matches!(
                    signed
                        .await
                        .unwrap()
                        .finish(&mut keys, change != "cover", finish_at),
                    Err(ReviewAnswerError::Stale)
                ));
                if matches!(change, "watch" | "registration" | "cover") {
                    assert!(
                        row(&keys, now).authority.is_some(),
                        "the old check released only its own attempt"
                    );
                }
            }
        }
        wire.quiet().await;
    }

    #[tokio::test]
    async fn paired_review_driver_never_borrows_a_replays_return_route() {
        for case in cases() {
            let first = Instant::now();
            let later = first + Duration::from_millis(100);
            let (mut keys, visit) = open(case, first);
            let mut shortened = notice(case);
            shortened["remaining_ms"] = json!(1_000);
            feed(&mut keys, PEER, &visit, &shortened, later);
            let drawn = authority(&keys, later);
            assert_eq!(
                drawn.reply_route().unwrap().for_transport::<Instant>(),
                Some(&first)
            );
            let dispatch = ReviewDispatch::decline(&mut keys, &drawn, later).unwrap();
            let peer = Arc::new(Peer(Answer::Bytes(b"{}"), Mutex::default()));
            let answer = dispatch
                .bind(&mut keys, Some(write(&peer)), later)
                .send(|| later)
                .await;
            assert_eq!(
                answer.settle(&mut keys, later),
                Some(ReviewAnswerStatus::Acknowledged)
            );
            // The fake transport measures the cutoff from the event that
            // supplied the route, not from the replay that shortened it.
            assert_eq!(peer.1.lock().unwrap()[0].1, Duration::from_millis(1100));

            let mut keys = ApprovalKeys::default();
            let full = notice(case);
            keys.test_bind(PEER, &pairing(&full), true);
            keys.system = System::Linux;
            let visit = watch(&mut keys, PEER);
            keys.presence_received(
                PEER,
                &visit,
                PresenceWatchMode::Reviews,
                &serde_json::to_vec(&full).unwrap(),
                (ReceiptClock::new(WALL, first), None),
                (WALL, first, Clock::default()),
            );
            feed(&mut keys, PEER, &visit, &shortened, later);
            let drawn = authority(&keys, later);
            assert!(drawn.reply_route().is_none());
            assert!(matches!(
                ReviewDispatch::decline(&mut keys, &drawn, later),
                Err(ReviewAnswerError::Stale)
            ));
            assert!(matches!(
                ReviewCheck::begin(&mut keys, &drawn, later),
                Err(ReviewAnswerError::Stale)
            ));
            assert!(row(&keys, later).answer_status.is_none());
        }
    }

    #[tokio::test]
    async fn paired_review_driver_does_not_send_on_an_expired_or_replaced_handoff() {
        for case in cases() {
            let now = Instant::now();
            let (mut keys, visit) = open(case, now);
            let drawn = authority(&keys, now);
            let dispatch = ReviewDispatch::decline(&mut keys, &drawn, now).unwrap();
            let mut shortened = notice(case);
            shortened["remaining_ms"] = json!(1);
            feed(&mut keys, PEER, &visit, &shortened, now);
            let peer = Arc::new(Peer(Answer::Bytes(b"{}"), Mutex::default()));
            let late = now + Duration::from_millis(1);
            let answer = dispatch
                .bind(&mut keys, Some(write(&peer)), now)
                .send(|| late)
                .await;
            assert!(
                peer.1.lock().unwrap().is_empty(),
                "the last deadline check used the shortened clock"
            );
            assert_eq!(answer.settle(&mut keys, late), None);

            let (mut keys, _) = open(case, now);
            let drawn = authority(&keys, now);
            let dispatch = ReviewDispatch::decline(&mut keys, &drawn, now).unwrap();
            let fresh = watch(&mut keys, PEER);
            feed(&mut keys, PEER, &fresh, &notice(case), now);
            let answer = dispatch
                .bind(&mut keys, Some(write(&peer)), now)
                .send(|| now)
                .await;
            assert!(
                peer.1.lock().unwrap().is_empty(),
                "an outer link number did not authorize another watch"
            );
            assert_eq!(
                answer.settle(&mut keys, now),
                Some(ReviewAnswerStatus::NotSent)
            );
            assert!(row(&keys, now).authority.is_some());
        }
    }

    fn review_order_clock() -> Instant {
        // Keep the injected clock ahead of the transport wrapper's real clock,
        // so only the injected cutoff can make a review expire in these tests.
        Instant::now() + Duration::from_secs(60)
    }

    fn restore_review_registration(keys: &mut ApprovalKeys) {
        let binding = keys.registration.presence_binding(PEER).unwrap();
        keys.registration_changed(|rules| {
            rules.observe_status(PEER, &StatusReply::None(binding.facts.pairing.clone()))
        });
        assert!(keys.registration.presence_binding(PEER).is_none());
        keys.registration_changed(|rules| {
            rules.observe_status(PEER, &StatusReply::Registered(binding.facts.clone()))
        });
        assert!(keys.registration.presence_binding(PEER) == Some(binding));
    }

    fn withdrawn(case: &Value) -> Value {
        let mut end = case["ended"].clone();
        end["ended"] = json!("withdrawn");
        end
    }

    #[derive(Clone, Copy, Debug)]
    enum Decision {
        Decline,
        CheckedApprove,
    }

    fn review_dispatch(
        keys: &mut ApprovalKeys,
        decision: Decision,
        now: Instant,
    ) -> ReviewDispatch {
        let drawn = authority(keys, now);
        match decision {
            Decision::Decline => ReviewDispatch::decline(keys, &drawn, now).unwrap(),
            Decision::CheckedApprove => {
                let checks = Arc::new(AtomicUsize::new(0));
                let count = checks.clone();
                keys.store.check_in_memory = Some(Arc::new(move |_| {
                    count.fetch_add(1, Ordering::SeqCst);
                    alfonso_approval_key::CheckOutcome::Approved
                }));
                let check = ReviewCheck::begin(keys, &drawn, now).unwrap();
                let checked = check.verify(|verify| verify.can_verify(keys, now));
                assert_eq!(checks.load(Ordering::SeqCst), 1);
                checked.finish(keys, true, now).unwrap()
            }
        }
    }

    /// An answer that may have arrived is never sent twice: once a new watch
    /// says the review ended, listing it again offers no second answer.
    #[tokio::test]
    async fn paired_review_driver_replacement_end_blocks_replay_after_an_answer_attempt() {
        let mut observations = Vec::new();
        for case in cases() {
            for restored in [false, true] {
                let opened_at = review_order_clock();
                let now = opened_at + Duration::from_millis(1);
                let (mut keys, old) = open(case, opened_at);
                let earlier = Arc::new(Peer(Answer::Lost, Mutex::default()));
                let reply = review_dispatch(&mut keys, Decision::Decline, opened_at)
                    .bind(&mut keys, Some(write(&earlier)), opened_at)
                    .send(|| opened_at)
                    .await;
                assert_eq!(
                    reply.settle(&mut keys, opened_at),
                    Some(ReviewAnswerStatus::OutcomeUnknown)
                );
                assert_eq!(earlier.1.lock().unwrap().len(), 1);

                if restored {
                    restore_review_registration(&mut keys);
                }
                let replacement = watch(&mut keys, PEER);
                assert!(keys.presence_run(PEER, &old).is_none());
                assert_eq!(
                    keys.presence.review_rows(&keys.registration, now).count(),
                    0
                );
                feed(&mut keys, PEER, &replacement, &withdrawn(case), now);
                feed(&mut keys, PEER, &replacement, &notice(case), now);
                let rows = keys.presence.review_rows(&keys.registration, now).count();
                let drawn = keys
                    .presence
                    .review_rows(&keys.registration, now)
                    .find_map(|row| row.authority.cloned());
                let replay = Arc::new(Peer(Answer::Bytes(b"{}"), Mutex::default()));
                if let Some(drawn) = drawn {
                    let dispatch = ReviewDispatch::decline(&mut keys, &drawn, now).unwrap();
                    let _ = dispatch
                        .bind(&mut keys, Some(write(&replay)), now)
                        .send(|| now)
                        .await;
                }
                let calls = replay.1.lock().unwrap().len();
                observations.push((
                    case["notice"]["scope"].as_str().unwrap(),
                    restored,
                    calls,
                    rows,
                ));
            }
        }
        assert_eq!(
            observations,
            [
                ("any", false, 0, 0),
                ("any", true, 0, 0),
                ("device", false, 0, 0),
                ("device", true, 0, 0)
            ],
            "(scope, registration restored, sends after replay, rows after replay)"
        );
    }

    #[derive(Clone, Copy, Debug)]
    enum BeforeHandoff {
        Unchanged,
        Withdrawn,
        CutoffNow,
        RegistrationRestored,
    }

    async fn review_bind_then_handoff(change: BeforeHandoff, expected_calls: usize) {
        let mut mismatches = Vec::new();
        for case in cases() {
            for restored in [false, true] {
                for decision in [Decision::Decline, Decision::CheckedApprove] {
                    let now = review_order_clock();
                    let (mut keys, old) = open(case, now);
                    if restored {
                        restore_review_registration(&mut keys);
                        assert!(keys.presence_run(PEER, &old).is_none());
                    }
                    let visit = watch(&mut keys, PEER);
                    feed(&mut keys, PEER, &visit, &notice(case), now);
                    let dispatch = review_dispatch(&mut keys, decision, now);
                    assert_eq!(
                        row(&keys, now).answer_status,
                        Some(ReviewAnswerStatus::Sending)
                    );
                    let peer = Arc::new(Peer(Answer::Bytes(b"{}"), Mutex::default()));
                    let bound = dispatch.bind(&mut keys, Some(write(&peer)), now);
                    assert_eq!(peer.1.lock().unwrap().len(), 0);

                    let mut prepared = false;
                    let handoff_at = now + Duration::from_millis(1);
                    let reply = bound
                        .send(|| {
                            // Send only samples this clock if bind prepared a call. Deliver
                            // the change at that point, before the recorder can see the write.
                            prepared = true;
                            match change {
                                BeforeHandoff::Unchanged => {}
                                BeforeHandoff::Withdrawn => {
                                    feed(&mut keys, PEER, &visit, &withdrawn(case), handoff_at);
                                }
                                BeforeHandoff::CutoffNow => {
                                    let mut shortened = notice(case);
                                    shortened["remaining_ms"] = json!(0);
                                    feed(&mut keys, PEER, &visit, &shortened, handoff_at);
                                }
                                BeforeHandoff::RegistrationRestored => {
                                    restore_review_registration(&mut keys);
                                    assert!(keys.presence_run(PEER, &visit).is_none());
                                }
                            }
                            if !matches!(change, BeforeHandoff::Unchanged) {
                                assert_eq!(
                                    keys.presence
                                        .review_rows(&keys.registration, handoff_at)
                                        .count(),
                                    0,
                                    "{change:?} did not remove the review before handoff"
                                );
                            }
                            handoff_at
                        })
                        .await;
                    assert!(prepared, "bind did not prepare a call for {decision:?}");
                    let calls = peer.1.lock().unwrap();
                    let settled = reply.settle(&mut keys, handoff_at);
                    if calls.len() != expected_calls {
                        mismatches.push((
                            case["notice"]["scope"].as_str().unwrap(),
                            restored,
                            decision,
                            calls.len(),
                            settled,
                        ));
                    } else if matches!(change, BeforeHandoff::Unchanged) {
                        assert_eq!(settled, Some(ReviewAnswerStatus::Acknowledged));
                        let params = &calls[0].0["params"];
                        assert_eq!(params["request_id"], case["notice"]["request_id"]);
                        match decision {
                            Decision::Decline => assert_eq!(params["answer"], "decline"),
                            Decision::CheckedApprove => {
                                assert_eq!(params["statement"], expected_statement(case));
                                assert!(
                                    params["signature"].as_str().is_some_and(|s| !s.is_empty())
                                );
                            }
                        }
                    }
                }
            }
        }
        assert!(
            mismatches.is_empty(),
            "{change:?}: expected {expected_calls} sends; (scope, registration restored before bind, decision, actual sends, settlement): {mismatches:?}"
        );
    }

    #[tokio::test]
    async fn paired_review_driver_sends_a_current_review_after_bind() {
        review_bind_then_handoff(BeforeHandoff::Unchanged, 1).await;
    }

    #[tokio::test]
    async fn paired_review_driver_does_not_send_when_withdrawn_after_bind() {
        review_bind_then_handoff(BeforeHandoff::Withdrawn, 0).await;
    }

    #[tokio::test]
    async fn paired_review_driver_does_not_send_when_cutoff_shortens_after_bind() {
        review_bind_then_handoff(BeforeHandoff::CutoffNow, 0).await;
    }

    #[tokio::test]
    async fn paired_review_driver_does_not_send_when_registration_returns_after_bind() {
        review_bind_then_handoff(BeforeHandoff::RegistrationRestored, 0).await;
    }

    #[tokio::test]
    async fn paired_review_driver_checks_prompt_and_slot_before_opening_a_system_check() {
        for case in cases() {
            for mismatch in [
                "different prompt",
                "different slot",
                "revoked opening",
                "wrong signature",
                "matching",
            ] {
                let now = Instant::now();
                let (mut keys, visit) = open(case, now);
                let authority = authority(&keys, now);
                let checks = Arc::new(AtomicUsize::new(0));
                let count = checks.clone();
                keys.store.check_in_memory = Some(Arc::new(move |_| {
                    count.fetch_add(1, Ordering::SeqCst);
                    alfonso_approval_key::CheckOutcome::Approved
                }));
                let mut check = ReviewCheck::begin(&mut keys, &authority, now).unwrap();
                match mismatch {
                    "different prompt" => {
                        let other = if case["notice"]["scope"] == "any" {
                            &VECTORS["signed_decisions"][0]
                        } else {
                            &VECTORS["signed_decisions"][2]
                        };
                        feed(&mut keys, PEER, &visit, &notice(other), now);
                        let second = keys
                            .presence
                            .review_rows(&keys.registration, now)
                            .find_map(|row| row.authority.cloned())
                            .unwrap();
                        let other_job = keys
                            .presence
                            .start_review_approve(&second, &keys.registration, now)
                            .unwrap();
                        check.signer.prompt = other_job.prompt().clone();
                        other_job.abandon(&mut keys.presence);
                    }
                    "different slot" => {
                        let other = store::Opener::Memory(
                            Default::default(),
                            alfonso_approval_key::KeyForm::P256,
                            alfonso_approval_key::GuardKind::PasswordOnly,
                        );
                        check.signer.store = store::Store::default();
                        check.signer.store.check_in_memory = keys.store.check_in_memory.clone();
                        store::make(
                            &check.signer.store,
                            &other,
                            alfonso_core::approval_registration::KeyKind::Approval,
                            alfonso_core::approval_registration::KeyAction::MakeIfAbsent,
                        )
                        .unwrap();
                        check.signer.opener = other;
                    }
                    "wrong signature" => {
                        let store::Opener::Memory(memory, ..) = &check.signer.opener else {
                            unreachable!("only the offline store is used");
                        };
                        memory
                            .fail_next(
                                &store::slot(),
                                alfonso_approval_key::KeyKind::Approval,
                                alfonso_approval_key::memory::Failure::WrongKeySignature,
                            )
                            .unwrap();
                    }
                    _ => {}
                }
                let result = check.verify(|verification| {
                    verification.can_verify(&keys, now) && mismatch != "revoked opening"
                });
                let sent = result.finish(&mut keys, true, now);
                assert_eq!(
                    checks.load(Ordering::SeqCst),
                    usize::from(matches!(mismatch, "matching" | "wrong signature"))
                );
                if mismatch == "matching" {
                    assert!(sent.is_ok());
                } else {
                    assert!(sent.is_err());
                }
            }
        }
    }

    fn short(full: &Value, id: &str) -> Value {
        json!({
            "request_id": id, "asked_by": "A short request", "summary":"Confirm this action ✓",
            "summary_sha256":"sha256:91b87a27a43ca72a9fe473883bbc5360c15918fde268a1eb8b4e7cde3bfb2ddf",
            "expires_at_ms": full["expires_at_ms"], "computer":full["computer"],
            "device_fingerprint":full["device_fingerprint"], "pairing_id":full["pairing_id"],
        })
    }

    fn waiting_press_at(s: &mut App, which: crate::state::WindowId, peer: &str, card: &str) {
        *s.windows.get_mut(which).gate = Gate::settled(crate::gate::now(s));
        let operation = Operation {
            kind: "ask.answer",
            target: card.into(),
            choice: words::VERIFY_TO_APPROVE.into(),
        };
        assert_eq!(
            allows_expecting(s, which, "Approve", &operation, Press::Direct, peer, card),
            Some(true)
        );
    }

    fn waiting_press(s: &mut App, peer: &str, card: &str) {
        waiting_press_at(s, s.windows.first_id(), peer, card);
    }

    #[tokio::test]
    async fn paired_review_driver_full_arrivals_never_spend_a_shortcuts_waiting_press() {
        let case = cases()[0];
        let full = notice(case);
        let id = full["request_id"].as_str().unwrap();
        for (arrivals, other, direct) in [
            (vec!["short"], false, true),
            (vec!["full", "short"], false, false),
            (vec!["full", "poll", "short"], false, false),
            (vec!["full", "poll", "press", "short"], false, false),
            (vec!["full", "end", "short"], false, false),
            (vec!["short", "full", "end"], false, false),
            (
                vec!["colliding short", "full", "end", "short"],
                false,
                false,
            ),
            (
                vec!["full", "colliding short", "end", "short"],
                false,
                false,
            ),
            (
                vec!["colliding short", "different ref", "short"],
                false,
                true,
            ),
            (vec!["full", "end", "short"], true, true),
            (vec!["full", "end", "poll", "press", "short"], false, true),
        ] {
            let mut rt = window_of((980., 640.));
            let checks = Arc::new(AtomicUsize::new(0));
            let count = checks.clone();
            rt.update(|s, tx| {
                s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(WALL)));
                let keys = &mut s.data.approval_keys;
                keys.test_bind(PEER, &pairing(&full), true);
                if other {
                    keys.test_bind(OTHER, &pairing(&full), true);
                }
                keys.system = System::Mac;
                keys.store.check_in_memory = Some(Arc::new(move |_| {
                    count.fetch_add(1, Ordering::SeqCst);
                    alfonso_approval_key::CheckOutcome::Approved
                }));
                let visit = watch(keys, PEER);
                let other_visit = other.then(|| watch(keys, OTHER));
                let (short_peer, short_visit) = other_visit
                    .as_ref()
                    .map_or((PEER, &visit), |visit| (OTHER, visit));
                if !arrivals.contains(&"press") {
                    waiting_press(s, short_peer, "old-card");
                }
                let now = crate::gate::now(s);
                for event in &arrivals {
                    match *event {
                        "full" => feed(&mut s.data.approval_keys, PEER, &visit, &full, now),
                        "end" => feed(&mut s.data.approval_keys, PEER, &visit, &case["ended"], now),
                        "short" => feed(
                            &mut s.data.approval_keys,
                            short_peer,
                            short_visit,
                            &short(&full, "short"),
                            now,
                        ),
                        "colliding short" => feed(
                            &mut s.data.approval_keys,
                            PEER,
                            &visit,
                            &short(&full, id),
                            now,
                        ),
                        "different ref" => {
                            let mut different = short(&full, id);
                            different["request_ref"] = json!("different-reference");
                            feed(&mut s.data.approval_keys, PEER, &visit, &different, now);
                        }
                        "poll" => {
                            poll(s, tx);
                        }
                        "press" => waiting_press(s, short_peer, "fresh-card"),
                        _ => unreachable!(),
                    }
                }
                poll(s, tx);
                let keys = &mut s.data.approval_keys;
                let phase = keys.requests[&(short_peer.into(), "short".into())].phase;
                assert_eq!(
                    phase,
                    if direct {
                        Phase::Checking { direct: true }
                    } else {
                        Phase::Open
                    },
                    "{arrivals:?}"
                );
                for job in std::mem::take(&mut keys.planned) {
                    if let crate::source::approval_key::Planned::Sign { job, .. } = job {
                        let _ = job.run();
                    }
                }
                assert_eq!(
                    checks.load(Ordering::SeqCst),
                    usize::from(direct),
                    "{arrivals:?}"
                );
            });
        }
    }

    #[tokio::test]
    async fn paired_review_driver_full_arrival_closes_waits_in_other_and_closed_windows() {
        let case = cases()[0];
        let full = notice(case);
        for close_first in [true, false] {
            let mut rt = window_of((980., 640.));
            rt.update(|s, tx| {
                s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(WALL)));
                s.open_test_window("other");
                let other = s.windows.id_of(Some("other"));
                *s.windows.get_mut(s.windows.first_id()).window_active = true;
                let keys = &mut s.data.approval_keys;
                keys.test_bind(PEER, &pairing(&full), true);
                let visit = watch(keys, PEER);
                waiting_press_at(s, other, PEER, "other-card");
                let facts = bound_facts(&s.data.approval_keys, PEER).unwrap();
                let now = crate::gate::now(s);
                assert!(
                    s.windows
                        .get(other)
                        .gate
                        .awaited_presence(&facts, now)
                        .is_some()
                );
                if close_first {
                    crate::placement::forget_window(s, Some("other"));
                    assert_eq!(s.data.approval_keys.orphans.len(), 1);
                    waiting_press(s, PEER, "card");
                }
                feed(&mut s.data.approval_keys, PEER, &visit, &full, now);
                poll(s, tx);
                assert!(s.windows.ids().into_iter().all(|window| {
                    s.windows
                        .get(window)
                        .gate
                        .awaited_presence(&facts, now)
                        .is_none()
                }));
                feed(
                    &mut s.data.approval_keys,
                    PEER,
                    &visit,
                    &short(&full, "short"),
                    now,
                );
                poll(s, tx);
                assert_eq!(
                    s.data.approval_keys.requests[&(PEER.into(), "short".into())].phase,
                    Phase::Open
                );
                if close_first {
                    assert_eq!(s.data.approval_keys.orphans.len(), 1);
                }
            });
        }
    }
}
