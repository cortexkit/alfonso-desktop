use alfonso_core::model::{
    Agent, ClosedAsk, Context, Event, Lane, Model, Mood, Source, Turn, Work,
};
use alfonso_core::panes::{asks, board, timeline};

use super::App;
use crate::shown::ShownBy;

/// The model values that are about no one agent: where the data comes from,
/// the minute the ages are worded for, and what to say while the asks haven't
/// been read. Reading them registers the fleet-wide key only.
pub(crate) struct FleetModel<'m> {
    pub(crate) source: Source,
    pub(crate) now: i64,
    pub(crate) asks_unread: Option<&'m str>,
}

/// The key of what every Alfonso is called and where it is placed. No
/// Alfonso's id is empty.
pub(super) const PLACES: &str = "";

/// The key of what a Fonso's picture is drawn from. No Fonso's id has a slash.
fn face_key(id: &str) -> String {
    format!("face/{id}")
}

/// The keys of those of `ids` whose picture is drawn from something else in
/// `model` than in `before`.
pub(super) fn changed_faces<'a>(
    ids: impl IntoIterator<Item = &'a String>,
    model: &Model,
    before: &Model,
) -> Vec<String> {
    fn face<'m>(model: &'m Model, id: &str) -> Option<(&'m str, Option<&'m str>, Mood)> {
        let agent = model.agent(id)?;
        Some((&agent.name, agent.creature.as_deref(), model.mood(agent)))
    }
    ids.into_iter()
        .filter(|id| face(model, id) != face(before, id))
        .map(|id| face_key(id))
        .collect()
}

/// The model as one agent's panes may read it. A pane that draws through
/// this view registers only that agent's key, so it is built again when that
/// agent's data changes and not when another's does. For that to be safe the
/// view must not be able to return another agent's data: every accessor
/// takes the id it was made with.
pub(crate) struct AgentModel<'m, 'id> {
    model: &'m Model,
    id: &'id str,
}

impl<'m> AgentModel<'m, '_> {
    pub(crate) fn agent(&self) -> Option<&'m Agent> {
        self.model.agent(self.id)
    }

    pub(crate) fn needs(&self) -> usize {
        self.model.needs(self.id)
    }

    pub(crate) fn lanes(&self) -> Option<Vec<Lane>> {
        board::lanes_for(self.model, self.id)
    }

    pub(crate) fn timeline(&self) -> Option<&'m [Event]> {
        timeline::events_for(self.model, self.id)
    }

    pub(crate) fn work(&self) -> Option<&'m [Work]> {
        self.model.work.get(self.id).map(Vec::as_slice)
    }

    pub(crate) fn asks(&self) -> asks::Lists<'m> {
        asks::lists(self.model, self.id)
    }

    pub(crate) fn approval_header(&self) -> Option<alfonso_core::panes::approvals_panel::Header> {
        alfonso_core::panes::approvals_panel::for_chat(self.model, self.id)
    }

    pub(crate) fn closed_asks(&self) -> Option<&'m [ClosedAsk]> {
        self.model.closed_asks.get(self.id).map(Vec::as_slice)
    }

    pub(crate) fn turns(&self) -> &'m [Turn] {
        self.model.turns(self.id)
    }

    pub(crate) fn context(&self) -> Option<&'m Context> {
        self.model.context.get(self.id)
    }
}

impl App {
    pub(crate) fn agent_model<'m, 'id>(&'m self, id: &'id str) -> AgentModel<'m, 'id> {
        AgentModel {
            model: ShownBy::of(&self.model, &Some(id.to_owned())),
            id,
        }
    }

    /// The time that ages and countdowns are drawn for, in milliseconds. It
    /// moves once a minute, and what reads it is drawn again then.
    pub fn shown_now(&self) -> i64 {
        self.fleet_model().now
    }

    pub(crate) fn fleet_model(&self) -> FleetModel<'_> {
        let model = ShownBy::of(&self.model, &None);
        FleetModel {
            source: model.source,
            now: model.now,
            asks_unread: model.asks_unread.as_deref(),
        }
    }

    /// The model for what it says of the Alfonsos' names, projects and
    /// workspaces, and of the clock. What is drawn from it is built again
    /// when one of those changes, not at each step an Alfonso takes, so
    /// nothing else may be read from it.
    pub(crate) fn placed_model(&self) -> &Model {
        ShownBy::of(&self.model, &Some(PLACES.to_owned()))
    }

    /// The Fonso `id` and its mood, for its picture alone. What is drawn from
    /// them is built again when its name, creature or mood changes, not at
    /// each step it takes, so nothing else may be read from the Fonso here.
    pub(crate) fn face(&self, id: &str) -> Option<(&Agent, Mood)> {
        let model = ShownBy::of(&self.model, &Some(face_key(id)));
        let agent = model.agent(id)?;
        Some((agent, model.mood(agent)))
    }

    pub(crate) fn avatar_mood(&self, agent: &Agent) -> Mood {
        self.agent_model(&agent.id).model.mood(agent)
    }
}
