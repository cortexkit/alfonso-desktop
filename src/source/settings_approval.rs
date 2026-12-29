//! Reads and writes of Settings' Settings protection page.
//!
//! While Settings or the command list is in sight in a window, how approval
//! stands on this computer is read once, and again whenever a setting changes:
//! the list of pages, the page's row in the command list and the lock in
//! Settings' bar need the answer too, not the page alone. Until it is known whether the protection has to be offered, and
//! while it is, it is read with Settings closed too: the title bar's
//! Approvals list has a row for the offer. Opening the review asks the service
//! for its plan, which changes nothing. The review's button passes the input gate and sends one
//! `config.apply`, for exactly the plan shown. Nothing is sent a second time
//! by the app: after a lost answer it only reads how approval stands.

use alfonso_core::panes::settings::approval::{
    self as rules, Answer, Approval, Planned, Read, Request, Served,
};
use alfonso_core::wire::not_offered;
use alfonso_core::wire::settings::approval::{Turn, approval_of, installation};
use alfonso_core::wire::settings::safety::levels_of;
use alfonso_core::wire::settings::{digest, lifecycle, plan_of, said};
use subc_client_rs::{CallError, SubcConsumer};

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

/// Which program files the service would start, asked about no module: a
/// service that answers keeps updates working while the protection is on.
async fn served(consumer: &SubcConsumer) -> Served {
    match consumer.config_program_check(Vec::new()).await {
        Ok(_) => Served::Yes,
        Err(CallError::Module(body)) if not_offered(&body.code) => Served::No,
        Err(error) => {
            alfonso_core::log_line!("settings: reading whether protection is offered: {error}");
            Served::Unknown
        }
    }
}

/// The review of turning the protection on or off, which changes nothing.
async fn plan(consumer: &SubcConsumer, turn: Turn) -> Planned {
    let view = match turn {
        Turn::On => consumer.config_stamp().await,
        Turn::Off => consumer.config_unstamp().await,
    };
    match view.map(plan_of) {
        Ok(Ok(plan)) => rules::planned(Ok(plan)),
        Ok(Err(error)) => {
            alfonso_core::log_line!("settings: an unreadable protection plan: {error}");
            Planned::Failed(lifecycle::UNREADABLE.into())
        }
        Err(error) => {
            alfonso_core::log_line!("settings: planning settings protection {turn:?}: {error}");
            rules::planned(Err(&error))
        }
    }
}

/// Whether Settings is in sight in a window, or the command list, which has a
/// row for the page, while the app can read.
fn wanted(s: &App) -> bool {
    let listing = |window| crate::panes::commands::is_open(s, window);
    can_read(s) && (crate::panes::settings::in_sight(s) || s.windows.ids().into_iter().any(listing))
}

/// Whether the app is linked and has a window on the screen. A window that
/// only shows sample data reads nothing.
fn can_read(s: &App) -> bool {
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
                    let answer = plan(&consumer, turn).await;
                    // The separate safety comparison explains the settings. It
                    // cannot change the plan or the digest the person approves.
                    let needs_words = matches!(&answer, Planned::Plan(plan)
                        if turn == Turn::On && installation(plan).differences.iter()
                            .any(|row| row.code == "looser_than_balanced"));
                    let levels = if needs_words {
                        match consumer.config_safety_levels().await {
                            Ok(reply) => levels_of(reply)
                                .map(Box::new)
                                .map_err(|error| {
                                    alfonso_core::log_line!(
                                        "settings: reading the safety comparison: {error}"
                                    )
                                })
                                .ok(),
                            Err(error) => {
                                alfonso_core::log_line!(
                                    "settings: asking for the safety comparison: {error}"
                                );
                                None
                            }
                        }
                    } else {
                        None
                    };
                    out.change(move |data| {
                        change(data, |page| {
                            page.planned_with_levels(review, answer, levels)
                        })
                    });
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
    let served = served(consumer).await;
    if served == Served::No {
        return Read {
            served,
            status: Err(lifecycle::NOT_SERVED.into()),
            prompt: None,
            can_turn_on: false,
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
    let (prompt, can_turn_on) = match lifecycle::describe_typed(consumer).await {
        Ok(described) => (described.operator_prompt, described.settings_protection),
        Err(error) => {
            alfonso_core::log_line!("settings: reading whether the person can be asked: {error}");
            (None, false)
        }
    };
    Read {
        served,
        status,
        prompt,
        can_turn_on,
    }
}

fn change<R: IntoIterator<Item = Request>>(data: &mut Data, with: impl FnOnce(&mut Approval) -> R) {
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

#[cfg(test)]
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
    if matches!(
        Shown::peek(&s.windows.get(tx.window_key()).dialog),
        Some(crate::dialog::Dialog::SettingsApproval(_))
    ) {
        let page = &Shown::peek(&s.data.settings_approval).page;
        let (open, news) = (page.review_open(), page.trouble_unseen());
        if !open {
            crate::dialog::close(s, tx);
            changed = true;
        } else if news {
            // The button is in the foot, so the person can have pressed it from
            // anywhere in the list.
            Shown::quiet(&mut s.data.settings_approval)
                .page
                .trouble_shown();
            tx.scroll_into_view(crate::panes::settings::approval_review::TROUBLE);
        }
    }
    changed
}

fn send_now<R: IntoIterator<Item = Request>>(s: &mut App, with: impl FnOnce(&mut Approval) -> R) {
    let mut requests = None;
    Shown::apply(&mut s.data.settings_approval, |inbox| {
        requests = Some(with(&mut inbox.page));
        true
    });
    for request in requests.into_iter().flatten() {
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
