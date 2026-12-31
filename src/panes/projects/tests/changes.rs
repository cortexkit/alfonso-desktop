//! Renaming a project and moving it from its More menu, a workspace's
//! folder from its folder menu, and the page of the projects in no
//! workspace.

use std::path::PathBuf;

use super::keys::{focused, tab_to};
use super::*;

const RENAME_FIELD: &str = super::super::changes::RENAME_FIELD;
const FOLDER: &str = "projects-button-folder";
const STUDIO: &str = "projects-workspace:wk-studio";

/// The sample list with a second workspace, Annex, to move to; its
/// workspace Studio has the folder `studio`.
fn two_workspaces(studio: &str) -> Value {
    let mut list = pin(SAMPLE, "list");
    let workspaces = list["result"]["workspaces"].as_array_mut().unwrap();
    workspaces[0]["root"] = json!(studio);
    workspaces.push(json!({"workspaceId": "wk-annex", "name": "Annex", "root": null}));
    list
}

fn more() -> String {
    Action::More("pj-atlas".into()).id()
}

fn reads(calls: &Calls) -> usize {
    calls
        .ops()
        .iter()
        .filter(|op| **op == Op::ProjectsEnumerate)
        .count()
}

/// A rename from the keyboard alone: Tab to More, its menu's Rename…, a new
/// name and Return. It sends the new name with the project's id and no
/// folders, as the authorized press showed it, and the field closes.
#[test]
fn projects_rename_from_the_keyboard_sends_the_new_name_alone() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |op, _| {
        (op == Op::ProjectRegister).then(|| pin(WRITES, "rename-project"))
    });
    press(&mut rt, "projects-project:pj-atlas");
    // The opening check is separate from the read after the rename.
    until(&mut rt, |rt| {
        reads(&calls) == 2 && rt.state.data.projects.list_pending.is_none()
    });
    let before = reads(&calls);
    tab_to(&mut rt, &more());
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| top_of(rt, rules::RENAME).is_some());
    assert!(
        top_of(&rt, "Move to Studio").is_none(),
        "the workspace it is in is no place to move to"
    );
    assert_eq!(focused(&rt).as_deref(), Some("menu-item-0"));
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| focused(rt).as_deref() == Some(RENAME_FIELD));
    assert!(top_of(&rt, rules::RENAME_NOTE).is_some());
    for _ in 0.."Atlas".len() {
        key(&mut rt, Key::Backspace);
    }
    for ch in ["A", "n", "n", "e", "x"] {
        key(&mut rt, Key::Text(ch.into()));
    }
    crate::gate::take_authorized();
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        rt.state.panes.projects.renaming.is_none() && reads(&calls) == before + 1
    });
    let writes = calls.writes();
    assert_eq!(writes.len(), 1);
    let params = &writes[0].1["params"];
    assert_eq!(params["projectId"], "pj-atlas");
    assert_eq!(params["name"], "Annex");
    assert!(params.get("roots").is_none(), "a rename sends no folders");
    assert!(params["requestKey"].as_str().is_some());
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "register");
    assert_eq!(passed[0].target, "pj-atlas");
}

/// Escape in the field closes it and gives the keyboard back to More;
/// nothing is sent.
#[test]
fn projects_rename_escape_closes_the_field_and_sends_nothing() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    press(&mut rt, "projects-project:pj-atlas");
    press(&mut rt, &more());
    press(&mut rt, "menu-item-0");
    until(&mut rt, |rt| focused(rt).as_deref() == Some(RENAME_FIELD));
    key(&mut rt, Key::Text("!".into()));
    key(&mut rt, Key::Escape);
    until(&mut rt, |rt| rect_of(rt, RENAME_FIELD).is_none());
    until(&mut rt, |rt| focused(rt) == Some(more()));
    assert!(calls.writes().is_empty());
}

/// A rename whose reply was lost says so and sends the person to the list,
/// which is read again and has what came of it. "Try again" sends the same
/// name under the same request key.
#[test]
fn projects_rename_lost_reply_tries_again_with_the_same_key() {
    let calls = Calls::default();
    let mut tries = 0;
    let mut rt = window((1400., 1000.), &calls, move |op, _| match op {
        Op::ProjectRegister => {
            tries += 1;
            let mut reply = pin(WRITES, "rename-project");
            if tries == 1 {
                // A reply about another project doesn't say this one changed.
                reply["result"]["projectId"] = json!("pj-other");
            }
            Some(reply)
        }
        Op::ProjectsEnumerate if tries > 0 => {
            let mut list = pin(SAMPLE, "list");
            let projects = list["result"]["projects"].as_array_mut().unwrap();
            let atlas = projects
                .iter_mut()
                .find(|row| row["projectId"] == "pj-atlas")
                .unwrap();
            atlas["name"] = json!("Atlas2");
            Some(list)
        }
        _ => None,
    });
    press(&mut rt, "projects-project:pj-atlas");
    // Count the read caused by the lost answer, not the opening check.
    until(&mut rt, |rt| {
        reads(&calls) == 2 && rt.state.data.projects.list_pending.is_none()
    });
    let before = reads(&calls);
    press(&mut rt, &more());
    press(&mut rt, "menu-item-0");
    until(&mut rt, |rt| focused(rt).as_deref() == Some(RENAME_FIELD));
    key(&mut rt, Key::Text("2".into()));
    key(&mut rt, Key::Enter);
    let lost = Failure::Unanswered.words();
    until(&mut rt, |rt| top_of(rt, lost).is_some());
    assert!(rect_of(&rt, RENAME_FIELD).is_some(), "the field stays open");
    assert_eq!(calls.writes().len(), 1);
    until(&mut rt, |rt| {
        let list = rt.state.data.projects.registry.as_ref().unwrap();
        list.project("pj-atlas").unwrap().name == "Atlas2"
    });
    assert_eq!(reads(&calls), before + 1, "the list is read once more");
    assert!(top_of(&rt, lost).is_some());
    press(
        &mut rt,
        &Action::Retry(Target::Name("pj-atlas".into())).id(),
    );
    until(&mut rt, |rt| rt.state.panes.projects.renaming.is_none());
    let writes = calls.writes();
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0], writes[1], "the same name under the same key");
    assert_eq!(writes[0].1["params"]["name"], "Atlas2");
}

/// The More menu offers a move to each other workspace and none out of
/// every workspace. A move is one gated `assign_workspace`; one refused by
/// a name clash says which Alfonso can't go along and where, by the names
/// the place holds, and offers no second try.
#[test]
fn projects_move_refused_by_a_name_clash_names_the_alfonso_and_workspace() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |op, _| match op {
        Op::ProjectsEnumerate => Some(two_workspaces("/fixture/studio")),
        Op::ProjectAssignWorkspace => Some(pin(WRITES, "assign-name-taken")),
        _ => None,
    });
    press(&mut rt, "projects-project:pj-atlas");
    press(&mut rt, &more());
    until(&mut rt, |rt| top_of(rt, "Move to Annex").is_some());
    assert!(top_of(&rt, "Move to Studio").is_none());
    assert!(top_of(&rt, "Remove project…").is_some());
    assert!(rect_of(&rt, "menu-item-2").is_some());
    assert!(
        rect_of(&rt, "menu-item-3").is_none(),
        "Rename…, the one other workspace and Remove project…, with no move out of every workspace"
    );
    crate::gate::take_authorized();
    press(&mut rt, "menu-item-1");
    let words = "Mira can’t move with it: Annex already has a Fonso with that name. Rename one of them first.";
    until(&mut rt, |rt| top_of(rt, words).is_some());
    let writes = calls.writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].0, Op::ProjectAssignWorkspace);
    let params = &writes[0].1["params"];
    assert_eq!(params["projectId"], "pj-atlas");
    assert_eq!(params["workspaceId"], "wk-annex");
    assert!(params["requestKey"].as_str().is_some());
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "assign_workspace");
    assert!(
        rect_of(&rt, &Action::Retry(Target::Move("pj-atlas".into())).id()).is_none(),
        "a refusal is no reply that went missing"
    );
}

#[test]
fn projects_ways_out_workspace_move_names_the_blocking_heads() {
    let calls = Calls::default();
    let mut list = two_workspaces("/fixture/studio");
    list["result"]["workspaces"][1]["name"] = json!("Annex");
    let fleet = pin(SAMPLE, "fleet");
    let head = fleet["result"]["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["displayName"] == "Mira")
        .unwrap()["agentId"]
        .clone();
    let mut rt = window((1440., 900.), &calls, move |op, _| match op {
        Op::ProjectsEnumerate => Some(list.clone()),
        // Written by hand from the project's move check in the registry service.
        Op::ProjectAssignWorkspace => Some(
            json!({"code":"invalid_supervisor", "message":"project move would leave a supervisor in another workspace",
            "detail":{"reason":"supervisor_link_crosses_workspace", "links":[head,"not-in-list-1","not-in-list-2"]}}),
        ),
        _ => None,
    });
    press(&mut rt, "projects-project:pj-atlas");
    press(&mut rt, &more());
    until(&mut rt, |rt| top_of(rt, "Move to Annex").is_some());
    press(&mut rt, "menu-item-1");
    until(&mut rt, |rt| {
        rt.state
            .panes
            .projects
            .feedback
            .get(&Target::Move("pj-atlas".into()))
            .is_some_and(|feedback| {
                feedback
                    .words
                    .contains("Mira reports to a Fonso outside this workspace.")
                    && feedback.words.contains("at Place in Mira’s details.")
                    && feedback
                        .words
                        .contains("1 more Fonso has a reporting link to change.")
                    && !feedback.words.contains("not-in-list")
            })
    });
    assert_eq!(calls.writes().len(), 1);
}

/// "Choose a folder…" sets the folder the picker answers as soon as it
/// closes: the press that opened the picker authorizes that one change,
/// spent by the picker's answer, and the row shows the folder.
#[test]
fn projects_folder_picked_is_set_when_the_picker_closes() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |op, p| {
        (op == Op::ProjectSetWorkspaceRoot).then(|| set_folder(&p))
    });
    press(&mut rt, STUDIO);
    tab_to(&mut rt, FOLDER);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| top_of(rt, rules::CHOOSE_FOLDER).is_some());
    assert!(top_of(&rt, rules::NO_FOLDER_NOTE).is_some());
    crate::gate::take_authorized();
    // A menu opened from the keyboard starts on its first row.
    assert_eq!(focused(&rt).as_deref(), Some("menu-item-0"));
    key(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert!(calls.writes().is_empty(), "nothing goes before the answer");
    assert!(crate::gate::take_authorized().is_empty());
    rt.resolve_file_dialog(Some(PathBuf::from("/fixture/new-root")))
        .unwrap();
    until(&mut rt, |_| calls.writes().len() == 1);
    let writes = calls.writes();
    let params = &writes[0].1["params"];
    assert_eq!(writes[0].0, Op::ProjectSetWorkspaceRoot);
    assert_eq!(params["root"], "/fixture/new-root");
    assert_eq!(params["workspaceId"], "wk-studio");
    assert!(params["requestKey"].as_str().is_some());
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "set_workspace_root");
    assert_eq!(passed[0].target, "wk-studio");
    assert_eq!(
        passed[0].choice,
        std::str::from_utf8(&sent(&calls, Op::ProjectSetWorkspaceRoot)).unwrap(),
        "what went out is what the picker's answer was let through for"
    );
}

/// The bytes of the first request `op` sent.
fn sent(calls: &Calls, op: Op) -> Vec<u8> {
    let recorded = calls.0.lock().unwrap();
    recorded
        .iter()
        .find(|(sent, _)| *sent == op)
        .map(|(_, bytes)| bytes.clone())
        .unwrap_or_else(|| panic!("nothing went out as {op:?}"))
}

/// The row shows the folder set, once the list read after it has it.
#[test]
fn projects_folder_set_shows_in_the_row() {
    let calls = Calls::default();
    let set = Arc::new(Mutex::new(false));
    let seen = Arc::clone(&set);
    let mut rt = window((1400., 1000.), &calls, move |op, p| match op {
        Op::ProjectSetWorkspaceRoot => {
            *seen.lock().unwrap() = true;
            Some(set_folder(&p))
        }
        Op::ProjectsEnumerate if *seen.lock().unwrap() => Some(two_workspaces("/fixture/new-root")),
        _ => None,
    });
    press(&mut rt, STUDIO);
    press(&mut rt, FOLDER);
    press(&mut rt, "menu-item-0");
    rt.resolve_file_dialog(Some(PathBuf::from("/fixture/new-root")))
        .unwrap();
    until(&mut rt, |rt| {
        top_of(rt, "/fixture/new-root").is_some() && top_of(rt, "/fixture/studio").is_none()
    });
    assert!(*set.lock().unwrap());
}

/// A cancelled picker sends nothing; neither does a picker that answers
/// after the person went to another page, even one who came back to the
/// workspace before it answered.
#[test]
fn projects_folder_picker_cancelled_or_left_behind_sends_nothing() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |op, p| {
        (op == Op::ProjectSetWorkspaceRoot).then(|| set_folder(&p))
    });
    let open = |rt: &mut Runtime<App>| {
        press(rt, STUDIO);
        press(rt, FOLDER);
        press(rt, "menu-item-0");
    };
    open(&mut rt);
    rt.resolve_file_dialog(None).unwrap();
    settle(&mut rt, 3);
    assert!(calls.writes().is_empty(), "a cancelled picker");
    // A second press on the same row a moment later would be a double
    // click, which the gate takes for no press.
    rt.frame(1.);
    open(&mut rt);
    press(&mut rt, "projects-project:pj-atlas");
    press(&mut rt, STUDIO);
    rt.resolve_file_dialog(Some(PathBuf::from("/fixture/new-root")))
        .unwrap();
    settle(&mut rt, 3);
    assert!(
        calls.writes().is_empty(),
        "a picker opened before the person left the workspace and came back"
    );
}

/// A picker whose workspace is no longer shown when it answers sends
/// nothing, however the page changed.
#[test]
fn projects_folder_picker_answering_for_a_page_not_shown_sends_nothing() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |op, p| {
        (op == Op::ProjectSetWorkspaceRoot).then(|| set_folder(&p))
    });
    press(&mut rt, STUDIO);
    press(&mut rt, FOLDER);
    press(&mut rt, "menu-item-0");
    rt.update(|s, _| {
        s.windows.first_mut().panes.projects.cursor = Some(Pick::Project("pj-atlas".into()));
    });
    rt.resolve_file_dialog(Some(PathBuf::from("/fixture/new-root")))
        .unwrap();
    settle(&mut rt, 3);
    assert!(calls.writes().is_empty());
}

/// "Use no folder" sends the workspace's folder as none, with no question
/// first, as Entorhinal's sample has it.
#[test]
fn projects_use_no_folder_clears_the_folder_at_once() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |op, _| {
        (op == Op::ProjectSetWorkspaceRoot).then(|| pin(WRITES, "clear-workspace-root"))
    });
    press(&mut rt, STUDIO);
    press(&mut rt, FOLDER);
    until(&mut rt, |rt| top_of(rt, rules::NO_FOLDER).is_some());
    press(&mut rt, "menu-item-1");
    until(&mut rt, |_| reads(&calls) == 2);
    assert_eq!(
        calls.writes(),
        [(
            Op::ProjectSetWorkspaceRoot,
            json!({"method":"set_workspace_root","params":{"root":null,"workspaceId":"wk-studio"}})
        )]
    );
}

/// A window a script drives opens no folder picker and sends nothing.
#[test]
fn projects_look_only_window_opens_no_folder_picker() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |op, p| {
        (op == Op::ProjectSetWorkspaceRoot).then(|| set_folder(&p))
    });
    press(&mut rt, STUDIO);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, FOLDER);
    press(&mut rt, "menu-item-0");
    settle(&mut rt, 2);
    assert!(
        rt.resolve_file_dialog(Some(PathBuf::from("/fixture/new-root")))
            .is_err(),
        "a picker opened"
    );
    assert!(calls.writes().is_empty());
}

/// The projects in no workspace have a page of their own: how to put one
/// in a workspace, and each project with who works in it.
#[test]
fn projects_no_workspace_has_a_page_of_its_projects() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    press(&mut rt, "projects-workspace:none");
    until(&mut rt, |rt| top_of(rt, rules::UNPLACED_NOTE).is_some());
    assert!(rect_of(&rt, "projects-row:0").is_some());
    // The card of Field Notes says so too; the page's row is the one
    // beside the cards.
    let detail = rect_of(&rt, DETAIL).expect("the page beside the cards");
    assert!(
        rt.elements().iter().any(|element| {
            element.text.as_deref() == Some(rules::NO_ALFONSO) && element.rect[0] >= detail[0]
        }),
        "the fleet was read and nobody works in Field Notes"
    );
    press(&mut rt, "projects-row:0");
    until(&mut rt, |rt| {
        rt.state.windows.first().panes.projects.cursor == Some(Pick::Project("pj-notes".into()))
    });
}

/// The page for a copy Subconscious doesn't recognise hides the workspace and
/// drops what the press that opened the picker allowed. The picker's answer
/// then sends nothing, while the page shows or after it, and a fresh press
/// sets the folder once.
#[test]
fn projects_folder_picker_answering_once_the_page_hid_the_workspace_sends_nothing() {
    use alfonso_core::wire::{Link, recognition::Recovery};
    for after in [false, true] {
        let calls = Calls::default();
        let mut rt = window((1400., 1000.), &calls, |op, p| {
            (op == Op::ProjectSetWorkspaceRoot).then(|| set_folder(&p))
        });
        press(&mut rt, STUDIO);
        press(&mut rt, FOLDER);
        press(&mut rt, "menu-item-0");
        crate::gate::take_authorized();
        let link = rt.state.data.link.clone();
        rt.update(|s, _| *s.data.link = Link::Recovery(Recovery::Installed));
        settle(&mut rt, 3);
        if after {
            let link = link.clone();
            rt.update(move |s, _| *s.data.link = link);
            settle(&mut rt, 3);
        }
        rt.resolve_file_dialog(Some(PathBuf::from("/fixture/new-root")))
            .unwrap();
        settle(&mut rt, 3);
        rt.update(move |s, _| *s.data.link = link);
        settle(&mut rt, 3);
        assert!(calls.writes().is_empty(), "after the page: {after}");
        assert!(crate::gate::take_authorized().is_empty());

        rt.frame(1.);
        press(&mut rt, FOLDER);
        press(&mut rt, "menu-item-0");
        rt.resolve_file_dialog(Some(PathBuf::from("/fixture/new-root")))
            .unwrap();
        until(&mut rt, |_| calls.writes().len() == 1);
    }
}
