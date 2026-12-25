use super::*;
use sha2::{Digest as _, Sha256};
use std::{fs, path::PathBuf};
use subc_protocol::RouteTarget;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/mc-app-read-samples-v18")
}

fn sample(name: &str) -> Value {
    serde_json::from_slice(&fs::read(root().join(format!("{name}.json"))).unwrap()).unwrap()
}

fn response(name: &str) -> Vec<u8> {
    serde_json::to_vec(&sample(name)["response"]).unwrap()
}

fn project(owner: &str) -> Owner {
    Owner {
        level: Level::Project,
        owner: Some(owner.into()),
    }
}

fn global() -> Owner {
    Owner {
        level: Level::Global,
        owner: None,
    }
}
fn limit(limit: u32) -> Paging {
    Paging {
        limit: Some(limit),
        cursor: None,
    }
}

fn checked<T: DeserializeOwned>(name: &str, read: &Read<T>) -> Reply<T> {
    let fixture = sample(name);
    let (target, _, body) = request(read.op, &read.params);
    assert_eq!(read.op.module(), "magic-context");
    assert!(
        matches!(target, RouteTarget::InternalService { module_id, service_id }
        if module_id == "magic-context" && service_id == "mc-app-read")
    );
    assert_eq!(
        body,
        serde_json::to_vec(&fixture["request"]).unwrap(),
        "{name} request bytes"
    );
    let reply = read
        .decode(&serde_json::to_vec(&fixture["response"]).unwrap())
        .unwrap();
    assert_eq!(reply.schema, 1);
    assert_eq!(reply.op, read.op.name());
    assert_eq!(reply.as_of_ms, 1_700_000_000_000);
    reply
}

fn refused<T: DeserializeOwned>(name: &str, read: Read<T>, expected: RefusalKind) {
    let fixture = sample(name);
    let (_, _, body) = request(read.op, &read.params);
    assert_eq!(
        body,
        serde_json::to_vec(&fixture["request"]).unwrap(),
        "{name}"
    );
    assert_eq!(
        read.decode(&response(name)).err(),
        Some(Failure::Refused {
            kind: expected,
            message: fixture["response"]["error"]["message"]
                .as_str()
                .unwrap()
                .into(),
        }),
        "{name}"
    );
}

#[test]
fn pinned_bytes_match_producer_manifest() {
    let manifest = fs::read(root().join("SHA256SUMS")).unwrap();
    assert_eq!(
        format!("{:x}", Sha256::digest(&manifest)),
        "880662f79e874bc51e0ef2ae05cb6a4bba276bb692d1d0b437ee32c083a6d5f1"
    );
    let mut names = std::collections::BTreeSet::new();
    for line in std::str::from_utf8(&manifest).unwrap().lines() {
        let (hash, name) = line.split_once("  ").unwrap();
        assert!(names.insert(name.to_owned()));
        assert_eq!(
            format!("{:x}", Sha256::digest(fs::read(root().join(name)).unwrap())),
            hash,
            "{name}"
        );
    }
    let actual: std::collections::BTreeSet<_> = fs::read_dir(root())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".json"))
        .collect();
    assert_eq!(names, actual);
    assert_eq!(names.len(), 93);
    assert_eq!(
        format!(
            "{:x}",
            Sha256::digest(fs::read(root().join("README.md")).unwrap())
        ),
        "f16d9d88c396fa6ff18fdc5ad3f7f15d7750cde98e641d4fa9798f6cac563fa6"
    );
}

#[test]
fn stats_keep_global_pending_counts_distinct_from_absence() {
    let stats = checked("memories-stats", &stats(project("pj-sample"))).data;
    assert_eq!((stats.total, stats.by_category.len()), (8, 5));
    assert_eq!(
        stats.by_category["swe:project-rules"],
        CategoryCount {
            active: 1,
            permanent: 1,
            archived: 0
        }
    );
    assert_eq!(stats.by_category["swe:architecture"].archived, 1);
    assert_eq!(stats.pending_observations, None);
    let global = checked("memories-stats-global", &super::stats(global())).data;
    assert_eq!(
        (
            global.level,
            global.owner.as_str(),
            global.total,
            global.pending_observations
        ),
        (Level::Global, "self", 2, Some(3))
    );
    assert_eq!(global.by_category["base:preferences"].active, 2);
    let empty = checked("memories-stats-empty", &super::stats(project("pj-empty"))).data;
    assert_eq!(empty.total, 0);
    assert!(empty.by_category.is_empty());
    refused(
        "memories-stats-unknown",
        super::stats(project("pj-unknown")),
        RefusalKind::ProjectUnknown,
    );
}

#[test]
fn memory_pages_preserve_flags_full_text_and_continuation() {
    let first = page(project("pj-sample"), MemoryFilter::default(), limit(3));
    let reply = checked("memories-page", &first).data;
    assert_eq!(
        reply.memories.iter().map(|m| m.id).collect::<Vec<_>>(),
        [2, 6, 3]
    );
    assert_eq!(reply.level, Level::Project);
    assert_eq!(reply.owner, "pj-sample");
    let m = &reply.memories[0];
    assert_eq!(
        m.content,
        "The head is rebuilt only when the provider cache is already lost."
    );
    assert_eq!(
        (m.created_at, m.updated_at, m.expires_at),
        (
            1_700_000_002_000,
            1_700_000_200_000,
            Some(4_102_444_800_000)
        )
    );
    assert!(m.shareable);
    assert_eq!(
        (m.safety_critical, m.embedded, m.importance),
        (None, Some(false), Some(50))
    );
    assert_eq!(reply.memories[2].safety_critical, Some(false));
    let second = page(
        project("pj-sample"),
        MemoryFilter::default(),
        Paging {
            limit: Some(3),
            cursor: reply.next,
        },
    );
    let reply = checked("memories-page-2", &second).data;
    assert_eq!(
        reply.memories.iter().map(|m| m.id).collect::<Vec<_>>(),
        [4, 7, 1]
    );
    assert!(reply.next.is_none());
    assert!(reply.memories[1].sensitive);
    assert_eq!(reply.memories[1].safety_critical, Some(true));
    assert_eq!(reply.memories[1].status, "permanent");
    let agent = &reply.memories[2];
    assert_eq!(
        (
            agent.cue.as_deref(),
            agent.embedded,
            agent.seen_count,
            agent.retrieval_count
        ),
        (Some("release from root"), Some(true), 3, 7)
    );
    let empty = checked(
        "memories-page-empty",
        &page(
            project("pj-empty"),
            MemoryFilter::default(),
            Paging::default(),
        ),
    )
    .data;
    assert!(empty.memories.is_empty());
    assert_eq!(empty.next, None);
    let global = checked(
        "memories-page-global",
        &page(global(), MemoryFilter::default(), Paging::default()),
    )
    .data;
    assert_eq!(
        global.memories.iter().map(|m| m.id).collect::<Vec<_>>(),
        [21, 20]
    );
    assert_eq!(global.memories[0].embedded, None);
    assert!(global.memories[0].sensitive);
    assert_eq!(
        global.memories[1].source.project.as_deref(),
        Some("pj-sample")
    );
    let search = checked(
        "memories-page-search",
        &page(
            project("pj-sample"),
            MemoryFilter {
                status: Some("all".into()),
                text: Some("execute threshold".into()),
                category: None,
            },
            Paging::default(),
        ),
    )
    .data;
    assert_eq!(
        search
            .memories
            .iter()
            .map(|m| (m.id, m.status.as_str()))
            .collect::<Vec<_>>(),
        [(6, "active"), (5, "archived")]
    );
    refused(
        "memories-page-bad-cursor",
        page(
            project("pj-sample"),
            MemoryFilter {
                status: Some("archived".into()),
                ..Default::default()
            },
            Paging {
                cursor: second.params["cursor"].as_str().map(str::to_owned),
                limit: None,
            },
        ),
        RefusalKind::BadCursor,
    );
}

#[test]
fn memory_details_attribute_all_writers_and_merges() {
    for (sample, id, writer, reason, at) in [
        (
            "memories-get-agent",
            1,
            Writer::Agent,
            "ctx_memory_update",
            1_700_000_100_000,
        ),
        (
            "memories-get-summary",
            2,
            Writer::Summary,
            "edit",
            1_700_000_200_000,
        ),
        (
            "memories-get-dreamer",
            3,
            Writer::Dreamer,
            "classify-memories",
            1_700_003_690_000,
        ),
        (
            "memories-get-person",
            4,
            Writer::Person,
            "dashboard_edit",
            1_700_000_300_000,
        ),
    ] {
        let detail = checked(sample, &get(id)).data.memory;
        assert_eq!(detail.memory.id, id);
        assert!(detail.merged_from.is_empty());
        assert_eq!(detail.superseded_by, None);
        assert_eq!(detail.history.len(), 1);
        let history = &detail.history[0];
        assert_eq!(history.writer, Some(writer));
        assert_eq!(
            (history.reason.as_str(), history.at, history.revision),
            (reason, at, Some(2))
        );
        assert_eq!(
            history.after.as_deref(),
            Some(detail.memory.content.as_str())
        );
        assert!(history.before.as_ref().is_some_and(|text| !text.is_empty()));
        if id == 3 {
            assert_eq!(
                (history.run_id, history.task.as_deref()),
                (Some(2), Some("swe:classify-memories"))
            );
        } else {
            assert_eq!((history.run_id, history.task.as_deref()), (None, None));
        }
    }
    let merged = checked("memories-get-merged", &get(6)).data.memory;
    assert_eq!(merged.merged_from, [5, 6]);
    assert_eq!(merged.memory.id, 6);
    assert_eq!(merged.history[0].writer, Some(Writer::Agent));
    let empty = checked("memories-get-no-history", &get(7)).data.memory;
    assert!(empty.history.is_empty());
    assert!(empty.memory.sensitive);
    assert_eq!(empty.memory.safety_critical, Some(true));
    refused(
        "memories-get-not-found",
        get(999),
        RefusalKind::MemoryNotFound,
    );
}

#[test]
fn observations_and_facts_read_their_whole_queues() {
    let first = checked("observations-page", &observations(limit(2))).data;
    assert_eq!(
        first.observations.iter().map(|r| r.id).collect::<Vec<_>>(),
        [3, 2]
    );
    assert_eq!(first.observations[0].proposed_category, None);
    assert_eq!(first.observations[0].project, None);
    let last = checked(
        "observations-page-2",
        &observations(Paging {
            limit: Some(2),
            cursor: first.next,
        }),
    )
    .data;
    assert_eq!(last.observations.len(), 1);
    assert_eq!(last.observations[0].id, 1);
    assert_eq!(last.observations[0].project.as_deref(), Some("pj-sample"));
    assert!(last.observations[0].proposed_category.is_some());
    assert_eq!(last.next, None);
    refused(
        "observations-page-invalid-limit",
        observations(limit(0)),
        RefusalKind::InvalidParams,
    );
    let first = checked("facts-page", &facts("pj-sample", limit(2))).data;
    assert_eq!(
        first
            .facts
            .iter()
            .map(|r| (r.id, r.state.as_str()))
            .collect::<Vec<_>>(),
        [(1, "retryable"), (2, "in_flight")]
    );
    assert!(first.facts[0].reason.is_some());
    assert_eq!(first.facts[1].reason, None);
    let last = checked(
        "facts-page-2",
        &facts(
            "pj-sample",
            Paging {
                limit: Some(2),
                cursor: first.next,
            },
        ),
    )
    .data;
    assert_eq!(last.facts.len(), 1);
    assert_eq!(
        (last.facts[0].id, last.facts[0].state.as_str()),
        (3, "decided_pending")
    );
    assert_eq!(last.next, None);
    assert!(
        checked("facts-page-empty", &facts("pj-empty", Paging::default()))
            .data
            .facts
            .is_empty()
    );
    refused(
        "facts-page-unknown",
        facts("pj-unknown", Paging::default()),
        RefusalKind::ProjectUnknown,
    );
}

#[test]
fn dreamer_status_reads_lock_last_result_and_every_schedule_form() {
    let status = checked("dreamer-status", &dreamer_status("pj-sample")).data;
    assert_eq!(
        (
            status.project.as_str(),
            status.config_source.as_str(),
            status.enabled,
            status.health.as_str()
        ),
        ("pj-sample", "user", true, "ok")
    );
    assert_eq!(
        status.lock,
        Some(DreamerLock {
            task: "swe:classify-memories".into(),
            since: 1_700_007_200_000,
            run_id: Some(3)
        })
    );
    assert_eq!(status.tasks.len(), 2);
    assert_eq!(status.tasks[0].task, "swe:classify-memories");
    assert_eq!(
        status.tasks[0].schedule,
        Some(Schedule {
            time_zone: "Europe/Istanbul".into(),
            form: ScheduleForm::Daily { at: "06:00".into() }
        })
    );
    assert_eq!(status.tasks[0].next_due_at, Some(4_102_444_800_000));
    assert!(!status.tasks[0].overdue);
    assert_eq!(status.tasks[0].last.as_ref().unwrap().status, "applied");
    let failed = &status.tasks[1];
    assert_eq!(
        failed.schedule.as_ref().unwrap().form,
        ScheduleForm::Cron("15 */2 * * *".into())
    );
    assert_eq!(
        failed.schedule.as_ref().unwrap().time_zone,
        "Europe/Istanbul"
    );
    assert!(failed.overdue);
    assert_eq!(failed.failures_in_a_row, 1);
    assert_eq!(
        failed.last,
        Some(LastRun {
            status: "failed".into(),
            at: Some(1_700_000_060_000),
            failure_class: Some("model".into()),
            error: Some("provider returned 500".into()),
            reason: None,
        })
    );
    let forms = checked("dreamer-status-forms", &dreamer_status("pj-forms")).data;
    assert_eq!(forms.tasks.len(), 2);
    assert_eq!(
        forms.tasks[0].schedule.as_ref().unwrap().form,
        ScheduleForm::Hourly { minute: 0 }
    );
    assert_eq!(
        forms.tasks[1].schedule.as_ref().unwrap().form,
        ScheduleForm::Weekly {
            days: vec![Day::Mon, Day::Tue, Day::Wed, Day::Thu, Day::Fri],
            at: "04:30".into(),
        }
    );
    assert!(
        forms
            .tasks
            .iter()
            .all(|task| task.schedule.as_ref().unwrap().time_zone == "Europe/Istanbul")
    );
    let empty = checked("dreamer-status-empty", &dreamer_status("pj-empty")).data;
    assert!(empty.tasks.is_empty());
    assert_eq!(empty.lock, None);
    assert!(empty.enabled);
    assert_eq!(empty.health, "ok");
    refused(
        "dreamer-status-unknown",
        dreamer_status("pj-unknown"),
        RefusalKind::ProjectUnknown,
    );
}

#[test]
fn dreamer_docs_proposal_reads_pending_none_refused_and_future_words() {
    let proposal = checked("docs-proposal", &dreamer_docs_proposal("pj-docs"))
        .data
        .proposal
        .unwrap();
    assert_eq!(proposal.id, 1);
    assert_eq!(proposal.created_at_ms, 1_700_000_000_000);
    assert_eq!(proposal.status, "pending");
    assert_eq!(proposal.documents.len(), 1);
    let document = &proposal.documents[0];
    assert_eq!(document.name, "ARCHITECTURE.md");
    assert!(!document.diff.is_empty());
    assert!(
        document
            .diff
            .starts_with("diff --git a/ARCHITECTURE.md b/ARCHITECTURE.md\n")
    );
    assert!(
        document
            .diff
            .contains("-The parser lives in src/parser.rs.\n")
    );
    assert!(
        document
            .diff
            .contains("+The parser lives in src/parse/ now.\n")
    );
    assert_eq!(
        document.changes,
        [DocumentChange {
            action: "replace".into(),
            heading: "## Core".into(),
            reason: "src/parser.rs moved to src/parse/.".into(),
        }]
    );
    assert_eq!(
        proposal.dropped,
        [DroppedDocumentChange {
            file: "STRUCTURE.md".into(),
            action: "add".into(),
            heading: "## History".into(),
            reason: "the text holds a date (2026-11-14)".into(),
        }]
    );
    assert_eq!(
        checked("docs-proposal-none", &dreamer_docs_proposal("pj-empty"))
            .data
            .proposal,
        None
    );
    refused(
        "docs-proposal-unknown",
        dreamer_docs_proposal("pj-unknown"),
        RefusalKind::ProjectUnknown,
    );

    let mut future = sample("docs-proposal")["response"].clone();
    future["result"]["proposal"]["status"] = json!("reviewing");
    future["result"]["proposal"]["documents"][0]["changes"][0]["action"] = json!("relocate");
    future["result"]["proposal"]["dropped"][0]["action"] = json!("combine");
    let decoded = dreamer_docs_proposal("pj-docs")
        .decode(&serde_json::to_vec(&future).unwrap())
        .unwrap()
        .data
        .proposal
        .unwrap();
    assert_eq!(decoded.status, "reviewing");
    assert_eq!(decoded.documents.len(), 1);
    assert_eq!(decoded.documents[0].changes.len(), 1);
    assert_eq!(decoded.documents[0].changes[0].action, "relocate");
    assert_eq!(decoded.dropped.len(), 1);
    assert_eq!(decoded.dropped[0].action, "combine");
}

#[test]
fn dreamer_runs_read_running_failed_and_detailed_outcomes() {
    let first = checked("dreamer-runs", &dreamer_runs("pj-sample", None, limit(2))).data;
    assert_eq!(first.project, "pj-sample");
    assert_eq!(
        first
            .runs
            .iter()
            .map(|r| (r.id, r.outcome.as_str()))
            .collect::<Vec<_>>(),
        [(3, "running"), (2, "applied")]
    );
    let running = &first.runs[0];
    assert_eq!((running.ended_at, running.duration_ms), (None, None));
    assert_eq!(
        (running.failure_class.as_deref(), running.error.as_deref()),
        (None, None)
    );
    let applied = &first.runs[1];
    assert_eq!(
        (applied.proposed, applied.applied, applied.changes.written),
        (3, 1, 1)
    );
    assert_eq!(
        applied.tokens,
        Tokens {
            input: 5400,
            output: 800
        }
    );
    let last = checked(
        "dreamer-runs-2",
        &dreamer_runs(
            "pj-sample",
            None,
            Paging {
                limit: Some(2),
                cursor: first.next.clone(),
            },
        ),
    )
    .data;
    assert_eq!(last.runs.len(), 1);
    let failed = &last.runs[0];
    assert_eq!(
        (failed.id, failed.outcome.as_str(), failed.duration_ms),
        (1, "failed", Some(60000))
    );
    assert_eq!(
        (failed.failure_class.as_deref(), failed.error.as_deref()),
        (Some("model"), Some("provider returned 500"))
    );
    assert!(failed.models.is_empty());
    assert_eq!(last.next, None);
    assert!(
        checked(
            "dreamer-runs-empty",
            &dreamer_runs("pj-empty", None, Paging::default())
        )
        .data
        .runs
        .is_empty()
    );
    refused(
        "dreamer-runs-bad-cursor",
        dreamer_runs(
            "pj-sample",
            Some("swe:compress-cues"),
            Paging {
                limit: None,
                cursor: first.next,
            },
        ),
        RefusalKind::BadCursor,
    );
    let detail = checked("dreamer-run", &dreamer_run(2)).data.run;
    assert_eq!(detail.run, *applied);
    assert_eq!(detail.project, "pj-sample");
    assert_eq!(detail.changed_memory_ids, [3]);
    assert_eq!(detail.batches.len(), 2);
    assert_eq!(
        detail.batches[0],
        Batch {
            model: "anthropic/claude-haiku-4-5".into(),
            runner: Some("thalamus-harness".into()),
            child_session: Some("ck-dream-2.0".into()),
            tokens: Tokens {
                input: 3000,
                output: 500
            }
        }
    );
    assert_eq!(detail.batches[1].model, "openai/gpt-5-mini");
    assert_eq!(
        detail.batches[1].tokens,
        Tokens {
            input: 2400,
            output: 300
        }
    );
    assert_eq!(detail.dropped.len(), 2);
    assert_eq!(detail.dropped[0].memory_id, Some(4));
    assert!(detail.dropped[0].reason.contains("revision 1, now 2"));
    assert_eq!(detail.dropped[1].memory_id, Some(7));
    assert!(
        detail.dropped[1]
            .reason
            .contains("shareable=true is not written")
    );
    let detail = checked("dreamer-run-running", &dreamer_run(3)).data.run;
    assert_eq!(detail.run, *running);
    assert!(
        detail.batches.is_empty()
            && detail.dropped.is_empty()
            && detail.changed_memory_ids.is_empty()
    );
    refused(
        "dreamer-run-not-found",
        dreamer_run(99),
        RefusalKind::RunNotFound,
    );
}

#[test]
fn managed_sessions_and_notes_keep_identity_and_optional_smart_fields() {
    let first = checked(
        "sessions-page",
        &sessions("pj-sample", SessionFilter::default(), limit(2)),
    )
    .data;
    assert_eq!(
        first
            .sessions
            .iter()
            .map(|s| (s.session.session.as_str(), s.preset.as_str()))
            .collect::<Vec<_>>(),
        [("s", "head"), ("s-worker", "worker")]
    );
    assert!(first.sessions.iter().all(|s| s.last_activity_at.is_some()));
    let last = checked(
        "sessions-page-2",
        &sessions(
            "pj-sample",
            SessionFilter::default(),
            Paging {
                limit: Some(2),
                cursor: first.next,
            },
        ),
    )
    .data;
    assert_eq!(last.sessions.len(), 1);
    assert_eq!(
        last.sessions[0],
        Session {
            session: SessionRef {
                runner: "thalamus-harness".into(),
                harness: "pi".into(),
                session: "s-reader".into()
            },
            preset: "reader".into(),
            note_count: None,
            last_activity_at: Some(1_700_007_000_000)
        }
    );
    assert_eq!(last.next, None);
    assert!(
        checked(
            "sessions-page-empty",
            &sessions(
                "pj-empty",
                SessionFilter {
                    preset: Some("reader".into()),
                    harness: None
                },
                Paging::default()
            )
        )
        .data
        .sessions
        .is_empty()
    );
    refused(
        "sessions-page-unknown",
        sessions("pj-unknown", SessionFilter::default(), Paging::default()),
        RefusalKind::ProjectUnknown,
    );
    let first = checked(
        "notes-page",
        &notes("pj-sample", NoteFilter::default(), limit(3)),
    )
    .data;
    assert_eq!(
        first.notes.iter().map(|n| n.id).collect::<Vec<_>>(),
        [4, 3, 2]
    );
    let ready = &first.notes[0];
    assert_eq!(
        (
            ready.kind.as_str(),
            ready.status.as_str(),
            ready.content.as_str()
        ),
        ("smart", "ready", "Bump the pinned host.")
    );
    assert_eq!(
        (ready.condition.as_deref(), ready.ready_reason.as_deref()),
        (
            Some("a new host release is out"),
            Some("host 1.4.2 was released")
        )
    );
    assert_eq!(ready.session, None);
    assert_eq!(first.notes[1].ready_reason, None);
    assert_eq!(first.notes[2].status, "dismissed");
    assert_eq!(
        first.notes[2].session.as_ref().unwrap().runner.as_deref(),
        Some("thalamus-harness")
    );
    let last = checked(
        "notes-page-2",
        &notes(
            "pj-sample",
            NoteFilter::default(),
            Paging {
                limit: Some(3),
                cursor: first.next,
            },
        ),
    )
    .data;
    assert_eq!(last.notes.len(), 1);
    assert_eq!(
        (
            last.notes[0].id,
            last.notes[0].kind.as_str(),
            last.notes[0].content.as_str()
        ),
        (1, "session", "Check the migration on a copy first.")
    );
    assert_eq!(
        (
            last.notes[0].condition.as_deref(),
            last.notes[0].ready_reason.as_deref()
        ),
        (None, None)
    );
    assert_eq!(last.next, None);
    assert!(
        checked(
            "notes-page-empty",
            &notes("pj-empty", NoteFilter::default(), Paging::default())
        )
        .data
        .notes
        .is_empty()
    );
    refused(
        "notes-page-invalid-type",
        notes(
            "pj-sample",
            NoteFilter {
                kind: Some("memo".into()),
                ..Default::default()
            },
            Paging::default(),
        ),
        RefusalKind::InvalidParams,
    );
}

fn v27(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/mc-app-read-samples-v27")
        .join(format!("{name}.json"));
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn magic_context_v27_session_note_counts_are_read_from_each_page() {
    let first = sessions("pj-sample", SessionFilter::default(), limit(2));
    let page = first
        .decode(v27("sessions-page")["response"].to_string().as_bytes())
        .unwrap()
        .data;
    assert_eq!(
        page.sessions
            .iter()
            .map(|r| r.note_count)
            .collect::<Vec<_>>(),
        [Some(1), Some(0)]
    );
    let next = sessions(
        "pj-sample",
        SessionFilter::default(),
        Paging {
            limit: Some(2),
            cursor: page.next,
        },
    );
    let second = v27("sessions-page-2");
    assert_eq!(next.params(), &second["request"]["params"]);
    let page = next
        .decode(second["response"].to_string().as_bytes())
        .unwrap()
        .data;
    assert_eq!(page.sessions[0].note_count, Some(0));
    assert_eq!(page.next, None);

    let mut fed = v27("fed-app-sessions-page")["response"].clone();
    assert_eq!(
        first
            .decode(fed.to_string().as_bytes())
            .unwrap()
            .data
            .sessions[0]
            .note_count,
        Some(1)
    );
    fed["result"]["sessions"][0]["note_count"] = json!("many");
    assert_eq!(
        first
            .decode(fed.to_string().as_bytes())
            .unwrap()
            .data
            .sessions[0]
            .note_count,
        None
    );
}

#[test]
fn magic_context_v27_dreamer_labels_are_independent() {
    let request = dreamer_status("pj-sample");
    let mut reply = v27("dreamer-status")["response"].clone();
    let status = request.decode(reply.to_string().as_bytes()).unwrap().data;
    assert_eq!(status.tasks[0].title.as_deref(), Some("Classify memories"));
    assert_eq!(status.tasks[1].kind.as_deref(), Some("compress-cues"));
    assert_eq!(
        status.tasks[1].title.as_deref(),
        Some("Shorten memory cues")
    );
    assert_eq!(
        status.tasks[1].description.as_deref(),
        Some("Writes the short cue of each memory that the memory mural shows.")
    );
    reply["result"]["tasks"][1]["title"] = json!(17);
    reply["result"]["tasks"][1]["kind"] = json!(false);
    let status = request.decode(reply.to_string().as_bytes()).unwrap().data;
    assert_eq!(status.tasks[1].title, None);
    assert_eq!(status.tasks[1].kind, None);
    assert!(status.tasks[1].description.is_some());
}

fn v28(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/mc-app-read-samples-v28")
        .join(format!("{name}.json"));
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn magic_context_v28_facts_page_carries_the_exact_chat_in_request_and_rows() {
    let sample = v28("facts-page-by-session");
    let session = SessionRef {
        runner: "thalamus-harness".into(),
        harness: "opencode2".into(),
        session: "s".into(),
    };
    let read = facts_for_session("pj-sample", &session, Paging::default());
    assert_eq!(read.params(), &sample["request"]["params"]);
    let mut reply = sample["response"].clone();
    let page = read.decode(reply.to_string().as_bytes()).unwrap().data;
    assert_eq!(
        page.facts.iter().map(|fact| fact.id).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert!(
        page.facts
            .iter()
            .all(|fact| fact.session.as_ref() == Some(&session))
    );
    assert_eq!(page.next, None);

    let rows = reply["result"]["facts"].as_array_mut().unwrap();
    rows[0].as_object_mut().unwrap().remove("session");
    rows[1]["session"] = json!({"harness": "opencode2"});
    let page = read.decode(reply.to_string().as_bytes()).unwrap().data;
    assert_eq!(
        page.facts
            .iter()
            .map(|fact| fact.session.as_ref())
            .collect::<Vec<_>>(),
        [None, None, Some(&session)]
    );
}

#[test]
fn magic_context_v28_run_change_actions_decode_without_using_the_totals() {
    use ChangeAction::*;

    let sample = v28("dreamer-run-actions");
    let read = dreamer_run(5);
    assert_eq!(read.params(), &sample["request"]["params"]);
    let mut reply = sample["response"].clone();
    let run = read.decode(reply.to_string().as_bytes()).unwrap().data.run;
    assert_eq!(run.changed_memory_ids, [5, 6, 8, 9]);
    assert_eq!(
        run.changed_memories
            .iter()
            .map(|row| (row.id, row.action, row.into))
            .collect::<Vec<_>>(),
        [
            (5, Some(Merged), Some(6)),
            (6, Some(Rewritten), None),
            (8, Some(Archived), None),
            (9, Some(Added), None),
        ]
    );
    assert_eq!(run.run.changes.written, 4);
    assert_eq!(run.run.applied, 6);

    let rows = reply["result"]["run"]["changed_memories"]
        .as_array_mut()
        .unwrap();
    rows[0]["into"] = json!("unknown");
    rows[1]["action"] = json!("unknown-future-action");
    rows[2]["id"] = json!("unreadable");
    let run = read.decode(reply.to_string().as_bytes()).unwrap().data.run;
    assert_eq!(run.changed_memory_ids, [5, 6, 8, 9]);
    assert_eq!(
        run.changed_memories
            .iter()
            .map(|row| (row.id, row.action, row.into))
            .collect::<Vec<_>>(),
        [
            (5, Some(Merged), None),
            (6, None, None),
            (9, Some(Added), None),
        ]
    );
}

#[test]
fn magic_context_v28_running_run_decodes_an_empty_action_list() {
    let sample = v28("dreamer-run-running");
    let read = dreamer_run(3);
    assert_eq!(read.params(), &sample["request"]["params"]);
    let mut reply = sample["response"].clone();
    let running = read.decode(reply.to_string().as_bytes()).unwrap().data.run;
    assert_eq!(running.run.outcome, "running");
    assert!(running.changed_memories.is_empty());
    reply["result"]["run"]["changed_memories"] = json!(false);
    assert_eq!(
        read.decode(reply.to_string().as_bytes()).unwrap().data.run,
        running
    );
}

#[test]
fn bare_replies_are_refused_but_wrapped_replies_are_read() {
    let read = stats(project("pj-sample"));
    assert_eq!(
        read.decode(&response("memories-stats")).unwrap().data.total,
        8
    );
    let bare = serde_json::to_vec(&sample("memories-stats")["response"]["result"]).unwrap();
    assert!(matches!(read.decode(&bare), Err(Failure::Unreadable(_))));
}

#[test]
fn unreadable_rows_leave_readable_neighbours() {
    let mut fixture = sample("memories-page")["response"].clone();
    fixture["result"]["memories"][1]["content"] = json!(123);
    let reply = page(project("pj-sample"), MemoryFilter::default(), limit(3))
        .decode(&serde_json::to_vec(&fixture).unwrap())
        .unwrap()
        .data;
    assert_eq!(
        reply.memories.iter().map(|row| row.id).collect::<Vec<_>>(),
        [2, 3]
    );
    assert_eq!(
        reply.memories[0].content,
        "The head is rebuilt only when the provider cache is already lost."
    );
    assert!(reply.next.is_some());
}

#[test]
fn cursor_is_carried_back_unchanged_with_original_filters() {
    let mut pages = Pages::new(page(
        project("pj-sample"),
        MemoryFilter::default(),
        limit(3),
    ));
    assert!(pages.rows.is_none());
    pages.accept(&response("memories-page")).unwrap();
    assert_eq!(pages.rows.as_ref().unwrap().len(), 3);
    let next = pages.next_read().unwrap();
    let recorded = sample("memories-page-2");
    assert_eq!(
        next.params["cursor"],
        recorded["request"]["params"]["cursor"]
    );
    assert_eq!(next.params["limit"], 3);
    assert_eq!(next.params["owner"], "pj-sample");
    checked("memories-page-2", &next);
    pages.accept(&response("memories-page-2")).unwrap();
    assert_eq!(
        pages
            .rows
            .as_ref()
            .unwrap()
            .iter()
            .map(|m| m.id)
            .collect::<Vec<_>>(),
        [2, 6, 3, 4, 7, 1]
    );
    assert!(pages.next_read().is_none());
    // Continuation depends on `next`, not reaching the requested row count.
    let mut short = sample("memories-page")["response"].clone();
    short["result"]["memories"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    short["result"]["next"] = json!("opaque cursor +/=? not an encoding");
    let mut pages = Pages::new(page(
        project("pj-sample"),
        MemoryFilter {
            status: Some("all".into()),
            category: Some("swe:naming".into()),
            text: Some("head".into()),
        },
        limit(200),
    ));
    pages.accept(&serde_json::to_vec(&short).unwrap()).unwrap();
    let next = pages.next_read().unwrap();
    assert_eq!(next.params["cursor"], "opaque cursor +/=? not an encoding");
    assert_eq!(next.params["status"], "all");
    assert_eq!(next.params["category"], "swe:naming");
    assert_eq!(next.params["text"], "head");
    assert_eq!(next.params["limit"], 200);
    assert_eq!(pages.rows.as_ref().unwrap().len(), 1);
}

#[test]
fn failures_do_not_claim_an_empty_page_or_erase_already_read_rows() {
    let mut pages = Pages::new(page(
        project("pj-empty"),
        MemoryFilter::default(),
        Paging::default(),
    ));
    assert!(pages.rows.is_none());
    pages.accept(&response("memories-page-empty")).unwrap();
    assert!(pages.rows.as_ref().unwrap().is_empty());
    assert!(pages.next_read().is_none());
    let mut pages = Pages::new(page(
        project("pj-sample"),
        MemoryFilter::default(),
        limit(3),
    ));
    assert!(pages.accept(&response("memories-page-bad-cursor")).is_err());
    assert!(pages.rows.is_none());
    assert!(matches!(
        pages.failure,
        Some(Failure::Refused {
            kind: RefusalKind::BadCursor,
            ..
        })
    ));
    pages.accept(&response("memories-page")).unwrap();
    assert!(pages.failure.is_none());
    assert!(pages.accept(&response("memories-page-bad-cursor")).is_err());
    assert_eq!(pages.rows.as_ref().unwrap().len(), 3);
    assert_eq!(
        pages.next_read().unwrap().params["cursor"],
        sample("memories-page-2")["request"]["params"]["cursor"]
    );
}

#[test]
fn every_list_uses_row_isolation_and_required_list_names() {
    fn corrupt<T: DeserializeOwned>(name: &str, read: Read<T>, member: &str) -> Reply<T> {
        let mut bytes = sample(name)["response"].clone();
        bytes["result"][member][0] = json!({"unreadable": true});
        read.decode(&serde_json::to_vec(&bytes).unwrap()).unwrap()
    }
    assert_eq!(
        corrupt("observations-page", observations(limit(2)), "observations")
            .data
            .observations[0]
            .id,
        2
    );
    assert_eq!(
        corrupt("facts-page", facts("pj-sample", limit(2)), "facts")
            .data
            .facts[0]
            .id,
        2
    );
    assert_eq!(
        corrupt(
            "dreamer-runs",
            dreamer_runs("pj-sample", None, limit(2)),
            "runs"
        )
        .data
        .runs[0]
            .id,
        2
    );
    assert_eq!(
        corrupt("dreamer-status", dreamer_status("pj-sample"), "tasks")
            .data
            .tasks[0]
            .task,
        "swe:compress-cues"
    );
    assert_eq!(
        corrupt(
            "sessions-page",
            sessions("pj-sample", SessionFilter::default(), limit(2)),
            "sessions"
        )
        .data
        .sessions[0]
            .session
            .session,
        "s-worker"
    );
    assert_eq!(
        corrupt(
            "notes-page",
            notes("pj-sample", NoteFilter::default(), limit(3)),
            "notes"
        )
        .data
        .notes
        .iter()
        .map(|r| r.id)
        .collect::<Vec<_>>(),
        [3, 2]
    );
    let mut missing = sample("memories-page")["response"].clone();
    missing["result"]
        .as_object_mut()
        .unwrap()
        .remove("memories");
    assert!(matches!(
        page(project("pj-sample"), MemoryFilter::default(), limit(3))
            .decode(&serde_json::to_vec(&missing).unwrap()),
        Err(Failure::Unreadable(_))
    ));
    let mut nested = sample("memories-get-agent")["response"].clone();
    nested["result"]["memory"]["history"]
        .as_array_mut()
        .unwrap()
        .insert(0, json!({"at": "broken"}));
    let detail = get(1)
        .decode(&serde_json::to_vec(&nested).unwrap())
        .unwrap()
        .data
        .memory;
    assert_eq!(detail.history.len(), 1);
    assert_eq!(detail.history[0].writer, Some(Writer::Agent));
    let mut nested = sample("dreamer-run")["response"].clone();
    nested["result"]["run"]["batches"][0]["tokens"] = json!("broken");
    nested["result"]["run"]["dropped"][0]["reason"] = json!(false);
    let detail = dreamer_run(2)
        .decode(&serde_json::to_vec(&nested).unwrap())
        .unwrap()
        .data
        .run;
    assert_eq!(detail.batches.len(), 1);
    assert_eq!(detail.batches[0].model, "openai/gpt-5-mini");
    assert_eq!(detail.dropped.len(), 1);
    assert_eq!(detail.dropped[0].memory_id, Some(7));
}

#[test]
fn unknown_schedules_and_old_history_remain_readable() {
    let mut status = sample("dreamer-status")["response"].clone();
    status["result"]["tasks"][0]["schedule"] =
        json!({"every": "month", "on": 12, "time_zone": "Europe/Istanbul"});
    let decoded = dreamer_status("pj-sample")
        .decode(&serde_json::to_vec(&status).unwrap())
        .unwrap()
        .data;
    assert_eq!(decoded.tasks.len(), 2);
    let schedule = decoded.tasks[0].schedule.as_ref().unwrap();
    assert_eq!(schedule.time_zone, "Europe/Istanbul");
    let ScheduleForm::Cron(raw) = &schedule.form else {
        panic!("future form must stay visible")
    };
    assert!(raw.contains("month") && raw.contains("12"));
    status["result"]["tasks"][0]["enabled"] = json!(false);
    status["result"]["tasks"][0]
        .as_object_mut()
        .unwrap()
        .remove("schedule");
    status["result"]["tasks"][0]
        .as_object_mut()
        .unwrap()
        .remove("next_due_at");
    let decoded = dreamer_status("pj-sample")
        .decode(&serde_json::to_vec(&status).unwrap())
        .unwrap()
        .data;
    assert!(!decoded.tasks[0].enabled);
    assert_eq!(
        (
            decoded.tasks[0].schedule.as_ref(),
            decoded.tasks[0].next_due_at
        ),
        (None, None)
    );
    let mut history = sample("memories-get-dreamer")["response"].clone();
    history["result"]["memory"]["history"][0]
        .as_object_mut()
        .unwrap()
        .remove("run_id");
    history["result"]["memory"]["history"][0]["task"] = json!("curate");
    let detail = get(3)
        .decode(&serde_json::to_vec(&history).unwrap())
        .unwrap()
        .data
        .memory;
    assert_eq!(detail.history[0].writer, Some(Writer::Dreamer));
    assert_eq!(detail.history[0].run_id, None);
    assert_eq!(detail.history[0].task.as_deref(), Some("curate"));
    history["result"]["memory"]["history"][0]
        .as_object_mut()
        .unwrap()
        .remove("writer");
    let detail = get(3)
        .decode(&serde_json::to_vec(&history).unwrap())
        .unwrap()
        .data
        .memory;
    assert_eq!(detail.history.len(), 1);
    assert_eq!(detail.history[0].writer, None);
    let mut notes_reply = sample("notes-page-2")["response"].clone();
    notes_reply["result"]["notes"][0]["session"]
        .as_object_mut()
        .unwrap()
        .remove("runner");
    let note = notes("pj-sample", NoteFilter::default(), Paging::default())
        .decode(&serde_json::to_vec(&notes_reply).unwrap())
        .unwrap()
        .data
        .notes
        .remove(0);
    assert_eq!(note.session.as_ref().unwrap().runner, None);
    assert_eq!(note.session.as_ref().unwrap().session, "s");
}

#[test]
fn refusals_keep_typed_meanings_for_wire_and_transport_errors() {
    assert!(matches!(
        get(1).decode(&response("reply-too-large")),
        Err(Failure::Refused {
            kind: RefusalKind::ReplyTooLarge,
            ..
        })
    ));
    let error = subc_protocol::ErrorBody::new("store_unavailable", "store is locked");
    assert_eq!(
        Failure::from_call(&CallError::Module(error)),
        Failure::Refused {
            kind: RefusalKind::StoreUnavailable,
            message: "store is locked".into()
        }
    );
    let error = subc_protocol::ErrorBody::new("bad_cursor", "start again");
    assert_eq!(
        Failure::from_call(&CallError::Module(error)),
        Failure::Refused {
            kind: RefusalKind::BadCursor,
            message: "start again".into()
        }
    );
    let mut renamed = sample("memories-stats")["response"].clone();
    renamed["result"].as_object_mut().unwrap().remove("total");
    assert!(matches!(
        stats(project("pj-sample")).decode(&serde_json::to_vec(&renamed).unwrap()),
        Err(Failure::Unreadable(_))
    ));
}

#[test]
fn unrecorded_request_filters_are_not_dropped() {
    let read = page(
        Owner {
            level: Level::Workspace,
            owner: Some("workspace-1".into()),
        },
        MemoryFilter {
            status: Some("permanent".into()),
            category: Some("swe:naming".into()),
            text: Some("head".into()),
        },
        limit(7),
    );
    assert_eq!(
        read.params,
        json!({"level":"workspace", "owner":"workspace-1", "status":"permanent", "category":"swe:naming", "text":"head", "limit":7})
    );
    assert_eq!(
        sessions(
            "pj-sample",
            SessionFilter {
                harness: Some("pi".into()),
                preset: Some("worker".into())
            },
            limit(9)
        )
        .params,
        json!({"project":"pj-sample", "harness":"pi", "preset":"worker", "limit":9})
    );
    let session = SessionRef {
        runner: "thalamus-harness".into(),
        harness: "pi".into(),
        session: "s".into(),
    };
    assert_eq!(
        notes(
            "pj-sample",
            NoteFilter {
                session: Some(session.clone()),
                kind: Some("session".into()),
                status: Some("active".into())
            },
            limit(11)
        )
        .params,
        json!({"project":"pj-sample", "session":session, "type":"session", "status":"active", "limit":11})
    );
}

#[test]
fn owner_watch_requests_and_changed_scopes_match_recorded_bytes() {
    use super::super::context::{WatchChange, WatchOwners, watch_notice, watch_params};
    let owners = WatchOwners {
        projects: vec!["pj-sample".into()],
        global: true,
        ..Default::default()
    };
    for name in [
        "watch-owners",
        "watch-memories",
        "watch-dreamer",
        "watch-notes",
    ] {
        let (_, _, bytes) = request(Op::McContextWatch, &watch_params(&[], &owners, None));
        assert_eq!(
            bytes,
            serde_json::to_vec(&sample(name)["request"]).unwrap(),
            "{name}"
        );
        let notice = watch_notice(&response(name)).unwrap();
        assert_eq!(
            notice.cursor,
            if name == "watch-owners" {
                "abc:0"
            } else {
                "abc:1"
            }
        );
        match (name, notice.change) {
            ("watch-owners", WatchChange::Resync(scope)) => {
                assert!(scope.sessions.is_empty());
                assert_eq!(scope.projects, Some(vec!["pj-sample".into()]));
                assert_eq!((scope.global, scope.workspaces), (Some(true), None));
            }
            ("watch-memories", WatchChange::Memories { level, owner }) => {
                assert_eq!(level, Level::Project);
                assert_eq!(owner, "pj-sample");
            }
            ("watch-dreamer", WatchChange::Dreamer { project }) => assert_eq!(project, "pj-sample"),
            ("watch-notes", WatchChange::Notes { project, session }) => {
                assert_eq!(project, "pj-sample");
                assert_eq!(
                    session,
                    Some(SessionRef {
                        runner: "thalamus-harness".into(),
                        harness: "opencode2".into(),
                        session: "s".into()
                    })
                );
            }
            other => panic!("wrong changed scope: {other:?}"),
        }
    }
    let notice = watch_notice(&response("watch")).unwrap();
    let WatchChange::Resync(scope) = notice.change else {
        panic!("session resync")
    };
    assert_eq!(
        (scope.projects, scope.workspaces, scope.global),
        (None, None, None)
    );
    let (_, _, bytes) = request(
        Op::McContextWatch,
        &watch_params(&scope.sessions, &WatchOwners::default(), None),
    );
    assert_eq!(
        bytes,
        serde_json::to_vec(&sample("watch")["request"]).unwrap()
    );
    let resumed = watch_params(
        &scope.sessions,
        &WatchOwners {
            workspaces: vec!["workspace-1".into()],
            ..owners
        },
        Some("abc:1"),
    );
    assert_eq!(resumed["workspaces"], json!(["workspace-1"]));
    assert_eq!(resumed["cursor"], "abc:1");
    assert_eq!(resumed["sessions"].as_array().unwrap().len(), 1);
    let mut watch = super::super::context::ContextWatch::default();
    let owners = WatchOwners {
        global: true,
        ..Default::default()
    };
    assert!(watch.replace_scopes(vec![], owners.clone()).is_some());
    assert!(watch.covers_scopes(&[], &owners));
    assert!(!watch.covers(&[]));
    assert!(watch.replace(vec![]).is_none());
}

/// A notice of a kind this app doesn't know yet still moves the watch on:
/// its cursor is read and the notice is passed over, rather than ending the
/// watch, which would reopen at the same cursor and meet it again.
#[test]
fn a_notice_of_a_newer_kind_keeps_its_cursor() {
    use super::super::context::{WatchChange, watch_notice};
    let body = serde_json::to_vec(&serde_json::json!({
        "result": {"cursor": "abc:7", "kind": "primers", "op": "context.watch", "schema": 1}
    }))
    .unwrap();
    let notice = watch_notice(&body).expect("a newer kind is read, not refused");
    assert_eq!(notice.cursor, "abc:7");
    assert_eq!(notice.change, WatchChange::Other);
}

/// A read that failed is named in the log by whose memories it asked for. The
/// words the person searched for are theirs, and people pass the log on.
#[test]
fn the_log_never_holds_the_words_of_a_search() {
    let filter = MemoryFilter {
        status: Some("active".into()),
        category: None,
        text: Some("the key under the flower pot".into()),
    };
    let mut paging = limit(50);
    paging.cursor = Some("after the flower pot".into());
    let read = page(project("pj-garden"), filter, paging);
    assert_eq!(read.params["text"], "the key under the flower pot");
    assert_eq!(
        for_log(&read.params),
        r#"level "project", owner "pj-garden""#
    );
    assert_eq!(for_log(&get(7).params), "id 7");
}
