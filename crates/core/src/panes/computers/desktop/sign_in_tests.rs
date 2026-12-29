use super::*;
use OwnStanding::Absent;

const CLOCK: (i64, Zone) = (0, Zone::Utc);

#[test]
fn join_cooldown_words_use_minutes_or_the_local_clock() {
    const MINUTE: i64 = 60_000;
    const NOON: i64 = 12 * 60 * MINUTE;
    for (until, expected) in [
        (NOON + 1, "Try again in 1 minute."),
        (NOON + 11 * MINUTE + 1, "Try again in 12 minutes."),
        (NOON + 140 * MINUTE, "Try again at 14:20."),
        (
            (24 * 60 + 9 * 60 + 10) * MINUTE,
            "Try again tomorrow at 09:10.",
        ),
    ] {
        assert_eq!(retry_when(until, NOON, Zone::Utc), expected);
    }
}

#[test]
fn sign_in_choices_have_marks_and_keep_their_number_keys() {
    let (_, parts) = steps(&Joining::Choosing, Absent, false, None, false, false, CLOCK);
    let [Part::Line(_), Part::Buttons(buttons)] = parts.as_slice() else {
        panic!("expected the sign-in choice row");
    };
    assert_eq!(buttons.len(), 6);
    for (button, (way, key)) in buttons
        .iter()
        .zip(Way::ALL.into_iter().zip(["1", "2", "3", "4", "5"]))
    {
        assert_eq!(button.label, way.name());
        assert!(matches!(button.mark, Some(Mark::Way(mark)) if mark == way));
        assert_eq!(button.action.key(), Some(key));
    }
    assert_eq!(buttons[5].label, "Cancel");
    assert_eq!(buttons[5].action.key(), Some("Esc"));
}

#[test]
fn sign_in_code_panel_changes_words_and_actions_only_after_opening() {
    let state = |way, opened| Joining::Browser {
        way,
        code: "WDJB-MJHT".into(),
        opened,
        notice: None,
        silent: false,
    };
    let (title, first) = steps(
        &state(Way::GitHub, false),
        Absent,
        false,
        None,
        true,
        false,
        CLOCK,
    );
    assert_eq!(title, Some("Joining your account"));
    let [Part::Line(line), Part::Code(code), Part::Buttons(buttons)] = first.as_slice() else {
        panic!("expected code and controls without a waiting line");
    };
    assert_eq!(
        line.words,
        "Copy this code, then enter it on GitHub’s page."
    );
    assert_eq!(code, "WDJB-MJHT");
    assert_eq!(
        labels(buttons),
        ["Copy code and open GitHub", "Copy code", "Cancel"]
    );
    assert!(matches!(buttons[0].look, Look::Primary));
    assert_eq!(buttons[0].action, Action::CopyAndOpen);
    assert!(matches!(buttons[1].mark, Some(Mark::Copy)));

    let (_, waiting) = steps(
        &state(Way::Google, true),
        Absent,
        false,
        None,
        true,
        true,
        CLOCK,
    );
    let [
        Part::Line(line),
        Part::Code(_),
        Part::Line(wait),
        Part::Buttons(buttons),
    ] = waiting.as_slice()
    else {
        panic!("expected browser waiting line under the code");
    };
    assert_eq!(line.words, "Enter the code on Google’s page.");
    assert_eq!(wait.words, "Waiting for you to finish in the browser…");
    assert_eq!(
        labels(buttons),
        ["Open Google’s page again", "Copied", "Cancel"]
    );
    assert!(matches!(buttons[0].look, Look::Primary));
    assert_eq!(buttons[0].action, Action::Open);
    assert_eq!(buttons[1].action, Action::Copy);
    assert!(matches!(buttons[1].mark, Some(Mark::Copied)));

    let (_, no_page) = steps(
        &state(Way::GitHub, false),
        Absent,
        false,
        None,
        false,
        false,
        CLOCK,
    );
    assert!(
        matches!(no_page.last(), Some(Part::Buttons(buttons)) if labels(buttons) == ["Copy code", "Cancel"])
    );
}

#[test]
fn sign_in_code_refusals_do_not_claim_success() {
    for (notice, words, opened) in [
        (
            BrowserNotice::CopyFailed,
            "The code couldn’t be copied.",
            false,
        ),
        (
            BrowserNotice::CopyFailedAndOpened,
            "The code couldn’t be copied. Type it on GitHub’s page.",
            true,
        ),
        (
            BrowserNotice::OpenFailed { copied: true },
            "The browser didn’t open. The code is copied; press again to try.",
            false,
        ),
        (
            BrowserNotice::OpenFailed { copied: false },
            "The browser didn’t open and the code couldn’t be copied. Press again to try.",
            false,
        ),
    ] {
        let state = Joining::Browser {
            way: Way::GitHub,
            code: "WDJB-MJHT".into(),
            opened,
            notice: Some(notice),
            silent: false,
        };
        let (_, parts) = steps(&state, Absent, false, None, true, false, CLOCK);
        assert!(matches!(&parts[2], Part::Line(line) if line.words == words));
        assert!(
            matches!(parts.last(), Some(Part::Buttons(buttons)) if buttons[0].action == if opened { Action::Open } else { Action::CopyAndOpen })
        );
    }
}

/// A provider that answers nothing for a while is named, with a way on. The
/// sign-in stays open behind it, so its page can still be opened.
#[test]
fn a_provider_that_doesnt_answer_is_named_with_another_way_beside_it() {
    let state = Joining::Browser {
        way: Way::GitHub,
        code: "WDJB-MJHT".into(),
        opened: true,
        notice: None,
        silent: true,
    };
    let (_, parts) = steps(&state, Absent, false, None, true, false, CLOCK);
    assert!(parts.iter().any(|part| matches!(part, Part::Line(line)
        if line.words == "GitHub isn’t answering right now. Still trying…")));
    let Some(Part::Buttons(buttons)) = parts.last() else {
        panic!("expected the buttons");
    };
    assert_eq!(
        labels(buttons),
        [
            "Open GitHub’s page again",
            "Copy code",
            "Choose another way",
            "Cancel"
        ]
    );
    assert_eq!(buttons[2].action, Action::Choose);
}

fn labels(buttons: &[Button]) -> Vec<&str> {
    buttons.iter().map(|button| button.label.as_ref()).collect()
}

/// A lost answer can keep the request on its way for the better part of a
/// minute, so the person can stop it. An ordinary join never shows the button.
#[test]
fn a_request_that_takes_long_can_be_cancelled_with_the_button_and_escape() {
    for (state, stoppable) in [(Joining::Sending, false), (Joining::StillSending, true)] {
        let (title, parts) = steps(&state, Absent, false, None, false, false, CLOCK);
        assert_eq!(title, Some("Joining your account"));
        let Some(Part::Line(line)) = parts.first() else {
            panic!("expected what is under way");
        };
        assert_eq!(line.words, "Sending this app’s request to your account…");
        let buttons = parts.iter().find_map(|part| match part {
            Part::Buttons(buttons) => Some(labels(buttons)),
            _ => None,
        });
        assert_eq!(buttons, stoppable.then(|| vec!["Cancel"]));
        assert_eq!(
            key("escape", &state, true, None),
            stoppable.then_some(Action::Stop)
        );
    }
}

#[test]
fn an_address_that_has_an_account_says_so_and_offers_the_ways_that_reach_it() {
    let cases: Vec<(Vec<Way>, &str)> = vec![
        (
            vec![Way::GitHub],
            "This address already has a CortexKit account. Sign in with GitHub, as you did before.",
        ),
        (
            vec![Way::GitHub, Way::Passkey],
            "This address already has a CortexKit account. Sign in with GitHub or a passkey, as you did before.",
        ),
        (
            vec![Way::GitHub, Way::Google, Way::Passkey],
            "This address already has a CortexKit account. Sign in with GitHub, Google or a passkey, as you did before.",
        ),
        (
            vec![
                Way::GitHub,
                Way::Google,
                Way::Apple,
                Way::Passkey,
                Way::Email,
            ],
            "This address already has a CortexKit account. Sign in with GitHub, Google, Apple, a passkey or a code by email, as you did before.",
        ),
        (Vec::new(), "This address already has a CortexKit account."),
    ];
    for (ways, words) in cases {
        let state = Joining::HasAccount {
            ways: ways.clone(),
            tried: Way::Email,
        };
        let (title, parts) = steps(&state, Absent, false, None, false, false, CLOCK);
        assert_eq!(title, Some("Joining your account"));
        let [
            Part::Line(first),
            Part::Buttons(buttons),
            Part::Buttons(quiet),
        ] = parts.as_slice()
        else {
            panic!("expected a line, the buttons, and the second-account row");
        };
        assert_eq!(first.words, words);
        assert_eq!(first.tone, super::Tone::Main);
        assert_eq!(quiet.len(), 1);
        assert_eq!(quiet[0].label, "Open a second account anyway");
        assert_eq!(quiet[0].action, Action::SecondAccount);
        assert!(matches!(quiet[0].look, Look::Quiet));

        if ways.is_empty() {
            assert_eq!(labels(buttons), ["Try again", "Cancel"]);
            assert_eq!(buttons[0].action, Action::Choose);
            assert!(matches!(buttons[0].look, Look::Primary));
        } else {
            let expected: Vec<&str> = ways
                .iter()
                .map(|way| way.name())
                .chain(["Cancel"])
                .collect();
            assert_eq!(labels(buttons), expected);
            for (button, way) in buttons.iter().zip(&ways) {
                assert_eq!(button.action, Action::Way(*way));
                assert!(matches!(button.mark, Some(Mark::Way(mark)) if mark == *way));
            }
            // Choices of equal rank, as when signing in starts.
            for button in &buttons[..ways.len()] {
                assert!(matches!(button.look, Look::Plain));
            }
        }
        assert_eq!(buttons.last().map(|b| b.action), Some(Action::Stop));
        assert_eq!(buttons.last().map(|b| b.label.as_ref()), Some("Cancel"));

        // Keys: only the ways on the card answer to their numbers; Escape is
        // Cancel; the second-account button has no key letter.
        for way in Way::ALL {
            let want = ways.contains(&way).then_some(Action::Way(way));
            assert_eq!(key(way.key(), &state, true, None), want, "{way:?}");
        }
        assert_eq!(key("escape", &state, true, None), Some(Action::Stop));
        assert_eq!(
            key("i", &state, true, None),
            if ways.is_empty() {
                Some(Action::Choose)
            } else {
                None
            }
        );
        for letter in ["o", "d", "x", "c", "m", "n", "r"] {
            assert_ne!(key(letter, &state, true, None), Some(Action::SecondAccount));
        }
        assert_eq!(Action::SecondAccount.key(), None);
    }

    assert_eq!(
        Action::SecondAccount.operation("GitHub").unwrap(),
        crate::gate::Operation {
            kind: "account.sign_in_second",
            target: "GitHub".into(),
            choice: "account.sign_in_second".into(),
        }
    );
}
