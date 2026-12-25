//! Filtering the inventory and choosing a provider are independent. One key
//! can have two inventory rows without creating two ways to add the provider.

use super::{
    App, Key, Runtime, click, focused, key, rect_of, scenes, text, wait, window_of, words,
};
use crate::panes::sign_ins::{TITLE, search};
use serde_json::{Value, json};

fn sample() -> Runtime<App> {
    let safety: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/vault-safety-settings-v1/vault-safety-settings.json"
    ))
    .unwrap();
    let catalog = &safety["login.providers"]["ask"]["reply"]["body"];
    let mut shared = scenes::connector(
        "apikey:deepseek",
        "DeepSeek",
        "ai_models",
        "ok",
        Some("deepseek"),
        true,
    );
    shared["groups"] = json!(["llm-provider", "web-search"]);
    let key = scenes::connector("apikey:brave", "Brave Search", "search", "ok", None, true);
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| {
        s.show_view_keyed(TITLE);
        s.panes.sign_ins.vault =
            scenes::inventory_with_catalog(vec![shared, key], catalog.clone()).0;
    });
    wait(&mut rt, "the inventory is visible", |rt| {
        words(rt, "DeepSeek") && words(rt, "Brave Search")
    });
    rt
}

fn use_filter(rt: &mut Runtime<App>, query: &str) {
    let field = rect_of(rt, search::FIELD).unwrap();
    click(rt, field);
    wait(rt, "inventory filter takes focus", |rt| {
        focused(rt).as_deref() == Some(search::FIELD)
    });
    text(rt, query);
    wait(rt, "filter took the query", |rt| {
        rt.state.panes.sign_ins.search.text == query
    });
}

fn disclosure_positions(rt: &Runtime<App>) -> Vec<f32> {
    // The filter itself displays the provider's name while typing. Count
    // only visible disclosure buttons, never matching text nodes.
    rt.elements()
        .iter()
        .filter(|e| {
            !e.exiting
                && e.visible[3] > 0.
                && e.role == "button"
                && e.label
                    .as_deref()
                    .is_some_and(|label| label.starts_with("DeepSeek, "))
        })
        .map(|e| e.visible[1])
        .collect()
}

#[test]
fn both_uses_can_be_found_together_or_by_their_section() {
    let mut rt = sample();
    use_filter(&mut rt, "DeepSeek");
    wait(&mut rt, "unrelated key leaves", |rt| {
        !words(rt, "Brave Search")
    });
    let rows = disclosure_positions(&rt);
    assert_eq!(
        rows.len(),
        2,
        "one saved DeepSeek key belongs in both sections"
    );
    let models = rect_of(&rt, "sign-ins-1-group-AI models").unwrap()[1];
    let search = rect_of(&rt, "sign-ins-1-group-Search").unwrap()[1];
    assert!(rows.iter().any(|&y| models < y && y < search));
    assert!(rows.iter().any(|&y| y > search));
    key(&mut rt, Key::Escape);
    wait(&mut rt, "the filter cleared", |rt| {
        words(rt, "Brave Search")
    });
    text(&mut rt, "Search");
    wait(&mut rt, "only the Search section matches", |rt| {
        rect_of(rt, "sign-ins-1-group-Search").is_some()
            && rect_of(rt, "sign-ins-1-group-AI models").is_none()
    });
    assert_eq!(disclosure_positions(&rt).len(), 1);
    assert!(words(&rt, "Brave Search"));
}

#[test]
fn cancel_add_returns_to_the_same_filtered_shared_key() {
    let mut rt = sample();
    use_filter(&mut rt, "Search");
    let add = rect_of(&rt, "sign-ins-add").unwrap();
    click(&mut rt, add);
    wait(&mut rt, "the Add dialog has focus", |rt| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.role == "dialog")
            && focused(rt).as_deref() == Some(crate::panes::sign_ins::add::SEARCH)
    });
    text(&mut rt, "DeepSeek");
    wait(&mut rt, "the provider is available", |rt| {
        rt.elements().iter().any(|e| {
            !e.exiting
                && e.role == "option"
                && e.label.as_deref().is_some_and(|s| s.contains("DeepSeek"))
        })
    });
    let results = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.role == "option"
                && e.label.as_deref().is_some_and(|s| s.contains("DeepSeek"))
        })
        .count();
    assert_eq!(results, 1, "one way to add that provider, not one per use");
    key(&mut rt, Key::Escape);
    wait(&mut rt, "the picker closed", |rt| {
        !rt.elements()
            .iter()
            .any(|e| !e.exiting && e.role == "dialog")
    });
    assert_eq!(rt.state.panes.sign_ins.search.text, "Search");
    assert_eq!(disclosure_positions(&rt).len(), 1);
    assert!(words(&rt, "Brave Search"));
    assert!(rect_of(&rt, "sign-ins-1-group-AI models").is_none());
}
