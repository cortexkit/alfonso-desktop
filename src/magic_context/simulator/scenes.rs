//! The Simulator tab's pictures: its three states, one with long names, words and
//! titles, one at a limit above the highest the limit could once be set to
//! (20,000), and one whose field holds a number Magic Context doesn't take.

use crate::source::magic_context::simulator::{Story, scene};

pub(crate) const SCENES: &[crate::Scene] = &[
    ("mc-simulator-rest", |s| scene(s, Story::Rest)),
    ("mc-simulator-limit", |s| scene(s, Story::Limit)),
    ("mc-simulator-limit-only", |s| scene(s, Story::LimitOnly)),
    ("mc-simulator-long", |s| scene(s, Story::Long)),
    ("mc-simulator-high", |s| scene(s, Story::High)),
    ("mc-simulator-out-of-range", |s| scene(s, Story::OutOfRange)),
];
