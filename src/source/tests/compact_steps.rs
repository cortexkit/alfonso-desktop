use super::*;
use crate::source::step_feed::{self, Detail, Selection, Wanted};
use std::time::Instant;

const SUMMARY: &str = "usage.steps.summary";
const READ: &str = "usage.steps.read";
const WATCH: &str = "usage.steps.subscribe";
const HOSTS: &str = "usage.steps.hosts";

fn fixture() -> Vec<Value> {
    serde_json::from_str(include_str!(
        "../../../fixtures/usage-steps-summary-v1/cases.json"
    ))
    .unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn full(case: &Value) -> Value {
    let result = &case["reply"]["result"];
    let mut rows = Vec::new();
    for session in result["sessions"].as_array().unwrap() {
        for step in session["steps"].as_array().unwrap() {
            let mut row = step.clone();
            row["session"] = session["session"].clone();
            row["cursor"] = json!(format!("c{}", row["order"]));
            row["prompt_dropped"] = json!(false);
            rows.push(row);
        }
    }
    json!({"result":{"through":result["through"],"next":null,"rows":rows}})
}

struct Replay {
    live: Live,
    data: Data,
    files: Shown<crate::chat::files::Files>,
    recorder: Arc<reach::fake::Recorder>,
    selection: Selection,
    detail: Detail,
    _watch: mpsc::UnboundedSender<Vec<u8>>,
}

impl Replay {
    fn new(selection: Selection) -> Self {
        let live = Live::for_avatar_benchmark(Arc::new(|| {}));
        let recorder = reach::fake::Recorder::new();
        live.stand_in_here(recorder.conn("local"));
        let watch = recorder.live_events(WATCH);
        Self {
            live,
            recorder,
            selection,
            detail: Detail::default(),
            data: Data::new(Link::Connecting),
            files: Shown::default(),
            _watch: watch,
        }
    }

    fn offer(&mut self, compact: bool, epoch: u64) {
        self.offer_version(compact.then_some(steps::current::Version::V1), epoch);
    }

    fn offer_version(&mut self, version: Option<steps::current::Version>, epoch: u64) {
        self.data.step_feed.offer = Some((epoch, version));
        self.poll();
    }

    fn poll(&mut self) {
        self.live.take(&mut self.data, &mut self.files);
        step_feed::local(
            &self.live,
            &mut self.data,
            Wanted {
                sessions: self.selection.clone(),
                legacy: true,
            },
            self.detail.clone(),
        );
    }

    fn calls(&self) -> Vec<reach::fake::Asked> {
        self.recorder
            .asked()
            .into_iter()
            .filter(|ask| ask.method == SUMMARY || ask.method == READ)
            .collect()
    }

    fn bars(&self) -> Vec<(String, Option<u64>, bool, bool)> {
        self.data
            .steps
            .summary
            .sessions
            .iter()
            .flat_map(|session| session.bars.iter())
            .map(|bar| {
                (
                    bar.step_ref().to_owned(),
                    bar.cached(),
                    bar.bust(),
                    bar.prompt_estimated(),
                )
            })
            .collect()
    }

    #[track_caller]
    fn until(&mut self, ready: impl Fn(&Self) -> bool, standing: Option<usize>) {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            self.poll();
            if let Some(count) = standing {
                assert_eq!(self.bars().len(), count);
            }
            if ready(self) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "cache steps never arrived: {:?}",
                self.calls()
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

#[test]
fn cache_steps_switch_both_ways_without_clearing_or_duplicating_bars() {
    let cases = fixture();
    for first in [true, false] {
        let mut replay = Replay::new(["current".into(), "quiet".into()].into());
        replay
            .recorder
            .reply(SUMMARY, bytes(&cases[0]["reply"]))
            .reply(READ, bytes(&full(&cases[0])));
        replay.offer(first, 1);
        replay.until(|r| r.bars().len() == 2, None);
        assert_eq!(replay.calls().len(), 1);
        assert_eq!(replay.calls()[0].method, if first { SUMMARY } else { READ });
        let original = replay.bars();
        let method = if first { READ } else { SUMMARY };
        let release = replay.recorder.pause_reply(method);
        replay.offer(!first, 1);
        replay.until(
            |r| r.calls().iter().any(|ask| ask.method == method),
            Some(2),
        );
        assert_eq!(replay.bars(), original);
        release.send(()).unwrap();
        replay.until(|r| r.data.steps.is_compact() != first, Some(2));
        assert_eq!(replay.bars(), original);
        assert_eq!(replay.calls().len(), 2);
    }
}

#[test]
fn cache_steps_refusal_uses_the_old_read_once_per_offer() {
    let cases = fixture();
    let mut replay = Replay::new(["current".into(), "quiet".into()].into());
    replay.recorder.refuse_when(
        SUMMARY,
        json!({}),
        br#"{"code":"unknown_operation","message":"not available"}"#,
    );
    replay.recorder.reply(READ, bytes(&full(&cases[0])));
    replay.offer(true, 1);
    replay.until(|r| r.bars().len() == 2, None);
    replay.offer(true, 1);
    assert_eq!(
        replay
            .calls()
            .iter()
            .map(|ask| ask.method.as_str())
            .collect::<Vec<_>>(),
        [SUMMARY, READ]
    );
    assert!(!replay.data.steps.is_compact());
}

#[test]
fn cache_steps_one_read_for_a_hundred_chats_and_full_rows_only_for_the_open_one() {
    let cases = fixture();
    let mut snapshot = cases[0]["reply"].clone();
    let chats: Selection = (0..100).map(|i| format!("chat-{i:03}")).collect();
    let exemplar = snapshot["result"]["sessions"][0].clone();
    let rows: Vec<_> = chats
        .iter()
        .map(|id| {
            let mut row = exemplar.clone();
            row["session"] = json!(id);
            let steps: Vec<_> = (0..50)
                .map(|i| {
                    let mut step = exemplar["steps"][1].clone();
                    step["step_ref"] = json!(format!("{id}-{i}"));
                    step["order"] = json!(i);
                    step
                })
                .collect();
            row["latest"]["order"] = json!(49);
            row["steps"] = json!(steps);
            row
        })
        .collect();
    snapshot["result"]["sessions"] = json!(rows);
    let mut replay = Replay::new(chats.clone());
    replay.recorder.reply(SUMMARY, bytes(&snapshot));
    replay.offer(true, 1);
    replay.until(|r| r.bars().len() == 5_000, None);
    let calls = replay.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].method, SUMMARY);
    assert_eq!(calls[0].params, json!({"sessions": chats}));

    snapshot["result"]["sessions"] = json!([snapshot["result"]["sessions"][0].clone()]);
    replay.recorder.reply_when(
        READ,
        json!({"harness":"pi","session":"chat-000"}),
        bytes(&full(&json!({"reply": snapshot}))),
    );
    replay.recorder.reply(
        HOSTS,
        bytes(&json!({"result":{"through":"c4","live":["pi"],"history":["pi"]}})),
    );
    let open = history::Session::for_chat("pi", "chat-000").unwrap();
    replay.detail.insert(open.session.clone(), (open, true));
    replay.until(|r| r.data.steps.scope("chat-000").is_some(), Some(5_000));
    let calls = replay.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].method, READ);
    assert_eq!(calls[1].params["session"], "chat-000");
    assert_eq!(calls[1].params["harness"], "pi");
    assert_eq!(
        replay
            .recorder
            .asked()
            .iter()
            .filter(|ask| ask.method == HOSTS)
            .count(),
        1
    );
}

#[test]
fn cache_steps_keep_a_watch_notice_that_arrives_during_the_first_summary() {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../fixtures/usage-steps-summary-v1/changes.json"
    ))
    .unwrap();
    let mut snapshot = rows[0]["reply"].clone();
    snapshot["result"]["through"] = json!("c4");
    snapshot["result"]["sessions"][0] = json!({"session":"before","steps":[]});
    let mut replay = Replay::new(["before".into(), "after".into()].into());
    replay.recorder.reply(SUMMARY, bytes(&snapshot));
    replay.recorder.reply_when(
        READ,
        rows[5]["request"]["params"].clone(),
        bytes(&rows[5]["reply"]),
    );
    let release = replay.recorder.pause_reply(SUMMARY);
    replay.offer(true, 1);
    replay.until(|r| !r.calls().is_empty(), Some(0));
    replay._watch.send(b"{}".to_vec()).unwrap();
    assert_eq!(
        replay.calls().len(),
        1,
        "the changes read must use the summary cursor"
    );
    release.send(()).unwrap();
    replay.until(|r| r.bars().len() == 1, None);
    assert_eq!(replay.bars()[0].0, "later");
    assert_eq!(replay.calls()[1].params, rows[5]["request"]["params"]);
}

#[test]
fn cache_steps_use_the_paired_computers_own_catalog() {
    let cases = fixture();
    let selection: Selection = ["current".into(), "quiet".into()].into();
    for paired_compact in [true, false] {
        let mut replay = Replay::new(selection.clone());
        replay
            .recorder
            .reply(SUMMARY, bytes(&cases[0]["reply"]))
            .reply(READ, bytes(&full(&cases[0])));
        replay.offer(!paired_compact, 1);
        let peer = reach::fake::Recorder::new();
        peer.offer_catalog(if paired_compact {
            vec![steps::current::paired_operation()]
        } else {
            Vec::new()
        });
        peer.reply(SUMMARY, bytes(&cases[0]["reply"]))
            .reply(READ, bytes(&full(&cases[0])));
        let _watch = peer.live_events(WATCH);
        let seen = Arc::new(std::sync::Mutex::new(steps::Steps::default()));
        let observe = seen.clone();
        let _chart = replay.live.chart(
            peer.conn("remote"),
            Wanted {
                sessions: selection.clone(),
                legacy: !paired_compact,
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
            |r| r.bars().len() == 2 && seen.lock().unwrap().summary.sessions.len() == 1,
            None,
        );
        assert_eq!(seen.lock().unwrap().is_compact(), paired_compact);
        assert_eq!(replay.data.steps.is_compact(), !paired_compact);
        let called: Vec<_> = peer
            .asked()
            .into_iter()
            .filter(|ask| ask.method == SUMMARY || ask.method == READ)
            .map(|ask| ask.method)
            .collect();
        assert_eq!(called, [if paired_compact { SUMMARY } else { READ }]);
        if paired_compact {
            let release = peer.pause_reply(READ);
            peer.offer_catalog(Vec::new());
            replay.until(|_| peer.asked().iter().any(|ask| ask.method == READ), None);
            assert_eq!(seen.lock().unwrap().len(), 2);
            release.send(()).unwrap();
            replay.until(|_| !seen.lock().unwrap().is_compact(), None);
            assert_eq!(seen.lock().unwrap().len(), 2);
        }
    }
}

#[test]
fn cache_steps_from_the_published_reply_draw_the_chat_strip() {
    let cases = fixture();
    let mut replay = Replay::new(["current".into(), "quiet".into()].into());
    replay.recorder.reply(SUMMARY, bytes(&cases[0]["reply"]));
    replay.offer(true, 1);
    replay.until(|r| r.bars().len() == 2, None);
    assert_draws(replay, false);
}

#[test]
fn cache_steps_from_two_harnesses_draw_once_in_both_the_pane_and_strip() {
    let mut cases = fixture();
    cases[0]["reply"]["result"]["sessions"][0]["steps"][0]["harness"] = json!("opencode");
    let mut replay = Replay::new(["current".into(), "quiet".into()].into());
    replay.recorder.reply(SUMMARY, bytes(&cases[0]["reply"]));
    let hosts: Vec<Value> = serde_json::from_str(include_str!(
        "../../../fixtures/usage-steps-hosts-v1/cases.json"
    ))
    .unwrap();
    replay.recorder.reply(HOSTS, bytes(&hosts[0]["reply"]));
    for harness in ["opencode", "pi"] {
        let mut reply = full(&cases[0]);
        reply["result"]["rows"]
            .as_array_mut()
            .unwrap()
            .retain(|row| row["harness"] == harness);
        replay.recorder.reply_when(
            READ,
            json!({"harness": harness,"session":"current"}),
            bytes(&reply),
        );
    }
    replay.offer(true, 1);
    replay.until(|r| r.bars().len() == 2, None);
    assert!(
        !replay
            .recorder
            .asked()
            .iter()
            .any(|ask| ask.method == HOSTS)
    );
    let home = history::Session::for_chat("pi", "current").unwrap();
    replay.detail.insert(home.session.clone(), (home, true));
    replay.until(|r| r.data.steps.scope("current").is_some(), Some(2));
    let scoped: Vec<_> = replay
        .data
        .steps
        .scope("current")
        .unwrap()
        .session("current")
        .next()
        .unwrap()
        .bars
        .iter()
        .map(|bar| bar.harness())
        .collect();
    assert_eq!(scoped, ["opencode", "pi"]);
    assert_eq!(
        replay
            .recorder
            .asked()
            .iter()
            .filter(|ask| ask.method == HOSTS)
            .count(),
        1
    );
    assert_draws(replay, true);
}

fn assert_draws(replay: Replay, full: bool) {
    use alfonso_core::views::{Component, Extent, Node, column};
    let mut rt = crate::screen_tests::window_of((1100., 700.));
    rt.update(move |s, _| {
        *s.data = pinned_fleet();
        let home = s
            .data
            .residences
            .rows
            .get_mut(SAM)
            .unwrap()
            .residence
            .as_mut()
            .unwrap();
        home.session = Some("current".into());
        home.harness = "pi".into();
        s.data.steps = replay.data.steps;
        *s.model = model(&s.data, 4_000_000_000_000);
        s.show_alone(SAM.into());
        s.set_shown_root(Node::Group {
            id: 1,
            agent: SAM.into(),
            root: Box::new(column(vec![
                (Node::pane(2, Component::Cache), Extent::Px(48.)),
                (
                    Node::pane(
                        3,
                        if full {
                            Component::Cache
                        } else {
                            Component::Chat
                        },
                    ),
                    Extent::Fr(1.),
                ),
            ])),
        });
    });
    crate::screen_tests::settle(&mut rt, 5);
    let turns = rt.state.model.turns(SAM);
    assert_eq!(
        turns
            .iter()
            .map(|turn| (turn.input, turn.cached))
            .collect::<Vec<_>>(),
        [(10, None), (90, Some(80))]
    );
    assert!(crate::screen_tests::rect_of(&rt, "cache-2-strip").is_some());
    for turn in turns {
        assert!(
            crate::screen_tests::rect_of(&rt, &format!("cache-2-plot-step-{}", turn.turn))
                .is_some()
        );
        if full {
            assert!(
                crate::screen_tests::rect_of(&rt, &format!("cache-3-bar-{}", turn.turn)).is_some()
            );
        }
    }
}

mod v2;
