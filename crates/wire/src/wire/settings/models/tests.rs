//! The table of known settings and the marks a module serves, over the
//! recorded schemas of the two modules the table names.

use serde_json::{Value, json};

use super::*;
use crate::wire::settings::{Schema, decode_schema};

const VOICE: &str = "colliculus";
const ROUTING: &str = "striatum";

fn decoded(module: &str, schema: &Value) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": module, "schema_digest": "models", "schema": schema
        }))
        .unwrap(),
    )
    .unwrap()
}

/// AI Model Routing's schema as Subconscious served it.
fn routing() -> Value {
    serde_json::from_slice(include_bytes!(
        "../../../../../../fixtures/route-settings-schema-v1.2/served.json"
    ))
    .unwrap()
}

/// Voice and Media's schema from its build.
fn voice() -> Value {
    serde_json::from_slice(include_bytes!(
        "../../../../../../fixtures/voice-message-model-v1/settings-schema.json"
    ))
    .unwrap()
}

/// What stands at `path`, a `*` in it standing for an entry's or an item's
/// shared declaration.
fn at<'a>(schema: &'a Schema, path: &str) -> &'a Field {
    let mut names = path.split('/').skip(1);
    let first = format!("/{}", names.next().unwrap());
    let mut field = schema
        .fields
        .iter()
        .find(|f| f.pointer == first)
        .unwrap_or_else(|| panic!("missing {path} in the settings schema"));
    for name in names {
        field = if name == "*" {
            let shared = field.items.as_deref();
            shared
                .or(field.additional_properties.as_deref())
                .or(field.pattern_properties.values().next())
                .unwrap_or_else(|| panic!("{path} has entries"))
        } else {
            let pointer = format!("{}/{name}", field.pointer);
            field
                .children
                .iter()
                .find(|child| child.pointer == pointer)
                .unwrap_or_else(|| panic!("{path} is in the schema"))
        };
    }
    field
}

/// Every path of the table is one the module's own schema has, in the shape
/// the table says, with no mark needed. A path the module renames shows here
/// once its schema is recorded again.
#[test]
fn every_known_path_stands_in_its_modules_schema() {
    // The schema in voice() has call_model but predates the model picker
    // for voice messages. This check needs both settings.
    let voice = decoded(
        VOICE,
        &serde_json::from_slice(include_bytes!(
            "../../../../../../fixtures/voice-message-model-v1/settings-schema.json"
        ))
        .unwrap(),
    );
    let routing = decoded(ROUTING, &routing());
    for (module, path, models) in KNOWN {
        let schema = match *module {
            VOICE => &voice,
            ROUTING => &routing,
            other => panic!("record {other}'s schema for this test"),
        };
        assert_eq!(at(schema, path).models(), Some(*models), "{module} {path}");
    }
}

/// The marks AI Model Routing serves say no more and no less than the table:
/// with them, without them, and with them alone in a module the table
/// doesn't name, a setting comes out the same.
#[test]
fn a_served_mark_and_the_table_say_the_same() {
    let plain = routing();
    let mut marked = plain.clone();
    let consumers = &mut marked["properties"]["consumers"]["patternProperties"];
    for consumer in consumers.as_object_mut().unwrap().values_mut() {
        consumer["properties"]["pin"]["properties"]["model"]["x-ck-kind"] = json!("model_ref");
    }
    marked["properties"]["concurrency"]["properties"]["models"]["x-ck-key-kind"] =
        json!("model_ref");
    let known = decoded(ROUTING, &plain);
    let both = decoded(ROUTING, &marked);
    let marks = decoded("demo", &marked);
    let nothing = decoded("demo", &plain);
    for path in ["/consumers/*/pin/model", "/concurrency/models"] {
        let models = at(&known, path).models();
        assert!(models.is_some(), "{path}");
        assert_eq!(at(&both, path).models(), models, "{path}");
        assert_eq!(at(&marks, path).models(), models, "{path}");
        assert_eq!(at(&nothing, path).models(), None, "{path}");
    }

    let plain = voice();
    let mut marked = plain.clone();
    marked["properties"]["call_model"]["x-ck-kind"] = json!("model_ref");
    for (module, schema) in [(VOICE, &plain), (VOICE, &marked), ("demo", &marked)] {
        let schema = decoded(module, schema);
        assert_eq!(
            at(&schema, "/call_model").models(),
            Some(Models::Listed),
            "{module}"
        );
    }
    assert_eq!(at(&decoded("demo", &plain), "/call_model").models(), None);
}

/// A mark the table says more about keeps what the table says: the ladder
/// takes a thinking level, whether or not its items are marked one day.
#[test]
fn a_mark_takes_nothing_from_what_the_table_knows() {
    let mut marked = routing();
    let consumers = &mut marked["properties"]["consumers"]["patternProperties"];
    for consumer in consumers.as_object_mut().unwrap().values_mut() {
        consumer["properties"]["ladder"]["items"]["x-ck-kind"] = json!("model_ref");
    }
    marked["properties"]["models"]["x-ck-key-kind"] = json!("model_ref");
    let schema = decoded(ROUTING, &marked);
    let ladder = at(&schema, "/consumers/*/ladder/*");
    assert_eq!(ladder.models(), Some(Models::Any { levels: true }));
    let overrides = at(&schema, "/models");
    assert_eq!(overrides.models(), Some(Models::Keys { levels: true }));
}

/// A known path with another shape than the table expects, an unknown mark,
/// and a mark on a shape it can't stand for leave the setting as it is.
#[test]
fn another_shape_or_an_unknown_mark_says_nothing() {
    for call in [
        json!({"type": "string"}),
        json!({"type": "string", "enum": ["openai/a"]}),
        json!({"type": "integer", "oneOf": [{"const": 1}]}),
        json!({"type": "object", "properties": {"openai": {"type": "string"}}}),
    ] {
        let schema = decoded(VOICE, &json!({"properties": {"call_model": call.clone()}}));
        assert_eq!(schema.fields[0].models(), None, "{call}");
    }
    let routing = decoded(
        ROUTING,
        &json!({"properties": {
            "models": {"type": "array", "items": {"type": "string"}},
            "providers": {"type": "object", "properties": {"models": {"type": "string"}}},
        }}),
    );
    assert_eq!(routing.fields[0].models(), None);
    let demo = decoded(
        "demo",
        &json!({"properties": {
            "a": {"type": "string", "x-ck-kind": "provider_model"},
            "b": {"type": "string", "x-ck-kind": "model_choice", "oneOf": [{"const": "a/b"}]},
            "c": {"type": "boolean", "x-ck-kind": "model_ref"},
            "d": {"type": "string", "x-ck-key-kind": "model_ref"},
            "e": {"type": "object", "x-ck-key-kind": "model_family",
                "additionalProperties": {"type": "string"}},
            "f": {"type": "object", "x-ck-key-kind": 3,
                "additionalProperties": {"type": "string"}},
        }}),
    );
    assert_eq!(demo.fields.len(), 6);
    for field in &demo.fields {
        assert_eq!(field.models(), None, "{}", field.pointer);
    }
}
