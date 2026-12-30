use serde_json::{Value, json};

use super::*;
use crate::panes::settings::file_change::{Act, Read, ReviewView, Waiting};
use crate::wire::settings::decode_plan;

fn sample(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/config-plan-programs-v1-pretag")
        .join(format!("{name}.json"));
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn open(reply: &Value) -> Waiting {
    let mut waiting = Waiting::default();
    waiting.recheck();
    let serial = waiting.begin_read().unwrap();
    waiting.read_answered(
        serial,
        Read::Plan(Box::new(decode_plan(reply.to_string().as_bytes()).unwrap())),
    );
    waiting.open_review();
    waiting
}

fn view(waiting: &Waiting) -> ReviewView {
    waiting
        .review(&Default::default(), &Default::default(), &|_| None)
        .unwrap()
}

#[test]
fn program_file_review_draws_and_authorizes_one_mixed_plan() {
    let mut reply = sample("added");
    let ordinary: Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/config-settings-v1/settings-card-open.json"
    ))
    .unwrap();
    // Combine a recorded program addition and a recorded ordinary file
    // change. Each still needs its own rows, but they share one decision.
    reply["view"]["settings_file_change"] =
        ordinary["plan_get_view"]["settings_file_change"].clone();
    reply["view"]["plan"]["changeset"]["fields"] =
        ordinary["plan_get_view"]["plan"]["changeset"]["fields"].clone();
    let mut waiting = open(&reply);
    let initial = view(&waiting);
    assert!(!initial.program_blocks.is_empty());
    assert!(!initial.groups.is_empty());
    assert_eq!(initial.undo_note, Some(MIXED_UNDO));
    assert!(waiting.operation(Act::Undo).is_some());
    assert!(waiting.operation(Act::Approve).is_none());
    assert!(!waiting.saw_end(initial.list + 1));
    assert!(waiting.operation(Act::Approve).is_none());
    assert!(waiting.saw_end(initial.list));
    let approve = waiting.operation(Act::Approve).unwrap();
    assert_eq!(approve.target, reply["view"]["digest"].as_str().unwrap());
    assert!(waiting.send(Act::Approve, &approve).is_some());
    assert!(waiting.send(Act::Approve, &approve).is_none());
    assert!(waiting.operation(Act::Undo).is_none());
}

#[test]
fn program_file_review_withholds_approve_when_file_evidence_is_missing() {
    let mut reply = sample("added");
    let launch = &mut reply["view"]["plan"]["changeset"]["launch_manifests"]["my-weather"];
    launch
        .as_object_mut()
        .unwrap()
        .remove("program:/home/me/tools/weather");
    let waiting = open(&reply);
    let view = view(&waiting);
    assert!(view.program_blocks[0].unchecked);
    assert!(view.approve.is_none());
    assert!(view.undo.is_none());
    assert_eq!(view.undo_note, Some(UNDO_POLICY));
}

#[test]
fn program_file_review_leaves_only_close_for_an_unreadable_plan() {
    for edit in ["contradiction", "unknown", "second"] {
        let mut reply = sample("added");
        let changes = &mut reply["view"]["plan"]["changeset"];
        match edit {
            "contradiction" => {
                changes["launch_manifests"]["my-weather"]["entry"]["new"]["value"]["enabled"] =
                    json!(false)
            }
            "unknown" => changes["launch_manifests"]["my-weather"]["future"] = json!({}),
            _ => changes["policy_changes"]
                .as_array_mut()
                .unwrap()
                .push(json!({"path":"another.json"})),
        }
        let waiting = open(&reply);
        let view = view(&waiting);
        assert!(view.program_review, "{edit}");
        assert_eq!(
            view.untold,
            Some(super::super::INCOMPLETE_CAPTURE),
            "{edit}"
        );
        assert!(view.approve.is_none(), "{edit}");
        assert!(view.undo.is_none(), "{edit}");
    }
}

#[test]
fn program_options_only_give_revealed_words_to_their_own_row() {
    let args = [
        "--forecast",
        "--password",
        "ginger",
        "--key=handwritten",
        "zk3a1cbe10d2a35a48900d44e213",
        "unit",
    ]
    .map(str::to_owned);
    assert_eq!(argument(&args, 0).unwrap().shown(false), "--forecast");
    for row in 2..5 {
        let text = argument(&args, row).unwrap();
        assert_eq!(text.shown(false), HIDDEN);
        assert_eq!(text.shown(true), args[row]);
        assert!(!format!("{text:?}").contains(&args[row]));
    }
    assert_eq!(argument(&args, 5).unwrap().shown(false), "unit");
}

#[test]
fn a_path_with_unseen_or_reordering_characters_shows_their_codes() {
    assert_eq!(visible("/home/me/tools"), "/home/me/tools");
    assert_eq!(visible(r"C:\Tools\weather.exe"), r"C:\Tools\weather.exe");
    for (hidden, code) in [
        ('\u{202e}', r"\u{202E}"),
        ('\u{061c}', r"\u{061C}"),
        ('\n', r"\u{000A}"),
        ('\u{200b}', r"\u{200B}"),
        ('\u{00ad}', r"\u{00AD}"),
        ('\u{3164}', r"\u{3164}"),
    ] {
        assert_eq!(
            visible(&format!("/tools/a{hidden}b")),
            format!("/tools/a{code}b")
        );
    }
    // A file really named like a code reads differently.
    assert_ne!(visible(r"/tools/\u{200B}"), visible("/tools/\u{200b}"));
}
