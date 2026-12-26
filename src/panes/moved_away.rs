//! What a pane about a Fonso's session says while the Fonso lives on another
//! computer whose chats can't be reached from here. What the pane read before
//! stays; one that has nothing to show says where the Fonso is, in place of a
//! read that never ends or a list that only looks empty.

use alfonso_core::model::Agent;

use super::context::live::live_session;
use crate::state::InWindow;
use crate::views::Component;

pub(super) fn words(s: &InWindow, component: Component, agent: &Agent) -> Option<String> {
    let away = s.data.moved_away(&agent.id)?;
    let read = s.agent_model(&agent.id);
    let shows = match component {
        Component::Board => read.lanes().is_some_and(|lanes| !lanes.is_empty()),
        Component::Asks => {
            let asks = read.asks();
            !asks.open.is_empty() || asks.closed.is_some_and(|closed| !closed.is_empty())
        }
        Component::Work => read.work().is_some_and(|work| !work.is_empty()),
        Component::Timeline => read.timeline().is_some_and(|events| !events.is_empty()),
        Component::Cache => {
            let stored = s.data.loaded_steps(&agent.id);
            !read.turns().is_empty() || stored.is_some_and(|stored| !stored.older().is_empty())
        }
        Component::Context | Component::Breakdown | Component::ContextMap => {
            live_session(&s.data, &agent.id).is_ok_and(|session| {
                matches!(s.data.breakdown(&session), Some(Ok(_)))
                    || component == Component::Context
                        && matches!(s.data.meta(&session), Some(Ok(_)))
            })
        }
        Component::Notes => crate::magic_context::notes::lists_any(s, agent),
        Component::Shells => super::shells::lists_any(s, agent),
        Component::StepLog => super::step_log::lists_any(s, agent),
        _ => return None,
    };
    (!shows).then(|| away.in_a_pane())
}
