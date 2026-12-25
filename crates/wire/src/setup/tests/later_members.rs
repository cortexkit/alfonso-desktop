//! The safety question's members that came after the recorded streams. Every
//! line here is made up for the test, not recorded from `ck`.

use serde_json::{Value, json};

use super::super::members::Point;
use super::*;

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
fn a_member_the_app_cant_read_costs_only_itself() {
    let whole = json!({
        "detail": ["A sentence."],
        "recommended": true,
        "now": "current",
        "points": [{"name": "Vault", "lines": ["Asks first."]}],
        "every_setting": ["a = 1"],
    });
    let read = level(whole.clone()).choices.remove(0);
    for (member, wrong) in [
        ("detail", json!("A sentence.")),
        ("recommended", json!("yes")),
        ("now", json!(3)),
        ("points", json!({"name": "Vault"})),
        ("every_setting", json!(true)),
    ] {
        let mut members = whole.clone();
        members[member] = wrong;
        let mut expected = read.clone();
        match member {
            "detail" => expected.detail.clear(),
            "recommended" => expected.recommended = false,
            "now" => expected.now = None,
            "points" => expected.points.clear(),
            _ => expected.every_setting.clear(),
        }
        assert_eq!(level(members).choices, [expected], "{member}");
    }
    // Inside a list, only the entry that can't be read goes.
    let question = level(json!({
        "points": [
            {"name": "Vault"},
            {"name": " ", "lines": ["Nobody's line."]},
            "Media",
            {"name": "Media", "lines": ["Asks first.", 4, ""]},
        ],
        "every_setting": ["a = 1", null, "b = 2"],
    }));
    let choice = &question.choices[0];
    assert_eq!(
        choice.points,
        [Point {
            name: "Media".into(),
            lines: vec!["Asks first.".into()],
        }]
    );
    assert_eq!(choice.every_setting, ["a = 1", "b = 2"]);
}
