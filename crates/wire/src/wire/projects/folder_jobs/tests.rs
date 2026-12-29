//! Every request and reply in `fixtures/project-folder-v1.4`, recorded on a
//! direct route to Entorhinal: each request as the app builds it, and each
//! reply as the app reads it.

use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;
use crate::wire::projects::{Resolution, ResolveVia, resolution};

mod strict;

/// Each recording, by its file name.
const RECORDINGS: [(&str, &str); 15] = [
    ("cancel.json", fixture!("project-folder-v1.4/cancel.json")),
    (
        "clone-failed.json",
        fixture!("project-folder-v1.4/clone-failed.json"),
    ),
    ("empty.json", fixture!("project-folder-v1.4/empty.json")),
    (
        "existing-project.json",
        fixture!("project-folder-v1.4/existing-project.json"),
    ),
    (
        "folder-exists.json",
        fixture!("project-folder-v1.4/folder-exists.json"),
    ),
    (
        "git-missing.json",
        fixture!("project-folder-v1.4/git-missing.json"),
    ),
    ("github.json", fixture!("project-folder-v1.4/github.json")),
    (
        "interrupted.json",
        fixture!("project-folder-v1.4/interrupted.json"),
    ),
    (
        "public-url.json",
        fixture!("project-folder-v1.4/public-url.json"),
    ),
    ("states.json", fixture!("project-folder-v1.4/states.json")),
    (
        "url-not-public.json",
        fixture!("project-folder-v1.4/url-not-public.json"),
    ),
    (
        "vault-rate-limited.json",
        fixture!("project-folder-v1.4/vault-rate-limited.json"),
    ),
    (
        "vault-refusal.json",
        fixture!("project-folder-v1.4/vault-refusal.json"),
    ),
    ("watch.json", fixture!("project-folder-v1.4/watch.json")),
    (
        "workspace-folder-missing.json",
        fixture!("project-folder-v1.4/workspace-folder-missing.json"),
    ),
];

fn rows(file: &str) -> Vec<Value> {
    let (_, text) = RECORDINGS
        .iter()
        .find(|(name, _)| *name == file)
        .unwrap_or_else(|| panic!("no recording {file}"));
    serde_json::from_str(text).unwrap()
}

/// What the app's connection hands over for a recorded reply: the success
/// body, or the module's refusal.
fn result(row: &Value) -> Result<Vec<u8>, CallError> {
    let reply = &row["reply"];
    match reply.get("code") {
        None => Ok(serde_json::to_vec(reply).unwrap()),
        Some(code) => Err(CallError::Module(ErrorBody {
            code: code.as_str().unwrap().into(),
            message: reply["message"].as_str().unwrap().into(),
            detail: None,
        })),
    }
}

/// The start the app builds from a recorded `project.folder_add` that names
/// a workspace.
fn add(params: &Value) -> AddRequest {
    let source = &params["source"];
    let source = match source["kind"].as_str().unwrap() {
        "empty" => Source::Empty,
        "url" => Source::Url(source["url"].as_str().unwrap()),
        "github" => Source::Github {
            installation_id: source["installation_id"].as_u64().unwrap(),
            repository: source["repository"].as_str().unwrap(),
        },
        kind => panic!("unexpected source {kind}"),
    };
    folder_add(
        params["workspace_id"].as_str().unwrap(),
        params["name"].as_str().unwrap(),
        source,
        params["request_key"].as_str().unwrap(),
    )
}

/// What the app read from one recorded row.
#[derive(Debug, PartialEq)]
enum Seen {
    Add(Answer<Started, AddRefusal>),
    Job(Answer<JobStatus, String>),
    Cancel(Answer<JobStatus, CancelRefusal>),
    Resolved(Resolution),
    Notices(Vec<Cursor>),
}

/// Checks that the app asks a row's request exactly as recorded, where the
/// app asks it, and reads its reply.
fn seen(row: &Value) -> Seen {
    let params = &row["request"];
    let request = match row["op"].as_str().unwrap() {
        "project.folder_add" if params.get("project").is_some() => {
            // The form that names an existing project is only read, never
            // sent: a new folder job always names a workspace.
            assert!(params.get("workspace_id").is_none(), "{row}");
            None
        }
        "project.folder_add" => Some(add(params).request().clone()),
        "project.folder_job" => Some(folder_job(params["job_id"].as_str().unwrap())),
        "project.folder_cancel" => Some(folder_cancel(params["job_id"].as_str().unwrap())),
        "project.folder_jobs_watch" => Some(folder_jobs_watch()),
        "resolve" => None,
        op => panic!("unexpected {op}"),
    };
    if let Some(request) = &request {
        assert_eq!(request.op().name(), row["op"], "{row}");
        assert_eq!(request.params(), params, "{row}");
        let body: Value = serde_json::from_slice(&request.body()).unwrap();
        assert_eq!(body, json!({"method": row["op"], "params": params}));
    }
    let job_id = params["job_id"].as_str().unwrap_or_default();
    match row["op"].as_str().unwrap() {
        "project.folder_add" => Seen::Add(answer(
            Op::ProjectFolderAdd,
            here(result(row)),
            AddRefusal::of,
            started,
        )),
        "project.folder_job" => Seen::Job(answer(
            Op::ProjectFolderJob,
            here(result(row)),
            |code, _| code,
            |body| job_status(body, job_id),
        )),
        "project.folder_cancel" => Seen::Cancel(answer(
            Op::ProjectFolderCancel,
            here(result(row)),
            |code, _| CancelRefusal::of(code),
            |body| job_status(body, job_id),
        )),
        "resolve" => Seen::Resolved(resolution(&result(row).unwrap()).unwrap()),
        _ => Seen::Notices(
            row["frames"]
                .as_array()
                .unwrap()
                .iter()
                .map(|frame| {
                    assert_eq!(frame["type"], "StreamData");
                    let bytes = serde_json::to_vec(&frame["body"]).unwrap();
                    // A notice is never a status, whichever job it is read for.
                    let wrapped = serde_json::to_vec(&json!({"result": frame["body"]})).unwrap();
                    assert_eq!(job_status(&wrapped, ""), None);
                    resync(&bytes).expect("a resync notice")
                })
                .collect(),
        ),
    }
}

fn started_as(job_id: &str) -> Seen {
    Seen::Add(Answer::Reply(Started {
        job_id: job_id.into(),
    }))
}

fn refused(refusal: AddRefusal) -> Seen {
    Seen::Add(Answer::Refused(refusal))
}

fn status(job_id: &str, state: JobState) -> Answer<JobStatus, String> {
    Answer::Reply(JobStatus {
        job_id: job_id.into(),
        state,
        counts: Counts::default(),
        contents: None,
    })
}

fn done(job_id: &str, name: &str, has_submodules: bool, has_lfs: bool) -> Seen {
    Seen::Job(Answer::Reply(JobStatus {
        job_id: job_id.into(),
        state: JobState::Done(Added {
            project_id: "<registered project id>".into(),
            path: format!("<workspace folder>/{name}"),
        }),
        counts: Counts::default(),
        contents: Some(Contents {
            has_submodules,
            has_lfs,
        }),
    }))
}

fn failed(job_id: &str, reason: FailReason) -> Seen {
    Seen::Job(status(job_id, JobState::Failed(reason)))
}

fn cursor(seq: u64) -> Cursor {
    Cursor {
        incarnation: "folder-fixture-incarnation".into(),
        seq,
    }
}

#[test]
fn the_recorded_rate_limit_is_a_finished_job_not_an_unreadable_progress_check() {
    let rows = rows("vault-rate-limited.json");
    assert_eq!(seen(&rows[0]), started_as("folder-fixture-00"));
    let response = seen(&rows[1]);
    let Seen::Job(Answer::Reply(job)) = &response else {
        panic!("expected a terminal rate limit; got {response:?}");
    };
    assert!(matches!(job.state, JobState::Failed(_)));
    assert!(job.state.ended());

    let mut reply = rows[1]["reply"].clone();
    let read = |reply: &Value| job_status(&serde_json::to_vec(reply).unwrap(), "folder-fixture-00");
    reply["result"]
        .as_object_mut()
        .unwrap()
        .remove("retry_after_ms");
    assert_eq!(
        read(&reply).unwrap().state,
        JobState::Failed(FailReason::RateLimited { retry_after: None })
    );
    for bad in [Value::Null, json!(-1), json!(1.5), json!("60000")] {
        reply["result"]["retry_after_ms"] = bad;
        assert_eq!(read(&reply), None);
    }
    reply["result"]["retry_after_ms"] = json!(60000);
    reply["result"]["reason"] = json!("clone_failed");
    // A delay on another failure isn't a reason to miss the end of the job.
    assert_eq!(
        read(&reply).unwrap().state,
        JobState::Failed(FailReason::CloneFailed)
    );
    reply["result"].as_object_mut().unwrap().remove("reason");
    reply["result"]["state"] = json!("cloning");
    assert_eq!(read(&reply), None);
}

#[test]
fn every_recording_is_asked_as_recorded_and_read_as_it_says() {
    use AddRefusal::*;
    use FailReason::*;

    let expected: [(&str, Vec<Seen>); 15] = [
        (
            "cancel.json",
            vec![
                started_as("folder-fixture-06"),
                Seen::Job(status("folder-fixture-06", JobState::Cloning)),
                Seen::Cancel(Answer::Reply(JobStatus {
                    job_id: "folder-fixture-06".into(),
                    state: JobState::Cancelled,
                    counts: Counts::default(),
                    contents: None,
                })),
            ],
        ),
        (
            "clone-failed.json",
            vec![
                started_as("folder-fixture-05"),
                failed("folder-fixture-05", CloneFailed),
            ],
        ),
        (
            "empty.json",
            vec![
                started_as("folder-fixture-00"),
                done("folder-fixture-00", "Notes", false, false),
            ],
        ),
        (
            "existing-project.json",
            vec![
                started_as("folder-fixture-01"),
                done("folder-fixture-01", "Annex", false, false),
                Seen::Resolved(Resolution {
                    project_id: Some("<registered project id>".into()),
                    gone: Some(false),
                    canonical_root: Some("<workspace folder>/Annex".into()),
                    matched_root: Some("<workspace folder>/Annex".into()),
                    via: Some(ResolveVia::Root),
                    ..Default::default()
                }),
                refused(RootKeyConflict),
                refused(AddRefusal::ProjectNotFound),
            ],
        ),
        ("folder-exists.json", vec![refused(FolderExists)]),
        ("git-missing.json", vec![refused(GitMissing)]),
        (
            "github.json",
            vec![
                started_as("folder-fixture-01"),
                done("folder-fixture-01", "GitHub", true, true),
            ],
        ),
        (
            "interrupted.json",
            vec![failed("interrupted-fixture-job", Interrupted)],
        ),
        (
            "public-url.json",
            vec![
                started_as("folder-fixture-02"),
                done("folder-fixture-02", "Public", true, true),
            ],
        ),
        (
            "states.json",
            vec![
                started_as("folder-fixture-00"),
                Seen::Job(Answer::Reply(JobStatus {
                    job_id: "folder-fixture-00".into(),
                    state: JobState::Cloning,
                    counts: Counts {
                        objects: Some(6),
                        total_objects: Some(10),
                        received_bytes: Some(1_572_864),
                    },
                    contents: None,
                })),
                started_as("folder-fixture-01"),
                // Cancellation can arrive after registration finished.
                Seen::Cancel(Answer::Reply(JobStatus {
                    job_id: "folder-fixture-01".into(),
                    state: JobState::Done(Added {
                        project_id: "<registered project id>".into(),
                        path: "<workspace folder>/Finished".into(),
                    }),
                    counts: Counts::default(),
                    contents: Some(Contents {
                        has_submodules: false,
                        has_lfs: false,
                    }),
                })),
                refused(KeyReused),
                started_as("folder-fixture-02"),
                Seen::Cancel(Answer::Refused(CancelRefusal::NotCancellable)),
                Seen::Job(Answer::Reply(JobStatus {
                    job_id: "folder-fixture-02".into(),
                    state: JobState::Registering { unsettled: true },
                    counts: Counts::default(),
                    contents: Some(Contents {
                        has_submodules: false,
                        has_lfs: false,
                    }),
                })),
            ],
        ),
        (
            "url-not-public.json",
            vec![
                started_as("folder-fixture-03"),
                failed("folder-fixture-03", UrlNotPublic),
            ],
        ),
        (
            "vault-rate-limited.json",
            vec![
                started_as("folder-fixture-00"),
                failed(
                    "folder-fixture-00",
                    RateLimited {
                        retry_after: Some(std::time::Duration::from_secs(60)),
                    },
                ),
            ],
        ),
        (
            "vault-refusal.json",
            vec![
                started_as("folder-fixture-04"),
                failed("folder-fixture-04", InstallationNotBound),
            ],
        ),
        (
            "watch.json",
            vec![Seen::Notices(vec![cursor(0), cursor(1)])],
        ),
        (
            "workspace-folder-missing.json",
            vec![refused(WorkspaceFolderMissing)],
        ),
    ];
    for (file, expected) in expected {
        let seen: Vec<_> = rows(file).iter().map(seen).collect();
        assert_eq!(seen, expected, "{file}");
    }
}

/// The recordings checked here are every file that
/// `fixtures/project-folder-v1.4/SHA256SUMS` lists, as published with them,
/// and each has the digest listed there.
#[test]
fn the_recordings_are_the_published_set() {
    use sha2::{Digest, Sha256};

    let sums = fixture!("project-folder-v1.4/SHA256SUMS");
    let listed: Vec<(&str, &str)> = sums
        .lines()
        .map(|line| {
            let (digest, file) = line.split_once("  ").unwrap();
            (file, digest)
        })
        .collect();
    assert_eq!(listed.len(), RECORDINGS.len());
    for ((file, digest), (name, text)) in listed.into_iter().zip(RECORDINGS) {
        assert_eq!(file, name);
        let actual: String = Sha256::digest(text.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(actual, digest, "{file}");
    }
}

/// The computer asks the person before it writes a job down, so an answer
/// that nobody confirmed says that nothing was started, whatever kept them
/// from it.
#[test]
fn a_start_nobody_confirmed_is_a_refusal_with_words_of_its_own() {
    let add = |code: &str, detail: Option<Value>| {
        let refusal = Err(CallError::Module(ErrorBody {
            code: code.into(),
            message: "words the app never matches".into(),
            detail,
        }));
        match answer(Op::ProjectFolderAdd, here(refusal), AddRefusal::of, started) {
            Answer::Refused(AddRefusal::NotConfirmed(why)) => why,
            other => panic!("{code}: {other:?}"),
        }
    };
    let because = |reason: &str| Some(json!({ "reason": reason }));
    let unavailable = "operator_presence_unavailable";
    for (code, detail, why, words) in [
        (
            "operator_declined",
            None,
            Unconfirmed::Declined,
            "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed.",
        ),
        (
            unavailable,
            because("timeout"),
            Unconfirmed::Declined,
            "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed.",
        ),
        (
            unavailable,
            None,
            Unconfirmed::CannotAsk,
            "This computer can’t ask you to verify it’s you, so nothing was changed.",
        ),
        (
            unavailable,
            because("no_key"),
            Unconfirmed::NoKey,
            "This computer can’t ask you to verify it’s you, so nothing was changed.",
        ),
        (
            "operator_confirmation_busy",
            None,
            Unconfirmed::Busy,
            "Verify it\u{2019}s you is already open for something else. Answer it, then try again.",
        ),
    ] {
        assert_eq!(add(code, detail), why, "{code}");
        assert_eq!(why.words(None), words, "{code}");
    }
}

#[test]
fn a_refusal_and_a_lost_call_are_kept_apart_from_any_reply() {
    let refusal = |code: &str| {
        Err(CallError::Module(ErrorBody {
            code: code.into(),
            message: "words the app never matches".into(),
            detail: None,
        }))
    };
    let add = |result| answer(Op::ProjectFolderAdd, here(result), AddRefusal::of, started);
    assert_eq!(
        add(refusal("disk_full")),
        Answer::Refused(AddRefusal::Other("disk_full".into()))
    );
    // A call that may have arrived is not one that never left.
    let lost = Err(CallError::OutcomeUnknown(Box::new(std::io::Error::other(
        "connection closed",
    ))));
    assert_eq!(add(lost), Answer::Lost(Lost::Unknown));
    let unsent = crate::wire::conn::paired_module(Op::ProjectComputers).map(|_| Vec::new());
    assert_eq!(add(unsent), Answer::Lost(Lost::NotSent));
    // A start whose reply isn't one whole started job: what it did is
    // unknown, and it is never read as a refusal.
    for body in [
        json!({"job_id": "folder-fixture-00"}),
        json!({"result": {}}),
        json!({"result": {"job_id": ""}}),
        json!({"result": {"job_id": null}}),
        json!({"result": {"job_id": 7}}),
        json!({"result": {"jobId": "folder-fixture-00"}}),
        json!({"result": {"job_id": "folder-fixture-00", "state": "cloning"}}),
        json!({"result": {"code": "folder_exists"}}),
        json!({"result": {"error": {"code": "folder_exists"}}}),
    ] {
        assert_eq!(
            add(Ok(serde_json::to_vec(&body).unwrap())),
            Answer::Unreadable,
            "{body}"
        );
    }
    let cancel = |result| {
        answer(
            Op::ProjectFolderCancel,
            here(result),
            |code, _| CancelRefusal::of(code),
            |body| job_status(body, "folder-fixture-06"),
        )
    };
    assert_eq!(
        cancel(refusal("not_found")),
        Answer::Refused(CancelRefusal::Other("not_found".into()))
    );
}

/// Each request goes to Entorhinal's management surface, and the connection
/// never sends one of them twice by itself.
#[test]
fn each_request_goes_to_entorhinal_on_this_computer_or_the_named_one() {
    for op in [
        Op::ProjectFolderAdd,
        Op::ProjectFolderJob,
        Op::ProjectFolderJobsWatch,
        Op::ProjectFolderCancel,
    ] {
        assert_eq!(op.module(), "entorhinal", "{op:?}");
        assert_eq!(op.far_module(), Some("entorhinal"), "{op:?}");
        assert_eq!(
            crate::wire::projects::is_write(op),
            matches!(op, Op::ProjectFolderAdd | Op::ProjectFolderCancel),
            "only starting and cancelling a job wait for confirmation: {op:?}"
        );
        let (target, _, _) = crate::wire::request(op, &json!({}));
        assert!(
            matches!(target, subc_protocol::RouteTarget::ManagementSurface { ref module_id } if module_id == "entorhinal"),
            "{op:?}"
        );
    }
    let busy = Err(CallError::Module(ErrorBody {
        code: "store_busy".into(),
        message: "busy".into(),
        detail: Some(json!({"retry_after_ms": 10})),
    }));
    // Only Prefrontal's `store_busy` is ever sent again by the connection.
    assert_eq!(crate::wire::busy_wait("entorhinal", &busy), None);
}
