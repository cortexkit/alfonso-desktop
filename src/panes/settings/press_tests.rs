//! Each kind of setting pressed the way a person presses it, by keyboard and
//! pointer, with what the window then shows and what the draft would send:
//! the faults a hands-on pass over every control found, and the switch of
//! how far pages go, and search.

use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::panes::settings::models::{self as offered, Failure, Offer, Settled};
use alfonso_core::panes::settings::review as plan_rules;
use alfonso_core::wire::catalog::ModelEntry;
use alfonso_core::wire::head_model::Billing;
use alfonso_core::wire::model_names::{ModelName, Names, RETRY_AFTER};
use alfonso_core::wire::settings::{Schema, Show};
use serde_json::{Value, json};

use super::edits::{
    action_at, enter, focus, sheet_name, sheet_open, sheet_ready, sheet_value, type_over, value,
    wait_for,
};
use super::nested::click_on;
use super::*;
use crate::panes::settings::models;
use crate::source::settings_reads::{
    take_level_plan, take_model_names, take_model_offers, take_registry,
};

const MODULE: &str = sample::READER;

fn schema(properties: Value) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "schema_digest": "presses",
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap()
}

/// The sample reader's page at Everywhere with `properties` for its
/// settings, read as the daemon answers: the module's defaults, the
/// person's own `user` values over them, and a source for each key of a
/// map. `tweak` changes the reply before it is read.
fn live_with(properties: Value, user: Value, tweak: impl Fn(&mut Show)) -> Runtime<App> {
    let mut rt = window();
    let schema = schema(properties);
    let install = move |s: &mut App| {
        let (schema, mut show) = sample::with_defaults(schema.clone());
        for (name, value) in user.as_object().unwrap() {
            let pointer = format!("/{name}");
            let map = schema.fields.iter().any(|field| {
                field.pointer == pointer
                    && matches!(
                        rules::forms::form(field, rules::forms::Position::Row),
                        rules::forms::Form::Map(_)
                    )
            });
            if map {
                scenes::set_keys(&mut show, &pointer, value.clone());
            } else {
                scenes::set(&mut show, &pointer, value.clone());
            }
        }
        tweak(&mut show);
        sample::install(s, (schema, show));
    };
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, Page::Module(MODULE.into()));
        install(s);
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 4);
    rt.update(|s, _| {
        install(s);
        s.settings_reads.calls.as_mut().unwrap().clear();
    });
    settle(&mut rt, 4);
    rt
}

fn live(properties: Value, user: Value) -> Runtime<App> {
    live_with(properties, user, |_| {})
}

fn pane(rt: &Runtime<App>) -> u64 {
    pane_id(&rt.state)
}

fn key() -> DraftKey {
    DraftKey::new(MODULE, Level::User)
}

#[test]
fn settings_guard_opening_a_website_form_does_not_add_a_host() {
    let mut rt = live(
        json!({"net_hosts":{"title":"Websites reachable without approval", "type":"array","default":[],"items":{"type":"string","description":"A website's exact name, such as api.github.com."}}}),
        json!({"net_hosts":[]}),
    );
    values_page(&mut rt, "/net_hosts");
    let add = value(&rt, "/net_hosts");
    enter(&mut rt, &add);
    assert_eq!(
        action_at(&rt, "/net_hosts"),
        None,
        "opening a form is not a draft"
    );
    assert_eq!(
        rt.state
            .data
            .settings
            .drafts
            .get(&key())
            .and_then(|d| d.change_at("/net_hosts")),
        None,
        "a pending blank host still changes the page even when it cannot be reviewed"
    );
    // This list is not Automations' own, so the Add opens the generic
    // sheet: its heading and Add, never the website's words.
    wait_for(&mut rt, sheet_open);
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some("Add item")),
        "the generic heading"
    );
    assert_eq!(
        label_of(&rt, super::edits::SHEET_ADD).as_deref(),
        Some("Add, Websites reachable without approval"),
        "the generic Add, with the setting's title"
    );
    assert!(!shows(&rt, "Add a website") && !shows(&rt, "Website name"));
}

/// Opens the own page of the setting at `path`, one that holds many values.
fn values_page(rt: &mut Runtime<App>, path: &str) {
    let path = path.to_owned();
    rt.update(|s, tx| go(s, pane_id(s), Page::Values(MODULE.into(), path), tx));
    settle(rt, 4);
}

/// The text an element shows, by its key.
fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
}

fn label_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.label)
}

/// Whether any element's words hold `words`.
fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

/// Selects everything in a box, then types `text` one key at a time.
fn type_keys(rt: &mut Runtime<App>, name: &str, text: &str) {
    focus(rt, name);
    press(
        rt,
        Key::Command('a'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    for c in text.chars() {
        push(rt, Key::Text(c.to_string()));
    }
}

/// A map of numbers whose every key starts at 65, with the module shipping
/// its `default` key, as Magic Context's Execute threshold declares it.
fn threshold() -> Value {
    json!({"m": {"type":"object", "title":"Execute threshold", "default":{"default":65},
        "patternProperties": {"^\\S+$": {"type":"number", "default":65, "minimum":20, "maximum":90}}}})
}

/// Typing 1.25 one key at a time keeps the decimal point after the 1, so
/// the box reads 1.25 and the draft holds 1.25, never 125.
#[test]
fn settings_a_decimal_number_typed_key_by_key_is_the_number_saved() {
    let mut rt = live(json!({"fit": {"type":"number", "default":0.6}}), json!({}));
    let field = value(&rt, "/fit");
    type_keys(&mut rt, &field, "1.25");
    assert_eq!(text_of(&rt, &field).as_deref(), Some("1.25"));
    assert_eq!(action_at(&rt, "/fit"), Some(EditAction::Set(json!(1.25))));
}

/// The commas between a number's digits are only drawn. The caret stays behind
/// the digit it stood behind, also where they move.
#[test]
fn a_digit_typed_in_the_middle_of_a_number_stays_there() {
    let schema = json!({"wait": {"type":"integer", "default":15000}});
    let mut rt = live(schema, json!({"wait": 15000}));
    let field = value(&rt, "/wait");
    type_keys(&mut rt, &field, "15000");
    for key in [Key::End, Key::Left, Key::Left, Key::Backspace] {
        push(&mut rt, key);
    }
    assert_eq!(action_at(&rt, "/wait"), Some(EditAction::Set(json!(1500))));
    push(&mut rt, Key::Text("5".into()));
    assert_eq!(action_at(&rt, "/wait"), Some(EditAction::Set(json!(15500))));
}

#[test]
fn settings_decimal_comma_settles_on_tab_and_review_shows_the_fraction() {
    let mut rt = live(
        json!({"fit": {"type":"number", "title":"Fit", "default":0.6}}),
        json!({"fit":0.6}),
    );
    let field = value(&rt, "/fit");
    type_keys(&mut rt, &field, "0,");
    assert_eq!(text_of(&rt, &field).as_deref(), Some("0,"));
    assert_eq!(action_at(&rt, "/fit"), None);
    for digit in ["3", "5"] {
        push(&mut rt, Key::Text(digit.into()));
    }
    assert_eq!(text_of(&rt, &field).as_deref(), Some("0,35"));
    push(&mut rt, Key::Tab);
    wait_for(&mut rt, |rt| text_of(rt, &field).as_deref() == Some("0.35"));
    enter(&mut rt, review::REVIEW);
    wait_for(&mut rt, |rt| {
        calls(rt)
            .iter()
            .any(|call| matches!(call, Request::LevelPlan { .. }))
    });
    let id = calls(&rt)
        .iter()
        .find_map(|call| match call {
            Request::LevelPlan { id, edits, .. } => {
                let entries = serde_json::to_value(edits).unwrap();
                assert_eq!(entries[0]["path"], "/fit");
                assert_eq!(entries[0]["set"], 0.35);
                Some(id.clone())
            }
            _ => None,
        })
        .unwrap();
    rt.update(|s, _| {
        take_level_plan(
            &mut s.data,
            &id,
            plan_rules::PlanAnswer::Plan(sample::everywhere_plan(
                MODULE,
                json!([sample::row(
                    MODULE,
                    "/fit",
                    (json!(0.6), "user"),
                    (json!(0.35), "user")
                )]),
            )),
        );
    });
    wait_for(&mut rt, |rt| {
        rt.elements().iter().any(|e| {
            !e.exiting
                && e.label
                    .as_deref()
                    .is_some_and(|label| label.contains("Your draft") && label.contains("0.35"))
        })
    });
}

#[test]
fn settings_decimal_comma_in_a_whole_number_leaves_no_edit() {
    let mut rt = live(json!({"limit": {"type":"integer", "default":4}}), json!({}));
    let field = value(&rt, "/limit");
    type_keys(&mut rt, &field, "2,5");
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| !focused(rt, &field));
    assert_eq!(text_of(&rt, &field).as_deref(), Some("2,5"));
    assert_eq!(action_at(&rt, "/limit"), None);
    let draft = &rt.state.data.settings.drafts[&key()];
    assert!(draft.held().is_empty());
    assert_eq!(draft.issues()["/limit"].reason, rules::words::INTEGER);
}

#[test]
fn settings_decimal_comma_after_larger_numbers_is_not_an_automatic_separator() {
    let mut rt = live(json!({"fit": {"type":"number", "default":0.6}}), json!({}));
    let field = value(&rt, "/fit");
    type_keys(&mut rt, &field, "600000");
    assert_eq!(text_of(&rt, &field).as_deref(), Some("600,000"));
    push(&mut rt, Key::Text("0".into()));
    assert_eq!(text_of(&rt, &field).as_deref(), Some("6,000,000"));
    assert_eq!(
        action_at(&rt, "/fit"),
        Some(EditAction::Set(json!(6_000_000.0)))
    );

    let command = Mods {
        cmd: true,
        ctrl: !cfg!(target_os = "macos"),
        logo: cfg!(target_os = "macos"),
        ..Mods::default()
    };
    press(&mut rt, Key::Command('a'), command);
    rt.paste("0,350");
    wait_for(&mut rt, |rt| {
        text_of(rt, &field).as_deref() == Some("0,350")
    });
    assert_eq!(action_at(&rt, "/fit"), Some(EditAction::Set(json!(0.35))));
    press(&mut rt, Key::Command('z'), command);
    wait_for(&mut rt, |rt| {
        text_of(rt, &field).as_deref() == Some("6,000,000")
    });
    assert_eq!(
        action_at(&rt, "/fit"),
        Some(EditAction::Set(json!(6_000_000.0)))
    );
}

/// After Review the review's dialog holds the keyboard while the plan is
/// made, so a second Return does nothing (it never reaches Discard under
/// it), and when the plan comes the keyboard goes to its Apply.
#[test]
fn settings_review_keeps_the_keyboard_then_hands_it_to_approve() {
    let mut rt = super::edits::ready(MODULE);
    let field = value(&rt, "/limit");
    type_over(&mut rt, &field, "5");
    enter(&mut rt, review::REVIEW);
    wait_for(&mut rt, |rt| {
        calls(rt)
            .iter()
            .any(|call| matches!(call, Request::LevelPlan { .. }))
    });
    wait_for(&mut rt, |rt| {
        focused(rt, crate::dialog::settings_review::STATUS)
    });
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, "/limit"),
        Some(EditAction::Set(json!(5))),
        "a second Return discards nothing"
    );
    let id = calls(&rt)
        .iter()
        .find_map(|call| match call {
            Request::LevelPlan { id, .. } => Some(id.clone()),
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
        focused(rt, crate::dialog::settings_review::APPLY)
    });
}

/// The bin on a model the person added takes its row out at once, and the
/// draft takes the key out. The key the module ships has no bin; its arrow
/// goes back to the module's value.
#[test]
fn settings_the_bin_on_an_added_model_takes_its_row_out() {
    let mut rt = live(
        threshold(),
        json!({"m": {"default":75, "openai/gpt-5.5":70}}),
    );
    values_page(&mut rt, "/m");
    let pane = pane(&rt);
    let row = fields::row_key(pane, "/m/openai~1gpt-5.5");
    let bin = format!("settings-remove-{pane}-/m/openai~1gpt-5.5");
    wait_for(&mut rt, |rt| rect_of(rt, &bin).is_some());
    assert!(rect_of(&rt, &format!("settings-remove-{pane}-/m/default")).is_none());
    let arrow = format!("settings-reset-{pane}-/m/default");
    assert!(
        label_of(&rt, &arrow).is_some_and(|label| label.contains("Use the default: 65")),
        "the shipped key goes back to the module's value"
    );
    enter(&mut rt, &bin);
    wait_for(&mut rt, |rt| rect_of(rt, &row).is_none());
    assert_eq!(
        action_at(&rt, "/m/openai~1gpt-5.5"),
        Some(EditAction::Remove)
    );
}

/// Sample replies give a source for each key of a map, as the daemon
/// does, and none for the map itself; a key the person's file doesn't set
/// reads as not set here and has no bin.
#[test]
fn settings_samples_give_each_map_key_its_own_source_and_an_inherited_key_no_bin() {
    let schema = schema(threshold());
    let sources = sample::sources(
        &schema,
        &json!({"m": {"default":65, "openai/gpt":70}}),
        |path| {
            if path.contains("openai") {
                "user".into()
            } else {
                "default".into()
            }
        },
    );
    assert_eq!(
        sources.into_iter().collect::<Vec<_>>(),
        [
            ("/m/default".to_owned(), "default".to_owned()),
            ("/m/openai~1gpt".to_owned(), "user".to_owned())
        ]
    );
    let mut rt = live_with(threshold(), json!({}), |show| {
        show.effective["m"]["openai/gpt"] = json!(70);
        show.layers.push(
            serde_json::from_value(json!({"layer":"user", "document":{"m":{"openai/gpt":70}}}))
                .unwrap(),
        );
        show.sources.insert("/m/openai~1gpt".into(), "user".into());
    });
    values_page(&mut rt, "/m");
    let pane = pane(&rt);
    let own = format!("settings-remove-{pane}-/m/openai~1gpt");
    wait_for(&mut rt, |rt| rect_of(rt, &own).is_some());
    assert!(
        rect_of(&rt, &format!("settings-remove-{pane}-/m/default")).is_none(),
        "a key the person's file doesn't set has no bin"
    );
}

/// The edits the draft at `key` holds, each as its path and action.
fn held_edits(rt: &Runtime<App>) -> Vec<(String, EditAction)> {
    rt.state
        .data
        .settings
        .drafts
        .get(&key())
        .map_or_else(Vec::new, |draft| {
            draft
                .held()
                .iter()
                .map(|edit| (edit.path.clone(), edit.action.clone()))
                .collect()
        })
}

/// Add item… on a list of text opens the Add sheet, whose box waits for
/// the first item: the draft holds nothing at all until Add, the box shows
/// no error before typing, and Add stages the list with that one item.
#[test]
fn settings_add_on_a_list_of_text_waits_for_the_first_item() {
    let mut rt = live(
        json!({"folders": {"type":"array", "title":"Import folders", "minItems":1,
            "items":{"type":"string", "pattern":"^/"}}}),
        json!({}),
    );
    values_page(&mut rt, "/folders");
    let add = value(&rt, "/folders");
    enter(&mut rt, &add);
    let item = sheet_value(&mut rt, 0);
    wait_for(&mut rt, |rt| focused(rt, &item));
    assert!(sheet_open(&rt));
    assert!(
        !rt.state.data.settings.drafts.contains_key(&key()),
        "opening the sheet is no edit, and an empty item is never staged"
    );
    assert!(!shows(&rt, words::PATTERN) && !shows(&rt, "Needs at least"));
    assert!(!sheet_ready(&rt), "Add waits for the first item");
    // An item against the list's rule is said beside the box, and Add
    // waits until it is corrected.
    push(&mut rt, Key::Text("srv".into()));
    wait_for(&mut rt, |rt| shows(rt, words::PATTERN));
    assert!(!sheet_ready(&rt));
    type_over(&mut rt, &item, "/srv");
    assert!(!shows(&rt, words::PATTERN));
    assert!(
        !rt.state.data.settings.drafts.contains_key(&key()),
        "typing is no edit"
    );
    assert!(sheet_ready(&rt));
    push(&mut rt, Key::Enter);
    assert!(!sheet_open(&rt), "Add closes the sheet");
    assert_eq!(
        held_edits(&rt),
        [("/folders".to_owned(), EditAction::Set(json!(["/srv"])))]
    );
}

/// A change held at another scope still shows: the foot says how many and
/// in which scope, as the scope button names it, and its Show goes there.
#[test]
fn settings_changes_at_another_level_show_on_the_foot_with_a_way_there() {
    let mut rt = live(json!({"limit": {"type":"integer", "default":1}}), json!({}));
    let project = DraftKey::new(MODULE, Level::Project("P".into()));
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
        );
        let (_, mut shown) =
            sample::with_defaults(schema(json!({"limit": {"type":"integer", "default":1}})));
        shown.project_id = Some("P".into());
        shown.layers.push(
            serde_json::from_value(json!({"layer":"project", "project_id":"P", "document":{}}))
                .unwrap(),
        );
        let mut above = shown.clone();
        above.through = Some("workspace".into());
        Driver::sample_shows(&mut s.data, &project, shown, above);
        s.data
            .settings
            .draft_forms(&project)
            .unwrap()
            .stage("/limit", EditAction::Set(json!(7)));
    });
    settle(&mut rt, 4);
    let words = words::unsaved_in(1, "Atlas / Reader");
    wait_for(&mut rt, |rt| shows(rt, &words));
    enter(&mut rt, review::SHOW_THERE);
    assert_eq!(
        rt.state.windows.first().panes.settings.level,
        Level::Project("P".into())
    );
}

/// A new key of a map of choices, or of switches with no default, starts
/// unpicked on the Add sheet: its menu reads "Choose…" with no error, a
/// switch is never taken to be off, and Add waits until one is picked.
/// Nothing reaches the draft before Add, which stages exactly the pick.
#[test]
fn settings_a_new_choice_or_switch_reads_choose_until_one_is_picked() {
    let mut rt = live(
        json!({
            "checker": {"type":"object", "additionalProperties":{"type":"string", "enum":["tsc","pyright"]}},
            "tools": {"type":"object", "additionalProperties":{"type":"boolean"}}
        }),
        json!({}),
    );
    let mut staged = Vec::new();
    // The second of each menu's choices: pyright, and Off after On.
    for (map, name, path, picked) in [
        ("/checker", "python", "/checker/python", json!("pyright")),
        ("/tools", "shell", "/tools/shell", json!(false)),
    ] {
        values_page(&mut rt, map);
        let add = value(&rt, map);
        let before = held_edits(&rt);
        enter(&mut rt, &add);
        let name_box = sheet_name(&mut rt);
        assert!(sheet_open(&rt));
        assert_eq!(held_edits(&rt), before, "opening the sheet is no edit");
        type_over(&mut rt, &name_box, name);
        let menu = sheet_value(&mut rt, 0);
        assert!(
            rt.elements()
                .iter()
                .any(|e| !e.exiting && e.text.as_deref() == Some(words::CHOOSE)),
            "the new value reads Choose… at {map}"
        );
        assert!(!shows(&rt, words::BOOLEAN) && !shows(&rt, words::ENUM));
        assert!(!sheet_ready(&rt), "Add waits for a pick at {map}");
        enter(&mut rt, &menu);
        push(&mut rt, Key::Down);
        push(&mut rt, Key::Enter);
        wait_for(&mut rt, sheet_ready);
        assert_eq!(held_edits(&rt), before, "picking is no edit");
        enter(&mut rt, super::edits::SHEET_ADD);
        assert!(!sheet_open(&rt), "Add closes the sheet");
        staged.push((path.to_owned(), EditAction::Set(picked.clone())));
        assert_eq!(held_edits(&rt), staged, "exactly the pick at {map}");
    }
}

/// A description shows whole under its title: no More, nothing folded.
#[test]
fn settings_a_description_shows_whole_with_no_more() {
    let rt = live(
        json!({"x": {"type":"integer", "title":"Execute threshold",
            "description":"First sentence here. Second sentence follows."}}),
        json!({}),
    );
    assert!(shows(&rt, "Second sentence follows."));
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.label.as_deref() == Some("More") || e.text.as_deref() == Some("More"))
    );
}

/// A choice's menu opens on the current choice, so Down then Return picks
/// the next one.
#[test]
fn settings_a_choice_menu_opens_on_the_current_choice() {
    let mut rt = live(
        json!({"mode": {"type":"string", "title":"Mode", "oneOf":[
            {"const":"fast", "title":"Fast and cheap"},
            {"const":"careful", "title":"Careful"},
            {"const":"off", "title":"Off"}
        ], "default":"fast"}}),
        json!({"mode":"careful"}),
    );
    let control = value(&rt, "/mode");
    enter(&mut rt, &control);
    wait_for(&mut rt, |rt| rt.state.windows.first().menu.is_some());
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    assert_eq!(action_at(&rt, "/mode"), Some(EditAction::Set(json!("off"))));
}

/// The key menu marks the key the setting holds and opens on it: Return at
/// once picks it again and changes nothing.
#[test]
fn settings_the_key_menu_opens_on_the_key_held() {
    let mut rt = sample_form(json!({
        "credential":{"type":"object", "x-ck-kind":"credential_ref", "default":{"vault_ref":"another-key"}}
    }));
    wait_for(&mut rt, |rt| calls(rt).contains(&Request::Connectors));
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
    rt.update(|s, _| s.data.settings.credential_keys.receive(Ok::<_, ()>(rows)));
    let pane = pane(&rt);
    let trigger = fields::control_key(pane, "/credential");
    wait_for(&mut rt, |rt| rect_of(rt, &trigger).is_some());
    enter(&mut rt, &trigger);
    wait_for(&mut rt, |rt| rt.state.windows.first().menu.is_some());
    push(&mut rt, Key::Enter);
    assert!(
        rt.state
            .data
            .settings
            .drafts
            .get(&key())
            .is_none_or(|draft| draft.held().is_empty()),
        "the menu opened on the key held, so Return changed nothing"
    );
}

/// The arrow names the default it puts back as the person reads it: an
/// empty text as "empty", a list by its items.
#[test]
fn settings_the_arrow_names_an_empty_or_list_default_readably() {
    let mut rt = live(
        json!({
            "language": {"type":"string", "default":""},
            "branches": {"type":"array", "items":{"type":"string"}, "default":["main","release"]}
        }),
        json!({"language":"fr", "branches":["x"]}),
    );
    let pane = pane(&rt);
    let language = format!("settings-reset-{pane}-/language");
    let branches = format!("settings-reset-{pane}-/branches");
    wait_for(&mut rt, |rt| rect_of(rt, &language).is_some());
    assert!(
        label_of(&rt, &language).is_some_and(|label| label.ends_with("Use the default: empty"))
    );
    assert!(
        label_of(&rt, &branches)
            .is_some_and(|label| label.ends_with("Use the default: main, release"))
    );
}

/// The switch shows the settings up to its level, and the line at the
/// page's end says how many the other levels add. It starts from the
/// person's technical level until they move it.
#[test]
fn settings_the_switch_shows_settings_up_to_its_level() {
    let mut rt = live(
        json!({
            "plain": {"type":"integer", "title":"Plain one", "x-ck-level":"simple"},
            "middle": {"type":"integer", "title":"Middle one"},
            "deep": {"type":"integer", "title":"Deep one", "x-ck-level":"expert"}
        }),
        json!({}),
    );
    let pane = pane(&rt);
    // The profile isn't read, so the switch starts at Advanced.
    assert!(shows(&rt, "Plain one") && shows(&rt, "Middle one"));
    assert!(!shows(&rt, "Deep one"));
    assert!(shows(&rt, "1 more setting shows under Expert."));
    enter(&mut rt, &toolbar::depth_key(pane, Depth::Simple));
    wait_for(&mut rt, |rt| !shows(rt, "Middle one"));
    assert!(shows(&rt, "Plain one"));
    assert!(shows(
        &rt,
        "2 more settings show under Advanced and Expert."
    ));
    assert_eq!(rt.state.panes.settings.depth, Some(Depth::Simple));
    enter(&mut rt, &toolbar::depth_key(pane, Depth::Expert));
    wait_for(&mut rt, |rt| shows(rt, "Deep one"));
    assert!(!shows(&rt, "more setting"));
}

/// Until the person moves the switch it follows their technical level as
/// Fonsos and Projects' profile gives it.
#[test]
fn settings_the_switch_starts_at_the_person_s_technical_level() {
    let mut rt = window();
    assert_eq!(depth(&rt.state), Depth::Advanced);
    rt.update(|s, _| {
        s.data
            .profile
            .apply(Some(alfonso_core::wire::profile::Reply::Updated {
                token: "t".into(),
                level: alfonso_core::chat_levels::Level::Conversation,
                savviness: Some(alfonso_core::wire::profile::Savviness::Starting),
            }));
    });
    assert_eq!(depth(&rt.state), Depth::Simple);
    rt.update(|s, _| s.panes.settings.depth = Some(Depth::Expert));
    assert_eq!(
        depth(&rt.state),
        Depth::Expert,
        "the person's own choice wins"
    );
}

/// Typing in the search box shows each match as a destination under the
/// search's title, at every level, and never as its control: nothing can
/// be changed from the matches. The list of pages stays whole, with no
/// count, and Escape clears the search back to the page that was shown.
#[test]
fn settings_search_shows_destinations_at_every_level_and_escape_clears_it() {
    let mut rt = live(
        json!({
            "fyi": {"type":"integer", "title":"FYI threshold", "x-ck-level":"expert"},
            "other": {"type":"integer", "title":"Other"}
        }),
        json!({}),
    );
    let pane = pane(&rt);
    let nav = nav_key(pane, &Page::Module(MODULE.into()));
    let listed = label_of(&rt, &nav);
    let search = search_key(pane);
    type_keys(&mut rt, &search, "threshold");
    wait_for(&mut rt, |rt| shows(rt, words::SEARCH_RESULTS));
    assert!(shows(&rt, "FYI threshold"), "every level is searched");
    assert!(shows(&rt, words::SEARCH_MATCHES) && shows(&rt, words::ALL_LEVELS));
    assert!(!shows(&rt, "Other"));
    assert!(
        rect_of(&rt, &value(&rt, "/fyi")).is_none(),
        "a match is no control"
    );
    assert_eq!(
        label_of(&rt, &nav),
        listed,
        "the list keeps its pages as they were"
    );
    push(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().panes.settings.search.is_empty());
    wait_for(&mut rt, |rt| shows(rt, "Other"));
    assert_eq!(
        rt.state.windows.first().panes.settings.page,
        Page::Module(MODULE.into())
    );
}

/// An edit to the draft while its review is open withdraws the review: its
/// dialog closes, and the foot says so where the person reviews again. The
/// review is a dialog that keeps the keyboard from the page under it, so
/// the edit comes as a control's press stages one.
#[test]
fn settings_an_edit_while_the_review_is_open_withdraws_it_and_the_foot_says_so() {
    let mut rt = super::edits::ready(MODULE);
    let field = value(&rt, "/limit");
    type_over(&mut rt, &field, "5");
    enter(&mut rt, review::REVIEW);
    let id = calls(&rt)
        .iter()
        .find_map(|call| match call {
            Request::LevelPlan { id, .. } => Some(id.clone()),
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
    rt.update(|s, tx| {
        stage(
            s,
            tx.window_key(),
            &key(),
            "/limit",
            EditAction::Set(json!(6)),
        )
    });
    wait_for(&mut rt, |rt| {
        rect_of(rt, crate::dialog::settings_review::APPLY).is_none()
    });
    assert!(shows(&rt, words::REVIEW_WITHDRAWN));
}

/// A sample's defaults are built as the module's default layer holds them:
/// a group's own default object fills its members' defaults where they have
/// none of their own, and a member's own default wins.
#[test]
fn settings_sample_defaults_fill_members_from_their_group_default() {
    let (_, show) = sample::with_defaults(schema(json!({
        "accounts": {"type":"object", "default":{"metered_fallback":false, "max_wait":"60s"},
            "properties": {
                "max_wait": {"type":"string", "default":"3600s"},
                "metered_fallback": {"type":"boolean"}
            }}
    })));
    assert_eq!(
        show.effective["accounts"],
        json!({"metered_fallback": false, "max_wait": "3600s"})
    );
}

// ---- Model choices: the models Routing lists, read for each opening

/// The second window some tests open beside the first.
const B: &str = "b";

/// Execute threshold's map, declared as keyed by models.
fn model_map() -> Value {
    let mut map = threshold();
    map["m"]["x-ck-key-kind"] = json!("model_ref");
    map
}

/// The requests sent to Routing so far, as attempt and runner, in order.
fn routing(rt: &Runtime<App>) -> Vec<(u64, &'static str)> {
    calls(rt)
        .iter()
        .filter_map(|call| match call {
            Request::ModelOffers { attempt, runner } => Some((*attempt, *runner)),
            _ => None,
        })
        .collect()
}

/// The batches of model names asked for so far.
fn name_reads(rt: &Runtime<App>) -> Vec<Vec<String>> {
    calls(rt)
        .iter()
        .filter_map(|call| match call {
            Request::ModelNames(ids) => Some(ids.clone()),
            _ => None,
        })
        .collect()
}

/// The attempt Routing was last asked about.
fn last_attempt(rt: &Runtime<App>) -> u64 {
    routing(rt).last().expect("Routing was asked").0
}

/// Whether anything went out that plans, applies or gives back a change.
fn sent_a_change(rt: &Runtime<App>) -> bool {
    calls(rt).iter().any(|call| {
        matches!(
            call,
            Request::LevelPlan { .. } | Request::LevelApply { .. } | Request::Discard(_)
        )
    })
}

/// Whether some window's demand asks for the model catalog.
fn catalog_asked(rt: &Runtime<App>) -> bool {
    crate::panes::settings::demand(&rt.state).model_catalog()
}

/// Whether the draft holds nothing to send.
fn nothing_held(rt: &Runtime<App>) -> bool {
    rt.state
        .data
        .settings
        .drafts
        .get(&key())
        .is_none_or(|draft| draft.held().is_empty())
}

fn listing(pairs: &[(&str, &str)]) -> Settled {
    Settled::Listed(
        pairs
            .iter()
            .map(|(provider, model)| Offer {
                provider: (*provider).into(),
                model: (*model).into(),
                billing: Billing::Subscription,
                title: None,
            })
            .collect(),
    )
}

/// Routing's answer about `runner` for `attempt`.
fn answer(rt: &mut Runtime<App>, attempt: u64, runner: &'static str, settled: Settled) {
    rt.update(move |s, _| take_model_offers(&mut s.data, attempt, runner, settled));
    settle(rt, 3);
}

/// Both runners' answers for the attempt Routing was last asked about.
fn answer_both(rt: &mut Runtime<App>, broca: Settled, harness: Settled) {
    let attempt = last_attempt(rt);
    answer(rt, attempt, "broca", broca);
    answer(rt, attempt, "thalamus-harness", harness);
}

/// The dialog's search, which holds the keyboard while it is open. One
/// dialog at most is open over a window, so the keys name no setting.
fn model_search(_: &Runtime<App>, _: &str) -> String {
    crate::dialog::model::SEARCH.to_owned()
}

/// A model's row in the dialog's list, by the exact provider and model of
/// `value`, split at its first slash.
fn model_option(_: &Runtime<App>, value: &str) -> String {
    let (provider, model) = value.split_once('/').expect("a provider and a model");
    crate::dialog::model::choice_key(provider, model)
}

fn model_submit(_: &Runtime<App>, _: &str) -> String {
    models::SUBMIT.to_owned()
}

fn model_retry(_: &Runtime<App>, _: &str) -> String {
    models::RETRY.to_owned()
}

/// Opens the model choice of the map at `path` from its own page, by
/// Return on its Add, and waits for the keyboard to reach its search.
fn open_choice(rt: &mut Runtime<App>, path: &str) {
    values_page(rt, path);
    let add = value(rt, path);
    enter(rt, &add);
    let search = model_search(rt, path);
    wait_for(rt, |rt| focused(rt, &search));
}

/// The exact ids the first window's choice offers, while it is open.
fn offered_here(rt: &Runtime<App>) -> Option<Vec<String>> {
    models::offered(&rt.state, rt.state.windows.first_id())
}

fn picked_here(rt: &Runtime<App>) -> Option<String> {
    models::picked(&rt.state, rt.state.windows.first_id())
}

/// The model catalog is no evidence that a model can be used here: with
/// the catalog held, the choice offers none of it, before Routing answers
/// or after. It is open and has asked Routing about both runners, and the
/// model Routing lists goes into the draft with the map's declared start.
#[test]
fn settings_guard_catalog_is_not_evidence_a_model_is_available() {
    let mut rt = live(model_map(), json!({}));
    values_page(&mut rt, "/m");
    rt.update(|s, _| {
        Driver::sample_models(
            &mut s.data,
            vec![ModelEntry {
                id: "302ai/MiniMax-M1".into(),
                name: Some("MiniMax M1".into()),
                provider: "302.AI".into(),
                retired: false,
            }],
        )
    });
    let add = value(&rt, "/m");
    enter(&mut rt, &add);
    settle(&mut rt, 4);
    let search = model_search(&rt, "/m");
    assert!(
        focused(&rt, &search),
        "the choice is open and holds the keyboard"
    );
    assert_eq!(
        routing(&rt)
            .iter()
            .map(|(_, runner)| *runner)
            .collect::<Vec<_>>(),
        offered::RUNNERS,
        "it asked Routing about both runners"
    );
    assert!(shows(&rt, offered::LOADING));
    assert!(
        !shows(&rt, "302ai/MiniMax-M1") && !shows(&rt, "MiniMax M1"),
        "catalog-only option offered before Routing answered"
    );
    assert_eq!(action_at(&rt, "/m/302ai~1MiniMax-M1"), None);
    answer_both(&mut rt, listing(&[("openai", "gpt-5.5")]), listing(&[]));
    let listed = model_option(&rt, "openai/gpt-5.5");
    wait_for(&mut rt, |rt| rect_of(rt, &listed).is_some());
    assert!(
        !shows(&rt, "302ai/MiniMax-M1") && !shows(&rt, "MiniMax M1"),
        "the catalog adds nothing to Routing's list"
    );
    focus(&mut rt, &search);
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, "/m/openai~1gpt-5.5"),
        Some(EditAction::Set(json!(65)))
    );
    assert_eq!(action_at(&rt, "/m/302ai~1MiniMax-M1"), None);
    assert!(!sent_a_change(&rt));
}

/// Each attempt asks Routing about each runner once: opening, closing with
/// Escape (no draft work, the keyboard back on Add), opening again (a reply
/// for the closed choice fills nothing), and Try again. No poll asks
/// again on its own, and neither opening nor Try again with an empty
/// search asks for the model catalog.
#[test]
fn settings_model_choice_asks_routing_once_per_attempt_and_never_the_catalog() {
    let mut rt = live(model_map(), json!({}));
    open_choice(&mut rt, "/m");
    let first = last_attempt(&rt);
    assert_eq!(
        routing(&rt),
        [(first, "broca"), (first, "thalamus-harness")]
    );
    assert!(!catalog_asked(&rt), "opening asks for no catalog");
    settle(&mut rt, 6);
    assert_eq!(routing(&rt).len(), 2, "no poll asks again");
    push(&mut rt, Key::Escape);
    let add = value(&rt, "/m");
    wait_for(&mut rt, |rt| focused(rt, &add));
    assert_eq!(offered_here(&rt), None, "Escape closed the choice");
    assert!(
        !rt.state.data.settings.drafts.contains_key(&key()),
        "no draft work"
    );
    assert_eq!(routing(&rt).len(), 2, "closing asks nothing");
    enter(&mut rt, &add);
    let second = last_attempt(&rt);
    assert_ne!(first, second);
    assert_eq!(routing(&rt).len(), 4);
    answer(&mut rt, first, "broca", listing(&[("old", "model")]));
    answer(&mut rt, first, "thalamus-harness", listing(&[]));
    assert!(
        shows(&rt, offered::LOADING) && !shows(&rt, "old/model"),
        "a reply for the closed choice fills nothing"
    );
    answer_both(
        &mut rt,
        Settled::Failed(Failure::Refused),
        Settled::Failed(Failure::Unreadable),
    );
    wait_for(&mut rt, |rt| shows(rt, offered::UNUSABLE));
    assert_eq!(
        routing(&rt).len(),
        4,
        "a failure asks nothing again by itself"
    );
    let retry = model_retry(&rt, "/m");
    enter(&mut rt, &retry);
    let third = last_attempt(&rt);
    assert_eq!(
        routing(&rt)[4..],
        [(third, "broca"), (third, "thalamus-harness")]
    );
    assert!(shows(&rt, offered::LOADING));
    assert!(!catalog_asked(&rt), "Try again asks for no catalog");
    assert!(nothing_held(&rt) && !sent_a_change(&rt));
}

/// A window that only looks opens its choice, which reads nothing.
#[test]
fn settings_model_choice_in_a_window_that_only_looks_reads_nothing() {
    let mut rt = live(model_map(), json!({}));
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    values_page(&mut rt, "/m");
    rt.update(|s, tx| models::open_in(s, tx, &key(), "/m", models::Target::Keys));
    settle(&mut rt, 4);
    assert_eq!(offered_here(&rt), Some(Vec::new()), "the choice is open");
    assert!(routing(&rt).is_empty() && name_reads(&rt).is_empty());
}

/// Two windows each with a choice of its own ask for each, and each takes
/// only the answers for its own attempt.
#[test]
fn settings_model_choices_in_two_windows_each_ask_and_take_their_own() {
    let mut properties = model_map();
    properties["n"] = properties["m"].clone();
    let mut rt = live(properties, json!({}));
    open_choice(&mut rt, "/m");
    let a = last_attempt(&rt);
    rt.update(|s, _| s.open_test_window(B));
    rt.set_window_key(Some(B));
    rt.update(|s, tx| {
        let pane = settings_pane(s, Some(B)).expect("B shows Settings");
        go(s, pane, Page::Values(MODULE.into(), "/n".into()), tx);
    });
    settle(&mut rt, 3);
    rt.update(|s, tx| models::open_in(s, tx, &key(), "/n", models::Target::Keys));
    rt.set_window_key(None);
    settle(&mut rt, 3);
    let asked = routing(&rt);
    assert_eq!(
        asked.len(),
        4,
        "one request per runner for each window: {asked:?}"
    );
    let b = asked[3].0;
    assert_ne!(a, b);
    answer(&mut rt, b, "broca", listing(&[("openai", "gpt-5.5")]));
    answer(&mut rt, b, "thalamus-harness", listing(&[]));
    let window_b = rt.state.windows.id(Some(B)).unwrap();
    assert_eq!(
        models::offered(&rt.state, window_b),
        Some(vec!["openai/gpt-5.5".to_owned()])
    );
    assert_eq!(
        offered_here(&rt),
        Some(Vec::new()),
        "the first window's choice still waits for its own"
    );
    assert!(shows(&rt, offered::LOADING));
    assert_eq!(routing(&rt).len(), 4);
}

/// A partial list, then Try again, then both runners failing, leaves no
/// model offered, and a press on Add model held all the while adds
/// nothing.
#[test]
fn settings_model_choice_partial_then_failing_offers_nothing_and_a_held_press_adds_nothing() {
    let mut rt = live(model_map(), json!({}));
    open_choice(&mut rt, "/m");
    let timed_out = "AI Model Routing didn\u{2019}t answer in time.";
    answer_both(
        &mut rt,
        listing(&[("openai", "gpt-5.5")]),
        Settled::Failed(Failure::Unreached(timed_out.into())),
    );
    wait_for(&mut rt, |rt| shows(rt, offered::SOME_UNCHECKED));
    assert!(!shows(&rt, timed_out), "a partial list gives no reason");
    push(&mut rt, Key::Down);
    assert_eq!(picked_here(&rt).as_deref(), Some("openai/gpt-5.5"));
    let submit = model_submit(&rt, "/m");
    wait_for(&mut rt, |rt| rect_of(rt, &submit).is_some());
    let [x, y, w, h] = rect_of(&rt, &submit).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_down(x, y);
    settle(&mut rt, 2);
    let retry = model_retry(&rt, "/m");
    enter(&mut rt, &retry);
    assert_eq!(routing(&rt).len(), 4);
    assert_eq!(
        offered_here(&rt),
        Some(Vec::new()),
        "Try again drops the list"
    );
    answer_both(
        &mut rt,
        Settled::Failed(Failure::Refused),
        Settled::Failed(Failure::OtherRunner),
    );
    wait_for(&mut rt, |rt| shows(rt, offered::UNUSABLE));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(offered_here(&rt), Some(Vec::new()), "no model is offered");
    assert_eq!(picked_here(&rt), None);
    assert!(nothing_held(&rt), "the held press adds nothing");
    assert!(!sent_a_change(&rt));
}

/// A press on Add model held while the search changes adds nothing, even
/// with the pick still in sight; a press made on what shows then adds it.
#[test]
fn settings_model_choice_a_press_held_while_the_search_changes_adds_nothing() {
    let mut rt = live(model_map(), json!({}));
    open_choice(&mut rt, "/m");
    answer_both(
        &mut rt,
        listing(&[("anthropic", "claude-sonnet-5"), ("openai", "gpt-5.5")]),
        listing(&[]),
    );
    push(&mut rt, Key::Down);
    assert_eq!(
        picked_here(&rt).as_deref(),
        Some("anthropic/claude-sonnet-5")
    );
    let submit = model_submit(&rt, "/m");
    wait_for(&mut rt, |rt| rect_of(rt, &submit).is_some());
    let [x, y, w, h] = rect_of(&rt, &submit).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_down(x, y);
    settle(&mut rt, 2);
    let search = model_search(&rt, "/m");
    type_over(&mut rt, &search, "claude");
    assert_eq!(
        picked_here(&rt).as_deref(),
        Some("anthropic/claude-sonnet-5")
    );
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(nothing_held(&rt), "the press began on another list");
    click_on(&mut rt, &submit);
    assert_eq!(
        action_at(&rt, "/m/anthropic~1claude-sonnet-5"),
        Some(EditAction::Set(json!(65)))
    );
}

/// With nothing to offer the choice says why, in plain words, and offers
/// Try again: two empty lists say there are no models; a runner out of
/// reach says so, whichever runner answers first; any other failure, even
/// beside an empty list, gives the one plain reason, never "no models".
/// Loading offers no Try again.
#[test]
fn settings_model_choice_says_why_it_has_nothing_to_offer() {
    let mut rt = live(model_map(), json!({}));
    open_choice(&mut rt, "/m");
    let retry = model_retry(&rt, "/m");
    assert!(shows(&rt, offered::LOADING) && rect_of(&rt, &retry).is_none());
    answer_both(&mut rt, listing(&[]), listing(&[]));
    wait_for(&mut rt, |rt| shows(rt, offered::NO_MODELS));
    assert!(rect_of(&rt, &retry).is_some());
    let timed_out = "AI Model Routing didn\u{2019}t answer in time.";
    for broca_first in [true, false] {
        enter(&mut rt, &retry);
        let attempt = last_attempt(&rt);
        let mut answers = vec![
            (
                "broca",
                Settled::Failed(Failure::Unreached(timed_out.into())),
            ),
            ("thalamus-harness", Settled::Failed(Failure::Refused)),
        ];
        if !broca_first {
            answers.reverse();
        }
        for (runner, settled) in answers {
            answer(&mut rt, attempt, runner, settled);
        }
        wait_for(&mut rt, |rt| shows(rt, timed_out));
        assert!(!shows(&rt, offered::UNUSABLE) && !shows(&rt, offered::NO_MODELS));
    }
    enter(&mut rt, &retry);
    answer_both(&mut rt, Settled::Failed(Failure::Refused), listing(&[]));
    wait_for(&mut rt, |rt| shows(rt, offered::UNUSABLE));
    assert!(!shows(&rt, offered::NO_MODELS));
    assert!(nothing_held(&rt) && !sent_a_change(&rt));
}

/// The choice opens with nothing picked; Return then adds nothing. A model
/// the level already holds shows Already set and can't be picked. A pick
/// the search hides is gone, and Return right after adds nothing. The
/// model picked goes in as its exact pair: a model whose name repeats its
/// provider keeps both, beside the saved key it resembles, which stays.
#[test]
fn settings_model_choice_picks_only_what_the_map_takes_and_adds_the_exact_pair() {
    let mut rt = live(model_map(), json!({"m": {"openai/gpt-5.5": 70}}));
    open_choice(&mut rt, "/m");
    answer_both(
        &mut rt,
        listing(&[("openai", "gpt-5.5"), ("openai", "openai/gpt-5.5")]),
        listing(&[("anthropic", "claude-sonnet-5")]),
    );
    wait_for(&mut rt, |rt| shows(rt, "Already set"));
    assert_eq!(picked_here(&rt), None, "nothing is picked on opening");
    let set = model_option(&rt, "openai/gpt-5.5");
    click_on(&mut rt, &set);
    assert_eq!(picked_here(&rt), None, "a model already set takes no press");
    let search = model_search(&rt, "/m");
    focus(&mut rt, &search);
    push(&mut rt, Key::Enter);
    assert!(nothing_held(&rt), "Return before a pick adds nothing");
    push(&mut rt, Key::Down);
    assert_eq!(
        picked_here(&rt).as_deref(),
        Some("anthropic/claude-sonnet-5")
    );
    type_over(&mut rt, &search, "openai");
    assert_eq!(picked_here(&rt), None, "the search hid the pick");
    push(&mut rt, Key::Enter);
    assert!(
        nothing_held(&rt),
        "Return right after the pick went adds nothing"
    );
    push(&mut rt, Key::Down);
    assert_eq!(
        picked_here(&rt).as_deref(),
        Some("openai/openai/gpt-5.5"),
        "the model already set is stepped over"
    );
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, "/m/openai~1openai~1gpt-5.5"),
        Some(EditAction::Set(json!(65)))
    );
    assert_eq!(
        action_at(&rt, "/m/openai~1gpt-5.5"),
        None,
        "the saved key stays"
    );
    let row = value(&rt, "/m/openai~1openai~1gpt-5.5");
    wait_for(&mut rt, |rt| focused(rt, &row));
    assert_eq!(offered_here(&rt), None, "the choice closed on the new row");
    assert!(!sent_a_change(&rt));
}

/// Another window's edit elsewhere in the same draft leaves the choice
/// open with its pick; another window's change to the map it adds to
/// closes it, and nothing is added.
#[test]
fn settings_model_choice_stays_through_an_edit_elsewhere_and_closes_when_its_map_changes() {
    let mut properties = model_map();
    properties["limit"] = json!({"type": "integer", "default": 1});
    let mut rt = live(properties, json!({"m": {"keep/one": 50}}));
    open_choice(&mut rt, "/m");
    answer_both(&mut rt, listing(&[("openai", "gpt-5.5")]), listing(&[]));
    push(&mut rt, Key::Down);
    assert_eq!(picked_here(&rt).as_deref(), Some("openai/gpt-5.5"));
    rt.update(|s, _| s.open_test_window(B));
    let in_b = |rt: &mut Runtime<App>, page: Page, path: &'static str, action: EditAction| {
        rt.set_window_key(Some(B));
        rt.update(|s, tx| {
            let pane = settings_pane(s, Some(B)).expect("B shows Settings");
            go(s, pane, page, tx);
        });
        settle(rt, 3);
        rt.update(|s, _| stage(s, Some(B), &key(), path, action));
        rt.set_window_key(None);
        settle(rt, 3);
    };
    in_b(
        &mut rt,
        Page::Module(MODULE.into()),
        "/limit",
        EditAction::Set(json!(5)),
    );
    assert_eq!(action_at(&rt, "/limit"), Some(EditAction::Set(json!(5))));
    assert_eq!(
        picked_here(&rt).as_deref(),
        Some("openai/gpt-5.5"),
        "an edit elsewhere keeps the choice and its pick"
    );
    in_b(
        &mut rt,
        Page::Values(MODULE.into(), "/m".into()),
        "/m/keep~1one",
        EditAction::Remove,
    );
    assert_eq!(action_at(&rt, "/m/keep~1one"), Some(EditAction::Remove));
    assert_eq!(
        offered_here(&rt),
        None,
        "a change to its map closed the choice"
    );
    push(&mut rt, Key::Enter);
    assert_eq!(action_at(&rt, "/m/openai~1gpt-5.5"), None);
}

/// Leaving the page and coming back, another scope, and a dropped
/// connection each close the choice, and none adds anything.
#[test]
fn settings_model_choice_closes_when_its_page_scope_or_connection_goes() {
    let mut rt = live(model_map(), json!({}));
    let reopen = |rt: &mut Runtime<App>| {
        open_choice(rt, "/m");
        answer_both(rt, listing(&[("openai", "gpt-5.5")]), listing(&[]));
        push(rt, Key::Down);
        assert_eq!(picked_here(rt).as_deref(), Some("openai/gpt-5.5"));
    };
    reopen(&mut rt);
    rt.update(|s, tx| go(s, pane_id(s), Page::Appearance, tx));
    settle(&mut rt, 3);
    values_page(&mut rt, "/m");
    assert_eq!(offered_here(&rt), None, "coming back brings no choice back");
    reopen(&mut rt);
    rt.update(|s, tx| select_level(s, pane_id(s), Level::Project("P".into()), tx));
    settle(&mut rt, 3);
    assert_eq!(offered_here(&rt), None, "another scope closed it");
    rt.update(|s, tx| select_level(s, pane_id(s), Level::User, tx));
    settle(&mut rt, 3);
    reopen(&mut rt);
    rt.update(|s, _| {
        crate::source::connection::connection_changed(
            &mut s.data,
            subc_client_rs::ConnectionState::Dropped,
        )
    });
    settle(&mut rt, 3);
    assert_eq!(offered_here(&rt), None, "a dropped connection closed it");
    assert!(nothing_held(&rt) && !sent_a_change(&rt));
}

/// The names of the models offered come in batches of 64 and never hold
/// up a pick: a name from the later batch shows beside its model while the
/// search and the pick stay. A model answered with no name, and one whose
/// id is too long to ask about, show and go in by their exact ids.
#[test]
fn settings_model_choice_names_come_later_without_moving_the_pick() {
    let mut rt = live(model_map(), json!({}));
    open_choice(&mut rt, "/m");
    let long = "x".repeat(300);
    let mut models: Vec<String> = (0..70).map(|at| format!("m-{at:03}")).collect();
    models.push(long.clone());
    let pairs: Vec<(&str, &str)> = models
        .iter()
        .map(|model| ("vendor", model.as_str()))
        .collect();
    answer_both(&mut rt, listing(&pairs), listing(&[]));
    let first = name_reads(&rt);
    assert_eq!(first.len(), 1, "one batch at a time");
    assert_eq!(first[0].len(), 64);
    let search = model_search(&rt, "/m");
    type_over(&mut rt, &search, "m-06");
    push(&mut rt, Key::Down);
    assert_eq!(picked_here(&rt).as_deref(), Some("vendor/m-060"));
    let unnamed: Names = first[0].iter().map(|id| (id.clone(), None)).collect();
    rt.update(move |s, _| take_model_names(&mut s.data, Ok(unnamed)));
    settle(&mut rt, 3);
    let later = name_reads(&rt);
    assert_eq!(later.len(), 2);
    assert_eq!(
        later[1],
        (64..70)
            .map(|at| format!("vendor/m-{at:03}"))
            .collect::<Vec<_>>(),
        "the rest, without the id too long to ask about"
    );
    let named: Names = later[1]
        .iter()
        .map(|id| {
            let name = (id == "vendor/m-066").then(|| ModelName {
                name: "Sixty Six".into(),
                provider: None,
                variant: None,
            });
            (id.clone(), name)
        })
        .collect();
    rt.update(move |s, _| take_model_names(&mut s.data, Ok(named)));
    // The dialog names its models again in the poll after the one that
    // takes the names, and that poll draws them.
    settle(&mut rt, 3);
    let first = rt.state.windows.first_id();
    assert!(models::names_shown(&rt.state, first).contains(&"Sixty Six".to_owned()));
    wait_for(&mut rt, |rt| shows(rt, "Sixty Six"));
    assert_eq!(
        picked_here(&rt).as_deref(),
        Some("vendor/m-060"),
        "the pick stays"
    );
    assert_eq!(
        text_of(&rt, &search).as_deref(),
        Some("m-06"),
        "the search stays"
    );
    settle(&mut rt, 4);
    assert_eq!(
        name_reads(&rt).len(),
        2,
        "every model answered: none asked again"
    );
    type_over(&mut rt, &search, "xxxxxxxx");
    push(&mut rt, Key::Down);
    let exact = format!("vendor/{long}");
    assert_eq!(picked_here(&rt).as_deref(), Some(exact.as_str()));
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, &format!("/m/vendor~1{long}")),
        Some(EditAction::Set(json!(65)))
    );
}

/// While the names can't be read, the choice asks for one batch, and no
/// more until the names cache's pause has passed, however long it stays
/// open; every model can still be picked by its exact id.
#[test]
fn settings_model_choice_waits_after_names_fail_and_every_model_stays_pickable() {
    let mut rt = live(model_map(), json!({}));
    open_choice(&mut rt, "/m");
    answer_both(
        &mut rt,
        listing(&[("anthropic", "claude-sonnet-5"), ("openai", "gpt-5.5")]),
        listing(&[]),
    );
    assert_eq!(name_reads(&rt).len(), 1);
    rt.update(|s, _| take_model_names(&mut s.data, Err("Model names couldn't be read.".into())));
    for _ in 0..5 {
        settle(&mut rt, 3);
    }
    assert_eq!(name_reads(&rt).len(), 1, "no batch while the pause lasts");
    push(&mut rt, Key::Down);
    assert_eq!(
        picked_here(&rt).as_deref(),
        Some("anthropic/claude-sonnet-5")
    );
    push(&mut rt, Key::Down);
    assert_eq!(picked_here(&rt).as_deref(), Some("openai/gpt-5.5"));
    advance_reads(&mut rt, RETRY_AFTER);
    assert_eq!(
        name_reads(&rt).len(),
        2,
        "one batch once the pause has passed"
    );
}

/// A value for the map's column that breaks its bounds keeps Add model
/// from adding and the choice open; a valid one, a fraction included, goes
/// in as given.
#[test]
fn settings_model_choice_with_a_value_out_of_bounds_adds_nothing_and_stays_open() {
    let mut rt = live(model_map(), json!({}));
    open_choice(&mut rt, "/m");
    answer_both(&mut rt, listing(&[("openai", "gpt-5.5")]), listing(&[]));
    push(&mut rt, Key::Down);
    let first = rt.state.windows.first_id();
    rt.update(move |s, _| models::choose_value(s, first, "/m", json!(95)));
    settle(&mut rt, 3);
    push(&mut rt, Key::Enter);
    assert!(nothing_held(&rt));
    assert!(offered_here(&rt).is_some(), "the choice stays open");
    rt.update(move |s, _| models::choose_value(s, first, "/m", json!(80.5)));
    settle(&mut rt, 3);
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, "/m/openai~1gpt-5.5"),
        Some(EditAction::Set(json!(80.5)))
    );
}

/// A setting that holds one model takes the model picked in its place. A
/// list of models adds one at its end and replaces an item in place, each
/// checked against the rule for the list's items: a model that rule
/// refuses shows Not allowed here; one the list already holds is still
/// offered, as a list keeps repeats.
#[test]
fn settings_model_choice_sets_a_setting_and_edits_a_list_by_its_items_rule() {
    let mut rt = live(
        json!({
            "main": {"type":"string", "x-ck-kind":"model_ref", "title":"Main model"},
            "ladder": {"type":"array", "title":"Ladder",
                "items":{"type":"string", "x-ck-kind":"model_ref", "pattern":"^[a-z]+/[a-z0-9.-]+$"}}
        }),
        json!({"ladder": ["openai/gpt-5.5"]}),
    );
    let main = value(&rt, "/main");
    enter(&mut rt, &main);
    let search = model_search(&rt, "/main");
    wait_for(&mut rt, |rt| focused(rt, &search));
    assert!(shows(&rt, "Choose model"));
    answer_both(
        &mut rt,
        listing(&[("anthropic", "claude-sonnet-5")]),
        listing(&[]),
    );
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, "/main"),
        Some(EditAction::Set(json!("anthropic/claude-sonnet-5")))
    );
    open_choice(&mut rt, "/ladder");
    answer_both(
        &mut rt,
        listing(&[("openai", "gpt-5.5"), ("openai", "openai/gpt-5.5")]),
        listing(&[]),
    );
    wait_for(&mut rt, |rt| shows(rt, "Not allowed here"));
    push(&mut rt, Key::Down);
    assert_eq!(picked_here(&rt).as_deref(), Some("openai/gpt-5.5"));
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, "/ladder"),
        Some(EditAction::Set(json!(["openai/gpt-5.5", "openai/gpt-5.5"])))
    );
    let item = value(&rt, "/ladder/0");
    enter(&mut rt, &item);
    let search = model_search(&rt, "/ladder/0");
    wait_for(&mut rt, |rt| focused(rt, &search));
    answer_both(
        &mut rt,
        listing(&[
            ("anthropic", "claude-sonnet-5"),
            ("openai", "openai/gpt-5.5"),
        ]),
        listing(&[]),
    );
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, "/ladder"),
        Some(EditAction::Set(json!([
            "anthropic/claude-sonnet-5",
            "openai/gpt-5.5"
        ])))
    );
    assert!(!sent_a_change(&rt));
}
