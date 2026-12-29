//! A choice card: one answer to a question, drawn as a framed row the
//! person picks with the pointer or the keyboard. A question that takes one
//! answer marks its rows with a round mark; one that takes several, with a
//! tick box, in which a row that can't change carries a lock. Setup's questions use
//! it, whatever the question, so a question the app doesn't know still
//! reads as a plain choice.

use alfonso_core::phrases::Sentences as _;
use rune::{Cursor, El, TextStyle, Tx, col, row, text};

use crate::panes::LINE_HEIGHT;
use crate::state::App;
use crate::ui::scale::{self, S2, S10};
use crate::ui::tick::{Tick, level_with, round_mark, tick_box};
use crate::ui::{MEDIUM, REGULAR, form_edge, pressable};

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

/// The type size of a card's name.
const NAME: f32 = 14.;

/// The height of a line of type `size` points large on a card.
fn line_of(size: f32) -> f32 {
    (size * LINE_HEIGHT).round()
}

fn wrapped(value: &str, size: f32, weight: f32, ink: rune::Color) -> El {
    text(value)
        .font(TextStyle::new(size, weight).lh(line_of(size)))
        .color(ink)
        .w_full()
        .min_w(0.)
        .wrap()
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

/// The same card among the fields of a dialog's form, whose edge it takes.
pub(crate) fn form_choice(
    s: &App,
    card: Card<'_>,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let p = &s.palette;
    let edge = if card.current {
        p.picked_rule
    } else {
        form_edge(p)
    };
    choice_card(s, card, press).border(1., edge)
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
        Mark::Radio(on) => round_mark(p, on, true),
        Mark::Tick(on) => tick_box(p, on, true),
        Mark::Locked => tick_box(p, Tick::Locked, true),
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
        .sentences();
    let locked = card.mark == Mark::Locked;
    let name = wrapped(card.label, NAME, MEDIUM, ink).a11y_hidden();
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
            .items_baseline()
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
        .items_baseline()
        .radius(8.)
        .fill(if card.current { p.sheet_3 } else { p.sheet })
        .border(1., if card.current { p.picked_rule } else { p.rule })
        .border_layout()
        .child(level_with(mark, line_of(NAME)).self_start())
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
