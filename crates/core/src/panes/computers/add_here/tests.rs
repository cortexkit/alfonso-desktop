use super::*;
use crate::account_login;

mod saved;

const ACCOUNT: &str = "acct-example-0001";

fn facts(place: Place<'_>) -> Facts<'_> {
    Facts {
        place,
        run: None,
        app_waits: false,
        name: Some("mac-garden"),
        signed_in_by: Some(Way::GitHub),
        email_offered: false,
        choosing: false,
        folded: false,
        waiting: WaitingWords::default(),
    }
}

/// A run that heard `recording`, a whole output of `ck account login`, and
/// ended with `exit`; and every page it asked to open.
fn played(recording: &str, exit: Option<i32>) -> (Run, Vec<String>) {
    let mut run = Run::new(ACCOUNT, Way::GitHub);
    let mut opened = Vec::new();
    for text in recording.lines() {
        if let Next::Open(page) = run.hear(account_login::line(text.as_bytes()), 0) {
            opened.push(page.expose().to_owned());
        }
    }
    if exit.is_some() {
        run.ended(exit);
    }
    (run, opened)
}

fn run_shown(run: &Run) -> Shown {
    shown(&Facts {
        run: Some(run),
        ..facts(Place::Missing(ACCOUNT))
    })
    .expect("a run shows its card")
}

/// The card as a person reads it: its title, its lines and its buttons.
fn read(shown: &Shown) -> Vec<String> {
    match shown {
        Shown::Folded(words, button) => vec![(*words).into(), format!("[{}]", button.label)],
        Shown::Card { title, parts } => std::iter::once(title.clone())
            .chain(parts.iter().flat_map(|part| {
                match part {
                    Part::Line(line) => vec![line.words.clone()],
                    Part::Large(words) => vec![format!("*{words}*")],
                    Part::Command(command, copy) => {
                        vec![(*command).into(), format!("[{}]", copy.label)]
                    }
                    Part::Buttons(buttons) => buttons
                        .iter()
                        .map(|button| format!("[{}]", button.label))
                        .collect(),
                }
            }))
            .collect(),
    }
}

/// Every pair of the app's place and this computer's, and what the page
/// shows for it.
#[test]
fn the_apps_account_and_this_computers_decide_what_shows() {
    use Standing::{AccountDeleted, In, NotIn};
    let own = App::In(Some(ACCOUNT));
    let same = In(ACCOUNT.into());
    let other = In("acct-example-0002".into());
    for (app, here, expected) in [
        (App::Out, Some(&NotIn), Place::Fine),
        (App::Out, Some(&same), Place::Fine),
        (own, Some(&NotIn), Place::Missing(ACCOUNT)),
        (own, Some(&same), Place::Fine),
        (own, Some(&other), Place::OtherAccount),
        (own, Some(&Standing::DifferentAccounts), Place::OtherAccount),
        (App::Between, Some(&NotIn), Place::Fine),
        (App::Out, Some(&AccountDeleted), Place::AccountDeleted),
        (own, Some(&AccountDeleted), Place::AccountDeleted),
        (App::Between, Some(&AccountDeleted), Place::AccountDeleted),
        (App::Out, None, Place::Unknown),
        (own, None, Place::Unknown),
        (App::In(None), Some(&NotIn), Place::Unknown),
        (App::In(None), Some(&same), Place::Unknown),
    ] {
        let found = place(app, here);
        assert_eq!(found, expected, "{app:?} {here:?}");
        assert_eq!(
            shown(&facts(found)).is_some(),
            matches!(found, Place::Missing(_) | Place::AccountDeleted),
            "{app:?} {here:?}"
        );
        assert_eq!(found.to_do(), found == Place::Missing(ACCOUNT));
    }
}

#[test]
fn the_offer_names_this_computer_and_folds_into_one_row() {
    let missing = facts(Place::Missing(ACCOUNT));
    let offer = shown(&missing).unwrap();
    assert_eq!(
        read(&offer),
        [
            "Add mac-garden to your account",
            "Alfonso is signed in. This computer isn\u{2019}t yet, so your phone and your other \
             computers can\u{2019}t reach the Fonsos here. Confirm once more in your browser.",
            "[Add this computer\u{2026}]",
            "[Not now]",
        ]
    );
    assert_eq!(offer.key("i"), Some(Act::Add));
    assert_eq!(offer.key("n"), Some(Act::NotNow));
    assert_eq!(offer.key("escape"), None);

    let folded = shown(&Facts {
        folded: true,
        ..missing
    })
    .unwrap();
    assert_eq!(
        read(&folded),
        [
            "This computer isn\u{2019}t in your account.",
            "[Add it\u{2026}]"
        ]
    );
    assert_eq!(folded.key("i"), Some(Act::Unfold));

    let unnamed = shown(&Facts {
        name: None,
        ..facts(Place::Missing(ACCOUNT))
    });
    assert_eq!(
        read(&unnamed.unwrap())[0],
        "Add this computer to your account"
    );
}

#[test]
fn a_person_asked_for_the_way_picks_one_a_computer_accepts() {
    let choosing = shown(&Facts {
        choosing: true,
        signed_in_by: None,
        ..facts(Place::Missing(ACCOUNT))
    })
    .unwrap();
    assert_eq!(
        read(&choosing)[2..],
        ["[GitHub]", "[Google]", "[Apple]", "[Passkey]", "[Cancel]"]
    );
    for (key, way) in ["1", "2", "3", "4"].into_iter().zip(Way::FOR_COMPUTERS) {
        assert_eq!(choosing.key(key), Some(Act::Way(way)));
    }
    assert_eq!(choosing.key("5"), None);
    assert_eq!(choosing.key("escape"), Some(Act::Cancel));
}

#[test]
fn email_is_the_last_way_and_needs_no_workaround_when_offered() {
    let missing = facts(Place::Missing(ACCOUNT));
    let choosing = shown(&Facts {
        choosing: true,
        email_offered: true,
        ..missing
    })
    .unwrap();
    assert_eq!(
        read(&choosing)[2..],
        [
            "[GitHub]",
            "[Google]",
            "[Apple]",
            "[Passkey]",
            "[Email]",
            "[Cancel]"
        ]
    );
    assert_eq!(choosing.key("5"), Some(Act::Way(Way::Email)));
    let email = shown(&Facts {
        signed_in_by: Some(Way::Email),
        email_offered: true,
        ..facts(Place::Missing(ACCOUNT))
    })
    .unwrap();
    assert_eq!(email.key("i"), Some(Act::Add));
    assert!(!read(&email).join(" ").contains("Connect GitHub"));
    assert_eq!(
        known_way(None, Some(Way::Email), true),
        Some((Way::Email, Method::Email))
    );
}

#[test]
fn only_the_email_browser_card_explains_the_approval_wait() {
    let expected = "One of your devices has to allow this computer. If nobody answers, it gets in after 48 hours, or 7 days.";
    for (run, email) in [
        (Run::new(ACCOUNT, Way::GitHub), false),
        (Run::new(ACCOUNT, Way::Email), true),
        (Run::with_sign_in(ACCOUNT, Way::Email, true), true),
    ] {
        let mut run = run;
        let link = fixture!("ck-account-login-made-up/stopped.jsonl")
            .lines()
            .next()
            .unwrap();
        run.hear(account_login::line(link.as_bytes()), 0);
        let Shown::Card { title, parts } = run_shown(&run) else {
            panic!("expected a browser card")
        };
        assert_eq!(title, "Confirm in your browser");
        assert_eq!(parts.last() == Some(&line(expected, Tone::Quiet)), email);
    }
}

#[test]
fn an_emailed_code_offers_ways_for_the_computer_and_the_link_command() {
    let card = shown(&Facts {
        signed_in_by: Some(Way::Email),
        ..facts(Place::Missing(ACCOUNT))
    })
    .unwrap();
    assert_eq!(
        read(&card),
        [
            "Add mac-garden to your account",
            "Alfonso is signed in. This computer isn’t yet, so your phone and your other \
             computers can’t reach the Fonsos here.",
            "Sign in once more for this computer, with a way that belongs to the same account:",
            "[GitHub]",
            "[Google]",
            "[Apple]",
            "[Passkey]",
            "[Not now]",
            "Only ever used emailed codes? Connect GitHub to your account first. Run this in a terminal here:",
            "ck account link --primary email --secondary github",
            "[Copy]",
            "If your account has a computer already, this takes 48 hours, because CortexKit warns \
             your devices first.",
        ]
    );
    assert_eq!(known_way(None, Some(Way::Email), false), None);
    assert!(
        !read(&card)
            .join(" ")
            .to_lowercase()
            .contains("leave your account")
    );
}

#[test]
fn a_deleted_account_names_the_command_that_clears_it() {
    assert_eq!(
        read(&shown(&facts(Place::AccountDeleted)).unwrap()),
        [
            "The account of this computer was deleted.",
            "Run this in a terminal here. Then add this computer again.",
            "ck account forget",
            "[Copy]"
        ]
    );
}

#[test]
fn a_run_shows_the_words_the_page_must_show_and_opens_it_once() {
    let mut run = Run::new(ACCOUNT, Way::GitHub);
    assert_eq!(
        read(&run_shown(&run)),
        [
            "Confirm in your browser",
            "Asking the account service\u{2026}",
            "[Cancel]"
        ]
    );
    let link = fixture!("ck-account-login-made-up/stopped.jsonl")
        .lines()
        .next()
        .unwrap();
    assert!(matches!(
        run.hear(account_login::line(link.as_bytes()), 0),
        Next::Open(_)
    ));
    assert_eq!(
        run.hear(account_login::line(link.as_bytes()), 0),
        Next::Nothing,
        "a second link opens nothing: the person pressed once"
    );
    let words = [
        "Confirm in your browser",
        "The page must show these words:",
        "*copper lantern seven*",
        "If it shows others, close it and press Cancel.",
        "[Start over]",
        "[Copy link]",
        "[Cancel]",
        "The link works once.",
    ];
    assert_eq!(read(&run_shown(&run)), words);
    run.opens_by_hand();
    assert_eq!(
        read(&run_shown(&run)).last().map(String::as_str),
        Some("Open the link on this computer. It works once.")
    );
    // No browser came up, so this page can still be opened.
    let mut failed = run.clone();
    failed.not_opened();
    assert!(read(&run_shown(&failed)).contains(&"[Open the page]".to_owned()));
    assert_eq!(
        run.over_again(),
        Some((Way::GitHub, Method::GitHub, ACCOUNT))
    );
    assert!(
        shown(&Facts {
            run: Some(&run),
            ..facts(Place::Unknown)
        })
        .is_some(),
        "a run that goes on shows whatever is read meanwhile"
    );
}

#[test]
fn a_resumed_run_and_one_that_waits_for_another_device_say_so() {
    let resumed = fixture!("ck-account-login-made-up/done-resumed.jsonl");
    let first_two: String = resumed.lines().take(2).map(|l| format!("{l}\n")).collect();
    let (run, opened) = played(&first_two, None);
    assert_eq!(opened.len(), 1);
    assert_eq!(
        read(&run_shown(&run))[1],
        "Going on with the request from before."
    );

    let approval = fixture!("ck-account-login-made-up/done-after-approval.jsonl");
    let waiting: String = approval.lines().take(4).map(|l| format!("{l}\n")).collect();
    let (run, _) = played(&waiting, None);
    assert_eq!(
        read(&run_shown(&run)),
        [
            "Waiting for approval",
            "Approve this computer on your phone, or below under Device approvals, and type this \
             code there:",
            "*418 207 963 551*",
            "If you cancel, this device can ask again only after 24 hours.",
            "[Cancel]"
        ]
    );
    assert_eq!(run.page(), None, "the page has done its part");
}

/// One recorded run of the program in which that happens, and nobody finishes
/// the second sign-in.
#[test]
fn a_recorded_second_sign_in_shows_its_own_words_and_the_programs_last() {
    let recorded = fixture!("login-pair-json-v1/two-links.jsonl");
    let lines: Vec<_> = recorded.lines().map(|line| format!("{line}\n")).collect();
    assert_eq!(lines.len(), 5);
    let (run, opened) = played(&lines[..4].concat(), None);
    assert_eq!(opened.len(), 1);
    let words = read(&run_shown(&run));
    assert!(words.contains(&ONCE_MORE.to_owned()));
    assert!(words.contains(&"*cdef-0123-4567*".to_owned()));
    let (run, _) = played(recorded, Some(1));
    let words = read(&run_shown(&run));
    assert!(
        words.contains(
            &"The sign-in wasn't finished in the browser in time. Start it again.".to_owned()
        ),
        "{words:?}"
    );
}

/// The account can turn this computer's old key away after the person has
/// signed in. The program then makes a new one and sends a second link, which
/// nobody pressed for.
#[test]
fn a_second_sign_in_says_why_and_waits_for_a_press() {
    let link = |page: &str, phrase: &str| {
        let link = serde_json::json!({
            "event": "link",
            "url": format!("https://account.cortexkit.io/{page}"),
            "comparison_phrase": phrase,
        });
        format!("{link}\n{{\"event\":\"waiting\",\"for\":\"sign_in\"}}\n")
    };
    let first = link("sign-in/one", "amber river");
    let (run, _) = played(&first, None);
    assert!(!read(&run_shown(&run)).contains(&ONCE_MORE.to_owned()));
    // The same link told again is no second one.
    let (run, opened) = played(&format!("{first}{first}"), None);
    assert_eq!(opened.len(), 1);
    assert!(!read(&run_shown(&run)).contains(&ONCE_MORE.to_owned()));

    let second = link("sign-in/two", "quiet harbor");
    let (run, opened) = played(&format!("{first}{second}"), None);
    assert_eq!(opened.len(), 1, "nothing opens without a press");
    assert_eq!(
        run.page().map(|page| page.expose()),
        Some("https://account.cortexkit.io/sign-in/two")
    );
    assert_eq!(
        read(&run_shown(&run)),
        [
            "Confirm in your browser",
            ONCE_MORE,
            "The page must show these words:",
            "*quiet harbor*",
            "If it shows others, close it and press Cancel.",
            "[Open the page]",
            "[Copy link]",
            "[Cancel]",
            "The link works once.",
        ]
    );
}

#[test]
fn a_finished_run_says_so_even_before_this_computer_is_listed() {
    for recording in [
        fixture!("ck-account-login-made-up/done.jsonl"),
        fixture!("ck-account-login-made-up/done-resumed.jsonl"),
        fixture!("ck-account-login-made-up/done-after-approval.jsonl"),
        fixture!("ck-account-login-made-up/unknown-event.jsonl"),
    ] {
        let (run, opened) = played(recording, Some(0));
        assert_eq!(opened.len(), 1);
        assert!(run.done() && !run.running());
        for place in [Place::Missing(ACCOUNT), Place::Unknown, Place::Fine] {
            let card = shown(&Facts {
                run: Some(&run),
                ..facts(place)
            });
            assert_eq!(read(&card.unwrap()), ["mac-garden is in your account."]);
        }
    }
}

/// A pane's Tab never goes to a button in it, so each button needs a key,
/// and one that no other button beside it takes.
#[test]
fn every_button_has_a_key_of_its_own() {
    let runs = [
        ("", None),
        ("", Some(2)),
        (fixture!("ck-account-login-made-up/stopped.jsonl"), None),
        (fixture!("ck-account-login-made-up/stopped.jsonl"), Some(1)),
        (
            fixture!("ck-account-login-made-up/refused-unsupported_method.jsonl"),
            Some(1),
        ),
        (
            fixture!("ck-account-login-made-up/refused-vault_error.jsonl"),
            Some(1),
        ),
    ]
    .map(|(recording, exit)| run_shown(&played(recording, exit).0));
    let offers = [(false, false), (true, false), (false, true)].map(|(choosing, folded)| {
        shown(&Facts {
            choosing,
            folded,
            ..facts(Place::Missing(ACCOUNT))
        })
        .unwrap()
    });
    let deleted = shown(&facts(Place::AccountDeleted)).unwrap();
    for card in runs.into_iter().chain(offers).chain([deleted]) {
        let acts: Vec<Act> = card.buttons().map(|button| button.act).collect();
        assert!(!acts.is_empty());
        for act in acts {
            let key = act.key().unwrap_or_else(|| panic!("{act:?} has no key"));
            let name = if key == "Esc" { "escape" } else { key };
            assert_eq!(card.key(name), Some(act), "{act:?} shares its key");
        }
    }
}

/// One recording for each group of codes. The headline is the program's own
/// sentence.
#[test]
fn each_refusal_says_what_helps() {
    for (recording, words) in [
        (
            fixture!("ck-account-login-made-up/refused-account_mismatch.jsonl"),
            &[
                "That sign-in was for another account.",
                "You confirmed with another account than the one Alfonso uses.",
                "[Try again]",
            ][..],
        ),
        (
            fixture!("ck-account-login-made-up/refused-sign_in_timeout.jsonl"),
            &["The sign-in was not finished in time.", "[Try again]"],
        ),
        (
            fixture!("ck-account-login-made-up/refused-join_declined.jsonl"),
            &[
                "The request to join was declined.",
                "It was declined on another device.",
                "[Try again]",
            ],
        ),
        (
            fixture!("ck-account-login-made-up/refused-enrollment_busy.jsonl"),
            &[
                "This computer is already being added.",
                "Another program is adding this computer already.",
                "[Try again]",
            ],
        ),
        (
            fixture!("ck-account-login-made-up/refused-unsupported_method.jsonl"),
            &[
                "This way of signing in can't be used here.",
                "[GitHub]",
                "[Google]",
                "[Apple]",
                "[Passkey]",
            ],
        ),
        (
            fixture!("ck-account-login-made-up/refused-vault_error.jsonl"),
            &[
                "The vault could not save this computer's key.",
                "[Try again]",
                "[Copy details]",
            ],
        ),
        (
            fixture!("ck-account-login-made-up/refused-unknown-code.jsonl"),
            &[
                "This computer couldn't be added.",
                "[Try again]",
                "[Copy details]",
            ],
        ),
    ] {
        let (run, _) = played(recording, Some(1));
        assert_eq!(read(&run_shown(&run)), words);
        assert!(
            shown(&Facts {
                run: Some(&run),
                ..facts(Place::Fine)
            })
            .is_none(),
            "a failure goes once this computer is in the account after all"
        );
    }
    let (run, _) = played(
        fixture!("ck-account-login-made-up/refused-vault_error.jsonl"),
        Some(1),
    );
    assert_eq!(
        run.details().as_deref(),
        Some("vault_error: The vault could not save this computer's key.")
    );
}

#[test]
fn every_code_of_a_row_gets_that_rows_help() {
    for (help_, codes) in [
        (
            Help::OtherAccount,
            &["account_mismatch", "needs_account", "unproven_account"][..],
        ),
        (
            Help::Again,
            &[
                "sign_in_timeout",
                "transport_error",
                "service_refused",
                "connected_devices_unavailable",
                "enrollment_cancelled",
                "pair_reply_lost",
                "pair_reply_unconfirmed",
            ],
        ),
        (Help::Declined, &["join_declined"]),
        (Help::Busy, &["enrollment_busy"]),
        (Help::Ways, &["unsupported_method"]),
        (Help::Details, &["join_refused", "io_error", "", "new_code"]),
    ] {
        for code in codes {
            assert_eq!(help(code), help_, "{code}");
        }
    }
}

#[test]
fn a_run_that_ends_without_a_word_is_told_from_a_ck_that_is_too_old() {
    let (stopped, _) = played(fixture!("ck-account-login-made-up/stopped.jsonl"), Some(2));
    assert_eq!(
        read(&run_shown(&stopped)),
        [
            "Adding this computer stopped before it was done.",
            "[Try again]"
        ]
    );
    let (old, _) = played("", Some(2));
    assert_eq!(
        read(&run_shown(&old)),
        [
            "Update CortexKit first, then add this computer.",
            "[Open Updates]"
        ]
    );
    let mut lost = Run::new(ACCOUNT, Way::Apple);
    lost.ended(None);
    assert_eq!(read(&run_shown(&lost))[1], "[Try again]");
}

#[test]
fn a_page_that_is_not_the_account_services_ends_the_run_unopened() {
    let mut run = Run::new(ACCOUNT, Way::GitHub);
    let other =
        br#"{"event":"link","url":"https://example.com/enroll","comparison_phrase":"a b c"}"#;
    assert_eq!(run.hear(account_login::line(other), 0), Next::End);
    assert!(!run.running());
    assert_eq!(
        read(&run_shown(&run))[1..],
        ["[Try again]", "[Copy details]"]
    );
    assert!(!run.details().unwrap().contains("example.com"));
}

#[test]
fn trying_again_keeps_the_way_unless_that_way_was_refused() {
    let (timed_out, _) = played(
        fixture!("ck-account-login-made-up/refused-sign_in_timeout.jsonl"),
        Some(1),
    );
    assert_eq!(
        known_way(Some(&timed_out), None, false),
        Some((Way::GitHub, Method::GitHub))
    );
    let (refused, _) = played(
        fixture!("ck-account-login-made-up/refused-unsupported_method.jsonl"),
        Some(1),
    );
    assert_eq!(known_way(Some(&refused), Some(Way::GitHub), false), None);
    assert_eq!(known_way(None, None, false), None);
    assert_eq!(
        known_way(None, Some(Way::Passkey), false),
        Some((Way::Passkey, Method::Passkey))
    );
}

#[test]
fn an_operation_names_the_account_and_never_the_link() {
    let operation = add(ACCOUNT, Method::Apple);
    assert_eq!(
        (
            operation.kind,
            operation.target.as_str(),
            operation.choice.as_str()
        ),
        ("account.add_computer", ACCOUNT, "apple")
    );
    for act in [Act::OpenPage, Act::CopyLink] {
        assert_eq!(page_operation(act, ACCOUNT).unwrap().target, ACCOUNT);
    }
    assert_eq!(page_operation(Act::Cancel, ACCOUNT), None);
}

/// A run that got the app's own sign-in, by `way`, and said this.
fn with_sign_in(way: Way, output: &str) -> (Run, Vec<Next>) {
    let mut run = Run::with_sign_in(ACCOUNT, way, false);
    let next = output
        .lines()
        .map(|text| run.hear(account_login::line(text.as_bytes()), 0))
        .collect();
    (run, next)
}

#[test]
fn a_run_with_the_apps_own_sign_in_opens_no_page_and_says_why_it_needs_one() {
    let (run, next) = with_sign_in(
        Way::GitHub,
        fixture!("ck-account-login-made-up/stopped.jsonl"),
    );
    assert!(next.iter().all(|next| *next == Next::Nothing), "{next:?}");
    assert_eq!(
        read(&run_shown(&run)),
        [
            "Confirm in your browser",
            "Your account has had a computer before, so this one needs a confirmation in the \
             browser.",
            "The page must show these words:",
            "*copper lantern seven*",
            "If it shows others, close it and press Cancel.",
            "[Open the page]",
            "[Copy link]",
            "[Cancel]",
            "The link works once.",
        ]
    );
    // The page the account asks for a second time has its own reason.
    let (run, _) = with_sign_in(
        Way::GitHub,
        &fixture!("login-pair-json-v1/two-links.jsonl")
            .lines()
            .take(4)
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let words = read(&run_shown(&run));
    assert_eq!(words[1], ONCE_MORE);
    assert!(!words.contains(&NOT_THE_FIRST.to_owned()));
}

#[test]
fn while_the_app_waits_its_own_card_speaks_and_a_silent_run_says_what_it_does_later() {
    let (run, _) = with_sign_in(Way::GitHub, "");
    let card = |app_waits| {
        shown(&Facts {
            run: Some(&run),
            app_waits,
            ..facts(Place::Fine)
        })
    };
    assert_eq!(card(true), None);
    assert_eq!(
        read(&card(false).unwrap()),
        [
            "Adding this computer\u{2026}",
            "Asking the account service\u{2026}",
            "[Cancel]"
        ]
    );
}

#[test]
fn a_computer_added_with_the_sign_in_shows_no_card() {
    let done = r#"{"event":"done","account":"acct-example-0001"}"#;
    let (run, _) = with_sign_in(Way::GitHub, done);
    assert!(run.done_with_sign_in());
    for place in [Place::Fine, Place::Unknown] {
        let card = shown(&Facts {
            run: Some(&run),
            ..facts(place)
        });
        assert_eq!(card, None, "{place:?}");
    }
}

#[test]
fn a_failure_after_an_emailed_code_offers_try_again_without_advising_sign_out() {
    let failed = |output: &str, place| {
        let (mut run, _) = with_sign_in(Way::Email, output);
        run.ended(Some(1));
        read(
            &shown(&Facts {
                run: Some(&run),
                signed_in_by: Some(Way::Email),
                ..facts(place)
            })
            .unwrap(),
        )
    };
    let missing = Place::Missing(ACCOUNT);
    assert_eq!(failed("", missing), [STOPPED, "[Try again]"]);
    assert_eq!(failed("", Place::Unknown), [STOPPED, "[Try again]"]);
    assert_eq!(
        failed(
            fixture!("ck-account-login-made-up/refused-sign_in_timeout.jsonl"),
            missing
        ),
        ["The sign-in was not finished in time.", "[Try again]"]
    );
    assert_eq!(
        failed(
            fixture!("ck-account-login-made-up/refused-vault_error.jsonl"),
            missing
        ),
        [
            "mac-garden couldn’t be added yet",
            "Connected Devices didn’t start within a minute.",
            "[Try again]",
        ]
    );
    assert!(
        !failed("", missing)
            .join(" ")
            .to_lowercase()
            .contains("leave your account")
    );
}

/// A run that only got the app's sign-in never showed a page, so nobody can
/// have confirmed with another account.
#[test]
fn a_refused_sign_in_of_the_app_blames_no_page() {
    let (run, _) = with_sign_in(
        Way::Google,
        fixture!("login-pair-signed-in-v1-pretag/other-account.jsonl"),
    );
    assert_eq!(read(&run_shown(&run))[1..], ["[Try again]"]);
    let (run, _) = with_sign_in(
        Way::Google,
        fixture!("login-pair-signed-in-v1-pretag/bad-input.jsonl"),
    );
    assert_eq!(
        read(&run_shown(&run))[1..],
        ["[Try again]", "[Copy details]"]
    );
}

#[test]
fn a_retryable_refusal_uses_desktops_words_not_the_service_message() {
    let connection = "The connection was lost. Your account may have the request already; trying again doesn’t make a second one.";
    for (code, words) in [
        (
            "connected_devices_unavailable",
            "Connected Devices didn’t start within a minute.",
        ),
        (
            "vault_error",
            "Connected Devices didn’t start within a minute.",
        ),
        ("transport_error", connection),
        ("pair_reply_lost", connection),
        ("pair_reply_unconfirmed", connection),
        (
            "enrollment_busy",
            "Another try to add this computer is still running.",
        ),
    ] {
        let output = serde_json::json!({"event": "refused", "code": code, "message": "Raw service message."});
        let (run, _) = with_sign_in(Way::Email, &output.to_string());
        assert_eq!(
            read(&run_shown(&run)),
            ["mac-garden couldn’t be added yet", words, "[Try again]"],
            "{code}"
        );
    }
}
