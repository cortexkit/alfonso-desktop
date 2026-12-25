//! A refused subscription and an accepted stream ending with the same code
//! are different replies, even if neither delivered a notice.

use super::*;

const METHOD: &str = "callosum.presence_watch";
const SHARED: &[u8] = br#"{"any_device":true}"#;
const TARGETED: &[u8] = b"{}";
const OLD: &str = "fed_bad_request";

async fn presence(link: &Link, far: &mut Session, expected: &[u8]) -> (LinkWatch, u64) {
    let watch = within(link.watch("callosum", METHOD, SHARED.to_vec(), LONG))
        .await
        .unwrap();
    let id = subscribed(far, expected).await;
    (watch, id)
}

async fn subscribed(far: &mut Session, expected: &[u8]) -> u64 {
    let sent = far.subscribe().await;
    assert_eq!(sent.module, "callosum");
    assert_eq!(sent.op, METHOD);
    assert_eq!(sent.params, expected);
    sent.id
}

async fn targeted(watch: &mut LinkWatch, far: &mut Session) -> u64 {
    let mut next = pin!(watch.next());
    tokio::select! {
        value = &mut next => panic!("lost the targeted subscription: {value:?}"),
        id = subscribed(far, TARGETED) => id,
    }
}

#[tokio::test]
async fn opening_refusal_keeps_targeted_requests_only_on_that_session() {
    let mut world = World::new().await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    let (mut watch, first) = presence(&link, &mut far, SHARED).await;
    far.refuse(first, OLD).await;
    let second = within(targeted(&mut watch, &mut far)).await;
    assert_ne!(first, second);
    far.open(second).await;
    far.notice(second, b"targeted").await;
    far.end(second, "completed", b"").await;
    assert_eq!(within(watch.next()).await, Some(Ok(b"targeted".to_vec())));
    assert_eq!(within(watch.next()).await, None);

    let (mut watch, next) = presence(&link, &mut far, TARGETED).await;
    far.refuse(next, OLD).await;
    assert!(
        matches!(within(watch.next()).await, Some(Err(LinkError::Refused { code, .. })) if code == OLD)
    );
    assert_eq!(within(watch.next()).await, None);
    // The next read is a barrier: a third subscription would arrive first.
    answered(&link, &mut far, b"{}").await;
    let (failed, ()) = tokio::join!(read(&link, LONG), async {
        far.call().await;
        far.kill();
    });
    assert_eq!(failed, Err(LinkError::CannotBeReached));

    // It is the same Link, but not the session that sent the refusal.
    let mut far = world.peer.session().await;
    let (mut watch, id) = presence(&link, &mut far, SHARED).await;
    far.open(id).await;
    far.notice(id, b"shared").await;
    assert_eq!(within(watch.next()).await, Some(Ok(b"shared".to_vec())));
}

#[tokio::test]
async fn only_the_opt_in_opening_refusal_can_change_the_subscription() {
    let mut world = World::new().await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    let (mut watch, id) = presence(&link, &mut far, SHARED).await;
    far.open(id).await;
    far.end(id, "module_error", br#"{"code":"fed_bad_request"}"#)
        .await;
    assert!(
        matches!(within(watch.next()).await, Some(Err(LinkError::Refused { code, .. })) if code == OLD)
    );
    let (mut watch, id) = presence(&link, &mut far, SHARED).await;
    far.refuse(id, "fed_not_exposed").await;
    assert!(
        matches!(within(watch.next()).await, Some(Err(LinkError::Refused { code, .. })) if code == "fed_not_exposed")
    );
    let mut other = within(follow(&link, LONG)).await.unwrap();
    let sent = far.subscribe().await;
    far.refuse(sent.id, OLD).await;
    assert!(
        matches!(within(other.next()).await, Some(Err(LinkError::Refused { code, .. })) if code == OLD)
    );
    let (mut watch, id) = presence(&link, &mut far, SHARED).await;
    far.refuse(id, OLD).await;
    let id = within(targeted(&mut watch, &mut far)).await;
    far.refuse(id, OLD).await;
    assert!(
        matches!(within(watch.next()).await, Some(Err(LinkError::Refused { code, .. })) if code == OLD)
    );
    assert_eq!(within(watch.next()).await, None);
    answered(&link, &mut far, b"{}").await;
}
