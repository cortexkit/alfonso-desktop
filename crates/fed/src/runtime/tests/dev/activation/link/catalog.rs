use super::*;
use crate::{CatalogKind, CatalogOp, CatalogView, CatalogWatch, ChangeOrder};

fn op(module: &'static str, method: &'static str, kind: CatalogKind) -> CatalogOp {
    CatalogOp {
        module,
        method,
        kind,
    }
}

fn body(method: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"method": method, "params": {}})).unwrap()
}

async fn known(watch: &mut CatalogWatch, generation: u64) -> CatalogView {
    let view = within(watch.next())
        .await
        .expect("expected an applied catalog");
    assert_eq!(view.generation(), generation);
    view
}

async fn world() -> World {
    World::with_peer(|own| {
        let peer = Peer::new(own);
        peer.hold_catalog();
        peer.offer_effects();
        peer
    })
    .await
}

#[tokio::test]
async fn catalog_bridge_replays_device_access_on_off_and_stale_refusal() {
    let fixture: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/device-access-v1.2/session.json"
    )))
    .unwrap();
    let case = |name| {
        fixture["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["case"] == name)
            .unwrap()
    };
    let on = case("catalog_on");
    let off = case("catalog_off");
    let refused = case("call_refused_while_off");
    let browse = op("prefrontal", "folder.browse", CatalogKind::Query);
    let presence = op("callosum", "callosum.presence_watch", CatalogKind::Watch);
    let list_tool = op("prefrontal", "list", CatalogKind::Query);
    let mut world = world().await;
    let link = world.link().await;
    let mut watch = link.catalog(vec![browse, presence, list_tool]);
    let mut far = world.peer.session().await;
    assert!(within(watch.next()).await.is_none());
    assert!(
        watch.next().now_or_never().is_none(),
        "no catalog is not an empty catalog"
    );

    let on_generation = on["generation"].as_u64().unwrap();
    far.send_catalog_body(on_generation, &on["body"]).await;
    let before = known(&mut watch, on_generation).await;
    assert!(before.offers(browse));
    assert!(before.offers(presence));
    assert!(!before.offers(list_tool));

    // The local view can still say yes when the holder has already revoked sharing.
    let request = serde_json::to_vec(&refused["request"]).unwrap();
    let (answer, ()) = within(async {
        tokio::join!(before.call(browse, request, LONG), async {
            let call = far.call().await;
            assert_eq!(call.module, "prefrontal");
            far.error(&call, &serde_json::to_vec(&refused["body"]).unwrap(), false)
                .await;
        })
    })
    .await;
    assert_eq!(answer, Err(LinkError::OperationNotShared));
    assert!(
        !before.offers(browse),
        "the refusal invalidated the reviewed offer"
    );
    assert!(before.offers(presence));
    assert_eq!(
        before.recheck(&[browse]),
        Err(LinkError::OperationNotShared)
    );

    let off_generation = off["generation"].as_u64().unwrap();
    far.send_catalog_body(off_generation, &off["body"]).await;
    let after = known(&mut watch, off_generation).await;
    assert!(!after.offers(browse));
    assert!(!after.offers(list_tool));
    assert!(after.offers(presence));
    assert_eq!(
        before.call(browse, body(browse.method), LONG).await,
        Err(LinkError::OperationNotShared)
    );
    assert_eq!(world.peer.log().calls().len(), 1);

    far.send_catalog_body(off_generation + 1, &on["body"]).await;
    assert!(known(&mut watch, off_generation + 1).await.offers(browse));
    assert!(!before.offers(browse));
    assert!(before.offers(presence));
    assert_eq!(
        before.recheck(&[browse]),
        Err(LinkError::OperationNotShared),
        "a restored offer needs a fresh review"
    );
    assert_eq!(world.peer.log().sessions_at(&world.address), 1);
}

fn details_ops() -> Vec<CatalogOp> {
    use CatalogKind::*;
    [
        ("entorhinal", "agent.archive_targets", Query),
        ("entorhinal", "agent.move", Mutate),
        ("entorhinal", "agent.moves", Query),
        ("entorhinal", "agent.move_status", Query),
        ("entorhinal", "agent.move_abort", Mutate),
        ("entorhinal", "agent.archive", Mutate),
        ("entorhinal", "agent.archive_status", Query),
        ("entorhinal", "agent.archive_watch", Watch),
        ("entorhinal", "agent.archive_cancel", Mutate),
        ("prefrontal", "agent.open_work", Query),
        ("prefrontal", "agent.details", Query),
        ("entorhinal", "enumerate", Query),
        ("entorhinal", "resolve", Query),
        ("entorhinal", "remove_root", Mutate),
        // The folder picker's folders-only listing and its one Add.
        ("prefrontal", "folder.browse", Query),
        ("entorhinal", "add_root", Mutate),
    ]
    .into_iter()
    .map(|(module, method, kind)| op(module, method, kind))
    .collect()
}

fn synthetic(offers: &[CatalogOp]) -> Value {
    let mut modules = std::collections::BTreeMap::<_, Vec<Value>>::new();
    for offer in offers {
        let declaration = match offer.kind {
            CatalogKind::Query => json!({"name": offer.method, "kind": "query"}),
            CatalogKind::Mutate => json!({"name": offer.method, "kind": "mutate"}),
            CatalogKind::Watch => {
                json!({"name": offer.method, "kind": "query", "delivery": "watch"})
            }
        };
        modules.entry(offer.module).or_default().push(declaration);
    }
    let modules: Vec<_> = modules
        .into_iter()
        .map(|(module, ops)| {
            json!({
                "module_id": module, "module_version": "1", "management": {"operations": ops},
            })
        })
        .collect();
    json!({"modules": modules})
}

#[tokio::test]
async fn presence_answer_uses_the_current_offer_while_the_original_change_waits() {
    use CatalogKind::*;
    let consent = op("cingulate", "consent.answer", Mutate);
    let answer = op("callosum", "callosum.presence_answer", Query);
    let old = CatalogOp {
        kind: Mutate,
        ..answer
    };
    let mut world = world().await;
    let link = world.link().await;
    let mut watch = link.catalog(vec![consent, old, answer]);
    let mut far = world.peer.session().await;
    assert!(within(watch.next()).await.is_none());
    far.send_catalog_body(1, &synthetic(&[consent, old])).await;
    assert!(known(&mut watch, 1).await.offers(old));
    let send = |op: CatalogOp| {
        link.change(
            op.module,
            ChangeOrder::InTurn,
            body(op.method),
            None,
            LONG,
            std::future::pending(),
        )
    };
    let (result, ()) = within(async {
        tokio::join!(send(old), async {
            let call = far.call().await;
            assert_eq!(call.body, body(old.method));
            far.respond(&call, b"old").await;
        })
    })
    .await;
    assert_eq!(result.unwrap(), b"old");

    far.send_catalog_body(2, &synthetic(&[consent, answer]))
        .await;
    assert!(known(&mut watch, 2).await.offers(answer));
    // The peer cannot finish the first call until it receives the second.
    // Keep both on one real client session, not two independent recorders.
    let (result, ()) = within(async {
        tokio::join!(send(consent), async {
            let first = far.call().await;
            assert_eq!(first.module, consent.module);
            assert_eq!(first.body, body(consent.method));
            let (receipt, ()) = tokio::join!(send(answer), async {
                let second = far.call().await;
                assert_eq!(second.module, answer.module);
                assert_eq!(second.body, body(answer.method));
                far.respond(&second, b"confirmed").await;
            });
            assert_eq!(receipt.unwrap(), b"confirmed");
            far.respond(&first, b"settled").await;
        })
    })
    .await;
    assert_eq!(result.unwrap(), b"settled");
    assert_eq!(world.peer.log().calls().len(), 3);
    assert_eq!(world.peer.log().sessions_at(&world.address), 1);
}

#[tokio::test]
async fn presence_answer_never_tries_another_route_or_runs_after_cancellation() {
    use CatalogKind::*;
    let answer = op("callosum", "callosum.presence_answer", Query);
    let unrelated = op("callosum", "callosum.consent_key_remove", Query);
    let mut world = world().await;
    let link = world.link().await;
    let mut watch = link.catalog(vec![answer, unrelated]);
    let mut far = world.peer.session().await;
    assert!(within(watch.next()).await.is_none());
    far.send_catalog_body(1, &synthetic(&[unrelated])).await;
    assert!(!known(&mut watch, 1).await.offers(answer));
    let send = |op: CatalogOp| {
        link.change(
            op.module,
            ChangeOrder::InTurn,
            body(op.method),
            None,
            LONG,
            std::future::pending(),
        )
    };
    assert_eq!(
        within(send(answer)).await,
        Err(LinkError::OperationNotShared)
    );
    assert!(matches!(
        within(send(unrelated)).await,
        Err(LinkError::NotSent { .. })
    ));
    far.send_catalog_body(2, &synthetic(&[answer])).await;
    assert!(known(&mut watch, 2).await.offers(answer));
    assert_eq!(
        within(link.change(
            answer.module,
            ChangeOrder::InTurn,
            body(answer.method),
            None,
            LONG,
            std::future::ready(())
        ))
        .await,
        Err(LinkError::NotSent { timed_out: false })
    );
    assert!(world.peer.log().calls().is_empty());
    let (result, ()) = within(async {
        tokio::join!(send(answer), async {
            let request = far.call().await;
            assert_eq!(request.body, body(answer.method));
            far.error(
                &request,
                br#"{"code":"expired","message":"expired"}"#,
                false,
            )
            .await;
        })
    })
    .await;
    assert!(matches!(result, Err(LinkError::Refused { code, .. }) if code == "expired"));
    assert_eq!(world.peer.log().calls().len(), 1);
}

#[tokio::test]
async fn catalog_bridge_open_observer_loses_and_regains_every_details_offer() {
    let ops = details_ops();
    let full = synthetic(&ops);
    let mut world = world().await;
    let link = world.link().await;
    let mut watch = link.catalog(ops.clone());
    let far = world.peer.session().await;
    assert!(within(watch.next()).await.is_none());
    let mut generation = 1;
    far.send_catalog_body(generation, &full).await;
    let mut view = known(&mut watch, generation).await;
    for &removed in &ops {
        assert!(view.offers(removed), "missing {removed:?}");
        let before = view;
        // The name remains visible, but on a different module, with the wrong
        // kind, or with the wrong delivery; none can replace the exact offer.
        let decoy = match removed.kind {
            CatalogKind::Query => op("not-the-holder-module", removed.method, CatalogKind::Query),
            CatalogKind::Mutate => op(removed.module, removed.method, CatalogKind::Query),
            CatalogKind::Watch => op(removed.module, removed.method, CatalogKind::Query),
        };
        let reduced: Vec<_> = ops
            .iter()
            .map(|&offer| if offer == removed { decoy } else { offer })
            .collect();
        generation += 1;
        far.send_catalog_body(generation, &synthetic(&reduced))
            .await;
        let off = known(&mut watch, generation).await;
        assert!(!off.offers(removed), "decoy counted as {removed:?}");
        assert!(
            !before.offers(removed),
            "the observer saw {removed:?} withdrawn"
        );
        assert!(
            ops.iter()
                .all(|&op| op == removed || (off.offers(op) && before.offers(op)))
        );
        if removed.kind == CatalogKind::Watch {
            assert_eq!(
                before.watch(removed, b"{}".to_vec(), LONG).await.err(),
                Some(LinkError::OperationNotShared)
            );
        }
        generation += 1;
        far.send_catalog_body(generation, &full).await;
        view = known(&mut watch, generation).await;
        assert!(view.offers(removed));
        assert!(
            !before.offers(removed),
            "restoring an offer must not restore an old review"
        );
        assert_eq!(
            before.recheck(&[removed]),
            Err(LinkError::OperationNotShared)
        );
        view.recheck(&[removed]).unwrap();
    }
    assert_eq!(world.peer.log().sessions_at(&world.address), 1);
    assert!(world.peer.log().calls().is_empty());

    let next = world.peer.listen().await;
    world.update(world.row(&[&next])).await;
    let mut witness = link.catalog(ops.clone());
    assert!(within(witness.next()).await.is_none());
    far.kill();
    let far = world.peer.session().await;
    assert_eq!(far.address, next);
    generation += 1;
    far.send_catalog_body(generation, &full).await;
    known(&mut witness, generation).await;
    // The replacement is live with identical offers, but the consumer has
    // not yet observed the disconnect and holds the original review.
    assert_eq!(
        view.recheck(&ops),
        Err(LinkError::NotSent { timed_out: false })
    );
    assert!(
        within(watch.next()).await.is_none(),
        "disconnect must clear offers"
    );
    assert!(ops.iter().all(|&op| !view.offers(op)));
    let recovered = known(&mut watch, generation).await;
    recovered.recheck(&ops).unwrap();

    // Replace the reconnecting holder as well as exercising a disconnect
    // within the same holder. The identical offer set is not old authority.
    world.update(world.row(&[])).await;
    assert!(
        within(watch.next()).await.is_none(),
        "replacement must clear offers"
    );
    assert!(ops.iter().all(|&op| !recovered.offers(op)));
    world.update(world.row(&[&next])).await;
    let far = world.peer.session().await;
    generation += 1;
    far.send_catalog_body(generation, &full).await;
    let replacement = known(&mut watch, generation).await;
    replacement.recheck(&ops).unwrap();
    assert_eq!(
        recovered.recheck(&ops),
        Err(LinkError::NotSent { timed_out: false })
    );
    assert!(ops.iter().all(|&op| replacement.offers(op)));
    drop(watch);
    assert!(ops.iter().all(|&op| !replacement.offers(op)));
    assert_eq!(
        replacement.recheck(&ops),
        Err(LinkError::OperationNotShared)
    );
}

#[tokio::test]
async fn catalog_bridge_revoked_prerequisite_stops_at_pre_coordinator_check() {
    use CatalogKind::*;
    let start = op("entorhinal", "agent.archive", Mutate);
    let preview = op("prefrontal", "agent.open_work", Query);
    let targets = op("entorhinal", "agent.archive_targets", Query);
    let required = [start, preview];
    let mut world = world().await;
    let link = world.link().await;
    let mut open = link.catalog(vec![start, preview, targets]);
    let mut witness = link.catalog(vec![start, preview, targets]);
    let mut far = world.peer.session().await;
    assert!(within(open.next()).await.is_none());
    assert!(within(witness.next()).await.is_none());
    far.send_catalog_body(1, &synthetic(&[start, preview]))
        .await;
    let reviewed = known(&mut open, 1).await;
    reviewed.recheck(&[start, preview]).unwrap();
    known(&mut witness, 1).await;

    // Let the catalog change without delivering it to the reviewing consumer.
    far.send_catalog_body(2, &synthetic(&[start, targets]))
        .await;
    let current = known(&mut witness, 2).await;
    assert!(current.offers(start));
    assert!(!current.offers(preview));
    assert!(reviewed.offers(preview));
    let checked = reviewed.change(start, &required, body(start.method), LONG, || false);
    let refusal = within(async { tokio::select! {
        result = checked => result,
        call = far.call() => panic!("a revoked prerequisite let a change reach the peer: {call:?}"),
    }}).await;
    assert_eq!(refusal, Err(LinkError::OperationNotShared));
    assert!(!reviewed.offers(preview));
    assert!(reviewed.offers(start));
    assert!(world.peer.log().calls().is_empty());
    assert_eq!(
        current
            .change(start, &[start], body(start.method), LONG, || true)
            .await,
        Err(LinkError::NotSent { timed_out: false })
    );

    // Re-offering the preview cannot revive the rejected review. A fresh
    // review can still dispatch if the next generation changes another offer.
    far.send_catalog_body(3, &synthetic(&[start, preview, targets]))
        .await;
    known(&mut witness, 3).await;
    let fresh = known(&mut open, 3).await;
    assert_eq!(
        reviewed.recheck(&[start, preview]),
        Err(LinkError::OperationNotShared)
    );
    far.send_catalog_body(4, &synthetic(&[start, preview]))
        .await;
    let latest = known(&mut open, 4).await;
    assert!(!latest.offers(targets));
    assert!(fresh.offers(start) && fresh.offers(preview));
    let (answer, ()) = within(async {
        tokio::join!(
            fresh.change(start, &required, body(start.method), LONG, || false),
            async {
                let call = far.call().await;
                assert_eq!(call.module, start.module);
                assert_eq!(call.body, body(start.method));
                far.respond(&call, b"{}").await;
            }
        )
    })
    .await;
    assert_eq!(answer.unwrap(), b"{}");
    assert_eq!(world.peer.log().calls().len(), 1);
}

/// One thing at a time would make the person's Stop wait for whatever is
/// under way on that computer.
#[tokio::test]
async fn a_stop_goes_out_while_earlier_changes_wait_and_only_one_module_keeps_its_order() {
    use CatalogKind::Mutate;
    let piece = op("occipital", "upload.chunk", Mutate);
    let stop = op("occipital", "session.stop", Mutate);
    let other = op("prefrontal", "agent.configure", Mutate);
    let mut world = world().await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    far.send_catalog_body(1, &synthetic(&[piece, stop, other]))
        .await;
    let send = |op: CatalogOp, order, body: &'static str| {
        let link = link.clone();
        tokio::spawn(async move {
            let never = std::future::pending();
            let body = serde_json::to_vec(&json!({"method": op.method, "params": body}));
            link.change(op.module, order, body.unwrap(), None, LONG, never)
                .await
        })
    };
    let params = |call: &super::super::super::peer::Call| {
        serde_json::from_slice::<Value>(&call.body).unwrap()["params"].clone()
    };

    let first = send(piece, ChangeOrder::InTurn, "first");
    let held = far.call().await;
    assert_eq!(params(&held), "first");
    let second = send(piece, ChangeOrder::InTurn, "second");
    // Let the second ask for its turn before the changes that pass it.
    tokio::time::sleep(SHORT).await;

    let elsewhere = send(other, ChangeOrder::InTurn, "elsewhere");
    let call = far.call().await;
    assert_eq!(params(&call), "elsewhere", "another module doesn't wait");
    far.respond(&call, b"elsewhere").await;
    assert_eq!(result(elsewhere).await.unwrap(), b"elsewhere");

    let stopped = send(stop, ChangeOrder::Now, "stop");
    let call = tokio::time::timeout(Duration::from_secs(3), far.call())
        .await
        .expect("a stop doesn't wait for the earlier change");
    assert_eq!(params(&call), "stop");
    far.respond(&call, b"stopped").await;
    assert_eq!(result(stopped).await.unwrap(), b"stopped");

    tokio::time::sleep(SHORT).await;
    assert_eq!(
        world.peer.log().calls().len(),
        3,
        "the second piece waits for the first one's answer"
    );
    far.respond(&held, b"first").await;
    assert_eq!(result(first).await.unwrap(), b"first");
    let call = far.call().await;
    assert_eq!(params(&call), "second");
    far.respond(&call, b"second").await;
    assert_eq!(result(second).await.unwrap(), b"second");
    assert_eq!(world.peer.log().calls().len(), 4, "each was sent once");
}

/// The time a change waits for its turn is its own time: one that never gets
/// its turn wasn't sent.
#[tokio::test]
async fn a_change_whose_time_runs_out_before_its_turn_was_never_sent() {
    let piece = op("occipital", "upload.chunk", CatalogKind::Mutate);
    let mut world = world().await;
    let link = world.link().await;
    let mut far = world.peer.session().await;
    far.send_catalog_body(1, &synthetic(&[piece])).await;
    let send = |deadline| {
        link.change(
            piece.module,
            ChangeOrder::InTurn,
            body(piece.method),
            None,
            deadline,
            std::future::pending(),
        )
    };
    let (first, ()) = within(async {
        tokio::join!(send(LONG), async {
            let held = far.call().await;
            assert_eq!(
                send(BRIEF).await,
                Err(LinkError::NotSent { timed_out: true })
            );
            far.respond(&held, b"done").await;
        })
    })
    .await;
    assert_eq!(first.unwrap(), b"done");
    assert_eq!(world.peer.log().calls().len(), 1);
}
