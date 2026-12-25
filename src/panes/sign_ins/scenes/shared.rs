//! Pictures of a key the vault groups for two uses: DeepSeek's key, which
//! serves models and searches the web, listed under AI models and under
//! Search beside a Claude sign-in, other model and search keys, and two keys
//! for voice and media; closed, and opened under each section. Every row
//! and count here is made up for the picture (the recordings have no key
//! with two uses), and read through the live decoders. No scene installs a
//! route, and the window only looks.

use alfonso_core::sign_ins::uses::{Listing, Section};
use chrono::{Datelike, TimeZone};
use serde_json::{Value, json};

use super::outside::hold_overview;
use super::{Preview, State, TITLE, connector, inventory};
use crate::state::App;

/// The made-up key with two uses.
pub(in crate::panes::sign_ins) const DEEPSEEK: &str = "apikey:deepseek:work";

/// Which listing of DeepSeek's key a picture opens.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::panes::sign_ins) enum Look {
    Closed,
    Models,
    Search,
}

/// A day of the scene's year, at noon UTC, for an "added" date.
fn day(now: i64, month: u32, day: u32) -> i64 {
    let year = chrono::Utc
        .timestamp_millis_opt(now)
        .single()
        .map_or(2026, |at| at.year());
    chrono::Utc
        .with_ymd_and_hms(year, month, day, 12, 0, 0)
        .single()
        .map_or(now, |at| at.timestamp_millis())
}

/// A key the vault groups under `groups`, added on `added`.
fn key(id: &str, name: &str, groups: &[&str], provider: Option<&str>, added: i64) -> Value {
    let mut row = connector(id, name, "ai_models", "ok", provider, true);
    row["groups"] = json!(groups);
    row["added_at_ms"] = json!(added);
    row
}

/// The made-up vault: a Claude sign-in, DeepSeek's key for models and web
/// search, OpenAI's for models, two search keys, and two for voice and
/// media alone, which the vault still files under the AI models category.
pub(in crate::panes::sign_ins) fn rows(now: i64) -> Vec<Value> {
    let mut claude = connector(
        "claude",
        "Claude",
        "ai_models",
        "ok",
        Some("anthropic"),
        false,
    );
    claude["groups"] = json!(["anthropic-native", "llm-provider"]);
    claude["plan"] = json!({"tier":"max_20x","name":"Max 20x","source":"detected"});
    claude["added_at_ms"] = json!(day(now, 10, 18));
    let mut deepseek = key(
        DEEPSEEK,
        "DeepSeek",
        &["llm-provider", "web-search"],
        Some("deepseek"),
        day(now, 6, 27),
    );
    deepseek["label"] = json!("work");
    let mut brave = key(
        "apikey:brave",
        "Brave Search",
        &["web-search"],
        None,
        day(now, 10, 21),
    );
    brave["category"] = json!("search");
    let mut exa = key("apikey:exa", "Exa", &["web-search"], None, day(now, 11, 14));
    exa["category"] = json!("search");
    // Model Catalog has no provider for a key that makes only media, so the
    // vault's own id for the service names it.
    let mut elevenlabs = key(
        "apikey:elevenlabs",
        "ElevenLabs",
        &["media-provider"],
        None,
        day(now, 11, 10),
    );
    elevenlabs["provider"] = json!("elevenlabs");
    // In the vault's order, which each section keeps: Brave Search before
    // DeepSeek under Search, DeepSeek before OpenAI under AI models.
    vec![
        claude,
        brave,
        deepseek,
        key(
            "apikey:openai",
            "OpenAI",
            &["llm-provider"],
            Some("openai"),
            day(now, 11, 16),
        ),
        exa,
        elevenlabs,
        key(
            "apikey:fal",
            "fal.ai",
            &["media-provider"],
            None,
            day(now, 12, 13),
        ),
    ]
}

/// The made-up overview: each search key connected and working, with this
/// month's searches.
pub(in crate::panes::sign_ins) fn overview(body: &mut Value) {
    let connections: Vec<Value> = [
        ("brave", "apikey:brave"),
        ("exa", "apikey:exa"),
        ("deepseek", DEEPSEEK),
    ]
    .into_iter()
    .map(|(name, credential)| {
        json!({"connection_id": name, "app_key": format!("{name}_rest"),
            "owner": "direct", "credential": credential, "state": "active"})
    })
    .collect();
    body["connections"] = json!(connections);
    let month = body["search"][0]["month_starts_again_ms"].clone();
    body["search"] = json!([
        {"provider": "brave", "connected": true, "connection_id": "brave",
         "credential": "apikey:brave", "monthly_limit": null,
         "used_this_month": 214, "month_starts_again_ms": month},
        {"provider": "deepseek", "connected": true, "connection_id": "deepseek",
         "credential": DEEPSEEK, "monthly_limit": null,
         "used_this_month": 17, "month_starts_again_ms": month},
        {"provider": "exa", "connected": true, "connection_id": "exa",
         "credential": "apikey:exa", "monthly_limit": null,
         "used_this_month": 31, "month_starts_again_ms": month},
    ]);
    body["bots"] = json!([]);
}

pub(in crate::panes::sign_ins) fn show(s: &mut App, look: Look) {
    s.windows.scene_mut().gate.look_only();
    let place = s
        .views()
        .iter()
        .find(|view| view.template_name() == TITLE)
        .expect("Sign-ins & keys is a place")
        .id
        .clone();
    s.show_view(&place);
    let now = s.fleet_model().now;
    let mut vault = inventory(rows(now), false);
    hold_overview(s, overview);
    let opened = match look {
        Look::Closed => None,
        Look::Models => Some(Section::AiModels),
        Look::Search => Some(Section::Search),
    };
    if opened.is_some() {
        assert!(vault.open_row(DEEPSEEK));
    }
    *s.panes.sign_ins = State {
        vault,
        preview: Some(Preview::Rest),
        opened_in: opened.map(|section| Listing::new(section, DEEPSEEK)),
        ..State::default()
    };
}
