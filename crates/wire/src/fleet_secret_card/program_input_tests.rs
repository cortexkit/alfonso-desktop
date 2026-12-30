use serde_json::{Value, json};

use super::samples::card;
use super::{Action, Route, allow_eligibility, allow_for_tests};
use crate::wire::consent::{self, AnswerRequest, list_features};
use crate::wire::vault_approval::Duration;
use crate::wire::vault_cards::{LocalTarget, SecretUse, VaultCard};

const STATEMENTS: &str =
    include_str!("../../../../fixtures/secret-program-input-v1/statements.json");
const REFUSALS: &str = include_str!("../../../../fixtures/secret-program-input-v1/refusals.json");
const ROUTES: &str = include_str!("../../../../fixtures/secret-program-input-v1/routes.json");

fn shell(routes: &Value) -> &Value {
    &routes["local-desktop"]["get"]["reply"]["result"]
}

#[test]
fn program_input_reads_every_recorded_argument_line() {
    let vectors: Vec<Value> = serde_json::from_str(STATEMENTS).unwrap();
    let routes: Value = serde_json::from_str(ROUTES).unwrap();
    for vector in vectors {
        let statement = &vector["statement"];
        let mut record = shell(&routes).clone();
        record["secretUse"]["items"][0] = json!({
            "request_id": statement["request_id"],
            "statement_b64url": vector["b64url"],
        });
        record["expiresAtMs"] = statement["request_expires_at_ms"].clone();
        if statement["v"] == "ck-secret-local-use-statement/v1" {
            record["secretUse"]
                .as_object_mut()
                .unwrap()
                .remove("computer");
        }
        let parsed = card(&record);
        let vault = parsed
            .vault
            .unwrap()
            .unwrap_or_else(|why| panic!("{}: {why}", vector["case"]));
        let item = match &vault {
            VaultCard::SecretUse { items } => &items[0],
            VaultCard::FleetSecretUse(fleet) => &fleet.item,
            _ => panic!("{}: wrong card kind", vector["case"]),
        };
        let SecretUse::Local(local) = &item.decoded.use_ else {
            panic!("{}: not a program", vector["case"]);
        };
        let LocalTarget::ProgramInput(run) = &local.target else {
            panic!("{}: not a program receiving a password", vector["case"]);
        };
        assert_eq!(
            json!(run.argument_lines),
            vector["argumentLines"],
            "{}",
            vector["case"]
        );
        assert_eq!(json!(run.path), statement["run"]["path"]);
        assert_eq!(json!(run.file), statement["run"]["file"]);
    }
}

#[test]
fn program_input_refused_statements_can_only_be_declined() {
    let _on = allow_for_tests();
    let vectors: Vec<Value> = serde_json::from_str(REFUSALS).unwrap();
    let routes: Value = serde_json::from_str(ROUTES).unwrap();
    for vector in vectors {
        let mut record = shell(&routes).clone();
        record["secretUse"]["items"] = vector["filing"]["params"]["secret_use"]["items"].clone();
        let parsed = card(&record);
        assert!(matches!(parsed.vault, Some(Err(_))), "{}", vector["case"]);
        assert!(
            allow_eligibility(&parsed, Route::Local).is_err(),
            "{}",
            vector["case"]
        );
        assert!(
            allow_eligibility(&parsed, Route::Paired).is_err(),
            "{}",
            vector["case"]
        );
        assert!(
            AnswerRequest::new(&parsed, "allow", Vec::new()).is_err(),
            "{}",
            vector["case"]
        );
        assert!(
            AnswerRequest::new(&parsed, "decline", Vec::new()).is_ok(),
            "{}",
            vector["case"]
        );
    }
}

#[test]
fn program_input_routes_list_and_read_for_old_and_new_clients() {
    let _on = allow_for_tests();
    let recordings: Value = serde_json::from_str(ROUTES).unwrap();
    for (name, route) in [
        ("local-desktop", Route::Local),
        ("paired-desktop", Route::Paired),
        ("paired-phone", Route::Paired),
    ] {
        let recording = &recordings[name];
        for (list, get) in [("list", "get"), ("listOld", "getOld")] {
            let (listed, _, unreadable) =
                consent::page(&serde_json::to_vec(&recording[list]["reply"]).unwrap()).unwrap();
            assert!(unreadable.is_empty(), "{name}/{list}: {unreadable:?}");
            assert_eq!(listed.len(), 1, "{name}/{list}");
            let opened = card(&recording[get]["reply"]["result"]);
            assert_eq!(listed[0].id, opened.id, "{name}/{get}");
            let checked = allow_eligibility(&opened, route).unwrap();
            assert_eq!(listed[0].vault, opened.vault, "{name}/{list}");
            assert_eq!(checked.item.decoded.durations, [Duration::Once]);
            assert_eq!(
                checked.item.decoded.request_expires_at_ms,
                1_700_000_600_000
            );

            // The old reply still carries the full statement. It is the old
            // client's reader and the service's answer check that deny Allow.
            if get == "getOld" {
                assert_eq!(
                    recording["allowOld"]["reply"]["error"]["code"],
                    "elicitation_invalid_choice"
                );
                assert!(
                    recording["declineOld"]["reply"]["result"]["ok"]
                        .as_bool()
                        .unwrap()
                );
            }
        }
        let get = &recording["get"];
        let opened = card(&get["reply"]["result"]);
        for feature in get["params"]["clientFeatures"].as_array().unwrap() {
            assert!(
                list_features().contains(&feature.as_str().unwrap()),
                "{name}: {feature}"
            );
        }
        let choice = AnswerRequest::fleet_choice(
            &opened.id,
            opened.round,
            (opened.fleet.as_deref().unwrap(), Duration::Once),
            Action::Allow,
            false,
        );
        let body: Value = serde_json::from_slice(choice.body()).unwrap();
        let expected = &recording["answer"]["params"];
        for key in ["choiceId", "clientFeatures", "elicitationId"] {
            assert_eq!(body["params"][key], expected[key], "{name}: {key}");
        }
    }
}
