use serde_json::{Value, json};

use super::*;
use crate::wire::connect::decode_describe;
use crate::wire::login::decode_providers;

fn catalog(case: &str) -> Vec<Provider> {
    let samples: Value = serde_json::from_slice(fixture_bytes!(
        "vault-safety-settings-v1/vault-safety-settings.json"
    ))
    .unwrap();
    let body = &samples["login.providers"][case]["reply"]["body"];
    decode_providers(&serde_json::to_vec(body).unwrap()).unwrap()
}

fn answer(case: &str, change: impl FnOnce(&mut Value)) -> Answer {
    let samples: Value =
        serde_json::from_slice(fixture_bytes!("connect-flow-v1/connect-describe.json")).unwrap();
    let mut body = samples["cases"][case]["body"].clone();
    change(&mut body["result"]["providers"]);
    decode_describe(&serde_json::to_vec(&body).unwrap()).unwrap()
}

fn definition(provider: &str, answer: &Answer, catalog: &[Provider]) -> Option<KeyDefinition> {
    key_definition(provider, answer.providers.get(provider), catalog)
}

#[test]
fn the_catalogs_key_entry_alone_gives_the_form() {
    let described = answer("desktop_disconnected", |_| {});
    let ask = catalog("ask");
    assert_eq!(
        definition("openai", &described, &ask),
        Some(KeyDefinition {
            entry_id: "apikey:openai".into(),
            fields: Vec::new(),
            media: true,
        })
    );
    let store = definition("appstoreconnect", &described, &ask).unwrap();
    assert_eq!(store.entry_id, "tokenkey:appstoreconnect");
    assert!(store.several_values() && !store.media);
    let names: Vec<&str> = store
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    assert_eq!(names, ["issuer_id", "key_id", "private_key"]);

    // The description's own fields never stand in for the entry's, nor the
    // other way round.
    let other = answer("desktop_disconnected", |providers| {
        providers["openai"]["fields"] = providers["appstoreconnect"]["fields"].clone();
        providers["appstoreconnect"]
            .as_object_mut()
            .unwrap()
            .remove("fields");
    });
    for provider in ["openai", "appstoreconnect"] {
        assert_eq!(
            definition(provider, &other, &ask),
            definition(provider, &described, &ask),
            "{provider}"
        );
    }
}

#[test]
fn a_provider_connected_by_another_key_still_gets_the_form() {
    let connected = answer("desktop_connected", |_| {});
    assert!(definition("openai", &connected, &catalog("automatic")).is_some());
}

#[test]
fn no_form_without_a_key_provider_and_a_key_entry_that_has_an_id() {
    let described = answer("desktop_disconnected", |_| {});
    let entries = catalog("automatic");
    assert_eq!(key_definition("openai", None, &entries), None);
    assert_eq!(definition("cursor", &described, &entries), None);
    // The catalog lists a key entry for a provider that signs in by default.
    for mode in ["browser", "device", "future"] {
        let signs_in = answer("desktop_disconnected", |providers| {
            providers["openai"]["mode"] = json!(mode);
        });
        assert_eq!(definition("openai", &signs_in, &entries), None, "{mode}");
    }
    let mut without_key = entries.clone();
    without_key.retain(|entry| entry.id != "apikey:openai");
    assert_eq!(definition("openai", &described, &without_key), None);
    let mut without_id = entries;
    for entry in &mut without_id {
        if entry.id == "apikey:openai" {
            entry.id = String::new();
        }
    }
    assert_eq!(definition("openai", &described, &without_id), None);
}

#[test]
fn each_provider_is_asked_once_until_it_goes_or_the_connection_changes() {
    let mut services = Services::default();
    services.want(["openai", " ", "appstoreconnect", "openai"]);
    let first = services.next_read().unwrap();
    assert_eq!(first, ["appstoreconnect", "openai"]);
    assert_eq!(services.next_read(), None);

    services.answered(1, &first, answer("desktop_disconnected", |_| {}));
    assert_eq!(services.display_name("openai"), Some("OpenAI (API Key)"));
    services.want(["openai"]);
    assert_eq!(services.next_read(), None);
    services.want(["openai", "appstoreconnect"]);
    assert_eq!(services.next_read().unwrap(), ["appstoreconnect"]);

    services.link_changed();
    assert_eq!(services.described("openai"), None);
    assert_eq!(
        services.next_read().unwrap(),
        ["appstoreconnect", "openai"],
        "the providers still shown are asked about on the new connection"
    );

    let many: Vec<String> = (0..MOST_PROVIDERS + 1)
        .map(|n| format!("provider-{n:02}"))
        .collect();
    services.want(many.iter().map(String::as_str));
    assert_eq!(services.next_read().unwrap().len(), MOST_PROVIDERS);
    assert_eq!(services.next_read().unwrap().len(), 1);
    assert_eq!(services.next_read(), None);
}

#[test]
fn an_older_or_partial_answer_leaves_what_is_known() {
    let mut services = Services::default();
    let asked = ["openai".to_owned()];
    let named = |name: &str| {
        answer("desktop_disconnected", |providers| {
            providers["openai"]["display_name"] = json!(name);
        })
    };
    services.answered(2, &asked, named("Newer"));
    services.answered(1, &asked, named("Older"));
    assert_eq!(services.display_name("openai"), Some("Newer"));
    // An entry the app can't read is left out of the answer.
    let unreadable = answer("desktop_disconnected", |providers| {
        providers["openai"] = json!({"connected": "yes"});
    });
    services.answered(3, &asked, unreadable);
    assert_eq!(services.display_name("openai"), Some("Newer"));
    services.answered(4, &asked, named("  "));
    assert_eq!(services.display_name("openai"), None);
}
