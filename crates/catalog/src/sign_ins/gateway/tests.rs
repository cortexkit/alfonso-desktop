use serde_json::Value;

use super::*;
use crate::wire::connectors::decode_list;
use crate::wire::login::{GatewayKind, Vendor, decode_catalog};

fn choices() -> GatewayChoices {
    let sample: Value = serde_json::from_slice(fixture_bytes!(
        "vault-access-approval-vectors-v1.1/login-providers.gateway.json"
    ))
    .unwrap();
    decode_catalog(&serde_json::to_vec(&sample["body"]).unwrap())
        .unwrap()
        .gateway
        .unwrap()
}

fn draft<'a>(headers: Vec<&'a str>) -> GatewayDraft<'a> {
    GatewayDraft {
        kind: Kind::Named(0),
        key_header: "",
        key_sent: Scheme::Raw,
        address: " https://gateway.example.com/v1 ",
        vendor: Some("openai"),
        name: " acme ",
        has_key: true,
        headers,
    }
}

#[test]
fn the_gateway_picker_lists_the_vaults_kinds_then_other() {
    let choices = choices();
    assert_eq!(
        kind_names(&choices),
        ["LiteLLM", "Portkey", "Cloudflare AI Gateway", "Other"]
    );
    assert_eq!(kind_at(&choices, 2), Kind::Named(2));
    assert_eq!(kind_at(&choices, 3), Kind::Other);
    assert_eq!(vendor_name(Some(&choices), "alibaba"), "Qwen (Alibaba)");
    assert_eq!(vendor_name(Some(&choices), "future"), "future");
    assert_eq!(vendor_name(None, "openai"), "openai");
}

#[test]
fn a_complete_gateway_form_authorises_its_settings_without_its_secrets() {
    let choices = choices();
    let checked = draft(vec!["X-Acme-Tenant: value-SECRET", "  ", "x-b: 1"])
        .check(&choices)
        .unwrap();
    assert_eq!(
        checked,
        Checked {
            kind: Kind::Named(0),
            vendor: "openai".into(),
            name: "acme".into(),
            base_url: "https://gateway.example.com/v1".into(),
            auth_header: "authorization".into(),
            scheme: Scheme::Bearer,
            header_names: vec!["x-acme-tenant".into(), "x-b".into()],
        }
    );
    assert_eq!(checked.credential_id(), "apikey:openai-gw-acme");
    let operation = checked.operation();
    assert_eq!(operation.kind, "gateway.create");
    assert_eq!(operation.target, "apikey:openai-gw-acme");
    assert_eq!(
        serde_json::from_str::<Value>(&operation.choice).unwrap(),
        serde_json::json!({"base_url":"https://gateway.example.com/v1",
            "auth":{"header":"authorization","scheme":"bearer"},
            "header_names":["x-acme-tenant","x-b"]})
    );
    assert!(!operation.choice.contains("SECRET"));

    // Portkey sends the key as it is, in its own header.
    let portkey = GatewayDraft {
        kind: Kind::Named(1),
        ..draft(Vec::new())
    }
    .check(&choices)
    .unwrap();
    assert_eq!(
        (portkey.auth_header.as_str(), portkey.scheme),
        ("x-portkey-api-key", Scheme::Raw)
    );
    // Other sends it the way the person said.
    let other = GatewayDraft {
        kind: Kind::Other,
        key_header: " X-Api-Key ",
        key_sent: Scheme::Bearer,
        ..draft(Vec::new())
    }
    .check(&choices)
    .unwrap();
    assert_eq!(
        (other.auth_header.as_str(), other.scheme),
        ("x-api-key", Scheme::Bearer)
    );
}

#[test]
fn an_incomplete_gateway_form_names_its_first_empty_field() {
    let choices = choices();
    let cases: Vec<(GatewayDraft<'_>, Field)> = vec![
        (
            GatewayDraft {
                kind: Kind::Named(3),
                ..draft(Vec::new())
            },
            Field::Gateway,
        ),
        (
            GatewayDraft {
                kind: Kind::Other,
                key_header: " ",
                ..draft(Vec::new())
            },
            Field::KeyHeader,
        ),
        (
            GatewayDraft {
                kind: Kind::Other,
                key_header: "x-api-key",
                key_sent: Scheme::Unknown,
                ..draft(Vec::new())
            },
            Field::KeySent,
        ),
        (
            GatewayDraft {
                address: "  ",
                name: "",
                ..draft(Vec::new())
            },
            Field::Address,
        ),
        (
            GatewayDraft {
                vendor: None,
                ..draft(Vec::new())
            },
            Field::Models,
        ),
        (
            GatewayDraft {
                vendor: Some("future"),
                ..draft(Vec::new())
            },
            Field::Models,
        ),
        (
            GatewayDraft {
                name: " ",
                has_key: false,
                ..draft(Vec::new())
            },
            Field::Name,
        ),
        (
            GatewayDraft {
                has_key: false,
                ..draft(Vec::new())
            },
            Field::ApiKey,
        ),
        (draft(vec!["x-a: 1", "x-team"]), Field::Header(1)),
        (draft(vec!["x-a: 1", "X-A: 2"]), Field::Header(1)),
        (
            draft(vec![
                "a: 1", "b: 1", "c: 1", "d: 1", "e: 1", "f: 1", "g: 1", "h: 1", "i: 1",
            ]),
            Field::Headers,
        ),
    ];
    for (draft, field) in cases {
        assert_eq!(draft.check(&choices), Err(field));
    }
}

#[test]
fn a_plain_key_is_kept_under_its_service_and_label() {
    let plain = |service, label, has_key| PlainDraft {
        service,
        label,
        has_key,
    };
    assert_eq!(
        plain(" acme-search ", "", true).check(),
        Ok("acme-search".into())
    );
    assert_eq!(
        plain("acme-search", " work ", true).check(),
        Ok("acme-search:work".into())
    );
    assert_eq!(plain(" ", "work", false).check(), Err(Field::Service));
    assert_eq!(plain("acme-search", "", false).check(), Err(Field::ApiKey));
    let operation = plain_operation("acme-search:work");
    assert_eq!(
        (
            operation.kind,
            operation.target.as_str(),
            operation.choice.as_str()
        ),
        ("apikey.create", "apikey:acme-search:work", "Add the key")
    );
}

#[test]
fn each_refusal_points_at_its_field_and_says_what_to_change() {
    use KeyForm::{Gateway, Plain};

    let named = Kind::Named(0);
    for (refusal, form, kind, label, field) in [
        (
            Refusal::Setting(Rule::Auth),
            Gateway,
            Kind::Other,
            "",
            Some(Field::KeyHeader),
        ),
        (
            Refusal::Setting(Rule::Auth),
            Gateway,
            named,
            "",
            Some(Field::Gateway),
        ),
        (
            Refusal::Setting(Rule::BaseUrl),
            Gateway,
            named,
            "",
            Some(Field::Address),
        ),
        (
            Refusal::Setting(Rule::BaseUrlLength),
            Gateway,
            named,
            "",
            Some(Field::Address),
        ),
        (
            Refusal::Setting(Rule::BaseUrlPath),
            Gateway,
            named,
            "",
            Some(Field::Address),
        ),
        (
            Refusal::Setting(Rule::CredentialId),
            Gateway,
            named,
            "",
            Some(Field::Name),
        ),
        (
            Refusal::Setting(Rule::ProviderId),
            Gateway,
            named,
            "",
            Some(Field::Name),
        ),
        (
            Refusal::Setting(Rule::HeaderCount),
            Gateway,
            named,
            "",
            Some(Field::Headers),
        ),
        (
            Refusal::Setting(Rule::HeaderName),
            Gateway,
            named,
            "",
            Some(Field::Headers),
        ),
        (
            Refusal::Setting(Rule::HeaderValue),
            Gateway,
            named,
            "",
            Some(Field::Headers),
        ),
        (Refusal::Setting(Rule::Unknown), Gateway, named, "", None),
        (Refusal::EmptyKey, Gateway, named, "", Some(Field::ApiKey)),
        (Refusal::Exists, Gateway, named, "", Some(Field::Name)),
        (Refusal::InvalidParams, Gateway, named, "", None),
        (
            Refusal::EmptyKey,
            Plain,
            Kind::Other,
            "",
            Some(Field::ApiKey),
        ),
        (
            Refusal::Exists,
            Plain,
            Kind::Other,
            "",
            Some(Field::Service),
        ),
        (
            Refusal::Exists,
            Plain,
            Kind::Other,
            "work",
            Some(Field::Label),
        ),
        (
            Refusal::InvalidName,
            Plain,
            Kind::Other,
            "",
            Some(Field::Service),
        ),
        (
            Refusal::InvalidName,
            Plain,
            Kind::Other,
            "my work",
            Some(Field::Label),
        ),
        (
            Refusal::InvalidName,
            Plain,
            Kind::Other,
            "a:b",
            Some(Field::Label),
        ),
        (Refusal::InvalidParams, Plain, Kind::Other, "", None),
        (Refusal::Unknown, Plain, Kind::Other, "", None),
    ] {
        assert_eq!(
            refused_field(&refusal, form, kind, label),
            field,
            "{refusal:?} {form:?}"
        );
        let words = refusal_words(&refusal, form);
        assert!(words.ends_with('.'), "{words}");
    }
    assert_eq!(
        refusal_words(&Refusal::Setting(Rule::BaseUrlPath), Gateway),
        "The address must be the API’s root, such as https://llm.acme.example/v1, not a path that ends in /messages."
    );
    assert_eq!(
        refusal_words(&Refusal::EmptyKey, Plain),
        "Enter the API key."
    );
}

#[test]
fn a_gateways_name_given_as_a_plain_key_moves_to_the_gateway_form() {
    let choices = choices();
    assert_eq!(
        gateway_from_service(" openai-gw-acme ", &choices),
        (Some("openai"), "acme")
    );
    assert_eq!(
        gateway_from_service("future-gw-acme", &choices),
        (None, "future-gw-acme")
    );
    assert_eq!(gateway_from_service("acme", &choices), (None, "acme"));
}

#[test]
fn the_gateway_row_and_its_opened_facts_read_from_the_vaults_row() {
    let rows = decode_list(fixture_bytes!("connectors-v1/gateway.metadata.json")).unwrap();
    let choices = choices();
    assert_eq!(row_line(&rows[0], Some(&choices)), None);
    assert_eq!(
        row_line(&rows[1], Some(&choices)).as_deref(),
        Some("OpenAI models")
    );
    assert_eq!(crate::sign_ins::row_name(&rows[1]), "acme");
    assert_eq!(crate::sign_ins::row_name(&rows[0]), "OpenAI (API Key)");
    assert_eq!(
        crate::sign_ins::row_tile(&rows[1], &rows[1].name),
        crate::sign_ins::Tile::Gateway
    );
    assert_eq!(
        facts(&rows[1], Some(&choices)),
        Some(Facts {
            address: "https://gateway.example.com/v1".into(),
            key_sent: "In authorization, after Bearer".into(),
            headers: "x-acme-tenant".into(),
            models: "OpenAI’s, picked by hand".into(),
        })
    );
    let mut bare = rows[1].clone();
    let gateway = bare.gateway.as_mut().unwrap();
    gateway.header_names.clear();
    gateway.auth.scheme = Scheme::Raw;
    gateway.auth.header = "x-portkey-api-key".into();
    let facts = facts(&bare, None).unwrap();
    assert_eq!(
        (
            facts.key_sent.as_str(),
            facts.headers.as_str(),
            facts.models.as_str()
        ),
        (
            "In x-portkey-api-key, as it is",
            "None",
            "openai’s, picked by hand"
        )
    );
    // A gateway's settings can't be changed: its row offers only Remove….
    let buttons = crate::sign_ins::rows::row_buttons(&rows[1], true, None);
    assert_eq!(
        buttons
            .iter()
            .map(|button| button.label.as_ref())
            .collect::<Vec<_>>(),
        ["Remove…"]
    );
    let mut refused = rows[1].clone();
    refused.status.state = crate::wire::connectors::State::KeyRefused;
    assert_eq!(
        crate::sign_ins::rows::row_buttons(&refused, false, None),
        []
    );
}

#[test]
fn the_gateway_forms_models_line_takes_the_typed_name() {
    assert_eq!(
        models_note("acme", "Anthropic"),
        "You can pick acme’s Anthropic models by hand. Routing won’t pick them automatically unless you allow it in Settings."
    );
    assert!(
        models_note(" ", "Anthropic").starts_with("You can pick the gateway’s Anthropic models")
    );
}

#[test]
fn a_vendor_without_gateway_models_is_named_as_the_vault_names_it() {
    let choices = choices();
    assert_eq!(
        no_models_hint(vendor_name(Some(&choices), "openai")),
        "No model uses a gateway for OpenAI yet. You can save the key, but it has no effect until the model list supports it."
    );
    assert_eq!(
        saved_without_models(vendor_name(Some(&choices), "xai")),
        "Saved. No model uses a gateway for xAI yet, so it has no effect until the model list supports it."
    );
    let room = no_models_room(&choices).chars().count();
    for vendor in &choices.vendors {
        assert!(no_models_hint(&vendor.name).chars().count() <= room);
    }
}

#[test]
fn the_gateway_picker_ends_with_other_however_many_kinds_the_vault_names() {
    let choices = GatewayChoices {
        kinds: vec![GatewayKind {
            name: "LiteLLM".into(),
            auth_header: "authorization".into(),
            auth_scheme: Scheme::Bearer,
        }],
        vendors: vec![Vendor {
            id: "anthropic".into(),
            name: "Anthropic".into(),
        }],
    };
    assert_eq!(kind_names(&choices), ["LiteLLM", "Other"]);
}
