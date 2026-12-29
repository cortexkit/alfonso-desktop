//! A project made with no folder: the Project form's Start with, from the
//! keyboard alone, what it sends and what a refusal of it says, and the
//! page of one the list marks `rootless`. The new workspace's form keeps
//! its tick; a workspace that is already there chooses No folder from
//! Start with instead.

use super::keys::tab_to;
use super::*;
use alfonso_core::panes::projects::no_folder as words;

const ROOTLESS: &str =
    include_str!("../../../../fixtures/projects-place-v1/rootless-projects.json");
const SHARING: &str = include_str!("../../../../fixtures/projects-place-v1/rootless-sharing.json");

fn check() -> String {
    Action::FormNoFolder.id()
}

fn ticked(rt: &Runtime<App>) -> bool {
    rt.state
        .panes
        .projects
        .form
        .as_ref()
        .is_some_and(|form| form.no_folder)
}

/// Picks the choice at `at` of the form's Start with, from the keyboard.
pub(super) fn start_with(rt: &mut Runtime<App>, at: usize) {
    let start = Action::StartMenu.id();
    tab_to(rt, &start);
    key(rt, Key::Enter);
    let row = format!("menu-item-{at}");
    until(rt, |rt| rect_of(rt, &row).is_some());
    for _ in 0..8 {
        if super::keys::focused(rt).as_deref() == Some(row.as_str()) {
            break;
        }
        key(rt, Key::Down);
    }
    assert_eq!(super::keys::focused(rt).as_deref(), Some(row.as_str()));
    key(rt, Key::Enter);
}

/// Where No folder stands in Start with.
const NO_FOLDER: usize = 4;

/// The form for a new project in Studio, with No folder picked from Start
/// with by the keyboard and `name` typed.
fn ticked_form(rt: &mut Runtime<App>, name: &str) {
    press(rt, "projects-workspace:wk-studio");
    press(rt, "projects-button-project-add");
    until(rt, |rt| rect_of(rt, &Action::StartMenu.id()).is_some());
    // The form of a workspace that is already there has no tick.
    assert!(rect_of(rt, &check()).is_none());
    start_with(rt, NO_FOLDER);
    until(rt, ticked);
    assert!(rect_of(rt, &check()).is_none());
    type_name(rt, forms::PROJECT_NAME, name);
    until(rt, |rt| {
        rt.state
            .panes
            .projects
            .form
            .as_ref()
            .is_some_and(|form| form.ready(&rt.state))
    });
}

#[test]
fn projects_a_project_with_no_folder_is_added_from_the_keyboard_with_no_roots() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |op, p| {
        (op == Op::ProjectRegister).then(|| added(&p))
    });
    ticked_form(&mut rt, "Reading list");
    until(&mut rt, |rt| {
        top_of(rt, words::NO_FOLDER).is_some()
            && top_of(rt, super::super::forms::NO_FOLDER_NOTE).is_some()
            && top_of(rt, super::super::forms::KIND_IF_ANY).is_some()
            && top_of(rt, words::add_button(false)).is_some()
    });
    crate::gate::take_authorized();
    // Return in the name field adds, as the button does.
    rt.update(|_, tx| tx.focus(forms::PROJECT_NAME, false));
    key(&mut rt, Key::Enter);
    until(&mut rt, |_| !calls.writes().is_empty());
    let writes = calls.writes();
    assert_eq!(writes.len(), 1, "no kind is set for a project with none");
    let params = &writes[0].1["params"];
    assert_eq!(writes[0].0, Op::ProjectRegister);
    assert_eq!(params["roots"], json!([]));
    assert_eq!(params["name"], "Reading list");
    assert!(is_new_id(&params["projectId"], "pj-reading-list"));
    assert_eq!(params["workspaceId"], "wk-studio");
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "register");
}

#[test]
fn projects_choosing_a_folder_unticks_no_folder() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    ticked_form(&mut rt, "Reading list");
    // Existing folder, the first choice, and a folder chosen there.
    start_with(&mut rt, 0);
    until(&mut rt, |rt| {
        rect_of(rt, "projects-button-choose").is_some()
    });
    choose(&mut rt, "projects-button-choose", "/fixture/file", false);
    assert!(!ticked(&rt));
    assert!(top_of(&rt, super::super::forms::NO_FOLDER_NOTE).is_none());
    // No folder again drops the folder the form held.
    start_with(&mut rt, NO_FOLDER);
    until(&mut rt, ticked);
    assert_eq!(
        rt.state
            .panes
            .projects
            .form
            .as_ref()
            .unwrap()
            .project_folder,
        None
    );
}

#[test]
fn projects_a_refused_project_with_no_folder_says_why_and_that_nothing_was_added() {
    for (file, case, said) in [
        (
            SHARING,
            "peer-does-not-advertise-rootless",
            "One of your computers runs an older CortexKit that doesn\u{2019}t know projects without a folder. Update CortexKit there, then add the project. Nothing was added.",
        ),
        (
            ROOTLESS,
            "derived-id-occupied-by-another-project",
            "A project named \u{201c}Reading list\u{201d} already exists. Use it, or choose another name. Nothing was added.",
        ),
    ] {
        let calls = Calls::default();
        let reply = pin(file, case);
        let mut rt = window((1400., 1000.), &calls, move |op, _| {
            (op == Op::ProjectRegister).then(|| reply.clone())
        });
        ticked_form(&mut rt, "Reading list");
        press(&mut rt, "projects-button-add");
        until(&mut rt, |rt| top_of(rt, said).is_some());
        assert!(ticked(&rt), "the form stays for another try: {case}");
    }
}

/// The list marks a project made with no folder; its page says it has none
/// and can't get one, where a project lists its folders.
#[test]
fn projects_a_project_made_with_no_folder_says_so_on_its_page() {
    let calls = Calls::default();
    let list = pin(ROOTLESS, "enumerate");
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| {
        setup(s, &calls, move |op, _| {
            (op == Op::ProjectsEnumerate).then(|| list.clone())
        });
        s.show_view_keyed(rules::TITLE);
    });
    let personal = "projects-project:pj-c75aac5ccd74adfb";
    until(&mut rt, |rt| rect_of(rt, personal).is_some());
    press(&mut rt, personal);
    until(&mut rt, |rt| top_of(rt, words::PAGE_NOTE).is_some());
    assert!(top_of(&rt, "In Studio \u{b7} No folder").is_some());
    // The project of the same name with a folder lists its folders.
    press(&mut rt, "projects-project:pj-atlas");
    until(&mut rt, |rt| top_of(rt, words::PAGE_NOTE).is_none());
    assert!(top_of(&rt, "In Studio \u{b7} 1 folder").is_some());
}
