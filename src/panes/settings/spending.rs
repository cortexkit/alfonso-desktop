//! The spending limits' shared inputs. Settings lists Spending among its
//! pages as a link: its limits are shown and edited on Budgets in
//! Analytics ([`crate::panes::analytics::budgets`]), which this file gives
//! what the Spending Tracker said and the things it names.

use alfonso_core::panes::spending::{self as rules, settings as limits};
use rune::Tx;

use crate::state::App;

pub(crate) mod scenes;

fn named(agent: &alfonso_core::model::Agent) -> rules::Named {
    rules::Named {
        id: agent.id.clone(),
        name: agent.name.clone(),
        about: None,
        provider: None,
    }
}

/// The Alfonsos on this computer, in the rail's order. One that lives on
/// another computer has its limits there.
fn agents(s: &App) -> Vec<rules::Named> {
    crate::rail::order(&s.model, None)
        .into_iter()
        .filter(|agent| rules::can_budget_here(agent))
        .map(named)
        .collect()
}

/// What the Spending Tracker said, the things it names and the changes
/// held, as Budgets in Analytics makes its page from them.
pub(crate) fn with_inputs<R>(s: &App, page: impl FnOnce(&rules::Inputs<'_>) -> R) -> R {
    let agents = agents(s);
    let every_agent: Vec<_> = s.model.agents.iter().map(named).collect();
    let projects = s
        .data
        .projects
        .registry
        .as_ref()
        .map(rules::projects)
        .unwrap_or_default();
    let (sign_ins, every_sign_in) = s
        .data
        .settings
        .credential_keys
        .list()
        .map(rules::sign_ins)
        .unwrap_or_default();
    let key = limits::key();
    let held = s
        .data
        .settings
        .drafts
        .get(&key)
        .map(|draft| draft.held())
        .unwrap_or_default();
    let open_cards = |id: &str| s.data.approvals.cards.contains_key(id);
    page(&rules::Inputs {
        read: s.data.spending.read.as_ref(),
        events: &s.data.spending.events,
        agents: &agents,
        every_agent: &every_agent,
        projects: &projects,
        sign_ins: &sign_ins,
        every_sign_in: &every_sign_in,
        held,
        open_cards: &open_cards,
        now: s.model.now,
        zone: s.zone(),
    })
}

/// Opens an approval card the Spending Tracker filed, from its row under
/// Limits reached.
pub(crate) fn open_card(s: &mut App, id: &str, tx: &mut Tx) {
    if s.windows.get(tx.window_key()).dialog.is_none() && s.data.approvals.cards.contains_key(id) {
        crate::panes::ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), id);
    }
}
