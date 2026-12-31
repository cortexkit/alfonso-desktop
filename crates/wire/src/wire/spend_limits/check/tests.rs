use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::super::samples::{media_body, wrapped};
use super::*;
use crate::wire::spend_limits::{Counted, Covers};

const START: i64 = 1_767_340_800_000;
const MONTH_ENDS: i64 = 1_769_904_000_000;
const DAY_ENDS: i64 = 1_767_398_400_000;

fn asked(project: Option<&str>) -> CheckParams {
    CheckParams::new("example-agent", project).unwrap()
}

/// What the published check was asked for: the Alfonso and its project.
fn both() -> CheckParams {
    asked(Some("example-project"))
}

/// A published check, changed by `change` in this test only: the sample's
/// file stays as it was published. The samples are operation bodies,
/// wrapped here as the daemon sends them.
fn check_with(
    name: &str,
    asked: &CheckParams,
    change: impl FnOnce(&mut Value),
) -> (MediaCheck, Vec<String>) {
    let mut body = media_body(name);
    change(&mut body);
    media_check_reply(&wrapped(&body), asked).unwrap()
}

fn read_check(change: impl FnOnce(&mut Value)) -> (MediaCheck, Vec<String>) {
    check_with("media-check.reply.json", &both(), change)
}

fn remove(object: &mut Value, member: &str) {
    object.as_object_mut().unwrap().remove(member);
}

fn doubts(list: &[Doubt]) -> BTreeSet<Doubt> {
    list.iter().copied().collect()
}

fn project_media() -> MediaRule {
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
}

fn workspace_images() -> MediaRule {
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
            balance: Balance::Counted(Counted {
                priced_nanos: 0,
                held_nanos: 0,
                estimated_nanos: 0,
                spent_nanos: 0,
                remaining_nanos: 6_000_000_000,
            }),
        }),
    }
}

fn agent_videos(since_ms: Option<i64>, balance: Balance) -> MediaRule {
    MediaRule {
        rule_id: "agent-videos".into(),
        target: RuleTarget::Alfonso("example-agent".into()),
        covers: Covers::Only(MediaKind::Video),
        mode: RuleMode::Limit(Allowance {
            span: Span::Once,
            since_ms,
            limit_nanos: 2_000_000_000,
            reached: false,
            resets_at_ms: None,
            balance,
        }),
    }
}

fn video_counted() -> Balance {
    Balance::Counted(Counted {
        priced_nanos: 0,
        held_nanos: 1_680_000_000,
        estimated_nanos: 0,
        spent_nanos: 1_680_000_000,
        remaining_nanos: 320_000_000,
    })
}

fn ordinary_rows(check: &MediaCheck) -> &Listed<OrdinaryLimit> {
    match &check.ordinary {
        Sent::Read(listed) => listed,
        other => panic!("the ordinary limits were not read: {other:?}"),
    }
}

#[test]
fn the_published_check_reads_each_kind_its_limits_and_the_ordinary_limits_apart() {
    let (check, notes) = read_check(|_| {});
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(check.dropped_kinds, 0);
    assert_eq!(check.workspace_id.as_deref(), Some("example-workspace"));
    assert_eq!(
        check.kinds.keys().copied().collect::<Vec<_>>(),
        MediaKind::ALL
    );
    let image = &check.kinds[&MediaKind::Image];
    assert_eq!(
        image,
        &KindCheck {
            mode: CheckMode::Limit,
            selected: Selected::Rule("project-media".into()),
            limits: vec![project_media(), workspace_images()],
            doubts: BTreeSet::new(),
        }
    );
    assert!(image.promises());
    // The project's allowance covers every kind: each kind lists the same
    // copy of it, which is said once, not counted once per kind.
    for kind in [
        MediaKind::Speech,
        MediaKind::Transcription,
        MediaKind::Music,
    ] {
        assert_eq!(
            check.kinds[&kind],
            KindCheck {
                mode: CheckMode::Limit,
                selected: Selected::Rule("project-media".into()),
                limits: vec![project_media()],
                doubts: BTreeSet::new(),
            },
            "{kind:?}"
        );
    }
    // The published one-off predates its start, so its amounts can't be
    // tied to the saved rule and the video answer promises nothing.
    let video = &check.kinds[&MediaKind::Video];
    assert_eq!(
        video,
        &KindCheck {
            mode: CheckMode::Limit,
            selected: Selected::Rule("agent-videos".into()),
            limits: vec![agent_videos(None, Balance::NoStart), project_media()],
            doubts: doubts(&[Doubt::NoStart]),
        }
    );
    assert!(!video.promises());
    // The ordinary limit sends no spent amount: what was spent is priced,
    // held and estimated together, and what is left agrees with it.
    assert_eq!(
        check.ordinary,
        Sent::Read(Listed {
            items: vec![OrdinaryLimit {
                scope: OrdinaryScope::Overall,
                allowance: Allowance {
                    span: Span::Month,
                    since_ms: None,
                    limit_nanos: 100_000_000_000,
                    reached: false,
                    resets_at_ms: Some(MONTH_ENDS),
                    balance: Balance::Counted(Counted {
                        priced_nanos: 0,
                        held_nanos: 1_680_000_000,
                        estimated_nanos: 0,
                        spent_nanos: 1_680_000_000,
                        remaining_nanos: 98_320_000_000,
                    }),
                },
                foreign: false,
            }],
            dropped: 0,
        })
    );
}

#[test]
fn media_check_and_status_count_the_second_computers_hold_once() {
    use super::super::samples::published;
    use crate::wire::spend_limits::status_reply;

    let reply = |name| {
        wrapped(
            &serde_json::from_slice(&published(
                (
                    "budget-media-v1.6",
                    "92a1de91adf6f59e3505de8fc1cc5bf83fca94d435b94965ce94f62ed02788a0",
                ),
                name,
            ))
            .unwrap(),
        )
    };
    let (check, notes) = media_check_reply(&reply("media-check.reply.json"), &both()).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let video = &check.kinds[&MediaKind::Video];
    assert!(video.promises());
    let (status, notes) = status_reply(&reply("status.reply.json")).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let Sent::Read(rules) = status.media else {
        panic!("missing reported allowances")
    };
    assert!(rules.complete());
    assert_eq!(rules.items.len(), 6);
    assert_eq!(rules.items[0], video.limits[0]);
    assert_eq!(
        video.limits[0],
        agent_videos(
            Some(START),
            Balance::Counted(Counted {
                priced_nanos: 0,
                held_nanos: 1_680_000_000 + 200_000_000,
                estimated_nanos: 0,
                spent_nanos: 1_880_000_000,
                remaining_nanos: 120_000_000,
            })
        )
    );
}

#[test]
fn a_one_off_in_the_check_reads_its_own_start() {
    use super::super::samples::{MEDIA_WITH_START, published};
    use crate::wire::spend_limits::status_reply;

    // Both service reads describe the same allowance and its start. Older
    // replies omit that start; their amounts must remain unavailable.
    let reply =
        |name| wrapped(&serde_json::from_slice(&published(MEDIA_WITH_START, name)).unwrap());
    let (check, notes) = media_check_reply(&reply("media-check.reply.json"), &both()).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let video = &check.kinds[&MediaKind::Video];
    assert_eq!(
        video.limits,
        [agent_videos(Some(START), video_counted()), project_media()]
    );
    assert!(video.promises());
    let (status, notes) = status_reply(&reply("status.reply.json")).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    let Sent::Read(rules) = status.media else {
        panic!("the status must include the same video allowance");
    };
    assert!(rules.complete());
    assert_eq!(rules.items[0], video.limits[0]);
    let (check, notes) = read_check(|body| {
        body["media"]["video"]["limits"][0]["since_ms"] = json!("soon");
    });
    let video = &check.kinds[&MediaKind::Video];
    assert_eq!(video.limits[0], agent_videos(None, Balance::NoStart));
    assert_eq!(video.doubts, doubts(&[Doubt::NoStart]));
    assert_eq!(notes, ["video limit 0: invalid since_ms"]);
}

#[test]
fn only_an_explicit_default_says_default() {
    let (check, notes) = check_with("default-ask.media-check.reply.json", &asked(None), |_| {});
    assert!(notes.is_empty(), "{notes:?}");
    for kind in MediaKind::ALL {
        let answer = &check.kinds[&kind];
        assert_eq!(
            answer,
            &KindCheck {
                mode: CheckMode::Ask,
                selected: Selected::Default,
                limits: Vec::new(),
                doubts: BTreeSet::new(),
            },
            "{kind:?}"
        );
        assert!(answer.promises());
    }
    assert_eq!(
        check.ordinary,
        Sent::Read(Listed {
            items: Vec::new(),
            dropped: 0
        })
    );
    assert_eq!(check.workspace_id, None);
    let (check, notes) = check_with("rule-ask.media-check.reply.json", &asked(None), |_| {});
    assert!(notes.is_empty(), "{notes:?}");
    // An ask rule has no allowance, so it needs no row among the limits.
    assert_eq!(
        check.kinds[&MediaKind::Video],
        KindCheck {
            mode: CheckMode::Ask,
            selected: Selected::Rule("video-review".into()),
            limits: Vec::new(),
            doubts: BTreeSet::new(),
        }
    );
    assert_eq!(check.kinds[&MediaKind::Image].selected, Selected::Default);
    // Neither a rule nor a default, or both, names nothing.
    let (check, _) = check_with("default-ask.media-check.reply.json", &asked(None), |body| {
        remove(&mut body["media"]["speech"], "default");
        body["media"]["music"]["default"] = json!(false);
    });
    for kind in [MediaKind::Speech, MediaKind::Music] {
        assert_eq!(check.kinds[&kind].selected, Selected::Unnamed, "{kind:?}");
        assert_eq!(check.kinds[&kind].doubts, doubts(&[Doubt::Unselected]));
    }
    let (check, _) = read_check(|body| body["media"]["image"]["default"] = json!(true));
    let image = &check.kinds[&MediaKind::Image];
    assert_eq!(image.selected, Selected::Unnamed);
    assert_eq!(
        image.doubts,
        doubts(&[Doubt::MissingSelected, Doubt::Unselected])
    );
}

#[test]
fn a_limit_for_someone_else_or_outside_its_covers_promises_nothing() {
    // Another Alfonso: the one-off is the checked Alfonso's, not its own.
    let other = CheckParams::new("other-agent", Some("example-project")).unwrap();
    let (check, _) = check_with("media-check.reply.json", &other, |_| {});
    assert!(
        check.kinds[&MediaKind::Video]
            .doubts
            .contains(&Doubt::ForeignTarget)
    );
    assert!(check.kinds[&MediaKind::Image].promises());
    // No project, or another one: the project's allowance is someone
    // else's under every kind.
    for project in [None, Some("other-project")] {
        let (check, _) = check_with("media-check.reply.json", &asked(project), |_| {});
        for kind in MediaKind::ALL {
            assert!(
                check.kinds[&kind].doubts.contains(&Doubt::ForeignTarget),
                "{project:?} {kind:?}"
            );
        }
    }
    // Without the workspace named, its limit can't be confirmed as this
    // project's.
    let (check, notes) = read_check(|body| remove(body, "workspace_id"));
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(
        check.kinds[&MediaKind::Image].doubts,
        doubts(&[Doubt::ForeignTarget])
    );
    let (check, notes) = read_check(|body| body["workspace_id"] = json!(5));
    assert_eq!(check.workspace_id, None);
    assert_eq!(
        notes,
        ["cannot read the workspace: workspace_id is not a word"]
    );
    assert_eq!(
        check.kinds[&MediaKind::Image].doubts,
        doubts(&[Doubt::ForeignTarget])
    );
    // A limit that doesn't cover the kind it is listed under.
    let (check, _) = read_check(|body| {
        body["media"]["image"]["limits"][1]["covers"] = json!("video");
    });
    assert_eq!(
        check.kinds[&MediaKind::Image].doubts,
        doubts(&[Doubt::OutsideCovers])
    );
}

#[test]
fn a_selected_rule_missing_from_the_limits_or_divergent_copies_promise_nothing() {
    let (check, _) = read_check(|body| {
        body["media"]["video"]["rule_id"] = json!("project-videos");
        body["media"]["video"]["limits"][0]["since_ms"] = json!(START);
    });
    assert_eq!(
        check.kinds[&MediaKind::Video].doubts,
        doubts(&[Doubt::MissingSelected])
    );
    // Within a limit, only a rule decides: a default can't.
    let (check, _) = read_check(|body| {
        let music = &mut body["media"]["music"];
        remove(music, "rule_id");
        music["default"] = json!(true);
    });
    let music = &check.kinds[&MediaKind::Music];
    assert_eq!(music.selected, Selected::Default);
    assert_eq!(music.doubts, doubts(&[Doubt::MissingSelected]));
    // One copy of the shared project allowance reports more held than the
    // others. Each copy adds up on its own, yet they can't all be right,
    // so no kind holding a copy promises anything.
    let (check, notes) = read_check(|body| {
        let copy = &mut body["media"]["music"]["limits"][0];
        copy["held_nanos"] = json!(1_700_000_000u64);
        copy["spent_nanos"] = json!(1_700_000_000u64);
        copy["remaining_nanos"] = json!(1_300_000_000u64);
    });
    assert!(notes.is_empty(), "{notes:?}");
    for kind in MediaKind::ALL {
        assert!(
            check.kinds[&kind].doubts.contains(&Doubt::Divergent),
            "{kind:?}"
        );
    }
}

#[test]
fn a_kind_this_app_cannot_read_is_dropped_and_the_others_stand() {
    let (whole, _) = read_check(|_| {});
    type Change = fn(&mut Value);
    let cases: [(Change, &str); 8] = [
        (
            |media| media["image"] = json!("ask"),
            "cannot read the image answer: not an object",
        ),
        (
            |media| media["image"]["mode"] = json!("refuse"),
            "cannot read the image answer: a mode this app doesn’t know",
        ),
        (
            |media| media["image"]["mode"] = json!({"limit": 3, "period": "month"}),
            "cannot read the image answer: mode is in the settings’ form, not a report’s",
        ),
        (
            |media| remove(&mut media["image"], "mode"),
            "cannot read the image answer: no mode",
        ),
        (
            |media| media["image"]["default"] = json!("yes"),
            "cannot read the image answer: default is not true or false",
        ),
        (
            |media| media["image"]["rule_id"] = json!(7),
            "cannot read the image answer: rule_id is not a word",
        ),
        (
            |media| remove(&mut media["image"], "limits"),
            "cannot read the image answer: no list of limits",
        ),
        (
            |media| media["image"]["limits"] = json!(null),
            "cannot read the image answer: no list of limits",
        ),
    ];
    for (change, why) in cases {
        let (check, notes) = read_check(|body| change(&mut body["media"]));
        assert_eq!(notes, [why]);
        assert_eq!(check.dropped_kinds, 1, "{why}");
        let mut others = whole.kinds.clone();
        others.remove(&MediaKind::Image);
        assert_eq!(check.kinds, others, "{why}");
    }
    // A kind this app has no word for, the status's word for every kind
    // among them, is not made into one it knows.
    for word in ["3d", "media", "all"] {
        let (check, notes) = read_check(|body| {
            let copy = body["media"]["image"].clone();
            body["media"][word] = copy;
        });
        assert_eq!(check.dropped_kinds, 1, "{word}");
        assert_eq!(check.kinds, whole.kinds, "{word}");
        assert_eq!(notes.len(), 1, "{word}");
        assert!(
            notes[0].ends_with(": a kind this app doesn’t know"),
            "{notes:?}"
        );
    }
}

#[test]
fn a_limit_this_app_cannot_read_or_whose_figures_disagree_leaves_the_kind_incomplete() {
    let image = |change: fn(&mut Value)| {
        let (check, notes) = read_check(|body| change(&mut body["media"]["image"]["limits"][1]));
        (check.kinds[&MediaKind::Image].clone(), notes)
    };
    for (change, why) in [
        (
            (|row| row["covers"] = json!("3d")) as fn(&mut Value),
            "a covers this app doesn’t know",
        ),
        (|row| row["mode"] = json!("ask"), "an ask rule among limits"),
        (
            |row| row["covers"] = json!("all"),
            "covers is in the settings’ form, not a report’s",
        ),
        (
            |row| row["limit_nanos"] = json!(-6),
            "limit_nanos is not a whole amount",
        ),
    ] {
        let (answer, notes) = image(change);
        assert_eq!(answer.limits, [project_media()], "{why}");
        assert_eq!(answer.doubts, doubts(&[Doubt::Incomplete]), "{why}");
        assert_eq!(notes, [format!("cannot read image limit 1: {why}")]);
    }
    for (change, why) in [
        (
            (|row| row["remaining_nanos"] = json!(1)) as fn(&mut Value),
            "remaining_nanos is not the limit less what was spent",
        ),
        (
            |row| row["spent_nanos"] = json!(1),
            "spent_nanos is not priced, held and estimated together",
        ),
        (
            |row| {
                row["priced_nanos"] = json!(u64::MAX);
                row["held_nanos"] = json!(1);
            },
            "its figures overflow",
        ),
        (|row| remove(row, "estimated_nanos"), "a figure is missing"),
    ] {
        let (answer, notes) = image(change);
        let mut withheld = workspace_images();
        let RuleMode::Limit(allowance) = &mut withheld.mode else {
            unreachable!()
        };
        allowance.balance = Balance::Unreconciled;
        assert_eq!(answer.limits, [project_media(), withheld], "{why}");
        assert_eq!(answer.doubts, doubts(&[Doubt::Incomplete]), "{why}");
        assert_eq!(
            notes,
            [format!("image limit 1: {why}; its amounts are withheld")]
        );
    }
    // The same rule twice under one kind: neither copy is the rule.
    let (check, notes) = read_check(|body| {
        body["media"]["video"]["limits"][1]["rule_id"] = json!("agent-videos");
    });
    let video = &check.kinds[&MediaKind::Video];
    assert!(video.limits.is_empty());
    assert_eq!(
        video.doubts,
        doubts(&[Doubt::MissingSelected, Doubt::Incomplete])
    );
    assert_eq!(
        notes,
        [
            "cannot read video limit 0: it repeats another row’s rule_id",
            "cannot read video limit 1: it repeats another row’s rule_id",
        ]
    );
}

#[test]
fn ordinary_limits_are_read_apart_and_checked_the_same_way() {
    let first = |check: &MediaCheck| ordinary_rows(check).items[0].clone();
    // A remaining amount that disagrees withholds the amounts and keeps the
    // terms.
    let (check, notes) =
        read_check(|body| body["ordinary_limits"][0]["remaining_nanos"] = json!(1));
    let row = first(&check);
    assert_eq!(row.allowance.balance, Balance::Unreconciled);
    assert_eq!(row.allowance.limit_nanos, 100_000_000_000);
    assert_eq!(row.allowance.resets_at_ms, Some(MONTH_ENDS));
    assert_eq!(
        notes,
        [
            "ordinary limit 0: remaining_nanos is not the limit less what was spent; its amounts are withheld"
        ]
    );
    // A spent amount that agrees reads as one left out does.
    let (whole, _) = read_check(|_| {});
    let (check, notes) = read_check(|body| {
        body["ordinary_limits"][0]["spent_nanos"] = json!(1_680_000_000u64);
    });
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(check.ordinary, whole.ordinary);
    // An Alfonso's limit for another Alfonso is someone else's.
    let (check, _) = read_check(|body| {
        let row = &mut body["ordinary_limits"][0];
        row["scope"] = json!("alfonso");
        row["id"] = json!("other-agent");
    });
    assert!(first(&check).foreign);
    let (check, _) = read_check(|body| {
        let row = &mut body["ordinary_limits"][0];
        row["scope"] = json!("project");
        row["id"] = json!("example-project");
    });
    assert_eq!(
        first(&check).scope,
        OrdinaryScope::Project("example-project".into())
    );
    assert!(!first(&check).foreign);
    type Change = fn(&mut Value);
    let cases: [(Change, &str); 6] = [
        (
            |row| row["rule_id"] = json!("project-media"),
            "a media rule, not an ordinary limit",
        ),
        (
            |row| row["period"] = json!("once"),
            "a period this app doesn’t know",
        ),
        (
            |row| row["scope"] = json!("workspace"),
            "a scope this app doesn’t know",
        ),
        (
            |row| row["id"] = json!("example-agent"),
            "an overall limit names a target",
        ),
        (|row| remove(row, "limit_nanos"), "no limit_nanos"),
        (
            |row| row["limit_nanos"] = json!(1_000_000_000_000_001u64),
            "limit_nanos is more than a limit can be",
        ),
    ];
    for (change, why) in cases {
        let (check, notes) = read_check(|body| change(&mut body["ordinary_limits"][0]));
        assert_eq!(
            check.ordinary,
            Sent::Read(Listed {
                items: Vec::new(),
                dropped: 1
            }),
            "{why}"
        );
        assert_eq!(notes, [format!("cannot read ordinary limit 0: {why}")]);
    }
    // Two rows for one scope and period can't both be the limit.
    let (check, notes) = read_check(|body| {
        let rows = body["ordinary_limits"].as_array_mut().unwrap();
        rows.push(rows[0].clone());
    });
    assert_eq!(
        check.ordinary,
        Sent::Read(Listed {
            items: Vec::new(),
            dropped: 2
        })
    );
    assert_eq!(notes.len(), 2, "{notes:?}");
    // Left out, the list is unknown; sent as anything but a list, it can't
    // be read. Neither is a list with no limits.
    let (check, notes) = read_check(|body| remove(body, "ordinary_limits"));
    assert_eq!(check.ordinary, Sent::Absent);
    assert!(notes.is_empty(), "{notes:?}");
    let (check, notes) = read_check(|body| body["ordinary_limits"] = json!(null));
    assert_eq!(check.ordinary, Sent::Unreadable);
    assert_eq!(notes, ["cannot read ordinary_limits: not a list"]);
    // The media answers stand apart from the ordinary limits either way.
    assert_eq!(check.kinds, whole.kinds);
}

#[test]
fn a_check_must_come_wrapped_and_carry_its_media_answers() {
    let body = media_body("media-check.reply.json");
    // As the samples are, bare: not a reply the daemon sends, so refused
    // rather than guessed at.
    assert!(media_check_reply(&serde_json::to_vec(&body).unwrap(), &both()).is_err());
    for media in [None, Some(json!(null)), Some(json!([])), Some(json!("ask"))] {
        let mut body = body.clone();
        match &media {
            Some(media) => body["media"] = media.clone(),
            None => remove(&mut body, "media"),
        }
        assert!(
            media_check_reply(&wrapped(&body), &both()).is_err(),
            "{media:?}"
        );
    }
    assert!(media_check_reply(&wrapped(&json!([])), &both()).is_err());
}

#[test]
fn check_diagnostics_name_kinds_rows_and_members_never_ids_words_or_amounts() {
    let (_, notes) = read_check(|body| {
        body["media"]["secret-kind"] = json!({});
        body["media"]["image"]["limits"][1]["scope"] = json!("secret-scope");
        body["media"]["video"]["limits"][0]["since_ms"] = json!("secret-start");
        body["media"]["music"]["limits"][0]["remaining_nanos"] = json!(987_654_321u64);
        body["media"]["speech"]["mode"] = json!("secret-mode");
        body["ordinary_limits"][0]["scope"] = json!("secret-scope");
        body["workspace_id"] = json!(["secret-workspace"]);
    });
    assert_eq!(notes.len(), 7, "{notes:?}");
    for note in &notes {
        for secret in [
            "secret",
            "example",
            "project-media",
            "agent-videos",
            "987",
            "1680",
        ] {
            assert!(!note.contains(secret), "{note}");
        }
    }
}
