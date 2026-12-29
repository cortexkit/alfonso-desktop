//! Pictures of the card about two computers with one identity. Registered in
//! `scene_table.rs`.

use super::super::hub_move::scenes::household;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-identity", |s| {
        household(s, false, |inventory| {
            inventory.identity_in_use_elsewhere = true;
        });
    }),
    ("computers-identity-narrow", |s| {
        household(s, true, |inventory| {
            inventory.identity_in_use_elsewhere = true;
        });
    }),
];
