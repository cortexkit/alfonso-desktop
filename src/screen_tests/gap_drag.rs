//! Dragging the gap between two panes of a page.

use std::path::PathBuf;

use alfonso_core::views::{self, Component, Extent, LEAST_WITH_MESSAGE_BOX, SavedViews};
use rune::Runtime;

use super::{rect_of, window_of};
use crate::state::{App, FIRST};
use crate::views::NodeView as _;

/// Drags the first gap drawn in the window 40 points down and to the right,
/// and returns whether the page's layout changed by it.
fn drag_first_gap(rt: &mut Runtime<App>) -> bool {
    let rect = rt
        .elements()
        .into_iter()
        .find(|element| {
            element
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with("gap-"))
                && !element.exiting
        })
        .map(|element| element.rect)
        .expect("the page draws a gap between its panes");
    let before = rt.state.view_of(crate::state::FIRST).root.clone();
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    rt.pointer_move(x, y);
    rt.frame(0.);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.pointer_move(x + 40., y + 40.);
    rt.frame(0.);
    rt.pointer_up(x + 40., y + 40.);
    rt.frame(0.);
    rt.state.view_of(crate::state::FIRST).root != before
}

// An edit of the page (a pane added, removed, moved or changed) emptied the
// record of where each split is drawn, and Rune reports an element's rect
// again only when it changes. A split the edit left in place then had no
// record, and a press on its gap did nothing until the app was restarted.
#[test]
fn a_gap_still_drags_after_the_page_was_edited() {
    let mut rt = window_of((1440., 900.));
    assert!(drag_first_gap(&mut rt), "a gap drags on a fresh page");

    // An edit that leaves every split where it is: one pane shows another
    // component.
    let (pane, shown) = rt.state.view_of(crate::state::FIRST).root.panes()[0];
    let other = if shown == Component::Timeline {
        Component::Board
    } else {
        Component::Timeline
    };
    let before = rt.state.view_of(crate::state::FIRST).root.clone();
    rt.update(|s, tx| crate::layout_mode::replace(s, pane, other, tx));
    rt.frame(0.);
    rt.frame(0.);
    assert_ne!(
        rt.state.view_of(crate::state::FIRST).root,
        before,
        "the edit changed the page"
    );

    assert!(
        drag_first_gap(&mut rt),
        "a gap takes no drag after the page was edited"
    );
}

/// The chat's least width: the sheet a pane draws its chat on never goes
/// below it.
const CHAT_LEAST: f32 = LEAST_WITH_MESSAGE_BOX[0];

/// The pane showing the chat on the page the window shows.
fn chat_pane(rt: &Runtime<App>) -> u64 {
    rt.state
        .view_of(FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == Component::Chat)
        .expect("the Focus page has a chat")
        .0
}

/// How wide the chat's sheet is drawn.
fn chat_width(rt: &Runtime<App>) -> f32 {
    let key = crate::holder::pane_key(chat_pane(rt));
    rect_of(rt, &key).expect("the chat is drawn")[2]
}

/// Draws frames until `drawn` holds, for at most ten of them.
fn wait_for(rt: &mut Runtime<App>, drawn: impl Fn(&Runtime<App>) -> bool) -> bool {
    for _ in 0..10 {
        if drawn(rt) {
            return true;
        }
        rt.frame(0.);
    }
    drawn(rt)
}

/// Presses on the gap `key` and lets go of it at `to` points from the
/// window's left edge, moving across only.
fn drag_gap_to(rt: &mut Runtime<App>, key: &str, to: f32) {
    let rect = rect_of(rt, key).expect("the gap is drawn");
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    rt.pointer_move(x, y);
    rt.frame(0.);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.pointer_move((x + to) / 2., y);
    rt.frame(0.);
    rt.pointer_move(to, y);
    rt.frame(0.);
    rt.pointer_up(to, y);
    rt.frame(0.);
}

/// The size the Focus page keeps for the chat's column, the second child of
/// its row.
fn chat_column(rt: &Runtime<App>) -> Extent {
    let root = &rt.state.view_of(FIRST).root;
    let (_, children) = root.split_at("v.g").expect("the Focus page is a row");
    children[1].size
}

/// The gap on either side of the chat's column, dragged as far across the
/// chat as the window goes, stops where the chat keeps its least width, and
/// the page saves that width for the column.
#[test]
fn dragging_a_gap_across_the_chat_stops_at_its_least_width() {
    let mut rt = window_of((1440., 900.));
    assert!(
        chat_width(&rt) > CHAT_LEAST + 100.,
        "the chat starts wide: {}",
        chat_width(&rt)
    );
    // The gap after the chat's column, toward the window's left edge.
    drag_gap_to(&mut rt, "gap-v.g-1", 2.);
    assert!(
        wait_for(&mut rt, |rt| (chat_width(rt) - CHAT_LEAST).abs() < 1.),
        "the chat is {} wide after its right gap was dragged across it",
        chat_width(&rt)
    );
    let column = |rt: &Runtime<App>| match chat_column(rt) {
        Extent::Fr(points) | Extent::Px(points) => points,
    };
    assert!(
        (column(&rt) - (CHAT_LEAST + 2. * views::PANE_INSET)).abs() < 1.,
        "the page keeps the chat's column at its least: {:?}",
        chat_column(&rt)
    );
    // Back out, then the gap before the chat, toward the window's right edge.
    drag_gap_to(&mut rt, "gap-v.g-1", 1400.);
    assert!(wait_for(&mut rt, |rt| chat_width(rt) > CHAT_LEAST + 100.));
    drag_gap_to(&mut rt, "gap-v.g-0", 1438.);
    assert!(
        wait_for(&mut rt, |rt| (chat_width(rt) - CHAT_LEAST).abs() < 1.),
        "the chat is {} wide after its left gap was dragged across it",
        chat_width(&rt)
    );
}

/// A folder of its own for a test's views file, removed after the test.
struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("alfonso-gap-drag-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A views file saved while a divider could still squeeze the chat, with
/// its column at 60 points, opens with the chat drawn at its least width.
/// Drawing the page that way changes nothing saved: the file stays as it
/// was, and so does the page the window holds.
#[test]
fn a_page_saved_with_a_squeezed_chat_draws_it_at_its_least_and_keeps_the_file() {
    let folder = Folder::new("squeezed");
    let mut rt = window_of((1440., 900.));
    let shown = rt.state.shown_index(None);
    let mut pages: Vec<views::SavedView> = rt
        .state
        .views()
        .iter()
        .map(|page| views::SavedView::clone(page))
        .collect();
    let row = pages[shown]
        .root
        .split_mut("v.g")
        .expect("the Focus page is a row");
    for (child, points) in row.iter_mut().zip([1000., 60., 310.]) {
        child.size = Extent::Fr(points);
    }
    let text = SavedViews {
        views: pages,
        pages: true,
        focus: Some(rt.state.windows.first().focus.clone()),
        rail_open: *rt.state.windows.first().rail_open,
        scope: None,
        rail_places: None,
        rail_place_rows: None,
    }
    .to_text()
    .unwrap();
    let file = folder.0.join("views.json");
    std::fs::write(&file, &text).unwrap();
    let dir = folder.0.clone();
    rt.update(move |s, _| {
        let (file, saved) = crate::views::ViewsFile::open(Some(&dir), false);
        *s.views_file = file;
        s.windows.first_mut().pages.shown.clear();
        s.replace_pages(views::Pages::initial(saved));
    });
    assert_eq!(chat_column(&rt), Extent::Fr(60.), "the saved page loaded");
    assert!(
        wait_for(&mut rt, |rt| (chat_width(rt) - CHAT_LEAST).abs() < 1.),
        "the chat saved at 60 points is drawn {} wide",
        chat_width(&rt)
    );
    rt.frame(0.);
    assert_eq!(
        chat_column(&rt),
        Extent::Fr(60.),
        "drawing the page changed it"
    );
    assert!(
        std::fs::read_to_string(&file).unwrap() == text,
        "drawing the page rewrote the views file"
    );
}
