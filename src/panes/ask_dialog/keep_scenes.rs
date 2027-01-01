//! Keeping a question for later, in the ask dialog: the plain sample ask
//! with Park for later beside Dismiss, its note step with a note written,
//! where the note stands in the question box's place right above the foot,
//! the same step with one of an ask's files open, the note pinned under it,
//! the same question once kept, and the note step after Prefrontal refused
//! to keep it, in the words its sample refusal (`ask-keep-for-later-v1`)
//! reads as.

use alfonso_core::model::KeptForLater;
use alfonso_core::wire::ask_keep::{self, Keep};
use rune::TextEdit;

use super::Dialog;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("askdlg-keep-for-later", |s| show(s, Picture::Offered)),
    ("askdlg-keep-for-later-note", |s| show(s, Picture::Note)),
    ("askdlg-keep-for-later-held", |s| show(s, Picture::Held)),
    ("askdlg-keep-for-later-note-file", |s| {
        show(s, Picture::NoteOverFile)
    }),
    ("askdlg-kept-for-later", |s| show(s, Picture::Kept)),
    ("askdlg-keep-for-later-refused", |s| {
        show(s, Picture::Refused)
    }),
];

#[derive(Clone, Copy, PartialEq)]
enum Picture {
    Offered,
    Note,
    Held,
    NoteOverFile,
    Kept,
    Refused,
}

/// The note in the pictures.
const NOTE: &str = "Waits on the release notes";

fn show(s: &mut App, picture: Picture) {
    if !s.sample() {
        return;
    }
    if picture == Picture::NoteOverFile {
        crate::ask_scene(s, crate::AskScene::Files);
        super::set_reading(s, Some(0), None);
    } else {
        crate::ask_scene(s, crate::AskScene::Plain);
    }
    if picture == Picture::Kept
        && let Some(ask) = s.model.asks.last_mut()
    {
        ask.kept = Some(KeptForLater {
            note: Some(NOTE.into()),
            at: None,
        });
    }
    let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog else {
        return;
    };
    if matches!(
        picture,
        Picture::Note | Picture::Held | Picture::NoteOverFile | Picture::Refused
    ) {
        opened.keep.note = Some(TextEdit::new(NOTE));
    }
    if picture == Picture::Held {
        opened.keep.sending = true;
    }
    if picture == Picture::Refused {
        let exchange: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/ask-keep-for-later-v1/refused-not-user.json"
        ))
        .unwrap_or_default();
        let code = exchange["reply"]["code"].as_str().unwrap_or_default();
        opened
            .exchange
            .turned_away(ask_keep::refusal(&Keep::with_note(NOTE), code, None));
    }
}
