//! The status reader takes only the shape `status.rs` describes, which
//! the service that runs folder jobs documents. Each case here is a
//! recorded status with a change made to it; most changes are refused
//! whole. The structural cases at the end change a recorded status into a
//! state that no recording shows yet, to check the rule for the content
//! flags; they stand for no recorded exchange.

use super::*;

/// A recorded status reply, `{"result": …}`, from `file`'s row `index`.
fn recorded(file: &str, index: usize) -> Value {
    rows(file)[index]["reply"].clone()
}

fn cloning() -> Value {
    recorded("cancel.json", 1)
}

fn done() -> Value {
    recorded("empty.json", 1)
}

fn failed() -> Value {
    recorded("clone-failed.json", 1)
}

fn cancelled() -> Value {
    recorded("cancel.json", 2)
}

fn read(reply: &Value) -> Option<JobStatus> {
    let job_id = reply["result"]["job_id"]
        .as_str()
        .unwrap_or("folder-fixture-06");
    job_status(&serde_json::to_vec(reply).unwrap(), job_id)
}

fn with(mut reply: Value, member: &str, value: Value) -> Value {
    reply["result"][member] = value;
    reply
}

fn without(mut reply: Value, member: &str) -> Value {
    reply["result"].as_object_mut().unwrap().remove(member);
    reply
}

#[test]
fn a_status_with_no_counts_reads_with_none() {
    for reply in [cloning(), done(), failed(), cancelled()] {
        let status = read(&reply).unwrap_or_else(|| panic!("{reply}"));
        assert_eq!(status.counts, Counts::default(), "{reply}");
    }
}

#[test]
fn a_null_member_is_refused_rather_than_read_as_left_out() {
    let members = [
        "received_bytes",
        "objects",
        "total_objects",
        "project_id",
        "path",
        "has_submodules",
        "has_lfs",
        "reason",
        "message",
    ];
    for base in [cloning(), done(), failed(), cancelled()] {
        for member in members {
            let reply = with(base.clone(), member, Value::Null);
            assert_eq!(read(&reply), None, "{reply}");
        }
    }
}

#[test]
fn a_count_is_an_unsigned_integer() {
    for member in ["received_bytes", "objects", "total_objects"] {
        for value in [
            json!(-1),
            json!(1.5),
            json!(2.0),
            json!(1e3),
            json!("3"),
            json!(true),
            json!([3]),
            json!(18_446_744_073_709_551_616.0_f64),
        ] {
            let reply = with(cloning(), member, value.clone());
            assert_eq!(read(&reply), None, "{member} = {value}");
        }
        // The same member with an unsigned value isn't refused, so each
        // refusal above is for the value. Statuses with counts are not yet
        // recorded; this only shows what the reader refuses.
        let reply = with(cloning(), member, json!(3));
        assert!(read(&reply).is_some(), "{member} = 3");
    }
}

#[test]
fn a_wrong_type_or_a_renamed_member_is_refused() {
    let changes = [
        with(cloning(), "job_id", json!(6)),
        with(cloning(), "state", json!(1)),
        with(cloning(), "state", json!("queued")),
        with(cloning(), "state", json!("Cloning")),
        with(cloning(), "message", json!(1)),
        with(cloning(), "progress", json!(0.5)),
        with(done(), "has_lfs", json!("false")),
        with(done(), "has_submodules", json!(0)),
        with(done(), "path", json!(["<workspace folder>", "Notes"])),
        with(done(), "project_id", json!(1)),
        with(failed(), "reason", json!(["clone_failed"])),
        with(without(done(), "has_lfs"), "hasLfs", json!(false)),
        with(without(done(), "project_id"), "projectId", json!("p")),
        with(
            without(cloning(), "job_id"),
            "jobId",
            json!("folder-fixture-06"),
        ),
        with(cloning(), "receivedBytes", json!(3)),
        without(cloning(), "state"),
        without(cloning(), "job_id"),
    ];
    for reply in changes {
        assert_eq!(read(&reply), None, "{reply}");
    }
    // The bare status, without the success body around it.
    let bare = serde_json::to_vec(&cloning()["result"]).unwrap();
    assert_eq!(job_status(&bare, "folder-fixture-06"), None);
}

#[test]
fn a_status_of_another_job_is_refused() {
    let reply = serde_json::to_vec(&cloning()).unwrap();
    assert!(job_status(&reply, "folder-fixture-06").is_some());
    for job_id in ["folder-fixture-07", "", "folder-fixture-0"] {
        assert_eq!(job_status(&reply, job_id), None, "{job_id}");
    }
    let empty = serde_json::to_vec(&with(cloning(), "job_id", json!(""))).unwrap();
    assert_eq!(job_status(&empty, ""), None);
}

#[test]
fn a_malformed_end_is_refused() {
    let mut changes = vec![
        with(done(), "reason", json!("clone_failed")),
        with(done(), "project_id", json!("")),
        with(done(), "path", json!("")),
        with(failed(), "has_lfs", json!(false)),
        with(cancelled(), "has_lfs", json!(false)),
        with(cancelled(), "path", json!("<workspace folder>/Stopped")),
        with(cancelled(), "reason", json!("interrupted")),
        with(cloning(), "reason", json!("clone_failed")),
        with(
            with(
                with(
                    with(cloning(), "project_id", json!("p")),
                    "path",
                    json!("<workspace folder>/Stopped"),
                ),
                "has_submodules",
                json!(false),
            ),
            "has_lfs",
            json!(false),
        ),
        with(cancelled(), "state", json!("done")),
    ];
    for member in ["project_id", "path", "has_submodules", "has_lfs"] {
        changes.push(without(done(), member));
    }
    for reply in changes {
        assert_eq!(read(&reply), None, "{reply}");
    }
}

#[test]
fn failed_folder_jobs_are_terminal_even_with_new_reasons_or_a_surviving_copy() {
    // Written by hand from the folder service's status serializer and failure handler.
    let read = |fields: Value| {
        let mut status = json!({"job_id":"folder-1", "state":"failed"});
        status
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        job_status(
            &serde_json::to_vec(&json!({"result":status})).unwrap(),
            "folder-1",
        )
        .expect("a failed job's status is readable")
        .state
    };
    for reason in [
        "root_key_exists",
        "disk_full",
        "repository_not_in_installation",
        "permission_not_accepted",
        "installation_suspended",
        "account_sign_in_required",
        "github_unavailable",
        "hub_not_ready",
        "hub_unavailable",
        "project_not_found",
    ] {
        assert!(read(json!({"reason":reason})).ended(), "{reason}");
    }
    assert_eq!(
        read(json!({"reason":"future_reason","message":"The copy was refused."})),
        JobState::Failed(FailReason::Other {
            message: Some("The copy was refused.".into())
        })
    );
    assert_eq!(
        read(json!({"reason":"interrupted","path":"/work/copy"})),
        JobState::Failed(FailReason::CopyLeft {
            path: "/work/copy".into()
        })
    );
    assert_eq!(
        read(json!({"reason":"root_key_exists",
        "message":"github.com/team/repo belongs to project_id pj-other; use attach_root"})),
        JobState::Failed(FailReason::RootKeyExists {
            project_id: Some("pj-other".into())
        })
    );
}

/// A status with both content flags set as given.
fn flags(reply: Value, has_submodules: bool, has_lfs: bool) -> Value {
    with(
        with(reply, "has_submodules", json!(has_submodules)),
        "has_lfs",
        json!(has_lfs),
    )
}

fn contents(has_submodules: bool, has_lfs: bool) -> Option<Contents> {
    Some(Contents {
        has_submodules,
        has_lfs,
    })
}

/// Structural, not recorded: the recorded `cloning` status moved on to
/// `registering`. A registering job has checked the folder out, so it
/// reports both content flags, `false` and `false` for an empty folder,
/// but has added no project yet.
#[test]
fn structural_registering_reports_both_flags_and_no_project() {
    let registering = with(cloning(), "state", json!("registering"));
    let empty = flags(registering.clone(), false, false);
    let status = read(&empty).expect("both flags, no project");
    assert_eq!(status.state, JobState::Registering { unsettled: false });
    assert_eq!(status.contents, contents(false, false));
    let status = read(&flags(registering.clone(), true, true)).expect("both flags set");
    assert_eq!(status.contents, contents(true, true));
    let unsettled = with(empty.clone(), "reason", json!("hub_write_unsettled"));
    assert_eq!(
        read(&unsettled).map(|status| status.state),
        Some(JobState::Registering { unsettled: true })
    );
    let refused = [
        // No flags, or only one of them.
        registering.clone(),
        with(registering.clone(), "has_submodules", json!(false)),
        with(registering.clone(), "has_lfs", json!(false)),
        // A project, or half of one, before it was added.
        with(empty.clone(), "path", json!("<workspace folder>/Notes")),
        with(
            empty.clone(),
            "project_id",
            json!("<registered project id>"),
        ),
        with(
            with(empty.clone(), "path", json!("<workspace folder>/Notes")),
            "project_id",
            json!("<registered project id>"),
        ),
        with(empty, "reason", json!("clone_failed")),
    ];
    for reply in refused {
        assert_eq!(read(&reply), None, "{reply}");
    }
}

/// Structural, not recorded: the recorded `failed` and `cancelled`
/// statuses of a job that ended after its checkout, which keep both
/// content flags. A flag on its own is still refused, and
/// a job that ended before its checkout reports neither flag, as recorded.
#[test]
fn structural_a_job_that_ended_after_checkout_keeps_both_flags() {
    for base in [failed(), cancelled()] {
        assert_eq!(read(&base).map(|status| status.contents), Some(None));
        let after_checkout = flags(base.clone(), true, false);
        let status = read(&after_checkout).unwrap_or_else(|| panic!("{after_checkout}"));
        assert_eq!(status.contents, contents(true, false));
        assert_eq!(status.state, read(&base).unwrap().state);
        for reply in [
            with(base.clone(), "has_submodules", json!(true)),
            with(base.clone(), "has_lfs", json!(false)),
        ] {
            assert_eq!(read(&reply), None, "{reply}");
        }
    }
    // Before the checkout neither flag is required, and one alone is
    // still refused.
    assert_eq!(read(&cloning()).map(|status| status.contents), Some(None));
    assert_eq!(
        read(&with(cloning(), "has_lfs", json!(true))),
        None,
        "one flag"
    );
}
