//! A new copy of an automation the person removed needs a decision. A limit
//! did not stop it. All settings, including a long note, belong to the review.

use super::*;

macro_rules! resume {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../fixtures/flow-decision-phone-v1.6-pretag/decision-resume-",
            $name,
            "-request.json"
        ))
    };
}

fn served(text: &str, now: i64) -> Value {
    let mut record: Value = serde_json::from_str(text).unwrap();
    record["elicitationId"] = json!("resume-example");
    record["state"] = json!("pending");
    record["round"] = json!(1);
    record["createdAtMs"] = json!(now);
    record["expiresAtMs"] = json!(now + record["expires_in_ms"].as_i64().unwrap());
    record["flowDecision"] = record["flow_decision"].take();
    record["requirePresence"] = record["require_presence"].take();
    record
}

#[test]
fn resume_after_removal_keeps_the_settings_and_sends_only_the_picked_answer() {
    let mut longest = 0;
    for text in [
        resume!("file"),
        resume!("file-changed-condition"),
        resume!("git-long-note"),
        resume!("github"),
    ] {
        for (digit, answer) in [("1", "reenable"), ("2", "keep")] {
            let (mut rt, wire) = window(SIZES[1], move |now| served(text, now));
            assert!(label(&rt, RUN).contains("Resume"));
            assert!(label(&rt, DECLINE).contains("Keep it off"));
            rt.update(|s, _| {
                super::super::picture_approval_folds(s, crate::state::FIRST, true, true)
            });
            settle(&mut rt, 3);
            let elements = rt.elements();
            let lines = || {
                elements
                    .iter()
                    .filter(|e| !e.exiting)
                    .filter_map(|e| e.text.as_deref())
            };
            assert!(!lines().any(|line| line.contains("reached its limit")));
            let record = served(text, 0);
            for fact in record["facts"].as_array().unwrap() {
                let value = fact["value"].as_str().unwrap();
                longest = longest.max(value.len());
                assert!(
                    elements
                        .iter()
                        .any(|e| !e.exiting && !e.text_cut && e.text.as_deref() == Some(value)),
                    "missing or cut: {}",
                    fact["label"]
                );
            }
            read_card(&mut rt);
            assert!(wire.borrow().is_empty());
            number(&mut rt, digit);
            if wire.borrow().is_empty() {
                number(&mut rt, digit);
            }
            assert_eq!(choices(&wire), [answer]);
        }
    }
    assert_eq!(longest, 4096);
}
