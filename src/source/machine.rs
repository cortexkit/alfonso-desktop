//! A recognized connection can report that this computer is paused before
//! it serves the workspace. Keep that connection here until a fresh status
//! says that the workspace can open.

use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

use alfonso_core::gate::Operation;
use alfonso_core::panes::welcome::machine::run::{Notice, Run};
use alfonso_core::stack::machine::stream::{Outcome, StdinLine};
use alfonso_core::stack::machine::{CAPABILITY, Choice, State, Status};
use subc_client_rs::{ConnectionState, SubcConsumer};
use tokio::sync::{mpsc, watch};

use crate::shown::Shown;

use super::{Data, Out};

mod program;

pub(crate) const REPLACE: &str = "machine.replaces_old";
pub(crate) const ANSWER: &str = "machine.answer_open_vault";

const READ_WAIT: Duration = Duration::from_secs(2);
static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);

pub(crate) fn operation(kind: &'static str, revision: u64, choice: String) -> Operation {
    Operation {
        kind,
        target: revision.to_string(),
        choice,
    }
}

/// No other app reader gets a connection out of a paused-computer page.
#[derive(Clone)]
pub(crate) struct Scope {
    consumer: Arc<SubcConsumer>,
    epoch: u64,
    live: Arc<AtomicBool>,
}

impl Scope {
    fn new(consumer: &Arc<SubcConsumer>, epoch: u64) -> Self {
        Self {
            consumer: Arc::clone(consumer),
            epoch,
            live: Arc::new(AtomicBool::new(true)),
        }
    }

    fn current(&self) -> bool {
        self.live.load(Ordering::Acquire) && self.epoch == self.consumer.current_epoch()
    }

    pub(crate) fn status_epoch(&self) -> Option<u64> {
        self.current().then_some(self.epoch)
    }

    async fn status(&self) -> Option<Status> {
        if !self.current() {
            return None;
        }
        let report = tokio::time::timeout(READ_WAIT, self.consumer.machine_status())
            .await
            .ok()?
            .ok()?;
        self.current()
            .then(|| Status::from_service(report))
            .flatten()
    }

    pub(crate) async fn confirm(
        &self,
        summary: &str,
        reuse: bool,
    ) -> Option<subc_client_rs::AppConfirmScreenReaderOutcome> {
        if !self.current() {
            return None;
        }
        let answer = self
            .consumer
            .app_confirm_screen_reader(summary, reuse)
            .await
            .ok()?;
        self.current().then_some(answer)
    }
}

/// Runs beside the catalog read, so a service that is ready to start does
/// not wait for the installed command or a choice that cannot be offered.
#[derive(Default)]
pub(super) struct Initial {
    capable: bool,
    pub(super) status: Option<Status>,
}

pub(super) async fn initial(consumer: &SubcConsumer, epoch: u64) -> Initial {
    let until = tokio::time::Instant::now() + READ_WAIT;
    let Ok(Ok(described)) = tokio::time::timeout_at(until, consumer.server_describe()).await else {
        return Initial::default();
    };
    if consumer.current_epoch() != epoch
        || !described.capabilities.iter().any(|name| name == CAPABILITY)
    {
        return Initial::default();
    }
    let status = async {
        let report = tokio::time::timeout_at(until, consumer.machine_status())
            .await
            .ok()?
            .ok()?;
        if consumer.current_epoch() != epoch {
            return None;
        }
        Status::from_service(report).filter(|status| status.state() != State::Unknown)
    }
    .await;
    Initial {
        capable: true,
        status,
    }
}

#[derive(Clone, Copy)]
enum Request {
    Read,
    Start(u64),
}

pub(crate) struct Held {
    scope: Scope,
    requests: mpsc::Sender<Request>,
    pub(crate) revision: u64,
    pub(crate) status: Status,
}

#[derive(Default)]
pub(crate) struct Switch {
    pub(crate) held: Option<Held>,
    /// An already-open workspace stays behind a pause reported on reconnect.
    pub(crate) reconnected: Option<Status>,
    /// A picture of the page can draw a recording without a live connection.
    pub(crate) preview: Option<Status>,
    pub(crate) starting: bool,
    pub(crate) run: Option<Run>,
    pub(crate) run_serial: u64,
    pub(crate) notice: Option<Notice>,
    pub(crate) awaiting_status: bool,
    answers: Option<mpsc::Sender<StdinLine>>,
    refresh: Option<(u64, mpsc::Sender<Request>)>,
}

impl Switch {
    pub(crate) fn shows(&self) -> bool {
        self.held.is_some()
            || self.reconnected.is_some()
            || self.preview.is_some()
            || self.run.is_some()
            || self.awaiting_status
    }

    pub(crate) fn offer(&self) -> Option<u64> {
        let held = self.held.as_ref()?;
        (!self.starting
            && !self.awaiting_status
            && self.run.is_none()
            && held.scope.current()
            && held.status.choice() == Some(Choice::ReplaceOld)
            && self
                .notice
                .as_ref()
                .is_none_or(|notice| !notice.use_terminal && !notice.update))
        .then_some(held.revision)
    }

    pub(crate) fn scope_for(&self, operation: &Operation) -> Option<Scope> {
        let held = self.held.as_ref()?;
        (matches!(operation.kind, REPLACE | ANSWER)
            && operation.target.parse::<u64>().ok() == Some(held.revision)
            && held.scope.current())
        .then(|| held.scope.clone())
    }

    fn refresh(&self) -> bool {
        if let Some((_, sender)) = &self.refresh {
            let _ = sender.try_send(Request::Read);
            return true;
        }
        false
    }
}

/// A published consumer is not withdrawn on reconnect. A read-only overlay
/// covers the workspace without discarding its drafts or offering a write.
pub(super) fn observe_reconnect(consumer: &Arc<SubcConsumer>, epoch: u64, out: &Out) {
    let consumer = Arc::clone(consumer);
    let out = out.clone();
    tokio::spawn(async move {
        if let Some(status) = initial(&consumer, epoch).await.status {
            out.change(move |data| {
                if consumer.current_epoch() == epoch {
                    apply_reconnect_status(data, epoch, status);
                }
            });
        }
    });
}

fn apply_reconnect_status(data: &mut Data, epoch: u64, status: Status) {
    if data.sign_ins_transport_epoch == Some(epoch) {
        let next = (!status.allows_workspace()).then_some(status);
        if data.machine.reconnected != next {
            data.machine.reconnected = next;
        }
    }
}

pub(crate) fn refresh(s: &crate::state::App) {
    if s.data.machine.refresh() || s.data.machine.reconnected.is_none() {
        return;
    }
    if let Some(live) = s.live.as_ref()
        && let Some(consumer) = live.consumer.get()
        && s.data.sign_ins_transport_epoch == Some(consumer.current_epoch())
    {
        // The helper also runs from the window thread on return from a terminal.
        let _runtime = live.runtime.enter();
        observe_reconnect(consumer, consumer.current_epoch(), &live.out);
    }
}

pub(crate) fn start(switch: &mut Shown<Switch>, drawn: u64) {
    if switch.offer() == Some(drawn)
        && switch
            .held
            .as_ref()
            .is_some_and(|held| held.requests.try_send(Request::Start(drawn)).is_ok())
    {
        switch.starting = true;
    }
}

pub(crate) fn answer(switch: &mut Shown<Switch>, id: u64, line: StdinLine, no_key: bool) -> bool {
    if !switch
        .run
        .as_ref()
        .and_then(|run| run.question.as_ref())
        .is_some_and(|question| question.id == id)
        || !switch
            .answers
            .as_ref()
            .is_some_and(|answers| answers.try_send(line).is_ok())
    {
        return false;
    }
    if let Some(run) = &mut switch.run {
        run.answered(no_key);
    }
    true
}

fn land(
    data: &mut Data,
    status: Status,
    revision: u64,
    scope: Scope,
    requests: mpsc::Sender<Request>,
) {
    if scope.current() {
        let held = Held {
            scope,
            requests,
            revision,
            status,
        };
        data.machine.held = Some(held);
        data.machine.starting = false;
        data.machine.awaiting_status = false;
    }
}

pub(super) fn released(data: &mut Data) {
    if data.machine.shows() || data.machine.refresh.is_some() {
        *data.machine = Switch::default();
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Job {
    #[default]
    Idle,
    Running,
    NeedsStatus,
}

async fn offer(scope: &Scope, status: Status) -> Status {
    if matches!(status.state(), State::Copied | State::OpeningVault)
        && let Ok(Some(bytes)) = tokio::time::timeout(READ_WAIT, program::choices()).await
        && scope.current()
        && let Some(offered) = status.clone().with_choices(&bytes)
    {
        return offered;
    }
    status
}

pub(super) fn held(status: Option<&Status>, job: Job) -> bool {
    job != Job::Idle || status.is_some_and(|status| !status.allows_workspace())
}

fn same_offer(drawn: u64, current: u64, before: Option<&Status>, fresh: Option<&Status>) -> bool {
    drawn == current
        && before.is_some_and(|status| status.choice() == Some(Choice::ReplaceOld))
        && before == fresh
}

/// Returns only when this computer may serve the workspace or the held
/// connection has ended. Once we know it is paused, an unreadable status
/// cannot clear the page, including after a lost final event.
pub(super) async fn wait(
    consumer: &Arc<SubcConsumer>,
    epoch: u64,
    states: &mut mpsc::UnboundedReceiver<ConnectionState>,
    initial: Initial,
    out: &Out,
    machine_job: &watch::Sender<Job>,
) -> bool {
    let scope = Scope::new(consumer, epoch);
    let (send, mut receive) = mpsc::channel(4);
    let mut job = machine_job.subscribe();
    let scope_id = NEXT_REVISION.fetch_add(1, Ordering::Relaxed);
    if initial.capable {
        let send = send.clone();
        out.change(move |data| data.machine.refresh = Some((scope_id, send)));
    }
    let mut revision = 0;
    let mut shown = None;
    let mut read = initial.status;
    let mut read_due = read.is_none() || *job.borrow() == Job::NeedsStatus;
    let mut returned = false;
    let mut previous_progress = Job::Idle;
    while scope.current() && states.is_empty() {
        let progress = *job.borrow_and_update();
        read_due |= progress == Job::NeedsStatus && previous_progress != Job::NeedsStatus;
        previous_progress = progress;
        if initial.capable && read_due && progress != Job::Running {
            read = scope.status().await;
            read_due = false;
        }
        if let Some(status) = read
            .take()
            .filter(|status| status.state() != State::Unknown)
        {
            if status.allows_workspace() {
                if *job.borrow() == progress && progress != Job::Running {
                    scope.live.store(false, Ordering::Release);
                    machine_job.send_replace(Job::Idle);
                    return scope.epoch == consumer.current_epoch() && states.is_empty();
                }
            } else {
                let status = offer(&scope, status).await;
                if !scope.current() || !states.is_empty() {
                    break;
                }
                if *job.borrow() != progress {
                    read_due = true;
                    continue;
                }
                if shown.as_ref() != Some(&status) {
                    revision = NEXT_REVISION.fetch_add(1, Ordering::Relaxed);
                    shown = Some(status.clone());
                    let scope = scope.clone();
                    let requests = send.clone();
                    out.change(move |data| land(data, status, revision, scope, requests));
                } else {
                    out.change(|data| {
                        if data.machine.starting || data.machine.awaiting_status {
                            data.machine.starting = false;
                            data.machine.awaiting_status = false;
                        }
                    });
                }
                if *job.borrow() == Job::NeedsStatus {
                    machine_job.send_replace(Job::Idle);
                }
                if std::mem::take(&mut returned) {
                    out.change(|data| {
                        if data
                            .machine
                            .notice
                            .as_ref()
                            .is_some_and(|notice| notice.update)
                        {
                            data.machine.notice = None;
                        }
                    });
                }
            }
        }
        tokio::select! {
            biased;
            _ = states.recv() => break,
            changed = job.changed() => {
                if changed.is_err() { break; }
            }
            next = receive.recv() => match next {
                Some(Request::Read) => {
                    read_due = true;
                    returned = true;
                },
                Some(Request::Start(drawn)) => {
                    if drawn == revision && *job.borrow() == Job::Idle {
                        let before = shown.as_ref();
                        if before.is_some_and(|status| status.choice() == Some(Choice::ReplaceOld)) {
                            let fresh = if let Some(status) = scope.status().await {
                                Some(offer(&scope, status).await)
                            } else {
                                None
                            };
                            if same_offer(drawn, revision, before, fresh.as_ref()) && scope.current() && states.is_empty()
                                && let Some(path) = program::installed()
                            {
                                start_child(path, out, machine_job);
                                continue;
                            }
                            read = fresh;
                        }
                    }
                    out.change(|data| {
                        if data.machine.starting {
                            data.machine.starting = false;
                        }
                    });
                }
                None => break,
            }
        }
    }
    scope.live.store(false, Ordering::Release);
    out.change(move |data| {
        if data
            .machine
            .refresh
            .as_ref()
            .is_some_and(|(id, _)| *id == scope_id)
        {
            data.machine.refresh = None;
        }
        if data
            .machine
            .held
            .as_ref()
            .is_some_and(|held| held.revision == revision)
        {
            data.machine.held = None;
            data.machine.starting = false;
            data.machine.answers = None;
        }
    });
    false
}

fn start_child(path: String, out: &Out, machine_job: &watch::Sender<Job>) {
    let (answers, input) = mpsc::channel(1);
    machine_job.send_replace(Job::Running);
    let serial = NEXT_REVISION.fetch_add(1, Ordering::Relaxed);
    out.change(move |data| {
        data.machine.starting = false;
        data.machine.notice = None;
        data.machine.answers = Some(answers);
        data.machine.run = Some(Run::default());
        data.machine.run_serial = serial;
    });
    let out = out.clone();
    let machine_job = machine_job.clone();
    tokio::spawn(async move {
        let update = program::run(path, input, |event| {
            let at = Instant::now();
            out.change(move |data| {
                if let Some(run) = &mut data.machine.run {
                    run.event(event, at);
                    if run.ended == Some(Outcome::Counts) {
                        data.machine.answers = None;
                    }
                }
            });
        })
        .await;
        out.change(move |data| {
            let notice = data.machine.run.take().and_then(Run::finish);
            data.machine.notice = if update {
                Some(Notice {
                    sentence: String::new(),
                    update: true,
                    use_terminal: false,
                })
            } else {
                notice
            };
            data.machine.answers = None;
            data.machine.awaiting_status = true;
        });
        machine_job.send_replace(Job::NeedsStatus);
    });
}

pub(super) fn jobs() -> watch::Sender<Job> {
    watch::channel(Job::Idle).0
}

#[cfg(test)]
pub(crate) fn stand_in_answers(switch: &mut Switch) -> mpsc::Receiver<StdinLine> {
    let (answers, input) = mpsc::channel(1);
    switch.answers = Some(answers);
    input
}

#[cfg(test)]
mod tests {
    use super::*;

    const COPIED: &[u8] = include_bytes!("../../fixtures/ck-machine-v1/status-copied-closed.json");
    const COUNTS: &[u8] = include_bytes!("../../fixtures/ck-machine-v1/status-counts.json");

    #[test]
    fn machine_holds_workspace_for_a_pause_or_an_unsettled_run_only() {
        let copied = Status::read(COPIED).unwrap();
        let counts = Status::read(COUNTS).unwrap();
        assert!(!held(None, Job::Idle));
        assert!(!held(Some(&counts), Job::Idle));
        assert!(held(Some(&copied), Job::Idle));
        assert!(held(Some(&counts), Job::Running));
        assert!(held(Some(&counts), Job::NeedsStatus));
        assert!(held(None, Job::NeedsStatus));
    }

    #[test]
    fn machine_stale_press_cannot_authorise_even_the_same_words_on_another_status() {
        let before = Status::read(COPIED).unwrap();
        let mut changed: serde_json::Value = serde_json::from_slice(COPIED).unwrap();
        changed["pending"] =
            serde_json::json!({"decision":"replaces_old", "at_ms":42, "step":"vault"});
        let changed = Status::read(&serde_json::to_vec(&changed).unwrap()).unwrap();
        assert_eq!(before.choice(), changed.choice());
        assert!(same_offer(1, 1, Some(&before), Some(&before)));
        assert!(!same_offer(1, 2, Some(&before), Some(&before)));
        assert!(!same_offer(1, 1, Some(&before), Some(&changed)));
        assert!(!same_offer(1, 1, Some(&before), None));
    }

    #[test]
    fn machine_reconnected_overlay_waits_for_a_status_from_that_connection() {
        let mut app = crate::state::App::new();
        let data = &mut app.data;
        let copied = Status::read(COPIED).unwrap();
        let counts = Status::read(COUNTS).unwrap();
        data.sign_ins_transport_epoch = Some(2);
        apply_reconnect_status(data, 1, copied.clone());
        assert!(!data.machine.shows());
        apply_reconnect_status(data, 2, copied);
        assert!(data.machine.shows());
        assert!(data.machine.offer().is_none());
        data.sign_ins_transport_epoch = Some(3);
        apply_reconnect_status(data, 2, counts.clone());
        assert!(data.machine.shows());
        apply_reconnect_status(data, 3, counts);
        assert!(!data.machine.shows());
    }
}
