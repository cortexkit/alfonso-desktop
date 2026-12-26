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

fn case_error(ops_file: &str, id: &str) -> Vec<u8> {
    let text = match ops_file {
        "v2" => include_str!("../../../../fixtures/remote-pairing-ops-v2/ops.json"),
        _ => include_str!("../../../../fixtures/remote-pairing-ops-v1/ops.json"),
    };
    let vectors: serde_json::Value = serde_json::from_str(text).unwrap();
    bytes(
        &vectors["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["id"] == id)
            .unwrap()["outcome"]["error"],
    )
}

fn approver_held_reply(tag: &str) -> Vec<u8> {
    let text = match tag {
        "v2.6" => include_str!("../../../../fixtures/callosum-desktop-approver-v2.6/cases.json"),
        _ => include_str!("../../../../fixtures/callosum-desktop-approver-v2.1/cases.json"),
    };
    let cases: serde_json::Value = serde_json::from_str(text).unwrap();
    cases["vault_hold"]["held"]["reply"]
        .as_str()
        .unwrap()
        .as_bytes()
        .to_vec()
}

fn open_card_dialog(w: &mut Paired, id: &str) {
    w.rt.update(|s, _| {
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        assert!(crate::panes::ask_dialog::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            id
        ));
    });
}

enum GrantSource {
    Frame(Vec<u8>),
    Fed(LinkError),
}

/// Allow on Test VM's vault access card meets Test VM holding its vault back:
/// both recorded refusals with `detail.reason` `"vault_hold"` (through the
/// recorder's refusal and through `LinkError::Refused`) make the card say the
/// hold and its clear command, selectable and without backticks on screen,
/// instead of "didn't accept" or "couldn't send". Nothing goes to Cingulate
/// and the grant is not asked again by itself.
#[test]
fn a_paired_vault_grant_held_back_says_how_to_allow_it_and_is_asked_once() {
    use alfonso_core::panes::approval_key as words;

    let v26 = approver_held_reply("v2.6");
    let ops_v2 = case_error("v2", "vault-hold-dispatch-refused");
    let v26_json: serde_json::Value = serde_json::from_slice(&v26).unwrap();
    let detail = serde_json::to_vec(&v26_json["detail"]).unwrap();

    enum Source {
        Frame(Vec<u8>),
        Fed(LinkError),
    }
    let sources = [
        Source::Frame(v26),
        Source::Frame(ops_v2),
        Source::Fed(LinkError::Refused {
            code: "fed_not_exposed".into(),
            message: v26_json["message"].as_str().unwrap().into(),
            detail: Some(detail),
        }),
    ];
    for source in sources {
        let vm = Recorder::new();
        vm.events("callosum.presence_watch", Vec::new());
        match source {
            Source::Frame(frame) => {
                vm.refuse_when(APPROVE, json!({}), &frame);
            }
            Source::Fed(error) => {
                vm.fed_error(APPROVE, error);
            }
        }
        let card = card();
        let id = card.id.clone();
        let mut w = window_with_card(&vm, &card);
        w.rt.update(|s, _| {
            let which = s.windows.first_id();
            vault::allow(s, which, &id, WORKSHOP, "option-1", Press::Direct);
        });
        open_card_dialog(&mut w, &id);
        w.until("the held vault note on the card", |rt| {
            rt.state.data.approval_keys.vault_notes.contains_key(&id)
        });
        // Long enough for anything sent again, or on to Cingulate, to have gone.
        w.idle();

        let other = w.rt.state.data.approval_computer_name(WORKSHOP);
        let fp = pairing().device_fingerprint.clone();
        assert_eq!(
            w.rt.state.data.approval_keys.view(WORKSHOP).app.as_deref(),
            Some(fp.as_str())
        );
        let expected_note = format!(
            "Alfonso on this computer may not use {other}\u{2019}s sign-ins and keys yet. On {other}, run `ck callosum vault-hold clear {fp}`, then try again here."
        );
        let expected_drawn = expected_note.replace('`', "");
        assert_eq!(
            w.rt.state
                .data
                .approval_keys
                .vault_notes
                .get(&id)
                .map(String::as_str),
            Some(expected_note.as_str())
        );
        assert!(
            drawn(&w.rt, &expected_drawn),
            "the card draws the held line with its command: {:?}",
            w.rt.elements()
                .iter()
                .filter_map(|e| e.text.as_deref())
                .filter(|t| t.contains("sign-ins"))
                .collect::<Vec<_>>()
        );
        assert!(
            !drawn(&w.rt, words::VAULT_REFUSED) && !drawn(&w.rt, words::UNSENT),
            "neither the generic refusal nor unsent words stand beside it"
        );
        assert_eq!(sent(&vm, APPROVE), (1, 0), "the grant is asked once");
        assert_eq!(sent(&vm, CHOICE), (0, 0), "nothing goes to Cingulate");
        assert_eq!(
            sent(&w.here, APPROVE),
            (0, 0),
            "never this computer's vault"
        );
        assert_eq!(
            round(&w.rt, &card),
            Some(RoundState::Issued(Some(VaultOutcome::Refused)))
        );
    }
}

/// Without `detail.reason` `"vault_hold"` the card says what it said before:
/// a refusal that arrived as `Refused` still reads "didn't accept your answer",
/// and one the link reported as unsent (as `fed_not_exposed` with `DidNotRun`
/// does) still reads "Couldn't send your answer." Neither is the hold's line.
#[test]
fn a_paired_vault_refusal_without_the_hold_reason_keeps_its_earlier_words() {
    use alfonso_core::panes::approval_key as words;

    let older_v21 = approver_held_reply("v2.1");
    let older_json: serde_json::Value = serde_json::from_slice(&older_v21).unwrap();
    let sources = [
        // A recorded older refusal without `detail`, on the module-refusal path.
        GrantSource::Fed(LinkError::Refused {
            code: "fed_not_exposed".into(),
            message: older_json["message"].as_str().unwrap().into(),
            detail: None,
        }),
        GrantSource::Frame(case_error("v1", "vault-hold-dispatch-refused")),
        // What the link itself returns for plain `fed_not_exposed` `DidNotRun`.
        GrantSource::Fed(LinkError::NotSent { timed_out: false }),
    ];
    for source in sources {
        let vm = Recorder::new();
        vm.events("callosum.presence_watch", Vec::new());
        let expect_unsent = matches!(&source, GrantSource::Fed(LinkError::NotSent { .. }));
        match source {
            GrantSource::Frame(frame) => {
                // `access.approve` frames without the reason arrive as module refusals.
                vm.refuse_when(APPROVE, json!({}), &frame);
            }
            GrantSource::Fed(error) => {
                vm.fed_error(APPROVE, error);
            }
        }
        let card = card();
        let id = card.id.clone();
        let mut w = window_with_card(&vm, &card);
        w.rt.update(|s, _| {
            let which = s.windows.first_id();
            vault::allow(s, which, &id, WORKSHOP, "option-1", Press::Direct);
        });
        open_card_dialog(&mut w, &id);
        w.until("the attempt settled", |rt| {
            round(rt, &card) == Some(RoundState::Issued(Some(VaultOutcome::Refused)))
        });
        w.idle();

        if expect_unsent {
            assert_eq!(
                w.rt.state
                    .data
                    .approval_keys
                    .vault_notes
                    .get(&id)
                    .map(String::as_str),
                Some(words::UNSENT)
            );
            assert!(drawn(&w.rt, words::UNSENT));
        } else {
            assert!(
                !w.rt.state.data.approval_keys.vault_notes.contains_key(&id),
                "no held or unsent note for a plain module refusal"
            );
            assert!(drawn(&w.rt, words::VAULT_REFUSED));
        }
        assert_eq!(sent(&vm, APPROVE), (1, 0), "not asked again by itself");
        assert_eq!(sent(&vm, CHOICE), (0, 0));
    }
}
