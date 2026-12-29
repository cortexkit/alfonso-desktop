//! The Alfonso pane: whose group this is and what it last said of itself.

use alfonso_core::model::Agent;
use alfonso_core::panes::alfonso::{self, Form, LineSizes, StateChip, StateTone};
use rune::{Color, El, KeyEvent, TextStyle, Tx, col, el, row, text};

use super::{Drawn, room};
use crate::icons::{BELL, CHEVRON_RIGHT};
use crate::palette::Palette;
use crate::state::{App, InWindow};
use crate::ui::scale::{RADIUS_CARD, S2, S6, S8, S10, S12};
use crate::ui::{BOLD, REGULAR, accent, avatar, icon, kit};

const PAD: f32 = 10.;
const GAP: f32 = 6.;
const LINE_SIZES: LineSizes = LineSizes {
    status: 18.,
    model: 15.,
    gap: GAP,
};
const GUTTER: f32 = 14.;
const INNER_RADIUS: f32 = 11.;

pub(super) fn state_chip(s: &App, agent: &Agent, state: StateChip) -> El {
    let (ink, dot) = state_colours(state.tone, accent(Some(agent), &s.palette), &s.palette);
    kit::tag(
        s,
        state.text,
        kit::Tone::State {
            ink,
            dot: Some(dot),
        },
        None,
    )
}

/// The ink of a state's words and the colour of the dot before them. As on
/// the phone, the words are always in soft ink and only the dot takes the
/// Alfonso's colour, while it works; a resting Alfonso's dot is a faint
/// grey.
fn state_colours(tone: StateTone, tint: crate::palette::Srgb, p: &Palette) -> (Color, Color) {
    let faint = Color { a: 0.55, ..p.ink_4 };
    match tone {
        StateTone::Working => (p.ink_2, p.working_chip(tint).0),
        StateTone::Waiting => (p.ink_2, faint),
        StateTone::Quiet => (p.ink_3, faint),
    }
}

pub(super) fn needs_badge(s: &App, count: usize) -> El {
    kit::tag(s, count.to_string(), kit::Tone::Waiting, Some(&BELL)).key("alfonso-needs")
}

/// A state or count competes with the name, not the project and program.
pub(super) fn identity_lines(
    name: El,
    place: El,
    marks: impl IntoIterator<Item = El>,
    line_gap: f32,
) -> El {
    col()
        .grow(1.)
        .shrink()
        .min_w(0.)
        .gap(line_gap)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .center_y()
                .gap(S10)
                .child(name.grow(1.).min_w(0.).shrink().truncate())
                .children(marks),
        )
        .child(place.w_full().min_w(0.).truncate())
}

fn line(words: impl Into<String>, size: f32, weight: f32, ink: Color) -> El {
    // Use the pane's standard line-height multiplier.
    let leading = (1. + 5_f32.sqrt()) / 2.;
    text(words.into())
        .font(TextStyle::new(size, weight).lh(size * leading))
        .color(ink)
        .nowrap()
}

/// The pane's content for `agent`, in pane `pane`.
pub fn pane(s: &InWindow, pane: u64, agent: &Agent) -> Option<Drawn> {
    let (form, short) = alfonso::form(room(pane));
    let p = &s.palette;
    // Of a Fonso that lives where the app can't reach it, nobody here knows
    // what it does now.
    let state = alfonso::state_chip(agent, s.fleet_model().now, short)
        .filter(|_| s.data.moved_away(&agent.id).is_none())
        .map(|state| state_chip(s, agent, state));
    let count = s.agent_model(&agent.id).needs();
    let needs = (count > 0).then(|| needs_badge(s, count));
    let contents = if form == Form::Strip {
        row()
            .w_full()
            .h_full()
            .px(GUTTER)
            .gap(S10)
            .center_y()
            .child(details_head(
                s,
                pane,
                agent,
                row()
                    .center_y()
                    .gap(S10)
                    .child(avatar(s, agent, 26.))
                    .child(line(&agent.name, 13.5, BOLD, p.ink)),
            ))
            .children(state)
            .child(
                line(status(s, agent), 12.5, REGULAR, p.ink_2)
                    .grow(1.)
                    .truncate(),
            )
            .children(needs)
    } else {
        full(s, pane, agent, form == Form::Compact, state, needs)
    };
    Some(Drawn {
        recessed: false,
        column: None,
        body: el()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .radius(INNER_RADIUS)
            .gradient(p.summary_wash(agent), p.sheet)
            .child(contents),
        count: None,
        bare: true,
        trailing: None,
    })
}

fn full(
    s: &InWindow,
    pane: u64,
    agent: &Agent,
    compact: bool,
    state: Option<El>,
    needs: Option<El>,
) -> El {
    let p = &s.palette;
    let marks = row().center_y().gap(S6).children(state).children(needs);
    let name = identity_lines(
        line(&agent.name, 16., BOLD, p.ink),
        line(alfonso::place_words(agent), 11.5, REGULAR, p.ink_3),
        Some(marks),
        S2,
    );
    let head = row()
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S12)
        .child(avatar(s, agent, if compact { 36. } else { 46. }))
        .child(name);
    col()
        .w_full()
        .h_full()
        .px(GUTTER)
        .py(PAD)
        .gap(GAP)
        .child(details_head(s, pane, agent, head))
        .child(below(pane, agent, &status(s, agent), p))
        .children(plan_line(s, pane, agent))
}

/// The line at the pane's foot while the person can still choose when
/// to apply a plan. A press opens what changed. An Alfonso a paired
/// computer holds shows the plan that computer reports, applied there.
fn plan_line(s: &InWindow, pane: u64, agent: &Agent) -> Option<El> {
    use alfonso_core::panes::plan_change as rules;
    let plan = s.data.plan_offered(agent)?;
    let p = &s.palette;
    let (fill, dot) = p.on_ground_line(accent(Some(agent), p));
    let id = agent.id.clone();
    let drawn = crate::dialog::plan_change::Drawn::of(s, &id, plan);
    Some(
        row()
            .key(format!("alfonso-plan-{pane}"))
            .w_full()
            .min_w(0.)
            .gap(S8)
            .center_y()
            .radius(RADIUS_CARD)
            .px(S10)
            .py(S6)
            .fill(fill)
            .role("button")
            .label(rules::mark_label(plan))
            .focusable(true)
            .keyboard_focus_only()
            .preserve_focus_on_press(true)
            .press_on_return()
            .cursor(rune::Cursor::Pointer)
            .child(el().size(7., 7.).radius(3.5).fill(dot).a11y_hidden())
            .child(
                line(rules::pane_line(plan), 12.5, REGULAR, p.ink)
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            )
            .child(icon(&CHEVRON_RIGHT, 14., p.ink_3).a11y_hidden())
            .on_press(move |s: &mut App, tx: &mut Tx| {
                crate::dialog::plan_change::open_drawn(s, &id, &drawn, tx)
            }),
    )
}

fn details_head(s: &InWindow, pane: u64, agent: &Agent, head: El) -> El {
    let window = s.id();
    // The layout grip owns the pane's header while panes can be moved.
    if s.windows.get(window).layout.on || !crate::dialog::details::can_open(s, &agent.id) {
        return head;
    }
    let id = agent.id.clone();
    head.key(format!("alfonso-details-head-{pane}"))
        .role("button")
        .label(alfonso_core::panes::details_dialog::command_words(
            &agent.name,
        ))
        .focusable(true)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .press_on_return()
        .cursor(rune::Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| crate::dialog::details::open(s, &id, tx))
}

/// What the Fonso last said of itself, or where it is while that can't be
/// read from here.
fn status<'a>(s: &'a App, agent: &'a Agent) -> std::borrow::Cow<'a, str> {
    match s.data.moved_away(&agent.id) {
        Some(away) => away.in_a_pane().into(),
        None => agent.status.as_str().into(),
    }
}

fn below(pane: u64, agent: &Agent, status: &str, p: &Palette) -> El {
    let key = format!("alfonso-below-{pane}");
    // Measure the space the laid-out head leaves instead of guessing its
    // height from the font or whether the state and count are present.
    let height = rune::memo::layout_size(&key).map_or(f32::INFINITY, |[_, h]| h);
    let model = alfonso::model_words(agent);
    let (lines, model_fits) = alfonso::fit(height, status, &model, LINE_SIZES);
    col()
        .key(key)
        .grow(1.)
        .min_h(0.)
        .gap(LINE_SIZES.gap)
        .children((lines > 0).then(|| {
            text(status)
                .font(TextStyle::new(13., REGULAR).lh(LINE_SIZES.status))
                .color(p.ink_2)
                .max_lines(lines)
        }))
        .children(model_fits.then(|| {
            text(model)
                .font(TextStyle::new(11., REGULAR).lh(LINE_SIZES.model))
                .color(p.ink_3)
                .truncate()
        }))
}

/// This pane takes no keys of its own; the window can still navigate it.
pub fn key(_s: &mut App, _pane: u64, _agent: &str, _ev: &KeyEvent, _tx: &mut Tx) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use alfonso_core::model::{AgentState, Source};
    use rune::Runtime;

    use super::*;
    use crate::screen_tests::{rect_of, settle, top_of, window_of, window_starting};
    use crate::views::Component;

    fn alone(size: (f32, f32)) -> (Runtime<App>, Agent) {
        let mut rt = window_of(size);
        let agent = crate::rail::order(&rt.state.model, None)[0].clone();
        let id = agent.id.clone();
        rt.update(move |s, _| s.show_pane_alone(id, Component::Alfonso));
        settle(&mut rt, 4);
        (rt, agent)
    }

    #[test]
    fn a_working_state_has_a_coloured_dot_a_waiting_one_a_faint_dot_and_neither_has_a_fill() {
        let (mut rt, agent) = alone((760., 900.));
        // The fills of the 6-point dots drawn inside the state's own box.
        let dots = |rt: &Runtime<App>, state: &str| {
            let nodes = rt.elements();
            let tag = nodes
                .iter()
                .find(|node| {
                    node.role == "label"
                        && node
                            .label
                            .as_deref()
                            .is_some_and(|label| label.starts_with(state))
                })
                .unwrap();
            assert_eq!(tag.fill.a, 0., "a state is words, with no box behind it");
            let [x, y, w, h] = tag.rect;
            nodes
                .iter()
                .filter(|node| {
                    let [dx, dy, dw, dh] = node.rect;
                    dw == 6. && dh == 6. && dx >= x && dx <= x + w && dy >= y && dy <= y + h
                })
                .map(|node| node.fill)
                .collect::<Vec<_>>()
        };
        let working = dots(&rt, "Working");
        assert_eq!(working.len(), 1, "a Fonso at work shows one dot");
        assert!(working[0].a > 0., "the dot is drawn in the state's colour");
        rt.update(move |s, _| {
            s.model
                .agents
                .iter_mut()
                .find(|a| a.id == agent.id)
                .unwrap()
                .state = AgentState::Waiting;
        });
        rt.frame(0.);
        // As on the phone, a resting Alfonso's dot is a faint grey, never
        // its own colour.
        let waiting = dots(&rt, "Waiting");
        assert_eq!(waiting.len(), 1, "a waiting Fonso shows one faint dot");
        assert_ne!(
            waiting[0], working[0],
            "only a working dot takes the colour"
        );
    }

    #[test]
    fn the_short_window_draws_one_row_and_the_tall_window_draws_the_full_pane() {
        let (short, agent) = alone((760., 140.));
        let pane = rect_of(&short, "pane-2").unwrap();
        assert!(pane[3] < 84., "{}-point pane is not short", pane[3]);
        let name = top_of(&short, &agent.name).unwrap();
        let status = top_of(&short, &agent.status).unwrap();
        assert!(
            (name - status).abs() <= 2.,
            "name at {name}, status at {status}"
        );
        assert_eq!(top_of(&short, &agent.model), None);
        assert_eq!(top_of(&short, "FONSO"), None);

        let (tall, agent) = alone((520., 900.));
        let name = top_of(&tall, &agent.name).unwrap();
        let place = top_of(&tall, "bakery-orders · OpenCode 2").unwrap();
        let status = top_of(&tall, &agent.status).unwrap();
        let model = top_of(&tall, "opus 4.x · max").unwrap();
        assert!(name < place && place < status && status < model);
        assert_eq!(top_of(&tall, "FONSO"), None);
    }

    #[test]
    fn a_shallow_head_only_shows_whole_status_lines() {
        let (rt, agent) = alone((250., 202.));
        let [_, below, _, height] = rect_of(&rt, "alfonso-below-2").unwrap();
        assert!(
            (36. ..54.).contains(&height),
            "{height} points below the head"
        );
        let status = rt
            .elements()
            .into_iter()
            .find(|el| el.text.as_deref() == Some(agent.status.as_str()) && !el.exiting)
            .unwrap()
            .rect;
        assert_eq!(status[1], below);
        assert_eq!(status[3], 36.);
        assert_eq!(top_of(&rt, &agent.model), None);
        assert!(top_of(&rt, "Working · 9m").unwrap() < below);
    }

    #[test]
    fn the_compact_head_has_room_for_two_status_lines() {
        let scene = crate::reference_scenes::SCENES
            .iter()
            .find(|(name, _)| *name == "ref-focus")
            .unwrap()
            .1;
        let mut rt = window_starting((1280., 800.), scene);
        settle(&mut rt, 5);
        let elements = rt.elements();
        let status = elements
            .iter()
            .find(|e| {
                !e.exiting
                    && e.text
                        .as_deref()
                        .is_some_and(|s| s.starts_with("Planning the pickup times with Ada."))
            })
            .unwrap();
        assert_eq!(status.text_size.unwrap()[1], 36.);
        let place = elements
            .iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some("bakery-orders · OpenCode 2"))
            .unwrap();
        assert!(place.rect[1] + place.rect[3] <= status.rect[1]);
        assert!(!place.text_cut);
    }

    #[test]
    fn a_live_row_without_detail_still_shows_and_a_partial_read_replaces_the_model() {
        let (mut rt, agent) = alone((520., 900.));
        let id = agent.id.clone();
        let name = agent.name.clone();
        rt.update(move |s, _| {
            s.model.source = Source::Live;
            let a = s.model.agents.iter_mut().find(|a| a.id == id).unwrap();
            a.project.clear();
            a.status = "  ".into();
            a.model.clear();
            a.state = AgentState::Unknown;
            a.since = 0;
        });
        settle(&mut rt, 4);
        assert!(top_of(&rt, &name).is_some());
        assert!(top_of(&rt, "OpenCode 2").is_some());
        assert_eq!(top_of(&rt, &agent.status), None);
        assert_eq!(top_of(&rt, "  "), None);
        assert_eq!(top_of(&rt, &agent.model), None);
        assert_eq!(top_of(&rt, "Idle"), None);

        rt.update(move |s, _| {
            let a = s
                .model
                .agents
                .iter_mut()
                .find(|a| a.id == agent.id)
                .unwrap();
            a.model = "opus 4.x · max".into();
            a.unreadable = vec!["board".into(), "asks".into()];
        });
        settle(&mut rt, 4);
        assert!(
            top_of(
                &rt,
                "Agent Coordination couldn’t read its board and asks just now."
            )
            .is_some()
        );
        assert_eq!(top_of(&rt, "opus 4.x · max"), None);
    }
}

#[cfg(test)]
mod colour_tests {
    use super::*;
    use crate::palette::{Srgb, Theme};

    /// A working Alfonso's words stay in soft ink, as on the phone; only its
    /// dot takes the Alfonso's colour. A resting one has a faint dot.
    #[test]
    fn only_a_working_dot_takes_the_alfonsos_colour() {
        let p = Palette::of(&Theme::DEFAULT_LIGHT);
        let tint = Srgb::rgb(0x894599);
        let (words, dot) = state_colours(StateTone::Working, tint, &p);
        assert_eq!(words, p.ink_2);
        assert_eq!(dot, p.working_chip(tint).0);
        for tone in [StateTone::Waiting, StateTone::Quiet] {
            let (words, dot) = state_colours(tone, tint, &p);
            assert_ne!(words, p.working_chip(tint).0);
            assert_eq!(dot, Color { a: 0.55, ..p.ink_4 });
        }
    }
}
