use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};

use super::*;
use crate::wire::projects::removal::{Target, preview};

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccc";
const D: &str = "dddddddddddddddddddddddddddddddd";
const E: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
/// Both recorded reviews expire at this time.
const END: u64 = 1_802_592_000_000;
const NOW: u64 = END - 1;
// Leave time for the service to warm up without expiring the review itself.
const RETRY_START: u64 = END - 300_000;
const OPENING: u64 = 3;

const ROSTER: &str = "The computers with records of this project can’t be listed right now. You can still take the project off your lists. Its records stay on every computer.";
const EXPIRED: &str =
    "This review expired. Close it and review the project again. Nothing was removed.";
const CHANGED: &str =
    "The project changed. Close this review and check the list again. Nothing was removed.";
const STUDIO_REFUSED: &str = "The records on Studio can’t be reviewed right now. You can still take the project off your lists. Its records stay on every computer.";
const WORKSHOP_REFUSED: &str = "The records on Workshop can’t be reviewed right now. You can still take the project off your lists. Its records stay on every computer.";
const STUDIO_UNANSWERED: &str = "Studio didn’t answer, so its records of this project can’t be reviewed. You can still take the project off your lists. Its records stay on every computer.";
const WORKSHOP_UNANSWERED: &str = "Workshop didn’t answer, so its records of this project can’t be reviewed. You can still take the project off your lists. Its records stay on every computer.";

/// A registration-only preview of the project "field-notes", with folders
/// on the computers `folders` names.
fn plan(shared: bool, folders: &[&str]) -> Plan {
    let computers: Vec<_> = folders
        .iter()
        .map(|id| json!({"machine_id": id, "name": "Studio", "folders": 1}))
        .collect();
    let body = json!({"result": {
        "project": {"project_id": "notes", "name": "field-notes"},
        "shared": shared,
        "computers": computers,
        "effects": [{"code": "registration_removed"}, {"code": "folders_kept"}],
        "plan_digest": "a".repeat(64),
    }});
    preview(
        &Target::Project("notes".into()),
        Ok(serde_json::to_vec(&body).unwrap()),
    )
    .unwrap()
}

fn link() -> Link {
    Link {
        computer: A.into(),
        epoch: 7,
    }
}

fn member(id: &str, name: &str) -> Member {
    Member {
        id: id.into(),
        name: Some(name.into()),
    }
}

fn roster(members: &[(&str, &str)]) -> Roster {
    Roster {
        link: link(),
        members: members.iter().map(|(id, name)| member(id, name)).collect(),
    }
}

fn open(plan: Plan, roster: Roster) -> Editor {
    open_with(plan, roster, keys(&Arc::new(AtomicU64::new(0))))
}

/// Makes "key-1", "key-2", … from one counter, which every opening made
/// with keys from the same counter shares, as the app's key source is
/// shared by every opening.
fn keys(counter: &Arc<AtomicU64>) -> Box<dyn FnMut() -> String + Send> {
    let counter = counter.clone();
    Box::new(move || format!("key-{}", counter.fetch_add(1, Ordering::Relaxed) + 1))
}

fn open_with(plan: Plan, roster: Roster, keys: Box<dyn FnMut() -> String + Send>) -> Editor {
    Editor::open(Opening {
        id: OPENING,
        plan,
        link: link(),
        roster,
        keys,
    })
}

/// Studio serves the review; Workshop is a member with no folders.
fn pair() -> Editor {
    open(plan(true, &[A]), roster(&[(A, "Studio"), (B, "Workshop")]))
}

fn module(read: &Read) -> &'static str {
    read.request.op().far_module().unwrap()
}

/// Build the recorded review reply for this read's computer.
fn reply(read: &Read) -> Vec<u8> {
    let mut answer: Value = match module(read) {
        "magic-context" => {
            serde_json::from_str(fixture!("mc-project-removal-v2/review-sharing-on.json")).unwrap()
        }
        "prefrontal" => {
            serde_json::from_str::<Value>(fixture!("prefrontal-project-removal-v1.1/review.json"))
                .unwrap()["reply"]
                .take()
        }
        other => panic!("no initial review from {other}"),
    };
    answer["result"]["computer"] = json!(read.computer);
    serde_json::to_vec(&answer).unwrap()
}

fn answer_all(editor: &mut Editor, reads: Vec<Read>, now_ms: u64) {
    for read in reads {
        let bytes = reply(&read);
        assert_eq!(
            editor.answer(read.ticket, Ok(bytes), now_ms),
            Answered::Accepted
        );
    }
}

fn reviewed() -> Editor {
    let mut editor = pair();
    let reads = editor.reads();
    answer_all(&mut editor, reads, NOW);
    editor
}

fn stopped(editor: &Editor) -> Option<String> {
    match editor.draw(NOW).shown {
        Shown::Stopped { text, .. } => Some(text),
        _ => None,
    }
}

fn refused(error: Value) -> CallError {
    CallError::Module(serde_json::from_value(error).unwrap())
}

fn press(editor: &Editor, computer: &str, group: GroupId, checked: bool) -> Toggle {
    Toggle {
        opening: OPENING,
        revision: editor.revision(),
        control: Control::Group {
            computer: computer.into(),
            group,
        },
        checked,
    }
}

#[test]
fn every_member_is_read_by_both_services_even_one_without_folders() {
    let mut editor = pair();
    assert_eq!(editor.draw(NOW).shown, Shown::Reading);
    let reads = editor.reads();
    let mut asked: Vec<_> = reads
        .iter()
        .map(|read| (read.computer.as_str(), module(read)))
        .collect();
    asked.sort_unstable();
    assert_eq!(
        asked,
        [
            (A, "magic-context"),
            (A, "prefrontal"),
            (B, "magic-context"),
            (B, "prefrontal")
        ]
    );
    for read in &reads {
        assert_eq!(read.request.op().name(), "project.removal_review");
        assert_eq!(read.request.params(), &json!({"project_id": "notes"}));
    }
    assert!(editor.reads().is_empty(), "each read is handed out once");

    // Answers in the opposite order; each one leaves the others current.
    let mut reads = reads;
    reads.reverse();
    let last = reads.pop().unwrap();
    answer_all(&mut editor, reads, NOW);
    assert_eq!(editor.draw(NOW).shown, Shown::Reading);
    let bytes = reply(&last);
    assert_eq!(
        editor.answer(last.ticket, Ok(bytes), NOW),
        Answered::Accepted
    );
    let draw = editor.draw(NOW);
    assert_eq!(draw.title, "field-notes");
    let Shown::Review {
        registration,
        computers,
        ..
    } = draw.shown
    else {
        panic!("the review is complete");
    };
    assert_eq!(
        (registration, computers),
        (
            vec![
                "This removes the project from CortexKit on Studio and Workshop. Its folders and files stay on disk.".into(),
                "Future backups no longer include these folders as part of this project.".into(),
            ],
            vec![
                Computer {
                    id: A.into(),
                    name: "Studio".into(),
                    label: "Studio · This computer".into(),
                    this_computer: true
                },
                Computer {
                    id: B.into(),
                    name: "Workshop".into(),
                    label: "Workshop".into(),
                    this_computer: false
                },
            ],
        )
    );
    // Nothing is checked until the person checks it.
    for computer in [A, B] {
        for group in [
            GroupId::QuickSessions,
            GroupId::WorkerChats,
            GroupId::MemoriesShared,
            GroupId::MemoriesLocal,
            GroupId::Notes,
        ] {
            assert!(!editor.checked(computer, group));
        }
    }
}

#[test]
fn a_standalone_project_is_read_on_this_computer_alone() {
    let mut editor = open(plan(false, &[A]), roster(&[(A, "Studio")]));
    let reads = editor.reads();
    assert_eq!(reads.len(), 2);
    assert!(reads.iter().all(|read| read.computer == A));
    answer_all(&mut editor, reads, NOW);
    assert!(matches!(editor.draw(NOW).shown, Shown::Review { .. }));
}

#[test]
fn a_read_from_another_opening_answers_nothing_here() {
    let mut editor = pair();
    let mut other = pair();
    let reads = editor.reads();
    for read in other.reads() {
        let bytes = reply(&read);
        assert_eq!(editor.answer(read.ticket, Ok(bytes), NOW), Answered::Stale);
    }
    answer_all(&mut editor, reads, NOW);
    assert!(matches!(editor.draw(NOW).shown, Shown::Review { .. }));
    assert_eq!(other.draw(NOW).shown, Shown::Reading);
}

#[test]
fn a_refused_unreadable_or_unanswered_read_stops_after_the_other_replies() {
    type Answer = fn() -> Result<Vec<u8>, CallError>;
    let refusal: Answer = || {
        Err(refused(json!({
            "code": "operator_carrier_required",
            "message": "Only the Alfonso apps can review a project removal."
        })))
    };
    let cases: [(&str, Answer, &str); 4] = [
        (A, refusal, STUDIO_REFUSED),
        (B, || Ok(b"{}".to_vec()), WORKSHOP_REFUSED),
        (
            B,
            || Err(CallError::NotSent("lost".into())),
            WORKSHOP_UNANSWERED,
        ),
        (
            A,
            || Err(CallError::OutcomeUnknown("lost".into())),
            STUDIO_UNANSWERED,
        ),
    ];
    for (computer, result, text) in cases {
        let mut editor = pair();
        let mut reads = editor.reads();
        let at = reads.iter().position(|r| r.computer == computer).unwrap();
        let failing = reads.remove(at);
        // One valid answer first: it doesn't make the failure count less.
        let first = reads.remove(0);
        let bytes = reply(&first);
        editor.answer(first.ticket, Ok(bytes), NOW);
        let before = editor.revision();
        assert_eq!(
            editor.answer(failing.ticket, result(), NOW),
            Answered::Accepted
        );
        assert_eq!(
            editor.draw(NOW).shown,
            Shown::Reading,
            "the other reads still have time to answer"
        );
        assert_eq!(editor.revision(), before);
        answer_all(&mut editor, reads, NOW);
        assert_eq!(
            editor.draw(NOW).shown,
            Shown::Stopped {
                text: text.into(),
                offers_new_review: true,
                blocked_id: None,
            }
        );
        assert!(editor.revision() > before);
        assert!(editor.reads().is_empty());
    }
}

#[test]
fn initial_failures_are_grouped_by_computer_in_review_order() {
    let both_unanswered = "Studio and Workshop didn’t answer, so their records of this project can’t be reviewed. You can still take the project off your lists. Its records stay on every computer.";
    let both_refused = "The records on Studio and Workshop can’t be reviewed right now. You can still take the project off your lists. Its records stay on every computer.";
    for (a, b, expected) in [
        (true, true, both_unanswered),
        (false, false, both_refused),
        (false, true, WORKSHOP_UNANSWERED),
    ] {
        let mut editor = pair();
        // Workshop answers first, and both of each computer's services fail.
        for read in editor.reads().into_iter().rev() {
            let unanswered = if read.computer == A { a } else { b };
            let result = if unanswered {
                Err(CallError::NotSent("lost".into()))
            } else {
                Ok(b"{}".to_vec())
            };
            assert_eq!(editor.answer(read.ticket, result, NOW), Answered::Accepted);
        }
        assert_eq!(stopped(&editor).as_deref(), Some(expected));
        assert!(editor.reads().is_empty(), "no combined preview is sent");
    }
}

#[test]
fn membership_that_cant_be_verified_stops_before_any_read() {
    let shared = || plan(true, &[A]);
    let moved = |computer: &str, epoch| Roster {
        link: Link {
            computer: computer.into(),
            epoch,
        },
        ..roster(&[(A, "Studio"), (B, "Workshop")])
    };
    let upper = A.to_uppercase();
    let cases = [
        (shared(), roster(&[])),
        (shared(), roster(&[(&upper, "Studio")])),
        (
            shared(),
            roster(&[(A, "Studio"), ("not-a-machine", "Spare")]),
        ),
        (
            shared(),
            roster(&[(A, "Studio"), (B, "Workshop"), (B, "Workshop")]),
        ),
        // The serving computer must be a member.
        (shared(), roster(&[(B, "Workshop")])),
        // A project that isn't shared has this computer alone.
        (plan(false, &[A]), roster(&[(A, "Studio"), (B, "Workshop")])),
        // Every computer with folders is a member.
        (
            plan(true, &[A, C]),
            roster(&[(A, "Studio"), (B, "Workshop")]),
        ),
        // The membership was read over another connection.
        (shared(), moved(A, 6)),
        (shared(), moved(B, 7)),
    ];
    for (plan, roster) in cases {
        let mut editor = open(plan, roster);
        assert!(editor.reads().is_empty());
        assert_eq!(stopped(&editor).as_deref(), Some(ROSTER));
    }
}

#[test]
fn a_member_without_a_readable_name_stops_before_any_read() {
    for name in [
        None,
        Some("  "),
        Some("Work\u{202e}shop"),
        Some("Work\nshop"),
    ] {
        let mut members = roster(&[(A, "Studio"), (B, "Workshop")]);
        members.members[1].name = name.map(str::to_owned);
        let mut editor = open(plan(true, &[A]), members);
        assert!(editor.reads().is_empty());
        assert_eq!(stopped(&editor).as_deref(), Some(ROSTER));
    }
    let mut members = roster(&[(A, "Studio")]);
    members.members[0].name = None;
    assert_eq!(
        stopped(&open(plan(false, &[A]), members)).as_deref(),
        Some(ROSTER)
    );
}

#[test]
fn a_workspace_registration_is_not_a_project_review() {
    let body = json!({"result": {
        "workspace": {"workspace_id": "ck", "name": "Bakehouse"},
        "shared": false,
        "projects": [],
        "projects_total": 0,
        "computers": [],
        "effects": [{"code": "workspace_removed"}],
        "plan_digest": "b".repeat(64),
    }});
    let workspace = preview(
        &Target::Workspace("ck".into()),
        Ok(serde_json::to_vec(&body).unwrap()),
    )
    .unwrap();
    let mut editor = open(workspace, roster(&[(A, "Studio")]));
    assert!(editor.reads().is_empty());
    assert_eq!(stopped(&editor).as_deref(), Some(CHANGED));
}

#[test]
fn equal_names_are_told_apart_and_others_follow_this_computer_by_label() {
    let mut editor = open(
        plan(true, &[A, B]),
        roster(&[
            (C, " workshop"),
            (A, "Studio"),
            (B, "Workshop"),
            (E, "studio"),
            (D, "Attic"),
        ]),
    );
    let reads = editor.reads();
    assert_eq!(reads.len(), 10);
    answer_all(&mut editor, reads, NOW);
    let Shown::Review { computers, .. } = editor.draw(NOW).shown else {
        panic!("the review is complete");
    };
    let labels: Vec<_> = computers
        .iter()
        .map(|c| (c.id.as_str(), c.label.as_str(), c.this_computer))
        .collect();
    assert_eq!(
        labels,
        [
            (A, "Studio · aaaaaaaa · This computer", true),
            (D, "Attic", false),
            (E, "studio · eeeeeeee", false),
            (B, "Workshop · bbbbbbbb", false),
            (C, "workshop · cccccccc", false),
        ]
    );
}

#[test]
fn a_changed_link_or_membership_stops_the_review_and_outdates_its_reads() {
    let changes: [fn(&mut Editor); 4] = [
        |e| {
            e.link(Link {
                computer: A.into(),
                epoch: 8,
            })
        },
        |e| {
            e.link(Link {
                computer: B.into(),
                epoch: 7,
            })
        },
        |e| e.roster(roster(&[(A, "Studio"), (B, "Garage")])),
        |e| e.roster(roster(&[(A, "Studio")])),
    ];
    for change in changes {
        // While reading.
        let mut editor = pair();
        let reads = editor.reads();
        let before = editor.revision();
        change(&mut editor);
        assert!(editor.revision() > before);
        assert_eq!(stopped(&editor).as_deref(), Some(ROSTER));
        for read in reads {
            let bytes = reply(&read);
            assert_eq!(editor.answer(read.ticket, Ok(bytes), NOW), Answered::Stale);
        }
        assert!(editor.reads().is_empty());

        // And once the review is shown, when a press drawn before is spent.
        let mut editor = reviewed();
        let toggle = press(&editor, A, GroupId::Notes, true);
        change(&mut editor);
        assert_eq!(stopped(&editor).as_deref(), Some(ROSTER));
        assert_eq!(editor.toggle(toggle, NOW), Pressed::Refused(Refusal::Stale));
        assert!(!editor.checked(A, GroupId::Notes));
    }
}

#[test]
fn the_same_link_and_members_in_another_order_change_nothing() {
    let mut editor = reviewed();
    let before = editor.revision();
    editor.link(link());
    editor.roster(roster(&[(B, "Workshop"), (A, "Studio")]));
    assert_eq!(editor.revision(), before);
    assert!(matches!(editor.draw(NOW).shown, Shown::Review { .. }));
}

#[test]
fn a_registry_that_no_longer_describes_the_project_stops_the_review() {
    let listing = |name: &str| -> Listing {
        serde_json::from_value(json!({
            "workspaces": [],
            "projects": [{"projectId": "notes", "name": name}],
        }))
        .unwrap()
    };
    let mut editor = reviewed();
    let before = editor.revision();
    editor.registry(&listing("field-notes"));
    // A listing that wasn't read says nothing.
    editor.registry(&Listing::default());
    assert_eq!(editor.revision(), before);
    assert!(matches!(editor.draw(NOW).shown, Shown::Review { .. }));
    editor.registry(&listing("renamed"));
    assert!(editor.revision() > before);
    assert_eq!(stopped(&editor).as_deref(), Some(CHANGED));
    // A later stop doesn't replace the first.
    let stopped_at = editor.revision();
    editor.link(Link {
        computer: A.into(),
        epoch: 9,
    });
    assert_eq!(stopped(&editor).as_deref(), Some(CHANGED));
    assert_eq!(editor.revision(), stopped_at);
}

#[test]
fn an_expired_review_stops_and_takes_no_choice() {
    let mut editor = reviewed();
    let toggle = press(&editor, A, GroupId::Notes, true);
    let before = editor.revision();
    // The draw needs no event to show that the review expired.
    assert!(matches!(editor.draw(END - 1).shown, Shown::Review { .. }));
    assert_eq!(
        editor.draw(END).shown,
        Shown::Stopped {
            text: EXPIRED.into(),
            offers_new_review: false,
            blocked_id: None,
        }
    );
    assert_eq!(editor.revision(), before);
    assert_eq!(
        editor.toggle(toggle, END),
        Pressed::Refused(Refusal::NoReview)
    );
    assert!(editor.revision() > before);
    assert_eq!(stopped(&editor).as_deref(), Some(EXPIRED));
    assert!(!editor.checked(A, GroupId::Notes));

    // A review whose last answer arrives after it expired is never shown.
    let mut editor = pair();
    let reads = editor.reads();
    answer_all(&mut editor, reads, END);
    assert_eq!(stopped(&editor).as_deref(), Some(EXPIRED));

    let mut editor = reviewed();
    let before = editor.revision();
    editor.tick(END - 1);
    assert_eq!(editor.revision(), before);
    editor.tick(END);
    assert_eq!(stopped(&editor).as_deref(), Some(EXPIRED));
}

#[test]
fn a_choice_moves_the_revision_at_once_and_never_back() {
    let mut editor = reviewed();
    let first = editor.draw(NOW).revision;
    assert_eq!(editor.draw(NOW).revision, first, "drawing changes nothing");
    let check = press(&editor, A, GroupId::Notes, true);
    assert_eq!(editor.toggle(check, NOW), Pressed::Changed);
    assert!(editor.checked(A, GroupId::Notes));
    let second = editor.revision();
    assert!(second > first);

    // A press drawn before the change is spent, whatever it asks.
    for checked in [true, false] {
        let old = Toggle {
            revision: first,
            ..press(&editor, A, GroupId::Notes, checked)
        };
        assert_eq!(editor.toggle(old, NOW), Pressed::Refused(Refusal::Stale));
    }
    let uncheck = press(&editor, A, GroupId::Notes, false);
    assert_eq!(editor.toggle(uncheck, NOW), Pressed::Changed);
    let third = editor.revision();
    assert!(third > second);
    // Back where it began, but neither earlier revision counts again.
    for revision in [first, second] {
        let old = Toggle {
            revision,
            ..press(&editor, A, GroupId::Notes, true)
        };
        assert_eq!(editor.toggle(old, NOW), Pressed::Refused(Refusal::Stale));
    }
    assert!(!editor.checked(A, GroupId::Notes));

    // A press for the box as it already is changes nothing.
    let same = press(&editor, A, GroupId::Notes, false);
    assert_eq!(editor.toggle(same, NOW), Pressed::Unchanged);
    assert_eq!(editor.revision(), third);

    // Choices the review doesn't offer, and another opening's press.
    let shown_empty = press(&editor, A, GroupId::AnswersShared, true);
    assert_eq!(
        editor.toggle(shown_empty, NOW),
        Pressed::Refused(Refusal::NotOffered(Problem::NoItems))
    );
    let not_read = press(&editor, B, GroupId::Display, true);
    assert_eq!(
        editor.toggle(not_read, NOW),
        Pressed::Refused(Refusal::NotOffered(Problem::UnknownGroup))
    );
    let elsewhere = Toggle {
        opening: OPENING + 1,
        ..press(&editor, B, GroupId::Notes, true)
    };
    assert_eq!(
        editor.toggle(elsewhere, NOW),
        Pressed::Refused(Refusal::Stale)
    );
    assert_eq!(editor.revision(), third);
}

#[test]
fn no_choice_is_taken_before_the_review_is_complete() {
    let mut editor = pair();
    let _reads = editor.reads();
    let early = press(&editor, A, GroupId::Notes, true);
    assert_eq!(
        editor.toggle(early, NOW),
        Pressed::Refused(Refusal::NoReview)
    );
}

#[test]
fn a_covering_dialog_outdates_presses_and_hands_out_unanswered_reads_again() {
    let mut editor = pair();
    let mut reads = editor.reads();
    let answered = reads.pop().unwrap();
    let bytes = reply(&answered);
    let asked = (answered.computer.clone(), module(&answered));
    editor.answer(answered.ticket, Ok(bytes), NOW);
    let before = editor.revision();
    editor.cover();
    assert!(editor.revision() > before);
    // Every unanswered read is handed out again, and only those.
    let again = editor.reads();
    assert_eq!(again.len(), 3);
    assert!(
        again
            .iter()
            .all(|r| (r.computer.clone(), module(r)) != asked)
    );
    for read in reads {
        let bytes = reply(&read);
        assert_eq!(editor.answer(read.ticket, Ok(bytes), NOW), Answered::Stale);
    }
    answer_all(&mut editor, again, NOW);
    assert!(matches!(editor.draw(NOW).shown, Shown::Review { .. }));
    editor.uncover();

    let drawn = press(&editor, A, GroupId::Notes, true);
    let before = editor.revision();
    editor.cover();
    editor.cover();
    assert_eq!(editor.revision(), before + 1, "one dialog, one change");
    assert_eq!(editor.toggle(drawn, NOW), Pressed::Refused(Refusal::Stale));
    let under = press(&editor, A, GroupId::Notes, true);
    assert_eq!(
        editor.toggle(under, NOW),
        Pressed::Refused(Refusal::Covered)
    );
    editor.uncover();
    assert_eq!(editor.revision(), before + 1);
    let fresh = press(&editor, A, GroupId::Notes, true);
    assert_eq!(editor.toggle(fresh, NOW), Pressed::Changed);
}

#[test]
fn each_stop_has_its_own_words() {
    assert_eq!(Stop::Roster.text(), ROSTER);
    assert_eq!(Stop::Names.text(), ROSTER);
    assert_eq!(Stop::Expired.text(), EXPIRED);
    assert_eq!(Stop::Changed.text(), CHANGED);
    assert_eq!(Stop::Incomplete.text(), ROSTER);
    assert_eq!(
        Stop::Unanswered(vec!["Workshop".into()]).text(),
        WORKSHOP_UNANSWERED
    );
    assert_eq!(
        Stop::Blocked {
            name: Some("Mira".into()),
            id: Some("one".into())
        }
        .text(),
        "Mira still works on this project. Move or retire Mira before removing the project. Nothing was removed."
    );
    assert_eq!(
        Stop::Blocked {
            name: None,
            id: None
        }
        .text(),
        "A Fonso still works here. Move or retire it before removing this registration."
    );
}

mod choices;
mod follow;
mod press;
