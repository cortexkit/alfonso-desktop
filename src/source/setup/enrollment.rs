//! Runs the account-side programs beside Setup, with one stdin pipe at a
//! time. An EOF ends a displayed code and a following program waits for the
//! child itself, not just for its last line.

use alfonso_core::add_computer::{Flow, Next, Page, Program};
use alfonso_core::doctor::Completion;
use alfonso_core::setup::AddComputerWay;
use rune::Tx;

use super::{Data, Live, live_only};
use crate::instance::Run;
use crate::shown::Shown;
use crate::state::{App, WindowId};

#[cfg(not(test))]
mod child;
pub(crate) mod hub;
pub(crate) mod resume;

#[derive(Debug)]
pub(crate) struct Session {
    pub(crate) owner: WindowId,
    pub(crate) flow: Flow,
    /// Keep a sample's flow available for drawing without starting anything.
    #[cfg(any(test, feature = "tooling"))]
    pub(crate) sample: bool,
    /// Closing a review does not un-add a computer or bring back the old note.
    pub(crate) hide_join_note: bool,
    pub(crate) hub_pick: Option<usize>,
    pub(crate) hub_review: Option<hub::Review>,
    pub(crate) announced: Option<String>,
    pub(crate) restart_number: u64,
    pub(crate) presented: bool,
    pub(crate) finish_installing: bool,
    pub(crate) is_mac: bool,
}

impl Session {
    pub(super) fn resumed(owner: WindowId, flow: Flow) -> Self {
        Self {
            flow,
            ..Self::new(owner)
        }
    }
    fn new(owner: WindowId) -> Self {
        Self {
            owner,
            flow: Flow::new(),
            #[cfg(any(test, feature = "tooling"))]
            sample: false,
            hide_join_note: false,
            hub_pick: None,
            hub_review: None,
            announced: None,
            restart_number: 0,
            presented: false,
            finish_installing: false,
            is_mac: cfg!(target_os = "macos"),
        }
    }

    fn is_sample(&self) -> bool {
        #[cfg(any(test, feature = "tooling"))]
        {
            self.sample
        }
        #[cfg(not(any(test, feature = "tooling")))]
        {
            false
        }
    }

    pub(super) fn review_pending(&self) -> bool {
        !self.is_sample() && matches!(self.flow.page(), Page::Review)
    }
}

/// Let `ck account login --pair` start only after the Add this computer page
/// mounts, so its system password prompt has the right page behind it.
pub(crate) fn presented(s: &mut App, owner: WindowId) {
    let Some(session) = Shown::quiet(&mut s.data.setup)
        .as_mut()
        .and_then(|read| read.enrollment.as_mut())
        .filter(|session| session.owner == owner && !session.presented)
    else {
        return;
    };
    session.presented = true;
    s.wake_for_poll();
}

pub(crate) fn resume_review(s: &mut App, owner: WindowId) {
    Shown::apply(&mut s.data.setup, |read| {
        let Some(session) = read.as_mut().and_then(|read| read.enrollment.as_mut()) else {
            return false;
        };
        if !session.review_pending() || session.owner == owner {
            return false;
        }
        session.owner = owner;
        session.announced = None;
        true
    });
}

pub(crate) fn reopen(s: &mut App, owner: WindowId) {
    Shown::apply(&mut s.data.setup, |read| {
        let Some(session) = read
            .as_mut()
            .filter(|read| read.state.add_computer == Some(AddComputerWay::Code))
            .and_then(|read| read.enrollment.as_mut())
        else {
            return false;
        };
        if session.owner != owner
            || session.is_sample()
            || session.hide_join_note
            || !session.flow.reopen()
        {
            return false;
        }
        session.announced = None;
        session.restart_number += 1;
        true
    });
    s.wake_for_poll();
}

#[derive(Default)]
pub(crate) struct Driver {
    pub(crate) hub: hub::Driver,
    pub(crate) resume: resume::Driver,
    #[cfg(not(test))]
    job: Option<(u64, child::Job)>,
    #[cfg(test)]
    pub(crate) started: Vec<Program>,
    #[cfg(test)]
    pub(crate) closed: usize,
}

impl Driver {
    fn close_input(&mut self) {
        #[cfg(not(test))]
        if let Some((_, job)) = &mut self.job {
            job.close_input();
        }
        #[cfg(test)]
        {
            self.closed += 1;
        }
    }

    fn take(&mut self, data: &mut Data, now_ms: u64) -> bool {
        #[cfg(test)]
        {
            let _ = (data, now_ms);
            false
        }
        #[cfg(not(test))]
        {
            let Some((number, job)) = &mut self.job else {
                return false;
            };
            let mut changed = false;
            let active = Shown::peek(&data.setup)
                .as_ref()
                .is_some_and(|read| read.run == *number && read.enrollment.is_some());
            if !active {
                job.close_input();
            }
            while let Some(message) = job.take() {
                if active {
                    let mut visible = false;
                    Shown::apply(&mut data.setup, |read| {
                        let Some(session) = read.as_mut().and_then(|read| read.enrollment.as_mut())
                        else {
                            return false;
                        };
                        visible = match &message {
                            child::Said::Line(bytes) => session.flow.line(bytes, now_ms),
                            child::Said::Ended(exit) => session.flow.ended(*exit),
                        };
                        visible
                    });
                    changed |= visible;
                }
                if matches!(message, child::Said::Ended(_)) {
                    self.job = None;
                    break;
                }
            }
            changed
        }
    }

    fn begin(&mut self, data: &mut Data, live: Option<&Live>, owner: WindowId, run: Run) -> bool {
        #[cfg(not(test))]
        let can_run = live.is_some() && self.job.is_none();
        #[cfg(test)]
        let can_run = true;
        let _ = live;
        if !can_run || live_only(run, || ()).is_none() {
            return false;
        }
        let mut began = false;
        Shown::apply(&mut data.setup, |read| {
            if let Some(read) = read
                && read.state.add_computer == Some(AddComputerWay::Code)
                && read.enrollment.is_none()
            {
                read.enrollment = Some(Session::new(owner));
                began = true;
            }
            began
        });
        began
    }

    fn advance(&mut self, data: &mut Data, live: Option<&Live>, run: Run) -> bool {
        let Some(read) = Shown::peek(&data.setup) else {
            return false;
        };
        let Some(session) = &read.enrollment else {
            return false;
        };
        if !session.presented || session.is_sample() || live_only(run, || ()).is_none() {
            return false;
        }
        let number = read.run;
        let ready_to_join = !read.running()
            && (session.flow.resumed_only()
                || matches!(read.state.run.completion, Completion::Ended { .. }));
        #[cfg(not(test))]
        if self
            .job
            .as_ref()
            .is_some_and(|(active, _)| *active != number)
        {
            return false;
        }
        let mut next = None;
        Shown::apply(&mut data.setup, |read| {
            let Some(session) = read.as_mut().and_then(|read| read.enrollment.as_mut()) else {
                return false;
            };
            next = session.flow.take_next(ready_to_join);
            matches!(next, Some(Next::Start(Program::Join)))
        });
        match next {
            Some(Next::CloseInput) => self.close_input(),
            Some(Next::Start(program)) => {
                #[cfg(not(test))]
                if let Some(live) = live {
                    self.job = Some((number, child::Job::start(live, program)));
                }
                #[cfg(test)]
                {
                    let _ = (number, live);
                    self.started.push(program);
                }
            }
            None => {}
        }
        matches!(next, Some(Next::Start(Program::Join)))
    }
}

pub(crate) fn close(s: &mut App, owner: WindowId) {
    let mut closed = false;
    let mut hub = false;
    Shown::apply(&mut s.data.setup, |read| {
        let Some(session) = read.as_mut().and_then(|read| read.enrollment.as_mut()) else {
            return false;
        };
        if session.owner != owner || matches!(session.flow.page(), Page::Closed) {
            return false;
        }
        session.hide_join_note |= session.flow.is_added();
        hub = session.hub_review.take().is_some();
        session.flow.close();
        closed = session.flow.take_next(false) == Some(Next::CloseInput) && !session.is_sample();
        true
    });
    if closed {
        s.setup_run.enrollment.close_input();
    }
    if hub {
        s.setup_run.enrollment.hub.close();
    }
}

pub(crate) fn close_setup(s: &mut App, owner: WindowId) {
    // The approval has already happened, but accepting the connection still
    // needs a press. Closing the window does not stand in for that press.
    if Shown::peek(&s.data.setup)
        .as_ref()
        .and_then(|read| read.enrollment.as_ref())
        .is_some_and(Session::review_pending)
    {
        return;
    }
    close(s, owner);
}

pub(crate) fn quitting(s: &mut App) {
    if let Some(owner) = Shown::peek(&s.data.setup)
        .as_ref()
        .and_then(|read| read.enrollment.as_ref())
        .map(|session| session.owner)
    {
        close(s, owner);
    }
}

pub(crate) fn poll(s: &mut App, owner: WindowId, shown: bool, offer: bool, tx: &mut Tx) -> bool {
    let run = s.run();
    let live = s.live.as_ref();
    let now = s.app_clock_ms().max(0) as u64;
    let driver = &mut s.setup_run.enrollment;
    let mut changed = driver.hub.take(&mut s.data);
    changed |= driver.take(&mut s.data, now);
    if offer {
        changed |= driver.begin(&mut s.data, live, owner, run);
    }
    changed |= driver.advance(&mut s.data, live, run);
    Shown::apply(&mut s.data.setup, |read| {
        let Some(read) = read else { return false };
        let Some(session) = read.enrollment.as_mut() else {
            return false;
        };
        if session.owner != owner || session.is_sample() {
            return false;
        }
        // After showing a deferred question, keep the installer in front
        // while it works through that answer. Don't switch back on each line.
        let finish_installing = matches!(session.flow.page(), Page::Accepting | Page::Accepted)
            && (session.finish_installing
                || read.state.open().is_some()
                || read.state.prompt.is_some());
        let changed_page = std::mem::replace(&mut session.finish_installing, finish_installing)
            != finish_installing;
        let expired = session.flow.expire(now);
        if let Some(deadline) = session.flow.deadline_ms() {
            // Wake only at the deadline, rather than counting down or
            // leaving an expired token in a window that hasn't redrawn.
            tx.wake_at(tx.clock() + deadline.saturating_sub(now) as f64 / 1000.);
        }
        changed |= changed_page || expired;
        changed_page || expired
    });
    if shown && live_only(run, || ()).is_some() {
        changed |= browser(s, owner, tx);
    }
    changed
}

fn browser(s: &mut App, owner: WindowId, tx: &mut Tx) -> bool {
    let Some(read) = Shown::quiet(&mut s.data.setup) else {
        return false;
    };
    let Some(session) = &mut read.enrollment else {
        return false;
    };
    if session.owner != owner || session.is_sample() {
        return false;
    }
    let number = read.run;
    #[cfg(not(test))]
    let result = session.flow.browser_link().map(|page| {
        tx.open_url_then(page, move |s: &mut App, result, _| {
            if result.is_err() {
                browser_failed(s, number);
            }
        })
    });
    #[cfg(test)]
    let result: Option<Result<(), ()>> = {
        let _ = tx;
        session.flow.browser_link().map(|_| Ok(()))
    };
    result.is_some_and(|result| result.is_err() && browser_failed(s, number))
}

fn browser_failed(s: &mut App, number: u64) -> bool {
    let mut changed = false;
    Shown::apply(&mut s.data.setup, |read| {
        changed = read
            .as_mut()
            .filter(|read| read.run == number)
            .and_then(|read| read.enrollment.as_mut())
            .is_some_and(|session| session.flow.browser_failed());
        changed
    });
    changed
}
