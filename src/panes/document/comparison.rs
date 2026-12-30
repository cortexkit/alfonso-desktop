//! The document reader's Markdown comparison. The shared crate
//! (`alfonso_core::markdown_changes::view`) decides the controls, the marks
//! and the folds; this file draws them and scrolls to the change a step
//! reaches.

use std::{borrow::Cow, cell::RefCell, rc::Rc};

use alfonso_core::{
    markdown_changes::{
        self, Item, Line, Marked,
        view::{self, Action, Body, Change, ChangeKind, Fold, Formatted, Step, Switch},
    },
    model::Ask,
    panes::document as rules,
};
use rune::{Color, El, GrowthSpec, ScrollSpec, Span, TextStyle, Tx, col, el, row, text};
use rune_kit::markdown::{Highlight, Markdown};

use super::{Opened, ReadSide, draw, open_link, read::Reply, shown_origin};
use crate::state::{InWindow, WindowId};
use crate::ui::scale::{S2, S4, S6, S8, S10, S16};
use crate::{
    panes::{
        GUTTER,
        reader::{say, words},
    },
    state::App,
    ui::{REGULAR, SEMIBOLD},
};

const SCROLL: &str = "reader-comparison";
const SOURCE_HEIGHT: f32 = 12. * 1.45;

#[derive(Clone)]
pub(super) struct View {
    pair: (String, String),
    state: Rc<RefCell<view::View>>,
}

impl View {
    pub(super) fn new(pair: (String, String), state: view::View) -> Self {
        Self {
            pair,
            state: Rc::new(RefCell::new(state)),
        }
    }

    pub(super) fn act(&self, action: Action, tx: &mut Tx) {
        if let Some(reveal) = self.state.borrow_mut().act(action) {
            tx.instant();
            tx.scroll_into_view_in(SCROLL, change_key(reveal.row));
        }
    }

    pub(super) fn hint_mode(&self) -> (bool, bool) {
        let state = self.state.borrow();
        let bar = state.bar();
        (bar.scope.is_some(), bar.steps.is_some())
    }

    /// `window` draws it: Rune builds its rows later, handing each the app.
    fn formatted(
        &self,
        window: WindowId,
        len: usize,
        document: &alfonso_core::history::Document,
    ) -> El {
        let keys = self.clone();
        let build = self.clone();
        let folder = rules::link_folder(document);
        col()
            .key("comparison-formatted")
            .w_full()
            .min_w(0.)
            .px(GUTTER)
            .pt(S16)
            .pb(40.)
            .growth(GrowthSpec::default())
            .virtual_rows(
                len,
                52.,
                move |_: &App, at| {
                    let state = keys.state.borrow();
                    let Body::Formatted(items) = state.body() else {
                        unreachable!("formatted list")
                    };
                    match &items[at] {
                        Item::Fold { rows } => format!("changes-fold-{}", rows.start).into(),
                        Item::Rows(rows) if rows.len() == 1 => change_key(rows.start).into(),
                        Item::Rows(rows) => {
                            format!("changes-run-{}-{}", rows.start, rows.end).into()
                        }
                    }
                },
                move |s: &App, at| {
                    // Rune builds the rows in sight later, handing each the app.
                    let s = &InWindow::new(s, window);
                    #[cfg(test)]
                    crate::screen_tests::kept_rows::List::DocumentFormattedComparison.built();
                    let state = build.state.borrow();
                    let Body::Formatted(items) = state.body() else {
                        unreachable!("formatted list")
                    };
                    let md = |source: &str, markdown| {
                        let from = folder.as_deref();
                        let folder = folder.clone();
                        draw::markdown_with(s, (source, from), markdown, move |s, href, tx| {
                            let origin = shown_origin(s, tx);
                            open_link(s, href, origin, folder.as_deref(), tx);
                        })
                    };
                    match state.formatted(&items[at]) {
                        Formatted::Unchanged(source) => col()
                            .w_full()
                            .min_w(0.)
                            .px(17.)
                            .pb(S10)
                            .child(md(source, Markdown::new(source))),
                        Formatted::Change(change, current) => {
                            let Item::Rows(rows) = &items[at] else {
                                unreachable!("changed row")
                            };
                            changed(s, rows.start, change, current, md)
                        }
                        Formatted::Fold(fold) => build.fold(s, fold),
                    }
                },
            )
    }

    fn fold(&self, s: &App, fold: Fold) -> El {
        let Fold {
            first,
            label,
            spoken,
        } = fold;
        let view = self.clone();
        col().w_full().px(17.).pb(S10).child(
            draw::button(s, format!("open-fold-{first}"), &spoken, None)
                .focusable(false)
                .border(1., s.palette.rule_2)
                .border_dash(3., 2.)
                .border_layout()
                .on_press(move |_: &mut App| view.state.borrow_mut().open_fold(first))
                .child(words(label, 12., REGULAR, s.palette.ink_3).min_w(0.).wrap()),
        )
    }

    fn bar(&self, s: &App) -> El {
        let state = self.state.borrow();
        let bar = state.bar();
        let p = &s.palette;
        col()
            .key("reader-comparison-bar")
            .w_full()
            .min_w(0.)
            .px(GUTTER)
            .py(S10)
            .gap(S6)
            .border_sides([0., 0., 1., 0.], p.rule)
            .border_layout()
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S6)
                    .flex_wrap()
                    .child(
                        words(bar.heading, 13., SEMIBOLD, p.ink)
                            .key("reader-changes-heading")
                            .min_w(0.)
                            .shrink()
                            .wrap_anywhere(),
                    )
                    .child(
                        words(format!("· {}", bar.counted), 13., REGULAR, p.ink_2)
                            .key("reader-changes-count")
                            .label(bar.counted)
                            .min_w(0.)
                            .shrink()
                            .wrap(),
                    ),
            )
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .flex_wrap()
                    .child(self.switch(s, "changes-view", bar.mode))
                    .children(
                        bar.scope
                            .map(|scope| self.switch(s, "changes-scope", scope)),
                    )
                    .children(
                        bar.steps
                            .into_iter()
                            .flatten()
                            .map(|step| self.step(s, step)),
                    ),
            )
    }

    fn switch(&self, s: &App, id: &'static str, switch: Switch) -> El {
        let p = &s.palette;
        row()
            .center_y()
            .gap(S4)
            .child(
                row()
                    .radius(7.)
                    .border(1., p.rule)
                    .border_layout()
                    .children(switch.labels.into_iter().enumerate().map(|(at, label)| {
                        let action = switch.press(at);
                        let on = action.is_none();
                        let tab = draw::button(s, format!("{id}-{at}"), label, Some(label))
                            .role("tab")
                            .focus_selected(on)
                            .fill(if on { p.sheet_2 } else { Color::TRANSPARENT });
                        if let Some(action) = action {
                            let view = self.clone();
                            tab.on_press(move |_: &mut App, tx: &mut Tx| view.act(action, tx))
                        } else {
                            tab
                        }
                    })),
            )
            .child(hint(s, switch.action))
    }

    fn step(&self, s: &App, step: Step) -> El {
        let view = self.clone();
        row()
            .center_y()
            .gap(S4)
            .child(
                draw::button(
                    s,
                    format!("changes-step-{}", step.action.key()),
                    step.label,
                    Some(step.label),
                )
                .border(1., s.palette.rule)
                .border_layout()
                .on_press(move |_: &mut App, tx: &mut Tx| view.act(step.action, tx)),
            )
            .child(hint(s, step.action))
    }
}

/// Keeps the current change, mode and open folds while the same versions are compared.
pub(super) fn prepare(view: &mut Opened, asks: &[Ask], zone: alfonso_core::clock::Zone) -> bool {
    let Some((pair, heading, old, new)) = details(view, asks, zone) else {
        return false;
    };
    if let Some(existing) = &view.markdown_changes
        && existing.pair == pair
    {
        let mut state = existing.state.borrow_mut();
        if state.heading == heading {
            return false;
        }
        state.heading = heading;
    } else {
        view.markdown_changes = Some(View::new(pair, view::View::new(old, new, heading)));
    }
    true
}

fn details<'a>(
    view: &'a Opened,
    asks: &[Ask],
    zone: alfonso_core::clock::Zone,
) -> Option<((String, String), String, &'a str, &'a str)> {
    if !matches!(view.body, super::Body::Markdown(_)) {
        return None;
    }
    let baseline = view.compare_from.as_ref()?;
    let history = rules::attachment_history(&view.document, asks)?;
    let (old, new) = view.comparison.as_ref()?;
    Some((
        (baseline.clone(), history.latest().into()),
        history.changes_heading(baseline, view.last_opened.as_deref(), zone)?,
        compared(old)??,
        compared(new)??,
    ))
}

fn compared(side: &ReadSide) -> Option<Option<&str>> {
    match side.reply.as_ref()?.preview() {
        Reply::Stored(_, content) => rules::held_text(Some(content)),
        _ => Some(None),
    }
}

pub(super) fn draw(s: &InWindow, view: &Opened, baseline: &str) -> El {
    let p = &s.palette;
    let texts = view
        .comparison
        .as_ref()
        .map(|(old, new)| (compared(old), compared(new)));
    let history = rules::attachment_history(&view.document, &s.model.asks);
    let viewport = || {
        col()
            .key(SCROLL)
            .w_full()
            .grow(1.)
            .min_h(0.)
            .min_w(0.)
            .shrink()
            .scroll(ScrollSpec::default())
    };
    if let Some(changes) = view.markdown_changes.as_ref()
        && let Some((Some(Some(_)), Some(Some(_)))) = texts
        && changes.pair.0 == baseline
        && history
            .as_ref()
            .is_some_and(|history| changes.pair.1 == history.latest())
        && matches!(view.body, super::Body::Markdown(_))
    {
        let state = changes.state.borrow();
        let body = match state.body() {
            Body::Formatted(items) => changes.formatted(s.id(), items.len(), &view.document),
            Body::Source(lines) => {
                let changes = changes.clone();
                source_list(s, lines.len(), move |s, at| {
                    let state = changes.state.borrow();
                    let Body::Source(lines) = state.body() else {
                        unreachable!("source list")
                    };
                    source_line(s, &lines[at])
                })
            }
            Body::Say(words) => say(words, p).padding(GUTTER),
        };
        return col()
            .key("reader-version-changes")
            .w_full()
            .grow(1.)
            .min_h(0.)
            .min_w(0.)
            .shrink()
            .child(changes.bar(s))
            .child(viewport().child(body));
    }
    let heading = history.and_then(|history| {
        history.changes_heading(baseline, view.last_opened.as_deref(), s.zone())
    });
    let body = match texts {
        Some((Some(Some(old)), Some(Some(new)))) => other_text(s, old, new),
        Some((Some(None), _)) | Some((_, Some(None))) => say(rules::NOT_COMPARABLE, p),
        _ => say(rules::READING_VERSIONS, p),
    };
    viewport().child(
        col()
            .w_full()
            .min_w(0.)
            .padding(GUTTER)
            .gap(S8)
            .children(heading.map(|heading| say(heading, p).key("reader-changes-heading")))
            .child(body),
    )
}

// A file that isn't Markdown still uses the document reader's plain comparison.
fn other_text(s: &App, old: &str, new: &str) -> El {
    let p = &s.palette;
    let (old, new) = (
        rules::without_embedded_data(old),
        rules::without_embedded_data(new),
    );
    markdown_changes::lines(&old, &new).map_or_else(
        || say(rules::NOT_COMPARABLE, p),
        |lines| {
            col().w_full().children(lines.into_iter().map(|line| {
                let (text, prefix, colour) = match line {
                    Line::Same { text } => (text, "  ", p.ink),
                    Line::Added { text, .. } => (text, "+ ", p.ok),
                    Line::Removed { text, .. } => (text, "− ", p.danger),
                    Line::Fold { .. } => ("…".into(), "  ", p.ink_3),
                };
                rune::text(format!("{prefix}{text}"))
                    .font(TextStyle::new(12., REGULAR).mono().lh(SOURCE_HEIGHT))
                    .color(colour)
                    .wrap_anywhere()
            }))
        },
    )
}

fn change_key(at: usize) -> String {
    format!("changes-row-{at}")
}

fn hint(s: &App, action: Action) -> El {
    crate::ui::key_cap(action.key(), &s.palette).a11y_hidden()
}

fn changed(
    s: &App,
    at: usize,
    change: &Change,
    current: bool,
    md: impl Fn(&str, Markdown) -> El,
) -> El {
    let p = &s.palette;
    let (ink, fill) = match change.kind {
        ChangeKind::Added => (p.ok, p.ok.alpha(0.08)),
        ChangeKind::Removed => (p.danger, p.danger.alpha(0.06)),
        ChangeKind::Changed => (p.warn, Color::TRANSPARENT),
    };
    let outline = if current {
        p.picked_rule
    } else {
        Color::TRANSPARENT
    };
    col().w_full().min_w(0.).pb(S10).child(
        row()
            .key(format!("change-mark-{at}"))
            .role("group")
            .label(change.said.clone())
            .w_full()
            .min_w(0.)
            .radius(4.)
            .fill(fill)
            .border(1., outline)
            .border_layout()
            .items_stretch()
            .child(el().w(3.).fill(ink).a11y_hidden())
            .child(
                col()
                    .min_w(0.)
                    .grow(1.)
                    .shrink()
                    .gap(S6)
                    .pl(14.)
                    .pr(S8)
                    .py(S2)
                    .children(change.pieces.iter().enumerate().map(|(part, piece)| {
                        md(&piece.source, markdown_piece(s, at, part, piece))
                            .key(format!("change-piece-{part}"))
                    })),
            )
            .child(
                words(&change.tag, 10.5, SEMIBOLD, p.ink_3)
                    .pt(3.)
                    .pr(S8)
                    .nowrap(),
            ),
    )
}

fn markdown_piece(s: &App, at: usize, part: usize, piece: &Marked) -> Markdown {
    let p = &s.palette;
    let removed = piece.removed.iter().enumerate().map(|(index, range)| {
        (
            range.clone(),
            Highlight::new()
                .bg(p.danger.alpha(0.12))
                .key(format!("change-removed-word-{at}-{part}-{index}")),
        )
    });
    let added = piece.added.iter().enumerate().map(|(index, range)| {
        (
            range.clone(),
            Highlight::new()
                .bg(p.ok.alpha(0.16))
                .underline(p.ok)
                .key(format!("change-added-word-{at}-{part}-{index}")),
        )
    });
    Markdown::new(&piece.source).highlights(removed.chain(added))
}

fn source_list(s: &App, count: usize, line: impl Fn(&App, usize) -> El + 'static) -> El {
    col()
        .key("comparison-source")
        .w_full()
        .min_w(0.)
        .px(GUTTER)
        .pt(S16)
        .pb(40.)
        .child(
            col()
                .key("comparison-lines")
                .w_full()
                .min_w(0.)
                .py(S4)
                .radius(6.)
                .fill(s.palette.sheet_2)
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    SOURCE_HEIGHT,
                    |_: &App, at| Cow::Owned(format!("comparison-line-{at}")),
                    move |s, at| {
                        #[cfg(test)]
                        crate::screen_tests::kept_rows::List::DocumentSourceComparison.built();
                        line(s, at)
                    },
                ),
        )
}

fn source_line(s: &App, line: &Line) -> El {
    let p = &s.palette;
    let mono = TextStyle::new(11.5, REGULAR).mono().lh(SOURCE_HEIGHT);
    let (prefix, source, ranges, fill, mark) = match line {
        Line::Same { text } => ("  ", text, &[][..], Color::TRANSPARENT, Color::TRANSPARENT),
        Line::Added { text, words } => {
            ("+ ", text, words.as_slice(), p.diff_added.0, p.diff_added.1)
        }
        Line::Removed { text, words } => (
            "- ",
            text,
            words.as_slice(),
            p.diff_removed.0,
            p.diff_removed.1,
        ),
        Line::Fold { lines } => {
            return text(view::source_fold(*lines))
                .font(mono)
                .color(p.ink_3)
                .px(S8)
                .wrap_anywhere();
        }
    };
    let offset = prefix.len();
    let spans: Vec<_> = ranges
        .iter()
        .map(|range| Span::new(range.start + offset, range.end + offset).bg(mark, 2.))
        .collect();
    col().w_full().min_w(0.).fill(fill).px(S8).child(
        text(format!("{prefix}{source}"))
            .font(mono)
            .color(p.ink)
            .spans(spans)
            .wrap_anywhere(),
    )
}
