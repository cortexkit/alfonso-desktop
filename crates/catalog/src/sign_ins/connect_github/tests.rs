use super::{About, Action::*, Dot, ProjectLine, State, UPDATE_FIRST, already_in, renamed};
use crate::wire::connections::coverage::{Coverage, Reason};

/// What `state` says on the page of a project whose repository is not
/// covered for `reason`, with a GitHub key in the vault or none.
fn project(state: &State, reason: Reason, key: bool, others: &[&str]) -> Option<ProjectLine> {
    state.project(About {
        coverage: &Coverage::NotCovered(reason),
        key,
        others,
    })
}

fn refused(code: &str) -> State {
    State::Refused {
        code: code.into(),
        sentence: "The service is offline.".into(),
    }
}

fn states() -> [State; 6] {
    [
        State::Unknown,
        State::NotConnected,
        State::Waiting,
        State::Connected {
            repositories: 12,
            by_other: false,
        },
        refused("offline"),
        refused("account_login_required"),
    ]
}

#[test]
fn connect_github_sign_ins_words_and_controls() {
    let [unknown, not_connected, waiting, connected, offline, sign_in] = states();
    assert!(unknown.sign_ins(false, false).is_none());
    for (state, words, dot, closed_button, buttons) in [
        (
            not_connected,
            "Not connected",
            Dot::None,
            Some(Connect),
            &[Connect, UseKey][..],
        ),
        (
            waiting,
            "Waiting for GitHub…",
            Dot::None,
            None,
            &[OpenAgain, Cancel][..],
        ),
        (
            connected,
            "12 repositories",
            Dot::Connected,
            None,
            &[ChooseRepositories, LinkAccount, AskDisconnect][..],
        ),
        (
            offline,
            "Couldn't connect",
            Dot::NeedsSomething,
            None,
            &[TryAgain][..],
        ),
        (
            sign_in,
            "Couldn't connect",
            Dot::NeedsSomething,
            None,
            &[SignIn][..],
        ),
    ] {
        let closed = state.sign_ins(false, false).unwrap();
        assert_eq!(
            (closed.status.as_str(), closed.dot, closed.button),
            (words, dot, closed_button)
        );
        assert!(closed.opened.is_none());
        let opened = state.sign_ins(true, false).unwrap();
        assert_eq!(opened.button, None);
        let body = opened.opened.unwrap();
        assert_eq!(body.buttons, buttons);
        let (line, quiet) = match buttons[0] {
            Connect => (
                Some(
                    "Once it’s connected, your Fonsos hear about issues and pull requests in your projects within seconds.",
                ),
                Some("Issues, comments and pull requests pass through CortexKit's server."),
            ),
            OpenAgain => (
                Some("Finish on GitHub's page. This goes on by itself."),
                None,
            ),
            ChooseRepositories => (None, Some(super::ASK_TO_WATCH)),
            TryAgain => (Some("The service is offline."), None),
            SignIn => (
                Some("Sign in to CortexKit first. GitHub's messages come to your account."),
                None,
            ),
            _ => unreachable!(),
        };
        assert_eq!((body.line, body.quiet), (line, quiet));
    }
    let one = State::Connected {
        repositories: 1,
        by_other: false,
    };
    let confirming = one.sign_ins(true, true).unwrap();
    assert_eq!(confirming.status, "1 repository");
    let question = confirming.opened.unwrap();
    assert_eq!(
        question.line,
        Some("Your Fonsos won't hear from GitHub any more, unless a key or a bot watches there.")
    );
    assert_eq!(
        question.quiet,
        Some("Your other computers that share their keys with this one won’t either.")
    );
    assert_eq!(question.buttons, &[Disconnect, Keep]);
    assert!(question.uninstall);
    let opened = |state: &State| {
        state
            .sign_ins(true, false)
            .unwrap()
            .opened
            .unwrap()
            .line
            .map(str::to_owned)
    };
    assert_eq!(opened(&one), None);
    let by_other = State::Connected {
        repositories: 1,
        by_other: true,
    };
    assert_eq!(
        opened(&by_other).as_deref(),
        Some("Another of your computers watches GitHub right now.")
    );
}

#[test]
fn connect_github_new_project_words_and_controls() {
    let [unknown, not_connected, waiting, connected, offline, sign_in] = states();
    assert!(unknown.new_project().is_none());
    assert!(connected.new_project().is_none());
    for (state, title, line, action, quiet) in [
        (
            not_connected,
            "No GitHub account connected",
            "Connect GitHub to choose one of your repositories.",
            Connect,
            Some("Issues, comments and pull requests pass through CortexKit's server."),
        ),
        (
            waiting,
            "Waiting for GitHub…",
            "Finish on GitHub's page. Your repositories appear here by themselves.",
            OpenAgain,
            None,
        ),
        (
            offline,
            "Couldn't connect",
            "The service is offline.",
            TryAgain,
            None,
        ),
        (
            sign_in,
            "Couldn't connect",
            "Sign in to CortexKit first. GitHub's messages come to your account.",
            SignIn,
            None,
        ),
    ] {
        let words = state.new_project().unwrap();
        assert_eq!(
            (words.title, words.line, words.quiet),
            (Some(title), Some(line), quiet)
        );
        assert_eq!(words.buttons, &[action]);
    }
}

#[test]
fn connect_github_does_not_offer_to_choose_repositories_for_an_ended_account() {
    use super::Ended;
    for (cause, words) in [
        (Ended::AdminLeft, "An administrator of acme can connect it."),
        (Ended::AppRemoved, "removed from acme on GitHub."),
        (
            Ended::Moved,
            "acme is connected to another CortexKit account now.",
        ),
        (
            Ended::Disconnected,
            "acme was disconnected from CortexKit's GitHub app.",
        ),
        (
            Ended::Unknown,
            "CortexKit's GitHub app is no longer connected to acme.",
        ),
    ] {
        let reason = Reason::AccountDisconnected {
            account: "acme".into(),
            cause,
        };
        for state in states().into_iter().skip(1) {
            let line = project(&state, reason.clone(), true, &[]).unwrap();
            assert!(line.line.contains(words), "{}", line.line);
            assert_eq!(line.button, None);
            assert!(!state.asks_to_watch(&Coverage::NotCovered(reason.clone())));
        }
    }
}

#[test]
fn connect_github_a_project_line_says_that_another_account_holds_the_organization() {
    let reason = Reason::AccountHeldElsewhere {
        account: "acme".into(),
    };
    for state in states().into_iter().skip(1) {
        let line = project(&state, reason.clone(), true, &[]).unwrap();
        assert_eq!(
            line.line,
            "acme is connected to another CortexKit account. Connect GitHub again once it\u{2019}s free there."
        );
        assert_eq!(line.button, None);
        assert!(!state.asks_to_watch(&Coverage::NotCovered(reason.clone())));
    }
}

#[test]
fn connect_github_project_line_requires_a_known_unwatched_repository() {
    let unwatched = "Your Fonsos don't hear about issues and pull requests here yet.";
    for (state, expected) in states().iter().zip([
        None,
        Some((
            unwatched,
            Some("Issues, comments and pull requests pass through CortexKit's server."),
            Some(Connect),
        )),
        Some(("Waiting for GitHub…", None, None)),
        Some((unwatched, None, Some(ChooseRepositories))),
        None,
        None,
    ]) {
        let said = |line: Option<ProjectLine>| line.map(|l| (l.line, l.quiet, l.button));
        let expected = expected.map(|(line, quiet, button)| (String::from(line), quiet, button));
        assert_eq!(said(project(state, Reason::NoSignIn, false, &[])), expected);
        // The key a person has besides doesn't matter here.
        assert_eq!(said(project(state, Reason::NotChosen, true, &[])), expected);
        // Without a key the connection is what could read it.
        assert_eq!(
            said(project(state, Reason::NotReadable, false, &[])),
            expected
        );
        for coverage in [
            Coverage::Covered,
            Coverage::Unknown,
            Coverage::NotCovered(Reason::NotWatchedYet),
            Coverage::NotCovered(Reason::NoProject),
            Coverage::NotCovered(Reason::InvalidName),
        ] {
            let about = About {
                coverage: &coverage,
                key: true,
                others: &[],
            };
            assert_eq!(state.project(about), None);
        }
        let line = project(state, Reason::Other, true, &[]);
        assert_eq!(
            line.map(|line| (line.line, line.quiet, line.button)),
            (*state != State::Unknown).then(|| (unwatched.into(), None, None)),
            "a reason of later is not explained"
        );
    }
}

#[test]
fn connect_github_a_key_that_can_not_read_the_repository_is_named_unless_connected() {
    let line = |state: State| {
        project(&state, Reason::NotReadable, true, &[]).map(|line| (line.line, line.button))
    };
    let key = Some((
        "Your GitHub key can't read this repository.".into(),
        Some(OpenSignIns),
    ));
    assert_eq!(line(State::NotConnected), key);
    assert_eq!(line(refused("offline")), key);
    assert_eq!(
        line(State::Connected {
            repositories: 12,
            by_other: false
        })
        .unwrap()
        .1,
        Some(ChooseRepositories)
    );
    for state in [State::NotConnected, refused("offline")] {
        assert!(state.takes(OpenSignIns));
    }
}

#[test]
fn connect_github_a_repository_of_several_projects_names_those_known() {
    let two = "This repository belongs to two projects, so no Fonso hears about its issues and pull requests.";
    let more = "This repository belongs to several projects, so no Fonso hears about its issues and pull requests.";
    for (all, others, line) in [
        (2, &["notes"][..], format!("{two} The other one is notes.")),
        (2, &[], two.into()),
        (
            3,
            &["notes", "shop"],
            format!("{more} The others are notes and shop."),
        ),
        (
            4,
            &["notes", "shop", "trail"],
            format!("{more} The others are notes, shop and trail."),
        ),
        (3, &["notes"], format!("{more} Another one is notes.")),
        (
            4,
            &["notes", "shop"],
            format!("{more} Others are notes and shop."),
        ),
        (3, &[], more.into()),
        (0, &[], more.into()),
    ] {
        let ids = (0..all).map(|at| format!("project-{at}")).collect();
        let said = project(
            &State::Connected {
                repositories: 12,
                by_other: false,
            },
            Reason::SeveralProjects(ids),
            false,
            others,
        )
        .unwrap();
        assert_eq!((said.line, said.button), (line, None));
    }
}

/// Choosing a repository that another project has says only that. That no Fonso
/// hears about it is said where Service Connections refused it for that reason.
#[test]
fn connect_github_only_a_refusal_for_several_projects_says_that_nobody_hears() {
    assert_eq!(
        already_in("notes"),
        "This repository is already in the project notes."
    );
    let connected = State::Connected {
        repositories: 12,
        by_other: false,
    };
    let both = vec!["project-1".into(), "project-2".into()];
    let refused = project(&connected, Reason::SeveralProjects(both), false, &["notes"]);
    assert_eq!(
        refused.unwrap().line,
        "This repository belongs to two projects, so no Fonso hears about its issues and pull requests. The other one is notes."
    );
}

#[test]
fn connect_github_a_repository_that_other_projects_hear_about_too_names_them() {
    let connected = State::Connected {
        repositories: 12,
        by_other: false,
    };
    // Whether the connection itself is known doesn't matter for it.
    for state in [State::Unknown, connected] {
        for (others, line) in [
            (&[][..], None),
            (
                &["notes"],
                Some("GitHub events also reach the Fonsos of notes."),
            ),
            (
                &["notes", "shop", "trail"],
                Some("GitHub events also reach the Fonsos of notes, shop and trail."),
            ),
        ] {
            let said = state.project(About {
                coverage: &Coverage::Covered,
                key: false,
                others,
            });
            assert_eq!(
                said.map(|said| (said.line, said.quiet, said.button)),
                line.map(|line| (line.into(), None, None))
            );
        }
    }
    assert_eq!(
        renamed("example-org/omega"),
        "On GitHub it\u{2019}s called example-org/omega now."
    );
}

#[test]
fn connect_github_a_connection_with_something_to_say_keeps_its_own_words() {
    let broken = "The sign-in is missing.";
    for (state, words, dot, line, buttons) in [
        (
            State::Choosing,
            "Waiting for GitHub…",
            Dot::Connected,
            Some("Finish on GitHub's page. This goes on by itself."),
            &[OpenAgain, Cancel][..],
        ),
        (
            State::NotWorking {
                sentence: broken.into(),
            },
            "Not working right now",
            Dot::NeedsSomething,
            Some(broken),
            &[ConnectAgain, AskDisconnect][..],
        ),
        (
            State::NotDisconnected {
                sentence: broken.into(),
            },
            "Couldn't disconnect",
            Dot::NeedsSomething,
            Some(broken),
            &[TryAgain, Keep][..],
        ),
        (
            refused(UPDATE_FIRST),
            "Couldn't connect",
            Dot::NeedsSomething,
            Some("Update CortexKit first."),
            &[][..],
        ),
        (
            State::Refused {
                code: "stopped".into(),
                sentence: String::new(),
            },
            "Couldn't connect",
            Dot::NeedsSomething,
            None,
            &[TryAgain][..],
        ),
    ] {
        let row = state.sign_ins(true, false).unwrap();
        assert_eq!((row.status.as_str(), row.dot), (words, dot));
        assert_eq!(row.button, None);
        let opened = row.opened.unwrap();
        assert_eq!((opened.line, opened.buttons), (line, buttons));
        for button in buttons {
            assert!(state.takes(*button), "{button:?}");
        }
    }
    let state = State::NotWorking {
        sentence: broken.into(),
    };
    let asked = state.sign_ins(true, true).unwrap().opened.unwrap();
    assert_eq!(asked.buttons, &[Disconnect, Keep]);
    assert_eq!(state.new_project().unwrap().buttons, &[ConnectAgain]);
    assert_eq!(project(&state, Reason::NoSignIn, false, &[]), None);
}

#[test]
fn connect_github_every_button_shown_is_taken_and_none_of_another_state() {
    for state in states() {
        let shown = [
            state.sign_ins(false, false).and_then(|row| row.button),
            project(&state, Reason::NoSignIn, false, &[]).and_then(|line| line.button),
            project(&state, Reason::NotReadable, true, &[]).and_then(|line| line.button),
        ];
        let opened = [false, true]
            .into_iter()
            .filter_map(|asking| state.sign_ins(true, asking)?.opened)
            .chain(state.new_project())
            .flat_map(|words| words.buttons);
        for button in shown.iter().flatten().chain(opened) {
            assert!(state.takes(*button), "{state:?} takes {button:?}");
        }
    }
    assert!(!State::Waiting.takes(Connect));
    assert!(!State::NotConnected.takes(Disconnect));
    assert!(!State::Unknown.takes(Connect));
}

#[test]
fn connect_github_what_github_goes_on_sending_is_said_before_and_after_a_disconnect() {
    assert_eq!(
        super::STILL_SENT,
        "GitHub goes on sending events to CortexKit’s server until you uninstall the app there."
    );
    assert_eq!(super::UNINSTALL, "Uninstall at GitHub…");
    assert_eq!(
        super::INSTALLATIONS,
        "https://github.com/settings/installations"
    );
    let said = |state: &State, asking| {
        let row = state.sign_ins(true, asking).unwrap();
        row.opened.unwrap().uninstall
    };
    let connected = State::Connected {
        repositories: 12,
        by_other: false,
    };
    assert!(said(&connected, true));
    assert!(!said(&connected, false));
    assert!(said(&State::Disconnected, false));
    // Nobody knows whether GitHub has the app where nothing was ended here.
    assert!(!said(&State::NotConnected, false));
    // In all else the two are one: not connected.
    let of = |state: &State| {
        let row = state.sign_ins(true, false).unwrap();
        let body = row.opened.unwrap();
        (
            row.status,
            row.dot,
            body.line.map(str::to_owned),
            body.quiet,
            body.buttons,
        )
    };
    assert_eq!(of(&State::Disconnected), of(&State::NotConnected));
    assert_eq!(
        State::Disconnected.sign_ins(false, false),
        State::NotConnected.sign_ins(false, false)
    );
    assert_eq!(
        State::Disconnected.new_project(),
        State::NotConnected.new_project()
    );
    for key in [true, false] {
        for reason in [Reason::NotReadable, Reason::NoSignIn] {
            assert_eq!(
                project(&State::Disconnected, reason.clone(), key, &[]),
                project(&State::NotConnected, reason, key, &[])
            );
        }
    }
    for action in [Connect, UseKey, OpenSignIns, Disconnect] {
        assert_eq!(
            State::Disconnected.takes(action),
            State::NotConnected.takes(action)
        );
    }
}

#[test]
fn connect_github_a_connection_says_that_a_fonso_must_be_asked() {
    assert_eq!(
        super::ASK_TO_WATCH,
        format!(
            "A Fonso reads new issues and pull requests once you ask it to, for example: “{}”",
            super::WATCH
        )
    );
    let connected = |by_other| State::Connected {
        repositories: 12,
        by_other,
    };
    for by_other in [false, true] {
        let state = connected(by_other);
        let row = state.sign_ins(true, false).unwrap();
        assert_eq!(row.opened.unwrap().quiet, Some(super::ASK_TO_WATCH));
    }

    // On a project's page only where nothing else is missing, so that it
    // never stands beside a line that says why nobody hears.
    let not = |reason| Coverage::NotCovered(reason);
    for coverage in [Coverage::Covered, not(Reason::NotWatchedYet)] {
        for state in [
            connected(false),
            State::Choosing,
            State::NotDisconnected {
                sentence: String::new(),
            },
        ] {
            assert!(state.asks_to_watch(&coverage), "{state:?}");
            let about = About {
                coverage: &coverage,
                key: false,
                others: &[],
            };
            assert_eq!(state.project(about), None);
        }
        for state in [
            State::Unknown,
            State::NotConnected,
            State::Disconnected,
            State::Waiting,
            refused("offline"),
        ] {
            assert!(!state.asks_to_watch(&coverage), "{state:?}");
        }
    }
    for coverage in [
        Coverage::Unknown,
        not(Reason::NoSignIn),
        not(Reason::NotReadable),
        not(Reason::NotChosen),
        not(Reason::SeveralProjects(Vec::new())),
        not(Reason::NoProject),
        not(Reason::InvalidName),
        not(Reason::Other),
    ] {
        assert!(!connected(false).asks_to_watch(&coverage), "{coverage:?}");
    }
}
