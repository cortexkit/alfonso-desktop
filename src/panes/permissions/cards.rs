//! One permission card for the place, Fonso’s details, and saved keys.

use alfonso_core::panes::permissions::{
    Row,
    display::{self, Line, Query},
    everywhere::Standing,
};
use rune::{Color, El, TextHighlight, TextStyle, col, el, row, text};

use crate::palette::Palette;
use crate::state::App;
use crate::ui::scale::{
    BORDER_LINE, META, PERMISSION_NARROW, PERMISSION_TILE, RADIUS_CONTROL, RADIUS_PANEL, S2, S4,
    S6, S8, S12, S16, TEXT, TITLE,
};

pub(crate) struct Part<'a> {
    pub key: String,
    pub line: Line<'a>,
    pub control: Option<El>,
    pub help: Option<El>,
    pub copy: String,
    pub reached: bool,
    pub focusable: bool,
}

/// Where a line stands: at the head of a card, below it, or in a list that is
/// inside another card already and gets no box of its own.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Head,
    Extra,
    Listed,
}

/// The room that the highlight of a reached line leaves to the card's edge.
const EDGE: f32 = S6;

/// Printable ASCII fits this bound in the app’s fonts. Leave other strings
/// to the text shaper instead of measuring an unmounted row here.
pub(super) fn plain_line_fits(words: &str, style: TextStyle, room: f32) -> bool {
    words
        .bytes()
        .all(|byte| byte == b' ' || byte.is_ascii_graphic())
        && words.len() as f32 * style.size <= room
}

pub(super) fn known_height(items: &[Row], width: f32) -> Option<f32> {
    let (head, extras) = items.split_first()?;
    let narrow = width < PERMISSION_NARROW;
    let height = |item: &Row, is_head: bool| {
        if matches!(
            &item.standing,
            Some(Standing::Waiting { asks: true, .. } | Standing::No | Standing::Stopped { .. })
        ) {
            return None;
        }
        let line = item.presentation((!is_head).then_some(head));
        let mut room = width - 2. * (S16 + BORDER_LINE) - (PERMISSION_TILE + S12);
        // Reserve room for the widest caption and the date beside the text.
        room -= S12 + 2. * (S12 + BORDER_LINE) + display::REVOKE_ALL.len() as f32 * TEXT.size;
        if let Some(date) = line.date.filter(|_| !narrow) {
            room -= S12 + date.label.len() as f32 * META.size;
        }
        // An extra with a different title joins it to the scope in the same line.
        if !is_head && line.title.is_some() {
            return None;
        }
        let mut words = line
            .title
            .into_iter()
            .map(|text| (text, TITLE))
            .chain(std::iter::once((line.scope.as_str(), TEXT)))
            .chain(line.notes.iter().map(|note| (note.words.as_str(), TEXT)))
            .chain(
                line.date
                    .filter(|_| narrow)
                    .map(|date| (date.label.as_str(), META)),
            )
            .filter(|(words, _)| !words.is_empty());
        let text = words.try_fold(-S2, |height, (words, style)| {
            plain_line_fits(words, style, room).then_some(height + S2 + style.line_height)
        })?;
        let pad = if is_head { S12 } else { S4 };
        let minimum = PERMISSION_TILE + if is_head { 2. * S12 } else { 0. };
        Some(minimum.max(2. * pad + text))
    };
    let head_height = height(head, true)?;
    let extra_height = extras
        .iter()
        .try_fold(0., |total, item| Some(total + height(item, false)?))?;
    let divider = if extras.is_empty() {
        0.
    } else {
        BORDER_LINE + S8 + META.line_height + S6
    };
    Some(2. * BORDER_LINE + head_height + divider + extra_height)
}

pub(crate) fn draw(
    p: &Palette,
    key: String,
    mark: El,
    width: f32,
    query: &Query,
    head: Part<'_>,
    extras: Vec<Part<'_>>,
) -> El {
    let title = head.line.title.unwrap_or_default();
    let name = display::group_name(title, extras.len());
    let narrow = width < PERMISSION_NARROW;
    let inset = PERMISSION_TILE + S12;
    col()
        .key(key)
        .role("group")
        .label(name)
        .w_full()
        .min_w(0.)
        .shrink_by(0.)
        .px(EDGE)
        .fill(p.sheet)
        .radius(RADIUS_PANEL)
        .border(BORDER_LINE, p.rule)
        .border_layout()
        .child(part(p, query, narrow, head, Some(mark), Place::Head))
        .children((!extras.is_empty()).then(|| {
            col()
                .w_full()
                .min_w(0.)
                .pl(inset)
                .pb(S6)
                .child(
                    col()
                        .w_full()
                        .px(S16 - EDGE)
                        .child(el().h(BORDER_LINE).w_full().fill(p.rule).a11y_hidden())
                        .child(marked(display::ALSO_ALLOWED, META, p.ink_3, p, query).pt(S8)),
                )
                .children(
                    extras
                        .into_iter()
                        .map(|one| part(p, query, narrow, one, None, Place::Extra)),
                )
        }))
}

/// The part of the line `key` that carries its highlight.
pub(crate) fn face_key(key: &str) -> String {
    format!("{key}-face")
}

/// The same line without a card, for a list that stands in one.
pub(crate) fn listed(p: &Palette, mark: El, width: f32, item: Part<'_>) -> El {
    let narrow = width < PERMISSION_NARROW;
    part(
        p,
        &Query::default(),
        narrow,
        item,
        Some(mark),
        Place::Listed,
    )
}

fn part(
    p: &Palette,
    query: &Query,
    narrow: bool,
    item: Part<'_>,
    mark: Option<El>,
    place: Place,
) -> El {
    let named = place != Place::Extra;
    let Part {
        key,
        line,
        control,
        help,
        copy,
        reached,
        focusable,
    } = item;
    let exact = line.date.map(|date| {
        marked(&date.label, META, p.ink_3, p, query)
            .help(date.exact.clone())
            .description(date.exact.clone())
    });
    let (date_below, date_beside) = if narrow { (exact, None) } else { (None, exact) };
    let scope = match (named, line.title, line.scope.is_empty()) {
        (false, Some(title), false) => format!("{title} · {}", line.scope),
        (false, Some(title), true) => title.to_owned(),
        _ => line.scope,
    };
    let layout =
        row()
            .w_full()
            .min_w(0.)
            .gap(S12)
            .center_y()
            .children(mark.map(|mark| {
                if place == Place::Listed {
                    return mark.shrink_by(0.);
                }
                el().size(PERMISSION_TILE, PERMISSION_TILE)
                    .key(format!("{key}-mark"))
                    .shrink_by(0.)
                    .center()
                    .a11y_hidden()
                    .radius(RADIUS_CONTROL)
                    .fill(p.sheet_2)
                    .child(mark)
            }))
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .gap(S2)
                    .children(line.title.filter(|_| named).map(|title| {
                        let font = if place == Place::Head { TITLE } else { TEXT };
                        marked(title, font, p.ink, p, query)
                    }))
                    .children((!scope.is_empty()).then(|| {
                        marked(&scope, TEXT, if named { p.ink_3 } else { p.ink }, p, query)
                    }))
                    .children(line.notes.iter().map(|note| {
                        marked(
                            &note.words,
                            TEXT,
                            if note.warning {
                                p.page_warning
                            } else {
                                p.ink_2
                            },
                            p,
                            query,
                        )
                    }))
                    .children(help)
                    .children(date_below),
            )
            .children(date_beside.map(|date| date.nowrap().shrink_by(0.)))
            .children(control.map(|control| control.shrink_by(0.)));
    let menu = key.clone();
    let keyboard = key.clone();
    let highlight = face_key(&key);
    let mouse = copy.clone();
    // The highlight keeps the same distance to the card on every side, while
    // the words of a head and of its extras keep their column.
    let (side, above, minimum) = match place {
        Place::Head => (S16 - EDGE, S8, PERMISSION_TILE + 2. * S8),
        Place::Extra => (S16 - EDGE, S4, PERMISSION_TILE),
        Place::Listed => (0., S4, PERMISSION_TILE),
    };
    let face = col()
        .key(highlight)
        .w_full()
        .min_w(0.)
        .min_h(minimum)
        .justify_center()
        .px(side)
        .py(above)
        .radius(RADIUS_CONTROL)
        .child(layout);
    let face = if reached {
        face.fill(p.picked_wash)
    } else {
        face
    };
    let line = col()
        .key(key)
        .w_full()
        .min_w(0.)
        .py(if place == Place::Head { S12 - S8 } else { 0. })
        .child(face)
        .on_secondary_press(move |s: &mut App, _, tx| copy_menu(s, tx, &menu, &mouse));
    if focusable {
        line.focusable(true)
            .tab_index(-1)
            .keyboard_focus_only()
            .on_key(move |s: &mut App, ev, tx| {
                if copies(ev) {
                    copy_menu(s, tx, &keyboard, &copy);
                    true
                } else {
                    false
                }
            })
    } else {
        line
    }
}

fn marked(words: &str, font: rune::TextStyle, ink: Color, p: &Palette, query: &Query) -> El {
    let marks = query
        .marks(words)
        .map(|hit| TextHighlight::new(hit, p.found_text))
        .collect::<Vec<_>>();
    text(words.to_owned())
        .font(font)
        .color(ink)
        .min_w(0.)
        .shrink()
        .wrap_anywhere()
        .text_highlights(marks)
}

pub(super) fn copy_menu(s: &mut App, tx: &mut rune::Tx, key: &str, copy: &str) {
    crate::menu::Opened::new(
        key.to_owned(),
        "Permission commands",
        vec![crate::menu::Item::copy("Copy details", copy.to_owned())],
    )
    .highlight_first()
    .show(s, tx);
}

pub(super) fn copies(ev: &rune::KeyEvent) -> bool {
    (ev.mods.ctrl || ev.mods.cmd)
        && !ev.mods.alt
        && !ev.mods.shift
        && matches!(&ev.key, rune::Key::Text(key) if key.eq_ignore_ascii_case("c"))
}

pub(super) fn disabled(p: &Palette, key: String, caption: &str, spoken: String) -> El {
    el().key(key)
        .role("button")
        .label(spoken)
        .disabled(true)
        .child(
            super::button_face(caption, false, p)
                .opacity(0.5)
                .a11y_hidden(),
        )
}

pub(super) fn describe(control: El, status: Option<&str>) -> El {
    match status {
        Some(words) => control.help(words.to_owned()).description(words.to_owned()),
        None => control,
    }
}
