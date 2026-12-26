//! The pictures of the Projects place with the computers that hold its
//! folders, drawn as the sample window draws them, and a second window
//! beside the one that holds the open form.

use super::*;
use crate::screen_tests::window_draws::{in_window, two_windows};

/// The sample window with the picture `name` set up and drawn.
fn picture(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no picture {name}"))
        .1;
    rt.update(|s, _| show(s));
    for _ in 0..4 {
        rt.frame(0.);
    }
    rt
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| !element.exiting && element.text.as_deref() == Some(words))
}

#[test]
fn a_live_run_cannot_pick_up_a_picture_project_or_form_before_connecting() {
    for &(name, show) in super::super::PLACEMENT_SCENES {
        for sample_model in [false, true] {
            let mut s = App::with_config(crate::state::Options::default(), None, true);
            if sample_model {
                *s.model = alfonso_core::model::Model::sample(0);
            }
            let before = s.data.links.revision();
            show(&mut s);
            assert!(
                s.data.projects.registry.is_none(),
                "{name}: example projects"
            );
            assert!(s.panes.projects.form.is_none(), "{name}: example form");
            assert!(
                s.windows.first_mut().dialog.is_none(),
                "{name}: example browser"
            );
            assert_eq!(s.data.links.revision(), before, "{name}: changed links");
            assert!(s.data.project_computers.directory().is_none());
        }
    }
}

#[test]
fn each_state_has_its_picture_once() {
    let names: Vec<&str> = crate::scene_table::picture_scenes()
        .iter()
        .map(|(name, _)| *name)
        .collect();
    for state in [
        "browse-windows",
        "projects-adding",
        "projects-adding-no-git",
        "projects-adding-nofolder",
        "projects-adding-workspace",
        "projects-heads",
        "projects-project",
    ] {
        let name = format!("placement-{state}");
        assert_eq!(
            names.iter().filter(|held| **held == name).count(),
            1,
            "{name}"
        );
    }
}

#[test]
fn the_project_picture_counts_three_computers_and_names_each() {
    let rt = picture("placement-projects-project", (1280., 800.));
    for words in [
        "In Bakehouse · Folders on 3 computers",
        "3 computers",
        "Studio · This computer",
        "Workshop",
        r"D:\Work\Projects\phrasebook",
        "Laptop (away)",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
}

#[test]
fn placement_cards_name_local_folders_independently_of_their_alfonso() {
    let mut rt = picture("placement-projects-project", (1728., 1080.));
    let folder = "projects-project:occi";
    let heading = "projects-workspace:ck-heading";
    use super::computers::drawn_in;
    assert!(drawn_in(&rt, folder, "order-emails"));
    assert!(drawn_in(&rt, heading, "Bakehouse"));
    assert!(drawn_in(
        &rt,
        folder,
        "Studio · Here · ~/Work/Projects/order-emails"
    ));
    assert!(drawn_in(&rt, heading, "Studio · Here · ~/Work/Projects"));
    rt.update(|s, _| s.data.computers.inventory.as_mut().unwrap().name = Some("Library".into()));
    until(&mut rt, |rt| {
        drawn_in(rt, folder, "Library · Here · ~/Work/Projects/order-emails")
    });
    assert!(drawn_in(&rt, heading, "Library · Here · ~/Work/Projects"));
}

#[test]
fn the_computer_label_gives_way_before_a_short_alfonso_name_on_a_card() {
    let rt = picture("placement-projects-heads", (1280., 800.));
    let elements = rt.elements();
    for (project, name) in [("mc", "Mae"), ("desktop", "Clio"), ("prefrontal", "Almeda")] {
        let key = format!("projects-project:{project}");
        let card = elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(&key))
            .unwrap();
        let inside = format!("{}/", card.path);
        let words = elements
            .iter()
            .filter(|e| !e.exiting && e.path.starts_with(&inside));
        let shown = words
            .clone()
            .find(|e| e.text.as_deref() == Some(name))
            .unwrap();
        let needed = rune::text::measure(name, &[], crate::ui::scale::TEXT, None).0;
        assert!(
            shown.rect[2] + 0.5 >= needed,
            "{name} got {} pt but needs {needed}",
            shown.rect[2]
        );
        let computer = words
            .clone()
            .find(|e| e.text.as_deref() == Some("· Studio · This computer"))
            .unwrap();
        let prefix = rune::text::measure("· Studio", &[], crate::ui::scale::TEXT, None).0;
        assert!(
            computer.rect[2] >= prefix,
            "{name} has no room for its computer"
        );
    }
}

#[test]
fn placement_cards_track_the_lead_alfonso_even_when_the_folders_do_not_change() {
    let mut rt = picture("placement-projects-project", (1728., 1080.));
    let key = "projects-project:mc";
    let has = |rt: &Runtime<App>, computer: &str| {
        rt.elements().iter().any(|e| {
            !e.exiting
                && e.key.as_deref() == Some(key)
                && e.label
                    .as_deref()
                    .is_some_and(|label| label.contains(computer))
        })
    };
    let mc = rt
        .state
        .data
        .fleet
        .agents
        .values()
        .find(|row| row.display_name == "Mae")
        .unwrap()
        .agent_id
        .clone();
    assert!(super::computers::drawn_in(&rt, key, "3 computers"));
    assert!(has(&rt, "Mae · Studio · This computer"));
    rt.update(|s, _| {
        let here = s.data.places.by_agent.get_mut(&mc).unwrap();
        here.holder_box = Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into());
        here.status = "held_elsewhere".into();
    });
    until(&mut rt, |rt| has(rt, "Mae · Workshop"));
    assert!(super::computers::drawn_in(&rt, key, "· Workshop"));
    assert!(!has(&rt, "Mae · Studio"));
    rt.update(|s, _| {
        s.data.places.by_agent.remove(&mc);
    });
    until(&mut rt, |rt| !has(rt, "Mae · Workshop"));
    assert!(has(&rt, ", Mae"));
    assert!(!has(&rt, "Mae · Studio"));
    assert!(super::computers::drawn_in(&rt, key, "3 computers"));
}

#[test]
fn the_paired_form_pictures_say_where_the_change_goes() {
    for (name, said, add) in [
        (
            "placement-projects-adding-no-git",
            "Verify it\u{2019}s you here to add the project on Workshop and request folder approval.",
            "Add project…",
        ),
        (
            "placement-projects-adding-nofolder",
            "Add this project on Workshop. You can’t give it a folder later.",
            "Add project…",
        ),
        (
            "placement-projects-adding-workspace",
            "Add the project on Workshop, then create its workspace. This computer asks you to verify it\u{2019}s you for each change.",
            "Add workspace…",
        ),
    ] {
        let rt = picture(name, (1280., 800.));
        assert!(shows(&rt, said), "{name}: {said}");
        assert!(shows(&rt, add), "{name}: {add}");
        assert!(!shows(&rt, "Add and approve"), "{name}");
    }
    // On this computer the form keeps its own words, under its choice.
    let rt = picture("placement-projects-adding", (1280., 800.));
    assert!(shows(&rt, "Adding approves this folder for Fonsos."));
    assert!(shows(&rt, "Add and approve"));
    assert!(shows(&rt, "Studio · This computer"));
}

#[test]
fn the_browser_picture_is_open_on_the_workshops_drive() {
    let rt = picture("placement-browse-windows", (1280., 800.));
    assert!(shows(&rt, "Choose a folder on Workshop"));
    assert!(shows(&rt, "New project in Bakehouse"));
    assert!(shows(&rt, "Planting plans"));
}

#[test]
fn the_out_of_sight_picture_reads_nothing_of_a_paired_computer() {
    let rt = picture("placement-out-of-sight", (1280., 800.));
    let s = &rt.state;
    assert!(visible(s, s.windows.first_id()).is_none());
    assert_eq!(s.data.project_computers.offers().count(), 0);
    assert!(matches!(
        s.data
            .project_computers
            .folders("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"),
        crate::source::project_computers::Folders::Unknown
    ));
}

#[test]
fn the_second_window_picture_draws_no_form_beside_the_one_holding_it() {
    let rt = picture("placement-second-window", (1280., 800.));
    let s = &rt.state;
    let first = s.windows.first_id();
    let form = s.panes.projects.form.as_ref().expect("the open form");
    assert_ne!(form.window, first);
    assert!(rect_of(&rt, "projects-form").is_none());
}

/// The open form, by what decides what its Add sends and where.
fn summary(s: &App) -> Option<(WindowId, u64, u64, String, String)> {
    let form = s.panes.projects.form.as_ref()?;
    let workspace = match &form.kind {
        FormKind::Project { workspace, .. } => workspace.clone(),
        FormKind::Workspace => String::new(),
    };
    Some((
        form.window,
        form.number,
        form.review,
        workspace,
        form.project_name.text.clone(),
    ))
}

#[test]
fn add_in_a_second_window_leaves_the_one_form_of_the_first_as_it_was() {
    let (mut rt, b) = two_windows();
    let place = crate::views::place_key(rules::TITLE);
    rt.update(|s, tx| {
        fill_list(s);
        let first = s.windows.first_id();
        s.show_view_in(first, place);
        let second = s.windows.id_of(Some(b.as_str()));
        s.show_view_in(second, place);
        let pane = visible(s, first).expect("the Projects pane");
        let add = Action::AddProject {
            workspace: "ck".into(),
            name: "Bakehouse".into(),
        };
        actions::activate(s, add, pane, tx);
        if let Some(form) = s.panes.projects.form.as_mut() {
            form.project_name = TextEdit::new("plexus");
        }
    });
    crate::screen_tests::settle(&mut rt, 3);
    assert!(
        rect_of(&rt, "projects-form").is_some(),
        "the first window's form"
    );
    let before = summary(&rt.state).expect("the form");
    assert_eq!(before.0, rt.state.windows.first_id());

    in_window(&mut rt, &b, |s, tx| {
        let second = s.windows.id_of(tx.window_key());
        let pane = visible(s, second).expect("the second window's Projects pane");
        let add = Action::AddProject {
            workspace: "ck".into(),
            name: "Bakehouse".into(),
        };
        actions::activate(s, add, pane, tx);
        actions::activate(s, Action::AddWorkspace, pane, tx);
    });
    crate::screen_tests::settle(&mut rt, 3);
    assert_eq!(
        summary(&rt.state),
        Some(before),
        "the one form is unchanged"
    );
    let second_form = rt
        .with_window(&b, |window| rect_of(window, "projects-form"))
        .expect("the second window");
    assert!(second_form.is_none(), "the second window opened no form");
    let says = |rt: &Runtime<App>| top_of(rt, entry::FORM_OPEN).is_some();
    let second = rt.with_window(&b, |window| {
        settle(window, 3);
        says(window)
    });
    assert_eq!(second, Some(true), "the press did nothing and said nothing");
    assert!(!says(&rt), "the first window was pressed on");
    assert!(rect_of(&rt, "projects-form").is_some());
}
