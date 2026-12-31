use super::*;
use crate::wire::health::Health;
use serde_json::{Value, json};

fn recordings() -> Vec<Value> {
    let vectors: Value = serde_json::from_str(fixture!("start-anew-v2/cases.json")).unwrap();
    vectors["cases"].as_array().unwrap().clone()
}

fn missing(probed: u64) -> Report {
    Report {
        issue: Some(IdentityError::Missing),
        starting_anew: false,
        probed: Some(probed),
        exited: None,
    }
}

fn reply(manual: bool) -> Started {
    let id = if manual {
        "starting_anew_restart_by_hand"
    } else {
        "starting_anew"
    };
    let case = recordings()
        .into_iter()
        .find(|row| row["id"] == id)
        .unwrap();
    crate::wire::start_anew::decode(&serde_json::to_vec(&case["reply"]).unwrap()).unwrap()
}

#[test]
fn computers_start_anew_can_review_only_the_current_local_issue() {
    let mut held = Held::default();
    assert!(!held.observe(None, Some(missing(10))));
    assert!(held.card().is_none());
    held.observe(Some(1), Some(missing(10)));
    let first = held.review().unwrap();
    assert_eq!(
        issue_words(first.issue).0,
        "This computer’s identity is gone"
    );
    assert!(
        !held.observe(Some(1), Some(missing(11))),
        "a new probe of the same situation isn't a different question"
    );
    held.observe(
        Some(1),
        Some(Report {
            issue: Some(IdentityError::AnotherComputer),
            ..missing(12)
        }),
    );
    assert_eq!(
        held.review().unwrap().operation().choice,
        "identity_of_another_computer"
    );
    assert!(!held.begin(first));
    held.observe(
        Some(1),
        Some(Report {
            issue: None,
            ..missing(13)
        }),
    );
    assert!(held.card().is_none());
    held.observe(Some(1), Some(missing(14)));
    assert!(
        !held.begin(first),
        "the same issue returning doesn't revive an old press"
    );
    let second = held.review().unwrap();
    held.observe(None, Some(missing(15)));
    held.observe(Some(2), Some(missing(16)));
    assert!(!held.begin(second));
    assert!(held.begin(held.review().unwrap()));
    assert!(held.review().is_none());
}

#[test]
fn computers_start_anew_does_not_repeat_a_write_with_no_answer() {
    for (failure, message) in [
        (
            Failure::Lost,
            Some("Alfonso doesn’t know whether that worked. It’s looking."),
        ),
        (Failure::NotNeeded, None),
    ] {
        let mut held = Held::default();
        held.observe(Some(1), Some(missing(10)));
        let review = held.review().unwrap();
        assert!(held.begin(review));
        held.answered(review, Err(failure), 20);
        assert!(held.review().is_none());
        if let Some(message) = message {
            assert!(
                matches!(held.card(), Some(Card::Issue { line: Some(line), .. }) if line == message)
            );
        } else {
            assert!(held.card().is_none());
        }
        held.observe(Some(1), Some(missing(19)));
        assert!(held.review().is_none());
        held.observe(Some(1), Some(missing(21)));
        assert!(matches!(held.card(), Some(Card::Issue { line: None, .. })));
        assert!(held.review().is_some(), "only a new press can try again");
    }
}

#[test]
fn computers_start_anew_remembers_the_reply_not_the_old_processs_warning() {
    for manual in [false, true] {
        let mut held = Held::default();
        held.observe(Some(1), Some(missing(10)));
        let review = held.review().unwrap();
        held.begin(review);
        held.answered(review, Ok(reply(manual)), 11);
        held.observe(Some(1), Some(missing(12)));
        assert!(
            matches!(held.card(), Some(Card::Started(reply)) if reply.restart_needed == manual)
        );
        assert!(held.review().is_none());
        held.observe(
            Some(1),
            Some(Report {
                exited: Some(5),
                ..missing(12)
            }),
        );
        assert!(
            held.review().is_none(),
            "a roster read can first report a much older exit"
        );
        held.observe(None, None);
        held.observe(
            Some(1),
            Some(Report {
                issue: None,
                exited: Some(13),
                starting_anew: true,
                ..missing(14)
            }),
        );
        assert!(matches!(held.card(), Some(Card::Started(reply)) if !reply.restart_needed));
        held.observe(
            Some(1),
            Some(Report {
                exited: Some(13),
                ..missing(15)
            }),
        );
        assert!(matches!(
            held.card(),
            Some(Card::Issue {
                issue: IdentityError::Missing,
                ..
            })
        ));
        assert!(held.review().is_some());
    }
}

#[test]
fn computers_start_anew_done_does_not_unhide_the_old_automatic_restart_report() {
    for manual in [false, true] {
        let mut held = Held::default();
        held.observe(Some(1), Some(missing(10)));
        let review = held.review().unwrap();
        held.begin(review);
        held.answered(review, Ok(reply(manual)), 11);
        held.done();
        held.observe(Some(1), Some(missing(12)));
        assert_eq!(held.review().is_some(), manual);
        held.observe(
            Some(1),
            Some(Report {
                exited: Some(13),
                ..missing(14)
            }),
        );
        assert!(
            held.review().is_some(),
            "an observed restart can replace a result even if the startup probe was missed"
        );
    }
}

#[test]
fn computers_start_anew_replays_every_recorded_health_and_outcome() {
    let cases = recordings();
    assert_eq!(cases.len(), 19);
    for row in cases {
        let id = row["id"].as_str().unwrap();
        let recorded = &row["health"];
        // The recordings are the module's answers; the app reads their
        // identity metric inside the supervisor's cached health envelope.
        let entries = serde_json::from_value(json!([{
            "module_id":"callosum", "status":recorded["status"], "summary":recorded["summary"],
            "metrics":{"identity_error":recorded["identity_error"]}, "consecutive_failures":0,
            "last_probe_ms":10
        }]))
        .unwrap();
        let mut health = Health::default();
        health.set_entries(Ok(entries));
        let mut held = Held::default();
        held.observe(Some(1), health.callosum_identity());
        let issue = match recorded["identity_error"].as_str() {
            None => None,
            Some("identity_missing") => Some(IdentityError::Missing),
            Some("identity_of_another_computer") => Some(IdentityError::AnotherComputer),
            Some(other) => panic!("{id} has the unknown reason {other}"),
        };
        assert_eq!(held.review().map(|review| review.issue), issue, "{id}");
        let Some(review) = held.review() else {
            assert!(held.card().is_none());
            assert_eq!(
                Failure::refusal(row["error"]["code"].as_str().unwrap()),
                Failure::NotNeeded
            );
            continue;
        };
        assert!(held.begin(review), "{id}");
        if let Some(reply) = row.get("reply") {
            let reply = crate::wire::start_anew::decode(&serde_json::to_vec(reply).unwrap());
            held.answered(review, reply, 11);
            held.observe(Some(1), health.callosum_identity());
            let restart = id != "starting_anew";
            let Some(Card::Started(reply)) = held.card() else {
                panic!("{id} did not show the result")
            };
            assert_eq!(reply.restart_needed, restart, "{id}");
            assert_eq!(reply.kept_in, row["reply"]["kept_in"].as_str().unwrap());
            assert!(held.review().is_none());
            continue;
        }
        let failure = Failure::refusal(row["error"]["code"].as_str().unwrap());
        held.answered(review, Err(failure), 11);
        let expected = match id {
            "identity_came_back" => {
                assert!(held.card().is_none());
                assert!(
                    !held.observe(Some(1), health.callosum_identity()),
                    "the cached report is unchanged"
                );
                assert!(held.review().is_none());
                assert!(held.observe(
                    Some(1),
                    Some(Report {
                        issue: None,
                        ..missing(12)
                    })
                ));
                assert!(held.card().is_none());
                continue;
            }
            "busy" => "That’s already under way.",
            "declined" | "operator_declined" => {
                "Nothing changed. Verify it’s you to start as a new computer."
            }
            "could_not_ask" | "operator_could_not_ask" => {
                "This computer can’t ask you to verify it’s you right now. Nothing changed."
            }
            "vault_too_old" => "Update the Credential Vault first.",
            "vault_unavailable" => "The Credential Vault isn’t available right now. Try again.",
            "vault_full" => "The Credential Vault has no room to put the old identity aside.",
            "save_failed" => {
                "Connected Devices couldn’t save what it needs to start as a new computer. Try again."
            }
            "identity_changed" | "vault_protected" | "bad_request" | "not_authorized" => {
                "That didn’t work. Try again."
            }
            _ => panic!("missing outcome for {id}"),
        };
        assert!(
            matches!(held.card(), Some(Card::Issue { line: Some(words), .. }) if words == expected),
            "{id}"
        );
        assert!(held.review().is_some(), "{id} can take a fresh press");
    }
}
