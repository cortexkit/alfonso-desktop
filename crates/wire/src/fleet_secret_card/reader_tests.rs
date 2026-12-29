//! Reading fleet secret-use cards: Approvals' served v1.7 recordings read
//! through the ordinary card reader, and every way a card or a statement
//! can be refused, each beside a control that reads.

use serde_json::{Value, json};

use super::samples::{self, V17, card, changed, record, record_of, with_statement};
use crate::wire::consent::{AnswerRequest, Card};
use crate::wire::secret_rule::Rule;
use crate::wire::vault_approval::Duration;
use crate::wire::vault_cards::{
    FleetUse, LocalTarget, SecretUse, StatementVersion, VaultCard, fleet_marked,
};

/// The fleet request a readable fleet card carries.
fn fleet(card: &Card) -> &FleetUse {
    match &card.vault {
        Some(Ok(VaultCard::FleetSecretUse(fleet))) => fleet,
        other => panic!("{}: not a readable fleet card: {other:?}", card.id),
    }
}

/// Whether `record` reads as an unreadable fleet card: marked, nothing
/// readable and Allow refused. Its one Decline is built whenever the card's
/// own deadline can be read; with none, the card takes no answer at all.
fn refused(record: &Value) -> Card {
    let card = card(record);
    assert!(matches!(card.vault, Some(Err(_))), "read: {:?}", card.vault);
    assert!(card.fleet.is_some(), "a refused fleet card stays marked");
    assert!(AnswerRequest::new(&card, "allow", Vec::new()).is_err());
    assert_eq!(
        AnswerRequest::new(&card, "decline", Vec::new()).is_ok(),
        card.fleet.as_deref().unwrap().deadline().is_some(),
        "{:?}",
        record.get("expiresAtMs")
    );
    card
}

/// Both sets use the same file name. The statement's `agent_id`, not the
/// file name, tells us whether the vault is asking on Cedar's behalf.
#[test]
fn the_recorded_ssh_request_names_cedar_without_changing_the_duration() {
    let _on = super::allow_for_tests();
    for (set, file, agent) in [
        (samples::V18, "local-v2-ssh-get.json", Some("agent-A")),
        (samples::V18, "null-agent-local-v2-ssh-get.json", None),
        (V17, "local-v2-ssh-get.json", None),
    ] {
        let shell = samples::historical(record_of(set, file));
        let card = card(&shell);
        let decoded = &fleet(&card).item.decoded;
        assert_eq!(decoded.version, StatementVersion::LocalV2);
        assert_eq!(decoded.durations, [Duration::Once]);
        assert_eq!(decoded.agent_id.as_deref(), agent);
        assert_eq!(card.agent.as_deref(), agent);
        for route in [super::Route::Local, super::Route::Paired] {
            let refusal = super::allow_eligibility(&card, route).err();
            assert_eq!(
                refusal,
                agent.is_none().then_some(super::Refusal::NoFonso),
                "{set}/{file}"
            );
        }
    }
}

/// Every served v1.9 fleet card reads: its one statement, the durations it
/// offers and no other, its Fonso or none, and the computer it names.
#[test]
fn every_served_fleet_card_reads_with_only_the_durations_it_offers() {
    use Duration::{Once, Session};
    let named = Some("agent-A");
    for (name, version, durations, agent) in [
        (
            "v4-get.json",
            StatementVersion::V4,
            &[Once, Session][..],
            named,
        ),
        (
            "v4-flat-host-get.json",
            StatementVersion::V4,
            &[Once, Session],
            named,
        ),
        (
            "v4-flat-prefix-get.json",
            StatementVersion::V4,
            &[Once, Session],
            named,
        ),
        (
            "v4-flat-login-get.json",
            StatementVersion::V4,
            &[Once, Session],
            named,
        ),
        (
            "v4-unsigned-get.json",
            StatementVersion::V4,
            &[Once, Session],
            named,
        ),
        (
            "vault-worker-get.json",
            StatementVersion::V4,
            &[Once, Session],
            named,
        ),
        (
            "local-desktop-v4-get.json",
            StatementVersion::V4,
            &[Once, Session],
            named,
        ),
        (
            "local-desktop-v4-list.json",
            StatementVersion::V4,
            &[Once, Session],
            named,
        ),
        (
            "local-v2-get.json",
            StatementVersion::LocalV2,
            &[Once],
            named,
        ),
        (
            "local-desktop-local-v2-get.json",
            StatementVersion::LocalV2,
            &[Once],
            named,
        ),
        (
            "local-desktop-local-v2-list.json",
            StatementVersion::LocalV2,
            &[Once],
            named,
        ),
        (
            "local-v2-ssh-get.json",
            StatementVersion::LocalV2,
            &[Once],
            named,
        ),
        (
            "null-agent-v4-get.json",
            StatementVersion::V4,
            &[Once, Session],
            None,
        ),
        (
            "null-agent-local-v2-sudo-get.json",
            StatementVersion::LocalV2,
            &[Once],
            None,
        ),
        (
            "null-agent-local-v2-ssh-get.json",
            StatementVersion::LocalV2,
            &[Once],
            None,
        ),
    ] {
        let record = record(name);
        let card = card(&record);
        let fleet = fleet(&card);
        let decoded = &fleet.item.decoded;
        assert_eq!(decoded.version, version, "{name}");
        assert_eq!(decoded.durations, durations, "{name}");
        assert_eq!(decoded.agent_id.as_deref(), agent, "{name}");
        assert_eq!(decoded.asking_member_id, None, "{name}");
        assert_eq!(
            decoded.member_id,
            record["secretUse"]["computer"]["member_id"]
                .as_str()
                .unwrap(),
            "{name}"
        );
        assert_eq!(
            fleet.item.statement_b64url,
            record["secretUse"]["items"][0]["statement_b64url"]
        );
        assert_eq!(
            card.expires_at,
            Some(decoded.request_expires_at_ms),
            "{name}"
        );
        // The raw filing stays apart from what the card shows.
        let filing = card.fleet.as_deref().expect("marked");
        assert_eq!(
            filing.requester_label(),
            Some(&json!(super::VAULT)),
            "{name}"
        );
        assert_eq!(card.requester, "Credential Vault", "{name}");
        assert_eq!(
            filing.subject_agent().and_then(Value::as_str),
            agent,
            "{name}"
        );
        assert_eq!(filing.created_at_ms(), record.get("createdAtMs"), "{name}");
        // A secret-use card omits its round on its first filing.
        assert_eq!((filing.round(), card.round), (None, 0), "{name}");
        // Decline still answers it, as before; Allow never through here.
        assert!(
            AnswerRequest::new(&card, "allow", Vec::new()).is_err(),
            "{name}"
        );
        assert!(
            AnswerRequest::new(&card, "decline", Vec::new()).is_ok(),
            "{name}"
        );
    }
    let sudo = card(&record("local-v2-get.json"));
    let SecretUse::Local(local) = &fleet(&sudo).item.decoded.use_ else {
        panic!("sudo reads as a program");
    };
    assert_eq!(
        local.target,
        LocalTarget::Sudo {
            user: "root".into()
        }
    );
    assert_eq!(fleet(&sudo).computer.name, "Study computer");
    let unknown = card(&record("unmatched-member-get.json"));
    assert_eq!(
        fleet(&unknown).computer.name,
        "Unknown computer \u{2039}33333333\u{203a}"
    );
    assert_eq!(fleet(&unknown).computer.name_source, "unknown");
    assert!(fleet(&unknown).computer.machine_id.is_none());
    let _on = super::allow_for_tests();
    for route in [super::Route::Local, super::Route::Paired] {
        assert_eq!(
            super::allow_eligibility(&unknown, route).err(),
            Some(super::Refusal::Machine)
        );
    }
    assert!(AnswerRequest::new(&unknown, "decline", Vec::new()).is_ok());
}

/// The earlier pinned sets, filed by the coding tools rather than the
/// vault, still decode the same way: as historical controls only, never as
/// cards any Allow may follow.
#[test]
fn earlier_recordings_decode_as_controls() {
    for set in [
        "secret-use-fleet-statements-v1.3",
        "secret-use-fleet-statements-v1.4",
    ] {
        for name in ["v4-get.json", "local-v2-get.json", "v4-flat-host-get.json"] {
            let raw = record_of(set, name);
            refused(&raw);
            let card = card(&samples::historical(raw));
            fleet(&card);
            let filing = card.fleet.as_deref().unwrap();
            assert_eq!(
                filing.requester_label(),
                Some(&json!("reserved:aft")),
                "{set}/{name}"
            );
            let _on = super::allow_for_tests();
            assert_eq!(
                super::allow_eligibility(&card, super::Route::Paired).err(),
                Some(super::Refusal::Filer),
                "{set}/{name}"
            );
        }
    }
}

/// The served shell each refused statement is filed on, and the shell's
/// own statement, which reads: the positive control for every rule.
fn shell_for(statement: &Value) -> Value {
    let name = match (statement["v"].as_str(), statement["use"].as_str()) {
        (Some("ck-secret-local-use-statement/v2"), Some("ssh_sign")) => "local-v2-ssh-get.json",
        (Some("ck-secret-local-use-statement/v2"), _) => "local-v2-get.json",
        _ => "v4-get.json",
    };
    let shell = record(name);
    fleet(&card(&shell));
    fleet(&card(&with_statement(&shell, &samples::statement(&shell))));
    shell
}

/// Every statement Approvals refuses at filing, put on its served shell
/// with the card kept consistent around it, is unreadable, marked and can
/// only be declined.
#[test]
fn every_filing_refusal_is_unreadable_marked_and_decline_only() {
    let mut seen = 0;
    for name in [
        "v4-filing-refusals.json",
        "v4-flat-filing-refusals.json",
        "local-v2-filing-refusals.json",
        "local-v2-ssh-filing-refusals.json",
        "local-v2-ssh-fleet-durations-refusal.json",
    ] {
        let file = samples::recording(V17, name);
        for case in file["cases"].as_array().unwrap() {
            for item in case["request"]["params"]["secret_use"]["items"]
                .as_array()
                .unwrap()
            {
                let statement = samples::decode(item["statement_b64url"].as_str().unwrap());
                let shell = shell_for(&statement);
                refused(&with_statement(&shell, &statement));
                seen += 1;
            }
        }
    }
    // Four v4, three flat v4, three sudo, four ssh and both ssh duration sets.
    assert_eq!(seen, 16);

    // Test the same SSH refusals on a real named card. Without the matching
    // subject they could be refused just because the two identities differ.
    let shell = record("local-v2-ssh-get.json");
    fleet(&card(&shell));
    for (name, count) in [
        ("local-v2-ssh-filing-refusals.json", 4),
        ("local-v2-ssh-fleet-durations-refusal.json", 2),
    ] {
        let file = samples::recording(samples::V18, name);
        let cases = file["cases"].as_array().unwrap();
        assert_eq!(cases.len(), count);
        for case in cases {
            let items = case["request"]["params"]["secret_use"]["items"]
                .as_array()
                .unwrap();
            assert_eq!(items.len(), 1);
            let statement = samples::decode(items[0]["statement_b64url"].as_str().unwrap());
            assert_eq!(statement["agent_id"], "agent-A");
            refused(&with_statement(&shell, &statement));
        }
    }
}

/// One member of a served v4 statement changed at a time.
#[test]
fn each_v4_statement_rule_refuses_and_its_control_reads() {
    let shell = record("v4-get.json");
    let reads = |record: &Value| fleet(&card(record)).item.decoded.clone();
    // Positive controls: each duration set the vault may offer.
    for (offered, kept) in [
        (json!(["once"]), vec![Duration::Once]),
        (json!(["session"]), vec![Duration::Session]),
        (
            json!(["once", "session"]),
            vec![Duration::Once, Duration::Session],
        ),
    ] {
        let statement = reads(&changed(&shell, |s| s["durations"] = offered.clone()));
        assert_eq!(statement.durations, kept);
    }
    // An extended login with several origins, and a flat login.
    let login = reads(&changed(&shell, |s| {
        s["secret"]["kind"] = json!("site_login");
        s["use"] = json!({"origins": ["https://a.example.test", "https://b.example.test"]});
    }));
    assert_eq!(
        login.use_,
        SecretUse::Login {
            origins: vec![
                "https://a.example.test".into(),
                "https://b.example.test".into()
            ]
        }
    );
    for change in [
        // Not exactly a fleet statement.
        (|s: &mut Value| s["mode"] = json!("forwarded")) as fn(&mut Value),
        |s| s["mode"] = json!("Fleet"),
        |s| {
            s.as_object_mut().unwrap().remove("mode");
        },
        |s| s["asking_member_id"] = json!("fed-computer:44444444444444444444444444444444"),
        // Not the issuing vault's own member id.
        |s| s["member_id"] = json!("fed-computer:2222222222222222222222222222222A"),
        |s| s["member_id"] = json!("fed-computer:222222222222222222222222222222"),
        |s| s["member_id"] = json!("fed-phone:22222222222222222222222222222222"),
        // Durations outside once, hour and session, empty or repeated.
        |s| s["durations"] = json!([]),
        |s| s["durations"] = json!(["once", "once"]),
        |s| s["durations"] = json!(["hour", "hour"]),
        |s| s["durations"] = json!(["once", "permanent"]),
        |s| s["durations"] = json!(["version"]),
        // A Fonso member that is missing, empty or not text.
        |s| {
            s.as_object_mut().unwrap().remove("agent_id");
        },
        |s| s["agent_id"] = json!(""),
        |s| s["agent_id"] = json!(7),
        // A deadline that isn't a safe whole number of milliseconds.
        |s| s["request_expires_at_ms"] = json!(-1),
        |s| s["request_expires_at_ms"] = json!(9_007_199_254_740_992_u64),
        |s| s["request_expires_at_ms"] = json!(1_700_000_600_000.5),
        |s| s["request_expires_at_ms"] = json!("1700000600000"),
        // A wildcard written in the simple form.
        |s| s["use"] = json!({"host": "*.example.test", "path_prefix": "", "location": "authorization_bearer"}),
        // A simple form that doesn't fit the secret's kind.
        |s| {
            s["secret"]["kind"] = json!("site_login");
            s["use"] = json!({"host": "api.example.test", "path_prefix": "", "location": "authorization_bearer"});
        },
        |s| s["use"] = json!({"origin": "https://login.example.test"}),
        // A kind this app can't name.
        |s| s["secret"]["kind"] = json!("database_password"),
        // An extra member.
        |s| s["note"] = json!("x"),
    ] {
        refused(&changed(&shell, change));
    }
    // The card's deadline must be the statement's, though both are valid.
    let mut later = shell.clone();
    later["expiresAtMs"] = json!(1_700_000_600_001_i64);
    refused(&later);
}

/// A fleet card for a port or an IP address reads with it and takes an Allow,
/// on this computer and for a paired one.
#[test]
fn a_fleet_card_for_a_port_or_an_ip_address_can_be_allowed() {
    let shell = record("v4-get.json");
    let _on = super::allow_for_tests();
    for (host, port, text) in [
        ("api.example.test", None, "api.example.test/v1"),
        ("api.example.test", Some(8443), "api.example.test:8443/v1"),
        ("192.0.2.10", None, "192.0.2.10/v1"),
        ("2001:db8::1", Some(8443), "[2001:db8::1]:8443/v1"),
    ] {
        let record = changed(&shell, |s| {
            s["use"] =
                json!({"host": host, "path_prefix": "/v1", "location": "authorization_bearer"});
            if let Some(port) = port {
                s["use"]["port"] = json!(port);
            }
        });
        let card = card(&record);
        for route in [super::Route::Local, super::Route::Paired] {
            let fleet = super::allow_eligibility(&card, route).unwrap();
            let SecretUse::ApiKey { rules, .. } = &fleet.item.decoded.use_ else {
                panic!("{:?}", fleet.item.decoded.use_)
            };
            assert_eq!(rules.iter().map(Rule::text).collect::<Vec<_>>(), [text]);
        }
    }
    refused(&changed(&shell, |s| {
        s["use"] = json!({"host": "api.example.test", "path_prefix": "/v1", "location": "authorization_bearer", "port": 443});
    }));
}

/// A card's own deadline that is missing, not a number, negative or past
/// what every reader keeps exactly, or that disagrees with its statement's
/// either way, leaves nothing readable: no Allow can follow such a card,
/// and one whose own deadline can't be read takes no Decline either.
#[test]
fn an_unusable_or_contradictory_outer_deadline_reads_as_nothing() {
    let shell = record("v4-get.json");
    let inner = shell["expiresAtMs"].as_i64().unwrap();
    for outer in [
        None,
        Some(json!(null)),
        Some(json!("1700000600000")),
        Some(json!(-1)),
        Some(json!(9_007_199_254_740_992_u64)),
        Some(json!(inner - 1)),
        Some(json!(inner + 1)),
    ] {
        let mut record = shell.clone();
        match &outer {
            Some(value) => record["expiresAtMs"] = value.clone(),
            None => {
                record.as_object_mut().unwrap().remove("expiresAtMs");
            }
        }
        refused(&record);
        let _on = super::allow_for_tests();
        assert!(
            super::allow_eligibility(&card(&record), super::Route::Local).is_err(),
            "{outer:?}"
        );
    }
    // The statement's deadline earlier or later than the card's.
    for inner in [inner - 1, inner + 1] {
        let mut record = changed(&shell, |s| s["request_expires_at_ms"] = json!(inner));
        record["expiresAtMs"] = shell["expiresAtMs"].clone();
        refused(&record);
    }
}

/// One member of a served local-v2 statement changed at a time, for sudo
/// and for ssh, beside the named ssh control made from the served one.
#[test]
fn each_local_v2_rule_refuses_and_a_named_ssh_control_reads() {
    let sudo = record("local-v2-get.json");
    let ssh = record("local-v2-ssh-get.json");
    // The served ssh card names no Fonso; this control names one, made
    // here and never written to a recording.
    let named = changed(&ssh, |s| s["agent_id"] = json!("agent-A"));
    let decoded = fleet(&card(&named)).item.decoded.clone();
    assert_eq!(decoded.agent_id.as_deref(), Some("agent-A"));
    assert_eq!(decoded.durations, [Duration::Once]);
    assert_eq!(named["subject"]["agentId"], "agent-A");
    for shell in [&sudo, &ssh, &named] {
        for change in [
            (|s: &mut Value| s["durations"] = json!(["once", "session"])) as fn(&mut Value),
            |s| s["durations"] = json!(["session"]),
            |s| s["durations"] = json!(["once", "hour", "session"]),
            |s| s["durations"] = json!([]),
            |s| s["mode"] = json!("forwarded"),
            |s| {
                s.as_object_mut().unwrap().remove("mode");
            },
            |s| s["asking_member_id"] = json!("fed-computer:44444444444444444444444444444444"),
            |s| s["member_id"] = json!("not-a-computer"),
            |s| {
                s.as_object_mut().unwrap().remove("agent_id");
            },
            |s| s["request_expires_at_ms"] = json!(-5),
        ] {
            refused(&changed(shell, change));
        }
    }
}

/// `secretUse` holds exactly its items and the served computer, checked
/// member by member; a short id is a prefix of the machine id, never a
/// suffix, whatever the id's digits.
#[test]
fn the_served_card_shape_and_computer_are_checked_exactly() {
    let shell = record("v4-get.json");
    let with_computer = |change: &dyn Fn(&mut Value)| {
        let mut record = shell.clone();
        change(&mut record["secretUse"]["computer"]);
        record
    };
    // A member fingerprint whose digits differ, with the statement naming it.
    let uneven = "0123456789abcdef0fedcba987654321";
    let on_uneven = changed(&shell, |s| {
        s["member_id"] = json!(format!("fed-computer:{uneven}"));
    });
    for short in [&uneven[..8], &uneven[..12], uneven] {
        let mut record = on_uneven.clone();
        record["secretUse"]["computer"]["short_id"] = json!(short);
        assert_eq!(fleet(&card(&record)).computer.short_id, short);
    }
    for short in [
        &uneven[24..],
        &uneven[1..9],
        &uneven[..7],
        "0123456789ABCDEF",
    ] {
        let mut record = on_uneven.clone();
        record["secretUse"]["computer"]["short_id"] = json!(short);
        refused(&record);
    }
    let mut long = on_uneven.clone();
    long["secretUse"]["computer"]["short_id"] = json!(format!("{uneven}0"));
    refused(&long);
    // A name Approvals made up is valid, and still not an identity.
    let unknown = with_computer(&|c| {
        c["name"] = json!("Unknown computer \u{2039}11111111\u{203a}");
        c["name_source"] = json!("unknown");
        c["clash"] = json!(true);
    });
    assert!(fleet(&card(&unknown)).computer.clash);
    assert_eq!(
        fleet(&card(&unknown)).computer.machine_id.as_deref(),
        Some("22222222222222222222222222222222")
    );
    for change in [
        (|c: &mut Value| {
            c.as_object_mut().unwrap().remove("clash");
        }) as fn(&mut Value),
        |c| c["extra"] = json!(1),
        |c| c["name"] = json!(""),
        |c| c["name_source"] = json!(""),
        |c| c["clash"] = json!("false"),
        |c| {
            c.as_object_mut().unwrap().remove("machine_id");
        },
        |c| c["machine_id"] = Value::Null,
        |c| c["member_id"] = Value::Null,
        |c| c["short_id"] = json!("22222222"),
        |c| c["machine_id"] = json!("2222222222222222222222222222222A"),
        |c| c["machine_id"] = json!("222222222222222222222222222222222"),
        |c| c["name"] = json!(7),
    ] {
        refused(&with_computer(&change));
    }
    let mut no_computer = shell.clone();
    no_computer["secretUse"]
        .as_object_mut()
        .unwrap()
        .remove("computer");
    refused(&no_computer);
    let mut extra = shell.clone();
    extra["secretUse"]["note"] = json!("x");
    refused(&extra);
    // A card whose only statement is a legacy one reads as before, and
    // reads as nothing once it also names a computer.
    let legacy: Value =
        serde_json::from_slice(fixture_bytes!("desktop-dev-cards-v1/secret-use-list.json"))
            .unwrap();
    let legacy = legacy["reply"]["result"]["records"][0].clone();
    let read = card(&legacy);
    assert!(matches!(read.vault, Some(Ok(VaultCard::SecretUse { .. }))));
    assert!(read.fleet.is_none());
    let mut with = legacy.clone();
    with["secretUse"]["computer"] = shell["secretUse"]["computer"].clone();
    refused(&with);
}

/// A statement that disagrees with its card in any one member makes the
/// card unreadable, even with every string well formed and the same id.
#[test]
fn single_member_contradictions_are_unreadable_and_marked() {
    let shell = record("v4-get.json");
    let mut other_request = shell.clone();
    other_request["secretUse"]["items"][0]["request_id"] = json!("01HF7YAT000000000000000002");
    let mut other_computer = shell.clone();
    other_computer["secretUse"]["computer"]["member_id"] =
        json!("fed-computer:44444444444444444444444444444444");
    other_computer["secretUse"]["computer"]["short_id"] = json!("44444444");
    let mut no_subject_agent = shell.clone();
    no_subject_agent["subject"]
        .as_object_mut()
        .unwrap()
        .remove("agentId");
    let mut other_subject_agent = shell.clone();
    other_subject_agent["subject"]["agentId"] = json!("agent-B");
    // The served card with no Fonso, its subject naming one anyway.
    let mut null_with_subject = record("null-agent-v4-get.json");
    null_with_subject["subject"]["agentId"] = json!("agent-A");
    for record in [
        &other_request,
        &other_computer,
        &no_subject_agent,
        &other_subject_agent,
        &null_with_subject,
    ] {
        refused(record);
    }
    // Two items, when one is a fleet statement, whichever comes first.
    let fleet_item = shell["secretUse"]["items"][0].clone();
    let mut second = samples::statement(&shell);
    second["request_id"] = json!("01HF7YAT000000000000000003");
    let second_item =
        json!({"request_id": second["request_id"], "statement_b64url": samples::encode(&second)});
    let legacy: Value =
        serde_json::from_slice(fixture_bytes!("desktop-dev-cards-v1/secret-use-list.json"))
            .unwrap();
    let legacy_item = legacy["reply"]["result"]["records"][0]["secretUse"]["items"][0].clone();
    for items in [
        json!([fleet_item, second_item]),
        json!([legacy_item, fleet_item]),
        json!([fleet_item, legacy_item]),
    ] {
        let mut record = shell.clone();
        record["secretUse"]["items"] = items;
        refused(&record);
    }
}

/// The fleet mark is set from the statements' own words, or a served
/// computer, whatever else is wrong; an unreadable legacy card stays
/// unmarked.
#[test]
fn the_fleet_mark_follows_the_statements_and_the_computer() {
    let shell = record("v4-get.json");
    let fleet_item = shell["secretUse"]["items"][0].clone();
    // A version 4 statement without its mode, on a card with no computer.
    let mut no_mode = changed(&shell, |s| {
        s.as_object_mut().unwrap().remove("mode");
    });
    no_mode["secretUse"]
        .as_object_mut()
        .unwrap()
        .remove("computer");
    assert!(fleet_marked(&no_mode));
    refused(&no_mode);
    // A fleet item after one that can't be decoded.
    let mut after = shell.clone();
    after["secretUse"]
        .as_object_mut()
        .unwrap()
        .remove("computer");
    after["secretUse"]["items"] =
        json!([{"request_id": "x", "statement_b64url": "not base64!"}, fleet_item]);
    assert!(fleet_marked(&after));
    refused(&after);
    // A computer with nothing readable beside it.
    let mut undecodable = shell.clone();
    undecodable["secretUse"]["items"] = json!([{"request_id": "x", "statement_b64url": "%%%"}]);
    assert!(fleet_marked(&undecodable));
    refused(&undecodable);
    // A legacy card that can't be read, and one that can: neither marked.
    let legacy: Value =
        serde_json::from_slice(fixture_bytes!("desktop-dev-cards-v1/secret-use-list.json"))
            .unwrap();
    let legacy = legacy["reply"]["result"]["records"][0].clone();
    let mut broken = legacy.clone();
    broken["secretUse"]["items"][0]["statement_b64url"] = json!("%%%");
    for record in [&legacy, &broken] {
        assert!(!fleet_marked(record));
        assert!(card(record).fleet.is_none());
    }
    assert!(matches!(card(&broken).vault, Some(Err(_))));
}

/// The card's round reads the same for every caller, while the
/// filing keeps whether the round was served at all.
#[test]
fn a_round_is_kept_by_presence_and_value() {
    let shell = record("v4-get.json");
    let omitted = card(&shell);
    for (round, read) in [
        (json!(0), Some(0)),
        (json!(3), Some(3)),
        (
            json!(9_007_199_254_740_991_u64),
            Some(9_007_199_254_740_991),
        ),
        (json!(null), None),
        (json!(-1), None),
        (json!(9_007_199_254_740_992_u64), None),
        (json!("1"), None),
        (json!(1.5), None),
    ] {
        let mut record = shell.clone();
        record["round"] = round.clone();
        match (crate::wire::consent::card(&record), read) {
            (Ok(card), Some(read)) => {
                assert_eq!(card.round, read);
                assert_eq!(card.fleet.as_deref().unwrap().round(), Some(&round));
            }
            (Err(_), None) => {}
            (other, read) => panic!("{round}: {:?} for {read:?}", other.map(|c| c.round)),
        }
    }
    // An explicit zero reads as the same round, and is a different filing.
    let mut zero = shell.clone();
    zero["round"] = json!(0);
    let zero = card(&zero);
    assert_eq!(zero.round, omitted.round);
    assert_ne!(zero.fleet, omitted.fleet);
    assert_ne!(zero, omitted);
}

/// The raw values the card's projection replaces stay in the filing: the
/// filer's principal, the subject's own agent, and when it was filed.
#[test]
fn raw_filer_subject_and_filing_time_stay_apart_from_the_projection() {
    let shell = record("v4-get.json");
    let mut headed = shell.clone();
    headed["subject"]["headAgentId"] = json!("agent-H");
    let headed = card(&headed);
    assert_eq!(headed.agent.as_deref(), Some("agent-H"));
    assert_eq!(
        headed.fleet.as_deref().unwrap().subject_agent(),
        Some(&json!("agent-A"))
    );
    assert_eq!(
        fleet(&headed).item.decoded.agent_id.as_deref(),
        Some("agent-A")
    );
    let mut unfiled = shell.clone();
    unfiled.as_object_mut().unwrap().remove("createdAtMs");
    let unfiled = card(&unfiled);
    assert_eq!(unfiled.created_at, 0);
    assert_eq!(unfiled.fleet.as_deref().unwrap().created_at_ms(), None);
    let mut named = shell.clone();
    named["requesterName"] = json!("Someone else");
    named["requesterLabel"] = json!("reserved:aft");
    let named = card(&named);
    assert_eq!(named.requester, "Agent Foundational Toolkit");
    assert_eq!(
        named.fleet.as_deref().unwrap().requester_label(),
        Some(&json!("reserved:aft"))
    );
}

/// A card with no fleet filing compares and answers exactly as before: two
/// readings of the same legacy record are one card, and a refreshed one
/// with only an ignored member changed still is.
#[test]
fn an_unmarked_card_refreshed_unchanged_is_the_same_card() {
    let legacy: Value =
        serde_json::from_slice(fixture_bytes!("desktop-dev-cards-v1/secret-use-list.json"))
            .unwrap();
    let legacy = legacy["reply"]["result"]["records"][0].clone();
    let mut refreshed = legacy.clone();
    refreshed["lateExecution"] = json!("refuse");
    let (first, again) = (card(&legacy), card(&refreshed));
    assert!(first.fleet.is_none());
    assert_eq!(first, again);
    let decline = |card: &Card| {
        AnswerRequest::new(card, "decline", Vec::new())
            .unwrap()
            .body()
            .to_vec()
    };
    assert_eq!(decline(&first), decline(&again));
    let sent: Value = serde_json::from_slice(&decline(&first)).unwrap();
    assert_eq!(
        sent,
        json!({"method": "consent.answer", "params": {
            "choiceId": "decline",
            "clientFeatures": ["secret-use-approval"],
            "elicitationId": first.id,
        }})
    );
}
