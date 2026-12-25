use super::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subc_protocol::ErrorBody;

use crate::wire::{Reach, request};

fn sample(name: &str) -> Vec<u8> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/route-account-choices-v1");
    std::fs::read(dir.join(name)).unwrap()
}

fn recorded(name: &str) -> Value {
    serde_json::from_slice(&sample(name)).unwrap()
}

/// The recorded success body, `{"result": …}`, as Routing sent it.
fn body(recording: &Value) -> Vec<u8> {
    serde_json::to_vec(&recording["reply"]).unwrap()
}

fn refusal(recording: &Value) -> CallError {
    CallError::Module(serde_json::from_value::<ErrorBody>(recording["refusal"].clone()).unwrap())
}

/// One edit to a recorded reply's `result`.
type Change = fn(&mut Value);

/// `every-provider.json`'s reply after `change` edits its `result`.
fn every_provider_with(change: impl FnOnce(&mut Value)) -> Result<Choices, Failure> {
    let mut recording = recorded("every-provider.json");
    change(&mut recording["reply"]["result"]);
    Query::every_provider().reply(&body(&recording))
}

/// Whether a read failed because the JSON did not have the reply's shape.
/// serde_json files some of these under different categories, so the
/// category is not compared.
fn misshapen(read: &Result<Choices, Failure>) -> bool {
    matches!(read, Err(Failure::Malformed(Malformed::Shape(_))))
}

fn ids(choices: &Choices) -> Vec<(&str, Vec<&str>)> {
    choices
        .providers
        .iter()
        .map(|listed| {
            (
                listed.provider.as_str(),
                listed
                    .accounts
                    .iter()
                    .map(|account| account.account_id.as_str())
                    .collect(),
            )
        })
        .collect()
}

#[test]
fn account_choices_are_the_published_recordings() {
    let manifest = String::from_utf8(sample("SHA256SUMS")).unwrap();
    assert_eq!(
        hex::encode(Sha256::digest(&manifest)),
        "2b59d5c836e4c788bbef995f79daff7bd05c0bab6311455f5da8e640f739c05a"
    );
    assert_eq!(manifest.lines().count(), 8);
    for line in manifest.lines() {
        let (digest, name) = line.split_once("  ").unwrap();
        assert_eq!(hex::encode(Sha256::digest(sample(name))), digest, "{name}");
    }
}

/// The read is sent the way Settings' `route.what_if` check is: only on this
/// computer, through whichever module provides routing, under its own name.
#[test]
fn the_read_is_a_routing_read_on_this_computer() {
    let op = Op::RoutingAccountChoices;
    assert_eq!(op.name(), "route.account_choices");
    assert_eq!(op.module(), Op::RoutingWhatIf.module());
    assert_eq!(
        (op.reach(), op.far_module()),
        (Op::RoutingWhatIf.reach(), Op::RoutingWhatIf.far_module())
    );
    assert_eq!((op.reach(), op.far_module()), (Reach::ThisComputer, None));
}

#[test]
fn the_global_page_sends_empty_params_and_a_provider_page_its_exact_provider() {
    let (_, _, global) = request(Op::RoutingAccountChoices, &Query::every_provider());
    assert_eq!(
        global,
        br#"{"method":"route.account_choices","params":{}}"#.as_slice()
    );
    let (_, _, one) = request(Op::RoutingAccountChoices, &Query::provider("anthropic"));
    assert_eq!(
        one,
        br#"{"method":"route.account_choices","params":{"provider":"anthropic"}}"#.as_slice()
    );
    for (name, query) in [
        ("every-provider.json", Query::every_provider()),
        ("paired-app.json", Query::every_provider()),
        ("not-ready.json", Query::every_provider()),
        ("agent-scoped-refused.json", Query::every_provider()),
        ("provider-filter.json", Query::provider("anthropic")),
        (
            "gateway-account.json",
            Query::provider("anthropic-gw-example"),
        ),
        ("unknown-provider.json", Query::provider("example-missing")),
    ] {
        let (_, _, bytes) = request(Op::RoutingAccountChoices, &query);
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            recorded(name)["request"],
            "{name}"
        );
    }
    // The provider goes out byte for byte, untrimmed.
    let (_, _, spaced) = request(Op::RoutingAccountChoices, &Query::provider(" open ai "));
    assert_eq!(
        serde_json::from_slice::<Value>(&spaced).unwrap()["params"],
        json!({"provider": " open ai "})
    );
}

#[test]
fn every_provider_keeps_routings_order_kinds_seats_and_conditions() {
    let choices = Query::every_provider()
        .reply(&body(&recorded("every-provider.json")))
        .unwrap();
    assert_eq!(
        ids(&choices),
        [
            (
                "anthropic",
                vec![
                    "acct-anthropic-a",
                    "acct-anthropic-b",
                    "apikey:anthropic:example"
                ]
            ),
            ("anthropic-gw-example", vec!["gateway:anthropic-gw-example"]),
            ("openai", vec!["acct-openai-workspace"]),
        ]
    );
    let accounts: Vec<&Account> = choices
        .providers
        .iter()
        .flat_map(|listed| &listed.accounts)
        .collect();
    assert_eq!(
        accounts.iter().map(|a| a.kind).collect::<Vec<_>>(),
        [
            Kind::SignIn,
            Kind::SignIn,
            Kind::ApiKey,
            Kind::Gateway,
            Kind::SignIn
        ]
    );
    assert_eq!(
        accounts
            .iter()
            .map(|a| a.sign_ins.len())
            .collect::<Vec<_>>(),
        [1, 1, 1, 1, 2]
    );
    let reauth = &accounts[1].sign_ins[0];
    assert_eq!(reauth.condition.as_deref(), Some("needs_reauth"));
    assert_eq!(reauth.org_name, None);
    assert!(!reauth.usable());
    assert!(
        accounts
            .iter()
            .enumerate()
            .filter(|(at, _)| *at != 1)
            .all(|(_, account)| account.sign_ins.iter().all(SignIn::usable))
    );
    let first = &accounts[0].sign_ins[0];
    assert_eq!(first.email.as_deref(), Some("person-a@example.com"));
    assert_eq!(first.org_name.as_deref(), Some("Example Org"));
    assert_eq!(first.plan.as_deref(), Some("max_20x"));
    // A paired app's connection gets the same answer.
    let paired = Query::every_provider()
        .reply(&body(&recorded("paired-app.json")))
        .unwrap();
    assert_eq!(paired, choices);
}

#[test]
fn a_provider_page_reads_only_its_own_provider() {
    let filtered = recorded("provider-filter.json");
    let choices = Query::provider("anthropic")
        .reply(&body(&filtered))
        .unwrap();
    assert_eq!(
        ids(&choices),
        [(
            "anthropic",
            vec![
                "acct-anthropic-a",
                "acct-anthropic-b",
                "apikey:anthropic:example"
            ]
        )]
    );
    let gateway = recorded("gateway-account.json");
    let choices = Query::provider("anthropic-gw-example")
        .reply(&body(&gateway))
        .unwrap();
    assert_eq!(choices.providers[0].accounts[0].kind, Kind::Gateway);
    let other = Err(Failure::Malformed(Malformed::OtherProvider));
    assert_eq!(Query::provider("openai").reply(&body(&filtered)), other);
    assert_eq!(Query::provider("anthropic").reply(&body(&gateway)), other);
    assert_eq!(Query::provider("Anthropic").reply(&body(&filtered)), other);
    assert_eq!(Query::provider("anthropic ").reply(&body(&filtered)), other);
    assert_eq!(
        Query::provider("anthropic").reply(&body(&recorded("every-provider.json"))),
        other
    );
}

#[test]
fn no_accounts_is_an_answer_and_not_a_failure() {
    let choices = Query::provider("example-missing")
        .reply(&body(&recorded("unknown-provider.json")))
        .unwrap();
    assert!(choices.providers.is_empty());
    assert_eq!(
        Query::every_provider().reply(br#"{"result":{"providers":[]}}"#),
        Ok(Choices { providers: vec![] })
    );
}

#[test]
fn refusals_fail_the_read_and_keep_only_their_code() {
    let not_ready = recorded("not-ready.json");
    assert_eq!(Failure::of_call(&refusal(&not_ready)), Failure::NotReady);
    for (name, code) in [
        ("unknown-member.json", "invalid_request"),
        ("agent-scoped-refused.json", "not_permitted"),
    ] {
        let recording = recorded(name);
        let failure = Failure::of_call(&refusal(&recording));
        assert_eq!(failure, Failure::Refused(code.into()), "{name}");
        let message = recording["refusal"]["message"].as_str().unwrap();
        assert!(!failure.to_string().contains(message), "{name}");
    }
    // The member the refused request carried is not one this app can send.
    let sent = serde_json::to_value(Query::provider("openai")).unwrap();
    assert_eq!(sent, json!({"provider": "openai"}));
    let unprovided = CallError::CapabilityUnprovided {
        capability: "routing/v1".into(),
    };
    assert_eq!(Failure::of_call(&unprovided), Failure::Unreachable);
}

/// The window's catalog still named module A when the read was asked for,
/// but routing had moved to module B by the time the call went out: B's
/// answer is refused, even though it is a good reply.
#[test]
fn a_reply_from_a_module_other_than_the_one_asked_is_refused() {
    let bytes = body(&recorded("every-provider.json"));
    let query = Query::every_provider();
    assert_eq!(
        query.accept("routing-a", "routing-b", &bytes),
        Err(Failure::OtherModule)
    );
    assert_eq!(
        query.accept("routing-a", "routing-a", &bytes),
        query.reply(&bytes)
    );
    assert!(query.accept("routing-a", "routing-a", &bytes).is_ok());
}

#[test]
fn an_unknown_member_at_any_level_fails_the_read() {
    assert!(every_provider_with(|_| {}).is_ok());
    let cases: [(&str, Change); 5] = [
        ("result", |result| result["next"] = json!(null)),
        ("provider", |result| {
            result["providers"][0]["label"] = json!("Anthropic")
        }),
        ("account", |result| {
            result["providers"][0]["accounts"][0]["label"] = json!("Work")
        }),
        ("sign-in", |result| {
            result["providers"][0]["accounts"][0]["sign_ins"][0]["label"] = json!("Work")
        }),
        ("sign-in id", |result| {
            result["providers"][2]["accounts"][0]["sign_ins"][1]["credential_id"] = json!("c-1")
        }),
    ];
    for (level, change) in cases {
        let read = every_provider_with(change);
        assert!(misshapen(&read), "{level}: {read:?}");
    }
    let mut recording = recorded("every-provider.json");
    recording["reply"]["id"] = json!(1);
    assert!(misshapen(&Query::every_provider().reply(&body(&recording))));
    // A bare reply, without its `{"result": …}`, is not a success body.
    let bare = serde_json::to_vec(&recorded("every-provider.json")["reply"]["result"]).unwrap();
    assert!(misshapen(&Query::every_provider().reply(&bare)));
}

/// A derived struct decoder also takes a JSON array, reading its members by
/// position. Every object in the reply must be a JSON object, so a reply
/// whose objects were turned into arrays is unreadable at each level. The
/// same members written as objects are read, so only the array is refused.
#[test]
fn a_positional_array_is_not_an_object_at_any_level() {
    let sign_in =
        r#"{"email":"a@example.com","org_name":"Example","plan":"pro","condition":"needs_reauth"}"#;
    let account = format!(r#"{{"account_id":"acct-x","kind":"sign_in","sign_ins":[{sign_in}]}}"#);
    let provider = format!(r#"{{"provider":"openai","accounts":[{account}]}}"#);
    let objects = format!(r#"{{"result":{{"providers":[{provider}]}}}}"#);
    let read = Query::every_provider().reply(objects.as_bytes()).unwrap();
    assert_eq!(
        read.providers[0].accounts[0].sign_ins[0]
            .condition
            .as_deref(),
        Some("needs_reauth")
    );
    let cases = [
        ("envelope", r#"[{"providers":[]}]"#.to_owned()),
        ("result", r#"{"result":[[]]}"#.to_owned()),
        (
            "provider",
            format!(r#"{{"result":{{"providers":[["openai",[{account}]]]}}}}"#),
        ),
        (
            "account",
            format!(
                r#"{{"result":{{"providers":[{{"provider":"openai","accounts":[["acct-x","sign_in",[{sign_in}]]]}}]}}}}"#
            ),
        ),
        (
            "sign-in",
            r#"{"result":{"providers":[{"provider":"openai","accounts":[{"account_id":"acct-x","kind":"sign_in","sign_ins":[["a@example.com","Example","pro","needs_reauth"]]}]}]}}"#
                .to_owned(),
        ),
    ];
    let accepted: Vec<&str> = cases
        .iter()
        .filter(|(_, bytes)| !misshapen(&Query::every_provider().reply(bytes.as_bytes())))
        .map(|(level, _)| *level)
        .collect();
    assert!(
        accepted.is_empty(),
        "arrays read as objects at: {accepted:?}"
    );
}

/// A member named twice in one object is unreadable, not the last one wins.
#[test]
fn a_repeated_member_fails_the_read() {
    let cases = [
        (
            "envelope",
            r#"{"result":{"providers":[]},"result":{"providers":[]}}"#,
        ),
        ("result", r#"{"result":{"providers":[],"providers":[]}}"#),
        (
            "provider",
            r#"{"result":{"providers":[{"provider":"a","provider":"b","accounts":[]}]}}"#,
        ),
        (
            "account",
            r#"{"result":{"providers":[{"provider":"a","accounts":[{"account_id":"x","account_id":"y","kind":"api_key","sign_ins":[{}]}]}]}}"#,
        ),
        (
            "sign-in",
            r#"{"result":{"providers":[{"provider":"a","accounts":[{"account_id":"x","kind":"api_key","sign_ins":[{"plan":"a","plan":"b"}]}]}]}}"#,
        ),
    ];
    for (level, bytes) in cases {
        let read = Query::every_provider().reply(bytes.as_bytes());
        assert!(misshapen(&read), "{level}: {read:?}");
    }
}

#[test]
fn null_is_not_a_missing_member() {
    for member in ["email", "org_name", "plan", "condition"] {
        let read = every_provider_with(|result| {
            result["providers"][0]["accounts"][0]["sign_ins"][0][member] = Value::Null
        });
        assert!(misshapen(&read), "{member}: {read:?}");
    }
    for (place, change) in [
        (
            "providers",
            (|result: &mut Value| result["providers"] = Value::Null) as Change,
        ),
        ("accounts", |result| {
            result["providers"][0]["accounts"] = Value::Null
        }),
        ("account_id", |result| {
            result["providers"][0]["accounts"][0]["account_id"] = Value::Null
        }),
        ("sign_ins", |result| {
            result["providers"][0]["accounts"][0]["sign_ins"] = Value::Null
        }),
        ("kind", |result| {
            result["providers"][0]["accounts"][0]["kind"] = Value::Null
        }),
    ] {
        let read = every_provider_with(change);
        assert!(misshapen(&read), "{place}: {read:?}");
    }
    // Leaving every optional member out is a usable sign-in with no details.
    let read = every_provider_with(|result| {
        result["providers"][0]["accounts"][2]["sign_ins"] = json!([{}])
    })
    .unwrap();
    let key = &read.providers[0].accounts[2];
    assert_eq!(key.kind, Kind::ApiKey);
    assert_eq!(key.sign_ins, [SignIn::default()]);
    assert!(key.sign_ins[0].usable());
}

#[test]
fn a_missing_or_mistyped_member_fails_the_read() {
    let cases: [(&str, Change); 6] = [
        ("no providers", |result| {
            result.as_object_mut().unwrap().remove("providers");
        }),
        ("no kind", |result| {
            result["providers"][0]["accounts"][0]
                .as_object_mut()
                .unwrap()
                .remove("kind");
        }),
        ("no sign_ins", |result| {
            result["providers"][0]["accounts"][0]
                .as_object_mut()
                .unwrap()
                .remove("sign_ins");
        }),
        ("a sign-in that is a string", |result| {
            result["providers"][0]["accounts"][0]["sign_ins"] = json!(["person-a@example.com"])
        }),
        ("an email that is a number", |result| {
            result["providers"][0]["accounts"][0]["sign_ins"][0]["email"] = json!(7)
        }),
        ("accounts that are an object", |result| {
            result["providers"][0]["accounts"] = json!({})
        }),
    ];
    for (case, change) in cases {
        let read = every_provider_with(change);
        assert!(misshapen(&read), "{case}: {read:?}");
    }
}

#[test]
fn an_unrecognized_kind_fails_the_read() {
    for kind in ["oauth", "SignIn", "sign-in", ""] {
        let read = every_provider_with(|result| {
            result["providers"][0]["accounts"][0]["kind"] = json!(kind)
        });
        assert!(misshapen(&read), "{kind:?}: {read:?}");
    }
}

#[test]
fn an_account_without_sign_ins_fails_the_read() {
    for kind in ["sign_in", "api_key", "gateway"] {
        let read = every_provider_with(|result| {
            let account = &mut result["providers"][0]["accounts"][0];
            account["kind"] = json!(kind);
            account["sign_ins"] = json!([]);
        });
        assert_eq!(
            read,
            Err(Failure::Malformed(Malformed::NoSignIns)),
            "{kind}"
        );
    }
}

#[test]
fn a_blank_account_id_or_provider_fails_the_read() {
    for blank in ["", " ", "\t\n"] {
        let id = every_provider_with(|result| {
            result["providers"][1]["accounts"][0]["account_id"] = json!(blank)
        });
        assert_eq!(
            id,
            Err(Failure::Malformed(Malformed::BlankAccountId)),
            "{blank:?}"
        );
        let provider =
            every_provider_with(|result| result["providers"][1]["provider"] = json!(blank));
        assert_eq!(
            provider,
            Err(Failure::Malformed(Malformed::BlankProvider)),
            "{blank:?}"
        );
    }
}

#[test]
fn a_repeated_provider_or_an_id_repeated_within_one_provider_fails_the_read() {
    let provider = every_provider_with(|result| {
        let openai = result["providers"][2].clone();
        result["providers"].as_array_mut().unwrap().push(openai);
    });
    assert_eq!(
        provider,
        Err(Failure::Malformed(Malformed::RepeatedProvider))
    );
    let id = every_provider_with(|result| {
        result["providers"][0]["accounts"][1]["account_id"] = json!("acct-anthropic-a")
    });
    assert_eq!(id, Err(Failure::Malformed(Malformed::RepeatedAccountId)));
    // Even a provider page refuses its own provider listed twice.
    let mut filtered = recorded("provider-filter.json");
    let anthropic = filtered["reply"]["result"]["providers"][0].clone();
    filtered["reply"]["result"]["providers"]
        .as_array_mut()
        .unwrap()
        .push(anthropic);
    assert_eq!(
        Query::provider("anthropic").reply(&body(&filtered)),
        Err(Failure::Malformed(Malformed::RepeatedProvider))
    );
    // The same id under two providers is one account the global page shows
    // for both, not a repeat.
    let shared = every_provider_with(|result| {
        result["providers"][2]["accounts"][0]["account_id"] = json!("acct-anthropic-a")
    })
    .unwrap();
    assert_eq!(ids(&shared)[2], ("openai", vec!["acct-anthropic-a"]));
}

#[test]
fn blank_details_read_as_absent_and_kept_details_stay_exact() {
    let read = every_provider_with(|result| {
        result["providers"][0]["accounts"][1]["sign_ins"] = json!([
            {"email": "", "org_name": "  ", "plan": "\t", "condition": " \n"},
            {"email": " person-b@example.com ", "org_name": "Example  Org", "condition": " needs_reauth"},
        ])
    })
    .unwrap();
    let [blank, kept] = read.providers[0].accounts[1].sign_ins.as_slice() else {
        panic!("expected two sign-ins")
    };
    assert_eq!(blank, &SignIn::default());
    // A blank condition is no condition: the sign-in is usable.
    assert!(blank.usable());
    assert_eq!(kept.email.as_deref(), Some(" person-b@example.com "));
    assert_eq!(kept.org_name.as_deref(), Some("Example  Org"));
    assert_eq!(kept.plan, None);
    assert_eq!(kept.condition.as_deref(), Some(" needs_reauth"));
    assert!(!kept.usable());
}

#[test]
fn identical_sign_ins_are_each_a_seat() {
    let read = every_provider_with(|result| {
        let seat = result["providers"][2]["accounts"][0]["sign_ins"][0].clone();
        result["providers"][2]["accounts"][0]["sign_ins"] = json!([seat.clone(), seat]);
    })
    .unwrap();
    let seats = &read.providers[2].accounts[0].sign_ins;
    assert_eq!(seats.len(), 2);
    assert_eq!(seats[0], seats[1]);
}

#[test]
fn accepted_ids_and_providers_stay_byte_exact() {
    let id = " acct\u{00e9}-x\t";
    let provider = "Open-AI";
    let read = every_provider_with(|result| {
        result["providers"][2]["provider"] = json!(provider);
        result["providers"][2]["accounts"][0]["account_id"] = json!(id);
    })
    .unwrap();
    assert_eq!(read.providers[2].provider, provider);
    assert_eq!(read.providers[2].accounts[0].account_id, id);
}

/// What is logged about a failed read names no account, email or
/// organization from the reply, even when serde's own error would quote it.
#[test]
fn a_failure_quotes_nothing_from_the_reply() {
    let failures = [
        every_provider_with(|result| {
            result["providers"][0]["accounts"][0]["sign_ins"] = json!("person-a@example.com")
        }),
        every_provider_with(|result| {
            result["providers"][0]["accounts"][0]["kind"] = json!("person-a@example.com")
        }),
        every_provider_with(|result| {
            result["providers"][0]["accounts"][1]["account_id"] = json!("acct-anthropic-a")
        }),
        Query::provider("openai").reply(&body(&recorded("provider-filter.json"))),
    ];
    for failure in failures {
        let words = failure.unwrap_err().to_string();
        for private in [
            "person-a",
            "acct-anthropic",
            "Example",
            "anthropic",
            "openai",
        ] {
            assert!(!words.contains(private), "{words}");
        }
    }
}
