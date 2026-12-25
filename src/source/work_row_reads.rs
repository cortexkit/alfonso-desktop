//! One cancellable read of a delegated work row, owned by the window that asked.

use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use alfonso_core::wire::work_row::{self, Outcome, Request};
use tokio::task::JoinHandle;

use super::Live;

pub(crate) struct Pending {
    replies: Receiver<Outcome>,
    task: Option<JoinHandle<()>>,
}

pub(crate) fn unavailable() -> Outcome {
    Outcome::Failed(
        concat!(
            alfonso_core::module_name!(PREFRONTAL),
            " can’t be reached right now."
        )
        .into(),
    )
}

impl Pending {
    fn channel() -> (Self, Sender<Outcome>) {
        let (send, replies) = mpsc::channel();
        (
            Self {
                replies,
                task: None,
            },
            send,
        )
    }

    pub(crate) fn answer(&self) -> Option<Outcome> {
        match self.replies.try_recv() {
            Ok(answer) => Some(answer),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(unavailable()),
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

impl Live {
    pub(crate) fn work_row(&self, id: &str) -> Option<Pending> {
        // An id alone names no Alfonso, so there is no other computer to
        // ask: the row is looked up on this one.
        let conn = self.here_conn()?;
        let (mut pending, send) = Pending::channel();
        let id = id.to_owned();
        let wake = self.poll_waker();
        pending.task = Some(self.runtime.spawn(async move {
            let answer = work_row::read(&conn, &Request { id: &id }).await;
            if send.send(answer).is_ok() {
                wake();
            }
        }));
        Some(pending)
    }
}

#[cfg(test)]
#[derive(Default)]
pub(crate) struct TestReads {
    pub calls: Vec<(String, serde_json::Value)>,
    pub replies: std::collections::VecDeque<Sender<Outcome>>,
}

#[cfg(test)]
impl TestReads {
    pub fn start(&mut self, agent: &str, id: &str) -> Pending {
        let (pending, send) = Pending::channel();
        let (_, _, body) =
            alfonso_core::wire::request(alfonso_core::wire::Op::CoreWorkRow, &Request { id });
        self.calls
            .push((agent.to_owned(), serde_json::from_slice(&body).unwrap()));
        self.replies.push_back(send);
        pending
    }
}
