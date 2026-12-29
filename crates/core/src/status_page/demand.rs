//! Plans the reads added by the status page, not the app-wide health reads.

use std::time::{Duration, Instant};

use subc_control::SupervisorEntry;

use super::log_buffer::{LogPageRead, LogRequest};
use super::log_watch::{Action as WatchAction, DetailsDemand, DetailsVisit, LogWatches};
use crate::demand::Demand;
use crate::wire::health::Health;

const LIST_EVERY: Duration = Duration::from_secs(2);
const PROBE_EVERY: Duration = Duration::from_secs(5);
const PROVENANCE_EVERY: Duration = Duration::from_secs(60);
const TERMINALS_EVERY: Duration = Duration::from_secs(30);
const PROCESSES_EVERY: Duration = Duration::from_secs(2);
/// How often figures are read where the processor draws the windows. Each new
/// figure has the whole window drawn again there, which took more than half a
/// processor in a virtual machine at the usual pace.
const FIGURES_BY_PROCESSOR: Duration = Duration::from_secs(10);

/// A physical read's identity. Window ids and delivery tags are not sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadRequest {
    List,
    Describe,
    SpawnSnapshot,
    Provenance,
    HealthProbe(String),
    Terminals(String),
    Processes(String),
    Logs {
        request: LogRequest,
        before: Option<String>,
        limit: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadId(u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub id: ReadId,
    pub request: ReadRequest,
}

/// The caller supplies one entry per window with the page in sight, and none
/// for a hidden or closed window.
pub struct WindowDemand<W> {
    pub window: W,
    pub focus: Option<String>,
    pub details: Option<DetailsDemand<W>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadTarget<W> {
    /// One shared result for the visible page, not a copy per window.
    Page,
    /// Only the details for the probed module may use this result, never Health.
    Probe(W),
    Details(DetailsVisit<W>),
    Log(LogPageRead<W>),
}

pub struct Delivery<W, T> {
    pub request: ReadRequest,
    pub targets: Vec<ReadTarget<W>>,
    pub result: T,
}

pub struct Poll<W> {
    pub reads: Vec<Read>,
    pub watches: Vec<WatchAction<W>>,
}

struct Window<W> {
    demand: WindowDemand<W>,
    visibility: u64,
    focus: u64,
    probe_at: Option<Instant>,
    terminals_at: Option<Instant>,
    processes_at: Option<Instant>,
}

#[derive(Clone, PartialEq, Eq)]
struct Recipient<W> {
    target: ReadTarget<W>,
    visibility: u64,
    focus: Option<u64>,
}

impl<W> Recipient<W> {
    fn window(&self) -> Option<&W> {
        match &self.target {
            ReadTarget::Page => None,
            ReadTarget::Probe(window) => Some(window),
            ReadTarget::Details(visit) => Some(&visit.window),
            ReadTarget::Log(ticket) => Some(&ticket.session().window),
        }
    }
}

type Due<W> = Demand<ReadRequest, (ReadRequest, Recipient<W>)>;

fn want<W: Eq>(due: &mut Due<W>, request: ReadRequest, recipient: Recipient<W>, ready: bool) {
    if ready {
        due.want(request.clone(), false);
    }
    due.scope((request, recipient));
}

struct Flight<W> {
    read: Read,
    recipients: Vec<Recipient<W>>,
}

pub struct PageDemand<W> {
    windows: Vec<Window<W>>,
    page_visibility: u64,
    flights: Vec<Flight<W>>,
    list_at: Option<Instant>,
    provenance_at: Option<Instant>,
    snapshots_due: u64,
    serial: u64,
    watches: LogWatches<W>,
    log_pages: Vec<Recipient<W>>,
    by_processor: bool,
}

impl<W> Default for PageDemand<W> {
    fn default() -> Self {
        Self {
            windows: Vec::new(),
            page_visibility: 0,
            flights: Vec::new(),
            list_at: None,
            provenance_at: None,
            snapshots_due: 0,
            serial: 0,
            watches: LogWatches::default(),
            log_pages: Vec::new(),
            by_processor: false,
        }
    }
}

impl<W: Clone + Eq> PageDemand<W> {
    /// Whether the processor draws a window that shows the page. From then on
    /// its figures are read less often.
    pub fn drawn_by_processor(&mut self, by_processor: bool) {
        self.by_processor = by_processor;
    }

    /// When a figure read at `now`, usually `every` so often, is due again.
    fn figure_due(&self, now: Instant, every: Duration) -> Instant {
        let every = if self.by_processor {
            every.max(FIGURES_BY_PROCESSOR)
        } else {
            every
        };
        now + every
    }

    fn serial(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    /// Replace the union of visible windows. Run the returned watch actions,
    /// then poll for finite reads, also polling when a read completes.
    pub fn set_windows(
        &mut self,
        windows: impl IntoIterator<Item = WindowDemand<W>>,
        now: Instant,
    ) -> Vec<WatchAction<W>> {
        let mut previous = std::mem::take(&mut self.windows);
        let was_hidden = previous.is_empty();
        for mut demand in windows {
            if demand
                .details
                .as_ref()
                .is_some_and(|d| d.visit.window != demand.window)
            {
                demand.details = None;
            }
            let held = previous
                .iter()
                .position(|window| window.demand.window == demand.window)
                .map(|index| previous.swap_remove(index));
            let window = if let Some(mut held) = held {
                if held.demand.focus != demand.focus {
                    held.focus = self.serial();
                    held.probe_at = None;
                }
                if held.demand.details.as_ref().map(|d| &d.visit)
                    != demand.details.as_ref().map(|d| &d.visit)
                {
                    held.terminals_at = None;
                    held.processes_at = None;
                }
                held.demand = demand;
                held
            } else {
                let visibility = self.serial();
                Window {
                    demand,
                    visibility,
                    focus: visibility,
                    probe_at: None,
                    terminals_at: None,
                    processes_at: None,
                }
            };
            self.windows.push(window);
        }
        if self.windows.is_empty() || was_hidden {
            self.page_visibility = self.serial();
            self.list_at = None;
            self.provenance_at = None;
            self.snapshots_due = u64::from(!self.windows.is_empty());
        }
        self.log_pages.retain(|route| current(&self.windows, route));
        self.watches.set_demand(
            self.windows
                .iter()
                .filter_map(|window| window.demand.details.clone()),
            now,
        )
    }

    /// Feed the existing app-wide spawn watch's events here; no second watch
    /// is needed. Skip events while hidden because opening reads a snapshot.
    pub fn spawn_event(&mut self) {
        if !self.windows.is_empty() {
            self.snapshots_due += 1;
        }
    }

    /// Run the close actions before supplying windows on the new connection.
    /// The caller also gives reopened details and log sessions fresh tags.
    pub fn reconnect(&mut self) -> Vec<WatchAction<W>> {
        self.windows.clear();
        self.flights.clear();
        self.log_pages.clear();
        self.watches.reconnect()
    }

    /// For subscribe acknowledgements, line routing, and refusal notices.
    pub fn log_watches(&mut self) -> &mut LogWatches<W> {
        &mut self.watches
    }

    /// Queue a page ticket from a window's buffer. Batch all windows' tickets
    /// before polling so equal cursors and filters can share one physical read.
    pub fn queue_log_page(&mut self, ticket: LogPageRead<W>) {
        let Some(window) = self
            .windows
            .iter()
            .find(|w| w.demand.window == ticket.session().window)
        else {
            return;
        };
        let route = Recipient {
            target: ReadTarget::Log(ticket),
            visibility: window.visibility,
            focus: None,
        };
        if current(&self.windows, &route)
            && !self.log_pages.contains(&route)
            && !self
                .flights
                .iter()
                .any(|flight| flight.recipients.contains(&route))
        {
            self.log_pages.push(route);
        }
    }

    /// Gather the reads due now. Equal requests are issued once, with a
    /// separate recipient for each window that can use the reply.
    pub fn poll(&mut self, now: Instant) -> Poll<W> {
        let watches = self.watches.poll(now);
        let due = self.due(now);
        let mut reads = Vec::new();
        for wanted in due.requests() {
            let request = &wanted.key;
            if self
                .flights
                .iter()
                .any(|flight| flight.read.request == *request)
            {
                continue;
            }
            let recipients: Vec<_> = due
                .scopes()
                .iter()
                .filter(|(key, _)| key == request)
                .map(|(_, recipient)| recipient.clone())
                .collect();
            self.started(request, &recipients, now);
            let read = Read {
                id: ReadId(self.serial()),
                request: request.clone(),
            };
            self.flights.push(Flight {
                read: read.clone(),
                recipients,
            });
            reads.push(read);
        }
        Poll { reads, watches }
    }

    /// The next time the source needs to poll again. An in-flight read wakes
    /// the source on completion, so it needs no timer of its own.
    pub fn next_deadline(&self, now: Instant) -> Option<Instant> {
        let mut next = self.watches.next_retry();
        self.candidates(|request, _, at| {
            if !self
                .flights
                .iter()
                .any(|flight| flight.read.request == request)
            {
                let at = at.unwrap_or(now).max(now);
                next = Some(next.map_or(at, |next| next.min(at)));
            }
        });
        next
    }

    fn due(&self, now: Instant) -> Due<W> {
        let mut due = Due::default();
        self.candidates(|request, route, at| {
            want(&mut due, request, route, at.is_none_or(|at| now >= at));
        });
        due
    }

    fn candidates(&self, mut add: impl FnMut(ReadRequest, Recipient<W>, Option<Instant>)) {
        if self.windows.is_empty() {
            return;
        }
        let page = || Recipient {
            target: ReadTarget::Page,
            visibility: self.page_visibility,
            focus: None,
        };
        add(ReadRequest::List, page(), self.list_at);
        if self.snapshots_due > 0 {
            add(ReadRequest::SpawnSnapshot, page(), None);
        }
        add(ReadRequest::Provenance, page(), self.provenance_at);
        for window in &self.windows {
            let demand = &window.demand;
            let recipient = |target, focus| Recipient {
                target,
                visibility: window.visibility,
                focus,
            };
            if let Some(module) = &demand.focus
                && !self.probing(&demand.window)
            {
                add(
                    ReadRequest::HealthProbe(module.clone()),
                    recipient(ReadTarget::Probe(demand.window.clone()), Some(window.focus)),
                    window.probe_at,
                );
            }
            if let Some(details) = &demand.details {
                let visit = &details.visit;
                add(
                    ReadRequest::Terminals(visit.module_id.clone()),
                    recipient(ReadTarget::Details(visit.clone()), None),
                    window.terminals_at,
                );
                if self.watches.processes_allowed(visit) {
                    add(
                        ReadRequest::Processes(visit.module_id.clone()),
                        recipient(ReadTarget::Details(visit.clone()), None),
                        window.processes_at,
                    );
                }
            }
        }
        for route in &self.log_pages {
            let ReadTarget::Log(ticket) = &route.target else {
                continue;
            };
            if self.watches.logs_allowed(ticket.session()) {
                add(
                    ReadRequest::Logs {
                        request: ticket.session().request.clone(),
                        before: ticket.before().map(str::to_owned),
                        limit: ticket.limit(),
                    },
                    route.clone(),
                    None,
                );
            }
        }
    }

    fn probing(&self, window: &W) -> bool {
        self.flights.iter().any(|flight| {
            matches!(flight.read.request, ReadRequest::HealthProbe(_))
                && flight
                    .recipients
                    .iter()
                    .any(|route| route.window() == Some(window))
        })
    }

    fn started(&mut self, request: &ReadRequest, recipients: &[Recipient<W>], now: Instant) {
        let probe_at = self.figure_due(now, PROBE_EVERY);
        let processes_at = self.figure_due(now, PROCESSES_EVERY);
        match request {
            ReadRequest::List => self.list_at = Some(self.figure_due(now, LIST_EVERY)),
            ReadRequest::Describe => unreachable!("the page gets daemon facts from the list"),
            ReadRequest::SpawnSnapshot => self.snapshots_due -= 1,
            ReadRequest::Provenance => self.provenance_at = Some(now + PROVENANCE_EVERY),
            ReadRequest::HealthProbe(_) | ReadRequest::Terminals(_) | ReadRequest::Processes(_) => {
                for window in &mut self.windows {
                    if !recipients
                        .iter()
                        .any(|route| route.window() == Some(&window.demand.window))
                    {
                        continue;
                    }
                    match request {
                        ReadRequest::HealthProbe(_) => window.probe_at = Some(probe_at),
                        ReadRequest::Terminals(_) => {
                            window.terminals_at = Some(now + TERMINALS_EVERY)
                        }
                        ReadRequest::Processes(_) => window.processes_at = Some(processes_at),
                        _ => unreachable!(),
                    }
                }
            }
            ReadRequest::Logs { .. } => self.log_pages.retain(|route| !recipients.contains(route)),
        }
    }

    /// Complete a read whether it succeeded or failed. Apply the result only
    /// to the returned targets, before submitting another window update.
    pub fn finish<T>(&mut self, id: ReadId, result: T) -> Option<Delivery<W, T>> {
        let index = self
            .flights
            .iter()
            .position(|flight| flight.read.id == id)?;
        let flight = self.flights.swap_remove(index);
        let targets: Vec<_> = flight
            .recipients
            .into_iter()
            .filter(|route| match route.target {
                ReadTarget::Page => {
                    !self.windows.is_empty() && self.page_visibility == route.visibility
                }
                _ => current(&self.windows, route),
            })
            .map(|route| route.target)
            .collect();
        (!targets.is_empty()).then_some(Delivery {
            request: flight.read.request,
            targets,
            result,
        })
    }
}

fn current<W: Eq>(windows: &[Window<W>], route: &Recipient<W>) -> bool {
    let Some(window) = windows.iter().find(|w| w.visibility == route.visibility) else {
        return false;
    };
    match &route.target {
        ReadTarget::Page => false,
        ReadTarget::Probe(_) => route.focus == Some(window.focus),
        ReadTarget::Details(visit) => window
            .demand
            .details
            .as_ref()
            .is_some_and(|d| d.visit == *visit),
        ReadTarget::Log(ticket) => {
            window.demand.details.as_ref().and_then(|d| d.log.as_ref()) == Some(ticket.session())
        }
    }
}

/// What the page holds from `supervisor.list`; the roster lives only in Health.
pub struct PageList<T> {
    pub fields: Option<T>,
    pub failed: Option<String>,
}

impl<T> Default for PageList<T> {
    fn default() -> Self {
        Self {
            fields: None,
            failed: None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ListChange {
    pub page: bool,
    pub roster: bool,
}

impl<T: PartialEq> PageList<T> {
    /// Apply a current list reply after the caller has split off the roster.
    /// A page read failure does not replace the status bar's last good roster.
    pub fn apply(
        &mut self,
        health: &mut Health,
        read: Result<(Vec<SupervisorEntry>, T), String>,
    ) -> ListChange {
        match read {
            Ok((roster, fields)) => {
                let mut page = self.failed.take().is_some();
                if self.fields.as_ref() != Some(&fields) {
                    self.fields = Some(fields);
                    page = true;
                }
                // Health and the page's module rows share these roster facts.
                let changed = health.roster_would_change(&roster);
                ListChange {
                    page,
                    roster: changed && health.apply_roster(Ok(roster)),
                }
            }
            Err(reason) => {
                let page = self.failed.as_ref() != Some(&reason);
                if page {
                    self.failed = Some(reason);
                }
                ListChange {
                    page,
                    roster: false,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use subc_control::{SupervisorHealthEntry, SupervisorHealthStatus};

    use super::*;
    use crate::status_page::log_buffer::{LogBuffer, LogLine, LogPage, LogSource};
    use crate::wire::Link;
    use ReadRequest::*;

    fn window(id: u8, focus: Option<&str>, details: Option<(&str, u64)>) -> WindowDemand<u8> {
        WindowDemand {
            window: id,
            focus: focus.map(str::to_owned),
            details: details.map(|(module, generation)| DetailsDemand {
                visit: DetailsVisit {
                    window: id,
                    module_id: module.into(),
                    generation,
                },
                log: None,
            }),
        }
    }

    fn report(module: &str, status: &str) -> SupervisorHealthEntry {
        serde_json::from_value(json!({
            "module_id": module,
            "status": status,
            "consecutive_failures": 0,
        }))
        .unwrap()
    }

    fn roster(state: &str) -> Vec<SupervisorEntry> {
        vec![SupervisorEntry::new(
            "motor",
            state,
            true,
            true,
            SupervisorHealthStatus::Unknown,
        )]
    }

    fn attention(health: &Health) -> Option<String> {
        health
            .status(&Link::Connected {
                modules: 1,
                ready: 1,
            })
            .attention
    }

    fn take(reads: &mut Vec<Read>, request: &ReadRequest) -> ReadId {
        let matches: Vec<_> = reads
            .iter()
            .enumerate()
            .filter(|(_, read)| read.request == *request)
            .collect();
        assert_eq!(matches.len(), 1, "expected one {request:?} in {reads:?}");
        reads.remove(matches[0].0).id
    }

    fn tick(page: &mut PageDemand<u8>, at: Instant, expected: &[ReadRequest]) {
        let mut reads = page.poll(at).reads;
        for request in expected {
            let id = take(&mut reads, request);
            assert!(page.finish(id, ()).is_some());
        }
        assert!(reads.is_empty(), "unexpected reads: {reads:?}");
    }

    #[test]
    fn hiding_stops_page_demand_but_not_status_bar_health() {
        let mut page = PageDemand::default();
        let mut health = Health::default();
        let now = Instant::now();
        // The app-wide sources can still supply health and roster while hidden.
        health.apply_roster(Ok(roster("running")));
        health.apply_entries(Ok(vec![report("motor", "ok")]));
        assert_eq!(attention(&health), None);
        page.spawn_event();
        tick(&mut page, now, &[]);
        assert!(page.poll(now).watches.is_empty());

        page.set_windows([window(1, Some("motor"), Some(("motor", 1)))], now);
        let reads = page.poll(now).reads;
        assert!(!reads.is_empty());
        page.set_windows([], now);
        page.spawn_event();
        for read in reads {
            assert!(page.finish(read.id, ()).is_none());
        }
        assert!(health.apply_entries(Ok(vec![report("motor", "degraded")])));
        assert_eq!(attention(&health).as_deref(), Some("1 needs attention"));
        tick(&mut page, now + Duration::from_secs(60), &[]);
        assert!(page.poll(now + Duration::from_secs(60)).watches.is_empty());
    }

    #[test]
    fn page_reads_follow_their_cadences_and_each_visible_spawn_event() {
        let now = Instant::now();
        let at = |s| now + Duration::from_secs(s);
        let mut page = PageDemand::default();
        page.spawn_event();
        page.set_windows([window(1, None, None), window(2, None, None)], now);
        tick(&mut page, at(0), &[List, SpawnSnapshot, Provenance]);
        tick(&mut page, at(1), &[]);
        page.spawn_event();
        let first = take(&mut page.poll(at(1)).reads, &SpawnSnapshot);
        page.spawn_event();
        page.spawn_event();
        tick(&mut page, at(1), &[]);
        assert_eq!(page.finish(first, ()).unwrap().targets, [ReadTarget::Page]);
        tick(&mut page, at(1), &[SpawnSnapshot]);
        tick(&mut page, at(1), &[SpawnSnapshot]);
        tick(&mut page, at(1), &[]);
        tick(&mut page, at(2), &[List]);
        tick(&mut page, at(58), &[List]);
        tick(&mut page, at(59), &[]);
        tick(&mut page, at(60), &[List, Provenance]);
    }

    #[test]
    fn daemon_facts_come_from_list_without_a_describe_read() {
        let now = Instant::now();
        let mut page = PageDemand::default();
        page.set_windows([window(1, None, None)], now);
        tick(&mut page, now, &[List, SpawnSnapshot, Provenance]);
        tick(&mut page, now + LIST_EVERY, &[List]);
    }

    #[test]
    fn figures_are_read_less_often_where_the_processor_draws() {
        let now = Instant::now();
        let at = |seconds| now + Duration::from_secs(seconds);
        let mut page = PageDemand::default();
        page.drawn_by_processor(true);
        page.set_windows([window(1, Some("motor"), None)], now);
        // The first figures come as the page opens, as everywhere.
        let probe = HealthProbe("motor".into());
        tick(
            &mut page,
            now,
            &[List, SpawnSnapshot, Provenance, probe.clone()],
        );
        tick(&mut page, at(9), &[]);
        assert_eq!(page.next_deadline(at(9)), Some(at(10)));
        tick(&mut page, at(10), &[List, probe]);
        // The window moved to a computer screen that a graphics card draws.
        page.drawn_by_processor(false);
        page.set_windows([window(1, None, None)], at(20));
        tick(&mut page, at(20), &[List]);
        tick(&mut page, at(22), &[List]);
    }

    #[test]
    fn deadline_ignores_hidden_demand_and_in_flight_reads() {
        let now = Instant::now();
        let mut page = PageDemand::default();
        assert_eq!(page.next_deadline(now), None);
        page.set_windows([window(1, Some("motor"), None)], now);
        assert_eq!(page.next_deadline(now), Some(now));
        let mut reads = page.poll(now).reads;
        assert_eq!(page.next_deadline(now), None);
        page.finish(take(&mut reads, &List), ()).unwrap();
        assert_eq!(page.next_deadline(now), Some(now + LIST_EVERY));
        page.set_windows([], now);
        assert_eq!(page.next_deadline(now), None);
    }

    #[test]
    fn the_shared_snapshot_survives_the_first_window_leaving() {
        let now = Instant::now();
        let mut page = PageDemand::default();
        page.set_windows([window(1, None, None)], now);
        let snapshot = take(&mut page.poll(now).reads, &SpawnSnapshot);
        page.set_windows([window(2, None, None)], now);
        assert_eq!(
            page.finish(snapshot, ()).unwrap().targets,
            [ReadTarget::Page]
        );
    }

    #[test]
    fn probes_wait_for_a_windows_old_read_but_follow_focus_as_soon_as_it_finishes() {
        let now = Instant::now();
        let mut page = PageDemand::default();
        let motor = HealthProbe("motor".into());
        let broca = HealthProbe("broca".into());
        let focused = |module| [window(1, Some(module), None)];
        page.set_windows(focused("motor"), now);
        let old = take(&mut page.poll(now).reads, &motor);
        page.set_windows(focused("broca"), now);
        assert!(page.poll(now).reads.is_empty());
        assert!(page.finish(old, ()).is_none());
        let new = take(&mut page.poll(now).reads, &broca);
        assert_eq!(
            page.finish(new, ()).unwrap().targets,
            [ReadTarget::Probe(1)]
        );
        assert!(
            page.poll(now + Duration::from_millis(4_999))
                .reads
                .iter()
                .all(|r| r.request != broca)
        );
        let new = take(&mut page.poll(now + Duration::from_secs(5)).reads, &broca);
        assert_eq!(
            page.finish(new, ()).unwrap().targets,
            [ReadTarget::Probe(1)]
        );
    }

    #[test]
    fn a_probe_only_reaches_unmoved_focus_and_does_not_supply_bar_health() {
        let now = Instant::now();
        let mut page = PageDemand::default();
        let mut health = Health::default();
        health.apply_entries(Ok(vec![report("motor", "ok")]));
        let shown = |first| [window(1, Some(first), None), window(2, Some("motor"), None)];
        page.set_windows(shown("motor"), now);
        let id = take(&mut page.poll(now).reads, &HealthProbe("motor".into()));
        page.set_windows(shown("broca"), now);
        page.set_windows(shown("motor"), now);
        let delivery = page.finish(id, report("motor", "degraded")).unwrap();
        assert_eq!(delivery.request, HealthProbe("motor".into()));
        assert_eq!(delivery.targets, [ReadTarget::Probe(2)]);
        assert_eq!(delivery.result.status, SupervisorHealthStatus::Degraded);
        assert_eq!(attention(&health), None);
        assert_eq!(
            health.held_entries().unwrap()[0].status,
            SupervisorHealthStatus::Ok
        );
    }

    #[test]
    fn details_merge_by_module_and_drop_changed_visits() {
        let now = Instant::now();
        let visit = |id, module, generation| window(id, None, Some((module, generation)));
        let target = |id, module: &str, generation| {
            ReadTarget::Details(DetailsVisit {
                window: id,
                module_id: module.into(),
                generation,
            })
        };
        let mut page = PageDemand::default();
        page.set_windows(
            [
                visit(1, "motor", 1),
                visit(2, "motor", 5),
                visit(3, "broca", 3),
            ],
            now,
        );
        let mut reads = page.poll(now).reads;
        let motor = take(&mut reads, &Processes("motor".into()));
        let terminals = take(&mut reads, &Terminals("motor".into()));
        let broca = take(&mut reads, &Processes("broca".into()));
        assert_eq!(
            page.finish(terminals, ()).unwrap().targets,
            [target(1, "motor", 1), target(2, "motor", 5)]
        );
        page.set_windows(
            [
                visit(1, "motor", 2),
                visit(2, "motor", 5),
                visit(3, "broca", 3),
            ],
            now,
        );
        assert_eq!(
            page.finish(motor, ()).unwrap().targets,
            [target(2, "motor", 5)]
        );
        assert_eq!(
            page.finish(broca, ()).unwrap().targets,
            [target(3, "broca", 3)]
        );
        assert!(page.finish(motor, ()).is_none());
    }

    #[test]
    fn details_cadences_are_separate_and_an_unoffered_process_read_stops() {
        let now = Instant::now();
        let at = |s| now + Duration::from_secs(s);
        let mut page = PageDemand::default();
        let open = || window(1, None, Some(("motor", 7)));
        page.set_windows([open()], now);
        let processes = Processes("motor".into());
        let terminals = Terminals("motor".into());
        tick(
            &mut page,
            at(0),
            &[
                List,
                SpawnSnapshot,
                Provenance,
                terminals.clone(),
                processes.clone(),
            ],
        );
        tick(&mut page, at(1), &[]);
        tick(&mut page, at(2), &[List, processes]);
        let visit = open().details.unwrap().visit;
        page.log_watches()
            .processes_refused(&visit, "unknown_method");
        page.set_windows([open()], at(29));
        tick(&mut page, at(29), &[List]);
        tick(&mut page, at(30), &[terminals]);
    }

    #[test]
    fn log_pages_share_one_watch_and_read_but_keep_their_own_session() {
        let now = Instant::now();
        let mut page = PageDemand::default();
        let mut first = LogBuffer::new(1);
        let mut second = LogBuffer::new(2);
        let request = LogRequest {
            module_id: "motor".into(),
            levels: None,
            text: None,
        };
        first.set_request(Some(request.clone()), now);
        second.set_request(Some(request.clone()), now);
        let with_log = |id, buffer: &LogBuffer<u8>| {
            let mut shown = window(id, None, Some(("motor", 1)));
            shown.details.as_mut().unwrap().log = buffer.session().cloned();
            shown
        };
        let actions = page.set_windows([with_log(1, &first), with_log(2, &second)], now);
        let [
            WatchAction::Subscribe {
                attempt,
                request: subscribed,
            },
        ] = actions.as_slice()
        else {
            panic!("expected one log watch, got {actions:?}");
        };
        assert_eq!(subscribed, &request);
        tick(
            &mut page,
            now,
            &[
                List,
                SpawnSnapshot,
                Provenance,
                Terminals("motor".into()),
                Processes("motor".into()),
            ],
        );

        let actions = page.log_watches().subscribed(*attempt);
        assert_eq!(actions.len(), 2);
        for action in actions {
            let WatchAction::ReadNewest { session, .. } = action else {
                panic!("{action:?}")
            };
            let buffer = if session.window == 1 {
                &mut first
            } else {
                &mut second
            };
            page.queue_log_page(buffer.request_newest(&session).unwrap());
        }
        let mut reads = page.poll(now).reads;
        let id = take(
            &mut reads,
            &Logs {
                request: request.clone(),
                before: None,
                limit: 200,
            },
        );
        assert!(reads.is_empty());

        first.set_request(
            Some(LogRequest {
                levels: Some(vec!["error".into()]),
                ..request
            }),
            now,
        );
        let actions = page.set_windows([with_log(1, &first), with_log(2, &second)], now);
        assert!(matches!(
            actions.as_slice(),
            [WatchAction::Subscribe { .. }]
        ));
        assert_eq!(
            page.log_watches().line_targets(*attempt),
            [second.session().unwrap().clone()]
        );
        let delivery = page
            .finish(
                id,
                LogPage {
                    lines: vec![LogLine {
                        at_ms: None,
                        level: None,
                        source: LogSource::Log,
                        text: "ready".into(),
                        cut: false,
                    }],
                    before: None,
                },
            )
            .unwrap();
        let [ReadTarget::Log(ticket)] = delivery.targets.as_slice() else {
            panic!("{:?}", delivery.targets)
        };
        assert_eq!(ticket.session().window, 2);
        assert!(second.apply_page(ticket, delivery.result));
        assert_eq!(second.lines().unwrap()[0].text, "ready");
        assert!(first.lines().is_none());
        let actions = page.set_windows([], now);
        assert_eq!(actions.len(), 2);
        assert!(
            actions
                .iter()
                .all(|action| matches!(action, WatchAction::Close(_)))
        );
    }

    #[test]
    fn list_applies_changed_roster_to_health_and_holds_only_other_fields() {
        let mut health = Health::default();
        health.apply_entries(Ok(vec![report("motor", "ok")]));
        health.apply_roster(Ok(roster("running")));
        let mut list = PageList::default();
        assert_eq!(
            list.apply(&mut health, Ok((roster("running"), 4))),
            ListChange {
                page: true,
                roster: false
            }
        );
        assert_eq!(attention(&health), None);
        assert_eq!(
            list.apply(&mut health, Ok((roster("failed"), 4))),
            ListChange {
                page: false,
                roster: true
            }
        );
        assert_eq!(attention(&health).as_deref(), Some("1 needs attention"));
        assert_eq!(
            list.apply(&mut health, Ok((roster("failed"), 4))),
            ListChange {
                page: false,
                roster: false
            }
        );
        assert_eq!(
            list.apply(&mut health, Err("offline".into())),
            ListChange {
                page: true,
                roster: false
            }
        );
        assert_eq!(
            list.apply(&mut health, Err("offline".into())),
            ListChange {
                page: false,
                roster: false
            }
        );
        assert_eq!(list.fields, Some(4));
        assert_eq!(list.failed.as_deref(), Some("offline"));
        assert_eq!(attention(&health).as_deref(), Some("1 needs attention"));
    }
}
