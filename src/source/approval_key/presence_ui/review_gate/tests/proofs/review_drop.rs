//! A full review's Approve whose work is abandoned before it finishes: the
//! pressed paired check before it opens, its result before the window takes
//! it, or the window's record of a local answer while this computer's
//! daemon is still checking the person. Each is followed by the review's
//! time running out, its dialog's Close or its window's close. The app's
//! one check must stay taken exactly while the abandoned work can still run
//! and come free once it can't, so that a fresh, unrelated review's Approve
//! opens one check and sends one answer, while the abandoned review sends
//! nothing and nothing is asked of the daemon twice.

use super::*;

const LEFT: Duration = Duration::from_secs(8);

#[derive(Clone, Copy)]
enum End {
    Expire,
    CloseDialog,
    CloseWindow,
}

/// A real Approve press in the other window, with the short review read
/// to the end and the input gate's wait elapsed.
fn press_first(f: &mut Fixture, other: &str, identity: &ReviewIdentity) {
    assert!(show_in(&mut f.rt, Some(other), identity, true).is_some());
    f.rt.with_window(other, |w| {
        settle(w);
        wait_out(w);
        assert!(live(w, APPROVE));
        press_on(w, APPROVE, By3::Pointer);
    })
    .expect("the first window still exists");
    assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
    assert!(busy(&f.rt));
}

fn end_first(f: &mut Fixture, other: &str, first: &ReviewIdentity, end: End) {
    match end {
        End::Expire => {
            f.rt.with_window(other, |w| {
                let now = crate::gate::now(&w.state);
                let first = listed(&w.state.data.approval_keys, first, now).unwrap();
                step(w, first.deadline.remaining(now).as_secs_f64() + 0.1);
                assert!(shows(w, words::EXPIRED));
                assert!(!live(w, APPROVE) && !live(w, DECLINE));
            })
            .expect("the first window still exists");
        }
        End::CloseDialog => {
            f.rt.with_window(other, |w| {
                press_on(w, CLOSE_BUTTON, By3::Pointer);
                settle(w);
                let which = w.state.windows.id_of(w.window_key());
                assert!(presence_review::on_top(&w.state, which).is_none());
            })
            .expect("the first window remains open after dialog Close");
        }
        End::CloseWindow => {
            assert!(f.rt.request_close_window(other));
            settle(&mut f.rt);
            assert!(!f.rt.shared_window_keys().contains(&other));
            assert!(!f.rt.state.windows.has(Some(other)));
        }
    }
    assert!(crate::gate::take_authorized().is_empty());
}

/// Moves the first window's clock up to the real one. A window's clock
/// moves only with the frames a test draws, while the time spent waiting on
/// the stand-in daemon is real; the paired send then refuses a cutoff that
/// is already past on the real clock, which would read as the answer never
/// going out for a reason this test isn't about.
fn catch_up(f: &mut Fixture) {
    // The input gate's clock follows the window last drawn, which may be
    // the other one; read the first window's own.
    f.rt.update(|s, tx| s.gate_clock = tx.clock());
    let behind = Instant::now().saturating_duration_since(crate::gate::now(&f.rt.state));
    step(&mut f.rt, behind.as_secs_f64());
}

#[derive(Debug, PartialEq, Eq)]
struct Fresh {
    held: bool,
    approve_live: bool,
    authorized: Vec<&'static str>,
    queued: usize,
    checks: usize,
    replies: Vec<Option<ReviewAnswerStatus>>,
    sent: Vec<(String, String)>,
}

async fn fresh(f: &mut Fixture, first: &ReviewIdentity, before: usize) {
    catch_up(f);
    let identity = f
        .feed(&shared())
        .expect("a fresh unrelated review is listed");
    assert_ne!(&identity, first);
    let opening = f.show(&identity);
    let now = crate::gate::now(&f.rt.state);
    let row = listed(&f.rt.state.data.approval_keys, &identity, now).unwrap();
    assert!(row.held.is_some() && !row.deadline.is_expired(now));
    assert!(
        presence_review::revealed(&f.rt.state, f.rt.state.windows.first_id(), opening).is_some()
    );
    assert!(whole_in_sight(&f.rt), "the list's last item is in sight");
    assert!(live(&f.rt, DECLINE), "the fresh review is actionable");
    let held = busy(&f.rt);
    let approve_live = live(&f.rt, APPROVE);
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    let authorized = answers(&crate::gate::take_authorized());
    let queued = f.run_checks();
    let replies = f.send().await;
    assert_eq!(
        Fresh {
            held,
            approve_live,
            authorized,
            queued,
            checks: f.checks(),
            replies,
            sent: f.link.answers(),
        },
        Fresh {
            held: false,
            approve_live: true,
            authorized: vec!["review.approve"],
            queued: 1,
            checks: before + 1,
            replies: vec![Some(ReviewAnswerStatus::Acknowledged)],
            sent: vec![("approve".into(), identity.request_id().into())],
        },
        "an unrelated eligible Approve must take the check once the discarded handoff's review is gone"
    );
}

async fn paired_drop(end: End, checked_before_drop: bool) {
    let (rt, other) = two_windows();
    let mut f = Fixture::new(rt, &[PEER]);
    let notice = targeted();
    let wall = notice["expires_at_ms"].as_i64().unwrap() - LEFT.as_millis() as i64;
    let first = feed_at(&mut f, &notice, wall).unwrap();
    press_first(&mut f, &other, &first);
    let mut pending = take(&mut f.rt);
    assert_eq!(pending.len(), 1);
    let check = pending.pop().unwrap();
    if checked_before_drop {
        let result = check.verify(|h, v| may_verify(&f.rt.state, h, &v));
        assert_eq!(f.checks(), 1);
        drop(result);
    } else {
        drop(check);
    }
    end_first(&mut f, &other, &first, end);
    let before = usize::from(checked_before_drop);
    assert_eq!(f.checks(), before);
    assert!(f.send().await.is_empty());
    assert!(f.link.answers().is_empty());
    fresh(&mut f, &first, before).await;
}

#[tokio::test]
async fn pending_paired_check_dropped_then_expired() {
    paired_drop(End::Expire, false).await;
}

#[tokio::test]
async fn pending_paired_check_dropped_then_dialog_closed() {
    paired_drop(End::CloseDialog, false).await;
}

#[tokio::test]
async fn pending_paired_check_dropped_then_window_closed() {
    paired_drop(End::CloseWindow, false).await;
}

#[tokio::test]
async fn checked_dropped_undelivered_then_expired() {
    paired_drop(End::Expire, true).await;
}

#[tokio::test]
async fn checked_dropped_undelivered_then_dialog_closed() {
    paired_drop(End::CloseDialog, true).await;
}

#[tokio::test]
async fn checked_dropped_undelivered_then_window_closed() {
    paired_drop(End::CloseWindow, true).await;
}

async fn local_drop(end: End) {
    let (rt, other) = two_windows();
    let mut f = Fixture::new(rt, &[PEER]);
    let pushed = Pushed::cedar(false);
    let (mut wire, mut play, first) = local(&mut f, &pushed, Duration::ZERO).await;
    press_first(&mut f, &other, &first);
    let request = answered(&mut wire, first.request_id(), "approve").await;
    let mut handoffs = Vec::new();
    f.rt.update(|s, _| {
        handoffs = std::mem::take(&mut s.data.approval_keys.full_reviews.local);
    });
    assert_eq!(handoffs.len(), 1);
    let handoff = &handoffs[0];
    assert!(handoff.approve);
    let count = handoff.count.clone();
    let at = handoff.at;
    assert_eq!(
        count.load(Ordering::Acquire),
        at + 1,
        "one local check in flight"
    );
    drop(handoffs);

    end_first(&mut f, &other, &first, end);
    assert!(
        busy(&f.rt),
        "the daemon's check still holds the app's check"
    );
    let want = if matches!(end, End::Expire) {
        play.time.lock().unwrap().1 = crate::gate::now(&f.rt.state);
        LocalStatus::Expired
    } else {
        LocalStatus::Confirmed
    };
    assert_eq!(count.load(Ordering::Acquire), at + 1, "no reply yet");
    wire.send(
        &request,
        FrameType::Response,
        &json!({"op": OPS[1], "outcome": "confirmed"}),
    )
    .await;
    take_local(
        &mut f.rt,
        &mut play,
        "the service completing its one check",
        |s| local_row(s, first.request_id()).is_some_and(|(_, status, _, _)| status == want),
    )
    .await;
    assert_eq!(
        count.load(Ordering::Acquire),
        at + 2,
        "one local completion"
    );
    assert_eq!(f.run_checks(), 0);
    assert_eq!(
        f.checks(),
        0,
        "the local service does not use the paired store"
    );
    assert!(f.send().await.is_empty());
    assert!(f.link.answers().is_empty());
    wire.quiet().await;
    fresh(&mut f, &first, 0).await;
}

#[tokio::test]
async fn local_handoff_dropped_then_expired() {
    local_drop(End::Expire).await;
}

#[tokio::test]
async fn local_handoff_dropped_then_dialog_closed() {
    local_drop(End::CloseDialog).await;
}

#[tokio::test]
async fn local_handoff_dropped_then_window_closed() {
    local_drop(End::CloseWindow).await;
}

/// Positive control for the local cases: with the window's handoff, and so
/// its receiver, dropped and the first window closed, the daemon is still
/// checking the person. Until it replies, a fresh paired review's Approve
/// stays off and a press on it does nothing; once it replies, the next
/// ordinary poll turns Approve on, and one press opens one check.
#[tokio::test]
async fn an_abandoned_local_check_holds_until_the_daemon_replies() {
    let (rt, other) = two_windows();
    let mut f = Fixture::new(rt, &[PEER]);
    let pushed = Pushed::cedar(false);
    let (mut wire, mut play, first) = local(&mut f, &pushed, Duration::ZERO).await;
    press_first(&mut f, &other, &first);
    let request = answered(&mut wire, first.request_id(), "approve").await;
    f.rt.update(|s, _| s.data.approval_keys.full_reviews.local.clear());
    end_first(&mut f, &other, &first, End::CloseWindow);

    catch_up(&mut f);
    let identity = f
        .feed(&shared())
        .expect("a fresh unrelated review is listed");
    f.show(&identity);
    assert!(live(&f.rt, DECLINE), "the fresh review is actionable");
    assert!(
        busy(&f.rt),
        "the daemon's check still holds the app's check"
    );
    assert!(!live(&f.rt, APPROVE));
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(f.run_checks(), 0);
    settle(&mut f.rt);
    assert!(
        busy(&f.rt) && !live(&f.rt, APPROVE),
        "a poll freed it early"
    );

    wire.send(
        &request,
        FrameType::Response,
        &json!({"op": OPS[1], "outcome": "confirmed"}),
    )
    .await;
    take_local(&mut f.rt, &mut play, "the daemon's reply", |s| {
        local_row(s, first.request_id())
            .is_some_and(|(_, status, _, _)| status == LocalStatus::Confirmed)
    })
    .await;
    assert!(!busy(&f.rt), "the reply gave the check back");
    catch_up(&mut f);
    settle(&mut f.rt);
    assert!(live(&f.rt, APPROVE), "the poll turned Approve back on");
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
    assert_eq!(f.run_checks(), 1);
    assert_eq!(f.checks(), 1);
    assert_eq!(f.send().await, [Some(ReviewAnswerStatus::Acknowledged)]);
    assert_eq!(
        f.link.answers(),
        [("approve".to_owned(), identity.request_id().to_owned())]
    );
    wire.quiet().await;
}

/// Positive control for the paired cases: while the pressed check waits to
/// open, or its result waits to be handed back, the first window's close
/// frees nothing and a fresh review's Approve stays off. Dropping that work
/// gives the check back without sending, and the next ordinary poll turns
/// Approve on.
async fn paired_held_until_dropped(checked_before_drop: bool) {
    let (rt, other) = two_windows();
    let mut f = Fixture::new(rt, &[PEER]);
    let notice = targeted();
    let wall = notice["expires_at_ms"].as_i64().unwrap() - LEFT.as_millis() as i64;
    let first = feed_at(&mut f, &notice, wall).unwrap();
    press_first(&mut f, &other, &first);
    let check = take(&mut f.rt).pop().expect("one pressed check");
    let work = if checked_before_drop {
        (
            None,
            Some(check.verify(|h, v| may_verify(&f.rt.state, h, &v))),
        )
    } else {
        (Some(check), None)
    };
    let before = usize::from(checked_before_drop);
    end_first(&mut f, &other, &first, End::CloseWindow);

    catch_up(&mut f);
    let identity = f
        .feed(&shared())
        .expect("a fresh unrelated review is listed");
    f.show(&identity);
    assert!(live(&f.rt, DECLINE), "the fresh review is actionable");
    assert!(busy(&f.rt), "the work still holds the app's check");
    assert!(!live(&f.rt, APPROVE));
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(f.run_checks(), 0);

    drop(work);
    assert!(!busy(&f.rt), "dropping the work gave the check back");
    settle(&mut f.rt);
    assert!(live(&f.rt, APPROVE), "the poll turned Approve back on");
    assert_eq!(f.checks(), before);
    assert!(f.link.answers().is_empty(), "the dropped work sent nothing");
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
    assert_eq!(f.run_checks(), 1);
    assert_eq!(f.checks(), before + 1);
    assert_eq!(f.send().await, [Some(ReviewAnswerStatus::Acknowledged)]);
    assert_eq!(
        f.link.answers(),
        [("approve".to_owned(), identity.request_id().to_owned())]
    );
}

#[tokio::test]
async fn a_pending_paired_check_holds_until_dropped() {
    paired_held_until_dropped(false).await;
}

#[tokio::test]
async fn an_undelivered_paired_result_holds_until_dropped() {
    paired_held_until_dropped(true).await;
}
