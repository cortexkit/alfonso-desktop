use super::*;
use crate::doctor::check::{GroupHeading, ReceivedFindings};
use crate::doctor::fix::*;
use crate::doctor::issue::*;

fn fix(name: &str, keys: &[&str], outcome: FixOutcome) -> FixState {
    let path = format!("fix/{name}");
    let mut state = FixState::new(keys.iter().copied(), Vec::new());
    assert_eq!(
        state
            .progress
            .rows
            .iter()
            .map(|row| row.key.as_str())
            .collect::<Vec<_>>(),
        keys
    );
    replay(&path, Mode::Fix, |line| state.apply(line));
    state.process_ended(Some(exit(&path)));
    assert_end(&path, &state.run, outcome);
    state
}

#[test]
fn approved_fix_keeps_both_results_and_the_check_after() {
    let state = fix(
        "approved",
        &["vault/first", "vault/second"],
        FixOutcome::Failed,
    );
    let outcome = |i: usize| &state.progress.rows[i].status;
    assert_eq!(
        outcome(0),
        &FixStatus::Result {
            outcome: FixResult::Fixed,
            sentence: "The module reported the fix was applied.".into(),
            part_sentence: None,
        }
    );
    assert_eq!(
        outcome(1),
        &FixStatus::Result {
            outcome: FixResult::Refused,
            sentence: "The module refused the fix.".into(),
            part_sentence: None,
        }
    );
    assert_eq!(
        state.progress.rows[0].plan.as_ref().unwrap().steps,
        ["Reset the fixture state."]
    );
    assert_eq!(
        state.progress.confirmation,
        Confirmation::Answered {
            prompt: Some("Apply CortexKit doctor fixes: vault/first, vault/second?".into()),
            outcome: ConfirmOutcome::Approved,
        }
    );
    let after = state.after.unwrap();
    assert_eq!(after.groups[2].summaries, ["CortexKit service running"]);
    assert!(after.groups.iter().all(|group| group.title.is_none()));
    assert_eq!(
        after.received_findings(),
        ReceivedFindings {
            attention: 1,
            ..ReceivedFindings::default()
        }
    );
    assert_eq!(after.groups.last().unwrap().findings[0].key, "vault/second");
}

#[test]
fn after_check_uses_prior_headings_for_the_groups_it_actually_received() {
    let mut state = FixState::new(
        ["vault/first", "vault/second"],
        vec![
            GroupHeading {
                id: "disk".into(),
                title: "Disk".into(),
            },
            GroupHeading {
                id: "daemon".into(),
                title: "Daemon".into(),
            },
            GroupHeading {
                id: "not-in-this-check".into(),
                title: "Unused".into(),
            },
        ],
    );
    replay("fix/approved", Mode::Fix, |line| {
        let seq = line.as_ref().unwrap().seq;
        state.apply(line);
        match seq {
            2 => assert_eq!(state.progress.rows[0].status, FixStatus::Planned),
            3 => assert_eq!(
                state.progress.confirmation,
                Confirmation::Waiting {
                    prompt: "Apply CortexKit doctor fixes: vault/first, vault/second?".into()
                }
            ),
            5 => assert_eq!(
                state.progress.rows[0].status,
                FixStatus::Started { step: None }
            ),
            _ => {}
        }
    });
    let after = state.after.unwrap();
    assert_eq!(
        after
            .groups
            .iter()
            .map(|group| group.id.as_str())
            .collect::<Vec<_>>(),
        [
            "disk",
            "daemon",
            "install",
            "service",
            "update",
            "modules",
            "module:vault",
        ]
    );
    assert_eq!(after.groups[0].title.as_deref(), Some("Disk"));
    assert_eq!(after.groups[1].title.as_deref(), Some("Daemon"));
    assert_eq!(after.groups[2].title, None);
}

#[test]
fn declined_or_cancelled_fix_changes_nothing() {
    for (name, outcome) in [
        ("declined", ConfirmOutcome::Declined),
        ("cancelled", ConfirmOutcome::Cancelled),
    ] {
        let state = fix(name, &["vault/first"], FixOutcome::NothingChanged);
        assert!(
            matches!(state.progress.confirmation, Confirmation::Answered { outcome: actual, .. } if actual == outcome)
        );
        assert_eq!(state.progress.rows[0].status, FixStatus::Planned);
        assert!(state.after.is_none());
    }
}

#[test]
fn all_skipped_means_nothing_changed_without_prompt() {
    let state = fix(
        "all-skipped",
        &["vault/missing", "vault/first"],
        FixOutcome::NothingChanged,
    );
    assert_eq!(state.progress.confirmation, Confirmation::NotRequested);
    assert!(state.after.is_none());
    assert_eq!(
        state.progress.rows[0].status,
        FixStatus::Skipped {
            reason: SkipReason::Gone,
            sentence: "The finding is no longer present.".into()
        }
    );
    assert_eq!(
        state.progress.rows[1].status,
        FixStatus::Skipped {
            reason: SkipReason::Changed,
            sentence: "The fix plan has changed since it was shown.".into()
        }
    );
}

#[test]
fn stale_digest_is_skipped_without_preventing_the_other_fix() {
    let state = fix(
        "changed-plan",
        &["vault/first", "vault/second"],
        FixOutcome::Fixed,
    );
    assert!(matches!(
        state.progress.rows[0].status,
        FixStatus::Skipped {
            reason: SkipReason::Changed,
            ..
        }
    ));
    assert!(state.progress.rows[0].plan.is_none());
    assert!(matches!(
        state.progress.rows[1].status,
        FixStatus::Result {
            outcome: FixResult::Fixed,
            ..
        }
    ));
    let after = state.after.unwrap();
    assert_eq!(after.groups.last().unwrap().findings[0].key, "vault/first");
}

#[test]
fn fix_result_omits_only_an_unreadable_part_sentence() {
    let result = |value: Value| {
        line(
            Mode::Fix,
            6,
            "fix_result",
            json!({
                "key": "vault/first", "outcome": "fixed",
                "sentence": "The module reported the fix was applied.", "part_sentence": value,
            }),
        )
        .unwrap()
    };
    let full = "é".repeat(600);
    let reading = result(json!(full));
    assert!(reading.unreadable_fields.is_empty());
    assert!(matches!(reading.event, Event::Fix {
        event: FixEvent::Result { part_sentence: Some(words), .. }, ..
    } if words == full));
    for bad in [json!(false), json!("é".repeat(601)), json!("Two\nlines")] {
        let reading = result(bad);
        assert_eq!(reading.unreadable_fields, ["part_sentence"]);
        assert_eq!(
            reading.event,
            Event::Fix {
                command_id: None,
                event: FixEvent::Result {
                    key: "vault/first".into(),
                    outcome: FixResult::Fixed,
                    sentence: "The module reported the fix was applied.".into(),
                    part_sentence: None,
                },
            }
        );
    }
}

#[test]
fn fix_progress_reads_a_sentence_and_optional_paired_counts() {
    let full = "é".repeat(200);
    for (fields, sentence, count) in [
        (
            json!({"key":"vault/first", "sentence":"Reading…", "done":3, "of":5}),
            "Reading…",
            Some((3, 5)),
        ),
        (
            json!({"key":"vault/first", "sentence":full}),
            full.as_str(),
            None,
        ),
    ] {
        let reading = line(Mode::Fix, 6, "fix_progress", fields).unwrap();
        assert_eq!(
            reading.event,
            Event::Fix {
                command_id: None,
                event: FixEvent::Progress {
                    key: "vault/first".into(),
                    step: FixStep {
                        sentence: sentence.into(),
                        count
                    }
                },
            }
        );
    }
}

#[test]
fn malformed_fix_progress_costs_only_that_line() {
    let results = [
        json!({"key":"vault/first", "sentence":4}),
        json!({"key":"vault/first", "sentence":"é".repeat(201)}),
        json!({"key":"vault/first", "sentence":"Two\nlines"}),
        json!({"key":"vault/first", "sentence":"Reading…", "done":3}),
        json!({"key":"vault/first", "sentence":"Reading…", "done":6, "of":5}),
        json!({"key":"vault/first", "sentence":"Reading…", "done":1.5, "of":5}),
        json!({"key":"vault/first", "sentence":"Reading…", "done":-1, "of":5}),
    ];
    for fields in results {
        let mut state = FixState::new(["vault/first"], Vec::new());
        for bytes in stdout("fix/approved").lines().take(5) {
            state.apply(decode_line(Mode::Fix, bytes.as_bytes()));
        }
        state.apply(line(Mode::Fix, 6, "fix_progress", fields));
        assert_eq!(state.run.health.unreadable.len(), 1);
        assert_eq!(
            state.progress.rows[0].status,
            FixStatus::Started { step: None }
        );
        state.apply(line(
            Mode::Fix,
            7,
            "fix_result",
            json!({
                "key":"vault/first", "outcome":"fixed", "sentence":"Fixed.",
            }),
        ));
        assert!(matches!(
            state.progress.rows[0].status,
            FixStatus::Result {
                outcome: FixResult::Fixed,
                ..
            }
        ));
    }
}

fn preview() -> IssuePreview {
    decode_issue_preview(stdout("issue/preview").as_bytes()).unwrap()
}

#[test]
fn issue_preview_is_one_object_with_two_distinct_public_targets() {
    let path = "issue/preview";
    let text = stdout(path);
    assert_eq!(exit(path), 0);
    assert_eq!(text.lines().count(), 1);
    assert!(decode_line(Mode::Issue, text.as_bytes()).is_err());
    let preview = preview();
    assert_eq!(
        preview.digest,
        "sha256:23adbe0395202e4f9bc125fd824b9c23a11b699ebcc2ff1f1930c27532874ed9"
    );
    assert!(preview.kept_local.is_empty());
    assert_eq!(preview.targets.len(), 2);
    for (target, owner) in preview.targets.iter().zip(["alpha", "beta"]) {
        assert_eq!(target.owner, owner);
        assert_eq!(
            target.repository,
            format!("https://github.com/example/{owner}")
        );
        assert_eq!(target.title, format!("{owner}: fixture.degraded"));
        assert!(target.public);
        assert_eq!(
            serde_json::from_str::<Value>(&target.text).unwrap()["schema"],
            "ck.doctor-report/v1"
        );
    }
    assert_ne!(preview.targets[0].text, preview.targets[1].text);
    assert!(
        decode_issue_preview(
            br#"{"schema":"ck.doctor.issue_preview/v2","digest":"x","targets":[],"kept_local":[]}"#
        )
        .is_err()
    );
}

#[test]
fn issue_previews_carry_github_state_without_changing_their_targets() {
    let base = preview();
    let without_words = [
        "preview-gh-missing",
        "preview-gh-signed-out",
        "preview-gh-signed-in",
    ];
    let mut digests = Vec::new();
    for name in without_words {
        let path = format!("issue/{name}");
        let text = stdout(&path);
        assert_eq!(exit(&path), 0);
        assert_eq!(text.lines().count(), 1);
        let preview = decode_issue_preview(text.as_bytes()).unwrap();
        assert_eq!(preview.targets, base.targets, "{name}");
        assert!(preview.kept_local.is_empty(), "{name}");
        digests.push(preview.digest);
    }
    assert_eq!(digests[0], digests[1]);
    assert_eq!(digests[1], digests[2]);

    let words_path = "issue/preview-with-words";
    assert_eq!(exit(words_path), 0);
    let with_words = decode_issue_preview(stdout(words_path).as_bytes()).unwrap();
    assert_eq!(with_words.targets.len(), base.targets.len());
    assert!(with_words.kept_local.is_empty());
    assert_ne!(with_words.digest, digests[0]);
    for target in &with_words.targets {
        assert!(
            target
                .text
                .contains("The module stopped after I resumed my laptop.")
        );
    }
}

#[test]
fn issue_submit_reports_filed_cancelled_and_changed_snapshot() {
    for (name, outcome) in [
        ("approved", IssueOutcome::AllFiled),
        ("cancelled", IssueOutcome::NotConfirmed),
        ("changed-snapshot", IssueOutcome::ReportChanged),
    ] {
        let path = format!("issue/{name}");
        let preview = preview();
        let mut state = IssueState::new(preview.clone());
        replay(&path, Mode::Issue, |line| state.apply(line));
        assert_end(&path, &state.run, outcome);
        assert_eq!(state.preview, Some(preview));
        match outcome {
            IssueOutcome::AllFiled => {
                let result = state.result.unwrap();
                assert_eq!(result.outcome, FilingOutcome::Filed);
                assert!(result.failed.is_empty() && result.kept_local.is_empty());
                assert_eq!(
                    result.filed,
                    [
                        FiledIssue {
                            owner: "alpha".into(),
                            url: "https://github.com/example/alpha/issues/1".into()
                        },
                        FiledIssue {
                            owner: "beta".into(),
                            url: "https://github.com/example/beta/issues/2".into()
                        },
                    ]
                );
                assert!(matches!(
                    state.confirmation,
                    Confirmation::Answered {
                        outcome: ConfirmOutcome::Approved,
                        ..
                    }
                ));
            }
            IssueOutcome::NotConfirmed => {
                assert!(state.result.is_none());
                assert!(matches!(state.confirmation, Confirmation::Answered {
                    prompt: Some(ref prompt), outcome: ConfirmOutcome::Cancelled,
                } if prompt.contains("github.com/example/alpha") && prompt.contains("github.com/example/beta")));
            }
            IssueOutcome::ReportChanged => {
                assert_eq!(state.confirmation, Confirmation::NotRequested);
                assert!(state.result.is_none());
                let error = state.run.last_error.unwrap();
                assert_eq!(error.code.as_deref(), Some("report_changed"));
                assert_eq!(
                    error.sentence,
                    "The report changed since you saw it; show it again."
                );
            }
            _ => unreachable!(),
        }
    }
}
