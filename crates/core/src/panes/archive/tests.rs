use serde_json::json;

use super::*;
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
        cut_id: "cut".into(),
        agent_id: "agent".into(),
        state: stage,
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
        "Bring it back from the app on a computer that holds its file."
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
        "This may be the only copy of Clio. Deleting it can’t be undone."
    );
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
        compatible_computers(&["mac-garden", "Test VM"], "OpenCode").as_deref(),
        Some("mac-garden and Test VM, which run OpenCode")
    );
}
