//! What is read again keeps standing. The app asks for everything it shows
//! again and again: on a timer, when a watch says something changed, when a
//! watch ends and opens again, and when the link to the daemon was gone for a
//! moment. None of that is news to the person, so none of it may move, flash,
//! dim or empty anything, or take away what the person has in hand.
//!
//! [`Still`] holds a window to that. It draws a page at rest with something
//! in hand (the keyboard on a control, the pointer over another, the lists
//! scrolled), then a test runs one source of the page through what a refresh
//! can be, and every frame drawn meanwhile is compared with the page at rest.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use rune::Runtime;

use super::settle;
use crate::state::App;

mod live;
mod places;
mod updates;

/// One element as a person sees it.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    role: &'static str,
    label: Option<String>,
    text: Option<String>,
    rect: [f32; 4],
    visible: [f32; 4],
    /// Its fill, border and text colours, the pointer's and the keyboard's
    /// marks included.
    colours: String,
    opacity: f32,
    disabled: bool,
    focused: bool,
    selected: bool,
    expanded: Option<bool>,
    leaving: bool,
}

/// Everything drawn in sight, by the path that names each element. The path
/// holds the keys, so an element made anew under another key shows as one
/// that went and one that came.
type Look = BTreeMap<String, Seen>;

/// How the look names the boxes that a control stands in to be made anew.
const BOXES: [&str; 3] = ["/offer/", "/automatic/", "/settings-order/"];

fn look(rt: &Runtime<App>) -> Look {
    let mut twins: BTreeMap<String, usize> = BTreeMap::new();
    // Three controls stand in a box named for the read they were drawn from,
    // so that a press begun before a new read never acts on what replaced
    // it. The box draws nothing, and its control keeps its own key.
    let named = |path: &str| {
        path.split('/')
            .map(|part| {
                // A key with a mark in it that paths use is written so.
                let part = part.strip_prefix("#!").unwrap_or(part);
                if part.starts_with("offer-") {
                    "offer"
                } else if part
                    .strip_prefix("settings-order-")
                    .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
                {
                    "settings-order"
                } else if part.starts_with("automatic-") && part.matches('-').count() == 2 {
                    "automatic"
                } else {
                    part
                }
            })
            .collect::<Vec<_>>()
            .join("/")
    };
    rt.elements()
        .into_iter()
        .filter(|one| one.visible[2] > 0. && one.visible[3] > 0.)
        .map(|one| {
            let path = named(&one.path);
            let twin = twins.entry(path.clone()).or_default();
            *twin += 1;
            let path = format!("{path}#{twin}");
            let seen = Seen {
                role: one.role,
                label: one.label,
                text: one.text,
                rect: one.rect,
                visible: one.visible,
                colours: format!(
                    "{:?} {:?} {:?}",
                    one.effective_fill, one.border_color, one.text_color
                ),
                opacity: one.opacity,
                disabled: one.disabled,
                focused: one.focused,
                selected: one.item_selected,
                expanded: one.expanded,
                leaving: one.exiting,
            };
            (path, seen)
        })
        .collect()
}

/// The end of a path, which is all a person looking for the element needs.
fn short(path: &str) -> String {
    let parts: Vec<_> = path.split('/').collect();
    parts[parts.len().saturating_sub(4)..].join("/")
}

/// What differs between two frames in a few lines, or none when nothing does.
fn differs(rest: &Look, now: &Look, ignore: &[&str]) -> Option<String> {
    let ignored = |path: &str| ignore.iter().any(|part| path.contains(part));
    let words = |seen: &Seen| {
        seen.text
            .clone()
            .or_else(|| seen.label.clone())
            .unwrap_or_default()
    };
    let mut lines = Vec::new();
    for (path, was) in rest.iter().filter(|(path, _)| !ignored(path)) {
        match now.get(path) {
            None => lines.push(format!("gone: {} “{}”", short(path), words(was))),
            Some(is) if is != was => {
                let mut what = Vec::new();
                if (&was.label, &was.text) != (&is.label, &is.text) {
                    what.push(format!("says “{}”", words(is)));
                }
                if was.rect != is.rect {
                    what.push(format!("stood at {:?}, now {:?}", was.rect, is.rect));
                } else if was.visible != is.visible {
                    what.push(format!("showed {:?}, now {:?}", was.visible, is.visible));
                }
                if was.colours != is.colours {
                    what.push(format!("was {}, now {}", was.colours, is.colours));
                }
                if was.opacity != is.opacity {
                    what.push(format!("opacity {}, now {}", was.opacity, is.opacity));
                }
                for (name, was, is) in [
                    ("disabled", was.disabled, is.disabled),
                    ("focused", was.focused, is.focused),
                    ("selected", was.selected, is.selected),
                    ("leaving", was.leaving, is.leaving),
                ] {
                    if was != is {
                        what.push(format!("{name}: {is}"));
                    }
                }
                if was.expanded != is.expanded {
                    what.push(format!("expanded: {:?}", is.expanded));
                }
                if was.role != is.role {
                    what.push(format!("role {}, now {}", was.role, is.role));
                }
                lines.push(format!(
                    "changed: {} “{}” {}",
                    short(path),
                    words(was),
                    what.join("; ")
                ));
            }
            Some(_) => {}
        }
    }
    for (path, is) in now.iter().filter(|(path, _)| !ignored(path)) {
        if !rest.contains_key(path) {
            lines.push(format!("came: {} “{}”", short(path), words(is)));
        }
    }
    if lines.is_empty() {
        return None;
    }
    let all = lines.len();
    // What went, came or says something else is the cause. What only moved
    // follows from it, and an element without words says least.
    lines.sort_by_key(|line| {
        let moved = line.starts_with("changed") && line.contains("stood at");
        (line.contains("“”"), moved)
    });
    lines.truncate(6);
    if all > lines.len() {
        lines.push(format!("and {} more", all - lines.len()));
    }
    Some(lines.join("\n      "))
}

/// A page at rest and the faults found while its sources were read again.
pub(super) struct Still {
    page: String,
    rest: Look,
    faults: Vec<String>,
}

impl Still {
    /// Puts something in the person's hand on the page the window shows, and
    /// remembers how it then stands.
    pub(super) fn at_rest(rt: &mut Runtime<App>, page: &str) -> Self {
        settle(rt, 6);
        take_in_hand(rt);
        Self::as_it_is(rt, page)
    }

    /// The window at rest as a test left it, with a panel open for example.
    pub(super) fn as_it_is(rt: &mut Runtime<App>, page: &str) -> Self {
        settle(rt, 6);
        let mut rest = look(rt);
        // A page that still finishes its first draw isn't at rest yet.
        for _ in 0..40 {
            rt.frame(1. / 60.);
            let now = look(rt);
            if now == rest {
                break;
            }
            rest = now;
        }
        Self {
            page: page.into(),
            rest,
            faults: Vec::new(),
        }
    }

    /// Whether the page at rest shows `words` somewhere, so that a test can
    /// say that what it refreshes is there to be lost.
    pub(super) fn shows(&self, words: &str) -> bool {
        self.rest
            .values()
            .any(|seen| seen.text.as_deref() == Some(words) || seen.label.as_deref() == Some(words))
    }

    /// Runs one step of a refresh and compares each frame after it with the
    /// page at rest, leaving out the elements whose path holds one of
    /// `ignore`: those that the step really has news for.
    pub(super) fn through(
        &mut self,
        rt: &mut Runtime<App>,
        step: &str,
        ignore: &[&str],
        run: impl FnOnce(&mut Runtime<App>),
    ) {
        run(rt);
        let mut found = None;
        for (n, dt) in [0., 0., 1. / 60., 1. / 60., 0.1, 0.4]
            .into_iter()
            .enumerate()
        {
            if n > 0 {
                rt.invalidate();
                rt.frame(dt);
            }
            let mut now = look(rt);
            if n == 0 {
                // A control in one of these boxes is made anew when its read
                // is. Rune finds the pointer over it one frame later.
                for (path, seen) in &mut now {
                    if let Some(was) = self.rest.get(path)
                        && BOXES.iter().any(|name| path.contains(name))
                    {
                        seen.colours.clone_from(&was.colours);
                    }
                }
            }
            if found.is_none()
                && let Some(what) = differs(&self.rest, &now, ignore)
            {
                found = Some(format!("{step}, frame {n}:\n      {what}"));
            }
        }
        self.faults.extend(found);
    }

    /// What was found, with the page's name.
    pub(super) fn found(self) -> Vec<String> {
        self.faults
            .into_iter()
            .map(|fault| format!("{}: {fault}", self.page))
            .collect()
    }

    pub(super) fn nothing_moved(self) {
        nothing_moved(self.found());
    }
}

pub(super) fn nothing_moved(faults: Vec<String>) {
    assert!(
        faults.is_empty(),
        "{} steps of a refresh changed what stood there:\n  {}",
        faults.len(),
        faults.join("\n  ")
    );
}

/// Scrolls the page's lists a little, gives the keyboard to one of its
/// controls and leaves the pointer over another.
fn take_in_hand(rt: &mut Runtime<App>) {
    let page = page_rect(rt);
    let inside = |[x, y, w, h]: [f32; 4]| {
        x >= page[0] && y >= page[1] && x + w <= page[0] + page[2] && y + h <= page[1] + page[3]
    };
    let lists: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|one| one.scroll_axes[1] && one.visible[3] > 40.)
        .map(|one| one.visible)
        .collect();
    for [x, y, w, h] in lists {
        rt.wheel(x + w / 2., y + h / 2., -30.);
        rt.frame(1. / 60.);
    }
    settle(rt, 4);
    let controls: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|one| {
            one.focusable
                && !one.disabled
                && !one.exiting
                && one.role == "button"
                && one.visible == one.rect
                && inside(one.rect)
        })
        .filter_map(|one| Some((one.key?, one.rect)))
        .collect();
    if let Some((key, _)) = controls.first() {
        let key = key.clone();
        rt.update(move |_, tx| tx.focus(key, false));
        rt.frame(0.);
    }
    let over = controls
        .last()
        .map_or([page[0], page[1], 8., 8.], |one| one.1);
    rt.pointer_move(over[0] + over[2] / 2., over[1] + over[3] / 2.);
}

/// Where the shown page's panes are, or the whole window over a dialog.
fn page_rect(rt: &Runtime<App>) -> [f32; 4] {
    let panes: Vec<_> = rt
        .state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .filter_map(|(id, _)| super::rect_of(rt, &crate::holder::pane_key(id)))
        .collect();
    let edge = |of: fn(&[f32; 4]) -> f32, pick: fn(f32, f32) -> f32| {
        panes.iter().map(of).reduce(pick).unwrap_or_default()
    };
    let (left, top) = (edge(|r| r[0], f32::min), edge(|r| r[1], f32::min));
    let right = edge(|r| r[0] + r[2], f32::max);
    let bottom = edge(|r| r[1] + r[3], f32::max);
    [left, top, right - left, bottom - top]
}

/// Runs `check` for each of `names`, so that one page's failure doesn't hide
/// the others', and fails with everything found.
pub(super) fn on_each<'a>(
    names: impl IntoIterator<Item = &'a str>,
    mut check: impl FnMut(&str) -> Vec<String>,
) {
    let mut faults = Vec::new();
    for name in names {
        match catch_unwind(AssertUnwindSafe(|| check(name))) {
            Ok(found) => faults.extend(found),
            Err(_) => faults.push(format!("{name}: could not be played")),
        }
    }
    nothing_moved(faults);
}

/// A window on the picture scene `name`.
pub(super) fn scene(name: &str) -> Runtime<App> {
    let (_, open) = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"));
    let mut rt = super::window_of((1440., 900.));
    rt.update(|s, _| open(s));
    settle(&mut rt, 4);
    rt
}

/// A refresh that lost its value is found, and so are a control that dims,
/// another key and a list that jumps back; the same frame again is not.
#[test]
fn a_change_of_any_kind_is_seen() {
    let mut rt = scene("settings-updates-mixed");
    let still = Still::at_rest(&mut rt, "Updates");
    assert!(still.shows("Updates"));
    assert_eq!(differs(&still.rest, &look(&rt), &[]), None);
    let one = still.rest.keys().next().unwrap().clone();
    let changes: [fn(&mut Look, &str); 4] = [
        |look, path| drop(look.remove(path)),
        |look, path| look.get_mut(path).unwrap().disabled ^= true,
        |look, path| look.get_mut(path).unwrap().rect[1] += 1.,
        |look, path| {
            let seen = look.remove(path).unwrap();
            look.insert(format!("{path}-2"), seen);
        },
    ];
    for change in changes {
        let mut now = still.rest.clone();
        change(&mut now, &one);
        assert!(differs(&still.rest, &now, &[]).is_some());
    }
}
