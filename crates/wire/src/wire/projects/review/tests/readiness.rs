//! The installed list's readiness, from `fixtures/catalog-installed-v1/`.
//! Each fact is read as sent: a missing `here` is not `unknown`, and a
//! missing `waiting_for` is not an empty one.

use super::*;
use crate::wire::projects::kinds::ApprovalHere;
use crate::wire::projects::kinds::installed;
use serde_json::json;

#[test]
fn both_inventory_readers_keep_every_published_version() {
    let mut total = 0;
    for (recording, counts) in [
        (
            fixture!("catalog-installed-v1/approval-here.json"),
            &[2, 2, 2, 2][..],
        ),
        (
            fixture!("catalog-installed-v1/structure.json"),
            &[4, 4, 5, 5][..],
        ),
        (fixture!("catalog-installed-v1/titles.json"), &[3, 3][..]),
    ] {
        let cases: Vec<Value> = serde_json::from_str(recording).unwrap();
        assert_eq!(cases.len(), counts.len());
        for (case, &count) in cases.iter().zip(counts) {
            let reply = &case["reply"];
            let expected = reply["result"]["packages"].as_array().unwrap();
            let bytes = serde_json::to_vec(reply).unwrap();
            let list = crate::wire::projects::kinds::installed_reply(&bytes).unwrap();
            let local = readiness(&bytes).unwrap().rows;
            assert_eq!(expected.len(), count);
            assert_eq!(list.len(), count);
            assert_eq!(local.len(), count);
            for ((browse, ready), raw) in list.iter().zip(&local).zip(expected) {
                assert_eq!(browse.name, raw["name"]);
                assert_eq!(browse.version, raw["version"]);
                assert_eq!(ready.name, browse.name);
                assert_eq!(ready.version, browse.version);
                assert_eq!(ready.pinned, raw["pinned"].as_bool());
                assert_eq!(ready.selection, browse.selection);
                assert_eq!(ready.selection.selected, raw["selected"].as_bool());
                let parents = raw
                    .get("required_by")
                    .map(|list| serde_json::from_value::<Vec<String>>(list.clone()).unwrap());
                assert_eq!(ready.selection.required_by, parents);
                let approval = raw.get("approval_here").map(|marker| {
                    assert_eq!(marker, "needed");
                    ApprovalHere::Needed
                });
                assert_eq!(ready.selection.approval_here, approval);
            }
            total += count;
        }
    }
    assert_eq!(total, 32);
}

#[test]
fn update_checks_preserve_installed_versions_and_watch_cursors() {
    use crate::wire::projects::installed_watch::{Notice, notice};
    use crate::wire::projects::kinds::installed_reply;

    for (sample, expected, frames) in [
        (
            fixture!("catalog-installed-v1/update-available.json"),
            &[8, 8, 8, 8][..],
            4,
        ),
        (
            fixture!("catalog-installed-v1/update-check.json"),
            &[1, 1, 2, 2, 5][..],
            2,
        ),
    ] {
        let rows: Vec<Value> = serde_json::from_str(sample).unwrap();
        let mut counts = Vec::new();
        let mut events = 0;
        for row in rows {
            match row["op"].as_str().unwrap() {
                "catalog.installed" => {
                    let bytes = serde_json::to_vec(&row["reply"]).unwrap();
                    let list = installed_reply(&bytes).unwrap();
                    let local = readiness(&bytes).unwrap().rows;
                    let raw = row["reply"]["result"]["packages"].as_array().unwrap();
                    assert_eq!((list.len(), local.len()), (raw.len(), raw.len()));
                    for ((shown, here), sent) in list.iter().zip(&local).zip(raw) {
                        assert_eq!(shown.name, sent["name"]);
                        assert_eq!(shown.version, sent["version"]);
                        assert_eq!(here.name, shown.name);
                        assert_eq!(here.version, shown.version);
                        assert_eq!(here.selection, shown.selection);
                    }
                    counts.push(list.len());
                }
                "catalog.installed_watch" => {
                    for frame in row["frames"].as_array().unwrap() {
                        let Notice::Resync { cursor } =
                            notice(&serde_json::to_vec(&frame["body"]).unwrap()).unwrap();
                        assert_eq!(cursor.seq, events);
                        assert_eq!(cursor.incarnation, "0123456789abcdef");
                        events += 1;
                    }
                }
                // This guard is for the inventory consumers, not the action starting a check.
                "catalog.check_updates" => (),
                other => panic!("unexpected operation {other}"),
            }
        }
        assert_eq!(counts, expected);
        assert_eq!(events, frames);
    }
}

#[test]
fn a_review_names_only_the_releases_that_need_approval_on_its_target() {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("catalog-review-v2/approve-here.json")).unwrap();
    assert_eq!(rows.len(), 26);
    // The last six exchanges follow one release on two computers through a lost reply.
    let (reviews, paired) = rows.split_at(20);
    check_paired_approval(paired);
    let mut counts = [0; 4];
    for row in reviews {
        let name = row["case"].as_str().unwrap();
        let request: Value = serde_json::from_str(row["request_bytes"].as_str().unwrap()).unwrap();
        let response = row["reply_bytes"].as_str().unwrap();
        let ok = row["outcome"] == "response";
        let result = if ok {
            Ok(response.as_bytes().to_vec())
        } else {
            Err(CallError::Module(serde_json::from_str(response).unwrap()))
        };
        match request["method"].as_str().unwrap() {
            "catalog.installed" => {
                let rows = readiness(&result.unwrap()).unwrap().rows;
                // Approving the shared flow clears it for both roots, not
                // the unrelated skill's own outstanding approval.
                let markers = rows
                    .iter()
                    .map(|r| (r.name.as_str(), r.selection.approval_here))
                    .collect::<Vec<_>>();
                let expected = if name == "inventory-after-dependency-only-approval" {
                    vec![
                        ("@example/flow-board-tidy", None),
                        ("@example/persona-cto", None),
                        ("@example/persona-second-root", None),
                    ]
                } else {
                    assert_eq!(name, "second-root-after-shared-approval");
                    vec![
                        ("@cortexkit/alpha-skill", None),
                        ("@example/flow-board-tidy", None),
                        ("@example/hello-skill", Some(ApprovalHere::Needed)),
                        ("@example/persona-cto", None),
                        ("@example/persona-second-root", None),
                    ]
                };
                assert_eq!(markers, expected);
                counts[0] += 1;
            }
            "catalog.review_prepare" if ok => {
                let review = prepared(name, result);
                let expected = &request["params"]["change"]["approve_here"];
                assert_eq!(
                    review.change,
                    ReviewedChange::ApproveHere {
                        name: expected["name"].as_str().unwrap().into(),
                        version: expected["version"].as_str().unwrap().into(),
                    }
                );
                let marked: Vec<_> = review
                    .packages
                    .iter()
                    .filter(|p| p.approval_here == Some(ApprovalHere::Needed))
                    .map(|p| p.name.as_str())
                    .collect();
                assert!(review.needs.is_empty() && review.picks.is_none());
                if name == "prepare-dependency-only" {
                    assert_eq!(review.subject.name, "@example/flow-board-tidy");
                    assert_eq!(review.packages.len(), 1);
                    assert_eq!(
                        review.packages[0].parents,
                        ["@example/persona-cto", "@example/persona-second-root"]
                    );
                }
                assert_eq!(
                    marked,
                    [match name {
                        "prepare-before-selection-change"
                        | "phone-prepare-before-release-change"
                        | "remote-desktop-prepare" => "@example/hello-skill",
                        "phone-prepare"
                        | "prepare-second-approved-root"
                        | "prepare-dependency-only" => "@example/flow-board-tidy",
                        _ => panic!("unexpected review {name}"),
                    }]
                );
                counts[1] += 1;
            }
            "catalog.review_apply" | "catalog.review_apply_checked" if ok => {
                read(name, apply_reply(result));
                counts[2] += 1;
            }
            method @ ("catalog.review_prepare"
            | "catalog.review_apply"
            | "catalog.review_apply_checked") => {
                let refusal = if method == "catalog.review_prepare" {
                    refused(name, review_reply(Op::CatalogReviewPrepare, result))
                } else {
                    refused(name, apply_reply(result))
                };
                let error: Value = serde_json::from_str(response).unwrap();
                let code = Code::of(error["code"].as_str().unwrap());
                if error["code"] == "caller_forbidden" {
                    assert!(matches!(name, "unpaired-prepare" | "unpaired-apply"));
                    assert!(error["detail"].is_null(), "{name}");
                    assert_eq!(code, Code::CallerForbidden { local_only: false }, "{name}");
                }
                assert_eq!(refusal.code(), code, "{name}");
                counts[3] += 1;
            }
            other => panic!("unexpected {other}"),
        }
    }
    assert_eq!(counts, [2, 6, 4, 8]);
}

fn check_paired_approval(rows: &[Value]) {
    let [other, before, opened, lost, checked, after] = rows else {
        panic!("missing paired approval exchanges");
    };
    for (row, name, marker) in [
        (other, "other-computer-already-approved", None),
        (
            before,
            "target-computer-still-needs-approval",
            Some(ApprovalHere::Needed),
        ),
        (after, "target-computer-now-approved", None),
    ] {
        assert_eq!(row["case"], name);
        assert_eq!(row["outcome"], "response");
        assert_eq!(
            row["request_bytes"].as_str().unwrap().as_bytes(),
            installed().body()
        );
        let rows = readiness(row["reply_bytes"].as_str().unwrap().as_bytes())
            .unwrap()
            .rows;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "@example/hello-skill");
        assert_eq!(rows[0].version, "1.0.0");
        assert_eq!(rows[0].selection.approval_here, marker);
    }
    let reply = |row: &Value, name: &str| {
        assert_eq!(row["case"], name);
        assert_eq!(row["outcome"], "response");
        Ok(row["reply_bytes"].as_str().unwrap().as_bytes().to_vec())
    };
    let review = prepared(
        "phone-prepare-on-target",
        reply(opened, "phone-prepare-on-target"),
    );
    assert_eq!(
        review.change,
        ReviewedChange::ApproveHere {
            name: "@example/hello-skill".into(),
            version: "1.0.0".into()
        }
    );
    let key = "target-approval-lost-reply";
    let request = apply(&review.review_id, &review.review_digest, key, None);
    assert_eq!(
        request.body(),
        desktop_bytes(
            "target-apply-reply-lost",
            lost["request_bytes"].as_str().unwrap()
        )
        .as_bytes()
    );
    let saved = read(
        "target-apply-reply-lost",
        apply_reply(reply(lost, "target-apply-reply-lost")),
    );
    assert_eq!(saved.generation, 7);
    assert_eq!(
        status(key).body(),
        checked["request_bytes"].as_str().unwrap().as_bytes()
    );
    assert_eq!(
        read(
            "phone-check-lost-apply",
            status_reply(reply(checked, "phone-check-lost-apply"))
        ),
        Status::Applied {
            generation: saved.generation
        }
    );
}

#[test]
fn an_ambiguous_local_approval_is_not_a_review_or_a_replacement() {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("catalog-review-v2/approve-here.json")).unwrap();
    let row = rows.iter().find(|r| r["case"] == "phone-prepare").unwrap();
    let sample: Value = serde_json::from_str(row["reply_bytes"].as_str().unwrap()).unwrap();
    for (path, value) in [
        ("/result/packages/0/approval_here", json!(null)),
        ("/result/packages/0/approval_here", json!("later")),
        ("/result/packages/1/status", json!("added")),
        (
            "/result/change",
            json!({"add":{"name":"@example/persona-cto","version":"1.0.0"}}),
        ),
    ] {
        let mut reply = sample.clone();
        *reply.pointer_mut(path).unwrap() = value;
        assert!(
            body::review(&serde_json::to_vec(&reply).unwrap()).is_err(),
            "{path}"
        );
        assert!(
            body::review_value(reply["result"].clone()).is_err(),
            "{path}"
        );
    }
    let mut no_mark = sample["result"].clone();
    no_mark["packages"][0]
        .as_object_mut()
        .unwrap()
        .remove("approval_here")
        .unwrap();
    assert!(body::review_value(no_mark).is_err());
}

type Facts = (String, String, Option<bool>, Here, Option<Vec<String>>);

fn facts_of(rows: &[InstalledRow]) -> Vec<Facts> {
    rows.iter()
        .map(|row| {
            (
                row.name.clone(),
                row.version.clone(),
                row.pinned,
                row.here.clone(),
                row.waiting_for.clone(),
            )
        })
        .collect()
}

fn row(name: &str, version: &str, pinned: bool, here: Here, waiting_for: Option<&[&str]>) -> Facts {
    (
        name.to_owned(),
        version.to_owned(),
        Some(pinned),
        here,
        waiting_for.map(|modules| modules.iter().map(|one| (*one).to_owned()).collect()),
    )
}

#[test]
fn every_recorded_readiness_reads_without_a_stand_in() {
    let records: Vec<Value> =
        serde_json::from_str(fixture!("catalog-installed-v1/readiness.json")).unwrap();
    let flow = "@cortexkit/flow";
    let persona = "@cortexkit/persona";
    let expected = [
        vec![row(flow, "1.0.0", true, Here::Unknown, None)],
        vec![row(
            flow,
            "1.0.0",
            true,
            Here::Waiting,
            Some(&["automations"]),
        )],
        vec![
            row(flow, "1.0.0", false, Here::Active, None),
            row(flow, "2.0.0", true, Here::Waiting, Some(&[])),
        ],
        vec![
            row(flow, "1.0.0", false, Here::Active, None),
            row(flow, "2.0.0", true, Here::Waiting, Some(&["automations"])),
        ],
        vec![
            row(flow, "2.0.0", true, Here::Active, None),
            row(
                persona,
                "1.0.0",
                true,
                Here::Waiting,
                Some(&["automations", "basal"]),
            ),
        ],
        vec![
            row(flow, "1.0.0", true, Here::Skipped, None),
            row(persona, "1.0.0", true, Here::Active, None),
        ],
        vec![row(persona, "1.0.0", false, Here::Active, None)],
    ];
    assert_eq!(records.len(), expected.len());
    for (record, expected) in records.iter().zip(expected) {
        // The same read the Catalog pages send.
        let body: Value = serde_json::from_slice(&installed().body()).unwrap();
        assert_eq!(
            (&body["method"], &body["params"]),
            (&record["op"], &record["request"])
        );
        let bytes = serde_json::to_vec(&record["reply"]).unwrap();
        assert_eq!(facts_of(&readiness(&bytes).unwrap().rows), expected);
    }
}

#[test]
fn a_row_from_before_readiness_has_no_here_and_no_pin() {
    let records: Vec<Value> =
        serde_json::from_str(fixture!("catalog-installed-v1/mixed.json")).unwrap();
    let bytes = serde_json::to_vec(&records[0]["reply"]).unwrap();
    let rows = readiness(&bytes).unwrap().rows;
    assert_eq!(rows.len(), 3);
    for one in &rows {
        assert_eq!(
            (one.pinned, &one.here, &one.waiting_for),
            (None, &Here::Missing, &None),
            "{}",
            one.name
        );
    }
}

#[test]
fn a_readiness_word_the_recordings_dont_show_is_kept_and_a_broken_row_fails_the_read() {
    let reply = |row: Value| {
        serde_json::to_vec(&serde_json::json!({"result": {"packages": [row]}})).unwrap()
    };
    let rows = readiness(&reply(serde_json::json!({
        "kind": "flow", "name": "@example/flow", "version": "1.0.0",
        "pinned": true, "here": "paused",
    })))
    .unwrap()
    .rows;
    assert_eq!(rows[0].here, Here::Unrecognized("paused".into()));
    for broken in [
        serde_json::json!({"kind": "flow", "name": "@example/flow", "pinned": true, "here": "active"}),
        serde_json::json!({"kind": "flow", "name": "@example/flow", "version": "1.0.0", "here": 3}),
        serde_json::json!({"kind": "flow", "name": "@example/flow", "version": "1.0.0", "here": "waiting", "waiting_for": "basal"}),
    ] {
        assert!(
            matches!(
                readiness(&reply(broken.clone())),
                Err(Failure::Malformed(_))
            ),
            "{broken}"
        );
    }
}
