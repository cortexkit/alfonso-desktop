use alfonso_core::panes::ask_dialog::approval::grants::{self, HomeApproval};
use alfonso_core::vault_access_view;
use alfonso_core::vault_view::{CONFIRMATION_WAITING, confirmation_words, not_home_words};
use alfonso_core::wire::{consent::Card, vault_answer::Stopped, vault_cards::ConfirmationRefusal};
use rune::El;

use super::{Opened, SMALL, sections, words};
use crate::state::App;
use crate::ui::scale::S4;

/// Whether the vault lets this computer allow what the open card asks of it.
/// A card that asks the vault for nothing, such as an app's permission or a
/// settings change, needs no word of the vault's, and none is ever read for it.
pub(in crate::panes::ask_dialog) fn allows_vault(s: &App, opened: &Opened) -> bool {
    let of_the_vault = |card: &Card| card.vault.is_some() || card.fleet.is_some();
    let asks_the_vault = match s.data.approvals.cards.get(&opened.id) {
        Some(card) => of_the_vault(card),
        None => opened
            .approval_card
            .borrow()
            .as_ref()
            .is_none_or(of_the_vault),
    };
    if !asks_the_vault {
        return true;
    }
    let not_home = matches!(
        refusal(s, opened),
        Some(ConfirmationRefusal::NotHome { .. })
    );
    if follows_home(s, opened) {
        return home(opened) == HomeApproval::Confirms && !not_home;
    }
    let card = opened.approval_card.borrow();
    let access = card
        .as_ref()
        .and_then(|card| vault_access_view::access(card.vault.as_ref()));
    let expected = access.and_then(|access| access.computer.as_deref());
    opened.vault_home.allows(expected) && !not_home
}

/// Whether the open card is a secret-use or flow-install card,
/// which this computer allows only as the vault's home in confirm mode.
fn follows_home(s: &App, opened: &Opened) -> bool {
    match s.data.approvals.cards.get(&opened.id) {
        Some(card) => grants::approved_at_home(card),
        None => opened
            .approval_card
            .borrow()
            .as_ref()
            .is_some_and(grants::approved_at_home),
    }
}

fn home(opened: &Opened) -> HomeApproval<'_> {
    HomeApproval::of(opened.vault_home.settled())
}

pub(super) fn waiting(s: &App, opened: &Opened) -> bool {
    // A retry already has a place to show the wait on the full card.
    !opened.vault_retry_wait.busy()
        && opened.approval_round.is_some_and(|round| {
            s.panes
                .ask_dialog
                .vault_answers
                .confirming(&opened.id, round)
        })
}

/// Whether the vault holds a grant for the open card without its answer, or
/// may hold one: the card then only goes on with that, and isn't allowed anew.
pub(in crate::panes::ask_dialog) fn must_retry(s: &App, opened: &Opened) -> bool {
    opened
        .vault_stop(&s.panes.ask_dialog)
        .is_some_and(Stopped::hides_decline)
}

fn refusal<'a>(s: &'a App, opened: &'a Opened) -> Option<&'a ConfirmationRefusal> {
    match opened.vault_stop(&s.panes.ask_dialog) {
        Some(Stopped::ConfirmationRefused(refusal)) => Some(refusal),
        _ => None,
    }
}

/// Why the computer's check didn't allow the last press, or, for a card
/// with no rule of its own, that another computer holds the vault.
pub(super) fn note(s: &App, opened: &Opened, expected: Option<&str>) -> Option<String> {
    let name = |member: &str| super::access::computer_name(s, member);
    if let Some(refusal) = refusal(s, opened) {
        let computer = match refusal {
            ConfirmationRefusal::NotHome { remedy_member } => name(remedy_member),
            _ => None,
        };
        return Some(computer.map_or_else(
            || confirmation_words(refusal, false, None),
            |computer| format!("Approve on {computer}"),
        ));
    }
    if follows_home(s, opened) {
        return None;
    }
    let computer = opened.vault_home.remote_home(expected)?.and_then(name);
    Some(computer.map_or_else(
        || not_home_words(None),
        |computer| format!("Approve on {computer}"),
    ))
}

/// The line a secret-use or flow-install card keeps while this
/// computer can't allow it: approving here is off, or another computer holds
/// the vault. None for any other card, and before the vault answers.
pub(super) fn home_line(s: &App, opened: &Opened) -> Option<String> {
    if !follows_home(s, opened) {
        return None;
    }
    if let Some(computer) = opened
        .vault_home
        .remote_home(None)
        .flatten()
        .and_then(|member| super::access::computer_name(s, member))
    {
        return Some(format!("Approve on {computer}"));
    }
    home(opened).line(|member| super::access::computer_name(s, member))
}

pub(super) fn waiting_foot(s: &App) -> El {
    sections::divide(sections::footer_shell(), &s.palette).child(
        words(s, CONFIRMATION_WAITING, SMALL, s.palette.ink_2)
            .key("approval-status")
            .px(S4)
            .role("status"),
    )
}
