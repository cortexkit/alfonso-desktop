use std::{cell::RefCell, fs, path::PathBuf};

use serde_json::json;

use super::*;

mod follow;
mod paired;

#[test]
fn a_restore_waits_for_the_password_prompt_not_the_read_deadline() {
    assert_eq!(
        options(Op::AgentArchive).timeout,
        std::time::Duration::from_secs(300)
    );
    assert_eq!(
        options(Op::AgentArchiveStatus).timeout,
        call_options().timeout
    );
    assert_eq!(
        options(Op::AgentRestore).timeout,
        std::time::Duration::from_secs(300)
    );
    assert_eq!(
        options(Op::AgentRestoreStatus).timeout,
        call_options().timeout
    );
}

#[test]
fn deleting_an_archive_waits_for_the_person_without_delaying_list_reads() {
    assert_eq!(options(Op::ArchiveDelete).timeout.as_secs(), 300);
    assert_eq!(options(Op::ArchiveList).timeout, call_options().timeout);
    assert_eq!(options(Op::ArchiveTicket).timeout, call_options().timeout);
}

fn root(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn read(path: PathBuf) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn ok<T: DeserializeOwned>(record: &Value) -> T {
    body(&bytes(record)).unwrap_or_else(|error| panic!("{error:?}: {record}"))
}

fn refused(reply: &Value) -> Refusal {
    let Err(Error::Refused(refused)) = body::<Value>(&bytes(reply)) else {
        panic!("not decoded as a refusal: {reply}");
    };
    assert_eq!(json!(refused.code), reply["code"]);
    assert_eq!(
        refused.detail.as_ref().unwrap_or(&Value::Null),
        &reply["detail"]
    );
    refused
}

#[test]
fn archive_entorhinal_published_calls_decode() {
    let mut has_target = false;
    for file in [
        "admission",
        "race",
        "restore-failures",
        "roundtrip",
        "source-failures",
    ] {
        let records = read(root("agent-archive-v1").join(format!("{file}.json")));
        for record in records.as_array().unwrap() {
            let op = record["op"].as_str().unwrap();
            let reply = &record["reply"];
            let request = &record["request"];
            let cut = || request["cut_id"].as_str().unwrap();
            let agent = || request["agent_id"].as_str().unwrap();
            let request_key = || request["request_key"].as_str().unwrap();
            if let Some(frames) = record["frames"].as_array() {
                assert!(matches!(op, "agent.archive_watch" | "agent.restore_watch"));
                assert_eq!(*request, cut_params(cut()));
                assert_eq!(frames.last().unwrap()["type"], "StreamEnd");
                let statuses = frames[..frames.len() - 1]
                    .iter()
                    .map(|frame| {
                        assert_eq!(frame["type"], "StreamData");
                        let status = ok::<Status>(&frame["body"]);
                        assert_eq!(status.cut_id, cut());
                        status
                    })
                    .collect::<Vec<_>>();
                assert!(matches!(
                    statuses.last().unwrap().state,
                    Stage::Done | Stage::Failed { .. }
                ));
            } else if reply.get("code").is_some() {
                refused(reply);
            } else if let Some(label) = record
                .get("file_label")
                .or_else(|| record.get("restore_display_label"))
            {
                assert!(!ok::<Label>(label).agent_id.is_empty());
            } else if let Some(plan) = record.get("sealed_plan") {
                assert!(!plan["participants"].as_array().unwrap().is_empty());
            } else {
                match op {
                    "agent.archive" | "agent.restore" => {
                        assert!(!ok::<Started>(reply).cut_id.is_empty());
                        let ticket = request["protection"]["ticket"]
                            .as_str()
                            .map(|s| Ticket::from(s.to_owned()));
                        let params = if op == "agent.archive" {
                            archive_params(agent(), request_key(), ticket.as_ref())
                        } else {
                            restore_params(
                                agent(),
                                request["archive_id"].as_str().unwrap(),
                                request_key(),
                                ticket.as_ref(),
                            )
                        };
                        assert_eq!(params, *request);
                    }
                    "agent.archive_status" | "agent.restore_status" => {
                        assert_eq!(ok::<Status>(reply).cut_id, cut());
                        assert_eq!(*request, cut_params(cut()));
                    }
                    "agent.archive_cancel" | "agent.restore_cancel" => {
                        assert_eq!(ok::<Cancelled>(reply).cut_id, cut());
                        assert_eq!(*request, cancel_params(cut(), request_key()));
                    }
                    "agent.archive_targets" => {
                        let targets = ok::<Targets>(reply);
                        assert_eq!(targets.agent_id, agent());
                        assert_eq!(*request, targets_params(agent()));
                        assert_eq!(targets.protection, TargetProtection::AccountKeys);
                        has_target |= targets.targets.iter().any(|target| target.can_take);
                    }
                    "agent.archives" => {
                        let _: Operations = ok(reply);
                        assert_eq!(*request, operations_params());
                    }
                    "agent.move_refs" => {
                        assert_eq!(reply["result"]["cutId"], request["cutId"]);
                        assert!(reply["result"]["refs"].is_array());
                    }
                    "agent.where" | "agent.session_residence" => {
                        assert!(reply["result"].is_object(), "{file}: {record}");
                    }
                    _ => panic!("unaccounted record in {file}: {record}"),
                }
            }
        }
    }
    assert!(has_target, "at least one recorded list has a usable target");
}

#[test]
fn archive_engram_published_calls_decode() {
    let mut count = 0;
    for entry in fs::read_dir(root("engram-archive-v1")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let sample = read(path.clone());
        let method = sample["method"].as_str().unwrap();
        let reply = &sample["reply"];
        if reply.get("code").is_some() {
            refused(reply);
        } else {
            match method {
                "archive.list" => {
                    ok::<Listing>(reply);
                }
                "archive.read" => {
                    ok::<Chunk>(reply);
                }
                "archive.ticket" if reply["result"]["label"].is_object() => {
                    ok::<RestoreTicket>(reply);
                }
                "archive.ticket" => {
                    ok::<ArchiveTicket>(reply);
                }
                "archive.delete" => {
                    ok::<Deleted>(reply);
                }
                "archive.import_begin" => {
                    ok::<Upload>(reply);
                }
                "archive.import_append" => {
                    ok::<Appended>(reply);
                }
                "archive.import_status" => {
                    ok::<UploadStatus>(reply);
                }
                "archive.import_commit" => {
                    ok::<Imported>(reply);
                }
                // These are interactions between the modules, never desktop requests.
                _ if !method.starts_with("archive.") => {
                    assert!(reply["result"].is_object(), "{path:?}")
                }
                _ => panic!("unknown archive fixture {path:?}"),
            }
        }
        count += 1;
    }
    assert_eq!(
        count, 88,
        "every published Engram record must be accounted for"
    );
}

fn success(result: Value) -> Result<Vec<u8>, Error> {
    Ok(bytes(&json!({"result":result})))
}

#[tokio::test]
async fn archive_import_reads_landed_offset_after_lost_reply() {
    let data = vec![0x3e; CHUNK_BYTES + 2];
    let calls = RefCell::new(Vec::new());
    let imported = transfer::import_with("kept", &data, ImportPress::First, async |op, params| {
        calls.borrow_mut().push(op);
        match op {
            Op::ArchiveImportBegin => {
                assert_eq!(params, json!({"callerKey":"kept","size":CHUNK_BYTES + 2}));
                success(json!({"uploadId":"upload"}))
            }
            Op::ArchiveImportAppend if params["offset"] == 0 => {
                assert_eq!(params["bytes"].as_str().unwrap(), "3e".repeat(CHUNK_BYTES));
                Err(Error::Unanswered { maybe_sent: true })
            }
            Op::ArchiveImportStatus => {
                assert_eq!(params, json!({"uploadId":"upload"}));
                success(json!({"landed":CHUNK_BYTES,"size":CHUNK_BYTES+2,"state":"open"}))
            }
            Op::ArchiveImportAppend => {
                assert_eq!(
                    params,
                    json!({"uploadId":"upload","offset":CHUNK_BYTES,"bytes":"3e3e"})
                );
                success(json!({"landed":CHUNK_BYTES+2}))
            }
            Op::ArchiveImportCommit => {
                use sha2::{Digest, Sha256};
                assert_eq!(
                    params,
                    json!({"uploadId":"upload","sha256":format!("{:x}", Sha256::digest(&data))})
                );
                success(json!({"archiveId":"already-here"}))
            }
            other => panic!("unexpected call {other:?}"),
        }
    })
    .await;
    assert!(
        matches!(&imported, Ok(answer) if answer.archive_id == "already-here"),
        "the landed-offset read must recover the lost append, got {imported:?}"
    );
    assert_eq!(
        calls.into_inner(),
        [
            Op::ArchiveImportBegin,
            Op::ArchiveImportAppend,
            Op::ArchiveImportStatus,
            Op::ArchiveImportAppend,
            Op::ArchiveImportCommit
        ]
    );
}

#[tokio::test]
async fn archive_import_does_not_repeat_an_append_until_another_press() {
    let calls = RefCell::new(Vec::new());
    let result = transfer::import_with("kept", b"ab", ImportPress::First, async |op, _| {
        calls.borrow_mut().push(op);
        match op {
            Op::ArchiveImportBegin => success(json!({"uploadId":"u"})),
            Op::ArchiveImportAppend => Err(Error::Unanswered { maybe_sent: true }),
            Op::ArchiveImportStatus => success(json!({"landed":0,"size":2,"state":"open"})),
            other => panic!("recovery sent {other:?}"),
        }
    })
    .await;
    assert!(matches!(
        result,
        Err(Error::Unanswered { maybe_sent: true })
    ));
    assert_eq!(
        calls.replace(Vec::new()),
        [
            Op::ArchiveImportBegin,
            Op::ArchiveImportAppend,
            Op::ArchiveImportStatus
        ]
    );
    let result = transfer::import_with("kept", b"ab", ImportPress::Resume, async |op, params| {
        calls.borrow_mut().push(op);
        match op {
            Op::ArchiveImportBegin => {
                assert_eq!(params["callerKey"], "kept");
                success(json!({"uploadId":"u"}))
            }
            Op::ArchiveImportStatus => success(json!({"landed":1,"size":2,"state":"open"})),
            Op::ArchiveImportAppend => {
                assert_eq!(params, json!({"uploadId":"u","offset":1,"bytes":"62"}));
                success(json!({"landed":2}))
            }
            Op::ArchiveImportCommit => success(json!({"archiveId":"same-copy"})),
            other => panic!("resume sent {other:?}"),
        }
    })
    .await
    .unwrap();
    assert_eq!(result.archive_id, "same-copy");
    assert_eq!(
        calls.into_inner(),
        [
            Op::ArchiveImportBegin,
            Op::ArchiveImportStatus,
            Op::ArchiveImportAppend,
            Op::ArchiveImportCommit
        ]
    );
}

#[tokio::test]
async fn archive_save_checks_size_digest_and_chunk_boundaries() {
    use sha2::{Digest, Sha256};
    let data = vec![43; CHUNK_BYTES + 1];
    let hash = format!("{:x}", Sha256::digest(&data));
    let reads = RefCell::new(Vec::new());
    for (bad_size, bad_digest) in [(false, false), (true, false), (false, true)] {
        let mut progress = Vec::new();
        let result = transfer::save_copy_using(
            "copy",
            async |op, params| {
                assert_eq!(op, Op::ArchiveRead);
                let offset = params["offset"].as_u64().unwrap() as usize;
                assert_eq!(params["length"], CHUNK_BYTES);
                reads.borrow_mut().push(offset);
                let end = (offset + CHUNK_BYTES).min(data.len());
                let total = data.len() + usize::from(bad_size && offset > 0);
                let mut chunk = hex::encode(&data[offset..end]);
                if bad_digest && offset > 0 {
                    chunk = "00".into();
                }
                success(json!({"bytes":chunk,"totalSize":total,"sha256":hash}))
            },
            |offset, size| progress.push((offset as usize, size as usize)),
        )
        .await;
        if bad_size || bad_digest {
            assert_eq!(result, Err(Error::InvalidBytes));
            assert_eq!(progress, [(CHUNK_BYTES, data.len())]);
        } else {
            assert_eq!(result.unwrap(), data);
            assert_eq!(
                progress,
                [(CHUNK_BYTES, data.len()), (data.len(), data.len())]
            );
        }
        assert_eq!(reads.replace(Vec::new()), [0, CHUNK_BYTES]);
    }
}

#[test]
fn archive_phone_request_fixtures_use_the_existing_chat_operations() {
    for (file, op) in [
        ("01-page", Op::OccipitalTranscriptPage),
        ("02-details", Op::OccipitalSessionDetails),
        ("03-send", Op::OccipitalSendMessage),
    ] {
        let request =
            read(root("phone-reader-archived-v1").join(format!("{file}-archived.request.json")));
        assert_eq!(request["method"], op.name());
        assert_eq!(request["params"]["session"], "ses_head");
    }
}
