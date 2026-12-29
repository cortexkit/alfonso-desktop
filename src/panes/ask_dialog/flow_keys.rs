//! An automation install's key uses on its approval sheet. The dialog's
//! poll checks them once for each delivery of the card and each route that
//! holds it, never while drawing; the sheet lists them only while that check
//! is bound to the card it shows. A change of the delivery, of the list that
//! holds the card or of its route is a new revision of the card, which ends
//! a press held on its controls and the first of two presses, even where the
//! card comes back as it was.

use std::cell::RefCell;

use alfonso_core::panes::ask_dialog::approval::flow_keys::CheckedFlowKeys;

use super::approval_view::permission::stale;
use crate::dialog::Dialog;
use crate::source::approval_key::card_demand::Visits;
use crate::source::approval_key::filing::Filing;
use crate::state::{App, Which, WindowId};

/// Checks the key uses of the card open in window `which` again when its
/// delivery, its list or its route changed. Returns whether anything did.
pub(super) fn poll(s: &mut App, which: impl Which) -> bool {
    let which = s.windows.id_of(which);
    let proving = prove_again(s, which);
    check(s, which) || proving
}

/// An automation's card can change while its dialog stays open, which ended
/// the proof of where the card before it was filed. The new one gets its own,
/// once, as it would if the dialog were opened on it.
fn prove_again(s: &mut App, which: WindowId) -> bool {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    let id = &opened.id;
    let approvals = &s.data.approvals;
    let changed = opened.closed.is_none()
        && approvals.cards.get(id).is_some_and(|card| {
            !card.is_grant()
                && card.signable().is_some()
                && Some(card.round) == opened.approval_round
        })
        && opened
            .permission_visit
            .as_ref()
            .is_none_or(|visits| visits.borrow().ended())
        && opened.write_at.as_ref() == Some(&s.data.ask_at(id))
        && !stale(s, opened)
        && approvals.can_verify_filing(approvals.computer_of(id), id, s.app_clock_ms());
    let place = opened.write_at.as_ref().filter(|_| changed);
    let Some(visits) = place.and_then(|at| Visits::opened(s, id, opened.serial(), &at.place))
    else {
        return false;
    };
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog {
        opened.permission_visit = Some(RefCell::new(visits));
    }
    true
}

fn check(s: &mut App, which: WindowId) -> bool {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    if !opened.is_approval() || opened.closed.is_some() {
        return false;
    }
    let approvals = &s.data.approvals;
    let card = approvals
        .cards
        .get(&opened.id)
        .filter(|card| card.kind == "flow_install");
    let filing = card.map(|_| {
        (
            approvals.computer_of(&opened.id).map(str::to_owned),
            opened
                .write_at
                .as_ref()
                .and_then(|at| Filing::of(&s.data, &opened.id, &at.place)),
        )
    });
    if opened.flow_filing == filing
        && opened
            .flow_keys
            .as_ref()
            .is_some_and(|keys| card.is_some_and(|card| keys.binds(card)))
    {
        return false;
    }
    // Drop the filing as soon as the card leaves the list. Its checked
    // descriptions still belong to the read-only review of the answer in
    // flight. Without them the sheet mistakes a signed install for a card
    // the local vault couldn't read. Any new listing must be checked afresh.
    let keep_descriptions = opened.flow_keys.is_some() && opened.awaiting_receipt(s);
    let keys = card
        .zip(filing.as_ref().and_then(|(_, route)| route.as_ref()))
        .and_then(|(card, route)| CheckedFlowKeys::check(card, route.route()));
    if opened.flow_filing == filing && (keep_descriptions || opened.flow_keys == keys) {
        return false;
    }
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog else {
        return false;
    };
    opened.flow_filing = filing;
    if !keep_descriptions {
        opened.flow_keys = keys;
    }
    opened
        .approval_revision
        .set(opened.approval_revision.get() + 1);
    true
}
