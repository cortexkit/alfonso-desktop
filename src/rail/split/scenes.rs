//! Named pictures of the line between the rail's Alfonsos and places, and of
//! More with the places folded into it. They need no connection to the
//! daemon; draw them at a short window too (1440x700) to see the places
//! fold further.

use alfonso_core::wire::snapshot::Update;

use super::RailSplit;
use crate::Scene;
use crate::state::App;
use crate::title_panel::Focus;

pub(crate) const SCENES: &[Scene] = &[
    ("rail-split-rest", |s| rest(s, false)),
    ("rail-split-handle", |s| {
        rest(s, false);
        s.windows.scene_mut().rail_split.hover = true;
    }),
    ("rail-split-folded", |s| folded(s, false, false)),
    ("rail-split-more", |s| folded(s, false, true)),
    ("rail-split-narrow", |s| folded(s, true, true)),
    ("rail-split-narrow-handle", |s| {
        rest(s, true);
        s.windows.scene_mut().rail_split.hover = true;
    }),
    ("rail-split-narrow-folded", |s| folded(s, true, false)),
];

/// The Focus page with every place in sight, Rooms marked as having
/// something new.
fn rest(s: &mut App, narrow: bool) {
    s.show_page("Focus");
    *s.windows.scene_mut().rail_open = !narrow;
    rooms_with_news(s);
}

/// The line moved down to six place rows, with Usage open and folded into
/// More; `panel` opens More's panel.
fn folded(s: &mut App, narrow: bool, panel: bool) {
    rest(s, narrow);
    s.show_view_keyed("Usage");
    *s.windows.scene_mut().rail_split = RailSplit {
        panel: panel.then(Focus::default),
        ..RailSplit::new(Some(6))
    };
}

/// Every live room has unread posts and none names the person, so Rooms
/// shows its dot.
fn rooms_with_news(s: &mut App) {
    crate::room_readings(s);
    let rows = s
        .data
        .rooms
        .rows
        .values()
        .cloned()
        .map(|mut room| {
            room.unread = Some(2);
            room.mentions = None;
            room
        })
        .collect();
    s.data.apply_rooms(Update::All { rows, at: None });
}
