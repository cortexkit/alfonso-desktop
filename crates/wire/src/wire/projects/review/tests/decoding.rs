//! A review whose content isn't what the service's recorded replies
//! (`fixtures/catalog-review-v2/`) show: each part either reads as itself (a
//! word or a fact kind no recorded reply shows, kept for the review rules to
//! hold approval on) or fails the whole reply as malformed, as an
//! unrecorded member does in every object of the review. None is dropped or
//! read with a stand-in. Also the statuses and apply answers that aren't
//! exactly a recorded one, an Entorhinal without the methods, and a call
//! that got no answer.

use super::*;

/// The recorded CTO review's reply, to change one part of.
fn cto() -> Value {
    let rows: Value = serde_json::from_str(fixture!("catalog-review-v2/cto-pair.json")).unwrap();
    serde_json::from_str(rows[0]["reply_bytes"].as_str().unwrap()).unwrap()
}

/// The reply of the row `case` in the recording `text`.
fn sample(text: &str, case: &str) -> Value {
    let rows: Vec<Value> = serde_json::from_str(text).unwrap();
    let row = rows.iter().find(|row| row["case"] == case).unwrap();
    serde_json::from_str(row["reply_bytes"].as_str().unwrap()).unwrap()
}

fn decoded(reply: &Value) -> Reply<Review> {
    review_reply(Op::CatalogReviewGet, Ok(serde_json::to_vec(reply).unwrap()))
}

fn malformed(change: impl FnOnce(&mut Value)) -> bool {
    let mut reply = cto();
    change(&mut reply);
    matches!(decoded(&reply), Reply::Unreadable(Failure::Malformed(_)))
}

#[test]
fn flow_eligibility_does_not_change_the_review_presented_by_the_app() {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("catalog-flow-asks-v1/update-empty.json")).unwrap();
    assert_eq!(rows.len(), 4);
    let mut previous = None;
    for (row, (case, op)) in rows.iter().zip([
        ("prepare-with-asks", Op::CatalogReviewPrepare),
        ("get-with-asks", Op::CatalogReviewGet),
        ("prepare-without-asks", Op::CatalogReviewPrepare),
        ("get-without-asks", Op::CatalogReviewGet),
    ]) {
        assert_eq!(row["case"], case);
        let bytes = row["reply_bytes"].as_str().unwrap().as_bytes().to_vec();
        let review = read(case, review_reply(op, Ok(bytes)));
        assert!(review.complete);
        assert_eq!(review.subject.name, "@example/flow-watch");
        assert_eq!(review.sections.len(), 1);
        assert_eq!(facts(&review.sections[0]).len(), 1);
        assert_eq!(
            flow(&facts(&review.sections[0])[0]).title,
            "Catalog fixture"
        );
        assert_eq!(review.sources.len(), 1);
        if let Some(first) = &previous {
            assert_eq!(first, &review);
        }
        previous = Some(review);
    }
}

#[test]
fn the_flow_update_requires_the_registry_to_strip_internal_asks() {
    let update = sample(fixture!("catalog-review-v2/states.json"), "prepare-update");
    let original = read("unchanged", decoded(&update));
    assert!(original.complete);
    assert_eq!(original.subject.name, "@example/flow-board-tidy");
    for path in [
        "/result/sections/0/facts/0",
        "/result/sections/0/facts/0/flow",
    ] {
        let mut leaked = update.clone();
        let row = leaked.pointer_mut(path).unwrap().as_object_mut().unwrap();
        assert!(row.insert("asks".into(), Value::Bool(false)).is_none());
        assert!(matches!(
            decoded(&leaked),
            Reply::Unreadable(Failure::Malformed(_))
        ));
    }
}

#[test]
fn a_new_decision_member_cannot_disappear_into_an_unchanged_review() {
    let original = read("unchanged", decoded(&cto()));
    let mut missing = Vec::new();
    for path in [
        "/result",
        "/result/packages/0",
        "/result/sections/0",
        "/result/sections/1",
    ] {
        let mut reply = cto();
        reply.pointer_mut(path).expect("the recorded object")["unrecorded_choice"] =
            serde_json::json!({"required": true});
        if matches!(decoded(&reply), Reply::Read(review) if review == original) {
            missing.push(path);
        }
    }
    assert!(
        missing.is_empty(),
        "the extra decision vanished at {missing:?}"
    );
}

#[test]
fn a_contradictory_status_is_not_a_saved_choice() {
    let applied = serde_json::json!({"result":{"state":"applied","generation":5}});
    assert_eq!(
        status_of(applied.clone()),
        Status::Applied { generation: 5 }
    );
    let mut contradictory = applied;
    contradictory["result"]["code"] = "request_key_conflict".into();
    assert!(matches!(status_of(contradictory), Status::Malformed(_)));
}

#[test]
fn the_unchanged_sample_reads() {
    super::cto_pair::assert_cto(&read("cto", decoded(&cto())));
}

/// Every object of a review is read strictly, in an add review, an update
/// review and a proposal's review alike. Each unchanged sample reads, so
/// only the added member makes it malformed.
#[test]
fn a_member_the_recordings_dont_show_makes_any_part_of_a_review_malformed() {
    let update = sample(fixture!("catalog-review-v2/states.json"), "prepare-update");
    let proposal = sample(
        fixture!("catalog-review-v2/hire.json"),
        "app-reads-proposal-review",
    );
    let cto_paths: &[&str] = &[
        "/result",
        "/result/change/add",
        "/result/subject",
        "/result/packages/0",
        "/result/packages/2/publisher",
        "/result/sections/0",
        "/result/sections/1",
        "/result/sections/1/packages/0",
        "/result/sections/0/facts/0/flow",
        "/result/sections/0/facts/0/flow/source",
        "/result/sources/1",
    ];
    let update_paths: &[&str] = &[
        "/result/change/update",
        "/result/update",
        "/result/update/rows/0",
        "/result/update/rows/0/from",
        "/result/update/rows/0/to",
        "/result/sections/0/facts/0/flow/update",
    ];
    let proposal_paths: &[&str] = &["/result/requested_by"];
    for (reply, paths) in [
        (cto(), cto_paths),
        (update, update_paths),
        (proposal, proposal_paths),
    ] {
        assert!(matches!(decoded(&reply), Reply::Read(_)));
        for path in paths {
            let mut changed = reply.clone();
            changed.pointer_mut(path).expect("the recorded object")["unrecorded_choice"] =
                serde_json::json!({"required": true});
            assert!(
                matches!(decoded(&changed), Reply::Unreadable(Failure::Malformed(_))),
                "{path}"
            );
        }
    }
    // A changed review's detail and a replacement's are read the same way.
    let mut changed = cto()["result"].clone();
    changed["unrecorded_choice"] = serde_json::json!(true);
    let refusal = subc_protocol::ErrorBody {
        detail: Some(changed),
        ..subc_protocol::ErrorBody::new("review_changed", "changed")
    };
    assert!(matches!(
        Refusal::read(&refusal),
        Refusal::ReviewChanged(Err(Failure::Malformed(_)))
    ));
    let replaced = subc_protocol::ErrorBody {
        detail: Some(serde_json::json!({"review_id": "<review-2>", "also": "<review-3>"})),
        ..subc_protocol::ErrorBody::new("review_replaced", "replaced")
    };
    assert!(matches!(
        Refusal::read(&replaced),
        Refusal::ReviewReplaced(Err(Failure::Malformed(_)))
    ));
}

/// Every recorded review names when it expires. It must be there, as a
/// whole number, but it is not kept: two reviews that differ only in it
/// are the same review.
#[test]
fn a_reviews_expiry_is_required_but_never_kept() {
    let original = read("cto", decoded(&cto()));
    let mut later = cto();
    later["result"]["expires_at_ms"] = 900_000.into();
    assert_eq!(read("later", decoded(&later)), original);
    assert!(malformed(|r| {
        r["result"].as_object_mut().unwrap().remove("expires_at_ms");
    }));
    assert!(malformed(|r| r["result"]["expires_at_ms"] = "600100".into()));
    assert!(malformed(|r| r["result"]["expires_at_ms"] = (-1).into()));
}

/// The package a review is of may name its title, from its manifest; a
/// manifest without one leaves the member out. No other object has one.
#[test]
fn only_the_subject_may_name_a_title() {
    assert_eq!(read("cto", decoded(&cto())).subject.title, None);
    let mut titled = cto();
    titled["result"]["subject"]["title"] = "Chief technology officer".into();
    assert_eq!(
        read("titled", decoded(&titled)).subject.title.as_deref(),
        Some("Chief technology officer")
    );
    assert!(malformed(|r| r["result"]["subject"]["title"] = Value::Null));
    assert!(malformed(|r| r["result"]["subject"]["title"] = 1.into()));
    for bad in ["", "  ", "Not\na title", "name\u{202e}reversed"] {
        titled["result"]["subject"]["title"] = bad.into();
        let subject = read("invalid display title", decoded(&titled)).subject;
        assert_eq!(subject.title, None);
        assert_eq!(subject.name, "@example/persona-cto");
    }
    assert!(malformed(
        |r| r["result"]["packages"][2]["title"] = "CTO".into()
    ));
}

/// One change to the recorded reply.
type Edit = fn(&mut Value);

#[test]
fn a_missing_or_mistyped_decision_fact_fails_the_whole_review() {
    let cases: [(&str, Edit); 17] = [
        ("not a review", |r| r["result"]["state"] = "ready".into()),
        ("no complete", |r| {
            r["result"].as_object_mut().unwrap().remove("complete");
        }),
        ("no digest", |r| {
            r["result"].as_object_mut().unwrap().remove("review_digest");
        }),
        (
            "a removal",
            |r| {
                r["result"]["change"] =
                    serde_json::json!({"remove": {"name": "@example/persona-cto"}})
            },
        ),
        ("two changes", |r| {
            r["result"]["change"]["update"] = serde_json::json!({"name": "x", "version": "2"})
        }),
        ("no parents", |r| {
            r["result"]["packages"][0]
                .as_object_mut()
                .unwrap()
                .remove("parents");
        }),
        ("no publisher scope", |r| {
            r["result"]["packages"][1]["publisher"]
                .as_object_mut()
                .unwrap()
                .remove("scope");
        }),
        ("a status that isn't a word", |r| {
            r["result"]["packages"][2]["status"] = 1.into()
        }),
        ("a section with neither form", |r| {
            let section = r["result"]["sections"][1].as_object_mut().unwrap();
            section.remove("text");
            section.remove("packages");
        }),
        ("a section with both forms", |r| {
            r["result"]["sections"][1]["facts"] = serde_json::json!([])
        }),
        ("text without its packages", |r| {
            r["result"]["sections"][1]
                .as_object_mut()
                .unwrap()
                .remove("packages");
        }),
        ("a fact that says nothing", |r| {
            r["result"]["sections"][0]["facts"][0]
                .as_object_mut()
                .unwrap()
                .remove("flow");
        }),
        ("a flow beside another kind", |r| {
            r["result"]["sections"][0]["facts"][0]["plugin"] = serde_json::json!({})
        }),
        ("a flow member the recordings don't show", |r| {
            r["result"]["sections"][0]["facts"][0]["flow"]["can_delete"] =
                serde_json::json!(["Project board"])
        }),
        ("a flow without its warnings", |r| {
            r["result"]["sections"][0]["facts"][0]["flow"]
                .as_object_mut()
                .unwrap()
                .remove("warnings");
        }),
        ("an update without its changes", |r| {
            r["result"]["sections"][0]["facts"][0]["flow"]["update"] =
                serde_json::json!({"from_version": 1, "rows": []})
        }),
        ("a source without its size", |r| {
            r["result"]["sources"][0]
                .as_object_mut()
                .unwrap()
                .remove("bytes");
        }),
    ];
    for (case, change) in cases {
        assert!(malformed(change), "{case}");
    }
    // A reply that isn't wrapped as a live answer is, is malformed too.
    let bare = cto()["result"].clone();
    assert!(matches!(
        decoded(&bare),
        Reply::Unreadable(Failure::Malformed(_))
    ));
}

#[test]
fn a_word_or_kind_the_recordings_dont_show_is_kept() {
    let mut reply = cto();
    reply["result"]["packages"][0]["status"] = "replaced".into();
    reply["result"]["sections"][0]["facts"][1] = serde_json::json!({
        "package": "@example/flow-remind-at", "version": "1.0.0", "status": "added",
        "plugin": {"tools": ["send"]},
    });
    reply["result"]["sections"][0]["facts"][0]["flow"]["extra"] =
        serde_json::json!([{"label": "Posts to", "value": "#team"}]);
    reply["result"]["sections"][0]["facts"][0]["flow"]["update"] =
        serde_json::json!({"from_version": 1, "rows": [{"what": "?"}], "changes": {"added": 1}});
    let review = read("kept", decoded(&reply));
    assert_eq!(
        review.packages[0].status,
        PackageStatus::Unrecognized("replaced".into())
    );
    let facts = facts(&review.sections[0]);
    assert_eq!(
        facts[1].body,
        FactBody::Unrecognized(
            [("plugin".to_owned(), serde_json::json!({"tools": ["send"]}))].into()
        )
    );
    let tidy = flow(&facts[0]);
    assert_eq!(
        tidy.extra,
        [Unrecorded(
            serde_json::json!({"label": "Posts to", "value": "#team"})
        )]
    );
    assert_eq!(
        tidy.update,
        Some(FlowUpdate {
            access: None,
            from_version: 1,
            rows: vec![Unrecorded(serde_json::json!({"what": "?"}))],
            changes: Some(Unrecorded(serde_json::json!({"added": 1}))),
        })
    );
}

fn status_of(reply: Value) -> Status {
    read(
        "status",
        status_reply(Ok(serde_json::to_vec(&reply).unwrap())),
    )
}

#[test]
fn repeated_status_fields_do_not_prove_a_save() {
    for raw in [
        r#"{"result":{"state":"refused","state":"applied","generation":2}}"#,
        r#"{"result":{"state":"applied","generation":1,"generation":2}}"#,
        r#"{"result":{"state":"refused","code":"blocked","code":"review_expired"}}"#,
    ] {
        let status = read("status", status_reply(Ok(raw.as_bytes().to_vec())));
        assert!(matches!(status, Status::Malformed(_)), "{status:?}");
    }
}

/// The three recorded statuses, each with exactly its members, read as
/// themselves.
#[test]
fn each_recorded_status_shape_reads() {
    assert_eq!(
        status_of(serde_json::json!({"result": {"state": "unknown"}})),
        Status::Unknown
    );
    assert_eq!(
        status_of(serde_json::json!({"result": {"state": "applied", "generation": 0}})),
        Status::Applied { generation: 0 }
    );
    assert_eq!(
        status_of(serde_json::json!({"result": {"state": "refused", "code": "review_expired"}})),
        Status::Refused(Code::ReviewExpired)
    );
    // A code no recorded reply shows is still a refusal, kept by its word.
    assert_eq!(
        status_of(serde_json::json!({"result": {"state": "refused", "code": "future_refusal"}})),
        Status::Refused(Code::Unrecognized("future_refusal".into()))
    );
}

/// Anything else, including a state no recorded reply shows (a pending one,
/// say), a member too many or a blank code, is malformed: never success,
/// and never the end of the attempt.
#[test]
fn a_status_that_isnt_exactly_a_recorded_one_is_malformed_never_success() {
    for reply in [
        serde_json::json!({"result": {"state": "applied"}}),
        serde_json::json!({"result": {"state": "applied", "generation": "7"}}),
        serde_json::json!({"result": {"state": "applied", "generation": -1}}),
        serde_json::json!({"result": {"state": "applied", "generation": 7.5}}),
        serde_json::json!({"result": {"state": "applied", "generation": 7, "code": "review_changed"}}),
        serde_json::json!({"result": {"state": "applied", "generation": 7, "pin_digest": "d"}}),
        serde_json::json!({"result": {"state": "refused"}}),
        serde_json::json!({"result": {"state": "refused", "code": ""}}),
        serde_json::json!({"result": {"state": "refused", "code": "  "}}),
        serde_json::json!({"result": {"state": "refused", "code": 3}}),
        serde_json::json!({"result": {"state": "refused", "code": "review_changed", "generation": 7}}),
        serde_json::json!({"result": {"state": "unknown", "generation": 7}}),
        serde_json::json!({"result": {"state": "unknown", "code": "review_expired"}}),
        serde_json::json!({"result": {"state": "pending"}}),
        serde_json::json!({"result": {"state": "pending", "generation": 7}}),
        serde_json::json!({"result": {"state": "saved", "generation": 7}}),
        serde_json::json!({"result": {"generation": 7}}),
        serde_json::json!({"result": {"state": 1}}),
        serde_json::json!({"result": {}}),
        serde_json::json!({"result": ["applied"]}),
        // Unwrapped, as a live answer never is.
        serde_json::json!({"state": "applied", "generation": 7}),
    ] {
        assert!(
            matches!(status_of(reply.clone()), Status::Malformed(_)),
            "{reply}"
        );
    }
    assert!(matches!(
        read("status", status_reply(Ok(b"not json".to_vec()))),
        Status::Malformed(_)
    ));
}

/// An apply answers `applied` with its generation and digest, and nothing
/// else: one in another state, missing a member, or carrying a refusal's
/// code or any other member besides, can't be read as a saved choice.
#[test]
fn an_apply_answer_that_isnt_exactly_applied_is_unreadable() {
    let applied =
        serde_json::json!({"result": {"state": "applied", "generation": 7, "pin_digest": "d"}});
    let answer = |reply: &Value| apply_reply(Ok(serde_json::to_vec(reply).unwrap()));
    assert!(matches!(
        answer(&applied),
        Reply::Read(Applied { generation: 7, .. })
    ));
    let with = |member: &str, value: Value| {
        let mut reply = applied.clone();
        reply["result"][member] = value;
        reply
    };
    let without = |member: &str| {
        let mut reply = applied.clone();
        reply["result"].as_object_mut().unwrap().remove(member);
        reply
    };
    for reply in [
        with("state", "pending".into()),
        with("state", "refused".into()),
        with("code", "request_key_conflict".into()),
        with("noop", true.into()),
        with("generation", "7".into()),
        without("generation"),
        without("pin_digest"),
        without("state"),
    ] {
        assert!(
            matches!(answer(&reply), Reply::Unreadable(Failure::Malformed(_))),
            "{reply}"
        );
    }
}

/// A comparison and a script's range are read as strictly as a review.
#[test]
fn a_comparison_or_a_range_with_a_member_the_recordings_dont_show_is_malformed() {
    let comparison = sample(fixture!("catalog-review-v2/compare.json"), "compare");
    let compared = |reply: &Value| compare_reply(Ok(serde_json::to_vec(reply).unwrap()));
    assert!(matches!(compared(&comparison), Reply::Read(_)));
    for path in ["/result", "/result/diff/0"] {
        let mut changed = comparison.clone();
        changed.pointer_mut(path).unwrap()["mode"] = "0755".into();
        assert!(
            matches!(compared(&changed), Reply::Unreadable(Failure::Malformed(_))),
            "{path}"
        );
    }
    let mut no_total = comparison;
    no_total["result"]
        .as_object_mut()
        .unwrap()
        .remove("used_by_total");
    assert!(matches!(
        compared(&no_total),
        Reply::Unreadable(Failure::Malformed(_))
    ));

    let range = sample(
        fixture!("catalog-review-v2/cto-pair.json"),
        "source-last-chunk",
    );
    let ranged = |reply: &Value| source_reply(Ok(serde_json::to_vec(reply).unwrap()));
    assert!(matches!(ranged(&range), Reply::Read(_)));
    let mut extra = range.clone();
    extra["result"]["encoding"] = "base64".into();
    let mut no_expiry = range;
    no_expiry["result"]
        .as_object_mut()
        .unwrap()
        .remove("expires_at_ms");
    for reply in [extra, no_expiry] {
        assert!(matches!(
            ranged(&reply),
            Reply::Unreadable(Failure::Malformed(_))
        ));
    }
}

#[test]
fn an_entorhinal_without_reviews_and_a_call_without_an_answer_read_apart() {
    use subc_protocol::ErrorBody;
    for code in ["unknown_method", "method_not_found", "unknown_op"] {
        let refused = Err(CallError::Module(ErrorBody::new(code, "no such method")));
        assert!(
            matches!(
                review_reply(Op::CatalogReviewPrepare, refused),
                Reply::Refused(Refusal::Code(Code::UnknownMethod))
            ),
            "{code}"
        );
    }
    let other = Refusal::read(&ErrorBody::new("invalid_request", "bad"));
    assert_eq!(
        other,
        Refusal::Code(Code::Unrecognized("invalid_request".into()))
    );
    // A changed review whose detail isn't a review keeps the failure.
    assert!(matches!(
        Refusal::read(&ErrorBody::new("review_changed", "changed")),
        Refusal::ReviewChanged(Err(Failure::Malformed(_)))
    ));

    let Reply::NoAnswer(error) = apply_reply(Err(crate::wire::route_dead_for_test())) else {
        panic!("a dead route is no answer");
    };
    assert!(crate::wire::maybe_sent(&error));
}
