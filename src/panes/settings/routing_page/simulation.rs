//! The Simulation tab, which says who would get one job: the task, how much
//! reasoning (IQ) and judgment (EQ) the job needs and which plans to pretend
//! are out of quota ([`inputs`]), who gets it ([`answer`]), the map of every
//! difficulty ([`map`]) and how each allowed model was weighed ([`why`]).
//!
//! Each window has a job of its own. It is asked about with the page's
//! draft, and asking changes no setting. When routing is asked, and which of
//! its answers count, is in [`crate::source::routing_page::jobs`].

use alfonso_core::panes::settings::navigation::Tab;
use alfonso_core::panes::settings::routing_page::simulation::{self as rules, MapView, Subject};
use alfonso_core::panes::settings::routing_page::tasks::{DELEGATED, HEAD};
use alfonso_core::panes::settings::routing_page::words::{self, Names, every_task};
use alfonso_core::wire::routing_page::{Applies, Number, Page, Simulation};
use rune::{El, col, el, row};

use super::super::{Fit, views, views_mut};
use super::{CARD_GAP, CARD_PAD_X, card, heading, shown, sub};
use crate::source::routing_page::jobs::Job;
use crate::source::routing_page::presses;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{S2, S8, S12, S16};

mod answer;
mod inputs;
mod map;
#[cfg(all(test, tests_in = "settings"))]
mod tests;
mod why;

/// How hard the job is that the tab starts with.
const START_IQ: u32 = 70;
const START_EQ: u32 = 20;

/// The narrowest page column with the map beside the job, and the room
/// between the two. On a narrower one the map stands under it.
const BESIDE: f32 = 700.;
const COLUMN_GAP: f32 = 26.;

/// What one window keeps of this tab.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct View {
    /// The task the person picked. None until they pick one.
    task: Option<String>,
    iq: Number,
    eq: Number,
    /// The plans to pretend are out of quota.
    out_of_quota: Vec<String>,
    /// How hard the job was, by IQ and EQ, before the drag under way.
    dragged_from: Option<(Number, Number)>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            task: None,
            iq: START_IQ.into(),
            eq: START_EQ.into(),
            out_of_quota: Vec::new(),
            dragged_from: None,
        }
    }
}

impl View {
    /// The window leaves the tab. A drag under way ends as on Escape.
    pub(super) fn leave(&mut self) {
        self.undo_drag();
    }

    fn undo_drag(&mut self) {
        if let Some(from) = self.dragged_from.take() {
            (self.iq, self.eq) = from;
        }
    }

    /// The job the window asks about. None until the page was read.
    pub(super) fn job(&self, page: Option<&Page>) -> Option<Job> {
        Some(Job::Simulated {
            task: self.task(page?)?.to_owned(),
            iq: self.iq,
            eq: self.eq,
            out_of_quota: self.out_of_quota.clone(),
        })
    }

    /// The task the job is for: the picked one, or the delegated work, or
    /// the first there is where the page doesn't have those. The chats have
    /// no job to try, because the person picks their model.
    fn task<'a>(&self, page: &'a Page) -> Option<&'a str> {
        let mut tasks = every_task(page);
        tasks.retain(|task| task.id != HEAD);
        let has = |id: &str| tasks.iter().find(|task| task.id == id);
        let picked = self.task.as_deref().and_then(has);
        let task = picked.or_else(|| has(DELEGATED)).or(tasks.first())?;
        Some(&task.id)
    }
}

/// What window `window` knows about the job it shows.
struct Known<'a> {
    /// The last answer for this task, which stays while another job is
    /// asked about and while nothing can be asked.
    reply: Option<&'a Simulation>,
    /// Whether that answer is about exactly the job shown.
    current: bool,
    /// Whether routing couldn't answer for that job, and whether it can be
    /// asked again now.
    failed: bool,
    asks: bool,
}

fn known(s: &App, window: WindowId) -> Known<'_> {
    let inbox = &s.data.routing_page;
    let page = inbox.draft().page().map(|page| &**page);
    let shown = views(s, window).routing_page.simulation.job(page);
    let tried = inbox.tried(window);
    // The answer held can still be about another task until the next poll
    // passes on what the window shows now.
    let reply = tried.and_then(|tried| tried.reply).filter(|(job, _)| {
        let task = |job: &Job| match job {
            Job::Simulated { task, .. } => Some(task.clone()),
            Job::Tried { .. } => None,
        };
        shown.as_ref().and_then(task) == task(job)
    });
    Known {
        reply: reply.map(|(_, reply)| reply),
        current: tried.is_some_and(|tried| tried.current)
            && reply.is_some_and(|(job, _)| shown.as_ref() == Some(job)),
        failed: tried.is_some_and(|tried| tried.failed),
        asks: tried.map_or(inbox.draft().drawn_off().is_none(), |tried| !tried.off),
    }
}

/// Whether the job's controls take anything in window `window`: not while
/// routing can't be asked, nor while Settings' own draft of these settings
/// holds a change, as on every tab that stands beside Advanced.
fn is_on(s: &App, window: WindowId) -> bool {
    known(s, window).asks && !presses::advanced_in_use(&s.data)
}

/// The person changes the job of window `window`, if its controls are on.
fn change(s: &mut App, window: WindowId, act: impl FnOnce(&mut View)) {
    let here = s.windows.has(window) && shown(s, window) == Some(Tab::Simulation);
    if !here || !is_on(s, window) {
        return;
    }
    // The rest of a drag is the same press.
    let begins = views(s, window)
        .routing_page
        .simulation
        .dragged_from
        .is_none();
    if begins {
        presses::pressed(s, window);
    }
    put(s, window, act);
}

/// Writes what window `window` keeps of the tab, and has the new job asked
/// about.
fn put(s: &mut App, window: WindowId, act: impl FnOnce(&mut View)) {
    if !s.windows.has(window) {
        return;
    }
    let mut next = views(s, window).routing_page.simulation.clone();
    act(&mut next);
    if views(s, window).routing_page.simulation != next {
        views_mut(s, window).routing_page.simulation = next;
        s.wake_for_poll();
    }
}

/// The drag under way in window `window` ends where it is.
fn end_drag(s: &mut App, window: WindowId) {
    put(s, window, |view| view.dragged_from = None);
}

/// Escape or a lost pointer: the job is as it was before the drag.
fn undo_drag(s: &mut App, window: WindowId) {
    put(s, window, View::undo_drag);
}

pub(super) fn page(s: &InWindow, pane: u64, fit: Fit, names: &Names, page: &Page) -> El {
    let p = &s.palette;
    let window = s.id();
    let view = &views(s, window).routing_page.simulation;
    let task = view.task(page);
    let head = row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .flex_wrap()
        .child(heading(words::WHO_WOULD, p))
        .child(el().grow(1.))
        .children(task.map(|task| inputs::task_picker(s, pane, names, task)));
    let who = card(p)
        .child(head)
        .child(sub(words::WHO_WOULD_ABOUT, p).mt(S2));
    let subject = task.and_then(|task| Some((task, rules::subject(names, task)?)));
    let Some((task, subject)) = subject else {
        return who;
    };
    match subject {
        Subject::Reviewers(groups) => who.child(answer::reviewers(s, &groups).mt(S16)),
        Subject::Job { ordered } => {
            let known = known(s, window);
            let why = known
                .reply
                .and_then(|reply| why::table(s, pane, fit, names, task, reply));
            col()
                .w_full()
                .min_w(0.)
                .child(
                    who.child(job(s, pane, fit, names, view, ordered, &known).mt(S16))
                        .children(
                            inputs::pretend(s, pane, names, page, view).map(|out| out.mt(S16)),
                        ),
                )
                .children(why.map(|why| why.mt(CARD_GAP)))
        }
    }
}

/// The job and who gets it, and the map beside or under them.
fn job(
    s: &InWindow,
    pane: u64,
    fit: Fit,
    names: &Names,
    view: &View,
    ordered: bool,
    known: &Known,
) -> El {
    let p = &s.palette;
    let reply = known.reply;
    // Until routing says which scales count, they stand for a task without
    // an order. With one they mostly don't.
    let applies = reply.map_or(
        Applies {
            iq: !ordered,
            eq: !ordered,
        },
        |reply| reply.applies,
    );
    let decides = reply.and_then(|reply| rules::order_decides(ordered, reply.applies));
    let left = col()
        .min_w(0.)
        .children(decides.map(|said| sub(said, p).mb(S12)))
        .children(inputs::difficulty(s, pane, view, applies))
        .child(answer::result(s, pane, names, reply))
        .children(
            known
                .failed
                .then(|| answer::failure(p, pane, known.asks).mt(S8)),
        );
    let beside = fit.width >= BESIDE;
    let room = (fit.width - 2. - 2. * CARD_PAD_X).max(0.);
    let width = if beside {
        (room - COLUMN_GAP) / 2.
    } else {
        room
    };
    let map = match reply {
        Some(reply) => MapView::of(reply).map(|map| {
            map::map(
                s,
                pane,
                width,
                names,
                view,
                map,
                known.current.then_some(reply),
            )
        }),
        // Its room is kept, so that nothing moves when it comes.
        None => (applies.iq || applies.eq).then(|| map::empty(p, width)),
    };
    let Some(map) = map else {
        return left.w_full();
    };
    if beside {
        row()
            .w_full()
            .min_w(0.)
            .items_start()
            .gap(COLUMN_GAP)
            .child(left.w(0.).grow(1.))
            .child(map.w(0.).grow(1.))
    } else {
        col()
            .w_full()
            .min_w(0.)
            .gap(S16)
            .child(left.w_full())
            .child(map.w_full())
    }
}
