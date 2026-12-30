//! A Fonso's own request for a secret (fixtures/grant-card-alternatives-v1.1),
//! allowed for longer through the window's own grant driver: the duration
//! picks one of the card's prepared records, and one press asks the person
//! once and sends that record's one signature, or nothing at all.

use alfonso_approval_key::CheckOutcome;

use super::lost::GET;
use super::served::{answered_here, closes, idle, list_of, list_reply, review_of, settle_gate};
use super::signing::{Prompt, prompt};
use super::*;

/// A second after the card was filed.
const AT: i64 = 1_800_000_001_000;
const HOUR: &str = "16161616161616161616161616161616";
const LASTING: &str = "23232323232323232323232323232323";
const WORKERS: &str = "24242424242424242424242424242424";
const FEATURES: [&str; 4] = [
    "grant-card",
    "grant-card-groups",
    "grant-card-secrets",
    "grant-card-alternatives",
];
const ALLOW: &str = "option-1";
const DECLINE: &str = "option-2";
const BOX: &str = "vault-also-workers";
const DURATIONS: [&str; 4] = ["Once", "For an hour", "For a day", "Until you revoke it"];

#[test]
fn a_paired_file_question_answers_for_the_folder_selected_on_its_card() {
    use alfonso_core::wire::consent::folder_choice::sample;
    let card = sample::card(true, sample::PathStyle::Windows);
    let (mut w, a, _) = review_of(sample::NOW, &list_of(&card));
    w.linked();
    a.reply_when(
        ANSWER,
        json!({}),
        answered_here(&card, sample::WIDER, sample::NOW),
    );
    let key = "folder-choice-answer";
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while !w
        .rt
        .elements()
        .iter()
        .any(|el| el.key.as_deref() == Some(key) && !el.disabled && !el.exiting)
    {
        assert!(
            Instant::now() < deadline,
            "the paired folder chooser never became ready"
        );
        w.rt.frame(0.01);
    }
    assert!(w.rt.accessibility_action("folder-piece-5", rune::accesskit::Action::Click, None));
    w.rt.frame(0.);
    // Nothing checks who it is, so the first press only readies the answer.
    super::keys::physical_number(&mut w, '2');
    assert!(answers(&a).is_empty());
    super::keys::physical_number(&mut w, '2');
    closes(
        &mut w,
        "the accepted folder choice closes the paired review",
    );
    assert_eq!(answers(&a)[0]["choiceId"], sample::WIDER);
}

fn recorded() -> Value {
    let mut suite: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/grant-card-alternatives-v1.1/cases.json"
    ))
    .unwrap();
    suite["served"]["get"]["reply"]["result"].take()
}

/// The recorded card open with `duration` picked, its Allow drawn from the
/// record behind it, and every check held open.
fn picking(duration: &str) -> (Window, Arc<Recorder>, Prompt) {
    let record = recorded();
    let (mut w, a, _) = review_of(AT, &list_of(&record));
    w.linked();
    a.reply(GET, serde_json::to_vec(&json!({"result": record})).unwrap());
    let prompt = prompt(&mut w);
    pick(&mut w, &format!("vault-duration-{duration}"));
    let _ = crate::gate::take_authorized();
    (w, a, prompt)
}

/// Presses a duration or the box, and waits until Allow is offered again for
/// what is picked now.
fn pick(w: &mut Window, key: &str) {
    let before = drawn(w.state()).and_then(|drawn| drawn.allow);
    press(w, key);
    w.until("Allow for the new pick", |s| {
        drawn(s).is_some_and(|drawn| drawn.allow.is_some() && drawn.allow != before)
    });
    w.rt.frame(1.);
    w.rt.frame(0.);
}

/// The record picked now; none while no record is behind what is picked.
fn picked(s: &App) -> Option<String> {
    let Some(Dialog::Ask(opened)) = &*s.windows.first().dialog else {
        panic!("the card is open")
    };
    let (id, by_person) = opened.offered_record(s).unwrap();
    by_person.then(|| id.to_owned())
}

fn asked(w: &mut Window, prompt: &Prompt) {
    w.until("the one check", |s| {
        prompt.asked() == 1 && drawn(s).is_some_and(|drawn| drawn.status == Some(Status::Waiting))
    });
    w.rt.frame(0.);
}

fn duration_rects(w: &Window) -> [[f32; 4]; 4] {
    DURATIONS.map(|name| rect_of(&w.rt, &format!("vault-duration-{name}")).unwrap())
}

fn answer_rects(w: &Window) -> [[f32; 4]; 2] {
    [ALLOW, DECLINE].map(|key| rect_of(&w.rt, key).unwrap_or_else(|| panic!("{key} is missing")))
}

/// A review can already take a press on the first frame after a pick.
/// Check the visible surface at that point, not just the picked id or
/// the final frame after any transitions have finished.
#[test]
fn the_visible_duration_matches_the_first_answer_that_can_be_signed() {
    let record = recorded();
    let (mut w, a, _) = review_of(AT, &list_of(&record));
    w.linked();
    a.reply(GET, serde_json::to_vec(&json!({"result": record})).unwrap());
    let prompt = prompt(&mut w);
    w.until("the first choice is ready", |s| {
        drawn(s).is_some_and(|d| d.allow.is_some())
    });
    w.rt.frame(1.);
    let mut pictures = crate::screen_tests::gpu::Pictures::sized(1200, 900);
    let mut colors = |w: &mut Window, name: &str| {
        let rgba = pictures.capture(&mut w.rt);
        if let Some(dir) = std::env::var_os("ALFONSO_PICK_CAPTURE") {
            let path = std::path::Path::new(&dir).join(format!("{name}.png"));
            rune::render::write_png(&path, 1200, 900, &rgba).unwrap();
        }
        duration_rects(w).map(|[x, y, _, h]| {
            let i = 4 * ((y + h / 2.) as usize * 1200 + (x + 5.) as usize);
            rgba[i..i + 3].to_vec()
        })
    };
    let initial = colors(&mut w, "before");
    assert_ne!(initial[0], initial[3]);
    press(&mut w, "vault-duration-Until you revoke it");
    w.until("the lasting permission can be signed", |s| {
        drawn(s).is_some_and(|d| d.allow.is_some() && d.record.as_deref() == Some(LASTING))
    });
    w.rt.frame(0.);
    assert_eq!(picked(w.state()).as_deref(), Some(LASTING));
    let ready = colors(&mut w, "ready");
    let choice = format!("grant:{LASTING}");
    a.reply_when(ANSWER, json!({}), answered_here(&record, &choice, AT));
    let _ = crate::gate::take_authorized();
    super::keys::physical_number(&mut w, '1');
    asked(&mut w, &prompt);
    assert!(answers(&a).is_empty());
    prompt.answer(CheckOutcome::Approved);
    closes(&mut w, "the simulated answer closes the review");
    let sent = answers(&a);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["choiceId"], choice);
    assert_eq!(sent[0]["grantSignatures"][0]["grant_id"], LASTING);
    assert_eq!(prompt.asked(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert_eq!(
        ready[3], initial[0],
        "the lasting permission was signed while a different duration looked selected: {ready:?}"
    );
    assert_eq!(ready[0], initial[3]);
}

/// The card with an hour that starts at the approval, open with the hour
/// picked and ready to sign. A watch shows the card; only the later read from
/// the computer that filed it can supply the clock the hour starts by.
fn show_hour(w: &mut Window, origin: Option<&str>, record: &Value) {
    let at = record["servedAtMs"].as_i64().unwrap();
    w.rt.update(|s, _| {
        s.test_clock.as_ref().unwrap().set(at);
        s.model.now = at;
        // A plain Decline is bound to the watch that delivered this card, so
        // the card has to come over the live connection.
        let generation = match origin {
            Some(machine) => number(s, machine),
            None => s.data.sign_ins_transport_epoch.expect("local connection"),
        };
        s.data
            .approvals
            .apply_served(origin, Some(generation), Update::All(vec![decode(record)]));
        sync_asks(s);
    });
    w.linked();
    settle_gate(w);
    w.open(record["elicitationId"].as_str().unwrap());
    // Registration changes the footer's height and so moves the choices.
    w.until("the first choice can be signed", |s| {
        drawn(s).is_some_and(|d| d.allow.is_some())
    });
    w.rt.frame(0.);
    let id = record["grant"]["hour"]["grant_id"].as_str().unwrap();
    press(w, "vault-duration-For an hour");
    w.until("the hour can be signed", |s| {
        picked(s).as_deref() == Some(id)
            && drawn(s).is_some_and(|d| d.allow.is_some() && d.record.as_deref() == Some(id))
    });
    w.rt.frame(0.);
    assert!(rect_of(&w.rt, BOX).is_none());
    // The picked record owns only Allow. Decline belongs to the card.
    assert!(drawn(w.state()).is_some_and(|d| d.decline.is_none()));
    let _ = crate::gate::take_authorized();
}

fn check_hour(w: &Window, record: &Value, sent: &[Value]) {
    let [answer] = sent else {
        panic!("expected one answer")
    };
    let hour = record["grant"]["hour"]["grant_id"].as_str().unwrap();
    assert_eq!(answer["choiceId"], format!("grant:{hour}"));
    let features = answer["clientFeatures"].as_array().unwrap();
    assert!(features.contains(&json!("grant-hour")));
    let at = answer["issuedAtMs"].as_i64().unwrap();
    assert!(at >= record["servedAtMs"].as_i64().unwrap());
    assert!(at < record["expiresAtMs"].as_i64().unwrap());
    let [signature] = answer["grantSignatures"].as_array().unwrap().as_slice() else {
        panic!("expected one signature")
    };
    assert_eq!(signature["grant_id"], hour);
    assert_eq!(signature["signer"], w.approval.as_str());
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

/// How a test answers the card with the hour picked.
#[derive(Clone, Copy, PartialEq)]
enum HourAnswer {
    Click,
    Number,
    Decline,
}

/// Answers the open card, with the computer's confirmation for an Allow. A
/// Decline takes two presses and no confirmation.
fn answer_hour(w: &mut Window, prompt: &Prompt, how: HourAnswer, sent: impl Fn() -> usize) {
    match how {
        HourAnswer::Click => press(w, ALLOW),
        HourAnswer::Number => super::keys::physical_number(w, '1'),
        HourAnswer::Decline => {
            press(w, DECLINE);
            w.rt.frame(0.6);
            assert!(crate::gate::take_authorized().is_empty());
            press(w, DECLINE);
            closes(w, "the declined card closes");
            assert_eq!(prompt.asked(), 0);
            return;
        }
    }
    asked(w, prompt);
    assert_eq!(sent(), 0);
    prompt.answer(CheckOutcome::Approved);
    closes(w, "the hour given closes the review");
    assert_eq!(prompt.asked(), 1);
}

fn check_answered(w: &Window, record: &Value, how: HourAnswer, sent: &[Value]) {
    if how != HourAnswer::Decline {
        return check_hour(w, record, sent);
    }
    let [answer] = sent else {
        panic!("expected one decline")
    };
    assert_eq!(answer["choiceId"], "decline");
    assert_eq!(answer["elicitationId"], record["elicitationId"]);
    assert!(answer.get("grantSignatures").is_none());
    assert!(answer.get("issuedAtMs").is_none());
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

fn hour_cards() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../../fixtures/grant-hour-v1/key-card.json"
    ))
    .unwrap()
}

#[test]
fn an_hour_from_the_approval_is_answered_once_on_the_paired_computer() {
    let suite = hour_cards();
    let case = &suite["paired-desktop"];
    let record = &case["get"]["reply"]["result"];
    for how in [HourAnswer::Click, HourAnswer::Number, HourAnswer::Decline] {
        let (mut w, a, _) = Window::paired(false);
        a.reply(LIST, list_of(record));
        a.reply(GET, serde_json::to_vec(&case["get"]["reply"]).unwrap());
        let reply = if how == HourAnswer::Decline {
            answered_here(record, "decline", record["servedAtMs"].as_i64().unwrap())
        } else {
            let mut reply = case["answer"]["reply"].clone();
            reply["result"]["elicitation"]["answeredDevice"] = json!(TEST_DEVICE_FINGERPRINT);
            serde_json::to_vec(&reply).unwrap()
        };
        a.reply_when(ANSWER, json!({}), reply);
        let prompt = prompt(&mut w);
        show_hour(&mut w, Some(A), record);
        answer_hour(&mut w, &prompt, how, || answers(&a).len());
        check_answered(&w, record, how, &answers(&a));
    }
}

#[test]
fn an_hour_from_the_approval_is_answered_once_on_this_computer() {
    use super::super::flow_keys::{described, here};
    let suite = hour_cards();
    let case = &suite["local-desktop"];
    let record = &case["get"]["reply"]["result"];
    // The local service credits the operator app, not a paired device, for
    // Decline. Replay its recorded reply for this card.
    let other_choices: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/grant-hour-v1/key-card-other-choices.json"
    ))
    .unwrap();
    let declined = &other_choices["local-desktop"]["decline"]["answer"]["reply"];
    let runtime = daemon_runtime();
    for how in [HourAnswer::Click, HourAnswer::Number, HourAnswer::Decline] {
        let mut w = Window::new();
        let reply = if how == HourAnswer::Decline {
            declined
        } else {
            &case["answer"]["reply"]
        };
        let daemon = StatusService::with_replies(
            &runtime,
            json!({"registered":true,"fingerprint":w.approval,"registered_at_ms":100}),
            vec![
                (LIST, list_of(record)),
                (GET, serde_json::to_vec(&case["get"]["reply"]).unwrap()),
                (ANSWER, serde_json::to_vec(reply).unwrap()),
            ],
        );
        let epoch = here(&mut w, &daemon, "11111111111111111111111111111111");
        described(&mut w, epoch, "22222222222222222222222222222222");
        let prompt = prompt(&mut w);
        show_hour(&mut w, None, record);
        answer_hour(&mut w, &prompt, how, || daemon.asked(ANSWER));
        check_answered(&w, record, how, &daemon.params(ANSWER));
    }
}

#[test]
fn the_saved_key_answers_keep_their_rectangles_while_the_review_is_read() {
    const MACHINE: &str = "10000000000000000000000000000000";
    let record = recorded();
    let runtime = daemon_runtime();
    let mut w = Window::new();
    let daemon = StatusService::with_replies(
        &runtime,
        json!({"registered": true, "fingerprint": w.approval, "registered_at_ms": 100}),
        vec![(LIST, list_of(&record))],
    );
    let epoch = daemon.consumer.current_epoch();
    let home_read = Rc::new(Cell::new(None));
    let read = home_read.clone();
    w.rt.update(|s, _| {
        install_local(s, &daemon);
        report(s, epoch);
        s.test_clock.as_ref().unwrap().set(AT);
        s.model.now = AT;
        s.panes.ask_dialog.set_test_vault_home_read(move |serial| {
            read.set(Some(serial));
            None
        });
        s.data
            .approvals
            .apply_served(None, Some(epoch), Update::All(vec![decode(&record)]));
        sync_asks(s);
    });
    w.linked();
    settle_gate(&mut w);
    w.open("el_1");
    w.rt.frame(0.);
    let durations = duration_rects(&w);
    let answers_at_open = answer_rects(&w);

    w.until("the vault home read is held", |_| home_read.get().is_some());
    w.rt.update(|s, _| {
        s.data
            .approval_keys
            .shared_description(Some((epoch, MACHINE.into())));
    });
    w.rt.frame(0.);
    assert_eq!(duration_rects(&w), durations);
    assert_eq!(answer_rects(&w), answers_at_open);
    assert!(
        w.rt.elements()
            .iter()
            .any(|row| { row.key.as_deref() == Some(ALLOW) && row.disabled && !row.exiting })
    );
    press(&mut w, ALLOW);
    assert_eq!(daemon.asked(ANSWER), 0);

    let home = json!({"result":{"mode":"fleet", "home":true, "home_member_id":null,
        "desktop_approval":{"mode":"confirm", "device_fingerprint":MACHINE}}});
    w.rt.update(|s, _| {
        s.data
            .vault_home_replies
            .push(crate::source::VaultHomeReply {
                serial: home_read.get().unwrap(),
                home: alfonso_core::wire::vault_cards::home::decode(
                    &serde_json::to_vec(&home).unwrap(),
                ),
            });
    });
    w.rt.frame(0.);
    assert_eq!(duration_rects(&w), durations);
    assert_eq!(answer_rects(&w), answers_at_open);

    press(&mut w, "vault-duration-For an hour");
    assert_eq!(duration_rects(&w), durations);
    assert_eq!(answer_rects(&w), answers_at_open);
    w.until("Allow for the hour record", |s| {
        drawn(s).is_some_and(|d| d.allow.is_some() && d.record.as_deref() == Some(HOUR))
    });
    assert_eq!(duration_rects(&w), durations);
    assert_eq!(answer_rects(&w), answers_at_open);

    pick(&mut w, "vault-duration-Until you revoke it");
    assert_eq!(duration_rects(&w), durations);
    assert!(rect_of(&w.rt, BOX).is_some());
    for (before, after) in answers_at_open.into_iter().zip(answer_rects(&w)) {
        assert_eq!(
            [before[0], before[2], before[3]],
            [after[0], after[2], after[3]]
        );
        assert!(
            after[1] > before[1],
            "the new checkbox pushes only the answers down"
        );
    }
    assert_eq!(daemon.asked(ANSWER), 0);
}

#[test]
fn returning_to_a_review_rechecks_a_locked_store_once() {
    use alfonso_approval_key::{KeyKind, memory::Failure};
    use alfonso_core::panes::approval_key::KeyState;

    let (mut w, a, _) = Window::paired(false);
    let store::Opener::Memory(memory, ..) = keys(w.state()).opener.clone() else {
        panic!("a memory key store")
    };
    w.list(Some(A), &[ID]);
    memory
        .fail_next(&store::slot(), KeyKind::Approval, Failure::FindUnavailable)
        .unwrap();
    w.rt.update(|s, _| s.data.approval_keys.test_look());
    assert_eq!(keys(w.state()).key, KeyState::Unknown);

    memory
        .fail_next(&store::slot(), KeyKind::Approval, Failure::FindUnavailable)
        .unwrap();
    w.open(ID);
    w.until("one unsuccessful look on opening", |s| {
        keys(s).looks_started == 1 && !keys(s).key_lookup_pending()
    });
    assert_eq!(keys(w.state()).key, KeyState::Unknown);
    assert!(drawn(w.state()).is_none_or(|d| d.allow.is_none()));
    for _ in 0..8 {
        w.rt.frame(0.);
        assert_eq!(
            keys(w.state()).looks_started,
            1,
            "drawing does not retry the look"
        );
    }

    w.rt.update(|s, tx| crate::windows::focus(s, false, tx));
    w.rt.update(|s, tx| crate::windows::focus(s, true, tx));
    w.until("Allow after the store unlocks", |s| {
        drawn(s).is_some_and(|d| d.allow.is_some())
    });
    assert_eq!(keys(w.state()).looks_started, 2);
    assert!(answers(&a).is_empty());
}

/// Each longer choice asks the person once and sends one answer: the choice's
/// ID, and exactly the one signature of its record.
#[test]
fn a_longer_duration_asks_once_and_sends_its_records_one_signature() {
    for (duration, workers, grant_id) in [
        ("For an hour", false, HOUR),
        ("Until you revoke it", false, LASTING),
        ("Until you revoke it", true, WORKERS),
    ] {
        let (mut w, a, prompt) = picking(duration);
        assert_eq!(rect_of(&w.rt, BOX).is_some(), grant_id != HOUR);
        if workers {
            assert_eq!(picked(w.state()).as_deref(), Some(LASTING));
            pick(&mut w, BOX);
        }
        assert_eq!(picked(w.state()).as_deref(), Some(grant_id));
        let choice = format!("grant:{grant_id}");
        a.reply_when(ANSWER, json!({}), answered_here(&recorded(), &choice, AT));
        press(&mut w, ALLOW);
        asked(&mut w, &prompt);
        assert!(answers(&a).is_empty(), "nothing is sent before the check");
        assert!(rect_of(&w.rt, ALLOW).is_some(), "Allow keeps its place");
        prompt.answer(CheckOutcome::Approved);
        closes(&mut w, "the accepted answer closes the card");
        idle(&mut w);
        assert_eq!(prompt.asked(), 1, "{duration}");
        let sent = answers(&a);
        let [answer] = &sent[..] else {
            panic!("one answer: {sent:?}")
        };
        assert_eq!(answer["choiceId"], choice.as_str());
        assert_eq!(answer["clientFeatures"], json!(FEATURES));
        assert_eq!(answer.as_object().unwrap().len(), 4, "{answer}");
        let [signed] = &answer["grantSignatures"].as_array().unwrap()[..] else {
            panic!("one signature: {answer}")
        };
        assert_eq!(signed["grant_id"], grant_id);
        assert_eq!(signed["signer"], w.approval.as_str());
        let spent = crate::gate::take_authorized();
        assert_eq!(spent.len(), 1, "one press spent");
        assert!(spent[0].choice.contains(grant_id), "{:?}", spent[0]);
    }
}

/// While the person is asked nothing on the card can change what they are
/// asked about, and turning the check down sends nothing and leaves the card
/// as it was.
#[test]
fn a_check_turned_down_sends_nothing_and_leaves_the_pick() {
    let (mut w, a, prompt) = picking("For an hour");
    press(&mut w, ALLOW);
    asked(&mut w, &prompt);
    press(&mut w, "vault-duration-Once");
    prompt.answer(CheckOutcome::CancelledOrDeclined);
    w.until("Allow again", |s| {
        drawn(s).is_some_and(|drawn| drawn.allow.is_some())
    });
    idle(&mut w);
    assert!(answers(&a).is_empty());
    assert!(rect_of(&w.rt, ALLOW).is_some());
    assert_eq!(picked(w.state()).as_deref(), Some(HOUR));
}

/// A card that changed while the person was asked sends nothing.
#[test]
fn a_card_that_changed_during_the_check_sends_nothing() {
    let (mut w, a, prompt) = picking("For an hour");
    press(&mut w, ALLOW);
    asked(&mut w, &prompt);
    let mut changed = recorded();
    changed["expiresAtMs"] = json!(1_800_000_200_000_i64);
    let changed = list_of(&changed);
    w.rt.update(|s, _| {
        list_reply(s, Some(A), &changed);
    });
    prompt.answer(CheckOutcome::Approved);
    idle(&mut w);
    assert!(answers(&a).is_empty());
}

/// A card whose options and records don't belong together says that it can't be
/// checked, and takes only the plain Decline.
#[test]
fn an_unreadable_card_takes_only_its_decline() {
    let mut record = recorded();
    record["options"][0]["id"] = json!("week");
    let (mut w, a, _) = review_of(AT, &list_of(&record));
    let prompt = prompt(&mut w);
    a.reply_when(ANSWER, json!({}), answered_here(&record, "decline", AT));
    w.until("only Decline", |s| {
        drawn(s).is_some_and(|drawn| drawn.allow.is_none() && drawn.decline.is_some())
    });
    settle_gate(&mut w);
    assert!(rect_of(&w.rt, "permission-unreviewable").is_some());
    assert!(rect_of(&w.rt, ALLOW).is_none());
    assert!(rect_of(&w.rt, "permission-answer-1").is_none());
    press(&mut w, "permission-answer-2");
    closes(&mut w, "the declined card closes");
    assert_eq!(prompt.asked(), 0);
    let sent = answers(&a);
    assert_eq!(
        sent,
        [json!({
            "elicitationId": "el_1",
            "choiceId": "decline",
            "clientFeatures": FEATURES,
        })]
    );
}
