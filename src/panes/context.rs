//! A session's context pane: how full its context is, and what fills it.

use alfonso_core::model::Agent;
use alfonso_core::panes::context::summarizer::{MODEL_ROUTING, NoModel, Tone as Phase};
use alfonso_core::panes::context::{self as rules, Body, Figure, FigureStyle, Meter, Tone, Usage};
use rune::{Color, El, Icon, KeyEvent, ScrollSpec, TextStyle, Tx, col, el, row, text};

pub(super) mod live;

use super::{About, Drawn, room};
use crate::icons;
use crate::palette::Palette;
use crate::state::{App, InWindow};
use crate::ui::scale::{LINE_HEIGHT, S6, S8, S10, S12, S16, STEP_TIME};
use crate::ui::{MEDIUM, REGULAR, SEMIBOLD, accent};

const GUTTER: f32 = 14.;
const END: f32 = 14.;
const STRIP_GAP: f32 = 12.;
const ROW_GAP: f32 = 7.;
const FADE: f32 = 18.;

fn tone_color(tone: Tone, p: &Palette) -> Color {
    match tone {
        Tone::Ink => p.ink,
        Tone::Quiet => p.ink_2,
        Tone::Muted => p.ink_3,
        Tone::Warn => p.page_warning,
    }
}

/// The mark and colour of a line about Magic Context's summarizer, alike in
/// the Context pane, at the chat's end and in the "Summarize history" sheet.
/// The mark stands still: the app draws no motion.
pub(crate) fn summarizer_mark(tone: Phase, p: &Palette) -> (&'static Icon, Color) {
    match tone {
        Phase::Run => (&icons::LOADER_CIRCLE, p.ink_3),
        Phase::Wait => (&icons::CLOCK, p.warn),
        Phase::Fail => (&icons::CIRCLE_ALERT, p.danger),
        Phase::Done => (&icons::CIRCLE_CHECK, p.ok),
    }
}

/// How far a "Summarize history" run has got, as a thin bar in the colour
/// of its line. The words beside it say the same for a screen reader.
pub(crate) fn summarizer_bar(share: f32, tone: Phase, height: f32, p: &Palette) -> El {
    let fill = match tone {
        Phase::Run => p.info,
        _ => summarizer_mark(tone, p).1,
    };
    el().w_full()
        .h(height)
        .radius(height / 2.)
        .clip_rounded(height / 2.)
        .fill(p.sheet_3)
        .a11y_hidden()
        .child(el().w_frac(share).h_full().radius(height / 2.).fill(fill))
}

/// The service's explanation, and under it one line: a button that only opens
/// Settings, and beside it when Magic Context tries again by itself.
pub(crate) fn no_summary_model(p: &Palette, cause: NoModel, from_sheet: bool) -> El {
    use crate::ui::action::{Size, Weight, button};
    let control = button(p, MODEL_ROUTING, Weight::Plain, Size::Compact, true)
        .key("summarizer-model-routing")
        .on_press(move |s: &mut App, tx: &mut Tx| {
            use alfonso_core::panes::settings::{Page, models::ROUTING_MODULE};
            if from_sheet {
                s.close_dialog(tx.window_key());
            }
            super::settings::open(s, Page::Module(ROUTING_MODULE.into()), tx);
        });
    let control = if from_sheet {
        control.tab_index(crate::dialog::BODY_TAB)
    } else {
        control
    };
    col()
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S8)
        .child(
            words(cause.message, STEP_TIME.size, REGULAR, p.ink_2)
                .min_w(0.)
                .wrap_anywhere(),
        )
        .child(
            row()
                .w_full()
                .min_w(0.)
                .flex_wrap()
                .gaps(S6, S10)
                .center_y()
                .child(control)
                .children(
                    cause
                        .retry
                        .map(|retry| words(retry, STEP_TIME.size, REGULAR, p.ink_2)),
                ),
        )
}

/// The pane's content for `agent`, in pane `pane`.
pub fn pane(s: &App, pane: u64, agent: &Agent) -> Option<Drawn> {
    if !s.sample() {
        return Some(live::status(s, pane, agent));
    }
    let Some(context) = s.agent_model(&agent.id).context() else {
        return Some(Drawn {
            recessed: false,
            column: None,
            body: el(),
            count: None,
            bare: true,
            trailing: None,
        });
    };
    let p = &s.palette;
    let tint = accent(Some(agent), p).color();
    let rules::Status {
        usage,
        meter: bar,
        share,
        body,
    } = rules::status(context, s.fleet_model().now, room(pane));
    let bare = matches!(body, Body::Strip { .. });
    let body = match body {
        Body::Strip { caption, cache } => row()
            .key(format!("context-strip-{pane}"))
            .w_full()
            .grow(1.)
            .min_h(0.)
            .center_y()
            .px(GUTTER)
            .gap(STRIP_GAP)
            .children(caption.map(|caption| heading(caption, p)))
            .child(usage_line(usage, false, p))
            .children(bar.map(|bar| meter(bar, false, tint, p)))
            .children(cache.map(|cache| figure_value(cache.value, MEDIUM, p))),
        body @ (Body::Card { .. } | Body::Full { .. }) => {
            let top = col()
                .child(
                    row()
                        .items_end()
                        .justify_between()
                        .gap(S12)
                        .child(usage_line(usage, true, p))
                        .children(share.map(|share| words(share, 12., REGULAR, p.ink_3))),
                )
                .children(bar.map(|bar| row().mt(10.).mb(14.).child(meter(bar, true, tint, p))));
            let content = col().w_full().px(GUTTER).pb(END).child(top);
            match body {
                Body::Full { sections } => {
                    let content = content
                        .gap(S16)
                        .children(sections.into_iter().map(|s| section(s.title, s.figures, p)));
                    crate::ui::scroll_fade(
                        col()
                            .key(format!("context-scroll-{pane}"))
                            .w_full()
                            .grow(1.)
                            .min_h(0.)
                            .scroll(ScrollSpec::default()),
                        FADE,
                    )
                    .child(content)
                }
                Body::Card { figures: rows } => content.child(figures(rows, p)),
                _ => unreachable!(),
            }
        }
        Body::Live { .. } => unreachable!(),
    };
    Some(Drawn {
        recessed: false,
        column: None,
        body,
        count: None,
        bare,
        trailing: None,
    })
}

/// The pane's content for the quick session `about`, in its pane `pane`.
pub(super) fn quick(s: &InWindow, pane: u64, about: &About, headed: bool) -> Drawn {
    live::quick_status(s, pane, about, headed)
}

fn words(s: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(s.into())
        .font(TextStyle::new(size, weight).lh(size * LINE_HEIGHT))
        .color(color)
        .nowrap()
}

fn heading(name: &str, p: &Palette) -> El {
    words(name.to_uppercase(), 10.5, SEMIBOLD, p.ink_3)
}

fn usage_line(Usage { used, window }: Usage, big: bool, p: &Palette) -> El {
    row()
        .items_baseline()
        .gap(3.)
        .child(words(used, if big { 24. } else { 14. }, SEMIBOLD, p.ink))
        .children(window.map(|limit| words(limit, if big { 14. } else { 12. }, REGULAR, p.ink_3)))
}

fn meter(bar: Meter, thick: bool, tint: Color, p: &Palette) -> El {
    let height = if thick { 10. } else { 6. };
    let radius = height / 2.;
    let stroke = 1.;
    el().grow(1.)
        .min_w(40.)
        .h(height)
        .radius(radius)
        .fill(p.sheet_3)
        .padding(stroke)
        .child(el().w_frac(bar.fill).h_full().radius(radius).fill(tint))
        // The mark extends four points above and below the track's interior.
        .children(bar.drops_at.map(|threshold| {
            row()
                .pin(
                    Some(stroke),
                    Some(stroke - 4.),
                    Some(stroke),
                    Some(stroke - 4.),
                )
                .child(el().w_frac(threshold))
                .child(el().w(2.).h_full().radius(1.).fill(p.ink_2))
        }))
        // Paint the track border over the mark where they cross.
        .child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .radius(radius)
                .border(stroke, p.rule)
                .border_layout(),
        )
}

fn figure_value(figure: Figure, cache_weight: f32, p: &Palette) -> El {
    let (size, weight) = match figure.style {
        FigureStyle::Value => (12., MEDIUM),
        FigureStyle::Clock => (11.5, SEMIBOLD),
        FigureStyle::CacheText => (11.5, cache_weight),
    };
    words(figure.words, size, weight, tone_color(figure.tone, p))
}

fn figure_row(figure: Figure, p: &Palette) -> El {
    row()
        .justify_between()
        .gap(14.)
        .child(words(figure.name, 12., REGULAR, p.ink_3))
        .child(figure_value(figure, MEDIUM, p))
}

fn figures(rows: impl IntoIterator<Item = Figure>, p: &Palette) -> El {
    col()
        .gap(ROW_GAP)
        .children(rows.into_iter().map(|f| figure_row(f, p)))
}

fn section(name: &str, rows: impl IntoIterator<Item = Figure>, p: &Palette) -> El {
    col()
        .gap(ROW_GAP)
        .child(heading(name, p))
        .child(figures(rows, p))
}

/// Context has no pane keys; scrolling uses the pointer, not a row cursor.
pub fn key(_s: &mut App, _pane: u64, _agent: &str, _ev: &KeyEvent, _tx: &mut Tx) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use rune::{Key, Mods, Runtime};

    use super::*;
    use crate::screen_tests::{click, labelled, rect_of, settle, top_of, window_of};
    use crate::views::Component;

    fn context_window(size: (f32, f32)) -> Runtime<App> {
        let mut rt = window_of(size);
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        rt.update(move |s, _| s.show_pane_alone(agent, Component::Context));
        rt.frame(0.);
        settle(&mut rt, 2);
        rt
    }

    #[test]
    fn context_usage_and_window_share_a_baseline_in_both_forms() {
        for height in [150., 300.] {
            let rt = context_window((760., height));
            let elements = rt.elements();
            let line = |words| {
                elements
                    .iter()
                    .find(|e| !e.exiting && e.text.as_deref() == Some(words))
                    .expect("the usage value")
            };
            let used = line("326k");
            let total = line("/ 1m");
            let baseline = crate::screen_tests::baseline;
            assert!(
                (baseline(used) - baseline(total)).abs() < 0.6,
                "{height}: {:?} and {:?}",
                used.rect,
                total.rect
            );
        }
    }

    #[test]
    fn the_short_card_and_tall_window_show_different_figures() {
        let short = context_window((760., 150.));
        assert!(rect_of(&short, "context-strip-2").is_some());
        assert!(top_of(&short, "4m left").is_some());
        assert!(top_of(&short, "33%").is_none());
        assert!(top_of(&short, "Drops execute at").is_none());

        let card = context_window((760., 300.));
        assert!(rect_of(&card, "context-strip-2").is_none());
        assert!(rect_of(&card, "context-scroll-2").is_none());
        let y = |words| top_of(&card, words).unwrap();
        assert!(y("33%") < y("Drops execute at"));
        assert!(y("Drops execute at") < y("Cache TTL"));
        assert!(y("Cache TTL") < y("Pending drops"));
        assert!(top_of(&card, "TAGS").is_none());

        let tall = context_window((520., 900.));
        assert!(rect_of(&tall, "context-scroll-2").is_some());
        let y = |words| top_of(&tall, words).unwrap();
        assert!(y("CONTEXT") < y("33% · v0.49.2"));
        assert!(y("TAGS") < y("REDUCTIONS"));
        assert!(y("REDUCTIONS") < y("HISTORY COMPRESSION"));
        assert!(y("HISTORY COMPRESSION") < y("Hygiene"));
    }

    #[test]
    fn the_window_rail_key_leaves_only_usage_and_meter_in_a_narrow_strip() {
        let mut rt = context_window((520., 150.));
        let pane = labelled(&rt, "Context").unwrap();
        click(&mut rt, pane);
        assert!(top_of(&rt, "CONTEXT").is_some());
        assert!(top_of(&rt, "4m left").is_some());
        rt.key(KeyEvent {
            key: Key::Command('\\'),
            mods: Mods::default(),
        });
        rt.frame(0.);
        settle(&mut rt, 2);
        assert!(rect_of(&rt, "context-strip-2").is_some());
        let [_, y, w, h] = rect_of(&rt, "pane-2").unwrap();
        assert!(w <= 300.);
        assert!(top_of(&rt, "326k").is_some());
        // The window still names the focused pane below it in the status bar.
        assert!(top_of(&rt, "CONTEXT").is_none_or(|top| top >= y + h));
        assert!(top_of(&rt, "4m left").is_none());
    }

    #[test]
    fn the_full_form_scrolls_its_figures_without_moving_the_header() {
        let mut rt = context_window((250., 520.));
        let [x, y, w, h] = rect_of(&rt, "context-scroll-2").unwrap();
        let active = top_of(&rt, "Active").unwrap();
        let title = top_of(&rt, "CONTEXT").unwrap();
        rt.wheel(x + w / 2., y + h / 2., -45.);
        rt.frame(0.);
        assert!(top_of(&rt, "Active").unwrap() < active);
        assert_eq!(top_of(&rt, "CONTEXT"), Some(title));
    }
}
