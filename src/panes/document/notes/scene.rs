//! Made-up notes for the picture scenes. They are drawn straight from here:
//! nothing is written to the person's drafts and nothing is sent.

use alfonso_core::drafts::notes_key;
use alfonso_core::wire::reviews::NotSent;

use super::*;
use crate::panes::document::{self, Reply, scenes};

pub(crate) enum NoteScene {
    Rest,
    Selection,
    Cards,
    Narrow,
    Kept,
    Refused,
    Long,
}

pub(crate) fn note_scene(s: &mut App, scene: NoteScene) {
    let source = include_str!("example.md");
    let chapter = if matches!(scene, NoteScene::Long) {
        "InstrumentCalibrationReadingBeforeTheFirstRain".repeat(5)
    } else {
        "Path measurements".to_string()
    };
    let path = format!("/Work/survey/{chapter}.md");
    scenes::files(s, 1);
    if matches!(scene, NoteScene::Narrow) {
        s.documents.layout = s.documents.layout.with_width(640.);
    }
    document::open(s, scenes::file(&path, None, true), None);
    let Some(view) = active_mut(&mut s.windows.scene_mut().dialog) else {
        return;
    };
    view.show(
        Reply::File(source.as_bytes().to_vec().into()),
        (&s.data, &s.drafts),
        &s.model,
    );
    view.started = true;
    let Some(view) = &mut view.notes else { return };
    view.sample_scroll = matches!(scene, NoteScene::Narrow);
    let range = |exact: &str| {
        let start = source
            .find(exact)
            .expect("a sample passage in the document");
        start..start + exact.len()
    };
    match scene {
        NoteScene::Rest => {}
        NoteScene::Selection => view.sample_selection = Some(range("Second block.")),
        _ => {
            let mut notes = Notes::new(view.subject.clone());
            for (kind, exact, words, replacement) in [
                (
                    Kind::Comment,
                    "bold** tail",
                    "Keep this distinction near the beginning.",
                    None,
                ),
                (
                    Kind::Question,
                    "Mark the path",
                    "Which marker did the survey use?",
                    None,
                ),
                (
                    Kind::Change,
                    "reserve(\"east\");",
                    "The next reading uses the opposite bank.",
                    Some("reserve(\"west\");"),
                ),
            ] {
                let passage = rules::passage(source, Some(range(exact))).unwrap();
                let id = notes.add(kind, passage);
                notes.edit(&id, Some(words.into()), replacement.map(str::to_owned));
            }
            if matches!(
                scene,
                NoteScene::Kept | NoteScene::Refused | NoteScene::Long
            ) {
                notes.round_to_send(None, "survey-round").unwrap();
                let why = if matches!(scene, NoteScene::Long) {
                    view.addressee = "MeasurementAndCalibrationBeforeTheRain".repeat(5);
                    "CalibrationMeasurementsFromThePreviousSurveyAreUnavailable".repeat(5)
                } else {
                    "This document changed before the notes could be taken.".to_string()
                };
                notes.sent(
                    Err(if matches!(scene, NoteScene::Kept) {
                        NotSent::Unknown(why)
                    } else {
                        NotSent::Refused(why)
                    }),
                    0,
                );
            }
            assert_eq!(notes_key(&notes.subject, None), view.key);
            view.sample_notes = Some(notes);
        }
    }
}
