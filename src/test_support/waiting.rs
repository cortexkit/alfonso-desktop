//! Watch the controls that a second click could reach while an answer is out.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use rune::Runtime;

use crate::state::App;

type Rect = [f32; 4];
type Frame = BTreeMap<String, Seen>;

struct Seen {
    key: String,
    rect: Rect,
    visible: Rect,
    opacity: f32,
    focused: bool,
    focusable: bool,
    disabled: bool,
    label: Option<String>,
}

const STEP: f64 = 1. / 60.;
const EPSILON: f32 = 0.05;
const LIMIT: Duration = Duration::from_secs(3);

/// A release handle for the next answer from a recorded connection.
pub fn hold_reply(recorder: &super::Recorder, method: &str) -> impl FnOnce() + use<> {
    let release = recorder.pause_reply(method);
    move || {
        release
            .send(())
            .expect("the request is waiting for its reply")
    }
}

fn visible(rt: &Runtime<App>) -> Frame {
    rt.elements()
        .into_iter()
        .filter_map(|e| {
            if e.exiting || e.visible[2] <= 0. || e.visible[3] <= 0. || e.opacity <= 0. {
                return None;
            }
            let seen = Seen {
                key: e.key?,
                rect: e.rect,
                visible: e.visible,
                opacity: e.opacity,
                focused: e.focused,
                focusable: e.focusable,
                disabled: e.disabled,
                label: e.label,
            };
            Some((e.path, seen))
        })
        .collect()
}

fn overlap(a: Rect, b: Rect) -> bool {
    a[0] < b[0] + b[2] - EPSILON && b[0] < a[0] + a[2] - EPSILON
}

fn related_path(a: &str, b: &str) -> bool {
    a.strip_prefix(b).is_some_and(|tail| tail.starts_with('/'))
        || b.strip_prefix(a).is_some_and(|tail| tail.starts_with('/'))
}

fn neighbours(frame: &Frame, path: &str, button: Rect) -> BTreeSet<String> {
    // Under a dialog the page goes on with its own life: a chat there may say
    // that it reads on. Nothing of that moves what the dialog holds.
    let on_page = |path: &str| path.contains("/view/");
    let candidates = frame
        .iter()
        .filter(|(other, _)| !related_path(other, path) && (on_page(path) || !on_page(other)));
    let bottom = button[1] + button[3];
    let below = candidates
        .clone()
        .filter(|(_, e)| e.visible[1] >= bottom - EPSILON && overlap(e.visible, button))
        .min_by(|(_, a), (_, b)| a.visible[1].total_cmp(&b.visible[1]))
        .map(|(_, e)| e.visible);
    candidates
        .filter(|(_, e)| {
            let top = e.visible[1];
            top < bottom - EPSILON || below.is_some_and(|next| top < next[1] + next[3] - EPSILON)
        })
        .map(|(path, _)| path.clone())
        .collect()
}

/// Each drawn frame, kept apart so a control that moves out and back between
/// the press and the answer still leaves evidence.
pub struct Observation {
    key: String,
    path: String,
    before: Frame,
    held: Vec<Frame>,
    requested_at: usize,
    answered: Vec<Frame>,
}

impl Observation {
    /// Differences from the frame before the press, while the answer was held.
    pub fn while_waiting(&self) -> Vec<String> {
        self.changes(&self.held, &[])
    }

    /// Differences for controls named by `keys`, for a page that deliberately
    /// shows a new layer above the one that contains the pressed control.
    pub fn while_waiting_at(&self, keys: &[&str]) -> Vec<String> {
        self.changes(&self.held, keys)
    }

    /// Differences during and after applying the answer. These aren't
    /// necessarily faults: for example, removal can take a row away.
    pub fn after_reply(&self) -> Vec<String> {
        self.changes(&self.answered, &[])
    }

    /// A focused button should stay focused and tell assistive technology
    /// that it can't be pressed, without disappearing from the focus order.
    pub fn waits_with_focus(&self) -> bool {
        self.focus_problem().is_none()
    }

    /// A draft switch can still undo its own choice while a read supplies the options.
    pub fn keeps_usable_focus(&self) -> bool {
        let before = self.before[&self.path].opacity;
        self.held.iter().skip(self.requested_at).all(|frame| {
            frame.get(&self.path).is_some_and(|seen| {
                seen.focused && seen.focusable && !seen.disabled && seen.opacity == before
            })
        })
    }

    pub fn first_and_last_waiting_labels(&self) -> (Option<&str>, Option<&str>) {
        let label = |at: usize| {
            self.held[at]
                .get(&self.path)
                .and_then(|seen| seen.label.as_deref())
        };
        (label(self.requested_at), label(self.held.len() - 1))
    }

    /// What the first frame that didn't keep focus or dim the button showed.
    pub fn focus_problem(&self) -> Option<String> {
        let before = self.before[&self.path].opacity;
        self.held
            .iter()
            .enumerate()
            .skip(self.requested_at)
            .find_map(|(i, frame)| {
                let Some(seen) = frame.get(&self.path) else {
                    return Some(format!("frame {}: {} is missing", i + 1, self.key));
                };
                (!(seen.focused && seen.focusable && seen.disabled && seen.opacity < before)).then(
                    || {
                        format!(
                            "frame {}: {} focused={}, focusable={}, disabled={}, opacity {} → {}",
                            i + 1,
                            self.key,
                            seen.focused,
                            seen.focusable,
                            seen.disabled,
                            before,
                            seen.opacity
                        )
                    },
                )
            })
    }

    fn changes(&self, frames: &[Frame], keys: &[&str]) -> Vec<String> {
        let button = &self.before[&self.path];
        let watched = |frame: &Frame| {
            if keys.is_empty() {
                neighbours(frame, &self.path, button.visible)
            } else {
                frame
                    .iter()
                    .filter(|(_, e)| keys.contains(&e.key.as_str()))
                    .map(|(path, _)| path.clone())
                    .collect()
            }
        };
        let nearby = watched(&self.before);
        let mut found = BTreeSet::new();
        let mut messages = Vec::new();
        for (frame_no, frame) in frames.iter().enumerate() {
            let now_near = watched(frame);
            for path in nearby.union(&now_near) {
                let change = match (self.before.get(path), frame.get(path)) {
                    (Some(before), Some(now)) => {
                        let delta =
                            |a: Rect, b: Rect| std::array::from_fn::<_, 4, _>(|i| b[i] - a[i]);
                        let layout = delta(before.rect, now.rect);
                        let visible = delta(before.visible, now.visible);
                        let changed = |d: Rect| d.iter().any(|d| d.abs() > EPSILON);
                        let (kind, [x, y, w, h]) = if changed(layout) {
                            ("", layout)
                        } else if changed(visible) {
                            ("visible ", visible)
                        } else {
                            continue;
                        };
                        format!(
                            "{path}: {kind}Δx {x:+.2}, Δy {y:+.2}, Δwidth {w:+.2}, Δheight {h:+.2} pt"
                        )
                    }
                    (Some(before), None) => format!("{path}: vanished from {:?}", before.rect),
                    (None, Some(now)) => format!("{path}: appeared at {:?}", now.rect),
                    (None, None) => continue,
                };
                if found.insert(change.clone()) {
                    messages.push(format!("{} frame {}: {change}", self.key, frame_no + 1));
                }
            }
        }
        messages
    }
}

/// `requested` detects the new call in a stand-in that won't answer on its
/// own. `reply` delivers that answer without advancing the window; `settled`
/// looks for its effect, not merely for the absence of work.
pub fn observe(
    rt: &mut Runtime<App>,
    key: &str,
    requested: impl Fn(&Runtime<App>) -> bool,
    reply: impl FnOnce(&mut Runtime<App>),
    settled: impl Fn(&Runtime<App>) -> bool,
) -> Observation {
    observe_with(rt, key, requested, reply, settled, |rt, x, y, held| {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        for _ in 0..2 {
            step(rt, held);
        }
        rt.pointer_up(x, y);
    })
}

/// Starts recording after a deliberate hold, without measuring the hold’s own feedback.
pub fn observe_after_hold(
    rt: &mut Runtime<App>,
    key: &str,
    hold: impl FnOnce(&mut Runtime<App>),
    requested: impl Fn(&Runtime<App>) -> bool,
    reply: impl FnOnce(&mut Runtime<App>),
    settled: impl Fn(&Runtime<App>) -> bool,
) -> Observation {
    observe_with(rt, key, requested, reply, settled, |rt, _, _, _| hold(rt))
}

fn observe_with(
    rt: &mut Runtime<App>,
    key: &str,
    requested: impl Fn(&Runtime<App>) -> bool,
    reply: impl FnOnce(&mut Runtime<App>),
    settled: impl Fn(&Runtime<App>) -> bool,
    press: impl FnOnce(&mut Runtime<App>, f32, f32, &mut Vec<Frame>),
) -> Observation {
    let before = visible(rt);
    let mut matching = before.iter().filter(|(_, e)| e.key == key);
    let (path, button) = matching
        .next()
        .unwrap_or_else(|| panic!("{key} isn't in sight"));
    assert!(
        matching.next().is_none(),
        "{key} has more than one visible match"
    );
    assert!(!button.disabled, "{key} can't be pressed before the test");
    assert!(!requested(rt), "{key} already has a request");
    let path = path.clone();
    let [x, y, w, h] = button.visible;
    let (x, y) = (x + w / 2., y + h / 2.);
    let mut held = Vec::new();
    press(rt, x, y, &mut held);
    until(rt, key, "send a request", requested, &mut held);
    let requested_at = held.len() - 1;
    for _ in 0..36 {
        step(rt, &mut held);
    }
    reply(rt);
    let mut answered = Vec::new();
    until(rt, key, "show the answer", settled, &mut answered);
    for _ in 0..2 {
        step(rt, &mut answered);
    }
    Observation {
        key: key.to_owned(),
        path,
        before,
        held,
        requested_at,
        answered,
    }
}

fn step(rt: &mut Runtime<App>, frames: &mut Vec<Frame>) {
    rt.update(|s, _| super::gate_later(s, STEP));
    rt.frame(STEP);
    frames.push(visible(rt));
}

fn until(
    rt: &mut Runtime<App>,
    key: &str,
    what: &str,
    ready: impl Fn(&Runtime<App>) -> bool,
    frames: &mut Vec<Frame>,
) {
    let limit = Instant::now() + LIMIT;
    loop {
        step(rt, frames);
        if ready(rt) {
            break;
        }
        assert!(Instant::now() < limit, "{key} didn't {what}");
        std::thread::yield_now();
    }
}
