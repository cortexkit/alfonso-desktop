//! The pictures the artifacts reader decodes: the one in sight and the last
//! few before it, so going back to a file shows its picture at once. They
//! are kept within a bound on their decoded memory, and only for a while
//! after no reader in any window shows them.
//!
//! And, for the reader's timing log, when each picture's decode was asked
//! for, when Rune's image decoders reached it and when it finished
//! ([`DecodeClock`]).

use std::cell::RefCell;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use alfonso_core::panes::reader_timing::DecodeSpan;
use rune::{Image, ImageCache, Pixels, Tracked, Waker};

/// At most this many pictures are kept: one picked, and those beside it
/// read ahead ([`alfonso_core::panes::reader::AHEAD`] either side), those
/// in sight among them...
pub(crate) const KEEP_PICTURES: usize = 5;
/// ...holding at most this many bytes of decoded pixels together, their
/// smaller copies included. A picture is made to fit the reader's column
/// ([`crate::pictures::preview`]): a screenshot in a 1280-pixel-wide
/// column takes about 9 MB, one made 2560 by 1600 about 21 MB. The
/// pictures in sight are held whatever they take: only those out of sight
/// are let go to stay within the bounds. Pictures at their full size, for
/// zoom, are kept apart ([`crate::pictures::FULL_BYTES`]).
pub(crate) const KEEP_BYTES: usize = 64 << 20;
/// A picture no reader in any window has shown for this long is let go.
pub(crate) const KEEP_FOR: Duration = Duration::from_secs(60);
/// At most this many of the reader's pictures decode at once while it
/// decodes ahead, so the one picked next never waits long for a decoder.
pub(crate) const AHEAD_DECODES: usize = 2;

/// The reader's decoded pictures, least recently shown first, and the
/// clock that stamps their decodes.
#[derive(Default)]
pub(crate) struct Pictures {
    held: RefCell<Vec<Held>>,
    clock: DecodeClock,
}

struct Held {
    artifact: String,
    /// Where the encoded bytes it was decoded from sit, and how many there
    /// are. A file read again arrives as new bytes, which decode afresh.
    bytes: (usize, usize),
    picture: Image,
    /// The side of the square it was decoded to fit
    /// ([`crate::pictures::preview`]).
    side: u32,
    /// What its decoded pixels take, from the size its header gives,
    /// before it has decoded.
    estimate: usize,
    watch: Arc<Watch>,
    /// When a reader in some window last showed it.
    shown: Instant,
    /// A sharper preview for a frame that grew, decoding; the poll puts it
    /// in this one's place once it has decoded.
    sharper: Option<(Image, Arc<Watch>, u32)>,
    /// Only readers drawing this preview need to rebuild when it is replaced.
    replaced: Tracked<()>,
}

fn identity(bytes: &[u8]) -> (usize, usize) {
    (bytes.as_ptr() as usize, bytes.len())
}

/// What the picture encoded as `bytes` takes decoded to fit a `side`
/// square, with its smaller copies, by the size its header gives; nothing
/// for one whose header the app can't read, such as an SVG's.
fn estimate(bytes: &[u8], side: u32) -> usize {
    crate::pictures::header(bytes).map_or(0, |(w, h)| {
        let fit = f64::from(side) / f64::from(w.max(h).max(1));
        let (w, h) = if fit < 1. {
            ((f64::from(w) * fit) as usize, (f64::from(h) * fit) as usize)
        } else {
            (w as usize, h as usize)
        };
        w * h * 4 * 4 / 3
    })
}

/// Whether a picture read ahead may start decoding: never while a picture
/// in sight still decodes, so that one goes first; while fewer than
/// [`AHEAD_DECODES`] of the reader's pictures decode; and only while the
/// pictures in sight and read ahead (`kept` of them, `bytes` with the new
/// one's) stay within the bounds.
fn may_decode_ahead(sight_decoding: bool, decoding: usize, kept: usize, bytes: usize) -> bool {
    !sight_decoding && decoding < AHEAD_DECODES && kept < KEEP_PICTURES && bytes <= KEEP_BYTES
}

impl Held {
    /// What its decoded pixels take, or are about to.
    fn bytes(&self) -> usize {
        if self.picture.is_ready() {
            self.picture.decoded_bytes()
        } else {
            self.estimate
        }
    }
}

impl Pictures {
    pub(crate) fn clock(&self) -> &DecodeClock {
        &self.clock
    }

    /// Whether any picture is kept.
    pub(crate) fn holds_any(&self) -> bool {
        !self.held.borrow().is_empty()
    }

    /// The picture of `artifact` from `bytes` for a frame whose longer side
    /// takes `side` device pixels, shown at `now`, with the stamps of its
    /// decode: the one kept, or a new decode on `cache`, which `wait` waits
    /// for. A kept picture made for a smaller frame stays shown while a
    /// sharper one decodes ([`Pictures::keep`] puts it in place).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn picture(
        &self,
        artifact: &str,
        bytes: &[u8],
        side: u32,
        cache: &ImageCache,
        wait: bool,
        now: Instant,
    ) -> (Image, Arc<Watch>) {
        let mut held = self.held.borrow_mut();
        let identity = identity(bytes);
        // A kept picture of older bytes of the same file shows no more.
        held.retain(|kept| kept.artifact != artifact || kept.bytes == identity);
        if let Some(at) = held.iter().position(|kept| kept.artifact == artifact) {
            let mut kept = held.remove(at);
            kept.shown = now;
            let sharper = kept
                .sharper
                .as_ref()
                .map_or(kept.side, |(_, _, side)| *side);
            if side > sharper && !self.whole(bytes, kept.side) {
                let (picture, watch) = self.clock.load(cache, Arc::from(bytes), side, now);
                if wait {
                    picture.wait().ok();
                }
                kept.sharper = Some((picture, watch, side));
            }
            Tracked::token(&kept.replaced).record();
            let found = (kept.picture.clone(), kept.watch.clone());
            held.push(kept);
            return found;
        }
        let (picture, watch) = self.clock.load(cache, Arc::from(bytes), side, now);
        if wait {
            picture.wait().ok();
        }
        let replaced = Tracked::new(());
        Tracked::token(&replaced).record();
        held.push(Held {
            artifact: artifact.to_owned(),
            bytes: identity,
            picture: picture.clone(),
            side,
            estimate: estimate(bytes, side),
            watch: watch.clone(),
            shown: now,
            sharper: None,
            replaced,
        });
        (picture, watch)
    }

    /// Whether a picture of `bytes` made to fit a `side` square is the
    /// whole picture, which no larger frame makes sharper.
    fn whole(&self, bytes: &[u8], side: u32) -> bool {
        crate::pictures::header(bytes).is_some_and(|(w, h)| w.max(h) <= side)
    }

    /// Decodes the picture of `artifact` from `bytes`, read ahead of a
    /// reader showing it in a frame whose longer side takes `side` device
    /// pixels, unless it is kept already or may not start yet
    /// ([`may_decode_ahead`]): `wanted` names the files the readers show
    /// (`in_sight`) and those read ahead before this one. Returns whether
    /// it is kept or decoding now, so the next may be looked at.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ahead(
        &self,
        artifact: &str,
        bytes: &[u8],
        side: u32,
        cache: &ImageCache,
        wait: bool,
        now: Instant,
        in_sight: &[String],
        wanted: &[String],
    ) -> bool {
        {
            let held = self.held.borrow();
            let identity = identity(bytes);
            if held
                .iter()
                .any(|kept| kept.artifact == artifact && kept.bytes == identity)
            {
                return true;
            }
            let sight_decoding = held
                .iter()
                .any(|kept| in_sight.contains(&kept.artifact) && !kept.picture.is_ready());
            let decoding = held.iter().filter(|kept| !kept.picture.is_ready()).count();
            let kept: Vec<&Held> = held
                .iter()
                .filter(|kept| wanted.contains(&kept.artifact))
                .collect();
            let bytes = kept.iter().map(|kept| kept.bytes()).sum::<usize>() + estimate(bytes, side);
            if !may_decode_ahead(sight_decoding, decoding, kept.len(), bytes) {
                return false;
            }
        }
        self.picture(artifact, bytes, side, cache, wait, now);
        true
    }

    /// Replaces previews with sharper ones once they decode. A reader that
    /// drew the old preview has to build again to pick up the new handle.
    pub(crate) fn settle(&self) -> bool {
        let mut changed = false;
        for kept in self.held.borrow_mut().iter_mut() {
            if kept
                .sharper
                .as_ref()
                .is_some_and(|(picture, _, _)| picture.is_ready())
            {
                let (picture, watch, side) = kept.sharper.take().unwrap();
                // One that failed leaves the smaller one shown.
                if picture.error().is_none() {
                    (kept.picture, kept.watch, kept.side) = (picture, watch, side);
                    kept.estimate = kept.picture.decoded_bytes();
                    Tracked::touch(&kept.replaced);
                    changed = true;
                }
            }
        }
        changed
    }

    /// Marks the pictures of `wanted`, the files the readers in every
    /// window show and those read ahead of them, as shown at `now`, and
    /// lets go of those no reader has shown for [`KEEP_FOR`], then of the
    /// least recently shown until the rest are within [`KEEP_PICTURES`] and
    /// [`KEEP_BYTES`]. Returns how long until the next of those not wanted
    /// is due to go.
    pub(crate) fn keep(&self, wanted: &[String], now: Instant) -> Option<Duration> {
        let mut held = self.held.borrow_mut();
        let shows = |kept: &Held| wanted.contains(&kept.artifact);
        for kept in held.iter_mut().filter(|kept| shows(kept)) {
            kept.shown = now;
        }
        held.retain(|kept| now.saturating_duration_since(kept.shown) < KEEP_FOR);
        held.sort_by_key(|kept| kept.shown);
        loop {
            let bytes: usize = held.iter().map(Held::bytes).sum();
            if held.len() <= KEEP_PICTURES && bytes <= KEEP_BYTES {
                break;
            }
            let Some(oldest) = held.iter().position(|kept| !shows(kept)) else {
                break;
            };
            held.remove(oldest);
        }
        held.iter()
            .filter(|kept| !shows(kept))
            .map(|kept| KEEP_FOR.saturating_sub(now.saturating_duration_since(kept.shown)))
            .min()
    }

    /// The artifacts whose pictures are kept, least recently shown first.
    #[cfg(test)]
    pub(crate) fn kept(&self) -> Vec<String> {
        self.held
            .borrow()
            .iter()
            .map(|kept| kept.artifact.clone())
            .collect()
    }

    /// The stamps of the decode of the kept picture of `artifact`.
    #[cfg(test)]
    pub(crate) fn span_of(&self, artifact: &str) -> Option<DecodeSpan> {
        self.held
            .borrow()
            .iter()
            .find(|kept| kept.artifact == artifact)
            .map(|kept| kept.watch.span())
    }

    #[cfg(test)]
    pub(crate) fn watch_of(&self, artifact: &str) -> Option<Arc<Watch>> {
        self.held
            .borrow()
            .iter()
            .find(|kept| kept.artifact == artifact)
            .map(|kept| kept.watch.clone())
    }

    /// Whether the picture of `artifact` is kept and has decoded.
    #[cfg(test)]
    pub(crate) fn decoded(&self, artifact: &str) -> bool {
        self.held
            .borrow()
            .iter()
            .any(|kept| kept.artifact == artifact && kept.picture.is_ready())
    }

    /// The size the kept picture of `artifact` decoded at, once it has.
    #[cfg(test)]
    pub(crate) fn size_of(&self, artifact: &str) -> Option<[u32; 2]> {
        self.held
            .borrow()
            .iter()
            .find(|kept| kept.artifact == artifact)
            .and_then(|kept| kept.picture.size())
    }

    /// The bytes of decoded pixels the kept pictures hold together.
    #[cfg(test)]
    pub(crate) fn kept_bytes(&self) -> usize {
        self.held
            .borrow()
            .iter()
            .map(|kept| kept.picture.decoded_bytes())
            .sum()
    }
}

/// When Rune's image decoders reached each picture the reader asked for,
/// and when it finished. Rune says neither: its cache only calls its waker
/// each time any image finishes. So each picture is asked for just after a
/// tiny probe image of its own, and since the decoders take images in the
/// order they were asked for, the probe finishing says they have reached
/// the picture. The waker the cache calls ([`DecodeClock::waker`]) looks
/// at every picture still watched, on the decoder's thread, as soon as an
/// image finishes; each poll looks again ([`DecodeClock::polled`]).
#[derive(Clone, Default)]
pub(crate) struct DecodeClock(Arc<Mutex<Vec<Weak<Watch>>>>);

/// One picture's decode, as far as it has been seen.
pub(crate) struct Watch(Mutex<Watched>, #[cfg(test)] std::sync::Condvar);

struct Watched {
    span: DecodeSpan,
    /// The probe, until it has finished.
    probe: Option<Pixels>,
    /// The picture, until it has finished.
    picture: Option<Image>,
}

/// A probe's side: larger than the 64 by 64 pixels Rune finishes on the
/// calling thread, so it waits in the decoders' queue as a picture does.
const PROBE: u32 = 65;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl DecodeClock {
    /// `wake`, the window's waker for its image cache, which first stamps
    /// what has finished.
    pub(crate) fn waker(&self, wake: Waker) -> Waker {
        let clock = self.clone();
        Arc::new(move || {
            clock.look(Instant::now(), false);
            wake();
        })
    }

    /// Asks `cache` at `asked` to decode `bytes` to fit a `side` square
    /// ([`crate::pictures::preview`]), just behind a probe, and watches
    /// both. A picture another handle still holds comes back decoded, at
    /// once.
    pub(crate) fn load(
        &self,
        cache: &ImageCache,
        bytes: Arc<[u8]>,
        side: u32,
        asked: Instant,
    ) -> (Image, Arc<Watch>) {
        // The probe is watched before it is queued: it finishes in
        // microseconds, maybe before this returns.
        let probe = Pixels::new();
        let watch = Arc::new(Watch(
            Mutex::new(Watched {
                span: DecodeSpan::new(asked),
                probe: Some(probe.clone()),
                picture: None,
            }),
            #[cfg(test)]
            std::sync::Condvar::new(),
        ));
        {
            let mut all = lock(&self.0);
            all.retain(|watch| watch.strong_count() > 0);
            all.push(Arc::downgrade(&watch));
        }
        let probe_side = PROBE as usize;
        cache.rgba_into(&probe, PROBE, PROBE, vec![0u8; probe_side * probe_side * 4]);
        let picture = crate::pictures::preview(cache, bytes, side);
        let mut watched = lock(&watch.0);
        if picture.is_ready() {
            // Another handle holds it decoded: nothing waits.
            watched.probe = None;
            watched.span.started = Some(asked);
            watched.span.decoded = Some(asked);
        } else {
            watched.picture = Some(picture.clone());
        }
        drop(watched);
        // A small picture may have finished before the watch held it.
        watch.look(Instant::now(), false);
        (picture, watch)
    }

    /// A poll ran at `at`: stamps what has finished that the waker has not
    /// seen yet, and the poll as the first after a decode it follows.
    pub(crate) fn polled(&self, at: Instant) {
        self.look(at, true);
    }

    fn look(&self, at: Instant, polled: bool) {
        let mut all = lock(&self.0);
        all.retain(|watch| watch.upgrade().is_some_and(|watch| watch.look(at, polled)));
    }
}

impl Watch {
    /// The stamps so far.
    pub(crate) fn span(&self) -> DecodeSpan {
        lock(&self.0).span
    }

    #[cfg(test)]
    pub(crate) fn wait_for_decode(&self, timeout: Duration) -> Option<Instant> {
        let (seen, _) = self
            .1
            .wait_timeout_while(lock(&self.0), timeout, |watched| {
                watched.span.decoded.is_none()
            })
            .unwrap();
        seen.span.decoded
    }

    /// Stamps at `at` what has finished since it was last looked at, and,
    /// for a poll, the first poll after the decode. Returns whether there
    /// is more to stamp.
    fn look(&self, at: Instant, polled: bool) -> bool {
        let mut watched = lock(&self.0);
        if watched
            .probe
            .as_ref()
            .is_some_and(|probe| probe.size() == (PROBE, PROBE))
        {
            watched.probe = None;
            watched.span.started = Some(at);
        }
        if watched.picture.as_ref().is_some_and(Image::is_ready) {
            watched.picture = None;
            watched.span.decoded = Some(at);
            #[cfg(test)]
            self.1.notify_all();
        }
        if polled && watched.span.decoded.is_some() {
            watched.span.framed.get_or_insert(at);
        }
        watched.span.framed.is_none()
    }
}

#[cfg(test)]
#[path = "picture_tests.rs"]
pub(super) mod tests;
