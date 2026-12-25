//! What a visit keeps of its panes when the page under it changes, and which
//! actions made for earlier panes it still takes. Plain trees, no window.

use alfonso_core::views::{Extent, column, row};

use super::*;
use crate::source::quick_sessions::recorders;
use crate::source::quick_sessions::tests::{A, row_key};

const ALL: Availability = Availability {
    context: true,
    breakdown: true,
    context_map: true,
    step_log: true,
    cache: true,
};

fn session() -> ShownChat {
    let row = recorders::row(A, "Studio", "qs_a");
    let row: alfonso_core::wire::quick_sessions::Row = serde_json::from_value(row).unwrap();
    ShownChat {
        row: row_key(A, "qs_a"),
        chat: alfonso_core::wire::quick_chat::QuickChatKey::of_row(&row),
    }
}

/// A group's body: a pane of tabs beside the breakdown, over a second chat
/// `second` points high.
fn body(second: f32) -> Node {
    let mut tabbed = Node::pane(2, Component::Chat);
    if let Node::Pane { tabs, .. } = &mut tabbed {
        *tabs = vec![Component::Chat, Component::ContextMap, Component::StepLog];
    }
    column(vec![
        (
            row(vec![
                (tabbed, Extent::Fr(2.)),
                (Node::pane(3, Component::Breakdown), Extent::Fr(1.)),
            ]),
            Extent::Fr(1.),
        ),
        (Node::pane(4, Component::Context), Extent::Px(second)),
    ])
}

fn of(source: Source, body: &Node) -> Projection {
    Projection::of(source, body, None, ALL)
}

fn visit(numbers: &mut Numbers, serial: u64, source: Source, body: &Node) -> Visit {
    Visit::new(serial, session(), None, 0, of(source, body), numbers)
}

fn row_kept() -> KeptRow {
    KeptRow {
        list: "rows".into(),
        row: "m1".into(),
        at: 3.,
    }
}

/// The number pane `id` of the page is drawn under.
fn drawn(visit: &Visit, id: u64) -> u64 {
    visit.epoch.numbers[&id]
}

#[test]
fn no_two_visits_draw_a_pane_under_one_number_nor_under_the_pages_own() {
    let mut numbers = Numbers::default();
    let body = body(48.);
    let mut seen = std::collections::BTreeSet::new();
    for serial in 1..4 {
        let visit = visit(&mut numbers, serial, Source::Group(1), &body);
        for (pane, _) in visit.tree().panes() {
            assert!(is_numbered(pane));
            assert!(body.find(pane).is_none(), "{pane} is a pane of the page");
            assert!(seen.insert(pane), "{pane} was drawn before");
        }
    }
    assert_eq!(seen.len(), 9);
}

#[test]
fn a_change_of_the_page_keeps_what_was_done_to_the_panes_still_there() {
    let mut numbers = Numbers::default();
    let before = body(48.);
    let mut visit = visit(&mut numbers, 1, Source::Group(1), &before);
    let at = visit.at();
    let (chat, breakdown) = (drawn(&visit, 2), drawn(&visit, 3));
    assert!(visit.pick(at, chat, Component::StepLog));
    assert!(visit.toggle_zoom(at, breakdown));
    visit.focus(breakdown, true);
    visit.keep(chat, |kept| kept.row = Some(row_kept()));

    assert!(!visit.follow(of(Source::Group(1), &before), &mut numbers));
    assert_eq!(visit.at(), at, "the same panes are no change");

    // The strip under the panes is resized: every pane is there still.
    assert!(visit.follow(of(Source::Group(1), &body(90.)), &mut numbers));
    assert_ne!(visit.at(), at);
    assert_eq!(drawn(&visit, 2), chat, "a pane still there kept its number");
    assert_eq!(visit.epoch.picks.get(&chat), Some(&Component::StepLog));
    assert_eq!(visit.zoomed(), Some(breakdown));
    assert_eq!(visit.focused(), Some(breakdown));
    assert!(visit.kept(chat).is_some());

    // The zoomed pane goes: its zoom and its keyboard go with it, and the
    // rest stays.
    let gone = column(vec![
        (Node::pane(4, Component::Context), Extent::Px(48.)),
        {
            let mut chat = Node::pane(2, Component::Chat);
            if let Node::Pane { tabs, .. } = &mut chat {
                *tabs = vec![Component::Chat, Component::ContextMap];
            }
            (chat, Extent::Fr(1.))
        },
    ]);
    assert!(visit.follow(of(Source::Group(1), &gone), &mut numbers));
    assert_eq!((visit.zoomed(), visit.focused()), (None, None));
    assert!(visit.epoch.picks.is_empty(), "the picked tab is gone");
    assert_eq!(drawn(&visit, 2), chat);
    assert!(visit.kept(chat).is_some());
}

#[test]
fn panes_of_another_source_start_afresh_though_their_ids_are_the_same() {
    let mut numbers = Numbers::default();
    let mut visit = visit(&mut numbers, 1, Source::Group(1), &body(48.));
    let (at, chat) = (visit.at(), drawn(&visit, 2));
    let mounted = visit.mounted(chat);
    visit.width = Width::ALL[2];
    visit.pick(at, chat, Component::StepLog);
    visit.toggle_zoom(at, chat);
    visit.keep(chat, |kept| kept.row = Some(row_kept()));

    // The very same tree, from the app's default page.
    assert!(visit.follow(of(Source::Default, &body(48.)), &mut numbers));
    let now = drawn(&visit, 2);
    assert_ne!(now, chat);
    assert!(!visit.holds(chat));
    assert!(!visit.still_mounted(&mounted));
    assert_eq!(visit.zoomed(), None);
    assert!(visit.epoch.picks.is_empty() && visit.kept(now).is_none());
    // The visit itself goes on, with its width.
    assert_eq!(visit.serial(), 1);
    assert_eq!(visit.width, Width::ALL[2]);
}

/// A list left at its end notes no row, so the row it stood at an earlier
/// time is no longer where Back takes it.
#[test]
fn leaving_forgets_the_rows_of_an_earlier_time() {
    let mut numbers = Numbers::default();
    let mut visit = visit(&mut numbers, 1, Source::Group(1), &body(48.));
    let chat = drawn(&visit, 2);
    visit.keep(chat, |kept| kept.row = Some(row_kept()));
    assert_eq!(visit.kept_rows().count(), 1);
    visit.blur();
    assert_eq!(visit.kept_rows().count(), 0);
}

#[test]
fn an_action_made_for_earlier_panes_does_nothing() {
    let mut numbers = Numbers::default();
    let mut visit = visit(&mut numbers, 1, Source::Group(1), &body(48.));
    let (at, chat) = (visit.at(), drawn(&visit, 2));
    let mounted = visit.mounted(chat);
    visit.follow(of(Source::Group(1), &body(90.)), &mut numbers);
    assert!(!visit.toggle_zoom(at, chat));
    assert!(!visit.pick(at, chat, Component::StepLog));
    // The pane itself is still mounted, as it was.
    assert!(visit.still_mounted(&mounted));
    assert!(visit.toggle_zoom(visit.at(), chat));
    assert_eq!(visit.zoomed(), Some(chat));
    assert!(visit.toggle_zoom(visit.at(), chat));
    assert_eq!(visit.zoomed(), None);
}

fn sizes(visit: &Visit, path: &str) -> Vec<Extent> {
    let (_, children) = visit.tree().split_at(path).expect("a split");
    children.iter().map(|child| child.size).collect()
}

/// Drags the divider between the first two panes of `body` 30 points right.
fn drag(visit: &mut Visit) {
    let at = visit.at();
    assert!(visit.hold_gap(at, "v.0", 0, vec![200., 100.], vec![60., 60.]));
    assert!(visit.drag_gap("v.0", 0, 30.));
}

#[test]
fn a_dragged_divider_stays_with_the_split_it_was_dragged_in() {
    let mut numbers = Numbers::default();
    let mut visit = visit(&mut numbers, 1, Source::Group(1), &body(48.));
    let (whole, row_before) = (sizes(&visit, "v"), sizes(&visit, "v.0"));
    drag(&mut visit);
    assert_eq!(visit.held_gap(), Some(("v.0", 0)));
    assert!(visit.drop_gap("v.0", 0, false));
    let dragged = [Extent::Fr(230.), Extent::Fr(70.)];
    assert_eq!(sizes(&visit, "v.0"), dragged);

    // Another split of the page takes other sizes: that shows, and the
    // dragged one stays as it is.
    assert!(visit.follow(of(Source::Group(1), &body(90.)), &mut numbers));
    assert_ne!(sizes(&visit, "v"), whole);
    assert_eq!(sizes(&visit, "v.0"), dragged);

    // The dragged split has other panes now, so the page's own sizes show.
    let mut changed = body(90.);
    let children = changed.split_mut("v.0").unwrap();
    children[1].node = Node::pane(9, Component::Breakdown);
    assert!(visit.follow(of(Source::Group(1), &changed), &mut numbers));
    assert_eq!(sizes(&visit, "v.0"), row_before);
}

#[test]
fn a_drag_called_off_or_overtaken_by_the_page_leaves_the_sizes_it_began_with() {
    let mut numbers = Numbers::default();
    let mut visit = visit(&mut numbers, 1, Source::Group(1), &body(48.));
    let before = sizes(&visit, "v.0");
    // A press that moves nothing is no resize.
    let at = visit.at();
    assert!(visit.hold_gap(at, "v.0", 0, vec![200., 100.], vec![60., 60.]));
    assert!(!visit.drag_gap("v.0", 0, 0.));
    assert!(visit.drop_gap("v.0", 0, false));
    assert_eq!(sizes(&visit, "v.0"), before);

    drag(&mut visit);
    assert!(visit.drop_gap("v.0", 0, true));
    assert_eq!(sizes(&visit, "v.0"), before);

    drag(&mut visit);
    assert!(visit.follow(of(Source::Group(1), &body(90.)), &mut numbers));
    assert_eq!(visit.held_gap(), None);
    assert_eq!(sizes(&visit, "v.0"), before);
    // What the pointer still does belongs to no drag.
    assert!(!visit.drag_gap("v.0", 0, 50.));
    assert!(!visit.drop_gap("v.0", 0, false));
    // Nor does a press on a divider drawn before the change.
    assert!(!visit.hold_gap(at, "v.0", 0, vec![200., 100.], vec![60., 60.]));
}

/// A hold on Stop belongs to the Chat it was begun in, while that shows.
#[test]
fn another_tab_or_a_zoom_elsewhere_takes_the_chat_out_from_under_a_hold() {
    let mut numbers = Numbers::default();
    let mut visit = visit(&mut numbers, 1, Source::Group(1), &body(48.));
    let (at, chat, breakdown) = (visit.at(), drawn(&visit, 2), drawn(&visit, 3));
    let mounted = visit.mounted(chat);
    assert!(visit.still_mounted(&mounted));
    visit.pick(at, chat, Component::StepLog);
    assert!(!visit.still_mounted(&mounted));
    assert_eq!(visit.named_in(), chat, "its header still names the session");
    visit.pick(at, chat, Component::Chat);
    assert!(visit.still_mounted(&mounted));
    visit.toggle_zoom(at, breakdown);
    assert!(!visit.still_mounted(&mounted));
    assert_eq!(visit.named_in(), breakdown);
    assert_eq!(visit.bring_chat(at, breakdown), Some(chat));
    assert_eq!((visit.zoomed(), visit.chat_shown()), (None, Some(chat)));
}

/// A Cache pane of its own (5) over the chat (2), beside a pane of tabs (3)
/// whose page shows the last of them.
fn cached() -> Node {
    let tabbed = |id, tabs: &[Component], shown| {
        let mut pane = Node::pane(id, shown);
        if let Node::Pane { tabs: held, .. } = &mut pane {
            *held = tabs.to_vec();
        }
        pane
    };
    row(vec![
        (
            column(vec![
                (Node::pane(5, Component::Cache), Extent::Px(48.)),
                (Node::pane(2, Component::Chat), Extent::Fr(1.)),
            ]),
            Extent::Fr(2.),
        ),
        (
            tabbed(
                3,
                &[Component::Breakdown, Component::Cache, Component::StepLog],
                Component::StepLog,
            ),
            Extent::Fr(1.),
        ),
        (Node::pane(4, Component::Context), Extent::Fr(1.)),
    ])
}

/// What the page of [`cached`] gives a session without a Cache.
fn uncached() -> Projection {
    let without = Availability {
        cache: false,
        ..ALL
    };
    Projection::of(Source::Group(1), &cached(), None, without)
}

#[test]
fn a_visit_without_its_cache_shows_each_panes_first_other_tab_and_keeps_the_rest() {
    let mut numbers = Numbers::default();
    let mut visit = visit(&mut numbers, 1, Source::Group(1), &cached());
    assert_eq!(visit.cache(), CachePanes::Undecided);
    let (at, tabs) = (visit.at(), drawn(&visit, 3));
    assert!(visit.shows(tabs, Component::StepLog));
    visit.pick(at, tabs, Component::Cache);
    visit.toggle_zoom(at, tabs);
    visit.focus(tabs, true);
    visit.root(tabs, true);

    assert!(visit.drop_cache(uncached(), &mut numbers));
    assert_eq!(visit.cache(), CachePanes::LeftOut);
    assert_ne!(visit.at(), at, "a menu made for the old panes still acts");
    // The first tab left, not the one the page shows.
    assert!(visit.shows(tabs, Component::Breakdown));
    assert_eq!(visit.zoomed(), Some(tabs));
    assert_eq!((visit.focused(), visit.rooted()), (Some(tabs), Some(tabs)));
    assert_eq!(visit.take_refocus(), None);

    // A tab picked in a pane that showed something else stays picked.
    let mut other = self::visit(&mut numbers, 2, Source::Group(1), &cached());
    let tabs = drawn(&other, 3);
    other.pick(other.at(), tabs, Component::Breakdown);
    assert!(other.drop_cache(uncached(), &mut numbers));
    assert!(other.shows(tabs, Component::Breakdown));

    // One whose control had the keyboard takes it itself.
    let mut inside = self::visit(&mut numbers, 3, Source::Group(1), &cached());
    let tabs = drawn(&inside, 3);
    inside.pick(inside.at(), tabs, Component::Cache);
    inside.focus(tabs, true);
    assert!(inside.drop_cache(uncached(), &mut numbers));
    assert_eq!(inside.take_refocus(), Some(tabs));
}

#[test]
fn a_cache_pane_that_goes_takes_its_zoom_and_gives_the_chat_its_keyboard() {
    let mut numbers = Numbers::default();
    let mut visit = visit(&mut numbers, 1, Source::Group(1), &cached());
    let (cache, chat) = (drawn(&visit, 5), drawn(&visit, 2));
    visit.toggle_zoom(visit.at(), cache);
    visit.focus(cache, true);
    assert_eq!(visit.named_in(), cache);
    assert!(visit.drop_cache(uncached(), &mut numbers));
    assert_eq!((visit.zoomed(), visit.named_in()), (None, chat));
    assert_eq!(visit.last_focused(), Some(chat));
    assert_eq!(visit.take_refocus(), Some(chat));
    assert_eq!(visit.take_refocus(), None, "told twice");
    assert_eq!(sizes(&visit, "v")[0], Extent::Fr(2.), "the Chat's room");

    // Another pane keeps its zoom and the keyboard.
    let mut other = self::visit(&mut numbers, 2, Source::Group(1), &cached());
    let context = drawn(&other, 4);
    other.toggle_zoom(other.at(), context);
    other.focus(context, true);
    assert!(other.drop_cache(uncached(), &mut numbers));
    assert_eq!(other.zoomed(), Some(context));
    assert_eq!(other.focused(), Some(context));
    assert_eq!(other.take_refocus(), None);

    // Left before that, it moves only where Back gives the keyboard.
    let mut left = self::visit(&mut numbers, 3, Source::Group(1), &cached());
    let (cache, chat) = (drawn(&left, 5), drawn(&left, 2));
    left.focus(cache, true);
    left.blur();
    assert!(left.drop_cache(uncached(), &mut numbers));
    assert_eq!(left.last_focused(), Some(chat));
    assert_eq!(left.take_refocus(), None);
}

#[test]
fn a_cache_that_goes_calls_off_a_drag_and_leaves_other_dividers_where_they_were_put() {
    let mut numbers = Numbers::default();
    let mut visit = visit(&mut numbers, 1, Source::Group(1), &cached());
    let sizes_of = |visit: &Visit| sizes(visit, "v");
    let hold = |visit: &mut Visit| {
        let (at, least) = (visit.at(), vec![60.; 3]);
        assert!(visit.hold_gap(at, "v", 0, vec![200., 100., 100.], least));
        assert!(visit.drag_gap("v", 0, 30.));
    };
    let before = sizes_of(&visit);
    hold(&mut visit);
    assert!(visit.drop_cache(uncached(), &mut numbers));
    assert_eq!(visit.held_gap(), None);
    assert_eq!(sizes_of(&visit), before);

    // The strip over the chat is gone, so the split has other panes now and
    // takes the page's sizes, as after any change of the page.
    let mut dragged = self::visit(&mut numbers, 2, Source::Group(1), &cached());
    hold(&mut dragged);
    assert!(dragged.drop_gap("v", 0, false));
    assert!(dragged.drop_cache(uncached(), &mut numbers));
    assert_eq!(sizes_of(&dragged), before);
}

/// The page took its Cache panes out by itself meanwhile, or put them in only
/// later: settling changes no pane.
#[test]
fn a_visit_settled_with_no_cache_pane_there_keeps_its_panes() {
    let mut numbers = Numbers::default();
    let mut visit = visit(&mut numbers, 1, Source::Group(1), &cached());
    assert!(visit.follow(uncached(), &mut numbers));
    let at = visit.at();
    assert!(!visit.drop_cache(uncached(), &mut numbers));
    assert_eq!((visit.at(), visit.cache()), (at, CachePanes::LeftOut));

    let none = self::visit(&mut numbers, 2, Source::Group(1), &body(48.));
    assert_eq!(none.cache(), CachePanes::LeftOut);
}
