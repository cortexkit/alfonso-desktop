//! The receiving attempt belongs to the vault, not to the dialog that
//! asked for it. All windows share one view of the vault's report.

use std::time::Duration;

use alfonso_core::sign_ins::key_import::transfer::{self as rules, Face, Intent};
use alfonso_core::sign_ins::key_import::{Step, Target};
use alfonso_core::wire::recovery::transfer::{
    self as wire, Attempt, CancelRequest, Code, Failure, StartReply, State, Status, StatusRequest,
};
use alfonso_core::wire::recovery::{self as key, Failure as CallFailure};
use rune::Tx;
use subc_client_rs::CallError;

use super::driver::{self, Call, Purpose};
use crate::dialog::recovery_import as dialog;
use crate::shown::Shown;
use crate::state::App;

const INTERVAL_MS: i64 = 10_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CallFor {
    Latest(u64),
    Question(u64),
    KeyAfterLoss(u64),
    KeyAfterChange(u64),
    Start(u64),
    Cancel(u64),
}

impl CallFor {
    pub(super) fn read(self) -> bool {
        !matches!(self, Self::Start(_) | Self::Cancel(_))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Checking {
    Starting,
    NeedQuestion,
    QuestionOpen,
    QuestionEnded,
    ReadKey,
}

struct Pending {
    serial: u64,
    id: String,
    intent: Intent,
    checking: Checking,
}

struct Cancellation {
    serial: u64,
    request_id: String,
    read_back: bool,
}

#[derive(Default)]
pub(crate) struct Receiving {
    pub(crate) status: Option<Status>,
    pub(crate) result: Option<Face>,
    /// Only scenes and scripted tests can override the release switch.
    pub(crate) preview: Option<bool>,
    fresh: bool,
    start: Option<Pending>,
    cancel: Option<Cancellation>,
    reading: Option<CallFor>,
    serial: u64,
    next_at: i64,
    refreshed_key: Option<u64>,
    changed_connection: Option<String>,
}

impl Receiving {
    fn next_serial(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    pub(crate) fn checking(&self) -> bool {
        self.start.is_some() || self.refreshed_key.is_some()
    }

    pub(crate) fn cancelling(&self) -> bool {
        self.cancel.is_some()
    }

    pub(crate) fn attempt(&self) -> Option<&Attempt> {
        self.status.as_ref().and_then(rules::live)
    }

    pub(crate) fn chosen_offer(&self) -> Option<&wire::Offer> {
        self.start.as_ref().map(|start| &start.intent.offer)
    }

    pub(super) fn preview_status(&mut self, status: Status) {
        self.preview = Some(true);
        self.status = Some(status);
        self.fresh = true;
    }
}

fn held(s: &App) -> &Receiving {
    Shown::peek(&Shown::peek(&s.panes.sign_ins).recovery.transfer)
}

fn edit(s: &mut App, change: impl FnOnce(&mut Receiving) -> bool) {
    Shown::apply(
        &mut Shown::quiet(&mut s.panes.sign_ins).recovery.transfer,
        change,
    );
}

fn quiet(s: &mut App) -> &mut Receiving {
    Shown::quiet(&mut Shown::quiet(&mut s.panes.sign_ins).recovery.transfer)
}

pub(crate) fn enabled(s: &App) -> bool {
    let preview = s.panes.sign_ins.recovery.transfer.preview;
    if let Some(advertised) = preview {
        return advertised;
    }
    s.data
        .local_vault
        .transfers_recovery_key(super::super::route::open_link(s))
}

pub(crate) fn visible(s: &App) -> Option<&Receiving> {
    enabled(s).then(|| &*s.panes.sign_ins.recovery.transfer)
}

pub(crate) fn intent(s: &App, target: &Target, sender: &str) -> Option<Intent> {
    let state = visible(s)?;
    if state.checking() || !state.fresh {
        return None;
    }
    Intent::new(
        state.status.as_ref()?,
        s.panes.sign_ins.recovery.known.status.as_ref()?,
        target,
        sender,
    )
}

pub(crate) fn refresh(s: &mut App) {
    quiet(s).next_at = 0;
    s.wake_for_poll();
}

pub(crate) fn clear_result(s: &mut App) {
    edit(s, |held| held.result.take().is_some());
}

pub(super) fn link_changed(s: &mut App) {
    let state = quiet(s);
    state.reading = None;
    state.next_at = 0;
    let was_fresh = state.fresh;
    state.fresh = false;
    if let Some(start) = state.start.as_mut() {
        start.checking = Checking::NeedQuestion;
    }
    if let Some(cancel) = state.cancel.as_mut() {
        cancel.read_back = true;
    }
    if let Some(serial) = state.refreshed_key {
        refresh_key_notice(s, serial, None);
    }
    if was_fresh {
        edit(s, |_| true);
    }
}

pub(crate) fn start(s: &mut App, intent: Intent, id: String, tx: &mut Tx) {
    let request = intent.start(&id).request();
    let serial = quiet(s).next_serial();
    edit(s, |state| {
        state.result = None;
        state.reading = None;
        state.start = Some(Pending {
            serial,
            id,
            intent,
            checking: Checking::Starting,
        });
        true
    });
    send(s, request, CallFor::Start(serial), tx);
    tx.instant();
}

pub(crate) fn cancel_snapshot(s: &App) -> Option<(&str, &Attempt)> {
    let state = visible(s)?;
    let status = state.status.as_ref()?;
    if !state.fresh || state.cancelling() {
        return None;
    }
    let attempt = state
        .attempt()
        .filter(|attempt| rules::cancellable(attempt))?;
    Some((&status.boot_id, attempt))
}

pub(crate) fn cancel(s: &mut App, request_id: &str, tx: &mut Tx) {
    let serial = quiet(s).next_serial();
    edit(s, |state| {
        state.reading = None;
        state.cancel = Some(Cancellation {
            serial,
            request_id: request_id.into(),
            read_back: false,
        });
        true
    });
    send(
        s,
        CancelRequest { request_id }.request(),
        CallFor::Cancel(serial),
        tx,
    );
    tx.instant();
}

fn send(s: &mut App, request: alfonso_core::wire::Request, for_what: CallFor, tx: &mut Tx) {
    driver::send(s, Call::Vault(request), Purpose::Transfer(for_what), tx);
}

pub(super) fn poll(s: &mut App, showing: bool, opened: bool, tx: &mut Tx) {
    if !enabled(s) {
        if held(s).fresh {
            edit(s, |state| {
                state.fresh = false;
                state.next_at = 0;
                true
            });
        }
        return;
    }
    if !driver::can_send(s) {
        return;
    }
    let dialog_open = s
        .windows
        .ids()
        .into_iter()
        .any(|id| dialog::opened_in(s, id).is_some());
    let now = driver::now(s);
    let state = held(s);
    let due = opened || now >= state.next_at;
    let waiting = state.attempt().is_some() && showing;
    let lost = state
        .start
        .as_ref()
        .is_some_and(|start| start.checking != Checking::Starting);
    if state.reading.is_some()
        || state.refreshed_key.is_some()
        || !due
        || state
            .cancel
            .as_ref()
            .is_some_and(|cancel| !cancel.read_back)
        || !(dialog_open
            || waiting
            || lost
            || state.cancel.is_some()
            || (showing && (opened || !state.fresh)))
    {
        return;
    }
    let state = quiet(s);
    let (request, for_what) = match &state.start {
        Some(start) if start.checking == Checking::NeedQuestion => (
            StatusRequest::Question(&start.id).request(),
            CallFor::Question(start.serial),
        ),
        Some(start) if start.checking == Checking::ReadKey => {
            (key::status_request(), CallFor::KeyAfterLoss(start.serial))
        }
        _ => (
            StatusRequest::Latest.request(),
            CallFor::Latest(state.next_serial()),
        ),
    };
    state.reading = Some(for_what);
    state.next_at = now.saturating_add(INTERVAL_MS);
    if let Some(live) = s.live.as_ref() {
        let wake = live.poll_waker();
        live.launch(async move {
            tokio::time::sleep(Duration::from_millis(INTERVAL_MS as u64)).await;
            wake();
        });
    }
    send(s, request, for_what, tx);
}

pub(super) fn receive(
    s: &mut App,
    for_what: CallFor,
    reply: Result<Vec<u8>, CallError>,
    tx: &mut Tx,
) {
    let bytes = reply.as_deref();
    if held(s).reading == Some(for_what) {
        quiet(s).reading = None;
    } else if matches!(
        for_what,
        CallFor::Latest(_) | CallFor::Question(_) | CallFor::KeyAfterLoss(_)
    ) {
        return;
    }
    match for_what {
        CallFor::Latest(_) => {
            match wire::decode_status(bytes) {
                Ok(status) => latest(s, status, tx),
                // A failed read does not prove that the offer disappeared.
                // Keep showing it, but wait for an answer before using it.
                Err(_) => edit(s, |state| std::mem::take(&mut state.fresh)),
            }
        }
        CallFor::Question(serial) => {
            let Some(start) = quiet(s)
                .start
                .as_mut()
                .filter(|start| start.serial == serial)
            else {
                return;
            };
            start.checking = match wire::decode_question(bytes) {
                Ok(answer) if answer.boot_id == start.intent.boot_id && answer.question => {
                    Checking::QuestionOpen
                }
                Ok(_) => Checking::QuestionEnded,
                Err(Failure::Refused(refusal)) if refusal.code == Code::RequestUnknown => {
                    Checking::QuestionEnded
                }
                Err(_) => return,
            };
            refresh(s);
        }
        CallFor::KeyAfterLoss(serial) => {
            let Some(start) = held(s)
                .start
                .as_ref()
                .filter(|start| start.serial == serial)
            else {
                return;
            };
            let answer = key::decode_status(bytes);
            let kept = answer.as_ref().is_ok_and(|status| {
                !status.recovery_change_pending
                    && !status.recovery_key_unreadable
                    && status.recovery_key_id.as_ref() == Some(&start.intent.offer.recovery_key_id)
            });
            driver::known(s, answer);
            finish_start(
                s,
                if kept {
                    Face::Done
                } else {
                    Face::Choose(Some(rules::TEMPORARY.into()))
                },
            );
        }
        CallFor::KeyAfterChange(serial) => {
            refresh_key_notice(s, serial, Some(key::decode_status(bytes)))
        }
        CallFor::Start(serial) => started(s, serial, wire::decode_start(bytes), tx),
        CallFor::Cancel(serial) => cancelled(s, serial, wire::decode_cancel(bytes), tx),
    }
}

fn latest(s: &mut App, status: Status, tx: &mut Tx) {
    let state = held(s);
    let prior = state.status.as_ref();
    let new_boot = prior.is_some_and(|prior| prior.boot_id != status.boot_id);
    let resumed = rules::restarted_face(&status).filter(|_| {
        prior.and_then(|prior| prior.progress.as_ref()) != status.progress.as_ref() || new_boot
    });
    let followed = state.attempt().is_some_and(|previous| {
        status
            .transfer
            .as_ref()
            .is_some_and(|attempt| attempt.request_id == previous.request_id)
    });
    let recovered = state.start.as_ref().is_some_and(|start| {
        !matches!(start.checking, Checking::Starting | Checking::QuestionOpen)
            && start.intent.boot_id == status.boot_id
            && status.transfer.as_ref().is_some_and(|attempt| {
                start.intent.prior_attempt.as_ref() != Some(&attempt.request_id)
                    && start.intent.matches(attempt)
            })
    });
    let mut end = resumed;
    if (followed || recovered)
        && let Some(attempt) = &status.transfer
        && !rules::active(attempt)
    {
        end = Some(attempt_outcome(s, attempt));
    }
    edit(s, move |state| {
        let changed = !state.fresh || state.status.as_ref() != Some(&status);
        state.fresh = true;
        if changed {
            state.status = Some(status);
        }
        let cancelling = state.cancel.as_ref().is_some_and(|cancel| cancel.read_back);
        if cancelling {
            state.cancel = None;
        }
        changed || cancelling
    });
    if recovered || (new_boot && end.is_some()) {
        edit(s, |state| state.start.take().is_some());
    }
    if let Some(end) = end {
        show_result(s, end);
        if matches!(held(s).result, Some(Face::Unfinished)) || followed || recovered {
            driver::read(s, tx);
        }
    }
    let Some(start) = quiet(s).start.as_mut() else {
        return;
    };
    match (new_boot, start.checking) {
        (true, _) | (false, Checking::QuestionEnded) => {
            start.checking = Checking::ReadKey;
            refresh(s);
        }
        (false, Checking::QuestionOpen) => {
            // Ask again on the next timed read while the local check is open.
            start.checking = Checking::NeedQuestion;
        }
        _ => {}
    }
}

fn started(s: &mut App, serial: u64, reply: Result<StartReply, Failure>, tx: &mut Tx) {
    let Some(start) = held(s)
        .start
        .as_ref()
        .filter(|start| start.serial == serial && start.checking == Checking::Starting)
    else {
        return;
    };
    match reply {
        Ok(StartReply::AlreadyKept { recovery_key_id })
            if recovery_key_id == start.intent.offer.recovery_key_id =>
        {
            quiet(s).changed_connection = None;
            finish_start(s, Face::Done);
            driver::read(s, tx);
        }
        Ok(StartReply::Started { transfer }) if start.intent.matches(&transfer) => {
            edit(s, |state| state.start.take().is_some());
            update_attempt(s, *transfer, tx);
        }
        Err(Failure::Refused(refusal)) => {
            let name = start.intent.offer.sender.name.clone();
            let computer = start.intent.offer.sender.computer.clone();
            let repeated = repeated(s, &refusal.code, &computer);
            if rules::refresh_key(&refusal.code) {
                edit(s, |state| {
                    state.start = None;
                    state.refreshed_key = Some(serial);
                    true
                });
                send(
                    s,
                    key::status_request(),
                    CallFor::KeyAfterChange(serial),
                    tx,
                );
            } else {
                finish_start(s, rules::refusal_face(&refusal, &name, repeated));
            }
        }
        Err(Failure::Call(CallFailure::NotSent | CallFailure::Route(_))) => {
            quiet(s).changed_connection = None;
            finish_start(s, Face::Choose(Some(rules::TEMPORARY.into())));
        }
        _ => {
            if let Some(start) = quiet(s).start.as_mut() {
                start.checking = Checking::NeedQuestion;
            }
        }
    }
    refresh(s);
}

fn cancelled(s: &mut App, serial: u64, reply: Result<wire::CancelReply, Failure>, tx: &mut Tx) {
    let Some(cancel) = held(s)
        .cancel
        .as_ref()
        .filter(|cancel| cancel.serial == serial)
    else {
        return;
    };
    if let Ok(mut answer) = reply
        && answer.transfer.request_id == cancel.request_id
    {
        match answer.result {
            wire::CancelResult::Committing => {
                answer.transfer.state = State::Committing;
                answer.transfer.reason = None;
            }
            wire::CancelResult::Cancelling => {
                answer.transfer.reason = Some(Code::CancelUnconfirmed)
            }
            wire::CancelResult::Cancelled | wire::CancelResult::AlreadyFinal => {}
            wire::CancelResult::Unknown(_) => {
                if let Some(cancel) = quiet(s).cancel.as_mut() {
                    cancel.read_back = true;
                }
                refresh(s);
                return;
            }
        }
        edit(s, |state| state.cancel.take().is_some());
        update_attempt(s, answer.transfer, tx);
    } else if let Some(cancel) = quiet(s).cancel.as_mut() {
        // A refusal or a missing reply doesn't prove that the request ended.
        cancel.read_back = true;
    }
    refresh(s);
}

fn refresh_key_notice(s: &mut App, serial: u64, answer: Option<Result<key::Status, CallFailure>>) {
    if held(s).refreshed_key != Some(serial) {
        return;
    }
    edit(s, |state| state.refreshed_key.take().is_some());
    if let Some(answer) = answer {
        driver::known(s, answer);
    }
    show_result(s, Face::Choose(Some(rules::KEY_CHANGED.into())));
}

fn repeated(s: &mut App, code: &Code, computer: &str) -> bool {
    let state = quiet(s);
    let previous = state.changed_connection.take();
    if rules::connection_changed(code) {
        state.changed_connection = Some(computer.into());
        previous.as_deref() == Some(computer)
    } else {
        false
    }
}

fn attempt_outcome(s: &mut App, attempt: &Attempt) -> Face {
    let repeated = if let Some(code) = &attempt.reason {
        repeated(s, code, &attempt.sender.computer)
    } else {
        quiet(s).changed_connection = None;
        false
    };
    rules::attempt_face(attempt, repeated)
}

fn update_attempt(s: &mut App, transfer: Attempt, tx: &mut Tx) {
    let result = (!rules::active(&transfer)).then(|| attempt_outcome(s, &transfer));
    edit(s, move |state| {
        let Some(status) = state.status.as_mut() else {
            return false;
        };
        if status.transfer.as_ref() == Some(&transfer) {
            return false;
        }
        status.transfer = Some(transfer);
        true
    });
    if let Some(result) = result {
        show_result(s, result);
        driver::read(s, tx);
    }
    refresh(s);
}

fn finish_start(s: &mut App, face: Face) {
    edit(s, |state| state.start.take().is_some());
    show_result(s, face);
}

fn show_result(s: &mut App, face: Face) {
    if face == Face::Done {
        for id in s.windows.ids() {
            if dialog::opened_in(s, id)
                .is_some_and(|opened| matches!(opened.step, Step::Choose { .. }))
                && let Some(opened) = dialog::opened_mut(s, id)
            {
                opened.step = Step::Done;
            }
        }
        return;
    }
    edit(s, |state| {
        let result = Some(face);
        if state.result == result {
            return false;
        }
        state.result = result;
        true
    });
}
