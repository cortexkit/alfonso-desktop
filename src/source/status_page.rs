//! Runs the status page's demand planner on the app's existing daemon consumer.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use alfonso_core::panes::revisit::Revisit;
use alfonso_core::status_page::supervisor_reads::{self as wire, LastGood};
use alfonso_core::status_page::{
    demand::{PageDemand, PageList, Read, ReadId, ReadRequest, ReadTarget, WindowDemand},
    figures::{CpuNow, Figure, ProcessKey},
    header,
    log_buffer::{LogBuffer, LogLine, LogRequest, LogSession},
    log_watch::{Action, DetailsDemand, DetailsVisit, SectionNotice, WatchAttempt, WatchEnd},
};
use serde_json::json;
use subc_client_rs::{CallError, SubcConsumer};
use tokio::task::JoinHandle;

use super::{Data, Live, Out};
use crate::shown::{Shown, ShownBy};
use crate::state::WindowId;

#[derive(Clone, Default)]
pub(crate) struct Sight {
    pub(crate) focus: Option<String>,
    pub(crate) details: Option<DetailsSight>,
}

#[derive(Clone)]
pub(crate) struct DetailsSight {
    pub(crate) log: LogRequest,
    /// Changes when the person opens details, even for the same module.
    pub(crate) opening: u64,
    /// A scroll gesture is consumed by the poll that takes it.
    pub(crate) scroll: Option<LogScroll>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LogScroll {
    Older,
    Newest,
}

pub(crate) struct WindowReads<W> {
    visit: Option<DetailsVisit<W>>,
    /// The module a reading put here by [`Driver::hold_details`] is about.
    held: Option<String>,
    opening: Option<u64>,
    focus: Option<String>,
    probe: LastGood<wire::HealthProbe>,
    last_probe: Revisit<String, wire::HealthProbe>,
    last_details: Revisit<String, DetailsSamples>,
    pub(crate) terminals: LastGood<wire::Terminals>,
    pub(crate) processes: LastGood<wire::Processes>,
    pub(crate) process_cpu: Shown<CpuRows<ProcessKey>>,
    pub(crate) processes_notice: Option<SectionNotice>,
    pub(crate) log: LogBuffer<W>,
    pub(crate) log_failed: Option<String>,
    pub(crate) log_watch_failed: Option<String>,
    pub(crate) log_notice: Option<SectionNotice>,
}

type DetailsSamples = (Option<wire::Terminals>, Option<wire::Processes>);

impl<W: Clone + Eq> WindowReads<W> {
    pub(crate) fn probe_for(&self, module: &str) -> Option<&LastGood<wire::HealthProbe>> {
        (self.focus.as_deref() == Some(module)).then_some(&self.probe)
    }

    /// The module these details reads are about. The window may have opened
    /// another module's details since, until its next poll starts them over.
    pub(crate) fn module(&self) -> Option<&str> {
        self.visit
            .as_ref()
            .map(|visit| visit.module_id.as_str())
            .or(self.held.as_deref())
    }

    fn new(window: W) -> Self {
        Self {
            visit: None,
            held: None,
            opening: None,
            focus: None,
            probe: LastGood::default(),
            last_probe: Revisit::default(),
            last_details: Revisit::default(),
            terminals: LastGood::default(),
            processes: LastGood::default(),
            process_cpu: Shown::default(),
            processes_notice: None,
            log: LogBuffer::new(window),
            log_failed: None,
            log_watch_failed: None,
            log_notice: None,
        }
    }

    fn clear_details(&mut self, now: Instant) {
        self.visit = None;
        self.held = None;
        self.opening = None;
        self.terminals = LastGood::default();
        self.processes = LastGood::default();
        self.process_cpu = Shown::default();
        self.processes_notice = None;
        self.log.set_request(None, now);
        self.log_failed = None;
        self.log_watch_failed = None;
        self.log_notice = None;
    }

    fn revisit_details(&mut self, module: Option<&str>, now: Instant) {
        let previous = self.module().map(str::to_owned);
        let samples = (self.terminals.value.take(), self.processes.value.take());
        let good = samples.0.is_some() || samples.1.is_some();
        self.clear_details(now);
        let samples = if module.is_none() || module == previous.as_deref() {
            // A hidden window keeps one displayed sample, but its log, CPU
            // baselines and outstanding reads belong only to the old visit.
            if module.is_none() && good {
                self.held = previous;
                self.last_details = Revisit::default();
            }
            samples
        } else {
            let returning = module.and_then(|id| self.last_details.take(id));
            if let Some(previous) = previous
                && good
            {
                self.last_details.save(previous, samples);
            }
            returning.unwrap_or_default()
        };
        (self.terminals.value, self.processes.value) = samples;
    }
}

/// A separate cell holds the displayed rates; new cumulative samples can move
/// the baselines without invalidating a reader of an unchanged percentage.
pub(crate) struct CpuRows<K>(HashMap<K, (Counter, CpuNow)>);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Counter {
    Tree,
    Root,
    Process,
}

impl<K> Default for CpuRows<K> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<K: Eq + Hash> CpuRows<K> {
    pub(crate) fn figure<Q: Eq + Hash + ?Sized>(&self, key: &Q) -> Option<&Figure>
    where
        K: Borrow<Q>,
    {
        self.0.get(key).map(|(_, cpu)| cpu.shown())
    }

    fn start_over(&mut self) {
        for (_, cpu) in self.0.values_mut() {
            cpu.start_over();
        }
    }

    fn observe(
        &mut self,
        received: Instant,
        samples: impl IntoIterator<Item = (K, Counter, Option<u64>, bool)>,
    ) -> bool {
        let mut previous = std::mem::take(&mut self.0);
        let mut changed = false;
        for (key, counter, ms, lower) in samples {
            let mut cpu = match previous.remove(&key) {
                Some((old, cpu)) if old == counter => cpu,
                Some((_, cpu)) => {
                    changed |= cpu.shown() != &Figure::default();
                    CpuNow::default()
                }
                None => CpuNow::default(),
            };
            changed |= cpu.observe(received, ms, lower);
            self.0.insert(key, (counter, cpu));
        }
        changed
            || previous
                .values()
                .any(|(_, cpu)| cpu.shown() != &Figure::default())
    }
}

type Windows<W> = ShownBy<W, HashMap<W, WindowReads<W>>>;
type Sessions<W> = Arc<Mutex<Vec<LogSession<W>>>>;

pub(crate) struct Driver<W = WindowId> {
    planner: PageDemand<W>,
    windows: Windows<W>,
    visit_serial: u64,
    pub(crate) list: Shown<PageList<wire::ListFields>>,
    pub(crate) module_cpu: Shown<CpuRows<String>>,
    pub(crate) daemon_cpu: Shown<CpuNow>,
    /// CPU now for every module and Subconscious together, the header's
    /// total ([`header::cpu_counter`]).
    pub(crate) total_cpu: Shown<CpuNow>,
    /// The counters the total's last sum held: a rate between two sums of
    /// different counters means nothing, so a change starts it over.
    total_members: Vec<Option<String>>,
    pub(crate) spawns: Shown<LastGood<wire::SpawnSnapshot>>,
    pub(crate) provenance: Shown<LastGood<wire::Provenance>>,
    sessions: Sessions<W>,
    inbox: Vec<Message<W>>,
    epoch: Option<u64>,
    watches: HashMap<WatchAttempt, Option<Task>>,
    reads: Vec<(ReadId, Task)>,
    wake: Option<(Instant, Task)>,
}

impl<W: Eq + Hash> Default for Driver<W> {
    fn default() -> Self {
        Self {
            planner: PageDemand::default(),
            windows: ShownBy::default(),
            visit_serial: 0,
            list: Shown::default(),
            module_cpu: Shown::default(),
            daemon_cpu: Shown::default(),
            total_cpu: Shown::default(),
            total_members: Vec::new(),
            spawns: Shown::default(),
            provenance: Shown::default(),
            sessions: Sessions::default(),
            inbox: Vec::new(),
            epoch: None,
            watches: HashMap::new(),
            reads: Vec::new(),
            wake: None,
        }
    }
}

struct Task(JoinHandle<()>);

impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl<W: Clone + Eq + Hash> Driver<W> {
    pub(super) fn spawn_event(&mut self) {
        self.planner.spawn_event();
    }

    pub(crate) fn drawn_by_processor(&mut self, by_processor: bool) {
        self.planner.drawn_by_processor(by_processor);
    }

    pub(crate) fn window(&self, id: &W) -> Option<&WindowReads<W>> {
        ShownBy::of(&self.windows, id).get(id)
    }

    /// A details reading for `module` in window `id`, to fill in place of
    /// the daemon's replies. It exists for scenes and tests, which have no
    /// daemon; the live poll never calls it. A window's reads are started
    /// over when it opens details, so a reading held here lasts until the
    /// poll sees the window open a module's details with a daemon to read.
    pub(crate) fn hold_details(&mut self, id: W, module: &str) -> &mut WindowReads<W> {
        // Marks every reader of the windows' reads as changed: the caller
        // writes the reading through the reference this returns.
        let window = self
            .windows
            .entry(id.clone())
            .or_insert_with(|| WindowReads::new(id));
        window.held = Some(module.to_owned());
        window
    }

    #[cfg(test)]
    pub(crate) fn hold_sight_for_test(&mut self, id: W, sight: Option<Sight>) {
        self.set_windows(vec![(id, sight)], Instant::now());
    }

    /// The link is gone, or another took its place: every read and watch over
    /// the old one ends, and what the page shows stands until the new one
    /// answers.
    fn reconnect(&mut self, epoch: Option<u64>) {
        self.epoch = epoch;
        self.planner.reconnect();
        self.watches.clear();
        self.reads.clear();
        self.wake = None;
        Shown::quiet(&mut self.module_cpu).start_over();
        Shown::quiet(&mut self.daemon_cpu).start_over();
        Shown::quiet(&mut self.total_cpu).start_over();
        for window in ShownBy::quiet(&mut self.windows).values_mut() {
            window.last_probe = Revisit::default();
            window.last_details = Revisit::default();
            Shown::quiet(&mut window.process_cpu).start_over();
            window.log.restart();
            if let Some(visit) = &mut window.visit {
                self.visit_serial += 1;
                visit.generation = self.visit_serial;
            }
        }
    }

    /// Forgets the windows that closed, given those that are `open`.
    fn drop_closed(&mut self, open: impl Fn(&W) -> bool) {
        let closed: Vec<_> = ShownBy::peek(&self.windows)
            .keys()
            .filter(|id| !open(id))
            .cloned()
            .collect();
        for id in closed {
            ShownBy::quiet(&mut self.windows).remove(&id);
            ShownBy::forget(&mut self.windows, &id);
        }
    }

    fn set_windows(&mut self, windows: Vec<(W, Option<Sight>)>, now: Instant) -> Vec<Action<W>> {
        self.drop_closed(|id| windows.iter().any(|(open, _)| open == id));

        let mut demand = Vec::new();
        let mut older = Vec::new();
        for (id, sight) in windows {
            if sight.is_none() && !ShownBy::peek(&self.windows).contains_key(&id) {
                continue;
            }
            let serial = &mut self.visit_serial;
            ShownBy::apply_key(&mut self.windows, &id, |windows| {
                let window = windows
                    .entry(id.clone())
                    .or_insert_with(|| WindowReads::new(id.clone()));
                let focus = sight.as_ref().and_then(|sight| sight.focus.clone());
                let mut changed = window.focus != focus;
                if changed {
                    let returning = focus.as_deref().and_then(|id| window.last_probe.take(id));
                    if let (Some(left), Some(probe)) =
                        (window.focus.take(), window.probe.value.take())
                    {
                        window.last_probe.save(left, probe);
                    }
                    window.focus.clone_from(&focus);
                    window.probe = LastGood {
                        value: returning,
                        failed: None,
                    };
                }
                let details = sight.as_ref().and_then(|sight| sight.details.as_ref());
                let opening = details.map(|details| details.opening);
                let module = details.map(|details| details.log.module_id.as_str());
                if window.opening != opening
                    || window.visit.as_ref().map(|visit| visit.module_id.as_str()) != module
                {
                    window.revisit_details(module, now);
                    window.opening = opening;
                    window.visit = module.map(|module_id| {
                        *serial += 1;
                        DetailsVisit {
                            window: id.clone(),
                            module_id: module_id.into(),
                            generation: *serial,
                        }
                    });
                    changed = true;
                }
                if let Some(details) = details {
                    let filter_changed = window.log.set_request(Some(details.log.clone()), now);
                    let back_to_live = matches!(details.scroll, Some(LogScroll::Newest))
                        && window.log.reach_bottom();
                    if filter_changed || back_to_live {
                        window.log_failed = None;
                        window.log_watch_failed = None;
                        changed = true;
                    }
                    window.log.poll_text_filter(now);
                    if matches!(details.scroll, Some(LogScroll::Older)) {
                        older.push(id.clone());
                    }
                }
                if sight.is_some() {
                    demand.push(WindowDemand {
                        window: id.clone(),
                        focus,
                        details: window.visit.clone().map(|visit| DetailsDemand {
                            visit,
                            log: window.log.session().cloned(),
                        }),
                    });
                }
                changed
            });
        }

        let sessions: Vec<_> = demand
            .iter()
            .filter_map(|window| window.details.as_ref()?.log.clone())
            .collect();
        let actions = self.planner.set_windows(demand, now);
        *self.sessions.lock().unwrap() = sessions;
        for id in older {
            let window = ShownBy::quiet(&mut self.windows).get_mut(&id).unwrap();
            if window
                .log
                .session()
                .is_some_and(|session| self.planner.log_watches().logs_allowed(session))
                && let Some(ticket) = window.log.request_older()
            {
                self.planner.queue_log_page(ticket);
            }
        }
        self.notices();
        actions
    }

    fn notices(&mut self) {
        let watches = self.planner.log_watches();
        ShownBy::apply(&mut self.windows, |windows| {
            let mut changed = Vec::new();
            for (id, window) in windows {
                let Some(visit) = &window.visit else { continue };
                let processes = watches.processes_notice(visit);
                let logs = watches.logs_notice(visit);
                if processes != window.processes_notice || logs != window.log_notice {
                    window.processes_notice = processes;
                    window.log_notice = logs;
                    changed.push(id.clone());
                }
            }
            crate::shown::Change::Keys(changed)
        });
    }

    fn edit_window(&mut self, id: &W, edit: impl FnOnce(&mut WindowReads<W>) -> bool) {
        ShownBy::apply_key(&mut self.windows, id, |windows| {
            windows.get_mut(id).is_some_and(edit)
        });
    }

    fn deadline(&self, now: Instant) -> Option<Instant> {
        self.planner
            .next_deadline(now)
            .into_iter()
            .chain(
                ShownBy::peek(&self.windows)
                    .values()
                    .filter_map(|window| window.log.text_deadline()),
            )
            .min()
    }

    /// Resolve logical actions now; only the subscribe needs a wire task.
    fn watch_actions(&mut self, actions: Vec<Action<W>>) -> Vec<(WatchAttempt, LogRequest)> {
        let mut start = Vec::new();
        for action in actions {
            match action {
                Action::Subscribe { attempt, request } => {
                    self.watches.insert(attempt, None);
                    start.push((attempt, request));
                }
                Action::Close(attempt) => {
                    self.watches.remove(&attempt);
                }
                Action::ReadNewest { attempt, session } => {
                    if self.watches.contains_key(&attempt)
                        && let Some(window) =
                            ShownBy::quiet(&mut self.windows).get_mut(&session.window)
                        && let Some(ticket) = window.log.request_newest(&session)
                    {
                        self.planner.queue_log_page(ticket);
                    }
                }
            }
        }
        // One reply can make several windows stop asking for a log. The
        // planner can offer a retry and withdraw it in the same batch.
        start.retain(|(attempt, _)| self.watches.contains_key(attempt));
        start
    }

    fn watch_event(&mut self, event: WatchEvent<W>, now: Instant) -> Vec<Action<W>> {
        let WatchEvent { attempt, update } = event;
        if !self.watches.contains_key(&attempt) {
            return Vec::new();
        }
        match update {
            WatchUpdate::Subscribed => self.planner.log_watches().subscribed(attempt),
            WatchUpdate::Line(targets, line) => {
                let current = self.planner.log_watches().line_targets(attempt);
                for session in targets.iter().filter(|target| current.contains(target)) {
                    self.edit_window(&session.window, |window| {
                        let recovered = window.log_watch_failed.take().is_some();
                        window.log.apply_live(session, line.clone()) || recovered
                    });
                }
                Vec::new()
            }
            WatchUpdate::Ended(targets, end) => {
                self.watches.remove(&attempt);
                let why = match &end {
                    Ok(()) => WatchEnd::Clean,
                    Err(Failure {
                        code: Some(code), ..
                    }) => WatchEnd::Refused(code),
                    Err(_) => WatchEnd::Failed,
                };
                self.planner.log_watches().ended(attempt, why, now);
                self.notices();
                if let Err(failure) = end {
                    for session in targets {
                        self.edit_window(&session.window, |window| {
                            window.log.session() == Some(&session)
                                && window.log_notice.is_none()
                                && replace_error(
                                    &mut window.log_watch_failed,
                                    Some(failure.line.clone()),
                                )
                        });
                    }
                }
                Vec::new()
            }
        }
    }

    fn finish(
        &mut self,
        health: &mut Shown<alfonso_core::wire::health::Health>,
        read: Read,
        response: Response,
        received: Instant,
        now: Instant,
    ) -> Vec<Action<W>> {
        self.reads.retain(|(id, _)| *id != read.id);
        let Some(delivery) = self.planner.finish(read.id, response) else {
            return Vec::new();
        };
        let mut actions = Vec::new();
        for target in delivery.targets {
            match (target, &delivery.result) {
                (ReadTarget::Page, response) => self.apply_page(health, response, received),
                (ReadTarget::Probe(window), Response::Probe(result)) => {
                    self.edit_window(&window, |held| held.probe.apply(human(result)));
                }
                (ReadTarget::Details(visit), Response::Terminals(result)) => {
                    self.edit_window(&visit.window, |held| held.terminals.apply(human(result)));
                }
                (ReadTarget::Details(visit), Response::Processes(result)) => {
                    self.edit_window(&visit.window, |held| {
                        if let Ok(processes) = result {
                            Shown::apply(&mut held.process_cpu, |cpu| {
                                cpu.observe(
                                    received,
                                    processes.processes.iter().filter_map(|row| {
                                        let key = ProcessKey {
                                            pid: row.pid,
                                            start_time_ms: row.start_time_ms?.try_into().ok()?,
                                        };
                                        Some((key, Counter::Process, row.cpu_ms, false))
                                    }),
                                )
                            });
                        }
                        held.processes.apply(human(result))
                    });
                    if let Some(code) = refusal(result) {
                        self.planner.log_watches().processes_refused(&visit, code);
                    }
                }
                (ReadTarget::Log(ticket), Response::Logs(result)) => {
                    let mut failed_current_page = false;
                    self.edit_window(&ticket.session().window, |held| match result {
                        Ok(reply) if held.log_notice.is_none() => {
                            if !held.log.apply_page(&ticket, reply.page.clone()) {
                                return false;
                            }
                            held.log_failed = None;
                            true
                        }
                        Ok(_) => {
                            held.log.page_failed(&ticket);
                            false
                        }
                        Err(why) => {
                            failed_current_page = held.log.page_failed(&ticket);
                            failed_current_page
                                && held.log_notice.is_none()
                                && replace_error(&mut held.log_failed, Some(why.line.clone()))
                        }
                    });
                    if failed_current_page && let Some(code) = refusal(result) {
                        actions.extend(self.planner.log_watches().logs_refused(&ticket, code, now));
                    }
                }
                _ => unreachable!("reply kind must match its read target"),
            }
        }
        self.notices();
        actions
    }

    /// Applies a reply to one of the page's own reads: the list, the spawn
    /// snapshot or the builds.
    fn apply_page(
        &mut self,
        health: &mut Shown<alfonso_core::wire::health::Health>,
        response: &Response,
        received: Instant,
    ) {
        match response {
            Response::List(result) => {
                if let Ok((roster, fields)) = result {
                    self.observe_list_cpu(roster, fields, received);
                }
                let result = result.clone().map_err(|why| why.line);
                Shown::apply(&mut self.list, |list| {
                    let mut page_changed = false;
                    Shown::apply(health, |held| {
                        let change = list.apply(held, result);
                        page_changed = change.page;
                        change.roster
                    });
                    page_changed
                });
            }
            Response::SpawnSnapshot(result) => {
                Shown::apply(&mut self.spawns, |held| held.apply(human(result)));
            }
            Response::Provenance(result) => {
                Shown::apply(&mut self.provenance, |held| held.apply(human(result)));
            }
            _ => {
                unreachable!("the page's own reads are the list, the spawn snapshot and the builds")
            }
        }
    }

    /// Applies `body` as Subconscious's reply to the page's own read
    /// `request` (the list, the spawn snapshot or the builds), received at
    /// `received`, exactly as a reply from the daemon is applied. It exists
    /// for scenes and tests, which have no daemon; the live poll never calls
    /// it. Two list replies a second apart give CPU now its first figures.
    pub(crate) fn hold_page_reply(
        &mut self,
        health: &mut Shown<alfonso_core::wire::health::Health>,
        request: &ReadRequest,
        body: &[u8],
        received: Instant,
    ) {
        let response = decode_read(request, Ok(body.to_vec()));
        self.apply_page(health, &response, received);
    }

    fn observe_list_cpu(
        &mut self,
        roster: &[subc_client_rs::SupervisorEntry],
        fields: &wire::ListFields,
        received: Instant,
    ) {
        let counter = header::cpu_counter(roster, fields);
        let other_counters = counter.members != self.total_members;
        self.total_members = counter.members;
        Shown::apply(&mut self.total_cpu, |cpu| {
            let restarted = other_counters && cpu.observe(received, None, false);
            cpu.observe(received, counter.cpu_ms, counter.at_least) || restarted
        });
        Shown::apply(&mut self.module_cpu, |cpu| {
            cpu.observe(
                received,
                fields.modules.iter().map(|module| {
                    let (counter, ms, lower) = match &module.tree {
                        Some(tree) => (
                            Counter::Tree,
                            tree.cpu_ms,
                            tree.bound
                                .as_ref()
                                .is_some_and(|bound| json!(bound) == "lower"),
                        ),
                        None => (
                            Counter::Root,
                            module
                                .resources
                                .as_ref()
                                .and_then(wire::RootResources::cpu_ms),
                            false,
                        ),
                    };
                    (module.module_id.clone(), counter, ms, lower)
                }),
            )
        });
        let daemon = fields
            .daemon
            .as_ref()
            .and_then(|row| row.resources.as_ref());
        Shown::apply(&mut self.daemon_cpu, |cpu| {
            cpu.observe(
                received,
                daemon.and_then(wire::RootResources::cpu_ms),
                false,
            )
        });
    }
}

fn replace_error(held: &mut Option<String>, next: Option<String>) -> bool {
    if *held == next {
        return false;
    }
    *held = next;
    true
}

#[derive(Clone, Debug)]
struct Failure {
    code: Option<String>,
    line: String,
}

impl From<String> for Failure {
    fn from(line: String) -> Self {
        Self { code: None, line }
    }
}

impl From<CallError> for Failure {
    fn from(error: CallError) -> Self {
        Self {
            code: error.code().map(str::to_owned),
            line: error.to_string(),
        }
    }
}

type Answer<T> = Result<T, Failure>;

fn human<T: Clone>(result: &Answer<T>) -> Result<T, String> {
    result.clone().map_err(|why| why.line)
}

fn refusal<T>(result: &Answer<T>) -> Option<&str> {
    result.as_ref().err()?.code.as_deref()
}

enum Response {
    List(Answer<(Vec<subc_client_rs::SupervisorEntry>, wire::ListFields)>),
    SpawnSnapshot(Answer<wire::SpawnSnapshot>),
    Provenance(Answer<wire::Provenance>),
    Probe(Answer<wire::HealthProbe>),
    Terminals(Answer<wire::Terminals>),
    Processes(Answer<wire::Processes>),
    Logs(Answer<wire::Logs>),
}

enum Message<W> {
    Read(Read, Box<Response>, Instant),
    Watch(WatchEvent<W>),
}

struct WatchEvent<W> {
    attempt: WatchAttempt,
    update: WatchUpdate<W>,
}

enum WatchUpdate<W> {
    Subscribed,
    Line(Vec<LogSession<W>>, LogLine),
    Ended(Vec<LogSession<W>>, Answer<()>),
}

fn decode_read(request: &ReadRequest, bytes: Answer<Vec<u8>>) -> Response {
    fn decode<T>(
        bytes: Answer<Vec<u8>>,
        parse: impl FnOnce(&[u8]) -> Result<T, String>,
    ) -> Answer<T> {
        parse(&bytes?).map_err(Failure::from)
    }
    fn same_module<T>(reply: T, module: &str, get: impl FnOnce(&T) -> &str) -> Result<T, String> {
        if get(&reply) == module {
            Ok(reply)
        } else {
            Err("The daemon replied for a different module.".into())
        }
    }
    match request {
        ReadRequest::List => Response::List(decode(bytes, wire::decode_list)),
        ReadRequest::SpawnSnapshot => {
            Response::SpawnSnapshot(decode(bytes, wire::decode_spawn_snapshot))
        }
        ReadRequest::Provenance => Response::Provenance(decode(bytes, wire::decode_provenance)),
        ReadRequest::HealthProbe(module) => Response::Probe(decode(bytes, |bytes| {
            same_module(wire::decode_health_probe(bytes)?, module, |r| &r.module_id)
        })),
        ReadRequest::Terminals(module) => Response::Terminals(decode(bytes, |bytes| {
            same_module(wire::decode_terminals(bytes)?, module, |r| &r.module_id)
        })),
        ReadRequest::Processes(module) => Response::Processes(decode(bytes, |bytes| {
            same_module(wire::decode_processes(bytes)?, module, |r| &r.module_id)
        })),
        ReadRequest::Logs { request, .. } => Response::Logs(decode(bytes, |bytes| {
            same_module(wire::decode_logs(bytes)?, &request.module_id, |r| {
                &r.module_id
            })
        })),
        ReadRequest::Describe => unreachable!("the page gets daemon facts from the list"),
    }
}

pub(crate) fn poll(
    live: Option<&Live>,
    data: &mut Data,
    windows: Vec<(WindowId, Option<Sight>)>,
) -> bool {
    let before = crate::shown::write_stamp();
    let now = Instant::now();
    let driver = &mut data.status_page;
    let transport = live
        .and_then(|live| Some((live, live.document_consumer()?)))
        .filter(|_| data.sign_ins_transport_epoch != Some(0));
    // The consumer may already be available before its first connection
    // notice. Keep that live interval distinct from having no consumer.
    let epoch = transport
        .as_ref()
        .map(|_| data.sign_ins_transport_epoch.unwrap_or(0));
    if driver.epoch != epoch {
        driver.reconnect(epoch);
    }
    let Some((live, consumer)) = transport else {
        driver.drop_closed(|id| windows.iter().any(|(open, _)| open == id));
        driver.inbox.clear();
        return crate::shown::write_stamp() != before;
    };

    // Replace demand before applying any queued answers. A close or a filter
    // change in this frame must take effect even if a stale reply woke it.
    let actions = driver.set_windows(windows, now);
    driver.run_watches(live, &consumer, actions);
    for message in std::mem::take(&mut driver.inbox) {
        let actions = match message {
            Message::Read(read, response, received) => {
                driver.finish(&mut data.health, read, *response, received, now)
            }
            Message::Watch(event) => driver.watch_event(event, now),
        };
        driver.run_watches(live, &consumer, actions);
    }
    // The page's own list reads bring the roster too.
    Shown::apply(&mut data.health, |held| held.settle(crate::state::now_ms()));
    let plan = driver.planner.poll(now);
    driver.run_watches(live, &consumer, plan.watches);
    for read in plan.reads {
        let id = read.id;
        let (consumer, out) = (consumer.clone(), live.out.clone());
        let task = live.runtime.spawn(async move {
            let response = read_control(&consumer, &read.request).await;
            let received = Instant::now();
            out.change(move |data| {
                data.status_page
                    .inbox
                    .push(Message::Read(read, Box::new(response), received))
            });
        });
        driver.reads.push((id, Task(task)));
    }
    driver.arm_wake(live, now);
    crate::shown::write_stamp() != before
}

impl Driver {
    fn run_watches(
        &mut self,
        live: &Live,
        consumer: &Arc<SubcConsumer>,
        actions: Vec<Action<WindowId>>,
    ) {
        for (attempt, request) in self.watch_actions(actions) {
            let consumer = consumer.clone();
            let feed = LogFeed {
                attempt,
                request,
                sessions: self.sessions.clone(),
                out: live.out.clone(),
            };
            let task = live.runtime.spawn(async move {
                let result = subscribe_logs(&consumer, &feed.request, &feed).await;
                feed.send(WatchUpdate::Ended(feed.targets(), result));
            });
            self.watches.insert(attempt, Some(Task(task)));
        }
    }

    fn arm_wake(&mut self, live: &Live, now: Instant) {
        let next = self.deadline(now);
        if self.wake.as_ref().map(|(at, _)| *at) == next {
            return;
        }
        self.wake = next.map(|at| {
            let wake = live.poll_waker();
            let task = live.runtime.spawn(async move {
                tokio::time::sleep_until(at.into()).await;
                wake();
            });
            (at, Task(task))
        });
    }
}

struct LogFeed {
    attempt: WatchAttempt,
    request: LogRequest,
    sessions: Sessions<WindowId>,
    out: Out,
}

impl LogFeed {
    fn send(&self, update: WatchUpdate<WindowId>) -> bool {
        let attempt = self.attempt;
        self.out.change(move |data| {
            data.status_page
                .inbox
                .push(Message::Watch(WatchEvent { attempt, update }))
        })
    }

    fn targets(&self) -> Vec<LogSession<WindowId>> {
        self.sessions
            .lock()
            .unwrap()
            .iter()
            .filter(|session| session.request == self.request)
            .cloned()
            .collect()
    }

    fn subscribed(&self) -> bool {
        self.send(WatchUpdate::Subscribed)
    }

    fn event(&self, bytes: &[u8]) -> bool {
        // Take session tags before queuing the event, not when a window
        // draws. A window can reopen on a watch another window still holds.
        let targets = self.targets();
        match wire::decode_log_event(bytes) {
            Ok(Some(event)) if event.module_id == self.request.module_id => match event.update {
                wire::LogUpdate::Line(line) => self.send(WatchUpdate::Line(targets, line)),
                // Every window gets a separate, cursor-bearing newest read
                // after attaching to the watch; the watch's snapshot is not it.
                wire::LogUpdate::Snapshot(_) => true,
            },
            Ok(_) => true,
            Err(error) => {
                alfonso_core::log_line!("status page log event: {error}");
                true
            }
        }
    }
}

async fn read_control(consumer: &SubcConsumer, request: &ReadRequest) -> Response {
    async fn body(consumer: &SubcConsumer, request: &ReadRequest) -> Answer<Vec<u8>> {
        // The public client hands back typed fields rather than the reply
        // envelope. Feed those fields to the same core decoders as recordings.
        let value = match request {
            ReadRequest::List => {
                let reply = consumer.supervisor_list().await?;
                json!({ "modules": reply.modules, "daemon": reply.daemon })
            }
            ReadRequest::SpawnSnapshot => {
                return serde_json::to_vec(&consumer.spawn_snapshot().await?)
                    .map_err(|why| why.to_string().into());
            }
            ReadRequest::Provenance => {
                let reply = consumer.supervisor_provenance(None).await?;
                json!({ "daemon": reply.daemon, "modules": reply.modules })
            }
            ReadRequest::HealthProbe(module) => {
                let reply = consumer.supervisor_health_probe(module).await?;
                json!({ "module_id": reply.module_id, "status": reply.status, "detail": reply.detail,
                    "summary": reply.summary, "metrics": reply.metrics })
            }
            ReadRequest::Terminals(module) => {
                let reply = consumer.supervisor_terminals(module).await?;
                let mut value = serde_json::to_value(reply).map_err(|why| why.to_string())?;
                value["module_id"] = json!(module);
                value
            }
            ReadRequest::Processes(module) => return read_processes(consumer, module).await,
            ReadRequest::Logs {
                request,
                before,
                limit,
            } => return read_logs(consumer, request, before.as_deref(), *limit).await,
            ReadRequest::Describe => unreachable!("the page gets daemon facts from the list"),
        };
        serde_json::to_vec(&value).map_err(|why| why.to_string().into())
    }

    decode_read(request, body(consumer, request).await)
}

async fn read_processes(consumer: &SubcConsumer, module: &str) -> Answer<Vec<u8>> {
    let reply = consumer.supervisor_processes(module).await?;
    let value = json!({ "module_id": reply.module_id, "measured_at_ms": reply.measured_at_ms,
        "state": reply.state, "memory_kind": reply.memory_kind, "processes": reply.processes,
        "truncated": reply.truncated });
    serde_json::to_vec(&value).map_err(|why| why.to_string().into())
}

async fn read_logs(
    consumer: &SubcConsumer,
    request: &LogRequest,
    before: Option<&str>,
    limit: u32,
) -> Answer<Vec<u8>> {
    let (module, options) = wire::log_options(request.clone(), Some(limit))?;
    let reply = consumer
        .supervisor_logs(module, options, before.map(str::to_owned))
        .await?;
    // The page's lines and cursor sit beside the module id on the wire.
    let mut value = serde_json::to_value(reply.page).map_err(|why| why.to_string())?;
    value["module_id"] = json!(reply.module_id);
    serde_json::to_vec(&value).map_err(|why| why.to_string().into())
}

/// A typed watch acknowledges through `feed.subscribed()`, then forwards
/// events through `feed.event()`. Return the stream's terminal result, not
/// just success when its events stop, so refusals reach the planner.
async fn subscribe_logs(
    consumer: &SubcConsumer,
    request: &LogRequest,
    feed: &LogFeed,
) -> Answer<()> {
    // Windows read their newest lines separately, with a cursor, so the
    // watch's opening snapshot is never drawn: ask for the smallest one.
    let (module, options) = wire::log_options(request.clone(), Some(1))?;
    let mut watch = consumer.supervisor_logs_subscribe(module, options).await?;
    if !feed.subscribed() {
        return Ok(());
    }
    // A clean end or the module's removal ends with `None`; a refusal or a
    // lost connection is the error `next` returns.
    while let Some(push) = watch.next().await? {
        let bytes = serde_json::to_vec(&push).map_err(|why| why.to_string())?;
        if !feed.event(&bytes) {
            return Ok(());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use alfonso_core::wire::health::Health;
    use serde_json::Value;

    fn sample(tag: &str) -> Value {
        include_str!("../../fixtures/supervisor-reads-v1/samples.jsonl")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .find(|row| row["tag"] == tag)
            .unwrap_or_else(|| panic!("no supervisor sample named {tag}"))["body"]
            .clone()
    }

    fn sight(module: &str, opening: u64) -> Sight {
        Sight {
            focus: Some(module.into()),
            details: Some(DetailsSight {
                opening,
                log: LogRequest {
                    module_id: module.into(),
                    levels: None,
                    text: None,
                },
                scroll: None,
            }),
        }
    }

    struct Recording {
        driver: Driver<u8>,
        health: Shown<Health>,
        now: Instant,
    }

    impl Recording {
        fn new() -> Self {
            Self {
                driver: Driver::default(),
                health: Shown::default(),
                now: Instant::now(),
            }
        }

        fn show(
            &mut self,
            windows: impl IntoIterator<Item = (u8, Option<Sight>)>,
        ) -> Vec<(WatchAttempt, LogRequest)> {
            let actions = self
                .driver
                .set_windows(windows.into_iter().collect(), self.now);
            self.driver.watch_actions(actions)
        }

        fn update(&mut self, attempt: WatchAttempt, update: WatchUpdate<u8>) {
            let actions = self
                .driver
                .watch_event(WatchEvent { attempt, update }, self.now);
            assert!(self.driver.watch_actions(actions).is_empty());
        }

        fn reads(&mut self) -> Vec<Read> {
            let due = self.driver.planner.poll(self.now);
            assert!(self.driver.watch_actions(due.watches).is_empty());
            due.reads
        }

        fn finish(&mut self, read: Read, body: Answer<Vec<u8>>) {
            let response = decode_read(&read.request, body);
            let actions = self
                .driver
                .finish(&mut self.health, read, response, self.now, self.now);
            assert!(self.driver.watch_actions(actions).is_empty());
        }

        fn reply(&mut self, read: Read, body: &Value) {
            self.finish(read, Ok(serde_json::to_vec(body).unwrap()));
        }

        fn log(&self, window: u8) -> Vec<&str> {
            self.driver
                .window(&window)
                .unwrap()
                .log
                .lines()
                .unwrap()
                .iter()
                .map(|line| line.text.as_str())
                .collect()
        }

        fn targets(&self, module: &str) -> Vec<LogSession<u8>> {
            self.driver
                .sessions
                .lock()
                .unwrap()
                .iter()
                .filter(|s| s.request.module_id == module)
                .cloned()
                .collect()
        }
    }

    fn only(reads: &[Read], want: impl Fn(&ReadRequest) -> bool) -> Read {
        let mut matches = reads.iter().filter(|read| want(&read.request));
        let answer = matches
            .next()
            .unwrap_or_else(|| panic!("no matching read in {reads:?}"));
        assert!(matches.next().is_none(), "duplicate read in {reads:?}");
        answer.clone()
    }

    fn logs_for(request: &ReadRequest, module: &str, older: bool) -> bool {
        matches!(request, ReadRequest::Logs { request, before, limit: 200 }
            if request.module_id == module && before.is_some() == older)
    }

    fn newest(module: &str) -> Value {
        let mut body = sample("logs_filtered_cut");
        body["module_id"] = json!(module);
        body
    }

    fn line(text: &str) -> LogLine {
        let mut body = sample("logs_subscribe_line");
        body["line"]["text"] = json!(text);
        let event = wire::decode_log_event(&serde_json::to_vec(&body).unwrap())
            .unwrap()
            .unwrap();
        let wire::LogUpdate::Line(line) = event.update else {
            panic!("expected a line")
        };
        line
    }

    fn missing() -> Failure {
        Failure {
            code: Some("unknown_method".into()),
            line: "not offered".into(),
        }
    }

    #[test]
    fn different_windows_receive_only_their_own_processes_and_lines() {
        let mut app = Recording::new();
        let (reader, vault) = ("reed-reader", "reed-vault");
        let watches = app.show([(1, Some(sight(reader, 1))), (2, Some(sight(vault, 1)))]);
        assert_eq!(watches.len(), 2);
        let reads = app.reads();
        assert!(
            reads
                .iter()
                .all(|read| !matches!(read.request, ReadRequest::Logs { .. }))
        );
        let mut process = sample("processes_running");
        for module in [reader, vault] {
            process["module_id"] = json!(module);
            app.reply(
                only(&reads, |r| *r == ReadRequest::Processes(module.into())),
                &process,
            );
        }
        for (window, module) in [(1, reader), (2, vault)] {
            let attempt = watches
                .iter()
                .find(|(_, request)| request.module_id == module)
                .unwrap()
                .0;
            app.update(attempt, WatchUpdate::Subscribed);
            let reads = app.reads();
            app.update(
                attempt,
                WatchUpdate::Line(app.targets(module), line(module)),
            );
            app.reply(
                only(&reads, |r| logs_for(r, module, false)),
                &newest(module),
            );
            let processes = app
                .driver
                .window(&window)
                .unwrap()
                .processes
                .value
                .as_ref()
                .unwrap();
            assert!(!processes.processes.is_empty());
            assert_eq!(processes.module_id, module);
        }
        assert_eq!(app.log(1).last(), Some(&reader));
        assert!(!app.log(1).contains(&vault));
        assert_eq!(app.log(2).last(), Some(&vault));
        assert!(!app.log(2).contains(&reader));
    }

    #[test]
    fn shared_watch_survives_the_other_windows_filter_change_and_close() {
        let mut app = Recording::new();
        let module = "reed-reader";
        let initial = sight(module, 1);
        let watches = app.show([(1, Some(initial.clone())), (2, Some(initial.clone()))]);
        assert_eq!(watches.len(), 1);
        let shared = watches[0].0;
        app.update(shared, WatchUpdate::Subscribed);
        let reads = app.reads();
        app.reply(
            only(&reads, |r| logs_for(r, module, false)),
            &newest(module),
        );
        let initial_lines = app
            .log(2)
            .iter()
            .map(|line| (*line).to_owned())
            .collect::<Vec<_>>();
        assert_eq!(app.log(1), initial_lines);

        let mut filter = initial.clone();
        filter.details.as_mut().unwrap().log.levels = Some(vec!["error".into()]);
        let extra = app.show([(1, Some(filter)), (2, Some(initial.clone()))]);
        assert_eq!(extra.len(), 1);
        let new_watch = extra[0].0;
        assert_ne!(new_watch, shared);
        assert!(app.driver.watches.contains_key(&shared));
        assert_eq!(app.log(2), initial_lines);
        assert!(app.show([(2, Some(initial))]).is_empty());
        assert_eq!(
            app.driver.watches.keys().copied().collect::<Vec<_>>(),
            [shared]
        );
        app.update(
            shared,
            WatchUpdate::Line(app.targets(module), line("still live")),
        );
        assert_eq!(app.log(2).last(), Some(&"still live"));
        assert!(app.driver.window(&1).is_none());
    }

    #[test]
    fn late_older_page_and_event_cannot_fill_a_new_session() {
        let mut app = Recording::new();
        let module = "reed-reader";
        let initial = sight(module, 1);
        let shared = app.show([(1, Some(initial.clone())), (2, Some(initial.clone()))])[0].0;
        app.update(shared, WatchUpdate::Subscribed);
        let reads = app.reads();
        app.reply(
            only(&reads, |r| logs_for(r, module, false)),
            &newest(module),
        );
        let mut paging = initial.clone();
        paging.details.as_mut().unwrap().scroll = Some(LogScroll::Older);
        assert!(
            app.show([(1, Some(paging)), (2, Some(initial.clone()))])
                .is_empty()
        );
        let older = only(&app.reads(), |r| logs_for(r, module, true));

        let mut filtering = initial.clone();
        filtering.details.as_mut().unwrap().log.text = Some("new filter".into());
        assert!(
            app.show([(1, Some(filtering.clone())), (2, Some(initial.clone()))])
                .is_empty()
        );
        assert_eq!(
            app.driver.deadline(app.now),
            Some(app.now + Duration::from_millis(300))
        );
        let mut old_page = newest(module);
        old_page["lines"][0]["text"] = json!("stale page");
        app.reply(older, &old_page);
        assert!(app.driver.window(&1).unwrap().log.lines().is_none());
        assert!(!app.log(2).contains(&"stale page"));

        app.now += Duration::from_millis(300);
        let filtered = app.show([(1, Some(filtering)), (2, Some(initial.clone()))])[0].0;
        app.update(filtered, WatchUpdate::Subscribed);
        let filtered_page = only(&app.reads(), |r| logs_for(r, module, false));
        app.reply(filtered_page, &newest(module));
        assert!(!app.log(1).contains(&"stale page"));

        // The physical watch stays open for window 2. Capture a line for
        // window 1's old opening, then reopen before applying that line.
        assert!(
            app.show([(1, Some(initial.clone())), (2, Some(initial.clone()))])
                .is_empty()
        );
        app.now += Duration::from_millis(300);
        assert!(
            app.show([(1, Some(initial.clone())), (2, Some(initial.clone()))])
                .is_empty()
        );
        let targets = app.targets(module);
        assert_eq!(targets.len(), 2);
        let queued = WatchUpdate::Line(targets, line("already queued"));
        assert!(app.show([(1, None), (2, Some(initial.clone()))]).is_empty());
        assert!(
            app.show([(1, Some(sight(module, 2))), (2, Some(initial))])
                .is_empty()
        );
        app.update(shared, queued);
        let read = only(&app.reads(), |r| logs_for(r, module, false));
        app.reply(read, &newest(module));
        assert!(!app.log(1).contains(&"already queued"));
        assert_eq!(app.log(2).last(), Some(&"already queued"));
    }

    #[test]
    fn hidden_page_sends_no_reads_even_after_spawn_events() {
        let mut app = Recording::new();
        assert!(app.show([(1, None), (2, None)]).is_empty());
        app.driver.spawn_event();
        assert!(app.reads().is_empty());
        assert_eq!(app.driver.deadline(app.now), None);

        let module = "reed-reader";
        assert_eq!(app.show([(1, Some(sight(module, 1))), (2, None)]).len(), 1);
        let reads = app.reads();
        assert!(app.show([(1, None), (2, None)]).is_empty());
        assert!(app.driver.watches.is_empty());
        app.driver.spawn_event();
        app.reply(only(&reads, |r| *r == ReadRequest::List), &sample("list"));
        assert!(app.driver.list.fields.is_none());
        app.now += Duration::from_secs(60);
        assert!(app.reads().is_empty());
        assert_eq!(app.driver.deadline(app.now), None);
    }

    #[test]
    fn stale_probe_never_reaches_the_details_or_health_and_list_writes_only_on_change() {
        let mut app = Recording::new();
        let focus = |module: &str| {
            Some(Sight {
                focus: Some(module.to_owned()),
                details: None,
            })
        };
        app.show([(1, focus("reed-vault"))]);
        let reads = app.reads();
        let probe = only(&reads, |r| matches!(r, ReadRequest::HealthProbe(_)));
        let list = only(&reads, |r| *r == ReadRequest::List);
        app.reply(list, &sample("list"));
        let roster_version = Shown::version(&app.health);
        let list_version = Shown::version(&app.driver.list);

        app.show([(1, focus("reed-reader"))]);
        assert!(
            app.reads().is_empty(),
            "the window still has a probe in flight"
        );
        app.reply(probe, &sample("health_probe"));
        assert!(app.driver.window(&1).unwrap().probe.value.is_none());
        let probe = only(&app.reads(), |r| {
            *r == ReadRequest::HealthProbe("reed-reader".into())
        });
        let mut reply = sample("health_probe");
        reply["module_id"] = json!("reed-reader");
        app.reply(probe, &reply);
        let held = app.driver.window(&1).unwrap();
        assert!(held.probe_for("reed-reader").unwrap().value.is_some());
        assert!(held.probe_for("reed-vault").is_none());
        assert_eq!(Shown::version(&app.health), roster_version);

        app.now += Duration::from_secs(2);
        let list = only(&app.reads(), |r| *r == ReadRequest::List);
        app.reply(list, &sample("list"));
        assert_eq!(Shown::version(&app.health), roster_version);
        assert_eq!(Shown::version(&app.driver.list), list_version);
    }

    #[test]
    fn identical_cpu_reply_turns_the_rate_to_zero_then_writes_nothing() {
        let mut app = Recording::new();
        app.show([(1, Some(Sight::default()))]);
        let mut reply = sample("list");
        let module = "reed-cgroup";
        reply["modules"][0]["tree"]["bound"] = Value::Null;
        let list = only(&app.reads(), |r| *r == ReadRequest::List);
        app.reply(list, &reply);
        assert_eq!(app.driver.module_cpu.figure(module).unwrap().text(), "—");
        assert_eq!(app.driver.daemon_cpu.shown().text(), "—");

        app.now += Duration::from_secs(2);
        reply["modules"][0]["tree"]["cpu_ms"] = json!(900);
        reply["daemon"]["resources"]["cpu_user_ms"] = json!(200);
        let list = only(&app.reads(), |r| *r == ReadRequest::List);
        app.reply(list, &reply);
        assert_eq!(app.driver.module_cpu.figure(module).unwrap().text(), "10%");
        assert_ne!(app.driver.daemon_cpu.shown().text(), "—");

        app.now += Duration::from_secs(2);
        let raw_version = Shown::version(&app.driver.list);
        let list = only(&app.reads(), |r| *r == ReadRequest::List);
        app.reply(list, &reply);
        assert_eq!(app.driver.module_cpu.figure(module).unwrap().text(), "0%");
        assert_eq!(app.driver.daemon_cpu.shown().text(), "0%");
        assert_eq!(Shown::version(&app.driver.list), raw_version);
        let cpu_version = Shown::version(&app.driver.module_cpu);
        let daemon_version = Shown::version(&app.driver.daemon_cpu);

        app.now += Duration::from_secs(2);
        let list = only(&app.reads(), |r| *r == ReadRequest::List);
        app.reply(list, &reply);
        assert_eq!(Shown::version(&app.driver.module_cpu), cpu_version);
        assert_eq!(Shown::version(&app.driver.daemon_cpu), daemon_version);
    }

    /// A link that is gone for a moment leaves the whole page as it stood: the
    /// open module's terminals, processes and log, its health and every CPU
    /// figure. The new link's first answers change only what is new.
    #[test]
    fn a_new_link_leaves_the_page_standing_until_it_answers() {
        let mut app = Recording::new();
        let module = "reed-cgroup";
        let open = || [(1, Some(sight(module, 1)))];
        let (attempt, _) = app.show(open()).remove(0);
        app.update(attempt, WatchUpdate::Subscribed);
        let mut list = sample("list");
        list["modules"][0]["tree"]["bound"] = Value::Null;
        let terminals = sample("terminals_clean");
        let answer = |app: &mut Recording, list: &Value| {
            for read in app.reads() {
                match &read.request {
                    ReadRequest::List => app.reply(read, list),
                    ReadRequest::Terminals(_) => {
                        let mut body = terminals.clone();
                        body["module_id"] = json!(module);
                        app.reply(read, &body);
                    }
                    ReadRequest::Logs { .. } => app.reply(read, &newest(module)),
                    _ => {}
                }
            }
        };
        answer(&mut app, &list);
        app.now += Duration::from_secs(2);
        list["modules"][0]["tree"]["cpu_ms"] = json!(900);
        list["daemon"]["resources"]["cpu_user_ms"] = json!(200);
        answer(&mut app, &list);
        let shown = |app: &Recording| {
            let window = app.driver.window(&1).unwrap();
            (
                app.driver
                    .module_cpu
                    .figure(module)
                    .unwrap()
                    .text()
                    .to_owned(),
                app.driver.daemon_cpu.shown().text().to_owned(),
                window.terminals.value.is_some(),
                window.module().map(str::to_owned),
                app.log(1)
                    .into_iter()
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
            )
        };
        let before = shown(&app);
        assert_eq!(before.0, "10%");
        assert!(before.2 && !before.4.is_empty());

        app.driver.reconnect(None);
        assert_eq!(shown(&app), before, "the link is gone");
        app.driver.reconnect(Some(2));
        let (attempt, _) = app.show(open()).remove(0);
        assert_eq!(shown(&app), before, "the link is back");
        app.update(attempt, WatchUpdate::Subscribed);
        app.now += Duration::from_secs(2);
        // A service that started again counts from nothing.
        list["modules"][0]["tree"]["cpu_ms"] = json!(100);
        list["daemon"]["resources"]["cpu_user_ms"] = json!(10);
        answer(&mut app, &list);
        assert_eq!(shown(&app), before, "its first answers");
        app.now += Duration::from_secs(2);
        list["modules"][0]["tree"]["cpu_ms"] = json!(500);
        answer(&mut app, &list);
        assert_eq!(shown(&app).0, "20%", "the next figure");
    }

    #[test]
    fn module_falls_back_to_root_cpu_without_mixing_tree_and_root_counters() {
        let mut app = Recording::new();
        app.show([(1, Some(Sight::default()))]);
        let mut reply = sample("list");
        let list = only(&app.reads(), |r| *r == ReadRequest::List);
        app.reply(list, &reply);

        reply["modules"][0].as_object_mut().unwrap().remove("tree");
        reply["modules"][0]["resources"]["cpu_user_ms"] = json!(1_000);
        reply["modules"][0]["resources"]["cpu_system_ms"] = json!(200);
        app.now += Duration::from_secs(2);
        let list = only(&app.reads(), |r| *r == ReadRequest::List);
        app.reply(list, &reply);
        assert_eq!(
            app.driver.module_cpu.figure("reed-cgroup").unwrap().text(),
            "—"
        );

        reply["modules"][0]["resources"]["cpu_user_ms"] = json!(1_100);
        reply["modules"][0]["resources"]["cpu_system_ms"] = json!(300);
        app.now += Duration::from_secs(2);
        let list = only(&app.reads(), |r| *r == ReadRequest::List);
        app.reply(list, &reply);
        assert_eq!(
            app.driver.module_cpu.figure("reed-cgroup").unwrap().text(),
            "10%"
        );
    }

    #[test]
    fn the_total_cpu_now_starts_over_when_its_counters_change() {
        let mut app = Recording::new();
        app.show([(1, Some(Sight::default()))]);
        let mut reply = sample("list");
        reply["modules"][0]["tree"]["bound"] = Value::Null;
        let total = |app: &Recording| app.driver.total_cpu.shown().text().to_owned();
        let list = only(&app.reads(), |r| *r == ReadRequest::List);
        app.reply(list, &reply);
        assert_eq!(total(&app), "—", "one reply gives no rate");

        app.now += Duration::from_secs(2);
        let list = only(&app.reads(), |r| *r == ReadRequest::List);
        app.reply(list, &reply);
        assert!(total(&app).ends_with("0%"), "{}", total(&app));

        // A module whose counter goes missing changes which counters the
        // sum holds. A rate between sums of different counters means
        // nothing, so there is none until the next reply.
        reply["modules"][0]["tree"]["cpu_ms"] = Value::Null;
        app.now += Duration::from_secs(2);
        let list = only(&app.reads(), |r| *r == ReadRequest::List);
        app.reply(list, &reply);
        assert_eq!(total(&app), "—");

        app.now += Duration::from_secs(2);
        let list = only(&app.reads(), |r| *r == ReadRequest::List);
        app.reply(list, &reply);
        assert!(total(&app).ends_with("0%"), "{}", total(&app));
    }

    #[test]
    fn a_reused_process_pid_starts_with_no_cpu_rate() {
        let mut app = Recording::new();
        app.show([(1, Some(sight("reed-reader", 1)))]);
        let read = |r: &ReadRequest| *r == ReadRequest::Processes("reed-reader".into());
        let mut reply = sample("processes_running");
        let pid = reply["processes"][0]["pid"].as_u64().unwrap() as u32;
        let start = reply["processes"][0]["start_time_ms"].as_i64().unwrap();
        let old = ProcessKey {
            pid,
            start_time_ms: start,
        };
        let processes = only(&app.reads(), read);
        app.reply(processes, &reply);

        app.now += Duration::from_secs(2);
        reply["processes"][0]["cpu_ms"] = json!(700);
        let processes = only(&app.reads(), read);
        app.reply(processes, &reply);
        assert_eq!(
            app.driver
                .window(&1)
                .unwrap()
                .process_cpu
                .figure(&old)
                .unwrap()
                .text(),
            "10%"
        );

        app.now += Duration::from_secs(2);
        reply["processes"][0]["start_time_ms"] = json!(start + 2_000);
        reply["processes"][0]["cpu_ms"] = json!(900);
        let processes = only(&app.reads(), read);
        app.reply(processes, &reply);
        let cpu = &app.driver.window(&1).unwrap().process_cpu;
        assert!(cpu.figure(&old).is_none());
        assert_eq!(
            cpu.figure(&ProcessKey {
                pid,
                start_time_ms: start + 2_000
            })
            .unwrap()
            .text(),
            "—"
        );
    }

    #[test]
    fn older_daemon_refusals_stop_only_their_sections_until_reopened() {
        let mut app = Recording::new();
        let module = "reed-reader";
        let opened = sight(module, 1);
        let attempt = app.show([(1, Some(opened.clone()))])[0].0;
        let reads = app.reads();
        app.reply(
            only(&reads, |r| *r == ReadRequest::Processes(module.into())),
            &sample("processes_running"),
        );
        app.update(attempt, WatchUpdate::Subscribed);
        let logs = only(&app.reads(), |r| logs_for(r, module, false));
        app.finish(logs, Err(missing()));
        assert_eq!(
            app.driver.window(&1).unwrap().log_notice,
            Some(SectionNotice::NotOffered)
        );
        assert!(app.driver.watches.is_empty());

        app.now += Duration::from_secs(2);
        let processes = only(&app.reads(), |r| {
            *r == ReadRequest::Processes(module.into())
        });
        app.finish(processes, Err(missing()));
        let held = app.driver.window(&1).unwrap();
        assert!(held.processes.value.is_some());
        assert_eq!(held.processes.failed.as_deref(), Some("not offered"));
        assert_eq!(held.processes_notice, Some(SectionNotice::NotOffered));

        app.now += Duration::from_secs(60);
        assert!(app.show([(1, Some(opened))]).is_empty());
        assert!(app.reads().iter().all(|read| !matches!(
            read.request,
            ReadRequest::Processes(_) | ReadRequest::Logs { .. }
        )));
        let reopened = app.show([(1, Some(sight(module, 2)))])[0].0;
        let _ = only(&app.reads(), |r| {
            *r == ReadRequest::Processes(module.into())
        });
        app.update(
            reopened,
            WatchUpdate::Ended(app.targets(module), Err(missing())),
        );
        assert_eq!(
            app.driver.window(&1).unwrap().log_notice,
            Some(SectionNotice::NotOffered)
        );
        app.now += Duration::from_secs(60);
        assert!(app.show([(1, Some(sight(module, 2)))]).is_empty());
    }

    #[test]
    fn a_watch_retries_clean_and_failed_ends_but_not_module_removal() {
        let mut app = Recording::new();
        let module = "reed-reader";
        let window = || [(1, Some(sight(module, 1)))];
        let mut attempt = app.show(window())[0].0;
        app.update(attempt, WatchUpdate::Ended(app.targets(module), Ok(())));
        assert!(app.show(window()).is_empty());
        app.now += alfonso_core::wire::REOPEN_AFTER;
        attempt = app.show(window())[0].0;

        for seconds in [2, 4, 8, 16, 32, 60, 60] {
            let failure = Failure {
                code: Some("not_ready".into()),
                line: "The log is not ready.".into(),
            };
            app.update(
                attempt,
                WatchUpdate::Ended(app.targets(module), Err(failure)),
            );
            assert_eq!(
                app.driver.planner.log_watches().next_retry(),
                Some(app.now + Duration::from_secs(seconds))
            );
            app.now += Duration::from_secs(seconds - 1);
            assert!(app.show(window()).is_empty());
            app.now += Duration::from_secs(1);
            attempt = app.show(window())[0].0;
        }

        let removed = Failure {
            code: Some("module_removed".into()),
            line: "The module was removed.".into(),
        };
        app.update(
            attempt,
            WatchUpdate::Ended(app.targets(module), Err(removed)),
        );
        assert_eq!(
            app.driver.window(&1).unwrap().log_notice,
            Some(SectionNotice::ModuleRemoved)
        );
        app.now += Duration::from_secs(120);
        assert!(app.show(window()).is_empty());
    }
}
