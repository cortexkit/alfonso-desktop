//! Draws the reader for a part of the context: its heading, what it says
//! while reading and after a failed read, and its two layouts. A part is
//! either blocks one under another (the system prompt, the user profile) or
//! several entries, shown as a list with the picked entry beside it (tools,
//! project docs).

use alfonso_core::context_parts::{Body, ENTRY_HINT, Entry, Part, RETRY_HINT, size, summary};
use rune::{Color, Cursor, El, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::{ScrollBar as _, markdown::Markdown};

use super::{Opened, State, retry, select};
use crate::state::InWindow;
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{S6, S8, S10, S16};
use crate::ui::tables::id_of;
use crate::{
    dialog::{BODY_TAB, Foot, Frame, Ground, Head, Hint, SURFACE},
    panes::LINE_HEIGHT,
    state::App,
    ui::REGULAR,
};

mod body;

pub(super) const LIST: &str = "context-part-list";
pub(super) const DETAIL: &str = "context-part-detail";
pub(super) fn entry_key(at: usize) -> String {
    format!("context-part-entry-{at}")
}

pub(in crate::dialog) fn draw(s: &InWindow, view: &Opened, [wide, high]: [f32; 2]) -> Frame {
    let p = &s.palette;
    let title = view.request.row.title();
    let width = alfonso_core::panes::ask_dialog::width_in(None, 980., wide);
    let height = alfonso_core::panes::work_side::dialog_height(high);
    let mut head = Head::new(s, title);
    head.subtitle = Some(view.name.clone());
    let mut content = col()
        .key("context-part")
        .w_full()
        .h(height)
        .padding(S16)
        .min_h(0.)
        .shrink();
    let body = match &view.state {
        State::Queued | State::Reading(..) => inset(words("Reading…", 13., REGULAR, p.ink_3)),
        State::Failed(reason) => inset(
            col()
                .min_w(0.)
                .gap(S10)
                .child(words(reason, 13., REGULAR, p.ink_3).wrap_anywhere())
                .child(
                    row().child(
                        control("context-part-retry", "Try again", s)
                            .on_press(move |s: &mut App, tx: &mut Tx| retry(s, tx.window_key())),
                    ),
                ),
        ),
        State::Shown(part) => {
            content = content
                .child(
                    words(
                        summary(view.request.row, part, s.model.now, s.zone()),
                        12.,
                        REGULAR,
                        p.ink_3,
                    )
                    .key("context-part-summary")
                    .wrap()
                    .pb(S8),
                )
                .children(
                    part.notes
                        .iter()
                        .map(|note| words(note, 12., REGULAR, p.ink_2).wrap_anywhere().pb(S6)),
                );
            reading(s, view, part, width)
        }
    };
    let hints: &[Hint] = match &view.state {
        State::Failed(_) => &[(&["R"], RETRY_HINT)],
        State::Shown(_) if !view.entries().is_empty() => {
            &[(&["↑", "↓", "Home", "End"], ENTRY_HINT)]
        }
        _ => &[],
    };
    Frame {
        width,
        label: title.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: false,
        head,
        body: content.child(el().w_full().h(1.).fill(p.rule)).child(body),
        foot: Foot::new(hints.iter().copied()),
    }
}

fn reading(s: &InWindow, view: &Opened, part: &Part, width: f32) -> El {
    if part.body.is_empty() {
        return if part.notes.is_empty() {
            inset(words(
                format!(
                    "The model saw no {}.",
                    view.request.row.title().to_lowercase()
                ),
                13.,
                REGULAR,
                s.palette.ink_3,
            ))
        } else {
            el()
        };
    }
    match &part.body {
        Body::Column(blocks) => viewport(DETAIL)
            .w_full()
            .grow(1.)
            .child(
                col()
                    .key("context-part-column")
                    .px(22.)
                    .py(S16)
                    .gap(18.)
                    .children(
                        blocks
                            .iter()
                            .map(|block| body::block(s, block, width - 76.)),
                    ),
            )
            .scroll_bar(&s.kit),
        Body::Entries(entries) => {
            let side = (width * 0.36).min(240.);
            row()
                .w_full()
                .grow(1.)
                .min_h(0.)
                .min_w(0.)
                .child(list(s, view.selected, entries, side))
                .child(el().w(1.).h_full().fill(s.palette.rule))
                .child(
                    viewport(DETAIL)
                        .grow(1.)
                        .h_full()
                        .child(col().w_full().min_w(0.).px(22.).py(S16).child(body::entry(
                            s,
                            &entries[view.selected],
                            view.schema_open,
                            width - side - 77.,
                        )))
                        .scroll_bar(&s.kit),
                )
        }
    }
}

fn list(s: &App, selected: usize, entries: &[Entry], width: f32) -> El {
    let p = &s.palette;
    viewport(LIST)
        .w(width)
        .h_full()
        .child(
            col()
                .py(S6)
                .children(entries.iter().enumerate().map(|(at, entry)| {
                    let picked = at == selected;
                    let count = size(entry.tokens);
                    let name = &entry.name;
                    let label = count
                        .as_ref()
                        .map_or_else(|| name.clone(), |n| format!("{name}, {n} tokens"));
                    row()
                        .key(entry_key(at))
                        .role("button")
                        .label(label)
                        .focusable(true)
                        .tab_index(BODY_TAB)
                        .keyboard_focus_only()
                        .focus_selected(picked)
                        .center_y()
                        .min_w(0.)
                        .shrink()
                        .gap(S8)
                        .px(14.)
                        .py(5.)
                        .cursor(Cursor::Pointer)
                        .fill(if picked {
                            p.neutral_wash
                        } else {
                            Color::TRANSPARENT
                        })
                        .hover_fill(p.sheet_2)
                        .child(
                            mono(name, 12., REGULAR, p.ink)
                                .grow(1.)
                                .min_w(0.)
                                .shrink()
                                .truncate(),
                        )
                        .children(count.map(|count| words(count, 12., REGULAR, p.ink_3).nowrap()))
                        .on_press(move |s: &mut App, tx: &mut Tx| {
                            select(s, at, tx);
                            crate::ui::focus(tx, SURFACE);
                        })
                })),
        )
        .scroll_bar(&s.kit)
}

fn viewport(key: &str) -> El {
    col()
        .key(key)
        .shrink()
        .min_w(0.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
}

fn inset(body: El) -> El {
    el().padding(S16).child(body)
}

fn words(value: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight).lh(size * LINE_HEIGHT))
        .color(color)
}

fn mono(value: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight).mono().lh(size * LINE_HEIGHT))
        .color(color)
}

fn markdown(s: &InWindow, value: &str) -> El {
    let window = s.id();
    let style = crate::ui::markdown_fonts(
        crate::ui::markdown_style(s),
        TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT),
    )
    .text(s.palette.ink);
    crate::ui::tables::with_tables(
        s,
        value,
        || id_of(value),
        style,
        |style| {
            Markdown::new(value.to_owned())
                .html_as_text(true)
                .link_menu(false)
                .style(style)
                .selectable(!s.windows.get(window).gate.looks_only())
                .tasks_read_only()
                .wrap_anywhere(true)
        },
    )
    .w_full()
    .min_w(0.)
}

fn control(key: &str, label: &str, s: &App) -> El {
    action::button(&s.palette, label, Weight::Plain, Size::Compact, true)
        .key(key)
        .tab_index(BODY_TAB)
}
