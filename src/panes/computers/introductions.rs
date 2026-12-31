//! Computers that introduce each other, on the Computers page. A person's
//! computer can pair two others that are both paired with it, so that nobody
//! has to compare a code on each of them. This file draws the lines under the
//! list about pairs that aren't paired yet, with the button that pairs them,
//! and through which computer a row's computer was paired. It also keeps what
//! was last drawn of them. The words, and what a press may do, are core's
//! (`alfonso_core::panes::computers::introductions`); the service asks the
//! person to confirm.

use std::cell::RefCell;
use std::collections::HashMap;

use alfonso_core::panes::computers::{
    self as cards,
    introductions::{self as rules, Review, Row, Rows},
    pairing::UnderCode,
};
use alfonso_core::wire::computers::Candidate;
use rune::{El, Live, Tx, col, row, text};

use super::{actions, pairing};
use crate::holder::pane_key;
use crate::source::computer_actions as wire;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{META, S4, S6, S8, TEXT};
use crate::ui::{key_cap, pressable};

pub(super) mod scenes;

/// What each pane last drew, by its window. A pane can be drawn before
/// anything in it was pressed or picked, so this isn't part of its cursor.
pub(super) type Drawings = RefCell<HashMap<(WindowId, u64), Drawing>>;

/// What one pane last drew that a press must still find. A press acts only on
/// the words the person saw, and a key has no element that remembers them.
#[derive(Default)]
pub(super) struct Drawing {
    /// Show is there in place of the lines.
    folded: bool,
    /// Each line whose button takes a press, from top to bottom.
    reviews: Vec<Review>,
    lines: Showing,
    /// What stood under the code of the pairing with the computer named.
    code: Option<(String, UnderCode)>,
    under_code: Showing,
}

/// One state of what a press acts on, from the draw that brought it.
#[derive(Clone, Default)]
pub(super) struct Showing {
    /// Counts the changes. It is part of the element's key, and Rune gives a
    /// click's release only to a control at the path where it went down, so a
    /// click that began on one state never ends on another. 0 until the first
    /// change.
    pub(super) revision: u64,
    rect: Option<Live<[f32; 4]>>,
}

impl Showing {
    fn next(&self) -> Self {
        Self {
            revision: self.revision + 1,
            rect: Some(Live::new([0.; 4])),
        }
    }

    /// `el`, which shows this state.
    pub(super) fn on(&self, el: El) -> El {
        match &self.rect {
            Some(rect) => el.drawn_rect_into(rect),
            None => el,
        }
    }

    /// Whether this state has been on the screen. Rune can build a pane again
    /// to hand it a key before it paints the change.
    fn painted(&self) -> bool {
        self.rect.as_ref().is_some_and(|rect| {
            let [_, _, w, h] = rect.get();
            w > 0. && h > 0.
        })
    }
}

/// Changes what pane `pane` last drew and gives something of it.
fn drew<T>(s: &InWindow, pane: u64, change: impl FnOnce(&mut Drawing) -> T) -> T {
    let mut drawings = s.panes.computers.introductions.borrow_mut();
    drawings.retain(|(window, _), _| s.windows.has(*window));
    change(drawings.entry((s.id(), pane)).or_default())
}

/// What pane `pane` of `window` last drew.
fn drawn<T>(s: &App, window: WindowId, pane: u64, read: impl FnOnce(&Drawing) -> T) -> Option<T> {
    let drawings = s.panes.computers.introductions.borrow();
    drawings.get(&(window, pane)).map(read)
}

/// Keeps what stands under the code of the pairing with the computer `id`.
pub(super) fn drew_code(s: &InWindow, pane: u64, id: &str, under: &UnderCode) -> Showing {
    drew(s, pane, |drawing| {
        let now = (*under != UnderCode::default()).then(|| (id.to_owned(), under.clone()));
        if drawing.code != now {
            drawing.code = now;
            drawing.under_code = drawing.under_code.next();
        }
        drawing.under_code.clone()
    })
}

/// What the person saw under that code, for the key of "They match".
/// A changed note that hasn't been painted yet isn't the same as no note.
pub(super) fn drawn_code(s: &App, window: WindowId, pane: u64, id: &str) -> Option<UnderCode> {
    drawn(s, window, pane, |drawing| {
        if drawing.under_code.revision != 0 && !drawing.under_code.painted() {
            return None;
        }
        match &drawing.code {
            Some((computer, under)) => (computer == id).then(|| under.clone()),
            None => Some(UnderCode::default()),
        }
    })
    .flatten()
}

/// Under a computer's facts: the computer it was paired through.
pub(super) fn paired_through(s: &InWindow, id: &str) -> Option<El> {
    let held = &s.data.computers;
    let device = cards::details(held.inventory.as_ref(), id)?;
    let words = rules::paired_through(held, device)?;
    Some(
        text(words)
            .font(META)
            .color(s.palette.ink_3)
            .min_w(0.)
            .wrap_anywhere(),
    )
}

/// In the row of `computer`, which is no longer in the account: the computers
/// that were paired here through it.
pub(super) fn still_paired(s: &InWindow, computer: &Candidate) -> Option<El> {
    if computer.state != "unavailable" {
        return None;
    }
    let words = rules::still_paired(&s.data.computers, &computer.fingerprint, &computer.name)?;
    Some(pairing::strip_words(words, s.palette.ink_3))
}

fn show_key(pane: u64) -> String {
    format!("computers-{pane}-introductions-show")
}

/// The name a pair has in element keys and in the gate's log.
fn button_key(pane: u64, target: &str) -> String {
    format!("computers-{pane}-introduce-{target}")
}

/// The lines about pairs that aren't paired with each other, under the list of
/// computers.
pub(super) fn lines(s: &InWindow, pane: u64) -> Option<El> {
    let own = s.window().panes.computers.panes.get(&pane);
    let rows = rules::rows(&s.data.computers, own.is_some_and(|own| own.pairs_shown));
    let (folded, reviews) = match &rows {
        Rows::Folded(_) => (true, Vec::new()),
        Rows::Listed(rows) => {
            let reviews = rows.iter().filter_map(|row| row.review.clone());
            (false, reviews.collect())
        }
    };
    let showing = drew(s, pane, |drawing| {
        if (drawing.folded, &drawing.reviews) != (folded, &reviews) {
            drawing.folded = folded;
            drawing.reviews = reviews;
            drawing.lines = drawing.lines.next();
        }
        drawing.lines.clone()
    });
    let lines = match rows {
        Rows::Folded(words) => vec![folded_line(s, pane, words)],
        Rows::Listed(rows) if rows.is_empty() => return None,
        Rows::Listed(rows) => {
            // The key stands beside the first button, which it presses.
            let first = rows.iter().position(|row| row.button.is_some());
            rows.into_iter()
                .enumerate()
                .map(|(at, row)| pair_line(s, pane, row, first == Some(at)))
                .collect()
        }
    };
    let revision = showing.revision;
    Some(
        showing.on(col()
            .key(format!("computers-{pane}-introductions-{revision}"))
            .role("list")
            .label(rules::LINES)
            .w_full()
            .min_w(0.)
            .gap(S6)
            .pt(S4)
            .children(lines)),
    )
}

/// `words` with `controls` at their end, which go under them where the pane is
/// too narrow for both.
fn with_controls(s: &InWindow, words: String, controls: Option<El>) -> El {
    row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .center_y()
        .gap(S8)
        .child(
            text(words)
                .font(TEXT)
                .color(s.palette.ink_3)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
        .children(controls)
}

fn folded_line(s: &InWindow, pane: u64, words: String) -> El {
    let p = &s.palette;
    let spoken = format!("{}: {}", rules::SHOW, rules::LINES);
    let show = pressable(
        action::button(p, rules::SHOW, Weight::Plain, Size::Compact, true)
            .focus_on_press()
            .key(show_key(pane))
            .label(spoken),
        move |s, tx| show(s, pane, tx),
    );
    let controls = row()
        .center_y()
        .gap(S6)
        .child(show)
        .child(key_cap(rules::KEY, p));
    with_controls(s, words, Some(controls)).role("listitem")
}

fn pair_line(s: &InWindow, pane: u64, pair: Row, keyed: bool) -> El {
    let p = &s.palette;
    let review = pair.review;
    let controls = pair.button.map(|button| {
        let target = format!("{}/{}", pair.pair.left, pair.pair.right);
        let face = action::button(
            p,
            button.label,
            Weight::Plain,
            Size::Compact,
            review.is_some(),
        )
        .key(button_key(pane, &target))
        .label(button.spoken);
        let face = match review {
            Some(review) => pressable(face.focus_on_press(), move |s, tx| {
                introduce(s, pane, &review, tx);
            }),
            None => face,
        };
        row()
            .center_y()
            .gap(S6)
            .child(face)
            .children(keyed.then(|| key_cap(rules::KEY, p)))
            .child(text(rules::VERIFY).font(TEXT).color(p.ink_3).nowrap())
    });
    col()
        .role("listitem")
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(with_controls(s, pair.words, controls))
        .children(pair.way_out.map(|words| {
            pairing::quoting(s, &words, |words| {
                pairing::strip_words(words.to_owned(), p.ink_3)
            })
        }))
        .children(pair.failure.map(|reason| {
            let ink = p.write_failure(&reason);
            pairing::strip_words(reason, ink)
        }))
}

/// Shows every line in place of the sentence that counts them.
fn show(s: &mut App, pane: u64, tx: &mut Tx) {
    if tx.key_repeat() || crate::gate::strays(s, tx) {
        return;
    }
    // Counted, so that the second click of a double click doesn't press Pair
    // them, which can come up in the same place.
    actions::press_kind(s, "introductions-show", tx);
    let own = &mut s.windows.get_mut(tx.window_key()).panes.computers;
    own.panes.entry(pane).or_default().pairs_shown = true;
    tx.instant();
    crate::ui::focus(tx, pane_key(pane));
}

/// A press on Pair them, or its key, for the line `review` was drawn with.
fn introduce(s: &mut App, pane: u64, review: &Review, tx: &mut Tx) {
    if tx.key_repeat() || crate::gate::strays(s, tx) {
        return;
    }
    let control = format!("introduce-{}", review.operation().target);
    wire::introduce(s, review, &control, tx);
    tx.instant();
    // The button takes no focus while its request is on its way.
    crate::ui::focus(tx, pane_key(pane));
}

/// The keys of the controls that Tab steps through, in reading order.
pub(super) fn controls(s: &App, window: WindowId, pane: u64) -> Vec<String> {
    drawn(s, window, pane, |drawing| {
        if drawing.folded {
            return vec![show_key(pane)];
        }
        let targets = drawing
            .reviews
            .iter()
            .map(|review| review.operation().target);
        targets.map(|target| button_key(pane, &target)).collect()
    })
    .unwrap_or_default()
}

/// The pane key that presses the control it is shown beside. While that hasn't
/// been on the screen, the key brings it there and presses nothing.
pub(super) fn key(s: &mut App, pane: u64, key: &str, tx: &mut Tx) -> bool {
    if key != rules::KEY {
        return false;
    }
    let window = s.windows.id_of(tx.window_key());
    let shown = drawn(s, window, pane, |drawing| {
        let painted = drawing.lines.painted();
        (painted, drawing.folded, drawing.reviews.first().cloned())
    });
    let Some((painted, folded, first)) = shown else {
        return false;
    };
    match first {
        None if !folded => return false,
        _ if !painted => {
            let first = controls(s, window, pane).into_iter().next();
            if let Some(first) = first {
                tx.scroll_into_view_in(format!("computers-{pane}"), first);
            }
        }
        Some(review) => introduce(s, pane, &review, tx),
        None => show(s, pane, tx),
    }
    true
}
