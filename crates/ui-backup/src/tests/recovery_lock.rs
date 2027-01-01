use alfonso_core::panes::{backup::recovery as rules, computer_check};
use alfonso_desktop::test_support::{recovery as vault, waiting};

use super::*;

const YES: &str = "button:recovery-lock-confirm";
const NOT_ME: &str = "button:recovery-lock-not-me";
const COMPUTERS: &str = "button:recovery-lock-computers";
const BACK: &str = "button:recovery-lock-back";

fn status(face: &str) -> Vec<u8> {
    serde_json::to_vec(&scenes::recovery_lock::reply(face)).unwrap()
}

fn question() -> Runtime<App> {
    let engram = Engram::default();
    let mut overview: Value = serde_json::from_slice(&scenes::v5_reply("overview")).unwrap();
    overview["result"]["recoveryKey"]["id"] = json!(scenes::recovery_lock::account_key());
    engram.overview(overview);
    let mut rt = live(&engram);
    rt.update(|s, _| vault::hold_status(s));
    until(&mut rt, |rt| vault::status_requested(&rt.state));
    rt.update(|s, tx| vault::answer_status(s, tx, Ok(status("question"))));
    until(&mut rt, |rt| shows(rt, rules::LOCK_QUESTION));
    take_attempted();
    take_authorized();
    rt
}

fn control(rt: &Runtime<App>, id: &str) -> String {
    format!("backup-{}-{id}", pane(rt))
}

fn press(rt: &mut Runtime<App>, id: &str) {
    click(rt, boxed(rt, id).expect("control shown"));
    settle(rt, 2);
}

fn tab_to(rt: &mut Runtime<App>, id: &str) {
    let key = control(rt, id);
    for _ in 0..30 {
        if super::tab::press(rt, Key::Tab) == key {
            return;
        }
    }
    panic!("Tab never reached {key}");
}

fn refusal(code: &str) -> Answer {
    Ok(
        serde_json::to_vec(&json!({"result": {"error": {"code": code, "class": "permanent"}}}))
            .unwrap(),
    )
}

fn unavailable(reason: &str) -> Answer {
    Ok(serde_json::to_vec(&json!({"result": {"error": {
        "code": "approval_unavailable", "class": "transient", "reason": reason,
    }}}))
    .unwrap())
}

fn refresh_after_answer(rt: &mut Runtime<App>, reply: Answer, words: &str) {
    rt.update(|s, _| gate_later(s, 1.));
    rt.frame(1.);
    press(rt, YES);
    assert!(area::confirming_vault_lock(&rt.state).is_some());
    assert!(!vault::status_requested(&rt.state));
    rt.update(|s, tx| vault::answer_lock(s, tx, reply));
    assert!(vault::status_requested(&rt.state));
    settle(rt, 2);
    assert!(
        !shows(rt, words),
        "the vault has not answered the new read yet"
    );
    rt.update(|s, tx| vault::answer_status(s, tx, Ok(status("question"))));
    until(rt, |rt| shows(rt, words));
}

#[test]
fn recovery_lock_refusal_stays_with_its_question_until_the_next_press() {
    let mut rt = question();
    let words = "The check expired. Try again.";
    refresh_after_answer(&mut rt, unavailable("timeout"), words);
    assert_eq!(written(&rt).len(), 1);
    assert!(boxed(&rt, YES).is_some());
    press(&mut rt, NOT_ME);
    assert_shows(&rt, &[rules::LOCK_NOT_ME_LINE]);
    press(&mut rt, BACK);
    assert_shows(&rt, &[rules::LOCK_QUESTION]);
    assert!(!shows(&rt, words));
    assert_eq!(written(&rt).len(), 1);

    refresh_after_answer(
        &mut rt,
        Err(CallError::OutcomeUnknown("lost reply".into())),
        "It isn’t known whether it worked.",
    );
    assert_eq!(written(&rt).len(), 2);
    let mut next = scenes::recovery_lock::reply("question");
    next["result"]["recovery_lock_waiting"]["entry_sha256"] = json!("d".repeat(64));
    rt.update(|s, _| area::sample_vault_recovery(s, &serde_json::to_vec(&next).unwrap()));
    until(&mut rt, |rt| {
        !shows(rt, "It isn’t known whether it worked.")
    });
    rt.update(|s, _| area::sample_vault_recovery(s, &status("question")));
    settle(&mut rt, 3);
    assert!(!shows(&rt, "It isn’t known whether it worked."));
    assert_eq!(written(&rt).len(), 2);
}

#[test]
fn recovery_lock_cannot_ask_offers_setup_without_sending_the_yes_again() {
    use alfonso_core::panes::setup::operator_prompt::BUTTON;
    use alfonso_desktop::test_support::{verify_set_up, visit_setup_sheet};
    let mut rt = question();
    rt.update(|s, _| alfonso_desktop::ui::setup_offer::show_as_required(s));
    let words = "This computer can’t ask you to verify it’s you, so nothing was changed.";
    refresh_after_answer(
        &mut rt,
        unavailable("operator_prompt_setup_required"),
        words,
    );
    assert_shows(&rt, &[BUTTON, rules::LOCK_CONFIRM, rules::LOCK_NOT_ME]);
    let setup = format!("{}-setup-operator-prompt", control(&rt, YES));
    visit_setup_sheet(&mut rt, &setup);
    rt.update(|s, _| verify_set_up(s));
    until(&mut rt, |rt| !shows(rt, words));
    assert!(!shows(&rt, BUTTON));
    assert_shows(&rt, &[rules::LOCK_CONFIRM, rules::LOCK_NOT_ME]);
    assert_eq!(written(&rt).len(), 1);
}

fn written(rt: &Runtime<App>) -> Vec<Value> {
    vault::lock_calls(&rt.state)
        .iter()
        .map(|(_, _, bytes)| serde_json::from_slice(bytes).unwrap())
        .collect()
}

#[test]
fn recovery_lock_question_is_spoken_and_keyboard_advice_and_back_send_nothing() {
    let mut rt = question();
    let spoken = format!(
        "Let it open this backup, {}",
        computer_check::badge_spoken(computer_check::badge())
    );
    assert!(labelled(&rt, &spoken).is_some());
    assert!(labelled(&rt, "It wasn’t me…").is_some());
    let spoken_question = format!("{} {}", rules::LOCK_QUESTION, rules::LOCK_DETAILS);
    for id in [YES, NOT_ME] {
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.test_id.as_deref() == Some(id)
                    && e.description.as_deref() == Some(spoken_question.as_str()))
        );
    }
    assert_shows(&rt, &[rules::LOCK_QUESTION, rules::LOCK_DETAILS]);
    tab_to(&mut rt, YES);
    assert_eq!(super::tab::press(&mut rt, Key::Tab), control(&rt, NOT_ME));
    super::tab::press(&mut rt, Key::Enter);
    assert_shows(
        &rt,
        &[
            rules::LOCK_NOT_ME_LINE,
            "Look at your computers, and remove any that you don’t know. Nothing has changed on this computer, and its backup still opens as before.",
        ],
    );
    assert!(boxed(&rt, YES).is_none());
    assert_eq!(keyboard_at(&rt), Some(control(&rt, COMPUTERS)));
    assert_eq!(super::tab::press(&mut rt, Key::Tab), control(&rt, BACK));
    super::tab::press(&mut rt, Key::Enter);
    assert!(shows(&rt, rules::LOCK_QUESTION));
    assert_eq!(keyboard_at(&rt), Some(control(&rt, NOT_ME)));
    assert!(written(&rt).is_empty());
    assert!(take_attempted().is_empty());
    assert!(!vault::status_requested(&rt.state));
}

#[test]
fn recovery_lock_only_wrong_entry_offers_computers_and_no_pair_offers_nothing() {
    let mut rt = question();
    rt.update(|s, _| area::sample_vault_recovery(s, &status("wrong-entry")));
    until(&mut rt, |rt| shows(rt, rules::LOCK_WRONG));
    assert!(labelled(&rt, "Open Computers").is_some());
    assert!(boxed(&rt, YES).is_none());
    assert!(boxed(&rt, BACK).is_none());
    assert!(!shows(&rt, rules::LOCK_STILL_OPENS));
    rt.update(|s, _| area::sample_vault_recovery(s, &status("no-pair")));
    until(&mut rt, |rt| {
        shows(
            rt,
            "The entry in your cloud backup doesn’t match your recovery key. Nothing changes on this computer.",
        )
    });
    for id in [YES, NOT_ME, BACK, COMPUTERS] {
        assert!(
            boxed(&rt, id).is_none(),
            "{id} must not be offered without a pair"
        );
    }
    rt.update(|s, _| area::sample_vault_recovery(s, &status("wrong-entry")));
    until(&mut rt, |rt| shows(rt, rules::LOCK_WRONG));
    tab_to(&mut rt, COMPUTERS);
    super::tab::press(&mut rt, Key::Enter);
    assert!(
        rt.state
            .shown_panes(FIRST)
            .iter()
            .any(|(_, kind)| *kind == Component::Computers)
    );
    assert!(written(&rt).is_empty());
    assert!(take_attempted().is_empty());
}

#[test]
fn recovery_lock_stale_press_is_not_retargeted_to_another_entry_for_the_same_key() {
    let mut rt = question();
    let [x, y, w, h] = boxed(&rt, YES).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.01);
    let mut next = scenes::recovery_lock::reply("question");
    next["result"]["recovery_lock_waiting"]["entry_sha256"] = json!("d".repeat(64));
    rt.update(|s, _| area::sample_vault_recovery(s, &serde_json::to_vec(&next).unwrap()));
    settle(&mut rt, 3);
    rt.pointer_up(x, y);
    settle(&mut rt, 2);
    assert!(written(&rt).is_empty());
    assert!(take_attempted().is_empty());
    // The replacement is actionable, but only on a fresh press.
    rt.update(|s, _| gate_later(s, 1.));
    press(&mut rt, YES);
    assert_eq!(
        written(&rt),
        [
            json!({"method": "recovery.lock_confirm", "params": next["result"]["recovery_lock_waiting"]})
        ]
    );
}

#[test]
fn recovery_lock_assistive_press_uses_only_the_vault_check_and_never_switches_entries() {
    use rune::accesskit::Action;
    let mut rt = question();
    let key = control(&rt, YES);
    let mut next = scenes::recovery_lock::reply("question");
    next["result"]["recovery_lock_waiting"]["entry_sha256"] = json!("d".repeat(64));
    // The accessible tree still has the old pair when the press arrives.
    rt.update(|s, _| area::sample_vault_recovery(s, &serde_json::to_vec(&next).unwrap()));
    assert!(rt.accessibility_action(&key, Action::Click, None));
    rt.frame(0.);
    assert!(written(&rt).is_empty());
    assert!(take_attempted().is_empty());

    assert!(rt.accessibility_action(&key, Action::Click, None));
    until(&mut rt, |rt| !written(rt).is_empty());
    let _ = rt.accessibility_action(&key, Action::Click, None);
    settle(&mut rt, 3);
    assert_eq!(
        written(&rt),
        [
            json!({"method": "recovery.lock_confirm", "params": next["result"]["recovery_lock_waiting"]})
        ]
    );
    assert_eq!(take_authorized().len(), 1);
}

#[test]
fn recovery_lock_waits_in_place_and_success_restores_the_usual_card() {
    let mut rt = question();
    let above = ["head", "storage"].map(|id| boxed(&rt, id).expect("above Recovery"));
    let key = control(&rt, YES);
    let seen = waiting::observe(
        &mut rt,
        &key,
        |rt| !written(rt).is_empty(),
        |rt| {
            rt.update(|s, tx| vault::answer_lock(s, tx, Ok(serde_json::to_vec(&json!({"result": {"recovery_key_id": scenes::recovery_lock::account_key()}})).unwrap())));
            assert!(vault::status_requested(&rt.state));
            rt.update(|s, tx| vault::answer_status(s, tx, Ok(status("after-yes"))));
        },
        |rt| shows(rt, &rules::sealed()),
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    assert!(boxed(&rt, YES).is_none());
    assert_eq!(
        above,
        ["head", "storage"].map(|id| boxed(&rt, id).expect("above Recovery"))
    );
    let expected =
        scenes::recovery_lock::reply("question")["result"]["recovery_lock_waiting"].clone();
    assert_eq!(
        written(&rt),
        [json!({"method": "recovery.lock_confirm", "params": expected})]
    );
    let authorized = take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(authorized[0].kind, "recovery.lock_confirm");
    assert_eq!(
        authorized[0].target,
        expected["recovery_key_id"].as_str().unwrap()
    );
    assert_eq!(
        serde_json::from_str::<Value>(&authorized[0].choice).unwrap(),
        json!({
            "entry_sha256": expected["entry_sha256"], "ending_recovery_keys": [], "also_opens": true
        })
    );
}

#[test]
fn recovery_lock_renders_each_question_and_rejects_a_press_from_before_a_key_would_end() {
    use rune::accesskit::Action;
    let mut rt = question();
    let key = control(&rt, YES);
    assert!(shows(&rt, rules::LOCK_DETAILS));

    let ending = scenes::recovery_lock::reply("ends-key");
    let ending_ids = ending["result"]["recovery_opens_with"].clone();
    let pair = ending["result"]["recovery_lock_waiting"].clone();
    assert_eq!(
        pair,
        scenes::recovery_lock::reply("question")["result"]["recovery_lock_waiting"]
    );
    // The pair is unchanged, but accepting it no longer keeps the earlier key.
    rt.update(|s, _| area::sample_vault_recovery(s, &serde_json::to_vec(&ending).unwrap()));
    assert!(rt.accessibility_action(&key, Action::Click, None));
    until(&mut rt, |rt| shows(rt, rules::LOCK_DETAILS_ENDS_KEY));
    assert!(written(&rt).is_empty());
    assert!(take_attempted().is_empty());
    assert!(rt.elements().iter().any(|e| {
        e.test_id.as_deref() == Some(YES)
            && e.description.as_ref().is_some_and(|words| {
                words.contains("Your earlier 24 words then no longer open it.")
            })
    }));

    let mut unknown = ending.clone();
    unknown["result"]
        .as_object_mut()
        .unwrap()
        .remove("recovery_opens_with");
    rt.update(|s, _| area::sample_vault_recovery(s, &serde_json::to_vec(&unknown).unwrap()));
    until(&mut rt, |rt| shows(rt, rules::LOCK_DETAILS_NO_TOO));
    assert!(boxed(&rt, YES).is_some());
    rt.update(|s, _| area::sample_vault_recovery(s, &serde_json::to_vec(&ending).unwrap()));
    until(&mut rt, |rt| shows(rt, rules::LOCK_DETAILS_ENDS_KEY));
    assert!(rt.accessibility_action(&key, Action::Click, None));
    until(&mut rt, |rt| !written(rt).is_empty());
    let allowed = take_authorized();
    assert_eq!(allowed.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&allowed[0].choice).unwrap(),
        json!({
            "entry_sha256": pair["entry_sha256"], "ending_recovery_keys": ending_ids, "also_opens": false
        })
    );
    assert_eq!(
        written(&rt),
        [json!({"method": "recovery.lock_confirm", "params": pair})]
    );
}

#[test]
fn recovery_lock_card_order_and_tab_order_hold_at_narrow_width() {
    for width in [838., 1400.] {
        let mut rt = window_of((width, 900.));
        rt.update(|s, _| scenes::recovery_lock::show(s, "question"));
        until(&mut rt, |rt| boxed(rt, "runs").is_some());
        let tops =
            ["storage", "recovery", "computers", "runs"].map(|id| boxed(&rt, id).unwrap()[1]);
        assert!(
            tops.windows(2).all(|pair| pair[0] < pair[1]),
            "card order at {width}: {tops:?}"
        );
        let [x, _, w, _] = boxed(&rt, "recovery").unwrap();
        for id in [YES, NOT_ME] {
            let [left, _, wide, _] = boxed(&rt, id).unwrap();
            assert!(
                left >= x && left + wide <= x + w,
                "{id} fits the card at {width}"
            );
        }
        super::tab::enter(&mut rt);
        tab_to(&mut rt, YES);
        assert_eq!(super::tab::press(&mut rt, Key::Tab), control(&rt, NOT_ME));
    }
}

#[test]
fn recovery_lock_changed_or_lost_reply_reads_status_and_never_resends() {
    let answers = [
        refusal("lock_entry_changed"),
        Err(CallError::OutcomeUnknown("lost reply".into())),
    ];
    for (index, answer) in answers.into_iter().enumerate() {
        let mut rt = question();
        tab_to(&mut rt, YES);
        super::tab::press(&mut rt, Key::Enter);
        assert_eq!(written(&rt).len(), 1);
        assert_eq!(take_authorized().len(), 1);
        assert_eq!(take_attempted().len(), 1);
        assert!(!vault::status_requested(&rt.state));
        if index == 1 {
            // A read already on its way when the reply is lost cannot settle
            // what the write did. Take a new reading after that one returns.
            rt.update(area::reread_vault_recovery);
        }
        rt.update(|s, tx| vault::answer_lock(s, tx, answer));
        assert!(vault::status_requested(&rt.state));
        let mut next = scenes::recovery_lock::reply("question");
        next["result"]["recovery_lock_waiting"]["entry_sha256"] = json!("d".repeat(64));
        if index == 0 {
            rt.update(|s, tx| vault::answer_status(s, tx, Ok(serde_json::to_vec(&next).unwrap())));
            until(&mut rt, |rt| {
                rt.elements()
                    .iter()
                    .any(|e| e.test_id.as_deref() == Some(YES) && !e.disabled)
            });
        } else {
            rt.update(|s, tx| vault::answer_status(s, tx, Ok(status("wrong-entry"))));
            assert!(vault::status_requested(&rt.state));
            assert!(area::confirming_vault_lock(&rt.state).is_some());
            rt.update(|s, tx| vault::answer_status(s, tx, Ok(status("no-pair"))));
            until(&mut rt, |rt| shows(rt, rules::LOCK_NO_PAIR));
            assert!(boxed(&rt, YES).is_none());
        }
        assert_eq!(written(&rt).len(), 1);
        assert!(take_attempted().is_empty());
        assert!(!vault::status_requested(&rt.state));
        if index == 0 {
            rt.update(|s, _| gate_later(s, 1.));
            press(&mut rt, YES);
            assert_eq!(
                written(&rt)[1]["params"],
                next["result"]["recovery_lock_waiting"]
            );
        }
    }
}

#[test]
fn recovery_lock_declined_leaves_the_question_and_does_not_read_or_send_again() {
    let mut rt = question();
    press(&mut rt, YES);
    assert_eq!(written(&rt).len(), 1);
    rt.update(|s, tx| vault::answer_lock(s, tx, refusal("approval_declined")));
    settle(&mut rt, 3);
    assert_shows(
        &rt,
        &[
            rules::LOCK_QUESTION,
            rules::LOCK_DETAILS,
            rules::LOCK_CONFIRM,
            rules::LOCK_NOT_ME,
        ],
    );
    assert_eq!(keyboard_at(&rt), Some(control(&rt, YES)));
    assert!(!vault::status_requested(&rt.state));
    assert_eq!(written(&rt).len(), 1);
    assert_eq!(take_authorized().len(), 1);
}
