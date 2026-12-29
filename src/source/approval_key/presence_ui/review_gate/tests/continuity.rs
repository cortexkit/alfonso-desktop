use super::*;
use crate::source::approval_key::operator_local::tests::{
    OPS, Play, Wire, catalog_reply, operation, push_record, recorded_call, serving, watch_record,
};
use subc_client_rs::ConnectionState;
use subc_protocol::{Frame, FrameType};

fn play() -> Play {
    let play = serving();
    // The sample's own receipt is only a second from expiry.
    play.time.lock().unwrap().0 -= 120_000;
    play
}

async fn snapshot(wire: &mut Wire, watch: &Frame, open: bool) {
    for event in ["snapshot_begin", "open", "snapshot_end"] {
        if !open && event == "open" {
            continue;
        }
        let mut body = push_record(5, event).clone();
        if !open && event == "snapshot_begin" {
            body["count"] = json!(0);
        }
        wire.send(watch, FrameType::Push, &body).await;
    }
}

async fn local(f: &mut Fixture, play: &mut Play) -> ReviewIdentity {
    take_local(&mut f.rt, play, "the open local review", |s| {
        s.data
            .approval_keys
            .local_reviews
            .as_ref()
            .is_some_and(|(_, rows)| rows.len() == 1)
    })
    .await;
    f.rt.state
        .data
        .approval_keys
        .local_reviews
        .as_ref()
        .unwrap()
        .1[0]
        .0
        .identity()
        .clone()
}

async fn notice(wire: &mut Wire, watch: &Frame, generation: u64) -> Frame {
    wire.send(
        watch,
        FrameType::StreamData,
        &json!({"op":"catalog.watch", "generation": generation}),
    )
    .await;
    let list = wire.next().await;
    assert_eq!(operation(&list), "catalog.list");
    list
}

async fn opening(wire: &mut Wire) -> (Frame, Frame) {
    let first = wire.next().await;
    let second = wire.next().await;
    let (review, catalog) = if operation(&first) == OPS[0] {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(operation(&review), OPS[0]);
    assert_eq!(operation(&catalog), "catalog.watch");
    (review, catalog)
}

async fn take_catalog(f: &mut Fixture, play: &mut Play, generation: u64) {
    let name = format!("Example {generation}");
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            while let Ok(change) = play.changes.try_recv() {
                f.rt.update(|s, _| (change.apply)(&mut s.data, WALL));
                assert!(
                    f.rt.state
                        .data
                        .approval_keys
                        .local_reviews
                        .as_ref()
                        .is_some_and(|(_, rows)| rows.len() == 1),
                    "catalog generation {generation} cleared the review"
                );
            }
            if f.rt.state.data.module_names.name("example") == name {
                return;
            }
            play.wake.notified().await;
        }
    })
    .await
    .expect("received the new catalog");
    step(&mut f.rt, 0.);
}

#[tokio::test]
async fn catalog_generations_keep_one_local_review_watch_and_pause_only_writes() {
    let mut wire = Wire::connect().await;
    let mut play = play();
    let states = play.follow_catalog(&wire);
    let (review, mut catalog) = opening(&mut wire).await;
    snapshot(&mut wire, &review, true).await;
    let mut f = Fixture::one((980., 640.));
    let identity = local(&mut f, &mut play).await;
    f.show(&identity);
    let window = f.rt.state.windows.first_id();
    let version = crate::shown::Shown::version(&f.rt.state.windows.get(window).dialog);
    for generation in 2..32 {
        let list = notice(&mut wire, &catalog, generation).await;
        wire.send(&list, FrameType::Response, &catalog_reply(generation, &OPS))
            .await;
        take_catalog(&mut f, &mut play, generation).await;
        assert_eq!(
            crate::shown::Shown::version(&f.rt.state.windows.get(window).dialog),
            version
        );
    }

    wire.send(
        &catalog,
        FrameType::Error,
        &json!({"code":"catalog_unavailable", "message":"try again"}),
    )
    .await;
    let list = wire
        .next_within(alfonso_core::wire::retry_wait(1) + Duration::from_secs(8))
        .await;
    assert_eq!(operation(&list), "catalog.list");
    wire.send(&list, FrameType::Response, &catalog_reply(31, &OPS))
        .await;
    catalog = wire.next().await;
    assert_eq!(operation(&catalog), "catalog.watch");
    take_catalog(&mut f, &mut play, 31).await;

    let list = notice(&mut wire, &catalog, 32).await;
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
    wire.quiet().await;
    settle(&mut f.rt);
    assert!(live(&f.rt, APPROVE) && !busy(&f.rt));
    wire.send(&list, FrameType::Response, &catalog_reply(32, &OPS))
        .await;
    take_catalog(&mut f, &mut play, 32).await;
    wait_out(&mut f.rt);
    press_on(&mut f.rt, APPROVE, By3::Pointer);
    assert_eq!(answers(&crate::gate::take_authorized()), ["review.approve"]);
    let answer = wire.next().await;
    assert_eq!(operation(&answer), OPS[1]);
    wire.send(
        &answer,
        FrameType::Response,
        &json!({"op": OPS[1], "outcome":"check_failed"}),
    )
    .await;

    let list = notice(&mut wire, &catalog, 33).await;
    wire.send(&list, FrameType::Response, &catalog_reply(33, &OPS[..1]))
        .await;
    let cancel = wire.next().await;
    assert_eq!(
        (cancel.header.ty, cancel.header.corr),
        (FrameType::Cancel, review.header.corr)
    );
    take_local(&mut f.rt, &mut play, "the offer was withdrawn", |s| {
        s.data.approval_keys.local_reviews.is_none()
    })
    .await;
    wire.quiet().await;
    drop(states);
}

#[tokio::test]
async fn a_disconnected_local_review_closes_silently_once_the_new_list_is_empty() {
    let mut wire = Wire::connect().await;
    let mut play = play();
    let states = play.follow_catalog(&wire);
    let (review, _) = opening(&mut wire).await;
    snapshot(&mut wire, &review, true).await;
    let mut f = Fixture::one((980., 640.));
    let identity = local(&mut f, &mut play).await;
    f.show(&identity);
    states.send(ConnectionState::Dropped).unwrap();
    take_local(
        &mut f.rt,
        &mut play,
        "the dropped connection cleared the review",
        |s| s.data.approval_keys.local_reviews.is_none(),
    )
    .await;
    settle(&mut f.rt);
    assert!(f.open() && shows(&f.rt, "CortexKit isn’t connected right now."));
    assert!(!live(&f.rt, APPROVE) && !live(&f.rt, DECLINE));
    drop(wire);

    let mut wire = Wire::connect().await;
    play.offer(&wire, &OPS);
    let review = recorded_call(&mut wire, watch_record()).await;
    snapshot(&mut wire, &review, false).await;
    take_local(&mut f.rt, &mut play, "the complete empty snapshot", |s| {
        s.data
            .approval_keys
            .local_reviews
            .as_ref()
            .is_some_and(|(_, rows)| rows.is_empty())
    })
    .await;
    step(&mut f.rt, 0.);
    assert!(
        !f.open(),
        "the system prompt already told the person it was over"
    );
    for _ in 0..30 {
        play.offer(&wire, &OPS);
        step(&mut f.rt, 0.);
        assert!(!f.open());
        assert!(!shows(&f.rt, words::LOCAL_WATCH_CLOSED));
        assert!(!shows(&f.rt, words::SHARED_ENDED));
    }
    wire.quiet().await;
    drop(states);
}

#[tokio::test]
async fn a_local_review_says_why_when_expired_or_withdrawn() {
    for (reason, expected) in [("expired", words::EXPIRED), ("withdrawn", words::WITHDRAWN)] {
        let mut wire = Wire::connect().await;
        let mut play = play();
        play.offer(&wire, &OPS);
        let review = recorded_call(&mut wire, watch_record()).await;
        snapshot(&mut wire, &review, true).await;
        let mut f = Fixture::one((980., 640.));
        let identity = local(&mut f, &mut play).await;
        f.show(&identity);
        let mut end = push_record(5, "ended").clone();
        end["reason"] = json!(reason);
        wire.send(&review, FrameType::Push, &end).await;
        take_local(&mut f.rt, &mut play, "the review ended", |s| {
            s.data
                .approval_keys
                .local_reviews
                .as_ref()
                .is_some_and(|(_, rows)| rows.is_empty())
        })
        .await;
        settle(&mut f.rt);
        assert_eq!(end_line(&f.rt), expected);
        step(&mut f.rt, 9.5);
        assert_eq!(end_line(&f.rt), expected);
        step(&mut f.rt, 0.6);
        assert!(!f.open());
    }
}

#[tokio::test]
async fn a_local_review_listed_again_waits_for_a_new_press_after_reconnect() {
    let mut wire = Wire::connect().await;
    let mut play = play();
    play.offer(&wire, &OPS);
    let review = recorded_call(&mut wire, watch_record()).await;
    snapshot(&mut wire, &review, true).await;
    let mut f = Fixture::one((980., 640.));
    let identity = local(&mut f, &mut play).await;
    let opening = f.show(&identity);
    drop(wire);
    take_local(&mut f.rt, &mut play, "the old watch is gone", |s| {
        s.data.approval_keys.local_reviews.is_none()
    })
    .await;
    step(&mut f.rt, 0.);
    assert!(!live(&f.rt, DECLINE));

    let mut wire = Wire::connect().await;
    play.offer(&wire, &OPS);
    let review = recorded_call(&mut wire, watch_record()).await;
    snapshot(&mut wire, &review, true).await;
    assert_eq!(local(&mut f, &mut play).await, identity);
    step(&mut f.rt, 0.);
    assert!(live(&f.rt, DECLINE));
    press_on(&mut f.rt, DECLINE, By3::Pointer);
    assert!(answers(&crate::gate::take_authorized()).is_empty());
    wire.quiet().await;
    wait_out(&mut f.rt);
    assert_eq!(
        presence_review::on_top(&f.rt.state, f.rt.state.windows.first_id())
            .unwrap()
            .0,
        opening
    );
    press_on(&mut f.rt, DECLINE, By3::Pointer);
    assert_eq!(answers(&crate::gate::take_authorized()), ["review.decline"]);
    assert_eq!(operation(&wire.next().await), OPS[1]);
}
