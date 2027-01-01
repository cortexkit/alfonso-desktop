//! Whether the person has had the whole of the approval card open in a window
//! in sight there. An answer that allows something waits for it, whichever
//! way it is given: the card's rows stand quiet, and the window's input gate
//! refuses the answer. An answer that allows nothing never waits.
//!
//! What counts is where the card is scrolled to, as Rune reports it with each
//! layout, never a guess from how long the card is. A card that fits needs
//! nothing. Once its end was in sight, a smaller window or scrolling back up
//! takes nothing back; another card, a new round of it or anything else it
//! says now starts afresh. A text the card shows in a box of its own, such as
//! the email it sends, has an end of its own, which counts as well.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use alfonso_core::gate::Operation;
use alfonso_core::model::Ask;
use alfonso_core::panes::ask_dialog::approval::sight::{Below, READ_FIRST, SLACK, below};
use alfonso_core::panes::lasting::Block;
use alfonso_core::vault_access_view::DECLINE;
use alfonso_core::wire::consent::{Card, sandbox_escape};
use rune::{Color, El, ScrollPos, Tx, col, row};

use super::approval_view::{CARD, preview::BOX};
use super::{Dialog, Opened, SURFACE, lasting, preview};
use crate::icons;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::icon;
use crate::ui::scale::{CONTROL_SMALL, LABEL, RADIUS_CONTROL, S4, S8};

/// The button at the lower edge of the card, while more of it follows.
pub(super) const MORE: &str = "approval-more";
/// The same at the lower edge of the text a card shows in its own box.
pub(super) const MORE_TEXT: &str = "approval-more-text";
/// What scrolls on a card: the card itself, and the text it shows in a box.
#[cfg(test)]
pub(crate) const SCROLLERS: [&str; 2] = [CARD, BOX];
/// The height of the fade the button lies over, and of its lower part, which
/// hides what is under it.
const FADE: f32 = 40.;
const HIDDEN: f32 = 22.;
/// The button's place in the Tab order: just before the card's answers while
/// they wait for it, and otherwise after all the card holds.
const TAB: i32 = 97;
const LAST_TAB: i32 = super::approval_view::DETAILS_TAB + 6;
/// The height of a line of a card's command.
pub(super) const COMMAND_LINE: f32 = 20.;

/// What the open card says, as one drawing of it does.
#[derive(Clone, PartialEq)]
struct Content {
    /// The window's number, which no later window takes.
    window: u64,
    card: Option<Card>,
    /// What an approval asks whose card the app holds no record of.
    ask: Option<Ask>,
    /// The text opened for the card.
    text: Option<String>,
    /// What the card's ticks sign, in the words under them.
    signs: Vec<String>,
    /// The settings disclosures open below their plain-language rows.
    exact_settings: Vec<usize>,
}

/// A part of the card that scrolls on its own.
#[derive(Default)]
struct Part {
    /// How much of it is below its edge and how high it is, as last laid out.
    left: Cell<Option<f32>>,
    page: Cell<f32>,
    /// Its end was in sight once.
    whole: Cell<bool>,
}

/// How far the person has come with one [`Content`].
struct Reading {
    content: Content,
    card: Part,
    text: Part,
    /// How much of the card stands after the last line of its command.
    after: Cell<Option<f32>>,
    /// What the dialog shows of all this. A layout only measures: what it finds
    /// is shown from the next poll on, which has the dialog drawn again, so
    /// that two drawings between polls are the same.
    shown: Cell<Face>,
}

/// All that a drawing takes from a [`Reading`]: only a change of it has the
/// dialog drawn again. Before the first layout it is that of a card that fits,
/// so such a card is not drawn twice; the gate takes no answer until then.
#[derive(Clone, Copy, Default, PartialEq)]
struct Face {
    card: Option<Below>,
    text: Option<Below>,
    waits: bool,
}

impl Reading {
    fn has_text(&self) -> bool {
        self.content.text.is_some()
    }

    fn whole(&self) -> bool {
        self.card.whole.get() && (!self.has_text() || self.text.whole.get())
    }

    /// Whether each part was laid out since the content is what it is.
    fn measured(&self) -> bool {
        self.card.left.get().is_some() && (!self.has_text() || self.text.left.get().is_some())
    }

    fn face(&self) -> Face {
        let left = |part: &Part| part.left.get().unwrap_or(0.);
        // The button's fade hides some lines above the edge. They count with
        // those below it.
        let after = self.after.get().map(|after| after - HIDDEN);
        Face {
            card: below(left(&self.card), after, COMMAND_LINE),
            text: below(left(&self.text), None, COMMAND_LINE).filter(|_| self.has_text()),
            waits: self.measured() && !self.whole(),
        }
    }
}

/// What an opening of the dialog keeps of the person's reading. A draw has the
/// app only to read, so all of it is behind cells.
#[derive(Default)]
pub(crate) struct Sight {
    reading: RefCell<Option<Rc<Reading>>>,
    /// The content whose end was in sight last. It needs no second reading
    /// when it comes back, as an email's text does with its window.
    read: RefCell<Option<Content>>,
    /// The answers the last drawing kept quiet until the card is read.
    waiting: RefCell<Vec<usize>>,
    /// Something the dialog draws of this changed since it was drawn.
    news: Rc<Cell<bool>>,
}

/// Which of the card's parts scrolls.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Scrolled {
    Card,
    Text,
}

impl Sight {
    /// The dialog is being drawn with `card` and the text `text` in the
    /// window numbered `window`. Anything the card didn't say before starts a
    /// new reading.
    fn follow(&self, content: Content) {
        self.waiting.borrow_mut().clear();
        let held = self.reading.borrow().clone();
        if let Some(held) = &held {
            if held.content == content {
                held.after.set(None);
                return;
            }
            if held.whole() {
                *self.read.borrow_mut() = Some(held.content.clone());
            }
        }
        let known = self.read.borrow().as_ref() == Some(&content);
        let part = || Part {
            whole: Cell::new(known),
            ..Part::default()
        };
        *self.reading.borrow_mut() = Some(Rc::new(Reading {
            content,
            card: part(),
            text: part(),
            after: Cell::new(None),
            shown: Cell::default(),
        }));
    }

    /// `after` points of the card stand after the last line of its command.
    pub(super) fn command_ends(&self, after: f32) {
        if let Some(reading) = &*self.reading.borrow() {
            reading.after.set(Some(after));
        }
    }

    /// `more` points of something else, such as the answers of a low window,
    /// scroll below the card's own words.
    pub(super) fn then(&self, more: f32) {
        if let Some(reading) = &*self.reading.borrow() {
            reading
                .after
                .set(reading.after.get().map(|after| after + more));
        }
    }

    /// Whether the answers that allow something are drawn as waiting for the
    /// rest of the card.
    pub(crate) fn waits(&self) -> bool {
        let reading = self.reading.borrow();
        reading
            .as_ref()
            .is_some_and(|reading| reading.shown.get().waits)
    }

    /// The answer at row `index` is drawn as one that waits for the rest of
    /// the card.
    pub(super) fn waits_at(&self, index: usize) {
        self.waiting.borrow_mut().push(index);
    }

    /// Has `scroller` report how much of `part` is below its edge.
    pub(super) fn watch(&self, s: &App, scroller: El, part: Scrolled) -> El {
        let Some(reading) = self.reading.borrow().clone() else {
            return scroller;
        };
        let news = self.news.clone();
        let wake = s.poll_waker();
        // The fade and its button sit over the scroller. Leave the same
        // space when Tab brings an answer into view as when paging through it.
        let scroller = scroller.scroll_margin(FADE);
        scroller.on_scroll_offset(move |at: ScrollPos| {
            // A part with no height shows nothing of the card.
            if at.viewport[1] <= 0. {
                return;
            }
            let own = match part {
                Scrolled::Card => &reading.card,
                Scrolled::Text => &reading.text,
            };
            let left = (at.max[1] - at.offset[1]).max(0.);
            own.left.set(Some(left));
            own.page.set(at.viewport[1]);
            if left <= SLACK {
                own.whole.set(true);
            }
            if reading.shown.get() != reading.face()
                && !news.replace(true)
                && let Some(wake) = &wake
            {
                wake();
            }
        })
    }

    /// The button over the lower edge of `part`, over a fade into the ground
    /// it stands on; none at the end. It lies over what scrolls, `bottom`
    /// points above the lower edge of the element it is put in, and takes no
    /// room.
    pub(super) fn edge(&self, s: &App, part: Scrolled, ground: Color, bottom: f32) -> Option<El> {
        let face = self.reading.borrow().as_ref()?.shown.get();
        let (follows, key, scope) = match part {
            Scrolled::Card => (face.card, MORE, CARD),
            Scrolled::Text => (face.text, MORE_TEXT, BOX),
        };
        let waited_for = face.waits && !self.waiting.borrow().is_empty();
        let words = follows?.words(waited_for);
        let p = &s.palette;
        let line = row()
            .key(key)
            .role("button")
            .label(words.clone())
            .focusable(true)
            .keyboard_focus_only()
            .tab_index(if waited_for { TAB } else { LAST_TAB })
            .cursor(rune::Cursor::Pointer)
            .center_y()
            .gap(S4)
            .px(S8)
            .h(CONTROL_SMALL)
            .radius(RADIUS_CONTROL)
            .hover(p.sheet_3)
            .child(rune::text(words).font(LABEL).color(p.ink_2).nowrap())
            .child(icon(&icons::CHEVRON_DOWN, 13., p.ink_3))
            .wheel_scrolls(scope);
        let line = crate::ui::pressable(line, move |s: &mut App, tx: &mut Tx| {
            let which = s.windows.id_of(tx.window_key());
            if let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog {
                opened.sight.page(part, tx);
            }
        });
        Some(
            col()
                .pin(Some(0.), None, Some(0.), Some(bottom))
                .paint_order(1)
                .h(FADE)
                .items_center()
                .justify_end()
                .linear_gradient(
                    std::f32::consts::PI,
                    [
                        (0., ground.alpha(0.)),
                        // Whole behind the button's words.
                        (1. - HIDDEN / FADE, ground),
                        (1., ground),
                    ],
                )
                .child(line),
        )
    }

    /// Scrolls `part` on by one page, the last time to its end. The lines
    /// under the fade come first on the next page.
    fn page(&self, part: Scrolled, tx: &mut Tx) {
        let Some(reading) = self.reading.borrow().clone() else {
            return;
        };
        let (own, scope) = match part {
            Scrolled::Card => (&reading.card, CARD),
            Scrolled::Text => (&reading.text, BOX),
        };
        let page = own.page.get();
        let step = (page - FADE - COMMAND_LINE).max(page / 2.);
        if own.left.get().is_some_and(|left| left <= step + SLACK) {
            tx.scroll_to_bottom_instant(scope);
            // The button goes, and the keyboard doesn't go with it.
            if matches!(tx.focused(), Some(MORE | MORE_TEXT)) {
                crate::ui::focus(tx, SURFACE);
            }
        } else {
            tx.scroll_by(scope, 0., step);
        }
    }

    /// Shows what the layouts since the last poll measured. Whether anything
    /// the dialog draws changed.
    fn publish(&self) -> bool {
        if !self.news.replace(false) {
            return false;
        }
        let reading = self.reading.borrow();
        reading.as_ref().is_some_and(|reading| {
            let face = reading.face();
            reading.shown.replace(face) != face
        })
    }

    /// Scrolls on what still has to be read: the card first, then its text.
    fn on(&self, tx: &mut Tx) {
        let Some(reading) = self.reading.borrow().clone() else {
            return;
        };
        if !reading.card.whole.get() {
            self.page(Scrolled::Card, tx);
        } else if reading.has_text() && !reading.text.whole.get() {
            self.page(Scrolled::Text, tx);
        }
    }
}

/// The dialog is being drawn: `opened` shows `card` in this window.
pub(super) fn follow(s: &InWindow, opened: &Opened, card: Option<&Card>) {
    let window = s.windows.number(s.id());
    let content = content(s, s.id(), opened, card, window);
    opened.sight.follow(content);
}

fn content(s: &App, which: WindowId, opened: &Opened, card: Option<&Card>, window: u64) -> Content {
    use alfonso_core::panes::ask_dialog::approval::preview::Shown;
    let text = card.and_then(|card| match preview::shown(s, which, opened, card)? {
        Shown::Text(text) => Some(text.text().to_owned()),
        _ => None,
    });
    let signs = lasting::held(s, opened).and_then(|held| match held.shown.signs.block()? {
        Block::Said { lines, .. } => {
            Some(lines.iter().map(|line| line.words().to_owned()).collect())
        }
        _ => None,
    });
    Content {
        window,
        card: card.cloned(),
        ask: card.is_none().then(|| opened.taken.clone()),
        text,
        signs: signs.unwrap_or_default(),
        exact_settings: opened
            .approval_folds
            .exact_settings
            .iter()
            .copied()
            .collect(),
    }
}

/// Whether the end of the card open in `opened`, as the app holds that card
/// now, was in sight in the window `which`. Not before a frame there laid the
/// card out.
pub(super) fn whole(s: &App, which: WindowId, opened: &Opened) -> bool {
    let reading = opened.sight.reading.borrow();
    let Some(reading) = &*reading else {
        return false;
    };
    let listed = s.data.approvals.cards.get(&opened.id);
    let held = opened.approval_card.borrow();
    let now = content(
        s,
        which,
        opened,
        listed.or(held.as_ref()),
        s.windows.number(which),
    );
    reading.measured() && reading.whole() && reading.content == now
}

/// For a test with a window that nothing draws: as if the person had read the
/// card open in `which` to its end.
#[cfg(test)]
pub(crate) fn read_in(s: &App, which: WindowId) {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        panic!("no card is open in that window");
    };
    let card = s.data.approvals.cards.get(&opened.id);
    let content = content(s, which, opened, card, s.windows.number(which));
    opened.sight.follow(content);
    if let Some(reading) = &*opened.sight.reading.borrow() {
        for part in [&reading.card, &reading.text] {
            part.left.set(Some(0.));
            part.whole.set(true);
        }
    }
}

/// Whether an answer that allows something has to wait in the window `which`
/// for the rest of the approval card open there.
pub(crate) fn unread(s: &App, which: WindowId) -> bool {
    matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened))
        if opened.is_approval() && opened.closed.is_none() && !whole(s, which, opened))
}

/// Whether the gate of the window `which` refuses `operation`: it answers the
/// approval card open there, may allow something, and the end of the card
/// wasn't in sight yet.
pub(crate) fn withholds(s: &App, which: WindowId, operation: &Operation) -> bool {
    operation.answers_card()
        && matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened))
            if !declines(opened, operation))
        && unread(s, which)
}

/// Whether `operation` says no to the card in `opened`, in the words of an
/// answer that allows nothing. Words that an answer which allows something has
/// as well say nothing certain.
fn declines(opened: &Opened, operation: &Operation) -> bool {
    let words = operation.choice.as_str();
    let named = |grant: bool| {
        let mut options = opened.taken.options.iter();
        options.any(|option| option.grant == grant && option.label == words)
    };
    let own = [sandbox_escape::Choice::Decline.label(), DECLINE].contains(&words);
    operation.kind == "ask.answer" && (named(false) || own) && !named(true)
}

/// Scrolls the card open in the window `tx` runs in on, for a key or a
/// Return that would have answered it.
pub(crate) fn scroll_on(s: &App, tx: &mut Tx) {
    if let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog {
        opened.sight.on(tx);
    }
}

/// The number key of the answer at row `index`: on one that waits for the
/// rest of the card, it scrolls the card on. Whether it did.
pub(super) fn key(s: &App, index: usize, tx: &mut Tx) -> bool {
    let waits = matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Ask(opened))
        if opened.sight.waits() && opened.sight.waiting.borrow().contains(&index));
    if waits {
        scroll_on(s, tx);
    }
    waits
}

/// Has the dialog over the window `which` drawn again once the edge or the
/// answers stand otherwise than it drew them. Whether they do.
pub(super) fn poll(s: &mut App, which: impl Which) -> bool {
    let which = s.windows.id_of(which);
    let news = matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened))
        if opened.sight.publish());
    // A mutable borrow of the dialog is a write, which draws it again.
    news && matches!(&mut *s.windows.get_mut(which).dialog, Some(Dialog::Ask(_)))
}

/// How an answer that waits for the rest of the card looks and reads: quiet,
/// with its tip and its spoken words saying what it waits for.
pub(crate) fn quiet(answer: El, spoken: &str) -> El {
    answer
        .label(format!("{spoken}, {READ_FIRST}"))
        .help(READ_FIRST)
        .focusable(false)
        .disabled(true)
        .cursor(crate::ui::hand_if(false))
}
