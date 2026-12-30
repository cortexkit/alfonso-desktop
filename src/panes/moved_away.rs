//! What a pane about a Fonso's session says when the Fonso is archived or its
//! computer can't be reached. What the pane read before stays; a pane with
//! nothing to show says why rather than looking empty or waiting forever.

use alfonso_core::model::Agent;
use alfonso_core::panes::moved_away::Why;

use super::context::live::live_session;
use crate::state::InWindow;
use crate::views::Component;

pub(super) fn ended(
    s: &InWindow,
    pane: u64,
    component: Component,
    agent: &Agent,
) -> Option<super::Drawn> {
    let away = s.data.moved_away(&agent.id)?;
    if away.why != Why::PairingEnded
        || s.shown_chat_panes(s.id())
            .iter()
            .any(|(_, id, _)| *id == agent.id)
    {
        return None;
    }
    let id = away.row.clone()?;
    let mut notice = super::notice(s, pane, component, &away.line());
    notice.body = rune::col()
        .min_w(0.)
        .gap(crate::ui::scale::S8)
        .child(notice.body)
        .child(crate::ui::action::compact(
            s,
            &away.button(),
            None,
            true,
            move |s, tx| {
                crate::panes::computers::open_pair_again(s, &id, tx);
            },
        ));
    Some(notice)
}

pub(super) fn words(s: &InWindow, component: Component, agent: &Agent) -> Option<String> {
    let words = if s.data.archived_place(&agent.id).is_some() {
        alfonso_core::panes::archive::archived_notice(&agent.name)
    } else {
        s.data.moved_away(&agent.id)?.in_a_pane()
    };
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
    (!shows).then_some(words)
}
