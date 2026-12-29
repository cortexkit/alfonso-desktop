//! Pictures above a question or answer in an ask, not the draft's photo tray.
//!
//! They are drawn from the app's one store of stored pictures
//! ([`crate::stored_pictures`]), which outlives the dialog. What an opening
//! keeps for itself is the size of each frame, decided when it is first
//! drawn: a picture that comes later is drawn inside its frame, so nothing
//! above or below it moves.

use std::cell::RefCell;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Instant;

use alfonso_core::attachments::{self, Staged};
use alfonso_core::history::Document;
use alfonso_core::model::{Ask, Photo};
use alfonso_core::panes::ask_dialog::photos::{self as rules, Preview, Tile};
use alfonso_core::panes::reader_timing::{ReadAsked, ReadSpan};
use alfonso_core::wire::artifacts::{self, Kind};
use rune::{Cursor, El, Image, SurfaceFit, Tx, Waker, el, row};

use super::{Dialog, Opened};
use crate::source::reader_reads::{VisibleFile, reader_time};
use crate::state::InWindow;
use crate::stored_pictures::{self as store, Came, Held as InStore, PIXELS};
use crate::{
    shown::Shown,
    state::App,
    ui::{REGULAR, label, pressable},
};

const GAP: f32 = 6.;
const RADIUS: f32 = 10.;
const IMAGE_RADIUS: f32 = 9.;
const BORDER: f32 = 1.;
/// The smallest frame with room for a file's chip.
const CHIP_ROOM: (f32, f32) = (96., 40.);

#[derive(Default)]
pub(super) struct Photos {
    /// The stored photos whose frames came on screen, by artifact id.
    /// Geometry callbacks write it: a kept dialog doesn't build again on a
    /// scroll, but still reports what it shows.
    sight: Rc<RefCell<HashMap<String, Sight>>>,
    /// The size each stored photo's frame was first drawn at.
    frames: RefCell<HashMap<String, (f32, f32)>>,
    /// The whole files read while this opening showed them, or sent from it,
    /// which a press opens without another read.
    originals: HashMap<String, Staged>,
    /// The stored photos whose read failed since this opened.
    failed: HashSet<String>,
    /// The photos in sight whose pictures aren't drawn yet, for the log of
    /// how long each took.
    timings: HashMap<String, VisibleFile>,
    pending: Vec<Held>,
    /// Photos sent from here that the thread names now, for the store.
    settled: Vec<(String, Held)>,
}

struct Sight {
    name: String,
    visible_at: Instant,
    visible: bool,
}

/// A stored photo an open ask shows on screen.
pub(crate) struct Wanted {
    pub(crate) ask: String,
    pub(crate) artifact: String,
    pub(crate) name: String,
}

/// A photo on its way with a question, drawn from this computer's own file.
struct Held {
    file: Staged,
    pixels: Option<(u32, u32)>,
    image: ImageState,
}

enum ImageState {
    Unmade,
    Making(Receiver<Option<Vec<u8>>>),
    Encoded(Vec<u8>),
    Made(Image),
    Undrawable,
}

impl Held {
    fn new(file: Staged) -> Self {
        let supported = store::drawable(&file.mime);
        let pixels = supported.then(|| file.pixels()).flatten();
        let image = if supported {
            ImageState::Unmade
        } else {
            ImageState::Undrawable
        };
        Self {
            file,
            pixels,
            image,
        }
    }

    fn kind(&self, name: &str) -> Kind {
        artifacts::kind_for("file", &self.file.mime, name)
    }

    fn poll(&mut self, creatures: &crate::creatures::Creatures, wake: Option<&Waker>) -> bool {
        match &self.image {
            ImageState::Unmade => {
                let (send, receive) = mpsc::channel();
                let bytes = self.file.bytes.clone();
                let wake = wake.cloned();
                std::thread::spawn(move || {
                    if send.send(thumbnail(&bytes)).is_ok()
                        && let Some(wake) = wake
                    {
                        wake();
                    }
                });
                self.image = ImageState::Making(receive);
            }
            ImageState::Making(receive) => {
                self.image = match receive.try_recv() {
                    Ok(Some(png)) => ImageState::Encoded(png),
                    Ok(None) | Err(TryRecvError::Disconnected) => ImageState::Undrawable,
                    Err(TryRecvError::Empty) => return false,
                };
            }
            _ => {}
        }
        if creatures.can_load_picture()
            && let ImageState::Encoded(_) = &self.image
            && let ImageState::Encoded(png) =
                std::mem::replace(&mut self.image, ImageState::Undrawable)
            && let Some(image) = creatures.picture(png.into())
        {
            self.image = ImageState::Made(image);
            return true;
        }
        false
    }
}

fn thumbnail(bytes: &[u8]) -> Option<Vec<u8>> {
    attachments::display_thumbnail(bytes, PIXELS.0, PIXELS.1)
}

impl Photos {
    pub(super) fn scene_stored(&mut self, id: &str, file: Option<Staged>) {
        match file {
            Some(file) => self.settle(id, Held::scene(file)),
            // A read fails only after its frame was drawn waiting for it.
            None => {
                self.frame(id, None);
                self.failed.insert(id.into());
            }
        }
    }

    pub(super) fn scene_pending(&mut self, files: Vec<Staged>) {
        self.pending = files.into_iter().map(Held::scene).collect();
    }

    pub(super) fn sending(&mut self, files: &[Staged], cache: &crate::chat::files::Files) {
        self.pending = files
            .iter()
            .cloned()
            .map(|file| {
                let picture = cache.picture(crate::chat::files::picture_key(&file));
                let mut held = Held::new(file);
                if matches!(held.image, ImageState::Unmade)
                    && let Some(picture) = picture
                {
                    held.image = ImageState::Made(picture.clone());
                }
                held
            })
            .collect();
    }

    /// The question they went with is back in its box, or its ask is over.
    pub(super) fn taken_away(&mut self) {
        self.pending.clear();
    }

    /// The thread names the files in send order. Hand the display copies to
    /// the store and keep the originals, even if a copy is still being made.
    pub(super) fn settled(&mut self, photos: &[Photo]) {
        let pending = std::mem::take(&mut self.pending);
        if photos.len() == pending.len() {
            for (photo, held) in photos.iter().zip(pending) {
                self.settle(&photo.artifact_id, held);
            }
        }
    }

    fn settle(&mut self, id: &str, held: Held) {
        self.originals.insert(id.to_owned(), held.file.clone());
        self.settled.push((id.to_owned(), held));
    }

    /// The frame of stored photo `id`: the one it was first drawn with, or
    /// now the one for `pixels`, its size as far as it is known. Building
    /// the same frame twice answers the same.
    fn frame(&self, id: &str, pixels: Option<(u32, u32)>) -> (f32, f32) {
        *self
            .frames
            .borrow_mut()
            .entry(id.to_owned())
            .or_insert_with(|| rules::frame_size(pixels))
    }

    /// The place of a stored photo that has no picture to show: a chip, in
    /// the frame where this opening drew one for it before that was known.
    fn without_picture(&self, id: &str) -> Look<'static> {
        self.frames
            .borrow()
            .get(id)
            .map_or(Look::Chip, |frame| Look::FramedChip(*frame))
    }
}

impl Held {
    fn scene(file: Staged) -> Self {
        let mut held = Self::new(file);
        held.image =
            thumbnail(&held.file.bytes).map_or(ImageState::Undrawable, ImageState::Encoded);
        held
    }
}

/// Runs `change` on every open ask in every window, the covered ones too,
/// and draws again those it says changed.
fn each_open(s: &mut App, mut change: impl FnMut(&mut Photos) -> bool) -> bool {
    let mut any = false;
    for window in s.windows.iter_mut() {
        Shown::apply(&mut window.dialog, |dialog| {
            let Some(Dialog::Ask(opened)) = dialog else {
                return false;
            };
            let changed = change(&mut opened.thread_photos);
            any |= changed;
            changed
        });
        if Shown::peek(&window.covered_dialogs).is_empty() {
            continue;
        }
        Shown::apply(&mut window.covered_dialogs, |covered| {
            let mut changed = false;
            for (dialog, _) in covered {
                if let Dialog::Ask(opened) = dialog {
                    changed |= change(&mut opened.thread_photos);
                }
            }
            any |= changed;
            changed
        });
    }
    any
}

/// The asks open in every window, the covered ones too.
fn open_asks(s: &App) -> impl Iterator<Item = &Opened> {
    s.windows.iter().flat_map(|window| {
        let covered = Shown::peek(&window.covered_dialogs);
        covered
            .iter()
            .map(|(dialog, _)| dialog)
            .chain(Shown::peek(&window.dialog).as_ref())
            .filter_map(|dialog| match dialog {
                Dialog::Ask(opened) => Some(&**opened),
                _ => None,
            })
    })
}

/// Moves the photos still on their way with a question on, and logs the
/// pictures drawn since. Returns whether an open ask changed.
pub(crate) fn poll(s: &mut App) -> bool {
    if open_asks(s).next().is_none() {
        return false;
    }
    let wake = s.poll_waker();
    let files = Shown::peek(&s.chat_files);
    let creatures = Shown::peek(&s.creatures);
    let decodes = &s.picture_decodes;
    let mut changed = false;
    for window in s.windows.iter_mut() {
        Shown::apply(&mut window.dialog, |dialog| {
            let Some(Dialog::Ask(opened)) = dialog else {
                return false;
            };
            let photos = &mut opened.thread_photos;
            for (id, timing) in &mut photos.timings {
                timing.poll_picture(decodes);
                if let Some(InStore::Picture { image, .. }) = files.by_artifact.get(id) {
                    timing.picture(decodes, image);
                }
            }
            photos.timings.retain(|_, timing| timing.waits());
            let mut moved = false;
            for held in &mut photos.pending {
                moved |= held.poll(creatures, wake.as_ref());
            }
            changed |= moved;
            moved
        });
    }
    changed
}

/// Takes the photos the threads name since they were sent from here, each
/// with its file and the copy already drawn for it. Returns also whether an
/// open ask changed.
pub(crate) fn take_settled(s: &mut App) -> (bool, Vec<(String, Staged, Option<Image>)>) {
    // The copies are drawn from the window's image cache, which its first
    // frame starts.
    if !Shown::peek(&s.creatures).can_load_picture()
        || !open_asks(s).any(|opened| !opened.thread_photos.settled.is_empty())
    {
        return (false, Vec::new());
    }
    let mut settled = Vec::new();
    each_open(s, |photos| {
        settled.append(&mut photos.settled);
        false
    });
    let creatures = Shown::peek(&s.creatures);
    let taken = settled
        .into_iter()
        .map(|(id, mut held)| {
            if matches!(held.image, ImageState::Encoded(_)) {
                held.poll(creatures, None);
            }
            let image = match held.image {
                ImageState::Made(image) => Some(image),
                _ => None,
            };
            (id, held.file, image)
        })
        .collect();
    (true, taken)
}

/// The photos on screen that this opening may still ask for, in every
/// window.
pub(crate) fn in_sight(s: &App) -> Vec<Wanted> {
    open_asks(s)
        .flat_map(|opened| {
            let photos = &opened.thread_photos;
            photos
                .sight
                .borrow()
                .iter()
                .filter(|(id, sight)| sight.visible && !photos.failed.contains(*id))
                .map(|(id, sight)| Wanted {
                    ask: opened.id.clone(),
                    artifact: id.clone(),
                    name: sight.name.clone(),
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The stored photos on screen in every window.
pub(crate) fn on_screen(s: &App) -> HashSet<String> {
    in_sight(s)
        .into_iter()
        .map(|photo| photo.artifact)
        .collect()
}

/// The reads of `begun`, photos on screen, have started.
pub(crate) fn reads_begun(s: &mut App, begun: &[String]) {
    if begun.is_empty() {
        return;
    }
    each_open(s, |photos| {
        for id in begun {
            if let Some(sight) = photos.sight.borrow().get(id) {
                // Asked for and woken for in one handler.
                let mut asked = ReadAsked::new(sight.visible_at);
                asked.woken(sight.visible_at);
                asked.sent(id, reader_time());
                photos
                    .timings
                    .entry(id.clone())
                    .or_insert_with(|| VisibleFile::new(id.clone(), sight.visible_at));
            }
        }
        false
    });
}

/// Hands what became of the files `came` names to the open asks that show
/// them. Returns whether one has something else to draw.
pub(crate) fn take_came(s: &mut App, came: Vec<(String, Came, Option<ReadSpan>)>) -> bool {
    let mut changed = false;
    for (id, came, span) in came {
        changed |= each_open(s, |photos| {
            if !photos.sight.borrow().contains_key(&id) {
                return false;
            }
            match &came {
                Came::Whole(file) => {
                    if let Some(timing) = photos.timings.get_mut(&id) {
                        timing.read = span;
                    }
                    photos.originals.insert(id.clone(), file.clone());
                    false
                }
                Came::Failed => {
                    photos.timings.remove(&id);
                    photos.failed.insert(id.clone())
                }
            }
        });
    }
    changed
}

/// What a photo's place shows.
enum Look<'a> {
    /// Its name and kind, for a file that is no picture.
    Chip,
    /// A frame of a fixed size, with the picture once it is there.
    Frame((f32, f32), Option<&'a Image>),
    /// A frame that was drawn waiting for a picture, with the chip in it, as
    /// the picture can't be shown.
    FramedChip((f32, f32)),
}

/// A row of stored photos, or the local originals while a question is on its way.
pub(super) fn stored_row(s: &InWindow, ask: &Ask, photos: &[Photo], scope: &str, width: f32) -> El {
    let Some(opened) = super::thread::drawn(s, s.id(), &ask.id) else {
        unreachable!("photos outside an ask")
    };
    let mine = &opened.thread_photos;
    let store = store::store(s);
    photo_row(width).children(photos.iter().enumerate().map(|(index, photo)| {
        let id = &photo.artifact_id;
        let name = rules::title(photo);
        let key = format!("ask-thread-photo-{scope}-{index}");
        // Read even when it isn't used, so the row is built again when the
        // picture comes or goes.
        let held = store.look(id);
        let pictured = rules::tile(photo.mime.as_deref(), Preview::Unheld) == Tile::Frame;
        let frame = || mine.frame(id, store.size(id).or(photo.pixels()));
        let look = match held {
            _ if !pictured => Look::Chip,
            Some(InStore::Picture { image, .. }) => Look::Frame(frame(), Some(image)),
            Some(InStore::Other { .. }) => mine.without_picture(id),
            _ if mine.failed.contains(id) => mine.without_picture(id),
            _ => Look::Frame(frame(), None),
        };
        let kind = match held {
            Some(InStore::Other { mime: Some(mime) }) => artifacts::kind_for("file", mime, name),
            _ => kind(photo),
        };
        let waits = matches!(look, Look::Frame(_, None));
        let framed = matches!(look, Look::Frame(..));
        let control = tile(s, &key, (name, kind), look);
        let control = opens(control, &key, name, {
            let (id, stored) = (id.clone(), rules::stored(ask, photo));
            move |s, tx| {
                let original = match &*s.windows.get(tx.window_key()).dialog {
                    Some(Dialog::Ask(opened)) => opened.thread_photos.originals.get(&id).cloned(),
                    _ => None,
                };
                match original {
                    Some(file) => super::super::document::open_held_artifact(
                        s,
                        document(&file),
                        id.clone(),
                        tx,
                    ),
                    None => super::super::document::open(s, stored.clone(), Some(tx)),
                }
            }
        });
        if !framed {
            return control;
        }
        let sight = mine.sight.clone();
        let (id, name) = (id.clone(), name.to_owned());
        control.on_visible_any(move |visible, tx| {
            tx.live_only();
            match sight.borrow_mut().entry(id.clone()) {
                Entry::Occupied(mut held) => held.get_mut().visible = visible,
                Entry::Vacant(slot) if visible => {
                    slot.insert(Sight {
                        name: name.clone(),
                        visible_at: reader_time(),
                        visible,
                    });
                }
                Entry::Vacant(_) => return,
            }
            if visible && waits {
                // The read starts from the poll, which this frame runs once
                // more for it.
                tx.request_poll();
            }
        })
    }))
}

pub(super) fn pending_row(s: &App, opened: &Opened, width: f32) -> Option<El> {
    let pending = &opened.thread_photos.pending;
    (!pending.is_empty()).then(|| {
        photo_row(width).children(pending.iter().enumerate().map(|(index, held)| {
            let name = &held.file.name;
            let look = match &held.image {
                _ if !store::drawable(&held.file.mime) => Look::Chip,
                ImageState::Made(image) => Look::Frame(rules::frame_size(held.pixels), Some(image)),
                _ => Look::Frame(rules::frame_size(held.pixels), None),
            };
            let key = format!("ask-thread-photo-pending-{index}");
            let file = document(&held.file);
            opens(
                tile(s, &key, (name, held.kind(name)), look),
                &key,
                name,
                move |s, tx| super::super::document::open(s, file.clone(), Some(tx)),
            )
        }))
    })
}

fn document(file: &Staged) -> Document {
    Document::Held {
        known: None,
        name: file.name.clone(),
        mime: file.mime.clone(),
        bytes: file.bytes.clone(),
    }
}

fn photo_row(width: f32) -> El {
    row()
        .max_w(width)
        .min_w(0.)
        .shrink()
        .center_y()
        .gap(GAP)
        .flex_wrap()
}

/// What kind of file a stored attachment is, from its type or, without one,
/// its title, as an artifact's kind is decided. An agent's entry can carry a
/// document as well as a picture.
fn kind(photo: &Photo) -> Kind {
    artifacts::kind_for(
        "file",
        photo.mime.as_deref().unwrap_or_default(),
        rules::title(photo),
    )
}

fn tile(s: &App, key: &str, (name, kind): (&str, Kind), look: Look<'_>) -> El {
    let p = &s.palette;
    let chip = || {
        super::parts::file_chip(kind, format!("{key}-tile"), p)
            .min_w(0.)
            .shrink()
            .child(
                label(name.to_owned(), 12., REGULAR, p.ink_2)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            )
    };
    let frame = |(w, h): (f32, f32)| {
        row()
            .size(w, h)
            .min_w(w)
            .center()
            .radius(RADIUS)
            .clip_rounded(RADIUS)
            .fill(p.sheet_2)
            .border(BORDER, p.rule)
            .border_layout()
    };
    match look {
        Look::Chip => chip(),
        Look::FramedChip(size) => {
            let inside = if size.0 >= CHIP_ROOM.0 && size.1 >= CHIP_ROOM.1 {
                chip().max_w(size.0 - 2. * GAP)
            } else {
                crate::ui::icon(&crate::icons::IMAGE_OFF, 16., p.ink_3)
            };
            frame(size).child(inside)
        }
        Look::Frame((w, h), image) => frame((w, h)).children(image.map(|image| {
            // A line of words fits under the mark in a frame this wide.
            let line = w >= 160.;
            crate::pictures::cannot_show(&s.picture_decodes, image, None, "an ask's photo", line, p)
                .unwrap_or_else(|| {
                    let tile = el()
                        .key(format!("{key}-picture"))
                        .size(w - 2. * BORDER, h - 2. * BORDER)
                        .radius(IMAGE_RADIUS)
                        .clip_rounded(IMAGE_RADIUS)
                        .a11y_hidden();
                    if s.picture_decodes.ready(image) {
                        tile.pixels_fit(image.pixels(), SurfaceFit::Fit)
                    } else {
                        tile
                    }
                })
        })),
    }
}

fn opens(
    tile: El,
    key: &str,
    name: &str,
    open: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    pressable(
        tile.key(key.to_owned())
            .role("button")
            .label(format!("Open {name}"))
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer),
        move |s: &mut App, tx: &mut Tx| {
            super::thread::remember(s, tx);
            open(s, tx);
        },
    )
}

#[cfg(test)]
tests_in! { ask_dialog:
    #[path = "thread_photo_tests.rs"]
    mod tests;
}

#[cfg(test)]
tests_in! { ask_dialog:
    #[path = "pictures_in_place_tests.rs"]
    mod in_place_tests;
}
