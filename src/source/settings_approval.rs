//! Reads and writes of Settings' Settings protection page.
//!
//! While Settings is in sight in a window, how approval stands on this
//! computer is read once, and again whenever a setting changes: the list of
//! pages and the lock in Settings' bar need the answer too, not the page
//! alone. Until it is known whether the protection has to be offered, and
//! while it is, it is read with Settings closed too: the title bar's
//! Approvals list has a row for the offer. Opening the review asks the service for its plan, which changes
//! nothing. The review's button passes the input gate and sends one
//! `config.apply`, for exactly the plan shown. Nothing is sent a second time
//! by the app: after a lost answer it only reads how approval stands.

use alfonso_core::panes::settings::approval::{
    self as rules, Answer, Approval, Planned, Read, Request, Served,
};
use alfonso_core::wire::settings::approval::{Turn, approval_of};
use alfonso_core::wire::settings::{digest, lifecycle, said};
use subc_client_rs::SubcConsumer;

use super::{Data, Live};
use crate::shown::Shown;
use crate::state::App;

/// What the page knows, and the calls answers have made due.
#[derive(Default)]
pub(crate) struct Inbox {
    pub(crate) page: Approval,
    /// Calls an answer made due, which the next poll sends: a review's list
    /// read again, a plan to give back.
    outbox: Vec<Request>,
}

#[derive(Default)]
pub(crate) struct Driver {
    /// Whether Settings was in sight at the last poll.
    shown: bool,
    #[cfg(test)]
    pub calls: Option<Vec<Request>>,
}

/// The calls of the service that the published client library,
/// `subc-client-rs`, doesn't have yet. The app reaches the service through
/// that library alone, so nothing is sent for them here, and each answers as
/// a service that doesn't know the call.
///
/// So on every computer the page isn't listed and the lock in Settings' bar
/// keeps its explanation, also with the page switched on
/// ([`rules::on`]). Each function has the name the library will give its
/// call. Once the library has the calls, they go here, and nothing outside
/// this module changes.
mod not_sent_yet {
    use super::*;

    /// Which program files the service would start. Asked about no module,
    /// a service that answers keeps updates working while approval is on.
    pub(super) async fn config_program_check(_: &SubcConsumer, _modules: Vec<String>) -> Served {
        Served::No
    }

    /// The plan that turns approval on. Its reply is read with `plan_of` and
    /// [`rules::planned`].
    pub(super) async fn config_stamp(_: &SubcConsumer) -> Planned {
        Planned::Failed(lifecycle::NOT_SERVED.into())
    }

    /// The plan that turns approval off, read the same way.
    pub(super) async fn config_unstamp(_: &SubcConsumer) -> Planned {
        Planned::Failed(lifecycle::NOT_SERVED.into())
    }
}

/// Whether Settings is in sight in a window, while the app can read.
fn wanted(s: &App) -> bool {
    can_read(s) && crate::panes::settings::in_sight(s)
}

/// Whether the app is linked and has a window on the screen. A window that
/// only shows sample data reads nothing.
fn can_read(s: &App) -> bool {
    if !rules::on(s.sample()) {
        return false;
    }
    #[cfg(test)]
    if s.settings_approval.calls.is_some() {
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

    fn send(&mut self, live: Option<&Live>, request: Request) {
        #[cfg(test)]
        if let Some(calls) = &mut self.calls {
            calls.push(request);
            return;
        }
        let Some(live) = live else { return };
        let Some(consumer) = live.consumer.get().cloned() else {
            return;
        };
        let out = live.out.clone();
        match request {
            Request::Read { serial } => {
                live.runtime.spawn(async move {
                    let read = read(&consumer).await;
                    out.change(move |data| take_read(data, serial, read));
                });
            }
            Request::Plan { review, turn } => {
                live.runtime.spawn(async move {
                    let answer = match turn {
                        Turn::On => not_sent_yet::config_stamp(&consumer).await,
                        Turn::Off => not_sent_yet::config_unstamp(&consumer).await,
                    };
                    out.change(move |data| take_planned(data, review, answer));
                });
            }
            Request::Apply { digest: plan } => {
                let Ok(sent) = digest(&plan) else { return };
                live.runtime.spawn(async move {
                    let result = consumer.config_apply(sent).await.map(|_| ());
                    if let Err(error) = &result {
                        alfonso_core::log_line!(
                            "settings: turning settings protection on or off: {error}"
                        );
                    }
                    let answer = rules::apply_answer(result.as_ref().copied());
                    out.change(move |data| take_answer(data, &plan, answer));
                });
            }
            Request::Discard(plan) => {
                let Ok(plan) = digest(&plan) else { return };
                // Pending plans expire, so there is nothing to retry.
                live.runtime.spawn(async move {
                    if let Err(error) = consumer.config_plan_discard(plan).await {
                        alfonso_core::log_line!("settings: discarding a plan: {error}");
                    }
                });
            }
        }
    }
}

/// The three questions, one after the other. A service that doesn't keep
/// updates working with approval on is asked nothing more: the page isn't
/// listed then.
async fn read(consumer: &SubcConsumer) -> Read {
    let served = not_sent_yet::config_program_check(consumer, Vec::new()).await;
    if served == Served::No {
        return Read {
            served,
            status: Err(lifecycle::NOT_SERVED.into()),
            prompt: None,
        };
    }
    let status = match consumer.config_status().await {
        Ok(status) => approval_of(status).map_err(|error| {
            alfonso_core::log_line!("settings: an unreadable status: {error}");
            lifecycle::UNREADABLE.to_owned()
        }),
        Err(error) => {
            alfonso_core::log_line!("settings: reading whether approval is on: {error}");
            Err(said(&error))
        }
    };
    let prompt = match consumer.server_describe().await {
        Ok(described) => described.operator_prompt,
        Err(error) => {
            alfonso_core::log_line!("settings: reading whether the person can be asked: {error}");
            None
        }
    };
    Read {
        served,
        status,
        prompt,
    }
}

fn change(data: &mut Data, with: impl FnOnce(&mut Approval) -> Option<Request>) {
    Shown::apply(&mut data.settings_approval, |inbox| {
        let next = with(&mut inbox.page);
        inbox.outbox.extend(next);
        true
    });
}

pub(crate) fn take_read(data: &mut Data, serial: u64, read: Read) {
    Shown::apply(&mut data.settings_approval, |inbox| {
        inbox.page.read_answered(serial, read)
    });
}

pub(crate) fn take_planned(data: &mut Data, review: u64, answer: Planned) {
    change(data, |page| page.planned(review, answer));
}

pub(crate) fn take_answer(data: &mut Data, plan: &str, answer: Answer) {
    change(data, |page| page.answered(plan, answer));
}

/// A setting changed somewhere, or approval was turned on or off: the page
/// reads again.
pub(crate) fn read_again(data: &mut Data) {
    Shown::apply(&mut data.settings_approval, |inbox| inbox.page.recheck());
}

/// Starts the read that is due while Settings is in sight, sends the calls
/// answers made due, and closes this window's review once it is over.
/// Returns whether anything changed.
pub(crate) fn poll(s: &mut App, tx: &mut rune::Tx) -> bool {
    let wanted = wanted(s);
    let mut changed = false;
    let came = wanted && !s.settings_approval.shown;
    if Shown::peek(&s.settings_approval).shown != wanted {
        Shown::quiet(&mut s.settings_approval).shown = wanted;
    }
    if came {
        // A change made while Settings was closed may not have reached a
        // watch.
        read_again(&mut s.data);
        changed = true;
    }
    let page = &Shown::peek(&s.data.settings_approval).page;
    let reads = wanted || page.unsettled() || (page.undecided() && can_read(s));
    if s.settings_approval.linked(s.live.as_ref()) {
        let mut requests = Vec::new();
        if !Shown::peek(&s.data.settings_approval).outbox.is_empty() {
            requests = std::mem::take(&mut Shown::quiet(&mut s.data.settings_approval).outbox);
        }
        if reads {
            Shown::apply(&mut s.data.settings_approval, |inbox| {
                let read = inbox.page.begin_read();
                let started = read.is_some();
                requests.extend(read);
                started
            });
        }
        for request in requests {
            Shown::quiet(&mut s.settings_approval).send(s.live.as_ref(), request);
        }
    }
    if !Shown::peek(&s.data.settings_approval).page.review_open()
        && matches!(
            Shown::peek(&s.windows.get(tx.window_key()).dialog),
            Some(crate::dialog::Dialog::SettingsApproval(_))
        )
    {
        crate::dialog::close(s, tx);
        changed = true;
    }
    changed
}

fn send_now(s: &mut App, with: impl FnOnce(&mut Approval) -> Option<Request>) {
    let mut request = None;
    Shown::apply(&mut s.data.settings_approval, |inbox| {
        request = with(&mut inbox.page);
        true
    });
    if let Some(request) = request {
        Shown::quiet(&mut s.settings_approval).send(s.live.as_ref(), request);
    }
    s.wake_for_poll();
}

/// The page's button: asks for the review of turning approval on or off.
/// Whether one shows now.
pub(crate) fn open_review(s: &mut App, turn: Turn) -> bool {
    if !s.settings_approval.linked(s.live.as_ref()) && !s.sample() {
        return false;
    }
    send_now(s, |page| page.open(turn));
    s.data.settings_approval.page.review_open()
}

/// The review was closed: a plan nobody pressed for is given back.
pub(crate) fn close_review(s: &mut App) {
    if s.data.settings_approval.page.review_open() {
        send_now(s, Approval::close);
    }
}

/// Reads the review's list again, or how approval stands.
pub(crate) fn try_again(s: &mut App) {
    send_now(s, Approval::again);
}

/// The page's Try again: reads how approval stands.
pub(crate) fn recheck(s: &mut App) {
    read_again(&mut s.data);
    s.wake_for_poll();
}

/// "Not now" on the notice that offers the protection: it is kept on this
/// computer, and nothing is sent.
pub(crate) fn decline_invite(s: &mut App) {
    let mut new = false;
    Shown::apply(&mut s.data.settings_approval, |inbox| {
        new = inbox.page.decline_invite();
        new
    });
    if new {
        s.save_settings_offer();
    }
}

/// Takes the "Not now" of an earlier day, before the first read.
pub(crate) fn declined_before(s: &mut App) {
    Shown::apply(&mut s.data.settings_approval, |inbox| {
        inbox.page.decline_invite()
    });
}

/// A press of the review's button: sends exactly the plan it shows, once,
/// if the input gate lets this press through.
pub(crate) fn press(s: &mut App, control: &str, tx: &rune::Tx) {
    let Some(operation) = s.data.settings_approval.page.operation() else {
        return;
    };
    if tx.key_repeat() || !s.settings_approval.linked(s.live.as_ref()) {
        return;
    }
    if !s.allows(control, &operation, tx) {
        return;
    }
    send_now(s, |page| page.send(&operation));
}
