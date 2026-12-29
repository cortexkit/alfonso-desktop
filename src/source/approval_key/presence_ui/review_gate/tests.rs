//! A full review answered through its dialog, in real windows: each press
//! goes through the window's input gate once, for exactly what the dialog
//! drew, in the opening and the window it was drawn in, and the app opens
//! one system check of the person at a time. The checks run on the key
//! store in memory, which counts them, and the answers go to a stand-in for
//! the paired computer's link, which counts them too; every refusal below
//! has a press that goes through as its positive control.

use std::sync::{
    Arc, LazyLock, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

use alfonso_approval_key::CheckOutcome;
use alfonso_core::gate::{Gate, Press};
use alfonso_core::operator_review::ReceiptClock;
use alfonso_core::presence_approval::PresenceWatchMode;
use alfonso_core::wire::conn::{
    CancelWrite, Conn, PairedError, PairedFuture, PairedLink, PairedStream, PresenceReplyRoute,
    Write,
};
use alfonso_core::wire::paired_approval::PairingFacts;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rune::accesskit::Action;
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_protocol::operator_review::{OperatorReview, OperatorReviewHeader};

use super::*;

mod continuity;
use crate::dialog::{CLOSE_BUTTON, Dialog, SURFACE};
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{click, rect_of, window_of};
use crate::source::approval_key::{PresenceRun, TEST_DEVICE_FINGERPRINT};

const PEER: &str = "fixture-peer";
const OTHER: &str = "another-fixture-peer";
const WALL: i64 = 1_796_687_700_000;

static VECTORS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../../fixtures/presence-review-vectors-v1.0/cases.json"
    ))
    .unwrap()
});

/// The recorded review any of the person's devices may answer.
fn shared() -> Value {
    notice(&VECTORS["any_approve"])
}

/// The recorded review only this computer may answer.
fn targeted() -> Value {
    notice(&VECTORS["signed_decisions"][1])
}

fn notice(case: &Value) -> Value {
    let mut value = case["notice"].clone();
    value["device_fingerprint"] = json!(TEST_DEVICE_FINGERPRINT);
    value
}

fn ended(notice: &Value) -> Value {
    ended_as(notice, "withdrawn")
}

fn ended_as(notice: &Value, reason: &str) -> Value {
    let mut end = json!({"ended": reason, "request_id": notice["request_id"]});
    if let Some(reference) = notice.get("request_ref") {
        end["request_ref"] = reference.clone();
    }
    end
}

fn pairing(notice: &Value) -> PairingFacts {
    PairingFacts {
        computer: notice["computer"].as_str().unwrap().into(),
        device_fingerprint: notice["device_fingerprint"].as_str().unwrap().into(),
        pairing_id: notice["pairing_id"].as_str().unwrap().into(),
    }
}

/// `base` with its review replaced by one the SDK freezes, titled `title`,
/// listing `entries` changes: the same request, with other contents.
fn rewritten(base: &Value, title: &str, entries: usize) -> Value {
    let text = |key: &str| base[key].as_str().unwrap().to_owned();
    let review = OperatorReview::parse_shape(json!({
        "format": "operator-review/v1",
        "title": title,
        "sections": [{
            "heading": "Example settings",
            "entries": (0..entries)
                .map(|at| json!({"label": format!("Sample setting {at}"), "detail": "Example only"}))
                .collect::<Vec<_>>(),
        }],
    }))
    .unwrap();
    let canonical = OperatorReviewHeader::new(
        text("computer_name"),
        text("asked_by"),
        text("opened_by"),
        text("request_id"),
        base["expires_at_ms"].as_u64().unwrap(),
        title.into(),
        review,
    )
    .freeze()
    .unwrap();
    let mut notice = base.clone();
    notice["review"] = json!(URL_SAFE_NO_PAD.encode(canonical.bytes()));
    notice["review_digest"] = json!(canonical.digest());
    notice["summary"] = json!(title);
    notice
}

/// What the paired computer was sent: each answer's request, in order.
#[derive(Default)]
struct Link(Mutex<Vec<Value>>);

impl PairedLink for Link {
    fn call(
        &self,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        panic!("a review answer is a paired change, not a read");
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        panic!("an answer never opens another watch");
    }

    fn answer_presence<'a>(
        &'a self,
        _: &'a PresenceReplyRoute,
        head: Vec<u8>,
        _: Instant,
        _: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        Box::pin(async move {
            let request = serde_json::from_slice::<Value>(&head).unwrap();
            self.0.lock().unwrap().push(request);
            Ok(b"{}".to_vec())
        })
    }
}

impl Link {
    /// Each answer sent so far, as its answer and request id.
    fn answers(&self) -> Vec<(String, String)> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .map(|request| {
                let params = &request["params"];
                (
                    params["answer"].as_str().unwrap_or("approve").to_owned(),
                    params["request_id"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }
}

/// A window with this desktop set up for `PEER`, on a watch open for full
/// reviews, whose key store checks the person in memory: every check is
/// counted and answers with `outcome`.
struct Fixture {
    rt: Runtime<App>,
    visits: Vec<(&'static str, Arc<()>)>,
    checks: Arc<AtomicUsize>,
    outcome: Arc<Mutex<CheckOutcome>>,
    link: Arc<Link>,
}

impl Fixture {
    fn new(rt: Runtime<App>, peers: &[&'static str]) -> Self {
        let mut rt = rt;
        let checks = Arc::new(AtomicUsize::new(0));
        let outcome = Arc::new(Mutex::new(CheckOutcome::Approved));
        let mut visits = Vec::new();
        rt.update(|s, _| {
            let keys = &mut s.data.approval_keys;
            for peer in peers {
                keys.test_bind(peer, &pairing(&shared()), true);
            }
            keys.system = System::Mac;
            let (count, answer) = (checks.clone(), outcome.clone());
            keys.store.check_in_memory = Some(Arc::new(move |_| {
                count.fetch_add(1, Ordering::SeqCst);
                *answer.lock().unwrap()
            }));
            for peer in peers {
                visits.push((*peer, watch(keys, peer)));
            }
            let now = crate::gate::now(s);
            for which in s.windows.ids() {
                *s.windows.get_mut(which).gate = Gate::settled(now);
            }
        });
        let _ = crate::gate::take_authorized();
        Self {
            rt,
            visits,
            checks,
            outcome,
            link: Arc::default(),
        }
    }

    fn one(size: (f32, f32)) -> Self {
        Self::new(window_of(size), &[PEER])
    }

    fn visit(&self, peer: &str) -> Arc<()> {
        self.visits
            .iter()
            .find(|(held, _)| *held == peer)
            .unwrap()
            .1
            .clone()
    }

    /// Feeds `notice` from `peer` as its watch would, and gives the
    /// review's identity if the watch lists it.
    fn feed_from(&mut self, peer: &str, notice: &Value) -> Option<ReviewIdentity> {
        let visit = self.visit(peer);
        let mut identity = None;
        self.rt.update(|s, _| {
            let now = crate::gate::now(s);
            let keys = &mut s.data.approval_keys;
            feed(keys, peer, &visit, notice, now);
            identity = keys
                .presence
                .review_rows(&keys.registration, now)
                .find(|row| {
                    row.computer == peer
                        && row.facts.identity().request_id() == notice["request_id"]
                })
                .map(|row| row.facts.identity().clone());
        });
        identity
    }

    fn feed(&mut self, notice: &Value) -> Option<ReviewIdentity> {
        self.feed_from(PEER, notice)
    }

    /// Opens `identity` in the first window by itself, and draws it until
    /// it has been in sight for longer than the gate's wait.
    fn show(&mut self, identity: &ReviewIdentity) -> u64 {
        let opening = show_in(&mut self.rt, None, identity, true).expect("the review opens");
        settle(&mut self.rt);
        wait_out(&mut self.rt);
        opening
    }

    fn checks(&self) -> usize {
        self.checks.load(Ordering::SeqCst)
    }

    /// Runs every check pressed so far, each asking the window right
    /// before it opens, and hands each result back. Gives how many ran.
    fn run_checks(&mut self) -> usize {
        let pending = take(&mut self.rt);
        let count = pending.len();
        for check in pending {
            verify(&mut self.rt, check);
        }
        count
    }

    /// Sends every answer readied so far, on the stand-in link, and settles
    /// each with its reply.
    async fn send(&mut self) -> Vec<Option<ReviewAnswerStatus>> {
        let replies = self.send_out().await;
        self.settle_replies(replies)
    }

    /// Sends every answer readied so far, on the stand-in link, and gives
    /// their replies, which nothing has taken yet.
    async fn send_out(&mut self) -> Vec<ReviewReply> {
        let mut calls = Vec::new();
        let link = self.link.clone();
        self.rt.update(|s, _| {
            let now = crate::gate::now(s);
            for dispatch in take_sends(s) {
                let (computer, _) = dispatch.route();
                let write = Write::new(
                    Conn::Paired {
                        fingerprint: computer.into(),
                        link: link.clone(),
                        name: None,
                    },
                    Arc::default(),
                );
                calls.push((
                    dispatch.bind(&mut s.data.approval_keys, Some(write), now),
                    now,
                ));
            }
        });
        let mut replies = Vec::new();
        for (call, now) in calls {
            replies.push(call.send(|| now).await);
        }
        replies
    }

    fn settle_replies(&mut self, replies: Vec<ReviewReply>) -> Vec<Option<ReviewAnswerStatus>> {
        let mut statuses = Vec::new();
        for reply in replies {
            let mut status = None;
            self.rt.update(|s, _| status = settled(s, reply));
            statuses.push(status);
        }
        statuses
    }
}

fn watch(keys: &mut ApprovalKeys, peer: &str) -> Arc<()> {
    keys.retire_presence(peer);
    let task = tokio::spawn(async {}).abort_handle();
    let visit = Arc::new(());
    keys.computers.get_mut(peer).unwrap().watch = Some(PresenceRun {
        visit: visit.clone(),
        link: 1,
        task,
        started: WALL,
        ready: true,
        watch: None,
    });
    visit
}

fn feed(keys: &mut ApprovalKeys, peer: &str, visit: &Arc<()>, notice: &Value, now: Instant) {
    keys.presence_received(
        peer,
        visit,
        PresenceWatchMode::Reviews,
        &serde_json::to_vec(notice).unwrap(),
        (
            ReceiptClock::new(WALL, now),
            Some(PresenceReplyRoute::from_transport(now)),
        ),
        (WALL, now, Default::default()),
    );
}

/// Feeds `notice` from `PEER` as its watch would at `wall`, with the time it
/// has left then, and gives the review's identity if the watch lists it.
fn feed_at(f: &mut Fixture, notice: &Value, wall: i64) -> Option<ReviewIdentity> {
    let visit = f.visit(PEER);
    let mut notice = notice.clone();
    notice["remaining_ms"] = (notice["expires_at_ms"].as_i64().unwrap() - wall).into();
    let mut identity = None;
    f.rt.update(|s, _| {
        let now = crate::gate::now(s);
        let keys = &mut s.data.approval_keys;
        keys.presence_received(
            PEER,
            &visit,
            PresenceWatchMode::Reviews,
            &serde_json::to_vec(&notice).unwrap(),
            (
                ReceiptClock::new(wall, now),
                Some(PresenceReplyRoute::from_transport(now)),
            ),
            (wall, now, Default::default()),
        );
        identity = keys
            .presence
            .review_rows(&keys.registration, now)
            .find(|row| {
                row.computer == PEER && row.facts.identity().request_id() == notice["request_id"]
            })
            .map(|row| row.facts.identity().clone());
    });
    identity
}

/// Feeds `notice` with eight seconds of its time left, so a test can wait
/// for it to run out.
fn feed_expiring(f: &mut Fixture, notice: &Value) -> ReviewIdentity {
    let wall = notice["expires_at_ms"].as_i64().unwrap() - 8_000;
    feed_at(f, notice, wall).expect("the review is listed")
}

/// Opens `identity` in the window `key` names (the first when none), by
/// itself or, when not `itself`, as a later step of the person's action.
fn show_in(
    rt: &mut Runtime<App>,
    key: Option<&str>,
    identity: &ReviewIdentity,
    itself: bool,
) -> Option<u64> {
    let mut opening = None;
    let open = |s: &mut App, tx: &mut Tx| {
        let which = s.windows.id_of(tx.window_key());
        let by = if itself {
            By::Itself(which)
        } else {
            By::Later(which)
        };
        opening = show(s, by, identity);
    };
    match key {
        Some(key) => in_window(rt, key, open),
        None => rt.update(open),
    }
    opening
}

/// One frame, then what the window's frame-drawn hook and poll make of it,
/// at the clock that frame drew at.
fn step(rt: &mut Runtime<App>, dt: f64) {
    rt.frame(dt);
    // The time all windows share, as the window's own poll takes it.
    rt.update(|s, tx| s.gate_clock = crate::shared_clock::now(s, tx).seconds());
    crate::windows::frame_drawn(rt);
    rt.update(|s, tx| {
        poll(s, tx);
    });
    rt.frame(0.);
}

fn settle(rt: &mut Runtime<App>) {
    for _ in 0..3 {
        step(rt, 1. / 60.);
    }
}

/// Longer than the input gate's wait.
fn wait_out(rt: &mut Runtime<App>) {
    step(rt, 0.6);
}

fn drawn(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting && !element.inert)
}

/// Whether the dialog draws `key` as a control that acts.
fn live(rt: &Runtime<App>, key: &str) -> bool {
    drawn(rt, key).is_some_and(|button| !button.disabled)
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.text.as_deref() == Some(words) && !element.exiting)
}

#[derive(Clone, Copy, Debug)]
enum By3 {
    Pointer,
    ScreenReader,
    Return,
}

/// Presses `key` as the person would: with the pointer, with a screen
/// reader, or, for Approve, with Return on the dialog's own surface.
fn press_on(rt: &mut Runtime<App>, key: &str, how: By3) {
    match how {
        By3::Pointer => click(rt, rect_of(rt, key).expect("the button is drawn")),
        By3::ScreenReader => {
            rt.accessibility_action(key, Action::Click, None);
            rt.frame(0.);
        }
        By3::Return => {
            rt.update(|_, tx| tx.focus(SURFACE, true));
            rt.frame(0.);
            rt.key(KeyEvent {
                key: Key::Enter,
                mods: Mods::default(),
            });
            rt.frame(0.);
        }
    }
}

fn take(rt: &mut Runtime<App>) -> Vec<PairedCheck> {
    let mut pending = Vec::new();
    rt.update(|s, _| pending = take_checks(s));
    pending
}

/// Runs one pressed check, which asks the window right before it opens,
/// and hands its result back to the window.
fn verify(rt: &mut Runtime<App>, check: PairedCheck) {
    let result =
        check.verify(|handoff, verification| may_verify(&rt.state, handoff, &verification));
    rt.update(|s, _| checked(s, result));
}

fn busy(rt: &Runtime<App>) -> bool {
    rt.state.data.approval_keys.full_reviews.verification.busy()
}

fn answers(operations: &[Operation]) -> Vec<&'static str> {
    operations.iter().map(|operation| operation.kind).collect()
}

/// Approve with the pointer, a screen reader or Return goes through the
/// gate once, for exactly the drawn operation, opens one check and sends
/// one answer; a second press while the first is under way does nothing.
#[tokio::test]
async fn approve_passes_the_gate_once_and_sends_one_checked_answer() {
    for how in [By3::Pointer, By3::ScreenReader, By3::Return] {
        let mut f = Fixture::one((980., 640.));
        let identity = f.feed(&shared()).unwrap();
        let opening = f.show(&identity);
        assert!(live(&f.rt, APPROVE), "{how:?}: Approve acts once read");
        press_on(&mut f.rt, APPROVE, how);
        let passed = crate::gate::take_authorized();
        assert_eq!(answers(&passed), ["review.approve"], "{how:?}");
        assert_eq!(passed[0].target, opening.to_string());
        assert!(busy(&f.rt), "{how:?}: the press took the app's check");
        settle(&mut f.rt);
        assert!(!live(&f.rt, APPROVE) && !live(&f.rt, DECLINE), "{how:?}");
        // Pressed again while its check waits: nothing passes the gate.
        press_on(&mut f.rt, APPROVE, how);
        press_on(&mut f.rt, DECLINE, By3::Pointer);
        assert!(crate::gate::take_authorized().is_empty(), "{how:?}");
        assert_eq!(f.run_checks(), 1);
        assert_eq!(f.checks(), 1, "{how:?}: one system check");
        assert!(!busy(&f.rt), "{how:?}: the check returned");
        assert_eq!(
            f.send().await,
            [Some(ReviewAnswerStatus::Acknowledged)],
            "{how:?}"
        );
        assert_eq!(
            f.link.answers(),
            [(
                "approve".into(),
                shared()["request_id"].as_str().unwrap().into()
            )],
            "{how:?}"
        );
        assert_eq!(f.run_checks(), 0);
        assert!(f.send().await.is_empty());
    }
}

/// A press waits out the gate's wait after the review comes into sight,
/// and again after a cover and its closing, even when both fall between
/// two polls and no frame was drawn while it was covered.
#[tokio::test]
async fn a_press_waits_out_the_gate_again_after_a_cover_even_between_polls() {
    let mut f = Fixture::one((980., 640.));
    let identity = f.feed(&shared()).unwrap();
    show_in(&mut f.rt, None, &identity, true).unwrap();
    settle(&mut f.rt);
    // In sight for less than the wait: the gate is never asked.
    let _ = crate::gate::take_attempted();
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    assert!(crate::gate::take_attempted().is_empty());
    wait_out(&mut f.rt);
    for frames in [false, true] {
        // Covered and shown again with no frame between.
        f.rt.update(|s, _| {
            let which = s.windows.first_id();
            s.cover_with_reader(which, Dialog::SettingsProtection("cover".into()), None);
            s.close_dialog(which);
        });
        if frames {
            settle(&mut f.rt);
        }
        press_on(&mut f.rt, APPROVE, By3::Pointer);
        assert!(
            crate::gate::take_attempted().is_empty(),
            "a press right after the cover went through (frames: {frames})"
        );
        assert!(!busy(&f.rt));
    }
    // Positive control: once in sight for the wait again, it goes.
    wait_out(&mut f.rt);
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
    assert_eq!(f.run_checks(), 1);
    assert_eq!(f.checks(), 1);
}

/// What happens between the press and its check decides whether the check
/// opens: the window losing focus to the check opens it, but a cover, a
/// Close, a move to another window, new contents in the same dialog, the
/// review's end or a new watch's listing of it, and its deadline, each send
/// nothing and open no check. Each gives the app's check back, so another
/// press can take it.
#[tokio::test]
async fn only_an_unchanged_opening_opens_its_check_and_sends() {
    for change in [
        "focus",
        "cover",
        "close",
        "move",
        "replaced",
        "withdrawal",
        "replay",
        "deadline",
    ] {
        let (rt, b) = two_windows();
        let mut f = Fixture::new(rt, &[PEER]);
        let identity = f.feed(&shared()).unwrap();
        f.show(&identity);
        press_on(&mut f.rt, APPROVE, By3::Pointer);
        assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
        let pending = take(&mut f.rt);
        assert_eq!(pending.len(), 1);
        match change {
            "focus" => f.rt.update(|s, tx| {
                crate::gate::focus(s, false, tx);
                crate::gate::focus(s, true, tx);
            }),
            "cover" => f.rt.update(|s, _| {
                let which = s.windows.first_id();
                s.cover_with_reader(which, Dialog::SettingsProtection("cover".into()), None);
                s.close_dialog(which);
            }),
            "close" => {
                let close = rect_of(&f.rt, CLOSE_BUTTON).unwrap();
                click(&mut f.rt, close);
            }
            "move" => {
                assert!(show_in(&mut f.rt, Some(&b), &identity, false).is_some());
            }
            "replaced" => f.rt.update(|s, tx| {
                let which = s.windows.first_id();
                let now = crate::gate::now(s);
                let facts = listed(&s.data.approval_keys, &identity, now).unwrap();
                let card = Card::verified(facts.facts.presentation());
                assert!(presence_review::replace(s, which, card, tx).is_some());
            }),
            "withdrawal" => {
                f.feed(&ended(&shared()));
            }
            "replay" => {
                // The watch went and came back with the same review: what
                // answers it now is new, and the press was for the old.
                let mut visit = None;
                f.rt.update(|s, _| visit = Some(watch(&mut s.data.approval_keys, PEER)));
                f.visits = vec![(PEER, visit.unwrap())];
                f.feed(&shared()).unwrap();
            }
            "deadline" => step(&mut f.rt, 300.),
            _ => unreachable!(),
        }
        for check in pending {
            verify(&mut f.rt, check);
        }
        let opened = usize::from(change == "focus");
        assert_eq!(f.checks(), opened, "{change}: checks");
        assert!(!busy(&f.rt), "{change}: the app's check came back");
        let sent = f.send().await;
        assert_eq!(sent.len(), opened, "{change}: answers");
        assert_eq!(f.link.answers().len(), opened, "{change}: answers sent");
    }
}

/// While one review's check is open, Approve on another, in another
/// window, is drawn off and does nothing however it is pressed; Decline
/// there still answers at once. Once the check returns, Approve acts there
/// again.
#[tokio::test]
async fn one_check_at_a_time_across_windows_and_decline_still_answers() {
    let (rt, b) = two_windows();
    let mut f = Fixture::new(rt, &[PEER]);
    let first = f.feed(&shared()).unwrap();
    let second = f.feed(&targeted()).unwrap();
    f.show(&first);
    show_in(&mut f.rt, Some(&b), &second, true).expect("the second review opens in B");
    f.rt.with_window(&b, |w| {
        settle(w);
        wait_out(w);
        assert!(live(w, APPROVE), "B's Approve acts while no check is open");
    });
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
    f.rt.with_window(&b, |w| {
        settle(w);
        assert!(
            !live(w, APPROVE),
            "B's Approve is off while A's check is open"
        );
        assert!(live(w, DECLINE));
        for how in [By3::Pointer, By3::ScreenReader, By3::Return] {
            press_on(w, APPROVE, how);
        }
    });
    assert!(
        crate::gate::take_authorized().is_empty(),
        "B's Approve passed"
    );
    f.rt.with_window(&b, |w| press_on(w, DECLINE, By3::Pointer));
    assert_eq!(answers(&crate::gate::take_authorized()), ["review.decline"]);
    assert_eq!(f.checks(), 0, "Decline opened a check");
    assert_eq!(
        f.send().await,
        [Some(ReviewAnswerStatus::Acknowledged)],
        "the decline went while the check waited"
    );
    assert_eq!(f.run_checks(), 1);
    assert_eq!(f.send().await, [Some(ReviewAnswerStatus::Acknowledged)]);
    let id = |notice: Value| notice["request_id"].as_str().unwrap().to_owned();
    assert_eq!(
        f.link.answers(),
        [
            ("decline".into(), id(targeted())),
            ("approve".into(), id(shared())),
        ]
    );
    assert_eq!(f.checks(), 1);
}

/// A check the person cancels sends nothing, not even a decline, gives the
/// app's check back and leaves the review open with the cancelled words;
/// only a new press, through the gate again, opens another check.
#[tokio::test]
async fn a_cancelled_check_sends_nothing_and_waits_for_a_new_press() {
    let mut f = Fixture::one((980., 640.));
    let identity = f.feed(&targeted()).unwrap();
    f.show(&identity);
    *f.outcome.lock().unwrap() = CheckOutcome::CancelledOrDeclined;
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    assert_eq!(f.run_checks(), 1);
    assert_eq!(f.checks(), 1);
    assert!(
        f.send().await.is_empty(),
        "a cancelled check sent an answer"
    );
    assert!(!busy(&f.rt));
    settle(&mut f.rt);
    assert!(shows(&f.rt, presence_review_cancelled()));
    // The cancellation alone opens nothing again.
    assert_eq!(f.run_checks(), 0);
    let _ = crate::gate::take_authorized();
    *f.outcome.lock().unwrap() = CheckOutcome::Approved;
    wait_out(&mut f.rt);
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
    assert_eq!(f.run_checks(), 1);
    assert_eq!(f.checks(), 2);
    assert_eq!(f.send().await, [Some(ReviewAnswerStatus::Acknowledged)]);
}

#[tokio::test]
async fn a_returning_check_cannot_authorize_the_same_review_reopened() {
    let mut f = Fixture::one((980., 640.));
    let identity = f.feed(&targeted()).unwrap();
    let first = f.show(&identity);
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    let check = take(&mut f.rt).pop().expect("check started");
    let completed = check.verify(|h, v| may_verify(&f.rt.state, h, &v));
    assert_eq!(f.checks(), 1);
    escape(&mut f.rt);
    let second = show_in(&mut f.rt, None, &identity, false).expect("person reopens");
    assert_ne!(first, second);
    settle(&mut f.rt);
    wait_out(&mut f.rt);
    f.rt.update(|s, _| checked(s, completed));
    assert!(!busy(&f.rt));
    assert!(f.send().await.is_empty());
    assert!(f.link.answers().is_empty());
    settle(&mut f.rt);
    assert!(live(&f.rt, APPROVE));
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    assert_eq!(f.run_checks(), 1);
    assert_eq!(f.checks(), 2);
    assert_eq!(f.send().await, [Some(ReviewAnswerStatus::Acknowledged)]);
    assert_eq!(f.link.answers().len(), 1);
}

fn presence_review_cancelled() -> &'static str {
    alfonso_core::operator_review::local::CHECK_FAILED_MESSAGE
}

/// A press on Approve while it is drawn off, because the list is unread,
/// never answers, not even once the list is read while the press is held,
/// and neither does Return from the surface. Reading itself answers
/// nothing. A press after the reading is the positive control.
#[tokio::test]
async fn a_press_made_while_approve_was_off_never_answers_once_read() {
    let mut f = Fixture::one((980., 640.));
    let long = rewritten(&shared(), "Enable many example settings", 40);
    let identity = f.feed(&long).unwrap();
    f.show(&identity);
    assert!(!live(&f.rt, APPROVE), "a long list starts unread");
    let _ = crate::gate::take_attempted();
    // Return from the surface, just before the end of the list shows.
    press_on(&mut f.rt, APPROVE, By3::Return);
    // A pointer held on the drawn-off Approve while the list is read.
    let button = rect_of(&f.rt, APPROVE).unwrap();
    let (x, y) = (button[0] + button[2] / 2., button[1] + button[3] / 2.);
    f.rt.pointer_move(x, y);
    f.rt.pointer_down(x, y);
    f.rt.key(KeyEvent {
        key: Key::End,
        mods: Mods::default(),
    });
    settle(&mut f.rt);
    wait_out(&mut f.rt);
    assert!(live(&f.rt, APPROVE), "the list was read");
    f.rt.pointer_up(x, y);
    settle(&mut f.rt);
    assert!(
        crate::gate::take_attempted().is_empty(),
        "a press made while Approve was off reached the gate"
    );
    assert_eq!(f.run_checks(), 0);
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
    assert_eq!(f.run_checks(), 1);
}

/// Close and Escape keep a review from opening by itself again, however
/// often its computer repeats it, across a new watch too, until its time
/// runs out: a shared one is hidden here altogether, one only this computer
/// answers can still be opened by the person. Neither answers it. Another
/// computer's review with the same id, a review of the same request with
/// other contents, and a dialog that went for any other reason, are not
/// kept closed.
#[tokio::test]
async fn close_and_escape_keep_a_review_from_coming_back_until_its_time_runs_out() {
    for (notice, how) in [
        (shared(), "close"),
        (shared(), "escape"),
        (targeted(), "close"),
        (targeted(), "escape"),
    ] {
        let mut f = Fixture::new(window_of((980., 640.)), &[PEER, OTHER]);
        let identity = f.feed(&notice).unwrap();
        f.show(&identity);
        match how {
            "close" => {
                let close = rect_of(&f.rt, CLOSE_BUTTON).unwrap();
                click(&mut f.rt, close);
            }
            _ => {
                f.rt.key(KeyEvent {
                    key: Key::Escape,
                    mods: Mods::default(),
                });
                f.rt.frame(0.);
            }
        }
        assert!(presence_review::on_top(&f.rt.state, f.rt.state.windows.first_id()).is_none());
        assert!(crate::gate::take_attempted().is_empty(), "{how} answered");
        f.feed(&notice).unwrap();
        assert_eq!(show_in(&mut f.rt, None, &identity, true), None, "{how}");
        // A new watch repeats it: still closed.
        let mut visit = None;
        f.rt.update(|s, _| visit = Some(watch(&mut s.data.approval_keys, PEER)));
        f.visits.retain(|(peer, _)| *peer != PEER);
        f.visits.push((PEER, visit.unwrap()));
        assert_eq!(f.feed(&notice).as_ref(), Some(&identity));
        assert_eq!(show_in(&mut f.rt, None, &identity, true), None, "{how}");
        let person = show_in(&mut f.rt, None, &identity, false);
        let shared = notice.get("request_ref").is_some();
        assert_eq!(person.is_some(), !shared, "{how}: opened by the person");
        if person.is_some() {
            f.rt.update(|s, _| s.close_dialog(s.windows.first_id()));
        }
        // The same request from another computer is its own review.
        let other = f.feed_from(OTHER, &notice).unwrap();
        assert_ne!(other, identity);
        assert!(show_in(&mut f.rt, None, &other, true).is_some());
        // Going for another reason keeps nothing closed.
        f.rt.update(|s, _| s.close_dialog(s.windows.first_id()));
        assert!(show_in(&mut f.rt, None, &other, true).is_some());
        f.rt.update(|s, _| s.close_dialog(s.windows.first_id()));
        // The same request with other contents, on the next watch after
        // the first ended, is another review, and opens by itself.
        f.feed(&ended(&notice));
        let mut visit = None;
        f.rt.update(|s, _| visit = Some(watch(&mut s.data.approval_keys, PEER)));
        f.visits.retain(|(peer, _)| *peer != PEER);
        f.visits.push((PEER, visit.unwrap()));
        let changed = f
            .feed(&rewritten(&notice, "Enable other example settings", 1))
            .unwrap();
        assert_ne!(changed, identity);
        assert!(show_in(&mut f.rt, None, &changed, true).is_some(), "{how}");
        assert_eq!(f.checks(), 0);
        assert!(f.send().await.is_empty());
    }
}

/// One review shows in one window at a time. Opened in another window by
/// the person, it moves there as a new opening: a press in the first
/// window, held from before, answers nothing; the new opening waits out the
/// gate in its window and then answers once.
#[tokio::test]
async fn a_review_answers_only_in_the_window_and_opening_that_show_it() {
    let (rt, b) = two_windows();
    let mut f = Fixture::new(rt, &[PEER]);
    let identity = f.feed(&targeted()).unwrap();
    let first = f.show(&identity);
    let button = rect_of(&f.rt, APPROVE).unwrap();
    let (x, y) = (button[0] + button[2] / 2., button[1] + button[3] / 2.);
    f.rt.pointer_move(x, y);
    f.rt.pointer_down(x, y);
    let second = show_in(&mut f.rt, Some(&b), &identity, false).expect("it moves to B");
    assert_ne!(first, second);
    f.rt.pointer_up(x, y);
    settle(&mut f.rt);
    assert!(presence_review::on_top(&f.rt.state, f.rt.state.windows.first_id()).is_none());
    assert!(crate::gate::take_attempted().is_empty());
    f.rt.with_window(&b, |w| {
        *w.state
            .windows
            .get_mut(w.state.windows.id_of(w.window_key()))
            .gate = Gate::settled(crate::gate::now(&w.state));
        settle(w);
        press_on(w, APPROVE, By3::Pointer);
    });
    assert!(
        crate::gate::take_attempted().is_empty(),
        "B's new opening answered inside the gate's wait"
    );
    f.rt.with_window(&b, |w| {
        wait_out(w);
        press_on(w, APPROVE, By3::Pointer);
    });
    let passed = crate::gate::take_authorized();
    assert_eq!(answers(&passed), ["review.approve"]);
    assert_eq!(passed[0].target, second.to_string());
    assert_eq!(f.run_checks(), 1);
    assert_eq!(f.send().await, [Some(ReviewAnswerStatus::Acknowledged)]);
}

/// A pointer held on a live Approve answers nothing when, before it is let
/// go, the review is withdrawn, its time runs out, or a new watch lists it
/// again, which makes what answers it new and starts the gate's wait over.
/// Let go with nothing changed, the same press answers once.
#[tokio::test]
async fn a_held_press_answers_nothing_once_its_review_changed_under_it() {
    for change in ["none", "withdrawal", "expiry", "new watch"] {
        let mut f = Fixture::one((980., 640.));
        let identity = f.feed(&shared()).unwrap();
        f.show(&identity);
        let _ = crate::gate::take_attempted();
        let button = rect_of(&f.rt, APPROVE).unwrap();
        let (x, y) = (button[0] + button[2] / 2., button[1] + button[3] / 2.);
        f.rt.pointer_move(x, y);
        f.rt.pointer_down(x, y);
        match change {
            "withdrawal" => {
                f.feed(&ended(&shared()));
            }
            "expiry" => step(&mut f.rt, 300.),
            "new watch" => {
                let mut visit = None;
                f.rt.update(|s, _| visit = Some(watch(&mut s.data.approval_keys, PEER)));
                f.visits = vec![(PEER, visit.unwrap())];
                f.feed(&shared()).unwrap();
            }
            _ => {}
        }
        f.rt.pointer_up(x, y);
        f.rt.frame(0.);
        let passed = crate::gate::take_authorized();
        if change == "none" {
            assert_eq!(answers(&passed), ["review.approve"]);
            assert_eq!(f.run_checks(), 1);
            continue;
        }
        assert!(passed.is_empty(), "{change}: the held press answered");
        assert_eq!(f.run_checks(), 0, "{change}");
        if change == "new watch" {
            // The same facts, listed again, answer only after a new wait.
            settle(&mut f.rt);
            press_on(&mut f.rt, APPROVE, By3::Pointer);
            assert!(crate::gate::take_authorized().is_empty());
            wait_out(&mut f.rt);
            press_on(&mut f.rt, APPROVE, By3::Pointer);
            assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
            assert_eq!(f.run_checks(), 1);
        }
    }
}

/// When the watch goes, the open review stays in sight with both answers
/// off, its time still running and the dialog's row saying the computer
/// can't be reached; a press does nothing. Listed again on a new watch, it
/// answers once more, after the gate's wait.
#[tokio::test]
async fn a_lost_watch_keeps_the_review_in_sight_with_both_answers_off() {
    let mut f = Fixture::one((980., 640.));
    let identity = f.feed(&targeted()).unwrap();
    f.show(&identity);
    f.rt.update(|s, _| s.data.approval_keys.retire_presence(PEER));
    settle(&mut f.rt);
    assert!(presence_review::on_top(&f.rt.state, f.rt.state.windows.first_id()).is_some());
    assert!(!live(&f.rt, APPROVE) && !live(&f.rt, DECLINE));
    assert!(shows(
        &f.rt,
        &words::watch_closed(targeted()["computer_name"].as_str().unwrap())
    ));
    for key in [APPROVE, DECLINE] {
        press_on(&mut f.rt, key, By3::ScreenReader);
    }
    assert!(crate::gate::take_attempted().is_empty());
    let mut visit = None;
    f.rt.update(|s, _| visit = Some(watch(&mut s.data.approval_keys, PEER)));
    f.visits = vec![(PEER, visit.unwrap())];
    // A new watch that hasn't listed it yet hasn't ended it either.
    settle(&mut f.rt);
    assert!(!shows(&f.rt, words::ALREADY_ANSWERED));
    assert_eq!(f.feed(&targeted()).as_ref(), Some(&identity));
    settle(&mut f.rt);
    wait_out(&mut f.rt);
    assert!(live(&f.rt, APPROVE) && live(&f.rt, DECLINE));
    crate::source::screen_reader::played::person_agrees(&mut f.rt);
    press_on(&mut f.rt, DECLINE, By3::ScreenReader);
    assert!(answers(&crate::gate::take_authorized()).is_empty());
    press_on(&mut f.rt, DECLINE, By3::ScreenReader);
    assert_eq!(answers(&crate::gate::take_authorized()), ["review.decline"]);
    assert_eq!(f.send().await, [Some(ReviewAnswerStatus::Acknowledged)]);
    // The answer was taken: the dialog leaves, and that watch's end after
    // it brings nothing back.
    settle(&mut f.rt);
    assert!(!f.open());
    f.feed(&ended_as(&targeted(), "answered"));
    settle(&mut f.rt);
    assert!(!f.open());
}

/// What the dialog says in place of its Close and Decline instructions.
fn end_line(rt: &Runtime<App>) -> String {
    drawn(rt, presence_review::END_KEY)
        .and_then(|line| line.text)
        .unwrap()
}

/// Whether the dialog's clock line counts down, as in "4:59".
fn counts_down(rt: &Runtime<App>) -> bool {
    drawn(rt, "review-clock")
        .and_then(|line| line.text)
        .is_some_and(|line| {
            line.split_once(':').is_some_and(|(minutes, seconds)| {
                minutes.parse::<u32>().is_ok() && seconds.parse::<u32>().is_ok()
            })
        })
}

fn says_unreachable(rt: &Runtime<App>, notice: &Value) -> bool {
    shows(
        rt,
        &words::watch_closed(notice["computer_name"].as_str().unwrap()),
    )
}

impl Fixture {
    /// `PEER`'s watch goes, with no word about its reviews.
    fn disconnect(&mut self) {
        self.rt
            .update(|s, _| s.data.approval_keys.retire_presence(PEER));
    }

    /// `PEER`'s watch opens again, listing nothing yet.
    fn reconnect(&mut self) {
        let mut visit = None;
        self.rt
            .update(|s, _| visit = Some(watch(&mut s.data.approval_keys, PEER)));
        self.visits.retain(|(peer, _)| *peer != PEER);
        self.visits.push((PEER, visit.unwrap()));
    }
}

/// An open review whose computer says it ended draws that reason, and keeps
/// it when the watch goes and when a new one opens, with both answers off
/// throughout. A shared review's answer and withdrawal share their words.
/// Listed as open once more, it counts down and answers again.
#[tokio::test]
async fn an_ended_review_says_why_and_keeps_saying_it_after_a_disconnect() {
    for (notice, reason, expected) in [
        (targeted(), "withdrawn", words::WITHDRAWN),
        (targeted(), "expired", words::EXPIRED),
        (targeted(), "answered", words::ALREADY_ANSWERED),
        (shared(), "withdrawn", words::SHARED_ENDED),
        (shared(), "expired", words::EXPIRED),
        (shared(), "answered", words::SHARED_ENDED),
    ] {
        // The watch goes either after the end was drawn or before any frame.
        for drawn_first in [true, false] {
            let mut f = Fixture::one((980., 640.));
            let identity = f.feed(&notice).unwrap();
            f.show(&identity);
            assert!(counts_down(&f.rt), "{expected}: open before its end");
            f.feed(&ended_as(&notice, reason));
            if drawn_first {
                settle(&mut f.rt);
                assert_eq!(end_line(&f.rt), expected, "{reason}");
            }
            for change in ["disconnect", "reconnect"] {
                match change {
                    "disconnect" => f.disconnect(),
                    _ => f.reconnect(),
                }
                settle(&mut f.rt);
                assert_eq!(end_line(&f.rt), expected, "{reason}, then {change}");
                assert!(!says_unreachable(&f.rt, &notice), "{reason}, {change}");
                assert!(!live(&f.rt, APPROVE) && !live(&f.rt, DECLINE));
            }
            assert_eq!(f.feed(&notice).as_ref(), Some(&identity));
            settle(&mut f.rt);
            wait_out(&mut f.rt);
            assert!(counts_down(&f.rt), "{reason}: listed as open again");
            assert!(live(&f.rt, APPROVE) && live(&f.rt, DECLINE));
        }
    }
}

/// A watch that goes without ending the review leaves its time running and
/// says only that the computer can't be reached, across a new watch that
/// hasn't listed it too. Its own time then runs out as usual.
#[tokio::test]
async fn a_disconnect_alone_never_says_the_review_ended() {
    for notice in [targeted(), shared()] {
        let mut f = Fixture::one((980., 640.));
        let identity = feed_expiring(&mut f, &notice);
        f.show(&identity);
        f.disconnect();
        for reconnected in [false, true] {
            if reconnected {
                f.reconnect();
            }
            settle(&mut f.rt);
            assert!(counts_down(&f.rt), "reconnected: {reconnected}");
            assert!(says_unreachable(&f.rt, &notice));
            for ended in [
                words::WITHDRAWN,
                words::EXPIRED,
                words::ALREADY_ANSWERED,
                words::SHARED_ENDED,
            ] {
                assert!(!shows(&f.rt, ended), "{ended:?} with no end");
            }
        }
        step(&mut f.rt, 8.);
        assert_eq!(end_line(&f.rt), words::EXPIRED);
    }
}

/// A review whose time ran out in sight keeps saying it expired when its
/// computer's withdrawal arrives after that.
#[tokio::test]
async fn a_late_withdrawal_leaves_an_expired_review_expired() {
    let mut f = Fixture::one((980., 640.));
    let identity = feed_expiring(&mut f, &targeted());
    f.show(&identity);
    step(&mut f.rt, 8.);
    assert_eq!(end_line(&f.rt), words::EXPIRED);
    f.feed(&ended(&targeted()));
    settle(&mut f.rt);
    assert_eq!(end_line(&f.rt), words::EXPIRED);
}

/// One review's end says nothing about another from the same computer, open
/// in another window: that one still counts down and answers, and after the
/// watch goes each keeps its own words.
#[tokio::test]
async fn one_reviews_end_leaves_an_unrelated_review_as_it_was() {
    let (rt, b) = two_windows();
    let mut f = Fixture::new(rt, &[PEER]);
    let first = f.feed(&targeted()).unwrap();
    let second = f.feed(&shared()).unwrap();
    f.show(&first);
    show_in(&mut f.rt, Some(&b), &second, true).expect("the second review opens in B");
    f.rt.with_window(&b, |w| {
        settle(w);
        wait_out(w);
    });
    f.feed(&ended(&targeted()));
    settle(&mut f.rt);
    assert_eq!(end_line(&f.rt), words::WITHDRAWN);
    f.rt.with_window(&b, |w| {
        settle(w);
        assert!(counts_down(w), "the second review is still open");
        assert!(live(w, APPROVE) && live(w, DECLINE));
    })
    .expect("B is open");
    f.disconnect();
    settle(&mut f.rt);
    assert_eq!(end_line(&f.rt), words::WITHDRAWN);
    f.rt.with_window(&b, |w| {
        settle(w);
        assert!(counts_down(w), "a disconnect ended the second review");
        assert!(says_unreachable(w, &shared()));
        assert!(!live(w, APPROVE) && !live(w, DECLINE));
    })
    .expect("B is open");
}

/// Takes what the local service published since the last call into the
/// window's data, until `done` says it holds what the test waits for.
async fn take_local(
    rt: &mut Runtime<App>,
    play: &mut super::operator_local::tests::Play,
    what: &str,
    done: impl Fn(&App) -> bool,
) {
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            while let Ok(change) = play.changes.try_recv() {
                rt.update(|s, _| (change.apply)(&mut s.data, WALL));
            }
            if done(&rt.state) {
                return;
            }
            play.wake.notified().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("expected {what}"));
}

/// The app's one check spans both sources: while this computer's daemon
/// checks the person for a local review's Approve, a paired review's Approve
/// is off and does nothing, until the daemon's reply comes back. The local
/// answer goes to the daemon's real service once, through the gate.
#[tokio::test]
async fn a_local_approve_holds_the_one_check_until_the_daemon_replies() {
    use super::operator_local::tests::{OPS, Wire, push_record, recorded_call, watch_record};
    use subc_protocol::FrameType;

    let mut wire = Wire::connect().await;
    let mut play = super::operator_local::tests::serving();
    // Received two minutes before its recorded expiry, so it stays open
    // through the test; the recording's own receipt leaves it one second.
    play.time.lock().unwrap().0 = 1_796_687_880_000;
    play.offer(&wire, &OPS);
    let watching = recorded_call(&mut wire, watch_record()).await;
    for event in ["snapshot_begin", "open", "snapshot_end"] {
        wire.send(&watching, FrameType::Push, push_record(5, event))
            .await;
    }
    let mut f = Fixture::one((980., 640.));
    take_local(&mut f.rt, &mut play, "the local review", |s| {
        s.data
            .approval_keys
            .local_reviews
            .as_ref()
            .is_some_and(|(_, rows)| rows.iter().any(|row| row.4.is_some()))
    })
    .await;
    let local =
        f.rt.state
            .data
            .approval_keys
            .local_reviews
            .as_ref()
            .unwrap()
            .1[0]
            .0
            .identity()
            .clone();
    f.show(&local);
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
    assert!(busy(&f.rt));
    let answering = wire.next().await;
    assert_eq!(answering.header.ty, FrameType::Request);
    let body: Value = serde_json::from_slice(&answering.body).unwrap();
    assert_eq!(
        (body["op"].as_str(), body["decision"].as_str()),
        (Some(OPS[1]), Some("approve"))
    );

    // A paired review opened over it can't open a second check.
    let paired = f.feed(&shared()).unwrap();
    show_in(&mut f.rt, None, &paired, false).expect("the paired review opens");
    settle(&mut f.rt);
    wait_out(&mut f.rt);
    assert!(!live(&f.rt, APPROVE) && live(&f.rt, DECLINE));
    press_on(&mut f.rt, APPROVE, By3::ScreenReader);
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(f.run_checks(), 0);

    wire.send(
        &answering,
        FrameType::Response,
        &json!({"op": OPS[1], "outcome": "confirmed"}),
    )
    .await;
    take_local(&mut f.rt, &mut play, "the local answer's reply", |s| {
        s.data
            .approval_keys
            .local_reviews
            .as_ref()
            .is_some_and(|(_, rows)| rows.iter().any(|row| row.3 == LocalStatus::Confirmed))
    })
    .await;
    settle(&mut f.rt);
    assert!(!busy(&f.rt), "the daemon's reply gave the check back");
    assert!(live(&f.rt, APPROVE));
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
    assert_eq!(f.run_checks(), 1);
    assert_eq!(f.checks(), 1, "the daemon's own check is not the store's");

    // The answered local review left on its own while the paired one
    // covered it.
    escape(&mut f.rt);
    settle(&mut f.rt);
    assert!(!f.open(), "the answered local review shows again");
    wire.quiet().await;
}

fn escape(rt: &mut Runtime<App>) {
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

/// A paired computer's card pressed here waits for that computer's short
/// request, to approve it without a second press. A full review from that
/// computer never spends that wait: it arrives with no check, ends the
/// wait, and answers only through its own press.
#[tokio::test]
async fn a_full_review_never_spends_a_cards_waiting_press() {
    let mut f = Fixture::one((980., 640.));
    f.rt.update(|s, _| {
        let which = s.windows.first_id();
        let operation = Operation {
            kind: "ask.answer",
            target: "card".into(),
            choice: words::VERIFY_TO_APPROVE.into(),
        };
        assert_eq!(
            super::super::allows_expecting(
                s,
                which,
                "Approve",
                &operation,
                Press::Direct,
                PEER,
                "card"
            ),
            Some(true)
        );
    });
    let _ = crate::gate::take_authorized();
    let identity = f.feed(&shared()).unwrap();
    f.rt.update(|s, tx| {
        super::super::poll(s, tx);
    });
    let facts = super::super::review_pairing(&f.rt.state.data.approval_keys, PEER).unwrap();
    let gate = &f.rt.state.windows.get(f.rt.state.windows.first_id()).gate;
    assert!(
        gate.awaited_presence(&facts, crate::gate::now(&f.rt.state))
            .is_none(),
        "the card's press still waits"
    );
    assert_eq!(f.run_checks(), 0);
    assert_eq!(f.checks(), 0, "the full review opened a check by itself");
    f.show(&identity);
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
    assert_eq!(f.run_checks(), 1);
    assert_eq!(f.checks(), 1);
}

impl Fixture {
    /// Whether the first window shows a full review on top.
    fn open(&self) -> bool {
        presence_review::on_top(&self.rt.state, self.rt.state.windows.first_id()).is_some()
    }

    /// Opens each new review by itself, as live sources do.
    fn offering(&mut self) {
        self.rt
            .update(|s, _| s.data.approval_keys.full_reviews.offers = true);
    }

    /// The requests Approvals in the title bar lists as closed unanswered.
    fn waiting(&mut self) -> Vec<(String, String)> {
        self.rt.update(|s, tx| {
            super::super::poll(s, tx);
        });
        self.rt
            .state
            .data
            .approval_keys
            .cells
            .waiting
            .iter()
            .map(|row| (row.computer.clone(), row.request_id.clone()))
            .collect()
    }
}

/// A new review opens by itself in the window the person is in, once: closed
/// without an answer it stays closed, however often its computer repeats it.
/// One only this computer can answer then waits in Approvals, whose row
/// opens it again to answer; one another device can answer doesn't.
#[tokio::test]
async fn a_new_review_opens_by_itself_once() {
    for (notice, listed) in [(targeted(), true), (shared(), false)] {
        let mut f = Fixture::one((980., 640.));
        f.offering();
        f.feed(&notice).unwrap();
        settle(&mut f.rt);
        assert!(f.open(), "the review opens by itself");
        assert!(f.waiting().is_empty(), "a review in sight isn't listed");
        escape(&mut f.rt);
        for _ in 0..2 {
            f.feed(&notice);
            settle(&mut f.rt);
            assert!(!f.open(), "closed, it opened again by itself");
        }
        let rows = f.waiting();
        assert_eq!(rows.len(), usize::from(listed));
        let Some(row) = rows.first() else { continue };
        let mut reopened = false;
        f.rt.update(|s, tx| {
            reopened = live::reopen(s, crate::dialog::one_holder::By::Press(tx), row);
        });
        settle(&mut f.rt);
        assert!(reopened && f.open());
        assert!(f.waiting().is_empty());
        wait_out(&mut f.rt);
        press_on(&mut f.rt, DECLINE, By3::Pointer);
        assert_eq!(answers(&crate::gate::take_authorized()), ["review.decline"]);
    }
}

/// The person's own answer ends the review: its button says it's on its way,
/// and the dialog closes at once, without a word about an answer elsewhere,
/// whether the other computer says so before it replies or after.
#[tokio::test]
async fn the_persons_own_answer_closes_the_review_without_a_word() {
    for notice in [targeted(), shared()] {
        for approve in [true, false] {
            for end_first in [true, false] {
                let case = format!("approve {approve}, end first {end_first}");
                let mut f = Fixture::one((980., 640.));
                let identity = f.feed(&notice).unwrap();
                f.show(&identity);
                let (button, on_its_way) = if approve {
                    (APPROVE, words::APPROVING)
                } else {
                    (DECLINE, words::DECLINING)
                };
                press_on(&mut f.rt, button, By3::Pointer);
                assert_eq!(crate::gate::take_authorized().len(), 1, "{case}");
                settle(&mut f.rt);
                assert!(shows(&f.rt, on_its_way), "{case}: pressed");
                assert_eq!(f.run_checks(), usize::from(approve), "{case}");
                settle(&mut f.rt);
                assert!(shows(&f.rt, on_its_way), "{case}: checked");
                let replies = f.send_out().await;
                assert_eq!(replies.len(), 1, "{case}");
                let end = ended_as(&notice, "answered");
                if end_first {
                    f.feed(&end);
                } else {
                    f.settle_replies(replies);
                }
                settle(&mut f.rt);
                assert!(!f.open(), "{case}: still open");
                for wrong in [words::ALREADY_ANSWERED, words::SHARED_ENDED] {
                    assert!(!shows(&f.rt, wrong), "{case}: {wrong}");
                }
                f.feed(&end);
                settle(&mut f.rt);
                assert!(!f.open(), "{case}: open again");
                assert_eq!(f.link.answers().len(), 1, "{case}");
            }
        }
    }
}

/// A review that ended any other way says why for ten seconds, then closes.
#[tokio::test]
async fn a_review_that_ended_elsewhere_says_why_for_ten_seconds() {
    let mut f = Fixture::one((980., 640.));
    let identity = f.feed(&shared()).unwrap();
    f.show(&identity);
    f.feed(&ended(&shared()));
    // Exercise the inference from an absent row on the same watch, rather
    // than from the end notice's already remembered reason.
    f.rt.update(|s, _| {
        s.data
            .approval_keys
            .full_reviews
            .reviews
            .get_mut(&identity)
            .unwrap()
            .ended = None;
    });
    settle(&mut f.rt);
    let version = |rt: &Runtime<App>| {
        crate::shown::Shown::version(&rt.state.windows.get(rt.state.windows.first_id()).dialog)
    };
    let ended = version(&f.rt);
    assert_eq!(end_line(&f.rt), words::SHARED_ENDED);
    for _ in 0..2 {
        f.disconnect();
        settle(&mut f.rt);
        assert_eq!(end_line(&f.rt), words::SHARED_ENDED);
        f.reconnect();
        step(&mut f.rt, 4.5);
        assert_eq!(end_line(&f.rt), words::SHARED_ENDED);
        assert_eq!(version(&f.rt), ended, "the result wasn't drawn again");
    }
    step(&mut f.rt, 1.1);
    settle(&mut f.rt);
    assert!(!f.open());
}

/// The live driver's thread asks the window right before it opens the
/// system's check. A review still in sight gets one check, and its answer
/// goes to the runtime once; one that another dialog covered since the press
/// gets none.
#[test]
fn the_live_driver_opens_a_check_only_while_the_review_shows() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _entered = runtime.enter();
    for covered in [false, true] {
        let mut f = Fixture::one((980., 640.));
        let (wake, wakes) = std::sync::mpsc::channel();
        f.rt.update(|s, _| {
            s.data.approval_keys.manual_replies = true;
            *s.live = Some(crate::source::Live::for_avatar_benchmark(Arc::new(
                move || {
                    let _ = wake.send(());
                },
            )));
        });
        let identity = f.feed(&targeted()).unwrap();
        settle(&mut f.rt);
        assert!(f.open(), "live sources open a new review by themselves");
        wait_out(&mut f.rt);
        press_on(&mut f.rt, APPROVE, By3::Pointer);
        assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
        if covered {
            f.rt.update(|s, _| {
                let which = s.windows.first_id();
                s.cover_with_reader(which, Dialog::SettingsProtection("cover".into()), None);
            });
        }
        let until = std::time::Instant::now() + Duration::from_secs(30);
        let ended = |s: &App| {
            s.data
                .approval_keys
                .presence
                .review_rows(&s.data.approval_keys.registration, crate::gate::now(s))
                .find(|row| *row.facts.identity() == identity)
                .is_none_or(|row| {
                    !matches!(
                        row.answer_status,
                        Some(ReviewAnswerStatus::Checking | ReviewAnswerStatus::Sending)
                    )
                })
        };
        while !ended(&f.rt.state) {
            let left = until.saturating_duration_since(std::time::Instant::now());
            wakes
                .recv_timeout(left)
                .expect("the driver wakes the window");
            f.rt.update(|s, tx| {
                s.poll(tx);
            });
            step(&mut f.rt, 1. / 60.);
        }
        assert_eq!(f.checks(), usize::from(!covered), "covered {covered}");
        assert!(!busy(&f.rt), "the check was given back");
        if !covered {
            // The stand-in has no link to that computer, so nothing went,
            // and the dialog says so and offers Approve again.
            settle(&mut f.rt);
            assert!(shows(&f.rt, words::UNSENT));
            assert!(live(&f.rt, APPROVE));
        }
    }
}

mod proofs;
