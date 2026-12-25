//! The person's drafts on a review as the reader shows them: a waiting
//! mark in place of the note's state, waiting replies at the end of the
//! thread, new notes after the review's own, and the bar that sends them.

use super::*;
use crate::panes::review_send::{FIX_ITEM, MARK_REFUSED, REPLY_REMOVED, Send, Tone};
use crate::wire::artifacts::{self, Review};
use crate::wire::notes::Last;
use crate::wire::reviews::tests::detail_of;
use crate::wire::reviews::{Kind as NoteKind, MarkState, NotSent, Subject};

const REVIEW: &str = "<review-id>";

/// The review of the samples before a send: two open notes, in two rounds.
fn held() -> Held {
    let sample: serde_json::Value =
        serde_json::from_str(fixture!("reviews-round-send-v1/notes-only.json")).unwrap();
    let mut held = Held::default();
    held.detail = Some(detail_of(&sample["reply"]["review"]));
    held
}

fn row() -> Row {
    Row {
        id: REVIEW.into(),
        title: "plan.md".into(),
        kind: Kind::Markdown,
        detail: String::new(),
        at: 0,
        artifact: None,
        review: Some(Review {
            id: REVIEW.into(),
            title: "plan.md".into(),
            subject: artifacts::Subject::File {
                path: "<project-root>/plan.md".into(),
            },
            ask: None,
            notes: 2,
            open_notes: 2,
            updated_at: 0,
            last_agent_reply_at: None,
            owner: None,
        }),
        owner: None,
    }
}

fn written() -> Notes {
    let mut notes = Notes::new(Subject::File {
        path: "<project-root>/plan.md".into(),
        sha256: "b".repeat(64),
        agent: "<head-agent-id>".into(),
    });
    assert!(notes.mark(REVIEW, "n1", MarkState::Done, None));
    let reply = "The first checklist item needs a link.";
    assert!(notes.reply(REVIEW, "n2", reply, 0).is_some());
    let id = notes.add(NoteKind::Comment, None);
    assert!(notes.edit(&id, Some("Add a heading.".into()), None));
    notes
}

fn view(notes: Option<&Notes>, sending: bool, last: Option<&Last>) -> ReviewView {
    let pending = Pending {
        notes,
        sending,
        last,
        addressee: "Alma",
    };
    let (versions, picks) = (VersionPick::default(), NotePick::default());
    review(
        &row(),
        Some(&held()),
        &versions,
        &picks,
        pending,
        0,
        Zone::Utc,
    )
    .unwrap()
}

#[test]
fn drafts_wait_where_the_person_put_them_and_the_bar_counts_them() {
    let notes = written();
    let view = view(Some(&notes), false, None);
    let marked = &view.notes[0];
    assert_eq!(
        marked.mark,
        Some(MarkLine {
            state: "Done",
            undo: true
        })
    );
    assert_eq!(marked.state, "Open", "the note still counts as open");
    assert!(marked.actions.is_empty(), "a marked note offers only Undo");
    let replied = &view.notes[1];
    let draft = replied.replies.last().unwrap();
    assert_eq!(
        (draft.who.as_str(), draft.text.as_str()),
        ("You", "The first checklist item needs a link.")
    );
    assert!(draft.draft.as_ref().is_some_and(|draft| draft.editable));
    let offered: Vec<&str> = replied.actions.iter().map(|action| action.id).collect();
    assert_eq!(offered, ["reply", "done", "wont-fix"]);
    assert_eq!(view.drafts.len(), 1);
    assert_eq!(view.drafts[0].place, "Comment \u{b7} Whole document");
    assert_eq!(view.drafts[0].text.as_deref(), Some("Add a heading."));
    assert_eq!(view.caption, "Notes \u{b7} 3 open of 3");
    assert_eq!(view.meta, "Review \u{b7} 3 open");
    assert_eq!(
        view.bar,
        Some(Bar {
            line: "1 note, 1 reply and 1 mark not sent".into(),
            tone: Tone::Plain,
            send: Some(Send {
                label: "Send to Alma".into(),
                enabled: true
            }),
        })
    );
}

#[test]
fn a_refused_round_says_why_under_the_item_and_in_the_bar() {
    let refuse = |part: &str, code: &str| {
        let mut notes = written();
        notes.round_to_send(Some(REVIEW), "send").unwrap();
        notes.sent(
            Err(NotSent::RefusedItem {
                part: part.into(),
                index: 0,
                code: code.into(),
                reason: "No.".into(),
            }),
            1,
        );
        notes
    };
    let notes = refuse("states", "invalid_state");
    let shown = view(Some(&notes), false, notes.last.as_ref());
    assert_eq!(shown.notes[0].refusal.as_deref(), Some(MARK_REFUSED));
    let bar = shown.bar.unwrap();
    assert_eq!((bar.line.as_str(), bar.tone), (FIX_ITEM, Tone::Refused));
    assert!(
        bar.send.is_some_and(|send| send.enabled),
        "every draft is kept"
    );

    let notes = refuse("replies", "note_not_found");
    let shown = view(Some(&notes), false, notes.last.as_ref());
    let reply = shown.notes[1].replies.last().unwrap();
    assert_eq!(reply.draft.as_ref().unwrap().refusal, Some(REPLY_REMOVED));
    assert_eq!(shown.notes[0].refusal, None);
}

#[test]
fn nothing_on_its_way_can_change_and_send_says_so() {
    let mut notes = written();
    notes.freeze_round(Some(REVIEW));
    let view = view(Some(&notes), true, None);
    assert!(!view.notes[0].mark.as_ref().unwrap().undo);
    let reply = view.notes[1].replies.last().unwrap();
    assert!(!reply.draft.as_ref().unwrap().editable);
    assert!(!view.drafts[0].editable);
    assert_eq!(
        view.bar.unwrap().send,
        Some(Send {
            label: "Sending\u{2026}".into(),
            enabled: false
        })
    );
}

#[test]
fn after_the_send_the_bar_says_to_whom_and_when() {
    let at = chrono::NaiveDate::from_ymd_opt(2026, 12, 6)
        .unwrap()
        .and_hms_opt(1, 42, 0)
        .unwrap()
        .and_utc()
        .timestamp_millis();
    let last = Last::Sent {
        notes: 1,
        review: REVIEW.into(),
        replies: 1,
        marks: 1,
        at: Some(at),
    };
    let view = view(None, false, Some(&last));
    assert_eq!(
        view.bar,
        Some(Bar {
            line: "Sent to Alma at 01:42.".into(),
            tone: Tone::Plain,
            send: None,
        })
    );
    assert!(view.notes.iter().all(|card| card.mark.is_none()));
}

#[test]
fn u_takes_back_a_waiting_mark_and_marks_hide_the_other_actions() {
    let held = held();
    let detail = held.detail.as_ref().unwrap();
    let (versions, picks) = (VersionPick::default(), NotePick::default());
    let ReaderKey::Act(note, NoteKey::Undo) = reader_key("u", detail, &versions, &picks) else {
        panic!("u acts on the picked note");
    };
    assert!(NoteKey::Undo.applies(&note, true));
    assert!(!NoteKey::Undo.applies(&note, false));
    assert!(!NoteKey::Done.applies(&note, true));
    assert!(!NoteKey::Reply.applies(&note, true));
    assert!(NoteKey::Done.applies(&note, false));
}
