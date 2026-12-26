//! The new Fonsos whose hire failed at a step, while the window that made
//! one still shows its steps.
//!
//! Prefrontal goes on with such a hire by itself, and its fleet watch says
//! how that ends (`alfonso_core::panes::hire::follow`). This computer's watch
//! is always open. A paired computer's is the one its waiting plans are read
//! from (`paired_plans`), kept open for a hire that went there. A follow
//! starts in the same step that takes the failed answer from the connection,
//! so everything told to it later is newer than the answer.

use alfonso_core::panes::hire::follow::Follow;
use alfonso_core::wire::residence::Changes;
use alfonso_core::wire::start_status::StartNews;

use super::Data;
use super::agent_dialogs::hire::{Answer, Reply};
use crate::shown::ShownBy;

/// The follows by the opening of the dialog that hired.
#[derive(Default)]
pub(crate) struct Follows(Vec<(String, Follow)>);

impl Follows {
    pub(crate) fn of(&self, opening: &str) -> Option<&Follow> {
        self.0
            .iter()
            .find(|(held, _)| held == opening)
            .map(|(_, follow)| follow)
    }

    /// Ends every follow whose dialog no longer needs it.
    pub(crate) fn retain(&mut self, wanted: impl Fn(&str) -> bool) {
        self.0.retain(|(opening, _)| wanted(opening));
    }

    pub(crate) fn openings(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|(opening, _)| opening.as_str())
    }

    /// The paired computers whose fleet a follow needs.
    pub(super) fn computers(&self) -> impl Iterator<Item = &str> {
        self.0.iter().filter_map(|(_, follow)| follow.computer())
    }

    /// Tells the follows of `computer` what its watch said. `said` gives the
    /// news of a Fonso, or none where the watch said nothing of it.
    pub(super) fn tell(
        &mut self,
        computer: Option<&str>,
        said: impl Fn(&str) -> Option<Option<StartNews>>,
    ) {
        for (_, follow) in &mut self.0 {
            if follow.computer() == computer
                && let Some(news) = said(follow.agent())
            {
                follow.told(news);
            }
        }
    }
}

impl Data {
    /// Takes note of an answer to a hire that went to `computer`: a failed
    /// one starts a follow, and any other ends the one of an earlier answer.
    pub(super) fn follow_hire(&mut self, reply: &Reply, computer: Option<&str>) {
        let Answer::Hired(_, answer) = &reply.answer else {
            return;
        };
        let follow = Follow::after(answer, computer, |agent| match computer {
            Some(computer) => self.paired_start(computer, agent),
            None => ShownBy::peek(&self.residences).start_news(agent),
        });
        self.hire_follows
            .0
            .retain(|(held, _)| *held != reply.opening);
        self.hire_follows
            .0
            .extend(follow.map(|follow| (reply.opening.clone(), follow)));
    }

    /// Tells the hires made here what this computer's watch just said.
    pub(super) fn tell_hires_here(&mut self, changes: &Changes) {
        let rows = ShownBy::peek(&self.residences);
        self.hire_follows.tell(None, |agent| {
            changes.says_start(agent).then(|| rows.start_news(agent))
        });
    }
}
