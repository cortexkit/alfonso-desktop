//! Compare decoded screen captures without reading or writing files.

mod pixels;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use image::RgbImage;
use serde::{Deserialize, Serialize};

use pixels::{PictureDiff, Sample, channel_difference, sample};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    fn coordinates(self) -> [f64; 4] {
        [self.x, self.y, self.w, self.h]
    }

    fn valid(self) -> bool {
        self.coordinates().into_iter().all(f64::is_finite)
            && self.w >= 0.0
            && self.h >= 0.0
            && (self.x + self.w).is_finite()
            && (self.y + self.h).is_finite()
    }

    fn minus(self, reference: Self) -> Self {
        Self {
            x: self.x - reference.x,
            y: self.y - reference.y,
            w: self.w - reference.w,
            h: self.h - reference.h,
        }
    }
}

impl std::fmt::Display for Rect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{},{} {}×{}", self.x, self.y, self.w, self.h)
    }
}

#[derive(Debug, Deserialize)]
pub struct Element {
    pub id: String,
    #[serde(flatten)]
    pub rect: Rect,
    // Boxes are not sampled for ink unless the reference marks them as text.
    #[serde(default)]
    pub text: bool,
}

#[derive(Debug, Deserialize)]
pub struct Frame {
    pub board: String,
    pub state: String,
    pub width: f64,
    pub height: f64,
    pub scale: f64,
    pub boxes: Vec<Element>,
}

pub struct Capture {
    frame: Frame,
    picture: RgbImage,
}

impl Capture {
    pub fn new(frame: Frame, picture: RgbImage) -> Result<Self, String> {
        for (name, value) in [
            ("width", frame.width),
            ("height", frame.height),
            ("scale", frame.scale),
        ] {
            if !value.is_finite() || value <= 0.0 {
                return Err(format!("{name} must be a finite, positive number"));
            }
        }
        if !(frame.width * frame.scale).is_finite() || !(frame.height * frame.scale).is_finite() {
            return Err("the scaled frame size must be finite".into());
        }
        for element in &frame.boxes {
            if !element.rect.valid() {
                return Err(format!("{} has an invalid rectangle", element.id));
            }
        }
        if picture.width() == 0 || picture.height() == 0 {
            return Err("the picture is empty".into());
        }
        Ok(Self { frame, picture })
    }

    pub fn picture(&self) -> &RgbImage {
        &self.picture
    }
}

pub enum StatePictures<'a> {
    Both {
        reference: &'a Capture,
        native: &'a Capture,
    },
    ReferenceOnly(&'a Capture),
    NativeOnly(&'a Capture),
}

#[derive(Clone, Copy, Debug)]
pub struct Tolerances {
    pub box_tolerance: f64,
    pub colour_tolerance: u8,
    pub ink_tolerance: u8,
    pub pixel_threshold: u8,
    pub picture_limit: f64,
}

impl Default for Tolerances {
    fn default() -> Self {
        Self {
            box_tolerance: 1.0,
            colour_tolerance: 12,
            ink_tolerance: 24,
            pixel_threshold: 32,
            picture_limit: 0.02,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct BoxReport {
    pub id: String,
    pub reference: Vec<Rect>,
    pub native: Vec<Rect>,
    /// App rectangle minus reference rectangle, in logical pixels.
    pub delta: Option<Rect>,
    pub picture_share: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct StateReport {
    pub board: String,
    pub state: String,
    pub matched: bool,
    pub findings: Vec<String>,
    pub notes: Vec<String>,
    pub picture_share: Option<f64>,
    pub boxes: Vec<BoxReport>,
}

pub struct Comparison {
    pub report: StateReport,
    pub difference: Option<RgbImage>,
}

pub fn compare(pictures: StatePictures<'_>, tolerances: Tolerances) -> Comparison {
    let (reference, native, frame) = match pictures {
        StatePictures::Both { reference, native } => {
            (Some(reference), Some(native), &reference.frame)
        }
        StatePictures::ReferenceOnly(reference) => (Some(reference), None, &reference.frame),
        StatePictures::NativeOnly(native) => (None, Some(native), &native.frame),
    };
    let mut report = StateReport {
        board: frame.board.clone(),
        state: frame.state.clone(),
        matched: false,
        findings: Vec::new(),
        notes: Vec::new(),
        picture_share: None,
        boxes: Vec::new(),
    };
    let mut difference = match (reference, native) {
        (Some(reference), Some(native)) => {
            check_frame(
                &reference.frame,
                &native.frame,
                tolerances,
                &mut report.findings,
            );
            Some(PictureDiff::new(
                reference,
                native,
                tolerances.pixel_threshold,
            ))
        }
        (Some(_), None) => {
            report.findings.push("The app picture is missing".into());
            None
        }
        _ => {
            report
                .notes
                .push("This app picture has no reference".into());
            None
        }
    };
    let mut boxes: BTreeMap<&str, (Vec<&Element>, Vec<&Element>)> = BTreeMap::new();
    if let Some(reference) = reference {
        for element in &reference.frame.boxes {
            boxes.entry(&element.id).or_default().0.push(element);
        }
    }
    if let Some(native) = native {
        for element in &native.frame.boxes {
            boxes.entry(&element.id).or_default().1.push(element);
        }
    }
    for (id, (left, right)) in boxes {
        let mut row = BoxReport {
            id: id.into(),
            reference: left.iter().map(|element| element.rect).collect(),
            native: right.iter().map(|element| element.rect).collect(),
            delta: None,
            picture_share: None,
        };
        if let (Some(diff), Some(reference), Some(native)) = (&mut difference, reference, native) {
            let before = report.findings.len();
            for (elements, side) in [(&left, "reference"), (&right, "app")] {
                if elements.len() > 1 {
                    report.findings.push(format!(
                        "{id} appears {} times in the {side}",
                        elements.len()
                    ));
                }
            }
            if left.is_empty() {
                report
                    .notes
                    .push(format!("{id} in the app has no reference box"));
            } else if right.is_empty() {
                report
                    .findings
                    .push(format!("{id} is missing from the app"));
            }
            if left.len() <= 1 && right.len() <= 1 {
                row.picture_share =
                    diff.box_share(row.reference.first().copied(), row.native.first().copied());
                if let ([a], [b]) = (left.as_slice(), right.as_slice()) {
                    let delta = b.rect.minus(a.rect);
                    row.delta = Some(delta);
                    check_rect(id, a.rect, b.rect, delta, tolerances, &mut report.findings);
                    check_colours(reference, native, a, b, tolerances, &mut report.findings);
                }
            }
            if report.findings.len() > before {
                // For an ambiguous pair, show all the rectangles so neither duplicate is hidden.
                let outlines = if right.is_empty() || left.len() > 1 || right.len() > 1 {
                    &row.reference[..]
                } else {
                    &[]
                };
                for &rect in outlines.iter().chain(&row.native) {
                    diff.outline(rect);
                }
            }
        }
        report.boxes.push(row);
    }
    if let Some(diff) = &difference {
        let (different, total) = diff.counts();
        let share = different as f64 / total as f64;
        report.picture_share = Some(share);
        if share > tolerances.picture_limit {
            report.findings.push(format!(
                "The pictures differ at {different} of {total} pixels ({:.2}%; limit {:.2}%)",
                100.0 * share,
                100.0 * tolerances.picture_limit,
            ));
        }
    }
    report.matched = report.findings.is_empty();
    Comparison {
        report,
        difference: difference.map(PictureDiff::into_picture),
    }
}

fn direction(delta: f64, tolerance: f64, positive: &str, negative: &str) -> Option<String> {
    (delta.abs() > tolerance).then(|| {
        let word = if delta > 0.0 { positive } else { negative };
        format!("{} px {word}", delta.abs())
    })
}

fn check_frame(
    reference: &Frame,
    native: &Frame,
    tolerances: Tolerances,
    findings: &mut Vec<String>,
) {
    for (name, a, b, positive, negative) in [
        ("width", reference.width, native.width, "wider", "narrower"),
        (
            "height",
            reference.height,
            native.height,
            "taller",
            "shorter",
        ),
    ] {
        if let Some(change) = direction(b - a, tolerances.box_tolerance, positive, negative) {
            findings.push(format!(
                "The frame is {change} in the app (reference {name} {a} px; app {name} {b} px)"
            ));
        }
    }
}

fn check_rect(
    id: &str,
    reference: Rect,
    native: Rect,
    delta: Rect,
    tolerances: Tolerances,
    findings: &mut Vec<String>,
) {
    let changes: Vec<_> = delta
        .coordinates()
        .into_iter()
        .zip([
            ("farther right", "farther left"),
            ("lower", "higher"),
            ("wider", "narrower"),
            ("taller", "shorter"),
        ])
        .filter_map(|(delta, (positive, negative))| {
            direction(delta, tolerances.box_tolerance, positive, negative)
        })
        .collect();
    if let Some((last, earlier)) = changes.split_last() {
        let change = if earlier.is_empty() {
            last.clone()
        } else {
            format!("{} and {last}", earlier.join(", "))
        };
        findings.push(format!(
            "{id} is {change} (reference {reference}; app {native})"
        ));
    }
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn describe_ink(ink @ [r, g, b]: [f64; 3]) -> String {
    let colour = hex(ink.map(|c| c.round() as u8));
    if ink.into_iter().any(|c| c.fract() != 0.0) {
        format!("{colour} (mean RGB {r}, {g}, {b})")
    } else {
        colour
    }
}

fn check_colours(
    reference: &Capture,
    native: &Capture,
    a: &Element,
    b: &Element,
    tolerances: Tolerances,
    findings: &mut Vec<String>,
) {
    let id = &a.id;
    let left = sample(reference, a.rect, a.text);
    let right = sample(native, b.rect, a.text);
    for (sample, side) in [(&left, "reference"), (&right, "app")] {
        if a.text && sample.as_ref().and_then(|s| s.ink).is_none() {
            findings.push(format!("{id} has no text drawn in the {side}"));
        } else if sample.is_none() {
            findings.push(format!("{id} covers no picture pixels in the {side}"));
        }
    }
    if let (
        Some(Sample {
            background: bg_a,
            ink: ink_a,
        }),
        Some(Sample {
            background: bg_b,
            ink: ink_b,
        }),
    ) = (left, right)
    {
        if channel_difference(bg_a, bg_b) > tolerances.colour_tolerance {
            findings.push(format!(
                "{id} background is {} in the reference and {} in the app",
                hex(bg_a),
                hex(bg_b)
            ));
        }
        if let (Some(a), Some(b)) = (ink_a, ink_b)
            && a.into_iter()
                .zip(b)
                .any(|(a, b)| (a - b).abs() > f64::from(tolerances.ink_tolerance))
        {
            findings.push(format!(
                "{id} ink is {} in the reference and {} in the app",
                describe_ink(a),
                describe_ink(b)
            ));
        }
    }
}
