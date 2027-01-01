use super::*;

const NAME: &str = "Mira";
const BOT: &str = "mira-alfonso";

fn shown(standing: Standing) -> (String, bool, Option<String>) {
    let row = row(Some(&standing)).expect("a known state has its row");
    let words = match row.quiet {
        Some(quiet) => format!("{} · {quiet}", row.words),
        None => row.words,
    };
    (
        words,
        row.needs,
        row.button.map(|button| button.label(NAME)),
    )
}

#[test]
fn each_way_a_fonso_stands_on_github_has_its_line_and_at_most_one_button() {
    let login = || BOT.to_owned();
    let cases = [
        (
            Standing::NoBot { key: true },
            "Writes as you · Its comments and commits on GitHub carry your name.",
            false,
            Some("Give Mira its own bot…"),
        ),
        (
            Standing::NoBot { key: false },
            "Doesn’t write on GitHub yet · With its own bot it can, under its own name.",
            false,
            Some("Give Mira its own bot…"),
        ),
        (
            Standing::Unfinished,
            "Its bot isn’t finished",
            true,
            Some("Continue…"),
        ),
        (
            Standing::Waiting,
            "Its bot waits for your answer",
            true,
            Some("Show the request"),
        ),
        (
            Standing::Ready {
                login: login(),
                repositories: Some(3),
            },
            "Writes as mira-alfonso · 3 repositories",
            false,
            Some("Open on GitHub"),
        ),
        (
            Standing::NoneInProjects { login: login() },
            "mira-alfonso can’t write anywhere yet",
            true,
            Some("Choose repositories…"),
        ),
        (
            Standing::Unheard { login: login() },
            "Writes as mira-alfonso, but doesn’t hear about new comments yet",
            false,
            None,
        ),
        (
            Standing::Elsewhere {
                computer: "studio".into(),
            },
            "Set up its bot in Alfonso on studio.",
            false,
            None,
        ),
    ];
    for (standing, words, needs, button) in cases {
        assert_eq!(
            shown(standing.clone()),
            (words.to_owned(), needs, button.map(str::to_owned)),
            "{standing:?}"
        );
    }
}

#[test]
fn a_count_that_isnt_known_is_left_out_and_one_is_a_repository() {
    let ready = |repositories| {
        shown(Standing::Ready {
            login: BOT.into(),
            repositories,
        })
        .0
    };
    assert_eq!(ready(None), "Writes as mira-alfonso");
    assert_eq!(ready(Some(0)), "Writes as mira-alfonso · 0 repositories");
    assert_eq!(ready(Some(1)), "Writes as mira-alfonso · 1 repository");
}

#[test]
fn there_is_no_row_before_the_state_is_known() {
    let known = Standing::NoBot { key: true };
    assert_eq!(row(None), None);
    assert!(row(Some(&known)).is_some());
}

fn accounts(own: Option<&str>, organizations: &[&str]) -> Accounts {
    Accounts {
        own: own.map(str::to_owned),
        organizations: organizations.iter().map(|&one| one.to_owned()).collect(),
    }
}

fn rows(question: &Question, accounts: &Accounts) -> Vec<(String, Option<String>, bool)> {
    question
        .choices(accounts)
        .into_iter()
        .map(|choice| (choice.label, choice.quiet, choice.picked))
        .collect()
}

#[test]
fn the_only_account_known_is_picked_and_continue_is_on() {
    let known = accounts(Some("ada-example"), &[]);
    let question = Question::default();
    assert_eq!(
        rows(&question, &known),
        [
            (
                "Your own account".into(),
                Some("ada-example".to_owned()),
                true
            ),
            ("An organization".into(), None, false),
        ]
    );
    assert_eq!(question.owner(&known), Some(Owner::Own));
}

#[test]
fn with_a_choice_to_make_nothing_is_picked_and_continue_waits() {
    let known = accounts(Some("ada-example"), &["zebra", "acme"]);
    let mut question = Question::default();
    assert_eq!(
        rows(&question, &known),
        [
            (
                "Your own account".into(),
                Some("ada-example".to_owned()),
                false
            ),
            ("acme".into(), Some("Organization".to_owned()), false),
            ("zebra".into(), Some("Organization".to_owned()), false),
            ("Another organization".into(), None, false),
        ]
    );
    assert_eq!(question.owner(&known), None);
    question.pick(Pick::Known("acme".into()));
    assert_eq!(
        question.owner(&known),
        Some(Owner::Organization("acme".into()))
    );
    // The organization is no longer connected: nothing stands picked for it.
    let fewer = accounts(Some("ada-example"), &["zebra"]);
    assert_eq!(question.picked(&fewer), None);
    assert_eq!(question.owner(&fewer), None);
}

#[test]
fn with_no_account_known_nothing_is_picked() {
    let question = Question::default();
    assert_eq!(
        rows(&question, &Accounts::default()),
        [
            ("Your own account".into(), None, false),
            ("An organization".into(), None, false),
        ]
    );
    assert_eq!(question.owner(&Accounts::default()), None);
}

#[test]
fn another_organization_needs_a_name_github_allows() {
    let known = accounts(Some("ada-example"), &["acme"]);
    let mut question = Question::default();
    question.pick(Pick::Typed);
    assert_eq!(question.owner(&known), None);
    assert!(!question.mistyped(&known), "an empty field is no mistake");
    question.typed = " https://github.com/studio ".into();
    assert_eq!(
        question.owner(&known),
        Some(Owner::Organization("studio".into()))
    );
    question.typed = "the studio".into();
    assert_eq!(question.owner(&known), None);
    assert!(question.mistyped(&known));
    // What is typed is kept, but counts only while that row is picked.
    question.pick(Pick::Own);
    assert_eq!(question.owner(&known), Some(Owner::Own));
    assert!(!question.mistyped(&known));
    assert_eq!(question.typed, "the studio");
}

#[test]
fn nothing_is_called_a_mistake_while_it_can_still_become_a_name() {
    let known = accounts(None, &[]);
    let mut question = Question::default();
    question.pick(Pick::Typed);
    for unfinished in ["https:/", "https://git", "www.", "github.com/", "acme-"] {
        question.typed = unfinished.into();
        assert_eq!(question.owner(&known), None, "{unfinished}");
        assert!(!question.mistyped(&known), "{unfinished}");
    }
    for wrong in ["-acme", "acme--", "ac me", "https://example.com/acme"] {
        question.typed = wrong.into();
        assert_eq!(question.owner(&known), None, "{wrong}");
        assert!(question.mistyped(&known), "{wrong}");
    }
}

#[test]
fn the_owners_line_stands_only_with_an_organization_and_moves_nothing() {
    let known = accounts(Some("ada-example"), &["acme"]);
    let mut question = Question::default();
    let always = question.terms(&known);
    assert_eq!(always, "This can’t be changed later.");
    question.pick(Pick::Own);
    assert_eq!(question.terms(&known), always);
    for pick in [Pick::Known("acme".into()), Pick::Typed] {
        question.pick(pick);
        assert_eq!(
            question.terms(&known),
            "This can’t be changed later. You need to be an owner of the organization."
        );
    }
}

#[test]
fn a_login_is_read_as_typed_or_from_an_address() {
    let longest = "a".repeat(39);
    for (text, expected) in [
        ("acme", Some("acme")),
        ("  Acme-Studio2 ", Some("Acme-Studio2")),
        (longest.as_str(), Some(longest.as_str())),
        ("github.com/acme", Some("acme")),
        ("https://github.com/acme/", Some("acme")),
        ("HTTPS://www.GitHub.com/acme/site?tab=issues", Some("acme")),
        ("https://github.com/acme#readme", Some("acme")),
        ("https://github.com/orgs/acme/repositories", Some("acme")),
        ("", None),
        ("a b", None),
        ("-acme", None),
        ("acme-", None),
        ("ac--me", None),
        ("acmé", None),
        ("acme/site", None),
        ("github.com", None),
        ("https://github.com/", None),
        ("https://github.com/orgs", None),
        ("https://example.com/acme", None),
        ("https://github.com.example.com/acme", None),
    ] {
        assert_eq!(login(text).as_deref(), expected, "{text:?}");
    }
    assert_eq!(login(&"a".repeat(40)), None);
}

#[test]
fn only_a_pasted_address_is_replaced_by_its_login() {
    assert_eq!(pasted("https://github.com/acme\n").as_deref(), Some("acme"));
    assert_eq!(pasted("acme"), None);
    assert_eq!(pasted("https://github.com/a b"), None);
}

fn marks(run: &Run) -> Vec<Mark> {
    run.steps(NAME, Some(BOT))
        .iter()
        .map(|step| step.mark)
        .collect()
}

/// The words, the line and the buttons of the step the run is at.
fn now(run: &Run) -> (String, Option<String>, Vec<&'static str>) {
    let step = run.steps(NAME, Some(BOT)).swap_remove(run.at as usize);
    (
        step.words,
        step.line,
        step.buttons.into_iter().map(RunButton::label).collect(),
    )
}

#[test]
fn the_step_under_way_says_what_to_do_and_the_others_only_their_names() {
    use Mark::{Done, Later, Now};
    let mut run = Run::new();
    assert_eq!(marks(&run), [Now, Later, Later, Later]);
    let again = vec!["Open the page again"];
    let line = |words: &str| Some(words.to_owned());
    assert_eq!(
        now(&run),
        (
            "Create the bot on GitHub".into(),
            line("GitHub’s page is filled in. Press Create there."),
            vec!["Start again", "Open the page again"]
        )
    );
    run = Run::at(Step::Repositories);
    assert_eq!(marks(&run), [Done, Now, Later, Later]);
    assert_eq!(
        now(&run),
        (
            "Choose the repositories".into(),
            line("Choose them on GitHub’s next page."),
            again
        )
    );
    run = Run::at(Step::Allow);
    assert_eq!(marks(&run), [Done, Done, Now, Later]);
    let allow = "Allow what it may do".to_owned();
    assert_eq!(
        now(&run),
        (
            allow.clone(),
            line("The request comes in a moment."),
            vec![]
        )
    );
    run.request = true;
    assert_eq!(
        now(&run),
        (
            allow,
            line("Waiting for your answer."),
            vec!["Show the request"]
        )
    );
    assert!(run.goes_on(NAME).is_some());
    run = Run::at(Step::Ready);
    assert_eq!(marks(&run), [Done; 4]);
    assert_eq!(
        now(&run),
        (
            "Ready".into(),
            line("Mira now writes on GitHub as mira-alfonso."),
            vec!["Done"]
        )
    );
    assert_eq!(run.goes_on(NAME), None);
    for step in run.steps(NAME, Some(BOT)).iter().take(3) {
        assert_eq!(step.line, None);
        assert!(step.buttons.is_empty());
    }
}

#[test]
fn every_end_has_its_sentence_in_the_place_of_its_step_and_its_buttons() {
    for (code, sentence, buttons) in [
        (
            "agent_held_elsewhere",
            "Mira lives on studio. Set up its bot there.",
            vec!["Close"],
        ),
        (
            "github_app_agent_exists",
            "Mira has a bot already: mira-alfonso.",
            vec!["Close"],
        ),
        (
            "github_app_code_invalid",
            "GitHub’s page was open too long.",
            vec!["Start again"],
        ),
        (
            "github_app_conversion_unknown",
            "It isn’t known whether GitHub made the bot. If “mira-alfonso” stands on GitHub’s page of your apps, delete it there first.",
            vec!["Open that page", "Start again"],
        ),
        (
            "create_not_finished",
            "GitHub didn’t send back an answer that CortexKit can use. The bot may exist on GitHub all the same. Look there before you start again.",
            vec!["Open that page", "Start again"],
        ),
        (
            "github_app_unsaved",
            "GitHub made the bot, but it couldn’t be saved here. Delete it on GitHub, then start again.",
            vec!["Open that page", "Start again"],
        ),
        (
            "install_not_finished",
            "No repositories were chosen yet.",
            vec!["Continue"],
        ),
        (
            "multiple_installations",
            "The bot stands at more than one account on GitHub. Remove it from all but one, then continue.",
            vec!["Open that page", "Continue"],
        ),
        (
            "approval_declined",
            "You didn’t allow it, so the bot can’t write yet.",
            vec!["Close"],
        ),
        (
            "vault_unavailable",
            "The Credential Vault doesn’t answer right now.",
            vec!["Try again"],
        ),
        (
            "github_identity_conflict",
            "Mira has another GitHub account, set by hand. Remove that one first, then try again.",
            vec!["Try again"],
        ),
        (
            "gone",
            "Mira isn’t here any more, so it can’t get a bot.",
            vec!["Close"],
        ),
        (
            "relay_slot_limit",
            "Your account has no room for the GitHub notices of another bot. Remove a bot that isn’t used any more, then try again.",
            vec!["Try again"],
        ),
        (
            "fleet_unnamed",
            "This computer has no shared list of Fonsos and projects yet. To try again, run this in a terminal first: ck projects log enable",
            vec!["Try again"],
        ),
        (
            "machine_id_missing",
            "This computer has no ID from CortexKit yet. To try again, run this in a terminal first: ck module restart claustrum",
            vec!["Try again"],
        ),
        (
            "not_found",
            "The Credential Vault doesn’t have this bot any more. Look on GitHub’s page of your apps first.",
            vec!["Open that page", "Start again"],
        ),
    ] {
        let mut end = End::new(code).with_message("The helper’s sentence.");
        end.computer = Some("studio".into());
        let run = Run {
            end: Some(end),
            ..Run::at(Step::Repositories)
        };
        assert_eq!(now(&run), (sentence.into(), None, buttons), "{code}");
        assert_eq!(
            marks(&run),
            [Mark::Done, Mark::Failed, Mark::Later, Mark::Later],
            "{code}"
        );
        assert_eq!(run.goes_on(NAME), None, "{code}");
    }
}

#[test]
fn a_declined_request_can_be_shown_again_while_there_is_one() {
    let run = Run {
        request: true,
        end: Some(End::new("approval_declined")),
        ..Run::at(Step::Allow)
    };
    assert_eq!(run.buttons(), [RunButton::ShowRequestAgain]);
    assert!(!run.over());
}

#[test]
fn a_refusal_without_our_own_sentence_shows_the_helpers_message() {
    // The remaining codes documented by the helper, plus a future code.
    for (code, message) in [
        ("agent_invalid", "The Fonso’s ID isn’t valid."),
        (
            "agent_residence_unknown",
            "It isn’t known yet where this Fonso lives.",
        ),
        (
            "approval_stale",
            "The check that it’s you no longer counts.",
        ),
        (
            "approval_unavailable",
            "The check that it’s you couldn’t be made.",
        ),
        (
            "audit_write_failed",
            "The vault couldn’t record the change.",
        ),
        (
            "bot_user_unavailable",
            "GitHub didn’t confirm the bot’s account.",
        ),
        (
            "caller_forbidden",
            "Agents and Projects refused the vault’s request.",
        ),
        ("github_app_failed", "The bot couldn’t be finished."),
        (
            "github_app_inactive",
            "The bot is switched off in the vault.",
        ),
        (
            "github_app_install_mismatch",
            "GitHub reported a different bot.",
        ),
        (
            "identity_replace_unsupported",
            "Agents and Projects on this computer can’t replace a bot yet.",
        ),
        (
            "identity_unavailable",
            "Agents and Projects couldn’t look up or update this Fonso.",
        ),
        ("invalid_params", "The request isn’t valid."),
        ("invalid_state", "The Fonso is moving to another computer."),
        (
            "policy_unavailable",
            "The vault couldn’t read its rules for bots.",
        ),
        (
            "relay_app_mismatch",
            "The place for this bot’s notices belongs to another bot.",
        ),
        (
            "relay_registration_failed",
            "GitHub’s notices don’t reach this bot.",
        ),
        (
            "relay_reply_invalid",
            "The service for GitHub’s notices gave no usable answer.",
        ),
        (
            "relay_request_refused",
            "The service for GitHub’s notices refused the request.",
        ),
        (
            "relay_slot_expired",
            "The place for this bot’s notices ran out.",
        ),
        (
            "relay_unavailable",
            "A service that the vault needs didn’t answer.",
        ),
        (
            "relay_unavailable_for_account",
            "This account can’t use the service for GitHub’s notices.",
        ),
        ("something_new", "The helper says what happened."),
    ] {
        let run = Run {
            end: Some(End::new(code).with_message(message)),
            ..Run::new()
        };
        let step = &run.steps(NAME, Some(BOT))[0];
        assert_eq!(step.words, "Mira’s bot couldn’t be finished.", "{code}");
        assert_eq!(step.line.as_deref(), Some(message), "{code}");
        assert_eq!(step.buttons, [RunButton::TryAgain], "{code}");
        assert_eq!(
            step.spoken(),
            format!("Mira’s bot couldn’t be finished., failed: {message}")
        );
    }
}

#[test]
fn only_a_short_plain_single_line_can_accompany_the_general_sentence() {
    let line = |end| {
        Run {
            end: Some(end),
            ..Run::new()
        }
        .steps(NAME, None)[0]
            .line
            .clone()
    };
    let code = "something_new";
    assert_eq!(line(End::new(code)), None);
    let longest = "é".repeat(300);
    assert_eq!(line(End::new(code).with_message(&longest)), Some(longest));
    for message in [
        "",
        code,
        "Message with a newline.\n",
        "Message with a tab\there.",
        "Message with a line separator.\u{2028}",
        "Press Esc.\u{1b}",
        "See https://example.test/.",
        "See example.test.",
        "See //localhost/path.",
        "See mailto:help@example.test.",
        &"é".repeat(301),
    ] {
        assert_eq!(
            line(End::new(code).with_message(message)),
            None,
            "{message:?}"
        );
    }
}

#[test]
fn a_refusal_that_named_a_bot_continues_that_bot() {
    for code in [
        "github_identity_conflict",
        "gone",
        "relay_slot_limit",
        "fleet_unnamed",
        "machine_id_missing",
        "unknown_refusal",
    ] {
        let mut run = Run::at(Step::Repositories);
        let mut end = End::new(code);
        end.slug = Some(BOT.into());
        run.end = Some(end);
        assert_eq!(run.buttons(), [RunButton::Continue], "{code}");
    }
    let run = Run {
        end: Some(End::new("continue_needs_update")),
        ..Run::at(Step::Repositories)
    };
    assert_eq!(run.buttons(), [RunButton::OpenUpdates]);
    assert_eq!(
        run.steps(NAME, Some(BOT))[1].words,
        "Going on with this bot needs a newer Credential Vault. Update CortexKit, then continue."
    );
}

#[test]
fn only_notice_refusals_that_can_change_offer_try_again() {
    for code in [
        "relay_unavailable",
        "relay_registration_failed",
        "github_app_rotation_pending",
        "vault_unavailable",
    ] {
        assert_eq!(
            NoticeIssue::Refused(code.into()).button(),
            Some(RowButton::TryAgain),
            "{code}"
        );
    }
    for code in [
        "relay_slot_expired",
        "relay_slot_limit",
        "relay_scope_conflict",
        "github_app_no_relay",
        "not_found",
        "invalid_params",
        "later_code",
    ] {
        assert_eq!(NoticeIssue::Refused(code.into()).button(), None, "{code}");
    }
    assert_eq!(
        NoticeIssue::NeedsUpdate {
            last: "relay_unavailable".into()
        }
        .button(),
        Some(RowButton::OpenUpdates)
    );
}

#[test]
fn the_recorded_service_states_stand_as_their_rows() {
    let ready = Standing::Ready {
        login: "ada-bot".into(),
        repositories: Some(1),
    };
    let cases = [
        ("none", Standing::NoBot { key: true }),
        ("setting-up", Standing::Unfinished),
        ("waiting-for-approval", Standing::Waiting),
        ("waiting-for-approval-card-not-filed", Standing::Waiting),
        ("ready", ready.clone()),
        ("ready-and-waiting", ready),
        (
            "no-repository",
            Standing::NoneInProjects {
                login: "ada-bot".into(),
            },
        ),
        (
            "declined",
            Standing::NoneInProjects {
                login: "ada-bot".into(),
            },
        ),
        ("disabled", Standing::Disabled),
        ("moving", Standing::Moving),
        (
            "elsewhere",
            Standing::Elsewhere {
                computer: "studio".into(),
            },
        ),
    ];
    for (name, want) in cases {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/github-bot-state-v1")
            .join(format!("{name}.json"));
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let reply = wire::reply(Ok(serde_json::to_vec(&value["reply"]["body"]).unwrap())).unwrap();
        assert_eq!(
            Standing::from_connection(&reply, true, Some("studio"), None),
            Some(want),
            "{name}"
        );
    }
}

#[test]
fn a_press_starts_goes_on_or_tries_the_same_step_again() {
    let ended = |code: &str, at| Run {
        end: Some(End::new(code)),
        ..Run::at(at)
    };
    let mut run = ended("github_app_conversion_unknown", Step::Create);
    assert!(!run.press(RunButton::OpenThatPage));
    assert!(run.end.is_some(), "opening a page leaves the end in place");
    assert!(run.press(RunButton::StartAgain));
    assert_eq!(run, Run::new());
    let mut run = ended("install_not_finished", Step::Repositories);
    assert!(run.press(RunButton::Continue));
    assert_eq!(run, Run::at(Step::Repositories));
    let mut run = ended("vault_unavailable", Step::Allow);
    assert!(run.press(RunButton::TryAgain));
    assert_eq!(run, Run::at(Step::Allow));
}

#[test]
fn a_bot_begun_earlier_goes_on_at_its_step() {
    assert_eq!(
        Run::resumed(&Standing::Unfinished),
        Some(Run::at(Step::Repositories))
    );
    let waiting = Run::resumed(&Standing::Waiting).expect("a waiting request goes on");
    assert_eq!((waiting.at, waiting.request), (Step::Allow, true));
    assert_eq!(Run::resumed(&Standing::NoBot { key: true }), None);
}

#[test]
fn a_run_with_nothing_left_to_do_is_over() {
    assert!(Run::at(Step::Ready).over());
    assert!(!Run::new().over());
    let ended = |code: &str| Run {
        end: Some(End::new(code)),
        ..Run::new()
    };
    assert!(ended("github_app_agent_exists").over());
    assert!(!ended("github_app_code_invalid").over());
}

#[test]
fn names_that_arent_known_are_left_out_of_the_sentences() {
    assert_eq!(
        intro(Some(BOT)),
        "Its comments, reviews and commits then carry its own name, “mira-alfonso”. You choose the repositories it works in."
    );
    assert_eq!(
        intro(None),
        "Its comments, reviews and commits then carry its own name. You choose the repositories it works in."
    );
    let ended = |code: &str| Run {
        end: Some(End::new(code)),
        ..Run::new()
    };
    let words = |run: Run| run.steps(NAME, None).swap_remove(run.at as usize).words;
    assert_eq!(
        words(ended("github_app_agent_exists")),
        "Mira has a bot already."
    );
    assert_eq!(
        words(ended("agent_held_elsewhere")),
        "Mira lives on another computer. Set up its bot there."
    );
    assert!(
        words(ended("github_app_conversion_unknown"))
            .contains("If it stands on GitHub’s page of your apps")
    );
}
