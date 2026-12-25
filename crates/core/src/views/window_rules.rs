use std::collections::HashSet;

use crate::model::Model;
use crate::panes::rail::{self, RailList};
use crate::wire::fleet::{Fleet, IdentityUpdate};

use super::{Node, PageChoices, Pages, WindowChoices, WindowPages};

/// Applies a fleet identity update and removes missing picks only when a
/// complete list arrives. The return value reports whether the fleet changed.
pub fn apply_window_identity_update<'a, P: 'a, G: 'a, T: 'a>(
    fleet: &mut Fleet,
    update: IdentityUpdate,
    pages: &mut Pages,
    windows: impl IntoIterator<Item = &'a mut WindowPages<P, G, T>>,
) -> bool {
    let listed = matches!(&update, IdentityUpdate::Listed(_));
    let changed = fleet.apply(update);
    if listed && fleet.read {
        let holds = |agent: &str| fleet.agents.contains_key(agent);
        pages.retain_closed_picks(holds);
        for window in windows {
            window.retain_picks(holds);
        }
    }
    changed
}

/// Candidates for empty groups, each once: the Alfonso in focus, then the
/// Alfonsos the rail lists for `list`, in the order it draws them, which
/// leaves out archived ones and those the list's choices leave out. A
/// choice that no Alfonso in the fleet carries adds no one: it never widens
/// the candidates to the whole fleet.
pub fn group_candidates(model: &Model, focus: &str, list: &RailList) -> Vec<String> {
    let mut seen: HashSet<&str> = HashSet::new();
    let focused = Some(focus).filter(|focus| !focus.is_empty());
    focused
        .into_iter()
        .chain(
            rail::order(model, list)
                .into_iter()
                .map(|agent| agent.id.as_str()),
        )
        .filter(|id| seen.insert(id))
        .map(str::to_owned)
        .collect()
}

impl Pages {
    /// Fills shared defaults using the first registered window's choices and
    /// candidates, regardless of which window is handling the event.
    pub fn fill_groups(
        &mut self,
        first: &WindowChoices,
        candidates: &[String],
        fleet: &Fleet,
    ) -> bool {
        let mut changed = false;
        for page in self.live_mut() {
            let choices = first.get(&page.id);
            changed |= page.edit_root(|root| fill_groups(root, choices, candidates, fleet));
        }
        changed
    }
}

fn fill_groups(
    root: &mut Node,
    choices: Option<&PageChoices>,
    candidates: &[String],
    fleet: &Fleet,
) -> bool {
    let Some(choices) = choices else {
        return root.fill_agents(candidates);
    };
    let groups = root.groups();
    let mut occupied: HashSet<_> = groups
        .iter()
        .map(|(id, default)| {
            choices.effective_agent(*id, default, |pick| fleet.agents.contains_key(pick))
        })
        .filter(|agent| !agent.is_empty())
        .collect();
    let mut changed = false;
    for (id, default) in &groups {
        if default.is_empty()
            && !choices.picks.contains_key(id)
            && let Some(candidate) = candidates
                .iter()
                .find(|id| !id.is_empty() && !occupied.contains(id.as_str()))
        {
            changed |= root.set_agent(*id, candidate);
            occupied.insert(candidate);
        }
    }
    changed
}

#[cfg(test)]
mod tests;
