use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{Color, Cursor, El, GrowthSpec, Key, Live, TextStyle, Tx, col, el, row, text};

use alfonso_core::panes::settings::file_change::{ReviewView, program_review as rules};

use crate::dialog::{BODY_TAB, Dialog};
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{self, RADIUS_CARD, S4, S6, S8, S10, S12, S16};

pub(crate) struct ProgramSight {
    viewport: Live<[f32; 4]>,
    end: RefCell<Option<(u64, Live<[f32; 4]>)>>,
    read: Cell<Option<u64>>,
    overflow: Cell<Option<u64>>,
    needs_scroll: Option<u64>,
    last: Cell<Option<(u64, [[f32; 4]; 2])>>,
}

impl Default for ProgramSight {
    fn default() -> Self {
        Self {
            viewport: Live::new([0.; 4]),
            end: RefCell::new(None),
            read: Cell::new(None),
            overflow: Cell::new(None),
            needs_scroll: None,
            last: Cell::new(None),
        }
    }
}

pub(crate) fn viewport<'a>(s: &'a InWindow<'_>) -> &'a Live<[f32; 4]> {
    &s.window().panes.settings.program_review.viewport
}

/// The line at the list's end whose place says whether everything was in sight.
const END_MARK: f32 = 2.;

pub(super) fn end(s: &InWindow, list: u64) -> El {
    let mut end = s.window().panes.settings.program_review.end.borrow_mut();
    if end.as_ref().is_none_or(|(current, _)| *current != list) {
        *end = Some((list, Live::new([0.; 4])));
    }
    let Some((_, rect)) = end.as_ref() else {
        unreachable!()
    };
    el().key(format!("settings-program-end-{list}"))
        .w_full()
        .h(END_MARK)
        .a11y_hidden()
        .drawn_rect_into(rect)
}

pub(crate) fn frame_drawn(rt: &rune::Runtime<App>) {
    let s = &rt.state;
    let Some(which) = s.windows.id(rt.window_key()) else {
        return;
    };
    let window = s.windows.get(which);
    if !matches!(&*window.dialog, Some(Dialog::SettingsChange))
        || crate::shown::Shown::peek(&window.menu).is_some()
    {
        return;
    }
    let sight = &window.panes.settings.program_review;
    let end = sight.end.borrow();
    let Some((list, end)) = end.as_ref() else {
        return;
    };
    if s.data.settings_waiting.waiting.reading_programs() != Some(*list)
        || sight.read.get() == Some(*list)
    {
        return;
    }
    let drawn = [end.get(), sight.viewport.get()];
    let previous = sight.last.replace(Some((*list, drawn)));
    if rt.animating() && previous != Some((*list, drawn)) {
        return;
    }
    let [[_, y, w, h], [_, top, wide, high]] = drawn;
    if w <= 0. || h <= 0. || wide <= 0. || high <= 0. {
        return;
    }
    let bottom = (top + high).min(rt.viewport().1) + 1.;
    if y >= top.max(0.) && y + h <= bottom {
        sight.read.set(Some(*list));
        s.wake_for_poll();
    } else if y + h > bottom
        && sight.needs_scroll != Some(*list)
        && sight.overflow.replace(Some(*list)) != Some(*list)
    {
        s.wake_for_poll();
    }
}

pub(crate) fn review_read(s: &mut App, which: WindowId) -> bool {
    let sight = &s.windows.get(which).panes.settings.program_review;
    let read = sight.read.take();
    let overflow = sight
        .overflow
        .take()
        .filter(|list| sight.needs_scroll != Some(*list));
    if let Some(list) = overflow {
        s.windows
            .get_mut(which)
            .panes
            .settings
            .program_review
            .needs_scroll = Some(list);
    }
    let mut read_now = false;
    if let Some(list) = read {
        crate::shown::Shown::apply(&mut s.data.settings_waiting, |inbox| {
            read_now = inbox.waiting.saw_end(list);
            read_now
        });
    }
    overflow.is_some() || read_now
}

pub(super) fn needs_scroll(s: &InWindow, list: u64) -> bool {
    s.window().panes.settings.program_review.needs_scroll == Some(list)
}

pub(super) fn scroll(key: &Key, tx: &mut Tx) -> bool {
    const CONTENT: &str = "dialog-content";
    const LINE: f32 = 32.;
    match key {
        Key::PageDown => tx.scroll_page(CONTENT, 1),
        Key::PageUp => tx.scroll_page(CONTENT, -1),
        Key::Home => tx.scroll_to_instant(CONTENT, 0., 0.),
        Key::End => tx.scroll_to_bottom_instant(CONTENT),
        Key::Down => tx.scroll_by(CONTENT, 0., LINE),
        Key::Up => tx.scroll_by(CONTENT, 0., -LINE),
        _ => return false,
    }
    true
}

pub(super) fn blocks(s: &InWindow, review: &ReviewView) -> El {
    let list = review.list;
    let which = s.id();
    let container = col()
        .key(format!("settings-programs-{list}"))
        .w_full()
        .min_w(0.);
    if review.program_blocks.len() < 12 {
        container.children(
            review
                .program_blocks
                .iter()
                .enumerate()
                .map(|(at, model)| block(s, which, list, at, model)),
        )
    } else {
        let models = Rc::new(review.program_blocks.clone());
        container.growth(GrowthSpec::default()).virtual_rows(
            models.len(),
            180.,
            move |_: &App, at| Cow::Owned(format!("settings-program-{list}-{at}")),
            move |s: &App, at| block(s, which, list, at, &models[at]),
        )
    }
}

fn block(s: &App, which: WindowId, list: u64, at: usize, model: &rules::Block) -> El {
    let p = &s.palette;
    let heading = |value: &str| {
        text(value.to_owned())
            .font(scale::BODY)
            .color(p.ink)
            .min_w(0.)
            .wrap_anywhere()
    };
    let rows = |rows: &[rules::Row], part: usize, show_label: bool| {
        col()
            .w_full()
            .min_w(0.)
            .gap(S6)
            .children(rows.iter().enumerate().map(|(index, item)| {
                let key = (list, at, part, index);
                let row = col()
                    .w_full()
                    .min_w(0.)
                    .gap(S4)
                    .children(show_label.then(|| heading(&item.name)));
                row.child(values(s, which, key, item))
            }))
    };
    let content = col()
        .w_full()
        .min_w(0.)
        .padding(S12)
        .gap(S10)
        .radius(RADIUS_CARD)
        .fill(p.sheet_2)
        .role("group")
        .label(model.name.clone())
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .items_start()
                .child(
                    text(model.name.clone())
                        .font(scale::TITLE)
                        .color(p.ink)
                        .min_w(0.)
                        .shrink()
                        .wrap_anywhere(),
                )
                .children(model.badge.map(|badge| {
                    note(badge, scale::PROGRAM_BADGE, p.ink_2)
                        .px(S8)
                        .py(S4)
                        .radius(RADIUS_CARD)
                        .fill(p.raised)
                })),
        )
        .children(model.program.as_ref().map(|program| {
            col()
                .w_full()
                .min_w(0.)
                .gap(S4)
                .child(heading(&program.name))
                .child(values(s, which, (list, at, 0, 0), program))
                .children(
                    model
                        .same_path
                        .then(|| note("The same path, another file", scale::PROGRAM_NOTE, p.ink_2)),
                )
                .children(
                    model
                        .unchecked
                        .then(|| note(rules::UNCHECKED, scale::PROGRAM_NOTE, p.danger)),
                )
        }))
        .children((!model.options.is_empty()).then(|| {
            col()
                .gap(S4)
                .child(heading("Options"))
                .child(rows(&model.options, 1, false))
        }))
        .children((!model.variables.is_empty()).then(|| {
            col()
                .gap(S4)
                .child(heading("Variables"))
                .child(rows(&model.variables, 2, true))
        }))
        .children(
            model
                .starts
                .map(|starts| note(starts, scale::PROGRAM_NOTE, p.ink_2)),
        )
        .children(model.connects.map(|value| {
            note(
                format!("Connects to CortexKit: {value}"),
                scale::PROGRAM_NOTE,
                p.ink_2,
            )
        }))
        .children((!model.other.is_empty()).then(|| {
            col()
                .gap(S4)
                .children(
                    model
                        .badge
                        .map(|_| heading("Other settings of this program")),
                )
                .child(rows(&model.other, 3, true))
        }))
        .children(model.rights.then(|| {
            note(rules::RIGHTS, scale::PROGRAM_NOTE, p.ask_ink)
                .padding(S8)
                .fill(p.ask_wash)
                .radius(RADIUS_CARD)
        }));
    col()
        .key(format!("program-review-block-{at}"))
        .w_full()
        .min_w(0.)
        .pb(S12)
        .child(content)
}

type RowKey = (u64, usize, usize, usize);

fn values(s: &App, which: WindowId, key: RowKey, item: &rules::Row) -> El {
    if item.compare {
        row()
            .w_full()
            .min_w(0.)
            .gap(S16)
            .items_start()
            .child(value(s, which, key, item, false).w(0.).grow(1.).min_w(0.))
            .children((key.2 == 0).then(|| {
                crate::ui::icon(&crate::icons::ARROW_RIGHT, 13., s.palette.ink_3).a11y_hidden()
            }))
            .child(value(s, which, key, item, true).w(0.).grow(1.).min_w(0.))
    } else {
        value(s, which, key, item, true)
    }
}

fn value(
    s: &App,
    which: WindowId,
    (list, block, part, at): RowKey,
    item: &rules::Row,
    new: bool,
) -> El {
    let p = &s.palette;
    let identity = (list, block, part, at, new);
    let reveal = s
        .windows
        .get(which)
        .panes
        .settings
        .shown_program_values
        .contains(&identity);
    let side = if new { "After" } else { "Before" };
    let value = if new { &item.new } else { &item.old };
    let ink = if new { p.ink } else { p.ink_2 };
    let shown = value
        .as_ref()
        .map_or("not set", |value| value.shown(reveal));
    let hidden = value.as_ref().is_some_and(|value| value.hidden);
    col()
        .min_w(0.)
        .gap(S4)
        .children(
            item.compare
                .then(|| note(side, scale::PROGRAM_SIDE, p.ink_3)),
        )
        .child(
            text(shown.to_owned())
                .font(scale::CODE)
                .color(ink)
                .min_w(0.)
                .wrap_anywhere()
                .selectable(!hidden || reveal),
        )
        .children(hidden.then(|| {
            let label = if reveal { "Hide" } else { "Show" };
            let key = format!("program-value-{list}-{block}-{part}-{at}-{new}");
            let spoken = if item.compare {
                format!("{label} {}, {}", item.name, side.to_lowercase())
            } else {
                format!("{label} {}", item.name)
            };
            let button = row()
                .key(key)
                .self_start()
                .role("button")
                .label(spoken)
                .expanded(reveal)
                .focusable(true)
                .tab_index(BODY_TAB)
                .cursor(Cursor::Pointer)
                .child(note(label, scale::PROGRAM_NOTE, p.ink).selectable(false));
            crate::ui::pressable(button, move |s: &mut App, tx: &mut Tx| {
                if tx.key_repeat() {
                    return;
                }
                let values = &mut s
                    .windows
                    .get_mut(tx.window_key())
                    .panes
                    .settings
                    .shown_program_values;
                values.retain(|(shown, ..)| *shown == list);
                if !values.remove(&identity) {
                    values.insert(identity);
                }
            })
        }))
}

fn note(value: impl Into<String>, style: TextStyle, ink: Color) -> El {
    text(value.into())
        .font(style)
        .color(ink)
        .min_w(0.)
        .wrap_anywhere()
}
