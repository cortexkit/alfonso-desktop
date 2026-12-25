//! An ask's attached PDF in the document reader beside it, in each state the
//! preview can show, at the split an ask opens with and at a wider one a
//! person may set. The scripted renderer draws the pages
//! (`crate::panes::pdf::transport`); no program runs.

use std::collections::BTreeSet;

use alfonso_core::model::{AskKind, Attached, Attachment};

use super::{Body, Opened, Reply, active_mut, request, scenes::content};
use crate::panes::pdf::transport::{Script, Scripted};
use crate::{panes::ask_dialog, state::App};

/// The sample's page sizes in points, taken in turn: US Letter upright,
/// then turned.
pub(crate) const SIZES: [(f32, f32); 2] = [(612., 792.), (792., 612.)];
/// The sample's page count.
pub(crate) const PAGES: usize = 12;
/// The sample's name.
pub(crate) const TITLE: &str = "Planting walkthrough.pdf";
/// The sample's bytes. The scripted renderer reads none of them.
const BYTES: &[u8] = b"%PDF-1.7 the bytes of the sample walkthrough";
/// How far past fit the zoomed scene is.
const ZOOM_STEPS: usize = 2;

/// What a scene shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    /// The first pages.
    Page,
    /// Before the page sizes arrive.
    Opening,
    /// The page sizes can't be read.
    FileFailed,
    /// The first page can't be drawn.
    PageFailed,
    /// The renderer is missing.
    Unavailable,
    /// Zoomed past fit.
    Zoomed,
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("pdf-page", |s| show(s, State::Page, false)),
    ("pdf-opening", |s| show(s, State::Opening, false)),
    ("pdf-file-failed", |s| show(s, State::FileFailed, false)),
    ("pdf-page-failed", |s| show(s, State::PageFailed, false)),
    ("pdf-unavailable", |s| show(s, State::Unavailable, false)),
    ("pdf-zoomed", |s| show(s, State::Zoomed, false)),
    ("pdf-wide-page", |s| show(s, State::Page, true)),
    ("pdf-wide-opening", |s| show(s, State::Opening, true)),
    ("pdf-wide-file-failed", |s| show(s, State::FileFailed, true)),
    ("pdf-wide-page-failed", |s| show(s, State::PageFailed, true)),
    ("pdf-wide-unavailable", |s| {
        show(s, State::Unavailable, true)
    }),
    ("pdf-wide-zoomed", |s| show(s, State::Zoomed, true)),
];

/// The scripted renderer for `state`, answering while it is asked, except
/// while opening, when it never answers.
pub(crate) fn renderer(state: State) -> Scripted {
    let sizes: Vec<(f32, f32)> = (0..PAGES).map(|at| SIZES[at % SIZES.len()]).collect();
    match state {
        State::Opening => Scripted::pages(&SIZES, PAGES, false),
        State::FileFailed => Scripted::new(Script::Damaged, true),
        State::Unavailable => Scripted::new(Script::Missing, true),
        State::PageFailed => Scripted::new(
            Script::Pages {
                sizes,
                broken: BTreeSet::from([0]),
            },
            true,
        ),
        State::Page | State::Zoomed => Scripted::pages(&SIZES, PAGES, true),
    }
}

/// Gives an ask of the design sample three attached files, the first the
/// sample PDF, and returns its id.
pub(crate) fn ask(s: &mut App) -> String {
    ask_holding(
        s,
        vec![
            (TITLE, "application/pdf", BYTES.to_vec()),
            (
                "planting-plan.md",
                "text/markdown",
                b"# Planting plan\n\nThe north bed gets morning sun.".to_vec(),
            ),
            ("row-notes.txt", "text/plain", b"North bed first.".to_vec()),
        ],
    )
}

/// Attach `files` to a sample ask and return its id. Each tuple gives the
/// file name, media type and bytes returned when the reader opens it.
pub(crate) fn ask_holding(s: &mut App, files: Vec<(&str, &str, Vec<u8>)>) -> String {
    let held = s
        .model
        .asks
        .iter_mut()
        .find(|ask| ask.kind == AskKind::Ask && !ask.options.is_empty())
        .expect("an ask in the design sample");
    held.id = "ask_7064665f".into();
    held.context = None;
    held.why = None;
    held.scope = None;
    held.attachments.clear();
    for (at, (name, mime, bytes)) in files.into_iter().enumerate() {
        let artifact = format!("art_pdf_{at:04x}");
        held.attachments.push(Attachment {
            index: at,
            title: name.into(),
            what: Attached::File {
                artifact: artifact.clone(),
                mime: Some(mime.into()),
                bytes: Some(bytes.len() as u64),
                source_path: Some(format!("/Work/garden/{name}")),
                earlier: Vec::new(),
                attached_at_ms: None,
            },
        });
        s.documents
            .samples
            .insert(artifact, Reply::Stored(None, content(mime, bytes)));
    }
    held.id.clone()
}

/// The ask with the sample PDF open beside it, in `state`, at the split an
/// ask opens with or, `wide`, a wider one.
pub(crate) fn show(s: &mut App, state: State, wide: bool) {
    s.pdf.install(renderer(state));
    let id = ask(s);
    if wide {
        ask_dialog::scenes::widen_for_reading(s);
    }
    ask_dialog::open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id,
    );
    ask_dialog::set_reading(s, Some(0), None);
    if state == State::Zoomed {
        zoom(s);
    }
}

/// Shows the reader's PDF at once and has its preview zoom past fit once
/// its page sizes arrive, as pressing Zoom in then would.
fn zoom(s: &mut App) {
    let window = s.windows.first_id();
    let Some(view) = active_mut(crate::shown::Shown::quiet(
        &mut s.windows.get_mut(window).dialog,
    )) else {
        return;
    };
    if !view.started {
        view.started = true;
        let read = request(
            &mut s.documents,
            None,
            &mut s.data,
            &s.model.asks,
            &view.document,
            false,
        );
        if let Some(reply) = read.reply {
            view.show(reply, (&s.data, &s.drafts), &s.model);
        }
    }
    if let Opened {
        body: Body::Pdf(preview),
        ..
    } = view
    {
        preview.zoom_once_open(ZOOM_STEPS);
    }
}
