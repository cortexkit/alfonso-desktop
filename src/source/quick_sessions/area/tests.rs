//! Which panes a quick session takes, asked of a real window: the group of
//! its page that counts as focused, with the tabs that window picked, or the
//! app's default page where the window's own has none to give. Asked with
//! every pane a session may ever have, so that windows and groups can be
//! told apart by what they give.

use alfonso_core::views::{Extent, Node, column, focus as default_page, row};
use rune::Runtime;

use super::visit::{Numbers, Visit};
use super::*;
use crate::source::quick_sessions::recorders;
use crate::source::quick_sessions::tests::{A, row_key};
use crate::state::FIRST;

const ALL: Availability = Availability {
    context: true,
    breakdown: true,
    context_map: true,
    step_log: true,
    cache: true,
};

fn tabbed(id: u64, tabs: &[Component]) -> Node {
    let mut pane = Node::pane(id, tabs[0]);
    if let Node::Pane { tabs: held, .. } = &mut pane {
        *held = tabs.to_vec();
    }
    pane
}

fn group(id: u64, agent: &str, body: Node) -> Node {
    Node::Group {
        id,
        agent: agent.to_owned(),
        root: Box::new(body),
    }
}

/// A window whose page is these groups about the sample's first Fonsos: one
/// with a chat in its pane 11; one with chats in its panes 21 and 22, the
/// first beside a context map; an empty one; and one with no chat.
fn window() -> Runtime<App> {
    let mut rt = crate::screen_tests::window_of((1200., 800.));
    rt.update(|s, _| {
        let agents: Vec<String> = s.model.agents.iter().map(|a| a.id.clone()).collect();
        let page = row(vec![
            (
                group(
                    10,
                    &agents[0],
                    column(vec![
                        (Node::pane(11, Component::Chat), Extent::Fr(1.)),
                        (Node::pane(12, Component::Board), Extent::Fr(1.)),
                    ]),
                ),
                Extent::Fr(1.),
            ),
            (
                group(
                    20,
                    &agents[1],
                    row(vec![
                        (
                            tabbed(21, &[Component::Chat, Component::ContextMap]),
                            Extent::Fr(1.),
                        ),
                        (
                            tabbed(22, &[Component::Chat, Component::Breakdown]),
                            Extent::Fr(1.),
                        ),
                    ]),
                ),
                Extent::Fr(1.),
            ),
            (
                group(30, &agents[2], Node::pane(31, Component::Empty)),
                Extent::Fr(1.),
            ),
            (
                group(40, &agents[3], Node::pane(41, Component::Board)),
                Extent::Fr(1.),
            ),
        ]);
        s.set_shown_root(page);
    });
    rt
}

/// Puts window `which`'s keyboard in `pane`, as focusing it does.
fn focus(s: &mut App, which: impl Which, pane: u64) {
    *s.windows.get_mut(which).focused_pane = Some(pane);
}

fn fresh(s: &App, which: impl Which) -> Projection {
    select(s, which, None, ALL)
}

/// The panes `projection` keeps, with the tab each shows.
fn panes(projection: &Projection) -> Vec<(u64, Component)> {
    projection.root.panes()
}

fn entered(projection: Projection, from: Option<u64>) -> Visit {
    let row: alfonso_core::wire::quick_sessions::Row =
        serde_json::from_value(recorders::row(A, "Studio", "qs_a")).unwrap();
    let shown = ShownChat {
        row: row_key(A, "qs_a"),
        chat: alfonso_core::wire::quick_chat::QuickChatKey::of_row(&row),
    };
    Visit::new(1, shown, from, 0, projection, &mut Numbers::default())
}

#[test]
fn the_panes_come_from_the_group_the_window_is_in() {
    let mut rt = window();
    rt.update(|s, _| {
        focus(s, FIRST, 12);
        let taken = fresh(s, FIRST);
        assert_eq!(taken.source, Source::Group(10));
        assert_eq!(panes(&taken), [(11, Component::Chat)]);
        // The person's own pane has a chat, so Chat goes there, not to the
        // group's first, whose other tab shows instead.
        focus(s, FIRST, 22);
        let taken = fresh(s, FIRST);
        assert_eq!(taken.source, Source::Group(20));
        assert_eq!(
            panes(&taken),
            [(21, Component::ContextMap), (22, Component::Chat)]
        );
        focus(s, FIRST, 21);
        assert_eq!(
            panes(&fresh(s, FIRST)),
            [(21, Component::Chat), (22, Component::Breakdown)]
        );
    });
}

#[test]
fn a_group_with_no_chat_and_a_place_take_the_default_pages_panes() {
    let mut rt = window();
    rt.update(|s, tx| {
        let default = default_page();
        let default = Projection::of(Source::Default, default.group_root().unwrap(), None, ALL);
        for pane in [31, 41] {
            focus(s, FIRST, pane);
            assert_eq!(fresh(s, FIRST), default, "pane {pane}");
        }
        s.open_view("Rooms", tx);
        assert!(!s.view_of(FIRST).is_page());
        assert_eq!(fresh(s, FIRST), default);
    });
}

/// Each window takes the panes as it shows them: the tab one window picked
/// is not the other's. Taking them changes neither window's page nor what
/// is saved of the pages.
#[test]
fn two_windows_with_different_tabs_picked_take_different_panes() {
    let mut rt = window();
    rt.update(|s, _| {
        s.open_test_window("w2");
        let second = s.windows.id(Some("w2")).unwrap();
        focus(s, FIRST, 21);
        focus(s, second, 21);
        let before = (
            serde_json::to_string(&*s.pages).unwrap(),
            s.view_of(FIRST).root.clone(),
            s.view_of(second).root.clone(),
        );
        assert_eq!(fresh(s, FIRST), fresh(s, second));
        assert!(s.show_tab(second, 22, Component::Breakdown));
        let picked = s.view_of(second).root.clone();
        assert_ne!(picked, before.2);
        // With Chat in pane 21, pane 22 shows what is left of it, which is
        // its picked tab in one window and its first one in the other.
        focus(s, FIRST, 22);
        focus(s, second, 22);
        assert!(s.show_tab(second, 21, Component::ContextMap));
        let (one, two) = (fresh(s, FIRST), fresh(s, second));
        assert_eq!(one.source, two.source);
        assert_eq!(panes(&one), panes(&two), "a lone tab left is the same");
        assert_eq!(serde_json::to_string(&*s.pages).unwrap(), before.0);
        assert_eq!(s.view_of(FIRST).root, before.1);
        assert_ne!(s.view_of(second).root, before.2);
    });
}

/// While the session stands, its Chat stays in the pane it was given, in
/// whatever the page became, and only another source moves it.
#[test]
fn the_chat_stays_in_its_pane_until_the_panes_come_from_elsewhere() {
    let mut rt = window();
    rt.update(|s, _| {
        focus(s, FIRST, 22);
        let visit = entered(fresh(s, FIRST), Some(22));
        assert_eq!(visit.winner(), 22);
        // The page's own keyboard is let go of once the session covers it.
        *s.windows.first_mut().focused_pane = None;
        s.edit_shown(|page| {
            page.edit_root(|root| {
                let Node::Split { children, .. } = root else {
                    panic!("a row of groups");
                };
                let Node::Group { root, .. } = &mut children[1].node else {
                    panic!("the second group");
                };
                let Node::Split { children, .. } = &mut **root else {
                    panic!("its two panes");
                };
                children[0].size = Extent::Fr(3.);
            })
        });
        let now = select(s, FIRST, Some(&visit), ALL);
        assert_ne!(now, *visit.projection());
        assert_eq!(now.source, Source::Group(20));
        assert_eq!(entered(now, None).winner(), 22);

        // From the default page, whose Chat is pane 4, to a group whose
        // chats are panes 2 and 4: the same number says nothing here, and
        // the first chat has it.
        let default = select(s, FIRST, None, ALL);
        let visit = {
            focus(s, FIRST, 41);
            let taken = fresh(s, FIRST);
            assert_eq!(taken.source, Source::Default);
            entered(taken, Some(41))
        };
        assert_ne!(default.source, Source::Default);
        assert_eq!(visit.winner(), 4);
        let agent = s.model.agents[0].id.clone();
        s.set_shown_root(group(
            1,
            &agent,
            row(vec![
                (Node::pane(2, Component::Chat), Extent::Fr(1.)),
                (
                    tabbed(4, &[Component::Chat, Component::StepLog]),
                    Extent::Fr(1.),
                ),
            ]),
        ));
        let now = select(s, FIRST, Some(&visit), ALL);
        assert_eq!(now.source, Source::Group(1));
        assert_eq!(panes(&now), [(2, Component::Chat), (4, Component::StepLog)]);
    });
}
