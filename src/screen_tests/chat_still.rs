//! The words a person is reading stand still. What arrives in an open chat
//! joins at its end, and the rest makes room for it smoothly. Each test plays
//! a chat at sixty frames a second and follows every row from one frame to
//! the next, since a picture taken once all has settled shows no hop.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::chat_replay::Replay;
use super::chat_steps::{block, page, replay, tool, word};
use super::*;
use crate::chat::levels::Level;

mod changed;
mod harness;
pub(super) mod listed;
mod moved;
mod nothing_new;
mod pinned;
mod refused_effort;
mod refused_reset;
mod restore_unknown;
mod restore_waiters;
mod standing;
mod stopped;

const FRAME: f64 = 1. / 60.;
/// The farthest a row may go in one frame, in points. Rune's growth goes at
/// most 16 points a frame, and the words that appear meanwhile add a little.
/// A row that is put in at once is taller than this.
const STEP: f32 = 24.;
/// How far the rows have to go in all before something counts as having
/// pushed them, in points.
const PUSH: f32 = 17.;

/// The one chat that a window draws: the key of what it is scrolled in, where
/// that stands, and the path of the list of its rows. Its pane can be a Fonso's
/// or a quick session's.
struct List {
    viewport: String,
    rect: [f32; 4],
    path: String,
}

fn list_of(rt: &Runtime<App>) -> Option<List> {
    let elements = rt.elements();
    let is_list = |key: &str| {
        let pane = key.strip_prefix("rows-");
        pane.is_some_and(|pane| pane.parse::<u64>().is_ok())
    };
    let list = elements
        .iter()
        .find(|e| !e.exiting && e.key.as_deref().is_some_and(is_list))?;
    let above = std::iter::successors(list.parent, |at| elements[*at].parent);
    let viewport = above
        .map(|at| &elements[at])
        .find(|above| above.key.is_some())?;
    Some(List {
        viewport: viewport.key.clone()?,
        rect: viewport.rect,
        path: list.path.clone(),
    })
}

/// The rows in sight, by key, with where each starts.
fn rows(rt: &Runtime<App>) -> BTreeMap<String, f32> {
    let elements = rt.elements();
    let Some(list) = list_of(rt) else {
        let keys: Vec<_> = elements.iter().filter_map(|e| e.key.as_deref()).collect();
        let words: Vec<_> = elements.iter().filter_map(|e| e.text.as_deref()).collect();
        panic!("no chat is drawn, but {keys:?} and {words:?}");
    };
    let [_, top, _, height] = list.rect;
    let inside = format!("{}/", list.path);
    elements
        .iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| {
            let key = element.path.strip_prefix(&inside)?;
            let [_, y, _, h] = element.rect;
            let shown = !key.contains('/') && y + h > top && y < top + height;
            shown.then(|| (key.to_owned(), y))
        })
        .collect()
}

/// What a person reads of a chat, from one frame to the next. A row can get
/// another key when its message is stored, so [`watch_for`]'s comparison by
/// key misses a passage that goes and comes back, or stands elsewhere, under
/// a new one. This follows the words themselves.
#[derive(Default)]
struct Words {
    /// The start of each passage in sight, and where it stands.
    before: BTreeMap<String, f32>,
    /// Passages that went from the middle of the chat, and when.
    gone: BTreeMap<String, String>,
    faults: Vec<String>,
}

impl Words {
    /// How much of a passage tells it from the others.
    const START: usize = 24;

    fn see(&mut self, rt: &Runtime<App>, what: &str) {
        let Some(list) = list_of(rt) else {
            return;
        };
        let [_, top, _, height] = list.rect;
        let inside = format!("{}/", list.path);
        let mut every: BTreeMap<String, Vec<f32>> = BTreeMap::new();
        for element in rt.elements() {
            let row = element.path.strip_prefix(&inside);
            let foot = |row: &str| FOOT.contains(&row.split('/').next().unwrap());
            let [_, y, _, h] = element.rect;
            if let (Some(row), Some(words)) = (row, element.text.as_deref())
                && !element.exiting
                && !foot(row)
                && y + h > top
                && y < top + height
            {
                // Passages shorter than this are times, sizes and counts,
                // which change in place.
                let start: String = words.chars().take(Self::START).collect();
                if start.chars().count() >= 14 {
                    every.entry(start).or_default().push(y);
                }
            }
        }
        // A passage being written starts with what it showed before.
        let stands = |start: &str| {
            let first: String = start.chars().take(14).collect();
            every.keys().any(|now| now.starts_with(&first))
        };
        for (start, y) in &self.before {
            // One that leaves at the top was pushed out of sight.
            if !stands(start) && *y > top + 60. {
                self.gone.insert(start.clone(), what.to_owned());
            }
        }
        // Where the same words stand twice, neither can be followed.
        let now: BTreeMap<String, f32> = every
            .iter()
            .filter(|(_, places)| places.len() == 1)
            .map(|(start, places)| (start.clone(), places[0]))
            .collect();
        for start in now.keys() {
            if let Some(went) = self.gone.remove(start) {
                self.faults
                    .push(format!("“{start}” went at {went} and came back at {what}"));
            }
        }
        let both: Vec<_> = self
            .before
            .iter()
            .filter_map(|(start, was)| Some((start, *was, *now.get(start)?)))
            .collect();
        for (one, was, is) in &both {
            for (other, other_was, other_is) in &both {
                if other_was - was > 4. && is - other_is > 4. {
                    self.faults
                        .push(format!("“{one}” passed “{other}” at {what}"));
                }
            }
        }
        self.before = now;
    }
}

/// One frame at sixty a second. The words that came appear by the same clock.
fn tick(rt: &mut Runtime<App>) {
    let at = rt.state.test_reveal_at;
    let at = at.unwrap_or_else(std::time::Instant::now);
    rt.state.test_reveal_at = Some(at + std::time::Duration::from_secs_f64(FRAME));
    // The clock is no part of the window's state, so nothing else says that it
    // has gone on.
    rt.invalidate();
    rt.frame(FRAME);
}

/// What a second of frames showed: the farthest any row went in one frame and
/// which one, and how far the rows went in all.
struct Seen {
    step: f32,
    row: String,
    way: f32,
}

/// The rows that stand under everything the chat says: the Working line and
/// the chat's end. While a chat doesn't fill its pane they go down at once
/// with what is put above them, and the words above stand still.
const FOOT: [&str; 2] = ["now", "end"];

/// Runs a second and holds the rows to their order: none may pass another
/// while both are in sight.
fn watch(rt: &mut Runtime<App>, what: &str) -> Seen {
    watch_for(rt, what, 60, &mut Words::default())
}

fn watch_for(rt: &mut Runtime<App>, what: &str, frames: usize, words: &mut Words) -> Seen {
    let first = rows(rt);
    let mut before = first.clone();
    let mut seen = Seen {
        step: 0.,
        row: String::new(),
        way: 0.,
    };
    for _ in 0..frames {
        tick(rt);
        words.see(rt, what);
        let now = rows(rt);
        let both: Vec<_> = before
            .iter()
            .filter_map(|(key, was)| Some((key, *was, *now.get(key)?)))
            .collect();
        for (key, was, is) in &both {
            if !FOOT.contains(&key.as_str()) && (is - was).abs() > seen.step {
                seen.step = (is - was).abs();
                seen.row = (*key).clone();
            }
            for (other, other_was, other_is) in &both {
                assert!(
                    was.total_cmp(other_was) == is.total_cmp(other_is)
                        || (was - other_was).abs() < 0.5,
                    "{what}: {key} passed {other}"
                );
            }
        }
        before = now;
    }
    for (key, was) in &first {
        if let Some(is) = before.get(key) {
            seen.way = seen.way.max((is - was).abs());
        }
    }
    seen
}

const THOUGHT: &str = "The machine may still be asleep, so the first command could take a while. \
    If it does, the second one waits for it, and the order of the two answers says nothing about \
    which of them was faster. ";

#[test]
fn what_arrives_glides_in_at_the_end() {
    for level in [Level::Everything, Level::Activity] {
        let mut replay = replay(level).moving();
        let mut glided = 0;
        let thinking: Vec<Value> = (0..12).map(|_| word(0, THOUGHT)).collect();
        // Enough to fill the pane, so that its end has something to push up.
        replay.display(&[block(0, "reasoning")]);
        replay.display(&thinking);
        replay.display(&[block(1, "text"), word(1, &THOUGHT.repeat(14))]);
        for _ in 0..240 {
            tick(&mut replay.rt);
        }
        // The next places of the message, one after the other.
        for call in (2..26).step_by(2) {
            let arrivals: [(&str, Vec<Value>); 3] = [
                ("a call", vec![block(call, "tool"), tool(call, false)]),
                ("its end", vec![tool(call, true)]),
                (
                    "a passage",
                    vec![block(call + 1, "text"), word(call + 1, &THOUGHT.repeat(3))],
                ),
            ];
            for (what, frames) in arrivals {
                replay.display(&frames);
                let seen = watch(&mut replay.rt, what);
                assert!(
                    seen.step <= STEP,
                    "{what} at {level:?} moved {} by {} points in one frame",
                    seen.row,
                    seen.step
                );
                glided += usize::from(seen.way > PUSH);
            }
        }
        assert!(glided > 3, "nothing pushed the rows at {level:?}: {glided}");
    }
}
