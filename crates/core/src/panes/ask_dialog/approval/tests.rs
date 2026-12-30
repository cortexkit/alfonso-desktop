use super::*;
use crate::live::tests_approval;
use crate::model::{AskKind, Model};
use crate::wire::consent::tests::{aft_secret_card, app_control_card, sudo_password_card};

#[test]
fn plexus_0123_card_says_when_the_service_does_not_describe_the_effect() {
    let recording: serde_json::Value =
        serde_json::from_str(fixture!("plexus-0.1.23-pretag/card-words-v1/cards.json")).unwrap();
    let mut served = recording["filings"]["tool-its-service-does-not-mark"].clone();
    // The sample is the request to file a card. Approvals adds the id and
    // state when it serves the card to Desktop.
    served["elicitationId"] = "cedar-card".into();
    served["state"] = "pending".into();
    let card = crate::wire::consent::card(&serde_json::json!({"result": served})).unwrap();
    let shown = heading(&card, None);
    assert_eq!(shown.label.as_deref(), Some("Read events on Cedar"));
    assert_eq!(
        shown.question,
        "Allow Read events to run once on Cedar with what is shown here? Cedar doesn't say whether this tool changes data."
    );
    assert_eq!(
        facts(&tests_approval(&card))[1],
        ("Effect".into(), "Not known".into())
    );
}

#[test]
fn an_approval_card_asks_its_prompt_under_its_title() {
    let ask = tests_approval(&aft_secret_card("git-fetch"));
    assert_eq!(
        ask.q,
        "Let git fetch from example.test/org/repo with your saved credentials?"
    );
    assert_eq!(ask.label.as_deref(), Some("Allow git fetch"));
    assert_eq!(ask.context, None, "the prompt isn't repeated below");
    let sudo = sudo_password_card();
    let typed = tests_approval(&sudo);
    assert_eq!(
        (typed.q.as_str(), typed.label.as_deref()),
        (sudo.title.as_str(), None)
    );
    assert_eq!(typed.context.as_deref(), Some(sudo.prompt.as_str()));
}

#[test]
fn an_approval_cards_answer_names_its_option_by_id_and_a_cores_ask_by_label() {
    let card = tests_approval(&app_control_card());
    let model = Model::sample(0);
    let core_ask = model.asks.iter().find(|q| q.kind == AskKind::Ask).unwrap();
    let option_id = |ask, label| choice_by_label(ask, label).and_then(|o| o.id.clone());
    assert_eq!(
        option_id(&card, "Use the whole computer for 30 minutes").as_deref(),
        Some("computer_30m")
    );
    assert_eq!(
        option_id(core_ask, &core_ask.options[0].label),
        None,
        "an ask from Prefrontal answers by its label"
    );
    assert_eq!(option_id(&card, "Typed words"), None);
}

#[test]
fn afts_secret_cards_keep_their_field_and_their_durations() {
    let sudo = tests_approval(&aft_secret_card("sudo-typed"));
    assert_eq!(
        sudo.secret,
        Some(Secret::Field {
            label: "Password for alice on fake-computer".into(),
            max_bytes: 1022
        })
    );
    let key = tests_approval(&aft_secret_card("ssh-agent"));
    assert_eq!(key.secret, None);
    let labels: Vec<&str> = key.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Allow once",
            "Allow for 1 hour",
            "Allow for this session",
            "Decline"
        ]
    );
    for (label, id) in [
        ("Allow once", "once"),
        ("Allow for 1 hour", "hour"),
        ("Allow for this session", "session"),
        ("Decline", "decline"),
    ] {
        assert_eq!(
            choice_by_label(&key, label).unwrap().id.as_deref(),
            Some(id)
        );
    }
}

#[test]
fn an_answers_number_is_its_place_from_the_top_of_the_card() {
    let ask = tests_approval(&app_control_card());
    let drawn = [false, true].map(|danger| choices(&ask, danger, false).map(|(index, _)| index));
    let drawn: Vec<_> = drawn.into_iter().flatten().collect();
    assert_ne!(drawn, [0, 1, 2], "the card lists its folded choice last");
    for (place, index) in drawn.into_iter().enumerate() {
        assert_eq!(place_of(&ask, index), place);
        assert_eq!(at_place(&ask, place), index);
    }
    assert_eq!(at_place(&ask, 8), 8, "a number no answer has");
}

#[test]
fn a_folded_dangerous_choice_cannot_answer_even_if_it_was_readied() {
    let ask = tests_approval(&app_control_card());
    let (index, _) = choices(&ask, true, false).next().unwrap();
    let armed = Some(Armed::Option(index));
    let mut shown = Choices {
        can_act: true,
        danger_open: false,
        hide_decline: false,
        armed,
        grants: Grants::OrdinaryOnly,
    };
    assert_eq!(
        pick(&ask, index, Press::Direct, shown),
        Pick::Nothing,
        "a folded dangerous choice must never answer"
    );
    shown.danger_open = true;
    assert_eq!(pick(&ask, index, Press::Direct, shown), Pick::Answer);
    assert_eq!(toggle_danger(&ask, true, armed), (false, None));
    assert_eq!(toggle_danger(&ask, false, None), (true, None));
}

#[test]
fn a_reply_settles_only_the_sent_round_but_no_reply_keeps_the_exact_request() {
    let mut card = app_control_card();
    let mut approvals = Approvals::default();
    let mut kept = AnswerRequests::default();
    let sent_round = card.round;
    let sent = request(&card, "computer_30m", &kept).unwrap();
    kept.keep(&card, sent.clone()).unwrap();
    let lost = outcome(Err("The answer timed out.".into()));
    assert!(!lost.settled);
    let error = lost.dialog.unwrap_err();
    assert_eq!(error.reason, "The answer timed out.");
    assert!(!error.closed);
    assert!(Arc::ptr_eq(
        &sent,
        &request(&card, "computer_30m", &kept).unwrap()
    ));

    card.round += 1;
    let next = request(&card, "computer_30m", &kept).unwrap();
    assert_ne!(next.body(), sent.body());
    kept.keep(&card, next.clone()).unwrap();
    approvals.cards.insert(card.id.clone(), card.clone());
    let closed = outcome(Ok(Answered::Closed(
        "This approval expired before the answer.".into(),
    )));
    assert!(closed.settled);
    assert!(closed.dialog.unwrap_err().closed);
    settle(&mut approvals, &mut kept, &card.id, sent_round);
    assert_eq!(approvals.cards[&card.id].round, card.round);
    assert!(Arc::ptr_eq(
        &next,
        &request(&card, "computer_30m", &kept).unwrap()
    ));
    assert!(outcome(Ok(Answered::Taken)).dialog.is_ok());
    settle(&mut approvals, &mut kept, &card.id, card.round);
    assert!(approvals.cards.is_empty());
    assert!(kept.get(&card, "computer_30m").is_none());
}
