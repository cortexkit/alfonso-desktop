//! A form on a computer that opens sessions without a project, and on one
//! that doesn't.

use super::super::chat::shown as chat_shown;
use super::*;
use crate::rail::quick_form::{
    ANY_FOLDER, CHOOSE_PROJECT, FOLDER_AGAIN, FOLDER_NOTE, NO_PROJECT, OWN_FOLDER,
    OWN_FOLDER_WORDS, PICKED_FOLDER, needs_project_words,
};
use crate::source::quick_sessions::recorders::{personas_reply, row_of};
use alfonso_core::wire::quick_sessions::described;

/// Has `script`'s computer say that it opens sessions without a project.
fn offers(script: &Script) {
    let mut personas = personas_reply();
    described::offers_without_project(&mut personas["result"]);
    script.always("session.personas", personas);
}

/// A form on Studio, which opens sessions without a project, with its lists
/// read.
fn on_studio() -> Desk {
    let desk = unplaced();
    offers(&desk.a.script);
    desk.on_studio()
}

fn says_no_project(desk: &Desk) -> bool {
    desk.says(PROJECT) == Some(format!("Project, {NO_PROJECT}"))
}

/// The open list's rows, in order.
fn listed(rt: &Runtime<App>) -> Vec<String> {
    let mut rows: Vec<ElementInfo> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("picker-row-"))
        })
        .collect();
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    rows.into_iter().filter_map(|row| row.label).collect()
}

#[test]
fn a_new_form_starts_without_a_project_and_sends_neither_key() {
    let mut desk = on_studio();
    assert!(says_no_project(&desk));
    assert!(desk.says(FOLDER).is_none(), "a project's folder");
    // Studio doesn't share its folders, and the system's picker would show
    // this computer's.
    assert!(drawn_text(&desk.rig.rt, OWN_FOLDER_WORDS));
    assert!(desk.says(ANY_FOLDER).is_none());
    let id = desk.id;
    desk.rig.rt.update(move |s, _| {
        assert!(!forms::folder_picked(s, id, Ok(Some("/Elsewhere".into()))));
    });
    desk.types("Hello");
    let mut made = row_of("open-chat", A, STUDIO, "qs_own");
    described::without_project(&mut made);
    made["open_request_key"] = json!("open-own");
    desk.next_ids(&["open-own", "message-own"]);
    desk.a
        .script
        .queue_made("session.open", json!({"result": {"session": made}}));
    desk.send();
    desk.rig.until("the session listed", |rig| {
        rig.host().engine().row(&row_key_of(A, "qs_own")).is_some()
    });
    desk.rig.settle();
    let sent = desk.sent();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].get("project_id").is_none());
    assert!(sent[0].get("folder").is_none());
    assert!(chat_shown(&desk.rig).is_some(), "its chat opened");
    assert!(
        !drawn_text(&desk.rig.rt, described::OWN_FOLDER),
        "the path of its own folder is drawn"
    );
}

#[test]
fn the_list_begins_with_no_project_and_the_folder_comes_with_a_project() {
    let mut desk = on_studio();
    desk.until_on(PROJECT);
    desk.clicks(PROJECT);
    settle(&mut desk.rig.rt, 2);
    assert_eq!(
        listed(&desk.rig.rt),
        [NO_PROJECT, TWO_ROOTS, ONE_ROOT, NO_ROOT]
    );
    press(&mut desk.rig.rt, Key::Escape);
    desk.choose(PROJECT, ONE_ROOT);
    assert_eq!(desk.says(FOLDER), Some(format!("Folder, {FIRST_FOLDER}")));
    desk.choose(PROJECT, NO_PROJECT);
    assert!(says_no_project(&desk));
    assert!(desk.says(FOLDER).is_none());
}

#[test]
fn a_computer_that_says_nothing_of_it_has_the_form_as_before() {
    let mut desk = unplaced().on_studio();
    assert_eq!(
        desk.says(PROJECT),
        Some(format!("Project, {CHOOSE_PROJECT}"))
    );
    assert!(desk.says(FOLDER).is_some());
    desk.clicks(PROJECT);
    settle(&mut desk.rig.rt, 2);
    assert_eq!(listed(&desk.rig.rt), [TWO_ROOTS, ONE_ROOT, NO_ROOT]);
    press(&mut desk.rig.rt, Key::Escape);
    assert_eq!(desk.words_in(FOLDER_NOTE), [needs_project_words(STUDIO)]);
}

/// Between two computers that both open sessions without a project, one the
/// person picked stays where the other has it, and no project is chosen
/// where it hasn't.
#[test]
fn a_picked_project_goes_along_to_a_computer_that_has_it() {
    for (has, says) in [(true, ONE_ROOT), (false, NO_PROJECT)] {
        let mut desk = unplaced();
        let b = desk.rig.pair("fb", B);
        serve(&b.script);
        offers(&b.script);
        if !has {
            b.script.always(
                PROJECTS,
                projects_reply(&[("proj_other", "Other", None, &[("/Other", true)])]),
            );
        }
        desk.rig.ready_paired(B, &b);
        offers(&desk.a.script);
        let mut desk = desk.on_studio();
        desk.choose(PROJECT, ONE_ROOT);
        desk.types("Hello");
        desk.choose(COMPUTER, WORKSHOP);
        desk.until_on(PROJECT);
        desk.rig.settle();
        assert_eq!(desk.says(PROJECT), Some(format!("Project, {says}")));
        assert_eq!(desk.box_words(), "Hello");
    }
}

/// A project's own page is what "from a project" means. A Fonso's page is
/// not: its project is chosen only where a project is needed.
#[test]
fn a_form_opened_from_a_projects_page_has_that_project() {
    for (page, offered, says) in [
        (true, true, ONE_ROOT),
        (false, true, NO_PROJECT),
        (false, false, TWO_ROOTS),
    ] {
        let mut rig = connected((1280., 800.));
        rig.rt.update(|s, _| name_computers(s));
        let script = rig.service().script.clone();
        serve(&script);
        if offered {
            offers(&script);
        }
        script.always(
            "catalog.list",
            crate::source::quick_sessions::recorders::routing_catalog(),
        );
        rig.ready_here();
        rig.rt.update(move |s, tx| {
            let agent = s.current_agent(FIRST).expect("the page's Fonso").to_owned();
            let mut held = alfonso_core::model::Model::sample(s.model.now)
                .agents
                .into_iter()
                .find(|held| held.id == agent)
                .expect("the sample has the page's Fonso");
            held.project_id = Some("proj_two_roots".into());
            s.model.agents.push(held);
            if page {
                let listing = serde_json::to_vec(&projects()).unwrap();
                s.data.projects.registry =
                    Some(alfonso_core::wire::projects::listing(&listing).unwrap());
                s.show_view_keyed(alfonso_core::panes::projects::TITLE);
                crate::panes::projects::show_project_page(s, "proj_example", tx);
            }
            crate::rail::quick_area::start(s, tx);
        });
        let id = shown(&rig).expect("a form");
        let mut desk = Desk {
            rig,
            a: Recorder::new(),
            id,
        };
        desk.until_read();
        assert_eq!(
            desk.says(PROJECT),
            Some(format!("Project, {says}")),
            "page {page}, offered {offered}"
        );
    }
}

/// A form on this computer, which opens sessions without a project.
fn here() -> Desk {
    let mut rig = connected((1280., 800.));
    rig.rt.update(|s, _| name_computers(s));
    let script = rig.service().script.clone();
    serve(&script);
    offers(&script);
    script.always(
        "catalog.list",
        crate::source::quick_sessions::recorders::routing_catalog(),
    );
    rig.ready_here();
    rig.rt.update(crate::rail::quick_area::start);
    let id = shown(&rig).expect("a form");
    let mut desk = Desk {
        rig,
        a: Recorder::new(),
        id,
    };
    desk.until_read();
    assert!(says_no_project(&desk));
    desk
}

/// The system's picker answers with [`described::PICKED_FOLDER`].
fn pick(desk: &mut Desk) {
    let id = desk.id;
    desk.rig.rt.update(move |s, _| {
        assert!(forms::folder_picked(
            s,
            id,
            Ok(Some(described::PICKED_FOLDER.into()))
        ));
    });
    settle(&mut desk.rig.rt, 2);
}

/// The opens this computer was asked for, by their params.
fn opens_here(desk: &Desk) -> Vec<Value> {
    desk.rig
        .service()
        .received()
        .into_iter()
        .filter(|request| request.op == "session.open")
        .map(|request| request.body["params"].clone())
        .collect()
}

#[test]
fn any_folder_of_this_computer_can_be_picked_and_given_back() {
    let mut desk = here();
    assert!(desk.says(ANY_FOLDER).is_some());
    let id = desk.id;
    // A cancelled picker changes nothing.
    desk.rig
        .rt
        .update(move |s, _| assert!(!forms::folder_picked(s, id, Ok(None))));
    assert!(drawn_text(&desk.rig.rt, OWN_FOLDER_WORDS));
    pick(&mut desk);
    assert_eq!(
        desk.says(PICKED_FOLDER),
        Some(format!("Folder, {}", described::PICKED_FOLDER))
    );
    assert!(desk.says(ANY_FOLDER).is_none());
    desk.clicks(OWN_FOLDER);
    settle(&mut desk.rig.rt, 2);
    assert!(desk.says(PICKED_FOLDER).is_none());
    assert_eq!(desk.form().picks().folder, None);
    assert!(says_no_project(&desk));

    // With a project the folder is one of the project's.
    pick(&mut desk);
    desk.choose(PROJECT, ONE_ROOT);
    assert_eq!(desk.says(FOLDER), Some(format!("Folder, {FIRST_FOLDER}")));
    desk.rig.rt.update(move |s, _| {
        assert!(!forms::folder_picked(s, id, Ok(Some("/Late".into()))));
    });
}

/// Each refusal of the folder stands under it, in the computer's own
/// sentence. Where the folder didn't answer, its button sends the very same
/// request again; after the others the person picks another folder, which
/// makes a new one.
#[test]
fn a_refused_folder_says_so_and_offers_the_way_on() {
    for (code, words) in described::FOLDER_REFUSALS {
        let mut desk = here();
        pick(&mut desk);
        desk.types("Hello");
        desk.rig
            .service()
            .script
            .queue_refused("session.open", json!({"code": code, "message": words}));
        desk.send();
        desk.until_says(words);
        desk.rig.settle();
        assert_eq!(
            desk.words_in(FOLDER_NOTE).first().map(String::as_str),
            Some(words)
        );
        assert!(
            element(&desk.rig.rt, NOTICE).is_none(),
            "{code}: said twice"
        );
        assert_eq!(
            desk.says(PICKED_FOLDER),
            Some(format!("Folder, {}", described::PICKED_FOLDER)),
            "{code}"
        );
        assert_eq!(desk.box_words(), "Hello", "{code}");
        let again = code == "folder_unavailable";
        assert_eq!(desk.sends(), again, "{code}");
        if again {
            desk.rig.rt.frame(1.);
            settle_gate(&mut desk.rig.rt);
            desk.clicks(FOLDER_AGAIN);
        } else {
            let id = desk.id;
            desk.rig.rt.update(move |s, _| {
                assert!(forms::folder_picked(s, id, Ok(Some("/Other".into()))));
            });
            settle(&mut desk.rig.rt, 2);
            assert!(element(&desk.rig.rt, FOLDER_NOTE).is_none(), "{code}");
            desk.send();
        }
        desk.rig.until("the second open", |rig| {
            rig.service()
                .received()
                .iter()
                .filter(|request| request.op == "session.open")
                .count()
                == 2
        });
        let sent = opens_here(&desk);
        assert!(sent.iter().all(|open| open.get("project_id").is_none()));
        if again {
            assert_eq!(sent[0], sent[1], "another request");
        } else {
            assert_eq!(sent[1]["folder"], "/Other", "{code}");
            assert_ne!(sent[0]["request_key"], sent[1]["request_key"], "{code}");
        }
    }
}
