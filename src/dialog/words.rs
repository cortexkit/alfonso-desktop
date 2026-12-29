//! A reading over the chat for the words the card already holds.

use std::sync::Arc;

use alfonso_core::{
    history::Shown,
    panes::{
        ask_dialog::fit_centered,
        words::{Body, Page},
    },
};
use rune::{El, Key, KeyEvent, Mods, ScrollSpec, TextStyle, Tx, col, row, text};

use super::{Dialog, Foot, Frame, Ground, Head, head_tile};
use crate::state::{InWindow, Which};
use crate::ui::scale::{S6, S10, S12, S16};
use crate::{
    icons,
    panes::LINE_HEIGHT,
    state::App,
    ui::{MEDIUM, REGULAR, icon, pressable},
};

pub(crate) const COPY_HINT: &str = "Copy";

pub struct Opened {
    pub(in crate::dialog) page: Arc<Page>,
    pub(super) card: Option<String>,
    width: f32,
    seek: Option<std::ops::Range<usize>>,
}

impl Opened {
    pub(super) fn reading(&self) -> Shown {
        Shown::Words {
            page: self.page.clone(),
            card: self.card.clone(),
        }
    }
}

pub(crate) fn picture(s: &mut App, which: impl Which, page: Page, card: String) {
    let width = page.body.preferred_width();
    s.open_dialog(
        which,
        Dialog::Words(Box::new(Opened {
            page: Arc::new(page),
            card: Some(card),
            width,
            seek: None,
        })),
    );
}

pub(crate) fn open(s: &mut App, page: Arc<Page>, card: Option<String>, tx: &mut Tx) {
    let width = page.body.preferred_width();
    let seek = match &page.body {
        Body::Text(words) => words.seek.as_deref().and_then(|needle| {
            rune_kit::markdown::find_with(
                &words.text,
                needle,
                rune_kit::markdown::Case::Sensitive,
                crate::ui::MARKDOWN_DIALECT,
            )
            .into_iter()
            .next()?
            .into_iter()
            .next()
        }),
        Body::Command(_) => None,
    };
    let scroll_to_item = seek.is_some();
    let under = tx.focused().map(str::to_owned);
    s.cover_with_reader(
        tx.window_key(),
        Dialog::Words(Box::new(Opened {
            page,
            card,
            width,
            seek,
        })),
        under,
    );
    tx.instant();
    crate::ui::focus(tx, super::SURFACE);
    if scroll_to_item {
        tx.scroll_into_view_in("words-scroll", "words-item-start");
    } else {
        tx.scroll_to_instant("words-scroll", 0., 0.);
    }
}

pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() || !matches!(&ev.key, Key::Text(c) if c == "c") {
        return false;
    }
    if !tx.key_repeat() {
        copy(s, tx);
    }
    true
}

fn copy(s: &mut App, tx: &mut Tx) {
    // Work out the words first: the guarded copy borrows the app.
    let text = if let Some(Dialog::Words(opened)) = &*s.windows.get(tx.window_key()).dialog {
        Some(match &opened.page.body {
            Body::Text(words) => words.text.to_string(),
            Body::Command(command) => command.copy_text(),
        })
    } else {
        None
    };
    if let Some(text) = text {
        crate::panes::document::copy_text(s, text, tx);
    }
}

fn face(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).lh(LINE_HEIGHT * size)
}

pub(super) fn draw(s: &InWindow, opened: &Opened, window: [f32; 2]) -> Frame {
    let this_window = s.id();
    let page = &opened.page;
    let p = &s.palette;
    let mut head = Head::new(s, &page.title);
    head.fill = Some(p.sheet);
    head.close_on_return = true;
    head.subtitle = Some(page.time.clone());
    head.tile = Some(head_tile(
        crate::chat::draw::mark_icon(page.mark),
        p.sheet_2,
        p.ink_2,
    ));
    let mut reading = col()
        .key("words-scroll")
        .w_full()
        .min_h(0.)
        .shrink()
        .gap(S10)
        .padding(S16)
        .pt(0.)
        .pb(40.)
        .scroll(ScrollSpec::default());
    let mut meta = col().w_full().gap(S6).px(S16).py(S12);
    if let Some(woke) = &page.woke {
        meta = meta.child(
            row()
                .gap(S6)
                .center_y()
                .min_w(0.)
                .shrink()
                .child(icon(&icons::BELL, 12., p.ink_2))
                .child(
                    text(woke.clone())
                        .font(face(11., MEDIUM))
                        .color(p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                ),
        );
    }
    if let Some(reason) = page.reason.as_deref().or_else(|| {
        s.windows
            .get(this_window)
            .work_search
            .finding_card()
            .then_some(super::work::lookup::FINDING)
    }) {
        meta = meta.child(quiet(reason, s));
    }
    if let Body::Text(words) = &page.body
        && let Some(note) = words.others_note(sentences::Language::English)
    {
        meta = meta.child(quiet(&note, s));
    }
    reading = match &page.body {
        Body::Text(words) => reading
            .child(card(s).child(if words.excerpt {
                text(words.text.to_string())
                    .font(face(13., REGULAR))
                    .color(p.ink)
                    .wrap_anywhere()
                    .selectable(!s.windows.get(this_window).gate.looks_only())
            } else {
                markdown(s, &words.text, opened.seek.clone())
            }))
            .children(
                words
                    .cut_note(sentences::Language::English)
                    .map(|note| quiet(&note, s)),
            ),
        Body::Command(command) => reading
            .child(code(s, "words-command", &command.command))
            .child(quiet(&command.standing, s))
            .children(
                (!command.output.is_empty()).then(|| code(s, "words-output", &command.output)),
            )
            .children(
                command
                    .cut_note(sentences::Language::English)
                    .map(|note| quiet(&note, s)),
            ),
    };
    let mut foot = Foot::new([alfonso_core::history::HISTORY_HINT, (&["c"], COPY_HINT)]);
    foot.fill = Some(p.sheet);
    let hover = p.sheet_3;
    foot.bind_hint(COPY_HINT, None, move |hint| {
        pressable(
            hint.role("button")
                .label(COPY_HINT)
                .radius(4.)
                .cursor(rune::Cursor::Pointer)
                .hover(hover),
            copy,
        )
    });
    Frame {
        width: fit_centered(opened.width, window[0]),
        label: page.title.clone(),
        ground: Ground::Flat(p.sheet_2),
        scroll: false,
        focus_surface: true,
        head,
        body: col().w_full().min_h(0.).shrink().child(meta).child(reading),
        foot,
    }
}

fn quiet(value: &str, s: &App) -> El {
    text(value)
        .font(face(12., REGULAR))
        .color(s.palette.ink_3)
        .wrap_anywhere()
}

fn card(s: &App) -> El {
    col()
        .w_full()
        .min_w(0.)
        .radius(12.)
        .padding(S12)
        .fill(s.palette.sheet)
        .border(1., s.palette.rule)
        .border_layout()
        .clip_rounded(12.)
}

fn code(s: &InWindow, key: &'static str, code: &str) -> El {
    let window = s.id();
    card(s).child(
        col().key(key).w_full().min_w(0.).scroll_x().child(
            text(code)
                .font(face(12., REGULAR).mono())
                .color(s.palette.ink)
                .nowrap()
                .selectable(!s.windows.get(window).gate.looks_only()),
        ),
    )
}

fn markdown(s: &InWindow, words: &str, seek: Option<std::ops::Range<usize>>) -> El {
    let window = s.id();
    use crate::ui::tables;
    use rune_kit::markdown::Highlight;
    let style = crate::ui::markdown_fonts(crate::ui::markdown_style(s), face(13., REGULAR));
    let open = |s: &mut App, href: &str, tx: &mut rune::Tx| {
        let origin = match &*s.windows.get(tx.window_key()).dialog {
            Some(Dialog::Words(opened)) => opened.page.origin.clone(),
            _ => Default::default(),
        };
        crate::panes::document::open_link(s, href, origin, None, tx)
    };
    tables::with_tables_and_wide_code(
        s,
        words,
        || tables::id_of(words),
        style,
        |style| {
            let markdown = rune_kit::markdown::Markdown::new(words.to_owned())
                .html_as_text(true)
                .style(style)
                .tasks_read_only()
                // Rune locates a rendered source range with a highlight key; its
                // transparent paint keeps the opening position from marking the text.
                .highlights(seek.map(|range| {
                    (
                        range,
                        Highlight::new()
                            .bg(s.palette.sheet.alpha(0.))
                            .key("words-item-start"),
                    )
                }))
                .wrap_anywhere(true)
                .selectable(!s.windows.get(window).gate.looks_only());
            crate::ui::links::linked_alone(s, markdown, words, None, open)
        },
    )
    .w_full()
    .min_w(0.)
}
