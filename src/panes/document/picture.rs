//! The picture moves inside a fixed, clipped frame so zoom and pan never move the file controls.
//!
//! It opens as a preview made for the frame ([`crate::pictures::preview`]),
//! so a picture of any size decodes and uploads only what the frame shows.
//! Zoomed in past the preview's sharpness, it shows at its full size: whole
//! where Rune decodes it whole, and past that as tiles cut from its full
//! pixels, only those in view and one round them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use alfonso_core::panes::viewport::{Picture, STEP, View};
use rune::{Cursor, Drag, El, Image, Key, KeyEvent, Mods, Phase, Tx, WheelEvent, col, el};

use super::{Opened, active, active_mut};
use crate::panes::reader::pictures::Watch;
use crate::pictures::{self as sizes, Full};
use crate::state::Which;
use crate::ui::scale::S16;
use crate::{
    state::App,
    ui::zoom::{self, Zoom},
};

const IMAGE: &str = "reader-picture";
const PAN_STEP: f32 = 40.;

#[derive(Default)]
pub(super) struct State {
    geometry: Option<Picture>,
    /// No saved viewport means the image stays fitted as the frame resizes.
    pub(super) view: Option<View>,
    drag: Option<View>,
    /// What the frame draws the picture from, kept between its draws.
    shown: RefCell<Shown>,
}

/// The preview the frame shows, a sharper one decoding for a frame that
/// grew, the picture at full size while zoom asks for it, and the tiles of
/// it in view.
#[derive(Default)]
struct Shown {
    /// An SVG drawn whole, whose size is known only once it has.
    whole: Option<Image>,
    /// The side of the square it was made to fit, the picture, and the
    /// stamps of its decode; then a sharper one decoding for a frame that
    /// grew.
    preview: Option<(u32, Image, Arc<Watch>)>,
    sharper: Option<(u32, Image, Arc<Watch>)>,
    full: Option<Full>,
    /// By column and row: the tile, and where it sits in the picture in
    /// pixels (left, top, width, height).
    tiles: HashMap<(u32, u32), (Image, [u32; 4])>,
    /// The full-size tiled decode is not an ImageCache handle. Keep showing
    /// the preview until a poll can publish that result too.
    tiled_ready: bool,
}

impl State {
    pub(super) fn can_pan(&self) -> Option<bool> {
        self.shown()
            .map(|(picture, view)| picture.exceeds_frame(view))
    }

    fn shown(&self) -> Option<(Picture, View)> {
        let picture = self.geometry?;
        let view = self
            .view
            .map_or_else(|| picture.fit(), |view| picture.clamp(view));
        Some((picture, view))
    }
}

pub(super) fn frame_key(serial: u64) -> String {
    format!("reader-image-frame-{serial}")
}

pub(super) fn has_focus(s: &App, tx: &Tx) -> bool {
    active(s, tx.window_key()).is_some_and(|opened| tx.focus_within(&frame_key(opened.serial)))
}

/// A full-size tiled decode has its own worker, separate from Rune's cache.
pub(super) fn settle(opened: &mut Opened) -> bool {
    let shown = opened.picture.shown.get_mut();
    let settled = !shown.tiled_ready
        && matches!(&shown.full, Some(Full::Tiled(done)) if done.get().is_some());
    if settled {
        shown.tiled_ready = true;
    }
    settled
}

pub(super) fn draw(s: &App, opened: &Opened, bytes: Arc<[u8]>, size: Option<(u32, u32)>) -> El {
    let serial = opened.serial;
    let frame = col()
        .key(frame_key(serial))
        .w_full()
        .grow(1.)
        .shrink()
        .min_w(0.)
        .min_h(0.)
        .clip_soft(0.);
    let mut shown = opened.picture.shown.borrow_mut();
    // The picture's size, from its header: an SVG's is known once Rune
    // has drawn it whole, as the only way it shows.
    let whole = match size {
        Some(_) => None,
        None => match s.creatures.picture(bytes.clone()) {
            Some(image) => Some(image),
            None => return frame,
        },
    };
    shown.whole.clone_from(&whole);
    let Some(size) = size.or_else(|| {
        let image = whole
            .as_ref()
            .filter(|image| s.picture_decodes.ready(image))?;
        let [w, h] = image.size()?;
        Some((w, h))
    }) else {
        if let Some(words) = whole.as_ref().and_then(|image| failed(s, image, &bytes)) {
            return frame.child(words);
        }
        return frame;
    };
    let frame = frame.on_layout_tx(move |s: &mut App, [_, _, w, h], tx| {
        let next = (w > 0. && h > 0.).then(|| Picture::new(size, tx.scale(), (w, h)));
        if state(s, tx.window_key(), serial).is_some_and(|state| state.geometry != next)
            && let Some(opened) = active_mut(&mut s.windows.get_mut(tx.window_key()).dialog)
        {
            opened.picture.geometry = next;
            tx.instant();
        } else {
            tx.live_only();
        }
    });
    // The preview is made once the frame's size is known, for that size.
    let Some((picture, view)) = opened.picture.shown() else {
        return frame;
    };
    let scale = s.creatures.drawn_scale();
    let image = match whole {
        Some(image) => image,
        None => {
            let side = sizes::box_side(picture.frame.0.max(picture.frame.1), scale);
            match preview(s, &mut shown, &bytes, side) {
                Some(image) => image,
                None => return frame,
            }
        }
    };
    if let Some(words) = failed(s, &image, &bytes) {
        return frame.child(words);
    }
    if let Some(file) = &mut opened.screen.borrow_mut().file {
        match &shown.preview {
            Some((_, _, watch)) => file.watched_picture(&s.picture_decodes, &image, watch),
            None => file.picture(&s.picture_decodes, &image),
        }
    }
    let (w, h) = picture.scaled_size(view);
    // Zoomed past the preview's sharpness, and the picture is sharper than
    // the preview: its full size shows where it has decoded.
    let ready = s.picture_decodes.ready(&image);
    let sharper = ready
        && image.size().is_some_and(|[pw, ph]| {
            w * scale > pw as f32 * 1.01 && size.0.max(size.1) > pw.max(ph)
        });
    let pixels = el().key(IMAGE).absolute(view.x, view.y).size(w, h);
    let pixels = if sharper {
        full_size(s, &mut shown, &bytes, size, (picture, view), &image, pixels)
    } else {
        shown.full = None;
        shown.tiled_ready = false;
        shown.tiles.clear();
        if ready {
            pixels.pixels(image.pixels())
        } else {
            pixels
        }
    };
    let action = if view.k >= 1. {
        "fit"
    } else {
        "show at full size"
    };
    frame
        .on_drag(move |s: &mut App, event, tx| drag(s, serial, event, tx))
        .on_wheel(move |s: &mut App, event, tx| wheel(s, serial, event, tx))
        .on_magnify(move |s: &mut App, event, tx| {
            change(s, serial, tx, |picture, view| {
                Some(
                    picture
                        .limits()
                        .pinched(view, event.delta, (event.x, event.y)),
                )
            })
        })
        .on_key(move |s: &mut App, event, tx| key(s, serial, event, tx))
        .child(
            pixels
                .role("button")
                .label(format!("Image, {}. Press to {action}", view.zoom_label()))
                .focusable(true)
                .cursor(if opened.picture.drag.is_some() {
                    Cursor::Grabbing
                } else {
                    Cursor::Pointer
                })
                .on_drag(move |s: &mut App, event, tx| drag(s, serial, event, tx))
                .on_press(move |s: &mut App, tx: &mut Tx| press(s, serial, tx)),
        )
        .child(
            zoom::tools(
                "reader",
                view,
                "Fit the image",
                &s.palette,
                move |s, action, tx| {
                    change(s, serial, tx, |picture, view| match action {
                        Zoom::Out => Some(picture.limits().zoomed_at_centre(
                            view,
                            1. / STEP,
                            picture.frame,
                        )),
                        Zoom::In => {
                            Some(picture.limits().zoomed_at_centre(view, STEP, picture.frame))
                        }
                        Zoom::Fit => None,
                    });
                },
            )
            .paint_order(1),
        )
}

/// The preview of `bytes` for a frame whose longer side takes `side`
/// device pixels: the one made before, until a sharper one made for a
/// frame that grew has decoded. None before the window's image cache
/// exists.
fn preview(s: &App, shown: &mut Shown, bytes: &Arc<[u8]>, side: u32) -> Option<Image> {
    let (cache, wait) = s.creatures.picture_cache()?;
    let clock = crate::shown::Shown::peek(&s.panes.reader).pictures.clock();
    let load = |side: u32| {
        let (image, watch) = clock.load(
            cache,
            bytes.clone(),
            side,
            crate::source::reader_reads::reader_time(),
        );
        if wait {
            image.wait().ok();
        }
        (side, image, watch)
    };
    let held = shown.preview.as_ref().map_or(0, |(side, _, _)| *side);
    let whole = sizes::header(bytes).is_some_and(|(w, h)| w.max(h) <= held);
    if held == 0 {
        shown.preview = Some(load(side));
    } else if side > held
        && !whole
        && shown
            .sharper
            .as_ref()
            .is_none_or(|(next, _, _)| side > *next)
    {
        shown.sharper = Some(load(side));
    }
    if shown
        .sharper
        .as_ref()
        .is_some_and(|(_, image, _)| s.picture_decodes.ready(image))
    {
        let sharper = shown.sharper.take().unwrap();
        // One that failed leaves the smaller one shown.
        if sharper.1.error().is_none() {
            shown.preview = Some(sharper);
        }
    }
    shown.preview.as_ref().map(|(_, image, _)| image.clone())
}

/// `pixels`, the picture's element, drawing the picture of `bytes`, `size`
/// pixels, at its full size for the view `shown_at`: whole where Rune
/// decoded it whole, or the tiles in view. `preview` stands in until that
/// has decoded.
fn full_size(
    s: &App,
    shown: &mut Shown,
    bytes: &Arc<[u8]>,
    size: (u32, u32),
    (picture, view): (Picture, View),
    preview: &Image,
    pixels: El,
) -> El {
    let now = crate::source::reader_reads::reader_time();
    if shown.full.is_none() {
        shown.full = s.creatures.full_picture(bytes, now);
        shown.tiled_ready = matches!(&shown.full, Some(Full::Tiled(done)) if done.get().is_some());
    }
    let full = match shown.full.clone() {
        Some(Full::Whole(image)) if s.picture_decodes.ready(&image) => {
            shown.tiles.clear();
            // One that failed leaves the preview shown.
            let image = if image.error().is_none() {
                &image
            } else {
                preview
            };
            return pixels.pixels(image.pixels());
        }
        Some(Full::Tiled(done)) if shown.tiled_ready => done,
        _ => return pixels.pixels(preview.pixels()),
    };
    let Some(decoded) = full.get() else {
        return pixels.pixels(preview.pixels());
    };
    let (Ok(full), Some((cache, wait))) = (decoded, s.creatures.picture_cache()) else {
        return pixels.pixels(preview.pixels());
    };
    let (w, h) = picture.scaled_size(view);
    // Pixels of the picture to each point of the frame.
    let (kx, ky) = (size.0 as f32 / w, size.1 as f32 / h);
    let seen = [
        -view.x * kx,
        -view.y * ky,
        (picture.frame.0 - view.x) * kx,
        (picture.frame.1 - view.y) * ky,
    ];
    let wanted = sizes::tiles_in_view(full.width, full.height, seen);
    shown.tiles.retain(|at, _| wanted.contains(at));
    let mut tiles = Vec::new();
    for at in wanted {
        let (image, [left, top, width, height]) = shown
            .tiles
            .entry(at)
            .or_insert_with(|| {
                let tile = sizes::tile(cache, full, at);
                if wait {
                    tile.0.wait().ok();
                }
                tile
            })
            .clone();
        let tile = el()
            .key(format!("tile-{}-{}", at.0, at.1))
            .absolute(left as f32 / kx, top as f32 / ky)
            .size(width as f32 / kx, height as f32 / ky);
        tiles.push(if s.picture_decodes.ready(&image) {
            tile.pixels(image.pixels())
        } else {
            tile
        });
    }
    // The preview stays under the tiles, so a tile still decoding shows
    // its part a little soft rather than not at all.
    pixels.pixels(preview.pixels()).children(tiles)
}

/// What the frame says in place of `image`, a picture of `bytes`, once it
/// has failed to decode, which is logged once. None while it hasn't.
fn failed(s: &App, image: &Image, bytes: &[u8]) -> Option<El> {
    use alfonso_core::panes::reader as rules;
    let words = match sizes::failed(&s.picture_decodes, image, Some(bytes), "the file viewer")? {
        sizes::Failure::TooLarge => rules::PICTURE_TOO_LARGE,
        sizes::Failure::Unreadable => rules::PICTURE_UNREADABLE,
    };
    Some(
        crate::panes::reader::say(words, &s.palette)
            .key("reader-picture-cannot")
            .padding(S16),
    )
}

fn state(s: &App, which: impl Which, serial: u64) -> Option<&State> {
    active(s, which)
        .filter(|opened| opened.serial == serial)
        .map(|opened| &opened.picture)
}

fn change(
    s: &mut App,
    serial: u64,
    tx: &mut Tx,
    moved: impl FnOnce(Picture, View) -> Option<View>,
) -> bool {
    let Some(state) = state(s, tx.window_key(), serial) else {
        return false;
    };
    let Some((picture, view)) = state.shown() else {
        return false;
    };
    let fit = picture.fit();
    let next = moved(picture, view)
        .map(|view| picture.clamp(view))
        .filter(|&view| view != fit);
    if next != state.view
        && let Some(opened) = active_mut(&mut s.windows.get_mut(tx.window_key()).dialog)
    {
        opened.picture.view = next;
        tx.instant();
    }
    true
}

fn press(s: &mut App, serial: u64, tx: &mut Tx) {
    let point = tx.press_point();
    change(s, serial, tx, |picture, view| {
        if view.k >= 1. {
            return None;
        }
        // The pressed element is the picture, but the zoom uses frame points.
        let about = point.map_or((picture.frame.0 / 2., picture.frame.1 / 2.), |point| {
            (view.x + point.x, view.y + point.y)
        });
        Some(picture.limits().zoomed_to(view, 1., about))
    });
}

fn wheel(s: &mut App, serial: u64, event: WheelEvent, tx: &mut Tx) -> bool {
    // The wheel zooms about the pointer, as most picture viewers do; with
    // the command key (Ctrl off macOS) held it moves the picture instead,
    // which dragging also does.
    let zoom = !if cfg!(target_os = "macos") {
        event.mods.cmd
    } else {
        event.mods.ctrl
    };
    change(s, serial, tx, |picture, view| {
        Some(
            picture
                .limits()
                .scrolled(view, (event.dx, event.dy), zoom, (event.x, event.y)),
        )
    })
}

fn drag(s: &mut App, serial: u64, event: &Drag, tx: &mut Tx) {
    let Some(state) = state(s, tx.window_key(), serial) else {
        return;
    };
    let from = state.drag;
    match event.phase {
        Phase::Down => {
            // The viewport stays fixed while its picture moves, so the drag
            // can keep its original reference even beyond a clamped edge.
            let start = state.shown().map(|(_, view)| view);
            if let Some(opened) = active_mut(&mut s.windows.get_mut(tx.window_key()).dialog) {
                opened.picture.drag = start;
                crate::ui::focus(tx, IMAGE);
            }
        }
        Phase::Move => {
            if let Some(from) = from {
                change(s, serial, tx, |_, _| {
                    Some(from.dragged((0., 0.), (event.dx, event.dy)))
                });
            }
        }
        Phase::Up => {
            if let Some(from) = from {
                if let Some(opened) = active_mut(&mut s.windows.get_mut(tx.window_key()).dialog) {
                    opened.picture.drag = None;
                }
                if event.cancelled() {
                    change(s, serial, tx, |_, _| Some(from));
                }
            }
        }
    }
    tx.instant();
}

fn key(s: &mut App, serial: u64, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods != Mods::default()
        && !(matches!(&event.key, Key::Text(letter) if letter == "+")
            && event.mods
                == (Mods {
                    shift: true,
                    ..Mods::default()
                }))
    {
        return false;
    }
    if let Key::Text(letter) = &event.key {
        let factor = match letter.as_str() {
            "+" | "=" => STEP,
            "-" => 1. / STEP,
            "0" => return change(s, serial, tx, |_, _| None),
            "1" => {
                return change(s, serial, tx, |picture, view| {
                    Some(picture.limits().zoomed_to(
                        view,
                        1.,
                        (picture.frame.0 / 2., picture.frame.1 / 2.),
                    ))
                });
            }
            _ => return false,
        };
        return change(s, serial, tx, |picture, view| {
            Some(
                picture
                    .limits()
                    .zoomed_at_centre(view, factor, picture.frame),
            )
        });
    }
    let delta = match event.key {
        Key::Left => (PAN_STEP, 0.),
        Key::Right => (-PAN_STEP, 0.),
        Key::Up => (0., PAN_STEP),
        Key::Down => (0., -PAN_STEP),
        _ => return false,
    };
    if !state(s, tx.window_key(), serial)
        .and_then(State::shown)
        .is_some_and(|(picture, view)| picture.exceeds_frame(view))
    {
        return false;
    }
    change(s, serial, tx, |_, view| Some(view.dragged((0., 0.), delta)))
}
