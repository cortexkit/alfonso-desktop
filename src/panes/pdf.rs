//! The PDF preview: pictures of a document's pages under a toolbar for
//! paging and zoom, drawn by the separate renderer program. One component
//! serves every reader that shows a PDF.
//!
//! Each reader of one document instance in one window keeps its own
//! [`Preview`]: its place, zoom, pictures and requests. Two windows on the
//! same file keep their own places, and a new file, or the same file read
//! again, starts afresh at the top at fit width. The preview shares the
//! reader's bytes; it never copies or hashes them.
//!
//! Requests start from the poll, never from a draw. A draw only notes that
//! the preview was shown and wakes the poll; a handler that moves the
//! pages notes that the plan changed and asks for a frame. The poll plans
//! the pictures to ask for with core's rules
//! (`alfonso_core::panes::pdf::preview`) and takes what the renderer
//! answered when its wake has been called.

mod draw;
pub(crate) mod transport;

#[cfg(test)]
mod tests;

use std::{
    cell::Cell,
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use alfonso_core::panes::pdf::{
    PageSize, View,
    preview::{self as rules, Ask, Event},
    raster::{Raster, Target},
};
use alfonso_pdf_client::{Demand, Outcome, Page};
use rune::{Drag, Key, KeyEvent, LiveRegion, Mods, Phase, Pixels, Tx, WheelEvent};

pub(crate) use draw::draw;

use crate::state::App;
use transport::Viewer;

/// How far the line keys move the pages, as the other readers do.
const LINE: f32 = alfonso_core::panes::reader::SCROLL_STEP;

/// Where a reader keeps its preview, so the preview's own handlers can
/// reach it.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    /// The preview `key` in the window `tx` runs in, if that window still
    /// shows it. Reaching it marks nothing as changed.
    pub(crate) find: for<'a> fn(&'a mut App, &Tx, u64) -> Option<&'a mut Preview>,
    /// Marks what draws the preview in the window `tx` runs in as changed,
    /// so it is built again.
    pub(crate) touch: fn(&mut App, &Tx),
}

/// One reader's preview of one document instance.
pub(crate) struct Preview {
    /// Tells this preview apart from any other in the window: the reader's
    /// own number for the document instance it shows.
    key: u64,
    bytes: Arc<Vec<u8>>,
    /// Whether the reader offers Open in…, which the preview's words point
    /// to.
    open_in: bool,
    rules: rules::Preview,
    viewer: Option<Box<dyn Viewer>>,
    /// Set by the viewer's wake, from another thread.
    woken: Arc<AtomicBool>,
    /// The pictures held, by page.
    pictures: HashMap<usize, Pixels>,
    /// Opaque white paper, shown where a page's picture hasn't arrived. It
    /// comes from pixels, as the pages do, so it stays white in dark mode.
    paper: Pixels,
    /// Whether a draw has shown the preview, which lets the poll ask for
    /// its pages. A draw writes it, so it is a `Cell`.
    shown: Cell<bool>,
    /// The paper's size in points, once laid out.
    pane: Option<(f32, f32)>,
    /// The pixels to a point the last poll drew at.
    scale: f32,
    /// Something changed that the next poll plans for.
    dirty: bool,
    /// Whether the viewer has been asked for anything since it was last
    /// let go.
    asking: bool,
    /// The page and zoom a screen reader was last told of.
    announced: Option<(usize, String)>,
    /// How far the pointer had dragged the pages so far.
    dragged: Option<(f32, f32)>,
    /// Zoom steps past fit to take once the page sizes arrive, which only
    /// a sample scene sets.
    opening_zoom: usize,
    /// Every announcement made, for tests.
    #[cfg(test)]
    pub(crate) announcements: Vec<String>,
}

impl Preview {
    /// A preview of `bytes`, kept under `key`, in a reader that does or
    /// doesn't offer Open in….
    pub(crate) fn new(key: u64, bytes: Arc<Vec<u8>>, open_in: bool) -> Self {
        Self {
            key,
            bytes,
            open_in,
            rules: rules::Preview::new(),
            viewer: None,
            woken: Arc::default(),
            pictures: HashMap::new(),
            paper: Pixels::from_rgba(1, 1, vec![255; 4]),
            shown: Cell::new(false),
            pane: None,
            scale: 0.,
            dirty: true,
            asking: false,
            announced: None,
            dragged: None,
            opening_zoom: 0,
            #[cfg(test)]
            announcements: Vec::new(),
        }
    }

    pub(crate) fn key(&self) -> u64 {
        self.key
    }

    /// Whether the window has laid out this preview's paper, as it does for
    /// a frame it goes on to show. A preview built in the frame of a key
    /// press, which Rune, the UI framework, builds before it hands the key
    /// on, has not been laid out yet, and so not yet seen.
    pub(crate) fn laid_out(&self) -> bool {
        self.pane.is_some()
    }

    /// Whether the keyboard is on this preview's paper.
    pub(crate) fn has_focus(&self, tx: &Tx) -> bool {
        tx.focus_within(&draw::paper_key(self.key))
    }

    /// For a sample scene: zooms `steps` steps past fit as soon as the page
    /// sizes arrive, as pressing Zoom in that often would then.
    pub(crate) fn zoom_once_open(&mut self, steps: usize) {
        self.opening_zoom = steps;
    }

    /// Takes what the renderer answered and asks it for what the preview
    /// needs now, at `scale` pixels to the point, while the preview is
    /// `visible`; a preview out of sight lets go of its requests. Returns
    /// whether what the preview shows changed.
    pub(crate) fn poll(
        &mut self,
        pdf: &mut crate::state::pdf::Pdf,
        visible: bool,
        scale: f32,
    ) -> bool {
        if !(visible && self.shown.get()) {
            return self.hide();
        }
        if self.viewer.is_none() {
            self.viewer = Some(pdf.viewer(self.woken.clone()));
            self.dirty = true;
        }
        if scale != self.scale {
            self.scale = scale;
            self.dirty = true;
        }
        let mut changed = false;
        // A scripted renderer answers while it is asked, so its answer
        // lands on a later pass; the bound keeps any renderer from holding
        // the poll.
        for _ in 0..4 {
            if self.woken.swap(false, Ordering::AcqRel) {
                // A wake with nothing to take means a cancelled page let go
                // of its rows: the plan may now ask for more.
                self.dirty = true;
                let outcomes = self.viewer.as_ref().map(|v| v.take()).unwrap_or_default();
                for outcome in outcomes {
                    changed |= self.apply(outcome);
                }
            }
            if !std::mem::take(&mut self.dirty) {
                break;
            }
            changed |= self.plan();
        }
        changed
    }

    /// A stack of covered readers should not keep a stack of full-size
    /// images. Keep the reading position, not the pixels or their requests.
    fn hide(&mut self) -> bool {
        if self.asking
            && let Some(viewer) = &self.viewer
        {
            viewer.clear();
            self.asking = false;
        }
        self.rules.hide();
        self.dirty = true;
        let changed = !self.pictures.is_empty();
        self.pictures.clear();
        changed
    }

    /// Takes one answer. Returns whether what the preview shows changed.
    fn apply(&mut self, outcome: Outcome) -> bool {
        match outcome {
            Outcome::Measured(measure) => {
                let sizes = measure
                    .pages()
                    .iter()
                    .map(|page| PageSize::new(page.width(), page.height()))
                    .collect();
                self.rules.apply(Event::Measured(sizes));
                if let Some(view) = self.rules.view_mut() {
                    if let Some((w, h)) = self.pane {
                        view.resize(w, h);
                    }
                    for _ in 0..std::mem::take(&mut self.opening_zoom) {
                        view.zoom_in();
                    }
                }
                self.announced = self.rules.view().map(told);
                true
            }
            Outcome::Rendered(render) => {
                let page = render.page() as usize;
                let (width, height) = (render.width(), render.height());
                if !self.rules.apply(Event::Rendered {
                    page,
                    width,
                    height,
                }) {
                    return false;
                }
                self.pictures
                    .insert(page, Pixels::from_rgba(width, height, render.into_rgba()));
                self.in_sight(page)
            }
            Outcome::PageFailed { page, .. } => {
                let page = page as usize;
                self.rules.apply(Event::PageFailed(page));
                self.pictures.remove(&page);
                self.in_sight(page)
            }
            Outcome::FileFailed => {
                self.rules.apply(Event::FileFailed);
                self.pictures.clear();
                true
            }
            Outcome::Unavailable => {
                self.rules.apply(Event::Unavailable);
                self.pictures.clear();
                true
            }
        }
    }

    fn in_sight(&self, page: usize) -> bool {
        self.rules
            .view()
            .is_some_and(|view| view.in_sight().contains(&page))
    }

    /// Asks the renderer for what the preview needs now. After an ask that
    /// went through, plans once more: requests the ask cancelled before
    /// they ran let go of their rows at once, with no wake to follow, and
    /// the rows may now hold a picture that waited for them. Returns
    /// whether what the preview shows changed.
    fn plan(&mut self) -> bool {
        let Some(viewer) = &self.viewer else {
            return false;
        };
        let mut changed = false;
        for _ in 0..2 {
            let pending: Vec<Raster> = viewer
                .pending()
                .into_iter()
                .map(|p| Raster {
                    page: p.page as usize,
                    width: p.width,
                    rows: p.rows,
                })
                .collect();
            let step = self.rules.next(self.scale, &pending);
            for page in step.release {
                self.pictures.remove(&page);
            }
            let Some(ask) = step.ask else {
                break;
            };
            let sent = match &ask {
                Ask::Measure => viewer.demand(&self.bytes, Demand::Measure),
                Ask::Pages {
                    count,
                    visible,
                    ahead,
                } => viewer.demand(
                    &self.bytes,
                    Demand::Pages {
                        count: *count as u32,
                        visible: visible.iter().map(page).collect(),
                        ahead: ahead.as_ref().map(page),
                    },
                ),
                Ask::Nothing => {
                    viewer.clear();
                    Ok(())
                }
            };
            match sent {
                Ok(()) => {
                    self.asking = ask != Ask::Nothing;
                    let measure = ask == Ask::Measure;
                    self.rules.sent(ask);
                    if measure {
                        break;
                    }
                }
                // The document is empty or larger than the renderer reads,
                // so the file can't be shown; the next pass lets go.
                Err(_) if ask == Ask::Measure => {
                    self.rules.apply(Event::FileFailed);
                    self.pictures.clear();
                    changed = true;
                }
                // A refused ask leaves the last one standing.
                Err(_) => break,
            }
        }
        changed
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        // Its requests are let go before the viewer itself goes.
        if let Some(viewer) = &self.viewer {
            viewer.clear();
        }
    }
}

/// The renderer's request for `target`. The client sets the reply's rows
/// aside itself from the height, so the height is the expected one, not
/// the rows the plan counted.
fn page(target: &Target) -> Page {
    Page {
        page: target.page as u32,
        width: target.width,
        height: target.height,
    }
}

/// The page and zoom a screen reader is told of.
fn told(view: &View) -> (usize, String) {
    (view.page(), view.zoom_label())
}

/// Moves the preview `key` with `change`, which says whether anything
/// moved. A move has the preview built again and planned for, and a new
/// page or zoom is told to a screen reader.
fn change(
    s: &mut App,
    place: Place,
    key: u64,
    tx: &mut Tx,
    change: impl FnOnce(&mut View) -> bool,
) -> bool {
    let Some(preview) = (place.find)(s, tx, key) else {
        return false;
    };
    let Some(view) = preview.rules.view_mut() else {
        return false;
    };
    if !change(view) {
        return false;
    }
    let now = told(view);
    let announcement = rules::announcement(view);
    preview.dirty = true;
    if preview.announced.as_ref() != Some(&now) {
        preview.announced = Some(now);
        #[cfg(test)]
        preview.announcements.push(announcement.clone());
        tx.announce(announcement, LiveRegion::Polite);
    }
    (place.touch)(s, tx);
    tx.instant();
    true
}

/// A toolbar control's action.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Action {
    Previous,
    Next,
    ZoomOut,
    ZoomIn,
    Fit,
}

fn act(s: &mut App, place: Place, key: u64, action: Action, tx: &mut Tx) -> bool {
    change(s, place, key, tx, |view| match action {
        Action::Previous => view.previous_page(),
        Action::Next => view.next_page(),
        Action::ZoomOut => view.zoom_out(),
        Action::ZoomIn => view.zoom_in(),
        Action::Fit => view.fit(),
    })
}

/// The paper's keys while it has focus. Keys it has no use for, and those
/// that can't move it, go on to the reader around it: unmodified Left and
/// Right still change files, digits still pick an ask's answer, and
/// Escape, history and file keys still reach their owners.
fn key(s: &mut App, place: Place, key: u64, event: &KeyEvent, tx: &mut Tx) -> bool {
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    let plain = event.mods == Mods::default();
    let action: Box<dyn FnOnce(&mut View) -> bool> = match &event.key {
        Key::Up if plain => Box::new(|view: &mut View| view.scroll_by(0., -LINE)),
        Key::Down if plain => Box::new(|view: &mut View| view.scroll_by(0., LINE)),
        Key::PageUp if plain => Box::new(View::previous_page),
        Key::PageDown if plain => Box::new(View::next_page),
        Key::Home if plain => Box::new(|view: &mut View| moves(view, View::home)),
        Key::End if plain => Box::new(|view: &mut View| moves(view, View::end)),
        Key::Left if event.mods == shift => Box::new(|view: &mut View| view.scroll_by(-LINE, 0.)),
        Key::Right if event.mods == shift => Box::new(|view: &mut View| view.scroll_by(LINE, 0.)),
        // "+" takes Shift on most keyboards.
        Key::Text(text) if (plain || event.mods == shift) && text == "+" => Box::new(View::zoom_in),
        Key::Text(text) if plain && text == "=" => Box::new(View::zoom_in),
        Key::Text(text) if plain && (text == "-" || text == "\u{2212}") => Box::new(View::zoom_out),
        Key::Text(text) if plain && text == "0" => Box::new(View::fit),
        _ => return false,
    };
    change(s, place, key, tx, action)
}

/// Runs `go`, Home or End, and says whether it changed the current page or
/// moved the pages. Home at the top of the first page, or End at the end
/// with the last page current, changes neither: the view is left exactly as
/// it was, and the key goes on to the reader around the preview, where a
/// review's Home and End scroll its notes.
fn moves(view: &mut View, go: fn(&mut View) -> bool) -> bool {
    let before = view.clone();
    go(view);
    let moved = view.page() != before.page() || view.page_rect(0) != before.page_rect(0);
    if !moved {
        *view = before;
    }
    moved
}

fn wheel(s: &mut App, place: Place, key: u64, event: WheelEvent, tx: &mut Tx) -> bool {
    // The wheel says how far to move the content; the view says how far to
    // move through the document, the other way. The axis the gesture mostly
    // moves along decides: where the pages can't move that way, the wheel
    // goes on to whatever scrolls around them, such as a review's notes,
    // even when a slight sideways part of it could pan them.
    let (dx, dy) = (-event.dx, -event.dy);
    change(s, place, key, tx, |view| {
        if dy.abs() >= dx.abs() {
            view.scroll_by(0., dy) && {
                view.scroll_by(dx, 0.);
                true
            }
        } else {
            view.scroll_by(dx, 0.) && {
                view.scroll_by(0., dy);
                true
            }
        }
    })
}

fn drag(s: &mut App, place: Place, key: u64, event: &Drag, tx: &mut Tx) {
    let Some(preview) = (place.find)(s, tx, key) else {
        return;
    };
    match event.phase {
        Phase::Down => {
            preview.dragged = Some((0., 0.));
            crate::ui::focus(tx, draw::paper_key(key));
        }
        Phase::Move => {
            let Some((x, y)) = preview.dragged else {
                return;
            };
            // The drag reports how far it has gone since the press; the
            // pages follow the pointer by what it moved since last time.
            preview.dragged = Some((event.dx, event.dy));
            change(s, place, key, tx, |view| {
                view.scroll_by(x - event.dx, y - event.dy)
            });
        }
        Phase::Up => preview.dragged = None,
    }
}

/// Takes the paper's laid-out size.
fn resize(s: &mut App, place: Place, key: u64, (w, h): (f32, f32), tx: &mut Tx) {
    let Some(preview) = (place.find)(s, tx, key) else {
        return;
    };
    if preview.pane == Some((w, h)) {
        tx.live_only();
        return;
    }
    preview.pane = Some((w, h));
    preview.dirty = true;
    if let Some(view) = preview.rules.view_mut() {
        view.resize(w, h);
    }
    (place.touch)(s, tx);
    tx.instant();
}
