//! `phone.json`: the same CTO review on a paired phone's route, read, its
//! script read, applied with the phone's confirmation, its status read by
//! the request key, the installed list after it, then an update of
//! board-tidy prepared and compared.

use super::cto_pair::assert_cto;
use super::*;

#[test]
fn checked_phone_and_desktop_methods_keep_the_same_handles_but_different_authority() {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("catalog-review-v2/phone-checked.json")).unwrap();
    assert_eq!(rows.len(), 18);
    let response = |i: usize| {
        assert_eq!(rows[i]["outcome"], "response");
        Ok(rows[i]["reply_bytes"].as_str().unwrap().as_bytes().to_vec())
    };
    let failure = |i: usize, code: &str| {
        assert_eq!(rows[i]["outcome"], "error");
        let error: Value = serde_json::from_str(rows[i]["reply_bytes"].as_str().unwrap()).unwrap();
        assert_eq!(error["code"], code);
        let result = Err(CallError::Module(serde_json::from_value(error).unwrap()));
        assert_eq!(refused("phone", apply_reply(result)).code(), Code::of(code));
    };
    let request = |i: usize| rows[i]["request_bytes"].as_str().unwrap();
    for (i, key, generation) in [
        (0, "phone-install", 7),
        (6, "phone-update", 8),
        (9, "phone-approve-here", 8),
    ] {
        let review = prepared(key, response(i));
        let name = "@example/hello-skill";
        let version = if i == 0 { "1.0.0" } else { "2.0.0" };
        let change = match i {
            0 => Change::Add { name, version },
            6 => Change::Update { name, version },
            9 => Change::ApproveHere { name, version },
            _ => unreachable!(),
        };
        assert_eq!(prepare(change, None).body(), request(i).as_bytes());
        assert_eq!(review.subject.kind, "skill");
        assert_eq!(review.subject.name, name);
        assert_eq!(review.subject.version, version);
        let [row] = review.packages.as_slice() else {
            panic!("expected one skill")
        };
        assert_eq!(row.kind, review.subject.kind);
        assert_eq!(row.name, name);
        assert_eq!(row.version, version);
        if i == 6 {
            assert_eq!(row.from_version.as_deref(), Some("1.0.0"));
        }
        let built = apply(&review.review_id, &review.review_digest, key, None);
        assert_eq!(built.body(), request(i + 1).as_bytes());
        assert_eq!(
            built.body(),
            desktop_bytes("phone-apply", request(i + 2)).as_bytes()
        );
        failure(i + 1, "use_review_apply_checked");
        assert_eq!(
            read(key, apply_reply(response(i + 2))).generation,
            generation
        );
    }
    let remove: Value = serde_json::from_slice(&response(3).unwrap()).unwrap();
    assert!(remove["result"]["change"]["remove"].is_object());
    assert_eq!(request(4), desktop_bytes("phone-apply", request(5)));
    for i in [4, 7] {
        let body: Value = serde_json::from_str(request(i)).unwrap();
        assert_eq!(body["params"]["request_key"], "phone-update");
        assert_eq!(
            body["params"]["review_id"] == remove["result"]["review_id"],
            i == 4
        );
    }
    failure(4, "use_review_apply_checked");
    failure(5, "invalid_params");
    for i in [12, 17] {
        assert_eq!(request(i).as_bytes(), status("phone-approve-here").body());
        assert_eq!(
            read("status", status_reply(response(i))),
            Status::Applied { generation: 8 }
        );
    }
    assert_eq!(request(13), request(11));
    assert_eq!(response(13).unwrap(), response(11).unwrap());
    assert_eq!(request(14), request(10));
    failure(14, "use_review_apply_checked");
    assert_eq!(request(15), request(10));
    assert_eq!(request(16), request(11));
    failure(15, "review_unknown");
    failure(16, "review_unknown");
}

#[test]
fn the_phone_route_replays_the_same_review_and_an_update() {
    let recording = recording(
        "phone.json",
        fixture!("catalog-review-v2/phone.json"),
        &[
            ("phone-prepare-cto", Use::Built),
            ("phone-get", Use::Built),
            ("phone-source-first-chunk", Use::Built),
            ("phone-source-last-chunk", Use::Built),
            ("phone-apply-cto", Use::Built),
            ("phone-status-by-key", Use::Built),
            ("phone-installed", Use::Built),
            ("phone-prepare-board-tidy-update", Use::Built),
            ("phone-compare-board-tidy-update", Use::Built),
        ],
    );
    let review = prepared(
        "phone-prepare-cto",
        recording.sent(
            "phone-prepare-cto",
            &prepare(
                Change::Add {
                    name: "@example/persona-cto",
                    version: "1.0.0",
                },
                None,
            ),
        ),
    );
    assert_cto(&review);
    let again = read(
        "phone-get",
        review_reply(
            Op::CatalogReviewGet,
            recording.sent("phone-get", &get(&review.review_id)),
        ),
    );
    assert_eq!(again, review);
    let script = &review.sources[0].source_ref;
    let mut lengths = vec![];
    for (case, offset) in [
        ("phone-source-first-chunk", 0),
        ("phone-source-last-chunk", 16_384),
    ] {
        let chunk = read(
            case,
            source_reply(recording.sent(case, &source(&review.review_id, script, offset))),
        );
        lengths.push((chunk.offset, chunk.bytes.len()));
    }
    assert_eq!(lengths, [(0, 16_384), (16_384, 3_649)]);
    let applied = read(
        "phone-apply-cto",
        apply_reply(recording.sent(
            "phone-apply-cto",
            &apply(
                &review.review_id,
                &review.review_digest,
                "phone-cto-apply",
                None,
            ),
        )),
    );
    assert_eq!(applied.generation, 8);
    assert_eq!(
        read(
            "phone-status-by-key",
            status_reply(recording.sent("phone-status-by-key", &status("phone-cto-apply")))
        ),
        Status::Applied { generation: 8 }
    );

    // The phone's confirmation doesn't approve the new packages here: they
    // wait, naming no module.
    let Ok(bytes) = recording.sent(
        "phone-installed",
        &crate::wire::projects::kinds::installed(),
    ) else {
        panic!("phone-installed: a refusal");
    };
    let rows = super::super::readiness(&bytes).unwrap().rows;
    let here: Vec<_> = rows
        .iter()
        .map(|row| (row.name.as_str(), row.here.clone(), row.waiting_for.clone()))
        .collect();
    assert_eq!(
        here,
        [
            ("@example/flow-board-tidy", Here::Active, None),
            ("@example/flow-remind-at", Here::Waiting, Some(vec![])),
            ("@example/persona-cto", Here::Waiting, Some(vec![])),
        ]
    );

    let update = prepared(
        "phone-prepare-board-tidy-update",
        recording.sent(
            "phone-prepare-board-tidy-update",
            &prepare(
                Change::Update {
                    name: "@example/flow-board-tidy",
                    version: "2.0.0",
                },
                None,
            ),
        ),
    );
    assert_eq!(update.review_id.as_str(), "<review-2>");
    assert_eq!(update.review_digest.as_str(), "<review-digest-2>");
    let [tidy] = update.packages.as_slice() else {
        panic!("one package: {:?}", update.packages);
    };
    assert_eq!(
        (
            tidy.status.clone(),
            tidy.from_version.as_deref(),
            tidy.version.as_str(),
            tidy.parents.as_slice()
        ),
        (
            PackageStatus::Updated,
            Some("1.0.0"),
            "2.0.0",
            ["@example/persona-cto".to_owned()].as_slice()
        )
    );
    let rows = &update
        .update
        .as_ref()
        .expect("an update review's archives")
        .rows;
    assert_eq!(rows.len(), 1);
    let comparison = read(
        "phone-compare-board-tidy-update",
        compare_reply(recording.sent(
            "phone-compare-board-tidy-update",
            &compare(&update.review_id, &rows[0].package),
        )),
    );
    let files: Vec<_> = comparison
        .diff
        .iter()
        .map(|file| {
            (
                file.path.as_str(),
                file.change.clone(),
                file.old_size,
                file.new_size,
            )
        })
        .collect();
    assert_eq!(files[0], ("README.md", DiffChange::Added, None, Some(37)));
    assert_eq!(files[1].1, DiffChange::Changed);
    assert_eq!(
        comparison.diff[0].text_diff.as_deref(),
        Some(
            "--- /dev/null\n+++ b/README.md\n@@ -0,0 +1,1 @@\n+Board tidy archives completed cards.\n"
        )
    );
    assert_eq!(comparison.diff[0].old_sha256, None);
    assert!(!comparison.truncated);
    assert_eq!((comparison.used_by.len(), comparison.used_by_total), (0, 0));
    recording.done();
}
