use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use alfonso_core::gate::Operation;

use super::super::folders::{ADD, PICK};
use super::{
    App, Calls, Gate, Key, Op, Runtime, Value, default_reply, element, json, key, press, scenes,
    sent, show, text,
};
use crate::screen_tests::{labelled, rect_of};

fn wait_for(rt: &mut Runtime<App>, message: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while !ready(rt) {
        assert!(Instant::now() < deadline, "{message}");
        rt.frame(0.);
    }
}

fn recorded(list: &str, write: Op, result: &str, refresh: Option<&str>) -> (Runtime<App>, Calls) {
    let (mut rt, id, calls) = super::window();
    let seen = calls.clone();
    let list = scenes::folder_reply(list);
    let result = scenes::folder_reply(result);
    let refresh = refresh.map(scenes::folder_reply);
    rt.update(|s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            if op == write {
                seen.borrow_mut().push((op, params));
                if result["code"].is_string() {
                    return Err(scenes::refusal(result.clone()));
                }
                return Ok(serde_json::to_vec(&result).unwrap());
            }
            if op == Op::ProjectsEnumerate {
                let reply = if sent(&seen, write).is_empty() {
                    &list
                } else {
                    refresh.as_ref().expect("only refresh an accepted write")
                };
                seen.borrow_mut().push((op, params));
                return Ok(serde_json::to_vec(reply).unwrap());
            }
            default_reply(&seen, op, params)
        }));
    });
    show(&mut rt, &id);
    super::turn_to(&mut rt, super::Part::Folders);
    wait_for(&mut rt, "project folders were not drawn", |rt| {
        rect_of(rt, PICK).is_some()
    });
    crate::gate::take_attempted();
    (rt, calls)
}

fn pick(rt: &mut Runtime<App>, path: &str) {
    press(rt, PICK);
    assert!(
        rt.file_dialog().is_some(),
        "Add a folder opened no system picker"
    );
    rt.resolve_file_dialog(Some(PathBuf::from(path))).unwrap();
    wait_for(rt, "the picked folder did not appear", |rt| {
        rect_of(rt, ADD).is_some()
    });
    assert!(text(rt, path));
}

fn assert_one_write(calls: &Calls, op: Op, path: &str, read_again: bool) {
    let params = json!({"projectId":"pj-atlas", "root":path});
    let operation = Operation {
        kind: op.name(),
        target: "pj-atlas".into(),
        choice: json!({"method":op.name(), "params":params}).to_string(),
    };
    assert_eq!(
        crate::gate::take_attempted().as_slice(),
        std::slice::from_ref(&operation)
    );
    assert_eq!(crate::gate::take_authorized(), [operation]);
    let mut expected = vec![(Op::ProjectsEnumerate, json!({})), (op, params)];
    if read_again {
        expected.push((Op::ProjectsEnumerate, json!({})));
    }
    // Only the folder calls: the memory pack, persona choices and what the
    // Fonso is made of are read too.
    let actual: Vec<(Op, Value)> = calls
        .borrow()
        .iter()
        .filter(|(op, _)| {
            !matches!(
                op,
                Op::ProjectGetPack
                    | Op::CoreAgentPersonaChoices
                    | Op::CoreAgentConfiguration
                    | Op::CoreWorkerRoles
                    | Op::PluginAccessList
                    | Op::AbilityAccessList
            )
        })
        .cloned()
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn details_folder_picker_failure_is_drawn_until_the_next_press() {
    let (mut rt, calls) = recorded("before-add", Op::ProjectAddRoot, "add-root-confirmed", None);
    press(&mut rt, PICK);
    assert_eq!(rt.file_dialog().unwrap().0, rune::FileDialogKind::Folder);
    // Rune refuses the second request while the first system picker is open.
    press(&mut rt, PICK);
    let words = "The folder picker couldn’t open. Try again.";
    wait_for(&mut rt, "the folder picker failure was not drawn", |rt| {
        text(rt, words)
    });
    rt.resolve_file_dialog(None).unwrap();
    rt.frame(0.);
    assert!(text(&rt, words), "cancellation does not replace the error");
    press(&mut rt, PICK);
    wait_for(
        &mut rt,
        "the next press did not clear the folder picker failure",
        |rt| rt.file_dialog().is_some() && !text(rt, words),
    );
    assert!(sent(&calls, Op::ProjectAddRoot).is_empty());
}

#[test]
fn details_folders_add_sends_once_and_shows_the_refreshed_list() {
    let (mut rt, calls) = recorded(
        "before-add",
        Op::ProjectAddRoot,
        "add-root-confirmed",
        Some("after-add"),
    );
    let path = "/fixture/a-atlas";
    pick(&mut rt, path);
    assert!(
        sent(&calls, Op::ProjectAddRoot).is_empty(),
        "the picker never writes"
    );
    assert!(crate::gate::take_attempted().is_empty());
    key(&mut rt, Key::Enter);
    wait_for(
        &mut rt,
        "the accepted add did not return to the folder list",
        |rt| rect_of(rt, PICK).is_some(),
    );
    assert!(text(&rt, path));
    assert_one_write(&calls, Op::ProjectAddRoot, path, true);
}

#[test]
fn details_folders_refused_add_names_the_other_project() {
    let path = "/fixture/notes";
    let (mut rt, calls) = recorded(
        "before-add",
        Op::ProjectAddRoot,
        "add-root-owned-folder",
        None,
    );
    pick(&mut rt, path);
    press(&mut rt, ADD);
    wait_for(&mut rt, "the owning project was not named", |rt| {
        text(rt, "That folder belongs to Field Notes.")
    });
    assert_one_write(&calls, Op::ProjectAddRoot, path, false);
}

#[test]
fn details_folders_remove_sends_once_and_shows_the_refreshed_list() {
    let (mut rt, calls) = recorded(
        "after-add",
        Op::ProjectRemoveRoot,
        "remove-second",
        Some("after-remove-second"),
    );
    wait_for(
        &mut rt,
        "Remove was not shown on the additional folder",
        |rt| labelled(rt, "Remove /fixture/m-atlas").is_some(),
    );
    assert!(labelled(&rt, "Remove /fixture/a-atlas").is_none());
    // Add a folder… stands right above the folders.
    rt.update(|_, tx| tx.focus(PICK, true));
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    wait_for(&mut rt, "the removed folder stayed in the list", |rt| {
        !text(rt, "/fixture/m-atlas")
    });
    assert!(text(&rt, "/fixture/a-atlas"));
    assert_one_write(&calls, Op::ProjectRemoveRoot, "/fixture/m-atlas", true);
}

#[test]
fn details_folders_mark_the_working_folder_and_offer_remove_on_the_first() {
    let (mut rt, _) = recorded("after-add", Op::ProjectRemoveRoot, "remove-second", None);
    rt.update(|s, _| {
        let id = s.windows.first().focus.clone();
        let body = br#"{"result":{"project":{"id":"pj-atlas","working_root":"/fixture/z-atlas"}}}"#;
        let (detail, _) = alfonso_core::wire::details::details(body).unwrap();
        s.data.details.by_agent.insert(id, detail);
    });
    wait_for(&mut rt, "the stored working folder was not drawn", |rt| {
        text(rt, "Its chat starts in this folder of Atlas.")
    });

    let marker = element(&rt, |e| {
        e.text.as_deref() == Some(alfonso_core::panes::details_dialog::window::STARTS)
    })
    .unwrap();
    let [_, row_y, _, row_height] = rect_of(&rt, "details-folder-/fixture/z-atlas").unwrap();
    assert!((row_y..row_y + row_height).contains(&marker.rect[1]));
    assert!(labelled(&rt, "Remove /fixture/a-atlas").is_some());
    assert!(rect_of(&rt, "details-folder-remove-/fixture/z-atlas").is_none());
}

#[test]
fn details_folders_look_only_cannot_open_a_picker_or_send() {
    let (mut rt, calls) = recorded("before-add", Op::ProjectRemoveRoot, "remove-second", None);
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.windows.first_mut().gate.look_only();
    });
    press(&mut rt, PICK);
    assert!(rt.file_dialog().is_none());
    let button = labelled(&rt, "Remove /fixture/z-atlas").unwrap();
    crate::screen_tests::click(&mut rt, button);
    assert_eq!(crate::gate::take_attempted().len(), 1);
    assert!(crate::gate::take_authorized().is_empty());
    assert!(sent(&calls, Op::ProjectRemoveRoot).is_empty());
}
