//! Allow on a paired computer's vault access card sends that computer two
//! changes: the grant this computer signed, to its vault
//! (`access.approve`), and, once the vault has granted it, the card's
//! choice, to Cingulate there (`consent.answer`). The paired computer's
//! catalog lists both as changes, and its link refuses a change sent as a
//! read without sending it, so each must leave as a change. Both go over the
//! link to that computer that was current when Allow was pressed, and only
//! while it still is: a link replaced or lost since sends nothing, not even
//! over a new link to the same computer. Each goes at most once; a lost
//! answer is not followed by a second send.
//!
//! Each case runs through the window's own poll and the source's dispatch,
//! to a recorder standing in for the paired computer, which records whether
//! each call came as a change or a read. The grant is signed with this
//! desktop's test keys in memory; no system check is shown.

use std::cell::Cell;
use std::rc::Rc;

use alfonso_core::approval_registration::Action;
use alfonso_core::gate::Press;
use alfonso_core::vault_card_approval::{RoundState, VaultOutcome};
use alfonso_core::wire::consent::{Card, Update};
use alfonso_core::wire::paired_approval::registration::{
    ConfirmReply, RegisteredFacts, StatusReply,
};
use alfonso_fed::LinkError;

use super::super::*;
use super::key_writes::{generation, pairing, sent, window_with_test_vm};
use crate::source::approval_key::{owner, presses, vault};

/// The vault's grant of a signed access request.
const APPROVE: &str = "access.approve";
/// The card's choice, recorded by Cingulate.
const CHOICE: &str = "consent.answer";
/// A vault reply that grants: the app reads only whether it names an error.
const GRANTED: &[u8] = br#"{"result":{"ok":true}}"#;

/// What happens on the way, once Allow is pressed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Case {
    /// The link stays as it was, and Test VM grants and records the choice.
    Current,
    /// The vault's answer is lost: the grant may or may not have been made.
    VaultReplyLost,
    /// Cingulate's answer to the choice is lost.
    ChoiceReplyLost,
    /// Test VM's catalog doesn't offer the grant, so its link refuses it
    /// without sending it.
    NotOffered,
    /// Another link to Test VM replaces the one Allow was pressed over,
    /// while the grant is being signed.
    ReplacedWhileSigning,
    /// The link goes while the grant is being signed, and no other comes.
    LostWhileSigning,
    /// Another link to Test VM replaces it after the grant has gone and
    /// before the vault's answer arrives, so before the choice would go.
    ReplacedBetweenSteps,
}

/// Test VM, answering the grant and the choice as `case` says. Its
/// presence watch stays open with nothing on it.
fn test_vm(case: Case) -> Arc<Recorder> {
    let vm = Recorder::new();
    vm.events("callosum.presence_watch", Vec::new());
    match case {
        Case::NotOffered => vm.fed_error(APPROVE, LinkError::OperationNotShared),
        Case::VaultReplyLost => vm.fed_error(APPROVE, LinkError::TimedOut),
        _ => vm.reply(APPROVE, GRANTED.to_vec()),
    };
    if case == Case::ChoiceReplyLost {
        vm.fed_error(CHOICE, LinkError::TimedOut);
    } else {
        vm.reply(
            CHOICE,
            include_bytes!(
                "../../../../fixtures/vault-access-cards-served-v1/answer-desktop-allow-reply.json"
            )
            .to_vec(),
        );
    }
    vm
}

/// The vault access card Test VM lists: a one-time grant, its Allow live.
fn card() -> Card {
    let record = crate::panes::ask_dialog::vault_access_scenes::record("grant");
    alfonso_core::wire::consent::card(&record).unwrap()
}

/// A window paired with `vm` as Test VM, this desktop set up there with
/// its keys registered with that computer's vault, and the card listed,
/// the clock inside its time.
fn window_with_card(vm: &Arc<Recorder>, card: &Card) -> Paired {
    let mut w = window_with_test_vm(vm);
    let link = generation(&w);
    let at = card.expires_at.unwrap() - 9 * 60_000;
    let card = card.clone();
    w.rt.update(move |s, _| {
        s.test_clock = Some(Rc::new(Cell::new(at)));
        s.model.now = at;
        let seat = owner::Seat {
            window: s.windows.first_id(),
            surface: owner::Surface::Row(1),
            control: "row".into(),
        };
        let keys = &mut s.data.approval_keys;
        keys.test_bind(WORKSHOP, &pairing(), false);
        keys.test_status_over(WORKSHOP, link, StatusReply::None(pairing()));
        presses::set_up(s, seat, WORKSHOP, Press::Direct);
        // Set-up's steps are answered here, in this one update, as
        // Connected Devices and the vault there would answer them.
        let keys = &mut s.data.approval_keys;
        let Some(Action::Confirm(ticket, _)) = keys.test_take_action() else {
            panic!("set-up confirms here first");
        };
        let facts = RegisteredFacts {
            pairing: pairing(),
            approval_key_fingerprint: keys.test_fingerprint(),
        };
        keys.test_confirmed(&ticket, Ok(ConfirmReply::Registered(facts)));
        keys.test_vault_stored();
        s.data
            .approvals
            .apply_there(WORKSHOP, Update::All(vec![card]));
    });
    w
}

/// Gives Test VM another link, as a reconnection does: the same computer,
/// at a new link generation.
fn replace_link(s: &mut App) -> Arc<Recorder> {
    let replacement = test_vm(Case::Current);
    s.data.links.stand_in(
        &[(WORKSHOP, WORKSHOP_BOX)],
        [(WORKSHOP.to_owned(), Some(replacement.link()))],
    );
    replacement
}

/// What the rules hold of the card's round now.
fn round(rt: &Runtime<App>, card: &Card) -> Option<RoundState> {
    rt.state.data.approval_keys.vault_cards.round_state(
        WORKSHOP,
        &pairing().pairing_id,
        &card.id,
        card.round,
    )
}

/// Allow on Test VM's vault access card, through what `case` says happens
/// on the way: the signed grant goes to that computer as one change and,
/// once granted, the choice as one change, each over the link Allow was
/// pressed over and never over another; a lost answer sends nothing again,
/// and a refusal nothing more.
fn allow_on_test_vm(case: Case) {
    let vm = test_vm(case);
    let card = card();
    let mut w = window_with_card(&vm, &card);
    let link = generation(&w);
    let resume = (case == Case::ReplacedBetweenSteps).then(|| vm.pause_reply(APPROVE));
    let mut other = None;
    let id = card.id.clone();
    w.rt.update(|s, _| {
        let which = s.windows.first_id();
        vault::allow(s, which, &id, WORKSHOP, "option-1", Press::Direct);
        assert!(
            s.data.approval_keys.test_planned().contains(&"vault sign"),
            "Allow started no signature ({case:?})"
        );
        match case {
            Case::ReplacedWhileSigning => other = Some(replace_link(s)),
            Case::LostWhileSigning => s
                .data
                .links
                .stand_in(&[(WORKSHOP, WORKSHOP_BOX)], [(WORKSHOP.to_owned(), None)]),
            _ => {}
        }
    });
    let (grants, choices) = match case {
        Case::Current | Case::ChoiceReplyLost => {
            w.until(
                &format!("the choice answered at Test VM ({case:?})"),
                |_| vm.answered(CHOICE) >= 1,
            );
            (1, 1)
        }
        Case::VaultReplyLost => {
            w.until("the grant's answer lost", |rt| {
                round(rt, &card) == Some(RoundState::Issued(Some(VaultOutcome::Unknown)))
            });
            (1, 0)
        }
        Case::NotOffered => {
            w.until("the grant refused without being sent", |rt| {
                rt.state
                    .data
                    .approval_keys
                    .vault_notes
                    .contains_key(&card.id)
            });
            (1, 0)
        }
        Case::ReplacedWhileSigning | Case::LostWhileSigning => {
            w.until(&format!("the grant not sent ({case:?})"), |rt| {
                let keys = &rt.state.data.approval_keys;
                keys.vault_notes.contains_key(&card.id)
                    && !keys
                        .test_planned()
                        .iter()
                        .any(|kind| kind.starts_with("vault"))
            });
            (0, 0)
        }
        Case::ReplacedBetweenSteps => {
            w.until("the grant at Test VM", |_| sent(&vm, APPROVE) != (0, 0));
            w.rt.update(|s, _| other = Some(replace_link(s)));
            w.until("Test VM's new link", |rt| {
                rt.state
                    .data
                    .computer_bindings
                    .get(WORKSHOP)
                    .is_some_and(|binding| binding.number != link)
            });
            resume.unwrap().send(()).unwrap();
            w.until("the vault's grant taken", |rt| {
                round(rt, &card) == Some(RoundState::Issued(Some(VaultOutcome::Succeeded)))
            });
            (1, 0)
        }
    };
    // Long enough for anything sent again, or sent on, to have gone.
    w.idle();
    assert_eq!(sent(&vm, APPROVE), (grants, 0), "the grant, {case:?}");
    assert_eq!(sent(&vm, CHOICE), (choices, 0), "the choice, {case:?}");
    if let Some(other) = &other {
        assert_eq!(sent(other, APPROVE), (0, 0), "the grant over the new link");
        assert_eq!(sent(other, CHOICE), (0, 0), "the choice over the new link");
    }
    for method in [APPROVE, CHOICE] {
        assert_eq!(
            sent(&w.here, method),
            (0, 0),
            "{method} sent to this computer ({case:?})"
        );
    }
    // Allow's round is spent, whatever happened after the signature.
    if grants == 1 {
        assert!(
            matches!(round(&w.rt, &card), Some(RoundState::Issued(_))),
            "{case:?}"
        );
    }
}

/// Test VM grants and records the choice: one change each, no read.
#[test]
fn a_paired_vault_cards_grant_and_choice_each_go_there_as_one_change() {
    allow_on_test_vm(Case::Current);
}

/// The vault's answer is lost: the grant is not sent again, and no choice
/// follows a grant that may not have been made.
#[test]
fn a_paired_vault_grant_whose_answer_is_lost_is_not_sent_again() {
    allow_on_test_vm(Case::VaultReplyLost);
}

/// Cingulate's answer to the choice is lost: the choice is not sent again.
#[test]
fn a_paired_vault_cards_choice_whose_answer_is_lost_is_not_sent_again() {
    allow_on_test_vm(Case::ChoiceReplyLost);
}

/// Test VM's catalog doesn't offer the grant: it is offered once as a
/// change, refused unsent, and nothing follows.
#[test]
fn a_paired_vault_grant_test_vm_does_not_offer_goes_once_and_nothing_follows() {
    allow_on_test_vm(Case::NotOffered);
}

/// A new link to Test VM replaces the one Allow was pressed over while the
/// grant is signed: nothing goes over either link.
#[test]
fn a_paired_vault_grant_is_not_sent_over_a_link_that_replaced_the_pressed_one() {
    allow_on_test_vm(Case::ReplacedWhileSigning);
}

/// The link goes while the grant is signed: nothing is sent.
#[test]
fn a_paired_vault_grant_is_not_sent_once_the_pressed_link_is_lost() {
    allow_on_test_vm(Case::LostWhileSigning);
}

/// A new link to Test VM replaces the pressed one between the grant and
/// the choice: the choice goes over neither link.
#[test]
fn a_paired_vault_cards_choice_is_not_sent_over_a_link_that_replaced_the_pressed_one() {
    allow_on_test_vm(Case::ReplacedBetweenSteps);
}
