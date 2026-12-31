//! Readiness comes from the replies each pane actually uses, not from
//! whether the requests are still in flight. A refusal is an answer too.

use alfonso_core::wire::{flows::Tab, quota::QuotaState, steps::FeedState};

use super::Key;
use crate::panes::{analytics, artifacts, catalog, computers, flows, reader, settings};
use crate::state::{App, WindowId};
use crate::views::Component;

pub(super) fn ready(s: &App, window: WindowId, key: &Key) -> bool {
    match key {
        Key::Fleet => fleet(s),
        Key::Rooms => room(s, window),
        Key::Artifacts => artifact(s, window),
        Key::Automations => flow(s, window),
        Key::Projects => projects(s),
        Key::Permissions => permissions(s),
        Key::Computers => computer_sheets(s, window),
        Key::Vault => vault(s),
        Key::Usage => !matches!(s.data.quotas.state, QuotaState::Reading),
        Key::Catalog => catalog::opening_ready(s, window),
        Key::Analytics(tab) => analytics::opening_ready(s, window, *tab),
        Key::Settings(page) => settings::opening_ready(s, window, page),
        Key::Area(component) => {
            crate::area::opening_ready(*component).is_none_or(|ready| ready(s, window))
        }
        Key::Board(agent) => board(s, agent),
        Key::Chat(agent) => chat(s, agent),
        Key::Cache(agent) => residence(s, agent),
    }
}

pub(super) fn part_ready(s: &App, window: WindowId, key: &Key, component: Component) -> bool {
    match (key, component) {
        (Key::Fleet, Component::Needs) => needs(s),
        (Key::Fleet, Component::Fleet) => fleet_cards(s),
        (Key::Rooms, Component::RoomList) => rooms(s),
        (Key::Artifacts, Component::Artifacts) => artifact_list(s, window),
        (Key::Automations, Component::Flows) => flow_list(s),
        // After the quiet opening, the chat keeps its own reading line and
        // message box; the first answer replaces that line as it always did.
        (Key::Chat(_), _) => true,
        _ => ready(s, window, key),
    }
}

fn fleet(s: &App) -> bool {
    needs(s) && fleet_cards(s)
}

fn fleet_cards(s: &App) -> bool {
    s.data.fleet.failed.is_some()
        || (s.data.fleet.read
            && (s.data.fleet.agents.is_empty()
                || (s.data.residences.read
                    && !matches!(s.data.steps.shown_state(), FeedState::Reading))))
}

fn needs(s: &App) -> bool {
    let asks = alfonso_core::panes::needs::ReadState::asks(&s.data.asks);
    asks.read || asks.failed.is_some()
}

fn residence(s: &App, agent: &str) -> bool {
    s.data.residences.read || s.data.residence(agent).is_some()
}

fn rooms(s: &App) -> bool {
    s.data.rooms.read || s.data.rooms.failed.is_some()
}

fn room(s: &App, window: WindowId) -> bool {
    let picked = s.windows.get(window).panes.room_list.held();
    rooms(s)
        && s.data.selected_room(picked).is_none_or(|room| {
            let feed = s.data.room_feed(&room.id);
            feed.read.is_some() || feed.hub_fault().is_some()
        })
}

fn artifact_list(s: &App, window: WindowId) -> bool {
    let key = artifacts::list_key(s, window, None);
    // More pages are read from the drawn list, after its first page is in
    // sight. They are not a prerequisite for drawing that first page.
    artifacts::held(s, &key)
        .is_some_and(|list| (list.read && !list.pending) || list.failed.is_some())
}

fn artifact(s: &App, window: WindowId) -> bool {
    artifact_list(s, window)
        && reader::picked_review(s, window, None).is_none_or(|id| {
            s.data
                .reviews
                .by_id
                .get(&id)
                .is_some_and(|read| read.detail.is_some() || read.failed.is_some())
        })
}

fn flow_list(s: &App) -> bool {
    let flows = &s.data.flows;
    flows.tab == Tab::Templates || flows.lists.contains_key(&flows.scope)
}

fn flow(s: &App, window: WindowId) -> bool {
    flow_list(s)
        && flows::picked(s, window)
            // An attempt that isn't stored yet has no details to read.
            .is_none_or(|(source, flow)| {
                !flow.stored() || source.held.details.contains_key(&flow.id)
            })
}

fn projects(s: &App) -> bool {
    s.data.projects.registry.is_some() || s.data.projects.failed
}

fn permissions(s: &App) -> bool {
    let held = &s.data.permissions;
    held.failed.is_some()
        || (held.inventory.is_some()
            && (!held.needs_computer_names()
                || s.data.computers.inventory.is_some()
                || s.data.computers.ids.is_some()
                || matches!(s.data.computers.read, Some(Err(_)))))
}

fn computer_sheets(s: &App, window: WindowId) -> bool {
    s.shown_panes(window)
        .iter()
        .all(|(_, component)| match component {
            Component::Computers => computers::opening_ready(s),
            Component::DeviceApprovals => computers::approvals_answered(s),
            _ => true,
        })
}

fn vault(s: &App) -> bool {
    let vault = &s.panes.sign_ins.vault;
    vault.list_failure().is_some()
        || (vault.rows().is_some()
            && (vault.providers().is_some() || vault.providers_failure().is_some()))
}

fn board(s: &App, agent: &str) -> bool {
    let boards = &s.data.boards;
    boards.by_agent.contains_key(agent)
        || boards.failed.contains_key(agent)
        || s.data.moved_away(agent).is_some()
        || s.data.archived_place(agent).is_some()
}

fn chat(s: &App, agent: &str) -> bool {
    use alfonso_chat::list::{screens::Reading, shown::Edge};
    use alfonso_core::wire::transcript::Readable;

    if s.held_chat(agent).is_some_and(|chat| chat.has_items())
        || s.data.moved_away(agent).is_some()
        || s.data.archived_place(agent).is_some()
        || s.data.chat_start(agent).is_some()
    {
        return true;
    }
    let Some(chat) = s.data.chat_of(agent) else {
        return residence(s, agent);
    };
    let reading = Reading::own(&chat);
    s.data.chat_drawn.things(&reading).next().is_some()
        || s.data.chat_drawn.edge_above(&reading) == Some(Edge::Whole)
        || s.data.fonso_chat_words(&chat).is_some()
        || match s.data.fonso_readable(agent, &chat) {
            Readable::Ready => false,
            Readable::Unrecorded => !s.data.may_be_on_a_runner(agent),
            other => other.waiting(sentences::Language::English).is_some(),
        }
}
