//! Adding a phone to this computer, opened by Add a phone… in Computers: a
//! code to scan, the four words the phone then shows, this computer's own
//! check, and what came of it. The words are in
//! `alfonso_core::panes::computers::add_phone`.

use alfonso_core::panes::computers::add_phone::{self as rules, attempt::Stage};
use alfonso_core::wire::phone_code::{Purpose, Write};
use rune::{Align, El, Key, Mods, TextEdit, Tx, col, row, text, text_input};

use super::one_holder::{By, Handed, Held as Holds};
use super::{BODY_TAB, Dialog, Foot, FootAction, Frame, Ground, Head, SURFACE};
use crate::palette::Palette;
use crate::shown::Shown;
use crate::source::phone_code::{self, Focus, Held};
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::qr::Code;
use crate::ui::scale::{
    BODY, BRING_TEXT, CONTROL_FIELD, QUESTION, RADIUS_CONTROL, RADIUS_PANEL, S4, S8, S10, S12, S16,
};

pub(crate) mod scenes;

#[cfg(test)]
mod tests;

/// Room for the largest code, so the dialog doesn't grow when the code comes.
const PLATE: f32 = 276.;
const FIELD: &str = "add-phone-words";
const LEAVE: &str = "add-phone-leave";
/// The button that sends the words, or asks for a new code. The gate counts
/// its clicks under one name, so a double click that begins on the first
/// can't end as a press of the other.
const ACT: &str = "add-phone-act";

/// What the window that shows the dialog holds of it. The attempt itself is
/// the app's (`crate::source::phone_code`), so moving the dialog to another
/// window changes nothing about it.
pub struct Opened {
    /// The four words as they are typed.
    words: TextEdit,
}

impl Opened {
    /// Whether words are typed that this computer hasn't been asked to check.
    pub(super) fn holds_changes(&self, s: &App) -> bool {
        let stage = Shown::peek(&s.data.phone_code).attempt().stage();
        !self.words.text.trim().is_empty() && matches!(stage, Some(Stage::Words { .. }))
    }
}

/// Whether Computers shows Add a phone….
pub(crate) fn offered(s: &App) -> bool {
    *s.data.adds_phones
}

/// The press that opens the dialog over the window `tx` runs in and asks for
/// a code. While another window shows the dialog it comes forward, or moves
/// here as it stands, and nothing is asked.
pub(crate) fn open(s: &mut App, purpose: Purpose, tx: &mut Tx) {
    let here = match s.hand_over(&Holds::AddPhone, By::Press(tx)) {
        Handed::Here(here) => here,
        Handed::Moved(here, dialog) => {
            s.place_dialog(here, dialog);
            tx.instant();
            return;
        }
        Handed::There(_) => return,
    };
    if !ask(s, "add-phone", purpose, tx) {
        return;
    }
    s.place_dialog(
        here,
        Dialog::AddPhone(Box::new(Opened {
            words: TextEdit::new(""),
        })),
    );
    tx.instant();
}

/// Asks for a code for `purpose`, once the gate allows it for this press.
fn ask(s: &mut App, control: &str, purpose: Purpose, tx: &Tx) -> bool {
    let operation = rules::operation(&Write::Open(purpose.clone()), &purpose);
    let allowed = s.allows(control, &operation, tx);
    if allowed {
        phone_code::open(s, purpose);
    }
    allowed
}

/// The press of the button that sends the words, or once an attempt is over
/// asks for a new code, pairs the phone afresh, or closes.
fn act(s: &mut App, tx: &mut Tx) {
    enum Press {
        Close,
        Open(Purpose),
        Words,
    }
    let press = {
        let attempt = Shown::peek(&s.data.phone_code).attempt();
        let (Some(purpose), Some(stage)) = (attempt.purpose().cloned(), attempt.stage()) else {
            return;
        };
        match stage {
            Stage::Over(_) => Press::Open(purpose),
            Stage::NotPaired { reason, .. } => match reason.again() {
                rules::Again::OnlyClose => Press::Close,
                rules::Again::PairAgain => Press::Open(Purpose::Add),
                rules::Again::NewCode => Press::Open(purpose),
            },
            _ => Press::Words,
        }
    };
    match press {
        Press::Close => {
            super::close_pressed(s, tx);
            return;
        }
        Press::Open(purpose) => {
            ask(s, ACT, purpose, tx);
            return;
        }
        Press::Words => {}
    }
    let Some(Dialog::AddPhone(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    let attempt = Shown::peek(&s.data.phone_code).attempt();
    let Some(purpose) = attempt.purpose().cloned() else {
        return;
    };
    let Some(write) = rules::typed(&opened.words.text).and_then(|words| attempt.confirm(&words))
    else {
        return;
    };
    if s.allows(ACT, &rules::operation(&write, &purpose), tx) {
        phone_code::confirm(s, write);
    }
}

/// Moves the keyboard to the page that came, and forgets the typed words
/// once no page shows them.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let here = s.windows.id_of(tx.window_key());
    if !matches!(&*s.windows.get(here).dialog, Some(Dialog::AddPhone(_))) {
        return false;
    }
    match Held::take_focus(&mut s.data.phone_code) {
        Some(Focus::Words) => crate::ui::focus_when_shown(tx, FIELD.to_owned()),
        Some(Focus::Page) => crate::ui::focus_when_shown(tx, SURFACE.to_owned()),
        None => {}
    }
    let typing = matches!(
        Shown::peek(&s.data.phone_code).attempt().stage(),
        Some(Stage::Words { .. } | Stage::Checking { .. })
    );
    let holds_words = matches!(
        Shown::peek(&s.windows.get(here).dialog),
        Some(Dialog::AddPhone(opened)) if !opened.words.text.is_empty()
    );
    if !typing
        && holds_words
        && let Some(Dialog::AddPhone(opened)) = &mut *s.windows.get_mut(here).dialog
    {
        opened.words = TextEdit::new("");
        return true;
    }
    false
}

fn paragraph(p: &Palette, words: impl Into<String>) -> El {
    text(words.into())
        .font(QUESTION)
        .color(p.ink_2)
        .min_w(0.)
        .wrap()
        .wrap_anywhere()
}

fn quiet(p: &Palette, words: impl Into<String>) -> El {
    text(words.into())
        .font(BRING_TEXT)
        .color(p.ink_3)
        .min_w(0.)
        .wrap()
}

/// The code, or the room for it, in the middle of the dialog.
fn plate(p: &Palette, code: Option<&Code>) -> El {
    let plate = row()
        .size(PLATE, PLATE)
        .shrink_by(0.)
        .center()
        .radius(RADIUS_PANEL)
        .clip_rounded(RADIUS_PANEL);
    let plate = match code {
        Some(code) => plate
            .child(code.draw())
            .role("image")
            .label(rules::CODE_LABEL),
        None => plate.fill(p.sheet_2).child(quiet(p, rules::MAKING)),
    };
    row().w_full().center().child(plate)
}

/// The box for the four words. It stays where it is while this computer checks
/// that it's the person, and takes nothing then.
fn field(s: &InWindow, words: &TextEdit, takes: bool) -> El {
    let p = &s.palette;
    let window = s.id();
    let field = text_input(words, BODY)
        .key(FIELD)
        .label(rules::WORDS)
        .single_line()
        .placeholder(rules::WORDS_HINT, p.ink_3)
        .color(if takes { p.ink } else { p.ink_3 })
        .caret(p.ink, p.text_selection)
        .h(CONTROL_FIELD)
        .align_y(Align::Center)
        .w_full()
        .px(S10)
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring);
    if !takes {
        return field.disabled(true).focusable(false);
    }
    field
        .tab_index(BODY_TAB)
        .autofocus()
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| match s.windows.get_mut(window).dialog.as_mut() {
                Some(Dialog::AddPhone(opened)) => Some(&mut opened.words),
                _ => None,
            })
        })
        .on_input_key(|s: &mut App, ev, tx| {
            if ev.key != Key::Enter || ev.mods != Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                act(s, tx);
            }
            true
        })
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let held = &*s.data.phone_code;
    let attempt = held.attempt();
    let purpose = attempt.purpose().unwrap_or(&Purpose::Add);
    let now = held.clock().unwrap_or_else(|| s.fleet_model().now);
    let four = rules::typed(&opened.words.text).is_some();
    let body = col().w_full().min_w(0.).padding(S16).gap(S12);
    let (title, body, leave, act) = match attempt.stage().unwrap_or(&Stage::Making) {
        Stage::Making => (
            rules::title(purpose).to_owned(),
            body.child(paragraph(p, rules::SCAN))
                .child(plate(p, None))
                .child(
                    col()
                        .w_full()
                        .min_w(0.)
                        .gap(S4)
                        // The place of the code's time, so that nothing
                        // moves when the code comes.
                        .child(quiet(p, "\u{a0}").a11y_hidden())
                        .child(quiet(p, rules::NETWORK)),
                ),
            rules::CANCEL,
            None,
        ),
        Stage::Code { until_ms, stranger } => (
            rules::title(purpose).to_owned(),
            body.child(paragraph(p, rules::SCAN))
                .child(plate(p, held.code()))
                .child(
                    col()
                        .w_full()
                        .min_w(0.)
                        .gap(S4)
                        .child(quiet(p, rules::code_left(until_ms - now)))
                        .child(quiet(p, rules::NETWORK))
                        .children(stranger.then(|| quiet(p, rules::STRANGER).color(p.ask_ink))),
                ),
            rules::CANCEL,
            None,
        ),
        Stage::Words {
            name,
            until_ms,
            note,
            already_paired,
        } => (
            rules::words_title(purpose, name.as_deref()),
            body.child(paragraph(p, rules::type_words(name.as_deref())))
                .children(already_paired.then(|| quiet(p, rules::already_paired(name.as_deref()))))
                .child(field(s, &opened.words, true))
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .gap(S8)
                        .child(quiet(p, rules::words_left(until_ms - now))),
                )
                .children(
                    note.as_ref()
                        .map(|note| quiet(p, note.clone()).color(p.danger)),
                ),
            rules::CANCEL,
            Some((rules::confirm(purpose), four && attempt.takes_words())),
        ),
        Stage::Checking { name, .. } => (
            rules::words_title(purpose, name.as_deref()),
            body.child(paragraph(p, rules::type_words(name.as_deref())))
                .child(field(s, &opened.words, false))
                .child(quiet(p, rules::CHECKING)),
            rules::CANCEL,
            Some((rules::confirm(purpose), false)),
        ),
        Stage::Added {
            name,
            unconfirmed: None,
        } => (
            rules::added_title(purpose, name.as_deref()),
            body.child(paragraph(p, rules::ADDED)),
            rules::DONE,
            None,
        ),
        Stage::Added {
            name,
            unconfirmed: Some(why),
        } => (
            rules::UNCONFIRMED_TITLE.to_owned(),
            body.child(paragraph(p, why.words())).children(
                rules::unconfirmed_note(name.as_deref(), *why).map(|note| quiet(p, note)),
            ),
            rules::DONE,
            None,
        ),
        Stage::Over(why) => (
            why.title(purpose).to_owned(),
            body.child(paragraph(p, why.words(purpose))),
            rules::CLOSE,
            Some((rules::NEW_CODE, true)),
        ),
        Stage::NotPaired { reason, name } => (
            rules::Over::Mismatch.title(purpose).to_owned(),
            body.child(paragraph(p, reason.words(name.as_deref()))),
            rules::CLOSE,
            match reason.again() {
                rules::Again::OnlyClose => None,
                rules::Again::NewCode => Some((rules::NEW_CODE, true)),
                rules::Again::PairAgain => Some((rules::PAIR_AGAIN, true)),
            },
        ),
    };
    let only_close = matches!(
        attempt.stage(),
        Some(Stage::NotPaired { reason, .. }) if reason.again() == rules::Again::OnlyClose
    );
    let mut foot = Foot::new([]);
    foot.escape_action(leave);
    if only_close {
        foot.actions
            .push(button(s, ACT, rules::CLOSE, Weight::Primary, true));
    } else {
        foot.actions
            .push(button(s, LEAVE, leave, Weight::Plain, true));
        if let Some((label, on)) = act {
            foot.actions
                .push(button(s, ACT, label, Weight::Primary, on));
        }
    }
    Frame {
        width: 400.,
        label: title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: !matches!(attempt.stage(), Some(Stage::Words { .. })),
        scroll: true,
        head: Head::new(s, title),
        body,
        foot,
    }
}

fn button(
    s: &App,
    key: &'static str,
    label: &'static str,
    weight: Weight,
    enabled: bool,
) -> FootAction {
    let (_, width) = action::draw(&s.palette, label, weight, Size::Form, None, 240.);
    let control = action::button(&s.palette, label, weight, Size::Form, enabled)
        .key(key)
        .tab_index(BODY_TAB);
    FootAction::fixed(
        match (enabled, weight) {
            (true, Weight::Plain) => crate::ui::pressable(control, super::close_pressed),
            (true, _) => crate::ui::pressable(control, act),
            (false, _) => control,
        },
        width,
    )
}
