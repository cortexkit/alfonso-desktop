//! The reference call scenes drawn again from provider pages: each twin
//! draws its parts through the page path, block by block, and none falls
//! back to the built view it was made from.

use rune::runtime::ElementInfo;

use super::*;

/// Each twin scene and how many page blocks it draws: one for each part of
/// the original that the catalog's newer components can express.
const TWINS: &[(&str, usize)] = &[
    ("call-aft-glob-page", 1),
    ("call-aft-grep-page", 1),
    ("call-aft-numbered-sparse-page", 1),
    ("call-aft-read-refused-page", 2),
    ("call-all-parts-long-page", 8),
    ("call-archive-memory-page", 1),
    ("call-board-page", 1),
    ("call-changes-several-page", 1),
    ("call-changes-wide-page", 1),
    ("call-command-page", 1),
    ("call-control-page", 1),
    ("call-inspect-page", 1),
    ("call-message-page", 2),
    ("call-post-page", 2),
    ("call-read-page", 1),
    ("call-read-picture-wide-page", 1),
    ("call-search-page", 1),
    ("call-worker-page", 2),
];

/// A window `size` points large showing the picture scene `name`.
pub(super) fn scene(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = crate::screen_tests::window_of(size);
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .1;
    rt.update(|s, _| show(s));
    settle(&mut rt, 4);
    rt
}

/// The elements drawn inside the one keyed `key`, itself excluded.
pub(super) fn inside(rt: &Runtime<App>, key: &str) -> Vec<ElementInfo> {
    let elements = rt.elements();
    let Some(root) = elements
        .iter()
        .position(|el| !el.exiting && el.key.as_deref() == Some(key))
    else {
        return Vec::new();
    };
    let within = |mut parent: Option<usize>| {
        while let Some(at) = parent {
            if at == root {
                return true;
            }
            parent = elements[at].parent;
        }
        false
    };
    let keep: Vec<bool> = elements
        .iter()
        .map(|el| !el.exiting && within(el.parent))
        .collect();
    elements
        .into_iter()
        .zip(keep)
        .filter_map(|(el, keep)| keep.then_some(el))
        .collect()
}

/// The keys of the page's top-level blocks, in the order drawn.
fn blocks(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|el| !el.exiting)
        .filter_map(|el| el.key)
        .filter(|key| {
            key.strip_prefix("call-page-[")
                .and_then(|rest| rest.strip_suffix(']'))
                .is_some_and(|index| index.parse::<usize>().is_ok())
        })
        .collect()
}

#[test]
fn provider_cards_use_the_same_gap_as_the_original_call_view() {
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        for name in [
            "call-message-page",
            "call-post-page",
            "call-aft-read-refused-page",
        ] {
            let rt = scene(name, size);
            let [_, y, _, h] = rect_of(&rt, "call-page-[0]").unwrap();
            let second = rect_of(&rt, "call-page-[1]").unwrap();
            let gap = second[1] - y - h;
            assert!((gap - 12.).abs() < 0.5, "{name} at {size:?}: gap {gap}");
        }
    }
}

#[test]
fn file_cards_name_the_file_inside_the_card_even_for_a_single_change() {
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        for (page, file, folder, details) in [
            (
                "call-read-page",
                "station.rs",
                "~/sample/src/observations",
                &["Lines 136–262"][..],
            ),
            (
                "call-aft-numbered-sparse-page",
                "station.rs",
                "src",
                &[][..],
            ),
            (
                "call-changes-wide-page",
                "order_slip.rs",
                "src/pages",
                &["+11", "−2"][..],
            ),
        ] {
            let rt = scene(page, size);
            let [x, y, width, _] = rect_of(&rt, "call-page-[0]").unwrap();
            let nodes = inside(&rt, "call-page-[0]");
            // Count only the bar inside the card, not the dialog title or
            // matching words from the source lines below the bar.
            let mut labels: Vec<_> = nodes
                .iter()
                .filter_map(|el| {
                    let [left, top, w, h] = el.rect;
                    let label = el.text.as_deref()?;
                    (top >= y && top + h <= y + 36. && !label.is_empty())
                        .then_some((label, left, w))
                })
                .collect();
            labels.sort_by(|a, b| a.1.total_cmp(&b.1));
            assert_eq!(
                labels.iter().map(|l| l.0).collect::<Vec<_>>(),
                [file, folder]
                    .into_iter()
                    .chain(details.iter().copied())
                    .collect::<Vec<_>>(),
                "{page} at {size:?}"
            );
            assert!(
                labels
                    .windows(2)
                    .all(|pair| pair[0].1 + pair[0].2 <= pair[1].1)
            );
            assert!(labels[0].1 < x + width / 2.);
            if !details.is_empty() {
                let (_, left, w) = *labels.last().unwrap();
                assert!(labels[2].1 > x + width / 2.);
                assert!(
                    (x + width - left - w - 13.).abs() < 1.,
                    "{page} at {size:?}"
                );
            }
        }
    }
}

#[test]
fn every_twin_scene_draws_its_parts_from_the_page_and_none_from_a_built_view() {
    let names: Vec<&str> = crate::dialog::call::scenes::TWIN_SCENES
        .iter()
        .map(|(name, _)| *name)
        // These two are pages of their own, with no built view to match.
        .filter(|name| !matches!(*name, "call-page-new-only" | "call-page-agents"))
        .collect();
    assert_eq!(
        names,
        TWINS.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
        "every twin scene is checked here"
    );
    for &(name, count) in TWINS {
        let rt = scene(name, (1280., 800.));
        let tree = opened(&rt)
            .scene_page
            .clone()
            .unwrap_or_else(|| panic!("{name} has no page"));
        assert!(
            call_view::page::complete(&tree),
            "{name}: the page can't be drawn from its parts"
        );
        let lowered = opened(&rt)
            .lowered(&rt.state, &tree)
            .unwrap_or_else(|| panic!("{name}: the page holds no newer part"));
        assert_eq!(lowered.blocks.len(), count, "{name}: {:?}", lowered.blocks);
        assert!(
            lowered.blocks.iter().all(|block| !block.parts.is_empty()),
            "{name}: a block shows nothing"
        );
        let drawn = blocks(&rt);
        assert_eq!(drawn.len(), count, "{name} drew {drawn:?}");
        let built: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|el| el.key)
            .filter(|key| key.starts_with("call-view"))
            .collect();
        assert!(built.is_empty(), "{name} drew a built view: {built:?}");
        // Every block holds words, and none is drawn twice.
        for block in &drawn {
            assert!(
                inside(&rt, block)
                    .iter()
                    .any(|el| el.text.as_deref().is_some_and(|t| !t.trim().is_empty())),
                "{name}: {block} has no words"
            );
        }
    }
}
