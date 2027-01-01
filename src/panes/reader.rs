//! The reader beside an artifacts list: the row picked there, read. In the
//! Artifacts place it reads the place's list; in an Alfonso's group, that
//! Alfonso's list. Core decides everything it shows
//! (`alfonso_core::panes::reader`): the title and the line under it, what a
//! stored file shows in each state and kind, a review's document, versions
//! and notes, a code change's files, and what each key does. This draws
//! those answers and asks for the reads they need.
//!
//! A review's notes take the person's replies, Done, Won't fix and Reopen
//! as drafts, kept on this computer with the person's new notes on the same
//! document, until Send sends them all as one round on an authorized press.
//! Showing a review records its replies as seen on this computer, unless a
//! script drives the window.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use alfonso_core::artifacts_list;
use alfonso_core::gate::Press;
use alfonso_core::panes::reader::{
    self as rules, Body, DiffView, NoteCard, NoteKey, NotePick, NoteTone, Pending, ReaderKey,
    ReviewDocument, ReviewView, Shown, Strip, VersionPick, Writing,
};
use alfonso_core::panes::reader_timing::ReadAsked;
use alfonso_core::panes::review_send;
use alfonso_core::spoken;
use alfonso_core::wire::artifacts::{Content, Kind, Listing, Review, Row};
use alfonso_core::wire::reviews::{Detail, MarkState, Note};
use rune::{
    Color, Cursor, El, Icon, Image, Key, KeyEvent, Mods, TextStyle, Tx, col, el, row, text,
};

use super::document::notes::{self as drafted, OnReview};
use super::flows::{caption, step_key, viewport};
use super::{Drawn, GUTTER, LINE_HEIGHT, artifacts, note, notice};
use crate::icons;
use crate::palette::Palette;
use crate::source::reader_reads::{VisibleFile, Wants, reader_time};
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::scale::{CONTROL_REGULAR, S2, S6, S8, S10, S12};
use crate::ui::{REGULAR, SEMIBOLD, icon, pressable};
use crate::views::Component;
use pictures::Watch;

/// Marks a picture whose pixels are drawn, for tests: its place has its
/// shape before them.
const PIXELS_DRAWN: &str = "reader-picture-pixels";

#[cfg(test)]
mod action_tests;
pub(crate) mod drafts;
mod page;
pub(crate) mod pdf;
pub(crate) mod pdf_scenes;
pub(crate) mod pictures;
pub(crate) mod scenes;
#[cfg(test)]
mod tests;

const END: f32 = 14.;

/// What the reader keeps between frames for every window: the version and
/// note picked in each review, the picture it shows, and a request for a
/// code change's next files. Where each reader pane is scrolled, what it
/// needs read and which face it shows are each window's own ([`Views`]).
#[derive(Default)]
pub struct State {
    pub(crate) versions: VersionPick,
    pub(crate) notes: NotePick,
    /// Reviews drawn with unseen replies, to mark seen on the next poll.
    saw: RefCell<HashMap<String, (Review, i64)>>,
    /// The pictures shown and the last few before them, each decoded once.
    pub(crate) pictures: pictures::Pictures,
    /// The reader's column at its last draw: its width in points and the
    /// window's device pixels a point, which a picture read ahead is made
    /// to fit as the one shown is.
    frame: std::cell::Cell<Option<(f32, f32)>>,
    /// The stored files read ahead of showing them, most wanted first: the
    /// row a press is about to pick, or the row picked and the pictures
    /// beside it ([`rules::ahead`]). The next poll reads them and decodes
    /// their pictures.
    ahead: RefCell<Vec<rules::Ahead>>,
    changes: RefCell<HashMap<u64, crate::changes::Cache>>,
    /// The code-change review whose next page of files the person asked
    /// for, by its id; the next poll reads it.
    more_files: Option<String>,
    /// A picture may start with the reader scrolled down to the notes.
    pub(crate) scene_notes: bool,
    /// Drafts a picture of the reader shows on its review, with how their
    /// last round ended, kept out of the person's drafts file.
    pub(crate) scene_drafts: Option<(
        alfonso_core::wire::notes::Notes,
        Option<alfonso_core::wire::notes::Last>,
    )>,
    /// The colours of the HTML source shown, by its artifact, worked out
    /// once while it shows: a large page takes a while to colour.
    syntax: RefCell<Option<(String, crate::source_syntax::SourceSyntax)>>,
    /// A test's stand-in connection: the stored files whose reads a poll
    /// started, in order ([`replay_reads`]).
    #[cfg(test)]
    pub(crate) calls: Option<std::rc::Rc<RefCell<Vec<alfonso_core::wire::artifacts::Address>>>>,
    /// With `calls`, the stored files whose reads ahead a poll started, in
    /// order.
    #[cfg(test)]
    pub(crate) ahead_calls: Option<std::rc::Rc<RefCell<Vec<String>>>>,
}

/// Each reader pane in one window: where it is scrolled, what it showed
/// at its last draw and so needs read, and which face an HTML page shows.
/// Kept in the window's `PaneViews`: two windows can show the same pane
/// with different rows picked, so each records its own.
#[derive(Default)]
pub struct Views {
    /// Each pane's scroll offset and how far it can scroll, recorded as
    /// it is drawn, for the scrolling keys.
    scrolled: RefCell<HashMap<u64, rune::Live<[f32; 2]>>>,
    /// What each pane showed at its last draw and so needs read. A draw has
    /// the app only to read, so the next poll starts the reads.
    wants: RefCell<HashMap<u64, PaneRead>>,
    /// The reader panes turned to an HTML page's source, by pane, with the
    /// artifact each shows so. Another row picked there opens on its page.
    source_faces: HashMap<u64, String>,
    /// The field open in each pane: the reply field under a note, or a new
    /// note's words. A field is this window's own.
    pub(crate) fields: HashMap<u64, drafts::Field>,
    /// Each pane's PDF preview, of the PDF it shows.
    pdfs: pdf::Previews,
    /// The row a pane showed because none was picked in its list, by the
    /// list's key, with what the list held as its pick then. The next poll
    /// picks it ([`keep_shown`]).
    unpicked: RefCell<HashMap<String, (Option<String>, String)>>,
    /// The last answered stored file in each pane, for drawing while a new
    /// selection reads. Read requests and presses still use the real pick.
    stored_frames: RefCell<HashMap<u64, StoredFrame>>,
}

#[derive(Clone)]
struct StoredFrame {
    list: String,
    row: Arc<Row>,
    mime: String,
    bytes: Arc<Vec<u8>>,
}

#[derive(Default)]
struct PaneRead {
    wants: Wants,
    file: Option<VisibleFile>,
    /// When the draw that first showed the files of `wants` asked for
    /// them, kept until a poll has started their reads.
    asked: Option<ReadAsked>,
}

impl Views {
    /// Records what pane `pane` needs read. The pane carries the mark
    /// [`reads_mark`] gives for it, so that the poll which starts the reads
    /// comes at once.
    fn want(&self, pane: u64, wants: Wants) {
        let mut panes = self.wants.borrow_mut();
        let held = panes.entry(pane).or_default();
        if let Some(file) = &held.file
            && !wants.content.contains(&file.id)
        {
            held.file = None;
        }
        if held.wants != wants {
            held.asked = (!wants.content.is_empty()).then(|| ReadAsked::new(reader_time()));
            held.wants = wants;
        }
    }

    /// Adds to `all` what the reader panes among `shown` need read.
    pub(crate) fn add_wanted(&self, shown: &[u64], all: &mut Wants) {
        self.stored_frames
            .borrow_mut()
            .retain(|pane, _| shown.contains(pane));
        let held = self.wants.borrow();
        for wants in shown
            .iter()
            .filter_map(|pane| held.get(pane).map(|p| &p.wants))
        {
            for artifact in &wants.content {
                if !all.content.contains(artifact) {
                    all.content.push(artifact.clone());
                }
            }
            for pdf in &wants.pdfs {
                if !all.pdfs.iter().any(|held| held.id == pdf.id) {
                    all.pdfs.push(pdf.clone());
                }
            }
            for review in &wants.reviews {
                all.add_review(review);
            }
            for (review, round) in &wants.changes {
                all.add_changes(review, *round);
            }
        }
    }

    /// What the reader panes among `shown` need read, together.
    #[cfg(test)]
    pub(crate) fn wanted(&self, shown: &[u64]) -> Wants {
        let mut all = Wants::default();
        self.add_wanted(shown, &mut all);
        all
    }

    /// Whether reader pane `pane` shows a file it has not yet been seen to
    /// draw; none while it shows no stored file.
    #[cfg(test)]
    pub(crate) fn open_pending(&self, pane: u64) -> Option<bool> {
        self.wants
            .borrow()
            .get(&pane)
            .and_then(|read| read.file.as_ref())
            .map(VisibleFile::pending)
    }
}

pub(crate) fn poll_open(s: &App, which: impl Which) {
    // Every window's poll, as the first after a picture decoded that it
    // follows, whichever window shows the picture.
    let pictures = &crate::shown::Shown::peek(&s.panes.reader).pictures;
    pictures.clock().polled(reader_time());
    let reader = &s.windows.get(which).panes.reader;
    let mut panes = reader.wants.borrow_mut();
    if panes.values().all(|pane| pane.file.is_none()) {
        return;
    }
    let shown = s.readers_shown(which);
    for (pane, read) in panes.iter_mut() {
        if !shown.contains(pane) {
            read.file = None;
        } else if let Some(file) = &mut read.file {
            file.poll_picture(&s.picture_decodes);
        }
    }
}

/// The frame of `window` has drawn: a reader pane there whose picture a
/// poll saw decoded logs its open now.
pub(crate) fn frame_drawn(s: &App, window: impl Which) {
    let reader = &s.windows.get(window).panes.reader;
    for read in reader.wants.borrow_mut().values_mut() {
        if let Some(file) = &mut read.file {
            file.frame_drawn();
        }
    }
}

/// Lets go of the decoded pictures the reader keeps that no reader in any
/// window has shown for a while, or that are past the bound on how many it
/// keeps ([`pictures::Pictures::keep`]), and asks for the poll that lets
/// go of the next when that falls due. Those read ahead are kept with
/// those in sight, and read ahead no more once no reader is in sight. A
/// sharper picture made for a frame that grew takes its place, and the
/// readers are built again to show it. Returns whether they are.
pub(crate) fn keep_pictures(s: &mut App, tx: &mut Tx) -> bool {
    let reader = crate::shown::Shown::peek(&s.panes.reader);
    let pictures = &reader.pictures;
    if !pictures.holds_any() && reader.ahead.borrow().is_empty() {
        return false;
    }
    if s.windows
        .ids()
        .into_iter()
        .all(|window| s.readers_shown(window).is_empty())
    {
        reader.ahead.borrow_mut().clear();
    }
    let mut wanted = wanted(s).content;
    wanted.extend(ahead(s));
    if let Some(due) = pictures.keep(&wanted, reader_time()) {
        tx.wake_after(due);
    }
    pictures.settle()
}

/// The stored files the reader reads ahead, most wanted first.
pub(crate) fn ahead(s: &App) -> Vec<String> {
    let reader = crate::shown::Shown::peek(&s.panes.reader);
    reader
        .ahead
        .borrow()
        .iter()
        .map(|file| file.artifact.clone())
        .collect()
}

/// Decodes the pictures of the files read ahead whose bytes are held, most
/// wanted first, as far as [`pictures::Pictures::ahead`] lets them start.
pub(crate) fn decode_ahead(s: &App) {
    let reader = crate::shown::Shown::peek(&s.panes.reader);
    let ahead = reader.ahead.borrow().clone();
    if ahead.is_empty() {
        return;
    }
    let Some((cache, wait)) = crate::shown::Shown::peek(&s.creatures).picture_cache() else {
        return;
    };
    let in_sight = wanted(s).content;
    let mut wanted = in_sight.clone();
    for file in ahead {
        // Only an image row shows a picture; looking no further at the
        // rest keeps a large document's text from being checked each poll.
        if file.kind != Kind::Image {
            continue;
        }
        let Ok((mime, bytes)) = rules::stored(s.data.artifacts.shown_content(&file.artifact))
        else {
            continue;
        };
        if !matches!(
            rules::content(file.kind, &file.title, mime, bytes, drawable),
            Shown::Picture(())
        ) {
            continue;
        }
        let now = reader_time();
        let side = preview_side(reader.frame.get(), bytes);
        if !reader.pictures.ahead(
            &file.artifact,
            bytes,
            side,
            cache,
            wait,
            now,
            &in_sight,
            &wanted,
        ) {
            break;
        }
        wanted.push(file.artifact);
    }
}

/// The side, in device pixels, of the square the reader's picture of
/// `bytes` is made to fit: its frame, the reader's column `frame.0` points
/// wide at `frame.1` device pixels a point, as tall as the picture's shape
/// makes it. Before the reader has been laid out, as large as Rune decodes
/// whole.
fn preview_side(frame: Option<(f32, f32)>, bytes: &[u8]) -> u32 {
    let Some((width, scale)) = frame else {
        return crate::pictures::FULL_SIDE;
    };
    let longer = crate::pictures::header(bytes).map_or(width, |(w, h)| {
        width.max(width * h as f32 / w.max(1) as f32)
    });
    crate::pictures::box_side(longer, scale)
}

/// A press about to pick the row `id` of the list `key`: its file is
/// read, and its picture decoded, ahead of the others, so a press that
/// picks it shows it sooner, and one that doesn't leaves it warm. Returns
/// whether that changed what is read ahead.
pub(crate) fn pressed(s: &App, key: &str, id: &str) -> bool {
    let Some(listing) = artifacts::held(s, key) else {
        return false;
    };
    let Some(file) = listing
        .rows
        .iter()
        .find(|row| row.id == id)
        .and_then(|row| rules::Ahead::of(row))
    else {
        return false;
    };
    let mut ahead = s.panes.reader.ahead.borrow_mut();
    if ahead.first() == Some(&file) {
        return false;
    }
    ahead.retain(|held| *held != file);
    ahead.insert(0, file);
    true
}

/// The rows of the list a reader pane reads beside, and where the one it
/// shows stands among them. None for the design sample, which lists none.
fn listed(s: &App, which: impl Which, agent: Option<&str>) -> Option<(Vec<Arc<Row>>, usize)> {
    if s.sample() {
        return None;
    }
    let key = artifacts::list_key(s, which, agent);
    let listing = artifacts::held(s, &key)?;
    let rows = artifacts_list::rows(&key, &listing.rows, &s.data.seen_reviews);
    let held = s.windows.get(which).panes.artifacts.held(&key);
    let picked = artifacts_list::picked(&rows, held)?;
    let at = rows.iter().position(|row| std::ptr::eq(*row, picked))?;
    Some((rows.into_iter().cloned().collect(), at))
}

/// The row a reader shows, and the pictures beside it, are what it reads
/// ahead ([`rules::ahead`]), in place of what it read ahead before.
/// Returns whether that changed.
fn read_around(s: &App, rows: &[&Row], at: usize) -> bool {
    let wanted = rules::ahead(rows, at);
    let mut ahead = s.panes.reader.ahead.borrow_mut();
    if *ahead == wanted {
        return false;
    }
    *ahead = wanted;
    true
}

/// What the reader panes of every window need read, together, in the order
/// the windows were registered, and the reviews whose notes stand beside a
/// document open in one of them.
pub(crate) fn wanted(s: &App) -> Wants {
    let mut all = Wants::default();
    for window in s.windows.ids() {
        let shown = s.readers_shown(window);
        s.windows
            .get(window)
            .panes
            .reader
            .add_wanted(&shown, &mut all);
        if let Some(review) = super::document::notes::review_in_sight(s, window) {
            all.add_review(review);
        }
    }
    all
}

/// The mark ([`crate::ui::poll_mark`]) reader pane `pane` of window
/// `window` carries while it needs `wants` read, or the reader reads
/// `ahead`, keyed by both: a new file shown mounts a new mark, which asks
/// at once for the frame whose poll starts the read. None when the pane
/// needs nothing read.
fn reads_mark(window: WindowId, pane: u64, wants: &Wants, ahead: &[String]) -> Option<El> {
    use std::hash::{Hash, Hasher};

    if *wants == Wants::default() && ahead.is_empty() {
        return None;
    }
    let mut what = std::collections::hash_map::DefaultHasher::new();
    wants.hash(&mut what);
    ahead.hash(&mut what);
    let key = format!("reader-{pane}-reads-{:016x}", what.finish());
    Some(crate::ui::poll_mark(key, move |s| {
        if s.windows.has(window)
            && let Some(asked) = s
                .windows
                .get(window)
                .panes
                .reader
                .wants
                .borrow_mut()
                .get_mut(&pane)
                .and_then(|read| read.asked.as_mut())
        {
            asked.woken(reader_time());
        }
    }))
}

/// The poll started the reads of the stored files `started`. Each reader
/// pane whose draw asked for files since the last poll that could read
/// stops waiting, and logs a read of its own that went out late
/// ([`ReadAsked::sent`]).
pub(crate) fn reads_sent(s: &App, started: &[String]) {
    let polled = reader_time();
    for window in s.windows.ids() {
        let reader = &s.windows.get(window).panes.reader;
        for read in reader.wants.borrow_mut().values_mut() {
            let Some(asked) = read.asked.take() else {
                continue;
            };
            for artifact in read.wants.content.iter().filter(|id| started.contains(id)) {
                asked.sent(artifact, polled);
            }
        }
    }
}

/// A window with no connection starts no read; a test's stand-in
/// connection, set in `calls`, takes the reads the poll would start, as
/// [`crate::source::Live::read_reader`] does.
#[cfg(test)]
pub(crate) fn replay_reads(s: &mut App) {
    use crate::source::reader_reads::take_due;

    let Some(calls) = crate::shown::Shown::peek(&s.panes.reader).calls.clone() else {
        return;
    };
    let wants = wanted(s);
    crate::shown::Shown::quiet(&mut s.data.artifacts).showing_content(&wants.content);
    let due = take_due(&mut s.data, &wants, None).unwrap_or_default();
    let started: Vec<String> = due
        .content
        .iter()
        .map(|address| address.artifact_id().to_owned())
        .collect();
    calls.borrow_mut().extend(due.content);
    reads_sent(s, &started);
    let ahead_due = ahead(s);
    let ahead_due = crate::shown::Shown::quiet(&mut s.data.artifacts).ahead_due(&ahead_due);
    for id in &ahead_due {
        crate::shown::Shown::quiet(&mut s.data.artifacts).begin_ahead(id);
    }
    if let Some(ahead_calls) = &crate::shown::Shown::peek(&s.panes.reader).ahead_calls {
        ahead_calls.borrow_mut().extend(ahead_due);
    }
}

impl State {
    /// Whether a press asked for more files since the poll last took it.
    pub(crate) fn wants_more_files(&self) -> bool {
        self.more_files.is_some()
    }

    /// The review whose next files were asked for since the last poll.
    /// Asking forgets it.
    pub(crate) fn take_more_files(&mut self) -> Option<String> {
        self.more_files.take()
    }

    /// The picture of `artifact` from `bytes`, made to fit a `side` square,
    /// with the stamps of its decode: one the reader keeps, or a new decode
    /// on the window's image cache.
    fn picture(
        &self,
        s: &App,
        artifact: &str,
        bytes: &[u8],
        side: u32,
    ) -> Option<(Image, Arc<Watch>)> {
        let (cache, wait) = s.creatures.picture_cache()?;
        Some(
            self.pictures
                .picture(artifact, bytes, side, cache, wait, reader_time()),
        )
    }

    /// The words the reader's frame says in place of the picture `image` of
    /// `bytes`, once `failures` has it failed to decode, which is logged
    /// once.
    fn failed(
        &self,
        failures: &crate::pictures::Decodes,
        image: &Image,
        bytes: &[u8],
    ) -> Option<&'static str> {
        Some(
            match crate::pictures::failed(failures, image, Some(bytes), "the reader")? {
                crate::pictures::Failure::TooLarge => rules::PICTURE_TOO_LARGE_TO_OPEN,
                crate::pictures::Failure::Unreadable => rules::PICTURE_UNREADABLE,
            },
        )
    }

    /// The colours of the HTML source `code` of `artifact`, as the
    /// document reader colours a page's source, worked out once while it
    /// shows.
    fn page_colours(&self, s: &App, artifact: &str, code: &str) -> Vec<rune::Span> {
        let mut held = self.syntax.borrow_mut();
        if held.as_ref().is_none_or(|(id, _)| id != artifact) {
            // Named as a page whatever its title, which may have no
            // extension: its kind already says it is HTML.
            let colours = crate::source_syntax::SourceSyntax::new("page.html", [code]);
            *held = Some((artifact.to_owned(), colours));
        }
        let theme = crate::palette::syntax_theme(&s.kit);
        held.as_ref()
            .map(|(_, colours)| colours.spans(&theme, 0, code.len()))
            .unwrap_or_default()
    }
}

/// Whether Rune draws a picture of media type `mime`: the raster types it
/// decodes, and SVG.
fn drawable(mime: &str) -> Option<()> {
    let essence = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    matches!(
        essence.as_str(),
        "image/png"
            | "image/jpeg"
            | "image/gif"
            | "image/webp"
            | "image/bmp"
            | "image/x-icon"
            | "image/vnd.microsoft.icon"
            | "image/svg+xml"
    )
    .then_some(())
}

pub(super) fn words(words: impl Into<String>, size: f32, weight: f32, colour: Color) -> El {
    text(words.into())
        .font(TextStyle::new(size, weight).lh(size * LINE_HEIGHT))
        .color(colour)
}

/// Text in a review's notes, at the tighter line height the review screens
/// were drawn with: `lines` times the size.
fn note_words(words: impl Into<String>, size: f32, lines: f32, weight: f32, colour: Color) -> El {
    text(words.into())
        .font(TextStyle::new(size, weight).lh(size * lines))
        .color(colour)
}

/// The face of an action on a note: outlined, its words a little smaller
/// than a dialog button's, so a row of them sits under the note.
fn note_button(label: &str, p: &Palette) -> El {
    row()
        .h(CONTROL_REGULAR)
        .px(9.5)
        .radius(8.)
        .center_y()
        .border(1., p.control_rule)
        .border_layout()
        .child(words(label, 11.5, SEMIBOLD, p.ink).nowrap())
}

pub(super) fn say(words_said: impl Into<String>, p: &Palette) -> El {
    words(words_said, 12.5, REGULAR, p.ink_2).min_w(0.).wrap()
}

fn scroll_key(pane: u64) -> String {
    format!("reader-{pane}")
}

/// The row the reader shows: the one picked in the list of its own view.
fn picked(s: &App, which: impl Which, agent: Option<&str>) -> Option<Arc<Row>> {
    let key = artifacts::list_key(s, which, agent);
    let mut sample = Listing::default();
    sample.read = true;
    let listing = artifacts::listing(s, &key, &sample)?;
    let rows = artifacts_list::rows(&key, &listing.rows, &s.data.seen_reviews);
    let held = s.windows.get(which).panes.artifacts.held(&key);
    artifacts_list::picked(&rows, held).cloned()
}

/// Picks each row that a reader showed only because it stood first in its
/// list. A file that arrives while a person reads comes first then, and must
/// not take the place of the one being read.
pub(crate) fn keep_shown(s: &mut App) {
    for window in s.windows.ids() {
        let own = &s.windows.get(window).panes;
        if own.reader.unpicked.borrow().is_empty() {
            continue;
        }
        let shown = own.reader.unpicked.take();
        let own = s.windows.get_mut(window);
        for (list, (held, row)) in shown {
            // The person may have picked another one since it was drawn.
            if own.panes.artifacts.held(&list) == held.as_deref() {
                own.panes.artifacts.pick(&list, &row);
            }
        }
    }
}

/// The id of the review a reader whose list is `agent`'s shows in the
/// window `which`, while the row picked there is a review.
pub(crate) fn picked_review(s: &App, which: impl Which, agent: Option<&str>) -> Option<String> {
    let row = picked(s, which, agent)?;
    row.review.as_ref().map(|review| review.id.clone())
}

/// The selected row can show its own file or a review's selected version.
/// Either way, Open PDF must still refer to that exact stored copy.
fn shows_now(s: &App, which: WindowId, agent: Option<&str>, artifact: &str) -> bool {
    let Some(row) = picked(s, which, agent) else {
        return false;
    };
    if rules::page_artifact(&row).is_some() {
        return false;
    }
    match rules::body(&row) {
        Body::Stored {
            artifact: shown,
            kind,
            ..
        } => kind == Kind::Pdf && shown == artifact,
        Body::Review(review) => {
            let reader = &s.panes.reader;
            matches!(
                rules::review(
                    &row,
                    s.data.reviews.by_id.get(&review.id),
                    &reader.versions,
                    &reader.notes,
                    Pending::default(),
                    s.fleet_model().now,
                    s.zone(),
                ),
                Ok(ReviewView {
                    document: ReviewDocument::Stored {
                        artifact: shown,
                        kind: Kind::Pdf,
                        ..
                    },
                    ..
                }) if shown == artifact
            )
        }
        Body::Link(_) | Body::Say(_) => false,
    }
}

pub fn pane(s: &InWindow, pane: u64, agent: Option<&str>) -> Option<Drawn> {
    let reader = &s.panes.reader;
    let own = &s.window().panes.reader;
    // A preview this draw doesn't show again is let go when it ends.
    own.pdfs.begin();
    let shown = picked(s, s.id(), agent);
    if let Some(row) = &shown {
        let list = artifacts::list_key(s, s.id(), agent);
        let held = s.window().panes.artifacts.held(&list);
        if held != Some(row.id.as_str()) {
            let kept = (held.map(str::to_owned), row.id.clone());
            own.unpicked.borrow_mut().insert(list, kept);
        }
    }
    let Some(picked) = shown else {
        own.stored_frames.borrow_mut().remove(&pane);
        page::keep_none(s, s.id(), pane);
        own.pdfs.end(pane);
        own.want(pane, Wants::default());
        let list = artifacts::held(s, &artifacts::list_key(s, s.id(), agent));
        let words = if s.sample() || list.as_ref().is_some_and(|list| list.read && !list.pending) {
            rules::NOTHING_PICKED
        } else {
            list.as_ref().and_then(|list| list.failed.as_deref())?
        };
        return Some(notice(s, pane, Component::Reader, words));
    };
    if let Some(review) = &picked.review
        && s.data.seen_reviews.new_replies(review)
    {
        let mut saw = reader.saw.borrow_mut();
        if !saw.contains_key(&review.id) {
            saw.insert(review.id.clone(), (review.clone(), s.fleet_model().now));
            s.wake_for_poll();
        }
    }
    if let Some(artifact) = rules::page_artifact(&picked) {
        own.stored_frames.borrow_mut().remove(&pane);
        own.pdfs.end(pane);
        return Some(page::pane(s, pane, &picked, artifact));
    }
    // Every way of picking a row comes to this draw: what it reads ahead
    // follows the row it shows.
    if let Some((rows, at)) = listed(s, s.id(), agent) {
        read_around(s, &rows.iter().map(|row| &**row).collect::<Vec<_>>(), at);
    }
    page::keep_none(s, s.id(), pane);
    let p = &s.palette;
    let mut wants = Wants::default();
    let mut shown = None;
    let previous = waiting_file(s, pane, agent, &picked);
    let body = match rules::body(&picked) {
        Body::Review(review) => {
            wants.add_review(&review.id);
            let drawn = review_body(s, pane, agent, &picked, &review.id, &mut wants);
            let body = drawn.body;
            shown = Some((drawn.meta, drawn.bar));
            body
        }
        Body::Link(url) => link(pane, url, p),
        Body::Stored {
            artifact,
            kind,
            title,
        } => stored(s, pane, artifact, kind, title, false, &mut wants),
        Body::Say(words) => say(words, p),
    };
    let body = if let Some(old) = &previous {
        let Body::Stored {
            artifact,
            kind,
            title,
        } = rules::body(&old.row)
        else {
            unreachable!("only stored files leave a frame")
        };
        stored_body(
            s,
            pane,
            StoredBody {
                artifact,
                kind,
                title,
                mime: &old.mime,
                bytes: &old.bytes,
                pdf_bytes: Some(&old.bytes),
            },
            false,
            None,
        )
    } else {
        body
    };
    let shows_pdf = own.pdfs.end(pane);
    let reads = reads_mark(s.id(), pane, &wants, &ahead(s));
    own.want(pane, wants);
    let review = shown.is_some();
    let (meta, bar) = shown.unwrap_or_default();
    let picked = previous.as_ref().map_or(&picked, |old| &old.row);
    // A PDF standing alone fills the pane, with no scroller around it.
    let fills = !review && shows_pdf.is_some();
    let head = head(
        s,
        picked,
        shows_pdf.map(|shows| pdf::open_button(s, pane, agent, shows)),
        meta,
    );
    if fills {
        let face = pdf::fill(head, body, reads);
        let face = if previous.is_some() {
            face.opacity(0.55).inert()
        } else {
            face
        };
        return Some(drawn(face));
    }
    // One point more than other panes' gutter: with the pane's border, the
    // reader's text starts 16 points in, as the review screens were drawn.
    let column = col()
        .w_full()
        .min_w(0.)
        .px(GUTTER + 1.)
        .pb(END)
        .gap(S10)
        .child(head)
        .child(body);
    let column = if previous.is_some() {
        column.opacity(0.55).inert()
    } else {
        column
    };
    let column = column.children(reads);
    let scrolled = scrolling(s, pane, &picked.id, column);
    Some(drawn(match bar {
        // The bar stays at the foot while the review scrolls above it.
        Some(bar) => col()
            .w_full()
            .grow(1.)
            .shrink()
            .min_h(0.)
            .child(scrolled)
            .child(bar),
        None => scrolled,
    }))
}

fn waiting_file(
    s: &InWindow,
    pane: u64,
    agent: Option<&str>,
    row: &Arc<Row>,
) -> Option<StoredFrame> {
    let mut frames = s.window().panes.reader.stored_frames.borrow_mut();
    let Body::Stored { artifact, .. } = rules::body(row) else {
        frames.remove(&pane);
        return None;
    };
    let list = artifacts::list_key(s, s.id(), agent);
    match s.data.artifacts.shown_content(artifact) {
        Some(Content::Bytes { mime, bytes, .. }) => {
            if frames.get(&pane).is_none_or(|old| {
                old.list != list || !Arc::ptr_eq(&old.row, row) || !Arc::ptr_eq(&old.bytes, bytes)
            }) {
                frames.insert(
                    pane,
                    StoredFrame {
                        list,
                        row: row.clone(),
                        mime: mime.clone(),
                        bytes: bytes.clone(),
                    },
                );
            }
            None
        }
        Some(Content::Reading) | None => {
            if frames.get(&pane).is_some_and(|old| old.list != list) {
                frames.remove(&pane);
            }
            frames
                .get(&pane)
                .filter(|old| old.row.id != row.id)
                .cloned()
        }
        Some(Content::TooLarge { .. } | Content::Failed { .. }) => {
            frames.remove(&pane);
            None
        }
    }
}

/// A reader pane's body as [`Drawn`]: on the ordinary sheet, as the list
/// beside it is on the recessed one.
fn drawn(body: El) -> Drawn {
    Drawn {
        recessed: false,
        column: None,
        body,
        count: None,
        bare: false,
        trailing: None,
    }
}

/// The row's title and the line under it, with `faces` at the head's end
/// when given: an HTML page's Page and Source switch. A review shown says
/// its own line (`meta`), which counts the person's new notes.
fn head(s: &App, picked: &Row, faces: Option<El>, meta: Option<String>) -> El {
    let p = &s.palette;
    let head = rules::head(picked);
    let meta = meta.unwrap_or(head.meta);
    let lines = col()
        .min_w(0.)
        .gap(S2)
        .child(
            words(head.title, 17., SEMIBOLD, p.ink)
                .min_w(0.)
                .wrap_anywhere(),
        )
        .child(
            words(meta, 11.5, REGULAR, p.ink_3)
                .min_w(0.)
                .wrap_anywhere(),
        );
    match faces {
        None => lines.w_full(),
        Some(faces) => row()
            .w_full()
            .min_w(0.)
            .items_start()
            .gap(S8)
            .child(lines.grow(1.).shrink())
            .child(faces),
    }
}

/// `column`, which shows row `row`, in the pane's scrolling body, which
/// records where it is scrolled for the reader's scrolling keys. The body
/// belongs to the row, so another one starts at its top.
fn scrolling(s: &InWindow, pane: u64, row: &str, column: El) -> El {
    let at = s
        .window()
        .panes
        .reader
        .scrolled
        .borrow_mut()
        .entry(pane)
        .or_insert_with(|| rune::Live::new([0., 0.]))
        .clone();
    let body = viewport(pane, scroll_key(pane))
        .on_scroll_offset(move |position| {
            at.set([position.offset[1], position.max[1]]);
        })
        .child(column);
    let body = if s.panes.reader.scene_notes {
        body.on_mount(move |_: &mut App, tx| tx.scroll_to_bottom_instant(scroll_key(pane)))
    } else {
        body
    };
    col()
        .key(format!("reader-{pane}-of-{row}"))
        .w_full()
        .grow(1.)
        .shrink()
        .min_h(0.)
        .child(body)
}

/// Records as seen the review replies a reader or question showed in any window.
/// A window a script drives sees nothing, and in such a run every window
/// only looks.
pub(crate) fn mark_seen(s: &mut App) -> bool {
    let beside = super::document::reviews_read(s);
    let on_ask = super::ask_dialog::take_loose_answers_seen(s);
    // Looked at before it is taken: taking the reader's state mutably is a
    // write, and builds every Reader pane again.
    if beside.is_empty() && on_ask.is_empty() && s.panes.reader.saw.borrow().is_empty() {
        return false;
    }
    let mut saw = HashMap::new();
    if !s.panes.reader.saw.borrow().is_empty() {
        saw = std::mem::take(s.panes.reader.saw.get_mut());
    }
    if s.windows.iter().any(|window| window.gate.looks_only()) {
        return false;
    }
    let (mut opened, mut changed) = (false, false);
    let now = s.fleet_model().now;
    for (review, at) in beside {
        s.data.seen_reviews.open(&review, now.max(at));
        (opened, changed) = (true, true);
    }
    for (review, at) in on_ask {
        if s.data.seen_reviews.is_new(&review, at) {
            s.data.seen_reviews.open(&review, at);
            (opened, changed) = (true, true);
        }
    }
    for (_, (review, now)) in saw {
        if s.data.seen_reviews.new_replies(&review) {
            s.data.seen_reviews.open(&review.id, now);
            opened = true;
            changed |= !s.data.seen_reviews.new_replies(&review);
        }
    }
    if opened && let Some((file, bytes)) = s.data.seen_reviews.to_save() {
        s.saves.save(file, bytes);
    }
    changed
}

/// A link's address, and a control that opens it in the browser.
fn link(pane: u64, url: String, p: &Palette) -> El {
    let open = url.clone();
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(say(url, p).selectable(true))
        .child(
            row().child(
                outlined(
                    format!("reader-{pane}-open-link"),
                    "link",
                    rules::OPEN_LINK,
                    &icons::EXTERNAL_LINK,
                    p,
                )
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    super::document::web(s, open.clone(), tx)
                }),
            ),
        )
}

/// The face of the reader's own outlined controls, such as Open in the
/// browser: `glyph` and `label` in the link colour, in an outlined row keyed
/// `key` that is spoken as `label` in the role `role`.
fn outlined(
    key: String,
    role: &'static str,
    label: &'static str,
    glyph: &'static Icon,
    p: &Palette,
) -> El {
    row()
        .key(key)
        .role(role)
        .label(label)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(CONTROL_REGULAR)
        .px(S12)
        .gap(S6)
        .center_y()
        .radius(8.)
        .border(1., p.control_rule)
        .border_layout()
        .child(icon(glyph, 13., p.link_ink))
        .child(words(label, 12.5, SEMIBOLD, p.link_ink).nowrap())
}

/// A stored file's bytes, shown as `kind` once they are read, which the
/// reader asks for by showing it. A PDF stands `in_review` above a review's
/// notes, or else fills the pane.
fn stored(
    s: &InWindow,
    pane: u64,
    artifact: &str,
    kind: Kind,
    title: &str,
    in_review: bool,
    wants: &mut Wants,
) -> El {
    let p = &s.palette;
    if !wants.content.iter().any(|held| held == artifact) {
        wants.content.push(artifact.to_owned());
    }
    if kind == Kind::Pdf {
        wants.pdfs.push(crate::source::reader_reads::StoredPdf {
            id: artifact.to_owned(),
            title: title.to_owned(),
        });
    }
    let mut panes = s.window().panes.reader.wants.borrow_mut();
    let file = &mut panes.entry(pane).or_default().file;
    if file.as_ref().is_none_or(|file| file.id != artifact) {
        *file = Some(VisibleFile::new(artifact.to_owned(), reader_time()));
    }
    let file = file.as_mut().unwrap();
    // A picture is made for the reader's column, as wide as the pane less
    // its gutters, at the window's scale; recorded before its bytes are
    // read, so the pictures read ahead are made for it too.
    if let Some([width, _]) = super::room(pane) {
        let frame = Some((
            (width - 2. * (GUTTER + 1.)).max(1.),
            s.creatures.drawn_scale(),
        ));
        let reader = &s.panes.reader;
        if reader.frame.get() != frame {
            reader.frame.set(frame);
        }
    }
    let content = s.data.artifacts.shown_content(artifact);
    let (mime, bytes) = match rules::stored(content) {
        Ok(data) => data,
        Err(words) => return say(words, p),
    };
    file.read = s.data.artifacts.visible_read(artifact);
    let pdf_bytes = match content {
        Some(Content::Bytes { bytes, .. }) => Some(bytes),
        _ => None,
    };
    stored_body(
        s,
        pane,
        StoredBody {
            artifact,
            kind,
            title,
            mime,
            bytes,
            pdf_bytes,
        },
        in_review,
        Some(file),
    )
}

struct StoredBody<'a> {
    artifact: &'a str,
    kind: Kind,
    title: &'a str,
    mime: &'a str,
    bytes: &'a [u8],
    pdf_bytes: Option<&'a Arc<Vec<u8>>>,
}

fn stored_body(
    s: &InWindow,
    pane: u64,
    StoredBody {
        artifact,
        kind,
        title,
        mime,
        bytes,
        pdf_bytes,
    }: StoredBody<'_>,
    in_review: bool,
    file: Option<&mut VisibleFile>,
) -> El {
    let p = &s.palette;
    let body = match rules::content(kind, title, mime, bytes, drawable) {
        Shown::Picture(()) => {
            let id = artifact.to_owned();
            let title = title.to_owned();
            let preview = el().key(format!("reader-picture-{artifact}")).w_full();
            // The shape is the file's own, from its header, so what stands
            // below the picture is in its place before it has decoded.
            let shape =
                alfonso_core::attachments::pixel_size(bytes).filter(|(w, h)| *w > 0 && *h > 0);
            let preview = match shape {
                Some((w, h)) => preview.aspect_ratio(w as f32 / h as f32),
                None => preview,
            };
            let reader = &s.panes.reader;
            // A window decodes nothing before the reader's first layout says
            // what size to make the picture; that layout draws it again at
            // once. A run that takes its picture on its first frame can't
            // wait, and decodes it as large as Rune decodes whole.
            let waits = s.creatures.picture_cache().is_some_and(|(_, wait)| wait);
            if reader.frame.get().is_none() && !waits {
                return preview;
            }
            let side = preview_side(reader.frame.get(), bytes);
            let Some((image, watch)) = reader.picture(s, artifact, bytes, side) else {
                return preview;
            };
            if let Some(words) = reader.failed(&s.picture_decodes, &image, bytes) {
                return say(words, p).key(format!("reader-picture-{artifact}"));
            }
            if let Some(file) = file {
                file.watched_picture(&s.picture_decodes, &image, &watch);
            }
            // An SVG has no size of its own until it has decoded.
            let preview = match image.size().filter(|_| s.picture_decodes.ready(&image)) {
                Some([w, h]) if w > 0 && h > 0 => match shape {
                    Some(_) => preview,
                    None => preview.aspect_ratio(w as f32 / h as f32),
                }
                .pixels(image.pixels())
                .test_id(PIXELS_DRAWN),
                _ => preview,
            };
            return col()
                .w_full()
                .gap(S6)
                .child(pressable(
                    preview
                        .role("button")
                        .label(rules::OPEN_IMAGE)
                        .focusable(true)
                        .keyboard_focus_only()
                        .cursor(Cursor::Pointer),
                    move |s: &mut App, tx| {
                        if let Some(Content::Bytes { mime, bytes, .. }) =
                            s.data.artifacts.shown_content(&id)
                        {
                            let (mime, bytes) = (mime.clone(), Arc::from(bytes.as_slice()));
                            super::document::open_held_artifact(
                                s,
                                alfonso_core::history::Document::Held {
                                    known: None,
                                    name: title.clone(),
                                    mime,
                                    bytes,
                                },
                                id.clone(),
                                tx,
                            );
                        }
                    },
                ))
                .child(words(rules::OPEN_IMAGE_KEYS, 11., REGULAR, p.ink_3).wrap());
        }
        Shown::Say(words) => say(words, p),
        Shown::Pdf => match pdf_bytes {
            // The preview shares the bytes the read handed over.
            Some(bytes) => pdf::body(s, pane, artifact, title, bytes, in_review),
            _ => say(rules::READING, p),
        },
        Shown::Markdown(document) => {
            let id = artifact.to_owned();
            super::document::file_markdown(s, document, move |s, href, tx| {
                let origin = alfonso_core::panes::words::LinkOrigin {
                    computer: s.data.artifact_computer(&id).map(str::to_owned),
                    ..Default::default()
                };
                super::document::open_link(s, href, origin, None, tx);
            })
            .key(format!("reader-markdown-{artifact}"))
        }
        Shown::Code(code) => el()
            .key(format!("reader-code-{artifact}"))
            .w_full()
            .padding(S10)
            .radius(8.)
            .fill(p.sheet_2)
            .child({
                let code_text = text(code.to_owned())
                    .font(TextStyle::new(12., REGULAR).mono().lh(12. * 1.45))
                    .color(p.ink)
                    .min_w(0.)
                    .wrap_anywhere()
                    .selectable(true);
                // A page's source takes the colours the document reader
                // gives it.
                if kind == Kind::Page {
                    code_text.spans(s.panes.reader.page_colours(s, artifact, code))
                } else {
                    code_text
                }
            }),
        Shown::Text(plain) => words(plain.to_owned(), 13., REGULAR, p.ink)
            .key(format!("reader-text-{artifact}"))
            .min_w(0.)
            .wrap_anywhere()
            .selectable(true),
    };
    if let Some(file) = file {
        file.drawn();
    }
    body
}

/// A review's view: its body, the line under its title, and the bar at the
/// reader's foot while the person has drafts on it or just sent them.
struct ReviewShown {
    body: El,
    meta: Option<String>,
    bar: Option<El>,
}

/// Where the person's drafts on the review `detail` go, when the review
/// names what it is of.
pub(crate) fn on_review(s: &App, detail: &Detail) -> Option<OnReview> {
    let subject = detail.subject.clone()?;
    let computer = s.data.review_computer(&detail.id);
    Some(OnReview {
        review: detail.id.clone(),
        key: s.drafts.notes_key_of(&subject, computer),
        subject,
    })
}

/// The agent a review's drafts go to, by the name the person knows it.
fn addressee(s: &App, subject: &alfonso_core::wire::reviews::Subject) -> String {
    use alfonso_core::wire::reviews::Subject;
    match subject {
        // Read through the agent's own view, so the reader is built again
        // only when that agent changes.
        Subject::File { agent, .. } | Subject::Review { agent, .. } => s
            .agent_model(agent)
            .agent()
            .map_or_else(|| "the Fonso".into(), |agent| agent.name.clone()),
        Subject::Artifact { .. } => alfonso_core::panes::document::notes::addressee(
            subject,
            crate::shown::ShownBy::of(&s.model, &None),
        ),
    }
}

/// The person's drafts on the review `on` names, with how their last round
/// ended and whether it is on its way. A picture of the reader holds its
/// own drafts, kept out of the person's drafts file.
fn pending<'a>(s: &'a App, on: &OnReview, addressee: &'a str) -> Pending<'a> {
    let scene = s
        .panes
        .reader
        .scene_drafts
        .as_ref()
        .filter(|(notes, _)| alfonso_core::drafts::notes_key(&notes.subject, None) == on.key);
    match scene {
        Some((notes, last)) => Pending {
            notes: Some(notes),
            sending: false,
            last: last.as_ref(),
            addressee,
        },
        None => Pending {
            notes: s.drafts.notes(&on.key),
            sending: drafted::sending(s, &on.key),
            last: drafted::last(s, &on.key),
            addressee,
        },
    }
}

/// The reader's key hints for what it shows. On a review they name `u`
/// while the note the keys reach has a state waiting that Undo takes back,
/// and the send chord while the person has drafts to send and no round of
/// them is on its way.
pub(crate) fn hints(
    s: &App,
    which: impl Which,
    agent: Option<&str>,
) -> alfonso_core::pane_keys::Hints {
    use alfonso_core::pane_keys::reader;
    let Some(review) = picked(s, which, agent).and_then(|row| row.review.clone()) else {
        return reader(false, false, false);
    };
    let detail = s
        .data
        .reviews
        .by_id
        .get(&review.id)
        .and_then(|held| held.detail.as_ref());
    let Some((detail, on)) = detail.and_then(|detail| Some((detail, on_review(s, detail)?))) else {
        return reader(true, false, false);
    };
    let pending = pending(s, &on, "");
    let Some(notes) = pending.notes else {
        return reader(true, false, false);
    };
    let picks = &s.panes.reader;
    let review = detail.id.as_str();
    let undo = rules::picked_note(detail, &picks.versions, &picks.notes).is_some_and(|note| {
        notes.mark_on(review, &note.id).is_some() && !notes.mark_in_flight(review, &note.id)
    });
    let send = notes.has_sendable(Some(review)) && !pending.sending;
    reader(true, undo, send)
}

/// A review: the version its newest notes point into, or a code change's
/// files, then its notes with their threads and actions, and the person's
/// drafts on it. `agent` names the list whose picked row it is.
fn review_body(
    s: &InWindow,
    pane: u64,
    agent: Option<&str>,
    row: &Row,
    held_id: &str,
    wants: &mut Wants,
) -> ReviewShown {
    let p = &s.palette;
    let reader = &s.panes.reader;
    let held = s.data.reviews.by_id.get(held_id);
    let on = held
        .and_then(|held| held.detail.as_ref())
        .and_then(|detail| on_review(s, detail));
    let addressee = on
        .as_ref()
        .map_or_else(String::new, |on| addressee(s, &on.subject));
    let pending = on
        .as_ref()
        .map_or_else(Pending::default, |on| pending(s, on, &addressee));
    let view = match rules::review(
        row,
        held,
        &reader.versions,
        &reader.notes,
        pending,
        s.fleet_model().now,
        s.zone(),
    ) {
        Ok(view) => view,
        Err(words) => {
            return ReviewShown {
                body: say(words, p),
                meta: None,
                bar: None,
            };
        }
    };
    let ReviewView {
        id,
        meta,
        strip,
        older_version,
        older_copy,
        document,
        caption: notes_caption,
        notes,
        drafts: new_notes,
        empty,
        failed,
        bar,
    } = view;
    let document = match document {
        ReviewDocument::ChangesSince { old, new, path } => {
            for artifact in [&old, &new] {
                if !wants.content.contains(artifact) {
                    wants.content.push(artifact.clone());
                }
            }
            let content = |artifact: &str| s.data.artifacts.shown_content(artifact);
            match rules::compare(content(&old), content(&new)) {
                Ok(texts) => crate::changes::text_changes(
                    &format!("reader-{pane}-version-changes"),
                    texts,
                    &path,
                    s,
                    reader.changes.borrow_mut().entry(pane).or_default(),
                ),
                Err(words) => say(words, p),
            }
        }
        ReviewDocument::Stored {
            artifact,
            kind,
            title,
        } => stored(s, pane, &artifact, kind, &title, true, wants),
        ReviewDocument::Diff {
            round,
            files,
            base,
            head,
        } => {
            if let Some(round) = round {
                wants.add_changes(held_id, round);
            }
            diff_files(
                pane,
                held_id,
                rules::diff_files(&files, &base, &head, round, held),
                s,
            )
        }
        ReviewDocument::Say(words) => say(words, p),
    };
    let cards = notes
        .into_iter()
        .map(|card| note_card(s, pane, &id, on.as_ref(), card));
    let new_notes = on.as_ref().map(|on| {
        new_notes
            .into_iter()
            .map(|card| drafts::draft_card(s, pane, on, card))
            .collect::<Vec<_>>()
    });
    let body = col()
        .w_full()
        .min_w(0.)
        .gap(S10)
        .children(strip.map(|strip| version_strip(pane, &id, strip, p)))
        .children(older_version.map(|line| words(line, 12., REGULAR, p.ink_2).min_w(0.).wrap()))
        .children(older_copy.map(|line| words(line, 12., REGULAR, p.page_warning).min_w(0.).wrap()))
        .child(document)
        .child(el().pt(S6).child(caption(&notes_caption, p)))
        .children(empty.map(|line| note(line, p)))
        .children(cards)
        .children(new_notes.into_iter().flatten())
        .children(failed.map(|line| note(line, p)));
    ReviewShown {
        body,
        meta: Some(meta),
        bar: on.as_ref().zip(bar).map(|(on, bar)| {
            let origin = drafted::Origin::Reader {
                pane,
                agent: agent.map(str::to_owned),
                review: held_id.to_owned(),
            };
            let drawn = drafted::DrawnSend::of(s, origin, &on.key, None, Some(held_id));
            drafts::bar(pane, &drawn, bar, p)
        }),
    }
}

/// One version chip in the reader's version strip.
fn chip(key: String, label: &str, on: bool, p: &Palette) -> El {
    let chip = row()
        .key(key)
        .role("tab")
        .label(label)
        .focusable(false)
        .focus_selected(on)
        .cursor(Cursor::Pointer)
        .child(words(label, 11.5, REGULAR, if on { p.ink } else { p.ink_2 }).nowrap());
    crate::ui::filter_chip(chip, on, p)
}

/// A review's versions, newest first, and for an older one the switch
/// between it as it was and what changed since it.
fn version_strip(pane: u64, review: &str, strip: Strip, p: &Palette) -> El {
    let chips = strip.chips.into_iter().enumerate().map(|(index, version)| {
        let (review, artifact) = (review.to_owned(), version.artifact.clone());
        chip(
            format!("reader-{pane}-version-{index}"),
            &version.label,
            version.on,
            p,
        )
        .on_press(move |s: &mut App, tx: &mut Tx| {
            s.panes.reader.versions.pick(&review, &artifact, false);
            crate::ui::focus(tx, crate::holder::pane_key(pane));
        })
    });
    let modes = strip.modes.map(|modes| {
        row()
            .flex_wrap()
            .gap(S6)
            .children(modes.into_iter().map(|mode| {
                let (review, artifact, changes) =
                    (review.to_owned(), mode.artifact.clone(), mode.changes);
                chip(format!("reader-{pane}-{}", mode.id), mode.label, mode.on, p).on_press(
                    move |s: &mut App, tx: &mut Tx| {
                        s.panes.reader.versions.pick(&review, &artifact, changes);
                        crate::ui::focus(tx, crate::holder::pane_key(pane));
                    },
                )
            }))
    });
    col()
        .key(format!("reader-{pane}-versions"))
        .role("group")
        .label(rules::VERSIONS_LABEL)
        .gap(S6)
        .child(row().flex_wrap().gap(S6).children(chips))
        .children(modes)
}

/// A code change's files, each drawn with its changes, and the control
/// that reads its next files.
fn diff_files(pane: u64, review: &str, view: DiffView, s: &App) -> El {
    let p = &s.palette;
    let review = review.to_owned();
    let mut held = s.panes.reader.changes.borrow_mut();
    let cache = held.entry(pane).or_default();
    cache.hold_files(view.files);
    col()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .child(words(view.heading, 12., REGULAR, p.ink_3).min_w(0.).wrap())
        .children(
            view.reading
                .map(|line| words(line, 12., REGULAR, p.ink_3).min_w(0.).wrap()),
        )
        .children(cache.files.iter().enumerate().map(|(index, file)| {
            crate::changes::changed_file(&format!("reader-{pane}-file-{index}"), file, s)
        }))
        .children(view.more.map(|more| {
            row()
                .key(format!("reader-{pane}-more-files"))
                .role("button")
                .label(more.label)
                .focusable(false)
                .cursor(Cursor::Pointer)
                .child(words(more.title, 12.5, SEMIBOLD, p.ink_2).nowrap())
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    s.panes.reader.more_files = Some(review.clone());
                    crate::ui::focus(tx, crate::holder::pane_key(pane));
                })
        }))
}

fn note_key(pane: u64, id: &str) -> String {
    format!("reader-{pane}-note-{id}")
}

/// Does what the person asked of note `note` of the review `on` names:
/// opens the reply field, gives the note a state that waits with their
/// other drafts, asks why it won't be fixed, or takes the waiting state
/// back. Nothing is sent: Send sends it all.
#[allow(clippy::too_many_arguments)]
fn on_note(
    s: &mut App,
    pane: u64,
    on: &OnReview,
    note: &Note,
    what: NoteKey,
    press: Press,
    tx: &mut Tx,
) {
    if press == Press::Refused {
        return;
    }
    s.panes.reader.notes.pick(&on.review, &note.id);
    let marked = s
        .drafts
        .notes(&on.key)
        .is_some_and(|notes| notes.mark_on(&on.review, &note.id).is_some());
    if !what.applies(note, marked) {
        return;
    }
    match what {
        NoteKey::Reply => drafts::reply(s, pane, on.clone(), &note.id, tx),
        NoteKey::WontFix => {
            tx.instant();
            crate::dialog::note::open(s, tx.window_key(), on.clone(), note, Writing::WontFix);
        }
        NoteKey::Done => drafts::mark(s, tx.window_key(), on, &note.id, MarkState::Done),
        NoteKey::Reopen => drafts::mark(s, tx.window_key(), on, &note.id, MarkState::Open),
        NoteKey::Undo => drafts::undo(s, tx.window_key(), on, &note.id),
    }
}

/// The text a note quotes, set off by a rule at its left.
fn quote(exact: String, p: &Palette) -> El {
    col()
        .w_full()
        .min_w(0.)
        .pl(S10)
        .child(
            el().pin(Some(0.), Some(0.), None, Some(0.))
                .w(2.)
                .fill(p.rule_2),
        )
        .child(
            note_words(exact, 12., 1.325, REGULAR, p.ink_2)
                .min_w(0.)
                .wrap_anywhere()
                .max_lines(4),
        )
}

/// One note's card, in core's words, with its thread and the person's
/// actions on it, and their drafts on it: a waiting state with Undo in
/// place of its own, waiting replies at the end of its thread, and the
/// reply field in place of its actions while it is open. A press on the
/// card itself picks the note. Without `on`, the review names nothing its
/// drafts could be kept under, so the card offers no actions.
fn note_card(s: &InWindow, pane: u64, review: &str, on: Option<&OnReview>, card: NoteCard) -> El {
    let p = &s.palette;
    let NoteCard {
        note: held,
        picked,
        place,
        state,
        tone,
        mark,
        quote: quoted,
        text: said,
        suggests,
        wont_fix,
        replies,
        refusal,
        actions,
    } = card;
    let tone = match tone {
        NoteTone::Needs => p.ink,
        NoteTone::Ok => p.ok,
        NoteTone::Quiet => p.ink_3,
    };
    let (review, id) = (review.to_owned(), held.id.clone());
    // Several notes can stand on one place, so each goes on with its words.
    let about = match said.as_deref().or(quoted.as_deref()) {
        Some(said) => format!("{place}. {said}"),
        None => place.clone(),
    };
    let replying = s
        .window()
        .panes
        .reader
        .fields
        .get(&pane)
        .is_some_and(|field| field.replies_to(&review, &id));
    let label = match &mark {
        Some(mark) => format!("{place}. {} {}", mark.state, review_send::MARK_NOT_SENT),
        None => format!("{place}. {state}"),
    };
    let state = match (mark, on) {
        (Some(mark), Some(on)) => drafts::mark_line(pane, on, &id, &about, mark, p),
        _ => words(state, 11.5, SEMIBOLD, tone).nowrap(),
    };
    let actions = on.filter(|_| !replying && !actions.is_empty()).map(|on| {
        row()
            .flex_wrap()
            .gap(S8)
            .children(actions.into_iter().map(|action| {
                let key = format!("reader-{pane}-{}-{}", action.id, held.id);
                let (on, note) = (on.clone(), held.clone());
                note_button(action.label, p)
                    .key(key.clone())
                    .role("button")
                    .label(spoken::about_text(
                        action.label,
                        &about,
                        sentences::Language::English,
                    ))
                    .focusable(false)
                    .cursor(Cursor::Pointer)
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        let press = s.press_kind(&key, tx);
                        if press != Press::Refused {
                            crate::ui::focus(tx, crate::holder::pane_key(pane));
                            on_note(s, pane, &on, &note, action.does, press, tx);
                        }
                    })
            }))
    });
    col()
        .key(note_key(pane, &id))
        .role("button")
        .label(label)
        .focusable(false)
        .cursor(Cursor::Pointer)
        .w_full()
        .min_w(0.)
        .gap(S10)
        .px(11.)
        .py(S10)
        .radius(10.)
        .fill(p.sheet)
        // The note the keys act on shows by its border's colour; the width
        // never changes, so nothing moves.
        .border(1., if picked { p.picked_rule } else { p.rule })
        .border_layout()
        .focus_selected(picked)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            s.panes.reader.notes.pick(&review, &id);
            crate::ui::focus(tx, crate::holder::pane_key(pane));
        })
        .child(
            row()
                .w_full()
                .min_w(0.)
                .shrink()
                .gap(S8)
                .center_y()
                .child(
                    words(place, 11.5, REGULAR, p.ink_3)
                        .grow(1.)
                        .shrink()
                        .min_w(0.)
                        .truncate(),
                )
                .child(state),
        )
        .children(quoted.map(|exact| quote(exact, p)))
        .children(said.map(|line| {
            note_words(line, 13., 1.5, REGULAR, p.ink)
                .min_w(0.)
                .wrap_anywhere()
        }))
        .children(suggests.map(|line| {
            note_words(line, 13., 1.5, REGULAR, p.ink)
                .min_w(0.)
                .wrap_anywhere()
        }))
        .children(wont_fix.map(|line| words(line, 12., REGULAR, p.ink_3).min_w(0.).wrap_anywhere()))
        .children(
            replies
                .into_iter()
                .map(|reply| drafts::thread_reply(pane, on, &held.id, reply, p)),
        )
        .children(refusal.map(|line| drafts::refusal(&line, p)))
        .children(replying.then(|| drafts::reply_field(s, pane, &held.id, p)))
        .children(actions)
}

/// A key pressed while the reader holds the keyboard. Returns whether it
/// took it. Command-Return sends the review's drafts, as Send does.
pub fn key(s: &mut App, pane: u64, agent: Option<&str>, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let send = matches!(ev.key, Key::Enter)
        && ev.mods
            == Mods {
                cmd: true,
                ..Mods::default()
            };
    if ev.mods != Mods::default() && !send {
        return false;
    }
    if let Some(by) = step_key(&ev.key) {
        let own = &s.windows.get(tx.window_key()).panes.reader;
        if let Some(at) = own.scrolled.borrow().get(&pane) {
            let [offset, max] = at.get();
            tx.scroll_to_y(scroll_key(pane), rules::scroll(by, offset, max));
        }
        return true;
    }
    let name = match &ev.key {
        Key::Text(letter) => letter.as_str(),
        Key::Enter => "enter",
        _ => return false,
    };
    let Some(review) = picked(s, tx.window_key(), agent).and_then(|row| row.review.clone()) else {
        return false;
    };
    let Some(detail) = s
        .data
        .reviews
        .by_id
        .get(&review.id)
        .and_then(|held| held.detail.as_ref())
    else {
        return false;
    };
    let picked_id = review.id;
    let review = detail.id.clone();
    let on = on_review(s, detail);
    if send {
        if on.is_some() {
            drafts::send_key(s, pane, agent, picked_id, tx);
        }
        return on.is_some();
    }
    let reader = &mut *s.panes.reader;
    let does = rules::reader_key(name, detail, &reader.versions, &reader.notes);
    match (&does, on) {
        (ReaderKey::Act(note, what), Some(on)) => {
            let press = s.key_press(tx);
            on_note(s, pane, &on, note, *what, press, tx);
            true
        }
        (ReaderKey::Act(..), None) => false,
        _ => {
            if let ReaderKey::PickNote(id) = &does {
                tx.scroll_into_view_in(scroll_key(pane), note_key(pane, id));
            }
            rules::apply_key(&review, &does, &mut reader.versions, &mut reader.notes)
        }
    }
}
