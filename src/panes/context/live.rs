//! The Context pane on a live window: usage from the breakdown, figures
//! about the session from its meta row. Neither needs a transcript.

use alfonso_core::model::Agent;
use alfonso_core::panes::context::summarizer::{self, PaneLine, Tone as Phase};
use alfonso_core::panes::context::{self as rules, Body, Figure};
use alfonso_core::wire::context::{Breakdown, Meta, SessionRef};
use rune::{Color, El, ScrollSpec, col, row};

use super::{
    About, Drawn, END, FADE, GUTTER, MEDIUM, Palette, REGULAR, ROW_GAP, STRIP_GAP, accent,
    figure_value, heading, meter, no_summary_model, room, summarizer_bar, summarizer_mark,
    usage_line, words,
};
use crate::source::Data;
use crate::source::quick_sessions::readers::Reading;
use crate::state::{App, InWindow};
use crate::ui::icon;
use crate::ui::scale::{S6, S8, S12};
use crate::views::Component;

pub(in crate::panes) fn live_session(data: &Data, agent: &str) -> Result<SessionRef, String> {
    rules::session_for_home(
        data.chat_of(agent).ok_or_else(|| data.no_session(agent)),
        &data.runners,
    )
}

fn figure(f: Figure, p: &Palette) -> El {
    row()
        .center_y()
        .justify_between()
        .gap(GUTTER)
        .child(words(f.name, 12., REGULAR, p.ink_3))
        .child(figure_value(f, MEDIUM, p).min_w(0.).shrink().wrap())
}

/// The summarizer's line: what it does, how far a "Summarize history" run
/// has got, and a quieter second line, set off from the figures below.
fn summarizer_line(line: PaneLine, p: &Palette) -> El {
    let (glyph, ink) = summarizer_mark(line.tone, p);
    let words_ink = if line.tone == Phase::Run {
        p.ink
    } else {
        p.in_words(ink)
    };
    // The bar and the second line start under the words, past the mark.
    let under = 22.;
    col()
        .key("context-summarizer")
        .w_full()
        .min_w(0.)
        .gap(S6)
        .mb(14.)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .items_start()
                .gap(S8)
                .child(icon(glyph, 14., ink).mt(2.))
                .child(
                    words(line.words, 12., MEDIUM, words_ink)
                        .grow(1.)
                        .shrink()
                        .min_w(0.)
                        .wrap(),
                )
                .children(line.count.map(|count| words(count, 12., REGULAR, p.ink_3))),
        )
        .children(line.share.map(|share| {
            row()
                .w_full()
                .pl(under)
                .child(summarizer_bar(share, line.tone, 4., p))
        }))
        .children(line.sub.map(|sub| {
            words(sub, 11.5, REGULAR, p.ink_3)
                .pl(under)
                .min_w(0.)
                .wrap()
        }))
        .children(
            line.no_model
                .map(|cause| no_summary_model(p, cause, false).pl(under)),
        )
}

/// What was read of a quick session, `held`, as the ordinary panes take an
/// Alfonso's: a good answer stays shown while the session can't be read, and
/// without one the pane says why there is none.
pub(in crate::panes) fn quick_answer<'a, T>(
    s: &App,
    which: impl crate::state::Which,
    held: Option<&'a Result<T, String>>,
) -> Result<&'a T, String> {
    match held {
        Some(Ok(answer)) => Ok(answer),
        held => match (crate::panes::out_of_reach(s, which), held) {
            (Some(why), _) => Err(why.to_owned()),
            (None, Some(Err(reason))) => Err(reason.clone()),
            (None, _) => Err(alfonso_core::panes::context_map::READING.to_owned()),
        },
    }
}

pub(super) fn status(s: &App, pane: u64, agent: &Agent) -> Drawn {
    let session = live_session(&s.data, &agent.id);
    let breakdown = rules::live_answer(&session, |session| s.data.breakdown(session)).ok();
    let meta = rules::live_answer(&session, |session| s.data.meta(session));
    // Magic Context's summarizer, under the meter while it runs, waits, is
    // paused, or has just finished a "Summarize history" run.
    let summarizing = rules::live_answer(&session, |session| s.data.summarizer(session))
        .ok()
        .and_then(|read| summarizer::pane_line(read, s.fleet_model().now, s.zone()));
    let status = rules::live_status(breakdown, meta, s.fleet_model().now, room(pane));
    match status {
        Ok(status) => {
            let tint = accent(Some(agent), &s.palette).color();
            draw(
                status,
                pane,
                tint,
                summarizing,
                |scroller| scroller,
                &s.palette,
            )
        }
        Err(reason) => crate::panes::notice(s, pane, Component::Context, &reason),
    }
}

/// [`status`] of the quick session `about`: from what was read of it alone,
/// with no word of the summarizer, which has no control here.
pub(super) fn quick_status(s: &InWindow, pane: u64, about: &About, headed: bool) -> Drawn {
    let About::Quick(chat, _) = about else {
        unreachable!("an Alfonso's context has its own status")
    };
    let reading = s.data.quick_sessions.readers.of(chat);
    let breakdown: Option<&Breakdown> = reading
        .and_then(Reading::breakdown)
        .and_then(|answer| answer.as_ref().ok());
    let meta: Result<&Meta, String> = quick_answer(s, s.id(), reading.and_then(Reading::meta));
    let room = crate::panes::fitted_room(pane, headed);
    match rules::live_status(breakdown, meta, s.fleet_model().now, room) {
        Ok(status) => {
            let tint = accent(None, &s.palette).color();
            let noting = |scroller| {
                crate::panes::noting_scroll(scroller, s, pane, Component::Context, about)
            };
            draw(status, pane, tint, None, noting, &s.palette)
        }
        Err(reason) => crate::panes::notice_headed(s, pane, Component::Context, &reason, headed),
    }
}

/// The key of the part of pane `pane` that scrolls.
pub(in crate::panes) fn scroll_key(pane: u64) -> String {
    format!("context-live-scroll-{pane}")
}

fn draw(
    status: rules::Status,
    pane: u64,
    tint: Color,
    summarizing: Option<PaneLine>,
    scrolls: impl FnOnce(El) -> El,
    p: &Palette,
) -> Drawn {
    let rules::Status {
        usage,
        meter: bar,
        share,
        body,
    } = status;
    let bare = matches!(body, Body::Strip { .. });
    let body = match body {
        Body::Strip { caption, cache } => row()
            .key(format!("context-live-strip-{pane}"))
            .w_full()
            .grow(1.)
            .min_h(0.)
            .center_y()
            .px(GUTTER)
            .gap(STRIP_GAP)
            .children(caption.map(|caption| heading(caption, p)))
            .child(usage_line(usage, false, p))
            .children(bar.map(|bar| meter(bar, false, tint, p)))
            .children(cache.map(|cache| {
                row()
                    .center_y()
                    .gap(5.)
                    .children(
                        cache
                            .label
                            .map(|label| words(label, 11.5, REGULAR, p.ink_3)),
                    )
                    .child(figure_value(cache.value, REGULAR, p))
            })),
        Body::Live { figures, error } => {
            let top = row()
                .items_end()
                .justify_between()
                .gap(S12)
                .child(usage_line(usage, true, p))
                .children(share.map(|share| words(share, 12., REGULAR, p.ink_3)));
            let rows = col()
                .mt(if bar.is_none() { 12. } else { 0. })
                .gap(ROW_GAP)
                .children(figures.into_iter().map(|f| figure(f, p)));
            let content = col()
                .w_full()
                .px(GUTTER)
                .pb(END)
                .child(top)
                .children(bar.map(|bar| row().mt(10.).mb(14.).child(meter(bar, true, tint, p))))
                .children(summarizing.map(|line| summarizer_line(line, p)))
                .child(rows)
                .children(error.map(|error| words(error, 11.5, REGULAR, p.ink_3).mt(10.).wrap()));
            scrolls(crate::ui::scroll_fade(
                col()
                    .key(scroll_key(pane))
                    .w_full()
                    .grow(1.)
                    .min_h(0.)
                    .scroll(ScrollSpec::default()),
                FADE,
            ))
            .child(content)
        }
        Body::Card { .. } | Body::Full { .. } => unreachable!(),
    };
    Drawn {
        recessed: false,
        column: None,
        body,
        count: None,
        bare,
        trailing: None,
    }
}

#[cfg(test)]
mod tests {
    use alfonso_core::live_context::home_session;
    use rune::Runtime;

    use super::*;
    use crate::screen_tests::{rect_of, settle, top_of, window_of};

    fn live_window(size: (f32, f32)) -> Runtime<App> {
        let mut rt = window_of(size);
        rt.update(|s, _| crate::live_context_scene(s));
        settle(&mut rt, 2);
        rt
    }

    #[test]
    fn the_live_context_window_shows_pinned_figures_and_its_strip() {
        let tall = live_window((520., 900.));
        assert!(rect_of(&tall, "context-live-scroll-2").is_some());
        for words in [
            "80",
            "/ 99k",
            "<1%",
            "1 · newest 19675d ago",
            "1",
            "Idle",
            "0",
            "–",
        ] {
            assert!(top_of(&tall, words).is_some(), "missing {words:?}");
        }
        let y = |words| top_of(&tall, words).unwrap();
        assert!(y("Compartments") < y("Queued stamps"));
        assert!(y("Queued stamps") < y("Historian"));
        assert!(y("Historian") < y("Memories"));
        assert!(y("Memories") < y("Cache"));
        assert!(top_of(&tall, "Drops execute at").is_none());

        let strip = live_window((760., 150.));
        assert!(rect_of(&strip, "context-live-strip-2").is_some());
        for words in ["CONTEXT", "80", "/ 99k", "Cache", "–"] {
            assert!(top_of(&strip, words).is_some(), "missing {words:?}");
        }
        assert!(top_of(&strip, "<1%").is_none());
        assert!(top_of(&strip, "Queued stamps").is_none());
    }

    /// Without a model for summaries: what waits stands at the end of the
    /// headline's line, the reason under it, and the button and the time of
    /// the next try on one line under that.
    #[test]
    fn a_missing_summary_model_has_its_button_and_the_next_try_on_one_line() {
        for size in [(1280., 900.), (420., 700.)] {
            let show = crate::dialog::command_sheet::scenes::SUMMARIZER_SCENES
                .iter()
                .find(|(name, _)| *name == "pane-context-summarizer-no-model")
                .unwrap()
                .1;
            let mut rt = window_of(size);
            rt.update(|s, _| show(s));
            settle(&mut rt, 3);
            let elements = rt.elements();
            let at = |words: &str| {
                let found = elements.iter().find(|e| {
                    !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with(words))
                });
                found.unwrap_or_else(|| panic!("{words:?} is drawn")).rect
            };
            let middle = |[_, y, _, h]: [f32; 4]| y + h / 2.;
            let (head, count) = (at("No model for summaries"), at("36 messages wait"));
            assert!((middle(head) - middle(count)).abs() < 1.);
            assert!(count[0] >= head[0] + head[2]);
            let why = at("The pay-per-use key");
            let button = rect_of(&rt, "summarizer-model-routing").unwrap();
            let next = at("Tries again at 11:08");
            assert!(why[1] >= head[1] + head[3]);
            assert!(button[1] >= why[1] + why[3]);
            assert!(
                (middle(button) - middle(next)).abs() < 1.,
                "{button:?} {next:?}"
            );
            assert_eq!(button[0], why[0]);
            assert!(next[0] >= button[0] + button[2] + 6.);
            // As far from the meter over it as from the figures under it.
            let block = rect_of(&rt, "context-summarizer").unwrap();
            let figures = at("Compartments");
            assert!((figures[1] - (block[1] + block[3]) - 14.).abs() < 1.);
            // The figures of a chat somebody uses.
            for words in ["142k", "/ 200k", "38 · newest 5h ago"] {
                assert!(top_of(&rt, words).is_some(), "missing {words:?}");
            }
        }
    }

    #[test]
    fn the_live_context_window_says_why_it_has_no_figures() {
        let mut rt = live_window((520., 900.));
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        let home = home_session(&agent, &rt.state.data.residences).unwrap();
        let session = rt.state.data.runners.context_ref(home).unwrap();
        rt.update(|s, _| s.data.metas.keep(|_| false));
        rt.frame(0.);
        assert!(top_of(&rt, "Reading…").is_some());
        assert!(top_of(&rt, "80").is_none());

        rt.update(|s, _| {
            let reads = &mut s.data.breakdowns;
            let mut unmanaged = reads.of(&session).unwrap().as_ref().unwrap().clone();
            unmanaged.managed = false;
            reads.apply(&session, Ok(unmanaged));
        });
        rt.frame(0.);
        assert!(top_of(&rt, "Magic Context doesn’t manage this session.").is_some());

        rt.update(|s, _| {
            s.data.residences.rows.remove(&agent);
        });
        rt.frame(0.);
        assert!(top_of(&rt, "This Fonso has no session to read.").is_some());
    }
}
