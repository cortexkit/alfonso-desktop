//! Read an already-approved addition without running the installer again.

use std::sync::mpsc::{Receiver, TryRecvError};

use alfonso_core::account_login;
use alfonso_core::add_computer::Flow;
use alfonso_core::add_computer::lines::Zeroizing;

use crate::shown::Shown;
use crate::state::{App, WindowId};

#[cfg(not(test))]
use super::Live;

type Reply = Option<(Option<i32>, Zeroizing<Vec<u8>>)>;

#[derive(Default)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct Answer {
    status: Reply,
    review: Reply,
}

#[cfg(test)]
pub(crate) fn recorded(status: (i32, &[u8]), review: Option<(i32, &[u8])>) -> Answer {
    let response = |(exit, stdout): (i32, &[u8])| (Some(exit), Zeroizing::new(stdout.to_vec()));
    Answer {
        status: Some(response(status)),
        review: review.map(response),
    }
}

struct Read {
    reply: Receiver<Answer>,
    #[cfg(not(test))]
    task: tokio::task::JoinHandle<()>,
}

impl Read {
    fn take(&self) -> Option<Answer> {
        match self.reply.try_recv() {
            Ok(reply) => Some(reply),
            Err(TryRecvError::Disconnected) => Some(Answer::default()),
            Err(TryRecvError::Empty) => None,
        }
    }
}

#[cfg(not(test))]
impl Drop for Read {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Default)]
pub(crate) struct Driver {
    status: Option<Read>,
    asked: bool,
    available: Shown<bool>,
    review: Option<(WindowId, Read)>,
    startup_checked: bool,
    #[cfg(test)]
    pub(crate) status_script: Option<Receiver<Answer>>,
    #[cfg(test)]
    pub(crate) review_script: Option<Receiver<Answer>>,
}

pub(crate) fn available(s: &App) -> bool {
    *s.setup_run.enrollment.resume.available
}

pub(crate) fn cancel(s: &mut App) {
    let driver = &mut s.setup_run.enrollment.resume;
    driver.startup_checked = true;
    driver.review = None;
}

pub(crate) fn poll_status(s: &mut App, needed: bool) -> bool {
    let can_read = super::live_only(s.run(), || ()).is_some();
    let driver = &mut s.setup_run.enrollment.resume;
    if !needed {
        driver.asked = false;
        driver.status = None;
        return driver.set_available(false);
    }
    if !driver.asked && can_read {
        #[cfg(not(test))]
        let job = s.live.as_ref().map(|live| start(live, false));
        #[cfg(test)]
        let job = driver.status_script.take().map(|reply| Read { reply });
        driver.asked = job.is_some();
        driver.status = job;
    }
    let Some(reply) = driver.status.as_ref().and_then(Read::take) else {
        return false;
    };
    driver.status = None;
    driver.set_available(is_added(reply.status.as_ref()))
}

impl Driver {
    fn set_available(&mut self, available: bool) -> bool {
        if *Shown::peek(&self.available) == available {
            return false;
        }
        *self.available = available;
        true
    }
}

fn is_added(reply: Option<&(Option<i32>, Zeroizing<Vec<u8>>)>) -> bool {
    reply.is_some_and(|(exit, stdout)| account_login::added_not_used(*exit, stdout).is_some())
}

pub(crate) fn ask_for_review(s: &mut App, owner: WindowId) -> bool {
    if super::live_only(s.run(), || ()).is_none() {
        return false;
    }
    let driver = &mut s.setup_run.enrollment.resume;
    if driver
        .review
        .as_ref()
        .is_some_and(|(window, _)| s.windows.ids().contains(window))
    {
        return false;
    }
    #[cfg(not(test))]
    let job = s.live.as_ref().map(|live| start(live, true));
    #[cfg(test)]
    let job = driver.review_script.take().map(|reply| Read { reply });
    driver.review = job.map(|read| (owner, read));
    driver.review.is_some()
}

pub(crate) fn startup(s: &mut App, owner: WindowId) {
    if !s.setup_run.enrollment.resume.startup_checked && ask_for_review(s, owner) {
        s.setup_run.enrollment.resume.startup_checked = true;
    }
}

pub(crate) fn take_review(s: &mut App, owner: WindowId) -> Option<Flow> {
    let driver = &mut s.setup_run.enrollment.resume;
    let (_, read) = driver
        .review
        .as_ref()
        .filter(|(window, _)| *window == owner)?;
    let reply = read.take()?;
    driver.review = None;
    let result = reply
        .review
        .filter(|_| is_added(reply.status.as_ref()))
        .and_then(|(exit, stdout)| Flow::resumed(exit, &stdout));
    if result.is_none() {
        driver.set_available(false);
    }
    result
}

#[cfg(not(test))]
fn start(live: &Live, review: bool) -> Read {
    use std::time::Duration;

    use alfonso_core::add_computer::Program;
    use alfonso_core::setup::inputs::Ck;

    use crate::source::ck;

    let (send, reply) = std::sync::mpsc::channel();
    let wake = live.poll_waker();
    let task = live.runtime.spawn(async move {
        let read = async {
            let path = ck::find_the(Ck::Installed).ok()?;
            let (exit, stdout) = ck::answer_at(path.clone(), account_login::status_args(), true)
                .await
                .ok()?;
            let status = (exit, Zeroizing::new(stdout));
            let review = if review && is_added(Some(&status)) {
                // The installer's Add command also reopens an existing approval.
                // Navigation does not answer anything on the command's input.
                let args = Program::Add
                    .args()
                    .iter()
                    .map(|arg| (*arg).into())
                    .collect();
                ck::answer_at(path, args, true)
                    .await
                    .ok()
                    .map(|(exit, stdout)| (exit, Zeroizing::new(stdout)))
            } else {
                None
            };
            Some(Answer {
                status: Some(status),
                review,
            })
        };
        let answer = tokio::time::timeout(Duration::from_secs(30), read)
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
        if send.send(answer).is_ok() {
            wake();
        }
    });
    Read { reply, task }
}
