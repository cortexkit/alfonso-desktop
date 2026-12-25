//! The reason a computer's last build failed, from the installed list
//! recorded in `fixtures/catalog-installed-v1.11/`: present while it
//! fails, absent once a build succeeds, its module named or not, and every
//! sample from before `pending_error` was added read as it was.

use super::*;

/// Every `catalog.installed` reply in the recording `file`, as sent.
fn replies(file: &str) -> Vec<Value> {
    let records: Vec<Value> = serde_json::from_str(file).unwrap();
    records
        .into_iter()
        .filter(|record| record["op"] == "catalog.installed")
        .map(|record| record["reply"].clone())
        .collect()
}

fn read(reply: &Value) -> InstalledList {
    readiness(&serde_json::to_vec(reply).unwrap()).unwrap()
}

#[test]
fn a_failed_build_is_read_while_it_fails_and_gone_after_a_good_one() {
    let replies = replies(fixture!("catalog-installed-v1.11/pending-error.json"));
    assert_eq!(replies.len(), 2);
    let failing = read(&replies[0]);
    assert_eq!(
        failing.pending_error,
        Some(PendingError {
            code: "consumer_unavailable".into(),
            module_id: Some("basal".into()),
        })
    );
    assert_eq!(
        failing
            .rows
            .iter()
            .map(|row| (row.version.as_str(), row.here.clone()))
            .collect::<Vec<_>>(),
        [("1.0.0", Here::Active), ("2.0.0", Here::Waiting)]
    );
    let built = read(&replies[1]);
    assert_eq!(built.pending_error, None);
    assert_eq!(built.rows.len(), 2);
    assert_eq!(built.rows[1].waiting_for, Some(vec!["basal".to_owned()]));
}

/// The samples from before `pending_error` was added (v1.10, in
/// `catalog-installed-v1/`) keep their bytes in the v1.11 set: each reads
/// as it did, with no failure.
#[test]
fn every_earlier_sample_reads_unchanged_with_no_failure() {
    let mut read_count = 0;
    for (new, old) in [
        (
            fixture!("catalog-installed-v1.11/approval-here.json"),
            fixture!("catalog-installed-v1/approval-here.json"),
        ),
        (
            fixture!("catalog-installed-v1.11/dependency-updates.json"),
            fixture!("catalog-installed-v1/dependency-updates.json"),
        ),
        (
            fixture!("catalog-installed-v1.11/empty.json"),
            fixture!("catalog-installed-v1/empty.json"),
        ),
        (
            fixture!("catalog-installed-v1.11/github-row.json"),
            fixture!("catalog-installed-v1/github-row.json"),
        ),
        (
            fixture!("catalog-installed-v1.11/memory-profiles.json"),
            fixture!("catalog-installed-v1/memory-profiles.json"),
        ),
        (
            fixture!("catalog-installed-v1.11/mixed.json"),
            fixture!("catalog-installed-v1/mixed.json"),
        ),
        (
            fixture!("catalog-installed-v1.11/prefrontal.json"),
            fixture!("catalog-installed-v1/prefrontal.json"),
        ),
        (
            fixture!("catalog-installed-v1.11/r4.json"),
            fixture!("catalog-installed-v1/r4.json"),
        ),
        (
            fixture!("catalog-installed-v1.11/readiness.json"),
            fixture!("catalog-installed-v1/readiness.json"),
        ),
        (
            fixture!("catalog-installed-v1.11/structure.json"),
            fixture!("catalog-installed-v1/structure.json"),
        ),
        (
            fixture!("catalog-installed-v1.11/titles.json"),
            fixture!("catalog-installed-v1/titles.json"),
        ),
        (
            fixture!("catalog-installed-v1.11/update-available.json"),
            fixture!("catalog-installed-v1/update-available.json"),
        ),
        (
            fixture!("catalog-installed-v1.11/update-check.json"),
            fixture!("catalog-installed-v1/update-check.json"),
        ),
    ] {
        assert_eq!(new, old, "a sample from before the member changed");
        for reply in replies(new) {
            let list = read(&reply);
            let sent = reply["result"]["packages"].as_array().unwrap();
            assert_eq!(list.rows.len(), sent.len(), "{reply}");
            assert_eq!(list.pending_error, None, "{reply}");
            read_count += 1;
        }
    }
    assert_eq!(read_count, 36);
}

/// A failure whose module isn't named yet is still a failure; a
/// `pending_error` the app can't read is left out and the rows still read.
#[test]
fn a_failure_without_its_module_or_unreadable_keeps_the_rows() {
    let reply = |error: Value| {
        let mut reply = replies(fixture!("catalog-installed-v1.11/pending-error.json")).remove(0);
        reply["result"]["pending_error"] = error;
        read(&reply)
    };
    assert_eq!(
        reply(serde_json::json!({"code": "plan_stale"})).pending_error,
        Some(PendingError {
            code: "plan_stale".into(),
            module_id: None,
        })
    );
    for unreadable in [
        Value::Null,
        serde_json::json!("consumer_unavailable"),
        serde_json::json!({"module_id": "basal"}),
        serde_json::json!({"code": 7}),
    ] {
        let list = reply(unreadable.clone());
        assert_eq!(list.pending_error, None, "{unreadable}");
        assert_eq!(list.rows.len(), 2, "{unreadable}");
    }
}
