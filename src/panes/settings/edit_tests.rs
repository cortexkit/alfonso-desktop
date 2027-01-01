use alfonso_core::gate::Gate;
use alfonso_core::panes::settings::review as plan_rules;
use alfonso_core::wire::settings::EditAction;
use serde_json::{Value, json};

use super::*;
use crate::source::settings_reads::{
    take_level_apply, take_level_plan, take_model_offers, take_registry, take_schema,
};

pub(super) fn ready(module: &'static str) -> Runtime<App> {
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, Page::Module(module.into()));
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    wait_for(&mut rt, |rt| rect_of(rt, &level_control(rt)).is_some());
    rt.update(|s, _| {
        for reply in [
            sample::reader(),
            sample::aft(),
            sample::flexible(),
            sample::empty(),
        ] {
            take_schema(&mut s.data, reply.0.module_id.clone(), Ok(reply.0));
        }
    });
    wait_for(&mut rt, |rt| {
        calls(rt)
            .iter()
            .any(|r| matches!(r, Request::Shows(read) if read.key().module_id == module))
    });
    rt.update(|s, _| {
        for reply in [
            sample::reader(),
            sample::aft(),
            sample::flexible(),
            sample::empty(),
        ] {
            sample::install(s, reply);
        }
        s.settings_reads.calls.as_mut().unwrap().clear();
    });
    settle(&mut rt, 3);
    rt
}

pub(super) fn level_control(rt: &Runtime<App>) -> String {
    format!("settings-level-{}", pane_id(&rt.state))
}

#[track_caller]
pub(super) fn wait_for(rt: &mut Runtime<App>, ready: impl Fn(&Runtime<App>) -> bool) {
    super::wait_for_settings(rt, ready);
}

#[track_caller]
pub(super) fn focus(rt: &mut Runtime<App>, name: &str) {
    wait_for(rt, |rt| rect_of(rt, name).is_some());
    rt.update(|_, tx| tx.focus(name.to_owned(), true));
    wait_for(rt, |rt| {
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(name))
    });
}

#[track_caller]
pub(super) fn enter(rt: &mut Runtime<App>, name: &str) {
    wait_for(rt, |rt| rect_of(rt, name).is_some());
    focus(rt, name);
    push(rt, Key::Enter);
}

pub(super) fn value(rt: &Runtime<App>, path: &str) -> String {
    fields::control_key(pane_id(&rt.state), path)
}

#[track_caller]
pub(super) fn type_over(rt: &mut Runtime<App>, name: &str, text: &str) {
    focus(rt, name);
    press(
        rt,
        Key::Command('a'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    push(rt, Key::Text(text.into()));
}

pub(super) fn action_at(rt: &Runtime<App>, path: &str) -> Option<EditAction> {
    let key = key_for(&rt.state, crate::state::FIRST)?;
    rt.state
        .data
        .settings
        .drafts
        .get(&key)?
        .held()
        .iter()
        .find(|edit| edit.path == path)
        .map(|edit| edit.action.clone())
}

/// Routing's answer for the model choice open: the first runner lists
/// `pairs` as provider and model, the other lists nothing.
pub(super) fn answer_routing(rt: &mut Runtime<App>, pairs: &[(&str, &str)]) {
    use alfonso_core::panes::settings::models::{Offer, Settled};
    let attempt = calls(rt)
        .iter()
        .rev()
        .find_map(|call| match call {
            Request::ModelOffers { attempt, .. } => Some(*attempt),
            _ => None,
        })
        .expect("the choice asked Routing");
    let offers: Vec<Offer> = pairs
        .iter()
        .map(|(provider, model)| Offer {
            provider: (*provider).into(),
            model: (*model).into(),
            billing: alfonso_core::wire::head_model::Billing::Subscription,
            title: None,
        })
        .collect();
    rt.update(move |s, _| {
        take_model_offers(&mut s.data, attempt, "broca", Settled::Listed(offers));
        take_model_offers(
            &mut s.data,
            attempt,
            "thalamus-harness",
            Settled::Listed(Vec::new()),
        );
    });
    settle(rt, 3);
}

fn hints(scene: scenes::hints::Scene) -> Runtime<App> {
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        scenes::hints::show(s, scene);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    rt
}

#[test]
fn page_fault_table_centres_controls_on_the_first_line_and_pads_the_last_row() {
    let mut rt = hints(scenes::hints::Scene::Table);
    let first = "anthropic~1claude-sonnet-5";
    let number = value(&rt, &format!("/output_limits/{first}"));
    let switch = value(&rt, &format!("/streaming/{first}"));
    let pane = pane_id(&rt.state);
    let bin = format!("settings-table-remove-{pane}-/output_limits/{first}");
    wait_for(&mut rt, |rt| rect_of(rt, &bin).is_some());
    let elements = rt.elements();
    let rect = |name| {
        elements
            .iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(name))
            .unwrap()
            .rect
    };
    let centre = |[_, y, _, h]: [f32; 4]| y + h / 2.;
    let y = centre(rect("anthropic/claude-sonnet-5"));
    for key in [number, switch, bin] {
        assert!(
            (centre(rect_of(&rt, &key).unwrap()) - y).abs() <= 1.,
            "{key}"
        );
    }

    let last = fields::table_row_key(pane, "/output_limits", "openai/gpt-5-5-fast");
    let [_, y, _, h] = rect_of(&rt, &last).unwrap();
    let hint = elements
        .iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some("Set here"))
        .find(|e| e.rect[1] >= y && e.rect[1] < y + h)
        .expect("the final row's source tag")
        .rect;
    assert!(y + h - hint[1] - hint[3] >= crate::ui::scale::S8 - 1.);
}

#[test]
fn settings_hint_table_adds_one_row_as_two_separate_draft_edits() {
    let mut rt = hints(scenes::hints::Scene::Table);
    wait_for(&mut rt, |rt| has(rt, "Output limit"));
    assert!(
        has(&rt, words::PER_MODEL_SETTINGS),
        "the two columns must draw one table"
    );
    assert!(has(&rt, "Output limit"));
    assert!(has(&rt, "Streaming"));
    assert!(
        has(&rt, "google/gemini-pro"),
        "union includes a key only in Streaming"
    );
    let add = value(&rt, "/output_limits");
    enter(&mut rt, &add);
    // The choice offers the models Routing lists, and a pick alone is no
    // edit: Add model puts it in.
    answer_routing(&mut rt, &[("sample", "standard")]);
    super::nested::click_on(
        &mut rt,
        &crate::dialog::model::choice_key("sample", "standard"),
    );
    assert_eq!(action_at(&rt, "/output_limits/sample~1standard"), None);
    enter(&mut rt, crate::panes::settings::models::SUBMIT);
    wait_for(&mut rt, |rt| has(rt, "sample/standard"));
    assert_eq!(
        action_at(&rt, "/output_limits/sample~1standard"),
        Some(EditAction::Set(json!(4096)))
    );
    assert_eq!(
        action_at(&rt, "/streaming/sample~1standard"),
        Some(EditAction::Set(json!(true)))
    );
    assert!(
        !calls(&rt)
            .iter()
            .any(|call| matches!(call, Request::LevelPlan { .. } | Request::LevelApply { .. }))
    );
}

/// A model-keyed map's choice searches the models Routing lists, not the
/// model catalog, and Return adds the model the arrows picked.
#[test]
fn settings_hint_model_key_searches_the_models_routing_lists() {
    let mut rt = hints(scenes::hints::Scene::PerModel);
    let add = value(&rt, "/output_limits");
    wait_for(&mut rt, |rt| rect_of(rt, &add).is_some());
    assert!(
        has(&rt, words::ADD_A_MODEL),
        "a model-keyed map must offer a model choice"
    );
    enter(&mut rt, &add);
    answer_routing(
        &mut rt,
        &[
            ("anthropic", "claude-sonnet-5-5"),
            ("google", "antigravity-claude-sonnet-5-5"),
        ],
    );
    let search = crate::dialog::model::SEARCH;
    type_over(&mut rt, search, "antigravity");
    // Each row names its model; its key holds the exact provider and model.
    let row = |provider, model| crate::dialog::model::choice_key(provider, model);
    wait_for(&mut rt, |rt| {
        rect_of(rt, &row("google", "antigravity-claude-sonnet-5-5")).is_some()
    });
    assert!(rect_of(&rt, &row("anthropic", "claude-sonnet-5-5")).is_none());
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, "/output_limits/google~1antigravity-claude-sonnet-5-5"),
        Some(EditAction::Set(json!(4096)))
    );
}

#[test]
fn settings_hint_folder_uses_a_recorded_chooser_result() {
    let mut rt = hints(scenes::hints::Scene::Folders);
    let add = value(&rt, "/workspace_folders");
    wait_for(&mut rt, |rt| rect_of(rt, &add).is_some());
    assert!(
        has(&rt, words::ADD_FOLDER),
        "a folder list must offer the folder chooser"
    );
    enter(&mut rt, &add);
    rt.resolve_file_dialog(Some(std::path::PathBuf::from("/workspace/recorded")))
        .expect("the folder button opens a chooser");
    wait_for(&mut rt, |rt| has(rt, "/workspace/recorded"));
    let Some(EditAction::Set(Value::Array(paths))) = action_at(&rt, "/workspace_folders") else {
        panic!("the picked folder must stay in the draft");
    };
    assert_eq!(paths.last(), Some(&json!("/workspace/recorded")));
}

#[test]
fn settings_hint_ordered_moves_a_model_with_the_keyboard() {
    let mut rt = hints(scenes::hints::Scene::Ordered);
    let pane = pane_id(&rt.state);
    let handle = format!("settings-reorder-{pane}-/model_ladder/1");
    wait_for(&mut rt, |rt| has(rt, "sample/standard"));
    assert!(
        rect_of(&rt, &handle).is_some(),
        "an ordered list must offer a keyboard reorder handle"
    );
    focus(&mut rt, &handle);
    press(
        &mut rt,
        Key::Up,
        Mods {
            alt: true,
            ..Mods::default()
        },
    );
    assert_eq!(
        action_at(&rt, "/model_ladder"),
        Some(EditAction::Set(json!([
            "openai/gpt-5.5",
            "sample/standard",
            "anthropic/claude-sonnet-5"
        ])))
    );
    assert!(focused(
        &rt,
        &format!("settings-reorder-{pane}-/model_ladder/0")
    ));
}

/// The scope picker asks for the registry while it is open, says why it
/// has nothing to offer yet, and once the registry arrives offers the
/// workspace by its name and kind, picked by keyboard.
#[test]
fn settings_scope_picker_reads_its_registry_and_selects_a_workspace_by_keyboard() {
    let mut rt = ready(sample::READER);
    let trigger = level_control(&rt);
    let pane = crate::holder::pane_key(pane_id(&rt.state));
    focus(&mut rt, &pane);
    let focused = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(&trigger))
    };
    for _ in 0..10 {
        if focused(&rt) {
            break;
        }
        push(&mut rt, Key::Tab);
    }
    assert!(focused(&rt), "Tab reaches the level switch from its pane");
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| calls(rt).contains(&Request::Registry));
    assert!(has(&rt, words::LEVELS_LOADING));
    rt.update(|s, _| take_registry(&mut s.data, None));
    wait_for(&mut rt, |rt| has(rt, words::LEVELS_FAILED));
    push(&mut rt, Key::Enter);
    assert_eq!(rt.state.windows.first().panes.settings.level, Level::User);
    enter(&mut rt, &trigger);
    wait_for(&mut rt, |rt| {
        calls(rt)
            .iter()
            .filter(|r| **r == Request::Registry)
            .count()
            == 2
    });
    rt.update(|s, _| {
        take_registry(
            &mut s.data,
            Some(
                serde_json::from_value(json!({
                    "workspaces": [{"workspaceId":"W", "name":"Atlas"}],
                    "projects": [{"projectId":"P", "workspaceId":"W", "name":"Reader"}]
                }))
                .unwrap(),
            ),
        )
    });
    wait_for(&mut rt, |rt| {
        rt.elements()
            .iter()
            .any(|e| e.role == "option" && e.label.as_deref() == Some("Workspace: Atlas"))
    });
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.windows.first().panes.settings.level,
        Level::Workspace("W".into())
    );
    wait_for(&mut rt, |rt| {
        calls(rt).iter().any(|r| matches!(r, Request::Shows(read) if read.key().level == Level::Workspace("W".into())))
    });
}

#[test]
fn settings_scope_picker_refreshes_a_successful_list_once_and_keeps_the_search() {
    let mut rt = ready(sample::READER);
    let trigger = level_control(&rt);
    let listed = |rt: &Runtime<App>| {
        calls(rt)
            .iter()
            .filter(|r| **r == Request::Registry)
            .count()
    };
    let answer = |rt: &mut Runtime<App>, projects: Value| {
        rt.update(|s, _| {
            let list = serde_json::from_value(json!({
                "workspaces": [{"workspaceId":"W", "name":"Home"}],
                "projects": projects,
            }))
            .unwrap();
            take_registry(&mut s.data, Some(list));
        });
    };
    let shows = |rt: &Runtime<App>, label: &str| {
        rt.elements()
            .iter()
            .any(|e| e.role == "option" && e.label.as_deref() == Some(label))
    };
    enter(&mut rt, &trigger);
    wait_for(&mut rt, |rt| listed(rt) == 1);
    answer(&mut rt, json!([]));
    wait_for(&mut rt, |rt| shows(rt, "Workspace: Home"));
    push(&mut rt, Key::Escape);
    enter(&mut rt, &trigger);
    wait_for(&mut rt, |rt| {
        listed(rt) == 2 && shows(rt, "Workspace: Home")
    });
    for c in "plot".chars() {
        push(&mut rt, Key::Text(c.to_string()));
    }
    wait_for(&mut rt, |rt| has(rt, words::NO_SCOPE_MATCHES));
    answer(
        &mut rt,
        json!([{"projectId":"P", "workspaceId":"W", "name":"plot"}]),
    );
    wait_for(&mut rt, |rt| shows(rt, "Project: Home / plot"));
    assert!(!shows(&rt, "Workspace: Home"));
    settle(&mut rt, 5);
    assert_eq!(listed(&rt), 2, "typing and redraws must not keep reading");
    push(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.windows.first().panes.settings.level,
        Level::Project("P".into())
    );
}

/// The sample reader's limit is set under Everywhere, so its one arrow
/// says so and takes that value out, back to the default.
#[test]
fn settings_focused_arrow_explains_a_value_set_here_then_takes_it_out() {
    let mut rt = ready(sample::READER);
    let pane = pane_id(&rt.state);
    let reset = format!("settings-reset-{pane}-/limit");
    wait_for(&mut rt, |rt| rect_of(rt, &reset).is_some());
    assert!(
        rect_of(&rt, &format!("settings-remove-{pane}-/limit")).is_none(),
        "a set value has one control to clear it"
    );
    focus(&mut rt, &reset);
    assert!(
        rt.elements().iter().any(|e| e
            .text
            .as_deref()
            .is_some_and(|t| t.starts_with("Use the default: "))),
        "the card says the default the row goes back to"
    );
    push(&mut rt, Key::Enter);
    assert_eq!(action_at(&rt, "/limit"), Some(EditAction::Remove));
}

#[test]
fn settings_invalid_text_blocks_review_after_leaving_the_field_and_fix_jumps_back() {
    let mut rt = ready(sample::READER);
    let field = value(&rt, "/limit");
    type_over(&mut rt, &field, "5");
    assert_eq!(action_at(&rt, "/limit"), Some(EditAction::Set(json!(5))));
    type_over(&mut rt, &field, "bad");
    assert_eq!(action_at(&rt, "/limit"), None);
    // Leave the field: the page's foot holds the fix.
    let pane = pane_id(&rt.state);
    focus(&mut rt, &crate::holder::pane_key(pane));
    wait_for(&mut rt, |rt| rect_of(rt, "settings-fix-count").is_some());
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.key.as_deref() == Some(review::REVIEW) && !el.focusable)
    );
    assert!(
        !calls(&rt)
            .iter()
            .any(|call| matches!(call, Request::LevelPlan { .. }))
    );
    enter(&mut rt, "settings-fix-count");
    wait_for(&mut rt, |rt| {
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(&field))
    });
}

pub(super) fn observe_module_settings() -> [crate::test_support::waiting::Observation; 2] {
    let mut rt = ready(sample::READER);
    let field = value(&rt, "/limit");
    type_over(&mut rt, &field, "5");
    let review_id = |rt: &Runtime<App>| {
        calls(rt).iter().find_map(|call| match call {
            Request::LevelPlan { id, .. } => Some(id.clone()),
            _ => None,
        })
    };
    let apply = crate::dialog::settings_review::APPLY;
    let review = crate::test_support::waiting::observe(
        &mut rt,
        review::REVIEW,
        |rt| review_id(rt).is_some(),
        |rt| {
            let id = review_id(rt).unwrap();
            rt.update(|s, _| {
                take_level_plan(
                    &mut s.data,
                    &id,
                    plan_rules::PlanAnswer::Plan(sample::limit_plan(5)),
                )
            });
        },
        |rt| rect_of(rt, apply).is_some(),
    );

    rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        crate::ui::focus(tx, apply);
    });
    settle(&mut rt, 2);
    let apply_id = |rt: &Runtime<App>| {
        calls(rt).iter().find_map(|call| match call {
            Request::LevelApply { id, .. } => Some(id.clone()),
            _ => None,
        })
    };
    let seen = crate::test_support::waiting::observe(
        &mut rt,
        apply,
        |rt| apply_id(rt).is_some(),
        |rt| {
            let id = apply_id(rt).unwrap();
            rt.update(|s, _| take_level_apply(&mut s.data, &id, plan_rules::ApplyAnswer::Applied));
        },
        |rt| action_at(rt, "/limit").is_none(),
    );
    let behind = seen.while_waiting_at(&[
        &field,
        &fields::row_key(pane_id(&rt.state), "/limit"),
        review::REVIEW,
        review::DISCARD,
    ]);
    assert!(behind.is_empty(), "form behind Apply: {behind:?}");
    [review, seen]
}

#[test]
fn settings_review_and_apply_stay_keyed_and_apply_obeys_the_gate() {
    let mut rt = ready(sample::READER);
    let field = value(&rt, "/limit");
    type_over(&mut rt, &field, "5");
    enter(&mut rt, review::REVIEW);
    let id = calls(&rt)
        .iter()
        .find_map(|call| match call {
            Request::LevelPlan { id, edits, .. } => {
                let entries = serde_json::to_value(edits).unwrap();
                assert_eq!(entries[0]["path"], "/limit");
                assert_eq!(entries[0]["layer"], "user");
                Some(id.clone())
            }
            _ => None,
        })
        .unwrap();
    rt.update(|s, _| {
        take_level_plan(
            &mut s.data,
            &id,
            plan_rules::PlanAnswer::Plan(sample::limit_plan(5)),
        )
    });
    wait_for(&mut rt, |rt| {
        rect_of(rt, crate::dialog::settings_review::APPLY).is_some()
    });
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    enter(&mut rt, crate::dialog::settings_review::APPLY);
    assert!(
        !calls(&rt)
            .iter()
            .any(|call| matches!(call, Request::LevelApply { .. }))
    );
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    enter(&mut rt, crate::dialog::settings_review::APPLY);
    let (id, operation) = calls(&rt)
        .iter()
        .find_map(|call| match call {
            Request::LevelApply { id, operation } => Some((id.clone(), operation.clone())),
            _ => None,
        })
        .unwrap();
    assert_eq!(crate::gate::take_authorized(), [operation]);
    rt.update(|s, _| take_level_apply(&mut s.data, &id, plan_rules::ApplyAnswer::Applied));
    assert_eq!(action_at(&rt, "/limit"), None);
}

pub(super) fn data_form(name: &str, field: Value, value: Value) -> Runtime<App> {
    let mut rt = window_of((1440., 800.));
    rt.update(|s, _| {
        sample::setup(s, Page::Module(sample::READER.into()));
        let schema = alfonso_core::wire::settings::decode_schema(
            json!({"module_id": sample::READER,
            "schema_digest":"test", "schema":{"properties":{(name): field}}})
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        let show = serde_json::from_value(json!({"module_id":sample::READER,"base_generation":1,
            "stamped":true, "effective":{(name):value},"sources":{},"layers":[]}))
        .unwrap();
        // A setting with many values shows them on its own page.
        if alfonso_core::panes::settings::rows::opens_page(&schema.fields[0]) {
            s.windows.first_mut().panes.settings.page =
                Page::Values(sample::READER.into(), schema.fields[0].pointer.clone());
        }
        sample::install(s, (schema, show));
    });
    wait_for(&mut rt, |rt| rect_of(rt, &level_control(rt)).is_some());
    rt
}

#[test]
fn settings_ordered_list_reorders_from_an_item_using_alt_down() {
    let mut rt = data_form(
        "names",
        json!({"type":"array", "x-ck-ordered":true, "items":{"type":"string"}}),
        json!(["one", "two"]),
    );
    let control = value(&rt, "/names/0");
    focus(&mut rt, &control);
    press(
        &mut rt,
        Key::Down,
        Mods {
            alt: true,
            ..Mods::default()
        },
    );
    assert_eq!(
        action_at(&rt, "/names"),
        Some(EditAction::Set(json!(["two", "one"])))
    );
    wait_for(&mut rt, |rt| {
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(&control) && e.text.as_deref() == Some("two"))
    });
}

#[test]
fn settings_credential_picker_chooses_by_id_and_never_opens_a_text_input() {
    let mut rt = data_form(
        "credential",
        json!({"type":"object", "x-ck-kind":"credential_ref"}),
        json!({"vault_ref":"apikey:openai"}),
    );
    rt.update(|s, _| {
        s.data
            .settings
            .credential_keys
            .receive(alfonso_core::wire::connectors::decode_list(include_bytes!(
                "../../../fixtures/connectors-v1/inventory.json"
            )));
    });
    let picker = value(&rt, "/credential");
    wait_for(&mut rt, |rt| has(rt, "OpenAI (API Key)"));
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(&picker) && e.role == "button")
    );
    enter(&mut rt, &picker);
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, "/credential"),
        Some(EditAction::Set(
            json!({"vault_ref":"opaque:id-is-not-kind"})
        ))
    );
}

#[test]
fn settings_feature_switch_unfolds_its_section_from_the_keyboard() {
    let mut rt = ready("aft");
    let pane = pane_id(&rt.state);
    // The feature's section is further down AFT's one page.
    rt.update(|_, tx| {
        tx.scroll_into_view_in(
            scroll(pane, "page"),
            format!("settings-feature-line-{pane}-/github"),
        )
    });
    let control = value(&rt, "/github/read");
    wait_for(&mut rt, |rt| {
        rt.state
            .panes
            .settings
            .feature_folds
            .get("/github")
            .is_some_and(|fold| fold.folded)
    });
    assert!(rect_of(&rt, &control).is_none());
    enter(&mut rt, "settings-feature-/github");
    wait_for(&mut rt, |rt| rect_of(rt, &control).is_some());
    assert_eq!(
        action_at(&rt, "/github/read"),
        Some(EditAction::Set(json!(true)))
    );
}

#[test]
fn settings_json_editor_cancel_restores_the_held_change() {
    let mut rt = data_form(
        "value",
        json!({"x-ck-kind":"json", "type":"object"}),
        json!({"first":1}),
    );
    let key = key_for(&rt.state, crate::state::FIRST).unwrap();
    rt.update(|s, tx| {
        stage(
            s,
            tx.window_key(),
            &key,
            "/value",
            EditAction::Set(json!({"held": 2})),
        )
    });
    let control = value(&rt, "/value");
    enter(&mut rt, &control);
    let pane = pane_id(&rt.state);
    let editor = format!("settings-json-{pane}-/value");
    type_over(&mut rt, &editor, "{");
    assert!(has(&rt, &words::fix_count(1)));
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(&editor)),
        "validation leaves focus on the JSON buffer"
    );
    push(&mut rt, Key::Escape);
    assert_eq!(
        action_at(&rt, "/value"),
        Some(EditAction::Set(json!({"held":2})))
    );
    assert!(!has(&rt, &words::fix_count(1)));
}

/// The key of Add on the Add sheet open over the page.
pub(super) const SHEET_ADD: &str = "settings-add-confirm";

/// The key of the drawn element on the open Add sheet whose key starts
/// with `prefix` and ends with `end`.
fn on_sheet(rt: &Runtime<App>, prefix: &str, end: &str) -> Option<String> {
    rt.elements().iter().filter(|e| !e.exiting).find_map(|e| {
        e.key
            .as_deref()
            .filter(|key| key.starts_with(prefix) && key.ends_with(end))
            .map(str::to_owned)
    })
}

/// The new key's name box on the open Add sheet, once it is drawn.
#[track_caller]
pub(super) fn sheet_name(rt: &mut Runtime<App>) -> String {
    wait_for(rt, |rt| on_sheet(rt, "settings-add-name-", "").is_some());
    on_sheet(rt, "settings-add-name-", "").unwrap()
}

/// The box or menu of the sheet's value `at`, once it is drawn.
#[track_caller]
pub(super) fn sheet_value(rt: &mut Runtime<App>, at: usize) -> String {
    let end = format!("-{at}");
    wait_for(rt, |rt| on_sheet(rt, "settings-add-value-", &end).is_some());
    on_sheet(rt, "settings-add-value-", &end).unwrap()
}

/// The box or menu of the sheet's value labelled `label`, once drawn.
#[track_caller]
pub(super) fn sheet_field(rt: &mut Runtime<App>, label: &str) -> String {
    let find = |rt: &Runtime<App>| {
        rt.elements().iter().filter(|e| !e.exiting).find_map(|e| {
            e.key
                .as_deref()
                .filter(|key| {
                    key.starts_with("settings-add-value-") && e.label.as_deref() == Some(label)
                })
                .map(str::to_owned)
        })
    };
    wait_for(rt, |rt| find(rt).is_some());
    find(rt).unwrap()
}

/// Whether the sheet's Add can be pressed now.
pub(super) fn sheet_ready(rt: &Runtime<App>) -> bool {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(SHEET_ADD) && !e.exiting)
        .is_some_and(|e| !e.disabled)
}

/// Whether an Add sheet is open over the first window.
pub(super) fn sheet_open(rt: &Runtime<App>) -> bool {
    matches!(
        &*rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::SettingsAdd(_))
    )
}

#[test]
fn settings_adds_a_map_key_with_escaped_pointer_from_the_keyboard() {
    let mut rt = data_form(
        "values",
        json!({"type":"object","additionalProperties":{"type":"string"}}),
        json!({}),
    );
    let control = value(&rt, "/values");
    enter(&mut rt, &control);
    let name = sheet_name(&mut rt);
    type_over(&mut rt, &name, "a/~b");
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(&name)),
        "typing leaves focus on the new key"
    );
    // Nothing waits in the draft for a value while the sheet is filled in.
    let key = key_for(&rt.state, crate::state::FIRST).unwrap();
    assert!(!rt.state.data.settings.drafts.contains_key(&key));
    assert!(
        !sheet_ready(&rt),
        "the value has no default: Add waits for it"
    );
    let typed = sheet_value(&mut rt, 0);
    type_over(&mut rt, &typed, "x");
    assert!(!rt.state.data.settings.drafts.contains_key(&key));
    push(&mut rt, Key::Enter);
    assert!(!sheet_open(&rt), "the Add closes its sheet");
    assert_eq!(
        action_at(&rt, "/values/a~1~0b"),
        Some(EditAction::Set(json!("x")))
    );
    // The new key's own control has the keyboard.
    let added = value(&rt, "/values/a~1~0b");
    wait_for(&mut rt, |rt| {
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(&added))
    });
}

#[test]
fn settings_virtualizes_items_and_entries_inside_one_setting() {
    use crate::screen_tests::kept_rows::List;
    for (field, value) in [
        (
            json!({"type":"array", "items":{"type":"string"}}),
            json!(vec!["row"; 2_000]),
        ),
        (
            json!({"type":"object","additionalProperties":{"type":"integer"}}),
            Value::Object(
                (0..2_000)
                    .map(|i| (format!("name-{i:04}"), json!(i)))
                    .collect(),
            ),
        ),
    ] {
        let start = List::Settings.count();
        let mut rt = data_form("values", field, value);
        let pane = pane_id(&rt.state);
        wait_for(&mut rt, |rt| {
            rect_of(rt, &fields::control_key(pane, "/values/0")).is_some()
                || rect_of(rt, &fields::control_key(pane, "/values/name-0000")).is_some()
        });
        let built = List::Settings.count() - start;
        assert!(
            built < 200,
            "constructed {built} row elements for one visible window"
        );
    }
}
