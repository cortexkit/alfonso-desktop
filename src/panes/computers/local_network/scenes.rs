//! Pictures of the line under this computer's row while macOS refuses it the
//! local network, over the example computers of the other Computers pictures.
//! Registered in `scene_table.rs`.

use super::super::{Storyboard, storyboard};
use super::stand_in;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-local-network", |s| show(s, Storyboard::Rest)),
    // This computer's row is open, so the line stands above its facts.
    ("computers-local-network-open", |s| {
        show(s, Storyboard::ThisComputer)
    }),
    // A paired computer's row is open, and has no such line.
    ("computers-local-network-narrow", |s| {
        show(s, Storyboard::Narrow)
    }),
];

fn show(s: &mut App, which: Storyboard) {
    storyboard(s, which);
    stand_in(s, true);
}
