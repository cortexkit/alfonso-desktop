use super::*;

mod under_way;

use std::collections::VecDeque;
use std::path::PathBuf;

use alfonso_core::wire::Op;
use alfonso_core::wire::consent::{self, Input};
use alfonso_core::wire::vault_answer::Stopped;
use alfonso_core::wire::vault_approval::test_envelope;
use serde_json::json;
use subc_client_rs::CallError;
use tokio::sync::oneshot;

use crate::panes::ask_dialog::approval_view::{CARD, SECRET_FIELD, VAULT_RETRY};

fn grant_index(rt: &Runtime<App>) -> usize {
    opened(rt)
        .taken
        .options
        .iter()
        .position(|option| option.grant)
        .unwrap()
}

fn decline_index(rt: &Runtime<App>) -> usize {
    opened(rt)
        .taken
        .options
        .iter()
        .position(|option| !option.grant)
        .unwrap()
}

/// Scrolls the card to its end, which has to have been in sight before a
/// press allows anything. With Windows' typeface some cards are longer than the
/// dialog.
fn read_on(rt: &mut Runtime<App>) {
    let [x, y, w, h] = rect_of(rt, CARD).expect("the card's body is drawn");
    rt.wheel(x + w / 2., y + h / 2., -10_000.);
    settle(rt, 3);
}

fn grant(rt: &mut Runtime<App>) {
    let digit = rules::option_number(grant_index(rt));
    number(rt, &digit);
    number(rt, &digit);
}

fn type_secret(rt: &mut Runtime<App>, text: &str) {
    hit(rt, SECRET_FIELD, 0.);
    press(rt, Key::Text(text.into()));
    assert!(
        opened(rt)
            .secret
            .as_ref()
            .is_some_and(|field| field.text == text),
        "the field did not take typing"
    );
}

fn field_empty(rt: &Runtime<App>) -> bool {
    opened(rt)
        .secret
        .as_ref()
        .is_some_and(|field| field.text.is_empty())
}

fn say_again(rt: &mut Runtime<App>) {
    rt.update(|_, tx| tx.focus(SURFACE, true));
    settle(rt, 2);
}

#[test]
fn typing_an_approval_secret_never_exposes_its_value_to_the_tree_or_selection() {
    let (mut rt, id, _) = window(ApprovalScene::Typed, true);
    open_in_dialog(&mut rt, &id);
    let word = "frundlebip";
    type_secret(&mut rt, word);
    press(&mut rt, Key::Command('a'));
    press(&mut rt, Key::Command('c'));
    let elements = rt.elements();
    let field = elements
        .iter()
        .find(|e| e.key.as_deref() == Some(SECRET_FIELD))
        .unwrap();
    assert!(rt.element_is_secure(&field.path));
    // Rune omits even the name of a secure field from the inspector. A
    // screen reader must still get the name on the field that has focus.
    assert!(field.label.is_none());
    assert!(field.focused);
    let tree = rt.accessibility_tree();
    let (_, focused) = tree
        .nodes
        .iter()
        .find(|(id, _)| *id == tree.focus)
        .expect("the approval field has accessibility focus");
    assert_eq!(focused.label(), Some("Sudo password"));
    assert!(field.text.is_none() && field.selected.is_none());
    assert!(
        rt.selected_text().is_none(),
        "the masked field returned a selection"
    );
    assert!(
        !format!("{elements:?}").contains(word),
        "the element dump held typed text"
    );
    assert!(
        !format!("{:?}", opened(&rt).secret).contains(word),
        "the editor dump held typed text"
    );
    let spoken = rt.accessibility_json().to_string();
    assert!(spoken.contains("Sudo password"));
    assert!(!spoken.contains(word), "accessibility held typed text");
}

#[test]
fn two_deliberate_allow_presses_send_one_sealed_answer_and_wipe_the_field() {
    let (mut rt, id, wire) = window(ApprovalScene::Typed, true);
    open_in_dialog(&mut rt, &id);
    let word = "darsklem";
    type_secret(&mut rt, word);
    let at = grant_index(&rt);
    let key = send::option_key(at);
    let option = opened(&rt).taken.options[at].clone();
    hit(&mut rt, &key, 0.);
    assert!(wire.borrow().is_empty(), "the first click sent an answer");
    hit(&mut rt, &key, 0.);
    assert!(wire.borrow().is_empty(), "the double click sent an answer");
    hit(&mut rt, &key, 14.);
    assert_eq!(wire.borrow().len(), 1);
    assert_eq!(
        rt.state.panes.ask_dialog.last_answer_operation,
        Some(approval::operation(&id, &option.label))
    );
    assert!(
        !wire.borrow()[0]
            .body()
            .windows(word.len())
            .any(|bytes| bytes == word.as_bytes()),
        "the answer contained unsealed text"
    );
    assert_eq!(sent(&wire)["params"]["inputs"][0]["id"], "password");
    assert!(
        sent(&wire)["params"]["inputs"][0]["ciphertext"]
            .as_str()
            .is_some_and(|c| !c.is_empty())
    );
    assert!(field_empty(&rt), "the field was not cleared after sealing");
}

struct Config(PathBuf);

impl Config {
    fn new() -> Self {
        let dir =
            std::env::temp_dir().join(format!("alfonso-approval-drafts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_typed_secret_is_not_saved_in_drafts_and_reopens_empty() {
    let config = Config::new();
    let (mut rt, id, _) = window(ApprovalScene::Typed, true);
    let file = config.0.clone();
    rt.update(move |s, _| {
        *s.drafts = DraftsFile::open(Some(&file));
        s.drafts
            .set_text("ordinary-draft", "A test of the drafts timer".into());
    });
    open_in_dialog(&mut rt, &id);
    let word = "cranswickle";
    type_secret(&mut rt, word);
    settle(&mut rt, 90);
    let saved = std::fs::read_to_string(config.0.join("drafts.json")).unwrap();
    assert!(
        saved.contains("A test of the drafts timer"),
        "no ordinary draft was saved"
    );
    assert!(
        !saved.contains(word),
        "a typed secret reached the drafts file"
    );
    rt.update(|s, _| s.close_dialog(crate::state::FIRST));
    settle(&mut rt, 2);
    open_in_dialog(&mut rt, &id);
    assert!(field_empty(&rt), "the reopened field still held text");
}

#[test]
fn retrying_a_typed_text_answer_reuses_bytes_and_leaves_the_new_text_alone() {
    let (mut rt, id, wire) = window(ApprovalScene::Typed, true);
    open_in_dialog(&mut rt, &id);
    type_secret(&mut rt, "sprobbant");
    say_again(&mut rt);
    let digit = rules::option_number(grant_index(&rt));
    number(&mut rt, &digit);
    assert!(
        wire.borrow().is_empty(),
        "the first number key sent the answer"
    );
    number(&mut rt, &digit);
    assert_eq!(wire.borrow().len(), 1);
    reply(&mut rt, &wire, Err("The reply was lost".into()));
    let later = "belperwick";
    type_secret(&mut rt, later);
    say_again(&mut rt);
    grant(&mut rt);
    let requests = wire.borrow();
    assert_eq!(requests.len(), 2);
    assert!(
        requests[0].body() == requests[1].body(),
        "the retry sent different bytes"
    );
    assert!(
        opened(&rt)
            .secret
            .as_ref()
            .is_some_and(|edit| edit.text == later),
        "retry touched the field"
    );
}

#[test]
fn a_new_round_starts_with_an_empty_secret_field_and_removal_drops_it() {
    let (mut rt, id, _) = window(ApprovalScene::Typed, true);
    open_in_dialog(&mut rt, &id);
    type_secret(&mut rt, "jantisplem");
    let changed = id.clone();
    rt.update(move |s, _| {
        s.data.approvals.cards.get_mut(&changed).unwrap().round += 1;
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    settle(&mut rt, 2);
    assert!(field_empty(&rt));
    type_secret(&mut rt, "froypleas");
    rt.update(move |s, _| {
        s.data.approvals.apply(consent::Update::Removed(id));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    settle(&mut rt, 2);
    assert!(opened(&rt).secret.is_none());
}

#[test]
fn empty_long_and_unknown_typed_text_show_core_words_without_a_send() {
    let (mut rt, id, wire) = window(ApprovalScene::Typed, true);
    open_in_dialog(&mut rt, &id);
    hit(&mut rt, SECRET_FIELD, 0.);
    press(&mut rt, Key::Enter);
    assert!(wire.borrow().is_empty());
    assert!(top_of(&rt, "Enter the requested text.").is_some());
    type_secret(&mut rt, &"r".repeat(65));
    press(&mut rt, Key::Enter);
    assert!(wire.borrow().is_empty());
    assert!(top_of(&rt, "The text is too long for this approval.").is_some());
    let key = id.clone();
    rt.update(move |s, _| {
        s.close_dialog(crate::state::FIRST);
        s.data.approvals.cards.get_mut(&key).unwrap().inputs = vec![Input::Unsupported];
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    open_in_dialog(&mut rt, &id);
    assert!(rect_of(&rt, SECRET_FIELD).is_none());
    grant(&mut rt);
    assert!(wire.borrow().is_empty());
    assert!(top_of(&rt, approval::UNSUPPORTED).is_some());
}

#[test]
fn one_fresh_return_in_the_secret_field_needs_a_settled_active_window() {
    let (mut rt, id, wire) = window(ApprovalScene::Typed, true);
    open_in_dialog(&mut rt, &id);
    type_secret(&mut rt, "lurnifex");
    let option = opened(&rt).taken.options[grant_index(&rt)].label.clone();
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::default());
    press(&mut rt, Key::Enter);
    assert!(
        wire.borrow().is_empty(),
        "an inactive window sent an answer"
    );
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    press(&mut rt, Key::Enter);
    assert!(
        wire.borrow().is_empty(),
        "an unsettled window sent an answer"
    );
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    rt.repeat_key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut rt, 2);
    assert!(wire.borrow().is_empty(), "a held Return sent an answer");
    press(&mut rt, Key::Enter);
    assert_eq!(wire.borrow().len(), 1, "one fresh Return did not send");
    assert_eq!(
        rt.state.panes.ask_dialog.last_answer_operation,
        Some(approval::operation(&id, &option))
    );
    assert!(field_empty(&rt));
}

type VaultResult = Result<Vec<u8>, CallError>;

#[derive(Default)]
struct VaultCalls {
    sent: Vec<(Op, Vec<u8>)>,
    awaiting: VecDeque<oneshot::Sender<VaultResult>>,
}

type VaultLog = Rc<RefCell<VaultCalls>>;

fn vault_wire(rt: &mut Runtime<App>) -> VaultLog {
    let log = VaultLog::default();
    let ear = log.clone();
    rt.update(move |s, _| {
        s.panes.ask_dialog.vault_wire = Some(Rc::new(move |op, bytes| {
            let (send, receive) = oneshot::channel();
            let mut calls = ear.borrow_mut();
            calls.sent.push((op, bytes));
            calls.awaiting.push_back(send);
            receive
        }));
    });
    log
}

fn vault_reply(rt: &mut Runtime<App>, log: &VaultLog, reply: VaultResult) {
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

fn grant_reply(id: &str) -> VaultResult {
    Ok(
        serde_json::to_vec(&json!({"results": [{"request_id": id, "outcome": "granted"}]}))
            .unwrap(),
    )
}

fn lost() -> VaultResult {
    Err(CallError::OutcomeUnknown("the reply was lost".into()))
}

fn vault_ops(log: &VaultLog) -> Vec<Op> {
    log.borrow().sent.iter().map(|(op, _)| *op).collect()
}

fn first_request(rt: &Runtime<App>) -> String {
    opened(rt).taken.vault.as_ref().unwrap().items[0]
        .request_id
        .clone()
}

fn expire_request(rt: &mut Runtime<App>, index: usize) {
    let id = opened(rt).id.clone();
    // These recorded requests share a deadline. Put one view deadline at
    // the current model time without touching the request's signed bytes.
    rt.update(move |s, _| {
        let now = s.model.now;
        let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog else {
            panic!("not open")
        };
        opened.taken.vault.as_mut().unwrap().items[index].expires_at = now;
        s.model
            .asks
            .iter_mut()
            .find(|ask| ask.id == id)
            .unwrap()
            .vault
            .as_mut()
            .unwrap()
            .items[index]
            .expires_at = now;
    });
    settle(rt, 2);
}

#[test]
fn an_expired_vault_switch_cannot_be_turned_on_and_a_fresh_grant_omits_it() {
    let (mut rt, id, _) = window(ApprovalScene::VaultBatch, true);
    let log = vault_wire(&mut rt);
    open_in_dialog(&mut rt, &id);
    let live = first_request(&rt);
    expire_request(&mut rt, 1);
    assert!(top_of(&rt, "Expired.").is_some());
    hit(&mut rt, "vault-include-1", 0.);
    rt.update(|_, tx| tx.focus(SURFACE, true));
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(opened(&rt).vault.included, std::slice::from_ref(&live));
    grant(&mut rt);
    let raw: Value = serde_json::from_slice(&log.borrow().sent[0].1).unwrap();
    let envelope = test_envelope(raw["params"]["envelope_b64url"].as_str().unwrap());
    let items = envelope["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["request_id"], live);
}

#[test]
fn when_every_vault_request_is_expired_no_grant_row_or_key_is_offered() {
    let (mut rt, id, _) = window(ApprovalScene::VaultBatch, true);
    let log = vault_wire(&mut rt);
    open_in_dialog(&mut rt, &id);
    expire_request(&mut rt, 0);
    expire_request(&mut rt, 1);
    assert!(rect_of(&rt, &send::option_key(grant_index(&rt))).is_none());
    assert!(rect_of(&rt, &send::option_key(decline_index(&rt))).is_some());
    grant(&mut rt);
    assert!(opened(&rt).armed.is_none());
    assert!(vault_ops(&log).is_empty());
}

#[test]
fn a_kept_vault_retry_is_byte_identical_after_the_request_expires() {
    let (mut rt, id, _) = window(ApprovalScene::Vault, true);
    let log = vault_wire(&mut rt);
    open_in_dialog(&mut rt, &id);
    grant(&mut rt);
    vault_reply(&mut rt, &log, lost());
    expire_request(&mut rt, 0);
    hit(&mut rt, VAULT_RETRY, 0.);
    let sent = &log.borrow().sent;
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].1, sent[1].1);
}

/// On the vault's home in confirm mode the computer's own check stands in
/// for a second press: one press sends the vault's grant, and then
/// Cingulate's answer, which names the choice alone.
#[test]
fn vault_allow_sends_the_clicked_duration_and_switches_then_the_choice_alone() {
    let (mut rt, id, ordinary) = window(ApprovalScene::VaultBatch, true);
    let log = vault_wire(&mut rt);
    open_in_dialog(&mut rt, &id);
    let request = first_request(&rt);
    hit(&mut rt, "vault-include-1", 0.);
    assert_eq!(opened(&rt).vault.included, std::slice::from_ref(&request));
    hit(&mut rt, "vault-duration-For an hour", 0.);
    let at = grant_index(&rt);
    let option = &opened(&rt).taken.options[at];
    let operation = approval::operation(&id, &option.label);
    hit(&mut rt, &send::option_key(at), 0.);
    assert_eq!(
        rt.state.panes.ask_dialog.last_answer_operation,
        Some(operation)
    );
    assert_eq!(vault_ops(&log), [Op::VaultSecretApprove]);
    vault_reply(&mut rt, &log, grant_reply(&request));
    assert_eq!(vault_ops(&log), [Op::VaultSecretApprove, Op::ConsentAnswer]);
    {
        let log = log.borrow();
        let params =
            |i: usize| serde_json::from_slice::<Value>(&log.sent[i].1).unwrap()["params"].clone();
        let (vault, answer) = (params(0), params(1));
        assert_eq!(vault["card_ref"], id);
        assert_eq!(
            answer,
            json!({"choiceId": "allow", "clientFeatures": ["secret-use-approval"], "elicitationId": id})
        );
        let envelope = test_envelope(vault["envelope_b64url"].as_str().unwrap());
        assert_eq!(envelope["duration"], "hour");
        let items = envelope["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["request_id"], request);
    }
    assert!(ordinary.borrow().is_empty());
    vault_reply(&mut rt, &log, Ok(br#"{"ok":true}"#.to_vec()));
    assert!(rt.state.windows.first().dialog.is_none());
}

#[test]
fn vault_keys_move_switch_and_cycle_without_sending_and_all_off_refuses() {
    let (mut rt, id, _) = window(ApprovalScene::VaultBatch, true);
    let log = vault_wire(&mut rt);
    open_in_dialog(&mut rt, &id);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(opened(&rt).vault.included, [first_request(&rt)]);
    number(&mut rt, "t");
    assert_eq!(
        opened(&rt).vault.picked(opened(&rt).taken.vault.as_ref()),
        Some(alfonso_core::wire::vault_approval::Duration::Hour)
    );
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Text(" ".into()));
    grant(&mut rt);
    assert!(vault_ops(&log).is_empty());
    assert!(top_of(&rt, "Switch on at least one request to allow it.").is_some());
}

#[test]
fn the_card_answer_waits_for_the_vault_and_each_lost_reply_retries_that_step_only() {
    let (mut rt, id, ordinary) = window(ApprovalScene::Vault, true);
    let log = vault_wire(&mut rt);
    open_in_dialog(&mut rt, &id);
    let request = first_request(&rt);
    grant(&mut rt);
    assert_eq!(
        vault_ops(&log),
        [Op::VaultSecretApprove],
        "the card was answered before the vault confirmed"
    );
    vault_reply(&mut rt, &log, lost());
    assert_eq!(
        vault_ops(&log),
        [Op::VaultSecretApprove],
        "a lost vault reply must not send an answer"
    );
    let why = Stopped::Unconfirmed.message();
    let elements = rt.elements();
    let said = elements.iter().filter(|e| e.text.as_ref() == Some(&why));
    assert_eq!(said.count(), 1, "the reason stands once");
    assert!(top_of(&rt, "Try again").is_some());
    read_on(&mut rt);
    hit(&mut rt, VAULT_RETRY, 0.);
    assert_eq!(
        vault_ops(&log),
        [Op::VaultSecretApprove, Op::VaultSecretApprove]
    );
    assert_eq!(log.borrow().sent[0].1, log.borrow().sent[1].1);
    vault_reply(&mut rt, &log, grant_reply(&request));
    assert_eq!(
        vault_ops(&log),
        [
            Op::VaultSecretApprove,
            Op::VaultSecretApprove,
            Op::ConsentAnswer
        ]
    );
    vault_reply(&mut rt, &log, lost());
    for option in [grant_index(&rt), decline_index(&rt)] {
        assert!(
            rect_of(&rt, &send::option_key(option)).is_none(),
            "the grant stands, so the card is neither allowed anew nor declined"
        );
    }
    assert!(top_of(&rt, "Send the answer again").is_some());
    assert_eq!(log.borrow().sent.len(), 3, "the app retried on its own");
    read_on(&mut rt);
    // The two retry buttons can have the same centre. Make the second
    // press a separate click, not the end of a double click.
    let before = rt.state.gate_clock;
    for _ in 0..12 {
        rt.frame(0.05);
    }
    assert!(rt.state.gate_clock - before > 0.5);
    assert_eq!(log.borrow().sent.len(), 3, "the app retried while waiting");
    hit(&mut rt, VAULT_RETRY, 0.);
    assert_eq!(
        vault_ops(&log),
        [
            Op::VaultSecretApprove,
            Op::VaultSecretApprove,
            Op::ConsentAnswer,
            Op::ConsentAnswer
        ]
    );
    assert_eq!(log.borrow().sent[2].1, log.borrow().sent[3].1);
    assert!(ordinary.borrow().is_empty());
}

#[test]
fn waiting_controls_in_place_vault_answer_retry() {
    use crate::test_support::waiting;

    let (mut rt, id, _) = window(ApprovalScene::Vault, true);
    let log = vault_wire(&mut rt);
    open_in_dialog(&mut rt, &id);
    let request = first_request(&rt);
    grant(&mut rt);
    vault_reply(&mut rt, &log, grant_reply(&request));
    vault_reply(&mut rt, &log, lost());
    read_on(&mut rt);
    crate::screen_tests::let_pass(&mut rt, 0.6);
    rt.update(|_, tx| crate::ui::focus(tx, VAULT_RETRY));
    settle(&mut rt, 2);
    let report = waiting::observe(
        &mut rt,
        VAULT_RETRY,
        |_| vault_ops(&log).get(2) == Some(&Op::ConsentAnswer),
        |rt| {
            assert!(
                log.borrow_mut()
                    .awaiting
                    .pop_front()
                    .unwrap()
                    .send(lost())
                    .is_ok()
            );
            rt.update(|_, _| {});
        },
        |rt| !opened(rt).exchange.sending && top_of(rt, "Send the answer again").is_some(),
    );
    assert!(
        report.while_waiting().is_empty(),
        "{:#?}",
        report.while_waiting()
    );
    assert_eq!(report.focus_problem(), None);
}

#[test]
fn waiting_controls_in_place_vault_grant_retry() {
    use crate::test_support::waiting;

    let (mut rt, id, _) = window(ApprovalScene::Vault, true);
    let log = vault_wire(&mut rt);
    open_in_dialog(&mut rt, &id);
    let request = first_request(&rt);
    grant(&mut rt);
    vault_reply(&mut rt, &log, lost());
    read_on(&mut rt);
    rt.update(|_, tx| crate::ui::focus(tx, VAULT_RETRY));
    settle(&mut rt, 2);
    let keys = [SURFACE, CARD, VAULT_RETRY, crate::dialog::CLOSE_BUTTON];
    let before = keys.map(|key| rect_of(&rt, key).unwrap_or_else(|| panic!("{key} not drawn")));
    let report = waiting::observe(
        &mut rt,
        VAULT_RETRY,
        |_| vault_ops(&log).get(1) == Some(&Op::VaultSecretApprove),
        |rt| {
            assert!(top_of(rt, "Sending…").is_some());
            vault_reply(rt, &log, grant_reply(&request));
            assert_eq!(vault_ops(&log).get(2), Some(&Op::ConsentAnswer));
            crate::screen_tests::let_pass(rt, 0.6);
            assert_eq!(keys.map(|key| rect_of(rt, key)), before.map(Some));
            press(rt, Key::Enter);
            assert_eq!(vault_ops(&log).len(), 3, "retry accepted another press");
            vault_reply(rt, &log, lost());
        },
        |rt| top_of(rt, "Send the answer again").is_some(),
    );
    assert!(
        report.while_waiting().is_empty(),
        "{:#?}",
        report.while_waiting()
    );
    assert_eq!(report.focus_problem(), None);
}

#[test]
fn an_unconfirmed_vault_grant_hides_both_decline_paths_after_reopening() {
    let (mut rt, id, ordinary) = window(ApprovalScene::Vault, true);
    let log = vault_wire(&mut rt);
    open_in_dialog(&mut rt, &id);
    grant(&mut rt);
    vault_reply(&mut rt, &log, lost());
    let decline = decline_index(&rt);
    assert!(rect_of(&rt, &send::option_key(decline)).is_none());
    let same = id.clone();
    rt.update(move |s, _| {
        s.close_dialog(crate::state::FIRST);
        let card = s.data.approvals.cards.get(&same).unwrap().clone();
        s.data.approvals.apply(consent::Update::All(vec![card]));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    open_in_dialog(&mut rt, &id);
    assert!(
        rect_of(&rt, &send::option_key(decline)).is_none(),
        "reopening showed the hidden decline"
    );
    assert!(top_of(&rt, &Stopped::Unconfirmed.message()).is_some());
    let digit = rules::option_number(decline);
    number(&mut rt, &digit);
    number(&mut rt, &digit);
    assert!(
        ordinary.borrow().is_empty(),
        "reopening let the decline key send"
    );
    assert!(opened(&rt).armed.is_none());
    hit(&mut rt, VAULT_RETRY, 0.);
    assert_eq!(
        vault_ops(&log),
        [Op::VaultSecretApprove, Op::VaultSecretApprove]
    );
    assert_eq!(log.borrow().sent[0].1, log.borrow().sent[1].1);
}

#[test]
fn further_presses_while_either_vault_step_is_out_send_nothing() {
    let (mut rt, id, ordinary) = window(ApprovalScene::Vault, true);
    let log = vault_wire(&mut rt);
    open_in_dialog(&mut rt, &id);
    let request = first_request(&rt);
    grant(&mut rt);
    let decline = rules::option_number(decline_index(&rt));
    for expected in [1, 2] {
        grant(&mut rt);
        number(&mut rt, &decline);
        number(&mut rt, &decline);
        assert!(ordinary.borrow().is_empty());
        assert_eq!(
            log.borrow().sent.len(),
            expected,
            "another press started a second request"
        );
        if expected == 1 {
            vault_reply(&mut rt, &log, grant_reply(&request));
        }
    }
}

#[test]
fn only_decline_can_send_when_the_vault_card_fails_strict_decoding() {
    let (mut rt, _, ordinary) = window(ApprovalScene::Vault, true);
    let log = vault_wire(&mut rt);
    let mut sample: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/desktop-dev-cards-v1/secret-use-list.json"
    ))
    .unwrap();
    let record = &mut sample["reply"]["result"]["records"][0];
    record["secretUse"]["unknown"] = true.into();
    let card = consent::card(record).unwrap();
    let id = card.id.clone();
    let problem = card
        .vault
        .as_ref()
        .and_then(|vault| vault.as_ref().err())
        .cloned();
    rt.update(move |s, _| {
        s.data.approvals.apply(consent::Update::All(vec![card]));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    open_in_dialog(&mut rt, &id);
    let key = send::option_key(grant_index(&rt));
    assert!(
        rect_of(&rt, &key).is_none(),
        "an unreadable card showed a grant row"
    );
    assert!(top_of(&rt, problem.as_deref().expect("invalid card's problem")).is_some());
    assert!(
        vault_ops(&log).is_empty(),
        "a malformed card sent a vault grant"
    );
    grant(&mut rt);
    assert!(
        vault_ops(&log).is_empty(),
        "a malformed card's number key sent a vault grant"
    );
    assert!(
        ordinary.borrow().is_empty(),
        "a malformed grant sent a card answer"
    );
    // The card says by itself why it has no Allow; the key of a choice that
    // isn't drawn adds nothing to it.
    assert!(opened(&rt).exchange.failure.is_none());
    let decline = rules::option_number(decline_index(&rt));
    number(&mut rt, &decline);
    number(&mut rt, &decline);
    assert_eq!(ordinary.borrow().len(), 1);
    assert_eq!(sent(&ordinary)["params"]["choiceId"], "decline");
}

#[test]
fn a_script_cannot_seal_typed_text_or_send_either_protected_grant() {
    let (mut rt, id, ordinary) = window(ApprovalScene::Typed, true);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    open_in_dialog(&mut rt, &id);
    let word = "tirnibble";
    type_secret(&mut rt, word);
    press(&mut rt, Key::Enter);
    say_again(&mut rt);
    grant(&mut rt);
    assert!(ordinary.borrow().is_empty(), "a script sent a typed answer");
    assert!(
        opened(&rt)
            .secret
            .as_ref()
            .is_some_and(|edit| edit.text == word),
        "a script consumed the secret field"
    );

    let (mut rt, id, ordinary) = window(ApprovalScene::Vault, true);
    let log = vault_wire(&mut rt);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    open_in_dialog(&mut rt, &id);
    grant(&mut rt);
    assert!(vault_ops(&log).is_empty(), "a script sent a vault grant");
    assert!(ordinary.borrow().is_empty(), "a script sent a vault answer");
}

#[test]
fn the_design_sample_sends_neither_kind_of_protected_grant() {
    for which in [ApprovalScene::Typed, ApprovalScene::Vault] {
        let (mut rt, id, ordinary) = window(which, false);
        let log = vault_wire(&mut rt);
        open_in_dialog(&mut rt, &id);
        // A sample never reads the vault; give it the home that offers Allow.
        rt.update(|s, _| crate::panes::ask_dialog::vault_access_scenes::picture_confirming_home(s));
        settle(&mut rt, 2);
        if matches!(which, ApprovalScene::Typed) {
            press(&mut rt, Key::Tab);
        }
        grant(&mut rt);
        assert!(ordinary.borrow().is_empty());
        assert!(vault_ops(&log).is_empty());
        assert!(rt.state.windows.first().dialog.is_none());
    }
}

/// Allow shows only on the vault's own computer in confirm mode. Elsewhere,
/// or with approving here off, the card says where to answer and offers
/// Decline alone; before the vault answers it keeps an inert Allow in place.
#[test]
fn vault_allow_is_hidden_unless_this_computer_is_the_confirming_home() {
    use crate::panes::ask_dialog::vault_access_scenes::{OFF_HOME, OTHER_HOME};
    use alfonso_core::panes::ask_dialog::approval::grants::APPROVING_OFF;
    let development: &'static [u8] = br#"{"result":{"home":true,"home_member_id":null,"desktop_approval":{"mode":"development","device_fingerprint":"00000000000000000000000000000000"}}}"#;
    let unsaid: &'static [u8] = br#"{"result":{"home":true,"home_member_id":null}}"#;
    let fleet: &'static [u8] = br#"{"result":{"mode":"fleet","home":true,"home_member_id":null}}"#;
    let refused: &'static [u8] = br#"{"result":{"error":{"code":"not_found"}}}"#;
    let elsewhere = "Approve this on the computer that holds your vault, or on your phone.";
    for (home, line) in [
        (OFF_HOME, Some(APPROVING_OFF)),
        (development, Some(APPROVING_OFF)),
        (unsaid, Some(APPROVING_OFF)),
        (fleet, Some(APPROVING_OFF)),
        (refused, Some(APPROVING_OFF)),
        (OTHER_HOME, Some(elsewhere)),
        // The vault hasn't answered yet.
        (&b""[..], None),
    ] {
        let (mut rt, id, ordinary) = window_at(ApprovalScene::Vault, true, home);
        let log = vault_wire(&mut rt);
        if home.is_empty() {
            rt.update(|s, _| s.panes.ask_dialog.vault_home_read = Some(Box::new(|_| None)));
        }
        open_in_dialog(&mut rt, &id);
        assert_eq!(
            rect_of(&rt, &send::option_key(grant_index(&rt))).is_some(),
            home.is_empty()
        );
        assert!(rect_of(&rt, &send::option_key(decline_index(&rt))).is_some());
        match line {
            Some(line) => assert!(top_of(&rt, line).is_some(), "{line}"),
            None => {
                assert!(top_of(&rt, APPROVING_OFF).is_none());
                assert!(top_of(&rt, elsewhere).is_none());
            }
        }
        grant(&mut rt);
        assert!(
            vault_ops(&log).is_empty(),
            "{line:?}: Allow asked the vault"
        );
        assert!(ordinary.borrow().is_empty(), "{line:?}: Allow answered");
    }
}

/// A card opened before the vault answered: a press where Allow will stand
/// sends nothing, and says nothing. The vault's answer brings Allow, and the
/// press made then sends one request, once.
#[test]
fn a_late_vault_answer_brings_allow_and_one_press_sends_once() {
    use crate::panes::ask_dialog::vault_access_scenes::CONFIRMED_HOME;
    use alfonso_core::panes::ask_dialog::approval::grants::APPROVING_OFF;
    let (mut rt, id, ordinary) = window(ApprovalScene::Vault, true);
    let log = vault_wire(&mut rt);
    rt.update(|s, _| s.panes.ask_dialog.vault_home_read = Some(Box::new(|_| None)));
    open_in_dialog(&mut rt, &id);
    let allow = send::option_key(grant_index(&rt));
    let decline = send::option_key(decline_index(&rt));
    let before = [&allow, &decline].map(|key| rect_of(&rt, key).unwrap());
    let crate::panes::ask_dialog::vault_home::Read::Asked(serial) = opened(&rt).vault_home else {
        panic!("the vault isn't being asked")
    };
    grant(&mut rt);
    assert!(vault_ops(&log).is_empty() && ordinary.borrow().is_empty());
    assert!(
        rt.elements()
            .iter()
            .any(|row| row.key.as_deref() == Some(&allow) && row.disabled)
    );
    assert!(top_of(&rt, APPROVING_OFF).is_none());

    rt.update(move |s, _| {
        s.data
            .vault_home_replies
            .push(crate::source::VaultHomeReply {
                serial,
                home: alfonso_core::wire::vault_cards::home::decode(CONFIRMED_HOME),
            });
    });
    settle(&mut rt, 3);
    assert!(rect_of(&rt, &allow).is_some(), "Allow stands now");
    assert_eq!(
        [&allow, &decline].map(|key| rect_of(&rt, key).unwrap()),
        before
    );
    assert!(top_of(&rt, APPROVING_OFF).is_none());
    assert!(vault_ops(&log).is_empty(), "nothing goes without a press");
    hit(&mut rt, &allow, 0.);
    assert_eq!(vault_ops(&log), [Op::VaultSecretApprove]);
    grant(&mut rt);
    assert_eq!(vault_ops(&log), [Op::VaultSecretApprove], "sent once");
    assert!(ordinary.borrow().is_empty());
}

/// Decline is Cingulate's alone, wherever the vault is: no vault call, and
/// an answer naming the choice and the card's feature only.
#[test]
fn declining_a_vault_card_sends_only_the_choice_to_cingulate() {
    use crate::panes::ask_dialog::vault_access_scenes::{CONFIRMED_HOME, OTHER_HOME};
    for home in [CONFIRMED_HOME, OTHER_HOME] {
        let (mut rt, id, ordinary) = window_at(ApprovalScene::Vault, true, home);
        let log = vault_wire(&mut rt);
        open_in_dialog(&mut rt, &id);
        let at = decline_index(&rt);
        let label = opened(&rt).taken.options[at].label.clone();
        let digit = rules::option_number(at);
        number(&mut rt, &digit);
        number(&mut rt, &digit);
        assert!(vault_ops(&log).is_empty(), "a decline asked the vault");
        assert_eq!(ordinary.borrow().len(), 1);
        assert_eq!(
            sent(&ordinary),
            json!({"method": "consent.answer", "params": {
                "choiceId": "decline",
                "clientFeatures": ["secret-use-approval"],
                "elicitationId": id,
            }})
        );
        assert_eq!(
            rt.state.panes.ask_dialog.last_answer_operation,
            Some(approval::operation(&id, &label))
        );
    }
}
