//! Window tests with Cingulate replaced by a wire that records the bytes
//! and either answers the send or waits for the test to land its reply.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use alfonso_core::gate::{Gate, Operation};
use alfonso_core::model::Source;
use alfonso_core::wire::consent::{AnswerDelivery, AnswerRequest, Answered};
use rune::Runtime;
use serde_json::Value;

use super::*;

mod access;
mod calm_cards;
mod connect;
mod descriptions;
#[cfg(target_os = "linux")]
mod feedback;
mod folders;
mod grant_routes;
mod media;
mod media_terms;
mod permission;
mod presentation;
mod program_input;
mod recovery_transfer;
pub(in crate::panes::ask_dialog) mod return_keys;
mod settings_here;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::source::ApprovalReply;
use crate::{ApprovalScene, approval_sample};

type Wire = Rc<RefCell<Vec<Arc<AnswerRequest>>>>;

fn window(which: ApprovalScene, live: bool) -> (Runtime<App>, String, Wire) {
    window_at(which, live, vault_access_scenes::CONFIRMED_HOME)
}

/// The window with the vault's answer about its home: a vault card is
/// allowed only on the vault's own computer in confirm mode.
fn window_at(
    which: ApprovalScene,
    live: bool,
    home: &'static [u8],
) -> (Runtime<App>, String, Wire) {
    let mut rt = window_of((1728., 1080.));
    let wire = Wire::default();
    let read = wire.clone();
    rt.update(move |s, _| {
        approval_sample(s, which);
        if live {
            s.model.source = Source::Live;
        }
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            read.borrow_mut().push(request.clone());
            None
        }));
        s.panes.ask_dialog.vault_home_read = Some(Box::new(move |serial| {
            Some(crate::source::VaultHomeReply {
                serial,
                home: alfonso_core::wire::vault_cards::home::decode(home),
            })
        }));
    });
    settle(&mut rt, 3);
    let id = rt.state.data.approvals.cards.keys().next().unwrap().clone();
    (rt, id, wire)
}

fn opened(rt: &Runtime<App>) -> &Opened {
    let Some(Dialog::Ask(opened)) = &*rt.state.windows.first().dialog else {
        panic!("approval dialog not open")
    };
    opened
}

fn open_in_dialog(rt: &mut Runtime<App>, id: &str) {
    let id = id.to_string();
    rt.update(move |s, _| {
        assert!(open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id
        ))
    });
    settle(rt, 3);
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn number(rt: &mut Runtime<App>, digit: &str) {
    press(rt, Key::Text(digit.into()));
}

fn hit(rt: &mut Runtime<App>, key: &str, dx: f32) {
    let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("{key} not drawn"));
    click(rt, [x + dx, y, w, h]);
    settle(rt, 2);
}

fn reply(rt: &mut Runtime<App>, wire: &Wire, result: Result<Answered, String>) {
    let request = wire.borrow().last().unwrap().clone();
    rt.update(move |s, _| {
        s.data.approval_replies.push(ApprovalReply {
            request,
            result: result.map_or_else(AnswerDelivery::NotTaken, AnswerDelivery::Settled),
        })
    });
    settle(rt, 2);
}

fn sent(wire: &Wire) -> Value {
    serde_json::from_slice(wire.borrow().last().unwrap().body()).unwrap()
}

fn pass_ready_time(rt: &mut Runtime<App>) {
    for _ in 0..(answer::ARMED_FOR.as_secs() * 20 + 4) {
        rt.frame(0.05);
    }
}

#[test]
fn an_approval_opens_from_the_list_by_click_or_return_and_from_commands() {
    let (mut rt, id, _) = window(ApprovalScene::Ordinary, false);
    let card = format!("approval-ask-{id}");
    let q = rt
        .state
        .model
        .asks
        .iter()
        .find(|q| q.id == id)
        .unwrap()
        .clone();
    let check = |rt: &Runtime<App>| {
        assert_eq!(opened(rt).id, id);
        assert!(rect_of(rt, "approval-dialog").is_some());
        assert!(rect_of(rt, "approval-title").is_none());
        assert!(top_of(rt, &q.q).is_some());
        assert!(rect_of(rt, "approval-deadline").is_some());
        for (i, (label, _)) in approval::facts(&q).iter().enumerate() {
            let fact = rect_of(rt, &format!("ask-fact-{i}"));
            assert!(fact.is_some(), "{label} stands in sight");
        }
        assert!(top_of(rt, "Use Editor for 30 minutes").is_some());
        assert!(top_of(rt, "Don't allow").is_some());
    };
    hit(&mut rt, crate::approvals_panel::TRIGGER, 0.);
    hit(&mut rt, &card, 0.);
    check(&rt);
    press(&mut rt, Key::Escape);
    rt.key(KeyEvent {
        key: Key::Command('P'),
        mods: Mods {
            cmd: true,
            shift: true,
            ..Mods::default()
        },
    });
    settle(&mut rt, 2);
    press(&mut rt, Key::Enter);
    check(&rt);
    press(&mut rt, Key::Escape);
    press(&mut rt, Key::Command('k'));
    press(&mut rt, Key::Text("Approvals".into()));
    press(&mut rt, Key::Enter);
    press(&mut rt, Key::Enter);
    check(&rt);
}

#[test]
fn one_press_readies_an_approval_and_the_second_sends_its_card_round_and_choice() {
    let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
    open_in_dialog(&mut rt, &id);
    hit(&mut rt, "option-1", 0.);
    assert!(wire.borrow().is_empty(), "the first press sent an answer");
    assert!(rect_of(&rt, "option-1-tag").is_some());
    assert!(top_of(&rt, "Press again to allow").is_some());
    hit(&mut rt, "option-1", 14.);
    assert_eq!(wire.borrow().len(), 1);
    assert_eq!(sent(&wire)["params"]["elicitationId"], id.as_str());
    assert_eq!(sent(&wire)["params"]["expectedRound"], 4);
    assert_eq!(sent(&wire)["params"]["choiceId"], "allow_30m");
    assert_eq!(
        approval::operation(&id, "Use Editor for 30 minutes"),
        Operation {
            kind: "ask.answer",
            target: id.clone(),
            choice: "Use Editor for 30 minutes".into(),
        }
    );
    assert!(top_of(&rt, rules::SENDING_ANSWER).is_none());
    rt.update(|s, _| crate::test_support::gate_later(s, 0.6));
    crate::screen_tests::let_pass(&mut rt, 0.6);
    assert!(top_of(&rt, rules::SENDING_ANSWER).is_some());
    reply(&mut rt, &wire, Ok(Answered::Taken));
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "a taken answer did not close the card"
    );
    assert!(!rt.state.model.asks.iter().any(|ask| ask.id == id));
    assert!(!rt.state.data.approvals.cards.contains_key(&id));
}

/// The browser's card names a site and what full access covers, in lines as
/// wide as the card. The words asking for the second press once took room
/// beside them, so the row under the finger grew and those below moved.
#[test]
fn readying_an_answer_moves_and_rewraps_nothing_on_the_card() {
    let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
    let card = id.clone();
    rt.update(move |s, _| {
        let card = s.data.approvals.cards.get_mut(&card).unwrap();
        for option in &mut card.options {
            option.label = "Always allow on example.com and its subdomains, here only".into();
            option.detail = Some(
                "Full site access: Read, click, fill in forms and make lasting changes. \
                 This includes saving, sending, posting and submitting sign-in forms, \
                 payment forms and forms the browser can't fully check."
                    .into(),
            );
        }
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    settle(&mut rt, 3);
    open_in_dialog(&mut rt, &id);
    // A dangerous answer stands folded away.
    let drawn: Vec<usize> = (0..opened(&rt).taken.options.len())
        .filter(|at| rect_of(&rt, &send::option_key(*at)).is_some())
        .collect();
    assert!(drawn.len() > 1, "{drawn:?}");
    let places = |rt: &Runtime<App>| {
        let mut keys = vec!["approval-dialog".to_owned()];
        for at in &drawn {
            keys.push(send::option_key(*at));
            keys.push(format!("ask-option-{at}-label"));
            keys.push(format!("ask-option-{at}-detail"));
        }
        keys.iter()
            .map(|key| rect_of(rt, key).unwrap_or_else(|| panic!("{key} is not drawn")))
            .collect::<Vec<_>>()
    };
    let at_rest = places(&rt);
    for at in &drawn {
        let digit = approval::place_of(&opened(&rt).taken, *at) + 1;
        number(&mut rt, &digit.to_string());
        settle(&mut rt, 3);
        assert!(rect_of(&rt, &format!("{}-tag", send::option_key(*at))).is_some());
        assert_eq!(places(&rt), at_rest, "readying answer {digit}");
    }
    assert!(wire.borrow().is_empty());
}

#[test]
fn waiting_controls_in_place_approval_answers() {
    use crate::test_support::waiting;

    const KEY: &str = "option-1";
    let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
    open_in_dialog(&mut rt, &id);
    hit(&mut rt, KEY, 0.);
    crate::screen_tests::let_pass(&mut rt, 0.5);
    rt.update(|_, tx| crate::ui::focus(tx, KEY));
    settle(&mut rt, 2);
    let report = waiting::observe(
        &mut rt,
        KEY,
        |_| !wire.borrow().is_empty(),
        |rt| {
            let request = wire.borrow().last().unwrap().clone();
            rt.update(move |s, _| {
                s.data.approval_replies.push(ApprovalReply {
                    request,
                    result: AnswerDelivery::Settled(Answered::Taken),
                })
            });
        },
        |rt| rt.state.windows.first().dialog.is_none(),
    );
    assert!(
        report.while_waiting().is_empty(),
        "{:#?}",
        report.while_waiting()
    );
    assert_eq!(report.focus_problem(), None);
    assert!(
        report
            .after_reply()
            .iter()
            .any(|change| change.contains("/option-1: vanished"))
    );
}

#[test]
fn folded_dangerous_choices_cannot_answer_and_folding_takes_back_the_first_press() {
    let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
    open_in_dialog(&mut rt, &id);
    assert!(rect_of(&rt, "option-2").is_none());
    hit(&mut rt, "danger-zone", 0.);
    let rect = rect_of(&rt, "option-2").expect("the row unfolds the dangerous choice");
    hit(&mut rt, "option-2", 0.);
    assert!(rect_of(&rt, "option-2-tag").is_some());
    number(&mut rt, "z");
    assert!(rect_of(&rt, "option-2").is_none());
    // It stands last on the card, so its number is the last one, although
    // the request lists it before the decline.
    number(&mut rt, "3");
    number(&mut rt, "3");
    assert!(
        opened(&rt).armed.is_none(),
        "the folded number key readied the choice"
    );
    assert!(wire.borrow().is_empty(), "a folded choice answered");
    number(&mut rt, "z");
    assert!(rect_of(&rt, "option-2").is_some());
    assert!(
        rect_of(&rt, "option-2-tag").is_none(),
        "unfolding restored the first press"
    );
    number(&mut rt, "3");
    assert!(rect_of(&rt, "option-2-tag").is_some(), "its own number");
    assert!(wire.borrow().is_empty());
    hit(&mut rt, "danger-zone", 0.);
    assert!(rect_of(&rt, "option-2").is_none());
    assert!(opened(&rt).armed.is_none());
    // The sheet now keeps its top while it shrinks. The removed row's old
    // spot can be on the backdrop, whose click may close the dialog.
    click(&mut rt, rect);
    assert!(wire.borrow().is_empty(), "the removed row answered");
}

#[test]
fn approval_double_clicks_and_key_repeats_do_not_answer_and_readying_expires() {
    let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
    open_in_dialog(&mut rt, &id);
    hit(&mut rt, "option-1", 0.);
    hit(&mut rt, "option-1", 0.);
    assert!(wire.borrow().is_empty(), "a double click answered");
    assert!(rect_of(&rt, "option-1-tag").is_some());
    rt.repeat_key(KeyEvent {
        key: Key::Text("1".into()),
        mods: Mods::default(),
    });
    settle(&mut rt, 2);
    assert!(wire.borrow().is_empty(), "a held key's repeat answered");
    pass_ready_time(&mut rt);
    assert!(rect_of(&rt, "option-1-tag").is_none());
    number(&mut rt, "1");
    assert!(
        wire.borrow().is_empty(),
        "a press outside the readying time answered"
    );
    assert!(rect_of(&rt, "option-1-tag").is_some());
    number(&mut rt, "1");
    assert_eq!(wire.borrow().len(), 1);
}

/// What comes back for a card's answer reaches the card also while another
/// dialog covers it, and the card doesn't wait for it after.
#[test]
fn an_answer_that_came_back_under_another_dialog_ends_the_cards_wait() {
    let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
    open_in_dialog(&mut rt, &id);
    number(&mut rt, "1");
    number(&mut rt, "1");
    assert_eq!(wire.borrow().len(), 1);
    assert!(opened(&rt).approval_sending.is_some());
    rt.update(|s, _| {
        let cover = Dialog::SettingsProtection("cover".into());
        s.cover_with_reader(s.windows.first_id(), cover, None);
    });
    reply(&mut rt, &wire, Err("The answer timed out.".into()));
    rt.update(|s, _| s.close_dialog(s.windows.first_id()));
    settle(&mut rt, 3);
    assert_eq!(opened(&rt).id, id);
    assert!(opened(&rt).approval_sending.is_none(), "it waits for good");
    assert!(top_of(&rt, approval::sheet::NOT_ANSWERED).is_some());
}

#[test]
fn a_lost_approval_answer_is_shown_and_only_two_fresh_presses_resend_its_bytes() {
    let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
    open_in_dialog(&mut rt, &id);
    number(&mut rt, "1");
    number(&mut rt, "1");
    let lost = "The answer timed out.";
    reply(&mut rt, &wire, Err(lost.into()));
    assert!(top_of(&rt, approval::sheet::NOT_ANSWERED).is_some());
    assert!(
        top_of(&rt, lost).is_none(),
        "the connection's error must not reach the dialog"
    );
    assert!(opened(&rt).armed.is_none());
    pass_ready_time(&mut rt);
    assert_eq!(wire.borrow().len(), 1, "time passing sent the answer again");
    number(&mut rt, "1");
    assert_eq!(
        wire.borrow().len(),
        1,
        "one press after a loss sent the answer again"
    );
    assert!(rect_of(&rt, "option-1-tag").is_some());
    // The decline is the request's third choice and stands second on the card.
    number(&mut rt, "2");
    assert!(rect_of(&rt, "option-1-tag").is_none());
    assert!(rect_of(&rt, "option-3-tag").is_some());
    number(&mut rt, "1");
    assert_eq!(wire.borrow().len(), 1);
    number(&mut rt, "1");
    let sent = wire.borrow();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].body(), sent[1].body());
    assert!(Arc::ptr_eq(&sent[0], &sent[1]), "the request was rebuilt");
}

#[test]
fn expired_and_elsewhere_answered_approvals_keep_the_explanation_and_no_active_choices() {
    for why in [
        "This approval expired before the answer.",
        "This approval was already answered with another choice.",
    ] {
        let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
        open_in_dialog(&mut rt, &id);
        number(&mut rt, "1");
        number(&mut rt, "1");
        reply(&mut rt, &wire, Ok(Answered::Closed(why.into())));
        assert_eq!(opened(&rt).id, id);
        assert!(top_of(&rt, why).is_some());
        assert!(!rt.state.model.asks.iter().any(|ask| ask.id == id));
        assert!(
            rect_of(&rt, "option-1").is_some(),
            "the card should remain readable"
        );
        hit(&mut rt, "option-1", 0.);
        number(&mut rt, "1");
        number(&mut rt, "1");
        assert_eq!(wire.borrow().len(), 1);
        assert!(opened(&rt).armed.is_none());
    }
}

#[test]
fn a_changed_approval_shows_the_new_card_and_its_round_needs_two_new_presses() {
    let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
    open_in_dialog(&mut rt, &id);
    number(&mut rt, "1");
    number(&mut rt, "1");
    reply(&mut rt, &wire, Err("The answer timed out.".into()));
    number(&mut rt, "1");
    let changed = "May the new preview proceed?";
    let key = id.clone();
    rt.update(move |s, _| {
        let card = s.data.approvals.cards.get_mut(&key).unwrap();
        card.round += 1;
        card.prompt = changed.into();
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, changed).is_some());
    assert!(opened(&rt).armed.is_none());
    number(&mut rt, "1");
    assert_eq!(wire.borrow().len(), 1);
    number(&mut rt, "1");
    assert_eq!(wire.borrow().len(), 2);
    assert_eq!(sent(&wire)["params"]["expectedRound"], 5);
}

mod grants;
mod kinds;
mod sheet;
mod width;

#[test]
fn declining_either_protected_card_sends_only_an_ordinary_answer() {
    for which in [ApprovalScene::Typed, ApprovalScene::Vault] {
        let (mut rt, id, wire) = window(which, true);
        open_in_dialog(&mut rt, &id);
        let q = opened(&rt).taken.clone();
        if let ApprovalScene::Typed = which {
            assert_eq!(q.q, rt.state.data.approvals.cards[&id].title);
            assert!(top_of(&rt, &q.q).is_some(), "the title must be the caption");
            assert!(rect_of(&rt, "approval-title").is_some());
            // The field now opens focused; leave it before using digit shortcuts.
            press(&mut rt, Key::Tab);
        } else {
            assert!(rect_of(&rt, "vault-secret-0").is_some());
        }
        let decline = q.options.iter().position(|option| !option.grant).unwrap();
        number(&mut rt, &rules::option_number(decline));
        number(&mut rt, &rules::option_number(decline));
        let body = sent(&wire);
        assert_eq!(
            body["params"]["choiceId"],
            q.options[decline].id.as_deref().unwrap()
        );
        assert!(body["params"].get("inputs").is_none());
        assert!(body["params"].get("envelope_b64url").is_none());
    }
}

#[test]
fn a_script_driving_the_window_cannot_answer_an_approval() {
    let (mut rt, id, wire) = window(ApprovalScene::Ordinary, true);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    open_in_dialog(&mut rt, &id);
    hit(&mut rt, "option-1", 0.);
    hit(&mut rt, "option-1", 12.);
    number(&mut rt, "3");
    number(&mut rt, "3");
    assert!(
        wire.borrow().is_empty(),
        "a script sent the person's decision"
    );
    assert_eq!(opened(&rt).id, id);
}

#[test]
fn recorded_approvals_fill_fleet_but_cannot_be_answered() {
    let mut rt = window_of((1728., 1080.));
    let wire = Wire::default();
    let read = wire.clone();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures/basal-flow-install-cards-served-v1.2/desktop-list-pending.json");
        s.hold_recorded_approvals(&path).unwrap();
        s.show_page("Fleet");
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            read.borrow_mut().push(request.clone());
            None
        }));
    });
    settle(&mut rt, 3);
    assert!(rt.state.data.approvals.read);
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| {
                !e.exiting
                    && e.key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("needs-card-"))
            })
            .count(),
        0,
        "Fleet's Asks pane must not show recorded approval cards"
    );

    open_in_dialog(&mut rt, "el_3");
    assert_eq!(opened(&rt).id, "el_3");
    for key in ["vault-item-0", "vault-item-1"] {
        assert!(rect_of(&rt, key).is_some(), "vault item {key} not drawn");
    }
    press(&mut rt, Key::Escape);

    // Mark the model live so the sample's own no-send rule cannot hide a
    // failure of the recorded window's input gate.
    rt.update(|s, _| s.model.source = Source::Live);
    open_in_dialog(&mut rt, "el_1");
    hit(&mut rt, "option-1", 0.);
    hit(&mut rt, "option-1", 12.);
    assert!(wire.borrow().is_empty(), "the recording sent an answer");
    assert!(rt.state.windows.first().gate.looks_only());
}

#[test]
fn the_design_sample_takes_an_approval_off_its_list_without_a_send() {
    let (mut rt, id, wire) = window(ApprovalScene::Ordinary, false);
    open_in_dialog(&mut rt, &id);
    number(&mut rt, "1");
    number(&mut rt, "1");
    assert!(wire.borrow().is_empty());
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(!rt.state.model.asks.iter().any(|ask| ask.id == id));
}
