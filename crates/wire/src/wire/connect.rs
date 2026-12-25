//! What the services an install needs are, and whether each is connected:
//! the vault's `connect.describe`, asked on the trusted desktop route with
//! the providers an install card names and, for a generic MCP server, the
//! exact addresses it names. The answer carries no account and no key's
//! label; those come from the matching `connectors.list` row.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde_json::{Value, json};

use super::connectors::{ReplyError, decode_result};
use super::consent::Card;
use super::login::{ProviderMode, key_url, note, server};
use super::vault_cards::VaultCard;
use super::{Op, Request, request};

/// One service an install card needs connected: the provider, under the
/// card's reference, and for a generic MCP server the address it is at.
/// Two needs are the same only when all three are the same text.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Need {
    pub provider: String,
    pub connect_ref: String,
    /// The exact server address a generic MCP need is for, as the review
    /// names it, which is never compared in any other form. None for every
    /// other provider, whose sign-in serves whatever address it is used at.
    pub resource: Option<String>,
}

/// The most providers one `connect.describe` names, by the vault's contract.
pub const MOST_PROVIDERS: usize = 32;
/// The most server addresses one `connect.describe` names, by the vault's
/// contract, counted apart from the providers.
pub const MOST_RESOURCES: usize = 32;

/// `connect.describe` for `providers` and the generic MCP server addresses
/// `resources`: one to [`MOST_PROVIDERS`] providers and up to
/// [`MOST_RESOURCES`] addresses, none named twice (the vault refuses a
/// repeat). Addresses are compared exactly as written. Asking about an
/// address takes the generic MCP provider among the providers. None when the
/// lists break any of these rules. With no address, the request has no
/// `resources` member at all.
pub fn describe_request<'a>(
    providers: impl IntoIterator<Item = &'a str>,
    resources: impl IntoIterator<Item = &'a str>,
) -> Option<Request> {
    let named = once_each(providers);
    let addresses = once_each(resources);
    if !(1..=MOST_PROVIDERS).contains(&named.len())
        || addresses.len() > MOST_RESOURCES
        || (!addresses.is_empty() && !named.contains(&server::PROVIDER))
    {
        return None;
    }
    let mut params = json!({ "providers": named });
    if !addresses.is_empty() {
        params["resources"] = json!(addresses);
    }
    Some(request(Op::VaultConnectDescribe, &params))
}

fn once_each<'a>(items: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let mut kept: Vec<&str> = Vec::new();
    for item in items {
        if !kept.contains(&item) {
            kept.push(item);
        }
    }
    kept
}

/// One provider as the vault describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Described {
    Known(Service),
    /// The generic MCP server provider: how it connects, but not whether it
    /// is connected. Only each exact address says that, in
    /// [`Answer::resources`]; a provider-wide answer, if the vault sent one,
    /// is never read.
    PerAddress(Metadata),
    /// The vault's catalog has no such provider, so nothing here can connect
    /// it.
    Unknown,
}

/// The vault's name for a provider whose sign-ins are kept per server
/// address, and how it connects.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Metadata {
    pub display_name: String,
    pub mode: ProviderMode,
}

/// The vault's whole answer: each provider asked about, and whether each
/// exact server address asked about is connected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub providers: BTreeMap<String, Described>,
    /// By the address exactly as asked. An address the answer leaves out,
    /// or answers in a way this app can't read, is missing here.
    pub resources: BTreeMap<String, bool>,
}

/// A provider the vault knows: its name, whether it is connected, and how
/// it connects.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Service {
    pub connected: bool,
    pub display_name: String,
    pub mode: ProviderMode,
    /// Only providers that need a personal client declare this. Do not
    /// treat an unknown requirement as permission to use a shared client.
    #[serde(default)]
    pub client: Client,
    /// For a provider whose key is several values, each value's field, in the
    /// vault's order. A provider with a single key lists none.
    #[serde(default)]
    pub fields: Vec<Field>,
    /// Where a person makes the provider's key: an `https` address with a
    /// host and no user name or password. Anything else reads as absent.
    #[serde(default, deserialize_with = "key_url")]
    pub key_url: Option<String>,
    /// What a person reads before typing this provider's key, under the
    /// same rule as `login.providers`' `note`: non-blank text with no
    /// control characters, kept word for word, else absent.
    #[serde(default, deserialize_with = "note")]
    pub note: Option<String>,
}

/// How the vault expects a new provider sign-in to identify its OAuth app.
/// An existing sign-in keeps its own saved client.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum Client {
    #[default]
    #[serde(skip)]
    Unspecified,
    #[serde(rename = "own")]
    Own,
}

/// One value a key is saved with, as the vault lists it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Field {
    pub name: String,
    pub label: String,
    pub kind: FieldKind,
    pub max_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    File,
    #[serde(other)]
    Unknown,
}

/// The vault's answer. A provider whose entry can't be read is left out, so
/// the others still show; an answer with no readable provider at all is
/// unreadable. The generic MCP provider reads without a `connected` flag
/// ([`Described::PerAddress`]); every other provider needs one. Each server
/// address reads on its own, from `resources`: one whose entry can't be
/// read is left out, and so is every address when the reply names one
/// twice, since then it is unclear which answer stands. No address is
/// logged.
pub fn decode_describe(body: &[u8]) -> Result<Answer, ReplyError> {
    #[derive(Deserialize)]
    struct Reply {
        providers: BTreeMap<String, Value>,
        #[serde(default)]
        resources: Option<Value>,
    }

    let reply: Reply = decode_result(body)?;
    let had = !reply.providers.is_empty();
    let mut described = BTreeMap::new();
    for (provider, value) in reply.providers {
        let entry = if value.get("unknown") == Some(&Value::Bool(true)) {
            Some(Described::Unknown)
        } else if provider == server::PROVIDER {
            Metadata::deserialize(&value)
                .ok()
                .map(Described::PerAddress)
        } else {
            Service::deserialize(&value).ok().map(Described::Known)
        };
        match entry {
            Some(entry) => {
                described.insert(provider, entry);
            }
            None => crate::log_line!("connect.describe: unreadable provider {provider:?}"),
        }
    }
    if had && described.is_empty() {
        return Err(ReplyError::AllRowsUnreadable);
    }
    let resources = match reply.resources {
        None => BTreeMap::new(),
        Some(_) if repeats_an_address(body) => {
            crate::log_line!("connect.describe: an address is answered twice");
            BTreeMap::new()
        }
        Some(Value::Object(entries)) => entries
            .into_iter()
            .filter_map(|(address, entry)| match entry.get("connected") {
                Some(Value::Bool(connected)) => Some((address, *connected)),
                _ => {
                    crate::log_line!("connect.describe: unreadable address entry");
                    None
                }
            })
            .collect(),
        Some(_) => {
            crate::log_line!("connect.describe: unreadable addresses");
            BTreeMap::new()
        }
    };
    Ok(Answer {
        providers: described,
        resources,
    })
}

/// Whether the reply's `resources` object names one address twice. JSON
/// lets a key repeat, and a generic reader keeps only one of the answers,
/// so this reads the keys from the bytes themselves. The reply may come
/// bare or inside `result`, as [`decode_result`] takes it.
fn repeats_an_address(body: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Envelope {
        #[serde(default)]
        result: Option<Inner>,
        #[serde(default)]
        resources: Option<Repeats>,
    }

    #[derive(Deserialize)]
    struct Inner {
        #[serde(default)]
        resources: Option<Repeats>,
    }

    struct Repeats(bool);

    impl<'de> Deserialize<'de> for Repeats {
        fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            struct Keys;

            impl<'de> Visitor<'de> for Keys {
                type Value = Repeats;

                fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.write_str("an object of server addresses")
                }

                fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Repeats, A::Error> {
                    let mut seen = BTreeSet::new();
                    let mut repeated = false;
                    while let Some(address) = map.next_key::<String>()? {
                        map.next_value::<IgnoredAny>()?;
                        repeated |= !seen.insert(address);
                    }
                    Ok(Repeats(repeated))
                }
            }

            deserializer.deserialize_map(Keys)
        }
    }

    serde_json::from_slice::<Envelope>(body).is_ok_and(|envelope| {
        envelope
            .result
            .and_then(|inner| inner.resources)
            .or(envelope.resources)
            .is_some_and(|repeats| repeats.0)
    })
}

/// The needs a flow card's vault statements name, in the card's order, each
/// provider and reference once. A statement for a stored key or an
/// automation's own secret names none.
pub fn card_needs(card: &Card) -> Vec<Need> {
    let Some(Ok(VaultCard::FlowSecrets { items, .. })) = &card.vault else {
        return Vec::new();
    };
    distinct(items.iter().filter_map(|item| {
        let need = item.decoded.connect.as_ref()?;
        Some(Need {
            provider: need.provider.clone(),
            connect_ref: need.connect_ref.clone(),
            resource: None,
        })
    }))
}

pub fn distinct(needs: impl Iterator<Item = Need>) -> Vec<Need> {
    let mut kept: Vec<Need> = Vec::new();
    for need in needs {
        if !kept.contains(&need) {
            kept.push(need);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use subc_protocol::RouteTarget;

    use super::*;
    use crate::wire::connectors::RefusalCode;

    fn samples() -> Value {
        serde_json::from_slice(fixture_bytes!("connect-flow-v1/connect-describe.json")).unwrap()
    }

    #[test]
    fn a_personal_client_is_a_provider_requirement_not_a_connection_state() {
        let sample: Value =
            serde_json::from_slice(fixture_bytes!("connect-flow-v1.5/connect-describe.json"))
                .unwrap();
        for route in ["desktop", "phone"] {
            let reply = &sample["cases"][route]["body"];
            let read =
                |response: &Value| decode_describe(&serde_json::to_vec(response).unwrap()).unwrap();
            let answer = read(reply);
            assert_eq!(answer.providers.len(), 2);
            for (provider, connected) in [("google-workspace", true), ("slack", false)] {
                let Described::Known(row) = &answer.providers[provider] else {
                    panic!("{route} {provider}")
                };
                assert_eq!(
                    (row.client, row.mode, row.connected),
                    (Client::Own, ProviderMode::Browser, connected)
                );
            }
            let mut older = reply.clone();
            let entry = &mut older["result"]["providers"]["slack"];
            entry.as_object_mut().unwrap().remove("client");
            assert!(matches!(
                read(&older).providers["slack"],
                Described::Known(Service {
                    client: Client::Unspecified,
                    ..
                })
            ));
            for bad in [Value::Null, json!(false), json!("future")] {
                older["result"]["providers"]["slack"]["client"] = bad;
                let remaining = read(&older);
                assert_eq!(remaining.providers.len(), 1);
                assert_eq!(
                    remaining.providers["google-workspace"],
                    answer.providers["google-workspace"]
                );
            }
        }
    }

    #[test]
    fn the_request_names_each_provider_once_on_the_vaults_management_surface() {
        let samples = samples();
        let case = &samples["cases"]["desktop_connected"];
        let providers: Vec<&str> = case["params"]["providers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap())
            .collect();
        let (target, _, body) = describe_request(providers.iter().copied(), []).unwrap();
        assert_eq!(
            target,
            RouteTarget::ManagementSurface {
                module_id: "claustrum".into()
            }
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({"method": "connect.describe", "params": case["params"]})
        );
        // The vault refuses a repeated provider (the recorded invalid case),
        // so the request never carries one.
        let repeated = &samples["cases"]["invalid_desktop"];
        assert_eq!(repeated["params"]["providers"], json!(["openai", "openai"]));
        let (_, _, body) = describe_request(["openai", "openai"], []).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap()["params"],
            json!({"providers": ["openai"]})
        );
        assert!(describe_request([], []).is_none());
        let many: Vec<String> = (0..=MOST_PROVIDERS).map(|n| format!("p{n}")).collect();
        assert!(describe_request(many.iter().map(String::as_str), []).is_none());
        assert!(describe_request(many[..MOST_PROVIDERS].iter().map(String::as_str), []).is_some());
    }

    #[test]
    fn each_recorded_answer_decodes() {
        let samples = samples();
        for case in [
            "desktop_connected",
            "desktop_disconnected",
            "phone_connected",
        ] {
            let body = serde_json::to_vec(&samples["cases"][case]["body"]).unwrap();
            let described = decode_describe(&body).unwrap();
            assert!(described.resources.is_empty(), "{case}");
            let described = described.providers;
            assert_eq!(described.len(), 4, "{case}");
            assert_eq!(described["cursor"], Described::Unknown);
            assert_eq!(described["unknown-id"], Described::Unknown);
            let Described::Known(store) = &described["appstoreconnect"] else {
                panic!("App Store Connect is known");
            };
            assert!(!store.connected);
            assert_eq!(store.display_name, "App Store Connect");
            assert_eq!(store.mode, ProviderMode::Key);
            assert_eq!(
                store
                    .fields
                    .iter()
                    .map(|f| (f.name.as_str(), f.label.as_str(), f.kind, f.max_bytes))
                    .collect::<Vec<_>>(),
                [
                    ("issuer_id", "Issuer ID", FieldKind::Text, 36),
                    ("key_id", "Key ID", FieldKind::Text, 10),
                    ("private_key", "Private key (.p8)", FieldKind::File, 4096),
                ]
            );
            let Described::Known(openai) = &described["openai"] else {
                panic!("OpenAI is known");
            };
            assert_eq!(openai.connected, case != "desktop_disconnected", "{case}");
            assert!(openai.fields.is_empty());
            // The bare reply, without its `result`, reads the same.
            let bare = serde_json::to_vec(&samples["cases"][case]["body"]["result"]).unwrap();
            assert_eq!(decode_describe(&bare).unwrap().providers, described);
        }
    }

    #[test]
    fn each_recorded_refusal_is_a_refusal() {
        let samples = samples();
        for case in [
            "phone_pairing_unavailable",
            "phone_remote_role",
            "phone_unregistered",
        ] {
            let body = serde_json::to_vec(&samples["cases"][case]["body"]).unwrap();
            assert!(
                matches!(
                    decode_describe(&body),
                    Err(ReplyError::Refused {
                        code: RefusalCode::Unknown,
                        ..
                    })
                ),
                "{case}"
            );
        }
        // These come back as Error frames, which the connection hands over
        // as call errors before any body is read.
        for case in ["invalid_desktop", "invalid_phone", "untrusted_route"] {
            assert_eq!(samples["cases"][case]["frame"], "Error", "{case}");
        }
    }

    #[test]
    fn an_unreadable_entry_leaves_the_others() {
        let body = json!({"result": {"providers": {
            "openai": {"connected": true, "display_name": "OpenAI", "mode": "key"},
            "broken": {"connected": "yes"},
        }}});
        let log = crate::log::capture(|| {
            let described = decode_describe(&serde_json::to_vec(&body).unwrap()).unwrap();
            assert_eq!(described.providers.len(), 1);
        });
        assert_eq!(log.len(), 1);
        let body = json!({"result": {"providers": {"broken": {}}}});
        assert_eq!(
            decode_describe(&serde_json::to_vec(&body).unwrap()),
            Err(ReplyError::AllRowsUnreadable)
        );
        // A mode this app doesn't know still reads, as unknown.
        let body = json!({"result": {"providers": {
            "x": {"connected": false, "display_name": "X", "mode": "future"},
        }}});
        let described = decode_describe(&serde_json::to_vec(&body).unwrap()).unwrap();
        assert!(matches!(
            &described.providers["x"],
            Described::Known(Service {
                mode: ProviderMode::Unknown,
                ..
            })
        ));
    }

    fn signin_cases() -> Value {
        serde_json::from_slice(fixture_bytes!("desktop-mcp-signin-v1/cases.json")).unwrap()
    }

    fn params(request: Option<Request>) -> Value {
        let (_, _, body) = request.expect("a request");
        serde_json::from_slice::<Value>(&body).unwrap()["params"].clone()
    }

    /// The vault's recorded describe of two paths on one host is the request
    /// this app builds for them: the generic provider, and each address as
    /// written, apart from the providers' own limit.
    #[test]
    fn server_addresses_are_asked_exactly_beside_the_generic_provider() {
        let recorded = &signin_cases()["cases"]["describe_stored_resources"]["params"];
        let addresses: Vec<&str> = recorded["resources"]
            .as_array()
            .unwrap()
            .iter()
            .map(|address| address.as_str().unwrap())
            .collect();
        assert_eq!(
            &params(describe_request(["mcp"], addresses.iter().copied())),
            recorded
        );
        // Case, a final slash and the path each make another address; only
        // the very same text is named once.
        let same_host = [
            "https://Mcp.example.com/team-b",
            "https://mcp.example.com/team-b",
            "https://Mcp.example.com/team-b/",
            "https://Mcp.example.com/team-b",
        ];
        assert_eq!(
            params(describe_request(["notion", "mcp"], same_host)),
            json!({"providers": ["notion", "mcp"], "resources": [
                "https://Mcp.example.com/team-b",
                "https://mcp.example.com/team-b",
                "https://Mcp.example.com/team-b/",
            ]})
        );
        // No address, no member; an address without the generic provider,
        // never.
        assert_eq!(
            params(describe_request(["mcp"], [])),
            json!({"providers": ["mcp"]})
        );
        assert!(describe_request(["notion"], ["https://mcp.example.com/a"]).is_none());
        assert!(describe_request([], ["https://mcp.example.com/a"]).is_none());
        // Up to 32 addresses, counted apart from the providers.
        let many: Vec<String> = (0..=MOST_RESOURCES)
            .map(|n| format!("https://mcp.example.com/{n}"))
            .collect();
        let providers: Vec<String> = (1..MOST_PROVIDERS).map(|n| format!("p{n}")).collect();
        let all = || {
            providers
                .iter()
                .map(String::as_str)
                .chain([server::PROVIDER])
        };
        assert!(describe_request(all(), many.iter().map(String::as_str)).is_none());
        assert_eq!(
            params(describe_request(
                all(),
                many[..MOST_RESOURCES].iter().map(String::as_str)
            ))["resources"]
                .as_array()
                .unwrap()
                .len(),
            MOST_RESOURCES
        );
    }

    #[test]
    fn each_address_reads_on_its_own_and_none_reads_when_one_is_answered_twice() {
        let generic = json!({"display_name": "MCP server", "mode": "browser"});
        let decoded = |reply: &str| decode_describe(reply.as_bytes()).unwrap();
        // A provider-wide flag on the generic provider is never read.
        let answer = decoded(
            r#"{"result":{"providers":{"mcp":{"connected":true,"display_name":"MCP server","mode":"browser"}},
                "resources":{"https://a.example/x":{"connected":false},
                             "https://a.example/y":{"connected":"yes"},
                             "https://a.example/z":{}}}}"#,
        );
        assert_eq!(
            answer.providers["mcp"],
            Described::PerAddress(serde_json::from_value(generic.clone()).unwrap())
        );
        assert_eq!(
            answer.resources,
            BTreeMap::from([("https://a.example/x".to_owned(), false)])
        );
        // The same address twice: neither answer stands, whichever came last.
        let log = crate::log::capture(|| {
            for reply in [
                r#"{"result":{"providers":{"mcp":{"display_name":"MCP server","mode":"browser"}},
                    "resources":{"https://a.example/x":{"connected":true},"https://a.example/x":{"connected":false}}}}"#,
                r#"{"providers":{"mcp":{"display_name":"MCP server","mode":"browser"}},
                    "resources":{"https://a.example/x":{"connected":false},"https://a.example/x":{"connected":true}}}"#,
                r#"{"result":{"providers":{"mcp":{"display_name":"MCP server","mode":"browser"}},
                    "resources":["https://a.example/x"]}}"#,
            ] {
                let answer = decoded(reply);
                assert!(answer.resources.is_empty(), "{reply}");
                assert!(matches!(answer.providers["mcp"], Described::PerAddress(_)));
            }
        });
        assert_eq!(log.len(), 3);
        assert!(
            log.iter().all(|line| !line.contains("example")),
            "no address is logged: {log:?}"
        );
        // Any other provider still needs its own flag.
        let answer = decoded(
            r#"{"result":{"providers":{"notion":{"display_name":"Notion","mode":"browser"},
                "mcp":{"display_name":"MCP server","mode":"browser"}}}}"#,
        );
        assert_eq!(answer.providers.len(), 1);
        assert!(answer.providers.contains_key("mcp"));
    }

    /// `connect.describe` reads `key_url` under the same rule as the catalog:
    /// an `https` host with no user or password, else absent, and a bad one
    /// never makes the service unreadable.
    #[test]
    fn describe_reads_key_url_only_when_safe_and_keeps_the_service() {
        let reply = json!({"result":{"providers":{"openai":{
            "connected":false,"display_name":"OpenAI (API Key)","mode":"key"
        }}}});
        let read = |value: Option<Value>, expected: Option<&str>| {
            let mut r = reply.clone();
            if let Some(value) = value {
                r["result"]["providers"]["openai"]["key_url"] = value;
            }
            for body in [r.clone(), r["result"].clone()] {
                let answer = decode_describe(&serde_json::to_vec(&body).unwrap()).unwrap();
                assert_eq!(answer.providers.len(), 1);
                let Described::Known(service) = &answer.providers["openai"] else {
                    panic!("known service");
                };
                assert_eq!(service.display_name, "OpenAI (API Key)");
                assert!(!service.connected);
                assert_eq!(service.mode, ProviderMode::Key);
                assert_eq!(service.key_url.as_deref(), expected, "{r}");
            }
        };
        read(None, None);
        let url = "https://openai-keys.example/api-keys";
        read(Some(json!(url)), Some(url));
        for bad in [
            Value::Null,
            json!("http://openai-keys.example/api-keys"),
            json!("https://u:p@openai-keys.example/api-keys"),
            json!("https://u@openai-keys.example/api-keys"),
            json!("https:///api-keys"),
            json!(42),
            json!([url]),
        ] {
            read(Some(bad), None);
        }
    }

    /// The tagged `connect-flow-v1.6` recording: `connect.describe` carries
    /// `key_url` on the two single-field keys and not on the several-field
    /// key or the browser sign-in, on both routes and wrapped or bare.
    #[test]
    fn describe_reads_key_url_from_the_v1_6_tag() {
        let sample: Value =
            serde_json::from_str(fixture!("connect-flow-v1.6/connect-describe.json")).unwrap();
        assert_eq!(sample["method"], Op::VaultConnectDescribe.name());
        for route in ["desktop", "phone"] {
            let case = &sample["cases"][route];
            let named: Vec<&str> = case["params"]["providers"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect();
            let (_, _, req_bytes) =
                describe_request(named.iter().copied(), std::iter::empty()).unwrap();
            let req: Value = serde_json::from_slice(&req_bytes).unwrap();
            assert_eq!(req["params"], case["params"], "{route} request");

            let body = &case["body"];
            for reply in [body.clone(), body["result"].clone()] {
                let answer = decode_describe(&serde_json::to_vec(&reply).unwrap()).unwrap();
                assert_eq!(answer.providers.len(), 4, "{route}");
                let raw_providers = reply.get("result").unwrap_or(&reply)["providers"]
                    .as_object()
                    .unwrap();
                for id in ["github", "openai", "appstoreconnect", "google-workspace"] {
                    let Described::Known(service) = &answer.providers[id] else {
                        panic!("{route} {id} known service");
                    };
                    assert_eq!(
                        service.key_url.as_deref(),
                        raw_providers[id]["key_url"].as_str(),
                        "{route} {id}"
                    );
                    if let Some(url) = &service.key_url {
                        assert!(url.starts_with("https://"));
                    }
                }
                for id in ["github", "openai"] {
                    assert!(
                        matches!(answer.providers[id], Described::Known(Service { ref key_url, .. }) if key_url.is_some()),
                        "{route} {id} single-field key has key_url"
                    );
                }
                let Described::Known(store) = &answer.providers["appstoreconnect"] else {
                    panic!("store known");
                };
                assert_eq!(store.mode, ProviderMode::Key);
                assert!(!store.fields.is_empty() && store.key_url.is_none());
                let Described::Known(browser) = &answer.providers["google-workspace"] else {
                    panic!("browser known");
                };
                assert_eq!(browser.mode, ProviderMode::Browser);
                assert!(browser.key_url.is_none());
            }
        }
    }

    /// The `connect-flow-v1.7` hand-over: `note` rides beside `key_url` on
    /// `google` alone, on both routes and wrapped or bare, and never on
    /// another key, the several-field key or the browser sign-in.
    #[test]
    fn describe_reads_note_from_the_v1_7_sample_on_both_routes() {
        let sample: Value =
            serde_json::from_str(fixture!("connect-flow-v1.7/connect-describe.json")).unwrap();
        assert_eq!(sample["method"], Op::VaultConnectDescribe.name());
        let expected = "Without billing, Google may use what you send to improve its products, except in the EEA, Switzerland and the UK.";
        for route in ["desktop", "phone"] {
            let case = &sample["cases"][route];
            let named: Vec<&str> = case["params"]["providers"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect();
            let (_, _, req_bytes) =
                describe_request(named.iter().copied(), std::iter::empty()).unwrap();
            let req: Value = serde_json::from_slice(&req_bytes).unwrap();
            assert_eq!(req["params"], case["params"], "{route} request");

            let body = &case["body"];
            for reply in [body.clone(), body["result"].clone()] {
                let answer = decode_describe(&serde_json::to_vec(&reply).unwrap()).unwrap();
                assert_eq!(answer.providers.len(), 5, "{route}");
                let raw_providers = reply.get("result").unwrap_or(&reply)["providers"]
                    .as_object()
                    .unwrap();
                assert_eq!(raw_providers.len(), 5);
                for (id, raw) in raw_providers {
                    let Described::Known(service) = &answer.providers[id.as_str()] else {
                        panic!("{route} {id} known service");
                    };
                    assert_eq!(
                        service.note.as_deref(),
                        raw["note"].as_str(),
                        "{route} {id} note"
                    );
                    if id != "google" {
                        assert_eq!(service.note, None, "{route} {id} has no note");
                    }
                }
                let Described::Known(key) = &answer.providers["google"] else {
                    panic!("{route} google known service");
                };
                assert_eq!(key.mode, ProviderMode::Key);
                assert_eq!(key.note.as_deref(), Some(expected));
                assert!(key.key_url.is_some(), "note sits beside key_url");
                for id in ["github", "openai"] {
                    let Described::Known(service) = &answer.providers[id] else {
                        panic!("{route} {id} known service");
                    };
                    assert!(service.key_url.is_some() && service.note.is_none(), "{id}");
                }
            }
        }
    }

    /// `connect.describe` reads `note` under the same rule as `login.providers`:
    /// non-blank text with no control characters, kept word for word, else
    /// absent without making the service unreadable.
    #[test]
    fn describe_reads_note_only_when_clean_text_and_keeps_the_service() {
        let reply = json!({"result":{"providers":{"google":{
            "connected":false,"display_name":"Key service","mode":"key",
            "key_url":"https://example.com/keys"
        }}}});
        let read = |value: Option<Value>| {
            let mut r = reply.clone();
            if let Some(value) = value {
                r["result"]["providers"]["google"]["note"] = value;
            }
            let mut kept = Vec::new();
            for body in [r.clone(), r["result"].clone()] {
                let answer = decode_describe(&serde_json::to_vec(&body).unwrap()).unwrap();
                assert_eq!(answer.providers.len(), 1);
                let Described::Known(service) = &answer.providers["google"] else {
                    panic!("known service");
                };
                assert_eq!(service.display_name, "Key service");
                assert_eq!(service.mode, ProviderMode::Key);
                assert_eq!(service.key_url.as_deref(), Some("https://example.com/keys"));
                kept.push(service.note.clone());
            }
            assert_eq!(kept[0], kept[1]);
            kept.pop().unwrap()
        };
        assert_eq!(read(None), None);
        for bad in [
            Value::Null,
            json!(""),
            json!("  "),
            json!("one\ntwo"),
            json!("bell\u{7}here"),
            json!("\u{7f}"),
            json!(7),
            json!(true),
            json!(["note"]),
            json!({"text": "note"}),
        ] {
            assert_eq!(read(Some(bad.clone())), None, "{bad}");
        }
        for kept in [
            "The provider's own sentence, as written.".to_owned(),
            " Spaced, not trimmed. ".to_owned(),
            "Long note ".repeat(10_000),
        ] {
            assert_eq!(read(Some(json!(kept))), Some(kept.clone()));
        }
    }
}
