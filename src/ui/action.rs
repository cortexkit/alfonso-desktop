//! Command buttons share the Ask dialog's face. The caller still owns the
//! key, focus order and press, including any hold or authorization it needs.

use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use rune::{Color, El, Icon, Tx, WakeKey, row, text};

use super::scale::{
    ACTION_LABEL, ACTION_ROW_INSET, CONTROL_REGULAR, CONTROL_SMALL, RADIUS_CONTROL, S4, S6, S12,
};
use crate::palette::Palette;

/// A button and the exact action it showed. Key the button's parent by
/// `revision`: a click released at the same path goes to the current
/// handler, which must not act for a different choice. The button's own
/// key stays stable for focus.
pub(crate) struct Painted<T> {
    pub(crate) action: T,
    label: &'static str,
    pub(crate) rect: rune::Live<[f32; 4]>,
    pub(crate) revision: u64,
}

impl<T: PartialEq> Painted<T> {
    /// Only the handler keeps the binding alive. An identical redraw can
    /// reuse it, but a button that disappeared must get a fresh revision.
    pub(crate) fn bind(
        last: &mut Weak<Self>,
        revision: &mut u64,
        action: T,
        label: &'static str,
    ) -> Rc<Self> {
        if let Some(shown) = last.upgrade()
            && shown.action == action
            && shown.label == label
        {
            return shown;
        }
        *revision += 1;
        let shown = Rc::new(Self {
            action,
            label,
            rect: rune::Live::new([0.; 4]),
            revision: *revision,
        });
        *last = Rc::downgrade(&shown);
        shown
    }

    /// Rune can rebuild controls to route a key before it paints them.
    /// `drawn_rect_into` gives a new binding a size only once it was drawn.
    pub(crate) fn painted(&self) -> bool {
        let [_, _, w, h] = self.rect.get();
        w > 0. && h > 0.
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    Plain,
    PlainDanger,
    Primary,
    Danger,
    Preparing,
}

#[derive(Clone, Copy)]
pub enum Size {
    Form,
    Compact,
}

const NAME_AFTER: Duration = Duration::from_millis(500);
const FEEDBACK_FOR: Duration = Duration::from_millis(400);

/// A press is visible immediately. Words are worth changing only for a
/// longer wait, and only while they still name the same action.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Waiting {
    #[default]
    Ready,
    Pending {
        name_at: Instant,
    },
    Named {
        keep_until: Instant,
    },
    Finishing {
        keep_until: Instant,
        named: bool,
    },
}

impl Waiting {
    pub(crate) fn start(now: Instant) -> Self {
        Self::Pending {
            name_at: now + NAME_AFTER,
        }
    }

    pub(crate) fn busy(self) -> bool {
        self != Self::Ready
    }

    pub(crate) fn words<'a>(self, rest: &'a str, waiting: &'a str) -> &'a str {
        if matches!(
            self,
            Self::Named { .. } | Self::Finishing { named: true, .. }
        ) {
            waiting
        } else {
            rest
        }
    }

    /// Keep a little feedback for an unchanged answer. Never keep a word
    /// that no longer describes the button drawn by the answer.
    pub(crate) fn answered(self, now: Instant, unchanged: bool, same_action: bool) -> Self {
        let (keep_until, named) = match self {
            Self::Pending { name_at } if unchanged && same_action => {
                (name_at - NAME_AFTER + FEEDBACK_FOR, false)
            }
            Self::Named { keep_until } if same_action => (keep_until, true),
            _ => return Self::Ready,
        };
        if keep_until > now {
            Self::Finishing { keep_until, named }
        } else {
            Self::Ready
        }
    }

    pub(crate) fn advance(self, now: Instant) -> Self {
        match self {
            Self::Pending { name_at } if name_at <= now => Self::Named {
                keep_until: now + FEEDBACK_FOR,
            },
            Self::Finishing { keep_until, .. } if keep_until <= now => Self::Ready,
            _ => self,
        }
    }

    /// Ask for one wake at the next visible change. Cancel it when there is
    /// no more feedback to show, or the window no longer shows the page.
    pub(crate) fn wake(self, now: Instant, key: WakeKey, tx: &mut Tx) {
        match self {
            Self::Pending { name_at: at } | Self::Finishing { keep_until: at, .. } => {
                tx.wake_after_key(key, at.saturating_duration_since(now));
            }
            _ => tx.cancel_wake(key),
        }
    }
}

/// The button keeps its focus order. Swallow activation so a press doesn't
/// fall through to a surrounding row or a form's default Return action.
pub(crate) fn dim_waiting(button: El) -> El {
    super::pressable(
        button
            .aria_disabled(true)
            .opacity(0.55)
            .cursor(super::hand_if(false)),
        |_, _| {},
    )
}

const GLYPH: f32 = 14.;

/// Measure and paint together so a dialog reserves the width it draws.
/// The full spoken label is kept even when only the icon fits.
pub fn draw(
    p: &Palette,
    label: &str,
    weight: Weight,
    size: Size,
    glyph: Option<&'static Icon>,
    max_width: f32,
) -> (El, f32) {
    face(p, label, weight, size, glyph, max_width, true)
}

// Rune still tracks the pointer over a disabled control. Only a command
// that can act should change colour in response.
fn feedback(button: El, enabled: bool, hover: Color, pressed: Color) -> El {
    if enabled {
        // An overlay would cover the pressed colour while the pointer is over it.
        button.hover_fill(hover).press_fill(pressed)
    } else {
        button
    }
}

/// A button's height, and the room at each side of its words.
fn measures(size: Size) -> (f32, f32) {
    match size {
        Size::Form => (CONTROL_REGULAR, S12),
        Size::Compact => (CONTROL_SMALL, ACTION_ROW_INSET),
    }
}

fn has_border(weight: Weight) -> bool {
    matches!(weight, Weight::Plain | Weight::PlainDanger)
}

/// How wide a button is drawn around the whole of `label`, with an icon
/// before it where `glyph` is set.
pub(crate) fn width(label: &str, weight: Weight, size: Size, glyph: bool) -> f32 {
    rune::text::measure(label, &[], ACTION_LABEL, None).0.ceil()
        + 2. * measures(size).1
        + if has_border(weight) { 2. } else { 0. }
        + if glyph { GLYPH + S6 } else { 0. }
}

fn face(
    p: &Palette,
    label: &str,
    weight: Weight,
    size: Size,
    glyph: Option<&'static Icon>,
    max_width: f32,
    enabled: bool,
) -> (El, f32) {
    let (height, inset) = measures(size);
    let border = has_border(weight);
    let (ink, fill, hover, pressed) = match weight {
        Weight::Primary => (p.main_ink, p.main_fill, p.action_hover, p.action_pressed),
        Weight::Danger => (p.sheet, p.danger, p.danger.alpha(0.9), p.danger),
        Weight::Plain => (p.ink, p.sheet, p.sheet_2, p.sheet_3),
        Weight::PlainDanger => (p.danger, p.sheet, p.sheet_2, p.sheet_3),
        Weight::Preparing => (p.ink_3, p.rule_2, p.rule_2, p.rule_2),
    };
    let width = width(label, weight, size, glyph.is_some()).min(max_width);
    let button = row()
        .role("button")
        .label(label)
        .size(width, height)
        .px(inset)
        .center()
        .radius(RADIUS_CONTROL)
        .fill(fill);
    let mut button = feedback(button, enabled, hover, pressed);
    if border {
        button = button.border(1., p.action_rule).border_layout();
    }
    if let Some(icon) = glyph {
        button = button
            .gap(S6)
            .child(super::icon(icon, GLYPH, ink).a11y_hidden());
    }
    let words = text(label.to_owned())
        .font(ACTION_LABEL)
        .color(ink)
        .min_w(0.)
        .shrink()
        .truncate();
    (button.child(words), width)
}

/// A command beside a row or at the end of a form. Menus and pickers
/// keep their own selection and keyboard handling.
pub fn button(p: &Palette, label: &str, weight: Weight, size: Size, enabled: bool) -> El {
    with_icon(p, label, weight, size, None, enabled)
}

/// A pending command wears the same face and takes the same room as the
/// command the person pressed, even after its words change.
pub(crate) fn waiting_button(
    p: &Palette,
    rest: &str,
    waiting: &str,
    weight: Weight,
    size: Size,
    state: Waiting,
) -> El {
    if !state.busy() {
        return button(p, rest, weight, size, true);
    }
    waiting_face(
        p,
        rest,
        state.words(rest, waiting),
        weight,
        size,
        super::scale::ACTION_MAX_WIDTH,
    )
    .0
}

/// A pending face for a caller that owns the width of the row it sits in.
pub(crate) fn waiting_face(
    p: &Palette,
    rest: &str,
    shown: &str,
    weight: Weight,
    size: Size,
    max_width: f32,
) -> (El, f32) {
    let (face, room) = reserved_face(p, shown, rest, weight, size, max_width, false);
    (
        dim_waiting(face.focusable(true).keyboard_focus_only()),
        room,
    )
}

/// A face with room reserved for another label, even when the words drawn
/// now need less space.
pub(crate) fn reserved_face(
    p: &Palette,
    shown: &str,
    reserve_for: &str,
    weight: Weight,
    size: Size,
    max_width: f32,
    enabled: bool,
) -> (El, f32) {
    let room = width(reserve_for, weight, size, false).min(max_width);
    (
        face(p, shown, weight, size, None, room, enabled).0.w(room),
        room,
    )
}

pub(crate) fn longer_label<'a>(a: &'a str, b: &'a str, weight: Weight, size: Size) -> &'a str {
    if width(a, weight, size, false) >= width(b, weight, size, false) {
        a
    } else {
        b
    }
}

/// A command that opens a menu, with the arrow every menu's button has.
pub(crate) fn opens_menu(p: &Palette, label: &str, size: Size) -> El {
    const ARROW: f32 = 12.;
    let room = S4 + ARROW;
    let widest = super::scale::ACTION_MAX_WIDTH - room;
    let (button, width) = face(p, label, Weight::Plain, size, None, widest, true);
    button
        .w(width + room)
        .gap(S4)
        .child(super::icon(&crate::icons::CHEVRON_DOWN, ARROW, p.ink_3).a11y_hidden())
        .focusable(true)
        .keyboard_focus_only()
        .cursor(super::hand_if(true))
}

pub(crate) fn with_icon(
    p: &Palette,
    label: &str,
    weight: Weight,
    size: Size,
    glyph: Option<&'static Icon>,
    enabled: bool,
) -> El {
    pointer_focus(p, label, weight, size, glyph, enabled).keyboard_focus_only()
}

/// A command that accepts pointer focus as well as keyboard focus. Use
/// this where the next key should act on the button the person clicked.
pub(crate) fn pointer_focus(
    p: &Palette,
    label: &str,
    weight: Weight,
    size: Size,
    glyph: Option<&'static Icon>,
    enabled: bool,
) -> El {
    let plain = matches!(weight, Weight::Plain | Weight::PlainDanger);
    let weight = if enabled || plain {
        weight
    } else {
        Weight::Preparing
    };
    let button = face(
        p,
        label,
        weight,
        size,
        glyph,
        super::scale::ACTION_MAX_WIDTH,
        enabled,
    )
    .0;
    let button = if plain && !enabled {
        button.opacity(0.55)
    } else {
        button
    };
    button
        .focusable(enabled)
        .disabled(!enabled)
        .cursor(super::hand_if(enabled))
}

/// A window-only command such as Fit width or Clear filters. The control
/// takes focus on a click so keyboard navigation continues from there.
pub(crate) fn compact(
    s: &crate::state::App,
    label: &str,
    glyph: Option<&'static Icon>,
    enabled: bool,
    press: impl Fn(&mut crate::state::App, &mut rune::Tx) + 'static,
) -> El {
    let button = with_icon(
        &s.palette,
        label,
        Weight::Plain,
        Size::Compact,
        glyph,
        enabled,
    );
    if enabled {
        button.focus_on_press().on_press(press)
    } else {
        button
    }
}

/// A compact command with its words spoken rather than drawn.
pub(crate) fn compact_icon(p: &Palette, label: &str, icon: &'static Icon, enabled: bool) -> El {
    let button = row()
        .role("button")
        .label(label)
        .size(super::scale::CONTROL_LARGE, CONTROL_SMALL)
        .center()
        .radius(RADIUS_CONTROL)
        .border(1., p.action_rule)
        .border_layout()
        .fill(p.sheet);
    feedback(button, enabled, p.sheet_2, p.sheet_3)
        .focusable(enabled)
        .keyboard_focus_only()
        .disabled(!enabled)
        .cursor(super::hand_if(enabled))
        .child(super::icon(icon, 16., if enabled { p.ink } else { p.ink_3 }).a11y_hidden())
}

#[cfg(test)]
mod tests;
