//! The card in a window, with a recorded program in place of `ck`. No test
//! starts a program or opens a browser.

use alfonso_core::gate::Gate;
use alfonso_core::panes::computers::add_here::add;
use alfonso_core::panes::computers::add_phone::READING_ACCOUNT;
use alfonso_fed::RuntimeState;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::screen_tests::{click, keyboard_at, labelled, rect_of, settle, top_of, window_of};
use crate::source::account_login::Script;
use crate::source::desktop_account::Driver as Account;

const ACCOUNT: &str = "acct-example-0001";
const ADD: &str = "Add this computer\u{2026}";
const LINK: &str =
    "https://account.cortexkit.io/v1/machine/enroll?flow_id=example-flow&open_token=example-token";
const PHRASE: &str = "copper lantern seven";
/// The second window's key.
const B: &str = "b";

macro_rules! recorded {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/ck-account-login-made-up/",
            $name
        ))
    };
}

mod saved;
mod with_sign_in;

const NOT_IN: (Option<i32>, &str) = (Some(0), recorded!("status-not-in-an-account.json"));
const IN: (Option<i32>, &str) = (Some(0), recorded!("status-in-an-account.json"));
const EMAIL_METHODS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/fixtures/login-email-json-v1/methods.jsonl"
));

/// The Computers page with the app in the account, whose sign-in was `way`,
/// and the answers `ck account status` gives in turn.
fn page(way: Option<Way>, statuses: &[(Option<i32>, &'static str)]) -> Runtime<App> {
    page_with_methods(way, statuses, None)
}

fn page_with_methods(
    way: Option<Way>,
    statuses: &[(Option<i32>, &'static str)],
    methods: Option<&'static str>,
) -> Runtime<App> {
    let mut rt = window_of((1200., 1100.));
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        s.panes.computers.account = Account::joined_for_test(ACCOUNT, way);
        s.panes.computers.add_here.script = Some(Script {
            statuses: statuses.iter().copied().collect(),
            methods,
            ..Script::default()
        });
        *s.windows.first_mut().window_active = true;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 4);
    crate::gate::take_authorized();
    rt
}

fn pane_id(rt: &Runtime<App>) -> u64 {
    rt.state
        .shown_panes(rt.state.windows.first_id())
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .unwrap()
        .0
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn letter(rt: &mut Runtime<App>, letter: &str) {
    press(rt, Key::Text(letter.into()));
}

/// Presses the button `label`, brought into sight first as a person would.
fn click_on(rt: &mut Runtime<App>, label: &str) {
    let list = format!("computers-{}", pane_id(rt));
    let button = labelled(rt, label).unwrap_or_else(|| panic!("no {label}"));
    let [_, top, _, height] = rect_of(rt, &list).expect("the page");
    if button[1] < top || button[1] + button[3] > top + height {
        let mut all = rt.elements().into_iter();
        let key = all.find_map(|e| (e.label.as_deref() == Some(label)).then_some(e.key)?);
        let key = key.expect("the button's key");
        rt.update(move |_, tx| tx.scroll_into_view_in(list.clone(), key.clone()));
        settle(rt, 3);
    }
    let button = labelled(rt, label).unwrap_or_else(|| panic!("no {label}"));
    click(rt, button);
    rt.frame(0.);
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

fn script(rt: &Runtime<App>) -> &Script {
    rt.state.panes.computers.add_here.script.as_ref().unwrap()
}

/// The program prints these lines.
fn say(rt: &mut Runtime<App>, output: &str) {
    rt.update(|s, _| s.panes.computers.add_here.say(output));
    settle(rt, 3);
}

fn exit(rt: &mut Runtime<App>, code: Option<i32>) {
    rt.update(|s, _| s.panes.computers.add_here.exit(code));
    settle(rt, 3);
}

fn first_lines(output: &str, count: usize) -> String {
    output
        .lines()
        .take(count)
        .map(|line| format!("{line}\n"))
        .collect()
}

#[test]
fn a_removed_machine_key_requires_a_fresh_press_for_the_same_account() {
    let removed = r#"{"signed_in":true,"reachable":true,"account_id":"acct-example-0001","computer":{"revoked":true},"error":{"code":"machine_revoked"}}"#;
    let mut rt = page(Some(Way::GitHub), &[(Some(1), removed)]);
    assert!(script(&rt).started.is_empty());
    click_on(&mut rt, ADD);
    assert_eq!(script(&rt).started.len(), 1);
    assert_eq!(
        script(&rt).started[0].join(" "),
        "account login --pair --json --method github --account acct-example-0001"
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [add(ACCOUNT, Method::GitHub)]
    );
}

#[test]
fn a_working_key_without_connected_devices_offers_only_the_terminal_step() {
    let mut rt = page(Some(Way::GitHub), &[IN, IN, IN]);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let back = |rt: &mut Runtime<App>, reply| {
        rt.update(|s, _| {
            s.panes
                .computers
                .add_here
                .script
                .as_mut()
                .unwrap()
                .memberships
                .push_back(reply);
            *s.windows.first_mut().window_active = false;
        });
        settle(rt, 2);
        rt.update(|s, _| *s.windows.first_mut().window_active = true);
        settle(rt, 3);
    };
    back(
        &mut rt,
        Err(subc_client_rs::CallError::Module(
            subc_protocol::ErrorBody::new("not_enrolled", "test"),
        )),
    );
    let title = "Finish connecting this computer in Terminal";
    assert!(shows(&rt, title));
    assert!(labelled(&rt, ADD).is_none());
    assert!(!shows(&rt, desktop_rules::BOTH_MEMBERS));
    // Returning to a signed-in computer does not take the keyboard from
    // another pane. The letter shortcut belongs to Computers.
    let pane = pane_id(&rt);
    rt.update(move |s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(pane), false);
    });
    settle(&mut rt, 2);
    assert_eq!(keyboard_at(&rt), Some(pane_key(pane)));
    letter(&mut rt, "l");
    settle(&mut rt, 3);
    assert_eq!(
        clipboard.content().unwrap().text(),
        "ck account login --pair"
    );
    back(
        &mut rt,
        Ok(br#"{"account_id":"acct-example-0001"}"#.to_vec()),
    );
    assert!(!shows(&rt, title));
    assert!(shows(&rt, desktop_rules::BOTH_MEMBERS));
    assert!(rt.take_url_requests().is_empty());
    assert!(script(&rt).started.is_empty());
}

#[test]
fn one_press_starts_one_program_and_opens_one_page() {
    let mut rt = page(Some(Way::GitHub), &[NOT_IN]);
    settle(&mut rt, 10);
    assert!(
        script(&rt).started.is_empty() && rt.take_url_requests().is_empty(),
        "nothing starts by itself"
    );
    click_on(&mut rt, ADD);
    let arguments = "account login --pair --json --method github --account acct-example-0001";
    assert_eq!(script(&rt).started.len(), 1);
    assert_eq!(script(&rt).started[0].join(" "), arguments);
    assert_eq!(
        crate::gate::take_authorized(),
        [add(ACCOUNT, Method::GitHub)]
    );
    assert!(rt.take_url_requests().is_empty(), "no page is named yet");

    say(&mut rt, &first_lines(recorded!("done.jsonl"), 2));
    assert_eq!(rt.take_url_requests(), [LINK]);
    assert!(shows(&rt, PHRASE));
    say(&mut rt, &first_lines(recorded!("done.jsonl"), 1));
    settle(&mut rt, 10);
    letter(&mut rt, "i");
    assert!(
        rt.take_url_requests().is_empty(),
        "a page was opened without a press"
    );
    assert_eq!(script(&rt).started.len(), 1, "a second program was started");

    // A page can be opened once, so there is no second way to it: starting
    // over ends the program and asks for a new page.
    assert!(labelled(&rt, "Open the page").is_none());
    click_on(&mut rt, "Start over");
    assert_eq!((script(&rt).ended, script(&rt).started.len()), (1, 1));
    exit(&mut rt, None);
    assert_eq!((script(&rt).ended, script(&rt).started.len()), (1, 2));
    assert_eq!(script(&rt).started[1].join(" "), arguments);
    assert_eq!(
        crate::gate::take_authorized(),
        [add(ACCOUNT, Method::GitHub)]
    );
    assert!(rt.take_url_requests().is_empty() && !shows(&rt, PHRASE));
    say(&mut rt, &first_lines(recorded!("done.jsonl"), 2));
    assert_eq!(rt.take_url_requests(), [LINK]);
}

#[test]
fn a_press_the_gate_refuses_starts_nothing() {
    let mut rt = page(Some(Way::GitHub), &[NOT_IN]);
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::default());
    click_on(&mut rt, ADD);
    assert!(script(&rt).started.is_empty());
    assert!(labelled(&rt, ADD).is_some());
}

#[test]
fn a_look_only_window_starts_nothing_and_says_so() {
    let mut rt = page(Some(Way::GitHub), &[NOT_IN]);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    assert!(!shows(&rt, LOOK_ONLY));
    click_on(&mut rt, ADD);
    settle(&mut rt, 2);
    assert!(script(&rt).started.is_empty());
    assert!(shows(&rt, LOOK_ONLY));
}

#[test]
fn cancel_ends_the_program_and_the_offer_comes_back() {
    let mut rt = page(Some(Way::GitHub), &[NOT_IN]);
    click_on(&mut rt, ADD);
    say(&mut rt, &first_lines(recorded!("done.jsonl"), 2));
    rt.take_url_requests();
    click_on(&mut rt, "Cancel");
    settle(&mut rt, 2);
    assert_eq!(script(&rt).ended, 1);
    assert!(rt.state.panes.computers.add_here.run().is_none());
    assert!(labelled(&rt, ADD).is_some() && !shows(&rt, PHRASE));
    assert_eq!(script(&rt).started.len(), 1);
}

#[test]
fn cancelling_email_waits_for_the_program_to_exit_before_another_way_can_start() {
    let mut rt = page_with_methods(None, &[NOT_IN; 4], Some(EMAIL_METHODS));
    click_on(&mut rt, ADD);
    click_on(&mut rt, "Email");
    assert_eq!(
        script(&rt).started[0],
        [
            "account",
            "login",
            "--pair",
            "--json",
            "--method",
            "email",
            "--account",
            ACCOUNT,
        ]
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [alfonso_core::gate::Operation {
            kind: "account.add_computer",
            target: ACCOUNT.into(),
            choice: "email".into(),
        }]
    );

    say(&mut rt, &first_lines(recorded!("stopped.jsonl"), 2));
    assert_eq!(rt.take_url_requests(), [LINK]);
    assert!(shows(&rt, PHRASE));
    assert!(shows(
        &rt,
        "One of your devices has to allow this computer. If nobody answers, it gets in after 48 hours, or 7 days."
    ));

    // The browser showed its refusal. The program sends no event for it.
    click_on(&mut rt, "Cancel");
    assert_eq!(script(&rt).ended, 1);
    assert!(!wire::may_begin(&rt.state));
    click_on(&mut rt, ADD);
    letter(&mut rt, "2");
    assert_eq!(script(&rt).started.len(), 1);
    assert!(crate::gate::take_authorized().is_empty());

    exit(&mut rt, None);
    assert_eq!(
        script(&rt).started.len(),
        1,
        "nothing starts without a new press"
    );
    assert!(wire::may_begin(&rt.state));
    letter(&mut rt, "2");
    assert_eq!(script(&rt).started.len(), 2);
    assert_eq!(
        crate::gate::take_authorized(),
        [add(ACCOUNT, Method::Google)]
    );
    say(&mut rt, &first_lines(recorded!("stopped.jsonl"), 2));
    assert!(!shows(
        &rt,
        "One of your devices has to allow this computer. If nobody answers, it gets in after 48 hours, or 7 days."
    ));
}

#[test]
fn a_new_methods_answer_leaves_visible_choices_alone_until_the_next_visit() {
    let mut rt = page(None, &[NOT_IN; 4]);
    click_on(&mut rt, ADD);
    assert!(labelled(&rt, "Passkey").is_some());
    assert!(labelled(&rt, "Email").is_none());
    rt.update(|s, _| {
        s.panes.computers.add_here.script.as_mut().unwrap().methods = Some(EMAIL_METHODS);
        *s.windows.first_mut().window_active = false;
    });
    settle(&mut rt, 3);
    rt.update(|s, _| *s.windows.first_mut().window_active = true);
    settle(&mut rt, 3);
    assert_eq!(script(&rt).status_reads, 2);
    assert!(labelled(&rt, "Email").is_none());

    rt.update(|s, _| crate::pane_alone(s, Component::Fleet));
    settle(&mut rt, 3);
    rt.update(|s, _| crate::pane_alone(s, Component::Computers));
    rt.frame(0.);
    assert!(
        labelled(&rt, "Email").is_some(),
        "the card stands in the first frame, with what the last look found"
    );
    settle(&mut rt, 3);
    assert!(labelled(&rt, "Email").is_some());
}

#[test]
fn email_sign_in_output_does_not_log_secrets_even_in_unknown_events() {
    let mut rt = page_with_methods(None, &[NOT_IN; 4], Some(EMAIL_METHODS));
    click_on(&mut rt, ADD);
    click_on(&mut rt, "Email");
    let log = alfonso_core::log::capture(|| {
        say(
            &mut rt,
            &first_lines(recorded!("done-after-approval.jsonl"), 4),
        );
        say(
            &mut rt,
            r#"{"event":"redacted-address@example.test"}
{"event":"refused","code":"redacted-refusal@example.test","message":"Other words"}"#,
        );
    })
    .join("\n");
    for words in [
        "account login: link",
        "account login: code",
        "account login: refused with an unusual code",
        "account login: skipped an unknown event",
    ] {
        assert!(log.contains(words), "{log}");
    }
    for secret in [
        LINK,
        "example-token",
        PHRASE,
        "418207963551",
        "redacted-address",
        "redacted-refusal",
    ] {
        assert!(!log.contains(secret), "{log}");
    }
}

#[test]
fn leaving_the_account_or_quitting_ends_the_program() {
    let mut rt = page(Some(Way::GitHub), &[NOT_IN]);
    click_on(&mut rt, ADD);
    rt.update(|s, _| {
        s.panes
            .computers
            .account
            .record_state(RuntimeState::NotJoined { reason: None })
    });
    settle(&mut rt, 3);
    assert_eq!(script(&rt).ended, 1);
    assert!(rt.state.panes.computers.add_here.run().is_none());

    let mut rt = page(Some(Way::GitHub), &[NOT_IN]);
    click_on(&mut rt, ADD);
    rt.update(|s, _| crate::source::account_login::quitting(s));
    assert_eq!(script(&rt).ended, 1);
}

/// What isn't known about this computer must read as before, never as "in
/// no account".
#[test]
fn an_unknown_status_shows_nothing_new() {
    let known = page(Some(Way::GitHub), &[NOT_IN]);
    assert!(rect_of(&known, &format!("computers-{}-here", pane_id(&known))).is_some());
    for status in [
        None,
        Some((Some(0), "")),
        Some((Some(0), "{\"signed_in\":\"no\"}")),
        Some((Some(2), "")),
        Some((Some(1), recorded!("status-removed.json"))),
        Some((Some(1), recorded!("status-unreachable.json"))),
        Some(IN),
    ] {
        let rt = page(Some(Way::GitHub), status.as_slice());
        assert_eq!(script(&rt).status_reads, 1);
        assert!(
            rect_of(&rt, &format!("computers-{}-here", pane_id(&rt))).is_none(),
            "{status:?} showed the card"
        );
        // The computer is named as a member only where that is known.
        let both = status == Some(IN);
        assert_eq!(shows(&rt, desktop_rules::BOTH_MEMBERS), both);
        assert_eq!(shows(&rt, desktop_rules::MEMBER), !both);
        assert!(!place(&rt.state).to_do());
    }
}

#[test]
fn a_computer_in_another_account_or_a_deleted_one_says_so() {
    let other = r#"{"signed_in":true,"account_id":"acct-example-0002","computer":null}"#;
    let rt = page(None, &[(Some(0), other)]);
    assert!(shows(&rt, rules::OTHER_ACCOUNT));
    assert!(!shows(&rt, desktop_rules::MEMBER));
    assert!(labelled(&rt, "Hold to leave your account").is_some());

    let mut rt = page(None, &[(Some(5), recorded!("status-account-deleted.json"))]);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    assert!(shows(&rt, "The account of this computer was deleted."));
    click_on(&mut rt, "Copy");
    assert_eq!(clipboard.content().unwrap().text(), "ck account forget");
}

#[test]
fn a_computer_in_an_account_offers_to_join_it() {
    let mut rt = page(None, &[IN]);
    rt.update(|s, _| {
        s.panes.computers.account = Account::for_test(RuntimeState::NotJoined { reason: None });
        if let Some(Ok(list)) = &mut s.data.computers.read {
            list.devices.clear();
        }
    });
    settle(&mut rt, 3);
    assert!(labelled(&rt, "Join your account").is_some());
    assert!(labelled(&rt, "Sign in or create an account").is_none());
}

/// The status is read when something may have changed it, and not again
/// while nothing did.
#[test]
fn the_status_is_read_at_each_visit_and_after_each_run_but_on_no_timer() {
    let mut rt = page(Some(Way::GitHub), &[NOT_IN; 8]);
    assert_eq!(script(&rt).status_reads, 1);
    for _ in 0..20 {
        rt.frame(30.);
    }
    assert_eq!(script(&rt).status_reads, 1, "a timer read it");

    click_on(&mut rt, ADD);
    say(&mut rt, recorded!("refused-vault_error.jsonl"));
    rt.update(|s, _| s.panes.computers.add_here.exit(Some(1)));
    settle(&mut rt, 3);
    assert_eq!(script(&rt).status_reads, 2);
    assert!(shows(&rt, "The vault could not save this computer's key."));

    rt.update(|s, _| *s.windows.first_mut().window_active = false);
    settle(&mut rt, 2);
    rt.update(|s, _| *s.windows.first_mut().window_active = true);
    settle(&mut rt, 2);
    assert_eq!(script(&rt).status_reads, 3, "the person came back");
    assert!(shows(&rt, "The vault could not save this computer's key."));

    rt.update(|s, _| {
        let mut inventory = s.data.computers.inventory.clone().unwrap();
        inventory.name = Some("renamed-studio".into());
        s.data
            .computers
            .apply_devices(alfonso_core::wire::computers::DeviceEvent::Snapshot(
                inventory,
            ));
    });
    settle(&mut rt, 2);
    assert_eq!(script(&rt).status_reads, 4, "this computer has a new name");

    rt.update(|s, _| crate::pane_alone(s, Component::Fleet));
    settle(&mut rt, 2);
    rt.update(|s, _| crate::pane_alone(s, Component::Computers));
    settle(&mut rt, 3);
    assert_eq!(script(&rt).status_reads, 5, "the page was opened again");
    assert!(
        labelled(&rt, ADD).is_some(),
        "a new visit puts the failure away"
    );
    assert!(shows(&rt, "Add renamed-studio to your account"));
}

/// One refusal for each group of codes, each from the program's lines to
/// the words and buttons in the window.
#[test]
fn a_refusal_says_what_helps_and_try_again_is_a_press_of_its_own() {
    for (output, headline, helps) in [
        (
            recorded!("refused-account_mismatch.jsonl"),
            "That sign-in was for another account.",
            Some("You confirmed with another account than the one Alfonso uses."),
        ),
        (
            recorded!("refused-sign_in_timeout.jsonl"),
            "The sign-in was not finished in time.",
            None,
        ),
        (
            recorded!("refused-join_declined.jsonl"),
            "The request to join was declined.",
            Some("It was declined on another device."),
        ),
        (
            recorded!("refused-enrollment_busy.jsonl"),
            "This computer is already being added.",
            Some("Another program is adding this computer already."),
        ),
        (
            recorded!("refused-unknown-code.jsonl"),
            "This computer couldn't be added.",
            None,
        ),
        (
            recorded!("stopped.jsonl"),
            "Adding this computer stopped before it was done.",
            None,
        ),
    ] {
        let mut rt = page(Some(Way::Google), &[NOT_IN; 4]);
        click_on(&mut rt, ADD);
        say(&mut rt, output);
        rt.update(|s, _| s.panes.computers.add_here.exit(Some(1)));
        settle(&mut rt, 3);
        assert!(shows(&rt, headline), "{headline}");
        assert!(helps.is_none_or(|words| shows(&rt, words)), "{headline}");
        crate::gate::take_authorized();
        click_on(&mut rt, "Try again");
        assert_eq!(script(&rt).started.len(), 2, "{headline}");
        assert_eq!(
            crate::gate::take_authorized(),
            [add(ACCOUNT, Method::Google)],
            "{headline}"
        );
        rt.take_url_requests();
        say(&mut rt, &first_lines(recorded!("done-resumed.jsonl"), 2));
        assert_eq!(rt.take_url_requests(), [LINK], "a new press, a new page");
        assert!(shows(&rt, "Going on with the request from before."));
    }
}

#[test]
fn a_way_the_service_refuses_is_followed_by_the_others() {
    let mut rt = page(Some(Way::Apple), &[NOT_IN; 3]);
    click_on(&mut rt, ADD);
    say(&mut rt, recorded!("refused-unsupported_method.jsonl"));
    assert!(labelled(&rt, "Try again").is_none());
    exit(&mut rt, Some(1));
    letter(&mut rt, "2");
    assert_eq!(script(&rt).started.len(), 2);
    assert!(script(&rt).started[1].join(" ").contains("--method google"));
}

#[test]
fn copy_details_gives_the_code_and_the_message() {
    let mut rt = page(Some(Way::GitHub), &[NOT_IN; 3]);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    click_on(&mut rt, ADD);
    say(&mut rt, recorded!("refused-vault_error.jsonl"));
    click_on(&mut rt, "Copy details");
    assert_eq!(
        clipboard.content().unwrap().text(),
        "vault_error: The vault could not save this computer's key."
    );
}

#[test]
fn a_ck_too_old_for_this_leads_to_the_updates_page() {
    let mut rt = page(Some(Way::GitHub), &[NOT_IN; 3]);
    click_on(&mut rt, ADD);
    rt.update(|s, _| s.panes.computers.add_here.exit(Some(2)));
    settle(&mut rt, 3);
    assert!(shows(
        &rt,
        "Update CortexKit first, then add this computer."
    ));
    click_on(&mut rt, "Open Updates");
    settle(&mut rt, 3);
    assert!(
        rt.state
            .shown_panes(rt.state.windows.first_id())
            .iter()
            .any(|(_, component)| *component == Component::Settings)
    );
}

#[test]
fn a_page_of_another_service_is_not_opened_and_ends_the_program() {
    let mut rt = page(Some(Way::GitHub), &[NOT_IN; 3]);
    click_on(&mut rt, ADD);
    say(
        &mut rt,
        r#"{"event":"link","url":"https://example.com/enroll","comparison_phrase":"a b c"}"#,
    );
    assert!(rt.take_url_requests().is_empty());
    assert!(rt.state.panes.computers.add_here.run().is_some());
    assert!(!rt.state.panes.computers.add_here.run().unwrap().running());
    assert!(labelled(&rt, "Copy details").is_some());
}

#[test]
fn copying_the_link_says_where_to_open_it() {
    let mut rt = page(Some(Way::GitHub), &[NOT_IN]);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    click_on(&mut rt, ADD);
    say(&mut rt, &first_lines(recorded!("done.jsonl"), 2));
    let where_to = "Open the link on this computer. It works once.";
    assert!(!shows(&rt, where_to));
    click_on(&mut rt, "Copy link");
    settle(&mut rt, 3);
    assert_eq!(clipboard.content().unwrap().text(), LINK);
    assert!(shows(&rt, where_to));
}

/// Connected Devices learns of this computer some seconds after `ck` says
/// it is done.
#[test]
fn after_it_is_done_the_list_is_asked_again_until_it_is_there() {
    let mut rt = page(Some(Way::GitHub), &[NOT_IN, IN]);
    rt.update(|s, _| {
        if let Some(Ok(list)) = &mut s.data.computers.read {
            list.registry = "waiting".into();
        }
    });
    settle(&mut rt, 2);
    let waiting = "Your other computers show here once this computer is in your account.";
    assert!(
        !shows(&rt, waiting),
        "the card that adds it says so already"
    );
    click_on(&mut rt, ADD);
    say(&mut rt, recorded!("done.jsonl"));
    assert!(shows(&rt, READING_ACCOUNT) && !shows(&rt, waiting));
    assert!(rt.elements().iter().any(|e| {
        e.text
            .as_ref()
            .is_some_and(|t| t.ends_with(" is in your account."))
    }));
    // Connected Devices refuses each time it is asked, for two seconds.
    let mut asked = 0;
    for _ in 0..20 {
        if rt.state.data.computers.due() {
            asked += 1;
            rt.update(|s, _| {
                s.data.computers.begin_read();
                s.data
                    .computers
                    .apply_read(Err("Connected Devices isn't ready.".into()));
            });
        }
        rt.frame(0.1);
    }
    assert!(
        (4..=5).contains(&asked),
        "asked {asked} times in two seconds, not every half second"
    );
    rt.frame(31.);
    settle(&mut rt, 2);
    assert!(
        !rt.state.panes.computers.add_here.settling(),
        "the app went on asking"
    );
    // The account has it, only the list isn't here yet.
    assert!(shows(&rt, READING_ACCOUNT) && !shows(&rt, waiting));
}

/// Draws the window `key` and gives what `look` sees there.
fn in_window<T>(
    rt: &mut Runtime<App>,
    key: Option<&str>,
    look: impl FnOnce(&mut Runtime<App>) -> T,
) -> T {
    rt.set_window_key(key);
    settle(rt, 3);
    let seen = look(rt);
    rt.set_window_key(None);
    seen
}

#[test]
fn two_windows_show_one_run_and_either_ends_it() {
    let mut rt = page(Some(Way::GitHub), &[NOT_IN; 4]);
    rt.update(|s, _| {
        s.open_test_window(B);
        *s.windows.get_mut(Some(B)).gate = Gate::settled(crate::gate::now(s));
    });
    in_window(&mut rt, Some(B), |rt| {
        assert!(labelled(rt, ADD).is_some(), "the same offer in both")
    });
    in_window(&mut rt, None, |rt| click_on(rt, ADD));
    rt.update(|s, _| {
        s.panes
            .computers
            .add_here
            .say(&first_lines(recorded!("done.jsonl"), 2))
    });
    in_window(&mut rt, None, |rt| assert!(shows(rt, PHRASE)));
    in_window(&mut rt, Some(B), |rt| {
        assert!(shows(rt, PHRASE), "the same words in both");
        letter(rt, "i");
    });
    assert_eq!(rt.take_url_requests(), [LINK], "one page for one press");
    assert_eq!(script(&rt).started.len(), 1);
    in_window(&mut rt, Some(B), |rt| click_on(rt, "Cancel"));
    assert_eq!(script(&rt).ended, 1);
    in_window(&mut rt, None, |rt| {
        assert!(!shows(rt, PHRASE) && labelled(rt, ADD).is_some())
    });
}

#[test]
fn nothing_that_finishes_the_sign_in_reaches_the_log() {
    let lines = alfonso_core::log::capture(|| {
        let mut rt = page(Some(Way::GitHub), &[NOT_IN; 3]);
        click_on(&mut rt, ADD);
        say(
            &mut rt,
            &first_lines(recorded!("done-after-approval.jsonl"), 4),
        );
        say(
            &mut rt,
            r#"{"event":"link","url":"https://account.cortexkit.io/broken"}"#,
        );
        say(&mut rt, recorded!("refused-vault_error.jsonl"));
        rt.update(|s, _| s.panes.computers.add_here.exit(Some(1)));
        settle(&mut rt, 2);
    });
    let log = lines.join("\n");
    for hidden in [
        "example-token",
        "example-flow",
        "cortexkit.io",
        "copper",
        "418207963551",
        "418 207",
        ACCOUNT,
    ] {
        assert!(!log.contains(hidden), "{hidden} was logged:\n{log}");
    }
    for told in [
        "account login: link",
        "account login: code",
        "account login: refused vault_error",
    ] {
        assert!(log.contains(told), "{told} is missing:\n{log}");
    }
}

#[test]
fn the_card_takes_the_keyboard_after_the_apps_own_sign_in_only() {
    let add_key = |rt: &Runtime<App>| button_key(pane_id(rt), rules::ADD_ID, Act::Add);
    let mut rt = page(Some(Way::GitHub), &[NOT_IN]);
    assert_eq!(keyboard_at(&rt), Some(add_key(&rt)));
    letter(&mut rt, "n");
    assert!(
        labelled(&rt, "Add it\u{2026}").is_some(),
        "the card's keys work while its button has the keyboard"
    );

    let rt = page(None, &[NOT_IN]);
    assert_ne!(
        keyboard_at(&rt),
        Some(add_key(&rt)),
        "a sign-in before the last start"
    );
}

/// From the offer to the end, and through every other state, with no
/// pointer.
#[test]
fn the_whole_way_goes_by_keyboard() {
    let mut rt = page(Some(Way::Passkey), &[NOT_IN; 7]);
    // The card has the keyboard after the app's own sign-in.
    press(&mut rt, Key::Enter);
    assert_eq!(script(&rt).started.len(), 1);
    say(&mut rt, &first_lines(recorded!("done.jsonl"), 2));
    rt.take_url_requests();
    letter(&mut rt, "b");
    exit(&mut rt, None);
    assert_eq!(script(&rt).started.len(), 2, "Start over by its key");
    say(&mut rt, &first_lines(recorded!("done.jsonl"), 2));
    rt.take_url_requests();
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    letter(&mut rt, "l");
    assert_eq!(clipboard.content().unwrap().text(), LINK);
    press(&mut rt, Key::Escape);
    assert_eq!(script(&rt).ended, 2);
    exit(&mut rt, None);

    letter(&mut rt, "n");
    assert!(labelled(&rt, "Add it\u{2026}").is_some() && labelled(&rt, ADD).is_none());
    letter(&mut rt, "i");
    assert!(labelled(&rt, ADD).is_some());
    letter(&mut rt, "i");
    assert_eq!(script(&rt).started.len(), 3);
    say(&mut rt, recorded!("refused-sign_in_timeout.jsonl"));
    exit(&mut rt, Some(1));
    letter(&mut rt, "i");
    assert_eq!(script(&rt).started.len(), 4);
    say(&mut rt, recorded!("refused-vault_error.jsonl"));
    letter(&mut rt, "l");
    assert!(
        clipboard
            .content()
            .unwrap()
            .text()
            .starts_with("vault_error: ")
    );
    exit(&mut rt, Some(1));
    letter(&mut rt, "i");
    assert_eq!(script(&rt).started.len(), 5);
    say(&mut rt, recorded!("done.jsonl"));
    assert!(rt.state.panes.computers.add_here.run().unwrap().done());
}

#[test]
fn a_person_who_signed_in_before_the_start_is_asked_how() {
    let mut rt = page(None, &[NOT_IN]);
    let pane = pane_id(&rt);
    rt.update(|_, tx| tx.focus(pane_key(pane), false));
    settle(&mut rt, 2);
    letter(&mut rt, "i");
    assert!(script(&rt).started.is_empty(), "the way comes first");
    assert!(labelled(&rt, "Email").is_none());
    press(&mut rt, Key::Escape);
    assert!(labelled(&rt, "Passkey").is_none());
    letter(&mut rt, "i");
    letter(&mut rt, "4");
    assert!(
        script(&rt).started[0]
            .join(" ")
            .contains("--method passkey")
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [add(ACCOUNT, Method::Passkey)]
    );
}

#[test]
fn an_emailed_code_offers_each_way_for_the_same_account() {
    for (label, method, argument) in [
        ("GitHub", Method::GitHub, "github"),
        ("Google", Method::Google, "google"),
        ("Apple", Method::Apple, "apple"),
        ("Passkey", Method::Passkey, "passkey"),
    ] {
        let mut rt = page(Some(Way::Email), &[NOT_IN]);
        for way in ["GitHub", "Google", "Apple", "Passkey", "Not now"] {
            assert!(labelled(&rt, way).is_some(), "{way}");
        }
        click_on(&mut rt, label);
        assert_eq!(
            script(&rt).started,
            [[
                "account",
                "login",
                "--pair",
                "--json",
                "--method",
                argument,
                "--account",
                ACCOUNT
            ]]
        );
        assert_eq!(crate::gate::take_authorized(), [add(ACCOUNT, method)]);
    }
}
