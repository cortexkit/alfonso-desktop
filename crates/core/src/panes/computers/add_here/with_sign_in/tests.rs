use super::*;
use crate::account_login;

const ACCOUNT: &str = "acct-example-0001";

fn at(began: Instant, seconds: f64) -> Instant {
    began + Duration::from_secs_f64(seconds)
}

/// A run by `way` that said `output` and, where it has, ended with `exit`.
fn played(way: Way, output: &str, exit: Option<Option<i32>>) -> Run {
    let mut run = Run::with_sign_in(ACCOUNT, way);
    for text in output.lines() {
        run.hear(account_login::line(text.as_bytes()));
    }
    if let Some(exit) = exit {
        run.ended(exit);
    }
    run
}

const JOIN: Follows = Follows {
    join: true,
    end_run: false,
};
const JOIN_AND_END: Follows = Follows {
    join: true,
    end_run: true,
};
const NOTHING: Follows = Follows {
    join: false,
    end_run: false,
};

const LINK: &str = fixture!("ck-account-login-made-up/stopped.jsonl");
const DONE: &str = r#"{"event":"done","account":"acct-example-0001"}"#;
const WAITING: &str = r#"{"event":"waiting","for":"approval"}"#;
const REFUSED: &str =
    r#"{"event":"refused","code":"service_refused","message":"The service said no."}"#;

/// Everything the program can say or do, and when the app joins.
#[test]
fn the_app_joins_at_the_first_word_that_decides_and_once() {
    use Way::{Email, GitHub};
    for (way, output, exit, expected) in [
        (GitHub, DONE, None, JOIN),
        (Email, DONE, None, JOIN),
        (GitHub, WAITING, None, JOIN),
        (Email, WAITING, None, JOIN),
        (GitHub, LINK, None, JOIN),
        (Email, LINK, None, JOIN_AND_END),
        (GitHub, REFUSED, None, JOIN),
        (Email, REFUSED, None, JOIN),
        (GitHub, "", Some(Some(2)), JOIN_AND_END),
        (Email, "", Some(Some(2)), JOIN_AND_END),
        (GitHub, "", Some(Some(1)), JOIN),
        (GitHub, "", Some(Some(0)), JOIN),
        (GitHub, "", Some(None), JOIN),
        (
            GitHub,
            r#"{"event":"resumed"}"#,
            Some(Some(2)),
            JOIN, // It knew the arguments, so it isn't too old.
        ),
        // None of these decides anything.
        (GitHub, "", None, NOTHING),
        (GitHub, r#"{"event":"resumed"}"#, None, NOTHING),
        (GitHub, r#"{"event":"progress"}"#, None, NOTHING),
        (GitHub, "not a line of the program", None, NOTHING),
    ] {
        let began = Instant::now();
        let mut turn = Turn::after(began);
        let silent = played(way, "", None);
        assert_eq!(turn.look(&silent, began), NOTHING);
        let run = played(way, output, exit);
        assert_eq!(
            turn.look(&run, began),
            expected,
            "{way:?} {output} {exit:?}"
        );
        if expected.join {
            let later = turn.look(&run, at(began, 100.));
            assert!(!later.join, "asked twice: {way:?} {output} {exit:?}");
        }
    }
}

#[test]
fn a_silent_program_holds_the_app_up_for_a_minute_and_is_followed_after_it() {
    let began = Instant::now();
    let mut turn = Turn::after(began);
    let silent = played(Way::Email, "", None);
    assert_eq!(turn.look(&silent, at(began, 59.9)), NOTHING);
    assert_eq!(turn.look(&silent, at(began, 60.)), JOIN);
    assert_eq!(turn.look(&silent, at(began, 61.)), NOTHING);
    let link = played(Way::Email, LINK, None);
    assert_eq!(
        turn.look(&link, at(began, 62.)),
        Follows {
            join: false,
            end_run: true
        },
        "a page that would turn the person away is never shown, however late"
    );
}

#[test]
fn a_sign_in_is_for_this_computer_only_where_it_is_known_to_be_in_no_account() {
    use Standing::{AccountDeleted, In, NotIn};
    let choosing = Joining::Choosing;
    assert!(joins_too(&choosing, Some(&NotIn), None));
    assert!(joins_too(
        &Joining::HasAccount {
            ways: vec![Way::GitHub],
            tried: Way::Email,
        },
        Some(&NotIn),
        None
    ));
    for here in [None, Some(In(ACCOUNT.into())), Some(AccountDeleted)] {
        assert!(!joins_too(&choosing, here.as_ref(), None), "{here:?}");
    }
    assert!(!joins_too(&Joining::EmailAddress, Some(&NotIn), None));
    let goes_on = played(Way::GitHub, LINK, None);
    assert!(
        !joins_too(&choosing, Some(&NotIn), Some(&goes_on)),
        "this computer is being added already"
    );
    let failed = played(Way::GitHub, REFUSED, None);
    assert!(joins_too(&choosing, Some(&NotIn), Some(&failed)));
}

#[test]
fn the_operation_names_the_computer_exactly_when_the_sentence_stood_there() {
    let alone = sign_in(Way::Email, false).unwrap();
    assert_eq!(Some(&alone), Action::Way(Way::Email).operation("").as_ref());
    let both = sign_in(Way::Email, true).unwrap();
    assert_eq!(
        (both.kind, both.target.as_str()),
        ("account.sign_in", "Email")
    );
    assert_eq!(both.choice, "account.sign_in_and_add_computer");
    assert_eq!(
        sentence().words,
        "This computer joins your account, too, if it\u{2019}s the first one in it."
    );
}

/// Every recorded run of the real program, line by line: the line at which
/// the app joins, whether the run is then ended, and what the page says once
/// the program has ended.
#[test]
fn each_recorded_run_lets_the_app_join_at_its_first_line() {
    use super::super::{Facts, Next, Place, Shown, shown};
    const RECORDED: &str = "01K00000000000000000000F02";
    let approval = "Waiting for approval";
    let browser = "Confirm in your browser";
    let refused_input = "The sign-in from the app could not be read, so nothing was sent. Update \
                         the app and ck account, then start again in the app.";
    let mismatch = "Account mismatch: expected 01K00000000000000000000F02, but the sign-in used \
                    01K00000000000000000000F99; refusing to sign.";
    for (output, exit, first, last) in [
        (
            fixture!("login-pair-signed-in-v1-pretag/joined.jsonl"),
            0,
            None,
            None,
        ),
        (
            fixture!("login-pair-signed-in-v1-pretag/retired-key.jsonl"),
            0,
            None,
            None,
        ),
        (
            fixture!("login-pair-signed-in-v1-pretag/waiting-for-approval.jsonl"),
            0,
            Some(approval),
            None,
        ),
        (
            fixture!("login-pair-signed-in-v1-pretag/not-first-computer.jsonl"),
            0,
            Some(browser),
            None,
        ),
        (
            fixture!("login-pair-signed-in-v1-pretag/not-first-computer-at-registration.jsonl"),
            0,
            Some(browser),
            None,
        ),
        (
            fixture!("login-pair-signed-in-v1-pretag/bad-input.jsonl"),
            1,
            Some(refused_input),
            Some(refused_input),
        ),
        (
            fixture!("login-pair-signed-in-v1-pretag/other-account.jsonl"),
            1,
            Some(mismatch),
            Some(mismatch),
        ),
    ] {
        for way in [Way::Google, Way::Email] {
            let began = Instant::now();
            let mut turn = Turn::after(began);
            let mut run = Run::with_sign_in(RECORDED, way);
            let title = |run: &Run| {
                let card = shown(&Facts {
                    place: if run.done() {
                        Place::Fine
                    } else {
                        Place::Missing(RECORDED)
                    },
                    run: Some(run),
                    app_waits: false,
                    name: None,
                    signed_in_by: Some(way),
                    choosing: false,
                    folded: false,
                    waiting: Default::default(),
                });
                card.map(|card| match card {
                    Shown::Card { title, .. } => title,
                    Shown::Folded(..) => panic!("nobody folded it"),
                })
            };
            let mut ended = false;
            for (at, text) in output.lines().enumerate() {
                let line = account_login::line(text.as_bytes());
                assert!(matches!(line, account_login::Line::Event(_)), "{text}");
                assert_eq!(run.hear(line), Next::Nothing, "a page opened by itself");
                let follows = turn.look(&run, began);
                assert_eq!(follows.join, at == 0, "{text}");
                if at == 0 {
                    assert_eq!(title(&run).as_deref(), first, "{text}");
                }
                if follows.end_run {
                    ended = true;
                    break;
                }
            }
            assert_eq!(ended, way == Way::Email && first == Some(browser));
            if !ended {
                run.ended(Some(exit));
                assert_eq!(title(&run).as_deref(), last);
                assert_eq!(turn.look(&run, began), NOTHING);
            }
        }
    }
}
