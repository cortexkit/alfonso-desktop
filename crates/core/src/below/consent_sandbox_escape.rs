//! Tests of `crate::wire::consent::sandbox_escape` that need a page: its words, rows or controls.

use crate::wire::Op;
use crate::wire::consent::AnswerDelivery;
use crate::wire::consent::AnswerRequest;
use crate::wire::consent::AnswerRequests;
use crate::wire::consent::Answered;
use crate::wire::consent::CallError;
use crate::wire::consent::card;
use crate::wire::consent::classified_answer_error;
use crate::wire::consent::classify_answer;
use crate::wire::consent::sandbox_escape::*;
use serde_json::Value;
use serde_json::json;
use sha2::{Digest, Sha256};

const NOW: i64 = 1_800_000_000_000;

const CASES: &str = fixture!("sandbox-escape-v1/cases.json");

fn vectors(file: &str) -> Value {
    serde_json::from_str(file).unwrap()
}

fn desktop() -> Value {
    vectors(CASES)["desktop-get"]["reply"]["result"].clone()
}

/// Approvals follows the person's setting for a command. On a paired
/// computer's card it always says whether the check is needed; its card here
/// leaves the flag out when it isn't.
#[test]
fn a_commands_check_follows_the_setting_as_recorded_here_and_over_a_pairing() {
    use crate::panes::ask_dialog::approval::sandbox::needs_check;
    for (paired, recorded) in [
        (
            true,
            fixture!("card-check-setting-v1.2/paired-desktop.json"),
        ),
        (
            false,
            fixture!("card-check-setting-v1.2/local-desktop.json"),
        ),
    ] {
        let recorded = vectors(recorded);
        for (setting, check) in [("tap", false), ("tap_and_check", true)] {
            let case = &recorded["sandbox"][setting];
            assert_eq!(case["setting"]["card_check"], setting);
            let card = card(&case["list"]["reply"]["result"]["records"][0]).unwrap();
            assert_eq!(
                needs_check(paired, true, card.require_presence),
                check,
                "paired {paired}, {setting}"
            );
            assert_eq!(case.get("answer_without_check_refused").is_some(), check);
        }
    }
}

#[test]
fn sandbox_escape_reads_the_pinned_desktop_confirmation_replies() {
    let readme = fixture!("sandbox-escape-desktop-v1/README.md");
    let cases = fixture!("sandbox-escape-desktop-v1/cases.json");
    let checksums = fixture!("sandbox-escape-desktop-v1/SHA256SUMS");
    assert_eq!(
        checksums.lines().collect::<Vec<_>>(),
        [
            format!("{:x}  README.md", Sha256::digest(readme)),
            format!("{:x}  cases.json", Sha256::digest(cases)),
        ]
    );

    let cases = vectors(cases);
    assert_eq!(cases.as_object().unwrap().len(), 7);
    for (name, choice, settled, check) in [
        ("run-once-confirmed", Choice::RunOnce, true, true),
        ("run-once-without-presence", Choice::RunOnce, true, false),
        ("always-programs-confirmed", Choice::Always, true, true),
        (
            "always-programs-without-presence",
            Choice::Always,
            true,
            false,
        ),
        ("run-once-declined", Choice::RunOnce, false, true),
        (
            "run-once-presence-unavailable",
            Choice::RunOnce,
            false,
            true,
        ),
        ("decline", Choice::Decline, true, false),
    ] {
        let case = &cases[name];
        let answer = &case["answer"];
        let body = &answer["reply"]["body"];
        let requester = &case["requester_get"]["reply"]["body"]["result"];
        let presence = requester
            .get("require_presence")
            .map(|v| v.as_bool().unwrap());
        assert_eq!(presence, check.then_some(true), "{name}");
        // These recordings start at the answer. Give the pending card the
        // recorded command, choices and check requirement before answering it.
        let mut pending = desktop();
        if settled {
            let record = &body["result"]["elicitation"];
            pending["sandboxEscape"] = record["sandboxEscape"].clone();
            pending["options"] = record["options"].clone();
            assert_eq!(card(record).unwrap().require_presence, presence, "{name}");
        }
        pending.as_object_mut().unwrap().remove("requirePresence");
        if let Some(flag) = presence {
            pending["requirePresence"] = json!(flag);
        }
        pending["elicitationId"] = answer["params"]["elicitationId"].clone();
        let pending = card(&pending).unwrap();
        assert_eq!(
            choice.grants()
                && crate::panes::ask_dialog::approval::sandbox::needs_check(
                    false,
                    true,
                    pending.require_presence
                ),
            check,
            "{name}"
        );
        assert_eq!(
            case.get("operator_confirm").is_some(),
            settled && check,
            "{name}"
        );
        let request = AnswerRequest::command(
            &pending,
            choice,
            false,
            true,
            NOW,
            &AnswerRequests::default(),
        )
        .unwrap();
        assert_eq!(answer["method"], Op::ConsentAnswer.name(), "{name}");
        assert_eq!(answer["params"]["choiceId"], request.choice(), "{name}");
        assert_eq!(
            answer["params"]["clientFeatures"],
            if choice == Choice::Always {
                json!([FEATURE, ALWAYS_FEATURE])
            } else {
                json!([FEATURE])
            },
            "{name}"
        );
        let reply = &answer["reply"];
        assert_eq!(requester["elicitation_id"], request.id(), "{name}");
        if settled {
            assert_eq!(reply["frame_type"], "response", "{name}");
            assert_eq!(requester["state"], "answered", "{name}");
            assert_eq!(requester["answered_choice_id"], request.choice(), "{name}");
            let mut development = body.clone();
            assert!(
                body["result"]["elicitation"]
                    .get("answeredDevice")
                    .is_none()
            );
            development["result"]["elicitation"]["answeredDevice"] =
                json!("00000000000000000000000000000000");
            for variant in [body, &development] {
                assert!(
                    matches!(
                        classify_answer(&serde_json::to_vec(variant).unwrap(), Some(&request)),
                        AnswerDelivery::Settled(Answered::Taken)
                    ),
                    "{name}"
                );
            }
        } else {
            assert_eq!(reply["frame_type"], "error", "{name}");
            assert_eq!(requester["state"], "pending", "{name}");
            // The service can reword its explanation without settling the request.
            let mut reworded = body.clone();
            reworded["message"] = json!("The check stopped.");
            for variant in [body, &reworded] {
                let error = CallError::Module(serde_json::from_value(variant.clone()).unwrap());
                assert!(
                    matches!(
                        classified_answer_error(&error),
                        AnswerDelivery::CommandCheckRefused
                    ),
                    "{name}"
                );
            }
        }
    }
}
