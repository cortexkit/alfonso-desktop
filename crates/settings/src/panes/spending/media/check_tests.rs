//! Check an Alfonso: five rows, a shared allowance named once in the
//! caption, every other allowance that also counts a kind, the ordinary
//! limits below, and no promise from an answer in doubt.

use serde_json::json;

use super::check::{CheckView, SHARED, view};
use super::test_data::{self, People, WITH_START, WITHOUT_START};
use super::{ASK_DEFAULT, Saved};
use crate::wire::spend_limits::MediaCheck;

fn shown(check: &MediaCheck, saved: Option<&Saved>) -> CheckView {
    let people = People::sample();
    view(check, saved, &people.roster())
}

fn published() -> Saved {
    Saved::from_value(Some(test_data::published_rules(WITH_START)))
}

fn decisions(view: &CheckView) -> Vec<Option<&str>> {
    view.rows
        .iter()
        .map(|row| row.decision.as_deref())
        .collect()
}

#[test]
fn a_shared_allowance_is_named_once_and_each_other_limit_is_kept() {
    let check = test_data::check(WITH_START, "media-check.reply.json");
    let saved = published();
    let view = shown(&check, Some(&saved));
    assert_eq!(
        view.captions,
        ["Launch \u{b7} Project shares $3 a month across all generated media \u{b7} $1.32 left."]
    );
    let labels: Vec<&str> = view.rows.iter().map(|row| row.label).collect();
    assert_eq!(
        labels,
        ["Images", "Video", "Speech", "Transcription", "Music"]
    );
    assert_eq!(
        decisions(&view),
        [
            Some(SHARED),
            Some("CMO \u{b7} One-off $2 \u{b7} $0.32 left"),
            Some(SHARED),
            Some(SHARED),
            Some(SHARED),
        ]
    );
    assert_eq!(
        view.rows[0].also,
        ["Also limited by Marketing \u{b7} Workspace: $6.00 left today."]
    );
    assert_eq!(view.rows[1].also, [format!("Also limited by: {SHARED}.")]);
    assert!(view.rows[2].also.is_empty());
    // The shared amount is said only in the caption.
    assert!(view.rows.iter().all(|row| {
        row.decision
            .iter()
            .chain(&row.also)
            .all(|words| !words.contains("$1.32"))
    }));
    assert_eq!(view.ordinary.len(), 1);
    assert_eq!(view.ordinary[0].label, "Overall \u{b7} This month");
    assert_eq!(view.ordinary[0].left.as_deref(), Some("$98.32 left"));
    assert!(view.complete);
    // Nothing says which rule wins, or what happens once one runs out.
    for words in view.captions.iter().chain(
        view.rows
            .iter()
            .flat_map(|row| row.decision.iter().chain(&row.also)),
    ) {
        assert!(
            !words.contains("priority") && !words.contains("approval"),
            "{words}"
        );
    }
}

#[test]
fn a_one_off_amount_shows_what_is_left_only_for_the_saved_start() {
    let check = test_data::check(WITH_START, "media-check.reply.json");
    let video = |view: &CheckView| view.rows[1].decision.clone();
    assert_eq!(
        video(&shown(&check, None)).as_deref(),
        Some("CMO \u{b7} One-off $2"),
        "no accepted settings to match the start against"
    );
    let mut moved = test_data::published_rules(WITH_START);
    moved[0]["mode"]["since_ms"] = json!(1_767_340_860_000_i64);
    let moved = Saved::from_value(Some(moved));
    assert_eq!(
        video(&shown(&check, Some(&moved))).as_deref(),
        Some("CMO \u{b7} One-off $2"),
        "saved with another start"
    );
    let older = test_data::check(WITHOUT_START, "media-check.reply.json");
    let view = shown(&older, Some(&published()));
    assert_eq!(
        video(&view).as_deref(),
        Some("CMO \u{b7} One-off $2"),
        "no start reported"
    );
    assert!(!view.complete);
}

#[test]
fn defaults_and_rules_that_ask_are_said_only_as_the_reply_says_them() {
    let default = test_data::check(WITH_START, "default-ask.media-check.reply.json");
    let view = shown(&default, None);
    assert_eq!(decisions(&view), [Some(ASK_DEFAULT); 5]);
    assert!(view.captions.is_empty() && view.ordinary.is_empty());
    let rule = test_data::check(WITH_START, "rule-ask.media-check.reply.json");
    let unnamed = shown(&rule, None);
    assert_eq!(unnamed.rows[1].decision, None, "a rule this app can't name");
    let saved = Saved::from_value(Some(json!([{"id": "video-review", "kind": "video",
        "mode": "ask", "scope": {"overall": true}}])));
    let named = shown(&rule, Some(&saved));
    assert_eq!(
        named.rows[1].decision.as_deref(),
        Some("Everyone \u{b7} Video \u{b7} Ask every time")
    );
    assert_eq!(named.rows[0].decision.as_deref(), Some(ASK_DEFAULT));
}

#[test]
fn an_answer_in_doubt_promises_nothing() {
    // Copies of the shared allowance disagree.
    let read = test_data::check_body;
    let mut body = test_data::json_of(WITH_START, "media-check.reply.json");
    body["media"]["music"]["limits"][0]["limit_nanos"] = json!(3_000_000_001_u64);
    let check = read(body);
    let view = shown(&check, Some(&published()));
    assert!(view.captions.is_empty(), "no amount for a disagreement");
    assert_eq!(decisions(&view), [None; 5]);
    assert!(!view.complete);
    // A kind the reply left out is not made up.
    let mut body = test_data::json_of(WITH_START, "media-check.reply.json");
    body["media"]
        .as_object_mut()
        .unwrap()
        .shift_remove("speech");
    let check = read(body);
    let view = shown(&check, Some(&published()));
    assert_eq!(view.rows.len(), 5);
    assert_eq!(view.rows[2].decision, None);
    assert!(!view.complete);
}
