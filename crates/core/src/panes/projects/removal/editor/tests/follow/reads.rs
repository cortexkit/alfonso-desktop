//! When status reads go out, to whom, and when they stop.

use super::*;

fn pairs(list: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    list.iter().map(|&(s, c)| (s, c.to_owned())).collect()
}

#[test]
fn status_reads_go_only_to_the_reviewed_removal_one_per_pair_every_5000_ms() {
    let mut run = Run::new(&[
        (A, GroupId::MemoriesShared),
        (B, GroupId::Notes),
        (A, GroupId::QuickSessions),
        (A, GroupId::Display),
    ]);
    // Every service on every computer with a checked part gets its first
    // read at once, before any time passes: Workshop's Magic Context for its
    // notes and for the shared memories it receives, read once for both.
    assert_eq!(
        targets(&run.reads),
        pairs(&[
            ("chat-views", A),
            ("magic-context", A),
            ("magic-context", B),
            ("prefrontal", A),
        ])
    );
    for read in &run.reads {
        let id = match owner(read) {
            CV => json!({"removalId": RECEIPT}),
            MC | AC => json!({"removal_id": RECEIPT}),
        };
        assert_eq!(read.request.params(), &id, "only the registry's receipt");
    }
    // While a pair's read is out, no other goes to it, however long it is.
    assert!(run.editor.reads().is_empty());
    assert_eq!(run.editor.next_read_ms(), None);
    run.now += 3 * INTERVAL_MS;
    run.editor.tick(run.now);
    assert!(run.editor.reads().is_empty());

    // A reply makes the pair's next read due 5000 ms later. It moves no
    // revision: nothing the person could press depends on it.
    let revision = run.editor.revision();
    run.reply(MC, A, known(A, json!([issuer("pending", [1, 0, 1, 0])])));
    assert_eq!(run.editor.revision(), revision);
    assert_eq!(run.editor.next_read_ms(), Some(run.now + INTERVAL_MS));
    run.editor.tick(run.now + INTERVAL_MS - 1);
    assert!(run.editor.reads().is_empty());
    assert_eq!(run.wait(), pairs(&[("magic-context", A)]));

    // A failure waits the same 5000 ms. Pairs still waiting for an answer
    // are never asked twice.
    run.fail(AC, A);
    run.reply(MC, B, no_receipt(B));
    assert_eq!(run.editor.next_read_ms(), Some(run.now + INTERVAL_MS));
    assert_eq!(
        run.wait(),
        pairs(&[("magic-context", B), ("prefrontal", A)])
    );
    assert_eq!(run.wait(), pairs(&[]));
    assert_eq!(run.editor.revision(), revision);
}

#[test]
fn reads_stop_while_the_results_are_covered_and_a_reply_from_before_changes_nothing() {
    let mut run = Run::new(&[(A, GroupId::Notes)]);
    assert_eq!(targets(&run.reads), pairs(&[("magic-context", A)]));
    let waiting = lines(&run.editor);
    assert_eq!(
        waiting,
        [section(
            HERE,
            &[("Notes", Mark::Waiting, "Checking with this computer…")]
        )]
    );
    run.editor.cover();
    let late = Ok(known(A, json!([done("notes", 2, 0)])));
    assert_eq!(run.answer(MC, A, late), Answered::Stale);
    assert_eq!(lines(&run.editor), waiting);
    for _ in 0..3 {
        assert!(run.wait().is_empty(), "nothing goes out under a dialog");
    }
    assert_eq!(run.editor.next_read_ms(), None);

    // Uncovered, the read given up is asked again: more than 5000 ms have
    // passed since it went out.
    run.editor.uncover();
    let due = run.editor.reads();
    assert_eq!(targets(&due), pairs(&[("magic-context", A)]));
    run.reads.extend(due);
    run.reply(MC, A, known(A, json!([done("notes", 2, 0)])));
    assert_eq!(
        lines(&run.editor),
        [section(
            HERE,
            &[("Notes", Mark::Deleted, "2 notes deleted.")]
        )]
    );
}

#[test]
fn reads_stop_while_the_window_is_hidden_and_never_come_faster_than_5000_ms() {
    let mut run = Run::new(&[(A, GroupId::Notes)]);
    run.editor.visible(false);
    let late = Ok(known(A, json!([done("notes", 2, 0)])));
    assert_eq!(run.answer(MC, A, late), Answered::Stale);
    assert_eq!(run.editor.next_read_ms(), None);
    // Shown again at once, the read given up waits out its interval.
    run.editor.visible(true);
    assert!(run.editor.reads().is_empty());
    assert_eq!(run.editor.next_read_ms(), Some(NOW + INTERVAL_MS));
    assert_eq!(run.wait(), pairs(&[("magic-context", A)]));
    run.editor.visible(false);
    assert!(run.wait().is_empty());
    assert!(run.wait().is_empty());
    run.editor.visible(true);
    assert_eq!(targets(&run.editor.reads()), pairs(&[("magic-context", A)]));
}

#[test]
fn a_settled_removal_reads_nothing_more_and_a_late_reply_changes_nothing() {
    let mut run = Run::new(&[(A, GroupId::MemoriesShared)]);
    assert_eq!(
        targets(&run.reads),
        pairs(&[("magic-context", A), ("magic-context", B)])
    );
    // The issuer deleted nothing and sent no deletion records, so Workshop
    // has nothing to apply and its read out is no longer waited for.
    run.reply(MC, A, known(A, json!([issuer("done", [0, 0, 0, 0])])));
    let settled = lines(&run.editor);
    assert_eq!(
        settled,
        [section(
            "Shared records",
            &[("Memories", Mark::NoDeletions, "No deletions confirmed.")]
        )]
    );
    let late = Ok(known(B, json!([received(0, 0)])));
    assert_eq!(run.answer(MC, B, late), Answered::Stale);
    assert_eq!(lines(&run.editor), settled);
    assert_eq!(run.editor.next_read_ms(), None);
    assert!(run.wait().is_empty());
    assert!(run.wait().is_empty());
    assert_eq!(results(&run.editor).summary.tip, None);
}

#[test]
fn a_new_connection_or_membership_stops_every_read_and_leaves_open_parts_unconfirmed() {
    let changes: [fn(&mut Editor); 2] = [
        |e| {
            e.link(Link {
                computer: A.into(),
                epoch: 8,
            })
        },
        |e| e.roster(roster(&[(A, "Studio"), (B, "Garage")])),
    ];
    for change in changes {
        let mut run = Run::new(&[(A, GroupId::MemoriesShared), (A, GroupId::Notes)]);
        run.reply(
            MC,
            A,
            known(
                A,
                json!([issuer("done", [1, 0, 1, 0]), done("notes", 2, 0)]),
            ),
        );
        change(&mut run.editor);
        let late = Ok(known(B, json!([received(1, 0)])));
        assert_eq!(run.answer(MC, B, late), Answered::Stale);
        assert!(run.wait().is_empty());
        assert_eq!(run.editor.next_read_ms(), None);
        // What was read stays, under the names the review had.
        assert_eq!(
            lines(&run.editor),
            [
                section(
                    "Shared records",
                    &[(
                        "Memories",
                        Mark::NotConfirmed,
                        "1 memory deleted here. Workshop hasn’t confirmed whether it deleted 1 memory."
                    )]
                ),
                section(HERE, &[("Notes", Mark::Deleted, "2 notes deleted.")]),
            ]
        );
        assert_eq!(
            results(&run.editor).summary,
            plain("Not all deletions were confirmed", false)
        );
    }

    // Once everything settled, a new connection changes nothing.
    let mut run = Run::new(&[(A, GroupId::Notes)]);
    run.reply(MC, A, known(A, json!([done("notes", 2, 0)])));
    run.editor.link(Link {
        computer: A.into(),
        epoch: 8,
    });
    assert_eq!(
        lines(&run.editor),
        [section(
            HERE,
            &[("Notes", Mark::Deleted, "2 notes deleted.")]
        )]
    );
}

#[test]
fn a_reply_to_a_closed_review_reaches_no_later_opening() {
    let mut run = Run::new(&[(A, GroupId::Notes)]);
    let read = run.take(MC, A);
    drop(run);
    let mut reopened = Editor::open(Opening {
        id: OPENING + 1,
        plan: plan(true, &[A]),
        link: link(),
        roster: roster(&[(A, "Studio"), (B, "Workshop")]),
        keys: keys(&Arc::new(AtomicU64::new(0))),
    });
    let reply = Ok(known(A, json!([done("notes", 2, 0)])));
    assert_eq!(reopened.answer(read.ticket, reply, NOW), Answered::Stale);
    assert_eq!(reopened.draw(NOW).shown, Shown::Reading);
}

#[test]
fn a_failed_or_unreadable_reply_is_not_confirmation_and_keeps_earlier_counts() {
    let mut run = Run::new(&[(A, GroupId::MemoriesShared)]);
    run.reply(MC, A, known(A, json!([issuer("done", [1, 0, 1, 0])])));
    run.fail(MC, B);
    let doubted = [section(
        "Shared records",
        &[(
            "Memories",
            Mark::NotConfirmed,
            "1 memory deleted here. Workshop hasn’t confirmed whether it deleted 1 memory.",
        )],
    )];
    assert_eq!(lines(&run.editor), doubted);
    assert_eq!(
        results(&run.editor).summary,
        plain("Not all deletions were confirmed", false)
    );
    // An unreadable reply, and one for another computer, are no better.
    assert_eq!(run.wait(), pairs(&[("magic-context", B)]));
    assert_eq!(run.answer(MC, B, Ok(b"{}".to_vec())), Answered::Accepted);
    assert_eq!(lines(&run.editor), doubted);
    assert_eq!(run.wait(), pairs(&[("magic-context", B)]));
    let other = known(C, json!([received(1, 0)]));
    assert_eq!(run.answer(MC, B, Ok(other)), Answered::Accepted);
    assert_eq!(lines(&run.editor), doubted);
    // A later reply that can be taken clears the doubt.
    assert_eq!(run.wait(), pairs(&[("magic-context", B)]));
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
    assert_eq!(run.editor.next_read_ms(), None);
}

#[test]
fn a_membership_change_while_the_send_is_out_lets_no_status_read_go() {
    let other = || roster(&[(A, "Studio"), (C, "Workshop")]);
    let changes: [fn(&mut Editor); 2] = [
        |e| e.roster(roster(&[(A, "Studio"), (C, "Workshop")])),
        // Changed and changed back: the membership the removal was reviewed
        // for was gone meanwhile all the same.
        |e| {
            e.roster(roster(&[(A, "Studio"), (C, "Workshop")]));
            e.roster(roster(&[(A, "Studio"), (B, "Workshop")]));
        },
    ];
    for change in changes {
        let mut editor = confirmed_with(&[(B, GroupId::Notes)], change);
        assert!(editor.reads().is_empty(), "no read goes to the old member");
        assert_eq!(editor.next_read_ms(), None);
        editor.tick(NOW + 3 * INTERVAL_MS);
        assert!(editor.reads().is_empty());
        // The registry's receipt still stands, and the group it can't
        // follow is not confirmed.
        let results = results(&editor);
        assert_eq!(results.title, "Project removed: field-notes");
        assert_eq!(results.subtitle, "Your files and folders are unchanged.");
        assert_eq!(
            results.summary,
            plain("Not all deletions were confirmed", false)
        );
        assert_eq!(
            lines(&editor),
            [section(
                "Workshop",
                &[(
                    "Notes",
                    Mark::NotConfirmed,
                    "Workshop hasn’t confirmed whether it deleted 2 notes."
                )]
            )]
        );
    }

    // With nothing checked there is nothing to follow, and the
    // registration-only result stands.
    let mut editor = confirmed_with(&[], |e| e.roster(other()));
    assert!(editor.reads().is_empty());
    assert_eq!(editor.next_read_ms(), None);
    let results = results(&editor);
    assert_eq!(
        results.registration_only,
        Some("Project removed. No files were deleted.")
    );
    assert_eq!(results.summary.heading, Heading::NothingChosen);
    assert!(results.sections.is_empty());
}

#[test]
fn a_receipt_taken_under_a_covering_dialog_reads_once_it_is_uncovered() {
    let mut editor = confirmed_with(&[(B, GroupId::Notes)], Editor::cover);
    assert!(editor.reads().is_empty());
    assert_eq!(editor.next_read_ms(), None);
    assert_eq!(
        lines(&editor),
        [section(
            "Workshop",
            &[("Notes", Mark::Waiting, "Checking with Workshop…")]
        )]
    );
    editor.uncover();
    assert_eq!(targets(&editor.reads()), pairs(&[("magic-context", B)]));
}

#[test]
fn a_reply_with_an_earlier_time_than_a_tick_still_waits_a_full_interval() {
    let mut run = Run::new(&[(B, GroupId::Notes)]);
    run.editor.tick(NOW + 90_000);
    // The failure carries NOW, earlier than the tick already seen.
    run.fail(MC, B);
    run.editor.tick(NOW + 1);
    assert!(run.editor.reads().is_empty());
    assert_eq!(run.editor.next_read_ms(), Some(NOW + 90_000 + INTERVAL_MS));
    run.editor.tick(NOW + 90_000 + INTERVAL_MS - 1);
    assert!(run.editor.reads().is_empty());
    run.editor.tick(NOW + 90_000 + INTERVAL_MS);
    assert_eq!(targets(&run.editor.reads()), pairs(&[("magic-context", B)]));
}
