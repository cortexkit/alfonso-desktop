//! PDF documents generated in code for tests, so the repository keeps no PDF
//! file. Nothing here uses a PDF library: each document is written object by
//! object, and its expected page sizes are worked out from the same numbers
//! it is written with.
//!
//! Every page of [`mixed_geometry`] draws a black square in the corner that
//! is shown top left once the page's rotation is applied, its side 15% of the
//! page's shorter side, so a test can tell a correctly turned image from a
//! mirrored or unturned one. Everywhere else the pages have no background:
//! the paper's white is the renderer's.

mod crypt;
#[cfg(test)]
mod tests;
mod writer;

use crate::{MAX_PAGES, PageSize, Rotation};
use writer::{Doc, Object};

/// A generated document and the page sizes a correct reader measures in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Fixture {
    /// The PDF file.
    pub bytes: Vec<u8>,
    /// Each page's size as shown, first page first.
    pub pages: Vec<PageSize>,
}

/// The number of pages in [`long_mixed`].
pub const LONG_PAGES: u32 = 240;

/// Ways [`damaged`] breaks a document. A reader must refuse each one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Damage {
    /// Plain text with no PDF structure at all.
    NotPdf,
    /// A valid file cut off inside its first object, before any page.
    Truncated,
    /// A well-formed file whose page tree has no pages.
    NoPages,
    /// A catalog naming a page tree object the file doesn't contain.
    MissingPageTree,
}

const HELVETICA: &str =
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>";

/// Pages of different sizes and orientations, offset, turned by `/Rotate`
/// and cut by `/CropBox`, in this order:
///
/// 1. Letter, portrait.
/// 2. A4, landscape.
/// 3. A 4 × 6 inch card whose media box doesn't start at the origin.
/// 4. Letter turned 90°, shown landscape.
/// 5. A4 turned 180°.
/// 6. Letter turned 270°, shown landscape.
/// 7. Letter cropped to 540 × 648 points.
/// 8. Letter cropped to 400 × 300 and turned 90°, shown 300 × 400.
/// 9. A 500 × 300 page turned 90°, both inherited from its parent in the
///    page tree, shown 300 × 500.
pub fn mixed_geometry() -> Fixture {
    let letter = [0.0, 0.0, 612.0, 792.0];
    let own = [
        (letter, None, Rotation::None, "Letter, portrait"),
        (
            [0.0, 0.0, 842.0, 595.0],
            None,
            Rotation::None,
            "A4, landscape",
        ),
        (
            [50.0, 50.0, 338.0, 482.0],
            None,
            Rotation::None,
            "Card, offset",
        ),
        (letter, None, Rotation::Clockwise90, "Turned 90"),
        (
            [0.0, 0.0, 595.0, 842.0],
            None,
            Rotation::Clockwise180,
            "Turned 180",
        ),
        (letter, None, Rotation::Clockwise270, "Turned 270"),
        (
            letter,
            Some([36.0, 72.0, 576.0, 720.0]),
            Rotation::None,
            "Cropped",
        ),
        (
            letter,
            Some([100.0, 50.0, 500.0, 350.0]),
            Rotation::Clockwise90,
            "Cropped, turned 90",
        ),
    ];
    let mut tree = Tree::new();
    let font = tree.font();
    let mut pages = Vec::new();
    for (number, (media, crop, rotation, label)) in (1..).zip(own) {
        let geometry = Geometry {
            media,
            crop,
            rotation,
        };
        let contents = tree.contents(labelled(&geometry, &format!("Page {number}: {label}")));
        tree.page(&geometry.entries(), &font, contents);
        pages.push(geometry.shown());
    }
    let inherited = Geometry {
        media: [0.0, 0.0, 500.0, 300.0],
        crop: None,
        rotation: Rotation::Clockwise90,
    };
    let contents = tree.contents(labelled(&inherited, "Page 9: Inherited, turned 90"));
    tree.inheriting(&inherited.entries(), &font, contents);
    pages.push(inherited.shown());
    Fixture {
        bytes: tree.finish(),
        pages,
    }
}

/// One Letter page of black Helvetica text: a heading and 30 lines.
pub fn text_page() -> Fixture {
    let mut tree = Tree::new();
    let font = tree.font();
    let contents = tree.contents(text_content("A text page on white paper"));
    tree.page(&LETTER.entries(), &font, contents);
    Fixture {
        bytes: tree.finish(),
        pages: vec![LETTER.shown()],
    }
}

/// Two pages with no text and no vector drawing, only one colour picture:
/// placed on a Letter page, then filling a landscape Letter page.
pub fn image_only() -> Fixture {
    const WIDTH: u32 = 96;
    const HEIGHT: u32 = 64;
    let mut pixels = Vec::new();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            pixels.extend([
                (x * 255 / (WIDTH - 1)) as u8,
                (y * 255 / (HEIGHT - 1)) as u8,
                160,
            ]);
        }
    }
    let mut tree = Tree::new();
    let image = tree.doc.add(Object::Stream {
        entries: format!(
            " /Type /XObject /Subtype /Image /Width {WIDTH} /Height {HEIGHT} /ColorSpace /DeviceRGB /BitsPerComponent 8"
        ),
        data: pixels,
    });
    let resources = format!("/XObject << /Im1 {image} 0 R >>");
    let landscape = Geometry {
        media: [0.0, 0.0, 792.0, 612.0],
        crop: None,
        rotation: Rotation::None,
    };
    let placed = tree.contents("q 468 0 0 312 72 400 cm /Im1 Do Q\n".into());
    tree.page(&LETTER.entries(), &resources, placed);
    let filled = tree.contents("q 792 0 0 612 0 0 cm /Im1 Do Q\n".into());
    tree.page(&landscape.entries(), &resources, filled);
    Fixture {
        bytes: tree.finish(),
        pages: vec![LETTER.shown(), landscape.shown()],
    }
}

/// One Letter page of vector drawing and no text: filled rectangles, a
/// curve, straight and dashed lines and a filled, outlined circle.
pub fn vector_page() -> Fixture {
    let (cx, cy, r) = (306.0_f32, 260.0_f32, 100.0_f32);
    // The usual four-curve circle: control points 0.5523 of the radius out.
    let k = 0.5523 * r;
    let quarters = [
        [(cx + r, cy + k), (cx + k, cy + r), (cx, cy + r)],
        [(cx - k, cy + r), (cx - r, cy + k), (cx - r, cy)],
        [(cx - r, cy - k), (cx - k, cy - r), (cx, cy - r)],
        [(cx + k, cy - r), (cx + r, cy - k), (cx + r, cy)],
    ];
    let mut circle = format!("{} {cy} m", cx + r);
    for [(x1, y1), (x2, y2), (x3, y3)] in quarters {
        circle += &format!(" {x1} {y1} {x2} {y2} {x3} {y3} c");
    }
    let content = format!(
        "0.85 0.2 0.2 rg 72 600 200 120 re f\n\
         0.2 0.5 0.85 rg 340 600 200 120 re f\n\
         0 0.6 0.3 RG 6 w 72 500 m 200 580 340 420 540 500 c S\n\
         0.1 G 2 w 72 420 m 540 420 l S\n\
         0.95 0.7 0.1 rg 0 G 1 w {circle} b\n\
         [12 6] 0 d 72 120 m 540 120 l S [] 0 d\n"
    );
    let mut tree = Tree::new();
    let contents = tree.contents(content);
    tree.page(&LETTER.entries(), "", contents);
    Fixture {
        bytes: tree.finish(),
        pages: vec![LETTER.shown()],
    }
}

/// [`LONG_PAGES`] pages of text, portrait Letter and landscape Letter in
/// turn, the first portrait. Each page says its own number, so no two
/// images are alike.
pub fn long_mixed() -> Fixture {
    let landscape = Geometry {
        media: [0.0, 0.0, 792.0, 612.0],
        crop: None,
        rotation: Rotation::None,
    };
    let mut tree = Tree::new();
    let font = tree.font();
    let mut pages = Vec::new();
    for number in 1..=LONG_PAGES {
        let geometry = if number % 2 == 1 { &LETTER } else { &landscape };
        let [_, _, width, height] = geometry.media;
        let mut content = format!(
            "0.1 0.3 0.6 rg 40 {} {} 4 re f\n{}",
            height - 88.0,
            width - 80.0,
            text(
                28.0,
                40.0,
                height - 72.0,
                &format!("Page {number} of {LONG_PAGES}")
            )
        );
        for line in 1..=20 {
            content += &text(
                11.0,
                40.0,
                height - 110.0 - 16.0 * line as f32,
                &format!(
                    "Line {line}: page {number} of a document that turns between portrait and landscape."
                ),
            );
        }
        let contents = tree.contents(content);
        tree.page(&geometry.entries(), &font, contents);
        pages.push(geometry.shown());
    }
    Fixture {
        bytes: tree.finish(),
        pages,
    }
}

/// A Letter page of text locked with a user password, as a person protects
/// a document: every stream is encrypted, and the empty password a reader
/// tries first doesn't open it.
pub fn encrypted() -> Vec<u8> {
    let mut tree = Tree::new();
    let font = tree.font();
    let contents = tree.contents(text_content("This page is locked"));
    tree.page(&LETTER.entries(), &font, contents);
    let (doc, root) = tree.into_doc();
    doc.finish_encrypted(root, &lock())
}

/// The lock [`encrypted`] uses: user password `secret`, owner `owner`.
fn lock() -> crypt::Security {
    crypt::Security::new(b"secret", b"owner", *b"alfonso-pdf-test")
}

/// A document broken in the way `damage` names.
pub fn damaged(damage: Damage) -> Vec<u8> {
    match damage {
        Damage::NotPdf => b"This is a plain text file, not a PDF document.\n".to_vec(),
        Damage::Truncated => {
            let mut bytes = text_page().bytes;
            bytes.truncate(32);
            bytes
        }
        Damage::NoPages => Tree::new().finish(),
        Damage::MissingPageTree => {
            let mut doc = Doc::default();
            // Object 2 is named but never written.
            let catalog = doc.add(Object::Dict("<< /Type /Catalog /Pages 2 0 R >>".into()));
            doc.finish(catalog)
        }
    }
}

/// A well-formed document with one page more than [`MAX_PAGES`], every page
/// a small square sharing one drawing. A reader must refuse it as too long.
pub fn over_page_limit() -> Vec<u8> {
    let square = Geometry {
        media: [0.0, 0.0, 200.0, 200.0],
        crop: None,
        rotation: Rotation::None,
    };
    let mut tree = Tree::new();
    let contents = tree.contents("0.5 g 50 50 100 100 re f\n".into());
    let entries = square.entries();
    for _ in 0..=MAX_PAGES {
        tree.page(&entries, "", contents);
    }
    tree.finish()
}

const LETTER: Geometry = Geometry {
    media: [0.0, 0.0, 612.0, 792.0],
    crop: None,
    rotation: Rotation::None,
};

/// Where a page is drawn and how it is shown.
struct Geometry {
    /// `/MediaBox`: left, bottom, right, top in points.
    media: [f32; 4],
    /// `/CropBox`, the part shown, when the page has one.
    crop: Option<[f32; 4]>,
    rotation: Rotation,
}

impl Geometry {
    /// The page dictionary's entries for this geometry.
    fn entries(&self) -> String {
        let mut out = format!(" /MediaBox {}", array(self.media));
        if let Some(crop) = self.crop {
            out += &format!(" /CropBox {}", array(crop));
        }
        if self.rotation != Rotation::None {
            out += &format!(" /Rotate {}", self.rotation.degrees());
        }
        out
    }

    /// The box shown before rotation.
    fn visible(&self) -> [f32; 4] {
        self.crop.unwrap_or(self.media)
    }

    /// The size a reader measures: the visible box, turned.
    fn shown(&self) -> PageSize {
        let [left, bottom, right, top] = self.visible();
        let (width, height) = (right - left, top - bottom);
        let (width, height) = match self.rotation {
            Rotation::Clockwise90 | Rotation::Clockwise270 => (height, width),
            Rotation::None | Rotation::Clockwise180 => (width, height),
        };
        PageSize::new(width, height, self.rotation).expect("synthetic pages have positive sizes")
    }
}

/// A page's drawing: the corner square and a label across the middle.
fn labelled(geometry: &Geometry, label: &str) -> String {
    let [left, bottom, right, top] = geometry.visible();
    let side = 0.15 * (right - left).min(top - bottom);
    // The corner of the drawing that is shown top left once it is turned:
    // a quarter turn clockwise brings the bottom left corner to the top.
    let (x, y) = match geometry.rotation {
        Rotation::None => (left, top - side),
        Rotation::Clockwise90 => (left, bottom),
        Rotation::Clockwise180 => (right - side, bottom),
        Rotation::Clockwise270 => (right - side, top - side),
    };
    format!(
        "0 g {x} {y} {side} {side} re f\n{}",
        text(
            18.0,
            left + 0.1 * (right - left),
            bottom + 0.5 * (top - bottom),
            label
        )
    )
}

/// A heading and 30 lines of body text for a Letter page.
fn text_content(heading: &str) -> String {
    let mut out = text(24.0, 72.0, 720.0, heading);
    for line in 1..=30 {
        out += &text(
            11.0,
            72.0,
            690.0 - 18.0 * line as f32,
            &format!("Line {line}: the quick brown fox jumps over the lazy dog. 0123456789"),
        );
    }
    out
}

/// One line of black Helvetica text at `x`, `y`.
fn text(size: f32, x: f32, y: f32, words: &str) -> String {
    let escaped = words
        .replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)");
    format!("0 g BT /F1 {size} Tf {x} {y} Td ({escaped}) Tj ET\n")
}

fn array([a, b, c, d]: [f32; 4]) -> String {
    format!("[{a} {b} {c} {d}]")
}

/// A document's page tree as it is built: the catalog, the root of the page
/// tree and the pages under it.
struct Tree {
    doc: Doc,
    catalog: u32,
    root: u32,
    kids: Vec<u32>,
    count: u32,
    font: Option<u32>,
}

impl Tree {
    fn new() -> Self {
        let mut doc = Doc::default();
        let catalog = doc.reserve();
        let root = doc.reserve();
        Self {
            doc,
            catalog,
            root,
            kids: Vec::new(),
            count: 0,
            font: None,
        }
    }

    /// The resources entry naming Helvetica as `/F1`, added once.
    fn font(&mut self) -> String {
        let font = match self.font {
            Some(font) => font,
            None => {
                let font = self.doc.add(Object::Dict(HELVETICA.into()));
                self.font = Some(font);
                font
            }
        };
        format!("/Font << /F1 {font} 0 R >>")
    }

    /// Adds a content stream and returns its number.
    fn contents(&mut self, content: String) -> u32 {
        self.doc.add(Object::Stream {
            entries: String::new(),
            data: content.into_bytes(),
        })
    }

    /// Adds a page under the root with its own geometry `entries`.
    fn page(&mut self, entries: &str, resources: &str, contents: u32) {
        let page = self.leaf(self.root, entries, resources, contents);
        self.kids.push(page);
        self.count += 1;
    }

    /// Adds a page under its own intermediate node, which holds the
    /// geometry `entries` for the page to inherit.
    fn inheriting(&mut self, entries: &str, resources: &str, contents: u32) {
        let node = self.doc.reserve();
        let page = self.leaf(node, "", resources, contents);
        let root = self.root;
        self.doc.put(
            node,
            Object::Dict(format!(
                "<< /Type /Pages /Parent {root} 0 R /Kids [{page} 0 R] /Count 1{entries} >>"
            )),
        );
        self.kids.push(node);
        self.count += 1;
    }

    fn leaf(&mut self, parent: u32, entries: &str, resources: &str, contents: u32) -> u32 {
        self.doc.add(Object::Dict(format!(
            "<< /Type /Page /Parent {parent} 0 R{entries} /Resources << {resources} >> /Contents {contents} 0 R >>"
        )))
    }

    /// The document and its catalog's number, ready to be written.
    fn into_doc(mut self) -> (Doc, u32) {
        let kids: Vec<String> = self.kids.iter().map(|kid| format!("{kid} 0 R")).collect();
        self.doc.put(
            self.root,
            Object::Dict(format!(
                "<< /Type /Pages /Kids [{}] /Count {} >>",
                kids.join(" "),
                self.count
            )),
        );
        self.doc.put(
            self.catalog,
            Object::Dict(format!("<< /Type /Catalog /Pages {} 0 R >>", self.root)),
        );
        (self.doc, self.catalog)
    }

    fn finish(self) -> Vec<u8> {
        let (doc, root) = self.into_doc();
        doc.finish(root)
    }
}
