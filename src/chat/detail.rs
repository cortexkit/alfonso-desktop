//! The header's detail control and its anchored, nonmodal panel.

use alfonso_core::panes::chat_detail::{self as rules, Control, Panel};
use rune::{Align, Cursor, El, Key, KeyEvent, Mods, Side, Span, TextStyle, Tx, col, el, row};
use rune_kit::ScrollBar;

use super::binding::ChatBinding;
use super::levels::{Detail, Kind, Level, Stretches, Width};
use crate::icons;
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{CONTROL_REGULAR, RADIUS_CONTROL, S2, S4, S8, S12, S16};
use crate::ui::{REGULAR, SEMIBOLD, icon, label};

const PANEL: &str = "chat-detail-panel";
const WIDTH: f32 = 380.;

pub(crate) struct Opened {
    pub pane: u64,
    pub advanced: bool,
    control: Control,
    stretches: bool,
    /// Where the pane's level and width are read and kept, as the control
    /// that opened the panel was bound.
    binding: ChatBinding,
}

impl Opened {
    pub fn new(pane: u64, binding: ChatBinding, advanced: bool) -> Self {
        Self {
            pane,
            advanced,
            control: Control::Levels,
            stretches: false,
            binding,
        }
    }
}

fn anchor(pane: u64) -> String {
    format!("chat-detail-anchor-{pane}")
}

pub fn open(s: &mut App, pane: u64, binding: ChatBinding, tx: &mut Tx) {
    s.windows.get_mut(tx.window_key()).work_search.leave();
    *s.windows.get_mut(tx.window_key()).chat_detail_open = Some(Opened::new(pane, binding, false));
    crate::ui::focus(tx, control_key(Control::Levels));
    tx.instant();
}

fn close(s: &mut App, tx: &mut Tx) {
    if let Some(opened) = s.windows.get_mut(tx.window_key()).chat_detail_open.take() {
        crate::ui::focus(tx, crate::holder::pane_key(opened.pane));
        tx.instant();
    }
}

fn panel(s: &App, which: impl Which, opened: &Opened) -> Option<Panel> {
    let window = s.windows.id_of(which);
    let (name, level) = opened.binding.described(s, window)?;
    let mut panel = Panel::new(
        &name,
        opened.binding.chosen(s, window),
        level,
        &s.chat_levels,
        opened.advanced,
    );
    // A level the person changed is described by that alone.
    if !panel.show_reset && !opened.binding.marks_drops() {
        panel.level_description = level.says_without_drops(&name, sentences::Language::English);
    }
    // Reset puts a level back to its defaults in every chat.
    panel.show_reset &= opened.binding.follows_person();
    Some(panel)
}

/// The panel's controls in the order Tab visits them.
fn tab_order(panel: &Panel, binding: &ChatBinding) -> Vec<Control> {
    let mut order = panel.tab_order();
    if !binding.follows_person() {
        order.retain(|control| matches!(control, Control::Levels | Control::Width));
    }
    order
}

/// The level an arrow goes to from `level`. The step that follows the
/// person's default is passed over in a chat that doesn't offer it.
fn step_level(level: Option<Level>, forward: bool, binding: &ChatBinding) -> Option<Level> {
    let next = rules::step_level(level, forward);
    if next.is_none() && !binding.follows_person() {
        return rules::step_level(None, forward);
    }
    next
}

fn control_key(control: Control) -> String {
    format!("chat-detail-{control:?}")
}

fn focus(s: &mut App, control: Control, tx: &mut Tx) {
    if let Some(opened) = &mut *s.windows.get_mut(tx.window_key()).chat_detail_open {
        opened.control = control;
    }
    let key = control_key(control);
    crate::ui::focus(tx, key.clone());
    if !matches!(
        control,
        Control::Levels | Control::Reset | Control::Width | Control::Advanced
    ) {
        tx.scroll_key_to(key, 0.5);
    }
}

/// The levels are the person's settings, shared by every window, so each
/// window's readers follow the change.
fn changed(s: &mut App, action: impl FnOnce(&mut super::levels::Levels) -> bool) {
    let mut levels = (*s.chat_levels).clone();
    if action(&mut levels) {
        *s.chat_levels = levels;
        for window in s.windows.ids() {
            s.sync_chat_panes(window);
        }
        let looks_only = s.windows.iter().any(|window| window.gate.looks_only());
        s.chat_levels_file.save(&s.chat_levels, looks_only);
    }
}

fn set_stretches(s: &mut App, level: Level, stretches: Stretches) {
    changed(s, |levels| {
        let mut view = levels.view(level);
        view.stretches = stretches;
        levels.set(level, view)
    });
}

fn activate(s: &mut App, control: Control, tx: &mut Tx) {
    let Some(opened) = s.windows.get(tx.window_key()).chat_detail_open.as_ref() else {
        return;
    };
    let Some(panel) = panel(s, tx.window_key(), opened) else {
        return;
    };
    let level = panel.level;
    match control {
        Control::Reset => {
            changed(s, |levels| levels.reset(level));
            focus(s, Control::Levels, tx);
        }
        Control::Advanced => {
            let opened = s
                .windows
                .get_mut(tx.window_key())
                .chat_detail_open
                .as_mut()
                .unwrap();
            opened.advanced = !opened.advanced;
            opened.stretches = false;
            focus(s, control, tx);
        }
        Control::Stretches => {
            let opened = s
                .windows
                .get_mut(tx.window_key())
                .chat_detail_open
                .as_mut()
                .unwrap();
            opened.stretches = !opened.stretches;
            focus(s, control, tx);
        }
        _ => {
            changed(s, |levels| {
                let mut view = levels.view(level);
                control.toggle(&mut view) && levels.set(level, view)
            });
            focus(s, control, tx);
        }
    }
}

/// Chat and window navigation must not consume the panel's keys.
pub fn key(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(opened) = s.windows.get(tx.window_key()).chat_detail_open.as_ref() else {
        return false;
    };
    if event.key == Key::Escape && event.mods == Mods::default() {
        close(s, tx);
        return true;
    }
    if event.mods.cmd || event.mods.ctrl || event.mods.logo || event.mods.alt {
        return false;
    }
    let Some(panel) = panel(s, tx.window_key(), opened) else {
        return false;
    };
    let (binding, control) = (opened.binding.clone(), opened.control);
    let window = s.windows.id_of(tx.window_key());
    let detail = panel.detail;
    match &event.key {
        Key::Tab => {
            let order = tab_order(&panel, &binding);
            let at = order.iter().position(|one| *one == control).unwrap_or(0);
            let offset = if event.mods.shift { order.len() - 1 } else { 1 };
            let next = order[(at + offset) % order.len()];
            if opened.stretches && next != control {
                s.windows
                    .get_mut(tx.window_key())
                    .chat_detail_open
                    .as_mut()
                    .unwrap()
                    .stretches = false;
            }
            focus(s, next, tx);
        }
        Key::Left | Key::Right if control == Control::Levels => {
            let level = step_level(detail.level, event.key == Key::Right, &binding);
            binding.set_level(s, window, level);
        }
        Key::Left | Key::Right if control == Control::Width => {
            let width = rules::step_width(detail.width, event.key == Key::Right);
            binding.choose(s, window, Detail { width, ..detail });
        }
        Key::Up | Key::Down if control == Control::Stretches => {
            let stretches = rules::step_stretches(panel.values.stretches, event.key == Key::Down);
            set_stretches(s, panel.level, stretches);
        }
        Key::Enter => activate(s, control, tx),
        Key::Text(space) if space == " " => activate(s, control, tx),
        _ => return true,
    }
    true
}

fn dot(s: &App, picked: Option<usize>, at: usize, large: bool) -> El {
    let p = &s.palette;
    let (on, off, ring) = if large {
        (16., 10., 4.5)
    } else {
        (11., 7., 3.)
    };
    if Some(at) == picked {
        el().size(on, on)
            .radius(on / 2.)
            .fill(p.sheet)
            .border(ring, p.picked_mark)
            .border_layout()
    } else {
        el().size(off, off)
            .radius(off / 2.)
            .fill(if picked.is_some_and(|picked| at < picked) {
                p.ink_2
            } else {
                p.ink_4
            })
    }
}

/// The header's control for pane `pane`: a dot for each level, and the
/// level's name, which opens the panel. Both read and keep the level and
/// width where `binding` says.
pub fn trailing(s: &InWindow, pane: u64, binding: &ChatBinding) -> El {
    let window = s.id();
    let detail = binding.drawn(s, window);
    let picked = Level::ALL
        .iter()
        .position(|level| *level == detail.level)
        .unwrap();
    let p = &s.palette;
    let mut dots = row()
        .role("radiogroup")
        .label(rules::TITLE)
        .focus_group()
        .center_y();
    for (at, level) in Level::ALL.into_iter().enumerate() {
        if at > 0 {
            dots = dots.child(
                el().w(8.)
                    .h(1.)
                    .fill(if at <= picked { p.ink_2 } else { p.rule_2 }),
            );
        }
        let binding = binding.clone();
        dots = dots.child(
            dot(s, Some(picked), at, false)
                .key(format!(
                    "level-{}",
                    level.name(sentences::Language::English).to_lowercase()
                ))
                .role("radio")
                .checked(at == picked)
                .label(level.name(sentences::Language::English))
                .help(level.name(sentences::Language::English))
                .focusable(true)
                .focus_selected(at == picked)
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut App| binding.set_level(s, window, Some(level))),
        );
    }
    let narrow = crate::panes::room(pane).is_some_and(|size| size[0] < 520.);
    let binding = binding.clone();
    row()
        .key(anchor(pane))
        .h(28.)
        .gap(S8)
        .px(S8)
        .center_y()
        .radius(8.)
        .hover(p.sheet_2)
        .child(dots)
        .children((!narrow).then(|| {
            row()
                .h(CONTROL_REGULAR)
                .center_y()
                .key("chat-detail-open")
                .role("button")
                .label(rules::TITLE)
                .focusable(true)
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut App, tx: &mut Tx| open(s, pane, binding.clone(), tx))
                .child(
                    label(
                        detail.level.name(sentences::Language::English),
                        12.,
                        REGULAR,
                        p.ink_2,
                    )
                    .nowrap(),
                )
        }))
}

/// One of the panel's controls, reachable by Tab. The keyboard's place shows
/// once, as Rune's own focus ring: a second outline drawn here stood inside
/// that ring and boxed the control twice.
fn control(which: Control, name: String, view: El) -> El {
    view.key(control_key(which)).label(name).focusable(true)
}

fn activate_control(panel: &Panel, which: Control, view: El) -> El {
    control(which, which.label(panel.level), view)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| activate(s, which, tx))
}

fn levels(s: &App, opened: &Opened, panel: &Panel) -> El {
    let p = &s.palette;
    let detail = panel.detail;
    let binding = opened.binding.clone();
    let picked = Level::ALL
        .iter()
        .position(|level| Some(*level) == detail.level);
    let follow = picked.is_none();
    let follows_person = binding.follows_person();
    let mut follow_dot = dot(s, follow.then_some(0), 0, true);
    if follow {
        follow_dot = follow_dot
            .focus_ring_for(control_key(Control::Levels), 2., 2., p.item_ring)
            .focus_ring_radius(10.);
    }
    let follow_row = {
        let binding = binding.clone();
        row()
            .min_h(28.)
            .min_w(0.)
            .shrink()
            .gap(S8)
            .px(3.)
            .center_y()
            .role("radio")
            .checked(follow)
            .label(rules::FOLLOW)
            .radius(6.)
            .hover(p.sheet_2)
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                let window = s.windows.id_of(tx.window_key());
                binding.set_level(s, window, None);
                focus(s, Control::Levels, tx);
            })
            .child(follow_dot)
            .child(
                label(rules::FOLLOW, 12., REGULAR, p.ink)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            )
    };
    let mut dots = row().h(16.).w_full().px(3.).center_y();
    let mut names = row().h(14.).w_full().center_y().justify_between();
    for (at, level) in Level::ALL.into_iter().enumerate() {
        if at > 0 {
            dots = dots.child(el().h(2.).grow(1.).fill(
                if picked.is_some_and(|picked| at <= picked) {
                    p.picked_mark
                } else {
                    p.rule_2
                },
            ));
        }
        let choose = {
            let binding = binding.clone();
            move |s: &mut App, tx: &mut Tx| {
                let window = s.windows.id_of(tx.window_key());
                binding.set_level(s, window, Some(level));
                focus(s, Control::Levels, tx);
            }
        };
        let selected = Some(at) == picked;
        let mut knob = dot(s, picked, at, true)
            .role("radio")
            .checked(selected)
            .label(level.name(sentences::Language::English))
            .cursor(Cursor::Pointer)
            .on_press(choose.clone());
        if selected {
            // While the keyboard is on the levels, the picked knob wears the
            // ring: the arrows move that knob, and a box around the whole
            // line read as a frame, not as the keyboard's place.
            knob = knob
                .focus_ring_for(control_key(Control::Levels), 2., 2., p.item_ring)
                .focus_ring_radius(10.);
        }
        dots = dots.child(knob);
        names = names.child(
            label(
                level.name(sentences::Language::English),
                11.,
                if selected { SEMIBOLD } else { REGULAR },
                if selected { p.ink } else { p.ink_3 },
            )
            .nowrap()
            .cursor(Cursor::Pointer)
            .a11y_hidden()
            .on_press(choose),
        );
    }
    control(
        Control::Levels,
        rules::LEVELS.into(),
        col()
            .role("radiogroup")
            .gap(S8)
            .children(follows_person.then_some(follow_row))
            .child(dots)
            .child(names),
    )
    .no_focus_ring()
}

fn line(s: &App, title: &str, tail: El) -> El {
    row()
        .min_h(32.)
        .w_full()
        .center_y()
        .gap(S12)
        .justify_between()
        .child(
            label(title, 13., REGULAR, s.palette.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(tail)
}

fn widths(s: &App, opened: &Opened, panel: &Panel) -> El {
    let detail = panel.detail;
    let binding = opened.binding.clone();
    let widths = Width::ALL;
    let picked = widths
        .iter()
        .position(|width| *width == detail.width)
        .unwrap();
    let labels = widths.map(|width| width.label(sentences::Language::English));
    let choices = labels
        .each_ref()
        .map(|name| crate::ui::kit::Choice::text(name));
    let view = crate::ui::kit::choice(
        s,
        control_key(Control::Width),
        rules::WIDTH,
        &choices,
        picked,
        move |s, ix, tx| {
            let width = widths[ix];
            let window = s.windows.id_of(tx.window_key());
            binding.choose(s, window, Detail { width, ..detail });
            focus(s, Control::Width, tx);
        },
    );
    line(
        s,
        rules::WIDTH,
        control(Control::Width, rules::WIDTH.into(), view),
    )
    .gap(S16)
}

fn toggler(s: &App, panel: &Panel, which: Control) -> Option<El> {
    let value = which.toggle_value(&panel.values)?;
    if matches!(which, Control::Show(_)) {
        let glyph = if value.on {
            &icons::EYE
        } else {
            &icons::EYE_OFF
        };
        return Some(
            crate::ui::kit::icon_button(
                s,
                which.label(panel.level),
                glyph,
                value.on,
                value.enabled,
                move |s, tx| activate(s, which, tx),
            )
            .key(control_key(which)),
        );
    }
    let switch = crate::ui::kit::switch(
        s,
        which.label(panel.level),
        value.on,
        value.enabled,
        move |s, tx| activate(s, which, tx),
    )
    .key(control_key(which));
    Some(match which {
        Control::Collapse(kind) if value.enabled => switch.help(
            kind.short_form(sentences::Language::English)
                .unwrap_or_default(),
        ),
        _ => switch,
    })
}

fn kinds(s: &App, panel: &Panel) -> El {
    let p = &s.palette;
    let heading = |name| {
        row()
            .w(58.)
            .center()
            .child(label(name, 11., REGULAR, p.ink_3).nowrap())
    };
    let table = col()
        .w_full()
        .border(1., p.rule)
        .border_layout()
        .radius(12.)
        .child(
            row()
                .h(32.)
                .gap(S8)
                .px(S8)
                .center_y()
                .child(el().grow(1.))
                .child(heading(rules::GROUP))
                .child(heading(rules::COLLAPSE)),
        );
    table.children(Kind::ALL.map(|kind| {
        let slot = |control| row().w(58.).center().children(toggler(s, panel, control));
        col()
            .child(el().h(1.).w_full().fill(p.rule).a11y_hidden())
            .child(
                row()
                    .h(35.)
                    .gap(S8)
                    .px(S8)
                    .center_y()
                    .children(toggler(s, panel, Control::Show(kind)))
                    .child(
                        label(
                            kind.label(sentences::Language::English),
                            12.,
                            REGULAR,
                            if panel.values.kind(kind).show {
                                p.ink
                            } else {
                                p.ink_3
                            },
                        )
                        .grow(1.)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                    )
                    .child(slot(Control::Group(kind)))
                    .child(slot(Control::Collapse(kind))),
            )
    }))
}

fn advanced(s: &App, opened: &Opened, panel: &Panel) -> El {
    let p = &s.palette;
    const SIZE: f32 = 12.;
    const CHEVRON: f32 = 14.;
    let choice_width = Stretches::ALL
        .iter()
        .map(|choice| {
            rune::text::measure(
                &choice.label(sentences::Language::English),
                &[],
                TextStyle::new(SIZE, REGULAR),
                None,
            )
            .0
        })
        .fold(0., f32::max)
        .ceil();
    let select = row()
        .w(choice_width + 2. * S8 + S4 + CHEVRON)
        .shrink_by(0.)
        .h(CONTROL_REGULAR)
        .radius(RADIUS_CONTROL)
        .px(S8)
        .gap(S4)
        .center_y()
        .role("button")
        .expanded(opened.stretches)
        .fill(p.sheet_2)
        .child(
            label(
                panel.values.stretches.label(sentences::Language::English),
                SIZE,
                REGULAR,
                p.ink,
            )
            .grow(1.)
            .min_w(0.)
            .shrink()
            .truncate(),
        )
        .child(icon(&icons::CHEVRONS_UP_DOWN, CHEVRON, p.ink_3));
    col()
        .gap(S12)
        .children(
            panel
                .advanced_note
                .as_ref()
                .map(|text| label(text.clone(), 12., REGULAR, p.ink_3).wrap()),
        )
        .child(kinds(s, panel))
        .child(
            col()
                .child(line(
                    s,
                    rules::STRETCHES,
                    activate_control(panel, Control::Stretches, select),
                ))
                .children(opened.stretches.then(|| {
                    let level = panel.level;
                    col()
                        .role("listbox")
                        .label(rules::STRETCHES)
                        .children(Stretches::ALL.map(|choice| {
                            row()
                                .h(26.)
                                .px(S8)
                                .center_y()
                                .role("option")
                                .label(choice.label(sentences::Language::English))
                                .checked(panel.values.stretches == choice)
                                .radius(RADIUS_CONTROL)
                                .hover(p.sheet_2)
                                .cursor(Cursor::Pointer)
                                .on_press(move |s: &mut App, tx: &mut Tx| {
                                    set_stretches(s, level, choice);
                                    s.windows
                                        .get_mut(tx.window_key())
                                        .chat_detail_open
                                        .as_mut()
                                        .unwrap()
                                        .stretches = false;
                                    focus(s, Control::Stretches, tx);
                                })
                                .child(label(
                                    choice.label(sentences::Language::English),
                                    SIZE,
                                    REGULAR,
                                    p.ink,
                                ))
                        }))
                }))
                .children(rules::Switch::ALL.map(|which| {
                    line(
                        s,
                        which.label(),
                        toggler(s, panel, Control::Switch(which)).unwrap(),
                    )
                })),
        )
}

pub fn draw(s: &App, which: impl Which, layer: &mut Vec<El>) {
    let Some(opened) = s.windows.get(which).chat_detail_open.as_ref() else {
        return;
    };
    if !opened.binding.shown(s, s.windows.id_of(which)) {
        return;
    }
    let Some(panel) = panel(s, which, opened) else {
        return;
    };
    let p = &s.palette;
    let summary = label(
        format!("{} {}", panel.level_caption, panel.level_description),
        12.,
        REGULAR,
        p.ink_2,
    )
    .spans(vec![Span {
        color: Some(p.ink),
        weight: Some(SEMIBOLD),
        ..Span::new(0, panel.level_caption.len())
    }])
    .grow(1.)
    .shrink()
    .min_w(0.)
    .wrap();
    let description = row()
        .min_h(48.)
        .gap(S8)
        .child(summary)
        .children(panel.show_reset.then(|| {
            crate::ui::action::compact(s, rules::RESET, None, true, |s, tx| {
                activate(s, Control::Reset, tx);
            })
            .key(control_key(Control::Reset))
        }));
    let disclosure = crate::ui::kit::disclosure(
        s,
        rules::ADVANCED,
        if opened.advanced {
            &icons::CHEVRON_DOWN
        } else {
            &icons::CHEVRON_RIGHT
        },
        opened.advanced,
        |s, tx| activate(s, Control::Advanced, tx),
    )
    .key(control_key(Control::Advanced));
    let contents = col()
        .padding(S16)
        .gap(S12)
        .child(
            col()
                .gap(S2)
                .child(label(rules::TITLE, 15., SEMIBOLD, p.ink))
                .child(
                    label(panel.subtitle.clone(), 12., REGULAR, p.ink_3)
                        .wrap_anywhere()
                        .min_w(0.)
                        .shrink(),
                ),
        )
        .child(levels(s, opened, &panel))
        .child(description)
        .child(widths(s, opened, &panel))
        .children(
            opened
                .binding
                .follows_person()
                .then(|| row().child(disclosure)),
        )
        .children(opened.advanced.then(|| advanced(s, opened, &panel)));
    // A transparent outside target dismisses without turning the panel into
    // a modal dialog or dimming the live chat behind it. It only closes the
    // panel, so it keeps the arrow, not the hand the window gives whatever
    // takes a press.
    layer.push(rune_kit::scrim_tx("chat-detail-outside", close).cursor(Cursor::Default));
    layer.push(crate::ui::floating(
        col()
            .key(PANEL)
            .anchored_fit(anchor(opened.pane), Side::Bottom, Align::End, 4.)
            .role("dialog")
            .label(rules::TITLE)
            .on_key_preview(key)
            .w(WIDTH)
            .min_h(0.)
            .shrink()
            .child(
                rune_kit::popover::fit_scroll(contents)
                    .key("chat-detail-scroll")
                    .scroll_bar(&s.kit)
                    .w_full()
                    .shrink()
                    .min_h(0.),
            ),
        p,
        12.,
    ));
}
