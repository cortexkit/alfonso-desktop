//! The newer plans waiting for the Alfonsos the paired computers hold.
//!
//! This computer's fleet view leaves out an Alfonso another computer holds,
//! so the plan that waits for one is read from the holder: one
//! `fleet.status_watch` per paired computer, over its link, while a window
//! shows one of the Alfonsos it holds or a plan dialog is open for one, or
//! while a hire that went there waits to be carried on (`hire_follows`).
//! Callosum keeps few live watches on a link, so it is one watch for each
//! computer, never one for each Alfonso. Only each row's waiting plan comes
//! back ([`HeldPlans`]), and what the row says of a Fonso's start; the rows'
//! other facts stay with the watch. A plan from there shows only while the
//! Alfonso is read through a binding on the very link its watch was opened
//! on, and only while that watch's report is whole: from the watch's end,
//! whatever ended it, until its next resync is whole, none does. The watch
//! then opens again after a growing pause.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use alfonso_core::model::Agent;
use alfonso_core::wire::bindings::{Binding, BindingState, Computer};
use alfonso_core::wire::conn::{Conn, PairedLink};
use alfonso_core::wire::plan_change::Waiting;
use alfonso_core::wire::residence::plans::{HeldPlans, PlansChange, TurnFailure};
use alfonso_core::wire::residence::{self, LastTurnFailed, Reopen};
use alfonso_core::wire::start_status::StartNews;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use super::{Data, Live};
use crate::shown::{Change, Shown, ShownBy};

/// The watch followed on each paired computer, which no draw reads.
#[derive(Default)]
pub(crate) struct Follows {
    by_computer: HashMap<String, Followed>,
    /// The number the last watch was opened under. None is given out
    /// again, so what a stopped watch still sends is dropped.
    last_number: u64,
}

struct Followed {
    link: Arc<dyn PairedLink>,
    number: u64,
    task: AbortHandle,
    /// The Fonsos there that the whole report says haven't started.
    starts: HashMap<String, StartNews>,
}

/// The plans each paired computer's whole report says wait there, by
/// computer, as the panes and the plan dialog read them.
#[derive(Default)]
pub(crate) struct PairedPlans {
    by_computer: HashMap<String, Reported>,
    turn_failures: HashMap<String, ReportedFailures>,
}

struct Reported {
    /// The link the report came over.
    link: Arc<dyn PairedLink>,
    plans: HashMap<String, Waiting>,
}

struct ReportedFailures {
    link: Arc<dyn PairedLink>,
    rows: HashMap<String, TurnFailure>,
}

impl PairedPlans {
    /// The plan waiting for `agent`, read through `binding`: the report of
    /// the computer it names, if that report came over the same link.
    fn plan(&self, binding: &BindingState, agent: &str) -> Option<&Waiting> {
        let BindingState::Bound(Binding {
            computer: Computer::Paired { fingerprint, link },
            ..
        }) = binding
        else {
            return None;
        };
        let reported = self.by_computer.get(fingerprint)?;
        Arc::ptr_eq(&reported.link, link)
            .then(|| reported.plans.get(agent))
            .flatten()
    }

    /// Forgets what `computer` reported. Returns the Alfonsos whose plan
    /// went with it.
    fn forget(&mut self, computer: &str) -> Change<String> {
        let plans = self.by_computer.remove(computer);
        let failures = self.turn_failures.remove(computer);
        let keys: Vec<_> = plans
            .into_iter()
            .flat_map(|report| report.plans.into_keys())
            .chain(
                failures
                    .into_iter()
                    .flat_map(|report| report.rows.into_keys()),
            )
            .collect();
        if keys.is_empty() {
            Change::None
        } else {
            Change::Keys(keys)
        }
    }

    fn report_failures(
        &mut self,
        computer: &str,
        link: Arc<dyn PairedLink>,
        rows: HashMap<String, TurnFailure>,
    ) -> Change<String> {
        let previous = self.turn_failures.remove(computer);
        let mut keys: Vec<_> = previous
            .iter()
            .flat_map(|report| report.rows.iter())
            .filter(|(agent, old)| rows.get(*agent) != Some(*old))
            .map(|(agent, _)| agent.clone())
            .collect();
        keys.extend(
            rows.iter()
                .filter(|(agent, new)| {
                    !previous.as_ref().is_some_and(|report| {
                        Arc::ptr_eq(&report.link, &link) && report.rows.get(*agent) == Some(*new)
                    })
                })
                .map(|(agent, _)| agent.clone()),
        );
        if !rows.is_empty() {
            self.turn_failures
                .insert(computer.to_owned(), ReportedFailures { link, rows });
        }
        if keys.is_empty() {
            Change::None
        } else {
            Change::Keys(keys)
        }
    }

    /// Takes what `computer`'s watch reported over `link`. Returns the
    /// Alfonsos whose plan changed.
    fn apply(
        &mut self,
        computer: &str,
        link: Arc<dyn PairedLink>,
        change: PlansChange,
    ) -> Change<String> {
        match change {
            PlansChange::Lost => self.forget(computer),
            PlansChange::Whole(plans) => {
                let new: HashSet<String> = plans.keys().cloned().collect();
                let old = self.by_computer.insert(
                    computer.to_owned(),
                    Reported {
                        link: link.clone(),
                        plans,
                    },
                );
                let now = &self.by_computer[computer].plans;
                let changed = match old {
                    Some(old) if Arc::ptr_eq(&old.link, &link) => old
                        .plans
                        .iter()
                        .filter(|(agent, plan)| now.get(*agent) != Some(*plan))
                        .map(|(agent, _)| agent.clone())
                        .chain(
                            new.into_iter()
                                .filter(|agent| !old.plans.contains_key(agent)),
                        )
                        .collect(),
                    Some(old) => old.plans.into_keys().chain(new).collect(),
                    None => new.into_iter().collect(),
                };
                Change::Keys(changed)
            }
            PlansChange::Rows(rows) => {
                let Some(reported) = self.by_computer.get_mut(computer) else {
                    return Change::None;
                };
                let mut changed = Vec::with_capacity(rows.len());
                for (agent, plan) in rows {
                    match plan {
                        Some(plan) => reported.plans.insert(agent.clone(), plan),
                        None => reported.plans.remove(&agent),
                    };
                    changed.push(agent);
                }
                Change::Keys(changed)
            }
        }
    }
}

impl Data {
    /// What the Fonso's current holder says of its last failed turn.
    pub(crate) fn last_turn_failure(&self, agent: &str) -> Option<(&LastTurnFailed, bool)> {
        let binding = ShownBy::of(&self.bindings, agent).binding(agent);
        match binding {
            BindingState::Waiting { .. } => None,
            BindingState::Bound(Binding {
                computer: Computer::Paired { fingerprint, link },
                ..
            }) => {
                let report = ShownBy::of(&self.paired_plans, agent)
                    .turn_failures
                    .get(fingerprint)?;
                if !Arc::ptr_eq(&report.link, link) {
                    return None;
                }
                let failure = report.rows.get(agent)?;
                Some((&failure.failure, failure.working))
            }
            _ => {
                let row = self.residence(agent)?;
                Some((
                    row.last_turn_failed.as_ref()?,
                    row.activity == residence::Activity::Busy,
                ))
            }
        }
    }

    /// The newer plan that waits for `agent`, whatever Apply now did with
    /// it: this computer's fleet row's, or, for an Alfonso a paired computer
    /// holds, the one that computer's whole report names. None while the
    /// Alfonso waits for its computer's link.
    pub(crate) fn waiting_plan<'a>(&'a self, agent: &'a Agent) -> Option<&'a Waiting> {
        let binding = ShownBy::of(&self.bindings, &agent.id).binding(&agent.id);
        match binding {
            BindingState::Waiting { .. } => None,
            BindingState::Bound(Binding {
                computer: Computer::Paired { .. },
                ..
            }) => ShownBy::of(&self.paired_plans, &agent.id).plan(binding, &agent.id),
            _ => agent.plan.as_ref(),
        }
    }

    /// The same by the Alfonso's id, for bookkeeping no draw reads.
    pub(crate) fn row_plan(&self, agent: &str) -> Option<&Waiting> {
        let binding = ShownBy::peek(&self.bindings).binding(agent);
        match binding {
            BindingState::Waiting { .. } => None,
            BindingState::Bound(Binding {
                computer: Computer::Paired { .. },
                ..
            }) => ShownBy::peek(&self.paired_plans).plan(binding, agent),
            _ => ShownBy::peek(&self.residences)
                .rows
                .get(agent)?
                .plan
                .as_ref(),
        }
    }

    /// Takes what the watch opened as `number` on `computer` reported:
    /// dropped once that watch was stopped or replaced.
    fn apply_paired_plans(&mut self, computer: &str, number: u64, change: PlansChange) {
        let Some(link) = self
            .paired_follows
            .by_computer
            .get(computer)
            .filter(|followed| followed.number == number)
            .map(|followed| followed.link.clone())
        else {
            return;
        };
        ShownBy::apply(&mut self.paired_plans, |held| {
            held.apply(computer, link, change)
        });
        self.reconcile_plan_submissions();
    }

    /// Takes what the watch opened as `number` on `computer` said of the
    /// Fonsos' starts. A `lost` report no longer counts, so nothing is known
    /// of any of them until the next whole one.
    fn apply_paired_starts(
        &mut self,
        computer: &str,
        number: u64,
        lost: bool,
        said: Vec<(String, Option<StartNews>)>,
    ) {
        let Some(followed) = self
            .paired_follows
            .by_computer
            .get_mut(computer)
            .filter(|followed| followed.number == number)
        else {
            return;
        };
        if lost {
            followed.starts.clear();
            self.hire_follows.tell(Some(computer), |_| Some(None));
            return;
        }
        let said: HashMap<String, Option<StartNews>> = said.into_iter().collect();
        for (agent, news) in &said {
            match news {
                Some(news @ StartNews::Not(_)) => {
                    followed.starts.insert(agent.clone(), news.clone());
                }
                _ => {
                    followed.starts.remove(agent);
                }
            }
        }
        self.hire_follows
            .tell(Some(computer), |agent| said.get(agent).cloned());
    }

    /// Why `agent` on `computer` hasn't started, as that computer's watch
    /// last said, while one is open.
    pub(super) fn paired_start(&self, computer: &str, agent: &str) -> Option<StartNews> {
        self.paired_follows
            .by_computer
            .get(computer)?
            .starts
            .get(agent)
            .cloned()
    }

    /// Stops `computer`'s watch and forgets what it reported.
    fn stop_paired_plans(&mut self, computer: &str) {
        if let Some(followed) = self.paired_follows.by_computer.remove(computer) {
            followed.task.abort();
        }
        self.hire_follows.tell(Some(computer), |_| Some(None));
        ShownBy::apply(&mut self.paired_plans, |held| held.forget(computer));
        self.reconcile_plan_submissions();
    }

    /// How many paired computers' fleets are followed now, for a test.
    #[cfg(test)]
    pub(crate) fn paired_plan_watches(&self) -> usize {
        self.paired_follows.by_computer.len()
    }
}

impl Live {
    /// Follows the fleet of each paired computer that holds one of
    /// `agents`, over the link that Alfonso is read through, and of each
    /// that a followed hire went to, over its current link, and stops
    /// every other such watch. A computer whose link was replaced gets a
    /// new watch on the new link.
    pub(crate) fn follow_paired_plans<'a>(
        &self,
        data: &mut Data,
        agents: impl IntoIterator<Item = &'a str>,
    ) {
        let bindings = ShownBy::peek(&data.bindings);
        let mut wanted: HashMap<&str, &Arc<dyn PairedLink>> = HashMap::new();
        for agent in agents {
            if let BindingState::Bound(Binding {
                computer: Computer::Paired { fingerprint, link },
                ..
            }) = bindings.binding(agent)
            {
                wanted.entry(fingerprint.as_str()).or_insert(link);
            }
        }
        for computer in data.hire_follows.computers() {
            if let Some(Binding {
                computer: Computer::Paired { fingerprint, link },
                ..
            }) = Shown::peek(&data.computer_bindings).get(computer)
            {
                wanted.entry(fingerprint.as_str()).or_insert(link);
            }
        }
        if wanted.is_empty() && data.paired_follows.by_computer.is_empty() {
            return;
        }
        let wanted: Vec<(String, Arc<dyn PairedLink>)> = wanted
            .into_iter()
            .map(|(computer, link)| (computer.to_owned(), link.clone()))
            .collect();
        let stale: Vec<String> = data
            .paired_follows
            .by_computer
            .iter()
            .filter(|(computer, followed)| {
                !wanted
                    .iter()
                    .any(|(wanted, link)| wanted == *computer && Arc::ptr_eq(link, &followed.link))
            })
            .map(|(computer, _)| computer.clone())
            .collect();
        for computer in stale {
            data.stop_paired_plans(&computer);
        }
        for (computer, link) in wanted {
            if !data.paired_follows.by_computer.contains_key(&computer) {
                self.watch_paired_plans(data, computer, link);
            }
        }
    }

    /// Opens `computer`'s fleet watch over `link`, under a new number.
    fn watch_paired_plans(&self, data: &mut Data, computer: String, link: Arc<dyn PairedLink>) {
        let conn = Conn::Paired {
            fingerprint: computer.clone(),
            link: link.clone(),
            name: data.computer_label(&computer).map(str::to_owned),
        };
        let follows = &mut data.paired_follows;
        follows.last_number += 1;
        let number = follows.last_number;
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (out, there) = (self.out.clone(), computer.clone());
        let forward = async move {
            let mut held = HeldPlans::default();
            let mut last_failures = HashMap::new();
            while let Some(update) = rx.recv().await {
                let change = held.apply(update);
                let starts = held.take_starts();
                let failures = held
                    .take_turn_failures()
                    .filter(|rows| *rows != last_failures);
                if let Some(rows) = &failures {
                    last_failures.clone_from(rows);
                }
                if change.is_none() && starts.is_empty() && failures.is_none() {
                    continue;
                }
                let there = there.clone();
                let told = out.change(move |data| {
                    let lost = change == Some(PlansChange::Lost);
                    data.apply_paired_starts(&there, number, lost, starts);
                    if let Some(change) = change {
                        data.apply_paired_plans(&there, number, change);
                    }
                    if let Some(rows) = failures
                        && let Some(link) = data
                            .paired_follows
                            .by_computer
                            .get(&there)
                            .filter(|followed| followed.number == number)
                            .map(|followed| followed.link.clone())
                    {
                        ShownBy::apply(&mut data.paired_plans, |held| {
                            held.report_failures(&there, link, rows)
                        });
                    }
                });
                if !told {
                    return;
                }
            }
        };
        let task = self.runtime.spawn(async move {
            tokio::join!(residence::follow(conn, Reopen::Afresh, tx), forward);
        });
        follows.by_computer.insert(
            computer,
            Followed {
                link,
                number,
                task: task.abort_handle(),
                starts: HashMap::new(),
            },
        );
    }
}

#[cfg(test)]
tests_in! { source: mod tests; }
