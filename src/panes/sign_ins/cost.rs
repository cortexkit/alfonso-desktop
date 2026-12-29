//! Drives allowance reads for the shared, expanded listing, and the cost
//! dialog's openings and saves (`edit`, drawn by `dialog`). The coordinator
//! owns the accepted inventory, tickets, balance and openings. The route
//! runs the calls.

pub(crate) mod dialog;
pub(crate) mod edit;

use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_core::sign_ins::cost::{
    BalanceState, BalanceWork, CalendarRevision, ConnectionGeneration, Coordinator, Demand,
    DispatchEffects, DispatchTicket, InventoryAcceptance, InventoryDelivery, InventorySequence,
    Period, ReadTicket, Snapshot, words,
};
use alfonso_core::sign_ins::state::Effect;
use alfonso_core::sign_ins::state::State as Vault;
use alfonso_core::sign_ins::uses::Listing;
use alfonso_core::wire::connectors::cost::Metadata;
use alfonso_core::wire::{self, Op, allowance, spend_limits};
use rune::{El, col};
use tokio::sync::oneshot;

use super::{State, actions, route, search};
use crate::{shown::Shown, state::App};

pub(super) struct Owner {
    coordinator: Coordinator,
    generation: ConnectionGeneration,
    floor: InventorySequence,
    delivered: InventorySequence,
    demand: Option<ResolvedDemand>,
    calendar: CalendarRevision,
    period: Option<Period>,
    reset_guard: Option<i64>,
    reset_deadline: Option<u64>,
    retry_calendar_at: Option<u64>,
    deadline: Option<u64>,
    held: Option<Held>,
    origin: Option<Instant>,
    wake: Option<Wake>,
    /// The cost dialogs' openings, by the window each is drawn in.
    editing: Vec<edit::Editing>,
    /// Saves the vault hasn't answered, which outlast their dialogs.
    saving: Vec<edit::Saving>,
}

impl Default for Owner {
    fn default() -> Self {
        let generation = ConnectionGeneration(0);
        Self {
            coordinator: Coordinator::new(generation),
            generation,
            floor: InventorySequence(0),
            delivered: InventorySequence(0),
            demand: None,
            calendar: CalendarRevision(0),
            period: None,
            reset_guard: None,
            reset_deadline: None,
            retry_calendar_at: None,
            deadline: None,
            held: None,
            origin: None,
            wake: None,
            editing: Vec::new(),
            saving: Vec::new(),
        }
    }
}

struct Held {
    ticket: Arc<ReadTicket>,
    phase: Phase,
}

enum Phase {
    Ready,
    Status,
    Allowance(Period),
}

struct Wake {
    deadline: Instant,
    _cancel: oneshot::Sender<()>,
}

#[derive(Clone, Copy)]
struct Time {
    monotonic: u64,
    wall: i64,
}

struct ResolvedDemand {
    eligible: bool,
    inventory: InventorySequence,
    expanded: Option<String>,
    opened_in: Option<Listing>,
    search: String,
    names: u64,
    key: Option<String>,
}

impl ResolvedDemand {
    fn resolve(state: &State, eligible: bool, inventory: InventorySequence) -> Option<Self> {
        let expanded = state.vault.raw_opened_row();
        let names = state.vault.catalog_name_revision();
        if state.cost.demand.as_ref().is_some_and(|held| {
            held.eligible == eligible
                && held.inventory == inventory
                && held.expanded.as_deref() == expanded
                && held.opened_in == state.opened_in
                && held.search == state.search.text
                && held.names == names
        }) {
            return None;
        }
        let key = if eligible && inventory.0 != 0 {
            actions::opened(state)
                .filter(|listing| search::listings(state).contains(listing))
                .map(|listing| listing.id)
        } else {
            None
        };
        Some(Self {
            eligible,
            inventory,
            expanded: expanded.map(str::to_owned),
            opened_in: state.opened_in.clone(),
            search: state.search.text.clone(),
            names,
            key,
        })
    }
}

/// Spending Tracker's last answer about the limits, for the sentence that
/// says what a key's calls do to them while nobody has said how it is paid.
fn limits(s: &App) -> Option<&spend_limits::Status> {
    Some(&s.data.spending.read.as_ref()?.as_ref().ok()?.status)
}

/// Whether such a sentence is in sight or due: the open key's cost is unknown,
/// or a dialog asks how a key is paid. The limits are read while one is.
pub(crate) fn wants_limits(s: &App) -> bool {
    if edit::asks_in_sight(s) {
        return true;
    }
    let state = Shown::peek(&s.panes.sign_ins);
    let unknown = |id: &str| {
        let mut rows = state.vault.rows().into_iter().flatten();
        rows.any(|row| row.id == id && row.cost == Metadata::Unknown && words::metered_use(row))
    };
    !state.secrets.selected
        && !super::windows_showing(s).is_empty()
        && actions::opened(state).is_some_and(|open| unknown(&open.id))
}

/// The sentence `words` of [`words::unsaid`], drawn by `line`. Before Spending
/// Tracker has answered there is none, and at every width the line stands as
/// high as the longest of them, so that nothing under it moves when it comes.
pub(super) fn unsaid_line(
    words: Option<impl Into<String>>,
    key: impl Into<String>,
    line: impl Fn(String) -> El,
) -> El {
    let room = line(words::UNSAID_ROOM.into())
        .opacity(0.)
        .inert()
        .a11y_hidden();
    col()
        .w_full()
        .min_w(0.)
        .child(room)
        .children(words.map(|words| {
            line(words.into())
                .key(key.into())
                .pin(Some(0.), Some(0.), Some(0.), None)
        }))
}

impl Owner {
    pub(super) fn row(
        &self,
        s: &App,
        connector: &alfonso_core::wire::connectors::Connector,
    ) -> Option<alfonso_core::sign_ins::cost::words::Row> {
        let names = std::cell::OnceCell::new();
        self.coordinator.cost_row(connector, limits(s), |id| {
            let lookup = names.get_or_init(|| crate::panes::projects::allowance_names(s));
            lookup(id)
        })
    }

    pub(super) fn balance(&self) -> &BalanceState {
        self.coordinator.balance()
    }

    /// How many cost dialogs hold an opening, and how many saves wait for
    /// the vault's answer, for the window tests.
    #[cfg(test)]
    pub(in crate::panes::sign_ins) fn editors(&self) -> (usize, usize) {
        (self.editing.len(), self.saving.len())
    }

    /// A scene draws before any poll has run: the coordinator takes the
    /// scene's list now, as the first poll would, so the scene can open the
    /// cost dialog. It asks for no balance, as no scene reads one.
    pub(in crate::panes::sign_ins) fn accept_scene_list(&mut self, vault: &Vault) {
        let Some(snapshot) = self.snapshot(vault) else {
            return;
        };
        let delivery = InventoryDelivery {
            rows: snapshot.rows,
            sequence: snapshot.sequence,
            generation: snapshot.generation,
        };
        let demand = Demand {
            expanded_key: None,
            calendar_revision: self.calendar,
            now: 0,
        };
        if let InventoryAcceptance::Accepted(_) =
            self.coordinator.accept_inventory(delivery, demand)
        {
            self.delivered = snapshot.sequence;
        }
    }

    /// The connection changed: the coordinator retires its inventory, its
    /// openings and its unanswered saves, which it settles as unknown. The
    /// caller applies those settlements ([`edit::connection_changed`]).
    #[must_use]
    pub(super) fn change_connection(&mut self, vault: &Vault) -> Vec<DispatchEffects> {
        self.floor = InventorySequence(vault.highest_list_sequence());
        self.generation.0 += 1;
        let settled = self
            .coordinator
            .change_connection(self.generation, self.floor);
        self.clear_work();
        self.clear_calendar();
        settled
    }

    pub(super) fn shut(&mut self, vault: &Vault) {
        self.floor = InventorySequence(vault.highest_list_sequence());
        self.withdraw();
        self.clear_calendar();
    }

    // A surviving window can keep the listing even if it cannot request a
    // balance. Retire balance demand now without withdrawing inventory.
    pub(super) fn retire_demand(&mut self, vault: &Vault) -> bool {
        let changed = *self.balance() != BalanceState::Pending;
        if let Some(snapshot) = self.snapshot(vault) {
            let work = self.coordinator.poll(
                snapshot,
                Demand {
                    expanded_key: None,
                    calendar_revision: self.calendar,
                    // With no demanded key, no refresh deadline uses this time.
                    now: 0,
                },
                false,
            );
            self.work(work);
        }
        self.clear_work();
        self.clear_calendar();
        changed
    }

    pub(super) fn vault_read(&mut self, vault: &Vault, admitted: bool, accepted: Option<u64>) {
        if admitted && vault.unrecognised() {
            self.shut(vault);
        } else if accepted.is_some() && vault.latest_good_list().is_none() {
            // A failed read does not fence out a newer read already in flight.
            self.withdraw();
        }
    }

    fn withdraw(&mut self) {
        self.coordinator.withdraw_inventory();
        self.clear_work();
        self.period = None;
        if self.reset_guard.is_none() {
            self.reset_deadline = None;
        }
    }

    fn clear_work(&mut self) {
        self.demand = None;
        self.held = None;
        self.deadline = None;
        self.retry_calendar_at = None;
        self.wake = None;
    }

    fn clear_calendar(&mut self) {
        self.period = None;
        self.reset_guard = None;
        self.reset_deadline = None;
        self.retry_calendar_at = None;
    }

    fn snapshot<'a>(&self, vault: &'a Vault) -> Option<Snapshot<'a>> {
        if vault.unrecognised() {
            return None;
        }
        let (sequence, _, rows) = vault.latest_good_list()?;
        let sequence = InventorySequence(sequence);
        (sequence > self.floor).then_some(Snapshot {
            rows,
            sequence,
            generation: self.generation,
        })
    }

    fn work(&mut self, work: BalanceWork) {
        self.deadline = match work {
            BalanceWork::Read(ticket) => {
                self.held = Some(Held {
                    ticket: Arc::new(ticket),
                    phase: Phase::Ready,
                });
                self.retry_calendar_at = None;
                None
            }
            BalanceWork::Deadline(deadline) => Some(deadline),
            BalanceWork::None => None,
        };
        if self
            .held
            .as_ref()
            .is_some_and(|held| !self.coordinator.read_is_live(&held.ticket))
        {
            self.held = None;
        }
        if *self.balance() != BalanceState::Unavailable {
            self.retry_calendar_at = None;
        }
    }

    fn reset(&self) -> Option<i64> {
        self.period
            .as_ref()
            .map(Period::resets_at_ms)
            .or(self.reset_guard)
    }

    fn advance_calendar(&mut self, time: Time) {
        if self.reset().is_some_and(|reset| time.wall >= reset) {
            self.clear_calendar();
        } else if self
            .retry_calendar_at
            .is_some_and(|retry| time.monotonic >= retry)
        {
            self.retry_calendar_at = None;
        } else {
            return;
        }
        self.calendar.0 += 1;
    }

    fn next_wake(&mut self, time: Time) -> Option<Instant> {
        if self.coordinator.configured_allowance().is_none() {
            self.clear_calendar();
            return None;
        }
        if let Some(reset) = self.reset()
            && self
                .reset_deadline
                .is_none_or(|deadline| deadline <= time.monotonic)
        {
            // Translate once unless the wall clock moved back and the wake
            // for the original translation arrived before the wall reset.
            self.reset_deadline = time.monotonic.checked_add(reset.abs_diff(time.wall));
        }
        let deadline = self.deadline.into_iter().chain(self.reset_deadline).min()?;
        self.origin?.checked_add(Duration::from_millis(deadline))
    }
}

/// Milliseconds on the cost's own clock, which starts at its first sample.
fn monotonic(s: &mut App) -> u64 {
    let instant = crate::gate::now(s);
    let owner = &mut Shown::quiet(&mut s.panes.sign_ins).cost;
    let origin = *owner.origin.get_or_insert(instant);
    let elapsed = instant.saturating_duration_since(origin);
    u64::try_from((elapsed.as_nanos() + 500_000) / 1_000_000).unwrap_or(u64::MAX)
}

/// One clock sample for the whole poll, including every reply in its drain.
pub(super) struct Poll {
    time: Time,
    eligible_window: bool,
    changed: bool,
}

impl Poll {
    pub(super) fn begin(s: &mut App, eligible_window: bool) -> Self {
        let monotonic = monotonic(s);
        let wall = s.app_clock_ms();
        Self {
            time: Time { monotonic, wall },
            eligible_window,
            changed: false,
        }
    }

    /// The vault's answer to a cost dialog's save; `effects` takes the list
    /// read it calls for.
    pub(super) fn saved(
        &mut self,
        s: &mut App,
        epoch: u64,
        ticket: &Arc<DispatchTicket>,
        reply: route::Reply<'_>,
        effects: &mut Vec<Effect>,
    ) {
        self.changed |= edit::saved(s, self.time.monotonic, epoch, ticket, reply, effects);
    }

    pub(super) fn advance_calendar(&self, s: &mut App) {
        Shown::quiet(&mut s.panes.sign_ins)
            .cost
            .advance_calendar(self.time);
    }

    pub(super) fn reconcile(&mut self, s: &mut App) {
        let state = Shown::peek(&s.panes.sign_ins);
        let Some(snapshot) = state.cost.snapshot(&state.vault) else {
            return;
        };
        let run = route::cost_run(s);
        let eligible = self.eligible_window
            && state.route.epoch().is_some()
            && state.route.is_open()
            && state.preview.is_none()
            && !state.secrets.selected
            && !s.sample()
            && !run.uses_sample_data()
            && !run.draws_pictures()
            && !run.looks_only();
        let resolved = ResolvedDemand::resolve(state, eligible, snapshot.sequence);
        let State { cost, vault, .. } = Shown::quiet(&mut s.panes.sign_ins);
        if let Some(resolved) = resolved {
            cost.demand = Some(resolved);
        }
        let Some(snapshot) = cost.snapshot(vault) else {
            return;
        };
        let demand = Demand {
            expanded_key: cost
                .demand
                .as_ref()
                .and_then(|demand| demand.key.as_deref()),
            calendar_revision: cost.calendar,
            now: self.time.monotonic,
        };
        let was_pending = *cost.balance() == BalanceState::Pending;
        let work = if snapshot.sequence > cost.delivered {
            let delivery = InventoryDelivery {
                rows: snapshot.rows,
                sequence: snapshot.sequence,
                generation: snapshot.generation,
            };
            match cost.coordinator.accept_inventory(delivery, demand) {
                InventoryAcceptance::Accepted(work) => {
                    cost.delivered = snapshot.sequence;
                    work
                }
                InventoryAcceptance::Ignored => return,
            }
        } else {
            cost.coordinator.poll(snapshot, demand, false)
        };
        // Without a reply, the coordinator can only change a visible balance
        // by retiring it. Don't copy the amounts on idle polls.
        self.changed |= !was_pending && *cost.balance() == BalanceState::Pending;
        if cost.coordinator.configured_allowance().is_none()
            && let Some(demand) = &mut cost.demand
        {
            demand.key = None;
        }
        cost.work(work);
    }

    pub(super) fn reply(
        &mut self,
        s: &mut App,
        epoch: u64,
        ticket: &ReadTicket,
        status: bool,
        reply: route::Reply<'_>,
    ) {
        let state = Shown::quiet(&mut s.panes.sign_ins);
        if state.route.epoch() != Some(epoch) {
            return;
        }
        let cost = &mut state.cost;
        let Some(held) = cost
            .held
            .as_mut()
            .filter(|held| held.ticket.as_ref() == ticket && cost.coordinator.read_is_live(ticket))
        else {
            return;
        };
        match (&held.phase, status) {
            (Phase::Status, true) => {
                let period = reply
                    .ok()
                    .and_then(|bytes| spend_limits::status_reply(bytes).ok())
                    .and_then(|(status, _)| Period::from_status(&status, self.time.wall));
                if let Some(period) = period {
                    cost.period = Some(period);
                    cost.reset_guard = None;
                    cost.reset_deadline = None;
                    held.phase = Phase::Ready;
                } else {
                    cost.period = None;
                    let before = *cost.balance() == BalanceState::Unavailable;
                    let work = cost.coordinator.abandon_read(ticket, self.time.monotonic);
                    self.changed |= before != (*cost.balance() == BalanceState::Unavailable);
                    cost.work(work);
                }
            }
            (Phase::Allowance(period), false) => {
                let period = period.clone();
                let reply = reply
                    .map_err(|_| allowance::Failure::CallFailed)
                    .and_then(|bytes| allowance::left_reply(bytes, &[ticket.credential_key()]));
                let contradiction = reply
                    .as_ref()
                    .is_ok_and(|left| !period.matches(&left.month, &left.time_zone));
                let before = balance_for_comparison(cost.balance());
                let work = cost.coordinator.complete_read(
                    ticket,
                    self.time.monotonic,
                    reply,
                    period.month(),
                    period.time_zone(),
                );
                if contradiction {
                    cost.period = None;
                    cost.reset_guard = Some(period.resets_at_ms());
                    if let BalanceWork::Deadline(deadline) = &work {
                        cost.retry_calendar_at = Some(*deadline);
                    }
                }
                self.changed |= before != *cost.balance();
                cost.work(work);
            }
            _ => {}
        }
    }

    pub(super) fn finish(mut self, s: &mut App) -> bool {
        self.reconcile(s);
        launch(s);

        let cost = &mut Shown::quiet(&mut s.panes.sign_ins).cost;
        let deadline = cost.next_wake(self.time);
        if cost.wake.as_ref().map(|wake| wake.deadline) != deadline {
            cost.wake = None;
            if let Some(deadline) = deadline
                && let Some(cancel) = route::arm_cost_wake(s, deadline)
            {
                Shown::quiet(&mut s.panes.sign_ins).cost.wake = Some(Wake {
                    deadline,
                    _cancel: cancel,
                });
            }
        }
        Shown::apply(&mut s.panes.sign_ins, |_| self.changed);
        self.changed
    }
}

fn launch(s: &mut App) {
    let state = Shown::peek(&s.panes.sign_ins);
    let cost = &state.cost;
    if cost.snapshot(&state.vault).is_none() {
        return;
    }
    let Some(epoch) = state.route.epoch() else {
        return;
    };
    let Some(held) = cost.held.as_ref().filter(|held| {
        matches!(held.phase, Phase::Ready) && cost.coordinator.read_is_live(&held.ticket)
    }) else {
        return;
    };
    let ticket = Arc::clone(&held.ticket);
    let (request, phase) = if let Some(period) = &cost.period {
        (ticket.request(), Phase::Allowance(period.clone()))
    } else {
        (
            wire::request(Op::SpendLimitsStatus, &serde_json::json!({})),
            Phase::Status,
        )
    };
    let status = matches!(phase, Phase::Status);
    if route::launch_cost(s, epoch, request, move |reply| {
        if status {
            route::Arrival::CostStatus(epoch, ticket, reply)
        } else {
            route::Arrival::CostAllowance(epoch, ticket, reply)
        }
    }) && let Some(held) = &mut Shown::quiet(&mut s.panes.sign_ins).cost.held
    {
        held.phase = phase;
    }
}

fn balance_for_comparison(balance: &BalanceState) -> BalanceState {
    match balance {
        BalanceState::Active {
            used,
            left,
            computers_missing,
        } => BalanceState::Active {
            used: used.clone(),
            left: left.clone(),
            computers_missing: computers_missing.clone(),
        },
        BalanceState::Pending => BalanceState::Pending,
        BalanceState::UnitNotBilled => BalanceState::UnitNotBilled,
        BalanceState::Unavailable => BalanceState::Unavailable,
    }
}
