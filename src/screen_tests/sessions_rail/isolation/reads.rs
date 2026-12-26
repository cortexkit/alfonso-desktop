//! What a covered page asks its computers for: nothing. Each test first
//! covers the page and then shows, on Back, that the same panes do ask, so
//! that the silence is the session's doing.

use std::rc::Rc;
use std::time::Instant;

use alfonso_core::model::{Bust, Turn, ViewRef};
use alfonso_core::views::{Extent::Fr, row};
use alfonso_core::wire::steps::FeedState;
use alfonso_core::wire::transcript::Key as ChatKey;
use serde_json::{Value, json};

use super::{App, Area, FIRST, Runtime, cover, settle, uncover};
use crate::chat::subject::Subject;
use crate::screen_tests::paired_reads::{
    Paired, WORKSHOP, WORKSHOP_BOX, computer, live_sample_fleet, place_elsewhere, window_with,
};
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::window_of;
use crate::source::reach::fake::Asked;
use crate::views::{Component, Node};

/// The reads of an Alfonso's panes, by the methods they are asked with.
const PANE_READS: [&str; 6] = [
    "usage.cache.steps",
    "usage.steps.read",
    "usage.steps.subscribe",
    "session_data.read",
    "context.states",
    "session.transcript_page",
];

/// The Focus page's panes that read an Alfonso's chat, steps and context.
fn readers(agent: &str) -> Node {
    Node::Group {
        id: 1,
        agent: agent.into(),
        root: Box::new(row([
            Component::Cache,
            Component::Context,
            Component::Breakdown,
            Component::ContextMap,
            Component::StepLog,
        ]
        .into_iter()
        .zip(2..)
        .map(|(component, id)| (Node::pane(id, component), Fr(1.)))
        .collect())),
    }
}

/// Which of [`PANE_READS`] are among `asked`.
fn pane_reads(asked: Vec<String>) -> Vec<String> {
    asked
        .into_iter()
        .filter(|method| PANE_READS.contains(&method.as_str()))
        .collect()
}

/// Shows the panes of [`readers`] on `agent` alone on the Focus page, covered
/// from the start, as a page another window changes under a session is.
fn covered_readers(s: &mut App, agent: &str) {
    s.show_page("Focus");
    s.show_alone(agent.to_owned());
    s.set_shown_root(readers(agent));
    let page = s.view_of(FIRST).id.clone();
    s.windows.first_mut().quick_sessions.area = Some(Area::over(&page));
}

/// Frames until `found`, for up to ten seconds; else fails, naming what
/// `seen` gives.
#[track_caller]
fn until(w: &mut Paired, found: impl Fn(&Paired) -> bool, seen: impl Fn(&Paired) -> Vec<String>) {
    for _ in 0..40 {
        if found(w) {
            return;
        }
        w.idle();
    }
    panic!("not seen; asked for {:?}", seen(w));
}

#[test]
fn a_covered_page_reads_no_chat_step_context_or_state_for_its_panes() {
    let mut w: Paired = window_with(|s, agent| {
        // At home in an OpenCode session, whose model steps are stored, with
        // messages Magic Context has states for.
        let rows = &mut s.data.residences.rows;
        let home = rows.get_mut(agent).unwrap().residence.as_mut().unwrap();
        home.harness = "opencode".into();
        let key = s.data.chat_of(agent).expect("a chat to read");
        assert_eq!(key.0, "opencode");
        super::retention::hold(s, &key);
        let runner = Ok(None);
        s.data
            .runners
            .answered(key, runner, None, std::time::Instant::now());
        covered_readers(s, agent);
    });
    let agent = w.agent.clone();
    let asked = |w: &Paired| pane_reads(w.asked_here_about(&agent));
    w.idle();
    w.idle();
    assert_eq!(asked(&w), Vec::<String>::new());
    assert!(w.rt.state.data.chat_of(&agent).is_some());
    assert!(w.rt.state.chats_in_sight().is_empty());

    // Back: the same panes ask at once.
    w.rt.update(uncover);
    let wanted = ["usage.cache.steps", "session_data.read", "context.states"];
    until(
        &mut w,
        |w| {
            let asked = asked(w);
            wanted
                .iter()
                .all(|wanted| asked.iter().any(|one| one == wanted))
        },
        asked,
    );
}

#[test]
fn a_covered_page_opens_no_paired_feed_and_keeps_one_already_followed() {
    let agent = window_of((400., 400.)).state.windows.first().focus.clone();
    let workshop = computer(&[&agent]);
    let mut steps: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/usage-steps-v1/reply-page.json"
    ))
    .unwrap();
    steps["next"] = Value::Null;
    workshop.events("usage.steps.subscribe", Vec::new()).reply(
        "usage.steps.read",
        serde_json::to_vec(&json!({ "result": steps })).unwrap(),
    );
    let mut w: Paired = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))],
            (WORKSHOP_BOX, "Workshop"),
        );
        covered_readers(s, agent);
    });
    // A feed followed reads once more some seconds after it starts, from where
    // it had got to. Only a read from the start means that it started over.
    let goes_on =
        |asked: &Asked| asked.method == "usage.steps.read" && !asked.params["after"].is_null();
    let asked = |_: &Paired| {
        pane_reads(
            workshop
                .asked()
                .into_iter()
                .filter(|asked| !goes_on(asked))
                .map(|asked| asked.method)
                .collect(),
        )
    };
    let feed = |w: &Paired| {
        let steps = w.rt.state.data.remote_feed(&agent);
        steps.map(|steps| steps.state.clone())
    };
    w.idle();
    w.idle();
    assert_eq!(asked(&w), Vec::<String>::new());
    assert_eq!(feed(&w), None);

    // Back: the Cache pane follows its Fonso's computer.
    w.rt.update(uncover);
    until(&mut w, |w| feed(w) == Some(FeedState::Live), asked);
    w.idle();

    // Covered again, the feed followed stays the same one, so Back doesn't
    // start it over from the computer's whole list of steps.
    let before = asked(&w);
    w.rt.update(cover);
    w.idle();
    assert_eq!(asked(&w), before);
    assert_eq!(feed(&w), Some(FeedState::Live));
    w.rt.update(uncover);
    w.idle();
    for method in ["usage.steps.read", "usage.steps.subscribe"] {
        let count = |asked: Vec<String>| asked.iter().filter(|one| *one == method).count();
        assert_eq!(count(asked(&w)), count(before.clone()), "{method} again");
    }
}

#[test]
fn covering_one_window_leaves_the_chats_of_another_window_on_the_same_page() {
    let (mut rt, b) = two_windows();
    rt.update(|s, tx| {
        live_sample_fleet(s);
        s.open_view("Focus", tx);
    });
    in_window(&mut rt, &b, |s, tx| s.open_view("Focus", tx));
    settle(&mut rt, 3);
    let (a, b_id) = {
        let windows = &rt.state.windows;
        (windows.first_id(), windows.id_of(Some(b.as_str())))
    };
    let keys = |chats: Vec<(Subject, ChatKey)>| -> Vec<ChatKey> {
        chats.into_iter().map(|(_, key)| key).collect()
    };
    let sight = |s: &App, which| (keys(s.shown_chats(which)), s.panes_in_sight(which));
    let b_before = sight(&rt.state, b_id);
    let all_before = keys(rt.state.chats_in_sight());
    assert!(!b_before.0.is_empty() && !b_before.1.is_empty());
    rt.update(cover);
    settle(&mut rt, 3);
    assert_eq!(sight(&rt.state, a), (Vec::new(), Vec::new()));
    assert_eq!(sight(&rt.state, b_id), b_before);
    assert_eq!(keys(rt.state.chats_in_sight()), all_before);
    in_window(&mut rt, &b, cover);
    settle(&mut rt, 3);
    assert!(rt.state.chats_in_sight().is_empty(), "both are covered");
}

/// The session whose views the recorded step feed's turns name.
const HARNESS: &str = "example-runner";
const SESSION: &str = "ses_ex_b";

/// Shows a Cache pane alone on the first window's page. Its two turns each
/// lost the cache to a rebuilt view, whose reason the pane has read.
fn measured_cache(rt: &mut Runtime<App>) {
    let agent = rt.state.windows.first().focus.clone();
    rt.update(|s, _| {
        crate::apply_cache_feed(s, crate::cache_feed_page());
        let key = (HARNESS.into(), SESSION.into());
        s.data.runners.answered(key, Ok(None), None, Instant::now());
        let now = s.model.now;
        let turn = |version| Turn {
            turn: version,
            run_id: None,
            t: now - version as i64 * 1000,
            input: 100,
            cached: Some(10),
            bust: Some(Bust {
                cause: "Most of the prefix lost".into(),
                view: Some(ViewRef {
                    harness: HARNESS.into(),
                    session: SESSION.into(),
                    version,
                }),
            }),
            prompt_estimated: false,
            cached_estimated: false,
            service_tiers: Default::default(),
        };
        s.model
            .cache
            .insert(agent.clone(), vec![turn(8), turn(1)].into());
        s.show_pane_alone(agent, Component::Cache);
    });
}

fn reason_reads(rt: &Runtime<App>) -> usize {
    rt.state.data.cache_why_calls.as_ref().map_or(0, Vec::len)
}

/// Keeps each read of a reason from now on. Until then the window has no
/// connection to read one with, so what its panes measured stays due.
fn keep_reason_reads(s: &mut App) {
    s.data.cache_why_calls = Some(Vec::new());
}

#[test]
fn a_covered_cache_pane_asks_for_no_reason_until_back() {
    let mut rt = window_of((1100., 700.));
    measured_cache(&mut rt);
    settle(&mut rt, 5);
    let measured = |rt: &Runtime<App>| -> Vec<Rc<_>> {
        let demands = &rt.state.windows.first().panes.cache.demands;
        let demands = demands.borrow();
        demands.values().map(|held| held.measured.clone()).collect()
    };
    assert_eq!(measured(&rt).len(), 1, "the pane measured its turns");
    rt.update(|s, tx| {
        cover(s, tx);
        keep_reason_reads(s);
    });
    settle(&mut rt, 5);
    assert_eq!(reason_reads(&rt), 0, "a covered pane read a reason");
    assert_eq!(measured(&rt).len(), 1, "what it measured waits for Back");
    rt.update(uncover);
    settle(&mut rt, 5);
    assert_eq!(reason_reads(&rt), 1);
}

#[test]
fn one_cache_pane_in_two_windows_reads_reasons_until_both_are_covered() {
    for both in [false, true] {
        let (mut rt, b) = two_windows();
        rt.update(|s, tx| s.open_view("Focus", tx));
        in_window(&mut rt, &b, |s, tx| s.open_view("Focus", tx));
        measured_cache(&mut rt);
        settle(&mut rt, 5);
        rt.with_window(&b, |window| settle(window, 5)).unwrap();
        let b_id = rt.state.windows.id_of(Some(b.as_str()));
        for window in [rt.state.windows.first_id(), b_id] {
            let cache = &rt.state.windows.get(window).panes.cache;
            assert_eq!(cache.demands.borrow().len(), 1, "both measured");
        }
        in_window(&mut rt, &b, cover);
        if both {
            rt.update(cover);
        }
        rt.update(|s, _| keep_reason_reads(s));
        settle(&mut rt, 5);
        assert_eq!(reason_reads(&rt), usize::from(!both), "both {both}");
        if both {
            in_window(&mut rt, &b, uncover);
            settle(&mut rt, 5);
            assert_eq!(reason_reads(&rt), 1, "B's page shows again");
        }
    }
}
