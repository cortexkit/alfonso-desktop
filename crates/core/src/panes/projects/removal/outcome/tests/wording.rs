//! The status lines and the results heading, read from removals built the
//! way the parent module's tests build them: recorded reviews, synthetic
//! status replies in the recorded shapes.

use super::*;
use crate::panes::projects::removal::outcome::words::{
    CLOSE_TIP, Heading, Summary, status, summary,
};

/// The project's name as the registry gives it in these tests' previews.
const NAME: &str = "field-notes";

impl Removal {
    /// Each section's heading with the status line of each of its groups.
    fn lines_with(&self, doubts: &Doubts) -> Vec<(String, Vec<String>)> {
        self.outcomes_with(doubts)
            .sections
            .into_iter()
            .map(|s| (s.heading, s.entries.iter().map(status).collect()))
            .collect()
    }

    fn lines(&self) -> Vec<(String, Vec<String>)> {
        self.lines_with(&Doubts::default())
    }

    /// The status line of the only checked group.
    fn line_with(&self, doubts: &Doubts) -> String {
        let lines = self.lines_with(doubts);
        let [(_, entries)] = lines.as_slice() else {
            panic!("expected one section, got {lines:?}")
        };
        let [line] = entries.as_slice() else {
            panic!("expected one group, got {entries:?}")
        };
        line.clone()
    }

    fn line(&self) -> String {
        self.line_with(&Doubts::default())
    }

    /// The status line of the group `id` in the section `heading`.
    fn line_of(&self, heading: &str, id: GroupId, doubts: &Doubts) -> String {
        let outcomes = self.outcomes_with(doubts);
        let entry = outcomes
            .sections
            .iter()
            .find(|s| s.heading == heading)
            .and_then(|s| s.entries.iter().find(|e| e.group == id))
            .expect("the group in that section");
        status(entry)
    }

    fn summary_with(&self, doubts: &Doubts) -> Summary {
        summary(&self.outcomes_with(doubts), NAME)
    }

    fn summary(&self) -> Summary {
        self.summary_with(&Doubts::default())
    }
}

fn plain(heading: &str, working: bool) -> Summary {
    Summary {
        heading: Heading::Plain(heading.into()),
        tip: working.then_some(CLOSE_TIP),
    }
}

fn not_sent(text: &str, working: bool) -> Summary {
    Summary {
        heading: Heading::NotSent {
            title: "Check your other computers",
            text: text.into(),
        },
        tip: working.then_some(CLOSE_TIP),
    }
}

const SECOND: &str = "If you still see field-notes on another computer, remove it there too.";

#[test]
fn a_computer_that_has_not_reported_is_checked_with_then_waited_for() {
    let mut removal = confirmed(&[A, B], &[], &[(B, GroupId::Notes)]);
    assert_eq!(removal.line(), "Checking with Workshop…");
    assert_eq!(removal.summary(), plain("Deleting selected records", true));
    removal.read(MC, B, no_receipt(B));
    assert_eq!(
        removal.line(),
        "Workshop hasn’t received the request to delete 2 notes yet."
    );
    assert_eq!(removal.summary(), plain("Deleting selected records", true));
    removal.read(MC, B, known(B, json!([verdict("notes", LOCAL, "pending")])));
    assert_eq!(removal.line(), "Waiting for Workshop.");
    // A failed read is no confirmation, and stops nothing else: no tip,
    // because nothing is known to be working.
    let doubts = failed(MC, B);
    assert_eq!(
        removal.line_with(&doubts),
        "Workshop hasn’t confirmed whether it deleted 2 notes."
    );
    assert_eq!(
        removal.summary_with(&doubts),
        plain("Not all deletions were confirmed", false)
    );
    removal.read(MC, B, known(B, json!([done("notes", 2, 0)])));
    assert_eq!(removal.line(), "2 notes deleted.");
    assert_eq!(removal.summary(), plain("Selected records removed", false));
}

#[test]
fn the_serving_computer_is_this_computer_in_a_sentence() {
    let mut removal = confirmed(&[A], &[], &[(A, GroupId::Notes)]);
    assert_eq!(removal.line(), "Checking with this computer…");
    removal.read(MC, A, no_receipt(A));
    assert_eq!(
        removal.line(),
        "This computer hasn’t received the request to delete 2 notes yet."
    );
    // This computer is the one deleting, so it says what it deletes rather
    // than waiting for itself.
    removal.read(MC, A, known(A, json!([verdict("notes", LOCAL, "pending")])));
    assert_eq!(removal.line(), "Still deleting 2 notes.");
    assert_eq!(
        removal.line_with(&abandoned()),
        "This computer hasn’t confirmed whether it deleted 2 notes."
    );
}

#[test]
fn this_computer_still_deleting_names_what_it_deletes_and_another_is_waited_for() {
    let mut removal = confirmed(
        &[A, B],
        &[],
        &[
            (A, GroupId::Notes),
            (A, GroupId::Records),
            (B, GroupId::Notes),
        ],
    );
    removal.read(
        MC,
        A,
        known(
            A,
            json!([
                verdict("notes", LOCAL, "pending"),
                verdict("records", LOCAL, "pending")
            ]),
        ),
    );
    removal.read(MC, B, known(B, json!([verdict("notes", LOCAL, "pending")])));
    let line = |heading, id| removal.line_of(heading, id, &Doubts::default());
    assert_eq!(line(HERE, GroupId::Notes), "Still deleting 2 notes.");
    // Project records are reviewed with no single count, so the group alone.
    assert_eq!(
        line(HERE, GroupId::Records),
        "Still deleting the project records."
    );
    assert_eq!(line("Workshop", GroupId::Notes), "Waiting for Workshop.");
    assert_eq!(removal.summary(), plain("Deleting selected records", true));
}

#[test]
fn refusals_are_not_confirmed_and_an_expired_review_says_so() {
    let mut removal = confirmed(
        &[A, B, C],
        &[],
        &[
            (A, GroupId::Notes),
            (B, GroupId::Notes),
            (C, GroupId::Records),
        ],
    );
    removal.read(
        MC,
        A,
        known(A, json!([verdict("notes", LOCAL, "review_expired")])),
    );
    removal.read(
        MC,
        B,
        known(B, json!([verdict("notes", LOCAL, "not_reviewed_here")])),
    );
    removal.read(
        MC,
        C,
        known(C, json!([verdict("records", LOCAL, "review_mismatch")])),
    );
    // Project records are reviewed only as several kinds of rows, so the
    // sentence names the group without a count.
    assert_eq!(
        removal.lines(),
        [
            (
                HERE.to_owned(),
                vec!["The review expired before this computer received the request.".to_owned()]
            ),
            (
                "Attic".to_owned(),
                vec!["Attic hasn’t confirmed whether it deleted the project records.".to_owned()]
            ),
            (
                "Workshop".to_owned(),
                vec!["Workshop hasn’t confirmed whether it deleted 2 notes.".to_owned()]
            ),
        ]
    );
    assert_eq!(
        removal.summary(),
        plain("Not all deletions were confirmed", false)
    );
}

#[test]
fn record_totals_show_their_nonzero_facts_in_order() {
    let pick = [(A, GroupId::QuickSessions), (A, GroupId::Display)];
    let line = |counts: [u64; 4], state: &str| {
        let mut removal = confirmed(&[A], &[], &pick);
        removal.read(CV, A, tool_records(state, counts));
        removal.line_of(HERE, GroupId::Display, &Doubts::default())
    };
    assert_eq!(
        line([1, 1, 1, 1], "done"),
        "1 tool record deleted. 1 already gone. 1 changed since the review. 1 kept."
    );
    // The section holds the chats too, so a line that doesn't say which
    // group it is about begins with the group's name.
    assert_eq!(
        line([0, 0, 2, 2], "done"),
        "Tool records: 2 changed since the review. 2 kept."
    );
    assert_eq!(line([0, 4, 0, 0], "done"), "Tool records: 4 already gone.");
    assert_eq!(
        line([0, 0, 0, TOOL_RECORDS], "none_removed"),
        "Tool records: The chats were kept, so their records stayed too."
    );
    assert_eq!(
        line([0, 1, 0, 3], "none_removed"),
        "Tool records: 1 already gone. The chats were kept, so their records stayed too."
    );
    // The sentence names the group itself, so no group name goes before it.
    assert_eq!(
        line([0, 0, 0, 0], "waiting"),
        "Still deleting 4 tool records."
    );
}

#[test]
fn a_mixed_computer_has_a_line_for_each_group() {
    let mut removal = confirmed(
        &[A, B],
        &[],
        &[
            (B, GroupId::QuickSessions),
            (B, GroupId::Display),
            (B, GroupId::Notes),
            (B, GroupId::Records),
        ],
    );
    removal.read(
        MC,
        B,
        known(
            B,
            json!([done("notes", 2, 1), verdict("records", LOCAL, "pending")]),
        ),
    );
    removal.read(
        AC,
        B,
        known(B, json!([verdict("quick_sessions", LOCAL, "pending")])),
    );
    let doubts = failed(CV, B);
    let line = |id| removal.line_of("Workshop", id, &doubts);
    assert_eq!(
        line(GroupId::Notes),
        "2 notes deleted. 1 changed since the review."
    );
    assert_eq!(
        line(GroupId::QuickSessions),
        "Quick sessions: Waiting for Workshop."
    );
    assert_eq!(
        line(GroupId::Records),
        "Project records: Waiting for Workshop."
    );
    assert_eq!(
        line(GroupId::Display),
        "Workshop hasn’t confirmed whether it deleted 4 tool records."
    );
    assert_eq!(
        removal.summary_with(&doubts),
        plain("Not all deletions were confirmed", true)
    );

    removal.read(AC, B, known(B, json!([done("quick_sessions", 1, 0)])));
    removal.read(
        MC,
        B,
        known(B, json!([done("notes", 2, 1), done("records", 3, 0)])),
    );
    removal.read(CV, B, tool_records("done", [TOOL_RECORDS, 0, 0, 0]));
    let line = |id| removal.line_of("Workshop", id, &Doubts::default());
    assert_eq!(line(GroupId::QuickSessions), "1 quick session deleted.");
    assert_eq!(line(GroupId::Display), "4 tool records deleted.");
    assert_eq!(line(GroupId::Records), "3 project records deleted.");
    // One computer deleted some and kept one: not every local record kept.
    assert_eq!(removal.summary(), plain("Some records were kept", false));
}

#[test]
fn chat_summaries_count_records_and_name_the_group_without_a_review_count() {
    let mut removal = confirmed(&[A], &[], &[(A, GroupId::Chats)]);
    removal.read(MC, A, no_receipt(A));
    assert_eq!(
        removal.line(),
        "This computer hasn’t received the request to delete the chat summaries yet."
    );
    removal.read(MC, A, known(A, json!([done("chats", 7, 0)])));
    assert_eq!(removal.line(), "7 chat summary records deleted.");
}

#[test]
fn shared_receivers_say_where_and_are_never_added_to_the_issuer() {
    let mut removal = confirmed(
        &[A, B, C],
        &[],
        &[(A, GroupId::MemoriesShared), (A, GroupId::Notes)],
    );
    removal.read(
        MC,
        A,
        known(
            A,
            json!([issuer("done", [5, 0, 5, 0]), done("notes", 2, 0)]),
        ),
    );
    assert_eq!(
        removal.line_of(
            "Shared records",
            GroupId::MemoriesShared,
            &Doubts::default()
        ),
        "5 memories deleted here. Waiting for Attic. Waiting for Workshop."
    );
    removal.read(MC, B, known(B, json!([received(5, 0)])));
    removal.read(MC, C, known(C, json!([received(4, 1)])));
    // Each computer's own counts after the issuer's, Attic before Workshop
    // as the list orders them; 5, 4 and 5, never 14.
    assert_eq!(
        removal.lines(),
        [
            (
                "Shared records".to_owned(),
                vec![
                    "5 memories deleted here. 4 memories deleted on Attic. One edited memory was \
                     kept. 5 memories deleted on Workshop."
                        .to_owned()
                ]
            ),
            (HERE.to_owned(), vec!["2 notes deleted.".to_owned()]),
        ]
    );
    assert_eq!(removal.summary(), plain("Some records were kept", false));
}

#[test]
fn a_receiver_that_alone_kept_an_item_says_so_itself() {
    let mut removal = confirmed(&[A, B], &[], &[(A, GroupId::MemoriesShared)]);
    removal.read(MC, A, known(A, json!([issuer("done", [2, 0, 2, 0])])));
    removal.read(MC, B, known(B, json!([received(1, 1)])));
    assert_eq!(
        removal.line(),
        "2 memories deleted here. 1 memory deleted on Workshop. One edited memory was kept."
    );
    assert_eq!(removal.summary(), plain("Some records were kept", false));

    // A receiver that deleted nothing still names itself on its first fact.
    let mut kept = confirmed(&[A, B], &[], &[(A, GroupId::MemoriesShared)]);
    kept.read(MC, A, known(A, json!([issuer("done", [1, 0, 1, 0])])));
    kept.read(MC, B, known(B, json!([received(0, 1)])));
    assert_eq!(
        kept.line(),
        "1 memory deleted here. One edited memory was kept on Workshop."
    );
}

#[test]
fn exactly_one_edited_memory_has_its_own_sentence() {
    let mut one = confirmed(&[A, B], &[], &[(A, GroupId::MemoriesShared)]);
    one.read(MC, A, known(A, json!([issuer("done", [2, 1, 2, 0])])));
    one.read(MC, B, known(B, json!([received(2, 0)])));
    assert_eq!(
        one.line(),
        "2 memories deleted here. One edited memory was kept. 2 memories deleted on Workshop."
    );
    assert_eq!(one.summary(), plain("Some records were kept", false));

    let mut two = confirmed(&[A], &[], &[(A, GroupId::MemoriesLocal)]);
    two.read(MC, A, known(A, json!([done("memories_local", 5, 2)])));
    assert_eq!(
        two.line(),
        "5 memories deleted. 2 changed since the review."
    );

    // Only a memory is an edited memory.
    let mut note = confirmed(&[A], &[], &[(A, GroupId::Notes)]);
    note.read(MC, A, known(A, json!([done("notes", 1, 1)])));
    assert_eq!(note.line(), "1 note deleted. 1 changed since the review.");
}

#[test]
fn reported_facts_beside_outstanding_work_wait_for_the_rest() {
    let mut removal = confirmed(&[A, B], &[], &[(A, GroupId::MemoriesShared)]);
    // Still sending: this computer's own counts say what it has done, and
    // only the other computer is waited for.
    removal.read(MC, A, known(A, json!([issuer("pending", [1, 0, 0, 0])])));
    assert_eq!(
        removal.line(),
        "1 memory deleted here. Waiting for Workshop."
    );
    assert_eq!(removal.summary(), plain("Deleting selected records", true));
    removal.read(MC, A, known(A, json!([issuer("done", [1, 0, 1, 0])])));
    removal.read(MC, B, no_receipt(B));
    assert_eq!(
        removal.line(),
        "1 memory deleted here. Waiting for Workshop."
    );
    assert_eq!(removal.summary(), plain("Deleting selected records", true));
}

#[test]
fn a_failed_read_keeps_the_counts_accepted_before() {
    let mut removal = confirmed(&[A, B], &[], &[(A, GroupId::MemoriesShared)]);
    removal.read(MC, A, known(A, json!([issuer("done", [3, 0, 3, 0])])));
    removal.read(MC, B, known(B, json!([received(1, 0)])));
    assert_eq!(
        removal.line(),
        "3 memories deleted here. 1 memory deleted on Workshop. Waiting for Workshop."
    );
    let doubts = failed(MC, B);
    assert_eq!(
        removal.line_with(&doubts),
        "3 memories deleted here. 1 memory deleted on Workshop. Workshop hasn’t confirmed \
         the final result."
    );
    assert_eq!(
        removal.summary_with(&doubts),
        plain("Not all deletions were confirmed", false)
    );
    // Reads stopped for good: the same, and nothing is said to be working.
    assert_eq!(removal.line_with(&abandoned()), removal.line_with(&doubts));
    assert_eq!(
        removal.summary_with(&abandoned()),
        plain("Not all deletions were confirmed", false)
    );

    // The issuer's own read failed while it was still sending.
    let mut sending = confirmed(&[A, B], &[], &[(A, GroupId::MemoriesShared)]);
    sending.read(MC, A, known(A, json!([issuer("pending", [1, 0, 0, 0])])));
    assert_eq!(
        sending.line_with(&failed(MC, A)),
        "1 memory deleted here. This computer hasn’t confirmed the final result. Waiting for \
         Workshop."
    );
    // A computer that reported nothing yet keeps the reviewed count.
    assert_eq!(
        sending.line_with(&abandoned()),
        "1 memory deleted here. This computer hasn’t confirmed the final result. Workshop \
         hasn’t confirmed whether it deleted 1 memory."
    );
}

#[test]
fn an_unconfirmed_line_whose_facts_name_no_group_begins_with_the_group() {
    let removal = confirmed(
        &[A, B],
        &[],
        &[(B, GroupId::QuickSessions), (B, GroupId::Display)],
    );
    let outcomes = removal.outcomes_with(&failed(CV, B));
    let mut entry = outcomes.sections[0]
        .entries
        .iter()
        .find(|e| e.group == GroupId::Display)
        .expect("tool records beside the chats")
        .clone();
    assert!(entry.labelled && entry.parts[0].unconfirmed);
    // Chat Views gives no counts until it is done, so this unsettled
    // count is synthetic: a fact that doesn't name the group, then a doubt.
    entry.parts[0].state = State::Counted {
        counts: Counted::Records(RecordTotals {
            none_removed: false,
            deleted: 0,
            already_gone: 1,
            changed: 0,
            kept: 0,
        }),
        settled: false,
    };
    assert_eq!(
        status(&entry),
        "Tool records: 1 already gone. Workshop hasn’t confirmed the final result."
    );
}

#[test]
fn deletions_not_sent_warn_once_per_group_even_beside_other_trouble() {
    let mut two = confirmed(&[A, B], &[], &[(A, GroupId::MemoriesShared)]);
    two.read(MC, A, known(A, json!([issuer("done", [1, 0, 0, 2])])));
    // Nothing was sent, so Workshop had nothing to receive and says nothing.
    assert_eq!(two.line(), "1 memory deleted here.");
    assert_eq!(
        two.summary(),
        not_sent(
            &format!("Two deletions couldn’t be sent and won’t be retried. {SECOND}"),
            false
        )
    );

    // One record not sent to two receivers is one deletion. While the
    // receivers still work the warning stays and the tip shows; a failed
    // read beside it doesn't replace the warning either.
    let mut one = confirmed(&[A, B, C], &[], &[(A, GroupId::MemoriesShared)]);
    one.read(MC, A, known(A, json!([issuer("done", [2, 0, 1, 1])])));
    let warning = format!("One deletion couldn’t be sent and won’t be retried. {SECOND}");
    assert_eq!(one.summary(), not_sent(&warning, true));
    assert_eq!(
        one.summary_with(&failed(MC, B)),
        not_sent(&warning, true),
        "Attic still works"
    );
    assert_eq!(one.summary_with(&abandoned()), not_sent(&warning, false));

    // Several groups' records not sent add up.
    let mut outcomes = two.outcomes();
    let mut other = outcomes.sections[0].entries[0].clone();
    other.group = GroupId::AnswersShared;
    other.mark = Mark::NotSent(1);
    outcomes.sections[0].entries.push(other);
    assert_eq!(
        summary(&outcomes, NAME),
        not_sent(
            &format!("3 deletions couldn’t be sent and won’t be retried. {SECOND}"),
            false
        )
    );
}

#[test]
fn nothing_deleted_claims_no_deletion() {
    let mut zero = confirmed(&[A], &[], &[(A, GroupId::Notes)]);
    zero.read(MC, A, known(A, json!([done("notes", 0, 0)])));
    assert_eq!(zero.line(), "No deletions confirmed.");
    assert_eq!(zero.summary(), plain("Project removed", false));

    // Beside a real deletion the heading still claims none for every group.
    let mut beside = confirmed(&[A, B], &[], &[(A, GroupId::Notes), (B, GroupId::Notes)]);
    beside.read(MC, A, known(A, json!([done("notes", 0, 0)])));
    beside.read(MC, B, known(B, json!([done("notes", 2, 0)])));
    assert_eq!(beside.summary(), plain("Project removed", false));

    // The issuer sent nothing, so the receiver adds neither words nor counts.
    let mut shared = confirmed(&[A, B], &[], &[(A, GroupId::MemoriesShared)]);
    shared.read(MC, A, known(A, json!([issuer("done", [0, 0, 0, 0])])));
    assert_eq!(shared.line(), "No deletions confirmed.");
    assert_eq!(shared.summary(), plain("Project removed", false));

    let mut expired = confirmed(&[A, B], &[], &[(A, GroupId::MemoriesShared)]);
    expired.read(
        MC,
        A,
        known(
            A,
            json!([verdict("memories_shared", SHARED, "review_expired")]),
        ),
    );
    assert_eq!(
        expired.line(),
        "The review expired before this computer received the request."
    );
    assert_eq!(expired.summary(), plain("Some records were kept", false));
}

#[test]
fn computers_that_kept_every_local_record_are_counted() {
    let mut removal = confirmed(
        &[A, B, C],
        &[],
        &[
            (A, GroupId::Notes),
            (B, GroupId::Notes),
            (C, GroupId::Notes),
        ],
    );
    removal.read(MC, A, known(A, json!([done("notes", 2, 0)])));
    removal.read(
        MC,
        B,
        known(B, json!([verdict("notes", LOCAL, "review_expired")])),
    );
    removal.read(MC, C, known(C, json!([done("notes", 0, 2)])));
    assert_eq!(
        removal.lines(),
        [
            (HERE.to_owned(), vec!["2 notes deleted.".to_owned()]),
            (
                "Attic".to_owned(),
                vec!["2 changed since the review.".to_owned()]
            ),
            (
                "Workshop".to_owned(),
                vec!["The review expired before Workshop received the request.".to_owned()]
            ),
        ]
    );
    assert_eq!(
        removal.summary(),
        plain("Two computers kept their local records", false)
    );

    let mut one = confirmed(&[A, B], &[], &[(A, GroupId::Notes), (B, GroupId::Notes)]);
    one.read(MC, A, known(A, json!([done("notes", 2, 0)])));
    one.read(MC, B, known(B, json!([done("notes", 0, 2)])));
    assert_eq!(
        one.summary(),
        plain("One computer kept its local records", false)
    );

    let mut three = confirmed(
        &[A, B, C],
        &[],
        &[
            (A, GroupId::Notes),
            (B, GroupId::Notes),
            (C, GroupId::Notes),
        ],
    );
    for computer in [A, B, C] {
        three.read(
            MC,
            computer,
            known(computer, json!([verdict("notes", LOCAL, "review_expired")])),
        );
    }
    assert_eq!(
        three.summary(),
        plain("3 computers kept their local records", false)
    );
}

#[test]
fn nothing_checked_leaves_the_registration_words() {
    let removal = confirmed(&[A, B], &[], &[]);
    assert_eq!(
        removal.summary(),
        Summary {
            heading: Heading::NothingChosen,
            tip: None,
        }
    );
}
