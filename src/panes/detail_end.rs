//! Delegated work and the closed asks arrive a page at a time. A pane's list
//! notes here when its end comes within a screen of the bottom, and the
//! window's poll step asks for the next page of exactly the lists noted: a
//! draw may only read the app, so it cannot start the read itself.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

use alfonso_core::wire::details::List;
use rune::El;
use serde_json::Value;

use crate::chat::subject::Subject;
use crate::shown::ShownBy;
use crate::source::agent_reads::{self, Page};
use crate::state::{App, InWindow, Which};
use crate::views::{Component, NodeView as _};

/// The height of the line that stands for a list's end.
const MARKER_HEIGHT: f32 = 1.;

/// The lists whose end is near the bottom now, by pane. Each window keeps
/// its own (in its `PaneViews`): two windows can show the same pane with a
/// different list, such as the open asks in one and the closed in another.
#[derive(Default)]
pub(crate) struct State(Rc<RefCell<HashMap<u64, End>>>);

/// One list's end as it was drawn: the view it was in, which list it is, and
/// the request for its next page at that moment, so a page is asked for only
/// while the list still stands where it was seen.
#[derive(Clone, PartialEq)]
struct End {
    view: String,
    page: Page,
    params: Value,
}

impl State {
    /// Forgets `pane`'s list, which has no further page to ask for.
    pub(super) fn clear(&self, pane: u64) {
        self.0.borrow_mut().remove(&pane);
    }
}

/// The line a list ends in. It draws nothing and is hidden from screen
/// readers; the list's height includes it, so the end can be measured.
pub(super) fn marker() -> El {
    rune::el().h(MARKER_HEIGHT).a11y_hidden()
}

/// Has `viewport`, the scrolling box of `pane`'s list, note when the list's
/// end is within a screen of its bottom. `params` is the request for the next
/// page, absent when there is none; `padding` is the room the list leaves
/// under its end.
pub(super) fn watch(
    s: &InWindow,
    pane: u64,
    viewport: El,
    page: Page,
    params: Option<Value>,
    padding: f32,
) -> El {
    let Some(params) = params else {
        s.window().panes.detail_end.clear(pane);
        return viewport;
    };
    let end = End {
        view: s.view().id.clone(),
        page,
        params,
    };
    let ends = s.window().panes.detail_end.0.clone();
    let wake = s.poll_waker();
    viewport.on_scroll_offset(move |at| {
        // The marker precedes the list's bottom padding, which is part of
        // Rune's scroll extent but not part of the distance to the marker.
        let height = at.viewport[1];
        let near = height > 0. && at.max[1] - at.offset[1] <= height + padding + MARKER_HEIGHT;
        let mut ends = ends.borrow_mut();
        if !near {
            ends.remove(&pane);
        } else if ends.get(&pane) != Some(&end) {
            ends.insert(pane, end.clone());
            drop(ends);
            if let Some(wake) = &wake {
                wake();
            }
        }
    })
}

/// Lets go of the older pages of the lists nothing has drawn from for a while.
pub(crate) fn let_go_unshown(s: &mut App) -> bool {
    let some = ShownBy::peek(&s.data.details)
        .older_lists()
        .next()
        .is_some();
    some && {
        let drawn = drawn_from(s);
        agent_reads::let_go_unshown(&mut s.data, &drawn)
    }
}

/// The lists some window draws from. A page behind a quick session counts:
/// Back shows it as it was.
fn drawn_from(s: &App) -> HashSet<(String, List)> {
    let mut lists = HashSet::new();
    for window in s.windows.ids() {
        let root = &s.view_of(window).root;
        for (pane, component) in s.shown_panes(window) {
            let list = match component {
                // The Shells pane names each command by the work it ran for.
                Component::Work | Component::Shells => List::Work,
                Component::Asks if s.windows.get(window).panes.asks.showing_closed(pane) => {
                    List::ClosedAsks
                }
                _ => continue,
            };
            if let Some((_, agent)) = root.pane_subject(pane) {
                lists.insert((agent.to_owned(), list));
            }
        }
    }
    // A chat's card about an ask from before its messages takes the question
    // from this list.
    let chats = s.chats_in_sight().into_iter();
    lists.extend(chats.filter_map(|(subject, _)| match subject {
        Subject::Alfonso(agent) => Some((agent, List::ClosedAsks)),
        _ => None,
    }));
    lists
}

/// Only the active tab of a pane can ask for more, and only for what it shows
/// now. A scroll report can outlive the layout or filter it came from.
pub(crate) fn near(s: &App, which: impl Which) -> Vec<(Page, Value)> {
    let view = s.view_of(which);
    let panes = view.root.panes();
    let own = &s.windows.get(which).panes;
    let mut ends = own.detail_end.0.borrow_mut();
    ends.retain(|pane, end| {
        let (component, matching_list) = match &end.page {
            Page::Work(_, kind) => (Component::Work, own.work.page_kind(*pane) == *kind),
            Page::ClosedAsks(_) => (Component::Asks, own.asks.showing_closed(*pane)),
        };
        !s.sample()
            && end.view == view.id
            && matching_list
            && panes.contains(&(*pane, component))
            && view
                .root
                .pane_subject(*pane)
                .is_some_and(|(_, agent)| agent == end.page.agent())
            && s.agent(end.page.agent()).is_some()
    });
    ends.values()
        .map(|end| (end.page.clone(), end.params.clone()))
        .chain(super::work::pending_reads(s, which))
        .collect()
}
