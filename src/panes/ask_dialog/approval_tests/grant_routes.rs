use super::*;

use alfonso_core::gate::Press;
use alfonso_core::panes::approval_key::System;
use alfonso_core::wire::card_picks::Selections;
use alfonso_core::wire::consent::{self, Card, Update};
use alfonso_core::wire::paired_approval::PairingFacts;
use alfonso_core::wire::vault_answer::Stopped;
use serde_json::json;

use crate::source::approval_key::TEST_DEVICE_FINGERPRINT;
use crate::source::{ApprovalRecheck, VaultReply};

const PAIRED: &str = "test-review-computer";

fn decode(record: &Value) -> Card {
    consent::card_from_bytes(&serde_json::to_vec(record).unwrap()).unwrap()
}

fn grant_for(ordinary: &Card) -> Card {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/grant-card-v2.3/cases.json"
    ))
    .unwrap();
    let mut record = vectors["cases"][2]["get"]["reply"]["result"].clone();
    record["elicitationId"] = json!(ordinary.id);
    record["round"] = json!(ordinary.round);
    let card = decode(&record);
    assert!(card.grant_review().is_some(), "expected a checked review");
    card
}

fn marked(record: &Value) -> Card {
    let mut record = record.clone();
    record["grant"] = Value::Null;
    let card = decode(&record);
    assert!(card.is_grant() && card.grant_review().is_none());
    card
}

fn apply(s: &mut App, computer: Option<&str>, update: Update) {
    if let Some(computer) = computer {
        s.data.approvals.apply_there(computer, update);
    } else {
        s.data.approvals.apply(update);
    }
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
}

fn replace(s: &mut App, card: &Card, computer: Option<&str>) {
    if let Some(computer) = computer {
        s.data.scene_paired(computer);
        apply(s, None, Update::Removed(card.id.clone()));
    }
    apply(s, computer, Update::Changed(Box::new(card.clone())));
}

fn until(rt: &mut Runtime<App>, reason: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..80 {
        if ready(rt) {
            return;
        }
        rt.frame(0.025);
    }
    panic!("timed out waiting for {reason}");
}

fn gate_log() -> (Vec<Operation>, Vec<Operation>) {
    (
        crate::gate::take_attempted(),
        crate::gate::take_authorized(),
    )
}

#[test]
fn a_grant_replacement_refuses_a_press_on_the_still_drawn_ordinary_choice() {
    let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
    open_in_dialog(&mut rt, &id);
    number(&mut rt, "1");
    assert!(opened(&rt).armed.is_some());
    let option = opened(&rt).taken.options[0].clone();
    let grant = grant_for(&rt.state.data.approvals.cards[&id]);
    let _ = gate_log();
    rt.update(|s, tx| {
        // The list can receive the replacement before the queued press is
        // handled, with the old model and its readied choice still drawn.
        s.data.approvals.apply(Update::Changed(Box::new(grant)));
        send::option_pressed(s, 0, Press::Direct, tx);
        send::give_approval(s, tx.window_key(), option, "option-1", Press::Direct);
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    assert_eq!(
        gate_log(),
        (vec![], vec![]),
        "a stale ordinary press reached the gate"
    );
    assert!(wire.borrow().is_empty());
}

#[test]
fn a_grant_replacement_cannot_recover_the_windows_kept_ordinary_answer() {
    let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
    open_in_dialog(&mut rt, &id);
    let ordinary = rt.state.data.approvals.cards[&id].clone();
    number(&mut rt, "1");
    number(&mut rt, "1");
    assert_eq!(wire.borrow().len(), 1);
    let answer = wire.borrow()[0].clone();
    let choice = answer.choice().to_owned();
    let picks = Selections::default();
    let checked = grant_for(&ordinary);
    let mut conflicting = marked(&json!({
        "kind": ordinary.kind, "elicitationId": id, "state": "pending", "round": ordinary.round,
    }));
    conflicting.kind.clone_from(&ordinary.kind);
    let mut kind_only = ordinary.clone();
    kind_only.kind = "grant".to_owned();

    for mut grant in [checked, conflicting, kind_only] {
        // Even a matching ordinary choice already in memory cannot revive the retry.
        grant.options.clone_from(&ordinary.options);
        rt.update(|s, _| {
            let kept = &mut s.panes.ask_dialog.approval_requests;
            kept.keep(&ordinary, answer.clone()).unwrap();
            assert!(Arc::ptr_eq(&answer, &kept.get(&ordinary, &choice).unwrap()));
            assert!(Arc::ptr_eq(
                &answer,
                &approval::request(&ordinary, &choice, kept).unwrap()
            ));
            assert!(Arc::ptr_eq(
                &answer,
                &approval::picked_request(&ordinary, &choice, &picks, kept).unwrap()
            ));

            replace(s, &grant, None);
            let card = &s.data.approvals.cards[&id];
            let kept = &mut s.panes.ask_dialog.approval_requests;
            assert!(kept.get(card, &choice).is_none());
            assert!(kept.keep(card, answer.clone()).is_err());
            assert!(approval::request(card, &choice, kept).is_err());
            assert!(approval::picked_request(card, &choice, &picks, kept).is_err());
        });
        until(&mut rt, "the ordinary cache to be pruned", |rt| {
            rt.state
                .panes
                .ask_dialog
                .approval_requests
                .get(&ordinary, &choice)
                .is_none()
        });
    }
}

#[test]
fn a_late_ordinary_answer_cannot_settle_or_label_a_permission_review() {
    for computer in [None, Some(PAIRED)] {
        let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
        open_in_dialog(&mut rt, &id);
        number(&mut rt, "1");
        number(&mut rt, "1");
        assert_eq!(wire.borrow().len(), 1);
        let request = wire.borrow()[0].clone();
        let grant = grant_for(&rt.state.data.approvals.cards[&id]);
        rt.update(|s, _| {
            s.close_dialog(s.windows.first_id());
            replace(s, &grant, computer);
            s.panes.ask_dialog.approval_read = Some(Box::new(|_, _| {
                panic!("an old answer must not start a recheck on the permission review")
            }));
            s.panes.ask_dialog.vault_wire = Some(Rc::new(|_, _| {
                panic!("a permission review must not send a vault request")
            }));
        });
        open_in_dialog(&mut rt, &id);
        let _ = gate_log();
        number(&mut rt, "1");
        number(&mut rt, "2");
        assert!(opened(&rt).armed.is_none());
        assert_eq!(
            wire.borrow().len(),
            1,
            "the only send was the ordinary answer"
        );
        assert_eq!(gate_log(), (vec![], vec![]));
        for result in [
            AnswerDelivery::NotTaken("not sent".into()),
            AnswerDelivery::Uncertain("lost reply".into()),
            AnswerDelivery::Settled(Answered::Taken),
        ] {
            rt.update(|s, _| {
                s.data.approval_replies.push(ApprovalReply {
                    request: request.clone(),
                    result,
                });
            });
            until(&mut rt, "the answer to be consumed", |rt| {
                rt.state.data.approval_replies.is_empty()
            });
            assert_review(&rt, &grant, computer);
        }
    }
}

fn assert_review(rt: &Runtime<App>, grant: &Card, computer: Option<&str>) {
    let approvals = &rt.state.data.approvals;
    assert_eq!(&approvals.cards[&grant.id], grant);
    assert_eq!(approvals.computer_of(&grant.id), computer);
    assert_eq!(opened(rt).id, grant.id);
    assert!(
        opened(rt).exchange.failure.is_none(),
        "an old reply labeled the permission review"
    );
    assert!(
        opened(rt).exchange.over.is_none(),
        "an old reply ended the permission review"
    );
    let ask = rt
        .state
        .model
        .asks
        .iter()
        .find(|ask| ask.id == grant.id)
        .unwrap();
    assert!(ask.options.is_empty());
}

#[test]
fn a_late_recheck_keeps_the_replacement_and_its_origin() {
    for (computer, found) in [(None, true), (Some(PAIRED), false)] {
        let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
        let serial = Rc::new(RefCell::new(None));
        let record_serial = serial.clone();
        rt.update(move |s, _| {
            s.panes.ask_dialog.approval_read = Some(Box::new(move |_, serial| {
                *record_serial.borrow_mut() = Some(serial);
            }));
        });
        open_in_dialog(&mut rt, &id);
        number(&mut rt, "1");
        number(&mut rt, "1");
        rt.update(|s, _| {
            s.data.approval_replies.push(ApprovalReply {
                request: wire.borrow()[0].clone(),
                result: AnswerDelivery::Uncertain("lost reply".into()),
            });
        });
        until(&mut rt, "the ordinary recheck to start", |_| {
            serial.borrow().is_some()
        });
        let serial = serial.borrow().unwrap();
        let ordinary = rt.state.data.approvals.cards[&id].clone();
        let grant = grant_for(&ordinary);
        rt.update(|s, _| replace(s, &grant, computer));
        // The replacement closes the old opening, even at the same round.
        // The recheck can still arrive while the new review is open.
        until(&mut rt, "the ordinary card to close", |rt| {
            rt.state.windows.first().dialog.is_none()
        });
        open_in_dialog(&mut rt, &id);
        assert!(opened(&rt).taken.options.is_empty());
        assert_review(&rt, &grant, computer);
        rt.update(|s, _| {
            s.data.approval_rechecks.push(ApprovalRecheck {
                serial,
                result: Ok(found.then_some(ordinary)),
            });
        });
        until(&mut rt, "the recheck to be consumed", |rt| {
            rt.state.data.approval_rechecks.is_empty()
        });
        assert_review(&rt, &grant, computer);
    }
}

#[test]
fn late_vault_replies_discard_only_the_replaced_rounds_in_flight_answer() {
    for (computer, returned) in [(None, true), (Some(PAIRED), false)] {
        let (mut rt, id, wire) = window(ApprovalScene::Vault, true);
        open_in_dialog(&mut rt, &id);
        let ordinary = rt.state.data.approvals.cards[&id].clone();
        let grant = grant_for(&ordinary);
        let round = ordinary.round;
        let other_round = round + 1;
        rt.update(|s, _| {
            let Some(Dialog::Ask(opened)) = &*s.windows.first().dialog else {
                panic!("expected a vault approval")
            };
            let authority = opened.vault_home.authority().clone();
            assert!(authority.confirms());
            let allow = opened
                .taken
                .options
                .iter()
                .find(|option| option.grant)
                .unwrap();
            let select = || {
                opened
                    .vault
                    .selection_at(&opened.taken, allow, true, s.model.now)
                    .unwrap()
                    .unwrap()
            };
            let (selected, other) = (select(), select());
            let held = &mut s.panes.ask_dialog.vault_answers;
            let answer = held
                .begin(&ordinary, selected, s.model.now, &authority)
                .unwrap();
            let mut other_card = ordinary.clone();
            other_card.round = other_round;
            held.begin(&other_card, other, s.model.now, &authority)
                .unwrap();
            assert!(held.sending(&id, round) && held.sending(&id, other_round));
            replace(s, &grant, computer);
            s.data.vault_replies.push(if returned {
                VaultReply::Returned(Box::new(answer), Err(Stopped::Unconfirmed))
            } else {
                VaultReply::Interrupted {
                    id: id.clone(),
                    round,
                }
            });
        });
        until(&mut rt, "the vault reply to be consumed", |rt| {
            rt.state.data.vault_replies.is_empty()
        });
        until(&mut rt, "the replaced vault card to close", |rt| {
            rt.state.windows.first().dialog.is_none()
        });
        open_in_dialog(&mut rt, &id);
        assert_review(&rt, &grant, computer);
        let held = &rt.state.panes.ask_dialog.vault_answers;
        assert!(
            !held.sending(&id, round),
            "the old vault answer is still in flight"
        );
        assert!(
            held.step(&id, round).is_none(),
            "the old vault answer can be retried"
        );
        assert!(held.stopped(&id, round).is_none());
        assert!(
            held.sending(&id, other_round),
            "the unrelated round lost its answer"
        );
        assert!(wire.borrow().is_empty());
    }
}

#[test]
fn a_conflicting_marker_prevents_vault_access_command_and_paired_setup() {
    for (record, computer) in [
        (vault_access_scenes::record("grant"), None),
        (
            sandbox_scenes::vector(crate::screen_tests::approval_time(), false),
            None,
        ),
        (
            json!({
                "elicitationId": "paired-ordinary", "round": 4, "kind": "consent", "state": "pending",
                "requirePresence": true, "title": "Review before installing",
                "options": [{"id": "approve", "label": "Approve", "effect": "grant"}]
            }),
            Some(PAIRED),
        ),
    ] {
        let ordinary = decode(&record);
        let grant = marked(&record);
        let is_vault = ordinary.kind == alfonso_core::vault_access_view::KIND;
        let id = ordinary.id.clone();
        let (mut rt, _, approval_wire) = window(ApprovalScene::Ordinary, true);
        let vault_ops = Rc::new(RefCell::new(Vec::new()));
        let send = vault_ops.clone();
        rt.update(move |s, _| {
            if let Some(computer) = computer {
                s.data.scene_paired(computer);
                s.data.approval_keys.system = System::Mac;
                s.data.approval_keys.test_bind(
                    computer,
                    &PairingFacts {
                        computer: "01".repeat(32),
                        device_fingerprint: TEST_DEVICE_FINGERPRINT.into(),
                        pairing_id: "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:0".into(),
                    },
                    false,
                );
            }
            if is_vault {
                s.model.now = ordinary.expires_at.unwrap() - 9 * 60_000;
            }
            apply(s, computer, Update::All(vec![ordinary]));
            s.panes.ask_dialog.vault_wire = Some(Rc::new(move |op, _| {
                send.borrow_mut().push(op);
                tokio::sync::oneshot::channel().1
            }));
        });
        open_in_dialog(&mut rt, &id);
        if computer.is_some() {
            assert!(top_of(&rt, alfonso_core::panes::approval_key::SET_UP_APPROVALS).is_some());
        }
        if is_vault {
            until(&mut rt, "the vault home", |rt| {
                opened(rt).vault_home.authority().confirms()
            });
        }
        assert!(rect_of(&rt, "option-1").is_some());

        let _ = gate_log();
        rt.update(|s, tx| {
            // Handle presses queued for the old specialised sheet before it
            // redraws for the new record, then offer the same presses to the
            // unchanged ordinary card to check that the same presses still work.
            let original = s
                .data
                .approvals
                .cards
                .insert(id.clone(), grant.clone())
                .unwrap();
            send::option_pressed(s, 0, Press::Direct, tx);
            send::option_pressed(s, 0, Press::Direct, tx);
            let Some(Dialog::Ask(opened)) = &*s.windows.first().dialog else {
                panic!("a conflicting marker closed the review")
            };
            assert!(opened.armed.is_none(), "a competing route armed an option");
            assert!(!opened.exchange.sending);
            assert_eq!(gate_log(), (vec![], vec![]));
            assert!(s.data.approval_keys.test_take_action().is_none());
            assert!(approval_wire.borrow().is_empty() && vault_ops.borrow().is_empty());

            s.data.approvals.cards.insert(id.clone(), original);
            send::option_pressed(s, 0, Press::Direct, tx);
            if computer.is_some() || is_vault {
                send::option_pressed(s, 0, Press::Direct, tx);
            }
            if computer.is_some() {
                assert!(
                    s.data.approval_keys.test_take_action().is_some(),
                    "ordinary setup must reach the registration handler"
                );
            }
        });
        if is_vault {
            until(&mut rt, "the ordinary vault send", |_| {
                !vault_ops.borrow().is_empty()
            });
            assert_eq!(
                &*vault_ops.borrow(),
                &[alfonso_core::wire::Op::VaultAccessApprove]
            );
        } else if computer.is_none() {
            assert_eq!(
                approval_wire.borrow().len(),
                1,
                "ordinary command must send"
            );
        }
        assert!(
            !gate_log().1.is_empty(),
            "the ordinary press must pass the gate"
        );
    }
}

#[test]
fn the_local_review_wins_in_both_arrival_orders_and_outlasts_a_lost_link() {
    for local_first in [true, false] {
        let (mut rt, id, _) = window(ApprovalScene::Ordinary, true);
        let ordinary = rt.state.data.approvals.cards[&id].clone();
        let grant = grant_for(&ordinary);
        rt.update(|s, _| {
            s.data.scene_paired(PAIRED);
            apply(s, None, Update::Removed(id.clone()));
            let local = (None, Update::All(vec![grant.clone()]));
            let paired = (Some(PAIRED), Update::Changed(Box::new(ordinary)));
            let order = if local_first {
                [local, paired]
            } else {
                [paired, local]
            };
            for (computer, update) in order {
                apply(s, computer, update);
            }
        });
        open_in_dialog(&mut rt, &id);
        assert_review(&rt, &grant, None);
        rt.update(|s, _| apply(s, Some(PAIRED), Update::Removed(id.clone())));
        assert_review(&rt, &grant, None);
        rt.update(|s, _| {
            let mut neighbour = grant.clone();
            neighbour.id = "another-review-on-the-paired-link".to_owned();
            let id = neighbour.id.clone();
            apply(s, Some(PAIRED), Update::All(vec![neighbour]));
            assert_eq!(s.data.approvals.computer_of(&id), Some(PAIRED));
            assert!(s.data.approvals.keep_computers(|_| false));
            assert!(!s.data.approvals.cards.contains_key(&id));
            s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        });
        assert_review(&rt, &grant, None);
    }
}
