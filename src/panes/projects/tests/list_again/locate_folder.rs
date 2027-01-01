use super::super::keys::tab_to;
use super::*;
use alfonso_core::wire::health::ModuleNames;

const OLD: &str = "/fixture/atlas";
const NEW: &str = "/other/Atlas";

fn catalog(method: &str, capability: &str) -> ModuleNames {
    let catalog = serde_json::from_value(json!({"generation": 1, "modules": [{
        "module_id":"entorhinal", "control_ops":[], "ready":true,"nonce_verified":true,
        "capabilities":{"provides":[capability],"requires":[],"must_never_reach":[]},
        "roles":[{"role":"management_surface","operations":[{"name":method,"kind":"mutate"}],
            "config_schema":{},"observability":[],"identity_scope":[]}]
    }]}))
    .unwrap();
    ModuleNames::from_catalog(&catalog)
}

fn offers() -> ModuleNames {
    catalog("project.relocate_root", "project-relocate-root/v1")
}

fn id(rt: &Runtime<App>, part: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .find(|key| key.starts_with(&format!("projects-locate-{part}-")) && !key.ends_with("-row"))
}

fn button(rt: &mut Runtime<App>, part: &str) -> String {
    until(rt, |rt| id(rt, part).is_some());
    id(rt, part).unwrap()
}

fn start(
    calls: &Calls,
    rows: &Listed,
    width: f32,
    mut reply: impl FnMut(Value) -> Value + Send + 'static,
) -> Runtime<App> {
    atlas_unavailable(rows);
    rows.lock().unwrap()["result"]["projects"][0]["rootRecords"][0]["registrationRevision"] =
        json!("original");
    let mut list = answer(rows);
    let mut rt = window((width, 940.), calls, move |op, params| {
        if op == Op::ProjectRelocateRoot {
            Some(reply(params))
        } else {
            list(op, params)
        }
    });
    rt.update(|s, _| *s.data.module_names = offers());
    press(&mut rt, ATLAS);
    until(&mut rt, |rt| {
        lists(calls) >= 2
            && rt.state.data.projects.list_pending.is_none()
            && id(rt, "open").is_some()
    });
    rt
}

fn choose(rt: &mut Runtime<App>) {
    let open = button(rt, "open");
    press(rt, &open);
    assert_eq!(rt.file_dialog().unwrap().0, rune::FileDialogKind::Folder);
    rt.resolve_file_dialog(Some(NEW.into())).unwrap();
    button(rt, "Approve");
    for path in [OLD, NEW] {
        assert!(top_of(rt, path).is_some(), "missing path {path}");
    }
}

fn moved(rows: &Listed) -> Value {
    let mut list = rows.lock().unwrap();
    let project = &mut list["result"]["projects"][0];
    project["roots"] = json!([NEW]);
    project["rootRecords"] = json!([{"root":NEW,"registrationEpoch":"next","identity":"bound","approval":{"state":"approved"},"replacedRoots":[OLD]}]);
    json!({"result":{"project":project,"fromRoot":OLD,"toRoot":NEW,"replacedRoots":[OLD],"affectedAgents":[]}})
}

#[test]
fn locate_folder_needs_both_capability_and_operation() {
    let calls = Calls::default();
    let mut rt = start(&calls, &listed(), 1400., |_| panic!());
    for service in [
        catalog("enumerate", "project-relocate-root/v1"),
        catalog("project.relocate_root", "other/v1"),
        ModuleNames::default(),
    ] {
        rt.update(|s, _| *s.data.module_names = service);
        settle(&mut rt, 3);
        assert!(id(&rt, "open").is_none());
        assert!(atlas_is_drawn(&rt));
    }
    assert!(calls.writes().is_empty());
}

#[test]
fn locate_folder_unproven_needs_a_new_press_for_this_target() {
    let calls = Calls::default();
    let before = listed();
    let after = before.clone();
    let mut rt = start(&calls, &before, 1400., move |params| {
        assert_eq!(params["projectId"], "pj-atlas");
        assert_eq!(params["fromRoot"], OLD);
        assert_eq!(params["toRoot"], NEW);
        assert_eq!(params["expectedRegistrationRevision"], "original");
        assert!(params.get("expectedRegistrationEpoch").is_none());
        if params.get("confirmToken").is_none() {
            json!({"code":"different_target","message":"unverified","detail":{"which":"toRoot","root":NEW,"reason":"different_folder","confirmToken":"test-proof"}})
        } else {
            assert_eq!(params["confirmToken"], "test-proof");
            moved(&after)
        }
    });
    crate::gate::take_authorized();
    choose(&mut rt);
    assert!(calls.writes().is_empty());
    let approve = button(&mut rt, "Approve");
    tab_to(&mut rt, &approve);
    key(&mut rt, Key::Enter);
    let confirm = button(&mut rt, "Confirm");
    assert!(top_of(&rt, "Is this the same project?").is_some());
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.text.as_deref().is_some_and(|t| t.contains("test-proof")))
    );
    assert_eq!(calls.writes().len(), 1);
    assert!(rect_of(&rt, &approve).is_none());
    tab_to(&mut rt, &confirm);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| top_of(rt, "Folder updated").is_some());
    let writes = calls.writes();
    assert_eq!(writes.len(), 2);
    assert_ne!(
        writes[0].1["params"]["requestKey"],
        writes[1].1["params"]["requestKey"]
    );
    let allowed = crate::gate::take_authorized();
    assert_eq!(allowed.len(), 2);
    assert!(
        allowed
            .iter()
            .all(|op| op.kind == "project.relocate_root" && !op.choice.contains("test-proof"))
    );
}

#[test]
fn locate_folder_a_lost_reply_only_refreshes_until_the_replacement_is_proved() {
    let calls = Calls::default();
    let list = listed();
    let mut rt = start(&calls, &list, 740., |_| json!({"result":{}}));
    choose(&mut rt);
    let n = lists(&calls);
    let approve = button(&mut rt, "Approve");
    press(&mut rt, &approve);
    let check = button(&mut rt, "Check");
    until(&mut rt, |rt| {
        lists(&calls) > n && rt.state.data.projects.list_pending.is_none()
    });
    assert!(top_of(&rt, "Folder updated").is_none());
    moved(&list);
    press(&mut rt, &check);
    until(&mut rt, |rt| top_of(rt, "Folder updated").is_some());
    assert_eq!(calls.writes().len(), 1);
    assert_eq!(lists(&calls), n + 2);
}

#[test]
fn locate_folder_a_reused_missing_path_needs_another_review() {
    let calls = Calls::default();
    let rows = listed();
    let replaced = rows.clone();
    let mut rt = start(&calls, &rows, 1400., move |params| {
        assert_eq!(params["expectedRegistrationRevision"], "original");
        replaced.lock().unwrap()["result"]["projects"][0]["rootRecords"][0]["registrationRevision"] =
            json!("reused");
        json!({"code":"binding_stale","message":"changed","detail":{"which":"fromRoot","root":OLD}})
    });
    choose(&mut rt);
    let approve = button(&mut rt, "Approve");
    let before = lists(&calls);
    press(&mut rt, &approve);
    until(&mut rt, |rt| {
        lists(&calls) > before
            && rt.state.data.projects.list_pending.is_none()
            && top_of(rt, "The folder changed").is_some()
    });
    for action in ["Retry", "Approve", "Confirm", "pick"] {
        assert!(
            id(&rt, action).is_none(),
            "old review still offers {action}"
        );
    }
    key(&mut rt, Key::Escape);
    choose(&mut rt);
    assert_ne!(approve, button(&mut rt, "Approve"));
    assert_eq!(calls.writes().len(), 1);
}

#[test]
fn locate_folder_escape_and_a_late_picker_do_not_write() {
    let calls = Calls::default();
    let mut rt = start(&calls, &listed(), 1400., |_| panic!());
    choose(&mut rt);
    key(&mut rt, Key::Escape);
    let open = button(&mut rt, "open");
    tab_to(&mut rt, &open);
    key(&mut rt, Key::Enter);
    assert!(rt.file_dialog().is_some());
    rt.update(|s, _| s.data.sign_ins_transport_epoch = Some(7));
    rt.resolve_file_dialog(Some(NEW.into())).unwrap();
    settle(&mut rt, 4);
    assert!(id(&rt, "Approve").is_none());
    assert!(calls.writes().is_empty());
}

#[test]
fn locate_folder_cannot_use_another_windows_review_or_a_press_on_an_old_listing() {
    let calls = Calls::default();
    let mut rt = start(&calls, &listed(), 1400., |_| panic!());
    choose(&mut rt);
    let approve = button(&mut rt, "Approve");
    let s = &rt.state;
    let first = s.windows.first_id();
    let pane = visible(s, first).unwrap();
    let action = draw::action(s, first, pane, Some(&approve)).unwrap();
    rt.update(|s, _| {
        s.open_test_window("other");
        let b = s.windows.id_of(Some("other"));
        pick_project_in(s, b, "pj-atlas");
        *s.windows.get_mut(b).gate = Gate::settled(crate::gate::now(s));
    });
    crate::gate::take_attempted();
    rt.set_window_key(Some("other"));
    rt.update(|s, tx| {
        let b = s.windows.id_of(tx.window_key());
        let other = visible(s, b).unwrap();
        assert!(draw::action(s, b, other, Some(&approve)).is_none());
        actions::activate(s, action, other, tx);
    });
    rt.set_window_key(None);
    settle(&mut rt, 3);
    let [x, y, width, height] = rect_of(&rt, &approve).unwrap();
    let (x, y) = (x + width / 2., y + height / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.update(|s, _| {
        let project = &mut s
            .data
            .projects
            .registry
            .as_mut()
            .unwrap()
            .projects
            .as_mut()
            .unwrap()[0];
        project.root_records.as_mut().unwrap()[0].registration_revision =
            Some("registered again".into());
    });
    rt.frame(0.);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(id(&rt, "Approve").is_none());
    assert!(crate::gate::take_attempted().is_empty());
    assert!(calls.writes().is_empty());
}

#[test]
fn locate_folder_refuses_git_internals_and_lets_the_person_choose_again() {
    let calls = Calls::default();
    let mut rt = start(&calls, &listed(), 1200., |_| {
        panic!("a Git directory cannot be registered")
    });
    let open = button(&mut rt, "open");
    press(&mut rt, &open);
    rt.resolve_file_dialog(Some("/other/Atlas/.git/objects".into()))
        .unwrap();
    let again = button(&mut rt, "pick");
    assert!(top_of(&rt, "This is Git’s own folder.").is_some());
    assert!(id(&rt, "Approve").is_none());
    assert!(calls.writes().is_empty());
    tab_to(&mut rt, &again);
    key(&mut rt, Key::Enter);
    rt.resolve_file_dialog(Some(NEW.into())).unwrap();
    button(&mut rt, "Approve");
    assert!(calls.writes().is_empty());
}

#[test]
fn locate_folder_stops_at_another_projects_exact_path_before_confirmation() {
    let calls = Calls::default();
    let rows = listed();
    {
        let mut held = rows.lock().unwrap();
        let projects = held["result"]["projects"].as_array_mut().unwrap();
        let mut second = projects[0].clone();
        second["projectId"] = json!("pj-orchard");
        second["name"] = json!("Orchard");
        second["roots"] = json!([NEW]);
        second["rootRecords"][0]["root"] = json!(NEW);
        projects.push(second);
    }
    let mut rt = start(&calls, &rows, 1200., |_| panic!("a folder already in use"));
    let open = button(&mut rt, "open");
    press(&mut rt, &open);
    rt.resolve_file_dialog(Some(NEW.into())).unwrap();
    until(&mut rt, |rt| {
        top_of(rt, "This folder belongs to Orchard").is_some()
    });
    for part in ["Approve", "Confirm", "Retry"] {
        assert!(id(&rt, part).is_none());
    }
    let choose_another = button(&mut rt, "pick");
    tab_to(&mut rt, &choose_another);
    key(&mut rt, Key::Enter);
    rt.resolve_file_dialog(Some("/other/Unused".into()))
        .unwrap();
    button(&mut rt, "Approve");
    assert!(top_of(&rt, "/other/Unused").is_some());
    assert!(calls.writes().is_empty());
}

#[test]
fn locate_folder_explains_the_chat_blocker_and_retries_only_on_a_press() {
    let rows: Vec<Value> = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/project-relocate-v1/chats-cannot-follow.json"
    )))
    .unwrap();
    for (case, heading) in [
        (
            "folder-check-work-running",
            "Wait for the project’s work to finish",
        ),
        (
            "folder-hold-turn-running",
            "Wait for the current reply to finish",
        ),
    ] {
        let reply = rows.iter().find(|r| r["case"] == case).unwrap()["reply"].clone();
        let calls = Calls::default();
        let mut rt = start(&calls, &listed(), 1200., move |_| reply.clone());
        choose(&mut rt);
        let approve = button(&mut rt, "Approve");
        press(&mut rt, &approve);
        let retry = button(&mut rt, "Retry");
        until(&mut rt, |rt| top_of(rt, heading).is_some());
        assert!(id(&rt, "Confirm").is_none() && id(&rt, "Approve").is_none());
        assert!(top_of(&rt, "Verify it’s you").is_none());
        assert!(top_of(&rt, "Verify it’s you here").is_none());
        assert!(top_of(&rt, NEW).is_some());
        tab_to(&mut rt, &retry);
        assert_eq!(calls.writes().len(), 1);
        key(&mut rt, Key::Enter);
        until(&mut rt, |_| calls.writes().len() >= 2);
        let writes = calls.writes();
        assert_eq!(writes.len(), 2);
        assert_eq!(writes[0], writes[1]);
    }
}

fn runner_too_old() -> Value {
    let rows: Vec<Value> = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/project-relocate-v1/chats-cannot-follow.json"
    )))
    .unwrap();
    rows.iter()
        .find(|r| r["case"] == "folder-check-runner-too-old")
        .unwrap()["reply"]
        .clone()
}

#[test]
fn locate_folder_version_block_uses_updates_only_when_the_part_has_one() {
    let reply = runner_too_old();
    for update in [None, Some("another-part"), Some("broca")] {
        let calls = Calls::default();
        let reply = reply.clone();
        let mut rt = start(&calls, &listed(), 1200., move |_| reply.clone());
        if let Some(id) = update {
            rt.update(move |s, _| locate::model_runner_update(s, id));
        }
        choose(&mut rt);
        let approve = button(&mut rt, "Approve");
        press(&mut rt, &approve);
        if update == Some("broca") {
            let updates = button(&mut rt, "Updates");
            assert!(top_of(&rt, "Update Model Runner first").is_some());
            assert!(id(&rt, "Check").is_none());
            tab_to(&mut rt, &updates);
            key(&mut rt, Key::Enter);
            until(&mut rt, |rt| top_of(rt, "This computer").is_some());
        } else {
            let check = button(&mut rt, "Check");
            assert!(
                top_of(
                    &rt,
                    "Model Runner can’t take its chats to another folder yet."
                )
                .is_some()
            );
            assert!(
                top_of(
                    &rt,
                    "Move the folder back to /fixture/atlas and press Check again."
                )
                .is_some()
            );
            assert!(id(&rt, "Updates").is_none());
            let before = lists(&calls);
            press(&mut rt, &check);
            until(&mut rt, |_| lists(&calls) > before);
        }
        assert!(id(&rt, "Retry").is_none());
        assert_eq!(calls.writes().len(), 1);
    }
}

#[test]
fn locate_folder_check_again_keeps_the_review_and_focus_until_its_read_answers() {
    use crate::test_support::waiting::observe;

    let rows = listed();
    let calls = Calls::default();
    let reply = runner_too_old();
    let mut rt = start(&calls, &rows, 1200., move |_| reply.clone());
    choose(&mut rt);
    let approve = button(&mut rt, "Approve");
    press(&mut rt, &approve);
    let check = button(&mut rt, "Check");
    tab_to(&mut rt, &check);
    rt.update(|s, _| s.data.projects.delayed_refresh = Some(Vec::new()));
    {
        let root = &mut rows.lock().unwrap()["result"]["projects"][0]["rootRecords"][0];
        root["identity"] = json!("bound");
        root["approval"] = json!({"state":"approved"});
    }
    let before = lists(&calls);
    let seen = observe(
        &mut rt,
        &check,
        |_| lists(&calls) > before,
        |rt| {
            rt.update(|s, _| {
                let replies = s.data.projects.delayed_refresh.take().unwrap();
                assert_eq!(replies.len(), 1);
                s.data.projects.events.extend(replies);
                s.wake_for_poll();
            })
        },
        |rt| {
            id(rt, "Check").is_none()
                && id(rt, "open").is_none()
                && rect_of(rt, ATLAS).is_some()
                && !atlas_is_drawn(rt)
        },
    );
    let moved = seen.while_waiting();
    assert!(moved.is_empty(), "{moved:?}");
    assert!(seen.waits_with_focus(), "{:?}", seen.focus_problem());
    assert_eq!(lists(&calls), before + 1);
    assert_eq!(calls.writes().len(), 1);
}

#[test]
fn locate_folder_busy_retry_reuses_the_request_but_a_repository_conflict_stops_it() {
    let calls = Calls::default();
    let mut first = true;
    let mut rt = start(&calls, &listed(), 1400., move |_| {
        if std::mem::take(&mut first) {
            json!({"code":"root_busy","message":"busy","detail":{"which":"fromRoot","root":OLD,"agents":[{"name":"Mira","state":"unknown"}]}})
        } else {
            json!({"code":"different_repository","message":"blocked","detail":{"which":"toRoot","root":NEW,"oldRepository":"studio/atlas","newRepository":"studio/demo"}})
        }
    });
    choose(&mut rt);
    let approve = button(&mut rt, "Approve");
    press(&mut rt, &approve);
    let retry = button(&mut rt, "Retry");
    assert!(rt.elements().iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|t| t.contains("Mira: Status unknown"))
    }));
    assert_eq!(calls.writes().len(), 1);
    tab_to(&mut rt, &retry);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        top_of(rt, "This is a different repository").is_some()
    });
    assert!(
        id(&rt, "Retry").is_none() && id(&rt, "Confirm").is_none() && id(&rt, "Approve").is_none()
    );
    let writes = calls.writes();
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0], writes[1]);
}
