//! A choice card: one answer to a question, drawn as a framed row the
//! person picks with the pointer or the keyboard. A question that takes one
//! answer marks its rows with a round mark; one that takes several, with a
//! tick box; a row that can't change carries a lock. Setup's questions use
//! it, whatever the question, so a question the app doesn't know still
//! reads as a plain choice.

use rune::{Cursor, El, TextStyle, Tx, col, el, row, text};

use crate::icons;
use crate::panes::LINE_HEIGHT;
use crate::state::App;
use crate::ui::scale::{self, S2, S10};
use crate::ui::{MEDIUM, REGULAR, icon, pressable};

/// The mark at a card's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    /// One answer of several: whether it is the chosen one.
    Radio(bool),
    /// One of several that can be ticked together: whether it is ticked.
    Tick(bool),
    /// Ticked, and it stays so.
    Locked,
}

impl Mark {
    fn on(self) -> bool {
        match self {
            Self::Radio(on) | Self::Tick(on) => on,
            Self::Locked => true,
        }
    }
}

pub(crate) struct Card<'a> {
    pub key: String,
    pub label: &'a str,
    /// Sentences under the label.
    pub detail: &'a [String],
    pub mark: Mark,
    /// The row the keyboard is on.
    pub current: bool,
    /// Words at the row's end, such as its download size.
    pub aside: Option<String>,
    /// A quiet line under the sentences, such as why the row is ticked.
    pub note: Option<String>,
    /// The choice deletes or rolls back something.
    pub danger: bool,
}

fn wrapped(value: &str, size: f32, weight: f32, ink: rune::Color) -> El {
    text(value)
        .font(TextStyle::new(size, weight).lh((size * LINE_HEIGHT).round()))
        .color(ink)
        .w_full()
        .min_w(0.)
        .wrap()
}

/// The round mark of one answer of several, for a row that is no card too.
pub(crate) fn radio_mark(s: &App, on: bool) -> El {
    let p = &s.palette;
    el().size(16., 16.)
        .radius(8.)
        .border(
            if on { 5. } else { 1.5 },
            if on { p.picked_mark } else { p.ink_4 },
        )
        .border_layout()
}

/// Draws `card`; `press` runs on a press or on Return while it has the
/// keyboard. A locked card takes no press.
pub(crate) fn choice_card(
    s: &App,
    card: Card<'_>,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    draw(s, card, None, false, press)
}

/// The same card for a choice with more to say. `lead`, the sentence that
/// says what the choice is for, stands larger than those of the card's
/// detail under it, and the words at the row's end stand beside the name
/// alone, so the sentences have the card's whole width.
pub(crate) fn choice_card_led(
    s: &App,
    card: Card<'_>,
    lead: Option<&str>,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    draw(s, card, lead, true, press)
}

fn draw(
    s: &App,
    card: Card<'_>,
    lead: Option<&str>,
    aside_by_name: bool,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let p = &s.palette;
    let on = card.mark.on();
    let ink = if card.danger { p.danger } else { p.ink };
    let mark = match card.mark {
        Mark::Radio(on) => radio_mark(s, on),
        Mark::Tick(on) => el()
            .size(16., 16.)
            .child(icon(
                &icons::SQUARE,
                16.,
                if on { p.picked_mark } else { p.ink_4 },
            ))
            .children(on.then(|| icon(&icons::CHECK, 11., p.picked_mark).absolute(2.5, 2.5))),
        Mark::Locked => el()
            .size(16., 16.)
            .center()
            .child(icon(&icons::LOCK, 14., p.ink_3)),
    };
    let role = match card.mark {
        Mark::Radio(_) => "radio",
        Mark::Tick(_) | Mark::Locked => "checkbox",
    };
    let spoken = std::iter::once(card.label.to_owned())
        .chain(lead.map(str::to_owned))
        .chain(card.detail.iter().filter(|line| !line.is_empty()).cloned())
        .chain(card.aside.clone())
        .chain(card.note.clone())
        .collect::<Vec<_>>()
        .join(". ");
    let locked = card.mark == Mark::Locked;
    let name = wrapped(card.label, 14., MEDIUM, ink).a11y_hidden();
    let aside = card.aside.map(|words| {
        text(words)
            .font(scale::TEXT)
            .color(p.ink_3)
            .nowrap()
            .a11y_hidden()
    });
    let (name, aside) = if aside_by_name {
        let line = row()
            .w_full()
            .min_w(0.)
            .center_y()
            .gap(S10)
            .child(name.grow(1.).shrink())
            .children(aside.map(|words| words.shrink_by(0.)));
        (line, None)
    } else {
        (name, aside)
    };
    let control = row()
        .key(card.key)
        .role(role)
        .label(spoken)
        .checked(on)
        .disabled(locked)
        .focusable(!locked)
        .keyboard_focus_only()
        .w_full()
        .min_w(0.)
        .px(14.)
        .py(11.)
        .gap(S10)
        .radius(8.)
        .fill(if card.current { p.sheet_3 } else { p.sheet })
        .border(1., if card.current { p.picked_rule } else { p.rule })
        .border_layout()
        .child(el().mt(2.).child(mark).a11y_hidden())
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .child(name)
                .children(lead.map(|line| {
                    text(line)
                        .font(scale::BODY)
                        .color(p.ink_2)
                        .w_full()
                        .min_w(0.)
                        .wrap()
                        .a11y_hidden()
                }))
                .children(
                    card.detail
                        .iter()
                        .filter(|line| !line.is_empty())
                        .map(|line| wrapped(line, 12., REGULAR, p.ink_3).a11y_hidden()),
                )
                .children(
                    card.note
                        .as_deref()
                        .map(|line| wrapped(line, 12., REGULAR, p.ink_2).a11y_hidden()),
                ),
        )
        .children(aside);
    if locked {
        control
    } else {
        pressable(control.hover(p.sheet_2).cursor(Cursor::Pointer), press)
    }
}
