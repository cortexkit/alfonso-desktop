//! The third answer of a command card, "Always allow these programs for
//! this project", read and answered against Cingulate's `always.json`
//! samples.

use super::*;
use crate::wire::consent::{
    AnswerRequests, Answered, CallError, card, classified_answer, classified_answer_error,
    classify_answer, request,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{future::ready, sync::Arc};

const NOW: i64 = 1_800_000_000_000;
const ALWAYS: &str = fixture!("sandbox-escape-v1/always.json");

fn cases() -> Value {
    serde_json::from_str(ALWAYS).unwrap()
}

/// The card as Cingulate serves it to a reader that declares the feature,
/// for a project with two other worktrees. The samples answer it as `el_1`.
fn served() -> Value {
    cases()["get-with-feature"]["reply"]["result"].clone()
}

/// The card for the project without other worktrees, as filed in
/// `file-without-worktrees`. The samples answer it as `el_2`.
fn served_without_worktrees() -> Value {
    let cases = cases();
    let mut record = served();
    record["elicitationId"] = json!("el_2");
    record["sandboxEscape"] = cases["file-without-worktrees"]["params"]["sandbox_escape"].clone();
    assert_eq!(
        record["sandboxEscape"],
        cases["always-without-checkbox"]["reply"]["result"]["elicitation"]["sandboxEscape"],
        "the card the sample answers"
    );
    record
}

fn answer(record: &Value, choice: Choice, worktrees: bool) -> Arc<AnswerRequest> {
    AnswerRequest::command(
        &card(record).unwrap(),
        choice,
        worktrees,
        true,
        NOW,
        &AnswerRequests::default(),
    )
    .unwrap()
}

/// The request bytes a sample's answer parameters make.
fn sample_body(case: &str) -> Vec<u8> {
    request(Op::ConsentAnswer, &cases()[case]["params"]).2
}

#[test]
fn sandbox_escape_samples_match_cingulates_checksums() {
    let files = [
        ("README.md", fixture!("sandbox-escape-v1/README.md")),
        ("always.json", ALWAYS),
        ("cases.json", fixture!("sandbox-escape-v1/cases.json")),
        (
            "development.json",
            fixture!("sandbox-escape-v1/development.json"),
        ),
        (
            "partly-read.json",
            fixture!("sandbox-escape-v1/partly-read.json"),
        ),
    ];
    assert_eq!(
        fixture!("sandbox-escape-v1/SHA256SUMS")
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>(),
        files.map(|(name, text)| format!("{:x}  {name}", Sha256::digest(text)))
    );
}

#[test]
fn sandbox_always_reads_every_sample() {
    let cases = cases();
    let cases = cases.as_object().unwrap();
    // The local check now follows the card. The Desktop recordings cover
    // both answers, with and without a required check.
    assert_eq!(cases.len(), 38);
    assert!(!cases.contains_key("desktop-without-confirmation-refused"));
    for (name, case) in cases {
        let method = case["method"].as_str().unwrap();
        let reply = &case["reply"];
        let result = &reply["result"];
        if let Some(error) = reply.get("error") {
            let code = error["code"].as_str().unwrap();
            let delivery = classified_answer_error(&CallError::Module(
                serde_json::from_value(error.clone()).unwrap(),
            ));
            match (method, code) {
                ("consent.request", "elicitation_invalid_request") => {
                    // Cingulate refuses the filing, and the app would not
                    // read a card that carried it.
                    let request =
                        serde_json::from_value::<Request>(case["params"]["sandbox_escape"].clone());
                    assert!(!request.is_ok_and(|request| request.valid()), "{name}");
                }
                ("consent.answer", CHECK_REFUSED) => assert!(
                    matches!(delivery, AnswerDelivery::CommandCheckRefused),
                    "{name}"
                ),
                ("consent.answer", "peer_build_not_production") => {
                    assert!(matches!(delivery, AnswerDelivery::CommandNotHere), "{name}")
                }
                ("consent.answer", "elicitation_expired") => assert!(
                    matches!(delivery, AnswerDelivery::Settled(Answered::Closed(_))),
                    "{name}"
                ),
                ("consent.answer", "elicitation_invalid_choice") => {
                    assert!(matches!(delivery, AnswerDelivery::NotTaken(_)), "{name}")
                }
                _ => panic!("uncovered refusal {name}: {method} {code}"),
            }
            continue;
        }
        match method {
            "consent.request" => {
                let request: Request =
                    serde_json::from_value(case["params"]["sandbox_escape"].clone()).unwrap();
                assert!(request.valid(), "{name}");
                assert!(request.always_programs.is_some(), "{name}");
                assert!(result["elicitation_id"].is_string(), "{name}");
            }
            // The person's app reads the card, declaring its features.
            "consent.get" if case["params"].get("clientFeatures").is_some() => {
                let decoded = card(reply).unwrap();
                assert_eq!(decoded, card(result).unwrap());
                let served = case["params"]["clientFeatures"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(ALWAYS_FEATURE));
                let details = decoded.sandbox_escape.as_ref().unwrap();
                assert_eq!(details.always.is_some(), served, "{name}");
                assert_eq!(details.choices().len(), 2 + usize::from(served), "{name}");
                assert_eq!(
                    offers(&decoded, Choice::Always, true, NOW),
                    served,
                    "{name}"
                );
                assert!(offers(&decoded, Choice::RunOnce, true, NOW), "{name}");
            }
            // The agent that filed the card reads it back: its own
            // snake_case fields, with the box as `include_worktrees`.
            "consent.get" => {
                let request: Request =
                    serde_json::from_value(result["sandbox_escape"].clone()).unwrap();
                assert!(request.valid(), "{name}");
                assert_eq!(result["answered_choice_id"], Choice::Always.id(), "{name}");
                assert_eq!(result["include_worktrees"], true, "{name}");
            }
            "consent.answers" => {
                let records = result["records"].as_array().unwrap();
                assert_eq!(records.len(), 1, "{name}");
                for record in records {
                    let request: Request =
                        serde_json::from_value(record["sandbox_escape"].clone()).unwrap();
                    assert!(request.valid(), "{name}");
                    assert_eq!(record["answered_choice_id"], Choice::Always.id(), "{name}");
                    assert_eq!(record["include_worktrees"], true, "{name}");
                }
            }
            "consent.answer" => {
                assert!(
                    matches!(
                        classified_answer(&serde_json::to_vec(reply).unwrap()),
                        AnswerDelivery::Settled(Answered::Taken)
                    ),
                    "{name}"
                );
                let record = &result["elicitation"];
                let decoded = card(record).unwrap();
                assert_eq!(decoded.state, "answered", "{name}");
                assert!(decoded.sandbox_escape.unwrap().always.is_some(), "{name}");
                assert_eq!(record["answeredChoiceId"], case["params"]["choiceId"]);
                assert_eq!(
                    record.get("includeWorktrees"),
                    case["params"].get("includeWorktrees"),
                    "{name}"
                );
            }
            _ => panic!("uncovered sample {name}: {method}"),
        }
    }
}

#[test]
fn sandbox_always_reads_the_project_programs_and_worktrees() {
    let decoded = card(&served()).unwrap();
    let details = decoded.sandbox_escape.as_ref().unwrap();
    let text = |line: &CodeLine| line.0.iter().map(|t| t.text.as_str()).collect::<String>();
    let always = details.always.as_ref().unwrap();
    assert_eq!(text(&always.project), "/example/orchard");
    assert_eq!(
        always.programs.iter().map(text).collect::<Vec<_>>(),
        ["/example/bin/inventory", "/example/bin/report"]
    );
    assert_eq!(
        always.worktrees.iter().map(text).collect::<Vec<_>>(),
        ["/example/orchard-spring", "/example/orchard-autumn"],
        "the worktrees keep the order Cingulate gives"
    );
    assert!(details.has_worktrees());
    assert_eq!(
        details.choices(),
        [Choice::RunOnce, Choice::Always, Choice::Decline]
    );
    assert_eq!(details.position(Choice::Decline), Some(2));

    let without = card(&served_without_worktrees()).unwrap();
    let details = without.sandbox_escape.as_ref().unwrap();
    assert!(details.always.as_ref().unwrap().worktrees.is_empty());
    assert!(!details.has_worktrees());

    let today = card(&cases()["get-without-feature"]["reply"]).unwrap();
    let details = today.sandbox_escape.as_ref().unwrap();
    assert_eq!(details.choices(), [Choice::RunOnce, Choice::Decline]);
    assert_eq!(details.position(Choice::Decline), Some(1));
    assert_eq!(details.position(Choice::Always), None);
    assert!(
        AnswerRequest::command(
            &today,
            Choice::Always,
            true,
            true,
            NOW,
            &AnswerRequests::default()
        )
        .is_err()
    );
}

#[test]
fn sandbox_always_reads_its_programs_only_with_its_answer() {
    // The programs without the answer, or the answer without the programs,
    // is no card Cingulate serves.
    let mut programs_alone = served();
    programs_alone["options"].as_array_mut().unwrap().pop();
    assert!(card(&programs_alone).is_err());
    let mut answer_alone = served();
    answer_alone["sandboxEscape"]
        .as_object_mut()
        .unwrap()
        .remove("always_programs");
    assert!(card(&answer_alone).is_err());
    let mut relabelled = served();
    relabelled["options"][2]["label"] = json!("Always allow");
    assert!(card(&relabelled).is_err());
    let mut null = served();
    null["sandboxEscape"]["always_programs"]["worktrees"] = Value::Null;
    assert!(card(&null).is_err());

    // A program's path with a character drawn as its code point keeps both
    // answers that let the command run off the card.
    let mut hidden = served();
    hidden["sandboxEscape"]["always_programs"]["programs"][1] =
        json!("/example/bin/re\u{200b}port");
    let hidden = card(&hidden).unwrap();
    assert!(!offers(&hidden, Choice::Always, true, NOW));
    assert!(!offers(&hidden, Choice::RunOnce, true, NOW));
    assert!(offers(&hidden, Choice::Decline, true, NOW));
}

#[test]
fn sandbox_always_answers_exactly_as_the_samples_show() {
    let ticked = answer(&served(), Choice::Always, true);
    assert_eq!(ticked.body(), sample_body("always-with-checkbox"));
    assert_eq!(ticked.include_worktrees(), Some(true));

    let unticked = answer(&served(), Choice::Always, false);
    let mut sent = cases()["always-with-checkbox"]["params"].clone();
    sent["includeWorktrees"] = json!(false);
    assert_eq!(unticked.body(), request(Op::ConsentAnswer, &sent).2);
    assert_eq!(unticked.include_worktrees(), Some(false));

    // Without other worktrees the answer carries no box, whatever it held.
    for worktrees in [true, false] {
        let request = answer(&served_without_worktrees(), Choice::Always, worktrees);
        assert_eq!(request.body(), sample_body("always-without-checkbox"));
        assert_eq!(request.include_worktrees(), None);
    }

    // Run once and Don't run never carry the box, even when it is ticked.
    for choice in [Choice::RunOnce, Choice::Decline] {
        let request = answer(&served(), choice, true);
        let body: Value = serde_json::from_slice(request.body()).unwrap();
        assert!(
            body["params"].get("includeWorktrees").is_none(),
            "{choice:?}"
        );
        assert_eq!(request.include_worktrees(), None);
    }

    // No answer the app makes is one the samples show refused.
    let made: Vec<Vec<u8>> = [served(), served_without_worktrees()]
        .iter()
        .flat_map(|record| {
            [Choice::RunOnce, Choice::Always, Choice::Decline]
                .into_iter()
                .flat_map(move |choice| [true, false].map(|ticked| (choice, ticked)))
                .map(move |(choice, ticked)| answer(record, choice, ticked).body().to_vec())
        })
        .collect();
    for refused in [
        "answer-with-non-boolean-checkbox",
        "answer-without-checkbox",
        "answer-without-feature",
        "decline-with-checkbox",
        "run-once-with-checkbox",
        "unexpected-checkbox",
    ] {
        assert!(!made.contains(&sample_body(refused)), "{refused}");
    }
}

#[test]
fn sandbox_always_waits_for_the_computer_like_run_once() {
    let request = answer(&served(), Choice::Always, true);
    assert!(request.checks_command());
    assert!(request.timeout() >= std::time::Duration::from_secs(300));
    assert!(!answer(&served(), Choice::Decline, true).checks_command());

    // The answer Cingulate took, read back, confirms the third answer.
    let reply = &cases()["always-with-checkbox"]["reply"];
    assert!(matches!(
        classify_answer(&serde_json::to_vec(reply).unwrap(), Some(&request)),
        AnswerDelivery::Settled(Answered::Taken)
    ));
}

#[test]
fn sandbox_always_keeps_one_answer_per_state_of_the_box() {
    let decoded = card(&served()).unwrap();
    let mut kept = AnswerRequests::default();
    let ticked = answer(&served(), Choice::Always, true);
    kept.keep(&decoded, ticked.clone()).unwrap();
    let again = AnswerRequest::command(&decoded, Choice::Always, true, true, NOW, &kept).unwrap();
    assert!(
        Arc::ptr_eq(&ticked, &again),
        "a retry resends the same answer"
    );
    let unticked =
        AnswerRequest::command(&decoded, Choice::Always, false, true, NOW, &kept).unwrap();
    assert!(!Arc::ptr_eq(&ticked, &unticked));
    assert_eq!(unticked.include_worktrees(), Some(false));
    let now_kept = kept.keep(&decoded, unticked.clone()).unwrap();
    assert!(
        Arc::ptr_eq(&now_kept, &unticked),
        "the box the other way is another answer, which replaces the kept one"
    );
}

#[tokio::test]
async fn sandbox_always_rereads_the_card_before_it_answers() {
    let request = answer(&served(), Choice::Always, true);
    let mut sent = 0;
    let outcome = after_check(
        &request,
        || ready(card(&served())),
        || NOW,
        || {
            sent += 1;
            ready(AnswerDelivery::Settled(Answered::Taken))
        },
    )
    .await;
    assert_eq!(sent, 1);
    assert!(matches!(outcome, AnswerDelivery::Settled(Answered::Taken)));

    // A card whose programs changed since the press is not answered.
    let mut changed = served();
    changed["sandboxEscape"]["always_programs"]["programs"] = json!(["/example/bin/other"]);
    let mut sent_changed = 0;
    let outcome = after_check(
        &request,
        || ready(card(&changed)),
        || NOW,
        || {
            sent_changed += 1;
            ready(AnswerDelivery::Settled(Answered::Taken))
        },
    )
    .await;
    assert_eq!(
        sent_changed, 0,
        "a changed program set must not be answered"
    );
    assert!(matches!(outcome, AnswerDelivery::CommandChanged(_)));
}
