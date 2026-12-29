//! The presses that set this computer up for a paired computer or for its
//! own Connected Devices, turn that off, answer a typed confirmation
//! Connected Devices asked for, cancel one, and check again. Each write is
//! one gate operation the rules name and use once. Cancel and Check again
//! write nothing, but before they read or change anything each checks that
//! the person pressed it once, on the surface that shows it, in front, in a
//! window a person drives; a typed confirmation's Confirm and Cancel act
//! only on the surface that owns it ([`owner`](super::owner)).

use alfonso_core::approval_registration::{
    LocalAction, PreparedLocal, PreparedSetup, PreparedSetupAgain, Ticket,
};
use alfonso_core::gate::Press;
use alfonso_core::panes::computers::LOCAL_ROW;

use super::owner::{Chain, Seat, shown};
use super::presence_ui::authorize;
use crate::state::{App, Which};

/// Set up… on the row, Set up approvals on a card or the dialog: Connected
/// Devices on this computer registers the key with that computer, then that
/// computer's vault takes it, all from one press, which `seat` then owns.
/// While a typed confirmation of that set-up waits, the same control is
/// its Confirm, which only its owner can press. The rules plan each call
/// after the one before has answered; none is sent again.
pub(crate) fn set_up(s: &mut App, seat: Seat, computer: &str, press: Press) {
    let chain = Chain::SetUp(computer.to_owned());
    if let Some(attempt) = s.data.approval_keys.attempt(&chain) {
        // One no live seat owns can't be confirmed: it is forgotten.
        if let Some(attempt) = attempt {
            confirm_setup(s, seat, computer, &attempt, press);
        }
        return;
    }
    let Some(prepared) = s.data.approval_keys.registration.prepare_setup(computer) else {
        return;
    };
    if !authorize(s, seat.window, &seat.control, &prepared.operation(), press) {
        return;
    }
    let now = crate::gate::now(s);
    let keys = &mut s.data.approval_keys;
    let gate = &mut s.windows.get_mut(seat.window).gate;
    match keys.registration_changed(|rules| rules.start_setup(prepared, gate, now)) {
        Ok(action) => {
            if let Some(held) = keys.computers.get_mut(computer) {
                held.typed_expired = false;
            }
            if let Some(action) = &action {
                keys.started(chain, seat, action.ticket());
            }
            keys.plan(action);
        }
        Err(error) => {
            alfonso_core::log_line!("approval key: set-up for {computer} didn't start: {error:?}");
            keys.changed();
        }
    }
}

pub(super) fn retry_vault(s: &mut App, seat: Seat, prepared: PreparedSetup, press: Press) {
    if !authorize(s, seat.window, &seat.control, &prepared.operation(), press) {
        return;
    }
    let now = crate::gate::now(s);
    let keys = &mut s.data.approval_keys;
    let gate = &mut s.windows.get_mut(seat.window).gate;
    match keys.registration_changed(|rules| rules.start_setup(prepared, gate, now)) {
        Ok(action) => keys.plan(action),
        Err(_) => keys.changed(),
    }
}

/// Confirm on the typed confirmation that answered `attempt` of
/// `computer`'s set-up: it sends the token once, and only from the control
/// that started that set-up, while that attempt still waits.
pub(crate) fn confirm_setup(
    s: &mut App,
    seat: Seat,
    computer: &str,
    attempt: &Ticket,
    press: Press,
) {
    let chain = Chain::SetUp(computer.to_owned());
    if !s.data.approval_keys.owns(&chain, &seat, attempt) {
        return;
    }
    let Some(prepared) = s.data.approval_keys.registration.prepare_setup(computer) else {
        return;
    };
    if !authorize(s, seat.window, &seat.control, &prepared.operation(), press) {
        return;
    }
    let now = crate::gate::now(s);
    let keys = &mut s.data.approval_keys;
    let gate = &mut s.windows.get_mut(seat.window).gate;
    match keys.registration_changed(|rules| rules.start_setup(prepared, gate, now)) {
        Ok(action) => keys.plan(action),
        Err(error) => {
            alfonso_core::log_line!("approval key: Confirm for {computer} didn't go: {error:?}");
            keys.changed();
        }
    }
}

/// Set up again… on a paired computer's row, which `seat` then owns, or
/// with `attempt`, Confirm on the typed confirmation that answered it,
/// only from the control that started it. Connected Devices on this
/// computer vouches again for the key already registered there; it makes no
/// key, writes nothing to the vault and removes nothing.
pub(crate) fn set_up_again(
    s: &mut App,
    seat: Seat,
    computer: &str,
    prepared: PreparedSetupAgain,
    attempt: Option<&Ticket>,
    press: Press,
) {
    let chain = Chain::SetUpAgain(computer.to_owned());
    if attempt.is_some_and(|attempt| !s.data.approval_keys.owns(&chain, &seat, attempt)) {
        return;
    }
    if !authorize(s, seat.window, &seat.control, &prepared.operation(), press) {
        return;
    }
    let now = crate::gate::now(s);
    let keys = &mut s.data.approval_keys;
    let gate = &mut s.windows.get_mut(seat.window).gate;
    match keys.registration_changed(|rules| rules.start_setup_again(prepared, gate, now)) {
        Ok(action) => {
            if attempt.is_none() {
                keys.started(chain, seat, action.ticket());
            }
            keys.plan(Some(action));
        }
        Err(error) => {
            alfonso_core::log_line!(
                "approval key: Set up again for {computer} didn't start: {error:?}"
            );
            keys.changed();
        }
    }
}

/// Set up or Turn off on this computer's own row, or with `attempt`,
/// Confirm on the typed confirmation that answered it, only from the
/// control that started that set-up. A set-up's press owns what follows.
pub(crate) fn local(
    s: &mut App,
    seat: Seat,
    prepared: PreparedLocal,
    attempt: Option<&Ticket>,
    press: Press,
) {
    if attempt.is_some_and(|attempt| !s.data.approval_keys.owns(&Chain::Here, &seat, attempt)) {
        return;
    }
    if !authorize(s, seat.window, &seat.control, &prepared.operation(), press) {
        return;
    }
    let now = crate::gate::now(s);
    let replaced = prepared.replaces().map(str::to_owned);
    let window = seat.window;
    let keys = &mut s.data.approval_keys;
    let gate = &mut s.windows.get_mut(window).gate;
    match keys.registration_changed(|rules| rules.start_local(prepared, gate, now)) {
        Ok(action) => {
            // The registration names the old key only until the new one takes
            // its place, so it is kept from here on.
            if let Some(replaced) = replaced {
                keys.key_replaced(&replaced, window);
            }
            match &action {
                LocalAction::Key(ticket, _)
                | LocalAction::Register(ticket, _)
                | LocalAction::Look(ticket, _)
                | LocalAction::VaultCreate(ticket, _)
                    if attempt.is_none() =>
                {
                    keys.started(Chain::Here, seat, ticket);
                }
                LocalAction::Remove(..) | LocalAction::VaultDelete(..) => keys.turned_off_here(),
                _ => {}
            }
            keys.plan_local(Some(action));
        }
        Err(error) => {
            alfonso_core::log_line!("approval key: this computer's press didn't start: {error:?}");
            keys.changed();
        }
    }
}

/// Turn off on the row: Connected Devices there removes this desktop's key.
/// It only narrows what this desktop may do, so it asks for no check.
pub(crate) fn turn_off(
    s: &mut App,
    which: impl Which,
    computer: &str,
    control: &str,
    press: Press,
) {
    let which = s.windows.id_of(which);
    let Some(prepared) = s.data.approval_keys.registration.prepare_turn_off(computer) else {
        return;
    };
    if !authorize(s, which, control, &prepared.operation(), press) {
        return;
    }
    let now = crate::gate::now(s);
    let keys = &mut s.data.approval_keys;
    let gate = &mut s.windows.get_mut(which).gate;
    match keys.registration_changed(|rules| rules.start_turn_off(prepared, gate, now)) {
        Ok(action) => {
            keys.row_moved_on(computer);
            keys.plan(Some(action));
        }
        Err(error) => {
            alfonso_core::log_line!(
                "approval key: Turn off for {computer} didn't start: {error:?}"
            );
            keys.changed();
        }
    }
}

/// Whether a press of a control that writes nothing may act: the person
/// pressed it once, in a window they drive, on the surface for `row` that
/// shows it in front now.
pub(super) fn read_only_press(s: &App, seat: &Seat, row: &str, press: Press) -> bool {
    let now = crate::gate::now(s);
    shown(s, seat, row)
        && s.windows
            .get(seat.window)
            .gate
            .check_press(press, now)
            .is_ok()
}

/// Cancel beside the typed confirmation that answered `attempt` of
/// `chain`: its token goes and nothing is sent. Only Cancel on the surface
/// that owns that confirmation acts, and only while that attempt still
/// waits; the chain ends there.
pub(crate) fn cancel(s: &mut App, seat: Seat, chain: &Chain, attempt: &Ticket, press: Press) {
    if !read_only_press(s, &seat, chain.row(), press)
        || !s.data.approval_keys.owned_on(chain, &seat, attempt)
    {
        return;
    }
    let keys = &mut s.data.approval_keys;
    keys.registration_changed(|rules| match chain {
        Chain::SetUp(_) => rules.cancel(attempt),
        Chain::SetUpAgain(_) => {
            rules.cancel_setup_again(attempt);
        }
        Chain::Here => {
            rules.cancel_local_confirmation(attempt);
        }
    });
    keys.ended(chain);
}

/// Check again on the approvals row `row` (a paired computer's fingerprint,
/// or [`LOCAL_ROW`]): one read of what is registered there, and a look at
/// the approval key that prompts for nothing. It writes nothing and resumes
/// no earlier write; a confirmation waiting there stays with its owner.
pub(crate) fn check_again(s: &mut App, seat: Seat, row: &str, press: Press) {
    if !read_only_press(s, &seat, row, press) {
        return;
    }
    let keys = &mut s.data.approval_keys;
    let read = if row == LOCAL_ROW {
        let read = keys.registration_changed(|rules| rules.check_local_again());
        let reads = read.is_some();
        keys.plan_local(read);
        reads
    } else {
        // The rules read only while nothing else is under way there, so a
        // set-up chain the row had is over and the read doesn't continue it.
        let read = keys.registration_changed(|rules| rules.check_again(row));
        let reads = read.is_some();
        if reads {
            keys.row_moved_on(row);
        }
        keys.plan(read);
        reads
    };
    if read {
        keys.look_again();
    }
}
