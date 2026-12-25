use serde_json::json;

use super::*;
use crate::wire::settings::decode_schema;

#[test]
fn settings_hints_choose_the_forms_from_the_pinned_schema() {
    let schema = decode_schema(fixture_bytes!(
        "config-settings-v1/schema-display-hints.reply.json"
    ))
    .unwrap();
    let by_path = |path| {
        schema
            .fields
            .iter()
            .find(|field| field.pointer == path)
            .unwrap()
    };
    let row = |path| form(by_path(path), Position::TopLevel);

    assert_eq!(row("/default_model"), Form::Scalar(Scalar::Model));
    assert_eq!(row("/model_ladder"), Form::List(Scalar::Model));
    assert!(ordered(by_path("/model_ladder")));
    assert_eq!(
        row("/workspace_folders"),
        Form::List(Scalar::Path(PathKind::Folder))
    );
    assert!(!ordered(by_path("/workspace_folders")));

    let columns = table_columns(&schema.fields, "model_settings");
    assert_eq!(
        columns
            .iter()
            .map(|field| field.pointer.as_str())
            .collect::<Vec<_>>(),
        ["/output_limits", "/streaming"]
    );
    for (field, kind, layers, apply) in [
        (
            "/output_limits",
            Scalar::Number,
            &["user"][..],
            "new_sessions",
        ),
        ("/streaming", Scalar::Switch, &["user", "workspace"], "live"),
    ] {
        let Form::Map(map) = row(field) else {
            panic!("expected a table column: {field}")
        };
        assert!(map.model_keys);
        assert_eq!(map.table, Some("model_settings"));
        assert_eq!(map.entry(), Form::Scalar(kind));
        assert_eq!(map.value.layers, layers);
        assert_eq!(map.value.apply.as_deref(), Some(apply));
    }
}

#[test]
fn settings_hints_ignore_unknown_and_misplaced_hints_without_refusing_schema() {
    let raw = json!({
        "module_id":"example", "schema_digest":"example",
        "schema":{"type":"object", "properties":{
            "unknown":{"type":"string","x-ck-future": true,"x-ck-key-kind":"model_ref","x-ck-table":"table"},
            "bad_path":{"type":"boolean","x-ck-kind":"path","x-ck-path":"folder"},
            "unknown_path":{"type":"string","x-ck-kind":"path","x-ck-path":"another"},
            "untyped_path":{"type":"string","x-ck-path":"folder"},
            "file":{"type":"string","x-ck-kind":"path","x-ck-path":"file"},
            "bad_table":{"type":"object","x-ck-table":"-bad","patternProperties":{".*":{"type":"integer"}}},
            "not_a_table":{"type":"object","x-ck-table":"table","properties":{"named":{"type":"integer"}}},
            "bad_order":{"type":"string","x-ck-ordered":true},
            "not_ordered":{"type":"array","x-ck-ordered":"true","items":{"type":"string"}},
            "schedule":{"type":"string","x-ck-kind":"schedule"},
            "bad_schedule":{"type":"integer","x-ck-kind":"schedule"},
            "unknown_kind":{"type":"string","x-ck-kind":"timetable"}
        }}
    });
    let schema = decode_schema(raw.to_string().as_bytes()).unwrap();
    let by_path = |path| {
        schema
            .fields
            .iter()
            .find(|field| field.pointer == path)
            .unwrap()
    };
    let row = |path| form(by_path(path), Position::TopLevel);
    assert_eq!(row("/unknown"), Form::Scalar(Scalar::Text));
    assert_eq!(
        by_path("/unknown").annotations.get("x-ck-future"),
        Some(&json!(true))
    );
    assert_eq!(row("/bad_path"), Form::Scalar(Scalar::Switch));
    assert_eq!(row("/unknown_path"), Form::Scalar(Scalar::Text));
    assert_eq!(row("/untyped_path"), Form::Scalar(Scalar::Text));
    assert_eq!(row("/file"), Form::Scalar(Scalar::Path(PathKind::File)));
    assert!(matches!(
        row("/bad_table"),
        Form::Map(Map { table: None, .. })
    ));
    assert_eq!(row("/not_a_table"), Form::Group);
    assert!(!ordered(by_path("/bad_order")));
    assert!(!ordered(by_path("/not_ordered")));
    // A schedule is a kind of text; on another type, or a kind this app
    // doesn't know, the setting keeps the control its type gives.
    assert_eq!(row("/schedule"), Form::Scalar(Scalar::Schedule));
    assert_eq!(row("/bad_schedule"), Form::Scalar(Scalar::Number));
    assert_eq!(row("/unknown_kind"), Form::Scalar(Scalar::Text));
}
