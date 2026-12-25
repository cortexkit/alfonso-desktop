//! A long plugin access list must scroll inside the review, and a search
//! must change only which names are visible, never which IDs Install sends.

use super::*;
use crate::panes::catalog::tests::{key, press};
use crate::screen_tests::rect_of;
use rune::Key;

const SEARCH: &str = "catalog-filter-fonsos";
const LIST: &str = "catalog-fonso-list";
const PREFIX: &str = "approval-pick-alfonsos-";
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

fn choices(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .filter(|k| k.starts_with(PREFIX))
        .map(|k| k.to_string())
        .collect()
}

fn visible(rt: &Runtime<App>, row: &str) -> bool {
    let [_, y, _, h] = rect_of(rt, row).unwrap();
    [LIST, "dialog-content"].iter().all(|viewport| {
        let [_, top, _, height] = rect_of(rt, viewport).unwrap();
        y >= top - 1. && y + h <= top + height + 1.
    })
}

fn count(rt: &Runtime<App>, expected: &str) {
    let node = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some("catalog-fonso-count"))
        .unwrap();
    assert_eq!(node.label.as_deref(), Some(expected));
}

fn search(rt: &mut Runtime<App>, query: &str) {
    press(rt, SEARCH);
    key(rt, Key::Text(query.into()));
    settle(rt, 3);
}

#[test]
fn wheel_reaches_the_last_of_45_and_search_keeps_the_hidden_pick() {
    for size in SIZES {
        let mut rt = window_of(size);
        rt.update(|s, _| scenes::linear_list(s));
        settle(&mut rt, 5);
        let sent = recording(&mut rt);
        let all = choices(&rt);
        assert_eq!(all.len(), 45);
        let footer = rect_of(&rt, super::super::review::INSTALL).unwrap();
        let [x, y, w, h] = rect_of(&rt, &all[1]).unwrap();
        assert!(visible(&rt, &all[1]), "{size:?}");
        assert!(!visible(&rt, &all[44]));
        for _ in 0..18 {
            rt.wheel(x + w / 2., y + h / 2., -120.);
            settle(&mut rt, 3);
            if visible(&rt, &all[44]) {
                break;
            }
        }
        assert!(
            visible(&rt, &all[44]),
            "{size:?}: the last Fonso is out of sight"
        );
        press(&mut rt, &all[44]);
        settle(&mut rt, 2);
        count(&rt, "1 of 45 selected");
        search(&mut rt, "  cLiO ");
        count(&rt, "1 match · 1 selected");
        let hits = choices(&rt);
        assert_eq!(hits.len(), 1);
        assert_ne!(hits[0], all[44]);
        assert!(visible(&rt, &hits[0]));
        press(&mut rt, &hits[0]);
        settle(&mut rt, 2);
        count(&rt, "1 match · 2 selected");
        press(&mut rt, "catalog-filter-clear");
        settle(&mut rt, 3);
        assert_eq!(choices(&rt), all);
        assert!(visible(&rt, &all[0]));
        count(&rt, "2 of 45 selected");
        assert_eq!(rect_of(&rt, super::super::review::INSTALL), Some(footer));
        assert!(
            sent.lock()
                .unwrap()
                .iter()
                .all(|(op, _)| *op != Op::CatalogReviewApply)
        );
        press(&mut rt, super::super::review::INSTALL);
        settle(&mut rt, 3);
        let sent = sent.lock().unwrap();
        let applies = sent
            .iter()
            .filter(|(op, _)| *op == Op::CatalogReviewApply)
            .collect::<Vec<_>>();
        assert_eq!(applies.len(), 1);
        let mut ids = applies[0].1["selections"]["alfonsos"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_str().unwrap())
            .collect::<Vec<_>>();
        ids.sort();
        let mut expected = [
            hits[0].strip_prefix(PREFIX).unwrap(),
            all[44].strip_prefix(PREFIX).unwrap(),
        ];
        expected.sort();
        assert_eq!(ids, expected);
    }
}

#[test]
fn a_project_finds_the_right_namesake_and_return_in_search_never_installs() {
    let mut rt = showing(|s| {
        scenes::reading(
            s,
            include_str!("../../../../fixtures/catalog-review-v2/plugin-picks.json"),
            "published-linear-with-picks-prepare",
        )
    });
    let sent = recording(&mut rt);
    search(&mut rt, "planning");
    assert_eq!(choices(&rt), [format!("{PREFIX}agent_0000000000000002")]);
    key(&mut rt, Key::Enter);
    key(&mut rt, Key::Escape);
    settle(&mut rt, 3);
    assert_eq!(choices(&rt).len(), 2);
    search(&mut rt, "absent");
    assert!(choices(&rt).is_empty());
    assert!(rect_of(&rt, "catalog-no-fonsos").is_some());
    assert!(
        sent.lock()
            .unwrap()
            .iter()
            .all(|(op, _)| *op != Op::CatalogReviewApply)
    );
}

#[test]
fn tab_reveals_every_fonso_and_space_toggles_the_last_one() {
    for size in SIZES {
        let mut rt = window_of(size);
        rt.update(|s, _| scenes::linear_list(s));
        settle(&mut rt, 5);
        let sent = recording(&mut rt);
        let all = choices(&rt);
        assert_eq!(all.len(), 45);
        press(&mut rt, SEARCH);
        for (i, row) in all.iter().enumerate() {
            key(&mut rt, Key::Tab);
            settle(&mut rt, 3);
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| !e.exiting && e.focused && e.key.as_deref() == Some(row)),
                "{size:?} focus on row {i}"
            );
            assert!(
                visible(&rt, row),
                "{size:?} row {i} hidden: {:?} vs list {:?} and dialog {:?}",
                rect_of(&rt, row),
                rect_of(&rt, LIST),
                rect_of(&rt, "dialog-content")
            );
        }
        key(&mut rt, Key::Text(" ".into()));
        settle(&mut rt, 3);
        count(&rt, "1 of 45 selected");
        assert!(
            sent.lock()
                .unwrap()
                .iter()
                .all(|(op, _)| *op != Op::CatalogReviewApply)
        );
    }
}
