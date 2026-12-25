//! One page of a conversation. The dialog owns the reply and its task so
//! closing it drops the pages and cancels the outstanding read together.

use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use alfonso_core::panes::conversation::{Opening, Read};
use alfonso_core::wire::{conn::Conn, peers};
use tokio::task::JoinHandle;

use super::Live;

pub(crate) type Answer = Result<peers::Page, peers::Failure>;

pub(crate) struct Pending {
    answers: Receiver<Answer>,
    task: Option<JoinHandle<()>>,
}

impl Pending {
    fn channel() -> (Self, Sender<Answer>) {
        let (send, answers) = mpsc::channel();
        (
            Self {
                answers,
                task: None,
            },
            send,
        )
    }

    pub(crate) fn unavailable() -> peers::Failure {
        peers::Failure::Transport(
            concat!(
                alfonso_core::module_name!(PREFRONTAL),
                " can’t be reached right now."
            )
            .into(),
        )
    }

    pub(crate) fn answer(&self) -> Option<Answer> {
        match self.answers.try_recv() {
            Ok(answer) => Some(answer),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(Self::unavailable())),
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
    pub(crate) fn conversation_page(&self, opening: &Opening, read: Read) -> Option<Pending> {
        let conn = Conn::Here(self.consumer.get()?.clone());
        let (mut pending, send) = Pending::channel();
        let (other, own) = (opening.other.clone(), opening.own.clone());
        let wake = self.poll_waker();
        pending.task = Some(self.runtime.spawn(async move {
            let answer = peers::fetch(&conn, &read.request(&other, &own)).await;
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
    pub calls: Vec<(String, String, Read)>,
    pub replies: std::collections::VecDeque<Sender<Answer>>,
}

#[cfg(test)]
impl TestReads {
    pub fn start(&mut self, opening: &Opening, read: Read) -> Pending {
        let (pending, send) = Pending::channel();
        self.calls
            .push((opening.other.clone(), opening.own.clone(), read));
        self.replies.push_back(send);
        pending
    }
}
