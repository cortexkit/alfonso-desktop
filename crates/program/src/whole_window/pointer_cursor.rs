//! The hand over everything a press acts on, in every scene there is.

use std::collections::BTreeMap;
use std::thread;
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
    // Each scene has its own runtime, so pointing in one need not wait for another.
    let shards = thread::available_parallelism().map_or(2, |n| n.get().min(4));
    let mut checked = thread::scope(|scope| {
        let workers: Vec<_> = (0..shards)
            .map(|from| {
                thread::Builder::new()
                    .stack_size(32 << 20)
                    .spawn_scoped(scope, move || {
                        scenes
                            .iter()
                            .enumerate()
                            .skip(from)
                            .step_by(shards)
                            .map(|(index, &(_, show))| {
                                let mut rt = window_of(SIZE);
                                rt.update(|s, _| show(s));
                                settle(&mut rt, 4);
                                (index, broken(&mut rt, SIZE))
                            })
                            .collect::<Vec<_>>()
                    })
                    .expect("a pointer survey thread starts")
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("a scene draws"))
            .collect::<Vec<_>>()
    });
    checked.sort_unstable_by_key(|(index, _)| *index);
    assert_eq!(checked.len(), scenes.len());
    let mut found: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for (row, (index, findings)) in checked.into_iter().enumerate() {
        assert_eq!(row, index, "each scene must be checked exactly once");
        for line in findings {
            found.entry(line).or_default().push(scenes[index].0);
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
