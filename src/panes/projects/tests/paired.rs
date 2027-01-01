//! Adding a project or a workspace on a paired computer from a Projects
//! form, and changing a workspace's folder there, the way the window does
//! it: this computer's directory answered from the recorded
//! `project-computers-v1` reply, and each paired computer a `fake::Recorder`
//! that lists, browses and answers each change from the recorded
//! `paired-app-actions-v1` and `folder-browse-v1` replies, or from ones
//! made from them for the names a test types. What each computer was asked
//! is what the tests count; nothing here reaches a real computer.

use std::sync::Arc;

use alfonso_core::panes::projects::paired as words;
use alfonso_core::wire::Op::{
    self, CoreFolderBrowse, ProjectAssignWorkspace, ProjectRegister, ProjectSetWorkspaceRoot,
    ProjectsEnumerate,
};
use alfonso_core::wire::conn::{PairedError, PairedFailure};

use super::super::paired as placing;
use super::computers::{
    FLEET, SHED, SHED_BOX, WORKSHOP, WORKSHOP_BOX, Window, computer, drawn, drawn_in, enumerates,
    listing, pairing, place, workshop_listing,
};
use super::*;
use crate::screen_tests::{is_new_id, labelled};
use crate::source::reach::fake::{Asked, Recorder};

mod approval;
mod elsewhere;

const PLACEMENT: &str =
    include_str!("../../../../fixtures/paired-app-actions-v1/project-placement-v1.1.json");
const REFUSALS: &str =
    include_str!("../../../../fixtures/paired-app-actions-v1/project-placement-refusals-v1.1.json");
const PLACES: &str = include_str!("../../../../fixtures/folder-browse-v1/places.json");
const PAGE: &str = include_str!("../../../../fixtures/folder-browse-v1/folder-page.json");

/// Everything a paired computer shares for adding projects and workspaces
/// and choosing their folders.
const EVERY: [Op; 5] = [
    ProjectsEnumerate,
    ProjectRegister,
    ProjectAssignWorkspace,
    ProjectSetWorkspaceRoot,
    CoreFolderBrowse,
];

/// A folder on each kind of computer: macOS, Windows and Linux.
const FOLDERS: [&str; 3] = [
    "/Users/ada/Field Notes",
    "C:\\Users\\ada\\Field Notes",
    "/home/ada/Field Notes",
];

/// The `nth` recorded reply to `op` in `text`, as it came.
fn recorded(text: &str, op: &str, nth: usize) -> Value {
    let rows: Vec<Value> = serde_json::from_str(text).unwrap();
    rows.into_iter()
        .filter(|row| row["op"] == op)
        .nth(nth)
        .unwrap_or_else(|| panic!("a recorded {op}"))["reply"]
        .clone()
}

fn to_bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// The recorded add's reply, for the project `id` named `name` with its
/// folders `roots`, each in approval state `approval`.
fn registered(id: &str, name: &str, roots: &[&str], approval: &str) -> Vec<u8> {
    let mut reply = recorded(PLACEMENT, "register", 0);
    let result = &mut reply["result"];
    result["projectId"] = json!(id);
    result["name"] = json!(name);
    result["roots"] = json!(roots);
    // A folder that waits says why, as this computer's own adds do.
    result["folderApprovals"] = json!(
        roots
            .iter()
            .map(|root| json!({"root": root, "state": approval, "reason": "new_root"}))
            .collect::<Vec<_>>()
    );
    to_bytes(&reply)
}

/// The recorded workspace change's reply, for project `id` put in
/// workspace `workspace`.
fn assigned(id: &str, workspace: &str) -> Vec<u8> {
    let mut reply = recorded(PLACEMENT, "assign_workspace", 0);
    reply["result"]["projectId"] = json!(id);
    reply["result"]["workspaceId"] = json!(workspace);
    to_bytes(&reply)
}

/// The recorded clear of a workspace's folder, for `workspace`.
fn cleared(workspace: &str) -> Vec<u8> {
    let mut reply = recorded(PLACEMENT, "set_workspace_root", 1);
    reply["result"]["workspaceId"] = json!(workspace);
    to_bytes(&reply)
}

/// The recorded refusals of an add, as each frame came.
fn refusals() -> Vec<Vec<u8>> {
    let rows: Vec<Value> = serde_json::from_str(REFUSALS).unwrap();
    rows.iter().map(|row| to_bytes(&row["reply"])).collect()
}

/// A paired computer that lists `listing` and shares `ops`.
fn paired(listing: &Value, ops: &[Op]) -> Arc<Recorder> {
    let recorder = Recorder::new();
    recorder.reply(ProjectsEnumerate.name(), to_bytes(listing));
    recorder.offer(ops);
    recorder
}

/// The shed's own list: the sample's workspace Studio, with a folder of
/// its own there, and no projects.
fn shed_listing() -> Value {
    listing(false, &[], &[("wk-studio", Some("/srv/studio"))])
}

/// The Projects place with the workshop, which the directory lists and
/// the cards' Field is on, and the shed, which no page shows: only a form
/// that picks it reads its list.
fn window(shed: &Arc<Recorder>) -> Window {
    let workshop = computer(&workshop_listing());
    place(
        (1400., 1000.),
        FLEET,
        &[
            pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop),
            pairing(SHED, SHED_BOX, "Shed", shed),
        ],
        |_| {},
    )
}

fn writes(computer: &Recorder) -> Vec<Asked> {
    computer
        .asked()
        .into_iter()
        .filter(|asked| asked.write)
        .collect()
}

/// The row the window's Projects pane has picked.
fn cursor(w: &Window) -> Option<Pick> {
    let s = &w.rt.state;
    s.windows
        .get(s.windows.first_id())
        .panes
        .projects
        .cursor
        .clone()
}

fn pane_of(s: &App) -> u64 {
    visible(s, s.windows.first_id()).expect("the Projects pane")
}

/// "Add a project…" on Studio, without showing Studio's page, whose
/// folders would read every computer.
fn open_project_form(w: &mut Window) {
    w.rt.update(|s, tx| {
        let pane = pane_of(s);
        let add = Action::AddProject {
            workspace: "wk-studio".into(),
            name: "Studio".into(),
        };
        actions::activate(s, add, pane, tx);
    });
    w.until("the form", |rt| rect_of(rt, "projects-form").is_some());
}

fn open_workspace_form(w: &mut Window) {
    w.rt.update(|s, tx| {
        let pane = pane_of(s);
        actions::activate(s, Action::AddWorkspace, pane, tx);
    });
    w.until("the form", |rt| rect_of(rt, "projects-form").is_some());
}

fn pick(w: &mut Window, machine: Option<&str>) {
    w.rt.update(|s, tx| placing::pick_for_test(s, machine, tx));
    w.rt.frame(0.);
}

fn choices(w: &Window) -> Vec<(String, bool)> {
    placing::choice_words(&w.rt.state)
}

fn form(w: &Window) -> Option<&Form> {
    w.rt.state.panes.projects.form.as_ref()
}

/// Gives the open form's names and, when `folder` is given, the project's
/// folder as the picked computer's browser chose it; with none, ticks no
/// folder.
fn fill(w: &mut Window, workspace: Option<&str>, project: &str, folder: Option<&str>) {
    let workspace = workspace.map(str::to_owned);
    let project = project.to_owned();
    let folder = folder.map(str::to_owned);
    w.rt.update(move |s, _| {
        let form = s.panes.projects.form.as_mut().expect("the form");
        if let Some(workspace) = workspace {
            form.workspace_name = TextEdit::new(&workspace);
        }
        form.project_name = TextEdit::new(&project);
        form.no_folder = folder.is_none();
        form.project_folder = folder;
    });
    w.rt.frame(0.);
}

/// Whether the control keyed `key` is drawn and can be pressed.
fn enabled(rt: &Runtime<App>, key: &str) -> Option<bool> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .map(|element| !element.disabled)
}

/// Reads the shed's list until the form can use it.
fn read_shed(w: &mut Window) {
    w.until("the shed's list", |rt| {
        rt.state.data.project_computers.current(SHED_BOX).is_some()
            && !drawn(rt, words::READING_FOLDERS)
    });
}

fn add(w: &mut Window) {
    assert_eq!(enabled(&w.rt, "projects-button-add"), Some(true), "Add");
    crate::gate::take_authorized();
    press(&mut w.rt, "projects-button-add");
}

/// Waits until no paired change is out.
fn answered(w: &mut Window) {
    w.until("the change answered", |rt| {
        rt.state.panes.projects.paired_out.is_none() && rt.state.panes.projects.sending.is_none()
    });
}

fn retry_key(number: u64) -> String {
    Action::Retry(Target::PairedForm(SHED_BOX.into(), number)).id()
}

#[test]
fn every_form_opens_here_and_names_each_paired_computer_by_its_state() {
    let shed = paired(&shed_listing(), &EVERY);
    // A third computer that hasn't said what it shares, and a fourth whose
    // link isn't up: both are listed, neither can be picked.
    let barn = Recorder::new();
    barn.reply(ProjectsEnumerate.name(), to_bytes(&shed_listing()));
    let workshop = computer(&workshop_listing());
    let twin = Recorder::new();
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[
            pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop),
            pairing(SHED, SHED_BOX, "Shed", &shed),
            pairing(
                "barn-fingerprint",
                "dddddddddddddddddddddddddddddddd",
                "Barn",
                &barn,
            ),
            super::computers::Pairing {
                fingerprint: "attic-fingerprint",
                box_id: Some("eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee"),
                name: Some("Attic"),
                link: None,
            },
            // Two pairings with one box id: neither is told apart.
            pairing("twin-a", "ffffffffffffffffffffffffffffffff", "Twin", &twin),
            pairing("twin-b", "ffffffffffffffffffffffffffffffff", "Twin", &twin),
        ],
        |_| {},
    );
    open_workspace_form(&mut w);
    assert_eq!(
        form(&w).map(|form| form.place.clone()),
        Some(placing::Place::Here)
    );
    // The choice stands above the form's first field.
    let computer_top = rect_of(&w.rt, "projects-form-computer").expect("the choice")[1];
    let name_top = rect_of(&w.rt, forms::WORKSPACE_NAME).expect("the name")[1];
    assert!(computer_top < name_top);
    assert!(drawn(&w.rt, "Desk · This computer"));
    let expected = |shed: &str, ready: bool| {
        vec![
            ("Desk · This computer".to_owned(), true),
            ("Workshop · Can’t add projects".to_owned(), false),
            (shed.to_owned(), ready),
            ("Barn · Checking…".to_owned(), false),
            ("Attic (away)".to_owned(), false),
        ]
    };
    w.until("every computer's state", |rt| {
        placing::choice_words(&rt.state) == expected("Shed", true)
    });
    for (ops, said) in [
        (
            &[ProjectsEnumerate, ProjectRegister][..],
            "Shed · Can’t add workspaces",
        ),
        (&[ProjectsEnumerate][..], "Shed · Can’t add projects"),
        // Both writes missing say the first.
        (
            &[ProjectsEnumerate, CoreFolderBrowse][..],
            "Shed · Can’t add projects",
        ),
        (&[ProjectRegister][..], "Shed · Folders not shared"),
        (&[][..], "Shed · Folders not shared"),
    ] {
        shed.offer(ops);
        w.until(said, |rt| {
            placing::choice_words(&rt.state) == expected(said, false)
        });
    }
    // A new project needs no workspace change.
    shed.offer(&[ProjectsEnumerate, ProjectRegister]);
    press(&mut w.rt, "projects-button-cancel");
    open_project_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    // Listing the computers read no list of theirs and sent nothing.
    w.idle();
    assert_eq!(enumerates(&shed), 0);
    assert_eq!(enumerates(&barn), 0);
    assert!(writes(&shed).is_empty());
}

#[test]
fn picking_a_computer_reads_its_folders_once_and_switching_back_reads_nothing() {
    let shed = paired(&shed_listing(), &EVERY);
    let mut w = window(&shed);
    open_project_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    w.idle();
    assert_eq!(enumerates(&shed), 0, "listing it read nothing");
    shed.hold();
    pick(&mut w, Some(SHED_BOX));
    w.until("one read", |rt| {
        enumerates(&shed) == 1 && drawn(rt, words::READING_FOLDERS)
    });
    fill(&mut w, None, "Field Notes", None);
    assert_eq!(enumerates(&shed), 1);
    assert_eq!(enabled(&w.rt, "projects-button-choose"), Some(false));
    assert_eq!(enabled(&w.rt, "projects-button-add"), Some(false));
    // Back and forth before the answer: the read out serves, and one more
    // read follows it for the demand that came back.
    for machine in [None, Some(SHED_BOX), None, Some(SHED_BOX)] {
        pick(&mut w, machine);
    }
    w.idle();
    assert_eq!(enumerates(&shed), 1, "one read out at a time");
    shed.answer();
    read_shed(&mut w);
    w.idle();
    assert_eq!(enumerates(&shed), 2, "one recheck after the read out");
    assert_eq!(enabled(&w.rt, "projects-button-choose"), Some(true));
    assert_eq!(enabled(&w.rt, "projects-button-add"), Some(true));
    // Back on this computer, nothing is read.
    pick(&mut w, None);
    w.idle();
    assert_eq!(enumerates(&shed), 2);
    assert!(
        form(&w).is_some_and(|form| form.project_name.text == "Field Notes"),
        "a typed name stays"
    );
    // Cancel lets the shed go: its list and its offers.
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    assert!(
        w.rt.state
            .data
            .project_computers
            .offers()
            .any(|offered| offered == SHED)
    );
    press(&mut w.rt, "projects-button-cancel");
    w.until("the shed let go", |rt| {
        !rt.state
            .data
            .project_computers
            .offers()
            .any(|offered| offered == SHED)
            && rt.state.data.project_computers.current(SHED_BOX).is_none()
    });
    assert!(writes(&shed).is_empty());
}

#[test]
fn a_picked_computer_that_can_no_longer_be_picked_stays_picked_and_sends_nothing() {
    let shed = paired(&shed_listing(), &EVERY);
    let mut w = window(&shed);
    open_project_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    fill(&mut w, None, "Field Notes", None);
    assert_eq!(enabled(&w.rt, "projects-button-add"), Some(true));
    shed.offer(&[ProjectsEnumerate, CoreFolderBrowse]);
    w.until("the shed's state", |rt| {
        drawn(rt, "Shed · Can’t add projects")
    });
    assert_eq!(enabled(&w.rt, "projects-button-add"), Some(false));
    press(&mut w.rt, "projects-button-add");
    // Unpaired, it keeps its last label.
    w.rt.update(|s, _| {
        super::computers::pair(
            s,
            &[pairing(
                WORKSHOP,
                WORKSHOP_BOX,
                "Workshop",
                &computer(&workshop_listing()),
            )],
        )
    });
    w.until("the shed unavailable", |rt| drawn(rt, "Shed · Unavailable"));
    assert_eq!(
        choices(&w).last(),
        Some(&("Shed · Unavailable".to_owned(), false))
    );
    assert!(
        form(&w).is_some_and(|form| form
            .picked()
            .is_some_and(|picked| picked.machine == SHED_BOX)),
        "the destination never changes by itself"
    );
    w.idle();
    assert!(writes(&shed).is_empty());
}

#[test]
fn a_workspace_missing_there_blocks_add_and_keeps_the_computer_picked() {
    let shed = paired(&listing(false, &[], &[("wk-garden", None)]), &EVERY);
    let mut w = window(&shed);
    open_project_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    fill(&mut w, None, "Field Notes", None);
    w.until("the missing workspace", |rt| {
        drawn(rt, "This workspace isn’t on Shed.")
    });
    assert_eq!(enabled(&w.rt, "projects-button-add"), Some(false));
    press(&mut w.rt, "projects-button-add");
    w.idle();
    assert!(writes(&shed).is_empty());
    assert!(form(&w).is_some_and(|form| form.picked().is_some()));
}

#[test]
fn holding_add_while_the_project_name_changes_cannot_add_the_new_name() {
    let shed = paired(&shed_listing(), &EVERY);
    shed.reply(
        ProjectRegister.name(),
        registered("pj-planting-plan", "Planting Plan", &[], "approved"),
    );
    let mut w = window(&shed);
    open_project_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    fill(&mut w, None, "Watering Plan", None);
    crate::gate::take_authorized();
    let id = "projects-button-add";
    let [x, y, width, height] = rect_of(&w.rt, id).unwrap();
    let (x, y) = (x + width / 2., y + height / 2.);
    assert_eq!(enabled(&w.rt, id), Some(true));
    w.rt.pointer_down(x, y);
    fill(&mut w, None, "Planting Plan", None);
    assert_eq!(enabled(&w.rt, id), Some(true));
    w.rt.pointer_up(x, y);
    w.rt.frame(0.);
    answered(&mut w);
    assert!(
        writes(&shed).is_empty(),
        "held click sent {:?}",
        writes(&shed)
            .iter()
            .map(|asked| &asked.params)
            .collect::<Vec<_>>()
    );
    assert!(crate::gate::take_authorized().is_empty());
    w.rt.update(|s, _| *s.windows.first_mut().presses = Default::default());
    add(&mut w);
    answered(&mut w);
    assert_eq!(writes(&shed).len(), 1);
    assert_eq!(writes(&shed)[0].params["name"], "Planting Plan");
    w.rt.update(|s, _| s.show_view_keyed("Computers"));
    w.until("the creation notice gone", |rt| {
        rt.state.panes.projects.made.is_none()
    });
}

#[test]
fn without_browsing_a_project_without_a_folder_is_added_once_and_said_above_the_pane() {
    let shed = paired(&shed_listing(), &[ProjectsEnumerate, ProjectRegister]);
    shed.reply(
        ProjectRegister.name(),
        registered("pj-planting-plan", "Planting Plan", &[], "approved"),
    );
    let mut w = window(&shed);
    open_project_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    assert!(drawn(&w.rt, words::NO_BROWSING));
    assert!(drawn(&w.rt, words::KIND_LATER));
    assert_eq!(enabled(&w.rt, "projects-button-choose"), Some(false));
    fill(&mut w, None, "Planting Plan", None);
    let before = cursor(&w);
    add(&mut w);
    answered(&mut w);
    let sent = writes(&shed);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].method, ProjectRegister.name());
    let params = &sent[0].params;
    assert!(is_new_id(&params["projectId"], "pj-planting-plan"));
    assert_eq!(params["name"], "Planting Plan");
    assert_eq!(params["roots"], json!([]));
    assert_eq!(params["workspaceId"], "wk-studio");
    assert!(
        params["requestKey"]
            .as_str()
            .is_some_and(|key| !key.is_empty())
    );
    // The press let through exactly that change, named for the shed's link.
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, ProjectRegister.name());
    assert!(passed[0].target.contains(SHED), "{}", passed[0].target);
    // The form closes; the line above the pane says what was made, and no
    // local record is picked for it.
    w.until("the line above the pane", |rt| {
        drawn_in(rt, placing::MADE, "Added Planting Plan on Shed.")
    });
    assert!(form(&w).is_none());
    assert_eq!(cursor(&w), before);
    let line = rect_of(&w.rt, placing::MADE).unwrap();
    let cards = rect_of(&w.rt, "projects-list-column").unwrap();
    assert!(line[1] + line[3] <= cards[1] + 0.5, "above the cards");
    // This computer comes to list a project of the same id, unrelated:
    // its card is left alone, unpicked, with nothing said on it.
    let mine = listing(
        true,
        &[("pj-planting-plan", "Seed Bank", "/Users/ada/seeds")],
        &[],
    );
    w.rt.update(move |s, _| {
        s.data.projects.registry =
            Some(alfonso_core::wire::projects::listing(&to_bytes(&mine)).unwrap());
    });
    w.until("the local namesake", |rt| {
        rect_of(rt, "projects-project:pj-planting-plan").is_some()
    });
    assert_eq!(cursor(&w), before);
    assert!(w.rt.state.panes.projects.feedback.is_empty());
    assert!(drawn_in(
        &w.rt,
        placing::MADE,
        "Added Planting Plan on Shed."
    ));
    // Another window never shows the line about the added project.
    w.rt.update(|s, _| s.open_test_window("b"));
    w.rt.frame(0.);
    let first = w.rt.state.windows.first_id();
    assert!(
        w.rt.state
            .panes
            .projects
            .made
            .as_ref()
            .is_some_and(|made| made.window == first)
    );
    // A list read of this computer leaves it; the next pick clears it.
    w.rt.update(|s, _| s.data.projects.refresh_due = true);
    w.idle();
    assert!(drawn(&w.rt, "Added Planting Plan on Shed."));
    w.show(Pick::Project("pj-atlas".into()));
    w.until("the line cleared", |rt| {
        rect_of(rt, placing::MADE).is_none()
    });
}

#[test]
fn without_setting_a_folder_a_workspace_is_still_made_without_one() {
    let shed = paired(
        &shed_listing(),
        &[
            ProjectsEnumerate,
            ProjectRegister,
            ProjectAssignWorkspace,
            CoreFolderBrowse,
        ],
    );
    shed.reply(
        ProjectRegister.name(),
        registered("pj-planner", "planner", &[], "approved"),
    );
    shed.reply(
        ProjectAssignWorkspace.name(),
        assigned("pj-planner", "wk-garden"),
    );
    let mut w = window(&shed);
    open_workspace_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    assert!(drawn(&w.rt, words::NO_WORKSPACE_FOLDER));
    assert_eq!(
        enabled(&w.rt, "projects-button-choose-workspace"),
        Some(false)
    );
    assert_eq!(enabled(&w.rt, "projects-button-choose"), Some(true));
    fill(&mut w, Some("Garden"), "planner", None);
    add(&mut w);
    answered(&mut w);
    let sent: Vec<String> = writes(&shed)
        .into_iter()
        .map(|asked| asked.method)
        .collect();
    assert_eq!(
        sent,
        [ProjectRegister.name(), ProjectAssignWorkspace.name()]
    );
    let assignment = &writes(&shed)[1].params;
    assert!(is_new_id(&assignment["workspaceId"], "wk-garden"));
    assert_eq!(assignment["workspaceName"], "Garden");
    w.until("the workspace made", |rt| {
        drawn_in(
            rt,
            placing::MADE,
            "Added workspace Garden with planner on Shed.",
        )
    });
    // Opening a form clears the line.
    open_project_form(&mut w);
    assert!(rect_of(&w.rt, placing::MADE).is_none());
}

/// The shed's first page and one folder, as recorded but for the folder:
/// `path` named `name`, listed whole.
fn browsing(shed: &Recorder, path: &str, name: &str) {
    let mut page = serde_json::from_str::<Value>(PAGE).unwrap()["reply"].clone();
    page["result"]["path"] = json!(path);
    page["result"]["name"] = json!(name);
    page["result"]["folders"] = json!([]);
    page["result"]["next_cursor"] = Value::Null;
    page["result"]["total"] = json!(0);
    shed.reply_when(
        CoreFolderBrowse.name(),
        json!({ "path": path }),
        to_bytes(&page),
    );
    let mut places = serde_json::from_str::<Value>(PLACES).unwrap()["reply"].clone();
    places["result"]["places"][0]["path"] = json!(path);
    shed.reply_when(CoreFolderBrowse.name(), json!({}), to_bytes(&places));
}

#[test]
fn the_browser_names_the_computer_and_hands_back_its_folder_byte_for_byte() {
    for path in ["/Users/ada/Projects", "C:\\Projects", "/home/ada/Projects"] {
        let shed = paired(&shed_listing(), &EVERY);
        browsing(&shed, path, "Projects");
        let mut w = window(&shed);
        open_project_form(&mut w);
        w.until("the shed pickable", |rt| {
            placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
        });
        pick(&mut w, Some(SHED_BOX));
        read_shed(&mut w);
        press(&mut w.rt, "projects-button-choose");
        w.until("the browser's first page", |rt| {
            let first = rt.state.windows.first_id();
            browse::shown(&rt.state, first).is_some() && drawn(rt, "Home")
        });
        let first = w.rt.state.windows.first_id();
        let (title, purpose, _) = browse::shown(&w.rt.state, first).unwrap();
        assert_eq!(title, "Choose a folder on Shed");
        assert_eq!(purpose, "New project in Studio");
        assert!(drawn(&w.rt, "Choose a folder on Shed"));
        // It offers no other computer.
        assert!(!drawn(&w.rt, "Workshop"));
        let opened = path.to_owned();
        w.rt.update(move |s, _| {
            let first = s.windows.first_id();
            assert!(browse::press_row_for_test(s, first, &opened));
        });
        w.until("the folder listed whole", |rt| {
            browse::shown(&rt.state, first).and_then(|shown| shown.2) == Some(path.to_owned())
        });
        w.rt.update(browse::choose_for_test);
        w.rt.frame(0.);
        let held = form(&w).expect("the form");
        assert_eq!(held.project_folder.as_deref(), Some(path), "byte for byte");
        assert_eq!(held.project_name.text, "Projects", "the browse name");
        assert_eq!(held.git, None, "a paired folder is never looked into here");
        assert!(
            browse::shown(&w.rt.state, first).is_none(),
            "the browser closed"
        );
        // Another computer clears the folder and the name it gave.
        pick(&mut w, None);
        let held = form(&w).unwrap();
        assert_eq!(held.project_folder, None);
        assert_eq!(held.project_name.text, "");
        assert!(writes(&shed).is_empty(), "browsing writes nothing");
    }
}

#[test]
fn a_paired_windows_project_cannot_choose_a_git_subfolder() {
    let path = r"C:\Projects\Atlas\.GIT\objects";
    let shed = paired(&shed_listing(), &EVERY);
    browsing(&shed, path, "objects");
    let mut w = window(&shed);
    open_project_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    press(&mut w.rt, "projects-button-choose");
    w.until("the browser's first page", |rt| drawn(rt, "Home"));
    w.rt.update(move |s, _| {
        let first = s.windows.first_id();
        assert!(browse::press_row_for_test(s, first, path));
    });
    w.until("Git's own folder is refused", |rt| {
        drawn(
            rt,
            "This is Git’s own folder. Choose the folder that it is in.",
        )
    });
    w.rt.update(browse::choose_for_test);
    assert!(form(&w).unwrap().project_folder.is_none());
    assert!(writes(&shed).is_empty());
}

#[test]
fn a_typed_name_survives_another_computer_and_each_folder_says_what_it_is_for() {
    let shed = paired(&shed_listing(), &EVERY);
    browsing(&shed, "/srv/garden", "garden");
    let mut w = window(&shed);
    open_workspace_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    let first = w.rt.state.windows.first_id();
    press(&mut w.rt, "projects-button-choose-workspace");
    w.until("the browser", |rt| {
        browse::shown(&rt.state, first).is_some()
    });
    assert_eq!(
        browse::shown(&w.rt.state, first).unwrap().1,
        "Folder for the new workspace"
    );
    press(&mut w.rt, "projects-browse-cancel");
    w.until("the browser closed", |rt| {
        browse::shown(&rt.state, first).is_none()
    });
    fill(&mut w, Some("Garden"), "mine", None);
    press(&mut w.rt, "projects-button-choose");
    w.until("the browser", |rt| {
        browse::shown(&rt.state, first).is_some()
    });
    assert_eq!(
        browse::shown(&w.rt.state, first).unwrap().1,
        "First project in Garden"
    );
    w.rt.update(|s, _| {
        let first = s.windows.first_id();
        assert!(browse::press_row_for_test(s, first, "/srv/garden"));
    });
    w.until("the folder", |rt| {
        browse::shown(&rt.state, first).and_then(|shown| shown.2) == Some("/srv/garden".into())
    });
    w.rt.update(browse::choose_for_test);
    w.rt.frame(0.);
    let held = form(&w).unwrap();
    assert_eq!(held.project_folder.as_deref(), Some("/srv/garden"));
    assert_eq!(
        held.project_name.text, "mine",
        "a typed name isn't replaced"
    );
    pick(&mut w, None);
    let held = form(&w).unwrap();
    assert_eq!(held.project_folder, None);
    assert_eq!(held.project_name.text, "mine");
    assert_eq!(held.workspace_name.text, "Garden");
}

#[test]
fn a_first_step_refused_says_why_once_and_leaves_the_form_editable() {
    for (frame, (folder, reason)) in refusals().into_iter().zip(FOLDERS.into_iter().zip([
        "Verifying it\u{2019}s you didn\u{2019}t complete.",
        "Set up approvals for Shed in Computers.",
        "This change isn’t allowed from here.",
    ])) {
        let shed = paired(&shed_listing(), &EVERY);
        shed.refuse_when(ProjectRegister.name(), json!({}), &frame);
        let mut w = window(&shed);
        open_project_form(&mut w);
        w.until("the shed pickable", |rt| {
            placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
        });
        pick(&mut w, Some(SHED_BOX));
        read_shed(&mut w);
        fill(&mut w, None, "Field Notes", Some(folder));
        let before = cursor(&w);
        add(&mut w);
        answered(&mut w);
        let said = format!("Couldn’t add Field Notes on Shed. {reason}");
        w.until(&said, |rt| drawn_in(rt, "projects-form", &said));
        let sent = writes(&shed);
        assert_eq!(sent.len(), 1, "one attempt, never again by itself");
        assert_eq!(sent[0].params["roots"], json!([folder]), "byte for byte");
        // Nothing was made: the form is as it was, with Add and no Try again.
        let held = form(&w).unwrap();
        assert!(held.plan.is_none());
        assert_eq!(held.project_folder.as_deref(), Some(folder));
        assert_eq!(enabled(&w.rt, "projects-button-add"), Some(true));
        assert!(rect_of(&w.rt, &retry_key(held.number)).is_none());
        assert!(rect_of(&w.rt, forms::PROJECT_NAME).is_some(), "editable");
        assert!(rect_of(&w.rt, placing::MADE).is_none());
        assert_eq!(cursor(&w), before);
        w.idle();
        assert_eq!(writes(&shed).len(), 1);
    }
}

#[test]
fn a_step_refused_after_the_add_keeps_the_rest_for_try_again_with_the_same_requests() {
    for folder in FOLDERS {
        let shed = paired(&shed_listing(), &EVERY);
        shed.reply(
            ProjectRegister.name(),
            registered("pj-planner", "planner", &[folder], "unapproved"),
        );
        let declined = &refusals()[0];
        shed.refuse_when(ProjectAssignWorkspace.name(), json!({}), declined);
        let mut w = window(&shed);
        open_workspace_form(&mut w);
        w.until("the shed pickable", |rt| {
            placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
        });
        pick(&mut w, Some(SHED_BOX));
        read_shed(&mut w);
        fill(&mut w, Some("Garden"), "planner", Some(folder));
        add(&mut w);
        answered(&mut w);
        let said = "Added planner on Shed. Couldn’t create workspace Garden on Shed. \
                    Verifying it\u{2019}s you didn\u{2019}t complete.";
        w.until(said, |rt| drawn_in(rt, "projects-form", said));
        assert_eq!(writes(&shed).len(), 2);
        let number = form(&w).unwrap().number;
        // Cancel and Try again only: no Add, the fields fixed, and the
        // computer can no longer change.
        assert!(rect_of(&w.rt, "projects-button-add").is_none());
        assert!(rect_of(&w.rt, forms::PROJECT_NAME).is_none());
        assert!(rect_of(&w.rt, "projects-button-computer").is_none());
        assert!(drawn(&w.rt, "Shed"));
        // What is left is said under the buttons: the form no longer says
        // what its Add would do.
        assert!(!drawn(&w.rt, &workspace_note("Shed")));
        pick(&mut w, None);
        assert!(form(&w).unwrap().picked().is_some(), "the pick stays");
        // Try again waits for the list read after the outcome.
        w.until("Try again", |rt| {
            enabled(rt, &retry_key(number)) == Some(true)
        });
        shed.replace_answer(
            ProjectAssignWorkspace.name(),
            json!({}),
            Ok(assigned("pj-planner", "wk-garden")),
        );
        crate::gate::take_authorized();
        press(&mut w.rt, &retry_key(number));
        answered(&mut w);
        let sent = writes(&shed);
        assert_eq!(sent.len(), 3, "only the remaining step");
        assert_eq!(sent[2].method, ProjectAssignWorkspace.name());
        assert_eq!(sent[2].params, sent[1].params, "the same body and key");
        assert_eq!(crate::gate::take_authorized().len(), 1);
        // What the paired add said of its folder's approval belongs to that
        // computer, never to this computer's folders.
        assert!(w.rt.state.data.projects.facts.folder_reasons.is_empty());
        // The add's reply said its folder waits for approval there.
        w.until("the workspace made", |rt| {
            drawn_in(
                rt,
                placing::MADE,
                "Added workspace Garden with planner on Shed. \
                 The folder still needs approval on Shed.",
            )
        });
    }
}

/// An answer that never came back.
fn lost() -> Result<Vec<u8>, PairedError> {
    Err(PairedError::Failed(PairedFailure::CannotBeReached))
}

#[test]
fn a_lost_add_is_sent_again_only_as_it_was_and_only_once_the_list_was_read() {
    let shed = paired(&shed_listing(), &EVERY);
    shed.answer_when(ProjectRegister.name(), json!({}), lost());
    let mut w = window(&shed);
    open_project_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    fill(&mut w, None, "Field Notes", Some(FOLDERS[1]));
    let reads = enumerates(&shed);
    add(&mut w);
    answered(&mut w);
    let said = "Shed didn’t confirm whether Field Notes was added.";
    w.until(said, |rt| drawn_in(rt, "projects-form", said));
    let number = form(&w).unwrap().number;
    // The list is read again, once, and the add isn't sent by itself.
    w.until("Try again", |rt| {
        enabled(rt, &retry_key(number)) == Some(true)
    });
    w.idle();
    assert_eq!(enumerates(&shed), reads + 1);
    assert_eq!(writes(&shed).len(), 1);
    shed.replace_answer(
        ProjectRegister.name(),
        json!({}),
        Ok(registered(
            "pj-field-notes",
            "Field Notes",
            &[FOLDERS[1]],
            "approved",
        )),
    );
    press(&mut w.rt, &retry_key(number));
    answered(&mut w);
    let sent = writes(&shed);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].params, sent[0].params, "the same body and key");
    w.until("added", |rt| {
        drawn_in(rt, placing::MADE, "Added Field Notes on Shed.")
    });
}

#[test]
fn a_lost_add_whose_list_shows_other_details_offers_cancel_alone() {
    let shed = paired(&shed_listing(), &EVERY);
    shed.answer_when(ProjectRegister.name(), json!({}), lost());
    let mut w = window(&shed);
    open_project_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    fill(&mut w, None, "Field Notes", Some(FOLDERS[2]));
    // The read after the outcome finds the project under another name.
    shed.replace_reply_when(
        ProjectsEnumerate.name(),
        json!({}),
        &to_bytes(&listing(
            false,
            &[("pj-field-notes", "Field Journal", FOLDERS[2])],
            &[("wk-studio", Some("/srv/studio"))],
        )),
    );
    add(&mut w);
    answered(&mut w);
    let said = "Shed didn’t confirm whether Field Notes was added. \
                This project has different details on Shed. Cancel and check the project.";
    w.until(said, |rt| drawn_in(rt, "projects-form", said));
    let number = form(&w).unwrap().number;
    assert!(rect_of(&w.rt, &retry_key(number)).is_none());
    assert_eq!(enabled(&w.rt, "projects-button-cancel"), Some(true));
    w.idle();
    assert_eq!(writes(&shed).len(), 1);
}

#[test]
fn a_reconnect_keeps_the_rest_but_a_withdrawal_ends_it_for_good() {
    let shed = paired(&shed_listing(), &EVERY);
    shed.reply(
        ProjectRegister.name(),
        registered("pj-planner", "planner", &[], "approved"),
    );
    shed.answer_when(ProjectAssignWorkspace.name(), json!({}), lost());
    let mut w = window(&shed);
    open_workspace_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    fill(&mut w, Some("Garden"), "planner", None);
    add(&mut w);
    answered(&mut w);
    let lost_words = "Added planner on Shed. \
                      Shed didn’t confirm whether workspace Garden was created.";
    w.until(lost_words, |rt| drawn_in(rt, "projects-form", lost_words));
    let number = form(&w).unwrap().number;
    w.until("Try again", |rt| {
        enabled(rt, &retry_key(number)) == Some(true)
    });
    // The same pairing reconnecting keeps what is left to send.
    shed.replace_session();
    w.until("Try again after the reconnect", |rt| {
        enabled(rt, &retry_key(number)) == Some(true)
            && rt.state.data.project_computers.current(SHED_BOX).is_some()
    });
    assert!(
        form(&w)
            .and_then(|form| form.plan.as_ref())
            .is_some_and(|plan| !plan.ended)
    );
    // The workspace change withdrawn: what is left can't be sent.
    shed.offer(&[ProjectsEnumerate, ProjectRegister, CoreFolderBrowse]);
    let ended = format!(
        "{lost_words} This change can’t continue on Shed. Cancel and check what was added."
    );
    w.until(&ended, |rt| drawn_in(rt, "projects-form", &ended));
    assert!(rect_of(&w.rt, &retry_key(number)).is_none());
    // Offered again, it stays ended.
    shed.offer(&EVERY);
    w.idle();
    assert!(drawn_in(&w.rt, "projects-form", &ended));
    assert!(rect_of(&w.rt, &retry_key(number)).is_none());
    assert_eq!(writes(&shed).len(), 2);
}

#[test]
fn a_change_whose_form_went_mid_way_sends_no_later_step_and_says_nothing() {
    let shed = paired(&shed_listing(), &EVERY);
    shed.reply(
        ProjectRegister.name(),
        registered("pj-planner", "planner", &[], "approved"),
    );
    shed.reply(
        ProjectAssignWorkspace.name(),
        assigned("pj-planner", "wk-garden"),
    );
    let mut w = window(&shed);
    open_workspace_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    fill(&mut w, Some("Garden"), "planner", None);
    shed.hold_changes();
    add(&mut w);
    w.until("the add held on its way", |_| shed.changes_waiting() > 0);
    // The form goes, as it does with its window.
    w.rt.update(|s, _| s.panes.projects.form = None);
    shed.release_changes();
    answered(&mut w);
    w.idle();
    let sent: Vec<String> = writes(&shed)
        .into_iter()
        .map(|asked| asked.method)
        .collect();
    assert_eq!(sent, [ProjectRegister.name()], "no later step");
    assert!(w.rt.state.panes.projects.feedback.is_empty());
    assert!(w.rt.state.panes.projects.made.is_none());
    open_workspace_form(&mut w);
    assert!(!drawn(&w.rt, "Added planner on Shed."));
}

#[test]
fn a_step_withdrawn_before_it_leaves_sends_nothing_and_says_so() {
    // The add itself withdrawn, then, for a new workspace, the step after
    // it: the add needs every later step shared too.
    for (workspace, left) in [
        (false, &[ProjectsEnumerate, CoreFolderBrowse][..]),
        (
            true,
            &[ProjectsEnumerate, ProjectRegister, CoreFolderBrowse][..],
        ),
    ] {
        let shed = paired(&shed_listing(), &EVERY);
        let mut w = window(&shed);
        if workspace {
            open_workspace_form(&mut w);
        } else {
            open_project_form(&mut w);
        }
        w.until("the shed pickable", |rt| {
            placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
        });
        pick(&mut w, Some(SHED_BOX));
        read_shed(&mut w);
        let named = workspace.then_some("Garden");
        fill(&mut w, named, "Field Notes", Some(FOLDERS[0]));
        shed.hold_changes();
        add(&mut w);
        w.until("the add held on its way", |_| shed.changes_waiting() > 0);
        shed.offer(left);
        shed.release_changes();
        answered(&mut w);
        let said = "Couldn’t send the change to Shed.";
        w.until(said, |rt| drawn_in(rt, "projects-form", said));
        assert!(writes(&shed).is_empty(), "zero dispatches");
        assert!(form(&w).is_some_and(|form| form.plan.is_none()));
        assert_eq!(cursor(&w), None);
    }
}

#[test]
fn closing_a_form_lets_its_computers_go_but_keeps_what_details_watch() {
    let shed = paired(&shed_listing(), &EVERY);
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[
            pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop),
            pairing(SHED, SHED_BOX, "Shed", &shed),
        ],
        |s| {
            // Atlas's head is held on the shed.
            let there =
                crate::source::reach::tests::elsewhere(super::computers::MIRA, SHED_BOX, "Shed");
            s.data
                .places
                .by_agent
                .insert(super::computers::MIRA.into(), there);
        },
    );
    let watched = |rt: &Runtime<App>| rt.state.data.details_actions.offers.watched();
    open_project_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    // Its head's details open over the form: Details needs the shed too.
    w.rt.update(|s, tx| crate::dialog::details::open(s, super::computers::MIRA, tx));
    w.until("the details", |rt| watched(rt).contains(SHED));
    w.rt.update(|s, tx| {
        let pane = pane_of(s);
        actions::activate(s, Action::CancelForm, pane, tx);
    });
    w.until("the form's demand gone", |rt| {
        rt.state.panes.projects.form.is_none()
            && !rt
                .state
                .data
                .project_computers
                .offers()
                .any(|offered| offered == SHED)
            && rt.state.data.project_computers.current(SHED_BOX).is_none()
    });
    w.idle();
    assert!(
        watched(&w.rt).contains(SHED),
        "Details keeps the shed's offers"
    );
}

#[test]
fn a_change_answered_after_its_form_went_reads_that_computer_only_while_it_is_needed() {
    let shed = paired(&shed_listing(), &EVERY);
    shed.reply(
        ProjectRegister.name(),
        registered("pj-planting-plan", "Planting Plan", &[], "approved"),
    );
    let mut w = window(&shed);
    open_project_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    fill(&mut w, None, "Planting Plan", None);
    let reads = enumerates(&shed);
    add(&mut w);
    answered(&mut w);
    w.until("added", |rt| rect_of(rt, placing::MADE).is_some());
    w.idle();
    // Nothing needs the shed once its form went: it isn't read for it.
    assert_eq!(enumerates(&shed), reads);
}

#[test]
fn a_press_to_add_cannot_cross_sessions_with_the_same_catalog_number() {
    let shed = paired(&shed_listing(), &EVERY);
    shed.reply(
        ProjectRegister.name(),
        registered("pj-planner", "planner", &[], "approved"),
    );
    let mut w = window(&shed);
    open_project_form(&mut w);
    w.until("Shed can be selected", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    fill(&mut w, None, "planner", None);
    let reads = enumerates(&shed);
    let id = "projects-button-add";
    assert_eq!(enabled(&w.rt, id), Some(true));
    crate::gate::take_authorized();
    let at = hold(&mut w, id);
    shed.replace_session();
    w.until("a fresh list and Add enabled again", |rt| {
        enumerates(&shed) > reads
            && rt.state.data.project_computers.current(SHED_BOX).is_some()
            && enabled(rt, id) == Some(true)
    });
    release(&mut w, at);
    w.idle();
    assert!(writes(&shed).is_empty(), "the old press added the project");
    assert!(crate::gate::take_authorized().is_empty());
    add(&mut w);
    answered(&mut w);
    assert_eq!(writes(&shed).len(), 1);
    assert_eq!(writes(&shed)[0].params["name"], "planner");
}

#[test]
fn a_press_to_clear_cannot_cross_a_reconnection_even_when_the_path_returns() {
    let shed = paired(
        &shed_listing(),
        &[ProjectsEnumerate, ProjectSetWorkspaceRoot],
    );
    shed.reply(ProjectSetWorkspaceRoot.name(), cleared("wk-studio"));
    let mut w = window(&shed);
    w.show(Pick::Workspace("wk-studio".into()));
    let change = Action::PeerFolderMenu {
        machine: SHED_BOX.into(),
        workspace: "wk-studio".into(),
    }
    .id();
    w.until("Change on Shed", |rt| rect_of(rt, &change).is_some());
    press(&mut w.rt, &change);
    let clear = labelled(&w.rt, rules::NO_FOLDER).unwrap();
    click(&mut w.rt, clear);
    w.until("the review", |rt| drawn(rt, words::USE_NONE));
    let key = Action::FolderReviewUse(0).id();
    let reads = enumerates(&shed);
    crate::gate::take_authorized();
    let at = hold(&mut w, &key);
    shed.replace_session();
    w.until("the same folder over a new connection", |rt| {
        enumerates(&shed) > reads
            && rt.state.data.project_computers.current(SHED_BOX).is_some()
            && drawn(rt, "/srv/studio")
    });
    release(&mut w, at);
    w.idle();
    assert!(writes(&shed).is_empty(), "the old press cleared the folder");
    assert!(crate::gate::take_authorized().is_empty());
    press(&mut w.rt, &key);
    answered(&mut w);
    assert_eq!(writes(&shed).len(), 1);
    assert_eq!(writes(&shed)[0].params["workspaceId"], "wk-studio");
}

#[test]
fn a_paired_workspace_folder_is_cleared_only_from_a_review_of_what_its_list_still_says() {
    let shed = paired(
        &shed_listing(),
        &[ProjectsEnumerate, ProjectSetWorkspaceRoot],
    );
    shed.reply(ProjectSetWorkspaceRoot.name(), cleared("wk-studio"));
    let mut w = window(&shed);
    w.show(Pick::Workspace("wk-studio".into()));
    let change = Action::PeerFolderMenu {
        machine: SHED_BOX.into(),
        workspace: "wk-studio".into(),
    }
    .id();
    w.until("the shed's Change…", |rt| rect_of(rt, &change).is_some());
    assert!(drawn(&w.rt, "/srv/studio"));
    // Without browsing, Change… still clears.
    press(&mut w.rt, &change);
    let clear = labelled(&w.rt, rules::NO_FOLDER).expect("No folder");
    click(&mut w.rt, clear);
    w.until("the review", |rt| drawn(rt, words::USE_NONE));
    assert!(drawn(&w.rt, words::CLEAR_NOTE));
    // The shed's folder changes before the last press.
    shed.replace_reply_when(
        ProjectsEnumerate.name(),
        json!({}),
        &to_bytes(&listing(false, &[], &[("wk-studio", Some("/srv/other"))])),
    );
    shed.replace_session();
    w.until("the new folder listed", |rt| drawn(rt, "/srv/other"));
    press(&mut w.rt, &Action::FolderReviewUse(0).id());
    w.until("the review refused", |rt| {
        drawn(rt, "The folder on Shed changed. Review it again.")
    });
    assert!(!drawn(&w.rt, words::USE_NONE), "a new review is needed");
    assert!(writes(&shed).is_empty(), "zero calls");
    // A fresh review of what it lists now goes.
    press(&mut w.rt, &change);
    let clear = labelled(&w.rt, rules::NO_FOLDER).expect("No folder");
    click(&mut w.rt, clear);
    w.until("the review", |rt| drawn(rt, words::USE_NONE));
    crate::gate::take_authorized();
    press(&mut w.rt, &Action::FolderReviewUse(0).id());
    answered(&mut w);
    w.until("cleared", |rt| {
        drawn(rt, "Cleared the folder for Studio on Shed.")
    });
    let sent = writes(&shed);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].method, ProjectSetWorkspaceRoot.name());
    assert_eq!(sent[0].params["root"], Value::Null);
    assert_eq!(sent[0].params["workspaceId"], "wk-studio");
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn an_explicitly_folderless_workspace_there_is_changed_only_when_it_can_be_browsed() {
    let shed = paired(
        &listing(false, &[], &[("wk-studio", None)]),
        &[ProjectsEnumerate, ProjectSetWorkspaceRoot],
    );
    let mut w = window(&shed);
    w.show(Pick::Workspace("wk-studio".into()));
    w.until("no workspace folder there", |rt| {
        drawn(rt, "No workspace folder on this computer")
    });
    let change = Action::PeerFolderMenu {
        machine: SHED_BOX.into(),
        workspace: "wk-studio".into(),
    }
    .id();
    assert!(rect_of(&w.rt, &change).is_none());
    shed.offer(&[ProjectsEnumerate, ProjectSetWorkspaceRoot, CoreFolderBrowse]);
    w.until("the shed's Change…", |rt| rect_of(rt, &change).is_some());
}

#[test]
fn a_window_a_script_drives_sends_nothing_to_a_paired_computer() {
    let shed = paired(&shed_listing(), &EVERY);
    let mut w = window(&shed);
    open_project_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    fill(&mut w, None, "Field Notes", None);
    w.rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut w.rt, "projects-button-add");
    w.idle();
    assert!(writes(&shed).is_empty());
    assert!(w.rt.state.panes.projects.sending.is_none());
    assert!(form(&w).is_some_and(|form| form.plan.is_none()));
}

/// Presses the control keyed `key` and keeps the pointer down on it.
fn hold(w: &mut Window, key: &str) -> (f32, f32) {
    let [x, y, width, height] = rect_of(&w.rt, key).unwrap_or_else(|| panic!("no {key}"));
    let (x, y) = (x + width / 2., y + height / 2.);
    w.rt.pointer_down(x, y);
    (x, y)
}

/// Lets go of the pointer held at `at`, and forgets the clicks made so far
/// so the next press is a press of its own.
fn release(w: &mut Window, (x, y): (f32, f32)) {
    w.rt.pointer_up(x, y);
    w.rt.frame(0.);
    w.rt.update(|s, _| *s.windows.first_mut().presses = Default::default());
}

#[test]
fn holding_try_again_while_the_offers_change_sends_nothing_until_a_fresh_press() {
    let shed = paired(&shed_listing(), &EVERY);
    shed.reply(
        ProjectRegister.name(),
        registered("pj-planner", "planner", &[], "approved"),
    );
    shed.answer_when(ProjectAssignWorkspace.name(), json!({}), lost());
    let mut w = window(&shed);
    open_workspace_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    fill(&mut w, Some("Garden"), "planner", None);
    add(&mut w);
    answered(&mut w);
    let number = form(&w).unwrap().number;
    w.until("Try again", |rt| {
        enabled(rt, &retry_key(number)) == Some(true)
    });
    shed.replace_answer(
        ProjectAssignWorkspace.name(),
        json!({}),
        Ok(assigned("pj-planner", "wk-garden")),
    );
    crate::gate::take_authorized();
    let held = hold(&mut w, &retry_key(number));
    // The shed says again what it shares, the same as before: what the
    // press was drawn for changed under it.
    shed.offer(&EVERY);
    w.until("the offers seen again", |rt| {
        enabled(rt, &retry_key(number)) == Some(true)
            && rt.state.panes.projects.form.as_ref().is_some_and(|form| {
                form.review != 0
                    && rect_of(rt, &format!("projects-review-{number}-{}", form.review)).is_some()
            })
    });
    release(&mut w, held);
    w.idle();
    assert_eq!(writes(&shed).len(), 2, "the held press sent nothing");
    assert!(crate::gate::take_authorized().is_empty());
    // A fresh press sends the remaining step as it was.
    press(&mut w.rt, &retry_key(number));
    answered(&mut w);
    let sent = writes(&shed);
    assert_eq!(sent.len(), 3);
    assert_eq!(sent[2].params, sent[1].params);
    w.until("made", |rt| rect_of(rt, placing::MADE).is_some());
}

#[test]
fn a_press_drawn_for_another_change_or_a_hidden_or_covered_form_sends_nothing() {
    let shed = paired(&shed_listing(), &EVERY);
    browsing(&shed, "/srv/field", "field");
    shed.reply(
        ProjectRegister.name(),
        registered("pj-field-notes", "Field Notes", &[], "approved"),
    );
    let mut w = window(&shed);
    open_project_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    fill(&mut w, None, "Field Notes", None);
    let drawn = form(&w).unwrap().review;
    // Drawn before the name changed.
    fill(&mut w, None, "Field Journal", None);
    w.rt.update(move |s, tx| {
        let pane = pane_of(s);
        actions::activate(s, Action::SubmitForm(drawn), pane, tx);
    });
    w.idle();
    assert!(writes(&shed).is_empty(), "a press for an earlier change");
    // Covered by the shed's folder browser.
    press(&mut w.rt, "projects-button-choose");
    let first = w.rt.state.windows.first_id();
    w.until("the browser", |rt| {
        browse::shown(&rt.state, first).is_some()
    });
    let now = form(&w).unwrap().review;
    w.rt.update(move |s, tx| {
        let pane = pane_of(s);
        actions::activate(s, Action::SubmitForm(now), pane, tx);
    });
    w.idle();
    assert!(writes(&shed).is_empty(), "a press under a dialog");
    press(&mut w.rt, "projects-browse-cancel");
    w.until("the browser closed", |rt| {
        browse::shown(&rt.state, first).is_none()
    });
    // The place out of sight, its form kept.
    let pane = pane_of(&w.rt.state);
    w.rt.update(|s, _| s.show_view_keyed("Computers"));
    w.idle();
    let now = form(&w).unwrap().review;
    w.rt.update(move |s, tx| actions::activate(s, Action::SubmitForm(now), pane, tx));
    w.idle();
    assert!(writes(&shed).is_empty(), "a press for a hidden form");
    w.rt.update(|s, _| s.show_view_keyed(rules::TITLE));
    w.until("the form again", |rt| {
        rect_of(rt, "projects-form").is_some()
    });
    add(&mut w);
    answered(&mut w);
    assert_eq!(writes(&shed).len(), 1);
    assert_eq!(writes(&shed)[0].params["name"], "Field Journal");
}

#[test]
fn a_folder_chosen_on_a_paired_computer_goes_when_its_offers_are_withdrawn_and_given_back() {
    let shed = paired(&shed_listing(), &EVERY);
    browsing(&shed, "C:\\Projects", "Projects");
    let mut w = window(&shed);
    open_project_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    press(&mut w.rt, "projects-button-choose");
    let first = w.rt.state.windows.first_id();
    w.until("the first page", |rt| {
        browse::shown(&rt.state, first).is_some() && drawn(rt, "Home")
    });
    w.rt.update(|s, _| {
        let first = s.windows.first_id();
        assert!(browse::press_row_for_test(s, first, "C:\\Projects"));
    });
    w.until("the folder", |rt| {
        browse::shown(&rt.state, first).and_then(|shown| shown.2) == Some("C:\\Projects".into())
    });
    w.rt.update(browse::choose_for_test);
    w.rt.frame(0.);
    assert_eq!(
        form(&w).unwrap().project_folder.as_deref(),
        Some("C:\\Projects")
    );
    let link =
        w.rt.state
            .data
            .computer_bindings
            .get(SHED)
            .map(|link| link.number);
    // Browsing withdrawn and given back on the same link.
    shed.offer(&[
        ProjectsEnumerate,
        ProjectRegister,
        ProjectAssignWorkspace,
        ProjectSetWorkspaceRoot,
    ]);
    shed.offer(&EVERY);
    w.until("the folder dropped", |rt| {
        rt.state
            .panes
            .projects
            .form
            .as_ref()
            .is_some_and(|form| form.project_folder.is_none())
    });
    assert_eq!(
        w.rt.state
            .data
            .computer_bindings
            .get(SHED)
            .map(|link| link.number),
        link,
        "the same link"
    );
    let held = form(&w).unwrap();
    assert_eq!(held.project_name.text, "", "with the name it gave");
    assert!(held.picked().is_some());
    assert!(writes(&shed).is_empty());
}

#[test]
fn holding_the_last_folder_press_while_another_review_replaces_it_sends_nothing() {
    let shed = paired(
        &shed_listing(),
        &[ProjectsEnumerate, ProjectSetWorkspaceRoot],
    );
    shed.reply(ProjectSetWorkspaceRoot.name(), cleared("wk-studio"));
    let mut w = window(&shed);
    w.show(Pick::Workspace("wk-studio".into()));
    let change = Action::PeerFolderMenu {
        machine: SHED_BOX.into(),
        workspace: "wk-studio".into(),
    }
    .id();
    w.until("the shed's Change…", |rt| rect_of(rt, &change).is_some());
    press(&mut w.rt, &change);
    let clear = labelled(&w.rt, rules::NO_FOLDER).expect("No folder");
    click(&mut w.rt, clear);
    w.until("the review", |rt| drawn(rt, words::USE_NONE));
    w.rt.update(|s, _| *s.windows.first_mut().presses = Default::default());
    crate::gate::take_authorized();
    let use_key = Action::FolderReviewUse(0).id();
    let held = hold(&mut w, &use_key);
    // Another review of the same change takes its place.
    replace_review(&mut w);
    w.until("the review replaced", |rt| {
        rt.state
            .panes
            .projects
            .folder_review
            .as_ref()
            .is_some_and(|review| {
                rect_of(
                    rt,
                    &format!("projects-folder-review-{}", review_number(review)),
                )
                .is_some()
            })
    });
    release(&mut w, held);
    w.idle();
    assert!(writes(&shed).is_empty(), "the held press sent nothing");
    assert!(crate::gate::take_authorized().is_empty());
    press(&mut w.rt, &use_key);
    answered(&mut w);
    assert_eq!(writes(&shed).len(), 1);
    w.until("cleared", |rt| {
        drawn(rt, "Cleared the folder for Studio on Shed.")
    });
}

/// Opens a new review of clearing the shed's folder of Studio, as its
/// menu's No folder does, without a pointer.
fn replace_review(w: &mut Window) {
    w.rt.update(|s, tx| {
        let pane = pane_of(s);
        let first = s.windows.first_id();
        let on = s
            .data
            .details_actions
            .offers
            .catalog(SHED, s.data.computer_bindings.get(SHED).unwrap())
            .cloned()
            .unwrap();
        let proposed = super::super::paired_folders::Proposed {
            machine: SHED_BOX.into(),
            workspace: "wk-studio".into(),
            from: Some("/srv/studio".into()),
            to: None,
            on,
        };
        super::super::paired_folders::review(s, first, pane, proposed, tx);
    });
    w.rt.frame(0.);
}

fn review_number(review: &super::super::paired_folders::Review) -> u64 {
    super::super::paired_folders::number_of(review)
}

#[test]
fn waiting_controls_remove_a_workspace_folder_on_a_paired_computer() {
    let shed = paired(
        &shed_listing(),
        &[ProjectsEnumerate, ProjectSetWorkspaceRoot],
    );
    shed.answer_when(ProjectSetWorkspaceRoot.name(), json!({}), lost());
    let mut w = window(&shed);
    w.show(Pick::Workspace("wk-studio".into()));
    let change = Action::PeerFolderMenu {
        machine: SHED_BOX.into(),
        workspace: "wk-studio".into(),
    }
    .id();
    w.until("the shed's Change…", |rt| rect_of(rt, &change).is_some());
    press(&mut w.rt, &change);
    let clear = labelled(&w.rt, rules::NO_FOLDER).expect("No folder");
    click(&mut w.rt, clear);
    w.until("the review", |rt| drawn(rt, words::USE_NONE));
    let confirm = Action::FolderReviewUse(0).id();
    let release = crate::test_support::waiting::hold_reply(&shed, ProjectSetWorkspaceRoot.name());
    w.rt.update(|s, tx| {
        crate::test_support::gate_later(s, 1.);
        crate::ui::focus(tx, &confirm);
    });
    w.rt.frame(1.);
    let seen = crate::test_support::waiting::observe(
        &mut w.rt,
        &confirm,
        |_| !writes(&shed).is_empty(),
        |rt| {
            press(rt, &confirm);
            assert_eq!(writes(&shed).len(), 1);
            release();
        },
        |rt| {
            drawn(
                rt,
                "Shed didn’t confirm whether the folder for Studio changed.",
            )
        },
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    assert_eq!(writes(&shed).len(), 1);
}

#[test]
fn an_unanswered_folder_change_says_so_under_its_row_and_is_not_sent_again() {
    let shed = paired(
        &shed_listing(),
        &[ProjectsEnumerate, ProjectSetWorkspaceRoot],
    );
    shed.answer_when(ProjectSetWorkspaceRoot.name(), json!({}), lost());
    let mut w = window(&shed);
    w.show(Pick::Workspace("wk-studio".into()));
    let change = Action::PeerFolderMenu {
        machine: SHED_BOX.into(),
        workspace: "wk-studio".into(),
    }
    .id();
    w.until("the shed's Change…", |rt| rect_of(rt, &change).is_some());
    press(&mut w.rt, &change);
    let clear = labelled(&w.rt, rules::NO_FOLDER).expect("No folder");
    click(&mut w.rt, clear);
    w.until("the review", |rt| drawn(rt, words::USE_NONE));
    let reads = enumerates(&shed);
    press(&mut w.rt, &Action::FolderReviewUse(0).id());
    answered(&mut w);
    let said = "Shed didn’t confirm whether the folder for Studio changed.";
    w.until(said, |rt| drawn(rt, said));
    assert!(!drawn(&w.rt, words::USE_NONE), "the review closed");
    let retry = Action::Retry(Target::PairedWorkspaceFolder(
        SHED_BOX.into(),
        "wk-studio".into(),
    ))
    .id();
    assert!(rect_of(&w.rt, &retry).is_none(), "no Try again");
    // Its list is read again, once, and nothing is sent by itself.
    w.until("the list read again", |_| enumerates(&shed) == reads + 1);
    w.idle();
    assert_eq!(writes(&shed).len(), 1);
    assert_eq!(enumerates(&shed), reads + 1);
}

#[test]
fn the_keyboard_alone_opens_a_paired_folder_and_chooses_it() {
    let shed = paired(&shed_listing(), &EVERY);
    browsing(&shed, "/home/ada/Projects", "Projects");
    let mut w = window(&shed);
    open_project_form(&mut w);
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    let focused = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|element| element.focused && !element.exiting)
            .and_then(|element| element.key)
    };
    let tab = |w: &mut Window, back: bool| {
        w.rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods {
                shift: back,
                ..Mods::default()
            },
        });
        w.rt.frame(0.);
    };
    // From the name, back to the project folder's Choose…, and Return.
    w.until("the name focused", |rt| {
        focused(rt).as_deref() == Some(forms::PROJECT_NAME)
    });
    for _ in 0..4 {
        if focused(&w.rt).as_deref() == Some("projects-button-choose") {
            break;
        }
        tab(&mut w, true);
    }
    assert_eq!(focused(&w.rt).as_deref(), Some("projects-button-choose"));
    key(&mut w.rt, Key::Enter);
    let first = w.rt.state.windows.first_id();
    w.until("the first page", |rt| {
        browse::shown(&rt.state, first).is_some() && drawn(rt, "Home")
    });
    // Down to the first place, → opens it.
    key(&mut w.rt, Key::Down);
    key(&mut w.rt, Key::Right);
    w.until("the folder listed whole", |rt| {
        browse::shown(&rt.state, first).and_then(|shown| shown.2)
            == Some("/home/ada/Projects".into())
    });
    for _ in 0..12 {
        if focused(&w.rt).as_deref() == Some("projects-browse-choose") {
            break;
        }
        tab(&mut w, false);
    }
    assert_eq!(focused(&w.rt).as_deref(), Some("projects-browse-choose"));
    key(&mut w.rt, Key::Enter);
    w.until("the folder chosen", |rt| {
        rt.state
            .panes
            .projects
            .form
            .as_ref()
            .and_then(|form| form.project_folder.as_deref())
            == Some("/home/ada/Projects")
    });
    assert!(browse::shown(&w.rt.state, first).is_none());
    assert!(writes(&shed).is_empty());
}

#[test]
fn a_workspace_folder_chosen_there_is_reviewed_and_goes_when_browsing_is_withdrawn_and_given_back()
{
    let shed = paired(&shed_listing(), &EVERY);
    browsing(&shed, "D:\\Garden", "Garden");
    let mut w = window(&shed);
    w.show(Pick::Workspace("wk-studio".into()));
    let change = Action::PeerFolderMenu {
        machine: SHED_BOX.into(),
        workspace: "wk-studio".into(),
    }
    .id();
    w.until("the shed's Change…", |rt| rect_of(rt, &change).is_some());
    press(&mut w.rt, &change);
    let choose = labelled(&w.rt, rules::CHOOSE_FOLDER).expect("Choose a folder…");
    click(&mut w.rt, choose);
    let first = w.rt.state.windows.first_id();
    w.until("the first page", |rt| {
        browse::shown(&rt.state, first).is_some() && drawn(rt, "Home")
    });
    assert_eq!(
        browse::shown(&w.rt.state, first).unwrap().1,
        "Workspace folder for Studio"
    );
    w.rt.update(|s, _| {
        let first = s.windows.first_id();
        assert!(browse::press_row_for_test(s, first, "D:\\Garden"));
    });
    w.until("the folder", |rt| {
        browse::shown(&rt.state, first).and_then(|shown| shown.2) == Some("D:\\Garden".into())
    });
    w.rt.update(browse::choose_for_test);
    w.until("the review", |rt| drawn(rt, words::USE_THIS));
    assert!(drawn(&w.rt, "D:\\Garden"));
    // Browsing withdrawn and given back on the same link: the folder
    // chosen there goes with the review.
    shed.offer(&[
        ProjectsEnumerate,
        ProjectRegister,
        ProjectAssignWorkspace,
        ProjectSetWorkspaceRoot,
    ]);
    shed.offer(&EVERY);
    w.until("the review gone", |rt| {
        rt.state.panes.projects.folder_review.is_none() && !drawn(rt, words::USE_THIS)
    });
    assert!(!drawn(&w.rt, "D:\\Garden"));
    assert!(writes(&shed).is_empty());
}

/// What a new workspace form on the paired computer labelled `computer`
/// says before anything is sent.
fn workspace_note(computer: &str) -> String {
    format!(
        "Add the project on {computer}, then create its workspace. This computer asks you to verify it\u{2019}s you for each change."
    )
}

#[test]
fn a_paired_project_form_says_where_its_change_goes_and_never_that_adding_approves() {
    let shed = paired(&shed_listing(), &EVERY);
    let mut w = window(&shed);
    open_project_form(&mut w);
    // On this computer the form keeps its own words.
    assert!(drawn(&w.rt, "Adding approves this folder for Fonsos."));
    assert!(drawn(&w.rt, "Add and approve"));
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    fill(&mut w, None, "Seeds", Some("/srv/studio/seeds"));
    let said =
        "Verify it\u{2019}s you here to add the project on Shed and request folder approval.";
    w.until(said, |rt| drawn(rt, said));
    assert!(drawn(&w.rt, "Add project…"));
    assert!(!drawn(&w.rt, "Adding approves this folder for Fonsos."));
    assert!(!drawn(&w.rt, "Add and approve"));
    // With no folder, it says the project can never get one.
    fill(&mut w, None, "Seeds", None);
    let said = "Add this project on Shed. You can’t give it a folder later.";
    w.until(said, |rt| drawn(rt, said));
    assert!(drawn(&w.rt, "Add project…"));
    // Back on this computer, the form's own words come back.
    pick(&mut w, None);
    let local = super::super::forms::NO_FOLDER_NOTE;
    w.until(local, |rt| drawn(rt, local));
    assert!(!drawn(&w.rt, "Add project…"));
    assert!(writes(&shed).is_empty());
}

#[test]
fn a_paired_workspace_form_says_both_steps_and_keeps_the_no_folder_warning() {
    let shed = paired(&shed_listing(), &EVERY);
    let mut w = window(&shed);
    open_workspace_form(&mut w);
    assert!(drawn(
        &w.rt,
        "Adding approves the project’s folder for Fonsos."
    ));
    w.until("the shed pickable", |rt| {
        placing::choice_words(&rt.state).get(2) == Some(&("Shed".to_owned(), true))
    });
    pick(&mut w, Some(SHED_BOX));
    read_shed(&mut w);
    fill(
        &mut w,
        Some("Garden"),
        "planner",
        Some("/srv/garden/planner"),
    );
    let said = workspace_note("Shed");
    w.until(&said, |rt| drawn(rt, &said));
    assert!(drawn(&w.rt, "Add workspace…"));
    assert!(!drawn(&w.rt, "Add and approve"));
    // Its first project with no folder keeps the warning that it can never
    // get one.
    fill(&mut w, Some("Garden"), "planner", None);
    let warned = format!(
        "{said} {}",
        alfonso_core::panes::projects::no_folder::FORM_NOTE
    );
    w.until(&warned, |rt| drawn(rt, &warned));
    assert!(drawn(&w.rt, "Add workspace…"));
    assert!(writes(&shed).is_empty());
}
