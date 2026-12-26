//! Going back through a chat's requests in an Alfonso's Cache pane. Every
//! reply here is made up: none was recorded from a Spending Tracker that can
//! be asked for the steps before a given one.

use rune::{Runtime, WheelEvent};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

use alfonso_core::wire::steps::history::{Read, Session};

use super::scenes::{drawn_from, long_chat, made_up_reply};
use super::*;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};

const PLOT: &str = "cache-2-plot";
const TURNS: &str = "cache-2-turns";
const NEWEST: &str = "cache-newest-2";
const READING: &str = "Reading earlier requests…";
const FAILED: &str = "Earlier requests can’t be read right now.";
const FIRST: &str = "This chat’s first recorded request";

/// A window with the chat of `total` made-up requests alone on its page, the
/// keyboard in it, and every request it makes.
struct Page {
    rt: Runtime<App>,
    session: Session,
    total: i64,
    calls: UnboundedReceiver<(Read, Vec<u8>)>,
}

impl Page {
    fn open(total: i64) -> Self {
        let mut rt = window_of((1100., 900.));
        let (send, calls) = tokio::sync::mpsc::unbounded_channel();
        let mut session = None;
        rt.update(|s, tx| {
            session = Some(long_chat(s, "pi", total).1);
            s.data.cache_history_calls = Some(send);
            tx.focus(pane_key(2), false);
        });
        settle(&mut rt, 5);
        Self {
            rt,
            session: session.unwrap(),
            total,
            calls,
        }
    }

    /// The one page of older requests asked for since last looked.
    fn asked(&mut self) -> Option<(Read, i64)> {
        let (read, body) = self.calls.try_recv().ok()?;
        assert!(self.calls.try_recv().is_err(), "one read at a time");
        let body: Value = serde_json::from_slice(&body).unwrap();
        let before = body["params"]["before_cursor"].as_i64().unwrap();
        assert_eq!(body["params"]["limit"], 200);
        Some((read, before))
    }

    fn answer(&mut self, read: Read, body: &[u8]) {
        self.rt.update(|s, _| {
            s.data.replay_cache_history(read, body);
        });
        // The app's own update takes the answer in and builds the model anew.
        self.rt.update(|s, _| {
            crate::source::cache_history::poll(s);
            drawn_from(s);
        });
        settle(&mut self.rt, 4);
    }

    /// Answers the read out with the page it asks for.
    fn serve(&mut self) -> bool {
        let Some((read, before)) = self.asked() else {
            return false;
        };
        let now = self.rt.state.model.now;
        let from = (before - 200).max(0);
        let body = made_up_reply(&self.session, from..before, self.total, now, from > 0);
        self.answer(read, &body);
        true
    }

    fn wheel(&mut self, over: &str, dx: f32, dy: f32) {
        let [x, y, w, h] = rect_of(&self.rt, over).unwrap();
        let event = WheelEvent::new(dx, dy).at(x + w / 2., y + h / 2.);
        self.rt.wheel_event(event);
        settle(&mut self.rt, 3);
    }

    fn press(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(&mut self.rt, 4);
    }

    /// What is drawn under keys starting with `prefix`, with its place.
    fn drawn(&self, prefix: &str) -> Vec<(String, [f32; 4])> {
        let mut drawn: Vec<_> = self
            .rt
            .elements()
            .into_iter()
            .filter(|el| !el.exiting)
            .filter_map(|el| Some((el.key.filter(|key| key.starts_with(prefix))?, el.rect)))
            .collect();
        drawn.sort_by(|a, b| a.0.cmp(&b.0));
        drawn
    }

    fn range(&self) -> String {
        self.rt
            .elements()
            .into_iter()
            .filter_map(|el| el.text)
            .find(|words| words.contains(" steps") && !words.contains(['›', '⌄']))
            .expect("the figures say what they are about")
            .to_string()
    }

    fn picked(&self) -> Option<u64> {
        let picked = &self.rt.state.windows.first().panes.cache.picked;
        picked.values().next().copied()
    }

    fn number(&self, place: usize) -> u64 {
        number_at(&self.rt.state, 2, place)
    }

    fn held(&self) -> usize {
        let panes = self.rt.state.windows.first().panes.cache.panes.borrow();
        panes[&2].ledger.as_ref().unwrap().len()
    }

    /// The newest step the chart shows, by its place from 1.
    fn chart_end(&self) -> usize {
        let panes = self.rt.state.windows.first().panes.cache.panes.borrow();
        panes[&2].sight.chart.end
    }
}

/// The page opens at the newest requests and reads no others. Scrolling the
/// table takes the chart back with it, and a little before the oldest ones
/// held a page of older ones is read, which moves nothing in sight.
#[test]
fn scrolling_back_reads_older_requests_without_moving_what_is_in_sight() {
    let mut page = Page::open(1_450);
    assert!(page.asked().is_none(), "opening the page read older ones");
    assert!(rect_of(&page.rt, NEWEST).is_none());
    let opened = page.range();
    assert!(opened.starts_with("Last "), "{opened}");

    page.wheel(TURNS, 0., -300.);
    assert!(page.asked().is_none(), "far from the oldest");
    assert!(page.chart_end() < 1_000, "the chart stayed behind");
    assert!(rect_of(&page.rt, NEWEST).is_some());
    let back = page.range();
    assert!(back.contains(" to ") && !back.contains("Last"), "{back}");
    // A click on a bar picks it, and it stays picked out of sight.
    let bar = page.drawn("cache-2-plot-step-").swap_remove(0);
    let end = page.chart_end();
    click(&mut page.rt, bar.1);
    settle(&mut page.rt, 3);
    let picked = page.picked().unwrap();
    assert_eq!(bar.0, format!("cache-2-plot-step-{picked}"));
    assert_eq!(page.chart_end(), end, "the bar left the pointer");

    let mut pages = 0;
    for _ in 0..60 {
        page.wheel(TURNS, 0., -400.);
        if let Some((read, before)) = page.asked() {
            let (rows, bars, range) = (
                page.drawn("cache-2-turn-"),
                page.drawn("cache-2-bar-"),
                page.range(),
            );
            let now = page.rt.state.model.now;
            let from = (before - 200).max(0);
            let body = made_up_reply(&page.session, from..before, 1_450, now, from > 0);
            page.answer(read, &body);
            pages += 1;
            assert_eq!(page.range(), range);
            assert_eq!(page.drawn("cache-2-bar-"), bars, "page {pages}");
            let after = page.drawn("cache-2-turn-");
            let moved = rows
                .iter()
                .filter(|(key, at)| after.iter().any(|(k, now)| k == key && now[1] != at[1]))
                .count();
            assert_eq!(moved, 0, "page {pages} moved rows");
        }
    }
    assert_eq!((pages, page.held()), (3, 1_450));
    assert!(top_of(&page.rt, FIRST).is_some());
    assert_eq!(page.picked(), Some(picked));

    // The button takes both back to the newest at once.
    let button = rect_of(&page.rt, NEWEST).unwrap();
    click(&mut page.rt, button);
    settle(&mut page.rt, 60);
    assert_eq!(page.chart_end(), 1_450);
    assert_eq!(page.range(), opened);
    assert!(rect_of(&page.rt, NEWEST).is_none());
}

#[test]
fn the_chart_moves_back_sideways_and_takes_the_table_along() {
    let mut page = Page::open(1_450);
    let top = |page: &Page| {
        let turns = rect_of(&page.rt, TURNS).unwrap()[1];
        let rows = page.drawn("cache-2-turn-").into_iter();
        rows.filter(|(key, at)| !key.contains("rows") && at[1] + at[3] > turns + 32.)
            .min_by(|a, b| a.1[1].total_cmp(&b.1[1]))
            .unwrap()
            .0
    };
    let newest = top(&page);
    page.wheel(PLOT, 400., 0.);
    let end = page.chart_end();
    assert!(end < 1_000, "{end}");
    let row = top(&page);
    assert_ne!(row, newest);
    // The row at the top is the turn of the chart's newest bar.
    let panes = page.rt.state.windows.first().panes.cache.panes.borrow();
    let ledger = panes[&2].ledger.clone().unwrap();
    drop(panes);
    let turn = ledger.turn_number(ledger.turn_of(end - 1));
    assert_eq!(row, format!("cache-2-turn-{turn}"));
    page.wheel(PLOT, -9_000., 0.);
    assert_eq!((page.chart_end(), top(&page)), (1_000, newest));
    // Up and down it still zooms.
    let bars = page.drawn("cache-2-bar-").len();
    page.wheel(PLOT, 0., 20.);
    assert!(page.drawn("cache-2-bar-").len() < bars);
}

/// Home goes to the first request held, Left goes on into the older ones as
/// they come, and End is at the newest again.
#[test]
fn the_keys_go_on_into_the_older_requests() {
    let mut page = Page::open(1_250);
    page.press(Key::Home);
    assert_eq!(page.picked(), Some(page.number(1)));
    let first = page.number(1);
    assert!(page.serve(), "Home asked for no older ones");
    assert_eq!(page.picked(), Some(first), "the pick moved");
    assert_eq!(page.number(201), first);
    page.press(Key::Left);
    assert_eq!(page.picked(), Some(page.number(200)));
    assert!(
        rect_of(&page.rt, &format!("cache-2-step-{}", page.number(200))).is_some(),
        "its row isn't in sight"
    );
    page.press(Key::Home);
    assert!(page.serve());
    page.press(Key::Home);
    assert!(page.asked().is_none(), "the first was reached");
    assert_eq!(page.held(), 1_250);
    assert!(top_of(&page.rt, FIRST).is_some());
    let label = page
        .rt
        .elements()
        .into_iter()
        .find(|el| el.key == Some(format!("cache-2-plot-step-{}", page.number(1))))
        .and_then(|el| el.label);
    assert_eq!(label.as_deref(), Some("Step 1"));
    page.press(Key::End);
    settle(&mut page.rt, 60);
    assert_eq!(page.picked(), Some(page.number(1_250)));
    assert_eq!(page.chart_end(), 1_250);
    assert!(rect_of(&page.rt, NEWEST).is_none());
}

/// A page that can't be read says so and is asked for again on a press.
/// Refused as unknown, it isn't asked for again, and nothing says so.
#[test]
fn older_requests_that_cannot_be_read_say_so_and_unknown_ones_say_nothing() {
    let mut page = Page::open(1_450);
    page.press(Key::Home);
    let (read, _) = page.asked().unwrap();
    assert!(top_of(&page.rt, READING).is_some());
    let refusal = |code| {
        let refusal = json!({"error": {"code": code, "message": "made up"}});
        serde_json::to_vec(&refusal).unwrap()
    };
    page.answer(read, &refusal("unavailable"));
    assert!(top_of(&page.rt, FAILED).is_some());
    page.wheel(TURNS, 0., -300.);
    assert!(page.asked().is_none(), "a failed read repeats by itself");
    let again = rect_of(&page.rt, "cache-2-earlier-again").unwrap();
    click(&mut page.rt, again);
    settle(&mut page.rt, 3);
    let (read, before) = page.asked().expect("Try again reads");
    assert_eq!(before, 450);
    page.answer(read, &refusal("malformed"));
    for words in [READING, FAILED, FIRST, "Try again"] {
        assert!(top_of(&page.rt, words).is_none(), "{words}");
    }
    page.wheel(TURNS, 0., -300.);
    page.press(Key::Home);
    assert!(page.asked().is_none());
}

/// Spending Tracker was away for the first read. The pane asks again by
/// itself, after a pause, and not only over a new connection.
#[test]
fn a_first_read_that_failed_is_asked_again_by_itself() {
    let mut page = Page::open(50);
    let first = |page: &mut Page| {
        page.rt.update(|s, _| {
            crate::source::cache_history::poll(s);
        });
        page.calls.try_recv().ok().map(|(read, _)| read)
    };
    page.rt
        .update(|s, _| *s.data.stored_steps = Default::default());
    let read = first(&mut page).expect("the first read");
    let refusal = json!({"error": {"code": "unavailable", "message": "made up"}});
    page.answer(read, &serde_json::to_vec(&refusal).unwrap());
    assert!(first(&mut page).is_none(), "not at once");
    page.rt.update(|s, _| s.gate_clock += 60.);
    let read = first(&mut page).expect("asked again after the pause");
    let now = page.rt.state.model.now;
    let body = made_up_reply(&page.session, 0..50, 50, now, false);
    page.answer(read, &body);
    assert_eq!(page.held(), 50);
    assert!(first(&mut page).is_none());
}

/// Requests that come while the page is moved back change nothing in sight.
/// At the newest end the page goes on with them.
#[test]
fn a_new_request_moves_only_a_page_at_the_newest() {
    let mut page = Page::open(1_450);
    let come = |page: &mut Page, n: u64| {
        page.rt.update(|s, _| {
            let agent = s.windows.first().focus.clone();
            let turns = s.model.cache.get_mut(&agent).unwrap();
            let mut turn = turns.last().unwrap().clone();
            turn.turn = n;
            turn.run_id = Some(format!("a-new-run-{n}"));
            turn.t += 1_000;
            turns.push(turn);
        });
        settle(&mut page.rt, 4);
    };
    come(&mut page, 1);
    assert_eq!(page.chart_end(), 1_001);
    assert!(rect_of(&page.rt, "cache-2-turn-1").is_some());
    assert!(rect_of(&page.rt, NEWEST).is_none(), "the page fell behind");
    page.wheel(TURNS, 0., -300.);
    let before = (page.drawn("cache-2-turn-"), page.drawn("cache-2-bar-"));
    come(&mut page, 2);
    let after = (page.drawn("cache-2-turn-"), page.drawn("cache-2-bar-"));
    assert_eq!(after.1, before.1);
    for (key, at) in &before.0 {
        let now = after.0.iter().find(|(k, _)| k == key);
        assert!(now.is_none_or(|(_, now)| now == at), "{key} moved");
    }
}

/// A chat of fifty thousand requests builds no more elements than one of a
/// thousand, at its newest end and far back.
#[test]
fn a_chat_of_fifty_thousand_requests_builds_only_those_near_sight() {
    let short = Page::open(1_000);
    let least = short.rt.elements().len();
    let mut page = Page::open(50_000);
    let (total, session) = (page.total, page.session.clone());
    page.rt.update(|s, _| {
        let agent = s.windows.first().focus.clone();
        let read = s.data.stored_steps.begin_older(&agent).unwrap();
        let body = made_up_reply(&session, 0..total - 1_000, total, s.model.now, false);
        let answer = alfonso_core::wire::steps::history::decode(&body);
        s.data.stored_steps.finish(read, answer);
        drawn_from(s);
    });
    settle(&mut page.rt, 4);
    assert_eq!(page.held(), 50_000);
    for _ in 0..20 {
        page.wheel(TURNS, 0., -4_000.);
        let built = page.rt.elements().len();
        assert!(
            built < least * 5 / 4 + 200,
            "{built} built, {least} at 1,000"
        );
    }
    page.press(Key::Home);
    assert_eq!(page.picked(), Some(page.number(1)));
    assert!(page.rt.elements().len() < least * 5 / 4 + 200);
}

/// The older requests are held while the Alfonso is on some page, behind
/// another tab too, and let go once it is on none.
#[test]
fn older_requests_are_let_go_with_the_last_page_of_the_alfonso() {
    let mut page = Page::open(1_450);
    page.press(Key::Home);
    assert!(page.serve());
    let agent = page.rt.state.windows.first().focus.clone();
    let older = |page: &Page| {
        let loaded = page.rt.state.data.loaded_steps(&agent);
        loaded.map(|loaded| loaded.older().len())
    };
    assert_eq!(older(&page), Some(200));
    let shown = agent.clone();
    page.rt
        .update(move |s, _| s.show_pane_alone(shown, Component::Board));
    settle(&mut page.rt, 3);
    assert_eq!(older(&page), Some(200), "the Alfonso is still shown");
    page.rt.update(|s, _| {
        let shown = s.windows.first().focus.clone();
        let agents: Vec<_> = s
            .model
            .agents
            .iter()
            .map(|agent| agent.id.clone())
            .collect();
        let other = agents.into_iter().find(|agent| *agent != shown);
        s.show_pane_alone(other.unwrap(), Component::Board);
    });
    settle(&mut page.rt, 3);
    assert_eq!(older(&page), Some(0), "the Alfonso is on no page");
    let panes = page.rt.state.windows.first().panes.cache.panes.borrow();
    assert!(
        panes.values().all(|cache| cache.ledger.is_none()),
        "a pane keeps what it drew"
    );
}
