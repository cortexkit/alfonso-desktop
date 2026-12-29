//! Which models a setting takes, by its module's marks or by its place. The
//! schemas are small ones written here, to show one shape each, but for
//! Voice and Media's and AI Model Routing's, which are pinned as the modules
//! gave them and used as they are.

use serde_json::{Value, json};

use super::super::super::forms::{self, Form, PathKind, Position, Scalar};
use super::*;
use crate::wire::settings::decode_schema;

fn schema(properties: Value) -> Schema {
    schema_of("demo", properties)
}

fn schema_of(module: &str, properties: Value) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": module, "schema_digest": "demo",
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap()
}

fn form_at(schema: &Schema, path: &str) -> Form<'static> {
    match forms::form(known_field(schema, path).unwrap(), Position::Row) {
        Form::Scalar(scalar) => Form::Scalar(scalar),
        Form::List(scalar) => Form::List(scalar),
        other => panic!("{path} is a {other:?}"),
    }
}

/// Every way a setting lists its own models, with the setting's schema: Voice
/// and Media's call model by its place alone, and any setting by its mark.
fn listing(branches: &Value) -> [(Schema, &'static str); 2] {
    let plain = json!({"type": "string", "title": "Call model", "oneOf": branches});
    let mut marked = plain.clone();
    marked["x-ck-kind"] = json!("model_ref");
    [
        (
            schema_of("colliculus", json!({"call_model": plain})),
            "/call_model",
        ),
        (schema(json!({"model": marked})), "/model"),
    ]
}

#[test]
fn voice_messages_keep_automatic_and_every_declared_model_in_schema_order() {
    let raw: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/voice-message-model-v1/settings-schema.json"
    )))
    .unwrap();
    let schema = schema_of(SPEECH_MODEL.0, raw["properties"].clone());
    let kind = Kind::at(&schema, SPEECH_MODEL.1).unwrap();
    let Kind::Closed(offers) = &kind else {
        panic!("expected a closed list")
    };
    let rows = raw["properties"]["voice_message_model"]["oneOf"]
        .as_array()
        .unwrap();
    assert_eq!(offers.len(), 10);
    assert_eq!(offers.len(), rows.len());
    for (offer, row) in offers.iter().zip(rows) {
        assert_eq!(kind.written(offer), row["const"]);
        assert_eq!(offer.title.as_deref(), row["title"].as_str());
        assert_eq!(availability_note(SPEECH_MODEL, offer, None), None);
        assert_eq!(
            availability_note(SPEECH_MODEL, offer, Some(&BTreeSet::new())).is_some(),
            row["const"] != "automatic"
        );
    }
}

/// A setting that lists its models gives exactly those, in its order and by
/// its titles, each stored byte for byte. Only the first slash separates.
#[test]
fn a_setting_that_lists_its_models_offers_exactly_those() {
    let branches = json!([
        {"const": "openai/gpt-live-1.2", "title": "OpenAI GPT-Live 1.2 (default)"},
        {"const": "google/org/live:1", "title": "Google Live"},
        {"const": "openai/untitled"}
    ]);
    for (schema, path) in listing(&branches) {
        assert_eq!(form_at(&schema, path), Form::Scalar(Scalar::Menu), "{path}");
        let kind = Kind::at(&schema, path);
        let Some(Kind::Closed(offers)) = &kind else {
            panic!("{path} is {kind:?}");
        };
        let shown: Vec<_> = offers
            .iter()
            .map(|offer| {
                let title = offer.title.as_deref();
                (offer.provider.as_str(), offer.model.as_str(), title)
            })
            .collect();
        assert_eq!(
            shown,
            [
                (
                    "openai",
                    "gpt-live-1.2",
                    Some("OpenAI GPT-Live 1.2 (default)")
                ),
                ("google", "org/live:1", Some("Google Live")),
                ("openai", "untitled", None),
            ],
            "{path}"
        );
        let kind = kind.as_ref().unwrap();
        let written: Vec<String> = offers.iter().map(|offer| kind.written(offer)).collect();
        assert_eq!(
            written,
            [
                "openai/gpt-live-1.2",
                "google/org/live:1",
                "openai/untitled"
            ],
            "{path}"
        );
    }
}

/// A value that isn't exactly `provider/model`, or stands there twice, keeps
/// the whole setting a menu: the picker would leave the value out.
#[test]
fn a_list_that_is_not_all_models_stays_a_menu() {
    let good = json!({"const": "openai/a", "title": "A"});
    for value in [
        "no-provider",
        "/model",
        "openai/",
        "openai/two words",
        "",
        "openai/a",
    ] {
        let branches = json!([good, {"const": value, "title": "B"}]);
        for (schema, path) in listing(&branches) {
            assert_eq!(Kind::at(&schema, path), None, "{path} {value:?}");
            let form = form_at(&schema, path);
            assert_eq!(form, Form::Scalar(Scalar::Menu), "{path} {value:?}");
        }
    }
}

/// Only that one place needs no mark. The same list anywhere else, beside an
/// unknown mark too, is a menu, and Voice and Media's setting is drawn as its
/// schema says where that lists nothing, or lists it as an `enum`.
#[test]
fn an_unmarked_list_of_models_is_a_menu_anywhere_else() {
    let list = json!({"type": "string", "oneOf": [{"const": "openai/a", "title": "A"}]});
    let mut unknown = list.clone();
    unknown["x-ck-kind"] = json!("model_family");
    let elsewhere = json!({"call_model": list, "other": list.clone(), "unknown": unknown});
    let demo = schema(elsewhere.clone());
    let voice = schema_of("colliculus", elsewhere);
    for (schema, path) in [
        (&demo, "/call_model"),
        (&demo, "/unknown"),
        (&voice, "/other"),
        (&voice, "/unknown"),
    ] {
        assert_eq!(Kind::at(schema, path), None, "{path}");
        let form = form_at(schema, path);
        assert_eq!(form, Form::Scalar(Scalar::Menu), "{path}");
    }
    assert!(matches!(
        Kind::at(&voice, "/call_model"),
        Some(Kind::Closed(_))
    ));
    for (setting, form) in [
        (json!({"type": "string"}), Scalar::Text),
        (
            json!({"type": "string", "enum": ["openai/a"]}),
            Scalar::Menu,
        ),
        (
            json!({"type": "integer", "oneOf": [{"const": 1}]}),
            Scalar::Menu,
        ),
    ] {
        let voice = schema_of("colliculus", json!({"call_model": setting.clone()}));
        assert_eq!(Kind::at(&voice, "/call_model"), None, "{setting}");
        assert_eq!(
            form_at(&voice, "/call_model"),
            Form::Scalar(form),
            "{setting}"
        );
    }
}

/// An open model setting is one still, also with an `enum` beside the mark,
/// whose values its own rules hold it to.
#[test]
fn an_open_model_setting_keeps_every_model() {
    let schema = schema(json!({
        "model": {"type": "string", "x-ck-kind": "model_ref"},
        "few": {"type": "string", "x-ck-kind": "model_ref", "enum": ["openai/a"]},
        "order": {"type": "array", "items": {"type": "string", "x-ck-kind": "model_ref"}},
    }));
    assert_eq!(Kind::at(&schema, "/model"), Some(Kind::Any));
    assert_eq!(Kind::at(&schema, "/few"), Some(Kind::Any));
    assert_eq!(form_at(&schema, "/few"), Form::Scalar(Scalar::Model));
    assert_eq!(Kind::of_items(&schema, "/order"), Some(Kind::Any));
    assert_eq!(Kind::at(&schema, "/order/2"), Some(Kind::Any));
    assert_eq!(Kind::at(&schema, "/order"), None, "the list is no model");
}

/// AI Model Routing's schema as Subconscious served it, with no mark added.
fn routing() -> Schema {
    let raw: Value =
        serde_json::from_slice(fixture_bytes!("route-settings-schema-v1.2/served.json")).unwrap();
    schema_of("striatum", raw["properties"].clone())
}

/// Each of routing's settings for a model comes out as what it stores: a
/// provider with its model, or the id alone, of one provider's models or of
/// every one's. The lists and texts beside them are none.
#[test]
fn routings_settings_for_models_are_known_by_their_paths() {
    let schema = routing();
    let of = |provider: &str| Some(Kind::Of(provider.into()));
    for (path, kind, form) in [
        ("/consumers/a.b/pin/model", Some(Kind::Any), Scalar::Model),
        (
            "/consumers/a.b/projects/p/pin",
            Some(Kind::Any),
            Scalar::Model,
        ),
        ("/consumers/a.b/ladder/3", Some(Kind::Any), Scalar::Model),
        (
            "/providers/openrouter/models/0",
            of("openrouter"),
            Scalar::Text,
        ),
        ("/providers/a~0b/models/0", of("a~b"), Scalar::Text),
        (
            "/providers/openrouter/accounts/floors/0/model",
            of("openrouter"),
            Scalar::Text,
        ),
        ("/accounts/floors/0/model", Some(Kind::Id), Scalar::Text),
        ("/consumers/a.b/pin/variant", None, Scalar::Text),
        ("/accounts/floors/0/pool", None, Scalar::Text),
        ("/models/openai~1a/only_for/0", None, Scalar::Text),
    ] {
        assert_eq!(Kind::at(&schema, path), kind, "{path}");
        assert_eq!(form_at(&schema, path), Form::Scalar(form), "{path}");
    }
    let items = |path: &str| Kind::of_items(&schema, path);
    assert_eq!(items("/providers/openrouter/models"), of("openrouter"));
    assert_eq!(items("/consumers/a.b/ladder"), Some(Kind::Any));
    assert_eq!(items("/providers/openrouter/not_for"), None);
}

/// Which of routing's settings also take a thinking level, which is typed:
/// those whose schema says so.
#[test]
fn only_what_takes_a_thinking_level_can_be_typed_too() {
    let schema = routing();
    let at = |path: &str| takes_level(known_field(&schema, path).unwrap());
    for (path, takes) in [
        ("/models", true),
        ("/consumers/a.b/ladder/0", true),
        ("/consumers/a.b/projects/p/pin", true),
        ("/consumers/a.b/pin/model", false),
        ("/concurrency/models", false),
        ("/providers/openrouter/models/0", false),
    ] {
        assert_eq!(at(path), takes, "{path}");
    }
}

/// The same paths in another module say nothing: a text stays a text.
#[test]
fn routings_paths_mean_nothing_in_another_module() {
    let raw: Value =
        serde_json::from_slice(fixture_bytes!("route-settings-schema-v1.2/served.json")).unwrap();
    let schema = schema(raw["properties"].clone());
    for path in ["/providers/openrouter/models/0", "/accounts/floors/0/model"] {
        assert_eq!(Kind::at(&schema, path), None, "{path}");
        assert_eq!(form_at(&schema, path), Form::Scalar(Scalar::Text), "{path}");
    }
}

/// What a setting stores: the id alone for one provider's model, byte for
/// byte, whatever stands in it, and never with the provider in front. The
/// name of what it stores is looked up with the provider all the same.
#[test]
fn a_providers_model_is_stored_as_its_id_alone() {
    let offer = |provider: &str, model: &str| Offer {
        provider: provider.into(),
        model: model.into(),
        billing: Billing::Unknown,
        title: None,
    };
    let of = Kind::Of("openrouter".into());
    for id in ["org/family/model:free", "openrouter/auto", "plain", "a:b"] {
        let offer = offer("openrouter", id);
        assert_eq!(of.written(&offer), id);
        assert_eq!(of.name_id(id), Some(offer.name_id()));
        let any = format!("openrouter/{id}");
        assert_eq!(Kind::Any.written(&offer), any);
        assert_eq!(Kind::Any.name_id(&any), Some(offer.name_id()));
    }
    assert_eq!(of.name_id(""), None);
    // Of an id that counts for every provider, no provider is known.
    let listed = offer("openrouter", "org/family/model:free");
    assert_eq!(Kind::Id.written(&listed), "org/family/model:free");
    assert_eq!(Kind::Id.name_id("org/family/model:free"), None);
    assert_eq!(Kind::Any.name_id("no-provider"), None);
}

/// Voice and Media's call model as its build serves it, with no mark: its
/// three models by their titles. Only there, and only once the module said
/// which models it can hold a call with, can we say one is unavailable.
#[test]
fn only_the_call_model_reports_availability_without_guessing_a_reason() {
    let raw: Value = serde_json::from_slice(fixture_bytes!(
        "colliculus-provider-caps-ded3341/settings-schema.json"
    ))
    .unwrap();
    let voice = schema_of("colliculus", raw["properties"].clone());
    let Some(Kind::Closed(offers)) = Kind::at(&voice, "/call_model") else {
        panic!("the call model lists its own models");
    };
    let titles: Vec<_> = offers.iter().filter_map(|o| o.title.as_deref()).collect();
    assert_eq!(
        titles,
        [
            "OpenAI GPT-Realtime 2.1",
            "Google Gemini Live 1",
            "OpenAI GPT-Live 1.2"
        ]
    );
    let now = BTreeSet::from(["openai/gpt-realtime-2.1".to_owned()]);
    let call = ("colliculus", "/call_model");
    let google = &offers[1];
    assert_eq!(availability_note(call, &offers[0], Some(&now)), None);
    assert_eq!(
        availability_note(call, google, Some(&now)).as_deref(),
        Some("Unavailable right now")
    );
    assert_eq!(
        availability_note(call, google, None),
        None,
        "it hasn't said"
    );
    for elsewhere in [("colliculus", "/other"), ("demo", "/call_model")] {
        assert_eq!(availability_note(elsewhere, google, Some(&now)), None);
    }
    assert_eq!(
        CALL_MODEL.0,
        crate::wire::Op::ColliculusResult.module(),
        "the module whose declaration says it"
    );
}

/// The marks change nothing about the settings beside them.
#[test]
fn a_path_setting_beside_them_is_still_a_path() {
    let schema = schema(json!({
        "folder": {"type": "string", "x-ck-kind": "path", "x-ck-path": "folder"}
    }));
    assert_eq!(
        form_at(&schema, "/folder"),
        Form::Scalar(Scalar::Path(PathKind::Folder))
    );
    assert_eq!(Kind::at(&schema, "/folder"), None);
}
