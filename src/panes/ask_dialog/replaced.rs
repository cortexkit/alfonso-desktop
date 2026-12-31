//! An open approval whose card a newer one replaces.
//!
//! The rules are core's (`alfonso_core::panes::ask_dialog::approval::replaced`):
//! how long the page of a withdrawn card waits, which card takes its place,
//! and what the line over that card says. This file asks them at every poll
//! and puts the new card's page where the old one was. That page is a new
//! opening, made as if the person had just opened the card, so nothing they
//! picked, typed or half pressed on the old card can reach it.

use std::cell::{Cell, RefCell};
use std::time::Instant;

use alfonso_core::gate::DWELL;
use alfonso_core::panes::ask_dialog::approval::replaced::{self as rules, Answer, Next, WAIT};
use alfonso_core::panes::ask_dialog::approval::sheet::KeptFoot;
use rune::{LiveRegion, Tx, WakeKey};

use super::approval_view::{SECRET_FIELD, access, permission};
use super::{Dialog, Opened, SURFACE, waiting_dialog, waiting_key};
use crate::dialog::one_holder::Held;
use crate::shared_clock;
use crate::shown::Shown;
use crate::state::{App, Which, WindowId};

/// The first of the keys a window's wake for a waiting page is asked under,
/// one for each window by its number. Rune keeps one wake for each key.
const WAKES: u64 = 0x5245_504c_0000_0000;

/// The key of the line over a card that took another one's place.
pub(crate) const LINE: &str = "approval-replaced";

/// How an open page stands towards a card that takes its own one's place.
#[derive(Default)]
pub(super) struct Change {
    /// Where the person's answer to the open card stands. The app keeps
    /// [`Answer::OnItsWay`] here until a reply says more.
    pub(super) answer: Answer,
    left: Option<Left>,
    came: Option<Came>,
    /// How many cards this page has gone over from. Each has its own place
    /// among the window's elements, so a press or a scroll that began on one
    /// never goes on in the next.
    turn: u32,
    /// The answers as each kind of card last drew them, for the page of a
    /// withdrawn card to keep. A draw has the app only to read, so it keeps
    /// them behind cells.
    pub(super) foot: RefCell<KeptFoot>,
    pub(super) rows: RefCell<permission::KeptRows>,
    pub(super) choices: RefCell<Vec<access::Choice>>,
}

/// The page's card was withdrawn.
struct Left {
    since: Instant,
    /// The page waits quietly. Off once it says that the request is over.
    waits: bool,
    /// When on the window's clock the wait ends, once a wake was asked for.
    due: Cell<Option<f64>>,
}

/// The page's card took another one's place.
struct Came {
    at: Instant,
    /// The line over the card, until the person presses something.
    line: Option<&'static str>,
    /// The window hasn't yet put the keyboard where a new page has it.
    fresh: bool,
}

impl Change {
    /// Whether the page's card was withdrawn a moment ago: the page then
    /// stays as it is, takes no answer and says nothing.
    pub(super) fn waits(&self) -> bool {
        self.left.as_ref().is_some_and(|left| left.waits)
    }

    /// Whether the person gave the page's card no answer whose fate is open.
    pub(super) fn unanswered(&self) -> bool {
        matches!(self.answer, Answer::None | Answer::TooLate)
    }

    pub(super) fn line(&self) -> Option<&'static str> {
        self.came.as_ref()?.line
    }

    /// The key of everything the page shows of its card.
    pub(super) fn content_key(&self) -> String {
        match self.turn {
            0 => "approval-dialog".to_owned(),
            turn => format!("approval-dialog-{turn}"),
        }
    }
}

impl Opened {
    /// An answer to the open approval goes out.
    pub(super) fn answer_starts(&mut self) {
        self.approval_check_refusal = None;
        self.settings_sent = None;
        self.exchange.start(true);
        self.change.answer = Answer::OnItsWay;
    }

    pub(super) fn answer_label(&self) -> Option<(u64, String)> {
        let (row, round) = self.approval_sending?;
        let card = self.approval_card.borrow();
        let label =
            if let Some(command) = card.as_ref().and_then(|card| card.sandbox_escape.as_ref()) {
                command.choices().get(row)?.label()
            } else {
                &self.taken.options.get(row)?.label
            };
        Some((round, label.to_owned()))
    }
}

/// The page open in `window`: the one `at` places from the bottom of those
/// another dialog covers, or with none the one on top.
fn page(s: &App, window: WindowId, at: Option<usize>) -> Option<&Opened> {
    let state = s.windows.get(window);
    let dialog = match at {
        Some(at) => &state.covered_dialogs.get(at)?.0,
        None => state.dialog.as_ref()?,
    };
    match dialog {
        Dialog::Ask(opened) if opened.is_approval() && opened.closed.is_none() => Some(opened),
        _ => None,
    }
}

fn page_mut(s: &mut App, window: WindowId, at: Option<usize>) -> Option<&mut Opened> {
    let state = s.windows.get_mut(window);
    let dialog = match at {
        Some(at) => &mut state.covered_dialogs.get_mut(at)?.0,
        None => state.dialog.as_mut()?,
    };
    match dialog {
        Dialog::Ask(opened) => Some(opened),
        _ => None,
    }
}

fn places(s: &App, window: WindowId) -> impl Iterator<Item = Option<usize>> + use<> {
    let covered = Shown::peek(&s.windows.get(window).covered_dialogs).len();
    (0..covered).map(Some).chain([None])
}

/// Where the person's answer to the card open in `window` stands.
fn answer(s: &App, window: WindowId, opened: &Opened) -> Answer {
    let on_its_way = opened.exchange.sending && !opened.exchange.sending_question
        || opened.approval_recheck.is_some()
        || s.panes.ask_dialog.command_checks.contains_key(&opened.id);
    if on_its_way {
        return Answer::OnItsWay;
    }
    // A permission's answer is sent and followed by code of its own
    // (`approval_view::permission`), which closes the page once the card has
    // gone.
    if permission::answering(s, window, opened) {
        return Answer::Unsure;
    }
    match opened.change.answer {
        // It ended without a word that anybody could act on.
        Answer::OnItsWay => Answer::Unsure,
        answer => answer,
    }
}

/// Looks at every open approval: a page whose card was withdrawn starts or
/// ends its quiet wait, and a page whose card was replaced goes over to the
/// new one. Returns whether anything changed to draw.
pub(super) fn settle(s: &mut App) -> bool {
    let mut changed = false;
    for window in s.windows.ids() {
        for at in places(s, window) {
            changed |= settle_page(s, window, at);
        }
    }
    changed
}

fn settle_page(s: &mut App, window: WindowId, at: Option<usize>) -> bool {
    let Some(opened) = page(s, window, at) else {
        return false;
    };
    let now = crate::gate::now(s);
    let mut next = rules::next(
        &rules::Page {
            id: &opened.id,
            computer: opened.card_computer(),
            answer: answer(s, window, opened),
            since: opened.change.left.as_ref().map(|left| left.since),
            told: opened.exchange.over.is_some(),
        },
        &s.data.approvals,
        now,
    );
    if let Next::Goes(id) = &next {
        if take_over(s, window, at, id, now) {
            return true;
        }
        next = Next::Over;
    }
    let Some(opened) = page(s, window, at) else {
        return false;
    };
    let waits = match next {
        Next::Listed if opened.change.left.is_none() => return false,
        Next::Listed => {
            if let Some(opened) = page_mut(s, window, at) {
                opened.change.left = None;
            }
            return true;
        }
        Next::Waits(_) => true,
        Next::Over | Next::Goes(_) => false,
    };
    if opened.change.waits() == waits {
        return false;
    }
    if let Some(opened) = page_mut(s, window, at) {
        opened
            .change
            .left
            .get_or_insert_with(|| Left {
                since: now,
                waits,
                due: Cell::new(None),
            })
            .waits = waits;
    }
    true
}

/// Puts the page of card `id` where the one at `at` in `window` is. Not while
/// any window shows that card already: a card is open in one window only, so
/// this page then says that its own request is over.
fn take_over(s: &mut App, window: WindowId, at: Option<usize>, id: &str, now: Instant) -> bool {
    let Some(key) = s
        .model
        .asks
        .iter()
        .find(|ask| ask.id == id)
        .and_then(|ask| waiting_key(s, ask))
    else {
        return false;
    };
    let held = Held::Ask(key.clone());
    if s.windows
        .ids()
        .into_iter()
        .any(|window| s.window_holds(&held, window))
    {
        return false;
    }
    let Some(opened) = page(s, window, at) else {
        return false;
    };
    let line = rules::line(answer(s, window, opened), opened.change.line());
    let (old, turn) = (opened.id.clone(), opened.change.turn + 1);
    let revision = opened.approval_revision.get() + 1;
    let Some(Dialog::Ask(mut fresh)) = waiting_dialog(s, id, Some(key), false) else {
        return false;
    };
    fresh.approval_revision.set(revision);
    fresh.change.turn = turn;
    fresh.change.came = Some(Came {
        at: now,
        line: Some(line),
        fresh: true,
    });
    s.panes.ask_dialog.forget(&mut s.drafts, &old);
    s.replace_ask(window, at, Dialog::Ask(fresh));
    true
}

/// What only the window `tx` runs in can do for its pages: the keyboard goes
/// where a newly opened card has it and a screen reader hears the line, and
/// the window draws once more when a quiet wait ends, as nothing else may
/// have it draw then.
pub(super) fn shown(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let came = page(s, window, None).and_then(|opened| {
        let came = opened.change.came.as_ref().filter(|came| came.fresh)?;
        Some((came.line, opened.secret.is_some()))
    });
    if let Some((line, secret)) = came {
        if let Some(came) = page_mut(s, window, None).and_then(|opened| opened.change.came.as_mut())
        {
            came.fresh = false;
        }
        tx.instant();
        crate::ui::focus(tx, if secret { SECRET_FIELD } else { SURFACE });
        if let Some(line) = line {
            tx.announce(line, LiveRegion::Polite);
        }
    }
    let now = crate::gate::now(s);
    // The card's page takes its time along when it moves to another window.
    let clock = shared_clock::now(s, tx);
    let due = places(s, window)
        .filter_map(|at| page(s, window, at)?.change.left.as_ref())
        .filter(|left| left.waits)
        .map(
            |left| match left.due.get().filter(|due| *due > clock.seconds()) {
                Some(due) => due,
                None => {
                    let rest = (left.since + WAIT).saturating_duration_since(now);
                    let due = clock.seconds() + rest.as_secs_f64() + 0.02;
                    left.due.set(Some(due));
                    due
                }
            },
        )
        .min_by(f64::total_cmp);
    if let Some(due) = due {
        tx.wake_at_key(
            WakeKey::new(WAKES + s.windows.number(window)),
            clock.wake(due),
        );
    }
}

/// Whether the card on top in `which` took another one's place so recently
/// that a press can't have been meant for it.
pub(super) fn settling(s: &App, which: impl Which) -> bool {
    page(s, s.windows.id_of(which), None)
        .and_then(|opened| opened.change.came.as_ref())
        .is_some_and(|came| crate::gate::now(s) < came.at + DWELL)
}

/// The person pressed something on the card on top in `which`: they have seen
/// that it changed, so the line over it goes.
pub(super) fn pressed(s: &mut App, which: impl Which) {
    let window = s.windows.id_of(which);
    // Looked at first: a write builds the dialog again.
    if page(s, window, None).is_some_and(|opened| opened.change.line().is_some())
        && let Some(came) = page_mut(s, window, None).and_then(|opened| opened.change.came.as_mut())
    {
        came.line = None;
    }
}
