//! Runs the same hub review as Computers, but only for a choice from this
//! Setup run. It has no inventory yet, keeps no note on disk, and never
//! follows other computers on its own.

use alfonso_core::doctor::Completion;
use alfonso_core::panes::computers::main_computer::{Action, Held, Next};
#[cfg(not(test))]
use alfonso_core::setup::join::Event;

use super::super::{Data, Live, Read, live_only};
#[cfg(not(test))]
use super::super::{Said, Stopped};
use crate::instance::Run;
use crate::shown::Shown;
use crate::state::WindowId;

#[derive(Debug)]
pub(crate) struct Review {
    pub(crate) target: String,
    pub(crate) held: Held,
    program: u64,
}

#[derive(Default)]
pub(crate) struct Driver {
    #[cfg(not(test))]
    job: Option<super::super::process::Job>,
    changes: Option<std::sync::mpsc::Receiver<crate::source::Change>>,
    #[cfg(test)]
    pub(crate) started: Vec<Vec<String>>,
    #[cfg(test)]
    pub(crate) written: usize,
}

pub(crate) fn runs(
    run: Run,
    live: Option<&Live>,
    read: &Read,
    owner: WindowId,
    target: &str,
) -> bool {
    let Some(session) = &read.enrollment else {
        return false;
    };
    let live_here = live.is_some() || cfg!(test);
    live_here
        && live_only(run, || ()).is_some()
        && !session.is_sample()
        && owner == session.owner
        && matches!(read.state.run.completion, Completion::Ended { .. })
        && session.flow.ready_for_hub_review()
        && session
            .flow
            .hub_choices()
            .iter()
            .any(|choice| choice.to == target)
}

impl Driver {
    /// Called only with the gate's permission for this choice and action.
    /// A later press can only answer the review already being handled.
    #[expect(
        clippy::too_many_arguments,
        reason = "the authorization names the window, target and action"
    )]
    pub(crate) fn press(
        &mut self,
        data: &mut Data,
        live: Option<&Live>,
        run: Run,
        owner: WindowId,
        target: &str,
        action: Action,
        now: f64,
    ) -> bool {
        let Some(read) = Shown::peek(&data.setup).as_ref() else {
            return false;
        };
        if !runs(run, live, read, owner, target) {
            return false;
        }
        let setup = read.run;
        let mut next = Vec::new();
        Shown::apply(&mut data.setup, |read| {
            let Some(session) = read.as_mut().and_then(|read| read.enrollment.as_mut()) else {
                return false;
            };
            let name = session
                .flow
                .hub_choices()
                .iter()
                .find(|choice| choice.to == target)
                .map(|choice| choice.name.as_str());
            let review = match &mut session.hub_review {
                Some(review) if review.target == target => review,
                Some(_) => return false,
                None if action == Action::Join => session.hub_review.insert(Review {
                    target: target.to_owned(),
                    held: Held::default(),
                    program: 0,
                }),
                None => return false,
            };
            next = review.held.press(target, action, name, now);
            if let Some(Next::Start { number, .. }) = next.first() {
                review.program = *number;
            }
            !next.is_empty()
        });
        let did = !next.is_empty();
        for next in next {
            match next {
                Next::Start { args, .. } => self.start(live, setup, args),
                Next::Answer { .. } | Next::Stop => {
                    #[cfg(not(test))]
                    if let Some(job) = &self.job
                        && let Some(Ok(line)) = next
                            .input()
                            .map(|input| alfonso_core::setup::inputs::stdin_line(&input))
                    {
                        job.send(line);
                    }
                    #[cfg(test)]
                    {
                        self.written += 1;
                    }
                }
                Next::Close => self.close(),
            }
        }
        did
    }

    fn start(&mut self, live: Option<&Live>, setup: u64, args: Vec<String>) {
        #[cfg(not(test))]
        if let Some(live) = live {
            use super::super::Feed;
            use super::super::process::{self, Child};
            use alfonso_core::setup::inputs::Ck;
            let (send, receive) = std::sync::mpsc::channel();
            let out = crate::source::Out {
                send,
                waker: live.poll_waker(),
            };
            self.job = Some(process::start(
                live,
                Feed::new("hub review", out, setup, false, heard),
                Ck::Installed,
                args,
                Child::JoinsComputer,
            ));
            self.changes = Some(receive);
        }
        #[cfg(test)]
        {
            let _ = (live, setup);
            self.started.push(args);
        }
    }

    pub(super) fn take(&mut self, data: &mut Data) -> bool {
        let before = crate::shown::write_stamp();
        while let Some(change) = self.changes.as_ref().and_then(|rx| rx.try_recv().ok()) {
            (change.apply)(data, 0);
        }
        crate::shown::write_stamp() != before
    }

    pub(super) fn close(&mut self) {
        // Dropping the input does not interrupt work the person has already
        // confirmed to the hub. It dismisses any question still unanswered.
        #[cfg(not(test))]
        {
            self.job = None;
        }
        self.changes = None;
    }
}

#[cfg(not(test))]
fn heard(data: &mut Data, setup: u64, said: Said<Event>) {
    Shown::apply(&mut data.setup, |read| {
        let Some(review) = read
            .as_mut()
            .filter(|read| read.run == setup)
            .and_then(|read| read.enrollment.as_mut())
            .and_then(|session| session.hub_review.as_mut())
        else {
            return false;
        };
        match said {
            Said::Line(line) => review.held.heard(review.program, line),
            Said::Stopped(Stopped::Exit(code)) => review.held.process_ended(review.program, code),
            Said::Stopped(stopped) => stopped.failure().is_some_and(|failure| {
                review.held.cant_start(
                    review.program,
                    alfonso_core::panes::update::cant_start(failure),
                )
            }),
        }
    });
}
