//! A PDF in the Artifacts reader: the shared PDF preview
//! (`crate::panes::pdf`) of a stored file whose row is a PDF. Standing alone
//! it fills the pane under the reader's heading, with no scroller of the
//! reader's own around it. In a review it stands above the notes, inside the
//! review's scroller, at a height core works out from the pane's
//! ([`rules::review_pdf_height`]). The reader has no Open in… of its own:
//! Open PDF at the heading's end opens the same held bytes in the app's
//! document reader, which has it.
//!
//! Each reader pane in each window keeps its own preview, of one instance of
//! one document: the artifact it shows and the bytes one read handed over.
//! Another row, another version, or the same file read again is a new
//! instance and starts a new preview at the top. A draw that replaces a
//! preview, or that shows none, hands the old one to the window's next poll,
//! which lets it go and so cancels its requests: a draw starts and cancels
//! nothing itself. A preview whose pane is out of sight, under a dialog or
//! in a window off screen lets go of its pictures and requests and keeps its
//! place; back in sight it asks for its pages afresh.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use alfonso_core::history::Document;
use alfonso_core::panes::reader as rules;
use alfonso_core::wire::artifacts::{Content, Kind};
use rune::{El, Tx, col};

use super::{END, outlined};
use crate::icons;
use crate::panes::pdf::{Place, Preview};
use crate::panes::{EDGE, GUTTER, room};
use crate::shown::Shown;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{PDF_REVIEW_LEAST, PDF_REVIEW_MOST, S10};
use crate::views::NodeView;

/// Where a window's reader preview keys start: far past the document
/// reader's, which counts its opened documents from one, so the two kinds of
/// preview in one window never share an element key.
const KEYS: u64 = 1 << 48;

/// The PDF previews of the reader panes in one window, kept in that
/// window's reader views.
#[derive(Default)]
pub(crate) struct Previews {
    /// Each pane's preview, by pane id.
    held: RefCell<HashMap<u64, Held>>,
    /// Previews a draw stopped showing, for the next poll to let go.
    retired: RefCell<Vec<Preview>>,
    /// The file the preview drawn by the pane drawing now shows, once it is
    /// drawn: a draw that ends with none lets the pane's preview go.
    drawn: RefCell<Option<Shows>>,
    /// The last preview key this window gave out, past [`KEYS`].
    last: Cell<u64>,
}

/// One pane's preview, and the instance of the document it shows.
struct Held {
    artifact: String,
    /// The bytes one read handed over, shared with the read and the
    /// preview: a read again hands over others.
    bytes: Arc<Vec<u8>>,
    preview: Preview,
}

/// The stored file a reader pane shows as a PDF, which Open PDF opens: the
/// artifact, its name, and the key of the preview drawn for it.
pub(super) struct Shows {
    artifact: String,
    title: String,
    key: u64,
}

impl Previews {
    /// A reader pane's draw starts: it has drawn no preview yet.
    pub(super) fn begin(&self) {
        self.drawn.take();
    }

    /// The draw of pane `pane` ended. Returns the file its preview shows,
    /// if it drew one; if it drew none, the pane's preview, if it had one,
    /// goes to the next poll to be let go.
    pub(super) fn end(&self, pane: u64) -> Option<Shows> {
        let drawn = self.drawn.take();
        if drawn.is_none()
            && let Some(gone) = self.held.borrow_mut().remove(&pane)
        {
            self.retired.borrow_mut().push(gone.preview);
        }
        drawn
    }
}

/// Where the reader keeps its previews, for the preview's own handlers:
/// among the reader panes of the window the handler runs in.
const PLACE: Place = Place {
    find: preview_mut,
    touch: |s, tx| {
        let _ = &mut *s.windows.get_mut(tx.window_key()).panes.reader;
    },
};

fn preview_mut<'a>(s: &'a mut App, tx: &Tx, key: u64) -> Option<&'a mut Preview> {
    let views = Shown::quiet(&mut s.windows.get_mut(tx.window_key()).panes.reader);
    views
        .pdfs
        .held
        .get_mut()
        .values_mut()
        .map(|held| &mut held.preview)
        .find(|preview| preview.key() == key)
}

/// Reader pane `pane`'s preview of the stored file `artifact`, named
/// `title`, whose read handed over `bytes`: the whole of what the pane has
/// under its heading, or in a review a bounded height above the notes.
pub(super) fn body(
    s: &InWindow,
    pane: u64,
    artifact: &str,
    title: &str,
    bytes: &Arc<Vec<u8>>,
    in_review: bool,
) -> El {
    let previews = &s.window().panes.reader.pdfs;
    let mut held = previews.held.borrow_mut();
    let same = held
        .get(&pane)
        .is_some_and(|held| held.artifact == artifact && Arc::ptr_eq(&held.bytes, bytes));
    if !same {
        let key = previews.last.get() + 1;
        previews.last.set(key);
        let new = Held {
            artifact: artifact.to_owned(),
            bytes: bytes.clone(),
            preview: Preview::new(KEYS + key, bytes.clone(), false),
        };
        if let Some(old) = held.insert(pane, new) {
            previews.retired.borrow_mut().push(old.preview);
        }
    }
    let preview = &held[&pane].preview;
    *previews.drawn.borrow_mut() = Some(Shows {
        artifact: artifact.to_owned(),
        title: title.to_owned(),
        key: preview.key(),
    });
    let size = room(pane);
    // Standing alone the preview runs from one edge of the pane to the
    // other; in a review it keeps to the column's gutters.
    let inset = 2. * EDGE + if in_review { 2. * (GUTTER + 1.) } else { 0. };
    let width = size.map_or(0., |[width, _]| (width - inset).max(0.));
    let drawn = crate::panes::pdf::draw(s, preview, width, PLACE);
    if !in_review {
        return drawn;
    }
    let height = rules::review_pdf_height(
        size.map(|[_, height]| height),
        PDF_REVIEW_LEAST,
        PDF_REVIEW_MOST,
    );
    col()
        .key(format!("reader-{pane}-pdf"))
        .w_full()
        .min_w(0.)
        .h(height)
        .child(drawn)
}

/// A PDF standing alone in the reader: the heading in the reader's gutters,
/// then the preview filling the rest of the pane, clear of its rounded
/// corners at the foot. `reads` is the mark that asks for its reads.
pub(super) fn fill(head: El, preview: El, reads: Option<El>) -> El {
    col()
        .w_full()
        .grow(1.)
        .shrink()
        .min_w(0.)
        .min_h(0.)
        .pb(END)
        .child(col().w_full().min_w(0.).px(GUTTER + 1.).pb(S10).child(head))
        .child(preview)
        .children(reads)
}

/// Opens the file in the document reader. Keep the identity of the list
/// as well as the pane: switching pages can reuse a pane number.
pub(super) fn open_button(s: &InWindow, pane: u64, agent: Option<&str>, shows: Shows) -> El {
    let drawn = DrawnFor {
        window: s.id(),
        pane,
        list: crate::panes::artifacts::list_key(s, s.id(), agent),
        shows,
    };
    outlined(
        format!("reader-{pane}-open-pdf"),
        "button",
        rules::OPEN_PDF,
        &icons::BOOK_OPEN,
        &s.palette,
    )
    .press_on_return()
    .on_press(move |s: &mut App, tx: &mut Tx| open(s, &drawn, tx))
}

/// The destination the person saw when the button was drawn.
struct DrawnFor {
    window: WindowId,
    pane: u64,
    list: String,
    shows: Shows,
}

/// A pointer can reach a button from the previous frame. The UI can also
/// rebuild before delivering Return, offering a button for a file not yet
/// on screen. Require a laid-out preview of the same selection and read.
/// Keep the original name and MIME type for Open in…, even when only the
/// row identifies the file as a PDF.
fn open(s: &mut App, drawn: &DrawnFor, tx: &mut Tx) {
    let DrawnFor {
        window,
        pane,
        shows,
        ..
    } = drawn;
    if s.windows.id(tx.window_key()) != Some(*window)
        || !tx.window_visible()
        || s.windows.get(*window).dialog.is_some()
        || !s.readers_shown(*window).contains(pane)
    {
        return;
    }
    let agent = s
        .view_of(*window)
        .root
        .pane_subject(*pane)
        .map(|(_, agent)| agent);
    if crate::panes::artifacts::list_key(s, *window, agent) != drawn.list
        || !super::shows_now(s, *window, agent, &shows.artifact)
    {
        return;
    }
    let document = {
        let previews = &Shown::peek(&s.windows.get(*window).panes.reader).pdfs;
        let held = previews.held.borrow();
        let Some(held) = held.get(pane).filter(|held| {
            held.preview.key() == shows.key
                && held.artifact == shows.artifact
                && held.preview.laid_out()
        }) else {
            return;
        };
        let Some(Content::Bytes { mime, bytes, .. }) =
            s.data.artifacts.shown_content(&shows.artifact)
        else {
            return;
        };
        if !Arc::ptr_eq(bytes, &held.bytes) {
            return;
        }
        Document::Held {
            known: Some(Kind::Pdf),
            name: shows.title.clone(),
            mime: mime.clone(),
            bytes: Arc::from(bytes.as_slice()),
        }
    };
    crate::panes::document::open_held_artifact(s, document, shows.artifact.clone(), tx);
}

/// Takes what the renderer answered the reader previews of the window
/// whose frame runs this poll, and asks it for what they need now; a
/// preview out of sight lets go of its requests, and a preview no draw
/// shows any longer is let go. Returns whether what a preview shows
/// changed, which has that window's readers built again.
pub(crate) fn poll(s: &mut App, tx: &Tx) -> bool {
    let which = tx.window_key();
    let window = s.windows.get(which);
    let previews = &Shown::peek(&window.panes.reader).pdfs;
    if previews.held.borrow().is_empty() && previews.retired.borrow().is_empty() {
        return false;
    }
    let shown = s.readers_shown(which);
    // A dialog over the page covers its panes.
    let covered = window.dialog.is_some();
    let on_screen = tx.window_visible();
    let scale = tx.scale();
    let previews = &mut Shown::quiet(&mut s.windows.get_mut(which).panes.reader).pdfs;
    // Letting a preview go cancels what it asked for.
    previews.retired.get_mut().clear();
    let mut changed = false;
    for (pane, held) in previews.held.get_mut() {
        let visible = on_screen && !covered && shown.contains(pane);
        changed |= held.preview.poll(&mut s.pdf, visible, scale);
    }
    if changed {
        let _ = &mut *s.windows.get_mut(which).panes.reader;
    }
    changed
}

/// The preview reader pane `pane` of the window `which` keeps, for tests.
#[cfg(test)]
pub(crate) fn preview_in(
    s: &App,
    which: impl crate::state::Which,
    pane: u64,
) -> Option<std::cell::Ref<'_, Preview>> {
    let held = Shown::peek(&s.windows.get(which).panes.reader)
        .pdfs
        .held
        .borrow();
    std::cell::Ref::filter_map(held, |held| held.get(&pane).map(|held| &held.preview)).ok()
}
