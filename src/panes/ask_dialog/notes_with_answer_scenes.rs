//! Pictures of a question whose document carries the person's unsent notes:
//! before the press, with an option readied (also beside a typed answer),
//! after a try that failed for now, once the person chose to answer without them, after the notes went
//! and the answer didn't or may have arrived, in a form, and with long names
//! and every kind of note. Then notes the Fonso left behind: on a copy it
//! replaced, with that copy opened from the row, on a document it took out,
//! and on both beside notes that go. Then notes the Fonso answered, on the copy
//! the question carries and on the one before. Nothing is sent: each picture
//! sets the question as such a press would leave it.

use alfonso_core::model::{Ask, AskKind, AskOption, AskReview, Attached, Attachment, FileVersion};
use alfonso_core::panes::ask_dialog::notes_with_answer::{self as rules, Standing};
use alfonso_core::wire::Op;
use alfonso_core::wire::asks::PhotoSend;
use alfonso_core::wire::notes::Notes;
use alfonso_core::wire::reviews::{Kind, MarkState, Subject};

use super::send::with_notes;
use super::{ANSWER, Armed, Dialog};
use crate::dialog::one_holder::By;
use crate::state::App;
use crate::{AskScene, ask_scene};

pub(crate) const SCENES: &[crate::Scene] = &[
    ("ask-notes-before", |s| show(s, Picture::Before)),
    ("ask-notes-readied", |s| show(s, Picture::Readied)),
    ("ask-notes-and-text-readied", |s| show(s, Picture::WithText)),
    ("ask-text-readied", |s| show(s, Picture::TextAlone)),
    ("ask-notes-failed", |s| show(s, Picture::Failed)),
    ("ask-notes-without", |s| show(s, Picture::Without)),
    ("ask-notes-refused", |s| show(s, Picture::Refused)),
    ("ask-notes-sent", |s| show(s, Picture::Sent)),
    ("ask-notes-answer-lost", |s| show(s, Picture::Lost)),
    ("ask-notes-form", |s| show(s, Picture::Form)),
    ("ask-notes-long", |s| show(s, Picture::Long)),
    ("ask-notes-replaced", |s| left(s, Left::Replaced)),
    ("ask-notes-replaced-open", |s| left(s, Left::Opened)),
    ("ask-notes-taken-out", |s| left(s, Left::TakenOut)),
    ("ask-notes-left-both", |s| left(s, Left::Both)),
    ("ask-review-answered", |s| {
        answered(s, "art_handout_2", true)
    }),
    ("ask-review-answered-earlier", |s| {
        answered(s, "art_handout_1", true);
    }),
    ("ask-review-answered-loose", |s| {
        loose_answered(s, Some("art_handout_1"), true, true);
    }),
    ("asks-review-answered", |s| {
        answered(s, "art_handout_1", false)
    }),
];

/// Where the notes are that the Fonso left behind.
#[derive(Clone, Copy, PartialEq)]
enum Left {
    Replaced,
    /// The same, with the copy that holds them opened from the row.
    Opened,
    TakenOut,
    /// Both, beside two that go with the answer.
    Both,
}

#[derive(Clone, Copy, PartialEq)]
enum Picture {
    Before,
    Readied,
    /// An option readied while the box for the person's own answer holds
    /// words: first with unsent notes on the document, then with no notes.
    WithText,
    TextAlone,
    Failed,
    Without,
    Refused,
    /// The notes went and the answer didn't.
    Sent,
    /// The notes went and no reply came for the answer.
    Lost,
    Form,
    Long,
}

/// The question's one document, as attached at `at`, with one version it
/// replaced.
fn handout(title: &str, at: i64) -> Attachment {
    Attachment {
        index: 0,
        title: title.into(),
        what: Attached::File {
            artifact: "art_handout_2".into(),
            mime: Some("text/markdown".into()),
            bytes: Some(637),
            source_path: None,
            attached_at_ms: Some(at),
            earlier: vec![FileVersion {
                artifact: "art_handout_1".into(),
                byte_count: 580,
                sha256: None,
                attached_at_ms: Some(at - 3_600_000),
            }],
        },
    }
}

fn option(label: &str, detail: &str) -> AskOption {
    AskOption {
        label: label.into(),
        detail: Some(detail.into()),
        id: None,
        rec: false,
        grant: false,
        danger: false,
    }
}

/// Notes saying `texts`, on the copy `artifact` of ask `ask`'s document.
fn notes(ask: &str, artifact: &str, texts: &[&str]) -> Notes {
    let mut notes = Notes::new(Subject::Artifact {
        artifact: artifact.into(),
        ask: ask.into(),
        sha256: "a".repeat(64),
    });
    for text in texts {
        let id = notes.add(Kind::Comment, None);
        notes.edit(&id, Some((*text).to_owned()), None);
    }
    notes
}

fn keep(s: &mut App, notes: Notes) {
    let key = alfonso_core::drafts::notes_key(&notes.subject, None);
    s.drafts.set_notes(&key, notes);
}

/// Has the sample's question ask about the handout, and opens it.
fn question(s: &mut App, title: &str) -> Option<Ask> {
    let now = s.model.now;
    let ask =
        s.model.asks.iter_mut().find(|ask| {
            ask.kind == AskKind::Ask && ask.form.is_none() && !ask.options.is_empty()
        })?;
    ask.q = "Can the handout go to the printer like this?".into();
    ask.context = Some(
        "The printer takes the file at five. Everything in it is as we agreed on Monday; the \
         ramp\u{2019}s length is new."
            .into(),
    );
    (ask.why, ask.scope) = (None, None);
    ask.options = vec![
        option("Approve", "It goes to the printer now."),
        option("Request changes", "I change it and ask again."),
    ];
    ask.thread.clear();
    ask.attachments = vec![handout(title, now - 12 * 60_000)];
    let ask = ask.clone();
    super::open(s, By::Itself(s.windows.first_id()), &ask.id);
    Some(ask)
}

const EARLIER_TEXT: &str = "# The harbour walk\n\nStart at the north pier. The \
    upper path has a rail on the sea side.\n\n## The ramp\n\nThe ramp down to the boats \
    is 18 metres long.\n\n## Opening hours\n\nThe gate is open from eight to six.\n";

/// The question while notes are on copies it no longer carries.
fn left(s: &mut App, left: Left) {
    if !s.sample() {
        return;
    }
    let Some(ask) = question(s, "handout.md") else {
        return;
    };
    let now = EARLIER_TEXT.replace("18 metres", "24 metres");
    crate::panes::document::scenes::stored_markdown(s, "art_handout_1", EARLIER_TEXT);
    crate::panes::document::scenes::stored_markdown(s, "art_handout_2", &now);
    if left != Left::TakenOut {
        let two = [
            "Say that the upper path has no steps.",
            "Is the ramp\u{2019}s length right?",
        ];
        keep(s, notes(&ask.id, "art_handout_1", &two));
    }
    if matches!(left, Left::TakenOut | Left::Both) {
        let map = ["Turn the map to the north.", "Mark the car park."];
        keep(s, notes(&ask.id, "art_map", &map));
    }
    if left == Left::Both {
        let two = ["Keep the photo of the pier.", "Print it on both sides."];
        keep(s, notes(&ask.id, "art_handout_2", &two));
    }
    if left == Left::Opened {
        super::change_reading(s, Some(0), Some("art_handout_1".into()), None, None);
    }
}

/// The question once its Fonso answered the notes that the person sent on the
/// version `on`: opened, or as its card in the lists says it.
pub(super) fn answered(s: &mut App, on: &str, opened: bool) {
    if !s.sample() {
        return;
    }
    let Some(ask) = question(s, "handout.md") else {
        return;
    };
    let now = EARLIER_TEXT.replace("18 metres", "24 metres");
    crate::panes::document::scenes::stored_markdown(s, "art_handout_1", EARLIER_TEXT);
    crate::panes::document::scenes::stored_markdown(s, "art_handout_2", &now);
    s.close_dialog(s.windows.first_id());
    let at = s.model.now - 4 * 60_000;
    let mut asks = s.model.asks.iter_mut();
    if let Some(ask) = asks.find(|held| held.id == ask.id) {
        ask.reviews = vec![AskReview {
            id: "rv_handout".into(),
            artifact: Some(on.into()),
            answered_at: Some(at),
        }];
    }
    if opened {
        super::open(s, By::Itself(s.windows.first_id()), &ask.id);
    } else {
        s.show_view_keyed("Needs you");
    }
}

pub(super) fn loose_answered(s: &mut App, on: Option<&str>, file: bool, opened: bool) {
    let earlier = "art_handout_1";
    answered(s, on.unwrap_or(earlier), false);
    let Some(ask) = s
        .model
        .asks
        .iter_mut()
        .find(|ask| ask.reviews.iter().any(|r| r.id == "rv_handout"))
    else {
        return;
    };
    if let Some(review) = ask.reviews.iter_mut().find(|r| r.id == "rv_handout") {
        review.artifact = on.map(str::to_owned);
    }
    if file {
        let current = &mut ask.attachments[0];
        current.title = "harbour-walk-for-print.md".into();
        if let Attached::File { earlier, .. } = &mut current.what {
            earlier.clear();
        }
    } else {
        ask.attachments.clear();
    }
    if opened {
        let id = ask.id.clone();
        super::open(s, By::Itself(s.windows.first_id()), &id);
    }
}

fn show(s: &mut App, picture: Picture) {
    if !s.sample() {
        return;
    }
    let ask = if picture == Picture::Form {
        ask_scene(s, AskScene::Form);
        let Some(Dialog::Ask(opened)) = &*s.windows.scene().dialog else {
            return;
        };
        let id = opened.id.clone();
        let now = s.model.now;
        let Some(ask) = s.model.asks.iter_mut().find(|ask| ask.id == id) else {
            return;
        };
        ask.attachments = vec![handout("handout.md", now - 12 * 60_000)];
        let ask = ask.clone();
        s.close_dialog(s.windows.first_id());
        super::open(s, By::Itself(s.windows.first_id()), &id);
        ask
    } else {
        let title = if picture == Picture::Long {
            "The handout for the harbour walk as the printer needs it, with the ramp and the \
             opening hours.md"
        } else {
            "handout.md"
        };
        let Some(ask) = question(s, title) else {
            return;
        };
        ask
    };
    let two = [
        "Say that the upper path has no steps.",
        "Is the rail on the right side?",
    ];
    if picture == Picture::Long {
        let mut all = notes(&ask.id, "art_handout_2", &["One.", "Two.", ""]);
        all.reply("rv_handout", "n1", "Yes, on the right.", s.model.now);
        all.mark("rv_handout", "n2", MarkState::Done, None);
        keep(s, all);
        keep(s, notes(&ask.id, "art_handout_1", &two));
    } else if !matches!(picture, Picture::Sent | Picture::Lost | Picture::TextAlone) {
        keep(s, notes(&ask.id, "art_handout_2", &two));
    }
    let standing = match picture {
        Picture::Before | Picture::Form | Picture::Long => return,
        Picture::Readied | Picture::WithText | Picture::TextAlone => {
            if picture != Picture::Readied {
                let words = "Yes, but only the page with the map.";
                super::replace_field(s, &ask.id, ANSWER, words);
            }
            if let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
                opened.armed = Some((Armed::Option(1), f64::INFINITY));
            }
            return;
        }
        Picture::Failed => Standing::NotYet,
        Picture::Without => Standing::Without,
        Picture::Refused => Standing::Refused(
            "A note is too long: Agent Coordination takes up to 8192 bytes.".into(),
        ),
        Picture::Sent => Standing::NotesSent,
        Picture::Lost => Standing::NotesWent,
    };
    debug_assert!(rules::keys(&ask).len() == 1);
    with_notes::stands(s, &ask.id, standing);
    if picture == Picture::Sent
        && let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog
    {
        opened.exchange.failure = Some(alfonso_core::wire::BUSY_WRITE.into());
    }
    if picture == Picture::Lost {
        let kept = &mut s.panes.ask_dialog.kept;
        let kept = kept.entry((ask.id.clone(), ANSWER.into())).or_default();
        let answer = serde_json::json!({"answer": "Yes, and print fifty of them."});
        kept.send = Some(PhotoSend::new(Op::CoreAskAnswer, answer, Vec::new()));
    }
}
