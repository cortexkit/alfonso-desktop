//! What the finished review offers: its sections, checkboxes, warnings and
//! footer, and the Chat Views reads that checking chats starts.

use super::*;

const NONE_SELECTED: &str = "Select chats to see their tool records and delivery records.";
const DAY: u64 = 86_400_000;
/// A Chat Views review digest, as its recordings spell one.
const RECORDS_DIGEST: &str = "f8d83359c204999b2f8f575d82273ee9b5fb1462d40e617662399a3631a93bb3";

/// The services' recorded reviews, changed by `tweak` before each answer.
/// `tweak` gets the computer, the service and the reply's `result`.
fn review_with(mut editor: Editor, tweak: impl Fn(&str, &str, &mut Value)) -> Editor {
    for read in editor.reads() {
        let mut body: Value = serde_json::from_slice(&reply(&read)).unwrap();
        tweak(&read.computer, module(&read), &mut body["result"]);
        let bytes = serde_json::to_vec(&body).unwrap();
        assert_eq!(
            editor.answer(read.ticket, Ok(bytes), NOW),
            Answered::Accepted
        );
    }
    assert!(matches!(editor.draw(NOW).shown, Shown::Review { .. }));
    editor
}

/// The group `id` of a service's reply.
fn group<'a>(result: &'a mut Value, id: &str) -> &'a mut Value {
    result["groups"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|g| g["group"] == id)
        .unwrap()
}

/// Magic Context's recorded review with sharing off.
fn sharing_off(computer: &str, result: &mut Value) {
    let mut off: Value =
        serde_json::from_str(fixture!("mc-project-removal-v2/review-sharing-off.json")).unwrap();
    off["result"]["computer"] = json!(computer);
    *result = off["result"].take();
}

/// Both computers share three saved answers, the same three.
fn three_answers(result: &mut Value) {
    let answers = group(result, "answers_shared");
    answers["counts"]["answers"] = json!(3);
    answers["shared_view"]["count"] = json!(3);
}

/// Chat Views' count of the chats a read asks about. This is a synthetic
/// reply in the shape of Chat Views' recorded preview reply
/// (`fixtures/phone-reader-project-removal-v1/01-preview.json`), for this
/// test's project.
fn counted(read: &Read, cards: u64, notices: u64, held: u64, records: u64) -> Vec<u8> {
    let any = |n: u64| u64::from(n != 0);
    serde_json::to_vec(&json!({"result": {
        "computer": read.computer,
        "projectId": "notes",
        "reviewDigest": RECORDS_DIGEST,
        "groups": [
            {"group": "display", "chats": any(cards + notices), "cards": cards,
             "outputs": 0, "outputBytes": 0, "notices": notices},
            {"group": "send_records", "chats": any(held + records), "held": held,
             "records": records},
        ],
    }}))
    .unwrap()
}

/// The Chat Views reads due now. The combined preview, which every change
/// with no count outstanding asks for, is handed out and left unanswered.
fn count_reads(editor: &mut Editor) -> Vec<Read> {
    editor
        .reads()
        .into_iter()
        .filter(|read| read.request.op().name() != "project.remove_preview")
        .collect()
}

fn sections(editor: &Editor) -> Vec<Section> {
    match editor.draw(NOW).shown {
        Shown::Review { sections, .. } => sections,
        other => panic!("expected the review, got {other:?}"),
    }
}

fn footer(editor: &Editor) -> Footer {
    match editor.draw(NOW).shown {
        Shown::Review { footer, .. } => footer,
        other => panic!("expected the review, got {other:?}"),
    }
}

fn section<'a>(sections: &'a [Section], heading: &str) -> &'a Section {
    sections.iter().find(|s| s.heading == heading).unwrap()
}

fn group_choice(label: &str, computer: &str, group: GroupId, checked: bool) -> Row {
    Row::Choice(Choice {
        label: label.into(),
        checked,
        control: Control::Group {
            computer: computer.into(),
            group,
        },
    })
}

fn warning(text: &str) -> Row {
    Row::Warning(text.into())
}

/// One computer's own rows from the recorded reviews, sharing on or off.
fn own(computer: &str, records: Records, checked: &[GroupId]) -> Vec<Row> {
    let row = |label: &str, group| group_choice(label, computer, group, checked.contains(&group));
    vec![
        row("1 quick session", GroupId::QuickSessions),
        warning("1 quick session is still in use and will stay."),
        row("1 worker chat", GroupId::WorkerChats),
        warning("2 worker chats are still in use and will stay."),
        Row::Records(records),
        row("7 memories", GroupId::MemoriesLocal),
        row("1 saved answer", GroupId::AnswersLocal),
        row("Summaries and search index of 2 chats", GroupId::Chats),
        row("2 notes", GroupId::Notes),
        row("Nightly-task records and commit index", GroupId::Records),
    ]
}

fn toggle(editor: &mut Editor, control: Control, checked: bool) -> Pressed {
    let press = Toggle {
        opening: OPENING,
        revision: editor.revision(),
        control,
        checked,
    };
    editor.toggle(press, NOW)
}

fn check(editor: &mut Editor, computer: &str, group: GroupId, checked: bool) {
    let press = press(editor, computer, group, checked);
    assert_eq!(editor.toggle(press, NOW), Pressed::Changed);
}

/// The record choices drawn under `heading`'s chats.
fn records_of(editor: &Editor, heading: &str) -> Records {
    let sections = sections(editor);
    section(&sections, heading)
        .rows
        .iter()
        .find_map(|row| match row {
            Row::Records(records) => Some(records.clone()),
            _ => None,
        })
        .unwrap()
}

/// The owner entries of the preview the selection would ask for now, as
/// (computer, service, scope, selected, shared_with).
fn owners(editor: &Editor) -> Vec<(String, String, String, Value, Value)> {
    let Phase::Review { choices, .. } = &editor.phase else {
        panic!("expected the review");
    };
    let request = choices.selection().preview(NOW).unwrap();
    request.params()["owners"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| {
            let text = |key: &str| o[key].as_str().unwrap().to_owned();
            (
                text("computer"),
                text("module"),
                text("scope"),
                o["selected"].clone(),
                o.get("shared_with").cloned().unwrap_or(Value::Null),
            )
        })
        .collect()
}

#[test]
fn shared_records_come_first_then_this_computer_then_the_others() {
    let editor = reviewed();
    // Both computers share, so the shared section names no computer. Its
    // saved answers are none, so only the memory has a checkbox.
    assert_eq!(
        sections(&editor),
        [
            Section {
                heading: "On both computers".into(),
                rows: vec![group_choice("1 memory", A, GroupId::MemoriesShared, false)],
            },
            Section {
                heading: "Studio · This computer".into(),
                rows: own(A, Records::Hint(NONE_SELECTED), &[]),
            },
            // Workshop has no folders, and its records are offered all the same.
            Section {
                heading: "Workshop".into(),
                rows: own(B, Records::Hint(NONE_SELECTED), &[]),
            },
        ]
    );
    assert_eq!(
        footer(&editor),
        Footer {
            selected: 0,
            text: "No data selected for deletion".into(),
            button: "Remove project",
            enabled: false,
        }
    );
}

#[test]
fn a_computer_with_sharing_off_keeps_its_own_choices_and_gets_no_shared_deletion() {
    let mut editor = review_with(pair(), |computer, module, result| {
        if computer == B && module == "magic-context" {
            sharing_off(B, result);
        }
    });
    let shown = sections(&editor);
    assert_eq!(
        shown[0],
        Section {
            heading: "Shared records · Studio · This computer".into(),
            rows: vec![group_choice("1 memory", A, GroupId::MemoriesShared, false)],
        }
    );
    // Workshop is still read and still offers its own records. Its memory
    // that hasn't synced is a warning, not part of the count.
    let mut workshop = own(B, Records::Hint(NONE_SELECTED), &[]);
    workshop.insert(6, warning("1 memory hasn’t synced yet and will stay."));
    assert_eq!(shown[2].heading, "Workshop");
    assert_eq!(shown[2].rows, workshop);

    check(&mut editor, A, GroupId::MemoriesShared, true);
    check(&mut editor, B, GroupId::Notes, true);
    let s = |v: &str| v.to_owned();
    assert_eq!(
        owners(&editor),
        [
            (
                s(A),
                s("magic-context"),
                s("all_computers"),
                json!(["memories_shared"]),
                json!([A])
            ),
            (
                s(A),
                s("magic-context"),
                s("this_computer"),
                json!([]),
                Value::Null
            ),
            (
                s(A),
                s("prefrontal"),
                s("this_computer"),
                json!([]),
                Value::Null
            ),
            (
                s(B),
                s("magic-context"),
                s("this_computer"),
                json!(["notes"]),
                Value::Null
            ),
            (
                s(B),
                s("prefrontal"),
                s("this_computer"),
                json!([]),
                Value::Null
            ),
        ]
    );
    assert_eq!(footer(&editor).text, "2 groups selected for deletion");
}

#[test]
fn when_only_another_computer_shares_it_holds_the_shared_choice() {
    let editor = review_with(pair(), |computer, module, result| {
        if computer == A && module == "magic-context" {
            sharing_off(A, result);
        }
    });
    let shown = sections(&editor);
    assert_eq!(
        shown[0],
        Section {
            heading: "Shared records · Workshop".into(),
            rows: vec![group_choice("1 memory", B, GroupId::MemoriesShared, false)],
        }
    );
    assert_eq!(shown[1].heading, "Studio · This computer");
    assert!(!shown[1].rows.iter().any(|row| matches!(
        row,
        Row::Choice(Choice {
            control: Control::Group {
                group: GroupId::MemoriesShared,
                ..
            },
            ..
        })
    )));
}

#[test]
fn shared_memories_and_answers_share_one_checkbox_that_counts_as_two() {
    let mut editor = review_with(pair(), |_, module, result| {
        if module == "magic-context" {
            three_answers(result);
        }
    });
    let combined = |checked| Section {
        heading: "On both computers".into(),
        rows: vec![Row::Choice(Choice {
            label: "1 memory and 3 saved answers".into(),
            checked,
            control: Control::Shared,
        })],
    };
    assert_eq!(sections(&editor)[0], combined(false));
    // Neither half is offered on its own.
    for half in [GroupId::MemoriesShared, GroupId::AnswersShared] {
        let alone = press(&editor, A, half, true);
        assert_eq!(
            editor.toggle(alone, NOW),
            Pressed::Refused(Refusal::NotOffered(Problem::UnknownGroup))
        );
    }
    assert_eq!(toggle(&mut editor, Control::Shared, true), Pressed::Changed);
    assert_eq!(sections(&editor)[0], combined(true));
    assert!(editor.checked(A, GroupId::MemoriesShared));
    assert!(editor.checked(A, GroupId::AnswersShared));
    assert_eq!(
        footer(&editor),
        Footer {
            selected: 2,
            text: "2 groups selected for deletion".into(),
            button: "Remove and delete selected",
            enabled: false,
        }
    );
    assert_eq!(
        toggle(&mut editor, Control::Shared, true),
        Pressed::Unchanged
    );
    check(&mut editor, B, GroupId::Notes, true);
    assert_eq!(footer(&editor).text, "3 groups selected for deletion");
    assert_eq!(
        toggle(&mut editor, Control::Shared, false),
        Pressed::Changed
    );
    assert!(!editor.checked(A, GroupId::AnswersShared));
    assert_eq!(
        footer(&editor),
        Footer {
            selected: 1,
            text: "1 group selected for deletion".into(),
            button: "Remove and delete selected",
            enabled: false,
        }
    );
}

/// A project whose nightly tasks never ran has only their schedules among its
/// records, and those have no count. Without a checkbox they would stay behind.
#[test]
fn a_local_group_without_any_count_can_be_chosen_by_the_services_label() {
    let mut editor = review_with(pair(), |_, module, result| {
        if module == "magic-context" {
            group(result, "records")["counts"]["task_runs"] = json!(0);
            group(result, "notes")["counts"]["notes"] = json!(0);
        }
    });
    for (label, id) in [
        ("Nightly-task records and commit index", GroupId::Records),
        ("2 project notes", GroupId::Notes),
    ] {
        let row = group_choice(label, A, id, false);
        assert!(
            sections(&editor).iter().any(|s| s.rows.contains(&row)),
            "{label}"
        );
        let pressed = press(&editor, A, id, true);
        assert_eq!(editor.toggle(pressed, NOW), Pressed::Changed, "{label}");
    }
}

#[test]
fn a_shared_group_the_computers_report_differently_has_no_checkbox() {
    for (divergent, kind, other, label) in [
        (
            "memories_shared",
            "memories",
            GroupId::AnswersShared,
            "3 saved answers",
        ),
        (
            "answers_shared",
            "saved answers",
            GroupId::MemoriesShared,
            "1 memory",
        ),
    ] {
        let mut editor = review_with(pair(), |computer, module, result| {
            if module == "magic-context" {
                three_answers(result);
                if computer == B {
                    group(result, divergent)["shared_view"]["ids_digest"] = json!("0".repeat(64));
                }
            }
        });
        let text =
            format!("The computers report different {kind}. These records can’t be selected.");
        // The half that agrees keeps a checkbox of its own, in its place.
        let mut rows = vec![Row::Divergent(text), group_choice(label, A, other, false)];
        if other == GroupId::MemoriesShared {
            rows.reverse();
        }
        assert_eq!(
            sections(&editor)[0],
            Section {
                heading: "On both computers".into(),
                rows,
            }
        );
        assert_eq!(
            toggle(&mut editor, Control::Shared, true),
            Pressed::Refused(Refusal::NotOffered(Problem::DifferentSharedItems))
        );
        let id = if divergent == "memories_shared" {
            GroupId::MemoriesShared
        } else {
            GroupId::AnswersShared
        };
        let pressed = press(&editor, A, id, true);
        assert_eq!(
            editor.toggle(pressed, NOW),
            Pressed::Refused(Refusal::NotOffered(Problem::DifferentSharedItems))
        );
        // Nothing else stops: the other half and local records are chosen.
        check(&mut editor, A, other, true);
        check(&mut editor, B, GroupId::Notes, true);
        assert_eq!(footer(&editor).selected, 2);
    }
}

#[test]
fn records_not_yet_synced_are_warnings_outside_the_counts() {
    let editor = review_with(pair(), |computer, module, result| {
        if module == "magic-context" {
            three_answers(result);
            if computer == A {
                group(result, "memories_shared")["counts"]["not_synced"] = json!(2);
            } else {
                group(result, "answers_shared")["counts"]["not_synced"] = json!(1);
            }
        }
    });
    assert_eq!(
        sections(&editor)[0],
        Section {
            heading: "On both computers".into(),
            rows: vec![
                Row::Choice(Choice {
                    label: "1 memory and 3 saved answers".into(),
                    checked: false,
                    control: Control::Shared,
                }),
                warning("2 memories on Studio · This computer haven’t synced yet and will stay."),
                warning("1 saved answer on Workshop hasn’t synced yet and will stay."),
            ],
        }
    );
}

#[test]
fn shared_records_name_the_scope_when_every_computer_shares() {
    for (members, heading) in [
        (&[(A, "Studio")][..], "Shared records"),
        (
            &[(A, "Studio"), (B, "Workshop"), (C, "Attic")][..],
            "On all of them",
        ),
    ] {
        let editor = review_with(open(plan(true, &[A]), roster(members)), |_, _, _| {});
        assert_eq!(sections(&editor)[0].heading, heading);
    }
}

#[test]
fn computers_with_the_same_name_keep_apart() {
    let roster = roster(&[(A, "Studio"), (B, "Studio"), (C, "Studio")]);
    let mut editor = review_with(
        open(plan(true, &[A]), roster),
        |computer, module, result| {
            if computer == C && module == "magic-context" {
                sharing_off(C, result);
            }
        },
    );
    let headings: Vec<_> = sections(&editor).into_iter().map(|s| s.heading).collect();
    assert_eq!(
        headings,
        [
            "Shared records · Studio · aaaaaaaa · This computer, Studio · bbbbbbbb",
            "Studio · aaaaaaaa · This computer",
            "Studio · bbbbbbbb",
            "Studio · cccccccc",
        ]
    );
    check(&mut editor, B, GroupId::Notes, true);
    assert!(editor.checked(B, GroupId::Notes));
    assert!(!editor.checked(A, GroupId::Notes));
    assert!(!editor.checked(C, GroupId::Notes));
}

#[test]
fn checking_summaries_alone_reads_no_records() {
    let mut editor = reviewed();
    check(&mut editor, A, GroupId::Chats, true);
    assert!(count_reads(&mut editor).is_empty());
    assert_eq!(
        records_of(&editor, "Studio · This computer"),
        Records::Hint(NONE_SELECTED)
    );
    assert_eq!(
        footer(&editor),
        Footer {
            selected: 1,
            text: "1 group selected for deletion".into(),
            button: "Remove and delete selected",
            enabled: false,
        }
    );
}

#[test]
fn checked_chats_are_counted_in_one_read_on_their_own_computer() {
    let mut editor = reviewed();
    check(&mut editor, A, GroupId::QuickSessions, true);
    assert_eq!(
        records_of(&editor, "Studio · This computer"),
        Records::Checking("Checking records for the selected chats…")
    );
    assert_eq!(
        records_of(&editor, "Workshop"),
        Records::Hint(NONE_SELECTED)
    );
    // A second change before the read is handed out leaves one read, for
    // every chat checked now.
    check(&mut editor, A, GroupId::WorkerChats, true);
    let mut reads = editor.reads();
    assert_eq!(reads.len(), 1);
    let read = reads.pop().unwrap();
    assert_eq!(read.computer, A);
    assert_eq!(read.request.op().name(), "chats.removal_preview");
    assert_eq!(
        read.request.params(),
        &json!({"projectId": "notes", "chats": [
            {"runner": "broca", "harness": "broca", "sessionId": "quick-idle"},
            {"runner": "broca", "harness": "broca", "sessionId": "alfonso:bg_review_done"},
        ]})
    );
    assert!(count_reads(&mut editor).is_empty());

    let before = editor.revision();
    let bytes = counted(&read, 4, 2, 2, 3);
    assert_eq!(
        editor.answer(read.ticket, Ok(bytes), NOW),
        Answered::Accepted
    );
    assert!(editor.revision() > before, "a count moves the revision");
    let Records::Counted {
        heading,
        choices,
        notice,
    } = records_of(&editor, "Studio · This computer")
    else {
        panic!("the chats are counted");
    };
    assert_eq!(heading, "For the 2 selected chats");
    // Tool records and delivery records are two choices; the messages still
    // waiting are a sentence.
    let labels: Vec<_> = choices
        .iter()
        .map(|c| (c.label.as_str(), c.checked))
        .collect();
    assert_eq!(
        labels,
        [
            ("4 tool cards and 2 notices", false),
            ("3 delivery records", false)
        ]
    );
    assert_eq!(
        notice.as_deref(),
        Some("2 messages are still waiting to send. Removing the project doesn’t cancel delivery.")
    );
    let delivery = choices[1].control.clone();
    assert_eq!(toggle(&mut editor, delivery, true), Pressed::Changed);
    assert!(editor.checked(A, GroupId::SendRecords));
    assert!(!editor.checked(A, GroupId::Display));
    assert_eq!(footer(&editor).text, "3 groups selected for deletion");

    // Chats checked on Workshop are counted apart, and leave Studio's
    // counts and choices as they were.
    check(&mut editor, B, GroupId::WorkerChats, true);
    let reads = editor.reads();
    assert_eq!(reads.len(), 1);
    assert_eq!(reads[0].computer, B);
    assert!(editor.checked(A, GroupId::SendRecords));
    assert!(matches!(
        records_of(&editor, "Studio · This computer"),
        Records::Counted { .. }
    ));
    assert_eq!(
        records_of(&editor, "Workshop"),
        Records::Checking(CHECKING_RECORDS)
    );
}

#[test]
fn a_count_still_comes_in_after_a_change_on_another_computer() {
    let mut editor = reviewed();
    check(&mut editor, A, GroupId::QuickSessions, true);
    let read = editor.reads().pop().unwrap();
    check(&mut editor, B, GroupId::Notes, true);
    let bytes = counted(&read, 1, 0, 0, 0);
    assert_eq!(
        editor.answer(read.ticket, Ok(bytes), NOW),
        Answered::Accepted
    );
    assert!(matches!(
        records_of(&editor, "Studio · This computer"),
        Records::Counted { .. }
    ));
    assert!(editor.checked(B, GroupId::Notes));
}

#[test]
fn a_checked_chat_without_any_records_shows_no_heading_for_them() {
    let mut editor = reviewed();
    check(&mut editor, A, GroupId::QuickSessions, true);
    let read = editor.reads().pop().unwrap();
    let bytes = counted(&read, 0, 0, 0, 0);
    assert_eq!(
        editor.answer(read.ticket, Ok(bytes), NOW),
        Answered::Accepted
    );
    let sections = sections(&editor);
    let rows = &section(&sections, "Studio · This computer").rows;
    assert!(!rows.iter().any(|row| matches!(row, Row::Records(_))));
}

#[test]
fn reversing_a_chat_choice_never_restores_its_counts_or_record_choices() {
    let mut editor = reviewed();
    check(&mut editor, A, GroupId::QuickSessions, true);
    let read = editor.reads().pop().unwrap();
    let bytes = counted(&read, 1, 0, 0, 2);
    editor.answer(read.ticket, Ok(bytes), NOW);
    let Records::Counted { choices, .. } = records_of(&editor, "Studio · This computer") else {
        panic!("the chats are counted");
    };
    let display = choices[0].control.clone();
    assert_eq!(toggle(&mut editor, display.clone(), true), Pressed::Changed);
    let drawn = Toggle {
        opening: OPENING,
        revision: editor.revision(),
        control: display.clone(),
        checked: false,
    };

    // Unchecking the chats drops their counts and both record choices, and
    // nothing is left to read.
    check(&mut editor, A, GroupId::QuickSessions, false);
    assert!(!editor.checked(A, GroupId::Display));
    assert_eq!(
        records_of(&editor, "Studio · This computer"),
        Records::Hint(NONE_SELECTED)
    );
    assert!(count_reads(&mut editor).is_empty());
    assert_eq!(footer(&editor).selected, 0);

    // Checking them again asks again; the earlier counts and choices stay
    // gone, and a press drawn from them changes nothing.
    check(&mut editor, A, GroupId::QuickSessions, true);
    assert_eq!(editor.toggle(drawn, NOW), Pressed::Refused(Refusal::Stale));
    assert_eq!(
        toggle(&mut editor, display.clone(), true),
        Pressed::Refused(Refusal::NotOffered(Problem::DifferentOpening))
    );
    let first = editor.reads().pop().unwrap();
    // Checked and unchecked again before that read is answered: its answer,
    // for the very same chats, no longer counts.
    check(&mut editor, A, GroupId::QuickSessions, false);
    check(&mut editor, A, GroupId::QuickSessions, true);
    let second = editor.reads().pop().unwrap();
    let before = editor.revision();
    let bytes = counted(&first, 1, 0, 0, 2);
    assert_eq!(editor.answer(first.ticket, Ok(bytes), NOW), Answered::Stale);
    assert_eq!(editor.revision(), before);
    assert_eq!(
        records_of(&editor, "Studio · This computer"),
        Records::Checking(CHECKING_RECORDS)
    );
    let bytes = counted(&second, 1, 0, 0, 2);
    assert_eq!(
        editor.answer(second.ticket, Ok(bytes), NOW),
        Answered::Accepted
    );
    let Records::Counted { choices, .. } = records_of(&editor, "Studio · This computer") else {
        panic!("the chats are counted");
    };
    assert!(choices.iter().all(|c| !c.checked));
    assert_ne!(choices[0].control, display);
}

#[test]
fn provider_unavailable_retries_the_same_record_count_with_its_ticks_held() {
    let mut editor = select_chats_before_retry(A);
    let read = editor.reads().pop().unwrap();
    let refused_at = RETRY_START + 15_000;
    let refusal =
        || refused(json!({"code": "provider_unavailable", "message": "ask again shortly"}));
    assert_eq!(
        editor.answer(read.ticket, Err(refusal()), refused_at),
        Answered::Accepted
    );
    assert!(editor.checked(A, GroupId::QuickSessions));
    assert_eq!(
        records_of(&editor, "Studio · This computer"),
        Records::Checking(CHECKING_RECORDS)
    );
    assert!(!footer(&editor).enabled);
    assert_eq!(editor.next_read_ms(), Some(refused_at + 2_000));
    editor.tick(refused_at + 1_999);
    assert!(editor.reads().is_empty());

    editor.tick(refused_at + 2_000);
    let again = editor.reads().pop().unwrap();
    assert_eq!(again.request.params(), read.request.params());
    assert_eq!(again.request.op(), read.request.op());
    assert_eq!(again.computer, A);
    let bytes = counted(&again, 1, 0, 0, 0);
    assert_eq!(
        editor.answer(again.ticket, Ok(bytes), refused_at + 2_001),
        Answered::Accepted
    );
    assert!(matches!(
        records_of(&editor, "Studio · This computer"),
        Records::Counted { .. }
    ));
    assert!(editor.checked(A, GroupId::QuickSessions));
}

#[test]
fn the_record_retry_budget_includes_the_first_read_and_an_unanswered_retry() {
    let mut editor = select_chats_before_retry(B);
    let first = editor.reads().pop().unwrap();
    let first_answer = RETRY_START + 15_000;
    let error = refused(json!({"code": "provider_unavailable", "message": "ask again shortly"}));
    editor.answer(first.ticket, Err(error), first_answer);
    editor.tick(first_answer + 2_000);
    let again = editor.reads().pop().unwrap();
    let deadline = RETRY_START + 120_000;
    assert_eq!(editor.next_read_ms(), Some(deadline));
    editor.tick(deadline);
    assert_eq!(stopped(&editor).as_deref(), Some(WORKSHOP_REFUSED));
    let bytes = counted(&again, 1, 0, 0, 0);
    assert_eq!(
        editor.answer(again.ticket, Ok(bytes), deadline + 1),
        Answered::Stale
    );
    assert!(editor.reads().is_empty());
    assert_eq!(editor.next_read_ms(), None);
}

fn select_chats_before_retry(computer: &str) -> Editor {
    let mut editor = pair();
    let reads = editor.reads();
    answer_all(&mut editor, reads, RETRY_START);
    let select = press(&editor, computer, GroupId::QuickSessions, true);
    assert_eq!(editor.toggle(select, RETRY_START), Pressed::Changed);
    editor
}

#[test]
fn a_count_that_fails_stops_the_whole_review() {
    type Answer = fn(&Read) -> Result<Vec<u8>, CallError>;
    let cases: [(Answer, &str); 3] = [
        (
            |_| {
                Err(refused(json!({
                    "code": "unknown_op",
                    "message": "chats.removal_preview is not available."
                })))
            },
            WORKSHOP_REFUSED,
        ),
        (
            |read| {
                let mut bytes: Value = serde_json::from_slice(&counted(read, 1, 0, 0, 0)).unwrap();
                bytes["result"]["computer"] = json!(A);
                Ok(serde_json::to_vec(&bytes).unwrap())
            },
            WORKSHOP_REFUSED,
        ),
        (
            |_| Err(CallError::NotSent("lost".into())),
            WORKSHOP_UNANSWERED,
        ),
    ];
    for (result, text) in cases {
        let mut editor = reviewed();
        check(&mut editor, B, GroupId::QuickSessions, true);
        let read = editor.reads().pop().unwrap();
        let answer = result(&read);
        assert_eq!(editor.answer(read.ticket, answer, NOW), Answered::Accepted);
        assert_eq!(stopped(&editor).as_deref(), Some(text));
    }
}

#[test]
fn counts_expire_seven_days_after_they_were_asked_for() {
    let asked = END - 10 * DAY;
    let mut editor = pair();
    let reads = editor.reads();
    answer_all(&mut editor, reads, asked);
    let press = press(&editor, A, GroupId::QuickSessions, true);
    assert_eq!(editor.toggle(press, asked), Pressed::Changed);
    let read = editor.reads().pop().unwrap();
    let bytes = counted(&read, 1, 0, 0, 0);
    editor.answer(read.ticket, Ok(bytes), asked);
    assert!(matches!(
        editor.draw(asked + 7 * DAY - 1).shown,
        Shown::Review { .. }
    ));
    assert_eq!(
        editor.draw(asked + 7 * DAY).shown,
        Shown::Stopped {
            text: EXPIRED.into(),
            offers_new_review: false,
            blocked_id: None,
        }
    );
}
