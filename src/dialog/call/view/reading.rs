//! Cards that read as words, labelled facts or excerpts rather than code.

use std::{
    borrow::Cow,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

use alfonso_core::panes::call_view::{
    HintStyle, MatchText, Refusal, SourceMatches, TableRow, WordsFold,
};
use rune::{Cursor, El, GrowthSpec, Span, TextStyle, Tx, col, rich, row};

use super::super::draw::{card, code, markdown, rule, words};
use super::{VIRTUAL_AT, glyph};
use crate::state::InWindow;
use crate::ui::scale::{S2, S4, S8, S10, S12};
use crate::{
    icons,
    palette::Palette,
    panes::LINE_HEIGHT,
    state::App,
    ui::{MEDIUM, REGULAR, SEMIBOLD, avatar, icon, pressable},
};

const WORDS_PREVIEW: f32 = 232.;
const FACT_LABEL: f32 = 92.;
const BODY: f32 = 13.;
const BODY_LINE: f32 = BODY * LINE_HEIGHT;

pub(super) fn table(p: &Palette, key: &str, rows: &[TableRow], refusal: Option<&Refusal>) -> El {
    let result = card(p, 8.).key(key).role("group").label("Facts");
    result
        .children(refusal.map(|reason| {
            row()
                .key(format!("{key}-refusal"))
                .w_full()
                .min_w(0.)
                .gap(S8)
                .px(14.)
                .py(S12)
                .items_start()
                .child(icon(&icons::INFO, 14., p.ink))
                .child(
                    col()
                        .w(0.)
                        .grow(1.)
                        .min_w(0.)
                        .gap(S2)
                        .child(
                            words(&reason.title, BODY, BODY_LINE, MEDIUM, p.ink)
                                .wrap()
                                .wrap_anywhere(),
                        )
                        .children(reason.detail.as_ref().map(|detail| {
                            words(detail, 12., 16., REGULAR, p.ink_3)
                                .wrap()
                                .wrap_anywhere()
                        })),
                )
        }))
        .children(rows.iter().enumerate().map(|(index, entry)| {
            col()
                .w_full()
                .min_w(0.)
                .key(format!("{key}-row-{index}"))
                .children(
                    (index > 0 || refusal.is_some()).then(|| col().w_full().pl(14.).child(rule(p))),
                )
                .child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .px(14.)
                        .py(9.)
                        .gap(S10)
                        .items_start()
                        .child(
                            words(&entry.name, 12., BODY_LINE, REGULAR, p.ink_3)
                                .w(FACT_LABEL)
                                .wrap()
                                .wrap_anywhere(),
                        )
                        .child(
                            words(&entry.text, BODY, BODY_LINE, REGULAR, p.ink)
                                .w(0.)
                                .grow(1.)
                                .min_w(0.)
                                .shrink()
                                .wrap()
                                .wrap_anywhere(),
                        )
                        .children(entry.code.as_ref().map(|text| {
                            code(text, 11., BODY_LINE, REGULAR, p.ink_3)
                                .max_w(144.)
                                .min_w(0.)
                                .shrink()
                                .truncate()
                        })),
                )
        }))
}

pub(super) fn hint(p: &Palette, key: &str, text: &str, style: HintStyle) -> El {
    let text = words(text, 12., 16., REGULAR, p.ink_3)
        .wrap()
        .wrap_anywhere();
    match style {
        HintStyle::Dashed => col()
            .key(key)
            .w_full()
            .min_w(0.)
            .radius(8.)
            .border(1., p.rule_2)
            .border_layout()
            .border_dash(3., 3.)
            .padding(S12)
            .child(text),
        HintStyle::Quiet | HintStyle::Info => row()
            .key(key)
            .w_full()
            .min_w(0.)
            .items_start()
            .gap(S8)
            .children((style == HintStyle::Info).then(|| icon(&icons::INFO, 13., p.ink_4)))
            .child(text.w(0.).grow(1.).min_w(0.).shrink()),
    }
}

/// The text of a words card and whether it is read as it stands rather
/// than as Markdown.
pub(super) struct Words<'a> {
    pub text: &'a str,
    pub literal: bool,
}

pub(super) fn words_card(
    s: &InWindow,
    key: &str,
    Words { text, literal }: Words<'_>,
    (folded, height): (Option<&WordsFold>, Option<f32>),
    report: impl Fn(&mut App, f32, &mut Tx) + 'static,
    expand: impl Fn(&mut App, &mut Tx) + Clone + 'static,
    bind: impl FnOnce(El) -> El,
) -> El {
    let p = &s.palette;
    let body = if literal {
        words(text, BODY, BODY_LINE, REGULAR, p.ink)
            .w_full()
            .min_w(0.)
            .wrap()
            .wrap_anywhere()
            .selectable(!s.window().gate.looks_only())
    } else {
        markdown(s, text)
    };
    let frame = card(p, 8.).key(key);
    let Some(fold) = folded else {
        return frame.padding(S12).child(body);
    };
    // Measure the padded content, not the box that clips it.
    let body = col()
        .w_full()
        .min_w(0.)
        .padding(S12)
        .child(body)
        .on_layout_tx(move |s, [_, _, _, height], tx| report(s, height, tx));
    if height.is_some_and(|height| height <= WORDS_PREVIEW) {
        return frame.child(body);
    }
    let count = fold.caption();
    let foot = bind(pressable(
        row()
            .key(format!("{key}-show"))
            .w_full()
            .min_w(0.)
            .h(31.)
            .px(S12)
            .gap(S8)
            .center_y()
            .role("button")
            .label(format!("{count}, Show all"))
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .hover(p.sheet_2)
            .border_sides([1., 0., 0., 0.], p.rule)
            .border_layout()
            .child(words(count, 12., 16., REGULAR, p.ink_3))
            .child(words("Show all", 12., 16., MEDIUM, p.ink)),
        expand,
    ));
    // Clip the laid-out Markdown, not the string: links and the end are still there to unfold.
    frame
        .child(
            col()
                .key(format!("{key}-preview"))
                .w_full()
                .h(WORDS_PREVIEW)
                .min_w(0.)
                .clip_fade_linear(0., 0., 0., 42.)
                .child(body),
        )
        .child(foot)
}

pub(super) fn party(s: &App, name: &str) -> El {
    let agent = s
        .agent(name)
        .or_else(|| s.model.agents.iter().find(|agent| agent.name == name));
    party_of(s, name, agent)
}

/// A party named by an agent's id alone, never matched by name; an id the
/// app doesn't know stands as given.
pub(super) fn party_by_id(s: &App, id: &str) -> El {
    party_of(s, id, s.agent(id))
}

fn party_of(s: &App, name: &str, agent: Option<&alfonso_core::model::Agent>) -> El {
    let p = &s.palette;
    row()
        .min_w(0.)
        .shrink()
        .gap(5.)
        .center_y()
        .child(agent.map_or_else(
            || icon(&icons::MESSAGE_SQUARE, 13., p.ink_3),
            |agent| avatar(s, agent, 16.),
        ))
        .child(
            words(
                agent.map_or(name, |agent| agent.name.as_str()),
                13.,
                18.,
                SEMIBOLD,
                p.ink,
            )
            .min_w(0.)
            .shrink()
            .truncate(),
        )
}

pub(super) fn sources(s: &InWindow, key: &str, sources: &[SourceMatches]) -> El {
    let window = s.id();
    let list = col().key(key).w_full().min_w(0.).gap(S8);
    if sources.len() < VIRTUAL_AT {
        return list.children(sources.iter().map(|source| source_card(s, source)));
    }
    let mut hash = DefaultHasher::new();
    for source in sources {
        (&source.name, &source.detail, source.icon as u8).hash(&mut hash);
        for line in &source.lines {
            (&line.text, &line.spans).hash(&mut hash);
        }
    }
    let sources: Arc<[SourceMatches]> = Arc::from(sources);
    let key = key.to_owned();
    list.growth(GrowthSpec::default())
        .virtual_rows(
            sources.len(),
            76.,
            move |_: &App, i| Cow::Owned(format!("{key}-source-{i}")),
            move |s: &App, i| {
                // Rune builds the rows in sight later, handing each the app.
                let s = &InWindow::new(s, window);
                source_card(s, &sources[i])
            },
        )
        .virtual_rows_version(hash.finish())
        .virtual_overscan(0., 0.)
}

fn source_card(s: &InWindow, source: &SourceMatches) -> El {
    let p = &s.palette;
    card(p, 8.)
        .px(S12)
        .py(S8)
        .gap(S4)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .shrink()
                .gap(7.)
                .center_y()
                .child(icon(glyph(source.icon), 14., p.ink_3))
                .child(
                    words(&source.name, BODY, BODY_LINE, MEDIUM, p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .children(source.detail.as_ref().map(|detail| {
                    words(detail, 12., 16., REGULAR, p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                })),
        )
        .children(source.lines.iter().map(|line| excerpt(s, line)))
}

fn excerpt(s: &InWindow, line: &MatchText) -> El {
    let window = s.id();
    let p = &s.palette;
    let spans = line
        .spans
        .iter()
        .filter(|span| span.start < span.end && line.text.get((*span).clone()).is_some())
        .map(|span| {
            Span::new(span.start, span.end)
                .bg(p.ask_wash, 0.)
                .color(p.ink)
        })
        .collect();
    rich(line.text.clone(), spans)
        .w_full()
        .min_w(0.)
        .font(TextStyle::new(BODY, REGULAR).lh(BODY_LINE))
        .color(p.ink)
        .wrap()
        .wrap_anywhere()
        .max_lines(2)
        .selectable(!s.windows.get(window).gate.looks_only())
}
