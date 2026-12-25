//! Recorded-shape replies replayed through the status reads, each pinning
//! the results' exact counts, names, marks and heading as they arrive.

use super::*;

fn not_sent(text: &str, working: bool) -> Summary {
    Summary {
        heading: Heading::NotSent {
            title: "Check your other computers",
            text: text.into(),
        },
        tip: working.then_some(CLOSE_TIP),
    }
}

#[test]
fn a_changed_chat_that_was_kept_keeps_its_records() {
    let mut run = Run::new(&[(A, GroupId::QuickSessions), (A, GroupId::Display)]);
    assert_eq!(
        lines(&run.editor),
        // In the reading's order: Chat Views' rows before Agent
        // Coordination's, as the preview listed the services.
        [section(
            HERE,
            &[
                (
                    "Tool records",
                    Mark::Waiting,
                    "Tool records: Checking with this computer…"
                ),
                (
                    "Quick sessions",
                    Mark::Waiting,
                    "Quick sessions: Checking with this computer…"
                ),
            ]
        )]
    );
    assert_eq!(
        results(&run.editor).summary,
        plain("Deleting selected records", true)
    );
    run.reply(AC, A, known(A, json!([done("quick_sessions", 0, 1)])));
    run.reply(CV, A, tool_records("none_removed", [0, 0, 0, TOOL_RECORDS]));
    assert_eq!(
        lines(&run.editor),
        [section(
            HERE,
            &[
                (
                    "Tool records",
                    Mark::Kept,
                    "Tool records: The chats were kept, so their records stayed too."
                ),
                (
                    "Quick sessions",
                    Mark::KeptSome(1),
                    "Quick sessions: 1 changed since the review."
                ),
            ]
        )]
    );
    assert_eq!(
        results(&run.editor).summary,
        plain("One computer kept its local records", false)
    );
    assert_eq!(run.editor.next_read_ms(), None);
}

#[test]
fn a_receiver_that_lags_is_waited_for_and_never_counted_with_the_issuer() {
    let mut run = Run::new(&[(A, GroupId::MemoriesShared)]);
    run.reply(MC, A, known(A, json!([issuer("done", [1, 0, 1, 0])])));
    run.reply(MC, B, no_receipt(B));
    assert_eq!(
        lines(&run.editor),
        [section(
            "Shared records",
            &[(
                "Memories",
                Mark::InProgress,
                "1 memory deleted here. Waiting for Workshop."
            )]
        )]
    );
    assert_eq!(
        results(&run.editor).summary,
        plain("Deleting selected records", true)
    );
    // The issuer settled, so only Workshop is read again.
    assert_eq!(run.wait(), [("magic-context", B.to_owned())]);
    run.reply(MC, B, known(B, json!([received(1, 0)])));
    assert_eq!(
        lines(&run.editor),
        [section(
            "Shared records",
            &[(
                "Memories",
                Mark::Deleted,
                "1 memory deleted here. 1 memory deleted on Workshop."
            )]
        )]
    );
    assert_eq!(
        results(&run.editor).summary,
        plain("Selected records removed", false)
    );
}

#[test]
fn deletion_records_not_sent_warn_while_sending_and_after() {
    let warning = "One deletion couldn’t be sent and won’t be retried. If you still see \
                   field-notes on another computer, remove it there too.";
    let mut run = Run::new(&[(A, GroupId::MemoriesShared)]);
    run.reply(MC, A, known(A, json!([issuer("pending", [1, 0, 0, 1])])));
    assert_eq!(
        lines(&run.editor),
        [section(
            "Shared records",
            &[(
                "Memories",
                Mark::NotSent(1),
                "1 memory deleted here. Waiting for Workshop."
            )]
        )]
    );
    assert_eq!(results(&run.editor).summary, not_sent(warning, true));
    assert_eq!(run.wait(), [("magic-context", A.to_owned())]);
    run.reply(MC, A, known(A, json!([issuer("done", [1, 0, 0, 1])])));
    // Nothing was sent, so Workshop has nothing to apply or report.
    assert_eq!(
        lines(&run.editor),
        [section(
            "Shared records",
            &[("Memories", Mark::NotSent(1), "1 memory deleted here.")]
        )]
    );
    assert_eq!(results(&run.editor).summary, not_sent(warning, false));
    let late = Ok(known(B, json!([received(1, 0)])));
    assert_eq!(run.answer(MC, B, late), Answered::Stale);
    assert_eq!(run.editor.next_read_ms(), None);
}

#[test]
fn a_known_deletion_is_deleted() {
    let mut run = Run::new(&[(A, GroupId::Notes)]);
    run.reply(MC, A, known(A, json!([done("notes", 2, 0)])));
    let results = results(&run.editor);
    assert_eq!(results.title, "Project removed: field-notes");
    assert_eq!(results.subtitle, "Your files and folders are unchanged.");
    assert_eq!(results.registration_only, None);
    assert_eq!(results.summary, plain("Selected records removed", false));
    assert_eq!(
        lines(&run.editor),
        [section(
            HERE,
            &[("Notes", Mark::Deleted, "2 notes deleted.")]
        )]
    );
    assert!(run.wait().is_empty());
}

#[test]
fn records_kept_and_changed_are_counted_apart_from_those_deleted() {
    let mut run = Run::new(&[(A, GroupId::QuickSessions), (A, GroupId::Display)]);
    run.reply(AC, A, known(A, json!([done("quick_sessions", 1, 0)])));
    run.reply(CV, A, tool_records("done", [2, 0, 1, 1]));
    assert_eq!(
        lines(&run.editor),
        [section(
            HERE,
            &[
                (
                    "Tool records",
                    Mark::KeptSome(2),
                    "2 tool records deleted. 1 changed since the review. 1 kept."
                ),
                ("Quick sessions", Mark::Deleted, "1 quick session deleted."),
            ]
        )]
    );
    assert_eq!(
        results(&run.editor).summary,
        plain("Some records were kept", false)
    );
}

#[test]
fn nothing_checked_reads_nothing_and_shows_the_registration_alone() {
    let mut run = Run::new(&[]);
    assert!(run.reads.is_empty());
    assert_eq!(run.editor.next_read_ms(), None);
    assert!(run.wait().is_empty());
    assert_eq!(
        results(&run.editor),
        Results {
            title: "Project removed: field-notes".into(),
            subtitle: "Your files and folders are unchanged.",
            summary: Summary {
                heading: Heading::NothingChosen,
                tip: None,
            },
            registration_only: Some("Project removed. No files were deleted."),
            sections: Vec::new(),
        }
    );
}

#[test]
fn a_computer_without_the_request_has_not_received_it_yet() {
    let mut run = Run::new(&[(B, GroupId::Notes)]);
    run.reply(MC, B, no_receipt(B));
    assert_eq!(
        lines(&run.editor),
        [section(
            "Workshop",
            &[(
                "Notes",
                Mark::Waiting,
                "Workshop hasn’t received the request to delete 2 notes yet."
            )]
        )]
    );
    assert_eq!(
        results(&run.editor).summary,
        plain("Deleting selected records", true)
    );
    assert_eq!(run.wait(), [("magic-context", B.to_owned())]);
}

#[test]
fn another_computers_own_group_counts_only_from_its_own_report() {
    let mut run = Run::new(&[(A, GroupId::Notes), (B, GroupId::Notes)]);
    run.reply(MC, A, known(A, json!([done("notes", 2, 0)])));
    // This computer's report says nothing about Workshop's notes.
    assert_eq!(
        lines(&run.editor),
        [
            section(HERE, &[("Notes", Mark::Deleted, "2 notes deleted.")]),
            section(
                "Workshop",
                &[("Notes", Mark::Waiting, "Checking with Workshop…")]
            ),
        ]
    );
    run.fail(MC, B);
    assert_eq!(
        lines(&run.editor)[1],
        section(
            "Workshop",
            &[(
                "Notes",
                Mark::NotConfirmed,
                "Workshop hasn’t confirmed whether it deleted 2 notes."
            )]
        )
    );
    assert_eq!(
        results(&run.editor).summary,
        plain("Not all deletions were confirmed", false)
    );
    assert_eq!(run.wait(), [("magic-context", B.to_owned())]);
    run.reply(MC, B, known(B, json!([done("notes", 2, 0)])));
    assert_eq!(
        lines(&run.editor),
        [
            section(HERE, &[("Notes", Mark::Deleted, "2 notes deleted.")]),
            section("Workshop", &[("Notes", Mark::Deleted, "2 notes deleted.")]),
        ]
    );
    assert_eq!(
        results(&run.editor).summary,
        plain("Selected records removed", false)
    );
}

#[test]
fn one_computers_groups_each_move_on_as_their_reports_arrive() {
    let mut run = Run::new(&[
        (B, GroupId::WorkerChats),
        (B, GroupId::Display),
        (B, GroupId::Notes),
    ]);
    assert_eq!(
        targets(&run.reads),
        [
            ("chat-views", B.to_owned()),
            ("magic-context", B.to_owned()),
            ("prefrontal", B.to_owned()),
        ]
    );
    // Notes deleted, worker chats still pending, and Chat Views' read failed.
    run.reply(MC, B, known(B, json!([done("notes", 2, 0)])));
    run.reply(AC, B, known(B, json!([verdict("worker_chats", "pending")])));
    run.fail(CV, B);
    assert_eq!(
        lines(&run.editor),
        [section(
            "Workshop",
            &[
                ("Notes", Mark::Deleted, "2 notes deleted."),
                (
                    "Tool records",
                    Mark::NotConfirmed,
                    "Workshop hasn’t confirmed whether it deleted 4 tool records."
                ),
                (
                    "Worker chats",
                    Mark::InProgress,
                    "Worker chats: Waiting for Workshop."
                ),
            ]
        )]
    );
    assert_eq!(
        results(&run.editor).summary,
        plain("Not all deletions were confirmed", true)
    );

    // The notes settled; the other two are read again.
    assert_eq!(
        run.wait(),
        [("chat-views", B.to_owned()), ("prefrontal", B.to_owned())]
    );
    run.reply(CV, B, tool_records("waiting", [0, 0, 0, 0]));
    assert_eq!(
        lines(&run.editor)[0].1[1],
        (
            "Tool records",
            Mark::InProgress,
            "Tool records: Waiting for Workshop.".to_owned()
        )
    );
    assert_eq!(
        results(&run.editor).summary,
        plain("Deleting selected records", true)
    );
    run.reply(AC, B, known(B, json!([done("worker_chats", 1, 0)])));
    assert_eq!(
        lines(&run.editor),
        [section(
            "Workshop",
            &[
                ("Notes", Mark::Deleted, "2 notes deleted."),
                (
                    "Tool records",
                    Mark::InProgress,
                    "Tool records: Waiting for Workshop."
                ),
                ("Worker chats", Mark::Deleted, "1 worker chat deleted."),
            ]
        )]
    );
    assert_eq!(
        results(&run.editor).summary,
        plain("Deleting selected records", true)
    );

    assert_eq!(run.wait(), [("chat-views", B.to_owned())]);
    run.reply(CV, B, tool_records("done", [TOOL_RECORDS, 0, 0, 0]));
    assert_eq!(
        lines(&run.editor),
        [section(
            "Workshop",
            &[
                ("Notes", Mark::Deleted, "2 notes deleted."),
                ("Tool records", Mark::Deleted, "4 tool records deleted."),
                ("Worker chats", Mark::Deleted, "1 worker chat deleted."),
            ]
        )]
    );
    assert_eq!(
        results(&run.editor).summary,
        plain("Selected records removed", false)
    );
    assert_eq!(run.editor.next_read_ms(), None);
}
