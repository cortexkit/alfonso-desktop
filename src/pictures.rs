//! How the app loads a picture it holds as encoded bytes: at the size its
//! frame shows it, so a picture of any size decodes and uploads only what
//! the frame needs, and what a frame says when one can't be shown.
//!
//! Rune decodes a picture whole only up to [`FULL_SIDE`] pixels a side; a
//! larger one fails to load and would leave its frame empty. Scaled to a
//! frame, Rune takes sources up to [`SOURCE_SIDE`]: it decodes a JPEG at
//! 1/2, 1/4 or 1/8 of its size where that still fills the frame, streams a
//! PNG's rows into its resampler, and keeps the colour profile and the
//! camera's orientation either way.

use std::{cell::RefCell, collections::HashMap, sync::Arc};

use crate::ui::scale::{self, S6};
use rune::image::ImageLimits;
use rune::{Image, ImageCache, ImageId, Tracked};

use crate::state::WindowId;

/// The largest side Rune decodes a picture whole at; one larger fails to
/// load, and a preview of it is made instead.
pub(crate) const FULL_SIDE: u32 = 8192;
/// The largest side of a picture shown at all, scaled to its frame.
pub(crate) const SOURCE_SIDE: u32 = alfonso_core::attachments::LARGEST_SIDE;
/// The most pixels such a picture may have: 16 times a whole load's.
pub(crate) const SOURCE_PIXELS: u64 = alfonso_core::attachments::MOST_PIXELS;
/// The most memory decoding such a picture may take where its format can't
/// be scaled as it decodes (an interlaced PNG, a WebP, a progressive JPEG):
/// a 16384 by 16384 picture's pixels.
pub(crate) const SOURCE_BYTES: u64 = 1 << 30;

/// The sides, in device pixels, a preview is made at: the frame's longer
/// side rounded up to the next, so a frame resized a little keeps its
/// preview and a much larger one gets a sharper one.
const STEPS: [u32; 10] = [256, 512, 768, 1024, 1536, 2048, 3072, 4096, 6144, FULL_SIDE];

/// The budget of a scaled load: sources up to [`SOURCE_SIDE`] a side.
pub(crate) fn limits() -> ImageLimits {
    ImageLimits::new()
        .with_max_source_side(SOURCE_SIDE)
        .with_max_source_pixels(SOURCE_PIXELS)
        .with_max_source_alloc(SOURCE_BYTES)
}

/// The picture's width and height as its header gives them, without
/// decoding it; none for one the app can't read the header of, such as an
/// SVG.
pub(crate) fn header(bytes: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

/// The side, in device pixels, of the square a preview fits: the frame's
/// longer side, `longer` points, at `scale` device pixels a point, rounded
/// up to one of [`STEPS`].
pub(crate) fn box_side(longer: f32, scale: f32) -> u32 {
    let wanted = (longer * scale).ceil();
    STEPS
        .into_iter()
        .find(|step| *step as f32 >= wanted)
        .unwrap_or(FULL_SIDE)
}

/// Whether `bytes` may hold an animation: a GIF, a WebP, or a PNG with an
/// animation chunk (an APNG). Only a whole load plays one.
fn may_move(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"GIF8") || bytes.get(8..12) == Some(b"WEBP") {
        return true;
    }
    // An APNG names its animation before its first image data.
    bytes.starts_with(b"\x89PNG")
        && bytes
            .windows(4)
            .take_while(|chunk| *chunk != b"IDAT")
            .any(|chunk| chunk == b"acTL")
}

/// The picture of `bytes` for a frame whose longer side takes `side` device
/// pixels: decoded whole when it is no larger than that, or when it may
/// move and Rune can decode it whole, and otherwise scaled down on Rune's
/// decoders to fit a `side` square.
pub(crate) fn preview(cache: &ImageCache, bytes: Arc<[u8]>, side: u32) -> Image {
    let whole = header(&bytes).is_none_or(|(w, h)| {
        let longer = w.max(h);
        longer <= side || (longer <= FULL_SIDE && may_move(&bytes))
    });
    if whole {
        cache.load(bytes)
    } else {
        cache.load_scaled_with_limits(bytes, side as f32, 1., limits())
    }
}

/// Why a picture that failed to decode can't be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// Larger than the app shows at all, even scaled down.
    TooLarge,
    /// Its file isn't an image the app can read.
    Unreadable,
}

/// Why the picture of `bytes`, when the caller holds them, failed to
/// decode, with `error`, Rune's word for it.
pub(crate) fn failure(bytes: Option<&[u8]>, error: &str) -> Failure {
    let past = bytes.and_then(header).is_some_and(|(w, h)| {
        w.max(h) > SOURCE_SIDE || u64::from(w) * u64::from(h) > SOURCE_PIXELS
    });
    if past || error.contains("budget") || error.contains("limit") {
        Failure::TooLarge
    } else {
        Failure::Unreadable
    }
}

/// Logs, for the picture of `bytes` shown at `place`, why it can't be
/// shown: its size, the limits it passed, and Rune's `error`.
fn log_failure(place: &str, bytes: Option<&[u8]>, error: &str, failure: Failure) {
    let size = bytes.and_then(header).map_or_else(
        || "of unknown size".to_owned(),
        |(w, h)| format!("{w} x {h}"),
    );
    let length = bytes.map_or_else(|| "unknown".to_owned(), |bytes| bytes.len().to_string());
    alfonso_core::log_line!(
        "picture: {place}: a picture {size}, {length} bytes, can't be shown ({failure:?}, at most {SOURCE_SIDE} pixels a side and {SOURCE_PIXELS} pixels): {error}",
    );
}

thread_local! {
    /// The pictures whose failure to decode has been logged, so each is
    /// logged once however often its frame is drawn.
    static LOGGED: std::cell::RefCell<std::collections::HashSet<[u8; 32]>> =
        std::cell::RefCell::default();
}

/// A kept build must not draw a pending pixel handle: Rune can change its
/// size and generation between the poll and the next build. Once a build
/// has seen an image pending, only a poll can publish that image's result.
#[derive(Default)]
pub(crate) struct Decodes {
    pending: RefCell<HashMap<ImageId, Pending>>,
    failed: RefCell<HashMap<ImageId, Image>>,
    /// Rune's cache holds images weakly. A draw that loads an image itself
    /// needs it held until its window builds again and takes the pixels.
    handoff: RefCell<Vec<(Image, Vec<WindowId>)>>,
}

struct Pending {
    image: Image,
    ready: Tracked<()>,
    windows: Vec<WindowId>,
}

impl Decodes {
    pub(crate) fn published(&self, image: &Image) -> bool {
        !self.pending.borrow().contains_key(&image.id()) && image.is_ready()
    }

    pub(crate) fn ready(&self, image: &Image) -> bool {
        self.observe(image, None)
    }

    /// Like `ready`, for a build that has no other holder for its image.
    pub(crate) fn ready_in(&self, image: &Image, window: WindowId) -> bool {
        self.observe(image, Some(window))
    }

    fn observe(&self, image: &Image, window: Option<WindowId>) -> bool {
        use std::collections::hash_map::Entry;

        let mut pending = self.pending.borrow_mut();
        let held = match pending.entry(image.id()) {
            Entry::Occupied(held) => held.into_mut(),
            Entry::Vacant(_) if image.is_ready() => return true,
            Entry::Vacant(place) => place.insert(Pending {
                image: image.clone(),
                ready: Tracked::new(()),
                windows: Vec::new(),
            }),
        };
        if let Some(window) = window
            && !held.windows.contains(&window)
        {
            held.windows.push(window);
        }
        Tracked::token(&held.ready).record();
        false
    }

    /// Publishes finished decodes and invalidates only the builds that saw
    /// them pending. Keep failures in Rune's cache so they don't decode again.
    pub(crate) fn settle(&mut self) -> bool {
        let failed = self.failed.get_mut();
        let handoff = self.handoff.get_mut();
        let mut any = false;
        self.pending.get_mut().retain(|id, held| {
            if !held.image.is_ready() {
                return true;
            }
            if held.image.error().is_some() {
                failed.insert(*id, held.image.clone());
            } else if !held.windows.is_empty() {
                handoff.push((held.image.clone(), std::mem::take(&mut held.windows)));
            }
            Tracked::touch(&held.ready);
            any = true;
            false
        });
        any
    }

    fn release_drawn(&self, s: &crate::state::App, window: WindowId) {
        self.handoff.borrow_mut().retain_mut(|(_, windows)| {
            windows.retain(|id| *id != window && s.windows.has(*id));
            !windows.is_empty()
        });
    }
}

/// Why `image` can't be shown, once its decode has settled,
/// logged the first time for it ([`log_failure`]) as shown at `place`, with
/// its size from `bytes` when the caller holds them. None while it hasn't
/// failed, or the failure has not been recorded yet.
pub(crate) fn failed(
    decodes: &Decodes,
    image: &Image,
    bytes: Option<&[u8]>,
    place: &str,
) -> Option<Failure> {
    if !decodes.ready(image) {
        return None;
    }
    let error = image.error()?.to_string();
    decodes
        .failed
        .borrow_mut()
        .entry(image.id())
        .or_insert_with(|| image.clone());
    let failure = failure(bytes, &error);
    if LOGGED.with_borrow_mut(|logged| logged.insert(image.id())) {
        log_failure(place, bytes, &error, failure);
    }
    Some(failure)
}

/// In place of `image` once it has failed to decode, filling the frame the
/// caller gives it: the picture-off icon in the muted ink, centred, which
/// says [`PICTURE_CANT_SHOW`] to a screen reader and as its tooltip, with
/// those words under it where `line` says a line fits. Logged once
/// ([`failed`]). None while the failure isn't visible to the build.
///
/// [`PICTURE_CANT_SHOW`]: alfonso_core::panes::reader::PICTURE_CANT_SHOW
pub(crate) fn cannot_show(
    decodes: &Decodes,
    image: &Image,
    bytes: Option<&[u8]>,
    place: &str,
    line: bool,
    p: &crate::palette::Palette,
) -> Option<rune::El> {
    use alfonso_core::panes::reader::PICTURE_CANT_SHOW;
    failed(decodes, image, bytes, place)?;
    Some(cannot(PICTURE_CANT_SHOW, line, p))
}

/// The mark [`cannot_show`] draws, saying `why`: also for a picture that
/// never came, so that its frame stays.
pub(crate) fn cannot(why: &'static str, line: bool, p: &crate::palette::Palette) -> rune::El {
    let words = line.then(|| {
        rune::text(format!("{}.", why.trim_end_matches('.')))
            .font(scale::TEXT)
            .color(p.ink_3)
            .wrap()
    });
    rune::col()
        .key("picture-cannot-show")
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .gap(S6)
        .role("img")
        .label(why)
        .help(why)
        .child(crate::ui::icon(&crate::icons::IMAGE_OFF, 20., p.ink_3))
        .children(words)
}

#[cfg(test)]
#[path = "pictures_tests.rs"]
mod tests;

/// At most this many bytes of pictures decoded at their full size are
/// kept, for zooming in past a preview's sharpness: a 3440 by 15850
/// screenshot takes 218 MB, and the next zoom of the same picture, or of
/// one beside it, then takes no second decode. The one being shown is kept
/// whatever it takes.
pub(crate) const FULL_BYTES: usize = 256 << 20;
/// The side of the square tiles a picture larger than [`FULL_SIDE`] is cut
/// into, as zoom shows its parts: four fill one of Rune's 1024-pixel atlas
/// pages.
pub(crate) const TILE: u32 = 512;

/// A picture decoded at its full size, for zoom.
#[derive(Clone)]
pub(crate) enum Full {
    /// No larger than [`FULL_SIDE`] a side: decoded whole by Rune.
    Whole(Image),
    /// Larger: decoded to pixels on a thread of its own, and cut into
    /// tiles ([`TILE`]) as it shows. Empty until it has decoded.
    Tiled(Arc<std::sync::OnceLock<Result<rune::image::FullRgba, String>>>),
}

impl Full {
    /// What its decoded pixels take, or are about to.
    fn bytes(&self, estimate: usize) -> usize {
        match self {
            Full::Whole(image) if image.is_ready() => image.decoded_bytes(),
            Full::Tiled(done) => done
                .get()
                .and_then(|done| done.as_ref().ok())
                .map_or(estimate, |full| full.rgba.len()),
            Full::Whole(_) => estimate,
        }
    }
}

struct FullHeld {
    /// Where the encoded bytes sit and how many there are: the dialog that
    /// shows a picture holds its bytes while it shows.
    bytes: (usize, usize),
    full: Full,
    estimate: usize,
    used: std::time::Instant,
}

/// The pictures decoded at their full size, least recently shown first,
/// within [`FULL_BYTES`], each let go a minute after it last showed.
#[derive(Default)]
pub(crate) struct FullPictures {
    held: std::cell::RefCell<Vec<FullHeld>>,
}

impl FullPictures {
    /// The picture of `bytes` at its full size, shown at `now`: kept, or
    /// asked of `cache`, or of a thread of its own past [`FULL_SIDE`],
    /// which calls `wake` when it is done.
    pub(crate) fn get(
        &self,
        bytes: &Arc<[u8]>,
        cache: &ImageCache,
        wake: &rune::Waker,
        now: std::time::Instant,
    ) -> Full {
        let mut held = self.held.borrow_mut();
        let identity = (bytes.as_ptr() as usize, bytes.len());
        if let Some(at) = held.iter().position(|kept| kept.bytes == identity) {
            let mut kept = held.remove(at);
            kept.used = now;
            let full = kept.full.clone();
            held.push(kept);
            return full;
        }
        let (w, h) = header(bytes).unwrap_or((0, 0));
        let full = if w.max(h) <= FULL_SIDE {
            Full::Whole(cache.load(bytes.clone()))
        } else {
            let done = Arc::new(std::sync::OnceLock::new());
            let (into, bytes, wake) = (done.clone(), bytes.clone(), wake.clone());
            let decode = move || {
                let decoded = rune::image::decode_full_rgba(&bytes, limits())
                    .map_err(|error| error.to_string());
                into.set(decoded).ok();
                wake();
            };
            if std::thread::Builder::new()
                .name("picture-full-size".into())
                .spawn(decode)
                .is_err()
            {
                done.set(Err("no thread could start to decode it".into()))
                    .ok();
            }
            Full::Tiled(done)
        };
        held.push(FullHeld {
            bytes: identity,
            full: full.clone(),
            estimate: w as usize * h as usize * 4,
            used: now,
        });
        full
    }

    /// Lets go of the pictures not shown for [`KEEP_FOR`], then of the
    /// least recently shown until the rest are within [`FULL_BYTES`]; the
    /// one shown last stays whatever it takes, and a view zoomed in holds
    /// its own while it shows. Returns how long until the next is due to
    /// go.
    pub(crate) fn keep(&self, now: std::time::Instant) -> Option<std::time::Duration> {
        let mut held = self.held.borrow_mut();
        if held.is_empty() {
            return None;
        }
        held.retain(|kept| now.saturating_duration_since(kept.used) < KEEP_FOR);
        while held.len() > 1
            && held
                .iter()
                .map(|kept| kept.full.bytes(kept.estimate))
                .sum::<usize>()
                > FULL_BYTES
        {
            held.remove(0);
        }
        held.iter()
            .map(|kept| KEEP_FOR.saturating_sub(now.saturating_duration_since(kept.used)))
            .min()
    }

    /// How many pictures are kept at full size.
    #[cfg(test)]
    pub(crate) fn count(&self) -> usize {
        self.held.borrow().len()
    }
}

/// The window's frame has drawn: each reader and file viewer whose picture
/// a poll saw decoded logs its open as drawn now, so its timing line ends
/// at the frame that drew it.
pub(crate) fn frame_drawn(rt: &rune::Runtime<crate::state::App>) {
    let s = &rt.state;
    if let Some(window) = s.windows.id(rt.window_key()) {
        crate::panes::reader::frame_drawn(s, window);
        crate::panes::document::frame_drawn(s, window);
        s.picture_decodes.release_drawn(s, window);
    }
}

/// A picture at full size no picture view has shown for this long is let
/// go, as the reader's previews are.
pub(crate) const KEEP_FOR: std::time::Duration = std::time::Duration::from_secs(60);

/// Lets go of the pictures at full size no view has shown for a while, or
/// past [`FULL_BYTES`], and asks for the poll that lets go of the next.
pub(crate) fn keep_full(s: &crate::state::App, tx: &mut rune::Tx) {
    let creatures = crate::shown::Shown::peek(&s.creatures);
    let now = crate::source::reader_reads::reader_time();
    if let Some(due) = creatures.keep_full(now) {
        tx.wake_after(due);
    }
}

/// The tiles of `full`, `width` by `height` pixels, that a view shows: its
/// visible part, `seen` (left, top, right, bottom in the picture's own
/// pixels), and one tile round it, by column and row.
pub(crate) fn tiles_in_view(width: u32, height: u32, seen: [f32; 4]) -> Vec<(u32, u32)> {
    let columns = width.div_ceil(TILE);
    let rows = height.div_ceil(TILE);
    if columns == 0 || rows == 0 {
        return Vec::new();
    }
    let index = |at: f32, count: u32| ((at.max(0.) / TILE as f32) as u32).min(count - 1);
    let (left, top) = (index(seen[0], columns), index(seen[1], rows));
    let (right, bottom) = (index(seen[2], columns), index(seen[3], rows));
    let mut tiles = Vec::new();
    for row in top.saturating_sub(1)..=(bottom + 1).min(rows - 1) {
        for column in left.saturating_sub(1)..=(right + 1).min(columns - 1) {
            tiles.push((column, row));
        }
    }
    tiles
}

/// The tile at `column` and `row` of `full`, as a picture on `cache`, with
/// where it sits in the picture: left, top, width and height in pixels.
pub(crate) fn tile(
    cache: &ImageCache,
    full: &rune::image::FullRgba,
    (column, row): (u32, u32),
) -> (Image, [u32; 4]) {
    let (left, top) = (column * TILE, row * TILE);
    let width = TILE.min(full.width - left);
    let height = TILE.min(full.height - top);
    let stride = full.width as usize * 4;
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for y in top..top + height {
        let start = y as usize * stride + left as usize * 4;
        pixels.extend_from_slice(&full.rgba[start..start + width as usize * 4]);
    }
    let image = cache.rgba_in_gamut(width, height, pixels, full.gamut);
    (image, [left, top, width, height])
}
