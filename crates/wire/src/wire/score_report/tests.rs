use super::*;

macro_rules! sample {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../../../fixtures/work-score-report-v1/",
            $name,
            ".json"
        ))
    };
}

#[test]
fn score_report_requests_match_recordings() {
    use subc_protocol::RouteTarget;

    let ask = |from_ms, to_ms, split_effort, project_id| Request {
        from_ms,
        to_ms,
        split_effort,
        project_id,
        iq_min: None,
        iq_max: None,
    };
    let vectors: [(&[u8], Request<'_>); 7] = [
        (sample!("combined"), ask(100, 300, false, None)),
        (sample!("split-effort"), ask(100, 300, true, None)),
        (
            sample!("project-filter"),
            ask(100, 300, false, Some("project-1")),
        ),
        (sample!("unknown-models"), ask(500, 600, true, None)),
        (sample!("empty"), ask(600, 700, false, None)),
        (
            sample!("window-refused"),
            ask(0, 31_622_400_001, false, None),
        ),
        (sample!("route-refused"), ask(100, 300, false, None)),
    ];
    for (recording, request) in vectors {
        let recording: Value = serde_json::from_slice(recording).unwrap();
        assert_eq!(
            request.body(),
            serde_json::to_vec(&recording["request"]).unwrap()
        );
    }
    assert!(
        matches!(Op::CoreWorkScoreReport.target(), RouteTarget::ManagementSurface { module_id }
        if super::super::is_prefrontal(&module_id))
    );

    let vectors: [(&[u8], Option<u8>, Option<u8>); 4] = [
        (sample!("iq-filter"), Some(60), Some(65)),
        (sample!("iq-min-filter"), Some(61), None),
        (sample!("iq-refused"), Some(80), Some(60)),
        (sample!("iq-out-of-range-refused"), None, Some(101)),
    ];
    for (recording, min, max) in vectors {
        let recording: Value = serde_json::from_slice(recording).unwrap();
        let request = Request {
            iq_min: min,
            iq_max: max,
            ..ask(100, 300, false, None)
        };
        assert_eq!(
            serde_json::from_slice::<Value>(&request.body()).unwrap(),
            recording["request"]
        );
    }
}

fn decode(recording: &[u8]) -> Result<Report, Failure> {
    let recording: Value = serde_json::from_slice(recording).unwrap();
    report(&serde_json::to_vec(&recording["reply"]).unwrap())
}

#[test]
fn score_report_decodes_every_live_reply_shape() {
    let together = decode(sample!("combined")).unwrap();
    assert_eq!((together.scored_total, together.rows.len()), (4, 2));
    let first = &together.rows[0];
    assert_eq!(
        (first.scorer.model.as_str(), first.worker.model.as_str()),
        ("reader", "mason")
    );
    assert_eq!(
        (
            first.count,
            first.rejected,
            first.min,
            first.median,
            first.max
        ),
        (3, 1, 21, 70., 90)
    );
    assert_eq!(first.worker.provider.as_deref(), Some("beta"));
    assert_eq!(first.worker.variant, None);

    let split = decode(sample!("split-effort")).unwrap();
    assert_eq!((split.scored_total, split.rows.len()), (4, 3));
    assert_eq!(split.rows[0].scorer.variant.as_deref(), Some("high"));
    assert_eq!(split.rows[1].worker.variant.as_deref(), Some("high"));
    assert_eq!(split.rows[2].worker.variant, None);

    let project = decode(sample!("project-filter")).unwrap();
    assert_eq!(
        (
            project.scored_total,
            project.rows.len(),
            project.rows[0].median
        ),
        (2, 1, 45.5)
    );

    let unknown = decode(sample!("unknown-models")).unwrap();
    assert_eq!(
        (
            unknown.scored_total,
            unknown.unknown_scorer_count,
            unknown.unknown_worker_count
        ),
        (2, 1, 1)
    );
    assert!(unknown.rows[0].scorer.unknown());
    assert!(unknown.rows[1].worker.unknown());

    let empty = decode(sample!("empty")).unwrap();
    assert!(empty.rows.is_empty());
    assert_eq!(
        (
            empty.scored_total,
            empty.unknown_scorer_count,
            empty.unknown_worker_count
        ),
        (0, 0, 0)
    );

    assert_eq!(decode(sample!("window-refused")), Err(Failure::TooLong));
    let refused = decode(sample!("route-refused")).unwrap_err();
    assert_eq!(
        refused.words(),
        "This computer didn’t let this app read the scores."
    );
    assert_eq!(
        refused.words(),
        Failure::refused("operator_required", "An operator is required").words()
    );
    assert_eq!(
        Failure::refused("invalid_range", "Bad range").words(),
        "Agent Coordination couldn’t give the scores."
    );
    assert_eq!(
        Failure::refused("unknown_operation", "No such call").words(),
        "Agent Coordination on this computer doesn’t give the scores yet."
    );
}

#[test]
fn score_report_decodes_difficulty_counts_and_refusals() {
    for (recording, median) in [
        (sample!("iq-filter").as_slice(), 70.),
        (sample!("iq-min-filter").as_slice(), 90.),
    ] {
        let report = decode(recording).unwrap();
        assert_eq!(report.scored_total, 1);
        assert_eq!(report.unknown_iq_count, 1);
        assert_eq!(report.rows.len(), 1);
        assert_eq!(report.rows[0].median, median);
    }
    for recording in [
        sample!("iq-refused").as_slice(),
        sample!("iq-out-of-range-refused").as_slice(),
    ] {
        assert_eq!(
            decode(recording),
            Err(Failure::Refused(
                "Agent Coordination couldn’t give the scores.".into()
            ))
        );
    }
}

#[test]
fn score_report_decodes_rows_individually_without_defaulting_required_fields() {
    let mut recording: Value = serde_json::from_slice(sample!("combined")).unwrap();
    let reply = &mut recording["reply"];
    reply["result"]
        .as_object_mut()
        .unwrap()
        .remove("unknown_iq_count");
    reply["result"]["rows"][0]
        .as_object_mut()
        .unwrap()
        .remove("rejected");
    let read = report(&serde_json::to_vec(reply).unwrap()).unwrap();
    assert_eq!(read.rows.len(), 1);
    assert_eq!(read.rows[0].worker.model, "small");
    assert_eq!(read.scored_total, 4);
    assert_eq!(read.unknown_iq_count, 0);
    reply["result"]
        .as_object_mut()
        .unwrap()
        .remove("scored_total");
    assert_eq!(
        report(&serde_json::to_vec(reply).unwrap()),
        Err(Failure::Unreadable)
    );
}
