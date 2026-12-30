//! The pictures of the rail's lists show the sample rows of `LIST_ROWS`, in the
//! order and with the badges the rail works out itself, and the picture of Filter
//! and sort shows a first workspace that holds exactly the five projects its tree
//! draws.

use alfonso_core::panes::rail::{Choice, order};
use rune::Runtime;

use super::{element, focused};
use crate::rail::panel::FILTER_BUTTON;
use crate::rail::panel::filter::{SEARCH, TREE, draft_of};
use crate::rail_scenes::LIST_ROWS;
use crate::screen_tests::nothing_touches::scene;
use crate::state::{App, FIRST};

/// The ids of the Alfonsos the rail of `rt` lists, in its order.
fn listed(rt: &Runtime<App>) -> Vec<String> {
    let list = (*rt.state.windows.first().rail_list).clone();
    order(&rt.state.model, &list)
        .into_iter()
        .map(|agent| agent.id.clone())
        .collect()
}

/// Every list picture shows the sample rows with their badges, each order as the
/// rail sorts it: Chloe follows Stella in Most asks and Project, takes its own
/// alphabetical place in Name and stays out when filtered.
#[test]
fn the_list_pictures_show_the_reference_rows_in_the_rails_own_order() {
    let cases: [(&str, &[&str]); 4] = [
        (
            "rail-lists-rest",
            &[
                "Clio", "Abel", "Mae", "Conrad", "Cora", "Alma", "Colin", "Celia", "Stella",
                "Chloe", "Clara", "Ava", "Paula", "Walter",
            ],
        ),
        (
            "rail-lists-name",
            &[
                "Abel", "Alma", "Ava", "Celia", "Chloe", "Clara", "Clio", "Colin", "Conrad",
                "Cora", "Mae", "Paula", "Stella", "Walter",
            ],
        ),
        (
            "rail-lists-project",
            &[
                "Stella", "Chloe", "Clio", "Ava", "Celia", "Clara", "Mae", "Paula", "Cora",
                "Colin", "Alma", "Conrad", "Walter", "Abel",
            ],
        ),
        ("rail-lists-chosen", &["Clio", "Colin"]),
    ];
    for (name, expected) in cases {
        let rt = scene(name, (1280., 800.), None);
        assert_eq!(listed(&rt), expected, "{name}");
        let badges = rt.state.model.need_counts();
        for (id, waiting, ..) in LIST_ROWS {
            assert_eq!(
                badges.get(id).copied(),
                Some(waiting),
                "{name}: {id}'s badge"
            );
        }
        assert_eq!(rt.state.model.agents.len(), LIST_ROWS.len(), "{name}");
    }
    let rt = scene("rail-lists-chosen", (1280., 800.), None);
    assert!(
        element(&rt, FILTER_BUTTON)
            .and_then(|e| e.label)
            .is_some_and(
                |label| label.starts_with("Filter and sort. Showing bakery-orders and trail-app.")
            )
    );
}

#[test]
fn most_asks_draws_chloe_under_stella_and_steps_through_the_team() {
    let mut rt = scene("rail-lists-rest", (1440., 1600.), None);
    let head = element(&rt, "rail-Stella").unwrap();
    let report = element(&rt, "rail-Chloe").unwrap();
    let next = element(&rt, "rail-Clara").unwrap();
    assert_eq!(report.rect[0] - head.rect[0], 30.);
    assert_eq!(next.rect[0], head.rect[0]);
    assert!(head.rect[1] < report.rect[1] && report.rect[1] < next.rect[1]);
    assert_eq!(report.label.as_deref(), Some("Chloe, reports to Stella"));
    super::click_on(&mut rt, "rail-Stella");
    assert_eq!(*rt.state.windows.first().focus, "Stella");
    for id in ["Chloe", "Clara"] {
        super::press_with(&mut rt, rune::Key::Down, crate::screen_tests::RAIL_STEP);
        assert_eq!(*rt.state.windows.first().focus, id);
    }
}

/// Filter and sort's picture: the rail behind it lists every workspace;
/// the panel has Bakehouse's two projects ticked but not applied, and its
/// tree draws all nine rows, Bakehouse's five projects among them, with no
/// row left out to fit. The search holds the keyboard with no ring.
#[test]
fn the_filter_picture_draws_a_first_workspace_of_exactly_five_projects() {
    let rt = scene("rail-lists-filter", (1280., 800.), Some("2 selected"));
    assert!(rt.state.windows.first().rail_list.is_all());
    assert_eq!(
        draft_of(&rt.state, FIRST).map(|list| list.choices),
        Some(
            ["p-bakery-orders", "p-trail-app"]
                .map(|id| Choice::Project(id.into()))
                .to_vec()
        )
    );
    let tree = element(&rt, TREE).expect("the tree").rect;
    let mut rows: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.role == "treeitem" && !e.exiting)
        .collect();
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    for row in &rows {
        assert!(
            row.rect[1] >= tree[1] - 0.5 && row.rect[1] + row.rect[3] <= tree[1] + tree[3] + 0.5,
            "{:?} is in sight in the tree {tree:?}",
            row.label
        );
    }
    let words: Vec<_> = rows.into_iter().filter_map(|e| e.label).collect();
    assert_eq!(
        words,
        [
            "All workspaces",
            "Bakehouse",
            "bakery-kitchen, in Bakehouse",
            "bakery-orders, in Bakehouse",
            "phrasebook, in Bakehouse",
            "trail-app, in Bakehouse",
            "trail-club, in Bakehouse",
            "Studio",
            "No workspace",
        ]
    );
    let search = focused(&rt).expect("the search holds the keyboard");
    assert_eq!(search.key.as_deref(), Some(SEARCH));
    assert!(!search.focus_visible);
}
