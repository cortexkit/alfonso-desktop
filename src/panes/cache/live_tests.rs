//! A live Alfonso's Cache pane: what it reads while in sight, what it says
//! before it has steps, and how it draws and takes keys at each size.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use alfonso_core::model::{Bust, Turn};
use alfonso_core::wire::{Link, cache_why, context::SessionRef};
use rune::Runtime;
use serde_json::{Value, json};

use super::*;
use crate::screen_tests::{recessed, rect_of, settle, top_of, window_of};
use crate::views::Node;

/// The runner and session named together in the recorded step feed.
const HARNESS: &str = "example-runner";
const SESSION: &str = "ses_ex_b";

fn press(rt: &mut Runtime<App>, key: Key) {
    let shift = matches!(&key, Key::Text(words) if words == "+");
    rt.key(KeyEvent {
        key,
        mods: Mods {
            shift,
            ..Mods::default()
        },
    });
    settle(rt, 3);
}

/// Where the bar of the step at `place`, from 1, stands.
fn bar(rt: &Runtime<App>, place: usize) -> Option<[f32; 4]> {
    rect_of(
        rt,
        &format!("cache-2-bar-{}", number_at(&rt.state, 2, place)),
    )
}

fn text_count(rt: &Runtime<App>, text: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|el| !el.exiting && el.text.as_deref() == Some(text))
        .count()
}

/// Magic Context's pinned answer to why it rebuilt the views.
fn reason_reply() -> Value {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../fixtures/mc-app-read-samples-v18/cache-why-views.json"
    ))
    .expect("pinned cache reason reply");
    fixture["response"].clone()
}

/// The design sample's first Alfonso's Cache pane alone in a window of
/// `size`, holding the keyboard.
fn sample_window(size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(move |s, tx| {
        s.show_pane_alone(agent, Component::Cache);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 5);
    rt
}

/// The focused Alfonso's Cache pane alone in a live window, its turns two
/// busts whose views Magic Context rebuilt, the eighth and the first.
/// Returns the session those views belong to.
fn rebuilt_views(rt: &mut Runtime<App>) -> SessionRef {
    let agent = rt.state.windows.first().focus.clone();
    rt.update(|s, _| {
        crate::apply_cache_feed(s, crate::cache_feed_page());
        s.data.runners.answered(
            (HARNESS.into(), SESSION.into()),
            Ok(None),
            None,
            Instant::now(),
        );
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
    settle(rt, 5);
    SessionRef {
        runner: HARNESS.into(),
        harness: HARNESS.into(),
        session: SESSION.into(),
    }
}

#[test]
fn alfonso_cache_reads_reasons_only_in_sight_and_keeps_final_missing_answers() {
    let mut rt = window_of((1100., 700.));
    let subject = rebuilt_views(&mut rt);
    let agent = rt.state.windows.first().focus.clone();
    assert!(!rt.elements().iter().any(|el| {
        el.text
            .as_deref()
            .is_some_and(|words| words.contains("Magic Context rebuilt the view because"))
    }));

    rt.update(|s, _| {
        // The old drawing recorded demand, but the poll sees a different pane.
        s.data.cache_why_calls = Some(Vec::new());
        crate::pages::scene_add(s, "Blank");
    });
    settle(&mut rt, 5);
    assert!(
        rt.state.data.cache_why_calls.as_ref().unwrap().is_empty(),
        "a hidden pane must not ask for reasons"
    );

    rt.update(|s, _| s.show_pane_alone(agent, Component::Cache));
    settle(&mut rt, 5);
    let calls = rt.state.data.cache_why_calls.as_ref().unwrap();
    assert_eq!(calls.len(), 1);
    let (target, versions) = &calls[0];
    assert_eq!(target, &subject);
    let mut versions = versions.clone();
    versions.sort_unstable();
    assert_eq!(versions, [1, 8]);

    rt.update(|s, _| {
        let read = cache_why::read(&subject, &versions);
        let answer = read.decode(reason_reply().to_string().as_bytes());
        s.data.cache_why.landed(&subject, &versions, answer);
    });
    settle(&mut rt, 5);
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.text.as_deref().is_some_and(|words| words.contains(
                "Magic Context rebuilt the view because the context was over its limit"
            )))
    );
    assert_eq!(
        rt.state.data.cache_why.of(&subject, 8),
        Some(&cache_why::Version::Missing)
    );
    assert_eq!(
        rt.state.data.cache_why_calls.as_ref().unwrap().len(),
        1,
        "a final missing reason must not be asked for again"
    );
}

/// A Cache pane that measured views to read reasons for asks for no frame
/// once it is drawn, while those reasons stay unread.
#[test]
fn alfonso_cache_at_rest_asks_for_no_frame() {
    let mut rt = window_of((1100., 700.));
    rebuilt_views(&mut rt);
    assert!(rect_of(&rt, "cache-2-plot").is_some(), "the chart is drawn");
    let wakes = Arc::new(AtomicUsize::new(0));
    let count = wakes.clone();
    rt.update(|s, _| {
        s.test_poll_waker = Some(Arc::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
        }))
    });
    settle(&mut rt, 5);
    let before = wakes.load(Ordering::Relaxed);
    assert_eq!(rt.wake_deadline(), None);
    settle(&mut rt, 12);
    assert_eq!(wakes.load(Ordering::Relaxed), before);
    assert_eq!(rt.wake_deadline(), None);
}

/// The poll reads reasons for what a Cache pane measured only while that
/// pane still shows the Alfonso it measured: a tab or the group's Alfonso
/// can change before the pane draws again.
#[test]
fn alfonso_cache_polls_follow_the_measured_views_tab_and_alfonso() {
    use crate::{source::cache_reads::poll, state::FIRST};

    let subject = |harness: &str, session: &str| SessionRef {
        runner: harness.into(),
        harness: harness.into(),
        session: session.into(),
    };
    let first = subject(HARNESS, SESSION);
    let second = subject("opencode", "ses_ex_a");
    let key = |subject: &SessionRef| (subject.harness.clone(), subject.session.clone());
    let measure = |s: &App, agent: &str, subject: &SessionRef, versions: &[u64]| {
        let views = versions
            .iter()
            .map(|&version| ViewRef {
                harness: subject.harness.clone(),
                session: subject.session.clone(),
                version,
            })
            .collect();
        drew(&InWindow::new(s, FIRST), 2, agent, views, true, true);
    };
    let expect = |s: &mut App, reads: &[(SessionRef, Vec<u64>)]| {
        poll(s);
        assert_eq!(s.data.cache_why_calls.as_deref().unwrap(), reads);
        s.data.cache_why_calls.as_mut().unwrap().clear();
    };
    let shown_on = |agent: &str| Node::Group {
        id: 1,
        agent: agent.into(),
        root: Box::new(Node::Pane {
            id: 2,
            component: Component::Cache,
            tabs: vec![Component::Cache, Component::Board],
            chat_detail: None,
        }),
    };

    let mut rt = window_of((1100., 700.));
    rt.update(|s, _| {
        let order = crate::rail::order(&s.model, None);
        let (ada, sam) = (order[0].id.clone(), order[1].id.clone());
        crate::apply_cache_feed(s, crate::cache_feed_page());
        s.set_shown_root(shown_on(&ada));
        for target in [&first, &second] {
            s.data
                .runners
                .answered(key(target), Ok(None), None, Instant::now());
        }
        s.data.cache_why_calls = Some(Vec::new());

        measure(s, &ada, &first, &[1]);
        expect(s, &[(first.clone(), vec![1])]);
        expect(s, &[]);
        measure(s, &ada, &first, &[1, 8]);
        expect(s, &[(first.clone(), vec![8])]);

        // The poll can run after the group's Alfonso or the tab changed but
        // before the pane draws.
        measure(s, &ada, &first, &[1, 8, 47]);
        s.set_shown_root(shown_on(&sam));
        expect(s, &[]);
        measure(s, &sam, &second, &[1]);
        assert!(s.show_tab(FIRST, 2, Component::Board));
        expect(s, &[]);
        assert!(s.show_tab(FIRST, 2, Component::Cache));
        expect(s, &[(second.clone(), vec![1])]);

        let answer = cache_why::read(&second, &[1]).decode(reason_reply().to_string().as_bytes());
        s.data.cache_why.landed(&second, &[1], answer);
        assert!(matches!(
            s.data.cache_why.of(&second, 1),
            Some(cache_why::Version::Known(_))
        ));
        expect(s, &[]);
        s.set_shown_root(shown_on(&ada));
        expect(s, &[]);
        measure(s, &ada, &first, &[1, 8, 47]);
        expect(s, &[(first, vec![47])]);
    });
}

#[test]
fn alfonso_cache_keys_go_to_either_end_zoom_out_and_name_the_keys() {
    let mut rt = sample_window((1500., 760.));
    for words in ["←→", "↑↓", alfonso_core::input::RETURN, "+ −", "Home End"] {
        assert!(top_of(&rt, words).is_some(), "missing key hint {words}");
    }
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let turns = rt.state.model.turns(&agent);
    let turns = turns.to_vec();
    let (previous, last) = (turns[turns.len() - 2].turn, turns[turns.len() - 1].turn);
    // The left edge of each step drawn in the plot, and the step picked.
    let plotted = |rt: &Runtime<App>| {
        let steps: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|el| {
                !el.exiting
                    && el
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("cache-2-plot-step-"))
            })
            .collect();
        let picked = steps
            .iter()
            .find(|el| el.item_selected)
            .and_then(|el| el.key.clone());
        let leftmost = steps
            .iter()
            .min_by(|a, b| a.rect[0].total_cmp(&b.rect[0]))
            .and_then(|el| el.key.clone());
        (picked, leftmost)
    };
    press(&mut rt, Key::Home);
    let (picked, leftmost) = plotted(&rt);
    assert_eq!(
        picked.as_deref(),
        Some(format!("cache-2-plot-step-{}", turns[0].turn).as_str()),
        "Home picks the first step held"
    );
    assert_eq!(picked, leftmost, "and brings it into the chart");
    press(&mut rt, Key::End);
    assert_eq!(
        plotted(&rt).0.as_deref(),
        Some(format!("cache-2-plot-step-{last}").as_str()),
        "End picks the newest step"
    );

    let zoom = |rt: &Runtime<App>| {
        rt.state.windows.first().panes.cache.panes.borrow()[&2]
            .zoom
            .0
    };
    let gap = |rt: &Runtime<App>| {
        let before = rect_of(rt, &format!("cache-2-plot-step-{previous}")).unwrap();
        let newest = rect_of(rt, &format!("cache-2-plot-step-{last}")).unwrap();
        newest[0] - (before[0] + before[2])
    };
    let before = zoom(&rt);
    let initial_gap = gap(&rt);
    press(&mut rt, Key::Text("+".into()));
    assert_eq!(zoom(&rt), before + 1);
    press(&mut rt, Key::Text("-".into()));
    assert_eq!(zoom(&rt), before);
    press(&mut rt, Key::Text("-".into()));
    assert!(gap(&rt) < initial_gap, "zooming out brings the bars closer");
}

#[test]
fn the_focus_strip_never_builds_a_table_while_waiting_for_its_size() {
    // The final element tree can't tell us about work Rune discarded
    // while measuring the pane before the first frame reached the screen.
    let builds = |rt: &Runtime<App>, pane| {
        rt.state.windows.first().panes.cache.panes.borrow()[&pane]
            .table_builds
            .get()
    };
    let mut rt = window_of((1280., 800.));
    assert!(rect_of(&rt, "cache-3-strip").is_some());
    assert_eq!(builds(&rt, 3), 0);
    for size in [(980., 640.), (1728., 1080.)] {
        rt.set_viewport(size, 1.);
        rt.frame(0.);
        assert!(rect_of(&rt, "cache-3-strip").is_some());
        assert_eq!(builds(&rt, 3), 0);
    }
    let mut full = sample_window((760., 520.));
    assert!(rect_of(&full, "cache-2-turns").is_some());
    assert!(builds(&full, 2) > 0);
    full.set_viewport((340., 250.), 1.);
    full.frame(0.);
    assert!(rect_of(&full, "cache-2-plot").is_some());
    assert!(rect_of(&full, "cache-2-turns").is_none());
    full.set_viewport((1100., 700.), 1.);
    full.frame(0.);
    assert!(rect_of(&full, "cache-2-turns").is_some());
}

#[test]
fn alfonso_cache_draws_a_small_chart_and_the_full_table_by_size() {
    let short = sample_window((340., 250.));
    assert!(rect_of(&short, "cache-2-plot").is_some());
    assert!(top_of(&short, "from cache").is_some());
    assert!(rect_of(&short, "cache-2-turns").is_none());
    assert!(!recessed(&short, 2));

    for size in [(520., 380.), (760., 520.), (1100., 700.)] {
        let full = sample_window(size);
        assert!(rect_of(&full, "cache-2-plot").is_some());
        assert!(rect_of(&full, "cache-2-legend").is_some());
        assert!(rect_of(&full, "cache-2-turns").is_some());
        assert!(top_of(&full, "Cache hit").is_some());
        assert!(!recessed(&full, 2));
    }
}

fn wait_for_cache(rt: &mut Runtime<App>, what: &str, visible: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..10 {
        if visible(rt) {
            return;
        }
        rt.frame(0.);
    }
    panic!("the Cache pane did not show {what} after ten frames");
}

/// The first pinned Alfonso alone in the fleet, at home in a session the
/// step feed has not named, over a link that has answered. Returns its id.
fn alfonso_at_home(s: &mut App) -> String {
    use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};

    let fixture: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/agent-identity-reads-v1/fleet-identity.json"
    ))
    .unwrap();
    let reply: AgentFleetIdentityReply =
        alfonso_core::wire::decode(&serde_json::to_vec(&fixture[0]["reply"]).unwrap()).unwrap();
    let Presence::Present(mut agents) = reply.agents else {
        panic!("the pinned fleet lists agents");
    };
    let agent = agents.remove(0);
    let id = agent.agent_id.clone();
    let home = serde_json::from_value(json!({
        "agentId": id, "activity": "idle",
        "residence": {"harness": "omp", "session": "ses_ck_phone_stream", "state": "active"}
    }))
    .unwrap();
    *s.data.link = Link::Connected {
        modules: 1,
        ready: 1,
    };
    s.data.fleet.replace(vec![agent]);
    s.data.residences.rows.insert(id.clone(), home);
    *s.model = crate::source::model(&s.data, s.model.now);
    id
}

/// Before the feed answers, the pane says it is reading; with no link, it
/// says why there is none instead.
#[test]
fn alfonso_cache_says_why_it_has_no_steps_before_an_answer_and_without_a_link() {
    let mut rt = window_of((760., 520.));
    rt.update(|s, _| {
        let id = alfonso_at_home(s);
        s.show_pane_alone(id, Component::Cache);
    });
    wait_for_cache(&mut rt, "the reading notice", |rt| {
        top_of(rt, "Reading the cache feed.").is_some()
    });
    assert!(rect_of(&rt, "cache-2-plot").is_none());
    rt.update(|s, _| *s.data.link = Link::Unavailable("CortexKit is not running.".into()));
    wait_for_cache(&mut rt, "why there is no link", |rt| {
        top_of(rt, "CortexKit is not running.").is_some()
    });
    assert!(top_of(&rt, "Reading the cache feed.").is_none());
}

#[test]
fn alfonso_cache_reads_stored_steps_only_in_sight_and_draws_them_without_feed_rows() {
    use alfonso_core::wire::steps::FeedState;

    let mut rt = window_of((1100., 700.));
    let (send, mut calls) = tokio::sync::mpsc::unbounded_channel();
    let stored = include_bytes!("../../../fixtures/usage-cache-steps-v1/reply-streaming.json");
    let mut id = String::new();
    rt.update(|s, _| {
        s.data.steps.state = FeedState::Live;
        id = alfonso_at_home(s);
        s.data.cache_history_calls = Some(send);
        s.show_pane_alone(id.clone(), Component::Cache);
    });
    wait_for_cache(&mut rt, "the reading notice", |rt| {
        top_of(rt, "Reading the cache feed.").is_some()
    });
    let (first, body) = calls
        .try_recv()
        .expect("the visible Fonso's stored steps were requested");
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({
            "method": "usage.cache.steps",
            "params": {"harness": "omp", "session": "ses_ck_phone_stream", "limit": 1000}
        })
    );
    assert!(
        calls.try_recv().is_err(),
        "one read is enough while the answer is pending"
    );

    // The arrival and the now-hidden pane can be observed in the same poll.
    rt.update(|s, _| {
        crate::pages::scene_add(s, "Blank");
        s.data.replay_cache_history(first, stored);
    });
    settle(&mut rt, 2);
    assert!(
        !rt.state.model.cache.contains_key(&id),
        "a reply for a hidden Cache pane must be dropped"
    );
    assert!(
        calls.try_recv().is_err(),
        "no read was started while hidden"
    );

    rt.update(|s, _| s.show_pane_alone(id.clone(), Component::Cache));
    wait_for_cache(&mut rt, "the reopened pane's reading notice", |rt| {
        top_of(rt, "Reading the cache feed.").is_some()
    });
    let (read, _) = calls
        .try_recv()
        .expect("the reopened pane still needs a stored answer");
    rt.update(|s, _| s.data.replay_cache_history(read, stored));
    wait_for_cache(&mut rt, "all three stored bars", |rt| {
        (1..=3).all(|n| bar(rt, n).is_some())
    });
    assert!(
        rt.state.data.steps.summary.sessions.is_empty(),
        "the live feed stayed empty"
    );

    rt.update(|s, _| crate::pages::scene_add(s, "Blank"));
    settle(&mut rt, 2);
    rt.update(|s, _| s.show_pane_alone(id, Component::Cache));
    wait_for_cache(&mut rt, "the retained third bar", |rt| bar(rt, 3).is_some());
    settle(&mut rt, 2);
    assert!(
        calls.try_recv().is_err(),
        "a settled read survives leaving and returning"
    );
}

/// An Alfonso's own Cache pane draws Spending Tracker's pinned stopped
/// steps through its turns, as it draws any live Alfonso's: the crash is a
/// turn of its own, whose context and new tokens read "≈64" and are said
/// "about 64", and its tip says "about". The stopped step's prompt was
/// reported, so it is unmarked.
#[test]
fn alfonso_cache_marks_estimated_figures_from_its_turns() {
    let mut rt = window_of((1500., 760.));
    rt.update(|s, tx| {
        super::scenes::alfonso_estimated(s);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 5);
    assert_eq!(text_count(&rt, "≈64"), 2);
    let labels: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|el| !el.exiting)
        .filter_map(|el| el.label)
        .collect();
    for said in ["Context about 64 tokens", "about 64"] {
        assert!(
            labels.iter().any(|label| label == said),
            "no cell says {said}"
        );
    }
    assert!(
        labels
            .iter()
            .any(|label| label
                .ends_with("Context about 64 tokens; Cached unknown; New about 64 tokens")),
        "the crash's turn says its figures in words"
    );
    assert_eq!(text_count(&rt, "≈84"), 0, "a reported prompt is unmarked");
    let help = |rt: &Runtime<App>, number: usize| {
        let key = format!("cache-2-step-{}", number_at(&rt.state, 2, number));
        rt.elements()
            .into_iter()
            .find(|el| !el.exiting && el.key.as_deref() == Some(key.as_str()))
            .and_then(|el| el.help)
            .unwrap_or_else(|| panic!("step {number} is drawn with help"))
    };
    press(&mut rt, Key::Left);
    let crash = help(&rt, 3);
    for words in ["\nContext about 64\n", "\nNew tokens about 64"] {
        assert!(
            crash.contains(words),
            "the crash's tip lacks {words}: {crash}"
        );
    }
    press(&mut rt, Key::Left);
    let stopped = help(&rt, 2);
    for words in ["\nContext 84\n", "\nNew tokens 84"] {
        assert!(
            stopped.contains(words),
            "the stopped step's tip lacks {words}: {stopped}"
        );
    }
}

#[test]
fn step_speed_cache_names_only_served_speed_in_request_rows_and_all_speeds_in_help() {
    use alfonso_core::wire::{decode, steps::Event};

    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| scenes::step_speed(s, false));
    let keys = |rt: &Runtime<App>| {
        [1, 2, 3].map(|n| format!("cache-2-step-{}", number_at(&rt.state, 2, n)))
    };
    wait_for_cache(&mut rt, "the first open request", |rt| {
        rect_of(rt, &keys(rt)[0]).is_some()
    });
    let request_keys = keys(&rt);
    let boxes = request_keys
        .each_ref()
        .map(|key| rect_of(&rt, key).unwrap());
    assert_eq!(text_count(&rt, "· Fast"), 0);

    rt.update(|s, _| {
        let agent = s.windows.scene().focus.as_str();
        let residence = s.data.residences.rows[agent].residence.as_ref().unwrap();
        let mut feed: Value = serde_json::from_slice(include_bytes!(
            "../../../fixtures/usage-steps-estimated-v1/reply-feed-read.json"
        ))
        .unwrap();
        for row in feed["result"]["rows"].as_array_mut().unwrap() {
            row["session"] = json!(residence.session);
            row["run_id"] = json!("one-turn");
            row["service_tier_applied"] = json!("fast");
        }
        feed["result"]["rows"][0]["service_tier_served"] = json!("fast");
        feed["result"]["rows"][1]["service_tier_served"] = json!("standard");
        s.data
            .steps
            .apply(Event::Reply(decode(feed.to_string().as_bytes()).unwrap()));
        scenes::drawn_from(s);
    });
    wait_for_cache(&mut rt, "the later speed report", |rt| {
        text_count(rt, "· Fast") == 1
    });
    assert_eq!(
        request_keys
            .each_ref()
            .map(|key| rect_of(&rt, key).unwrap()),
        boxes
    );

    let rows = rt.elements();
    for (key, fact) in request_keys.iter().zip([
        "Speed: Fast",
        "Speed: Fast asked for, Standard used",
        "Speed: Fast asked for\nThe provider didn’t say which speed it used.",
    ]) {
        let row = rows
            .iter()
            .find(|el| !el.exiting && el.key.as_deref() == Some(key.as_str()))
            .unwrap();
        assert!(row.help.as_deref().unwrap().ends_with(fact));
    }
    assert!(
        rows.iter()
            .filter(|el| el
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with("cache-2-turn-")))
            .all(|el| el
                .help
                .as_deref()
                .is_none_or(|help| !help.contains("Speed:")))
    );

    let mut narrow = window_of((1440., 900.));
    narrow.update(|s, _| scenes::narrow_step_speed(s));
    wait_for_cache(&mut narrow, "the narrow open request", |rt| {
        rect_of(rt, &keys(rt)[0]).is_some()
    });
    assert_eq!(text_count(&narrow, "· Fast"), 0);
    assert!(top_of(&narrow, "Stable").is_some());
}

/// A figure cut at the pane's edge reads as a smaller one, so a narrow pane
/// leaves the number of busts to the tooltip.
#[test]
fn a_narrow_pane_leaves_a_figure_out_before_it_is_cut() {
    let mut narrow = window_of((980., 640.));
    let (_, scene) = crate::SCENES
        .iter()
        .find(|(name, _)| *name == "focus-paired-panes")
        .unwrap();
    narrow.update(|s, _| scene(s));
    settle(&mut narrow, 4);
    for (rt, both) in [(narrow, false), (sample_window((760., 520.)), true)] {
        let panes = rt.state.view_of(crate::state::FIRST).root.panes();
        let (pane, _) = panes
            .iter()
            .find(|(_, shown)| *shown == Component::Cache)
            .unwrap();
        let sheet = rect_of(&rt, &pane_key(*pane)).unwrap();
        let drawn = rt.elements();
        let share = drawn
            .iter()
            .find(|el| !el.exiting && el.text.as_deref() == Some("from cache"))
            .expect("the share from cache is drawn");
        let line: Vec<_> = drawn
            .iter()
            .filter(|el| !el.exiting && el.text.is_some())
            .filter(|el| el.rect[0] >= sheet[0] && el.rect[0] < sheet[0] + sheet[2])
            .filter(|el| (el.rect[1] - share.rect[1]).abs() < 8.)
            // Words the pane only measures, which nobody sees.
            .filter(|el| !el.path.contains("-measures"))
            .collect();
        for el in &line {
            assert!(
                (el.rect[2] - el.visible[2]).abs() < 0.5,
                "{:?} is cut: {:?} of {:?}",
                el.text,
                el.visible,
                el.rect
            );
        }
        let counts =
            |el: &&&rune::ElementInfo| matches!(el.text.as_deref(), Some("bust" | "busts"));
        assert_eq!(line.iter().filter(counts).count(), usize::from(both));
    }
}
