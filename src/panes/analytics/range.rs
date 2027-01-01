//! The Analytics date button and window-level calendar anchored beneath it.

use alfonso_core::analytics::{Span, range as rules};
use chrono::{Datelike, NaiveDate, Offset as _};
use rune::{Align, Color, Cursor, Cx, El, Key, KeyEvent, Mods, Side, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, ScrollBar};

use super::{at, line};
use crate::state::{InWindow, Which};
use crate::ui::scale::{S2, S4, S8, S10, S12};
use crate::{
    icons,
    state::App,
    ui::{REGULAR, SEMIBOLD, icon},
    views::Component,
};

const PANEL: &str = "analytics-range-panel";
const SCROLL: &str = "analytics-range-scroll";
const NARROW: f32 = 620.;
const QUICK_W: f32 = 172.;
const PAD: f32 = 18.;
const DAY_H: f32 = 38.;

pub(super) struct Opened {
    pane: u64,
    calendar: rules::Calendar,
    narrow: bool,
    hovered: Option<NaiveDate>,
    previous: crate::title_panel::Focus,
}

/// The calendar open in the window `which`. Another window that shows the
/// same page opens its own.
fn held(s: &App, which: impl Which) -> Option<&Opened> {
    s.windows.get(which).panes.analytics.range.as_ref()
}

fn held_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    s.windows.get_mut(which).panes.analytics.range.as_mut()
}

/// The pane the calendar of the window `which` was opened from, while the
/// window shows it. A different Analytics pane alone must not trigger a new
/// date lookup.
pub(crate) fn open_pane(s: &App, which: impl Which) -> Option<u64> {
    let pane = held(s, which)?.pane;
    let shown = s.shown_panes(which);
    shown
        .contains(&(pane, Component::Analytics))
        .then_some(pane)
}

fn limits(s: &App) -> rules::Limits {
    rules::Limits {
        today: at(s).date_naive(),
        earliest: s.data.analytics.first_recorded_day(&s.zone()),
    }
}

fn trigger(pane: u64) -> String {
    format!("analytics-{pane}-range")
}

fn quick_key(i: usize) -> String {
    format!("analytics-range-quick-{i}")
}

pub(super) fn day_key(day: NaiveDate) -> String {
    format!("analytics-range-day-{day}")
}

/// As high as the title bar's buttons.
const BUTTON_H: f32 = 30.;

fn button_look(s: &InWindow) -> Button {
    let p = &s.palette;
    let span = s.data.analytics.span;
    let today = at(s).date_naive();
    let words = span.button_words(today);
    let dates = span.button_dates(today);
    let name = span.quick_name();
    let (ink, quiet) = (p.ink, p.ink_3);
    Button::new(words)
        .expanded(held(s, s.id()).is_some())
        .label_with(move |_, _| {
            let dates = line(
                dates,
                13.,
                if name.is_some() { REGULAR } else { SEMIBOLD },
                if name.is_some() { quiet } else { ink },
            );
            row()
                .center_y()
                .gap(S8)
                .child(icon(&icons::CALENDAR, 16., quiet))
                .children(name.map(|name| line(name, 13., SEMIBOLD, ink)))
                .child(dates.min_w(0.).shrink().truncate())
                .child(icon(&icons::CHEVRON_DOWN, 13., quiet))
                .min_w(0.)
                .shrink()
        })
}

pub(super) fn button(s: &InWindow, pane: u64, note: Option<&str>) -> El {
    button_look(s)
        .on_press(move |s: &mut App, tx: &mut Tx| open(s, pane, tx))
        .build(&s.kit)
        .key(trigger(pane))
        .description(note.unwrap_or_default())
        .press_on_return()
        .has_popup(rune::HasPopup::Dialog)
        .h(BUTTON_H)
        .min_w(0.)
        .shrink()
        .border_layout()
        // The span is a value the person picks: white on the page's grey,
        // like the other fields.
        .radius(7.)
        .fill(s.palette.raised)
}

/// The date button between its two arrows, which move the span by its own
/// length. The three wrap as one when the tabs' line has no room for them.
pub(super) fn controls(s: &InWindow, pane: u64, note: Option<&str>) -> El {
    let left = rules::Step::LEFT;
    let waiting = if s.data.analytics.tab == alfonso_core::analytics::Tab::Runs {
        super::runs::wait(s, s.id())
    } else {
        s.data.analytics.waiting()
    };
    let reading = waiting == alfonso_core::analytics::Waiting::Reading && reading_room(pane);
    row()
        .center_y()
        .gap(S8)
        .min_w(0.)
        .shrink()
        .children(reading.then(|| {
            row()
                .absolute(-READING_ROOM, 0.)
                .w(READING_ROOM - S8)
                .h(BUTTON_H)
                .justify_end()
                .center_y()
                .child(
                    rune::text("Reading…")
                        .font(crate::ui::scale::META)
                        .color(s.palette.ink_3)
                        .nowrap()
                        .role("status"),
                )
        }))
        .child(step_button(s, pane, left))
        .child(button(s, pane, note))
        .child(step_button(s, pane, left.other()))
}

const READING_ROOM: f32 = 58.;

fn reading_room(pane: u64) -> bool {
    let drawn = |key: String| rune::memo::layout_with(&key, |rect| rect);
    let Some(([arrow_x, top, _, h], [left, ..])) =
        drawn(step_key(pane, rules::Step::LEFT)).zip(drawn(super::tab_row_key(pane)))
    else {
        return false;
    };
    // The date controls can wrap under the tabs. Use only the gap on the
    // arrow's own line so the label never covers a tab or squeezes the date.
    let occupied = drawn(super::tab_list_key(pane))
        .filter(|[_, y, _, height]| *y < top + h && *y + height > top)
        .map_or(left, |[x, _, width, _]| x + width);
    arrow_x - occupied >= READING_ROOM
}

fn step_key(pane: u64, step: rules::Step) -> String {
    let way = match step {
        rules::Step::Earlier => "earlier",
        rules::Step::Later => "later",
    };
    format!("analytics-{pane}-range-{way}")
}

/// An arrow beside the date button. Its tooltip names the span it moves
/// to; it is disabled where the span can't move that way.
fn step_button(s: &App, pane: u64, step: rules::Step) -> El {
    let limits = limits(s);
    let to = s.data.analytics.span.stepped(step, limits);
    let button = IconButton::new(if step == rules::Step::LEFT {
        &icons::CHEVRON_LEFT
    } else {
        &icons::CHEVRON_RIGHT
    })
    .variant(IconButtonVariant::GhostMuted)
    .label(step.name())
    .disabled(to.is_none());
    let button = match to {
        Some(span) => button.help(span.button_words(limits.today)),
        None => button,
    };
    button
        .on_press(move |s: &mut App, tx: &mut Tx| step_span(s, step, tx))
        .build(&s.kit)
        .key(step_key(pane, step))
        .w(BUTTON_H)
        .h(BUTTON_H)
        .border_layout()
}

/// Moves the span one step, as an arrow beside the date button does. The
/// span moved to is applied as a pick in the calendar is, so it is kept
/// and read the same way.
pub(super) fn step_span(s: &mut App, step: rules::Step, tx: &mut Tx) {
    if let Some(span) = s.data.analytics.span.stepped(step, limits(s)) {
        apply(s, span, tx);
    }
}

pub(super) fn open(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if held(s, window).is_some() {
        close(s, tx);
        return;
    }
    let calendar = rules::Calendar::open(s.data.analytics.span, limits(s));
    s.windows.get_mut(window).panes.analytics.range = Some(Opened {
        pane,
        calendar,
        narrow: false,
        previous: crate::title_panel::Focus::capture(tx),
        hovered: None,
    });
    s.data.analytics.request_first_recorded();
    focus(&calendar, tx);
}

fn close(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if held(s, window).is_some()
        && let Some(opened) = s.windows.get_mut(window).panes.analytics.range.take()
    {
        opened.previous.restore(tx);
    }
}

fn apply(s: &mut App, span: Span, tx: &mut Tx) {
    if span != s.data.analytics.span {
        s.data.analytics.set_span(span);
    }
    close(s, tx);
}

fn focus(calendar: &rules::Calendar, tx: &mut Tx) {
    let key = match calendar.focus {
        rules::Focus::Quick => quick_key(calendar.quick),
        rules::Focus::Calendar => day_key(calendar.cursor),
    };
    tx.instant();
    crate::ui::focus(tx, key);
}

fn pick(s: &mut App, day: NaiveDate, tx: &mut Tx) {
    let limits = limits(s);
    if let Some(picker) = held_mut(s, tx.window_key()) {
        if let Some(span) = picker.calendar.pick(day, limits) {
            apply(s, span, tx);
        } else {
            focus(&picker.calendar, tx);
        }
    }
}

pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    if open_pane(s, window).is_none() {
        return false;
    }
    let limits = limits(s);
    let no_mods = Mods::default();
    if ev.mods != no_mods
        && ev.mods
            != (Mods {
                shift: true,
                ..no_mods
            })
    {
        return false;
    }
    let Some(picker) = held_mut(s, window) else {
        return false;
    };
    if ev.key == Key::Escape {
        close(s, tx);
    } else if ev.key == Key::Tab {
        picker.calendar.tab();
        focus(&picker.calendar, tx);
    } else if ev.key == Key::Enter || matches!(&ev.key, Key::Text(text) if text == " ") {
        if !tx.key_repeat() {
            if picker.calendar.focus == rules::Focus::Quick {
                let span = Span::QUICK[picker.calendar.quick];
                apply(s, span, tx);
            } else {
                let day = picker.calendar.cursor;
                pick(s, day, tx);
            }
        }
    } else if picker.calendar.focus == rules::Focus::Quick {
        if matches!(ev.key, Key::Up | Key::Down) {
            picker.calendar.step_quick(ev.key == Key::Down);
            focus(&picker.calendar, tx);
        }
    } else {
        use rules::Motion::*;
        let motion = match ev.key {
            Key::Left => Left,
            Key::Right => Right,
            Key::Up => Up,
            Key::Down => Down,
            Key::PageUp => PageUp,
            Key::PageDown => PageDown,
            Key::Home => Home,
            Key::End => End,
            _ => return true,
        };
        let stretch = ev.mods.shift && matches!(motion, Left | Right | Up | Down);
        picker
            .calendar
            .move_cursor(motion, stretch, limits, picker.narrow);
        focus(&picker.calendar, tx);
    }
    true
}

pub(crate) fn draw(s: &App, which: impl Which, cx: &Cx<App>, layer: &mut Vec<El>) {
    let id = s.windows.id_of(which);
    let (Some(opened), Some(_)) = (held(s, id), open_pane(s, id)) else {
        return;
    };
    let window = crate::title_panel::size(cx).map_or(960., |[w, _]| w);
    let narrow = window < NARROW;
    let width = (if narrow { 320_f32 } else { 760_f32 }).min((window - 20.).max(1.));
    let calendar = opened.calendar;
    let limits = limits(s);
    let applied = s.data.analytics.span;
    let panels = if narrow { 1. } else { 2. };
    let calendar_w = width - 2. - if narrow { 0. } else { QUICK_W + 1. };
    let cell = ((calendar_w - 2. * PAD - (panels - 1.) * PAD) / (panels * 7.)).floor();
    let months = calendar.months(narrow).collect::<Vec<_>>();
    let band = calendar.band(applied, limits);
    let (footer, warning) = calendar.footer(applied, limits, narrow);
    let pane = opened.pane;
    let zone_note = if super::zone_fits(
        cx.layout_size(&super::header_key(pane)),
        cx.layout_size(&super::header_ideal_key(pane)),
    ) {
        None
    } else {
        Some(
            super::rules::frame(&s.data.analytics, at(s).offset().fix().local_minus_utc())
                .time_note,
        )
    };
    let p = &s.palette;
    let grid = col()
        .min_w(0.)
        .w(calendar_w)
        .child(
            row()
                .padding(PAD)
                .gap(PAD)
                .children(months.iter().enumerate().map(|(i, day)| {
                    month(
                        s,
                        Month {
                            first: *day,
                            cell,
                            earlier: i == 0,
                            later: i + 1 == months.len(),
                            narrow,
                            limits,
                            band,
                            calendar,
                        },
                    )
                })),
        )
        .child(el().h(1.).w_full().fill(p.rule))
        .child(
            row()
                .min_h(40.)
                .px(PAD)
                .center_y()
                .gap(S10)
                .w_full()
                .min_w(0.)
                .child(
                    line(
                        footer,
                        13.,
                        REGULAR,
                        if warning { p.page_warning } else { p.ink },
                    )
                    .min_w(0.)
                    .shrink()
                    .wrap(),
                )
                .children((!narrow).then(|| el().grow(1.).min_w(0.)))
                .children((!narrow).then(|| line(calendar.hint(limits), 12., REGULAR, p.ink_3))),
        )
        .children(zone_note.map(|note| {
            line(note, 11.5, REGULAR, p.ink_3)
                .key("analytics-range-zone")
                .mx(PAD)
                .pb(S12)
                .min_w(0.)
                .wrap()
        }));
    let choices = quick_spans(s, narrow, calendar, applied);
    let contents = if narrow {
        col()
            .child(choices)
            .child(el().w_full().h(1.).fill(p.rule))
            .child(grid)
    } else {
        row()
            .items_stretch()
            .child(choices)
            .child(el().w(1.).fill(p.rule))
            .child(grid)
    };
    // Match the Chat detail panel: anchored to the control, with a transparent
    // outside target that dismisses without activating the controls underneath.
    // It only closes the panel, so it keeps the arrow, not the hand the window
    // gives whatever takes a press.
    layer.push(rune_kit::scrim_tx("analytics-range-outside", close).cursor(Cursor::Default));
    let panel = col()
        .key(PANEL)
        .role("dialog")
        .label(super::rules::TITLE)
        .on_key_preview(key)
        .anchored_fit(trigger(opened.pane), Side::Bottom, Align::End, 6.)
        .w(width)
        .min_h(0.)
        .shrink()
        // No clip here: Rune clips a node's own shadow with its children,
        // and this panel's shadow is what lifts it off the page.
        .on_layout_tx(move |s: &mut App, _, _| {
            // The last frame of a window that has just closed is laid out too.
            if s.windows.has(id)
                && held(s, id).is_some_and(|opened| opened.narrow != narrow)
                && let Some(opened) = held_mut(s, id)
            {
                opened.narrow = narrow;
            }
        })
        .child(
            rune_kit::popover::fit_scroll(contents)
                .key(SCROLL)
                .scroll_bar(&s.kit)
                .w_full()
                .min_h(0.)
                .shrink(),
        );
    // The panel floats as the menus and the title bar's panels do: the
    // raised surface and a shadow, with no outline of its own.
    layer.push(crate::ui::floating(panel, p, 14.));
}

fn quick_spans(s: &App, narrow: bool, calendar: rules::Calendar, applied: Span) -> El {
    let choice = |i: usize| {
        let span = Span::QUICK[i];
        let selected = calendar.anchor.is_none() && applied == span;
        let name = span.quick_name().expect("a quick span has a name");
        let p = &s.palette;
        let (ink, quiet) = (p.ink, p.ink_3);
        let view = Button::new(name)
            .variant(ButtonVariant::GhostMuted)
            .label_with(move |_, _| {
                row()
                    .w_full()
                    .min_w(0.)
                    .center_y()
                    .gap(S4)
                    .child(line(
                        name,
                        13.,
                        if selected { SEMIBOLD } else { REGULAR },
                        if selected { ink } else { quiet },
                    ))
                    .children((!narrow).then(|| el().grow(1.).min_w(0.)))
                    .children((!narrow && selected).then(|| icon(&icons::CHECK, 14., quiet)))
            })
            .on_press(move |s: &mut App, tx: &mut Tx| apply(s, span, tx))
            .build(&s.kit)
            .key(quick_key(i))
            .tab_index(-1)
            .preserve_focus_on_press(true)
            .focus_selected(selected)
            .h(32.)
            .border_layout();
        if selected { view.fill(p.sheet_3) } else { view }
    };
    if narrow {
        col().padding(S10).gap(S4).children(
            [0..3, 3..5, 5..7]
                .into_iter()
                .map(|indices| row().flex_wrap().gap(S4).children(indices.map(choice))),
        )
    } else {
        col()
            .w(QUICK_W)
            .padding(S10)
            .gap(S2)
            .children((0..Span::QUICK.len()).map(|i| choice(i).w_full()))
    }
}

#[derive(Clone, Copy)]
struct Month {
    first: NaiveDate,
    cell: f32,
    earlier: bool,
    later: bool,
    narrow: bool,
    limits: rules::Limits,
    band: rules::Dates,
    calendar: rules::Calendar,
}

fn month(s: &App, model: Month) -> El {
    let p = &s.palette;
    let arrow = |forward: bool, visible: bool| {
        if !visible {
            return el().w(24.);
        }
        IconButton::new(if forward {
            &icons::CHEVRON_RIGHT
        } else {
            &icons::CHEVRON_LEFT
        })
        .label(if forward {
            rules::LATER
        } else {
            rules::EARLIER
        })
        .variant(IconButtonVariant::GhostMuted)
        .disabled(!model.calendar.can_turn(forward, model.limits, model.narrow))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let limits = limits(s);
            if let Some(picker) = held_mut(s, tx.window_key()) {
                picker.calendar.turn(forward, limits, picker.narrow);
                focus(&picker.calendar, tx);
            }
        })
        .build(&s.kit)
        .key(if forward {
            "analytics-range-later"
        } else {
            "analytics-range-earlier"
        })
        .tab_index(-1)
        .preserve_focus_on_press(true)
        .border_layout()
    };
    col()
        .w(model.cell * 7.)
        .gap(S2)
        .child(
            row()
                .w_full()
                .h(26.)
                .center_y()
                .justify_between()
                .child(arrow(false, model.earlier))
                .child(
                    line(rules::month_words(model.first), 14., SEMIBOLD, p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(arrow(true, model.later)),
        )
        .child(row().h(DAY_H).children(rules::WEEKDAYS.map(|name| {
            el().w(model.cell)
                .h(DAY_H)
                .center()
                .child(line(name, 12., REGULAR, p.ink_3))
        })))
        .children(rules::month_cells(model.first).into_iter().map(|week| {
            row().children(week.map(|day| {
                day.map_or_else(
                    || el().w(model.cell).h(DAY_H),
                    |day| day_cell(s, model, day),
                )
            }))
        }))
}

fn day_cell(s: &App, model: Month, day: NaiveDate) -> El {
    use rules::DayMark;
    let p = &s.palette;
    let off = model.limits.unavailable(day).is_some();
    let mark = if off {
        DayMark::Outside
    } else {
        DayMark::of(model.band, day)
    };
    let focus = model.calendar.focus == rules::Focus::Calendar && model.calendar.cursor == day;
    let endpoint = matches!(mark, DayMark::Only | DayMark::First | DayMark::Last);
    let anchor = model
        .calendar
        .anchor
        .filter(|&day| model.limits.unavailable(day).is_none());
    let preview = endpoint && anchor.is_some_and(|first| first != day);
    let filled = endpoint && !preview;
    let rim = if focus {
        p.item_ring
    } else if preview {
        p.picked_rule_strong
    } else if day == model.limits.today {
        p.rule_2
    } else {
        Color::TRANSPARENT
    };
    let diameter = model.cell.min(DAY_H);
    let half = model.cell / 2.;
    let band = match mark {
        DayMark::First => Some((half, half)),
        DayMark::Last => Some((0., half)),
        DayMark::Inside => Some((0., model.cell)),
        _ => None,
    };
    let view = el()
        .key(day_key(day))
        .w(model.cell)
        .h(DAY_H)
        .center()
        .role("button")
        .label(mark.spoken(day))
        .focusable(!off)
        .tab_index(-1)
        .no_focus_ring()
        .focus_selected(mark != DayMark::Outside)
        .on_hover_change(move |s: &mut App, over, tx| {
            if let Some(shown) = held_mut(s, tx.window_key()) {
                // A leave can be delivered after a neighbouring cell enters.
                shown.hover_day(day, over);
            }
        })
        .children(band.map(|(left, width)| {
            el().absolute(left, 0.)
                .w(width)
                .h(DAY_H)
                .fill(p.picked_wash)
        }))
        .child(
            el().w(diameter)
                .h(diameter)
                .radius(diameter / 2.)
                .center()
                .border(1., rim)
                .border_layout()
                .fill(if filled {
                    p.picked_mark
                } else {
                    Color::TRANSPARENT
                })
                .child(line(
                    day.day().to_string(),
                    13.,
                    if endpoint || day == model.limits.today {
                        SEMIBOLD
                    } else {
                        REGULAR
                    },
                    if filled {
                        p.sheet
                    } else if off {
                        p.faint_words()
                    } else {
                        p.ink
                    },
                )),
        );
    if off {
        view.disabled(true)
    } else {
        view.cursor(Cursor::Pointer)
            .on_press(move |s: &mut App, tx: &mut Tx| pick(s, day, tx))
    }
}

impl Opened {
    fn hover_day(&mut self, day: NaiveDate, over: bool) {
        if over {
            self.hovered = Some(day);
            self.calendar.hover(Some(day));
        } else if self.hovered == Some(day) {
            self.hovered = None;
            self.calendar.hover(None);
        }
    }
}

pub(crate) fn scene(s: &mut App, kind: &str) {
    let Some((pane, _)) = s
        .shown_panes(s.windows.first_id())
        .into_iter()
        .find(|(_, component)| *component == Component::Analytics)
    else {
        return;
    };
    let day = |year, month, day| NaiveDate::from_ymd_opt(year, month, day).expect("a scene date");
    let first = day(2026, 11, 3);
    let last = day(2026, 11, 14);
    if kind == "closed" {
        return;
    }
    if let Some(span) = match kind {
        "custom" => Some(rules::Dates::ordered(first, last).span()),
        "today" => Some(Span::Today),
        "yesterday" => Some(Span::Yesterday),
        _ => None,
    } {
        s.data.analytics.set_span(span);
        return;
    }
    let limits = limits(s);
    let shown = if kind == "earliest" {
        rules::Dates::ordered(day(2026, 2, 6), day(2026, 2, 19)).span()
    } else {
        s.data.analytics.span
    };
    let mut calendar = rules::Calendar::open(shown, limits);
    match kind {
        "picking" => {
            calendar.pick(first, limits);
            calendar.hover(Some(last));
        }
        "earliest" => {
            calendar.pick(day(2026, 2, 6), limits);
            calendar.hover(Some(day(2026, 2, 19)));
        }
        "limit" => {
            calendar.pick(day(2025, 11, 1), limits);
            calendar.hover(Some(limits.today));
        }
        _ => {}
    }
    s.windows.scene_mut().panes.analytics.range = Some(Opened {
        pane,
        calendar,
        narrow: false,
        previous: Default::default(),
        hovered: None,
    });
}
