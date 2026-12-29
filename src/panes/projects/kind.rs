//! The review under a project's Kind row before its kind changes. Picking
//! another kind in the Kind menu opens it and reads, without writing, what
//! the new kind means for the project's memory pack. Only the review's own
//! "Change kind" sends the change: once, through the input gate, for the
//! review it was drawn for, while the project, its kind and pack, the page
//! showing it and the connection are all still the ones that review read.

use alfonso_core::{
    panes::projects::kind_review::{self as words, Expected, Outcome},
    wire::{
        outbox,
        projects::{KindPreviewReply, PackRead, Pending, Write},
    },
};
use rune::{El, Tx};

use super::draw::{QuestionCard, Tone, button, question_card};
use super::*;
use crate::{
    shown::Shown,
    source::projects::{self as source, KindAsked, Link, Read},
};

/// The Kind row's "Change…", where the keyboard goes back when the review
/// closes.
pub(super) const ROW_BUTTON: &str = "projects-button-domain";

pub(super) struct Review {
    window: WindowId,
    pane: u64,
    number: u64,
    /// The visit of the place the review opened in.
    visit: u64,
    /// The reading of the projects' facts the review opened over: a new
    /// list read reads them all again.
    epoch: u64,
    link: Link,
    project: String,
    /// The project's kind when the review opened, and the kind picked;
    /// `None` for no kind.
    old: Option<String>,
    new: Option<String>,
    /// The project's pack as read when the review opened, if it had been.
    pack: Option<PackRead>,
    asked: bool,
    /// What the preview's answer means; `None` while it is out.
    outcome: Option<Outcome>,
    /// A review a scene draws for a picture. Nothing it shows was read, so
    /// it isn't held to the connection or the facts, and it never sends.
    picture: bool,
}

#[cfg(test)]
impl Review {
    /// For a test: the number its "Change kind" is drawn for.
    pub(super) fn number(&self) -> u64 {
        self.number
    }
}

/// The review open under project `project`'s Kind row in pane `pane` of the
/// window `window`, if that is where it was opened.
pub(super) fn shown_in<'a>(
    s: &'a App,
    window: WindowId,
    pane: u64,
    project: &str,
) -> Option<&'a Review> {
    s.panes.projects.kind_review.as_ref().filter(|review| {
        review.window == window && review.pane == pane && review.project == project
    })
}

/// The key of the review's card.
const REVIEW: &str = "projects-kind-review";

/// Opens the review of giving `project` the kind `kind` in the window the
/// menu `tx` runs in. A kind the project already has opens nothing, and so
/// does a pick while a change is out or a review is open elsewhere.
pub(super) fn open(s: &mut App, project: &str, kind: Option<&str>, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some((pane, shown)) = actions::detail_project(s, window) else {
        return;
    };
    let Some(old) = s.data.projects.facts.domains.get(project).cloned() else {
        return;
    };
    if shown != project
        || old.as_deref() == kind
        || s.panes.projects.sending.is_some()
        || s.panes.projects.kind_review.is_some()
    {
        return;
    }
    let Some(link) = Link::current(s) else {
        return;
    };
    let pack = s.data.projects.facts.packs.get(project).cloned();
    let epoch = s.data.projects.facts_epoch;
    let state = &mut *s.panes.projects;
    state.serial += 1;
    state.kind_review = Some(Review {
        window,
        pane,
        number: state.serial,
        visit: state.visit,
        epoch,
        link,
        project: project.into(),
        old,
        new: kind.map(str::to_owned),
        pack,
        asked: false,
        outcome: None,
        picture: false,
    });
    // The row's button gives way to the review, so the keyboard goes on
    // from the review's first button.
    crate::ui::focus_when_shown(tx, Action::KindCancel.id());
    crate::ui::sight::show(tx, super::DETAIL, REVIEW);
    s.wake_for_poll();
}

/// Whether `review` still stands for what the app shows and holds: its
/// window shows its project's page in its pane, in the same visit, over
/// the same connection, with the project's kind and pack as they were read
/// when it opened.
fn current(s: &App, review: &Review) -> bool {
    let held = &s.data.projects;
    !review.picture
        && s.windows.has(review.window)
        && actions::detail_project(s, review.window)
            .is_some_and(|(pane, project)| pane == review.pane && project == review.project)
        && review.visit == s.panes.projects.visit
        && review.epoch == held.facts_epoch
        && Link::current(s).as_ref() == Some(&review.link)
        && held.facts.domains.get(&review.project) == Some(&review.old)
        && held.facts.packs.get(&review.project) == review.pack.as_ref()
}

/// Closes a review that no longer stands for what the app shows and holds:
/// a changed project, kind, pack, page or connection needs a review of its
/// own. True when it closed.
pub(super) fn settle(s: &mut App) -> bool {
    let stale = s
        .panes
        .projects
        .kind_review
        .as_ref()
        .is_some_and(|review| !review.picture && !current(s, review));
    if stale {
        s.panes.projects.kind_review = None;
    }
    stale
}

/// Sends the review's one read, over the connection it opened on.
pub(super) fn ask(s: &mut App) {
    let Some(review) = s
        .panes
        .projects
        .kind_review
        .as_ref()
        .filter(|review| !review.asked && current(s, review))
    else {
        return;
    };
    let asked = KindAsked {
        number: review.number,
        project: review.project.clone(),
        kind: review.new.clone(),
        link: review.link.clone(),
    };
    // No draw reads whether the read is out.
    Shown::quiet(&mut s.panes.projects)
        .kind_review
        .as_mut()
        .expect("checked the review")
        .asked = true;
    source::read(s, Read::KindPreview(asked));
}

/// Takes the preview's answer for the review it was read for, if that
/// review is still open, unanswered and current, and the connection is the
/// one it went out over.
pub(super) fn arrived(s: &mut App, asked: KindAsked, reply: KindPreviewReply) {
    let Some(review) = s.panes.projects.kind_review.as_ref() else {
        return;
    };
    if review.number != asked.number
        || review.project != asked.project
        || review.new != asked.kind
        || review.link != asked.link
        || !review.asked
        || review.outcome.is_some()
        || !current(s, review)
    {
        return;
    }
    let outcome = words::outcome(
        &Expected {
            project: &review.project,
            kind: review.new.as_deref(),
            pack: review.pack.as_ref(),
        },
        &reply,
    );
    s.panes
        .projects
        .kind_review
        .as_mut()
        .expect("checked the review")
        .outcome = Some(outcome);
}

/// Closes the review open in `pane` of the window `tx` runs in. True when
/// one was open there.
pub(super) fn cancel(s: &mut App, pane: u64, tx: &Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    if !s
        .panes
        .projects
        .kind_review
        .as_ref()
        .is_some_and(|review| review.window == window && review.pane == pane)
    {
        return false;
    }
    s.panes.projects.kind_review = None;
    true
}

/// "Change kind" pressed in `pane` of the window `tx` runs in, as drawn for
/// the review `number`: sends that review's one change, through the gate,
/// if the review is still the one shown there, uncovered and current, and
/// its answer offers the change. The review closes once the change is out,
/// so no later press, held key or other window can send it again.
pub(super) fn confirm(s: &mut App, pane: u64, number: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(review) =
        s.panes.projects.kind_review.as_ref().filter(|review| {
            review.window == window && review.pane == pane && review.number == number
        })
    else {
        return;
    };
    if !super::paired::shown_uncovered(s, window, pane)
        || !current(s, review)
        || !review.outcome.as_ref().is_some_and(Outcome::offers_change)
    {
        return;
    }
    let project = review.project.clone();
    let write = Write::domain(&project, review.new.as_deref(), &outbox::new_id());
    if actions::send(s, Target::Domain(project), Pending::one(write), tx) {
        s.panes.projects.kind_review = None;
        crate::ui::focus_when_shown(tx, ROW_BUTTON);
    }
}

/// The review's controls in the order they are drawn: Cancel, then "Change
/// kind" where the review offers the change and no change is out.
pub(super) fn controls(s: &App, review: &Review) -> Vec<Action> {
    let mut actions = vec![Action::KindCancel];
    if s.panes.projects.sending.is_none()
        && review.outcome.as_ref().is_some_and(Outcome::offers_change)
    {
        actions.push(Action::KindConfirm(review.number));
    }
    actions
}

/// The review's card, under the Kind row's value as the pack question
/// stands under the pack row's.
pub(super) fn card(s: &InWindow, pane: u64, review: &Review) -> El {
    let kinds = super::kinds(s);
    let said = words::review(
        &words::kind_label(review.old.as_deref(), kinds),
        &words::kind_label(review.new.as_deref(), kinds),
        review.outcome.as_ref(),
    );
    let free = s.panes.projects.sending.is_none();
    let mut buttons = vec![button(
        s,
        pane,
        said.close,
        Action::KindCancel,
        Tone::Plain,
        true,
    )];
    buttons.extend(said.action.map(|action| {
        button(
            s,
            pane,
            action,
            Action::KindConfirm(review.number),
            Tone::Strong,
            free,
        )
    }));
    question_card(
        s,
        QuestionCard {
            key: REVIEW,
            title: said.title,
            says: Some(said.says),
            says_names: true,
            // The buttons are keyed by the review, so a press held while
            // another review replaces it lands on nothing. The answer
            // arriving keeps the key, and with it the keyboard on Cancel.
            buttons_key: Some(format!("projects-kind-review-{}", review.number)),
            buttons,
        },
    )
}

/// For a scene: the review of giving `project` the kind `new`, open in the
/// scene's window over its page, with `outcome` as its answer, or still
/// checking when that is `None`.
pub(super) fn scene(s: &mut App, project: &str, new: Option<&str>, outcome: Option<Outcome>) {
    let window = s.windows.first_id();
    let pane = visible(s, window).unwrap_or_default();
    let facts = &s.data.projects.facts;
    let old = facts.domains.get(project).cloned().unwrap_or_default();
    let pack = facts.packs.get(project).cloned();
    let epoch = s.data.projects.facts_epoch;
    let visit = s.panes.projects.visit;
    s.panes.projects.kind_review = Some(Review {
        window,
        pane,
        number: 1,
        visit,
        epoch,
        link: Link::Live(std::sync::Weak::new(), 0),
        project: project.into(),
        old,
        new: new.map(str::to_owned),
        pack,
        asked: true,
        outcome,
        picture: true,
    });
}
