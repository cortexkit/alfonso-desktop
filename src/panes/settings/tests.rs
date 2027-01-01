use std::time::{Duration, Instant};

use alfonso_core::wire::Link;
use alfonso_core::wire::settings::{EditAction, decode_schema, lifecycle as watch};
use rune::{Runtime, Tx};
use serde_json::{Value, json};

use super::*;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::source::settings_reads::{Request, take_modules, take_news, take_schema};
use alfonso_core::panes::settings::words;

#[path = "account_order_tests.rs"]
mod account_order;
#[path = "approval_tests.rs"]
mod approval;
#[path = "autonomy_tests.rs"]
mod autonomy_level;
#[path = "browser_tests.rs"]
mod browser_line;
#[path = "check_tests.rs"]
mod check_page;
#[path = "dependency_tests.rs"]
mod dependencies;
#[path = "edges_tests.rs"]
mod edges;
#[path = "edit_tests.rs"]
mod edits;
#[path = "file_change_tests.rs"]
mod file_changes;
#[path = "command_tests.rs"]
mod flat_commands;
#[path = "foot_tests.rs"]
mod foot;
#[path = "form_tests.rs"]
mod forms;
#[path = "frame_tests.rs"]
mod frame;
#[path = "history_tests.rs"]
mod history;
#[path = "icon_tests.rs"]
mod icons;
#[path = "joint_tests.rs"]
mod joint;
#[path = "licenses_tests.rs"]
mod licenses;
#[path = "model_dialog_tests.rs"]
mod model_dialog;
#[path = "model_kinds_tests.rs"]
mod model_kinds;
#[path = "nested_tests.rs"]
mod nested;
#[path = "page_tests.rs"]
mod pages;
#[path = "placement_tests.rs"]
mod placement;
#[path = "plan_recorder_tests.rs"]
mod plan_recorder;
#[path = "press_tests.rs"]
mod presses;
#[path = "project_rows_tests.rs"]
mod project_rows;
#[path = "project_settings_tests.rs"]
mod project_settings;
#[path = "remote_builds_tests.rs"]
mod remote_builds;
#[path = "restart_tests.rs"]
mod restarts;
#[path = "review_dialog_tests.rs"]
mod review_dialog;
#[path = "rework_tests.rs"]
mod rework;
#[path = "routing_tests.rs"]
mod routing_page;
#[path = "safety_tests.rs"]
mod safety;
#[path = "saved_page_tests.rs"]
mod saved_pages;
#[path = "schedule_tests.rs"]
mod schedule;
#[path = "search_tests.rs"]
mod searches;
#[path = "source_mark_tests.rs"]
mod source_marks;
#[path = "spending_tests.rs"]
mod spending_page;
#[path = "stale_binding_tests.rs"]
mod stale_bindings;
#[path = "task_settings_tests.rs"]
mod task_settings;
#[path = "updates_tests.rs"]
mod updates;
#[path = "waiting_tests.rs"]
mod waiting;

fn pane_id(s: &App) -> u64 {
    s.view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find_map(|(id, part)| (part == Component::Settings).then_some(id))
        .unwrap()
}

fn window() -> Runtime<App> {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(Instant::now());
    });
    rt
}

#[test]
fn documentation_link_opens_the_current_module_by_keyboard_only_in_a_live_window() {
    use crate::panes::document::outside::Action;
    use alfonso_core::gate::Gate;

    let url = "https://docs.cortexkit.io/modules/aft/";
    for read_only in [false, true] {
        let mut rt = window();
        rt.update(|s, _| {
            scenes::fleet::aft(s);
            s.documents.outside = Some(Vec::new());
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            if read_only {
                s.windows.first_mut().gate.look_only();
            }
        });
        settle(&mut rt, 3);
        let pane = pane_id(&rt.state);
        rt.update(|_, tx| tx.focus(crate::holder::pane_key(pane), true));
        tab_to(&mut rt, &format!("settings-help-{pane}-{url}"));
        push(&mut rt, Key::Enter);
        settle(&mut rt, 3);
        let opened = rt.state.documents.outside.as_ref().unwrap();
        if read_only {
            assert!(opened.is_empty());
        } else {
            assert_eq!(opened, &[Action::Web(url.into())]);
        }
    }
}

#[test]
fn documentation_link_is_beside_the_module_title() {
    let mut rt = window();
    rt.update(|s, _| scenes::fleet::aft(s));
    settle(&mut rt, 3);
    let pane = pane_id(&rt.state);
    let link = format!("settings-help-{pane}-https://docs.cortexkit.io/modules/aft/");
    let [x, y, w, h] = rect_of(&rt, &link).expect("Code Tools help");
    let [left, top, width, height] = rect_of(&rt, &format!("settings-head-{pane}")).unwrap();
    assert!(w > 30. && h > 10. && x >= left && y >= top);
    assert!(x + w <= left + width + 1. && y + h <= top + height + 1.);
    rt.update(|s, _| scenes::fleet::daemon(s));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, &link).is_none());
    let guide = format!(
        "settings-help-{}-https://docs.cortexkit.io/how-it-works/settings/",
        pane_id(&rt.state)
    );
    assert!(rect_of(&rt, &guide).is_some());
}

fn show(rt: &mut Runtime<App>) {
    click(
        rt,
        rect_of(rt, "open-settings").expect("Settings rail button"),
    );
    settle(rt, 3);
}

fn linked(s: &mut App) {
    *s.data.link = Link::Connected {
        modules: 5,
        ready: 5,
    };
}

fn calls(rt: &Runtime<App>) -> &[Request] {
    rt.state.settings_reads.calls.as_deref().unwrap()
}

fn advance_reads(rt: &mut Runtime<App>, by: Duration) {
    rt.update(|s, _| *s.settings_reads.now.as_mut().unwrap() += by);
    settle(rt, 3);
}

fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 3);
}

fn push(rt: &mut Runtime<App>, key: Key) {
    press(rt, key, Mods::default());
}

fn page(rt: &mut Runtime<App>, id: &'static str) {
    rt.update(|s, tx| {
        go(s, pane_id(s), Page::Module(id.into()), tx);
    });
    settle(rt, 3);
}

fn has(rt: &Runtime<App>, text: &str) -> bool {
    top_of(rt, text).is_some()
}

fn modules(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        linked(s);
        s.data.settings.modules = Some(Ok(sample::roster()));
    });
    show(rt);
}

#[track_caller]
fn wait_for_settings(rt: &mut Runtime<App>, reached: impl Fn(&Runtime<App>) -> bool) {
    // Only a failure waits this long; a busy build server can take seconds.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !reached(rt) {
        if Instant::now() >= deadline {
            let drawn = rt.elements().into_iter().filter(|e| !e.exiting);
            let words: Vec<_> = drawn.filter_map(|e| e.text).collect();
            panic!("Settings did not reach the expected drawn state: {words:?}");
        }
        rt.frame(0.);
    }
}

fn focused(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.focused && element.key.as_deref() == Some(key))
}

#[track_caller]
fn tab_to(rt: &mut Runtime<App>, key: &str) {
    for _ in 0..48 {
        if focused(rt, key) {
            return;
        }
        push(rt, Key::Tab);
    }
    panic!("Tab did not reach {key}");
}

fn sample_form(properties: Value) -> Runtime<App> {
    let mut rt = window();
    let schema = decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": sample::READER,
            "schema_digest": "test-schema",
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap();
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, Page::Module(sample::READER.into()));
        sample::install(s, sample::with_defaults(schema));
    });
    rt
}

#[test]
fn settings_holds_the_disk_reading_without_drawing_it() {
    use alfonso_core::wire::disk;

    let sample: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/server-describe-disk-v1/low.json"
    ))
    .unwrap();
    let low: disk::DiskStatus = serde_json::from_value(sample["disk"].clone()).unwrap();
    let mut rt = window();
    rt.update(|s, _| take_news(&mut s.data, watch::News::Disk(disk::reading(Some(&low)))));
    assert_eq!(rt.state.data.disk_reading(), Some(&low));
    // The status bar's warning stands until a reading says otherwise.
    rt.update(|s, _| {
        use subc_client_rs::ConnectionState::{Dropped, Restored};
        crate::source::connection::connection_changed(&mut s.data, Dropped);
        crate::source::connection::connection_changed(&mut s.data, Restored { epoch: 2 });
    });
    assert_eq!(rt.state.data.disk_reading(), Some(&low));
    rt.update(|s, _| take_news(&mut s.data, watch::News::Disk(None)));
    assert!(rt.state.data.disk_reading().is_none());
}

#[test]
fn settings_warmup_reads_one_roster_and_at_most_four_pages_at_a_time() {
    let mut rt = window();
    rt.update(|s, _| linked(s));
    settle(&mut rt, 3);
    advance_reads(&mut rt, watch::WARM_AFTER - Duration::from_millis(1));
    assert!(calls(&rt).is_empty());
    advance_reads(&mut rt, Duration::from_millis(1));
    assert_eq!(calls(&rt), [Request::Modules]);

    let roster = sample::roster();
    let pages: Vec<_> = roster
        .modules
        .iter()
        .map(|row| Request::Schema(row.module_id.clone()))
        .collect();
    assert_eq!(pages.len(), 6);
    rt.update(|s, _| take_modules(&mut s.data, roster));
    settle(&mut rt, 3);
    assert_eq!(&calls(&rt)[1..], &pages[..4]);

    rt.update(|s, _| {
        take_schema(&mut s.data, sample::READER.into(), Ok(sample::reader().0));
    });
    settle(&mut rt, 3);
    assert_eq!(&calls(&rt)[1..], &pages[..5]);

    rt.update(|s, _| {
        take_schema(&mut s.data, sample::DAEMON.into(), Ok(sample::daemon().0));
    });
    settle(&mut rt, 3);
    assert_eq!(&calls(&rt)[1..], pages);
    advance_reads(&mut rt, watch::UNSHOWN_FOR);
    assert_eq!(calls(&rt).first(), Some(&Request::Modules));
    assert_eq!(&calls(&rt)[1..], pages);
}

#[test]
fn settings_never_warms_without_a_link_even_if_the_sample_model_says_connected() {
    let mut rt = window();
    advance_reads(&mut rt, watch::UNSHOWN_FOR);
    show(&mut rt);
    assert!(has(&rt, watch::NO_LINK));
    assert!(calls(&rt).is_empty());
    // Drop the stand-in connection: a live-looking sample isn't a live window.
    rt.update(|s, _| {
        s.settings_reads.calls = None;
        linked(s);
    });
    advance_reads(&mut rt, watch::UNSHOWN_FOR);
    assert!(has(&rt, watch::NO_LINK));
}

#[test]
fn settings_opens_one_watch_and_closes_it_only_after_a_minute_away() {
    let mut rt = window();
    rt.update(|s, _| linked(s));
    settle(&mut rt, 3);
    assert!(calls(&rt).is_empty());
    show(&mut rt);
    assert_eq!(calls(&rt), [Request::Watch]);
    rt.update(|s, _| s.show_page("Focus"));
    settle(&mut rt, 2);
    rt.update(|s, _| {
        *s.settings_reads.now.as_mut().unwrap() += watch::UNSHOWN_FOR - Duration::from_secs(1)
    });
    settle(&mut rt, 2);
    assert_eq!(calls(&rt), [Request::Watch, Request::Modules]);
    show(&mut rt);
    assert_eq!(calls(&rt), [Request::Watch, Request::Modules]);
    rt.update(|s, _| s.show_page("Focus"));
    settle(&mut rt, 2);
    rt.update(|s, _| *s.settings_reads.now.as_mut().unwrap() += watch::UNSHOWN_FOR);
    settle(&mut rt, 2);
    assert_eq!(
        calls(&rt),
        [Request::Watch, Request::Modules, Request::Close]
    );
    show(&mut rt);
    assert_eq!(
        calls(&rt),
        [
            Request::Watch,
            Request::Modules,
            Request::Close,
            Request::Watch
        ]
    );
}

#[test]
fn settings_already_showing_starts_its_watch_when_the_link_arrives() {
    let mut rt = window();
    show(&mut rt);
    assert!(has(&rt, watch::NO_LINK));
    assert!(calls(&rt).is_empty());
    rt.update(|s, _| linked(s));
    settle(&mut rt, 3);
    assert_eq!(calls(&rt), [Request::Watch]);
    assert!(!has(&rt, watch::NO_LINK));
    assert!(has(&rt, rules::MODULES_READING));
}

/// The list down the left: Appearance, then the modules with settings in
/// readable-name order, with no page of all modules. A press on a module
/// opens its page and reads its settings once.
#[test]
fn settings_lists_appearance_then_modules_and_a_press_reads_the_module_once() {
    let mut rt = window();
    modules(&mut rt);
    let pane = pane_id(&rt.state);
    let ordered = rules::ordered_modules(&rt.state.data.settings, &rt.state.data.module_names);
    let mut last = rect_of(&rt, &nav_key(pane, &Page::Appearance)).expect("Appearance")[1];
    for module in &ordered {
        let row = nav_key(pane, &Page::Module(module.module_id.clone()));
        let [_, y, _, _] = rect_of(&rt, &row).expect("a module's row");
        assert!(
            y > last,
            "{} should come after the preceding row",
            module.title
        );
        last = y;
    }
    assert!(!has(&rt, "All modules"));
    let reader = rect_of(&rt, &nav_key(pane, &Page::Module(sample::READER.into()))).unwrap();
    click(&mut rt, reader);
    settle(&mut rt, 3);
    assert_eq!(
        rt.state.windows.first().panes.settings.page,
        Page::Module(sample::READER.into())
    );
    assert!(has(&rt, "Sample reader"));
    rt.update(|s, _| take_schema(&mut s.data, sample::READER.into(), Ok(sample::reader().0)));
    settle(&mut rt, 3);
    assert_eq!(calls(&rt).iter().filter(|request| matches!(request, Request::Shows(read) if read.key().module_id == sample::READER)).count(), 1);
}

#[test]
fn settings_draws_each_row_by_one_rule_with_no_json_at_rest() {
    let mut rt = window();
    modules(&mut rt);
    rt.update(|s, _| {
        for reply in [sample::reader(), sample::flexible(), sample::aft()] {
            sample::install(s, reply);
        }
    });
    page(&mut rt, sample::READER);
    assert!(has(&rt, "4"));
    let reset = format!("settings-reset-{}-/limit", pane_id(&rt.state));
    assert!(
        rt.elements()
            .iter()
            .any(|el| { el.key.as_deref() == Some(&reset) && el.role == "button" && el.focusable })
    );
    assert!(!has(&rt, "{\"vault_ref\":\"sample-reference\"}"));
    assert!(
        rt.elements()
            .iter()
            // The group's only setting stands for it, under the group's name.
            .any(|e| e.role == "switch" && e.label.as_deref() == Some("group"))
    );
    page(&mut rt, sample::FLEXIBLE);
    assert!(!has(&rt, "{}"));
    assert!(
        rect_of(
            &rt,
            &fields::control_key(pane_id(&rt.state), "/language_server")
        )
        .is_some()
    );
    page(&mut rt, "aft");
    assert!(!has(&rt, "Editor schema address"));
    // AFT's optional features are sections of its page, never modules of
    // their own in the list down the left.
    let prefix = format!("settings-nav-{}-", pane_id(&rt.state));
    assert!(!rt.elements().iter().any(|e| {
        e.key.as_deref().is_some_and(|key| key.starts_with(&prefix))
            && e.label.as_deref() == Some("Meaning search")
    }));
}

#[test]
fn settings_fix_jump_opens_a_feature_and_the_entry_missing_a_required_member() {
    let mut rt = sample_form(json!({
        "outside": {"type":"integer", "default":0},
        "feature": {"type":"object", "x-ck-setup":{
            "feature":"example", "order":0, "recommended":{"/feature/enabled":true}
        }, "properties": {
            "enabled":{"type":"boolean", "default":false},
            "entries":{"type":"object", "default":{}, "additionalProperties": {
                "type":"object", "required":["name"],
                "properties":{"name":{"type":"string"}}
            }}
        }}
    }));
    let pane = pane_id(&rt.state);
    let outside = fields::control_key(pane, "/outside");
    let enabled = fields::control_key(pane, "/feature/enabled");
    wait_for_settings(&mut rt, |rt| rect_of(rt, &outside).is_some());
    // The feature's section is on the same page, folded while it is off.
    let folded = words::feature_folded(2);
    wait_for_settings(&mut rt, |rt| has(rt, &folded));
    assert!(rect_of(&rt, &enabled).is_none());
    tab_to(&mut rt, "settings-feature-/feature");
    push(&mut rt, Key::Enter);
    wait_for_settings(&mut rt, |rt| rect_of(rt, &enabled).is_some());
    rt.update(|s, _| {
        let key = key_for(s, crate::state::FIRST).unwrap();
        let mut forms = s.data.settings.draft_forms(&key).unwrap();
        assert_eq!(
            forms.add_key("/feature/entries", "team").unwrap(),
            "/feature/entries/team"
        );
    });
    tab_to(&mut rt, &enabled);
    push(&mut rt, Key::Enter);
    assert!(
        rect_of(&rt, &enabled).is_some(),
        "editing a recommendation must not fold the group"
    );
    let key = key_for(&rt.state, crate::state::FIRST).unwrap();
    let before = rt.state.data.settings.drafts[&key].clone();
    assert_eq!(before.issues().len(), 1);
    assert_eq!(
        before.issues().values().next().unwrap().path,
        "/feature/entries/team"
    );
    wait_for_settings(&mut rt, |rt| has(rt, &words::fix_count(1)));
    assert!(
        rt.elements()
            .iter()
            .any(|el| { el.key.as_deref() == Some(review::REVIEW) && !el.focusable })
    );
    tab_to(&mut rt, "settings-fix-count");
    push(&mut rt, Key::Enter);
    let entry = fields::control_key(pane, "/feature/entries/team");
    let member = fields::control_key(pane, "/feature/entries/team/name");
    wait_for_settings(&mut rt, |rt| focused(rt, &entry));
    assert!(
        rect_of(&rt, &member).is_some(),
        "the fix jump must open the entry with the missing member"
    );
    assert_eq!(rt.state.data.settings.drafts[&key], before);
    assert!(
        !calls(&rt)
            .iter()
            .any(|call| matches!(call, Request::LevelPlan { .. }))
    );
}

#[test]
fn settings_key_picker_is_in_the_tab_path_and_keeps_vault_order_for_same_names() {
    let mut rt = sample_form(json!({
        "credential":{"type":"object", "x-ck-kind":"credential_ref", "default":{"vault_ref":"apikey:openai"}}
    }));
    wait_for_settings(&mut rt, |rt| calls(rt).contains(&Request::Connectors));
    assert!(has(&rt, words::KEY_LOADING));
    let mut rows = alfonso_core::wire::connectors::decode_list(include_bytes!(
        "../../../fixtures/connectors-v1/inventory.json"
    ))
    .unwrap();
    let first = rows
        .iter()
        .find(|row| row.id == "apikey:openai")
        .unwrap()
        .clone();
    let mut second = first.clone();
    second.id = "another-key".into();
    rows = vec![first, second];
    let pane = pane_id(&rt.state);
    rt.update(|s, tx| {
        s.data.settings.credential_keys.receive(Ok::<_, ()>(rows));
        tx.focus(crate::holder::pane_key(pane), true);
    });
    wait_for_settings(&mut rt, |rt| has(rt, "OpenAI (API Key)"));
    let trigger = fields::control_key(pane, "/credential");
    tab_to(&mut rt, &trigger);
    push(&mut rt, Key::Enter);
    wait_for_settings(&mut rt, |rt| {
        rt.state
            .windows
            .first()
            .menu
            .as_ref()
            .is_some_and(|menu| menu.anchored_to(&trigger))
    });
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    let key = DraftKey::new(sample::READER, Level::User);
    let edits = rt.state.data.settings.drafts[&key].held();
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].path, "/credential");
    assert_eq!(
        edits[0].action,
        EditAction::Set(json!({"vault_ref":"another-key"}))
    );
}

#[test]
fn settings_review_discards_the_open_plan_when_the_level_changes_not_the_draft() {
    use crate::source::settings_reads::take_level_plan;
    use alfonso_core::panes::settings::review::PlanAnswer;

    let mut rt = sample_form(json!({"limit":{"type":"integer", "default":1}}));
    let pane = pane_id(&rt.state);
    let user = DraftKey::new(sample::READER, Level::User);
    let project = DraftKey::new(sample::READER, Level::Project("P".into()));
    wait_for_settings(&mut rt, |rt| {
        rect_of(rt, &fields::control_key(pane, "/limit")).is_some()
    });
    rt.update(|s, tx| {
        stage(
            s,
            tx.window_key(),
            &user,
            "/limit",
            EditAction::Set(json!(7)),
        );
        tx.focus(crate::holder::pane_key(pane), true);
    });
    tab_to(&mut rt, review::REVIEW);
    push(&mut rt, Key::Enter);
    let id = calls(&rt)
        .iter()
        .find_map(|call| match call {
            Request::LevelPlan { id, edits, .. } => {
                assert_eq!(id.key, user);
                assert_eq!(
                    serde_json::to_value(edits).unwrap(),
                    json!([
                        {"module_id": sample::READER, "layer":"user", "path":"/limit", "set":7}
                    ])
                );
                Some(id.clone())
            }
            _ => None,
        })
        .unwrap();
    let plan = sample::everywhere_plan(
        sample::READER,
        json!([sample::row(
            sample::READER,
            "/limit",
            (json!(1), "default"),
            (json!(7), "user")
        )]),
    );
    let digest = plan.digest.clone();
    rt.update(|s, _| take_level_plan(&mut s.data, &id, PlanAnswer::Plan(plan)));
    wait_for_settings(&mut rt, |rt| {
        rect_of(rt, crate::dialog::settings_review::APPLY).is_some()
    });
    rt.update(|s, tx| {
        let (_, mut show) = sample::with_defaults(
            s.data.settings.schemas[sample::READER]
                .as_ref()
                .unwrap()
                .clone(),
        );
        show.project_id = Some("P".into());
        show.base_generation = 3;
        let mut above = show.clone();
        above.through = Some("workspace".into());
        Driver::sample_shows(&mut s.data, &project, show, above);
        select_level(s, pane, project.level.clone(), tx);
        stage(
            s,
            tx.window_key(),
            &project,
            "/limit",
            EditAction::Set(json!(8)),
        );
        tx.focus(crate::holder::pane_key(pane), true);
    });
    wait_for_settings(&mut rt, |rt| {
        calls(rt).contains(&Request::Discard(digest.clone()))
    });
    assert!(rect_of(&rt, crate::dialog::settings_review::APPLY).is_none());
    assert_eq!(
        rt.state.data.settings.drafts[&user].held()[0].action,
        EditAction::Set(json!(7))
    );
    tab_to(&mut rt, review::REVIEW);
    push(&mut rt, Key::Enter);
    let (bases, edits) = calls(&rt)
        .iter()
        .find_map(|call| match call {
            Request::LevelPlan { id, bases, edits } if id.key == project => Some((bases, edits)),
            _ => None,
        })
        .expect("Review should plan the shown project's draft");
    assert_eq!(bases.get(sample::READER), Some(&3));
    assert_eq!(
        serde_json::to_value(edits).unwrap(),
        json!([
            {"module_id": sample::READER, "layer":"project", "project_id":"P", "path":"/limit", "set":8}
        ])
    );
}

#[test]
fn settings_names_the_unsupported_setting_even_when_neither_read_succeeds() {
    use crate::source::settings_reads::take_shows;
    use alfonso_core::wire::settings::decode_modules;

    let mut rt = window();
    let mut list = decode_modules(include_bytes!(
        "../../../fixtures/config-settings-v1/modules.view-problems.reply.json"
    ))
    .unwrap();
    let row = list
        .modules
        .iter_mut()
        .find(|r| r.module_id == "sample-rename")
        .unwrap();
    // The sample reader supplies a usable schema. The refusal is from the
    // module list, not the two page reads, which have no values to show.
    row.module_id = sample::READER.into();
    row.display_name = Some("Sample reader".into());
    let roster = alfonso_core::wire::settings::Modules {
        modules: vec![row.clone()],
        projects: Vec::new(),
        stamped: false,
    };
    rt.update(|s, _| {
        linked(s);
        s.data.settings.modules = Some(Ok(roster));
    });
    show(&mut rt);
    page(&mut rt, sample::READER);
    wait_for_settings(&mut rt, |rt| {
        calls(rt).iter().any(|c| matches!(c, Request::Shows(_)))
    });
    let read = calls(&rt)
        .iter()
        .rev()
        .find_map(|c| match c {
            Request::Shows(r) => Some(r.clone()),
            _ => None,
        })
        .unwrap();
    let (schema, _) = sample::reader();
    rt.update(|s, _| {
        take_schema(&mut s.data, sample::READER.into(), Ok(schema));
        take_shows(&mut s.data, &read, None, None);
    });
    wait_for_settings(&mut rt, |rt| read_again(rt).is_some());
    let words: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect();
    assert!(
        words.iter().any(|t| t.contains("old_key")),
        "missing refused key: {words:?}"
    );
    assert!(
        words
            .iter()
            .any(|t| t.contains("/config/cortexkit/sample-rename.jsonc"))
    );
    assert!(!has(&rt, watch::UNREADABLE));
    if let Some(path) = std::env::var_os("ALFONSO_UNKNOWN_SETTING_PICTURE") {
        let pixels = crate::screen_tests::gpu::Pictures::sized(1728, 1080).capture(&mut rt);
        rune::render::write_png(std::path::Path::new(&path), 1728, 1080, &pixels).unwrap();
    }
    let at = read_again(&rt).unwrap();
    let before = calls(&rt)
        .iter()
        .filter(|r| matches!(r, Request::Shows(_)))
        .count();
    click(&mut rt, at);
    wait_for_settings(&mut rt, |rt| {
        calls(rt)
            .iter()
            .filter(|r| matches!(r, Request::Shows(_)))
            .count()
            > before
    });
}

#[test]
fn settings_says_unreadable_and_refused_files_and_names_a_shared_file_once() {
    let mut rt = window();
    modules(&mut rt);
    let (schema, _) = sample::reader();
    let show = sample::unreadable();
    let warning = rules::file_warning(
        rules::module_row(&rt.state.data.settings, sample::READER).unwrap(),
        Some(&show),
    )
    .unwrap();
    rt.update(|s, _| sample::install(s, (schema, show)));
    page(&mut rt, sample::READER);
    assert!(has(&rt, &warning));
    rt.update(|s, _| sample::refused(s));
    settle(&mut rt, 3);
    let refused = rules::project_refusals(&rt.state.data.settings, sample::REFUSED, &|project| {
        project_name(&rt.state, project)
    });
    assert!(has(&rt, &refused.summary.unwrap()));
    assert!(has(&rt, rules::REFUSED_HEADING));
    assert!(has(&rt, &refused.details[0]));
    let named = rt
        .elements()
        .iter()
        .filter(|element| {
            element
                .text
                .as_deref()
                .is_some_and(|t| t.contains("/home/example/repos/workspace/.cortexkit/a.jsonc"))
        })
        .count();
    assert_eq!(named, 1);
}

/// While a project's settings file waits for approval, the module's page says
/// so for that project and for everywhere, and says nothing once it doesn't.
#[test]
fn settings_says_that_a_projects_file_waits_for_approval() {
    use alfonso_core::panes::settings::file_change::PROJECT_TITLE;
    use alfonso_core::wire::settings::{Level, Status};
    let mut rt = window();
    modules(&mut rt);
    rt.update(|s, _| sample::refused(s));
    let status = |rt: &mut Runtime<App>, status: Status| {
        rt.update(|s, _| {
            let modules = s.data.settings.modules.as_mut().unwrap().as_mut().unwrap();
            let row = modules.projects.iter_mut().find(|row| {
                row.module_id == sample::REFUSED && row.project_id.as_deref() == Some("A")
            });
            row.expect("the project's row").status = status;
        });
        settle(rt, 3);
    };
    let noted = |rt: &Runtime<App>| rect_of(rt, super::file_change::PROJECT_NOTE).is_some();
    status(&mut rt, Status::Adopted);
    assert!(!noted(&rt));
    status(&mut rt, Status::PendingProposal);
    assert!(noted(&rt), "for everywhere");
    assert!(!has(&rt, PROJECT_TITLE));
    rt.update(|s, tx| select_level(s, pane_id(s), Level::Project("A".into()), tx));
    settle(&mut rt, 3);
    assert!(noted(&rt) && has(&rt, PROJECT_TITLE), "for the project");
    status(&mut rt, Status::Adopted);
    assert!(!noted(&rt));
}

#[test]
fn settings_has_no_fields_for_unmanaged_or_empty_modules() {
    let mut rt = window();
    modules(&mut rt);
    rt.update(|s, _| sample::install(s, sample::empty()));
    page(&mut rt, rules::MAGIC_CONTEXT);
    assert!(has(&rt, "No settings are available here."));
    assert!(!has(&rt, rules::MODULE_NO_SETTINGS));
    assert!(has(&rt, rules::DASHBOARD_LABEL));
    assert!(!has(&rt, "General"));
    page(&mut rt, sample::EMPTY);
    assert!(has(&rt, "Sample module without settings"));
    assert!(has(&rt, rules::MODULE_NO_SETTINGS));
    assert!(!has(&rt, "General"));
    assert!(!has(&rt, rules::MODULE_NOT_MANAGED));
    assert!(!has(&rt, rules::MODULE_READING));
}

#[test]
fn settings_uses_core_words_for_no_link_an_old_daemon_and_pending_or_failed_reads() {
    let mut rt = window();
    show(&mut rt);
    assert!(has(&rt, watch::NO_LINK));
    rt.update(|s, _| linked(s));
    settle(&mut rt, 2);
    rt.update(|s, _| take_news(&mut s.data, watch::News::NotServed));
    settle(&mut rt, 2);
    assert!(has(&rt, watch::NOT_SERVED));
    let why = "CortexKit didn\u{2019}t answer in time.";
    rt.update(|s, _| take_news(&mut s.data, watch::News::Failed(why.into())));
    settle(&mut rt, 2);
    assert!(has(&rt, why));
    rt.update(|s, _| s.data.settings.modules = Some(Ok(sample::roster())));
    page(&mut rt, sample::READER);
    assert!(has(&rt, rules::MODULE_READING));
    // The connection drops before the answer: nothing is being read any more.
    use subc_client_rs::ConnectionState::{Dropped, Restored};
    rt.update(|s, _| s.data.health.connection_changed(Dropped));
    settle(&mut rt, 2);
    assert!(has(&rt, watch::NO_LINK) && !has(&rt, rules::MODULE_READING));
    rt.update(|s, _| s.data.health.connection_changed(Restored { epoch: 2 }));
    settle(&mut rt, 2);
    assert!(has(&rt, rules::MODULE_READING) && !has(&rt, watch::NO_LINK));
    rt.update(|s, _| take_schema(&mut s.data, sample::READER.into(), Err(why.into())));
    settle(&mut rt, 2);
    assert!(has(&rt, why));
    assert!(!has(&rt, rules::MODULE_READING));
}

/// The modules whose description was asked for, each time it was.
fn described(rt: &Runtime<App>) -> Vec<String> {
    let asked = calls(rt).iter().filter_map(|call| match call {
        Request::Schema(module) => Some(module.clone()),
        _ => None,
    });
    asked.collect()
}

/// The page of the sample's one module with settings, once the reads of all
/// other modules are over: only a few go at a time.
fn reader_alone() -> Runtime<App> {
    let mut rt = window();
    modules(&mut rt);
    page(&mut rt, sample::READER);
    let mut over = 0;
    while described(&rt).len() > over {
        let asked = described(&rt).split_off(over);
        over += asked.len();
        rt.update(|s, _| {
            for module in asked.into_iter().filter(|id| id != sample::READER) {
                take_schema(&mut s.data, module, Err("Not now.".into()));
            }
        });
        settle(&mut rt, 2);
    }
    rt
}

fn refuse_reader(rt: &mut Runtime<App>, why: &str) {
    rt.update(|s, _| take_schema(&mut s.data, sample::READER.into(), Err(why.into())));
    settle(rt, 2);
}

fn reader_asked(rt: &Runtime<App>) -> usize {
    let asked = described(rt);
    asked.iter().filter(|id| *id == sample::READER).count()
}

fn read_again(rt: &Runtime<App>) -> Option<[f32; 4]> {
    rect_of(rt, &format!("settings-read-again-{}", pane_id(&rt.state)))
}

/// Where a module's settings couldn't be read at all its page says why, and
/// Read again under the words asks once more.
#[test]
fn settings_reads_a_page_that_couldnt_be_read_again_on_a_press() {
    let why = "AI Model Routing couldn\u{2019}t give its settings.";
    let mut rt = reader_alone();
    refuse_reader(&mut rt, why);
    assert!(has(&rt, why));
    assert_eq!(reader_asked(&rt), 1);

    let at = read_again(&rt).expect("Read again stands under the words");
    click(&mut rt, at);
    settle(&mut rt, 2);
    assert_eq!(reader_asked(&rt), 2);
    assert!(has(&rt, rules::MODULE_READING));
    assert!(!has(&rt, why));
}

/// CortexKit's service refuses alike for a module that isn't running and for
/// one without settings. The page tells them apart, and is read by itself as
/// the module starts.
#[test]
fn settings_says_when_a_module_has_to_run_before_its_settings_can_be_read() {
    let lists = |rt: &mut Runtime<App>, state: &'static str| {
        rt.update(move |s, _| {
            let list = json!({"op": "catalog.list", "generation": 3, "modules": [{
                "module_id": sample::READER, "display_name": "Sample reader", "roles": [],
                "control_ops": [], "state": state, "ready": state == "running",
                "nonce_verified": true,
            }]});
            let list = serde_json::from_value(list).unwrap();
            let names = alfonso_core::wire::health::ModuleNames::from_catalog(&list);
            s.data.apply_module_names(names);
        });
        settle(rt, 3);
    };
    let not_running = "Sample reader isn\u{2019}t running right now.";
    let undescribed = alfonso_core::wire::settings::NO_DESCRIPTION;
    let mut rt = reader_alone();
    lists(&mut rt, "stopped");
    refuse_reader(&mut rt, undescribed);
    assert!(has(&rt, not_running));
    assert!(!has(&rt, rules::MODULE_NO_SETTINGS));
    assert!(read_again(&rt).is_some());
    let asked = reader_asked(&rt);

    lists(&mut rt, "running");
    assert_eq!(reader_asked(&rt), asked + 1);
    refuse_reader(&mut rt, undescribed);
    assert!(has(&rt, rules::MODULE_NO_SETTINGS));
    assert!(!has(&rt, not_running));
    assert!(read_again(&rt).is_none());
}

#[test]
fn settings_keys_move_between_pages_and_through_module_rows_then_enter_the_editor() {
    let mut rt = window();
    modules(&mut rt);
    rt.update(|s, _| {
        for reply in [
            sample::reader(),
            sample::aft(),
            sample::flexible(),
            sample::empty(),
        ] {
            sample::install(s, reply);
        }
    });
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };
    // The app’s own pages come before the modules. Spending is a link to
    // Budgets in Analytics, which stepping through the pages passes by.
    press(&mut rt, Key::Tab, ctrl);
    assert_eq!(rt.state.windows.first().panes.settings.page, Page::Safety);
    press(&mut rt, Key::Tab, ctrl);
    assert_eq!(rt.state.windows.first().panes.settings.page, Page::Setup);
    press(&mut rt, Key::Tab, ctrl);
    let first = rules::form_navigation(&rt.state.data.settings, &rt.state.data.module_names, true)
        .into_iter()
        .find(|row| matches!(row.page, Page::Module(_)))
        .unwrap();
    assert_eq!(rt.state.windows.first().panes.settings.page, first.page);
    assert!(!has(&rt, "Set up features"));
    let back = Mods {
        shift: true,
        ..ctrl
    };
    press(&mut rt, Key::Tab, back);
    assert_eq!(rt.state.windows.first().panes.settings.page, Page::Setup);
    press(&mut rt, Key::Tab, back);
    assert_eq!(rt.state.windows.first().panes.settings.page, Page::Safety);
    press(&mut rt, Key::Tab, back);
    assert_eq!(
        rt.state.windows.first().panes.settings.page,
        Page::Appearance
    );
    page(&mut rt, sample::READER);
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Down);
    assert_eq!(rt.state.windows.first().panes.settings.picked, Some(1));
    push(&mut rt, Key::Up);
    assert_eq!(rt.state.windows.first().panes.settings.picked, Some(0));
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    let input = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(&fields::control_key(pane_id(&rt.state), "/limit")))
        .expect("the number field");
    assert_eq!(input.role, "textbox");
    assert!(
        input.focusable,
        "an editable settings field can take typing focus"
    );
    push(&mut rt, Key::End);
    push(&mut rt, Key::Text("5".into()));
    assert_eq!(
        rt.state.data.settings.drafts[&DraftKey::new(sample::READER, Level::User)].held()[0].action,
        alfonso_core::wire::settings::EditAction::Set(45.into())
    );
    push(&mut rt, Key::Escape);
    push(&mut rt, Key::Up);
    assert_eq!(rt.state.windows.first().panes.settings.picked, Some(0));
    // Ctrl+Tab moves on to the next page: a module's sections are all on
    // its one page.
    press(&mut rt, Key::Tab, ctrl);
    assert_ne!(
        rt.state.windows.first().panes.settings.page,
        Page::Module(sample::READER.into())
    );
}

#[test]
fn settings_command_opens_the_modules_own_page() {
    let mut rt = window();
    rt.update(|s, _| s.data.settings.modules = Some(Ok(sample::roster())));
    push(&mut rt, Key::Command('k'));
    push(&mut rt, Key::Text("settings: sample reader".into()));
    push(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.windows.first().panes.settings.page,
        Page::Module(sample::READER.into())
    );
    assert_eq!(rt.state.view_of(crate::state::FIRST).title(), "Settings");
}

#[test]
fn settings_largest_pinned_schema_mounts_only_the_windowed_fields() {
    let mut rt = window_of((1000., 700.));
    rt.update(|s, _| scene(s, Scene::ManyFields));
    settle(&mut rt, 12);
    let (schema, _) = sample::aft();
    let count = rules::form_sections(&schema.fields)
        .into_iter()
        .map(|section| section.fields.len())
        .sum::<usize>();
    let pane = pane_id(&rt.state);
    let mounted = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|key| key.starts_with(&format!("settings-row-{pane}-")))
        })
        .count();
    assert!(
        mounted > 0 && mounted < count,
        "mounted {mounted} out of {count}"
    );
    let mut times = Vec::new();
    for _ in 0..30 {
        let start = Instant::now();
        rt.update(|_: &mut App, _: &mut Tx| {});
        rt.frame(0.);
        times.push(start.elapsed());
    }
    times.sort_unstable();
    println!(
        "AFT pinned schema: {count} fields, {mounted} mounted at 1000×700; 30 forced headless frames, median {:.2} ms, p95 {:.2} ms",
        times[15].as_secs_f64() * 1000.,
        times[28].as_secs_f64() * 1000.
    );
}

fn measure_kept_settings(caret: bool) {
    use crate::screen_tests::kept_rows::List;

    let mut rt = window_of((1000., 700.));
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        scene(s, Scene::ManyFields);
    });
    settle(&mut rt, 12);
    let pane = pane_id(&rt.state);
    // AFT's Git section starts with a text field, further down its page.
    rt.update(|_, tx| tx.scroll_into_view_in(scroll(pane, "page"), fields::row_key(pane, "/git")));
    settle(&mut rt, 12);
    let (schema, _) = sample::aft();
    let prefix = format!("settings-row-{pane}-");
    let elements = rt.elements();
    let mounted = elements
        .iter()
        .filter(|e| e.key.as_ref().is_some_and(|key| key.starts_with(&prefix)))
        .count();
    let count: usize = rules::form_sections(&schema.fields)
        .into_iter()
        .map(|section| section.fields.len())
        .sum();
    assert!((1..count).contains(&mounted));
    let field = elements
        .into_iter()
        .find_map(|e| {
            e.key.filter(|key| {
                key.starts_with(&format!("settings-value-{pane}-/"))
                    && e.role == "textbox"
                    && e.focusable
                    && e.visible[3] > 0.
            })
        })
        .expect("a visible text field");
    let focus = |rt: &mut Runtime<App>| {
        rt.update(|_, tx| tx.focus(field.clone(), false));
        settle(rt, 12);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(field.as_str())
                    && e.focused
                    && e.caret.is_some())
        );
    };
    if caret {
        focus(&mut rt);
    }
    let name = if caret {
        "settings with caret"
    } else {
        "settings without caret"
    };
    let rows = List::Settings.measure(&mut rt, name, Some(pane));
    if !caret {
        focus(&mut rt);
    }
    let before = List::Settings.count();
    let old_text = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(field.as_str()))
        .unwrap()
        .text;
    push(&mut rt, Key::Text("1".into()));
    assert!(List::Settings.count() > before);
    let new_text = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(field.as_str()))
        .unwrap()
        .text;
    assert_ne!(new_text, old_text);
    rows.assert_kept();
}

#[test]
fn kept_rows_settings_without_a_caret() {
    measure_kept_settings(false);
}

#[test]
fn kept_rows_settings_with_a_caret() {
    measure_kept_settings(true);
}

/// Where the setting at `pointer` stands among the page's rows the keys
/// step through.
fn row_of(rt: &Runtime<App>, pointer: &str) -> Option<usize> {
    super::pages::pick_rows(&rt.state, crate::state::FIRST)
        .iter()
        .position(|row| row.path() == pointer)
}

/// Another place's link to one setting opens its module's page with that
/// row picked, when the page's settings are read already.
#[test]
fn settings_opened_at_a_setting_picks_its_row() {
    let mut rt = window();
    modules(&mut rt);
    rt.update(|s, _| sample::install(s, sample::reader()));
    rt.update(|s, tx| open_at(s, Page::Module(sample::READER.into()), "/limit", tx));
    settle(&mut rt, 3);
    let row = row_of(&rt, "/limit").expect("the reader's limit row");
    let views = &rt.state.windows.first().panes.settings;
    assert_eq!(views.picked, Some(row));
    assert_eq!(views.pending, None);
}

/// Before the page's settings are read there is no row to pick: the
/// window keeps the setting and picks its row once the page has it.
#[test]
fn settings_opened_at_a_setting_picks_its_row_once_the_page_is_read() {
    let mut rt = window();
    modules(&mut rt);
    rt.update(|s, tx| open_at(s, Page::Module(sample::READER.into()), "/limit", tx));
    settle(&mut rt, 3);
    let views = &rt.state.windows.first().panes.settings;
    assert_eq!(views.picked, None);
    assert_eq!(views.pending.as_deref(), Some("/limit"));
    rt.update(|s, _| sample::install(s, sample::reader()));
    settle(&mut rt, 3);
    let row = row_of(&rt, "/limit").expect("the reader's limit row");
    let views = &rt.state.windows.first().panes.settings;
    assert_eq!(views.picked, Some(row));
    assert_eq!(views.pending, None);
}
