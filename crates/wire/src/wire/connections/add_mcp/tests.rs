use std::time::Duration;

use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;
use crate::wire::connections::{Origin, decode_overview};
use crate::wire::login::server::{admissible, new_id};

const DOCS: &str = "https://Docs.Example.test:443/MCP?team=dev";

fn sample(file: &[u8]) -> Value {
    serde_json::from_slice(file).expect("a pinned sample")
}

fn adds() -> Value {
    sample(fixture_bytes!("connections-app-v1.17/mcp-add.json"))
}

fn refusals() -> Value {
    sample(fixture_bytes!(
        "connections-app-v1.17/mcp-add-refusals.json"
    ))
}

/// A recorded response frame's body, as the client hands it over.
fn response(frame: &Value) -> Vec<u8> {
    assert_eq!(frame["type"], "Response", "the sample is a response frame");
    serde_json::to_vec(&frame["body"]).unwrap()
}

/// The same body wrapped in `{"result": …}`, as the management surface sends
/// it.
fn wrapped(body: &[u8]) -> Vec<u8> {
    let body: Value = serde_json::from_slice(body).unwrap();
    serde_json::to_vec(&json!({ "result": body })).unwrap()
}

/// A recorded error frame's body, as the client hands it over.
fn frame_refusal(frame: &Value) -> CallError {
    assert_eq!(frame["type"], "Error", "the sample is an error frame");
    let body = &frame["body"];
    let mut error = ErrorBody::new(
        body["code"].as_str().unwrap(),
        body["message"].as_str().unwrap(),
    );
    error.detail = body.get("detail").cloned();
    CallError::Module(error)
}

/// What the client hands over for a recorded frame.
fn recorded(frame: &Value) -> Result<Vec<u8>, CallError> {
    match frame["type"].as_str() {
        Some("Response") => Ok(response(frame)),
        Some("Error") => Err(frame_refusal(frame)),
        other => panic!("a frame of another type: {other:?}"),
    }
}

fn module_refusal(code: &str, detail: Option<Value>) -> CallError {
    let mut error = ErrorBody::new(code, "words this app never shows");
    error.detail = detail;
    CallError::Module(error)
}

/// The body a request carries, `{method, params}`, as sent.
fn sent(request: &Request) -> Value {
    serde_json::from_slice(&request.2).unwrap()
}

fn ids(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|&id| id.to_owned()).collect()
}

/// An add that passes every check here, with `change` made to it.
fn checked(change: impl FnOnce(&mut Add<'_>)) -> Result<Request, Invalid> {
    let picks = ids(&["two-picks-ada"]);
    let mut add = Add {
        name: "Team docs",
        url: DOCS,
        auth: Auth::Key {
            header_name: "X-API-Key",
            credential_id: "apikey:mcp-remote:docs.example.test-7c95f1ba",
        },
        picks: &picks,
    };
    change(&mut add);
    request(&add)
}

#[test]
fn each_recorded_add_is_sent_byte_for_byte_and_waits_for_the_check() {
    let adds = adds();
    let two_picks = sample(fixture_bytes!(
        "connections-app-v1.17/mcp-add-two-picks.json"
    ));
    let none = Vec::new();
    let two = ids(&["two-picks-ada", "two-picks-bo"]);
    let add = |url, auth, picks| Add {
        name: "Team docs",
        url,
        auth,
        picks,
    };
    let key = Auth::Key {
        header_name: "X-API-Key",
        credential_id: "apikey:mcp-remote:192.168.10.8-477e0add",
    };
    for (sample, add, connection_id) in [
        (
            &adds["key"],
            add("https://192.168.10.8/mcp", key, &none),
            "plugin-added__teamdocs2",
        ),
        (
            &adds["none"],
            add("http://[::1]:8080/mcp", Auth::Anonymous, &none),
            "plugin-added__teamdocs3",
        ),
        (
            &adds["oauth"],
            add(DOCS, Auth::Browser, &none),
            "plugin-added__teamdocs",
        ),
        (
            &two_picks,
            add(DOCS, Auth::Browser, &two),
            "plugin-added__teamdocs",
        ),
    ] {
        let request = request(&add).expect("a valid add");
        assert_eq!(crate::wire::target_module(&request.0), "plexus");
        assert!(matches!(
            request.0,
            subc_protocol::RouteTarget::ManagementSurface { .. }
        ));
        // The method, every parameter and their order, and the address's
        // letter case, port and query, as recorded.
        assert_eq!(
            String::from_utf8(request.2.clone()).unwrap(),
            serde_json::to_string(&sample["request"]).unwrap(),
        );
        let added = Outcome::Added(Added {
            connection_id: connection_id.into(),
        });
        assert_eq!(reply(add.auth, recorded(&sample["reply"])), added);
        let body = response(&sample["reply"]);
        assert_eq!(reply(add.auth, Ok(wrapped(&body))), added);
    }
    // The picks go in the order they were picked.
    assert_eq!(
        sent(&request(&add(DOCS, Auth::Browser, &two)).unwrap())["params"]["picks"],
        json!(["two-picks-ada", "two-picks-bo"])
    );
    // Service Connections may wait 290 seconds for this computer's check.
    assert_eq!(options().timeout, Duration::from_secs(300));
    assert_eq!(
        options().timeout,
        crate::wire::confirmation_options().timeout
    );
}

/// How this app meets one recorded add that Service Connections refused.
#[derive(Debug)]
enum Expected {
    /// The recorded parameters hold a member this app's request never has,
    /// or lack one it always has, so no request here can be it.
    NeverBuilt,
    /// Refused here, before anything is sent.
    Local(Invalid),
    /// Valid here, so sent exactly as recorded, and read as refused.
    Service(Refusal),
}

/// The fields of a recorded add's parameters, or None when they hold a
/// member this app's request never has or lack one it always has.
struct Fields {
    name: String,
    url: String,
    auth: String,
    header_name: Option<String>,
    credential_id: Option<String>,
    picks: Vec<String>,
}

impl Fields {
    fn read(params: &Value) -> Option<Self> {
        const SENT: [&str; 6] = [
            "auth",
            "credential_id",
            "header_name",
            "name",
            "picks",
            "url",
        ];
        let params = params.as_object()?;
        if params.keys().any(|key| !SENT.contains(&key.as_str())) {
            return None;
        }
        let text = |key| params.get(key).and_then(Value::as_str).map(str::to_owned);
        Some(Self {
            name: text("name")?,
            url: text("url")?,
            auth: text("auth")?,
            header_name: text("header_name"),
            credential_id: text("credential_id"),
            picks: params
                .get("picks")?
                .as_array()?
                .iter()
                .map(|id| id.as_str().map(str::to_owned))
                .collect::<Option<_>>()?,
        })
    }

    /// The add these fields stand for. A key without a header reads as one
    /// with an empty header name, the nearest an add here can come to it.
    fn add(&self) -> Add<'_> {
        let auth = match self.auth.as_str() {
            "oauth" => Auth::Browser,
            "none" => Auth::Anonymous,
            "key" => Auth::Key {
                header_name: self.header_name.as_deref().unwrap_or_default(),
                credential_id: self.credential_id.as_deref().unwrap_or_default(),
            },
            other => panic!("a way of signing in this app never sends: {other}"),
        };
        Add {
            name: &self.name,
            url: &self.url,
            auth,
            picks: &self.picks,
        }
    }
}

#[test]
fn every_recorded_refusal_is_refused_here_or_sent_as_recorded_and_read_as_that_refusal() {
    use Expected::*;
    let samples = refusals();
    let expected = [
        ("args", NeverBuilt),
        ("bad_scheme", Local(Invalid::Address)),
        ("blank_name", Local(Invalid::Name)),
        ("command", NeverBuilt),
        ("declined", Service(Refusal::Declined)),
        (
            "duplicate_url",
            Service(Refusal::AlreadyAdded {
                connection_id: Some("plugin-added__teamdocs".into()),
            }),
        ),
        ("empty_userinfo", Local(Invalid::Address)),
        ("env", NeverBuilt),
        ("fragment", Local(Invalid::Address)),
        ("invalid_header", Local(Invalid::HeaderName)),
        ("invalid_name", Local(Invalid::Name)),
        ("long_name", Local(Invalid::Name)),
        ("missing_header", Local(Invalid::HeaderName)),
        ("non_loopback_http", Local(Invalid::Address)),
        ("too_long", Local(Invalid::Address)),
        ("unavailable", Service(Refusal::ConfirmationUnavailable)),
        // A key id of the right form that the vault doesn't list as an
        // active API key: only Service Connections can tell.
        ("unknown_credential", Service(Refusal::InvalidRequest)),
        ("unknown_field", NeverBuilt),
        ("unknown_pick", Service(Refusal::UnknownAgent)),
        ("userinfo", Local(Invalid::Address)),
        ("wrong_address", Local(Invalid::Credential)),
        ("wrong_prefix", Local(Invalid::Credential)),
    ];
    let recorded_names: Vec<&str> = samples
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let expected_names: Vec<&str> = expected.iter().map(|(name, _)| *name).collect();
    assert_eq!(recorded_names, expected_names, "every recorded case is met");
    for (name, expected) in expected {
        let sample = &samples[name];
        assert_eq!(sample["request"]["method"], "connections.add_mcp", "{name}");
        match (Fields::read(&sample["request"]["params"]), expected) {
            (None, NeverBuilt) => {}
            (Some(fields), Local(invalid)) => {
                assert_eq!(request(&fields.add()).err(), Some(invalid), "{name}");
            }
            (Some(fields), Service(refusal)) => {
                let add = fields.add();
                let request = request(&add).unwrap_or_else(|why| panic!("{name}: {why:?}"));
                assert_eq!(
                    String::from_utf8(request.2).unwrap(),
                    serde_json::to_string(&sample["request"]).unwrap(),
                    "{name}"
                );
                let refused = Outcome::Refused(refusal);
                assert_eq!(
                    reply(add.auth, recorded(&sample["reply"])),
                    refused,
                    "{name}"
                );
                // The same refusal in the body, bare or wrapped.
                if sample["reply"]["type"] == "Error" {
                    let body =
                        serde_json::to_vec(&json!({ "error": sample["reply"]["body"] })).unwrap();
                    assert_eq!(reply(add.auth, Ok(body.clone())), refused, "{name}");
                    assert_eq!(reply(add.auth, Ok(wrapped(&body))), refused, "{name}");
                }
            }
            (fields, expected) => panic!(
                "{name}: read {}, expected {expected:?}",
                if fields.is_some() {
                    "as an add"
                } else {
                    "as no add"
                }
            ),
        }
    }
    // The recorded overlong address is over the limit only by its length.
    let too_long = samples["too_long"]["request"]["params"]["url"]
        .as_str()
        .unwrap();
    assert!(too_long.len() > MAX_ADDRESS_BYTES);
    assert!(admissible(too_long));
    // The recorded overlong name is 65 letters, one past the limit.
    let long_name = samples["long_name"]["request"]["params"]["name"]
        .as_str()
        .unwrap();
    assert_eq!(long_name.chars().count(), MAX_NAME_CHARS + 1);
    assert!(name_ok(&long_name.chars().skip(1).collect::<String>()));
}

#[test]
fn a_lost_unreadable_or_contradicting_answer_is_uncertain_and_only_a_call_proven_unsent_is_not_sent()
 {
    let browser = Auth::Browser;
    let key = Auth::Key {
        header_name: "X-API-Key",
        credential_id: "apikey:mcp-remote:docs.example.test-7c95f1ba",
    };
    // No answer, after the request may have left.
    let lost = CallError::OutcomeUnknown(Box::new(std::io::Error::other("lost")));
    assert_eq!(reply(browser, Err(lost)), Outcome::Uncertain);
    let route_dead = crate::wire::route_dead_for_test();
    assert_eq!(reply(browser, Err(route_dead)), Outcome::Uncertain);
    // The client's own "not sent" proves nothing unless it says no attempt
    // was forwarded: an earlier attempt may have arrived.
    let unproven = CallError::NotSent(Box::new(std::io::Error::other("final attempt")));
    assert_eq!(reply(browser, Err(unproven)), Outcome::Uncertain);
    // Refused before it could reach any link: nothing was added.
    let local = crate::wire::conn::paired_module(Op::ConnectionsAddMcp).unwrap_err();
    assert!(matches!(
        reply(browser, Err(local)),
        Outcome::NotSent { words } if !words.is_empty()
    ));
    for (auth, body) in [
        // Not an answer this app can read.
        (browser, b"not json".to_vec()),
        (browser, b"null".to_vec()),
        (browser, b"[]".to_vec()),
        (browser, b"{}".to_vec()),
        // A state that isn't the one the request's way of signing in
        // starts in.
        (
            browser,
            br#"{"connection_id":"c","state":"pending"}"#.to_vec(),
        ),
        (
            key,
            br#"{"connection_id":"c","state":"auth_required"}"#.to_vec(),
        ),
        (key, br#"{"connection_id":"c","state":"active"}"#.to_vec()),
        (key, br#"{"connection_id":"c"}"#.to_vec()),
        // No server named.
        (key, br#"{"connection_id":"","state":"pending"}"#.to_vec()),
        (key, br#"{"connection_id":7,"state":"pending"}"#.to_vec()),
        (key, br#"{"state":"pending"}"#.to_vec()),
        // A declined add that names a server, or an outcome this app
        // doesn't know.
        (
            browser,
            br#"{"outcome":"declined","connection_id":"c","state":"auth_required"}"#.to_vec(),
        ),
        (
            browser,
            br#"{"outcome":"added","connection_id":"c","state":"auth_required"}"#.to_vec(),
        ),
        (browser, br#"{"outcome":true}"#.to_vec()),
    ] {
        let words = String::from_utf8_lossy(&body).into_owned();
        assert_eq!(reply(auth, Ok(body.clone())), Outcome::Uncertain, "{words}");
        if serde_json::from_slice::<Value>(&body).is_ok() {
            assert_eq!(
                reply(auth, Ok(wrapped(&body))),
                Outcome::Uncertain,
                "{words}"
            );
        }
    }
    // Refusals that weren't recorded are refusals all the same.
    for (refusal, expected) in [
        (
            module_refusal("server_already_added", None),
            Refusal::AlreadyAdded {
                connection_id: None,
            },
        ),
        (
            module_refusal("server_already_added", Some(json!({"connection_id": ""}))),
            Refusal::AlreadyAdded {
                connection_id: None,
            },
        ),
        (
            module_refusal("module_reloading", None),
            Refusal::NotRunning,
        ),
        (module_refusal("module_warming", None), Refusal::NotRunning),
        (module_refusal("unknown_method", None), Refusal::TooOld),
        (
            module_refusal("local_servers_not_supported_yet", None),
            Refusal::Other,
        ),
        (module_refusal("something_new", None), Refusal::Other),
    ] {
        assert_eq!(reply(browser, Err(refusal)), Outcome::Refused(expected));
    }
}

/// The vault's names, worked out apart from this code: each host part by
/// hand, each hash with `shasum -a 256`.
#[test]
fn a_key_name_and_a_sign_in_id_share_one_rule_for_the_host_and_the_address_digits() {
    let long = "https://bbbbbbbbbbbbbbbbbbbbbbbbbbbbbb.cccccccccccccccccccccccccccccc.test/MCP";
    for (address, label) in [
        (DOCS, "docs.example.test-7c95f1ba"),
        ("https://192.168.10.8/mcp", "192.168.10.8-477e0add"),
        // Brackets and colons aren't kept, so the host `[::1]` is `---1-`.
        ("http://[::1]:8080/mcp", "---1--3d1c1798"),
        // The host as an address parser gives it, in ASCII and lower case.
        (
            "https://gärten.example.test/mcp",
            "xn--grten-gra.example.test-7de717ac",
        ),
        // The host is 66 bytes; its first 55 are kept.
        (
            long,
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbb.cccccccccccccccccccccccc-45708bfe",
        ),
    ] {
        assert_eq!(
            key_name(address).as_deref(),
            Some(format!("mcp-remote:{label}").as_str()),
            "{address}"
        );
        assert_eq!(
            credential_id(address).as_deref(),
            Some(format!("apikey:mcp-remote:{label}").as_str()),
            "{address}"
        );
        assert_eq!(
            new_id(address).as_deref(),
            Some(format!("oauth:mcp:{label}").as_str()),
            "{address}"
        );
        assert!(vault_takes(&key_name(address).unwrap()), "{address}");
    }
    // The recorded adds name these keys.
    let adds = adds();
    assert_eq!(
        credential_id("https://192.168.10.8/mcp").as_deref(),
        adds["key"]["request"]["params"]["credential_id"].as_str()
    );
    assert_eq!(
        credential_id(DOCS).as_deref(),
        refusals()["unknown_credential"]["request"]["params"]["credential_id"].as_str()
    );
    // Only an address that may be added has a key name, while sign-ins
    // keep their wider rule.
    for address in [
        "https://docs.example.test/a\\b",
        "https://docs.example.test/a\u{61c}b",
    ] {
        assert_eq!(key_name(address), None, "{address:?}");
        assert_eq!(credential_id(address), None, "{address:?}");
        assert!(new_id(address).is_some(), "{address:?}");
    }
}

/// The vault's rule for a key name, as its recorded refusals word it:
/// `mcp-remote:`, 1 to 55 ASCII letters, digits, dots, underscores or
/// hyphens, `-` and 8 lowercase hex digits.
fn vault_takes(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("mcp-remote:") else {
        return false;
    };
    let Some((host, digits)) = rest.rsplit_once('-') else {
        return false;
    };
    (1..=55).contains(&host.len())
        && host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        && digits.len() == 8
        && digits
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[test]
fn the_vault_rule_in_this_test_takes_the_vaults_recorded_name_and_none_it_refused() {
    let pack = sample(fixture_bytes!("mcp-remote-key-v1/mcp-remote-key.json"));
    let create = &pack["apikey.create"];
    assert!(vault_takes(create["name"].as_str().unwrap()));
    let refused = create["refusals"].as_object().unwrap();
    assert_eq!(refused.len(), 5);
    for (case, refusal) in refused {
        assert!(!vault_takes(refusal["name"].as_str().unwrap()), "{case}");
    }
}

#[test]
fn an_address_is_added_only_as_a_sign_in_takes_it_and_without_a_backslash_or_arabic_letter_mark() {
    // Every recorded address that is added.
    for address in [
        DOCS,
        "http://[::1]:8080/mcp",
        "https://192.168.10.8/mcp",
        "http://localhost:3000/mcp",
    ] {
        assert!(address_ok(address), "{address}");
    }
    // At most 2,048 bytes.
    let path = |bytes: usize| {
        let start = "https://docs.example.test/";
        format!("{start}{}", "a".repeat(bytes - start.len()))
    };
    assert!(address_ok(&path(MAX_ADDRESS_BYTES)));
    assert!(!address_ok(&path(MAX_ADDRESS_BYTES + 1)));
    // A sign-in may be started for these, but they aren't added: a parser
    // reads the backslash as a slash, so the first reaches `docs.example.test`
    // while reading as if it named another host.
    for address in [
        "https://docs.example.test\\evil.example/mcp",
        "https://docs.example.test/a\\b",
        "https://docs.example.test/\u{61c}mcp",
        "https://docs.example.test/mcp?team=\u{61c}dev",
    ] {
        assert!(admissible(address), "{address:?}");
        assert!(!address_ok(address), "{address:?}");
    }
    // Nothing a sign-in refuses is added.
    for address in [
        "ftp://localhost/mcp",
        "http://192.168.1.40/mcp",
        "https://@docs.example.test/mcp",
        "https://name:password@docs.example.test/mcp",
        "https://docs.example.test/mcp#",
        " https://docs.example.test/mcp",
        "https://docs.example.test/\u{202e}pcm",
        "",
    ] {
        assert!(!admissible(address), "{address:?}");
        assert!(!address_ok(address), "{address:?}");
    }
}

#[test]
fn a_name_is_one_to_sixty_four_characters_kept_as_typed_with_nothing_that_disguises_it() {
    for name in [
        "Team docs",
        "x",
        "Team  docs",
        "Docs: \u{e9}quipe (dev)",
        "\u{627}\u{644}\u{648}\u{62b}\u{627}\u{626}\u{642}",
        &"\u{e9}".repeat(MAX_NAME_CHARS),
    ] {
        assert!(name_ok(name), "{name:?}");
    }
    for name in [
        "",
        "   ",
        " Team docs",
        "Team docs ",
        "Team docs\u{a0}",
        "Docs\nPlease confirm",
        "Docs\u{7}",
        "Docs\u{7f}",
        "Docs\u{85}",
        &"\u{e9}".repeat(MAX_NAME_CHARS + 1),
    ] {
        assert!(!name_ok(name), "{name:?}");
    }
    for mark in [
        '\u{61c}', '\u{200e}', '\u{200f}', '\u{2028}', '\u{2029}', '\u{202a}', '\u{202b}',
        '\u{202c}', '\u{202d}', '\u{202e}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
    ] {
        assert!(!name_ok(&format!("Team{mark}docs")), "{mark:?}");
    }
    // Next to the refused ranges, and sent as typed, never normalized.
    let decomposed = "Cafe\u{301} docs";
    for name in ["Team\u{200d}docs", "Team\u{2027}docs", decomposed] {
        assert!(name_ok(name), "{name:?}");
    }
    let request = checked(|add| add.name = decomposed).unwrap();
    assert_eq!(sent(&request)["params"]["name"], decomposed);
    assert_eq!(
        checked(|add| add.name = "Team\u{2066}docs").err(),
        Some(Invalid::Name)
    );
}

#[test]
fn a_header_name_is_an_http_token_in_its_own_letter_case() {
    for name in [
        "X-API-Key",
        "x-api-key",
        "Authorization",
        "!#$%&'*+-.^_`|~09AZaz",
    ] {
        assert!(header_name_ok(name), "{name:?}");
        let request = checked(|add| {
            add.auth = Auth::Key {
                header_name: name,
                credential_id: "apikey:mcp-remote:docs.example.test-7c95f1ba",
            }
        })
        .unwrap();
        assert_eq!(sent(&request)["params"]["header_name"], name);
    }
    for name in [
        "",
        "Bad Header",
        " X-API-Key",
        "X-API-Key:",
        "X(Key)",
        "X\"Key\"",
        "X/Key",
        "X@Key",
        "X,Key",
        "X;Key",
        "X=Key",
        "X[Key]",
        "X{Key}",
        "X\\Key",
        "X?Key",
        "X<Key>",
        "X-Key\n",
        "X-Key\u{7f}",
        "\u{41a}\u{43b}\u{44e}\u{447}",
    ] {
        assert!(!header_name_ok(name), "{name:?}");
    }
}

#[test]
fn a_key_is_sent_only_for_its_own_address_and_picks_only_once_each() {
    let key = |credential_id| Auth::Key {
        header_name: "X-API-Key",
        credential_id,
    };
    // The key kept for the same host at another address, or under a
    // different case, is another address's key.
    for credential_id in [
        "apikey:mcp-remote:docs.example.test-00000000",
        "apikey:mcp-remote:192.168.10.8-477e0add",
        "apikey:MCP-REMOTE:docs.example.test-7c95f1ba",
        "mcp-remote:docs.example.test-7c95f1ba",
        "oauth:mcp:docs.example.test-7c95f1ba",
        "",
    ] {
        assert_eq!(
            checked(|add| add.auth = key(credential_id)).err(),
            Some(Invalid::Credential),
            "{credential_id:?}"
        );
    }
    // Only a key sends a header and a key id.
    for auth in [Auth::Browser, Auth::Anonymous] {
        let params = sent(&checked(|add| add.auth = auth).unwrap())["params"].clone();
        let keys: Vec<&str> = params
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(keys, ["auth", "name", "picks", "url"], "{auth:?}");
    }
    let twice = ids(&["two-picks-ada", "two-picks-ada"]);
    let empty = ids(&[""]);
    for picks in [&twice, &empty] {
        let add = Add {
            name: "Team docs",
            url: DOCS,
            auth: Auth::Anonymous,
            picks,
        };
        assert_eq!(request(&add).err(), Some(Invalid::Picks), "{picks:?}");
    }
}

fn overview_of(rows: Vec<Value>) -> Overview {
    let body = json!({
        "digest": "sha256:test",
        "connections": rows,
        "bots": [],
        "search": [],
    });
    decode_overview(&serde_json::to_vec(&body).unwrap()).unwrap()
}

/// The recorded overview row of the added server, with each key set to its
/// value, or left out for `None`.
fn added_row(changes: &[(&str, Option<Value>)]) -> Value {
    let mut row = sample(fixture_bytes!(
        "connections-app-v1.17/mcp-overview-row.json"
    ));
    let fields = row.as_object_mut().unwrap();
    for (key, value) in changes {
        match value {
            Some(value) => fields.insert((*key).into(), value.clone()),
            None => fields.remove(*key),
        };
    }
    row
}

#[test]
fn one_receipt_cannot_name_two_servers() {
    for body in [
        r#"{"connection_id":"first","connection_id":"second","state":"pending"}"#,
        r#"{"result":{"connection_id":"a","state":"auth_required","state":"pending"}}"#,
    ] {
        assert_eq!(
            reply(Auth::Anonymous, Ok(body.as_bytes().to_vec())),
            Outcome::Uncertain
        );
    }
}

#[test]
fn a_conflicting_outcome_does_not_confirm_or_rule_out_an_add() {
    for body in [
        r#"{"result":{"connection_id":"a","state":"pending"},"error":{"code":"invalid_request"}}"#,
        r#"{"connection_id":"a","state":"pending","error":{"code":"invalid_request"}}"#,
        r#"{"outcome":"declined","state":"pending"}"#,
    ] {
        assert_eq!(
            reply(Auth::Anonymous, Ok(body.as_bytes().to_vec())),
            Outcome::Uncertain
        );
    }
}

#[test]
fn an_ambiguous_overview_cannot_identify_the_new_server_by_list_order() {
    let id = "plugin-added__teamdocs";
    let pending = added_row(&[("state", Some(json!("pending")))]);
    let waiting = added_row(&[("state", Some(json!("auth_required")))]);
    for pair in [[pending.clone(), waiting.clone()], [waiting, pending]] {
        let both = overview_of(pair.into());
        assert_eq!(both.connections.len(), 2);
        assert!(!matches!(seen(&both, id, DOCS), Seen::Row(_)));
    }
    let one = overview_of(vec![added_row(&[])]);
    assert_eq!(seen(&one, id, DOCS), Seen::Row(&one.connections[0]));
}

#[test]
fn only_a_success_a_decline_or_a_refusal_standing_alone_settles_an_add() {
    let anonymous = Auth::Anonymous;
    for body in [
        // Any member named twice, even with the same value, and at any
        // level this app decides by.
        r#"{"outcome":"declined","outcome":"declined"}"#,
        r#"{"result":{"connection_id":"a","state":"pending"},"result":{"connection_id":"a","state":"pending"}}"#,
        r#"{"error":{"code":"declined","code":"invalid_request"}}"#,
        r#"{"error":{"code":"server_already_added","detail":{"connection_id":"a","connection_id":"b"}}}"#,
        r#"{"connection_id":"a","state":"pending","note":1,"note":2}"#,
        // Two answers in one: beside the wrapping, or beside each other.
        r#"{"result":{"outcome":"declined"},"outcome":"declined"}"#,
        r#"{"result":{"connection_id":"a","state":"pending"},"connection_id":"a"}"#,
        r#"{"result":{"error":{"code":"invalid_request"}},"state":"pending"}"#,
        r#"{"result":{"result":{"connection_id":"a","state":"pending"}}}"#,
        r#"{"error":{"code":"invalid_request"},"outcome":"declined"}"#,
        r#"{"outcome":"declined","connection_id":"a"}"#,
        // A member that is there with no value is there all the same.
        r#"{"connection_id":"a","state":"pending","error":null}"#,
        r#"{"connection_id":"a","state":"pending","outcome":null}"#,
        r#"{"outcome":"declined","connection_id":null}"#,
        r#"{"result":null}"#,
        // A refusal that doesn't say what it refuses.
        r#"{"error":{"message":"no code"}}"#,
        r#"{"error":{"code":7}}"#,
        r#"{"error":"invalid_request"}"#,
        r#"{"error":{"code":"invalid_request","detail":"not an object"}}"#,
        // Not an object.
        r#"[{"outcome":"declined"}]"#,
        r#"["a","pending"]"#,
    ] {
        assert_eq!(
            reply(anonymous, Ok(body.as_bytes().to_vec())),
            Outcome::Uncertain,
            "{body}"
        );
    }
    // Members nothing is decided by are passed over, and a refusal's detail
    // may be left empty.
    for (body, settled) in [
        (
            r#"{"connection_id":"a","state":"pending","queued":true}"#,
            Outcome::Added(Added {
                connection_id: "a".into(),
            }),
        ),
        (
            r#"{"result":{"connection_id":"a","state":"pending"},"id":4}"#,
            Outcome::Added(Added {
                connection_id: "a".into(),
            }),
        ),
        (
            r#"{"outcome":"declined","message":"no"}"#,
            Outcome::Refused(Refusal::Declined),
        ),
        (
            r#"{"error":{"code":"server_already_added","message":"m","detail":null}}"#,
            Outcome::Refused(Refusal::AlreadyAdded {
                connection_id: None,
            }),
        ),
        (
            r#"{"result":{"error":{"code":"unknown_agent","detail":{"why":1}}}}"#,
            Outcome::Refused(Refusal::UnknownAgent),
        ),
    ] {
        assert_eq!(
            reply(anonymous, Ok(body.as_bytes().to_vec())),
            settled,
            "{body}"
        );
    }
}

#[test]
fn an_overview_row_was_added_only_when_its_origin_says_so() {
    let overview = overview_of(vec![added_row(&[])]);
    let [row] = overview.connections.as_slice() else {
        panic!("one row");
    };
    assert_eq!(row.origin, Some(Origin::Added));
    assert!(row.added());
    assert_eq!(row.connection_id, "plugin-added__teamdocs");
    assert_eq!(row.url.as_deref(), Some(DOCS));
    for (origin, read) in [
        (None, None),
        (Some(Value::Null), None),
        (Some(json!("catalog")), Some(Origin::Other)),
        (Some(json!("Added")), Some(Origin::Other)),
        (Some(json!(7)), Some(Origin::Other)),
        (Some(json!({"kind": "added"})), Some(Origin::Other)),
    ] {
        let overview = overview_of(vec![added_row(&[("origin", origin.clone())])]);
        // An origin this app can't read never leaves the row out.
        let [row] = overview.connections.as_slice() else {
            panic!("{origin:?}: one row");
        };
        assert_eq!(row.origin, read, "{origin:?}");
        assert!(!row.added(), "{origin:?}");
    }
    // No recorded overview names an origin, so none of their rows was
    // added by its address.
    let recorded = decode_overview(fixture_bytes!("connections-app-v1.17/overview.json")).unwrap();
    assert!(!recorded.connections.is_empty());
    assert!(recorded.connections.iter().all(|row| row.origin.is_none()));
}

#[test]
fn an_adds_server_is_the_row_with_its_id_its_exact_address_and_an_added_origin() {
    let id = "plugin-added__teamdocs";
    let with = |key: &str, value: Value| added_row(&[(key, Some(value))]);
    let found = overview_of(vec![added_row(&[])]);
    assert_eq!(seen(&found, id, DOCS), Seen::Row(&found.connections[0]));
    assert!(in_list(&found, DOCS));
    // Beside another added server, one added at the address in another
    // letter case, and a catalog package's row at the same address.
    let beside = overview_of(vec![
        added_row(&[
            ("connection_id", Some(json!("plugin-added__other"))),
            ("url", Some(json!("https://192.168.10.8/mcp"))),
        ]),
        added_row(&[
            ("connection_id", Some(json!("plugin-added__lower"))),
            ("url", Some(json!("https://docs.example.test/MCP?team=dev"))),
        ]),
        added_row(&[]),
        added_row(&[
            ("connection_id", Some(json!("plugin-ck__docs"))),
            ("plugin", Some(json!("@cortexkit/plugin-docs"))),
            ("origin", None),
        ]),
    ]);
    assert_eq!(beside.connections.len(), 4);
    assert_eq!(seen(&beside, id, DOCS), Seen::Row(&beside.connections[2]));
    // The address in any other form, the id alone, or a row that wasn't
    // added: not this add's server.
    for (overview, url) in [
        (
            overview_of(vec![added_row(&[])]),
            "https://docs.example.test:443/MCP?team=dev",
        ),
        (
            overview_of(vec![added_row(&[])]),
            "https://Docs.Example.test/MCP?team=dev",
        ),
        (
            overview_of(vec![added_row(&[])]),
            "https://Docs.Example.test:443/MCP?team=dev/",
        ),
        (
            overview_of(vec![added_row(&[])]),
            "https://Docs.Example.test:443/mcp?team=dev",
        ),
        (
            overview_of(vec![with("url", json!("https://192.168.10.8/mcp"))]),
            DOCS,
        ),
        (overview_of(vec![added_row(&[("url", None)])]), DOCS),
        (overview_of(vec![added_row(&[("origin", None)])]), DOCS),
        (overview_of(vec![with("origin", json!("catalog"))]), DOCS),
        (overview_of(Vec::new()), DOCS),
    ] {
        assert_eq!(seen(&overview, id, url), Seen::Missing, "{url}");
        assert!(!in_list(&overview, url), "{url}");
    }
    // Another added server at the same address: removed and added again,
    // or replaced, even with this add's row still listed beside it, and
    // even when the add's id has a second holder too.
    let again = with("connection_id", json!("plugin-added__teamdocs-2"));
    for overview in [
        overview_of(vec![again.clone()]),
        overview_of(vec![added_row(&[]), again.clone()]),
        overview_of(vec![again.clone(), added_row(&[])]),
        overview_of(vec![added_row(&[]), added_row(&[]), again]),
    ] {
        assert_eq!(seen(&overview, id, DOCS), Seen::Replaced);
        assert!(in_list(&overview, DOCS));
    }
}

#[test]
fn a_second_holder_of_the_adds_id_leaves_the_server_unidentified_in_either_order() {
    let id = "plugin-added__teamdocs";
    let second_holders = [
        // The same row twice, or with another state.
        added_row(&[]),
        added_row(&[("state", Some(json!("active")))]),
        // At another address, or at this one but not added by it.
        added_row(&[("url", Some(json!("https://192.168.10.8/mcp")))]),
        added_row(&[("url", Some(json!("https://docs.example.test/MCP?team=dev")))]),
        added_row(&[("url", None)]),
        added_row(&[("origin", None)]),
        added_row(&[("origin", Some(json!("catalog")))]),
    ];
    for second in second_holders {
        for pair in [
            vec![added_row(&[]), second.clone()],
            vec![second.clone(), added_row(&[])],
        ] {
            let overview = overview_of(pair);
            assert_eq!(overview.connections.len(), 2, "{second}");
            // Neither identified nor shown removed.
            assert_eq!(seen(&overview, id, DOCS), Seen::Ambiguous, "{second}");
        }
    }
    // Two holders of the id, neither at this address, still say nothing
    // about whether the add's server is gone.
    let elsewhere = added_row(&[("url", Some(json!("https://192.168.10.8/mcp")))]);
    let overview = overview_of(vec![elsewhere.clone(), elsewhere]);
    assert_eq!(seen(&overview, id, DOCS), Seen::Ambiguous);
}
