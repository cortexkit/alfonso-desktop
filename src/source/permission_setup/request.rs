//! A permission request is tied to one gated press and one verified process.
//! An unanswered question is checked while its page stays in sight.

use alfonso_core::gate::{Operation, Press as GatePress};
use subc_client_rs::{PermissionStatusRow, PermissionStatusState as State};

use super::*;
use wire::{Pair, RequestAnswer};

/// Stop below the service's 120 seconds, after which a request can ask again.
const FOCUS_LIMIT: Duration = Duration::from_secs(110);
const CHECK_EVERY: Duration = Duration::from_secs(4);
const WAKE: rune::WakeKey = rune::WakeKey::new(0x4d41_4350_4552_4d52);

pub(super) struct Followup {
    row: VerifiedRow,
    window: WindowId,
    until: Instant,
    next: Instant,
    epoch: u64,
    after_read: u64,
    sent: Option<u64>,
}

pub(crate) fn press_request(s: &mut App, row: VerifiedRow, epoch: u64, control: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let kind = s.press_kind(control, tx);
    start(s, row, epoch, window, control, kind);
}

pub(super) fn start(
    s: &mut App,
    row: VerifiedRow,
    epoch: u64,
    window: WindowId,
    control: &str,
    kind: GatePress,
) {
    let held = Shown::peek(&s.data.permission_setup);
    if s.run().looks_only()
        || s.run().draws_pictures()
        || !asks(s)
        || !page::in_sight(s, window)
        || held.waiting
        || !held.offers_request(&row)
        || held.request_epoch != Some(epoch)
        || connection(s) != Some(epoch)
        || !s.allows_press(
            window,
            control,
            &Operation::permission_request(&row, epoch),
            kind,
        )
    {
        return;
    }
    let began = crate::gate::now(s);
    cancel(s);
    let reads = &mut s.data.permission_setup_reads;
    let serial = reads.next();
    reads.press = Some(Press {
        serial,
        window,
        row: row.clone(),
        to: To::Settings,
        ability: None,
        listed: false,
        began: Some(began),
    });
    change(s, |held| {
        held.waiting = true;
        held.presses.failed = None;
        true
    });
    ask(
        s,
        serial,
        row,
        epoch,
        began + alfonso_core::gate::EXPIRY,
        false,
    );
}

fn ask(s: &mut App, serial: u64, row: VerifiedRow, epoch: u64, until: Instant, followup: bool) {
    let call = if followup {
        Call::Followup(serial, row.clone())
    } else {
        Call::Request(serial, row.clone())
    };
    send(s, call, move |consumer| async move {
        Answer::Requested(
            serial,
            wire::ask_permission(&consumer, &row, epoch, until).await,
        )
    });
}

pub(super) fn take_first(s: &mut App, mut press: Press, reply: RequestAnswer) {
    let Some(pair) = Pair::of(&press.row) else {
        return;
    };
    let mut failed = false;
    let open = match reply {
        RequestAnswer::Unsupported => {
            change(s, |held| std::mem::take(&mut held.presses.may_request));
            true
        }
        RequestAnswer::State(answer) => {
            let state = answer.state;
            keep(s, &press.row, answer);
            if state == State::NotRequested
                && let (Some(began), Some(epoch)) = (press.began, connection(s))
            {
                s.data.permission_setup_reads.followup = Some(Followup {
                    window: press.window,
                    row: press.row.clone(),
                    until: began + FOCUS_LIMIT,
                    next: crate::gate::now(s) + CHECK_EVERY,
                    epoch,
                    after_read: s.data.permission_setup_reads.serial,
                    sent: None,
                });
            }
            press.listed = true;
            if state == State::Granted {
                close_guide(s, &press.row);
            }
            if pair == Pair::Screen {
                state != State::Granted
            } else {
                state == State::Denied
            }
        }
        RequestAnswer::Refused(_) | RequestAnswer::Failed => {
            if let RequestAnswer::Refused(outcome) = reply {
                alfonso_core::log_line!("computer permissions: request refused: {outcome}");
            }
            failed = pair != Pair::Screen;
            !failed
        }
    };
    if open && !s.run().looks_only() && !s.windows.get(press.window).gate.looks_only() {
        let serial = press.serial;
        let row = press.row.clone();
        s.data.permission_setup_reads.press = Some(press);
        resolve(s, serial, row);
    } else {
        change(s, |held| {
            if failed {
                held.presses.failed = Some(press.row);
            }
            std::mem::take(&mut held.waiting)
        });
    }
}

fn keep(s: &mut App, row: &VerifiedRow, answer: PermissionStatusRow) {
    let after_read = s.data.permission_setup_reads.serial;
    change(s, |held| {
        if !held.contains(row) {
            return false;
        }
        let requested = &mut held.presses.requested;
        if let Some(old) = requested.iter_mut().find(|old| &old.row == row) {
            old.after_read = after_read;
            old.answer != answer && {
                old.answer = answer;
                true
            }
        } else {
            requested.push(rules::Requested {
                row: row.clone(),
                answer,
                after_read,
            });
            true
        }
    });
}

fn close_guide(s: &mut App, row: &VerifiedRow) {
    if crate::permission_card::open_for(s) == Some(row.permission) {
        crate::permission_card::close(s);
    }
}

pub(super) fn was_granted(s: &App, row: &VerifiedRow) -> bool {
    let held = Shown::peek(&s.data.permission_setup);
    held.presses
        .requested
        .iter()
        .find(|answer| &answer.row == row)
        .map(|answer| &answer.answer)
        .or_else(|| held.found.as_ref()?.as_ref().ok()?.answer_for(row))
        .is_some_and(|answer| answer.state == State::Granted)
}

fn still_shown(s: &App, follow: &Followup) -> bool {
    !s.run().looks_only()
        && !s.run().draws_pictures()
        && s.windows.has(follow.window)
        && !s.windows.get(follow.window).gate.looks_only()
        && page::in_sight(s, follow.window)
        && connection(s) == Some(follow.epoch)
        && Shown::peek(&s.data.permission_setup).contains(&follow.row)
}

/// Calendar, Reminders and Contacts check access in their reader apps, not
/// in the process that answers permission.status. While the question is
/// pending, permission.request joins it and reads its answer. The pinned
/// process, connection and deadline prevent that call from asking anew.
fn needs_request(s: &App, row: &VerifiedRow) -> bool {
    matches!(
        Pair::of(row),
        Some(Pair::Calendar | Pair::Reminders | Pair::Contacts)
    ) && Shown::peek(&s.data.permission_setup)
        .found
        .as_ref()
        .and_then(|found| found.as_ref().ok()?.answer_for(row))
        .is_some_and(|answer| answer.state == State::Unknown)
}

pub(super) fn poll(s: &mut App, windows: &[WindowId], manual: bool, tx: &mut Tx) {
    let Some(mut follow) = s.data.permission_setup_reads.followup.take() else {
        tx.cancel_wake(WAKE);
        return;
    };
    let now = crate::gate::now(s);
    if now >= follow.until || !still_shown(s, &follow) {
        forget_pending(s, &follow.row);
        tx.cancel_wake(WAKE);
        return;
    }
    let returned = windows.contains(&follow.window);
    let on_screen = s.windows.get(follow.window).on_screen;
    if on_screen && follow.sent.is_none() && (returned || manual || now >= follow.next) {
        follow.next = now + CHECK_EVERY;
        if needs_request(s, &follow.row) {
            let serial = s.data.permission_setup_reads.next();
            follow.sent = Some(serial);
            ask(
                s,
                serial,
                follow.row.clone(),
                follow.epoch,
                follow.until,
                true,
            );
        } else if !returned && !manual {
            // Coming back to the page and pressing Check again already
            // start the full status check.
            super::start(s, true);
        }
    }
    let at = if !on_screen || follow.sent.is_some() {
        follow.until
    } else {
        follow.next.min(follow.until)
    };
    tx.wake_after_key(WAKE, at.saturating_duration_since(now));
    s.data.permission_setup_reads.followup = Some(follow);
}

pub(super) fn cancel(s: &mut App) {
    if let Some(follow) = s.data.permission_setup_reads.followup.take() {
        forget_pending(s, &follow.row);
    }
}

fn forget_pending(s: &mut App, row: &VerifiedRow) {
    change(s, |held| {
        let before = held.presses.requested.len();
        held.presses
            .requested
            .retain(|kept| &kept.row != row || kept.answer.state != State::NotRequested);
        before != held.presses.requested.len()
    });
}

pub(super) fn checked(s: &mut App, serial: u64, reading: &Reading) {
    if s.data
        .permission_setup_reads
        .followup
        .as_ref()
        .is_some_and(|follow| {
            serial > follow.after_read
                && reading.answer_for(&follow.row).is_some_and(|answer| {
                    !matches!(answer.state, State::Unknown | State::NotRequested)
                })
        })
    {
        cancel(s);
    }
}

pub(super) fn is_followup(s: &App, serial: u64) -> bool {
    s.data
        .permission_setup_reads
        .followup
        .as_ref()
        .is_some_and(|follow| follow.sent == Some(serial))
}

pub(super) fn take_followup(s: &mut App, reply: RequestAnswer) {
    let Some(mut follow) = s.data.permission_setup_reads.followup.take() else {
        return;
    };
    let now = crate::gate::now(s);
    if now >= follow.until || !still_shown(s, &follow) {
        forget_pending(s, &follow.row);
        return;
    }
    match reply {
        RequestAnswer::State(answer)
            if matches!(answer.state, State::NotRequested | State::Unknown) =>
        {
            follow.sent = None;
            follow.next = now + CHECK_EVERY;
            s.data.permission_setup_reads.followup = Some(follow);
        }
        RequestAnswer::State(answer) => {
            if answer.state == State::Granted {
                close_guide(s, &follow.row);
            }
            keep(s, &follow.row, answer);
        }
        RequestAnswer::Unsupported => {
            change(s, |held| std::mem::take(&mut held.presses.may_request));
            forget_pending(s, &follow.row);
        }
        RequestAnswer::Refused(_) | RequestAnswer::Failed => forget_pending(s, &follow.row),
    }
}
