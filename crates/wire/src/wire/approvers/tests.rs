use super::*;

macro_rules! recording {
    ($name:literal) => {
        serde_json::from_str::<serde_json::Value>(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/approver-list-v1/",
            $name,
            ".json"
        )))
        .unwrap()
    };
}

#[test]
fn the_local_sdk_reads_the_bare_recordings_without_losing_fields() {
    use subc_control::approver::ApproverRequest;

    for (record, op, expected) in [
        (recording!("empty"), ApproverOp::List, vec![]),
        (
            recording!("two-devices"),
            ApproverOp::List,
            vec!["waiting", "taken"],
        ),
        (
            recording!("unnamed"),
            ApproverOp::List,
            vec!["waiting", "waiting", "taken"],
        ),
        (
            recording!("allow-no-answer"),
            ApproverOp::Decide,
            vec!["waiting", "waiting", "taken"],
        ),
        (
            recording!("allow-yes"),
            ApproverOp::Decide,
            vec!["waiting", "taken", "taken"],
        ),
        (
            recording!("remove"),
            ApproverOp::Decide,
            vec!["waiting", "removed", "taken"],
        ),
        (
            recording!("allow-this-computer"),
            ApproverOp::Decide,
            vec!["waiting", "waiting", "removed", "taken", "taken"],
        ),
    ] {
        let body = &record["response"];
        let list: ApproverList = serde_json::from_value(body.clone()).unwrap();
        assert_eq!(list.op, op);
        assert_eq!(
            list.keys
                .iter()
                .map(|row| row.state.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(serde_json::to_value(&list).unwrap(), *body);

        let request = &record["request"];
        let sent = match op {
            ApproverOp::List => ApproverRequest::List {},
            ApproverOp::Decide => ApproverRequest::Decide {
                id: request["id"].as_str().unwrap().into(),
                allow: request["allow"].as_bool().unwrap(),
                revision: request["revision"].as_str().unwrap().into(),
            },
        };
        assert_eq!(serde_json::to_value(sent).unwrap(), *request);
    }
}

#[test]
fn the_service_error_frames_keep_their_distinct_outcomes() {
    for (record, expected) in [
        (recording!("refuse-invalid-body"), Failure::Refused),
        (recording!("refuse-module"), Failure::Refused),
        (recording!("refuse-old-revision"), Failure::OldRevision),
        (recording!("refuse-store"), Failure::Refused),
        (recording!("refuse-this-computer"), Failure::ThisComputer),
        (recording!("refuse-unknown-id"), Failure::MissingDevice),
        (recording!("refuse-vault"), Failure::VaultKey),
    ] {
        let reply = CallError::Module(serde_json::from_value(record["response"].clone()).unwrap());
        assert_eq!(failure(reply), expected);
    }
    assert_eq!(
        failure(CallError::OutcomeUnknown(
            std::io::Error::other("cut off").into()
        )),
        Failure::LostAnswer
    );
}

#[test]
fn both_exact_local_control_operations_are_needed() {
    use crate::wire::conn::{Reach, reach_table};

    assert!(!offered(&[]));
    assert!(!offered(&["approver.list".into()]));
    assert!(!offered(&[
        "approver.decide".into(),
        "approver.list_other".into()
    ]));
    assert!(offered(&["approver.list".into(), "approver.decide".into()]));
    for op in [Op::ApproverList, Op::ApproverDecide] {
        assert_eq!(
            (op.reach(), op.far_module(), false),
            reach_table::expected(op)
        );
        assert_eq!(op.reach(), Reach::ThisComputer);
        assert!(op.far_module().is_none());
    }
}
