use super::*;
use crate::screen_tests::{click, rect_of, window_of};
use crate::state::App;
use alfonso_core::views::Component;
use rune::{Runtime, WheelEvent};

const NOW: i64 = 4_000_000_000_050;
type DrawnNode = (Option<String>, Option<String>, [f32; 4]);

struct Window {
    rt: Runtime<App>,
    recorder: Arc<reach::fake::Recorder>,
    watch: mpsc::UnboundedSender<Vec<u8>>,
}

impl Window {
    fn new(
        version: Option<Version>,
        startup: &Value,
        listen: impl FnOnce(&reach::fake::Recorder),
    ) -> Self {
        let live = Live::for_avatar_benchmark(Arc::new(|| {}));
        let recorder = reach::fake::Recorder::new();
        live.stand_in_here(recorder.conn("local"));
        let watch = recorder.live_events(WATCH);
        let host = json!({"result":{"through":"c8","live":["pi"],"history":["pi"]}});
        recorder.reply(HOSTS, bytes(&host));
        if version.is_some() {
            recorder.reply(SUMMARY, bytes(&startup["reply"]));
        } else {
            recorder.reply_when(
                READ,
                json!({"after": startup["reply"]["result"]["through"]}),
                bytes(&full_current(startup)),
            );
            recorder.reply(READ, bytes(&full_current(startup)));
        }
        listen(&recorder);
        let mut rt = window_of((1300., 850.));
        rt.update(move |s, _| {
            *s.data = pinned_fleet();
            *s.data.link = Link::Connected {
                modules: 1,
                ready: 1,
            };
            s.data.residences.rows.retain(|agent, _| agent == SAM);
            let home = s
                .data
                .residences
                .rows
                .get_mut(SAM)
                .unwrap()
                .residence
                .as_mut()
                .unwrap();
            home.harness = "pi".into();
            home.session = Some(CHAT.into());
            s.data.step_feed.offer = Some((1, version));
            *s.live = Some(live);
            *s.model = model(&s.data, NOW);
            s.show_pane_alone(SAM.to_owned(), Component::Cache);
        });
        Self {
            rt,
            recorder,
            watch,
        }
    }

    fn frame(&mut self) {
        self.rt.update(|s, _| {
            let learned = s
                .live
                .as_ref()
                .is_some_and(|live| live.take(&mut s.data, &mut s.chat_files));
            if crate::source::cache_history::poll(s) || learned {
                *s.model = model(&s.data, NOW);
            }
        });
        self.rt.frame(0.);
    }

    fn scroll(&mut self) {
        let [x, y, w, h] = rect_of(&self.rt, "cache-2-plot").unwrap();
        self.rt
            .wheel_event(WheelEvent::new(1_000., 0.).at(x + w / 2., y + h / 2.));
        self.frame();
    }

    fn asks_for_history(&self) -> Vec<Value> {
        self.recorder
            .asked()
            .into_iter()
            .filter(|ask| ask.method == HISTORY)
            .map(|ask| ask.params)
            .collect()
    }

    fn count(&self, n: usize) -> bool {
        crate::panes::cache::number_at(&self.rt.state, 2, n) != 0
            && crate::panes::cache::number_at(&self.rt.state, 2, n + 1) == 0
    }

    fn drawing(&self) -> Vec<DrawnNode> {
        let [x, y, w, h] = rect_of(&self.rt, &crate::holder::pane_key(2)).unwrap();
        self.rt
            .elements()
            .into_iter()
            .filter(|node| {
                !node.exiting
                    && node.rect[0] >= x
                    && node.rect[0] < x + w
                    && node.rect[1] >= y
                    && node.rect[1] < y + h
                    && (node.key.is_some() || node.text.is_some())
            })
            .map(|node| (node.key, node.text.map(|text| text.to_string()), node.rect))
            .collect()
    }
}

#[track_caller]
fn advance(full: &mut Window, short: &mut Window, condition: impl Fn(&Window, &Window) -> bool) {
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        full.frame();
        short.frame();
        if condition(full, short) {
            full.frame();
            short.frame();
            // One of the two may still wait for the read that names a turn.
            if full.drawing() == short.drawing() {
                return;
            }
            if Instant::now() >= until {
                assert_eq!(
                    full.drawing(),
                    short.drawing(),
                    "full {:?} {:?}, compact {:?} {:?}",
                    full.rt.state.data.loaded_steps(SAM).map(|held| held.edge()),
                    full.recorder.asked(),
                    short
                        .rt
                        .state
                        .data
                        .compact_cache(SAM)
                        .map(|held| held.edge()),
                    short.recorder.asked(),
                );
            }
        }
        assert!(
            Instant::now() < until,
            "full {:?}, compact {:?}",
            full.recorder.asked(),
            short.recorder.asked()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn full_current(startup: &Value) -> Value {
    let mut reply = full(startup);
    for row in reply["result"]["rows"].as_array_mut().unwrap() {
        let row = row.as_object_mut().unwrap();
        if let Some(turn) = row.remove("turn") {
            row.insert(
                "run_id".into(),
                json!(format!("run-{}", turn.as_str().unwrap())),
            );
        }
    }
    reply
}

fn full_history(page: &Value) -> Vec<u8> {
    let mut body = page["reply"].clone();
    for row in body["result"]["steps"].as_array_mut().unwrap() {
        let row = row.as_object_mut().unwrap();
        if let Some(turn) = row.remove("turn") {
            row.insert(
                "run_id".into(),
                json!(format!("run-{}", turn.as_str().unwrap())),
            );
        }
        row.insert("prompt_dropped".into(), json!(false));
    }
    bytes(&body)
}

#[test]
fn cache_steps_v2_draws_the_same_change_and_late_turn_as_full_rows() {
    let after = summary();
    let change = changes();
    let mut before = after.clone();
    before["reply"]["result"]["through"] = json!("c0");
    let rows = before["reply"]["result"]["sessions"][0]["steps"]
        .as_array_mut()
        .unwrap();
    rows[3].as_object_mut().unwrap().remove("turn");
    rows.remove(0);
    // The chart has room for more, so both ask, and nothing older is stored.
    let [mut none, _] = history();
    none["reply"]["result"]["steps"] = json!([]);
    none["reply"]["result"]["earlier_steps"] = json!(false);
    let mut full = Window::new(None, &before, |tracker| {
        tracker.reply(HISTORY, full_history(&none));
    });
    let mut short = Window::new(Some(Version::V2), &before, |tracker| {
        tracker.reply(HISTORY, bytes(&none["reply"]));
        tracker.reply_when(
            READ,
            change["request"]["params"].clone(),
            bytes(&change["reply"]),
        );
    });
    advance(&mut full, &mut short, |long, small| {
        long.count(6) && small.count(6) && long.rt.state.data.loaded_steps(SAM).is_some()
    });
    let picked = crate::panes::cache::number_at(&full.rt.state, 2, 2);
    let key = format!("cache-2-plot-step-{picked}");
    for window in [&mut full, &mut short] {
        let rect = rect_of(&window.rt, &key).unwrap();
        click(&mut window.rt, rect);
    }
    advance(&mut full, &mut short, |long, small| {
        long.count(6) && small.count(6)
    });

    full.recorder
        .replace_reply_when(READ, json!({"after":"c0"}), &bytes(&full_current(&after)));
    full.recorder
        .replace_reply_when(READ, json!({}), &bytes(&full_current(&after)));
    short
        .recorder
        .replace_reply_when(SUMMARY, json!({}), &bytes(&after["reply"]));
    full.watch.send(b"{}".to_vec()).unwrap();
    short.watch.send(b"{}".to_vec()).unwrap();
    advance(&mut full, &mut short, |long, small| {
        long.count(7) && small.count(7)
    });
    assert!(
        short
            .recorder
            .asked()
            .iter()
            .any(|ask| ask.method == READ && ask.params == change["request"]["params"])
    );
    assert_eq!(short.asks_for_history().len(), 1);
    assert!(
        !short
            .recorder
            .asked()
            .iter()
            .any(|ask| ask.method == READ && ask.params["view"].is_null())
    );
}

#[test]
fn cache_steps_v2_draws_both_history_pages_and_claims_each_only_once() {
    let mut start = summary();
    start["reply"]["result"]["sessions"][0]["steps"]
        .as_array_mut()
        .unwrap()
        .drain(..4);
    let [first, second] = history();
    let mut full = Window::new(None, &start, |tracker| {
        tracker.reply_when(HISTORY, json!({"before_cursor":3}), full_history(&second));
        tracker.reply(HISTORY, full_history(&first));
    });
    let mut short = Window::new(Some(Version::V2), &start, |tracker| {
        tracker.reply_when(
            HISTORY,
            json!({"view":"bars","before_cursor":3}),
            bytes(&second["reply"]),
        );
        tracker.reply_when(HISTORY, json!({"view":"bars"}), bytes(&first["reply"]));
    });
    let full_first = full.recorder.pause_reply(HISTORY);
    let compact_first = short.recorder.pause_reply(HISTORY);
    // Both ask as they open. Until the first answer only the compact form
    // knows that there is more, and says that it reads it.
    let until = Instant::now() + Duration::from_secs(8);
    while !full.count(3) || !short.count(3) || short.asks_for_history().is_empty() {
        full.frame();
        short.frame();
        assert!(Instant::now() < until, "{:?}", short.recorder.asked());
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        short.asks_for_history(),
        [json!({"view":"bars","limit":200,"harness":"pi","session":CHAT})]
    );
    for _ in 0..8 {
        short.scroll();
    }
    assert_eq!(short.asks_for_history().len(), 1);
    // Both panes have moved to the edge of the same three recent requests.
    for _ in 0..16 {
        full.scroll();
    }
    let full_second = full.recorder.pause_reply(HISTORY);
    let compact_second = short.recorder.pause_reply(HISTORY);
    full_first.send(()).unwrap();
    compact_first.send(()).unwrap();
    advance(&mut full, &mut short, |long, small| {
        long.count(5) && small.count(5)
    });
    for _ in 0..8 {
        full.scroll();
        short.scroll();
    }
    full_second.send(()).unwrap();
    compact_second.send(()).unwrap();
    advance(&mut full, &mut short, |long, small| {
        long.count(7) && small.count(7)
    });
    assert_eq!(
        short.asks_for_history(),
        [
            json!({"view":"bars","limit":200,"harness":"pi","session":CHAT}),
            json!({"view":"bars","limit":200,"harness":"pi","session":CHAT,"before_cursor":3}),
        ]
    );
    assert_eq!(
        short
            .recorder
            .asked()
            .iter()
            .filter(|ask| ask.method == HOSTS)
            .count(),
        1
    );
}

/// The feed brings only a chat's last steps. A chart with room for more reads
/// the older ones as it opens, with no press, until nothing older is stored.
#[test]
fn cache_steps_v2_fills_an_opened_chart_from_the_stored_steps() {
    let mut start = summary();
    start["reply"]["result"]["sessions"][0]["steps"]
        .as_array_mut()
        .unwrap()
        .drain(..4);
    let [first, second] = history();
    let mut window = Window::new(Some(Version::V2), &start, |tracker| {
        tracker.reply_when(
            HISTORY,
            json!({"view":"bars","before_cursor":3}),
            bytes(&second["reply"]),
        );
        tracker.reply_when(HISTORY, json!({"view":"bars"}), bytes(&first["reply"]));
    });
    let until = Instant::now() + Duration::from_secs(8);
    while !window.count(7) {
        window.frame();
        assert!(Instant::now() < until, "{:?}", window.recorder.asked());
        std::thread::sleep(Duration::from_millis(1));
    }
    for _ in 0..8 {
        window.frame();
    }
    assert_eq!(window.asks_for_history().len(), 2, "each page once");
}

#[test]
fn cache_steps_v2_reads_fewer_requests_and_bytes_with_one_of_a_hundred_chats_open() {
    let [mut first, _] = history();
    first["reply"]["result"]["earlier_steps"] = json!(false);
    let mut startup = summary();
    let sessions = startup["reply"]["result"]["sessions"]
        .as_array_mut()
        .unwrap();
    let quiet = json!({"session":"","steps":[]});
    for i in 1..100 {
        let mut quiet = quiet.clone();
        quiet["session"] = json!(format!("chat-{i:03}"));
        sessions.push(quiet);
    }
    let mut v1 = startup.clone();
    for bar in v1["reply"]["result"]["sessions"][0]["steps"]
        .as_array_mut()
        .unwrap()
    {
        let bar = bar.as_object_mut().unwrap();
        for field in [
            "turn",
            "cause",
            "view_version",
            "service_tier_applied",
            "service_tier_served",
        ] {
            bar.remove(field);
        }
    }
    let mut scoped = full_current(&startup);
    scoped["result"]["rows"]
        .as_array_mut()
        .unwrap()
        .retain(|bar| bar["harness"] == "pi");
    let mut before = Window::new(Some(Version::V1), &v1, |tracker| {
        tracker.reply_when(READ, json!({"session":CHAT,"harness":"pi"}), bytes(&scoped));
        tracker.reply(HISTORY, full_history(&first));
    });
    let mut after = Window::new(Some(Version::V2), &startup, |tracker| {
        tracker.reply(HISTORY, bytes(&first["reply"]));
    });
    for pane in [&mut before, &mut after] {
        pane.rt.update(|s, _| {
            let home = s.data.residences.rows[SAM].clone();
            for i in 1..100 {
                let mut other = home.clone();
                other.agent_id = format!("agent-{i:03}");
                other.residence.as_mut().unwrap().session = Some(format!("chat-{i:03}"));
                s.data.residences.rows.insert(other.agent_id.clone(), other);
            }
        });
    }
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        before.frame();
        after.frame();
        if before.rt.state.data.steps.cache_scope(CHAT).is_some()
            && before.rt.state.data.loaded_steps(SAM).is_some()
            && after.rt.state.data.has_cache_bars(SAM)
            && !after.asks_for_history().is_empty()
        {
            break;
        }
        assert!(
            Instant::now() < until,
            "the open panes did not finish their reads"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let measure = |pane: &Window, start: &Value| {
        let calls: Vec<_> = pane
            .recorder
            .asked()
            .into_iter()
            .filter(|ask| [SUMMARY, READ, HISTORY, HOSTS].contains(&ask.method.as_str()))
            .collect();
        let summary_call = calls.iter().find(|ask| ask.method == SUMMARY).unwrap();
        assert_eq!(
            summary_call.params["sessions"].as_array().unwrap().len(),
            100
        );
        let size: usize = calls
            .iter()
            .map(|ask| {
                let sent = bytes(&json!({"method": ask.method,"params": ask.params})).len();
                let reply = match ask.method.as_str() {
                    SUMMARY => bytes(&start["reply"]).len(),
                    READ => bytes(&scoped).len(),
                    HISTORY => full_history(&first).len(),
                    HOSTS => {
                        bytes(&json!({"result":{"through":"c8","live":["pi"],"history":["pi"]}}))
                            .len()
                    }
                    _ => unreachable!(),
                };
                sent + reply
            })
            .sum();
        (calls.len(), size)
    };
    let before = measure(&before, &v1);
    let after = measure(&after, &startup);
    eprintln!(
        "100 chats, one Cache pane open: v1 {before:?}, v2 {after:?} (queries, JSON bytes in both directions)"
    );
    assert_eq!((before.0, after.0), (4, 3));
    assert!(after.1 < before.1, "v1 {before:?}, v2 {after:?}");
}

#[test]
fn cache_steps_v2_falls_back_once_when_compact_history_is_refused() {
    let start = summary();
    let [first, _] = history();
    let refusals: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../../fixtures/usage-steps-summary-v2-preview/refusals.json"
    ))
    .unwrap();
    let refused = refusals.last().unwrap();
    assert_eq!(refused["request"]["method"], HISTORY);
    let mut window = Window::new(Some(Version::V2), &start, |tracker| {
        tracker.refuse_when(
            HISTORY,
            json!({"view":"bars"}),
            &bytes(&refused["reply"]["error"]),
        );
        tracker.reply(HISTORY, full_history(&first));
        tracker.reply(READ, bytes(&full_current(&start)));
    });
    let until = Instant::now() + Duration::from_secs(8);
    while !window.count(7) {
        window.frame();
        assert!(Instant::now() < until, "compact Cache did not draw");
    }
    loop {
        window.scroll();
        assert!(window.count(7), "the refusal cleared the bars");
        if window.rt.state.data.steps.offered_compact() == Some(false)
            && window.rt.state.data.steps.chart_version().is_none()
        {
            break;
        }
        assert!(
            Instant::now() < until,
            "the refused history did not fall back"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        window
            .asks_for_history()
            .iter()
            .filter(|params| params["view"] == "bars")
            .count(),
        1
    );
    assert_eq!(
        window
            .recorder
            .asked()
            .iter()
            .filter(|ask| ask.method == SUMMARY)
            .count(),
        1
    );
    assert_eq!(
        window
            .recorder
            .asked()
            .iter()
            .filter(|ask| ask.method == READ && ask.params["view"].is_null())
            .count(),
        1
    );
}
