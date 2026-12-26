//! Sends what the question whether Fonsos may use a paid key by themselves
//! asks for, and holds what came back, for every window: the reads of
//! routing's page, the vault's list of entries, and one answer's calls
//! (`route.settings_page`, `config.plan`, `config.apply`). What is asked,
//! and when, is worked out in core ([`Question`]).
//!
//! One watch of the vault's list stays open while this computer's own
//! connection is up and routing serves its page there, because a key can
//! also arrive without this app. It says only that something changed.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use alfonso_core::panes::settings::routing_page::draft::LinkId;
use alfonso_core::panes::settings::routing_page::paid_choice::{
    Entries, Question, Request, Turn, account_of,
};
use alfonso_core::panes::settings::routing_page::save::{ApplyAnswer, PlanAnswer};
use alfonso_core::wire::routing_page::{self as wire, Failure, Page};
use alfonso_core::wire::settings::{Edit, digest, lifecycle};
use alfonso_core::wire::{self as daemon, Op, connectors};
use subc_client_rs::{CallError, SubcConsumer, SubscribeOptions};

use super::{Data, module, settings};
use crate::dialog::{Dialog, paid_choice as dialog};
use crate::shown::Shown;
use crate::state::{App, WindowId};

/// How long after the watch of the vault's list ended it is opened again. The
/// pause doubles each time the vault gave no word, up to about five minutes:
/// it may be starting again, or not be there at all.
const WATCH_AGAIN: Duration = Duration::from_secs(10);
const WATCH_DOUBLES: u8 = 5;

/// What came back, by the number of the request it answers.
pub(crate) enum Answer {
    Page(u64, Instant, Box<Result<Page, Failure>>),
    Keys(u64, Option<Entries>),
    Planned(u64, PlanAnswer),
    Applied(u64, ApplyAnswer),
}

#[derive(Default)]
pub(crate) struct Paid {
    question: Question,
    watch: Watch,
    /// The window whose press gave the answer under way.
    pressed_in: Option<WindowId>,
    /// Stands in for the connection in a test: each request is kept here
    /// instead of sent, and the test answers it ([`take`]).
    #[cfg(test)]
    pub(crate) calls: Option<Vec<Request>>,
}

/// The watch of the vault's list, on one connection.
#[derive(Default)]
struct Watch {
    link: Option<LinkId>,
    open: bool,
    /// When it may be opened again after it ended.
    again: Option<Instant>,
    tries: u8,
}

/// The question, for a place that shows it.
pub(crate) fn question(s: &App) -> &Question {
    &s.data.routing_page.paid.question
}

/// How many entries the question adds to what needs attention: one while no
/// task can run by itself, however many keys wait for an answer.
pub(crate) fn needs_attention(s: &App) -> usize {
    usize::from(question(s).refused().is_some())
}

/// Tells the question something that happened, and has it asked for what
/// that makes due.
fn tell(s: &mut App, happened: impl FnOnce(&mut Question)) {
    happened(&mut Shown::quiet(&mut s.data.routing_page).paid.question);
    s.wake_for_poll();
}

/// A key was saved in this app's own dialog. `account` is what routing will
/// call it.
pub(crate) fn key_saved(s: &mut App, account: String) {
    let now = super::now(s);
    tell(s, |question| question.key_saved(account, now));
}

/// No dialog opens by itself for a key saved before.
pub(crate) fn moved_on(s: &mut App) {
    tell(s, Question::moved_on);
}

/// A place that shows the question came into sight, or the key it is about
/// changed.
pub(crate) fn read_again(s: &mut App) {
    tell(s, Question::read_again);
}

/// Whether the dialog may still open for the key that was just saved.
pub(crate) fn may_open(s: &App) -> bool {
    Shown::peek(&s.data.routing_page).paid.question.may_open()
}

/// The plan the dialog opens for now, once.
pub(crate) fn opens(s: &mut App) -> Option<String> {
    let now = super::now(s);
    Shown::quiet(&mut s.data.routing_page)
        .paid
        .question
        .opens(now)
}

/// The dialog about a plan opened.
pub(crate) fn opened(s: &mut App) {
    Shown::quiet(&mut s.data.routing_page)
        .paid
        .question
        .opened();
}

/// The vault said that its list may have changed.
pub(crate) fn vault_changed(data: &mut Data) {
    Shown::quiet(&mut data.routing_page)
        .paid
        .question
        .keys_changed();
}

/// Routing's settings may have changed.
pub(super) fn settings_changed(data: &mut Data) {
    Shown::quiet(&mut data.routing_page)
        .paid
        .question
        .read_again();
}

/// A press of an answer about `plan` on `control`: starts its one chain of
/// calls, if the input gate lets this press through.
pub(crate) fn press(s: &mut App, plan: &str, on: bool, control: &str, tx: &rune::Tx) {
    let inbox = Shown::peek(&s.data.routing_page);
    // Subconscious names equal plans by one digest, so an answer and a save
    // of the page never plan at the same time.
    if tx.key_repeat() || inbox.save.runs() || !sends(s) || !here(s) {
        return;
    }
    let Some(operation) = inbox.paid.question.operation(plan, on) else {
        return;
    };
    if !s.allows(control, &operation, tx) {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    Shown::apply(&mut s.data.routing_page, |inbox| {
        let started = inbox.paid.question.answer(plan, on, &operation);
        if started {
            inbox.paid.pressed_in = Some(window);
        }
        started
    });
    travel(s);
}

/// Whether the app may ask for anything at all. A window drawn for a picture
/// or driven by a script asks for nothing.
fn sends(s: &App) -> bool {
    #[cfg(test)]
    {
        let inbox = Shown::peek(&s.data.routing_page);
        if inbox.paid.calls.is_some() {
            return s.run().has_real_window();
        }
        // A test of the page itself answers only what the page asks.
        if inbox.calls.is_some() {
            return false;
        }
    }
    super::sends(s) && s.run().has_real_window()
}

fn here(s: &App) -> bool {
    #[cfg(test)]
    if Shown::peek(&s.data.routing_page).paid.calls.is_some() {
        return s.data.link.is_connected();
    }
    super::here(s)
}

/// Whether routing serves its page here. None while the modules are listed
/// again.
fn serves(s: &App) -> Option<bool> {
    let names = Shown::peek(&s.data.module_names);
    (!names.relisting()).then(|| names.routing_page())
}

/// Sends what is due, keeps the watch of the vault's list open, and brings a
/// saved answer to its dialog. Returns whether anything shown may have
/// changed.
pub(super) fn poll(s: &mut App, tx: &mut rune::Tx) -> bool {
    if !sends(s) {
        return false;
    }
    let turn = travel(s);
    let watch = follow_vault(s);
    if let Some(wait) = [turn.wake, watch].into_iter().flatten().min() {
        tx.wake_after(wait);
    }
    let settled = settle(s);
    dialog::poll(s, tx);
    turn.changed || settled
}

/// Sends everything that is due. Called at every poll and after a press.
fn travel(s: &mut App) -> Turn {
    let (now, here, serves) = (super::now(s), here(s), serves(s));
    let mut turn = Turn::default();
    Shown::apply(&mut s.data.routing_page, |inbox| {
        let link = inbox.draft.link();
        turn = inbox.paid.question.poll(now, here, link, serves);
        turn.changed
    });
    for request in std::mem::take(&mut turn.requests) {
        send(s, request);
    }
    turn
}

/// Closes the dialogs whose question is over: an answer was saved, or
/// somebody decided elsewhere. After a yes, the dialog that gave it turns to
/// its last page.
fn settle(s: &mut App) -> bool {
    let paid = &mut Shown::quiet(&mut s.data.routing_page).paid;
    let finished = paid.question.take_finished();
    // Kept until that answer has ended.
    let pressed_in = finished.as_ref().and_then(|_| paid.pressed_in.take());
    let mut changed = false;
    for window in s.windows.ids() {
        let Some(Dialog::PaidChoice(opened)) = s.windows.get(window).dialog.as_ref() else {
            continue;
        };
        if opened.answered() {
            continue;
        }
        let plan = opened.plan();
        let said_yes = finished
            .as_ref()
            .is_some_and(|(about, on)| about == plan && *on)
            && pressed_in == Some(window);
        let over = Shown::peek(&s.data.routing_page).paid.question.over(plan);
        if said_yes {
            dialog::said_yes(s, window);
        } else if over {
            s.close_dialog(window);
        } else {
            continue;
        }
        changed = true;
    }
    changed
}

/// Makes `request`'s call, or keeps it for the test that stands in for the
/// connection.
fn send(s: &mut App, request: Request) {
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.data.routing_page).paid.calls {
        calls.push(request);
        return;
    }
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    let Some(consumer) = live.consumer.get().cloned() else {
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        if let Some(answer) = ask(&consumer, request).await {
            out.change(move |data| take(data, answer));
        }
    });
}

async fn ask(consumer: &SubcConsumer, request: Request) -> Option<Answer> {
    Some(match request {
        Request::Page { id, query } => {
            let reply = wire::read_page(consumer, &query).await;
            let reply = super::logged("the question about a paid key", reply);
            Answer::Page(id, Instant::now(), Box::new(reply))
        }
        Request::Keys { id } => Answer::Keys(id, keys(consumer).await),
        Request::Plan {
            id,
            generation,
            edits,
        } => {
            let bases = BTreeMap::from([(module().to_owned(), generation)]);
            let edits = edits.iter().map(Edit::config_edit).collect();
            let reply = consumer.config_plan(Some(bases), Some(edits)).await;
            Answer::Planned(id, PlanAnswer::of(reply))
        }
        Request::Apply { id, digest: plan } => Answer::Applied(
            id,
            match digest(&plan) {
                Ok(plan) => ApplyAnswer::of(consumer.config_apply(plan).await),
                // Nothing was sent.
                Err(_) => ApplyAnswer::Refused(lifecycle::UNREADABLE.into()),
            },
        ),
        Request::Discard { digest: plan } => {
            // Pending plans expire, so there is nothing to retry.
            if let Ok(plan) = digest(&plan)
                && let Err(error) = consumer.config_plan_discard(plan).await
            {
                alfonso_core::log_line!(
                    "routing settings: giving a plan back failed ({})",
                    error.code().unwrap_or("no answer")
                );
            }
            return None;
        }
    })
}

/// The entries in the vault's list.
async fn keys(consumer: &SubcConsumer) -> Option<Entries> {
    let (target, identity, body) = daemon::request(Op::ConnectorsList, &serde_json::json!({}));
    let reply = daemon::call(consumer, target, identity, body, daemon::call_options()).await;
    let rows = connectors::decode_list(&reply.ok()?).ok()?;
    let entry = |row: connectors::Connector| {
        let account = account_of(row.account_id.as_deref(), &row.id).to_owned();
        (row.id, account)
    };
    Some(rows.into_iter().map(entry).collect())
}

pub(crate) fn take(data: &mut Data, answer: Answer) {
    let now = settings(&data.settings, &data.settings_reads, &data.module_names);
    let shown_elsewhere = |digest: &str| now.review.named_elsewhere(now.state, digest);
    Shown::apply(&mut data.routing_page, |inbox| {
        let question = &mut inbox.paid.question;
        match answer {
            Answer::Page(id, at, reply) => question.page_answered(id, at, *reply),
            Answer::Keys(id, ids) => question.keys_answered(id, ids),
            Answer::Planned(id, plan) => question.planned(id, plan, shown_elsewhere),
            Answer::Applied(id, applied) => question.applied(id, applied),
        }
    });
}

/// Keeps the watch of the vault's list open on the connection there is.
/// Returns when to come back for it.
fn follow_vault(s: &mut App) -> Option<Duration> {
    let up = here(s) && serves(s) == Some(true);
    #[cfg(test)]
    if Shown::peek(&s.data.routing_page).paid.calls.is_some() {
        return None;
    }
    let inbox = Shown::quiet(&mut s.data.routing_page);
    let (link, watch) = (inbox.draft.link(), &mut inbox.paid.watch);
    if watch.link != Some(link) {
        *watch = Watch {
            link: Some(link),
            ..Watch::default()
        };
    }
    if !up || watch.open {
        return None;
    }
    let now = Instant::now();
    if let Some(wait) = watch.again.and_then(|at| at.checked_duration_since(now))
        && !wait.is_zero()
    {
        return Some(wait);
    }
    let live = Shown::peek(&s.live).as_ref()?;
    let consumer = live.consumer.get().cloned()?;
    watch.open = true;
    watch.again = None;
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let news = out.clone();
        let ended = watch_vault(&consumer, move || {
            news.change(move |data| {
                let watch = &mut Shown::quiet(&mut data.routing_page).paid.watch;
                if watch.link == Some(link) {
                    watch.tries = 0;
                    vault_changed(data);
                }
            });
        })
        .await;
        if let Err(error) = ended {
            alfonso_core::log_line!(
                "routing settings: the watch of the vault's list ended ({})",
                error.code().unwrap_or("no answer")
            );
        }
        out.change(move |data| {
            let watch = &mut Shown::quiet(&mut data.routing_page).paid.watch;
            if watch.link == Some(link) {
                watch.open = false;
                watch.again = Some(Instant::now() + WATCH_AGAIN * (1 << watch.tries));
                watch.tries = (watch.tries + 1).min(WATCH_DOUBLES);
            }
        });
    });
    None
}

/// Calls `news` once the watch is open, since the list may have changed
/// before, and then for each notice.
async fn watch_vault(consumer: &SubcConsumer, news: impl Fn()) -> Result<(), CallError> {
    let (target, identity, body) = daemon::request(Op::ConnectorsWatch, &serde_json::json!({}));
    let route = consumer
        .open_route(target, identity, daemon::call_options())
        .await?;
    let mut watch = consumer
        .subscribe_route(&route, body, SubscribeOptions::default())
        .await?;
    news();
    while watch.events().recv().await.is_some() {
        news();
    }
    daemon::ended(&mut watch).await
}

/// How far a scene's picture has the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    Asked,
    Saving(bool),
    /// The apply's answer was lost.
    Lost,
}

/// For a scene: the question as routing would have answered it with `page`,
/// and an answer about `plan` as far as `stage`. A scene's window sends
/// nothing, so it stays as it is.
pub(crate) fn sample(data: &mut Data, page: &Page, plan: &str, stage: Stage) {
    Shown::apply(&mut data.routing_page, |inbox| {
        let (now, link) = (Instant::now(), inbox.draft.link());
        let question = &mut inbox.paid.question;
        let turn = |question: &mut Question| question.poll(now, true, link, Some(true)).requests;
        for request in turn(question) {
            if let Request::Page { id, .. } = request {
                question.page_answered(id, now, Ok(page.clone()));
            }
        }
        let on = match stage {
            Stage::Asked => return true,
            Stage::Saving(on) => on,
            Stage::Lost => true,
        };
        if let Some(operation) = question.operation(plan, on) {
            question.answer(plan, on, &operation);
        }
        if stage == Stage::Lost {
            question.sample_lost();
        }
        true
    });
}
