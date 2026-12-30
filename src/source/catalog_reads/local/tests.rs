use std::sync::Mutex;
use std::time::Instant;

use alfonso_core::wire::Op;
use serde_json::{Value, json};

use super::super::{self as catalog, Event as CatalogEvent};
use super::*;

mod approval;

mod update_polls {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use alfonso_core::panes::catalog::review::{
        Answered, Attempts, Held as Refusal, Inventory, Noun, Now, Opened, Opening, Operation,
    };
    use alfonso_core::wire::cloud_catalog::{Failure, Get, Reply};
    use subc_protocol::ErrorBody;

    use super::*;
    use crate::instance::Run;
    use catalog::{CheckState, Reading, WakeEvent, WakeToken, Wanted};

    const FIRST_PAGE: &str = "/v1/browse";
    const NEXT_PAGE: &str = "/v1/browse?cursor=next";
    const BROWSE: &str = include_str!("../../../../fixtures/catalog-browse-v1/browse.json");
    const INSTALLED: &str =
        include_str!("../../../../fixtures/catalog-installed-v1/readiness.json");

    #[derive(Default)]
    struct Calls {
        gets: Vec<Get>,
        installed: usize,
        public_replies: VecDeque<Result<Reply, Failure>>,
        installed_reply: Option<Result<Vec<u8>, CallError>>,
    }

    struct Desktop {
        app: App,
        calls: Arc<Mutex<Calls>>,
        wake_calls: Arc<AtomicUsize>,
        zero: Instant,
    }

    fn desktop_run() -> Run {
        Run::classify(false, false, false, false, false)
    }

    fn fixture() -> Reply {
        let all: Value = serde_json::from_str(BROWSE).unwrap();
        let record = &all["complete"];
        Reply {
            status: 200,
            etag: record["headers"]["etag"].as_str().map(str::to_owned),
            body: record["body"].as_str().unwrap().as_bytes().to_vec(),
        }
    }

    fn installed_fixture(index: usize) -> Value {
        let all: Vec<Value> = serde_json::from_str(INSTALLED).unwrap();
        all[index]["reply"].clone()
    }

    fn replay() -> Reply {
        Reply {
            status: 304,
            etag: None,
            body: Vec::new(),
        }
    }

    impl Desktop {
        fn new() -> Self {
            Self::with_run(desktop_run())
        }

        fn with_run(run: Run) -> Self {
            Self::record(App::with_clock(
                Default::default(),
                None,
                run,
                run.clock_with(true, || 0),
            ))
        }

        fn record(mut app: App) -> Self {
            let calls = Arc::new(Mutex::new(Calls::default()));
            let public = calls.clone();
            let installed = calls.clone();
            let wake_calls = Arc::new(AtomicUsize::new(0));
            let wakes = wake_calls.clone();
            let held = Shown::quiet(&mut app.data.cloud_catalog);
            held.check_eligible = true;
            held.check_wakes = Some(Vec::new());
            let fixture = fixture();
            held.fetch = Some(Arc::new(move |get| {
                assert!(
                    matches!(get.path(), FIRST_PAGE | NEXT_PAGE),
                    "unexpected public GET: {get:?}"
                );
                assert_eq!(get.limit(), 2_097_152);
                assert!(
                    get.url()
                        .starts_with("https://catalog.cortexkit.io/v1/browse")
                );
                let unchanged = get.if_none_match() == fixture.etag.as_deref();
                let mut public = public.lock().unwrap();
                public.gets.push(get);
                public
                    .public_replies
                    .pop_front()
                    .unwrap_or_else(|| Ok(if unchanged { replay() } else { fixture.clone() }))
            }));
            let default = serde_json::to_vec(&installed_fixture(2)).unwrap();
            held.calls = Some(Arc::new(move |request| {
                assert_eq!(request.op(), Op::CatalogInstalled, "unexpected daemon call");
                assert_eq!(request.params(), &json!({}));
                let mut installed = installed.lock().unwrap();
                installed.installed += 1;
                installed
                    .installed_reply
                    .take()
                    .unwrap_or_else(|| Ok(default.clone()))
            }));
            app.test_poll_waker = Some(Arc::new(move || {
                wakes.fetch_add(1, Ordering::Relaxed);
            }));
            Self {
                app,
                calls,
                wake_calls,
                zero: Instant::now(),
            }
        }

        fn time(&self, seconds: u64) -> Instant {
            self.zero + Duration::from_secs(seconds)
        }

        fn poll(&mut self, sight: Sight, seconds: u64) -> bool {
            let now = self.time(seconds);
            catalog::poll_at(
                &mut self.app,
                Wanted {
                    visible: sight != Sight::Hidden,
                    catalog: sight == Sight::Catalog,
                    ..Wanted::default()
                },
                Vec::new(),
                &[],
                now,
            )
        }

        fn held(&self) -> &Held {
            Shown::peek(&self.app.data.cloud_catalog)
        }

        fn quiet(&mut self) -> &mut Held {
            Shown::quiet(&mut self.app.data.cloud_catalog)
        }

        fn take(&mut self) -> Vec<CatalogEvent> {
            std::mem::take(&mut self.quiet().events)
        }

        fn write_recheck(&mut self) {
            self.quiet()
                .events
                .push(CatalogEvent::Review(catalog::reviews::Event::Applied(
                    "recorded choice".into(),
                    Box::new(alfonso_core::wire::projects::review::Reply::NoAnswer(
                        CallError::OutcomeUnknown("lost reply".into()),
                    )),
                )));
        }

        fn press(&mut self) {
            catalog::request(&mut self.app, true, true);
        }

        fn counts(&self, public: usize, installed: usize) {
            let calls = self.calls.lock().unwrap();
            assert_eq!(
                (calls.gets.len(), calls.installed),
                (public, installed),
                "(public GETs, installed calls)"
            );
        }

        fn gets(&self, expected: &[(&str, Option<&str>)]) {
            let calls = self.calls.lock().unwrap();
            let got: Vec<_> = calls
                .gets
                .iter()
                .map(|get| (get.path(), get.if_none_match()))
                .collect();
            assert_eq!(got, expected);
            assert!(
                calls.public_replies.is_empty(),
                "unspent public test replies"
            );
        }

        fn public_replies(&self, replies: impl IntoIterator<Item = Result<Reply, Failure>>) {
            let mut calls = self.calls.lock().unwrap();
            assert!(calls.public_replies.is_empty());
            calls.public_replies.extend(replies);
        }

        fn two_windows(&mut self) {
            use crate::state::window::{Opening, WindowState};
            let first = self.app.windows.first();
            let second = WindowState::new(Opening {
                view: (*first.view).clone(),
                rail_open: false,
                rail_place_rows: None,
                rail_list: Default::default(),
                focus: String::new(),
                alone: None,
                looks_only: false,
            });
            self.app.windows.register("secondary", second);
        }

        fn armed(&self, seconds: u64) -> WakeToken {
            assert_eq!(
                self.held().check_wake.as_ref().map(|wake| wake.deadline),
                Some(self.time(seconds))
            );
            let Some(WakeEvent::Arm(at, token)) = self.held().check_wakes.as_ref().unwrap().last()
            else {
                panic!("expected a newly armed wake");
            };
            assert_eq!(*at, self.time(seconds));
            token.clone()
        }

        fn fire(&mut self, token: &WakeToken, live: bool) {
            let before = self.wake_calls.load(Ordering::Relaxed);
            assert_eq!(catalog::fire_check_wake(&mut self.app, token), live);
            assert_eq!(
                self.wake_calls.load(Ordering::Relaxed),
                before + usize::from(live)
            );
        }
    }

    #[test]
    fn catalog_updates_stalled_public_leg_and_closed_main_leave_one_actionable_wake() {
        let mut d = Desktop::new();
        d.two_windows();
        d.poll(Sight::Hidden, 0);
        let [first_public, installed] = d
            .take()
            .try_into()
            .unwrap_or_else(|_| panic!("one reply per leg"));
        d.quiet().events.push(first_public);
        d.poll(Sight::Hidden, 0);
        let public_wake = d.armed(600);
        d.quiet().events.push(installed);
        d.poll(Sight::Hidden, 100);
        assert!(!d.poll(Sight::Hidden, 599));
        d.counts(1, 1);
        assert_eq!(d.held().check_wakes.as_ref().unwrap().len(), 1);

        d.fire(&public_wake, true);
        d.poll(Sight::Hidden, 600);
        let public = d.take();
        assert!(matches!(public.as_slice(), [CatalogEvent::List(..)]));
        d.counts(2, 1);
        let installed_wake = d.armed(700);

        d.app.windows.remove(crate::state::FIRST);
        assert!(d.app.windows.has(Some("secondary")));
        d.fire(&installed_wake, true);
        d.poll(Sight::Hidden, 700);
        d.counts(2, 2);
        assert!(d.held().check_wake.is_none());
        assert!(matches!(
            d.held().check_wakes.as_deref().unwrap(),
            [
                WakeEvent::Arm(..),
                WakeEvent::Fire(..),
                WakeEvent::Dispose(..),
                WakeEvent::Arm(..),
                WakeEvent::Fire(..),
                WakeEvent::Dispose(..)
            ]
        ));
        d.poll(Sight::Hidden, 701);
        let later = d.armed(1301);
        d.quiet().events.extend(public);
        d.poll(Sight::Hidden, 750);
        assert_eq!(d.held().public_check.deadline, Some(d.time(1350)));
        assert_eq!(d.held().check_wakes.as_ref().unwrap().len(), 7);
        d.fire(&installed_wake, false);

        d.fire(&later, true);
        d.poll(Sight::Hidden, 3000);
        d.counts(3, 3);
        d.poll(Sight::Hidden, 3000);
        d.armed(3600);
        assert_eq!(d.held().installed_check.deadline, Some(d.time(3600)));
        assert_eq!(d.held().public_check.deadline, Some(d.time(3600)));
        assert!(!d.poll(Sight::Hidden, 3000));
        d.counts(3, 3);
        let etag = fixture().etag;
        d.gets(&[
            (FIRST_PAGE, None),
            (FIRST_PAGE, etag.as_deref()),
            (FIRST_PAGE, etag.as_deref()),
        ]);
    }

    #[test]
    fn catalog_updates_eligibility_does_not_follow_the_test_transports() {
        for case in [
            "no flag",
            "fetch only",
            "scene",
            "sample",
            "non-desktop",
            "pictures",
            "second window look-only",
        ] {
            let mut d = match case {
                "sample" => {
                    // Use the sample fleet with an otherwise eligible desktop run.
                    let mut desktop = Desktop::new();
                    *desktop.app.model = alfonso_core::model::Model::sample(0);
                    assert!(desktop.app.sample());
                    desktop
                }
                "non-desktop" => Desktop::with_run(Run::classify(false, false, false, true, false)),
                "pictures" => Desktop::with_run(desktop_run().with_pictures(true)),
                _ => Desktop::new(),
            };
            match case {
                "no flag" => d.quiet().check_eligible = false,
                "fetch only" => {
                    d.quiet().check_eligible = false;
                    d.quiet().calls = None;
                }
                "scene" => catalog::local_scene(
                    &mut d.app,
                    serde_json::to_vec(&installed_fixture(2)).unwrap(),
                ),
                "second window look-only" => {
                    d.two_windows();
                    d.app.windows.get_mut(Some("secondary")).gate.look_only();
                }
                _ => {}
            }
            for now in [0, 600, 1800] {
                assert!(!d.poll(Sight::Hidden, now), "{case}");
                d.press();
                assert!(!d.poll(Sight::Hidden, now), "manual press in {case}");
            }
            d.counts(0, 0);
            assert!(d.held().check_wakes.as_ref().unwrap().is_empty(), "{case}");
            assert!(d.held().check_wake.is_none(), "{case}");
        }

        let mut d = Desktop::new();
        d.app.data.sign_ins_transport_epoch = Some(0);
        assert!(!d.poll(Sight::Hidden, 0));
        assert!(!d.poll(Sight::Hidden, 599));
        d.counts(0, 0);
        assert!(d.held().check_wake.is_none());
        d.app.data.sign_ins_transport_epoch = Some(1);
        d.poll(Sight::Hidden, 600);
        d.counts(1, 1);
        d.poll(Sight::Hidden, 600);
        d.armed(1200);
    }

    #[test]
    fn catalog_updates_try_again_keeps_the_installed_deadline_in_catalog_and_picker() {
        for sight in [Sight::Catalog, Sight::ListOnly] {
            let mut d = Desktop::new();
            d.poll(sight, 0);
            d.counts(1, 1);
            d.poll(sight, 0);
            let first = d.armed(600);
            d.quiet().again = true;
            d.poll(sight, 590);
            assert_eq!(d.held().list, Reading::Out);
            d.counts(2, 1);
            d.poll(sight, 590);
            assert_eq!(d.held().list, Reading::Idle);
            assert_eq!(d.held().public_check.deadline, Some(d.time(1190)));
            assert_eq!(d.held().check_wakes.as_ref().unwrap().len(), 1);
            d.fire(&first, true);
            d.poll(sight, 600);
            d.counts(2, 2);
            d.armed(1190);
            d.poll(sight, 600);
            assert_eq!(d.held().installed_check.deadline, Some(d.time(1200)));
            assert_eq!(d.held().check_wakes.as_ref().unwrap().len(), 4);
        }
    }

    #[test]
    fn catalog_updates_manual_joins_legs_by_when_their_answers_are_applied() {
        for order in [[true, false], [false, true]] {
            // Both answers in one poll, one answer per poll, and a press
            // after just the first answer was already applied.
            for first_applied in [false, true] {
                for together in [false, true] {
                    if first_applied && together {
                        continue;
                    }
                    let mut d = Desktop::new();
                    d.two_windows();
                    d.press();
                    d.poll(Sight::Hidden, 0);
                    let mut events = d.take();
                    if !order[0] {
                        events.reverse();
                    }
                    d.counts(1, 1);
                    if first_applied {
                        d.quiet().events.push(events.remove(0));
                        d.poll(Sight::Hidden, 1);
                    }
                    // This press is recorded before the next poll can apply the rest.
                    d.press();
                    let expected = (
                        1 + usize::from(first_applied && order[0]),
                        1 + usize::from(first_applied && !order[0]),
                    );
                    if together {
                        d.quiet().events.extend(events);
                        d.poll(Sight::Hidden, 1);
                    } else {
                        for event in events {
                            d.quiet().events.push(event);
                            d.poll(Sight::Hidden, 1);
                            d.counts(expected.0, expected.1);
                        }
                    }
                    d.poll(Sight::Hidden, 1);
                    d.counts(expected.0, expected.1);
                    d.press();
                    d.poll(Sight::Hidden, 2);
                    d.counts(expected.0 + 1, expected.1 + 1);
                }
            }
        }
    }

    #[test]
    fn catalog_updates_offline_press_joins_public_and_reconnect_only_reads_what_is_due() {
        for complete_before_link in [false, true] {
            let mut d = Desktop::new();
            d.app.data.sign_ins_transport_epoch = Some(0);
            d.press();
            d.poll(Sight::Hidden, 0);
            let first = d.take();
            assert!(matches!(first.as_slice(), [CatalogEvent::List(..)]));
            d.counts(1, 0);
            for now in [1, 2] {
                d.press();
                d.poll(Sight::Hidden, now);
                d.counts(1, 0);
                assert!(d.held().check_wake.is_none());
            }
            d.quiet().events.extend(first);
            d.poll(Sight::Hidden, 3);
            d.press();
            d.poll(Sight::Hidden, 4);
            d.counts(2, 0);
            let mut reply = d.take();
            if complete_before_link {
                d.quiet().events.append(&mut reply);
                d.poll(Sight::Hidden, 5);
            }
            d.app.data.sign_ins_transport_epoch = Some(1);
            d.poll(Sight::Hidden, 15);
            d.counts(2, 1);
            if !complete_before_link {
                assert_eq!(d.held().public_check.state, CheckState::Reading);
            }
            d.quiet().events.append(&mut reply);
            d.poll(Sight::Hidden, 15);
            let completed = if complete_before_link { 5 } else { 15 };
            assert_eq!(
                d.held().public_check.deadline,
                Some(d.time(completed + 600))
            );

            d.app.data.sign_ins_transport_epoch = Some(0);
            d.poll(Sight::Hidden, 16);
            assert!(d.held().check_wake.is_none());
            d.poll(Sight::Hidden, 18);
            d.counts(2, 1);
            d.app.data.sign_ins_transport_epoch = Some(2);
            d.poll(Sight::Hidden, 20);
            d.counts(2, 2);
        }
    }

    #[test]
    fn catalog_updates_manual_joins_visit_public_but_starts_the_installed_leg() {
        let mut d = Desktop::new();
        d.poll(Sight::Hidden, 0);
        d.poll(Sight::Hidden, 0);
        d.poll(Sight::Catalog, 10);
        d.poll(Sight::Catalog, 10);
        d.counts(1, 2); // the visit inside public freshness only reads installed
        d.poll(Sight::Hidden, 11);
        d.poll(Sight::Catalog, 61);
        let mut events = d.take();
        let public = events.remove(0);
        assert!(matches!(public, CatalogEvent::List(..)));
        d.quiet().events.extend(events);
        d.poll(Sight::Catalog, 61);
        d.counts(2, 3);
        // The visit's public reply is still held; only the installed leg is free.
        d.press();
        d.poll(Sight::Catalog, 62);
        d.counts(2, 4);
        d.quiet().events.push(public);
        d.poll(Sight::Catalog, 62);
        d.counts(2, 4);
        assert_eq!(d.held().public_check.state, CheckState::Checked);
    }

    #[test]
    fn catalog_updates_hidden_manual_presses_survive_recheck_before_or_after_recording() {
        for press_first in [false, true] {
            for apply_recheck_first in [false, true] {
                for consume_before_reply in [false, true] {
                    if press_first && apply_recheck_first && !consume_before_reply {
                        // Applying the recheck with a recorded press also consumes it.
                        continue;
                    }
                    let mut d = Desktop::new();
                    d.poll(Sight::Hidden, 0);
                    let mut replies = d.take();
                    d.quiet().events.push(replies.remove(0));
                    d.poll(Sight::Hidden, 0);
                    if press_first {
                        d.press();
                    }
                    d.write_recheck();
                    if apply_recheck_first {
                        d.poll(Sight::Hidden, 1);
                        d.counts(1 + usize::from(press_first), 1);
                    }
                    if !press_first {
                        d.press();
                    }
                    if !(press_first && apply_recheck_first) {
                        d.press(); // merge a second press before this public request is spent
                    }
                    if consume_before_reply {
                        d.poll(Sight::Hidden, 1);
                        d.counts(2, 1);
                    }
                    d.quiet().events.extend(replies);
                    d.poll(Sight::Hidden, 2);
                    d.counts(2, 2);
                    assert!(d.held().local.complete_in.is_none());
                    assert_eq!(d.held().installed_check.completed, 0);
                    d.poll(Sight::Hidden, 2);
                    d.counts(2, 2);
                    assert_eq!(d.held().installed_check.state, CheckState::Checked);
                    assert_eq!(d.held().installed_check.completed, 1);
                    assert!(!catalog::review_facts(d.held()).1);
                }
            }
        }
    }

    #[test]
    fn catalog_updates_hidden_recheck_defers_even_if_a_reply_arrives_in_the_same_poll() {
        for completion_first in [false, true] {
            for same_poll in [false, true] {
                for trigger in ["own deadline", "manual", "reconnect", "visit"] {
                    let mut d = Desktop::new();
                    d.poll(Sight::Hidden, 0);
                    let mut replies = d.take();
                    d.quiet().events.push(replies.remove(0));
                    d.poll(Sight::Hidden, 0);
                    if completion_first {
                        d.quiet().events.extend(replies);
                        if !same_poll {
                            d.poll(Sight::Hidden, 99);
                            assert_eq!(d.held().installed_check.state, CheckState::Checked);
                        }
                        d.write_recheck();
                    } else {
                        d.write_recheck();
                        if !same_poll {
                            d.poll(Sight::Hidden, 99);
                            d.counts(1, 1);
                        }
                        d.quiet().events.extend(replies);
                    }
                    d.poll(Sight::Hidden, 100);
                    d.counts(1, 1);
                    assert_eq!(d.held().installed_check.state, CheckState::Unread);
                    assert!(d.held().local.complete_in.is_none());
                    assert!(!d.held().local.out());
                    let due = if completion_first && !same_poll {
                        699
                    } else {
                        700
                    };
                    assert_eq!(d.held().installed_check.deadline, Some(d.time(due)));
                    let (sight, now, public) = match trigger {
                        "own deadline" => {
                            d.poll(Sight::Hidden, 600);
                            d.counts(2, 1);
                            d.poll(Sight::Hidden, 600);
                            d.armed(due);
                            (Sight::Hidden, due, 2)
                        }
                        "manual" => {
                            d.press();
                            (Sight::Hidden, 110, 2)
                        }
                        "reconnect" => {
                            d.app.data.sign_ins_transport_epoch = Some(0);
                            d.poll(Sight::Hidden, 110);
                            d.app.data.sign_ins_transport_epoch = Some(2);
                            (Sight::Hidden, 120, 1)
                        }
                        "visit" => (Sight::Catalog, 110, 2),
                        _ => unreachable!(),
                    };
                    d.poll(sight, now);
                    d.counts(public, 2);
                    d.poll(sight, now);
                    d.counts(public, 2);
                    assert_eq!(d.held().installed_check.state, CheckState::Checked);
                    assert_eq!(catalog::review_facts(d.held()).1, sight == Sight::Catalog);
                }
            }
        }
    }

    #[test]
    fn catalog_updates_staggered_deadlines_ignore_a_hidden_write_recheck_at_the_public_tick() {
        let mut d = Desktop::new();
        d.poll(Sight::Hidden, 0);
        let mut replies = d.take();
        d.quiet().events.push(replies.remove(0));
        d.poll(Sight::Hidden, 0);
        let at_600 = d.armed(600);
        d.quiet().events.extend(replies);
        d.poll(Sight::Hidden, 100);
        d.write_recheck();
        d.poll(Sight::Hidden, 110);
        d.counts(1, 1);
        assert_eq!(d.held().installed_check.state, CheckState::Unread);
        d.fire(&at_600, true);
        d.poll(Sight::Hidden, 600);
        d.counts(2, 1);
        let at_700 = d.armed(700);
        d.poll(Sight::Hidden, 600);
        assert_eq!(d.held().installed_check.state, CheckState::Unread);
        d.fire(&at_600, false);
        d.fire(&at_700, true);
        d.poll(Sight::Hidden, 700);
        d.counts(2, 2);
        d.armed(1200);
    }

    #[test]
    fn catalog_updates_sight_and_link_changes_retire_answers_before_the_next_request() {
        for (start, switch) in [
            (Sight::Hidden, Sight::Catalog),
            (Sight::Catalog, Sight::Hidden),
            (Sight::Catalog, Sight::ListOnly),
            (Sight::ListOnly, Sight::Catalog),
        ] {
            let mut d = Desktop::new();
            d.poll(start, 0);
            let mut old = d.take();
            d.quiet().events.push(old.remove(0));
            d.poll(start, 0);
            let visit = d.held().local.watch.visit;
            d.poll(switch, 1);
            let fresh = d.take();
            d.counts(1, 2);
            d.quiet().events.extend(old);
            d.quiet().events.push(CatalogEvent::Local(resync(visit)));
            let version = Shown::version(&d.app.data.cloud_catalog);
            assert!(!d.poll(switch, 1));
            assert_eq!(Shown::version(&d.app.data.cloud_catalog), version);
            assert!(d.held().local.out());
            assert!(d.held().local.complete_in.is_none());
            d.quiet().events.extend(fresh);
            d.poll(switch, 2);
            assert_eq!(d.held().installed_check.state, CheckState::Checked);
            assert_eq!(catalog::review_facts(d.held()).1, switch != Sight::Hidden);
            d.poll(Sight::Hidden, 3);
            d.counts(1, 2);
        }

        for old_before_reconnect in [false, true] {
            let mut d = Desktop::new();
            d.poll(Sight::Catalog, 0);
            d.poll(Sight::Catalog, 0);
            d.press();
            d.poll(Sight::Catalog, 10);
            let mut old = d.take();
            d.quiet().events.push(old.remove(0));
            let visit = d.held().local.watch.visit;
            old.push(CatalogEvent::Local(resync(visit)));
            let mut deliver = |d: &mut Desktop| d.quiet().events.append(&mut old);
            d.app.data.sign_ins_transport_epoch = Some(0);
            d.poll(Sight::Catalog, 11);
            if old_before_reconnect {
                deliver(&mut d);
                assert!(!d.poll(Sight::Catalog, 11));
                assert!(!d.held().local.out());
            }
            assert_eq!(d.held().installed_check.state, CheckState::Unread);
            assert!(d.held().local.complete_in.is_none());
            d.app.data.sign_ins_transport_epoch = Some(2);
            d.poll(Sight::Catalog, 12);
            let fresh = d.take();
            if !old_before_reconnect {
                deliver(&mut d);
                assert!(!d.poll(Sight::Catalog, 12));
                assert!(d.held().local.out());
                assert!(d.held().local.complete_in.is_none());
            }
            assert_eq!(catalog::review_facts(d.held()).0, Some(2));
            d.quiet().events.extend(fresh);
            d.poll(Sight::Catalog, 12);
            assert!(catalog::review_facts(d.held()).1);
            d.counts(2, 3);
        }
    }

    #[test]
    fn catalog_updates_hiding_replaces_an_outstanding_manual_verification_once() {
        let mut d = Desktop::new();
        d.two_windows();
        d.poll(Sight::Catalog, 0);
        d.poll(Sight::Catalog, 0);
        let (stop, mut stopped) = oneshot::channel();
        d.quiet().local.watch.stop = Some(stop);

        d.press();
        d.poll(Sight::Catalog, 10);
        let old = d.take();
        let current = catalog::review_facts(d.held());
        assert!(current.1);
        d.counts(2, 2);

        d.app.windows.remove(crate::state::FIRST);
        assert!(!d.poll(Sight::Catalog, 10));
        d.counts(2, 2);
        assert_eq!(catalog::review_facts(d.held()), current);
        assert!(matches!(
            stopped.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));

        d.quiet().events.extend(old);
        d.poll(Sight::Hidden, 11);
        assert!(matches!(
            stopped.try_recv(),
            Err(oneshot::error::TryRecvError::Closed)
        ));
        d.counts(2, 3);
        assert_eq!(d.held().installed_check.state, CheckState::Reading);
        assert_eq!(d.held().installed_check.completed, 1);
        d.poll(Sight::Hidden, 11);
        d.counts(2, 3);
        assert_eq!(d.held().installed_check.state, CheckState::Checked);
        assert!(!catalog::review_facts(d.held()).1);
    }

    fn public_rows() -> Vec<Value> {
        serde_json::from_slice::<Value>(&fixture().body).unwrap()["packages"]
            .as_array()
            .unwrap()
            .clone()
    }

    fn page(etag: &str, rows: &[Value], cursor: Option<&str>) -> Reply {
        Reply {
            status: 200,
            etag: Some(etag.into()),
            body: serde_json::to_vec(
                &json!({"schema":"ck-catalog-browse/v1", "packages": rows, "cursor":cursor}),
            )
            .unwrap(),
        }
    }

    #[test]
    fn updates_use_complete_answers_even_if_the_page_opens_later() {
        use alfonso_core::panes::settings::updates::{Section, Updates};
        use alfonso_core::wire::updates::Report;
        use std::{cell::Cell, rc::Rc};

        let mut d = Desktop::new();
        d.two_windows();
        let clock = Rc::new(Cell::new(700_000_000));
        d.app.test_clock = Some(clock.clone());
        let releases = ["a-root", "c-leaf", "b-shared"].map(|short| {
            json!({
                "name":format!("@cortexkit/{short}"), "kind":"skill", "latest_version":"2.0.0",
                "title": "Shared title", "summary":"A skill.", "first_party":true,
                "published_at":"2026-12-06T09:00:00Z"
            })
        });
        let inventory = |index: usize| {
            let all: Vec<Value> = serde_json::from_str(include_str!(
                "../../../../fixtures/catalog-installed-v1/structure.json"
            ))
            .unwrap();
            Ok(serde_json::to_vec(&all[index]["reply"]).unwrap())
        };
        d.public_replies([Ok(page("one", &releases, None))]);
        d.calls.lock().unwrap().installed_reply = Some(inventory(1));
        d.poll(Sight::Hidden, 0);
        let mut first = d.take();
        assert_eq!(first.len(), 2);
        let last = first.pop().unwrap();
        d.quiet().events = first;
        d.poll(Sight::Hidden, 1);
        clock.set(800_000_000);
        d.quiet().events.push(last);
        d.poll(Sight::Hidden, 2);
        d.counts(1, 1);
        assert!(!catalog::refresh_updates(&mut d.app));
        assert_eq!(d.held().public_check.checked_at, Some(700_000_000));
        assert_eq!(d.held().installed_check.checked_at, Some(800_000_000));
        // Both checked lists are still held, though no page has shown them.
        assert_eq!(d.held().public_check.state, CheckState::Checked);
        assert_eq!(d.held().installed_check.state, CheckState::Checked);
        let public = d.held().packages.as_ref().expect("the public list");
        assert_eq!(
            public.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            [
                "@cortexkit/a-root",
                "@cortexkit/c-leaf",
                "@cortexkit/b-shared"
            ]
        );
        assert!(d.held().installed.as_ref().unwrap().read().is_some());

        clock.set(1_200_000_000);
        *d.app.data.updates = Some(crate::panes::settings::UpdatesSource {
            opening: None,
            facts: Updates {
                checked_at: None,
                own: Default::default(),
                computer: Section::Checking,
                catalog: Section::Checking,
            },
            installs: false,
            record: Some(Rc::new(|_, _, _| panic!("a list refresh must not act"))),
        });
        let report =
            serde_json::from_str(include_str!("../../../../fixtures/updates-v1/ck-held.json"))
                .unwrap();
        d.app.data.software.0 = Report::Snapshot(Arc::new(subc_client_rs::UpdatesStatus::new(
            Some(report),
            false,
        )));
        assert!(catalog::refresh_updates(&mut d.app));
        let facts = &d.app.data.updates.as_ref().unwrap().facts;
        assert_eq!(facts.checked_at, None);
        let Section::Known(software) = &facts.computer else {
            panic!("lost the checked software")
        };
        assert_eq!(software.pending.len(), 1);
        assert_eq!(software.skipped.len(), 2);
        assert_eq!(facts.catalog, Section::Unavailable);
        let version = Shown::version(&d.app.data.updates);
        assert!(!catalog::refresh_updates(&mut d.app));
        assert_eq!(Shown::version(&d.app.data.updates), version);
        d.counts(1, 1);

        // The source is not on a current local link. Pressing refresh cannot
        // reuse the public comparison or fetch either list for Updates.
        d.press();
        d.poll(Sight::Hidden, 10);
        d.poll(Sight::Hidden, 11);
        assert!(!catalog::refresh_updates(&mut d.app));
        assert!(d.held().installed.as_ref().unwrap().read().is_some());
        let facts = &d.app.data.updates.as_ref().unwrap().facts;
        assert_eq!(facts.catalog, Section::Unavailable);
        assert!(
            facts.title_entry(),
            "the software update is still available"
        );
        d.app.data.software.0 = Report::Unavailable;
        // The reports' watch ended: what the last report said still stands.
        assert!(!catalog::refresh_updates(&mut d.app));
        let facts = &d.app.data.updates.as_ref().unwrap().facts;
        assert_eq!(facts.checked_at, None);
        assert!(matches!(facts.computer, Section::Known(_)));
        assert!(facts.title_entry());
        d.counts(1, 1);
    }

    #[test]
    fn catalog_updates_scheduled_page_failure_keeps_rows_and_visit_display_until_a_success() {
        for sight in [Sight::Catalog, Sight::ListOnly] {
            for failed_visit in [false, true] {
                let mut d = Desktop::new();
                d.poll(sight, 0);
                d.poll(sight, 0);
                let rows = d.held().packages.clone().unwrap();
                let mut due = 600;
                if failed_visit {
                    d.public_replies([Err("visit failed".into())]);
                    d.quiet().again = true;
                    d.poll(sight, 10);
                    d.poll(sight, 10);
                    due += 10;
                }
                let display = if failed_visit {
                    Reading::Failed
                } else {
                    Reading::Idle
                };
                let novel = &public_rows()[1..2];
                d.public_replies([
                    Ok(page("new-first", novel, Some("next"))),
                    Err("second page failed".into()),
                ]);
                d.poll(sight, due);
                let mut delayed = d.take();
                assert_eq!(d.held().list, display);
                assert_eq!(d.held().public_check.state, CheckState::Reading);
                assert_eq!(d.held().packages.as_ref(), Some(&rows));
                assert!(
                    d.held()
                        .check_wake
                        .as_ref()
                        .is_none_or(|wake| wake.deadline > d.time(due))
                );
                d.quiet().events.append(&mut delayed);
                d.poll(sight, due + 4);
                assert_eq!(d.held().public_check.state, CheckState::Failed);
                assert_eq!(d.held().list, display);
                assert_eq!(d.held().last_public_success, Some(d.time(0)));
                assert_eq!(d.held().packages.as_ref(), Some(&rows));
                assert_eq!(d.held().public_check.deadline, Some(d.time(due + 604)));
                d.poll(sight, due + 5);
                d.counts(3 + usize::from(failed_visit), 2);

                d.poll(sight, due + 604);
                d.poll(sight, due + 604);
                assert_eq!(d.held().list, Reading::Idle);
                assert_eq!(d.held().public_check.state, CheckState::Checked);
                assert_eq!(d.held().last_public_success, Some(d.time(due + 604)));
                let etag = fixture().etag;
                let mut gets = vec![(FIRST_PAGE, None)];
                if failed_visit {
                    gets.push((FIRST_PAGE, etag.as_deref()));
                }
                gets.extend([
                    (FIRST_PAGE, etag.as_deref()),
                    (NEXT_PAGE, None),
                    (FIRST_PAGE, etag.as_deref()),
                ]);
                d.gets(&gets);
            }
        }
    }

    #[test]
    fn catalog_updates_visit_and_try_again_join_a_scheduled_walk_and_show_its_result() {
        for visit in [false, true] {
            for failed in [false, true] {
                let mut d = Desktop::new();
                let initial = if visit { Sight::Hidden } else { Sight::Catalog };
                d.poll(initial, 0);
                d.poll(initial, 0);
                if failed {
                    d.public_replies([Err("scheduled walk failed".into())]);
                }
                d.poll(initial, 600);
                let mut events = d.take();
                let answer = events.remove(0);
                assert!(matches!(answer, CatalogEvent::List(..)));
                d.quiet().events.extend(events);
                assert_eq!(d.held().list, Reading::Idle);
                if !visit {
                    d.quiet().again = true;
                }
                d.poll(Sight::Catalog, 601);
                assert_eq!(d.held().list, Reading::Out);
                let installed = if visit { 3 } else { 2 };
                d.counts(2, installed);
                d.quiet().events.push(answer);
                d.poll(Sight::Catalog, 602);
                let display = if failed {
                    Reading::Failed
                } else {
                    Reading::Idle
                };
                assert_eq!(d.held().list, display);
                d.counts(2, installed);
            }
        }
    }

    #[test]
    fn catalog_updates_public_completeness_rechecks_conflicts_on_every_walk() {
        let rows = public_rows();
        for same_page in [false, true] {
            for field in ["extra", "summary", "title"] {
                let mut d = Desktop::new();
                let first = rows[0].clone();
                let mut duplicate = first.clone();
                duplicate[field] = json!("Different text");
                let decoded_conflict = field != "extra";
                let expected = if decoded_conflict {
                    CheckState::Incomplete
                } else {
                    CheckState::Checked
                };
                if same_page {
                    d.public_replies([Ok(page("a", &[first, duplicate], None))]);
                } else {
                    d.public_replies([
                        Ok(page("a", &[first], Some("next"))),
                        Ok(page("b", &[duplicate], None)),
                    ]);
                }
                for now in [0, 600] {
                    if now > 0 {
                        d.public_replies(
                            std::iter::repeat_with(|| Ok(replay())).take(if same_page {
                                1
                            } else {
                                2
                            }),
                        );
                    }
                    d.poll(Sight::Hidden, now);
                    d.poll(Sight::Hidden, now);
                    assert_eq!(d.held().public_check.state, expected);
                    assert_eq!(
                        d.held().last_public_success,
                        (!decoded_conflict).then(|| d.time(now))
                    );
                    let kept = d.held().packages.as_ref().unwrap();
                    assert_eq!(kept.len(), 1);
                    assert_eq!(kept[0].title.as_deref(), rows[0]["title"].as_str());
                    assert_eq!(
                        kept[0].summary,
                        rows[0]["summary"].as_str().unwrap(),
                        "browse keeps the first row"
                    );
                }
                if !same_page {
                    d.public_replies([Ok(replay()), Ok(page("c", &rows[1..2], None))]);
                    d.poll(Sight::Hidden, 1200);
                    d.poll(Sight::Hidden, 1200);
                    assert_eq!(d.held().public_check.state, CheckState::Checked);
                    assert_eq!(d.held().last_public_success, Some(d.time(1200)));
                    assert_eq!(d.held().packages.as_ref().unwrap().len(), 2);
                    d.gets(&[
                        (FIRST_PAGE, None),
                        (NEXT_PAGE, None),
                        (FIRST_PAGE, Some("a")),
                        (NEXT_PAGE, Some("b")),
                        (FIRST_PAGE, Some("a")),
                        (NEXT_PAGE, Some("b")),
                    ]);
                } else {
                    d.gets(&[(FIRST_PAGE, None), (FIRST_PAGE, Some("a"))]);
                }
            }
        }
    }

    #[test]
    fn catalog_updates_public_missing_pages_fail_and_skipped_rows_survive_replay() {
        let mut d = Desktop::new();
        let row = public_rows().remove(1);
        d.public_replies([
            Ok(page("a", std::slice::from_ref(&row), Some("next"))),
            Ok(replay()),
        ]);
        d.poll(Sight::Hidden, 0);
        d.poll(Sight::Hidden, 0);
        assert_eq!(d.held().public_check.state, CheckState::Failed);
        assert!(d.held().packages.is_none());
        assert!(d.held().last_public_success.is_none());
        d.poll(Sight::Hidden, 600);
        d.poll(Sight::Hidden, 600);
        assert_eq!(d.held().public_check.state, CheckState::Checked);
        assert!(d.held().packages.as_ref().unwrap().len() > 1);
        let etag = fixture().etag;
        for (now, reply) in [
            (
                1200,
                page(
                    "partial",
                    &[row.clone(), json!({"name":"missing kind"})],
                    None,
                ),
            ),
            (1800, replay()),
        ] {
            d.public_replies([Ok(reply)]);
            d.poll(Sight::Hidden, now);
            d.poll(Sight::Hidden, now);
            assert_eq!(d.held().public_check.state, CheckState::Incomplete);
            assert_eq!(d.held().last_public_success, Some(d.time(600)));
            let kept = d.held().packages.as_ref().unwrap();
            assert_eq!(kept.len(), 1);
            assert_eq!(kept[0].name, row["name"].as_str().unwrap());
        }
        d.gets(&[
            (FIRST_PAGE, None),
            (NEXT_PAGE, None),
            (FIRST_PAGE, None),
            (FIRST_PAGE, etag.as_deref()),
            (FIRST_PAGE, Some("partial")),
        ]);
    }

    #[test]
    fn catalog_updates_installed_completeness_and_verification_use_both_decoders() {
        let mut skipped = installed_fixture(2);
        skipped["result"]["packages"][1]
            .as_object_mut()
            .unwrap()
            .remove("publisher");
        let mut readiness_failed = installed_fixture(2);
        readiness_failed["result"]["packages"][1]["here"] = json!(17);
        // A skill pinned from GitHub, as Entorhinal's tagged sample serves
        // it: no publisher, and both readers keep it.
        let github: Vec<Value> = serde_json::from_str(include_str!(
            "../../../../fixtures/catalog-github-skills-v1/install.json"
        ))
        .unwrap();
        let github = github
            .iter()
            .find(|one| one["case"] == "installed")
            .unwrap();
        let github: Value = serde_json::from_str(github["reply_bytes"].as_str().unwrap()).unwrap();
        let mut with_github = installed_fixture(2);
        with_github["result"]["packages"]
            .as_array_mut()
            .unwrap()
            .push(github["result"]["packages"][0].clone());
        for (answer, state, count) in [
            (
                Ok(serde_json::to_vec(&installed_fixture(3)).unwrap()),
                CheckState::Checked,
                Some(2),
            ),
            (
                Ok(serde_json::to_vec(&with_github).unwrap()),
                CheckState::Checked,
                Some(3),
            ),
            (
                Ok(serde_json::to_vec(&skipped).unwrap()),
                CheckState::Incomplete,
                Some(1),
            ),
            (
                Ok(serde_json::to_vec(&readiness_failed).unwrap()),
                CheckState::Incomplete,
                Some(2),
            ),
            (
                Err(CallError::NotSent("disconnected".into())),
                CheckState::Failed,
                Some(2),
            ),
            (
                Err(CallError::Module(ErrorBody::new(
                    "unknown_method",
                    "not offered",
                ))),
                CheckState::Failed,
                None,
            ),
        ] {
            let mut d = Desktop::new();
            d.two_windows();
            d.poll(Sight::Catalog, 0);
            d.poll(Sight::Catalog, 0);
            assert_eq!(d.held().installed_check.state, CheckState::Checked);
            let original = d.held().installed.clone();
            let current = catalog::review_facts(d.held());
            assert!(
                current.1,
                "two versions are complete without a watch marker"
            );
            assert!(d.held().local.watch.stop.is_none());
            let failed = matches!(answer, Err(CallError::NotSent(_)));
            d.calls.lock().unwrap().installed_reply = Some(answer);
            d.press(); // a manual read coinciding with the installed deadline
            d.poll(Sight::Catalog, 600);
            assert_eq!(catalog::review_facts(d.held()), current);
            d.counts(2, 2);
            d.poll(Sight::Catalog, 605);
            assert_eq!(d.held().installed_check.state, state);
            assert_eq!(d.held().installed_check.deadline, Some(d.time(1205)));
            let facts = catalog::review_facts(d.held());
            assert_ne!(facts.2, current.2, "the old press's revision must retire");
            assert_eq!(facts.1, state == CheckState::Checked);
            let installed = d.held().installed.as_ref().unwrap();
            assert_eq!(installed.read().map(Vec::len), count);
            if failed {
                assert_eq!(d.held().installed, original);
            } else if count.is_none() {
                assert_eq!(*installed, Answer::NotYet);
            }
            assert!(!d.poll(Sight::Catalog, 606));
            d.counts(2, 2);
        }
    }
    fn skill_review(attempts: &Attempts) -> Opened {
        let route = catalog::reviews::HERE.to_owned();
        let (mut review, asked) = Opened::open(
            Opening {
                route: route.clone(),
                operation: Operation::Add,
                package: "@example/hello-skill".into(),
                version: "1.0.0".into(),
                id: 1,
            },
            Noun::Package,
            attempts,
        );
        let recorded: Vec<Value> = serde_json::from_str(include_str!(
            "../../../../fixtures/catalog-review-v2/plain-skill.json"
        ))
        .unwrap();
        let bytes = recorded
            .iter()
            .find(|row| row["case"] == "phone-prepare-skill")
            .unwrap()["reply_bytes"]
            .as_str()
            .unwrap()
            .as_bytes()
            .to_vec();
        review.prepared(
            &Answered { route, opening: 1 },
            asked.unwrap().ticket,
            super::super::review::review_reply(Op::CatalogReviewPrepare, Ok(bytes)),
            attempts,
            &mut || "recorded-key".to_owned(),
        );
        review
    }

    fn review_now(d: &Desktop) -> Now<'_> {
        let held = d.held();
        let (connection, current, revision) = catalog::review_facts(held);
        Now {
            origin: None,
            connection,
            inventory: Inventory {
                current,
                revision,
                answer: held.installed.as_ref(),
            },
        }
    }

    #[test]
    fn catalog_updates_press_drawn_in_catalog_is_stale_after_hiding_on_the_same_link() {
        let mut d = Desktop::new();
        d.app.data.sign_ins_transport_epoch = Some(3);
        d.poll(Sight::Catalog, 0);
        d.poll(Sight::Catalog, 0);
        let attempts = &mut Attempts::default();
        let mut review = skill_review(attempts);
        let facts = catalog::review_facts(d.held());
        let before = review_now(&d);
        assert!(review.view(attempts, &before).confirm.unwrap().enabled);
        let press = review.drawn(attempts, &before);

        d.poll(Sight::Catalog, 600);
        assert_eq!(catalog::review_facts(d.held()), facts);
        d.poll(Sight::Catalog, 600);
        assert_eq!(catalog::review_facts(d.held()), facts);

        assert!(matches!(d.held().local.link, Some(Link::Test(Some(3)))));
        d.poll(Sight::Hidden, 601);
        assert!(matches!(d.held().local.link, Some(Link::Test(Some(3)))));
        let after = review_now(&d);
        assert!(matches!(
            review.dispatch(&press, &after, attempts, |_| panic!(
                "the stale press reached the gate"
            )),
            Err(Refusal::Stale)
        ));
        assert!(
            review.reviewed().is_some(),
            "hiding must not end the review"
        );
        d.counts(2, 2);
    }

    #[test]
    fn catalog_updates_marker_with_a_verification_out_disables_the_other_windows_review() {
        use crate::dialog::Dialog;
        use crate::panes::catalog::review as pane;

        fn other_review(d: &Desktop) -> &Opened {
            let other = d.app.windows.id_of(Some("secondary"));
            &pane::opened(&d.app, other)
                .expect("the other window's review")
                .dialog
        }

        for manual in [false, true] {
            let mut d = Desktop::new();
            d.two_windows();
            d.poll(Sight::Catalog, 0);
            d.poll(Sight::Catalog, 0);
            let (stop, stopped) = oneshot::channel();
            // A watch task can be silent or have ended without reporting
            // a change to the installed list.
            let _silent = manual.then_some(stopped);
            d.quiet().local.watch.stop = Some(stop);
            let mut attempts = Attempts::default();
            let review = pane::Opened::scene(skill_review(&attempts));
            *d.app.windows.get_mut(Some("secondary")).dialog =
                Some(Dialog::CatalogReview(Box::new(review)));
            let before = review_now(&d);
            assert!(
                other_review(&d)
                    .view(&attempts, &before)
                    .confirm
                    .unwrap()
                    .enabled
            );
            let press = other_review(&d).drawn(&attempts, &before);

            if manual {
                d.press();
            }
            d.poll(Sight::Catalog, 600);
            d.counts(2, 2);
            assert!(
                other_review(&d)
                    .view(&attempts, &review_now(&d))
                    .confirm
                    .unwrap()
                    .enabled
            );
            let reply = d.take();
            let visit = d.held().local.watch.visit;
            let version = Shown::version(&d.app.data.cloud_catalog);
            d.quiet().events.push(CatalogEvent::Local(resync(visit)));
            assert!(d.poll(Sight::Catalog, 601));
            assert_ne!(Shown::version(&d.app.data.cloud_catalog), version);
            assert!(
                !other_review(&d)
                    .view(&attempts, &review_now(&d))
                    .confirm
                    .is_some_and(|control| control.enabled)
            );
            let Some(Dialog::CatalogReview(mut review)) =
                d.app.windows.get_mut(Some("secondary")).dialog.take()
            else {
                panic!("the other window's review is still open");
            };
            assert!(matches!(
                review
                    .dialog
                    .dispatch(&press, &review_now(&d), &mut attempts, |_| panic!(
                        "the invalidated press reached the gate"
                    )),
                Err(Refusal::Unverified)
            ));
            let version = Shown::version(&d.app.data.cloud_catalog);
            d.quiet().events.push(CatalogEvent::Local(resync(visit)));
            assert!(!d.poll(Sight::Catalog, 602));
            assert_eq!(Shown::version(&d.app.data.cloud_catalog), version);
            d.counts(2, 2);
            d.quiet().events.extend(reply);
            d.poll(Sight::Catalog, 603);
            d.counts(2, 3);
            assert!(!catalog::review_facts(d.held()).1);
            d.poll(Sight::Catalog, 604);
            d.counts(2, 3);
            assert!(catalog::review_facts(d.held()).1);
        }
    }
}

const PACKAGE: &str = "@cortexkit/flow";

#[derive(Default)]
struct Daemon {
    reply: usize,
    requests: Vec<Op>,
}

struct Play {
    app: App,
    daemon: Arc<Mutex<Daemon>>,
    watch: Vec<Value>,
    now: Instant,
}

impl Play {
    fn new() -> Self {
        let readiness: Vec<Value> = serde_json::from_str(include_str!(
            "../../../../fixtures/catalog-installed-v1/readiness.json"
        ))
        .unwrap();
        let watch: Vec<Value> = serde_json::from_str(include_str!(
            "../../../../fixtures/catalog-installed-v1/watch.json"
        ))
        .unwrap();
        let mut app = App::with_config(
            crate::state::Options {
                sample: true,
                ..Default::default()
            },
            None,
            true,
        );
        let daemon = Arc::new(Mutex::new(Daemon::default()));
        let replies = daemon.clone();
        Shown::quiet(&mut app.data.cloud_catalog).calls = Some(Arc::new(move |request| {
            let mut replies = replies.lock().unwrap();
            replies.requests.push(request.op());
            let body = match request.op() {
                Op::CatalogInstalled => {
                    let record = &readiness[replies.reply];
                    assert_eq!(request.params(), &record["request"]);
                    record["reply"].clone()
                }
                Op::CatalogUsedBy => {
                    assert_eq!(request.params(), &json!({"package": PACKAGE}));
                    let users: Vec<_> = readiness[replies.reply]["reply"]["result"]["packages"][0]
                        ["used_by"]["projects"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|project| {
                            json!({
                                "user": { "kind": "project", "id": project },
                                "owner": "entorhinal", "detach": "refuse"
                            })
                        })
                        .collect();
                    json!({"result":{"package":PACKAGE, "users": users}})
                }
                op => panic!("unexpected call {op:?}"),
            };
            Ok(serde_json::to_vec(&body).unwrap())
        }));
        Self {
            app,
            daemon,
            watch,
            now: Instant::now(),
        }
    }

    fn held(&self) -> &Held {
        Shown::peek(&self.app.data.cloud_catalog)
    }

    fn queue(&mut self, event: CatalogEvent) {
        Shown::quiet(&mut self.app.data.cloud_catalog)
            .events
            .push(event);
    }

    fn take(&mut self) -> Vec<CatalogEvent> {
        std::mem::take(&mut Shown::quiet(&mut self.app.data.cloud_catalog).events)
    }

    fn resync(&mut self, index: usize, visit: u64) {
        assert_eq!(self.watch[0]["frames"][index]["body"]["kind"], "resync");
        self.queue(CatalogEvent::Local(resync(visit)));
    }

    fn step(&mut self, sight: Sight, picked: &[String]) -> bool {
        sync_to(&mut self.app, sight);
        let changed = catalog::arrivals(&mut self.app, self.now);
        poll(&mut self.app, picked);
        changed
    }

    fn reply(&self, index: usize) {
        self.daemon.lock().unwrap().reply = index;
    }

    fn requests(&self, expected: &[Op]) {
        assert_eq!(
            self.daemon.lock().unwrap().requests,
            expected,
            "catalog reads sent"
        );
    }
}

#[test]
fn install_after_a_notice_requires_a_successful_refresh_even_on_the_same_connection() {
    use crate::panes::catalog::{
        review,
        review_scenes::{self, Look},
    };
    use crate::screen_tests::{click, rect_of, settle, window_of};
    use alfonso_core::gate::Gate;

    // The readiness reader can still name this skill, but the browse list
    // drops the row because its publisher is missing. It isn't absent.
    let partial = json!({"result":{"packages":[{
        "kind":"skill", "name":"@example/hello-skill", "version":"1.0.0",
        "pinned":true, "here":"active", "used_by":{"agents":[], "projects":[]}
    }]}});
    for (case, refresh) in [
        ("unchanged", None),
        ("row omitted", Some(serde_json::to_vec(&partial).unwrap())),
        ("unreadable reply", Some(b"not a list".to_vec())),
    ] {
        let mut rt = window_of((1280., 800.));
        let sent = Arc::new(Mutex::new(Vec::new()));
        let calls = sent.clone();
        let expected = usize::from(refresh.is_none());
        rt.update(move |s, _| {
            review_scenes::recorded(s, Look::Skill);
            // Both the notice and its answer arrive before the first frame
            // of the review. No intervening draw can invalidate it for us.
            assert!(catalog::review_facts(&s.data.cloud_catalog).1);
            if let Some(bytes) = refresh {
                catalog::local_scene(s, bytes);
            }
            let held = Shown::quiet(&mut s.data.cloud_catalog);
            let before = held.local.revision;
            held.events
                .push(CatalogEvent::Local(resync(held.local.watch.visit)));
            catalog::scene_settle(s);
            assert_eq!(s.data.cloud_catalog.local.revision, before + 2);
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            Shown::quiet(&mut s.data.cloud_catalog).calls = Some(Arc::new(move |request| {
                calls.lock().unwrap().push(request.op());
                Err(CallError::NotSent("test recorder".into()))
            }));
        });
        settle(&mut rt, 3);
        rt.frame(1.);
        crate::gate::take_authorized();
        if let Some(rect) = rect_of(&rt, review::INSTALL) {
            click(&mut rt, rect);
        }
        settle(&mut rt, 3);
        let approved = sent
            .lock()
            .unwrap()
            .iter()
            .filter(|op| **op == Op::CatalogReviewApply)
            .count();
        assert_eq!(
            (approved, crate::gate::take_authorized().len()),
            (expected, expected),
            "{case}"
        );
        if expected == 0 {
            assert!(
                crate::screen_tests::top_of(&rt, "Check the installed version before continuing.")
                    .is_some(),
                "{case}"
            );
        }
    }
}

#[test]
fn a_failed_refresh_keeps_the_list_but_cannot_authorize_the_next_install() {
    let mut play = Play::new();
    play.step(Sight::Catalog, &[]);
    play.step(Sight::Catalog, &[]);
    let generation = play.held().local.generation;
    let visit = play.held().local.watch.visit;
    let installed = play.held().installed.clone().expect("the first reply");
    assert!(installed.read().is_some());
    assert!(catalog::review_facts(play.held()).1);
    assert!(matches!(play.held().readiness_here, Some(Ok(_))));

    play.resync(0, visit);
    play.step(Sight::Catalog, &[]);
    assert!(!catalog::review_facts(play.held()).1);
    let pending = play.take();
    assert_eq!(pending.len(), 1);
    play.queue(CatalogEvent::Local(Event::Installed(
        generation,
        Answer::Failed,
        None,
    )));
    play.step(Sight::Catalog, &[]);
    assert_eq!(play.held().installed.as_ref(), Some(&installed));
    assert!(
        !catalog::review_facts(play.held()).1,
        "a failed refresh made the old list current"
    );
    assert!(play.held().readiness_here.is_none());
    play.step(Sight::Catalog, &[]);
    play.requests(&[Op::CatalogInstalled; 2]);

    // The next successful answer can agree with the first one byte for byte.
    play.resync(0, visit);
    play.step(Sight::Catalog, &[]);
    play.step(Sight::Catalog, &[]);
    assert!(catalog::review_facts(play.held()).1);
    assert_eq!(play.held().installed.as_ref(), Some(&installed));
    play.requests(&[Op::CatalogInstalled; 3]);
}

#[test]
fn the_last_window_leaving_defers_a_late_install_refresh_until_a_new_visit() {
    let mut play = Play::new();
    play.step(Sight::Catalog, &[]);
    play.step(Sight::Hidden, &[]);
    play.queue(CatalogEvent::Review(super::super::reviews::Event::Applied(
        "approved".into(),
        Box::new(alfonso_core::wire::projects::review::Reply::NoAnswer(
            subc_client_rs::CallError::OutcomeUnknown("lost".into()),
        )),
    )));
    play.step(Sight::Hidden, &[]);
    play.requests(&[Op::CatalogInstalled]);
    play.reply(4);
    play.step(Sight::Catalog, &[]);
    assert!(play.step(Sight::Catalog, &[]));
    play.requests(&[Op::CatalogInstalled, Op::CatalogInstalled]);
    assert_eq!(
        play.held().installed.as_ref().unwrap().read().unwrap()[0].version,
        "2.0.0"
    );
}

#[test]
fn a_local_readiness_notice_updates_both_kept_panes_without_changing_the_package() {
    use crate::screen_tests::{top_of, window_of};
    use Op::{CatalogInstalled as List, CatalogUsedBy as Uses};
    use alfonso_core::panes::catalog::{Pick, TITLE};
    use alfonso_core::wire::cloud_catalog::browse::Kind;

    let play = Play::new();
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        s.show_view_keyed(TITLE);
        crate::panes::catalog::scenes::fill(s);
        let held = &mut *s.data.cloud_catalog;
        let mut flow = held
            .packages
            .take()
            .unwrap()
            .into_iter()
            .find(|p| p.kind == Kind::Flow)
            .unwrap();
        flow.name = PACKAGE.into();
        flow.version = "2.0.0".into();
        held.packages = Some(vec![flow]);
        held.installed = None;
        held.calls = play.held().calls.clone();
        s.windows.first_mut().panes.catalog.pick = Some(Pick::Package(PACKAGE.into()));
    });
    let wait = |rt: &mut rune::Runtime<App>, label: &str, updating: bool| {
        let line = format!("Automation · {label}");
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        while top_of(rt, label).is_none()
            || top_of(rt, &line).is_none()
            || top_of(rt, "2.0.0 selected · 1.0.0 still active").is_some() != updating
        {
            assert!(
                Instant::now() < deadline,
                "expected {label} in both Catalog panes"
            );
            rt.frame(0.01);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    wait(&mut rt, "Status unknown", false);
    play.requests(&[List, Uses]);

    for (reply, label) in [
        (1, "Not ready yet"),
        (2, "Not ready yet"),
        (4, "Ready to use"),
    ] {
        // The first notice changes only the local state. The second keeps
        // that state but changes which version is being prepared.
        let before = Shown::version(&rt.state.data.cloud_catalog);
        play.reply(reply);
        let held = Shown::quiet(&mut rt.state.data.cloud_catalog);
        held.events
            .push(CatalogEvent::Local(resync(held.local.watch.visit)));
        rt.state.wake_for_poll();
        wait(&mut rt, label, reply == 2);
        assert_ne!(Shown::version(&rt.state.data.cloud_catalog), before);
    }
    assert!(top_of(&rt, "Not ready yet").is_none());
    play.requests(&[List, Uses, List, Uses, List, Uses, List, Uses]);
}

#[test]
fn catalog_installed_watch_rechecks_after_notices_during_a_write_refresh() {
    use Op::{CatalogInstalled as List, CatalogUsedBy as Uses};

    let mut play = Play::new();
    play.reply(2);
    let picked = [PACKAGE.to_owned(), PACKAGE.to_owned()];
    let catalog = Sight::Catalog;
    play.step(catalog, &picked);
    play.requests(&[List]);
    let visit = play.held().local.watch.visit;
    play.resync(0, visit);
    play.step(catalog, &picked);
    play.step(catalog, &picked);
    play.requests(&[List, List, Uses]);

    play.queue(CatalogEvent::Review(super::super::reviews::Event::Applied(
        "approved".into(),
        Box::new(alfonso_core::wire::projects::review::Reply::NoAnswer(
            subc_client_rs::CallError::OutcomeUnknown("lost".into()),
        )),
    )));
    play.step(catalog, &picked);
    let late_write_read = play.take();
    assert_eq!(late_write_read.len(), 1);
    play.reply(3);
    play.resync(1, visit);
    play.resync(2, visit);
    let before = Shown::version(&play.app.data.cloud_catalog);
    assert!(
        !play.step(catalog, &picked),
        "notices themselves don't redraw"
    );
    assert_eq!(Shown::version(&play.app.data.cloud_catalog), before);
    play.requests(&[List, List, Uses, List, Uses]);

    // Both reads can still be out when a reopened stream sends its first resync.
    let earlier_detail = play.take();
    play.resync(0, visit);
    play.step(catalog, &picked);
    play.requests(&[List, List, Uses, List, Uses]);
    for event in late_write_read.into_iter().chain(earlier_detail) {
        play.queue(event);
    }
    play.step(catalog, &picked);
    play.requests(&[List, List, Uses, List, Uses, List, Uses]);
    assert!(play.step(catalog, &picked));
    assert_eq!(
        play.held().installed.as_ref().unwrap().read().unwrap()[0]
            .used_by
            .projects,
        ["served-project"],
        "the list must reflect the use change even after the earlier write's read"
    );
    assert_eq!(
        play.held()
            .used_by
            .of(PACKAGE)
            .unwrap()
            .read()
            .unwrap()
            .users[0]
            .user
            .id,
        "served-project"
    );
    assert!(!play.step(catalog, &picked));
    play.requests(&[List, List, Uses, List, Uses, List, Uses]);
}

#[test]
fn catalog_installed_watch_retires_late_reads_and_notices_on_hide_or_reconnect() {
    use Op::{CatalogInstalled as List, CatalogUsedBy as Uses};

    for reconnect in [false, true] {
        let mut play = Play::new();
        let (stop, mut stopped) = oneshot::channel();
        let catalog = Sight::Catalog;
        let picked = [PACKAGE.to_owned()];
        play.reply(2);
        play.step(catalog, &picked);
        play.step(catalog, &picked);
        play.step(catalog, &picked);
        let old = play.held().local.generation;
        let visit = play.held().local.watch.visit;
        Shown::quiet(&mut play.app.data.cloud_catalog)
            .local
            .watch
            .stop = Some(stop);
        play.resync(0, visit);
        play.step(catalog, &picked);
        let delayed = play.take();
        assert_eq!(delayed.len(), 2);
        play.requests(&[List, Uses, List, Uses]);

        // More than one poll (including polls for other windows) in the
        // same visit must not replace the subscription or issue extra reads.
        play.step(catalog, &picked);
        assert_eq!(play.held().local.generation, old);
        assert!(matches!(
            stopped.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        play.requests(&[List, Uses, List, Uses]);

        if reconnect {
            play.app.data.sign_ins_transport_epoch = Some(0);
            play.step(catalog, &picked);
            play.app.data.sign_ins_transport_epoch = Some(2);
        } else {
            play.step(Sight::Hidden, &[]);
        }
        assert!(matches!(
            stopped.try_recv(),
            Err(oneshot::error::TryRecvError::Closed)
        ));
        play.requests(&[List, Uses, List, Uses]);

        play.reply(3);
        play.step(catalog, &picked);
        play.step(catalog, &picked);
        assert_ne!(play.held().local.generation, old);
        assert_eq!(
            play.held()
                .used_by
                .of(PACKAGE)
                .unwrap()
                .read()
                .unwrap()
                .users[0]
                .user
                .id,
            "served-project"
        );
        for event in delayed {
            play.queue(event);
        }
        play.resync(1, visit);
        let before = Shown::version(&play.app.data.cloud_catalog);
        assert!(
            !play.step(catalog, &picked),
            "old answers and notices can't redraw"
        );
        assert_eq!(Shown::version(&play.app.data.cloud_catalog), before);
        play.requests(&[List, Uses, List, Uses, List, Uses]);
    }
}

#[test]
fn catalog_installed_watch_keeps_the_visit_read_without_frames_and_skips_unchanged_data() {
    use Op::{CatalogInstalled as List, CatalogUsedBy as Uses};

    let mut play = Play::new();
    play.step(Sight::ListOnly, &[]);
    assert!(play.step(Sight::ListOnly, &[]));
    let picker = play.held().local.watch.visit;
    play.resync(0, picker);
    assert!(!play.step(Sight::ListOnly, &[]));
    play.requests(&[List]);

    let picked = [PACKAGE.to_owned()];
    play.step(Sight::Catalog, &picked);
    play.step(Sight::Catalog, &picked);
    // An older service refuses the stream without sending any resyncs. The
    // visit's read and the picked-package read don't depend on the stream.
    assert!(play.held().installed.as_ref().unwrap().read().is_some());
    assert!(play.held().used_by.of(PACKAGE).unwrap().read().is_some());
    assert!(!play.step(Sight::Catalog, &picked));
    play.requests(&[List, List, Uses]);

    let visit = play.held().local.watch.visit;
    let before = Shown::version(&play.app.data.cloud_catalog);
    assert!(play.held().local.current());
    play.resync(0, visit);
    // Even when the package list is identical, Install must be disabled
    // during the refresh and enabled again when the new list is complete.
    assert!(play.step(Sight::Catalog, &[]));
    assert!(!play.held().local.current());
    let checking = Shown::version(&play.app.data.cloud_catalog);
    assert_ne!(checking, before);
    assert!(play.step(Sight::Catalog, &[]));
    assert!(play.held().local.current());
    let checked = Shown::version(&play.app.data.cloud_catalog);
    assert_ne!(checked, checking);
    play.requests(&[List, List, Uses, List]);
    play.step(Sight::Catalog, &picked);
    assert!(!play.step(Sight::Catalog, &picked));
    assert_eq!(Shown::version(&play.app.data.cloud_catalog), checked);
    play.requests(&[List, List, Uses, List, Uses]);
}

/// The automatic updates switch's state is written only when a ticketed
/// read changes it, so a read repeating the same value invalidates nothing.
#[test]
fn the_switch_is_written_only_when_a_ticketed_read_changes_it() {
    let at = |log_position: u64| -> Setting {
        serde_json::from_value(serde_json::json!({
            "on": true, "log_position": log_position,
            "changed_at_ms": 100, "changed_on": "4f1c2a9e8b7d6c5f4e3a2b1c0d9e8f7a",
        }))
        .expect("a valid switch")
    };
    let accepted = ReadDisposition::Accepted {
        choices_current: false,
    };
    let mut held = Held::default();
    held.local.link = Some(Link::Test(Some(19)));
    assert!(read(&mut held, accepted, Some(&at(7))));
    assert!(!read(&mut held, accepted, Some(&at(7))));
    assert!(!read(&mut held, ReadDisposition::Discarded, Some(&at(9))));
    assert!(read(&mut held, accepted, Some(&at(8))));
    assert!(read(&mut held, ReadDisposition::Failed, None));
    assert!(!read(&mut held, ReadDisposition::Failed, None));
    assert!(read(&mut held, accepted, Some(&at(8))));
    // With no live link a read can only withdraw what is shown.
    held.local.link = None;
    assert!(read(&mut held, accepted, Some(&at(9))));
    assert_eq!(held.auto_updates.mark(None), Some(&at(8)));
    assert!(!read(&mut held, accepted, Some(&at(9))));
}

/// A read numbered as it is sent, then answered with `disposition`.
fn read(held: &mut Held, disposition: ReadDisposition, switch: Option<&Setting>) -> bool {
    let issue = held.auto_updates.issue();
    switch_read(held, issue, disposition, switch)
}

pub(super) fn test_watch_epoch(epoch: Option<u64>) -> u64 {
    epoch.unwrap_or(1)
}

impl Reads {
    pub(in super::super) fn watch_visit(&self) -> u64 {
        self.watch.visit
    }
}

pub(in super::super) fn resync(visit: u64) -> Event {
    Event::Watch(visit, 0, WatchEvent::Cursor("0123456789abcdef".into()))
}
