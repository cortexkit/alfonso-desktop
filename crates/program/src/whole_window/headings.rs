//! Group headings keep clear of the rows under and over them, as `DESIGN.md`
//! asks, in the scenes of every area, and a survey of all that touches.

use alfonso_desktop::test_support::picture_scenes;
use alfonso_desktop::test_support::touches::{cramped_headings, scene, touches};

/// Scenes where a list draws group headings over rows that take a fill
/// when picked or under the pointer, each with the words of one heading it
/// shows. Several have a row picked under a heading.
const GROUPED: &[(&str, &str)] = &[
    ("backup-rest", "Example computer"),
    ("status-page-hover", "OUTER BRAIN"),
    ("06-copy", "AI MODELS"),
    ("story-delete", "API KEYS"),
    ("chat-command-palette", "ASKS"),
    ("magic-context-switch", "STUDIO"),
    ("magic-context-run", "CHANGED · 1"),
    ("workspace-picker", "ALDER STUDIO"),
    ("rail-lists-rest", "BAKEHOUSE"),
    ("rail-lists-project", "bakery-orders"),
    ("projects-project", "FONSOS"),
    ("projects-many", "PROJECTS"),
    ("notices-open", "EARLIER"),
    ("ask-names-long", "FONSOS"),
    ("changes-later", "FILES"),
    ("pane-flow_details-live", "IT MAY CALL"),
    ("details-persona-today", "ON THIS COMPUTER"),
    ("hire-form-private-list", "ON THIS COMPUTER"),
    ("approval-flow-details", "WHAT IT CAN DO"),
    ("approval-connect-rest", "CONNECT WHAT IT NEEDS"),
    ("catalog-package-review", "2 AUTOMATIONS FROM THIS PERSONA"),
    ("model-long", "OpenAI"),
    ("room-actions-long", "WHO MAY JOIN"),
    ("catalog-package-update-details", "USED BY 2 FONSOS"),
    ("catalog-package-ready", "COMPUTERS"),
    ("persona-config-flow-groups", "Automatic"),
    ("add-provider-match", "OTHER WAYS TO ADD"),
    ("settings-rework-routing", "MODULES"),
];

/// A list's group heading keeps `GROUP_BELOW` from the first row under it
/// and `GROUP_ABOVE` from a row above it, at both reference sizes, so a
/// picked or hovered row's fill never runs up to the heading's words.
#[test]
fn group_headings_keep_clear_of_their_rows() {
    super::set_areas();
    let mut cramped = Vec::new();
    for (name, heading) in GROUPED {
        for size in [(1728., 1080.), (1280., 800.)] {
            let rt = scene(name, size, Some(heading));
            cramped.extend(cramped_headings(
                &rt,
                size,
                &format!("{name} at {size:?}"),
                // The list of names floats over the question, whose own
                // headings can come to stand right at its edge.
                |touch| touch.heading && (*name != "ask-names-long" || touch.words == *heading),
            ));
        }
    }
    assert!(
        cramped.is_empty(),
        "group headings too close to their rows:\n{}",
        cramped.join("\n")
    );
}

/// Writes every touch in every scene, at both reference sizes, to the file
/// `NOTHING_TOUCHES_OUT` names: a survey to look through, not a check.
#[test]
#[ignore = "a survey of every scene, run by hand"]
fn survey_every_scene() {
    use std::fmt::Write as _;
    super::set_areas();
    let Ok(out) = std::env::var("NOTHING_TOUCHES_OUT") else {
        return;
    };
    let shards: usize = std::env::var("NOTHING_TOUCHES_SHARDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(8);
    let names: Vec<&'static str> = picture_scenes()
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| {
            std::env::var("NOTHING_TOUCHES_SCENES")
                .map_or(true, |only| only.split(',').any(|one| one == *name))
        })
        .collect();
    let report = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..shards)
            .map(|shard| {
                let names = &names;
                std::thread::Builder::new()
                    .stack_size(256 << 20)
                    .spawn_scoped(scope, move || {
                        let mut lines = String::new();
                        for name in names.iter().skip(shard).step_by(shards) {
                            for size in [(1728., 1080.), (1280., 800.)] {
                                let found = std::panic::catch_unwind(|| {
                                    let rt = scene(name, size, None);
                                    touches(&rt.elements(), size, 8., 2.)
                                });
                                let Ok(found) = found else {
                                    let _ = writeln!(lines, "{}x{}\t{name}\tPANIC", size.0, size.1);
                                    continue;
                                };
                                for t in found {
                                    let _ = writeln!(
                                        lines,
                                        "{}x{}\t{name}\t{:?}\t{:.1}\t{:?}\t{}/{}\t{}\t{}\t{}\t{}\t{:?}\t{:?}",
                                        size.0,
                                        size.1,
                                        t.side,
                                        t.gap,
                                        t.other,
                                        t.heading,
                                        t.size,
                                        t.words.replace(['\t', '\n'], " "),
                                        t.other_role,
                                        t.words_path,
                                        t.other_path,
                                        t.words_box,
                                        t.other_box,
                                    );
                                }
                            }
                        }
                        lines
                    })
                    .expect("a survey thread starts")
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_default())
            .collect::<String>()
    });
    std::fs::write(out, report).expect("the survey is written");
}
