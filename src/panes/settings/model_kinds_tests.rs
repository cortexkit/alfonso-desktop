//! The three kinds of settings that open the model dialog beside a model
//! setting and a map of one value per model: one that lists its own models,
//! a map whose entry is an object, and one provider's model. So do the
//! settings that also take a thinking level. Each is worked
//! as a person works it, and the draft is read for what was written. The
//! settings are the scenes' pinned schemas, changed where a test says so.
//! Nothing here plans, applies or changes a live model.

use alfonso_core::panes::settings::editing::join;
use alfonso_core::wire::settings::EditAction;
use serde_json::{Value, json};

use super::edits::{action_at, enter, focus, sheet_open, type_over, value, wait_for};
use super::model_dialog::{
    answer_both, enabled, nothing_held, open, open_choice, picked, routing, says, sent_a_change,
    shows,
};
use super::*;
use crate::dialog::model::{PAID, PROVIDERS, SEARCH};
use crate::panes::settings::models;
use crate::panes::settings::scenes::model_kinds::{
    CALL_MODEL, LADDER, MODEL_KINDS_SCENES, OVERRIDES, PROJECTS, answers, models_of,
};

/// The scene `name` in a window, ready for the person's presses, with a
/// recorder for each request.
fn scene(name: &str) -> Runtime<App> {
    let mut rt = crate::screen_tests::window_of((1440., 900.));
    let draw = MODEL_KINDS_SCENES
        .iter()
        .find(|(named, _)| *named == format!("settings-models-{name}"))
        .expect("the scene is registered")
        .1;
    rt.update(move |s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(std::time::Instant::now());
        linked(s);
        draw(s);
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 6);
    rt
}

fn answer(rt: &mut Runtime<App>) {
    let [first, second] = answers();
    answer_both(rt, first, second);
    settle(rt, 3);
}

/// Everything drawn that isn't on its way out, as words.
fn words_drawn(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

/// The keys of the elements drawn that begin with `start`.
fn key_like(rt: &Runtime<App>, start: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .find(|key| key.starts_with(start))
}

fn change_button(rt: &Runtime<App>) -> String {
    key_like(rt, "settings-add-change-model-").expect("the sheet has a Change button")
}

#[test]
fn the_local_speech_model_uses_the_download_dialog_without_staging_a_draft() {
    let mut rt = scene("speech-page");
    let path = "/local_speech_model";
    let control = value(&rt, path);
    enter(&mut rt, &control);
    wait_for(&mut rt, |rt| {
        matches!(
            rt.state.windows.first().dialog.as_ref(),
            Some(crate::dialog::Dialog::SpeechModel(_))
        )
    });
    assert!(action_at(&rt, path).is_none());
    push(&mut rt, Key::Escape);
    wait_for(&mut rt, |rt| {
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(&control))
    });
    assert!(action_at(&rt, path).is_none());
}

// ---- A setting that lists its own models

#[test]
fn voice_privacy_edits_only_the_chosen_audio_setting() {
    let mut rt = scene("voice-page");
    assert!(
        says(&rt, "Voice messages and Fonso transcripts"),
        "{:?}",
        words_drawn(&rt)
    );
    assert!(says(&rt, "Live dictation"));
    assert!(says(&rt, "Spelling hints and other media"));
    for path in [
        "/privacy/transcribe/media",
        "/privacy/stream_transcribe/media",
    ] {
        let control = value(&rt, path);
        enter(&mut rt, &control);
        push(&mut rt, Key::Down);
        push(&mut rt, Key::Enter);
        assert_eq!(
            action_at(&rt, path),
            Some(EditAction::Set(json!("local_only"))),
            "{path}: {:?}",
            words_drawn(&rt)
        );
        assert!(action_at(&rt, "/privacy").is_none());
        assert!(action_at(&rt, "/privacy/transcribe/bias_remote").is_none());
        assert!(!sent_a_change(&rt));
    }
}

#[test]
fn voice_message_model_only_offers_setup_for_confirmed_needs() {
    use crate::source::settings_reads::take_speech_models;
    use alfonso_core::wire::{health::ModuleNames, speech_models, voice::engines};
    let path = "/voice_message_model";
    let mut rt = scene("voice-page");
    let attempts = |rt: &Runtime<App>| {
        calls(rt)
            .iter()
            .filter_map(|c| match c {
                Request::SpeechModels { attempt } => Some(*attempt),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    open_choice(&mut rt, path);
    assert!(attempts(&rt).is_empty());
    push(&mut rt, Key::Escape);
    let mut catalog = json!({"generation":2,"modules":[{
        "module_id":"colliculus", "control_ops":[], "display_name":"Voice and Media",
        "roles":[{"role":"management_surface", "operations":[{"name":"colliculus.engines", "kind":"query"}],
            "config_schema":{},"observability":[],"identity_scope":[]}]
    }]});
    let names = ModuleNames::from_catalog(&serde_json::from_value(catalog.clone()).unwrap());
    assert!(names.reads_engines());
    assert!(names.speech_models().is_none());
    rt.update(|s, _| s.data.apply_module_names(names));
    open_choice(&mut rt, path);
    wait_for(&mut rt, |rt| attempts(rt).len() == 1);
    let first = attempts(&rt)[0];
    push(&mut rt, Key::Escape);
    open_choice(&mut rt, path);
    wait_for(&mut rt, |rt| attempts(rt).len() == 2);
    let second = attempts(&rt)[1];
    assert_ne!(first, second);
    let list = engines::from_reply(include_bytes!(
        "../../../fixtures/engines-read-v1/mixed.json"
    ))
    .unwrap();
    let sample: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/models-catalog-speech-v1-pretag/nothing-installed.json"
    ))
    .unwrap();
    let available =
        speech_models::catalog(&serde_json::to_vec(&sample["response"]).unwrap()).unwrap();
    let ready = list.clone().with_local_models(&available);
    rt.update(|s, _| take_speech_models(&mut s.data, first, Some(ready.clone())));
    settle(&mut rt, 4);
    assert!(!shows(&rt, "Needs a key") && !shows(&rt, "Download…"));
    rt.update(|s, _| take_speech_models(&mut s.data, second, Some(list)));
    wait_for(&mut rt, |rt| says(rt, "Needs a key"));
    assert!(
        !says(&rt, "Download…"),
        "not installed alone does not establish a download"
    );
    assert!(says(&rt, "Add a key…"));
    assert!(says(&rt, "Now: Qwen3-ASR (on this computer)"));
    push(&mut rt, Key::Escape);
    open_choice(&mut rt, path);
    wait_for(&mut rt, |rt| attempts(rt).len() == 3);
    let refused = engines::from_reply(include_bytes!(
        "../../../fixtures/engines-read-v1/refused_plain_direct.json"
    ));
    assert!(refused.is_err());
    let response = refused.ok();
    // A refusal says nothing about availability. Only the separate list of
    // usable models can rule a model out when the detailed read fails.
    let check_refusal = |rt: &mut Runtime<App>, attempt, declared| {
        rt.update(|s, _| take_speech_models(&mut s.data, attempt, response.clone()));
        settle(rt, 4);
        assert!(says(rt, "Automatic"), "{:?}", words_drawn(rt));
        assert_eq!(
            says(rt, "Unavailable right now"),
            declared,
            "{:?}",
            words_drawn(rt)
        );
        for guessed in [
            "Add a key…",
            "Needs a key",
            "Download…",
            "Not installed",
            "Sign in again",
            "Now: Qwen3-ASR (on this computer)",
        ] {
            assert!(!says(rt, guessed), "a refused read still showed {guessed}");
        }
        assert!(nothing_held(rt) && !sent_a_change(rt));
    };
    let failed = attempts(&rt)[2];
    check_refusal(&mut rt, failed, false);
    push(&mut rt, Key::Escape);
    catalog["generation"] = json!(3);
    catalog["modules"][0]["role_declarations"] = serde_json::from_slice(include_bytes!(
        "../../../fixtures/voice-message-model-v1/declaration-automatic.json"
    ))
    .unwrap();
    let names = ModuleNames::from_catalog(&serde_json::from_value(catalog).unwrap());
    assert!(
        names
            .speech_models()
            .unwrap()
            .contains("local/qwen3-asr-1.7b")
    );
    rt.update(|s, _| s.data.apply_module_names(names));
    open_choice(&mut rt, path);
    wait_for(&mut rt, |rt| attempts(rt).len() == 4);
    let declared = attempts(&rt)[3];
    check_refusal(&mut rt, declared, true);
    push(&mut rt, Key::Escape);
    open_choice(&mut rt, path);
    wait_for(&mut rt, |rt| attempts(rt).len() == 5);
    let fresh = attempts(&rt)[4];
    rt.update(|s, _| take_speech_models(&mut s.data, fresh, Some(ready)));
    wait_for(&mut rt, |rt| says(rt, "Download…"));
    assert!(says(&rt, "On this computer · free"));
    assert!(!shows(&rt, "the recording stays here"));
    assert!(routing(&rt).is_empty());
    for label in ["Download…", "Add a key…"] {
        let key = rt
            .elements()
            .into_iter()
            .find(|e| {
                !e.exiting
                    && e.role == "button"
                    && e.label
                        .as_deref()
                        .is_some_and(|text| text.starts_with(label))
            })
            .expect("setup button");
        let width = rune::text::measure(label, &[], crate::ui::scale::ACTION_LABEL, None).0;
        assert!(
            key.rect[2] >= width + 2. * crate::ui::scale::ACTION_ROW_INSET + 2.,
            "{label} {:?}",
            key.rect
        );
    }
    if let Some(path) = std::env::var_os("ALFONSO_VOICE_PICKER_PICTURE") {
        let rgba = crate::screen_tests::gpu::Pictures::sized(1440, 900).capture(&mut rt);
        rune::render::write_png(std::path::Path::new(&path), 1440, 900, &rgba).unwrap();
    }
    let key = format!("settings-speech-setup-{fresh}-2");
    enter(&mut rt, &key);
    wait_for(&mut rt, |rt| {
        matches!(
            rt.state.windows.first().dialog.as_ref(),
            Some(crate::dialog::Dialog::SpeechModel(_))
        )
    });
    assert!(nothing_held(&rt));
    assert!(!sent_a_change(&rt));
}

#[test]
fn voice_message_model_stages_exact_choices_in_the_shared_picker() {
    let path = "/voice_message_model";
    let mut rt = scene("voice-page");
    assert!(says(&rt, "Voice message model"));
    assert!(!says(&rt, "Speech model on this computer"));
    for (query, expected) in [("qwen", "local/qwen3-asr-1.7b"), ("automatic", "automatic")] {
        open_choice(&mut rt, path);
        assert_eq!(
            models::offered(&rt.state, rt.state.windows.first_id())
                .unwrap()
                .len(),
            10
        );
        assert!(says(&rt, "Automatic"));
        assert!(says(&rt, "Unavailable right now"));
        assert!(!shows(&rt, "Needs a key"));
        assert!(routing(&rt).is_empty());
        push(&mut rt, Key::Text(query.into()));
        push(&mut rt, Key::Down);
        assert_eq!(picked(&rt).as_deref(), Some(expected));
        push(&mut rt, Key::Enter);
        assert!(!open(&rt));
        if expected != "automatic" {
            assert_eq!(action_at(&rt, path), Some(EditAction::Set(json!(expected))));
        } else {
            assert!(says(&rt, "Automatic"));
        }
        assert!(!sent_a_change(&rt));
    }
}

/// Voice and Media's call model opens the app's model dialog with exactly
/// its own models, by its titles and under their providers, and asks Routing
/// nothing. Nothing is said of what a model costs, and the one with no key
/// yet says so and can still be chosen. The value goes in as the module
/// wrote it, and the keyboard goes back to the control. The module's schema
/// doesn't say that it is a setting for a model. With the word that says so
/// (`x-ck-kind: model_ref`) it does the same.
#[test]
fn settings_a_call_model_is_chosen_from_its_own_list() {
    for marked in [false, true] {
        let mut rt = scene("call-page");
        rt.update(move |s, _| {
            let schema = scenes::model_kinds::voice_schema(|call| {
                if marked {
                    call["x-ck-kind"] = json!("model_ref");
                }
            });
            sample::install(s, sample::with_defaults(schema));
        });
        settle(&mut rt, 4);
        let control = value(&rt, CALL_MODEL);
        wait_for(&mut rt, |rt| says(rt, "OpenAI GPT-Realtime 2.1"));

        open_choice(&mut rt, CALL_MODEL);
        assert_eq!(
            models::offered(&rt.state, rt.state.windows.first_id()).unwrap(),
            [
                "openai/gpt-realtime-2.1",
                "google/gemini-live-1",
                "openai/gpt-live-1.2"
            ],
            "marked: {marked}"
        );
        assert!(says(&rt, "OpenAI GPT-Live 1.2"), "marked: {marked}");
        assert!(says(&rt, "Voice and Media \u{b7} Call model"));
        assert!(routing(&rt).is_empty(), "Routing isn't asked");
        assert!(rect_of(&rt, PAID).is_none(), "no switch");
        for billing in ["Billing unknown", "Subscription", "Pay per token"] {
            assert!(!shows(&rt, billing), "{billing}");
        }
        let unavailable = words_drawn(&rt)
            .iter()
            .filter(|words| words.as_str() == "Unavailable right now")
            .count();
        assert_eq!(unavailable, 1, "only Google is absent from the declaration");
        assert!(!shows(&rt, "Needs a key"));

        // Cancel writes nothing, whatever was picked.
        push(&mut rt, Key::Down);
        rt.update(crate::dialog::close_now);
        wait_for(&mut rt, |rt| focused(rt, &control));
        assert!(nothing_held(&rt));

        open_choice(&mut rt, CALL_MODEL);
        push(&mut rt, Key::Text("gemini".into()));
        push(&mut rt, Key::Down);
        assert_eq!(picked(&rt).as_deref(), Some("google/gemini-live-1"));
        push(&mut rt, Key::Enter);
        assert_eq!(
            action_at(&rt, CALL_MODEL),
            Some(EditAction::Set(json!("google/gemini-live-1"))),
            "marked: {marked}"
        );
        assert!(!open(&rt));
        wait_for(&mut rt, |rt| focused(rt, &control));
        assert!(says(&rt, "Google Gemini Live 1"), "by its title");
        assert!(!sent_a_change(&rt));
    }
}

/// Before Voice and Media said which models it can hold a call with, no
/// model is marked unavailable.
#[test]
fn settings_a_call_model_says_nothing_before_voice_and_media_has() {
    let mut rt = scene("call-page");
    rt.update(|s, _| {
        s.data
            .apply_module_names(alfonso_core::wire::health::ModuleNames::default());
    });
    settle(&mut rt, 4);
    open_choice(&mut rt, CALL_MODEL);
    assert!(says(&rt, "Google Gemini Live 1"));
    assert!(!shows(&rt, "Unavailable right now"));
    assert!(!shows(&rt, "Needs a key"));
}

/// Voice and Media's page with its call model's declaration changed by
/// `change`, and the model `by_hand` set.
fn call_page(change: impl Fn(&mut Value) + 'static, by_hand: Option<&'static str>) -> Runtime<App> {
    let mut rt = scene("call-page");
    rt.update(move |s, _| {
        let schema = scenes::model_kinds::voice_schema(&change);
        let (schema, mut show) = sample::with_defaults(schema);
        if let Some(model) = by_hand {
            scenes::set(&mut show, CALL_MODEL, json!(model));
        }
        sample::install(s, (schema, show));
    });
    settle(&mut rt, 4);
    rt
}

/// Adds a value that is no model to the call model's own list.
fn off_too(call: &mut Value) {
    let off = json!({"const": "off", "title": "None"});
    call["oneOf"].as_array_mut().unwrap().push(off);
}

/// One value that isn't a model keeps the menu for them all, and a value set
/// by hand that isn't among the models reads as it does in that menu.
#[test]
fn settings_a_call_model_with_another_value_keeps_its_menu() {
    let mut menu = call_page(off_too, None);
    let control = value(&menu, CALL_MODEL);
    enter(&mut menu, &control);
    wait_for(&mut menu, |rt| rt.state.windows.first().menu.is_some());
    assert!(!open(&menu));

    let by_hand = Some("example/by-hand");
    let drawn = words_drawn(&call_page(|_| {}, by_hand));
    assert_eq!(drawn, words_drawn(&call_page(off_too, by_hand)));
    assert!(!drawn.contains(&"OpenAI GPT-Realtime 2.1".to_owned()));
}

// ---- A map whose entry is an object

const LIMITS: &str = "/concurrency/models";
const SONNET: &str = "anthropic/claude-sonnet-5-5";

/// Opens the dialog from the page of overrides and answers it.
fn open_overrides(rt: &mut Runtime<App>) {
    open_choice(rt, OVERRIDES);
    answer(rt);
}

/// Add a model… leads from the dialog to the ordinary sheet with the model
/// as its key, and nothing is written before that sheet's own Add. Change…
/// comes back to the dialog as it was left, and Cancel there to the sheet,
/// with what was typed still in it.
#[test]
fn settings_an_override_is_added_through_the_dialog_and_then_the_sheet() {
    let mut rt = scene("overrides-page");
    assert!(says(&rt, "anthropic/claude-opus-5-5/high"), "as it is");
    open_overrides(&mut rt);
    assert!(says(&rt, "Already set"), "GPT-5.6 has one");
    assert!(says(
        &rt,
        "For a custom override, type the exact model key."
    ));
    assert!(says(&rt, "Continue") && !says(&rt, "Add model"));
    assert!(!enabled(&rt, models::SUBMIT));
    push(&mut rt, Key::Text("sonnet".into()));
    push(&mut rt, Key::Down);
    assert_eq!(picked(&rt).as_deref(), Some(SONNET));
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, sheet_open);
    settle(&mut rt, 3);
    assert!(nothing_held(&rt), "Continue writes nothing");
    assert!(says(&rt, "Claude Sonnet 5.5") && says(&rt, SONNET));
    assert!(
        key_like(&rt, "settings-add-name-").is_none(),
        "no key to type"
    );
    let asked = routing(&rt).len();

    let context = key_like(&rt, "settings-add-value-").expect("the entry's first field");
    type_over(&mut rt, &context, "200000");
    let change = change_button(&rt);
    enter(&mut rt, &change);
    wait_for(&mut rt, |rt| open(rt) && focused(rt, SEARCH));
    let search = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(SEARCH))
            .and_then(|e| e.text)
    };
    assert_eq!(search(&rt).as_deref(), Some("sonnet"), "the search is kept");
    assert_eq!(picked(&rt).as_deref(), Some(SONNET));
    assert_eq!(routing(&rt).len(), asked, "the models aren't read again");
    rt.update(crate::dialog::close);
    wait_for(&mut rt, |rt| focused(rt, &change));
    assert!(sheet_open(&rt) && says(&rt, SONNET), "the sheet as it was");

    enter(&mut rt, &change);
    wait_for(&mut rt, |rt| open(rt) && focused(rt, SEARCH));
    type_over(&mut rt, SEARCH, "luna");
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| !open(rt) && says(rt, "openai/gpt-5.6-luna"));
    assert!(sheet_open(&rt) && !says(&rt, SONNET));
    assert!(says(&rt, "200,000"), "what was typed stays");
    assert!(nothing_held(&rt));

    enter(&mut rt, "settings-add-confirm");
    let entry = join(OVERRIDES, "openai/gpt-5.6-luna");
    assert_eq!(
        action_at(&rt, &entry),
        Some(EditAction::Set(json!({"context_window_tokens": 200_000.0})))
    );
    wait_for(&mut rt, |rt| focused(rt, &value(rt, &entry)));
    for kept in ["openai/gpt-5.6", "anthropic/claude-opus-5-5/high"] {
        assert_eq!(action_at(&rt, &join(OVERRIDES, kept)), None, "{kept}");
        assert!(says(&rt, kept));
    }
    assert!(!sent_a_change(&rt));
}

/// Cancel in the dialog, and Cancel on the sheet, write nothing, and the
/// button that opened them has the keyboard again.
#[test]
fn settings_cancelling_an_override_writes_nothing() {
    let mut rt = scene("overrides-page");
    let add = value(&rt, OVERRIDES);
    open_overrides(&mut rt);
    rt.update(crate::dialog::close);
    wait_for(&mut rt, |rt| !open(rt) && focused(rt, &add));
    open_overrides(&mut rt);
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, sheet_open);
    rt.update(crate::dialog::close_now);
    wait_for(&mut rt, |rt| !sheet_open(rt) && focused(rt, &add));
    assert!(nothing_held(&rt));
}

/// Type a key… opens the ordinary sheet with its text field, where a key
/// with a thinking level goes in as typed. From the dialog over a sheet it
/// turns that sheet's model into the field, and the rest stays.
#[test]
fn settings_a_key_with_a_thinking_level_is_typed() {
    let mut rt = scene("overrides-page");
    open_choice(&mut rt, OVERRIDES);
    enter(&mut rt, models::TYPE);
    wait_for(&mut rt, |rt| key_like(rt, "settings-add-name-").is_some());
    let name = key_like(&rt, "settings-add-name-").unwrap();
    wait_for(&mut rt, |rt| focused(rt, &name));
    push(&mut rt, Key::Text(format!("{SONNET}/high")));
    enter(&mut rt, "settings-add-confirm");
    let entry = join(OVERRIDES, &format!("{SONNET}/high"));
    assert_eq!(action_at(&rt, &entry), Some(EditAction::Set(json!({}))));

    open_overrides(&mut rt);
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, sheet_open);
    settle(&mut rt, 3);
    let context = key_like(&rt, "settings-add-value-").unwrap();
    type_over(&mut rt, &context, "5000");
    let change = change_button(&rt);
    enter(&mut rt, &change);
    wait_for(&mut rt, |rt| open(rt) && focused(rt, SEARCH));
    enter(&mut rt, models::TYPE);
    wait_for(&mut rt, |rt| {
        key_like(rt, "settings-add-name-").is_some_and(|name| focused(rt, &name))
    });
    assert!(!open(&rt) && says(&rt, "5,000"));
    assert!(key_like(&rt, "settings-add-change-model-").is_none());
}

/// Another window's change to the same map ends the choice, as it ends any:
/// what it said is set may no longer be so.
#[test]
fn settings_a_change_to_the_map_elsewhere_ends_the_choice() {
    let mut rt = scene("overrides-page");
    open_overrides(&mut rt);
    rt.update(|s, _| {
        let key = key_for(s, crate::state::FIRST).unwrap();
        let mut forms = s.data.settings.draft_forms(&key).unwrap();
        assert!(forms.stage(&join(OVERRIDES, "openai/gpt-5.6"), EditAction::Remove));
        s.wake_for_poll();
    });
    wait_for(&mut rt, |rt| !open(rt));
}

// ---- One provider's model

const LARGE: &str = "example/family/reader-large:free";

/// A provider's own list offers that provider's models alone, with no list
/// of providers beside them, and stores the id alone, byte for byte. An id
/// Routing doesn't list stays as it is.
#[test]
fn settings_a_providers_model_is_stored_by_its_id_alone() {
    let mut rt = scene("provider-page");
    let list = models_of("openrouter");
    assert!(says(&rt, "kept-by-hand"), "an id nothing lists is shown");
    open_choice(&mut rt, &list);
    assert!(says(&rt, "Allowed models \u{b7} OpenRouter models"));
    answer(&mut rt);
    assert!(rect_of(&rt, PROVIDERS).is_none(), "no list of providers");
    assert_eq!(
        models::offered(&rt.state, rt.state.windows.first_id()).unwrap(),
        [LARGE, "example/family/reader-small", "example/writer-1"]
    );
    rt.update(crate::dialog::close_now);
    settle(&mut rt, 3);
    assert!(nothing_held(&rt));

    open_choice(&mut rt, &list);
    answer(&mut rt);
    push(&mut rt, Key::Text("large".into()));
    if picked(&rt).is_none() && shows(&rt, "Only pay-per-token models match") {
        enter(&mut rt, PAID);
        focus(&mut rt, SEARCH);
    }
    push(&mut rt, Key::Down);
    assert_eq!(picked(&rt).as_deref(), Some(LARGE));
    push(&mut rt, Key::Enter);
    let kept = ["example/family/reader-small", "kept-by-hand"];
    assert_eq!(
        action_at(&rt, &list),
        Some(EditAction::Set(json!([kept[0], kept[1], LARGE])))
    );

    // An item in the list opens the same choice, for its own place.
    let first = value(&rt, &format!("{list}/0"));
    enter(&mut rt, &first);
    wait_for(&mut rt, open);
    answer(&mut rt);
    type_over(&mut rt, SEARCH, "writer");
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, &list),
        Some(EditAction::Set(json!(["example/writer-1", kept[1], LARGE])))
    );
    assert!(!sent_a_change(&rt));
}

/// Where Routing lists none of the provider's models, the dialog says so
/// and leads to typing: a list's new id on the ordinary sheet.
#[test]
fn settings_a_provider_with_no_models_here_takes_a_typed_id() {
    let mut rt = scene("provider-none");
    let list = models_of("example-lab");
    assert!(shows(&rt, "models available on this computer."));
    assert!(
        rect_of(&rt, PAID).is_none(),
        "there are no models to filter"
    );
    enter(&mut rt, models::TYPE);
    wait_for(&mut rt, sheet_open);
    let field = key_like(&rt, "settings-add-value-").unwrap();
    wait_for(&mut rt, |rt| focused(rt, &field));
    push(&mut rt, Key::Text("org/family/typed:1".into()));
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, &list),
        Some(EditAction::Set(json!(["org/family/typed:1"])))
    );
}

// ---- A setting that also takes a thinking level

fn answer_task(rt: &mut Runtime<App>) {
    let (attempt, consumer) = calls(rt)
        .iter()
        .rev()
        .find_map(|call| match call {
            Request::TaskModels { attempt, query } => Some((*attempt, query.consumer.as_str())),
            _ => None,
        })
        .expect("the task's own list");
    assert_eq!(consumer, "example.review");
    assert!(
        routing(rt).is_empty(),
        "the runners' lists do not say what a task takes"
    );
    rt.update(move |s, _| {
        crate::source::settings_reads::take_task_models(
            &mut s.data,
            attempt,
            Some(scenes::model_kinds::task_models()),
        )
    });
    settle(rt, 3);
}

#[test]
fn settings_an_effort_comes_from_the_task_even_when_the_model_contains_a_colon() {
    let mut rt = scene("order-page");
    open_choice(&mut rt, LADDER);
    answer_task(&mut rt);
    push(&mut rt, Key::Text("luna".into()));
    push(&mut rt, Key::Down);
    assert_eq!(picked(&rt).as_deref(), Some("openai/org/luna:free:low"));
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, LADDER),
        Some(EditAction::Set(json!([
            "openai/gpt-5.6",
            "anthropic/claude-opus-5-5:high",
            "openai/org/luna:free:low"
        ])))
    );
    assert!(!sent_a_change(&rt));
}

/// A consumer's own order takes a model from the dialog, and one with a
/// thinking level typed on the ordinary sheet, which the dialog leads to.
#[test]
fn settings_an_order_takes_a_model_or_a_typed_level() {
    let mut rt = scene("order-page");
    let kept = ["openai/gpt-5.6", "anthropic/claude-opus-5-5:high"];
    assert!(says(&rt, kept[1]), "a level set before is shown as it is");
    open_choice(&mut rt, LADDER);
    answer_task(&mut rt);
    push(&mut rt, Key::Text("sonnet".into()));
    push(&mut rt, Key::Down);
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, LADDER),
        Some(EditAction::Set(json!([kept[0], kept[1], SONNET])))
    );

    open_choice(&mut rt, LADDER);
    enter(&mut rt, models::TYPE);
    wait_for(&mut rt, sheet_open);
    let field = key_like(&rt, "settings-add-value-").unwrap();
    wait_for(&mut rt, |rt| focused(rt, &field));
    push(&mut rt, Key::Text("openai/gpt-5.6-luna:low".into()));
    push(&mut rt, Key::Enter);
    assert_eq!(
        action_at(&rt, LADDER),
        Some(EditAction::Set(json!([
            kept[0],
            kept[1],
            SONNET,
            "openai/gpt-5.6-luna:low"
        ])))
    );
    assert!(!sent_a_change(&rt));
}

/// A single setting of the kind opens the dialog too, and Type an id… gives
/// it a text box with the keyboard in it. Once the keyboard leaves, the
/// setting is the way to the dialog again, with the typed id on it.
#[test]
fn settings_a_projects_model_is_chosen_or_typed_in_its_place() {
    let mut rt = scene("projects-page");
    let entry = value(&rt, &format!("{PROJECTS}/sample-project"));
    enter(&mut rt, &entry);
    let path = format!("{PROJECTS}/sample-project/pin");
    let control = value(&rt, &path);
    wait_for(&mut rt, |rt| says(rt, "openai/gpt-5.6"));
    open_choice(&mut rt, &path);
    answer_task(&mut rt);
    push(&mut rt, Key::Text("sonnet".into()));
    push(&mut rt, Key::Down);
    assert_eq!(picked(&rt).as_deref(), Some(SONNET));
    focus(&mut rt, "model-effort");
    push(&mut rt, Key::Right);
    assert_eq!(picked(&rt), Some(format!("{SONNET}:none")));
    enter(&mut rt, models::SUBMIT);
    assert_eq!(
        action_at(&rt, &path),
        Some(EditAction::Set(json!(format!("{SONNET}:none"))))
    );
    wait_for(&mut rt, |rt| !open(rt) && focused(rt, &control));

    open_choice(&mut rt, &path);
    enter(&mut rt, models::TYPE);
    wait_for(&mut rt, |rt| !open(rt) && focused(rt, &control));
    let typed = format!("{SONNET}:high");
    type_over(&mut rt, &control, &typed);
    assert_eq!(action_at(&rt, &path), Some(EditAction::Set(json!(typed))));
    focus(&mut rt, &entry);
    settle(&mut rt, 3);
    assert!(says(&rt, &typed));
    open_choice(&mut rt, &path);
    assert!(open(&rt), "the way to the dialog is back");
}

/// A model that takes no thinking level says nothing of one.
#[test]
fn settings_a_limit_by_model_offers_no_level_to_type() {
    let mut rt = scene("overrides-page");
    rt.update(|s, _| {
        let limits = Page::Values(scenes::model_kinds::ROUTING.into(), LIMITS.into());
        s.windows.first_mut().panes.settings.page = limits;
    });
    settle(&mut rt, 4);
    open_choice(&mut rt, LIMITS);
    answer(&mut rt);
    assert!(says(&rt, "Continue"));
    assert!(!shows(&rt, "thinking level") && rect_of(&rt, models::TYPE).is_none());
}

// ---- The review and the pictures

/// The review names each model by its name with the id that is stored.
#[test]
fn settings_a_review_names_the_models_it_changes() {
    let rt = scene("review");
    let named = "Claude Sonnet 5.5 (anthropic/claude-sonnet-5-5)";
    let drawn = words_drawn(&rt);
    assert!(
        shows(&rt, &named.to_uppercase()),
        "over the entry's field: {drawn:#?}"
    );
    assert!(shows(&rt, &format!("Reader Large (free) ({LARGE})")));
    assert!(shows(&rt, "kept-by-hand"));
}

/// Setting up any of the scenes these settings are drawn in for pictures
/// sends no change to a module.
#[test]
fn settings_model_kind_pictures_send_nothing() {
    for (name, _) in MODEL_KINDS_SCENES {
        let rt = scene(name.trim_start_matches("settings-models-"));
        assert!(!sent_a_change(&rt), "{name}");
    }
}
