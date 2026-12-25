//! Tests of `crate::setup::later_members` that need a page: its words, rows or controls.

use crate::panes::setup::safety::explained;
use crate::panes::setup::safety::marks;
use crate::setup::members::Now;
use crate::setup::members::Point;
use crate::setup::*;
use serde_json::Value;
use serde_json::json;

pub(crate) const CHOOSE_REFUSED: &str = fixture!("ck-setup-stream-v1/choose-refused.jsonl");

pub(crate) const CHOOSE_NEEDS_MISSING: &str =
    fixture!("ck-setup-stream-v1/choose-needs-missing.jsonl");

const SAMPLES: [(&str, &str); 28] = [
    ("bad-args", fixture!("ck-setup-stream-v1/bad-args.jsonl")),
    (
        "bad-command",
        fixture!("ck-setup-stream-v1/bad-command.jsonl"),
    ),
    (
        "choose-add",
        fixture!("ck-setup-stream-v1/choose-add.jsonl"),
    ),
    (
        "choose-bad-answer",
        fixture!("ck-setup-stream-v1/choose-bad-answer.jsonl"),
    ),
    (
        "choose-leave-choice-null",
        fixture!("ck-setup-stream-v1/choose-leave-choice-null.jsonl"),
    ),
    (
        "choose-leave",
        fixture!("ck-setup-stream-v1/choose-leave.jsonl"),
    ),
    (
        "choose-mixed",
        fixture!("ck-setup-stream-v1/choose-mixed.jsonl"),
    ),
    ("choose-needs-missing", CHOOSE_NEEDS_MISSING),
    (
        "choose-needs-repair",
        fixture!("ck-setup-stream-v1/choose-needs-repair.jsonl"),
    ),
    (
        "choose-not-installed",
        fixture!("ck-setup-stream-v1/choose-not-installed.jsonl"),
    ),
    ("choose-refused", CHOOSE_REFUSED),
    (
        "choose-remove-all",
        fixture!("ck-setup-stream-v1/choose-remove-all.jsonl"),
    ),
    (
        "choose-remove",
        fixture!("ck-setup-stream-v1/choose-remove.jsonl"),
    ),
    (
        "choose-stop-during-add",
        fixture!("ck-setup-stream-v1/choose-stop-during-add.jsonl"),
    ),
    (
        "choose-stop-during-remove",
        fixture!("ck-setup-stream-v1/choose-stop-during-remove.jsonl"),
    ),
    (
        "choose-unchanged",
        fixture!("ck-setup-stream-v1/choose-unchanged.jsonl"),
    ),
    (
        "could-not-continue",
        fixture!("ck-setup-stream-v1/could-not-continue.jsonl"),
    ),
    ("declined", fixture!("ck-setup-stream-v1/declined.jsonl")),
    ("dry-run", fixture!("ck-setup-stream-v1/dry-run.jsonl")),
    (
        "failed-part",
        fixture!("ck-setup-stream-v1/failed-part.jsonl"),
    ),
    (
        "first-install-app",
        fixture!("ck-setup-stream-v1/first-install-app.jsonl"),
    ),
    (
        "full-install",
        fixture!("ck-setup-stream-v1/full-install.jsonl"),
    ),
    (
        "leave-question",
        fixture!("ck-setup-stream-v1/leave-question.jsonl"),
    ),
    (
        "plan-changed",
        fixture!("ck-setup-stream-v1/plan-changed.jsonl"),
    ),
    (
        "recovery-words",
        fixture!("ck-setup-stream-v1/recovery-words.jsonl"),
    ),
    (
        "search-unavailable",
        fixture!("ck-setup-stream-v1/search-unavailable.jsonl"),
    ),
    ("stopped", fixture!("ck-setup-stream-v1/stopped.jsonl")),
    (
        "stopped-recovery",
        fixture!("ck-setup-stream-v1/stopped-recovery.jsonl"),
    ),
];

fn sample(name: &str) -> &'static str {
    SAMPLES.iter().find(|(n, _)| *n == name).unwrap().1
}

/// A made-up safety question with one level, `Balanced`, that has `members`
/// over its label and tone.
fn level(members: Value) -> Question {
    let mut choice = json!({"label": "Balanced", "tone": null});
    choice
        .as_object_mut()
        .unwrap()
        .extend(members.as_object().unwrap().clone());
    let line = json!({
        "schema": SCHEMA,
        "seq": 1,
        "type": "question",
        "id": 4,
        "kind": "safety_level",
        "title": "Safety level",
        "body": [],
        "choices": [choice],
        "selected": 0,
        "leave": "Keep current settings",
    });
    match decode_line(line.to_string().as_bytes()).unwrap().event {
        Event::Question(question) => question,
        event => panic!("{members} read as {event:?}"),
    }
}

#[test]
fn a_safety_level_reads_its_sentences_marks_points_and_settings() {
    let question = level(json!({
        "detail": ["Fonsos work on their own.", "They ask before anything leaves."],
        "recommended": true,
        "now": "closest",
        "points": [{"name": "Voice and Media", "lines": ["Asks before it records."]}],
        "every_setting": ["media.record = \"prompt\""],
    }));
    let choice = &question.choices[0];
    assert_eq!(choice.detail.len(), 2);
    assert!(choice.recommended);
    assert_eq!(choice.now, Some(Now::Closest));
    assert_eq!(
        choice.points,
        [Point {
            name: "Voice and Media".into(),
            lines: vec!["Asks before it records.".into()],
        }]
    );
    assert_eq!(choice.every_setting, ["media.record = \"prompt\""]);
    assert!(explained(&question));
    assert_eq!(
        marks(choice).as_deref(),
        Some("Recommended · Closest to yours")
    );
}

#[test]
fn the_marks_say_each_word_alone_and_nothing_for_an_unmarked_level() {
    for (members, words) in [
        (json!({}), None),
        (json!({"recommended": false, "now": null}), None),
        (json!({"recommended": true}), Some("Recommended")),
        (json!({"now": "current"}), Some("Your level")),
        (json!({"now": "closest"}), Some("Closest to yours")),
        (
            json!({"recommended": true, "now": "current"}),
            Some("Recommended · Your level"),
        ),
        // A word from a newer `ck`.
        (json!({"now": "near"}), None),
    ] {
        let question = level(members.clone());
        assert_eq!(marks(&question.choices[0]).as_deref(), words, "{members}");
    }
}

#[test]
fn a_safety_question_without_the_new_members_stays_a_plain_question() {
    let question = level(json!({"detail": ["A sentence."]}));
    assert_eq!(question.choices[0].detail, ["A sentence."]);
    assert!(!explained(&question));
    // A `ck` before the marks and points member sends none of them on its safety
    // question (recorded at v1.1); the current `ck` sends them.
    let recorded_old = fixture!("ck-setup-stream-v1.1/full-install.jsonl");
    let safety_question = |recorded: &str| {
        recorded
            .lines()
            .find_map(|line| match decode_line(line.as_bytes()).ok()?.event {
                Event::Question(q) if q.kind == QuestionKind::SafetyLevel => Some(q),
                _ => None,
            })
            .expect("the stream has a safety question")
    };
    let old_question = safety_question(recorded_old);
    assert!(!explained(&old_question));
    assert_eq!(old_question.choices.len(), 4);
    assert!(explained(&safety_question(sample("full-install"))));
}
