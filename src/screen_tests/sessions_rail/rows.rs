//! The rows as the window holds them: each keyed by its computer and id,
//! so a new title redraws the same row; only the rows near sight built;
//! and nothing listed or built again on a poll that changes nothing.

use super::*;
use crate::rail::sessions::counts;
use crate::screen_tests::pane_cells::panes_built;

/// The rows a list of `count` sessions on computer A, each `minutes` apart,
/// newest "s0".
fn many(rig: &Rig, count: usize) -> Vec<Value> {
    (0..count)
        .map(|at| {
            let id = format!("s{at}");
            let title = format!("Session {at}");
            session(rig, (A, "Studio"), &id, Some(&title), "/w/desk", at as i64)
        })
        .collect()
}

#[test]
fn a_long_list_builds_only_the_rows_near_sight() {
    let (rig, _, _) = two((1280., 800.), |rig| many(rig, 200), |_| Vec::new());
    let list = list(&rig.rt);
    let rows = drawn_rows(&rig.rt);
    let in_sight = rows
        .iter()
        .filter(|row| {
            row.rect[1] < list.rect[1] + list.rect[3] && row.rect[1] + row.rect[3] > list.rect[1]
        })
        .count();
    let fits = (list.rect[3] / crate::rail::sessions::ROW_HEIGHT).ceil() as usize;
    println!(
        "list {:.0} pt high fits {fits} rows; {} rows mounted, {in_sight} in sight, of 200",
        list.rect[3],
        rows.len()
    );
    assert!(in_sight >= 1 && in_sight <= fits + 1);
    assert!(rows.len() < 200 / 4, "{} rows built of 200", rows.len());
    assert_eq!(rows[0].key, Some(key_of(A, "s0")));
}

/// A new title redraws the same row, keyed by its computer and id, in the
/// same place; it lists the rows once again and opens no new watch. A poll
/// that changes nothing lists and builds nothing, and no pane of the page
/// is built again for either.
#[test]
fn a_new_title_keeps_the_row_and_a_steady_poll_builds_nothing() {
    let (mut rig, a, b) = usual((1280., 800.));
    click_row(&mut rig.rt, A, "same");
    let order = drawn(&rig);
    let rect = rect_of(&rig.rt, &key_of(A, "same")).unwrap();
    let watches = (a.script.watches(), b.script.watches());

    // A steady window: no projection, no build of the list or of a pane.
    let before = (rig.host().projections, counts::built());
    let (panes, _) = panes_built(&mut rig.rt, |rt| settle(rt, 20));
    assert_eq!((rig.host().projections, counts::built()), before);
    assert!(panes.is_empty(), "{panes:?}");

    // A's "same" is renamed.
    a.script.set_rows(vec![
        session(
            &rig,
            (A, "Studio"),
            "a1",
            Some("Plan the release"),
            "/w/desk",
            1,
        ),
        session(
            &rig,
            (A, "Studio"),
            "same",
            Some("Renamed on A"),
            "/w/desk",
            30,
        ),
    ]);
    let projections = rig.host().projections;
    let (lists, rows) = counts::built();
    let (panes, _) = panes_built(&mut rig.rt, |rt| {
        a.notice(&json!({"version": 1, "changed": ["same"]}));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while element(rt, &key_of(A, "same"))
            .and_then(|row| row.label)
            .as_deref()
            != Some("Renamed on A")
        {
            assert!(std::time::Instant::now() < deadline, "the new title");
            rt.frame(1. / 60.);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    });
    assert!(panes.is_empty(), "no pane built again: {panes:?}");
    assert_eq!(drawn(&rig), order, "every row in its place");
    assert_eq!(rect_of(&rig.rt, &key_of(A, "same")), Some(rect));
    assert_eq!(item_selected(&rig.rt), [key_of(A, "same")]);
    assert_eq!(selection(&rig), Some(row_key_of(A, "same")));
    assert_eq!((a.script.watches(), b.script.watches()), watches);
    rig.settle();
    let after = counts::built();
    println!(
        "a new title: {} projection(s), {} list build(s), {} row build(s)",
        rig.host().projections - projections,
        after.0 - lists,
        after.1 - rows
    );
    assert!(rig.host().projections > projections);
    assert!(after.0 > lists && after.1 > rows);

    let before = (rig.host().projections, counts::built());
    rig.settle();
    assert_eq!((rig.host().projections, counts::built()), before);
}
