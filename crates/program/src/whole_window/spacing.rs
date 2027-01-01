//! Measure the shipped program's scenes, including the pages drawn by area
//! crates. Use the same Linux font and window metrics as the reference pictures.
#![cfg(target_os = "linux")]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Instant;

use alfonso_desktop::Scene;
use alfonso_desktop::test_support::spacing::{Kind, describe, measure, scene_light};

mod input;
mod repaired;

const SIZES: [(f32, f32); 2] = [(1280., 860.), (980., 640.)];

struct Result {
    findings: BTreeMap<Kind, Vec<String>>,
    measured: usize,
}

fn survey(scenes: &[Scene], sizes: &[(f32, f32)], frames: usize) -> Result {
    let started = Instant::now();
    let shards = std::thread::available_parallelism().map_or(2, |n| n.get().min(4));
    let results = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..shards)
            .map(|from| {
                std::thread::Builder::new()
                    .stack_size(32 << 20)
                    .spawn_scoped(scope, move || {
                        let mut result = Result {
                            findings: BTreeMap::new(),
                            measured: 0,
                        };
                        for &(name, draw) in scenes.iter().skip(from).step_by(shards) {
                            for &size in sizes {
                                let mut rt = scene_light(draw, size, frames);
                                input::play(&mut rt, name, size);
                                let elements = rt.elements();
                                let measured = measure(&elements, size);
                                assert!(
                                    !measured.boxes.is_empty(),
                                    "{name} at {size:?} drew no boxes"
                                );
                                result.measured += 1;
                                for f in measured.findings {
                                    let e = &elements[f.element];
                                    let other = f.other.map_or_else(String::new, |n| {
                                        format!("; next to {}", describe(&elements[n]))
                                    });
                                    let gap = f
                                        .gap
                                        .map_or_else(String::new, |gap| format!("; gap {gap:.1}"));
                                    let room = f
                                        .room
                                        .map(|n| {
                                            if n.is_finite() {
                                                format!("{n:.1}")
                                            } else {
                                                "—".to_owned()
                                            }
                                        })
                                        .join(" / ");
                                    result.findings.entry(f.kind).or_default().push(format!(
                                        "{name} {}×{}: {:?} — {} — {room}{other}{gap}",
                                        size.0,
                                        size.1,
                                        f.rule,
                                        describe(e),
                                    ));
                                }
                            }
                        }
                        result
                    })
                    .expect("a survey thread starts")
            })
            .collect();
        workers
            .into_iter()
            .map(|worker| worker.join().expect("a scene draws"))
            .collect::<Vec<_>>()
    });
    let mut result = Result {
        findings: BTreeMap::new(),
        measured: 0,
    };
    for shard in results {
        result.measured += shard.measured;
        for (kind, lines) in shard.findings {
            result.findings.entry(kind).or_default().extend(lines);
        }
    }
    assert_eq!(result.measured, scenes.len() * sizes.len());
    for lines in result.findings.values_mut() {
        lines.sort_unstable();
    }
    println!(
        "Measured {} scene/size pairs in {:.1?}",
        result.measured,
        started.elapsed()
    );
    result
}

#[test]
#[ignore = "script/spacing-survey measures all scenes before release"]
fn spacing_release_survey() {
    super::set_areas();
    let result = survey(super::picture_scenes(), &SIZES, 8);
    let mut report = String::from(
        "# Spacing candidates\n\nTop / right / bottom / left, in points. Compare with the pictures before treating a candidate as a fault.\n",
    );
    for (kind, lines) in result.findings {
        let heading = format!("{kind:?}: {}", lines.len());
        writeln!(report, "\n## {heading}\n").unwrap();
        for line in lines {
            writeln!(report, "- {line}").unwrap();
        }
        println!("{heading}");
    }
    if let Some(path) = std::env::var_os("SPACING_OUT") {
        std::fs::write(path, report).expect("write spacing report");
    } else {
        print!("{report}");
    }
}
