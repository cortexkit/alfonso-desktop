use serde_json::{Value, json};
use subc_protocol::RouteTarget;

use super::*;

fn samples() -> Value {
    serde_json::from_slice(fixture_bytes!(
        "desktop-vault-actions-v1/desktop-key-create.json"
    ))
    .unwrap()
}

fn body(sample: &Value) -> Vec<u8> {
    assert_eq!(sample["frame"], "Response", "{sample}");
    serde_json::to_vec(&sample["body"]).unwrap()
}

fn sent(request: KeyRequest) -> Value {
    let (target, _, body) = request;
    assert_eq!(
        target,
        RouteTarget::ManagementSurface {
            module_id: "claustrum".into()
        }
    );
    assert_eq!(body.0.len(), body.0.capacity(), "the buffer never grew");
    assert_eq!(format!("{body:?}"), "KeyBody([redacted])");
    serde_json::from_slice(body.as_ref()).unwrap()
}

#[test]
fn gateway_create_sends_the_contracts_closed_object_with_the_headers_by_name() {
    // The samples record replies only. Credential Vault's wire contract
    // § 20 (https://github.com/cortexkit/claustrum, docs/wire-contract-v1.md)
    // gives the request: every member required, `headers` `{}` when
    // there are none, and the method on the trusted desktop route itself,
    // not inside `operator.op`. These settings are the sampled gateway row's.
    let params = GatewayParams {
        vendor: "openai",
        name: " acme ",
        base_url: "https://gateway.example.com/v1 ",
        auth_header: "Authorization",
        scheme: Scheme::Bearer,
    };
    let headers = [
        KeyText::new("X-Acme-Tenant: tenant-SECRET \"\\".into()),
        KeyText::new("   ".into()),
    ];
    let key = KeyText::new("sk-SECRET \"\\\n".into());
    assert_eq!(
        sent(gateway_request(params, &headers, key)),
        json!({"method":"gateway.create", "params":{
            "vendor":"openai", "name":"acme", "base_url":"https://gateway.example.com/v1",
            "auth":{"header":"authorization", "scheme":"bearer"},
            "headers":{"x-acme-tenant":"tenant-SECRET \"\\"},
            "key":"sk-SECRET \"\\\n"
        }})
    );
    let raw = GatewayParams {
        scheme: Scheme::Raw,
        ..params
    };
    assert_eq!(
        sent(gateway_request(raw, &[], KeyText::new("k".into())))["params"]["headers"],
        json!({})
    );
    assert_eq!(
        sent(gateway_request(raw, &[], KeyText::new("k".into())))["params"]["auth"]["scheme"],
        "raw"
    );
}

#[test]
fn apikey_create_sends_the_name_and_the_key_alone() {
    // Wire contract § 20: `apikey.create {name, key}`.
    for name in ["unlisted-service", "unlisted-service:work"] {
        assert_eq!(
            sent(apikey_request(name, KeyText::new("SECRET".into()), None)),
            json!({"method":"apikey.create", "params":{"name":name, "key":"SECRET"}})
        );
    }
}

fn safety_samples() -> Value {
    serde_json::from_slice(fixture_bytes!(
        "vault-safety-settings-v1/vault-safety-settings.json"
    ))
    .unwrap()
}

#[test]
fn apikey_create_sends_the_recorded_media_answer_and_reads_a_dropped_group() {
    let samples = safety_samples();
    for (case, media) in [("media_true", true), ("media_false", false)] {
        let sample = &samples["apikey.create"][case];
        let params = &sample["params"];
        assert_eq!(
            sent(apikey_request(
                params["name"].as_str().unwrap(),
                KeyText::new(params["key"].as_str().unwrap().into()),
                Some(media),
            )),
            json!({"method":"apikey.create", "params":params})
        );
        let live = body(&sample["reply"]);
        let bare = serde_json::to_vec(&sample["reply"]["body"]["result"]).unwrap();
        for reply in [live, bare] {
            assert_eq!(
                decode_created(&reply),
                Ok(Created {
                    id: format!("apikey:{}", params["name"].as_str().unwrap()),
                    incarnation: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
                    media_dropped: !media,
                    no_gateway_model: false,
                }),
                "{case}"
            );
        }
    }
    // A flag this app can't read leaves the saved key's answer readable.
    assert_eq!(
        decode_created(br#"{"result":{"id":"apikey:a","incarnation":"b","media_dropped":"yes"}}"#)
            .map(|created| created.media_dropped),
        Ok(false)
    );
}

/// The recorded answers come from a vault that doesn't send the member yet,
/// so it is added to the recorded success here.
#[test]
fn a_saved_gateway_says_when_no_model_can_use_it() {
    let recorded = &samples()["gateway.create"]["success"]["body"]["result"];
    let read = |coverage: Option<Value>| {
        let mut result = recorded.clone();
        if let Some(coverage) = coverage {
            result["gateway_model_coverage"] = coverage;
        }
        let bare = serde_json::to_vec(&result).unwrap();
        let live = serde_json::to_vec(&json!({"result": result})).unwrap();
        [live, bare].map(|reply| {
            let created = decode_created(&reply).expect("the key was saved");
            assert_eq!(created.id, "apikey:openai-gw-acme");
            created.no_gateway_model
        })
    };
    assert_eq!(read(Some(json!("none"))), [true, true]);
    for other in [None, Some(json!("some")), Some(json!(null)), Some(json!(1))] {
        assert_eq!(read(other.clone()), [false, false], "{other:?}");
    }
}

#[test]
fn every_sampled_gateway_answer_decodes() {
    let samples = samples();
    let gateway = &samples["gateway.create"];
    assert_eq!(
        decode_created(&body(&gateway["success"])),
        Ok(Created {
            id: "apikey:openai-gw-acme".into(),
            incarnation: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
            media_dropped: false,
            no_gateway_model: false,
        })
    );
    let rules = gateway["invalid_gateway_settings"].as_object().unwrap();
    assert_eq!(rules.len(), 9);
    for (name, sample) in rules {
        let rule = match name.as_str() {
            "auth" => Rule::Auth,
            "base_url" => Rule::BaseUrl,
            "base_url_length" => Rule::BaseUrlLength,
            "base_url_path" => Rule::BaseUrlPath,
            "credential_id" => Rule::CredentialId,
            "header_count" => Rule::HeaderCount,
            "header_name" => Rule::HeaderName,
            "header_value" => Rule::HeaderValue,
            "provider_id" => Rule::ProviderId,
            other => panic!("an unknown sampled rule {other}"),
        };
        assert_eq!(
            decode_created(&body(sample)),
            Err(Failure::Refused(Refusal::Setting(rule))),
            "{name}"
        );
    }
    for (case, refusal) in [
        ("empty_key", Refusal::EmptyKey),
        ("exists", Refusal::Exists),
        ("invalid_params", Refusal::InvalidParams),
    ] {
        assert_eq!(
            decode_created(&body(&gateway[case])),
            Err(Failure::Refused(refusal)),
            "{case}"
        );
    }
    // A rule a later vault adds still refuses, pointing at no field.
    assert_eq!(
        decode_created(
            br#"{"result":{"error":{"code":"invalid_gateway_settings","rule":"future"}}}"#
        ),
        Err(Failure::Refused(Refusal::Setting(Rule::Unknown)))
    );
}

#[test]
fn remote_key_public_recording() {
    let sample: Value = serde_json::from_slice(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/mcp-remote-key-v1/mcp-remote-key.json"
    )))
    .unwrap();
    let create = &sample["apikey.create"];
    let got = decode_created(&body(&create["reply"])).unwrap();
    assert_eq!(
        got.id,
        format!("apikey:{}", create["name"].as_str().unwrap())
    );
    let rows = crate::wire::connectors::decode_list(&body(&sample["connectors.list"])).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, got.id);
    assert_eq!(rows[0].incarnation, got.incarnation);
    assert_eq!(rows[0].label.as_deref(), Some("example.com-0123abcd"));
    assert_eq!(
        decode_created(&body(&create["exists"])),
        Err(Failure::Refused(Refusal::Exists))
    );
    let cases = create["refusals"].as_object().unwrap();
    assert_eq!(cases.len(), 5);
    for row in cases.values() {
        assert_eq!(
            decode_created(&body(&row["reply"])),
            Err(Failure::Refused(Refusal::InvalidName))
        );
    }
}

#[test]
fn every_sampled_named_key_answer_decodes() {
    let samples = samples();
    let named = &samples["apikey.create"];
    for (case, id) in [
        ("success", "apikey:unlisted-service"),
        ("success_with_label", "apikey:unlisted-service:work"),
    ] {
        assert_eq!(
            decode_created(&body(&named[case])).map(|created| created.id),
            Ok(id.into()),
            "{case}"
        );
    }
    for (case, refusal) in [
        (
            "catalog_provider",
            Refusal::CatalogProvider {
                login_id: Some("apikey:openai".into()),
            },
        ),
        ("empty_key", Refusal::EmptyKey),
        ("exists", Refusal::Exists),
        ("gateway_name", Refusal::GatewayName),
        ("invalid_name", Refusal::InvalidName),
        ("invalid_params", Refusal::InvalidParams),
    ] {
        assert_eq!(
            decode_created(&body(&named[case])),
            Err(Failure::Refused(refusal)),
            "{case}"
        );
    }
    // The vault's live reply and the bare reply inside it read the same.
    let bare = serde_json::to_vec(&named["success"]["body"]["result"]).unwrap();
    assert_eq!(
        decode_created(&bare).map(|created| created.id),
        Ok("apikey:unlisted-service".into())
    );
    assert_eq!(
        decode_created(br#"{"result":{}}"#),
        Err(Failure::Unreadable)
    );
}

#[test]
fn the_route_refuses_an_unstamped_caller_before_either_operation() {
    // An Error frame never reaches the decoder: the connection hands it back
    // as a call error, which the state words without sending again.
    let samples = samples();
    for operation in ["gateway.create", "apikey.create"] {
        let unstamped = &samples[operation]["unstamped"];
        assert_eq!(unstamped["frame"], "Error");
        assert_eq!(unstamped["body"]["code"], "operator_carrier_required");
    }
}

#[test]
fn the_named_keys_inventory_rows_are_plain_private_keys() {
    let samples = samples();
    let rows = crate::wire::connectors::decode_list(&body(&samples["apikey.create"]["inventory"]))
        .unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| (row.id.as_str(), row.name.as_str(), row.gateway.is_none()))
            .collect::<Vec<_>>(),
        [
            ("apikey:unlisted-service", "apikey:unlisted-service", true),
            (
                "apikey:unlisted-service:work",
                "apikey:unlisted-service:work",
                true
            ),
        ]
    );
    assert!(rows.iter().all(|row| row.category.is_none()));
}

#[test]
fn a_header_row_splits_at_its_first_colon() {
    assert_eq!(header("x-team: research"), Some(("x-team", "research")));
    assert_eq!(
        header(" x-url :https://a.example:8443 "),
        Some(("x-url", "https://a.example:8443"))
    );
    assert_eq!(header("x-team"), None);
    assert_eq!(header(": value"), None);
    assert_eq!(header("x-team:  "), None);
}

fn token_samples() -> Value {
    serde_json::from_slice(fixture_bytes!("token-key-v1/desktop-key.json")).unwrap()
}

/// `key.create` sends each value under the field name `login.providers`
/// lists for the provider, the label only when one was typed, and the
/// install card's reference. The samples record replies only; the members
/// are the vault's contract for the call.
#[test]
fn key_create_sends_the_listed_fields_and_the_cards_reference() {
    let samples = token_samples();
    let listed: Vec<String> = samples["login.providers_row"]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|field| field["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(listed, ["issuer_id", "key_id", "private_key"]);
    let values = |pem: &str| {
        vec![
            ("issuer_id".to_string(), KeyText::new("ISSUER".into())),
            ("key_id".to_string(), KeyText::new("KEY123".into())),
            ("private_key".to_string(), KeyText::new(pem.into())),
        ]
    };
    let pem = "-----BEGIN PRIVATE KEY-----\nSECRET\n-----END PRIVATE KEY-----\n";
    assert_eq!(
        sent(fields_request(
            "appstoreconnect",
            Some(" work "),
            &values(pem),
            Destination::Install("install-card:01"),
            None,
        )),
        json!({"method": "key.create", "params": {
            "provider": "appstoreconnect",
            "label": "work",
            "fields": {"issuer_id": "ISSUER", "key_id": "KEY123", "private_key": pem},
            "connect_ref": "install-card:01",
        }})
    );
    let unlabelled = sent(fields_request(
        "appstoreconnect",
        Some("  "),
        &values(pem),
        Destination::Install("install-card:01"),
        None,
    ));
    assert!(unlabelled["params"].get("label").is_none());
    assert!(unlabelled["params"].get("replace").is_none());
    assert!(unlabelled["params"].get("media").is_none());
    // Wire contract, `key.create`: the optional boolean `media`
    // is the same answer `apikey.create` takes; no sample records it.
    for media in [true, false] {
        let answered = sent(fields_request(
            "appstoreconnect",
            None,
            &values(pem),
            Destination::Install("install-card:01"),
            Some(media),
        ));
        assert_eq!(answered["params"]["media"], media);
    }
    // A key added from Sign-ins & keys on its own has no card: the
    // reference is left out entirely, never sent empty or as null, and the
    // request never asks to replace a key the vault already has.
    let alone = sent(fields_request(
        "appstoreconnect",
        Some("work"),
        &values(pem),
        Destination::Standalone,
        None,
    ));
    assert_eq!(
        alone,
        json!({"method": "key.create", "params": {
            "provider": "appstoreconnect",
            "label": "work",
            "fields": {"issuer_id": "ISSUER", "key_id": "KEY123", "private_key": pem},
        }})
    );
}

/// The connection card samples record `key.create` with its reference and
/// a no to voice and media, as App Store Connect's form sends it. The reply
/// has no `media_dropped`: no token key serves voice and media by default,
/// so there was nothing to leave out.
#[test]
fn key_create_sends_the_recorded_media_answer_with_the_cards_reference() {
    let samples: Value =
        serde_json::from_slice(fixture_bytes!("connect-media-v1/connect-media.json")).unwrap();
    let sample = &samples["key.create"]["media_false"];
    let params = &sample["params"];
    let values: Vec<(String, KeyText)> = params["fields"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, value)| (name.clone(), KeyText::new(value.as_str().unwrap().into())))
        .collect();
    assert_eq!(
        sent(fields_request(
            "appstoreconnect",
            Some(""),
            &values,
            Destination::Install(params["connect_ref"].as_str().unwrap()),
            Some(false),
        )),
        json!({"method": "key.create", "params": params})
    );
    let live = body(&sample["reply"]);
    let bare = serde_json::to_vec(&sample["reply"]["body"]["result"]).unwrap();
    for reply in [live, bare] {
        assert_eq!(
            decode_created(&reply),
            Ok(Created {
                id: "tokenkey:appstoreconnect".into(),
                incarnation: "<incarnation>".into(),
                media_dropped: false,
                no_gateway_model: false,
            })
        );
    }
}

#[test]
fn every_recorded_key_create_reply_decodes() {
    let samples = token_samples();
    let cases = &samples["key.create"];
    for (case, id) in [
        ("create", "tokenkey:appstoreconnect"),
        ("create_labelled", "tokenkey:appstoreconnect:work"),
        ("replace", "tokenkey:appstoreconnect"),
    ] {
        assert_eq!(
            decode_created(&body(&cases[case])).unwrap().id,
            id,
            "{case}"
        );
    }
    for (case, refusal) in [
        ("exists", Refusal::Exists),
        ("extra_field", Refusal::InvalidFields),
        ("missing_field", Refusal::InvalidFields),
        ("invalid_field_type", Refusal::InvalidField("key_id".into())),
        (
            "invalid_issuer_id",
            Refusal::InvalidField("issuer_id".into()),
        ),
        ("invalid_key_id", Refusal::InvalidField("key_id".into())),
        ("invalid_pem", Refusal::InvalidField("private_key".into())),
        ("oversized_pem", Refusal::InvalidField("private_key".into())),
        ("sec1_pem", Refusal::InvalidField("private_key".into())),
        ("not_found", Refusal::NotFound),
        ("replace_with_connect_ref", Refusal::InvalidParams),
        ("unexpected_member", Refusal::InvalidParams),
        ("sign_in_provider", Refusal::WrongProviderMode),
        ("single_field_provider", Refusal::WrongProviderMode),
        ("unknown_provider", Refusal::UnknownProvider),
    ] {
        assert_eq!(
            decode_created(&body(&cases[case])),
            Err(Failure::Refused(refusal)),
            "{case}"
        );
    }
    // The untrusted route answers with an Error frame, a call error.
    assert_eq!(cases["unstamped"]["frame"], "Error");
    let every: Vec<&String> = cases.as_object().unwrap().keys().collect();
    assert_eq!(every.len(), 19, "every recorded case is read above");
}

fn own_client_cases() -> Value {
    serde_json::from_slice(fixture_bytes!("own-client-start-v1/cases.json")).unwrap()
}

/// A catalog entry for a new browser sign-in with the person's own app. The
/// recorded starts use a labelled id the shipped catalog doesn't list, so the
/// tests stand in an entry under exactly that id.
fn own_entry(provider: &str, id: &str) -> Provider {
    Provider {
        id: id.into(),
        provider: provider.into(),
        display_name: "Synthetic".into(),
        mode: ProviderMode::Browser,
        client: Client::Own,
        device_option: false,
        account_id: AccountId::None,
        resource_required: false,
        fields: Vec::new(),
        media_choice: false,
        warning: None,
        key_url: None,
        note: None,
    }
}

fn card_need(provider: &str) -> Need {
    Need {
        provider: provider.into(),
        connect_ref: "catalog-connect".into(),
        resource: None,
    }
}

fn own_service() -> crate::wire::connect::Service {
    crate::wire::connect::Service {
        connected: false,
        display_name: "Synthetic".into(),
        mode: ProviderMode::Browser,
        client: Client::Own,
        fields: Vec::new(),
        key_url: None,
        note: None,
    }
}

fn described(entries: Vec<(&str, Described)>) -> Answer {
    Answer {
        providers: entries
            .into_iter()
            .map(|(provider, entry)| (provider.to_owned(), entry))
            .collect(),
        resources: Default::default(),
    }
}

/// Both scoped providers described as browser sign-ins with the person's own
/// app, as the recorded `connect.describe` answers.
fn own_described() -> Answer {
    described(vec![
        ("google-workspace", Described::Known(own_service())),
        ("slack", Described::Known(own_service())),
    ])
}

fn text(value: &str) -> Option<KeyText> {
    Some(KeyText::new(value.into()))
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_str().unwrap().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// A new sign-in for an install card's need, built from these inputs.
fn connect_new<'a>(
    need: &'a Need,
    entry: &'a Provider,
    described: &'a Answer,
    scopes: &'a [String],
    client_id: Option<KeyText>,
    client_secret: Option<KeyText>,
) -> Result<KeyRequest, PersonalRefusal> {
    personal_request(Personal::ConnectNew {
        need,
        entry,
        described,
        scopes,
        client_id,
        client_secret,
    })
}

fn sent_personal(request: Result<KeyRequest, PersonalRefusal>) -> Value {
    let sent = sent(request.expect("the request builds"));
    for member in [
        "connect_ref",
        "device",
        "resource",
        "account_id",
        "items",
        "media",
        "fields",
    ] {
        assert!(sent["params"].get(member).is_none(), "{member}: {sent}");
    }
    sent
}

/// Every recorded accepted start is built exactly, method and parameters,
/// from the reviewed inputs alone: the two new sign-ins with both app values
/// (the recording's secret is the literal placeholder, passed as the secret),
/// and the four replacements with none.
#[test]
fn personal_starts_send_the_recorded_parameters() {
    let cases = own_client_cases();
    let described = own_described();
    for (case, provider) in [
        ("google-workspace_new_id", "google-workspace"),
        ("slack_new_id", "slack"),
    ] {
        let params = &cases["cases"][case]["request"]["params"];
        assert_eq!(params["client_secret"], "<client-secret>");
        let need = card_need(provider);
        let entry = own_entry(provider, params["id"].as_str().unwrap());
        let scopes = strings(&params["scopes"]);
        assert_eq!(
            sent_personal(connect_new(
                &need,
                &entry,
                &described,
                &scopes,
                text(params["client_id"].as_str().unwrap()),
                text(params["client_secret"].as_str().unwrap()),
            )),
            json!({"method": "login.start", "params": params}),
            "{case}"
        );
    }
    for (case, provider) in [
        ("google-workspace_replace_reuse", "google-workspace"),
        ("google-workspace_scope_not_granted", "google-workspace"),
        ("slack_replace_reuse", "slack"),
        ("slack_missing_scope", "slack"),
    ] {
        let params = &cases["cases"][case]["request"]["params"];
        let need = card_need(provider);
        let scopes = strings(&params["scopes"]);
        let sent = sent_personal(personal_request(Personal::ConnectReplace {
            need: &need,
            described: &described,
            id: params["id"].as_str().unwrap(),
            scopes: &scopes,
        }));
        assert_eq!(
            sent,
            json!({"method": "login.start", "params": params}),
            "{case}"
        );
        assert!(sent["params"].get("client_id").is_none(), "{case}");
        assert!(sent["params"].get("client_secret").is_none(), "{case}");
    }
}

/// A Google Workspace sign-in added on its own asks for no permissions: the
/// vault adds the identity ones. No recording covers it; the members are the
/// vault's contract for a new start.
#[test]
fn a_personal_google_add_sends_no_scopes_under_the_entrys_id() {
    let entry = own_entry("google-workspace", "oauth:google-workspace");
    assert_eq!(
        sent_personal(personal_request(Personal::AddNew {
            entry: &entry,
            label: None,
            client_id: text("synthetic-workspace-client"),
            client_secret: text("<client-secret>"),
        })),
        json!({"method": "login.start", "params": {
            "provider": "google-workspace",
            "replace": false,
            "id": "oauth:google-workspace",
            "scopes": [],
            "client_id": "synthetic-workspace-client",
            "client_secret": "<client-secret>",
        }})
    );
    // Slack, or anything else, is never added on its own.
    for provider in ["slack", "anthropic"] {
        let entry = own_entry(provider, &format!("oauth:{provider}"));
        assert_eq!(
            personal_request(Personal::AddNew {
                entry: &entry,
                label: None,
                client_id: text("synthetic-client"),
                client_secret: text("<client-secret>"),
            })
            .err(),
            Some(PersonalRefusal::Provider),
            "{provider}"
        );
    }
}

/// The seven recorded inputs the vault refuses are never sent. An install
/// reference can't be given at all: the need's reference never reaches the
/// body. Client values on a provider without its own app, or a start missing
/// either value, are refused before encoding.
#[test]
fn the_recorded_refused_starts_are_refused_or_cannot_be_built() {
    let cases = own_client_cases();
    let described = own_described();

    let anthropic = &cases["cases"]["anthropic_client_fields"]["request"]["params"];
    let mut entry = own_entry("anthropic", anthropic["id"].as_str().unwrap());
    // The shipped catalog lists Claude's browser sign-in with no client.
    entry.client = Client::Unspecified;
    for entry in [entry.clone(), own_entry("anthropic", "oauth:anthropic")] {
        assert_eq!(
            personal_request(Personal::AddNew {
                entry: &entry,
                label: None,
                client_id: text(anthropic["client_id"].as_str().unwrap()),
                client_secret: text(anthropic["client_secret"].as_str().unwrap()),
            })
            .err(),
            Some(PersonalRefusal::Provider)
        );
    }
    let need = card_need("anthropic");
    let anthropic_described = described_with("anthropic", Described::Known(own_service()));
    assert_eq!(
        connect_new(
            &need,
            &own_entry("anthropic", "oauth:anthropic"),
            &anthropic_described,
            &["scope".to_owned()],
            text("synthetic-anthropic-client"),
            text("<client-secret>"),
        )
        .err(),
        Some(PersonalRefusal::Provider)
    );

    for provider in ["google-workspace", "slack"] {
        let reference = &cases["cases"][format!("{provider}_connect_ref")]["request"]["params"];
        let need = Need {
            connect_ref: reference["connect_ref"].as_str().unwrap().into(),
            ..card_need(provider)
        };
        let entry = own_entry(provider, reference["id"].as_str().unwrap());
        let scopes = strings(&reference["scopes"]);
        let mut without = reference.clone();
        without.as_object_mut().unwrap().remove("connect_ref");
        assert_eq!(
            sent_personal(connect_new(
                &need,
                &entry,
                &described,
                &scopes,
                text(reference["client_id"].as_str().unwrap()),
                text(reference["client_secret"].as_str().unwrap()),
            )),
            json!({"method": "login.start", "params": without}),
            "{provider}"
        );

        let bare =
            &cases["cases"][format!("{provider}_new_id_without_client")]["request"]["params"];
        let entry = own_entry(provider, bare["id"].as_str().unwrap());
        let scopes = strings(&bare["scopes"]);
        assert_eq!(
            connect_new(&need, &entry, &described, &scopes, None, None).err(),
            Some(PersonalRefusal::MissingClientId),
            "{provider}"
        );

        // The partial recordings also leave out `scopes`, which a card's
        // sign-in always has; with the reviewed scopes the missing secret
        // alone is refused.
        let partial = &cases["cases"][format!("{provider}_partial_client")]["request"]["params"];
        let entry = own_entry(provider, partial["id"].as_str().unwrap());
        let id = || text(partial["client_id"].as_str().unwrap());
        assert_eq!(
            connect_new(
                &need,
                &entry,
                &described,
                &strings(&partial["scopes"]),
                id(),
                None
            )
            .err(),
            Some(PersonalRefusal::NoScopes),
            "{provider}"
        );
        assert_eq!(
            connect_new(&need, &entry, &described, &scopes, id(), None).err(),
            Some(PersonalRefusal::MissingClientSecret),
            "{provider}"
        );
    }
}

fn described_with(provider: &str, entry: Described) -> Answer {
    described(vec![(provider, entry)])
}

/// Against an otherwise valid new Connect start, each app value missing and
/// each blank is refused on its own.
#[test]
fn a_new_personal_start_needs_both_app_values() {
    let described = own_described();
    let scopes = ["scope".to_owned()];
    for provider in PERSONAL_PROVIDERS {
        let need = card_need(provider);
        let entry = own_entry(provider, &format!("oauth:{provider}"));
        for (client_id, client_secret, refusal) in [
            (
                None,
                text("<client-secret>"),
                PersonalRefusal::MissingClientId,
            ),
            (text("client"), None, PersonalRefusal::MissingClientSecret),
            (
                text(" \t\n"),
                text("<client-secret>"),
                PersonalRefusal::BlankClientId,
            ),
            (text("client"), text(""), PersonalRefusal::BlankClientSecret),
            (
                text("client"),
                text("   "),
                PersonalRefusal::BlankClientSecret,
            ),
        ] {
            assert_eq!(
                connect_new(&need, &entry, &described, &scopes, client_id, client_secret).err(),
                Some(refusal),
                "{provider}"
            );
        }
        assert!(
            connect_new(
                &need,
                &entry,
                &described,
                &scopes,
                text("client"),
                text("<client-secret>")
            )
            .is_ok()
        );
    }
    // A Google Workspace sign-in added on its own needs them too.
    let entry = own_entry("google-workspace", "oauth:google-workspace");
    for (client_id, client_secret, refusal) in [
        (None, text("s"), PersonalRefusal::MissingClientId),
        (text("c"), None, PersonalRefusal::MissingClientSecret),
        (text(" "), text("s"), PersonalRefusal::BlankClientId),
        (text("c"), text(" "), PersonalRefusal::BlankClientSecret),
    ] {
        assert_eq!(
            personal_request(Personal::AddNew {
                entry: &entry,
                label: None,
                client_id,
                client_secret,
            })
            .err(),
            Some(refusal)
        );
    }
}

/// The recorded client mismatches replace an account with a different app
/// and no permissions. A replacement has no place for app values, and with
/// no permissions it is refused.
#[test]
fn the_recorded_client_mismatch_starts_cannot_be_built() {
    let cases = own_client_cases();
    let described = own_described();
    for (case, provider) in [
        ("google-workspace_client_mismatch", "google-workspace"),
        ("slack_different_client", "slack"),
    ] {
        let params = &cases["cases"][case]["request"]["params"];
        assert!(params.get("client_id").is_some(), "{case}");
        let need = card_need(provider);
        assert_eq!(
            personal_request(Personal::ConnectReplace {
                need: &need,
                described: &described,
                id: params["id"].as_str().unwrap(),
                scopes: &strings(&params["scopes"]),
            })
            .err(),
            Some(PersonalRefusal::NoScopes),
            "{case}"
        );
    }
}

/// One field of an otherwise eligible catalog entry made ineligible.
type EntryChange = fn(&mut Provider);

/// A new entry must be the requested provider's browser sign-in with the
/// person's own app, needing nothing else, under an id. Each field is
/// checked on its own.
#[test]
fn a_new_personal_start_takes_only_an_eligible_entry() {
    let described = own_described();
    let scopes = ["scope".to_owned()];
    let need = card_need("slack");
    let base = own_entry("slack", "oauth:slack");
    let changes: [(EntryChange, PersonalRefusal); 10] = [
        (
            |entry| entry.provider = "google-workspace".into(),
            PersonalRefusal::Provider,
        ),
        (
            |entry| entry.client = Client::Unspecified,
            PersonalRefusal::EntryClient,
        ),
        (
            |entry| entry.mode = ProviderMode::Device,
            PersonalRefusal::EntryMode,
        ),
        (
            |entry| entry.mode = ProviderMode::Unknown,
            PersonalRefusal::EntryMode,
        ),
        (
            |entry| entry.account_id = AccountId::Required,
            PersonalRefusal::EntryAccountId,
        ),
        (
            |entry| entry.account_id = AccountId::Unknown,
            PersonalRefusal::EntryAccountId,
        ),
        (
            |entry| entry.resource_required = true,
            PersonalRefusal::EntryResource,
        ),
        (
            |entry| {
                entry.fields = vec![crate::wire::connect::Field {
                    name: "token".into(),
                    label: "Token".into(),
                    kind: crate::wire::connect::FieldKind::Text,
                    max_bytes: 64,
                }]
            },
            PersonalRefusal::EntryFields,
        ),
        (|entry| entry.id.clear(), PersonalRefusal::EntryId),
        (
            |entry| entry.provider = "Slack".into(),
            PersonalRefusal::Provider,
        ),
    ];
    for (change, refusal) in changes {
        let mut entry = base.clone();
        change(&mut entry);
        assert_eq!(
            connect_new(
                &need,
                &entry,
                &described,
                &scopes,
                text("client"),
                text("<client-secret>"),
            )
            .err(),
            Some(refusal),
            "{entry:?}"
        );
    }
    // A device option on an otherwise eligible entry changes nothing sent.
    let device = Provider {
        device_option: true,
        ..base.clone()
    };
    assert!(
        connect_new(
            &need,
            &device,
            &described,
            &scopes,
            text("client"),
            text("<client-secret>"),
        )
        .is_ok()
    );
}

/// The service must be described under exactly the requested provider's
/// key, as a browser sign-in with the person's own app. A service under
/// another key, however alike, is never used in its place, and neither a
/// per-address nor an unknown provider is one.
#[test]
fn a_scoped_personal_start_takes_only_the_keyed_eligible_service() {
    let scopes = ["scope".to_owned()];
    let need = card_need("google-workspace");
    let entry = own_entry("google-workspace", "oauth:google-workspace");
    let metadata = crate::wire::connect::Metadata {
        display_name: "Google Workspace".into(),
        mode: ProviderMode::Browser,
    };
    let service = |change: fn(&mut crate::wire::connect::Service)| {
        let mut service = own_service();
        change(&mut service);
        Described::Known(service)
    };
    let answers = [
        (described(vec![]), PersonalRefusal::ServiceMissing),
        (
            described_with("slack", Described::Known(own_service())),
            PersonalRefusal::ServiceMissing,
        ),
        (
            described_with("Google-Workspace", Described::Known(own_service())),
            PersonalRefusal::ServiceMissing,
        ),
        (
            described_with("google-workspace", Described::PerAddress(metadata)),
            PersonalRefusal::ServiceNotKnown,
        ),
        (
            described_with("google-workspace", Described::Unknown),
            PersonalRefusal::ServiceNotKnown,
        ),
        (
            described_with(
                "google-workspace",
                service(|service| service.client = Client::Unspecified),
            ),
            PersonalRefusal::ServiceClient,
        ),
        (
            described_with(
                "google-workspace",
                service(|service| service.mode = ProviderMode::Key),
            ),
            PersonalRefusal::ServiceMode,
        ),
        (
            described_with(
                "google-workspace",
                service(|service| {
                    service.fields = vec![crate::wire::connect::Field {
                        name: "token".into(),
                        label: "Token".into(),
                        kind: crate::wire::connect::FieldKind::Text,
                        max_bytes: 64,
                    }]
                }),
            ),
            PersonalRefusal::ServiceFields,
        ),
    ];
    for (answer, refusal) in answers {
        assert_eq!(
            connect_new(
                &need,
                &entry,
                &answer,
                &scopes,
                text("client"),
                text("<client-secret>"),
            )
            .err(),
            Some(refusal),
            "{answer:?}"
        );
        assert_eq!(
            personal_request(Personal::ConnectReplace {
                need: &need,
                described: &answer,
                id: "oauth:google-workspace:work",
                scopes: &scopes,
            })
            .err(),
            Some(refusal),
            "{answer:?}"
        );
    }
    // Whether the provider is already connected, or what it is called,
    // decides nothing.
    let connected = described_with(
        "google-workspace",
        service(|service| {
            service.connected = true;
            service.display_name = "Slack".into();
        }),
    );
    assert!(
        connect_new(
            &need,
            &entry,
            &connected,
            &scopes,
            text("client"),
            text("<client-secret>"),
        )
        .is_ok()
    );
}

/// A need for a server address, or for a provider no personal app signs in
/// to, is refused, never stripped down to its provider.
#[test]
fn a_personal_start_refuses_an_unsuitable_need() {
    let described = own_described();
    let scopes = ["scope".to_owned()];
    let entry = own_entry("slack", "oauth:slack");
    let addressed = Need {
        resource: Some("https://mcp.example.test/mcp".into()),
        ..card_need("slack")
    };
    assert_eq!(
        connect_new(
            &addressed,
            &entry,
            &described,
            &scopes,
            text("client"),
            text("<client-secret>"),
        )
        .err(),
        Some(PersonalRefusal::NeedResource)
    );
    assert_eq!(
        personal_request(Personal::ConnectReplace {
            need: &addressed,
            described: &described,
            id: "oauth:slack",
            scopes: &scopes,
        })
        .err(),
        Some(PersonalRefusal::NeedResource)
    );
    // The entry and the need must name the same provider.
    assert_eq!(
        connect_new(
            &card_need("google-workspace"),
            &entry,
            &described,
            &scopes,
            text("client"),
            text("<client-secret>"),
        )
        .err(),
        Some(PersonalRefusal::Provider)
    );
    let other = described_with("notion", Described::Known(own_service()));
    assert_eq!(
        personal_request(Personal::ConnectReplace {
            need: &card_need("notion"),
            described: &other,
            id: "oauth:notion",
            scopes: &scopes,
        })
        .err(),
        Some(PersonalRefusal::Provider)
    );
    assert_eq!(
        personal_request(Personal::ConnectReplace {
            need: &card_need("slack"),
            described: &described,
            id: "",
            scopes: &scopes,
        })
        .err(),
        Some(PersonalRefusal::ReplaceId)
    );
}

/// The reviewed permissions go out exactly as reviewed: in their order, with
/// their case, never merged with others. None, a blank one, one twice or
/// more than the vault takes is refused.
#[test]
fn a_scoped_personal_start_sends_exactly_the_reviewed_scopes() {
    let described = own_described();
    let need = card_need("slack");
    let replace = |scopes: &[String]| {
        personal_request(Personal::ConnectReplace {
            need: &need,
            described: &described,
            id: "oauth:slack:own-client-start",
            scopes,
        })
    };
    let owned = |scopes: &[&str]| {
        scopes
            .iter()
            .map(|scope| scope.to_string())
            .collect::<Vec<_>>()
    };
    let exact = owned(&["files:read", "Search:Read", "channels:read"]);
    assert_eq!(
        sent_personal(replace(&exact))["params"]["scopes"],
        json!(["files:read", "Search:Read", "channels:read"])
    );
    // Differing only in case, two scopes are two.
    assert!(replace(&owned(&["search:read", "Search:Read"])).is_ok());
    let most: Vec<String> = (0..MOST_SCOPES).map(|at| format!("scope:{at}")).collect();
    assert_eq!(
        strings(&sent_personal(replace(&most))["params"]["scopes"]),
        most
    );
    let too_many: Vec<String> = (0..=MOST_SCOPES).map(|at| format!("scope:{at}")).collect();
    for (scopes, refusal) in [
        (Vec::new(), PersonalRefusal::NoScopes),
        (too_many, PersonalRefusal::TooManyScopes),
        (owned(&["search:read", ""]), PersonalRefusal::BlankScope),
        (owned(&[" \t"]), PersonalRefusal::BlankScope),
        (
            owned(&["search:read", "channels:read", "search:read"]),
            PersonalRefusal::RepeatedScope,
        ),
    ] {
        assert_eq!(replace(&scopes).err(), Some(refusal), "{scopes:?}");
        let entry = own_entry("slack", "oauth:slack");
        assert_eq!(
            connect_new(
                &need,
                &entry,
                &described,
                &scopes,
                text("client"),
                text("<client-secret>"),
            )
            .err(),
            Some(refusal),
            "{scopes:?}"
        );
    }
}
