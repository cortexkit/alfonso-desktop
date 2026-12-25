//! The reads and writes behind Install MCP server · stdio, apart from any
//! window. An open dialog says which reads it waits for
//! (`crate::dialog::add_server::stdio`), and the app's poll sends them:
//!
//! - the list of the adapter that runs local programs, for the sandboxes this
//!   computer offers, and after a save for the program itself. While a dialog
//!   is open the adapter's watch is followed too, and each of its events has
//!   the list read again;
//! - the adapter's settings (`config.show`) and Service Connections'
//!   overview, for the names in use, and after a save the settings for what
//!   was saved;
//! - `config.status`, which says whether a program can be given a saved key;
//! - the vault's list, for a key that a save which stopped has kept.
//!
//! One press on Save program, once the input gate let it through, goes from
//! here in core's order (`stdio::save::Saves`): the create of each new key,
//! one `config.plan` and one `config.apply`. The two settings calls go
//! through Settings' own driver (`source::settings_safety`). Core judges each
//! answer and names what goes next; nothing here sends a write by itself, or
//! twice. A press belongs to the opening that made it: once that opening is
//! gone, [`sweep`] tells core before anything else happens, and nothing more
//! of the press goes.
//!
//! The Catalog's side of a program that is installed already reads the same
//! list and settings, and changes the program's sandbox: that is [`side`].
//!
//! All of it asks this computer's own modules, never a paired one's. A
//! read's answer goes to the opening that asked, and one that comes after
//! the daemon link changed goes nowhere. The log gets only what failed:
//! never a name, a path or a value.

use std::collections::{BTreeMap, VecDeque};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::time::{Duration, Instant};

use alfonso_core::panes::catalog::add_server::stdio::save::{self, Approval, Report, Saves, Step};
use alfonso_core::panes::catalog::add_server::stdio::variables::{RowId, StatusTaken, Variables};
use alfonso_core::panes::catalog::add_server::stdio::{Asked, install};
use alfonso_core::panes::settings::safety::{Answer as Applied, Planned, Request as Settings};
use alfonso_core::wire::login::create::KeyText;
use alfonso_core::wire::mcp_adapter::{self, MODULE_ID};
use alfonso_core::wire::settings::{Show, digest, said, show_of};
use alfonso_core::wire::{Op, REOPEN_AFTER, no_link, retry_wait};
use subc_client_rs::{CallError, SubcConsumer, SubscribeOptions};
use tokio::sync::oneshot;

use super::super as connections;
use crate::dialog::add_server as dialog;
use crate::shown::Shown;
use crate::source::{Data, settings_safety};
use crate::state::App;

pub(crate) mod side;

/// What an answer about saved keys does to an opening's variables.
type Take = Box<dyn FnOnce(&mut Variables) -> StatusTaken + Send>;

/// What a read, the watch or a write came to.
pub(crate) enum Event {
    /// What a read sent on the daemon link `link` for `opening` came to.
    Answer {
        opening: u64,
        link: Option<u64>,
        answer: Answer,
    },
    /// The adapter's watch, numbered as [`Driver::watches`] counts them, says
    /// that its list changed.
    Changed(u64),
    /// How a step of the press on Save program that core numbered first
    /// ended: a key's create, the plan, and the apply of the plan named.
    Created(u64, Result<Vec<u8>, CallError>),
    Planned(u64, Planned),
    Applied(u64, String, Applied),
    /// What the reads after an apply without an answer found, by core's
    /// number for each: whether its plan still waits, and the settings.
    PlanStands(u64, Option<bool>),
    Shown(u64, Result<BTreeMap<String, Show>, String>),
    /// What a read or a write for the side of an installed program came to.
    Side(side::Event),
}

pub(crate) enum Answer {
    List(Asked, Result<Vec<u8>, CallError>),
    /// None when the settings couldn't be read.
    Settings(Asked, Option<Box<Show>>),
    Status(Take),
    /// The vault's list.
    Vault(Asked, Result<Vec<u8>, CallError>),
}

/// The adapter's watch, the presses on Save program, and in a test what
/// stands in for the settings.
#[derive(Default)]
pub(crate) struct Driver {
    /// The running watch: dropping it ends the watch.
    watch: Option<oneshot::Sender<()>>,
    /// The number of the last watch started, so an event of an earlier one
    /// counts for nothing.
    watches: u64,
    /// The presses on Save program that are out.
    saves: Saves,
    /// The openings that pressed and are still open, as far as [`sweep`]
    /// knows.
    savers: Vec<u64>,
    /// When the next poll is woken because a wait for a saved program ends.
    wakes_at: Option<Instant>,
    /// What the Catalog's side knows of the installed programs.
    pub(crate) side: side::Held,
    /// Stands in for the settings in a test. Without it a test's window sends
    /// none of these reads.
    #[cfg(test)]
    pub(crate) calls: Option<Calls>,
}

/// The settings' reads a test's window asked for: every one by its method,
/// oldest first, and those not answered yet.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Calls {
    pub(crate) sent: Vec<&'static str>,
    shows: Vec<(u64, Option<u64>, Asked)>,
    statuses: Vec<(u64, Option<u64>, Asked)>,
    /// The reads of a plan that aren't answered yet.
    plan_gets: Vec<u64>,
    /// The same two for the side of an installed program.
    side_shows: Vec<(Option<u64>, Asked)>,
    side_plan_gets: Vec<u64>,
}

/// Whether these reads may go: the app has its link to the daemon, or a test
/// stands in for it.
fn linked(s: &App) -> bool {
    #[cfg(test)]
    if Shown::peek(&s.data.connections).calls.is_some() {
        return Shown::peek(&s.program_reads).calls.is_some() && super::link(s).is_some();
    }
    connections::consumer(s).is_some()
}

/// Sends the reads the open dialogs and the sides in sight wait for, follows
/// the adapter's watch while one of them needs it and the adapter serves it,
/// and ends the waits for a saved program whose time is over. True when a
/// window shows something new.
pub(in crate::source::connections) fn poll(s: &mut App) -> bool {
    let changed = expire(s) | side::poll(s);
    look_at_vault(s);
    let linked = linked(s);
    let followed = linked
        && (side::watched(s)
            || !dialog::each_stdio(s, |_, stdio| stdio.watched().then_some(())).is_empty());
    follow(s, followed);
    if !linked {
        return changed;
    }
    side::send_due(s);
    let due = dialog::each_stdio(s, |opening, stdio| stdio.any_due().then_some(opening));
    for opening in due {
        send_due(s, opening);
    }
    changed
}

/// Ends each wait for a saved program whose time is over, and has the app
/// polled again when the next one's is: with nothing else changing, no frame
/// would be drawn then.
fn expire(s: &mut App) -> bool {
    let now = crate::gate::now(s);
    let deadlines = dialog::each_stdio(s, |opening, stdio| {
        Some((opening, stdio.install()?.deadline()?))
    });
    let mut changed = false;
    for (opening, _) in deadlines.iter().filter(|(_, end)| *end <= now) {
        dialog::with_opening(s, *opening, |opened| {
            changed |= opened
                .stdio
                .install_mut()
                .is_some_and(|install| install.expire(now));
        });
    }
    let next = deadlines
        .into_iter()
        .map(|(_, end)| end)
        .filter(|end| *end > now)
        .min();
    let driver = Shown::quiet(&mut s.program_reads);
    if std::mem::replace(&mut driver.wakes_at, next) != next
        && let Some(end) = next
        && let (Some(live), Some(wake)) = (s.live.as_ref(), s.poll_waker())
    {
        live.runtime.spawn(async move {
            tokio::time::sleep(end.saturating_duration_since(now)).await;
            wake();
        });
    }
    changed
}

/// Has the vault's list read again for an opening that waits to use a key a
/// stopped save kept, once the app's own copy of that list changes: the
/// person may have removed the key.
fn look_at_vault(s: &mut App) {
    let seen = dialog::each_stdio(s, |opening, stdio| Some((opening, stdio.vault_seen()?)));
    if seen.is_empty() {
        return;
    }
    let listed = s.panes.sign_ins.vault.rows().map(|rows| {
        let mut hash = DefaultHasher::new();
        for row in rows {
            (&row.id, &row.incarnation).hash(&mut hash);
        }
        hash.finish()
    });
    for (opening, seen) in seen {
        if seen != Some(listed) {
            dialog::with_opening(s, opening, |opened| opened.stdio.vault_listed(listed));
        }
    }
}

fn send_due(s: &mut App, opening: u64) {
    let mut due = None;
    dialog::with_opening(s, opening, |opened| due = Some(opened.stdio.take_due()));
    let Some(due) = due else {
        return;
    };
    if due.sandboxes {
        read_list(s, opening);
    }
    if due.settings {
        read_settings(s, opening);
    }
    if due.overview {
        read_names(s, opening);
    }
    if due.status {
        read_status(s, opening);
    }
    if due.vault {
        read_vault(s, opening);
    }
    if due.install {
        let mut reads = install::Reads::default();
        dialog::with_opening(s, opening, |opened| {
            if let Some(install) = opened.stdio.install_mut() {
                reads = install.reads();
            }
        });
        read_for_install(s, opening, reads);
    }
}

/// Sends what the page after the save reads, each once. One that can't go
/// is answered as failed.
pub(crate) fn read_for_install(s: &mut App, opening: u64, reads: install::Reads) {
    if let Some(asked) = reads.settings {
        show_settings(s, opening, asked);
    }
    if let Some(asked) = reads.list {
        list_programs(s, opening, asked);
    }
}

fn read_list(s: &mut App, opening: u64) {
    let mut asked = None;
    dialog::with_opening(s, opening, |opened| asked = Some(opened.stdio.ask_list()));
    if let Some(asked) = asked {
        list_programs(s, opening, asked);
    }
}

fn list_programs(s: &mut App, opening: u64, asked: Asked) {
    let link = super::link(s);
    let answer = move |reply| Event::Answer {
        opening,
        link,
        answer: Answer::List(asked, reply),
    };
    if !connections::send(s, mcp_adapter::list(), Duration::ZERO, move |reply| {
        connections::Event::Program(answer(reply))
    }) {
        arrived(s, answer(Err(no_link())));
    }
}

/// Reads the vault's own list, for a key a stopped save kept.
fn read_vault(s: &mut App, opening: u64) {
    let mut asked = None;
    dialog::with_opening(s, opening, |opened| asked = Some(opened.stdio.ask_vault()));
    let Some(asked) = asked else {
        return;
    };
    let link = super::link(s);
    let answer = move |reply| Event::Answer {
        opening,
        link,
        answer: Answer::Vault(asked, reply),
    };
    let request = alfonso_core::wire::request(Op::ConnectorsList, &serde_json::json!({}));
    if !connections::send(s, request, Duration::ZERO, move |reply| {
        connections::Event::Program(answer(reply))
    }) {
        arrived(s, answer(Err(no_link())));
    }
}

/// The overview's stamp goes to the form, which any overview sent since then
/// answers, whoever asked for it ([`super::overview_answered`]).
fn read_names(s: &mut App, opening: u64) {
    match super::read_overview(s) {
        Some(sent) => dialog::with_opening(s, opening, |opened| {
            opened.stdio.names().overview_sent(sent);
        }),
        None => {
            let sent = crate::source::connection_tools::overview_sent(s);
            dialog::with_opening(s, opening, |opened| {
                opened.stdio.names().overview_sent(sent);
                opened.stdio.names().overview_answered(sent, None);
            });
        }
    }
}

fn read_settings(s: &mut App, opening: u64) {
    let mut asked = None;
    dialog::with_opening(s, opening, |opened| {
        asked = Some(opened.stdio.ask_settings())
    });
    if let Some(asked) = asked {
        show_settings(s, opening, asked);
    }
}

fn show_settings(s: &mut App, opening: u64, asked: Asked) {
    let link = super::link(s);
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.program_reads).calls {
        calls.sent.push("config.show");
        calls.shows.push((opening, link, asked));
        return;
    }
    read_show(s, move |show| Event::Answer {
        opening,
        link,
        answer: Answer::Settings(asked, show),
    });
}

/// Reads the adapter's whole settings for this person, once, and hands them
/// on as `answer` makes it: none when they couldn't be read.
fn read_show(s: &mut App, answer: impl FnOnce(Option<Box<Show>>) -> Event + Send + 'static) {
    let (Some(consumer), Some(live)) = (connections::consumer(s), s.live.as_ref()) else {
        arrived(s, answer(None));
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let show = match consumer.config_show(MODULE_ID.to_owned(), None, None).await {
            Ok(reply) => show_of(reply).ok().map(Box::new),
            Err(_) => None,
        };
        if show.is_none() {
            alfonso_core::log_line!("config.show of {MODULE_ID}: no readable answer");
        }
        out.change(move |data| push(&mut data.connections, answer(show)));
    });
}

fn read_status(s: &mut App, opening: u64) {
    let mut asked = None;
    dialog::with_opening(s, opening, |opened| asked = Some(opened.stdio.ask_status()));
    let Some(asked) = asked else {
        return;
    };
    let link = super::link(s);
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.program_reads).calls {
        calls.sent.push("config.status");
        calls.statuses.push((opening, link, asked));
        return;
    }
    let answer = move |take| Event::Answer {
        opening,
        link,
        answer: Answer::Status(take),
    };
    let (Some(consumer), Some(live)) = (connections::consumer(s), s.live.as_ref()) else {
        arrived(
            s,
            answer(Box::new(move |held| held.status_answered(asked, None))),
        );
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let status = consumer.config_status().await.ok();
        if status.is_none() {
            alfonso_core::log_line!("config.status for a program's keys: no answer");
        }
        let take: Take = Box::new(move |held| held.status_answered(asked, status.as_ref()));
        out.change(move |data| push(&mut data.connections, answer(take)));
    });
}

/// Hands `event` to the next poll.
fn push(held: &mut Shown<connections::Held>, event: Event) {
    Shown::quiet(held)
        .events
        .push(connections::Event::Program(event));
}

/// Takes an answer to the opening that asked, or an event of the watch to
/// every open dialog. True when a dialog shows something new.
pub(in crate::source::connections) fn arrived(s: &mut App, event: Event) -> bool {
    let mut changed = false;
    match event {
        Event::Changed(watch) => {
            let driver = Shown::peek(&s.program_reads);
            if driver.watch.is_some() && driver.watches == watch {
                let mut due = Vec::new();
                dialog::each_mut(s, |opened| {
                    due.push((opened.core.opening(), opened.stdio.list_changed()));
                });
                for (opening, reads) in due {
                    read_for_install(s, opening, reads);
                }
                side::list_changed(s);
            }
        }
        Event::Side(event) => changed = side::arrived(s, event),
        Event::Created(attempt, reply) => {
            changed = true;
            let shown = still_shown(s, attempt);
            let rows = s.panes.sign_ins.vault.rows().map(<[_]>::to_vec);
            let steps =
                saves_mut(s).created(attempt, reply.as_deref(), rows.as_deref(), shown.as_ref());
            run(s, steps, None);
        }
        Event::Planned(attempt, answer) => {
            changed = true;
            let shown = still_shown(s, attempt);
            let steps = saves_mut(s).planned(attempt, answer, shown.as_ref());
            run(s, steps, None);
        }
        Event::Applied(attempt, digest, answer) => {
            changed = true;
            let steps = saves_mut(s).applied(attempt, &digest, answer);
            run(s, steps, None);
        }
        Event::PlanStands(serial, stands) => {
            changed = true;
            let steps = saves_mut(s).plan_read(serial, stands);
            run(s, steps, None);
        }
        Event::Shown(serial, shows) => {
            changed = true;
            let steps = saves_mut(s).shown(serial, &shows);
            run(
                s,
                steps,
                shows.ok().and_then(|mut shows| shows.remove(MODULE_ID)),
            );
        }
        // What an earlier link said counts for nothing on this one.
        Event::Answer { link, .. } if link != super::link(s) => {}
        Event::Answer {
            opening, answer, ..
        } => match answer {
            Answer::List(asked, reply) => {
                let list = mcp_adapter::list_reply(reply).ok();
                dialog::with_opening(s, opening, |opened| {
                    changed = opened.stdio.list_answered(asked, list.as_ref());
                });
            }
            Answer::Settings(asked, show) => dialog::with_opening(s, opening, |opened| {
                changed = opened.stdio.settings_answered(asked, show.as_deref());
            }),
            Answer::Status(take) => dialog::with_opening(s, opening, |opened| {
                changed = opened.stdio.status_answered(take);
            }),
            Answer::Vault(asked, reply) => dialog::with_opening(s, opening, |opened| {
                changed = opened
                    .stdio
                    .variables_mut()
                    .vault_answered(asked, reply.as_deref());
            }),
        },
    }
    changed
}

/* ------------------------------------------------------- Save program */

/// The presses on Save program that are out, from any opening.
pub(crate) fn saves(s: &App) -> &Saves {
    &Shown::peek(&s.program_reads).saves
}

fn saves_mut(s: &mut App) -> &mut Saves {
    &mut Shown::quiet(&mut s.program_reads).saves
}

/// The presses a picture draws, none of which was sent.
pub(crate) fn saves_for_picture(s: &mut App) -> &mut Saves {
    saves_mut(s)
}

/// Starts the press on Save program the gate let through for `approval`:
/// holds the program's slug and sends the first write. `keys` are the texts
/// of the new keys it names, in its order.
pub(crate) fn save(s: &mut App, approval: &Approval, keys: Vec<(RowId, KeyText)>) {
    let (attempt, step) = match saves_mut(s).start(approval, keys) {
        Ok(started) => started,
        Err(refused) => {
            alfonso_core::log_line!("save program: nothing sent ({refused:?})");
            return;
        }
    };
    Shown::quiet(&mut s.program_reads)
        .savers
        .push(approval.opening);
    dialog::with_opening(s, approval.opening, |opened| opened.stdio.pressed(attempt));
    run(s, vec![step], None);
}

/// Check again on the press `attempt`, of which there is no telling what it
/// came to: the same reads once more.
pub(crate) fn check_save(s: &mut App, attempt: u64) {
    let steps = saves_mut(s).check_again(attempt);
    run(s, steps, None);
}

/// Tells core of each opening that pressed and is gone, before any answer is
/// judged: nothing more of its press goes.
pub(super) fn sweep(s: &mut App) {
    let savers = Shown::peek(&s.program_reads).savers.clone();
    let mut gone = false;
    for opening in savers {
        if !dialog::any(s, |opened| opened.core.opening() == opening) {
            let driver = Shown::quiet(&mut s.program_reads);
            driver.savers.retain(|saver| *saver != opening);
            driver.saves.closed(opening);
            gone = true;
        }
    }
    if gone {
        tell_settings(s);
    }
}

/// The daemon link changed, or went (`linked` false). Every open dialog has
/// heard it already.
pub(super) fn link_changed(s: &mut App, linked: bool) {
    let steps = saves_mut(s).link_changed(linked);
    run(s, steps, None);
}

/// Settings' Safety level page waits while a press here may write, as the
/// presses here wait for that page.
fn tell_settings(s: &mut App) {
    let busy = saves(s).busy() || side::sides(s).busy();
    settings_safety::program_saves(s, busy);
}

/// What the opening that made the press `attempt` shows now, or none when it
/// is gone or shows something the person hasn't approved.
fn still_shown(s: &App, attempt: u64) -> Option<Approval> {
    let link = super::link(s);
    dialog::each_stdio(s, |opening, stdio| {
        (stdio.saving().attempt() == Some(attempt)).then(|| stdio.shows(opening, link))
    })
    .pop()
    .flatten()
}

/// Does what core asks for, in order. `show` are the adapter's settings when
/// the steps come from reading them.
fn run(s: &mut App, steps: Vec<Step>, show: Option<Show>) {
    let mut steps = VecDeque::from(steps);
    while let Some(step) = steps.pop_front() {
        match step {
            Step::Create { attempt, request } => {
                let sent = super::send_key(s, request, move |reply| {
                    connections::Event::Program(Event::Created(attempt, reply))
                });
                if !sent {
                    steps.extend(saves_mut(s).not_sent(attempt, super::no_link()));
                }
            }
            Step::Settings(request) => steps.extend(send_settings(s, request)),
            Step::PlanStands { serial, digest } => read_plan(s, serial, &digest),
            Step::Report(report) => reported(s, &report, show.as_ref()),
        }
    }
    tell_settings(s);
}

/// Hands `request` to Settings' driver, the app's only way to change
/// settings. What core does about one that can't go comes back.
fn send_settings(s: &mut App, request: Settings) -> Vec<Step> {
    let write = match &request {
        Settings::UndoPlan { press, .. } | Settings::Apply { press, .. } => Some(*press),
        _ => None,
    };
    let read = match &request {
        Settings::Shows { serial, .. } => Some(*serial),
        _ => None,
    };
    if super::link(s).is_some() && settings_safety::send_for_program(s, request) {
        return Vec::new();
    }
    if let Some(serial) = read {
        saves_mut(s).read_not_sent(serial);
    }
    write.map_or_else(Vec::new, |press| {
        saves_mut(s).not_sent(press, said(&no_link()))
    })
}

/// Reads whether the plan `plan` still waits for the person
/// (`config.plan_get`), after the link its apply went on was lost.
fn read_plan(s: &mut App, serial: u64, plan: &str) {
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.program_reads).calls {
        calls.sent.push("config.plan_get");
        calls.plan_gets.push(serial);
        return;
    }
    let sent = ask_for_plan(s, plan, move |reply| {
        let stands = save::plan_stands(reply);
        (Event::PlanStands(serial, stands), stands.is_some())
    });
    if !sent {
        saves_mut(s).read_not_sent(serial);
    }
}

/// Asks for the plan `plan` once (`config.plan_get`) and hands on what
/// `answer` makes of the reply, which also says whether it could be read.
/// False when it can't go.
fn ask_for_plan(
    s: &App,
    plan: &str,
    answer: impl FnOnce(Result<(), &CallError>) -> (Event, bool) + Send + 'static,
) -> bool {
    let (Some(consumer), Some(live), Ok(plan)) =
        (connections::consumer(s), s.live.as_ref(), digest(plan))
    else {
        return false;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let reply = consumer.config_plan_get(plan).await;
        let (event, read) = answer(reply.as_ref().map(|_| ()));
        if !read {
            alfonso_core::log_line!("config.plan_get for a program: no readable answer");
        }
        out.change(move |data| push(&mut data.connections, event));
    });
    true
}

/// Tells the opening that pressed what its press came to. A saved program's
/// page reads at once.
fn reported(s: &mut App, report: &Report, show: Option<&Show>) {
    let now = crate::gate::now(s);
    let mut reads = install::Reads::default();
    dialog::with_opening(s, report.opening, |opened| {
        reads = opened.stdio.report(report, now, show);
    });
    read_for_install(s, report.opening, reads);
}

/// How Settings' driver hands back what a call of Save program came to.
pub(crate) fn planned(data: &mut Data, press: u64, answer: Planned) {
    push(&mut data.connections, Event::Planned(press, answer));
}

pub(crate) fn applied(data: &mut Data, press: u64, plan: &str, answer: Applied) {
    let event = Event::Applied(press, plan.to_owned(), answer);
    push(&mut data.connections, event);
}

pub(crate) fn shown(data: &mut Data, serial: u64, shows: Result<BTreeMap<String, Show>, String>) {
    push(&mut data.connections, Event::Shown(serial, shows));
}

/// Starts or ends the adapter's watch, as `wanted` says.
fn follow(s: &mut App, wanted: bool) {
    if wanted == Shown::peek(&s.program_reads).watch.is_some() {
        return;
    }
    let driver = Shown::quiet(&mut s.program_reads);
    if !wanted {
        driver.watch = None;
        return;
    }
    let (stop, stopped) = oneshot::channel();
    driver.watches += 1;
    driver.watch = Some(stop);
    let number = driver.watches;
    #[cfg(test)]
    if let Some(calls) = &mut driver.calls {
        calls.sent.push("connectors.watch");
        return;
    }
    let (Some(consumer), Some(live)) = (connections::consumer(s), s.live.as_ref()) else {
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(watch(consumer, stopped, move || {
        out.change(move |data| push(&mut data.connections, Event::Changed(number)));
    }));
}

/// Follows the adapter's watch until `stopped`, telling `changed` of each of
/// its events. It opens again after a pause, which grows while it keeps being
/// refused. The adapter sends one event at once each time, so a change made
/// while no watch ran is never missed.
async fn watch(
    consumer: std::sync::Arc<SubcConsumer>,
    mut stopped: oneshot::Receiver<()>,
    changed: impl Fn() + Send,
) {
    let mut failures = 0;
    loop {
        let (target, identity, body) = mcp_adapter::watch();
        let options = SubscribeOptions {
            event_buffer: 8,
            ..Default::default()
        };
        let clean = match consumer.subscribe(target, identity, body, options).await {
            Err(_) => false,
            Ok(mut stream) => loop {
                tokio::select! {
                    _ = &mut stopped => return,
                    event = stream.events().recv() => match event {
                        Some(bytes) if mcp_adapter::decode_change(&bytes).is_some() => {
                            failures = 0;
                            changed();
                        }
                        Some(_) => {
                            alfonso_core::log_line!("{MODULE_ID} connectors.watch: an unreadable event");
                        }
                        None => break alfonso_core::wire::ended(&mut stream).await.is_ok(),
                    }
                }
            },
        };
        let wait = if clean {
            REOPEN_AFTER
        } else {
            failures += 1;
            alfonso_core::log_line!("{MODULE_ID} connectors.watch ended: {failures} in a row");
            retry_wait(failures)
        };
        tokio::select! {
            _ = &mut stopped => return,
            () = tokio::time::sleep(wait) => {}
        }
    }
}

#[cfg(test)]
impl Driver {
    /// Whether the adapter's watch runs.
    pub(crate) fn watching(&self) -> bool {
        self.watch.is_some()
    }
}

/// The adapter's watch says once more that its list changed.
#[cfg(test)]
pub(crate) fn changed_for_test(s: &mut App) {
    let number = Shown::peek(&s.program_reads).watches;
    push(&mut s.data.connections, Event::Changed(number));
    s.wake_for_poll();
}

/// Answers the oldest unanswered read of the adapter's settings with `show`,
/// or fails it (none).
#[cfg(test)]
pub(crate) fn answer_settings_for_test(s: &mut App, show: Option<Show>) {
    let calls = Shown::quiet(&mut s.program_reads).calls.as_mut().unwrap();
    let (opening, link, asked) = calls.shows.remove(0);
    let answer = Answer::Settings(asked, show.map(Box::new));
    let event = Event::Answer {
        opening,
        link,
        answer,
    };
    push(&mut s.data.connections, event);
    s.wake_for_poll();
}

/// Answers the oldest unanswered read of `config.status` with a reply in the
/// state `state`, or fails it (none).
#[cfg(test)]
pub(crate) fn answer_status_for_test(s: &mut App, state: Option<&str>) {
    let calls = Shown::quiet(&mut s.program_reads).calls.as_mut().unwrap();
    let (opening, link, asked) = calls.statuses.remove(0);
    let status = state.map(|state| {
        let mut reply: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../fixtures/config-settings-v1/project-status-file-errors.json"
        ))
        .unwrap();
        reply["reply"]["status"]["state"] = state.into();
        reply["reply"]["status"].take()
    });
    let take: Take = Box::new(move |held| {
        let status = status.map(|status| serde_json::from_value(status).unwrap());
        held.status_answered(asked, status.as_ref())
    });
    let event = Event::Answer {
        opening,
        link,
        answer: Answer::Status(take),
    };
    push(&mut s.data.connections, event);
    s.wake_for_poll();
}

/// Answers the oldest unanswered read of a plan with whether it still waits,
/// or fails it (none).
#[cfg(test)]
pub(crate) fn answer_plan_get_for_test(s: &mut App, stands: Option<bool>) {
    let calls = Shown::quiet(&mut s.program_reads).calls.as_mut().unwrap();
    let serial = calls.plan_gets.remove(0);
    push(&mut s.data.connections, Event::PlanStands(serial, stands));
    s.wake_for_poll();
}
