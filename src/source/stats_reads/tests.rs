use alfonso_core::panes::stats::reads::RETRY;
use alfonso_core::views::Node;
use rune::Runtime;

use super::*;
use crate::screen_tests::window_of;
use crate::source::reach::fake::Recorder;

const MINI: &str = "mini-fingerprint";

/// A window of the live app that shows the pane, with this computer
/// connected and one paired computer whose link is up.
fn window() -> Runtime<App> {
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        *s.data.link = Daemon::Connected {
            modules: 1,
            ready: 1,
        };
        pair(s, true);
        s.set_shown_root(Node::pane(2, Component::Stats));
        s.windows.first_mut().on_screen = true;
    });
    rt
}

fn pair(s: &mut App, up: bool) {
    let link = up.then(|| Recorder::new().link());
    s.data
        .links
        .stand_in(&[(MINI, "box")], [(MINI.to_owned(), link.clone())]);
    let ready: Vec<_> = link
        .map(|link| (MINI.to_owned(), link))
        .into_iter()
        .collect();
    s.data.computer_bindings.resolve(ready);
}

fn good() -> Reply {
    wire::reply(br#"{"result": {"as_of_ms": 1, "live": false}}"#).unwrap()
}

fn failed(not_offered: bool) -> Failure {
    Failure {
        not_offered,
        cause: "made up".into(),
        words: None,
    }
}

/// Polls once a second for `seconds` from `now` on and answers each call at
/// once. Returns how many calls went to this computer and to the other.
fn run(
    s: &mut App,
    now: &mut Instant,
    seconds: u32,
    answer: fn(&Place) -> Result<Reply, Failure>,
) -> [usize; 2] {
    let mut calls = [0; 2];
    for _ in 0..seconds {
        advance(s, *now, true, |s, ask| {
            calls[usize::from(ask.place != Place::Here)] += 1;
            let answer = answer(&ask.place);
            s.data.stats_reads.send.send((ask, answer)).unwrap();
        });
        *now += Duration::from_secs(1);
    }
    calls
}

#[test]
fn only_a_window_on_screen_that_shows_the_pane_has_the_computers_asked() {
    let mut rt = window();
    let s = &mut rt.state;
    let now = &mut Instant::now();
    let good: fn(&Place) -> _ = |_| Ok(good());
    assert_eq!(run(s, now, 60, good), [12, 12]);

    s.windows.first_mut().on_screen = false;
    assert_eq!(run(s, now, 60, good), [0, 0], "hidden");
    s.windows.first_mut().on_screen = true;
    assert_eq!(run(s, now, 1, good), [1, 1], "asked at once when back");

    s.set_shown_root(Node::pane(2, Component::Quotas));
    assert_eq!(run(s, now, 60, good), [0, 0], "another pane");
    assert_eq!(advance(s, *now, true, |_, _| {}).1, None, "no wake is set");

    s.set_shown_root(Node::pane(2, Component::Stats));
    s.open_test_window("b");
    let shown = s.windows.first().view.clone();
    let second = s.windows.get_mut(Some("b"));
    *second.view = shown;
    second.on_screen = true;
    assert_eq!(spans_in_sight(s).len(), 2, "both windows show the pane");
    assert_eq!(run(s, now, 60, good), [12, 12], "two windows share a read");
}

#[test]
fn a_refusal_and_a_lost_link_stop_the_calls_until_there_is_a_reason_to_ask() {
    let mut rt = window();
    let s = &mut rt.state;
    let now = &mut Instant::now();
    let good_everywhere: fn(&Place) -> _ = |_| Ok(good());
    let old_there: fn(&Place) -> _ = |place| match place {
        Place::Here => Ok(good()),
        Place::Paired(_) => Err(failed(true)),
    };
    assert_eq!(run(s, now, 60, old_there), [12, 1], "an older Tracker");
    pair(s, false);
    assert_eq!(run(s, now, 60, good_everywhere), [12, 0], "no link");
    pair(s, true);
    assert_eq!(
        run(s, now, 60, good_everywhere),
        [12, 12],
        "the link is back"
    );

    let down_here: fn(&Place) -> _ = |place| match place {
        Place::Here => Err(failed(false)),
        Place::Paired(_) => Ok(good()),
    };
    let tries = 60 / RETRY.as_secs() as usize;
    assert_eq!(run(s, now, 60, down_here), [tries, 12], "a failed read");

    *s.data.link = Daemon::Unavailable("made up".into());
    assert_eq!(run(s, now, 60, good_everywhere), [0, 12], "no connection");
    *s.data.link = Daemon::Connected {
        modules: 1,
        ready: 1,
    };
    assert_eq!(run(s, now, 60, good_everywhere), [12, 12]);
}

#[test]
fn an_answer_reaches_the_pane_once_and_an_unchanged_one_not_at_all() {
    let mut rt = window();
    let s = &mut rt.state;
    let now = Instant::now();
    let reply = |s: &mut App, ask: Ask| {
        s.data.stats_reads.send.send((ask, Ok(good()))).unwrap();
    };
    assert_eq!(advance(s, now, true, reply), (false, None), "all are out");
    let (changed, wait) = advance(s, now, true, reply);
    assert!(changed, "no computer is live, which the pane says");
    assert_eq!(wait, Some(EVERY));
    let version = Shown::version(&s.data.stats);
    advance(s, now + EVERY, true, reply);
    assert!(!advance(s, now + EVERY, true, reply).0);
    assert_eq!(Shown::version(&s.data.stats), version);
}

/// A page with one chat of the first Fonso, which is held on the paired
/// computer when `there`.
fn show_chat(s: &mut App, there: bool) -> String {
    use alfonso_core::wire::bindings::LinkAnswer;
    let agent = s.model.agents[0].id.clone();
    s.show_pane_alone(agent.clone(), Component::Chat);
    let link = s.data.links.link_for(MINI);
    assert!(matches!(link, LinkAnswer::Ready(_)));
    s.data
        .bindings
        .resolve(&agent, there.then_some(MINI), move |_| link);
    agent
}

fn measured(speed: f64) -> Reply {
    crate::chat::scenes::speed::answer(Some(speed))
}

fn shown_speed(s: &App, place: Place) -> Option<String> {
    let model = Model::new("anthropic", "claude-sonnet-4-5", None).unwrap();
    chat_speed(&s.data, &(place, model)).map(Speed::words)
}

#[test]
fn a_chat_in_sight_asks_only_its_own_computer_once_a_minute() {
    let mut rt = window();
    let s = &mut rt.state;
    let now = &mut Instant::now();
    let good: fn(&Place) -> _ = |_| Ok(measured(120.4));
    show_chat(s, false);
    assert_eq!(run(s, now, 300, good), [5, 0]);
    assert_eq!(
        shown_speed(s, Place::Here).as_deref(),
        Some("\u{b7} 120 tok/s")
    );
    show_chat(s, true);
    assert_eq!(run(s, now, 300, good), [0, 5], "the paired computer's chat");
    assert!(shown_speed(s, Place::Paired(MINI.into())).is_some());

    s.windows.first_mut().on_screen = false;
    assert_eq!(run(s, now, 300, good), [0, 0], "hidden");
    s.windows.first_mut().on_screen = true;

    // With the pane beside it, one read serves both.
    s.open_test_window("b");
    let second = s.windows.get_mut(Some("b"));
    second.view.root = Node::pane(9, Component::Stats);
    second.on_screen = true;
    assert_eq!(run(s, now, 60, good), [12, 12]);
}

#[test]
fn a_speed_stands_through_two_minutes_of_failed_reads_and_then_goes() {
    let mut rt = window();
    let s = &mut rt.state;
    let now = &mut Instant::now();
    show_chat(s, false);
    run(s, now, 2, |_| Ok(measured(64.)));
    let bad: fn(&Place) -> _ = |_| Err(failed(false));
    run(s, now, 170, bad);
    assert!(shown_speed(s, Place::Here).is_some());
    let (_, wait) = advance(s, *now, true, |_, _| {});
    assert!(
        wait.is_some_and(|wait| wait <= Duration::from_secs(10)),
        "{wait:?}"
    );
    run(s, now, 15, bad);
    assert_eq!(shown_speed(s, Place::Here), None);
}

#[test]
fn a_tracker_that_is_not_live_takes_the_speed_away() {
    let mut rt = window();
    let s = &mut rt.state;
    let now = &mut Instant::now();
    show_chat(s, false);
    run(s, now, 2, |_| Ok(measured(64.)));
    assert!(shown_speed(s, Place::Here).is_some());
    run(s, now, 62, |_| Ok(good()));
    assert_eq!(shown_speed(s, Place::Here), None);
}
