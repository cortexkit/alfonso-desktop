//! One sign-in for the app and the computer it runs on, in a window. The
//! account library isn't there in a test, so a request to join is only
//! counted, and the joined account is put in its place afterwards.

use alfonso_core::account_login::signed_in_args;
use alfonso_core::panes::computers::add_here::with_sign_in::{JOINS_TOO, sign_in};
use alfonso_core::panes::computers::add_phone::SIGN_IN;
use alfonso_fed::login::{Completion, SignIn};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use super::saved::{CANCELLED, SAVED};
use super::*;

mod retries;

const ADDING: &str = "Adding this computer\u{2026}";
const STOPPED: &str = "Adding this computer stopped before it was done.";
const DONE: &str = r#"{"event":"done","account":"acct-example-0001"}"#;

/// A made-up token that names the account and signs in to nothing.
fn token() -> String {
    let part = |words: &str| URL_SAFE_NO_PAD.encode(words);
    let claims = format!(r#"{{"account_id":"{ACCOUNT}"}}"#);
    [part("{}"), part(&claims), part("example-signature")].join(".")
}

/// The page with the app in no account, and this computer as `status` says.
fn signed_out(status: (Option<i32>, &'static str)) -> Runtime<App> {
    signed_out_with_methods(status, None)
}

fn signed_out_with_methods(
    status: (Option<i32>, &'static str),
    methods: Option<&'static str>,
) -> Runtime<App> {
    // The status is read once more when the app's own account changes.
    let mut rt = page_with_methods(None, &[status, status], methods);
    rt.update(|s, _| {
        s.panes.computers.account = Account::for_test(RuntimeState::NotJoined { reason: None });
    });
    settle(&mut rt, 3);
    let way_in = sign_in_offer(&rt).expect("a way to sign in");
    click_on(&mut rt, way_in);
    settle(&mut rt, 2);
    assert!(labelled(&rt, "GitHub").is_some(), "the ways to sign in");
    crate::gate::take_authorized();
    rt
}

/// The one button that signs in. It asks for an account where this computer
/// has none, and otherwise to join the one that it's in.
fn sign_in_offer(rt: &Runtime<App>) -> Option<&'static str> {
    [SIGN_IN, "Join your account"]
        .into_iter()
        .find(|label| labelled(rt, label).is_some())
}

/// The person picks `way` and finishes it.
fn sign_in_by(rt: &mut Runtime<App>, way: Way) {
    letter(rt, way.key());
    settle(rt, 2);
    if way == Way::Email {
        rt.update(|s, _| {
            let address = Some("sample@example.test".into());
            s.panes.computers.account.sign_in(way, address);
        });
    }
    finish(rt);
}

fn finish(rt: &mut Runtime<App>) {
    let reply = serde_json::json!({
        "account_jwt": token(), "signin_context": "example-context",
    });
    let sign_in = SignIn::complete(reply.to_string().as_bytes(), std::time::Instant::now());
    rt.update(|s, _| s.panes.computers.account.record_signed_in(sign_in.unwrap()));
    settle(rt, 3);
}

/// How many requests of the app itself to join went out.
fn joins(rt: &Runtime<App>) -> usize {
    rt.state.panes.computers.account.key_store_asked()[2]
}

/// The app's own request was let in.
fn app_joined(rt: &mut Runtime<App>, way: Way) {
    rt.update(|s, _| {
        s.panes.computers.account = Account::joined_for_test(ACCOUNT, Some(way));
    });
    settle(rt, 3);
}

fn card(rt: &Runtime<App>) -> bool {
    rect_of(rt, &format!("computers-{}-here", pane_id(rt))).is_some()
}

#[test]
fn the_sentence_and_the_operation_name_this_computer_only_when_it_is_in_no_account() {
    for (status, too) in [
        (NOT_IN, true),
        (CANCELLED, true),
        (SAVED, false),
        (IN, false),
        ((Some(1), recorded!("status-unreachable.json")), false),
        ((Some(5), recorded!("status-account-deleted.json")), false),
    ] {
        let mut rt = signed_out(status);
        assert_eq!(shows(&rt, JOINS_TOO), too, "{status:?}");
        sign_in_by(&mut rt, Way::Google);
        assert_eq!(
            crate::gate::take_authorized(),
            [sign_in(Way::Google, too).unwrap()]
        );
        assert_eq!(script(&rt).started.len(), usize::from(too), "{status:?}");
        assert_eq!(joins(&rt), usize::from(!too), "{status:?}");
    }
}

#[test]
fn one_sign_in_adds_this_computer_first_and_then_the_app() {
    for way in [Way::GitHub, Way::Email] {
        let mut rt = signed_out(NOT_IN);
        sign_in_by(&mut rt, way);
        assert!(shows(&rt, ADDING) && !card(&rt));
        assert_eq!(script(&rt).started, [signed_in_args(way.method(false))]);
        let expected = format!(
            "{{\"account\":\"{ACCOUNT}\",\"account_jwt\":\"{}\",\"signin_context\":\
             \"example-context\"}}\n",
            token()
        );
        assert_eq!(script(&rt).given.len(), 1);
        assert!(
            script(&rt).given[0]
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|line| line.as_bytes() == expected.as_bytes())
        );
        assert_eq!(joins(&rt), 0, "the computer goes first");

        say(&mut rt, DONE);
        assert_eq!(joins(&rt), 1);
        assert!(!shows(&rt, ADDING));
        app_joined(&mut rt, way);
        assert!(shows(&rt, desktop_rules::BOTH_MEMBERS) && !card(&rt));
        exit(&mut rt, Some(0));
        assert!(!card(&rt) && !place(&rt.state).to_do());
        assert_eq!((joins(&rt), script(&rt).started.len()), (0, 1));
        assert_eq!(script(&rt).ended, 0);
        assert!(rt.take_url_requests().is_empty());
    }
}

#[test]
fn the_apps_email_sign_in_uses_the_email_fallback_only_when_ck_offers_it() {
    let workaround =
        "Sign in once more for this computer, with a way that belongs to the same account:";
    for (methods, expected) in [
        (None, "account login --pair --json --signed-in"),
        (
            Some(EMAIL_METHODS),
            "account login --pair --json --signed-in --method email",
        ),
    ] {
        let mut rt = signed_out_with_methods(NOT_IN, methods);
        sign_in_by(&mut rt, Way::Email);
        assert_eq!(script(&rt).started[0].join(" "), expected);
        if methods.is_none() {
            exit(&mut rt, Some(2));
            app_joined(&mut rt, Way::Email);
            assert!(shows(&rt, workaround));
        } else {
            say(&mut rt, recorded!("stopped.jsonl"));
            app_joined(&mut rt, Way::Email);
            assert!(shows(&rt, "Confirm in your browser") && shows(&rt, PHRASE));
            assert!(!shows(&rt, workaround));
            assert!(
                rt.take_url_requests().is_empty(),
                "the fallback still needs a press to open its page"
            );
            click_on(&mut rt, "Open the page");
            assert_eq!(rt.take_url_requests(), [LINK]);
        }
    }
}

/// What the page shows once the app is in, for every other end.
#[test]
fn whatever_becomes_of_the_computer_the_app_joins() {
    let approval = "{\"event\":\"code\",\"code\":\"418207963551\"}\n\
                    {\"event\":\"waiting\",\"for\":\"approval\"}";
    let refused = r#"{"event":"refused","code":"service_refused","message":"It said no."}"#;
    let offer = "Add mac-garden to your account";
    for (output, code, words, button) in [
        (approval, None, "Waiting for approval", "Cancel"),
        (recorded!("stopped.jsonl"), None, PHRASE, "Open the page"),
        (refused, Some(Some(1)), "It said no.", "Try again"),
        ("", Some(Some(1)), STOPPED, "Try again"),
        // The program couldn't be started.
        ("", Some(None), STOPPED, "Try again"),
        // A `ck` too old for it: no word about that.
        ("", Some(Some(2)), offer, ADD),
    ] {
        let mut rt = signed_out(NOT_IN);
        name_here(&mut rt);
        sign_in_by(&mut rt, Way::GitHub);
        say(&mut rt, output);
        if let Some(code) = code {
            exit(&mut rt, code);
        }
        assert_eq!(joins(&rt), 1, "{output} {code:?}");
        app_joined(&mut rt, Way::GitHub);
        assert!(shows(&rt, words), "{output} {code:?}");
        assert!(labelled(&rt, button).is_some(), "{output} {code:?}");
        assert!(rt.take_url_requests().is_empty(), "nobody pressed for it");
        if button == "Try again" {
            click_on(&mut rt, button);
            if output == refused {
                assert_eq!(
                    script(&rt).started.len(),
                    1,
                    "a different sign-in needs a choice"
                );
                settle(&mut rt, 3);
                click_on(&mut rt, "GitHub");
                assert_eq!(
                    script(&rt).started[1].join(" "),
                    "account login --pair --json --method github --account acct-example-0001"
                );
            } else {
                assert_eq!(script(&rt).started[1], signed_in_args(Some(Method::GitHub)));
            }
        } else if button == ADD {
            click_on(&mut rt, button);
            assert_eq!(
                script(&rt).started[1].join(" "),
                "account login --pair --json --method github --account acct-example-0001"
            );
        }
    }
}

/// This computer's name, as Connected Devices has it.
fn name_here(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let mut inventory = s.data.computers.inventory.clone().unwrap();
        inventory.name = Some("mac-garden".into());
        s.data
            .computers
            .apply_devices(alfonso_core::wire::computers::DeviceEvent::Snapshot(
                inventory,
            ));
    });
    settle(rt, 2);
}

#[test]
fn a_page_the_account_asks_for_opens_by_a_press_only() {
    let mut rt = signed_out(NOT_IN);
    sign_in_by(&mut rt, Way::GitHub);
    say(&mut rt, recorded!("stopped.jsonl"));
    app_joined(&mut rt, Way::GitHub);
    settle(&mut rt, 10);
    assert!(rt.take_url_requests().is_empty());
    assert!(shows(
        &rt,
        "Your account has had a computer before, so this one needs a confirmation in the browser."
    ));
    click_on(&mut rt, "Open the page");
    assert_eq!(rt.take_url_requests(), [LINK]);
    settle(&mut rt, 2);
    assert!(labelled(&rt, "Open the page").is_none(), "it opens once");
    assert!(labelled(&rt, "Start over").is_some());
}

#[test]
fn a_silent_program_holds_the_app_up_for_a_minute_at_most() {
    let mut rt = signed_out(NOT_IN);
    sign_in_by(&mut rt, Way::GitHub);
    rt.frame(58.);
    settle(&mut rt, 2);
    assert_eq!(joins(&rt), 0);
    rt.frame(2.5);
    settle(&mut rt, 2);
    assert_eq!((joins(&rt), script(&rt).ended), (1, 0));
    app_joined(&mut rt, Way::GitHub);
    assert!(card(&rt) && shows(&rt, ADDING), "its card follows the run");
    say(&mut rt, DONE);
    assert!(!card(&rt));
}

#[test]
fn cancel_ends_the_program_and_the_sign_in() {
    for by_key in [true, false] {
        let mut rt = signed_out(NOT_IN);
        sign_in_by(&mut rt, Way::GitHub);
        if by_key {
            press(&mut rt, Key::Escape);
        } else {
            click_on(&mut rt, "Cancel");
        }
        settle(&mut rt, 3);
        assert_eq!((script(&rt).ended, joins(&rt)), (1, 0));
        assert!(rt.state.panes.computers.add_here.run().is_none());
        assert!(sign_in_offer(&rt).is_some() && !shows(&rt, ADDING));
        rt.frame(61.);
        settle(&mut rt, 2);
        assert_eq!(joins(&rt), 0, "nothing goes on behind it");
    }
}

/// A saved request or a finished one can appear while the person signs in.
#[test]
fn a_computer_that_started_joining_or_got_in_meanwhile_is_left_alone() {
    for status in [IN, SAVED] {
        let mut rt = signed_out(NOT_IN);
        letter(&mut rt, Way::GitHub.key());
        rt.update(|s, _| {
            let script = s.panes.computers.add_here.script.as_mut().unwrap();
            script.statuses.push_back(status);
            *s.windows.first_mut().window_active = false;
        });
        settle(&mut rt, 2);
        rt.update(|s, _| *s.windows.first_mut().window_active = true);
        settle(&mut rt, 3);
        finish(&mut rt);
        assert!(script(&rt).started.is_empty());
        assert_eq!(joins(&rt), 1);
    }
}

/// This computer waits for its approval while the app's own request failed:
/// signing in again is for the app alone.
#[test]
fn a_run_that_goes_on_is_left_alone_by_the_next_sign_in() {
    let mut rt = signed_out(NOT_IN);
    sign_in_by(&mut rt, Way::GitHub);
    say(&mut rt, r#"{"event":"waiting","for":"approval"}"#);
    click_on(&mut rt, "Try again");
    settle(&mut rt, 2);
    assert!(labelled(&rt, "Google").is_some() && !shows(&rt, JOINS_TOO));
    crate::gate::take_authorized();
    sign_in_by(&mut rt, Way::Google);
    assert_eq!(
        crate::gate::take_authorized(),
        [sign_in(Way::Google, false).unwrap()]
    );
    assert_eq!((script(&rt).started.len(), script(&rt).ended), (1, 0));
    assert_eq!(joins(&rt), 2);
    assert!(shows(&rt, "Waiting for approval"));
}

#[test]
fn a_second_window_shows_the_same_step_and_starts_nothing() {
    let mut rt = signed_out(NOT_IN);
    rt.update(|s, _| {
        s.open_test_window(B);
        *s.windows.get_mut(Some(B)).gate = Gate::settled(crate::gate::now(s));
    });
    in_window(&mut rt, Some(B), |rt| assert!(shows(rt, JOINS_TOO)));
    in_window(&mut rt, None, |rt| sign_in_by(rt, Way::GitHub));
    in_window(&mut rt, Some(B), |rt| assert!(shows(rt, ADDING)));
    assert_eq!(script(&rt).started.len(), 1);
    in_window(&mut rt, Some(B), |rt| click_on(rt, "Cancel"));
    assert_eq!((script(&rt).ended, joins(&rt)), (1, 0));
}

#[test]
fn a_look_only_window_signs_nobody_in() {
    let mut rt = signed_out(NOT_IN);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    letter(&mut rt, Way::GitHub.key());
    settle(&mut rt, 3);
    assert!(rt.state.panes.computers.account.requests.is_empty());
    assert!(script(&rt).started.is_empty());
}

#[test]
fn quitting_ends_the_program() {
    let mut rt = signed_out(NOT_IN);
    sign_in_by(&mut rt, Way::GitHub);
    rt.update(|s, _| crate::source::account_login::quitting(s));
    assert_eq!(script(&rt).ended, 1);
}

#[test]
fn nothing_of_the_sign_in_reaches_the_log() {
    let lines = alfonso_core::log::capture(|| {
        let mut rt = signed_out(NOT_IN);
        sign_in_by(&mut rt, Way::GitHub);
        say(&mut rt, recorded!("stopped.jsonl"));
        say(&mut rt, DONE);
        exit(&mut rt, Some(0));
    });
    let log = lines.join("\n");
    let token = token();
    for hidden in
        token
            .split('.')
            .skip(1)
            .chain(["example-context", ACCOUNT, "copper", "cortexkit.io"])
    {
        assert!(!log.contains(hidden), "{hidden} was logged:\n{log}");
    }
    assert!(log.contains("account login: done"), "{log}");
}
