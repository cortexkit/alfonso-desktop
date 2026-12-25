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
    let (mut rt, _clock, _, _) = chat(true, 0);
    assert!(
        rt.elements().iter().any(|e| {
            e.role == "progressbar" && e.path.contains("chat-2/") && e.visible[3] > 0.
        })
    );
    let before = rt.stats.commits;
    for _ in 0..4 {
        let tick = rt.next_wake().expect("visible spinner").as_secs_f64();
        assert!((tick - 1. / 30.).abs() < 0.000_001, "spinner tick: {tick}");
        rt.frame(1. / 30.);
        assert_eq!(rt.stats.commits, before, "spinner tick rebuilt the view");
    }
    super::quiet_motion(&mut rt);
    let retry = rt.next_wake().expect("the countdown is still running");
    assert!(retry.as_secs_f64() > 0.5 && retry.as_secs_f64() <= 1.);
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

    assert_eq!(
        rt.wake_deadline(),
        None,
        "Retrying now must not ask for a frame"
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

#[test]
fn a_reasoning_deadline_leaves_the_partial_reply_above_the_stop_line() {
    use alfonso_core::wire::transcript::{self, Update};

    let mut rt = window_of((1100., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(|s, _| {
        s.show_alone(agent.clone());
        let key = crate::chat::scenes::running_session(s, &agent);
        let mut page = super::recorded_page("error", "idle");
        page.last_run = Some(
            serde_json::from_value(serde_json::json!({
                "runId": "r1", "state": "error", "reason": "error",
                "awaits": {"party": "nobody", "sinceMs": 710},
                "error": {"class": "permanent", "providerCode": "reasoning_deadline"}
            }))
            .unwrap(),
        );
        s.data.transcripts.apply_test(&key, Update::Page(page));
        s.data
            .transcripts
            .apply_test(&key, Update::Readable(transcript::Readable::Ready));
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

#[test]
fn chat_account_limit_ending_ticks_at_the_minute_boundary_and_reset() {
    use alfonso_core::wire::transcript;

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
        let key = crate::chat::scenes::running_session(s, &agent);
        let mut sample: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../fixtures/phone-reader-limit-window-v1/01-last-run-five-hour.json"
        ))
        .unwrap();
        let mut page = transcript::page(include_bytes!(
            "../../fixtures/phone-reader-say-v3/04-newest-page-without-say.json"
        ))
        .unwrap();
        page.last_run = Some(serde_json::from_value(sample["lastRun"].take()).unwrap());
        page.activity = Some(alfonso_core::wire::residence::Activity::Idle);
        s.data
            .transcripts
            .apply_update(&key, 0, transcript::Update::Page(page));
        s.data.transcripts.apply_update(
            &key,
            0,
            transcript::Update::Readable(transcript::Readable::Ready),
        );
        s.project_recorded_chat();
    });
    settle(&mut rt, 4);
    rt.frame(2.);
    settle(&mut rt, 4);

    let clock = Rc::new(Cell::new(NOW));
    rt.update(|s, _| s.test_clock = Some(clock.clone()));
    rt.frame(0.);
    let chat = rt.state.held_chat(&agent).expect("the chat is held");
    assert_eq!(chat.countdown_words.as_str(), INITIAL);
    assert!(top_of(&rt, INITIAL).is_some(), "the ending is drawn");
    assert!(rt.wake_deadline().is_some());

    clock.set(NOW + 29_000);
    assert!(!rt.frame(29.), "the minute has not changed yet");
    clock.set(NOW + 31_000);
    rt.frame(2.);
    assert!(top_of(&rt, NEXT).is_some());

    clock.set(RESET - 1_000);
    rt.frame(838.);
    assert!(top_of(&rt, LAST_MINUTE).is_some());
    assert!(rt.wake_deadline().is_some());
    clock.set(RESET);
    rt.frame(1.);
    assert!(top_of(&rt, PASSED).is_some());
    assert_eq!(rt.wake_deadline(), None);
}

#[test]
fn chat_retry_clears_on_the_first_notice_of_a_reopened_watch() {
    const METHOD: &str = "session.transcript_watch";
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
    workshop.replace_reply_when("session.transcript_page", serde_json::json!({}), &page);
    let first = workshop.live_events(METHOD);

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
    workshop.events(METHOD, vec![cleared.to_vec()]);
    drop(first);

    w.until("the message from the reopened watch", |rt| {
        rt.state.data.transcripts.of(&home).is_some_and(|chat| {
            chat.messages
                .last()
                .is_some_and(|message| message.message_id == "m22")
        })
    });
    let asked = workshop.asked();
    let claims: Vec<_> = asked
        .iter()
        .filter(|asked| asked.watch && asked.method == METHOD)
        .map(|asked| &asked.params["claim"])
        .collect();
    assert_eq!(claims, vec![&opening_claim["answers"]; 2]);
    assert!(w.rt.state.data.transcripts.of(&home).unwrap().in_turn());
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
