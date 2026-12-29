//! "Verify it's you" for a full review: a request that lists every change it
//! makes, from this computer's daemon or from a paired computer, drawn in the
//! presence dialog (`presence.rs`) in place of a short request. The person
//! reads the list, Decline answers at once, and Approve waits until the last
//! item of a long list has been seen whole in this opening.
//!
//! The review service that opens one and answers through it
//! (`source::approval_key::presence_ui::review_gate`) uses these hooks:
//!
//! - [`open`] shows a review in a window: its words ([`Card`]), where it
//!   stands ([`Standing`]) and the handler that receives a checked
//!   [`Answer`]. The handler owns the input gate and the send; this view only
//!   says which control was pressed, for which opening, how, and the exact
//!   operation that control was drawn for.
//! - [`frame_drawn`] measures, after each frame a window draws, where that
//!   frame painted the review's last item and its scroll viewport (two
//!   `drawn_rect_into` cells, one of them on `dialog-content`), and hands
//!   that geometry ([`Sighting`]) to the review's reading ([`Exposure`]).
//!   [`poll`] then draws Approve live once a frame completed the reading.
//!   [`observe`] takes such geometry directly, for tests of the reading.
//! - A review with other contents is another review, with a dialog of its
//!   own. For tests, [`replace`] puts changed contents in an open one, which
//!   starts a new opening: unread again and scrolled back to its top.
//! - [`revealed`] and [`unchanged`] tell the handler whether the opening a
//!   press or a check was made for still shows, uncovered, as it did: a
//!   cover and its closing, even between two polls, bring it into sight
//!   anew, and the input gate's wait starts over for it from the first
//!   frame that shows it again.
//! - [`closing`] is the person's own Close or Escape, which the review
//!   service keeps apart from a dialog that goes for any other reason.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use alfonso_core::gate::{DWELL, Operation, Press};
use alfonso_core::operator_review::{ReviewPresentation, ReviewScope};
use alfonso_core::panes::approval_key as words;
#[cfg(test)]
use rune::TextStyle;
use rune::{El, Key, KeyEvent, Mods, Tx, col, row};

use super::presence::{APPROVE, DECLINE, alert, fingerprint, line, live_control};
use super::{Dialog, Foot, Frame, Ground, Head, Weight, foot_action_with_icon, head_tile};
use crate::icons;
use crate::state::{App, InWindow, WindowId};
use crate::ui::SEMIBOLD;
use crate::ui::action::Painted;
use crate::ui::icon;
use crate::ui::scale::{BODY, CODE, HEADING, RADIUS_CARD, S4, S6, S8, S12, S16, TEXT, TITLE};

pub(crate) mod scenes;

/// The scroll viewport the dialog's body sits in (`dialog.rs`).
pub(crate) const CONTENT: &str = "dialog-content";
pub(crate) const CODE_KEY: &str = "review-code";
const CLOCK_KEY: &str = "review-clock";
pub(crate) const HINT_KEY: &str = "review-hint";
const TITLE_KEY: &str = "review-title";
pub(crate) const SOURCE_KEY: &str = "review-source";
const GUIDE_KEY: &str = "review-guide";
pub(crate) const END_KEY: &str = "review-end";
const CANCELLED_KEY: &str = "review-cancelled";

const CHECK_CODE: &str = "Check code";
const OPENED_BY: &str = "Opened by";
const NONE: &str = "None";
const SCROLL_TO_END: &str = "Scroll to the end to approve.";
const CANCELLED: &str = "Verifying it\u{2019}s you didn\u{2019}t complete. You can try again.";
/// How far Up and Down move the list, as Rune moves a focused scroll view.
const LINE: f32 = 40.;

/// The words of one review as the dialog shows them, from its verified
/// facts. Nothing here answers the review: the answer's identity stays with
/// the review service.
#[derive(Clone, PartialEq)]
pub(crate) struct Card {
    title: String,
    asked_by: String,
    computer: String,
    opened_by: String,
    check_code: String,
    /// Any of the person's devices may answer, so Close hides it only here.
    shared: bool,
    sections: Vec<Section>,
}

#[derive(Clone, PartialEq)]
struct Section {
    heading: String,
    entries: Vec<Entry>,
}

#[derive(Clone, PartialEq)]
struct Entry {
    label: String,
    detail: Option<String>,
}

impl Card {
    /// Every section and entry in the order the service gave them, an empty
    /// section kept in its place.
    pub(crate) fn verified(review: &ReviewPresentation) -> Self {
        Self {
            title: review.title().into(),
            asked_by: review.asked_by().into(),
            computer: review.computer_name().into(),
            opened_by: review.opened_by().into(),
            check_code: review.check_code().into(),
            shared: review.scope() == ReviewScope::Shared,
            sections: review
                .sections()
                .iter()
                .map(|section| Section {
                    heading: section.heading().into(),
                    entries: section
                        .entries()
                        .unwrap_or_default()
                        .iter()
                        .map(|entry| Entry {
                            label: entry.label().into(),
                            detail: entry.detail().map(Into::into),
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    fn source(&self) -> String {
        format!(
            "{} on {} \u{b7} {OPENED_BY} {}",
            self.asked_by, self.computer, self.opened_by
        )
    }

    /// The key of the item that must be seen whole before Approve: the last
    /// entry with all its detail, or the "None" ending an empty last
    /// section.
    fn last_key(&self) -> String {
        let at = self.sections.len().saturating_sub(1);
        match self.sections.last().map(|section| section.entries.len()) {
            Some(0) | None => none_key(at),
            Some(count) => entry_key(at, count - 1),
        }
    }
}

fn entry_key(section: usize, entry: usize) -> String {
    format!("review-{section}-{entry}")
}

fn none_key(section: usize) -> String {
    format!("review-{section}-none")
}

/// Where the review stands, which the review service decides: its time,
/// the rows that say what became of a press, and which answers it takes.
pub(crate) struct Standing {
    pub(crate) when: When,
    /// The system's check of the person was cancelled or refused.
    pub(crate) cancelled: bool,
    /// Why an answer didn't go, in the presence dialog's warning row.
    pub(crate) refusal: Option<String>,
    /// Where things stand otherwise: set-up needed, a closed watch, or an
    /// answer whose result never came.
    pub(crate) status: Option<String>,
    /// Approve would act now, once the list has been read, for this version
    /// of what may answer the review, which the review service numbers. It
    /// goes into the operation the button is drawn for, so a press drawn
    /// for an earlier version answers nothing.
    pub(crate) approve: Option<u64>,
    pub(crate) decline: Option<u64>,
    /// The answer given here that is on its way: its button says so.
    pub(crate) answering: Option<Decision>,
}

/// The time the review has left, or why it can no longer be answered. The
/// clock is only shown while time remains; the check code stays.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum When {
    Left(Duration),
    Ended(&'static str),
    NotCounted(words::AnswerFailure),
}

/// What the dialog draws of where a review stands: the clock's words, the
/// cancelled line, the refusal and status rows, the authority each answer is
/// drawn for, and the answer on its way.
type Shows<'a> = (
    String,
    bool,
    Option<&'a str>,
    Option<&'a str>,
    Option<u64>,
    Option<u64>,
    Option<Decision>,
);

impl Standing {
    /// What the dialog draws of where the review stands: the clock as its
    /// words, not its exact time.
    fn shown(&self, computer: &str) -> Shows<'_> {
        let when = match self.when {
            When::Left(left) => clock(left),
            When::Ended(words) => words.to_owned(),
            When::NotCounted(failure) => failure.words(computer),
        };
        (
            when,
            self.cancelled,
            self.refusal.as_deref(),
            self.status.as_deref(),
            self.approve,
            self.decline,
            self.answering,
        )
    }
}

/// Minutes and seconds, rounded up to the second, as the short request's
/// countdown reads.
fn clock(left: Duration) -> String {
    let seconds = left.as_millis().div_ceil(1000);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// One presented frame's geometry of the review's last item, in window
/// points.
#[derive(Clone, Copy)]
pub(crate) struct Sighting {
    /// The opening the frame drew.
    pub(crate) opening: u64,
    /// The item as the frame painted it: x, y, width and height.
    pub(crate) item: [f32; 4],
    /// The part of `item` that frame left visible after every clip.
    pub(crate) visible: [f32; 4],
    /// The scroll viewport the frame drew the list in, after its own clips.
    pub(crate) viewport: [f32; 4],
    /// The frame drew the item opaque and at rest, in the open dialog of
    /// its window with nothing over it: no scroll, glide, layout motion,
    /// reveal or exit under way.
    pub(crate) settled: bool,
}

/// Rects rebuilt from an origin and a size can differ from the same edge in
/// the last bits of a float. This is far below a pixel.
const SLACK: f32 = 0.001;

/// Whether the last item has been seen whole in one opening. An item that
/// fits the viewport must be whole in one settled frame. A taller one counts
/// what settled frames showed of it, in its own coordinates, until the
/// parts join with no gap from its top to its bottom. A new layout of either
/// drops the parts gathered so far. Once read, the list stays read for the
/// opening, wherever it is scrolled later.
#[derive(Default)]
pub(crate) struct Exposure {
    read: bool,
    /// The item's width and height and the viewport's height that `seen`
    /// was gathered at.
    layout: Option<[f32; 3]>,
    /// Shown spans of a taller item, top and bottom, sorted and joined.
    seen: Vec<[f32; 2]>,
}

impl Exposure {
    pub(crate) fn read(&self) -> bool {
        self.read
    }

    /// Counts `sighting` for `opening`, and says whether this frame was the
    /// one that completed the reading.
    pub(crate) fn observe(&mut self, opening: u64, sighting: Sighting) -> bool {
        if self.read || sighting.opening != opening || !sighting.settled {
            return false;
        }
        let [x, y, w, h] = sighting.item;
        let [vx, vy, vw, vh] = sighting.viewport;
        let [sx, sy, sw, sh] = sighting.visible;
        let numbers = [x, y, w, h, vx, vy, vw, vh, sx, sy, sw, sh];
        if !numbers.iter().all(|n| n.is_finite()) || w <= 0. || h <= 0. || vw <= 0. || vh <= 0. {
            return false;
        }
        let layout = [w, h, vh];
        if self.layout != Some(layout) {
            self.layout = Some(layout);
            self.seen.clear();
        }
        // What shows of the item inside the viewport. All of its width must
        // show, or the frame shows no line of it whole.
        let left = sx.max(vx);
        let right = (sx + sw).min(vx + vw);
        let top = sy.max(vy).max(y);
        let bottom = (sy + sh).min(vy + vh).min(y + h);
        if left > x + SLACK || right < x + w - SLACK || bottom <= top {
            return false;
        }
        let span = [top - y, bottom - y];
        if h <= vh + SLACK {
            self.read = span[0] <= SLACK && span[1] >= h - SLACK;
            return self.read;
        }
        self.seen.push(span);
        self.seen.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut joined: Vec<[f32; 2]> = Vec::with_capacity(self.seen.len());
        for [from, to] in self.seen.drain(..) {
            match joined.last_mut() {
                Some(last) if from <= last[1] + SLACK => last[1] = last[1].max(to),
                _ => joined.push([from, to]),
            }
        }
        self.read = matches!(joined.as_slice(), [[from, to]] if *from <= SLACK && *to >= h - SLACK);
        self.seen = joined;
        self.read
    }
}

/// The control a review's foot hands its handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    Approve,
    Decline,
}

/// A checked press: the control the person pressed, in the window and the
/// opening it was drawn for, while that opening still shows the same
/// review and the control can still act, with the exact operation the
/// control was drawn for. The input gate is the handler's to ask, with
/// `press` and `operation`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Answer {
    pub(crate) window: WindowId,
    pub(crate) opening: u64,
    pub(crate) decision: Decision,
    pub(crate) press: Press,
    pub(crate) operation: Operation,
}

/// What a checked press goes to: the review service's gated answer.
pub(crate) type AnswerHandler = Rc<dyn Fn(&mut App, Answer, &mut Tx)>;

/// What a foot button was drawn to do: for which opening, which answer,
/// and the exact operation a press on it would authorize.
#[derive(Clone, PartialEq)]
struct Choice {
    opening: u64,
    decision: Decision,
    operation: Operation,
}

#[derive(Default)]
struct Binding {
    last: Weak<Painted<Choice>>,
    revision: u64,
}

/// When a frame last brought the review into sight in its window: the
/// window's count of covers and page changes, and its menu's version, as
/// that frame found them, and when that was. Any cover or menu since
/// changes one of the two numbers, so a review covered and shown again
/// between two polls is seen anew all the same.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Reveal {
    departures: u64,
    menu: u64,
    since: Instant,
}

/// Where each frame painted the review's last item and its scroll viewport,
/// which Rune writes after the frame is drawn, and what a frame showed of
/// them last.
struct Sight {
    item: rune::Live<[f32; 4]>,
    viewport: rune::Live<[f32; 4]>,
    /// The two rects as the previous frame drawn here left them.
    last: Cell<Option<[[f32; 4]; 2]>>,
    /// A settled frame showed there was more of the review below its viewport.
    measured_scroll: Cell<bool>,
}

impl Sight {
    fn new() -> Self {
        Self {
            item: rune::Live::new([0.; 4]),
            viewport: rune::Live::new([0.; 4]),
            last: Cell::new(None),
            measured_scroll: Cell::new(false),
        }
    }
}

/// What a drawing takes from the reading. Before the first measurement the
/// footer looks like one that fits, so a fitting review is not drawn twice.
/// Approve still waits for the end to be seen, and for the input gate.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Face {
    waits: bool,
}

/// One opening of a review: these words, in this window. A transfer to
/// another window or changed contents start another.
pub(crate) struct Opened {
    card: Card,
    standing: Standing,
    opening: u64,
    window: WindowId,
    /// What the frames drawn after the view ran have shown of the last item.
    /// The window's frame-drawn hook adds to it, after the view has drawn:
    /// hence a cell, which the view never reads.
    exposure: RefCell<Exposure>,
    /// The list was read, as the dialog draws it: set only through the
    /// dialog's own changes ([`observe`], [`poll`]), so a frame never draws
    /// a reading it wasn't told of.
    read: bool,
    face: Face,
    sight: Sight,
    reveal: Cell<Option<Reveal>>,
    /// The last version of what answers the review that the dialog drew an
    /// answer for.
    authority: Option<u64>,
    answer: AnswerHandler,
    approve: RefCell<Binding>,
    decline: RefCell<Binding>,
    /// Tests draw the entries' words half again as large, to check that long
    /// names and addresses still show whole ([`enlarge_entries`]).
    #[cfg(test)]
    larger: bool,
}

static OPENINGS: AtomicU64 = AtomicU64::new(0);

fn next_opening() -> u64 {
    OPENINGS.fetch_add(1, Ordering::Relaxed) + 1
}

impl Opened {
    pub(crate) fn new(
        window: WindowId,
        card: Card,
        standing: Standing,
        answer: AnswerHandler,
    ) -> Self {
        Self {
            authority: standing.decline.or(standing.approve),
            card,
            standing,
            opening: next_opening(),
            window,
            exposure: RefCell::default(),
            read: false,
            face: Face::default(),
            sight: Sight::new(),
            reveal: Cell::new(None),
            answer,
            approve: RefCell::default(),
            decline: RefCell::default(),
            #[cfg(test)]
            larger: false,
        }
    }

    /// A new opening in `which`: nothing read, not yet in sight, and no
    /// button drawn for the last one can act for this one.
    #[cfg(test)]
    fn reopen(&mut self, which: WindowId) {
        self.opening = next_opening();
        self.window = which;
        self.exposure = RefCell::default();
        self.read = false;
        self.face = Face::default();
        self.sight = Sight::new();
        self.reveal = Cell::new(None);
        self.approve = RefCell::default();
        self.decline = RefCell::default();
    }

    fn read_in(&self, which: WindowId) -> bool {
        self.window == which && self.read
    }

    /// What `decision`'s button does now in `which`, if it can act at all.
    fn choice(&self, which: WindowId, decision: Decision) -> Option<Choice> {
        if decision == Decision::Approve && !self.read_in(which) {
            return None;
        }
        self.drawn_choice(which, decision)
    }

    fn drawn_choice(&self, which: WindowId, decision: Decision) -> Option<Choice> {
        let authority = match decision {
            Decision::Approve => self
                .standing
                .approve
                .filter(|_| self.window == which && !self.face.waits),
            Decision::Decline => self.standing.decline.filter(|_| self.window == which),
        }?;
        Some(Choice {
            opening: self.opening,
            decision,
            operation: Operation::full_review(
                decision == Decision::Approve,
                self.opening,
                authority,
            ),
        })
    }
}

/// The review open on top in `which`, if that window shows one.
fn shown(s: &App, which: WindowId) -> Option<&Opened> {
    match &*s.windows.get(which).dialog {
        Some(Dialog::Presence(opened)) => opened.review.as_deref(),
        _ => None,
    }
}

/// The review open on top in `which`, changed through `change`. The dialog
/// counts as changed for the view only when `change` says so.
fn change(s: &mut App, which: WindowId, edit: impl FnOnce(&mut Opened) -> bool) -> bool {
    let mut changed = false;
    crate::shown::Shown::apply(&mut s.windows.get_mut(which).dialog, |dialog| {
        if let Some(Dialog::Presence(opened)) = dialog
            && let Some(review) = opened.review.as_deref_mut()
        {
            changed = edit(review);
        }
        changed
    });
    changed
}

/// Shows a review in the window `by` names, over whatever is open there,
/// as the short request's dialog opens (`presence::open`). `held` names it
/// for the one-holder rule. A review that another window held comes over as
/// a new opening. Returns the opening that shows it, if it shows here.
pub(crate) fn open(
    s: &mut App,
    by: super::one_holder::By<'_>,
    held: (String, String),
    card: Card,
    standing: Standing,
    answer: AnswerHandler,
) -> Option<u64> {
    use super::one_holder::{Handed, Held};
    // A review another window held comes over as a new opening: nothing
    // read or pressed there carries over.
    let here = match s.hand_over(&Held::Presence(held.0.clone(), held.1.clone()), by) {
        Handed::Here(here) | Handed::Moved(here, _) => here,
        Handed::There(_) => return None,
    };
    let review = Box::new(Opened::new(here, card, standing, answer));
    let opening = review.opening;
    let mut dialog = super::presence::dialog_for(held);
    if let Dialog::Presence(opened) = &mut dialog {
        opened.review = Some(review);
    }
    if s.windows.get(here).dialog.is_some() {
        s.cover_with_reader(here, dialog, None);
    } else {
        s.open_dialog(here, dialog);
    }
    Some(opening)
}

/// Puts changed contents in the review open on top in `which`. It is a new
/// opening: unread, scrolled back to the top, and no button drawn before
/// can act on it.
#[cfg(test)]
pub(crate) fn replace(s: &mut App, which: WindowId, card: Card, tx: &mut Tx) -> Option<u64> {
    let mut opening = None;
    change(s, which, |review| {
        review.reopen(which);
        review.card = card;
        opening = Some(review.opening);
        true
    });
    tx.scroll_to_instant(CONTENT, 0., 0.);
    opening
}

/// Puts where the review stands now in the review open on top in `which`.
/// The dialog is drawn again only when what it shows changes: a clock that
/// still reads the same second draws nothing. When what answers the review
/// changes, even back to the same facts, it is as if the review came into
/// sight anew: a press waits out the gate's wait from the next frame again.
/// Returns whether the dialog changed.
pub(crate) fn stand(s: &mut App, which: WindowId, standing: Standing) -> bool {
    change(s, which, |review| {
        let computer = &review.card.computer;
        let shows = review.standing.shown(computer) != standing.shown(computer);
        let authority = standing.decline.or(standing.approve);
        if authority.is_some() && authority != review.authority {
            if review.authority.is_some() {
                review.reveal.set(None);
            }
            review.authority = authority;
        }
        review.standing = standing;
        shows
    })
}

/// Counts one presented frame of the review open on top in `which`, and
/// says whether it completed the reading. Only that frame changes what the
/// dialog draws: Approve becomes live.
#[cfg(test)]
pub(crate) fn observe(s: &mut App, which: WindowId, sighting: Sighting) -> bool {
    change(s, which, |review| {
        let done =
            review.window == which && review.exposure.get_mut().observe(review.opening, sighting);
        review.read |= done;
        done
    })
}

/// The window's frame has drawn: where it painted the last item and the
/// viewport of the review on top there, if any, counts toward that
/// opening's reading. Only a frame that drew the review on top, with no
/// menu over it, counts, and only geometry that frame painted: both cells
/// belong to this opening, and Rune writes them for every frame that draws
/// it. A frame counts as at rest when nothing in the window still moves,
/// or when it drew both rects exactly where the frame before it did, so
/// something moving elsewhere in the window can't keep a review that has
/// come to rest from being read.
///
/// The frame also notes when it brought the review into sight, for the
/// wait a press waits out after it ([`revealed`]).
pub(crate) fn frame_drawn(rt: &rune::Runtime<App>) {
    let s = &rt.state;
    let Some(which) = s.windows.id(rt.window_key()) else {
        return;
    };
    let Some(opened) = shown(s, which) else {
        return;
    };
    let window = s.windows.get(which);
    if opened.window != which || crate::shown::Shown::peek(&window.menu).is_some() {
        return;
    }
    let (departures, menu) = (
        window.departures,
        crate::shown::Shown::version(&window.menu),
    );
    if opened
        .reveal
        .get()
        .is_none_or(|was| was.departures != departures || was.menu != menu)
    {
        opened.reveal.set(Some(Reveal {
            departures,
            menu,
            since: crate::gate::now(s),
        }));
    }
    if opened.exposure.borrow().read() {
        return;
    }
    let sighting = drawn_sighting(rt, opened);
    let read = opened
        .exposure
        .borrow_mut()
        .observe(opened.opening, sighting);
    let [_, y, w, h] = sighting.item;
    let [_, top, wide, high] = sighting.viewport;
    let scroll = sighting.settled
        && w > 0.
        && h > 0.
        && wide > 0.
        && high > 0.
        && y + h > top + high + SLACK
        && !opened.sight.measured_scroll.replace(true);
    if read || scroll {
        s.wake_for_poll();
    }
}

/// What the frame `rt` just drew shows of `opened`'s last item, from the
/// two rects Rune wrote for that frame, the viewport clipped by the window.
fn drawn_sighting(rt: &rune::Runtime<App>, opened: &Opened) -> Sighting {
    let item = opened.sight.item.get();
    let drawn = opened.sight.viewport.get();
    let settled = at_rest(rt.animating(), opened.sight.last.get(), [item, drawn]);
    opened.sight.last.set(Some([item, drawn]));
    let (wide, high) = rt.viewport();
    let viewport = clip(drawn, [0., 0., wide, high]);
    Sighting {
        opening: opened.opening,
        item,
        visible: clip(item, viewport),
        viewport,
        settled,
    }
}

/// Whether a frame drew the review at rest: nothing in its window moves any
/// more, or the frame drew the last item and the viewport (`drawn`) exactly
/// where the frame before it did (`last`). The second lets a review that
/// stopped moving be read while something elsewhere in the window, such as
/// a running indicator, keeps the window drawing frames.
fn at_rest(animating: bool, last: Option<[[f32; 4]; 2]>, drawn: [[f32; 4]; 2]) -> bool {
    !animating || last == Some(drawn)
}

/// The part of `rect` inside `within`, empty where they don't meet.
fn clip(rect: [f32; 4], within: [f32; 4]) -> [f32; 4] {
    let left = rect[0].max(within[0]);
    let top = rect[1].max(within[1]);
    let right = (rect[0] + rect[2]).min(within[0] + within[2]);
    let bottom = (rect[1] + rect[3]).min(within[1] + within[3]);
    [left, top, (right - left).max(0.), (bottom - top).max(0.)]
}

/// The window's poll picks up the reading. Only the measured need to scroll
/// changes the drawing; a fitting review already looks ready.
pub(crate) fn poll(s: &mut App, which: WindowId) -> bool {
    let face = |opened: &Opened, read: bool| Face {
        waits: opened.sight.measured_scroll.get() && !read,
    };
    shown(s, which).is_some_and(|opened| {
        let read = opened.exposure.borrow().read();
        read != opened.read || face(opened, read) != opened.face
    }) && change(s, which, |review| {
        let before = review.face;
        review.read = review.exposure.get_mut().read();
        review.face = face(review, review.read);
        before != review.face
    })
}

/// The cell `dialog-content` writes its drawn rect into, while `dialog`
/// is a full review (`dialog.rs`).
pub(super) fn viewport(dialog: &Dialog) -> Option<&rune::Live<[f32; 4]>> {
    match dialog {
        Dialog::Presence(opened) => opened.review.as_ref().map(|review| &review.sight.viewport),
        _ => None,
    }
}

/// The opening `opening` still shows on top in `which`, uncovered since a
/// frame last brought it into sight, and that was at least the input gate's
/// wait ago. Then it says when that was, for the continuation of a press
/// made now to compare later ([`unchanged`]).
pub(crate) fn revealed(s: &App, which: WindowId, opening: u64) -> Option<Reveal> {
    let reveal = in_sight(s, which, opening)?;
    (crate::gate::now(s).saturating_duration_since(reveal.since) >= DWELL).then_some(reveal)
}

/// The opening still shows on top in `which` exactly as it did at
/// `reveal`: nothing covered it, no menu opened over it, and it did not
/// move to another window, since then.
pub(crate) fn unchanged(s: &App, which: WindowId, opening: u64, reveal: Reveal) -> bool {
    in_sight(s, which, opening) == Some(reveal)
}

fn in_sight(s: &App, which: WindowId, opening: u64) -> Option<Reveal> {
    if !s.windows.has(which) {
        return None;
    }
    let opened =
        shown(s, which).filter(|opened| opened.opening == opening && opened.window == which)?;
    let window = s.windows.get(which);
    let reveal = opened.reveal.get()?;
    (crate::shown::Shown::peek(&window.menu).is_none()
        && reveal.departures == window.departures
        && reveal.menu == crate::shown::Shown::version(&window.menu))
    .then_some(reveal)
}

/// How much larger [`enlarge_entries`] draws the entries' words.
#[cfg(test)]
pub(crate) const LARGER: f32 = 1.5;

/// Draws the labels and details of the entries in the review on top in
/// `which` half again as large, lines included, for tests of long words in
/// larger text. The app has no text-size setting: nothing else in the
/// dialog changes, and only tests call this. Returns whether it changed.
#[cfg(test)]
pub(crate) fn enlarge_entries(s: &mut App, which: WindowId) -> bool {
    change(s, which, |review| {
        !std::mem::replace(&mut review.larger, true)
    })
}

/// `style` half again as large, its line height too.
#[cfg(test)]
fn larger(style: TextStyle) -> TextStyle {
    TextStyle {
        size: style.size * LARGER,
        line_height: style.line_height * LARGER,
        ..style
    }
}

/// The opening of the review on top in `which` and the request it holds,
/// as the review service named it when it opened.
pub(crate) fn on_top(s: &App, which: WindowId) -> Option<(u64, &(String, String))> {
    match &*s.windows.get(which).dialog {
        Some(Dialog::Presence(opened)) => {
            let review = opened.review.as_deref()?;
            Some((review.opening, &opened.key))
        }
        _ => None,
    }
}

/// The person closed the dialog in `which` themselves, with its Close
/// button or Escape (`dialog.rs`): a review on top there tells the review
/// service, which keeps it from coming back by itself. Nothing else that
/// takes a dialog away, such as its window closing or another dialog
/// replacing it, comes here.
pub(crate) fn closing(s: &mut App, which: WindowId) {
    let Some((_, held)) = on_top(s, which) else {
        return;
    };
    let held = held.clone();
    crate::source::approval_key::presence_ui::review_gate::closed(s, &held);
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let card = &opened.card;
    let standing = &opened.standing;
    let which = s.id();
    let header = words::DIALOG_TITLE;
    let mut head = Head::new(s, header);
    head.tile = Some(head_tile(fingerprint(), p.sheet_3, p.ink_2));
    // Return on a focused Close closes, as in the other dialogs that let it,
    // and never reaches Approve.
    head.close_on_return = true;
    let mut code = row()
        .gap(S6)
        .center_y()
        .child(line(CHECK_CODE, TEXT, p.ink_2))
        .child(
            row()
                .radius(S4)
                .px(S8)
                .py(S4)
                .fill(p.sheet_2)
                .child(line(card.check_code.clone(), CODE, p.ink).key(CODE_KEY)),
        );
    if let When::Left(left) = standing.when {
        code = code.child(
            row()
                .pl(S6)
                .gap(S4)
                .center_y()
                .child(icon(&icons::CLOCK, S12, p.ink_2).a11y_hidden())
                .child(line(clock(left), TEXT, p.ink_2).key(CLOCK_KEY)),
        );
    }
    head.commands.push(code);
    #[cfg(test)]
    let (label_style, detail_style) = if opened.larger {
        (larger(BODY), larger(TEXT))
    } else {
        (BODY, TEXT)
    };
    #[cfg(not(test))]
    let (label_style, detail_style) = (BODY, TEXT);
    let mut list = col()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .px(S12)
        .py(S12)
        .radius(RADIUS_CARD)
        .fill(p.sheet_2);
    // Rune writes where each frame painted the last item, which the
    // window's frame-drawn hook reads (`frame_drawn`).
    let last = card.last_key();
    let measured = |element: El, key: &str| {
        if key == last {
            element.drawn_rect_into(&opened.sight.item)
        } else {
            element
        }
    };
    for (at, section) in card.sections.iter().enumerate() {
        let mut drawn =
            col().w_full().min_w(0.).gap(S4).child(
                line(section.heading.clone(), TITLE, p.ink).key(format!("review-{at}-heading")),
            );
        if section.entries.is_empty() {
            let key = none_key(at);
            drawn = drawn.child(measured(line(NONE, BODY, p.ink_2).key(key.clone()), &key));
        }
        for (place, entry) in section.entries.iter().enumerate() {
            let key = entry_key(at, place);
            // When the label and its detail don't fit on one line, the
            // detail takes the full width on the lines under the label, so
            // neither is squeezed into a narrow column. The label must not
            // grow: a growing child counts as having no width when the row
            // decides whether both fit.
            let mut row = row()
                .key(key.clone())
                .flex_wrap()
                .w_full()
                .min_w(0.)
                .gap(S12)
                .items_start()
                .justify_between()
                .child(
                    line(entry.label.clone(), label_style, p.ink)
                        .key(format!("{key}-label"))
                        .shrink(),
                );
            if let Some(detail) = entry.detail.as_ref().filter(|detail| !detail.is_empty()) {
                row = row.child(
                    line(detail.clone(), detail_style, p.ink_2)
                        .key(format!("{key}-detail"))
                        .shrink(),
                );
            }
            drawn = drawn.child(measured(row, &key));
        }
        list = list.child(drawn);
    }
    let mut body = col()
        .w_full()
        .min_w(0.)
        .px(S16)
        .pt(S4)
        .pb(S16)
        .gap(S12)
        .child(
            col()
                .gap(S4)
                .child(line(card.title.clone(), HEADING, p.ink).key(TITLE_KEY))
                .child(line(card.source(), TEXT, p.ink_2).key(SOURCE_KEY)),
        )
        .child(list);
    let frame = |body, foot| Frame {
        width: 540.,
        label: header.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: true,
        head,
        body,
        foot,
    };
    let mut foot = Foot::new([]);
    foot.escape_action("Close");
    let end = match standing.when {
        When::Left(_) => None,
        When::Ended(words) => Some(words.to_owned()),
        When::NotCounted(failure) => Some(failure.words(&card.computer)),
    };
    if let Some(end) = end {
        return frame(
            body.child(line(end, detail_style, p.ink_2).key(END_KEY)),
            foot,
        );
    }
    if standing.cancelled {
        body = body.child(line(CANCELLED, TEXT, p.ink).key(CANCELLED_KEY));
    }
    if let Some(refusal) = &standing.refusal {
        body = body.child(alert(p, refusal.clone()));
    }
    if let Some(status) = &standing.status {
        body = body.child(line(status.clone(), TEXT, p.ink_2));
    }
    body = body.child(
        if card.shared {
            let spans = ["Close", words::DECLINE].into_iter().filter_map(|action| {
                let start = words::SHARED_GUIDE.find(action)?;
                Some(rune::Span::new(start, start + action.len()).weight(SEMIBOLD))
            });
            line(words::SHARED_GUIDE, TEXT, p.ink_2).spans(spans.collect::<Vec<_>>())
        } else {
            line(words::FOOT, TEXT, p.ink_2)
        }
        .key(GUIDE_KEY),
    );

    // Reading is the one thing between the person and Approve: say so in
    // the foot, where the Escape hint would be.
    if standing.approve.is_some() && opened.face.waits {
        foot.hide_escape_hint();
        foot.note = Some(SCROLL_TO_END.into());
        foot.note_ink = Some(p.ink_2);
        foot.note_wraps = true;
        foot.note_key = Some(HINT_KEY);
    }
    // The buttons' holders are keyed by this opening and each binding's
    // revision, so a press begun on a button that went never lands on the
    // one in its place. The opening is the review's own: a review that
    // another dialog covers is drawn under it, where the window's dialog is
    // that other one.
    let version = opened.opening;
    let bound = |binding: &RefCell<Binding>, decision: Decision| {
        let mut binding = binding.borrow_mut();
        let Binding { last, revision } = &mut *binding;
        let control = match decision {
            Decision::Approve => APPROVE,
            Decision::Decline => DECLINE,
        };
        let drawn = opened
            .drawn_choice(which, decision)
            .map(|choice| Painted::bind(last, revision, choice, control));
        if drawn.is_none() {
            *last = Weak::new();
        }
        let revision = drawn.as_ref().map_or(0, |drawn| drawn.revision);
        (drawn, revision, control)
    };
    // A focused live button takes Return as its own press, as Close does.
    let attach = |control: El, drawn: Option<Rc<Painted<Choice>>>, key: &'static str| match drawn {
        Some(drawn) => live_control(control.drawn_rect_into(&drawn.rect), true, move |s, tx| {
            press(s, &drawn, key, tx);
        })
        .press_on_return(),
        None => control.disabled(true).focusable(false),
    };
    // Reserve room for both labels. A change to “Approving…” must not move
    // Decline under the pointer while the system opens its own prompt.
    let button =
        |control, live, decision, ready, waiting, weight, glyph: Option<&'static rune::Icon>| {
            use crate::ui::action::{Size, width};
            let label = if standing.answering == Some(decision) {
                waiting
            } else {
                ready
            };
            let mut action = foot_action_with_icon(
                s,
                control,
                label,
                if live { weight } else { Weight::Preparing },
                glyph,
            );
            let room = |label, weight| width(label, weight, Size::Form, glyph.is_some());
            action.width = room(ready, weight)
                .max(room(waiting, Weight::Preparing))
                .min(240.);
            action.control = action.control.w(action.width);
            action
        };
    let (drawn, revision, control) = bound(&opened.decline, Decision::Decline);
    let live = drawn.is_some();
    foot.actions.push(
        button(
            control,
            live,
            Decision::Decline,
            words::DECLINE,
            words::DECLINING,
            Weight::Plain,
            None,
        )
        .bind(|button| attach(button, drawn, control))
        .for_review(version, revision, None, None, live)
        .bind(|held| row().key("review-decline-holder").child(held)),
    );
    let (drawn, revision, control) = bound(&opened.approve, Decision::Approve);
    let live = drawn.is_some();
    foot.actions.push(
        button(
            control,
            live,
            Decision::Approve,
            words::VERIFY_TO_APPROVE,
            words::APPROVING,
            Weight::Primary,
            Some(fingerprint()),
        )
        .bind(|button| attach(button, drawn, control))
        .for_review(version, revision, None, None, live)
        .bind(|held| row().key("review-approve-holder").child(held)),
    );
    frame(body, foot)
}

/// A foot button's press, as the dialog shows it now: only for the opening
/// it was drawn in, while the same control can still act there.
fn press(s: &mut App, drawn: &Painted<Choice>, control: &'static str, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(opened) = shown(s, which) else {
        return;
    };
    if !drawn.painted()
        || opened.choice(which, drawn.action.decision).as_ref() != Some(&drawn.action)
    {
        return;
    }
    let answer = opened.answer.clone();
    let press = s.press_kind(control, tx);
    let checked = Answer {
        window: which,
        opening: drawn.action.opening,
        decision: drawn.action.decision,
        press,
        operation: drawn.action.operation.clone(),
    };
    answer(s, checked, tx);
}

/// The review's keys: Return presses Approve while it can act, the page,
/// line, Home and End keys move the list, wherever the keyboard is in the
/// dialog, and Escape closes it as its Close button does, never declining.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    match ev.key {
        Key::Enter => return enter(s, tx),
        Key::Escape => {
            closing(s, s.windows.id_of(tx.window_key()));
            super::close(s, tx);
            return true;
        }
        Key::PageDown => tx.scroll_page(CONTENT, 1),
        Key::PageUp => tx.scroll_page(CONTENT, -1),
        Key::Home => tx.scroll_to_y(CONTENT, 0.),
        Key::End => tx.scroll_to_bottom_instant(CONTENT),
        Key::Down => tx.scroll_by(CONTENT, 0., LINE),
        Key::Up => tx.scroll_by(CONTENT, 0., -LINE),
        _ => return false,
    }
    // Moving the list changes nothing the view reads.
    tx.live_only();
    true
}

/// Return presses Approve as drawn now, but only from the dialog's own
/// surface. A focused control takes Return as its own press: Close closes,
/// Decline declines and Approve approves, each once.
fn enter(s: &mut App, tx: &mut Tx) -> bool {
    if tx.key_repeat()
        || tx
            .focused()
            .is_some_and(|focused| focused != super::SURFACE)
    {
        return false;
    }
    let which = s.windows.id_of(tx.window_key());
    let drawn = shown(s, which).and_then(|opened| opened.approve.borrow().last.upgrade());
    if let Some(drawn) = drawn {
        press(s, &drawn, APPROVE, tx);
    }
    tx.instant();
    true
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::RefCell;

    use alfonso_core::operator_review::{PairedReview, ReviewFacts};
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use rune::{ElementInfo, Runtime};
    use serde_json::{Value, json};
    use subc_protocol::operator_review::{OperatorReview, OperatorReviewHeader};

    use super::*;
    use crate::dialog::one_holder::By;
    use crate::dialog::{CLOSE_BUTTON, SURFACE};
    use crate::screen_tests::{click, rect_of, settle, window_at_scale, window_of};

    const PEER: &str = "authenticated-peer-a";
    /// The example request the window tests open, under the one-holder rule.
    const HELD: (&str, &str) = ("review-origin", "review-request");

    thread_local! {
        static ANSWERS: RefCell<Vec<Answer>> = const { RefCell::new(Vec::new()) };
    }

    /// Records each checked press: the tests' stand-in for the review
    /// service's gated answer, which has no authority and sends nothing.
    fn recorder() -> AnswerHandler {
        Rc::new(|_: &mut App, answer: Answer, _: &mut Tx| {
            ANSWERS.with_borrow_mut(|all| all.push(answer));
        })
    }

    fn answers() -> Vec<Answer> {
        ANSWERS.with_borrow_mut(std::mem::take)
    }

    fn decisions() -> Vec<Decision> {
        answers()
            .into_iter()
            .map(|answer| answer.decision)
            .collect()
    }

    /// A live review that either answer may act on, with the fixed 1:54 time.
    fn standing() -> Standing {
        Standing {
            when: When::Left(Duration::from_secs(114)),
            cancelled: false,
            refusal: None,
            status: None,
            approve: Some(1),
            decline: Some(1),
            answering: None,
        }
    }

    type Rows<'a> = &'a [(&'a str, &'a [(&'a str, Option<&'a str>)])];
    /// A section's entries: each label with its detail, if any.
    type Entries<'a> = Vec<(&'a str, Option<&'a str>)>;
    type Sections<'a> = [(&'a str, Entries<'a>)];

    fn card(head: [&str; 5], shared: bool, sections: Rows<'_>) -> Card {
        let [title, asked_by, computer, opened_by, check_code] = head;
        Card {
            title: title.into(),
            asked_by: asked_by.into(),
            computer: computer.into(),
            opened_by: opened_by.into(),
            check_code: check_code.into(),
            shared,
            sections: sections
                .iter()
                .map(|(heading, entries)| Section {
                    heading: (*heading).into(),
                    entries: entries
                        .iter()
                        .map(|(label, detail)| Entry {
                            label: (*label).into(),
                            detail: detail.map(Into::into),
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    pub(crate) const CEDAR: &str = "Give Cedar access to Calendar, Notes and Reminders";
    pub(crate) const CEDAR_FROM: [&str; 3] =
        ["Browser and Computer Use", "Studio", "Alfonso Desktop"];

    /// The sample Cedar review's sections, with five more Calendar entries when
    /// `long`.
    pub(crate) fn cedar_sections(long: bool) -> Vec<(&'static str, Entries<'static>)> {
        let mut calendar = vec![
            ("Read events", Some("@cortexkit/ability-calendar")),
            ("Project meetings", Some("Work")),
        ];
        if long {
            calendar.extend([
                ("Project meetings", Some("Personal")),
                ("Holidays", Some("Work")),
                ("Events", Some("Community")),
                ("Planning", Some("Research")),
                ("Events", Some("Research")),
            ]);
        }
        vec![
            (
                "Fonso",
                vec![("Cedar", Some("Studio / Research \u{b7} cedar"))],
            ),
            ("Calendar", calendar),
            (
                "Notes",
                vec![
                    ("Read and edit notes", Some("@example/ability-notes")),
                    ("Project notes", Some("Work")),
                ],
            ),
            (
                "Reminders",
                vec![
                    ("Read reminders", Some("@cortexkit/ability-reminders")),
                    ("Due this week", Some("Personal")),
                ],
            ),
        ]
    }

    fn owned(sections: &Sections<'_>) -> Vec<Section> {
        sections
            .iter()
            .map(|(heading, entries)| Section {
                heading: (*heading).into(),
                entries: entries
                    .iter()
                    .map(|(label, detail)| Entry {
                        label: (*label).into(),
                        detail: detail.map(Into::into),
                    })
                    .collect(),
            })
            .collect()
    }

    /// Example words and codes, for comparing the picture alone.
    fn picture(state: &str) -> Card {
        let paired = [
            "Enable example settings",
            "Example Module",
            "Example Computer",
            "Example App",
        ];
        match state {
            "5-paired" | "6-targeted" => {
                let code = if state == "5-paired" {
                    "D40-B2D"
                } else {
                    "AF2-7F0"
                };
                card(
                    [paired[0], paired[1], paired[2], paired[3], code],
                    state == "5-paired",
                    &[(
                        "Example settings",
                        &[("Sample setting", Some("Example only"))],
                    )],
                )
            }
            "7-small" => card(
                [
                    "Apply sample changes \u{2014} caf\u{e9}",
                    "Example Workspace Tools",
                    "Example Computer",
                    "Alfonso Desktop",
                    "AD8-0DF",
                ],
                true,
                &[
                    ("Access", &[("Read \"Example\"", Some("B\u{fc}ro / Cal"))]),
                    ("Turned off", &[]),
                ],
            ),
            _ => {
                let long = matches!(state, "2-long" | "3-end");
                let mut drawn = card(
                    [
                        CEDAR,
                        CEDAR_FROM[0],
                        CEDAR_FROM[1],
                        CEDAR_FROM[2],
                        if long { "D56-2AE" } else { "7EA-2B1" },
                    ],
                    true,
                    &[],
                );
                drawn.sections = owned(&cedar_sections(long));
                drawn
            }
        }
    }

    /// The window for the pictures: the short request's dialog over its card, from
    /// the sample.
    fn asked(rt: &mut Runtime<App>) {
        let (_, scene) = crate::dialog::presence_scenes::SCENES
            .iter()
            .find(|(name, _)| *name == "approval-key-confirm-asked")
            .expect("the short request's scene");
        let scene = *scene;
        rt.update(move |s, _| scene(s));
        settle(rt, 2);
    }

    /// Shows `card` in place of the short request in the window's open dialog.
    fn show_in_place(rt: &mut Runtime<App>, card: Card, standing: Standing) {
        rt.update(move |s, _| {
            let which = s.windows.first_id();
            let review = Opened::new(which, card, standing, recorder());
            match &mut *s.windows.get_mut(which).dialog {
                Some(Dialog::Presence(opened)) => opened.review = Some(Box::new(review)),
                _ => panic!("the short request's dialog is open"),
            }
        });
    }

    /// A window of `size` on the sample with `card` open in it.
    fn opened(size: (f32, f32), card: Card) -> Runtime<App> {
        let mut rt = window_of(size);
        rt.update(move |s, _| {
            let which = s.windows.first_id();
            let held = (HELD.0.to_owned(), HELD.1.to_owned());
            open(s, By::Itself(which), held, card, standing(), recorder())
                .expect("the review opens here");
        });
        steps(&mut rt, 4);
        rt
    }

    fn find<'a>(elements: &'a [ElementInfo], key: &str) -> Option<&'a ElementInfo> {
        elements
            .iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
    }

    /// What the frame just presented shows of the open review's last item:
    /// the geometry the window's frame-drawn observer is to hand the review,
    /// read here from Rune's element list.
    fn sighting(rt: &Runtime<App>, which: WindowId) -> Option<Sighting> {
        let opened = shown(&rt.state, which)?;
        let last = opened.card.last_key();
        let elements = rt.elements();
        let item = find(&elements, &last)?;
        let viewport = find(&elements, CONTENT)?;
        let part = format!("{last}-");
        let at_rest = |element: &ElementInfo| {
            !element.exiting
                && !element.moving
                && !element.scrolling
                && !element.revealing
                && !element.inert
                && element.opacity > 0.
        };
        let settled = rt.state.windows.get(which).menu.is_none()
            && at_rest(viewport)
            && elements
                .iter()
                .filter(|element| {
                    element
                        .key
                        .as_deref()
                        .is_some_and(|key| key == last || key.starts_with(&part))
                })
                .all(at_rest);
        Some(Sighting {
            opening: opened.opening,
            item: item.rect,
            visible: item.visible,
            viewport: viewport.visible,
            settled,
        })
    }

    /// The window `rt` draws: the first one, or the window a test drives
    /// through `with_window`.
    fn here(rt: &Runtime<App>) -> WindowId {
        rt.state.windows.id_of(rt.window_key())
    }

    /// Draws a frame, then hands the review that frame's geometry as the
    /// window's frame-drawn hook measures it, from the two cells Rune wrote,
    /// and lets the poll draw what that changed. Each frame also checks the
    /// hook's geometry against Rune's own element list for the same frame.
    fn step(rt: &mut Runtime<App>, dt: f64) {
        rt.frame(dt);
        let which = here(rt);
        if let (Some(listed), Some(opened)) = (sighting(rt, which), shown(&rt.state, which)) {
            let (wide, high) = rt.viewport();
            let viewport = clip(opened.sight.viewport.get(), [0., 0., wide, high]);
            let item = opened.sight.item.get();
            let visible = clip(item, viewport);
            let near =
                |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 0.5);
            assert!(
                near(item, listed.item),
                "the item: {item:?} {:?}",
                listed.item
            );
            assert!(
                near(viewport, listed.viewport),
                "the viewport: {viewport:?} {:?}",
                listed.viewport
            );
            let [_, _, w, h] = listed.visible;
            assert!(
                (w * h <= 0.5 && visible[2] * visible[3] <= 0.5) || near(visible, listed.visible),
                "what shows of the item: {visible:?} {:?}",
                listed.visible
            );
        }
        crate::windows::frame_drawn(rt);
        rt.update(move |s, _| {
            poll(s, which);
        });
    }

    fn steps(rt: &mut Runtime<App>, frames: usize) {
        for _ in 0..frames {
            step(rt, 1. / 60.);
        }
    }

    fn review(rt: &Runtime<App>) -> &Opened {
        shown(&rt.state, here(rt)).expect("the review is open on top")
    }

    /// Puts the keyboard on `key` in the window `rt` draws.
    fn focus(rt: &mut Runtime<App>, key: &'static str) {
        rt.update(move |_, tx| tx.focus(key, true));
        steps(rt, 1);
    }

    fn read(rt: &Runtime<App>) -> bool {
        review(rt).exposure.borrow().read()
    }

    /// Approve as drawn: whether it acts, and whether the hint asks for the
    /// end of the list beside it.
    fn approve(rt: &Runtime<App>) -> (bool, bool) {
        let elements = rt.elements();
        let button = elements
            .iter()
            .find(|element| {
                element.key.as_deref() == Some(APPROVE) && !element.exiting && !element.inert
            })
            .expect("Approve is drawn");
        (!button.disabled, find(&elements, HINT_KEY).is_some())
    }

    fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
        find(&rt.elements(), key).and_then(|element| element.text.clone())
    }

    fn press_key(rt: &mut Runtime<App>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        steps(rt, 3);
    }

    fn scroll_to(rt: &mut Runtime<App>, y: f32) {
        rt.update(move |_, tx| tx.scroll_to_y(CONTENT, y));
        steps(rt, 3);
    }

    fn offset(rt: &Runtime<App>) -> f32 {
        rt.scroll_offset_f64(CONTENT).expect("the list scrolls").1 as f32
    }

    /// The offset that leaves the last item's bottom `below` points under
    /// the viewport's bottom, from the item's place in the list.
    fn offset_leaving(rt: &Runtime<App>, below: f32) -> f32 {
        let last = review(rt).card.last_key();
        let item = rect_of(rt, &last).unwrap();
        let viewport = rect_of(rt, CONTENT).unwrap();
        offset(rt) + (item[1] + item[3]) - (viewport[1] + viewport[3]) - below
    }

    /// The light theme's colours on near-black grounds. The app has no dark
    /// theme of its own, so this one stands in for it, as other window tests
    /// do.
    pub(crate) fn darken(s: &mut App) {
        use crate::palette::{Srgb, Theme};
        let dark = Theme {
            dark: true,
            foreground: Srgb::rgb(0xe9e9e9),
            background: Srgb::rgb(0x151515),
            popover: Srgb::rgb(0x1e1e1e),
            muted: Srgb::rgb(0x262626),
            secondary: Srgb::rgb(0x2a2a2a),
            border: Srgb::rgb(0x353535),
            ..Theme::DEFAULT_LIGHT
        };
        let (palette, kit) = crate::theme::window(&dark, Default::default(), Some(&s.palette))
            .expect("the dark palette is made");
        *s.palette = palette;
        *s.kit = kit;
    }

    fn sight(item: [f32; 4], visible: [f32; 4], settled: bool) -> Sighting {
        Sighting {
            opening: 1,
            item,
            visible,
            viewport: [0., 100., 400., 300.],
            settled,
        }
    }

    #[test]
    fn a_last_item_that_fits_is_read_only_when_one_settled_frame_shows_it_whole() {
        let mut seen = Exposure::default();
        // Its top half in one frame and its bottom half in the next: never
        // whole in one frame.
        let low = [10., 350., 300., 100.];
        assert!(!seen.observe(1, sight(low, [10., 350., 300., 50.], true)));
        let high = [10., 50., 300., 100.];
        assert!(!seen.observe(1, sight(high, [10., 100., 300., 50.], true)));
        let whole = [10., 200., 300., 100.];
        // Whole, but the frame was still moving, or drew another opening.
        assert!(!seen.observe(1, sight(whole, whole, false)));
        assert!(!seen.observe(2, sight(whole, whole, true)));
        // Whole but for its last point, or its last point of width.
        assert!(!seen.observe(1, sight(whole, [10., 200., 300., 99.], true)));
        assert!(!seen.observe(1, sight(whole, [10., 200., 299., 100.], true)));
        // A visible rect that runs past the viewport counts only inside it.
        let past = [10., 380., 300., 100.];
        assert!(!seen.observe(1, sight(past, past, true)));
        assert!(!seen.read());
        assert!(seen.observe(1, sight(whole, whole, true)));
        // Read, it stays read wherever the list goes, and nothing more
        // changes.
        assert!(!seen.observe(1, sight([10., 500., 300., 100.], [0.; 4], true)));
        assert!(seen.read());
    }

    /// A 700-point item in a 300-point viewport, its top `top` points down
    /// the window.
    fn tall(top: f32, height: f32) -> Sighting {
        let from = top.max(100.);
        let to = (top + height).min(400.);
        Sighting {
            opening: 1,
            item: [10., top, 300., height],
            visible: [10., from, 300., (to - from).max(0.)],
            viewport: [0., 100., 400., 300.],
            settled: true,
        }
    }

    #[test]
    fn a_taller_last_item_is_read_once_settled_frames_cover_it_without_a_gap() {
        let mut seen = Exposure::default();
        // Its first 300 points, then its last 300: a gap between.
        assert!(!seen.observe(1, tall(100., 700.)));
        assert!(!seen.observe(1, tall(-300., 700.)));
        // The gap, passed over in motion, counts for nothing.
        assert!(!seen.observe(
            1,
            Sighting {
                settled: false,
                ..tall(-150., 700.)
            }
        ));
        assert!(!seen.read());
        // At rest over the gap, the parts join from top to bottom.
        assert!(seen.observe(1, tall(-150., 700.)));
    }

    #[test]
    fn a_new_layout_drops_what_was_seen_of_a_taller_item() {
        let mut seen = Exposure::default();
        assert!(!seen.observe(1, tall(100., 700.)));
        // The item reflows a point taller: its first 300 points must be
        // seen again at the new layout.
        assert!(!seen.observe(1, tall(-301., 701.)));
        assert!(!seen.observe(1, tall(-150., 701.)));
        assert!(!seen.read());
        assert!(seen.observe(1, tall(100., 701.)));
    }

    #[test]
    fn a_frame_with_no_size_or_numbers_counts_for_nothing() {
        let mut seen = Exposure::default();
        for item in [[10., 200., 300., 0.], [10., f32::NAN, 300., 100.]] {
            assert!(!seen.observe(1, sight(item, [10., 200., 300., 100.], true)));
        }
        let empty = Sighting {
            viewport: [0., 100., 400., 0.],
            ..sight([10., 200., 300., 100.], [10., 200., 300., 100.], true)
        };
        assert!(!seen.observe(1, empty));
        assert!(!seen.read());
    }

    /// A frame counts as at rest once nothing in the window moves, or, while
    /// something elsewhere keeps the window drawing, once a frame draws the
    /// last item and the viewport exactly where the frame before did. A
    /// frame that moved either, or the first one drawn, doesn't count while
    /// anything moves.
    #[test]
    fn a_review_at_rest_counts_while_something_else_in_the_window_moves() {
        let drawn = [[10., 300., 400., 40.], [0., 100., 540., 400.]];
        let moved = [[10., 296., 400., 40.], [0., 100., 540., 400.]];
        assert!(at_rest(false, None, drawn));
        assert!(at_rest(false, Some(moved), drawn));
        assert!(!at_rest(true, None, drawn), "a first frame while moving");
        assert!(!at_rest(true, Some(moved), drawn), "a frame that moved it");
        assert!(at_rest(true, Some(drawn), drawn), "two frames alike");
    }

    fn device_cases() -> Value {
        serde_json::from_str(include_str!(
            "../../fixtures/presence-review-vectors-v1.0/cases.json"
        ))
        .unwrap()
    }

    pub(crate) fn daemon_case(number: usize, case: usize) -> Value {
        let samples: Value = serde_json::from_str(include_str!(
            "../../fixtures/operator-review-v1/samples.json"
        ))
        .unwrap();
        let sample = &samples["samples"][number - 1];
        assert_eq!(sample["number"], number);
        sample["cases"][case].clone()
    }

    pub(crate) fn text<'a>(value: &'a Value, key: &str) -> &'a str {
        value[key]
            .as_str()
            .unwrap_or_else(|| panic!("{key} is text"))
    }

    pub(crate) fn step_of<'a>(case: &'a Value, key: &str, value: &str) -> &'a Value {
        case["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|step| step[key] == value)
            .unwrap()
    }

    /// A recorded daemon review, checked as a paired notice carrying the
    /// recorded canonical bytes.
    fn recorded(case: &Value) -> ReviewFacts {
        let expected = step_of(case, "kind", "canonicalize");
        let fields = &expected["fields"];
        let request = &step_of(case, "direction", "to_daemon")["body"];
        ReviewFacts::verify_paired(
            PEER,
            PairedReview {
                encoded: text(expected, "canonical"),
                review_digest: text(expected, "review_digest"),
                request_id: text(fields, "request_id"),
                expires_at_ms: fields["expires_at_ms"].as_u64().unwrap(),
                summary: text(request, "summary"),
                asked_by: text(fields, "asked_by"),
                opened_by: text(fields, "opened_by"),
                computer_name: text(fields, "computer_name"),
                scope: ReviewScope::Shared,
                remaining_ms: 114_000,
            },
        )
        .unwrap()
    }

    /// The small sample's deadline, for the synthetic reviews built here.
    pub(crate) const EXPIRES: u64 = 1_796_688_000_000;

    /// The synthetic Cedar review of the sample, short or `long`, under the small
    /// sample's header fields and a fixed request id of its own: its computer,
    /// asking module, opener and request id.
    pub(crate) fn cedar_header(long: bool) -> [&'static str; 4] {
        let request = if long {
            "00000000000000000000000000000102"
        } else {
            "00000000000000000000000000000101"
        };
        [CEDAR_FROM[1], CEDAR_FROM[0], CEDAR_FROM[2], request]
    }

    /// The canonical bytes the SDK freezes for `sections` under `header`
    /// (computer, asking module, opener and request id) and the small
    /// sample's deadline: encoded as a notice carries them, and their
    /// digest.
    pub(crate) fn frozen(
        header: [&str; 4],
        title: &str,
        sections: &Sections<'_>,
    ) -> (String, String) {
        let [computer, asked_by, opened_by, request_id] = header;
        let review = json!({
            "format": "operator-review/v1",
            "title": title,
            "sections": sections.iter().map(|(heading, entries)| json!({
                "heading": heading,
                "entries": entries.iter().map(|(label, detail)| match detail {
                    Some(detail) => json!({"label": label, "detail": detail}),
                    None => json!({"label": label}),
                }).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        });
        let review = OperatorReview::parse_shape(review).unwrap();
        review.validate_format().unwrap();
        review.validate_content(title).unwrap();
        let canonical = OperatorReviewHeader::new(
            computer.into(),
            asked_by.into(),
            opened_by.into(),
            request_id.into(),
            EXPIRES,
            title.into(),
            review,
        )
        .freeze()
        .unwrap();
        (
            URL_SAFE_NO_PAD.encode(canonical.bytes()),
            canonical.digest().to_owned(),
        )
    }

    /// A review the SDK freezes and the paired check verifies, from
    /// `sections` under the small sample's header fields: computer, asking
    /// module, opener and request id.
    fn synthetic(header: [&str; 4], title: &str, sections: &Sections<'_>) -> ReviewFacts {
        let [computer, asked_by, opened_by, request_id] = header;
        let (encoded, digest) = frozen(header, title, sections);
        ReviewFacts::verify_paired(
            PEER,
            PairedReview {
                encoded: &encoded,
                review_digest: &digest,
                request_id,
                expires_at_ms: EXPIRES,
                summary: title,
                asked_by,
                opened_by,
                computer_name: computer,
                scope: ReviewScope::Shared,
                remaining_ms: 114_000,
            },
        )
        .unwrap()
    }

    /// Checks that `key` draws `words` whole: nothing cut, every line inside
    /// its box.
    fn whole(rt: &Runtime<App>, key: &str, words: &str) {
        let elements = rt.elements();
        let cell = find(&elements, key).unwrap_or_else(|| panic!("{key} is drawn"));
        assert_eq!(cell.text.as_deref(), Some(words), "{key}");
        let [width, height] = cell.text_size.expect("text has a size");
        assert!(
            !cell.text_cut && width <= cell.rect[2] + 0.5 && height <= cell.rect[3] + 0.5,
            "{key} is cut: {width}x{height} in {:?}",
            cell.rect
        );
    }

    #[test]
    fn a_presence_review_result_keeps_its_title_and_fits_its_message_in_the_body() {
        for larger in [false, true] {
            let card = picture("5-paired");
            let failure = words::AnswerFailure::KeyWaits;
            for (when, message) in [
                (
                    When::Ended(words::SHARED_ENDED),
                    words::SHARED_ENDED.to_owned(),
                ),
                (When::NotCounted(failure), failure.words(&card.computer)),
            ] {
                let mut rt = window_at_scale((650., 500.), 1.);
                let drawn = card.clone();
                rt.update(move |s, _| {
                    open(
                        s,
                        By::Itself(s.windows.first_id()),
                        held(),
                        drawn,
                        Standing { when, ..standing() },
                        recorder(),
                    )
                    .expect("the result opens");
                });
                if larger {
                    rt.update(|s, _| assert!(enlarge_entries(s, s.windows.first_id())));
                }
                steps(&mut rt, 6);
                let elements = rt.elements();
                let head = rect_of(&rt, crate::dialog::HEAD).unwrap();
                let title = elements
                    .iter()
                    .find(|element| {
                        !element.exiting
                            && !element.inert
                            && element.text.as_deref() == Some(words::DIALOG_TITLE)
                    })
                    .expect("the title remains in the header");
                assert!(
                    !title.text_cut
                        && clip(title.rect, head)
                            .iter()
                            .zip(title.rect)
                            .all(|(clipped, full)| (clipped - full).abs() <= SLACK)
                );
                whole(&rt, CODE_KEY, &card.check_code);
                whole(&rt, END_KEY, &message);
                let end = rect_of(&rt, END_KEY).unwrap();
                let content = rect_of(&rt, CONTENT).unwrap();
                assert!(
                    clip(end, content)
                        .iter()
                        .zip(end)
                        .all(|(clipped, full)| (clipped - full).abs() <= SLACK)
                );
                for key in [APPROVE, DECLINE, CLOCK_KEY, GUIDE_KEY] {
                    assert!(find(&elements, key).is_none(), "result still draws {key}");
                }
                assert!(find(&elements, CLOSE_BUTTON).is_some());
                assert!(find(&elements, "dialog-esc-hint").is_some());
            }
        }
    }

    /// Checks every section and entry `sections` names, in order, drawn
    /// whole, an empty section as "None".
    fn every_entry(rt: &Runtime<App>, sections: &Sections<'_>) {
        for (at, (heading, entries)) in sections.iter().enumerate() {
            whole(rt, &format!("review-{at}-heading"), heading);
            if entries.is_empty() {
                whole(rt, &none_key(at), NONE);
            }
            for (place, (label, detail)) in entries.iter().enumerate() {
                let key = entry_key(at, place);
                whole(rt, &format!("{key}-label"), label);
                match detail {
                    Some(detail) => whole(rt, &format!("{key}-detail"), detail),
                    None => assert!(rect_of(rt, &format!("{key}-detail")).is_none()),
                }
            }
            assert!(rect_of(rt, &entry_key(at, entries.len())).is_none());
        }
        assert!(rect_of(rt, &format!("review-{}-heading", sections.len())).is_none());
    }

    #[test]
    fn the_device_vector_draws_its_verified_names_code_and_audience() {
        let cases = device_cases();
        let notice = &cases["signed_decisions"][1]["notice"];
        let facts = ReviewFacts::verify_paired(
            PEER,
            PairedReview {
                encoded: text(notice, "review"),
                review_digest: text(notice, "review_digest"),
                request_id: text(notice, "request_id"),
                expires_at_ms: notice["expires_at_ms"].as_u64().unwrap(),
                summary: text(notice, "summary"),
                asked_by: text(notice, "asked_by"),
                opened_by: text(notice, "opened_by"),
                computer_name: text(notice, "computer_name"),
                scope: ReviewScope::DeviceOnly,
                remaining_ms: notice["remaining_ms"].as_u64().unwrap(),
            },
        )
        .unwrap();
        let mut rt = opened((980., 640.), Card::verified(facts.presentation()));
        assert_eq!(
            text_of(&rt, TITLE_KEY).as_deref(),
            Some("Enable example settings")
        );
        assert_eq!(
            text_of(&rt, SOURCE_KEY).as_deref(),
            Some("Example Module on Example Computer \u{b7} Opened by Example Device")
        );
        assert_eq!(text_of(&rt, CODE_KEY).as_deref(), Some("AF2-7F0"));
        assert_eq!(text_of(&rt, CLOCK_KEY).as_deref(), Some("1:54"));
        assert_eq!(text_of(&rt, GUIDE_KEY).as_deref(), Some(words::FOOT));
        every_entry(
            &rt,
            &[(
                "Example settings",
                vec![("Sample setting", Some("Example only"))],
            )],
        );
        // A short list is read on its first layout.
        assert_eq!(approve(&rt), (true, false));
        picture_to(&mut rt, &mut looking((980., 640.)), "device-af2-7f0");
        println!(
            "6-targeted from the device vector: opened by Example Device, check code AF2-7F0 \
             (the approved picture: Example App)"
        );
    }

    #[test]
    fn verified_cedar_reviews_draw_every_section_in_order_with_their_own_codes() {
        for (long, picture) in [(false, "7EA-2B1"), (true, "D56-2AE")] {
            let sections = cedar_sections(long);
            let facts = synthetic(cedar_header(long), CEDAR, &sections);
            let code = facts.presentation().check_code().to_owned();
            // Where the reference pictures stand: over the short request's dialog and its
            // card.
            let mut rt = window_of((980., 640.));
            asked(&mut rt);
            show_in_place(&mut rt, Card::verified(facts.presentation()), standing());
            steps(&mut rt, 4);
            assert_eq!(text_of(&rt, TITLE_KEY).as_deref(), Some(CEDAR));
            assert_eq!(
                text_of(&rt, SOURCE_KEY).as_deref(),
                Some("Browser and Computer Use on Studio \u{b7} Opened by Alfonso Desktop")
            );
            assert_eq!(text_of(&rt, CODE_KEY), Some(code.clone()));
            assert_eq!(
                text_of(&rt, GUIDE_KEY).as_deref(),
                Some(words::SHARED_GUIDE)
            );
            every_entry(&rt, &sections);
            assert_eq!(approve(&rt), (!long, long), "long: {long}");
            let name = if long { "cedar-long" } else { "cedar-short" };
            let mut looking = looking((980., 640.));
            picture_to(&mut rt, &mut looking, name);
            if long {
                press_key(&mut rt, Key::End);
                assert_eq!(approve(&rt), (true, false));
                picture_to(&mut rt, &mut looking, "cedar-long-end");
            }
            println!(
                "Cedar {}: verified check code {code} (the approved picture: {picture})",
                if long { "long" } else { "short" }
            );
        }
    }

    #[test]
    fn the_daemon_samples_draw_whole_up_to_the_canonical_limit() {
        let small = recorded(&daemon_case(1, 0));
        let rt = opened((980., 640.), Card::verified(small.presentation()));
        assert_eq!(text_of(&rt, CODE_KEY).as_deref(), Some("AD8-0DF"));
        assert_eq!(
            text_of(&rt, SOURCE_KEY).as_deref(),
            Some("Example Workspace Tools on Example Computer \u{b7} Opened by Alfonso Desktop")
        );
        every_entry(
            &rt,
            &[
                (
                    "Access",
                    vec![("Read \"Example\"", Some("B\u{fc}ro / Cal"))],
                ),
                ("Turned off", vec![]),
            ],
        );
        assert_eq!(approve(&rt), (true, false));

        // 65,536 canonical bytes: every one of its long labels is drawn whole.
        let at_limit = recorded(&daemon_case(2, 0));
        let labels: Vec<String> = at_limit.presentation().sections()[0]
            .entries()
            .unwrap()
            .iter()
            .map(|entry| entry.label().to_owned())
            .collect();
        assert_eq!(labels.len(), 63);
        let mut rt = opened((980., 640.), Card::verified(at_limit.presentation()));
        for (place, label) in labels.iter().enumerate() {
            whole(&rt, &format!("{}-label", entry_key(0, place)), label);
        }
        assert_eq!(approve(&rt), (false, true));
        press_key(&mut rt, Key::End);
        assert_eq!(approve(&rt), (true, false));
    }

    /// A synthetic mailbox address as long as the layout rehearsal's.
    const ADDRESS: &str = "00.production.correspondence.and.scheduled.delivery.notifications@international.construction.and.engineering.example.test";

    fn sections_card(sections: &Sections<'_>) -> Card {
        let mut drawn = card(
            [
                CEDAR,
                CEDAR_FROM[0],
                CEDAR_FROM[1],
                CEDAR_FROM[2],
                "000-000",
            ],
            true,
            &[],
        );
        drawn.sections = owned(sections);
        drawn
    }

    /// The long picture's list with Mail and Messages after it: too long
    /// for a 980 by 640 window, where the long picture's own list just fits
    /// with no dialog under it.
    fn long() -> Card {
        let mut sections = cedar_sections(true);
        sections.push((
            "Read Mail",
            vec![
                ("Mail", Some("@cortexkit/ability-mail")),
                ("Studio", Some(ADDRESS)),
                ("Work \u{b7} account01@example.test", None),
            ],
        ));
        sections.push((
            "Read Messages",
            vec![
                ("Messages", Some("@cortexkit/ability-messages")),
                ("All chats", None),
            ],
        ));
        sections_card(&sections)
    }

    #[test]
    fn a_presence_review_that_fits_does_not_flash_a_scroll_hint() {
        for (card, fits) in [(picture("5-paired"), true), (long(), false)] {
            let mut rt = window_of((980., 640.));
            asked(&mut rt);
            show_in_place(&mut rt, card, standing());
            // Inspect the first painted frame, before the window reports it
            // to the review. Waiting for the poll would miss a brief hint.
            rt.frame(0.);
            let first = sighting(&rt, here(&rt)).expect("the first frame shows the review");
            assert_eq!(
                first.item[1] + first.item[3] <= first.viewport[1] + first.viewport[3] + SLACK,
                fits
            );
            assert_eq!(approve(&rt), (true, false));
            rt.accessibility_action(APPROVE, rune::accesskit::Action::Click, None);
            rt.frame(0.);
            assert!(
                answers().is_empty(),
                "the ready-looking button still needs the drawing's proof"
            );
            let version = |rt: &Runtime<App>| {
                crate::shown::Shown::version(&rt.state.windows.get(here(rt)).dialog)
            };
            let before = version(&rt);
            steps(&mut rt, 4);
            if fits {
                assert!(read(&rt));
                assert_eq!(
                    version(&rt),
                    before,
                    "a fitting review does not redraw its footer"
                );
            } else {
                assert!(!read(&rt));
                assert_eq!(approve(&rt), (false, true));
                press_key(&mut rt, Key::End);
                assert!(read(&rt));
            }
            assert_eq!(approve(&rt), (true, false));
        }
    }

    #[test]
    fn a_one_line_sliver_out_of_sight_keeps_approve_off_and_presses_do_nothing() {
        let mut rt = opened((980., 640.), long());
        assert!(!read(&rt));
        assert_eq!(approve(&rt), (false, true));
        let at = offset_leaving(&rt, 1.);
        scroll_to(&mut rt, at);
        assert!(!read(&rt), "one point of the last item is out of sight");
        // A click or Return on the dimmed Approve answers nothing; Decline
        // answers at once, with nothing to read first.
        let dimmed = rect_of(&rt, APPROVE).unwrap();
        click(&mut rt, dimmed);
        focus(&mut rt, SURFACE);
        press_key(&mut rt, Key::Enter);
        assert!(answers().is_empty());
        let decline = rect_of(&rt, DECLINE).unwrap();
        click(&mut rt, decline);
        assert_eq!(decisions(), [Decision::Decline]);
        scroll_to(&mut rt, at + 1.);
        assert!(read(&rt));
        assert_eq!(approve(&rt), (true, false));
        // Scrolled back up, it stays read, and Return approves once.
        scroll_to(&mut rt, 0.);
        assert_eq!(approve(&rt), (true, false));
        focus(&mut rt, SURFACE);
        press_key(&mut rt, Key::Enter);
        let [answer] = &answers()[..] else {
            panic!("one answer");
        };
        assert_eq!(answer.decision, Decision::Approve);
        assert_eq!(answer.opening, review(&rt).opening);
        assert_eq!(answer.window, rt.state.windows.first_id());
        assert_eq!(answer.press, Press::Direct);
    }

    #[test]
    fn a_wrapped_last_detail_takes_the_full_width_and_its_last_line_counts() {
        let mut sections = cedar_sections(true);
        sections.push(("Read Mail", vec![("Studio", Some(ADDRESS))]));
        let mut rt = opened((980., 640.), sections_card(&sections));
        let last = review(&rt).card.last_key();
        assert_eq!(last, entry_key(4, 0));
        let row = rect_of(&rt, &last).unwrap();
        let label = rect_of(&rt, &format!("{last}-label")).unwrap();
        let detail = rect_of(&rt, &format!("{last}-detail")).unwrap();
        assert!(
            detail[1] >= label[1] + label[3],
            "the address sits under the name"
        );
        assert!((detail[0] - row[0]).abs() <= 0.5 && (detail[2] - row[2]).abs() <= 0.5);
        assert!(detail[3] >= 32., "the address wraps to more lines");
        every_entry(&rt, &sections);
        let at = offset_leaving(&rt, 16.);
        scroll_to(&mut rt, at);
        assert!(!read(&rt), "the address's last line is out of sight");
        scroll_to(&mut rt, at + 16.);
        assert!(read(&rt));
    }

    #[test]
    fn a_last_empty_section_is_read_at_its_none() {
        let mut sections = cedar_sections(true);
        sections.push(("Turned off", vec![]));
        let mut rt = opened((980., 640.), sections_card(&sections));
        assert_eq!(review(&rt).card.last_key(), none_key(4));
        every_entry(&rt, &sections);
        assert!(!read(&rt));
        let at = offset_leaving(&rt, 1.);
        scroll_to(&mut rt, at);
        assert!(!read(&rt));
        press_key(&mut rt, Key::End);
        assert_eq!(approve(&rt), (true, false));
    }

    #[test]
    fn an_item_taller_than_the_viewport_is_read_only_once_every_part_was_seen() {
        let address = [ADDRESS; 48].concat();
        let sections = vec![
            (
                "Fonso",
                vec![("Cedar", Some("Studio / Research \u{b7} cedar"))],
            ),
            ("Read Mail", vec![("Studio", Some(address.as_str()))]),
        ];
        let mut rt = opened((980., 640.), sections_card(&sections));
        let last = review(&rt).card.last_key();
        let viewport = rect_of(&rt, CONTENT).unwrap();
        let item = rect_of(&rt, &last).unwrap();
        assert!(
            item[3] > 2. * viewport[3],
            "the item is over twice the viewport"
        );
        let top = offset(&rt) + item[1] - viewport[1];
        // Its top, then its end: the middle was never in sight.
        scroll_to(&mut rt, top);
        press_key(&mut rt, Key::End);
        assert!(!read(&rt));
        // Through the middle a little less than a viewport at a time.
        let mut at = top;
        while at < top + item[3] && !read(&rt) {
            at += viewport[3] * 0.9;
            scroll_to(&mut rt, at);
        }
        assert!(read(&rt));
        assert!(at > top, "it took a frame over the middle");
    }

    #[test]
    fn a_resize_drops_what_was_seen_of_a_taller_item() {
        let address = [ADDRESS; 48].concat();
        let sections = vec![("Read Mail", vec![("Studio", Some(address.as_str()))])];
        let mut rt = opened((980., 640.), sections_card(&sections));
        let last = review(&rt).card.last_key();
        let viewport = rect_of(&rt, CONTENT).unwrap();
        let item = rect_of(&rt, &last).unwrap();
        let top = offset(&rt) + item[1] - viewport[1];
        // Down through all but its last 100 points, then the window grows:
        // the item reflows, and only what shows of it at the new layout
        // counts, from where the list stands down to its end.
        let near_end = top + item[3] - viewport[3] - 100.;
        let mut at = top;
        loop {
            scroll_to(&mut rt, at.min(near_end));
            if at >= near_end {
                break;
            }
            at += viewport[3] * 0.9;
        }
        assert!(!read(&rt));
        rt.set_viewport((1280., 800.), 1.);
        steps(&mut rt, 3);
        press_key(&mut rt, Key::End);
        assert!(
            !read(&rt),
            "what was seen before the resize no longer counts"
        );
        // Seen from its top again at the new layout, it is read.
        press_key(&mut rt, Key::Home);
        let at = rect_of(&rt, &last).unwrap();
        let viewport = rect_of(&rt, CONTENT).unwrap();
        let mut down = 0.;
        while !read(&rt) && down < at[3] {
            scroll_to(&mut rt, at[1] - viewport[1] + down);
            down += viewport[3] * 0.9;
        }
        assert!(read(&rt));
    }

    #[test]
    fn a_unique_name_and_long_address_in_a_middle_row_show_in_full_at_every_size() {
        let sections = vec![
            ("Fonso", vec![("Cedar", Some("Example workspace"))]),
            (
                "Read Mail",
                vec![
                    ("Mail", Some("@cortexkit/ability-mail")),
                    ("Studio", Some(ADDRESS)),
                    ("Work \u{b7} account01@example.test", None),
                ],
            ),
            (
                "Read Messages",
                vec![
                    ("Messages", Some("@cortexkit/ability-messages")),
                    ("All chats", None),
                ],
            ),
        ];
        for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
            for dark in [false, true] {
                let mut rt = opened(size, sections_card(&sections));
                if dark {
                    rt.update(|s, _| darken(s));
                    steps(&mut rt, 2);
                }
                every_entry(&rt, &sections);
                let row = rect_of(&rt, &entry_key(1, 1)).unwrap();
                let detail = rect_of(&rt, &format!("{}-detail", entry_key(1, 1))).unwrap();
                assert!(
                    (detail[0] - row[0]).abs() <= 0.5 && (detail[2] - row[2]).abs() <= 0.5,
                    "{size:?}: the address takes the row's width under the name"
                );
                // End goes past the Mail entry to the last item.
                press_key(&mut rt, Key::End);
                assert_eq!(approve(&rt), (true, false), "{size:?} dark: {dark}");
            }
        }
    }

    /// A label and a detail that each fit on a line but not together, as an
    /// update of the CortexKit service names its program.
    #[test]
    fn a_long_number_goes_under_its_label_and_never_squeezes_it() {
        let label = "SHA-256 of the new program";
        let number = "f7202a2da86b72a9cc1bc093c2e4171622843062a0095988fc61ae4f45858c09";
        let sections = vec![
            (
                "What will happen",
                vec![
                    ("Upgrade the daemon in place", None),
                    (label, Some(number)),
                    ("Version", Some("0.25.21")),
                ],
            ),
            ("Who asked", vec![("pid 11099", None)]),
        ];
        for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
            let mut rt = opened(size, sections_card(&sections));
            every_entry(&rt, &sections);
            let place = |rt: &Runtime<App>, entry: usize, part: &str| {
                rect_of(rt, &format!("{}-{part}", entry_key(0, entry))).unwrap()
            };
            let [alone, long, detail] = [
                place(&rt, 0, "label"),
                place(&rt, 1, "label"),
                place(&rt, 1, "detail"),
            ];
            assert!(
                (long[3] - alone[3]).abs() <= 0.5,
                "{size:?}: the label takes one line, not {long:?}"
            );
            assert!(
                detail[1] >= long[1] + long[3] && (detail[0] - long[0]).abs() <= 0.5,
                "{size:?}: the number stands under its label"
            );
            // A short detail still stands at the end of its label's line.
            let row = rect_of(&rt, &entry_key(0, 2)).unwrap();
            let short = place(&rt, 2, "detail");
            assert!((short[0] + short[2] - row[0] - row[2]).abs() <= 0.5);
            assert!(short[1] < place(&rt, 2, "label")[1] + 10.);
            rt.frame(1. / 60.);
        }
    }

    #[test]
    fn changed_contents_under_the_same_title_start_a_new_opening() {
        let mut rt = opened((980., 640.), long());
        press_key(&mut rt, Key::End);
        assert!(read(&rt));
        assert!(offset(&rt) > 0.);
        let before = review(&rt).opening;
        let drawn = review(&rt)
            .approve
            .borrow()
            .last
            .upgrade()
            .expect("Approve was drawn live");
        let mut changed = long();
        changed.sections[1].entries[2].detail = Some("Studio".into());
        assert_eq!(changed.title, long().title);
        rt.update(move |s, tx| {
            let which = s.windows.first_id();
            replace(s, which, changed, tx);
        });
        steps(&mut rt, 3);
        assert_ne!(review(&rt).opening, before);
        assert!(!read(&rt));
        assert_eq!(offset(&rt), 0.);
        assert_eq!(approve(&rt), (false, true));
        // The button drawn for the first contents acts on nothing.
        rt.update(move |s, tx| press(s, &drawn, APPROVE, tx));
        steps(&mut rt, 1);
        assert!(answers().is_empty());
        press_key(&mut rt, Key::End);
        focus(&mut rt, SURFACE);
        press_key(&mut rt, Key::Enter);
        assert_eq!(decisions(), [Decision::Approve]);
    }

    fn cover(rt: &mut Runtime<App>) {
        rt.update(|s, _| {
            let which = s.windows.first_id();
            s.cover_with_reader(which, Dialog::SettingsProtection("cover".into()), None);
        });
    }

    fn uncover(rt: &mut Runtime<App>) {
        rt.update(|s, _| {
            let which = s.windows.first_id();
            s.close_dialog(which);
        });
    }

    #[test]
    fn a_cover_keeps_the_reading_and_nothing_covered_counts() {
        let mut rt = opened((980., 640.), long());
        press_key(&mut rt, Key::End);
        assert!(read(&rt));
        let at = offset(&rt);
        cover(&mut rt);
        steps(&mut rt, 3);
        uncover(&mut rt);
        steps(&mut rt, 3);
        assert!(read(&rt));
        assert_eq!(offset(&rt), at);

        // Covered before its first frame, a short list is seen only once
        // the cover goes.
        let mut rt = window_of((980., 640.));
        rt.update(|s, _| {
            let which = s.windows.first_id();
            let held = (HELD.0.to_owned(), HELD.1.to_owned());
            open(
                s,
                By::Itself(which),
                held,
                picture("7-small"),
                standing(),
                recorder(),
            );
            s.cover_with_reader(which, Dialog::SettingsProtection("cover".into()), None);
        });
        steps(&mut rt, 4);
        let covered = match &rt
            .state
            .windows
            .get(rt.state.windows.first_id())
            .covered_dialogs[..]
        {
            [(Dialog::Presence(opened), _)] => {
                opened.review.as_ref().unwrap().exposure.borrow().read()
            }
            _ => panic!("the review is covered"),
        };
        assert!(!covered);
        uncover(&mut rt);
        steps(&mut rt, 3);
        assert_eq!(approve(&rt), (true, false));
    }

    #[test]
    fn a_glide_counts_only_where_it_comes_to_rest() {
        let mut rt = opened((980., 640.), long());
        rt.set_wheel_glide(true);
        let which = rt.state.windows.first_id();
        rt.wheel(520., 360., -750.);
        let mut moving = 0;
        for _ in 0..60 {
            rt.frame(1. / 60.);
            let seen = sighting(&rt, which).unwrap();
            if !seen.settled {
                moving += 1;
                let was = read(&rt);
                rt.update(move |s, _| {
                    observe(s, which, seen);
                });
                assert_eq!(read(&rt), was, "a frame in motion changes nothing");
            } else {
                rt.update(move |s, _| {
                    observe(s, which, seen);
                });
            }
        }
        assert!(moving > 0, "the wheel glided");
        assert!(read(&rt));
    }

    #[test]
    fn the_list_moves_by_keyboard_and_a_review_at_rest_writes_nothing() {
        let mut rt = opened((980., 640.), long());
        press_key(&mut rt, Key::PageDown);
        let paged = offset(&rt);
        assert!(paged > 0.);
        press_key(&mut rt, Key::Up);
        assert!(offset(&rt) < paged);
        press_key(&mut rt, Key::Down);
        assert_eq!(offset(&rt), paged);
        press_key(&mut rt, Key::Home);
        assert_eq!(offset(&rt), 0.);
        press_key(&mut rt, Key::End);
        assert!(read(&rt));
        // Read and at rest, further frames leave the dialog as it is.
        let dialog = |rt: &Runtime<App>| {
            crate::shown::Shown::version(&rt.state.windows.get(rt.state.windows.first_id()).dialog)
        };
        let version = dialog(&rt);
        steps(&mut rt, 5);
        assert_eq!(dialog(&rt), version);
    }

    #[test]
    fn rows_for_a_review_that_cannot_be_approved_reuse_the_dialogs_rows() {
        let mut rt = opened((980., 640.), picture("1-local"));
        assert_eq!(approve(&rt), (true, false));
        rt.update(|s, _| {
            let which = s.windows.first_id();
            stand(
                s,
                which,
                Standing {
                    when: When::Left(Duration::from_secs(114)),
                    refusal: Some(words::UNSENT.into()),
                    status: Some(words::CHECK_UNAVAILABLE.into()),
                    cancelled: true,
                    approve: None,
                    decline: None,
                    answering: None,
                },
            );
        });
        steps(&mut rt, 2);
        // A review can still be open even when the answers are unavailable.
        assert_eq!(text_of(&rt, CLOCK_KEY).as_deref(), Some("1:54"));
        assert_eq!(text_of(&rt, CODE_KEY).as_deref(), Some("7EA-2B1"));
        assert_eq!(text_of(&rt, CANCELLED_KEY).as_deref(), Some(CANCELLED));
        let elements = rt.elements();
        for words in [words::UNSENT, words::CHECK_UNAVAILABLE] {
            assert!(
                elements
                    .iter()
                    .any(|element| element.text.as_deref() == Some(words))
            );
        }
        // Read but not answerable: Approve is off with no hint to scroll.
        assert_eq!(approve(&rt), (false, false));
        let decline = rect_of(&rt, DECLINE).unwrap();
        click(&mut rt, decline);
        focus(&mut rt, SURFACE);
        press_key(&mut rt, Key::Enter);
        assert!(answers().is_empty());
    }

    #[test]
    fn approve_reads_as_off_until_the_list_is_read_on_screen_and_to_a_screen_reader() {
        let mut rt = opened((980., 640.), long());
        let button = |rt: &Runtime<App>| {
            let elements = rt.elements();
            let button = elements
                .iter()
                .find(|element| element.key.as_deref() == Some(APPROVE) && !element.exiting)
                .unwrap()
                .clone();
            (
                button.disabled,
                button.focusable,
                button.effective_fill,
                button.label,
            )
        };
        let off = button(&rt);
        assert!(off.0 && !off.1);
        assert_eq!(text_of(&rt, HINT_KEY).as_deref(), Some(SCROLL_TO_END));
        press_key(&mut rt, Key::End);
        let on = button(&rt);
        assert!(!on.0 && on.1);
        assert_ne!(off.2, on.2, "the live button is filled differently");
        assert_eq!(on.3.as_deref(), Some(words::VERIFY_TO_APPROVE));
        assert!(text_of(&rt, HINT_KEY).is_none());
    }

    /// The long picture's list with 24 mailboxes after it: too long for a
    /// 1440 by 900 window too.
    fn longest() -> Card {
        let mailboxes: Vec<(String, String)> = (1..=24)
            .map(|n| {
                (
                    format!("Project {n:02}"),
                    format!("account{n:02}@example.test"),
                )
            })
            .collect();
        let mut sections: Vec<(&str, Entries<'_>)> = cedar_sections(true);
        sections.push((
            "Read Mail",
            mailboxes
                .iter()
                .map(|(label, detail)| (label.as_str(), Some(detail.as_str())))
                .collect(),
        ));
        sections_card(&sections)
    }

    fn held() -> (String, String) {
        (HELD.0.to_owned(), HELD.1.to_owned())
    }

    #[test]
    fn a_review_moved_to_another_window_starts_unread_at_its_top() {
        let (mut rt, b) = crate::screen_tests::window_draws::two_windows();
        let a = here(&rt);
        let card = longest();
        let first = card.clone();
        rt.update(move |s, _| {
            open(s, By::Itself(a), held(), first, standing(), recorder()).expect("it opens in A");
        });
        steps(&mut rt, 4);
        press_key(&mut rt, Key::End);
        assert_eq!(approve(&rt), (true, false), "read in A");
        let was = review(&rt).opening;
        let drawn_in_a = review(&rt)
            .approve
            .borrow()
            .last
            .upgrade()
            .expect("A's live Approve");
        let seen_in_a = sighting(&rt, a).expect("A's last frame");
        // A press on A's Approve is under way when the review moves.
        let button = rect_of(&rt, APPROVE).unwrap();
        let (x, y) = (button[0] + button[2] / 2., button[1] + button[3] / 2.);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        crate::screen_tests::window_draws::in_window(&mut rt, &b, move |s, tx| {
            let here = s.windows.id_of(tx.window_key());
            open(s, By::Later(here), held(), card, standing(), recorder())
                .expect("the review comes over to B");
        });
        rt.pointer_up(x, y);
        steps(&mut rt, 2);
        assert!(
            shown(&rt.state, a).is_none(),
            "A no longer shows the review"
        );
        // A's button, pressed in either window, acts on nothing.
        let in_b = drawn_in_a.clone();
        rt.update(move |s, tx| press(s, &drawn_in_a, APPROVE, tx));
        crate::screen_tests::window_draws::in_window(&mut rt, &b, move |s, tx| {
            press(s, &in_b, APPROVE, tx)
        });
        assert!(answers().is_empty());
        let now = rt
            .with_window(&b, |w| {
                steps(w, 4);
                let which = here(w);
                assert_ne!(review(w).opening, was, "a new opening");
                // A frame A drew is no evidence for B's opening.
                w.update(move |s, _| assert!(!observe(s, which, seen_in_a)));
                steps(w, 1);
                assert!(!read(w));
                assert_eq!(offset(w), 0.);
                assert_eq!(approve(w), (false, true));
                // Read in B, Return from B's own surface approves, once.
                press_key(w, Key::End);
                assert_eq!(approve(w), (true, false));
                focus(w, SURFACE);
                press_key(w, Key::Enter);
                (which, review(w).opening)
            })
            .expect("B is open");
        let [answer] = &answers()[..] else {
            panic!("one answer, from B");
        };
        assert_eq!((answer.window, answer.opening), now);
        assert_eq!(answer.decision, Decision::Approve);
    }

    #[test]
    fn return_on_a_focused_close_closes_and_never_approves() {
        let mut rt = opened((980., 640.), long());
        press_key(&mut rt, Key::End);
        assert_eq!(approve(&rt), (true, false));
        focus(&mut rt, CLOSE_BUTTON);
        press_key(&mut rt, Key::Enter);
        assert!(answers().is_empty(), "Return on Close answered");
        assert!(
            rt.state.windows.get(here(&rt)).dialog.is_none(),
            "Return on Close closed the dialog"
        );
        // Return elsewhere acts as drawn: from the surface and on Approve it
        // approves, on Decline it declines, each once.
        for (control, decision) in [
            (SURFACE, Decision::Approve),
            (APPROVE, Decision::Approve),
            (DECLINE, Decision::Decline),
        ] {
            let mut rt = opened((980., 640.), long());
            press_key(&mut rt, Key::End);
            focus(&mut rt, control);
            press_key(&mut rt, Key::Enter);
            assert_eq!(decisions(), [decision], "Return on {control}");
            assert!(shown(&rt.state, here(&rt)).is_some());
        }
    }

    #[test]
    fn a_standing_that_shows_the_same_draws_nothing_again() {
        let mut rt = opened((980., 640.), long());
        let version = |rt: &Runtime<App>| {
            crate::shown::Shown::version(&rt.state.windows.get(here(rt)).dialog)
        };
        let at = |left: u64| Standing {
            when: When::Left(Duration::from_millis(left)),
            ..standing()
        };
        let before = version(&rt);
        // 113.4 s still reads 1:54.
        rt.update(move |s, _| {
            let which = s.windows.first_id();
            stand(s, which, at(113_400));
        });
        steps(&mut rt, 2);
        assert_eq!(version(&rt), before);
        assert_eq!(text_of(&rt, CLOCK_KEY).as_deref(), Some("1:54"));
        rt.update(move |s, _| {
            let which = s.windows.first_id();
            stand(s, which, at(113_000));
        });
        steps(&mut rt, 2);
        assert_ne!(version(&rt), before);
        assert_eq!(text_of(&rt, CLOCK_KEY).as_deref(), Some("1:53"));
    }

    /// The reference pictures: each state, the window it is drawn in, and its
    /// crop's size in pixels at scale 2.
    pub(crate) const PICTURES: [(&str, (f32, f32), [u32; 2]); 7] = [
        ("1-local", (980., 640.), [1008, 1058]),
        ("2-long", (980., 640.), [1008, 1144]),
        ("3-end", (980., 640.), [1008, 1144]),
        ("4-cancelled", (1280., 800.), [1008, 1114]),
        ("5-paired", (980., 640.), [1008, 596]),
        ("6-targeted", (980., 640.), [1008, 596]),
        ("7-small", (980., 640.), [1008, 706]),
    ];

    /// The SHA-256 of each reference picture, so a comparison runs against exactly
    /// those files. The pictures aren't in this repository.
    const APPROVED: [(&str, &str); 7] = [
        (
            "1-local",
            "6c596963f5f8df28415456044c95ba6355611c79fac3af8c07258d5746827563",
        ),
        (
            "2-long",
            "de8ed9a9d64e30851b4ac066c3fa49dd94dd8482381edfde16f8dfdf04d9bc02",
        ),
        (
            "3-end",
            "87a32028e4320983b436318827a851991125ccfe6e80c53a6ef87b70a5152b28",
        ),
        (
            "4-cancelled",
            "a35931923619c8b6f6655e0eafa299b2b8937cd634f80cb2ac3b0a0efe8f9ae1",
        ),
        (
            "5-paired",
            "0894dec85ab35b374b51c346a4d04a71807807cc40242f7b719cd3a6b7265758",
        ),
        (
            "6-targeted",
            "8b428a0487988f27ff251784328fee21c8b6a880284bf77fbb2852a962fd057b",
        ),
        (
            "7-small",
            "1ebb62a2ef9ad4620b9e6a63977922d91124afa3fb4e714347f1df3f24e95d50",
        ),
    ];

    /// One wheel move of 750 points down the list, at (520, 360) in the window, 0.3
    /// s in, and the end pictured at 1 s, as frames at 60 a second.
    pub(crate) const WHEEL: (usize, [f32; 3], usize) = (18, [520., 360., -750.], 60);

    /// The window size of the reference picture of `state`.
    pub(crate) fn picture_size(state: &str) -> (f32, f32) {
        PICTURES
            .iter()
            .find(|(name, _, _)| *name == state)
            .map(|(_, size, _)| *size)
            .unwrap_or_else(|| panic!("{state} is an approved picture"))
    }

    /// The state `state`, drawn by this view from the sample example words in a
    /// window of the reference picture's size at `scale`. The long list's end is
    /// reached by replaying the recorded wheel move through real scrolling, never
    /// by turning Approve on. The dialog's answers only record their presses.
    pub(crate) fn approved(state: &str, scale: f32) -> Runtime<App> {
        let mut rt = window_at_scale(picture_size(state), scale);
        asked(&mut rt);
        let mut standing = standing();
        standing.cancelled = state == "4-cancelled";
        show_in_place(&mut rt, picture(state), standing);
        if state == "3-end" {
            let (at, [x, y, dy], frames) = WHEEL;
            rt.set_wheel_glide(true);
            for frame in 0..frames {
                if frame == at {
                    rt.wheel(x, y, dy);
                }
                step(&mut rt, 1. / 60.);
            }
        } else {
            steps(&mut rt, 6);
        }
        rt
    }

    /// Every word the open review draws under a key of its own, by key, in
    /// the order drawn: its title, source, check code, clock, sections and
    /// entries, the cancelled line, the guide and the hint beside Approve.
    pub(crate) fn words(rt: &Runtime<App>) -> Vec<(String, String)> {
        rt.elements()
            .into_iter()
            .filter(|element| !element.exiting && !element.inert)
            .filter_map(|element| {
                let key = element.key.filter(|key| key.starts_with("review-"))?;
                Some((key, element.text?))
            })
            .collect()
    }

    /// Pictures of one window at `scale`. A window keeps one: a new
    /// renderer lacks the glyphs Rune already uploaded for the window, and
    /// would draw its text blank.
    struct Camera {
        pictures: crate::screen_tests::gpu::Pictures,
        width: u32,
        scale: u32,
    }

    impl Camera {
        fn new(size: (f32, f32), scale: u32) -> Self {
            let (width, height) = (size.0 as u32 * scale, size.1 as u32 * scale);
            Self {
                pictures: crate::screen_tests::gpu::Pictures::sized(width, height),
                width,
                scale,
            }
        }

        /// The dialog, from six points outside its head's left, top and
        /// right to six points under its foot, rounded out to whole points.
        fn dialog(&mut self, rt: &mut Runtime<App>) -> image::RgbImage {
            let head = rect_of(rt, crate::dialog::HEAD).unwrap();
            let foot = rect_of(rt, crate::dialog::FOOT).unwrap();
            let left = (head[0] - 6.).floor() as u32;
            let top = (head[1] - 6.).floor() as u32;
            let right = (head[0] + head[2] + 6.).ceil() as u32;
            let bottom = (foot[1] + foot[3] + 6.).ceil() as u32;
            let (width, scale) = (self.width, self.scale);
            let rgba = self.pictures.capture(rt);
            image::RgbImage::from_fn((right - left) * scale, (bottom - top) * scale, |x, y| {
                let at = (((top * scale + y) * width + left * scale + x) * 4) as usize;
                image::Rgb([rgba[at], rgba[at + 1], rgba[at + 2]])
            })
        }

        /// Writes the dialog where the picture checker reads an app capture:
        /// `<out>/<board>/<state>.png` with its frame beside it.
        fn save(&mut self, rt: &mut Runtime<App>, out: &str, board: &str, state: &str) {
            let picture = self.dialog(rt);
            let folder = std::path::Path::new(out).join(board);
            std::fs::create_dir_all(&folder).unwrap();
            picture.save(folder.join(format!("{state}.png"))).unwrap();
            let frame = json!({
                "board": board,
                "state": state,
                "width": picture.width() / self.scale,
                "height": picture.height() / self.scale,
                "scale": self.scale,
                "boxes": [],
            });
            std::fs::write(folder.join(format!("{state}.json")), frame.to_string()).unwrap();
        }
    }

    /// Where to put pictures of reviews drawn from verified contents, for
    /// looking at, with the camera for a window of `size`: only when
    /// `REVIEW_PICTURES_OUT` names a folder. They check nothing.
    fn looking(size: (f32, f32)) -> Option<(String, Camera)> {
        let out = std::env::var("REVIEW_PICTURES_OUT").ok()?;
        Some((out, Camera::new(size, 1)))
    }

    fn picture_to(rt: &mut Runtime<App>, looking: &mut Option<(String, Camera)>, name: &str) {
        if let Some((out, camera)) = looking {
            camera.save(rt, out, "verified", name);
        }
    }

    /// The seven reference states, drawn by this view from the sample example words
    /// at the reference pictures' sizes. With `REVIEW_PICTURES_OUT` set, each crop
    /// is written there for the picture checker (`crates/design-check`) to compare
    /// with the reference pictures. With `REVIEW_PICTURES_REFERENCE` naming the
    /// folder of reference pictures, each crop's decoded pixels are compared with
    /// its reference picture, exactly: not one may differ.
    #[test]
    fn the_seven_states_draw_at_the_reference_sizes() {
        use sha2::{Digest as _, Sha256};
        let out = std::env::var("REVIEW_PICTURES_OUT").ok();
        let reference = std::env::var("REVIEW_PICTURES_REFERENCE").ok();
        for ((state, size, pixels), (approved_state, sha256)) in PICTURES.into_iter().zip(APPROVED)
        {
            assert_eq!(state, approved_state);
            let mut rt = approved(state, 2.);
            let unread = state == "2-long";
            assert_eq!(approve(&rt), (!unread, unread), "{state}");
            let mut camera = Camera::new(size, 2);
            let picture = camera.dialog(&mut rt);
            assert_eq!([picture.width(), picture.height()], pixels, "{state}");
            if let Some(out) = &out {
                camera.save(&mut rt, out, "full-review", state);
            }
            if let Some(folder) = &reference {
                let path = std::path::Path::new(folder).join(format!("{state}.png"));
                let bytes = std::fs::read(&path).unwrap();
                assert_eq!(hex::encode(Sha256::digest(&bytes)), sha256, "{state}");
                let approved = image::load_from_memory(&bytes).unwrap().into_rgb8();
                assert_eq!(approved.dimensions(), picture.dimensions(), "{state}");
                let changed = approved
                    .pixels()
                    .zip(picture.pixels())
                    .filter(|(a, b)| a != b)
                    .count();
                println!(
                    "{state}: {}x{} pixels, {changed} changed",
                    picture.width(),
                    picture.height()
                );
                assert_eq!(changed, 0, "{state}");
            }
        }
    }

    /// Three synthetic Mail reviews, read from the JSON file that
    /// `REVIEW_LAYOUT_EXAMPLES` names: one mailbox with a unique name and a
    /// long address, several mailboxes, and 64. Each comes with its
    /// canonical bytes, digest and check code, and the mailboxes that were
    /// chosen. Each is verified and drawn: every chosen name and address
    /// shows whole, at three window sizes in both themes, and End reads the
    /// list. The file is kept outside the repository, so this runs by hand;
    /// its checksum pins the exact file. With `REVIEW_PICTURES_OUT` set, each
    /// review at 980 by 640 is pictured there, at its top and its end.
    #[test]
    #[ignore = "reads the Mail review examples named by REVIEW_LAYOUT_EXAMPLES"]
    fn the_rehearsals_mail_reviews_show_every_name_and_address_whole() {
        use sha2::{Digest as _, Sha256};
        let path = std::env::var("REVIEW_LAYOUT_EXAMPLES")
            .expect("REVIEW_LAYOUT_EXAMPLES names examples.json");
        let bytes = std::fs::read(path).unwrap();
        let out = std::env::var("REVIEW_PICTURES_OUT").ok();
        assert_eq!(
            hex::encode(Sha256::digest(&bytes)),
            "778959ecfe5d10ce5fdf687252ff7bebd70ef3fc84df17c1a3a05425a27cfbaf"
        );
        let cases: Value = serde_json::from_slice(&bytes).unwrap();
        let mut drawn = 0;
        for case in cases.as_array().unwrap() {
            let encoded = text(case, "canonical");
            let header: Value =
                serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded).unwrap()).unwrap();
            let facts = ReviewFacts::verify_paired(
                PEER,
                PairedReview {
                    encoded,
                    review_digest: text(case, "review_digest"),
                    request_id: text(&header, "request_id"),
                    expires_at_ms: header["expires_at_ms"].as_u64().unwrap(),
                    summary: text(&case["request"], "summary"),
                    asked_by: text(&header, "asked_by"),
                    opened_by: text(&header, "opened_by"),
                    computer_name: text(&header, "computer_name"),
                    scope: ReviewScope::Shared,
                    remaining_ms: 114_000,
                },
            )
            .unwrap();
            assert_eq!(facts.presentation().check_code(), text(case, "check_code"));
            let chosen: Vec<(&str, Option<&str>)> = case["selected"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|picks| picks["options"].as_array().unwrap())
                .map(|option| (text(option, "label"), option["detail"].as_str()))
                .collect();
            for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
                for dark in [false, true] {
                    let mut rt = opened(size, Card::verified(facts.presentation()));
                    if dark {
                        rt.update(|s, _| darken(s));
                        steps(&mut rt, 2);
                    }
                    let card = review(&rt).card.clone();
                    for (label, detail) in &chosen {
                        // A unique name has its address as the detail; a
                        // repeated name carries the address in its label.
                        let (at, place, entry) = card
                            .sections
                            .iter()
                            .enumerate()
                            .flat_map(|(at, section)| {
                                section
                                    .entries
                                    .iter()
                                    .enumerate()
                                    .map(move |(place, entry)| (at, place, entry))
                            })
                            .find(|(_, _, entry)| {
                                entry.label.contains(label)
                                    && detail.is_none_or(|detail| {
                                        entry.detail.as_deref() == Some(detail)
                                            || entry.label.contains(detail)
                                    })
                            })
                            .unwrap_or_else(|| panic!("{label} is listed"));
                        let key = entry_key(at, place);
                        whole(&rt, &format!("{key}-label"), &entry.label);
                        if let Some(detail) = &entry.detail {
                            whole(&rt, &format!("{key}-detail"), detail);
                        }
                    }
                    let mut pictured = out
                        .as_ref()
                        .filter(|_| size == (980., 640.))
                        .map(|out| (out, Camera::new(size, 1)));
                    let name =
                        format!("{}-{}", text(case, "name"), if dark { "dark-" } else { "" });
                    if let Some((out, camera)) = &mut pictured {
                        camera.save(&mut rt, out, "wrapped", &format!("{name}top"));
                    }
                    press_key(&mut rt, Key::End);
                    assert_eq!(approve(&rt), (true, false), "{size:?} dark: {dark}");
                    if let Some((out, camera)) = &mut pictured {
                        camera.save(&mut rt, out, "wrapped", &format!("{name}end"));
                    }
                    drawn += 1;
                }
            }
        }
        assert_eq!(drawn, 18);
    }
}
