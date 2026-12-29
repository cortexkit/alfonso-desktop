//! What this computer runs so that the person can confirm their shared
//! settings with a new approval key: it reads which settings the replaced key
//! signed, has the ones the person confirmed signed after one check, sends
//! each once, and keeps the replaced key's fingerprint until nothing waits.
//! The rules are `alfonso_core::setting_renewal`, the dialog is
//! `dialog::shared_settings`, and the line on Computers is drawn in
//! `panes::computers::approvals`.
//!
//! Only this computer is asked. `config.fleet_renew` is a call to CortexKit
//! itself, and the link to a paired computer carries only calls to its
//! services. A setting whose service runs on another computer alone is
//! therefore not among them.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_core::approval_registration::LocalState;
use alfonso_core::gate::{Operation, Press};
use alfonso_core::panes::approval_key::shared_settings as words;
use alfonso_core::setting_renewal::{
    self as rules, Next, Publication, Refusal, Round, SigningJob, SigningResult, Step,
};
use alfonso_core::wire::ask_again::AskAgain;
use alfonso_core::wire::setting_status::renewal::{
    ConfigFleetRenewal, ConfigFleetSubject, Unread, gather, joined,
};
use alfonso_core::wire::setting_status::{fleet_computers, publication_not_sent};
use alfonso_core::wire::settings::{Schema, schema_of};
use rune::Tx;
use subc_client_rs::{CallError, SubcConsumer};

use super::presence_ui::authorize;
use super::{ApprovalKeys, store};
use crate::dialog::shared_settings as dialog;
use crate::shown::Shown;
use crate::source::settings_reads::shared::publish_once;
use crate::state::{App, WindowId};

/// How long one read may take.
const READ_TIMEOUT: Duration = Duration::from_secs(8);

/// The step as a window shows it.
pub(crate) struct Open {
    pub(crate) window: WindowId,
    pub(crate) serial: u64,
    pub(crate) step: Step,
    /// A confirmation went through and nothing is left: the dialog closes.
    finished: bool,
}

/// What ended away from the window. A step that belongs to another opening
/// than the one now under way changes nothing.
enum Returned {
    Read {
        serial: u64,
        epoch: u64,
        answer: Result<(Vec<ConfigFleetRenewal>, BTreeMap<String, Schema>), Unread>,
    },
    Signed {
        serial: u64,
        result: Option<Box<SigningResult>>,
        list_epoch: Option<u64>,
    },
    Answered(u64, usize, Result<Vec<u8>, CallError>),
    Held(u64, Option<Vec<ConfigFleetSubject>>),
}

#[derive(Default)]
pub(crate) struct Renewals {
    /// Numbers each opening and each read.
    serial: u64,
    /// The read that is out.
    reading: Option<u64>,
    /// The connection whose answer is held. It is asked once, and again only
    /// for a dialog that opens.
    answered: Option<u64>,
    again: AskAgain<(), Instant>,
    /// How many settings waited at the last answer, less what was confirmed.
    waiting: usize,
    /// What each named service says of its settings, for their names.
    schemas: BTreeMap<String, Schema>,
    /// Settings confirmed since the key came. CortexKit names them until the
    /// signed record has come back to this computer.
    confirmed: BTreeSet<String>,
    /// The window that replaced the key, whose dialog opens by itself.
    opens: Option<WindowId>,
    open: Option<Open>,
    returned: Vec<Returned>,
}

impl Renewals {
    fn next(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    fn step_of(&mut self, serial: u64) -> Option<&mut Step> {
        let open = self.open.as_mut().filter(|open| open.serial == serial)?;
        Some(&mut open.step)
    }
}

impl ApprovalKeys {
    /// Notes that the key `fingerprint` is being replaced by the press in
    /// `window`. It is kept whatever becomes of that press: only while the
    /// new key is registered is anybody asked what the old one signed.
    pub(super) fn key_replaced(&mut self, fingerprint: &str, window: WindowId) {
        self.choose(|choice| choice.replace_key(fingerprint));
        let renewal = &mut self.renewal;
        renewal.opens = Some(window);
        renewal.answered = None;
        renewal.waiting = 0;
        renewal.confirmed.clear();
        renewal.again.clear();
    }

    /// How many shared settings wait to be confirmed with this computer's
    /// key, as far as is known.
    pub(crate) fn settings_waiting(&self) -> usize {
        let _ = self.seen();
        self.renewal.waiting
    }

    /// The step the dialog `serial` shows.
    pub(crate) fn renewal_step(&self, serial: u64) -> Option<&Step> {
        let _ = self.seen();
        let open = self.renewal.open.as_ref()?;
        (open.serial == serial).then_some(&open.step)
    }

    pub(crate) fn renewal_schema(&self, module: &str) -> Option<&Schema> {
        self.renewal.schemas.get(module)
    }

    /// The operation a press on Confirm names now.
    pub(crate) fn renewal_operation(&self, serial: u64) -> Option<Operation> {
        self.renewal_step(serial)?
            .operation(&self.registration)
            .ok()
    }

    /// The fingerprints to ask about: every replaced key but one that is the
    /// registered key again. None while this computer has no key that could
    /// sign a shared setting.
    fn replaced_keys(&self) -> Vec<String> {
        let kept = self.replaced_keys_kept();
        if kept.is_empty() {
            return Vec::new();
        }
        let Some(key) = rules::signing_key(&self.registration) else {
            return Vec::new();
        };
        let own = hex::encode(key.approval_key().fingerprint());
        kept.iter().filter(|key| **key != own).cloned().collect()
    }

    /// What a picture shows: `waiting` settings on Computers, or `step` in a
    /// dialog of the window `window`, whose number is given back.
    pub(crate) fn scene_renewal(
        &mut self,
        waiting: usize,
        step: Option<(WindowId, Step)>,
        schemas: BTreeMap<String, Schema>,
    ) -> u64 {
        let serial = self.renewal.next();
        self.renewal.waiting = waiting;
        self.renewal.schemas = schemas;
        self.renewal.open = step.map(|(window, step)| Open {
            window,
            serial,
            step,
            finished: false,
        });
        self.changed();
        serial
    }

    #[cfg(test)]
    pub(crate) fn test_replaced_keys(&self) -> Vec<String> {
        self.replaced_keys_kept().to_vec()
    }
}

/// Review… on Computers: opens the dialog, which reads the settings afresh.
pub(crate) fn review(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || s.sample() || !free(s, window) {
        return;
    }
    let renewal = &mut s.data.approval_keys.renewal;
    // What another window has under way can't be shown twice.
    if renewal
        .open
        .as_ref()
        .is_some_and(|open| open.step.signing() || open.step.sending())
    {
        return;
    }
    show(s, window, Step::unread());
    tx.instant();
}

/// Whether nothing stands over `window`.
fn free(s: &App, window: WindowId) -> bool {
    let state = s.windows.get(window);
    state.dialog.is_none() && state.menu.is_none() && !state.gate.looks_only()
}

fn show(s: &mut App, window: WindowId, step: Step) {
    let keys = &mut s.data.approval_keys;
    let serial = keys.renewal.next();
    keys.renewal.open = Some(Open {
        window,
        serial,
        step,
        finished: false,
    });
    keys.changed();
    dialog::open(s, window, serial);
    s.wake_for_poll();
}

/// The person ticked the setting at `at`, or took it out.
pub(crate) fn toggle(s: &mut App, serial: u64, at: usize) {
    let keys = &mut s.data.approval_keys;
    if keys
        .renewal
        .step_of(serial)
        .is_some_and(|step| step.toggle(at))
    {
        keys.changed();
    }
}

pub(crate) fn try_again(s: &mut App, serial: u64) {
    let keys = &mut s.data.approval_keys;
    if keys.renewal.step_of(serial).is_some_and(Step::read_again) {
        keys.changed();
        s.wake_for_poll();
    }
}

/// Confirm in the dialog `serial` of `window`, drawn for `drawn`. Only that
/// is signed, and only while it is still so.
pub(crate) fn press(
    s: &mut App,
    window: WindowId,
    serial: u64,
    control: &str,
    drawn: &Operation,
    press: Press,
) {
    let keys = &s.data.approval_keys;
    let Some(step) = keys.renewal_step(serial).filter(|step| step.ready()) else {
        return;
    };
    match step.operation(&keys.registration) {
        Ok(now) if now == *drawn => {}
        Err(Refusal::NothingTicked) => return,
        _ => return refused(s, serial, Refusal::Changed),
    }
    if !authorize(s, window, control, drawn, press) {
        return;
    }
    let at = crate::gate::now(s);
    let keys = &mut s.data.approval_keys;
    let gate = &mut s.windows.get_mut(window).gate;
    let Some(step) = keys.renewal.step_of(serial) else {
        return;
    };
    let job = match step.press(drawn, &keys.registration, gate, at) {
        Ok(job) => job,
        Err(why) => return refused(s, serial, why),
    };
    keys.changed();
    sign(s, serial, job);
}

fn refused(s: &mut App, serial: u64, why: Refusal) {
    alfonso_core::log_line!("shared settings: nothing was signed or sent: {why:?}");
    let keys = &mut s.data.approval_keys;
    if let Some(step) = keys.renewal.step_of(serial) {
        step.refused(why);
        keys.changed();
    }
}

/// Runs the one check and the signatures away from the window.
fn sign(s: &mut App, serial: u64, job: SigningJob) {
    let keys = &s.data.approval_keys;
    let signer = store::Signer::new(
        keys.store.clone(),
        keys.opener.clone(),
        keys.system,
        keys.daemon.clone(),
        words::check(job.count()),
        None,
    );
    let (Some(signer), Some(live)) = (signer, Shown::peek(&s.live).as_ref()) else {
        let result = Some(Box::new(job.cancel()));
        let returned = &mut s.data.approval_keys.renewal.returned;
        returned.push(Returned::Signed {
            serial,
            result,
            list_epoch: None,
        });
        return;
    };
    let out = live.out.clone();
    let route = job
        .should_check_readers(Shown::peek(&s.data.module_names))
        .then(|| live.shared_consumer(&s.data))
        .flatten();
    live.runtime.spawn(async move {
        // Ask after the press: another computer could have joined while the
        // dialog was open. No signature is requested while this read is out.
        let list_epoch = match route {
            Some((epoch, consumer)) if fleet_computers::read(&consumer, epoch).await => Some(epoch),
            _ => None,
        };
        let result =
            tokio::task::spawn_blocking(move || Box::new(job.run(&signer, list_epoch.is_some())))
                .await
                .ok();
        out.change(move |data| {
            let returned = &mut data.approval_keys.renewal.returned;
            returned.push(Returned::Signed {
                serial,
                result,
                list_epoch,
            });
        });
    });
}

/// Sends each signed setting once, one after the other, over the connection
/// as it is now and no later one.
fn publish(s: &App, serial: u64, calls: Vec<Publication>, list_epoch: Option<u64>) {
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    // A list is only safe on the connection that reported its readers.
    let route = live
        .shared_consumer(&s.data)
        .filter(|(epoch, _)| list_epoch.is_none_or(|checked| checked == *epoch));
    let out = live.out.clone();
    live.runtime.spawn(async move {
        for Publication { at, request } in calls {
            let route = route.clone();
            // A call that breaks off may have left: nothing says it didn't.
            let reply =
                tokio::spawn(async move { publish_once(route.as_ref(), request).await }).await;
            let reply = reply.unwrap_or_else(|error| Err(CallError::OutcomeUnknown(error.into())));
            out.change(move |data| {
                let returned = &mut data.approval_keys.renewal.returned;
                returned.push(Returned::Answered(serial, at, reply));
            });
        }
    });
}

/// Reads once what this computer holds, after a call without an answer.
fn look(s: &App, serial: u64) {
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    let route = live.shared_consumer(&s.data);
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let rows = match route {
            Some((_, consumer)) => {
                let read = consumer.config_fleet_status(None);
                let read = tokio::time::timeout(READ_TIMEOUT, read).await;
                read.ok().and_then(Result::ok)
            }
            None => None,
        };
        out.change(move |data| {
            let returned = &mut data.approval_keys.renewal.returned;
            returned.push(Returned::Held(serial, rows));
        });
    });
}

/// Every setting the keys `signers` signed, with what each service says of
/// its settings. A service this computer doesn't have says nothing, and its
/// settings go by its name alone.
async fn read(
    consumer: Arc<SubcConsumer>,
    epoch: u64,
    signers: Vec<String>,
) -> Result<(Vec<ConfigFleetRenewal>, BTreeMap<String, Schema>), Unread> {
    let late = |_| CallError::OutcomeUnknown("no answer in time".into());
    let rows = gather(&signers, |signer, after| {
        let consumer = consumer.clone();
        async move {
            // One round of calls belongs to one connection.
            if consumer.current_epoch() != epoch {
                return Err(publication_not_sent());
            }
            let page = consumer.config_fleet_renew(signer, after);
            tokio::time::timeout(READ_TIMEOUT, page)
                .await
                .unwrap_or_else(|error| Err(late(error)))
        }
    })
    .await?;
    let rows = joined([rows]);
    let modules: BTreeSet<String> = rows.iter().map(|row| row.module_id.clone()).collect();
    let mut schemas = BTreeMap::new();
    for module in modules {
        let asked = consumer.config_schema(module.clone());
        match tokio::time::timeout(READ_TIMEOUT, asked).await {
            Ok(Ok(reply)) => {
                if let Ok(schema) = schema_of(reply) {
                    schemas.insert(module, schema);
                }
            }
            Ok(Err(CallError::Module(_))) => {}
            _ => return Err(Unread::Failed),
        }
    }
    Ok((rows, schemas))
}

/// Takes what came back, follows the key, the connection and the dialog, and
/// starts the read that is due. Returns whether anything changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    if s.sample() || s.data.approval_keys.look_only {
        return false;
    }
    let before = s.data.approval_keys.seen();
    for step in std::mem::take(&mut s.data.approval_keys.renewal.returned) {
        returned(s, step);
    }
    follow_dialog(s, tx);
    follow_key(s);
    start_read(s, tx);
    s.data.approval_keys.seen() != before
}

fn returned(s: &mut App, step: Returned) {
    match step {
        Returned::Read {
            serial,
            epoch,
            answer,
        } => read_finished(s, serial, epoch, answer),
        Returned::Signed {
            serial,
            result,
            list_epoch,
        } => {
            let keys = &mut s.data.approval_keys;
            let Some(step) = keys.renewal.step_of(serial).filter(|step| step.signing()) else {
                return;
            };
            let calls = match result {
                Some(result) => step.signed(*result, &keys.registration),
                None => Err(Refusal::NotSigned),
            };
            match calls {
                Ok(calls) => {
                    keys.changed();
                    publish(s, serial, calls, list_epoch);
                }
                Err(why) => refused(s, serial, why),
            }
        }
        Returned::Answered(serial, at, reply) => {
            let keys = &mut s.data.approval_keys;
            let Some(step) = keys.renewal.step_of(serial) else {
                return;
            };
            let next = step.answered(at, reply.as_deref());
            follow(s, serial, next);
        }
        Returned::Held(serial, rows) => {
            let keys = &mut s.data.approval_keys;
            let Some(step) = keys.renewal.step_of(serial) else {
                return;
            };
            let next = step.proved(rows.as_deref());
            follow(s, serial, next);
        }
    }
}

fn follow(s: &mut App, serial: u64, next: Next) {
    let outcome = match next {
        Next::Wait => return,
        Next::Prove => return look(s, serial),
        Next::Over(outcome) => outcome,
    };
    let keys = &mut s.data.approval_keys;
    keys.renewal.confirmed.extend(outcome.confirmed);
    keys.renewal.waiting = outcome.left + outcome.later;
    if let Some(open) = &mut keys.renewal.open {
        open.finished = open.step.over();
    }
    keys.choose(|choice| {
        if outcome.done {
            choice.settings_confirmed();
        } else {
            choice.left_alone.extend(outcome.left_alone);
        }
    });
    keys.changed();
}

fn read_finished(
    s: &mut App,
    serial: u64,
    epoch: u64,
    answer: Result<(Vec<ConfigFleetRenewal>, BTreeMap<String, Schema>), Unread>,
) {
    let now = crate::gate::now(s);
    let keys = &s.data.approval_keys;
    if keys.renewal.reading != Some(serial) {
        return;
    }
    let mut skipped = keys.left_alone().clone();
    skipped.extend(keys.renewal.confirmed.iter().cloned());
    let answer = answer.and_then(|(found, schemas)| {
        // The key went while they were read: they are read again once there
        // is one.
        let round = Round::new(
            found,
            &skipped,
            &keys.registration,
            &|module, place, value| dialog::has_words(s, module, place, value, schemas.get(module)),
        )
        .ok_or(Unread::Failed)?;
        Ok((round, schemas))
    });
    let keys = &mut s.data.approval_keys;
    keys.renewal.reading = None;
    keys.changed();
    let renewal = &mut keys.renewal;
    let round = match answer {
        Ok((round, schemas)) => {
            renewal.answered = Some(epoch);
            renewal.again.answered(&());
            renewal.waiting = round.waiting();
            renewal.schemas = schemas;
            Ok(round)
        }
        Err(Unread::NotOffered) => {
            renewal.answered = Some(epoch);
            renewal.again.answered(&());
            renewal.waiting = 0;
            Err(Unread::NotOffered)
        }
        Err(Unread::Failed) => {
            alfonso_core::log_line!("shared settings: what waits couldn't be read");
            renewal.again.failed((), now);
            Err(Unread::Failed)
        }
    };
    if let Some(open) = &mut renewal.open
        && open.step.reading()
    {
        open.step.read_finished(serial, round);
        return;
    }
    // The dialog follows the press by itself only in the window that still
    // shows Computers with nothing over it. Anywhere else the line waits.
    let Some(window) = renewal.opens.take() else {
        return;
    };
    if let Ok(round) = round
        && !round.settings().is_empty()
        && s.windows.has(window)
        && free(s, window)
        && shows_computers(s, window)
    {
        show(s, window, Step::of(round));
        // No press opened it just now, so the window waits out its usual
        // time before a press on it counts.
        let number = s.windows.number(window);
        s.windows.get_mut(window).gate.moved(number, now);
    }
}

fn shows_computers(s: &App, window: WindowId) -> bool {
    s.shown_panes(window)
        .into_iter()
        .any(|(_, component)| component == crate::views::Component::Computers)
}

/// A dialog that closed, or that another one covers, waits for no signature.
/// What is on its way is still followed to its end.
fn follow_dialog(s: &mut App, tx: &mut Tx) {
    let here = s.windows.id_of(tx.window_key());
    let Some(open) = &s.data.approval_keys.renewal.open else {
        return;
    };
    let (window, serial) = (open.window, open.serial);
    let stands = s.windows.has(window) && dialog::stands(s, window, serial);
    let top = stands && dialog::on_top(s, window, serial);
    if open.finished && top {
        // Only its own window can close it.
        if window != here {
            return;
        }
        crate::dialog::close(s, tx);
        let keys = &mut s.data.approval_keys;
        keys.renewal.open = None;
        keys.changed();
        return;
    }
    let keys = &mut s.data.approval_keys;
    let Some(open) = &mut keys.renewal.open else {
        return;
    };
    if !stands && !open.step.sending() {
        keys.renewal.open = None;
        keys.changed();
    } else if !top && open.step.put_aside() {
        keys.changed();
    }
}

/// The key the settings were read for went or changed, or the press that was
/// to replace one ended without a new key.
fn follow_key(s: &mut App) {
    let epoch = s.data.page_epoch();
    // Whoever left Computers meanwhile isn't met by the dialog on their way
    // back: the line there says what waits.
    let opens = s.data.approval_keys.renewal.opens;
    let left = opens.is_some_and(|window| !s.windows.has(window) || !shows_computers(s, window));
    let keys = &mut s.data.approval_keys;
    if let Some(open) = &mut keys.renewal.open
        && open.step.compare(&keys.registration)
    {
        keys.changed();
    }
    let on_its_way = matches!(
        keys.registration.local_state(),
        None | Some(
            LocalState::Reading
                | LocalState::SettingUp
                | LocalState::Confirming
                | LocalState::Unconfirmed
                | LocalState::On
        )
    );
    if left || !on_its_way || keys.registration.vault_keeps_key() {
        keys.renewal.opens = None;
    }
    // Nothing is known of what waits without a key and the connection it was
    // read over.
    let known = keys.renewal.answered.is_some() && keys.renewal.answered == epoch;
    let signs = rules::signing_key(&keys.registration).is_some();
    if keys.renewal.waiting > 0 && !(known && signs) {
        keys.renewal.waiting = 0;
        keys.renewal.answered = None;
        keys.changed();
    }
}

fn start_read(s: &mut App, tx: &mut Tx) {
    let now = crate::gate::now(s);
    let keys = &s.data.approval_keys;
    let signers = keys.replaced_keys();
    let renewal = &keys.renewal;
    let step = renewal.open.as_ref().is_some_and(|open| open.step.due());
    if signers.is_empty() || renewal.reading.is_some() {
        // A dialog opened as the last setting was confirmed elsewhere has
        // nothing to read.
        if step && signers.is_empty() && keys.replaced_keys_kept().is_empty() {
            let keys = &mut s.data.approval_keys;
            let serial = keys.renewal.next();
            if let Some(open) = &mut keys.renewal.open
                && open.step.begin_read(serial)
                && let Some(round) = Round::new(
                    Vec::new(),
                    &BTreeSet::new(),
                    &keys.registration,
                    &|_, _, _| true,
                )
            {
                open.step.read_finished(serial, Ok(round));
                keys.changed();
            }
        }
        return;
    }
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    let Some((epoch, consumer)) = live.shared_consumer(&s.data) else {
        return;
    };
    let wanted = renewal.answered != Some(epoch)
        && (renewal.opens.is_some()
            || s.windows.ids().into_iter().any(|window| {
                let state = s.windows.get(window);
                state.on_screen && !state.gate.looks_only() && shows_computers(s, window)
            }));
    if !step {
        if !wanted {
            return;
        }
        if !renewal.again.may_ask(&(), now) {
            if let Some(at) = renewal.again.pause_ends(&()) {
                tx.wake_after(at.saturating_duration_since(now));
            }
            return;
        }
    }
    let (out, runtime) = (live.out.clone(), live.runtime.handle().clone());
    let keys = &mut s.data.approval_keys;
    let serial = keys.renewal.next();
    keys.renewal.reading = Some(serial);
    keys.renewal.again.begin(&());
    if let Some(open) = &mut keys.renewal.open
        && open.step.begin_read(serial)
    {
        keys.changed();
    }
    runtime.spawn(async move {
        // A read that breaks off counts as one that failed.
        let answer = tokio::spawn(read(consumer, epoch, signers)).await;
        let answer = answer.unwrap_or(Err(Unread::Failed));
        out.change(move |data| {
            let returned = &mut data.approval_keys.renewal.returned;
            returned.push(Returned::Read {
                serial,
                epoch,
                answer,
            });
        });
    });
}
