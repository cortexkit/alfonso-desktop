//! Runs the add-computer page's orders against this app's local connection.
//! An opening that closes during its look-up keeps only its own pending reply
//! and the permission to decline that request once.

use std::collections::BTreeMap;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use alfonso_core::model::Source;
use alfonso_core::panes::computers::add_computer::{Attempt, Next, Now};
use alfonso_core::wire::ask_again::AskAgain;
use alfonso_core::wire::{self, Op, computer_add as add};
use rune::Tx;
use serde_json::json;
use subc_client_rs::{SubcConsumer, SubscribeOptions};
use tokio::task::AbortHandle;

use super::Data;
use crate::shown::Shown;
use crate::state::{App, WindowId};

mod clock;
pub(crate) mod news;
#[cfg(test)]
tests_in! { computers:
    pub(crate) fn reads_paused(s: &App) -> bool {
        let held = &s.data.computer_add;
        held.retry.has_failed(&ReadAgain::Watch) && held.retry.has_failed(&ReadAgain::Offer)
    }

    pub(crate) fn play_read(s: &mut App, adds: Option<add::Adds>) {
        let reader = s.data.computer_add.reader;
        let now = now(s);
        arrived(&mut s.data, reader, now, adds, true);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum ReadAgain {
    Offer,
    Watch,
}

struct Opened {
    id: u64,
    attempt: Attempt,
    route: Option<(Weak<SubcConsumer>, u64)>,
    origin: Option<WindowId>,
}

#[derive(Default)]
pub(crate) struct Held {
    id: u64,
    advertised: Option<u64>,
    /// Whether the watch may run while nobody looks at the computers
    /// ([`alfonso_core::wire::computer_add::QUIET_WATCH`]).
    quiet: bool,
    reader: u64,
    offered: bool,
    read_once: bool,
    retry: AskAgain<ReadAgain, Instant>,
    watch_reopens: Option<Instant>,
    last_observed_minute: Option<i64>,
    pub(crate) adds: Option<add::Adds>,
    opened: Option<Opened>,
    closed: BTreeMap<u64, Opened>,
    due: Vec<(u64, Next)>,
    reading: bool,
    read_again: bool,
    watch: Option<AbortHandle>,
    reread_at: Option<u64>,
    last_wake_read: Option<u64>,
    #[cfg(test)]
    test_confirm: Option<Option<u64>>,
}

impl Held {
    pub(crate) fn offered(&self) -> bool {
        self.has_current_read() && self.offered
    }

    pub(crate) fn shows_offer(&self) -> bool {
        self.offered
    }

    pub(crate) fn has_current_read(&self) -> bool {
        self.advertised.is_some() && self.read_once
    }

    fn reads_offer(&self, now: Instant) -> bool {
        !self.read_once && !self.reading && self.retry.may_ask(&ReadAgain::Offer, now)
    }

    /// Ends a watch that would only cost the account service questions.
    fn rest(&mut self) {
        if let Some(watch) = self.watch.take() {
            watch.abort();
            // Its end no longer arrives, so nothing else says that it's over.
            self.retry.answered(&ReadAgain::Watch);
        }
        self.watch_reopens = None;
    }

    fn watches(&self, now: Instant) -> bool {
        self.watch.is_none()
            && self.watch_reopens.is_none_or(|at| at <= now)
            && self.retry.may_ask(&ReadAgain::Watch, now)
    }

    pub(crate) fn attempt(&self, id: u64) -> Option<&Attempt> {
        self.opened
            .as_ref()
            .filter(|opened| opened.id == id)
            .map(|opened| &opened.attempt)
    }

    fn at(&mut self, id: u64) -> Option<&mut Opened> {
        if self.opened.as_ref().is_some_and(|opened| opened.id == id) {
            self.opened.as_mut()
        } else {
            self.closed.get_mut(&id)
        }
    }

    /// A picture's addition never binds a connection or queues an order.
    pub(crate) fn still(&mut self, attempt: Attempt, adds: add::Adds) -> u64 {
        self.id += 1;
        self.picture_adds(adds);
        self.opened = Some(Opened {
            id: self.id,
            attempt,
            route: None,
            origin: None,
        });
        self.id
    }

    pub(crate) fn picture_adds(&mut self, adds: add::Adds) {
        self.offered = adds.offered;
        self.read_once = true;
        self.advertised = Some(0);
        self.adds = Some(adds);
    }
}

pub(crate) fn now(s: &App) -> Now {
    #[cfg(test)]
    if let Some(clock) = s.test_clock.as_ref() {
        return Now {
            wall: clock.get(),
            steady: clock.get().max(0) as u64,
        };
    }
    Now {
        wall: s.app_clock_ms(),
        steady: clock::milliseconds(),
    }
}

pub(crate) fn disconnected(data: &mut Data) {
    offer(data, None, false);
}

pub(crate) fn capability(data: &mut Data, epoch: u64, provides: bool, quiet: bool) {
    Shown::quiet(&mut data.computer_add).quiet = provides && quiet;
    offer(data, provides.then_some(epoch), !provides);
}

fn offer(data: &mut Data, epoch: Option<u64>, unsupported: bool) {
    Shown::apply(&mut data.computer_add, |held| {
        let removed = unsupported && (held.offered || held.adds.is_some());
        if removed {
            held.offered = false;
            held.adds = None;
        }
        if held.advertised == epoch {
            return removed;
        }
        if let Some(watch) = held.watch.take() {
            watch.abort();
        }
        held.advertised = epoch;
        held.reader = held.reader.wrapping_add(1);
        held.read_once = false;
        held.retry.clear();
        held.watch_reopens = None;
        held.last_observed_minute = None;
        held.reading = false;
        held.read_again = false;
        held.reread_at = None;
        held.last_wake_read = None;
        true
    });
}

pub(crate) fn open(s: &mut App) -> u64 {
    let now = now(s);
    let route = s
        .live
        .as_ref()
        .and_then(|live| live.consumer.get())
        .map(|conn| (Arc::downgrade(conn), conn.current_epoch()));
    let names = s.data.computer_names().clone();
    let held = &mut *s.data.computer_add;
    if let Some(old) = held.opened.take() {
        held.closed.insert(old.id, old);
    }
    if let Some(id) = held
        .closed
        .iter()
        .rev()
        .find_map(|(&id, opening)| opening.attempt.can_resume_removal().then_some(id))
        && let Some(mut opening) = held.closed.remove(&id)
    {
        opening.attempt.reopen();
        held.opened = Some(opening);
        return id;
    }
    held.id += 1;
    let question = held.adds.iter().flat_map(|adds| &adds.adds).find(|row| {
        row.step == add::Step::Asking
            && row.ends_at_ms.is_some_and(|at| at > now.wall)
            && row.approved_by.as_ref().is_some_and(|by| by.this_computer)
            && held
                .closed
                .values()
                .all(|closed| closed.attempt.request() != Some(&row.request))
    });
    let attempt = Attempt::named(names);
    let attempt = match question.cloned() {
        Some(row) => attempt.with_question(row, now),
        None => attempt,
    };
    held.opened = Some(Opened {
        id: held.id,
        attempt,
        route,
        origin: None,
    });
    held.id
}

pub(crate) fn enter(
    s: &mut App,
    id: u64,
    tx: &Tx,
    apply: impl FnOnce(&mut Attempt, Now) -> Vec<Next>,
) {
    let now = now(s);
    let origin = s.windows.id_of(tx.window_key());
    let route = s
        .live
        .as_ref()
        .and_then(|live| live.consumer.get())
        .map(|conn| (Arc::downgrade(conn), conn.current_epoch()));
    update(&mut s.data, id, |attempt| apply(attempt, now));
    let pending = std::mem::take(&mut Shown::quiet(&mut s.data.computer_add).due);
    for (opening, next) in pending {
        if opening == id
            && let Next::Write(change) = next
        {
            if let Some(opened) = Shown::quiet(&mut s.data.computer_add).at(id) {
                opened.route.clone_from(&route);
                opened.origin = Some(origin);
            }
            write(s, id, change);
        } else {
            Shown::quiet(&mut s.data.computer_add)
                .due
                .push((opening, next));
        }
    }
    s.wake_for_poll();
}

fn update(data: &mut Data, id: u64, apply: impl FnOnce(&mut Attempt) -> Vec<Next>) {
    let names = Shown::peek(&data.computer_names);
    Shown::apply(&mut data.computer_add, |held| {
        let visible = held.opened.as_ref().is_some_and(|opening| opening.id == id);
        let Some(opened) = held.at(id) else {
            return false;
        };
        let before = visible.then(|| {
            (
                opened.attempt.page(),
                opened.attempt.sentence().map(str::to_owned),
            )
        });
        opened.attempt.refresh_names(names);
        let due = apply(&mut opened.attempt);
        let changed = before.is_some_and(|before| {
            before.0 != opened.attempt.page() || before.1.as_deref() != opened.attempt.sentence()
        });
        held.due
            .extend(due.into_iter().map(|do_next| (id, do_next)));
        changed
    });
}

fn arrived(data: &mut Data, reader: u64, now: Now, reply: Option<add::Adds>, fresh: bool) {
    if Shown::peek(&data.computer_add).reader != reader {
        return;
    }
    // A read already in flight when the confirm lost its answer could still
    // contain the old question. Only the next one settles that confirm.
    let after_write = fresh && !Shown::peek(&data.computer_add).read_again;
    let first_read = fresh && reply.is_some() && !Shown::peek(&data.computer_add).read_once;
    Shown::apply(&mut data.computer_add, |held| {
        if fresh {
            held.reading = false;
            if reply.is_some() {
                held.retry.answered(&ReadAgain::Offer);
            } else if !held.read_once {
                held.retry.failed(ReadAgain::Offer, Instant::now());
            }
        } else {
            held.retry.answered(&ReadAgain::Watch);
        }
        let Some(reply) = &reply else { return false };
        // A watch can withdraw the offer, but not stand in for the first
        // explicit read that lets the person open the dialog on this link.
        let update_offer = fresh || held.read_once || !reply.offered;
        let offer_changed = update_offer && held.offered != reply.offered;
        if update_offer {
            held.offered = reply.offered;
        }
        if fresh {
            held.read_once = true;
        }
        if held.adds.as_ref() == Some(reply) {
            return first_read || offer_changed;
        }
        held.adds = Some(reply.clone());
        true
    });
    let Some(reply) = reply else { return };
    let held = Shown::peek(&data.computer_add);
    let ids = held
        .opened
        .iter()
        .map(|opened| opened.id)
        .chain(held.closed.keys().copied())
        .collect::<Vec<_>>();
    for id in ids {
        update(data, id, |attempt| {
            let mut out = attempt.observe(now, &reply, after_write);
            if first_read {
                out.extend(attempt.online(now));
            }
            if after_write {
                out.extend(attempt.woke(now));
            }
            out
        });
    }
}

fn read(s: &mut App, epoch: u64, after_write: bool) {
    let Some(live) = s.live.as_ref() else { return };
    let Some(consumer) = live.consumer.get().cloned() else {
        return;
    };
    let held = Shown::quiet(&mut s.data.computer_add);
    if consumer.current_epoch() != epoch {
        return;
    }
    if held.reading {
        held.read_again |= after_write;
        return;
    }
    held.read_again = false;
    held.reading = true;
    held.retry.begin(&ReadAgain::Offer);
    let reader = held.reader;
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let (target, identity, body) = wire::request(Op::CallosumComputerAddRead, &json!({}));
        let adds = wire::call(&consumer, target, identity, body, wire::call_options())
            .await
            .ok()
            .and_then(|bytes| add::adds(&bytes));
        if consumer.current_epoch() == epoch {
            out.change_at(move |data, wall| {
                arrived(
                    data,
                    reader,
                    Now {
                        wall,
                        steady: clock::milliseconds(),
                    },
                    adds,
                    true,
                )
            });
        }
    });
}

fn follow(s: &mut App, epoch: u64) {
    let Some(live) = s.live.as_ref() else { return };
    let Some(consumer) = live.consumer.get().cloned() else {
        return;
    };
    let held = Shown::quiet(&mut s.data.computer_add);
    if consumer.current_epoch() != epoch || !held.watches(Instant::now()) {
        return;
    }
    held.watch_reopens = None;
    held.retry.begin(&ReadAgain::Watch);
    let reader = held.reader;
    let out = live.out.clone();
    let task = live.runtime.spawn(async move {
        let (target, identity, body) = wire::request(Op::CallosumComputerAddWatch, &json!({}));
        let end = match consumer
            .subscribe(target, identity, body, SubscribeOptions::default())
            .await
        {
            Ok(mut watch) => {
                while let Some(bytes) = watch.events().recv().await {
                    if consumer.current_epoch() != epoch {
                        return;
                    }
                    if let Some(adds) = add::adds(bytes.as_ref())
                        && !out.change_at(move |data, wall| {
                            arrived(
                                data,
                                reader,
                                Now {
                                    wall,
                                    steady: clock::milliseconds(),
                                },
                                Some(adds),
                                false,
                            )
                        })
                    {
                        return;
                    }
                }
                wire::ended(&mut watch).await
            }
            Err(error) => Err(error),
        };
        if consumer.current_epoch() == epoch {
            out.change(move |data| {
                let held = Shown::quiet(&mut data.computer_add);
                if held.reader != reader {
                    return;
                }
                held.watch = None;
                let now = Instant::now();
                if end.is_ok() {
                    held.retry.answered(&ReadAgain::Watch);
                    held.watch_reopens = Some(now + wire::REOPEN_AFTER);
                } else {
                    held.retry.failed(ReadAgain::Watch, now);
                }
            });
        }
    });
    held.watch = Some(task.abort_handle());
}

fn write(s: &mut App, id: u64, write: add::Write) {
    // The press did not authorize a new connection. A window that a script
    // drives cannot send even the close of a look-up that began earlier.
    let consumer = s
        .live
        .as_ref()
        .and_then(|live| live.consumer.get())
        .cloned();
    let route = Shown::quiet(&mut s.data.computer_add)
        .at(id)
        .and_then(|opened| {
            let origin = opened.origin?;
            Some((opened.route.clone()?, origin))
        });
    let raw = write.op();
    #[cfg(test)]
    if raw == Op::CallosumComputerAddConfirm
        && let Some(hold) = &mut Shown::quiet(&mut s.data.computer_add).test_confirm
    {
        *hold = Some(id);
        return;
    }
    if let Some(((conn, epoch), origin)) = route
        && let Some(live) = s.live.as_ref()
        && let Some(consumer) = consumer.filter(|consumer| {
            consumer.current_epoch() == epoch && Weak::ptr_eq(&conn, &Arc::downgrade(consumer))
        })
        && (if s.windows.ids().contains(&origin) {
            !s.windows.get(origin).gate.looks_only()
        } else {
            s.windows.iter().any(|window| !window.gate.looks_only())
                && raw == Op::CallosumComputerAddDecline
        })
    {
        let out = live.out.clone();
        live.runtime.spawn(async move {
            let answer = write.send(&consumer, epoch).await;
            if raw != Op::CallosumComputerAddDecline {
                out.change_at(move |data, wall| {
                    wrote(
                        data,
                        id,
                        raw,
                        Now {
                            wall,
                            steady: clock::milliseconds(),
                        },
                        answer,
                    )
                });
            }
        });
    } else {
        let now = now(s);
        wrote(&mut s.data, id, raw, now, Err(add::Refusal::not_sent()));
    }
}

#[cfg(test)]
pub(crate) fn hold_confirm(s: &mut App) {
    Shown::quiet(&mut s.data.computer_add).test_confirm = Some(None);
}

#[cfg(test)]
pub(crate) fn confirm_is_out(s: &App) -> bool {
    Shown::peek(&s.data.computer_add)
        .test_confirm
        .flatten()
        .is_some()
}

#[cfg(test)]
pub(crate) fn answer_confirm(s: &mut App, row: add::Row) {
    let id = Shown::quiet(&mut s.data.computer_add)
        .test_confirm
        .take()
        .flatten()
        .expect("a held confirmation");
    let now = now(s);
    wrote(
        &mut s.data,
        id,
        Op::CallosumComputerAddConfirm,
        now,
        Ok(add::Reply::Row(Box::new(row))),
    );
}

fn wrote(data: &mut Data, id: u64, op: Op, now: Now, answer: Result<add::Reply, add::Refusal>) {
    update(data, id, |attempt| match op {
        Op::CallosumComputerAddOpen => attempt.opened(now, answer),
        Op::CallosumComputerAddConfirm => attempt.confirmed(now, answer),
        Op::CallosumComputerAddTakeBack => attempt.taken_back(now, answer),
        _ => Vec::new(),
    });
}

/// Whether any window shows the computers, or the dialog that adds one.
fn looks_at_computers(s: &App) -> bool {
    s.windows.ids().into_iter().any(|window| {
        s.window_holds(&crate::dialog::one_holder::Held::AddComputer, window)
            || s.shown_panes(window)
                .iter()
                .any(|(_, component)| *component == crate::views::Component::Computers)
    })
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    use crate::dialog::one_holder::Held as DialogKind;
    let shown = Shown::version(&s.data.computer_add);
    let held = Shown::peek(&s.data.computer_add);
    let active = held.opened.as_ref().map(|opened| opened.id);
    if let Some(id) = active
        && !s
            .windows
            .ids()
            .into_iter()
            .any(|window| s.window_holds(&DialogKind::AddComputer, window))
    {
        let now = now(s);
        // A window removed by the system grants no new permission. Only a
        // look-up already covered by its Continue press may decline later.
        update(&mut s.data, id, |attempt| {
            if attempt.close_operation().is_none() {
                attempt.close(now)
            } else {
                Vec::new()
            }
        });
        Shown::apply(&mut s.data.computer_add, |held| {
            if let Some(opened) = held.opened.take() {
                held.closed.insert(id, opened);
            }
            true
        });
    }
    let now = now(s);
    if let Some(id) = active
        && Shown::peek(&s.data.computer_add)
            .attempt(id)
            .and_then(Attempt::opening_deadline)
            .is_some_and(|at| at <= now.steady)
    {
        update(&mut s.data, id, |attempt| attempt.opening_elapsed(now));
    }
    let held = Shown::quiet(&mut s.data.computer_add);
    let epoch = held.advertised;
    let pending = std::mem::take(&mut held.due);
    for (id, next) in pending {
        match next {
            Next::Write(change) => write(s, id, change),
            Next::Read => {
                if let Some(epoch) = epoch {
                    read(s, epoch, true);
                }
            }
            next if !matches!(next, Next::Close)
                && active == Some(id)
                && !s.window_holds(&DialogKind::AddComputer, s.windows.id_of(tx.window_key()))
                && s.windows
                    .ids()
                    .into_iter()
                    .any(|window| s.window_holds(&DialogKind::AddComputer, window)) =>
            {
                Shown::quiet(&mut s.data.computer_add).due.push((id, next));
            }
            next => crate::dialog::add_computer::follow(s, id, next, tx),
        }
    }
    let looks = looks_at_computers(s);
    let held = Shown::quiet(&mut s.data.computer_add);
    held.closed.retain(|_, opened| !opened.attempt.is_over());
    let steady = clock::milliseconds();
    if let Some(epoch) = epoch
        && s.model.source == Source::Live
    {
        let at = held
            .opened
            .iter()
            .chain(
                held.closed
                    .values()
                    .filter(|opened| opened.attempt.can_resume_removal()),
            )
            .filter_map(|opened| opened.attempt.wakes_at())
            .min()
            .filter(|at| Some(*at) != held.last_wake_read);
        let read_again = held.read_again && !held.reading;
        let resolving = held
            .opened
            .iter()
            .chain(held.closed.values())
            .any(|opened| opened.attempt.wants_confirm_read());
        let polling = resolving && held.reread_at.is_none_or(|at| at <= steady);
        if !resolving {
            held.reread_at = None;
        } else if polling {
            held.reread_at = Some(steady.saturating_add(30_000));
        }
        let minute = s.model.now.div_euclid(60_000);
        // The window's existing minute tick can jump after sleep. Get a
        // Connected Devices again before advancing the open question’s clock.
        let woke = held.opened.is_some()
            && held
                .last_observed_minute
                .is_some_and(|then| minute.saturating_sub(then) > 1);
        held.last_observed_minute = Some(minute);
        let instant = Instant::now();
        let start = held.reads_offer(instant);
        let wanted = held.quiet || looks || !held.closed.is_empty();
        if !wanted {
            held.rest();
        }
        let watch = wanted && held.watches(instant);
        if let Some(wake) = held
            .retry
            .next()
            .into_iter()
            .chain(held.watch_reopens)
            .min()
            && let Some(wait) = wake.checked_duration_since(instant)
        {
            tx.wake_after(wait);
        }
        if let Some(wake) = held.reread_at.into_iter().chain(at).min() {
            tx.wake_after(Duration::from_millis(wake.saturating_sub(steady).max(200)));
        }
        let due = at.filter(|at| *at <= steady);
        if due.is_some() {
            held.last_wake_read = due;
        }
        if watch {
            follow(s, epoch);
        }
        if start || woke || polling || read_again || due.is_some() {
            read(s, epoch, false);
        }
    }
    shown != Shown::version(&s.data.computer_add)
}
