//! Changes to a task's order for the draft's tests, also ones the page wouldn't
//! offer. The page builds its own in `tasks::Order`.

use crate::wire::ladder_choices::Choice;
use crate::wire::routing_page::{AskedChange, Change, Order};

/// One thing the person does to an order. Places count from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit<'a> {
    /// Takes the entry at `from` and puts it so that it stands at `to`.
    Move {
        from: usize,
        to: usize,
    },
    Remove(usize),
    /// Gives the entry at `at` another thinking level of its model.
    Level {
        at: usize,
        choice: &'a Choice,
    },
    /// Adds a model at the end.
    Add(&'a Choice),
}

/// The change that sends `task`'s whole order after `edit`. None when the
/// order has no such place, or stays as it is.
pub fn change(task: &str, order: &Order, edit: Edit) -> Option<AskedChange> {
    let shown: Vec<String> = order.entries.iter().map(|e| e.value.clone()).collect();
    let mut values = shown.clone();
    match edit {
        Edit::Move { from, to } => {
            if from >= values.len() || to >= values.len() {
                return None;
            }
            let moved = values.remove(from);
            values.insert(to, moved);
        }
        Edit::Remove(at) => {
            if at >= values.len() {
                return None;
            }
            values.remove(at);
        }
        Edit::Level { at, choice } => *values.get_mut(at)? = choice.value.clone(),
        Edit::Add(choice) => values.push(choice.value.clone()),
    }
    (values != shown).then(|| {
        AskedChange::Own(Change::TaskOrder {
            task: task.to_owned(),
            order: values,
        })
    })
}
