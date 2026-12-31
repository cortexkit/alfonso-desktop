use super::*;
use crate::clock::Zone;

fn request(state: JoinState, by_itself_at_ms: Option<i64>) -> JoinRequest {
    JoinRequest {
        state,
        account_id: ACCOUNT.into(),
        by_itself_at_ms,
        reason: None,
    }
}

#[test]
fn only_a_saved_request_for_the_apps_account_gets_its_own_place() {
    let request = request(JoinState::Waiting, None);
    let waiting = Standing::Joining(request.clone());
    assert_eq!(
        place(App::In(Some(ACCOUNT)), Some(&waiting)),
        Place::Joining(&request)
    );
    assert!(Place::Joining(&request).to_do());
    assert_eq!(
        place(App::In(Some("other")), Some(&waiting)),
        Place::Missing("other")
    );
    // Asked for in a terminal, while the app is in no account.
    assert_eq!(place(App::Out, Some(&waiting)), Place::Joining(&request));
    assert_eq!(place(App::Between, Some(&waiting)), Place::Fine);

    let cancelled = Standing::Joining(JoinRequest {
        state: JoinState::Cancelled,
        ..request
    });
    assert_eq!(
        place(App::In(Some(ACCOUNT)), Some(&cancelled)),
        Place::Missing(ACCOUNT)
    );
    assert_eq!(place(App::Out, Some(&cancelled)), Place::Fine);
    assert!(cancelled.can_join());
    assert!(!waiting.can_join());
}

fn time(s: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(s)
        .unwrap()
        .timestamp_millis()
}

#[test]
fn a_waiting_card_words_the_deadline_and_offers_the_code_by_key() {
    let waiting = WaitingWords {
        now_ms: time("2026-12-24T05:23:00Z"),
        zone: Zone::Utc,
        ..WaitingWords::default()
    };
    for (deadline, when) in [
        (Some("2026-12-24T10:17:00Z"), Some("today at 10:17")),
        (Some("2026-12-25T10:17:00Z"), Some("tomorrow at 10:17")),
        (
            Some("2026-12-27T10:17:00Z"),
            Some("on 27 December at 10:17"),
        ),
        (Some("2026-12-24T05:22:00Z"), Some("any minute now")),
        (None, None),
    ] {
        let request = request(JoinState::Waiting, deadline.map(time));
        let place = Place::Joining(&request);
        let shown = shown(&Facts {
            waiting,
            ..facts(place)
        })
        .unwrap();
        let mut expected = vec![
            "Waiting for approval".to_owned(),
            "Approve this computer on your phone, or below under Device approvals.".to_owned(),
        ];
        if let Some(when) = when {
            expected.push(format!("Without an answer, it’s added by itself {when}."));
        }
        expected.push("[Show the code]".into());
        assert_eq!(read(&shown), expected);
        assert_eq!(shown.key("i"), Some(Act::Add));
    }
}

/// An app that is in no account has no list of device approvals of its own, so
/// the card doesn't send the person there, with the code or without.
#[test]
fn an_app_in_no_account_names_the_other_devices_to_approve_on() {
    let request = request(JoinState::Waiting, None);
    let out = Facts {
        waiting: WaitingWords {
            app_out: true,
            ..WaitingWords::default()
        },
        ..facts(Place::Joining(&request))
    };
    let words = read(&shown(&out).unwrap());
    let approve = "Approve this computer on your phone or on another computer of yours";
    assert_eq!(words[1], format!("{approve}."));
    assert_eq!(words.last().unwrap(), "[Show the code]");
    let mut run = Run::resume(ACCOUNT);
    run.hear(
        account_login::line(br#"{"event":"code","code":"418207963551"}"#),
        0,
    );
    let with_code = shown(&Facts {
        run: Some(&run),
        ..out
    });
    let words = read(&with_code.unwrap());
    assert!(
        words.contains(&format!("{approve}, and type this code there:")),
        "{words:?}"
    );
    assert!(
        words
            .iter()
            .any(|line| line == "If you cancel, this device can ask again only after 24 hours.")
    );
}

#[test]
fn approved_unknown_and_cancelled_requests_say_what_happened() {
    for (state, words) in [
        (
            JoinState::Approved,
            [
                "Approved",
                "This computer is being added. That can take some minutes.",
            ],
        ),
        (
            JoinState::Unknown,
            [
                "This computer asked to join your account",
                "How the request stands couldn’t be checked. Alfonso asks again by itself.",
            ],
        ),
    ] {
        let request = request(state, None);
        let shown = shown(&facts(Place::Joining(&request))).unwrap();
        assert_eq!(read(&shown), words);
        assert_eq!(shown.key("i"), None);
    }

    let shown = shown(&Facts {
        waiting: WaitingWords {
            cancelled: true,
            ..WaitingWords::default()
        },
        ..facts(Place::Missing(ACCOUNT))
    })
    .unwrap();
    assert_eq!(read(&shown)[1], "The last request was called off.");
    assert_eq!(shown.key("i"), Some(Act::Add));
}

#[test]
fn a_waiting_or_approved_request_keeps_its_heading_and_shows_the_reason() {
    use crate::account_login::JoinReason;

    let unproven = "This computer couldn’t check that the answer really came from CortexKit. \
                    If you’re in a company network, try again from another one.";
    let producer_words = "The answer named a different key from the key for this account.";
    for (code, expected) in [
        ("account_key_unproven", unproven),
        ("account_key_mismatch", producer_words),
        ("future_reason", producer_words),
    ] {
        let reason = JoinReason {
            code: code.into(),
            message: producer_words.into(),
        };
        for (state, heading) in [
            (JoinState::Approved, "Approved"),
            (JoinState::Waiting, "Waiting for approval"),
        ] {
            let request = JoinRequest {
                reason: Some(reason.clone()),
                ..request(state, None)
            };
            let card = shown(&facts(Place::Joining(&request))).unwrap();
            let words = read(&card);
            assert_eq!(words[0], heading);
            assert_eq!(words[2], expected);
            if state == JoinState::Approved {
                assert_eq!(words, [heading, "This computer is being added.", expected]);
            } else {
                assert_eq!(card.key("i"), Some(Act::Add));
            }
        }
    }
}

#[test]
fn a_running_program_keeps_its_code_and_adds_the_status_deadline() {
    let at = time("2026-12-24T10:17:00Z");
    let request = request(JoinState::Waiting, Some(at));
    let mut run = Run::resume(ACCOUNT);
    run.hear(
        account_login::line(br#"{"event":"code","code":"418207963551"}"#),
        0,
    );
    let shown = shown(&Facts {
        run: Some(&run),
        waiting: WaitingWords {
            now_ms: at - 60_000,
            zone: Zone::Utc,
            ..WaitingWords::default()
        },
        ..facts(Place::Joining(&request))
    })
    .unwrap();
    assert_eq!(
        read(&shown),
        [
            "Waiting for approval",
            "Approve this computer on your phone, or below under Device approvals, and type this code there:",
            "*418 207 963 551*",
            "If nobody answers, this computer joins by itself on 24 Dec at 10:17. If you cancel, this device can ask again only after 24 hours.",
            "[Cancel]",
        ]
    );
}

#[test]
fn a_computer_refused_during_cooldown_names_when_it_can_ask_again() {
    let received = time("2026-12-30T09:00:00Z");
    let mut run = Run::new(ACCOUNT, Way::GitHub);
    run.hear(
        account_login::line(br#"{"event":"refused","code":"service_refused","message":"Could not enroll","retry_after_s":33420,"causes":[{"code":"other"},{"code":"enrollment_cooldown"}]}"#),
        received,
    );
    let facts = Facts {
        run: Some(&run),
        waiting: WaitingWords {
            now_ms: received + 60_000,
            zone: Zone::Utc,
            ..WaitingWords::default()
        },
        ..facts(Place::Missing(ACCOUNT))
    };
    assert_eq!(
        read(&shown(&facts).unwrap()),
        ["This computer can ask again on 30 Dec at 18:17."]
    );
}

#[test]
fn a_computer_refusal_without_both_the_cooldown_cause_and_delay_keeps_the_message() {
    for fields in [
        r#", "retry_after_s":18000"#,
        r#", "retry_after_s":18000, "causes":[{"code":"some_other_cause"}]"#,
        r#", "retry_after_s":18000, "causes":["enrollment_cooldown"]"#,
        r#", "causes":[{"code":"enrollment_cooldown"}]"#,
    ] {
        let line = format!(
            r#"{{"event":"refused","code":"service_refused","message":"Could not enroll"{fields}}}"#
        );
        let mut run = Run::new(ACCOUNT, Way::GitHub);
        run.hear(account_login::line(line.as_bytes()), 0);
        let words = read(&run_shown(&run));
        assert_eq!(words.first().unwrap(), "Could not enroll", "{line}");
    }
}
