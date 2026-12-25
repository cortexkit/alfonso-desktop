use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::*;
use crate::panes::settings::levels::{Half, Reads};
use crate::panes::settings::rows::LevelRows;
use crate::panes::settings::state::SettingsState;
use crate::panes::settings::{Listed, form_sections, forms, search, setting_count};
use crate::wire::health::ModuleNames;
use crate::wire::settings::{
    DraftKey, EditAction, Level, Show, decode_modules, decode_schema, decode_show,
};

const MODULE: &str = "sample-setting-dependencies";

fn sample(name: &str) -> Vec<u8> {
    fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/config-settings-v1")
            .join(name),
    )
    .unwrap()
}

fn schema() -> Schema {
    decode_schema(&sample("schema-dependencies.reply.json")).unwrap()
}

fn show(name: &str) -> Show {
    decode_show(&sample(name)).unwrap()
}

/// The show sample with each dependency row's members changed by `edit`.
fn show_with(edit: impl Fn(&mut Value)) -> Show {
    let mut body: Value = serde_json::from_slice(&sample("show-dependencies.reply.json")).unwrap();
    for row in body["dependencies"].as_array_mut().unwrap() {
        edit(row);
    }
    serde_json::from_value(body).unwrap()
}

fn pointers(fields: &[Field], out: &mut Vec<String>) {
    for field in fields {
        out.push(field.pointer.clone());
        pointers(&field.children, out);
    }
}

#[test]
fn settings_dependencies_decode_provider_module_id() {
    let schema = decode_schema(&sample("schema-dependencies.reply.json"));
    assert!(
        schema.is_ok(),
        "config.schema dependency provider: {schema:?}"
    );
    let shown = decode_show(&sample("show-dependencies.reply.json"));
    assert!(shown.is_ok(), "config.show dependency provider: {shown:?}");
    let schema = schema.unwrap();
    let shown = shown.unwrap();
    for dependencies in [&schema.dependencies, &shown.dependencies] {
        let need = dependencies
            .iter()
            .find(|need| need.path == "/publish")
            .unwrap();
        let [provider] = need.provided_by.as_slice() else {
            panic!("the setting needs one provider");
        };
        assert_eq!(provider.module_id, "ckbus");
        assert_eq!(provider.name.as_deref(), Some("Message Bus"));
        assert_eq!(
            Needs::new(&schema, dependencies).lines("/publish"),
            ["Install Message Bus to use this."]
        );
    }
}

#[test]
fn the_dependency_samples_name_an_unmet_group_a_value_and_a_system() {
    let schema = schema();
    let shown = show("show-dependencies.reply.json");
    assert_eq!(schema.module_id, MODULE);
    assert_eq!(schema.dependencies, shown.dependencies);
    let rows: Vec<_> = shown
        .dependencies
        .iter()
        .map(|need| {
            (
                need.path.as_str(),
                need.value.clone(),
                need.unmet_requires.clone(),
                need.not_on_this_system,
                need.provided_by.len(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (
                "/archive~1sync",
                None,
                vec!["archive/v1".to_owned()],
                false,
                0
            ),
            (
                "/mode",
                Some(json!("spoken")),
                vec!["speech/v1".to_owned()],
                false,
                0
            ),
            (
                "/publish",
                None,
                vec!["message-bus/v1".to_owned()],
                false,
                1
            ),
            ("/shortcut", None, Vec::new(), true, 0),
        ]
    );
    // The values the person set stay in the reply whatever is missing.
    assert_eq!(shown.value_at("/mode"), Some(&json!("spoken")));
    assert_eq!(shown.value_at("/archive~1sync/enabled"), Some(&json!(true)));
    // A host where every need is met sends no `dependencies` member at all.
    assert!(
        show("show-dependencies-satisfied.reply.json")
            .dependencies
            .is_empty()
    );
}

#[test]
fn an_unmet_group_greys_its_rows_with_one_line_under_its_heading() {
    let schema = schema();
    let shown = show("show-dependencies.reply.json");
    let needs = Needs::new(&schema, &shown.dependencies);
    assert!(needs.greyed("/archive~1sync"));
    assert!(
        needs.greyed("/archive~1sync/enabled"),
        "a setting inside a group that needs a module is greyed with it"
    );
    assert_eq!(needs.lines("/archive~1sync"), [words::NEEDS_A_MODULE]);
    assert_eq!(
        words::NEEDS_A_MODULE,
        "Needs a module that isn't installed."
    );
    assert!(
        needs.lines("/archive~1sync/enabled").is_empty(),
        "the group's line is said once, under its heading"
    );
    // A screen reader on a row inside the group still hears why.
    assert_eq!(
        needs.reasons("/archive~1sync/enabled"),
        [words::NEEDS_A_MODULE]
    );
    // A neighbour whose name only starts the same is not inside the group.
    assert!(!needs.greyed("/archive~1sync2"));
    assert!(!needs.greyed("/enabled"));
}

#[test]
fn an_unmet_value_greys_only_that_value_of_the_choice() {
    let schema = schema();
    let shown = show("show-dependencies.reply.json");
    let needs = Needs::new(&schema, &shown.dependencies);
    assert!(!needs.greyed("/mode"), "the choice itself can still change");
    assert!(needs.lines("/mode").is_empty());
    assert_eq!(
        needs.values("/mode"),
        [(&json!("spoken"), words::NEEDS_A_MODULE.to_owned())]
    );
}

#[test]
fn a_setting_not_on_this_system_names_the_systems_it_applies_on() {
    let schema = schema();
    let shown = show("show-dependencies.reply.json");
    let needs = Needs::new(&schema, &shown.dependencies);
    assert!(needs.greyed("/shortcut"));
    assert_eq!(needs.lines("/shortcut"), ["Applies on Windows only."]);

    assert_eq!(words::applies_only_on(&["macos"]), "Applies on macOS only.");
    assert_eq!(
        words::applies_only_on(&["windows", "linux"]),
        "Applies on Linux and Windows only."
    );
    assert_eq!(
        words::applies_only_on(&["windows", "linux", "macos"]),
        "Applies on macOS, Linux and Windows only."
    );
    assert_eq!(
        words::applies_only_on(&["freebsd", "macos"]),
        "Applies on macOS only.",
        "a system this app doesn't know is left out"
    );
    assert_eq!(
        words::applies_only_on(&["freebsd"]),
        "Doesn't apply on this computer."
    );
    assert_eq!(words::applies_only_on(&[]), words::NOT_ON_THIS_COMPUTER);

    // A setting that needs a module and isn't for this system says both.
    let both = show_with(|row| {
        if row["path"] == "/shortcut" {
            row["unmet_requires"] = json!(["keys/v1"]);
        }
    });
    let needs = Needs::new(&schema, &both.dependencies);
    assert_eq!(
        needs.lines("/shortcut"),
        [words::NEEDS_A_MODULE, "Applies on Windows only."]
    );

    // One value of a choice can name its own systems in its branch.
    let mut raw: Value = serde_json::from_slice(&sample("schema-dependencies.reply.json")).unwrap();
    raw["schema"]["properties"]["mode"]["oneOf"][0]["x-ck-platforms"] = json!(["macos"]);
    let branchy = decode_schema(&serde_json::to_vec(&raw).unwrap()).unwrap();
    let silent: Vec<Dependency> = serde_json::from_value(
        json!([{"path": "/mode", "value": "silent", "not_on_this_system": true}]),
    )
    .unwrap();
    assert_eq!(
        Needs::new(&branchy, &silent).values("/mode"),
        [(&json!("silent"), "Applies on macOS only.".to_owned())]
    );
}

#[test]
fn a_need_names_the_module_to_install_only_when_the_daemon_names_one() {
    let schema = schema();
    let named = show_with(|row| {
        row["provided_by"] = json!([{"module_id": "archive-keeper", "name": "Archive Keeper"}]);
    });
    let needs = Needs::new(&schema, &named.dependencies);
    assert_eq!(
        needs.lines("/archive~1sync"),
        ["Install Archive Keeper to use this."]
    );
    assert_eq!(
        needs.values("/mode"),
        [(
            &json!("spoken"),
            "Install Archive Keeper to use this.".to_owned()
        )]
    );
    // The system is not a module to install.
    assert_eq!(needs.lines("/shortcut"), ["Applies on Windows only."]);

    for providers in [
        json!([{"module_id": "a", "name": "A"}, {"module_id": "b", "name": "B"}]),
        json!([{"module_id": "a"}]),
        json!([{"module_id": "a", "name": "  "}]),
        json!([]),
    ] {
        let unnamed = show_with(|row| row["provided_by"] = providers.clone());
        assert_eq!(
            Needs::new(&schema, &unnamed.dependencies).lines("/archive~1sync"),
            [words::NEEDS_A_MODULE],
            "{providers}"
        );
    }
}

#[test]
fn the_satisfied_sample_greys_nothing() {
    let schema = schema();
    let shown = show("show-dependencies-satisfied.reply.json");
    let needs = Needs::new(&schema, &shown.dependencies);
    let mut all = Vec::new();
    pointers(&schema.fields, &mut all);
    assert_eq!(all.len(), 7);
    for path in &all {
        assert!(!needs.greyed(path), "{path}");
        assert!(needs.lines(path).is_empty(), "{path}");
        assert!(needs.values(path).is_empty(), "{path}");
    }
}

/// A page of the sample module at the person's own level, read from `shown`.
fn page(shown: Show) -> (SettingsState, Reads, DraftKey) {
    let mut state = SettingsState::default();
    state.schemas.insert(MODULE.into(), Ok(schema()));
    let mut reads = Reads::default();
    let key = DraftKey::new(MODULE, Level::User);
    let read = reads.begin(key.clone(), None, &[], 0).unwrap();
    let mut above = shown.clone();
    above.through = Some("fleet".into());
    assert!(reads.receive(&mut state, &read, Half::Shown, Some(shown)));
    assert!(reads.receive(&mut state, &read, Half::Above, Some(above)));
    (state, reads, key)
}

fn hidden_on(state: &SettingsState, reads: &Reads, key: &DraftKey) -> Vec<String> {
    LevelRows::new(state, reads, key, &[])
        .unwrap()
        .hidden()
        .into_iter()
        .collect()
}

#[test]
fn a_shown_when_setting_follows_the_effective_value_a_default_and_an_unapproved_change() {
    // A default that holds the condition counts though no layer the person
    // writes sets it: the effective value is compared, not their own file.
    let mut on_by_default = show("show-dependencies.reply.json");
    on_by_default.effective["enabled"] = json!(true);
    for layer in &mut on_by_default.layers {
        if layer.layer == "default" {
            layer.document["enabled"] = json!(true);
        }
    }
    assert_eq!(on_by_default.source_of("/enabled"), Some("default"));
    let (state, reads, key) = page(on_by_default);
    assert_eq!(
        hidden_on(&state, &reads, &key),
        ["/extension_flag"],
        "a default that holds the condition shows the setting"
    );

    // In the sample `enabled` is false by default, so the shortcut it shows
    // is hidden.
    let (mut state, reads, key) = page(show("show-dependencies.reply.json"));
    assert_eq!(
        hidden_on(&state, &reads, &key),
        ["/extension_flag", "/shortcut"]
    );
    // Turning the switch on before approving shows the shortcut at once.
    assert!(
        state
            .draft_forms(&key)
            .unwrap()
            .stage("/enabled", EditAction::Set(json!(true)))
    );
    assert_eq!(hidden_on(&state, &reads, &key), ["/extension_flag"]);
}

#[test]
fn a_shown_when_mark_compares_one_scalar_and_ignores_a_shape_it_cant_read() {
    let mark = |equals: Value| {
        decode_schema(
            &serde_json::to_vec(&json!({
                "module_id": "m", "schema_digest": "d",
                "schema": {"properties": {
                    "x": {"type": "string", "x-ck-shown-when": {"setting": "/p", "equals": equals}}
                }}
            }))
            .unwrap(),
        )
        .unwrap()
        .fields
        .remove(0)
    };
    let shows_for = |field: &Field, value: Option<Value>| shows(field, &|_| value.clone());
    let remote = mark(json!("remote"));
    assert!(shows_for(&remote, Some(json!("remote"))));
    assert!(!shows_for(&remote, Some(json!("local"))));
    assert!(
        !shows_for(&remote, None),
        "a setting with no value holds nothing"
    );
    assert!(
        shows_for(&mark(json!(1)), Some(json!(1.0))),
        "numbers compare as numbers"
    );
    // A list or an object isn't a value this mark compares, so the setting
    // shows rather than hiding with no way to bring it back.
    assert!(shows_for(&mark(json!(["remote"])), None));
}

#[test]
fn a_hidden_setting_is_on_no_page_and_in_no_search_or_count() {
    let schema = schema();
    let rows: Vec<&str> = form_sections(&schema.fields)
        .iter()
        .flat_map(|section| forms::page_rows(&section.fields))
        .map(|field| field.pointer.as_str())
        .collect();
    assert_eq!(
        rows,
        [
            "/enabled",
            "/mode",
            "/publish",
            "/shortcut",
            "/archive~1sync/enabled"
        ],
        "the setting marked hidden is on no page"
    );
    assert_eq!(setting_count(&schema), "5 settings");

    // Read with the shortcut's condition holding, so only the hidden mark
    // keeps a setting out of the search.
    let mut shown = show("show-dependencies.reply.json");
    shown.effective["enabled"] = json!(true);
    let (mut state, reads, _) = page(shown);
    state.modules = Some(Ok(decode_modules(
        json!({"stamped": true, "modules": [
            {"module_id": MODULE, "status": "adopted", "gated": true}
        ]})
        .to_string()
        .as_bytes(),
    )
    .unwrap()));
    let names = ModuleNames::default();
    let index = search::index(&search::Sources {
        state: &state,
        reads: &reads,
        names: &names,
        level: &Level::User,
        catalog: search::Catalog::Unavailable,
        app: search::AppValues {
            theme: crate::appearance::Theme::Light,
            accent: crate::appearance::Accent::Ink,
            icon: None,
            keys: crate::input::Keys::default(),
            microphone: None,
            mac: false,
            own: Listed::default(),
        },
    });
    let settings = |words: &str| -> Vec<search::Goal> {
        index
            .find(&search::query(words).unwrap())
            .found
            .into_iter()
            .map(|found| found.goal)
            .filter(|goal| matches!(goal, search::Goal::Setting { .. }))
            .collect()
    };
    for words in ["extension", "Enable the extension"] {
        assert_eq!(settings(words), [], "{words}");
    }
    // Its neighbours are still found.
    assert_eq!(
        settings("keyboard"),
        [search::Goal::Setting {
            module: MODULE.into(),
            path: "/shortcut".into()
        }]
    );
}

fn change(path: &str, old: Option<Value>, new: Option<Value>) -> ChangedField {
    ChangedField {
        module_id: MODULE.into(),
        project_id: None,
        path: path.into(),
        old,
        new,
        old_source: Some("default".into()),
        new_source: Some("user".into()),
        apply: "live".into(),
        reasons: Vec::new(),
    }
}

#[test]
fn a_review_says_what_a_change_shows_or_hides() {
    let schema = schema();
    assert_eq!(
        review_lines(
            &schema,
            &change("/enabled", Some(json!(false)), Some(json!(true)))
        ),
        ["Turning enabled on also shows shortcut."]
    );
    assert_eq!(
        review_lines(
            &schema,
            &change("/enabled", Some(json!(true)), Some(json!(false)))
        ),
        ["Turning enabled off also hides shortcut."]
    );
    // A change that leaves the condition as it was says nothing more, and
    // a change elsewhere touches no condition.
    assert!(review_lines(&schema, &change("/enabled", None, Some(json!(false)))).is_empty());
    assert!(
        review_lines(
            &schema,
            &change("/mode", Some(json!("silent")), Some(json!("spoken")))
        )
        .is_empty()
    );

    let other = decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": "m", "schema_digest": "d",
            "schema": {"properties": {
                "provider": {"type": "string", "title": "Provider", "enum": ["local", "remote"]},
                "endpoint": {"type": "string", "title": "Endpoint",
                    "x-ck-shown-when": {"setting": "/provider", "equals": "remote"}},
                "secret": {"type": "string", "x-ck-hidden": true,
                    "x-ck-shown-when": {"setting": "/provider", "equals": "remote"}},
                "local": {"type": "object", "title": "Local engine", "properties": {
                    "direct": {"type": "boolean", "title": "Direct runs"},
                    "limit": {"type": "integer", "title": "Time limit",
                        "x-ck-shown-when": {"setting": "/local/direct", "equals": false}}
                }}
            }}
        }))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        review_lines(
            &other,
            &change("/provider", Some(json!("local")), Some(json!("remote")))
        ),
        ["Changing Provider also shows Endpoint."],
        "a hidden setting is never named"
    );
    assert_eq!(
        review_lines(&other, &change("/provider", Some(json!("remote")), None)),
        ["Changing Provider also hides Endpoint."]
    );
    // A condition that holds while a switch is off, changed through the
    // group that holds the switch.
    assert_eq!(
        review_lines(
            &other,
            &change(
                "/local",
                Some(json!({"direct": false})),
                Some(json!({"direct": true}))
            )
        ),
        ["Turning Direct runs on also hides Time limit."]
    );
    assert_eq!(
        review_lines(
            &other,
            &change("/local/direct", Some(json!(true)), Some(json!(false)))
        ),
        ["Turning Direct runs off also shows Time limit."]
    );
}
