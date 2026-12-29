//! The New menu's Project… and Workspace…, which come from outside the
//! place: where a new project goes for each rail list and registry, the
//! question of which workspace when that isn't settled, one form at a time,
//! and nothing sent before the form's own Add press.

use alfonso_core::panes::new_alfonso as steps;
use alfonso_core::panes::rail::{Choice, RailList, Sort};
use alfonso_core::wire::projects::Listing;

use super::*;
use crate::panes::commands::new_project::{self as question, Offers, Picked};
use crate::state::FIRST;

const GARDEN: (&str, &str) = ("wk-garden", "Garden");

/// The sample registry, with `more` workspaces after its own Studio.
fn listing(more: &[(&str, &str)]) -> Value {
    let mut list = pin(SAMPLE, "list");
    let workspaces = list["result"]["workspaces"].as_array_mut().unwrap();
    for (id, name) in more {
        workspaces.push(json!({"workspaceId": id, "name": name, "root": null}));
    }
    list
}

/// The sample registry with no workspace at all: its projects are in none.
fn no_workspaces() -> Value {
    let mut list = pin(SAMPLE, "list");
    list["result"]["workspaces"] = json!([]);
    for project in list["result"]["projects"].as_array_mut().unwrap() {
        project["workspaceId"] = Value::Null;
    }
    list
}

/// `list` with Studio renamed `name`, under the same id.
fn renamed(list: &Value, name: &str) -> Value {
    let mut list = list.clone();
    for workspace in list["result"]["workspaces"].as_array_mut().unwrap() {
        if workspace["workspaceId"] == "wk-studio" {
            workspace["name"] = json!(name);
        }
    }
    list
}

/// `list` without Studio; its projects are in no workspace.
fn without_studio(list: &Value) -> Value {
    let mut list = list.clone();
    list["result"]["workspaces"]
        .as_array_mut()
        .unwrap()
        .retain(|workspace| workspace["workspaceId"] != "wk-studio");
    for project in list["result"]["projects"].as_array_mut().unwrap() {
        if project["workspaceId"] == "wk-studio" {
            project["workspaceId"] = Value::Null;
        }
    }
    list
}

/// The registry Entorhinal's reply `list` gives.
fn held(list: &Value) -> Listing {
    serde_json::from_value(list["result"].clone()).unwrap()
}

fn rail(choices: Vec<Choice>) -> RailList {
    RailList {
        sort: Sort::Name,
        choices,
    }
}

/// Answers every read of the registry with `list`, and a project's
/// register as Entorhinal does.
fn answering(list: Value) -> impl FnMut(Op, Value) -> Option<Value> + Send + 'static {
    move |op, p| match op {
        Op::ProjectsEnumerate => Some(list.clone()),
        Op::ProjectRegister => Some(added(&p)),
        _ => None,
    }
}

/// A window on its first page, away from the Projects place, whose rail
/// lists `rail` and which holds `registry` as last read, or none while it
/// is unread. Its reads go to `reply`.
fn outside(
    calls: &Calls,
    rail: RailList,
    registry: Option<Listing>,
    reply: impl FnMut(Op, Value) -> Option<Value> + Send + 'static,
) -> Runtime<App> {
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| {
        setup(s, calls, reply);
        *s.windows.first_mut().rail_list = rail;
        s.data.projects.registry = registry;
    });
    settle(&mut rt, 2);
    assert_ne!(rt.state.view_of(FIRST).id, rules::TITLE);
    rt
}

/// What New → Project left open in the first window.
#[derive(Debug, PartialEq, Eq)]
enum Opened {
    /// The Add project form, bound to the workspace with this id.
    Form(String),
    /// The form that makes a workspace with its first project.
    WorkspaceForm,
    /// The question of which workspace.
    Asked,
    Nothing,
}

fn opened(s: &App) -> Opened {
    if question::offers(s, s.windows.first_id()).is_some() {
        return Opened::Asked;
    }
    match s.panes.projects.form.as_ref().map(|form| &form.kind) {
        Some(FormKind::Project { workspace, .. }) => Opened::Form(workspace.clone()),
        Some(FormKind::Workspace) => Opened::WorkspaceForm,
        None => Opened::Nothing,
    }
}

fn offers(rt: &Runtime<App>) -> Offers {
    question::offers(&rt.state, rt.state.windows.first_id()).expect("the question is open")
}

/// The question's rows, by label and by what each picks.
fn rows(rt: &Runtime<App>) -> Vec<(String, Picked)> {
    offers(rt).rows
}

fn workspace_row(name: &str, id: &str) -> (String, Picked) {
    (name.into(), Picked::Workspace(id.into()))
}

fn new_workspace_row() -> (String, Picked) {
    (steps::NEW_WORKSPACE.into(), Picked::NewWorkspace)
}

/// Where the question's row `label` is drawn.
fn option(rt: &Runtime<App>, label: &str) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "option" && e.label.as_deref() == Some(label))
        .map(|e| e.rect)
}

/// New → Project in the first window, as the rail's New menu calls it.
fn new_project(rt: &mut Runtime<App>) {
    rt.update(|s, tx| entry::add_project(s, None, tx));
    settle(rt, 3);
}

/// The new project's folder picked and its name typed, in the open form.
fn fill_project(rt: &mut Runtime<App>) {
    choose(rt, "projects-button-choose", "/fixture/plan", false);
    type_name(rt, forms::PROJECT_NAME, " two");
}

/// The one write the Add press sent, a project's register.
fn registered(rt: &mut Runtime<App>, calls: &Calls) -> Value {
    press(rt, "projects-button-add");
    until(rt, |_| !calls.writes().is_empty());
    let writes = calls.writes();
    assert_eq!(writes.len(), 1, "{writes:?}");
    assert_eq!(writes[0].0, Op::ProjectRegister);
    writes[0].1["params"].clone()
}

#[test]
fn a_failed_registry_refresh_before_release_does_not_open_a_stale_target() {
    let calls = Calls::default();
    let two = listing(&[GARDEN]);
    let mut rt = outside(&calls, rail(vec![]), Some(held(&two)), answering(two));
    new_project(&mut rt);
    until(&mut rt, |rt| option(rt, "Studio").is_some());
    let [x, y, w, h] = option(&rt, "Studio").unwrap();
    rt.pointer_down(x + w * 0.5, y + h * 0.5);
    rt.update(|s, _| {
        s.data.projects.calls = None;
        s.data.projects.failed = true;
    });
    rt.pointer_up(x + w * 0.5, y + h * 0.5);
    settle(&mut rt, 4);
    assert_eq!(
        opened(&rt.state),
        Opened::Asked,
        "release used a stale workspace"
    );
    assert_eq!(
        rows(&rt),
        [(question::READ_AGAIN.into(), Picked::ReadAgain)]
    );
    assert!(calls.writes().is_empty());
}

#[test]
fn a_press_on_studio_cannot_open_another_workspace_in_its_place() {
    let calls = Calls::default();
    let two = listing(&[GARDEN]);
    let mut rt = outside(&calls, rail(vec![]), Some(held(&two)), answering(two));
    new_project(&mut rt);
    until(&mut rt, |rt| option(rt, "Studio").is_some());
    let [x, y, w, h] = option(&rt, "Studio").unwrap();
    rt.pointer_down(x + w * 0.5, y + h * 0.5);
    let three = listing(&[GARDEN, ("wk-a", "Academy")]);
    rt.update(|s, _| s.data.projects.registry = Some(held(&three)));
    until(&mut rt, |rt| rows(rt).len() == 4);
    settle(&mut rt, 3);
    rt.pointer_up(x + w * 0.5, y + h * 0.5);
    settle(&mut rt, 3);
    assert_eq!(
        opened(&rt.state),
        Opened::Asked,
        "a different workspace got the release"
    );
    let studio = option(&rt, "Studio").unwrap();
    click(&mut rt, studio);
    until(&mut rt, |rt| rect_of(rt, forms::PROJECT_NAME).is_some());
    assert_eq!(opened(&rt.state), Opened::Form("wk-studio".into()));
    assert!(calls.writes().is_empty());
}

#[test]
fn a_second_refresh_cannot_assign_return_to_a_different_workspace() {
    let calls = Calls::default();
    let two = listing(&[GARDEN]);
    let mut rt = outside(
        &calls,
        rail(vec![]),
        Some(held(&two)),
        answering(two.clone()),
    );
    new_project(&mut rt);
    key(&mut rt, Key::Down);
    assert_eq!(
        offers(&rt).picked,
        Some(Picked::Workspace("wk-studio".into()))
    );
    rt.update(|s, _| s.data.projects.registry = Some(held(&without_studio(&two))));
    until(&mut rt, |rt| rows(rt).len() == 2);
    assert_eq!(offers(&rt).selected, None);
    let others = without_studio(&listing(&[GARDEN, ("wk-a", "Academy")]));
    rt.update(|s, _| s.data.projects.registry = Some(held(&others)));
    until(&mut rt, |rt| rows(rt).len() == 3);
    key(&mut rt, Key::Enter);
    settle(&mut rt, 4);
    assert_eq!(
        opened(&rt.state),
        Opened::Asked,
        "a second refresh chose another workspace"
    );
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| rect_of(rt, forms::PROJECT_NAME).is_some());
    assert_eq!(opened(&rt.state), Opened::Form("wk-a".into()));
    assert!(calls.writes().is_empty());
}

/// A registry whose latest read failed is asked about again, never taken
/// as a target: neither the one workspace an older list held nor an older
/// list with none opens a form. The question offers Read again, and a
/// read that then answers lists the workspaces without opening anything.
#[test]
fn a_failed_refresh_does_not_choose_the_only_cached_workspace() {
    let calls = Calls::default();
    for (cached, answered) in [
        (
            pin(SAMPLE, "list"),
            vec![workspace_row("Studio", "wk-studio"), new_workspace_row()],
        ),
        (no_workspaces(), vec![new_workspace_row()]),
    ] {
        let mut rt = outside(
            &calls,
            rail(vec![]),
            Some(held(&cached)),
            answering(cached.clone()),
        );
        rt.update(|s, _| {
            s.data.projects.calls = None;
            s.data.projects.failed = true;
        });
        new_project(&mut rt);
        assert_eq!(opened(&rt.state), Opened::Asked, "the last read failed");
        assert_eq!(
            rows(&rt),
            [(question::READ_AGAIN.into(), Picked::ReadAgain)]
        );
        rt.update(|s, _| calls.install(s, answering(cached)));
        key(&mut rt, Key::Enter);
        until(&mut rt, |rt| rows(rt) == answered);
        settle(&mut rt, 3);
        assert_eq!(opened(&rt.state), Opened::Asked, "nothing opens by itself");
        assert!(calls.writes().is_empty());
    }
}

/// The keyboard stays on the workspace it was on while the registry
/// changes under the question: when only that workspace's counts change,
/// and when another workspace comes in above it. Return then opens that
/// workspace's form.
#[test]
fn the_selected_workspace_follows_its_id_when_another_moves_to_the_top() {
    let calls = Calls::default();
    let two = listing(&[GARDEN]);
    let mut rt = outside(
        &calls,
        rail(vec![]),
        Some(held(&two)),
        answering(two.clone()),
    );
    new_project(&mut rt);
    key(&mut rt, Key::Down);
    let studio = Some(Picked::Workspace("wk-studio".into()));
    assert_eq!(offers(&rt).picked, studio);
    assert_eq!(offers(&rt).selected, Some(1));
    // Studio gains a project: its row's counts change, its place doesn't.
    let mut planner = two.clone();
    planner["result"]["projects"].as_array_mut().unwrap().push(
        json!({"projectId": "pj-plan", "name": "Planner", "workspaceId": "wk-studio", "roots": []}),
    );
    let studio_counts = |rt: &Runtime<App>| offers(rt).details[1].clone().unwrap_or_default();
    assert!(
        studio_counts(&rt).starts_with("1 project"),
        "{}",
        studio_counts(&rt)
    );
    rt.update(|s, _| s.data.projects.registry = Some(held(&planner)));
    until(&mut rt, |rt| studio_counts(rt).starts_with("2 projects"));
    assert_eq!(offers(&rt).picked, studio, "a count changed");
    // Academy comes in above it.
    let mut three = listing(&[GARDEN, ("wk-a", "Academy")]);
    three["result"]["projects"] = planner["result"]["projects"].clone();
    rt.update(|s, _| s.data.projects.registry = Some(held(&three)));
    until(&mut rt, |rt| rows(rt).len() == 4);
    assert_eq!(offers(&rt).picked, studio, "a workspace came in above");
    assert_eq!(offers(&rt).selected, Some(2));
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| rect_of(rt, forms::PROJECT_NAME).is_some());
    assert_eq!(opened(&rt.state), Opened::Form("wk-studio".into()));
    assert!(calls.writes().is_empty());
}

/// When the workspace the keyboard is on leaves the registry, the keyboard
/// is on no row: Return opens nothing, rather than the workspace that now
/// comes first. Down then goes to the first row left, and Return opens its
/// form.
#[test]
fn return_after_a_workspace_disappears_does_not_open_another_form() {
    let calls = Calls::default();
    let two = listing(&[GARDEN]);
    let mut rt = outside(
        &calls,
        rail(vec![]),
        Some(held(&two)),
        answering(two.clone()),
    );
    new_project(&mut rt);
    key(&mut rt, Key::Down);
    assert_eq!(offers(&rt).selected, Some(1));
    assert_eq!(
        offers(&rt).picked,
        Some(Picked::Workspace("wk-studio".into()))
    );
    rt.update(|s, _| s.data.projects.registry = Some(held(&without_studio(&two))));
    until(&mut rt, |rt| rows(rt).len() == 2);
    assert_eq!(offers(&rt).selected, None);
    assert_eq!(offers(&rt).picked, None);
    key(&mut rt, Key::Enter);
    settle(&mut rt, 4);
    assert_eq!(opened(&rt.state), Opened::Asked);
    assert!(calls.writes().is_empty());
    key(&mut rt, Key::Down);
    assert_eq!(
        offers(&rt).picked,
        Some(Picked::Workspace("wk-garden".into()))
    );
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| rect_of(rt, forms::PROJECT_NAME).is_some());
    assert_eq!(opened(&rt.state), Opened::Form("wk-garden".into()));
    assert!(calls.writes().is_empty());
}

/// Project… opens Add project at once only for one whole workspace the
/// registry lists, or for every workspace when the registry lists exactly
/// one; with no workspace registered, the form that makes one with its
/// first project. Everything else asks which workspace, and nothing is
/// sent or changed on the rail.
#[test]
fn new_project_binds_one_whole_workspace_or_asks_which() {
    let sample = pin(SAMPLE, "list");
    let two = listing(&[GARDEN]);
    let mut planner = two.clone();
    planner["result"]["projects"].as_array_mut().unwrap().push(
        json!({"projectId": "pj-plan", "name": "Planner", "workspaceId": "wk-studio", "roots": []}),
    );
    let none = no_workspaces();
    let whole = |id: &str| Choice::Workspace(id.into());
    let project = |id: &str| Choice::Project(id.into());
    let cases = [
        (
            "one whole workspace",
            vec![whole("wk-garden")],
            Some(&two),
            Opened::Form("wk-garden".into()),
        ),
        (
            "only two projects of one workspace",
            vec![project("pj-atlas"), project("pj-plan")],
            Some(&planner),
            Opened::Asked,
        ),
        (
            "a workspace and a project the registry doesn't list",
            vec![whole("wk-studio"), project("pj-gone")],
            Some(&two),
            Opened::Asked,
        ),
        (
            "a workspace and No workspace",
            vec![whole("wk-studio"), Choice::NoWorkspace],
            Some(&two),
            Opened::Asked,
        ),
        (
            "every workspace, one registered",
            vec![],
            Some(&sample),
            Opened::Form("wk-studio".into()),
        ),
        (
            "an unread registry",
            vec![whole("wk-studio")],
            None,
            Opened::Asked,
        ),
        (
            "every workspace, two registered",
            vec![],
            Some(&two),
            Opened::Asked,
        ),
        (
            "a workspace the registry doesn't list",
            vec![whole("wk-gone")],
            Some(&two),
            Opened::Asked,
        ),
        (
            "one workspace's No project",
            vec![Choice::NoProject(Some("wk-studio".into()))],
            Some(&two),
            Opened::Asked,
        ),
        (
            "no workspace registered",
            vec![],
            Some(&none),
            Opened::WorkspaceForm,
        ),
    ];
    for (case, choices, registry, expected) in cases {
        let calls = Calls::default();
        let answer = registry.cloned().unwrap_or_else(|| two.clone());
        let mut rt = outside(
            &calls,
            rail(choices.clone()),
            registry.map(held),
            answering(answer),
        );
        crate::gate::take_authorized();
        new_project(&mut rt);
        assert_eq!(opened(&rt.state), expected, "{case}");
        let field = match &expected {
            Opened::Form(id) => {
                let name = if id == "wk-garden" {
                    "Garden"
                } else {
                    "Studio"
                };
                until(&mut rt, |rt| top_of(rt, &format!("In {name}")).is_some());
                Some(forms::PROJECT_NAME)
            }
            Opened::WorkspaceForm => Some(forms::WORKSPACE_NAME),
            Opened::Asked | Opened::Nothing => None,
        };
        match field {
            Some(field) => {
                assert_eq!(rt.state.view_of(FIRST).id, rules::TITLE, "{case}");
                until(&mut rt, |rt| rect_of(rt, field).is_some());
            }
            None => assert_ne!(
                rt.state.view_of(FIRST).id,
                rules::TITLE,
                "{case}: the window stays where it was until a workspace is picked"
            ),
        }
        assert_eq!(
            *rt.state.windows.first().rail_list,
            rail(choices),
            "{case}: the rail list is as it was"
        );
        assert!(calls.writes().is_empty(), "{case}");
        assert!(crate::gate::take_authorized().is_empty(), "{case}");
    }
}

/// While the registry is being read the question says so. A registry that
/// then answers with no workspace leaves the question open, offering
/// New workspace… alone: a question asked stays asked. One that couldn't be
/// read offers to read it again, never a list of none.
#[test]
fn new_project_asks_while_the_registry_is_unread_or_failed_and_never_counts_it_as_none() {
    let calls = Calls::default();
    let mut rt = outside(&calls, rail(vec![]), None, answering(no_workspaces()));
    // With no link nothing is read, so the question waits, saying why.
    rt.update(|s, _| s.data.projects.calls = None);
    new_project(&mut rt);
    assert_eq!(opened(&rt.state), Opened::Asked);
    assert_eq!(offers(&rt).waiting, Some(steps::READING));
    assert!(rows(&rt).is_empty());
    assert!(top_of(&rt, steps::READING).is_some());
    rt.update(|s, _| calls.install(s, answering(no_workspaces())));
    until(&mut rt, |rt| rows(rt) == [new_workspace_row()]);
    assert_eq!(offers(&rt).waiting, None);
    assert_eq!(
        opened(&rt.state),
        Opened::Asked,
        "an answer with no workspace doesn't close the question"
    );
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| rect_of(rt, forms::WORKSPACE_NAME).is_some());
    assert_eq!(opened(&rt.state), Opened::WorkspaceForm);
    assert!(top_of(&rt, "A new workspace").is_some());
    assert!(top_of(&rt, "A project belongs to a workspace. This makes both.").is_some());
    assert!(top_of(&rt, &"Its first project".to_uppercase()).is_some());

    let calls = Calls::default();
    let mut reads = 0;
    let mut rt = outside(&calls, rail(vec![]), None, move |op, _| match op {
        Op::ProjectsEnumerate => {
            reads += 1;
            Some(if reads == 1 {
                json!({"code": "unavailable", "message": "not available", "detail": null})
            } else {
                listing(&[GARDEN])
            })
        }
        _ => None,
    });
    new_project(&mut rt);
    until(&mut rt, |rt| {
        rows(rt) == [(question::READ_AGAIN.into(), Picked::ReadAgain)]
    });
    assert!(top_of(&rt, steps::UNREAD).is_some());
    assert_eq!(opened(&rt.state), Opened::Asked);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        rows(rt)
            == [
                workspace_row("Garden", "wk-garden"),
                workspace_row("Studio", "wk-studio"),
                new_workspace_row(),
            ]
    });
    assert_eq!(
        calls
            .ops()
            .iter()
            .filter(|op| **op == Op::ProjectsEnumerate)
            .count(),
        2,
        "Read again reads the registry once more"
    );
    assert!(calls.writes().is_empty());
}

/// The question searched and picked by keys opens the form for the
/// workspace picked. Opening, picking, choosing the folder and typing send
/// nothing and authorise no write: only Add does.
#[test]
fn a_workspace_picked_by_keys_opens_its_form_and_only_add_sends() {
    let calls = Calls::default();
    let two = listing(&[GARDEN]);
    let chosen = RailList {
        sort: Sort::Project,
        choices: Vec::new(),
    };
    let mut rt = outside(&calls, chosen.clone(), Some(held(&two)), answering(two));
    crate::gate::take_authorized();
    new_project(&mut rt);
    assert_eq!(
        rows(&rt),
        [
            workspace_row("Garden", "wk-garden"),
            workspace_row("Studio", "wk-studio"),
            new_workspace_row(),
        ]
    );
    assert_eq!(offers(&rt).selected, Some(0), "nothing is picked by itself");
    key(&mut rt, Key::Text("stu".into()));
    assert_eq!(
        rows(&rt).first(),
        Some(&workspace_row("Studio", "wk-studio"))
    );
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| rect_of(rt, forms::PROJECT_NAME).is_some());
    assert_eq!(opened(&rt.state), Opened::Form("wk-studio".into()));
    assert!(top_of(&rt, "In Studio").is_some());
    fill_project(&mut rt);
    assert!(calls.writes().is_empty(), "nothing is sent before Add");
    assert!(crate::gate::take_authorized().is_empty());
    let params = registered(&mut rt, &calls);
    assert_eq!(params["workspaceId"], "wk-studio");
    assert_eq!(params["name"], "plan two");
    assert_eq!(*rt.state.windows.first().rail_list, chosen);
}

/// The question's rows follow the registry by id. A workspace renamed while
/// the question is open keeps its id under the new name; a click on it opens
/// its form, which takes the project under that id even when the workspace
/// is renamed again after the form opened. A workspace gone while the
/// question is open leaves it, though the keyboard was on its row, and
/// nothing opens in its place.
#[test]
fn a_renamed_or_gone_workspace_is_followed_by_its_id() {
    let two = listing(&[GARDEN]);
    let atelier = renamed(&two, "Atelier");
    let calls = Calls::default();
    let mut rt = outside(
        &calls,
        rail(vec![]),
        Some(held(&two)),
        answering(atelier.clone()),
    );
    new_project(&mut rt);
    rt.update(|s, _| s.data.projects.registry = Some(held(&atelier)));
    until(&mut rt, |rt| {
        rows(rt)
            == [
                workspace_row("Atelier", "wk-studio"),
                workspace_row("Garden", "wk-garden"),
                new_workspace_row(),
            ]
    });
    until(&mut rt, |rt| option(rt, "Atelier").is_some());
    let row = option(&rt, "Atelier").expect("the renamed workspace's row");
    click(&mut rt, row);
    until(&mut rt, |rt| rect_of(rt, forms::PROJECT_NAME).is_some());
    assert_eq!(opened(&rt.state), Opened::Form("wk-studio".into()));
    assert!(top_of(&rt, "In Atelier").is_some());
    rt.update(|s, _| s.data.projects.registry = Some(held(&renamed(&two, "Loft"))));
    fill_project(&mut rt);
    assert_eq!(registered(&mut rt, &calls)["workspaceId"], "wk-studio");

    let gone = without_studio(&two);
    let calls = Calls::default();
    let mut rt = outside(
        &calls,
        rail(vec![]),
        Some(held(&two)),
        answering(gone.clone()),
    );
    new_project(&mut rt);
    key(&mut rt, Key::Down);
    assert_eq!(offers(&rt).selected, Some(1), "the keyboard is on Studio");
    rt.update(|s, _| s.data.projects.registry = Some(held(&gone)));
    until(&mut rt, |rt| {
        rows(rt) == [workspace_row("Garden", "wk-garden"), new_workspace_row()]
    });
    settle(&mut rt, 3);
    assert_eq!(opened(&rt.state), Opened::Asked, "nothing opens by itself");
    assert_ne!(rt.state.view_of(FIRST).id, rules::TITLE);
    assert!(calls.writes().is_empty());
}

/// The form checks its workspace's id again at the Add press, against the
/// registry as last read: a workspace gone since the form opened takes no
/// project.
#[test]
fn add_sends_nothing_once_the_registry_no_longer_lists_the_forms_workspace() {
    let sample = pin(SAMPLE, "list");
    let calls = Calls::default();
    let mut rt = outside(
        &calls,
        rail(vec![]),
        Some(held(&sample)),
        answering(sample.clone()),
    );
    new_project(&mut rt);
    until(&mut rt, |rt| rect_of(rt, forms::PROJECT_NAME).is_some());
    assert_eq!(opened(&rt.state), Opened::Form("wk-studio".into()));
    fill_project(&mut rt);
    rt.update(|s, _| s.data.projects.registry = Some(held(&without_studio(&sample))));
    settle(&mut rt, 2);
    press(&mut rt, "projects-button-add");
    settle(&mut rt, 4);
    assert!(calls.writes().is_empty());
    assert!(rt.state.panes.projects.form.is_some(), "the form stays");
}

/// One form at a time. While one is open, in this window or another,
/// Project… and Workspace… say why nothing opens and leave what was typed in
/// it; so does a workspace picked in a question asked before the form
/// opened. Workspace… opens the form that makes a workspace with its first
/// project. Neither opening, nor the question's Esc, nor cancelling changes
/// a window's rail list.
#[test]
fn an_open_form_keeps_its_typing_and_the_new_menu_says_why() {
    let calls = Calls::default();
    let two = listing(&[GARDEN]);
    let chosen = RailList {
        sort: Sort::Project,
        choices: Vec::new(),
    };
    let mut rt = outside(&calls, chosen.clone(), Some(held(&two)), answering(two));
    crate::windows::let_tests_open_windows();
    rt.key(KeyEvent {
        key: Key::Command('n'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(&mut rt, 2);
    let b = rt.shared_window_keys()[0].to_owned();
    let b_id = rt
        .state
        .windows
        .ids()
        .into_iter()
        .find(|&window| window != rt.state.windows.first_id())
        .expect("the second window");
    // The second window asks which workspace before any form is open.
    let studio = rt
        .with_window(&b, |window| {
            window.update(|s, tx| entry::add_project(s, None, tx));
            settle(window, 3);
            option(window, "Studio")
        })
        .expect("the second window is open")
        .expect("its question lists Studio");

    rt.update(|s, tx| entry::add_workspace(s, None, tx));
    until(&mut rt, |rt| rect_of(rt, forms::WORKSPACE_NAME).is_some());
    assert_eq!(rt.state.view_of(FIRST).id, rules::TITLE);
    assert!(top_of(&rt, "A new workspace").is_some());
    assert!(top_of(&rt, "A workspace groups projects that belong together").is_some());
    assert!(top_of(&rt, &"Its first project".to_uppercase()).is_some());
    type_name(&mut rt, forms::WORKSPACE_NAME, "Orchard");
    let kept = |s: &App| {
        let form = s.panes.projects.form.as_ref().expect("the open form");
        assert!(matches!(form.kind, FormKind::Workspace));
        assert_eq!(form.window, s.windows.first_id());
        assert_eq!(form.workspace_name.text, "Orchard");
    };
    kept(&rt.state);

    // The first window again: neither opens a second form.
    let again: [fn(&mut App, &mut Tx); 2] = [
        |s, tx| entry::add_workspace(s, None, tx),
        |s, tx| entry::add_project(s, None, tx),
    ];
    for entry_point in again {
        rt.update(|s, _| *s.windows.first_mut().page_toast = None);
        rt.update(entry_point);
        settle(&mut rt, 2);
        assert!(top_of(&rt, entry::FORM_OPEN).is_some());
        assert_eq!(
            opened(&rt.state),
            Opened::WorkspaceForm,
            "no question opens"
        );
        kept(&rt.state);
    }

    // The second window picks Studio from the question it asked before.
    let said = rt
        .with_window(&b, |window| {
            click(window, studio);
            settle(window, 4);
            top_of(window, entry::FORM_OPEN).is_some()
        })
        .expect("the second window is open");
    assert!(said, "the second window says why no form opens");
    kept(&rt.state);
    assert_ne!(rt.state.view_of(b_id).id, rules::TITLE);
    assert!(rt.state.windows.get(b_id).dialog.is_none());

    press(&mut rt, "projects-button-cancel");
    until(&mut rt, |rt| rt.state.panes.projects.form.is_none());
    // A question closed by Esc opens nothing.
    rt.with_window(&b, |window| {
        window.update(|s, tx| entry::add_project(s, None, tx));
        settle(window, 3);
        window.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        settle(window, 3);
    })
    .expect("the second window is open");
    assert!(rt.state.windows.get(b_id).dialog.is_none());
    assert!(rt.state.panes.projects.form.is_none());
    for window in [rt.state.windows.first_id(), b_id] {
        assert_eq!(*rt.state.windows.get(window).rail_list, chosen);
    }
    assert!(calls.writes().is_empty());
}
