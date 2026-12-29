//! The connection's row in a window, with the recorded runs in place of
//! `ck`. No test here opens a browser.

use alfonso_core::gate::Gate;
use rune::Runtime;

use super::script::Script;
use super::*;
use crate::panes::document::outside::Action as Outside;
use crate::screen_tests::{click, labelled, rect_of, settle, top_of, window_of};

/// The recorded page's address.
const LINK: &str = "https://github.com/login/oauth/authorize?client_id=test-app-id&redirect_uri=https%3A%2F%2Fhooks.cortexkit.io%2Fv1%2Fgithub%2Fsetup&state=one-use";
const NOT_CONNECTED: &str = r#"{"ok":true,"outcome":{"state":"not_connected","installations":[],"repository_count":0},"progress":[]}"#;
const CONNECTED: &str = r#"{"ok":true,"outcome":{"state":"connected","installations":[],"repository_count":12},"progress":[]}"#;
const BROKEN: &str = r#"{"ok":true,"outcome":{"state":"needs_attention","message":"The sign-in is missing.","installations":[],"repository_count":12},"progress":[]}"#;
const CONNECT: &str = "account relay connect github --json";
const STILL_SENT: &str =
    "GitHub goes on sending events to CortexKit’s server until you uninstall the app there.";

macro_rules! recorded {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/relay-connect-json-v1/",
            $name
        ))
    };
}

mod coverage;
mod program;

/// Sign-ins & keys with GitHub's row, whose state is unknown until the
/// first of `statuses` is read.
fn page(statuses: &[&'static str]) -> Runtime<App> {
    let mut rt = window_of((1440., 900.));
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(name, _)| *name == "sign-ins-github-open")
        .unwrap()
        .1;
    rt.update(|s, _| {
        show(s);
        s.data.github_connection.state = State::Unknown;
        quiet(s).script = Some(Script {
            statuses: statuses.iter().copied().collect(),
            ..Script::default()
        });
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 8);
    crate::gate::take_authorized();
    take_presses();
    rt
}

fn state(rt: &Runtime<App>) -> &State {
    &Shown::peek(&rt.state.data.github_connection).state
}

fn script(rt: &Runtime<App>) -> &Script {
    driver(&rt.state).script.as_ref().unwrap()
}

/// Clicks the button that says `label`.
fn click_on(rt: &mut Runtime<App>, label: &str) {
    let button = labelled(rt, label).unwrap_or_else(|| panic!("no {label}"));
    click(rt, button);
    settle(rt, 3);
}

/// The program of the run prints these lines.
fn say(rt: &mut Runtime<App>, output: &str) {
    rt.update(|s, _| {
        let driver = quiet(s);
        let number = driver.run.expect("a run");
        for text in output.lines() {
            let line = said::line(text.as_bytes());
            let _ = driver.send.send(Arrived::Line(number, line));
        }
    });
    settle(rt, 3);
}

fn exit(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let driver = quiet(s);
        let number = driver.run.expect("a run");
        let _ = driver.send.send(Arrived::Ended {
            number,
            started: true,
        });
    });
    settle(rt, 3);
}

fn first_lines(output: &str, count: usize) -> String {
    output
        .lines()
        .take(count)
        .map(|line| format!("{line}\n"))
        .collect()
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

#[test]
fn connect_github_one_press_starts_one_run_and_opens_one_page() {
    let mut rt = page(&[NOT_CONNECTED, CONNECTED]);
    assert_eq!(*state(&rt), State::NotConnected);
    assert_eq!(script(&rt).status_reads, 1);
    assert!(
        script(&rt).started.is_empty() && rt.take_url_requests().is_empty(),
        "nothing starts by itself"
    );
    click_on(&mut rt, "Connect GitHub");
    assert_eq!(script(&rt).started.len(), 1);
    assert_eq!(script(&rt).started[0].join(" "), CONNECT);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert_eq!(*state(&rt), State::Waiting);
    // There is no page to open yet, so a press spends nothing.
    click_on(&mut rt, "Open the page again");
    assert!(rt.take_url_requests().is_empty());
    assert!(crate::gate::take_authorized().is_empty());

    let run = recorded!("cancelled-then-connected.jsonl");
    say(&mut rt, &first_lines(run, 3));
    assert_eq!(rt.take_url_requests(), [LINK]);
    assert_eq!(*state(&rt), State::Waiting);
    say(&mut rt, &first_lines(run, 1));
    assert!(
        rt.take_url_requests().is_empty(),
        "a page was opened without a press"
    );
    rt.frame(1.);
    click_on(&mut rt, "Open the page again");
    assert_eq!(rt.take_url_requests(), [LINK]);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert_eq!(script(&rt).started.len(), 1, "a second run was started");
    assert_eq!(script(&rt).status_reads, 1, "the run's end asks");

    say(&mut rt, run.lines().last().unwrap());
    assert_eq!(
        *state(&rt),
        State::Connected {
            repositories: 3,
            by_other: false
        }
    );
    assert!(shows(&rt, "3 repositories"));
    exit(&mut rt);
    assert_eq!(script(&rt).status_reads, 2);
    assert_eq!(
        *state(&rt),
        State::Connected {
            repositories: 12,
            by_other: false
        }
    );
    assert_eq!(script(&rt).ended, 0);
    settle(&mut rt, 20);
    assert_eq!(script(&rt).status_reads, 2, "read once after the end");
}

/// Connected from the closed row, whose button stands at its end: the row
/// opens on what the person has to do next.
#[test]
fn connect_github_a_connection_opens_its_row_on_what_to_ask_a_fonso() {
    let asks = "A Fonso reads new issues and pull requests once you ask it to, for example: “Watch our GitHub repository.”";
    let mut rt = page(&[NOT_CONNECTED, CONNECTED]);
    rt.update(|s, _| *s.windows.first_mut().panes.github_connection = None);
    settle(&mut rt, 4);
    click_on(&mut rt, "Connect GitHub");
    assert!(labelled(&rt, "Cancel").is_none(), "the row is closed");
    let run = recorded!("new-connection.jsonl");
    let count = run.lines().count();
    say(&mut rt, &first_lines(run, count - 1));
    assert!(!shows(&rt, asks));
    say(&mut rt, run.lines().last().unwrap());
    settle(&mut rt, 4);
    assert!(matches!(state(&rt), State::Connected { .. }));
    assert!(shows(&rt, asks));
    assert!(labelled(&rt, "Choose repositories…").is_some());
}

#[test]
fn connect_github_no_second_run_starts_beside_the_first() {
    let mut rt = page(&[CONNECTED]);
    click_on(&mut rt, "Link an account or organization…");
    assert_eq!(
        script(&rt).started[0].join(" "),
        format!("{CONNECT} --add-repositories")
    );
    assert_eq!(*state(&rt), State::Choosing);
    crate::gate::take_authorized();
    rt.update(|s, tx| {
        for action in [
            Action::Connect,
            Action::ConnectAgain,
            Action::LinkAccount,
            Action::Disconnect,
            Action::TryAgain,
        ] {
            assert!(!press(s, "elsewhere", action, tx), "{action:?}");
        }
    });
    assert_eq!(script(&rt).started.len(), 1);
    assert_eq!(script(&rt).disconnects, 0);
    assert!(crate::gate::take_authorized().is_empty());
}

/// Which repositories an account shares is chosen at GitHub, so the button
/// opens that page and starts no run, which could only link an account.
#[test]
fn connect_github_choosing_repositories_only_opens_githubs_page() {
    let mut rt = page(&[CONNECTED]);
    click_on(&mut rt, "Choose repositories…");
    assert_eq!(rt.take_url_requests(), [INSTALLATIONS]);
    assert!(script(&rt).started.is_empty());
    assert!(matches!(state(&rt), State::Connected { .. }));
}

#[test]
fn connect_github_an_attempt_of_before_is_started_anew_once() {
    let mut rt = page(&[NOT_CONNECTED]);
    click_on(&mut rt, "Connect GitHub");
    let resumed = first_lines(recorded!("resumed.jsonl"), 2);
    say(&mut rt, &resumed);
    assert_eq!(script(&rt).ended, 1);
    assert_eq!(
        script(&rt).started[1].join(" "),
        format!("{CONNECT} --restart")
    );
    assert_eq!(*state(&rt), State::Waiting);
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "one press, one run"
    );
    say(&mut rt, &first_lines(recorded!("new-connection.jsonl"), 2));
    assert_eq!(rt.take_url_requests(), [LINK]);

    let mut rt = page(&[NOT_CONNECTED]);
    click_on(&mut rt, "Connect GitHub");
    say(&mut rt, &resumed);
    say(&mut rt, &resumed);
    assert_eq!((script(&rt).started.len(), script(&rt).ended), (2, 2));
    assert!(shows(&rt, "Couldn't connect"));
    assert!(labelled(&rt, "Try again").is_some());
    assert!(rt.take_url_requests().is_empty());
}

#[test]
fn connect_github_cancel_ends_the_program_and_leaves_what_was() {
    for (status, start, before) in [
        (NOT_CONNECTED, "Connect GitHub", State::NotConnected),
        (
            CONNECTED,
            "Link an account or organization…",
            State::Connected {
                repositories: 12,
                by_other: false,
            },
        ),
    ] {
        let mut rt = page(&[status]);
        click_on(&mut rt, start);
        let number = driver(&rt.state).run.unwrap();
        say(&mut rt, &first_lines(recorded!("new-connection.jsonl"), 2));
        rt.take_url_requests();
        click_on(&mut rt, "Cancel");
        assert_eq!(script(&rt).ended, 1);
        assert_eq!(*state(&rt), before);
        assert!(driver(&rt.state).connection.page().is_none());
        // What the ended program still had to say changes nothing.
        rt.update(|s, _| {
            let send = quiet(s).send.clone();
            for text in recorded!("expired.jsonl").lines() {
                let _ = send.send(Arrived::Line(number, said::line(text.as_bytes())));
            }
            let _ = send.send(Arrived::Ended {
                number,
                started: true,
            });
        });
        settle(&mut rt, 3);
        assert_eq!(*state(&rt), before);
        assert!(rt.take_url_requests().is_empty());
        assert_eq!(script(&rt).started.len(), 1);
    }
}

#[test]
fn connect_github_quitting_ends_the_program_and_closing_a_window_does_not() {
    const B: &str = "b";
    let mut rt = page(&[NOT_CONNECTED]);
    click_on(&mut rt, "Connect GitHub");
    rt.update(|s, _| {
        s.open_test_window(B);
        quiet(s).window = Some(s.windows.id_of(Some(B)));
        crate::placement::forget_window(s, Some(B));
    });
    say(&mut rt, &first_lines(recorded!("new-connection.jsonl"), 2));
    assert_eq!((script(&rt).ended, state(&rt)), (0, &State::Waiting));
    assert!(
        rt.take_url_requests().is_empty(),
        "the window of the press is closed"
    );
    click_on(&mut rt, "Open the page again");
    assert_eq!(rt.take_url_requests(), [LINK]);

    rt.update(|s, _| quitting(s));
    assert_eq!(script(&rt).ended, 1);
}

#[test]
fn connect_github_a_program_that_dies_or_is_too_old_leaves_a_plain_word() {
    let mut rt = page(&[NOT_CONNECTED, NOT_CONNECTED]);
    click_on(&mut rt, "Connect GitHub");
    say(&mut rt, "error: unexpected argument '--json' found\n\n{\"a");
    assert_eq!(*state(&rt), State::Waiting);
    exit(&mut rt);
    assert!(shows(&rt, "Update CortexKit first."));
    assert!(labelled(&rt, "Try again").is_none());

    let mut rt = page(&[NOT_CONNECTED, NOT_CONNECTED]);
    click_on(&mut rt, "Connect GitHub");
    say(&mut rt, &first_lines(recorded!("new-connection.jsonl"), 2));
    exit(&mut rt);
    assert!(shows(&rt, "Couldn't connect"));
    rt.frame(1.);
    click_on(&mut rt, "Try again");
    assert_eq!(script(&rt).started.len(), 2);
    assert_eq!(*state(&rt), State::Waiting);
}

#[test]
fn connect_github_an_unread_status_shows_nothing() {
    for statuses in [&[][..], &["error: unexpected argument"][..]] {
        let rt = page(statuses);
        assert_eq!(*state(&rt), State::Unknown);
        assert!(rect_of(&rt, "sign-ins-1-github-disclose").is_none());
    }
}

#[test]
fn connect_github_a_disconnect_goes_once_and_its_question_goes_with_it() {
    let mut rt = page(&[CONNECTED, NOT_CONNECTED]);
    assert!(!shows(&rt, STILL_SENT));
    click_on(&mut rt, "Disconnect…");
    assert!(shows(&rt, STILL_SENT), "said before the disconnect, too");
    assert_eq!(script(&rt).disconnects, 0);
    crate::gate::take_authorized();
    click_on(&mut rt, "Disconnect");
    rt.frame(1.);
    click_on(&mut rt, "Disconnect");
    assert_eq!(script(&rt).disconnects, 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    let answered = |rt: &mut Runtime<App>, answer: &str| {
        rt.update(|s, _| {
            let driver = quiet(s);
            let number = driver.run.expect("a disconnect");
            let answer = Some(said::answer(answer.as_bytes()));
            let _ = driver.send.send(Arrived::Disconnected(number, answer));
        });
        settle(rt, 4);
    };
    answered(&mut rt, NOT_CONNECTED);
    assert_eq!(*state(&rt), State::Disconnected);
    assert!(shows(&rt, STILL_SENT), "GitHub still has the app installed");
    rt.update(|s, _| s.documents.outside = Some(Vec::new()));
    let link = labelled(&rt, "Uninstall at GitHub…, opens in the browser").unwrap();
    click(&mut rt, link);
    let opened = rt.state.documents.outside.as_deref().unwrap_or_default();
    assert!(
        matches!(opened, [Outside::Web(url)] if url == "https://github.com/settings/installations"),
        "{opened:?}"
    );
    assert_eq!(
        *Shown::peek(&rt.state.windows.first().panes.github_connection),
        Some((1, false)),
        "the next connection doesn't open on the question"
    );
    assert_eq!(script(&rt).status_reads, 2);

    let mut rt = page(&[CONNECTED, CONNECTED]);
    click_on(&mut rt, "Disconnect…");
    click_on(&mut rt, "Disconnect");
    answered(
        &mut rt,
        r#"{"ok":false,"error":"transport","message":"No answer.\nRun it again.","progress":[]}"#,
    );
    assert!(shows(&rt, "Couldn't disconnect") && shows(&rt, "No answer."));
    click_on(&mut rt, "Keep");
    assert!(shows(&rt, "12 repositories"));
    assert_eq!(script(&rt).disconnects, 1);
}

#[test]
fn connect_github_a_broken_connection_is_asked_about_again_before_it_is_told() {
    let mut rt = page(&[BROKEN, BROKEN]);
    assert_eq!(*state(&rt), State::Unknown);
    rt.frame(20.);
    settle(&mut rt, 2);
    assert_eq!(script(&rt).status_reads, 1);
    rt.frame(11.);
    settle(&mut rt, 3);
    assert_eq!(script(&rt).status_reads, 2);
    assert!(shows(&rt, "Not working right now") && shows(&rt, "The sign-in is missing."));
    rt.frame(60.);
    settle(&mut rt, 3);
    assert_eq!(script(&rt).status_reads, 2, "it isn't asked on a timer");
    click_on(&mut rt, "Connect again");
    assert_eq!(script(&rt).started[0].join(" "), CONNECT);
}

#[test]
fn connect_github_the_address_reaches_neither_the_log_nor_the_page() {
    let lines = alfonso_core::log::capture(|| {
        let mut rt = page(&[NOT_CONNECTED]);
        click_on(&mut rt, "Connect GitHub");
        say(
            &mut rt,
            &first_lines(recorded!("cancelled-then-connected.jsonl"), 3),
        );
        // One this app can't read, and one it doesn't know.
        say(
            &mut rt,
            &format!(
                "{{\"event\":\"link\",\"url\":[\"{LINK}\"]}}\n{{\"event\":\"{LINK}\"}}\n{LINK}"
            ),
        );
        for element in rt.elements() {
            for words in [&element.text, &element.label].into_iter().flatten() {
                assert!(!words.contains("one-use") && !words.contains("oauth"));
            }
        }
        click_on(&mut rt, "Open the page again");
        assert_eq!(rt.take_url_requests().len(), 2);
        say(&mut rt, recorded!("expired.jsonl"));
        exit(&mut rt);
    });
    assert!(lines.iter().any(|line| line.contains("link")), "{lines:?}");
    for line in lines {
        for part in ["one-use", "oneuse", "oauth", "github.com", "githubcom"] {
            assert!(!line.contains(part), "{line}");
        }
    }
}
