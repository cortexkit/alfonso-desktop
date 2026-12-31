//! Three new projects brought over on a computer that has nothing yet: what
//! stands where there is no model, one new workspace for all of them, and an
//! import that stops before the last one is added.

use std::collections::BTreeSet;

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::launch::{Launch, Refusal, Served};
use super::super::no_model::{self, Act, NoModel};
use super::super::programs::{Missing, Stands, became_ready, kept_out_words};
use super::super::review;
use super::*;
use crate::wire::Op;
use crate::wire::harness_programs::{OPENCODE, Program, Programs, State, status};
use crate::wire::projects::{CheckedCall, CheckedStop, Listing as Registry};

const GARDEN: &str = "/home/ada/Work/garden";
const SHOP: &str = "/home/ada/Work/shop";
const NOTES: &str = "/home/ada/Work/old-notes";

pub(super) fn walk_scan() -> Scan {
    Scan {
        chats: vec![
            chat("opencode2", "Before the move", NOTES, HOUR),
            chat("opencode2", "Watering", GARDEN, 2 * HOUR),
            chat("opencode2", "Opening hours", SHOP, 3 * HOUR),
            chat("opencode2", "Price list", SHOP, 4 * HOUR),
        ],
        ..scan()
    }
}

pub(super) fn nothing_known() -> Known {
    Known {
        home: Some("/home/ada".into()),
        ..Known::default()
    }
}

/// The three pages with every name filled and no workspace picked.
pub(super) fn pages(groups: &[chats::Group], scan: &Scan) -> Setup {
    let mut picks = Picks::default();
    picks.seed(scan);
    let mut setup = Setup::default();
    setup.follow(groups, &picks, avatar);
    let names = ["Notes", "Beds", "Till", "Prices"];
    for (one, name) in setup
        .projects
        .iter_mut()
        .flat_map(|project| &mut project.alfonsos)
        .zip(names)
    {
        one.name = name.into();
    }
    setup
}

fn list(rows: ModelList) -> Models {
    Models::from([("opencode2".to_owned(), rows)])
}

fn rows(name: &str) -> Vec<Program> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/harness-install-made-up")
        .join(format!("{name}.reply.json"));
    status(&std::fs::read(path).unwrap()).unwrap()
}

/// What stands on the shop's page, which has two Fonsos of OpenCode 2, and
/// what its foot says.
fn shop(models: &Models, programs: &Programs) -> (Vec<NoModel>, Option<String>) {
    shop_with(models, programs, &BTreeSet::new(), None)
}

fn shop_with(
    models: &Models,
    programs: &Programs,
    fresh: &BTreeSet<&'static str>,
    routing: Option<&str>,
) -> (Vec<NoModel>, Option<String>) {
    let (scan, known) = (walk_scan(), nothing_known());
    let groups = chats::groups(&scan, &known);
    let mut setup = pages(&groups, &scan);
    name_new(&mut setup, 2, "Home");
    let stands = Stands {
        programs,
        missing: &Missing::default(),
        fresh,
        routing,
    };
    (
        no_model::on_page(&setup.projects[2], models, stands),
        setup::missing(&setup.projects[2], &groups[2], &setup, models, stands),
    )
}

/// An empty list with each reason that routing gives for one.
fn reasons() -> Vec<Models> {
    let examples = crate::panes::empty_models::examples().into_iter();
    let given = examples.filter(|(choices, _)| choices.empty_reason.is_some());
    given
        .map(|(choices, _)| list(ModelList::read(choices, false)))
        .collect()
}

#[test]
fn a_page_without_a_model_says_why_once_and_offers_the_way_on() {
    let empty = list(ModelList::EMPTY);
    let failed = list(ModelList::Failed("Routing isn’t running right now.".into()));
    let install = Some(("Install OpenCode 2".to_owned(), Act::Install(OPENCODE)));
    let later = "Its models show once OpenCode 2 is installed.";
    for (state, models, words, act, other, foot) in [
        (
            "status-opencode-missing",
            &empty,
            "OpenCode 2 isn’t installed yet.",
            install.clone(),
            later,
            Some("OpenCode 2 isn’t installed yet."),
        ),
        // Why routing couldn't answer doesn't matter while it is missing.
        (
            "status-opencode-missing",
            &failed,
            "OpenCode 2 isn’t installed yet.",
            install.clone(),
            later,
            Some("OpenCode 2 isn’t installed yet."),
        ),
        (
            "status-opencode-installing",
            &empty,
            "Installing OpenCode 2…",
            None,
            later,
            Some("Installing OpenCode 2…"),
        ),
        (
            "status-opencode-broken",
            &empty,
            "OpenCode 2 on this computer doesn’t work with CortexKit.",
            install.clone(),
            later,
            Some("OpenCode 2 on this computer doesn’t work with CortexKit."),
        ),
        (
            "status-opencode-failed",
            &empty,
            "OpenCode 2 couldn’t be installed.",
            Some(("Try again…".to_owned(), Act::Install(OPENCODE))),
            later,
            Some("OpenCode 2 couldn’t be installed."),
        ),
        // Review takes such chats out and says so, so Next is on.
        (
            "status-opencode-not-offered",
            &empty,
            &kept_out_words(OPENCODE),
            None,
            "Can’t import yet.",
            None,
        ),
        (
            "status-opencode-ready",
            &empty,
            "No sign-in or key here works with OpenCode 2.",
            Some((
                "Open Sign-ins & keys".to_owned(),
                Act::Open(crate::panes::empty_models::Open::SignIns),
            )),
            "No sign-in or key here works with OpenCode 2. Add one, or sign in again.",
            Some("No model for Till yet."),
        ),
        (
            "status-opencode-ready",
            &failed,
            "Routing isn’t running right now.",
            Some(("Try again".to_owned(), Act::ReadAgain("opencode2"))),
            "Routing isn’t running right now.",
            Some("No model for Till yet."),
        ),
    ] {
        // Routing's own reason for an empty list changes nothing while the
        // program isn't there: a sign-in couldn't help then.
        let reasons = match state {
            "status-opencode-ready" => Vec::new(),
            _ => reasons(),
        };
        for models in std::iter::once(models).chain(&reasons) {
            let (shown, missing) = shop(models, &Programs::shown(rows(state)));
            assert_eq!(shown.len(), 2, "{state}");
            assert_eq!((shown[0].words.as_str(), &shown[0].act), (words, &act));
            assert_eq!(
                (shown[1].words.as_str(), &shown[1].act),
                (other, &None),
                "{state}: one offer for the page"
            );
            assert_eq!(missing.as_deref(), foot, "{state}");
        }
    }
    // Nothing is claimed of a list or a program that wasn't read.
    let ready = Programs::shown(rows("status-opencode-ready"));
    for (models, programs) in [
        (&Models::new(), &ready),
        (&list(ModelList::InFlight), &ready),
        (&empty, &Programs::default()),
        (&reasons()[0], &Programs::default()),
    ] {
        let (shown, missing) = shop(models, programs);
        assert!(
            shown
                .iter()
                .all(|one| one.words == setup::READING_MODELS && one.reading)
        );
        assert_eq!(missing.as_deref(), Some(setup::READING_MODELS));
    }
    // Installed a moment ago, the program may not have started once yet.
    let fresh = BTreeSet::from(["opencode2"]);
    let starting = "OpenCode 2 is still starting. Its models show in a few minutes.";
    for models in [&empty, &Models::new()] {
        let (shown, missing) = shop_with(models, &ready, &fresh, None);
        assert!(
            shown
                .iter()
                .all(|one| one.words == starting && !one.reading)
        );
        assert_eq!(
            shown[0].act.as_ref().map(|(_, act)| act),
            Some(&Act::Open(crate::panes::empty_models::Open::SignIns))
        );
        assert_eq!(shown[1].act, None);
        assert_eq!(missing.as_deref(), Some("OpenCode 2 is still starting."));
    }
    assert!(shop_with(&failed, &ready, &fresh, None).0[0].act.is_some());
    // One that was removed again doesn't start.
    let gone = Programs::shown(rows("status-opencode-missing"));
    assert_eq!(shop_with(&empty, &gone, &fresh, None).0[0].act, install);
    // A list with models needs nothing said, whatever the program's state:
    // Review installs it first.
    let missing = Programs::shown(rows("status-opencode-missing"));
    assert_eq!(shop(&models(), &missing), (Vec::new(), None));
}

#[test]
fn a_new_program_waits_only_if_routing_may_not_have_its_model_list() {
    use crate::panes::empty_models;
    use crate::wire::head_model::EmptyReason;
    let ready = Programs::shown(rows("status-opencode-ready"));
    for (routing, definite) in [
        (None, false),
        (Some("0.1.0"), false),
        (Some("0.1.1"), true),
        (Some("0.1.2"), true),
    ] {
        for fresh in [BTreeSet::new(), BTreeSet::from(["opencode2"])] {
            let (shown, foot) = shop_with(&models(), &ready, &fresh, routing);
            assert!(shown.is_empty() && foot.is_none());
            for (choices, open) in empty_models::examples() {
                let starting = match choices.empty_reason {
                    Some(EmptyReason::ListPending) => true,
                    Some(EmptyReason::NoLoginFits) => !definite && !fresh.is_empty(),
                    None => !fresh.is_empty(),
                    _ => false,
                };
                let reason = if starting {
                    EmptyReason::ListPending
                } else {
                    choices
                        .empty_reason
                        .clone()
                        .unwrap_or(EmptyReason::NoLoginFits)
                };
                let lists = list(ModelList::read(choices, false));
                let (shown, foot) = shop_with(&lists, &ready, &fresh, routing);
                let expected = empty_models::notice("OpenCode 2", reason.clone(), None);
                assert_eq!(shown[0].words, expected.words, "{routing:?}, {reason:?}");
                assert_eq!(shown[1].words, expected.in_full());
                let act = match reason {
                    EmptyReason::KeysWithheld(groups) => Some(Act::Allow(groups)),
                    EmptyReason::ListPending => Some(Act::Open(empty_models::Open::SignIns)),
                    _ => open.map(Act::Open),
                };
                assert_eq!(shown[0].act.as_ref().map(|(_, act)| act), act.as_ref());
                assert_eq!(shown[1].act, None);
                assert_eq!(
                    foot.as_deref(),
                    Some(if starting {
                        "OpenCode 2 is still starting."
                    } else {
                        "No model for Till yet."
                    })
                );
            }
        }
    }
}

#[test]
fn an_empty_list_is_read_again_soon_at_first() {
    use std::time::Duration;
    let mut at = Duration::ZERO;
    let mut reads = 1;
    let mut waits = Vec::new();
    while at < Duration::from_secs(240) {
        let wait = no_model::look_again(reads, at);
        waits.push(wait.as_secs());
        at += wait;
        reads += 1;
    }
    let mut expected = vec![5];
    expected.extend([10; 12]);
    expected.extend([15; 8]);
    assert_eq!(waits, expected);
}

#[test]
fn a_program_that_became_ready_is_told_once() {
    let mut unready = BTreeSet::new();
    let ready = Programs::shown(rows("status-opencode-ready"));
    assert!(
        became_ready(&mut unready, &ready).is_empty(),
        "it was ready"
    );
    for state in [
        "status-opencode-missing",
        "status-opencode-installing",
        "status-opencode-failed",
    ] {
        let programs = Programs::shown(rows(state));
        assert!(became_ready(&mut unready, &programs).is_empty());
        // A look that failed tells nothing.
        assert!(became_ready(&mut unready, &Programs::default()).is_empty());
        assert_eq!(became_ready(&mut unready, &ready), ["opencode2"]);
        assert!(became_ready(&mut unready, &ready).is_empty(), "once");
    }
    let mut unknown = rows("status-opencode-ready");
    unknown
        .iter_mut()
        .for_each(|row| row.state = State::Unknown);
    assert!(became_ready(&mut unready, &Programs::shown(unknown)).is_empty());
}

#[test]
fn a_workspace_named_on_one_page_is_there_on_the_next_ones() {
    let (scan, known) = (walk_scan(), nothing_known());
    let groups = chats::groups(&scan, &known);
    let mut setup = pages(&groups, &scan);
    let shown = |setup: &Setup, at: usize| {
        setup::workspace_words(setup, &setup.projects[at], &groups[at], &known)
    };
    let menu = |setup: &Setup, at: usize| {
        setup::workspace_menu(setup, at, &known)
            .into_iter()
            .map(|(_, name, says)| (name, says))
            .collect::<Vec<_>>()
    };
    let home = || vec![("Home".to_owned(), "new".to_owned())];

    assert!(setup.make_workspace(0));
    let first = setup.named_here(0).cloned().unwrap();
    assert!(setup.name_workspace(&first, " Home ".into()));
    assert!(menu(&setup, 0).is_empty(), "only pages after it list it");
    assert_eq!(menu(&setup, 1), home());

    // Each page starts with the one before it has.
    for at in [1, 2] {
        setup.start_with_the_last(at, &groups);
        assert_eq!(shown(&setup, at).as_deref(), Some("Home"));
        assert_eq!(setup.named_here(at), None, "it is named on its own page");
    }
    assert!(setup.name_workspace(&first, "House".into()));
    assert!((0..3).all(|at| shown(&setup, at).as_deref() == Some("House")));

    // The same name typed again is the same one, listed once, as first spelt.
    assert!(setup.make_workspace(1));
    let second = setup.named_here(1).cloned().unwrap();
    setup.name_workspace(&second, "hOUSE ".into());
    assert_eq!(menu(&setup, 2), [("House".to_owned(), "new".to_owned())]);
    assert_eq!(
        setup.new_workspaces(&groups),
        (vec!["House".to_owned()], true)
    );
    // Another name is another one, and leaves the others alone.
    setup.name_workspace(&second, "Studio".into());
    assert_eq!(shown(&setup, 2).as_deref(), Some("House"));
    assert_eq!(
        review::about(&setup, &groups),
        "Import makes 4 Fonsos in 3 projects, in 2 new workspaces."
    );
    assert_eq!(menu(&setup, 2).len(), 2);

    // Its page leaves it while the last one still has it: that one names it
    // from now on, and a new one on the first page is another.
    assert!(setup.pick_workspace(0, Workspace::New(second.clone())));
    let kept = setup.named_here(2).cloned().unwrap();
    assert_eq!(setup.typed(&kept), "House");
    assert!(setup.pick_workspace(0, Workspace::Unpicked));
    assert!(setup.make_workspace(0));
    let fresh = setup.named_here(0).cloned().unwrap();
    setup.name_workspace(&fresh, "Attic".into());
    assert_eq!(shown(&setup, 2).as_deref(), Some("House"));

    // What a page has picked stays when it is passed again.
    setup.start_with_the_last(2, &groups);
    assert_eq!(shown(&setup, 2).as_deref(), Some("House"));
}

#[test]
fn the_next_page_starts_with_an_existing_workspace_too() {
    let (scan, mut known) = (walk_scan(), nothing_known());
    known.workspaces = vec![KnownWorkspace {
        id: "wk-acme".into(),
        name: "Acme".into(),
        projects: 1,
    }];
    let groups = chats::groups(&scan, &known);
    let mut setup = pages(&groups, &scan);
    setup.start_with_the_last(1, &groups);
    assert_eq!(setup.projects[1].workspace, Workspace::Unpicked);
    let acme = Workspace::Existing("wk-acme".into());
    setup.pick_workspace(0, acme.clone());
    setup.start_with_the_last(1, &groups);
    assert_eq!(setup.projects[1].workspace, acme);
    assert_eq!(
        review::about(&setup, &groups),
        "Import makes 4 Fonsos in 3 projects, and brings each project’s knowledge."
    );
}

pub(super) fn registry() -> Registry {
    serde_json::from_value(json!({"workspaces": [], "projects": []})).unwrap()
}

/// Sends the registry's changes of `launch` with what `answer` says of each
/// project, until one stops.
fn send(
    launch: &mut Launch,
    answer: impl Fn(&str) -> Result<(), CallError>,
) -> Result<(), Refusal> {
    register(launch, |op, params| {
        answer(params["projectId"].as_str().unwrap()).map(|()| one_reply(op, params))
    })
}

/// What the registry answers to one project's own change.
pub(super) fn one_reply(op: Op, params: &Value) -> Value {
    match op {
        Op::ProjectRegister => json!({
            "projectId": params["projectId"], "name": params["name"],
            "roots": params["roots"], "folderApprovals": null,
            "generation": 2, "noop": false,
        }),
        _ => json!({
            "projectId": params["projectId"],
            "workspaceId": params["workspaceId"],
            "generation": 3, "noop": false,
        }),
    }
}

/// Sends the registry's changes of `launch` with the results `answer` gives.
pub(super) fn register(
    launch: &mut Launch,
    answer: impl Fn(Op, &Value) -> Result<Value, CallError>,
) -> Result<(), Refusal> {
    use std::task::{Context, Poll, Waker};
    let mut sent = std::pin::pin!(launch.register(|request| {
        let body: Value = serde_json::from_slice(&request.body()).unwrap();
        let reply = answer(request.op(), &body["params"])
            .map(|reply| json!({"result": reply}).to_string().into_bytes());
        std::future::ready(reply.map_err(CheckedCall))
    }));
    match sent.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(sent) => sent,
        Poll::Pending => unreachable!(),
    }
}

pub(super) fn refused(code: &str, detail: Value) -> CallError {
    CallError::Module(
        serde_json::from_value(json!({
            "code": code, "message": "not worded for people", "detail": detail,
        }))
        .unwrap(),
    )
}

/// The three projects, all in the new workspace Home.
pub(super) fn in_home(groups: &[chats::Group], scan: &Scan) -> Setup {
    let mut setup = pages(groups, scan);
    name_new(&mut setup, 0, "Home");
    setup.start_with_the_last(1, groups);
    setup.start_with_the_last(2, groups);
    setup
}

fn review_of(setup: &Setup, groups: &[chats::Group], before: Option<&Launch>) -> Launch {
    let mut n = 0;
    Launch::from_review(
        setup,
        groups,
        &registry(),
        &models(),
        || {
            n += 1;
            format!("k{n}")
        },
        before,
        Served::default(),
    )
    .unwrap()
}

#[test]
fn an_import_that_stops_says_where_and_why_and_goes_on_with_the_rest() {
    let (scan, known) = (walk_scan(), nothing_known());
    let groups = chats::groups(&scan, &known);
    let setup = in_home(&groups, &scan);
    assert_eq!(
        review::about(&setup, &groups),
        "Import makes 4 Fonsos in 3 projects, in the new workspace Home."
    );
    let cards = review::cards(&setup, &groups, &known, &models(), &Default::default());
    assert!(
        cards
            .iter()
            .all(|card| card.sub == "Home workspace \u{b7} new project"),
        "{cards:?}"
    );
    let mut launch = review_of(&setup, &groups, None);
    // Only the first press can add the workspace, and only once.
    assert_eq!(
        launch.operation().choice.matches("workspaceName").count(),
        1
    );
    let refusal = send(&mut launch, |project| {
        if project.starts_with("pj-shop-") {
            Err(refused("operator_declined", Value::Null))
        } else {
            Ok(())
        }
    })
    .unwrap_err();
    let says = |refusal: &Refusal, launch: &Launch| {
        setup
            .projects
            .iter()
            .map(|project| {
                refusal
                    .on_card_of(project, launch.id_of(&project.key), None)
                    .map(|words| words.into_owned())
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(refusal.words, "You declined “Verify it’s you” for shop.");
    assert_eq!(
        says(&refusal, &launch),
        [
            None,
            None,
            Some(
                "You declined “Verify it’s you” for shop. Press Import again to go on; it asks \
                 only for what’s left."
                    .to_owned()
            )
        ]
    );
    let added = |launch: &Launch| {
        setup
            .projects
            .iter()
            .map(|project| launch.added(&project.key))
            .collect::<Vec<_>>()
    };
    assert_eq!(added(&launch), [true, true, false]);

    // The next press sends the shop and the start, and a second stop keeps
    // what the first said was added.
    let mut again = review_of(&setup, &groups, Some(&launch));
    let methods: Vec<String> = again
        .operation()
        .choice
        .lines()
        .map(|line| {
            let line: Value = serde_json::from_str(line).unwrap();
            line["method"].as_str().unwrap().to_owned()
        })
        .collect();
    assert_eq!(methods, ["register", "import.start"]);
    send(&mut again, |_| {
        Err(refused(
            "operator_presence_unavailable",
            json!({"reason": "timeout"}),
        ))
    })
    .unwrap_err();
    assert_eq!(added(&again), [true, true, false]);
}

#[test]
fn each_stop_has_its_reason_in_the_words_of_the_projects_place() {
    let (scan, known) = (walk_scan(), nothing_known());
    let groups = chats::groups(&scan, &known);
    let setup = in_home(&groups, &scan);
    let stop = |code: &str, detail: Value| {
        let mut launch = review_of(&setup, &groups, None);
        send(&mut launch, |_| Err(refused(code, detail.clone()))).unwrap_err()
    };
    let go_on = "Press Import again to go on; it asks only for what’s left.";
    for (code, detail, foot, card, cannot_ask) in [
        (
            "operator_presence_unavailable",
            json!({"reason": "timeout"}),
            "“Verify it’s you” for old-notes wasn’t answered in time.",
            format!("“Verify it’s you” for old-notes wasn’t answered in time. {go_on}"),
            false,
        ),
        (
            "operator_presence_unavailable",
            json!({"reason": "declined"}),
            "You declined “Verify it’s you” for old-notes.",
            format!("You declined “Verify it’s you” for old-notes. {go_on}"),
            false,
        ),
        (
            "operator_presence_unavailable",
            json!({"reason": "no_presence"}),
            "old-notes wasn’t added.",
            "old-notes wasn’t added. This computer can’t ask you to verify it’s you, so nothing was \
             changed."
                .to_owned(),
            true,
        ),
        (
            "operator_presence_unavailable",
            json!({"reason": "queue_full"}),
            "old-notes wasn’t added.",
            "old-notes wasn’t added. Verify it’s you is already open for something else. Answer it, then try again."
                .to_owned(),
            false,
        ),
        (
            "root_not_found",
            Value::Null,
            "The folder of old-notes isn’t there any more.",
            "old-notes wasn’t added.".to_owned(),
            false,
        ),
        (
            "project_id_occupied",
            Value::Null,
            "old-notes wasn’t added.",
            "old-notes wasn’t added. Another project already has this name. Use it, or choose \
             another name."
                .to_owned(),
            false,
        ),
        (
            "root_conflict",
            json!({"project_id": "pj-other"}),
            "old-notes wasn’t added. This folder already belongs to another project.",
            "old-notes wasn’t added. This folder already belongs to another project.".to_owned(),
            false,
        ),
    ] {
        let refusal = stop(code, detail);
        assert_eq!(refusal.words, foot, "{code}");
        assert_eq!(refusal.cards[0].words, card, "{code}");
        assert_eq!(refusal.cannot_ask, cannot_ask, "{code}");
        assert!(refusal.cards[0].project.starts_with("pj-old-notes-"));
    }

    // No answer: the same bytes go again under the same key.
    let launch = review_of(&setup, &groups, None);
    let names = launch.projects.clone();
    let write = &launch.writes()[0];
    let lost = CheckedStop::from(crate::wire::projects::Failure::Unanswered);
    let refusal = Refusal::of_write(write, &lost, &names);
    assert_eq!(refusal.words, "No answer came about adding old-notes.");
    assert_eq!(
        refusal.cards[0].words,
        format!("No answer came about adding old-notes. {go_on}")
    );

    // The project is added and its workspace isn't.
    let mut launch = review_of(&setup, &groups, None);
    let asked = std::cell::Cell::new(0);
    let refusal = send(&mut launch, |_| {
        asked.set(asked.get() + 1);
        if asked.get() == 1 {
            Ok(())
        } else {
            Err(refused("workspace_conflict", Value::Null))
        }
    })
    .unwrap_err();
    assert_eq!(
        refusal.words,
        "old-notes was added, but the workspace Home wasn’t made."
    );
    assert!(!launch.added(&setup.projects[0].key));
    assert!(!launch.registers(&setup.projects[0].key), "it asks no more");
}
