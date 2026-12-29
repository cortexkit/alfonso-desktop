//! Pictures of the settings that name a model in another way than a model
//! setting or a map of one value per model does: Voice and Media's call
//! model, which lists its own models; AI Model Routing's model overrides,
//! whose entry is filled in on the Add sheet once its model is chosen; and
//! the models a provider may serve, stored by their ids alone.
//!
//! Both modules' schemas are the pinned ones, as they were served. Neither
//! marks these settings, so they are known by their paths. Routing's lists,
//! the names and the saved values are the scene's own.

use alfonso_core::panes::settings::editing::join;
use alfonso_core::panes::settings::models::{Offer, Settled};
use alfonso_core::wire::head_model::Billing;
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::model_names::{self, ModelName};
use alfonso_core::wire::settings::EditAction;

use super::super::models::{self, Target};
use super::*;

const VOICE: &str = "colliculus";
pub(crate) const CALL_MODEL: &str = "/call_model";
pub(in crate::panes::settings) const ROUTING: &str = "striatum";
pub(crate) const OVERRIDES: &str = "/models";
/// A consumer's own order of models, and its pick for one project.
pub(crate) const LADDER: &str = "/consumers/example.review/ladder";
pub(crate) const PROJECTS: &str = "/consumers/example.review/projects";
/// The provider whose own list of models the scenes open.
const PROVIDER: &str = "openrouter";
/// A provider Routing lists no model of.
const UNLISTED: &str = "example-lab";

/// The model the pictures pick.
const SONNET: (&str, &str) = ("anthropic", "claude-sonnet-5-5");

pub(crate) const MODEL_KINDS_SCENES: &[crate::Scene] = &[
    ("settings-models-call", |s| {
        call_page(s);
        open(s, VOICE, CALL_MODEL, Target::Field);
        models::scene_filters(s, false, None, Some(("openai", "gpt-live-1.2")));
    }),
    ("settings-models-call-page", call_page),
    ("settings-models-voice-page", voice_page),
    ("settings-models-voice", |s| {
        voice_page(s);
        open(s, VOICE, "/voice_message_model", Target::Field);
    }),
    ("settings-models-speech-page", |s| {
        open_story_module(s, VOICE, "Voice and Media");
        let schema = decoded(
            VOICE,
            &json!({
                "type": "object", "properties": {
                    "local_speech_model": {
                        "title": "Speech model on this computer", "type": "string",
                        "default": "qwen", "oneOf": [
                            {"const":"qwen", "title":"Qwen3-ASR"},
                            {"const":"parakeet", "title":"Parakeet"}
                        ]
                    }
                }
            }),
        );
        sample::install(s, sample::with_defaults(schema));
    }),
    ("settings-models-overrides", |s| {
        overrides_page(s);
        choose_override(s);
    }),
    ("settings-models-overrides-page", overrides_page),
    ("settings-models-overrides-sheet", |s| {
        overrides_page(s);
        choose_override(s);
        models::scene_continue(s);
    }),
    ("settings-models-provider", |s| {
        provider_page(s, PROVIDER);
        open(s, ROUTING, &models_of(PROVIDER), Target::Append);
        models::scene_answers(s, answers(), None);
        let pick = (PROVIDER, "example/family/reader-large:free");
        models::scene_filters(s, true, None, Some(pick));
    }),
    ("settings-models-provider-page", |s| {
        provider_page(s, PROVIDER);
    }),
    ("settings-models-provider-none", |s| {
        provider_page(s, UNLISTED);
        open(s, ROUTING, &models_of(UNLISTED), Target::Append);
        models::scene_answers(s, answers(), None);
    }),
    ("settings-models-order-page", |s| routing(s, LADDER)),
    ("settings-models-order", |s| {
        routing(s, LADDER);
        open(s, ROUTING, LADDER, Target::Append);
        models::scene_task(s, task_models(), SONNET);
    }),
    ("settings-models-projects-page", |s| routing(s, PROJECTS)),
    ("settings-models-review", review),
];

/// The list of models of `provider` in Routing's settings.
pub(crate) fn models_of(provider: &str) -> String {
    format!("{}/models", join("/providers", provider))
}

fn open(s: &mut App, module: &str, path: &str, target: Target) {
    let key = DraftKey::new(module, Level::User);
    models::scene_open(s, &key, path, target, "");
}

fn choose_override(s: &mut App) {
    open(s, ROUTING, OVERRIDES, Target::Entry);
    models::scene_answers(s, answers(), Some(SONNET));
}

/// Voice and Media's schema as its build serves it, with its call model
/// changed by `change`.
pub(crate) fn voice_schema(change: impl FnOnce(&mut Value)) -> Schema {
    let mut raw: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/colliculus-provider-caps-ded3341/settings-schema.json"
    ))
    .expect("the pinned schema");
    change(&mut raw["properties"]["call_model"]);
    decoded(VOICE, &raw)
}

/// AI Model Routing's schema as Subconscious served it.
pub(crate) fn routing_schema() -> Schema {
    let raw: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/route-settings-schema-v1.2/served.json"
    ))
    .expect("the pinned schema");
    decoded(ROUTING, &raw)
}

fn decoded(module: &str, raw: &Value) -> Schema {
    // A page keeps its rows while the schema's digest stays, so a changed
    // schema needs another one, as a module's own digest changes with it.
    let digest = raw.to_string();
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": module, "schema_digest": digest, "schema": raw
        }))
        .expect("a schema"),
    )
    .expect("the module's schema")
}

/// Voice and Media currently offers only the two OpenAI models.
pub(crate) fn voice_engines() -> ModuleNames {
    let list = serde_json::from_value(json!({
        "op": "catalog.list", "generation": 1,
        "modules": [{"module_id": VOICE, "display_name": "Voice and Media",
            "roles": [], "control_ops": [],
            "role_declarations": {"media-provider/v1": {"engines": [
                {"kind": "realtime", "provider": "openai-platform", "model": "gpt-live-1.2", "local": false},
                {"kind": "realtime", "provider": "openai", "model": "gpt-realtime-2.1", "local": false}
            ]}}}]
    }))
    .expect("a catalog");
    ModuleNames::from_catalog(&list)
}

/// Voice and Media's own page, with its call model as the module ships it.
fn call_page(s: &mut App) {
    open_story_module(s, VOICE, "Voice and Media");
    sample::install(s, sample::with_defaults(voice_schema(|_| {})));
    s.data.apply_module_names(voice_engines());
}

fn voice_page(s: &mut App) {
    open_story_module(s, VOICE, "Voice and Media");
    let raw = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/voice-message-model-v1/settings-schema.json"
    ))
    .unwrap();
    sample::install(s, sample::with_defaults(decoded(VOICE, &raw)));
    let declaration: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/voice-message-model-v1/declaration-automatic.json"
    ))
    .unwrap();
    let catalog = serde_json::from_value(json!({
        "op":"catalog.list", "generation":1,
        "modules":[{"module_id":VOICE,"display_name":"Voice and Media","roles":[],"control_ops":[],"role_declarations":declaration}]
    })).unwrap();
    s.data
        .apply_module_names(ModuleNames::from_catalog(&catalog));
}

/// The page of model overrides: one for a model, one for a thinking level
/// of a model.
fn overrides_page(s: &mut App) {
    routing(s, OVERRIDES);
}

fn provider_page(s: &mut App, provider: &str) {
    routing(s, &models_of(provider));
}

fn routing(s: &mut App, path: &str) {
    open_story_module(s, ROUTING, "AI Model Routing");
    s.windows.scene_mut().panes.settings.page = Page::Values(ROUTING.into(), path.into());
    let (schema, mut show) = sample::with_defaults(routing_schema());
    let mut saved = |pointer: &str, value: Value| {
        set(&mut show, pointer, value.clone());
        // The daemon names a source for each saved value inside an entry,
        // which a review holds its rows to.
        show.sources.remove(pointer);
        for (entry, fields) in value.as_object().into_iter().flatten() {
            for field in fields.as_object().into_iter().flatten() {
                let at = join(&join(pointer, entry), field.0);
                show.sources.insert(at, "user".into());
            }
        }
    };
    saved(
        OVERRIDES,
        json!({
            "openai/gpt-5.6": {"pin_only": true},
            "anthropic/claude-opus-5-5/high": {"elo": 1400}
        }),
    );
    saved(
        "/providers",
        json!({
            PROVIDER: {"models": ["example/family/reader-small", "kept-by-hand"]},
            UNLISTED: {"models": []}
        }),
    );
    set(
        &mut show,
        "/consumers",
        json!({"example.review": {
            "ladder": ["openai/gpt-5.6", "anthropic/claude-opus-5-5:high"],
            "projects": {"sample-project": {"pin": "openai/gpt-5.6"}}
        }}),
    );
    sample::install(s, (schema, show));
    for (_, provider, model, _, name) in LISTED {
        s.data.model_names.insert(
            model_names::id(model, Some(provider)),
            name.map(|name| ModelName {
                name: name.into(),
                provider: None,
                variant: None,
            }),
        );
    }
}

/// What Routing lists in the pictures: the runner listing it, the exact
/// provider and model, whether it is charged by the token, and its name.
const LISTED: &[(usize, &str, &str, bool, Option<&str>)] = &[
    (
        0,
        "anthropic",
        "claude-opus-5-5",
        false,
        Some("Claude Opus 5.5"),
    ),
    (
        0,
        "anthropic",
        "claude-sonnet-5-5",
        false,
        Some("Claude Sonnet 5.5"),
    ),
    (0, "openai", "gpt-5.6", false, Some("GPT-5.6")),
    (0, "openai", "gpt-5.6-luna", false, Some("GPT-5.6 Luna")),
    (
        1,
        "google",
        "gemini-4-carbon",
        false,
        Some("Gemini 4 Carbon"),
    ),
    (
        1,
        PROVIDER,
        "example/family/reader-large:free",
        true,
        Some("Reader Large (free)"),
    ),
    (
        1,
        PROVIDER,
        "example/family/reader-small",
        true,
        Some("Reader Small"),
    ),
    (1, PROVIDER, "example/writer-1", true, None),
];

/// A task offers a default, an explicit choice of no reasoning, and high
/// effort. A second model has no default.
pub(crate) fn task_models() -> alfonso_core::wire::ladder_choices::Choices {
    let rows = json!({"result":{"models":[
        {"provider":"openai","model":"org/luna:free","billing":"subscription","choices":[
            {"variant":"low","value":"openai/org/luna:free:low"}
        ]},
        {"provider":"anthropic","model":"claude-sonnet-5-5","billing":"subscription","choices":[
            {"value":"anthropic/claude-sonnet-5-5"},
            {"variant":"none","value":"anthropic/claude-sonnet-5-5:none"},
            {"variant":"high","value":"anthropic/claude-sonnet-5-5:high"}
        ]}
    ]}});
    alfonso_core::wire::ladder_choices::Query::accept(
        ROUTING,
        ROUTING,
        &serde_json::to_vec(&rows).unwrap(),
    )
    .unwrap()
}

/// Routing's answers for its two runners.
pub(crate) fn answers() -> [Settled; 2] {
    [0, 1].map(|runner| {
        Settled::Listed(
            LISTED
                .iter()
                .filter(|(by, ..)| *by == runner)
                .map(|(_, provider, model, paid, _)| Offer {
                    provider: (*provider).into(),
                    model: (*model).into(),
                    billing: if *paid {
                        Billing::PayPerToken
                    } else {
                        Billing::Subscription
                    },
                    title: None,
                })
                .collect(),
        )
    })
}

/// The review of a new override and of a provider's changed list of models,
/// each model by its name with its id.
fn review(s: &mut App) {
    overrides_page(s);
    let key = DraftKey::new(ROUTING, Level::User);
    let entry = join(OVERRIDES, "anthropic/claude-sonnet-5-5");
    let list = models_of(PROVIDER);
    let (before, after) = (
        json!(["example/family/reader-small", "kept-by-hand"]),
        json!(["example/family/reader-large:free", "kept-by-hand"]),
    );
    let context = 200_000;
    if let Some(mut forms) = s.data.settings.draft_forms(&key) {
        forms.stage(
            &entry,
            EditAction::Set(json!({"context_window_tokens": context})),
        );
        forms.stage(&list, EditAction::Set(after.clone()));
    }
    let field = format!("{entry}/context_window_tokens");
    let mut added = sample::row(
        ROUTING,
        &field,
        (Value::Null, "user"),
        (json!(context), "user"),
    );
    // Nothing set the field before.
    added["old_source"] = Value::Null;
    let changed = sample::row(ROUTING, &list, (before, "user"), (after, "user"));
    let plan = sample::everywhere_plan(ROUTING, json!([added, changed]));
    sample::show_review(s, &key, plan, None);
}
