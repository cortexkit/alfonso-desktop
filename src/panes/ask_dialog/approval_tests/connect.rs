//! A Basal flow card whose vault permissions are connect needs: one press
//! of Approve sends the vault's batch, whose computer check is the person's
//! check, and the card is answered only once the vault applied the batch.

use super::*;

use std::collections::VecDeque;

use alfonso_core::wire::Op;
use alfonso_core::wire::consent::Card;
use alfonso_core::wire::vault_answer::{STALE, Stopped};
use subc_client_rs::CallError;
use tokio::sync::oneshot;

use crate::panes::sign_ins::connect_samples::{self as samples, Look, PROVIDERS};
use crate::source::ApprovalRecheck;

type VaultResult = Result<Vec<u8>, CallError>;

#[derive(Default)]
struct Calls {
    sent: Vec<(Op, Vec<u8>)>,
    awaiting: VecDeque<oneshot::Sender<VaultResult>>,
}

type Log = Rc<RefCell<Calls>>;

struct Window {
    rt: Runtime<App>,
    id: String,
    vault: Log,
    answers: Wire,
    rechecks: Rc<RefCell<Vec<u64>>>,
}

fn card(s: &App) -> Card {
    let mut card = samples::flow_card(&PROVIDERS, s.model.now + 26 * 60_000);
    card.created_at = s.model.now - 2 * 60_000;
    card
}

fn window() -> Window {
    let mut rt = window_of((1728., 1080.));
    let vault = Log::default();
    let answers = Wire::default();
    let rechecks = Rc::new(RefCell::new(Vec::new()));
    let (ear, read, checks) = (vault.clone(), answers.clone(), rechecks.clone());
    rt.update(move |s, _| {
        s.model.source = Source::Live;
        samples::rows(s, Look::Rest);
        let card = card(s);
        crate::panes::ask_dialog::connect_scenes::install(s, card);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            read.borrow_mut().push(request.clone());
            None
        }));
        s.panes.ask_dialog.vault_home_read = Some(Box::new(move |serial| {
            Some(crate::source::VaultHomeReply {
                serial,
                home: alfonso_core::wire::vault_cards::home::decode(
                    vault_access_scenes::CONFIRMED_HOME,
                ),
            })
        }));
        s.panes.ask_dialog.vault_wire = Some(Rc::new(move |op, bytes| {
            let (send, receive) = oneshot::channel();
            let mut calls = ear.borrow_mut();
            calls.sent.push((op, bytes));
            calls.awaiting.push_back(send);
            receive
        }));
        s.panes.ask_dialog.approval_read = Some(Box::new(move |_, serial| {
            checks.borrow_mut().push(serial);
        }));
    });
    settle(&mut rt, 3);
    let id = rt.state.data.approvals.cards.keys().next().unwrap().clone();
    Window {
        rt,
        id,
        vault,
        answers,
        rechecks,
    }
}

fn grant_index(rt: &Runtime<App>) -> usize {
    opened(rt)
        .taken
        .options
        .iter()
        .position(|option| option.grant)
        .unwrap()
}

fn approve(rt: &mut Runtime<App>) {
    let at = grant_index(rt);
    hit(rt, &send::option_key(at), 0.);
}

fn ops(log: &Log) -> Vec<Op> {
    log.borrow().sent.iter().map(|(op, _)| *op).collect()
}

fn vault_reply(rt: &mut Runtime<App>, log: &Log, reply: VaultResult) {
    assert!(
        log.borrow_mut()
            .awaiting
            .pop_front()
            .unwrap()
            .send(reply)
            .is_ok()
    );
    rt.update(|_, _| {});
    settle(rt, 3);
}

fn batch(name: &str) -> VaultResult {
    let sample: Value = serde_json::from_slice(match name {
        "approved" => {
            include_bytes!("../../../../fixtures/connect-flow-v1/batch-approved.json").as_slice()
        }
        "stale" => {
            include_bytes!("../../../../fixtures/connect-flow-v1/batch-stale.json").as_slice()
        }
        "declined" => {
            include_bytes!("../../../../fixtures/connect-flow-v1/batch-declined.json").as_slice()
        }
        _ => unreachable!("{name}"),
    })
    .unwrap();
    Ok(serde_json::to_vec(&sample["body"]).unwrap())
}

#[test]
fn approving_sends_the_vaults_batch_first_and_answers_the_card_once_it_applied() {
    let mut w = window();
    assert!(rect_of(&w.rt, "connect-section").is_some());
    approve(&mut w.rt);
    assert_eq!(
        ops(&w.vault),
        [Op::VaultSecretApproveBatch],
        "only the vault's batch goes out first"
    );
    {
        let calls = w.vault.borrow();
        let sent: Value = serde_json::from_slice(&calls.sent[0].1).unwrap();
        assert_eq!(sent["method"], "secret.approve_batch");
        let items = sent["params"]["items"].as_array().unwrap();
        assert_eq!(items.len(), 3, "one item per connect statement");
        assert_eq!(items[0]["card_ref"], w.id.as_str());
        assert!(items[1].get("card_ref").is_none() && items[2].get("card_ref").is_none());
        assert!(items.iter().all(|item| item["kind"] == "flow"));
    }
    assert!(w.answers.borrow().is_empty());
    // The recorded success applied three items: this card's three.
    vault_reply(&mut w.rt, &w.vault, batch("approved"));
    assert_eq!(
        ops(&w.vault),
        [Op::VaultSecretApproveBatch, Op::ConsentAnswer]
    );
    let answer: Value = serde_json::from_slice(&w.vault.borrow().sent[1].1).unwrap();
    assert_eq!(answer["params"]["elicitationId"], w.id.as_str());
    assert!(answer["params"].get("envelope_b64url").is_none());
}

/// A declined computer check approved nothing: the card isn't answered and
/// says so; a later press sends a new batch.
#[test]
fn a_declined_check_never_answers_the_card() {
    let mut w = window();
    approve(&mut w.rt);
    vault_reply(&mut w.rt, &w.vault, batch("declined"));
    assert_eq!(ops(&w.vault), [Op::VaultSecretApproveBatch]);
    assert!(w.answers.borrow().is_empty());
    assert!(
        opened(&w.rt)
            .vault_stop(&w.rt.state.panes.ask_dialog)
            .is_some_and(|stop| matches!(stop, Stopped::ConfirmationRefused(_)))
    );
}

/// The vault found a request changed during the check: nothing is
/// answered, the card is read again, and Approve takes no press until that
/// read is back; then the next press approves what the card says now.
#[test]
fn a_stale_batch_reads_the_card_again_before_approve_takes_a_press() {
    let mut w = window();
    approve(&mut w.rt);
    vault_reply(&mut w.rt, &w.vault, batch("stale"));
    assert_eq!(ops(&w.vault), [Op::VaultSecretApproveBatch]);
    assert!(w.answers.borrow().is_empty());
    assert_eq!(w.rechecks.borrow().len(), 1, "the card is read again");
    assert!(top_of(&w.rt, STALE).is_some(), "the vault's words show");
    pass_ready_time(&mut w.rt);
    approve(&mut w.rt);
    assert_eq!(
        ops(&w.vault),
        [Op::VaultSecretApproveBatch],
        "no press is taken while the card is read again"
    );
    // The card comes back as it now stands.
    let serial = w.rechecks.borrow()[0];
    w.rt.update(move |s, _| {
        let card = card(s);
        s.data.approval_rechecks.push(ApprovalRecheck {
            serial,
            result: Ok(Some(card)),
        });
    });
    settle(&mut w.rt, 3);
    assert!(
        top_of(&w.rt, STALE).is_some(),
        "the words stay after the read"
    );
    pass_ready_time(&mut w.rt);
    approve(&mut w.rt);
    assert_eq!(
        ops(&w.vault),
        [Op::VaultSecretApproveBatch, Op::VaultSecretApproveBatch]
    );
}

/// A Basal card with no vault permission goes to Cingulate alone, which
/// runs the computer's check itself.
#[test]
fn a_card_without_vault_permissions_is_answered_without_the_vault() {
    let (mut rt, id, ordinary) = super::window(ApprovalScene::Flow, true);
    open_in_dialog(&mut rt, &id);
    let at = grant_index(&rt);
    let digit = rules::option_number(at);
    number(&mut rt, &digit);
    number(&mut rt, &digit);
    assert_eq!(ordinary.borrow().len(), 1);
    let sent = sent(&ordinary);
    assert_eq!(sent["params"]["elicitationId"], id.as_str());
    assert!(rt.state.panes.ask_dialog.vault_wire.is_none());
}

/// Every answer the window sent, by whichever wire carried it, with the
/// choice it named.
fn answered(w: &Window) -> Vec<Value> {
    let ordinary = w
        .answers
        .borrow()
        .iter()
        .map(|request| serde_json::from_slice::<Value>(request.body()).unwrap())
        .collect::<Vec<_>>();
    let vault = w
        .vault
        .borrow()
        .sent
        .iter()
        .filter(|(op, _)| *op == Op::ConsentAnswer)
        .map(|(_, body)| serde_json::from_slice::<Value>(body).unwrap())
        .collect::<Vec<_>>();
    ordinary.into_iter().chain(vault).collect()
}

/// A card the person had started to decline, replaced under its id by one
/// this app can't read: the earlier first press doesn't carry over, so the
/// next press only readies the Decline. Nothing on the replacement can be
/// granted or connected. A Decline started afresh is sent as before, for
/// the card as it stands now.
#[test]
fn an_unreadable_replacement_keeps_no_earlier_press_and_takes_only_a_fresh_decline() {
    let mut w = window();
    assert!(rect_of(&w.rt, "connect-section").is_some());
    let options = opened(&w.rt).taken.options.clone();
    let decline = options.iter().position(|option| !option.grant).unwrap();
    let grant = grant_index(&w.rt);
    let key = send::option_key(decline);
    hit(&mut w.rt, &key, 0.);
    assert!(rect_of(&w.rt, &format!("{key}-tag")).is_some(), "readied");
    assert!(answered(&w).is_empty());

    let id = w.id.clone();
    w.rt.update(move |s, _| {
        let card = s.data.approvals.cards.get_mut(&id).unwrap();
        card.round += 1;
        card.vault = Some(Err(
            "This approval can’t be read here, so it can only be declined.".into(),
        ));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    settle(&mut w.rt, 3);
    assert!(
        opened(&w.rt).current_arm().is_none(),
        "the earlier press survived"
    );
    assert!(rect_of(&w.rt, "approval-unreadable").is_some());
    assert!(rect_of(&w.rt, "connect-section").is_none());
    assert!(rect_of(&w.rt, &send::option_key(grant)).is_none());

    // No usable answer: the press that would have completed the earlier
    // Decline only readies this one.
    hit(&mut w.rt, &key, 14.);
    assert!(
        answered(&w).is_empty(),
        "an earlier press answered the new card"
    );
    assert!(rect_of(&w.rt, &format!("{key}-tag")).is_some());
    // A fresh Decline: its second press sends it.
    hit(&mut w.rt, &key, 0.);
    let sent = answered(&w);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["params"]["elicitationId"], w.id.as_str());
    assert_eq!(
        sent[0]["params"]["choiceId"],
        serde_json::json!(options[decline].id)
    );
    assert!(
        !ops(&w.vault).contains(&Op::VaultSecretApproveBatch),
        "nothing was granted"
    );
}

/// The note that the person may approve before connecting ends a package's
/// Connect section, which installs nothing until its services are
/// connected, and is left out of an automation install's: whether its
/// version runs also depends on the vault allowing the key uses it lists.
#[test]
fn only_a_package_ends_its_connect_section_with_the_approve_first_note() {
    for (kind, noted) in [("package", true), ("flow_install", false)] {
        let mut rt = crate::screen_tests::window_of((1400., 1300.));
        rt.update(move |s, _| {
            samples::rows(s, Look::Rest);
            let mut card = card(s);
            card.kind = kind.into();
            crate::panes::ask_dialog::connect_scenes::install(s, card);
        });
        settle(&mut rt, 3);
        assert!(rect_of(&rt, "connect-section").is_some(), "{kind}");
        assert!(
            crate::screen_tests::top_of(&rt, alfonso_core::connect::ADD_KEY).is_some(),
            "{kind}"
        );
        assert_eq!(
            crate::screen_tests::top_of(&rt, alfonso_core::connect::NOTE).is_some(),
            noted,
            "{kind}"
        );
    }
}
