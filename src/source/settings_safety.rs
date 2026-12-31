//! Reads and writes of Settings' Safety level page.
//!
//! While the page is in sight it reads `config.safety_levels` and
//! `config.safety_question`, and again whenever a setting changes: the
//! module rows' watch (`settings_waiting`) and Settings' own watch both say
//! so. Where the service can write down matching defaults, the review also
//! reads the picked level's plans before a press can apply them. Apply and
//! Undo each pass the input gate once; the calls after the
//! first (each plan's `config.apply`; Undo's reads of the touched modules,
//! its `config.plan` and that plan's apply) go from the answers before them,
//! never again on their own.
//!
//! The Catalog's Save program, which puts a new local MCP server in the
//! settings, and its Apply and restart, which changes such a server's
//! sandbox, send their settings calls through here too, so that nothing else
//! in the app writes settings this way. The answers go back to the press
//! alone that made the call ([`For`]). Neither changes settings while this
//! page does, nor this page while one of them does: the buttons that wait
//! are off and say why.

use std::collections::BTreeMap;

use alfonso_core::panes::catalog::add_server::stdio::save;
use alfonso_core::panes::settings::safety::{
    self as rules, APPLY_ALL_KIND, Answer, Planned, Read, Request, Safety,
};
use alfonso_core::wire::settings::safety::{SafetyLevel, level_plans_of, levels_of, question_of};
use alfonso_core::wire::settings::{Edit, PlanView, Show, digest, plan_of, said, show_of};
use subc_client_rs::{CallError, SubcConsumer};

use super::connections::add_server::stdio as program;
use super::{Data, Live};
use crate::shown::Shown;
use crate::state::App;

/// What the page knows, and the calls answers have made due.
#[derive(Default)]
pub(crate) struct Inbox {
    pub(crate) page: Safety,
    /// Calls an answer or a watch event made due, which the next poll
    /// sends: the next plan's apply, Undo's next call, reads that check Undo
    /// still holds, plans to discard.
    outbox: Vec<Request>,
    /// Save program, or a change of a local server's sandbox, has a write
    /// out, so Apply and Undo wait.
    program_saving: bool,
}

impl Inbox {
    pub(crate) fn program_saving(&self) -> bool {
        self.program_saving
    }
}

/// Whose press a settings call belongs to: its answer goes there alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum For {
    /// This page's reads, its Apply and its Undo.
    Page,
    /// Save program in Install MCP server.
    Program,
    /// The change of an installed local server's sandbox.
    Sandbox,
}

impl For {
    /// Notes in the log that `what` failed. The daemon's words can name a
    /// setting by its path, which holds the server's name, so of a local
    /// server's call the log gets the error's code alone.
    fn log(self, what: &str, error: &CallError) {
        match (self, error) {
            (Self::Page, error) => alfonso_core::log_line!("settings: {what}: {error}"),
            (Self::Program | Self::Sandbox, CallError::Module(body)) => {
                alfonso_core::log_line!("settings, for a program: {what}: {}", body.code);
            }
            (Self::Program | Self::Sandbox, _) => {
                alfonso_core::log_line!("settings, for a program: {what}: no answer");
            }
        }
    }

    /// The same of an answer this app can't read.
    fn unreadable(self, what: &str, error: impl std::fmt::Display) {
        match self {
            Self::Page => alfonso_core::log_line!("settings: {what}: {error}"),
            Self::Program | Self::Sandbox => {
                alfonso_core::log_line!("settings, for a program: {what}");
            }
        }
    }

    fn planned(self, data: &mut Data, press: u64, answer: Planned) {
        match self {
            Self::Page => take_planned(data, press, answer),
            Self::Program => program::planned(data, press, answer),
            Self::Sandbox => program::side::planned(data, press, answer),
        }
    }

    fn applied(self, data: &mut Data, press: u64, plan: &str, answer: Answer) {
        match self {
            Self::Page => take_applied(data, press, plan, answer),
            Self::Program => program::applied(data, press, plan, answer),
            Self::Sandbox => program::side::applied(data, press, answer),
        }
    }

    fn shown(self, data: &mut Data, serial: u64, shows: Result<BTreeMap<String, Show>, String>) {
        match self {
            Self::Page => take_shows(data, serial, shows),
            Self::Program => program::shown(data, serial, shows),
            Self::Sandbox => program::side::settled(data, serial, shows),
        }
    }
}

#[derive(Default)]
pub(crate) struct Driver {
    /// Whether the page was in sight at the last poll.
    shown: bool,
    #[cfg(test)]
    pub calls: Option<Vec<Request>>,
}

/// Whether the page is in sight: Settings shows it in a window, with no
/// search over it, while the app is linked. A window drawn for pictures
/// reads nothing.
pub(crate) fn wanted(s: &App) -> bool {
    let shown = crate::panes::settings::safety_in_sight(s);
    #[cfg(test)]
    if s.settings_safety.calls.is_some() {
        return shown && s.data.link.is_connected();
    }
    shown && !s.sample() && s.data.link.is_connected() && s.run().has_real_window()
}

impl Driver {
    fn linked(&self, live: Option<&Live>) -> bool {
        #[cfg(test)]
        if self.calls.is_some() {
            return true;
        }
        live.is_some_and(|live| live.consumer.get().is_some())
    }

    fn send(&mut self, live: Option<&Live>, whose: For, request: Request) {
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
                    let (read, question) = read(&consumer).await;
                    out.change(move |data| take_read(data, serial, read, question));
                });
            }
            Request::Review { serial, level } => {
                live.runtime.spawn(async move {
                    let answer = level_plans(
                        consumer
                            .config_plan_level_all(level.wire())
                            .await
                            .map(level_plans_of),
                    );
                    out.change(move |data| take_review(data, serial, answer));
                });
            }
            Request::Plan { press, level } => {
                live.runtime.spawn(async move {
                    let answer = level_plans(
                        consumer
                            .config_plan_level(level.wire())
                            .await
                            .map(level_plans_of),
                    );
                    out.change(move |data| whose.planned(data, press, answer));
                });
            }
            Request::Apply {
                press,
                digest: plan,
            } => {
                let Ok(sent) = digest(&plan) else { return };
                live.runtime.spawn(async move {
                    let result = consumer
                        .config_apply(sent)
                        .await
                        .map(|applied| applied.generation);
                    if let Err(error) = &result {
                        whose.log("applying a plan", error);
                    }
                    let result = result.as_ref().map(|at| *at);
                    let answer = match whose {
                        For::Page => rules::apply_answer(result),
                        For::Program | For::Sandbox => save::apply_answer(result),
                    };
                    out.change(move |data| whose.applied(data, press, &plan, answer));
                });
            }
            Request::Discard(plan) => {
                let Ok(plan) = digest(&plan) else { return };
                // Pending plans expire, so there is nothing to retry.
                live.runtime.spawn(async move {
                    if let Err(error) = consumer.config_plan_discard(plan).await {
                        whose.log("discarding a plan", &error);
                    }
                });
            }
            Request::Shows { serial, modules } => {
                live.runtime.spawn(async move {
                    let shows = shows(&consumer, whose, modules).await;
                    out.change(move |data| whose.shown(data, serial, shows));
                });
            }
            Request::UndoPlan {
                press,
                bases,
                edits,
            } => {
                let edits = edits.iter().map(Edit::config_edit).collect();
                live.runtime.spawn(async move {
                    let answer = match consumer.config_plan(Some(bases), Some(edits)).await {
                        Ok(view) => match plan_of(view) {
                            Ok(plan) => Planned::Plans(vec![plan]),
                            Err(error) => {
                                whose.unreadable("an unreadable plan", error);
                                Planned::Failed(
                                    alfonso_core::wire::settings::lifecycle::UNREADABLE.into(),
                                )
                            }
                        },
                        Err(error) if whose != For::Page => {
                            whose.log("planning a program’s entry", &error);
                            save::plan_answer(Err(&error))
                        }
                        Err(error) => planned_error(error),
                    };
                    out.change(move |data| whose.planned(data, press, answer));
                });
            }
        }
    }
}

fn level_plans(result: Result<Result<Vec<PlanView>, serde_json::Error>, CallError>) -> Planned {
    match result {
        Ok(Ok(plans)) => Planned::Plans(plans),
        Ok(Err(error)) => {
            alfonso_core::log_line!("settings: an unreadable level plan: {error}");
            Planned::Failed(alfonso_core::wire::settings::lifecycle::UNREADABLE.into())
        }
        Err(error) => planned_error(error),
    }
}

/// A plan call's refusal, as the page takes it.
fn planned_error(error: CallError) -> Planned {
    alfonso_core::log_line!("settings: planning a safety level change: {error}");
    match error {
        CallError::Module(body) if body.code == "config_changed_since_review" => Planned::Changed,
        // An answer that came but couldn't be read reaches the app as
        // `NotSent`.
        error if alfonso_core::wire::maybe_sent(&error) => Planned::Lost,
        error => Planned::Failed(said(&error)),
    }
}

/// `config.show` of each module's own settings, one after the other. Any
/// one that fails fails the read.
async fn shows(
    consumer: &SubcConsumer,
    whose: For,
    modules: Vec<String>,
) -> Result<BTreeMap<String, Show>, String> {
    let mut found = BTreeMap::new();
    for module in modules {
        let reply = consumer
            .config_show(module.clone(), None, None)
            .await
            .map_err(|error| {
                whose.log(&format!("reading {module}’s settings"), &error);
                said(&error)
            })?;
        let show = show_of(reply).map_err(|error| {
            whose.unreadable(&format!("unreadable settings of {module}"), error);
            alfonso_core::wire::settings::lifecycle::UNREADABLE.to_owned()
        })?;
        found.insert(module, show);
    }
    Ok(found)
}

/// Both reads, one after the other. A question that can't be read leaves
/// the level cards without their sentences; the levels still show.
async fn read(
    consumer: &SubcConsumer,
) -> (Read, Option<alfonso_core::wire::settings::safety::Question>) {
    let levels = match consumer.config_safety_levels().await {
        Ok(reply) => match levels_of(reply) {
            Ok(levels) => Read::Levels(Box::new(levels)),
            Err(error) => {
                alfonso_core::log_line!("settings: unreadable safety levels: {error}");
                Read::Failed(alfonso_core::wire::settings::lifecycle::UNREADABLE.into())
            }
        },
        Err(error) if rules::no_levels(&error) => Read::Old,
        Err(error) => {
            alfonso_core::log_line!("settings: reading the safety levels: {error}");
            Read::Failed(said(&error))
        }
    };
    let question = match consumer.config_safety_question().await {
        Ok(reply) => question_of(reply)
            .map_err(|error| {
                alfonso_core::log_line!("settings: an unreadable safety question: {error}")
            })
            .ok(),
        Err(error) => {
            alfonso_core::log_line!("settings: reading the safety question: {error}");
            None
        }
    };
    (levels, question)
}

pub(crate) fn take_read(
    data: &mut Data,
    serial: u64,
    read: Read,
    question: Option<alfonso_core::wire::settings::safety::Question>,
) {
    Shown::apply(&mut data.settings_safety, |inbox| {
        inbox.page.read_answered(serial, read, question)
    });
}

pub(crate) fn take_planned(data: &mut Data, press: u64, answer: Planned) {
    Shown::apply(&mut data.settings_safety, |inbox| {
        let next = inbox.page.planned(press, answer);
        inbox.outbox.extend(next);
        true
    });
}

pub(crate) fn take_review(data: &mut Data, serial: u64, answer: Planned) {
    Shown::apply(&mut data.settings_safety, |inbox| {
        inbox.page.review_answered(serial, answer)
    });
}

pub(crate) fn describe(data: &mut Data, plan_all: Option<bool>) {
    Shown::apply(&mut data.settings_safety, |inbox| {
        inbox.page.describe(plan_all)
    });
}

pub(crate) fn take_applied(data: &mut Data, press: u64, plan: &str, answer: Answer) {
    let landed = matches!(answer, Answer::Applied(_));
    Shown::apply(&mut data.settings_safety, |inbox| {
        let next = inbox.page.applied(press, plan, answer);
        inbox.outbox.extend(next);
        // When the level landed, by the app's real clock: the drawn clock
        // moves once a minute, and the words beside Undo start at "just now".
        if landed {
            inbox.page.stamp(crate::state::now_ms());
        }
        true
    });
}

pub(crate) fn take_shows(
    data: &mut Data,
    serial: u64,
    shows: Result<BTreeMap<String, Show>, String>,
) {
    Shown::apply(&mut data.settings_safety, |inbox| {
        let offered = inbox.page.undo().is_some();
        let next = inbox.page.shown(serial, shows);
        inbox.outbox.extend(next);
        offered != inbox.page.undo().is_some() || inbox.page.busy()
    });
}

/// The module rows' watch said `module`'s settings changed, or on a
/// resync (None) that any might have: the page reads again, and Undo checks
/// the level is still the newest settings change.
pub(crate) fn settings_changed(data: &mut Data, module: Option<&str>) {
    Shown::apply(&mut data.settings_safety, |inbox| {
        let offered = inbox.page.undo().is_some();
        let due = inbox.page.recheck();
        let next = inbox.page.settings_changed(module);
        inbox.outbox.extend(next);
        due || offered != inbox.page.undo().is_some()
    });
}

/// A setting changed somewhere: the page reads again.
pub(crate) fn read_again(data: &mut Data) {
    Shown::apply(&mut data.settings_safety, |inbox| inbox.page.recheck());
}

/// Starts the read that is due while the page is in sight, and sends the
/// calls answers made due. Returns whether the page changed.
pub(crate) fn poll(s: &mut App) -> bool {
    let wanted = wanted(s);
    let mut changed = false;
    let driver = Shown::quiet(&mut s.settings_safety);
    if wanted && !driver.shown {
        // Coming into sight, the page reads again: a change made while
        // Settings was closed may not have reached a watch.
        Shown::apply(&mut s.data.settings_safety, |inbox| {
            changed = inbox.page.recheck();
            changed
        });
    }
    Shown::quiet(&mut s.settings_safety).shown = wanted;
    let linked = s.settings_safety.linked(s.live.as_ref());
    let mut requests = std::mem::take(&mut Shown::quiet(&mut s.data.settings_safety).outbox);
    if wanted && linked {
        Shown::apply(&mut s.data.settings_safety, |inbox| {
            let read = inbox
                .page
                .begin_read()
                .or_else(|| inbox.page.begin_review());
            let started = read.is_some();
            requests.extend(read);
            started
        });
    }
    for request in requests {
        Shown::quiet(&mut s.settings_safety).send(s.live.as_ref(), For::Page, request);
    }
    changed
}

/// Sends `request`, one settings call of Save program, whose answer goes back
/// to that press. False when there is no link, and nothing left.
pub(crate) fn send_for_program(s: &mut App, request: Request) -> bool {
    send_for(s, For::Program, request)
}

/// The same for a change of an installed local server's sandbox.
pub(crate) fn send_for_sandbox(s: &mut App, request: Request) -> bool {
    send_for(s, For::Sandbox, request)
}

fn send_for(s: &mut App, whose: For, request: Request) -> bool {
    let driver = Shown::quiet(&mut s.settings_safety);
    let linked = driver.linked(s.live.as_ref());
    if linked {
        driver.send(s.live.as_ref(), whose, request);
    }
    linked
}

/// Whether Apply or Undo on this page is under way, so Save program and a
/// change of a sandbox wait.
pub(crate) fn level_changing(s: &App) -> bool {
    s.data.settings_safety.page.busy()
}

/// Save program or a change of a sandbox has a write out, or neither has one
/// any more.
pub(crate) fn program_saves(s: &mut App, saving: bool) {
    Shown::apply(&mut s.data.settings_safety, |inbox| {
        std::mem::replace(&mut inbox.program_saving, saving) != saving
    });
}

/// A press of Apply: the reviewed digests must still be the ones the button
/// was drawn for. On an older service the changes are checked after planning.
pub(crate) fn press_apply(
    s: &mut App,
    control: &str,
    drawn: Option<&alfonso_core::gate::Operation>,
    tx: &rune::Tx,
) {
    let Some(operation) = s.data.settings_safety.page.operation() else {
        return;
    };
    if (operation.kind == APPLY_ALL_KIND || drawn.is_some()) && drawn != Some(&operation) {
        return;
    }
    if tx.key_repeat()
        || s.data.settings_safety.program_saving()
        || !s.settings_safety.linked(s.live.as_ref())
    {
        return;
    }
    if !s.allows(control, &operation, tx) {
        return;
    }
    let mut sent = None;
    Shown::apply(&mut s.data.settings_safety, |inbox| {
        sent = inbox.page.send_apply(&operation);
        sent.is_some()
    });
    if let Some(request) = sent {
        Shown::quiet(&mut s.settings_safety).send(s.live.as_ref(), For::Page, request);
    }
}

/// A press of Undo: starts the one Undo (its reads of the touched modules,
/// then its plan and that plan's apply), if the input gate lets this press
/// through.
pub(crate) fn press_undo(s: &mut App, control: &str, tx: &rune::Tx) {
    let Some(operation) = s.data.settings_safety.page.undo_operation() else {
        return;
    };
    if tx.key_repeat()
        || s.data.settings_safety.program_saving()
        || !s.settings_safety.linked(s.live.as_ref())
    {
        return;
    }
    if !s.allows(control, &operation, tx) {
        return;
    }
    let mut sent = None;
    Shown::apply(&mut s.data.settings_safety, |inbox| {
        sent = inbox.page.send_undo(&operation);
        sent.is_some()
    });
    if let Some(request) = sent {
        Shown::quiet(&mut s.settings_safety).send(s.live.as_ref(), For::Page, request);
    }
}

/// Shows `level` below the cards; changes nothing else.
pub(crate) fn pick(s: &mut App, level: SafetyLevel) {
    Shown::apply(&mut s.data.settings_safety, |inbox| inbox.page.pick(level));
}

/// Opens the page afresh, on the level the computer is at.
pub(crate) fn enter(s: &mut App) {
    Shown::apply(&mut s.data.settings_safety, |inbox| {
        inbox.page.enter();
        true
    });
}

/// Opens or closes one of the page's folds.
pub(crate) fn fold(s: &mut App, never: bool) {
    Shown::apply(&mut s.data.settings_safety, |inbox| {
        let open = if never {
            &mut inbox.page.never_open
        } else {
            &mut inbox.page.same_open
        };
        *open = !*open;
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plan whose answer couldn't be read may stand, as one whose answer
    /// never came may.
    #[test]
    fn a_plan_that_may_have_arrived_is_lost_and_one_that_never_left_failed() {
        for error in [
            CallError::OutcomeUnknown("no answer".into()),
            CallError::NotSent("the answer couldn’t be read".into()),
        ] {
            assert_eq!(planned_error(error), Planned::Lost);
        }
        assert!(matches!(
            planned_error(alfonso_core::wire::no_link()),
            Planned::Failed(_)
        ));
    }
}
