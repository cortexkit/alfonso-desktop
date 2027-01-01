//! Adding a phone to this computer by a code it scans, run on the
//! connection's runtime: opening the code's window and following it, sending
//! the four words, looking at the device list, and ending the window.
//!
//! Nothing here decides whether a write may go out. The dialog
//! (`src/dialog/add_phone.rs`) calls [`open`] and [`confirm`] only after the
//! input gate allowed exactly that press, once. Ending the window needs no
//! press of its own: the press that opened it covers it, and it goes once,
//! when no window shows the dialog any more. A refusal before a code was made
//! can allow a bounded retry of the same open, on the same connection.
//!
//! The attempt belongs to the app, not to the window that shows its dialog,
//! so a dialog moved to another window goes on as it was.

use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use alfonso_core::model::Source;
use alfonso_core::panes::computers::add_phone::attempt::{Attempt, Next, Stage};
use alfonso_core::wire::computers::{DeviceEvent, Inventory, Proof};
use alfonso_core::wire::phone_code::{
    self as wire, Notice, OpenRefusal, Opened, Purpose, Refusal, Reply, Write,
};
use rune::Tx;
use subc_client_rs::SubcConsumer;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use super::{Data, Live};
use crate::dialog::one_holder::Held as Holds;
use crate::shown::Shown;
use crate::state::App;
use crate::ui::qr::Code;

/// How long quitting waits for the window to be ended.
const LAST_WORD: Duration = Duration::from_millis(500);
const RETRY_DELAYS_MS: [i64; 3] = [1_000, 2_000, 4_000];
const RETRY_LIMIT_MS: i64 = 10_000;

struct Retry {
    stands: Weak<()>,
    computer: Option<String>,
    connection: Option<(Weak<SubcConsumer>, u64)>,
    until: i64,
    deadline: Instant,
    tries: usize,
    at: Option<i64>,
}

impl Retry {
    fn refused(&mut self, now: i64) -> bool {
        self.at = RETRY_DELAYS_MS
            .get(self.tries)
            .map(|delay| now.saturating_add(*delay))
            .filter(|&at| at <= self.until);
        self.at.is_some()
    }
}

/// Where the keyboard goes once the dialog shows another page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Focus {
    Words,
    Page,
    Footer,
}

/// The attempt under way, and what is due for it.
#[derive(Default)]
pub(crate) struct Held {
    attempt: Attempt,
    /// The code to draw. The text it was made from is not kept.
    code: Option<Code>,
    /// The time the dialog counts from, moved once a second while it counts.
    clock: Option<i64>,
    due: Vec<Next>,
    focus: Option<Focus>,
    watch: Option<AbortHandle>,
    retry: Option<Retry>,
}

impl Held {
    pub(crate) fn attempt(&self) -> &Attempt {
        &self.attempt
    }

    pub(crate) fn code(&self) -> Option<&Code> {
        self.code.as_ref()
    }

    pub(crate) fn clock(&self) -> Option<i64> {
        self.clock
    }

    /// Where the keyboard goes now, for the window that shows the dialog.
    pub(crate) fn take_focus(this: &mut Shown<Self>) -> Option<Focus> {
        Shown::peek(this).focus?;
        Shown::quiet(this).focus.take()
    }

    /// For pictures: an attempt that stands as it is and asks for nothing.
    pub(crate) fn still(attempt: Attempt, code: Option<Code>) -> Self {
        Self {
            attempt,
            code,
            ..Self::default()
        }
    }
}

/// What came back for an attempt.
pub(crate) enum Event {
    Opened(Result<Reply, Refusal>),
    Notice(Notice),
    /// The watch is over, with or without a last state.
    Unfollowed,
    Answered(Result<Reply, Refusal>),
    Looked(Option<Inventory>),
}

/// Whether this computer's Connected Devices, as the module catalog lists
/// it, offers all that the dialog asks for.
pub(super) fn observe(data: &mut Data, offers: bool) {
    if *Shown::peek(&data.adds_phones) != offers {
        *data.adds_phones = offers;
    }
}

/// Applies what came back for attempt `number`, at `now`.
pub(crate) fn arrive(data: &mut Data, number: u64, event: Event, now: i64) {
    if matches!(
        &event,
        Event::Opened(Err(Refusal::Open(OpenRefusal::NotReady)))
    ) && number == Shown::peek(&data.phone_code).attempt.number()
        && Shown::quiet(&mut data.phone_code)
            .retry
            .as_mut()
            .is_some_and(|retry| retry.refused(now))
    {
        return;
    }
    let held = &mut *data.phone_code;
    let before = held.attempt.stage().map(std::mem::discriminant);
    let refocus = held.attempt.making_from().is_some();
    let next = match event {
        Event::Opened(result) => {
            if number == held.attempt.number() {
                held.retry = None;
            }
            let opened = match result {
                Ok(Reply::Opened(opened)) => Some(opened),
                Err(Refusal::Open(why)) => {
                    held.attempt.open_refused(number, why);
                    None
                }
                _ => {
                    held.attempt.open_refused(number, OpenRefusal::Unanswered);
                    None
                }
            };
            let next = opened
                .as_ref()
                .and_then(|o| held.attempt.opened(number, Some((o.window, o.expires_at))));
            match (opened, next) {
                (Some(opened), Some(Next::Watch(_))) => show(held, number, &opened, next),
                (_, next) => next,
            }
        }
        Event::Notice(notice) => {
            alfonso_core::log_line!("adding a phone: {}", logged(&notice));
            held.attempt.heard(number, notice, now)
        }
        Event::Unfollowed => held.attempt.unfollowed(number),
        Event::Answered(result) => {
            alfonso_core::log_line!(
                "adding a phone: the words were {}",
                match &result {
                    Ok(Reply::Granted { .. }) => "right",
                    Ok(_) => "wrong",
                    Err(_) => "not taken",
                }
            );
            held.attempt.answered(number, result)
        }
        Event::Looked(list) => {
            held.attempt.looked(number, list.as_ref());
            // The devices' own watch may have said more since this read
            // began, so the read only brings a phone the list lacks.
            let brings = list.as_ref().is_some_and(|list| {
                let known = data.computers.inventory.as_ref();
                known.is_none_or(|known| phones(known) != phones(list))
            });
            if let Some(list) = list.filter(|_| brings) {
                Shown::apply(&mut data.computers, |held| {
                    held.apply_devices(DeviceEvent::Snapshot(list))
                });
            }
            None
        }
    };
    held.due.extend(next);
    if !matches!(held.attempt.stage(), Some(Stage::Code { .. })) {
        held.code = None;
    }
    if held.attempt.stage().map(std::mem::discriminant) != before {
        held.focus = match held.attempt.stage() {
            Some(Stage::Words { .. }) => Some(Focus::Words),
            Some(_) if refocus => Some(Focus::Footer),
            Some(_) => Some(Focus::Page),
            None => None,
        };
    }
}

/// The phones of a device list, with how each proved itself.
fn phones(list: &Inventory) -> Vec<(&str, Option<&Proof>, Option<bool>)> {
    list.devices
        .iter()
        .filter(|device| device.class == "phone")
        .map(|device| {
            (
                device.fingerprint.as_str(),
                device.proof.as_ref(),
                device.pairing_release_build,
            )
        })
        .collect()
}

/// Draws the code of the window that opened, and drops its text.
fn show(held: &mut Held, number: u64, opened: &Opened, next: Option<Next>) -> Option<Next> {
    held.code = Code::new(opened.code.expose());
    if held.code.is_none() {
        alfonso_core::log_line!("adding a phone: the code is too long to draw");
        held.attempt.no_code(number);
        return None;
    }
    next
}

/// A state as the log names it: never the phone's name.
fn logged(notice: &Notice) -> &'static str {
    match notice {
        Notice::Open => "the code is open",
        Notice::Stranger => "a device that isn’t on the account tried the code",
        Notice::Claimed { .. } => "a phone used the code",
        Notice::Granted => "the phone is in",
        Notice::Declined => "it was declined",
        Notice::Expired => "its time ran out",
    }
}

/// Opens a window for `purpose`, which a press has just authorized, in place
/// of the attempt before it.
pub(crate) fn open(s: &mut App, purpose: Purpose, stands: &Arc<()>, keep_page: bool) {
    let retry = Retry {
        stands: Arc::downgrade(stands),
        computer: fingerprint(s).map(str::to_owned),
        connection: s.live.as_ref().and_then(|live| {
            let connection = live.consumer.get()?;
            Some((Arc::downgrade(connection), connection.current_epoch()))
        }),
        until: s.app_clock_ms().saturating_add(RETRY_LIMIT_MS),
        deadline: Instant::now() + Duration::from_millis(RETRY_LIMIT_MS as u64),
        tries: 0,
        at: None,
    };
    let held = &mut *s.data.phone_code;
    stop(held);
    held.code = None;
    held.focus = None;
    held.retry = Some(retry);
    let number = held.attempt.begin_from(purpose.clone(), keep_page);
    write(s, number, Write::Open(purpose));
}

/// Sends the words, which a press has just authorized with `write`.
pub(crate) fn confirm(s: &mut App, words: Write) {
    let held = &mut *s.data.phone_code;
    held.attempt.sent();
    let number = held.attempt.number();
    write(s, number, words);
}

fn stop(held: &mut Held) {
    held.retry = None;
    if let Some(watch) = held.watch.take() {
        watch.abort();
    }
}

fn shown_in_a_window(s: &App) -> bool {
    s.windows
        .ids()
        .into_iter()
        .any(|window| s.window_holds(&Holds::AddPhone, window))
}

/// Ends the attempt once no window shows its dialog, asks what is due, and
/// moves the clock it counts by.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let changed = settle(s);
    retry(s, tx) | count(s, tx) | changed
}

/// Ends the attempt once no window shows its dialog, and asks what is due.
pub(crate) fn settle(s: &mut App) -> bool {
    let held = Shown::peek(&s.data.phone_code);
    if held.attempt.stage().is_some() && !shown_in_a_window(s) {
        let held = &mut *s.data.phone_code;
        stop(held);
        held.code = None;
        held.clock = None;
        let next = held.attempt.leave();
        held.due.extend(next);
    }
    let mut changed = false;
    // Sending can answer at once, and that answer can ask for more.
    while !Shown::peek(&s.data.phone_code).due.is_empty() {
        let due = std::mem::take(&mut Shown::quiet(&mut s.data.phone_code).due);
        for next in due {
            ask(s, next);
        }
        changed = true;
    }
    changed
}

fn fingerprint(s: &App) -> Option<&str> {
    Shown::peek(&s.data.computers)
        .inventory
        .as_ref()
        .and_then(|inventory| inventory.fingerprint.as_deref())
}

fn retry(s: &mut App, tx: &mut Tx) -> bool {
    let held = Shown::peek(&s.data.phone_code);
    let Some(plan) = held.retry.as_ref() else {
        return false;
    };
    let Some(at) = plan.at else { return false };
    if plan.stands.strong_count() == 0
        || !s.window_holds(&Holds::AddPhone, s.windows.id_of(tx.window_key()))
    {
        return false;
    }
    let now = s.app_clock_ms();
    let number = held.attempt.number();
    let connection = plan.connection.as_ref().and_then(|(connection, epoch)| {
        let current = s.live.as_ref()?.consumer.get()?;
        (Weak::ptr_eq(connection, &Arc::downgrade(current)) && current.current_epoch() == *epoch)
            .then(|| (current.clone(), *epoch))
    });
    let test_transport = {
        #[cfg(test)]
        {
            s.computer_call.is_some()
        }
        #[cfg(not(test))]
        {
            false
        }
    };
    let current = plan
        .computer
        .as_deref()
        .is_some_and(|id| Some(id) == fingerprint(s))
        && (connection.is_some() || test_transport)
        && !s.windows.get(tx.window_key()).gate.looks_only();
    if !current || now > plan.until || Instant::now() > plan.deadline {
        arrive(
            &mut s.data,
            number,
            Event::Opened(Err(Refusal::Open(OpenRefusal::DeviceListMissing))),
            now,
        );
        return true;
    }
    if now < at {
        tx.wake_at(tx.clock() + (at - now) as f64 / 1000.);
        return false;
    }
    let purpose = held.attempt.purpose().expect("an open to retry").clone();
    let (stands, deadline) = (plan.stands.clone(), plan.deadline);
    if let Some(plan) = &mut Shown::quiet(&mut s.data.phone_code).retry {
        plan.at = None;
        plan.tries += 1;
    }
    if let (Some((consumer, epoch)), Some(live)) = (connection, s.live.as_ref()) {
        let slot = live.consumer.clone();
        let out = live.out.clone();
        live.runtime.spawn(async move {
            let result = wire::retry_open(&consumer, purpose, epoch, || {
                stands.strong_count() != 0
                    && Instant::now() <= deadline
                    && slot
                        .get()
                        .is_some_and(|current| Arc::ptr_eq(current, &consumer))
            })
            .await;
            out.change_at(move |data, now| arrive(data, number, Event::Opened(result), now));
        });
    } else {
        write(s, number, Write::Open(purpose));
    }
    true
}

/// Moves the clock once a second while the dialog counts down, in the window
/// that shows it. Pictures keep the time they were made for.
fn count(s: &mut App, tx: &mut Tx) -> bool {
    let here = s.windows.id_of(tx.window_key());
    let held = Shown::peek(&s.data.phone_code);
    if s.model.source != Source::Live
        || !held.attempt.stage().is_some_and(Stage::counts_down)
        || !s.window_holds(&Holds::AddPhone, here)
    {
        return false;
    }
    let now = s.app_clock_ms();
    tx.wake_at(tx.clock() + (1000 - now.rem_euclid(1000)) as f64 / 1000.);
    if held.clock.is_some_and(|at| at / 1000 == now / 1000) {
        return false;
    }
    s.data.phone_code.clock = Some(now);
    true
}

fn ask(s: &mut App, next: Next) {
    let number = Shown::peek(&s.data.phone_code).attempt.number();
    match next {
        Next::Watch(window) => follow(s, number, window),
        Next::Look => look(s, number),
        // Windows that a script drives send nothing, whatever was opened
        // before the script came.
        Next::Cancel(_) if s.windows.iter().all(|window| window.gate.looks_only()) => {}
        Next::Cancel(window) => write(s, number, Write::Cancel { window }),
    }
}

/// What the answer to `write` is for its attempt. Nobody waits for the
/// answer to ending a window.
fn answer(write: &Write, result: Result<Reply, Refusal>) -> Option<Event> {
    match write {
        Write::Open(_) => Some(Event::Opened(result)),
        Write::Confirm { .. } => Some(Event::Answered(result)),
        Write::Cancel { .. } => None,
    }
}

fn write(s: &mut App, number: u64, write: Write) {
    s.wake_for_poll();
    #[cfg(test)]
    if let Some(transport) = s.computer_call.as_mut() {
        use super::computer_actions::{recorded, reply, request};
        let result = recorded(wire::send_using(&write, async |op, params, options| {
            reply(transport(op, request(op, &params), Some(options.timeout))).await
        }));
        if let Some(event) = result.and_then(|result| answer(&write, result)) {
            let now = s.app_clock_ms();
            arrive(&mut s.data, number, event, now);
        }
        return;
    }
    if s.live
        .as_ref()
        .is_some_and(|live| live.send_phone_code(number, write.clone()))
    {
        return;
    }
    if let Some(event) = answer(&write, Err(Refusal::Refused)) {
        let now = s.app_clock_ms();
        arrive(&mut s.data, number, event, now);
    }
}

fn follow(s: &mut App, number: u64, window: u64) {
    #[cfg(test)]
    if let Some(transport) = s.computer_subscription.as_mut() {
        use super::computer_actions::{TestSubscription, recorded, request};
        let (tx, mut rx) = mpsc::unbounded_channel();
        let ended = recorded(wire::watch_using(
            window,
            tx,
            |op, params| std::future::ready(transport(request(op, &params))),
            async |sub: &mut TestSubscription| match sub.notices.pop_front() {
                None if !sub.ends => std::future::pending().await,
                next => next,
            },
            async |_| Ok(()),
        ));
        let now = s.app_clock_ms();
        while let Ok(notice) = rx.try_recv() {
            arrive(&mut s.data, number, Event::Notice(notice), now);
        }
        if ended.is_some() {
            arrive(&mut s.data, number, Event::Unfollowed, now);
        }
        return;
    }
    let watch = s
        .live
        .as_ref()
        .and_then(|live| live.watch_phone_code(number, window));
    if watch.is_none() {
        let now = s.app_clock_ms();
        arrive(&mut s.data, number, Event::Unfollowed, now);
    }
    Shown::quiet(&mut s.data.phone_code).watch = watch;
}

fn look(s: &mut App, number: u64) {
    #[cfg(test)]
    if let Some(transport) = s.computer_call.as_mut() {
        use super::computer_actions::{recorded, reply, request};
        let read = recorded(wire::look_using(async |op, params| {
            reply(transport(op, request(op, &params), None)).await
        }));
        if let Some(list) = read {
            let now = s.app_clock_ms();
            arrive(&mut s.data, number, Event::Looked(list), now);
        }
        return;
    }
    if s.live
        .as_ref()
        .is_some_and(|live| live.look_for_phone(number))
    {
        return;
    }
    let now = s.app_clock_ms();
    arrive(&mut s.data, number, Event::Looked(None), now);
}

/// The app is about to end: a window that still waits is ended first. The
/// person closed the app, so it waits for that no longer than it must.
pub(crate) fn quitting(s: &mut App) {
    let held = Shown::quiet(&mut s.data.phone_code);
    stop(held);
    let Some(next @ Next::Cancel(window)) = held.attempt.leave() else {
        return;
    };
    let live = s
        .live
        .as_ref()
        .filter(|_| s.windows.iter().any(|window| !window.gate.looks_only()));
    let Some((live, consumer)) = live.and_then(|live| Some((live, live.consumer.get().cloned()?)))
    else {
        // A test's stand-in service, or no connection at all.
        ask(s, next);
        return;
    };
    let (done, wait) = std::sync::mpsc::channel();
    live.runtime.spawn(async move {
        let _ = wire::send(&consumer, &Write::Cancel { window }).await;
        let _ = done.send(());
    });
    let _ = wait.recv_timeout(LAST_WORD);
}

impl Live {
    /// Sends `write` for attempt `number`. False with no connection to send
    /// it on.
    fn send_phone_code(&self, number: u64, write: Write) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let result = wire::send(&consumer, &write).await;
            if let Some(event) = answer(&write, result) {
                out.change_at(move |data, now| arrive(data, number, event, now));
            }
        });
        true
    }

    /// Follows window `window` of attempt `number` until its last state.
    fn watch_phone_code(&self, number: u64, window: u64) -> Option<AbortHandle> {
        let consumer = self.consumer.get().cloned()?;
        let out = self.out.clone();
        let task = self.runtime.spawn(async move {
            let (tx, mut rx) = mpsc::unbounded_channel();
            let follow = wire::watch(&consumer, window, tx);
            let hand_on = async {
                while let Some(notice) = rx.recv().await {
                    let event = Event::Notice(notice);
                    if !out.change_at(move |data, now| arrive(data, number, event, now)) {
                        break;
                    }
                }
                drop(rx);
            };
            tokio::join!(follow, hand_on);
            out.change_at(move |data, now| arrive(data, number, Event::Unfollowed, now));
        });
        Some(task.abort_handle())
    }

    /// Reads this computer's devices once, for attempt `number`.
    fn look_for_phone(&self, number: u64) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let list = wire::look(&consumer).await;
            out.change_at(move |data, now| arrive(data, number, Event::Looked(list), now));
        });
        true
    }
}
