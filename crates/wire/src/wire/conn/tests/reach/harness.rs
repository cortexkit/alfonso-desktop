use super::*;
use crate::wire::conn::fake::{answers, refused};
use crate::wire::harness_programs::{self, PairedUnread, ReasonCode, State};

macro_rules! recording {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/thalamus-harness-status-computer-v1.1-pretag/",
            $name,
            ".json"
        ))
    };
}

#[tokio::test]
async fn harness_status_uses_only_the_named_paired_link_and_reads_the_recording() {
    let (conn, fake) = answers([Ok(recording!("status.reply").to_vec())]);
    let rows = harness_programs::read_paired(&conn).await.unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(
        (rows[0].harness.as_str(), rows[0].state),
        ("claude-code", State::Ready)
    );
    assert_eq!(rows[0].version.as_deref(), Some("2.1.401"));
    assert_eq!(
        (rows[1].harness.as_str(), rows[1].reason_code),
        ("antigravity", Some(ReasonCode::DoesntStart))
    );
    assert_eq!(rows[2].state, State::NotInstalled);
    assert_eq!(rows[3].state, State::NotInstalled);
    let sent = fake.sent.lock().unwrap();
    let [Sent::Call { module, body, .. }] = sent.as_slice() else {
        panic!("expected one read, got {sent:?}");
    };
    assert_eq!(*module, "thalamus-harness");
    let params: Value = serde_json::from_slice(recording!("status.params")).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(body).unwrap(),
        json!({"method": "harness.status", "params": params})
    );
}

#[tokio::test]
async fn harness_status_offers_an_update_only_for_a_caller_refusal() {
    let (conn, _) = answers([
        Err(refused("caller_forbidden", "read is not allowed", None)),
        Err(refused("temporarily_unavailable", "not ready", None)),
        Ok(b"{}".to_vec()),
    ]);
    for wanted in [
        PairedUnread::UpdateComputer,
        PairedUnread::Unavailable,
        PairedUnread::Unavailable,
    ] {
        assert_eq!(harness_programs::read_paired(&conn).await, Err(wanted));
    }
}

#[tokio::test]
async fn harness_mutations_cannot_leave_and_the_recorded_peer_refuses_them() {
    let (conn, fake) = paired(Fake::default());
    for (op, method, params, reply) in [
        (
            Some(Op::HarnessInstall),
            "harness.install",
            recording!("install-refused.params").as_slice(),
            recording!("install-refused.reply").as_slice(),
        ),
        (
            Some(Op::HarnessRemove),
            "harness.remove",
            recording!("remove-refused.params").as_slice(),
            recording!("remove-refused.reply").as_slice(),
        ),
        (
            Some(Op::HarnessChooseFolder),
            "agent_streams.choose_folder",
            recording!("choose-folder-refused.params").as_slice(),
            recording!("choose-folder-refused.reply").as_slice(),
        ),
        (
            None,
            "agent_streams.restore",
            recording!("restore-refused.params").as_slice(),
            recording!("restore-refused.reply").as_slice(),
        ),
    ] {
        let params: Value = serde_json::from_slice(params).unwrap();
        if let Some(op) = op {
            assert_eq!(op.name(), method);
            let error = conn.call(op, &params, call_options()).await.unwrap_err();
            assert!(matches!(error, CallError::NotSent(source) if source.is::<LocalOnly>()));
        } else {
            // The desktop has no operation for the harness service's restore.
            assert!(!OPS.iter().any(|op| op.name() == method));
        }
        let error: ErrorBody = serde_json::from_slice(reply).unwrap();
        let replayed = CallError::from(refused(&error.code, &error.message, error.detail));
        assert!(matches!(replayed, CallError::Module(error)
            if error.code == "caller_forbidden" && error.message.starts_with(method)));
    }
    assert!(fake.sent.lock().unwrap().is_empty());
}
