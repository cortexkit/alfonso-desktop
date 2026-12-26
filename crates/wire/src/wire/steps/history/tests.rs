use serde_json::json;

use super::*;

macro_rules! vector {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/usage-cache-steps-v1/",
            $name
        ))
    };
}

#[test]
fn step_speed_cache_history_replays_the_same_levels_as_the_file_feed() {
    let feed = crate::wire::decode::<cortexkit_usage_steps::ReadReply>(fixture_bytes!(
        "usage-steps-service-tier-v1/03-file-feed.json"
    ))
    .unwrap();
    let body = fixture_bytes!("usage-steps-service-tier-v1/04-file-cache.json");
    let reply = decode(body).unwrap();
    let session = reply.session.clone();
    let bars = reply.bars(&session).unwrap();
    assert_eq!(bars.len(), 4);
    assert_eq!(bars.len(), feed.rows.len());
    for (bar, row) in bars.iter().zip(feed.rows) {
        assert_eq!(bar.step_ref(), row.step_ref);
        assert_eq!(
            bar.service_tiers().applied.as_deref(),
            row.service_tier_applied.as_deref()
        );
        assert_eq!(
            bar.service_tiers().served.as_deref(),
            row.service_tier_served.as_deref()
        );
    }
    assert_eq!(bars[0].service_tiers().applied.as_deref(), Some("flex"));

    let mut added: Value = serde_json::from_slice(body).unwrap();
    let row = &mut added["result"]["steps"][0];
    row["service_tier_applied"] = json!("future-tier");
    row["service_tier_served"] = json!("provider-special");
    let reply = decode(&serde_json::to_vec(&added).unwrap()).unwrap();
    let bars = reply.bars(&session).unwrap();
    assert_eq!(
        bars[0].service_tiers().applied.as_deref(),
        Some("future-tier")
    );
    assert_eq!(
        bars[0].service_tiers().served.as_deref(),
        Some("provider-special")
    );
}

#[test]
fn stored_cache_steps_decode_each_published_reply() {
    let streaming = decode(vector!("reply-streaming.json")).unwrap();
    assert_eq!(streaming.session.harness, "omp");
    assert_eq!(streaming.session.session, "ses_ck_phone_stream");
    assert_eq!(streaming.steps.len(), 3);
    assert!(!streaming.earlier_steps);
    let bust = &streaming.steps[2];
    assert_eq!(bust.verdict, Verdict::Bust);
    assert_eq!((bust.output, bust.reasoning), (Some(1400), Some(400)));

    let earlier = decode(vector!("reply-earlier-steps.json")).unwrap();
    assert!(earlier.earlier_steps);
    assert_eq!(earlier.steps.len(), 1);
    assert_eq!(earlier.steps[0].step_ref, bust.step_ref);
    assert_eq!(earlier.steps[0].retention, bust.retention);

    let undated = decode(vector!("reply-undated-steps.json")).unwrap();
    assert_eq!((undated.undated_steps, undated.steps.len()), (2, 1));

    let required = decode(vector!("reply-row-required-only.json")).unwrap();
    assert_eq!(required.steps.len(), 1);
    let missing = &required.steps[0];
    assert_eq!(missing.step_ref, "required-step-1");
    assert_eq!(
        (
            missing.input,
            missing.cache_read,
            missing.cache_write,
            missing.output
        ),
        (None, None, None, None)
    );

    let every = decode(vector!("reply-row-every-member.json")).unwrap();
    assert_eq!(every.steps.len(), 3);
    assert_eq!(every.steps[0].cache_write, Some(0));
    assert_eq!(every.steps[0].provider.as_deref(), Some("openai-codex"));
    assert_eq!(every.steps[0].model.as_deref(), Some("gpt-5.6-luna"));
    assert_eq!(every.steps[2].finish.as_deref(), Some("aborted"));
    assert!(every.steps[2].prompt_dropped);

    let codex = decode(vector!("reply-context-window.json")).unwrap();
    assert_eq!(codex.session.harness, "codex");
    assert_eq!(codex.steps.len(), 2);
    assert!(
        codex
            .steps
            .iter()
            .all(|row| row.context_limit.is_some() && row.finish.is_none())
    );
}

#[test]
fn stored_cache_steps_decode_each_published_refusal() {
    // A refusal is told in a plain sentence; its code goes to the log only.
    for body in [
        vector!("rejected/reply-zero-limit.json").as_slice(),
        vector!("rejected/reply-unknown-member.json").as_slice(),
        vector!("rejected/reply-unknown-harness.json").as_slice(),
    ] {
        let reason = decode(body).unwrap_err().into_words();
        assert!(reason.starts_with("Spending Tracker"), "{reason}");
        for code in ["invalid_request", "malformed", "unknown_harness", ": "] {
            assert!(!reason.contains(code), "{reason}");
        }
    }
}

#[test]
fn stored_cache_steps_skip_a_bad_row_without_losing_its_neighbours() {
    let mut reply: Value = serde_json::from_slice(vector!("reply-streaming.json")).unwrap();
    // The local client can hand a decoder the bare result rather than the frame.
    let mut bare = reply["result"].take();
    bare["steps"][1]["prompt"] = json!("not a count");
    let answer = decode(&serde_json::to_vec(&bare).unwrap()).unwrap();
    let refs: Vec<_> = answer
        .steps
        .iter()
        .map(|row| row.step_ref.as_str())
        .collect();
    assert_eq!(refs, ["stream-0", "stream-2"]);
}

/// A stopped and a completed replay share a step id. Estimates belong
/// to the counts in this reply, not to the id or to absent counters.
#[test]
fn stored_estimates_follow_the_counts_in_each_recorded_reply() {
    use crate::wire::steps::Count;

    let stopped = include_bytes!(
        "../../../../../../fixtures/usage-cache-steps-estimated-v1/reply-estimated.json"
    );
    let completed = include_bytes!(
        "../../../../../../fixtures/usage-cache-steps-estimated-v1/reply-reported.json"
    );
    let mut shared = Shared::default();
    for (body, input, output, estimated) in [
        (stopped.as_slice(), 7, 3, true),
        (completed.as_slice(), 3, 2, false),
    ] {
        let reply = decode(body).unwrap();
        assert_eq!(reply.steps.len(), 1);
        let row = reply.steps.into_iter().next().unwrap();
        let step = shared.stored_step(&reply.session, row, 0);
        assert_eq!(step.step_ref(), "msg_example_after_reply");
        assert_eq!((step.input(), step.output()), (Some(input), Some(output)));
        assert_eq!(step.estimated(Count::Input), estimated);
        assert_eq!(step.estimated(Count::Output), estimated);
        assert_eq!(step.estimated(Count::Prompt), estimated);
        assert_eq!((step.cache_read(), step.reasoning()), (None, None));
        assert!(!step.estimated(Count::CacheRead));
        assert!(!step.estimated(Count::Reasoning));
    }
}

/// Older history has no estimate flags. Unknown counter names and flags
/// on missing counts must not mark any present count as estimated.
#[test]
fn stored_steps_keep_estimate_marks_and_older_history_has_none() {
    use crate::wire::steps::Count;

    let older = decode(vector!("reply-row-every-member.json")).unwrap();
    assert!(older.steps.iter().all(|row| row.estimated.is_none()));
    let mut shared = Shared::default();
    let session = older.session.clone();
    for (at, row) in older.steps.into_iter().enumerate() {
        let step = shared.stored_step(&session, row, at as u64);
        assert!(!step.estimated(Count::Prompt) && !step.estimated(Count::Output));
        assert!(!step.estimated(Count::Reasoning) && !step.estimated(Count::Input));
    }

    let mut reply: Value = serde_json::from_slice(vector!("reply-row-every-member.json")).unwrap();
    let rows = &mut reply["result"]["steps"];
    // A stopped step with estimated output and reasoning, and a name this
    // app doesn't know.
    rows[0]["estimated"] = json!(["output", "reasoning", "a_future_counter"]);
    rows[1]["estimated"] = json!([]);
    // A crash with estimated input and no output count. Stored history has
    // no split cache writes, so their marks mark nothing.
    rows[2]["estimated"] = json!(["input", "output", "cache_write_1h"]);
    rows[2].as_object_mut().unwrap().remove("output");
    let newer = decode(&serde_json::to_vec(&reply).unwrap()).unwrap();
    assert_eq!(newer.steps.len(), 3, "every marked row decodes");
    assert_eq!(
        newer.steps[0].estimated.as_deref(),
        Some(
            ["output", "reasoning", "a_future_counter"]
                .map(str::to_owned)
                .as_slice()
        )
    );
    let steps: Vec<_> = newer
        .steps
        .into_iter()
        .enumerate()
        .map(|(at, row)| shared.stored_step(&newer.session, row, at as u64))
        .collect();
    let marks = |at: usize| {
        [
            Count::Prompt,
            Count::Input,
            Count::CacheWrite1h,
            Count::Output,
            Count::Reasoning,
        ]
        .map(|count| steps[at].estimated(count))
    };
    assert_eq!(marks(0), [false, false, false, true, true]);
    assert_eq!(marks(1), [false; 5]);
    assert_eq!(marks(2), [true, true, false, false, false]);
    assert_eq!(steps[2].output(), None);
}

fn home(harness: &str) -> residence::Session {
    residence::Session {
        harness: harness.into(),
        session: Some("ses_home".into()),
        state: "active".into(),
    }
}

#[test]
fn stored_cache_steps_use_astrocyte_harness_names() {
    let runner = Session::for_home(&home("broca")).unwrap();
    assert_eq!(runner.harness, "broca", "Model Runner's own name");
    assert!(Session::for_home(&home("a-harness-nobody-stores")).is_none());
    let session = Session::for_home(&home("opencode2")).unwrap();
    let read = History::default().begin("agent".into(), session).unwrap();
    let (_, _, bytes) = read.request();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        json!({
            "method": "usage.cache.steps",
            "params": {"harness": "opencode", "session": "ses_home", "limit": 1000}
        })
    );
}

/// Made-up replies: `steps` by cursor, each a request of ten seconds after
/// the one before, all in runs of three.
fn page(harness: &str, cursors: std::ops::Range<i64>, earlier: bool) -> Vec<u8> {
    let steps: Vec<_> = cursors
        .map(|cursor| {
            json!({
                "cursor": cursor, "step_ref": format!("step-{cursor}"),
                "run_id": format!("run-{}", cursor / 3),
                "occurred_at_ms": 1_790_000_000_000_i64 + cursor * 10_000,
                "prompt": 1_000 + cursor, "cache_read": 900, "verdict": "stable",
                "prompt_dropped": false, "retention": null
            })
        })
        .collect();
    let body = json!({"result": {
        "harness": harness, "session": "ses_home",
        "earlier_steps": earlier, "undated_steps": 0, "steps": steps
    }});
    serde_json::to_vec(&body).unwrap()
}

fn refusal(code: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"error": {"code": code, "message": "no"}})).unwrap()
}

/// What `read` asks for, besides whose steps.
fn asked(read: &Read) -> Value {
    let (_, _, body) = read.request();
    let mut params = serde_json::from_slice::<Value>(&body).unwrap()["params"].take();
    let params = params.as_object_mut().unwrap();
    params.remove("harness");
    params.remove("session");
    json!(params)
}

fn cursors(bars: &[Bar]) -> Vec<u64> {
    bars.iter().map(|bar| bar.order).collect()
}

fn opened(history: &mut History, harness: &str, body: &[u8]) -> Session {
    let session = Session::for_home(&home(harness)).unwrap();
    let read = history.begin("agent".into(), session.clone()).unwrap();
    assert_eq!(asked(&read), json!({"limit": 1000}));
    assert!(history.finish(read, decode(body)));
    session
}

#[test]
fn older_steps_are_read_a_page_at_a_time_back_to_the_first() {
    let mut history = History::default();
    opened(&mut history, "pi", &page("pi", 300..305, true));
    let read = history.begin_older("agent").unwrap();
    assert_eq!(asked(&read), json!({"limit": 200, "before_cursor": 300}));
    assert_eq!(history.held("agent").unwrap().edge(), Edge::Reading);
    assert!(history.begin_older("agent").is_none(), "one at a time");
    history.finish(read, decode(&page("pi", 100..300, true)));

    let read = history.begin_older("agent").unwrap();
    assert_eq!(asked(&read)["before_cursor"], 100);
    // A page that can't be read is asked for again only when told to.
    history.finish(read, decode(&refusal("unavailable")));
    assert_eq!(history.held("agent").unwrap().edge(), Edge::Failed);
    assert!(history.begin_older("agent").is_none());
    assert!(history.retry_older("agent"));
    let read = history.begin_older("agent").unwrap();
    assert_eq!(asked(&read)["before_cursor"], 100);
    // The steps already held in an answer aren't taken twice.
    history.finish(read, decode(&page("pi", 95..103, false)));

    let loaded = history.held("agent").unwrap();
    assert_eq!(loaded.edge(), Edge::First);
    assert_eq!(cursors(loaded.older()), (95..300).collect::<Vec<_>>());
    assert_eq!(cursors(loaded.newest()), (300..305).collect::<Vec<_>>());
    assert!(history.begin_older("agent").is_none());

    // The older ones go once the Alfonso is shown nowhere, and can be read
    // again; the newest stay.
    assert!(history.release_older(|_| false));
    assert!(!history.release_older(|_| false));
    assert!(history.held("agent").unwrap().older().is_empty());
    let read = history.begin_older("agent").unwrap();
    assert_eq!(asked(&read)["before_cursor"], 300);
}

macro_rules! recorded {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/usage-cache-steps-history-v1/",
            $name
        ))
        .as_slice()
    };
}

/// Spending Tracker's recorded pages of two chats, joined back to their start.
#[test]
fn the_recorded_pages_join_back_to_the_start_of_each_chat() {
    let refs = |bars: &[Bar]| -> Vec<String> {
        bars.iter().map(|bar| bar.step_ref().to_owned()).collect()
    };
    let open = |body: &[u8]| {
        let mut history = History::default();
        let session = decode(body).unwrap().session;
        let read = history.begin("agent".into(), session).unwrap();
        assert!(history.finish(read, decode(body)));
        history
    };
    let mut history = open(recorded!("reply-model-runner-1-newest.json"));
    let sent: Value = serde_json::from_slice(recorded!("request-before-cursor.json")).unwrap();
    let read = history.begin_older("agent").unwrap();
    let (_, _, body) = read.request();
    let mut asked_for: Value = serde_json::from_slice(&body).unwrap();
    // The recording asks for pages of two, so that three steps make two.
    asked_for["params"]["limit"] = sent["params"]["limit"].clone();
    assert_eq!(asked_for, sent);
    history.finish(read, decode(recorded!("reply-model-runner-2-middle.json")));
    let read = history.begin_older("agent").unwrap();
    assert_eq!(asked(&read)["before_cursor"], 4);
    history.finish(read, decode(recorded!("reply-model-runner-3-oldest.json")));
    let loaded = history.held("agent").unwrap();
    assert_eq!(loaded.edge(), Edge::First);
    // The third attempt failed before it had any counts to show.
    assert_eq!(refs(loaded.older()), ["att-1", "att-2", "att-4"]);
    assert_eq!(loaded.newest()[0].step_ref(), "att-5");

    // Two steps of one time: the older one is the one stored first.
    let mut history = open(recorded!("reply-omp-1-newest.json"));
    let read = history.begin_older("agent").unwrap();
    assert_eq!(asked(&read)["before_cursor"], 11);
    history.finish(read, decode(recorded!("reply-omp-2-oldest.json")));
    let loaded = history.held("agent").unwrap();
    assert_eq!(loaded.edge(), Edge::First);
    assert_eq!(refs(loaded.older()), ["omp-1"]);
    assert_eq!(refs(loaded.newest()), ["omp-2", "omp-3"]);

    for refused in [
        recorded!("rejected/reply-unknown-cursor.json"),
        recorded!("rejected/reply-cursor-of-another-chat.json"),
        recorded!("rejected/reply-cursor-of-an-undated-step.json"),
        recorded!("rejected/reply-both-cursors.json"),
    ] {
        assert!(matches!(decode(refused), Err(Refusal::Failed(_))));
    }
}

/// Spending Tracker can find older steps of a chat later, in a file it reads
/// for the first time. Their cursors are then the highest, and their time
/// still says where they stand.
#[test]
fn a_step_stored_late_stands_where_its_time_puts_it() {
    let moved = |body: Vec<u8>, seconds: &[(i64, i64)]| {
        let mut body: Value = serde_json::from_slice(&body).unwrap();
        let steps = body["result"]["steps"].as_array_mut().unwrap();
        for step in steps.iter_mut() {
            let cursor = step["cursor"].as_i64().unwrap();
            let (_, at) = seconds.iter().find(|(one, _)| *one == cursor).unwrap();
            step["occurred_at_ms"] = json!(1_790_000_000_000_i64 + at * 1_000);
        }
        steps.sort_by_key(|step| step["occurred_at_ms"].as_i64());
        serde_json::to_vec(&body).unwrap()
    };
    let mut history = History::default();
    let newest = moved(page("pi", 10..13, true), &[(12, 30), (10, 40), (11, 50)]);
    opened(&mut history, "pi", &newest);
    let read = history.begin_older("agent").unwrap();
    assert_eq!(asked(&read)["before_cursor"], 12, "the oldest by its time");
    let before = moved(page("pi", 13..16, false), &[(13, 10), (14, 20), (15, 25)]);
    history.finish(read, decode(&before));
    let loaded = history.held("agent").unwrap();
    assert_eq!(cursors(loaded.older()), [13, 14, 15]);
    assert_eq!(loaded.edge(), Edge::First);
    assert!(history.release_older(|_| false));
    let read = history.begin_older("agent").unwrap();
    assert_eq!(asked(&read)["before_cursor"], 12);
}

#[test]
fn a_page_that_goes_no_further_back_is_not_asked_for_without_end() {
    let mut history = History::default();
    opened(&mut history, "pi", &page("pi", 300..305, true));
    let read = history.begin_older("agent").unwrap();
    history.finish(read, decode(&page("pi", 300..305, true)));
    assert_eq!(history.held("agent").unwrap().edge(), Edge::Failed);
    assert!(history.held("agent").unwrap().older().is_empty());
}

/// An older Spending Tracker refuses the member it doesn't know, and Model
/// Runner's name. Neither is asked again until the connection is new.
#[test]
fn an_older_spending_tracker_is_asked_again_only_over_a_new_connection() {
    let mut history = History::default();
    let session = opened(&mut history, "pi", &page("pi", 300..305, true));
    let read = history.begin_older("agent").unwrap();
    history.finish(read, decode(&refusal("malformed")));
    assert_eq!(history.held("agent").unwrap().edge(), Edge::Unsupported);
    assert!(!history.older_due("agent") && !history.due("agent"));
    history.connection_changed(false);
    assert!(!history.older_due("agent") && !history.due("agent"));
    history.connection_changed(true);
    // What was read stays while the newest steps are read again.
    assert_eq!(history.held("agent").unwrap().newest().len(), 5);
    assert!(history.due("agent") && !history.older_due("agent"));
    let read = history.begin("agent".into(), session).unwrap();
    history.finish(read, decode(&page("pi", 302..307, true)));
    assert!(history.older_due("agent"));

    let mut history = History::default();
    let session = opened(&mut history, "broca", &refusal("unknown_harness"));
    assert!(matches!(
        history.of("agent", &session),
        Some(State::Unsupported)
    ));
    assert!(!history.due("agent"));
    history.connection_changed(false);
    history.connection_changed(true);
    assert!(history.due("agent"));
    // The pane goes on saying so until the new answer.
    let again = history.begin("agent".into(), session.clone()).unwrap();
    assert!(matches!(
        history.of("agent", &session),
        Some(State::Unsupported)
    ));
    history.finish(again, decode(&refusal("unknown_harness")));
    assert!(!history.due("agent"));
    // Any other harness's refusal is told, as before.
    let mut history = History::default();
    let session = opened(&mut history, "pi", &refusal("unknown_harness"));
    assert!(matches!(
        history.of("agent", &session),
        Some(State::Failed(_))
    ));
}

/// Spending Tracker was away for the first read. Asked again, it is read as
/// if nothing had happened; its reason stays to be shown until then.
#[test]
fn a_first_read_that_failed_is_read_when_it_is_asked_again() {
    let mut history = History::default();
    let session = opened(&mut history, "pi", &refusal("store_busy"));
    assert!(history.failed("agent") && !history.due("agent"));
    history.ask_again("agent");
    assert!(history.due("agent") && history.failed("agent"));
    let read = history.begin("agent".into(), session.clone()).unwrap();
    assert!(!history.due("agent"), "one at a time");
    assert!(history.finish(read, decode(&page("pi", 300..305, true))));
    assert_eq!(history.held("agent").unwrap().newest().len(), 5);
    assert!(!history.failed("agent"));
    history.ask_again("agent");
    assert!(!history.due("agent"), "what was read isn't asked for again");
}

#[test]
fn a_new_connection_keeps_the_older_steps_that_still_join_the_newest() {
    let read_again = |newest: std::ops::Range<i64>| {
        let mut history = History::default();
        let session = opened(&mut history, "pi", &page("pi", 300..305, true));
        let read = history.begin_older("agent").unwrap();
        history.finish(read, decode(&page("pi", 100..300, true)));
        let lost = history.begin_older("agent").unwrap();
        history.connection_changed(false);
        history.connection_changed(true);
        assert!(!history.finish(lost, decode(&page("pi", 90..100, true))));
        let read = history.begin("agent".into(), session).unwrap();
        history.finish(read, decode(&page("pi", newest, true)));
        history
    };
    let mut joined = read_again(303..310);
    let loaded = joined.held("agent").unwrap();
    assert_eq!(cursors(loaded.older()), (100..303).collect::<Vec<_>>());
    assert_eq!(cursors(loaded.newest()), (303..310).collect::<Vec<_>>());
    let read = joined.begin_older("agent").unwrap();
    assert_eq!(asked(&read)["before_cursor"], 100);
    // So many came meanwhile that some are missing in between.
    let mut apart = read_again(400..405);
    assert!(apart.held("agent").unwrap().older().is_empty());
    let read = apart.begin_older("agent").unwrap();
    assert_eq!(asked(&read)["before_cursor"], 400);
}

/// The paired computer an Alfonso is read from can get another link while
/// this app's own connection stands. Its steps stay until the answer.
#[test]
fn another_link_reads_one_alfonsos_steps_again_and_keeps_them_until_then() {
    let mut history = History::default();
    let session = opened(&mut history, "pi", &page("pi", 300..305, true));
    let lost = history.begin_older("agent").unwrap();
    assert!(!history.due("agent"));
    assert!(history.read_over("agent"));
    assert!(!history.finish(lost, decode(&page("pi", 100..300, true))));
    let held = |history: &History| cursors(history.held("agent").unwrap().newest());
    assert_eq!(held(&history), (300..305).collect::<Vec<_>>());
    let read = history.begin("agent".into(), session.clone()).unwrap();
    assert_eq!(held(&history), (300..305).collect::<Vec<_>>());
    history.finish(read, decode(&page("pi", 301..306, true)));
    assert_eq!(held(&history), (301..306).collect::<Vec<_>>());

    // So does why there are none.
    let mut refused = History::default();
    let home = opened(&mut refused, "pi", &refusal("unavailable"));
    refused.read_over("agent");
    assert!(refused.due("agent"));
    assert!(matches!(refused.of("agent", &home), Some(State::Failed(_))));
    refused.connection_changed(false);
    refused.connection_changed(true);
    assert!(matches!(refused.of("agent", &home), Some(State::Failed(_))));

    // A first read that went with the old link leaves nothing behind.
    let first = history.begin("another".into(), session).unwrap();
    assert!(history.read_over("another"));
    assert!(!history.finish(first, decode(&page("pi", 300..305, true))));
    assert!(history.due("another"));
}
