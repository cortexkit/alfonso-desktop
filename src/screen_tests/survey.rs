//! A survey of every scene, to look through and not a check: all the words
//! the app draws, and the words that stand on one line without sharing a
//! baseline. Run by hand, on a build server:
//!
//! ```text
//! SURVEY_OUT=out/survey.tsv ALFONSO_TESTS=screens \
//!     cargo test -p alfonso-desktop --lib -- --ignored survey::every_scene
//! ```
//!
//! Each line of the file is one find, the same words only once:
//! - `words`, `label` or `cut`, the scene, the words. `label` is what a screen
//!   reader says where nothing is drawn, `cut` are words that end in "…".
//! - `crooked`, the scene, by how many points, and both words with their size.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::sync::Mutex;

use rune::{ElementInfo, Family, FlexAlign, FlexDirection, TextStyle};

use super::nothing_touches::scene;

const SIZE: (f32, f32) = (1440., 900.);
/// Words of two sizes that are centred on each other differ by less.
const CROOKED: f32 = 1.;

pub(super) fn shows(e: &ElementInfo) -> bool {
    !e.exiting
        && e.opacity > 0.05
        && e.layer_opacity > 0.05
        && e.visible[2] > 0.
        && e.visible[3] > 0.
}

/// Where the first line of `e` stands, in window points.
pub(super) fn baseline(e: &ElementInfo, known: &mut HashMap<String, f32>) -> Option<f32> {
    let style = e.text_style.as_ref()?;
    let name = style.family.as_deref().unwrap_or_default();
    let family = if name.contains("Mono") {
        Family::Mono
    } else {
        Family::Sans
    };
    let key = format!(
        "{name}/{}/{}/{}",
        style.size, style.weight, style.line_height
    );
    let within = *known.entry(key).or_insert_with(|| {
        let mut drawn = TextStyle::new(style.size, style.weight).lh(style.line_height);
        drawn.family = family;
        rune::text::measure_lines("x", drawn, None)[0].1
    });
    Some(e.rect[1] + e.inset[1] + within)
}

/// The row that holds both, and which of its children each stands in.
pub(super) fn row_of(
    elements: &[ElementInfo],
    a: usize,
    b: usize,
) -> Option<(usize, usize, usize)> {
    let chain = |mut at: usize| {
        let mut up = vec![at];
        while let Some(parent) = elements[at].parent {
            up.push(parent);
            at = parent;
        }
        up
    };
    let (first, second) = (chain(a), chain(b));
    let at = first.iter().position(|up| second.contains(up))?;
    let row = first[at];
    let other = second.iter().position(|up| *up == row)?;
    let flows = elements[row].layout.as_ref()?;
    matches!(
        flows.direction,
        FlexDirection::Row | FlexDirection::RowReverse
    )
    .then(|| (at.checked_sub(1), other.checked_sub(1)))
    .and_then(|(a, b)| Some((row, first[a?], second[b?])))
}

/// Whether nothing with words stands higher in `holder` than `at` does.
fn first_line(elements: &[ElementInfo], holder: usize, at: usize) -> bool {
    let top = elements[at].rect[1];
    !elements.iter().enumerate().any(|(other, e)| {
        let inside = || {
            let mut up = Some(other);
            while let Some(now) = up {
                if now == holder {
                    return true;
                }
                up = elements[now].parent;
            }
            false
        };
        shows(e) && e.text.is_some() && e.rect[1] + e.rect[3] <= top + 1. && inside()
    })
}

struct Lines {
    positions: BTreeSet<i32>,
    top: f32,
    bottom: f32,
}

impl Lines {
    fn many(&self) -> bool {
        self.positions.len() > 1
    }

    fn middle(&self) -> f32 {
        (self.top + self.bottom) / 2.
    }
}

fn crooked(elements: &[ElementInfo], known: &mut HashMap<String, f32>) -> Vec<String> {
    let line = |e: &ElementInfo| {
        let height = e.text_style.as_ref().map_or(0., |style| style.line_height);
        e.text_size.is_some_and(|[_, h]| h <= height * 1.2)
    };
    let texts: Vec<usize> = (0..elements.len())
        .filter(|&at| {
            let e = &elements[at];
            shows(e)
                && line(e)
                && !matches!(e.role, "textbox" | "searchbox")
                && e.text.as_deref().is_some_and(|t| !t.trim().is_empty())
        })
        .collect();
    // How many lines of words each element holds, by the heights they stand at.
    let mut lines: HashMap<usize, Lines> = HashMap::new();
    for (at, e) in elements.iter().enumerate() {
        if !shows(e) || e.text.is_none() {
            continue;
        }
        let tall = !line(e);
        let [_, top, _, height] = e.rect;
        let bottom = top + height;
        let mut up = Some(at);
        while let Some(holder) = up {
            let held = lines.entry(holder).or_insert_with(|| Lines {
                positions: BTreeSet::new(),
                top,
                bottom,
            });
            held.positions.insert((top / 6.) as i32);
            held.top = held.top.min(top);
            held.bottom = held.bottom.max(bottom);
            if tall {
                held.positions.extend([-1, -2]);
            }
            up = elements[holder].parent;
        }
    }
    let mut found = Vec::new();
    for (nth, &a) in texts.iter().enumerate() {
        for &b in &texts[nth + 1..] {
            let ([_, ay, _, ah], [_, by, _, bh]) = (elements[a].rect, elements[b].rect);
            let shared = (ay + ah).min(by + bh) - ay.max(by);
            if shared < ah.min(bh) * 0.5 {
                continue;
            }
            let Some((row, in_a, in_b)) = row_of(elements, a, b) else {
                continue;
            };
            // A control centred beside a stack of text is not part of its
            // first line. Stretching both columns and centring their contents
            // has the same effect as centring the row's children directly.
            let align = elements[row].layout.as_ref().map(|flows| flows.align);
            let (left, right) = (&lines[&in_a], &lines[&in_b]);
            if (left.many() || right.many())
                && (align == Some(FlexAlign::Center)
                    || (left.many() != right.many()
                        && (left.middle() - right.middle()).abs() <= 1.)
                    || !first_line(elements, in_a, a)
                    || !first_line(elements, in_b, b))
            {
                continue;
            }
            let (Some(one), Some(two)) =
                (baseline(&elements[a], known), baseline(&elements[b], known))
            else {
                continue;
            };
            let apart = (one - two).abs();
            if apart < CROOKED {
                continue;
            }
            let said = |at: usize| {
                let e = &elements[at];
                let size = e.text_style.as_ref().map_or(0., |style| style.size);
                format!("{} ({size})", e.text.as_deref().unwrap_or_default())
            };
            found.push(format!(
                "{apart:.1}\t{}\t{}\t{align:?}\t{}",
                said(a),
                said(b),
                elements[row].path
            ));
        }
    }
    found
}

#[test]
fn the_survey_leaves_a_control_centred_beside_a_name_and_detail() {
    let elements = scene("settings-routing-reviewers", SIZE, Some("GPT-6.1 Terra")).elements();
    assert!(
        elements
            .iter()
            .any(|e| shows(e) && e.text.as_deref() == Some("Automatic"))
    );
    let findings = crooked(&elements, &mut HashMap::new());
    assert!(
        !findings
            .iter()
            .any(|line| line.contains("GPT-6.1 Terra") && line.contains("Automatic")),
        "{findings:?}"
    );
}

#[test]
#[ignore = "a survey of every scene, run by hand"]
fn every_scene() {
    let Ok(out) = std::env::var("SURVEY_OUT") else {
        return;
    };
    let shards = std::thread::available_parallelism().map_or(4, |n| n.get());
    let scenes: Vec<_> = crate::scene_table::picture_scenes()
        .iter()
        .map(|(name, _)| *name)
        .collect();
    let seen: Mutex<BTreeSet<String>> = Mutex::default();
    let report: Mutex<String> = Mutex::default();
    std::thread::scope(|scope| {
        for shard in 0..shards {
            let (scenes, seen, report) = (&scenes, &seen, &report);
            let survey = move || {
                let mut known = HashMap::new();
                for name in scenes.iter().skip(shard).step_by(shards) {
                    let drawn = std::panic::catch_unwind(|| scene(name, SIZE, None).elements());
                    let Ok(elements) = drawn else {
                        let _ = writeln!(report.lock().unwrap(), "panic\t{name}");
                        continue;
                    };
                    let mut finds = Vec::new();
                    for e in elements.iter().filter(|e| shows(e)) {
                        if let Some(words) = &e.text {
                            finds.push(("words", words.clone()));
                            if e.text_cut {
                                finds.push(("cut", words.clone()));
                            }
                        } else if let Some(label) = &e.label {
                            finds.push(("label", label.clone()));
                        }
                    }
                    let lines = crooked(&elements, &mut known);
                    finds.extend(lines.into_iter().map(|line| ("crooked", line)));
                    for (kind, words) in finds {
                        let words = words.replace('\n', "\u{23ce}");
                        if seen.lock().unwrap().insert(format!("{kind}\t{words}")) {
                            let _ = writeln!(report.lock().unwrap(), "{kind}\t{name}\t{words}");
                        }
                    }
                }
            };
            std::thread::Builder::new()
                .stack_size(256 << 20)
                .spawn_scoped(scope, survey)
                .expect("a survey thread starts");
        }
    });
    let mut lines: Vec<_> = report
        .into_inner()
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    lines.sort();
    std::fs::write(out, lines.join("\n") + "\n").expect("the survey is written");
}
