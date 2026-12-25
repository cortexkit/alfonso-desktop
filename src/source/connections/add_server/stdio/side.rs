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
//!
//! Only this computer's own modules are asked. The log gets only what failed,
//! never a name, a folder or a program.

use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;

use alfonso_core::panes::catalog::Pick;
use alfonso_core::panes::catalog::add_server::stdio::side::{
    self as rules, Approval, Found, Progress, Request, Sides,
};
use alfonso_core::panes::catalog::add_server::stdio::{Asked, save};
use alfonso_core::panes::settings::safety::{Answer as Applied, Planned, Request as Settings};
use alfonso_core::wire::mcp_adapter::{self, MODULE_ID};
use alfonso_core::wire::no_link;
use alfonso_core::wire::settings::Show;
use subc_client_rs::CallError;

use super::super::super as connections;
use super::super::link;
use crate::dialog::add_server as dialog;
use crate::shown::Shown;
use crate::source::{Data, settings_safety};
use crate::state::App;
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
    s.windows.ids().into_iter().any(|window| {
        let state = s.windows.get(window);
        !state.gate.looks_only()
            && matches!(
                Shown::peek(&state.panes.catalog).pick,
                Some(Pick::LocalServer(_))
            )
            && s.shown_panes(window)
                .iter()
                .any(|(_, component)| *component == Component::Package)
    }) || dialog_open(s)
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
        Event::Planned(press, answer) => sides_mut(s).planned(press, answer),
        Event::Applied(press, answer) => sides_mut(s).applied(press, answer),
        Event::PlanFound(check, found) => {
            sides_mut(s).plan_found(check, found).into_iter().collect()
        }
        Event::Settled(check, show) => {
            tell(s, |sides| sides.settled(check, show.as_deref()));
            Vec::new()
        }
    };
    run(s, next);
    true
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
                tell(s, |sides| sides.settled(check, None));
            }
        }
    }
    Vec::new()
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
    let request = sides_mut(s).press(approval);
    if request.is_none() {
        alfonso_core::log_line!("a sandbox change: nothing sent, the review changed");
    }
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
