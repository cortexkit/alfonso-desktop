//! An Alfonso's asks pane: the asks it has open with the person, and the closed ones.

use std::collections::HashMap;

use alfonso_core::model::{Agent, Ask, ClosedAsk, Thread};
use alfonso_core::panes::ask_dialog::closed_draft::MARK;
use alfonso_core::panes::asks::{self as rules, CardFit, Outcome, Rows, ThreadMark};
use alfonso_core::panes::empty::{Empty, Quiet};
use rune::{
    Color, Cursor, El, GrowthSpec, Key, KeyEvent, ScrollSpec, TextStyle, Tx, col, el, row, text,
};

use super::{Drawn, detail_end};
use crate::fonts::SERIF;
use crate::holder::pane_key;
use crate::icons;
use crate::palette::Palette;
use crate::source::agent_reads::Page;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{self, S4, S6, S10};
use crate::ui::{BOLD, REGULAR, SEMIBOLD, accent, avatar, icon, kit, label};

// Ask card spacing.
const GUTTER: f32 = 14.;
const END: f32 = 14.;
const CARD_GAP: f32 = 10.;
const CARD_X: f32 = 12.;
const CARD_Y: f32 = 10.;
const STRIP_GAP: f32 = 12.;
const FADE: f32 = 18.;
const QUESTION_LINE: f32 = 18.;

/// Each pane has its own switch and cursor, even beside another Asks pane.
/// Each window keeps its own, in its `PaneViews`.
#[derive(Default)]
pub struct State(HashMap<u64, Selection>);

#[derive(Clone, Copy, Default)]
struct Selection {
    closed: bool,
    cursor: Option<usize>,
}

impl State {
    pub(super) fn showing_closed(&self, pane: u64) -> bool {
        self.selection(pane).closed
    }

    fn selection(&self, pane: u64) -> Selection {
        self.0.get(&pane).copied().unwrap_or_default()
    }

    fn show(&mut self, pane: u64, closed: bool) {
        let (closed, cursor) = rules::show_closed_asks(closed);
        self.0.insert(pane, Selection { closed, cursor });
    }
}

/// For a picture: pane `pane` shows its closed questions.
pub(crate) fn scene_closed(s: &mut App, pane: u64) {
    s.windows.scene_mut().panes.asks.show(pane, true);
}

fn strip(strip: rules::Strip, p: &Palette) -> Drawn {
    let mut body = row()
        .key("asks-strip")
        .w_full()
        .grow(1.)
        .min_h(0.)
        .center_y()
        .px(GUTTER)
        .gap(STRIP_GAP)
        .child(label(
            rules::CAPTION.to_ascii_uppercase(),
            10.5,
            SEMIBOLD,
            p.ink_3,
        ))
        .child(label(
            strip.count,
            15.,
            BOLD,
            if strip.quiet { p.ink_3 } else { p.ink },
        ));
    if let Some(oldest) = strip.oldest {
        body = body.child(label(oldest, 11.5, REGULAR, p.ink_3));
    }
    Drawn {
        recessed: false,
        column: None,
        body,
        count: None,
        bare: true,
        trailing: None,
    }
}

/// The pane's content for `agent`, in pane `pane`.
pub fn pane(s: &InWindow, pane: u64, agent: &Agent) -> Option<Drawn> {
    let asks = s.agent_model(&agent.id).asks();
    let p = &s.palette;
    if super::room(pane).is_some_and(|[_, height]| rules::is_strip(height)) {
        s.window().panes.detail_end.clear(pane);
        return Some(strip(rules::strip(&asks.open, s.fleet_model().now), p));
    }

    let selection = s.window().panes.asks.selection(pane);
    // The ask the arrows reached shows its ring only while the pane holds
    // the keyboard.
    let ring = super::ringed(s, pane, selection.cursor);
    let count = rules::header_count(asks.open.len());
    let list = col().w_full().px(GUTTER).pb(END).gap(CARD_GAP);
    let viewport_key = viewport_key(pane);
    // An empty list's look stands in the scrolling viewport, inside the
    // list's gutters and its padding at the end.
    let empty = |glyph, empty: &Empty| {
        let room = super::empty_room(pane, &viewport_key, [2. * GUTTER, END]);
        super::empty(p, glyph, empty, room, |short| note(short, p))
    };
    let list = match asks.shown(selection.closed, &agent.name) {
        Rows::Closed { rows, empty: quiet } => {
            let failed = s
                .data
                .details
                .older_asks(&agent.id)
                .and_then(|older| older.failed.as_deref());
            match quiet {
                Some(Quiet::Empty(words)) => list.child(empty(&icons::INBOX, &words)),
                Some(Quiet::Line(words)) => list.child(note(words, p)),
                None => list.child(closed_cards(s.id(), agent, pane, rows.len())),
            }
            .children(failed.map(|reason| note(&rules::older_asks_failed(reason), p)))
            .child(detail_end::marker())
        }
        Rows::Open { rows, empty: words } => {
            // An empty list says that nothing waits only once the asks have
            // been read.
            let nothing = |words: Empty| match s.fleet_model().asks_unread {
                Some(unread) => note(unread, p),
                None => empty(&icons::CIRCLE_CHECK, &words),
            };
            list.children(words.map(nothing))
                .children(rows.iter().enumerate().map(|(at, q)| {
                    let id = q.id.clone();
                    ask_card(
                        s,
                        q,
                        // The same record the Asks page and the ask's own
                        // dialog read, so a reply not yet opened is marked
                        // here too and loses its mark everywhere at once.
                        &q.thread_state(s.panes.needs.seen_replies.get(&q.id)),
                        false,
                        ring == Some(at),
                        CardFit::FULL,
                    )
                    // Give the pane focus so the dialog can return it there on close.
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        crate::ui::focus(tx, pane_key(pane));
                        super::ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), &id);
                    })
                }))
        }
    };
    let viewport = crate::ui::scroll_fade(
        col()
            .key(viewport_key)
            .w_full()
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default()),
        FADE,
    )
    .child(list);
    let viewport = if selection.closed {
        let page = Page::ClosedAsks(agent.id.clone());
        let params = (!s.sample()).then(|| s.data.detail_page(&page)).flatten();
        detail_end::watch(s, pane, viewport, page, params, END)
    } else {
        s.window().panes.detail_end.clear(pane);
        viewport
    };
    Some(Drawn {
        recessed: false,
        column: None,
        body: viewport,
        count,
        bare: false,
        trailing: Some(header_switch(s, pane, selection.closed)),
    })
}

/// The switch between the open asks and the closed ones, at the far end of
/// the pane header.
fn header_switch(s: &App, pane: u64, closed: bool) -> El {
    let choices = rules::list_switch(closed).map(|(title, _)| kit::Choice::text(title));
    kit::choice(
        s,
        format!("asks-switch-{pane}"),
        "Which asks to show",
        &choices,
        usize::from(closed),
        move |s, index, tx| {
            let show_closed = rules::closed_choice(index);
            let asks = &s.windows.get(tx.window_key()).panes.asks;
            if asks.selection(pane).closed != show_closed {
                let asks = &mut s.windows.get_mut(tx.window_key()).panes.asks;
                asks.show(pane, show_closed);
            }
            if tx.press_point().is_some() {
                crate::ui::focus(tx, pane_key(pane));
            }
        },
    )
}

fn note(words: &str, p: &Palette) -> El {
    super::note(words, p)
}

fn question(words: &str, p: &Palette) -> El {
    text(alfonso_core::panes::notices_panel::preview_words(words))
        .font(TextStyle::new(14., REGULAR).lh(QUESTION_LINE).family(SERIF))
        .color(p.ink)
        .wrap()
}

fn card_frame(reached: bool, p: &Palette) -> El {
    col()
        .w_full()
        .px(CARD_X)
        .py(CARD_Y)
        .radius(10.)
        .border(
            1.,
            if reached {
                p.picked_rule_strong
            } else {
                p.rule
            },
        )
        .border_layout()
        .hover_border(p.rule_2)
        .cursor(Cursor::Pointer)
        .role("button")
}

pub(super) fn ask_card(
    s: &InWindow,
    q: &Ask,
    thread: &Thread,
    who: bool,
    reached: bool,
    fit: CardFit,
) -> El {
    let p = &s.palette;
    let news = super::document::file_news(s, q);
    let card = rules::ask_card(
        q,
        s.agent(&q.agent),
        (thread, news),
        who,
        fit.detail,
        s.fleet_model().now,
    );
    let replied = matches!(card.thread, Some(ThreadMark::Replied(_)));
    let mut words = question(&q.q, p);
    if let Some(lines) = fit.question_lines {
        words = words.max_lines(lines);
    }
    let mut body = card_frame(reached, p)
        .key(format!("ask-{}", q.id))
        .label(card.label)
        .gap(CardFit::GAP)
        .fill(p.sheet_2)
        .child(words);
    if fit.fill {
        body = body.h_full();
    }
    if replied && !reached {
        body = body.border(1., p.info_rule).border_layout();
    }
    if let Some(detail) = card.detail {
        body = body.child(
            text(detail)
                .font(TextStyle::new(11.5, REGULAR).lh(15.))
                .color(p.ink_2)
                .truncate(),
        );
    }
    // The note the person kept the question with is theirs, not the
    // agent's, so it reads apart from the agent's words: quieter, slanted.
    if let Some(note) = card.note {
        body = body.child(
            text(note)
                .key(format!("ask-note-{}", q.id))
                .font(TextStyle::new(11.5, REGULAR).lh(15.).italic())
                .color(p.ink_3)
                .truncate(),
        );
    }
    let mut meta = row()
        .w_full()
        .h(CardFit::META)
        .center_y()
        .gap(S6)
        .children(card.asker.map(|agent| avatar(s, agent, 18.)))
        .children(
            card.asker_name
                .map(|name| label(name, 11., BOLD, p.ink).truncate()),
        );
    if let Some(approval) = card.approval {
        meta = meta.child(label(approval, 11., SEMIBOLD, p.ink));
    }
    if let Some(kept) = card.kept {
        meta = meta.child(
            row()
                .key(format!("ask-kept-{}", q.id))
                .gap(S4)
                .px(S6)
                .radius(5.)
                .center_y()
                .fill(p.sheet_3)
                .child(icon(&icons::BOOKMARK, 10., p.ink_2))
                .child(label(kept, 11., SEMIBOLD, p.ink_2)),
        );
    }
    if let Some(mark) = card.thread {
        let (kind, mark) = match mark {
            ThreadMark::Waiting(mark) => ("waiting", mark),
            ThreadMark::Replied(mark) => ("replied", mark),
        };
        meta = meta.child(
            row()
                .key(format!("ask-{kind}-{}", q.id))
                .px(S6)
                .radius(5.)
                .fill(if replied { p.info_wash } else { p.sheet_3 })
                .shrink()
                .child(
                    label(mark, 11., SEMIBOLD, if replied { p.info } else { p.ink_2 }).truncate(),
                ),
        );
    }
    body.child(
        meta.child(el().grow(1.))
            .child(label(card.age, 11., REGULAR, p.ink_3)),
    )
}

fn closed_cards(window: WindowId, agent: &Agent, pane: u64, count: usize) -> El {
    let key_of = agent.id.clone();
    let row_of = agent.id.clone();
    col()
        .key(format!("closed-asks-{pane}"))
        .w_full()
        .gap(CARD_GAP)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            94.,
            move |s: &App, at| {
                format!(
                    "closed-{}",
                    s.agent_model(&key_of).closed_asks().unwrap()[at].id
                )
                .into()
            },
            move |s: &App, at| {
                #[cfg(test)]
                crate::screen_tests::kept_rows::List::Asks.built();
                let q = &s.agent_model(&row_of).closed_asks().unwrap()[at];
                let p = &s.palette;
                let tint = accent(s.agent(&row_of), p).color();
                let here = &InWindow::new(s, window);
                let reached =
                    super::ringed(here, pane, here.window().panes.asks.selection(pane).cursor)
                        == Some(at);
                let (agent, row) = (row_of.clone(), q.clone());
                // A press opens the closed ask, read only.
                let draft = super::ask_dialog::holds_draft(s, &q.id);
                closed_card(q, reached, draft, tint, s.fleet_model().now, p).on_press(
                    move |s: &mut App, tx: &mut Tx| {
                        crate::ui::focus(tx, pane_key(pane));
                        super::ask_dialog::open_closed(
                            s,
                            crate::dialog::one_holder::By::Press(tx),
                            &agent,
                            &row,
                        );
                    },
                )
            },
        )
}

fn viewport_key(pane: u64) -> String {
    format!("asks-scroll-{pane}")
}

/// `draft` marks a question that still holds words or pictures the person
/// was writing to it when it closed.
fn closed_card(
    q: &ClosedAsk,
    reached: bool,
    draft: bool,
    tint: Color,
    now: i64,
    p: &Palette,
) -> El {
    let card = rules::closed_meta(q, now);
    let spoken = if draft {
        format!("{}, {MARK}", card.label)
    } else {
        card.label
    };
    let mut body = card_frame(reached, p)
        .label(spoken)
        .gap(S6)
        .child(question(&q.question, p).max_lines(4));
    if let Some(answer) = &q.answer {
        body = body.child(
            row().w_frac(0.85).self_end().justify_end().child(
                row()
                    .px(S10)
                    .py(S6)
                    .radius(10.)
                    .fill(p.sheet_3)
                    .shrink()
                    .child(
                        text(answer)
                            .font(scale::BODY)
                            .color(p.ink)
                            .wrap()
                            .max_lines(3)
                            .shrink(),
                    ),
            ),
        );
    }
    let (glyph, color) = match card.outcome {
        Outcome::Answered => (&icons::CIRCLE_CHECK, tint),
        Outcome::Dismissed => (&icons::CIRCLE_X, p.ink_3),
        Outcome::Expired => (&icons::CLOCK, p.ink_3),
        Outcome::Other => (&icons::CIRCLE_DASHED, p.ink_3),
    };
    let quiet = |words: String| label(words, 11., REGULAR, p.ink_3);
    body.child(
        row()
            .w_full()
            .center_y()
            .gap(5.)
            .child(icon(glyph, 13., color))
            .child(quiet(card.when))
            .children(draft.then(|| el().grow(1.)))
            .children(draft.then(|| quiet(MARK.into()))),
    )
}

/// A key pressed while the pane holds the keyboard. Returns whether the pane took it.
pub fn key(s: &mut App, pane: u64, agent: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != rune::Mods::default() {
        return false;
    }
    let selection = s.windows.get(tx.window_key()).panes.asks.selection(pane);
    let by = match &ev.key {
        Key::Down | Key::Right => 1,
        Key::Up | Key::Left => -1,
        Key::Home => isize::MIN,
        Key::End => isize::MAX,
        Key::Text(letter) => match letter.as_str() {
            rules::CLOSED_KEY => {
                let asks = &mut s.windows.get_mut(tx.window_key()).panes.asks;
                asks.show(pane, !selection.closed);
                return true;
            }
            "j" | "l" => 1,
            "k" | "h" => -1,
            _ => return false,
        },
        // Return opens the ask reached: one waiting in the dialog to read,
        // a closed one read only.
        Key::Enter => {
            let Some(at) = selection.cursor else {
                return true;
            };
            match rules::confirm(&s.model, agent, selection.closed, at) {
                Some(rules::OpenAsk::Open(id)) => {
                    let id = id.to_string();
                    super::ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), &id);
                }
                Some(rules::OpenAsk::Closed(row)) => {
                    let row = row.clone();
                    super::ask_dialog::open_closed(
                        s,
                        crate::dialog::one_holder::By::Press(tx),
                        agent,
                        &row,
                    );
                }
                None => {}
            }
            return true;
        }
        _ => return false,
    };
    let count = rules::count(&s.model, agent, selection.closed);
    if let Some(next) = rules::step(selection.cursor, count, by) {
        if let Some(ask) = rules::confirm(&s.model, agent, selection.closed, next) {
            let row = match ask {
                rules::OpenAsk::Open(id) => format!("ask-{id}"),
                rules::OpenAsk::Closed(row) => format!("closed-{}", row.id),
            };
            tx.scroll_into_view_in(viewport_key(pane), row);
        }
        let asks = &mut s.windows.get_mut(tx.window_key()).panes.asks;
        asks.0.entry(pane).or_default().cursor = Some(next);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Mods, Runtime};

    use crate::screen_tests::{click, labelled, rect_of, settle, top_of, window_of};
    use crate::views::Component;

    fn agent(rt: &Runtime<App>) -> String {
        crate::rail::order(&rt.state.model, None)[0].id.clone()
    }

    fn press(rt: &mut Runtime<App>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.);
    }

    #[test]
    fn kept_rows_closed_asks() {
        use crate::screen_tests::kept_rows::List;

        let mut rt = window_of((520., 900.));
        let agent = agent(&rt);
        rt.update(|s, _| {
            let now = s.fleet_model().now;
            let rows = (0..100)
                .map(|i| ClosedAsk {
                    id: format!("recorded-ask-{i}"),
                    question: format!("Recorded question {i}"),
                    outcome: "answered".into(),
                    answer: None,
                    closed_at: now - i,
                    ..ClosedAsk::default()
                })
                .collect();
            s.model.closed_asks.insert(agent.clone(), rows);
            s.show_pane_alone(agent.clone(), Component::Asks);
            s.windows.first_mut().panes.asks.show(2, true);
        });
        settle(&mut rt, 8);
        assert!(rect_of(&rt, "closed-recorded-ask-0").is_some());
        assert!(rect_of(&rt, "closed-recorded-ask-99").is_none());
        let rows = List::Asks.measure(&mut rt, "closed asks", Some(2));
        let before = List::Asks.count();
        let question = "Revised closed question";
        rt.update(|s, _| {
            s.model.closed_asks.get_mut(&agent).unwrap()[0].question = question.into();
        });
        settle(&mut rt, 4);
        assert!(List::Asks.count() > before);
        assert!(top_of(&rt, question).is_some());
        rows.assert_kept();
    }

    #[test]
    fn the_window_switches_between_open_and_closed_by_press_and_key() {
        let mut rt = window_of((520., 900.));
        let agent = agent(&rt);
        let open = format!("ask-{}", rt.state.model.open_asks(Some(&agent))[0].id);
        rt.update(move |s, _| {
            let now = s.fleet_model().now;
            let question = |id: &str, age: i64, outcome: &str, answer: Option<&str>| ClosedAsk {
                id: id.into(),
                question: format!("Which design for {id}?"),
                outcome: outcome.into(),
                answer: answer.map(str::to_string),
                closed_at: now - age,
                ..ClosedAsk::default()
            };
            s.model.closed_asks.insert(
                agent.clone(),
                vec![
                    question(
                        "the list",
                        7_200_000,
                        "answered",
                        Some("Use the smaller design"),
                    ),
                    question("the header", 86_400_000, "expired", None),
                ],
            );
            s.show_pane_alone(agent, Component::Asks);
        });
        settle(&mut rt, 2);
        assert!(rect_of(&rt, &open).is_some());
        assert!(top_of(&rt, "Use the smaller design").is_none());

        let closed = labelled(&rt, "Closed").expect("the closed switch is on screen");
        click(&mut rt, closed);
        assert!(rect_of(&rt, &open).is_none());
        assert!(top_of(&rt, "Use the smaller design").is_some());
        let answered =
            top_of(&rt, "Answered · 2h").expect("the first closed ask shows its outcome");
        let expired = top_of(&rt, "Expired · 1d").expect("the older closed ask shows its outcome");
        assert!(answered < expired);
        let [_, top, _, height] = rect_of(&rt, "closed-the list").unwrap();
        let [_, next_top, _, _] = rect_of(&rt, "closed-the header").unwrap();
        assert_eq!(next_top - (top + height), CARD_GAP);

        press(&mut rt, Key::End);
        assert_eq!(
            rt.state.windows.first().panes.asks.selection(2).cursor,
            Some(1)
        );
        press(&mut rt, Key::Text("c".into()));
        assert!(rect_of(&rt, &open).is_some());
        assert!(top_of(&rt, "Use the smaller design").is_none());
        assert_eq!(
            rt.state.windows.first().panes.asks.selection(2).cursor,
            None
        );
        press(&mut rt, Key::Text("j".into()));
        assert_eq!(
            rt.state.windows.first().panes.asks.selection(2).cursor,
            Some(0)
        );
    }

    #[test]
    fn open_and_closed_choice_picks_by_pointer_and_arrow_and_speaks_the_pick() {
        fn radio<'a>(node: &'a serde_json::Value, name: &str) -> Option<&'a serde_json::Value> {
            if node["role"] == "radio-button" && node["name"] == name {
                return Some(node);
            }
            node["children"]
                .as_array()?
                .iter()
                .find_map(|child| radio(child, name))
        }
        let mut rt = window_of((520., 900.));
        let agent = agent(&rt);
        rt.update(move |s, _| s.show_pane_alone(agent, Component::Asks));
        rt.frame(0.);
        let picked = |rt: &Runtime<App>, name| {
            let tree = rt.accessibility_json();
            let radio = radio(&tree, name).expect("the choice is a named radio button");
            radio["states"]
                .as_array()
                .is_some_and(|states| states.iter().any(|state| state == "checked"))
        };
        assert!(picked(&rt, "Open"));
        assert!(!picked(&rt, "Closed"));
        let closed = labelled(&rt, "Closed").unwrap();
        click(&mut rt, closed);
        assert!(rt.state.windows.first().panes.asks.selection(2).closed);
        assert!(picked(&rt, "Closed"));
        assert!(!picked(&rt, "Open"));

        let has_focus = |rt: &Runtime<App>, label| {
            rt.elements()
                .iter()
                .any(|e| e.focused && e.label.as_deref() == Some(label))
        };
        // Tab in the window changes panes, so put focus on the radio as an
        // assistive client can, without changing the window's Tab binding.
        let closed = rt
            .elements()
            .into_iter()
            .find(|e| e.role == "radio" && e.label.as_deref() == Some("Closed"))
            .unwrap()
            .key
            .unwrap();
        rt.update(|_, tx| tx.focus(closed, true));
        rt.frame(0.);
        assert!(has_focus(&rt, "Closed"));
        press(&mut rt, Key::Left);
        assert!(!rt.state.windows.first().panes.asks.selection(2).closed);
        assert!(picked(&rt, "Open"));
        assert!(has_focus(&rt, "Open"));
    }

    #[test]
    fn the_window_draws_a_bare_strip_when_short_and_the_full_pane_when_tall() {
        for (size, strip) in [((760., 170.), true), ((520., 900.), false)] {
            let mut rt = window_of(size);
            let agent = agent(&rt);
            let ask = format!("ask-{}", rt.state.model.open_asks(Some(&agent))[0].id);
            rt.update(move |s, _| s.show_pane_alone(agent, Component::Asks));
            settle(&mut rt, 2);
            assert_eq!(rect_of(&rt, "asks-strip").is_some(), strip);
            assert_eq!(top_of(&rt, "oldest 5d").is_some(), strip);
            assert_eq!(rect_of(&rt, &ask).is_none(), strip);
            assert_eq!(labelled(&rt, "Open").is_none(), strip);
        }
    }
}
