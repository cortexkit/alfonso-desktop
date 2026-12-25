//! What Review says of each media rule change: Current and New for the
//! rule itself, the prescribed sentence for what the change means, and
//! what a one-off amount already counted only when the status reports the
//! saved rule's own start.

use serde_json::{Value, json};

use super::record::{Kind, Record, RuleChange};
use super::review::{
    ASKS, REMOVED, RuleReview, SAME_START, STARTS_AT_APPLY, allowance_sentence, count, reviewed,
};
use super::test_data::{self, People, WITH_START, WITHOUT_START};
use super::{ASK_DEFAULT, Covers, MediaKind, NO_RULE, Period, RuleTarget, Saved};
use crate::wire::spend_limits::MediaRule;

fn saved(media: Option<Value>) -> Saved {
    Saved::from_value(media)
}

fn change(id: &str, target: RuleTarget, covers: Covers, after: Option<Value>) -> RuleChange {
    RuleChange {
        id: id.into(),
        target,
        covers,
        after,
    }
}

fn cmo() -> RuleTarget {
    RuleTarget::Alfonso("example-agent".into())
}

fn video() -> Covers {
    Covers::Only(MediaKind::Video)
}

fn one(saved: &Saved, change: RuleChange, status: Option<&[MediaRule]>) -> RuleReview {
    let people = People::sample();
    let [review] = reviewed(saved, &Record::new(vec![change]), status, &people.roster())
        .try_into()
        .unwrap();
    review
}

fn once(limit: Value, since: i64) -> Value {
    json!({"id": "agent-videos", "kind": "video",
        "mode": {"limit": limit, "period": "once", "since_ms": since},
        "scope": {"alfonso": "example-agent"}})
}

#[test]
fn an_added_rule_reads_no_rule_unless_the_saved_list_is_empty() {
    let added = |after| change("desktop-1", cmo(), video(), Some(after));
    let new_once = once(json!(20), 1_767_500_000_000);
    for (media, current) in [
        (None, ASK_DEFAULT),
        (Some(json!([])), ASK_DEFAULT),
        (Some(test_data::published_rules(WITH_START)), NO_RULE),
    ] {
        let mut after = new_once.clone();
        after["id"] = json!("desktop-1");
        let review = one(&saved(media), added(after), None);
        assert_eq!(review.kind, Kind::Added);
        assert_eq!(review.title, "CMO \u{b7} Video");
        assert_eq!(review.current, current);
        assert_eq!(review.new, "One-off $20");
        assert_eq!(
            review.consequences,
            [
                allowance_sentence(Period::Once, &json!(20)),
                STARTS_AT_APPLY.to_owned()
            ]
        );
        assert_eq!(
            review.consequences[0],
            "When this rule applies, the allowance is $20 in total. Other spending limits still apply."
        );
    }
    let ask = json!({"id": "desktop-2", "kind": "all", "mode": "ask",
        "scope": {"project": "example-project"}});
    let review = one(
        &saved(None),
        change(
            "desktop-2",
            RuleTarget::Project("example-project".into()),
            Covers::AllMedia,
            Some(ask),
        ),
        None,
    );
    assert_eq!(
        review.title,
        "Launch \u{b7} Project \u{b7} All generated media"
    );
    assert_eq!(review.new, "Ask every time");
    assert_eq!(review.consequences, [ASKS]);
    let daily = json!({"id": "desktop-3", "kind": "image", "mode": {"limit": 5, "period": "day"},
        "scope": {"workspace": "example-workspace"}});
    let review = one(
        &saved(None),
        change(
            "desktop-3",
            RuleTarget::Workspace("example-workspace".into()),
            Covers::Only(MediaKind::Image),
            Some(daily),
        ),
        None,
    );
    assert_eq!(review.title, "Marketing \u{b7} Workspace \u{b7} Images");
    assert_eq!(review.new, "$5 a day");
    assert_eq!(
        review.consequences,
        ["When this rule applies, the allowance is $5 a day. Other spending limits still apply."]
    );
}

#[test]
fn a_removed_rule_never_promises_the_default_or_cancels_work() {
    let rules = test_data::published_rules(WITH_START);
    let review = one(
        &saved(Some(rules.clone())),
        change("agent-videos", cmo(), video(), None),
        None,
    );
    assert_eq!(review.kind, Kind::Removed);
    assert_eq!(review.current, "One-off $2");
    assert_eq!(review.new, NO_RULE, "other rules remain");
    assert_eq!(review.consequences, [REMOVED]);
    // Only once the whole list is empty does the default show.
    let last = json!([rules[0]]);
    let review = one(
        &saved(Some(last)),
        change("agent-videos", cmo(), video(), None),
        None,
    );
    assert_eq!(review.new, ASK_DEFAULT);
    assert_eq!(
        count(Some(&Record::new(vec![change(
            "agent-videos",
            cmo(),
            video(),
            None
        )]))),
        1
    );
}

#[test]
fn a_top_up_says_what_already_counts_only_for_the_saved_start() {
    let start = 1_767_340_800_000;
    let rules = test_data::published_rules(WITH_START);
    let top_up = change("agent-videos", cmo(), video(), Some(once(json!(30), start)));
    // The status reports the saved rule's own start: $1.68 counted.
    let status = test_data::status_rules(WITH_START, "status.reply.json");
    let review = one(&saved(Some(rules.clone())), top_up.clone(), Some(&status));
    assert_eq!(review.kind, Kind::Updated);
    assert_eq!(review.current, "One-off $2");
    assert_eq!(review.new, "One-off $30");
    assert_eq!(
        review.consequences,
        [
            "$1.68 already counts. CMO has $28.32 left for video, with no reset.".to_owned(),
            SAME_START.to_owned()
        ]
    );
    // The earlier samples report no start: nothing is said of the balance.
    let older = test_data::status_rules(WITHOUT_START, "status.reply.json");
    let review = one(&saved(Some(rules.clone())), top_up.clone(), Some(&older));
    assert_eq!(review.consequences, [SAME_START]);
    // A start that differs, with the same id, target, kind and amount.
    let mut moved = rules.clone();
    moved[0]["mode"]["since_ms"] = json!(start + 1);
    let top_up_moved = change(
        "agent-videos",
        cmo(),
        video(),
        Some(once(json!(30), start + 1)),
    );
    let review = one(&saved(Some(moved)), top_up_moved, Some(&status));
    assert_eq!(review.consequences, [SAME_START]);
    // The same id under another target.
    let mut elsewhere = status.clone();
    elsewhere[0].target = RuleTarget::Alfonso("other-agent".into());
    let review = one(&saved(Some(rules)), top_up, Some(&elsewhere));
    assert_eq!(review.consequences, [SAME_START]);
}

#[test]
fn an_amount_saved_with_more_than_cents_shows_every_place_when_replaced() {
    let mut rules = test_data::published_rules(WITH_START);
    rules[1]["mode"]["limit"] = json!(1.234);
    let mut after = rules[1].clone();
    after["mode"]["limit"] = json!(1.23);
    let review = one(
        &saved(Some(rules)),
        change(
            "project-media",
            RuleTarget::Project("example-project".into()),
            Covers::AllMedia,
            Some(after),
        ),
        None,
    );
    assert_eq!(review.current, "$1.234 a month");
    assert_eq!(review.new, "$1.23 a month");
}

#[test]
fn targets_are_named_never_shown_as_ids() {
    let ask =
        |id: &str, scope: Value| json!({"id": id, "kind": "music", "mode": "ask", "scope": scope});
    let review = one(
        &saved(None),
        change(
            "desktop-1",
            RuleTarget::Alfonso("missing-agent".into()),
            Covers::Only(MediaKind::Music),
            Some(ask("desktop-1", json!({"alfonso": "missing-agent"}))),
        ),
        None,
    );
    assert_eq!(review.title, "Unavailable Fonso \u{b7} Music");
    assert!(!review.title.contains("missing-agent"));
    // Two Alfonsos with one name are told apart by a short part of the id.
    let mut people = People::sample();
    people.agents.push(test_data::named("example-twin", "CMO"));
    let reviews = reviewed(
        &saved(None),
        &Record::new(vec![change(
            "desktop-1",
            cmo(),
            Covers::Only(MediaKind::Music),
            Some(ask("desktop-1", json!({"alfonso": "example-agent"}))),
        )]),
        None,
        &people.roster(),
    );
    assert_eq!(reviews[0].title, "CMO (example-a) \u{b7} Music");
}
