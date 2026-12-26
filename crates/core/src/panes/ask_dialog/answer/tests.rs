use std::time::Duration;

use super::*;
use crate::wire::asks::{answer_params, clarify_params};

#[test]
fn a_number_is_taken_only_inside_its_range_and_on_its_step() {
    assert_eq!(
        number_value("15", 5., 60., true, Some(5.)),
        Ok(serde_json::json!(15))
    );
    assert!(
        number_value("17", 5., 60., true, Some(5.))
            .unwrap_err()
            .contains("step of 5")
    );
    assert!(
        number_value("65", 5., 60., true, Some(5.))
            .unwrap_err()
            .contains("from 5 to 60")
    );
    assert!(
        number_value("7.5", 5., 60., true, None)
            .unwrap_err()
            .contains("whole")
    );
    assert!(number_value("soon", 0., 1., false, None).is_err());
    assert_eq!(
        number_value("0.75", 0., 1., false, Some(0.25)),
        Ok(serde_json::json!(0.75))
    );
}

#[test]
fn an_own_words_answer_is_trimmed_and_held_to_cores_limits() {
    assert_eq!(
        own_answer("  Ship on both \n"),
        Ok(serde_json::json!({"own": "Ship on both"}))
    );
    assert!(own_answer(" \n\t ").is_err(), "blank words were taken");
    let longest = "x".repeat(OWN_MAX);
    assert_eq!(
        own_answer(&longest),
        Ok(serde_json::json!({"own": longest}))
    );
    let over = own_answer(&"é".repeat(OWN_MAX + 1)).unwrap_err();
    assert!(over.contains("201"), "{over}");
}

// A first press readies; only a second press on the same thing acts, and a
// press that doesn't count, or a dialog that can't act, does nothing.
#[test]
fn an_option_or_dismiss_acts_only_on_a_second_press_that_counts() {
    assert!(readies(None, Armed::Option(0)));
    assert!(readies(Some(Armed::Option(1)), Armed::Option(0)));
    assert!(readies(Some(Armed::Dismiss), Armed::Option(0)));
    assert!(!readies(Some(Armed::Option(0)), Armed::Option(0)));
    assert!(!readies(Some(Armed::Dismiss), Armed::Dismiss));
    assert!(counts(Press::Direct, true));
    assert!(counts(Press::Assistive, true));
    assert!(
        !counts(Press::Refused, true),
        "a double click's second click"
    );
    assert!(!counts(Press::Direct, false), "a dialog that can't act");
    assert_eq!(ARMED_FOR, Duration::from_secs(4));
}

#[test]
fn each_send_names_to_the_gate_what_the_person_saw() {
    assert_eq!(answering("ask_1", "Ship").kind, "ask.answer");
    assert_eq!(answering("ask_1", "Ship").choice, "Ship");
    let mut answers = serde_json::Map::new();
    answers.insert("q1".into(), serde_json::json!(15));
    let form = answering_form("ask_1", &answers);
    assert_eq!(
        (form.kind, form.target.as_str(), form.choice.as_str()),
        ("ask.answer", "ask_1", r#"{"q1":15}"#)
    );
    assert_eq!(asking("ask_1", "Why?").kind, "ask.clarify");
    assert_eq!(asking("ask_1", "Why?").choice, "Why?");
    let dismiss = dismissing("ask_1");
    assert_eq!((dismiss.kind, dismiss.choice.as_str()), ("ask.dismiss", ""));
}

// A send that left with no answer back is kept, and the next send goes as
// exactly that request, its time included, whatever the person typed or
// pressed since.
#[test]
fn a_kept_send_goes_again_unchanged() {
    let first = answer_params("ask_1", "Ship it", 1_000);
    let mut kept = None;
    let mut uploads = Vec::new();
    let send = ask_request(None, &[], &[], Op::CoreAskAnswer, first.clone());
    let mut lost = Refused::new("The link dropped");
    lost.maybe_sent = true;
    ask_failed(&mut kept, &mut uploads, send, &lost);
    assert_eq!(kept_answer(kept.as_ref()), Some("Ship it"));
    assert!(replaces_kept(kept.as_ref(), "Hold it"));
    assert!(!replaces_kept(kept.as_ref(), "Ship it"));
    assert!(!replaces_kept(None, "Hold it"));

    let later = answer_params("ask_1", "Something else", 9_000);
    let again = ask_request(kept.as_ref(), &[], &[], Op::CoreAskAnswer, later);
    assert_eq!(
        serde_json::to_vec(&again.params).unwrap(),
        serde_json::to_vec(&first).unwrap(),
        "the retry is not the kept send, byte for byte"
    );

    // A retry that never left (no link) keeps it; one Prefrontal answered
    // releases it.
    ask_failed(
        &mut kept,
        &mut uploads,
        again.clone(),
        &Refused::new("No link"),
    );
    assert!(kept.is_some(), "a retry that never left released the send");
    let mut answered = Refused::new("Prefrontal refused");
    answered.answered = true;
    ask_failed(&mut kept, &mut uploads, again, &answered);
    assert!(kept.is_none(), "an answered refusal kept the send");

    // A definite refusal of a first send keeps nothing to resend.
    let send = ask_request(
        None,
        &[],
        &[],
        Op::CoreAskClarify,
        clarify_params("ask_1", "Why?", 2),
    );
    ask_failed(&mut kept, &mut uploads, send, &answered);
    assert!(kept.is_none());

    // A question's send carries its words and the time it was first sent.
    let send = PhotoSend::new(
        Op::CoreAskClarify,
        clarify_params("ask_1", "Why?", 2_000),
        Vec::new(),
    );
    assert_eq!(
        (question_of(&send), question_at(&send)),
        (Some("Why?"), Some(2_000))
    );
}

#[test]
fn a_reply_settles_the_lists_and_the_drafts() {
    let thread = vec![ThreadEntry {
        who: "user".into(),
        text: "Why?".into(),
        at_ms: 1,
        attachments: Vec::new(),
        delivered_ms: None,
    }];
    assert_eq!(
        settles(true, &Ok(Some(thread.clone()))),
        (Listed::Thread(thread), Drafts::ClearField)
    );
    assert_eq!(
        settles(true, &Ok(None)),
        (Listed::Unchanged, Drafts::ClearField)
    );
    assert_eq!(settles(false, &Ok(None)), (Listed::Gone, Drafts::ForgetAsk));
    let mut over = Refused::new("This ask is no longer open.");
    over.closed = true;
    for question in [false, true] {
        assert_eq!(
            settles(question, &Err(over.clone())),
            (Listed::Gone, Drafts::KeepWriting)
        );
    }
    assert_eq!(
        settles(false, &Err(Refused::new("No"))),
        (Listed::Unchanged, Drafts::Failed)
    );
}

#[test]
fn an_outcome_closes_keeps_open_or_says_why() {
    let mut exchange = Exchange::default();
    assert!(exchange.can_act(false));
    assert!(!exchange.can_act(true), "a closed ask");
    exchange.start(true);
    assert!(
        !exchange.can_act(false),
        "a second send while one is on its way"
    );
    assert!(!exchange.looks_live(false));
    assert_eq!(exchange.landed(Ok(()), true), Landed::Closes);

    exchange.start(false);
    assert!(
        exchange.looks_live(false),
        "a question leaves the controls be"
    );
    assert_eq!(exchange.landed(Ok(()), false), Landed::QuestionTaken);

    let mut refused = Refused::new("Some answers can\u{2019}t be sent.");
    refused.questions = vec![("q1".into(), "Use a whole number.".into())];
    exchange.start(true);
    let Landed::TurnedAway(refused) = exchange.landed(Err(refused), true) else {
        panic!("a refusal was taken");
    };
    assert!(!exchange.sending, "the send is still shown on its way");
    assert_eq!(
        exchange.turned_away(refused),
        Turned {
            over: false,
            revised: false
        }
    );
    assert_eq!(
        exchange.failure.as_deref(),
        Some("Some answers can\u{2019}t be sent.")
    );
    assert_eq!(exchange.marked["q1"], "Use a whole number.");
    assert!(exchange.can_act(false), "the person can try again");

    let mut over = Refused::new("This ask is already answered.");
    over.closed = true;
    exchange.start(true);
    assert!(exchange.marked.is_empty() && exchange.failure.is_none());
    assert_eq!(
        exchange.turned_away(over),
        Turned {
            over: true,
            revised: false
        }
    );
    assert_eq!(
        exchange.over.as_deref(),
        Some("This ask is already answered.")
    );
    assert!(
        !exchange.can_act(false),
        "an ask that is over offers nothing"
    );
    assert!(!exchange.left_lists("Ended."), "already over");
}

// A form question an agent's edit left alone keeps what the person entered;
// a changed one starts at the recommendation, keeping the person's own words.
#[test]
fn an_edit_keeps_unchanged_fields_and_moves_own_words() {
    let question = |id: &str, title: &str| Question {
        id: id.into(),
        title: title.into(),
        subtitle: None,
        kind: QuestionKind::Text,
        recommended: None,
    };
    let before = Form {
        revision: 1,
        questions: vec![question("a", "First"), question("b", "Second")],
        earlier: Vec::new(),
    };
    let now = Form {
        revision: 2,
        questions: vec![question("b", "Second, reworded"), question("a", "First")],
        earlier: Vec::new(),
    };
    assert_eq!(
        carry_over(Some(&before), 2, &now),
        vec![Carry::Changed(Some(1)), Carry::Kept(0)]
    );
    let mut into = Entered::Text(String::new());
    assert!(move_own_words(&Entered::Text("My words".into()), &mut into));
    assert_eq!(into, Entered::Text("My words".into()));
    let mut choice = Entered::Choice(None, String::new());
    assert!(move_own_words(
        &Entered::Choice(Some(Pick::Own), "Mine".into()),
        &mut choice
    ));
    assert_eq!(choice, Entered::Choice(Some(Pick::Own), "Mine".into()));
    assert!(!move_own_words(
        &Entered::Number("3".into()),
        &mut Entered::Text(String::new())
    ));
}

/// Said at the next opening of a question whose answer wasn't taken after it
/// was closed. The reason can still be told from the sentence before it, so
/// that a busy service is drawn as a warning and not as an error.
#[test]
fn an_answer_that_was_not_taken_is_named_with_its_reason() {
    let words = not_sent(crate::wire::BUSY_WRITE);
    assert_eq!(
        words,
        "Your answer wasn\u{2019}t sent. A service on this computer is starting or busy. Try again \
         in a moment."
    );
    assert!(crate::wire::busy_write(reason(&words)));
    assert_eq!(reason("Not accepted."), "Not accepted.");
}
