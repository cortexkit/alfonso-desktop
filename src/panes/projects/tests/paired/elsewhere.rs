use alfonso_core::panes::hire::computers::NEEDED;
use alfonso_core::panes::new_alfonso::{ANOTHER_COMPUTER, Space, Step};

use super::*;
use crate::dialog::{Dialog, hire};
use crate::panes::commands::new_alfonso::{begin, tests::step};

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

fn harbor(peer: &Arc<Recorder>) -> Window {
    place(
        (1440., 900.),
        FLEET,
        &[pairing(SHED, SHED_BOX, "Harbor", peer)],
        |_| {},
    )
}

fn start(w: &mut Window) {
    w.rt.update(|s, tx| begin(s, "", tx));
    w.until("New Fonso at the workspace step", |rt| {
        step(&rt.state) == Some(Step::Workspace)
    });
}

fn project_step(w: &mut Window, name: &str) {
    key(&mut w.rt, Key::Text(name.into()));
    key(&mut w.rt, Key::Enter);
    w.until("the project step", |rt| {
        matches!(step(&rt.state), Some(Step::Project(_)))
    });
}

fn choose_another(w: &mut Window, query: &str) {
    key(&mut w.rt, Key::Text(query.into()));
    // The local Create row matches the typed name as well, and comes first.
    key(&mut w.rt, Key::Down);
    key(&mut w.rt, Key::Enter);
}

fn nothing_written(w: &Window, peer: &Recorder) {
    assert!(writes(peer).is_empty());
    assert!(w.calls.writes().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn new_fonso_elsewhere_needs_a_pickable_computer_for_that_form() {
    let mut alone = place((1440., 900.), FLEET, &[], |_| {});
    start(&mut alone);
    assert!(!drawn(&alone.rt, ANOTHER_COMPUTER));
    project_step(&mut alone, "Studio");
    assert!(!drawn(&alone.rt, ANOTHER_COMPUTER));

    let peer = paired(&shed_listing(), &[ProjectsEnumerate, ProjectRegister]);
    let mut w = harbor(&peer);
    start(&mut w);
    assert!(!drawn(&w.rt, ANOTHER_COMPUTER));
    project_step(&mut w, "Studio");
    w.until("the row for a computer that can add a project", |rt| {
        drawn(rt, ANOTHER_COMPUTER) && drawn(rt, "Make the project on Harbor first")
    });
}

#[test]
fn new_fonso_elsewhere_project_step_keeps_the_workspace_and_project_name() {
    let peer = paired(&shed_listing(), &EVERY);
    let mut w = harbor(&peer);
    start(&mut w);
    project_step(&mut w, "Studio");
    w.until("the Harbor row", |rt| drawn(rt, ANOTHER_COMPUTER));
    crate::gate::take_authorized();
    choose_another(&mut w, "Harbor");
    w.until("the Add project form", |rt| {
        rect_of(rt, "projects-form").is_some()
    });
    let opened = form(&w).unwrap();
    assert!(matches!(&opened.kind, FormKind::Project { workspace, name }
        if workspace == "wk-studio" && name == "Studio"));
    assert_eq!(opened.project_name.text, "Harbor");
    assert_eq!(opened.picked().unwrap().machine, SHED_BOX);
    assert!(w.rt.state.windows.first().dialog.is_none());
    nothing_written(&w, &peer);
}

#[test]
fn new_fonso_elsewhere_workspace_step_keeps_the_link_and_typed_name() {
    let peer = paired(&shed_listing(), &EVERY);
    let mut w = harbor(&peer);
    start(&mut w);
    w.until("the Harbor row", |rt| drawn(rt, ANOTHER_COMPUTER));
    crate::gate::take_authorized();
    choose_another(&mut w, "Harbor");
    w.until("the Add workspace form", |rt| {
        rect_of(rt, "projects-form").is_some()
    });
    let opened = form(&w).unwrap();
    assert!(matches!(opened.kind, FormKind::Workspace));
    assert_eq!(opened.workspace_name.text, "Harbor");
    assert_eq!(opened.picked().unwrap().machine, SHED_BOX);
    assert!(w.rt.state.windows.first().dialog.is_none());
    nothing_written(&w, &peer);
}

#[test]
fn new_fonso_elsewhere_several_computers_focus_the_choice_in_a_new_workspace() {
    let peer = paired(&shed_listing(), &EVERY);
    let workshop = paired(&workshop_listing(), &EVERY);
    let mut w = place(
        (1440., 900.),
        FLEET,
        &[
            pairing(SHED, SHED_BOX, "Harbor", &peer),
            pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop),
        ],
        |_| {},
    );
    start(&mut w);
    project_step(&mut w, "Garden");
    assert!(matches!(
        step(&w.rt.state),
        Some(Step::Project(Space::New { .. }))
    ));
    w.until("the row for several computers", |rt| {
        drawn(rt, "Make the project on one of your other computers first")
    });
    crate::gate::take_authorized();
    choose_another(&mut w, "server");
    w.until("the Computer field focused", |rt| {
        focused(rt).as_deref() == Some("projects-button-computer")
    });
    let opened = form(&w).unwrap();
    assert!(matches!(opened.kind, FormKind::Workspace));
    assert_eq!(opened.workspace_name.text, "Garden");
    assert_eq!(opened.project_name.text, "server");
    assert!(opened.picked().is_none());
    nothing_written(&w, &peer);
    assert!(writes(&workshop).is_empty());
}

#[test]
fn new_fonso_elsewhere_reuses_the_existing_form_notice() {
    let peer = paired(&shed_listing(), &EVERY);
    let mut w = harbor(&peer);
    open_project_form(&mut w);
    fill(&mut w, None, "Watering Plan", None);
    let number = form(&w).unwrap().number;
    start(&mut w);
    w.until("the Harbor row", |rt| drawn(rt, ANOTHER_COMPUTER));
    crate::gate::take_authorized();
    choose_another(&mut w, "Harbor");
    w.until("the open-form notice", |rt| drawn(rt, entry::FORM_OPEN));
    let opened = form(&w).unwrap();
    assert_eq!(opened.number, number);
    assert_eq!(opened.project_name.text, "Watering Plan");
    nothing_written(&w, &peer);
}

#[test]
fn new_fonso_elsewhere_missing_workspace_can_be_added_without_losing_the_draft() {
    let absent = listing(false, &[], &[]);
    let peer = paired(&absent, &EVERY);
    let mut w = harbor(&peer);
    open_project_form(&mut w);
    w.until("Harbor can be picked", |rt| {
        placing::choice_words(&rt.state).contains(&("Harbor".into(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    fill(&mut w, None, "Orchard", Some("/srv/orchard"));
    let button = "projects-button-add-missing-workspace";
    w.until("the way to add a missing workspace", |rt| {
        drawn(rt, "This workspace isn’t on Harbor.") && enabled(rt, button) == Some(true)
    });
    assert!(labelled(&w.rt, "Add a workspace on Harbor…").is_some());
    crate::gate::take_authorized();
    w.rt.update(|_, tx| crate::ui::focus(tx, "projects-button-computer"));
    key(&mut w.rt, Key::Tab);
    assert_eq!(focused(&w.rt).as_deref(), Some(button));
    key(&mut w.rt, Key::Enter);
    w.until("the new workspace name field", |rt| {
        focused(rt).as_deref() == Some(forms::WORKSPACE_NAME)
    });
    let opened = form(&w).unwrap();
    assert!(matches!(opened.kind, FormKind::Workspace));
    assert_eq!(opened.workspace_name.text, "Studio");
    assert_eq!(opened.project_name.text, "Orchard");
    assert_eq!(opened.project_folder.as_deref(), Some("/srv/orchard"));
    assert_eq!(opened.picked().unwrap().machine, SHED_BOX);
    key(&mut w.rt, Key::Escape);
    w.until("Cancel closed the form", |rt| {
        rt.state.panes.projects.form.is_none()
    });
    nothing_written(&w, &peer);
}

fn added_project(approval: &str) -> (Window, Arc<Recorder>) {
    let ops: Vec<_> = EVERY
        .into_iter()
        .chain(NEEDED.into_iter().skip(1))
        .collect();
    let peer = paired(&shed_listing(), &ops);
    let mut w = harbor(&peer);
    open_project_form(&mut w);
    w.until("Harbor can be picked", |rt| {
        placing::choice_words(&rt.state).contains(&("Harbor".into(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    fill(&mut w, None, "Orchard", Some("/srv/orchard"));
    let id = format!("pj-orchard-{}", actions::id_part(form(&w).unwrap().number));
    peer.reply(
        ProjectRegister.name(),
        registered(&id, "Orchard", &["/srv/orchard"], approval),
    );
    add(&mut w);
    w.until("the success line after the paired Add", |rt| {
        rect_of(rt, placing::MADE).is_some() && rt.state.panes.projects.form.is_none()
    });
    assert_eq!(writes(&peer).len(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    (w, peer)
}

#[test]
fn new_fonso_elsewhere_added_project_opens_hire_for_that_project_on_harbor() {
    let (mut w, peer) = added_project("approved");
    assert!(drawn_in(&w.rt, placing::MADE, "Added Orchard on Harbor."));
    assert!(labelled(&w.rt, "Hire a Fonso…").is_some());
    assert!(w.rt.state.windows.first().dialog.is_none());
    let sent = writes(&peer);
    let id = sent[0].params["projectId"].as_str().unwrap();
    assert!(
        w.rt.state
            .data
            .projects
            .registry
            .as_ref()
            .unwrap()
            .project(id)
            .is_none()
    );

    key(&mut w.rt, Key::Tab);
    assert_eq!(
        focused(&w.rt).as_deref(),
        Some("projects-button-hire-added-project")
    );
    key(&mut w.rt, Key::Enter);
    w.until("the Hire form for Harbor", |rt| {
        rect_of(rt, hire::PURPOSE).is_some()
            && matches!(rt.state.windows.first().dialog.as_ref(), Some(Dialog::Hire(form))
                if form.project_id() == Some(id) && form.computer_name() == Some("Harbor"))
    });
    assert_eq!(writes(&peer).len(), 1, "opening Hire sends no write");
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn new_fonso_elsewhere_folder_waiting_for_approval_offers_no_hire() {
    let (w, peer) = added_project("unapproved");
    assert!(drawn_in(
        &w.rt,
        placing::MADE,
        "Added Orchard on Harbor. The folder still needs approval on Harbor.",
    ));
    assert_eq!(enabled(&w.rt, "projects-button-hire-added-project"), None);
    assert!(w.rt.state.windows.first().dialog.is_none());
    assert_eq!(writes(&peer).len(), 1);
}
