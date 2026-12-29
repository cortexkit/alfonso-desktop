use serde_json::{Value, json};

use super::*;
use crate::wire::context::{WatchChange, result_of, watch_notice};

/// A sample's reply, taken out of its `{"result": …}` wrapping as a live
/// reply is. Every sample is wrapped, as live replies are.
fn read(sample: &str) -> Summarizer {
    let sample: Value = serde_json::from_str(sample).unwrap();
    assert!(
        sample["response"].get("result").is_some(),
        "a wrapped sample"
    );
    let body = serde_json::to_vec(&sample["response"]).unwrap();
    summarizer(&result_of(&body).unwrap()).unwrap()
}

/// The section as Magic Context would send it with `summarizer` as given.
fn served(summarizer_: Value) -> Result<Summarizer, String> {
    let body = json!({"row": {"summarizer": summarizer_}, "section": "summarizer"});
    summarizer(&serde_json::to_vec(&body).unwrap())
}

#[test]
fn every_sample_reads_with_its_state_counts_and_run() {
    let idle = read(fixture!("mc-app-read-samples-v33/summarizer-idle.json"));
    assert_eq!(
        idle,
        Summarizer {
            state: State::Idle,
            cause: None,
            unsummarized_messages: Some(30),
            unsummarized_tokens: Some(3200),
            wrapup: None,
        }
    );
    // A chat not worked on since Magic Context was updated has no counts,
    // which is not the same as nothing to summarize.
    let unknown = read(fixture!(
        "mc-app-read-samples-v33/summarizer-idle-counts-unknown.json"
    ));
    assert_eq!(
        (
            unknown.state,
            unknown.unsummarized_messages,
            unknown.unsummarized_tokens
        ),
        (State::Idle, None, None)
    );
    let running = read(fixture!("mc-app-read-samples-v33/summarizer-running.json"));
    assert_eq!((running.state, running.wrapup), (State::Running, None));

    let waits = [
        (
            fixture!("mc-app-read-samples-v33/summarizer-waiting-account.json"),
            WaitOn::Account,
            Some(1_800_000_060_000),
        ),
        (
            fixture!("mc-app-read-samples-v33/summarizer-waiting-person.json"),
            WaitOn::Person,
            None,
        ),
        (
            fixture!("mc-app-read-samples-v33/summarizer-waiting-capacity.json"),
            WaitOn::Capacity,
            Some(1_800_000_030_000),
        ),
    ];
    for (sample, on, until_ms) in waits {
        assert_eq!(read(sample).state, State::Waiting { on, until_ms });
    }
    // A paused "Summarize history" run names when its retry is scheduled.
    let paused = read(fixture!("mc-app-read-samples-v33/summarizer-paused.json"));
    assert_eq!(
        paused.state,
        State::Paused {
            until_ms: Some(1_800_000_030_000)
        }
    );
    assert_eq!(
        paused
            .wrapup
            .map(|w| (w.done_messages, w.total_messages, w.ended)),
        Some((40, 70, None))
    );
    // A pause with nothing scheduled goes on with the chat's next message.
    assert_eq!(
        read(fixture!(
            "mc-app-read-samples-v33/summarizer-paused-no-timer.json"
        ))
        .state,
        State::Paused { until_ms: None }
    );

    let going = read(fixture!(
        "mc-app-read-samples-v33/summarizer-wrapup-running.json"
    ));
    assert_eq!(going.state, State::Running);
    assert_eq!(
        going.wrapup,
        Some(Wrapup {
            started_ms: 1_799_999_960_000,
            total_messages: 70,
            done_messages: 40,
            runs_done: 2,
            ended: None,
        })
    );
    let finished = read(fixture!(
        "mc-app-read-samples-v33/summarizer-wrapup-finished.json"
    ));
    assert_eq!(finished.state, State::Idle);
    assert_eq!(
        finished.wrapup,
        Some(Wrapup {
            started_ms: 1_799_999_920_000,
            total_messages: 70,
            done_messages: 70,
            runs_done: 2,
            ended: Some(Ended {
                how: How::Finished,
                at_ms: 1_799_999_990_000
            }),
        })
    );
    let stopped = read(fixture!(
        "mc-app-read-samples-v33/summarizer-wrapup-stopped.json"
    ));
    assert_eq!(
        stopped.wrapup.and_then(|wrapup| wrapup.ended),
        Some(Ended {
            how: How::Stopped(Some(StopReason::HistoryChanged)),
            at_ms: 1_799_999_990_000
        })
    );
}

/// Magic Context's own recordings of a chat whose summaries no model may
/// write: paused after its run, waiting to ask again, and with a model again.
/// When only the reason changed, the watch names the chat as for any change.
#[test]
fn the_recorded_reason_reads_beside_a_pause_and_a_wait_and_goes_with_them() {
    let paused = read(fixture!(
        "mc-app-read-summarizer-cause-v2-pretag/paused.session-data.reply.json"
    ));
    let waiting = read(fixture!(
        "mc-app-read-summarizer-cause-v2-pretag/waiting.session-data.reply.json"
    ));
    assert!(matches!(paused.state, State::Paused { until_ms: Some(_) }));
    assert!(matches!(
        waiting.state,
        State::Waiting {
            on: WaitOn::Capacity,
            until_ms: Some(_)
        }
    ));
    for summarizer in [&paused, &waiting] {
        let Some(Cause::NoModel {
            message: Some(message),
        }) = &summarizer.cause
        else {
            panic!("a reason with its sentence: {summarizer:?}")
        };
        assert!(message.starts_with("The pay-per-use key for"), "{message}");
    }
    let cleared = read(fixture!(
        "mc-app-read-summarizer-cause-v2-pretag/cleared.session-data.reply.json"
    ));
    assert_eq!((cleared.state, cleared.cause), (State::Idle, None));

    let sample: Value = serde_json::from_str(fixture!(
        "mc-app-read-summarizer-cause-v2-pretag/changed.watch.update.json"
    ))
    .unwrap();
    let notice = serde_json::to_vec(&sample["response"]).unwrap();
    let WatchChange::Changes(watched) = watch_notice(&notice).unwrap().change else {
        panic!("a change of one chat")
    };
    assert_eq!(watched.sessions.len(), 1);
}

#[test]
fn summarizer_cause_is_optional_and_never_takes_the_row_with_it() {
    let decode = |cause| {
        let body = serde_json::json!({"row":{"summarizer":{
            "state":"paused", "until_ms":1_798_197_480_000_i64,
            "unsummarized_messages":36, "cause":cause
        }}});
        let read = summarizer(&serde_json::to_vec(&body).unwrap()).unwrap();
        assert_eq!(
            read.state,
            State::Paused {
                until_ms: Some(1_798_197_480_000)
            }
        );
        assert_eq!(read.unsummarized_messages, Some(36));
        read.cause
    };
    use serde_json::json;
    assert_eq!(
        decode(json!({"code":"no_model", "message":"Choose a model."})),
        Some(Cause::NoModel {
            message: Some("Choose a model.".into())
        })
    );
    for cause in [
        json!({"code":"no_model"}),
        json!({"code":"no_model", "message":"a\nb"}),
        json!({"code":"no_model", "message":"é".repeat(301)}),
    ] {
        assert_eq!(decode(cause), Some(Cause::NoModel { message: None }));
    }
    for cause in [
        json!({"code":"unknown"}),
        json!({"code":"no_model", "message":7}),
        json!(["no_model"]),
        json!(null),
    ] {
        assert_eq!(decode(cause), None);
    }
}

/// The samples v33 adds: waits kept while a run's retry timer is stopped, a
/// run picked up again after Magic Context restarted, pauses whose retry
/// window or time has gone, and a run stopped because the chat lost its
/// summarizer.
#[test]
fn the_v33_samples_read_their_waits_pauses_and_stops() {
    let run = Some((40, 70, 2, None));
    let of = |summarizer: &Summarizer| {
        summarizer
            .wrapup
            .as_ref()
            .map(|w| (w.done_messages, w.total_messages, w.runs_done, w.ended))
    };
    let account = read(fixture!(
        "mc-app-read-samples-v33/summarizer-waiting-account-stopped-wrapup.json"
    ));
    assert_eq!(
        account.state,
        State::Waiting {
            on: WaitOn::Account,
            until_ms: Some(1_800_000_060_000)
        }
    );
    assert_eq!(of(&account), run);
    let person = read(fixture!(
        "mc-app-read-samples-v33/summarizer-waiting-person-stopped-wrapup.json"
    ));
    let signing_in = State::Waiting {
        on: WaitOn::Person,
        until_ms: None,
    };
    assert_eq!((person.state, of(&person)), (signing_in, run));
    let floor = read(fixture!(
        "mc-app-read-samples-v33/summarizer-waiting-person-after-retry-floor.json"
    ));
    assert_eq!((floor.state, of(&floor)), (signing_in, None));
    for paused in [
        fixture!("mc-app-read-samples-v33/summarizer-wrapup-paused-after-retry-time.json"),
        fixture!("mc-app-read-samples-v33/summarizer-wrapup-paused-after-retry-window.json"),
    ] {
        let paused = read(paused);
        assert_eq!(
            (paused.state, of(&paused)),
            (State::Paused { until_ms: None }, run)
        );
    }
    // Picked up again after a restart, a run starts from what is still to
    // summarize, with nothing done yet.
    let recovered = read(fixture!(
        "mc-app-read-samples-v33/summarizer-wrapup-recovered.json"
    ));
    assert_eq!(
        (recovered.state, of(&recovered)),
        (State::Paused { until_ms: None }, Some((0, 30, 0, None)))
    );
    let off = read(fixture!(
        "mc-app-read-samples-v33/summarizer-wrapup-stopped-summarizer-off.json"
    ));
    assert_eq!(
        off.wrapup.and_then(|wrapup| wrapup.ended),
        Some(Ended {
            how: How::Stopped(Some(StopReason::SummarizerOff)),
            at_ms: 1_799_999_990_000
        })
    );
}

/// The watch's notice names only the chat, never the section that changed.
#[test]
fn the_watch_notice_for_a_summarizer_change_names_only_the_chat() {
    let sample: Value = serde_json::from_str(fixture!(
        "mc-app-read-samples-v33/watch-summarizer-change.json"
    ))
    .unwrap();
    // The sample pins the notice bare; a live one comes wrapped like every
    // other Magic Context notice.
    let body = serde_json::to_vec(&json!({"result": sample["response"]})).unwrap();
    let WatchChange::Changes(watched) = watch_notice(&body).unwrap().change else {
        panic!("a change notice");
    };
    assert_eq!(watched.sessions.len(), 1);
    assert_eq!(watched.sessions[0].session, "s");
    assert_eq!(watched.sessions[0].runner, "thalamus-harness");
}

#[test]
fn words_newer_than_this_app_never_fail_the_read() {
    let newer = served(json!({"state": "resting", "unsummarized_messages": 4})).unwrap();
    assert_eq!(newer.state, State::Other);
    assert_eq!(newer.unsummarized_messages, Some(4));

    let wait = served(json!({"state": "waiting", "on": "weather", "until_ms": 5})).unwrap();
    assert_eq!(
        wait.state,
        State::Waiting {
            on: WaitOn::Other,
            until_ms: Some(5)
        }
    );
    let bare_wait = served(json!({"state": "waiting"})).unwrap();
    assert_eq!(
        bare_wait.state,
        State::Waiting {
            on: WaitOn::Other,
            until_ms: None
        }
    );

    let run = |ended: &str, reason: Option<&str>| {
        let mut wrapup = json!({
            "started_ms": 1, "total_messages": 9, "done_messages": 3, "runs_done": 1,
            "ended": ended, "ended_ms": 7,
        });
        if let Some(reason) = reason {
            wrapup["reason"] = json!(reason);
        }
        served(json!({"state": "idle", "wrapup": wrapup}))
            .unwrap()
            .wrapup
            .unwrap()
            .ended
            .unwrap()
            .how
    };
    assert_eq!(run("stopped", Some("cosmic_rays")), How::Stopped(None));
    assert_eq!(run("stopped", None), How::Stopped(None));
    assert_eq!(
        run("abandoned", Some("history_changed")),
        How::Stopped(None)
    );
    assert_eq!(run("finished", None), How::Finished);
}

/// A run this app can't read is left out on its own: the summarizer's state
/// is still right without it.
#[test]
fn an_unreadable_run_is_dropped_and_the_state_kept() {
    let missing_total = served(json!({
        "state": "running",
        "wrapup": {"started_ms": 1, "done_messages": 3, "runs_done": 1},
    }))
    .unwrap();
    assert_eq!(
        (missing_total.state, missing_total.wrapup),
        (State::Running, None)
    );
    let no_end_time = served(json!({
        "state": "idle",
        "wrapup": {"started_ms": 1, "total_messages": 9, "done_messages": 9,
                   "runs_done": 2, "ended": "finished"},
    }))
    .unwrap();
    assert_eq!(no_end_time.wrapup, None);
    // A section with no state at all is not a summarizer.
    assert!(served(json!({"unsummarized_messages": 3})).is_err());
}
