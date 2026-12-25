//! Who would get one job, asked by each window on its own
//! (`route.settings_simulate`): on the Simulation tab, and in the box that
//! tries a job on a task's own page. One window has one request out at a
//! time, and what it shows when the answer comes is what counts.

use std::sync::Arc;

use alfonso_core::panes::settings::routing_page::draft::LinkId;
use alfonso_core::panes::settings::routing_page::simulation;
use alfonso_core::panes::settings::routing_page::words::Names;
use alfonso_core::wire::routing_page::{Catalog, Number, Page, Simulation, SimulationQuery};

/// The job a window shows who would get.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Job {
    /// On the Simulation tab. `out_of_quota` are the plans to pretend are
    /// out of quota.
    Simulated {
        task: String,
        iq: Number,
        eq: Number,
        out_of_quota: Vec<String>,
    },
    /// In the box on the task's own page, which asks at the judgment the
    /// task's jobs normally need.
    Tried { task: String, iq: Number },
}

impl Job {
    /// The place of the page the job stands in: which of the two, and for
    /// which task.
    fn place(&self) -> (bool, &str) {
        match self {
            Self::Simulated { task, .. } => (true, task),
            Self::Tried { task, .. } => (false, task),
        }
    }

    /// The question it asks about the settings `page` shows. None where
    /// nothing is asked.
    fn question(&self, page: &Page, link: LinkId) -> Option<Question> {
        let names = Names::of(page);
        let query = match self {
            Self::Simulated {
                task,
                iq,
                eq,
                out_of_quota,
            } => simulation::asked(page, &names, task, (*iq, *eq), out_of_quota),
            Self::Tried { task, iq } => simulation::tried(page, &names, task, *iq),
        }?;
        Some(Question {
            job: self.clone(),
            query,
            catalog: page.catalog.clone(),
            link,
        })
    }
}

/// Everything an answer has to fit to count.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Question {
    job: Job,
    /// With the settings asked about: the base and the edits.
    pub(super) query: SimulationQuery,
    catalog: Catalog,
    link: LinkId,
}

/// What a window's question was worked out from, kept so that it is worked
/// out again only when one of them changes.
struct Origin {
    job: Job,
    page: Arc<Page>,
    link: LinkId,
}

/// One window's question and its last answer.
#[derive(Default)]
pub(super) struct Trial {
    origin: Option<Origin>,
    wanted: Option<Question>,
    /// The request out, by its number.
    out: Option<(u64, Question)>,
    /// The last answer that counted. It stays on the screen while newer
    /// values are asked about, and while nothing can be asked.
    answer: Option<(Question, Simulation)>,
    failure: Option<Question>,
}

/// What a window shows of its question.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tried<'a> {
    /// The last answer about this task in this place, with the job it is
    /// about.
    pub reply: Option<(&'a Job, &'a Simulation)>,
    /// Whether that answer is the one to the values shown now.
    pub current: bool,
    /// Whether routing couldn't answer for the values shown now. It is
    /// asked for them again only when the person presses Try again.
    pub failed: bool,
    /// Whether nothing can be asked now, so the inputs are off.
    pub off: bool,
}

impl Trial {
    /// Follows what the window and the page show now. Without a page there
    /// is nothing to ask about. Returns whether anything it shows changed.
    pub(super) fn settle(
        &mut self,
        job: Option<&Job>,
        page: Option<&Arc<Page>>,
        link: LinkId,
    ) -> bool {
        self.out.take_if(|(_, asked)| asked.link != link);
        let (Some(job), Some(page)) = (job, page) else {
            let shown = self.origin.is_some();
            let out = self.out.take();
            *self = Self {
                out,
                ..Self::default()
            };
            return shown;
        };
        if self.origin.as_ref().is_some_and(|from| {
            from.job == *job && Arc::ptr_eq(&from.page, page) && from.link == link
        }) {
            return false;
        }
        self.wanted = job.question(page, link);
        self.origin = Some(Origin {
            job: job.clone(),
            page: page.clone(),
            link,
        });
        self.answer
            .take_if(|(asked, _)| asked.job.place() != job.place());
        let wanted = self.wanted.as_ref();
        self.failure.take_if(|asked| wanted != Some(asked));
        true
    }

    /// The request to send now: the newest question, when it has neither an
    /// answer nor a failure and no request is out. Numbers are counted on
    /// from `serial`.
    pub(super) fn next(&mut self, serial: &mut u64) -> Option<(u64, SimulationQuery)> {
        let wanted = self.wanted.as_ref()?;
        if self.out.is_some() || self.is_current() || self.failure.is_some() {
            return None;
        }
        *serial += 1;
        self.out = Some((*serial, wanted.clone()));
        Some((*serial, wanted.query.clone()))
    }

    /// The question that request `number` asked, now that its answer came.
    pub(super) fn answered(&mut self, number: u64) -> Option<Question> {
        let (_, asked) = self.out.take_if(|(out, _)| *out == number)?;
        Some(asked)
    }

    /// Keeps `reply` when it answers what is asked now.
    pub(super) fn takes(&mut self, asked: Question, reply: Simulation) -> Option<&Simulation> {
        if self.wanted.as_ref() != Some(&asked) {
            return None;
        }
        let (_, reply) = self.answer.insert((asked, reply));
        Some(reply)
    }

    /// Routing couldn't answer `asked`.
    pub(super) fn failed(&mut self, asked: Question) {
        if self.wanted.as_ref() == Some(&asked) {
            self.failure = Some(asked);
        }
    }

    /// Asks once more after a failure. Returns whether there was one.
    pub(super) fn try_again(&mut self) -> bool {
        self.failure.take().is_some()
    }

    /// For a scene: `reply` as the answer about `job`.
    pub(super) fn sample(&mut self, job: &Job, page: &Arc<Page>, link: LinkId, reply: Simulation) {
        self.settle(Some(job), Some(page), link);
        self.answer = self.wanted.clone().map(|asked| (asked, reply));
    }

    fn is_current(&self) -> bool {
        self.answer.as_ref().map(|(asked, _)| asked) == self.wanted.as_ref()
    }

    pub(super) fn tried(&self, off: bool) -> Option<Tried<'_>> {
        self.wanted.as_ref()?;
        Some(Tried {
            reply: self
                .answer
                .as_ref()
                .map(|(asked, reply)| (&asked.job, reply)),
            current: self.is_current(),
            failed: self.failure.is_some(),
            off,
        })
    }
}
