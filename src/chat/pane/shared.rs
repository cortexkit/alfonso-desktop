//! A chat's parts, which every pane that shows the chat makes its rows
//! from, and the last few changes to them.

use std::cell::{Ref, RefCell};
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;

use super::super::call_facts::HeldFacts;
use super::super::items::{Entry, Item, Trailing};
use super::super::rows::{Parts, Touched};

/// How many changes are kept for the panes that haven't taken them yet. A
/// pane takes each at the poll that brings it, so only one that was out of
/// sight can miss more; it then goes over the whole chat once.
const KEPT: usize = 32;

/// The parts of one chat. The chat's own reader and the reader of each pane
/// on it hold the same ones, and only the chat changes them.
#[derive(Clone, Default)]
pub(super) struct SharedParts(Rc<RefCell<Parts>>);

impl SharedParts {
    pub fn get(&self) -> Ref<'_, Parts> {
        self.0.borrow()
    }

    pub fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// What a chat is made of, as its panes take it.
#[derive(Default)]
pub(super) struct Shared {
    pub parts: SharedParts,
    /// Whether the chat holds anything, shown or not.
    pub any: bool,
    log: Log,
}

/// The last changes of a chat's parts, each with its number.
#[derive(Default)]
struct Log {
    last: VecDeque<Touched>,
    /// The number of the last one. The first has the number 1.
    number: u64,
}

impl Shared {
    /// Takes the chat's items, the first `held` of which are its own and not
    /// messages on their way. `live` is whether the Alfonso works. Returns
    /// whether they changed.
    pub fn take(&mut self, items: &[Item], held: usize, live: bool, facts: &HeldFacts) -> bool {
        let open = if live {
            still_open(&items[..held.min(items.len())])
        } else {
            HashSet::new()
        };
        let touched = self
            .parts
            .0
            .borrow_mut()
            .take(items, &|key| open.contains(key), facts);
        self.any = !items.is_empty();
        self.log.note(touched)
    }

    /// Takes `facts` in place of the ones held `before`, and has the calls
    /// they word say what they are now.
    pub fn reword(&mut self, before: &HeldFacts, facts: &HeldFacts) {
        let calls: HashSet<&str> = [
            (&before.records, &facts.records),
            (&before.starts, &facts.starts),
        ]
        .into_iter()
        .flat_map(|(old, new)| differing(old, new))
        .collect();
        let pins = differing(&before.summaries, &facts.summaries);
        let (records, views) = {
            let mut parts = self.parts.0.borrow_mut();
            (parts.records(calls, facts), parts.views(pins, facts))
        };
        self.log.note(records);
        self.log.note(views);
    }

    /// The number of the last change.
    pub fn number(&self) -> u64 {
        self.log.number
    }

    /// The changes after the one with `number` as one, and whether they are
    /// all there.
    pub fn since(&self, number: u64) -> (Touched, bool) {
        let missed = usize::try_from(self.log.number.saturating_sub(number)).unwrap_or(usize::MAX);
        let held = self.log.last.len();
        let changes = self.log.last.range(held.saturating_sub(missed)..).cloned();
        (
            changes.reduce(Touched::and).unwrap_or_default(),
            missed <= held,
        )
    }
}

impl Log {
    fn note(&mut self, touched: Touched) -> bool {
        if touched.is_empty() {
            return false;
        }
        self.number += 1;
        if self.last.len() == KEPT {
            self.last.pop_front();
        }
        self.last.push_back(touched);
        true
    }
}

/// The keys whose values differ between two maps.
fn differing<'a, V: PartialEq>(
    old: &'a std::collections::BTreeMap<String, V>,
    new: &'a std::collections::BTreeMap<String, V>,
) -> impl Iterator<Item = &'a str> {
    let changed = new
        .iter()
        .filter(|(key, value)| old.get(*key) != Some(*value));
    let gone = old.keys().filter(|key| !new.contains_key(*key));
    changed.map(|(key, _)| key).chain(gone).map(String::as_str)
}

/// The keys of the parts of a reply being written that likely change next:
/// the calls that still run, and the last thing of all. A part this misses
/// costs its stretch once more, and nothing else.
fn still_open(items: &[Item]) -> HashSet<&str> {
    let entries = items.iter().flat_map(|item| match item {
        Item::Work { entries, .. } => entries.as_slice(),
        _ => &[],
    });
    let running = entries.filter_map(|entry| match entry {
        Entry::Call(call) => {
            matches!(call.trailing, Some(Trailing::Running { .. })).then_some(call.id.as_str())
        }
        _ => None,
    });
    let last = match items.last() {
        Some(Item::Work { entries, .. }) => entries.last().map(Entry::id),
        last => last.map(Item::id),
    };
    running.chain(last).collect()
}
