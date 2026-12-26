//! What the list costs on computers with three pages of sessions each: a
//! settled window, a poll that changes nothing, a new title, and a new
//! order. Counted are the engine's projections of the rows, the list and
//! row builds, the panes of the page built again (none should be: the
//! list is no pane), the cells of the app written, the session watches
//! opened and the list pages read; and the rows mounted against the rows
//! the list's height shows.
//!
//! The list keeps Rune's default overscan for `virtual_rows`: two
//! viewports of rows past each edge of the viewport (documented on
//! `El::virtual_overscan` in Rune).

use std::time::{Duration, Instant};

use super::*;
use crate::rail::panel::FILTER_BUTTON;
use crate::rail::sessions::{ROW_HEIGHT, counts, slot_key};
use crate::screen_tests::pane_cells::panes_built;
use crate::shown::ShownBy;
use crate::source::quick_sessions::recorders::page;
use crate::ui::scale::S2;

/// Rows on each page, and pages on each computer.
const PER_PAGE: usize = 20;
const PAGES: usize = 3;

/// Rune's default overscan for a virtual list, in viewports on each side.
const OVERSCAN: f32 = 2.;

/// Computer `owner`'s sessions, newest first, two minutes apart from
/// `start`; the one at `renamed`, if given, titled "Renamed".
fn sessions_of(
    rig: &Rig,
    (owner, name): (&str, &str),
    start: usize,
    renamed: Option<usize>,
) -> Vec<Value> {
    (0..PER_PAGE * PAGES)
        .map(|at| {
            let title = if renamed == Some(at) {
                "Renamed".to_owned()
            } else {
                format!("{name} {at}")
            };
            session(
                rig,
                (owner, name),
                &format!("s{at}"),
                Some(&title),
                &format!("/w/{name}"),
                (start + 2 * at) as i64,
            )
        })
        .collect()
}

/// Queues `rows` on `link` as its next pages, each but the last continued.
fn queue_pages(link: &Recorder, rows: &[Value]) {
    for (at, rows) in rows.chunks(PER_PAGE).enumerate() {
        let cursor = (at + 1 < PAGES).then(|| format!("page-{}", at + 2));
        link.script.queue_page(page(rows, cursor.as_deref()));
    }
}

/// What one step cost.
#[derive(Debug, Default, PartialEq)]
struct Cost {
    projections: u64,
    lists_built: usize,
    rows_built: usize,
    panes_built: Vec<u64>,
    cells_written: Vec<String>,
    watches: usize,
    pages_read: usize,
}

/// The counters a step is measured by: projections, list and row builds,
/// watches and pages read on `links`.
fn counters(rig: &Rig, links: &[&Arc<Recorder>]) -> (u64, (usize, usize), usize, usize) {
    (
        rig.host().projections,
        counts::built(),
        links.iter().map(|link| link.script.watches()).sum(),
        links.iter().map(|link| link.script.lists()).sum(),
    )
}

/// Runs `step` in the rig's window and counts what it cost.
fn cost(rig: &mut Rig, links: &[&Arc<Recorder>], step: impl FnOnce(&mut Runtime<App>)) -> Cost {
    let before = counters(rig, links);
    let (panes_built, cells_written) = panes_built(&mut rig.rt, step);
    let after = counters(rig, links);
    Cost {
        projections: after.0 - before.0,
        lists_built: after.1.0 - before.1.0,
        rows_built: after.1.1 - before.1.1,
        panes_built,
        cells_written,
        watches: after.2 - before.2,
        pages_read: after.3 - before.3,
    }
}

/// Draws frames until `ready` holds, within a few seconds.
fn frames_until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready(rt) {
        assert!(Instant::now() < deadline, "did not see {what}");
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Frames a while longer, letting anything still coming land.
fn frames(rt: &mut Runtime<App>) {
    for _ in 0..20 {
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(2));
    }
    built_out(rt);
}

/// Frames until the list has built every row it keeps mounted: Rune fills
/// a virtual list's overscan a few rows a frame, so a list just drawn or
/// scrolled builds rows for some frames after, then none.
fn built_out(rt: &mut Runtime<App>) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut still = 0;
    while still < 15 {
        assert!(
            Instant::now() < deadline,
            "the list never finished building"
        );
        let before = counts::built();
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(2));
        still = if counts::built() == before {
            still + 1
        } else {
            0
        };
    }
}

/// The rows mounted in the list now, the rows its viewport has room for,
/// and the most the default overscan allows at the place scrolled to: one
/// side's overscan at an end of the list, both in its middle.
fn mounted(rt: &Runtime<App>, middle: bool) -> (usize, usize, usize) {
    let list = list(rt);
    let rows = drawn_rows(rt).len();
    let stride = ROW_HEIGHT + S2;
    let fits = (list.rect[3] / stride).ceil() as usize;
    let sides = if middle { 2. } else { 1. };
    let bound = (list.rect[3] * (1. + sides * OVERSCAN) / stride).ceil() as usize + 2;
    (rows, fits, bound)
}

/// Brings computer `owner`'s row `id` into sight, as the arrows or a
/// scroll would.
fn scroll_to(rt: &mut Runtime<App>, owner: &str, id: &str) {
    let slot = slot_key(&row_key_of(owner, id));
    rt.update(move |_, tx| tx.scroll_into_view_in(LIST, slot));
    settle(rt, 4);
    built_out(rt);
}

#[test]
fn three_pages_a_computer_cost_nothing_at_rest_and_no_watch_on_a_title_or_an_order() {
    let mut rig = showing((1280., 800.));
    linked(&mut rig);
    let a = rig.pair("fa", A);
    queue_pages(&a, &sessions_of(&rig, (A, "Studio"), 0, None));
    let b = rig.pair("fb", B);
    queue_pages(&b, &sessions_of(&rig, (B, "Workshop"), 1, None));
    let total = 2 * PER_PAGE * PAGES;
    rig.until("every page of both", |rig| {
        rig.rail(1).is_some_and(|rail| rail.rows.len() == total)
    });
    rig.settle();
    built_out(&mut rig.rt);
    let links = [&a, &b];
    let mut table = vec![(
        "settled",
        Cost {
            projections: rig.host().projections,
            lists_built: counts::built().0,
            rows_built: counts::built().1,
            watches: a.script.watches() + b.script.watches(),
            pages_read: a.script.lists() + b.script.lists(),
            ..Cost::default()
        },
    )];
    assert_eq!((a.script.watches(), b.script.watches()), (1, 1));
    assert_eq!((a.script.lists(), b.script.lists()), (PAGES, PAGES));

    // A poll that changes nothing: no projection, no build, nothing read.
    let steady = cost(&mut rig, &links, |rt| settle(rt, 30));
    assert_eq!(steady, Cost::default(), "a steady window");
    table.push(("unchanged poll", steady));

    // Each row mounted now, by key, and where it stands.
    let placed = |rt: &Runtime<App>| -> Vec<(String, [f32; 4])> {
        drawn_rows(rt)
            .into_iter()
            .filter_map(|row| Some((row.key?, row.rect)))
            .collect()
    };
    let before = placed(&rig.rt);
    // A's 26th row, on its second page, is renamed.
    queue_pages(&a, &sessions_of(&rig, (A, "Studio"), 0, Some(25)));
    let renamed = cost(&mut rig, &links, |rt| {
        a.notice(&json!({"version": 1, "changed": ["s25"]}));
        frames_until(rt, "the new title", |rt| {
            ShownBy::peek(&rt.state.data.quick_session_rails)
                .get(&1)
                .is_some_and(|rail| {
                    rail.rows.iter().any(|line| {
                        line.key == row_key_of(A, "s25") && line.title.as_deref() == Some("Renamed")
                    })
                })
        });
        frames(rt);
    });
    assert_eq!(renamed.watches, 0, "no new watch for a new title");
    assert_eq!(renamed.pages_read, PAGES, "A is read again, page by page");
    assert!(renamed.projections >= 1);
    assert!(renamed.panes_built.is_empty(), "{:?}", renamed.panes_built);
    // The rows mounted before stand where they stood, in the same order; the
    // list may keep a row more or less mounted past its viewport's edge.
    let after = placed(&rig.rt);
    let common = before.len().min(after.len());
    assert!(common + 1 >= before.len(), "{before:?} then {after:?}");
    assert_eq!(
        after[..common],
        before[..common],
        "every row keeps its key and place"
    );
    table.push(("new title", renamed));

    // Folder order from the sort menu, and back: drawn from the rows held.
    for (step, line) in [
        ("folder order", "rail-menu-1"),
        ("most recent", "rail-menu-0"),
    ] {
        let sorted = cost(&mut rig, &links, |rt| {
            click_key(rt, FILTER_BUTTON);
            click_key(rt, line);
            frames(rt);
        });
        assert_eq!(
            (sorted.projections, sorted.watches, sorted.pages_read),
            (0, 0, 0),
            "{step}"
        );
        assert!(
            sorted.panes_built.is_empty(),
            "{step}: {:?}",
            sorted.panes_built
        );
        table.push((step, sorted));
    }

    // Again, nothing at rest.
    let steady = cost(&mut rig, &links, |rt| settle(rt, 30));
    assert_eq!(steady, Cost::default(), "a steady window after all that");

    // Mounted rows at the top, in the middle and at the end of the list.
    let mut places = Vec::new();
    for (place, at, middle) in [
        ("top", None, false),
        ("middle", Some("s30"), true),
        ("end", Some("s59"), false),
    ] {
        if let Some(id) = at {
            scroll_to(&mut rig.rt, A, id);
        }
        let (rows, fits, bound) = mounted(&rig.rt, middle);
        assert!(
            rows <= bound,
            "{place}: {rows} rows mounted, at most {bound}"
        );
        assert!(
            rows + 1 >= fits.min(total),
            "{place}: {rows} rows fill {fits}"
        );
        places.push((place, rows, fits, bound));
    }

    println!(
        "step | projections | list builds | row builds | panes built | cells written | watches opened | pages read"
    );
    for (step, cost) in &table {
        println!(
            "{step} | {} | {} | {} | {} | {:?} | {} | {}",
            cost.projections,
            cost.lists_built,
            cost.rows_built,
            cost.panes_built.len(),
            cost.cells_written,
            cost.watches,
            cost.pages_read
        );
    }
    println!("place | rows mounted | rows the viewport shows | most allowed");
    for (place, rows, fits, bound) in places {
        println!("{place} | {rows} | {fits} | {bound}");
    }
}
