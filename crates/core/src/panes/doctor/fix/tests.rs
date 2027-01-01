use super::*;
use crate::doctor::agent::NestedFixUpdate;
use crate::doctor::{Mode, decode_line};
use serde_json::json;

macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../../../fixtures/ck-doctor-stream-v1/fix/",
            $name,
            ".stdout.jsonl"
        ))
    };
}

fn check() -> CheckState {
    let mut check = CheckState::default();
    // The fix recordings name fixture plans, not the findings in the check
    // recording. Match the keys in memory, leaving the pinned bytes alone.
    for line in
        include_str!("../../../../../../fixtures/ck-doctor-stream-v1/check/findings.stdout.jsonl")
            .lines()
    {
        let line = line
            .replace("vault/index.stale", "vault/first")
            .replace("vault/cache.bad", "vault/second")
            .replace("vault/backup.ready", "vault/missing");
        check.apply(decode_line(Mode::Check, line.as_bytes()));
    }
    check
}

fn run(check: &CheckState, key: &str) -> Run {
    Run::new(
        Offer::new(find(&check.groups, key).unwrap()).unwrap(),
        check.start.as_ref().unwrap().groups.clone(),
    )
}

fn feed(run: &mut Run, line: &str) {
    run.apply(decode_line(Mode::Fix, line.as_bytes()), 0);
}

fn shown(session: &Session, before: &CheckState, run: Option<&Run>, opened: Option<&str>) -> Panel {
    shown_from(session, before, run, opened, Some(time()))
}

fn shown_from(
    session: &Session,
    before: &CheckState,
    run: Option<&Run>,
    opened: Option<&str>,
    at: Option<String>,
) -> Panel {
    session.panel(
        Display {
            before,
            failed: None,
            from: &CalledFrom::RefusedMessage {
                alfonso: "Stella".into(),
                at,
            },
            checked_at: None,
            opened,
            run,
        },
        |_| Some(time()),
    )
}

#[test]
fn doctor_refusal_time_changes_only_the_origin_not_the_back_row() {
    let (check, fix) = approved(false);
    let mut session = Session::default();
    session.observe(&check, &fix);
    for (at, line) in [
        (
            Some(time()),
            "Called from your message to Stella, which this computer refused at 10:26.",
        ),
        (
            None,
            "Called from your message to Stella, which this computer refused.",
        ),
    ] {
        let panel = shown_from(&session, &check, None, None, at);
        assert_eq!(panel.view.called_from.as_deref(), Some(line));
        let back = panel.back.unwrap();
        assert_eq!(back.button, BACK_TO_CHAT);
        assert_eq!(
            back.line,
            "Your message to Stella is still in its chat. It can be sent now."
        );
    }
}

/// A moment of today, as the window words it.
fn time() -> String {
    "10:26".into()
}

fn outcome<'a>(panel: &'a Panel, key: &str) -> &'a Outcome {
    panel
        .outcomes
        .get(key)
        .or_else(|| {
            panel
                .retained
                .iter()
                .find(|entry| entry.card.key == key)
                .map(|entry| &entry.outcome)
        })
        .unwrap()
}

#[test]
fn offers_steps_for_safe_and_risky_fixes() {
    let check = check();
    let session = Session::default();
    let panel = shown(&session, &check, None, None);
    assert_eq!(
        panel.action("vault/first"),
        Some(&Action::Offered {
            button: "Fix it",
            spoken: "Fix it",
            note: "Reset the fixture state. Nothing of yours is deleted.".into(),
            disabled: false
        })
    );
    // Only a safe fix carries the promise: a risky fix's own steps say what
    // it can lose, and the app adds nothing to them.
    assert_eq!(
        panel.action("vault/second"),
        Some(&Action::Offered {
            button: "Fix it",
            spoken: "Fix it",
            note: "Reset the fixture state.".into(),
            disabled: false
        })
    );
    assert!(panel.view.body.results().unwrap().rows.iter().all(|row| !matches!(row, Row::Card(card) if card.commands.iter().any(|advice| advice.command == "ck doctor --fix"))));
    for (key, label, risk) in [
        ("vault/first", APPLY, None),
        (
            "vault/second",
            HOLD_APPLY,
            Some("vault marks this fix as risky.".to_owned()),
        ),
    ] {
        let panel = shown(&session, &check, None, Some(key));
        assert_eq!(
            panel.action(key),
            Some(&Action::Steps {
                heading: "What the fix does",
                steps: vec!["Reset the fixture state.".into()],
                risky: risk,
                apply: label,
                cancel: "Cancel",
                quiet: "This computer asks you to verify it\u{2019}s you."
            })
        );
    }
}

#[test]
fn risky_apply_names_the_digest_and_only_a_completed_hold_uses_it() {
    use crate::hold::{TICK, Tick};
    let check = check();
    let offer = Session::default().offer(&check, "vault/second").unwrap();
    assert_eq!(offer.operation(), Operation { kind: "doctor.fix", target: "vault/second@sha256:5b1d792b2f0a4097014946ba24bdd8b555bc3a0f64e556dd3ba156b04b76aca4".into(), choice: "risky".into() });
    let now = Instant::now();
    let (mut gate, mut holds) = (Gate::settled(now), Holds::default());
    let number = offer
        .arm("apply", Press::Direct, &mut holds, &mut gate, now)
        .unwrap();
    assert!(matches!(holds.tick(number), Tick::Running));
    holds.let_go();
    assert!(matches!(holds.tick(number), Tick::Gone));
    let number = offer
        .arm("apply", Press::Direct, &mut holds, &mut gate, now)
        .unwrap();
    for _ in 1..HOLD.as_millis() / TICK.as_millis() {
        assert!(matches!(holds.tick(number), Tick::Running));
    }
    let Tick::Finished(end) = holds.tick(number) else {
        panic!("hold did not complete")
    };
    assert!(end.finish(&mut gate, now + HOLD));
    assert!(gate.consume(&offer.operation(), now + HOLD).is_err());
}

#[test]
fn all_sample_prefixes_are_drawable_without_a_second_apply() {
    let check = check();
    let session = Session::default();
    for (recording, code) in [
        (sample!("approved"), 1),
        (sample!("changed-plan"), 0),
        (sample!("declined"), 2),
        (sample!("cancelled"), 2),
        (sample!("all-skipped"), 2),
    ] {
        let mut fix = run(&check, "vault/first");
        for line in recording.lines() {
            feed(&mut fix, line);
            let panel = shown(&session, &check, Some(&fix), Some("vault/first"));
            assert!(panel.actions.values().all(|action| !matches!(
                action,
                Action::Steps { .. }
                    | Action::Offered {
                        disabled: false,
                        ..
                    }
            )));
        }
        fix.exit(Some(code), 0);
        shown(&session, &check, Some(&fix), None);
        for cut in 0..recording.lines().count() {
            let mut fix = run(&check, "vault/first");
            for line in recording.lines().take(cut) {
                feed(&mut fix, line);
            }
            fix.exit(None, 0);
            let panel = shown(&session, &check, Some(&fix), None);
            assert_eq!(
                outcome(&panel, "vault/first"),
                &Outcome::Error(STOPPED.into())
            );
            assert_eq!(panel.action("vault/first"), None);
        }
    }
}

fn approved(with_finding: bool) -> (CheckState, Run) {
    let before = check();
    let mut fix = run(&before, "vault/first");
    for line in sample!("approved").lines() {
        // The program lists the refused finding again. Omit its line only
        // when testing the fallback for a result the new check doesn't list.
        if with_finding || !after_finding(line) {
            feed(&mut fix, line);
        }
    }
    fix.exit(Some(1), 0);
    (before, fix)
}

fn after_finding(line: &str) -> bool {
    line.contains("\"type\":\"finding\"") && line.contains("\"phase\":\"after\"")
}

const APPROVED_DIGEST: &str =
    "sha256:c9cfe748e4e28cfb1fbb89daa55a3f2e8ef8c994c10e439b98931f5038015b14";
const CHANGED_DIGEST: &str =
    "sha256:36c4355135f9d17c826a9ae3f45d602a3d88c38d444ad0a27ff901751543db97";

#[test]
fn approved_retries_an_unlisted_card_or_the_fresh_listed_finding() {
    for listed in [false, true] {
        let (check, fix) = approved(listed);
        let mut session = Session::default();
        session.observe(&check, &fix);
        let panel = shown(&session, &check, None, None);
        let results = panel.view.body.results().unwrap();
        let listed_cards: Vec<_> = results
            .rows
            .iter()
            .filter_map(|row| match row {
                Row::Card(card) => Some(card),
                _ => None,
            })
            .collect();
        assert_eq!(listed_cards.len(), usize::from(listed));
        assert_eq!(panel.retained.len(), if listed { 1 } else { 2 });
        assert_eq!(
            panel.retained[0].card.sentence,
            "vault: The index needs a refresh."
        );
        assert!(matches!(
            panel.action("vault/second"),
            Some(Action::Offered {
                button: FIX_AGAIN,
                spoken: FIX_AGAIN,
                disabled: false,
                ..
            })
        ));
        assert_eq!(
            outcome(&panel, "vault/first")
                .fixed_line(|_| Some(time()))
                .unwrap(),
            "Fixed at 10:26. The module reported the fix was applied."
        );
        assert_eq!(
            outcome(&panel, "vault/second"),
            &Outcome::Error("The module refused the fix.".into())
        );
        assert_eq!(
            panel.view.quiet.as_deref(),
            Some("Example computer · checked at 10:26")
        );
        let target = session
            .offer(&check, "vault/second")
            .unwrap()
            .operation()
            .target;
        if listed {
            assert_eq!(
                listed_cards[0].sentence,
                "vault: The fixture state needs repair."
            );
            assert_eq!(results.count, "1 thing needs attention");
            assert_eq!(target, format!("vault/second@{APPROVED_DIGEST}"));
        } else {
            // A clean check does not erase the refusal.
            assert_eq!(results.count, "Nothing needs attention");
            assert_eq!(
                target,
                "vault/second@sha256:5b1d792b2f0a4097014946ba24bdd8b555bc3a0f64e556dd3ba156b04b76aca4"
            );
        }
        let back = panel.back.unwrap();
        assert_eq!(back.button, BACK_TO_CHAT);
        assert_eq!(
            back.line,
            if listed {
                "Your message to Stella is still in its chat."
            } else {
                "Your message to Stella is still in its chat. It can be sent now."
            }
        );
    }
}

#[test]
fn approved_waits_applies_and_rechecks_with_prior_group_headings() {
    let check = check();
    let session = Session::default();
    let mut fix = run(&check, "vault/first");
    for (at, line) in sample!("approved").lines().enumerate() {
        feed(&mut fix, line);
        let panel = shown(&session, &check, Some(&fix), None);
        match at + 1 {
            2 => assert_eq!(panel.action("vault/first"), Some(&Action::Pending)),
            3 => {
                assert!(fix.can_cancel());
                assert_eq!(
                    panel.action("vault/first"),
                    Some(&Action::Waiting {
                        line: crate::computer_check::waiting_with(
                            "Waiting for you to verify it\u{2019}s you."
                        ),
                        quiet: "If you don’t see the prompt, look for it behind this window.",
                        cancel: Some("Cancel")
                    })
                );
                assert!(matches!(
                    panel.action("vault/second"),
                    Some(Action::Offered {
                        disabled: true,
                        spoken: "Fix it, disabled while a fix is running",
                        ..
                    })
                ));
            }
            5 => assert_eq!(
                panel.action("vault/first"),
                Some(&Action::Applying {
                    line: "Applying the fix…",
                    step: None,
                })
            ),
            9 | 27 => {
                assert_eq!(
                    panel.view.quiet.as_deref(),
                    Some("Example computer · checking…")
                );
                let Body::Checking(groups) = &panel.view.body else {
                    panic!("expected check after")
                };
                assert_eq!(groups[0].title, "Installation");
                assert_eq!(groups[1].title, "Background service");
            }
            _ => {}
        }
    }
}

#[test]
fn a_plan_line_does_not_invalidate_pending_card_controls() {
    let check = check();
    let mut fix = run(&check, "vault/first");
    let mut lines = sample!("approved").lines();
    let mut feed = |line: &str| fix.apply(decode_line(Mode::Fix, line.as_bytes()), 0);
    assert!(
        !feed(lines.next().unwrap()),
        "start leaves the card pending"
    );
    assert!(
        !feed(lines.next().unwrap()),
        "the pending card already had its plan"
    );
    assert!(
        feed(lines.next().unwrap()),
        "the prompt changes the pending card to waiting"
    );
}

#[test]
fn samples_close_the_steps_or_remove_the_offer_with_the_reason() {
    let check = check();
    let session = Session::default();
    for (recording, reason) in [
        (sample!("declined"), "You declined on this computer."),
        (sample!("cancelled"), "You cancelled."),
    ] {
        let mut fix = run(&check, "vault/first");
        for line in recording.lines() {
            feed(&mut fix, line);
        }
        fix.exit(Some(2), 0);
        let panel = shown(&session, &check, Some(&fix), None);
        assert_eq!(
            outcome(&panel, "vault/first"),
            &Outcome::Quiet(format!("Nothing was changed. {reason}"))
        );
    }
    let mut fix = run(&check, "vault/first");
    for line in sample!("all-skipped").lines() {
        feed(&mut fix, line);
    }
    fix.exit(Some(2), 0);
    let panel = shown(&session, &check, Some(&fix), None);
    assert_eq!(
        outcome(&panel, "vault/first"),
        &Outcome::Skipped("The fix plan has changed since it was shown.".into())
    );
    assert_eq!(panel.action("vault/first"), None);
    assert_eq!(
        outcome(&panel, "vault/missing"),
        &Outcome::Skipped("The finding is no longer present.".into())
    );
    assert_eq!(panel.action("vault/missing"), None);
}

#[test]
fn skipped_results_keep_the_finding_sentence_and_the_programs_reason() {
    let check = check();
    for (word, offers_retry) in [
        ("gone", false),
        ("changed", false),
        ("no_fix", false),
        ("risky_needs_force", true),
    ] {
        let mut fix = run(&check, "vault/missing");
        for line in sample!("all-skipped").lines() {
            let line = line.replace("\"gone\"", &format!("\"{word}\""));
            feed(&mut fix, &line);
        }
        fix.exit(Some(2), 0);
        let panel = shown(&Session::default(), &check, Some(&fix), None);
        let kept = panel
            .retained
            .iter()
            .find(|entry| entry.card.key == "vault/missing")
            .unwrap();
        assert_eq!(kept.card.sentence, "vault: The last backup is ready.");
        assert_eq!(kept.card.mark, Mark::Warning);
        assert_eq!(
            kept.outcome,
            Outcome::Skipped("The finding is no longer present.".into())
        );
        assert_eq!(panel.action("vault/missing").is_some(), offers_retry);
    }
}

#[test]
fn remaining_result_and_confirmation_words_match_the_table() {
    let check = check();
    let session = Session::default();
    let first = sample!("approved").lines().nth(5).unwrap();
    for (word, expected) in [
        (
            "failed",
            Outcome::Error("The module reported the fix was applied.".into()),
        ),
        (
            "no_result",
            Outcome::Error("The module reported the fix was applied.".into()),
        ),
        ("changed", Outcome::Quiet(CHANGED.into())),
    ] {
        let mut fix = run(&check, "vault/first");
        for line in sample!("approved").lines().take(5) {
            feed(&mut fix, line);
        }
        feed(
            &mut fix,
            &first.replace("\"fixed\"", &format!("\"{word}\"")),
        );
        feed(
            &mut fix,
            r#"{"schema":"ck.doctor.event/v1","seq":7,"type":"end","exit_code":1}"#,
        );
        fix.exit(Some(1), 0);
        assert_eq!(
            outcome(&shown(&session, &check, Some(&fix), None), "vault/first"),
            &expected
        );
    }
    let mut fix = run(&check, "vault/first");
    for line in sample!("declined").lines() {
        feed(&mut fix, &line.replace("\"declined\"", "\"unavailable\""));
    }
    fix.exit(Some(2), 0);
    assert_eq!(
        outcome(&shown(&session, &check, Some(&fix), None), "vault/first"),
        &Outcome::Quiet(
            "Nothing was changed. This computer couldn’t ask you to verify it’s you.".into()
        )
    );
}

#[test]
fn fix_progress_changes_only_the_running_selected_card_and_keeps_the_newest_step() {
    let check = check();
    let session = Session::default();
    let mut fix = run(&check, "vault/first");
    let mut seq = 0;
    let mut send = |fix: &mut Run, kind, key, sentence, pair| {
        seq += 1;
        let mut event = json!({
            "schema":"ck.doctor.event/v1", "seq":seq, "type":kind, "key":key,
        });
        if kind != "fix_started" {
            event["sentence"] = json!(sentence);
        }
        if kind == "fix_result" {
            event["outcome"] = json!("fixed");
        }
        if pair {
            event["done"] = json!(3);
            event["of"] = json!(5);
        }
        fix.apply(decode_line(Mode::Fix, event.to_string().as_bytes()), 0)
    };
    let applying = |fix: &Run| {
        shown(&session, &check, Some(fix), None)
            .actions
            .remove("vault/first")
    };
    assert!(!send(
        &mut fix,
        "fix_progress",
        "vault/first",
        "Too early",
        true
    ));
    assert_eq!(applying(&fix), Some(Action::Pending));
    assert!(send(&mut fix, "fix_started", "vault/first", "", false));
    assert_eq!(
        applying(&fix),
        Some(Action::Applying {
            line: "Applying the fix…",
            step: None
        })
    );
    assert!(send(
        &mut fix,
        "fix_progress",
        "vault/first",
        "Reading…",
        true
    ));
    assert!(send(&mut fix, "fix_started", "vault/second", "", false));
    assert!(!send(
        &mut fix,
        "fix_progress",
        "vault/second",
        "Not this repair",
        true
    ));
    assert_eq!(
        applying(&fix),
        Some(Action::Applying {
            line: "Applying the fix…",
            step: Some(FixStep {
                sentence: "Reading…".into(),
                count: Some((3, 5))
            }),
        })
    );
    let other = shown(&session, &check, Some(&fix), None);
    assert!(matches!(
        other.action("vault/second"),
        Some(Action::Applying { step: None, .. })
    ));
    assert!(send(
        &mut fix,
        "fix_progress",
        "vault/first",
        "Checking\u{202e}…",
        false
    ));
    assert_eq!(
        applying(&fix),
        Some(Action::Applying {
            line: "Applying the fix…",
            step: Some(FixStep {
                sentence: r"Checking\u{202E}…".into(),
                count: None
            }),
        })
    );
    assert!(send(
        &mut fix,
        "fix_result",
        "vault/first",
        "Finished.",
        false
    ));
    assert!(!send(
        &mut fix,
        "fix_progress",
        "vault/first",
        "Too late",
        false
    ));
    assert_eq!(applying(&fix), None);
    let panel = shown(&session, &check, Some(&fix), None);
    assert_eq!(
        outcome(&panel, "vault/first")
            .fixed_line(|_| None)
            .as_deref(),
        Some("Fixed. Finished.")
    );
}

#[test]
fn fix_result_prefers_visible_part_words_for_fixed_refused_and_failed() {
    let check = check();
    let session = Session::default();
    for kind in ["fixed", "refused", "failed"] {
        for (sent, expected) in [
            (None, "The module's result."),
            (
                Some("Repaired. 2 chats are missing an earlier part here."),
                "Repaired. 2 chats are missing an earlier part here.",
            ),
            (Some("   "), "The module's result."),
            (Some("\u{200b}\u{202e} \u{200d}"), "The module's result."),
            (
                Some("The repair ended.\u{202e}"),
                r"The repair ended.\u{202E}",
            ),
        ] {
            let mut fix = run(&check, "vault/first");
            for line in sample!("approved").lines().take(5) {
                feed(&mut fix, line);
            }
            let mut event = json!({
                "schema":"ck.doctor.event/v1", "seq":6, "type":"fix_result",
                "key":"vault/first", "outcome":kind, "sentence":"The module's result.",
            });
            if let Some(sent) = sent {
                event["part_sentence"] = json!(sent);
            }
            feed(&mut fix, &event.to_string());
            let panel = shown(&session, &check, Some(&fix), None);
            let outcome = outcome(&panel, "vault/first");
            if kind == "fixed" {
                assert_eq!(
                    outcome.fixed_line(|_| Some("14:03".into())),
                    Some(format!("Fixed at 14:03. {expected}"))
                );
            } else {
                assert_eq!(
                    outcome,
                    &Outcome::Error(expected.into()),
                    "{kind}: {sent:?}"
                );
            }
        }
    }
}

#[test]
fn results_survive_two_runs_but_not_a_check_again() {
    let (check, mut first) = approved(true);
    let finding = &mut first
        .state
        .after
        .as_mut()
        .unwrap()
        .groups
        .last_mut()
        .unwrap()
        .findings[0];
    // Use the recorded plan for a third key so the next run can fix it
    // without replacing either result of the first run.
    finding.key = "vault/missing".into();
    finding.id = Some("missing".into());
    let mut session = Session::default();
    session.observe(&check, &first);
    let mut second = Run::new(
        session.offer(&check, "vault/missing").unwrap(),
        check.start.as_ref().unwrap().groups.clone(),
    );
    for line in sample!("changed-plan")
        .lines()
        // The program lists the stale plan again in this recording. This run
        // doesn't try that plan, so omit its skip and its after-finding.
        .filter(|line| !line.contains("fix_skipped") && !after_finding(line))
    {
        // The second run fixes a third key rather than the original plan's key.
        feed(&mut second, &line.replace("vault/second", "vault/missing"));
    }
    second.exit(Some(0), 0);
    session.observe(&check, &second);
    let panel = shown(&session, &check, None, None);
    let keys: Vec<_> = panel
        .retained
        .iter()
        .map(|item| item.card.key.as_str())
        .collect();
    assert_eq!(keys, ["vault/first", "vault/second", "vault/missing"]);
    assert_eq!(
        panel.view.body.results().unwrap().count,
        "Nothing needs attention"
    );
    assert!(
        shown(&Session::default(), &check, None, None)
            .retained
            .is_empty()
    );
}

const QUESTION: &str =
    include_str!("../../../../../../fixtures/ck-doctor-stream-v1/agent/question.stdout.jsonl");

fn nested_result(talk: &mut super::super::talk::Talk, line: &str) -> Option<FixRow> {
    let line = decode_line(Mode::Agent, line.as_bytes()).unwrap();
    match talk.apply(Ok(line)) {
        Some(NestedFixUpdate::Result(row)) => Some(row),
        _ => None,
    }
}

fn apply_nested(
    talk: &mut super::super::talk::Talk,
    session: &mut Session,
    check: &CheckState,
    line: Line,
) {
    match talk.apply(line) {
        Some(NestedFixUpdate::Result(row)) => {
            assert!(session.observe_nested_result(check, &row, 42, || panic!("known finding")));
        }
        Some(NestedFixUpdate::CheckAfter(groups)) => {
            session.observe_nested_check(check, groups, 43);
        }
        None => {}
    }
}

#[test]
fn doctor_nested_result_is_kept_without_changing_the_check() {
    let check = check();
    let mut session = Session::default();
    let mut talk = super::super::talk::Talk::default();
    let count = shown(&session, &check, None, None)
        .view
        .body
        .results()
        .unwrap()
        .count
        .clone();
    // Older versions of ck sent no check after the fix. Match the fix's key
    // to a finding in the initial check, without changing the tagged sample.
    for line in QUESTION.lines().filter(|line| !after_line(line)) {
        apply_nested(
            &mut talk,
            &mut session,
            &check,
            decode_line(
                Mode::Agent,
                line.replace("vault/fixture", "vault/first").as_bytes(),
            ),
        );
    }
    let panel = shown(&session, &check, None, None);
    assert_eq!(panel.view.body.results().unwrap().count, count);
    assert!(
        panel.retained.is_empty(),
        "the result belongs on its finding's card"
    );
    assert_eq!(panel.outcomes.len(), 1, "the nested result was not kept");
    assert_eq!(
        outcome(&panel, "vault/first"),
        &Outcome::Fixed {
            at: 42,
            sentence: "Fixed.".into(),
            part_sentence: None,
        }
    );
}

fn after_line(line: &str) -> bool {
    line.contains(r#""phase":"after""#)
}

fn repair_ended(line: &str) -> bool {
    line.contains(r#""type":"command_end""#) && line.contains(r#""id":"repair-1""#)
}

fn check_before_question() -> CheckState {
    let mut check = check();
    // Give the initial check a finding for the key fixed in the recording.
    for finding in check
        .groups
        .groups
        .iter_mut()
        .flat_map(|group| &mut group.findings)
    {
        if finding.key == "vault/first" {
            finding.key = "vault/fixture".into();
        }
    }
    check
}

#[test]
fn doctor_nested_check_applies_whole_at_command_end() {
    let check = check_before_question();
    let mut talk = super::super::talk::Talk::default();
    let mut session = Session::default();
    let mut lines = QUESTION.lines().peekable();
    while lines.peek().is_some_and(|line| !repair_ended(line)) {
        let line = decode_line(Mode::Agent, lines.next().unwrap().as_bytes()).unwrap();
        apply_nested(&mut talk, &mut session, &check, Ok(line));
        assert_eq!(
            shown(&session, &check, None, None)
                .view
                .body
                .results()
                .unwrap()
                .count,
            "3 things need attention",
            "the check changed before its command ended"
        );
    }
    let end = decode_line(Mode::Agent, lines.next().unwrap().as_bytes()).unwrap();
    apply_nested(&mut talk, &mut session, &check, Ok(end));
    let panel = shown(&session, &check, None, None);
    let results = panel.view.body.results().unwrap();
    assert_eq!(
        results.count, "1 thing needs attention",
        "the count must follow the completed check after the fix"
    );
    assert!(matches!(&results.rows[0], Row::Card(card) if card.key == "vault/index.stale"));
    assert!(results.rows.iter().any(|row| matches!(row, Row::Fold(fold) if fold.lines == ["CortexKit service running", "1 module running", "0 notes"])));
    assert_eq!(panel.retained.len(), 1);
    assert!(matches!(
        outcome(&panel, "vault/fixture"),
        Outcome::Fixed { at: 42, .. }
    ));
}

#[test]
fn doctor_nested_check_ignores_interleaved_text_and_other_commands() {
    use serde_json::{Value, json};

    let check = check_before_question();
    let replay = |interleaved| {
        let mut talk = super::super::talk::Talk::default();
        let mut session = Session::default();
        let mut lines = QUESTION
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap());
        let mut events: Vec<_> = lines.by_ref().take(14).collect();
        if interleaved {
            events.extend([
                json!({"type":"reply_delta", "answer_id":1, "text":"Checking again."}),
                json!({"type":"command_start", "answer_id":1, "id":"other", "command":"ck status", "is_fix":false}),
                lines.next().unwrap(),
                json!({"type":"command_end", "id":"other", "exit_code":0}),
            ]);
        }
        events.extend(lines);
        for (index, mut event) in events.into_iter().enumerate() {
            event["schema"] = json!("ck.doctor.event/v1");
            event["seq"] = json!(index + 1);
            let line = decode_line(Mode::Agent, &serde_json::to_vec(&event).unwrap()).unwrap();
            apply_nested(&mut talk, &mut session, &check, Ok(line));
            if event["type"] == "command_end" && event["id"] == "other" {
                assert!(
                    session.after.is_none(),
                    "a different command published the check"
                );
            }
        }
        shown(&session, &check, None, None)
    };
    let interleaved = replay(true);
    let plain = replay(false);
    assert_eq!(interleaved.view, plain.view);
    assert_eq!(interleaved.retained, plain.retained);
    assert_eq!(interleaved.outcomes, plain.outcomes);
    assert_eq!(interleaved.actions, plain.actions);
    assert_eq!(interleaved.back, plain.back);
}

#[test]
fn doctor_nested_check_drops_partial_on_talk_end_and_rejects_missing_phase() {
    let check = check_before_question();
    for partial in [false, true] {
        let mut talk = super::super::talk::Talk::default();
        let mut session = Session::default();
        for line in QUESTION.lines().take_while(|line| !after_line(line)) {
            apply_nested(
                &mut talk,
                &mut session,
                &check,
                decode_line(Mode::Agent, line.as_bytes()),
            );
        }
        let bad = decode_line(Mode::Agent, br#"{"schema":"ck.doctor.event/v1","seq":14,"type":"summary","command_id":"repair-1","group":"daemon","sentence":"Wrong summary"}"#);
        assert!(bad.is_err(), "a command's group line must say phase: after");
        apply_nested(&mut talk, &mut session, &check, bad);

        if partial {
            let start = decode_line(Mode::Agent, br#"{"schema":"ck.doctor.event/v1","seq":15,"type":"group_start","command_id":"repair-1","group":"daemon","phase":"after"}"#).unwrap();
            apply_nested(&mut talk, &mut session, &check, Ok(start));
        }
        let end: &[u8] = if partial {
            br#"{"schema":"ck.doctor.event/v1","seq":16,"type":"end","exit_code":0}"#
        } else {
            br#"{"schema":"ck.doctor.event/v1","seq":15,"type":"command_end","id":"repair-1","exit_code":0}"#
        };
        apply_nested(
            &mut talk,
            &mut session,
            &check,
            decode_line(Mode::Agent, end),
        );
        let panel = shown(&session, &check, None, None);
        assert_eq!(
            panel.view.body.results().unwrap().count,
            "3 things need attention",
            "an unfinished check must not replace the previous check"
        );
        assert!(matches!(
            outcome(&panel, "vault/fixture"),
            Outcome::Fixed { at: 42, .. }
        ));
    }
}

#[test]
fn doctor_nested_fix_disables_offers_from_command_start_to_end() {
    let check = check();
    let mut session = Session::default();
    let mut talk = super::super::talk::Talk::default();
    let end = QUESTION.lines().position(repair_ended).unwrap() + 1;
    for (index, line) in QUESTION.lines().enumerate() {
        nested_result(&mut talk, line);
        session.set_nested_fix_running(talk.nested_fix_running());
        let active = (8..end).contains(&(index + 1));
        let panel = shown(&session, &check, None, Some("vault/first"));
        assert_eq!(
            session.running(None),
            active,
            "busy at recording line {}",
            index + 1
        );
        if active {
            assert!(
                matches!(
                    panel.action("vault/first"),
                    Some(Action::Offered { disabled: true, .. })
                ),
                "an open Apply must be disabled during the nested fix"
            );
            assert!(
                matches!(
                    panel.action("vault/second"),
                    Some(Action::Offered { disabled: true, .. })
                ),
                "other offers must be disabled during the nested fix"
            );
        } else {
            assert!(matches!(
                panel.action("vault/first"),
                Some(Action::Steps { .. })
            ));
            assert!(matches!(
                panel.action("vault/second"),
                Some(Action::Offered {
                    disabled: false,
                    ..
                })
            ));
        }
    }
}

#[test]
fn doctor_nested_result_without_a_finding_draws_nothing_and_warns_once() {
    let check = check();
    let mut session = Session::default();
    let mut talk = super::super::talk::Talk::default();
    let result = QUESTION
        .lines()
        .find_map(|line| nested_result(&mut talk, line))
        .unwrap();
    let mut warnings = 0;
    for _ in 0..2 {
        assert!(!session.observe_nested_result(&check, &result, 42, || warnings += 1));
    }
    assert_eq!(warnings, 1);
    let panel = shown(&session, &check, None, None);
    assert!(panel.outcomes.is_empty() && panel.retained.is_empty());
}

#[test]
fn doctor_nested_result_survives_drawing_and_ending_the_older_direct_fix() {
    let check = check();
    let mut session = Session::default();
    let mut direct = run(&check, "vault/second");
    let mut approved = sample!("approved").lines();
    for line in approved.by_ref().take(8) {
        feed(&mut direct, line);
        session.commit(&check, &mut direct);
    }
    assert!(matches!(
        outcome(
            &shown(&session, &check, Some(&direct), None),
            "vault/second"
        ),
        Outcome::Error(_)
    ));
    let mut talk = super::super::talk::Talk::default();
    for line in QUESTION.lines() {
        if let Some(result) =
            nested_result(&mut talk, &line.replace("vault/fixture", "vault/second"))
        {
            session.observe_nested_result(&check, &result, 42, || panic!("known finding"));
        }
    }
    let verify = |session: &Session, direct: &Run| {
        assert!(
            matches!(
                outcome(&shown(session, &check, Some(direct), None), "vault/second"),
                Outcome::Fixed { at: 42, .. }
            ),
            "the older direct result replaced the nested fix"
        );
    };
    verify(&session, &direct);
    // The program lists vault/second again. Remove that finding so this
    // can isolate the ordering of results from the card's recheck rules.
    for line in approved.filter(|line| !after_finding(line)) {
        feed(&mut direct, line);
        session.commit(&check, &mut direct);
    }
    direct.exit(Some(1), 43);
    session.commit(&check, &mut direct);
    verify(&session, &direct);
}

#[derive(Clone, Copy)]
enum Listing {
    Unlisted,
    SamePlan,
    FreshPlan,
    NoPlan,
}

fn replay_recheck(
    recording: &str,
    code: i32,
    key: &str,
    listing: Listing,
    replace: Option<(&str, &str)>,
) -> (CheckState, Session) {
    let check = check();
    let prior = find(&check.groups, key).unwrap();
    let mut fix = run(&check, key);
    let mut session = Session::default();
    for line in recording.lines() {
        if after_finding(line) {
            // The real check lists its outstanding finding. Leave it out to
            // exercise the kept card for a key the new check doesn't list.
            if matches!(listing, Listing::Unlisted) {
                continue;
            }
            let mut event: serde_json::Value = serde_json::from_str(line).unwrap();
            let finding = &mut event["finding"];
            if matches!(listing, Listing::FreshPlan) && finding["key"] == key {
                feed(&mut fix, line);
                session.commit(&check, &mut fix);
                continue;
            }
            if finding["key"] != key {
                finding["key"] = key.into();
                finding["id"] = prior.id.clone().unwrap().into();
            }
            match listing {
                Listing::SamePlan => {
                    let plan = prior.selectable_fix().unwrap();
                    finding["fix"]["digest"] = plan.digest.clone().into();
                    finding["fix"]["class"] = if plan.class == FixClass::Risky {
                        "risky"
                    } else {
                        "safe"
                    }
                    .into();
                }
                Listing::NoPlan => finding["fix"] = serde_json::Value::Null,
                _ => {}
            }
            feed(&mut fix, &event.to_string());
        } else if let Some((field, value)) = replace
            && (line.contains("\"type\":\"fix_result\"")
                || line.contains("\"type\":\"fix_skipped\""))
        {
            let mut event: serde_json::Value = serde_json::from_str(line).unwrap();
            if event["key"] == key {
                event[field] = value.into();
            }
            feed(&mut fix, &event.to_string());
        } else {
            feed(&mut fix, line);
        }
        session.commit(&check, &mut fix);
    }
    fix.exit(Some(code), 0);
    session.commit(&check, &mut fix);
    (check, session)
}

fn assert_recheck(
    (check, session): (CheckState, Session),
    key: &str,
    listed: bool,
    expected: Outcome,
    offered: Option<(&str, &str)>,
) {
    let panel = shown(&session, &check, None, None);
    assert_eq!(
        panel.outcomes.contains_key(key),
        listed,
        "listed card for {key}"
    );
    assert_eq!(outcome(&panel, key), &expected, "drawn result for {key}");
    let button = match panel.action(key) {
        Some(Action::Offered {
            button,
            spoken,
            disabled: false,
            ..
        }) => {
            assert_eq!(button, spoken);
            Some(*button)
        }
        Some(action) => panic!("unexpected action {action:?}"),
        None => None,
    };
    assert_eq!(
        button,
        offered.map(|(button, _)| button),
        "offer for {key} after the check"
    );
    assert_eq!(
        session
            .offer(&check, key)
            .map(|offer| offer.operation().target),
        offered.map(|(_, digest)| format!("{key}@{digest}")),
        "operation offered for {key} after the check"
    );
}

#[test]
fn rechecked_fixed_finding_shows_quiet_result_and_the_newest_plan() {
    let key = "vault/first";
    assert_recheck(
        replay_recheck(sample!("approved"), 1, key, Listing::FreshPlan, None),
        key,
        true,
        Outcome::Quiet("The fix ran, but the check after it still finds this.".into()),
        Some((FIX_AGAIN, APPROVED_DIGEST)),
    );
    assert_recheck(
        replay_recheck(sample!("approved"), 1, key, Listing::Unlisted, None),
        key,
        false,
        Outcome::Fixed {
            at: 0,
            sentence: "The module reported the fix was applied.".into(),
            part_sentence: None,
        },
        None,
    );
}

#[test]
fn fix_result_keeps_the_part_words_and_retry_if_the_finding_remains() {
    let key = "vault/first";
    let loss = "Repaired. 2 chats are missing an earlier part here.";
    assert_recheck(
        replay_recheck(
            sample!("approved"),
            1,
            key,
            Listing::FreshPlan,
            Some(("part_sentence", loss)),
        ),
        key,
        true,
        Outcome::Quiet(format!(
            "The fix ran, but the check after it still finds this. {loss}"
        )),
        Some((FIX_AGAIN, APPROVED_DIGEST)),
    );
}

#[test]
fn rechecked_refused_failed_or_missing_result_keeps_its_error_and_retry() {
    let key = "vault/second";
    let check = check();
    let old = &find(&check.groups, key)
        .unwrap()
        .selectable_fix()
        .unwrap()
        .digest;
    for word in ["refused", "failed", "no_result"] {
        for (listing, listed, digest) in [
            (Listing::FreshPlan, true, APPROVED_DIGEST),
            (Listing::Unlisted, false, old),
        ] {
            assert_recheck(
                replay_recheck(
                    sample!("approved"),
                    1,
                    key,
                    listing,
                    Some(("outcome", word)),
                ),
                key,
                listed,
                Outcome::Error("The module refused the fix.".into()),
                Some((FIX_AGAIN, digest)),
            );
        }
    }
}

#[test]
fn rechecked_changed_result_offers_fix_again_only_for_a_different_plan() {
    let key = "vault/second";
    for (listing, listed, offer) in [
        (Listing::FreshPlan, true, Some((FIX_AGAIN, APPROVED_DIGEST))),
        (Listing::SamePlan, true, None),
        (Listing::Unlisted, false, None),
    ] {
        assert_recheck(
            replay_recheck(
                sample!("approved"),
                1,
                key,
                listing,
                Some(("outcome", "changed")),
            ),
            key,
            listed,
            Outcome::Quiet("The problem changed before the fix ran. Nothing was applied.".into()),
            offer,
        );
    }
}

#[test]
fn rechecked_skipped_changed_plan_offers_the_new_plan_as_fix_it() {
    let key = "vault/first";
    for (listing, listed, offer) in [
        (Listing::FreshPlan, true, Some((FIX_IT, CHANGED_DIGEST))),
        (Listing::SamePlan, true, None),
        (Listing::Unlisted, false, None),
    ] {
        assert_recheck(
            replay_recheck(sample!("changed-plan"), 0, key, listing, None),
            key,
            listed,
            Outcome::Skipped("The fix plan has changed since it was shown.".into()),
            offer,
        );
    }
}

#[test]
fn rechecked_gone_or_no_fix_skip_offers_fix_it_only_when_there_is_a_plan() {
    let key = "vault/first";
    for reason in ["gone", "no_fix"] {
        for (listing, listed, offer) in [
            (Listing::FreshPlan, true, Some((FIX_IT, CHANGED_DIGEST))),
            (Listing::NoPlan, true, None),
            (Listing::Unlisted, false, None),
        ] {
            assert_recheck(
                replay_recheck(
                    sample!("changed-plan"),
                    0,
                    key,
                    listing,
                    Some(("reason", reason)),
                ),
                key,
                listed,
                Outcome::Skipped("The fix plan has changed since it was shown.".into()),
                offer,
            );
        }
    }
}

#[test]
fn rechecked_risky_skip_keeps_the_existing_retry_rule() {
    let key = "vault/first";
    let check = check();
    let old = &find(&check.groups, key)
        .unwrap()
        .selectable_fix()
        .unwrap()
        .digest;
    for (listing, listed, digest) in [
        (Listing::FreshPlan, true, CHANGED_DIGEST),
        (Listing::Unlisted, false, old),
    ] {
        assert_recheck(
            replay_recheck(
                sample!("changed-plan"),
                0,
                key,
                listing,
                Some(("reason", "risky_needs_force")),
            ),
            key,
            listed,
            Outcome::Skipped("The fix plan has changed since it was shown.".into()),
            Some((FIX_IT, digest)),
        );
    }
}

#[test]
fn nested_result_newer_than_a_direct_recheck_still_draws_green() {
    let (check, direct) = approved(true);
    let mut session = Session::default();
    session.observe(&check, &direct);
    let key = "vault/second";
    let mut talk = super::super::talk::Talk::default();
    for line in QUESTION.lines() {
        if let Some(result) = nested_result(&mut talk, &line.replace("vault/fixture", key)) {
            assert!(session.observe_nested_result(&check, &result, 42, || panic!("known finding")));
        }
    }
    let panel = shown(&session, &check, None, None);
    assert_eq!(
        panel.view.body.results().unwrap().count,
        "1 thing needs attention"
    );
    assert_eq!(
        panel.outcomes.get(key),
        Some(&Outcome::Fixed {
            at: 42,
            sentence: "Fixed.".into(),
            part_sentence: None,
        })
    );
    assert_eq!(panel.action(key), None);
}
