use super::*;

fn peer(fingerprint: &str, epoch: &str) -> PeerEpoch {
    PeerEpoch {
        fingerprint: fingerprint.into(),
        incarnation: "their-incarnation".into(),
        ledger_epoch: epoch.into(),
    }
}

fn allocate(store: &FedStore) -> EffectRef {
    EffectRef {
        incarnation: store.local_identity().unwrap().incarnation,
        seq: store.next_sequence().unwrap(),
    }
}

/// Every open numbers its changes under an incarnation of its own, because the
/// file may be an older copy of itself. The numbers still go on. The ledger
/// epoch stays: it changes only when the whole record of changes is dropped.
#[test]
fn a_reopen_takes_a_new_incarnation_and_counts_on() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let store = FedStore::open(&path).unwrap();
    let identity = store.local_identity().unwrap();
    assert!(!identity.incarnation.is_empty());
    assert!(!identity.ledger_epoch.is_empty());
    assert_ne!(identity.incarnation, identity.ledger_epoch);
    let seq = store.next_sequence().unwrap();
    let generation = store.next_catalog_generation().unwrap();
    drop(store);

    let store = FedStore::open(&path).unwrap();
    let reopened = store.local_identity().unwrap();
    assert_ne!(reopened.incarnation, identity.incarnation);
    assert_eq!(reopened.ledger_epoch, identity.ledger_epoch);
    let reopened_seq = store.next_sequence().unwrap();
    assert!(reopened_seq > seq, "sequence was reused after reopen");
    let reopened_generation = store.next_catalog_generation().unwrap();
    assert!(reopened_generation > generation);
    let second_handle = FedStore::open(&path).unwrap();
    assert!(second_handle.next_sequence().unwrap() > reopened_seq);
    assert!(second_handle.next_catalog_generation().unwrap() > reopened_generation);

    // Two of our programs can have the file open at once, for example a
    // development build beside the released app.
    assert_ne!(second_handle.local_identity().unwrap(), reopened);
    assert_eq!(store.local_identity().unwrap(), reopened);
}

/// The settled changes of the two programs from above are told apart, too: a
/// number that one of them settled says nothing about an open one of the other.
#[test]
fn a_watermark_is_one_incarnations_own() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let computer = peer("computer", "epoch");
    let settle = |store: &FedStore, effect| {
        store
            .settle_recorded(effect, CallFrameKind::Response, b"ok", false)
            .unwrap()
    };
    let first = FedStore::open(&path).unwrap();
    let open = allocate(&first);
    first
        .record_intent(&computer, &open, "files", "rename")
        .unwrap();
    let second = FedStore::open(&path).unwrap();
    let settled = allocate(&second);
    second
        .record_intent(&computer, &settled, "files", "rename")
        .unwrap();
    settle(&second, &settled);
    for (store, own, earlier) in [
        (&first, None, vec![settled.clone()]),
        (&second, Some(settled.clone()), vec![]),
    ] {
        assert_eq!(store.settled_watermark("computer").unwrap(), own);
        assert_eq!(store.earlier_watermarks("computer").unwrap(), earlier);
        assert!(store.has_unsettled("computer").unwrap());
        assert!(store.earlier_watermarks("other").unwrap().is_empty());
    }
    settle(&first, &open);
    assert_eq!(second.earlier_watermarks("computer").unwrap(), [open]);
}

/// One message to a computer carries at most 64 watermarks.
#[test]
fn only_the_newest_64_earlier_incarnations_are_told() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let mut settled = Vec::new();
    for _ in 0..66 {
        let store = FedStore::open(&path).unwrap();
        let effect = allocate(&store);
        store
            .record_intent(&peer("computer", "epoch"), &effect, "files", "rename")
            .unwrap();
        store
            .settle_without_outcome(&effect, UnrecordedSettlement::NotSent)
            .unwrap();
        settled.insert(0, effect);
    }
    let store = FedStore::open(&path).unwrap();
    assert_eq!(store.earlier_watermarks("computer").unwrap(), settled[..64]);
}

#[test]
fn settlement_never_overwrites_a_terminal_and_cannot_create_an_intent() {
    use SettlementTransition::{AlreadyTerminal, Applied, Conflict};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let store = FedStore::open(&path).unwrap();
    let peer = peer("computer", "their-epoch");
    let effect = allocate(&store);
    let unknown = allocate(&store);
    assert_eq!(
        store
            .settle_recorded(&unknown, CallFrameKind::Response, b"ok", true)
            .unwrap(),
        Conflict
    );
    assert_eq!(
        store
            .settle_without_outcome(&unknown, UnrecordedSettlement::Ambiguous)
            .unwrap(),
        Conflict
    );
    assert!(store.effect(&unknown).unwrap().is_none());

    store
        .record_intent(&peer, &effect, "files", "rename")
        .unwrap();
    drop(store);
    let store = FedStore::open(&path).unwrap();
    let row = store.effect(&effect).unwrap().unwrap();
    assert_eq!(
        (row.incarnation, row.seq),
        (effect.incarnation.clone(), effect.seq)
    );
    assert_eq!(
        row.peer_incarnation.as_deref(),
        Some(peer.incarnation.as_str())
    );
    assert_eq!(
        row.peer_ledger_epoch.as_deref(),
        Some(peer.ledger_epoch.as_str())
    );
    assert!(matches!(row.state, SendLogState::Unsettled));
    assert_eq!(
        store
            .settle_recorded(&effect, CallFrameKind::Response, b"ok", true)
            .unwrap(),
        Applied
    );
    drop(store);

    let store = FedStore::open(&path).unwrap();
    assert_eq!(
        store
            .settle_recorded(&effect, CallFrameKind::Response, b"ok", true)
            .unwrap(),
        AlreadyTerminal
    );
    assert_eq!(
        store
            .settle_recorded(&effect, CallFrameKind::Response, b"different", true)
            .unwrap(),
        Conflict
    );
    assert_eq!(
        store
            .settle_recorded(&effect, CallFrameKind::Response, b"ok", false)
            .unwrap(),
        Conflict
    );
    assert_eq!(
        store
            .settle_recorded(&effect, CallFrameKind::Error, b"ok", true)
            .unwrap(),
        Conflict
    );
    assert_eq!(
        store
            .settle_without_outcome(&effect, UnrecordedSettlement::NotSent)
            .unwrap(),
        Conflict
    );
    assert!(matches!(store.effect(&effect).unwrap().unwrap().state,
        SendLogState::Recorded { kind: Some(kind), body: Some(body), binary: true }
        if kind == "response" && body == b"ok"));

    store
        .record_intent(&peer, &unknown, "files", "rename")
        .unwrap();
    assert_eq!(
        store
            .settle_without_outcome(&unknown, UnrecordedSettlement::NotSent)
            .unwrap(),
        Applied
    );
    assert_eq!(
        store
            .settle_without_outcome(&unknown, UnrecordedSettlement::NotSent)
            .unwrap(),
        AlreadyTerminal
    );
    assert_eq!(
        store
            .settle_without_outcome(&unknown, UnrecordedSettlement::Ambiguous)
            .unwrap(),
        Conflict
    );
    assert!(matches!(
        store.effect(&unknown).unwrap().unwrap().state,
        SendLogState::NotSent
    ));
}

#[test]
fn recovery_queries_follow_effect_order_and_scope() {
    let dir = tempfile::tempdir().unwrap();
    let store = FedStore::open(dir.path().join("fed.db")).unwrap();
    let first = allocate(&store);
    let gap = allocate(&store);
    let later = allocate(&store);
    let last = allocate(&store);
    let other = allocate(&store);
    let other_epoch = allocate(&store);
    let computer = peer("computer", "epoch");
    for (effect, peer) in [
        (&last, computer.clone()),
        (&later, computer.clone()),
        (&gap, computer.clone()),
        (&first, computer.clone()),
        (&other, peer("other", "epoch")),
        (&other_epoch, peer("computer", "different epoch")),
    ] {
        store
            .record_intent(&peer, effect, "files", "rename")
            .unwrap();
    }
    assert!(store.settled_watermark("computer").unwrap().is_none());
    for effect in [&first, &later, &other, &other_epoch] {
        store
            .settle_recorded(effect, CallFrameKind::Response, b"ok", false)
            .unwrap();
    }
    assert_eq!(
        store
            .unsettled("computer")
            .unwrap()
            .into_iter()
            .map(|r| r.seq)
            .collect::<Vec<_>>(),
        [gap.seq, last.seq]
    );
    assert!(store.has_unsettled("computer").unwrap());
    assert!(!store.has_unsettled("other").unwrap());
    assert_eq!(
        store.recorded_sentinel("computer", "epoch").unwrap(),
        Some(later.clone())
    );
    assert_eq!(
        store
            .recorded_sentinel("computer", "different epoch")
            .unwrap(),
        Some(other_epoch.clone())
    );
    assert!(
        store
            .recorded_sentinel("computer", "unknown epoch")
            .unwrap()
            .is_none()
    );
    assert_eq!(store.settled_watermark("computer").unwrap(), Some(first));
    store
        .settle_without_outcome(&gap, UnrecordedSettlement::Ambiguous)
        .unwrap();
    assert_eq!(
        store.settled_watermark("computer").unwrap(),
        Some(later.clone())
    );
    store
        .settle_without_outcome(&last, UnrecordedSettlement::NotSent)
        .unwrap();
    assert_eq!(
        store.settled_watermark("computer").unwrap(),
        Some(other_epoch)
    );
    assert_eq!(
        store.recorded_sentinel("computer", "epoch").unwrap(),
        Some(later)
    );
    assert!(!store.has_unsettled("computer").unwrap());
    assert!(store.unsettled("computer").unwrap().is_empty());
}

#[test]
fn epoch_poison_is_durable_and_scoped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fed.db");
    let store = FedStore::open(&path).unwrap();
    assert!(!store.is_epoch_poisoned("computer", "epoch").unwrap());
    store
        .poison_epoch("computer", "epoch", "missing outcome")
        .unwrap();
    store
        .poison_epoch("computer", "epoch", "already poisoned")
        .unwrap();
    drop(store);
    let store = FedStore::open(&path).unwrap();
    assert!(store.is_epoch_poisoned("computer", "epoch").unwrap());
    assert!(!store.is_epoch_poisoned("other", "epoch").unwrap());
    assert!(!store.is_epoch_poisoned("computer", "other epoch").unwrap());
}
