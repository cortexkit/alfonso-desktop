use super::{About, Action::*, Dot, ProjectLine, State, UPDATE_FIRST};
use crate::wire::connections::coverage::{Coverage, Reason};

/// What `state` says on the page of a project whose repository is not
/// covered for `reason`, with a GitHub key in the vault or none.
fn project(state: &State, reason: Reason, key: bool, others: &[&str]) -> Option<ProjectLine> {
    state.project(
        true,
        About {
            coverage: &Coverage::NotCovered(reason),
            key,
            others,
        },
    )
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
        State::Connected { repositories: 12 },
        refused("offline"),
        refused("account_login_required"),
    ]
}

#[test]
fn connect_github_switch_off_adds_nothing_in_all_three_places() {
    for (state, opened) in states()
        .iter()
        .flat_map(|state| [(state, false), (state, true)])
    {
        assert!(state.sign_ins(false, opened, opened).is_none());
        assert!(state.new_project(false).is_none());
        let about = About {
            coverage: &Coverage::NotCovered(Reason::NoSignIn),
            key: false,
            others: &[],
        };
        assert!(state.project(false, about).is_none());
    }
}

#[test]
fn connect_github_sign_ins_words_and_controls() {
    let [unknown, not_connected, waiting, connected, offline, sign_in] = states();
    assert!(unknown.sign_ins(true, false, false).is_none());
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
            &[ChooseRepositories, AskDisconnect][..],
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
        let closed = state.sign_ins(true, false, false).unwrap();
        assert_eq!(
            (closed.status.as_str(), closed.dot, closed.button),
            (words, dot, closed_button)
        );
        assert!(closed.opened.is_none());
        let opened = state.sign_ins(true, true, false).unwrap();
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
            ChooseRepositories => (None, None),
            TryAgain => (Some("The service is offline."), None),
            SignIn => (
                Some("Sign in to CortexKit first. GitHub's messages come to your account."),
                None,
            ),
            _ => unreachable!(),
        };
        assert_eq!((body.line, body.quiet), (line, quiet));
    }
    let one = State::Connected { repositories: 1 };
    let confirming = one.sign_ins(true, true, true).unwrap();
    assert_eq!(confirming.status, "1 repository");
    let question = confirming.opened.unwrap();
    assert_eq!(
        question.line,
        Some("Your Fonsos won't hear from GitHub any more, unless a key or a bot watches there.")
    );
    assert_eq!(question.buttons, &[Disconnect, Keep]);
}

#[test]
fn connect_github_new_project_words_and_controls() {
    let [unknown, not_connected, waiting, connected, offline, sign_in] = states();
    assert!(unknown.new_project(true).is_none());
    assert!(connected.new_project(true).is_none());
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
        let words = state.new_project(true).unwrap();
        assert_eq!(
            (words.title, words.line, words.quiet),
            (Some(title), Some(line), quiet)
        );
        assert_eq!(words.buttons, &[action]);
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
            assert_eq!(state.project(true, about), None);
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
        line(State::Connected { repositories: 12 }).unwrap().1,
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
            &State::Connected { repositories: 12 },
            Reason::SeveralProjects(ids),
            false,
            others,
        )
        .unwrap();
        assert_eq!((said.line, said.button), (line, None));
    }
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
        let row = state.sign_ins(true, true, false).unwrap();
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
    let asked = state.sign_ins(true, true, true).unwrap().opened.unwrap();
    assert_eq!(asked.buttons, &[Disconnect, Keep]);
    assert_eq!(state.new_project(true).unwrap().buttons, &[ConnectAgain]);
    assert_eq!(project(&state, Reason::NoSignIn, false, &[]), None);
}

#[test]
fn connect_github_every_button_shown_is_taken_and_none_of_another_state() {
    for state in states() {
        let shown = [
            state
                .sign_ins(true, false, false)
                .and_then(|row| row.button),
            project(&state, Reason::NoSignIn, false, &[]).and_then(|line| line.button),
            project(&state, Reason::NotReadable, true, &[]).and_then(|line| line.button),
        ];
        let opened = [false, true]
            .into_iter()
            .filter_map(|asking| state.sign_ins(true, true, asking)?.opened)
            .chain(state.new_project(true))
            .flat_map(|words| words.buttons);
        for button in shown.iter().flatten().chain(opened) {
            assert!(state.takes(*button), "{state:?} takes {button:?}");
        }
    }
    assert!(!State::Waiting.takes(Connect));
    assert!(!State::NotConnected.takes(Disconnect));
    assert!(!State::Unknown.takes(Connect));
}
