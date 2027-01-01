//! Keeps the Basal overviews in sight, and the picked flow, current: the
//! Flows place's, read for the Alfonso its picker holds or for every
//! Alfonso, one for the Alfonso of each group a Flows pane shows, and one
//! for the Alfonso whose "What it is made of" page shows its Flows tab.
//! Each overview has a watch of its own while in sight, shared by every
//! window that shows it.
//!
//! An Alfonso's persona flow list is read when a pane or page wanting it
//! comes into sight, again when the Alfonso's binding, persona or
//! configuration revision changes, after each Turn off or Turn on, and
//! when its overview changes while the list waits for a flow to show
//! there. Every read is numbered as it begins, so an older answer never
//! replaces a newer one, and nothing read for an earlier binding or
//! persona is shown for the new one.
//!
//! What was asked over one connection counts for nothing over the next. An
//! overview read before the connection was lost or made again changes
//! nothing once it lands, and a flow's row that stands for an attempt to
//! install it, with no flow stored, is never read in full.
//!
//! The flows of the paired computers are read beside these, each over its own
//! link and into its own store (`there.rs`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicI64, Ordering},
};

use alfonso_core::model::Source;
use alfonso_core::panes::flows as rules;
use alfonso_core::wire::flows::{Flows, Page, REREAD, Refused, Scope, Tab};
use alfonso_core::wire::persona_flows::{ConfiguredAt, ListScope};
use alfonso_core::wire::{Op, SnapshotEvent};
use rune::Tx;

use super::{Data, Live};
use crate::shared_clock::Now;
use crate::state::{App, Which};
use crate::views::Component;

#[cfg(test)]
tests_in! { source: mod attempt_tests; }
mod extra;
#[cfg(test)]
pub(crate) use extra::HeldOverride;
pub(crate) use extra::override_persona;
#[cfg(test)]
tests_in! { source: mod freshness_tests; }
mod link;
pub(crate) mod restore;
#[cfg(test)]
tests_in! { source: mod made_of_tests; }
#[cfg(test)]
mod replay;
mod there;
use there::Wanted;
pub(crate) use there::{Homes, Roster, Stores, scene_there};

/// Which overview and detail requests a poll may make.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Demand {
    /// Every overview a pane or page in sight draws from: the Flows place's
    /// scope, for its list or the Flow details beside it, and the Fonso
    /// shown in each group’s Flows pane, Automations page, or retirement review.
    overviews: BTreeSet<Scope>,
    /// The Automations place shows the local restore review on its list tab.
    restore: bool,
    detail: Option<String>,
    templates: bool,
    /// The Fonsos whose persona’s flow list is read: the owner of
    /// the flow whose details are shown, and those shown in an Automations
    /// page or retirement review. One read serves every window that needs it.
    personas: BTreeSet<String>,
    /// The Alfonsos a page in sight keeps a flow turned on for whose copy
    /// has yet to show in its persona's list: a change in such an
    /// Alfonso's overview makes its list due again, as a pending
    /// declaration in the list does.
    marked: BTreeSet<String>,
    /// The scopes whose removed flows a list in sight shows open, each with
    /// whether the end of that list is in sight, so its next page is read.
    removed: BTreeMap<Scope, bool>,
    /// What the same pages need from each paired computer, by fingerprint.
    there: BTreeMap<String, Wanted>,
}

impl Demand {
    /// Whether a page needs `scope`'s overview from the paired `computer`.
    fn wants(&self, computer: &str, scope: &Scope) -> bool {
        self.there
            .get(computer)
            .is_some_and(|wanted| wanted.overviews.contains(scope))
    }

    /// What the flow panes and pages of every open window want, each from
    /// its own selection. The overviews, persona lists and removed flows
    /// are every window's together. The flow whose details are read, which
    /// only one request can carry, comes from the first window, in the
    /// order the windows were opened, that wants one.
    pub(crate) fn in_sight(s: &App) -> Self {
        s.windows
            .ids()
            .into_iter()
            .map(|window| Self::visible(s, window))
            .fold(Self::default(), |mut union, next| {
                union.overviews.extend(next.overviews);
                union.personas.extend(next.personas);
                union.marked.extend(next.marked);
                for (scope, near) in next.removed {
                    *union.removed.entry(scope).or_default() |= near;
                }
                for (computer, wanted) in next.there {
                    union.there.entry(computer).or_default().join(wanted);
                }
                Self {
                    detail: union.detail.or(next.detail),
                    templates: union.templates || next.templates,
                    restore: union.restore || next.restore,
                    ..union
                }
            })
    }

    pub(crate) fn visible(s: &App, which: impl Which) -> Self {
        if s.model.source != Source::Live {
            return Self::default();
        }
        let mut demand = Self::of_panes(s, which);
        // The page reads the same overview, templates and persona list as
        // a Flows pane in a group would, whether or not one is in sight.
        if let Some(agent) = made_of_flows(s, which) {
            demand.overviews.insert(Some(agent.to_owned()));
            demand.templates = true;
            demand.personas.insert(agent.to_owned());
            // After Turn on, refresh the persona list on overview changes
            // until the list includes the new copy of the flow.
            if crate::dialog::persona_config::marked_agent(s, which).as_deref() == Some(agent) {
                demand.marked.insert(agent.to_owned());
            }
        }
        if let Some(agent) = crate::dialog::details::retirement_preview(s, which)
            && s.data.binding_number(agent).is_some()
            && !s.data.elsewhere(agent)
        {
            demand.overviews.insert(Some(agent.to_owned()));
            demand.personas.insert(agent.to_owned());
        }
        // A Fonso of a paired computer: its flows are that computer's.
        if let Some((computer, agent)) = made_of_flows_there(s, which) {
            let wanted = Wanted {
                overviews: BTreeSet::from([Some(agent.to_owned())]),
                templates: true,
                ..Wanted::default()
            };
            demand.there.entry(computer).or_default().join(wanted);
        }
        demand
    }

    /// What the Flows and Flow details panes the window `which` shows want.
    fn of_panes(s: &App, which: impl Which) -> Self {
        let held = &s.data.flows;
        let selection = crate::panes::flows::selection(s, which);
        let templates_tab = !selection.alone && held.tab == Tab::Templates;
        let place = if templates_tab {
            None
        } else {
            held.scope.clone()
        };
        let mut demand = Self::default();
        let (mut list, mut details) = (false, false);
        for (pane, component) in s.shown_panes(which) {
            match component {
                Component::Flows => {
                    let group = crate::panes::flows::group_of(s, which, pane);
                    let scope = group.map_or_else(|| place.clone(), rules::group_scope);
                    // The place's list shows no flows on its Templates tab;
                    // a pane in a group has no such tab.
                    let lists = group.is_some() || !templates_tab;
                    let removed = (lists
                        && held.show_removed
                        && crate::panes::flows::offers_removed(s, which, pane, group))
                    .then(|| crate::panes::flows::removed_near(s, which, &scope));
                    if !lists {
                        // The templates are this computer's alone.
                        list = true;
                        demand.overviews.insert(scope);
                        continue;
                    }
                    if let Some(chosen) = group
                        .is_none()
                        .then(|| crate::panes::flows::pending_scope(s))
                        .flatten()
                    {
                        list |= demand.add_list(s, chosen, None);
                    }
                    list |= demand.add_list(s, &scope, removed);
                    if group.is_none() && s.view_of(which).id == rules::SAVED_PLACE_ID {
                        demand.restore = demand.overviews.contains(&scope);
                        for wanted in demand.there.values_mut() {
                            wanted.restore |= wanted.overviews.contains(&scope);
                        }
                    }
                }
                Component::FlowDetails => {
                    details = true;
                    demand.add_overviews(s, &place);
                }
                _ => {}
            }
        }
        if !rules::wants_overview(list || !demand.there.is_empty(), details) {
            return Self::default();
        }
        let selected = if details && !templates_tab {
            crate::panes::flows::picked(s, which)
        } else {
            None
        };
        // A row that stands for an attempt alone has nothing more to read:
        // Basal stores no flow for it, and nothing in its details can be
        // turned off.
        let there = selected.and_then(|(source, flow)| Some((source.computer?, flow)));
        if let Some((computer, flow)) = there {
            let wanted = demand.there.entry(computer.to_owned()).or_default();
            wanted.detail = flow.stored().then(|| flow.id.clone());
            wanted.templates |= rules::group_key(flow).is_some();
        }
        let selected = selected
            .filter(|(source, _)| source.computer.is_none())
            .map(|(_, flow)| flow);
        let stored = selected.filter(|flow| flow.stored());
        Self {
            detail: stored.map(|flow| flow.id.clone()),
            templates: list || selected.is_some_and(|flow| rules::group_key(flow).is_some()),
            personas: stored
                .filter(|flow| flow.display.persona.is_some())
                .and_then(|flow| flow.owner.clone())
                .into_iter()
                .collect(),
            ..demand
        }
    }

    /// Adds the overviews a list or details read for `scope` draws from, on
    /// each computer they are read from. Says whether this one is among them.
    fn add_overviews(&mut self, s: &App, scope: &Scope) -> bool {
        let computers = match s.data.flow_homes(scope) {
            Homes::Here => {
                self.overviews.insert(scope.clone());
                return true;
            }
            Homes::There(computer) => vec![computer],
            Homes::All => {
                self.overviews.insert(scope.clone());
                s.data.links.paired_computers().into_iter().collect()
            }
        };
        let here = self.overviews.contains(scope);
        for computer in computers {
            let wanted = self.there.entry(computer).or_default();
            wanted.overviews.insert(scope.clone());
        }
        here
    }

    /// [`Self::add_overviews`] for a list, which also reads the templates'
    /// names and, with `removed`, the removed flows it shows open: `removed`
    /// says whether the end of those is in sight.
    fn add_list(&mut self, s: &App, scope: &Scope, removed: Option<bool>) -> bool {
        let here = self.add_overviews(s, scope);
        if let Some(near) = removed.filter(|_| here) {
            *self.removed.entry(scope.clone()).or_default() |= near;
        }
        for wanted in self.there.values_mut() {
            if !wanted.overviews.contains(scope) {
                continue;
            }
            wanted.templates = true;
            if let Some(near) = removed {
                *wanted.removed.entry(scope.clone()).or_default() |= near;
            }
        }
        here
    }

    /// Records a read of the first overview in demand that is due as under
    /// way, and gives its scope; none once no other is due.
    fn begin_overview(&self, held: &mut Flows) -> Option<Scope> {
        self.overviews
            .iter()
            .find(|scope| held.begin_list(scope))
            .cloned()
    }

    /// Records the read of the next page of the first removed flows in
    /// demand that want one as under way, and gives its scope and page;
    /// none once no other wants one.
    pub(crate) fn begin_removed(&self, held: &mut Flows) -> Option<(Scope, Page)> {
        self.removed.iter().find_map(|(scope, near)| {
            let page = held
                .removed
                .entry(scope.clone())
                .or_default()
                .begin(*near)?;
            Some((scope.clone(), page))
        })
    }
}

/// The Alfonso whose "What it is made of" page the window `which` shows on
/// its Flows tab, with no other dialog over it, when that Alfonso is in the
/// fleet and read through this computer. An Alfonso held on a paired
/// computer, waiting for that computer's link, or whose binding isn't
/// decided yet is read from nowhere here: this computer's answer would be
/// about an Alfonso it may not hold. The hire form's page and its preview
/// show no Alfonso that exists yet, so they read nothing either.
fn made_of_flows(s: &App, which: impl Which) -> Option<&str> {
    let agent = crate::dialog::persona_config::flows_shown(s, which)?;
    let here = s.agent(agent).is_some()
        && s.data.binding_number(agent).is_some()
        && !s.data.elsewhere(agent);
    here.then_some(agent)
}

/// The same for an Alfonso that lives on a paired computer, with that
/// computer: its flows are read there, once the page may show them.
fn made_of_flows_there(s: &App, which: impl Which) -> Option<(String, &str)> {
    let agent = crate::dialog::persona_config::flows_shown(s, which)?;
    s.agent(agent)?;
    match s.data.flow_homes(&Some(agent.to_owned())) {
        Homes::There(computer) => Some((computer, agent)),
        Homes::Here | Homes::All => None,
    }
}

/// What `agent`'s persona flow list is read for now: the binding it is
/// read through and the persona its configuration was last read at.
fn list_scope(data: &Data, agent: &str) -> ListScope {
    let configuration = data
        .configurations
        .of(agent)
        .and_then(|held| held.read.as_ref())
        .map(|read| ConfiguredAt {
            persona: read.persona.id.clone(),
            version: read.persona.version.clone(),
            revision: read.revision,
        });
    ListScope {
        binding: data.binding_number(agent),
        configuration,
    }
}

#[cfg(test)]
#[test]
fn a_picked_flow_pane_starts_a_read_and_closing_it_withdraws_demand() {
    use crate::screen_tests::layout_mode;

    let mut rt = layout_mode::window();
    rt.update(|s, _| s.model.source = Source::Live);
    assert!(
        Demand::visible(&rt.state, crate::state::FIRST)
            .overviews
            .is_empty()
    );
    layout_mode::split(&mut rt);
    layout_mode::letter(&mut rt, "r");
    layout_mode::pick(&mut rt, Component::Flows.title());
    // The pane was picked inside the Focus page's group, so it reads the
    // flows of that group's Alfonso, not the Flows place's list.
    let groups = rt.state.view_of(crate::state::FIRST).root.groups();
    let [(_, agent)] = &groups[..] else {
        panic!("the Focus page holds one group");
    };
    assert!(!agent.is_empty(), "the group holds a Fonso");
    assert_eq!(
        Demand::visible(&rt.state, crate::state::FIRST).overviews,
        BTreeSet::from([Some(agent.clone())])
    );
    layout_mode::letter(&mut rt, "x");
    assert!(Demand::visible(&rt.state, crate::state::FIRST) == Demand::default());
}

#[cfg(test)]
#[test]
fn the_retirement_review_asks_for_its_fonsos_automations() {
    let mut rt = crate::screen_tests::window_of((1440., 900.));
    let id = rt.state.model.agents[0].id.clone();
    rt.update(|s, tx| {
        s.model.source = Source::Live;
        s.data.decide_for_test(&id);
        crate::dialog::details::open_agent_retirement(s, &id, tx);
    });
    let demand = Demand::visible(&rt.state, crate::state::FIRST);
    assert!(demand.overviews.contains(&Some(id.clone())));
    assert!(demand.personas.contains(&id));
    assert!(!demand.templates, "retirement does not offer templates");
}

#[derive(Default)]
pub(super) struct Driver {
    demand: Arc<Mutex<Demand>>,
    leases: HashMap<Scope, Arc<AtomicI64>>,
    /// The requests an older Automations refused over this connection, which
    /// every overview then goes without.
    refused: Arc<Refused>,
    renew_at: Option<f64>,
    templates_due: bool,
    /// The Alfonsos whose persona flow list came into demand since its
    /// last read began, so a read of it is to start.
    personas_due: BTreeSet<String>,
    there: there::Drivers,
    #[cfg(test)]
    replay: Option<Arc<replay::Replay>>,
}

impl Live {
    pub(crate) fn set_flow_demand(&mut self, shown: &Demand) {
        let driver = &mut self.flow_reads;
        let mut current = driver.demand.lock().expect("flow demand");
        if current.overviews != shown.overviews {
            // The watch of each overview that left sight closes on its
            // loop's next demand check.
            for scope in current.overviews.difference(&shown.overviews) {
                if let Some(token) = driver.leases.get(scope) {
                    token.store(0, Ordering::Relaxed);
                }
            }
            driver.renew_at = None;
        }
        if current.there != shown.there {
            driver.there.let_go(shown);
            driver.there.renew_now();
        }
        if current.templates != shown.templates {
            driver.templates_due = shown.templates;
        }
        if current.personas != shown.personas {
            // Each Alfonso that came into demand is read once, whichever
            // windows want it; one that left is no longer read.
            driver
                .personas_due
                .retain(|agent| shown.personas.contains(agent));
            driver
                .personas_due
                .extend(shown.personas.difference(&current.personas).cloned());
        }
        if *current != *shown {
            *current = shown.clone();
        }
    }

    pub(crate) fn read_flows(&mut self, data: &mut Data, shown: Demand, now: Now, tx: &mut Tx) {
        use super::first_reads::Place::Automations;
        self.set_flow_demand(&shown);
        self.follow_list_scopes(data, &shown);
        let consumer = self.consumer.get().cloned();
        let Some(call) = self.flow_link() else {
            self.restore_here(data, None, false);
            return;
        };
        follow_link(data, &call);
        if self.restore_here(data, shown.restore.then_some(&call), shown.restore) {
            let held = crate::shown::Shown::quiet(&mut data.flows);
            for scope in &shown.overviews {
                held.reread_after_restore(scope);
            }
        }
        let first = data.first_reads.needs_call(Automations);
        if shown.overviews.is_empty() && !first {
            return;
        }
        for scope in &shown.overviews {
            self.follow_overview(data, scope, &call, true);
        }
        if first && !shown.overviews.contains(&None) {
            self.follow_overview(data, &None, &call, false);
        }
        let driver = &mut self.flow_reads;
        let now = now.seconds();
        let renew = driver.renew_at.is_none_or(|at| at <= now);
        if renew && !shown.overviews.is_empty() {
            driver.renew_at = Some(now + REREAD.as_secs_f64());
            // A timed poll can renew a quiet watch without drawing a frame.
            // If the pane is gone when it comes due, the poll asks for no more.
            tx.wake_after(REREAD);
        }
        // Nothing is asked while the connection is down. A read then could
        // only fail or land over the next connection, and count for nothing.
        let held = crate::shown::Shown::quiet(&mut data.flows);
        let mut first =
            first && data.sign_ins_transport_epoch != Some(0) && held.begin_first_list(&None);
        while data.sign_ins_transport_epoch != Some(0) {
            let scope = if std::mem::take(&mut first) {
                None
            } else if let Some(scope) = shown.begin_overview(held) {
                scope
            } else {
                break;
            };
            if scope.is_none() {
                data.first_reads.asked(Automations);
            }
            if shown.overviews.contains(&scope) {
                tx.wake_after(REREAD);
            }
            let arrival = held.watches[&scope].sender();
            let call = call.clone();
            self.runtime.spawn(async move {
                let result = call.overview(&scope).await;
                let _ = arrival.send(SnapshotEvent::Read(result));
            });
        }
        self.read_flow_extras(data, &shown, &call);
        if let Some(id) = shown
            .detail
            .as_ref()
            .filter(|id| data.flows.details_due(id) && data.flows.begin_details(id))
            .cloned()
        {
            tx.wake_after(REREAD);
            let out = self.out.clone();
            self.runtime.spawn(async move {
                let result = call.details(&id).await;
                out.change(move |data| data.flows.apply_details(id, result));
            });
        }
        // Removed flows are read over this computer's connection only; a
        // test's stand-in for it doesn't answer them.
        if let Some(consumer) = consumer {
            self.read_removed(data, &shown, &consumer);
        }
    }

    /// The way the flow reads and switches go: this computer's connection,
    /// once there is one, or a test's stand-in for it.
    fn flow_link(&self) -> Option<link::Link> {
        let call = self.consumer.get().cloned().map(link::Link::Live);
        #[cfg(test)]
        let call = self
            .flow_reads
            .replay
            .clone()
            .map(link::Link::Replay)
            .or(call);
        call
    }

    /// Keeps what is held of each Alfonso's persona flow list to the
    /// binding and persona it is read for now, whether or not a pane wants
    /// it, so nothing read for one is shown or acted on for another. A list
    /// in demand is due again when that changes, or when its Alfonso's
    /// overview changed while the list waits for a flow to show there.
    fn follow_list_scopes(&mut self, data: &mut Data, shown: &Demand) {
        let agents: BTreeSet<String> = data
            .flows
            .persona_agents()
            .map(str::to_owned)
            .chain(shown.personas.iter().cloned())
            .collect();
        for agent in agents {
            let seen = list_scope(data, &agent);
            let mut changed = false;
            crate::shown::Shown::apply(&mut data.flows, |held| {
                changed = held.persona_scope(&agent, seen);
                changed
            });
            let followup = data
                .flows
                .persona_followup(&agent, shown.marked.contains(&agent));
            if (changed || followup) && shown.personas.contains(&agent) {
                self.flow_reads.personas_due.insert(agent);
            }
        }
    }

    /// Opens the watch on the overview read for `scope` unless it is open,
    /// and keeps it wanted for as long as this is called each poll.
    fn follow_overview(&mut self, data: &mut Data, scope: &Scope, call: &link::Link, shown: bool) {
        let driver = &mut self.flow_reads;
        // The watch's own state (when it was last wanted, its receiver and
        // lease) is bookkeeping in the flows' cell that no draw reads: flow
        // panes read the overview and details, never `watches`. So it is
        // borrowed quietly; the reads borrow the flows mutably only to
        // start a read.
        let watch = crate::shown::Shown::quiet(&mut data.flows)
            .watches
            .entry(scope.clone())
            .or_default();
        if let Some(mut incoming) = watch.receiver() {
            let (out, scope, call) = (self.out.clone(), scope.clone(), call.clone());
            let demand = driver.demand.clone();
            let runtime = self.runtime.handle().clone();
            self.runtime.spawn(async move {
                while let Some(event) = incoming.recv().await {
                    let (scope, call, demand, runtime) =
                        (scope.clone(), call.clone(), demand.clone(), runtime.clone());
                    let epoch = call.epoch();
                    if !out.change(move |data| {
                        follow_link(data, &call);
                        if matches!(
                            event,
                            SnapshotEvent::Notice(..) | SnapshotEvent::Versioned(..)
                        ) && data.sign_ins_transport_epoch.is_some_and(|now| now > epoch)
                        {
                            // An overview the watch gave over an earlier
                            // connection. The watch opens again over this
                            // one and starts with an overview of its own.
                            alfonso_core::log_line!(
                                "flows: dropped an overview from an earlier connection"
                            );
                            return;
                        }
                        if matches!(event, SnapshotEvent::Hint(..))
                            && !demand
                                .lock()
                                .expect("flow demand")
                                .overviews
                                .contains(&scope)
                        {
                            return;
                        }
                        let read = matches!(event, SnapshotEvent::Read(_));
                        if matches!(
                            event,
                            SnapshotEvent::Notice(..)
                                | SnapshotEvent::Versioned(..)
                                | SnapshotEvent::Hint(..)
                        ) {
                            restore::overview_changed(data, None);
                        }
                        let held = if data.flows.snapshot_changes(&scope, &event) {
                            &mut *data.flows
                        } else {
                            crate::shown::Shown::quiet(&mut data.flows)
                        };
                        let follow = held.apply_event(scope.clone(), event);
                        if scope.is_none() {
                            let good = held.lists.get(&scope).is_some_and(Result::is_ok);
                            if read || good {
                                data.first_reads
                                    .answered(super::first_reads::Place::Automations, good);
                            }
                        }
                        if let Some(digest) = follow {
                            let tx = data.flows.watches[&scope].sender();
                            runtime.spawn(async move {
                                let result = call.overview(&scope).await;
                                let _ = tx.send(SnapshotEvent::HintRead(
                                    Op::BasalFlowOverviewWatch,
                                    digest,
                                    result,
                                ));
                            });
                        }
                    }) {
                        break;
                    }
                }
            });
        }
        if !shown {
            return;
        }
        watch.want();
        if let Some(token) = watch.start() {
            driver.leases.insert(scope.clone(), token.clone());
            let refused = driver.refused.clone();
            self.runtime.spawn(
                call.clone()
                    .watch(scope.clone(), refused, token, watch.sender()),
            );
        }
    }
}

/// Tells the flows which connection their overviews are read over now. When
/// that changed, the reads on their way count for nothing, and no key can be
/// added by what an earlier connection said until an overview comes over
/// this one.
fn follow_link(data: &mut Data, call: &link::Link) {
    let from = call.read_from(data);
    crate::shown::Shown::apply(&mut data.flows, |held| held.read_from(from));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen_tests::window_draws::{in_window, two_windows};
    use crate::screen_tests::{settle, window_of};

    /// The oldest window usually sets when the watches are renewed next.
    /// Once it has closed, a window opened later renews them just as soon,
    /// though its own clock is far behind.
    #[test]
    fn a_window_opened_later_renews_the_watches_in_time() {
        let (mut rt, b) = two_windows();
        let mut live = Live::for_avatar_benchmark(Arc::new(|| {}));
        live.flow_reads.replay = Some(replay::Replay::new(|_, _| None));
        let place = || Demand {
            overviews: BTreeSet::from([None]),
            ..Demand::default()
        };
        // The time a test's window draws counts from its first frame.
        rt.with_window(&b, |window| window.frame(0.))
            .expect("the second window is open");
        rt.frame(30.);
        rt.update(|s, tx| {
            let now = crate::shared_clock::now(s, tx);
            live.read_flows(&mut s.data, place(), now, tx);
        });
        let first = live.flow_reads.renew_at.expect("the first renewal");
        rt.with_window(&b, |window| window.frame(REREAD.as_secs_f64() + 1.))
            .expect("the second window is open");
        in_window(&mut rt, &b, |s, tx| {
            let now = crate::shared_clock::now(s, tx);
            live.read_flows(&mut s.data, place(), now, tx);
        });
        let next = live.flow_reads.renew_at.expect("the next renewal");
        assert!(next > first, "it still waits for the first window's time");
    }

    #[test]
    fn flows_opening_reads_one_overview_when_the_watch_delivers() {
        let mut rt = window_of((1000., 700.));
        let bytes = include_bytes!("../../fixtures/flows-phone-v1/overview-watch.json");
        let fixture: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        // The templates are held: the place reads them too, and this test
        // is about the overview alone.
        let replay = replay::Replay::new(move |op, _| match op {
            Op::BasalFlowOverviewWatch => {
                Some(Ok(serde_json::to_vec(&fixture["snapshot"]).unwrap()))
            }
            Op::BasalFlowOverview => Some(Ok(serde_json::to_vec(
                &serde_json::json!({"result": fixture["read"]}),
            )
            .unwrap())),
            Op::BasalFlowTemplates => None,
            _ => panic!("unexpected overview operation {op:?}"),
        });
        let mut live = Live::for_avatar_benchmark(Arc::new(|| {}));
        live.flow_reads.replay = Some(replay.clone());
        rt.update(|s, tx| {
            s.model.source = Source::Live;
            s.show_view_keyed("Flows");
            let demand = Demand::visible(s, tx.window_key());
            let now = crate::shared_clock::now(s, tx);
            live.read_flows(&mut s.data, demand, now, tx);
        });
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while crate::screen_tests::top_of(&rt, "watch-synthetic-copy").is_none() {
            rt.update(|s, tx| {
                live.take(&mut s.data, &mut s.chat_files);
                let demand = Demand::visible(s, tx.window_key());
                let now = crate::shared_clock::now(s, tx);
                live.read_flows(&mut s.data, demand, now, tx);
            });
            rt.frame(0.);
            assert!(
                std::time::Instant::now() < until,
                "the opening watch must draw its template group"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let asked = replay.asked();
        assert!(
            asked.contains(&(Op::BasalFlowTemplates, serde_json::json!({}))),
            "the place reads the templates: {asked:?}"
        );
        let overviews: Vec<_> = asked
            .into_iter()
            .filter(|(op, _)| *op != Op::BasalFlowTemplates)
            .collect();
        assert_eq!(
            overviews,
            [(
                Op::BasalFlowOverviewWatch,
                serde_json::json!({"changes": true})
            )],
            "opening Flows must not send a duplicate flow.overview alongside its first watch snapshot"
        );
    }

    /// The Flows place's list beside a Flows pane in Mae's group.
    fn place_beside_group(s: &mut App) {
        use alfonso_core::views::{Extent::Fr, Node, row};

        s.model.source = Source::Live;
        s.set_shown_root(row(vec![
            (Node::pane(2, Component::Flows), Fr(1.)),
            (
                Node::Group {
                    id: 3,
                    agent: "Mae".into(),
                    root: Box::new(Node::pane(4, Component::Flows)),
                },
                Fr(1.),
            ),
        ]));
    }

    #[test]
    fn two_overviews_in_sight_get_a_watch_each_and_one_leaving_sight_closes_its_own() {
        use std::time::{Duration, Instant};

        let mut rt = window_of((1200., 700.));
        let bytes = include_bytes!("../../fixtures/flows-phone-v1/overview-watch.json");
        let fixture: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        // The templates are held: the lists read them too, and this test is
        // about the watches alone.
        let replay = replay::Replay::new(move |op, _| match op {
            Op::BasalFlowOverviewWatch => {
                Some(Ok(serde_json::to_vec(&fixture["snapshot"]).unwrap()))
            }
            Op::BasalFlowTemplates => None,
            _ => panic!("unexpected overview operation {op:?}"),
        });
        let watches = |replay: &replay::Replay| -> Vec<(Op, serde_json::Value)> {
            let mut asked = replay.asked();
            asked.retain(|(op, _)| *op != Op::BasalFlowTemplates);
            asked
        };
        let mut live = Live::for_avatar_benchmark(Arc::new(|| {}));
        live.flow_reads.replay = Some(replay.clone());
        rt.update(|s, tx| {
            place_beside_group(s);
            let demand = Demand::visible(s, tx.window_key());
            let now = crate::shared_clock::now(s, tx);
            live.read_flows(&mut s.data, demand, now, tx);
        });
        let until = Instant::now() + Duration::from_secs(10);
        while watches(&replay).len() < 2 {
            assert!(Instant::now() < until, "each overview opens its watch");
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut opened = watches(&replay);
        opened.sort_by_key(|(_, params)| params.to_string());
        assert_eq!(
            opened,
            [
                (
                    Op::BasalFlowOverviewWatch,
                    serde_json::json!({"agent_id": "Mae", "changes": true})
                ),
                (
                    Op::BasalFlowOverviewWatch,
                    serde_json::json!({"changes": true})
                ),
            ],
            "the place's list and Mae's each get a watch"
        );
        let mc: Scope = Some("Mae".into());
        let wanted =
            |live: &Live, scope: &Scope| live.flow_reads.leases[scope].load(Ordering::Relaxed);
        assert!(wanted(&live, &None) > 0 && wanted(&live, &mc) > 0);

        rt.update(|s, tx| {
            s.set_shown_root(alfonso_core::views::Node::pane(2, Component::Flows));
            let demand = Demand::visible(s, tx.window_key());
            assert_eq!(demand.overviews, BTreeSet::from([None]));
            let now = crate::shared_clock::now(s, tx);
            live.read_flows(&mut s.data, demand, now, tx);
        });
        assert_eq!(wanted(&live, &mc), 0, "Mae's watch is let go");
        assert!(wanted(&live, &None) > 0, "the place's watch stays wanted");
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(watches(&replay).len(), 2, "no watch opens again");
    }

    #[test]
    fn details_alone_needs_the_watch_and_uses_a_unary_read_only_when_it_is_down() {
        let mut rt = window_of((900., 700.));
        rt.update(|s, _| {
            s.model.source = Source::Live;
            crate::pane_alone(s, Component::FlowDetails);
        });
        settle(&mut rt, 2);
        let demand = Demand::visible(&rt.state, crate::state::FIRST);
        let mut held = Flows::default();
        assert_eq!(demand.overviews, BTreeSet::from([None]));
        assert_eq!(
            demand.begin_overview(&mut held),
            None,
            "the opening watch owns the first overview"
        );
        held.apply_event(
            None,
            SnapshotEvent::WatchDown(Op::BasalFlowOverviewWatch, None),
        );
        assert_eq!(demand.begin_overview(&mut held), Some(None));
        assert_eq!(
            demand.begin_overview(&mut held),
            None,
            "no duplicate while the read is under way"
        );
        held.apply_list(None, Err("Automations didn’t answer in time.".into()));
        assert_eq!(
            demand.begin_overview(&mut held),
            None,
            "no duplicate before the next due time"
        );
        rt.update(|s, _| s.show_view_keyed("Rooms"));
        settle(&mut rt, 2);
        let hidden = Demand::visible(&rt.state, crate::state::FIRST);
        assert_eq!(
            hidden.begin_overview(&mut held),
            None,
            "neither pane is in sight"
        );
    }
}
