//! Mermaid fences in the reader: drawn in Formatted, as in chat and in an
//! ask's explanation, with their code one press away and in Source.

use alfonso_core::panes::document as rules;
use rune::{ElementInfo, Runtime};

use super::{Reply, open, scenes};
use crate::screen_tests::{click, menus, rect_of, settle, window_at_scale};
use crate::state::App;

const PATH: &str = "/Work/garden/chat-bots.md";
const BEFORE: &str = "The words before the drawing.";
const CODE: &str = "flowchart LR
  A[Connect Telegram] --> B[Paste the bot token] --> C[Pick the Fonso] --> D[Tap: This is me] --> E[Chat]";

/// The document in the reader, which takes notes when a chat linked it.
fn reader(width: f32, noted: bool, scale: f32) -> Runtime<App> {
    let mut rt = window_at_scale((width, 850.), scale);
    rt.update(move |s, tx| {
        scenes::files(s, 1);
        let words = format!(
            "## What you see\n\n{BEFORE}\n\n```mermaid\n{CODE}\n```\n\nThe page has three parts.\n"
        );
        s.documents
            .samples
            .insert(PATH.into(), Reply::File(words.into_bytes().into()));
        open(s, scenes::file(PATH, None, noted), Some(tx));
    });
    settle(&mut rt, 5);
    assert_eq!(rect_of(&rt, "notes-margin").is_some(), noted);
    rt
}

fn drawing(rt: &Runtime<App>) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("diagram"))
}

fn shows_code(rt: &Runtime<App>) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|t| t.contains("flowchart LR"))
    })
}

#[test]
fn a_diagram_in_a_document_draws_within_its_text() {
    for noted in [true, false] {
        // The notes stand under the text in the first width and beside it
        // in the last.
        for width in [650., 980., 1400.] {
            let rt = reader(width, noted, 1.);
            let what = format!("noted {noted}, {width} wide");
            let drawing = drawing(&rt)
                .unwrap_or_else(|| panic!("no diagram, {what}"))
                .rect;
            assert!(!shows_code(&rt), "{what}");
            let scroll = rect_of(&rt, "noted-document").unwrap();
            let left = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.text.as_deref() == Some(BEFORE))
                .expect("the words before it")
                .rect[0];
            let right = scroll[0] + scroll[2] - (left - scroll[0]).min(36.);
            assert!(
                drawing[2] > 100.
                    && drawing[0] >= left - 0.5
                    && drawing[0] + drawing[2] <= right + 0.5,
                "{what}: {drawing:?} leaves the text from {left} to {right}"
            );
        }
    }
}

#[test]
fn a_documents_diagram_copies_its_code_and_source_shows_it() {
    let mut rt = reader(1400., true, 1.);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let drawn = drawing(&rt).unwrap().rect;
    menus::secondary(&mut rt, drawn);
    assert_eq!(menus::labels(&rt), ["Copy diagram code"]);
    menus::pick(&mut rt, "Copy diagram code");
    assert_eq!(clipboard.content().unwrap().text(), CODE);

    let source = rect_of(&rt, &format!("document-face-{}", rules::SOURCE)).unwrap();
    click(&mut rt, source);
    settle(&mut rt, 3);
    assert!(drawing(&rt).is_none() && shows_code(&rt));
}

#[test]
#[ignore = "draws a picture where READER_PICTURE names a file"]
fn picture_of_a_documents_diagram() {
    let file = std::env::var_os("READER_PICTURE").expect("READER_PICTURE");
    let mut rt = reader(1400., true, 2.);
    let pixels = crate::screen_tests::gpu::Pictures::sized(2800, 1700).capture(&mut rt);
    rune::render::write_png(std::path::Path::new(&file), 2800, 1700, &pixels).unwrap();
}
