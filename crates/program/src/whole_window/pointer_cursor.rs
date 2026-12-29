//! The hand over everything a press acts on, in every scene there is.

use std::collections::BTreeMap;
use std::time::Instant;

use alfonso_desktop::test_support::pointer::{SIZE, broken};
use alfonso_desktop::test_support::{picture_scenes, settle};

use super::window_of;

/// Draws every scene the app can draw and points at everything in it a
/// press acts on, and over the whole window. It fails on an enabled control
/// that shows the arrow, on a disabled one or a menu's item that shows the
/// hand, and on the hand where nothing a press acts on lies under it.
#[test]
fn every_scene_shows_the_hand_over_what_a_press_acts_on_and_only_there() {
    let started = Instant::now();
    super::set_areas();
    let scenes = picture_scenes();
    let mut found: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for &(name, show) in scenes {
        let mut rt = window_of(SIZE);
        rt.update(|s, _| show(s));
        settle(&mut rt, 4);
        for line in broken(&mut rt, SIZE) {
            found.entry(line).or_default().push(name);
        }
    }
    println!(
        "Pointed at every pressable in {} scenes in {:.1?}",
        scenes.len(),
        started.elapsed()
    );
    let report: Vec<_> = found
        .iter()
        .map(|(line, scenes)| {
            let more = scenes.len().saturating_sub(3);
            let named = scenes
                .iter()
                .take(3)
                .copied()
                .collect::<Vec<_>>()
                .join(", ");
            let more = if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            };
            format!("{line}, in {named}{more}")
        })
        .collect();
    assert!(
        report.is_empty(),
        "{} places break the pointer rule (DESIGN.md, \"One pointer rule\"):\n{}",
        report.len(),
        report.join("\n")
    );
}
