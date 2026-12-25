use alfonso_core::panes::catalog::review::{
    Answered, Asked, AttemptState, Inventory, Noun, Now, Opened, Opening, Operation, Sent,
};
use alfonso_core::wire::projects::review::{PackageRef, Reply};

use super::*;
use catalog::reviews::{self, Arrival, Listed};

const PACKAGE: &str = "@example/flow-board-tidy";

fn record(case: &str) -> Value {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../../fixtures/catalog-review-v2/approve-here.json"
    ))
    .unwrap();
    rows.into_iter().find(|row| row["case"] == case).unwrap()
}

fn reply(row: &Value) -> Vec<u8> {
    row["reply_bytes"].as_str().unwrap().as_bytes().to_vec()
}

struct LocalApproval {
    app: App,
    asked: Arc<Mutex<Vec<Request>>>,
    now: Instant,
}

impl LocalApproval {
    fn new() -> Self {
        let rows: Vec<Value> = serde_json::from_str(include_str!(
            "../../../../../fixtures/catalog-installed-v1/approval-here.json"
        ))
        .unwrap();
        let installed = serde_json::to_vec(&rows[1]["reply"]).unwrap();
        let mut app = App::new();
        app.data.sign_ins_transport_epoch = Some(1);
        let asked = Arc::new(Mutex::new(Vec::new()));
        let requests = asked.clone();
        Shown::quiet(&mut app.data.cloud_catalog).calls = Some(Arc::new(move |request| {
            let result = match request.op() {
                Op::CatalogInstalled => installed.clone(),
                Op::CatalogReviewPrepare => reply(&record("prepare-dependency-only")),
                Op::CatalogReviewApply => reply(&record("apply-dependency-only")),
                other => panic!("unexpected call {other:?}"),
            };
            requests.lock().unwrap().push(request);
            Ok(result)
        }));
        let mut play = Self {
            app,
            asked,
            now: Instant::now(),
        };
        play.catalog();
        play.catalog();
        play
    }

    fn held(&self) -> &Held {
        Shown::peek(&self.app.data.cloud_catalog)
    }

    fn quiet(&mut self) -> &mut Held {
        Shown::quiet(&mut self.app.data.cloud_catalog)
    }

    fn queue(&mut self, event: WatchEvent) {
        let visit = self.held().local.watch.visit;
        self.quiet()
            .events
            .push(CatalogEvent::Local(Event::Watch(visit, 0, event)));
    }

    fn cursor(&mut self) {
        self.queue(WatchEvent::Cursor("projects-test".into()));
    }

    fn step(&mut self, sight: Sight) {
        sync_to(&mut self.app, sight);
        catalog::arrivals(&mut self.app, self.now);
        poll(&mut self.app, &[]);
    }

    fn catalog(&mut self) {
        self.step(Sight::Catalog);
    }

    fn inventory(&self) -> Inventory<'_> {
        inventory(self.held())
    }

    fn open(&self) -> Option<(Opened, Asked)> {
        let (opened, asked) = Opened::open_approval(
            Opening {
                route: reviews::HERE.into(),
                operation: Operation::ApproveHere,
                package: PACKAGE.into(),
                version: "1.0.0".into(),
                id: 1,
            },
            Noun::Flow,
            self.held().approval_origin()?,
            None,
            &self.inventory(),
            None,
            &self.held().reviews.attempts,
        )?;
        Some((opened, asked.unwrap()))
    }

    fn queue_prepare(&mut self, ask: Asked) {
        let stamp = self
            .held()
            .approval_read_stamp()
            .expect("current cursor and list");
        let call = self.held().calls.clone().unwrap();
        let row = record("prepare-dependency-only");
        let expected: Value = serde_json::from_str(row["request_bytes"].as_str().unwrap()).unwrap();
        assert_eq!(ask.request.params(), &expected["params"]);
        let result = review::review_reply(ask.request.op(), call(ask.request));
        self.quiet()
            .events
            .push(CatalogEvent::Review(reviews::Event::Arrived(
                Arrival::Review(answered(), ask.ticket, Box::new(result)),
                Some(stamp),
            )));
    }

    fn prepared(&mut self) -> Opened {
        let (mut opened, ask) = self.open().expect("cursor permits a prepare");
        self.queue_prepare(ask);
        self.catalog();
        let mut arrivals = std::mem::take(&mut self.quiet().reviews.arrived);
        assert_eq!(arrivals.len(), 1);
        let Arrival::Review(answered, ticket, result) = arrivals.pop().unwrap() else {
            panic!("expected a prepare answer");
        };
        opened.prepared_approval(&answered, ticket, *result, &self.inventory(), &mut || {
            "pressed-test-key".into()
        });
        opened
    }

    fn press(&mut self, opened: &mut Opened) -> Option<Sent> {
        let held = self.quiet();
        let origin = held.approval_origin();
        let mut attempts = std::mem::take(&mut held.reviews.attempts);
        let now = now(held, origin.as_ref());
        let drawn = opened.drawn(&attempts, &now);
        let sent = opened.dispatch(&drawn, &now, &mut attempts, |_| true).ok();
        held.reviews.attempts = attempts;
        sent
    }

    fn queue_applied(&mut self, sent: Sent) {
        // These controls exercise receipt and watch ordering after a reply
        // comes back. The pinned transport tests cover how it got here.
        let call = self.held().calls.clone().unwrap();
        let reply = review::apply_reply(call(sent.request));
        self.quiet()
            .events
            .push(CatalogEvent::Review(reviews::Event::Applied(
                sent.key,
                Box::new(reply),
            )));
    }

    fn expect_calls(&self, installed: usize, prepares: usize, applies: usize) {
        let asked = self.asked.lock().unwrap();
        for (op, count) in [
            (Op::CatalogInstalled, installed),
            (Op::CatalogReviewPrepare, prepares),
            (Op::CatalogReviewApply, applies),
        ] {
            assert_eq!(
                asked.iter().filter(|request| request.op() == op).count(),
                count,
                "{op:?}"
            );
        }
    }
}

fn answered() -> Answered {
    Answered {
        route: reviews::HERE.into(),
        opening: 1,
    }
}

fn inventory(held: &Held) -> Inventory<'_> {
    Inventory {
        current: held.local.current(),
        revision: held.local.revision,
        answer: held.installed.as_ref(),
    }
}

fn now<'a>(held: &'a Held, origin: Option<&'a AttemptOrigin>) -> Now<'a> {
    Now {
        origin,
        connection: held.local.epoch(),
        inventory: inventory(held),
    }
}

fn view(play: &LocalApproval, opened: &Opened) -> bool {
    let held = play.held();
    let origin = held.approval_origin();
    opened
        .view(&held.reviews.attempts, &now(held, origin.as_ref()))
        .confirm
        .is_some_and(|control| control.enabled)
}

#[test]
fn complete_approval_inventory_cannot_substitute_for_the_first_watch_cursor() {
    let play = LocalApproval::new();
    assert!(play.inventory().current);
    assert!(
        play.inventory()
            .affected_approval(&PackageRef {
                package: PACKAGE.into(),
                version: "1.0.0".into(),
            })
            .is_some()
    );
    assert!(
        play.held().approval_origin().is_some(),
        "the link is present"
    );
    assert!(play.held().approval_read_stamp().is_none());
    assert!(
        play.open().is_none(),
        "no prepare or approval before the first cursor"
    );
    play.expect_calls(1, 0, 0);
}

#[test]
fn a_persona_uses_only_an_inventory_confirmed_after_the_latest_watch_notice() {
    let mut play = LocalApproval::new();
    // Keep the installed-list recorder, but exercise the live reader's
    // additional checks rather than the path used by sample scenes.
    *play.app.live = Some(crate::source::Live::for_avatar_benchmark(Arc::new(|| {})));
    assert!(play.inventory().current);
    assert_eq!(catalog::persona_inventory(&play.app), None);
    play.cursor();
    play.catalog();
    play.catalog();
    let initial =
        catalog::persona_inventory(&play.app).expect("first complete list after a cursor");
    play.quiet().local.report_notice_for_test(1);
    assert!(
        play.held().approval_read_stamp().is_some(),
        "same service, new inventory notice"
    );
    assert_eq!(catalog::persona_inventory(&play.app), None);
    let visit = play.held().local.watch.visit;
    play.quiet().events.push(CatalogEvent::Local(Event::Watch(
        visit,
        1,
        WatchEvent::Cursor("projects-test".into()),
    )));
    play.catalog();
    assert!(
        play.held()
            .installed
            .as_ref()
            .and_then(Answer::read)
            .is_some()
    );
    assert_eq!(
        catalog::persona_inventory(&play.app),
        None,
        "old rows are for browsing only"
    );
    play.catalog();
    let updated = catalog::persona_inventory(&play.app).expect("replacement list");
    assert!(updated > initial);
    play.quiet().local.report_continuity_loss_for_test(2);
    assert_eq!(catalog::persona_inventory(&play.app), None);
    play.expect_calls(3, 0, 0);
}

#[test]
fn quiet_approval_watch_permits_one_press_and_one_apply_without_a_new_notice() {
    let mut play = LocalApproval::new();
    play.cursor();
    play.catalog();
    play.catalog();
    let mut opened = play.prepared();
    assert!(view(&play, &opened));
    let sent = play
        .press(&mut opened)
        .expect("the original cursor is still current");
    let key = sent.key.clone();
    let row = record("apply-dependency-only");
    let mut expected: Value = serde_json::from_str(row["request_bytes"].as_str().unwrap()).unwrap();
    expected["params"]["request_key"] = json!(key);
    assert_eq!(sent.request.params(), &expected["params"]);
    play.queue_applied(sent);
    assert!(play.press(&mut opened).is_none());
    play.catalog();
    play.catalog();
    assert!(play.held().reviews.attempts.get(&key).unwrap().is_saved());
    play.expect_calls(3, 1, 1);
}

#[test]
fn a_terminal_approval_watch_refusal_retires_the_press_and_preserves_its_reason() {
    use installed_watch::Refusal::{Denied, NotOffered};

    for reason in [Denied, NotOffered] {
        let mut play = LocalApproval::new();
        play.cursor();
        play.catalog();
        play.catalog();
        let mut opened = play.prepared();
        assert!(view(&play, &opened));
        let visit = play.held().local.watch.visit;
        play.queue(WatchEvent::Refused(reason));
        // A terminal refusal is not a new cursor, even when both were
        // queued before the window came back to the review.
        play.cursor();
        play.catalog();
        play.catalog();
        assert_eq!(play.held().local.watch.visit, visit);
        assert_eq!(play.held().approval_watch_refusal(), Some(reason));
        assert!(!view(&play, &opened));
        assert!(play.press(&mut opened).is_none());
        play.expect_calls(2, 1, 0);
    }
}

#[test]
fn approval_prepare_arriving_in_the_same_drain_as_a_resync_is_dropped() {
    let mut play = LocalApproval::new();
    play.cursor();
    play.catalog();
    play.catalog();
    let old = play.held().approval_read_stamp().unwrap();
    let (_, ask) = play.open().unwrap();
    play.queue_prepare(ask);
    play.cursor();
    play.catalog();
    assert!(play.held().reviews.arrived.is_empty());
    play.catalog();
    assert_ne!(play.held().approval_read_stamp(), Some(old));
    assert!(play.held().reviews.arrived.is_empty());
    play.expect_calls(3, 1, 0);
}

#[test]
fn cancelled_watch_retires_late_approval_prepare_on_the_same_link() {
    let mut play = LocalApproval::new();
    play.cursor();
    play.catalog();
    play.catalog();
    let visit = play.held().local.watch.visit;
    let (_, ask) = play.open().unwrap();
    play.queue_prepare(ask);
    play.step(Sight::Hidden);
    assert!(!play.held().local.watch.wanted);
    assert_ne!(play.held().local.watch.visit, visit);
    assert!(play.held().reviews.arrived.is_empty());
    play.catalog();
    play.cursor();
    play.catalog();
    play.catalog();
    assert!(play.held().approval_read_stamp().is_some());
    assert!(play.held().reviews.arrived.is_empty());
    play.expect_calls(4, 1, 0);
}

#[test]
fn approval_watch_stays_while_attempt_is_pending_and_a_reopen_loses_continuity() {
    let mut play = LocalApproval::new();
    play.cursor();
    play.catalog();
    play.catalog();
    let mut opened = play.prepared();
    let sent = play.press(&mut opened).unwrap();
    let original = play.held().approval_origin().unwrap();
    let visit = play.held().local.watch.visit;
    let (stop, mut stopped) = oneshot::channel();
    play.quiet().local.watch.stop = Some(stop);

    play.step(Sight::Hidden);
    assert!(play.held().local.watch.wanted);
    assert_eq!(play.held().local.watch.visit, visit);
    assert!(original.uninterrupted_with(&play.held().approval_origin().unwrap()));
    assert_eq!(stopped.try_recv(), Err(oneshot::error::TryRecvError::Empty));
    play.queue(WatchEvent::Interrupted);
    play.cursor();
    play.step(Sight::Hidden);
    assert!(!original.uninterrupted_with(&play.held().approval_origin().unwrap()));

    // Neither a late success nor a late status result can update this
    // attempt or ask for inventory on the possible replacement.
    play.quiet()
        .reviews
        .paired
        .insert("paired".into(), (1, Listed::Reading));
    for event in [
        reviews::Event::Applied(
            sent.key.clone(),
            Box::new(review::apply_reply(Ok(reply(&record(
                "apply-dependency-only",
            ))))),
        ),
        reviews::Event::Status(
            sent.key.clone(),
            Box::new(Reply::Read(review::Status::Applied { generation: 1 })),
        ),
    ] {
        let revision = play.held().local.revision;
        play.quiet().events.push(CatalogEvent::Review(event));
        play.step(Sight::Hidden);
        assert_eq!(play.held().local.revision, revision);
        assert_eq!(
            play.held().reviews.attempts.get(&sent.key).unwrap().state,
            AttemptState::Sent
        );
        assert!(play.held().reviews.paired.contains_key("paired"));
    }
    play.expect_calls(2, 1, 0);
}

#[test]
fn a_notice_does_not_cancel_the_one_read_due_after_approval_out_of_sight() {
    for notice_first in [true, false] {
        let mut play = LocalApproval::new();
        play.cursor();
        play.catalog();
        play.catalog();
        let mut opened = play.prepared();
        let sent = play.press(&mut opened).unwrap();
        let key = sent.key.clone();
        play.step(Sight::Hidden);
        play.expect_calls(2, 1, 0);
        if notice_first {
            play.cursor();
        }
        play.queue_applied(sent);
        if !notice_first {
            play.cursor();
        }
        play.step(Sight::Hidden);
        assert!(play.held().reviews.attempts.get(&key).unwrap().is_saved());
        play.expect_calls(3, 1, 1);
        play.step(Sight::Hidden);
        play.expect_calls(3, 1, 1);
    }
}

#[test]
fn a_final_not_needed_answer_refreshes_once_even_after_the_review_closed() {
    use alfonso_core::wire::projects::review::{Code, Refusal, Status};

    for from_status in [false, true] {
        let mut play = LocalApproval::new();
        play.cursor();
        play.catalog();
        play.catalog();
        let mut opened = play.prepared();
        let key = play.press(&mut opened).unwrap().key;
        drop(opened);
        play.step(Sight::Hidden);
        play.quiet()
            .reviews
            .paired
            .insert("paired".into(), (1, Listed::Reading));
        if from_status {
            let origin = play.held().approval_origin().unwrap();
            let attempts = &mut play.quiet().reviews.attempts;
            assert!(
                attempts.apply_answered(&key, Reply::Refused(Refusal::Code(Code::ReviewApplying)))
            );
            assert!(attempts.check_status_on(&key, Some(&origin)).is_some());
        }
        let answer = || {
            CatalogEvent::Review(if from_status {
                reviews::Event::Status(
                    key.clone(),
                    Box::new(Reply::Read(Status::Refused(Code::ApprovalNotNeeded))),
                )
            } else {
                reviews::Event::Applied(
                    key.clone(),
                    Box::new(Reply::Refused(Refusal::Code(Code::ApprovalNotNeeded))),
                )
            })
        };
        play.expect_calls(2, 1, 0);
        play.quiet().events.push(answer());
        play.step(Sight::Hidden);
        assert!(matches!(
            play.held().reviews.attempts.get(&key).unwrap().state,
            AttemptState::Refused(Refusal::Code(Code::ApprovalNotNeeded))
                | AttemptState::StatusRefused(Code::ApprovalNotNeeded)
        ));
        play.expect_calls(3, 1, 0);
        play.quiet().events.push(answer());
        play.step(Sight::Hidden);
        assert!(play.held().reviews.paired.contains_key("paired"));
        play.expect_calls(3, 1, 0);
    }
}

#[test]
fn a_reported_gap_blocks_the_previous_press_before_the_window_drains_it() {
    let mut play = LocalApproval::new();
    play.cursor();
    play.catalog();
    play.catalog();
    let mut opened = play.prepared();
    let reported = Arc::new(AtomicU64::new(0));
    play.quiet().local.watch.reported = Some(reported.clone());
    assert!(view(&play, &opened));
    reported.fetch_add(1, Ordering::Release);
    assert!(play.held().approval_read_stamp().is_none());
    assert!(!view(&play, &opened));
    assert!(play.press(&mut opened).is_none());
    play.expect_calls(2, 1, 0);
}

#[test]
fn approval_success_and_dropped_duplicates_never_invalidate_paired_inventory() {
    let mut play = LocalApproval::new();
    play.cursor();
    play.catalog();
    play.catalog();
    let mut opened = play.prepared();
    let sent = play.press(&mut opened).unwrap();
    let key = sent.key.clone();
    play.quiet()
        .reviews
        .paired
        .insert("paired".into(), (1, Listed::Reading));
    play.cursor();
    play.queue_applied(sent);
    play.catalog();
    play.catalog();
    assert!(play.held().reviews.attempts.get(&key).unwrap().is_saved());
    assert!(play.held().reviews.paired.contains_key("paired"));
    play.expect_calls(3, 1, 1);

    let revision = play.held().local.revision;
    play.quiet().events.extend([
        CatalogEvent::Review(reviews::Event::Applied(
            key.clone(),
            Box::new(review::apply_reply(Ok(reply(&record(
                "apply-dependency-only",
            ))))),
        )),
        CatalogEvent::Review(reviews::Event::Status(
            key,
            Box::new(Reply::Read(review::Status::Applied { generation: 1 })),
        )),
    ]);
    play.catalog();
    assert_eq!(play.held().local.revision, revision);
    assert!(play.held().reviews.paired.contains_key("paired"));
    play.expect_calls(3, 1, 1);
}

#[test]
fn a_hidden_notice_keeps_the_approval_refresh_queued_behind_an_installed_read() {
    let mut play = LocalApproval::new();
    play.cursor();
    play.catalog();
    play.catalog();
    let mut opened = play.prepared();
    let sent = play.press(&mut opened).unwrap();
    let key = sent.key.clone();
    play.step(Sight::Hidden);

    play.cursor();
    play.step(Sight::Hidden);
    play.expect_calls(2, 1, 0);

    // A scheduled check while hidden is a refresh, not a verification of
    // a current visible list. Its reply is still on the way when Apply ends.
    play.quiet().installed_check.request();
    play.step(Sight::Hidden);
    play.expect_calls(3, 1, 0);
    let prior = std::mem::take(&mut play.quiet().events);
    assert!(matches!(
        prior.as_slice(),
        [CatalogEvent::Local(Event::Installed(..))]
    ));
    assert!(matches!(
        play.held().local.installed_out,
        Some(Read::Refresh)
    ));
    let completed = play.held().installed_check.completed;

    play.queue_applied(sent);
    play.cursor();
    play.quiet().events.extend(prior);
    play.step(Sight::Hidden);
    assert!(play.held().reviews.attempts.get(&key).unwrap().is_saved());
    assert_eq!(play.held().installed_check.completed, completed);
    play.expect_calls(4, 1, 1);
    play.step(Sight::Hidden);
    play.expect_calls(4, 1, 1);
}
