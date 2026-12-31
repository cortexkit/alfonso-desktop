//! Follows Subconscious's list of modules for a change someone made in a
//! module's settings file outside this app, reads that change, and sends the
//! review's Approve and Undo the changes.
//!
//! The title bar's Approvals list shows the change while Settings is closed,
//! so one watch of the module list (every module, no project rows) stays
//! open while the app is linked and has a window on the screen. Each module's
//! row names its waiting change's digest; when that appears, changes or
//! clears, or the watch resyncs, the change is read again: `config.status`
//! for the plan Subconscious filed a card for, then `config.plan_get` for
//! that plan. Settings keeps its own watch for its pages.

use std::{sync::Arc, time::Duration};

use alfonso_core::panes::settings::file_change::{self as rules, Act, Answer, Read, Waiting};
use alfonso_core::wire::consent::Approvals;
use alfonso_core::wire::settings::file_change::{
    CaptureStatus, NoCardCode, StatusCard, capture_status_of, programs, status_of,
};
use alfonso_core::wire::settings::{
    Modules, Status, WatchEvent, digest, lifecycle, plan_of, said, watch_of,
};
use subc_client_rs::{CallError, SubcConsumer};
use tokio::task::AbortHandle;

use super::{Data, Live};
use crate::shown::Shown;
use crate::state::App;

/// The longest pause before the service is asked again after it failed.
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// What the app knows of the waiting change, and the module rows the watch
/// holds.
#[derive(Default)]
pub(crate) struct Inbox {
    pub(crate) waiting: Waiting,
    rows: Option<Modules>,
}

pub(crate) fn decision(s: &App) -> Option<rules::Decision<'_>> {
    s.data
        .settings_waiting
        .waiting
        .decision(&s.data.approvals, s.model.now)
}

/// A card already has its own place in the approval feed. Only a change
/// without that delivery needs the Settings source to supply an entry.
pub(crate) fn file_request(s: &App) -> Option<&rules::ApprovalRow> {
    match decision(s)? {
        rules::Decision::Card(_) => None,
        rules::Decision::File(row) => Some(row),
    }
}

pub(crate) fn has_program_review(s: &App, id: &str) -> bool {
    s.data
        .settings_waiting
        .waiting
        .change()
        .is_some_and(rules::Change::reviews_programs)
        && matches!(decision(s), Some(rules::Decision::Card(card)) if card == id)
}

pub(crate) fn program_card_busy(s: &App) -> bool {
    matches!(decision(s), Some(rules::Decision::Card(id))
        if has_program_review(s, id) && crate::panes::ask_dialog::settings_card_busy(s, id))
}

/// Declining in the terminal can withdraw a card but leave the same edits
/// pending in the local settings file. The list of modules does not change
/// in that case, so the card's withdrawal must also trigger a status read.
pub(super) fn take_approvals(
    inbox: &mut Shown<Inbox>,
    approvals: &mut Shown<Approvals>,
    take: impl FnOnce(&mut Approvals) -> bool,
) {
    let deliveries = |cards: &Approvals| {
        cards
            .cards
            .values()
            .filter_map(|card| {
                let plan = card.plan.as_ref()?;
                (cards.computer_of(&card.id).is_none() && plan.answer_note.is_none())
                    .then(|| (card.id.clone(), card.round, plan.clone()))
            })
            .collect::<Vec<_>>()
    };
    let before = deliveries(Shown::peek(approvals));
    Shown::apply(approvals, take);
    let after = deliveries(Shown::peek(approvals));
    if before != after {
        Shown::apply(inbox, |inbox| {
            // Attaching the first delivery of the plan already on display
            // changes neither the file nor the buttons under a held press.
            if before.is_empty()
                && let [(_, _, plan)] = after.as_slice()
                && let Some(change) = inbox.waiting.change()
                && plan.for_change(&change.plan.digest, change.plan.base_revision)
            {
                return false;
            }
            inbox.waiting.delivery_changed();
            true
        });
    }
}

/// The calls this driver can make. Closing drops the watch.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Request {
    Watch,
    Close,
    /// Read `config.status`, then the plan it names; `rows` is the one
    /// digest the module rows name, read when the status names no card.
    Status {
        serial: u64,
        rows: Option<String>,
    },
    Capture(u64),
    Write(rules::Request),
    ProgramWrite(rules::Request),
}

type CaptureKey = (CaptureStatus, Option<String>, Option<NoCardCode>);
type Captures = Arc<tokio::sync::Mutex<Vec<(CaptureKey, Read)>>>;

#[derive(Default)]
pub(crate) struct Driver {
    watch: Option<AbortHandle>,
    following: bool,
    captures: Captures,
    #[cfg(test)]
    pub calls: Option<Vec<Request>>,
}

/// Whether the watch is wanted: the app is linked and a window of it is on
/// the screen, where the title bar's Approvals list can be seen. A window
/// drawn for pictures reads nothing.
pub(crate) fn wanted(s: &App) -> bool {
    #[cfg(test)]
    if s.settings_waiting.calls.is_some() {
        return s.data.link.is_connected();
    }
    !s.sample() && s.data.link.is_connected() && s.run().has_real_window()
}

impl Driver {
    fn linked(&self, live: Option<&Live>) -> bool {
        #[cfg(test)]
        if self.calls.is_some() {
            return true;
        }
        live.is_some_and(|live| live.consumer.get().is_some())
    }

    /// Opens or closes the watch as `wanted` says, and starts the read that
    /// is due.
    fn poll(&mut self, live: Option<&Live>, data: &mut Data, wanted: bool) {
        let wanted = wanted && self.linked(live);
        if wanted != self.following {
            self.following = wanted;
            self.send(
                live,
                if wanted {
                    Request::Watch
                } else {
                    Request::Close
                },
            );
            if !wanted {
                // Rows a closed watch held say nothing of what happens next.
                Shown::quiet(&mut data.settings_waiting).rows = None;
            }
        }
        if !wanted {
            return;
        }
        let inbox = Shown::quiet(&mut data.settings_waiting);
        if let Some(serial) = inbox.waiting.begin_read() {
            let rows = inbox.rows.as_ref().and_then(row_digest);
            self.send(live, Request::Status { serial, rows });
        }
    }

    fn send(&mut self, live: Option<&Live>, request: Request) {
        #[cfg(test)]
        if let Some(calls) = &mut self.calls {
            calls.push(request);
            return;
        }
        if let Request::Close = request {
            if let Some(watch) = self.watch.take() {
                watch.abort();
            }
            self.captures = Captures::default();
            return;
        }
        let Some(live) = live else { return };
        let Some(consumer) = live.consumer.get().cloned() else {
            return;
        };
        let out = live.out.clone();
        match request {
            Request::Watch => {
                let task = live.runtime.spawn(async move {
                    if !served(&consumer).await {
                        return;
                    }
                    alfonso_core::log_line!("settings: following module rows for waiting changes");
                    lifecycle::follow(&consumer, false, |news| {
                        out.change(move |data| take_news(data, news))
                    })
                    .await;
                });
                if let Some(old) = self.watch.replace(task.abort_handle()) {
                    old.abort();
                }
            }
            Request::Status { serial, rows } => {
                let captures = self.captures.clone();
                live.runtime.spawn(async move {
                    let (read, no_card_code) = match status(&consumer).await {
                        Ok((mut card, evidence)) => {
                            let files = std::mem::take(&mut card.waiting_project_files);
                            let no_card_code = card.no_card_code;
                            out.change(move |data| {
                                Shown::apply(&mut data.settings_waiting, |inbox| {
                                    inbox.waiting.take_project_files(serial, files)
                                });
                            });
                            (
                                read(&consumer, card, rows, evidence, &captures).await,
                                no_card_code,
                            )
                        }
                        Err(why) => (Read::Failed(why), None),
                    };
                    out.change(move |data| take_status_read(data, serial, read, no_card_code));
                });
            }
            Request::Capture(list) => {
                live.runtime.spawn(async move {
                    let read = plan_read(consumer.config_plan(None, None).await);
                    out.change(move |data| take_capture(data, list, read));
                });
            }
            Request::Write(_) | Request::ProgramWrite(_) => {
                let program = matches!(request, Request::ProgramWrite(_));
                let (Request::Write(request) | Request::ProgramWrite(request)) = request else {
                    unreachable!()
                };
                let Ok(plan) = digest(&request.digest) else {
                    return;
                };
                let captures = self.captures.clone();
                live.runtime.spawn(async move {
                    let answer = match request.act {
                        Act::Approve => {
                            let result = consumer.config_apply(plan).await.map(|_| ());
                            if program {
                                rules::program_apply_answer(result.as_ref().map(|_| ()))
                            } else {
                                rules::apply_answer(logged(&result))
                            }
                        }
                        Act::Undo => {
                            let result = consumer.config_revert(plan).await;
                            rules::revert_answer(logged(&result))
                        }
                    };
                    if program && matches!(answer, Answer::Changed | Answer::Done | Answer::Gone) {
                        // The service found that the held plan no longer
                        // applies. A status with the same count is not evidence
                        // that the settings or executable bytes stayed put.
                        captures.lock().await.clear();
                    }
                    out.change(move |data| take_answer(data, &request, answer));
                });
            }
            Request::Close => unreachable!(),
        }
    }
}

fn logged(result: &Result<(), CallError>) -> Result<(), &CallError> {
    if let Err(error) = result {
        alfonso_core::log_line!("settings: a waiting change's write: {error}");
    }
    result.as_ref().map(|_| ())
}

/// Whether this Subconscious serves settings, asking again after a pause
/// that grows while the question fails.
async fn served(consumer: &SubcConsumer) -> bool {
    let mut pause = alfonso_core::wire::REOPEN_AFTER;
    loop {
        match lifecycle::describe(consumer).await {
            Ok(described) => return described.projects.is_some(),
            Err(why) => alfonso_core::log_line!("settings: {why}"),
        }
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(LONGEST_PAUSE);
    }
}

/// The one digest the module rows name for their waiting change, if they
/// all name the same one.
fn row_digest(rows: &Modules) -> Option<String> {
    let mut digests = waiting_digests(rows);
    let first = digests.next()?;
    digests
        .all(|other| other == first)
        .then(|| first.to_owned())
}

fn waiting_digests(rows: &Modules) -> impl Iterator<Item = &str> {
    rows.modules
        .iter()
        .filter(|row| row.project_id.is_none() && row.status == Status::PendingProposal)
        .filter_map(|row| row.pending_plan.as_deref())
}

async fn status(consumer: &SubcConsumer) -> Result<(StatusCard, CaptureStatus), String> {
    let status = consumer
        .config_status()
        .await
        .map_err(|error| said(&error))?;
    let evidence = capture_status_of(&status);
    status_of(status)
        .map(|card| (card, evidence))
        .map_err(|error: serde_json::Error| {
            alfonso_core::log_line!("settings: an unreadable status: {error}");
            lifecycle::UNREADABLE.into()
        })
}

/// Reads the plan the card or module rows name. If neither names one,
/// read a plan from the current configuration only when status says a change
/// waits, and verify the resulting plan before showing it.
async fn read(
    consumer: &SubcConsumer,
    card: StatusCard,
    rows: Option<String>,
    evidence: CaptureStatus,
    captures: &Captures,
) -> Read {
    let reports_no_card = card.reports_no_card();
    let Some(named) = card.card.or(rows) else {
        if evidence.proposals == 0 && evidence.programs.is_empty() && !reports_no_card {
            captures.lock().await.clear();
            return Read::Nothing;
        }
        let mut captures = captures.lock().await;
        captures.retain(|(key, _)| key.0.base_revision == evidence.base_revision);
        let key = (evidence, card.no_card, card.no_card_code);
        if let Some((_, read)) = captures.iter().find(|(status, _)| *status == key) {
            return read.clone();
        }
        let read = match plan_read(consumer.config_plan(None, None).await) {
            Read::Plan(plan)
                if programs::is_waiting_change(&plan)
                    && plan.base_revision == key.0.base_revision =>
            {
                Read::Plan(plan)
            }
            Read::Plan(_) | Read::Nothing => Read::Nothing,
            failed => failed,
        };
        captures.push((key, read.clone()));
        return read;
    };
    let Ok(plan) = digest(&named) else {
        return Read::Failed(lifecycle::UNREADABLE.into());
    };
    plan_read(consumer.config_plan_get(plan).await)
}

fn plan_read(result: Result<subc_client_rs::ConfigPlanView, CallError>) -> Read {
    match result {
        Ok(view) => match plan_of(view) {
            Ok(plan) => Read::Plan(Box::new(plan)),
            Err(_) => {
                alfonso_core::log_line!("settings: an unreadable waiting plan");
                Read::Failed(lifecycle::UNREADABLE.into())
            }
        },
        // Approved, undone or replaced between the two reads.
        Err(CallError::Module(body)) if body.code == "unknown_plan" => Read::Nothing,
        Err(error) => Read::Failed(said(&error)),
    }
}

pub(crate) fn take_news(data: &mut Data, news: lifecycle::News) {
    match news {
        lifecycle::News::Event(event) => match watch_of(*event) {
            Ok(Some(event)) => take_watch(data, event),
            Ok(None) => {}
            Err(error) => alfonso_core::log_line!("settings: an unreadable watch event: {error}"),
        },
        lifecycle::News::Failed(why) => {
            alfonso_core::log_line!("settings: the watch failed: {why}")
        }
        lifecycle::News::Disk(_) | lifecycle::News::HubCommands(_) | lifecycle::News::NotServed => {
        }
    }
}

/// Takes one event of the module list's watch, and reads the change again
/// when a row's waiting change appears, changes or clears, or on a resync.
pub(crate) fn take_watch(data: &mut Data, event: WatchEvent) {
    super::verification_words::notice(&mut data.verification_words, &event);
    let changed = match &event {
        WatchEvent::Change { module_id, .. } => Some(module_id.clone()),
        WatchEvent::Resync(_) => None,
    };
    let mut before = Vec::new();
    Shown::apply(&mut data.settings_waiting, |inbox| {
        if let Some(rows) = &inbox.rows {
            before.extend(waiting_digests(rows).map(str::to_owned));
        }
        let resync = matches!(event, WatchEvent::Resync(_));
        match (&mut inbox.rows, event) {
            (rows, WatchEvent::Resync(modules)) => *rows = Some(modules),
            (Some(rows), event) => {
                rows.apply(event);
            }
            // A change before the first resync has no rows to change.
            (None, WatchEvent::Change { .. }) => return false,
        }
        let rows = inbox
            .rows
            .as_ref()
            .map_or(&[][..], |rows| rows.modules.as_slice());
        inbox.waiting.take_rows(rows, resync)
    });
    if let Some(rows) = &Shown::peek(&data.settings_waiting).rows {
        data.approval_keys.observe_settings_watch(
            waiting_digests(rows).next().is_none(),
            |digest| {
                before.iter().any(|held| held == digest)
                    || waiting_digests(rows).any(|held| held == digest)
            },
        );
    }
    // Every change to a module's row is a settings change for the Safety
    // level page: it reads again, and its Undo checks the level is still
    // the newest change.
    super::settings_safety::settings_changed(data, changed.as_deref());
    // So does the Settings protection page, whose rows name what waits.
    super::settings_approval::read_again(data);
    // AI Model Routing's own page reads again for its own module.
    super::routing_page::settings_changed(data, changed.as_deref());
    // The side of a program run on this computer says whether a change to
    // the settings of such programs waits for the person.
    super::connections::add_server::stdio::side::settings_changed(data, changed.as_deref());
}

pub(crate) fn take_status_read(
    data: &mut Data,
    serial: u64,
    read: Read,
    no_card_code: Option<NoCardCode>,
) {
    Shown::apply(&mut data.settings_waiting, |inbox| {
        inbox
            .waiting
            .read_with_card_code(serial, read, no_card_code)
    });
}

#[cfg(test)]
tests_in! { settings:
    pub(crate) fn take_read(data: &mut Data, serial: u64, read: Read) {
        take_status_read(data, serial, read, None);
    }
}

pub(crate) fn take_capture(data: &mut Data, list: u64, read: Read) {
    Shown::apply(&mut data.settings_waiting, |inbox| {
        inbox.waiting.capture_answered(list, read)
    });
}

/// A project row can change without moving any of the user rows the inbox watches.
pub(super) fn project_watch(data: &mut Data, event: &WatchEvent) {
    if matches!(
        event,
        WatchEvent::Resync(_)
            | WatchEvent::Change {
                project_id: Some(_),
                ..
            }
    ) {
        Shown::apply(&mut data.settings_waiting, |inbox| inbox.waiting.recheck());
    }
}

pub(crate) fn take_answer(data: &mut Data, request: &rules::Request, answer: Answer) {
    Shown::apply(&mut data.settings_waiting, |inbox| {
        inbox.waiting.answered(request, answer);
        true
    });
}

/// Opens or closes the watch, starts the read that is due, and closes the
/// review in any window once nothing is left in it to review. Returns
/// whether a dialog closed.
pub(crate) fn poll(s: &mut App) -> bool {
    let wanted = wanted(s);
    Shown::quiet(&mut s.settings_waiting).poll(s.live.as_ref(), &mut s.data, wanted);
    let open = s.data.settings_waiting.waiting.review_open();
    let mut closed = false;
    for window in s.windows.ids() {
        if !open
            && matches!(
                s.windows.get(window).dialog.as_ref(),
                Some(crate::dialog::Dialog::SettingsChange)
            )
        {
            s.close_dialog(window);
            closed = true;
        }
    }
    closed
}

/// Re-reads the waiting change: one more reason to look again, which goes
/// through the one place every reason does.
pub(crate) fn recheck(s: &mut App) {
    let mut due = false;
    Shown::apply(&mut s.data.settings_waiting, |inbox| {
        due = inbox.waiting.recheck();
        due
    });
    if due {
        s.wake_for_poll();
    }
}

/// Only the press that opened or reopened a review starts its capture.
pub(crate) fn capture(s: &mut App, tx: &rune::Tx) -> bool {
    if !wanted(s)
        || !s.settings_waiting.linked(s.live.as_ref())
        || s.windows.get(tx.window_key()).gate.looks_only()
    {
        return false;
    }
    if let Some(list) = Shown::quiet(&mut s.data.settings_waiting)
        .waiting
        .begin_capture()
    {
        Shown::quiet(&mut s.settings_waiting).send(s.live.as_ref(), Request::Capture(list));
        return true;
    }
    false
}

/// A press of the review's Approve or Undo the changes: sends exactly the
/// operation the review shows, once, if the input gate lets this press
/// through.
pub(crate) fn press(s: &mut App, act: Act, control: &str, tx: &rune::Tx) {
    let Some(operation) = s.data.settings_waiting.waiting.operation(act) else {
        return;
    };
    if tx.key_repeat() || !s.settings_waiting.linked(s.live.as_ref()) || program_card_busy(s) {
        return;
    }
    if !s.allows(control, &operation, tx) {
        return;
    }
    let mut sent = None;
    let programs = s.data.settings_waiting.waiting.applies_programs();
    Shown::apply(&mut s.data.settings_waiting, |inbox| {
        sent = inbox.waiting.send(act, &operation);
        sent.is_some()
    });
    if let Some(request) = sent {
        let request = if programs {
            Request::ProgramWrite(request)
        } else {
            Request::Write(request)
        };
        Shown::quiet(&mut s.settings_waiting).send(s.live.as_ref(), request);
    }
}
