use alfonso_core::gate::Press;
use alfonso_core::wire::agent_details::Request;
use alfonso_core::wire::outbox;
use rune::{El, Key, Mods, Phase, PhysicalInput, Tx};

use super::{Call, Page, local_agent, opened, opened_mut, retire, send};
use crate::dialog::stop_everything::Input;
use crate::state::{App, Which};

pub(crate) const HOLD: &str = "details-retire-hold";

/// The request a hold or a press on the Retire page would send now, with
/// the operation it authorizes. For an Alfonso a paired computer holds,
/// that needs a valid preview of its open work there.
fn request(s: &App, which: impl Which) -> Option<(alfonso_core::gate::Operation, Request)> {
    let opened = opened(s, which)?;
    let Page::Retire(retire) = &opened.page else {
        return None;
    };
    if let Some(pair) = retire::holder_pair(s, opened) {
        return retire.paired_request(opened.agent(), &pair, outbox::new_id);
    }
    // A retirement sent for a paired holder whose answer is lost or awaited
    // is never sent through this computer's own page.
    if retire.pinned().is_some() {
        return None;
    }
    retire.request(
        opened.agent(),
        local_agent(s, opened.agent()),
        outbox::new_id,
    )
}

fn down(s: &mut App, input: Input, press: Press, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some((op, req)) = request(s, which) else {
        return;
    };
    // For an Alfonso a paired computer holds, the hold is checked as a
    // press would be, and what it was checked on is kept for its finish.
    let (op, held) = if opened(s, which).is_some_and(|opened| retire::paired(s, opened)) {
        let Some((op, pressed)) = retire::hold(s, which, op) else {
            return;
        };
        (op, Some(pressed))
    } else {
        (op, None)
    };
    disarm(s, which);
    if let Some(opened) = opened_mut(s, which) {
        opened.retire_hold = held;
    }
    s.begin_agent_hold(HOLD, op, input, press, Some(req), tx);
}

fn activate(s: &mut App, tx: &mut Tx) {
    if !tx.assistive_press() || s.windows.get(tx.window_key()).holds.is_holding() {
        tx.live_only();
        return;
    }
    let which = s.windows.id_of(tx.window_key());
    crate::source::screen_reader::settle(s, which);
    let Some((op, req)) = request(s, which) else {
        return;
    };
    let paired = opened(s, which).is_some_and(|opened| retire::paired(s, opened));
    // For an Alfonso a paired computer holds, the second activation counts
    // only while the dialog still shows what the first one was made on.
    let first = opened(s, which).and_then(|opened| match opened.assistive_ready {
        false => None,
        true => Some(opened.assistive_review.clone()),
    });
    // The press after the person confirmed the retirement to the computer is
    // the last one, whether or not the first is still remembered.
    let first = match first {
        None if s.windows.get(which).gate.holds_confirmation() => {
            Some(paired.then(|| super::remote::review(s, which)).flatten())
        }
        first => first,
    };
    match first {
        Some(Some(drawn)) if paired => {
            let pressed = retire::press(s, which, &drawn, op);
            if let Some(opened) = opened_mut(s, which) {
                opened.assistive_ready = false;
                opened.assistive_review = None;
            }
            if let Some(pressed) = pressed {
                retire::send_there(s, which, pressed, req, tx);
            }
            tx.instant();
            return;
        }
        Some(None) if !paired => {
            if s.allows_press(which, HOLD, &op, Press::Assistive) {
                // Only a hold finishes as a paired one; this press is this
                // computer's own.
                if let Some(opened) = opened_mut(s, which) {
                    opened.retire_hold = None;
                }
                send_retire(s, req, tx);
            }
            return;
        }
        // A first activation, or a second one whose first was made for an
        // Alfonso held elsewhere than it is now, arms the hold afresh.
        _ => {}
    }
    let review = paired.then(|| super::remote::review(s, which)).flatten();
    if paired && review.is_none() {
        return;
    }
    if s.windows
        .get(which)
        .gate
        .check_press(Press::Assistive, crate::gate::now(s))
        .is_ok()
        && let Some(opened) = opened_mut(s, which)
    {
        // The first activation cannot leave an authorization that a key or a
        // pointer press might accidentally spend.
        opened.assistive_ready = true;
        opened.assistive_review = review;
        tx.instant();
    }
}

fn input(key: &Key) -> Option<Input> {
    match key {
        Key::Enter => Some(Input::Enter),
        Key::Text(text) if text == " " => Some(Input::Space),
        _ => None,
    }
}

pub(super) fn disarm(s: &mut App, which: impl Which) {
    if opened(s, which).is_some_and(|opened| opened.assistive_ready)
        && let Some(opened) = opened_mut(s, which)
    {
        opened.assistive_ready = false;
        opened.assistive_review = None;
    }
}

pub(super) fn bind(button: El) -> El {
    button
        .on_press(activate)
        .on_drag(|s: &mut App, drag, tx| match drag.phase {
            Phase::Down => down(
                s,
                Input::Pointer,
                Press::of_pointer(false, drag.clicks as usize),
                tx,
            ),
            Phase::Up => {
                if s.release_stop_everything(tx.window_key(), Input::Pointer) {
                    tx.instant();
                }
            }
            Phase::Move => {}
        })
        .on_key(|s: &mut App, ev, tx| {
            let Some(input) = input(&ev.key) else {
                return false;
            };
            if ev.mods == Mods::default() && !tx.key_repeat() {
                let press = s.press_kind(HOLD, tx);
                down(s, input, press, tx);
            }
            true
        })
        .on_key_up(|s: &mut App, ev, tx| {
            let released = input(&ev.key)
                .is_some_and(|input| s.release_stop_everything(tx.window_key(), input));
            if released {
                tx.instant();
            }
            released
        })
        .on_focus_change(|s: &mut App, focused, tx| {
            if !focused {
                s.release_stop_everything(tx.window_key(), Input::Enter);
                s.release_stop_everything(tx.window_key(), Input::Space);
                disarm(s, tx.window_key());
            }
        })
        .on_physical_input(|s: &mut App, event, tx| {
            if matches!(event, PhysicalInput::FocusLost) {
                s.cancel_stop_everything(tx.window_key());
                disarm(s, tx.window_key());
            }
            false
        })
}

/// Retirement can proceed only after a completed hold or a second assistive activation.
pub(crate) fn send_retire(s: &mut App, request: Request, tx: &mut Tx) {
    // A head's proposal to retire an Alfonso takes the same hold, and its
    // finished hold approves the proposal instead.
    if request.op() == alfonso_core::wire::Op::CoreAskAnswer {
        crate::panes::ask_dialog::send_proposal_hold(s, request, tx);
        return;
    }
    let which = s.windows.id_of(tx.window_key());
    // A hold started for an Alfonso a paired computer holds finishes only
    // as it was started, whatever the dialog shows now.
    if let Some(pressed) = opened_mut(s, which).and_then(|opened| opened.retire_hold.take()) {
        retire::send_there(s, which, pressed, request, tx);
        return;
    }
    let Some(opened_state) = opened(s, tx.window_key()) else {
        return;
    };
    let local = local_agent(s, opened_state.agent());
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return;
    };
    let Page::Retire(retire) = &mut opened.page else {
        return;
    };
    if retire.can_send(local) {
        retire.start(request.clone());
        opened.assistive_ready = false;
        send(s, Call::Agent(request), tx);
    }
}
