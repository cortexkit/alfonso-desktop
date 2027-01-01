//! An automation's card allowed through the window's own grant driver: one
//! press of its own button, one check of the person, the vault's yes and then
//! the answer, on a paired computer's link and on this computer's own
//! connection.
//!
//! With `ALFONSO_GRANT_STATE_PICTURES` naming a folder, as in `scenes.rs`
//! beside this file, each state is also written there as a picture.

use alfonso_approval_key::CheckOutcome;
use alfonso_core::grant_approval::SlotPhase;
use alfonso_core::panes::ask_dialog::approval::permission::{
    NOTHING_APPROVED, VERIFYING, needs_update_on,
};
use alfonso_core::wire::app_confirm::approve_for_computer;

use super::super::flow_keys::{CARD, FILER, MACHINE, described, describes, here, paired_with};
use super::lost::{CHECK_AGAIN, GET};
use super::scenes::shoot;
use super::served::{closes, idle, list_of, list_reply, settle_gate, writes};
use super::signing::{Prompt, prompt};
use super::*;
use crate::screen_tests::top_of;

pub(super) const VAULT: &str = "secret.approve";
/// A second after the recorded cards were filed.
const AT: i64 = 1_800_000_001_000;
/// The daemon machine ID in the recordings with one signature for a card.
pub(super) const RECORDED_MACHINE: &str = "10000000000000000000000000000000";
const QUESTION: &str = "Approve the automation daily-fetch? (2 keys, 1 connection)";

fn sample(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// Two keys and a connection.
pub(super) fn whole() -> Value {
    sample(include_str!(
        "../../../../../../fixtures/flow-install-grants-v2.3/two-keys-and-connection.json"
    ))["get"]["reply"]
        .take()
}

/// A saved key and a connection, filed as Automations really files an
/// install: with its manifest, script and dry run.
pub(super) fn really_filed() -> Value {
    sample(include_str!(
        "../../../../../../fixtures/flow-install-grants-v2.3/real-mixed-flow-and-connection.json"
    ))["get"]["reply"]
        .take()
}

/// Two saved keys, filed the same way.
pub(super) fn two_keys_really_filed() -> Value {
    sample(include_str!(
        "../../../../../../fixtures/flow-install-grants-v2.3/real-two-keys.json"
    ))["get"]["reply"]
        .take()
}

/// A connection alone.
pub(super) fn connection() -> Value {
    sample(include_str!(
        "../../../../../../fixtures/flow-install-grants-v1.6/fleet-connect-only.json"
    ))["routes"]["local-desktop"]["get"]["reply"]["result"]
        .take()
}

pub(super) fn body(value: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": value})).unwrap()
}

/// The vault's yes to the one request of the recorded cards.
pub(super) fn granted() -> Vec<u8> {
    body(&json!({"results": [
        {"request_id": "01MCC5RM000000000000000001", "outcome": "granted"}
    ]}))
}

/// The reply once this app's `choice` is final, said to come from `who`.
fn answered(record: &Value, choice: &str, who: (&str, &str)) -> Vec<u8> {
    let mut record = record.clone();
    record.as_object_mut().unwrap().remove("signatureList");
    record["state"] = json!("answered");
    record["answeredChoiceId"] = json!(choice);
    record["answeredAtMs"] = json!(AT);
    record[who.0] = json!(who.1);
    body(&json!({"ok": true, "alreadyAnswered": false, "elicitation": record}))
}

pub(super) fn there(record: &Value, choice: &str) -> Vec<u8> {
    answered(record, choice, ("answeredDevice", TEST_DEVICE_FINGERPRINT))
}

pub(super) fn both(s: &App) -> bool {
    drawn(s).is_some_and(|d| d.allow.is_some() && d.decline.is_some())
}

/// The clock of the recordings, and `record` open where it was filed.
pub(super) fn open_card(w: &mut Window, origin: Option<&str>, record: &Value) {
    w.rt.update(|s, _| s.test_clock.as_ref().unwrap().set(AT));
    w.rt.update(|s, _| {
        assert_eq!(list_reply(s, origin, &list_of(record)), CARD);
    });
    w.open(CARD);
    settle_gate(w);
}

/// `record` open on a paired computer whose daemon is `machine`, which gives
/// the card again whenever it is read.
fn paired_card(record: &Value, machine: &'static str) -> (Window, Arc<Recorder>, Prompt) {
    let mut w = Window::new();
    let link = paired_with(&mut w, FILER, &[(FILER, machine)]);
    link.reply(GET, body(record));
    open_card(&mut w, Some(FILER), record);
    let prompt = prompt(&mut w);
    let _ = crate::gate::take_authorized();
    (w, link, prompt)
}

pub(super) fn offered(record: &Value, machine: &'static str) -> (Window, Arc<Recorder>, Prompt) {
    let (mut w, link, prompt) = paired_card(record, machine);
    w.until("both answers", both);
    idle(&mut w);
    assert_eq!(status(&w), None, "two answers need no footer words");
    (w, link, prompt)
}

pub(super) fn calls(link: &Recorder, method: &str) -> Vec<Value> {
    let asked = link.asked().into_iter();
    asked
        .filter(|call| call.method == method)
        .map(|call| call.params)
        .collect()
}

pub(super) fn phase(w: &Window) -> Option<SlotPhase> {
    w.state().data.approval_keys.grant_phase(FILER, CARD)
}

#[track_caller]
pub(super) fn asked_once(w: &mut Window, prompt: &Prompt) {
    w.until("the one check", |s| {
        prompt.asked() == 1 && drawn(s).is_some_and(|drawn| drawn.status == Some(Status::Verifying))
    });
    w.rt.frame(0.);
    assert_eq!(
        status(w).as_deref(),
        Some(alfonso_core::panes::computer_check::waiting_with(VERIFYING))
    );
    assert!(rect_of(&w.rt, "permission-answer-1").is_none());
    assert!(rect_of(&w.rt, "permission-answer-2").is_none());
}

/// What the vault was asked and what Approvals was told carry one list and
/// one signature by this computer's key.
#[track_caller]
fn one_signature(vault: &Value, answer: &Value, key: &str, things: usize) {
    let list = &answer["grantListSignature"];
    assert_eq!(vault["digests"], list["digests"]);
    assert_eq!(vault["signature_b64url"], list["signature_b64url"]);
    assert_eq!(list["signer"], key);
    let digests = list["digests"].as_array().unwrap();
    assert_eq!(digests.len(), things);
    assert!(digests.is_sorted_by_key(|one| one.as_str().unwrap()));
    assert!(answer.get("grantSignatures").is_none());
}

#[test]
fn one_press_asks_once_then_the_vault_then_approvals() {
    let record = whole();
    let (mut w, link, prompt) = offered(&record, RECORDED_MACHINE);
    for words in ["Install", "Decline", "github-token", "Secret", "Site login"] {
        assert!(top_of(&w.rt, words).is_some(), "{words}");
    }
    let mut pictures = None;
    shoot(&mut w, &mut pictures, (1280, 800), "automation-offered");
    link.reply(VAULT, granted());
    link.reply(ANSWER, there(&record, "install"));
    link.hold_replies(VAULT);
    press(&mut w, "permission-answer-1");
    asked_once(&mut w, &prompt);
    shoot(&mut w, &mut pictures, (1280, 800), "automation-verifying");
    assert!(writes(&link).is_empty(), "nothing is sent before the check");
    prompt.answer(CheckOutcome::Approved);
    w.until("the vault is asked", |_| writes(&link) == [VAULT]);
    idle(&mut w);
    assert_eq!(writes(&link), [VAULT], "nothing before its yes");
    link.release_replies(VAULT);
    closes(&mut w, "the accepted answer closes the card");
    idle(&mut w);
    assert_eq!(writes(&link), [VAULT, ANSWER]);
    let filed = w.state().data.approval_computer_name(FILER);
    assert_eq!(prompt.actions(), [approve_for_computer(&filed, QUESTION)]);
    let answer = &answers(&link)[0];
    assert_eq!(answer["choiceId"], "install");
    one_signature(&calls(&link, VAULT)[0], answer, &w.approval, 3);
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press spent");
    assert_eq!(describes(&mut w), 0);
}

/// The same with a filing as Automations really makes it, over a paired
/// computer's link and on this computer.
#[test]
fn a_real_filing_is_allowed_with_one_signature_on_both_routes() {
    let record = really_filed();
    let (mut w, link, prompt) = offered(&record, MACHINE);
    assert!(top_of(&w.rt, "Approve").is_some());
    link.reply(VAULT, granted());
    link.reply(ANSWER, there(&record, "approve"));
    read(&mut w);
    press(&mut w, "permission-answer-1");
    asked_once(&mut w, &prompt);
    prompt.answer(CheckOutcome::Approved);
    closes(&mut w, "the paired computer’s accepted answer");
    assert_eq!(writes(&link), [VAULT, ANSWER]);
    let answer = &answers(&link)[0];
    assert_eq!(answer["choiceId"], "approve");
    one_signature(&calls(&link, VAULT)[0], answer, &w.approval, 2);

    let record = really_filed();
    let (mut w, daemon, prompt, _runtime) = local_card(&record, "approve");
    w.until("both answers", both);
    idle(&mut w);
    read(&mut w);
    press(&mut w, "permission-answer-1");
    asked_once(&mut w, &prompt);
    prompt.answer(CheckOutcome::Approved);
    closes(&mut w, "this computer’s accepted answer");
    let question = "Approve the automation daily-fetch? (1 key, 1 connection)";
    let here = alfonso_core::panes::approval_key::THIS_COMPUTER;
    assert_eq!(prompt.actions(), [approve_for_computer(here, question)]);
    let vault = daemon.params(VAULT);
    let answer = daemon.params(ANSWER);
    assert_eq!((vault.len(), answer.len()), (1, 1));
    one_signature(&vault[0], &answer[0], &w.approval, 2);
    let sent: Vec<_> = daemon
        .operations()
        .into_iter()
        .filter(|op| op == VAULT || op == ANSWER)
        .collect();
    assert_eq!(sent, [VAULT, ANSWER]);
}

/// Saved keys alone need nothing of the vault: one check and one answer.
#[test]
fn two_saved_keys_are_allowed_with_one_answer_and_no_vault_call() {
    let record = two_keys_really_filed();
    let (mut w, link, prompt) = offered(&record, MACHINE);
    link.reply(ANSWER, there(&record, "approve"));
    read(&mut w);
    press(&mut w, "permission-answer-1");
    asked_once(&mut w, &prompt);
    prompt.answer(CheckOutcome::Approved);
    closes(&mut w, "the accepted answer closes the card");
    assert_eq!(writes(&link), [ANSWER]);
    let answer = &answers(&link)[0];
    let digests = answer["grantListSignature"]["digests"].as_array();
    assert_eq!(digests.map(Vec::len), Some(2));
}

/// `record` open on this computer's own list, with a vault that grants and
/// Approvals that takes `choice`.
fn local_card(
    record: &Value,
    choice: &str,
) -> (Window, StatusService, Prompt, tokio::runtime::Runtime) {
    local_card_after(record, choice, None)
}

fn local_card_after(
    record: &Value,
    choice: &str,
    after: Option<tokio::sync::oneshot::Receiver<()>>,
) -> (Window, StatusService, Prompt, tokio::runtime::Runtime) {
    let runtime = daemon_runtime();
    let mut w = Window::new();
    let daemon = StatusService::with_answer_after(
        &runtime,
        json!({"registered": true, "fingerprint": w.approval, "registered_at_ms": 100}),
        vec![
            (GET, body(record)),
            (VAULT, granted()),
            (
                ANSWER,
                answered(record, choice, ("answeredSurface", "operator_app")),
            ),
        ],
        after,
    );
    let epoch = here(&mut w, &daemon, FILER);
    described(&mut w, epoch, MACHINE);
    open_card(&mut w, None, record);
    let prompt = prompt(&mut w);
    let _ = crate::gate::take_authorized();
    (w, daemon, prompt, runtime)
}

#[test]
fn a_local_automation_that_leaves_the_list_first_never_turns_into_a_refusal() {
    let record = two_keys_really_filed();
    let (release, wait) = tokio::sync::oneshot::channel();
    let (mut w, daemon, prompt, _runtime) = local_card_after(&record, "approve", Some(wait));
    w.until("both answers", both);
    idle(&mut w);
    read(&mut w);
    press(&mut w, "permission-answer-1");
    asked_once(&mut w, &prompt);
    prompt.answer(CheckOutcome::Approved);
    w.until("the answer received by Approvals", |_| {
        daemon.params(ANSWER).len() == 1
    });
    leaves_before_reply(&mut w, None);
    release.send(()).unwrap();
    closes(
        &mut w,
        "the local approval accepted after leaving the pending list",
    );
    assert_eq!(daemon.params(ANSWER).len(), 1);
    assert_eq!(daemon.params(ANSWER)[0]["choiceId"], "approve");
}

#[test]
fn a_paired_automation_that_leaves_the_list_first_keeps_the_review_until_its_reply() {
    let record = two_keys_really_filed();
    let (mut w, link, prompt) = offered(&record, MACHINE);
    link.reply(ANSWER, there(&record, "approve"));
    let release = link.pause_reply(ANSWER);
    read(&mut w);
    press(&mut w, "permission-answer-1");
    asked_once(&mut w, &prompt);
    prompt.answer(CheckOutcome::Approved);
    w.until("one answer in transport", |_| answers(&link).len() == 1);
    leaves_before_reply(&mut w, Some(FILER));
    release.send(()).unwrap();
    closes(&mut w, "the paired computer’s accepted answer");
    assert_eq!(writes(&link), [ANSWER]);
    assert_eq!(answers(&link)[0]["choiceId"], "approve");
}

fn leaves_before_reply(w: &mut Window, origin: Option<&str>) {
    w.rt.update(|s, _| {
        super::served::apply_list(s, origin, br#"{"result":{"records":[]}}"#);
        assert!(!s.data.approvals.cards.contains_key(CARD));
    });
    for _ in 0..4 {
        w.rt.frame(0.);
        assert!(top_of(&w.rt, alfonso_core::panes::ask_dialog::NO_LONGER_WAITING).is_none());
        assert!(top_of(&w.rt, alfonso_core::wire::vault_cards::UNREADABLE).is_none());
        assert_eq!(status(w).as_deref(), Some(Status::Sending.words()));
        assert!(rect_of(&w.rt, "permission-answer-1").is_none());
        assert!(rect_of(&w.rt, "permission-answer-2").is_none());
    }
}

/// Connections alone on this computer: its vault takes no signature for them
/// and asks the person itself, so this app asks and signs nothing.
#[test]
fn connections_alone_here_are_asked_about_by_the_vault_itself() {
    let record = connection();
    let (mut w, daemon, prompt, _runtime) = local_card(&record, "approve");
    w.until("both answers", both);
    idle(&mut w);
    read(&mut w);
    press(&mut w, "permission-answer-1");
    closes(&mut w, "this computer’s accepted answer");
    assert_eq!(prompt.asked(), 0, "the vault asks, not this app");
    let vault = &daemon.params(VAULT)[0];
    assert_eq!(vault["card_ref"], CARD);
    assert!(vault.get("signature_b64url").is_none() && vault.get("digests").is_none());
    let answer = &daemon.params(ANSWER)[0];
    assert_eq!(
        answer.as_object().unwrap().len(),
        3,
        "no signature: {answer}"
    );
    assert_eq!(answer["choiceId"], "approve");
}

#[test]
fn a_refusal_of_the_vault_is_said_and_allow_works_again() {
    let record = whole();
    let (mut w, link, prompt) = offered(&record, RECORDED_MACHINE);
    link.reply(
        VAULT,
        body(&json!({"error": {"class": "permanent", "code": "approval_invalid"}})),
    );
    press(&mut w, "permission-answer-1");
    asked_once(&mut w, &prompt);
    prompt.answer(CheckOutcome::Approved);
    w.until("both answers again", both);
    idle(&mut w);
    assert_eq!(
        status(&w).as_deref(),
        Some("Nothing was allowed. The vault refused this approval.")
    );
    let mut pictures = None;
    shoot(
        &mut w,
        &mut pictures,
        (1280, 800),
        "automation-vault-refused",
    );
    assert_eq!(writes(&link), [VAULT], "nothing goes to Approvals");
    settle_gate(&mut w);
    link.replace_reply_when(VAULT, json!({}), &granted());
    link.reply(ANSWER, there(&record, "install"));
    press(&mut w, "permission-answer-1");
    w.until("a check of its own", |_| prompt.asked() == 2);
    prompt.answer(CheckOutcome::Approved);
    closes(&mut w, "the accepted answer closes the card");
    assert_eq!(writes(&link), [VAULT, VAULT, ANSWER]);
}

/// The vault's reply is lost: nothing goes again by itself, and Check again
/// sends the same bytes without another check of the person.
#[test]
fn a_lost_vault_reply_is_sent_again_only_by_check_again() {
    let record = whole();
    let (mut w, link, prompt) = offered(&record, RECORDED_MACHINE);
    link.answer_when(
        VAULT,
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
    press(&mut w, "permission-answer-1");
    asked_once(&mut w, &prompt);
    prompt.answer(CheckOutcome::Approved);
    w.until("Check again", |s| {
        drawn(s).is_some_and(|d| d.check_again.is_some())
    });
    idle(&mut w);
    assert_eq!(status(&w).as_deref(), Some(Status::Unconfirmed.words()));
    let mut pictures = None;
    shoot(&mut w, &mut pictures, (1280, 800), "automation-vault-lost");
    assert_eq!(writes(&link), [VAULT], "nothing again by itself");
    assert_eq!(phase(&w), Some(SlotPhase::Unfinished));
    settle_gate(&mut w);
    link.replace_reply_when(VAULT, json!({}), &granted());
    link.reply(ANSWER, there(&record, "install"));
    press(&mut w, CHECK_AGAIN);
    closes(&mut w, "the accepted answer closes the card");
    assert_eq!(writes(&link), [VAULT, VAULT, ANSWER]);
    let asked = calls(&link, VAULT);
    assert_eq!(asked[0], asked[1], "the very same request");
    assert_eq!(prompt.asked(), 1, "the person is asked once");
}

#[test]
fn closing_the_card_after_the_check_does_not_stop_the_answer() {
    let record = whole();
    let (mut w, link, prompt) = offered(&record, RECORDED_MACHINE);
    link.reply(VAULT, granted());
    link.reply(ANSWER, there(&record, "install"));
    link.hold_replies(VAULT);
    press(&mut w, "permission-answer-1");
    asked_once(&mut w, &prompt);
    prompt.answer(CheckOutcome::Approved);
    w.until("the vault is asked", |_| writes(&link) == [VAULT]);
    w.close();
    link.release_replies(VAULT);
    w.until("the answer goes", |_| writes(&link) == [VAULT, ANSWER]);
    w.until("it is final", |s| {
        s.data.approval_keys.grant_phase(FILER, CARD) == Some(SlotPhase::Settled)
    });
}

#[test]
fn a_cancelled_check_approves_nothing_and_a_decline_asks_nothing() {
    let record = whole();
    let (mut w, link, prompt) = offered(&record, RECORDED_MACHINE);
    press(&mut w, "permission-answer-1");
    asked_once(&mut w, &prompt);
    prompt.answer(CheckOutcome::CancelledOrDeclined);
    w.until("both answers again", both);
    idle(&mut w);
    assert_eq!(status(&w).as_deref(), Some(NOTHING_APPROVED));
    assert!(writes(&link).is_empty());
    settle_gate(&mut w);
    link.reply(ANSWER, there(&record, "decline"));
    press(&mut w, "permission-answer-2");
    closes(&mut w, "the declined card closes");
    assert_eq!(prompt.asked(), 1);
    assert_eq!(writes(&link), [ANSWER]);
    assert_eq!(answers(&link)[0]["choiceId"], "decline");
}

/// Where the computer's services don't take one signature for all of it, the
/// card says what to do and can be declined.
#[test]
fn a_computer_that_takes_no_list_leaves_only_decline() {
    let mut record = whole();
    record["signatureList"] = json!(false);
    let (mut w, link, prompt) = paired_card(&record, RECORDED_MACHINE);
    w.until("only Decline", |s| {
        drawn(s).is_some_and(|d| {
            d.status == Some(Status::NeedsUpdate) && d.allow.is_none() && d.decline.is_some()
        })
    });
    idle(&mut w);
    let name = w.state().data.approval_computer_name(FILER);
    assert_eq!(status(&w).as_deref(), Some(needs_update_on(&name).as_str()));
    let mut pictures = None;
    shoot(
        &mut w,
        &mut pictures,
        (1280, 800),
        "automation-needs-update",
    );
    link.reply(ANSWER, there(&record, "decline"));
    press(&mut w, "permission-answer-2");
    closes(&mut w, "the declined card closes");
    assert_eq!(prompt.asked(), 0);
}

/// Until its keys were matched to the computer that holds it, the page doesn't
/// show what an Allow would sign, so there is none.
#[test]
fn a_card_whose_keys_were_not_matched_offers_no_allow() {
    let (mut w, link, _prompt) = paired_card(&whole(), MACHINE);
    w.until("Decline", |s| drawn(s).is_some_and(|d| d.decline.is_some()));
    idle(&mut w);
    assert!(drawn(w.state()).is_some_and(|d| d.allow.is_none() && d.setup.is_none()));
    assert!(rect_of(&w.rt, "permission-answer-1").is_none());
    assert!(writes(&link).is_empty());
}

/// A paired automation card's Allow asks that computer's vault first: when
/// that vault is held back from this app, both recorded refusals with
/// `detail.reason` `"vault_hold"` make the footer's drawn status line say the
/// hold and its clear command (without backticks on screen, so the command
/// can be copied) instead of "The vault refused this approval" or "wasn't sent".
/// Nothing goes to Approvals, the vault is not asked again by itself, and
/// pressing Allow again once the hold is cleared asks it once more and answers.
#[test]
fn a_held_vault_on_a_paired_automation_card_says_the_hold_and_waits_for_a_press() {
    let record = whole();
    let v26: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/callosum-desktop-approver-v2.6/cases.json"
    ))
    .unwrap();
    let ops: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/remote-pairing-ops-v2/ops.json"
    ))
    .unwrap();
    let held_frame: Vec<u8> = v26["vault_hold"]["held"]["reply"]
        .as_str()
        .unwrap()
        .as_bytes()
        .to_vec();
    let ops_frame = serde_json::to_vec(
        &ops["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["id"] == "vault-hold-dispatch-refused")
            .unwrap()["outcome"]["error"],
    )
    .unwrap();

    for frame in [held_frame, ops_frame] {
        let (mut w, link, prompt) = offered(&record, RECORDED_MACHINE);
        let allow = rect_of(&w.rt, "permission-answer-1").unwrap();
        let decline = rect_of(&w.rt, "permission-answer-2").unwrap();
        link.refuse_when(VAULT, json!({}), &frame);
        press(&mut w, "permission-answer-1");
        asked_once(&mut w, &prompt);
        prompt.answer(CheckOutcome::Approved);
        w.until("the held vault line in the driver", |s| {
            drawn(s).is_some_and(|d| d.vault_hold.is_some())
        });
        idle(&mut w);

        let other = w.state().data.approval_computer_name(FILER);
        let app = w
            .state()
            .data
            .approval_keys
            .view(FILER)
            .app
            .expect("this desktop's fingerprint at the paired computer is known");
        let expected_words = format!(
            "Alfonso on this computer may not use {other}\u{2019}s sign-ins and keys yet. On {other}, run `ck callosum vault-hold clear {app}`, then try again here."
        );
        let expected_drawn = expected_words.replace('`', "");
        assert_eq!(
            drawn(w.state()).and_then(|d| d.vault_hold).as_deref(),
            Some(expected_words.as_str())
        );
        assert_eq!(status(&w).as_deref(), Some(expected_drawn.as_str()));
        assert_eq!(
            writes(&link),
            [VAULT],
            "nothing to Approvals, nothing again by itself"
        );
        assert!(
            both(w.state()),
            "Allow and Decline are offered again for a press"
        );
        assert_eq!(rect_of(&w.rt, "permission-answer-1"), Some(allow));
        assert_eq!(rect_of(&w.rt, "permission-answer-2"), Some(decline));

        // The person clears the hold on Test VM and presses Allow again.
        link.replace_reply_when(VAULT, json!({}), &granted());
        link.reply(ANSWER, there(&record, "install"));
        // The second press is on the same spot. Time spent clearing the
        // hold makes it a new click, not the second half of a double click.
        w.rt.frame(1.);
        press(&mut w, "permission-answer-1");
        w.until("a check of its own", |_| prompt.asked() == 2);
        prompt.answer(CheckOutcome::Approved);
        closes(
            &mut w,
            "the accepted answer closes the card after the hold is cleared",
        );
        assert_eq!(
            writes(&link),
            [VAULT, VAULT, ANSWER],
            "asked again on the press"
        );
    }
}

/// Without `detail.reason` `"vault_hold"` the automation card says what it
/// said before: a module refusal with plain `fed_not_exposed` still reads
/// "Nothing was allowed. The vault refused this approval." and one reported
/// unsent by the link still reads "The answer wasn't sent." Neither is a held
/// vault's line, and neither is sent again by itself.
#[test]
fn an_unheld_vault_refusal_on_a_paired_automation_card_keeps_its_earlier_words() {
    let record = whole();
    let v21: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/callosum-desktop-approver-v2.1/cases.json"
    ))
    .unwrap();
    let plain_frame = v21["vault_hold"]["held"]["reply"]
        .as_str()
        .unwrap()
        .as_bytes()
        .to_vec();

    for (answer, expected_status) in [
        (
            None,
            "Nothing was allowed. The vault refused this approval.".to_owned(),
        ),
        (
            Some(Err(PairedError::NotSent(PairedFailure::CannotBeReached))),
            Status::NotSent.words().to_owned(),
        ),
    ] {
        let (mut w, link, prompt) = offered(&record, RECORDED_MACHINE);
        match answer {
            Some(error) => {
                link.answer_when(VAULT, json!({}), error);
            }
            None => {
                link.refuse_when(VAULT, json!({}), &plain_frame);
            }
        }
        press(&mut w, "permission-answer-1");
        asked_once(&mut w, &prompt);
        prompt.answer(CheckOutcome::Approved);
        w.until("both answers again", both);
        idle(&mut w);

        assert_eq!(status(&w).as_deref(), Some(expected_status.as_str()));
        assert!(drawn(w.state()).is_some_and(|d| d.vault_hold.is_none()));
        assert_eq!(writes(&link), [VAULT], "nothing goes again by itself");
        assert_eq!(phase(&w), Some(SlotPhase::Free));
    }
}
