//! The reads and writes behind the Catalog's side of a program installed on
//! this computer, apart from any window: which sandbox it has, why it didn't
//! start, and the change of its sandbox. Core holds all of it for every
//! window at once and judges each answer
//! (`alfonso_core::panes::catalog::add_server::stdio::side::Sides`); this file
//! sends what core asks for.
//!
//! - While a window shows such a program's side, or the dialog that changes a
//!   sandbox is open, the adapter's list and its settings are read once, and
//!   again after each event of the adapter's watch. The settings are also
//!   read after each change that the watch of all modules' settings reports,
//!   because a change that waits for the person's approval doesn't reach the
//!   adapter. Once nothing shows a side any more, what was read counts for
//!   nothing.
//! - One press on Apply and restart, once the input gate let it through, sends
//!   one `config.plan` and, if core finds in it exactly the reviewed change,
//!   one `config.apply`. Both go through Settings' own driver
//!   (`source::settings_safety`). Nothing here sends a write by itself, or
//!   twice.
//! - One press on Remove sends one `connections.remove_mcp`, and once that
//!   succeeded the plan and the apply that take the server's settings entry
//!   out, on the same way. One on Accept the change… sends one
//!   `connections.accept_mcp_change`. The overview is read once after either.
//!
//! Only this computer's own modules are asked. The log gets only what failed,
//! never a name, a folder or a program.

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use alfonso_core::panes::catalog::Pick;
use alfonso_core::panes::catalog::add_server::stdio::side::{
    self as rules, Approval, Found, Progress, Request, Sides, change, removal,
};
use alfonso_core::panes::catalog::add_server::stdio::{Asked, save};
use alfonso_core::panes::connections::tools::shared::Stamp;
use alfonso_core::panes::settings::safety::{Answer as Applied, Planned, Request as Settings};
use alfonso_core::wire::connection_rules::{self, Listed};
use alfonso_core::wire::connections::local_server::{self, Answer as Written};
use alfonso_core::wire::connections::tools::Listing;
use alfonso_core::wire::connections::{Connection, Overview};
use alfonso_core::wire::mcp_adapter::{self, MODULE_ID};
use alfonso_core::wire::plugin_access::{self, Access};
use alfonso_core::wire::settings::Show;
use alfonso_core::wire::{self as wire, Op, no_link};
use subc_client_rs::CallError;

use super::super::super as connections;
use super::super::link;
use crate::dialog::add_server as dialog;
use crate::shown::Shown;
use crate::source::{Data, settings_safety};
use crate::state::{App, WindowId};
use crate::views::Component;

/// What a read or a write came to.
pub(crate) enum Event {
    /// The adapter's list, read on the daemon link given.
    List(Option<u64>, Asked, Result<Vec<u8>, CallError>),
    /// The adapter's settings, read on the daemon link given; none when they
    /// couldn't be read.
    Settings(Option<u64>, Asked, Option<Box<Show>>),
    /// The settings of the adapter changed, or a change to them began or
    /// stopped waiting for the person.
    SettingsChanged,
    /// How the plan and the apply of the press that core numbered first
    /// ended.
    Planned(u64, Planned),
    Applied(u64, Applied),
    /// What the reads after an apply without an answer found, by core's
    /// number for each: whether its plan still waits, and the settings.
    PlanFound(u64, Found),
    Settled(u64, Option<Box<Show>>),
    /// Whether a Fonso can use the server that a question asks about: the
    /// plugins it can use, or none when they couldn't be read.
    Uses(u64, String, Option<Vec<Access>>),
    /// The rules of a server that waits to be accepted, or none when they
    /// couldn't be read.
    Rules(u64, Option<Box<Listed>>),
    /// How the removal and the acceptance of the press core numbered ended.
    Removed(u64, Written),
    Accepted(u64, Written),
}

/// What core knows of the installed programs, and the reads they wait for.
#[derive(Default)]
pub(crate) struct Held {
    pub(crate) sides: Sides,
    /// Whether a window showed one of them at the last poll.
    seen: bool,
    /// The daemon link core was last told of.
    link: Option<u64>,
    /// The reads the next poll sends.
    list_due: bool,
    settings_due: bool,
    /// The adapter said that it serves its watch, whose events say when to
    /// read again.
    watched: bool,
}

impl Held {
    fn read_all(&mut self) {
        self.list_due = true;
        self.settings_due = true;
    }
}

/// What core knows, for a pane that draws it: the pane is built again when
/// anything it shows changes.
pub(crate) fn shown(s: &App) -> &Sides {
    &s.program_reads.side.sides
}

/// The same outside a pane.
pub(crate) fn sides(s: &App) -> &Sides {
    &Shown::peek(&s.program_reads).side.sides
}

fn held(s: &mut App) -> &mut Held {
    &mut Shown::quiet(&mut s.program_reads).side
}

/// Changes what core knows without telling the panes: they draw nothing of
/// the open dialog and its press.
pub(crate) fn sides_mut(s: &mut App) -> &mut Sides {
    &mut held(s).sides
}

/// Changes something the panes draw, and has them built again when `change`
/// says that it differs.
fn tell(s: &mut App, change: impl FnOnce(&mut Sides) -> bool) -> bool {
    let mut changed = false;
    Shown::apply(&mut s.program_reads, |driver| {
        changed = change(&mut driver.side.sides);
        changed
    });
    changed
}

/// Whether a window shows the side of an installed program, or the dialog
/// that changes its sandbox. A window a script drives reads nothing.
fn in_sight(s: &App) -> bool {
    s.windows
        .ids()
        .into_iter()
        .any(|window| shown_server(s, window).is_some())
        || dialog_open(s)
}

/// The connection of the installed program whose side `window` shows. None in a
/// window a script drives.
fn shown_server(s: &App, window: WindowId) -> Option<&str> {
    let state = s.windows.get(window);
    let Some(Pick::LocalServer(id)) = &Shown::peek(&state.panes.catalog).pick else {
        return None;
    };
    let shows = !state.gate.looks_only()
        && s.shown_panes(window)
            .iter()
            .any(|(_, component)| *component == Component::Package);
    shows.then_some(id)
}

fn dialog_open(s: &App) -> bool {
    dialog::any(s, |opened| opened.server.is_some())
}

/// Follows what is in sight, and closes the dialog whose change is in the
/// settings. True when a window shows something new.
pub(super) fn poll(s: &mut App) -> bool {
    let mut changed = false;
    if sides(s).progress() == Progress::Saved {
        for window in s.windows.ids() {
            if dialog::opened(s, window).is_some_and(|opened| opened.server.is_some()) {
                s.close_dialog(window);
                changed = true;
            }
        }
        if changed {
            sides_mut(s).close();
        }
    }
    let seen = in_sight(s);
    if seen != held(s).seen {
        let held = held(s);
        held.seen = seen;
        held.watched = false;
        held.list_due = seen;
        held.settings_due = seen;
        if !seen {
            tell(s, |sides| {
                sides.out_of_sight();
                true
            });
        }
    }
    changed
}

/// Whether a side in sight needs the adapter's watch followed.
pub(super) fn watched(s: &App) -> bool {
    let held = &Shown::peek(&s.program_reads).side;
    held.seen && held.watched
}

/// Sends the reads that are due. The caller has seen that there is a link.
pub(super) fn send_due(s: &mut App) {
    let held = held(s);
    let list = std::mem::take(&mut held.list_due);
    let settings = std::mem::take(&mut held.settings_due);
    if list {
        read_list(s);
    }
    read_rules(s);
    if settings {
        let mut asked = None;
        tell(s, |sides| {
            let before = sides.settings_reading();
            asked = Some(sides.ask_settings());
            before != sides.settings_reading()
        });
        if let Some(asked) = asked {
            read_settings(s, asked);
        }
    }
}

/// Reads the rules of each server in sight whose program waits to be accepted,
/// once for each entry, because its card says whether accepting ends any.
fn read_rules(s: &mut App) {
    let waiting: Vec<Connection> = s
        .windows
        .ids()
        .into_iter()
        .filter_map(|window| shown_server(s, window))
        .filter_map(|id| row(s, id))
        .filter(|row| row.change.is_some())
        .collect();
    for row in waiting {
        // Nothing the panes draw changes before it answers.
        let read = sides_mut(s).ask_rules(&row);
        if read.is_some() {
            run(s, read);
        }
    }
}

fn read_list(s: &mut App) {
    let mut asked = None;
    tell(s, |sides| {
        let before = sides.list_reading();
        asked = Some(sides.ask_list());
        before != sides.list_reading()
    });
    let Some(asked) = asked else {
        return;
    };
    let link = link(s);
    let answer = move |reply| Event::List(link, asked, reply);
    if !connections::send(s, mcp_adapter::list(), Duration::ZERO, move |reply| {
        connections::Event::Program(super::Event::Side(answer(reply)))
    }) {
        arrived(s, answer(Err(no_link())));
    }
}

fn read_settings(s: &mut App, asked: Asked) {
    let link = link(s);
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.program_reads).calls {
        calls.sent.push("config.show");
        calls.side_shows.push((link, asked));
        return;
    }
    super::read_show(s, move |show| {
        super::Event::Side(Event::Settings(link, asked, show))
    });
}

/// The adapter's watch said that its list changed. A row whose sandbox
/// changed says that the adapter loaded other settings, so both are read.
pub(super) fn list_changed(s: &mut App) {
    let held = held(s);
    if held.seen {
        held.read_all();
    }
}

/// The watch of all modules' settings says that those of `module` changed,
/// or, with none named, that any may have.
pub(crate) fn settings_changed(data: &mut Data, module: Option<&str>) {
    if module.is_none_or(|module| module == MODULE_ID) {
        push(data, Event::SettingsChanged);
    }
}

fn push(data: &mut Data, event: Event) {
    super::push(&mut data.connections, super::Event::Side(event));
}

/// How Settings' driver hands back what a call of the press came to.
pub(crate) fn planned(data: &mut Data, press: u64, answer: Planned) {
    push(data, Event::Planned(press, answer));
}

pub(crate) fn applied(data: &mut Data, press: u64, answer: Applied) {
    push(data, Event::Applied(press, answer));
}

pub(crate) fn settled(data: &mut Data, check: u64, shows: Result<BTreeMap<String, Show>, String>) {
    let show = shows.ok().and_then(|mut shows| shows.remove(MODULE_ID));
    push(data, Event::Settled(check, show.map(Box::new)));
}

/// Takes what arrived. True when a window shows something new.
pub(super) fn arrived(s: &mut App, event: Event) -> bool {
    let next = match event {
        // What an earlier link said counts for nothing on this one.
        Event::List(on, ..) | Event::Settings(on, ..) if on != link(s) => return false,
        Event::List(_, asked, reply) => {
            let list = mcp_adapter::list_reply(reply).ok();
            let held = held(s);
            held.watched |= held.seen && list.as_ref().is_some_and(|list| list.watch);
            let changed = tell(s, |sides| sides.list_answered(asked, list.as_ref()));
            dialog::stdio::server::follow(s);
            return changed;
        }
        Event::Settings(_, asked, show) => {
            let changed = tell(s, |sides| sides.settings_answered(asked, show.as_deref()));
            dialog::stdio::server::follow(s);
            return changed;
        }
        Event::SettingsChanged => {
            let held = held(s);
            held.settings_due |= held.seen;
            return false;
        }
        Event::Planned(press, answer) => judged(s, |sides| sides.planned(press, answer)),
        Event::Applied(press, answer) => judged(s, |sides| sides.applied(press, answer)),
        Event::PlanFound(check, found) => {
            sides_mut(s).plan_found(check, found).into_iter().collect()
        }
        Event::Settled(check, show) => {
            let mut next = None;
            tell(s, |sides| {
                next = sides.removal_settled(check, show.as_deref());
                next.is_some() || sides.settled(check, show.as_deref())
            });
            next.unwrap_or_default()
        }
        Event::Uses(question, agent, list) => {
            return tell(s, |sides| {
                sides.uses_answered(question, &agent, list.as_deref())
            });
        }
        Event::Rules(number, listed) => {
            return tell(s, |sides| sides.rules_answered(number, listed.as_deref()));
        }
        Event::Removed(press, answer) => {
            // Which plugins a Fonso can use changed with it.
            let done = answer == Written::Done;
            let next = judged(s, |sides| sides.removed(press, answer));
            if done {
                crate::source::agent_dialogs::persona_config::plugins_stale(s);
            }
            next
        }
        Event::Accepted(press, answer) => {
            judged(s, |sides| sides.acceptance_answered(press, answer))
        }
    };
    run(s, next);
    true
}

/// Hands core the answer to a write. The panes are told, because they draw
/// how far a removal is, and Remove… waits while any change of the server is
/// under way.
fn judged(s: &mut App, answer: impl FnOnce(&mut Sides) -> Vec<Request>) -> Vec<Request> {
    let mut next = Vec::new();
    tell(s, |sides| {
        next = answer(sides);
        true
    });
    next
}

/// An overview read stamped `sent` answered, whoever's it was, or failed
/// (none). True when a side shows something new.
pub(in crate::source::connections::add_server) fn overview_answered(
    s: &mut App,
    sent: Stamp,
    overview: Option<&Overview>,
) -> bool {
    let mut next = Vec::new();
    let changed = tell(s, |sides| {
        let (changed, requests) = sides.overview_answered(sent, overview);
        next = requests;
        changed
    });
    if !next.is_empty() {
        run(s, next);
    }
    changed
}

/// The tool list of `connection`, read at `sent`, answered with `listing`, or
/// couldn't be read (none). True when a side shows something new.
pub(in crate::source::connections) fn tools_answered(
    s: &mut App,
    connection: &str,
    sent: Stamp,
    listing: Option<Listing>,
) -> bool {
    tell(s, |sides| {
        sides.acceptance_listed(connection, sent, listing)
    })
}

/// Sends what core asks for, each once and in order.
pub(crate) fn run(s: &mut App, requests: impl IntoIterator<Item = Request>) {
    let mut requests: VecDeque<Request> = requests.into_iter().collect();
    while let Some(request) = requests.pop_front() {
        requests.extend(send(s, request));
    }
    super::tell_settings(s);
}

/// Sends `request`. What core does about one that can't go comes back.
fn send(s: &mut App, request: Request) -> Vec<Request> {
    match request {
        Request::ReadSettings(asked) => {
            // A newer read takes the place of one that is due.
            held(s).settings_due = false;
            read_settings(s, asked);
        }
        Request::Plan {
            press,
            bases,
            edits,
        } => {
            let plan = Settings::UndoPlan {
                press,
                bases,
                edits,
            };
            if !to_settings(s, plan) {
                let answer = save::plan_answer(Err(&no_link()));
                return sides_mut(s).planned(press, answer);
            }
        }
        Request::Apply { press, digest } => {
            if !to_settings(s, Settings::Apply { press, digest }) {
                let answer = save::apply_answer(Err(&no_link()));
                return sides_mut(s).applied(press, answer);
            }
        }
        Request::Discard(plan) => {
            // A plan left over expires by itself.
            to_settings(s, Settings::Discard(plan));
        }
        Request::FindPlan { check, digest } => {
            if !find_plan(s, check, &digest) {
                return sides_mut(s)
                    .plan_found(check, Found::Failed)
                    .into_iter()
                    .collect();
            }
        }
        Request::Settle { check } => {
            let read = Settings::Shows {
                serial: check,
                modules: vec![MODULE_ID.to_owned()],
            };
            if !to_settings(s, read) {
                tell(s, |sides| {
                    sides.removal_settled(check, None).is_some() || sides.settled(check, None)
                });
            }
        }
        Request::ReadUses { question, agent } => {
            let read = wire::request(
                Op::PluginAccessList,
                &serde_json::json!({ "agent_id": agent }),
            );
            let whose = agent.clone();
            let sent = connections::send(s, read, Duration::ZERO, move |reply| {
                event(Event::Uses(
                    question,
                    whose,
                    plugin_access::list_reply(reply).ok(),
                ))
            });
            if !sent {
                tell(s, |sides| sides.uses_answered(question, &agent, None));
            }
        }
        Request::ReadRules { number, connection } => {
            let read = connection_rules::policies(&connection);
            let sent = connections::send(s, read, Duration::ZERO, move |reply| {
                let listed = connection_rules::policies_reply(reply).ok();
                event(Event::Rules(number, listed.map(Box::new)))
            });
            if !sent {
                tell(s, |sides| sides.rules_answered(number, None));
            }
        }
        Request::Remove { press, connection } => {
            let sent = write(
                s,
                Op::ConnectionsRemoveMcp,
                local_server::remove(&connection),
                move |reply| Event::Removed(press, local_server::remove_reply(reply)),
            );
            if !sent {
                let answer = local_server::remove_reply(Err(no_link()));
                return judged(s, |sides| sides.removed(press, answer));
            }
        }
        Request::Accept {
            press,
            connection,
            digest,
        } => {
            let sent = write(
                s,
                Op::ConnectionsAcceptMcpChange,
                local_server::accept(&connection, &digest),
                move |reply| Event::Accepted(press, local_server::accept_reply(reply)),
            );
            if !sent {
                let answer = local_server::accept_reply(Err(no_link()));
                return judged(s, |sides| sides.acceptance_answered(press, answer));
            }
        }
        Request::ReadOverview(number) => {
            // The next read of the overview is stamped later than this, and
            // one that is out already, earlier.
            let at = super::super::super::connection_tools::overview_sent(s);
            let went = link(s).is_some();
            tell(s, |sides| {
                sides.overview_sent(number, at, went);
                true
            });
            connections::read_overview_again(s);
        }
    }
    Vec::new()
}

/// The event of a side as the connections' own.
fn event(event: Event) -> connections::Event {
    connections::Event::Program(super::Event::Side(event))
}

/// Sends the write `request` once, waiting as long as this computer's check
/// may take. False when there is no link, and nothing left.
fn write(
    s: &mut App,
    op: Op,
    request: alfonso_core::wire::Request,
    answer: impl FnOnce(Result<Vec<u8>, CallError>) -> Event + Send + 'static,
) -> bool {
    link(s).is_some()
        && connections::send_with(
            s,
            request,
            Duration::ZERO,
            local_server::options(op),
            move |reply| event(answer(reply)),
        )
}

/// Hands `request` to Settings' driver, the app's only way to change
/// settings. False when there is no link, and nothing left.
fn to_settings(s: &mut App, request: Settings) -> bool {
    link(s).is_some() && settings_safety::send_for_sandbox(s, request)
}

/// Reads whether the plan of a change whose answer was lost still waits.
fn find_plan(s: &mut App, check: u64, plan: &str) -> bool {
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.program_reads).calls {
        calls.sent.push("config.plan_get");
        calls.side_plan_gets.push(check);
        return true;
    }
    super::ask_for_plan(s, plan, move |reply| {
        let found = rules::found(reply);
        (
            super::Event::Side(Event::PlanFound(check, found)),
            found != Found::Failed,
        )
    })
}

/// Sends the one plan of the press the input gate let through for
/// `approval`. Nothing goes when anything it names has changed since.
pub(crate) fn press(s: &mut App, approval: &Approval) {
    let mut request = None;
    // Remove… waits from here on.
    tell(s, |sides| {
        request = sides.press(approval);
        request.is_some()
    });
    if request.is_none() {
        alfonso_core::log_line!("a sandbox change: nothing sent, the review changed");
    }
    run(s, request);
}

/// Remove… was pressed for the server whose connection is `id`: opens its
/// question, and reads which Fonsos on this computer can use the server. False
/// when it can't be opened now.
pub(crate) fn ask_removal(s: &mut App, id: &str) -> bool {
    let agents = super::super::candidates(s)
        .into_iter()
        .map(|one| one.id)
        .collect();
    let Some(row) = row(s, id) else {
        return false;
    };
    let mut reads = None;
    tell(s, |sides| {
        reads = sides.ask_removal(&row, agents);
        reads.is_some()
    });
    let asked = reads.is_some();
    run(s, reads.into_iter().flatten());
    asked
}

/// The overview's current row of an installed server eligible for removal.
pub(crate) fn row(s: &App, id: &str) -> Option<Connection> {
    crate::panes::catalog::local_server(s, id)
        .map(|server| server.row().clone())
        .or_else(|| {
            if Shown::peek(&s.data.connections).failed {
                return None;
            }
            crate::panes::catalog::server(s, id).map(|server| server.row().clone())
        })
}

/// The question whether to remove the server is closed, unless it was
/// answered with Remove.
pub(crate) fn close_removal(s: &mut App, id: &str) {
    tell(s, |sides| sides.close_removal(id));
}

/// Sends the one removal of the press the input gate let through for
/// `approval`.
pub(crate) fn remove(s: &mut App, approval: &removal::Approval) {
    let mut request = None;
    tell(s, |sides| {
        request = sides.press_removal(approval);
        true
    });
    run(s, request);
}

/// Sends the one acceptance of the press the input gate let through for
/// `approval`.
pub(crate) fn accept(s: &mut App, approval: &change::Approval) {
    let mut request = None;
    tell(s, |sides| {
        request = Some(sides.press_acceptance(approval));
        true
    });
    run(s, request);
}

/// Check again on a removal there is no telling of: one read of the overview.
pub(crate) fn check_removal(s: &mut App, id: &str) {
    let mut request = None;
    tell(s, |sides| {
        request = sides.check_removal(id);
        request.is_some()
    });
    run(s, request);
}

/// Try again where the adapter's list couldn't be read, or its settings.
pub(crate) fn read_again(s: &mut App, list: bool, settings: bool) {
    let held = held(s);
    held.list_due |= list && held.seen;
    held.settings_due |= settings && held.seen;
    s.wake_for_poll();
}

/// Tells core when the dialog that changes a sandbox is gone, before any
/// answer is judged: nothing more of its press goes.
pub(in crate::source::connections::add_server) fn sweep(s: &mut App) {
    if sides(s).server().is_some() && !dialog_open(s) {
        sides_mut(s).close();
    }
}

/// Tells core of the daemon link `now`, before anything is read on it. True
/// when it is another one.
pub(in crate::source::connections::add_server) fn follow_link(
    s: &mut App,
    now: Option<u64>,
) -> bool {
    let held = held(s);
    if held.link == now {
        return false;
    }
    held.link = now;
    held.watched = false;
    if held.seen {
        held.read_all();
    }
    let mut request = None;
    tell(s, |sides| {
        request = sides.link_changed(now);
        true
    });
    run(s, request);
    true
}

/// Answers the oldest unanswered read of the adapter's settings for a side
/// with `show`, or fails it (none).
#[cfg(test)]
pub(crate) fn answer_settings_for_test(s: &mut App, show: Option<Show>) {
    let calls = Shown::quiet(&mut s.program_reads).calls.as_mut().unwrap();
    let (link, asked) = calls.side_shows.remove(0);
    push(
        &mut s.data,
        Event::Settings(link, asked, show.map(Box::new)),
    );
    s.wake_for_poll();
}

/// Answers the oldest unanswered read of a sandbox change's plan.
#[cfg(test)]
pub(crate) fn answer_plan_get_for_test(s: &mut App, found: Found) {
    let calls = Shown::quiet(&mut s.program_reads).calls.as_mut().unwrap();
    let check = calls.side_plan_gets.remove(0);
    push(&mut s.data, Event::PlanFound(check, found));
    s.wake_for_poll();
}
