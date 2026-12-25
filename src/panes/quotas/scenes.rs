//! Pictures of the Usage pane in a page that leaves it little width, beside
//! an empty pane: at the least width it can take, a little wider, and with
//! an account whose provider doesn't measure its pools.

use alfonso_core::views::{Component, Extent, Node, row};

use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("usage-narrow-240", |s| {
        one_provider(s);
        beside(s, 240.);
    }),
    ("usage-narrow-292", |s| {
        one_provider(s);
        beside(s, 292.);
    }),
    ("usage-narrow-unmetered-240", |s| {
        super::unmetered_scene(s);
        beside(s, 240.);
    }),
];

/// The pinned readings of the provider with a used-up limit and credit. A
/// narrow pane stacks the providers' tiles, and those of all the pinned
/// providers would fill a small window before the first limit.
fn one_provider(s: &mut App) {
    crate::live_quota_readings(s);
    s.data
        .quotas
        .entries
        .retain(|entry| entry.provider == "codex");
}

/// The Usage pane, `width` points wide, beside an empty pane that takes the
/// rest of the window.
pub(super) fn beside(s: &mut App, width: f32) {
    // What a page keeps clear between two panes comes off the first one's
    // width.
    const BETWEEN: f32 = 8.;
    *s.windows.scene_mut().rail_open = false;
    s.set_shown_root(row(vec![
        (
            Node::pane(2, Component::Quotas),
            Extent::Px(width + BETWEEN),
        ),
        (Node::pane(3, Component::Empty), Extent::Fr(1.)),
    ]));
}
