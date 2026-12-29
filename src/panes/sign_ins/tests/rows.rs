use rune::Runtime;
use serde_json::{Value, json};

use alfonso_core::sign_ins::uses::Section;

use super::{row_key, scene, scenes, wait, words};
use crate::screen_tests::{offered, rect_of, settle, top_of, window_starting};
use crate::state::App;

fn disclosure(rt: &Runtime<App>, section: Section, id: &str) -> Option<String> {
    let key = format!("{}-disclose", row_key(1, section, id));
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "button" && e.key.as_deref() == Some(&key))
        .and_then(|e| e.label)
}

#[test]
fn sign_in_details_start_under_the_account_name() {
    let scene = crate::reference_scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "ref-sign-ins")
        .unwrap()
        .1;
    let mut rt = window_starting((1728., 1080.), scene);
    settle(&mut rt, 4);
    let elements = rt.elements();
    let words = |words| {
        elements
            .iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(words))
            .unwrap()
            .rect
    };
    let name = words("Claude");
    let plan = words("Plan");
    assert!(
        plan[1] > name[1] && (plan[0] - name[0]).abs() < 0.5,
        "the Plan fact starts at {}, the row name starts at {}",
        plan[0],
        name[0]
    );
}

#[test]
fn the_plan_button_says_change_only_when_a_plan_is_shown() {
    for (source, expected) in [
        (Some("operator"), "Change plan…"),
        (Some("detected"), "Change plan…"),
        (None, "Set a plan…"),
    ] {
        let mut rt = scene("01-rest", (1280., 800.));
        rt.update(|s, _| {
            let mut connector = scenes::connector(
                "claude",
                "Claude",
                "ai_models",
                "ok",
                Some("anthropic"),
                false,
            );
            if let Some(source) = source {
                connector["plan"] = json!({"tier": "max_20x", "name": "Max 20x", "source": source});
            }
            let mut vault = scenes::inventory(vec![connector], false);
            assert!(vault.open_row("claude"));
            s.panes.sign_ins.vault = vault;
        });
        wait(&mut rt, "the open account row mounted", |rt| {
            offered(rt, "Change plan…").is_some() || offered(rt, "Set a plan…").is_some()
        });
        let button = offered(&rt, expected).expect(expected);
        assert_eq!(words(&rt, "Plan"), source.is_some());
        if source.is_some() {
            let label = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.text.as_deref() == Some("Plan"))
                .unwrap()
                .rect;
            assert!(button[0] > label[0] && (button[1] - label[1]).abs() < 12.);
        }
    }
}

#[test]
fn sign_ins_v2_embeds_voyage_after_ai_models_with_its_own_caption() {
    let rt = scene("sign-ins-v2-rows", (1440., 900.));
    let ai = top_of(&rt, "AI MODELS").expect("AI models is drawn");
    let embeddings = top_of(&rt, "EMBEDDINGS").expect("Embeddings has its own heading");
    let voyage = top_of(&rt, "Voyage AI").expect("Voyage AI is drawn");
    let other = top_of(&rt, "OTHER").expect("Other is drawn");
    assert!(ai < embeddings && embeddings < voyage && voyage < other);
    assert!(words(&rt, "Embeddings and reranking · added 3 Jan"));
    assert_eq!(
        disclosure(&rt, Section::Embeddings, "apikey:voyage").as_deref(),
        Some("Voyage AI, Embeddings and reranking, added 3 Jan"),
    );
}

#[test]
fn sign_ins_v2_labels_and_dates_distinguish_same_name_keys() {
    let rt = scene("sign-ins-v2-rows", (1440., 900.));
    for (label, date) in [
        ("personal", "1 Jan"),
        ("studio", "2 Jan"),
        ("work", "2 Sep"),
        ("testing", "7 Sep"),
    ] {
        let line = format!("API key · {label} · added {date}");
        assert!(words(&rt, &line), "missing the key’s muted line: {line}");
        assert_eq!(
            disclosure(&rt, Section::AiModels, &format!("apikey:openai:{label}")).as_deref(),
            // Each key is listed under AI models and Voice & media too; the
            // label names the section.
            Some(format!("OpenAI, API key, {label}, added {date}, under AI models").as_str()),
        );
    }
}

#[test]
fn sign_ins_v2_only_shows_the_label_or_date_when_served() {
    let mut rt = scene("01-rest", (1440., 900.));
    rt.update(|s, _| {
        let mut label = scenes::connector("label", "Label alone", "ai_models", "ok", None, true);
        label["label"] = json!("personal");
        let mut date = scenes::connector("date", "Date alone", "ai_models", "ok", None, true);
        date["added_at_ms"] = json!(1_735_689_600_000_i64); // 1 Jan 2025 UTC
        s.panes.sign_ins.vault = scenes::inventory(vec![label, date], false);
    });
    wait(&mut rt, "the date-only row mounted", |rt| {
        words(rt, "Date alone")
    });
    assert!(words(&rt, "API key · personal"));
    assert!(words(&rt, "API key · added 1 Jan 2025"));
    assert_eq!(
        disclosure(&rt, Section::AiModels, "label").as_deref(),
        Some("Label alone, API key, personal")
    );
    assert_eq!(
        disclosure(&rt, Section::AiModels, "date").as_deref(),
        Some("Date alone, API key, added 1 Jan 2025")
    );
}

#[test]
fn sign_ins_v2_openai_uses_the_served_name_without_an_api_key_suffix() {
    let rt = scene("sign-ins-v2-rows", (1440., 900.));
    let name = format!(
        "{}-name",
        row_key(1, Section::AiModels, "apikey:openai:personal")
    );
    let drawn = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(&name));
    assert_eq!(
        drawn.and_then(|e| e.text).as_deref(),
        Some("OpenAI"),
        "the key’s name is served separately from its kind"
    );
}

#[test]
fn sign_ins_v2_uses_only_the_vault_plan_name_in_the_row() {
    let mut rt = scene("sign-ins-v2-rows", (1440., 900.));
    assert!(
        words(&rt, "Pro"),
        "the served plan name is drawn instead of the tier ID"
    );
    assert_eq!(
        disclosure(&rt, Section::AiModels, "chatgpt").as_deref(),
        Some("ChatGPT, person@example.com, Pro")
    );
    rt.update(|s, _| {
        let mut unlisted = scenes::connector(
            "unlisted",
            "Unnamed plan",
            "ai_models",
            "ok",
            Some("openai"),
            false,
        );
        // The price list calls this tier "Pro", but the row supplied no name.
        unlisted["plan"] = json!({"tier": "pro", "source": "operator"});
        let mut vault = scenes::inventory(vec![unlisted], false);
        assert!(vault.open_row("unlisted"));
        s.panes.sign_ins.vault = vault;
    });
    wait(&mut rt, "the unnamed plan’s row mounted", |rt| {
        words(rt, "Unnamed plan")
    });
    assert_eq!(
        disclosure(&rt, Section::AiModels, "unlisted").as_deref(),
        Some("Unnamed plan, person@example.com"),
        "neither the catalog name nor the tier belongs in the summary"
    );
    assert!(
        rect_of(
            &rt,
            &format!("{}-plan-summary", row_key(1, Section::AiModels, "unlisted"))
        )
        .is_none()
    );
    assert!(!words(&rt, "Plan"));
    assert!(offered(&rt, "Set a plan…").is_some());
}

#[test]
fn sign_ins_v2_retired_key_shows_the_served_provider_name_not_the_id() {
    let rt = scene("sign-ins-v2-rows", (1440., 900.));
    assert!(
        words(&rt, "Meta"),
        "the retired key is named Meta, not by its ID"
    );
    assert!(!words(&rt, "apikey:muse"));
    assert_eq!(
        disclosure(&rt, Section::Other, "apikey:muse").as_deref(),
        Some("Meta, API key, added 4 Jan, Signed out"),
    );
}

#[test]
fn sign_ins_v1_key_keeps_its_served_name_kind_and_status() {
    let mut rt = scene("01-rest", (1440., 900.));
    let inventory: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/connectors-v1/inventory.json"
    ))
    .unwrap();
    rt.update(|s, _| {
        s.panes.sign_ins.vault =
            scenes::inventory(vec![inventory["result"]["rows"][0].clone()], false);
    });
    wait(&mut rt, "the v1 key mounted", |rt| {
        disclosure(rt, Section::AiModels, "apikey:openai").is_some()
    });
    assert!(words(&rt, "OpenAI (API Key)"));
    assert!(words(&rt, "API key"));
    assert!(words(&rt, "The provider refused this key"));
    assert_eq!(
        disclosure(&rt, Section::AiModels, "apikey:openai").as_deref(),
        Some("OpenAI (API Key), API key, The provider refused this key, under AI models"),
    );
}

#[test]
fn sign_ins_v2_long_label_wraps_instead_of_truncating() {
    let mut rt = scene("sign-ins-v2-long-words", (1440., 900.));
    let key = format!(
        "{}-muted",
        row_key(1, Section::AiModels, "apikey:openai:personal")
    );
    wait(&mut rt, "the long label wraps to a second line", |rt| {
        rect_of(rt, &key).is_some_and(|rect| rect[3] > 24.)
    });
}
