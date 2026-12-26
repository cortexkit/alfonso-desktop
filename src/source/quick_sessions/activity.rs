//! A window can keep the relative order of its sessions while the person is
//! pointing at the list or using its rows with the keyboard.

use alfonso_core::panes::quick_sessions::{RowKey, activity_order_key, held_order};

use super::{Line, WindowChoice};
use crate::shown::Shown;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Hold {
    pointer: bool,
    keyboard: bool,
    order: Vec<RowKey>,
}

impl Hold {
    fn active(&self) -> bool {
        self.pointer || self.keyboard
    }
}

/// Derive the order from current rows, never from their previously drawn
/// contents: titles, ages and activity can change even while their places hold.
pub(crate) fn order(rows: &[Line], hold: &Hold) -> Vec<RowKey> {
    let mut desired: Vec<_> = rows.iter().collect();
    desired.sort_unstable_by(|a, b| {
        activity_order_key(&a.key, a.created_at_ms, a.last_activity_at_ms).cmp(&activity_order_key(
            &b.key,
            b.created_at_ms,
            b.last_activity_at_ms,
        ))
    });
    let desired: Vec<_> = desired.into_iter().map(|line| line.key.clone()).collect();
    if hold.active() {
        held_order(&hold.order, &desired)
    } else {
        desired
    }
}

pub(crate) enum Input {
    Pointer,
    Keyboard,
}

pub(crate) fn input(
    choice: &mut Shown<WindowChoice>,
    input: Input,
    on: bool,
    drawn: &[RowKey],
) -> bool {
    let old = &Shown::peek(choice).activity_hold;
    let (pointer, keyboard) = match input {
        Input::Pointer => (on, old.keyboard),
        Input::Keyboard => (old.pointer, on),
    };
    if (pointer, keyboard) != (old.pointer, old.keyboard) {
        let order = if pointer || keyboard {
            if old.active() {
                old.order.clone()
            } else {
                drawn.to_vec()
            }
        } else {
            Vec::new()
        };
        choice.activity_hold = Hold {
            pointer,
            keyboard,
            order,
        };
        return !pointer && !keyboard;
    }
    false
}

pub(super) fn clear(choice: &mut Shown<WindowChoice>) {
    if Shown::peek(choice).activity_hold.active() {
        choice.activity_hold = Hold::default();
    }
}

/// Keep newly listed sessions in the places they were given when they first
/// appeared. Otherwise their next activity change could move them under the hand.
pub(super) fn refresh(choice: &mut Shown<WindowChoice>, rows: &[Line]) {
    let old = &Shown::peek(choice).activity_hold;
    if old.active() {
        let next = order(rows, old);
        if next != old.order {
            choice.activity_hold.order = next;
        }
    }
}
