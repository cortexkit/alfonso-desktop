//! A hire into a project that belongs to no workspace: the question of which
//! one it goes into, from the project's page and card and from the box's own
//! steps, and the one press on Hire that moves it there and then hires.

use super::*;

const FIELD: &str = "command-query";

/// A window whose registry has the workspaces Studio and Annex, and the
/// projects Field Notes and planting in none.
fn unplaced_window(assigns: &'static [&'static str]) -> (Runtime<App>, Calls) {
    let (mut rt, calls) = window(Answers {
        registers: &[],
        assigns,
        hired: "hire-project-head",
    });
    rt.update(|s, _| {
        let list = json!({
            "workspaces": [
                {"workspaceId": "wk-studio", "name": "Studio", "root": null},
                {"workspaceId": "wk-annex", "name": "Annex", "root": null},
            ],
            "projects": [
                {"projectId": "pj-atlas", "name": "Atlas", "workspaceId": "wk-studio",
                 "roots": ["/fixture/atlas"]},
                {"projectId": "pj-notes", "name": "Field Notes", "workspaceId": null,
                 "roots": ["/fixture/notes"]},
                {"projectId": "pj-planting", "name": "planting", "roots": ["/fixture/planting"]},
            ],
        });
        s.data.projects.registry = Some(serde_json::from_value(list).unwrap());
    });
    settle(&mut rt, 3);
    (rt, calls)
}

fn asks_for(id: &str, name: &str) -> Step {
    Step::WorkspaceFor {
        id: id.into(),
        name: name.into(),
    }
}

fn notes_question() -> Step {
    asks_for("pj-notes", "Field Notes")
}

fn labels(s: &App) -> Vec<String> {
    list(s)
        .expect("the list")
        .lines
        .iter()
        .filter_map(|line| match &line.content {
            super::super::super::Content::Option { row, .. } => Some(row.label.clone()),
            super::super::super::Content::Heading(_) => None,
        })
        .collect()
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

fn drawn(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| !element.exiting && element.text.as_deref() == Some(words))
}

/// Frames until the element with `key` holds the keyboard.
fn until_focused(rt: &mut Runtime<App>, key: &str) {
    for _ in 0..120 {
        if focused(rt).as_deref() == Some(key) {
            return;
        }
        rt.frame(0.05);
    }
    panic!("{key} never got the keyboard: {:?}", focused(rt));
}

/// The Projects place, with Field Notes' card and page drawn.
fn show_projects(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.show_view_keyed(alfonso_core::panes::projects::TITLE));
    settle(rt, 4);
    let card = rect_of(rt, "projects-project:pj-notes").expect("Field Notes' card");
    click(rt, card);
    settle(rt, 4);
}

/// Opens the question for Field Notes, picks Studio by the keyboard and
/// writes what the new Fonso is in charge of.
fn to_studio_form(rt: &mut Runtime<App>) {
    rt.update(|s, tx| hire::open_project(s, "pj-notes", tx));
    settle(rt, 3);
    assert_eq!(step(&rt.state), Some(notes_question()));
    type_text(rt, "stu");
    key(rt, Key::Enter);
    until(rt, "the form for Field Notes", |s| {
        form(s).is_some_and(|form| form.ready())
    });
    type_text(rt, "Organizes field notes.");
}

fn until_hired(rt: &mut Runtime<App>) {
    until(rt, "the new Fonso's page", |s| {
        s.windows.first().dialog.is_none() && *s.windows.first().focus == "agent_00000002"
    });
}

#[test]
fn hire_on_the_card_of_a_project_in_no_workspace_asks_then_moves_it_and_hires() {
    let (mut rt, calls) = unplaced_window(&["assign-unplaced"]);
    show_projects(&mut rt);
    let hire = rect_of(&rt, "projects-card-hire:pj-notes").expect("the card's Hire");
    click(&mut rt, hire);
    settle(&mut rt, 4);
    assert_eq!(step(&rt.state), Some(notes_question()));
    assert!(drawn(&rt, "Which workspace should Field Notes go into?"));
    until_focused(&mut rt, FIELD);
    assert_eq!(labels(&rt.state), ["Annex", "Studio", rules::NEW_WORKSPACE]);

    type_text(&mut rt, "Studio");
    key(&mut rt, Key::Enter);
    until(&mut rt, "the form for Field Notes", |s| {
        form(s).is_some_and(|form| form.ready())
    });
    let flow = form(&rt.state).and_then(|form| form.steps()).unwrap();
    assert_eq!(flow.rules.crumbs(), [rules::CRUMB, "Studio", "Field Notes"]);
    assert!(
        !hire::elsewhere::wants_computers(&rt.state),
        "the hire stays on this computer, where the project is moved"
    );
    type_text(&mut rt, "Organizes field notes.");
    assert!(writes(&calls).is_empty(), "nothing is moved before Hire");
    crate::gate::take_authorized();

    press_hire(&mut rt);
    assert_eq!(
        writes(&calls),
        [Op::ProjectAssignWorkspace, Op::CoreAgentHire]
    );
    let assign = &sent(&calls, Op::ProjectAssignWorkspace)[0];
    assert_eq!(assign["projectId"], "pj-notes");
    assert_eq!(assign["workspaceId"], "wk-studio");
    assert!(assign.get("workspaceName").is_none());
    let hired = &sent(&calls, Op::CoreAgentHire)[0];
    assert_eq!(hired["placement"]["project_id"], "pj-notes");
    assert_eq!(hired["start_folder"], "/fixture/notes");
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1, "one press, one operation: {passed:?}");
    assert_eq!(passed[0].kind, KIND);
    let choice = &passed[0].choice;
    let moved = choice.find("\"method\":\"assign_workspace\"");
    let hires = choice.find("\"purpose\":\"Organizes field notes.\"");
    assert!(moved.is_some() && moved < hires, "{choice}");
    until_hired(&mut rt);
    settle(&mut rt, 20);
    assert_eq!(writes(&calls).len(), 2, "nothing goes again by itself");
}

/// Esc goes back through every step before the question, and out of the box
/// to the button that opened it, which has the keyboard again.
#[test]
fn esc_leaves_the_question_step_by_step_and_gives_the_keyboard_back() {
    let (mut rt, calls) = unplaced_window(&[]);
    show_projects(&mut rt);
    let button = "projects-button-hire";
    rt.update(|_, tx| crate::ui::focus(tx, button));
    until_focused(&mut rt, button);
    key(&mut rt, Key::Enter);
    assert_eq!(step(&rt.state), Some(notes_question()));
    until_focused(&mut rt, FIELD);

    type_text(&mut rt, "Garden");
    assert_eq!(
        labels(&rt.state),
        ["Create workspace \u{201c}Garden\u{201d}"]
    );
    key(&mut rt, Key::Enter);
    until(&mut rt, "the form for Field Notes", |s| {
        form(s).is_some_and(|form| form.ready())
    });
    type_text(&mut rt, "Organizes field notes.");
    key(&mut rt, Key::Escape);
    assert_eq!(step(&rt.state), Some(notes_question()));
    assert_eq!(typed(&rt.state).as_deref(), Some("Garden"));
    until_focused(&mut rt, FIELD);
    // The same workspace again brings the form back as it was left.
    key(&mut rt, Key::Enter);
    assert_eq!(
        form(&rt.state).map(|form| form.purpose_text()),
        Some("Organizes field notes.")
    );
    key(&mut rt, Key::Escape);
    // Esc empties the search first, then goes back a step.
    key(&mut rt, Key::Escape);
    assert_eq!(step(&rt.state), Some(notes_question()));
    assert_eq!(typed(&rt.state).as_deref(), Some(""));
    key(&mut rt, Key::Escape);
    assert_eq!(step(&rt.state), Some(Step::Project(Space::Unassigned)));
    until_focused(&mut rt, FIELD);
    key(&mut rt, Key::Backspace);
    assert_eq!(step(&rt.state), Some(Step::Workspace));
    key(&mut rt, Key::Escape);
    crate::dialog::discard::let_go(&mut rt);
    assert!(list(&rt.state).is_some_and(|list| list.flow.is_none()));
    key(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    until_focused(&mut rt, button);
    assert!(writes(&calls).is_empty(), "going back moves nothing");
}

#[test]
fn a_project_picked_under_no_workspace_in_the_box_goes_into_a_new_one() {
    let (mut rt, calls) = unplaced_window(&["create-workspace-with-first-project"]);
    start(&mut rt);
    type_text(&mut rt, "no workspace");
    key(&mut rt, Key::Enter);
    assert_eq!(step(&rt.state), Some(Step::Project(Space::Unassigned)));
    type_text(&mut rt, "planting");
    key(&mut rt, Key::Enter);
    let question = asks_for("pj-planting", "planting");
    assert_eq!(step(&rt.state), Some(question.clone()));
    assert_eq!(labels(&rt.state), ["Annex", "Studio", rules::NEW_WORKSPACE]);
    type_text(&mut rt, "Garden");
    key(&mut rt, Key::Enter);
    until(&mut rt, "the form for planting", |s| {
        form(s).is_some_and(|form| form.ready())
    });
    let flow = form(&rt.state).and_then(|form| form.steps()).unwrap();
    assert_eq!(
        flow.rules.crumbs(),
        [rules::CRUMB, "Garden (new)", "planting"]
    );
    // Back to the question, and on to the projects as they were searched.
    key(&mut rt, Key::Escape);
    assert_eq!(step(&rt.state), Some(question));
    assert_eq!(typed(&rt.state).as_deref(), Some("Garden"));
    key(&mut rt, Key::Escape);
    key(&mut rt, Key::Backspace);
    assert_eq!(step(&rt.state), Some(Step::Project(Space::Unassigned)));
    assert_eq!(typed(&rt.state).as_deref(), Some("planting"));
    key(&mut rt, Key::Enter);
    type_text(&mut rt, "Garden");
    key(&mut rt, Key::Enter);
    until(&mut rt, "the form for planting again", |s| {
        form(s).is_some_and(|form| form.ready())
    });
    type_text(&mut rt, "Plans the beds.");
    press_hire(&mut rt);
    assert_eq!(
        writes(&calls),
        [Op::ProjectAssignWorkspace, Op::CoreAgentHire]
    );
    let assign = &sent(&calls, Op::ProjectAssignWorkspace)[0];
    assert_eq!(assign["projectId"], "pj-planting");
    assert!(is_new_id(&assign["workspaceId"], "wk-garden"));
    assert_eq!(assign["workspaceName"], "Garden");
    until_hired(&mut rt);
}

#[test]
fn a_refused_move_hires_nobody_and_says_why() {
    let (mut rt, calls) = unplaced_window(&["assign-name-taken"]);
    to_studio_form(&mut rt);
    press_hire(&mut rt);
    until(&mut rt, "the form back with why", |s| {
        form(s).is_some_and(|form| form.on_form() && form.refused().is_some())
    });
    assert_eq!(
        form(&rt.state).and_then(|form| form.refused()),
        Some(
            "Field Notes wasn't moved to Studio. A Fonso's name is already in use in that \
             workspace. No Fonso was hired."
        )
    );
    settle(&mut rt, 20);
    assert_eq!(writes(&calls), [Op::ProjectAssignWorkspace]);
}

/// A move whose answer was lost may have been made. The next press sends the
/// very same request, which its key keeps from moving anything twice, and
/// then the hire.
#[test]
fn a_lost_move_goes_again_under_its_own_key_and_then_hires_once() {
    // The first reply names another project, so it doesn't say this one moved.
    let (mut rt, calls) = unplaced_window(&["assign-move", "assign-unplaced"]);
    to_studio_form(&mut rt);
    press_hire(&mut rt);
    until(&mut rt, "the form back with why", |s| {
        form(s).is_some_and(|form| form.on_form() && form.refused().is_some())
    });
    assert_eq!(
        form(&rt.state).and_then(|form| form.refused()),
        Some(
            "No answer came about moving Field Notes to Studio. The change may not have been \
             made. Check the list. No Fonso was hired."
        )
    );
    settle(&mut rt, 20);
    assert_eq!(writes(&calls), [Op::ProjectAssignWorkspace]);

    press_hire(&mut rt);
    assert_eq!(
        writes(&calls),
        [
            Op::ProjectAssignWorkspace,
            Op::ProjectAssignWorkspace,
            Op::CoreAgentHire
        ]
    );
    let assigns = sent(&calls, Op::ProjectAssignWorkspace);
    assert!(assigns[0]["requestKey"].is_string());
    assert_eq!(assigns[0], assigns[1], "the same move, under its key");
    until_hired(&mut rt);
}
