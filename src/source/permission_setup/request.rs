//! A permission request is tied to one gated press and one verified process.
//! The only continuation asks what macOS answered when that window returns.

use alfonso_core::gate::{Operation, Press as GatePress};
use subc_client_rs::{PermissionStatusRow, PermissionStatusState as State};

use super::*;
use wire::{Pair, RequestAnswer};

/// Leave a margin before the module can open another question at 120 seconds.
const FOCUS_LIMIT: Duration = Duration::from_secs(110);

struct Return {
    row: VerifiedRow,
    window: WindowId,
    until: Instant,
    epoch: u64,
}

#[derive(Default)]
pub(super) struct Followup {
    ready: Option<Return>,
    sent: Option<(u64, Return)>,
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
    let reads = &mut s.data.permission_setup_reads;
    reads.followup = Followup::default();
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
    ask(s, serial, row, epoch, began + alfonso_core::gate::EXPIRY);
}

fn ask(s: &mut App, serial: u64, row: VerifiedRow, epoch: u64, until: Instant) {
    send(
        s,
        Call::Request(serial, row.clone()),
        move |consumer| async move {
            Answer::Requested(
                serial,
                wire::ask_permission(&consumer, &row, epoch, until).await,
            )
        },
    );
}

pub(super) fn take_first(s: &mut App, mut press: Press, reply: RequestAnswer) {
    let Some(pair) = Pair::of(&press.row) else {
        return;
    };
    let mut failed = false;
    let open = match reply {
        RequestAnswer::Unsupported => {
            s.data.permission_setup_reads.followup = Followup::default();
            change(s, |held| std::mem::take(&mut held.presses.may_request));
            true
        }
        RequestAnswer::State(answer) => {
            let state = answer.state;
            keep(s, &press.row, answer);
            if state == State::NotRequested
                && let (Some(began), Some(epoch)) = (press.began, connection(s))
            {
                s.data.permission_setup_reads.followup.ready = Some(Return {
                    window: press.window,
                    row: press.row.clone(),
                    until: began + FOCUS_LIMIT,
                    epoch,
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

fn still_shown(s: &App, follow: &Return) -> bool {
    !s.run().looks_only()
        && !s.run().draws_pictures()
        && s.windows.has(follow.window)
        && !s.windows.get(follow.window).gate.looks_only()
        && page::in_sight(s, follow.window)
        && connection(s) == Some(follow.epoch)
        && Shown::peek(&s.data.permission_setup).contains(&follow.row)
}

pub(super) fn returned(s: &mut App, windows: &[WindowId]) {
    let followup = &mut s.data.permission_setup_reads.followup;
    let ready = followup.ready.take();
    let sent = followup.sent.take();
    if let Some((serial, sent)) = sent.filter(|(_, sent)| still_shown(s, sent)) {
        s.data.permission_setup_reads.followup.sent = Some((serial, sent));
    }
    let Some(follow) =
        ready.filter(|ready| crate::gate::now(s) < ready.until && still_shown(s, ready))
    else {
        return;
    };
    if windows.contains(&follow.window) {
        let reads = &mut s.data.permission_setup_reads;
        let serial = reads.next();
        let (row, epoch, until) = (follow.row.clone(), follow.epoch, follow.until);
        reads.followup.sent = Some((serial, follow));
        ask(s, serial, row, epoch, until);
    } else {
        s.data.permission_setup_reads.followup.ready = Some(follow);
    }
}

pub(super) fn is_followup(s: &App, serial: u64) -> bool {
    s.data
        .permission_setup_reads
        .followup
        .sent
        .as_ref()
        .is_some_and(|(id, _)| *id == serial)
}

pub(super) fn take_followup(s: &mut App, reply: RequestAnswer) {
    let follow = s
        .data
        .permission_setup_reads
        .followup
        .sent
        .take()
        .map(|(_, follow)| follow);
    let Some(follow) = follow.filter(|follow| still_shown(s, follow)) else {
        return;
    };
    match reply {
        RequestAnswer::State(answer) => {
            if answer.state == State::Granted {
                close_guide(s, &follow.row);
            }
            keep(s, &follow.row, answer);
        }
        RequestAnswer::Unsupported => {
            change(s, |held| std::mem::take(&mut held.presses.may_request));
        }
        RequestAnswer::Refused(_) | RequestAnswer::Failed => {}
    }
}
