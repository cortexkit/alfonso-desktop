use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use super::*;

mod corroboration;
mod watch;
use crate::{
    approval_registration::{Keys, Pairing, Slot},
    wire::{
        conn::{PairedError, PairedFuture, PairedLink, PairedStream},
        consent::card_from_bytes,
    },
};

const HERE: &str = "local computer";
const A: &str = "paired computer A";
const B: &str = "paired computer B";
const GENERATION: u64 = 7;

struct Routes {
    local: Arc<AtomicU64>,
    paired: BTreeMap<&'static str, Conn>,
}

impl Routes {
    fn new() -> Self {
        Self {
            local: Arc::new(GENERATION.into()),
            paired: [(A, conn(A)), (B, conn(B))].into(),
        }
    }
}

impl LiveRoutes for Routes {
    fn here(&self) -> Option<LiveRoute> {
        Some(LiveRoute::test_here(HERE, &self.local))
    }

    fn paired(&self, computer: &str) -> Option<LiveRoute> {
        LiveRoute::paired(GENERATION, self.paired.get(computer)?.clone())
    }
}

fn conn(computer: &str) -> Conn {
    Conn::Paired {
        fingerprint: computer.into(),
        name: None,
        link: Arc::new(NoTransport),
    }
}

struct NoTransport;

impl PairedLink for NoTransport {
    fn call(
        &self,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        panic!("a consent observation must not send anything")
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        panic!("a consent observation must not open a watch")
    }
}

fn pairing(computer: &str, device_key: u8) -> Pairing {
    Pairing {
        computer: computer.into(),
        pairing_id: "pairing".into(),
        remote_static_key: "remote key".into(),
        device_key: [device_key; 32],
    }
}

fn rules() -> Rules {
    let mut rules = Rules::new(Keys {
        approval: Slot::Missing,
        deposit: Slot::Missing,
    });
    rules.pair(pairing(A, 1));
    rules.pair(pairing(B, 2));
    rules
}

fn grant(id: &str, deadline: u64) -> Card {
    let wire = format!(
        r#"{{"elicitationId":"{id}","kind":"grant","state":"pending","expiresAtMs":{deadline},"grant":{{}}}}"#
    );
    let card = card_from_bytes(wire.as_bytes()).unwrap();
    assert!(card.has_positive_grant_identity());
    card
}

fn ordinary(id: &str) -> Card {
    let wire = format!(
        r#"{{"elicitationId":"{id}","kind":"consent","state":"pending","requesterLabel":"test","prompt":"Continue?","options":[{{"id":"continue","effect":"grant","label":"Continue"}}]}}"#
    );
    let card = card_from_bytes(wire.as_bytes()).unwrap();
    assert!(!card.is_grant());
    card
}

fn list(cards: Vec<Card>) -> ReadEvidence {
    ReadEvidence::List(ListEvidence::from_cards(cards))
}

fn get(card: Card) -> ReadEvidence {
    ReadEvidence::Get(Some(Box::new(card)))
}

fn finish(
    approvals: &mut Approvals,
    route: &LiveRoute,
    start: ReadStart,
    reply: ReadEvidence,
    routes: &Routes,
    rules: &Rules,
) -> Option<bool> {
    let reply = start.observed(reply);
    approvals.apply_observed(route, route.conn().unwrap(), start, reply, routes, rules)
}

fn deliver(
    approvals: &mut Approvals,
    routes: &Routes,
    rules: &Rules,
    computer: &str,
    kind: ReadKind,
    reply: ReadEvidence,
) -> bool {
    let route = routes.paired(computer).unwrap();
    let conn = route.conn().unwrap();
    let start = approvals
        .begin_read(&route, conn, kind, routes, rules)
        .unwrap();
    finish(approvals, &route, start, reply, routes, rules).unwrap()
}

fn entry<'a>(approvals: &'a Approvals, computer: Option<&str>, id: &str) -> &'a GrantEntry {
    approvals.grant_observations.entry(computer, id).unwrap()
}

#[test]
fn identical_typed_deliveries_preserve_opening_until_frame_changes() {
    let (mut approvals, routes, rules) = (Approvals::default(), Routes::new(), rules());
    let a = grant("x", 100);
    let b = grant("x", 90);
    assert_eq!(a.expires_at, b.expires_at);
    assert_ne!(a.grant_frame_fingerprint(), b.grant_frame_fingerprint());
    assert!(deliver(
        &mut approvals,
        &routes,
        &rules,
        A,
        ReadKind::List,
        list(vec![a.clone()])
    ));
    let first = entry(&approvals, Some(A), "x").opening;
    let event = entry(&approvals, Some(A), "x").event;
    assert!(deliver(
        &mut approvals,
        &routes,
        &rules,
        A,
        ReadKind::List,
        list(vec![a.clone(), ordinary("y")])
    ));
    assert!(!deliver(
        &mut approvals,
        &routes,
        &rules,
        A,
        ReadKind::Get("x".into()),
        get(a.clone())
    ));
    assert_eq!(entry(&approvals, Some(A), "x").opening, first);
    assert!(entry(&approvals, Some(A), "x").event > event);
    assert!(deliver(
        &mut approvals,
        &routes,
        &rules,
        A,
        ReadKind::Get("x".into()),
        get(b)
    ));
    let second = entry(&approvals, Some(A), "x").opening;
    assert!(second > first);
    assert!(deliver(
        &mut approvals,
        &routes,
        &rules,
        A,
        ReadKind::Get("x".into()),
        get(a)
    ));
    assert!(entry(&approvals, Some(A), "x").opening > second);
}

#[test]
fn reads_cannot_cross_routes_kinds_or_approvals_owners() {
    let (mut approvals, routes, rules) = (Approvals::default(), Routes::new(), rules());
    let a = routes.paired(A).unwrap();
    let b = routes.paired(B).unwrap();
    let conn_a = a.conn().unwrap();
    assert!(
        approvals
            .begin_read(&b, conn_a, ReadKind::List, &routes, &rules)
            .is_none()
    );
    assert_eq!(
        approvals.grant_observations.origin.load(Ordering::Relaxed),
        0
    );

    let start = || ReadKind::Get("x".into());
    let read = approvals
        .begin_read(&a, conn_a, start(), &routes, &rules)
        .unwrap();
    assert_eq!(
        finish(
            &mut approvals,
            &b,
            read,
            get(grant("x", 10)),
            &routes,
            &rules
        ),
        None
    );

    let read = approvals
        .begin_read(&a, conn_a, start(), &routes, &rules)
        .unwrap();
    assert_eq!(
        finish(
            &mut approvals,
            &a,
            read,
            list(vec![grant("x", 10)]),
            &routes,
            &rules
        ),
        None
    );

    let read = approvals
        .begin_read(&a, conn_a, start(), &routes, &rules)
        .unwrap();
    let mut other = Approvals::default();
    assert_eq!(
        finish(&mut other, &a, read, get(grant("x", 10)), &routes, &rules),
        None
    );

    let read = approvals
        .begin_read(&a, conn_a, start(), &routes, &rules)
        .unwrap();
    let another = approvals
        .begin_read(&a, conn_a, start(), &routes, &rules)
        .unwrap();
    let parsed_for_another = another.observed(get(grant("x", 10)));
    assert_eq!(
        approvals.apply_observed(&a, conn_a, read, parsed_for_another, &routes, &rules),
        None
    );
    assert!(other.cards.is_empty() && approvals.cards.is_empty());
    assert!(approvals.listed_on(A).is_none() && approvals.listed_on(B).is_none());
}

#[test]
fn replaced_link_at_same_generation_cannot_issue_or_complete_a_read() {
    let (mut approvals, mut routes, rules) = (Approvals::default(), Routes::new(), rules());
    let old = routes.paired(A).unwrap();
    let old_conn = old.conn().unwrap();
    let start = approvals
        .begin_read(&old, old_conn, ReadKind::List, &routes, &rules)
        .unwrap();
    let swapped = approvals
        .begin_read(&old, old_conn, ReadKind::List, &routes, &rules)
        .unwrap();
    routes.paired.insert(A, conn(A));
    let replacement = routes.paired(A).unwrap();
    let card = grant("x", 100);
    assert!(deliver(
        &mut approvals,
        &routes,
        &rules,
        A,
        ReadKind::List,
        list(vec![card.clone()])
    ));
    let opening = entry(&approvals, Some(A), "x").opening;
    let sequence = approvals.grant_observations.origin.load(Ordering::Relaxed);
    assert!(
        approvals
            .begin_read(&old, old_conn, ReadKind::List, &routes, &rules)
            .is_none()
    );
    assert_eq!(
        finish(&mut approvals, &old, start, list(vec![]), &routes, &rules),
        None
    );
    assert_eq!(
        finish(
            &mut approvals,
            &replacement,
            swapped,
            list(vec![]),
            &routes,
            &rules
        ),
        None
    );
    assert_eq!(approvals.cards["x"], card);
    assert_eq!(entry(&approvals, Some(A), "x").opening, opening);
    assert_eq!(
        approvals.grant_observations.origin.load(Ordering::Relaxed),
        sequence
    );
}

#[test]
fn pairing_change_and_change_back_discard_inflight_list() {
    let (mut approvals, routes, mut rules) = (Approvals::default(), Routes::new(), rules());
    let route = routes.paired(A).unwrap();
    let conn = route.conn().unwrap();
    let card = grant("x", 100);
    assert!(deliver(
        &mut approvals,
        &routes,
        &rules,
        A,
        ReadKind::List,
        list(vec![card.clone()])
    ));
    let opening = entry(&approvals, Some(A), "x").opening;
    let start = approvals
        .begin_read(&route, conn, ReadKind::List, &routes, &rules)
        .unwrap();
    rules.pair(pairing(A, 2));
    rules.pair(pairing(A, 1));
    assert_eq!(
        finish(&mut approvals, &route, start, list(vec![]), &routes, &rules),
        None
    );
    assert_eq!(approvals.cards["x"], card);
    assert_eq!(entry(&approvals, Some(A), "x").opening, opening);
    assert!(!deliver(
        &mut approvals,
        &routes,
        &rules,
        A,
        ReadKind::List,
        list(vec![card])
    ));
    assert!(entry(&approvals, Some(A), "x").opening > opening);
}

#[test]
fn local_epoch_and_connection_replacement_discard_inflight_reads() {
    for replace_allocation in [false, true] {
        let (mut approvals, mut routes, rules) = (Approvals::default(), Routes::new(), rules());
        let route = routes.here().unwrap();
        let selected = ReadRoute::selected(&route, &routes, &rules).unwrap();
        let start = approvals.begin_on(selected, ReadKind::List);
        if replace_allocation {
            routes.local = Arc::new(GENERATION.into());
        } else {
            routes.local.store(GENERATION + 1, Ordering::Relaxed);
        }
        assert!(ReadRoute::selected(&route, &routes, &rules).is_none());
        let current = ReadRoute::selected(&routes.here().unwrap(), &routes, &rules).unwrap();
        let reply = start.observed(list(vec![grant("x", 100)]));
        assert_eq!(
            approvals.apply_on_observed(current.clone(), start, reply),
            None
        );
        assert!(!approvals.read && approvals.cards.is_empty());
        let start = approvals.begin_on(current.clone(), ReadKind::List);
        let reply = start.observed(list(vec![grant("x", 100)]));
        assert_eq!(
            approvals.apply_on_observed(current, start, reply),
            Some(true)
        );
        assert!(entry(&approvals, None, "x").observation.is_some());
    }
}

#[test]
fn concurrent_gets_keep_their_requested_ids_and_do_not_change_list_flags() {
    let (mut approvals, routes, rules) = (Approvals::default(), Routes::new(), rules());
    let route = routes.paired(A).unwrap();
    let conn = route.conn().unwrap();
    let (x, y) = (grant("x", 100), grant("y", 100));
    assert!(deliver(
        &mut approvals,
        &routes,
        &rules,
        A,
        ReadKind::List,
        list(vec![x.clone(), y.clone()])
    ));
    let flags = approvals.listed_on(A).unwrap().clone();
    let y_opening = entry(&approvals, Some(A), "y").opening;
    let read_x = approvals
        .begin_read(&route, conn, ReadKind::Get("x".into()), &routes, &rules)
        .unwrap();
    let read_y = approvals
        .begin_read(&route, conn, ReadKind::Get("y".into()), &routes, &rules)
        .unwrap();
    assert_eq!(
        finish(
            &mut approvals,
            &route,
            read_x,
            get(grant("y", 90)),
            &routes,
            &rules
        ),
        Some(false)
    );
    assert!(entry(&approvals, Some(A), "x").observation.is_none());
    assert_eq!(entry(&approvals, Some(A), "y").opening, y_opening);
    assert_eq!(approvals.cards["y"], y);
    assert_eq!(
        finish(
            &mut approvals,
            &route,
            read_y,
            get(grant("y", 90)),
            &routes,
            &rules
        ),
        Some(true)
    );
    assert!(entry(&approvals, Some(A), "y").opening > y_opening);
    assert_eq!(approvals.cards["x"], x);
    assert_eq!(approvals.listed_on(A), Some(&flags));
}

#[test]
fn watch_only_retires_changed_removed_or_skipped_items() {
    let (mut approvals, routes, rules) = (Approvals::default(), Routes::new(), rules());
    let (x, y, ordinary) = (grant("x", 100), grant("y", 100), ordinary("ordinary"));
    assert!(deliver(
        &mut approvals,
        &routes,
        &rules,
        A,
        ReadKind::List,
        list(vec![x.clone(), y, ordinary.clone()])
    ));
    let initial_opening = entry(&approvals, Some(A), "x").opening;
    let y_opening = entry(&approvals, Some(A), "y").opening;
    assert!(!approvals.apply_watch_event(
        Some(A),
        Some(A),
        WatchEvent::Changed {
            card: Box::new(x),
            authoritative: true,
        }
    ));
    assert_eq!(entry(&approvals, Some(A), "x").opening, initial_opening);

    let changed = grant("x", 90);
    assert!(approvals.apply_watch_event(
        Some(A),
        Some(A),
        WatchEvent::Changed {
            card: Box::new(changed.clone()),
            authoritative: true,
        }
    ));
    assert_eq!(approvals.cards["x"], changed);
    let replaced = entry(&approvals, Some(A), "x");
    assert!(replaced.opening > initial_opening && replaced.observation.is_none());
    assert!(!deliver(
        &mut approvals,
        &routes,
        &rules,
        A,
        ReadKind::Get("x".into()),
        get(changed.clone())
    ));
    let reobserved = entry(&approvals, Some(A), "x").opening;

    assert!(!approvals.apply_watch_event(Some(A), Some(A), WatchEvent::Retire(Some("x".into()))));
    let skipped = entry(&approvals, Some(A), "x");
    assert!(skipped.opening > reobserved && skipped.observation.is_none());
    assert_eq!(entry(&approvals, Some(A), "y").opening, y_opening);
    assert_eq!(approvals.cards["x"], changed);

    assert!(approvals.apply_watch_event(Some(A), Some(A), WatchEvent::Removed("x".into())));
    assert!(!approvals.cards.contains_key("x"));
    assert!(!approvals.apply_watch_event(Some(A), Some(A), WatchEvent::Retire(None)));
    let skipped = entry(&approvals, Some(A), "y");
    assert!(skipped.opening > y_opening && skipped.observation.is_none());
    assert_eq!(approvals.cards["ordinary"], ordinary);
    assert!(approvals.listed_on(A).unwrap().read);
}

#[test]
fn legacy_updates_retire_grants_without_changing_display_precedence() {
    let (mut approvals, routes, rules) = (Approvals::default(), Routes::new(), rules());
    let x = grant("x", 100);
    assert!(deliver(
        &mut approvals,
        &routes,
        &rules,
        A,
        ReadKind::List,
        list(vec![x.clone()])
    ));
    let opening = entry(&approvals, Some(A), "x").opening;
    assert!(!approvals.apply_there(A, Update::Changed(Box::new(x.clone()))));
    let replaced = entry(&approvals, Some(A), "x");
    assert!(replaced.opening > opening && replaced.observation.is_none());

    assert!(!deliver(
        &mut approvals,
        &routes,
        &rules,
        A,
        ReadKind::Get("x".into()),
        get(x.clone())
    ));
    let opening = entry(&approvals, Some(A), "x").opening;
    let local = ReadRoute::selected(&routes.here().unwrap(), &routes, &rules).unwrap();
    let start = approvals.begin_on(local.clone(), ReadKind::List);
    let reply = start.observed(list(vec![x.clone()]));
    assert_eq!(approvals.apply_on_observed(local, start, reply), Some(true));
    assert_eq!(approvals.computer_of("x"), None);
    let displaced = entry(&approvals, Some(A), "x");
    assert!(displaced.opening > opening && displaced.observation.is_none());
    assert!(entry(&approvals, None, "x").observation.is_some());

    let opening = entry(&approvals, None, "x").opening;
    assert!(!approvals.apply(Update::All(vec![x.clone()])));
    let replaced = entry(&approvals, None, "x");
    assert!(replaced.opening > opening && replaced.observation.is_none());
    assert_eq!(approvals.cards["x"], x);

    let opening = replaced.opening;
    approvals.forget("x");
    assert!(entry(&approvals, None, "x").opening > opening);
    assert!(!approvals.cards.contains_key("x"));

    assert!(deliver(
        &mut approvals,
        &routes,
        &rules,
        B,
        ReadKind::List,
        list(vec![x])
    ));
    let opening = entry(&approvals, Some(B), "x").opening;
    assert!(approvals.keep_computers(|computer| computer != B));
    let removed = entry(&approvals, Some(B), "x");
    assert!(removed.opening > opening && removed.observation.is_none());
    assert!(!approvals.cards.contains_key("x"));
    assert!(approvals.listed_on(B).is_none());
}

#[test]
fn legacy_refresh_from_ordinary_to_grant_records_a_replacement() {
    let (mut approvals, routes, rules) = (Approvals::default(), Routes::new(), rules());
    let route = routes.paired(A).unwrap();
    let conn = route.conn().unwrap();
    assert!(approvals.apply_there(A, Update::Changed(Box::new(ordinary("x")))));
    let read = approvals
        .begin_read(&route, conn, ReadKind::Get("x".into()), &routes, &rules)
        .unwrap();
    let x = grant("x", 100);
    assert!(approvals.refresh(Some(A), Box::new(x.clone())));
    assert_eq!(approvals.cards["x"], x);
    assert_eq!(approvals.computer_of("x"), Some(A));
    let refreshed = entry(&approvals, Some(A), "x");
    assert!(refreshed.event > read.number && refreshed.observation.is_none());
    let opening = refreshed.opening;
    assert!(!approvals.refresh(Some(A), Box::new(grant("x", 90))));
    assert_eq!(entry(&approvals, Some(A), "x").opening, opening);
    assert_eq!(approvals.cards["x"], x);
    assert_eq!(
        finish(
            &mut approvals,
            &route,
            read,
            get(grant("x", 90)),
            &routes,
            &rules
        ),
        None
    );
    assert_eq!(approvals.cards["x"], x);
}

#[test]
fn legacy_removal_records_an_event_after_the_issued_read() {
    let (mut approvals, routes, rules) = (Approvals::default(), Routes::new(), rules());
    let route = routes.paired(A).unwrap();
    let conn = route.conn().unwrap();
    let x = grant("x", 100);
    assert!(deliver(
        &mut approvals,
        &routes,
        &rules,
        A,
        ReadKind::List,
        list(vec![x.clone()])
    ));
    let opening = entry(&approvals, Some(A), "x").opening;
    let read = approvals
        .begin_read(&route, conn, ReadKind::Get("x".into()), &routes, &rules)
        .unwrap();
    assert!(approvals.apply_there(A, Update::Removed("x".into())));
    let removed = entry(&approvals, Some(A), "x");
    assert!(
        removed.event > read.number && removed.opening > opening && removed.observation.is_none()
    );
    assert!(!approvals.cards.contains_key("x"));
    assert_eq!(
        finish(
            &mut approvals,
            &route,
            read,
            get(x.clone()),
            &routes,
            &rules
        ),
        None
    );
    assert!(!approvals.cards.contains_key("x"));
    assert!(approvals.apply_there(A, Update::Changed(Box::new(x))));
    assert!(entry(&approvals, Some(A), "x").observation.is_none());
}

mod ordering;

#[test]
fn legacy_failure_retires_the_route_without_removing_cards() {
    let (mut approvals, routes, rules) = (Approvals::default(), Routes::new(), rules());
    let (x, y) = (grant("x", 100), grant("y", 100));
    assert!(deliver(
        &mut approvals,
        &routes,
        &rules,
        A,
        ReadKind::List,
        list(vec![x.clone()])
    ));
    assert!(deliver(
        &mut approvals,
        &routes,
        &rules,
        B,
        ReadKind::List,
        list(vec![y.clone()])
    ));
    let opening = entry(&approvals, Some(A), "x").opening;
    assert!(approvals.apply_there(A, Update::Failed("read failed".into())));
    let failed = entry(&approvals, Some(A), "x");
    assert!(failed.opening > opening && failed.observation.is_none());
    assert!(entry(&approvals, Some(B), "y").observation.is_some());
    assert_eq!(approvals.cards["x"], x);
    assert_eq!(approvals.cards["y"], y);
    assert_eq!(
        approvals.listed_on(A).unwrap().failed.as_deref(),
        Some("read failed")
    );
}
