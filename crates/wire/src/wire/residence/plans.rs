//! The newer plans waiting on a paired computer, as that computer's fleet
//! watch reports them.
//!
//! This computer's fleet view leaves out the Alfonsos another computer
//! holds, so the plan that waits for one of them is read from the holder's
//! own `fleet.status_watch`, followed with [`super::Reopen::Afresh`]. Only
//! each row's waiting plan leaves here, and what it says of a Fonso's start,
//! for a hire that waits there; the rows' other facts stay with the watch. What the watch said counts from the moment a resync is whole until
//! the watch ends or opens again: in between no plan from that computer is
//! reported, so nothing is offered from a report that may be out of date.

use std::collections::HashMap;

use super::{Residences, Update};
use crate::wire::plan_change::Waiting;
use crate::wire::start_status::StartNews;

#[cfg(test)]
mod tests;

/// One paired computer's fleet, as its watch's updates build it, and the
/// plans it last reported.
pub struct HeldPlans {
    rows: Residences,
    /// Whether a resync was whole since the watch last opened or ended.
    whole: bool,
    /// The plans reported so far, by Alfonso; empty while not whole.
    plans: HashMap<String, Waiting>,
    /// What the last update said of the Fonsos' starts.
    starts: Vec<(String, Option<StartNews>)>,
}

impl Default for HeldPlans {
    fn default() -> Self {
        Self {
            rows: quiet_rows(),
            whole: false,
            plans: HashMap::new(),
            starts: Vec::new(),
        }
    }
}

/// Rows whose count of sessions the log leaves to this computer's fleet.
fn quiet_rows() -> Residences {
    Residences {
        quiet: true,
        ..Residences::default()
    }
}

/// What changed of the plans a paired computer's report says wait there.
#[derive(Clone, Debug, PartialEq)]
pub enum PlansChange {
    /// The report stopped counting: no plan from that computer may show
    /// until its watch's next resync is whole.
    Lost,
    /// A resync is whole: every plan waiting there, by Alfonso.
    Whole(HashMap<String, Waiting>),
    /// The plans of these Alfonsos changed: each one's plan now, or none
    /// where none waits any more, its row left, or it can't be read.
    Rows(Vec<(String, Option<Waiting>)>),
}

impl HeldPlans {
    /// Takes one update of the watch. Returns what changed of the plans it
    /// reports, if anything did.
    pub fn apply(&mut self, update: Update) -> Option<PlansChange> {
        self.starts.clear();
        if !matches!(update, Update::Notice(_)) {
            // The watch opens again from nothing, so what it held goes; a
            // part of a resync, or a patch, that comes before the next whole
            // resync then has nothing to count against.
            self.rows = quiet_rows();
            self.plans.clear();
            return std::mem::take(&mut self.whole).then_some(PlansChange::Lost);
        }
        let changes = self.rows.apply(update);
        if self.whole || changes.resynced {
            let rows = &self.rows;
            self.starts = rows
                .held
                .keys()
                .filter(|agent| changes.says_start(agent))
                .map(|agent| (agent.clone(), rows.start_news(agent)))
                .collect();
        }
        if changes.resynced {
            self.whole = true;
            self.plans = self
                .rows
                .rows
                .iter()
                .filter_map(|(agent, row)| Some((agent.clone(), row.plan.clone()?)))
                .collect();
            return Some(PlansChange::Whole(self.plans.clone()));
        }
        if !self.whole {
            return None;
        }
        let mut changed = Vec::new();
        for agent in changes.agents {
            let plan = self.rows.rows.get(&agent).and_then(|row| row.plan.clone());
            if self.plans.get(&agent) == plan.as_ref() {
                continue;
            }
            match &plan {
                Some(plan) => self.plans.insert(agent.clone(), plan.clone()),
                None => self.plans.remove(&agent),
            };
            changed.push((agent, plan));
        }
        (!changed.is_empty()).then_some(PlansChange::Rows(changed))
    }

    /// What the last update said of the Fonsos' starts, whether or not that
    /// changed; none of a status this app can't read. Empty while the report
    /// isn't whole.
    pub fn take_starts(&mut self) -> Vec<(String, Option<StartNews>)> {
        std::mem::take(&mut self.starts)
    }
}
