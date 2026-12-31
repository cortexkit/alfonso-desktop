use std::collections::{BTreeMap, VecDeque};

use super::*;
use crate::doctor::check::*;
use crate::doctor::inputs::{FixArgsError, fix_args};

fn check(name: &str, outcome: CheckOutcome) -> CheckState {
    let path = format!("check/{name}");
    let mut state = CheckState::default();
    replay(&path, Mode::Check, |line| state.apply(line));
    state.process_ended(Some(exit(&path)));
    assert_end(&path, &state.run, outcome);
    state
}

fn group<'a>(state: &'a CheckState, name: &str) -> &'a Group {
    state
        .groups
        .groups
        .iter()
        .find(|group| group.id == name)
        .unwrap()
}

#[test]
fn module_advice_keeps_line_breaks_and_command_order() {
    let mut state = CheckState::default();
    replay_at(&pretag_root(), "check/module-advice", Mode::Check, |line| {
        state.apply(line)
    });
    let finding = &group(&state, "module:vault").findings[0];
    assert_eq!(finding.sentence, "The store is damaged.");
    assert_eq!(
        finding.detail.as_deref(),
        Some(
            "The store can't be read, so nothing in it can be used.\nIf you have no backup, move it aside. The vault then starts with an empty one."
        )
    );
    assert_eq!(
        finding.commands.as_deref().unwrap(),
        [
            "ck module stop vault",
            "mv ~/.local/share/cortexkit/vault/store.db ~/.local/share/cortexkit/vault/store.db.damaged",
            "ck module start vault",
        ]
    );
}

#[test]
fn missing_or_unreadable_advice_leaves_the_other_member_and_finding_intact() {
    let mut base = json!({
        "key":"test/issue", "sentence":"Something is wrong.", "severity":"error", "section":"attention",
        "id":"issue", "owner":"test", "next":[], "explains_from":false, "fix":null
    });
    let decode = |finding: &Value| {
        let line = line(
            Mode::Check,
            1,
            "finding",
            json!({"group":"module:test", "finding":finding}),
        )
        .unwrap();
        let Event::Group(group) = line.event else {
            panic!("expected a group event")
        };
        let GroupEvent::Finding(finding) = group.event else {
            panic!("expected a finding")
        };
        assert_eq!(finding.sentence, "Something is wrong.");
        (finding, line.unreadable_fields)
    };
    let (missing, unreadable) = decode(&base);
    assert!(missing.detail.is_none() && missing.commands.is_none());
    assert!(unreadable.is_empty());

    base["commands"] = json!(["one"]);
    for bad in [json!(["words"]), json!("é".repeat(1_001))] {
        base["detail"] = bad;
        let (finding, unreadable) = decode(&base);
        assert_eq!(unreadable, ["finding.detail"]);
        assert!(finding.detail.is_none());
        assert_eq!(finding.commands.as_deref().unwrap(), ["one"]);
    }

    let long = "é".repeat(1_000);
    base["detail"] = json!(&long);
    for bad in [
        json!("one"),
        json!(["one", false]),
        json!([]),
        json!(vec!["x"; 5]),
    ] {
        base["commands"] = bad;
        let (finding, unreadable) = decode(&base);
        assert_eq!(unreadable, ["finding.commands"]);
        assert!(finding.commands.is_none());
        assert_eq!(finding.detail.as_deref(), Some(long.as_str()));
    }

    base["next"] = json!([{"label": "Keep the labelled command", "command": "one"}]);
    base["commands"] = json!(["one", "one ", "two", "one"]);
    let (finding, unreadable) = decode(&base);
    assert!(unreadable.is_empty());
    assert_eq!(finding.commands.as_deref().unwrap(), ["one ", "two"]);
    assert_eq!(finding.next.unwrap()[0].label, "Keep the labelled command");
}

#[test]
fn malformed_lines_keep_their_sequence_and_do_not_hide_later_groups() {
    let mut state = CheckState::default();
    state.apply(line(
        Mode::Check,
        1,
        "group_start",
        json!({"group": "unnamed"}),
    ));
    assert_eq!(state.running_groups().next().unwrap().id, "unnamed");
    state.apply(line(Mode::Check, 3, "summary", json!({"group": "unnamed"})));
    state.apply(line(
        Mode::Check,
        3,
        "group_end",
        json!({"group": "unnamed", "outcome": "new_result"}),
    ));
    state.apply(decode_line(Mode::Check, b"\xff"));
    state.apply(line(
        Mode::Check,
        5,
        "group_start",
        json!({"group": "another"}),
    ));
    assert_eq!(state.run.health.sequence_mismatches, 2);
    assert_eq!(
        state.run.health.first_sequence_mismatch,
        Some(SequenceMismatch {
            line: 2,
            expected: 2,
            observed: 3
        })
    );
    assert_eq!(
        state
            .run
            .health
            .unreadable
            .iter()
            .map(|line| line.seq)
            .collect::<Vec<_>>(),
        [Some(3), None]
    );
    assert_eq!(
        group(&state, "unnamed").status,
        GroupStatus::Ended {
            outcome: GroupOutcome::Other("new_result".into()),
            sentence: None
        }
    );
    assert_eq!(state.running_groups().next().unwrap().id, "another");
    assert_eq!(state.groups.groups[1].title, None);
    assert!(
        decode_line(
            Mode::Check,
            br#"{"schema":"future","seq":1,"type":"ready"}"#
        )
        .is_err()
    );
    assert!(
        line(
            Mode::Check,
            6,
            "group_end",
            json!({"group": "another", "outcome": "timed_out"})
        )
        .is_err()
    );
}

#[test]
fn a_finding_survives_an_unreadable_or_unknown_fix_without_offering_it() {
    // No pinned sample contains an unknown class or a malformed fix offer.
    let mut state = CheckState::default();
    let mut finding = json!({"key":"test/issue", "sentence":"Something is wrong.", "severity":"error", "section":"attention",
        "id":"issue", "owner":"test", "next":[], "explains_from": false,
        "fix": {"class":"future", "needs_stop":false, "steps":["Do a thing."], "digest": format!("sha256:{}", "a".repeat(64))}});
    state.apply(line(
        Mode::Check,
        1,
        "finding",
        json!({"group":"module:test", "finding":finding}),
    ));
    let unknown = &group(&state, "module:test").findings[0];
    assert_eq!(
        unknown.fix.as_ref().unwrap().class,
        FixClass::Other("future".into())
    );
    assert_eq!(unknown.selectable_fix(), Err(NoSelection::UnknownClass));
    assert_eq!(
        fix_args(&[unknown], false, false, None),
        Err(FixArgsError::NotSelectable {
            key: "test/issue".into(),
            reason: NoSelection::UnknownClass,
        })
    );
    assert!(state.run.health.partial.is_empty());

    finding["fix"]["digest"] = json!("wrong");
    finding["evidence"] = json!("a".repeat(64 * 1024));
    finding["next"] = json!([[]]);
    finding.as_object_mut().unwrap().shift_remove("owner");
    state.apply(line(
        Mode::Check,
        2,
        "finding",
        json!({"group":"module:test", "finding":finding}),
    ));
    let malformed = &group(&state, "module:test").findings[1];
    assert_eq!(malformed.sentence, "Something is wrong.");
    assert!(malformed.evidence.is_none());
    assert_eq!(malformed.selectable_fix(), Err(NoSelection::UnreadableFix));
    assert!(state.run.health.unreadable.is_empty());
    assert_eq!(
        state.run.health.partial,
        [PartialLine {
            seq: 2,
            unreadable_fields: vec![
                "finding.owner",
                "finding.next",
                "finding.fix",
                "finding.evidence"
            ]
        }]
    );

    finding["fix"] = Value::Null;
    finding["evidence"] = Value::Null;
    state.apply(line(
        Mode::Check,
        3,
        "finding",
        json!({"group":"module:test", "finding":finding}),
    ));
    assert_eq!(
        group(&state, "module:test").findings[2].evidence,
        Some(Value::Null)
    );
    assert_eq!(
        group(&state, "module:test").findings[2].selectable_fix(),
        Err(NoSelection::NoFix)
    );
    finding.as_object_mut().unwrap().shift_remove("key");
    assert!(
        line(
            Mode::Check,
            4,
            "finding",
            json!({"group":"module:test", "finding":finding})
        )
        .is_err()
    );
}

#[test]
fn healthy_summaries_are_not_findings() {
    let state = check("healthy", CheckOutcome::NoErrorFinding);
    assert_eq!(
        group(&state, "daemon").summaries,
        ["CortexKit service running"]
    );
    assert_eq!(
        group(&state, "modules").summaries,
        ["1 module running", "0 notes"]
    );
    assert_eq!(
        state.groups.received_findings(),
        ReceivedFindings::default()
    );
    assert_eq!(
        state.report.unwrap().counts,
        Counts {
            attention: 0,
            fine: 0,
            no_checks: 0
        }
    );
}

#[test]
fn findings_keep_sections_plans_advice_evidence_and_group_endings() {
    let state = check("findings", CheckOutcome::ErrorFinding);
    assert_eq!(
        state.groups.received_findings(),
        ReceivedFindings {
            attention: 3,
            fine: 2,
            has_error: true
        }
    );
    assert_eq!(
        state.report.as_ref().unwrap().counts,
        Counts {
            attention: 3,
            fine: 2,
            no_checks: 0
        }
    );
    let vault = group(&state, "module:vault");
    assert_eq!(vault.summaries, ["vault checked: 1 note"]);
    assert_eq!(
        group(&state, "modules").summaries,
        ["4 modules running", "1 note"]
    );
    let [cache, index, backup] = vault.findings.as_slice() else {
        panic!("expected three vault findings")
    };
    assert_eq!(
        (&cache.key[..], cache.id.as_deref(), cache.owner.as_deref()),
        ("vault/cache.bad", Some("cache.bad"), Some("vault"))
    );
    assert_eq!(cache.section, Section::Attention);
    assert_eq!(cache.severity, Severity::Error);
    assert_eq!(cache.sentence, "vault: The cache could not be read.");
    assert_eq!(
        cache.next.as_deref(),
        Some(
            &[Advice {
                label: "Run".into(),
                command: "ck doctor --fix".into()
            }][..]
        )
    );
    assert_eq!(
        cache.evidence,
        Some(json!([{"name": "attempts", "kind": "count", "value": 3}]))
    );
    let risky = cache.selectable_fix().unwrap();
    assert_eq!(risky.class, FixClass::Risky);
    assert!(risky.needs_stop);
    assert_eq!(risky.steps, ["Reset the fixture state."]);
    let safe = index.selectable_fix().unwrap();
    assert_eq!(safe.class, FixClass::Safe);
    assert!(!safe.needs_stop);
    assert_eq!(backup.section, Section::Fine);
    assert_eq!(backup.severity, Severity::Info);
    for (id, outcome, sentence) in [
        (
            "module:crashed",
            GroupOutcome::Failed,
            "crashed: The check exited without a report.",
        ),
        (
            "module:interrupted",
            GroupOutcome::Skipped,
            "interrupted: The check was interrupted.",
        ),
        (
            "module:timeout",
            GroupOutcome::TimedOut,
            "timeout: The check exceeded its deadline.",
        ),
    ] {
        assert_eq!(
            group(&state, id).status,
            GroupStatus::Ended {
                outcome,
                sentence: Some(sentence.into())
            }
        );
    }

    let pick = "vault/cache.bad@sha256:5b1d792b2f0a4097014946ba24bdd8b555bc3a0f64e556dd3ba156b04b76aca4,vault/index.stale@sha256:0df45abcb6eef7fefa87cc374068d5492d5d09f349e682b14b7aba242995c840";
    assert_eq!(
        fix_args(&[cache, index], true, true, Some(9)).unwrap(),
        [
            "doctor",
            "--fix",
            "--json",
            "--stream",
            "--only",
            pick,
            "--force",
            "--evidence",
            "--parent-window",
            "9",
        ]
    );
    assert!(
        !fix_args(&[cache], false, false, None)
            .unwrap()
            .iter()
            .any(|arg| arg == "--force")
    );
    assert!(
        !fix_args(&[index], true, false, None)
            .unwrap()
            .iter()
            .any(|arg| arg == "--force")
    );
    assert_eq!(
        fix_args(&[], false, false, None),
        Err(FixArgsError::EmptySelection)
    );
    assert_eq!(
        fix_args(&[cache, index, cache], true, false, None),
        Err(FixArgsError::DuplicateKey(cache.key.clone()))
    );
}

#[test]
fn no_checks_and_daemon_down_are_distinct() {
    let state = check("no-checks", CheckOutcome::NoErrorFinding);
    assert_eq!(
        group(&state, "module:example").status,
        GroupStatus::Ended {
            outcome: GroupOutcome::NoChecks,
            sentence: Some("example: No checks yet.".into()),
        }
    );
    assert_eq!(state.report.unwrap().counts.no_checks, 1);
    let state = check("daemon-down", CheckOutcome::ErrorFinding);
    let daemon = &group(&state, "daemon").findings[0];
    assert_eq!(daemon.key, "ck/daemon.unreachable");
    assert_eq!(daemon.severity, Severity::Error);
    assert!(daemon.evidence.is_none());
    assert_eq!(
        group(&state, "module:vault").findings[0].key,
        "vault/backup.ready"
    );
}

#[test]
fn from_orders_and_marks_the_explaining_module() {
    let state = check("explains-from", CheckOutcome::ErrorFinding);
    assert_eq!(
        state.start.as_ref().unwrap().from.as_ref().unwrap().module,
        "vault"
    );
    assert_eq!(state.groups.groups[2].id, "daemon");
    assert_eq!(state.groups.groups[3].id, "module:vault");
    assert_eq!(state.groups.groups[3].title.as_deref(), Some("vault"));
    assert_eq!(state.groups.groups[3].findings[0].explains_from, Some(true));
    assert_eq!(
        state.report.unwrap().from,
        Some(FromResult {
            module: "vault".into(),
            explained: true
        })
    );
}

#[test]
fn repeated_keys_are_not_selectable() {
    let state = check("repeated-key", CheckOutcome::NoErrorFinding);
    let [first, second] = group(&state, "module:vault").findings.as_slice() else {
        panic!("expected two findings")
    };
    assert_eq!(
        (&first.key[..], &second.key[..]),
        ("vault/cache.bad", "vault/cache.bad~2")
    );
    assert!(first.fix.is_none() && second.fix.is_none());
    assert_eq!(first.selectable_fix(), Err(NoSelection::NoFix));
    assert_eq!(second.selectable_fix(), Err(NoSelection::RepeatedKey));
}

#[test]
fn refusal_retains_its_error() {
    let state = check("refusal", CheckOutcome::Refused);
    assert!(state.start.is_none() && state.report.is_none());
    let error = state.run.last_error.unwrap();
    assert_eq!(error.code.as_deref(), Some("from_refused"));
    assert_eq!(
        error.sentence,
        "The --from file is not a valid ck.doctor.from/v1 object."
    );
}

#[test]
fn reader_keeps_going_through_unknown_type_and_field() {
    let state = check("reader", CheckOutcome::NoErrorFinding);
    let text = stdout("check/reader");
    let start = text.lines().next().unwrap();
    let raw: Value = serde_json::from_str(start).unwrap();
    assert_eq!(raw["future_field"], json!({"future_value": true}));
    let mut without_field = raw;
    without_field
        .as_object_mut()
        .unwrap()
        .shift_remove("future_field");
    assert_eq!(
        decode_line(Mode::Check, start.as_bytes()),
        decode_line(Mode::Check, &serde_json::to_vec(&without_field).unwrap())
    );
    assert_eq!(state.run.health.lines, 3);
    assert!(state.report.unwrap().ok);
}

#[test]
fn shuffled_groups_draw_in_start_order() {
    let original = check("findings", CheckOutcome::ErrorFinding);
    let text = stdout("check/findings");
    let mut events = text
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let start = events.next().unwrap();
    let end = events.next_back().unwrap();
    let mut by_group: BTreeMap<String, VecDeque<Value>> = BTreeMap::new();
    for event in events {
        by_group
            .entry(event["group"].as_str().unwrap().to_owned())
            .or_default()
            .push_back(event);
    }
    let mut shuffled = vec![start];
    while by_group.values().any(|queue| !queue.is_empty()) {
        shuffled.extend(by_group.values_mut().rev().filter_map(VecDeque::pop_front));
    }
    shuffled.push(end);
    let mut state = CheckState::default();
    for (i, mut event) in shuffled.into_iter().enumerate() {
        event["seq"] = json!(i + 1);
        state.apply(decode_line(
            Mode::Check,
            &serde_json::to_vec(&event).unwrap(),
        ));
    }
    fn ids(s: &CheckState) -> Vec<&str> {
        s.groups.groups.iter().map(|g| g.id.as_str()).collect()
    }
    assert_eq!(
        ids(&state),
        ids(&original),
        "interleaving must not change group order"
    );
    assert_eq!(state, original);
}

#[test]
fn cuts_of_every_check_are_unknown_without_end() {
    for name in CHECKS {
        let text = stdout(&format!("check/{name}"));
        let lines: Vec<_> = text.lines().collect();
        for cut in 0..lines.len() {
            let mut state = CheckState::default();
            for line in &lines[..cut] {
                state.apply(decode_line(Mode::Check, line.as_bytes()));
            }
            state.process_ended(Some(1));
            assert_eq!(
                state.run.completion,
                Completion::Unknown {
                    process_exit_code: Some(1)
                },
                "{name} cut after {cut}"
            );
        }
    }
    let mut state = CheckState::default();
    state.process_ended(Some(2));
    assert_eq!(state.run.completion, Completion::TooOld);
    let mut state = CheckState::default();
    state.apply(decode_line(Mode::Check, b"broken"));
    state.process_ended(Some(2));
    assert_eq!(
        state.run.completion,
        Completion::Unknown {
            process_exit_code: Some(2)
        }
    );
}
