use std::cell::Cell;
use std::rc::Rc;

use super::{paired_reads, settle, top_of, window_of};
use crate::state::App;
use crate::views::Component;
use rune::Runtime;

thread_local! {
    static BUILDS: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

pub(crate) fn built(countdown: bool) {
    if let Some((lines, rows)) = BUILDS.get() {
        BUILDS.set(Some((
            lines + usize::from(countdown),
            rows + usize::from(!countdown),
        )));
    }
}

fn chat(shown: bool, elapsed: i64) -> (Runtime<App>, Rc<Cell<i64>>, i64, String) {
    let mut rt = window_of((1100., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let received = rt.state.app_clock_ms();
    rt.update(|s, _| {
        s.show_alone(agent.clone());
        crate::chat::scenes::retrying_run(s, &agent, received, 4_000);
        if !shown {
            s.show_pane_alone(agent.clone(), Component::ContextMap);
        }
    });
    settle(&mut rt, 4);
    // Let the scrollbar and ordinary scene startup finish before timing a tick.
    rt.frame(2.);
    settle(&mut rt, 4);
    let clock = Rc::new(Cell::new(received + elapsed));
    rt.update(|s, _| s.test_clock = Some(clock.clone()));
    rt.frame(0.);
    (rt, clock, received, agent)
}

#[test]
fn chat_spinner_ticks_without_rebuilding_the_chat_or_hiding_the_retry_deadline() {
    let (mut rt, _clock, _, agent) = chat(true, 0);
    assert!(
        rt.elements().iter().any(|e| {
            e.role == "progressbar" && e.path.contains("/rows-2/") && e.visible[3] > 0.
        })
    );
    let before = rt.stats.commits;
    for _ in 0..4 {
        let tick = rt.next_wake().expect("visible spinner").as_secs_f64();
        assert!((tick - 1. / 30.).abs() < 0.000_001, "spinner tick: {tick}");
        // A hair more than the tick, whose length isn't a whole number.
        rt.frame(1. / 30. + 1e-7);
        assert_eq!(rt.stats.commits, before, "spinner tick rebuilt the view");
    }
    super::quiet_motion(&mut rt);
    // A spinner that turns already goes on until its pane is drawn anew.
    for shown in [Component::Board, Component::Chat] {
        rt.update(|s, _| s.show_pane_alone(agent.clone(), shown));
        settle(&mut rt, 4);
        // The scrollbar of the pane that came has to rest, too.
        rt.frame(2.);
        settle(&mut rt, 4);
    }
    let retry = rt.next_wake().expect("the countdown is still running");
    assert!(retry.as_secs_f64() > 0.5 && retry.as_secs_f64() <= 1.);
}

/// Where no graphics card draws, nothing turns: only the countdown wakes the window.
#[test]
fn a_spinner_stands_still_where_the_processor_draws() {
    let (mut rt, _clock, _, agent) = chat(true, 0);
    rt.set_render_tier(Some(rune::RenderTier::SoftwareGpu));
    // As when the window opens there: the tier is known before the chat is shown.
    for shown in [Component::Board, Component::Chat] {
        rt.update(|s, _| s.show_pane_alone(agent.clone(), shown));
        settle(&mut rt, 4);
        rt.frame(2.);
        settle(&mut rt, 4);
    }
    assert!(
        rt.elements().iter().any(|e| {
            e.role == "progressbar" && e.path.contains("/rows-2/") && e.visible[3] > 0.
        })
    );
    let wake = rt.next_wake().expect("the countdown is still running");
    assert!(wake.as_secs_f64() > 0.5, "the spinner turns: {wake:?}");
}

#[test]
fn chat_retry_ticks_build_only_the_retry_line() {
    let (mut rt, clock, received, agent) = chat(true, 0);
    super::quiet_motion(&mut rt);
    let pane = rt
        .state
        .chat_reader(crate::state::FIRST, 2, &agent)
        .unwrap();
    assert!(
        pane.row_keys().len() > 3,
        "the chat has message rows to keep"
    );
    assert!(top_of(&rt, "Retrying in 4 s. Attempt 2.").is_some());
    assert!(
        rt.wake_deadline().is_some(),
        "a visible countdown needs a wake"
    );

    for (second, words) in [
        "Retrying in 3 s. Attempt 2.",
        "Retrying in 2 s. Attempt 2.",
        "Retrying in 1 s. Attempt 2.",
        "Retrying now…",
    ]
    .into_iter()
    .enumerate()
    {
        let before = rt.stats.commits;
        BUILDS.set(Some((0, 0)));
        clock.set(received + (second as i64 + 1) * 1_000);
        rt.frame(1.);
        let (lines, rows) = BUILDS.replace(None).unwrap();
        assert_eq!(rows, 0, "a retry tick rebuilt chat rows");
        assert_eq!(lines, 1, "a retry tick should build one line");
        assert_eq!(rt.stats.commits - before, 1, "one commit per retry second");
        assert!(
            top_of(&rt, words).is_some(),
            "the retry line did not say {words}"
        );
        assert!(
            rt.accessibility_tree()
                .nodes
                .iter()
                .any(|(_, node)| node.label() == Some(words)),
            "the retry line's accessible label did not say {words}"
        );
    }

    // The line asks for no more frames. The time beside "Working" goes on, for as
    // long as the turn does, and builds nothing for it.
    let left = rt.wake_deadline().expect("the turn goes on") - rt.clock();
    assert!(
        (0.9..1.1).contains(&left),
        "Retrying now must not ask for a frame, and one is due in {left} s"
    );
    let before = rt.stats.commits;
    BUILDS.set(Some((0, 0)));
    clock.set(received + 5_000);
    rt.frame(1.);
    assert_eq!(BUILDS.replace(None), Some((0, 0)));
    assert_eq!(rt.stats.commits, before);
}

#[test]
fn an_unshown_chat_retry_does_not_schedule_a_frame() {
    let (mut rt, clock, received, agent) = chat(false, 0);
    assert!(rt.state.shown_chats(crate::state::FIRST).is_empty());
    assert!(
        rt.state.held_chat(&agent).is_some(),
        "the chat still holds its wait"
    );
    assert_eq!(
        rt.wake_deadline(),
        None,
        "an unshown chat scheduled a retry wake"
    );
    let before = rt.stats.commits;
    BUILDS.set(Some((0, 0)));
    clock.set(received + 1_000);
    assert!(!rt.frame(1.));
    assert_eq!(BUILDS.replace(None), Some((0, 0)));
    assert_eq!(rt.stats.commits, before);
}

/// A subscription may need a new sign-in. A rejected key still needs to be
/// checked when the chat reopens with the same paused run.
#[test]
fn chat_waits_for_a_key_or_a_login_before_and_after_reopening() {
    const KEY: &str = "The provider refused the key. Check it in Sign-ins & keys.";
    const LOGIN: &str = "Waiting for you to sign in to the model’s provider.";
    for (name, expected, other) in [
        ("api-key-live", KEY, LOGIN),
        ("api-key-reopened", KEY, LOGIN),
        ("gateway-live", KEY, LOGIN),
        ("gateway-reopened", KEY, LOGIN),
        ("login-live", LOGIN, KEY),
        ("login-reopened", LOGIN, KEY),
    ] {
        let mut rt = window_of((1100., 900.));
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        let bytes = std::fs::read(format!(
            "{}/fixtures/chat-list-key-refused-v1/{name}.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let sample: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        rt.update(|s, _| {
            s.show_alone(agent.clone());
            let key = crate::chat::scenes::running_session(s, &agent);
            let mut page = super::recorded_page("paused", "idle");
            page["lastRun"] = sample["lastRun"].clone();
            s.data.hold_chat_page(&key, &page);
            s.project_recorded_chat();
        });
        settle(&mut rt, 4);
        assert!(
            top_of(&rt, expected).is_some(),
            "{name}: expected {expected}, saw sign-in instead: {}",
            top_of(&rt, other).is_some()
        );
        assert!(top_of(&rt, other).is_none(), "{name}");
    }
}

#[test]
fn a_reasoning_deadline_leaves_the_partial_reply_above_the_stop_line() {
    let mut rt = window_of((1100., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(|s, _| {
        s.show_alone(agent.clone());
        let key = crate::chat::scenes::running_session(s, &agent);
        let mut page = super::recorded_page("error", "idle");
        page["lastRun"] = serde_json::json!({
            "runId": "r1", "state": "error", "reason": "error",
            "awaits": {"party": "nobody", "sinceMs": 710},
            "error": {"class": "permanent", "providerCode": "reasoning_deadline"}
        });
        s.data.hold_chat_page(&key, &page);
        s.project_recorded_chat();
    });
    settle(&mut rt, 4);
    let reply = top_of(&rt, "reply m22").expect("the last part of the reply stays visible");
    let stop = top_of(&rt, "The reply stopped: the model reached its time limit.")
        .expect("the chat names the time limit");
    assert!(reply < stop, "the explanation belongs below the reply");
    assert!(top_of(&rt, "The reply stopped because of an error.").is_none());
    assert!(super::rect_of(&rt, "stop").is_none());
}

const CHECK_STARTED: i64 = 1_797_940_800_000;
const WAIT: &str = "Waiting: your spending can’t be checked right now.";
const HELP: &str = "The Spending Tracker may need attention. If it’s switched off, work goes on without spending limits.";

fn spending_wait(bytes: &[u8], elapsed: i64) -> (Runtime<App>, Rc<Cell<i64>>, String) {
    let mut rt = window_of((1280., 800.));
    let agent = rt.state.model.agents[0].id.clone();
    let chat = ("broca".into(), "waiting-for-spending".into());
    let clock = Rc::new(Cell::new(CHECK_STARTED + elapsed));
    let opening = serde_json::from_slice(bytes).unwrap();
    super::quiet_motion(&mut rt);
    rt.update(|s, _| {
        s.test_clock = Some(clock.clone());
        crate::chat::served::lives_in(s, &agent, &chat);
        s.show_alone(agent.clone());
        s.data.hold_chat_as(&chat, &opening, clock.get());
    });
    settle(&mut rt, 5);
    (rt, clock, agent)
}

#[test]
fn spending_check_explains_the_delay_a_minute_from_the_service_time() {
    let recording = include_bytes!("../../fixtures/chat-list-spend-check-v1/paused.json");
    let (mut rt, clock, agent) = spending_wait(recording, 59_000);
    assert_eq!(rt.state.chat_countdown(&agent), WAIT);
    assert!(top_of(&rt, WAIT).is_some());
    assert!(rt.wake_deadline().is_some());
    clock.set(CHECK_STARTED + 60_000);
    rt.frame(1.);
    let long = format!("{WAIT} {HELP}");
    assert_eq!(rt.state.chat_countdown(&agent), long);
    assert!(top_of(&rt, &long).is_some());
    let (late, _, agent) = spending_wait(recording, 90_000);
    assert_eq!(late.state.chat_countdown(&agent), long);
    assert!(top_of(&late, &long).is_some());
}

#[test]
fn unsettled_spending_keeps_the_reply_or_message_waiting_without_offering_a_resend() {
    for recording in [
        include_bytes!("../../fixtures/chat-list-spending-unsettled-v1/paused.json").as_slice(),
        include_bytes!("../../fixtures/chat-list-spending-unsettled-v1/queued.json").as_slice(),
    ] {
        let (rt, _, _) = spending_wait(recording, 1_900_000_001_000 - CHECK_STARTED);
        let words = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        assert!(words.contains("spending"), "{words}");
        assert!(
            !words.contains("spending limit") && !words.contains("send again"),
            "{words}"
        );
    }
}

#[test]
fn spending_check_names_a_deadline_without_claiming_a_limit_was_reached() {
    let (rt, _, agent) = spending_wait(
        include_bytes!("../../fixtures/chat-list-spend-check-v1/bounded.json"),
        0,
    );
    let line = rt.state.chat_countdown(&agent);
    assert!(
        line.starts_with(WAIT) && line.contains("It gives up at "),
        "{line}"
    );
    let (queued, _, _) = spending_wait(
        include_bytes!("../../fixtures/chat-list-spend-check-v1/queued.json"),
        0,
    );
    let texts = queued
        .elements()
        .into_iter()
        .filter_map(|e| e.text)
        .collect::<Vec<_>>()
        .join(" ");
    assert!(texts.contains("Please check the logs."));
    assert!(
        texts.contains("spending") && texts.contains("It gives up at "),
        "{texts}"
    );
    assert!(!texts.contains("spending limit"));
}

#[test]
fn chat_account_limit_ending_ticks_at_the_minute_boundary_and_reset() {
    const NOW: i64 = 1_799_999_970_000;
    const RESET: i64 = 1_800_000_840_000;
    const INITIAL: &str =
        "No answer: the Fonso’s account is at its 5-hour limit. It resets in 14 min.";
    const NEXT: &str =
        "No answer: the Fonso’s account is at its 5-hour limit. It resets in 13 min.";
    const LAST_MINUTE: &str =
        "No answer: the Fonso’s account is at its 5-hour limit. It resets in under a minute.";
    const PASSED: &str =
        "No answer: the Fonso’s account is at its 5-hour limit. It reset at 08:14.";

    let mut rt = window_of((1100., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(|s, _| {
        s.show_alone(agent.clone());
        let key = ("opencode2".to_owned(), "ses_limit".to_owned());
        crate::chat::served::lives_in(s, &agent, &key);
        let sample = crate::chat::scenes::reply(include_bytes!(
            "../../fixtures/phone-reader-limit-window-v1/01-last-run-five-hour.json"
        ));
        let mut page = crate::chat::scenes::reply(include_bytes!(
            "../../fixtures/phone-reader-say-v3/04-newest-page-without-say.json"
        ));
        page["lastRun"] = sample["lastRun"].clone();
        page["activity"] = "idle".into();
        // A run that is over has no call that still runs.
        let rows = page["messages"].as_array_mut().unwrap();
        rows.retain(|row| row["messageId"] != "m7");
        crate::chat::scenes::hold_page(s, &key, &page);
        s.project_recorded_chat();
    });
    settle(&mut rt, 4);
    rt.frame(2.);
    settle(&mut rt, 4);

    let clock = Rc::new(Cell::new(NOW));
    rt.update(|s, _| s.test_clock = Some(clock.clone()));
    rt.frame(0.);
    assert_eq!(rt.state.chat_countdown(&agent), INITIAL);
    assert!(top_of(&rt, INITIAL).is_some(), "the ending is drawn");
    assert!(rt.wake_deadline().is_some());

    clock.set(NOW + 29_000);
    assert!(!rt.frame(29.), "the minute has not changed yet");
    clock.set(NOW + 31_000);
    rt.frame(2.);
    assert!(top_of(&rt, NEXT).is_some());

    // The next minute ends less than 60 s after this one, and the window has
    // to wake itself for it. The clock the line reads stands still meanwhile,
    // so a longer frame would only look again every second.
    clock.set(RESET - 1_000);
    rt.frame(60.);
    assert!(top_of(&rt, LAST_MINUTE).is_some());
    assert!(rt.wake_deadline().is_some());
    clock.set(RESET);
    rt.frame(1.);
    assert!(top_of(&rt, PASSED).is_some());
    assert_eq!(rt.wake_deadline(), None);
}

#[test]
fn chat_retry_clears_on_the_first_notice_of_a_reopened_watch() {
    const METHOD: &str = "session.chat_watch";
    const RETRYING: &str = "Retrying now…";
    let mut w = paired_reads::window();
    let agent = w.agent.clone();
    let workshop = paired_reads::computer(&[&agent]);
    let home = paired_reads::remote_home(&agent);
    let cleared =
        include_bytes!("../../fixtures/phone-reader-run-awaits-v3/22-watch-retry-cleared.json");
    let opening_claim: serde_json::Value = serde_json::from_slice(cleared).unwrap();
    let retry: serde_json::Value = serde_json::from_str(include_str!(
        "../../fixtures/phone-reader-run-awaits-v3/19-details-retry-past-next.json"
    ))
    .unwrap();
    let mut page: serde_json::Value = serde_json::from_str(include_str!(
        "../../fixtures/phone-session-facts-v4/newest-page-model.json"
    ))
    .unwrap();
    // Hold the opening notice's claimed rows, but with the run state from
    // before the watch dropped. The page still says the wait is open.
    page["messages"].as_array_mut().unwrap().truncate(2);
    page["version"] = opening_claim["answers"]["heldVersion"].clone();
    page["lastRun"] = retry["result"]["lastRun"].clone();
    let page = serde_json::to_vec(&serde_json::json!({"result": page})).unwrap();
    let session = super::paired_reads::remote_home(&agent).1;
    let of_chat = serde_json::json!({"session": session});
    workshop.replace_reply_when("session.transcript_page", of_chat, &page);
    w.rt.update(|s, _| s.show_alone(agent.clone()));
    w.hold_elsewhere(
        &agent,
        &[(
            paired_reads::WORKSHOP,
            paired_reads::WORKSHOP_BOX,
            Some(&workshop),
        )],
        (paired_reads::WORKSHOP_BOX, "Workshop"),
    );
    w.until("the retry line and its open watch", |rt| {
        top_of(rt, RETRYING).is_some() && workshop.watching_method(METHOD)
    });
    // While the watch is gone the Fonso gets through. The next one opens with that.
    let opens = |workshop: &crate::source::reach::fake::Recorder| {
        let asked = workshop.asked();
        let watches = asked.iter().filter(|it| it.watch && it.method == METHOD);
        watches.count()
    };
    let before = opens(&workshop);
    workshop.chat_watch_drops(&home.1, |chat| {
        chat.stands(serde_json::json!({"lastRun": opening_claim["lastRun"]}))
    });
    w.until("the watch open again", |_| opens(&workshop) > before);
    w.until("the line gone", |rt| top_of(rt, RETRYING).is_none());
    assert!(w.rt.state.data.chat_now(&home).unwrap().in_turn());
    assert!(
        top_of(&w.rt, RETRYING).is_none(),
        "the reopened watch's active run without a wait must clear ‘Retrying now…’"
    );
    assert!(
        !w.rt
            .accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some(RETRYING))
    );
}
