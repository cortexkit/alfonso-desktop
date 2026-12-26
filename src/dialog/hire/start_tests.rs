//! The Starts in row driven through a window: Change… and the keys that
//! choose a folder, a folder list that changes under an open form, Change
//! first on a proposal's folder, and the `start_folder` each press sends,
//! exactly once, under the operation the gate let through.

use alfonso_core::panes::hire::{self as rules, Folders, Head, Place};
use alfonso_core::wire::Op;
use rune::{KeyEvent, Runtime};
use serde_json::{Value, json};

use super::tests::{form_ready, press, proposal, sent, until, until_drawn, window, window_sized};
use super::*;
use crate::screen_tests::{rect_of, settle};

const PURPOSE: &str = "Triage new GitHub issues for this project.";
const THREE: [&str; 3] = ["/work/phrasebook", "/work/website", "/work/docs"];

/// Gives the window's registry project-reef with `roots`, each approved, in
/// this order, as Entorhinal lists a project.
pub(super) fn list_reef(rt: &mut Runtime<App>, roots: &[&str]) {
    let records: Vec<Value> = roots
        .iter()
        .map(|root| json!({"root": root, "approval": {"state": "approved"}}))
        .collect();
    let row = json!({"projectId": "project-reef", "name": "reef", "roots": roots,
        "rootRecords": records});
    rt.update(move |s, _| {
        let row: alfonso_core::wire::projects::Project =
            serde_json::from_value(row).expect("a registry row");
        let list = s
            .data
            .projects
            .registry
            .get_or_insert_with(Default::default);
        let projects = list.projects.get_or_insert_with(Vec::new);
        projects.retain(|project| project.id() != Some("project-reef"));
        projects.push(row);
    });
    settle(rt, 3);
}

/// Opens the form for a hire into project-reef under its head, as "Hire an
/// Alfonso…" on its page does, keyed `key`, and types what it is in charge
/// of.
fn open_reef(rt: &mut Runtime<App>, key: fn() -> String) {
    rt.update(move |s, tx| {
        let mut place = project_place(s, "project-reef").expect("the listed project");
        place.head = Some(Head {
            id: "agent_00000002".into(),
            name: "head".into(),
        });
        place.placement = alfonso_core::wire::hire::Placement::Hire {
            project: "project-reef".into(),
        };
        let mut opened = Opened::new(s, place, 0, None);
        opened.key = key;
        opened.name = TextEdit::new("hiree");
        opened.purpose = TextEdit::new(PURPOSE);
        show(s, opened, tx);
    });
    settle(rt, 4);
    until(rt, "the form's personas and models are read", form_ready);
}

fn key(rt: &mut Runtime<App>, key: rune::Key) {
    rt.key(KeyEvent::from(key));
    settle(rt, 3);
}

/// Cmd+Return, or Ctrl+Return off macOS: Hire from anywhere in the form.
fn hire_chord(rt: &mut Runtime<App>) {
    rt.key(KeyEvent {
        key: rune::Key::Enter,
        mods: rune::Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            ..rune::Mods::default()
        },
    });
    settle(rt, 3);
}

fn shown(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn hire_enabled(rt: &Runtime<App>) -> bool {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(HIRE))
        .is_some_and(|e| e.focusable)
}

/// The folder row that holds the keyboard, by its key.
fn focused_folder(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting && e.role == "radio")
        .and_then(|e| e.key)
}

fn form_open(s: &App) -> bool {
    opened(s, crate::state::FIRST).is_some_and(|opened| matches!(opened.page, Page::Form))
}

fn choosing(s: &App) -> bool {
    opened(s, crate::state::FIRST).is_some_and(|opened| opened.form.choosing_folder().is_some())
}

/// The `start_folder` of each operation the gate let through, in order.
fn authorized_folders() -> Vec<Option<String>> {
    crate::gate::take_authorized()
        .into_iter()
        .map(|operation| {
            let body: Value = serde_json::from_str(&operation.choice).expect("a request body");
            body["params"]["start_folder"].as_str().map(str::to_owned)
        })
        .collect()
}

/// An ordinary hire names the first folder it shows, even the first. Change…
/// opens the folders in the row with the keyboard on the one chosen; the
/// arrows move, Esc closes with nothing changed, Return chooses, and Hire
/// waits while they are open, by its button or its keys. Nothing is sent
/// before the press.
#[test]
fn change_opens_the_folders_and_the_keys_choose_the_one_hire_names() {
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    list_reef(&mut rt, &THREE);
    open_reef(&mut rt, || "hiree".into());
    assert!(shown(&rt, "/work/phrasebook"));
    assert!(shown(
        &rt,
        "Choose which of the project\u{2019}s three folders the chat starts in."
    ));
    assert!(hire_enabled(&rt));

    press(&mut rt, START_CHANGE);
    assert!(choosing(&rt.state));
    until_drawn(
        &mut rt,
        "the folders, the chosen one holding the keyboard",
        |rt| focused_folder(rt).as_deref() == Some("hire-start-0"),
    );
    assert!(shown(&rt, rules::start::DEFAULT));
    assert!(!hire_enabled(&rt), "Hire waits while the folders are open");
    hire_chord(&mut rt);
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());

    key(&mut rt, rune::Key::Down);
    assert_eq!(focused_folder(&rt).as_deref(), Some("hire-start-1"));
    key(&mut rt, rune::Key::Escape);
    assert!(!choosing(&rt.state));
    assert!(form_open(&rt.state), "Esc closed only the folders");
    assert!(shown(&rt, "/work/phrasebook"), "Esc changed nothing");

    press(&mut rt, START_CHANGE);
    until_drawn(&mut rt, "the folders again", |rt| {
        focused_folder(rt).is_some()
    });
    key(&mut rt, rune::Key::Down);
    key(&mut rt, rune::Key::Down);
    key(&mut rt, rune::Key::Down);
    assert_eq!(focused_folder(&rt).as_deref(), Some("hire-start-2"));
    key(&mut rt, rune::Key::Up);
    key(&mut rt, rune::Key::Enter);
    assert!(!choosing(&rt.state));
    assert!(shown(&rt, "/work/website"));
    assert!(
        sent(&calls, Op::CoreAgentHire).is_empty(),
        "choosing sends nothing"
    );

    crate::gate::take_authorized();
    hire_chord(&mut rt);
    let hires = sent(&calls, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    assert_eq!(hires[0]["start_folder"], "/work/website");
    assert_eq!(authorized_folders(), [Some("/work/website".to_owned())]);
    for _ in 0..40 {
        rt.frame(0.05);
    }
    assert_eq!(sent(&calls, Op::CoreAgentHire).len(), 1);
}

/// The first folder goes by its path too, which a list in another order
/// keeps; a folder that leaves the list stays in sight with Hire held back,
/// even with one folder left, until the person chooses again.
#[test]
fn a_list_that_changes_under_the_form_never_moves_the_choice() {
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    list_reef(&mut rt, &["/work/a", "/work/b"]);
    open_reef(&mut rt, || "hiree".into());
    list_reef(&mut rt, &["/work/b", "/work/a"]);
    until(&mut rt, "the form reads the list in its new order", |s| {
        opened(s, crate::state::FIRST).is_some_and(|opened| {
            opened
                .form
                .folder_choices()
                .first()
                .map(|choice| choice.path)
                == Some("/work/b")
        })
    });
    assert!(shown(&rt, "/work/a"), "the choice stays where it was");

    list_reef(&mut rt, &["/work/b"]);
    until_drawn(&mut rt, "the folder that left, and why Hire waits", |rt| {
        shown(rt, "/work/a") && shown(rt, rules::start::GONE)
    });
    assert!(!hire_enabled(&rt));
    hire_chord(&mut rt);
    assert!(
        sent(&calls, Op::CoreAgentHire).is_empty(),
        "nothing in its place"
    );

    press(&mut rt, START_CHANGE);
    until_drawn(&mut rt, "the one folder left to choose", |rt| {
        focused_folder(rt).as_deref() == Some("hire-start-0")
    });
    key(&mut rt, rune::Key::Enter);
    assert!(hire_enabled(&rt));
    press(&mut rt, HIRE);
    let hires = sent(&calls, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    assert_eq!(hires[0]["start_folder"], "/work/b");
}

/// A refused hire brings the form back; another folder chosen there goes
/// under a new key and a new press, and the gate let through each press's
/// own folder, never the earlier one. Try again on a failed step sends the
/// same folder again, byte for byte.
#[test]
fn each_folder_goes_under_its_own_press_and_try_again_keeps_it() {
    fn counted() -> String {
        thread_local!(static N: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });
        N.with(|n| {
            n.set(n.get() + 1);
            format!("key-{}", n.get())
        })
    }
    let (mut rt, calls) = window(&["hire-folder-not-approved", "hire-first-note-failed"]);
    list_reef(&mut rt, &THREE);
    open_reef(&mut rt, counted);
    crate::gate::take_authorized();
    press(&mut rt, HIRE);
    until(&mut rt, "the form is back with the refusal", |s| {
        form_open(s) && opened(s, crate::state::FIRST).is_some_and(|o| o.form.refused().is_some())
    });
    press(&mut rt, START_CHANGE);
    until_drawn(&mut rt, "the folders", |rt| focused_folder(rt).is_some());
    key(&mut rt, rune::Key::Down);
    key(&mut rt, rune::Key::Enter);
    assert_eq!(
        opened(&rt.state, crate::state::FIRST).and_then(|o| o.form.refused()),
        None,
        "a new folder clears the refusal about the old one"
    );
    // A second, separate press, not the second click of a double click.
    for _ in 0..20 {
        rt.frame(0.05);
    }
    press(&mut rt, HIRE);
    until(&mut rt, "the note's step failed", |s| {
        matches!(
            opened(s, crate::state::FIRST).map(|opened| &opened.page),
            Some(Page::Making(making)) if making.can_retry()
        )
    });
    press(&mut rt, RETRY);
    let hires = sent(&calls, Op::CoreAgentHire);
    let folders: Vec<_> = hires.iter().map(|hire| &hire["start_folder"]).collect();
    assert_eq!(
        folders,
        ["/work/phrasebook", "/work/website", "/work/website"]
    );
    assert_ne!(hires[0]["request_key"], hires[1]["request_key"]);
    assert_eq!(hires[1], hires[2], "Try again sends the very request");
    assert_eq!(
        authorized_folders(),
        [
            Some("/work/phrasebook".to_owned()),
            Some("/work/website".to_owned()),
            Some("/work/website".to_owned())
        ]
    );
}

/// A project with one folder needs no list; a project made with no folder
/// starts in a private one and names none; a project whose folders the
/// registry doesn't give, or hasn't given yet, holds Hire back and is
/// never taken for one with no folder.
#[test]
fn one_folder_no_folder_and_folders_not_read() {
    let (mut rt, calls) = window(&["hire-supervised-resumed", "hire-rootless-project-head"]);
    list_reef(&mut rt, &["/work/hire-app/project"]);
    open_reef(&mut rt, || "hiree".into());
    assert!(shown(&rt, "The project\u{2019}s only folder."));
    assert!(rect_of(&rt, START_CHANGE).is_none());
    press(&mut rt, HIRE);
    assert_eq!(
        sent(&calls, Op::CoreAgentHire),
        [super::tests::sent_with_shown_avatar(
            &rt,
            "hire-supervised-resumed"
        )]
    );

    let (mut rt, calls) = window(&["hire-rootless-project-head"]);
    rt.update(|s, tx| {
        let place = Place::project("project-cove", "cove", None, Folders::Private);
        let mut opened = Opened::new(s, place, 0, None);
        opened.key = || "rootless-head".into();
        opened.name = TextEdit::new("rootless-head");
        opened.purpose = TextEdit::new(PURPOSE);
        show(s, opened, tx);
    });
    until(&mut rt, "the form is read", form_ready);
    settle(&mut rt, 3);
    assert!(shown(&rt, "A private folder"));
    assert!(shown(&rt, "This project has no folders."));
    press(&mut rt, HIRE);
    assert_eq!(
        sent(&calls, Op::CoreAgentHire),
        [super::tests::sent_with_shown_avatar(
            &rt,
            "hire-rootless-project-head"
        )]
    );

    for (folders, words) in [
        (Folders::Reading, rules::start::READING),
        (Folders::Unread, rules::start::UNREAD),
        (Folders::Listed(Vec::new()), rules::start::NONE_HERE),
    ] {
        let (mut rt, calls) = window(&["hire-supervised-resumed"]);
        rt.update(move |s, tx| {
            // No registry yet, so nothing tells the form more than it holds.
            s.data.projects.registry = None;
            s.data.projects.failed = false;
            let place = Place::project("project-atlas", "atlas", None, folders);
            let mut opened = Opened::new(s, place, 0, None);
            opened.purpose = TextEdit::new(PURPOSE);
            show(s, opened, tx);
        });
        until(&mut rt, "the form is read", form_ready);
        settle(&mut rt, 3);
        assert!(shown(&rt, words), "{words}");
        assert!(!shown(&rt, "A private folder"), "{words}");
        assert!(!hire_enabled(&rt), "{words}");
        hire_chord(&mut rt);
        assert!(sent(&calls, Op::CoreAgentHire).is_empty(), "{words}");
    }
}

/// A form opened before the registry answered reads its folders once it
/// does, and starts on the first. One that opened after a read failed, and
/// says so, goes on asking and takes them the same way.
#[test]
fn a_form_waiting_on_the_registry_takes_its_folders_when_they_come() {
    for (failed, folders) in [(false, Folders::Reading), (true, Folders::Unread)] {
        let (mut rt, calls) = window(&["hire-supervised-resumed"]);
        rt.update(move |s, tx| {
            s.data.projects.registry = None;
            s.data.projects.failed = failed;
            let place = Place::project("project-reef", "reef", None, folders);
            let mut opened = Opened::new(s, place, 0, None);
            opened.purpose = TextEdit::new(PURPOSE);
            show(s, opened, tx);
        });
        until(&mut rt, "the form is read", form_ready);
        assert!(wants_registry(&rt.state), "the form asks for the registry");
        list_reef(&mut rt, &THREE);
        until_drawn(&mut rt, "the first folder", |rt| {
            shown(rt, "/work/phrasebook")
        });
        assert!(!wants_registry(&rt.state));
        press(&mut rt, HIRE);
        assert_eq!(
            sent(&calls, Op::CoreAgentHire)[0]["start_folder"],
            "/work/phrasebook"
        );
    }
}

/// The card shows the folder the proposal froze under In, and Hire on it
/// approves the proposal unchanged; Change first opens the form on that
/// folder, not the project's first, and its hire names it.
#[test]
fn a_proposals_folder_shows_on_its_card_and_change_first_starts_there() {
    let (mut rt, calls) = window(&[]);
    list_reef(&mut rt, &["/work/a", "/work/hire-app/project"]);
    proposal(&mut rt, 0);
    assert!(shown(&rt, rules::STARTS_IN));
    assert!(shown(&rt, "/work/hire-app/project"));
    press(&mut rt, crate::panes::ask_dialog::proposal::HIRE);
    let answers = sent(&calls, Op::CoreAskAnswer);
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].get("start_folder"), None, "approved unchanged");

    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    list_reef(&mut rt, &["/work/a", "/work/hire-app/project"]);
    let id = proposal(&mut rt, 0);
    press(&mut rt, crate::panes::ask_dialog::proposal::CHANGE);
    until(
        &mut rt,
        "the hire form, filled from the proposal",
        form_ready,
    );
    settle(&mut rt, 3);
    assert!(shown(&rt, "/work/hire-app/project"));
    assert!(!shown(&rt, "/work/a"));
    press(&mut rt, HIRE);
    let hires = sent(&calls, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    assert_eq!(hires[0]["start_folder"], "/work/hire-app/project");
    assert_eq!(hires[0]["proposal"], json!(id));

    // A folder the project no longer lists stays in sight, and Hire waits
    // for the person to choose, even with one folder left.
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    list_reef(&mut rt, &["/work/a"]);
    proposal(&mut rt, 0);
    press(&mut rt, crate::panes::ask_dialog::proposal::CHANGE);
    until(
        &mut rt,
        "the hire form, filled from the proposal",
        form_ready,
    );
    settle(&mut rt, 3);
    assert!(shown(&rt, "/work/hire-app/project"));
    assert!(shown(&rt, rules::start::GONE));
    hire_chord(&mut rt);
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());
    press(&mut rt, START_CHANGE);
    until_drawn(&mut rt, "the folder left", |rt| {
        focused_folder(rt).is_some()
    });
    key(&mut rt, rune::Key::Enter);
    press(&mut rt, HIRE);
    assert_eq!(
        sent(&calls, Op::CoreAgentHire)[0]["start_folder"],
        "/work/a"
    );
}

/// Whether the element keyed `key` stands wholly inside the dialog's
/// scrolling body, where the person can see it.
fn in_sight(rt: &Runtime<App>, key: &str) -> bool {
    let body = rect_of(rt, BODY_SCROLL).expect("the dialog's body");
    let row = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is not drawn"));
    row[1] >= body[1] - 0.5 && row[1] + row[3] <= body[1] + body[3] + 0.5
}

/// In a short window the open list runs past the bottom of the dialog; the
/// arrows scroll each row they reach into sight.
#[test]
fn the_arrows_bring_each_folder_into_sight_in_a_short_window() {
    let (mut rt, _) = window_sized((980., 640.), &["hire-supervised-resumed"], &["ok"]);
    let roots: Vec<String> = (1..=8).map(|n| format!("/work/folder-{n}")).collect();
    let roots: Vec<&str> = roots.iter().map(String::as_str).collect();
    list_reef(&mut rt, &roots);
    open_reef(&mut rt, || "hiree".into());
    rt.update(|_, tx| tx.scroll_into_view_in(BODY_SCROLL, START_CHANGE));
    settle(&mut rt, 3);
    press(&mut rt, START_CHANGE);
    until_drawn(
        &mut rt,
        "the folders, the first holding the keyboard",
        |rt| focused_folder(rt).as_deref() == Some("hire-start-0"),
    );
    assert!(
        !in_sight(&rt, &folder_key(7)),
        "the last folder starts out of sight, or this test proves nothing"
    );
    for at in 1..8 {
        key(&mut rt, rune::Key::Down);
        let reached = folder_key(at);
        assert_eq!(focused_folder(&rt), Some(reached.clone()));
        assert!(in_sight(&rt, &reached), "{reached} is out of sight");
    }
    for at in (0..7).rev() {
        key(&mut rt, rune::Key::Up);
        assert!(
            in_sight(&rt, &folder_key(at)),
            "folder {at} is out of sight"
        );
    }
}

/// The folders changing while the list is open close it on the folder
/// chosen; a list that comes back with no folders keeps that folder in
/// sight with why Hire waits, and Hire sends nothing until another one is
/// chosen.
#[test]
fn a_list_that_changes_while_open_closes_and_an_empty_one_keeps_the_choice() {
    let (mut rt, calls) = window(&["hire-supervised-resumed"]);
    list_reef(&mut rt, &THREE);
    open_reef(&mut rt, || "hiree".into());
    press(&mut rt, START_CHANGE);
    until_drawn(&mut rt, "the folders", |rt| focused_folder(rt).is_some());
    key(&mut rt, rune::Key::Down);
    assert_eq!(focused_folder(&rt).as_deref(), Some("hire-start-1"));

    list_reef(&mut rt, &["/work/phrasebook", "/work/docs"]);
    until(&mut rt, "the list closed", |s| !choosing(s));
    until_drawn(&mut rt, "no folder row left", |rt| {
        focused_folder(rt).is_none() && rect_of(rt, "hire-start-folders").is_none()
    });
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(START_CHANGE)),
        "a refresh that closes the focused list must return focus to Change"
    );
    assert!(shown(&rt, "/work/phrasebook"), "the choice stayed");
    assert!(
        !shown(&rt, "/work/docs"),
        "no row chose the folder at its place"
    );

    list_reef(&mut rt, &[]);
    until_drawn(&mut rt, "the folder that left, and why Hire waits", |rt| {
        shown(rt, "/work/phrasebook") && shown(rt, rules::start::GONE)
    });
    assert!(
        rect_of(&rt, START_CHANGE).is_none(),
        "nothing to choose instead"
    );
    assert!(!hire_enabled(&rt));
    hire_chord(&mut rt);
    assert!(sent(&calls, Op::CoreAgentHire).is_empty());

    list_reef(&mut rt, &["/work/website"]);
    until_drawn(&mut rt, "Change… to choose again", |rt| {
        rect_of(rt, START_CHANGE).is_some()
    });
    assert!(!hire_enabled(&rt), "no folder put in its place");
    press(&mut rt, START_CHANGE);
    until_drawn(&mut rt, "the one folder", |rt| {
        focused_folder(rt).as_deref() == Some("hire-start-0")
    });
    key(&mut rt, rune::Key::Enter);
    press(&mut rt, HIRE);
    let hires = sent(&calls, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    assert_eq!(hires[0]["start_folder"], "/work/website");
}
