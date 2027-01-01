use serde_json::json;

use super::*;

#[test]
fn archived_since_says_only_what_the_archive_and_place_name() {
    let ms = |date: &str| {
        chrono::DateTime::parse_from_rfc3339(date)
            .unwrap()
            .timestamp_millis()
    };
    let now = ms("2026-11-13T16:30:00Z");
    let since = |date, computer| archived_since(date, computer, now, crate::clock::Zone::Utc);
    assert_eq!(
        since(Some(ms("2026-11-13T14:08:00Z")), Some("Kitchen table")).as_deref(),
        Some("Since 14:08 today, on Kitchen table")
    );
    assert_eq!(
        since(Some(ms("2026-11-12T14:08:00Z")), Some("Kitchen table")).as_deref(),
        Some("Since 12 November, on Kitchen table")
    );
    assert_eq!(
        since(Some(ms("2025-11-12T14:08:00Z")), None).as_deref(),
        Some("Since 12 November 2025")
    );
    assert_eq!(
        since(None, Some("Kitchen table")).as_deref(),
        Some("Archived on Kitchen table")
    );
    assert_eq!(since(None, None), None);
}
use crate::wire::archive::{Error, Kind, Stage, Status, Turn, body};

#[test]
fn archive_work_groups_count_the_unreported_tail_without_naming_work() {
    use crate::wire::agent_details::{WorkItem, WorkKind::*};
    let work = OpenWork {
        total: 5,
        open_work: [Worker, Campaign, WorkerQuestion]
            .into_iter()
            .map(|kind| WorkItem {
                kind,
                id: String::new(),
                title: "private task name".into(),
                state: String::new(),
            })
            .collect(),
    };
    let lines: Vec<_> = work_groups(&work)
        .map(|(kind, count)| work_group_words(kind, count))
        .collect();
    assert_eq!(
        lines,
        [
            "3 pieces of delegated work are running",
            "1 campaign is running",
            "1 question from its workers waits for an answer",
        ]
    );
}
#[test]
fn archive_delete_distinguishes_a_refusal_from_a_lost_answer() {
    for (code, expected) in [
        ("operator_declined", "You declined"),
        ("operator_presence_unavailable", "couldn’t ask"),
        ("operator_approval_stale", "Something changed"),
        ("archive_in_use", FILE_IN_USE),
    ] {
        let error = Error::Refused(Refusal {
            code: code.into(),
            detail: None,
        });
        let words = delete_result_words(&error, &facts(), None);
        assert!(words.contains(expected), "{code}: {words}");
    }
    for error in [
        Error::UnreadableReply,
        Error::Unanswered { maybe_sent: true },
    ] {
        assert!(delete_result_words(&error, &facts(), None).contains("Couldn’t tell"));
    }
    assert!(
        delete_result_words(&Error::Unanswered { maybe_sent: false }, &facts(), None)
            .contains("wasn’t deleted")
    );
}

fn facts() -> Facts<'static> {
    Facts {
        name: "Clio",
        computer: "Test VM",
        source_computer: Some("mac-garden"),
        holder_name: None,
        modules: &[
            ModuleWords {
                id: "runner",
                display: "OpenCode",
                archive_part: Some("conversation"),
            },
            ModuleWords {
                id: "engram",
                display: "Backup",
                archive_part: None,
            },
        ],
    }
}

fn status(stage: Stage) -> Status {
    Status {
        kept_chat_copy: false,
        cut_id: "cut".into(),
        agent_id: "agent".into(),
        state: stage,
    }
}

#[test]
fn recorded_archive_kept_chat_copy_status_and_watch_show_one_line() {
    let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../../../fixtures/agent-archive-v1/kept-chat-copy.json"
    ))
    .unwrap();
    let bodies = [&rows[1]["reply"], &rows[2]["frames"][1]["body"]];
    for value in bodies {
        let status: Status = body(&serde_json::to_vec(value).unwrap()).unwrap();
        let mut progress = Progress::new(
            Kind::Archive,
            status.cut_id.clone(),
            status.agent_id.clone(),
        );
        assert!(progress.apply_status(status.clone()));
        let words = progress.words(&facts());
        assert_eq!(
            words.kept_copy.as_deref(),
            Some("Test VM kept its own copy of the chats, because it had changed.")
        );
        assert!(!words.kept_copy.as_ref().unwrap().contains(&words.title));
        assert!(!words.note.as_ref().unwrap().contains("kept its own copy"));
        assert!(!progress.apply_status(status.clone()));
        assert_eq!(progress.words(&facts()).kept_copy, words.kept_copy);
        let mut missing = status.clone();
        missing.kept_chat_copy = false;
        let mut without = Progress::new(
            Kind::Archive,
            status.cut_id.clone(),
            status.agent_id.clone(),
        );
        assert!(without.apply_status(missing));
        assert_eq!(without.words(&facts()).kept_copy, None);
        let mut working = status.clone();
        working.state = Stage::Freezing;
        let mut before = Progress::new(Kind::Archive, status.cut_id, status.agent_id);
        assert!(before.apply_status(working));
        assert_eq!(before.words(&facts()).kept_copy, None);
    }
    let mut reply = rows[1]["reply"].clone();
    reply["result"]
        .as_object_mut()
        .unwrap()
        .remove("kept_chat_copy");
    let decode =
        |reply: &serde_json::Value| body::<Status>(&serde_json::to_vec(reply).unwrap()).unwrap();
    assert!(!decode(&reply).kept_chat_copy);
    for unknown in [json!(null), json!(false), json!(["future form"])] {
        reply["result"]["kept_chat_copy"] = unknown;
        assert!(decode(&reply).kept_chat_copy);
    }
}

#[test]
fn archive_progress_handles_coalesced_watch_and_late_reads() {
    let mut progress = Progress::new(Kind::Archive, "cut".into(), "agent".into());
    let turn = Turn {
        module: "runner".into(),
        run_id: "run".into(),
        harness: "opencode2".into(),
        session: "session".into(),
    };
    assert!(progress.apply_status(status(Stage::WaitingForTurn(turn))));
    let stop = progress.stop_turn().unwrap();
    assert_eq!(stop.chat_key(), ("opencode2".into(), "session".into()));
    assert_eq!(
        stop.stop_operation(),
        crate::wire::stop::operation("session", "run")
    );
    assert_eq!(
        progress.words(&facts()).line.as_deref(),
        Some("Finishing its current turn")
    );
    assert_eq!(
        progress.words(&facts()).note.as_deref(),
        Some("Clio is answering. The archive starts when that turn ends.")
    );
    assert!(progress.offers_cancel());
    assert!(progress.apply_status(status(Stage::Written)));
    assert!(progress.offers_cancel());
    assert_eq!(
        progress.words(&facts()).line.as_deref(),
        Some("Checking the file")
    );
    assert!(progress.apply_status(status(Stage::MovingLocation)));
    assert!(!progress.offers_cancel());
    assert!(
        !progress.apply_status(status(Stage::Freezing)),
        "a delayed status re-opened a step"
    );
    assert!(progress.apply_status(status(Stage::Releasing {
        waiting_on: vec!["engram".into()]
    })));
    let words = progress.words(&facts());
    assert_eq!(words.line.as_deref(), Some("Clearing Clio from mac-garden"));
    assert_eq!(words.note.as_deref(), Some("Waiting for Backup."));
    assert!(progress.apply_status(status(Stage::Done)));
    assert!(!progress.apply_status(status(Stage::Written)));
    assert_eq!(progress.phase(), Phase::Done);
    assert_eq!(progress.words(&facts()).title, "Clio is archived");
    assert_eq!(
        progress.words(&facts()).note.as_deref(),
        Some("The file is on Test VM only. It is not in your nightly backup.")
    );
}

#[test]
fn archive_format_names_only_known_services_and_keeps_retry_for_interruptions() {
    for (code, module, expected, retry) in [
        (
            "archive_format_unconfirmed",
            "runner",
            "OpenCode couldn’t confirm the archive format.",
            false,
        ),
        (
            "archive_format_unconfirmed",
            "unknown-id",
            "A part of CortexKit couldn’t confirm the archive format.",
            false,
        ),
        ("interrupted", "runner", "Try again.", true),
    ] {
        let mut progress = Progress::new(Kind::Archive, "cut".into(), "agent".into());
        assert!(progress.apply_status(status(Stage::Failed {
            step: "freezing".into(),
            code: code.into(),
            detail: Some(json!({"module_id":module}))
        })));
        assert!(progress.words(&facts()).line.unwrap().contains(expected));
        assert_eq!(progress.offers_new_archive(), retry);
    }
}

#[test]
fn archive_cancel_refusal_and_cancelled_frame_are_not_retryable() {
    let mut progress = Progress::new(Kind::Restore, "cut".into(), "agent".into());
    assert!(progress.apply_status(status(Stage::TakingOver)));
    assert_eq!(
        progress.words(&facts()).line.as_deref(),
        Some("Opening the file")
    );
    let refusal = Refusal {
        code: "cancel_too_late".into(),
        detail: None,
    };
    assert_eq!(
        refusal_words(&refusal, &facts()),
        "It’s too late to cancel: Clio is already being moved."
    );
    assert!(progress.apply_cancel_refusal(&refusal));
    assert!(!progress.offers_cancel());

    let mut progress = Progress::new(Kind::Restore, "cut".into(), "agent".into());
    assert!(progress.apply_status(status(Stage::Failed {
        step: "taking_over".into(),
        code: "cancelled".into(),
        detail: None
    })));
    assert_eq!(progress.phase(), Phase::Cancelled);
    assert!(!progress.offers_cancel());
    assert_eq!(
        progress.words(&facts()).note.as_deref(),
        Some("You cancelled it. Clio is still archived.")
    );

    let mut progress = Progress::new(Kind::Restore, "cut".into(), "agent".into());
    assert!(progress.apply_status(status(Stage::Failed {
        step: "taking_over".into(),
        code: "archive_unreadable".into(),
        detail: Some(json!({"reason":"damaged"}))
    })));
    let words = progress.words(&facts());
    assert_eq!(words.title, "Clio wasn’t brought back");
    assert_eq!(
        words.note.as_deref(),
        Some("Clio is still archived. The file is unchanged.")
    );
    assert_eq!(
        words.line.as_deref(),
        Some("Opening the file: This file is damaged and can’t be opened. Nothing was changed.")
    );
}

#[test]
fn a_restore_reports_the_computer_without_guessing_what_happens_to_chat_history() {
    let mut progress = Progress::new(Kind::Restore, "cut".into(), "agent".into());
    let first = progress.words(&facts());
    assert_eq!(first.line.as_deref(), Some("Checking restore progress…"));
    assert!(progress.apply_status(status(Stage::Done)));
    let done = progress.words(&facts());
    assert_eq!(done.title, "Clio is back");
    assert_eq!(done.note.as_deref(), Some("Clio now runs on Test VM."));
    assert!(done.line.is_none() && done.close_note.is_none());
}

#[test]
fn restore_progress_keeps_one_import_line_per_observed_module() {
    let mut progress = Progress::new(Kind::Restore, "cut".into(), "agent".into());
    for module in ["runner", "engram"] {
        assert!(progress.apply_status(status(Stage::Importing {
            module: module.into()
        })));
    }
    assert!(!progress.apply_status(status(Stage::Importing {
        module: "runner".into()
    })));
    let facts = facts();
    assert_eq!(
        progress.imports(&facts).collect::<Vec<_>>(),
        [
            ImportLine {
                module: "runner",
                line: "Unpacking its conversation".into(),
                active: false
            },
            ImportLine {
                module: "engram",
                line: "Unpacking the file".into(),
                active: true
            },
        ]
    );
    assert!(progress.apply_status(status(Stage::Claiming)));
    assert!(!progress.offers_cancel());
    assert!(progress.imports(&facts).all(|row| !row.active));
}

#[test]
fn archive_progress_does_not_contradict_a_concurrent_location_change() {
    for (kind, step, code, line) in [
        (
            Kind::Restore,
            "claiming",
            "restore_lost",
            "Moving Clio to Test VM: Another computer brought Clio back first. It runs there now.",
        ),
        (
            Kind::Archive,
            "moving_location",
            "location_moved",
            "Marking Clio as archived: Clio moved while it was being archived, so it wasn’t archived. It runs as before.",
        ),
    ] {
        let mut progress = Progress::new(kind, "cut".into(), "agent".into());
        assert!(progress.apply_status(status(Stage::Failed {
            step: step.into(),
            code: code.into(),
            detail: None
        })));
        let words = progress.words(&facts());
        assert_eq!(words.line.as_deref(), Some(line));
        assert_eq!(words.note, None);
    }
}

#[test]
fn archive_before_press_uses_answered_work_protection_and_both_passwords() {
    let clear = OpenWork {
        total: 0,
        open_work: Vec::new(),
    };
    let busy = OpenWork {
        total: 4,
        open_work: Vec::new(),
    };
    let different = PasswordEntry::typed("first".into(), "second".into());
    let empty = PasswordEntry::typed(String::new(), String::new());
    let entered = PasswordEntry::typed("first".into(), "first".into());
    let before = |work, protection, password: Option<&PasswordEntry>, turn_running| {
        let confirmed = password.is_some_and(PasswordEntry::confirmed);
        before_archive_with_confirmation(work, protection, confirmed, turn_running)
    };
    assert_eq!(
        before(None, Some(Protection::Password), None, false),
        BeforeArchive::CheckingWork
    );
    assert_eq!(
        before(
            Some(&busy),
            Some(Protection::Password),
            Some(&entered),
            false
        ),
        BeforeArchive::Blocked(&busy)
    );
    assert_eq!(
        before(Some(&clear), None, None, false),
        BeforeArchive::CheckingProtection
    );
    for password in [None, Some(&empty), Some(&different)] {
        assert_eq!(
            before(Some(&clear), Some(Protection::Password), password, false),
            BeforeArchive::PasswordNeeded
        );
    }
    assert_eq!(
        before(
            Some(&clear),
            Some(Protection::Password),
            Some(&entered),
            true
        ),
        BeforeArchive::Ready {
            protection: Protection::Password,
            turn_running: true
        }
    );
    let changed = Refusal {
        code: "delegated_work_open".into(),
        detail: Some(json!({"refs":[]})),
    };
    assert_eq!(
        blocked_at_press(&changed),
        Some(BlockedAtPress::ReadOpenWork)
    );
    assert_eq!(
        archive_intro("Clio", "OpenCode"),
        "Clio stops and is saved to one file. You can bring it back on any of your computers that run OpenCode."
    );
    assert_eq!(FINISH_FIRST, "Finish or cancel these first");
    assert_eq!(IN_THE_FILE.1[0], "Its conversation");
}

#[test]
fn archived_group_joins_by_id_and_keeps_each_files_restore_state() {
    let listing: Listing = body(&serde_json::to_vec(&json!({"protection":"password","archives":[
        {"archiveId":"linked","createdAt":0,"size":2,"protection":"password","locked":true,"spent":false,"reason":"password"},
        {"archiveId":"unlinked","createdAt":0,"size":3,"protection":"password","locked":true,"spent":true,"reason":"password"},
    ]})).unwrap()).unwrap();
    let place = |id, archive| Place {
        agent_id: String::from(id),
        status: "archived".into(),
        archive_id: Some(String::from(archive)),
        archived_on: None,
        archived_on_name: None,
        holder_box: None,
        holder_name: None,
        stale: false,
        moving: None,
    };
    let places = [place("Casey", "linked"), place("Morgan", "missing")];
    let rows = archived_group(
        &places,
        &[ComputerFiles {
            computer: "Desk",
            listing: Some(&listing),
        }],
        true,
    );
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].location.unwrap().agent_id, "Casey");
    assert!(!rows[0].needs_password_to_name());
    assert!(!rows[0].files[0].file.spent);
    assert_eq!(DELETE_HOLD, Duration::from_millis(1500));
    assert!(rows[1].has_no_file());
    assert!(rows[2].needs_password_to_name());
    assert!(rows[2].files[0].file.spent);
    assert!(
        !archived_group(
            &places,
            &[ComputerFiles {
                computer: "Desk",
                listing: None
            }],
            true,
        )[1]
        .has_no_file()
    );
    assert!(
        !archived_group(
            &places,
            &[ComputerFiles {
                computer: "Desk",
                listing: Some(&listing)
            }],
            false
        )[1]
        .has_no_file()
    );
    assert!(rows[0].file_here("Desk").is_some());
    assert!(rows[0].file_here("Other").is_none());
    assert_eq!(
        BRING_BACK_WHERE_FILE_IS,
        "Use Alfonso on the computer with the file, or open a saved copy here."
    );
    assert_eq!(
        archive_age(Some("12 November"), Some("Test VM")),
        "Archived 12 November on Test VM"
    );
    assert_eq!(
        archive_age(Some("12 November"), None),
        "Archived 12 November"
    );
    assert_eq!(archive_age(None, Some("Test VM")), "Archived on Test VM");
    assert_eq!(archive_age(None, None), "Archived");
    assert_eq!(
        LOCKED_FILE,
        "Type its password to see which Fonso it holds."
    );
    assert_eq!(
        delete_warning("Clio"),
        "This may be the only copy of Clio. An older file can’t bring Clio back. Deleting it can’t be undone."
    );
    let says = |code: &str, detail: Option<serde_json::Value>| {
        let code = code.to_owned();
        refusal_words(&Refusal { code, detail }, &facts())
    };
    assert_eq!(says("disk_full", None), says("receiver_disk_full", None));
    for code in ["disk_full", "verify_failed", "interrupted"] {
        assert_ne!(says(code, None), REFUSED, "{code}");
    }
    let gone = "Part of this conversation was only in the backup, which is gone.";
    for code in ["cut_history_lost", "cut_history_untrusted"] {
        let detail = serde_json::json!({ "message": gone });
        assert_eq!(says(code, Some(detail)), gone);
        assert_eq!(says(code, None), REFUSED);
    }
    let in_use = Refusal {
        code: "archive_in_use".into(),
        detail: None,
    };
    assert_eq!(
        refusal_words(&in_use, &facts()),
        "This file is in use by an archive or a bring-back. Try again when that ends."
    );
    let later = Refusal {
        code: "unavailable".into(),
        detail: None,
    };
    let words = "This computer can’t work with archives right now. Nothing was changed. Try again in a minute.";
    assert_eq!(refusal_words(&later, &facts()), words);
    assert_eq!(
        transfer_error_words(&Error::Refused(later), &facts()),
        words
    );
}

#[test]
fn restore_password_and_compatibility_refusals_keep_distinct_words() {
    let wrong = Refusal {
        code: "archive_unreadable".into(),
        detail: Some(json!({"reason":"password"})),
    };
    assert!(asks_for_password_again(&wrong));
    assert_eq!(
        refusal_words(&wrong, &facts()),
        "That password doesn’t open this file. Nothing was changed."
    );
    let expired = Refusal {
        code: "archive_ticket_unknown".into(),
        detail: None,
    };
    assert!(asks_for_password_again(&expired));
    assert_eq!(
        refusal_words(&expired, &facts()),
        "Type the password again. The computer’s backup service restarted and forgot it."
    );
    assert_eq!(
        target_words(
            "Clio",
            "OpenCode",
            Suitability::DifferentRunner,
            &["mac-garden", "Test VM"]
        )
        .as_deref(),
        Some(
            "Clio runs on OpenCode, and this computer doesn’t run OpenCode. Bring it back on mac-garden or Test VM."
        )
    );
    assert_eq!(
        target_words(
            "Clio",
            "OpenCode",
            Suitability::VersionPairUntested,
            &["mac-garden"]
        )
        .as_deref(),
        Some(
            "This computer runs a different version of OpenCode from the one Clio was saved with, and moving a conversation between those two versions isn’t tested yet. Bring it back on mac-garden."
        )
    );
    assert_eq!(
        compatible_computers(&["mac-garden", "Test VM"]).as_deref(),
        Some("mac-garden and Test VM")
    );
}

/// What the person has to settle is named, since waiting ends none of it. A
/// reply under way still ends by itself.
#[test]
fn an_archive_names_what_waits_for_the_person() {
    let says = |participant: &str, reason: &str| {
        let detail = json!({"refs": [{
            "ref_kind": "session", "ref": "s", "participant": participant, "reason_code": reason
        }]});
        let refusal = Refusal {
            code: "agent_busy".into(),
            detail: Some(detail),
        };
        refusal_words(&refusal, &facts())
    };
    assert_eq!(
        says("basal", "approval_open"),
        "An approval for one of Clio’s automations still waits for you. Answer it under Approvals, then try again."
    );
    assert_eq!(
        says("basal", "reconcile_open"),
        "One of Clio’s automations isn’t through with its last run yet. Look at it under Flows, then try again."
    );
    assert_eq!(
        says("basal", "run_active"),
        "One of Clio’s automations is running. Try again when it ends."
    );
    assert_eq!(
        says("agent.session_liveness", "session_active"),
        "Clio is in the middle of a turn. Try again when it ends."
    );
}
