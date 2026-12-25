//! What the Questions row's picture tests share: each state of the row, cropped
//! from the window to the row's own drawn box, beside the same state cut from its
//! reference picture, both in the form `crates/design-check` compares. The row's
//! tests in Details and Settings draw the states; this only crops, measures and
//! writes them. Run by hand, on a computer with a graphics device:
//!
//! `QUESTIONS_DESIGN_OUT=<folder> QUESTIONS_DESIGN_APPROVED=<folder> \
//!  cargo test --bin alfonso-desktop -- --ignored questions_design`
//!
//! `QUESTIONS_DESIGN_APPROVED` names a folder holding a copy of the reference
//! pictures, which aren't in this repository, under their expected file names
//! (`Fonso details.png`, `stops/Fonso details.png`, `stops/Settings.png`). Each
//! state is written as `<out>/native/<board>/<state>.png` and `.json`, and its
//! reference part as `<out>/reference/<board>/<state>.png` and `.json`. Then
//!
//! `cargo run -p alfonso-design-check -- --reference <out>/reference \
//!  --native <out>/native --out <report>`
//!
//! compares them. Pictures written only to be looked at, which have no reference
//! part, go under `<out>/extra/<board>/`.

use std::path::{Path, PathBuf};

use rune::Runtime;
use rune::render::write_png;
use serde_json::{Value, json};

use super::gpu::Pictures;
use super::{rect_of, settle};
use crate::state::App;

/// The part of a reference picture one state is compared with: the picture's file
/// under the reference folder, and the part as a half-open rectangle of pixels
/// (left, top, right, bottom), never scaled.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Approved {
    pub(crate) file: &'static str,
    pub(crate) rect: [u32; 4],
}

/// The folders one board's pictures are written to and read from.
pub(crate) struct Board {
    name: &'static str,
    out: PathBuf,
    approved: PathBuf,
}

fn folder(var: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_else(|| panic!("set {var} to a folder")))
}

/// RGBA rows of `rect` (left, top, right, bottom) out of `pixels`, a
/// picture `width` pixels wide.
fn crop(pixels: &[u8], width: u32, [left, top, right, bottom]: [u32; 4]) -> Vec<u8> {
    let mut kept = Vec::with_capacity(((right - left) * (bottom - top) * 4) as usize);
    for y in top..bottom {
        let start = ((y * width + left) * 4) as usize;
        kept.extend_from_slice(&pixels[start..start + ((right - left) * 4) as usize]);
    }
    kept
}

fn write_frame(folder: &Path, board: &str, state: &str, size: [u32; 2], boxes: Vec<Value>) {
    let frame = json!({
        "board": board,
        "state": state,
        "width": size[0],
        "height": size[1],
        "scale": 1,
        "boxes": boxes,
    });
    std::fs::write(
        folder.join(format!("{state}.json")),
        serde_json::to_vec_pretty(&frame).unwrap(),
    )
    .unwrap();
}

/// The pictures of one window, every one drawn by the same renderer. A
/// renderer made for a window another renderer has drawn lacks the glyphs
/// that one uploaded, so its pictures would lose their words.
pub(crate) struct Camera {
    pictures: Pictures,
    size: (f32, f32),
}

impl Camera {
    /// For a window `size` points wide and high, at one pixel to a point.
    pub(crate) fn new(size: (f32, f32)) -> Self {
        Self {
            pictures: Pictures::sized(size.0 as u32, size.1 as u32),
            size,
        }
    }

    /// The window as it stands once drawing it again changes nothing.
    pub(crate) fn steady(&mut self, rt: &mut Runtime<App>) -> Vec<u8> {
        rt.pointer_leave();
        settle(rt, 6);
        let mut picture = self.pictures.capture(rt);
        for _ in 0..4 {
            rt.frame(0.);
            let again = self.pictures.capture(rt);
            if again == picture {
                return picture;
            }
            picture = again;
        }
        panic!("the window keeps changing");
    }
}

/// The pixels of the element keyed `key`: its drawn box with each edge
/// rounded to the nearest pixel.
pub(crate) fn pixel_box(rt: &Runtime<App>, key: &str) -> [u32; 4] {
    let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    [x, y, x + w, y + h].map(|edge| edge.round() as u32)
}

impl Board {
    /// The board `name`, written under the folder `QUESTIONS_DESIGN_OUT` names, with
    /// the reference pictures read from the one `QUESTIONS_DESIGN_APPROVED` names.
    pub(crate) fn new(name: &'static str) -> Self {
        let board = Self {
            name,
            out: folder("QUESTIONS_DESIGN_OUT"),
            approved: folder("QUESTIONS_DESIGN_APPROVED"),
        };
        for side in ["native", "reference", "extra"] {
            std::fs::create_dir_all(board.out.join(side).join(name)).unwrap();
        }
        board
    }

    /// Writes the window `rt` that `camera` pictures as `state`: the element
    /// keyed `crop_key`, cropped to its drawn box, with the boxes of the
    /// elements keyed in `parts` measured from that box's corner; and beside
    /// it `approved`'s part. Returns the crop as left, top, right and bottom
    /// in the window.
    pub(crate) fn write(
        &self,
        rt: &mut Runtime<App>,
        camera: &mut Camera,
        state: &str,
        crop_key: &str,
        parts: &[(&str, String)],
        approved: Approved,
    ) -> [u32; 4] {
        let pixels = camera.steady(rt);
        let window = [camera.size.0 as u32, camera.size.1 as u32];
        let bounds = pixel_box(rt, crop_key);
        assert!(
            bounds[2] <= window[0] && bounds[3] <= window[1],
            "{state}: {crop_key} at {bounds:?} runs out of the {window:?} window"
        );
        let [left, top, right, bottom] = bounds;
        let native = self.out.join("native").join(self.name);
        write_png(
            &native.join(format!("{state}.png")),
            right - left,
            bottom - top,
            &crop(&pixels, window[0], bounds),
        )
        .unwrap();
        let boxes = parts
            .iter()
            .map(|(id, key)| {
                let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
                json!({
                    "id": id,
                    "x": f64::from(x) - f64::from(left),
                    "y": f64::from(y) - f64::from(top),
                    "w": f64::from(w),
                    "h": f64::from(h),
                })
            })
            .collect();
        write_frame(
            &native,
            self.name,
            state,
            [right - left, bottom - top],
            boxes,
        );
        self.reference(state, approved);
        bounds
    }

    /// Writes `approved`'s part as the reference for `state`, with no boxes: the
    /// reference pictures come with none.
    fn reference(&self, state: &str, approved: Approved) {
        let path = self.approved.join(approved.file);
        let picture = image::open(&path)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
            .into_rgba8();
        let [left, top, right, bottom] = approved.rect;
        assert!(
            right <= picture.width() && bottom <= picture.height(),
            "{state}: {:?} lies outside {}",
            approved.rect,
            approved.file
        );
        let folder = self.out.join("reference").join(self.name);
        write_png(
            &folder.join(format!("{state}.png")),
            right - left,
            bottom - top,
            &crop(picture.as_raw(), picture.width(), approved.rect),
        )
        .unwrap();
        write_frame(
            &folder,
            self.name,
            state,
            [right - left, bottom - top],
            Vec::new(),
        );
    }

    /// Writes the whole of window `rt`, which `camera` pictures, as `name`,
    /// only to be looked at.
    pub(crate) fn extra(&self, rt: &mut Runtime<App>, camera: &mut Camera, name: &str) -> Vec<u8> {
        let pixels = camera.steady(rt);
        let (width, height) = camera.size;
        write_png(
            &self
                .out
                .join("extra")
                .join(self.name)
                .join(format!("{name}.png")),
            width as u32,
            height as u32,
            &pixels,
        )
        .unwrap();
        pixels
    }
}

/// A dark palette to look at the row in. The app has no dark theme of its
/// own, so this one stands in for it, as the account order's pictures
/// draw theirs: light words on near-black grounds, every other colour role
/// as the light theme has it.
pub(crate) fn darken(s: &mut App) {
    use crate::palette::{Srgb, Theme};
    let dark = Theme {
        dark: true,
        foreground: Srgb::rgb(0xe9e9e9),
        background: Srgb::rgb(0x151515),
        popover: Srgb::rgb(0x1e1e1e),
        muted: Srgb::rgb(0x262626),
        secondary: Srgb::rgb(0x2a2a2a),
        border: Srgb::rgb(0x353535),
        ..Theme::DEFAULT_LIGHT
    };
    let (palette, kit) = crate::theme::window(&dark, Default::default(), Some(&s.palette))
        .expect("the dark palette is made");
    *s.palette = palette;
    *s.kit = kit;
}

/// Each element keyed in `keys` is drawn wholly inside the one keyed
/// `within` and inside the window `size`, and no two of them overlap.
pub(crate) fn assert_apart(rt: &Runtime<App>, size: (f32, f32), within: &str, keys: &[String]) {
    let [x, y, w, h] = rect_of(rt, within).unwrap_or_else(|| panic!("{within} is drawn"));
    let outer = [
        x.max(0.),
        y.max(0.),
        (x + w).min(size.0),
        (y + h).min(size.1),
    ];
    let drawn: Vec<(&String, [f32; 4])> = keys
        .iter()
        .map(|key| {
            let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
            (key, [x, y, x + w, y + h])
        })
        .collect();
    for (key, edges) in &drawn {
        let [left, top, right, bottom] = *edges;
        assert!(
            left >= outer[0] - 0.5
                && top >= outer[1] - 0.5
                && right <= outer[2] + 0.5
                && bottom <= outer[3] + 0.5,
            "{key} at {edges:?} is not wholly in sight within {within} at {outer:?}"
        );
    }
    for (at, (a, first)) in drawn.iter().enumerate() {
        for (b, second) in &drawn[at + 1..] {
            let wide = first[2].min(second[2]) - first[0].max(second[0]);
            let high = first[3].min(second[3]) - first[1].max(second[1]);
            assert!(
                wide <= 0.5 || high <= 0.5,
                "{a} and {b} overlap by {wide} by {high} points"
            );
        }
    }
}

/// How many pixels of `rect` (x, y, width and height, at one pixel to a
/// point, grown by `grow` on every side) differ between `a` and `b`, two
/// pictures of a window `width` pixels wide, by more than the comparison's
/// pixel threshold in any channel.
pub(crate) fn differing(a: &[u8], b: &[u8], width: u32, rect: [f32; 4], grow: f32) -> usize {
    let [x, y, w, h] = rect;
    let left = (x - grow).max(0.).round() as u32;
    let top = (y - grow).max(0.).round() as u32;
    let right = ((x + w + grow).round() as u32).min(width);
    let bottom = ((y + h + grow).round() as u32).min((a.len() / 4) as u32 / width);
    (top..bottom)
        .flat_map(|row| (left..right).map(move |col| ((row * width + col) * 4) as usize))
        .filter(|&at| (0..3).any(|channel| a[at + channel].abs_diff(b[at + channel]) > 32))
        .count()
}
