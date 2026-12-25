use std::{future::pending, time::Instant};

use super::*;
use crate::PresenceReplyRoute;

const ANSWER: &[u8] =
    br#"{"method":"callosum.presence_answer","params":{"request_id":"test","answer":"decline"}}"#;
const UNSENT: LinkError = LinkError::NotSent { timed_out: false };
const EXPIRED: LinkError = LinkError::NotSent { timed_out: true };

async fn world() -> World {
    World::with_peer(|desktop| {
        let peer = Peer::new(desktop);
        peer.announce_presence_review(true);
        peer.offer_effects();
        peer.hold_catalog();
        peer.hold_unsubscribe_ends();
        peer
    })
    .await
}

fn offer(kind: &str) -> serde_json::Value {
    json!({"name": "callosum.presence_answer", "kind": kind})
}

async fn catalog(peer: &Session, link: &Link, generation: u64, ops: &[serde_json::Value]) {
    let mut observation = link.catalog(vec![]);
    assert!(observation.next().await.is_none());
    peer.send_catalog_body(
        generation,
        &json!({"modules": [{
            "module_id": "callosum", "module_version": "1", "management": {"operations": ops},
        }]}),
    )
    .await;
    within(async {
        loop {
            if observation
                .next()
                .await
                .is_some_and(|view| view.generation() == generation)
            {
                break;
            }
        }
    })
    .await;
}

fn send<'a>(
    link: &'a Link,
    route: &'a PresenceReplyRoute,
) -> impl Future<Output = Result<Vec<u8>, LinkError>> + 'a {
    link.answer_presence(route, ANSWER.to_vec(), Instant::now() + LONG, pending())
}

async fn delivered(watch: &mut LinkWatch, peer: &Session, id: u64) -> PresenceReplyRoute {
    receive(watch, peer, id, Reviews, b"{}").await;
    watch
        .presence_reply_route()
        .expect("delivered review notice must have a route")
}

async fn review(link: &Link, peer: &mut Session) -> (LinkWatch, u64, PresenceReplyRoute) {
    let (mut watch, id) = opening(link, peer, true, REVIEWS).await;
    assert!(watch.presence_reply_route().is_none());
    peer.open(id).await;
    let route = delivered(&mut watch, peer, id).await;
    (watch, id, route)
}

async fn answered(future: impl Future<Output = Result<Vec<u8>, LinkError>>, peer: &mut Session) {
    let (answer, ()) = within(async {
        tokio::join!(future, async {
            let call = peer.call().await;
            assert!(call.management);
            assert_eq!(call.module, "callosum");
            assert_eq!(call.body, ANSWER);
            peer.respond(&call, b"{}").await;
        })
    })
    .await;
    assert_eq!(answer, Ok(b"{}".to_vec()));
}

#[tokio::test]
async fn presence_reply_transport_pins_catalog_per_event_and_uses_both_legal_kinds() {
    let mut world = world().await;
    let link = world.link().await;
    let mut peer = world.peer.session().await;
    catalog(&peer, &link, 1, &[offer("query")]).await;
    let (mut watch, id, query) = review(&link, &mut peer).await;
    answered(send(&link, &query), &mut peer).await;

    catalog(
        &peer,
        &link,
        2,
        &[
            offer("query"),
            json!({"name": "unrelated", "kind": "query"}),
        ],
    )
    .await;
    let fresh = delivered(&mut watch, &peer, id).await;
    assert_eq!(
        within(send(&link, &query)).await,
        Err(LinkError::OperationNotShared)
    );
    answered(send(&link, &fresh), &mut peer).await;

    catalog(&peer, &link, 3, &[offer("mutate")]).await;
    let mutate = delivered(&mut watch, &peer, id).await;
    assert_eq!(
        within(send(&link, &fresh)).await,
        Err(LinkError::OperationNotShared)
    );
    answered(send(&link, &mutate), &mut peer).await;
    let log = world.peer.log();
    assert_eq!(log.admitted.len(), 1);
    assert_eq!(log.calls().len(), 3);
}

#[tokio::test]
async fn presence_reply_transport_never_sends_to_replacement_while_waiting_for_catalog() {
    let mut world = world().await;
    let link = world.link().await;
    let mut peer = world.peer.session().await;
    let (_old_watch, _, route) = review(&link, &mut peer).await;
    let mut held = pin!(send(&link, &route));
    assert!(held.as_mut().now_or_never().is_none());
    peer.kill();

    // The logical link remains the same. Don't poll the old watch: the
    // consumer still holds it and hasn't seen the session end.
    let mut replacement = world.peer.session().await;
    assert!(link.same(&world.link().await));
    catalog(&replacement, &link, 1, &[offer("query")]).await;
    let result = within(async {
        tokio::select! {
            result = &mut held => result,
            call = replacement.call() => {
                replacement.respond(&call, b"{}").await;
                held.await
            }
        }
    })
    .await;
    assert_eq!(
        result,
        Err(UNSENT),
        "a held answer must not follow the link to a replacement session"
    );
    assert_eq!(within(send(&link, &route)).await, Err(UNSENT));
    assert!(world.peer.log().calls().is_empty());
}

#[tokio::test]
async fn presence_reply_transport_drop_revokes_a_lease_while_its_session_drains() {
    let mut world = world().await;
    let link = world.link().await;
    let mut peer = world.peer.session().await;
    let (watch, id, route) = review(&link, &mut peer).await;
    let mut held = pin!(send(&link, &route));
    assert!(held.as_mut().now_or_never().is_none());
    drop(watch);
    assert_eq!(within(peer.next()).await, Inbound::Unsubscribe(id));
    assert_eq!(within(held).await, Err(UNSENT));

    // The peer has not finished unsubscribing, so the drain still has the
    // original session. Even with the offer now available, the dropped
    // watch's route cannot answer.
    catalog(&peer, &link, 1, &[offer("query")]).await;
    assert_eq!(within(send(&link, &route)).await, Err(UNSENT));
    peer.kill();
    let mut replacement = world.peer.session().await;
    catalog(&replacement, &link, 2, &[offer("query")]).await;
    assert!(link.same(&world.link().await));
    assert_eq!(within(send(&link, &route)).await, Err(UNSENT));
    let (_watch, _, fresh) = review(&link, &mut replacement).await;
    answered(send(&link, &fresh), &mut replacement).await;
    assert_eq!(world.peer.log().calls().len(), 1);
}

#[tokio::test]
async fn presence_reply_transport_observed_end_revokes_before_the_consumer_releases_the_watch() {
    let mut world = world().await;
    let link = world.link().await;
    let mut peer = world.peer.session().await;
    catalog(&peer, &link, 1, &[offer("query")]).await;
    let (mut watch, id, route) = review(&link, &mut peer).await;
    peer.end(id, "completed", b"").await;
    assert_eq!(within(watch.next()).await, None);
    assert!(watch.presence_reply_route().is_none());
    assert_eq!(within(send(&link, &route)).await, Err(UNSENT));
    let (_watch, _, fresh) = review(&link, &mut peer).await;
    answered(send(&link, &fresh), &mut peer).await;
    assert_eq!(world.peer.log().calls().len(), 1);
}

#[tokio::test]
async fn presence_reply_transport_route_withdrawal_revokes_without_polling_the_watch() {
    let mut world = world().await;
    let link = world.link().await;
    let mut peer = world.peer.session().await;
    let (_watch, _, route) = review(&link, &mut peer).await;
    let mut held = pin!(send(&link, &route));
    assert!(held.as_mut().now_or_never().is_none());
    world.update(world.row(&[])).await;
    assert!(!link.routed());
    assert_eq!(within(held).await, Err(UNSENT));
    assert_eq!(within(send(&link, &route)).await, Err(UNSENT));
    assert!(world.peer.log().calls().is_empty());
}

#[tokio::test]
async fn presence_reply_transport_catalog_wait_honors_cancel_and_the_absolute_deadline() {
    let mut world = world().await;
    let link = world.link().await;
    let mut peer = world.peer.session().await;
    let (_watch, _, route) = review(&link, &mut peer).await;
    let (cancel, cancelled) = tokio::sync::oneshot::channel();
    let mut held =
        pin!(
            link.answer_presence(&route, ANSWER.to_vec(), Instant::now() + LONG, async {
                let _ = cancelled.await;
            })
        );
    assert!(held.as_mut().now_or_never().is_none());
    cancel.send(()).unwrap();
    assert_eq!(within(held).await, Err(UNSENT));

    let cutoff = Instant::now() + BRIEF;
    let held = link.answer_presence(&route, ANSWER.to_vec(), cutoff, pending());
    assert_eq!(within(held).await, Err(EXPIRED));

    let cutoff = Instant::now() + BRIEF;
    let mut overdue = pin!(link.answer_presence(&route, ANSWER.to_vec(), cutoff, pending()));
    assert!(overdue.as_mut().now_or_never().is_none());
    tokio::time::sleep_until(cutoff.into()).await;
    let mut live = pin!(send(&link, &route));
    assert!(live.as_mut().now_or_never().is_none());
    catalog(&peer, &link, 1, &[offer("query")]).await;
    assert_eq!(within(overdue).await, Err(EXPIRED));
    assert_eq!(
        within(link.answer_presence(&route, ANSWER.to_vec(), cutoff, pending())).await,
        Err(EXPIRED)
    );
    assert!(world.peer.log().calls().is_empty());
    answered(live, &mut peer).await;
}

#[tokio::test]
async fn presence_reply_transport_only_accepts_a_unary_answer_for_the_original_link() {
    let mut world = world().await;
    let link = world.link().await;
    let mut peer = world.peer.session().await;
    let (mut watch, id, no_offer) = review(&link, &mut peer).await;
    catalog(&peer, &link, 1, &[]).await;
    assert_eq!(
        within(send(&link, &no_offer)).await,
        Err(LinkError::OperationNotShared)
    );

    catalog(
        &peer,
        &link,
        2,
        &[json!({"name": "callosum.presence_answer", "kind": "query", "delivery": "watch"})],
    )
    .await;
    let wrong_delivery = delivered(&mut watch, &peer, id).await;
    assert_eq!(
        within(send(&link, &wrong_delivery)).await,
        Err(LinkError::OperationNotShared)
    );

    catalog(&peer, &link, 3, &[offer("query")]).await;
    assert_eq!(
        within(send(&link, &no_offer)).await,
        Err(LinkError::OperationNotShared)
    );
    let route = delivered(&mut watch, &peer, id).await;
    let other = key(12);
    pin(&world.fixture, other);
    let other = within(world.runtime.link(&other.fingerprint()))
        .await
        .unwrap();
    assert_eq!(within(send(&other, &route)).await, Err(UNSENT));
    for bad in [
        br#"{"method":"other","params":{}}"#.as_slice(),
        br#"{"method":"other","method":"callosum.presence_answer","params":{}}"#,
        br#"{"method":"callosum.presence_answer","params":{},"payload":"x"}"#,
    ] {
        assert_eq!(
            within(link.answer_presence(&route, bad.to_vec(), Instant::now() + LONG, pending()))
                .await,
            Err(LinkError::OperationNotShared)
        );
    }
    assert!(world.peer.log().calls().is_empty());
}

#[tokio::test]
async fn presence_reply_transport_plain_and_fallback_notices_have_no_capability() {
    let mut world = world().await;
    let link = world.link().await;
    let mut peer = world.peer.session().await;
    let mut plain = within(link.watch("callosum", METHOD, REVIEWS.to_vec(), LONG))
        .await
        .unwrap();
    let id = subscribed(&mut peer, REVIEWS).await;
    peer.open(id).await;
    peer.notice(id, b"plain").await;
    assert_eq!(within(plain.next()).await, Some(Ok(b"plain".to_vec())));
    assert!(plain.presence_reply_route().is_none());
    peer.end(id, "completed", b"").await;
    assert_eq!(within(plain.next()).await, None);

    for (open_params, params, mode) in [(REVIEWS, SHARED, Shared), (SHARED, TARGETED, Targeted)] {
        let (mut watch, id) = opening(&link, &mut peer, true, open_params).await;
        let id = refused(&mut watch, &mut peer, id, params).await;
        peer.open(id).await;
        receive(&mut watch, &peer, id, mode, b"{}").await;
        assert!(watch.presence_reply_route().is_none());
        peer.end(id, "completed", b"").await;
        assert_eq!(within(watch.next()).await, None);
    }
}

#[tokio::test]
async fn presence_reply_transport_does_not_turn_a_lost_mutation_reply_into_not_sent() {
    let mut world = world().await;
    let link = world.link().await;
    let mut peer = world.peer.session().await;
    catalog(&peer, &link, 1, &[offer("mutate")]).await;
    let (watch, _, route) = review(&link, &mut peer).await;
    let (cancel, cancelled) = tokio::sync::oneshot::channel();
    let (result, ()) = within(async {
        tokio::join!(
            link.answer_presence(
                &route,
                ANSWER.to_vec(),
                Instant::now() + Duration::from_secs(1),
                async {
                    let _ = cancelled.await;
                }
            ),
            async {
                assert_eq!(peer.call().await.body, ANSWER);
                cancel.send(()).unwrap();
                drop(watch);
                peer.kill();
            }
        )
    })
    .await;
    assert!(matches!(
        result,
        Err(LinkError::TimedOut | LinkError::CannotBeReached)
    ));
    assert_eq!(world.peer.log().calls().len(), 1);
}
