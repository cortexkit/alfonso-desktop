use serde_json::{Value, json};

use super::super::samples::{FLEET, OWNER, media_body, published, wrapped};
use super::super::{Status, status_reply};
use super::*;

/// The published status with its media rules, changed by `change` in this
/// test only: the sample's file stays as it was published.
fn status_with(change: impl FnOnce(&mut Value)) -> (Status, Vec<String>) {
    let mut body = media_body("status.reply.json");
    change(&mut body);
    status_reply(&wrapped(&body)).unwrap()
}

/// The published status with one media row changed.
fn row_edit(at: usize, change: impl FnOnce(&mut Value)) -> (Status, Vec<String>) {
    status_with(|body| change(&mut body["media"][at]))
}

fn listed(status: &Status) -> &Listed<MediaRule> {
    match &status.media {
        Sent::Read(listed) => listed,
        other => panic!("the media rules were not read: {other:?}"),
    }
}

fn allowance(rule: &MediaRule) -> &Allowance {
    match &rule.mode {
        RuleMode::Limit(allowance) => allowance,
        RuleMode::Ask => panic!("{} asks", rule.rule_id),
    }
}

fn remove(row: &mut Value, member: &str) {
    row.as_object_mut().unwrap().remove(member);
}

/// The rows of the published status, all read.
fn published_rules() -> Vec<MediaRule> {
    let (status, _) = status_with(|_| {});
    listed(&status).items.clone()
}

/// The start the published settings save for the one-off video allowance.
/// The published status predates the start, so the tests that read one
/// add it to a copy of the reply: a labelled synthetic variant, in the
/// shape the Spending Tracker's owner confirmed (`since_ms` beside
/// `period`).
const START: i64 = 1_767_340_800_000;
const MONTH_ENDS: i64 = 1_769_904_000_000;
const DAY_ENDS: i64 = 1_767_398_400_000;

type Change = fn(&mut Value);

#[test]
fn the_published_status_reads_every_media_rule_and_amount() {
    let (status, notes) = status_with(|_| {});
    assert!(notes.is_empty(), "{notes:?}");
    let listed = listed(&status);
    assert!(listed.complete());
    let ids: Vec<&str> = listed
        .items
        .iter()
        .map(|rule| rule.rule_id.as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "agent-videos",
            "project-media",
            "workspace-images",
            "speech",
            "transcription",
            "music"
        ]
    );
    assert_eq!(
        listed.items[0],
        MediaRule {
            rule_id: "agent-videos".into(),
            target: RuleTarget::Alfonso("example-agent".into()),
            covers: Covers::Only(MediaKind::Video),
            // Without its start, what the one-off counted can't be tied to
            // the saved rule: the terms stand, the amounts don't.
            mode: RuleMode::Limit(Allowance {
                span: Span::Once,
                since_ms: None,
                limit_nanos: 2_000_000_000,
                reached: false,
                resets_at_ms: None,
                balance: Balance::NoStart,
            }),
        }
    );
    assert_eq!(
        listed.items[1],
        MediaRule {
            rule_id: "project-media".into(),
            target: RuleTarget::Project("example-project".into()),
            covers: Covers::AllMedia,
            mode: RuleMode::Limit(Allowance {
                span: Span::Month,
                since_ms: None,
                limit_nanos: 3_000_000_000,
                reached: false,
                resets_at_ms: Some(MONTH_ENDS),
                balance: Balance::Counted(Counted {
                    priced_nanos: 0,
                    held_nanos: 1_680_000_000,
                    estimated_nanos: 0,
                    spent_nanos: 1_680_000_000,
                    remaining_nanos: 1_320_000_000,
                }),
            }),
        }
    );
    assert_eq!(
        listed.items[2],
        MediaRule {
            rule_id: "workspace-images".into(),
            target: RuleTarget::Workspace("example-workspace".into()),
            covers: Covers::Only(MediaKind::Image),
            mode: RuleMode::Limit(Allowance {
                span: Span::Day,
                since_ms: None,
                limit_nanos: 6_000_000_000,
                reached: false,
                resets_at_ms: Some(DAY_ENDS),
                // An empty allowance is counted as nothing spent, not left
                // out.
                balance: Balance::Counted(Counted {
                    priced_nanos: 0,
                    held_nanos: 0,
                    estimated_nanos: 0,
                    spent_nanos: 0,
                    remaining_nanos: 6_000_000_000,
                }),
            }),
        }
    );
    for (at, kind) in [
        (3, MediaKind::Speech),
        (4, MediaKind::Transcription),
        (5, MediaKind::Music),
    ] {
        assert_eq!(
            listed.items[at],
            MediaRule {
                rule_id: kind.word().into(),
                target: RuleTarget::Overall,
                covers: Covers::Only(kind),
                mode: RuleMode::Ask,
            }
        );
    }
}

#[test]
fn an_explicit_empty_list_is_no_rules_and_a_missing_one_is_an_older_reply() {
    let none = Sent::Read(Listed {
        items: Vec::new(),
        dropped: 0,
    });
    let (status, notes) =
        status_reply(&wrapped(&media_body("default-ask.status.reply.json"))).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(status.media, none);
    for (set, name) in [
        (OWNER, "status-day-one.reply.json"),
        (OWNER, "status-crossed.reply.json"),
        (FLEET, "status-local.reply.json"),
        (FLEET, "status-in-period.reply.json"),
        (FLEET, "status-limits-differ.reply.json"),
        (FLEET, "status-stale-rollover.reply.json"),
    ] {
        let bytes = published(set, name);
        let (status, notes) = status_reply(&bytes).unwrap();
        assert_eq!(status.media, none, "{name}");
        // The same reply without the member is an older Spending
        // Tracker's: not a list with no rules, and nothing else differs.
        let mut reply: Value = serde_json::from_slice(&bytes).unwrap();
        remove(&mut reply["result"], "media");
        let (older, older_notes) = status_reply(&serde_json::to_vec(&reply).unwrap()).unwrap();
        assert_eq!(older.media, Sent::Absent, "{name}");
        assert_eq!(older_notes, notes, "{name}");
        assert_eq!(
            Status {
                media: Sent::Absent,
                ..status
            },
            older,
            "{name}"
        );
    }
    let (status, notes) =
        status_reply(&wrapped(&media_body("rule-ask.status.reply.json"))).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(
        listed(&status).items,
        [MediaRule {
            rule_id: "video-review".into(),
            target: RuleTarget::Overall,
            covers: Covers::Only(MediaKind::Video),
            mode: RuleMode::Ask,
        }]
    );
}

#[test]
fn a_media_member_that_is_not_a_list_is_a_read_error_apart_from_ordinary_spending() {
    let (whole, _) = status_with(|_| {});
    for sent in [json!(null), json!({}), json!("[]"), json!(0), json!(false)] {
        let (status, notes) = status_with(|body| body["media"] = sent.clone());
        assert_eq!(status.media, Sent::Unreadable, "{sent}");
        assert_eq!(notes, ["cannot read media: not a list"], "{sent}");
        // Every ordinary counter, the fleet, the times and the revision
        // stand as they were.
        assert_eq!(
            Status {
                media: whole.media.clone(),
                ..status
            },
            whole,
            "{sent}"
        );
    }
}

#[test]
fn a_row_this_app_cannot_read_is_dropped_and_the_others_stand() {
    let whole = published_rules();
    let cases: [(usize, Change, &str); 23] = [
        (1, |row| *row = json!("project-media"), "not an object"),
        (1, |row| remove(row, "rule_id"), "no rule_id"),
        (1, |row| row["rule_id"] = json!(7), "rule_id is not a word"),
        (1, |row| row["rule_id"] = json!(" "), "rule_id is blank"),
        (
            1,
            |row| row["scope"] = json!("team"),
            "a scope this app doesn’t know",
        ),
        (1, |row| row["scope"] = json!(null), "scope is not a word"),
        (1, |row| remove(row, "id"), "a project rule names no id"),
        (1, |row| row["id"] = json!(""), "id is blank"),
        (
            3,
            |row| row["id"] = json!("example-agent"),
            "an overall rule names a target",
        ),
        (
            1,
            |row| row["covers"] = json!("3d"),
            "a covers this app doesn’t know",
        ),
        (
            1,
            |row| row["covers"] = json!(["image"]),
            "covers is not a word",
        ),
        (1, |row| remove(row, "covers"), "no covers"),
        (
            3,
            |row| row["mode"] = json!("refuse"),
            "a mode this app doesn’t know",
        ),
        (3, |row| remove(row, "mode"), "no mode"),
        (
            1,
            |row| row["period"] = json!("week"),
            "a period this app doesn’t know",
        ),
        (1, |row| remove(row, "period"), "no period"),
        (1, |row| remove(row, "limit_nanos"), "no limit_nanos"),
        (
            1,
            |row| row["limit_nanos"] = json!(-1),
            "limit_nanos is not a whole amount",
        ),
        (
            1,
            |row| row["limit_nanos"] = json!(3e9),
            "limit_nanos is not a whole amount",
        ),
        (
            1,
            |row| row["reached"] = json!("false"),
            "no reached of true or false",
        ),
        (
            1,
            |row| row["held_nanos"] = json!("1680000000"),
            "held_nanos is not a whole amount",
        ),
        (
            1,
            |row| row["spent_nanos"] = json!(null),
            "spent_nanos is not a whole amount",
        ),
        (
            1,
            |row| row["remaining_nanos"] = json!(-1),
            "remaining_nanos is not a whole amount",
        ),
    ];
    for (at, change, why) in cases {
        let (status, notes) = row_edit(at, change);
        let listed = listed(&status);
        assert_eq!(listed.dropped, 1, "{why}");
        assert!(!listed.complete(), "{why}");
        let mut others = whole.clone();
        others.remove(at);
        assert_eq!(listed.items, others, "{why}");
        assert_eq!(notes, [format!("cannot read media row {at}: {why}")]);
    }
}

#[test]
fn a_row_in_the_settings_form_or_an_ordinary_limit_is_the_wrong_layer() {
    let whole = published_rules();
    let cases: [(Change, &str); 5] = [
        (
            |row| row["covers"] = json!("all"),
            "covers is in the settings’ form, not a report’s",
        ),
        (
            |row| {
                let covers = row.as_object_mut().unwrap().remove("covers").unwrap();
                row["kind"] = covers;
            },
            "kind is in the settings’ form, not a report’s",
        ),
        (
            |row| row["mode"] = json!({"limit": 6, "period": "day"}),
            "mode is in the settings’ form, not a report’s",
        ),
        (
            |row| row["scope"] = json!({"workspace": "example-workspace"}),
            "scope is in the settings’ form, not a report’s",
        ),
        (
            |row| {
                remove(row, "limit_nanos");
                row["limit"] = json!(6);
            },
            "limit is in the settings’ form, not a report’s",
        ),
    ];
    for (change, why) in cases {
        let (status, notes) = row_edit(2, change);
        let listed = listed(&status);
        assert_eq!(listed.dropped, 1, "{why}");
        let mut others = whole.clone();
        others.remove(2);
        assert_eq!(listed.items, others, "{why}");
        assert_eq!(notes, [format!("cannot read media row 2: {why}")]);
    }
    // The overall day limit, as an ordinary limit reads, put among media
    // rules.
    let (status, notes) = status_with(|body| {
        let mut ordinary = body["overall"]["day"].clone();
        ordinary["scope"] = json!("overall");
        ordinary["period"] = json!("day");
        ordinary["limit_nanos"] = json!(5_000_000_000u64);
        body["media"].as_array_mut().unwrap().push(ordinary);
    });
    assert_eq!(listed(&status).items, whole);
    assert_eq!(listed(&status).dropped, 1);
    assert_eq!(
        notes,
        ["cannot read media row 6: an ordinary limit, not a media rule"]
    );
}

#[test]
fn rows_that_repeat_a_rule_id_or_a_target_and_kind_are_all_dropped() {
    let whole = published_rules();
    let without = |gone: &[usize]| -> Vec<MediaRule> {
        whole
            .iter()
            .enumerate()
            .filter(|(at, _)| !gone.contains(at))
            .map(|(_, rule)| rule.clone())
            .collect()
    };
    // Two rows with one rule id: neither can be said to be the rule.
    let (status, notes) = status_with(|body| body["media"][4]["rule_id"] = json!("speech"));
    assert_eq!(listed(&status).items, without(&[3, 4]));
    assert_eq!(listed(&status).dropped, 2);
    assert_eq!(
        notes,
        [
            "cannot read media row 3: it repeats another row’s rule_id",
            "cannot read media row 4: it repeats another row’s rule_id",
        ]
    );
    // Two rules for one target and kind.
    let (status, notes) = status_with(|body| body["media"][4]["covers"] = json!("speech"));
    assert_eq!(listed(&status).items, without(&[3, 4]));
    assert_eq!(
        notes,
        [
            "cannot read media row 3: it has the target and kind of another rule",
            "cannot read media row 4: it has the target and kind of another rule",
        ]
    );
    // A row this app can't read still claims its id, so the good row with
    // the same id is not taken for the rule.
    let (status, notes) = status_with(|body| {
        let rows = body["media"].as_array_mut().unwrap();
        rows.push(json!({"rule_id": "music", "mode": "sometimes"}));
    });
    assert_eq!(listed(&status).items, without(&[5]));
    assert_eq!(listed(&status).dropped, 2);
    assert_eq!(
        notes,
        [
            "cannot read media row 6: no scope",
            "cannot read media row 5: it repeats another row’s rule_id",
        ]
    );
}

#[test]
fn figures_that_overflow_disagree_or_are_missing_keep_the_terms_and_withhold_every_amount() {
    let cases: [(Change, &str); 5] = [
        (
            |row| row["spent_nanos"] = json!(1_680_000_001u64),
            "spent_nanos is not priced, held and estimated together",
        ),
        (
            |row| row["remaining_nanos"] = json!(1_320_000_001u64),
            "remaining_nanos is not the limit less what was spent",
        ),
        (
            |row| {
                row["priced_nanos"] = json!(u64::MAX);
                row["spent_nanos"] = json!(u64::MAX);
            },
            "its figures overflow",
        ),
        (|row| remove(row, "held_nanos"), "a figure is missing"),
        (
            |row| {
                remove(row, "priced_nanos");
                remove(row, "spent_nanos");
            },
            "a figure is missing",
        ),
    ];
    for (change, why) in cases {
        // A reached limit stays reached: the word is taken as sent, apart
        // from the figures.
        let (status, notes) = row_edit(1, |row| {
            row["reached"] = json!(true);
            change(row);
        });
        let listed = listed(&status);
        assert!(listed.complete(), "{why}");
        assert_eq!(
            listed.items[1].mode,
            RuleMode::Limit(Allowance {
                span: Span::Month,
                since_ms: None,
                limit_nanos: 3_000_000_000,
                reached: true,
                resets_at_ms: Some(MONTH_ENDS),
                balance: Balance::Unreconciled,
            }),
            "{why}"
        );
        assert_eq!(
            notes,
            [format!("media row 1: {why}; its amounts are withheld")]
        );
    }
    // A row that leaves out what was spent, or sends a remaining amount
    // that agrees, reads as the published one does.
    let whole = published_rules();
    for change in [(|row| remove(row, "spent_nanos")) as Change, |row| {
        row["remaining_nanos"] = json!(1_320_000_000u64)
    }] {
        let (status, notes) = row_edit(1, change);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(listed(&status).items, whole);
    }
}

#[test]
fn a_limit_of_zero_is_a_limit_and_more_than_a_million_dollars_is_impossible() {
    let (status, notes) = row_edit(1, |row| row["limit_nanos"] = json!(0));
    assert!(notes.is_empty(), "{notes:?}");
    // Spending past the limit leaves nothing, and `reached` stays as sent.
    assert_eq!(
        allowance(&listed(&status).items[1]),
        &Allowance {
            span: Span::Month,
            since_ms: None,
            limit_nanos: 0,
            reached: false,
            resets_at_ms: Some(MONTH_ENDS),
            balance: Balance::Counted(Counted {
                priced_nanos: 0,
                held_nanos: 1_680_000_000,
                estimated_nanos: 0,
                spent_nanos: 1_680_000_000,
                remaining_nanos: 0,
            }),
        }
    );
    let most = 1_000_000_000_000_000u64;
    let (status, notes) = row_edit(1, |row| row["limit_nanos"] = json!(most));
    assert!(notes.is_empty(), "{notes:?}");
    let Balance::Counted(counted) = &allowance(&listed(&status).items[1]).balance else {
        panic!("a million dollars is a limit");
    };
    assert_eq!(counted.remaining_nanos, most - 1_680_000_000);
    let (status, notes) = row_edit(1, |row| row["limit_nanos"] = json!(most + 1));
    assert_eq!(listed(&status).dropped, 1);
    assert_eq!(
        notes,
        ["cannot read media row 1: limit_nanos is more than a limit can be"]
    );
}

#[test]
fn a_one_off_reads_its_start_beside_its_period_and_never_a_reset() {
    let (status, notes) = row_edit(0, |row| row["since_ms"] = json!(START));
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(
        allowance(&listed(&status).items[0]),
        &Allowance {
            span: Span::Once,
            since_ms: Some(START),
            limit_nanos: 2_000_000_000,
            reached: false,
            resets_at_ms: None,
            balance: Balance::Counted(Counted {
                priced_nanos: 0,
                held_nanos: 1_680_000_000,
                estimated_nanos: 0,
                spent_nanos: 1_680_000_000,
                remaining_nanos: 320_000_000,
            }),
        }
    );
    // A start this app can't read keeps the row, with no amounts.
    for start in [
        json!("1767340800000"),
        json!(1.7673408e12),
        json!(-1),
        json!(0),
        json!(null),
        json!(i64::MAX),
    ] {
        let (status, notes) = row_edit(0, |row| row["since_ms"] = start.clone());
        let listed = listed(&status);
        assert!(listed.complete(), "{start}");
        let allowance = allowance(&listed.items[0]);
        assert_eq!(allowance.since_ms, None, "{start}");
        assert_eq!(allowance.balance, Balance::NoStart, "{start}");
        assert_eq!(notes, ["media row 0: invalid since_ms"], "{start}");
    }
    // A one-off never resets: a reset sent with one is not read.
    let (status, notes) = row_edit(0, |row| {
        row["since_ms"] = json!(START);
        row["resets_at_ms"] = json!(DAY_ENDS);
    });
    assert_eq!(allowance(&listed(&status).items[0]).resets_at_ms, None);
    assert!(matches!(
        allowance(&listed(&status).items[0]).balance,
        Balance::Counted(_)
    ));
    assert_eq!(
        notes,
        ["media row 0: a one-off amount sent a reset, which is not read"]
    );
    // Only a one-off has a start: one sent on a daily, monthly or ask rule
    // is not read.
    let (status, notes) = status_with(|body| {
        for at in 1..6 {
            body["media"][at]["since_ms"] = json!(START);
        }
    });
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(listed(&status).items, published_rules());
}

#[test]
fn a_daily_or_monthly_rule_without_a_usable_reset_keeps_its_amounts() {
    let whole = published_rules();
    for (reset, note) in [
        (None, "no resets_at_ms"),
        (Some(json!("soon")), "invalid resets_at_ms"),
        (Some(json!(-1)), "invalid resets_at_ms"),
        (Some(json!(i64::MAX)), "invalid resets_at_ms"),
    ] {
        let (status, notes) = row_edit(2, |row| match &reset {
            Some(reset) => row["resets_at_ms"] = reset.clone(),
            None => remove(row, "resets_at_ms"),
        });
        let listed = listed(&status);
        assert!(listed.complete(), "{note}");
        let mut expected = whole[2].clone();
        let RuleMode::Limit(allowance) = &mut expected.mode else {
            unreachable!()
        };
        allowance.resets_at_ms = None;
        assert_eq!(listed.items[2], expected, "{reset:?}");
        assert_eq!(notes, [format!("media row 2: {note}")]);
    }
}

#[test]
fn media_diagnostics_name_rows_and_members_never_ids_words_or_amounts() {
    let (_, notes) = status_with(|body| {
        let rows = body["media"].as_array_mut().unwrap();
        rows[0]["since_ms"] = json!("secret-start");
        rows[1]["spent_nanos"] = json!(987_654_321u64);
        rows[2]["covers"] = json!("secret-kind");
        rows[3]["scope"] = json!("secret-scope");
        rows[4]["mode"] = json!("secret-mode");
        rows[5]["rule_id"] = json!("agent-videos");
        rows.push(json!({"rule_id": "secret-rule", "scope": "alfonso", "id": "secret-agent"}));
    });
    // Five rows dropped, two of them for sharing an id, and two rows whose
    // amounts or start are left out.
    assert_eq!(notes.len(), 8, "{notes:?}");
    for note in &notes {
        for secret in [
            "secret",
            "example",
            "agent-videos",
            "project-media",
            "987",
            "1680",
            "3000",
        ] {
            assert!(!note.contains(secret), "{note}");
        }
    }
}
