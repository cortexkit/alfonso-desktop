use serde_json::{Value, json};

use super::*;

fn row(id: &str, kind: &str, provider: Option<&str>, groups: &[&str], state: &str) -> Connector {
    serde_json::from_value(json!({
        "id": id, "incarnation": "1", "kind": kind, "name": id,
        "category": Value::Null, "status": {"state": state}, "setup": [], "permissions": [],
        "groups": groups, "fusiform_provider_id": provider,
    }))
    .unwrap()
}

fn key(id: &str, provider: &str) -> Connector {
    row(id, "api_key", Some(provider), &["llm-provider"], "ok")
}

fn sign_in(id: &str, provider: &str) -> Connector {
    row(id, "account", Some(provider), &["llm-provider"], "ok")
}

#[test]
fn the_last_key_of_a_provider_takes_its_models_along() {
    let one = [key("apikey:deepseek", "deepseek"), key("apikey:xai", "xai")];
    assert_eq!(
        last_for(&one, "apikey:deepseek").as_deref(),
        Some("deepseek")
    );
    assert_eq!(last_for(&one, "apikey:gone"), None);

    let two = [
        key("apikey:deepseek", "deepseek"),
        key("apikey:deepseek:work", "deepseek"),
    ];
    assert_eq!(last_for(&two, "apikey:deepseek"), None, "one key is left");
    assert_eq!(left(&two, "deepseek"), Left::Working);

    // One that doesn't work keeps nothing running.
    let refused = row(
        "apikey:deepseek:old",
        "api_key",
        Some("deepseek"),
        &["llm-provider"],
        "key_refused",
    );
    let with_refused = [key("apikey:deepseek", "deepseek"), refused];
    assert_eq!(
        last_for(&with_refused, "apikey:deepseek").as_deref(),
        Some("deepseek")
    );
}

/// Routing lists the models of an OpenAI or Anthropic key apart from those a
/// ChatGPT or Claude sign-in covers, as its recorded lists show
/// (`fixtures/route-head-choices-platform-v1`).
#[test]
fn a_key_and_a_sign_in_of_one_vendor_run_different_models() {
    let rows = [
        sign_in("chatgpt:openai", "openai"),
        key("apikey:openai", "openai"),
    ];
    assert_eq!(last_for(&rows, "chatgpt:openai").as_deref(), Some("openai"));
    assert_eq!(
        last_for(&rows, "apikey:openai").as_deref(),
        Some("openai-platform")
    );
    // Google's models run on either.
    let google = [
        sign_in("oauth:google", "google"),
        key("apikey:google", "google"),
    ];
    assert_eq!(last_for(&google, "oauth:google"), None);
}

#[test]
fn an_entry_whose_provider_isnt_said_is_never_guessed_about() {
    let unsaid = row("apikey:new", "api_key", None, &["llm-provider"], "ok");
    let rows = [key("apikey:deepseek", "deepseek"), unsaid];
    assert_eq!(last_for(&rows, "apikey:new"), None);
    assert_eq!(
        last_for(&rows, "apikey:deepseek"),
        None,
        "the other entry may be for the same models"
    );
    let state = row(
        "apikey:deepseek:b",
        "api_key",
        Some("deepseek"),
        &["llm-provider"],
        "a_state_of_tomorrow",
    );
    let rows = [key("apikey:deepseek", "deepseek"), state];
    assert_eq!(last_for(&rows, "apikey:deepseek"), None);
    assert_eq!(left(&rows[1..], "deepseek"), Left::Unsure);
    // A key for something else than AI models says nothing of them.
    let voyage = row(
        "apikey:voyage",
        "api_key",
        Some("voyage"),
        &["embedding-provider"],
        "ok",
    );
    assert_eq!(last_for(&[voyage], "apikey:voyage"), None);
    assert_eq!(left(&[], "deepseek"), Left::None);
}

#[test]
fn a_gateway_is_known_by_the_name_in_its_id() {
    let mut gateway = row(
        "apikey:openai-gw-acme",
        "api_key",
        None,
        &["llm-gateway"],
        "ok",
    );
    gateway.gateway = Some(
        serde_json::from_value(json!({
            "name": "Acme", "vendor": "openai", "base_url": "https://ai.example.com",
            "auth": {"header": "Authorization", "scheme": "bearer"}, "header_names": [],
        }))
        .unwrap(),
    );
    let rows = [gateway, key("apikey:openai", "openai")];
    assert_eq!(
        last_for(&rows, "apikey:openai-gw-acme").as_deref(),
        Some("openai-gw-acme")
    );
}

#[test]
fn the_question_names_up_to_three_and_counts_the_rest() {
    let say = |names: &[&str]| losers(names, false);
    assert_eq!(say(&[]), None);
    assert_eq!(
        say(&["Clio"]).unwrap(),
        "Clio uses a model that needs this key. It takes no messages until you choose another \
         model for it."
    );
    assert_eq!(
        say(&["Clio", "Celia"]).unwrap(),
        "Clio and Celia use models that need this key. They take no messages until you choose \
         other models for them."
    );
    assert!(
        say(&["Clio", "Celia", "Mira"])
            .unwrap()
            .starts_with("Clio, Celia and Mira use models")
    );
    assert!(
        say(&["Clio", "Celia", "Mira", "Abel", "Juno", "Nora"])
            .unwrap()
            .starts_with("Clio, Celia and 4 more use models")
    );
    assert!(
        losers(&["Clio"], true)
            .unwrap()
            .contains("a model that needs this sign-in.")
    );
}

/// Whatever the reads bring, the question has the room for it already.
#[test]
fn the_kept_room_holds_every_sentence_that_can_come() {
    let width = |words: &str| words.chars().count() as f32;
    let names = ["Bo", "Maximiliana", "Clio", "Anastasia", "Abel"];
    let kept = widest(&names, false, width)
        .iter()
        .map(|words| width(words))
        .fold(0., f32::max);
    for mask in 0_u32..1 << names.len() {
        let some: Vec<&str> = (0..names.len())
            .filter(|at| mask & (1 << at) != 0)
            .map(|at| names[at])
            .collect();
        let words = losers(&some, false).unwrap_or_else(|| EVERYTHING.into());
        assert!(width(&words) <= kept, "{words}");
    }
    assert_eq!(widest(&[], false, width), [EVERYTHING]);
}
