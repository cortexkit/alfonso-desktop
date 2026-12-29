//! Disconnected starting states for pictures of the two Alfonso dialogs.

use alfonso_core::wire::{details, head_model, stop_all};
use rune::Tx;
use serde_json::{Value, json};

use super::{Dialog, model, stop_everything};
use crate::state::App;

pub(super) const CHOICES: &str =
    include_str!("../../fixtures/route-head-choices-v1/with-tiers.json");
pub(super) const REFUSAL: &str =
    include_str!("../../fixtures/runner-head-set-model-v1/refused-unsupported-model.json");
const DETAILS: &str =
    include_str!("../../fixtures/runner-head-set-model-v1/details-runner-head.json");
const STOP: &str = include_str!("../../fixtures/phone-reader-stop-all-v1/03-partial.json");
const PAY_PER_TOKEN: &str =
    include_str!("../../fixtures/route-head-choices-v1/pin-only-pay-per-token.json");

/// Models paid for by the token, as API keys on OpenRouter, Fireworks and
/// Cloudflare's Workers AI offer them, for pictures of the lists that fold
/// them under their own heading.
pub(crate) const PAID_MODELS: &[(&str, &str)] = &[
    ("fireworks", "accounts/fireworks/models/deepseek-v3"),
    ("fireworks", "accounts/fireworks/models/kimi-k2-instruct"),
    ("openrouter", "moonshotai/kimi-k2"),
    ("openrouter", "qwen/qwen3-coder"),
    ("openrouter", "z-ai/glm-4.6"),
    ("workers-ai", "@cf/meta/llama-3.1-8b-instruct"),
];

/// Routing's pinned pay-per-token model, as each of [`PAID_MODELS`]: a
/// model of a reply's list, with routing's billing mark.
pub(crate) fn paid_models() -> Vec<Value> {
    let sample = value(PAY_PER_TOKEN)["reply"]["result"]["models"][0].clone();
    PAID_MODELS
        .iter()
        .map(|(provider, model)| {
            let mut one = sample.clone();
            one["provider"] = json!(provider);
            one["model"] = json!(model);
            one
        })
        .collect()
}

pub(super) fn value(sample: &str) -> Value {
    serde_json::from_str(sample).expect("the pinned sample reads")
}

/// Models for pictures of how a model's provider and billing are shown:
/// OpenAI and OpenAI Platform share GPT-6 Luna's id, one on the account's
/// plan and one billed by the token, and Anthropic Platform bills Claude
/// Opus 5.5 by the token. Each is a provider, a model and routing's billing
/// mark.
pub(crate) const LABELLED_MODELS: &[(&str, &str, &str)] = &[
    ("anthropic", "claude-sonnet-4-5", "subscription"),
    ("anthropic-platform", "claude-opus-5-5", "per_token"),
    ("openai", "gpt-6-luna", "subscription"),
    ("openai-platform", "gpt-6-luna", "per_token"),
];

/// Routing's reply listing `models` (a provider, a model and a billing mark
/// each), in the live shape wrapped in `result`, each model shaped as
/// routing's pinned pay-per-token model.
pub(crate) fn billed_choices(models: &[(&str, &str, &str)]) -> head_model::Choices {
    let sample = value(PAY_PER_TOKEN)["reply"]["result"]["models"][0].clone();
    let models: Vec<Value> = models
        .iter()
        .map(|(provider, model, billing)| {
            let mut one = sample.clone();
            one["provider"] = json!(provider);
            one["model"] = json!(model);
            one["billing"] = json!(billing);
            one["pin_only"] = json!(*billing == "per_token");
            one
        })
        .collect();
    let body = json!({"result": {"catalog_version": "41", "runner_module": "thalamus-harness",
        "models": models}});
    head_model::choices(body.to_string().as_bytes()).expect("the labelled models read")
}

/// The sample runner holds a selection from the recorded list. Its session
/// name identifies only this disconnected sample; no call uses it here.
pub(super) fn agent(s: &mut App, hosted: bool) -> String {
    let id = s
        .model
        .agent(&s.windows.scene().focus)
        .unwrap_or(&s.model.agents[0])
        .id
        .clone();
    let mut reply = value(DETAILS)["reply"].clone();
    reply["runnerHeadModel"] = json!({"provider": "openai", "model": "pinned",
        "variant": "medium", "service_tier": "fast"});
    let wrapped = json!({"result": reply});
    let (mut read, _) =
        details::details(wrapped.to_string().as_bytes()).expect("the pinned details read");
    if !hosted {
        read.head = None;
    }
    s.data.details.by_agent.insert(id.clone(), read);
    let row = json!({"agentId": id,
        "residence": {"harness": "opencode2", "state": "active", "session": "head-session"},
        "activity": "busy"
    });
    s.data.residences.rows.insert(
        id.clone(),
        serde_json::from_value(row).expect("sample residence"),
    );
    id
}

pub(crate) enum Model {
    Rest,
    Search,
    Picked,
    Refused,
    Long,
    /// Models paid for by the token listed after the plan's, hidden by the
    /// switch.
    Paid,
    /// The same, with the switch turned on.
    PaidOpen,
    /// The same, with a paid model in use, which turns the switch on itself.
    PaidInUse,
    /// No model, because the vault keeps two groups of keys from routing.
    KeysWithheld,
}

/// The sample states: every provider, a search, the search with the
/// pay-per-token switch on, one provider's models charged by the token, and a
/// search that finds only those the switch hides.
#[derive(Clone, Copy)]
pub(crate) enum Sample {
    All,
    Search,
    Paid,
    Router,
    Only,
}

/// The sample list, by provider, with the catalog's names. OpenAI offers the
/// Fast speed; every model the three efforts.
const SAMPLE: &[(&str, &str, &str, &str)] = &[
    ("openai", "subscription", "gpt-5.5", "GPT-5.5"),
    ("openai", "subscription", "gpt-5.4", "GPT-5.4"),
    ("openai", "subscription", "gpt-5.4-mini", "GPT-5.4 mini"),
    (
        "anthropic",
        "subscription",
        "claude-opus-5-5",
        "Claude Opus 5.5",
    ),
    (
        "anthropic",
        "subscription",
        "claude-sonnet-5-5",
        "Claude Sonnet 5.5",
    ),
    (
        "google",
        "subscription",
        "antigravity-claude-opus-5-5",
        "Claude Opus 5.5",
    ),
    (
        "google",
        "subscription",
        "antigravity-claude-sonnet-5-5",
        "Claude Sonnet 5.5",
    ),
    (
        "google",
        "subscription",
        "antigravity-gemini-4-carbon",
        "Gemini 4 Carbon",
    ),
    (
        "google",
        "subscription",
        "antigravity-gemini-4-hydrogen",
        "Gemini 4 Hydrogen",
    ),
    (
        "google",
        "subscription",
        "antigravity-gemini-4-neon",
        "Gemini 4 Neon",
    ),
    (
        "openrouter",
        "per_token",
        "google/gemini-3.1-pro-preview",
        "Gemini 3.1 Pro Preview",
    ),
    (
        "openrouter",
        "per_token",
        "google/gemini-3.5-flash-lite",
        "Gemini 3.5 Flash Lite",
    ),
    (
        "openrouter",
        "per_token",
        "google/gemini-4-argon",
        "Gemini 4 Argon",
    ),
    (
        "openrouter",
        "per_token",
        "google/gemini-4-carbon",
        "Gemini 4 Carbon",
    ),
    (
        "openrouter",
        "per_token",
        "google/gemini-4-hydrogen",
        "Gemini 4 Hydrogen",
    ),
    (
        "openrouter",
        "per_token",
        "google/gemini-4-neon",
        "Gemini 4 Neon",
    ),
    (
        "openrouter",
        "per_token",
        "anthropic/claude-opus-5-5",
        "Claude Opus 5.5",
    ),
];

/// Routing's reply listing [`SAMPLE`], as the module sends it.
pub(crate) fn sample_reply() -> Value {
    let models: Vec<Value> = SAMPLE
        .iter()
        .map(|(provider, billing, model, _)| {
            let tiers = if *provider == "openai" {
                json!(["standard", "fast"])
            } else {
                json!(["standard"])
            };
            json!({"provider": provider, "model": model, "billing": billing,
                "variants": ["low", "medium", "high"], "default_variant": "high",
                "service_tiers": tiers, "pin_only": false})
        })
        .collect();
    json!({"result": {"catalog_version": "41", "runner_module": "thalamus-harness",
        "models": models}})
}

/// [`sample_reply`] as the app reads it.
pub(crate) fn sample_choices() -> head_model::Choices {
    head_model::choices(sample_reply().to_string().as_bytes()).expect("the sample models read")
}

/// The catalog's names for [`SAMPLE`].
pub(crate) fn sample_names() -> alfonso_core::wire::model_names::Names {
    SAMPLE
        .iter()
        .map(|(provider, _, model, name)| {
            (
                alfonso_core::wire::model_names::id(model, Some(provider)),
                Some(alfonso_core::wire::model_names::ModelName {
                    name: (*name).into(),
                    provider: None,
                    variant: None,
                }),
            )
        })
        .collect()
}

/// The model picker over the sample, in the state `scene`, for the sample
/// Alfonso, on GPT-5.5 at High effort and Standard speed.
pub(crate) fn model_sample(s: &mut App, scene: Sample) {
    s.windows.scene_mut().gate.look_only();
    let id = agent(s, true);
    if let Some(agent) = s.model.agents.iter_mut().find(|a| a.id == id) {
        agent.name = "Clio".into();
    }
    if let Some((_, selection)) = s
        .data
        .details
        .by_agent
        .get_mut(&id)
        .and_then(|read| read.head.as_mut())
    {
        *selection = head_model::Selection {
            provider: "openai".into(),
            model: "gpt-5.5".into(),
            variant: Some("high".into()),
            service_tier: Some("standard".into()),
        };
    }
    *s.data.model_names = sample_names();
    let choices = head_model::choices(sample_reply().to_string().as_bytes())
        .expect("the sample choices read");
    s.data
        .agent_dialogs
        .known
        .remember("thalamus-harness", Some("opencode2"), choices);
    model::open(s, &id, &mut Tx::default());
    match scene {
        Sample::All => {}
        Sample::Search => model::scene_search(s, "goog"),
        Sample::Paid => {
            model::scene_search(s, "goog");
            model::scene_filters(s, true, None);
        }
        Sample::Router => model::scene_filters(s, true, Some("openrouter")),
        Sample::Only => model::scene_search(s, "openrouter"),
    }
}

pub(crate) fn model(s: &mut App, scene: Model) {
    s.windows.scene_mut().gate.look_only();
    let id = agent(s, true);
    let paid = matches!(scene, Model::Paid | Model::PaidOpen | Model::PaidInUse);
    let mut reply = value(CHOICES)["reply"].clone();
    if paid {
        let models = reply["result"]["models"]
            .as_array_mut()
            .expect("the pinned list");
        models.extend(paid_models());
    }
    if matches!(scene, Model::PaidInUse)
        && let Some((_, selection)) = s
            .data
            .details
            .by_agent
            .get_mut(&id)
            .and_then(|read| read.head.as_mut())
    {
        selection.provider = "openrouter".into();
        selection.model = "qwen/qwen3-coder".into();
        // The pinned pay-per-token sample offers only the Standard service
        // tier, so a head on this model can only be running at Standard.
        selection.service_tier = Some("standard".into());
    }
    let mut choices =
        head_model::choices(reply.to_string().as_bytes()).expect("the pinned choices read");
    let long = "ExtraordinarilyLongAlfonsoNameWithNoSpacesAndManyDistinctWords".repeat(2);
    if matches!(scene, Model::Long) {
        if let Some(agent) = s.model.agents.iter_mut().find(|a| a.id == id) {
            agent.name = long.clone();
        }
        choices.models[0].provider =
            "verylongprovideridentifierthatcannotfitinitsownright".repeat(2);
        choices.models[0].model =
            "long-model-name-no-space-should-not-hide-the-payment-words".repeat(3);
    }
    if matches!(scene, Model::KeysWithheld) {
        choices.models.clear();
        choices.empty_reason = Some(head_model::EmptyReason::KeysWithheld(vec![
            "llm-gateway".into(),
            "media-provider".into(),
        ]));
        crate::source::vault_access::sample(&mut s.data);
    }
    s.data
        .agent_dialogs
        .known
        .remember("thalamus-harness", Some("opencode2"), choices);
    model::open(s, &id, &mut Tx::default());
    if matches!(scene, Model::Search) {
        model::scene_search(s, "OpenAI HEAD");
    }
    if let Some(Dialog::Model(opened)) = &mut *s.windows.scene_mut().dialog {
        if matches!(scene, Model::PaidOpen) {
            opened.panel.picker.show_paid(true);
        }
        if matches!(scene, Model::Picked | Model::Refused | Model::Long) {
            opened.panel.picker.pick(0);
        }
        if matches!(scene, Model::Refused | Model::Long) {
            let mut reply = value(REFUSAL)["reply"].clone();
            if matches!(scene, Model::Long) {
                reply["message"] = serde_json::Value::String(long);
            }
            let refusal = serde_json::from_value(reply).expect("the recorded model refusal reads");
            opened.panel.picker.finish(Err(head_model::refused(
                &subc_client_rs::CallError::Module(refusal),
            )));
        }
    }
}

pub(crate) enum Stop {
    Rest,
    Holding,
    Ended,
    Failed,
}

pub(crate) fn stop(s: &mut App, scene: Stop) {
    s.windows.scene_mut().gate.look_only();
    let id = agent(s, true);
    let key = s.data.chat_of(&id).expect("the sample chat");
    let mut page = crate::chat::scenes::running_page();
    page["sender"]["stopAll"] = json!(true);
    crate::chat::scenes::hold_page(s, &key, &page);
    stop_everything::open(s, super::one_holder::By::Itself(s.windows.first_id()), &id);
    let Some(Dialog::StopEverything(opened)) = &mut *s.windows.scene_mut().dialog else {
        return;
    };
    match scene {
        Stop::Rest => {}
        Stop::Holding => opened.preview = Some(0.48),
        Stop::Ended | Stop::Failed => {
            opened.stop.press(&opened.key, None, None);
            let id = opened.stop.start(None).expect("a stop to send").id;
            let answer = if matches!(scene, Stop::Ended) {
                Ok(stop_all::reply(STOP.as_bytes()).expect("the pinned stop answer reads"))
            } else {
                Err(stop_all::StopAllFailed {
                    reason: "No answer came back.".into(),
                    maybe_sent: true,
                    unsupported: false,
                })
            };
            opened.stop.finish(&id, answer);
        }
    }
}
