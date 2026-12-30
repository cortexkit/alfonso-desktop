use super::*;
use crate::github_relay::{line, status_args};

macro_rules! recorded {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/relay-connect-json-v1/",
            $name
        ))
    };
}

fn at(connection: &mut Connection, standing: Standing, now: f64) -> State {
    connection.status(Some(Answer::Standing(standing)), now);
    connection.state()
}

fn not_connected() -> Connection {
    let mut connection = Connection::default();
    assert_eq!(
        at(&mut connection, Standing::NotConnected, 0.),
        State::NotConnected
    );
    connection
}

fn connected(repositories: usize) -> Connection {
    let mut connection = Connection::default();
    at(
        &mut connection,
        Standing::Connected {
            repositories,
            by_other: false,
        },
        0.,
    );
    connection
}

/// Hears all of `output`. Gives what each line asked of the app, without
/// those that asked nothing.
fn hears(connection: &mut Connection, output: &str) -> Vec<Next> {
    output
        .lines()
        .map(|text| connection.hear(line(text.as_bytes())))
        .filter(|next| *next != Next::Nothing)
        .collect()
}

fn refused(code: &str, sentence: &str) -> State {
    State::Refused {
        code: code.into(),
        sentence: sentence.into(),
    }
}

#[test]
fn every_recorded_run_comes_to_its_state() {
    let connected = |repositories| State::Connected {
        repositories,
        by_other: false,
    };
    for (output, opens, state) in [
        (recorded!("new-connection.jsonl"), 1, connected(3)),
        (recorded!("already-connected.jsonl"), 0, connected(3)),
        (recorded!("added-repositories.jsonl"), 1, connected(5)),
        (recorded!("cancelled-then-connected.jsonl"), 1, connected(3)),
        (
            recorded!("expired.jsonl"),
            1,
            refused("expired", "The GitHub authorization expired."),
        ),
        (
            recorded!("not-signed-in.jsonl"),
            0,
            refused("account_login_required", "Run `ck account login` first."),
        ),
        (
            recorded!("vault-unavailable.jsonl"),
            1,
            refused(
                "vault_error",
                "ck-auth could not complete the vault operation.",
            ),
        ),
        (
            recorded!("installation-not-authorized.jsonl"),
            1,
            refused(
                "installation_not_authorized",
                "Your GitHub account can't manage this GitHub organization. \
                 Ask one of its owners to connect it.",
            ),
        ),
        (
            recorded!("github-not-linked.jsonl"),
            0,
            refused(
                "github_not_linked",
                "Link GitHub to your CortexKit account first, then try again.",
            ),
        ),
    ] {
        let mut connection = not_connected();
        connection.connect(false);
        assert!(connection.busy());
        let next = hears(&mut connection, output);
        let opened = next.iter().filter(|next| matches!(next, Next::Open(_)));
        assert_eq!(opened.count(), opens, "{output}");
        assert_eq!(
            next.contains(&Next::Connected),
            matches!(state, State::Connected { .. })
        );
        assert_eq!(connection.state(), state);
        // Its end changes nothing any more, and neither does a late line.
        connection.ended(true);
        assert_eq!(hears(&mut connection, output), []);
        assert_eq!(connection.state(), state);
        assert!(!connection.busy() && connection.page().is_none());
    }
}

#[test]
fn it_waits_until_the_last_line_whatever_the_ones_before_say() {
    let mut connection = not_connected();
    connection.connect(false);
    assert_eq!(connection.state(), State::Waiting);
    let lines: Vec<_> = recorded!("cancelled-then-connected.jsonl")
        .lines()
        .collect();
    for text in &lines[..lines.len() - 1] {
        connection.hear(line(text.as_bytes()));
        assert_eq!(connection.state(), State::Waiting, "{text}");
    }
    assert!(connection.page().is_some());
}

#[test]
fn an_attempt_of_before_is_given_up_for_a_new_one_just_once() {
    let first = recorded!("resumed.jsonl").lines().next().unwrap();
    for add in [false, true] {
        let mut connection = connected(12);
        connection.connect(add);
        assert_eq!(
            hears(&mut connection, first),
            [Next::Restart(connect_args(add, true))]
        );
        assert!(connection.busy());
        assert_eq!(hears(&mut connection, first), [Next::End]);
        assert_eq!(connection.state(), refused("resumed", ""));
        assert_eq!(connection.again(), Some(Again::Connect { add }));
    }
}

#[test]
fn choosing_repositories_leaves_the_connection_as_it_is_until_it_is_done() {
    let mut connection = connected(12);
    let args = connection.connect(true);
    assert!(args.contains(&"--add-repositories".to_owned()));
    assert_eq!(connection.state(), State::Choosing);
    connection.cancel();
    assert_eq!(
        connection.state(),
        State::Connected {
            repositories: 12,
            by_other: false
        }
    );
    connection.connect(true);
    hears(&mut connection, recorded!("added-repositories.jsonl"));
    assert_eq!(
        connection.state(),
        State::Connected {
            repositories: 5,
            by_other: false
        }
    );
    // A refusal is shown until the person comes back, and then the
    // connection still stands.
    connection.connect(true);
    hears(&mut connection, recorded!("expired.jsonl"));
    at(
        &mut connection,
        Standing::Connected {
            repositories: 5,
            by_other: false,
        },
        0.,
    );
    assert_eq!(
        connection.state(),
        refused("expired", "The GitHub authorization expired.")
    );
    connection.visit();
    assert_eq!(
        connection.state(),
        State::Connected {
            repositories: 5,
            by_other: false
        }
    );
}

#[test]
fn a_cancel_goes_back_to_the_offer() {
    let mut connection = Connection::default();
    connection.connect(false);
    hears(&mut connection, recorded!("not-signed-in.jsonl"));
    connection.connect(false);
    connection.cancel();
    assert_eq!(connection.state(), State::NotConnected);
    connection.ended(true);
    assert_eq!(connection.state(), State::NotConnected);
}

#[test]
fn a_program_that_ends_early_is_told_apart_from_one_too_old() {
    let garbage = "error: unexpected argument '--json' found\n\n{\"half\":";
    for (output, started, state) in [
        ("", true, refused(UPDATE_FIRST, "")),
        (garbage, true, refused(UPDATE_FIRST, "")),
        ("", false, refused("stopped", "")),
        (
            "{\"event\":\"waiting\",\"for\":\"github\"}",
            true,
            refused("stopped", ""),
        ),
        (
            "{\"event\":\"of_a_later_ck\"}",
            true,
            refused("stopped", ""),
        ),
    ] {
        let mut connection = not_connected();
        connection.connect(false);
        assert_eq!(hears(&mut connection, output), []);
        connection.ended(started);
        assert_eq!(connection.state(), state, "{output}");
        // Nothing is connected, which doesn't put the refusal away.
        at(&mut connection, Standing::NotConnected, 1.);
        assert_eq!(connection.state(), state);
    }
}

#[test]
fn a_page_of_another_service_is_never_opened() {
    let mut connection = not_connected();
    connection.connect(false);
    let next = connection.hear(line(
        br#"{"event":"link","sensitive":true,"url":"https://example.org/login"}"#,
    ));
    assert_eq!(next, Next::End);
    assert_eq!(connection.state(), refused("unexpected_link", ""));
}

#[test]
fn what_the_status_leaves_open_is_not_said() {
    assert_eq!(status_args().last().unwrap(), "--json");
    let refusal = |code: &str| {
        Some(Answer::Refused(Refusal {
            code: code.into(),
            message: "The service is away.".into(),
        }))
    };
    let mut connection = Connection::default();
    for answer in [None, Some(Answer::Unreadable), refusal("transport")] {
        connection.status(answer, 0.);
        assert_eq!(connection.state(), State::Unknown);
    }
    // In no account there is no connection either.
    connection.status(refusal("account_login_required"), 0.);
    assert_eq!(connection.state(), State::NotConnected);

    let mut connection = connected(12);
    for answer in [None, refusal("transport")] {
        connection.status(answer, 0.);
        assert_eq!(
            connection.state(),
            State::Connected {
                repositories: 12,
                by_other: false
            }
        );
    }
    connection.status(Some(Answer::Unreadable), 0.);
    assert_eq!(connection.state(), State::Unknown);
}

#[test]
fn a_broken_connection_is_told_only_when_it_stays_broken() {
    let broken = || Standing::NeedsAttention {
        sentence: "The sign-in is missing.".into(),
    };
    let not_working = State::NotWorking {
        sentence: "The sign-in is missing.".into(),
    };
    for (mut connection, before) in [
        (Connection::default(), State::Unknown),
        (
            connected(12),
            State::Connected {
                repositories: 12,
                by_other: false,
            },
        ),
    ] {
        assert_eq!(connection.recheck_at(), None);
        assert_eq!(at(&mut connection, broken(), 100.), before);
        assert_eq!(connection.recheck_at(), Some(100. + DOUBT));
        // Reads before the time is up decide nothing.
        assert_eq!(at(&mut connection, broken(), 110.), before);
        assert_eq!(connection.recheck_at(), Some(100. + DOUBT));
        assert_eq!(at(&mut connection, broken(), 130.), not_working);
        assert_eq!(connection.recheck_at(), None);
        assert_eq!(at(&mut connection, broken(), 131.), not_working);
        assert_eq!(connection.recheck_at(), None);
    }
    let mut connection = connected(12);
    at(&mut connection, broken(), 100.);
    at(
        &mut connection,
        Standing::Connected {
            repositories: 12,
            by_other: false,
        },
        110.,
    );
    at(&mut connection, broken(), 131.);
    assert_eq!(
        connection.state(),
        State::Connected {
            repositories: 12,
            by_other: false
        },
        "it worked in between, so the wait begins anew"
    );
}

#[test]
fn a_disconnect_ends_the_connection_or_says_why_not() {
    let mut connection = connected(12);
    connection.disconnect();
    assert!(connection.busy() && !connection.connecting());
    assert_eq!(
        connection.state(),
        State::Connected {
            repositories: 12,
            by_other: false
        }
    );
    // Only a run that connects can be cancelled.
    connection.cancel();
    assert!(connection.busy());
    connection.disconnected(Some(Answer::Standing(Standing::NotConnected)), 0.);
    assert_eq!(connection.state(), State::Disconnected);

    let refusal = |code: &str| {
        Answer::Refused(Refusal {
            code: code.into(),
            message: "The service is away.\nRun it again.".into(),
        })
    };
    let still = Answer::Standing(Standing::Connected {
        repositories: 12,
        by_other: false,
    });
    for (answer, sentence) in [
        (Some(refusal("transport")), "The service is away."),
        (
            Some(refusal("account_login_required")),
            "Sign in to CortexKit first.",
        ),
        (Some(Answer::Unreadable), ""),
        (Some(still.clone()), ""),
        (None, ""),
    ] {
        let mut connection = connected(12);
        connection.disconnect();
        connection.disconnected(answer, 0.);
        // The status read after it doesn't put the failure away.
        connection.status(Some(still.clone()), 1.);
        assert_eq!(
            connection.state(),
            State::NotDisconnected {
                sentence: sentence.into()
            }
        );
        assert_eq!(connection.again(), Some(Again::Disconnect));
        connection.keep();
        assert_eq!(
            connection.state(),
            State::Connected {
                repositories: 12,
                by_other: false
            }
        );
    }
}

/// The app may say that GitHub still has CortexKit's app installed only while
/// it knows so itself: after its own disconnect, until there is a connection
/// again.
#[test]
fn only_a_disconnect_made_here_is_remembered_until_the_next_connection() {
    let ended = || {
        let mut connection = connected(12);
        connection.disconnect();
        connection.disconnected(Some(Answer::Standing(Standing::NotConnected)), 0.);
        connection
    };
    let here = || Standing::Connected {
        repositories: 12,
        by_other: false,
    };

    // The next look and a try that comes to nothing change nothing of it.
    let mut connection = ended();
    let not = Standing::NotConnected;
    assert_eq!(at(&mut connection, not.clone(), 1.), State::Disconnected);
    connection.connect(false);
    connection.cancel();
    assert_eq!(connection.state(), State::Disconnected);

    // A connection ends it, whether this app or another one made it.
    connection.connect(false);
    hears(&mut connection, recorded!("new-connection.jsonl"));
    assert!(matches!(connection.state(), State::Connected { .. }));
    assert_eq!(at(&mut connection, not.clone(), 2.), State::NotConnected);
    for standing in [
        here(),
        Standing::NeedsAttention {
            sentence: "The sign-in is missing.".into(),
        },
    ] {
        let mut connection = ended();
        at(&mut connection, standing, 1.);
        assert_eq!(at(&mut connection, not.clone(), 2.), State::NotConnected);
    }

    // One that another computer ended was never ended here.
    let mut connection = connected(12);
    assert_eq!(at(&mut connection, not, 1.), State::NotConnected);
}

#[test]
fn a_no_in_the_browser_goes_back_to_the_offer_without_an_error() {
    let mut connection = Connection::default();
    connection.connect(false);
    hears(
        &mut connection,
        r#"{"event":"refused","code":"declined","message":"You cancelled the connection in the browser."}"#,
    );
    connection.ended(true);
    assert_eq!(connection.state(), State::NotConnected);
    assert_eq!(connection.again(), None);
}
