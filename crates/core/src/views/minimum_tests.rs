use super::*;
use crate::views::{
    Component, Direction, Extent::Fr, Extent::Px, LEAST_PLAIN, LEAST_WITH_MESSAGE_BOX, LayoutLook,
    column, focus, pane_places, quick_pane_places, row, session,
};

const INSETS: f32 = 2. * PANE_INSET;

fn all(_: &Node, _: Option<&str>) -> bool {
    true
}

fn pane(id: u64, component: Component) -> Node {
    Node::pane(id, component)
}

fn children(sizes: &[Extent]) -> Vec<Child> {
    sizes
        .iter()
        .enumerate()
        .map(|(i, &size)| Child {
            node: pane(i as u64 + 1, Component::Empty),
            size,
        })
        .collect()
}

/// Every component has a least size a pane can draw it at, none so small a
/// divider could crush it, and the panes holding a message box keep it
/// readable. The strips' least is the height the Focus page gives them, so
/// its strips are drawn as they always were.
#[test]
fn every_component_has_a_least_size_from_its_smallest_form() {
    for &component in Component::PICKABLE.iter().chain(&[
        Component::Settings,
        Component::StatusPage,
        Component::SignIns,
        Component::Projects,
        Component::MagicContext,
        Component::Backup,
    ]) {
        let [w, h] = component.least_size();
        assert!((160. ..=400.).contains(&w), "{component:?} least width {w}");
        assert!(
            (STRIP..=200.).contains(&h),
            "{component:?} least height {h}"
        );
    }
    for chat in [Component::Chat, Component::Transcript, Component::Room] {
        assert_eq!(chat.least_size(), LEAST_WITH_MESSAGE_BOX);
        assert!(chat.least_size()[0] >= 320.);
    }
    for strip in [Component::Cache, Component::Context] {
        assert_eq!(strip.least_size()[1], STRIP);
    }
    // A strip's least, with its inset, is the fixed height the Focus page
    // gives it, so laying the page out keeps the strip where it was.
    assert_eq!(STRIP + INSETS, 48.);
    assert_eq!(Component::Empty.least_size(), LEAST_PLAIN);
    assert_eq!(Component::Notes.least_size(), [240., 120.]);
}

/// A split adds its children's least lengths along its axis and takes the
/// largest across it; each pane takes its inset round its least, and a child
/// that doesn't show takes nothing.
#[test]
fn a_split_needs_its_children_side_by_side() {
    let split = row(vec![
        (pane(1, Component::Chat), Fr(1.)),
        (pane(2, Component::Notes), Fr(1.)),
        (pane(3, Component::Board), Px(100.)),
    ]);
    let [w, h] = least_size(&split, false, &all);
    assert_eq!(w, 320. + 240. + 160. + 3. * INSETS);
    assert_eq!(h, 200. + INSETS);
    let hidden = |node: &Node, _: Option<&str>| node.id() != Some(1);
    let [w, h] = least_size(&split, false, &hidden);
    assert_eq!(w, 240. + 160. + 2. * INSETS);
    assert_eq!(h, 120. + INSETS);
}

/// Splits inside splits add up the same way, and a framed group adds its
/// header and margin round its panes.
#[test]
fn a_nested_split_needs_what_its_inner_splits_need() {
    let inner = column(vec![
        (pane(2, Component::Context), Px(48.)),
        (pane(3, Component::Asks), Fr(1.)),
        (pane(4, Component::Notes), Fr(1.)),
    ]);
    let outer = row(vec![(pane(1, Component::Chat), Fr(2.)), (inner, Fr(1.))]);
    let [w, h] = least_size(&outer, false, &all);
    assert_eq!(w, 320. + INSETS + 240. + INSETS);
    assert_eq!(h, (STRIP + INSETS) + (STRIP + INSETS) + (120. + INSETS));
    let group = Node::Group {
        id: 9,
        agent: String::new(),
        root: Box::new(outer.clone()),
    };
    assert_eq!(least_size(&group, false, &all), [w, h]);
    assert_eq!(
        least_size(&group, true, &all),
        [w + 2. * GROUP_MARGIN, h + GROUP_HEADER + 2. * GROUP_MARGIN]
    );
}

/// A pane with tabs needs the most any of its tabs needs, so switching tabs
/// never leaves one squeezed.
#[test]
fn a_tabbed_pane_needs_the_largest_of_its_tabs() {
    let tabbed = Node::Pane {
        id: 1,
        component: Component::Work,
        tabs: vec![Component::Work, Component::Chat, Component::Board],
        chat_detail: None,
    };
    assert_eq!(
        least_size(&tabbed, false, &all),
        [320. + INSETS, 200. + INSETS]
    );
    let alone = pane(1, Component::Work);
    assert_eq!(
        least_size(&alone, false, &all),
        [200. + INSETS, STRIP + INSETS]
    );
}

#[test]
fn quick_fit_leaves_strip_room_under_tabs_and_session_identity() {
    let source = column(vec![
        (
            Node::Pane {
                id: 1,
                component: Component::Context,
                tabs: vec![Component::Context, Component::Breakdown],
                chat_detail: None,
            },
            Px(48.),
        ),
        (pane(2, Component::Context), Px(48.)),
        (pane(3, Component::Chat), Fr(1.)),
    ]);
    let root = session::project(
        &source,
        None,
        session::Availability {
            context: true,
            breakdown: true,
            ..Default::default()
        },
    );
    let Node::Split { children, .. } = &root else {
        panic!("the projected panes share a column");
    };
    let room = [500., 500.];
    let ordinary = Least::new(&root, false, &all, room);
    let quick = Least::for_quick(&root, 3, &all, room);
    let sizes = |least: Least<'_>| {
        fitted(
            children,
            &[true; 3],
            &least.lengths(children, Axis::Column, None),
            room[1],
        )
    };
    assert_eq!(ordinary.of(&children[0].node, None), [248., 48.]);
    assert_eq!(sizes(ordinary), [48., 48., 404.]);

    // The selected Context is narrower than its Breakdown tab. Both tabs
    // fit, and the bare strip and Chat need no extra room.
    assert_eq!(quick.of(&children[0].node, None), [248., 80.]);
    assert_eq!(quick.of(&children[2].node, None), [328., 208.]);
    assert_eq!(sizes(quick), [80., 48., 372.]);

    let identity_on_strip = Least::for_quick(&root, 2, &all, room);
    assert_eq!(identity_on_strip.of(&children[1].node, None), [208., 80.]);
    assert_eq!(sizes(identity_on_strip), [80., 80., 340.]);
}

#[test]
fn quick_fit_compresses_proportionally_when_there_is_too_little_room() {
    let root = column(vec![
        (pane(1, Component::Chat), Fr(1.)),
        (pane(2, Component::Context), Px(48.)),
    ]);
    let Node::Split { children, .. } = &root else {
        unreachable!();
    };
    // The window supplies half the tree's width and height, so the strip
    // with an identity header still gets half of 80, not half of 48.
    let least = Least::for_quick(&root, 2, &all, [164., 144.]);
    assert_eq!(least.of(&root, None), [164., 144.]);
    let heights = least.lengths(children, Axis::Column, None);
    assert_eq!(heights, [104., 40.]);
    assert_eq!(fitted(children, &[true; 2], &heights, 144.), [104., 40.]);
}

/// Where a quick session's panes sit is worked out with the least sizes they
/// are drawn at, so a tabbed strip gets the room of its header there too. A
/// page's own places keep the page's least sizes.
#[test]
fn quick_places_give_forced_headers_their_room() {
    let root = column(vec![
        (
            Node::Pane {
                id: 1,
                component: Component::Context,
                tabs: vec![Component::Context, Component::Breakdown],
                chat_detail: None,
            },
            Px(48.),
        ),
        (pane(2, Component::Chat), Fr(1.)),
    ]);
    let look = LayoutLook {
        held: &|_| None,
        shown: &all,
    };
    let quick = quick_pane_places(&root, 2, [500., 500.], &look);
    assert_eq!(quick.splits["v"], [80., 420.]);
    assert_eq!(quick.panes[&2].0, [0., 80., 500., 420.]);
    let page = pane_places(&root, [500., 500.], None, &look);
    assert_eq!(page.splits["v"], [48., 452.]);
}

/// A gap stops where the pane on either side of it would go below its
/// least, however far it is dragged, and never takes room from any pane but
/// its two neighbours.
#[test]
fn a_dragged_gap_stops_at_either_neighbour_s_least() {
    let mut split = children(&[Px(100.), Fr(1.), Fr(3.)]);
    let sizes = [100., 400., 900.];
    let least = [60., 328., 248.];
    drag_gap(&mut split, &sizes, &least, 1, 50.);
    assert_eq!(split[1].size, Fr(450.));
    assert_eq!(split[2].size, Fr(850.));
    // Toward the left, the pane before the gap stops at its least.
    drag_gap(&mut split, &sizes, &least, 1, -1000.);
    assert_eq!(split[1].size, Fr(328.));
    assert_eq!(split[2].size, Fr(972.));
    // Toward the right, the pane after it stops at its least.
    drag_gap(&mut split, &sizes, &least, 1, 1000.);
    assert_eq!(split[1].size, Fr(1052.));
    assert_eq!(split[2].size, Fr(248.));
    // The fixed pane stays fixed, at its new size, and the pane after the
    // gap stops at its least too.
    drag_gap(&mut split, &sizes, &least, 0, -30.);
    assert_eq!(split[0].size, Px(70.));
    assert_eq!(split[1].size, Fr(430.));
    assert_eq!(split[2].size, Fr(900.));
    drag_gap(&mut split, &sizes, &least, 0, 500.);
    assert_eq!(split[0].size, Px(172.));
    assert_eq!(split[1].size, Fr(328.));
    // A pane already below its least, on a screen smaller than the page,
    // can only grow.
    drag_gap(&mut split, &[30., 400., 900.], &least, 0, -10.);
    assert_eq!(split[0].size, Px(30.));
}

/// A saved share that would put a pane below its least gives it its least,
/// and the room comes from the panes with shares in proportion to their
/// shares; with room to spare, the saved shares stand as they are.
#[test]
fn a_too_narrow_window_gives_each_pane_its_least_first() {
    // Chat saved at 60 points between two wide panes.
    let split = children(&[Fr(800.), Fr(60.), Fr(340.)]);
    let shown = [true; 3];
    let least = [248., 328., 248.];
    let sizes = fitted(&split, &shown, &least, 1200.);
    assert_eq!(sizes[1], 328.);
    let rest = 1200. - 328.;
    assert!((sizes[0] - rest * 800. / 1140.).abs() < 0.01, "{sizes:?}");
    assert!((sizes[2] - rest * 340. / 1140.).abs() < 0.01, "{sizes:?}");
    // A neighbour pushed to its least by that stops there too, and the
    // rest comes from the one left.
    let sizes = fitted(&split, &shown, &least, 840.);
    assert_eq!(sizes, [264., 328., 248.]);
    // Where every share is above its least, the plan stands.
    let roomy = children(&[Fr(1.), Fr(2.), Fr(1.)]);
    assert_eq!(
        fitted(&roomy, &shown, &least, 1600.),
        planned(&roomy, &shown, 1600.)
    );
}

/// A fixed size below a pane's least takes its least; fixed sizes above it
/// stand unless the shares can't give the room, and then the fixed panes
/// give it up in proportion to their sizes.
#[test]
fn fixed_sizes_give_way_only_when_the_shares_cannot() {
    let split = children(&[Px(30.), Fr(1.)]);
    assert_eq!(
        fitted(&split, &[true, true], &[48., 128.], 500.),
        [48., 452.]
    );
    let split = children(&[Px(200.), Px(100.), Fr(1.)]);
    let least = [48., 48., 128.];
    // 300 fixed and 128 for the share is more than 400: the fixed panes
    // give up 28 between them, two to one.
    let sizes = fitted(&split, &[true; 3], &least, 400.);
    assert_eq!(sizes[2], 128.);
    assert!(
        (sizes[0] - (200. - 28. * 2. / 3.)).abs() < 0.01,
        "{sizes:?}"
    );
    assert!((sizes[1] - (100. - 28. / 3.)).abs() < 0.01, "{sizes:?}");
    // A hidden child is laid out at no size and needs no room.
    let sizes = fitted(&split, &[true, false, true], &least, 400.);
    assert_eq!([sizes[0], sizes[2]], [200., 200.]);
}

/// Only a screen smaller than the page squeezes panes below their least,
/// and then each gives up the same share of it.
#[test]
fn a_screen_smaller_than_the_page_shrinks_every_pane_evenly() {
    let split = children(&[Fr(1.), Fr(1.), Px(400.)]);
    let sizes = fitted(&split, &[true; 3], &[300., 100., 200.], 300.);
    assert_eq!(sizes, [150., 50., 100.]);
    let root = row(vec![
        (pane(1, Component::Chat), Fr(1.)),
        (pane(2, Component::Notes), Fr(1.)),
    ]);
    let whole = least_size(&root, false, &all);
    let least = Least::new(&root, false, &all, [whole[0] / 2., 1000.]);
    assert_eq!(least.of(&root, None), [whole[0] / 2., whole[1]]);
    // Before the view is measured nothing is scaled.
    let unmeasured = Least::new(&root, false, &all, [0., 0.]);
    assert_eq!(unmeasured.of(&root, None), whole);
}

/// The Focus page laid out in a window narrower than its saved shares
/// want: the chat saved at 60 points gets its least, and its neighbours
/// share the rest as they were saved.
#[test]
fn the_focus_page_keeps_its_chat_readable_however_it_was_saved() {
    let mut root = focus();
    let Node::Group { root: inner, .. } = &mut root else {
        panic!("the focus page is one group");
    };
    let Node::Split { children, .. } = inner.as_mut() else {
        panic!("the focus page is a row");
    };
    children[0].size = Fr(800.);
    children[1].size = Fr(60.);
    children[2].size = Fr(350.);
    let look = LayoutLook {
        held: &|_| None,
        shown: &all,
    };
    let places = pane_places(&root, [1210., 728.], None, &look);
    let sizes = &places.splits["v.g"];
    assert_eq!(sizes[1], LEAST_WITH_MESSAGE_BOX[0] + INSETS);
    let ratio = sizes[0] / sizes[2];
    assert!((ratio - 800. / 350.).abs() < 0.001, "{sizes:?}");
    // The page itself is left as it was saved.
    let Node::Group { root: inner, .. } = &root else {
        unreachable!()
    };
    let Node::Split { children, .. } = inner.as_ref() else {
        unreachable!()
    };
    assert_eq!(children[1].size, Fr(60.));
}

/// A drop that would leave a pane below its least in the view as it is now
/// is refused; one with room passes, and so does any drop on a screen
/// already smaller than the page that needs no more than the page did.
#[test]
fn a_drop_that_would_squeeze_a_pane_is_refused() {
    let root = row(vec![
        (pane(1, Component::Chat), Fr(1.)),
        (pane(2, Component::Notes), Fr(1.)),
        (pane(3, Component::Board), Fr(1.)),
    ]);
    let dragged = Dragged {
        pane: 3,
        tab: None,
        title: "Board",
    };
    let beside_chat = Landing::Beside(Direction::Left);
    let whole = least_size(&root, false, &all);
    // The board moved beside the chat stays in the same row: same least.
    assert!(drop_fits(&root, dragged, 1, beside_chat, None, whole));
    // Into the notes' tabs, the row needs less.
    assert!(drop_fits(&root, dragged, 2, Landing::Tab, None, whole));
    // Below the notes, the row narrows but the column grows taller than
    // a view just tall enough for one pane.
    let below = Landing::Beside(Direction::Down);
    assert!(!drop_fits(&root, dragged, 2, below, None, whole));
    assert!(drop_fits(
        &root,
        dragged,
        2,
        below,
        None,
        [whole[0], whole[1] * 3.]
    ));
    // An unmeasured view refuses nothing.
    assert!(drop_fits(&root, dragged, 2, below, None, [0., 0.]));
}

/// A window needs its page's least size and its own frame round it, no
/// less than the fixed floor, and no more than its screen has room for.
#[test]
fn a_window_needs_its_page_and_frame_within_its_screen() {
    let page = row(vec![
        (pane(1, Component::Chat), Fr(1.)),
        (pane(2, Component::Notes), Fr(1.)),
    ]);
    let [w, h] = least_size(&page, false, &all);
    let frame = [70., 72.];
    let big = [10_000., 10_000.];
    assert_eq!(
        window_least(&page, false, frame, [0., 0.], big),
        [w + 70., h + 72.]
    );
    assert_eq!(
        window_least(&page, false, frame, [980., 640.], big),
        [980., 640.]
    );
    assert_eq!(
        window_least(&page, false, frame, [0., 0.], [500., 200.]),
        [500., 200.]
    );
}
