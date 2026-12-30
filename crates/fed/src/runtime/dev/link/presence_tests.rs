use super::*;
use crate::PresenceWatchMode::{self, Reviews, Shared, Targeted};

const METHOD: &str = "callosum.presence_watch";
const REVIEWS: &[u8] = br#"{"any_device":true,"reviews":true}"#;
const SHARED: &[u8] = br#"{"any_device":true}"#;
const TARGETED: &[u8] = b"{}";
const REVIEW_RESULTS: &[u8] = br#"{"any_device":true,"marks":true,"results":true,"reviews":true}"#;

#[path = "presence_reply_tests.rs"]
mod presence_reply_transport;

fn daemon_vectors() -> serde_json::Value {
    serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/operator-review-v1/samples.json"
    )))
    .unwrap()
}

#[test]
fn paired_presence_transport_external_daemon_legs_are_not_desktop_watch_frames() {
    let vectors = daemon_vectors();
    for (number, case, expected_route, expected_outcome) in [
        (13, 0, "paired_device", "verified"),
        (14, 0, "this_device", "verified"),
        (14, 1, "this_device", "unavailable"),
        (15, 0, "legacy", "unavailable"),
    ] {
        let scenario = vectors["samples"]
            .as_array()
            .unwrap()
            .iter()
            .find(|sample| sample["number"] == number)
            .unwrap();
        let frames: Vec<_> = scenario["cases"][case]["steps"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|step| step["kind"] == "frame" && step["peer"] != "desktop")
            .collect();
        assert_eq!(frames[0]["body"]["op"], "operator.confirm");
        let result = &frames.last().unwrap()["body"];
        if expected_route == "legacy" {
            assert_eq!(frames.len(), 2);
        } else {
            assert_eq!(frames.len(), 4);
            let (request, answer) = (frames[1], frames[2]);
            assert_eq!(request["peer"], "connected_devices");
            assert_eq!(answer["peer"], "connected_devices");
            assert_eq!(request["direction"], "from_daemon");
            assert_eq!(answer["direction"], "to_daemon");
            assert_eq!(request["correlation"], answer["correlation"]);
            let (request, answer) = (&request["body"], &answer["body"]);
            assert_eq!(request["op"], "presence.request");
            assert_eq!(answer["op"], "presence.review_answer");
            assert_eq!(answer["outcome"], expected_outcome);
            for key in ["request_id", "review_digest"] {
                assert!(request[key].is_string() && request[key] == answer[key]);
            }
            if expected_route == "paired_device" {
                assert_eq!(request["any_device"], true);
            } else {
                assert!(request.get("any_device").is_none());
                assert!(request["device"].is_string());
                if expected_outcome == "verified" {
                    assert!(request["device"] == answer["device"]);
                } else {
                    assert_eq!(answer["reason"], "review_unsupported");
                }
            }
        }
        if expected_outcome == "verified" {
            assert_eq!(result["outcome"], "confirmed");
            assert_eq!(result["answered_on"], expected_route);
        } else {
            assert_eq!(result["code"], "operator_presence_unavailable");
            assert_eq!(result["detail"]["reason"], "review_unsupported");
        }
    }
}

async fn subscribed(peer: &mut Session, params: &[u8]) -> u64 {
    let sent = peer.subscribe().await;
    assert_eq!(
        (sent.module.as_str(), sent.op.as_str()),
        ("callosum", METHOD)
    );
    assert_eq!(sent.params, params);
    sent.id
}

async fn opening(link: &Link, peer: &mut Session, ready: bool, params: &[u8]) -> (LinkWatch, u64) {
    let watch = within(link.watch_presence(ready, LONG)).await.unwrap();
    assert_eq!(watch.delivered_presence_mode(), None);
    (watch, subscribed(peer, params).await)
}

async fn refused(watch: &mut LinkWatch, peer: &mut Session, id: u64, params: &[u8]) -> u64 {
    peer.refuse(id, "fed_bad_request").await;
    let mut next = pin!(watch.next());
    within(async {
        tokio::select! {
            _ = &mut next => panic!("the refused opening did not fall back"),
            id = subscribed(peer, params) => id,
        }
    })
    .await
}

async fn receive(
    watch: &mut LinkWatch,
    peer: &Session,
    id: u64,
    mode: PresenceWatchMode,
    bytes: &[u8],
) {
    peer.notice(id, bytes).await;
    assert!(matches!(within(watch.next()).await, Some(Ok(original)) if original == bytes));
    assert_eq!(watch.delivered_presence_mode(), Some(mode));
}

#[tokio::test]
async fn paired_presence_transport_rechecks_each_hello_without_replacing_the_link() {
    let mut world = World::new().await;
    let link = world.link().await;
    let mut peer = world.peer.session().await;
    for (announces, params, mode) in [
        (false, SHARED, Shared),
        (true, REVIEWS, Reviews),
        (false, SHARED, Shared),
        (true, REVIEWS, Reviews),
    ] {
        assert!(link.same(&world.link().await));
        let (mut watch, id) = opening(&link, &mut peer, true, params).await;
        peer.open(id).await;
        receive(&mut watch, &peer, id, mode, b"{}").await;
        world.peer.announce_presence_review(!announces);
        peer.kill();
        assert_eq!(
            within(watch.next()).await,
            Some(Err(LinkError::CannotBeReached))
        );
        assert_eq!(within(watch.next()).await, None);
        peer = world.peer.session().await;
    }
    let log = world.peer.log();
    let requests: Vec<_> = log
        .frames
        .iter()
        .filter_map(|row| match &row.frame {
            Inbound::Subscribe(open) => Some((row.session, open.params.as_slice())),
            _ => None,
        })
        .collect();
    assert_eq!(
        requests,
        [(0, SHARED), (1, REVIEWS), (2, SHARED), (3, REVIEWS)]
    );
}

#[tokio::test]
async fn paired_presence_transport_results_follow_the_authenticated_hello() {
    let mut world = World::with_peer(|desktop| {
        let peer = Peer::new(desktop);
        peer.announce_presence_review(true);
        peer.announce_presence_result(true);
        peer
    })
    .await;
    let link = world.link().await;
    let mut peer = world.peer.session().await;
    let (mut watch, id) = opening(&link, &mut peer, true, REVIEW_RESULTS).await;
    peer.open(id).await;
    receive(
        &mut watch,
        &peer,
        id,
        PresenceWatchMode::ReviewResults,
        br#"{"replayed":true}"#,
    )
    .await;
    assert!(watch.presence_reply_route().is_some());

    world.peer.announce_presence_result(false);
    peer.kill();
    assert_eq!(
        within(watch.next()).await,
        Some(Err(LinkError::CannotBeReached))
    );
    let mut peer = world.peer.session().await;
    let (mut watch, id) = opening(&link, &mut peer, true, REVIEWS).await;
    peer.open(id).await;
    receive(&mut watch, &peer, id, Reviews, b"{}").await;

    world.peer.announce_presence_result(true);
    peer.kill();
    assert_eq!(
        within(watch.next()).await,
        Some(Err(LinkError::CannotBeReached))
    );
    let mut peer = world.peer.session().await;
    let (mut watch, id) = opening(&link, &mut peer, true, REVIEW_RESULTS).await;
    let id = refused(&mut watch, &mut peer, id, REVIEWS).await;
    peer.open(id).await;
    receive(&mut watch, &peer, id, Reviews, b"{}").await;
    assert!(
        watch.presence_reply_route().is_some(),
        "falling back from results kept full reviews"
    );
}

#[tokio::test]
async fn paired_presence_transport_refusal_is_bounded_and_stays_on_the_refusing_session() {
    let mut world = World::with_peer(|desktop| {
        let peer = Peer::new(desktop);
        peer.announce_presence_review(true);
        peer
    })
    .await;
    let link = world.link().await;
    let mut peer = world.peer.session().await;

    let (mut watch, id) = opening(&link, &mut peer, false, SHARED).await;
    peer.open(id).await;
    receive(&mut watch, &peer, id, Shared, b"{}").await;
    peer.end(id, "completed", b"").await;
    assert_eq!(within(watch.next()).await, None);

    let (mut watch, id) = opening(&link, &mut peer, true, REVIEWS).await;
    let id = refused(&mut watch, &mut peer, id, SHARED).await;
    peer.open(id).await;
    receive(&mut watch, &peer, id, Shared, b"{}").await;
    peer.end(id, "completed", b"").await;
    assert_eq!(within(watch.next()).await, None);

    let (mut watch, id) = opening(&link, &mut peer, true, SHARED).await;
    let id = refused(&mut watch, &mut peer, id, TARGETED).await;
    peer.open(id).await;
    receive(&mut watch, &peer, id, Targeted, b"{}").await;
    peer.end(id, "completed", b"").await;
    assert_eq!(within(watch.next()).await, None);

    let (mut watch, id) = opening(&link, &mut peer, true, TARGETED).await;
    peer.refuse(id, "fed_bad_request").await;
    assert_eq!(
        within(watch.next()).await,
        Some(Err(LinkError::CannotBeReached))
    );
    assert_eq!(within(watch.next()).await, None);
    answered(&link, &mut peer, b"{}").await;

    peer.kill();
    let mut peer = world.peer.session().await;
    let (mut watch, id) = opening(&link, &mut peer, true, REVIEWS).await;
    peer.open(id).await;
    let terminal = br#"{"code":"fed_bad_request","message":"untrusted review sentinel"}"#;
    peer.end(id, "module_error", terminal).await;
    assert_eq!(
        within(watch.next()).await,
        Some(Err(LinkError::CannotBeReached))
    );
    assert_eq!(within(watch.next()).await, None);
    answered(&link, &mut peer, b"{}").await;
}

#[tokio::test]
async fn paired_presence_transport_original_bytes_survive_the_session_and_replacement() {
    let vectors: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/presence-review-vectors-v1.0/cases.json"
    )))
    .unwrap();
    let sample = &vectors["any_approve"]["notice"];
    let bare = serde_json::to_string(sample).unwrap();
    let wrapped = format!("{{\n  \"result\":{bare}\n}}");
    let duplicate = format!("{{\"request_id\":\"duplicate\",{}", &bare[1..]);
    let duplicate_wrapper = format!("{{\"result\":{{}},\"result\":{bare}}}");

    let cases = daemon_vectors();
    let steps = cases["samples"][1]["cases"][0]["steps"].as_array().unwrap();
    let canonical = steps
        .iter()
        .find(|step| step["kind"] == "canonicalize")
        .unwrap();
    let call = steps
        .iter()
        .find(|step| step["direction"] == "to_daemon")
        .unwrap();
    let mut large = sample.clone();
    for key in [
        "asked_by",
        "opened_by",
        "computer_name",
        "request_id",
        "expires_at_ms",
    ] {
        large[key] = canonical["fields"][key].clone();
    }
    large["summary"] = call["body"]["summary"].clone();
    large["review"] = canonical["canonical"].clone();
    large["review_digest"] = canonical["review_digest"].clone();
    let large = serde_json::to_string(&large).unwrap();
    assert!((65_537..131_072).contains(&large.len()));

    let mut world = World::with_peer(|desktop| {
        let peer = Peer::new(desktop);
        peer.announce_presence_review(true);
        peer.hold_unsubscribe_ends();
        peer
    })
    .await;
    let link = world.link().await;
    let mut peer = world.peer.session().await;
    let (mut watch, id) = opening(&link, &mut peer, true, REVIEWS).await;
    peer.open(id).await;
    for text in [bare, wrapped, duplicate, duplicate_wrapper, large] {
        receive(&mut watch, &peer, id, Reviews, text.as_bytes()).await;
    }
    let replacement = link.watch_presence(true, LONG);
    let mut replacement = pin!(replacement);
    assert!((&mut replacement).now_or_never().is_none());
    drop(watch);
    tokio::select! {
        result = &mut replacement => {
            assert!(result.is_err(), "replacement subscribed before the old watch ended");
            panic!("replacement failed before the peer even received unsubscribe");
        }
        frame = peer.next() => assert_eq!(frame, Inbound::Unsubscribe(id)),
    }
    assert!((&mut replacement).now_or_never().is_none());
    // In-flight notices can still arrive after unsubscribe, but must not
    // release the claim or be delivered to the replacement consumer.
    peer.notice(id, br#"{"request_id":"late"}"#).await;
    peer.end_unsubscribed(id).await;
    let mut replacement = within(replacement).await.unwrap();
    let next = subscribed(&mut peer, REVIEWS).await;
    assert_ne!(id, next);
    peer.open(next).await;
    receive(&mut replacement, &peer, next, Reviews, b"{}").await;
}

#[tokio::test]
async fn paired_presence_transport_cancelled_open_with_no_terminal_waits_for_session_loss() {
    let mut world = World::with_peer(|desktop| {
        let peer = Peer::new(desktop);
        peer.announce_presence_review(true);
        peer.hold_unsubscribe_ends();
        peer
    })
    .await;
    let link = world.link().await;
    let mut peer = world.peer.session().await;

    // The local watch exists but the peer has not accepted its opening yet.
    let (watch, id) = opening(&link, &mut peer, true, REVIEWS).await;
    drop(watch);
    assert_eq!(peer.next().await, Inbound::Unsubscribe(id));
    assert_eq!(
        within(link.watch_presence(true, BRIEF)).await.err(),
        Some(LinkError::TimedOut)
    );
    // A read is a barrier: the timed-out replacement did not send a Subscribe.
    answered(&link, &mut peer, b"{}").await;

    world.peer.announce_presence_review(false);
    peer.kill();
    let mut peer = world.peer.session().await;
    let (mut watch, id) = opening(&link, &mut peer, true, SHARED).await;
    peer.open(id).await;
    receive(&mut watch, &peer, id, Shared, b"{}").await;
}
