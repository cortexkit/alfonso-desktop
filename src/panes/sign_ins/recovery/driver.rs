//! Runs the recovery key's calls and hands each answer to the page or to
//! the dialog in the window that made it. A change goes out only from a
//! press the input gate let through (in [`crate::dialog::recovery_key`]),
//! once; nothing here sends a change again on its own. The reads that
//! follow a restart are reads: they ask, they change nothing.
//!
//! A passkey file's calls run here too ([`crate::dialog::passkey_file`]):
//! Continue's one press sends the vault's prepare, its answer opens the
//! system's passkey window, and that window's answer sends the one seal of
//! that request, but only while the same dialog waits for it on the same
//! page. The import of the other computers' key runs here as well, its own
//! steps in [`super::import`].

use std::path::PathBuf;
use std::time::Duration;

use alfonso_core::panes::backup::recovery::{
    LockNotice, LockQuestion, lock_notice, lock_operation, lock_question,
};
use alfonso_core::sign_ins::passkey_file::{self as passkey_rules, Ask, Made};
use alfonso_core::sign_ins::recovery::{self as rules, Step};
use alfonso_core::sign_ins::state::WriteBody;
use alfonso_core::wire::login::create::KeyRequest;
use alfonso_core::wire::recovery::passkey as passkey_wire;
use alfonso_core::wire::recovery::{self as wire, Failure, Status, VAULT};
use alfonso_core::wire::{self as core_wire, Request};
use rune::Tx;
use subc_client_rs::{CallError, CallOptions};
use tokio::sync::mpsc;

use crate::dialog::recovery_one_key::{self, Asked};
use crate::dialog::{Dialog, passkey_file, recovery_choice, recovery_import, recovery_key};
use crate::shown::Shown;
use crate::state::{App, WindowId};
use crate::views::Component;

/// What goes out.
pub(crate) enum Call {
    /// A request on the vault's route.
    Vault(Request),
    /// A request on the vault's route whose body holds a secret and erases
    /// itself: a passkey file's seal.
    Secret(KeyRequest),
    /// The daemon restarts the vault.
    Restart,
}

/// What an answer is for, and the window whose dialog made the call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// The page's own read of the key's state.
    Status,
    Prepare(WindowId),
    /// "I've written them down", sent at `sent_at_ms` by this computer's
    /// clock.
    Confirm {
        window: WindowId,
        sent_at_ms: i64,
    },
    LockConfirm,
    Discard(WindowId),
    Restart(WindowId),
    /// A read while the vault restarts, with how many more may follow.
    Settle {
        window: WindowId,
        left: u32,
    },
    /// A passkey file's prepare, from Continue in the dialog in `window`.
    /// Each passkey file and import answer also carries the number
    /// [`next_attempt`] gave the press that started it, which the dialog
    /// keeps: an answer for an earlier press, or for the dialog as it was
    /// before it was closed and opened again, changes nothing in it.
    PasskeyPrepare(WindowId, u64),
    /// The system's passkey window's answer.
    Passkey(WindowId, u64),
    /// A passkey file's seal.
    PasskeySeal(WindowId, u64),
    /// Taking the other computers' recovery key, from Continue in the
    /// dialog in `window` ([`crate::dialog::recovery_import`]).
    Import(WindowId, u64),
    /// The system's passkey window's answer, opening a passkey file for
    /// that import.
    ImportPasskey(WindowId, u64),
    /// A read of the key's state after the import's answer was lost, which
    /// tells whether the vault took the key.
    ImportCheck(WindowId, u64),
    Transfer(super::transfer::CallFor),
    Choice(WindowId, u64, recovery_choice::Reply),
}

/// An answer, as it came back.
pub(crate) enum Answer {
    /// The vault's reply, as its bytes.
    Vault(Result<Vec<u8>, CallError>),
    /// Whether the daemon restarted the vault.
    Restarted(Result<bool, CallError>),
    /// What the system's passkey window answered.
    Passkey(Made),
}

type Inbox = (
    mpsc::UnboundedSender<(Purpose, Answer)>,
    mpsc::UnboundedReceiver<(Purpose, Answer)>,
);

#[derive(Default)]
pub(crate) struct Driver {
    epoch: Option<u64>,
    inbox: Option<Inbox>,
    /// Whether a window showed the page at the last poll.
    showing: bool,
    /// The last model minute when Backup & Restore wanted a comparison.
    backup_minute: Option<i64>,
    /// A read of the key's state is on its way…
    pub(crate) reading: bool,
    /// An import or another change answered while that read was on its way.
    superseded: bool,
    /// …and another is due once it answers, because something changed
    /// after it went.
    again: bool,
    /// Keep the question still until a status requested after the write answers.
    lock_refresh: Option<LockRefresh>,
    #[cfg(feature = "test-support")]
    pub(crate) hold_status: bool,
    #[cfg(feature = "test-support")]
    pub(crate) held_lock_calls: Vec<Request>,
    /// Distinguishes replies for a closed dialog or an earlier try.
    choice_attempt: u64,
    check_until_ms: Option<i64>,
    /// Plays a call back in tests instead of sending it.
    #[cfg(test)]
    pub(crate) run: Option<fn(&mut App, Call, Purpose, &mut Tx)>,
    /// This computer's clock, as a test sets it.
    #[cfg(test)]
    pub(crate) test_now: Option<i64>,
    /// The daemon connection a test that plays calls back stands for, in
    /// place of the one numbered 0: another number is a fresh connection,
    /// and `Some(None)` no daemon at all.
    #[cfg(test)]
    pub(crate) test_epoch: Option<Option<u64>>,
    /// The files a test's Show in folder asked to show, instead of the
    /// system's file browser.
    #[cfg(test)]
    pub(crate) revealed: Vec<PathBuf>,
}

pub(crate) struct LockPress {
    pub(crate) question: LockQuestion,
    window: WindowId,
    departures: u64,
}

enum LockRefresh {
    Quiet,
    Notice(LockNotice),
}

/// The vault's connection as the page uses it, or none while there is no
/// daemon. A test that plays calls back has one of its own.
fn epoch(s: &App) -> Option<u64> {
    #[cfg(feature = "test-support")]
    if Shown::peek(&s.panes.sign_ins).recovery.driver.hold_status {
        return Some(0);
    }
    #[cfg(test)]
    {
        let driver = &Shown::peek(&s.panes.sign_ins).recovery.driver;
        if driver.run.is_some() {
            return driver.test_epoch.unwrap_or(Some(0));
        }
    }
    super::super::route::consumer(s).map(|(_, epoch)| epoch)
}

/// Whether a call can go now, so a press doesn't wait on one that can't.
pub(crate) fn can_send(s: &App) -> bool {
    let driver = &Shown::peek(&s.panes.sign_ins).recovery.driver;
    driver.epoch.is_some() && driver.epoch == epoch(s)
}

pub(crate) fn next_attempt(s: &mut App) -> u64 {
    let driver = &mut Shown::quiet(&mut s.panes.sign_ins).recovery.driver;
    driver.choice_attempt += 1;
    driver.choice_attempt
}

/// A backoff blocks a fresh computer check, not saving, going back or
/// closing the dialog. The press tests the actual deadline as well.
pub(crate) fn check_ready(s: &App, now_ms: i64) -> bool {
    Shown::peek(&s.panes.sign_ins)
        .recovery
        .driver
        .check_until_ms
        .is_none_or(|until| now_ms >= until)
}

pub(crate) fn shown_now(s: &App) -> i64 {
    #[cfg(test)]
    if let Some(now) = Shown::peek(&s.panes.sign_ins).recovery.driver.test_now {
        return now;
    }
    s.model.now
}

pub(crate) fn check_notice(s: &mut App, failure: &Failure, outcome: &str) -> Option<String> {
    let refusal = failure.computer_check()?;
    if let Some(until) = refusal.retry_at_ms(now(s)) {
        let driver = &mut Shown::quiet(&mut s.panes.sign_ins).recovery.driver;
        driver.check_until_ms = driver.check_until_ms.max(Some(until));
    }
    let line = alfonso_core::vault_view::confirmation_check_words(&refusal)?;
    Some(format!("{line} {outcome}"))
}

/// This computer's clock, read when "I've written them down" goes and when
/// a passkey file's request and passkey come back.
pub(crate) fn now(s: &App) -> i64 {
    #[cfg(test)]
    if let Some(now) = Shown::peek(&s.panes.sign_ins).recovery.driver.test_now {
        return now;
    }
    let _ = s;
    crate::state::now_ms()
}

fn backup_needs_key(s: &App) -> bool {
    s.data.backup.overview.as_ref().is_some_and(|overview| {
        overview.recovery_key.as_ref().is_some_and(|key| key.set)
            && s.windows.ids().into_iter().any(|window| {
                s.shown_panes(window)
                    .iter()
                    .any(|(_, component)| *component == Component::Backup)
            })
    })
}

/// Reads the key's state when the page opens or the daemon's connection
/// opens again, and takes the answers that came back. Backup also rereads on
/// the model's existing minute tick so it can see a key installed outside
/// Alfonso, without opening a second reader or starting a timer of its own.
pub(crate) fn poll(s: &mut App, showing: bool, tx: &mut Tx) -> bool {
    let epoch = epoch(s);
    let backup = backup_needs_key(s);
    let backup_minute = backup.then(|| shown_now(s).div_euclid(60_000));
    let driver = &Shown::peek(&s.panes.sign_ins).recovery.driver;
    let opened = showing && !driver.showing;
    let backup_due = backup && driver.backup_minute != backup_minute;
    let reconnected = driver.epoch != epoch;
    let disconnected = reconnected && driver.epoch.is_some();
    if driver.showing != showing || driver.backup_minute != backup_minute || reconnected {
        let driver = &mut Shown::quiet(&mut s.panes.sign_ins).recovery.driver;
        driver.showing = showing;
        driver.backup_minute = backup_minute;
        if reconnected {
            driver.epoch = epoch;
            driver.inbox = None;
            driver.reading = false;
            driver.superseded = false;
            driver.again = false;
            driver.lock_refresh = None;
        }
    }
    let mut changed = recovery_choice::update(s, disconnected);
    changed |= crate::dialog::recovery_manage::update(s);
    changed |= recovery_one_key::update(s);
    let mut refresh_page =
        (opened || backup_due || (showing || backup) && reconnected) && epoch.is_some();
    if disconnected {
        changed |= stop_confirming_lock(s);
        changed |= link_lost(s, epoch.is_some(), &mut refresh_page, tx);
        if backup && epoch.is_none() {
            known(s, Err(Failure::NotSent));
        }
    }
    if reconnected {
        super::transfer::link_changed(s);
    }
    // An import check also refreshes the page. A separate read could arrive
    // later and replace the status that just settled the import.
    if refresh_page {
        read(s, tx);
    }
    let now = shown_now(s);
    for window in s.windows.ids() {
        changed |= recovery_key::expire_create(s, window, now);
    }
    while let Some((purpose, answer)) = Shown::quiet(&mut s.panes.sign_ins)
        .recovery
        .driver
        .inbox
        .as_mut()
        .and_then(|(_, inbox)| inbox.try_recv().ok())
    {
        receive(s, purpose, answer, tx);
        changed |= !matches!(purpose, Purpose::Transfer(_));
    }
    super::transfer::poll(s, showing, opened || reconnected, tx);
    changed
}

/// Stop waiting for replies on the old connection. If a replacement is
/// already available, check any pending import on it. Returns whether a
/// dialog changed.
fn link_lost(s: &mut App, linked: bool, refresh_page: &mut bool, tx: &mut Tx) -> bool {
    let now = now(s);
    let mut changed = false;
    for window in s.windows.ids() {
        changed |= recovery_key::link_lost(s, window);
        if let Some(opened) = passkey_file::opened_mut(s, window) {
            changed |= opened.step.busy();
            opened.step.link_lost(now);
            continue;
        }
        let Some(opened) = recovery_import::opened_mut(s, window) else {
            continue;
        };
        let was_busy = opened.step.busy();
        if !opened.step.link_lost() {
            changed |= was_busy != opened.step.busy();
            continue;
        }
        changed = true;
        if !linked {
            opened.step.status_read(&opened.target, None);
            continue;
        }
        let purpose = Purpose::ImportCheck(window, opened.attempt);
        send(s, Call::Vault(wire::status_request()), purpose, tx);
        *refresh_page = false;
    }
    changed
}

/// Reads the key's state, or asks for another read once the one on its
/// way answers.
pub(crate) fn read(s: &mut App, tx: &mut Tx) {
    let driver = &mut Shown::quiet(&mut s.panes.sign_ins).recovery.driver;
    if driver.reading {
        driver.again = true;
        return;
    }
    send(s, Call::Vault(wire::status_request()), Purpose::Status, tx);
}

pub(crate) fn confirm_lock(s: &mut App, drawn: &LockQuestion, control: &str, tx: &mut Tx) {
    if Shown::peek(&s.panes.sign_ins)
        .recovery
        .lock_confirming
        .is_some()
        || !can_send(s)
    {
        return;
    }
    let Some(operation) = lock_operation(crate::area::vault_recovery(s), drawn) else {
        return;
    };
    if !s.allows(control, &operation, tx) {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let state = s.windows.get_mut(window);
    let departures = state.departures();
    state.clear_vault_lock_notice();
    s.panes.sign_ins.recovery.lock_confirming = Some(LockPress {
        question: drawn.clone(),
        window,
        departures,
    });
    send(
        s,
        Call::Vault(wire::lock_confirm_request(&drawn.pair)),
        Purpose::LockConfirm,
        tx,
    );
}

fn stop_confirming_lock(s: &mut App) -> bool {
    if Shown::peek(&s.panes.sign_ins)
        .recovery
        .lock_confirming
        .is_none()
    {
        return false;
    }
    s.panes.sign_ins.recovery.lock_confirming = None;
    true
}

fn finish_lock_read(s: &mut App, refresh: LockRefresh) {
    if let LockRefresh::Notice(notice) = refresh
        && let Some(press) = Shown::peek(&s.panes.sign_ins)
            .recovery
            .lock_confirming
            .as_ref()
        && s.windows.has(press.window)
        && s.windows.get(press.window).departures() == press.departures
        && lock_question(crate::area::vault_recovery(s)).as_ref() == Some(&press.question)
    {
        *s.windows.get_mut(press.window).vault_lock_notice = Some((press.question.clone(), notice));
    }
    stop_confirming_lock(s);
}

/// Takes one answer.
pub(crate) fn receive(s: &mut App, purpose: Purpose, answer: Answer, tx: &mut Tx) {
    let vault = |answer| match answer {
        Answer::Vault(reply) => reply,
        Answer::Restarted(_) | Answer::Passkey(_) => {
            unreachable!("only the daemon or the passkey window answer otherwise")
        }
    };
    match purpose {
        Purpose::Transfer(for_what) => super::transfer::receive(s, for_what, vault(answer), tx),
        Purpose::Status => {
            let driver = &mut Shown::quiet(&mut s.panes.sign_ins).recovery.driver;
            driver.reading = false;
            let superseded = std::mem::take(&mut driver.superseded);
            let again =
                std::mem::take(&mut driver.again) || (superseded && driver.lock_refresh.is_some());
            if !superseded {
                let lock_refresh = std::mem::take(&mut driver.lock_refresh);
                let reply = vault(answer);
                known(s, wire::decode_status(reply.as_deref()));
                if let Some(refresh) = lock_refresh {
                    finish_lock_read(s, refresh);
                }
            }
            if again {
                read(s, tx);
            }
        }
        Purpose::LockConfirm => {
            let reply = vault(answer);
            let result = wire::decode_lock_confirm(reply.as_deref());
            log_failure(
                "open this backup with the account’s key",
                result.as_ref().err(),
            );
            if alfonso_core::panes::backup::recovery::lock_read_after(&result) {
                let driver = &mut Shown::quiet(&mut s.panes.sign_ins).recovery.driver;
                driver.lock_refresh = Some(
                    result
                        .as_ref()
                        .err()
                        .and_then(lock_notice)
                        .map_or(LockRefresh::Quiet, LockRefresh::Notice),
                );
                // A read already in flight can predate the vault's decision.
                driver.superseded |= driver.reading;
                read(s, tx);
            } else {
                stop_confirming_lock(s);
            }
        }
        Purpose::Prepare(window) => {
            let prepared = wire::decode_prepare(vault(answer));
            log_failure("prepare", prepared.as_ref().err());
            if let Some(failure) = prepared.as_ref().err()
                && let Some(line) = check_notice(s, failure, "Nothing changed.")
            {
                recovery_key::check_line(s, window, line);
            }
            let waiting = match step_mut(s, window) {
                Some(Step::Intro {
                    intent,
                    checking: true,
                    ..
                }) => Some(*intent),
                _ => None,
            };
            if let (Some(intent), Ok(key)) = (waiting, &prepared)
                && let Some(target) = recovery_one_key::offered(s, Some(key))
            {
                let asked = Asked::Prepared {
                    intent,
                    way: None,
                    key: prepared.ok(),
                };
                recovery_one_key::open(s, window, target, asked);
                read(s, tx);
                return;
            }
            let words = step_mut(s, window).and_then(|step| step.prepared(prepared));
            if let Some(words) = words {
                // The words are kept only while the dialog shows them, and
                // never in a cell: the dialog's step just changed, which
                // draws them.
                s.windows.get_mut(window).recovery_words = Some(words);
            }
            read(s, tx);
        }
        Purpose::Confirm { window, sent_at_ms } => {
            let reply = vault(answer);
            let kept = wire::decode_confirm(reply.as_deref());
            log_failure("confirm", kept.as_ref().err());
            if let Some(step) = step_mut(s, window) {
                step.confirmed(kept, sent_at_ms);
            }
            wipe_unless_shown(s, window);
            read(s, tx);
        }
        Purpose::Discard(window) => {
            let reply = vault(answer);
            let after = wire::decode_discard(reply.as_deref());
            log_failure("discard", after.as_ref().err());
            if let Some(failure) = after.as_ref().err()
                && let Some(line) = check_notice(s, failure, "Nothing changed.")
            {
                recovery_key::check_line(s, window, line);
            }
            if let Ok(status) = &after {
                known(s, Ok(status.clone()));
            }
            if let Some(step) = step_mut(s, window) {
                step.discarded(after);
            }
            read(s, tx);
        }
        Purpose::Restart(window) => {
            let restarted = match answer {
                Answer::Restarted(reply) => reply,
                Answer::Vault(_) | Answer::Passkey(_) => {
                    unreachable!("the daemon answers a restart")
                }
            };
            match restarted {
                Ok(true) => settle_read(s, window, rules::SETTLE_READS, tx),
                Ok(false) => {
                    alfonso_core::log_line!("vault: the daemon didn't restart {VAULT}");
                    if let Some(step) = step_mut(s, window) {
                        step.restart_failed();
                    }
                }
                Err(error) => {
                    alfonso_core::log_line!("vault: restarting {VAULT} failed: {error}");
                    if let Some(step) = step_mut(s, window) {
                        step.restart_failed();
                    }
                }
            }
        }
        Purpose::Settle { window, left } => {
            let reply = vault(answer);
            let status = wire::decode_status(reply.as_deref());
            if let Ok(status) = &status {
                known(s, Ok(status.clone()));
            }
            let waits = settling(s, window, status.as_ref().ok());
            if waits {
                if left > 0 {
                    settle_read(s, window, left - 1, tx);
                } else if let Some(step) = step_mut(s, window) {
                    step.settling(None);
                }
            }
            wipe_unless_shown(s, window);
        }
        Purpose::PasskeyPrepare(window, attempt) => {
            let prepared = passkey_wire::decode_prepare(vault(answer).as_deref());
            log_failure("passkey file prepare", prepared.as_ref().err());
            passkey_prepared(s, window, attempt, prepared);
        }
        Purpose::Passkey(window, attempt) => {
            let Answer::Passkey(made) = answer else {
                unreachable!("the passkey window answers for itself");
            };
            passkey_made(s, window, attempt, made, tx);
        }
        Purpose::PasskeySeal(window, attempt) => {
            let sealed = passkey_wire::decode_seal_body(vault(answer));
            log_failure("passkey file seal", sealed.as_ref().err());
            let line = sealed
                .as_ref()
                .err()
                .and_then(|failure| check_notice(s, failure, "No file was made."));
            let now = now(s);
            if let Some(opened) = passkey_dialog(s, window, attempt) {
                opened.check_line = line;
                if let Some(file) = opened.step.sealed(sealed, now) {
                    opened.file = Some(file);
                }
            }
            // The vault records the file it made, which the strip shows.
            read(s, tx);
        }
        Purpose::Import(window, attempt) => {
            let reply = vault(answer);
            super::import::answered(s, window, attempt, reply.as_deref(), tx);
        }
        Purpose::ImportPasskey(window, attempt) => {
            let Answer::Passkey(made) = answer else {
                unreachable!("the passkey window answers for itself");
            };
            super::import::passkey_answered(s, window, attempt, made, tx);
        }
        Purpose::ImportCheck(window, attempt) => {
            let reply = vault(answer);
            super::import::checked(s, window, attempt, reply.as_deref());
        }
        Purpose::Choice(window, attempt, reply) => {
            recovery_choice::take_reply(s, window, attempt, reply, answer, tx);
        }
    }
}

/// The passkey file dialog in `window`, if that window still shows it and
/// the dialog still waits on the press numbered `attempt`.
fn passkey_dialog(
    s: &mut App,
    window: WindowId,
    attempt: u64,
) -> Option<&mut passkey_file::Opened> {
    if !s.windows.has(window) {
        return None;
    }
    passkey_file::opened_mut(s, window).filter(|opened| opened.attempt == attempt)
}

/// The vault's answer to a passkey file's Continue: a prepared request
/// opens the system's passkey window.
fn passkey_prepared(
    s: &mut App,
    window: WindowId,
    attempt: u64,
    prepared: Result<passkey_wire::Prepared, Failure>,
) {
    let now = now(s);
    let handle = passkey_rules::user_handle();
    let Some(opened) = passkey_dialog(s, window, attempt) else {
        return;
    };
    let ask = match handle {
        Ok(handle) => opened.step.prepared(prepared, now, handle),
        Err(error) => {
            // Without the system's random bytes no passkey is asked for: the
            // request is taken and set aside at once, as a failed window.
            alfonso_core::log_line!("passkey file: no user handle: {error}");
            let reason = Made::Failed("no random user handle".into());
            if opened.step.prepared(prepared, now, [0; 32]).is_some() {
                opened.step.passkey_made(reason, now);
            }
            None
        }
    };
    if let Some(ask) = ask {
        make_passkey(s, ask, Purpose::Passkey(window, attempt));
    }
}

/// Opens the system's passkey window for `ask`. Its one answer comes back
/// through the page's inbox, whichever thread it comes from.
pub(crate) fn make_passkey(s: &mut App, ask: Ask, purpose: Purpose) {
    let system = Shown::peek(&s.panes.sign_ins).recovery.passkey.clone();
    let answer = passkey_answer(s, purpose);
    system.make(ask, answer);
}

/// Where the system's passkey window's one answer goes: into the page's
/// inbox for `purpose`, waking the app's poll to take it.
pub(super) fn passkey_answer(s: &mut App, purpose: Purpose) -> crate::system_passkey::Answer {
    let wake = s.poll_waker();
    let out = Shown::quiet(&mut s.panes.sign_ins)
        .recovery
        .driver
        .inbox
        .get_or_insert_with(mpsc::unbounded_channel)
        .0
        .clone();
    Box::new(move |made| {
        if out.send((purpose, Answer::Passkey(made))).is_ok()
            && let Some(wake) = wake
        {
            wake();
        }
    })
}

/// The passkey window's answer: a passkey made in time sends the one seal
/// of its request. When the dialog has closed, waits on a later press, or
/// the window shows another page, nothing is sent, and the passkey's answer
/// is wiped with `made`.
fn passkey_made(s: &mut App, window: WindowId, attempt: u64, made: Made, tx: &mut Tx) {
    let now = now(s);
    let view = s.windows.has(window).then(|| s.view_of(window).id.clone());
    let Some(opened) = passkey_dialog(s, window, attempt) else {
        return;
    };
    if opened.view != view {
        alfonso_core::log_line!(
            "passkey file: the window showed another page, so no file was sealed"
        );
        if matches!(opened.step, passkey_rules::Step::Passkey { .. }) {
            opened.step = passkey_rules::Step::intro();
        }
        return;
    }
    let Some(seal) = opened.step.passkey_made(made, now) else {
        return;
    };
    let request =
        passkey_wire::seal_request(&seal.request_id, &seal.credential_id, &seal.prf_output);
    drop(seal);
    send(
        s,
        Call::Secret(request),
        Purpose::PasskeySeal(window, attempt),
        tx,
    );
}

/// Shows the saved passkey file `path` in the system's file browser. A
/// window that only looks shows nothing.
pub(crate) fn reveal(s: &mut App, window: WindowId, path: PathBuf) {
    if s.windows.get(window).gate.looks_only() {
        return;
    }
    #[cfg(test)]
    if Shown::peek(&s.panes.sign_ins).recovery.driver.run.is_some()
        && s.open_failures.test_opener.is_none()
    {
        Shown::quiet(&mut s.panes.sign_ins)
            .recovery
            .driver
            .revealed
            .push(path);
        return;
    }
    let target = match &*s.windows.get(window).dialog {
        Some(Dialog::PasskeyFile(_)) => crate::ui::open_failure::Target::PasskeyFile,
        Some(Dialog::RecoveryChoice(_)) => crate::ui::open_failure::Target::RecoveryChoice,
        _ => return,
    };
    crate::ui::open_failure::start(
        s,
        window,
        target,
        crate::ui::open_failure::Action::RevealFile,
        path,
        "passkey file: showing it in its folder failed",
    );
}

/// Whether the dialog in `window` still waits to hear whether the vault
/// kept the words, after `status` (none when the read failed).
fn settling(s: &mut App, window: WindowId, status: Option<&Status>) -> bool {
    let Some(step) = step_mut(s, window) else {
        return false;
    };
    match status {
        Some(status) => step.settling(Some(status)),
        // A vault that is restarting can't be read: keep asking.
        None => matches!(
            step,
            Step::Unsure {
                restarting: true,
                ..
            }
        ),
    }
}

/// A read of the key's state while the vault restarts, after a pause.
fn settle_read(s: &mut App, window: WindowId, left: u32, tx: &mut Tx) {
    let purpose = Purpose::Settle { window, left };
    send_after(
        s,
        Call::Vault(wire::status_request()),
        purpose,
        rules::SETTLE_PAUSE,
        tx,
    );
}

/// The page takes a read's answer; a dialog throwing away a change whose
/// answer was lost learns from it whether the change went, and Manage
/// whether the key it opened for is still plainly kept.
pub(crate) fn known(s: &mut App, answer: Result<Status, Failure>) {
    if let Ok(status) = &answer {
        // A read already on its way may still name the key a successful
        // import just replaced. Keep the status that came from the import.
        let driver = &mut Shown::quiet(&mut s.panes.sign_ins).recovery.driver;
        driver.superseded |= driver.reading;
        let lost = s.windows.ids().into_iter().filter(|&window| {
            matches!(
                s.windows.get(window).dialog.as_ref(),
                Some(Dialog::RecoveryKey(opened)) if matches!(opened.step, Step::Finish { lost: true, .. })
            )
        });
        for window in lost.collect::<Vec<_>>() {
            if let Some(step) = step_mut(s, window) {
                step.status_read(status);
            }
        }
        for window in s.windows.ids() {
            recovery_choice::checked(s, window, status, true);
        }
    }
    if let Err(failure) = &answer {
        alfonso_core::log_line!("vault: the recovery key's state couldn't be read: {failure:?}");
    }
    Shown::apply(&mut s.panes.sign_ins, |page| {
        page.recovery.known.answered(answer)
    });
    let question = lock_question(crate::area::vault_recovery(s));
    for window in s.windows.ids() {
        let state = s.windows.get_mut(window);
        if Shown::peek(&state.vault_lock_notice)
            .as_ref()
            .is_some_and(|(drawn, _)| Some(drawn) != question.as_ref())
        {
            state.clear_vault_lock_notice();
        }
    }
    crate::dialog::recovery_manage::status_read(s);
}

pub(super) fn log_failure(what: &str, failure: Option<&Failure>) {
    if let Some(failure) = failure {
        alfonso_core::log_line!("vault: recovery key {what} failed: {failure:?}");
    }
}

/// The recovery key dialog's step in `window`, if that window still shows
/// the dialog.
fn step_mut(s: &mut App, window: WindowId) -> Option<&mut Step> {
    if !s.windows.has(window) {
        return None;
    }
    recovery_key::step_mut(s, window)
}

/// Wipes the words in `window` once its dialog no longer shows them.
fn wipe_unless_shown(s: &mut App, window: WindowId) {
    if !s.windows.has(window) {
        return;
    }
    let shown = matches!(
        s.windows.get(window).dialog.as_ref(),
        Some(Dialog::RecoveryKey(opened)) if opened.step.shows_words()
    );
    if !shown {
        s.windows.get_mut(window).recovery_words = None;
    }
}

pub(crate) fn send(s: &mut App, call: Call, purpose: Purpose, tx: &mut Tx) {
    send_after(s, call, purpose, Duration::ZERO, tx);
}

pub(crate) fn send_after(s: &mut App, call: Call, purpose: Purpose, pause: Duration, tx: &mut Tx) {
    let read = matches!(
        purpose,
        Purpose::Status
            | Purpose::Settle { .. }
            | Purpose::ImportCheck(..)
            | Purpose::Choice(
                _,
                _,
                recovery_choice::Reply::Status | recovery_choice::Reply::Settle(_)
            )
    ) || matches!(purpose, Purpose::Transfer(for_what) if for_what.read());
    // A window that only looks sends no change; its gate lets no press
    // through, and this holds even for a caller that forgot to ask it.
    if !read && s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    if purpose == Purpose::Status {
        let driver = &mut Shown::quiet(&mut s.panes.sign_ins).recovery.driver;
        driver.reading = true;
        driver.superseded = false;
        #[cfg(feature = "test-support")]
        if driver.hold_status {
            return;
        }
    }
    #[cfg(test)]
    if let Some(run) = Shown::peek(&s.panes.sign_ins).recovery.driver.run {
        run(s, call, purpose, tx);
        return;
    }
    #[cfg(feature = "test-support")]
    if purpose == Purpose::LockConfirm && Shown::peek(&s.panes.sign_ins).recovery.driver.hold_status
    {
        let Call::Vault(request) = call else {
            unreachable!()
        };
        Shown::quiet(&mut s.panes.sign_ins)
            .recovery
            .driver
            .held_lock_calls
            .push(request);
        return;
    }
    let Some((consumer, epoch)) = super::super::route::consumer(s) else {
        return clear_reading(s, purpose);
    };
    let Some(live) = s.live.as_ref() else {
        return clear_reading(s, purpose);
    };
    let wake = live.poll_waker();
    let driver = &mut Shown::quiet(&mut s.panes.sign_ins).recovery.driver;
    if driver.epoch != Some(epoch) {
        return clear_reading(s, purpose);
    }
    let out = driver
        .inbox
        .get_or_insert_with(mpsc::unbounded_channel)
        .0
        .clone();
    live.launch(async move {
        if !pause.is_zero() {
            tokio::time::sleep(pause).await;
        }
        let answer = match call {
            Call::Vault(request) => Answer::Vault(
                super::super::route::request_with_reply_options(
                    &consumer,
                    epoch,
                    WriteBody::Plain(request),
                    plain_options(purpose),
                )
                .await,
            ),
            // A seal waits while this computer checks it's you.
            Call::Secret(request) => Answer::Vault(
                super::super::route::request_with_reply_options(
                    &consumer,
                    epoch,
                    WriteBody::Key(request),
                    plain_options(purpose),
                )
                .await,
            ),
            Call::Restart => Answer::Restarted(
                consumer
                    .supervisor_restart(VAULT, None)
                    .await
                    .map(|ack| ack.applied),
            ),
        };
        if out.send((purpose, answer)).is_ok() {
            wake();
        }
    });
}

/// How long a request without a secret waits: the vault asks the person at
/// this computer before it makes, keeps or throws away a recovery key.
pub(super) fn plain_options(purpose: Purpose) -> CallOptions {
    use core_wire::Op;
    use recovery_choice::Reply;
    let op = match purpose {
        Purpose::Prepare(_) | Purpose::Choice(_, _, Reply::Prepare) => Op::VaultRecoveryPrepare,
        Purpose::Confirm { .. } | Purpose::Choice(_, _, Reply::Confirm) => Op::VaultRecoveryConfirm,
        Purpose::LockConfirm => Op::VaultRecoveryLockConfirm,
        Purpose::Discard(_) => Op::VaultRecoveryDiscard,
        Purpose::PasskeySeal(..) | Purpose::Choice(_, _, Reply::PasskeySeal) => {
            Op::VaultRecoveryPasskeySeal
        }
        Purpose::Choice(_, _, Reply::Password) => Op::VaultRecoveryPasswordFileCreate,
        Purpose::Import(..) => Op::VaultRecoveryImport,
        Purpose::Transfer(super::transfer::CallFor::Start(_)) => Op::VaultRecoveryTransferStart,
        _ => return core_wire::call_options(),
    };
    core_wire::operation_options(op, core_wire::call_options(), None)
}

fn clear_reading(s: &mut App, purpose: Purpose) {
    if purpose == Purpose::Status {
        Shown::quiet(&mut s.panes.sign_ins).recovery.driver.reading = false;
    }
}
