use super::*;
use crate::stack::machine::{
    State, Status,
    stream::{Reader, Way},
};

#[test]
fn machine_recorded_statuses_each_lead_to_their_own_page_or_workspace() {
    let rows = [
        (
            fixture!("ck-machine-v1/status-copied.json"),
            Some("CortexKit was copied here"),
        ),
        (
            fixture!("ck-machine-v1/status-copied-closed.json"),
            Some("CortexKit was copied here"),
        ),
        (
            fixture!("ck-machine-v1/status-replaced.json"),
            Some("This computer was replaced"),
        ),
        (
            fixture!("ck-machine-v1/status-replaced-closed.json"),
            Some("This computer was replaced"),
        ),
        (
            fixture!("ck-machine-v1/status-needs-sign-in.json"),
            Some("Sign in to finish switching computers"),
        ),
        (fixture!("ck-machine-v1/status-counts.json"), None),
    ];
    for (recording, title) in rows {
        let status = Status::read(recording.as_bytes()).unwrap();
        assert_eq!(super::super::page(&status, false).map(|p| p.title), title);
        assert_eq!(status.allows_workspace(), title.is_none());
        assert_eq!(status.choice().is_some(), status.state() == State::Copied);
    }
}

#[test]
fn machine_recorded_streams_follow_their_outcomes_without_offering_use_again() {
    for (recording, finish, question, update_notice) in [
        (
            fixture!("ck-machine-v1/recovery-key.jsonl"),
            Outcome::Counts,
            true,
            false,
        ),
        (
            fixture!("ck-machine-v1/no-key.jsonl"),
            Outcome::TakenBack,
            true,
            false,
        ),
        (
            fixture!("ck-machine-v1/not-verified.jsonl"),
            Outcome::Refused,
            false,
            false,
        ),
        (
            fixture!("ck-machine-v1/out-of-date.jsonl"),
            Outcome::Refused,
            false,
            false,
        ),
        (
            fixture!("ck-machine-v1/store-locked.jsonl"),
            Outcome::Waits,
            false,
            false,
        ),
        (
            fixture!("ck-machine-v1/cannot-tell.jsonl"),
            Outcome::Waits,
            false,
            false,
        ),
        (
            fixture!("ck-machine-v1/use-again.jsonl"),
            Outcome::SignIn,
            false,
            false,
        ),
        (
            fixture!("ck-machine-v1/use-again-resumed.jsonl"),
            Outcome::SignIn,
            false,
            false,
        ),
    ] {
        let mut reader = Reader::default();
        let mut run = Run::default();
        let mut asked = false;
        for line in recording.lines() {
            if let Some(event) = reader.read(line.as_bytes()) {
                run.event(event, Instant::now());
                if let Some(prompt) = &run.question {
                    assert!(prompt.ways.contains(&Way::RecoveryKey));
                    asked = true;
                    run.answered(finish == Outcome::TakenBack);
                }
            }
        }
        assert!(reader.ended());
        assert!(run.ended == Some(finish));
        assert_eq!(asked, question);
        assert!(!run.keep_fields);
        assert_eq!(
            run.finish().is_some_and(|notice| notice.update),
            update_notice
        );
    }
}

#[test]
fn machine_wrong_recovery_words_stay_for_correction_until_the_keys_open() {
    let mut run = Run::default();
    let mut reader = Reader::default();
    for (index, line) in fixture!("ck-machine-v1/recovery-key.jsonl")
        .lines()
        .enumerate()
    {
        let Some(event) = reader.read(line.as_bytes()) else {
            continue;
        };
        run.event(event, Instant::now());
        match index {
            2 => {
                assert!(run.question.is_some());
                assert_eq!(run.question_revision, 1);
                run.answered(false);
            }
            3 => assert!(run.keep_fields && run.question.is_none()),
            4 => {
                assert!(run.keep_fields && run.field_generation == 0);
                assert_eq!(run.question_revision, 2);
                assert!(
                    run.question.as_ref().and_then(|q| q.again) == Some(Again::WrongRecoveryKey)
                );
                run.answered(false);
            }
            6 => assert!(!run.keep_fields && run.field_generation == 1),
            _ => {}
        }
    }
}

#[test]
fn machine_phase_text_changes_only_after_the_phase_stands_for_400_ms() {
    let mut run = Run::default();
    let now = Instant::now();
    let phase = |phase: &str, text: &str| Event::Phase {
        phase: phase.into(),
        text: text.into(),
    };
    run.event(phase("verifying", "Original words"), now);
    assert!(!run.settle(now + Duration::from_millis(399)));
    run.event(
        phase("future", "A new step"),
        now + Duration::from_millis(399),
    );
    assert!(!run.settle(now + Duration::from_millis(400)));
    assert!(run.settle(now + Duration::from_millis(799)));
    assert_eq!(run.phase.as_deref(), Some("A new step"));
    assert!(!run.settle(now + Duration::from_secs(2)));
}

#[test]
fn machine_vault_update_and_terminal_notices_never_keep_an_open_prompt() {
    for (code, update, use_terminal) in [
        ("machine_vault_too_old", true, false),
        ("machine_vault_not_opened", false, true),
    ] {
        let mut run = Run::default();
        let at = Instant::now();
        run.event(
            Event::Error {
                code: code.into(),
                sentence: "The saved keys are closed.".into(),
                next: None,
            },
            at,
        );
        run.event(
            Event::Ended {
                outcome: Outcome::Waits,
                text: None,
            },
            at,
        );
        let notice = run.finish().unwrap();
        assert_eq!((notice.update, notice.use_terminal), (update, use_terminal));
        assert!(notice.sentence.starts_with("The saved keys are closed."));
    }
}
