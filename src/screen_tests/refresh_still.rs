//! What a person looks at stays as it is while the data under it is read
//! again. A page is drawn until it rests; then one source of its data goes
//! through what a source goes through in a day: a read starts, it takes a
//! while, the same answer comes, a read fails once, a watch ends and opens
//! again, a link goes and comes back. Every frame drawn meanwhile is compared
//! with the page at rest: which elements stand where, in which words and
//! colours, what is picked, open, scrolled and where the keyboard is. None of
//! these changes the data, so none may change the page.
//!
//! [`Still`] does the comparing, for any window. The tests use it on pages of
//! the busy sample fleet (`pages.rs`), on the panes and dialogs of a Fonso
//! read over a connection that a recorder answers (`rig.rs` and those that use
//! it), and on the scenes of the dialogs (`scenes.rs`).

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use rune::{ElementInfo, Runtime};

use crate::state::App;

mod pages;
mod rig;
mod scenes;

const FRAME: f64 = 1. / 60.;
/// How many elements a finding names of those that went, came or changed.
const NAMED: usize = 12;

/// One element, as far as a person can see it or a screen reader says it.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    role: &'static str,
    label: Option<String>,
    text: Option<String>,
    help: Option<String>,
    description: Option<String>,
    rect: [f32; 4],
    visible: [f32; 4],
    scrolled: [f32; 2],
    fill: [f32; 4],
    border: Option<[f32; 4]>,
    ink: Option<[f32; 4]>,
    opacity: f32,
    focused: bool,
    selected: bool,
    expanded: Option<bool>,
    disabled: bool,
    exiting: bool,
}

impl Seen {
    fn of(e: &ElementInfo) -> Self {
        let color = |c: rune::Color| [c.r, c.g, c.b, c.a];
        Self {
            role: e.role,
            label: e.label.clone(),
            text: e.text.clone(),
            help: e.help.clone(),
            description: e.description.clone(),
            // What is scrolled out of sight or not built yet is measured
            // roughly, and nobody sees it.
            rect: if e.rect[2..] == e.visible[2..] {
                e.rect
            } else {
                e.visible
            },
            visible: e.visible,
            scrolled: e.scrolled,
            fill: color(e.fill),
            border: e.border_color.map(color),
            ink: e.text_color.map(color),
            opacity: e.opacity * e.layer_opacity,
            focused: e.focused,
            selected: e.item_selected,
            expanded: e.expanded,
            disabled: e.disabled,
            exiting: e.exiting,
        }
    }

    /// Whether anything of it is on the screen. A list keeps rows built that
    /// are out of sight, and how many it keeps is no one's to see.
    fn in_sight(&self) -> bool {
        self.visible[2] > 0. && self.visible[3] > 0. && self.opacity > 0.
    }

    /// All of it but what says that a control can't be used now.
    fn undimmed(&self) -> Self {
        Self {
            fill: [0.; 4],
            border: None,
            ink: None,
            opacity: 1.,
            disabled: false,
            ..self.clone()
        }
    }

    fn words(&self) -> &str {
        self.text
            .as_deref()
            .or(self.label.as_deref())
            .unwrap_or_default()
    }

    /// What differs between the two, by name.
    fn differs(&self, now: &Self) -> String {
        let mut what = Vec::new();
        let mut say = |name: &str, was: String, is: String| {
            if was != is {
                what.push(format!("{name} {was} → {is}"));
            }
        };
        macro_rules! compare {
            ($($field:ident),*) => {
                $(say(
                    stringify!($field),
                    format!("{:?}", self.$field),
                    format!("{:?}", now.$field),
                );)*
            };
        }
        compare!(
            role,
            label,
            text,
            help,
            description,
            rect,
            visible,
            scrolled,
            fill,
            border,
            ink,
            opacity,
            focused,
            selected,
            expanded,
            disabled,
            exiting
        );
        what.join(", ")
    }
}

type Page = BTreeMap<String, Seen>;

/// The key around a control that sends names what it was drawn for: the
/// exact chat and link, or the review. A press begun for one then never
/// counts for another. A new link renews it on purpose, and the control
/// looks the same.
fn without_destination(path: &str) -> String {
    const BOUND: [&str; 4] = ["-for-", "approval-actions-", "review-", "persona-save-"];
    let parts: Vec<&str> = path
        .split('/')
        .map(|part| {
            let bound = BOUND.iter().find_map(|name| {
                let at = part.find(name)?;
                Some(&part[..at + name.len()])
            });
            bound.unwrap_or(part)
        })
        .collect();
    parts.join("/")
}

/// The elements in sight, by their path, and the one with the keyboard
/// wherever it is. `within` names the elements whose contents count; with
/// none the whole window does.
fn page(rt: &Runtime<App>, within: &[String], leave_out: &[String]) -> Page {
    let mut page = Page::new();
    for e in rt.elements() {
        let mut parts = e.path.split('/');
        let has = |keys: &[String]| {
            e.path
                .split('/')
                .any(|part| keys.iter().any(|key| key == part))
        };
        if parts.next().is_none() || (!within.is_empty() && !has(within)) || has(leave_out) {
            continue;
        }
        let seen = Seen::of(&e);
        if !seen.in_sight() && !seen.focused {
            continue;
        }
        // Two elements can share a path only by a fault of the page's own;
        // both still count.
        let mut path = without_destination(&e.path);
        while page.contains_key(&path) {
            path.push('\'');
        }
        page.insert(path, seen);
    }
    page
}

/// A page at rest and what changed of it since.
pub(super) struct Still {
    place: String,
    within: Vec<String>,
    leave_out: Vec<String>,
    rest: Page,
    /// Whether what sends may stand dimmed now, as it does while there is
    /// no link to send over.
    dims: bool,
    faults: Vec<String>,
}

impl Still {
    /// Draws `rt` until nothing moves, and takes that as the page at rest.
    /// `within` are the keys of the parts that count, none for all of it.
    pub(super) fn of(rt: &mut Runtime<App>, place: &str, within: &[String]) -> Self {
        Self::without(rt, place, within, &[])
    }

    /// The same, without the parts keyed in `leave_out`.
    pub(super) fn without(
        rt: &mut Runtime<App>,
        place: &str,
        within: &[String],
        leave_out: &[String],
    ) -> Self {
        Self::rested(rt, place, within, leave_out)
            .unwrap_or_else(|| panic!("{place}: nothing of {within:?} is drawn and at rest"))
    }

    /// The same, or none when nothing of it is drawn or it never rests.
    pub(super) fn rested(
        rt: &mut Runtime<App>,
        place: &str,
        within: &[String],
        leave_out: &[String],
    ) -> Option<Self> {
        let mut before = Page::new();
        let mut same = 0;
        for _ in 0..240 {
            rt.frame(FRAME);
            let now = page(rt, within, leave_out);
            same = if now == before { same + 1 } else { 0 };
            before = now;
            if same == 6 {
                break;
            }
        }
        (same == 6 && !before.is_empty()).then(|| Self {
            place: place.to_owned(),
            within: within.to_vec(),
            leave_out: leave_out.to_vec(),
            rest: before,
            dims: false,
            faults: Vec::new(),
        })
    }

    /// Takes the page as it is now, once it rests, for the page at rest.
    pub(super) fn rest_anew(&mut self, rt: &mut Runtime<App>) {
        if let Some(now) = Self::rested(rt, &self.place, &self.within, &self.leave_out) {
            self.rest = now.rest;
        }
    }

    /// From now on, whether controls may stand dimmed in their places.
    pub(super) fn may_dim(&mut self, dims: bool) {
        self.dims = dims;
    }

    /// Does `run`, then draws a few frames, and notes the first that differs
    /// from the page at rest.
    pub(super) fn during(
        &mut self,
        rt: &mut Runtime<App>,
        what: &str,
        run: impl FnOnce(&mut Runtime<App>),
    ) {
        run(rt);
        let mut fault = self.compare(rt);
        for _ in 0..4 {
            rt.frame(FRAME);
            fault = fault.or_else(|| self.compare(rt));
        }
        self.note(rt, what, fault);
    }

    /// Draws frames until `done`, for at most thirty seconds, and a few more,
    /// and notes the first that differs from the page at rest.
    pub(super) fn until(
        &mut self,
        rt: &mut Runtime<App>,
        what: &str,
        mut done: impl FnMut(&Runtime<App>) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut fault = None;
        let mut after = 0;
        while after < 12 {
            rt.frame(FRAME);
            fault = fault.or_else(|| self.compare(rt));
            if done(rt) {
                after += 1;
            } else {
                assert!(
                    Instant::now() < deadline,
                    "{}: {what}: never came to that; {}",
                    self.place,
                    fault.unwrap_or_default()
                );
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        self.note(rt, what, fault);
    }

    /// Keeps `fault`. A page that hasn't come back is the page at rest from
    /// here on, so that one fault isn't found again by every later step.
    fn note(&mut self, rt: &Runtime<App>, what: &str, fault: Option<String>) {
        let Some(fault) = fault else { return };
        let stays = self.compare(rt).is_some();
        let stays = if stays { " (and it stays so)" } else { "" };
        let fault = format!("{} — {what}{stays}:\n{fault}", self.place);
        // Said at once too, for a run that ends before it can say them all.
        println!("MOVED {fault}");
        self.faults.push(fault);
        self.rest = page(rt, &self.within, &self.leave_out);
    }

    /// What differs now, or none.
    fn compare(&self, rt: &Runtime<App>) -> Option<String> {
        let now = page(rt, &self.within, &self.leave_out);
        let same = |was: &Seen, is: &Seen| match self.dims {
            true => was.undimmed() == is.undimmed(),
            false => was == is,
        };
        let still = now.len() == self.rest.len()
            && self
                .rest
                .iter()
                .all(|(path, was)| now.get(path).is_some_and(|is| same(was, is)));
        if still {
            return None;
        }
        let name = |(path, seen): (&String, &Seen)| {
            let end: Vec<&str> = path.rsplit('/').take(3).collect();
            let end: Vec<&str> = end.into_iter().rev().collect();
            let words: String = seen.words().chars().take(60).collect();
            format!("{} {:?} {words:?}", end.join("/"), seen.rect)
        };
        let gone: Vec<String> = self
            .rest
            .iter()
            .filter(|(path, _)| !now.contains_key(*path))
            .map(name)
            .collect();
        let came: Vec<String> = now
            .iter()
            .filter(|(path, _)| !self.rest.contains_key(*path))
            .map(name)
            .collect();
        let changed: Vec<String> = self
            .rest
            .iter()
            .filter_map(|(path, was)| {
                let is = now.get(path).filter(|is| !same(was, is))?;
                Some(format!("{}: {}", name((path, was)), was.differs(is)))
            })
            .collect();
        let mut lines = Vec::new();
        for (word, list) in [("went", gone), ("came", came), ("changed", changed)] {
            if !list.is_empty() {
                lines.push(format!("  {} {word}:", list.len()));
                lines.extend(list.iter().take(NAMED).map(|one| format!("    {one}")));
            }
        }
        Some(lines.join("\n"))
    }

    /// What was found, for a test that looks at several pages.
    pub(super) fn faults(self) -> Vec<String> {
        self.faults
    }
}

/// Fails with everything found, each once.
#[track_caller]
pub(super) fn assert_still(faults: Vec<String>) {
    let faults: BTreeSet<String> = faults.into_iter().collect();
    assert!(
        faults.is_empty(),
        "{} times something moved that only was read again:\n{}",
        faults.len(),
        faults.into_iter().collect::<Vec<_>>().join("\n")
    );
}

/// The keys of the panes the first window shows.
pub(super) fn panes(rt: &Runtime<App>) -> Vec<String> {
    rt.state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .map(|(id, _)| crate::holder::pane_key(id))
        .collect()
}
