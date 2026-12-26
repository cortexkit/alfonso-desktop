//! Pictures of panes with nothing to show: an Alfonso's own panes, the
//! places about the whole computer, and the other lists, each read and
//! found empty.

use alfonso_core::model::Source;
use alfonso_core::views::{Component, Extent::Fr, Node, column, row};
use alfonso_core::wire::flows::Overview;
use alfonso_core::wire::snapshot::Update;

use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("empty-panes-focus", focus),
    ("empty-panes-places", places),
    ("empty-panes-more", more),
];

/// The first Alfonso's Focus page with no lanes, no notes, nothing asked of
/// the person and no model steps.
fn focus(s: &mut App) {
    crate::source::magic_context::NotesScene::empty(s);
    let agent = s.model.agents[0].id.clone();
    s.model.boards.insert(agent.clone(), Default::default());
    s.model.asks.retain(|ask| ask.agent != agent);
    s.model.cache.remove(&agent);
}

/// The Rooms and Flows lists stacked on the left, each read and empty,
/// beside the room the Rooms place shows, with the Notices panel open over
/// that room and empty too, so it covers none of the lists.
fn places(s: &mut App) {
    *s.windows.scene_mut().rail_open = false;
    s.set_shown_root(row(vec![
        (
            column(vec![
                (Node::pane(2, Component::RoomList), Fr(1.)),
                // Taller than the room list, for the switches above its list.
                (Node::pane(4, Component::Flows), Fr(1.3)),
            ]),
            Fr(62.),
        ),
        (Node::pane(5, Component::Room), Fr(38.)),
    ]));
    s.model.source = Source::Live;
    s.data.apply_rooms(Update::All {
        rows: Vec::new(),
        at: None,
    });
    s.data.flows.apply_list(
        None,
        Ok((
            Overview {
                as_of: s.model.now,
                flows: Vec::new(),
                membership_unknown: false,
                ..Overview::default()
            },
            Vec::new(),
        )),
    );
    crate::notices_panel::scenes::empty(s);
}

/// The first Alfonso's Timeline and Artifacts in its group, beside the
/// Asks, Artifacts and Catalog panes about the whole computer, each read and
/// empty. The design sample's artifact lists are read and empty already.
fn more(s: &mut App) {
    let agent = s.model.agents[0].id.clone();
    *s.windows.scene_mut().rail_open = false;
    let pair = |top: (u64, Component), bottom: (u64, Component)| {
        column(vec![
            (Node::pane(top.0, top.1), Fr(1.)),
            (Node::pane(bottom.0, bottom.1), Fr(1.)),
        ])
    };
    s.set_shown_root(row(vec![
        (
            Node::Group {
                id: 1,
                agent: agent.clone(),
                root: Box::new(pair((2, Component::Timeline), (3, Component::Artifacts))),
            },
            Fr(1.),
        ),
        (
            pair((4, Component::Needs), (5, Component::Artifacts)),
            Fr(1.),
        ),
        (Node::pane(6, Component::Catalog), Fr(1.)),
    ]));
    s.model.timeline.insert(agent, Vec::new());
    s.model.asks.clear();
    crate::panes::catalog::scenes::fill(s);
    s.data.cloud_catalog.packages = Some(Vec::new());
}
