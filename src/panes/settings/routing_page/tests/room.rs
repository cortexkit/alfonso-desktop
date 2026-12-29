//! The page in a small window, and in the same window with everything on it
//! enlarged by half: nothing runs past the page's edge or over something
//! else, no name is cut short, and what stands side by side on a wide page
//! goes one under the other. The windows are the page's own scenes.

use rune::ElementInfo;

use super::super::super::scroll;
use super::pictures::{BARS, ENLARGED, SMALL, WIDE, scene};
use super::*;

/// The least of the page that stays in sight over the bar: a row of a list
/// and its control.
const PAGE_LEAST: f32 = 50.;

/// Everything inside one element.
struct Drawn {
    elements: Vec<ElementInfo>,
    root: usize,
}

impl Drawn {
    /// What the page's own scroller holds.
    fn page(rt: &Runtime<App>) -> Self {
        Self::within(rt, &scroll(pane(rt, FIRST), "page")).expect("the page is drawn")
    }

    fn bar(rt: &Runtime<App>) -> Option<Self> {
        Self::within(rt, &part(rt, "bar"))
    }

    fn within(rt: &Runtime<App>, key: &str) -> Option<Self> {
        let elements = rt.elements();
        let is_root = |e: &ElementInfo| !e.exiting && e.key.as_deref() == Some(key);
        let root = elements.iter().position(is_root)?;
        Some(Self { elements, root })
    }

    fn is_in(&self, mut at: usize, root: impl Fn(usize) -> bool) -> bool {
        while let Some(up) = self.elements[at].parent {
            if root(up) {
                return true;
            }
            at = up;
        }
        false
    }

    /// What is drawn there. The table of models has a scroller of its own,
    /// where columns stand past its edge on purpose.
    fn inside(&self) -> impl Iterator<Item = usize> {
        let table = |at: usize| self.elements[at].role == "grid";
        (0..self.elements.len()).filter(move |at| {
            let e = &self.elements[*at];
            !e.exiting && self.is_in(*at, |up| up == self.root) && !self.is_in(*at, table)
        })
    }

    /// The box the words of the element at `at` take. Words that can't be
    /// seen only keep the room of others, so they run over nothing.
    fn words(&self, at: usize) -> Option<[f32; 4]> {
        let e = &self.elements[at];
        let [w, h] = e.text_size.filter(|_| e.opacity > 0.)?;
        let [left, top, _, _] = e.inset;
        (w > 0. && !e.text.as_deref()?.trim().is_empty()).then_some([
            e.rect[0] + left,
            e.rect[1] + top,
            w,
            h,
        ])
    }

    /// The part of `rect`, which the element at `at` takes, that the lists
    /// inside the root show.
    fn unscrolled(&self, mut at: usize, rect: [f32; 4]) -> [f32; 4] {
        let [mut x0, mut y0, w, h] = rect;
        let (mut x1, mut y1) = (x0 + w, y0 + h);
        while let Some(up) = self.elements[at].parent.filter(|up| *up != self.root) {
            let e = &self.elements[up];
            if e.scroll_axes.contains(&true) {
                let [x, y, w, h] = e.rect;
                (x0, y0) = (x0.max(x), y0.max(y));
                (x1, y1) = (x1.min(x + w), y1.min(y + h));
            }
            at = up;
        }
        [x0, y0, (x1 - x0).max(0.), (y1 - y0).max(0.)]
    }
}

fn overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    let along = |a0: f32, a1: f32, b0: f32, b1: f32| a1.min(b1) - a0.max(b0);
    along(a[0], a[0] + a[2], b[0], b[0] + b[2]) > 1.
        && along(a[1], a[1] + a[3], b[1], b[1] + b[3]) > 2.
}

/// The words there that run over other words, or past an edge.
fn faults(drawn: &Drawn) -> Vec<String> {
    let [x, _, w, _] = drawn.elements[drawn.root].rect;
    let words: Vec<_> = drawn
        .inside()
        .filter_map(|at| Some((at, drawn.words(at)?)))
        .collect();
    let mut found = Vec::new();
    let said = |at: usize| drawn.elements[at].text.clone().unwrap_or_default();
    for (i, (at, a)) in words.iter().enumerate() {
        if a[0] < x || a[0] + a[2] > x + w {
            found.push(format!("{:?} runs past the edge", said(*at)));
        }
        let a = drawn.unscrolled(*at, *a);
        for (other, b) in &words[i + 1..] {
            if overlap(a, drawn.unscrolled(*other, *b)) {
                found.push(format!("{:?} runs over {:?}", said(*at), said(*other)));
            }
        }
    }
    for at in drawn.inside() {
        let e = &drawn.elements[at];
        if e.focusable && (e.rect[0] < x - 0.5 || e.rect[0] + e.rect[2] > x + w + 0.5) {
            found.push(format!("{:?} reaches past the edge", e.key));
        }
    }
    found
}

/// Each scene, with real names and with long ones.
#[test]
fn nothing_runs_over_or_past_anything_in_a_small_window() {
    for (name, _) in scenes::SCENES {
        let name = name.trim_start_matches("settings-routing-");
        if name == "advanced" {
            // It is the module's list of settings, which has its own tests.
            continue;
        }
        for (size, _, said) in [WIDE, SMALL, ENLARGED] {
            let drawn = Drawn::page(&scene(name, size));
            let faults = faults(&drawn);
            assert!(faults.is_empty(), "{name}, {said}: {faults:#?}");
            let cut: Vec<_> = drawn
                .inside()
                .filter(|at| drawn.elements[*at].text_cut)
                .map(|at| drawn.elements[at].text.clone())
                .collect();
            let real = !name.ends_with("-long");
            assert!(!real || cut.is_empty(), "{name}, {said}: {cut:?} is cut");
        }
    }
}

/// The bar never takes the page's whole room, however much it lists, and
/// all it says stays on it.
#[test]
fn the_bar_leaves_the_page_in_sight_and_its_words_on_it() {
    for (name, reach) in BARS {
        let mut rt = reach();
        for (size, scale, said) in [SMALL, ENLARGED] {
            rt.set_viewport(size, scale);
            settle(&mut rt, 5);
            let page = Drawn::page(&rt);
            let [_, _, _, room] = page.elements[page.root].rect;
            assert!(room >= PAGE_LEAST, "{name}, {said}: {room} is left");
            let Some(bar) = Drawn::bar(&rt) else {
                continue;
            };
            let [x, y, w, h] = bar.elements[bar.root].rect;
            let inside = x >= 0. && x + w <= size.0 && y + h <= size.1;
            assert!(inside, "{name}, {said}: the bar at {:?}", [x, y, w, h]);
            let faults = faults(&bar);
            assert!(faults.is_empty(), "{name}, {said}: {faults:#?}");
        }
    }
}

/// Where the page's part `name` stands.
#[track_caller]
fn at(rt: &Runtime<App>, name: &str) -> [f32; 4] {
    rect_of(rt, &part(rt, name)).unwrap_or_else(|| panic!("{name} isn't drawn"))
}

#[test]
fn the_map_goes_under_its_sliders_and_cards_stack() {
    let beside = |[_, y, _, h]: [f32; 4], [_, other, _, other_h]: [f32; 4]| {
        y < other + other_h && other < y + h
    };
    for (size, _, said) in [WIDE, SMALL, ENLARGED] {
        let wide = size == WIDE.0;
        let rt = scene("simulation", size);
        let (sliders, map) = (at(&rt, "simulation-eq"), at(&rt, "simulation-map"));
        assert_eq!(beside(sliders, map), wide, "{said}: {sliders:?}, {map:?}");
        assert!(wide || map[1] >= sliders[1] + sliders[3], "{said}");

        let rt = scene("tasks", size);
        let card = at(&rt, &tasks::task_part(DELEGATED));
        let work = at(&rt, &format!("task-shows-{DELEGATED}"));
        // Under the name it starts at the card's own edge.
        assert_eq!(
            work[0] - card[0] < 40.,
            !wide,
            "{said}: {work:?} in {card:?}"
        );
    }
}
