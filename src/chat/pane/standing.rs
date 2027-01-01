//! Keeps the measured space of a sending line after its words and controls go.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use rune::El;

use crate::chat::items::Item;
use crate::chat::rows::{Change, ChangeSet, List, What};

#[derive(Default)]
pub(in crate::chat) struct Standing(Rc<RefCell<HashMap<Arc<str>, Line>>>);

#[derive(PartialEq)]
struct Line {
    height: f32,
    empty: bool,
    ended: bool,
}

impl Standing {
    pub(in crate::chat) fn room(&self, name: &str) -> f32 {
        self.0
            .borrow()
            .get(name)
            .filter(|line| line.empty)
            .map_or(0., |line| line.height)
    }

    pub(in crate::chat) fn measure(&self, el: El, name: &Arc<str>, in_flow: bool) -> El {
        let lines = self.0.clone();
        let name = name.clone();
        el.on_layout_any(move |rect, tx| {
            let mut lines = lines.borrow_mut();
            if in_flow && rect[3] > 0. {
                let line = Line {
                    height: rect[3],
                    empty: false,
                    ended: false,
                };
                if lines.get(&name) != Some(&line) {
                    lines.insert(name.clone(), line);
                }
            } else {
                // A short status without controls can sit in the existing gap.
                lines.remove(&name);
            }
            tx.live_only();
        })
    }

    pub(super) fn clear(&mut self) {
        self.0.borrow_mut().clear();
    }

    pub(super) fn turn_ended(&mut self) {
        for line in self.0.borrow_mut().values_mut().filter(|line| line.empty) {
            line.ended = true;
        }
    }

    /// Once the reader scrolls past an empty line, it can close without moving
    /// the row the reader is looking at.
    pub(super) fn out_of_sight(&mut self, list: &List, seen: &Range<usize>) -> bool {
        let mut lines = self.0.borrow_mut();
        let before = lines.len();
        lines.retain(|name, line| {
            !line.empty || list.named(name).is_some_and(|at| seen.contains(&at))
        });
        lines.len() != before
    }

    pub(super) fn apply(
        &mut self,
        list: &mut List,
        changes: ChangeSet,
        seen: &Range<usize>,
        at_end: bool,
    ) {
        let mut lines = self.0.borrow_mut();
        if lines.is_empty() {
            list.apply(changes);
            return;
        }
        let additions: Vec<_> = changes
            .changes
            .iter()
            .filter_map(|change| match change {
                Change::Put { row, was: None, .. }
                    if real(&row.what) && list.place(&row.key).is_none() =>
                {
                    Some(row.key.clone())
                }
                _ => None,
            })
            .collect();
        let any = changes.changes.iter().any(|change| match change {
            Change::Put { row, .. } | Change::Replace { row } => real(&row.what),
            Change::Remove { key } => list
                .place(key)
                .and_then(|at| list.get(at))
                .is_some_and(|held| real(&held.row.what)),
        });
        // Use the last drawn indices before applying insertions. The same index
        // in the new list might belong to a different message.
        if !at_end {
            lines.retain(|name, _| list.named(name).is_some_and(|at| seen.contains(&at)));
        }
        list.apply(changes);
        let newest = additions.iter().filter_map(|key| list.place(key)).max();
        lines.retain(|name, line| {
            let Some(at) = list.named(name) else {
                return false;
            };
            let held = list.get(at).expect("a named row is in the list");
            if held.row.show_standing && sending(&held.row.what) {
                line.empty = false;
                line.ended = false;
                return true;
            }
            // The line saying the Fonso is working and the padding below it
            // are not new messages. Close the space with a new row below, or
            // with the next change if the turn already ended without one.
            let close = at_end && (newest.is_some_and(|next| next > at) || (line.ended && any));
            line.empty = true;
            !close
        });
    }
}

fn real(what: &What) -> bool {
    !matches!(what, What::Now(_) | What::End)
}

fn sending(what: &What) -> bool {
    fn user(item: &Item) -> bool {
        match item {
            Item::User(user) => user.sending.is_some(),
            Item::HandOff { line, .. } => user(line),
            _ => false,
        }
    }
    matches!(what, What::Item(item) if user(item))
}
