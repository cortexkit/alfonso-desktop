use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alfonso_core::panes::catalog::update::service::Coverage;
use alfonso_core::panes::settings::updates::{PackageUpdate, Section, Updates};
use alfonso_core::wire::Op;
use alfonso_core::wire::cloud_catalog::Reply;
use alfonso_core::wire::projects::installed_watch;
use alfonso_core::wire::updates::Report;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::{self as catalog, App, Event, Held, Shown, Wanted, local};
use crate::instance::Run;

const CHECK: &str = include_str!("../../../../fixtures/catalog-installed-v1/update-check.json");
const AVAILABLE: &str =
    include_str!("../../../../fixtures/catalog-installed-v1/update-available.json");

type Answer = Result<Vec<u8>, CallError>;

#[derive(Default)]
struct Calls {
    expected: VecDeque<(Op, Answer)>,
    checks: usize,
    inventories: usize,
    public: usize,
}

struct Desktop {
    app: App,
    calls: Arc<Mutex<Calls>>,
    now: Instant,
}

impl Desktop {
    fn new() -> Self {
        Self::with_run(Run::classify(false, false, false, false, false))
    }

    fn with_run(run: Run) -> Self {
        let mut app = App::with_clock(Default::default(), None, run, run.clock_with(true, || 0));
        *app.data.updates = Some(crate::panes::settings::UpdatesSource {
            opening: None,
            facts: Updates {
                checked_at: None,
                own: Default::default(),
                computer: Section::Checking,
                catalog: Section::Checking,
            },
            installs: false,
            record: Some(Rc::new(|_, _, _| panic!("a read cannot invoke an action"))),
        });
        app.data.sign_ins_transport_epoch = Some(19);
        let report =
            serde_json::from_str(include_str!("../../../../fixtures/updates-v1/ck-held.json"))
                .unwrap();
        app.data.software.0 = Report::Snapshot(Arc::new(subc_client_rs::UpdatesStatus::new(
            Some(report),
            false,
        )));
        let held = Shown::quiet(&mut app.data.cloud_catalog);
        held.check_eligible = true;
        held.local.test_live_epoch = Some(19);
        held.check_wakes = Some(Vec::new());
        let calls = Arc::new(Mutex::new(Calls::default()));
        let daemon = calls.clone();
        held.calls = Some(Arc::new(move |request| {
            assert_eq!(request.params(), &json!({}));
            let mut daemon = daemon.lock().unwrap();
            match request.op() {
                Op::CatalogInstalled => daemon.inventories += 1,
                Op::CatalogCheckUpdates => daemon.checks += 1,
                op => panic!("unexpected local operation: {op:?}"),
            }
            let (op, reply) = daemon
                .expected
                .pop_front()
                .expect("unexpected extra local call");
            assert_eq!(request.op(), op);
            reply
        }));
        let public = calls.clone();
        held.fetch = Some(Arc::new(move |get| {
            public.lock().unwrap().public += 1;
            assert_eq!(get.path(), "/v1/browse");
            Ok(Reply {
                status: 200,
                etag: None,
                body: br#"{"schema":"ck-catalog-browse/v1","packages":[],"cursor":null}"#.to_vec(),
            })
        }));
        Self {
            app,
            calls,
            now: Instant::now(),
        }
    }

    fn held(&self) -> &Held {
        Shown::peek(&self.app.data.cloud_catalog)
    }

    fn quiet(&mut self) -> &mut Held {
        Shown::quiet(&mut self.app.data.cloud_catalog)
    }

    fn expect(&self, op: Op, reply: Answer) {
        self.calls.lock().unwrap().expected.push_back((op, reply));
    }

    fn record(&self, case: &str) {
        let records = if matches!(
            case,
            "verified-updates" | "newer-release" | "registry-unreadable"
        ) {
            AVAILABLE
        } else {
            CHECK
        };
        let record = recording(records, case);
        assert_eq!(record["request"], json!({}));
        let reply = &record["reply"];
        let op = match record["op"].as_str().unwrap() {
            "catalog.installed" => Op::CatalogInstalled,
            "catalog.check_updates" => Op::CatalogCheckUpdates,
            name => panic!("not a local request: {name}"),
        };
        self.expect(
            op,
            if case == "agent-refused" {
                Err(CallError::Module(
                    serde_json::from_value(reply.clone()).unwrap(),
                ))
            } else {
                bytes(reply)
            },
        );
    }

    fn cursor(&mut self, seq: usize) {
        let record = recording(CHECK, "manual-watch");
        let body = &record["frames"][seq]["body"];
        assert_eq!(body["kind"], "resync");
        assert_eq!(body["cursor"]["seq"], seq);
        self.watch(local::WatchEvent::Cursor(
            body["cursor"]["incarnation"].as_str().unwrap().into(),
        ));
    }

    fn watch(&mut self, event: local::WatchEvent) {
        self.watch_seen(0, event);
    }

    fn watch_seen(&mut self, seen: u64, event: local::WatchEvent) {
        let visit = self.held().local.watch_visit();
        self.quiet()
            .events
            .push(Event::Local(local::Event::Watch(visit, seen, event)));
    }

    fn step(&mut self) {
        self.poll(Wanted::default());
    }

    fn poll(&mut self, wanted: Wanted) {
        catalog::poll_at(&mut self.app, wanted, Vec::new(), &[], self.now);
        catalog::refresh_updates(&mut self.app);
    }

    fn press(&mut self) {
        crate::source::software_updates::check_again(&mut self.app);
    }

    fn two_windows(&mut self) {
        use crate::state::window::{Opening, WindowState};
        let view = (*self.app.windows.first().view).clone();
        self.app.windows.register(
            "secondary",
            WindowState::new(Opening {
                view,
                rail_open: false,
                rail_place_rows: None,
                rail_list: Default::default(),
                focus: String::new(),
                alone: None,
                looks_only: false,
            }),
        );
    }

    fn facts(&self) -> &Updates {
        &self.app.data.updates.as_ref().unwrap().facts
    }

    /// What the service's check says now is `catalog`, last good at
    /// `checked_at`. The page shows an answer at once, and nothing of a check
    /// that runs, fails or lost its place once anything stood there.
    fn section(&self, catalog: Section<Vec<PackageUpdate>>, checked_at: Option<i64>) {
        assert_eq!(
            catalog::update_page::verdict(&self.app),
            (catalog.clone(), checked_at)
        );
        match &catalog {
            Section::Known(_) | Section::Incomplete(_) => {
                assert_eq!(self.facts().catalog, catalog);
                assert_eq!(self.facts().checked_at, checked_at);
            }
            Section::Checking | Section::Unavailable | Section::Failed(_) => {}
            Section::CutOff(_) => panic!("only this computer's own update is cut off"),
        }
    }

    fn counts(&self, checks: usize, inventories: usize, public: usize) {
        let calls = self.calls.lock().unwrap();
        assert_eq!(
            (calls.checks, calls.inventories, calls.public),
            (checks, inventories, public)
        );
        assert!(
            calls.expected.is_empty(),
            "planned calls did not reach the simulated link"
        );
    }

    fn verify_empty(&mut self) {
        self.step();
        self.record("never-checked");
        self.cursor(0);
        self.step();
        self.press();
        self.record("recent");
        self.step();
        self.record("complete-no-offer");
        self.step();
        self.step();
        self.section(Section::Known(Vec::new()), Some(600700));
        self.counts(1, 2, 0);
    }

    /// Verifies a check from a baseline read with no report: the service
    /// starts the check, and `reply` is the inventory read that shows it ran.
    fn verify_with(&mut self, reply: &Value) {
        self.step();
        self.record("never-checked");
        self.cursor(0);
        self.step();
        self.press();
        self.record("started");
        self.step();
        self.expect(Op::CatalogInstalled, bytes(reply));
        self.step();
        self.step();
    }
}

fn recording(data: &str, case: &str) -> Value {
    serde_json::from_str::<Vec<Value>>(data)
        .unwrap()
        .into_iter()
        .find(|row| row["case"] == case)
        .unwrap()
}

fn bytes(reply: &Value) -> Answer {
    Ok(serde_json::to_vec(reply).unwrap())
}

#[test]
fn a_service_check_updates_two_windows_without_a_background_request() {
    let mut d = Desktop::new();
    d.two_windows();
    d.step();
    d.record("complete-with-offer");
    d.cursor(0);
    d.step();
    d.step();
    assert!(
        catalog::discovered_updates(&d.app).unwrap().rows()[0]
            .choice()
            .is_some()
    );
    assert_eq!(d.facts().checked_at, Some(700));
    for _ in 0..6 {
        d.now += Duration::from_secs(600);
        d.step();
        d.counts(0, 1, 0);
        assert!(d.held().check_wake.is_none());
    }
    d.cursor(1);
    d.record("complete-no-offer");
    d.step();
    d.step();
    d.section(Section::Known(Vec::new()), Some(600700));
    d.counts(0, 2, 0);
    d.press();
    d.record("recent");
    d.step();
    d.counts(1, 2, 0);
    d.record("complete-no-offer");
    d.step();
    d.step();
    d.section(Section::Known(Vec::new()), Some(600700));
    d.counts(1, 3, 0);
    assert!(d.held().check_wake.is_none());
}

#[test]
fn updates_check_again_with_the_catalog_answer_held() {
    use crate::test_support::{rect_of, settle, waiting};

    let mut d = Desktop::new();
    d.step();
    d.record("complete-with-offer");
    d.cursor(0);
    d.step();
    d.step();
    assert!(matches!(d.facts().catalog, Section::Known(ref offers) if !offers.is_empty()));
    d.app.data.updates.as_mut().unwrap().record = None;
    d.record("recent");
    d.record("complete-no-offer");
    catalog::hold_test_reply(&mut d.app, Op::CatalogCheckUpdates);
    let calls = d.calls.clone();

    let mut rt = crate::app().headless_runtime((1280., 860.), rune::Env::new(false, 1.));
    rt.update(|s, tx| {
        *s = d.app;
        crate::shell::open_updates(s, tx);
    });
    settle(&mut rt, 4);
    let key = rt
        .elements()
        .into_iter()
        .find_map(|el| {
            (!el.exiting && el.label.as_deref() == Some("Check again"))
                .then_some(el.key)
                .flatten()
        })
        .expect("the Updates title has a Check again button");
    let rect = rect_of(&rt, &key).unwrap();
    rt.update(|_, tx| crate::ui::focus(tx, &key));
    settle(&mut rt, 2);
    let seen = waiting::observe(
        &mut rt,
        &key,
        |_| calls.lock().unwrap().checks == 1,
        |rt| {
            assert_eq!(rect_of(rt, &key), Some(rect));
            rt.key(rune::KeyEvent {
                key: rune::Key::Enter,
                mods: rune::Mods::default(),
            });
            settle(rt, 2);
            assert_eq!(calls.lock().unwrap().checks, 1);
            rt.update(|s, _| catalog::release_test_reply(s));
        },
        |rt| matches!(&rt.state.data.updates.as_ref().unwrap().facts.catalog, Section::Known(offers) if offers.is_empty()),
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    assert_eq!(calls.lock().unwrap().checks, 1);
}

#[test]
fn hidden_discovery_waits_for_the_service_and_repeated_manual_refresh_joins() {
    let mut d = Desktop::new();
    d.two_windows();
    d.verify_empty();
    let due = d.now + Duration::from_secs(600);
    assert!(d.held().check_wake.is_none());
    d.now = due - Duration::from_millis(1);
    d.step();
    d.counts(1, 2, 0);

    d.now = due;
    d.press();
    d.record("started");
    d.step();
    d.section(Section::Checking, None);
    d.counts(2, 2, 0);
    let hard = d.held().check_wake.as_ref().unwrap().deadline;
    d.press();
    d.record("complete-no-offer");
    d.step();
    d.counts(2, 3, 0);
    assert_eq!(d.held().check_wake.as_ref().unwrap().deadline, hard);
    d.step();
    d.section(Section::Checking, None);

    let mut reply = recording(CHECK, "complete-no-offer")["reply"].clone();
    reply["result"]["updates"]["checked_at_ms"] = json!(600701);
    d.expect(Op::CatalogInstalled, bytes(&reply));
    d.cursor(1);
    d.step();
    d.step();
    d.section(Section::Known(Vec::new()), Some(600701));
    d.counts(2, 4, 0);

    d.press();
    d.record("recent");
    d.step();
    d.section(Section::Checking, None);
    d.counts(3, 4, 0);
}

#[test]
fn catalog_visibility_does_not_retire_baseline_or_verification_reads() {
    let mut d = Desktop::new();
    let visible = Wanted {
        visible: true,
        catalog: true,
        ..Wanted::default()
    };
    d.step();
    let visit = d.held().local.watch_visit();
    d.record("never-checked");
    d.cursor(0);
    d.step();
    let baseline = d.quiet().events.pop().unwrap();
    d.poll(visible);
    d.step();
    assert_eq!(d.held().local.watch_visit(), visit);
    d.counts(0, 1, 1);

    d.quiet().events.push(baseline);
    d.press();
    d.record("recent");
    d.step();
    d.record("complete-with-offer");
    d.step();
    let verification = d.quiet().events.pop().unwrap();
    d.poll(visible);
    d.step();
    assert_eq!(d.held().local.watch_visit(), visit);
    d.counts(1, 2, 1);

    d.now += Duration::from_secs(2);
    d.quiet().events.push(verification);
    d.step();
    assert!(matches!(d.facts().catalog, Section::Known(_)));
    assert_eq!(d.facts().checked_at, Some(700));
    assert!(d.held().check_wake.is_none());
    assert!(
        catalog::discovered_updates(&d.app).unwrap().rows()[0]
            .choice()
            .is_some()
    );
    d.counts(1, 2, 1);
}

#[test]
fn a_reported_resync_retires_verification_before_the_watch_event_is_applied() {
    let mut d = Desktop::new();
    d.step();
    d.record("never-checked");
    d.cursor(0);
    d.step();
    d.press();
    d.record("started");
    d.step();
    d.record("complete-with-offer");
    d.step();
    let hard = d.held().check_wake.as_ref().unwrap().deadline;

    // The catalog reply reached the app inbox, but the watch has already
    // reported a resync that won't be drained until the next runtime poll.
    d.now += Duration::from_secs(2);
    d.quiet().local.report_notice_for_test(1);
    d.step();
    assert_eq!(
        d.held().check_wake.as_ref().unwrap().deadline,
        hard,
        "a verification read retired by a reported resync must not complete the walk"
    );
    d.section(Section::Checking, None);
    d.counts(1, 2, 0);

    let incarnation =
        recording(CHECK, "manual-watch")["frames"][1]["body"]["cursor"]["incarnation"]
            .as_str()
            .unwrap()
            .to_owned();
    d.watch_seen(1, local::WatchEvent::Cursor(incarnation));
    d.record("complete-with-offer");
    d.step();
    d.step();
    assert!(matches!(d.facts().catalog, Section::Known(_)));
    d.counts(1, 3, 0);
}

#[test]
fn a_reported_resync_withdraws_known_as_checking_before_inbox_delivery() {
    let mut d = Desktop::new();
    d.two_windows();
    d.verify_empty();
    assert!(d.held().check_wake.is_none());

    d.quiet().local.report_notice_for_test(1);
    assert!(!catalog::refresh_updates(&mut d.app));
    // A reported resync is already waiting for a fresh inventory read.
    d.section(Section::Checking, None);
    assert!(catalog::discovered_updates(&d.app).is_none());
    let version = Shown::version(&d.app.data.updates);
    assert!(!catalog::refresh_updates(&mut d.app));
    assert_eq!(Shown::version(&d.app.data.updates), version);
    d.counts(1, 2, 0);

    let record = recording(CHECK, "manual-watch");
    let cursor = &record["frames"][1]["body"]["cursor"];
    d.watch_seen(
        cursor["seq"].as_u64().unwrap(),
        local::WatchEvent::Cursor(cursor["incarnation"].as_str().unwrap().into()),
    );
    d.record("complete-no-offer");
    d.step();
    d.section(Section::Checking, None);
    d.step();
    d.section(Section::Known(Vec::new()), Some(600700));
    assert!(d.held().check_wake.is_none());
    d.counts(1, 3, 0);
}

#[test]
fn reported_watch_loss_does_not_appear_as_an_ordinary_resync() {
    for event in [
        local::WatchEvent::Interrupted,
        local::WatchEvent::Refused(installed_watch::Refusal::Denied),
    ] {
        let mut d = Desktop::new();
        d.verify_empty();
        d.quiet().local.report_continuity_loss_for_test(1);
        assert!(!catalog::refresh_updates(&mut d.app));
        d.section(Section::Unavailable, None);
        assert!(catalog::discovered_updates(&d.app).is_none());
        d.watch_seen(1, event);
        d.step();
        d.section(Section::Unavailable, None);
        d.counts(1, 2, 0);
    }
}

#[test]
fn notices_and_hidden_retirements_coalesce_after_the_outstanding_inventory() {
    let mut d = Desktop::new();
    d.verify_empty();
    assert!(d.held().check_wake.is_none());
    d.cursor(1);
    d.record("complete-with-offer");
    d.step();
    let retired = d.quiet().events.pop().unwrap();
    d.watch(local::WatchEvent::Interrupted);
    d.cursor(0);
    catalog::approval_read_invalidated_inventory(&mut d.app);
    d.step();
    d.counts(1, 3, 0);

    d.quiet().events.push(retired);
    d.record("complete-no-offer");
    d.step();
    d.section(Section::Checking, None);
    let rows = catalog::discovered_updates(&d.app).unwrap().rows();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row.inventory.offer.is_none()));
    d.step();
    d.section(Section::Known(Vec::new()), Some(600700));
    assert!(d.held().check_wake.is_none());
    d.counts(1, 4, 0);
}

#[test]
fn a_refused_check_latches_until_a_press_or_a_new_watch_incarnation() {
    for missing in [false, true] {
        let mut d = Desktop::new();
        let refuse = |d: &Desktop| {
            if missing {
                let mut reply = recording(CHECK, "agent-refused")["reply"].clone();
                reply["code"] = json!("unknown_op");
                d.expect(
                    Op::CatalogCheckUpdates,
                    Err(CallError::Module(serde_json::from_value(reply).unwrap())),
                );
            } else {
                d.record("agent-refused");
            }
        };
        d.step();
        d.record("never-checked");
        d.cursor(0);
        d.step();
        d.press();
        refuse(&d);
        d.step();
        d.record("complete-no-offer");
        d.step();
        d.step();
        d.section(Section::Unavailable, None);
        d.counts(1, 2, 0);

        d.now += Duration::from_secs(600) - Duration::from_millis(1);
        d.step();
        d.now += Duration::from_millis(1);
        d.step();
        d.now += Duration::from_secs(600);
        d.watch(local::WatchEvent::Interrupted);
        d.step();
        d.record("complete-no-offer");
        d.cursor(0);
        d.step();
        d.step();
        d.section(Section::Unavailable, None);
        assert!(d.held().check_wake.is_none());
        d.counts(1, 3, 0);

        d.press();
        refuse(&d);
        d.step();
        d.record("complete-no-offer");
        d.step();
        d.step();
        d.counts(2, 4, 0);

        d.watch(local::WatchEvent::Cursor("new-incarnation".into()));
        d.record("never-checked");
        d.step();
        assert!(catalog::discovered_updates(&d.app).is_none());
        d.press();
        d.record("recent");
        d.step();
        d.section(Section::Checking, None);
        d.counts(3, 5, 0);
    }
}

#[test]
fn reconnect_retires_the_check_reply_and_failed_initial_watch_does_not_restart() {
    let mut d = Desktop::new();
    d.verify_empty();
    d.press();
    d.record("agent-refused");
    d.step();
    let check = d.quiet().events.pop().unwrap();
    let wake = d.held().check_wake.as_ref().unwrap().token.clone();

    d.app.data.sign_ins_transport_epoch = Some(21);
    d.quiet().local.test_live_epoch = Some(21);
    d.step();
    assert!(!catalog::fire_check_wake(&mut d.app, &wake));
    let visit = d.held().local.watch_visit();
    d.watch(local::WatchEvent::Interrupted);
    d.press();
    for _ in 0..3 {
        d.step();
        d.now += Duration::from_secs(600);
        d.section(Section::Unavailable, None);
        assert_eq!(d.held().local.watch_visit(), visit);
        assert!(d.held().check_wake.is_none());
    }
    d.counts(2, 2, 0);

    d.record("never-checked");
    d.cursor(0);
    d.step();
    d.step();
    d.counts(2, 3, 0);

    d.quiet().events.push(check);
    d.press();
    d.record("recent");
    d.step();
    d.section(Section::Checking, None);
    d.counts(3, 3, 0);
}

#[test]
fn interruption_and_expiry_wait_for_a_cursor_and_the_old_check_to_drain() {
    let mut d = Desktop::new();
    d.step();
    d.record("never-checked");
    d.cursor(0);
    d.step();
    d.press();
    d.record("started");
    d.step();
    let check = d.quiet().events.pop().unwrap();
    d.watch(local::WatchEvent::Interrupted);
    d.step();
    d.section(Section::Checking, None);

    d.now += Duration::from_secs(600);
    d.step();
    d.press();
    catalog::approval_read_invalidated_inventory(&mut d.app);
    d.step();
    d.section(Section::Unavailable, None);
    d.counts(1, 1, 0);

    d.record("complete-with-offer");
    d.cursor(0);
    d.step();
    d.step();
    assert!(matches!(d.facts().catalog, Section::Known(_)));
    d.counts(1, 2, 0);

    d.quiet().events.push(check);
    d.press();
    d.record("recent");
    d.step();
    d.section(Section::Checking, None);
    d.counts(2, 2, 0);
}

#[test]
fn discovery_requires_matching_reported_and_live_epochs() {
    for reported in [Some(20), None, Some(0)] {
        let mut d = Desktop::new();
        // The simulated consumer stays at epoch 19 even when sign-ins
        // reports a different epoch or none at all.
        d.app.data.sign_ins_transport_epoch = reported;
        d.step();
        assert!(
            !local::discovery_current(&d.app),
            "reported {reported:?}, live 19"
        );

        d.cursor(0);
        d.step();
        d.section(Section::Unavailable, None);
        d.counts(0, 0, 0);

        d.press();
        d.now += Duration::from_secs(600);
        d.step();
        d.counts(0, 0, 0);
        assert!(d.held().check_wake.is_none());
    }

    let mut d = Desktop::new();
    d.verify_empty();
    assert!(local::discovery_current(&d.app));
    d.record("started");
    d.press();
    d.step();
    d.section(Section::Checking, None);
    d.counts(2, 2, 0);
}

#[test]
fn inactive_source_withdraws_known_and_discards_the_press() {
    for (epoch, allowed) in [
        (Some(0), true),
        (None, true),
        (Some(20), true),
        (Some(19), false),
    ] {
        let mut d = Desktop::new();
        d.verify_empty();
        assert!(d.held().check_wake.is_none());
        d.app.data.sign_ins_transport_epoch = epoch;
        d.quiet().check_eligible = allowed;
        assert!(!catalog::refresh_updates(&mut d.app));
        d.section(Section::Unavailable, None);
        d.press();
        d.now += Duration::from_secs(600);
        d.step();
        d.section(Section::Unavailable, None);
        assert!(matches!(d.facts().computer, Section::Known(_)));
        assert!(catalog::discovered_updates(&d.app).is_none());
        assert!(d.held().check_wake.is_none());
        assert!(d.held().check_wake.is_none());
        d.counts(1, 2, 0);

        d.app.data.sign_ins_transport_epoch = Some(21);
        d.quiet().local.test_live_epoch = Some(21);
        d.quiet().check_eligible = true;
        d.step();
        d.counts(1, 2, 0);
        d.record("never-checked");
        d.cursor(0);
        d.step();
        d.section(Section::Checking, None);
        d.counts(1, 3, 0);
    }
}

#[test]
fn look_only_sample_scripted_and_stopped_do_not_send_checks() {
    let runs = [
        Run::classify(false, false, false, false, true),
        Run::classify(true, false, false, false, false),
        Run::classify(false, false, true, false, false),
    ];
    for run in runs {
        let mut d = Desktop::with_run(run);
        d.step();
        d.press();
        d.cursor(0);
        d.step();
        d.counts(0, 0, 0);
    }

    let mut d = Desktop::new();
    d.verify_empty();
    d.record("started");
    d.press();
    d.step();
    d.section(Section::Checking, None);
    let wake = d.held().check_wake.as_ref().unwrap().token.clone();
    let transport = d.calls.clone();
    drop(d);
    assert!(!wake.fire(|| panic!("a stopped app must not wake for another check")));
    let calls = transport.lock().unwrap();
    assert_eq!((calls.checks, calls.inventories, calls.public), (2, 2, 0));
}

#[test]
fn visible_browse_and_retry_do_not_start_public_update_demand() {
    let mut d = Desktop::new();
    let picker = Wanted {
        visible: true,
        ..Wanted::default()
    };
    d.record("never-checked");
    d.poll(picker);
    d.poll(picker);
    d.section(Section::Unavailable, None);
    d.counts(0, 1, 1);
    assert!(d.held().installed.as_ref().unwrap().read().is_some());
    assert_eq!(d.held().packages.as_deref(), Some([].as_slice()));

    d.quiet().again = true;
    d.poll(picker);
    d.poll(picker);
    d.counts(0, 1, 2);
    d.now += Duration::from_secs(600);
    d.poll(picker);
    d.counts(0, 1, 2);
}

#[test]
fn picker_and_software_report_proceed_while_the_catalog_check_is_unresolved() {
    let mut d = Desktop::new();
    let picker = Wanted {
        visible: true,
        ..Wanted::default()
    };
    d.record("complete-no-offer");
    d.poll(picker);
    d.poll(picker);
    d.section(Section::Unavailable, None);
    d.counts(0, 1, 1);

    d.cursor(0);
    d.record("never-checked");
    d.poll(picker);
    d.counts(0, 2, 1);
    d.press();
    d.record("started");
    d.poll(picker);
    let check = d.quiet().events.pop().unwrap();
    d.section(Section::Checking, None);

    let current = Section::Known(Default::default());
    assert_ne!(d.facts().computer, current);
    // Stage a software watch report at the same boundary as the live feed,
    // without opening a software transport in the simulated Catalog test.
    let report = serde_json::from_str(include_str!(
        "../../../../fixtures/updates-v1/ck-current.json"
    ))
    .unwrap();
    d.app.data.software.0 = Report::Snapshot(Arc::new(subc_client_rs::UpdatesStatus::new(
        Some(report),
        false,
    )));
    d.quiet().again = true;
    d.poll(picker);
    assert_eq!(d.held().list, catalog::Reading::Out);
    d.poll(picker);
    assert_eq!(d.held().list, catalog::Reading::Idle);
    assert_eq!(d.held().packages.as_deref(), Some([].as_slice()));
    assert_eq!(d.facts().computer, current);
    d.section(Section::Checking, None);
    d.counts(1, 2, 2);

    d.quiet().events.push(check);
    d.record("complete-with-offer");
    d.poll(picker);
    d.poll(picker);
    // The pre-cursor inventory reported checked_at_ms 600700. The walk can
    // finish at 700 only because it used the inventory from after the cursor.
    assert!(matches!(d.facts().catalog, Section::Known(_)));
    assert_eq!(d.facts().checked_at, Some(700));
    d.counts(1, 3, 2);
}

#[test]
fn active_source_section_and_checked_time_follow_service_precedence() {
    let mut d = Desktop::new();
    d.step();
    d.section(Section::Unavailable, None);
    d.counts(0, 0, 0);

    d.record("complete-with-offer");
    d.cursor(0);
    d.step();
    d.section(Section::Checking, None);
    d.counts(0, 1, 0);

    // The inventory before a check cannot prove the check is complete.
    d.press();
    d.record("recent");
    d.step();
    d.section(Section::Checking, None);
    d.counts(1, 1, 0);
    d.record("complete-with-offer");
    d.step();
    d.section(Section::Checking, None);
    d.counts(1, 2, 0);
    d.step();
    let offer = PackageUpdate {
        name: "@cortexkit/maintained".into(),
        package: "@cortexkit/maintained".into(),
        from: "1.0.0".into(),
        to: "2.0.0".into(),
    };
    d.section(Section::Known(vec![offer.clone()]), Some(700));
    let old = catalog::discovered_updates(&d.app).unwrap();
    let choice = old.rows()[0].choice().unwrap().clone();

    d.record("root-added-after-check");
    d.cursor(1);
    d.step();
    d.section(Section::Checking, None);
    let stale = catalog::discovered_updates(&d.app).unwrap();
    assert_eq!(stale.coverage(), Coverage::Unknown);
    assert!(!stale.revalidate(&choice));
    d.step();
    // The check verified at 700 doesn't cover the root added after it, so
    // it is partial: the offer it did verify stays, with no checked time.
    d.section(Section::Incomplete(vec![offer.clone()]), None);
    let partial = catalog::discovered_updates(&d.app).unwrap();
    assert_eq!(
        partial.coverage(),
        Coverage::Incomplete { checked_at_ms: 700 }
    );
    let retained = partial.rows()[0].choice().unwrap();
    assert_eq!(retained.to, "2.0.0");
    assert_eq!(retained.stamp.generation, choice.stamp.generation);
    assert_eq!(retained.stamp.target, choice.stamp.target);
    assert_eq!(retained.stamp.accepted_read, choice.stamp.accepted_read + 1);
    assert!(!partial.revalidate(&choice));
    d.counts(1, 3, 0);

    let mut invalid = recording(CHECK, "complete-with-offer")["reply"].clone();
    invalid["result"]["updates"] = Value::Null;
    let absent = recording(CHECK, "never-checked")["reply"].clone();
    for (index, answer) in [
        bytes(&invalid),
        bytes(&absent),
        Err(CallError::NotSent("inventory read failed".into())),
    ]
    .into_iter()
    .enumerate()
    {
        catalog::approval_read_invalidated_inventory(&mut d.app);
        d.expect(Op::CatalogInstalled, answer);
        d.step();
        d.section(Section::Checking, None);
        d.step();
        d.section(Section::Unavailable, None);
        d.counts(1, 4 + index, 0);
    }

    catalog::approval_read_invalidated_inventory(&mut d.app);
    d.record("complete-no-offer");
    d.step();
    d.step();
    d.section(Section::Known(Vec::new()), Some(600700));
    d.counts(1, 7, 0);

    d.now += Duration::from_secs(600);
    d.press();
    d.expect(
        Op::CatalogCheckUpdates,
        bytes(&json!({"result":{"state":"unknown"}})),
    );
    d.step();
    d.section(Section::Checking, None);
    d.counts(2, 7, 0);
    d.record("complete-no-offer");
    d.step();
    d.step();
    d.section(Section::Unavailable, None);
    assert_eq!(
        catalog::discovered_updates(&d.app).unwrap().coverage(),
        Coverage::Complete {
            checked_at_ms: 600700
        }
    );
    d.counts(2, 8, 0);

    d.now += Duration::from_secs(600);
    d.press();
    d.record("agent-refused");
    d.step();
    d.section(Section::Checking, None);
    d.record("complete-no-offer");
    d.step();
    d.section(Section::Unavailable, None);
    d.step();
    d.now += Duration::from_secs(600);
    d.step();
    d.section(Section::Unavailable, None);
    d.counts(3, 9, 0);

    d.watch(local::WatchEvent::Cursor("new-incarnation".into()));
    d.record("never-checked");
    d.step();
    d.section(Section::Checking, None);
    assert!(catalog::discovered_updates(&d.app).is_none());
    d.counts(3, 10, 0);
    d.press();
    d.record("recent");
    d.step();
    let mut verified = recording(CHECK, "complete-no-offer")["reply"].clone();
    verified["result"]["updates"]["checked_at_ms"] = json!(1_000_000_001_u64);
    d.expect(Op::CatalogInstalled, bytes(&verified));
    d.step();
    d.step();
    d.section(Section::Known(Vec::new()), Some(1_000_000_000));
    d.counts(4, 11, 0);

    d.app.data.sign_ins_transport_epoch = None;
    d.step();
    d.section(Section::Unavailable, None);
    assert!(matches!(d.facts().computer, Section::Known(_)));
    assert!(catalog::discovered_updates(&d.app).is_none());
    d.counts(4, 11, 0);
}

#[test]
fn service_section_covers_verification_partial_failure_denial_and_watch_refusal() {
    let mut d = Desktop::new();
    d.step();
    d.section(Section::Unavailable, None);
    d.press();
    d.watch(local::WatchEvent::Interrupted);
    d.step();
    d.section(Section::Unavailable, None);
    d.counts(0, 0, 0);

    d.record("never-checked");
    d.cursor(0);
    d.step();
    d.section(Section::Checking, None);
    d.counts(0, 1, 0);
    d.press();
    d.record("running");
    d.step();
    d.section(Section::Checking, None);
    d.record("complete-with-offer");
    d.step();
    d.step();
    let Section::Known(list) = &d.facts().catalog else {
        panic!("expected a verified offer")
    };
    assert_eq!(list.len(), 1);
    assert_eq!(
        (&*list[0].package, &*list[0].from, &*list[0].to),
        ("@cortexkit/maintained", "1.0.0", "2.0.0")
    );
    assert_eq!(d.facts().checked_at, Some(700));
    let choice = catalog::discovered_updates(&d.app).unwrap().rows()[0]
        .choice()
        .unwrap()
        .clone();

    d.record("root-added-after-check");
    d.cursor(1);
    d.step();
    d.section(Section::Checking, None);
    let stale = catalog::discovered_updates(&d.app).unwrap();
    assert!(!stale.revalidate(&choice));
    assert_eq!(stale.coverage(), Coverage::Unknown);
    d.step();
    let Section::Incomplete(list) = &d.facts().catalog else {
        panic!("expected the verified offer of a partial check")
    };
    assert_eq!(
        list.iter().map(|one| &*one.to).collect::<Vec<_>>(),
        ["2.0.0"]
    );
    assert_eq!(d.facts().checked_at, None);
    let partial = catalog::discovered_updates(&d.app).unwrap();
    assert_eq!(
        partial.coverage(),
        Coverage::Incomplete { checked_at_ms: 700 }
    );
    assert_eq!(partial.rows()[0].choice().unwrap().to, "2.0.0");
    assert!(!partial.revalidate(&choice));
    d.counts(1, 3, 0);

    d.now += Duration::from_secs(600);
    d.press();
    d.record("agent-refused");
    d.step();
    d.record("incomplete-with-offer");
    d.step();
    d.section(Section::Unavailable, None);
    d.step();
    d.now += Duration::from_secs(601);
    d.step();
    d.counts(2, 4, 0);

    d.press();
    d.record("started");
    d.step();
    d.section(Section::Unavailable, None);
    d.expect(
        Op::CatalogInstalled,
        Err(CallError::NotSent("verification failed".into())),
    );
    d.step();
    d.section(Section::Checking, None);
    d.step();
    d.section(Section::Unavailable, None);
    assert_eq!(
        catalog::discovered_updates(&d.app).unwrap().coverage(),
        Coverage::Unknown
    );
    d.counts(3, 5, 0);

    d.watch(local::WatchEvent::Refused(installed_watch::Refusal::Denied));
    d.step();
    d.now += Duration::from_secs(600);
    d.press();
    d.step();
    d.section(Section::Unavailable, None);
    assert!(d.held().check_wake.is_none());
    d.counts(3, 5, 0);
}

#[test]
fn complete_memory_offers_remain_display_only_in_the_typed_projection() {
    for mixed in [false, true] {
        let mut d = Desktop::new();
        d.step();
        d.record("never-checked");
        d.cursor(0);
        d.step();
        d.press();
        d.record("recent");
        d.step();

        let mut reply = recording(CHECK, "complete-with-offer")["reply"].clone();
        let rows = reply["result"]["packages"].as_array_mut().unwrap();
        let mut memory = rows[0].clone();
        memory["name"] = json!("@example/memory");
        memory["kind"] = json!("memory-profile");
        if !mixed {
            rows.clear();
        }
        rows.insert(0, memory);
        d.expect(Op::CatalogInstalled, bytes(&reply));
        d.step();
        d.step();

        let offers = catalog::discovered_updates(&d.app).unwrap();
        assert_eq!(offers.coverage(), Coverage::Complete { checked_at_ms: 700 });
        assert_eq!(
            offers.rows()[0].inventory.offer.as_ref().unwrap().version,
            "2.0.0"
        );
        assert!(offers.rows()[0].choice().is_none());
        if mixed {
            let Section::Known(list) = &d.facts().catalog else {
                panic!("the selectable offer was lost")
            };
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].package, "@cortexkit/maintained");
            assert_eq!(d.facts().checked_at, Some(700));
        } else {
            d.section(Section::Unavailable, None);
        }
        d.counts(1, 2, 0);
    }
}

#[test]
fn github_row_keeps_its_identity_without_a_publisher_in_app() {
    use super::Inventory;
    use alfonso_core::wire::projects::kinds::{Answer as InstalledAnswer, Origin};

    let recorded: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../../fixtures/catalog-installed-v1/github-row.json"
    ))
    .unwrap();
    let bytes = serde_json::to_vec(&recorded[0]["reply"]).unwrap();
    let github = "github:cortexkit/skills#board-usage";
    let mut identities = Vec::new();
    for discovery in [false, true] {
        let inventory = Inventory::decode(Ok(bytes.clone()), discovery);
        let readiness = inventory.readiness.unwrap().unwrap().rows;
        assert_eq!(readiness.len(), 3, "discovery={discovery}");
        assert!(
            readiness.iter().any(|row| row.name == github),
            "discovery={discovery}"
        );
        if discovery {
            assert_eq!(inventory.snapshot.unwrap().rows.len(), 3);
        }
        let InstalledAnswer::Read(installed) = inventory.answer else {
            panic!("the installed inventory did not read (discovery={discovery})");
        };
        let publishers: Vec<_> = installed
            .iter()
            .filter_map(|row| match &row.origin {
                Origin::Catalog { publisher } => Some((
                    row.name.as_str(),
                    publisher.first_party(),
                    publisher.scope.clone(),
                )),
                Origin::Github(_) => None,
            })
            .collect();
        assert_eq!(
            publishers,
            [
                ("@cortexkit/flow", false, "@cortexkit".to_owned()),
                ("@cortexkit/persona", false, "@cortexkit".to_owned()),
            ],
            "the flow and persona have the recorded publisher; the GitHub skill has none (discovery={discovery})"
        );
        identities.push(
            installed
                .into_iter()
                .map(|row| row.name)
                .collect::<Vec<_>>(),
        );
    }
    let expected = ["@cortexkit/flow", "@cortexkit/persona", github];
    assert_eq!(
        identities,
        [expected, expected],
        "legacy and discovery inventory"
    );
}

/// The update the partial recording's check verified.
fn maintained() -> PackageUpdate {
    PackageUpdate {
        name: "@cortexkit/maintained".into(),
        package: "@cortexkit/maintained".into(),
        from: "1.0.0".into(),
        to: "2.0.0".into(),
    }
}

/// The recorded read after a check that couldn't reach every registry:
/// one offer beside four failures.
fn partial_reply() -> Value {
    recording(CHECK, "incomplete-with-offer")["reply"].clone()
}

/// The facts with This computer unread, so the title bar's entry can only
/// come from the Catalog.
fn catalog_only(facts: &Updates) -> Updates {
    Updates {
        own: Default::default(),
        computer: Section::Unavailable,
        ..facts.clone()
    }
}

#[test]
fn software_updates_from_a_failed_check_keep_the_previous_list() {
    use alfonso_core::panes::settings::updates::{Action, RESTART};

    let mut d = Desktop::new();
    assert!(crate::source::catalog_reads::refresh_updates(&mut d.app));
    let prior = d.facts().computer();
    assert_eq!(prior.rows.len(), 1);

    let mut report: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/updates-v1/ck-index-stale.json"
    ))
    .unwrap();
    report["app"]["restart_needed"] = json!(true);
    report["app"]["staged"] = json!({
        "version": "1.2.4", "sha256": "ab", "verified_at_ms": 1,
    });
    d.app.data.software.0 = Report::Snapshot(Arc::new(subc_client_rs::UpdatesStatus::new(
        Some(serde_json::from_value(report).unwrap()),
        false,
    )));
    assert!(crate::source::catalog_reads::refresh_updates(&mut d.app));
    let facts = d.facts();
    let shown = facts.computer();
    assert_eq!(
        shown.rows[0].title.as_deref(),
        Some("Alfonso 1.2.4 is ready")
    );
    assert_eq!(
        shown.rows[0].action,
        Some((RESTART, Action::RestartAlfonso))
    );
    assert_eq!(shown.rows[1..], prior.rows);
    assert_eq!(shown.all, prior.all);
    assert!(facts.title_entry());
    assert_eq!(facts.restarts_into(), Some("1.2.4"));
}

/// A verified check that couldn't reach every registry offers the update
/// the projection itself chose, with the usual review button, and ends the
/// card with a line saying some packages couldn't be checked. It never
/// reads as up to date and never gives the page a checked time, while the
/// software section keeps its own facts. One check serves both windows. A
/// partial report from before the check ran proves nothing, and a notice
/// followed by a read with no report withdraws the offer.
#[test]
fn a_verified_partial_check_offers_only_its_choices_and_no_checked_time() {
    use alfonso_core::panes::settings::updates::{
        Action, CATALOG_CAPTION, REVIEW_UPDATE, Row, UNCHECKED, UP_TO_DATE,
    };
    let mut d = Desktop::new();
    d.two_windows();
    d.step();
    d.record("incomplete-with-offer");
    d.cursor(0);
    d.step();
    d.section(Section::Checking, None);
    d.press();
    d.record("started");
    d.step();
    d.section(Section::Checking, None);
    // The check started after a read at 1200700, so only a later report
    // shows that it ran.
    let mut reply = partial_reply();
    reply["result"]["updates"]["checked_at_ms"] = json!(1_200_701);
    d.expect(Op::CatalogInstalled, bytes(&reply));
    d.step();
    d.section(Section::Checking, None);
    d.step();
    d.section(Section::Incomplete(vec![maintained()]), None);
    d.counts(1, 2, 0);

    let facts = d.facts();
    assert!(matches!(facts.computer, Section::Known(_)));
    assert!(catalog_only(facts).title_entry());
    let shown = facts.catalog();
    assert_eq!(shown.caption, Some(CATALOG_CAPTION));
    assert_eq!(shown.rows.len(), 2);
    assert_eq!(
        shown.rows[0].action,
        Some((
            REVIEW_UPDATE,
            Action::ReviewUpdate {
                package: "@cortexkit/maintained".into(),
                from: "1.0.0".into(),
                to: "2.0.0".into(),
            }
        ))
    );
    assert_eq!(
        shown.rows[1],
        Row {
            title: None,
            detail: UNCHECKED.into(),
            action: None,
        }
    );
    assert!(
        shown
            .rows
            .iter()
            .all(|row| row.title.as_deref() != Some(UP_TO_DATE))
    );
    let offers = catalog::discovered_updates(&d.app).unwrap();
    assert_eq!(
        offers.coverage(),
        Coverage::Incomplete {
            checked_at_ms: 1_200_701
        }
    );
    assert!(!offers.failures().is_empty());
    let chosen: Vec<_> = offers
        .rows()
        .iter()
        .filter_map(|row| row.choice())
        .collect();
    assert_eq!(chosen.len(), 1);
    assert!(offers.revalidate(chosen[0]));

    // A notice that the inventory changed withdraws the offer at once.
    d.quiet().local.report_notice_for_test(1);
    assert!(!catalog::refresh_updates(&mut d.app));
    d.section(Section::Checking, None);
    assert!(catalog::discovered_updates(&d.app).is_none());
    let record = recording(CHECK, "manual-watch");
    let cursor = &record["frames"][1]["body"]["cursor"];
    d.watch_seen(
        cursor["seq"].as_u64().unwrap(),
        local::WatchEvent::Cursor(cursor["incarnation"].as_str().unwrap().into()),
    );
    // The fresh read reports no check at all.
    d.record("never-checked");
    d.step();
    d.section(Section::Checking, None);
    d.step();
    d.section(Section::Unavailable, None);
    // A read that says nothing of a check says nothing against the offer
    // either: it stands until a check finds something else.
    assert!(catalog_only(d.facts()).title_entry());
    d.counts(1, 3, 0);
}

/// A verified partial check that confirmed no update shows only the line
/// saying some packages couldn't be checked: never Up to date, no checked
/// time, nothing to press and no title bar entry. An offer the projection
/// made no choice of, a memory pack's, stays off the page.
#[test]
fn a_verified_partial_check_with_no_choice_shows_only_its_warning() {
    use alfonso_core::panes::settings::updates::{Row, UNCHECKED};
    for memory in [false, true] {
        let mut reply = partial_reply();
        let first = &mut reply["result"]["packages"][0];
        if memory {
            first["kind"] = json!("memory-profile");
        } else {
            first.as_object_mut().unwrap().remove("update");
        }
        let mut d = Desktop::new();
        d.verify_with(&reply);
        d.section(Section::Incomplete(Vec::new()), None);
        let offers = catalog::discovered_updates(&d.app).unwrap();
        assert_eq!(
            offers.coverage(),
            Coverage::Incomplete {
                checked_at_ms: 1_200_700
            }
        );
        assert_eq!(offers.rows()[0].inventory.offer.is_some(), memory);
        assert!(offers.rows().iter().all(|row| row.choice().is_none()));
        let shown = d.facts().catalog();
        assert_eq!(shown.caption, None);
        assert_eq!(
            shown.rows,
            [Row {
                title: None,
                detail: UNCHECKED.into(),
                action: None,
            }]
        );
        assert!(!catalog_only(d.facts()).title_entry());
        d.counts(1, 2, 0);
    }
}

/// Whatever withdraws a complete check withdraws a partial one: a later
/// check that failed or was refused, an interrupted watch, or a watch that
/// lost its place. The check then vouches for no update any more, while the
/// page and the title bar go on showing the last one it found.
#[test]
fn a_partial_check_withdraws_its_offer_when_lost_refused_or_interrupted() {
    for how in ["failed", "refused", "interrupted", "lost"] {
        let mut d = Desktop::new();
        d.verify_with(&partial_reply());
        d.section(Section::Incomplete(vec![maintained()]), None);
        let calls = match how {
            "failed" | "refused" => {
                d.press();
                if how == "failed" {
                    d.expect(
                        Op::CatalogCheckUpdates,
                        bytes(&json!({"result": {"state": "unknown"}})),
                    );
                } else {
                    d.record("agent-refused");
                }
                d.step();
                d.record("incomplete-with-offer");
                d.step();
                d.step();
                (2, 3)
            }
            "interrupted" => {
                d.watch(local::WatchEvent::Interrupted);
                d.step();
                (1, 2)
            }
            _ => {
                d.quiet().local.report_continuity_loss_for_test(1);
                assert!(!catalog::refresh_updates(&mut d.app));
                (1, 2)
            }
        };
        d.section(Section::Unavailable, None);
        assert!(catalog_only(d.facts()).title_entry(), "{how}");
        d.counts(calls.0, calls.1, 0);
    }
}

/// Everything that looks for updates again leaves the last answer standing:
/// the check on its timer, a change of what is installed, a watch that ends
/// and opens again, a new link, a check that fails or is refused. The title
/// bar's entry and the page's rows would go and come back with each otherwise.
#[test]
fn looking_for_updates_again_leaves_the_last_answer_standing() {
    let mut d = Desktop::new();
    d.verify_with(&recording(CHECK, "complete-with-offer")["reply"]);
    let shown = d.facts().clone();
    assert_eq!(shown.catalog, Section::Known(vec![maintained()]));
    assert_eq!(shown.checked_at, Some(700));
    assert!(catalog_only(&shown).title_entry());
    let stands = |d: &Desktop, what: &str| assert_eq!(d.facts(), &shown, "{what}");

    d.quiet().local.report_notice_for_test(1);
    catalog::refresh_updates(&mut d.app);
    stands(&d, "a notice was reported");
    d.record("complete-with-offer");
    d.watch_seen(1, local::WatchEvent::Cursor("manual".into()));
    d.step();
    stands(&d, "the inventory is read again");
    d.watch(local::WatchEvent::Interrupted);
    d.step();
    stands(&d, "the watch ended");

    d.app.data.software.0 = Report::Unavailable;
    catalog::refresh_updates(&mut d.app);
    stands(&d, "the software reports ended");
    d.app.data.software.0 = Report::Opening;
    catalog::refresh_updates(&mut d.app);
    stands(&d, "the software reports open again");

    d.app.data.sign_ins_transport_epoch = Some(0);
    d.step();
    stands(&d, "the link is gone");
    d.app.data.sign_ins_transport_epoch = Some(21);
    d.quiet().local.test_live_epoch = Some(21);
    d.step();
    stands(&d, "the link is back");
    d.watch(local::WatchEvent::Refused(installed_watch::Refusal::Denied));
    d.step();
    stands(&d, "the watch is refused");
}

#[test]
fn a_finished_update_retires_the_old_offers_before_the_next_check() {
    let mut d = Desktop::new();
    d.verify_with(&recording(CHECK, "complete-no-offer")["reply"]);
    let catalog = d.facts().catalog.clone();
    assert!(!catalog_only(d.facts()).title_entry());
    let mut status = subc_client_rs::UpdatesStatus::new(
        Some(
            serde_json::from_str(include_str!(
                "../../../../fixtures/updates-v1/ck-service-and-module.json"
            ))
            .unwrap(),
        ),
        false,
    );
    let show = |d: &mut Desktop, status: &subc_client_rs::UpdatesStatus| {
        d.app.data.software.0 = Report::Snapshot(Arc::new(status.clone()));
        catalog::refresh_updates(&mut d.app);
    };
    show(&mut d, &status);
    assert!(d.facts().title_entry());
    assert_eq!(d.facts().computer().rows.len(), 2);
    assert!(d.facts().computer().all.is_some());
    let checked = status.report.as_ref().unwrap().checked_at_ms;
    status.apply = Some(json!({
        "run_id": "installed", "state": "succeeded", "result": "updated",
        "finished_at_ms": checked + 13_405
    }));
    for refreshing in [false, true] {
        status.refreshing = refreshing;
        show(&mut d, &status);
        assert_eq!(d.facts().computer, Section::Checking);
        assert_eq!(d.facts().checked_at, None);
        assert!(!d.facts().title_entry());
        assert!(d.facts().computer().all.is_none());
        assert_eq!(d.facts().catalog, catalog);
    }
    status.refreshing = false;
    let report = status.report.as_mut().unwrap();
    report.checked_at_ms += 61_679;
    report.updates.clear();
    show(&mut d, &status);
    assert_eq!(d.facts().computer, Section::Known(Default::default()));
    assert!(!d.facts().title_entry());
    assert!(d.facts().checked_at.is_some());
}

mod switch;
