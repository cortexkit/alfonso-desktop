//! An append-only check for a transcript that fits without scrolling. Compare
//! frames within one native run, not against another machine's font rasterizer.
//! The anchor is always the first frame that showed the content, never a later
//! frame chosen because the pixels happened to settle.

use super::{HEIGHT, WIDTH};
use rune::ElementInfo;
use std::fmt::Write as _;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Rect {
    left: usize,
    top: usize,
    right: usize,
    bottom: usize,
}

impl Rect {
    fn of([x, y, w, h]: [f32; 4]) -> Self {
        assert!(
            x >= 0.
                && y >= 0.
                && w > 0.
                && h > 0.
                && x + w <= WIDTH as f32
                && y + h <= HEIGHT as f32,
            "keep the replay in sight: {x},{y} {w}×{h}"
        );
        Self {
            left: x.floor() as usize,
            top: y.floor() as usize,
            right: (x + w).ceil() as usize,
            bottom: (y + h).ceil() as usize,
        }
    }

    fn pixels<'a>(&'a self, rgba: &'a [u8]) -> impl Iterator<Item = &'a [u8; 4]> {
        let pixels = rgba.as_chunks::<4>().0;
        (self.top..self.bottom).flat_map(move |y| {
            let row = y * WIDTH as usize;
            &pixels[row + self.left..row + self.right]
        })
    }
}

struct Seen {
    rect: Rect,
    rgba: Vec<[u8; 4]>,
    words: String,
}

#[derive(serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Anchor {
    Text(String),
    /// Single-line prose arriving in word-sized chunks. The first pixel of
    /// each new word must fall beyond all previously painted words.
    Growing(String),
    Call {
        message: String,
        id: String,
        title: String,
    },
}

impl Anchor {
    fn title(&self) -> &str {
        match self {
            Self::Text(text) | Self::Growing(text) => text,
            Self::Call { title, .. } => title,
        }
    }
}

/// A tool's position is tied to its call id, not its name or completion
/// order. Its status and elapsed time can change; a fixed description cannot.
pub(super) struct Check {
    expected: Vec<Anchor>,
    seen: Vec<Seen>,
    previous: Vec<u8>,
    frame: usize,
    failures: Vec<String>,
    trace: String,
    out: Option<PathBuf>,
}

impl Check {
    pub(super) fn new(expected: Vec<Anchor>, out: Option<PathBuf>) -> Self {
        assert!(!expected.is_empty());
        for (i, key) in expected.iter().enumerate() {
            assert!(
                !key.title().is_empty() && !expected[..i].contains(key),
                "duplicate or empty anchor {key:?}"
            );
        }
        if let Some(dir) = &out {
            std::fs::create_dir_all(dir).unwrap();
        }
        Self {
            expected,
            seen: vec![],
            previous: vec![],
            frame: 0,
            failures: vec![],
            trace: String::new(),
            out,
        }
    }

    fn visible<'a>(
        &mut self,
        step: &str,
        elements: &'a [ElementInfo],
        rgba: &[u8],
    ) -> Vec<(usize, Rect, &'a str)> {
        let mut visible = Vec::new();
        for (i, anchor) in self.expected.iter().enumerate() {
            let rows: Vec<_> = match anchor {
                Anchor::Text(_) | Anchor::Growing(_) => vec![],
                Anchor::Call { message, id, .. } => {
                    let key = format!("row-{}", crate::chat::call_row::id(message, id));
                    elements
                        .iter()
                        .filter(|e| !e.exiting && e.key.as_deref() == Some(key.as_str()))
                        .map(|e| e.rect)
                        .collect()
                }
            };
            let before = visible.len();
            for element in elements.iter().filter(|e| !e.exiting) {
                let Some(text) = element.text.as_deref().filter(|s| !s.is_empty()) else {
                    continue;
                };
                let matched = match anchor {
                    Anchor::Text(words) => text == words,
                    Anchor::Growing(words) => {
                        words.starts_with(text) && element.key.as_deref() == Some("b0")
                    }
                    Anchor::Call { title, .. } => {
                        text == title
                            && rows
                                .iter()
                                .any(|r| element.rect[1] >= r[1] && element.rect[1] < r[1] + r[3])
                    }
                };
                if !matched {
                    continue;
                }
                let mut rect = Rect::of(element.rect);
                if matches!(anchor, Anchor::Growing(_)) {
                    // This fixture is a flat, light sheet. Include every
                    // antialiased edge through the last non-background column.
                    let blank = rect.pixels(rgba).next().unwrap();
                    let width = rect.right - rect.left;
                    if let Some(last) = rect
                        .pixels(rgba)
                        .enumerate()
                        .filter(|(_, p)| *p != blank)
                        .map(|(n, _)| n % width)
                        .max()
                    {
                        rect.right = rect.left + last + 1;
                    }
                }
                visible.push((i, rect, text));
            }
            if matches!(anchor, Anchor::Call { .. }) && rows.len() != visible.len() - before {
                self.failures
                    .push(format!("{step}: call {anchor:?} did not retain its title"));
            }
        }
        visible.sort_by_key(|(_, r, _)| (r.top, r.left));
        visible
    }

    pub(super) fn observe(
        &mut self,
        step: &str,
        elements: &[ElementInfo],
        rgba: Vec<u8>,
        required: usize,
    ) {
        assert_eq!(rgba.len(), (WIDTH * HEIGHT * 4) as usize);
        let first = self.failures.is_empty();
        let prior_errors = self.failures.len();
        let visible = self.visible(step, elements, &rgba);
        let visible_ids: Vec<_> = visible.iter().map(|(i, ..)| *i).collect();
        writeln!(self.trace, "{} {step} {visible:?}", self.frame).unwrap();
        let fail = |errors: &mut Vec<String>, why: String| errors.push(format!("{step}: {why}"));
        if visible.len() < required {
            fail(
                &mut self.failures,
                format!(
                    "expected at least {required} visible anchors, found {}",
                    visible.len()
                ),
            );
        }
        for (i, seen) in self.seen.iter_mut().enumerate() {
            let name = self.expected[i].title();
            let Some((_, rect, words)) = visible.iter().find(|(k, ..)| *k == i) else {
                fail(&mut self.failures, format!("lost {name}"));
                continue;
            };
            let grew = words.len() > seen.words.len()
                && words.starts_with(&seen.words)
                && rect.left == seen.rect.left
                && rect.top == seen.rect.top
                && rect.bottom == seen.rect.bottom
                && rect.right > seen.rect.right;
            if !grew && (rect != &seen.rect || *words != seen.words) {
                fail(
                    &mut self.failures,
                    format!("moved {name} from {:?} to {rect:?}", seen.rect),
                );
            }
            let changed = seen
                .rect
                .pixels(&rgba)
                .zip(&seen.rgba)
                .filter(|(a, b)| a != b)
                .count();
            if changed != 0 {
                fail(
                    &mut self.failures,
                    format!("changed pixels in {name}: {changed}"),
                );
            } else if grew {
                seen.words = (*words).into();
                seen.rect = rect.clone();
                seen.rgba = rect.pixels(&rgba).copied().collect();
            }
        }
        if visible_ids.iter().copied().ne(0..visible_ids.len()) {
            fail(
                &mut self.failures,
                format!("out of order or duplicated: {visible_ids:?}"),
            );
        } else {
            for (i, rect, words) in visible.into_iter().skip(self.seen.len()) {
                let pixels: Vec<_> = rect.pixels(&rgba).copied().collect();
                if !pixels
                    .iter()
                    .any(|p| p[0] < 150 && p[1] < 150 && p[2] < 150)
                {
                    fail(
                        &mut self.failures,
                        format!("no painted words in {:?}", self.expected[i]),
                    );
                }
                self.seen.push(Seen {
                    rect,
                    rgba: pixels,
                    words: words.into(),
                });
            }
        }
        for error in &self.failures[prior_errors..] {
            writeln!(self.trace, "  {error}").unwrap();
        }
        if let Some(out) = &self.out {
            let save = |name: &str, pixels: &[u8]| {
                rune::render::write_png(&out.join(format!("{name}.png")), WIDTH, HEIGHT, pixels)
                    .unwrap()
            };
            if first && !self.failures.is_empty() && !self.previous.is_empty() {
                save("before", &self.previous);
                save("after", &rgba);
                let mut delta = rgba.clone();
                for (p, old) in delta
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(self.previous.as_chunks::<4>().0)
                {
                    if p != old {
                        p.copy_from_slice(&[209, 32, 55, 255]);
                    } else {
                        p.fill(255);
                    }
                }
                save("diff", &delta);
            }
        }
        self.previous = rgba;
        self.frame += 1;
    }

    pub(super) fn finish(self) -> Vec<String> {
        if let Some(out) = self.out {
            std::fs::write(out.join("frames.txt"), &self.trace).unwrap();
            rune::render::write_png(&out.join("final.png"), WIDTH, HEIGHT, &self.previous).unwrap();
        }
        assert!(self.frame > 0);
        assert_eq!(
            self.seen.len(),
            self.expected.len(),
            "not all expected rows were painted: {}",
            self.trace
        );
        for (seen, expected) in self.seen.iter().zip(&self.expected) {
            assert_eq!(
                seen.words,
                expected.title(),
                "reply never reached its full text"
            );
        }
        self.failures
    }
}

/// A pixel-only regression leaves the element tree untouched. The check
/// must not reduce to comparing the labels and their bounding boxes.
#[test]
fn one_changed_channel_in_one_frame_is_reported() {
    crate::chat::pane::Opens::all_at_once();
    let mut tape = super::sample(true);
    let mut replay = super::Replay::new(
        &tape.harness,
        &tape.runner,
        &tape.session,
        &serde_json::to_vec(&tape.page).unwrap(),
    );
    tape.anchors.truncate(1);
    let mut check = Check::new(tape.anchors, None);
    let pixels = replay.pictures.capture(&mut replay.rt);
    let elements = replay.rt.elements();
    check.observe("original", &elements, pixels.clone(), 1);
    let r = &check.seen[0].rect;
    let mut changed = pixels.clone();
    changed[(r.top * WIDTH as usize + r.left) * 4] ^= 1;
    check.observe("altered", &elements, changed, 1);
    check.observe("restored", &elements, pixels, 1);
    let errors = check.finish();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(
        errors[0],
        format!("altered: changed pixels in {}: 1", super::QUESTION)
    );
}
