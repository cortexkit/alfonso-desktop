//! Which questions of the form open in a window the person has had in sight
//! there. Each question starts with the answer that the agent asking it
//! recommends, so the form is sent only once its last question was in sight:
//! until then its button counts the questions still below the edge, and a press
//! reads on.
//!
//! A question counts as seen when the end of its title and the end of its
//! first answer were in sight. Rune tells it of two marks, a point in size,
//! that stand there. The marks belong to one round of the form, so a form that
//! its agent changes has to be read again.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use alfonso_core::panes::ask_dialog as rules;
use rune::{El, LiveRegion, ScrollPos, Tx, el};

use super::{ANSWER, Dialog, Opened, SURFACE};
use crate::state::{App, InWindow, Which};

/// What of a page stays in sight when the form scrolls on by one.
const KEPT: f32 = 48.;

/// The two parts of a question that have to have been in sight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Title,
    Answer,
}

/// What an opening of the dialog keeps of the form's questions in sight. A
/// draw has the app only to read, so all of it is behind cells.
#[derive(Default)]
pub(crate) struct FormSight {
    /// The round of the form this is about.
    round: Cell<Option<u64>>,
    /// Of each question, whether its title and its first answer were in
    /// sight.
    seen: RefCell<Vec<[bool; 2]>>,
    /// What scrolls the questions, as last drawn, and how high it is.
    scroller: Cell<Option<&'static str>>,
    page: Rc<Cell<f32>>,
    /// The button counted questions in this round, so it keeps the room for
    /// those words.
    counted: Cell<bool>,
}

impl FormSight {
    /// Follows the form as it is drawn: a new round of it was not seen yet.
    fn follow(&self, round: u64, questions: usize) {
        if self.round.replace(Some(round)) != Some(round) {
            self.seen.borrow_mut().clear();
            self.counted.set(false);
        }
        self.seen.borrow_mut().resize(questions, [false; 2]);
    }

    /// How many questions come after the last one that was in sight; none
    /// before the first layout has told of any.
    fn unread(&self) -> Option<usize> {
        let seen = self.seen.borrow();
        if seen.is_empty() {
            return Some(0);
        }
        let last = seen.iter().rposition(|parts| *parts == [true; 2]);
        if last.is_none() && !seen.iter().flatten().any(|part| *part) {
            return None;
        }
        Some(seen.len() - last.map_or(0, |last| last + 1))
    }

    /// Tells `column`, keyed `key`, that it scrolls the form's questions.
    pub(super) fn watch(&self, key: &'static str, column: El) -> El {
        self.scroller.set(Some(key));
        let page = self.page.clone();
        column.chain_scroll_offset(move |at: ScrollPos| page.set(at.viewport[1]))
    }
}

/// The dialog is about to be drawn: `opened` shows its form as it holds it
/// now.
pub(super) fn follow(opened: &Opened) {
    if let Some(form) = opened.taken.form.as_ref() {
        opened
            .form_sight
            .follow(form.revision, form.questions.len());
    }
}

/// `element` with the mark that tells when its lower end is in sight, as part
/// `part` of question `index`; without one once it was.
pub(super) fn marked(s: &InWindow, element: El, index: usize, part: Part) -> El {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(s.id()).dialog else {
        return element;
    };
    let Some(form) = opened.taken.form.as_ref() else {
        return element;
    };
    let round = form.revision;
    let seen = opened.form_sight.seen.borrow();
    if seen
        .get(index)
        .is_none_or(|parts| parts[usize::from(part == Part::Answer)])
    {
        return element;
    }
    let mark = el()
        .key(format!("form-seen-{round}-{index}-{part:?}"))
        .pin(Some(0.), None, None, Some(0.))
        .size(1., 1.)
        .a11y_hidden()
        .on_visible(move |s: &mut App, on, tx: &mut Tx| {
            if !on || !note(s, tx, round, index, part) {
                tx.live_only();
            }
        });
    element.child(mark)
}

/// Part `part` of question `index` came into sight. Whether the button says
/// something else now, which has the dialog drawn again.
fn note(s: &mut App, tx: &Tx, round: u64, index: usize, part: Part) -> bool {
    let which = tx.window_key();
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    let sight = &opened.form_sight;
    if sight.round.get() != Some(round) {
        return false;
    }
    let before = sight.unread();
    if let Some(parts) = sight.seen.borrow_mut().get_mut(index) {
        parts[usize::from(part == Part::Answer)] = true;
    }
    // A mutable borrow of the dialog is a write, which draws it again.
    sight.unread() != before
        && matches!(&mut *s.windows.get_mut(which).dialog, Some(Dialog::Ask(_)))
}

/// How many questions of the form open in `which` still wait to be in sight,
/// as its button says it; none on a form that can be sent. Answers kept from
/// a send that got no reply were read before they went.
pub(super) fn left(s: &App, which: impl Which) -> Option<usize> {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return None;
    };
    if kept(s, opened) {
        return None;
    }
    opened.form_sight.unread().filter(|left| *left > 0)
}

/// Whether the form's last question wasn't in sight yet, so that nothing of
/// it may be sent: also before the first layout has told.
fn unread(s: &App, opened: &Opened) -> bool {
    opened.taken.form.is_some() && !kept(s, opened) && opened.form_sight.unread() != Some(0)
}

fn kept(s: &App, opened: &Opened) -> bool {
    let kept = s.panes.ask_dialog.kept_send(&opened.id, ANSWER);
    super::answer::kept_answers(kept).is_some()
}

/// The press that sends the form, on one not read to its last question: it
/// scrolls the form on by a page and moves the keyboard to the first question
/// that comes into sight. Whether it did, so that nothing is sent.
pub(super) fn reads_on(s: &mut App, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    if !unread(s, opened) {
        return false;
    }
    let sight = &opened.form_sight;
    let Some(left) = sight.unread() else {
        return true;
    };
    let (page, scroller) = (sight.page.get(), sight.scroller.get());
    let next = opened.taken.form.as_ref().and_then(|form| {
        let next = form.questions.len().checked_sub(left)?;
        Some((next, form.questions.get(next)?.title.clone()))
    });
    if let Some(scroller) = scroller {
        opened.opening.set(false);
        tx.scroll_by(scroller, 0., (page - KEPT).max(page / 2.));
    }
    if let Some((next, title)) = next
        && let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog
    {
        opened.reached.question = next;
        opened.reached.option = 0;
        opened.reached.keyed = true;
        crate::ui::focus(tx, SURFACE);
        tx.announce(&title, LiveRegion::Polite);
    }
    true
}

/// The form's button while questions are left to read, or else in the words
/// `send`: its words, and the width that both take.
pub(super) fn button_words(s: &InWindow, send: String) -> (String, f32) {
    use crate::ui::action::{Size, Weight, draw};
    let width = |words: &str| draw(&s.palette, words, Weight::Primary, Size::Form, None, WIDEST).1;
    let least = width(&send);
    let Some(Dialog::Ask(opened)) = &*s.windows.get(s.id()).dialog else {
        return (send, least);
    };
    let left = left(s, s.id());
    let sight = &opened.form_sight;
    if left.is_some() {
        sight.counted.set(true);
    }
    let least = if sight.counted.get() {
        let all = sight.seen.borrow().len();
        least.max(width(&rules::more_questions(all)))
    } else {
        least
    };
    (left.map_or(send, rules::more_questions), least)
}

/// The widest a button of the foot gets.
pub(super) const WIDEST: f32 = 240.;

/// For a test that reads the form open in the window `tx` runs in, as a
/// person does before they send it: scrolls it on by a page, or back to its
/// top once its last question was in sight. Whether it was.
#[cfg(test)]
pub(crate) fn scroll_for_tests(s: &App, tx: &mut Tx) -> bool {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        panic!("no question is open");
    };
    let read = !unread(s, opened);
    let sight = &opened.form_sight;
    if let Some(scroller) = sight.scroller.get() {
        if read {
            tx.scroll_to_y(scroller, 0.);
        } else {
            tx.scroll_by(scroller, 0., sight.page.get() / 2.);
        }
    }
    read
}
