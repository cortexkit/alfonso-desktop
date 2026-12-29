//! Window controls for local choices and display, not for sending to the daemon.

use rune::{Color, El, Icon, TextStyle, Tx, el, row};
use rune_kit::{
    Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, SegmentedControl, Switch,
};

use crate::state::App;
use crate::ui::scale::{
    CARD_MARK_GAP, CARD_MARK_ICON, CARD_MARK_INSET, CARD_MARK_RADIUS, CARD_MARK_TEXT, S4,
};

#[derive(Clone, Copy)]
pub struct Choice<'a> {
    pub label: &'a str,
    pub icon: Option<&'static Icon>,
    pub count: Option<&'a str>,
}

impl<'a> Choice<'a> {
    pub fn text(label: &'a str) -> Self {
        Self {
            label,
            icon: None,
            count: None,
        }
    }
}

pub fn choice(
    s: &App,
    key: String,
    name: &str,
    items: &[Choice<'_>],
    picked: impl Into<Option<usize>>,
    pick: impl Fn(&mut App, usize, &mut Tx) + Clone + 'static,
) -> El {
    choice_or_off(s, key, name, items, picked, false, pick)
}

/// [`choice`], greyed and taking no pick while `off`.
pub fn choice_or_off(
    s: &App,
    key: String,
    name: &str,
    items: &[Choice<'_>],
    picked: impl Into<Option<usize>>,
    off: bool,
    pick: impl Fn(&mut App, usize, &mut Tx) + Clone + 'static,
) -> El {
    let labels: Vec<_> = items.iter().map(|item| item.label).collect();
    // Each segment is as wide as its own words, and the groove as wide as the
    // segments. Equal segments left a short word alone in a cell sized for the longest
    // one.
    let mut group = SegmentedControl::new(&labels, picked.into())
        .label(name)
        .hug();
    for (at, item) in items.iter().enumerate() {
        if off {
            group = group.segment_state(at, rune_kit::State::Disabled);
        }
        if let Some(icon) = item.icon {
            group = group.icon(at, icon);
        }
        if let Some(n) = item.count {
            group = group
                .trailing(at, tag(s, n, Tone::Plain, None).a11y_hidden())
                .description(at, format!("{n} active"));
        }
    }
    group.on_pick(pick).build(&s.kit).key(key)
}

#[derive(Clone, Copy)]
pub(crate) enum Tone {
    Plain,
    Waiting,
    /// A state's words in `ink`, after a dot in its own colour.
    State {
        ink: Color,
        dot: Option<Color>,
    },
}

/// A count or a state beside what it describes: quiet text, with a dot or an
/// icon when it has one. It carries no fill. The title or icon beside it
/// already says what it counts, and a filled box there reads as a button. The one filled count in the window is the rail's, which
/// stands alone at the end of its row.
pub(crate) fn tag(
    s: &App,
    words: impl Into<String>,
    tone: Tone,
    glyph: Option<&'static Icon>,
) -> El {
    let p = &s.palette;
    let words = words.into();
    let (ink, dot) = match tone {
        Tone::Plain => (p.ink_3, None),
        Tone::Waiting => (p.ink_2, None),
        Tone::State { ink, dot } => (ink, dot),
    };
    // A screen reader reads the caption in place without announcing changes.
    let mut tag = row()
        .h(super::scale::STATE_TAG_HEIGHT)
        .center_y()
        .gap(5.)
        .role("label")
        .label(words.clone());
    if let Some(dot) = dot {
        tag = tag.child(el().size(6., 6.).radius(3.).fill(dot).a11y_hidden());
    }
    if let Some(glyph) = glyph {
        tag = tag.child(super::icon(glyph, 12., ink).a11y_hidden());
    }
    tag.child(
        rune::text(words)
            .font(s.kit.ty.text_small_medium)
            .color(ink)
            .a11y_hidden(),
    )
}

/// A filled mark on a card. Its full words stay available when it narrows.
pub(crate) fn card_mark(
    words: &str,
    glyph: Option<(&'static Icon, Color)>,
    ink: Color,
    fill: Color,
) -> El {
    row()
        .min_w(0.)
        .shrink()
        .gap(CARD_MARK_GAP)
        .center_y()
        .px(CARD_MARK_INSET)
        .radius(CARD_MARK_RADIUS)
        .fill(fill)
        .role("label")
        .label(words)
        .help(words)
        .children(glyph.map(|(glyph, ink)| {
            super::icon(glyph, CARD_MARK_ICON, ink)
                .shrink_by(0.)
                .a11y_hidden()
        }))
        .child(
            rune::text(words.to_owned())
                .font(CARD_MARK_TEXT)
                .color(ink)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
}

pub fn disclosure(
    s: &App,
    words: &str,
    glyph: &'static Icon,
    expanded: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let text = words.to_owned();
    let ink = s.palette.ink;
    let icon_ink = s.palette.ink_3;
    Button::new(words)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .label_with(move |_, _| {
            row()
                .gap(S4)
                .center_y()
                .child(
                    rune::text(text)
                        .font(TextStyle::new(13., super::SEMIBOLD))
                        .color(ink),
                )
                .child(super::icon(glyph, 14., icon_ink))
        })
        .on_press(press)
        .build(&s.kit)
        .px(0.)
        .expanded(expanded)
}

pub(crate) fn icon_button(
    s: &App,
    words: impl Into<String>,
    glyph: &'static Icon,
    pressed: bool,
    enabled: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let button = IconButton::new(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .label(words)
        .disabled(!enabled)
        .on_press(press)
        .build(&s.kit)
        .checked(pressed);
    if pressed {
        button.fill(s.palette.sheet_2)
    } else {
        button
    }
}

pub(crate) fn switch(
    s: &App,
    words: impl Into<String>,
    checked: bool,
    enabled: bool,
    toggle: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    Switch::new(checked)
        .label(words)
        .hide_label()
        .control_size(ControlSize::Small)
        .flat()
        .disabled(!enabled)
        .on_toggle_tx(toggle)
        .build(&s.kit)
}
