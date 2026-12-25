//! Sample pictures of the reader sending review drafts: a review of plan.md
//! with the person's drafts on it while they write a reply, while their
//! drafts wait, after Prefrontal refused the round for one mark, and after
//! the round went. Drawn from the app's sample review, with the drafts held
//! for the picture only, never in the person's drafts file.

use alfonso_core::wire::notes::{Item, Last, Notes};
use alfonso_core::wire::reviews::{
    Kind, MarkState, Note, Passage, Reply, Round, Snapshot, Subject,
};
use rune::TextEdit;

use super::drafts::Field;
use crate::state::App;

const REVIEW: &str = "rv_documents_newer";
/// The reader's pane in the Artifacts place.
const READER: u64 = 2;
/// The copy of plan.md the review's rounds were made on.
const COPY: &str = "<snapshot-artifact-2>";
const REPLY: &str = "Then say why in the plan, in one line.";

/// 24 Oct 2026 at `hour`:`minute` UTC: the sample's day, whose clock reads
/// noon, so these times are today's and 18:20 the day before is yesterday's.
fn at(day: u32, hour: u32, minute: u32) -> i64 {
    chrono::NaiveDate::from_ymd_opt(2026, 10, day)
        .and_then(|date| date.and_hms_opt(hour, minute, 0))
        .map_or(0, |time| time.and_utc().timestamp_millis())
}

/// The sample review: three notes made over three rounds on one stored copy of
/// plan.md, sent to Alma, whose reply to the question came yesterday evening.
fn review(s: &mut App) -> Subject {
    crate::reader_scene(s, REVIEW);
    // The sample's day at noon, so the times below read as today and yesterday.
    s.model.now = at(24, 12, 0);
    let agent = s
        .model
        .agents
        .iter()
        .find(|agent| agent.name == "Alma")
        .or_else(|| s.model.agents.first())
        .map(|agent| agent.id.clone())
        .unwrap_or_default();
    let held = s
        .data
        .reviews
        .by_id
        .get_mut(REVIEW)
        .expect("the sample review");
    let detail = held.detail.as_mut().expect("the sample review's read");
    let subject = Subject::File {
        path: "plan.md".into(),
        sha256: "b".repeat(64),
        agent,
    };
    detail.subject = Some(subject.clone());
    detail.rounds = (1..=3).map(stored_round).collect();
    detail
        .notes
        .retain(|note| ["n1", "n2", "n3"].contains(&note.id.as_str()));
    for reply in detail
        .notes
        .iter_mut()
        .flat_map(|note| note.replies.iter_mut())
    {
        reply.at = at(23, 18, 20);
    }
    subject
}

fn stored_round(number: u64) -> Round {
    Round {
        number,
        version: Some("b".repeat(64)),
        snapshot: Snapshot::Stored {
            artifact: COPY.into(),
            size: 46,
        },
    }
}

/// Done on the first note, waiting.
fn marked(subject: &Subject) -> Notes {
    let mut notes = Notes::new(subject.clone());
    notes.mark(REVIEW, "n1", MarkState::Done, None);
    notes
}

/// Done on the first note, a reply in the question's thread written at
/// 01:40, and a new comment on a line of the plan, all waiting.
fn waiting(subject: &Subject) -> Notes {
    let mut notes = marked(subject);
    notes.reply(REVIEW, "n2", REPLY, at(24, 1, 40));
    let id = notes.add(Kind::Comment, Some(passage()));
    notes.edit(&id, Some("In summer, water before noon.".into()), None);
    notes
}

fn passage() -> Passage {
    Passage {
        exact: "Water twice a week.".into(),
        start_line: 3,
        end_line: 3,
        ..Passage::default()
    }
}

fn show(s: &mut App, notes: Option<Notes>, last: Option<Last>) {
    s.panes.reader.scene_drafts = notes.map(|notes| (notes, last));
}

/// The person writes a reply under the change while Done waits on the first
/// note: the bar names the one kind waiting.
pub(crate) fn writing(s: &mut App) {
    let subject = review(s);
    let on = super::on_review(
        s,
        s.data.reviews.by_id[REVIEW]
            .detail
            .as_ref()
            .expect("the sample review's read"),
    )
    .expect("the sample review names its file");
    show(s, Some(marked(&subject)), None);
    let mut text = TextEdit::new("Fixed in the next version?");
    let end = text.text.len();
    text.set_selection(end, end);
    let window = s.windows.first_id();
    s.windows.get_mut(window).panes.reader.fields.insert(
        READER,
        Field::Reply {
            on,
            note: "n3".into(),
            editing: None,
            was: String::new(),
            text,
            back: None,
        },
    );
}

/// A mark, a reply and a new note wait for one send.
pub(crate) fn drafts(s: &mut App) {
    let subject = review(s);
    show(s, Some(waiting(&subject)), None);
}

/// Prefrontal refused the round for the Done mark: nothing was saved, every
/// draft is kept, and the mark says why.
pub(crate) fn refused(s: &mut App) {
    let subject = review(s);
    let refusal = Last::RefusedItem(Item::Mark("n1".into()));
    let mut notes = waiting(&subject);
    notes.last = Some(refusal.clone());
    show(s, Some(notes), Some(refusal));
}

/// The round went at 01:42: the first note is done, the reply is in the
/// thread, and the new note is open in round 4.
pub(crate) fn sent(s: &mut App) {
    review(s);
    let held = s
        .data
        .reviews
        .by_id
        .get_mut(REVIEW)
        .expect("the sample review");
    let detail = held.detail.as_mut().expect("the sample review's read");
    detail.rounds.push(stored_round(4));
    for note in &mut detail.notes {
        match note.id.as_str() {
            "n1" => note.state = "done".into(),
            "n2" => note.replies.push(Reply {
                id: "r9".into(),
                agent: false,
                text: REPLY.into(),
                at: at(24, 1, 42),
            }),
            _ => {}
        }
    }
    detail.notes.push(Note {
        id: "n5".into(),
        kind: "comment".into(),
        round: 4,
        anchor: Some(alfonso_core::wire::reviews::Anchor {
            exact: Some(passage().exact),
            start_line: Some(3),
            end_line: Some(3),
        }),
        text: "In summer, water before noon.".into(),
        replacement: None,
        state: "open".into(),
        reason: None,
        replies: Vec::new(),
    });
    let last = Last::Sent {
        notes: 1,
        review: REVIEW.into(),
        replies: 1,
        marks: 1,
        at: Some(at(24, 1, 42)),
    };
    let subject = detail.subject.clone().expect("the review's file");
    let mut notes = Notes::new(subject);
    notes.last = Some(last.clone());
    show(s, Some(notes), Some(last));
}
