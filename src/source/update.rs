//! Updates this computer by starting the installed `ck`: reads the plan
//! (`ck --json upgrade --dry-run`), starts exactly that plan once
//! (`ck upgrade --stream --plan …`), and follows the run's lines, its own or
//! one started elsewhere (`ck upgrade --follow …`). A press can ask `ck`
//! to stop the shown run before it changes anything (`ck --json upgrade --stop …`).
//!
//! `ck` does the work in a process of its own, so closing the dialog or the
//! app leaves it alone. When the run's lines stop short, `ck` is asked once
//! how it stands instead of treating silence as an ending.
//! That is the difference from setup's driver ([`super::setup`]), whose
//! child is setup itself.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use alfonso_core::panes::settings::updates::Row;
use alfonso_core::panes::update::{self as rules, Next, Plan, Run, drain};
#[cfg(not(test))]
use alfonso_core::setup::inputs::Ck;
use alfonso_core::setup::upgrade::{self, RunState};
use alfonso_core::wire::update_restart::Restart;
use alfonso_core::wire::updates::{self, Report};

#[cfg(not(test))]
use super::setup::process::{self, Child};
use super::setup::{Feed, Recording, Said, Stopped};
use super::{Change, Data, Live, Out};
use crate::instance;
use crate::shown::Shown;

/// What the dialog shows: the plan before an update, then the run. Every
/// window shows the same one.
#[derive(Debug, Default)]
pub(crate) struct Read {
    pub(crate) plan: Plan,
    pub(crate) run: Option<Run>,
    /// What the current connection advertised in server.describe.
    drain_advertised: bool,
    pub(crate) waiting: Vec<WaitingRow>,
    /// The newest child for each, so that a late answer of an older one
    /// changes nothing.
    plan_number: u64,
    run_number: u64,
    last_number: Option<u64>,
    stop_number: u64,
    /// This app started the run shown, so its lines go only here.
    from_here: bool,
    /// What the last answer asks for. The poll does it.
    next: Option<Next>,
    /// The dialog has shown how the run ended.
    seen: bool,
    /// What the last run left as it was, when it updated only some of its
    /// parts. It outlasts the run: reading the plan that finishes it drops
    /// the run.
    pub(crate) left: Option<Row>,
    pub(crate) left_run: Option<String>,
    /// This Alfonso has just opened and asked how the newest run stands. It
    /// takes a bad end from the answer, once ([`Run::ended_before`]).
    opening: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WaitingRow {
    pub(crate) part: String,
    pub(crate) line: String,
    pub(crate) key: Option<drain::Key>,
    pub(crate) appearance: u64,
}

pub(crate) fn describe_drain(data: &mut Data, supported: bool) {
    Shown::apply(&mut data.update, |read| {
        std::mem::replace(&mut read.drain_advertised, supported) != supported
    });
}

impl Read {
    /// The Updates page's row for a run whose bad end no dialog has shown,
    /// or that is out of sight.
    pub(crate) fn unseen_end(&self) -> Option<Row> {
        let run = self.run.as_ref()?;
        (!self.seen || !run.over())
            .then(|| rules::end_row(run))
            .flatten()
    }
}

/// What the window says of a run outside the dialog. It changes far less
/// often than the run's own lines, so the bars and the Updates page read
/// this and not the run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Outside {
    /// The Updates page's line while a run is on.
    pub(crate) line: Option<String>,
    /// Its row for a run that ended badly while no dialog showed it.
    pub(crate) ended: Option<Row>,
    /// That run updated only some of its parts.
    pub(crate) unfinished: bool,
    /// What the last run left as it was, while the check for updates says
    /// that the last update isn't finished.
    pub(crate) left: Option<Row>,
    /// The link is gone because the run restarts CortexKit.
    pub(crate) restarting: bool,
}

impl Outside {
    pub(crate) fn running(&self) -> bool {
        self.line.is_some()
    }
}

/// How long the app waits for the plan, which may first have to fetch the
/// signed list, and for how the newest run stands. Both only read, so giving
/// one up changes nothing.
const PLAN_WAIT: Duration = Duration::from_secs(120);
const LAST_WAIT: Duration = Duration::from_secs(30);
/// A stop can wait up to 15 seconds for the run, plus time to start `ck`.
const STOP_WAIT: Duration = Duration::from_secs(20);

/// What a scene or a test plays in place of `ck`, each in the order asked
/// for. Once it runs out, `ck` stays silent.
#[derive(Default)]
#[cfg_attr(not(any(feature = "tooling", test)), allow(dead_code))]
pub(crate) struct Script {
    /// What the commands that print one object answer.
    pub(crate) answers: VecDeque<String>,
    #[cfg(test)]
    pub(crate) stop_start_failure: bool,
    pub(crate) runs: VecDeque<Recording>,
    /// Every command the app would have started.
    pub(crate) asked: Vec<Vec<String>>,
    #[cfg(any(test, feature = "tooling"))]
    pub(crate) drain_answers: Option<VecDeque<Result<bool, String>>>,
    #[cfg(test)]
    pub(crate) drained: Vec<String>,
    feed: Option<Feed>,
}

#[cfg(any(feature = "tooling", test))]
impl Script {
    pub(crate) fn answering(answers: impl IntoIterator<Item = String>) -> Self {
        Self {
            answers: answers.into_iter().collect(),
            ..Self::default()
        }
    }
}

pub(crate) struct Driver {
    send: Sender<Change>,
    changes: Receiver<Change>,
    numbers: u64,
    pub(crate) script: Option<Script>,
    pub(crate) restart: Restart,
    /// The run the service last named that was followed, so that one the
    /// person has seen end isn't opened again while the service still names
    /// it.
    named: Option<String>,
    /// `ck` was asked for a run since the link was last up.
    looked: bool,
    /// `ck` was asked once, as this Alfonso opened, how the newest run stands.
    opened: bool,
    /// No window shows the dialog. A plan that `ck` refused is then read
    /// again only once the person opens it.
    pub(crate) unwatched: bool,
    #[cfg(test)]
    pub(crate) live_attempts: usize,
}

impl Default for Driver {
    fn default() -> Self {
        let (send, changes) = channel();
        Self {
            send,
            changes,
            numbers: 0,
            script: None,
            restart: Restart::default(),
            named: None,
            looked: false,
            opened: false,
            unwatched: false,
            #[cfg(test)]
            live_attempts: 0,
        }
    }
}

/// Takes one thing a run's child said, if it is still the newest child.
fn heard(data: &mut Data, number: u64, said: Said, now_ms: i64) {
    Shown::apply(&mut data.update, |read| {
        if read.run_number != number {
            return false;
        }
        let Some(run) = &mut read.run else {
            return false;
        };
        match said {
            Said::Line(line) => run.apply_at(line, now_ms.max(0) as u64),
            Said::Stopped(Stopped::Exit(code)) => {
                let next = run.process_ended(code);
                if next != Next::Nothing {
                    read.next = Some(next);
                }
                true
            }
            Said::Stopped(stopped) => {
                if let Some(failure) = stopped.failure() {
                    run.cant_start(failure);
                }
                true
            }
        }
    });
}

/// One finished command: what it printed, or why it was never run.
type Answer = Result<Vec<u8>, Stopped>;

fn plan_answered(data: &mut Data, number: u64, answer: Answer) {
    Shown::apply(&mut data.update, |read| {
        if read.plan_number != number {
            return false;
        }
        let Plan::Reading { note } = &mut read.plan else {
            return false;
        };
        let note = note.take();
        read.plan = match answer {
            Ok(stdout) => Plan::Read {
                planned: upgrade::read_plan(&stdout),
                note,
            },
            Err(stopped) => Plan::CantAsk(
                stopped
                    .failure()
                    .map_or(rules::UNREADABLE, rules::cant_start)
                    .into(),
            ),
        };
        true
    });
}

fn last_answered(data: &mut Data, number: u64, answer: Answer) {
    let last = answer.ok().and_then(|stdout| upgrade::read_last(&stdout));
    Shown::apply(&mut data.update, |read| {
        if read.last_number != Some(number) {
            return false;
        }
        read.last_number = None;
        match &mut read.run {
            Some(run) if !run.over() => {
                read.next = Some(run.last_answered(last));
                true
            }
            // No run was known, or only one that has ended: another that goes
            // on now is worth following. As Alfonso opens, so is a bad end
            // that came while it was closed.
            ended => {
                let known = ended.as_ref().and_then(Run::id);
                let opening = std::mem::take(&mut read.opening) && ended.is_none();
                let Some(last) = last.filter(|last| known != Some(last.run_id.as_str())) else {
                    return false;
                };
                if last.state == RunState::Running {
                    read.next = Some(Next::Follow {
                        id: last.run_id,
                        can_stop: Some(last.can_stop),
                    });
                    return false;
                }
                let told = opening.then(|| Run::ended_before(last, crate::state::now_ms()));
                let Some(run) = told.flatten() else {
                    return false;
                };
                read.run = Some(run);
                read.seen = false;
                read.from_here = false;
                true
            }
        }
    });
}

fn stop_answered(data: &mut Data, number: u64, id: &str, answer: Answer) {
    Shown::apply(&mut data.update, |read| {
        if read.stop_number != number {
            return false;
        }
        let Some(run) = &mut read.run else {
            return false;
        };
        let reply = answer
            .ok()
            .and_then(|stdout| upgrade::read_stop(&stdout, id));
        let (changed, next) = run.stop_answered(id, reply);
        if next != Next::Nothing {
            read.next = Some(next);
        }
        changed
    });
}

fn drain_answered(data: &mut Data, key: &drain::Key, attempt: u64, answer: Result<bool, String>) {
    // Both successful replies leave the stream in charge of ending the wait.
    // `ended: false` only says the service did not need to end it for us.
    if let Err(why) = answer {
        alfonso_core::log_line!("update: restarting a part early: {why}");
        Shown::apply(&mut data.update, |read| {
            read.run
                .as_mut()
                .is_some_and(|run| run.drain_failed(key, attempt))
        });
    }
}

impl Driver {
    pub(crate) fn drain_supported(&self, data: &Data) -> bool {
        #[cfg(any(test, feature = "tooling"))]
        if self
            .script
            .as_ref()
            .is_some_and(|script| script.drain_answers.is_none())
        {
            return false;
        }
        Shown::peek(&data.update).drain_advertised
    }

    pub(crate) fn drain_available(
        &self,
        data: &Data,
        live: Option<&Live>,
        run: instance::Run,
    ) -> bool {
        if !self.drain_supported(data) {
            return false;
        }
        #[cfg(any(test, feature = "tooling"))]
        if self
            .script
            .as_ref()
            .is_some_and(|script| script.drain_answers.is_some())
        {
            return true;
        }
        run.read_live(|| run.desktop(|| ())).flatten().is_some()
            && live
                .and_then(|live| live.consumer.get())
                .is_some_and(|consumer| data.settings_reads.reads_over(consumer.current_epoch()))
    }

    /// Only the gate-approved press for this run, part and wait calls here.
    pub(crate) fn drain_now(
        &mut self,
        data: &mut Data,
        live: Option<&Live>,
        run: instance::Run,
        key: drain::Key,
        attempt: u64,
        now_ms: u64,
    ) -> bool {
        if !self.drain_available(data, live, run) {
            return false;
        }
        let mut pressed = false;
        Shown::apply(&mut data.update, |read| {
            pressed = read
                .run
                .as_mut()
                .is_some_and(|run| run.press_drain(&key, attempt, now_ms));
            pressed
        });
        if !pressed {
            return false;
        }
        let out = self.out(live);
        #[cfg(any(test, feature = "tooling"))]
        if let Some(script) = &mut self.script
            && let Some(answers) = &mut script.drain_answers
        {
            #[cfg(test)]
            script.drained.push(key.module_id.clone());
            if let Some(answer) = answers.pop_front() {
                out.change(move |data| drain_answered(data, &key, attempt, answer));
            }
            return true;
        }
        if let Some((live, consumer)) = live.and_then(|live| {
            live.consumer
                .get()
                .cloned()
                .map(|consumer| (live, consumer))
        }) {
            let epoch = consumer.current_epoch();
            live.runtime.spawn(async move {
                if consumer.current_epoch() != epoch {
                    return;
                }
                let answer = alfonso_core::wire::conn::drain_now(&consumer, &key.module_id).await;
                out.change(move |data| drain_answered(data, &key, attempt, answer));
            });
        }
        true
    }

    /// Whether a run is on, so that the dialog shows it and starts none.
    pub(crate) fn running(data: &Data) -> bool {
        Shown::peek(&data.update)
            .run
            .as_ref()
            .is_some_and(|run| !run.over())
    }

    /// Whether an update this app started goes on. One whose lines were lost
    /// for good goes on by itself, and closing the app cuts nothing off.
    pub(crate) fn runs_from_here(data: &Data) -> bool {
        data.update.from_here
            && data
                .update
                .run
                .as_ref()
                .is_some_and(|run| !run.over() && !run.out_of_sight())
    }

    /// Only the person's own live window starts `ck`: a window a script
    /// drives, a sample, a scene, a copy started only to look at a build and
    /// the setup program start nothing.
    fn may_start(&mut self, live: Option<&Live>, run: instance::Run) -> bool {
        if self.script.is_some() {
            return true;
        }
        let allowed = run.read_live(|| run.desktop(|| ())).flatten().is_some();
        #[cfg(test)]
        {
            let _ = live;
            self.live_attempts += usize::from(allowed);
            false
        }
        #[cfg(not(test))]
        {
            allowed && live.is_some()
        }
    }

    fn out(&self, live: Option<&Live>) -> Out {
        Out {
            send: self.send.clone(),
            waker: live.map_or_else(|| Arc::new(|| {}) as rune::Waker, Live::poll_waker),
        }
    }

    /// Starts a child that prints a run's lines. The caller has checked
    /// [`Self::may_start`].
    fn stream(&mut self, live: Option<&Live>, args: Vec<String>, starts: bool) -> u64 {
        self.numbers += 1;
        let number = self.numbers;
        let out = self.out(live);
        if let Some(script) = &mut self.script {
            script.asked.push(args);
            let feed = script
                .feed
                .insert(Feed::timed("update", out, number, false, heard));
            #[cfg(any(feature = "tooling", test))]
            if let Some(recording) = script.runs.pop_front() {
                recording.replay(feed);
            }
            #[cfg(not(any(feature = "tooling", test)))]
            let _ = feed;
            return number;
        }
        #[cfg(not(test))]
        if let Some(live) = live {
            alfonso_core::log_line!(
                "update: {} ck upgrade",
                if starts { "starting" } else { "following" }
            );
            let kind = if starts {
                Child::StartsUpdate
            } else {
                Child::FollowsUpdate
            };
            let feed = Feed::timed("update", out, number, true, heard);
            // Nothing here keeps hold of the child, so nothing can stop it.
            drop(process::start(live, feed, Ck::Installed, args, kind));
        }
        #[cfg(test)]
        let _ = starts;
        number
    }

    /// Runs a command that prints one object. Unlike a read, a stop must
    /// go on if Alfonso quits or gives up waiting for its answer.
    fn command(
        &mut self,
        live: Option<&Live>,
        args: Vec<String>,
        wait: Duration,
        reads: bool,
        answered: impl FnOnce(&mut Data, u64, Answer) + Send + 'static,
    ) -> u64 {
        self.numbers += 1;
        let number = self.numbers;
        let out = self.out(live);
        if let Some(script) = &mut self.script {
            script.asked.push(args);
            #[cfg(test)]
            if !reads && std::mem::take(&mut script.stop_start_failure) {
                out.change(move |data| {
                    answered(data, number, Err(Stopped::CantStart("ck".into())))
                });
                return number;
            }
            if let Some(answer) = script.answers.pop_front() {
                out.change(move |data| answered(data, number, Ok(answer.into_bytes())));
            }
            return number;
        }
        #[cfg(not(test))]
        if let Some(live) = live {
            live.runtime.spawn(async move {
                use super::ck::{self, NotRun};
                let answer = match tokio::time::timeout(wait, ck::answer(args, reads)).await {
                    Ok(Ok((_, stdout))) => Ok(stdout),
                    Ok(Err(NotRun::NotFound(paths))) => Err(Stopped::NotFound(paths)),
                    Ok(Err(NotRun::CantStart(path))) => Err(Stopped::CantStart(path)),
                    Err(_) => Ok(Vec::new()),
                };
                out.change(move |data| answered(data, number, answer));
            });
        }
        #[cfg(test)]
        let _ = wait;
        number
    }

    /// Reads the plan for the dialog's first page, in place of an ended run
    /// and of any plan read before. `note` is why the person sees a plan
    /// again. A run that goes on stays.
    pub(crate) fn read_plan(
        &mut self,
        data: &mut Data,
        live: Option<&Live>,
        run: instance::Run,
        note: Option<String>,
    ) {
        if Self::running(data) {
            return;
        }
        let number = if self.may_start(live, run) {
            self.command(live, upgrade::plan_args(), PLAN_WAIT, true, plan_answered)
        } else {
            0
        };
        let read = &mut *data.update;
        read.run = None;
        read.plan = Plan::Reading { note };
        read.plan_number = number;
    }

    /// Starts an update of exactly the plan `digest` names. Only a press the
    /// input gate admitted for that very plan calls this. It starts nothing
    /// while a run goes on, or once the plan shown is another one or has
    /// already been used: one press, one update.
    pub(crate) fn start(
        &mut self,
        data: &mut Data,
        live: Option<&Live>,
        run: instance::Run,
        (digest, backup): (&str, bool),
        parent_window: Option<usize>,
    ) -> bool {
        if !Self::may_begin(data, digest, backup) || !self.may_start(live, run) {
            return false;
        }
        let args = upgrade::start_args(digest, backup, parent_window);
        let number = self.stream(live, args, true);
        let read = &mut *data.update;
        read.plan = Plan::None;
        read.run = Some(Run::started(digest));
        read.seen = false;
        read.from_here = true;
        read.run_number = number;
        read.last_number = None;
        read.opening = false;
        self.take(data, live, run);
        true
    }

    /// Whether an update of the plan `digest` names, with that choice of
    /// backup, may start now.
    pub(crate) fn may_begin(data: &Data, digest: &str, backup: bool) -> bool {
        !Self::running(data) && Shown::peek(&data.update).plan.may_start(digest, backup)
    }

    pub(crate) fn may_stop(data: &Data, id: &str) -> bool {
        Shown::peek(&data.update)
            .run
            .as_ref()
            .is_some_and(|run| run.may_stop(id))
    }

    /// Only a press that passed the gate for this run can send a stop.
    pub(crate) fn stop(
        &mut self,
        data: &mut Data,
        live: Option<&Live>,
        run: instance::Run,
        id: &str,
    ) -> bool {
        if !Self::may_stop(data, id) || !self.may_start(live, run) {
            return false;
        }
        let Some(args) = upgrade::stop_args(id) else {
            return false;
        };
        let read = &mut *data.update;
        if !read.run.as_mut().is_some_and(|run| run.request_stop(id)) {
            return false;
        }
        let id = id.to_owned();
        read.stop_number =
            self.command(live, args, STOP_WAIT, false, move |data, number, answer| {
                stop_answered(data, number, &id, answer);
            });
        true
    }

    /// Follows the run `id`, which goes on whether anybody follows it or
    /// not. What is known of it stays.
    fn follow(
        &mut self,
        data: &mut Data,
        live: Option<&Live>,
        run: instance::Run,
        id: &str,
        can_stop: Option<bool>,
    ) {
        let Some(args) = upgrade::follow_args(id) else {
            alfonso_core::log_line!("update: the run's id can't be followed");
            return;
        };
        if !self.may_start(live, run) {
            return;
        }
        let number = self.stream(live, args, false);
        let read = &mut *data.update;
        if read.run.as_ref().and_then(Run::id) != Some(id) {
            read.run = Some(Run::followed(id, can_stop));
            read.seen = false;
            read.from_here = false;
            read.plan = Plan::None;
        }
        read.run_number = number;
        read.last_number = None;
        read.opening = false;
    }

    /// Try again on a run that is out of sight.
    pub(crate) fn look_again(&mut self, data: &mut Data, live: Option<&Live>, run: instance::Run) {
        Shown::apply(&mut data.update, |read| {
            let Some(shown) = &mut read.run else {
                return false;
            };
            read.next = Some(shown.look_again());
            true
        });
        self.take(data, live, run);
    }

    /// Asks `ck` once how the newest run stands, as this Alfonso opens. An
    /// update closes Alfonso and opens it again, so this one may never have
    /// seen that it left parts as they were.
    pub(crate) fn look_back(&mut self, data: &mut Data, live: Option<&Live>, run: instance::Run) {
        if std::mem::replace(&mut self.opened, true) || !self.may_start(live, run) {
            return;
        }
        self.read_last(data, live);
        let read = Shown::quiet(&mut data.update);
        read.opening = true;
    }

    fn read_last(&mut self, data: &mut Data, live: Option<&Live>) {
        let number = self.command(live, upgrade::last_args(), LAST_WAIT, true, last_answered);
        Shown::quiet(&mut data.update).last_number = Some(number);
    }

    /// Follows a run that goes on and that this app doesn't know: one the
    /// service names, or, while there is no link to ask the service over,
    /// one that `ck` names, asked once each time the link is lost.
    pub(crate) fn find_running(
        &mut self,
        data: &mut Data,
        live: Option<&Live>,
        run: instance::Run,
        no_link: bool,
    ) {
        if let Some(id) = Shown::peek(&data.update).run.as_ref().and_then(Run::id)
            && self.named.as_deref() != Some(id)
        {
            self.named = Some(id.to_owned());
        }
        if Self::running(data) {
            return;
        }
        let named = match &Shown::peek(&data.software).0 {
            Report::Snapshot(status) => updates::running(status),
            _ => None,
        };
        if let Some(id) = named
            && self.named.as_deref() != Some(id)
        {
            let id = id.to_owned();
            self.follow(data, live, run, &id, None);
            self.named = Some(id);
        }
        if live.is_some() && !self.opened && Shown::peek(&data.update).run.is_none() {
            self.look_back(data, live, run);
            self.looked = no_link;
        } else if !no_link {
            self.looked = false;
        } else if !std::mem::replace(&mut self.looked, true)
            && (Shown::peek(&data.update).run.is_none()
                || Shown::peek(&data.update).unseen_end().is_some())
            && self.may_start(live, run)
        {
            self.read_last(data, live);
        }
    }

    /// Applies what the children said since the last poll, and does what
    /// that asks for.
    pub(crate) fn take(
        &mut self,
        data: &mut Data,
        live: Option<&Live>,
        run: instance::Run,
    ) -> bool {
        self.take_at(data, live, run, 0)
    }

    pub(crate) fn take_at(
        &mut self,
        data: &mut Data,
        live: Option<&Live>,
        run: instance::Run,
        now_ms: i64,
    ) -> bool {
        let before = crate::shown::write_stamp();
        loop {
            while let Ok(change) = self.changes.try_recv() {
                #[cfg(any(feature = "tooling", test))]
                crate::poll_log::arrival(change.producer, || (change.apply)(data, now_ms));
                #[cfg(not(any(feature = "tooling", test)))]
                (change.apply)(data, now_ms);
            }
            match Shown::quiet(&mut data.update).next.take() {
                None | Some(Next::Nothing) => break,
                Some(Next::AskLast) => {
                    if Self::running(data) && self.may_start(live, run) {
                        self.read_last(data, live);
                    }
                }
                Some(Next::Follow { id, can_stop }) => self.follow(data, live, run, &id, can_stop),
            }
        }
        if !self.unwatched
            && let Some(note) = Shown::peek(&data.update)
                .run
                .as_ref()
                .and_then(Run::plan_again)
        {
            self.read_plan(data, live, run, Some(note));
        }
        crate::shown::write_stamp() != before
    }

    /// The dialog is shown. Once the run is over, it has shown how.
    pub(crate) fn saw(&mut self, data: &mut Data) {
        if !Self::running(data) && !Shown::peek(&data.update).seen {
            Shown::quiet(&mut data.update).seen = true;
        }
    }

    /// Forgets the plan and an ended run once no window shows the dialog.
    /// The run stays while the words about its restart still stand, and until
    /// the person has seen an end that wasn't good.
    pub(crate) fn forget(&mut self, data: &mut Data) {
        let read = Shown::peek(&data.update);
        let nothing = read.run.is_none() && read.plan == Plan::None;
        let kept = self.restart.deadline().is_some() || read.unseen_end().is_some();
        if !nothing && !Self::running(data) && !kept {
            let read = &mut *data.update;
            read.run = None;
            read.plan = Plan::None;
            read.plan_number = 0;
        }
    }

    /// Plays more of the run being played: the lines `from` to `through` of
    /// `stdout`, then the exit if there is one.
    #[cfg(test)]
    pub(crate) fn play(
        &mut self,
        stdout: &'static str,
        from: usize,
        through: usize,
        exit: Option<i32>,
    ) {
        let Some(feed) = self.script.as_mut().and_then(|script| script.feed.as_mut()) else {
            return;
        };
        for line in stdout.lines().take(through).skip(from) {
            let line = feed.decode(line.as_bytes());
            feed.line(line);
        }
        if let Some(exit) = exit {
            feed.stop(Stopped::Exit(Some(exit)));
        }
    }
}
