use super::*;
use steps::current::Version;

const CHAT: &str = "ses_synthetic_levels";
const HISTORY: &str = "usage.cache.steps";

mod window;

fn summary() -> Value {
    serde_json::from_str(include_str!(
        "../../../../fixtures/usage-steps-summary-v2-preview/summary.json"
    ))
    .unwrap()
}

fn changes() -> Value {
    serde_json::from_str(include_str!(
        "../../../../fixtures/usage-steps-summary-v2-preview/changes.json"
    ))
    .unwrap()
}

fn history() -> [Value; 2] {
    [
        include_str!("../../../../fixtures/usage-steps-summary-v2-preview/history.json"),
        include_str!("../../../../fixtures/usage-steps-summary-v2-preview/history-older.json"),
    ]
    .map(|json| serde_json::from_str(json).unwrap())
}

#[test]
fn cache_steps_v2_keeps_the_chart_during_upgrades_and_downgrades() {
    let start = summary();
    let full = full(&start);
    for order in [
        [None, Some(Version::V1), Some(Version::V2)],
        [Some(Version::V2), Some(Version::V1), None],
        [Some(Version::V1), Some(Version::V2), None],
        [None, Some(Version::V2), Some(Version::V1)],
    ] {
        let mut replay = Replay::new([CHAT.to_owned()].into());
        replay
            .recorder
            .reply(SUMMARY, bytes(&start["reply"]))
            .reply(READ, bytes(&full));
        for (i, format) in order.into_iter().enumerate() {
            let method = if format.is_some() { SUMMARY } else { READ };
            let release = replay.recorder.pause_reply(method);
            replay.offer_version(format, i as u64 + 1);
            replay.until(
                |replay| replay.calls().len() > i,
                Some(if i == 0 { 0 } else { 7 }),
            );
            let calls = replay.calls();
            assert_eq!(calls[i].method, method);
            assert_eq!(
                calls[i].params["version"],
                if format == Some(Version::V2) {
                    json!(2)
                } else {
                    Value::Null
                }
            );
            release.send(()).unwrap();
            replay.until(
                |replay| replay.bars().len() == 7 && replay.data.steps.chart_version() == format,
                None,
            );
        }
    }
}

#[test]
fn cache_steps_v2_refusals_never_restart_the_refused_strategy() {
    let start = summary();
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../fixtures/usage-steps-summary-v2-preview/refusals.json"
    ))
    .unwrap();
    for case in &cases[..7] {
        let mut replay = Replay::new([CHAT.to_owned()].into());
        let method = case["request"]["method"].as_str().unwrap();
        let error = bytes(&case["reply"]["error"]);
        if method == SUMMARY {
            replay
                .recorder
                .refuse_when(SUMMARY, json!({"version":2}), &error);
        } else {
            replay.recorder.reply(SUMMARY, bytes(&start["reply"]));
            replay
                .recorder
                .refuse_when(READ, json!({"view":"changes"}), &error);
        }
        replay
            .recorder
            .reply_when(READ, json!({}), bytes(&full(&start)));
        replay.offer_version(Some(Version::V2), 1);
        if method == READ {
            replay.until(
                |replay| replay.data.steps.chart_version() == Some(Version::V2),
                None,
            );
            replay._watch.send(b"{}".to_vec()).unwrap();
        }
        replay.until(
            |replay| replay.bars().len() == 7 && !replay.data.steps.is_compact(),
            None,
        );
        let expected = if method == SUMMARY {
            vec![SUMMARY, READ]
        } else {
            vec![SUMMARY, READ, READ]
        };
        assert_eq!(
            replay
                .calls()
                .iter()
                .map(|ask| ask.method.as_str())
                .collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn cache_steps_v2_selects_the_capability_of_the_paired_computer() {
    let start = summary();
    for (local, peer_version) in [(Version::V1, Version::V2), (Version::V2, Version::V1)] {
        let selection = Selection::from([CHAT.to_owned()]);
        let mut replay = Replay::new(selection.clone());
        replay.recorder.reply(SUMMARY, bytes(&start["reply"]));
        replay.offer_version(Some(local), 1);
        let peer = reach::fake::Recorder::new();
        let op = steps::current::paired_operation();
        peer.offer_catalog_with_provides(vec![op], vec![(op.module, peer_version.capability())]);
        peer.reply(SUMMARY, bytes(&start["reply"]));
        let _watch = peer.live_events(WATCH);
        let seen = Arc::new(std::sync::Mutex::new(steps::Steps::default()));
        let observe = seen.clone();
        let _chart = replay.live.chart(
            peer.conn("remote"),
            Wanted {
                sessions: selection,
                legacy: false,
            },
            step_feed::Offer::Paired {
                link: peer.link(),
                chart_held: false,
            },
            move |_, _, event| {
                observe.lock().unwrap().apply(event);
            },
        );
        replay.until(
            |r| r.bars().len() == 7 && seen.lock().unwrap().len() == 7,
            None,
        );
        assert_eq!(seen.lock().unwrap().chart_version(), Some(peer_version));
        assert_eq!(replay.data.steps.chart_version(), Some(local));
        let called = peer
            .asked()
            .into_iter()
            .find(|ask| ask.method == SUMMARY)
            .unwrap();
        assert_eq!(
            called.params["version"],
            if peer_version == Version::V2 {
                json!(2)
            } else {
                Value::Null
            }
        );
    }
}
