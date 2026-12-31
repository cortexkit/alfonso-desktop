//! Drive the real menus and input gate against an isolated registry. No
//! service is contacted, even when the confirmation button is pressed.

use super::{keys::tab_to, *};

mod window;

const CONFIRM: &str = "remove-registration-confirm";
const CLOSE: &str = "remove-registration-close";

fn preview(workspace: bool) -> Value {
    if workspace {
        json!({"result":{
            "workspace":{"workspace_id":"wk-studio","name":"Studio"},"shared":true,
            "projects":[{"project_id":"pj-atlas","name":"Atlas"}],"projects_total":1,
            "computers":[], "effects":[{"code":"workspace_removed"},{"code":"projects_unplaced","count":1}],
            "plan_digest":"b".repeat(64)
        }})
    } else {
        json!({"result":{
            "project":{"project_id":"pj-notes","name":"Field Notes"},"shared":true,
            "computers":[{"machine_id":"a".repeat(32),"name":"Workshop","folders":1}],
            "effects":[{"code":"registration_removed"},{"code":"folders_kept"}],
            "plan_digest":"a".repeat(64)
        }})
    }
}

fn opened(calls: &Calls, workspace: bool, answer: Value) -> Runtime<App> {
    let mut rt = request_preview(calls, workspace, answer, false);
    until(&mut rt, |rt| {
        rect_of(rt, CLOSE).is_some() && top_of(rt, "Checking what will change…").is_none()
    });
    assert!(calls.writes().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    rt
}

fn request_preview(calls: &Calls, workspace: bool, answer: Value, delay: bool) -> Runtime<App> {
    request_preview_at((980., 640.), calls, workspace, answer, delay)
}

fn request_preview_at(
    size: (f32, f32),
    calls: &Calls,
    workspace: bool,
    answer: Value,
    delay: bool,
) -> Runtime<App> {
    let mut rt = window(size, calls, move |op, p| match op {
        Op::WorkspaceRemovePreview if workspace => {
            assert_eq!(p, json!({"workspace_id":"wk-studio"}));
            Some(answer.clone())
        }
        Op::ProjectRemovePreview if !workspace => {
            assert_eq!(p, json!({"project_id":"pj-notes"}));
            Some(answer.clone())
        }
        Op::ProjectRemove if !workspace => {
            Some(json!({"result":{"project_id":"pj-notes","generation":9}}))
        }
        Op::WorkspaceRemove if workspace => Some(
            json!({"result":{"workspace_id":"wk-studio","projects_unplaced":1,"generation":9}}),
        ),
        _ => None,
    });
    let (pick, more, label) = if workspace {
        (
            "projects-workspace:wk-studio",
            "projects-button-workspace-more",
            "Remove workspace…",
        )
    } else {
        (
            "projects-project:pj-notes",
            "projects-button-more",
            "Remove project…",
        )
    };
    press(&mut rt, pick);
    until(&mut rt, |rt| rect_of(rt, more).is_some());
    tab_to(&mut rt, more);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| top_of(rt, label).is_some());
    // Removal is last, after Rename and any Move to choices on a project.
    let index = if workspace { 0 } else { 2 };
    let entry = format!("menu-item-{index}");
    for _ in 0..index {
        key(&mut rt, Key::Down);
    }
    until(&mut rt, |rt| keys::focused(rt).as_deref() == Some(&entry));
    crate::gate::take_authorized();
    if delay {
        rt.update(|s, _| s.data.projects.delayed_removals = Some(Vec::new()));
    }
    key(&mut rt, Key::Enter);
    rt
}

#[test]
fn verification_words_project_removal_always_announces_its_question() {
    let calls = Calls::default();
    let mut rt = opened(&calls, false, preview(false));
    let spoken = format!(
        "Remove project. {}",
        alfonso_core::panes::projects::removal::VERIFY
    );
    for setting in ["app_only", "prompt"] {
        rt.update(|s, _| crate::source::verification_words::pictured(&mut s.data, setting));
        settle(&mut rt, 1);
        assert!(
            rt.accessibility_tree()
                .nodes
                .iter()
                .any(|(_, node)| node.label() == Some(spoken.as_str())),
            "{setting}: the service asks without an operation name"
        );
    }
    assert!(calls.writes().is_empty());
}

#[test]
fn registration_removal_has_a_quiet_paragraph_but_no_records_section() {
    for (width, height) in [(1440, 900), (640, 650)] {
        let calls = Calls::default();
        let mut reply = preview(false);
        reply["result"]["effects"]
            .as_array_mut()
            .unwrap()
            .push(json!({"code": "folder_approvals_removed", "count": 1}));
        let mut rt = request_preview_at((width as f32, height as f32), &calls, false, reply, false);
        until(&mut rt, |rt| rect_of(rt, CONFIRM).is_some());
        assert!(top_of(&rt, "One folder approval on this computer ends. Future backups no longer include these folders as part of this project. Its memories, notes and chat summaries stay where they are. No Fonso uses them any more.").is_some());
        assert!(top_of(&rt, "Also delete").is_none());
        assert!(top_of(&rt, "What stays").is_none());
        assert!(calls.writes().is_empty());

        if let Some(folder) = std::env::var_os("ALFONSO_REMOVAL_PICTURES") {
            rt.update(|s, _| s.windows.first_mut().gate.look_only());
            let pixels = crate::screen_tests::gpu::Pictures::sized(width, height).capture(&mut rt);
            let path = std::path::Path::new(&folder).join(format!(
                "projects-removal-registration-{width}x{height}.png"
            ));
            rune::render::write_png(&path, width, height, &pixels).unwrap();
        }
    }
}

/// Only once Magic Context said that it lists its projects.
#[test]
fn the_review_says_where_what_stays_is_found() {
    use alfonso_core::magic_context::removed::FOUND_UNDER;
    use alfonso_core::wire::memories::{Failure, RefusalKind, StoredProjects};
    let none = StoredProjects {
        projects: Vec::new(),
        unmanaged_unchecked: false,
    };
    let refused = || {
        Err(Failure::Refused {
            kind: RefusalKind::Other("unknown_method".into()),
            message: String::new(),
        })
    };
    for (answer, listed) in [
        (None, false),
        (Some(refused()), false),
        (Some(Ok(none)), true),
    ] {
        let mut rt = opened(&Calls::default(), false, preview(false));
        if let Some(answer) = answer {
            rt.update(move |s, _| {
                crate::shown::Shown::quiet(&mut s.data.magic_context)
                    .removed
                    .take_stored(answer)
            });
            for _ in 0..4 {
                rt.frame(0.);
            }
        }
        let stays = rt.elements().into_iter().find_map(|e| {
            e.text
                .filter(|words| words.contains("Its memories, notes and chat summaries stay"))
        });
        let says = stays.expect("what stays").ends_with(FOUND_UNDER);
        assert_eq!(says, listed);
    }
}

#[test]
fn project_and_workspace_have_different_confirmed_effects_and_targets() {
    for workspace in [false, true] {
        let calls = Calls::default();
        let mut rt = opened(&calls, workspace, preview(workspace));
        let (op, id, field, digest, words) = if workspace {
            (
                Op::WorkspaceRemove,
                "wk-studio",
                "workspace_id",
                "b",
                "Its project stays in CortexKit under No workspace.",
            )
        } else {
            (
                Op::ProjectRemove,
                "pj-notes",
                "project_id",
                "a",
                "This removes the project from CortexKit on all your computers. Its folders and files stay on disk.",
            )
        };
        assert!(top_of(&rt, words).is_some());
        assert!(rect_of(&rt, CONFIRM).is_some());
        assert!(rt.elements().iter().any(|e| !e.exiting
            && e.text.as_deref().is_some_and(
                |t| t.contains("all your computers") && t.contains("files stay on disk")
            )));
        let says_what_stays = rt.elements().iter().any(|e| {
            let words = e.text.as_deref().unwrap_or_default();
            !e.exiting && words.contains("Its memories, notes and chat summaries stay")
        });
        assert_eq!(says_what_stays, !workspace);
        assert!(top_of(&rt, "What stays").is_none());
        if !workspace {
            let elements = rt.elements();
            let button = elements
                .iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(CONFIRM))
                .unwrap();
            assert_eq!(
                button.label.as_deref(),
                Some("Remove project. This computer asks you to verify it’s you.")
            );
            assert!(top_of(&rt, "This computer asks you to verify it’s you.").is_none());
        }
        // Opening a project page checks its own list; the workspace page
        // doesn't. In either case removal itself refreshes the list once.
        let lists = || {
            calls
                .ops()
                .iter()
                .filter(|o| **o == Op::ProjectsEnumerate)
                .count()
        };
        let before = lists();
        if workspace {
            tab_to(&mut rt, CONFIRM);
            key(&mut rt, Key::Enter);
        } else {
            press(&mut rt, CONFIRM);
        }
        until(&mut rt, |rt| {
            rt.state.panes.projects.sending.is_none()
                && calls.writes().len() == 1
                && rect_of(rt, CONFIRM).is_none()
        });
        let writes = calls.writes();
        assert_eq!(writes[0].0, op);
        let params = &writes[0].1["params"];
        assert_eq!(params.as_object().unwrap().len(), 3);
        assert_eq!(params[field], id);
        assert_eq!(params["plan_digest"], digest.repeat(64));
        assert!(!params["request_key"].as_str().unwrap().is_empty());
        let approvals = crate::gate::take_authorized();
        assert_eq!(approvals.len(), 1);
        assert_eq!(approvals[0].target, id);
        assert_eq!(approvals[0].kind, op.name());
        assert_eq!(
            serde_json::from_str::<Value>(&approvals[0].choice).unwrap(),
            writes[0].1
        );
        key(&mut rt, Key::Enter);
        settle(&mut rt, 3);
        assert_eq!(calls.writes().len(), 1);
        assert_eq!(lists(), before + 1);
    }
}

#[test]
fn the_review_only_mentions_backups_for_computers_with_project_folders() {
    let mut answer = preview(false);
    answer["result"]["computers"][0]["folders"] = json!(0);
    let calls = Calls::default();
    let rt = opened(&calls, false, answer);
    assert!(rect_of(&rt, CONFIRM).is_some());
    assert!(
        !rt.elements().iter().any(|e| !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|text| text.contains("0 folders")
                    || text.contains("back up these folders")
                    || text.contains("Future backups")))
    );
    drop(rt);
    let calls = Calls::default();
    let rt = opened(&calls, false, preview(false));
    assert!(top_of(&rt, "Workshop · 1 folder").is_none());
    assert!(rt.elements().iter().any(|e| {
        !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|text| text.contains("Future backups"))
    }));
    assert!(calls.writes().is_empty());
}

#[test]
fn the_shared_registration_preview_does_not_read_the_folder_list_as_membership() {
    use super::computers::{
        FLEET, WORKSHOP, WORKSHOP_BOX, computer, pairing, place, workshop_listing,
    };
    let workshop = computer(&workshop_listing());
    let mut w = place(
        (1280., 800.),
        FLEET,
        &[pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop)],
        |_| {},
    );
    w.show(Pick::Project("pj-notes".into()));
    w.until("the selected project and its computer", |rt| {
        rect_of(rt, "projects-button-more").is_some()
            && rt.state.data.project_computers.this_computer().is_some()
    });
    w.rt.update(|s, _| {
        w.calls.install(s, |op, _| {
            (op == Op::ProjectRemovePreview).then(|| {
                let mut reply = preview(false);
                reply["result"]["computers"] = json!([
                    {"machine_id":"a".repeat(32), "folders":0},
                    {"machine_id":WORKSHOP_BOX, "folders":1}
                ]);
                reply
            })
        });
    });
    press(&mut w.rt, "projects-button-more");
    w.until("the removal menu", |rt| {
        top_of(rt, "Remove project…").is_some()
    });
    press(&mut w.rt, "menu-item-2");
    w.until("the shared registration review", |rt| {
        rect_of(rt, CONFIRM).is_some()
            && top_of(rt, "This removes the project from CortexKit on all your computers. Its folders and files stay on disk.").is_some()
    });
    assert!(!w.rt.elements().iter().any(|e| {
        !e.exiting
            && e.text.as_deref().is_some_and(|text| {
                text.contains("0 folders")
                    || text.contains("Workshop · 1 folder")
                    || text.contains(WORKSHOP_BOX)
            })
    }));
    key(&mut w.rt, Key::Escape);
    assert!(w.calls.writes().is_empty());
}

#[test]
fn cancel_escape_or_unfocused_return_never_removes() {
    for method in 0..3 {
        let calls = Calls::default();
        let mut rt = opened(&calls, false, preview(false));
        assert!(rect_of(&rt, CONFIRM).is_some());
        match method {
            0 => press(&mut rt, CLOSE),
            1 => key(&mut rt, Key::Escape),
            _ => key(&mut rt, Key::Enter),
        }
        until(&mut rt, |rt| rect_of(rt, CLOSE).is_none());
        assert!(calls.writes().is_empty());
        assert!(crate::gate::take_authorized().is_empty());
    }
}

#[test]
fn active_alfonso_or_stale_preview_cannot_offer_a_removal() {
    let mut wrong = preview(false);
    wrong["result"]["project"]["project_id"] = json!("other");
    let mut unknown = preview(false);
    unknown["result"]["effects"][1]["code"] = json!("unknown_consequence");
    for answer in [
        wrong,
        unknown,
        json!({"code":"bound_by_live_agent","message":"busy","detail":{"agent_ids":["agent_0000000000000011"]}}),
        json!({"code":"folder_job_running","message":"busy"}),
    ] {
        let calls = Calls::default();
        let mut rt = opened(&calls, false, answer);
        assert!(rect_of(&rt, CONFIRM).is_none());
        key(&mut rt, Key::Enter);
        settle(&mut rt, 3);
        assert!(calls.writes().is_empty());
    }
}

#[test]
fn removal_registration_only_offers_the_blocking_fonsos_details() {
    let sample = window_of((980., 640.));
    let id = sample.state.model.agents[0].id.clone();
    let refusal =
        || json!({"code":"bound_by_live_agent","message":"busy","detail":{"agent_ids":[id]}});
    let calls = Calls::default();
    let mut rt = opened(&calls, false, refusal());
    let details = super::super::removal::review::DETAILS;
    until(&mut rt, |rt| rect_of(rt, details).is_some());
    keys::tab_to(&mut rt, details);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        crate::dialog::details::shown_agent(&rt.state, rt.state.windows.first_id())
            == Some(id.as_str())
    });
    assert!(calls.writes().is_empty());

    let mut workspace = opened(&Calls::default(), true, refusal());
    assert!(rect_of(&workspace, details).is_none());
    assert!(
        workspace
            .elements()
            .iter()
            .any(|element| element
                .text
                .as_deref()
                .is_some_and(|words| words.starts_with(
                    "A Fonso still works here. Move or retire it before removing this registration."
                )))
    );
    key(&mut workspace, Key::Escape);
}

#[test]
fn a_confirmation_that_cannot_name_every_computer_stops_without_a_retry() {
    let refused = || json!({"code":"operator_summary_too_long","message":"unavailable"});
    for during_preview in [true, false] {
        let calls = Calls::default();
        let mut rt = opened(
            &calls,
            false,
            if during_preview {
                refused()
            } else {
                preview(false)
            },
        );
        if !during_preview {
            rt.update(|s, _| {
                calls.install(s, move |op, _| (op == Op::ProjectRemove).then(refused));
            });
            press(&mut rt, CONFIRM);
            until(&mut rt, |rt| {
                calls.writes().len() == 1 && rt.state.panes.projects.sending.is_none()
            });
        }
        assert!(
            top_of(
                &rt,
                "This computer can’t name every affected computer when you verify it’s you. Nothing was removed."
            )
            .is_some()
        );
        assert!(rect_of(&rt, CONFIRM).is_none());
        key(&mut rt, Key::Enter);
        settle(&mut rt, 3);
        let expected = usize::from(!during_preview);
        assert_eq!(calls.writes().len(), expected);
        assert_eq!(crate::gate::take_authorized().len(), expected);
        assert_eq!(
            calls
                .ops()
                .iter()
                .filter(|&&op| op == Op::ProjectRemovePreview)
                .count(),
            1
        );
    }
}

fn release_under_cover(rt: &mut Runtime<App>) {
    use crate::dialog::Dialog;
    rt.update(|s, tx| {
        s.cover_with_reader(
            tx.window_key(),
            Dialog::SettingsProtection("lock".into()),
            None,
        );
        let delayed = s.data.projects.delayed_removals.take().unwrap();
        assert_eq!(delayed.len(), 1);
        s.data.projects.events.extend(delayed);
    });
    until(rt, |rt| {
        rt.state.data.projects.events.is_empty() && rt.state.panes.projects.sending.is_none()
    });
    assert!(matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(Dialog::SettingsProtection(_))
    ));
    rt.update(|s, tx| s.close_dialog(tx.window_key()));
    settle(rt, 3);
}

#[test]
fn a_covered_workspace_removal_keeps_the_preview_without_confirming_it() {
    let calls = Calls::default();
    let mut rt = request_preview(&calls, true, preview(true), true);
    until(&mut rt, |rt| {
        top_of(rt, "Checking what will change…").is_some()
    });
    release_under_cover(&mut rt);
    assert!(top_of(&rt, "Its project stays in CortexKit under No workspace.").is_some());
    assert!(rect_of(&rt, CONFIRM).is_some());
    assert!(calls.writes().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn a_covered_workspace_removal_keeps_its_reply_beneath_the_cover() {
    for refused in [false, true] {
        let calls = Calls::default();
        let mut rt = opened(&calls, true, preview(true));
        rt.update(|s, _| s.data.projects.delayed_removals = Some(Vec::new()));
        if refused {
            rt.update(|s, _| {
                calls.install(s, |op, _| {
                    (op == Op::WorkspaceRemove)
                        .then(|| json!({"code":"operator_declined","message":"declined"}))
                })
            });
        }
        press(&mut rt, CONFIRM);
        assert_eq!(calls.writes().len(), 1);
        assert!(matches!(
            rt.state.panes.projects.sending,
            Some(Target::Removal(_))
        ));
        release_under_cover(&mut rt);
        let expected = if refused {
            "Removal cancelled. Nothing was removed."
        } else {
            "Workspace removed. No projects or files were deleted."
        };
        assert!(top_of(&rt, expected).is_some(), "expected {expected}");
        assert!(top_of(&rt, "Waiting for you to verify it\u{2019}s you…").is_none());
        assert!(rect_of(&rt, CONFIRM).is_none());
        assert_eq!(calls.writes().len(), 1);
    }
}

#[test]
fn changing_the_connection_or_registry_retires_the_confirmation() {
    for link in [false, true] {
        let calls = Calls::default();
        let mut rt = opened(&calls, false, preview(false));
        let original = rect_of(&rt, CONFIRM).unwrap();
        rt.update(move |s, _| {
            if link {
                s.data.sign_ins_transport_epoch = Some(8);
            } else {
                s.data.projects.facts_epoch += 1;
            }
        });
        click(&mut rt, original);
        settle(&mut rt, 3);
        assert!(rect_of(&rt, CONFIRM).is_none());
        assert!(calls.writes().is_empty());
        assert!(crate::gate::take_authorized().is_empty());
    }
}
