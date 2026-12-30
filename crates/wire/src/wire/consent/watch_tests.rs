use std::future::Future;

use tokio::sync::{mpsc, oneshot};

use super::*;
use crate::wire::conn::{PairedError, PairedFuture, PairedLink, PairedStream};

#[test]
fn the_watch_rereads_then_follows_changes_and_removals_by_cursor() {
    let vector = |text: &str| serde_json::from_str::<Value>(text).unwrap();
    let watched = vector(fixture!("consent-watch-pending-v1/live-request.json"));
    assert_eq!(watched["method"], "consent.watch_pending");
    let item = |file: &[u8]| item(file).unwrap();
    assert_eq!(
        item(fixture_bytes!(
            "consent-watch-pending-v1/live-01-reread.json"
        )),
        Item::Reread
    );
    assert_eq!(
        item(fixture_bytes!(
            "consent-watch-pending-v1/stale-cursor-reread.json"
        )),
        Item::Reread
    );
    let mut approvals = Approvals::default();
    approvals.apply(Update::All(Vec::new()));
    let Item::Changed { card, cursor, .. } = item(fixture_bytes!(
        "consent-watch-pending-v1/live-02-created.json"
    )) else {
        panic!("a change")
    };
    approvals.apply(Update::Changed(card));
    assert_eq!(approvals.cards.keys().collect::<Vec<_>>(), ["el_1"]);
    // The cursor is sent back exactly as it came, to replay what was missed.
    let replay = vector(fixture!("consent-watch-pending-v1/replay-request.json"));
    assert_eq!(cursor["instance"], replay["params"]["cursor"]["instance"]);
    let Item::Changed { card, .. } = item(fixture_bytes!(
        "consent-watch-pending-v1/live-03-answered.json"
    )) else {
        panic!("a change")
    };
    approvals.apply(Update::Changed(card));
    assert!(
        approvals.cards.is_empty(),
        "an answered card is no longer waiting"
    );
    let Item::Removed { id, .. } = item(fixture_bytes!(
        "consent-watch-pending-v1/live-06-pruned.json"
    )) else {
        panic!("a removal")
    };
    assert_eq!(id, "el_1");
}

/// Stops between observing the end and checking its terminal result. The
/// paired stream cannot supply the local client's RouteDead error variant.
pub(super) struct HeldEnd {
    resume: oneshot::Receiver<()>,
    local_error: Option<CallError>,
}

impl HeldEnd {
    pub(super) async fn finish(
        self,
        ended: impl Future<Output = Result<(), CallError>>,
    ) -> Result<(), CallError> {
        let _ = self.resume.await;
        let result = ended.await;
        self.local_error.map_or(result, Err)
    }
}

struct Ends(mpsc::UnboundedSender<()>);

impl PairedLink for Ends {
    fn call(
        &self,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        panic!("a watch end does not demand a list")
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        self.0.send(()).unwrap();
        Box::pin(async { Ok(Box::new(End) as Box<dyn PairedStream>) })
    }
}

struct End;

impl PairedStream for End {
    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
        Box::pin(async { Ok(None) })
    }
}

#[tokio::test(start_paused = true)]
async fn retirement_precedes_ended_and_route_dead_does_not_report_a_display_failure() {
    let (release, resume) = oneshot::channel();
    let (send, mut deliveries) = mpsc::unbounded_channel();
    let (open, mut openings) = mpsc::unbounded_channel();
    let task = tokio::spawn(watch_inner(
        Conn::Paired {
            fingerprint: "workshop".into(),
            name: None,
            link: Arc::new(Ends(open)),
        },
        Received::default(),
        move |delivery| send.send(delivery).is_ok(),
        Features::default().for_route(true),
        Some(HeldEnd {
            resume,
            local_error: Some(super::super::route_dead_for_test()),
        }),
    ));
    openings.recv().await.unwrap();
    let retirement = deliveries.recv().await.unwrap();
    assert!(matches!(retirement.event, WatchEvent::Retire(None)));
    let mut approvals = Approvals::default();
    let marker = approvals.grant_visit_marker(None, "waiting");
    assert!(!approvals.apply_watch_delivery(None, None, retirement));
    assert!(marker != approvals.grant_visit_marker(None, "waiting"));
    assert!(approvals.failed.is_none());
    assert!(openings.try_recv().is_err(), "still held before ended()");
    release.send(()).unwrap();
    openings.recv().await.unwrap();
    // The second stream also ends; a Failed delivery from the first would be
    // ahead of the second retirement in the callback's FIFO.
    assert!(matches!(
        deliveries.recv().await.unwrap().event,
        WatchEvent::Retire(None)
    ));
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
}

/* ------------------------------------------- fleet cards' standing */

mod fleet {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;
    use crate::fleet_secret_card::samples::{card, record};

    const PAIRED: &str = "workshop";

    fn v4() -> Value {
        record("local-desktop-v4-get.json")
    }

    fn page(records: &[&Value], next: Option<&str>) -> Vec<u8> {
        let mut body = json!({"result": {"records": records}});
        if let Some(next) = next {
            body["result"]["continuation"] = json!(next);
        }
        serde_json::to_vec(&body).unwrap()
    }

    fn listed(approvals: &mut Approvals, generation: Option<u64>, pages: &[Vec<u8>]) -> bool {
        let pages: Vec<&[u8]> = pages.iter().map(Vec::as_slice).collect();
        let delivery = WatchDelivery::listed_for_tests(&pages, generation).unwrap();
        approvals.apply_watch_delivery_at(None, None, generation, delivery)
    }

    #[test]
    fn a_fleet_card_stands_only_once_listed_over_the_current_generation() {
        let mut approvals = Approvals::default();
        let id = card(&v4()).id;
        // A delivery over no current generation shows the card and serves
        // it as nothing.
        assert!(listed(&mut approvals, None, &[page(&[&v4()], None)]));
        assert!(approvals.cards.contains_key(&id));
        assert_eq!(approvals.fleet_served(&id), None);
        assert!(listed(&mut approvals, Some(4), &[page(&[&v4()], None)]));
        assert_eq!(approvals.fleet_served(&id), Some(4));
        // The same list read again over the same generation changes nothing.
        assert!(!listed(&mut approvals, Some(4), &[page(&[&v4()], None)]));
        assert_eq!(approvals.fleet_served(&id), Some(4));
        // A later generation serves it anew.
        assert!(listed(&mut approvals, Some(5), &[page(&[&v4()], None)]));
        assert_eq!(approvals.fleet_served(&id), Some(5));
        // An ordinary card never stands at all.
        let ordinary = json!({"elicitationId": "plain", "state": "pending", "options": []});
        listed(&mut approvals, Some(5), &[page(&[&v4(), &ordinary], None)]);
        assert_eq!(approvals.fleet_served("plain"), None);
        assert!(approvals.cards.contains_key("plain"));
    }

    #[test]
    fn losing_the_watch_takes_every_fleet_cards_standing_and_only_a_new_list_restores_it() {
        let mut approvals = Approvals::default();
        let id = card(&v4()).id;
        listed(&mut approvals, Some(4), &[page(&[&v4()], None)]);
        let shown = approvals.cards.clone();
        // Lost on the same connection: the card stays shown, and stands no
        // more. Reported as a change, so what was drawn from it is drawn
        // again.
        let lost = WatchDelivery::retired_for_tests(None, Some(4));
        assert!(approvals.apply_watch_delivery_at(None, None, Some(4), lost));
        assert_eq!(approvals.cards, shown);
        assert_eq!(approvals.fleet_served(&id), None);
        // A failed read of the list is a loss too.
        listed(&mut approvals, Some(4), &[page(&[&v4()], None)]);
        assert!(approvals.apply_served(None, Some(4), Update::Failed("unread".into())));
        assert_eq!(approvals.fleet_served(&id), None);
        // A complete new listing with unchanged bytes serves it again.
        assert!(listed(&mut approvals, Some(4), &[page(&[&v4()], None)]));
        assert_eq!(approvals.fleet_served(&id), Some(4));
        // Nothing an ordinary card's loss leaves is reported as a change.
        let mut plain = Approvals::default();
        let lost = WatchDelivery::retired_for_tests(None, Some(4));
        assert!(!plain.apply_watch_delivery_at(None, None, Some(4), lost));
    }

    #[test]
    fn retiring_one_card_leaves_every_other_fleet_card_standing() {
        let mut approvals = Approvals::default();
        let one = v4();
        let mut two = record("local-desktop-local-v2-get.json");
        two["elicitationId"] = json!("el_2");
        listed(&mut approvals, Some(4), &[page(&[&one, &two], None)]);
        let one_id = card(&one).id;
        assert_eq!(approvals.fleet_served("el_2"), Some(4));
        let retired = WatchDelivery::retired_for_tests(Some(&one_id), Some(4));
        assert!(approvals.apply_watch_delivery_at(None, None, Some(4), retired));
        assert_eq!(approvals.fleet_served(&one_id), None);
        assert_eq!(approvals.fleet_served("el_2"), Some(4));
        assert!(approvals.cards.contains_key(&one_id));
        // Delivered again on its own, the retired card stands again.
        assert!(approvals.apply_served(None, Some(4), Update::Changed(Box::new(card(&one)))));
        assert_eq!(approvals.fleet_served(&one_id), Some(4));
        // Removed, it goes with its standing.
        assert!(approvals.apply_served(None, Some(4), Update::Removed(one_id.clone())));
        assert_eq!(approvals.fleet_served(&one_id), None);
        assert_eq!(approvals.fleet_served("el_2"), Some(4));
    }

    #[test]
    fn a_card_listed_twice_on_one_list_stands_on_neither_record() {
        let flat = record("v4-flat-host-get.json");
        assert_eq!(flat["elicitationId"], v4()["elicitationId"]);
        let id = card(&v4()).id;
        for pages in [
            vec![page(&[&v4()], Some("two")), page(&[&flat], None)],
            vec![page(&[&v4()], Some("two")), page(&[&v4()], None)],
            vec![page(&[&v4(), &flat], None)],
        ] {
            let mut approvals = Approvals::default();
            listed(&mut approvals, Some(4), &[page(&[&v4()], None)]);
            assert_eq!(approvals.fleet_served(&id), Some(4));
            assert!(listed(&mut approvals, Some(4), &pages));
            assert!(approvals.cards.contains_key(&id), "still shown");
            assert_eq!(approvals.fleet_served(&id), None);
        }
        // Listed once again, it stands.
        let mut approvals = Approvals::default();
        listed(&mut approvals, Some(4), &[page(&[&flat], None)]);
        assert_eq!(approvals.fleet_served(&id), Some(4));
    }

    #[test]
    fn a_grant_reads_evidence_never_serves_a_fleet_card() {
        // A single delivery carries the grant evidence flag a grant card's
        // reread would; a fleet card stands on being delivered pending over
        // the generation, never on that flag.
        let mut approvals = Approvals::default();
        let fleet = Box::new(card(&v4()));
        let id = fleet.id.clone();
        approvals.apply_watch_event(
            None,
            None,
            WatchEvent::Changed {
                card: fleet.clone(),
                authoritative: true,
            },
        );
        assert_eq!(approvals.fleet_served(&id), None);
        approvals.apply_watch_event_at(
            None,
            None,
            Some(4),
            WatchEvent::Changed {
                card: fleet,
                authoritative: false,
            },
        );
        assert_eq!(approvals.fleet_served(&id), Some(4));
    }

    #[test]
    fn this_computers_list_keeps_an_id_first_and_its_standing() {
        let mut approvals = Approvals::default();
        let id = card(&v4()).id;
        listed(&mut approvals, Some(4), &[page(&[&v4()], None)]);
        // A paired computer lists the same id: skipped, as before.
        let paired =
            WatchDelivery::listed_for_tests(&[page(&[&v4()], None).as_slice()], None).unwrap();
        approvals.apply_watch_delivery_at(Some(PAIRED), None, Some(9), paired);
        assert_eq!(approvals.computer_of(&id), None);
        assert_eq!(approvals.fleet_served(&id), Some(4));
        // Its loss is that computer's: this computer's card keeps standing.
        let lost = WatchDelivery::retired_for_tests(None, None);
        approvals.apply_watch_delivery_at(Some(PAIRED), None, Some(9), lost);
        assert_eq!(approvals.fleet_served(&id), Some(4));
        // Once this computer's list no longer holds it, the paired list's
        // card is shown and stands over its link.
        listed(&mut approvals, Some(4), &[page(&[], None)]);
        let paired =
            WatchDelivery::listed_for_tests(&[page(&[&v4()], None).as_slice()], None).unwrap();
        approvals.apply_watch_delivery_at(Some(PAIRED), None, Some(9), paired);
        assert_eq!(approvals.computer_of(&id), Some(PAIRED));
        assert_eq!(approvals.fleet_served(&id), Some(9));
    }

    /// A paired link whose watch serves the items queued for each opening,
    /// in turn, and whose list answers the pages queued for it.
    #[derive(Default)]
    struct Scripted {
        openings: Mutex<VecDeque<Vec<Vec<u8>>>>,
        pages: Mutex<VecDeque<Vec<u8>>>,
        watched: Mutex<Vec<Value>>,
        opened: Mutex<Option<mpsc::UnboundedSender<()>>>,
    }

    impl PairedLink for Scripted {
        fn call(
            &self,
            _: &'static str,
            _: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
            let page = self.pages.lock().unwrap().pop_front().expect("a list page");
            Box::pin(async move { Ok(page) })
        }

        fn watch(
            &self,
            _: &'static str,
            _: &'static str,
            params: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
            self.watched
                .lock()
                .unwrap()
                .push(serde_json::from_slice(&params).unwrap());
            if let Some(opened) = &*self.opened.lock().unwrap() {
                let _ = opened.send(());
            }
            let items = self
                .openings
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_default();
            Box::pin(async move { Ok(Box::new(Items(items.into())) as Box<dyn PairedStream>) })
        }
    }

    struct Items(VecDeque<Vec<u8>>);

    impl PairedStream for Items {
        fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
            let item = self.0.pop_front();
            Box::pin(async move { Ok(item) })
        }
    }

    /// The cursor each subscription after the first was opened with, when
    /// the first one delivers `items` and ends.
    async fn reopened_with(items: Vec<Vec<u8>>, pages: Vec<Vec<u8>>) -> Vec<Value> {
        reopened_after(items, pages, None).await
    }

    /// The same, when the first one ends with `error`.
    async fn reopened_after(
        items: Vec<Vec<u8>>,
        pages: Vec<Vec<u8>>,
        error: Option<CallError>,
    ) -> Vec<Value> {
        let held = error.map(|error| {
            let (release, resume) = oneshot::channel();
            release.send(()).unwrap();
            HeldEnd {
                resume,
                local_error: Some(error),
            }
        });
        let (open, mut openings) = mpsc::unbounded_channel();
        let link = Arc::new(Scripted {
            openings: Mutex::new(VecDeque::from([items])),
            pages: Mutex::new(pages.into()),
            opened: Mutex::new(Some(open)),
            ..Scripted::default()
        });
        let (send, _deliveries) = mpsc::unbounded_channel();
        let task = tokio::spawn(watch_inner(
            Conn::Paired {
                fingerprint: PAIRED.into(),
                name: None,
                link: link.clone(),
            },
            Received::default(),
            move |delivery| send.send(delivery).is_ok(),
            Features::default().for_route(true),
            held,
        ));
        openings.recv().await.unwrap();
        openings.recv().await.unwrap();
        task.abort();
        let watched = link.watched.lock().unwrap().clone();
        assert_eq!(watched.len(), 2);
        watched
    }

    fn item(value: Value) -> Vec<u8> {
        serde_json::to_vec(&value).unwrap()
    }

    /// A fleet card the watch served stands no more once the watch ends,
    /// before its end is awaited, on the same link and binding.
    #[tokio::test(start_paused = true)]
    async fn a_watch_that_ends_takes_the_standing_before_its_end_is_awaited() {
        let (open, mut openings) = mpsc::unbounded_channel();
        let link = Arc::new(Scripted {
            openings: Mutex::new(VecDeque::from([vec![item(
                json!({"type": "changed", "card": v4(), "cursor": 7}),
            )]])),
            opened: Mutex::new(Some(open)),
            ..Scripted::default()
        });
        let (release, resume) = oneshot::channel();
        let (send, mut deliveries) = mpsc::unbounded_channel();
        let task = tokio::spawn(watch_inner(
            Conn::Paired {
                fingerprint: PAIRED.into(),
                name: None,
                link,
            },
            Received::default(),
            move |delivery| send.send(delivery).is_ok(),
            Features::default().for_route(true),
            Some(HeldEnd {
                resume,
                local_error: None,
            }),
        ));
        openings.recv().await.unwrap();
        let mut approvals = Approvals::default();
        let id = card(&v4()).id;
        let served = deliveries.recv().await.unwrap();
        approvals.apply_watch_delivery_at(Some(PAIRED), None, Some(3), served);
        assert_eq!(approvals.fleet_served(&id), Some(3));
        let retired = deliveries.recv().await.unwrap();
        assert!(matches!(retired.event, WatchEvent::Retire(None)));
        assert!(approvals.apply_watch_delivery_at(Some(PAIRED), None, Some(3), retired));
        assert_eq!(approvals.fleet_served(&id), None);
        assert!(approvals.cards.contains_key(&id), "still shown");
        assert!(openings.try_recv().is_err(), "its end not yet awaited");
        release.send(()).unwrap();
        openings.recv().await.unwrap();
        task.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn a_watch_lost_with_a_fleet_card_pending_subscribes_afresh_without_a_cursor() {
        let fleet = v4();
        let id = card(&fleet).id;
        let ordinary = json!({"elicitationId": "plain", "state": "pending", "options": []});
        // Pending when the watch ends: subscribed again with no cursor, for
        // the fresh full read that alone can serve it again.
        let watched = reopened_with(
            vec![
                item(json!({"type": "reread"})),
                item(json!({"type": "changed", "card": fleet, "cursor": 7})),
            ],
            vec![page(&[], None)],
        )
        .await;
        assert_eq!(watched[1].get("cursor"), None);
        assert_eq!(watched[1]["clientFeatures"], watched[0]["clientFeatures"]);
        // Its last listing removed it: an unaffected watch replays from its
        // cursor, as before.
        let watched = reopened_with(
            vec![
                item(json!({"type": "changed", "card": fleet, "cursor": 7})),
                item(json!({"type": "removed", "elicitation_id": id, "cursor": 8})),
            ],
            vec![],
        )
        .await;
        assert_eq!(watched[1]["cursor"], 8);
        // Only ordinary cards pending: the cursor replay is unchanged.
        let watched = reopened_with(
            vec![item(
                json!({"type": "changed", "card": ordinary, "cursor": 3}),
            )],
            vec![],
        )
        .await;
        assert_eq!(watched[1]["cursor"], 3);
        // A full read listing it pending also counts, after a cursor.
        let watched = reopened_with(
            vec![
                item(json!({"type": "changed", "card": ordinary, "cursor": 3})),
                item(json!({"type": "reread"})),
            ],
            vec![page(&[&fleet], None)],
        )
        .await;
        assert_eq!(watched[1].get("cursor"), None);
    }

    /// Approvals answers a cursor with what changed since and nothing else, and
    /// a permission card can only be answered while the whole list was read
    /// since the watch was last lost. So a watch lost with one pending, or
    /// lost with a failure, subscribes afresh: otherwise every such card
    /// would show without its buttons until Alfonso starts again.
    #[tokio::test(start_paused = true)]
    async fn a_watch_that_lost_the_proof_of_permission_cards_reads_the_list_again() {
        let ordinary = json!({"elicitationId": "plain", "state": "pending", "options": []});
        let ordinary = || item(json!({"type": "changed", "card": ordinary, "cursor": 3}));
        let grants: Value = serde_json::from_str(fixture!("grant-card-v2.3/cases.json")).unwrap();
        let grant = &grants["cases"][2]["get"]["reply"]["result"];
        assert!(card_from_bytes(&item(grant.clone())).unwrap().is_framed());
        let watched = reopened_with(
            vec![item(json!({"type": "changed", "card": grant, "cursor": 7}))],
            vec![],
        )
        .await;
        assert_eq!(watched[1].get("cursor"), None, "one was pending");

        // Nothing but the route went: what was read of the list still counts.
        let gone = Some(super::super::super::route_dead_for_test());
        let watched = reopened_after(vec![ordinary()], vec![], gone).await;
        assert_eq!(watched[1]["cursor"], 3);
        let late = Some(CallError::Module(subc_protocol::ErrorBody::new(
            "internal_error",
            "too late",
        )));
        let watched = reopened_after(vec![ordinary()], vec![], late).await;
        assert_eq!(watched[1].get("cursor"), None, "it ended with a failure");

        // The full read itself failed, which the watch asks for only once.
        let watched = reopened_with(
            vec![ordinary(), item(json!({"type": "reread"}))],
            vec![b"not a list".to_vec()],
        )
        .await;
        assert_eq!(watched[1].get("cursor"), None, "the list couldn't be read");
    }

    /// A route over a fresh link allocation of paired computer [`PAIRED`]
    /// under binding `number`. The link is never called.
    fn paired_route(number: u64) -> crate::approval_registration::LiveRoute {
        let (ends, _) = mpsc::unbounded_channel();
        crate::approval_registration::LiveRoute::paired(
            number,
            Conn::Paired {
                fingerprint: PAIRED.into(),
                name: None,
                link: Arc::new(Ends(ends)),
            },
        )
        .unwrap()
    }

    fn delivered(
        approvals: &mut Approvals,
        route: &crate::approval_registration::LiveRoute,
        event: WatchEvent,
    ) -> bool {
        delivered_at(approvals, route, event, 0)
    }

    /// The same, marked as arriving at `received`.
    fn delivered_at(
        approvals: &mut Approvals,
        route: &crate::approval_registration::LiveRoute,
        event: WatchEvent,
        received: u64,
    ) -> bool {
        approvals.apply_paired_watch_delivery(
            route,
            None,
            WatchDelivery {
                event,
                epoch: None,
                received,
                clock: None,
            },
        )
    }

    fn all(records: &[&Value]) -> WatchEvent {
        let page = page(records, None);
        WatchDelivery::listed_for_tests(&[page.as_slice()], None)
            .unwrap()
            .event
    }

    fn changed(record: &Value) -> WatchEvent {
        WatchEvent::Changed {
            card: Box::new(card(record)),
            authoritative: false,
        }
    }

    /// Each delivery that covers a captured card marks it with when that
    /// delivery arrived, even when the capture itself stays as it was; a
    /// delivery about another card leaves the mark, and a removal takes
    /// capture and mark together. Only a later mark is news.
    #[test]
    fn a_delivery_covering_a_captured_card_marks_when_it_arrived() {
        let mut approvals = Approvals::default();
        let route = paired_route(4);
        let id = card(&v4()).id;
        assert!(delivered_at(&mut approvals, &route, all(&[&v4()]), 2));
        let (served, mark) = approvals.fleet_paired_shown(&id).unwrap();
        let observation = served.observation();
        assert_eq!(mark, 2);
        assert!(
            !delivered_at(&mut approvals, &route, all(&[&v4()]), 2),
            "nothing new"
        );
        assert!(
            delivered_at(&mut approvals, &route, changed(&v4()), 5),
            "shown again later"
        );
        let (served, mark) = approvals.fleet_paired_shown(&id).unwrap();
        assert_eq!(
            (served.observation(), mark),
            (observation, 5),
            "one capture"
        );
        let mut other = v4();
        other["elicitationId"] = json!("another");
        delivered_at(&mut approvals, &route, changed(&other), 9);
        assert_eq!(approvals.fleet_paired_shown(&id).unwrap().1, 5);
        delivered_at(&mut approvals, &route, WatchEvent::Removed(id.clone()), 10);
        assert!(approvals.fleet_paired_shown(&id).is_none());
        assert!(approvals.fleet_paired_shown("another").is_some());
    }

    /// A paired link whose watch serves what a test sends it, and whose
    /// list read is told to the test and then waits for its release.
    struct Gated {
        items: Mutex<Option<mpsc::UnboundedReceiver<Vec<u8>>>>,
        asked: mpsc::UnboundedSender<()>,
        released: Mutex<Option<oneshot::Receiver<()>>>,
        page: Vec<u8>,
    }

    impl PairedLink for Gated {
        fn call(
            &self,
            _: &'static str,
            _: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
            let released = self.released.lock().unwrap().take();
            let _ = self.asked.send(());
            let page = self.page.clone();
            Box::pin(async move {
                if let Some(released) = released {
                    let _ = released.await;
                }
                Ok(page)
            })
        }

        fn watch(
            &self,
            _: &'static str,
            _: &'static str,
            _: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
            let items = self.items.lock().unwrap().take().expect("one watch");
            Box::pin(async move { Ok(Box::new(Streamed(items)) as Box<dyn PairedStream>) })
        }
    }

    struct Streamed(mpsc::UnboundedReceiver<Vec<u8>>);

    impl PairedStream for Streamed {
        fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
            Box::pin(async move { Ok(self.0.recv().await) })
        }
    }

    /// A watch delivery is marked when its item arrives, and a full list
    /// before its read is asked for: a reply received while that read is
    /// on its way is newer than the list, however late the list lands, and
    /// an item that arrives after the reply is newer than the reply.
    #[tokio::test(start_paused = true)]
    async fn a_delivery_is_marked_when_its_item_arrives_not_when_its_list_lands() {
        let order = Received::default();
        let (asked, mut list_asked) = mpsc::unbounded_channel();
        let (release, released) = oneshot::channel();
        let (next, items) = mpsc::unbounded_channel();
        let link = Arc::new(Gated {
            items: Mutex::new(Some(items)),
            asked,
            released: Mutex::new(Some(released)),
            page: page(&[&v4()], None),
        });
        let (send, mut deliveries) = mpsc::unbounded_channel();
        let task = tokio::spawn(watch_inner(
            Conn::Paired {
                fingerprint: PAIRED.into(),
                name: None,
                link,
            },
            order.clone(),
            move |delivery| send.send(delivery).is_ok(),
            Features::default().for_route(true),
            None,
        ));
        next.send(item(json!({"type": "reread"}))).unwrap();
        list_asked.recv().await.unwrap();
        let reply = order.reply();
        release.send(()).unwrap();
        let listed = deliveries.recv().await.unwrap();
        assert!(matches!(listed.event, WatchEvent::All(_)));
        assert!(
            listed.received() <= reply,
            "the list is older than the reply"
        );
        next.send(item(json!({"type": "changed", "card": v4(), "cursor": 1})))
            .unwrap();
        let changed = deliveries.recv().await.unwrap();
        assert!(matches!(changed.event, WatchEvent::Changed { .. }));
        assert!(changed.received() > reply, "newer than the reply");
        task.abort();
    }

    /// Keeps `now`, the capture held after a change, checking it is none of
    /// those `seen` before and newer than each.
    fn fresh(seen: &mut Vec<paired::Served>, now: Option<paired::Served>, why: &str) {
        let now = now.unwrap_or_else(|| panic!("{why}: no capture"));
        assert!(
            seen.iter()
                .all(|before| *before != now && before.observation() < now.observation()),
            "{why}: an earlier capture"
        );
        seen.push(now);
    }

    /// A paired computer's watch delivery keeps, for each fleet card it
    /// serves, the link it came over and an observation of its own. The
    /// same filing over the same link keeps that capture; a card changed
    /// in place, served afresh after a loss or a removal, or served over a
    /// link that replaced the first under the same number is captured
    /// anew, never as an earlier capture, even when it reads the same
    /// again. A card listed twice, or no longer served, has none, and this
    /// computer's own list captures nothing.
    #[test]
    fn a_paired_delivery_captures_its_link_and_a_new_observation_for_each_fresh_standing() {
        let mut approvals = Approvals::default();
        let one = v4();
        let id = card(&one).id;
        let route = paired_route(3);
        let captured = |approvals: &Approvals| approvals.fleet_paired_served(&id).cloned();
        assert!(delivered(&mut approvals, &route, all(&[&one])));
        let mut seen = Vec::new();
        fresh(&mut seen, captured(&approvals), "captured at delivery");
        // The same list again over the same link keeps the very capture.
        assert!(!delivered(&mut approvals, &route, all(&[&one])));
        assert!(captured(&approvals) == seen.last().cloned());
        // Changed in place under the same id, and changed back.
        let mut edited = one.clone();
        edited["noAnswer"] = json!("Declined when no answer comes.");
        delivered(&mut approvals, &route, changed(&edited));
        fresh(&mut seen, captured(&approvals), "changed in place");
        delivered(&mut approvals, &route, changed(&one));
        fresh(&mut seen, captured(&approvals), "changed back");
        // Lost on the same link: shown, and captured as nothing.
        assert!(delivered(&mut approvals, &route, WatchEvent::Retire(None)));
        assert!(approvals.cards.contains_key(&id));
        assert!(captured(&approvals).is_none(), "lost");
        delivered(&mut approvals, &route, all(&[&one]));
        fresh(
            &mut seen,
            captured(&approvals),
            "a complete new listing after a loss",
        );
        // Removed, then restored.
        delivered(&mut approvals, &route, WatchEvent::Removed(id.clone()));
        assert!(captured(&approvals).is_none(), "removed");
        delivered(&mut approvals, &route, changed(&one));
        fresh(&mut seen, captured(&approvals), "restored");
        // Listed twice in one observation.
        delivered(&mut approvals, &route, all(&[&one, &one]));
        assert!(captured(&approvals).is_none(), "listed twice");
        delivered(&mut approvals, &route, all(&[&one]));
        fresh(&mut seen, captured(&approvals), "listed once again");
        // A link that replaced the first under the same binding number.
        let replaced = paired_route(3);
        delivered(&mut approvals, &replaced, all(&[&one]));
        fresh(
            &mut seen,
            captured(&approvals),
            "another link at the same number",
        );
        assert!(!delivered(&mut approvals, &replaced, all(&[&one])));
        // This computer's own list serves its card but captures nothing.
        let mut local = Approvals::default();
        listed(&mut local, Some(4), &[page(&[&one], None)]);
        assert_eq!(local.fleet_served(&id), Some(4));
        assert!(local.fleet_paired_served(&id).is_none());
    }

    /// A delivery over a link that replaced the one a card was served
    /// over, at the same binding number or another, ends that card's
    /// standing and captures it as nothing, though it stays shown. Only a
    /// delivery that covers the card itself, a full list or its own pending
    /// update, serves and captures it again; one about another card, or a
    /// removal, vouches for no card it doesn't name. A delivery over the
    /// old link after that regains nothing by an unrelated event either.
    #[test]
    fn only_a_delivery_covering_a_card_captures_it_and_a_replacement_link_ends_the_rest() {
        let one = v4();
        let id = card(&one).id;
        let mut two = record("local-desktop-local-v2-get.json");
        two["elicitationId"] = json!("el_2");
        let removed = || WatchEvent::Removed("another".into());
        // On the same link, a card changed outside the watch (as an
        // ordinary answer's reread does) is vouched for by no delivery
        // about another card.
        let mut approvals = Approvals::default();
        let route = paired_route(3);
        delivered(&mut approvals, &route, all(&[&one]));
        let mut edited = one.clone();
        edited["noAnswer"] = json!("Declined when no answer comes.");
        assert!(approvals.refresh(Some(PAIRED), Box::new(card(&edited))));
        delivered(&mut approvals, &route, changed(&two));
        assert!(
            !approvals
                .fleet_paired_served(&id)
                .is_some_and(|served| served.serves(&card(&edited), &route)),
            "a delivery about another card vouched for an edit outside the watch"
        );
        for number in [3, 4] {
            let mut approvals = Approvals::default();
            let route = paired_route(3);
            let replacement = paired_route(number);
            delivered(&mut approvals, &route, all(&[&one]));
            let served = |approvals: &Approvals, over: &crate::approval_registration::LiveRoute| {
                approvals
                    .fleet_paired_served(&id)
                    .is_some_and(|served| served.serves(&card(&one), over))
            };
            assert!(served(&approvals, &route) && !served(&approvals, &replacement));
            // An unrelated removal over the replacement: shown, unserved.
            assert!(delivered(&mut approvals, &replacement, removed()));
            assert!(approvals.cards.contains_key(&id), "{number}: still shown");
            assert!(
                approvals.fleet_paired_served(&id).is_none(),
                "{number}: an unrelated removal vouched for the retained card"
            );
            assert_eq!(approvals.fleet_served(&id), None, "{number}");
            // Another card's own update over the replacement captures only it.
            delivered(&mut approvals, &replacement, changed(&two));
            assert!(approvals.fleet_paired_served(&id).is_none(), "{number}");
            assert!(
                approvals
                    .fleet_paired_served("el_2")
                    .is_some_and(|served| served.serves(&card(&two), &replacement)),
                "{number}: the card the update names"
            );
            // A full list covering it serves it over the replacement alone.
            delivered(&mut approvals, &replacement, all(&[&one, &two]));
            assert!(served(&approvals, &replacement), "{number}: listed again");
            assert!(!served(&approvals, &route), "{number}");
            // The old link regains nothing by an unrelated event.
            delivered(&mut approvals, &route, removed());
            assert!(approvals.fleet_paired_served(&id).is_none(), "{number}");
            delivered(&mut approvals, &route, changed(&two));
            assert!(
                approvals.fleet_paired_served(&id).is_none(),
                "{number}: the old link regained the card"
            );
            assert!(approvals.cards.contains_key(&id), "{number}: still shown");
        }
    }
}

/// A link whose watches never end and record what each asked for.
struct Asking(mpsc::UnboundedSender<Value>);

struct Silent;

impl PairedStream for Silent {
    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
        Box::pin(std::future::pending())
    }
}

impl PairedLink for Asking {
    fn call(
        &self,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        unreachable!("nothing asks for the list")
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        params: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        self.0
            .send(serde_json::from_slice(&params).unwrap())
            .unwrap();
        Box::pin(async { Ok(Box::new(Silent) as Box<dyn PairedStream>) })
    }
}

/// This computer's list asks for settings cards only while it is told to,
/// and reads afresh, from no cursor, each time that changes.
#[tokio::test(start_paused = true)]
async fn the_list_here_asks_for_settings_cards_while_they_can_be_approved_here() {
    let (open, mut openings) = mpsc::unbounded_channel();
    let (asks, settings) = tokio::sync::watch::channel(Features::default());
    let (send, mut deliveries) = mpsc::unbounded_channel();
    let conn = Conn::Paired {
        fingerprint: "stands-in-for-this-computer".into(),
        name: None,
        link: Arc::new(Asking(open)),
    };
    let task = tokio::spawn(watch_here(
        conn,
        Received::default(),
        settings,
        move |delivery, _| send.send(delivery).is_ok(),
    ));
    let feature = crate::settings_card_approval::FEATURE;
    for (revision, on, joined) in [
        (0, false, false),
        (0, true, false),
        (1, true, true),
        (2, true, false),
        (2, false, false),
    ] {
        let declaration = Features {
            settings: on,
            option_grants: joined,
            revision,
            ..Features::default()
        };
        asks.send_replace(declaration);
        let mut asked = openings.recv().await.unwrap();
        // The first watch may have opened before it was told anything.
        while asked["clientFeatures"] != serde_json::json!(features_on(declaration)) {
            asked = openings.recv().await.unwrap();
        }
        let features = asked["clientFeatures"].as_array().unwrap();
        assert_eq!(features.iter().any(|one| one == feature), on);
        assert_eq!(
            features
                .iter()
                .any(|one| one == crate::permission_sign::answer::FEATURE),
            joined
        );
        assert!(asked.get("cursor").is_none());
    }
    let retired = deliveries.recv().await.unwrap();
    assert!(matches!(retired.event, WatchEvent::Retire(None)));
    // The local capability must not be baked into the common features.
    assert!(!list_features().contains(&feature));
    assert!(features_on(Features::default().for_route(true)).contains(&feature));
    drop(asks);
    task.await.unwrap();
}

/// This computer's list, its watch and the read after an answer ask for the
/// parts of a settings plan beside its changes exactly while that is on, and
/// never without asking for settings cards.
#[test]
fn a_list_asks_for_a_settings_plans_files_only_while_that_is_on() {
    use crate::settings_card_approval::{FEATURE, FILES_FEATURE, with_files_feature};
    for on in [false, true] {
        with_files_feature(on, || {
            let expected: &[&str] = if on {
                &[FEATURE, FILES_FEATURE]
            } else {
                &[FEATURE]
            };
            let declaration = Features {
                settings: true,
                ..Features::default()
            };
            let asked = features_on(declaration);
            assert_eq!(
                asked.strip_prefix(features_on(Features::default()).as_slice()),
                Some(expected)
            );
            assert_eq!(
                watch_params(None, declaration)["clientFeatures"],
                serde_json::json!(asked)
            );
        });
    }
}
