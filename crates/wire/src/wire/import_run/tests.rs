//! Prefrontal's recorded samples of these operations, pinned byte for byte
//! in `fixtures/import-run-app-v1` (see its `PROVENANCE.md`). Each file
//! holds the request and the reply bodies its real handlers gave.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subc_client_rs::CallError;

use super::*;

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/import-run-app-v1")
}

fn bytes(name: &str) -> Vec<u8> {
    std::fs::read(folder().join(name)).unwrap_or_else(|_| panic!("no sample {name}"))
}

fn sample(name: &str) -> Value {
    serde_json::from_slice(&bytes(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// Every sample file, by name.
fn samples() -> Vec<(String, Value)> {
    let mut names: Vec<String> = std::fs::read_dir(folder())
        .expect("the pinned import-run samples")
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".json"))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let value = sample(&name);
            (name, value)
        })
        .collect()
}

/// The sample's first reply body.
fn first(name: &str) -> Value {
    sample(name)["replies"][0].clone()
}

/// A unary reply as Prefrontal's management surface sends it live: the
/// sample's payload inside `{"result": …}`.
fn live(payload: &Value) -> Result<Vec<u8>, CallError> {
    Ok(json!({"result": payload}).to_string().into_bytes())
}

/// A recorded refusal as the module's error.
fn refusal(body: &Value) -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(
        serde_json::from_value(body.clone()).expect("a recorded refusal"),
    ))
}

fn is_refusal(reply: &Value) -> bool {
    reply.get("code").is_some()
}

#[test]
fn import_model_retry_reads_the_recorded_status_acceptance_and_refusal() {
    let status: Value =
        serde_json::from_str(fixture!("import-run-app-v1/status-model-not-usable.json")).unwrap();
    let run = status_reply(live(&status["replies"][0])).unwrap();
    assert_eq!(run.rows.len(), 2);
    let row = &run.rows[1];
    let stop = row.stopped.as_ref().unwrap();
    assert!(stop.retry_model);
    assert_eq!(stop.retryable, Some(true));
    assert_eq!(
        stop.detail.as_ref().unwrap().model,
        Some(RetryModel {
            provider: "anthropic".into(),
            model: "claude".into(),
            variant: Some("fast".into()),
        })
    );

    let accepted: Value =
        serde_json::from_str(fixture!("import-run-app-v1/retry-model-accepted.json")).unwrap();
    let picked = RetryModel {
        provider: "openai".into(),
        model: "gpt-5".into(),
        variant: Some("low".into()),
    };
    let request = retry(&run.import_id, &row.row_id, None, None, Some(&picked));
    assert_eq!(request.params(), &accepted["request"]["params"]);
    let retried = retry_reply(live(&accepted["replies"][0])).unwrap();
    assert_eq!(retried.row_id, row.row_id);
    assert_eq!(retried.state, RowState::Pending);
    assert!(retried.stopped.is_none());

    let refused: Value =
        serde_json::from_str(fixture!("import-run-app-v1/retry-model-not-allowed.json")).unwrap();
    assert_eq!(request.params(), &refused["request"]["params"]);
    let failure = retry_reply(refusal(&refused["replies"][0])).unwrap_err();
    assert!(!failure.may_go_on());
    assert!(matches!(failure, RetryFailure::Refused { code, .. } if code == "model_not_allowed"));
}

/// The set is its producer's bytes: `SHA256SUMS` lists every file but
/// itself and this app's provenance note, and each one matches.
#[test]
fn import_run_pinned_samples_are_the_producers_bytes() {
    let sums = String::from_utf8(bytes("SHA256SUMS")).unwrap();
    let mut listed = BTreeSet::new();
    for line in sums.lines() {
        let (sum, name) = line.split_once("  ").expect("'<sum>  <name>'");
        assert_eq!(hex::encode(Sha256::digest(bytes(name))), sum, "{name}");
        listed.insert(name.to_owned());
    }
    let held: BTreeSet<_> = std::fs::read_dir(folder())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| !matches!(name.as_str(), "SHA256SUMS" | "PROVENANCE.md"))
        .collect();
    assert_eq!(held, listed);
    assert_eq!(listed.len(), 82, "81 samples and the README");
    assert_eq!(
        hex::encode(Sha256::digest(bytes("SHA256SUMS"))),
        "717058dd7c1f0bce857a72356a74e353eedb49ecf80c1a6d880529ac5f902b30",
        "the SHA256SUMS PROVENANCE.md names"
    );
}

/// Every pinned file decodes through the reader the app uses for its live
/// shape: each unary payload inside `{"result": …}`, each refusal as the
/// module's error with its code and sentence, each watch frame bare. No run,
/// row or step is passed over as unreadable.
#[test]
fn import_run_every_pinned_sample_decodes() {
    let all = samples();
    assert_eq!(all.len(), 81, "the pinned set has 81 samples");
    let steps = |row: &Value| row["steps"].as_array().map_or(0, Vec::len);
    let whole = |name: &str, run: &Run, sent: &Value| {
        let rows = sent["rows"].as_array().unwrap();
        assert_eq!(run.rows.len(), rows.len(), "{name}");
        for (read, sent) in run.rows.iter().zip(rows) {
            assert_eq!(read.row_id, sent["rowId"], "{name}");
            assert_eq!(read.steps.len(), steps(sent), "{name}");
        }
    };
    for (name, sample) in &all {
        let method = sample["request"]["method"].as_str().unwrap();
        let replies = sample["replies"].as_array().unwrap();
        assert!(!replies.is_empty(), "{name} has no reply");
        for reply in replies {
            let code = reply["code"].as_str().unwrap_or_default().to_owned();
            let message = reply["message"].as_str().unwrap_or_default().to_owned();
            match method {
                "import.start" if is_refusal(reply) => assert_eq!(
                    start_reply(refusal(reply)),
                    Err(StartFailure::Refused {
                        code,
                        message,
                        project: reply["detail"]["projectId"].as_str().map(str::to_owned),
                        import: reply["detail"]["importId"].as_str().map(str::to_owned),
                        cannot_ask: false,
                    }),
                    "{name}"
                ),
                "import.start" => {
                    let started = start_reply(live(reply)).expect(name);
                    assert_eq!(started.import_id, reply["importId"], "{name}");
                }
                "import.retry" if is_refusal(reply) => assert_eq!(
                    retry_reply(refusal(reply)),
                    Err(RetryFailure::Refused {
                        code,
                        message,
                        cannot_ask: false
                    }),
                    "{name}"
                ),
                "import.retry" => {
                    let row = retry_reply(live(reply)).expect(name);
                    assert_eq!(row.row_id, reply["row"]["rowId"], "{name}");
                    assert_eq!(row.steps.len(), steps(&reply["row"]), "{name}");
                }
                "import.status" if is_refusal(reply) => assert_eq!(
                    status_reply(refusal(reply)),
                    Err(Failure::Refused(code)),
                    "{name}"
                ),
                "import.status" => {
                    let run = status_reply(live(reply)).expect(name);
                    whole(name, &run, &reply["import"]);
                }
                "import.list" if is_refusal(reply) => assert_eq!(
                    list_reply(refusal(reply)),
                    Err(Failure::Refused(code)),
                    "{name}"
                ),
                "import.list" => {
                    let runs = list_reply(live(reply)).expect(name);
                    let sent = reply["imports"].as_array().unwrap();
                    assert_eq!(runs.len(), sent.len(), "{name}");
                    for (run, sent) in runs.iter().zip(sent) {
                        whole(name, run, sent);
                    }
                }
                // A refused watch reaches the app only as how its stream
                // ended, which the source reads by its code.
                "import.watch" if is_refusal(reply) => {
                    assert!(
                        matches!(refusal(reply), Err(CallError::Module(_))),
                        "{name}"
                    );
                }
                "import.watch" => match notice(reply.to_string().as_bytes()).expect(name) {
                    Notice::Run(run) => {
                        assert!(matches!(reply["kind"].as_str(), Some("resync" | "import")));
                        whole(name, &run, &reply["import"]);
                    }
                    Notice::Row(row) => {
                        assert_eq!(reply["kind"], "row", "{name}");
                        assert_eq!(row.steps.len(), steps(&reply["row"]), "{name}");
                    }
                    Notice::Other => panic!("{name}: a frame read as nothing"),
                },
                other => panic!("{name}: an operation this test doesn't know: {other}"),
            }
        }
    }
}

/// The start the app builds is the recorded accepted start, byte for byte,
/// but for what the app sends otherwise: an avatar drawn by the app (the sample
/// leaves the genome to Prefrontal). Each Alfonso names its chat's folder, and its tag is
/// its name in capitals.
#[test]
fn a_start_is_the_recorded_request() {
    let recorded = sample("start-accepted.json");
    let avatar = NewAvatar {
        kind: "creature.classic".into(),
        genome: vec![7; 1_024].into(),
        version: Some(2),
    };
    assert!(avatar.importable());
    let request = start(
        "sample-start",
        &[ProjectStart {
            project_id: "pj-ada".into(),
            chats: Some(ProjectChats {
                head: NewAlfonso {
                    chat: ChatRef {
                        harness: "pi".into(),
                        session: "chat-049".into(),
                    },
                    folder: "/import-sample/nested".into(),
                    name: "Ada".into(),
                    model: Selection {
                        variant: Some("fast".into()),
                        ..Selection::plain("anthropic", "claude")
                    },
                    avatar: avatar.clone(),
                },
                hires: vec![],
            }),
            old_projects: Vec::new(),
        }],
    );
    let sent_head = &request.params()["projects"][0]["head"];
    assert!(
        sent_head.get("persona").is_none(),
        "imported heads leave their persona to Prefrontal"
    );
    let mut wanted = recorded["request"].clone();
    let head = &mut wanted["params"]["projects"][0]["head"];
    head["avatar"]["genome"] = json!(hex::encode(&avatar.genome));
    wanted.sort_all_objects();
    assert_eq!(
        String::from_utf8(request.body()).unwrap(),
        String::from_utf8(serde_json::to_vec(&wanted).unwrap()).unwrap()
    );
    let operation = request.operation();
    assert_eq!(operation.kind, "import.start");
    assert_eq!(operation.target, "sample-start");
}

/// Old projects are named by their ids beside the project they come into, with
/// chats and without, as in the recorded starts.
#[test]
fn a_start_names_old_projects_as_the_recorded_ones_do() {
    let recorded = |name: &str| sample(name)["request"].clone();
    let alone = |name: &str| {
        let wanted = &recorded(name)["params"];
        let project = &wanted["projects"][0];
        let old = project["oldProjects"].as_array().unwrap().iter();
        let sent = start(
            wanted["requestKey"].as_str().unwrap(),
            &[ProjectStart {
                project_id: project["projectId"].as_str().unwrap().into(),
                chats: None,
                old_projects: old.map(|id| id.as_str().unwrap().into()).collect(),
            }],
        );
        (sent.params()["projects"][0].clone(), project.clone())
    };
    let (sent, wanted) = alone("start-knowledge-only-old-projects.json");
    assert_eq!(sent, wanted);
    let (sent, wanted) = alone("start-old-projects.json");
    assert_eq!(sent["oldProjects"], wanted["oldProjects"]);
    // Prefrontal refuses an id that is there twice.
    let refused = refusal(&first("start-duplicate-old-project.json"));
    assert!(matches!(
        start_reply(refused),
        Err(StartFailure::Refused { code, .. }) if code == "invalid_params"
    ));
}

/// Only the avatar types an import takes, each with its own genome length,
/// count as importable.
#[test]
fn an_import_takes_only_its_avatar_layouts() {
    let avatar = |kind: &str, bytes: usize| NewAvatar {
        kind: kind.into(),
        genome: vec![1; bytes].into(),
        version: None,
    };
    assert!(avatar("creature.classic", 1_024).importable());
    assert!(avatar("creature.wild", 16_384).importable());
    assert!(!avatar("creature.classic", 16_384).importable());
    assert!(!avatar("creature.wild", 2).importable());
    assert!(avatar("creature.wild-plus", 16_384).importable());
    assert!(avatar("creature.folded-paper", 16_384).importable());
    assert!(!avatar("creature.folded-paper", 1_024).importable());
    assert!(!avatar("creature.unknown", 16_384).importable());
}

/// An accepted start answers with its run; each refusal keeps its code, its
/// sentence and the project or run its detail names.
#[test]
fn a_start_answers_with_its_run_or_a_coded_refusal() {
    let import = "import-04040404040404040404040404040404";
    assert_eq!(
        start_reply(live(&first("start-accepted.json"))),
        Ok(Started {
            import_id: import.into()
        })
    );
    let refused = |name: &str| match start_reply(refusal(&first(name))) {
        Err(StartFailure::Refused {
            code,
            project,
            import,
            ..
        }) => (code, project, import),
        other => panic!("{name}: {other:?}"),
    };
    let some = |id: &str| Some(id.to_owned());
    assert_eq!(
        refused("start-project-head-pending.json"),
        ("project_head_pending".into(), some("pj-ada"), some(import))
    );
    assert_eq!(
        refused("start-import-in-progress.json"),
        ("import_in_progress".into(), None, some(import))
    );
    assert_eq!(
        refused("start-chat-already-imported.json").0,
        "chat_already_imported"
    );
    assert_eq!(refused("start-too-many-chats.json").0, "too_many_chats");
    assert_eq!(
        start_reply(Ok(first("start-accepted.json").to_string().into_bytes())),
        Err(StartFailure::Unanswered),
        "Prefrontal's unary replies come wrapped"
    );
}

fn run_of(name: &str) -> Run {
    status_reply(live(&first(name))).unwrap_or_else(|failure| panic!("{name}: {failure:?}"))
}

/// A run reads whole, with each row's step, failed step, stop and the row
/// it waits on.
#[test]
fn a_run_reads_row_by_row() {
    let running = run_of("status-running.json");
    assert_eq!(running.state, RunState::Running);
    assert!(!running.state.ended());
    let [knowledge, ada] = &running.rows[..] else {
        panic!("two rows")
    };
    assert_eq!(knowledge.kind, RowKind::Project);
    assert_eq!(ada.role, Some(Role::Head));
    assert_eq!(ada.state, RowState::Waiting);
    assert_eq!(ada.waiting_on.as_ref(), Some(&knowledge.row_id));
    assert_eq!(ada.current(), Some("check"));
    assert_eq!(ada.tag.as_deref(), Some("ADA"));

    let stopped = run_of("status-stopped.json");
    assert_eq!(stopped.state, RunState::Stopped);
    assert!(stopped.state.ended());
    let ada = &stopped.rows[1];
    assert_eq!(ada.failed(), Some("check"));
    let stop = ada.stopped.as_ref().unwrap();
    assert_eq!(stop.code, "already_imported");
    assert_eq!(stop.retryable, Some(false));

    let taken = run_of("status-name-conflict.json");
    let ada = &taken.rows[1];
    assert_eq!(ada.failed(), Some("create"));
    let stop = ada.stopped.as_ref().unwrap();
    assert_eq!(stop.code, "name_conflict");
    assert_eq!(stop.retryable, Some(true));
    assert_eq!(
        stop.detail
            .as_ref()
            .and_then(|detail| detail.holder.as_deref()),
        Some("agent_existing")
    );

    for (sample, code, name, tag) in [
        ("status-invalid-name.json", "invalid_name", "?", "ADA"),
        (
            "status-invalid-tag.json",
            "invalid_tag",
            "Ada",
            "OWNER-INVALID",
        ),
    ] {
        let run = run_of(sample);
        let row = &run.rows[1];
        assert_eq!(run.state, RunState::Stopped, "{sample}");
        assert_eq!(row.state, RowState::Failed, "{sample}");
        assert_eq!(row.failed(), Some("create"), "{sample}");
        assert_eq!(row.name.as_deref(), Some(name), "{sample}");
        assert_eq!(row.tag.as_deref(), Some(tag), "{sample}");
        let stop = row.stopped.as_ref().unwrap();
        assert_eq!(stop.code, code, "{sample}");
        assert_eq!(stop.retryable, Some(true), "{sample}");
    }

    let unresolved = run_of("status-unresolved-workspace.json");
    let stop = unresolved.rows[1].stopped.as_ref().unwrap();
    assert_eq!(stop.code, "unresolved_workspace");
    assert_eq!(stop.retryable, Some(false));
    // The service supplies an owner message, not a holder or runner code.
    assert_eq!(stop.detail, Some(StopDetail::default()));

    let done = run_of("status-done.json");
    assert_eq!(done.state, RunState::Done);
    assert_eq!(done.rows[1].agent_id.as_deref(), Some("agent_imported"));

    // An unknown word is kept, and a row this app can't read costs only
    // itself.
    let mut odd = first("status-running.json");
    odd["import"]["state"] = json!("paused");
    odd["import"]["rows"][0]["steps"][0]["state"] = json!("skipped");
    odd["import"]["rows"][1]["state"] = json!(7);
    let read = status_reply(live(&odd)).unwrap();
    assert_eq!(read.state, RunState::Other("paused".into()));
    assert!(!read.state.ended());
    assert_eq!(read.rows.len(), 1);
    assert_eq!(
        read.rows[0].steps[0].state,
        RowState::Other("skipped".into())
    );
    let mut listed = first("list.json");
    listed["imports"]
        .as_array_mut()
        .unwrap()
        .push(json!({"importId": 3}));
    assert_eq!(list_reply(live(&listed)).unwrap().len(), 1);
}

/// The frames of a recorded watch, each as the stream carries it.
fn frames(name: &str) -> Vec<Notice> {
    sample(name)["replies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|frame| notice(frame.to_string().as_bytes()).expect(name))
        .collect()
}

/// The watch's first frame is the whole run, then each row frame changes
/// only its row, and the last frame is the ended run.
#[test]
fn a_watch_takes_the_run_then_each_row() {
    let mut changes = frames("watch-row-changes.json").into_iter();
    let mut followed = Followed::default();
    let opening = changes.next().unwrap();
    assert!(followed.apply(opening.clone()));
    assert!(
        !followed.apply(opening),
        "the same run again changes nothing"
    );
    assert!(followed.apply(changes.next().unwrap()));
    let held = followed.run.as_ref().unwrap();
    assert_eq!(held.rows[0].state, RowState::Running);
    assert_eq!(held.rows[1].state, RowState::Waiting);
    for frame in changes {
        followed.apply(frame);
    }
    let held = followed.run.as_ref().unwrap();
    assert_eq!(held, &run_of("status-done.json"));
    assert!(held.state.ended());

    let mut followed = Followed::default();
    for frame in frames("watch-name-conflict.json") {
        followed.apply(frame);
    }
    assert_eq!(
        followed.run.as_ref(),
        Some(&run_of("status-name-conflict.json"))
    );
    let mut followed = Followed::default();
    for frame in frames("watch-unresolved-workspace.json") {
        followed.apply(frame);
    }
    assert_eq!(
        followed.run.as_ref(),
        Some(&run_of("status-unresolved-workspace.json"))
    );

    assert_eq!(notice(br#"{"kind": "heartbeat"}"#).unwrap(), Notice::Other);
    assert!(notice(b"not json").is_err());
}

/// Try again sends just the replacements given, and decodes the pending
/// row with those replacements. A refusal keeps its sentence for diagnostics.
#[test]
fn try_again_names_its_row_and_any_replacements() {
    for (fixture, name, tag, new_name, new_tag) in [
        ("retry-accepted.json", Some("Ada"), None, "Ada", "ADA"),
        ("retry-invalid-tag.json", None, Some("ADA"), "Ada", "ADA"),
        (
            "retry-name-and-tag-accepted.json",
            Some("Ada"),
            Some("Ada"),
            "Ada",
            "Ada",
        ),
    ] {
        let recorded = sample(fixture);
        let params = &recorded["request"]["params"];
        let import = params["importId"].as_str().unwrap();
        let row = params["rowId"].as_str().unwrap();
        let request = retry(import, row, name, tag, None);
        let mut wanted = recorded["request"].clone();
        wanted.sort_all_objects();
        assert_eq!(
            String::from_utf8(request.body()).unwrap(),
            wanted.to_string(),
            "{fixture}"
        );
        assert_eq!(request.operation().target, row);
        let answered = retry_reply(live(&recorded["replies"][0]))
            .expect("Try again's recorded answer reads as its row");
        assert_eq!(answered.row_id, row);
        assert_eq!(answered.state, RowState::Pending);
        assert_eq!(answered.name.as_deref(), Some(new_name), "{fixture}");
        assert_eq!(answered.tag.as_deref(), Some(new_tag), "{fixture}");
    }
    assert_eq!(
        retry("run", "row", None, None, None).params(),
        &json!({"importId": "run", "rowId": "row"})
    );
    assert_eq!(
        retry_reply(refusal(&first("retry-row-not-retryable.json"))),
        Err(RetryFailure::Refused {
            code: "row_not_retryable".into(),
            message: "That row stopped for a reason trying again can't fix.".into(),
            cannot_ask: false,
        })
    );
}

/// The existing head isn't a chat in this import. Both hires name it by
/// agent id. A later watch frame can change that supervisor or clear it.
#[test]
fn a_hire_names_its_supervisor_by_id() {
    assert!(
        run_of("status-done.json")
            .rows
            .iter()
            .all(|row| row.supervisor_agent_id.is_none())
    );
    let run = run_of("status-under-existing-head.json");
    assert_eq!(run.rows.len(), 3);
    assert_eq!(run.rows[0].kind, RowKind::Project);
    for (row, name) in run.rows[1..].iter().zip(["Bob", "Carol"]) {
        assert_eq!(row.name.as_deref(), Some(name));
        assert_eq!(row.role, Some(Role::Hire));
        assert_eq!(row.supervisor_agent_id.as_deref(), Some("agent_imported"));
    }
    let supervisor = |id: Value| {
        let mut frame = sample("watch-row-changes.json")["replies"][13].clone();
        frame["row"]["supervisorAgentId"] = id;
        match notice(frame.to_string().as_bytes()).unwrap() {
            Notice::Row(row) => row.supervisor_agent_id,
            other => panic!("a row frame, not {other:?}"),
        }
    };
    assert_eq!(
        supervisor(json!("agent_other")).as_deref(),
        Some("agent_other")
    );
    assert_eq!(supervisor(Value::Null), None);
}

/// A finished project's row says how many memories and notes are there. Each
/// count is read on its own, and a missing or strange one leaves the row
/// readable; those are written by hand, for no sample has them.
#[test]
fn a_projects_row_names_what_it_brought_count_by_count() {
    let with = |brought: Value| {
        let mut reply = first("status-knowledge-only-done.json");
        reply["import"]["rows"][0]["brought"] = brought;
        let run = status_reply(live(&reply)).unwrap();
        assert_eq!(run.rows.len(), 1, "the row reads whatever `brought` is");
        run.rows[0].brought
    };
    let counts = |memories, notes| Some(Brought { memories, notes });
    for (sample, brought) in [
        (
            "status-knowledge-only-done.json",
            counts(Some(812), Some(14)),
        ),
        (
            "status-chat-after-knowledge-done.json",
            counts(Some(812), Some(14)),
        ),
        ("status-knowledge-only-running.json", None),
        ("status-knowledge-only-stopped.json", None),
    ] {
        assert_eq!(run_of(sample).rows[0].brought, brought, "{sample}");
    }
    assert_eq!(with(json!({"notes": 0})), counts(None, Some(0)));
    assert_eq!(
        with(json!({"memories": "many", "notes": 3, "primers": 1})),
        counts(None, Some(3))
    );
    assert_eq!(with(json!({})), counts(None, None));
    assert_eq!(with(json!(812)), None);
    assert_eq!(with(Value::Null), None);
}

/// A stop for `persona_install_failed` can carry `reason` and `package` in
/// `detail`. Each is optional on its own, and an unfamiliar shape of either
/// reads as absent without losing the row, its stop or its sentence — over
/// both a reply wrapped in `result` and a bare watch frame.
#[test]
fn a_persona_install_stop_reads_its_reason_and_package() {
    const MESSAGE: &str =
        "The publisher of this persona has to be trusted before it can be installed.";
    let base = first("status-name-conflict.json")["import"]["rows"][1].clone();
    assert!(base.is_object(), "the recorded sample has a chat row");

    // Reads `detail` through both decoders and checks that the row itself
    // always survives whole.
    let read = |detail: Option<Value>| -> (Option<StopDetail>, Vec<Row>) {
        let mut row = base.clone();
        row["stopped"] = json!({
            "code": "persona_install_failed",
            "retryable": true,
            "message": MESSAGE,
        });
        if let Some(detail) = detail {
            row["stopped"]["detail"] = detail;
        }
        let mut reply = first("status-name-conflict.json").clone();
        reply["import"]["rows"][1] = row.clone();
        let run = status_reply(live(&reply)).expect("a live status reply reads");
        assert_eq!(run.rows.len(), 2, "the unary reply keeps both rows");
        let from_status = run.rows[1].clone();
        assert_eq!(from_status.row_id, base["rowId"].as_str().unwrap());
        assert_eq!(from_status.state, RowState::Failed);
        assert_eq!(
            from_status.steps.len(),
            base["steps"].as_array().unwrap().len()
        );

        let frame = json!({"kind": "row", "row": row});
        let from_watch = match notice(frame.to_string().as_bytes()).expect("a bare row frame reads")
        {
            Notice::Row(row) => *row,
            other => panic!("expected a row frame, got {other:?}"),
        };
        assert_eq!(from_watch, from_status, "watch frame and status agree");

        let stop = from_status.stopped.expect("the row keeps its stop");
        assert_eq!(stop.code, "persona_install_failed");
        assert_eq!(stop.retryable, Some(true));
        assert_eq!(stop.message.as_deref(), Some(MESSAGE));
        (stop.detail, run.rows)
    };

    // No detail at all, or null detail.
    for detail in [None, Some(Value::Null)] {
        assert_eq!(read(detail).0, None);
    }

    // Both members, one of them, or an empty object, with unrelated members
    // passed over.
    let reason = json!("publisher_trust_required");
    let package = json!("@cortexkit/persona-swe-head");
    for (detail, want_reason, want_package) in [
        (
            json!({"reason": reason, "package": package, "other": 7}),
            Some("publisher_trust_required"),
            Some("@cortexkit/persona-swe-head"),
        ),
        (
            json!({"reason": "pick_invalid"}),
            Some("pick_invalid"),
            None,
        ),
        (
            json!({"package": "@cortexkit/persona-swe-head"}),
            None,
            Some("@cortexkit/persona-swe-head"),
        ),
        (json!({}), None, None),
    ] {
        let stop_detail = read(Some(detail)).0.expect("an object detail is read");
        assert_eq!(stop_detail.reason.as_deref(), want_reason);
        assert_eq!(stop_detail.package.as_deref(), want_package);
    }

    // Odd shapes of `reason` leave `package` readable and the row in place.
    for odd in [
        Value::Null,
        json!(42),
        json!(true),
        json!(["publisher_trust_required"]),
        json!({"code": "publisher_trust_required"}),
    ] {
        let detail = read(Some(json!({"reason": odd, "package": package})))
            .0
            .unwrap();
        assert_eq!(detail.reason, None);
        assert_eq!(
            detail.package.as_deref(),
            Some("@cortexkit/persona-swe-head")
        );
    }

    // Odd shapes of `package` leave `reason` readable and the row in place.
    for odd in [
        Value::Null,
        json!(17),
        json!(false),
        json!(["@cortexkit/persona-swe-head"]),
        json!({"name": "@cortexkit/persona-swe-head"}),
    ] {
        let detail = read(Some(json!({"reason": reason, "package": odd})))
            .0
            .unwrap();
        assert_eq!(detail.reason.as_deref(), Some("publisher_trust_required"));
        assert_eq!(detail.package, None);
    }
}

/// A lost answer, and the refusal of a row that isn't stopped, say nothing
/// of whether the row goes on. Every other recorded refusal does.
#[test]
fn a_try_again_without_a_clear_answer_may_have_started_the_row() {
    let may = |reply| retry_reply(reply).unwrap_err().may_go_on();
    assert!(may(Err(CallError::OutcomeUnknown("gone".into()))));
    let failed = json!({"code": "store_unavailable", "message": "The store failed."});
    assert!(may(refusal(&failed)));
    for (name, sample) in samples() {
        let body = &sample["replies"][0];
        if name.starts_with("retry-") && body.get("code").is_some() {
            let unclear = name == "retry-row-not-failed.json";
            assert_eq!(may(refusal(body)), unclear, "{name}");
        }
    }
    let run = run_of("status-stopped.json");
    let stopped = |row: &&Row| row.state == RowState::Failed;
    let failed = run.rows.iter().find(stopped).expect("a stopped row");
    assert!(!retry_went_through(&run, &failed.row_id));
    let mut later = run.clone();
    for state in [RowState::Pending, RowState::Running, RowState::Done] {
        let row = later
            .rows
            .iter_mut()
            .find(|row| row.row_id == failed.row_id);
        row.unwrap().state = state;
        assert!(retry_went_through(&later, &failed.row_id));
    }
}
