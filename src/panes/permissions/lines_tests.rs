//! Where a permission's lines stand: every one has an icon, and its words start
//! after it at one edge; the heading over it has a face large enough to know
//! the Fonso by.

use rune::{ElementInfo, Runtime};

use super::*;
use crate::screen_tests::buttons::scene;

const SCENES: [&str; 4] = [
    "pane-permissions-live",
    "permission-elsewhere-list",
    "permission-everywhere-page",
    "permission-email-replies",
];

fn drawn(rt: &Runtime<App>) -> Vec<ElementInfo> {
    let elements = rt.elements().into_iter();
    elements.filter(|e| !e.exiting).collect()
}

fn inside(outer: [f32; 4], inner: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5
        && inner[1] >= outer[1] - 0.5
        && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
        && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
}

#[test]
fn every_permission_has_an_icon_and_its_lines_start_after_it() {
    for size in [(1440., 900.), (1000., 700.)] {
        for name in SCENES {
            let rt = scene(name, size);
            let elements = drawn(&rt);
            let marks = elements.iter().filter_map(|e| {
                let card = e.key.as_deref()?.strip_suffix("-mark")?;
                Some((e.rect, card.to_owned()))
            });
            let mut cards = 0;
            for (mark, card) in marks {
                cards += 1;
                assert_eq!(mark[2], PERMISSION_TILE, "{card} in {name}");
                let card = elements
                    .iter()
                    .find(|e| e.key.as_deref() == Some(card.as_str()))
                    .unwrap();
                let path = format!("{}/", card.path);
                let words: Vec<_> = elements
                    .iter()
                    .filter(|e| {
                        e.text.is_some() && e.path.starts_with(&path) && inside(card.rect, e.rect)
                    })
                    .collect();
                let edge = mark[0] + MARKED;
                for line in &words {
                    assert!(line.rect[0] >= edge - 0.5, "{line:?} in {name}");
                }
                // Its name and what it covers, or how long it lasts.
                let first = words
                    .iter()
                    .filter(|line| (line.rect[0] - edge).abs() <= 0.5);
                assert!(first.count() >= 2, "{words:?} in {name}");
            }
            assert!(cards > 0, "{name} shows permissions");
        }
    }
}

#[test]
fn no_holder_is_called_by_an_id_and_none_is_without_a_face() {
    for name in SCENES {
        let rt = scene(name, (1440., 900.));
        for element in drawn(&rt) {
            for words in [&element.text, &element.label].into_iter().flatten() {
                assert!(!words.contains("agent-"), "{words:?} in {name}");
                assert!(
                    !words.contains("The app ") && !words.contains("agent browser"),
                    "{words:?} in {name}"
                );
            }
        }
    }
    let rt = scene("permission-elsewhere-list", (1440., 900.));
    let faces: Vec<_> = drawn(&rt)
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("permission-holder-avatar-"))
        })
        .collect();
    assert_eq!(faces.len(), 3);
    for face in faces {
        assert_eq!([face.rect[2], face.rect[3]], [20., 20.]);
    }
}
