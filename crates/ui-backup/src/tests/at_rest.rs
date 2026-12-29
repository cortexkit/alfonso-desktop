//! The page at rest: nothing is written or built for a frame that shows the same
//! again, and no more is mounted than what is in sight needs.

use alfonso_desktop::test_support::at_rest::{MOUNTED, builds_of, mounted, one_more_frame};

use super::*;

const SIZE: (f32, f32) = (1728., 1080.);

/// A window that has been open a while: its first wake remembers what Settings
/// lists, so that a module keeps its place while it restarts.
fn rested(mut rt: Runtime<App>) -> Runtime<App> {
    settle(&mut rt, 12);
    one_more_frame(&mut rt);
    settle(&mut rt, 4);
    rt
}

#[test]
fn backup_at_rest_writes_no_cells_and_builds_no_panes() {
    let mut rt = window_of(SIZE);
    rt.update(|s, _| s.show_view_keyed(alfonso_core::panes::backup::TITLE));
    let mut rt = rested(rt);
    assert_eq!(one_more_frame(&mut rt), (0, 0), "with nothing read");

    let mut rt = rested(live(&Engram::default()));
    assert_eq!(one_more_frame(&mut rt), (0, 0), "with what was read");
    // A change of the page is seen by the same count.
    let pane = pane(&rt);
    let before = builds_of(pane);
    rt.update(|s, _| own_mut(s, FIRST).row += 1);
    rt.frame(0.);
    assert!(builds_of(pane) > before);
}

#[test]
fn backup_mounts_no_more_than_a_page_may() {
    for (name, show) in SCENES {
        let mut rt = window_of(SIZE);
        rt.update(|s, _| show(s));
        settle(&mut rt, 4);
        let count = mounted(&mut rt);
        assert!((1..=MOUNTED).contains(&count), "{name} mounts {count}");
    }
}
