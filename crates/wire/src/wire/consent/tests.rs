#[cfg(test)]
fn preview_fixture(dir: &str, name: &str) -> serde_json::Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(dir)
        .join(format!("{name}.json"));
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// A command card read again before its answer goes out declares what
/// the list declares now, whole: the fleet cards' feature last, and only
/// while the app answers those cards. Nothing else about the read
/// changes.
#[tokio::test]
async fn a_command_card_read_again_declares_what_the_list_declares() {
    use crate::wire::conn::{PairedError, PairedFuture, PairedLink, PairedStream};
    use std::sync::Mutex;
    struct Reading(Mutex<Vec<Value>>, Vec<u8>);
    impl PairedLink for Reading {
        fn call(
            &self,
            module: &'static str,
            body: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
            assert_eq!(module, "cingulate");
            self.0
                .lock()
                .unwrap()
                .push(serde_json::from_slice(&body).unwrap());
            let reply = self.1.clone();
            Box::pin(async move { Ok(reply) })
        }
        fn watch(
            &self,
            _: &'static str,
            _: &'static str,
            _: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
            panic!("reading a card opens no watch")
        }
    }
    let served = vector(fixture!("sandbox-escape-v1/cases.json"));
    let record = &served["desktop-get"]["reply"]["result"];
    let id = record["elicitationId"].as_str().unwrap();
    for (on, declared) in [
        (
            false,
            serde_json::json!([
                "option-group",
                "secret-use-approval",
                "sandbox-escape-approval",
                "vault-access-approval",
                "sandbox-escape-always",
                "transient-preview",
                "transient-preview-once",
                "option-presence",
                "vault-recovery-passkey",
                "grant-card",
                "grant-card-groups",
                "grant-card-secrets",
                "grant-card-batch",
                "flow-install-grants",
                "flow-install-entry-statements",
                "flow-install-fleet-statements",
                "served-time",
                "secret-rule-port"
            ]),
        ),
        (
            true,
            serde_json::json!([
                "option-group",
                "secret-use-approval",
                "sandbox-escape-approval",
                "vault-access-approval",
                "sandbox-escape-always",
                "transient-preview",
                "transient-preview-once",
                "option-presence",
                "vault-recovery-passkey",
                "grant-card",
                "grant-card-groups",
                "grant-card-secrets",
                "grant-card-batch",
                "flow-install-grants",
                "flow-install-entry-statements",
                "flow-install-fleet-statements",
                "served-time",
                "secret-rule-port",
                "secret-use-envelope",
                "grant-card-alternatives"
            ]),
        ),
    ] {
        let _set = crate::fleet_secret_card::switched_for_tests(on);
        let link = Arc::new(Reading(
            Mutex::default(),
            serde_json::to_vec(&served["desktop-get"]["reply"]).unwrap(),
        ));
        let write = Write::new(
            Conn::Paired {
                fingerprint: "workshop".into(),
                name: None,
                link: link.clone(),
            },
            Arc::default(),
        );
        let (read, _) = sandbox_escape::read_again(&write, id, Features::default())
            .await
            .unwrap();
        assert_eq!(read, card(record).unwrap(), "on {on}");
        assert_eq!(
            *link.0.lock().unwrap(),
            [serde_json::json!({
                "method": "consent.get",
                "params": {"elicitationId": id, "clientFeatures": declared},
            })],
            "on {on}"
        );
    }
}

/// Approvals' v1.9 fleet cards, the ones this app reads: a v4 API key, a
/// local v2 sudo password and a local v2 ssh key, each naming the
/// computer whose vault filed it. They read as fleet cards, never as
/// this computer's own secret-use or vault-access cards, so no ordinary
/// Allow takes them. The app's list declares `secret-use-envelope` only
/// while the app answers these cards; a reader without it is shown none
/// of them. Every statement Approvals refuses at filing reads as
/// nothing.
#[test]
fn shared_key_statements_are_hidden_and_not_read_as_local_access() {
    use crate::fleet_secret_card::samples;
    use crate::wire::vault_cards::VaultCard;
    let read = |file: &str| preview_fixture("secret-use-fleet-statements-v1.9", file);
    for (on, declared) in [
        (
            false,
            serde_json::json!([
                "option-group",
                "secret-use-approval",
                "sandbox-escape-approval",
                "vault-access-approval",
                "sandbox-escape-always",
                "transient-preview",
                "transient-preview-once",
                "option-presence",
                "vault-recovery-passkey",
                "grant-card",
                "grant-card-groups",
                "grant-card-secrets",
                "grant-card-batch",
                "flow-install-grants",
                "flow-install-entry-statements",
                "flow-install-fleet-statements",
                "served-time",
                "secret-rule-port"
            ]),
        ),
        (
            true,
            serde_json::json!([
                "option-group",
                "secret-use-approval",
                "sandbox-escape-approval",
                "vault-access-approval",
                "sandbox-escape-always",
                "transient-preview",
                "transient-preview-once",
                "option-presence",
                "vault-recovery-passkey",
                "grant-card",
                "grant-card-groups",
                "grant-card-secrets",
                "grant-card-batch",
                "flow-install-grants",
                "flow-install-entry-statements",
                "flow-install-fleet-statements",
                "served-time",
                "secret-rule-port",
                "secret-use-envelope",
                "grant-card-alternatives",
                "secret-hour",
                "grant-hour",
                "secret-sign-in",
                "secret-program-input"
            ]),
        ),
    ] {
        let _set = crate::fleet_secret_card::switched_for_tests(on);
        assert_eq!(serde_json::json!(list_features()), declared, "on {on}");
    }
    let (cards, next, bad) =
        page(&serde_json::to_vec(&read("older-reader-list")["reply"]).unwrap()).unwrap();
    assert!(cards.is_empty() && next.is_none() && bad.is_empty());
    assert_eq!(
        read("older-reader-get")["reply"]["error"]["code"],
        "elicitation_not_found"
    );
    assert_eq!(
        read("older-reader-answer")["reply"]["error"]["code"],
        "elicitation_secret_use_envelope_required"
    );
    for (case, name, version) in [
        (
            "local-v2-ssh",
            "Study computer",
            "ck-secret-local-use-statement/v2",
        ),
        ("v4", "Study computer", "ck-secret-use-statement/v4"),
        (
            "local-v2",
            "Study computer",
            "ck-secret-local-use-statement/v2",
        ),
    ] {
        let body = read(&format!("{case}-get"));
        let raw = &body["reply"]["result"];
        assert_eq!(
            raw["elicitationId"],
            read(&format!("{case}-filing"))["reply"]["result"]["elicitation_id"]
        );
        let secret = &raw["secretUse"];
        let computer = &secret["computer"];
        assert_eq!(computer["name"], name);
        let statement = samples::statement(raw);
        assert_eq!(statement["v"], version);
        assert_eq!(statement["mode"], "fleet");
        assert_eq!(statement["member_id"], computer["member_id"]);
        assert_ne!(
            statement["member_id"],
            format!("fed-computer:{}", computer["machine_id"].as_str().unwrap())
        );
        assert!(statement.get("asking_member_id").is_none());
        let read_card = card(raw).unwrap();
        match &read_card.vault {
            Some(Ok(VaultCard::FleetSecretUse(fleet))) => {
                assert_eq!(fleet.computer.name, name);
                assert_eq!(fleet.item.decoded.asking_member_id, None);
            }
            other => panic!("{case}: {other:?}"),
        }
        assert!(read_card.fleet.is_some());
        assert!(crate::vault_access_view::access(read_card.vault.as_ref()).is_none());
        assert!(
            crate::wire::vault_answer::VaultAnswer::new(
                &read_card,
                "allow",
                &[statement["request_id"].as_str().unwrap().to_owned()],
                Some(crate::wire::vault_approval::Duration::Once),
                read_card.created_at,
                &crate::wire::vault_approval::Authority::Confirm(
                    crate::wire::vault_approval::CONFIRMING.into()
                ),
            )
            .is_err(),
            "{case}: not this computer's own grant"
        );
        let refused = read(&format!("{case}-filing-refusals"));
        let cases = refused["cases"].as_array().unwrap();
        assert_eq!(cases.len(), if case == "local-v2" { 3 } else { 4 });
        match case {
            "local-v2-ssh" => {
                assert_eq!(statement["use"], "ssh_sign");
                assert_eq!(statement["durations"], serde_json::json!(["once"]));
                assert_eq!(cases[3]["case"], "hour-duration");
            }
            "v4" => {
                assert_eq!(
                    statement["durations"],
                    serde_json::json!(["once", "session"])
                );
                assert_eq!(cases[3]["case"], "permanent-duration");
            }
            _ => assert_eq!(statement["use"], "sudo_password"),
        }
        for entry in cases {
            assert_eq!(
                entry["request"]["reply"]["error"]["code"],
                "elicitation_invalid_request"
            );
            let filed = samples::decode(
                entry["request"]["params"]["secret_use"]["items"][0]["statement_b64url"]
                    .as_str()
                    .unwrap(),
            );
            let refused = card(&samples::with_statement(raw, &filed)).unwrap();
            assert!(
                matches!(refused.vault, Some(Err(_))),
                "{case}: {}",
                entry["case"]
            );
            assert!(refused.fleet.is_some());
        }
    }
}

/// Approvals' v1.7 fleet cards whose v4 statement takes one of the flat
/// destination forms, and a card the issuing vault files for an
/// Alfonso's worker. Each reads as the fleet card it is, its use in its
/// own form; the worker's card names the worker's Alfonso from the
/// served subject. The earlier recordings of the same forms, filed by
/// the coding tools, decode the same way and stay controls only.
#[test]
fn shared_key_flat_and_vault_filed_cards_read_as_the_extended_card() {
    use crate::wire::secret_rule::Rule;
    use crate::wire::vault_cards::{SecretUse, VaultCard};
    let read = |file: &str| preview_fixture("secret-use-fleet-statements-v1.9", file);
    let fleet_use = |card: &Card| match &card.vault {
        Some(Ok(VaultCard::FleetSecretUse(fleet))) => fleet.item.decoded.clone(),
        other => panic!("{}: {other:?}", card.id),
    };
    let signed = |raw: &serde_json::Value| -> serde_json::Value {
        let statement = crate::fleet_secret_card::samples::statement(raw);
        assert_eq!(statement["v"], "ck-secret-use-statement/v4");
        assert_eq!(statement["mode"], "fleet");
        assert!(statement.get("asking_member_id").is_none());
        statement
    };
    let extended_body = read("v4-get");
    let extended_raw = &extended_body["reply"]["result"];
    assert!(signed(extended_raw)["use"]["rules"].is_array());
    let extended = card(extended_raw).unwrap();
    assert_eq!(
        fleet_use(&extended).use_,
        SecretUse::ApiKey {
            rules: vec![Rule::of("*.example.test", "/repos/a")],
            location: "header:X-Api-Key".into(),
            methods: Vec::new(),
        }
    );
    for (case, use_, decoded) in [
        (
            "v4-flat-host",
            serde_json::json!({"host": "api.example.test", "location": "authorization_bearer", "path_prefix": ""}),
            SecretUse::ApiKey {
                rules: vec![Rule::of("api.example.test", "")],
                location: "authorization_bearer".into(),
                methods: Vec::new(),
            },
        ),
        (
            "v4-flat-prefix",
            serde_json::json!({"host": "api.example.test", "location": "header:X-Api-Key", "path_prefix": "/repos/a"}),
            SecretUse::ApiKey {
                rules: vec![Rule::of("api.example.test", "/repos/a")],
                location: "header:X-Api-Key".into(),
                methods: Vec::new(),
            },
        ),
        (
            "v4-flat-login",
            serde_json::json!({"origin": "https://login.example.test"}),
            SecretUse::Login {
                origins: vec!["https://login.example.test".into()],
            },
        ),
    ] {
        let body = read(&format!("{case}-get"));
        let raw = &body["reply"]["result"];
        assert_eq!(
            raw["elicitationId"],
            read(&format!("{case}-filing"))["reply"]["result"]["elicitation_id"]
        );
        assert_eq!(signed(raw)["use"], use_, "{case}");
        let flat = card(raw).unwrap();
        assert_eq!(fleet_use(&flat).use_, decoded, "{case}");
        // Everything else about the two filings is the same.
        assert_eq!(fleet_use(&flat).durations, fleet_use(&extended).durations);
        assert_eq!(flat.agent, extended.agent, "{case}");
        assert_eq!(flat.requester, extended.requester, "{case}");
        // The coding tools' earlier recording of the same form decodes
        // to the same use: a control, never a card Allow may follow.
        let earlier =
                card(
                    &crate::fleet_secret_card::samples::historical(
                        preview_fixture("secret-use-fleet-statements-v1.4", &format!("{case}-get"))
                            ["reply"]["result"]
                            .clone(),
                    ),
                )
                .unwrap();
        assert_eq!(fleet_use(&earlier).use_, decoded, "{case}");
        assert_eq!(
            earlier.fleet.as_deref().unwrap().requester_label(),
            Some(&serde_json::json!("reserved:aft"))
        );
    }

    let body = read("vault-worker-get");
    let raw = &body["reply"]["result"];
    assert_eq!(raw["requesterLabel"], "reserved:claustrum");
    for filed in ["vault-worker-filing", "vault-worker-resend"] {
        assert_eq!(
            read(filed)["reply"]["result"]["elicitation_id"],
            raw["elicitationId"],
            "{filed}"
        );
    }
    assert_eq!(signed(raw)["scope"]["kind"], "worker");
    let vault_filed = card(raw).unwrap();
    assert_eq!(vault_filed.agent.as_deref(), Some("agent-A"));
    assert_eq!(vault_filed.subject.as_deref(), Some("Cedar"));
    assert!(vault_filed.via_worker);
    assert_eq!(vault_filed.requester, crate::module_names::CLAUSTRUM);
    let worker = fleet_use(&vault_filed);
    assert_eq!(worker.agent_id.as_deref(), Some("agent-A"));
    assert_eq!(worker.scope.as_ref().unwrap().kind, "worker");
    assert_eq!(
        worker.use_,
        fleet_use(&card(&read("v4-flat-host-get")["reply"]["result"]).unwrap()).use_
    );
}

#[test]
fn shared_key_receipts_and_refusals() {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let read = |file: &str| preview_fixture("secret-use-fleet-statements-v1.3", file);
    for (case, duration, lifetime) in [
        ("local-v2-ssh", "once", 600000_i64),
        ("local-v2", "once", 600000_i64),
        ("v4", "session", 86400000_i64),
        ("v4-flat-host", "session", 86400000_i64),
        ("v4-flat-prefix", "once", 600000_i64),
        ("v4-flat-login", "once", 600000_i64),
    ] {
        let body = read(&format!("{case}-answer"));
        let params = &body["params"];
        let envelope: serde_json::Value = serde_json::from_slice(
            &URL_SAFE_NO_PAD
                .decode(params["envelope_b64url"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        let fp = envelope["device_fingerprint"].as_str().unwrap();
        assert_eq!(fp.len(), 64);
        assert!(
            fp.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        assert_eq!(envelope["duration"], duration);
        // The signed answer covers the statement the card served.
        let served = read(&format!("{case}-get"));
        assert_eq!(
            envelope["items"][0]["statement_sha256"].as_str().unwrap(),
            crate::wire::vault_approval::statement_sha256(
                served["reply"]["result"]["secretUse"]["items"][0]["statement_b64url"]
                    .as_str()
                    .unwrap()
            )
            .unwrap(),
            "{case}"
        );
        assert_eq!(
            envelope["grant_expires_at_ms"].as_i64().unwrap()
                - envelope["issued_at_ms"].as_i64().unwrap(),
            lifetime
        );
        let receipt = read(&format!("{case}-requester-get"));
        for name in ["envelope_b64url", "signature_b64url"] {
            assert!(params[name].is_string());
            assert_eq!(
                receipt["reply"]["result"][format!("secret_use_{name}")],
                params[name]
            );
        }
        assert!(matches!(
            classified_answer(&serde_json::to_vec(&body["reply"]).unwrap()),
            AnswerDelivery::Settled(Answered::Taken)
        ));
    }
    let replies = preview_fixture("secret-use-envelope-v1.1", "fleet-answer-refusals");
    let rows = replies["cases"].as_array().unwrap();
    assert_eq!(rows.len(), 6);
    for row in rows {
        let reply = &row["answer"]["reply"];
        assert_eq!(reply["error"]["code"], "elicitation_invalid_answer");
        assert!(matches!(
            classified_answer(&serde_json::to_vec(reply).unwrap()),
            AnswerDelivery::NotTaken(_)
        ));
    }
}

#[test]
fn applying_approvals_reports_card_and_status_changes_but_still_records_observations() {
    let mut approvals = Approvals::default();
    let card = app_control_card();
    let all = || Update::All(vec![card.clone()]);
    let failed = || Update::Failed("The approval read timed out.".into());
    assert!(approvals.apply(all()), "first read");
    let observed = approvals.observed[&card.id];
    assert!(!approvals.apply(all()), "same snapshot");
    assert_ne!(approvals.observed[&card.id], observed);
    let observed = approvals.observed[&card.id];
    assert!(!approvals.apply(Update::Changed(Box::new(card.clone()))));
    assert_ne!(approvals.observed[&card.id], observed);

    let mut changed = card.clone();
    changed.prompt.push('?');
    assert!(approvals.apply(Update::Changed(Box::new(changed))));
    assert!(approvals.apply(all()), "replace changed card in a snapshot");
    assert!(approvals.apply(failed()), "failure keeps the cards");
    assert_eq!(approvals.cards[&card.id], card);
    assert!(!approvals.apply(failed()), "same failure");
    assert!(approvals.apply(all()), "success clears failure");
    assert!(approvals.apply(Update::All(vec![])), "emptied list");
    assert!(!approvals.apply(Update::All(vec![])), "same empty list");
    assert!(!approvals.apply(Update::Removed(card.id.clone())));
    assert!(approvals.apply(all()));
    assert!(approvals.apply(Update::Removed(card.id.clone())));
    let mut ended = card.clone();
    ended.state = "answered".into();
    assert!(!approvals.apply(Update::Changed(Box::new(ended.clone()))));
    assert!(approvals.apply(all()));
    assert!(approvals.apply(Update::Changed(Box::new(ended))));

    let mut empty = Approvals::default();
    assert!(empty.apply(Update::All(vec![])), "first read is empty");
}

macro_rules! served_code {
    ($name:ident, $path:literal, $script:literal, $run:expr) => {
        #[test]
        fn $name() {
            let reply = vector(fixture!($path));
            let decoded = card(&reply).unwrap();
            assert_eq!(reply["result"]["requesterName"], "Automations");
            assert_eq!(decoded.requester, "Automations");
            assert_eq!(
                decoded.source,
                Some(Source {
                    language: Some("javascript".into()),
                    text: $script.into()
                })
            );
            assert_eq!(
                decoded.dry_run,
                $run.map(|summary: &str| DryRun::Structured {
                    summary: summary.into(),
                    would: Vec::new(),
                    problems: Vec::new()
                })
            );
        }
    };
}

#[cfg(test)]
const HOURLY: Option<&str> = Some(
    "In the last 24 hours it would have run 24 times, every hour; the dry run tried the newest 0.",
);
served_code!(
    new_install_serves_code_and_dry_run,
    "basal-flow-install-cards-served-v1.2/agent-new-desktop-get.json",
    "return 1;",
    HOURLY
);
served_code!(
    update_serves_its_new_source_and_dry_run,
    "basal-flow-install-cards-served-v1.2/agent-update-v2-desktop-get.json",
    "return 2;",
    Some(
        "In the last 24 hours it would have run 48 times, every 30 minutes; the dry run tried the newest 0."
    )
);
served_code!(
    install_with_secrets_serves_code_and_dry_run,
    "basal-flow-install-cards-served-v1.2/flow-secrets-phone-get.json",
    "return 1;",
    HOURLY
);
served_code!(
    long_explanation_keeps_code_and_dry_run_separate,
    "basal-flow-install-cards-served-v1.2/max-explanation-desktop-get.json",
    "return 1;",
    HOURLY
);
served_code!(
    operator_install_serves_code_and_dry_run,
    "basal-flow-install-cards-served-v1.2/operator-install-desktop-get.json",
    "return 1;",
    HOURLY
);
served_code!(
    package_serves_code_without_a_dry_run,
    "basal-flow-install-cards-served-v1.2/package-register-desktop-get.json",
    "return 1;",
    None::<&str>
);
served_code!(
    refiled_flow_serves_code_and_dry_run,
    "basal-flow-install-cards-served-v1.2/switch-refile-agent-desktop-get.json",
    "return 1;",
    HOURLY
);

/// Cingulate's sample of a desktop answer whose computer check was
/// cancelled: the card stays pending and the answer can be given again.
#[test]
fn a_cancelled_computer_check_leaves_the_card_waiting_with_its_reason() {
    let cases: Value =
        serde_json::from_slice(fixture_bytes!("consent-card-picks-v1.1/cases.json")).unwrap();
    let body = serde_json::to_vec(&cases["desktop_cancelled"]["reply"]["body"]).unwrap();
    assert!(matches!(
        classified_answer(&body),
        AnswerDelivery::NotTaken(reason) if reason == PRESENCE_REQUIRED
    ));
}

#[test]
fn older_description_cards_do_not_supply_source_or_dry_run() {
    for bytes in [
        fixture_bytes!("consent-card-explanations-v1/flow-install-app-get.json").as_slice(),
        fixture_bytes!("consent-card-explanations-v1/package-app-get.json").as_slice(),
    ] {
        let decoded = card(&serde_json::from_slice(bytes).unwrap()).unwrap();
        assert_eq!((decoded.source, decoded.dry_run), (None, None));
    }
}

#[test]
fn malformed_display_members_do_not_produce_partial_code_or_a_partial_dry_run() {
    let mut json = vector(fixture!(
        "basal-flow-install-cards-served-v1.2/agent-new-desktop-get.json"
    ));
    json["result"]["source"]["language"] = 7.into();
    json["result"]["dryRunText"]["would"] = serde_json::json!(["read a file", 7]);
    let card = card(&json).unwrap();
    assert!(card.source.is_none());
    assert!(card.dry_run.is_none());
    assert!(card.can_grant());
}

#[test]
fn a_refusal_without_a_closed_card_was_not_taken() {
    assert!(
        matches!(classified_answer(br#"{"ok":false,"code":"invalid_choice"}"#), AnswerDelivery::NotTaken(reason) if reason == "The answer was not taken.")
    );
}

#[test]
fn an_unreadable_answer_may_have_arrived() {
    assert!(matches!(
        classified_answer(br#"{"result":{}}"#),
        AnswerDelivery::Uncertain(_)
    ));
    assert!(matches!(
        classified_answer(b"not json"),
        AnswerDelivery::Uncertain(_)
    ));
}

#[test]
fn the_served_closed_answer_cases_still_settle_the_card() {
    for bytes in [
        fixture_bytes!("consent-phone-v1/answer-different-choice.json").as_slice(),
        fixture_bytes!("consent-phone-v1/answer-expired.json").as_slice(),
        fixture_bytes!("consent-phone-v1/answer-not-found.json").as_slice(),
    ] {
        assert!(matches!(
            classified_answer(bytes),
            AnswerDelivery::Settled(Answered::Closed(_))
        ));
    }
    assert!(matches!(
        classified_answer(fixture_bytes!(
            "consent-phone-v1/answer-already-answered.json"
        )),
        AnswerDelivery::Settled(Answered::Taken)
    ));
}
use super::*;

fn vector(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// An update card names what will happen, then compares the new version
/// with the approved one row by row; a new install says what it can do.
/// Each reads the same from a get and from the pending list.
#[test]
fn flow_cards_carry_warnings_a_comparison_and_capabilities() {
    let read = |name: &str| {
        let got = card(&vector(
            &std::fs::read_to_string(format!(
                "{}/../../fixtures/flow-card-structure-v1/{name}-desktop-get.json",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap(),
        ))
        .unwrap();
        let (listed, _, unreadable) = page(
            &std::fs::read(format!(
                "{}/../../fixtures/flow-card-structure-v1/{name}-desktop-list.json",
                env!("CARGO_MANIFEST_DIR")
            ))
            .unwrap(),
        )
        .unwrap();
        assert!(unreadable.is_empty(), "{name}");
        assert_eq!(
            listed,
            std::slice::from_ref(&got),
            "{name}: the list reads as the get"
        );
        got
    };
    let update = read("update");
    assert_eq!(update.prompt, "Update module self-diagnosis to version 3?");
    assert_eq!(update.warnings.len(), 1);
    assert!(update.warnings[0].starts_with("synapse doesn't announce"));
    let comparison = update.comparison.expect("the update compares versions");
    assert_eq!(comparison.against, "version 2, which you approved");
    assert!(comparison.note.is_some());
    assert_eq!(
        comparison.rows,
        vec![
            Compared {
                label: "Runs".into(),
                change: Change::Changed {
                    before: Some("Every 15 minutes".into()),
                    after: "When the chosen module reports new findings, and every 6 hours".into(),
                },
            },
            Compared {
                label: "Can read".into(),
                change: Change::Removed(
                    "Health findings of prefrontal, striatum, basal, synapse, broca and aft".into()
                ),
            },
            Compared {
                label: "Can read".into(),
                change: Change::Added("Health findings and events of the chosen module".into()),
            },
            Compared {
                label: "Can be set up for".into(),
                change: Change::Changed {
                    before: Some("prefrontal, striatum, basal, synapse, broca, aft".into()),
                    after: "synapse".into(),
                },
            },
            Compared {
                label: "Script".into(),
                change: Change::Changed {
                    before: None,
                    after: "New version. Source shows it.".into(),
                },
            },
        ]
    );
    assert!(update.capabilities.is_empty());

    let install = read("install");
    assert_eq!(install.prompt, "Install module self-diagnosis?");
    assert!(install.warnings.is_empty() && install.comparison.is_none());
    let labels: Vec<&str> = install
        .capabilities
        .iter()
        .map(|(l, _)| l.as_str())
        .collect();
    assert_eq!(
        labels,
        [
            "Runs",
            "Can read",
            "Can change",
            "Wakes",
            "Can be set up for"
        ]
    );

    // A row that breaks its kind's rule is left out; an unknown kind of
    // change is kept as a plain row.
    let mut odd = vector(
        &std::fs::read_to_string(format!(
            "{}/../../fixtures/flow-card-structure-v1/update-desktop-get.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap(),
    );
    odd["result"]["comparison"]["rows"] = serde_json::json!([
        {"label": "A", "change": "added", "before": "x", "after": "y"},
        {"label": "B", "change": "renamed", "after": "b"},
        {"label": "C", "change": "renamed"},
    ]);
    let rows = card(&odd).unwrap().comparison.unwrap().rows;
    assert_eq!(
        rows,
        vec![Compared {
            label: "B".into(),
            change: Change::Other {
                before: None,
                after: Some("b".into()),
            },
        }]
    );
}

/// Cingulate's recorded flow and package cards carry their author's
/// texts under Prefrontal's labels, line breaks kept, in a single card and
/// in the pending list; a card without them, or with an empty one,
/// has none.
#[test]
fn flow_and_package_cards_carry_their_authors_texts() {
    let get = vector(fixture!(
        "consent-card-explanations-v1/flow-install-app-get.json"
    ));
    let flow = card(&get["result"]).unwrap();
    assert_eq!(flow.kind, "flow_install");
    assert_eq!(flow.requester, "Agent Coordination");
    assert_eq!(
        flow.explanation,
        Some(AuthorText {
            label: "What the author says this flow does".into(),
            text: "Meadow Digest reads the agent's board each morning.\nIt sends a short \
                       summary to the inbox, including caf\u{e9} notes."
                .into(),
        })
    );
    assert_eq!(
        flow.changes,
        Some(AuthorText {
            label: "What the author says changed".into(),
            text: "Version 2 groups open items by project.\nIt no longer sends a second \
                       evening summary."
                .into(),
        })
    );
    let listed = vector(fixture!(
        "consent-card-explanations-v1/package-app-list-pending.json"
    ));
    let package = card(&listed["result"]["records"][0]).unwrap();
    assert_eq!(package.kind, "package");
    assert_eq!(package.requester, "Agent Coordination");
    assert_eq!(package.explanation, flow.explanation);
    assert_eq!(package.changes, flow.changes);

    let mut bare = get["result"].clone();
    bare.as_object_mut().unwrap().remove("changes");
    bare["explanation"]["text"] = "".into();
    let bare = card(&bare).unwrap();
    assert_eq!((bare.explanation, bare.changes), (None, None));
}

/// The sudo password card of Cingulate's `sealed-text-v1.1` samples, as
/// the desktop reads it, for other modules' tests.
pub fn sudo_password_card() -> Card {
    card(&vector(fixture!("sealed-text-v1.1/desktop-card-reply.json"))["result"]).unwrap()
}

/// One of the cards AFT, the module that runs an agent's commands, files
/// to use a secret on this computer, from
/// Cingulate's `local-secret-cards-served-v1.3` samples, as the desktop
/// reads it, for other modules' tests: `sudo-typed` asks for a typed sudo
/// password, `ssh-agent` to use a saved key and `git-fetch` saved
/// credentials once, for an hour or for the session.
pub fn aft_secret_card(case: &str) -> Card {
    let text = match case {
        "sudo-typed" => {
            fixture!("local-secret-cards-served-v1.3/sudo-typed-desktop-get-pending.json")
        }
        "ssh-agent" => {
            fixture!("local-secret-cards-served-v1.3/ssh-agent-desktop-get-pending.json")
        }
        "git-fetch" => {
            fixture!("local-secret-cards-served-v1.3/git-fetch-desktop-get-pending.json")
        }
        _ => panic!("no sample for {case}"),
    };
    card(&vector(text)).unwrap()
}

/// The app-control card of cingulate's `cerebellum-agent-permission-v1`
/// vectors, for other modules' tests.
pub fn app_control_card() -> Card {
    let get = vector(fixture!(
        "cerebellum-agent-permission-v1/worker-app-control-phone-get.json"
    ));
    card(&get["result"]).unwrap()
}

#[test]
fn silence_line_survives_list_and_watch_envelopes() {
    let reply = vector(fixture!(
        "consent-card-no-answer-v1/operator-get-reply.json"
    ));
    let record = &reply["result"];
    let expected = Some("The flow stays disabled and keeps checking the grant in the background.");
    let list = serde_json::json!({"result": {"records": [record]}});
    let (cards, _, unreadable) = page(&serde_json::to_vec(&list).unwrap()).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    assert_eq!(cards[0].requester, "Automations");
    assert_eq!(
        cards[0].no_answer.as_deref(),
        expected,
        "list card lost noAnswer"
    );
    let update = serde_json::json!({"type": "changed", "card": record});
    let Item::Changed { card, .. } = item(&serde_json::to_vec(&update).unwrap()).unwrap() else {
        panic!("expected a changed card from the watch");
    };
    assert_eq!(card.requester, "Automations");
    assert_eq!(
        card.no_answer.as_deref(),
        expected,
        "watch card lost noAnswer"
    );
}

#[test]
fn a_known_module_keeps_its_plain_name_on_a_card_without_one() {
    let mut get = vector(fixture!(
        "cerebellum-agent-permission-v1/worker-app-control-phone-get.json"
    ));
    let record = &mut get["result"];
    assert!(
        record
            .as_object_mut()
            .unwrap()
            .remove("requesterName")
            .is_some()
    );
    assert_eq!(record["requesterLabel"], "reserved:cerebellum");
    assert_eq!(card(record).unwrap().requester, "Browser and Computer Use");
    record["requesterName"] = "Cerebellum".into();
    assert_eq!(card(record).unwrap().requester, "Browser and Computer Use");
}

#[test]
fn served_flow_decisions_name_automations_without_a_silence_field() {
    let body = fixture_bytes!("flow-decision-phone-v1/list-pending.json");
    let (cards, _, unreadable) = page(body).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    assert_eq!(cards.len(), 3);
    for card in cards {
        assert_eq!(card.kind, "flow_decision");
        assert_eq!(card.requester, "Automations");
        assert_eq!(card.no_answer, None);
    }
}

#[test]
fn flow_decision_request_words_survive_card_decoding() {
    for (request, prompt, silence) in [
        (
            fixture!("flow-decision-phone-v1.4/decision-reconcile-request.json"),
            concat!(
                "host-flow sent a call to Mock Service (post) at 2026-05-01 00:00 UTC, ",
                "and then the connection closed before a reply came. Automations can't tell whether it took effect."
            ),
            Some(concat!(
                "If you don't answer within a day, this run ends and the automation goes on with its next one. ",
                "The interrupted step isn't repeated."
            )),
        ),
        (
            fixture!("flow-decision-phone-v1.4/decision-reenable-request.json"),
            concat!(
                "Automations stopped host-flow at 2026-05-01 00:00 UTC ",
                "because it reached its limit of 1 call per minute."
            ),
            None,
        ),
        (
            fixture!("flow-decision-phone-v1.4/decision-grant-lost-request.json"),
            concat!(
                "host-flow stopped because Service Connections refused one of its permissions at ",
                "2026-05-01 00:00 UTC. Check now tries the permission again. Keep disabled stops checking."
            ),
            Some(
                "If you don't answer, Automations keeps checking in the background and changes nothing.",
            ),
        ),
        (
            fixture!("flow-decision-phone-v1.5/decision-reconcile-request.json"),
            "host-flow sent a call to Mock Service (post) at 2026-05-01 02:00 CEST, and then the connection closed before a reply came. Automations can't tell whether it took effect.",
            Some(
                "If nobody decides within a day, this run ends and the automation goes on. Its next run may do the same step again.",
            ),
        ),
        (
            fixture!("flow-decision-phone-v1.5/decision-reconcile-once-request.json"),
            "host-flow sent a call to Mock Service (post) at 2026-05-01 02:00 CEST, and then the connection closed before a reply came. Automations can't tell whether it took effect.",
            Some("If nobody decides within a day, this run ends."),
        ),
        (
            fixture!("flow-decision-phone-v1.5/decision-reenable-request.json"),
            "Automations stopped host-flow at 2026-05-01 02:00 CEST because it reached its limit of 1 call per minute.",
            None,
        ),
        (
            fixture!("flow-decision-phone-v1.5/decision-grant-lost-request.json"),
            "host-flow stopped because Service Connections refused one of its permissions at 2026-05-01 02:00 CEST. Check now tries the permission again. Keep disabled stops checking.",
            Some(
                "If you don't answer, Automations keeps checking in the background and changes nothing.",
            ),
        ),
    ] {
        let mut record = vector(request);
        // The desktop reads Cingulate's served records, not Basal's
        // filings. Supply the fields Cingulate adds or renames so the
        // test can check the words without pretending to record a reply.
        record["elicitationId"] = "test-card".into();
        record["state"] = "pending".into();
        if let Some(words) = record.as_object_mut().unwrap().remove("no_answer") {
            record["noAnswer"] = words;
        }
        let decoded = card(&record).unwrap();
        assert_eq!(decoded.kind, "flow_decision");
        assert_eq!(decoded.prompt, prompt);
        assert_eq!(decoded.no_answer.as_deref(), silence, "{prompt}");
    }
}

#[test]
fn plexus_request_members_read_as_card_words_and_choices() {
    let mut request: Value = serde_json::from_slice(fixture_bytes!(
        "person-action-rules-v1.10/local-consent-request.json"
    ))
    .unwrap();
    assert_eq!(
        card(&request).err().as_deref(),
        Some("a card without its id")
    );
    // Only the approval service assigns a card id and state. Supply those
    // two members to exercise the reader on the fields the request shares.
    request["elicitationId"] = "test-card".into();
    request["state"] = "pending".into();
    let decoded = card(&request).unwrap();
    assert_eq!(decoded.kind, "consent");
    assert_eq!(decoded.title, "Post a message on Mock Chat");
    assert_eq!(
        decoded.prompt,
        "Allow Post a message to run once on Mock Chat with the arguments shown? It changes data in Mock Chat."
    );
    assert_eq!(decoded.target.as_deref(), Some("Mock Chat"));
    assert_eq!(decoded.target_kind.as_deref(), Some("service"));
    assert_eq!(decoded.default.as_deref(), Some("deny"));
    let preview = decoded.preview.unwrap();
    assert_eq!(preview.label, "Will send");
    assert_eq!(preview.text, "to: abc@example.com\ntext: hello");
    assert_eq!(
        decoded.facts,
        [
            ("Action".into(), "Post a message".into()),
            ("Effect".into(), "Changes data".into()),
        ]
    );
    let choices: Vec<_> = decoded
        .options
        .iter()
        .map(|choice| {
            (
                choice.id.as_str(),
                choice.effect.as_str(),
                choice.label.as_str(),
            )
        })
        .collect();
    assert_eq!(
        choices,
        [
            ("approve", "grant", "Allow once"),
            (
                "always_exact",
                "grant",
                "Always allow this Fonso to send mail to abc@example.com",
            ),
            (
                "always_scope",
                "grant",
                "Always allow this Fonso to send mail to anyone at example.com",
            ),
            ("deny", "decline", "Don't allow"),
        ]
    );
}

#[test]
fn a_list_reads_each_card_with_who_asks_and_its_options() {
    let list = fixture_bytes!("consent-phone-v1/other-list-pending.json");
    let (cards, next, unreadable) = page(list).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    assert_eq!(next, None);
    assert_eq!(cards.len(), 3);
    assert_eq!(
        [&cards[0], &cards[1], &cards[2]].map(|card| card.requester.as_str()),
        [
            "Agent Coordination",
            "Automations",
            "Browser and Computer Use",
        ]
    );
    let browser = &cards[2];
    assert_eq!(browser.title, "Allow browser access");
    assert_eq!(
        (browser.agent.as_deref(), browser.target.as_deref()),
        (Some("agent-alf"), Some("docs.example.org"))
    );
    assert_eq!(
        browser.facts[0],
        ("Origin".to_string(), "https://docs.example.org".to_string())
    );
    let ids: Vec<(&str, &str)> = browser
        .options
        .iter()
        .map(|o| (o.id.as_str(), o.effect.as_str()))
        .collect();
    assert_eq!(ids, [("allow_once", "grant"), ("deny", "decline")]);
    assert_eq!(
        (browser.default.as_deref(), browser.expires_at),
        (Some("deny"), Some(70000))
    );
    // A card from a module with no agent behind it is for no Alfonso.
    assert_eq!(cards[0].agent, None);
    // An unchanged list carries no records.
    assert!(
        page(fixture_bytes!("consent-phone-v1/list-unchanged.json"))
            .unwrap()
            .0
            .is_empty()
    );
}

/// A card's preview is what its action will send, read the way the phone
/// reads it: present with both a label and some text, absent otherwise.
#[test]
fn a_card_reads_its_preview_when_it_carries_one() {
    let list = fixture_bytes!("consent-phone-v1/other-list-pending.json");
    let (cards, _, _) = page(list).unwrap();
    assert_eq!(
        cards[2].preview,
        Some(Preview {
            label: "Page preview".into(),
            text: "Documentation index".into(),
        })
    );
    // The flow install and the flow decision on the same page carry none.
    assert_eq!((&cards[0].preview, &cards[1].preview), (&None, &None));
    let mut record = serde_json::from_slice::<Value>(list).unwrap()["result"]["records"][2].clone();
    record["preview"]["text"] = Value::from("");
    assert_eq!(
        card(&record).unwrap().preview,
        None,
        "a preview with no text"
    );
    record.as_object_mut().unwrap().remove("preview");
    assert_eq!(
        card(&record).unwrap().preview,
        None,
        "a card with no preview"
    );
}

#[test]
fn a_danger_option_reads_apart_with_its_detail() {
    let get = vector(fixture!(
        "cerebellum-agent-permission-v1/worker-app-control-phone-get.json"
    ));
    let card = card(&get["result"]).unwrap();
    assert_eq!(get["result"]["requesterName"], "Browser and Computer Use");
    assert_eq!(card.requester, "Browser and Computer Use");
    let danger: Vec<&str> = card
        .options
        .iter()
        .filter(|o| o.danger)
        .map(|o| o.id.as_str())
        .collect();
    assert_eq!(danger, ["computer_30m"]);
    assert_eq!(
        card.options[1].detail.as_deref(),
        Some("Covers every app, including taking over your mouse and keyboard.")
    );
    let declared = vector(fixture!(
        "danger-option-group-v1/list-pending-declared.json"
    ));
    // Reading declares the vault cards' features after the danger
    // options this sample records.
    let recorded = declared["request"]["clientFeatures"].as_array().unwrap();
    assert_eq!(
        serde_json::json!(LIST_FEATURES[..recorded.len()]),
        serde_json::json!(recorded)
    );
}

#[test]
fn an_answer_names_the_option_and_reads_every_outcome() {
    let declared = vector(fixture!(
        "danger-option-group-v1/answer-danger-declared.json"
    ));
    let sent = &declared["request"];
    let params = answer_params(
        sent["elicitationId"].as_str().unwrap(),
        sent["choiceId"].as_str().unwrap(),
    );
    assert_eq!(&params, sent, "the app sends what cingulate recorded");
    let outcome = |file: &[u8]| answered(file).unwrap().0;
    assert_eq!(
        outcome(fixture_bytes!("consent-phone-v1/answer-success.json")),
        Answered::Taken
    );
    assert_eq!(
        outcome(fixture_bytes!(
            "consent-phone-v1/answer-already-answered.json"
        )),
        Answered::Taken
    );
    assert_eq!(
        outcome(fixture_bytes!(
            "consent-phone-v1/answer-different-choice.json"
        )),
        Answered::Closed("This approval was already answered with \u{201c}Approve\u{201d}.".into())
    );
    assert_eq!(
        outcome(fixture_bytes!("consent-phone-v1/answer-expired.json")),
        Answered::Closed("This approval expired before the answer.".into())
    );
    assert_eq!(
        outcome(fixture_bytes!("consent-phone-v1/answer-not-found.json")),
        Answered::Closed("This approval is gone.".into())
    );
}
