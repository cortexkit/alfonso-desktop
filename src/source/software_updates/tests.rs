use super::*;
use crate::source::Live;
use crate::source::reach::fake::Recorder;
use crate::test_support::{settle, waiting};
use alfonso_core::wire::updates::Check;
use serde_json::Value;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[test]
fn updates_check_again_while_the_software_feed_answer_is_held() {
    let daemon = Recorder::new();
    let watch = daemon.live_events("updates.watch");
    let snapshot: Value = serde_json::from_str(
        include_str!("../../../fixtures/updates-v1/daemon-watch.jsonl")
            .lines()
            .nth(1)
            .unwrap(),
    )
    .unwrap();
    watch
        .send(serde_json::to_vec(&snapshot["body"]).unwrap())
        .unwrap();
    daemon.reply(
        "updates.status",
        &include_bytes!("../../../fixtures/updates-v1/daemon-pending.json")[..],
    );
    let live = Live::for_avatar_benchmark(Arc::new(|| {}));
    let _service = daemon.serve_all_here(&live);
    let run = crate::instance::Run::classify(false, false, false, false, false);
    let mut rt = crate::app().headless_runtime((1280., 860.), rune::Env::new(false, 1.));
    rt.update(move |s, tx| {
        *s = App::with_clock(Default::default(), None, run, run.clock_with(true, || 0));
        s.model.source = alfonso_core::model::Source::Live;
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 1,
            ready: 1,
        };
        // Check again is measured on an already-opened page. The software
        // watch here is real; the test does not run Catalog's first reads.
        let mut updates = crate::panes::settings::UpdatesSource::desktop(run).unwrap();
        updates.opening = None;
        *s.data.updates = Some(updates);
        *s.live = Some(live);
        crate::shell::open_updates(s, tx);
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    let key = loop {
        rt.frame(1. / 60.);
        if matches!(rt.state.data.software.0, Report::Snapshot(_))
            && let Some(key) = rt.elements().into_iter().find_map(|e| {
                (!e.exiting && !e.disabled && e.label.as_deref() == Some("Check again"))
                    .then_some(e.key)
                    .flatten()
            })
        {
            break key;
        }
        assert!(
            Instant::now() < deadline,
            "the title action never became available: {:?}; calls: {:?}",
            rt.state.data.software.0,
            daemon
                .asked()
                .iter()
                .map(|ask| ask.method.clone())
                .collect::<Vec<_>>(),
        );
        std::thread::sleep(Duration::from_millis(5));
    };
    let release = waiting::hold_reply(&daemon, "updates.status");
    rt.update(|_, tx| crate::ui::focus(tx, &key));
    settle(&mut rt, 3);
    let count = || {
        daemon
            .asked()
            .iter()
            .filter(|a| a.method == "updates.status")
            .count()
    };
    let seen = waiting::observe(
        &mut rt,
        &key,
        |rt| count() == 1 && matches!(rt.state.data.software.1, Check::Requesting),
        |rt| {
            assert_eq!(daemon.answered("updates.status"), 0);
            rt.key(rune::KeyEvent {
                key: rune::Key::Enter,
                mods: rune::Mods::default(),
            });
            settle(rt, 3);
            assert_eq!(count(), 1);
            release();
        },
        |rt| matches!(rt.state.data.software.1, Check::Answered(_)),
    );
    assert!(
        seen.while_waiting_at(&[&key]).is_empty(),
        "{:?}",
        seen.while_waiting_at(&[&key])
    );
    assert_eq!(seen.focus_problem(), None);
    assert_eq!(count(), 1);
}
