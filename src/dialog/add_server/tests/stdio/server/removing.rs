//! Remove… on the page of an installed program: the question, the one
//! removal and the one settings change that a press on Remove sends, and what
//! the page says when either isn't done.

use alfonso_core::panes::catalog::add_server::stdio::side::removal as words;

use super::*;
use crate::views::Component;

const REMOVE: &str = "connections.remove_mcp";
const USES: &str = "plugin_access.list";
const OVERVIEW: &str = "connections.overview";

/// The side of a program that `count` Fonsos can use, every read answered.
fn used_by(count: u64) -> Runtime<App> {
    let mut rt = picked(&json!({ "enabled_for": count }));
    answer(&mut rt, TOOLS, tools_of("tools_before"));
    answer_list(&mut rt, RECORDED);
    answer_show(&mut rt, Some(settings(GENERATION, &online(), &json!({}))));
    rt
}

/// The question opened by Remove…, with the keyboard on Cancel.
fn asking(by: By, count: u64) -> Runtime<App> {
    let mut rt = used_by(count);
    let remove = remove_key(pane(&rt));
    by.press(&mut rt, &remove);
    let cancel = cancel_key(pane(&rt));
    wait(&mut rt, "the question opens on Cancel", |rt| {
        focused(rt).as_deref() == Some(cancel.as_str())
    });
    settle(&mut rt);
    for control in [&cancel, &box_key(pane(&rt))] {
        assert!(in_sight(&rt, control), "{control}");
    }
    rt
}

/// The same with Remove pressed and its request out.
fn removing() -> Runtime<App> {
    let mut rt = asking(By::Pointer, 0);
    let confirm = confirm_key(pane(&rt));
    press(&mut rt, &confirm);
    settle(&mut rt);
    assert_eq!(count(REMOVE), 1);
    rt
}

/// The same with the server removed, and its entry planned out.
fn planning() -> Runtime<App> {
    let mut rt = removing();
    answer(
        &mut rt,
        REMOVE,
        body(json!({ "result": { "outcome": "removed" } })),
    );
    answer_settling(
        &mut rt,
        Some(settings(GENERATION + 2, &online(), &json!({}))),
    );
    let (bases, edits) = edits_asked(&rt);
    assert_eq!(bases["mcp-stdio-adapter"], GENERATION + 2, "read afresh");
    assert_eq!(edits, [("/servers/notes".to_owned(), None)]);
    rt
}

/// The plan that takes the entry out.
fn taken_out() -> PlanView {
    let reply = json!({ "op": "config.plan", "view": {
        "base_revision": GENERATION,
        "digest": PLAN,
        "plan": { "changeset": { "apply_plan": {}, "fields": [{
            "apply": "live", "module_id": "mcp-stdio-adapter",
            "new": { "kind": "absent" }, "new_source": "default",
            "old": { "kind": "value", "value": online() }, "old_source": "user",
            "path": "/servers/notes", "project_id": null, "reasons": [],
        }] } },
        "unstamped": false,
    }});
    decode_plan(&serde_json::to_vec(&reply).unwrap()).unwrap()
}

/// The overview without the program.
fn without_it() -> Result<Vec<u8>, CallError> {
    let mut left: Value = serde_json::from_slice(&overview_with(&json!({})).unwrap()).unwrap();
    left["connections"].as_array_mut().unwrap().remove(0);
    left["digest"] = json!(format!("sha256:{:064x}", 7));
    body(left)
}

fn line(rt: &Runtime<App>) -> String {
    element(rt, "catalog-program-remove-users")
        .and_then(|line| line.text)
        .expect("the line about the Fonsos")
}

#[test]
fn verification_words_removing_a_server_uses_the_named_service_question() {
    use alfonso_core::panes::computer_check;
    use alfonso_core::wire::health::ModuleNames;

    let mut rt = asking(By::Pointer, 0);
    assert!(shows(&rt, computer_check::VERIFY));
    let confirm = confirm_key(pane(&rt));
    let before = rect_of(&rt, &confirm).unwrap();
    rt.update(|s, _| {
        let catalog = serde_json::from_value(json!({"generation": 1, "modules": [{
            "module_id": "plexus", "ready": true, "control_ops": [], "roles": [],
            "confirm_operations": [REMOVE]
        }]}))
        .unwrap();
        s.data
            .apply_module_names(ModuleNames::from_catalog(&catalog));
        crate::source::verification_words::pictured(&mut s.data, "app_only");
    });
    wait(&mut rt, "no verification note beside Remove", |rt| {
        !shows(rt, computer_check::VERIFY)
    });
    assert_eq!(rect_of(&rt, &confirm).unwrap(), before);
    press(&mut rt, &confirm);
    wait(&mut rt, "removal is under way", |rt| {
        element(rt, "catalog-program-remove-progress")
            .and_then(|line| line.text)
            .as_deref()
            == Some(alfonso_core::panes::catalog::remove::REMOVING)
    });
    assert!(!shows(&rt, computer_check::WAITING));
    assert_eq!(count(REMOVE), 1);
}

#[test]
fn the_question_can_be_answered_at_once_and_the_names_take_the_counts_place() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = asking(by, 3);
        let asked = count(USES);
        assert!(asked >= 3, "one read for each Fonso here");
        for words in [
            "Remove Notes index?",
            words::TOOL_ANSWERS,
            words::ENTRY_GOES,
            "Verify it\u{2019}s you",
        ] {
            assert!(shows(&rt, words), "{words}");
        }
        assert_eq!(line(&rt), "3 Fonsos can\u{2019}t use it any more.");
        let confirm = confirm_key(pane(&rt));
        assert!(on(&rt, &confirm), "it waits for no name");
        let before = rect_of(&rt, &confirm).unwrap();
        for at in 0..asked {
            let state = if at < 3 { "granted" } else { "none" };
            answer(
                &mut rt,
                USES,
                body(json!({ "result": { "plugins": [{
                    "package": "@local/plugin-notes", "state": state,
                    "tag": "plugin:local.notes/v1", "title": "Notes index",
                }] } })),
            );
        }
        let names: Vec<String> = rt.state.model.agents[..3]
            .iter()
            .map(|agent| agent.name.clone())
            .collect();
        assert_eq!(
            line(&rt),
            format!(
                "{}, {} and {} can\u{2019}t use it any more.",
                names[0], names[1], names[2]
            )
        );
        assert_eq!(rect_of(&rt, &confirm).unwrap(), before, "nothing moves");

        // Return, which is on Cancel, closes it, and so does Escape.
        let end = if by == By::Keyboard {
            Key::Enter
        } else {
            Key::Escape
        };
        key(&mut rt, end);
        settle(&mut rt);
        assert!(element(&rt, &box_key(pane(&rt))).is_none(), "{by:?}");
        assert_eq!(focused(&rt), Some(remove_key(pane(&rt))));
        assert_eq!(count(REMOVE), 0);
        assert!(settings_calls(&rt).is_empty());
    }
}

/// The keyboard starts on Cancel, so the red button takes Return only once
/// the keyboard was moved to it.
#[test]
fn one_press_removes_the_server_then_its_entry_and_nothing_twice() {
    let mut rt = asking(By::Keyboard, 0);
    assert_eq!(count(USES), 0, "nobody uses it");
    assert!(element(&rt, "catalog-program-remove-users").is_none());
    let confirm = confirm_key(pane(&rt));
    enter(&mut rt, &confirm);
    settle(&mut rt);
    let requests = sent(REMOVE);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["params"], json!({ "connection_id": ID }));
    assert!(settings_calls(&rt).is_empty(), "the entry waits for it");
    assert!(!on(&rt, &confirm) && element(&rt, &cancel_key(pane(&rt))).is_none());
    drop(rt);

    let mut rt = planning();
    let reads = count(OVERVIEW);
    answer_sandbox_plan(&mut rt, Planned::Plans(vec![taken_out()]));
    assert_eq!(sent_so_far(&rt).applies, 1);
    assert!(shows(&rt, safety::waiting()), "this computer asks");
    answer_sandbox_apply(&mut rt, Answer::Applied(GENERATION + 3));
    assert!(shows(&rt, words::REMOVED), "also while it is still listed");
    answer(&mut rt, OVERVIEW, without_it());
    assert!(shows(&rt, words::REMOVED) && shows(&rt, "Notes index"));
    assert!(element(&rt, &remove_key(pane(&rt))).is_none());
    assert_eq!((count(REMOVE), count(OVERVIEW)), (1, reads));
    let sent = sent_so_far(&rt);
    assert_eq!((sent.plans, sent.applies, sent.discards), (1, 1, 0));
}

#[test]
fn a_declined_removal_leaves_the_page_as_it_was() {
    let mut rt = removing();
    answer(&mut rt, REMOVE, body(json!({ "outcome": "declined" })));
    assert!(shows(&rt, words::NOTHING_REMOVED));
    assert!(element(&rt, &box_key(pane(&rt))).is_none());
    assert!(on(&rt, &remove_key(pane(&rt))) && on(&rt, &change_key(pane(&rt))));
    assert!(settings_calls(&rt).is_empty());
}

#[test]
fn an_entry_that_stays_is_said_and_the_button_leads_to_the_settings() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = planning();
        answer_sandbox_plan(&mut rt, Planned::Plans(vec![taken_out()]));
        answer_sandbox_apply(&mut rt, Answer::Declined);
        answer(&mut rt, OVERVIEW, without_it());
        assert!(shows(&rt, words::LEFT));
        assert_eq!(count(REMOVE), 1);
        let button = settings_key(pane(&rt));
        by.press(&mut rt, &button);
        settle(&mut rt);
        assert!(
            rt.state
                .shown_panes(crate::state::FIRST)
                .iter()
                .any(|(_, component)| *component == Component::Settings),
            "{by:?}"
        );
    }
}

#[test]
fn a_lost_removal_is_read_back_from_the_overview() {
    let mut rt = removing();
    let reads = count(OVERVIEW);
    answer(&mut rt, REMOVE, lost());
    assert_eq!(count(OVERVIEW), reads + 1);
    answer(
        &mut rt,
        OVERVIEW,
        overview_with(&json!({ "enabled_for": 0 })),
    );
    assert!(shows(
        &rt,
        "No answer came. Notes index is still installed."
    ));
    assert!(on(&rt, &remove_key(pane(&rt))));

    let mut rt = removing();
    answer(&mut rt, REMOVE, lost());
    answer(&mut rt, OVERVIEW, lost());
    assert!(shows(
        &rt,
        "Couldn\u{2019}t tell whether Notes index was removed."
    ));
    let check = check_key(pane(&rt));
    assert!(on(&rt, &check));

    let mut rt = removing();
    answer(&mut rt, REMOVE, lost());
    answer(&mut rt, OVERVIEW, without_it());
    assert_eq!(sent_so_far(&rt).shows, 1, "it is gone: now its entry");
    assert_eq!(count(REMOVE), 1);
}

/// A server whose entry is gone says so, and its removal touches no settings.
#[test]
fn a_server_missing_in_the_settings_is_removed_without_them() {
    let mut rt = picked(&json!({
        "enabled_for": 0,
        "state": "degraded",
        "start_error": "server_not_configured",
    }));
    let mut list: Value = serde_json::from_slice(RECORDED).unwrap();
    list["rows"].as_array_mut().unwrap().remove(1);
    answer_list(&mut rt, &serde_json::to_vec(&list).unwrap());
    let show = settings(GENERATION, &online(), &json!({}));
    let mut servers: Show = show;
    servers
        .effective
        .pointer_mut("/servers")
        .and_then(Value::as_object_mut)
        .unwrap()
        .remove("notes");
    let bare = json!({
        "base_generation": GENERATION,
        "effective": servers.effective,
        "layers": [{ "document": servers.effective, "layer": "user" }],
        "module_id": "mcp-stdio-adapter",
        "op": "config.show",
        "sources": {},
        "stamped": true,
    });
    let bare = decode_show(&serde_json::to_vec(&bare).unwrap()).unwrap();
    answer_show(&mut rt, Some(bare));
    assert!(shows(&rt, rules::MISSING));
    assert!(!shows(&rt, rules::UNREAD), "nothing to try again");
    assert!(element(&rt, &change_key(pane(&rt))).is_none());
    let remove = remove_key(pane(&rt));
    press(&mut rt, &remove);
    settle(&mut rt);
    assert!(shows(&rt, words::TOOL_ANSWERS) && !shows(&rt, words::ENTRY_GOES));
    let confirm = confirm_key(pane(&rt));
    press(&mut rt, &confirm);
    settle(&mut rt);
    answer(&mut rt, REMOVE, body(json!({ "outcome": "removed" })));
    assert!(shows(&rt, words::REMOVED));
    assert!(settings_calls(&rt).is_empty());
}

/// A window a script drives opens no question, and a press on a question that
/// a picture brought about sends nothing.
#[test]
fn a_look_only_window_sends_nothing() {
    let mut rt = used_by(2);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let remove = remove_key(pane(&rt));
    press(&mut rt, &remove);
    settle(&mut rt);
    assert!(element(&rt, &box_key(pane(&rt))).is_none());
    assert_eq!(count(USES), 0);
    drop(rt);

    let mut rt = program_window();
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        let (_, scene) = scenes::SCENES
            .iter()
            .find(|(name, _)| *name == "catalog-mcp-program-remove")
            .expect("the picture of the question");
        scene(s);
    });
    settle(&mut rt);
    let confirm = confirm_key(pane(&rt));
    assert!(on(&rt, &confirm));
    press(&mut rt, &confirm);
    settle(&mut rt);
    assert_eq!(count(REMOVE), 0);
    assert!(on(&rt, &confirm), "the question stands");
    nothing_written(&rt);
}

/// Picking another row closes the question for good.
#[test]
fn the_question_ends_with_its_page() {
    let mut rt = asking(By::Pointer, 0);
    let pick = |rt: &mut Runtime<App>, pick: Pick| {
        let mut pick = Some(pick);
        rt.update(|s, _| {
            s.windows.first_mut().panes.catalog.pick = pick.take();
            s.wake_for_poll();
        });
        settle(rt);
    };
    pick(
        &mut rt,
        Pick::NotInstalled(super::super::local::NOTES.into()),
    );
    pick(&mut rt, Pick::LocalServer(ID.into()));
    assert!(element(&rt, &box_key(pane(&rt))).is_none());
    assert_eq!(count(REMOVE), 0);
}
