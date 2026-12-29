use alfonso_wire::wire::commands::{self, Command, Confirmation, Failure, Preview, RunReply};
use alfonso_wire::wire::permissions;
use serde_json::{Value, json};

#[test]
fn permission_phrases_do_not_change_the_scope_or_the_target_of_a_removal() {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../fixtures/prefrontal-permission-words-v1/list.json"
    ))
    .unwrap();
    let rows = sample["grants"].as_array().unwrap();
    assert!(!rows.is_empty());
    let payload = json!({"result":{"version":"1".repeat(64),"modules":[{"module":"prefrontal","status":"ok","grants":rows}]}});
    let (permissions::InventoryRead::Full(page), bad) =
        permissions::list_outcome(Ok(serde_json::to_vec(&payload).unwrap())).unwrap()
    else {
        panic!("expected a full page")
    };
    assert!(bad.is_empty(), "{bad:?}");
    assert_eq!(page.shown().count(), rows.len());
    for (r, row) in page.shown().zip(rows) {
        assert!(row["words"].is_object());
        assert_eq!(r.id, row["id"]);
        assert_eq!(r.subject, row["subject_label"]);
        assert_eq!(r.scope, row["scope_label"]);
        assert_eq!(r.removal_note.as_deref(), row["removal_note"].as_str());
        assert_eq!(r.problem.as_deref(), row["problem"]["text"].as_str());
    }
}

#[test]
fn recorded_commands_keep_unconfirmed_outcomes_out_of_success() {
    let rows: Value = serde_json::from_str(include_str!(
        "../../../fixtures/chat-commands-v1/exchanges.json"
    ))
    .unwrap();
    let mut counts = [0; 4];
    for (name, row) in rows.as_object().unwrap() {
        let body = &row["reply"];
        let wrapped = serde_json::to_vec(&json!({"result":body})).unwrap();
        if row["frame"] == "error" {
            let err = commands::decode::<Value>(&serde_json::to_vec(body).unwrap()).unwrap_err();
            assert!(matches!(err, Failure::Refused(_)));
            assert_eq!(err.code().unwrap(), body["code"]);
            counts[0] += 1;
            continue;
        }
        match row["request"]["method"].as_str().unwrap() {
            "commands.describe" => {
                let cs: Vec<Command> = serde_json::from_value(body["commands"].clone()).unwrap();
                assert_eq!(cs.len(), 2);
                for c in cs {
                    assert_ne!(commands::confirmation(&c), Confirmation::NoRun);
                }
                counts[1] += 1;
            }
            "commands.preview" => {
                let p: Preview = commands::decode(&wrapped).unwrap();
                assert_eq!(p.available, body["available"]);
                if let Some(reason) = p.reason {
                    assert_eq!(reason, body["reason"]);
                }
                counts[2] += 1;
            }
            "commands.run" => {
                let r: RunReply = commands::decode(&wrapped).unwrap();
                assert_eq!(r.outcome, body["outcome"]);
                assert_eq!(commands::outcome_done(&r.outcome), r.outcome == "applied");
                counts[3] += 1;
            }
            _ => panic!("{name}"),
        }
    }
    assert_eq!(counts, [6, 1, 12, 14]);
}
