//! `incomplete.json`: reviews this computer couldn't check in full, each
//! naming what kept it from being complete, and the refusal of applying one,
//! which names the same.

use super::*;

const FLOW_CRON: &str = "@example/flow-cron";
const BOARD_TIDY: &str = "@example/flow-board-tidy";
const REMIND_AT: &str = "@example/flow-remind-at";
const CTO: &str = "@example/persona-cto";

fn entry(package: &str, module_id: Option<&str>, code: IncompleteCode) -> Incomplete {
    Incomplete {
        package: package.into(),
        version: "1.0.0".into(),
        module_id: module_id.map(str::to_owned),
        code,
    }
}

fn add(name: &'static str) -> Request {
    prepare(
        Change::Add {
            name,
            version: "1.0.0",
        },
        None,
    )
}

#[test]
fn incomplete_reviews_and_their_refusal_name_what_couldnt_be_checked() {
    let recording = recording(
        "incomplete.json",
        fixture!("catalog-review-v2/incomplete.json"),
        &[
            ("prepare-capability-missing", Use::Built),
            ("apply-capability-missing", Use::Built),
            ("prepare-consumer-unavailable", Use::Built),
            ("prepare-catalog-unavailable", Use::Built),
        ],
    );

    // Automations here is too old for the cron flow a persona needs.
    let cron = prepared(
        "prepare-capability-missing",
        recording.sent("prepare-capability-missing", &add("@example/persona-cron")),
    );
    let too_old = vec![entry(
        FLOW_CRON,
        Some("basal"),
        IncompleteCode::CapabilityMissing,
    )];
    assert!(!cron.complete);
    assert_eq!(cron.incomplete, too_old);
    assert_eq!(
        refused(
            "apply-capability-missing",
            apply_reply(recording.sent(
                "apply-capability-missing",
                &apply(
                    &cron.review_id,
                    &cron.review_digest,
                    "capability-missing",
                    None
                ),
            ))
        ),
        Refusal::ReviewIncomplete(too_old)
    );

    // Automations didn't answer its check.
    let tidy = prepared(
        "prepare-consumer-unavailable",
        recording.sent("prepare-consumer-unavailable", &add(BOARD_TIDY)),
    );
    assert_eq!(
        tidy.incomplete,
        [entry(
            BOARD_TIDY,
            Some("basal"),
            IncompleteCode::ConsumerUnavailable
        )]
    );

    // The daemon's list of modules couldn't be read: no module is named,
    // and the entries keep the service's order.
    let cto = prepared(
        "prepare-catalog-unavailable",
        recording.sent("prepare-catalog-unavailable", &add(CTO)),
    );
    assert_eq!(
        cto.incomplete,
        [
            entry(BOARD_TIDY, None, IncompleteCode::ConsumerUnavailable),
            entry(REMIND_AT, None, IncompleteCode::ConsumerUnavailable),
            entry(CTO, None, IncompleteCode::ConsumerUnavailable),
        ]
    );
    recording.done();
}

#[test]
fn a_complete_review_names_nothing_incomplete() {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("catalog-review-v2/plain-skill.json")).unwrap();
    let reply = rows
        .iter()
        .find(|row| {
            row["outcome"] == "response"
                && row["reply_bytes"]
                    .as_str()
                    .unwrap()
                    .contains("\"complete\":true")
        })
        .expect("a complete review");
    let review = read(
        "plain-skill",
        review_reply(
            Op::CatalogReviewPrepare,
            Ok(reply["reply_bytes"].as_str().unwrap().as_bytes().to_vec()),
        ),
    );
    assert!(review.complete);
    assert_eq!(review.incomplete, []);
}

#[test]
fn an_incomplete_refusal_reads_its_list_leniently() {
    let refusal = |detail: Value| {
        Refusal::read(
            &serde_json::from_value(serde_json::json!({
                "code": "review_incomplete",
                "detail": detail,
                "message": "not every package could be checked for approval",
            }))
            .unwrap(),
        )
    };
    // A service from before the list names none; an unreadable entry is
    // dropped; an unknown code is kept.
    assert_eq!(
        refusal(serde_json::json!({"packages": []})),
        Refusal::ReviewIncomplete(vec![])
    );
    assert_eq!(
        refusal(serde_json::json!({"incomplete": [
            {"code": "module_off", "package": BOARD_TIDY},
            {"code": "brand_new", "package": BOARD_TIDY, "version": "1.0.0"},
        ]})),
        Refusal::ReviewIncomplete(vec![entry(
            BOARD_TIDY,
            None,
            IncompleteCode::Unrecognized("brand_new".into())
        )])
    );
    assert_eq!(refusal(Value::Null).code(), Code::ReviewIncomplete);
}
