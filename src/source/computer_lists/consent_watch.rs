use std::sync::mpsc::{Receiver, channel};

use alfonso_core::approval_registration::{LiveRoute, LiveRoutes, Pairing};
use alfonso_core::wire::Link;
use alfonso_core::wire::conn::{PairedError, PairedFailure};
use alfonso_core::wire::consent::observation::{ReadKind, ReadStart};
use alfonso_core::wire::consent::{Approvals, Card, Listed, Update};
use serde_json::{Value, json};
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio::task::JoinHandle;

use super::*;
use crate::source::reach::fake::Recorder;
use crate::source::{Change, Out};

const COMPUTER: &str = "workshop";
const WATCH: &str = "consent.watch_pending";
const LIST: &str = "consent.list_pending";
const NOW: i64 = 1_800_000_000_000;
const A: &str = "permission-a";
const B: &str = "permission-b";

fn row(id: &str) -> String {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../fixtures/bot-grants-served-v1/cases.json"
    ))
    .unwrap();
    let mut row =
        vectors["cases"][1]["paired_desktop_list"]["reply"]["result"]["records"][0].clone();
    row["elicitationId"] = json!(id);
    row.to_string()
}

fn list(rows: &[&str], more: bool) -> Vec<u8> {
    let continuation = if more {
        r#", "continuation":"next page""#
    } else {
        ""
    };
    format!(
        r#"{{"result":{{"records":[{}]{continuation}}}}}"#,
        rows.join(",")
    )
    .into_bytes()
}

fn changed(row: &str, cursor: i64) -> String {
    format!(r#"{{"type":"changed","card":{row},"cursor":{cursor}}}"#)
}

fn skipped(id: &str) -> String {
    format!(r#"{{"elicitationId":"{id}","state":"answered"}}"#)
}

fn ordinary(id: &str) -> String {
    format!(r#"{{"elicitationId":"{id}","state":"pending","options":[]}}"#)
}

struct Routes(Conn, u64);

impl LiveRoutes for Routes {
    fn here(&self) -> Option<LiveRoute> {
        None
    }

    fn paired(&self, computer: &str) -> Option<LiveRoute> {
        (computer == COMPUTER).then(|| LiveRoute::paired(self.1, self.0.clone()).unwrap())
    }
}

struct Window {
    data: Data,
    link: Arc<Recorder>,
    routes: Routes,
    events: Option<UnboundedSender<Vec<u8>>>,
    changes: Receiver<Change>,
    wakes: mpsc::UnboundedReceiver<()>,
    task: JoinHandle<()>,
}

impl Window {
    fn new(script: impl FnOnce(&Recorder)) -> Self {
        let link = Recorder::new();
        let events = link.live_events(WATCH);
        script(&link);
        let mut data = Data::new(Link::Connecting);
        let routes = bind(&mut data, &link);
        data.approval_keys.registration.pair(Pairing {
            computer: COMPUTER.into(),
            pairing_id: "pairing".into(),
            remote_static_key: "workshop key".into(),
            device_key: [6; 32],
        });
        let (send, changes) = channel();
        let (wake, wakes) = mpsc::unbounded_channel();
        let out = Out {
            send,
            waker: Arc::new(move || {
                let _ = wake.send(());
            }),
        };
        let deliver = ApprovalWatch::new(&routes.0, routes.1).delivery(out);
        let task = tokio::spawn(consent::watch_on(
            routes.0.clone(),
            consent::Received::default(),
            deliver,
        ));
        Self {
            data,
            link,
            routes,
            events: Some(events),
            changes,
            wakes,
            task,
        }
    }

    fn event(&self, body: &str) {
        self.events
            .as_ref()
            .unwrap()
            .send(body.as_bytes().to_vec())
            .unwrap();
    }

    fn end(&mut self) {
        drop(self.events.take().unwrap());
    }

    async fn wait_for_arrivals(&mut self, count: usize) {
        tokio::time::timeout(Duration::from_secs(3), async {
            for _ in 0..count {
                self.wakes
                    .recv()
                    .await
                    .expect("the watcher woke the window");
            }
        })
        .await
        .expect("watch deliveries arrived without a forwarding task");
    }

    fn drain(&mut self) {
        while let Ok(change) = self.changes.try_recv() {
            (change.apply)(&mut self.data, NOW);
        }
    }

    async fn take(&mut self, count: usize) {
        self.wait_for_arrivals(count).await;
        self.drain();
    }

    fn display(&mut self, rows: &[&str]) {
        let (cards, _, skipped) = consent::page(&list(rows, false)).unwrap();
        assert!(skipped.is_empty());
        self.data
            .approvals
            .apply_there(COMPUTER, Update::All(cards));
    }

    fn start(&self) -> ReadStart {
        let route = self.routes.paired(COMPUTER).unwrap();
        self.data
            .approvals
            .begin_grant_list(
                &route,
                &self.routes.0,
                &self.routes,
                &self.data.approval_keys.registration,
            )
            .unwrap()
            .0
    }

    fn settle(&mut self, start: ReadStart, rows: &[&str]) -> std::collections::BTreeSet<String> {
        let route = self.routes.paired(COMPUTER).unwrap();
        let reply = start.parse_list(&[&list(rows, false)]).unwrap();
        self.data.approvals.settle_grant_list(
            &route,
            start,
            reply,
            &self.routes,
            &self.data.approval_keys.registration,
            NOW,
        )
    }

    fn opening(&self, id: &str) -> Option<u64> {
        let route = self.routes.paired(COMPUTER).unwrap();
        self.data
            .approvals
            .observed_grant(
                &route,
                id,
                &self.routes,
                &self.data.approval_keys.registration,
            )
            .map(|(_, opened)| opened)
    }

    fn shown(&self) -> Display {
        let held = &self.data.approvals;
        Display {
            cards: held.cards.clone(),
            read: held.listed_on(COMPUTER).unwrap().clone(),
            observations: held.observed.clone(),
            sequence: held.observation,
            cards_left: self.data.approval_keys.cards_left.clone(),
        }
    }

    /// A second watch was opened, and no list was asked for beside it. It
    /// starts anew, without the cursor of the first: a permission was pending
    /// or the first one failed, and only a full read proves the cards again.
    async fn assert_reopened(&self) {
        tokio::time::timeout(Duration::from_secs(4), async {
            loop {
                let asked = self.link.asked();
                let watches: Vec<_> = asked.iter().filter(|ask| ask.watch).collect();
                if watches.len() >= 2 {
                    assert_eq!(watches.len(), 2);
                    assert!(watches.iter().all(|ask| ask.method == WATCH && !ask.write));
                    assert_eq!(watches[1].params.get("cursor"), None);
                    assert!(asked.iter().all(|ask| ask.watch));
                    assert!(
                        asked
                            .iter()
                            .all(|ask| !ask.write && matches!(ask.method.as_str(), WATCH | LIST))
                    );
                    return;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the watcher opened again");
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn bind(data: &mut Data, link: &Arc<Recorder>) -> Routes {
    let mut fresh = ComputerBindings::default();
    fresh.resolve([(COMPUTER.into(), link.link())]);
    let number = fresh.get(COMPUTER).unwrap().number;
    *Shown::quiet(&mut data.computer_bindings) = fresh;
    Routes(link.conn(COMPUTER), number)
}

#[derive(Debug, PartialEq)]
struct Display {
    cards: BTreeMap<String, Card>,
    read: Listed,
    observations: BTreeMap<String, u64>,
    sequence: u64,
    cards_left: Vec<(String, String)>,
}

#[tokio::test]
async fn paired_settings_are_requested_on_the_watch_every_page_and_the_receipt_check() {
    let example: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/config-plan-files-v1/paired-desktop-approve.json"
    ))
    .unwrap();
    let row = &example["operator_reads"][0]["reply"]["result"]["records"][0];
    let id = row["elicitationId"].as_str().unwrap();
    let mut window = Window::new(|link| {
        link.reply_when(
            LIST,
            json!({"continuation":"next page"}),
            list(&[&row.to_string()], false),
        );
        link.reply(LIST, list(&[], true));
    });
    window.event(r#"{"type":"reread"}"#);
    window.take(1).await;
    assert!(window.data.approvals.held_on(id, Some(COMPUTER)));
    let listed = &window.data.approvals.cards[id];
    assert!(listed.plan.is_some());
    let (checked, _) = consent::recheck_answer(&window.routes.0, id, consent::Features::default())
        .await
        .unwrap();
    assert_eq!(checked.as_ref(), Some(listed));
    let calls = window.link.asked();
    assert_eq!(calls.len(), 5);
    for (call, expected) in calls.iter().zip([WATCH, LIST, LIST, LIST, LIST]) {
        assert_eq!(call.method, expected);
        assert!(!call.write);
        let features = call.params["clientFeatures"].as_array().unwrap();
        for required in ["config-plan", "config-plan-files"] {
            assert!(
                features.contains(&json!(required)),
                "{} omitted {required}",
                call.method
            );
        }
    }
}

#[tokio::test]
async fn equal_watch_deliveries_preserve_openings_and_advance_display_observations() {
    let a = row(A);
    let b = row(B);
    let sibling = ordinary("new ordinary sibling");
    let mut window = Window::new(|link| {
        link.reply_when(
            LIST,
            json!({"continuation":"next page"}),
            list(&[&a, &b, &sibling], false),
        );
        link.reply(LIST, list(&[&a], true));
    });
    window.display(&[&a, &b]);
    let flight = window.start();
    let marker = window.data.approvals.grant_visit_marker(Some(COMPUTER), A);
    let observation = window.data.approvals.observation;
    window.event(r#"{"type":"reread"}"#);
    window.event(&changed(&a, 2));
    window.take(2).await;
    assert_eq!(window.data.approvals.observation, observation + 2);
    assert!(
        window
            .data
            .approvals
            .cards
            .contains_key("new ordinary sibling")
    );
    assert!(window.opening(A).is_none(), "the watch is not proof");
    assert!(marker == window.data.approvals.grant_visit_marker(Some(COMPUTER), A));
    assert_eq!(window.settle(flight, &[&a, &b]).len(), 2);
    let opening = window.opening(A).unwrap();
    let sibling_opening = window.opening(B).unwrap();
    window.event(r#"{"type":"reread"}"#);
    window.event(&changed(&a, 3));
    window.take(2).await;
    assert_eq!(window.opening(A), Some(opening));
    assert_eq!(window.opening(B), Some(sibling_opening));
    assert_eq!(window.data.approvals.observation, observation + 4);
    assert!(window.data.approval_keys.cards_left.is_empty());
    let asked = window.link.asked();
    assert_eq!(asked.len(), 5);
    assert!(asked.iter().all(|ask| !ask.write));
    assert_eq!(asked[2].params["continuation"], "next page");
    assert_eq!(asked[4].params["continuation"], "next page");
}

/// Two reads of a permission that differ only in when that computer read its
/// clock are one card: the open review stands, and nothing is drawn again.
/// What the watch tells of that clock counts from the app's own.
#[tokio::test]
async fn a_permission_read_again_later_keeps_its_opening_and_draws_nothing() {
    const AHEAD: i64 = 600_000;
    let told = |at: i64| row(A).replacen('{', &format!(r#"{{"servedAtMs":{at},"#), 1);
    let mut window = Window::new(|link| {
        link.reply(LIST, list(&[&told(NOW - AHEAD)], false));
    });
    window.event(r#"{"type":"reread"}"#);
    window.take(1).await;
    assert!(
        window.link.asked()[0].params["clientFeatures"]
            .as_array()
            .unwrap()
            .contains(&json!("served-time"))
    );
    let ahead = window.data.approvals.clock_of(A).our_time(0);
    assert!((AHEAD - 900..=AHEAD).contains(&ahead), "{ahead}");
    // A list read for the review carries a later time than the watch's.
    let observed = window.settle(window.start(), &[&told(NOW - AHEAD + 40)]);
    assert!(observed.contains(A));
    let opening = window.opening(A).unwrap();
    let version = Shown::version(&window.data.approvals);
    window.event(&changed(&told(NOW - AHEAD + 90), 3));
    window.event(r#"{"type":"reread"}"#);
    window.take(2).await;
    assert_eq!(window.opening(A), Some(opening));
    assert_eq!(Shown::version(&window.data.approvals), version);
}

#[tokio::test]
async fn multipage_watch_rows_retire_only_the_unproven_id_or_the_untrusted_route() {
    let a = row(A);
    let b = row(B);
    let added = row("new grant");
    let changed_a = a.replacen('{', "{ ", 1);
    let wrapped = format!(r#"{{"result":{a}}}"#);
    let duplicate = format!(r#"{{"elicitationId":"other",{}"#, &a[1..]);
    let trusted_skip = skipped(A);
    for (second, untrusted) in [
        (vec![changed_a.as_str(), &b], false),
        (vec![&a, &trusted_skip, &b], false),
        (vec![&b, &added], false),
        (vec![&a, &b, "{}"], true),
        (vec![&a, &b, &duplicate], true),
        (vec![&a, &b, &wrapped], true),
    ] {
        for flight in [false, true] {
            let first = if second.contains(&added.as_str()) {
                vec![]
            } else {
                vec![a.as_str()]
            };
            let one = list(&first, true);
            let two = list(&second, false);
            let mut window = Window::new(|link| {
                link.reply_when(LIST, json!({"continuation":"next page"}), two.clone());
                link.reply(LIST, one.clone());
            });
            window.display(&[&a, &b]);
            assert_eq!(window.settle(window.start(), &[&a, &b]).len(), 2);
            let a_marker = window.data.approvals.grant_visit_marker(Some(COMPUTER), A);
            let b_marker = window.data.approvals.grant_visit_marker(Some(COMPUTER), B);
            let out = flight.then(|| window.start());
            let old = window.shown();
            window.event(r#"{"type":"reread"}"#);
            window.take(1).await;

            let mut legacy = Approvals::default();
            legacy.apply_there(COMPUTER, Update::All(old.cards.into_values().collect()));
            let (mut first, _, _) = consent::page(&one).unwrap();
            first.extend(consent::page(&two).unwrap().0);
            legacy.apply_there(COMPUTER, Update::All(first));
            assert_eq!(window.data.approvals.cards, legacy.cards);
            assert_eq!(
                window.data.approvals.listed_on(COMPUTER),
                legacy.listed_on(COMPUTER)
            );
            assert_eq!(window.data.approvals.observation, legacy.observation);
            assert_eq!(window.data.approvals.observed, legacy.observed);
            assert!(window.data.approval_keys.cards_left.is_empty());
            assert!(a_marker != window.data.approvals.grant_visit_marker(Some(COMPUTER), A));
            assert_eq!(
                b_marker != window.data.approvals.grant_visit_marker(Some(COMPUTER), B),
                untrusted
            );
            assert!(window.opening(A).is_none());
            assert_eq!(window.opening(B).is_none(), untrusted);
            if let Some(out) = out {
                let observed = window.settle(out, &[&a, &b]);
                assert!(!observed.contains(A));
                assert_eq!(observed.contains(B), !untrusted);
            }
        }
    }
}

#[tokio::test]
async fn skipped_and_unreadable_watch_items_retire_evidence_without_touching_display() {
    let a = row(A);
    let b = row(B);
    let trusted = changed(&skipped(A), 11);
    let no_identity = changed(r#"{"state":"answered"}"#, 12);
    for (event, retire_a, retire_b) in [
        (trusted.as_str(), true, false),
        (&no_identity, true, true),
        ("{", true, true),
        (r#"{"type":7,"cursor":13}"#, true, true),
        (
            r#"{"type":"changed","type":"future","cursor":13}"#,
            true,
            true,
        ),
        (r#"{"type":"future","cursor":13}"#, false, false),
    ] {
        let mut window = Window::new(|_| {});
        window.display(&[&a, &b]);
        window.event(&changed(&a, 10));
        window.take(1).await;
        assert_eq!(window.settle(window.start(), &[&a, &b]).len(), 2);
        let mut before = window.shown();
        let version = Shown::version(&window.data.approvals);
        let a_marker = window.data.approvals.grant_visit_marker(Some(COMPUTER), A);
        let b_marker = window.data.approvals.grant_visit_marker(Some(COMPUTER), B);
        let out = window.start();
        window.event(event);
        if retire_a {
            window.take(1).await;
        } else {
            // Wait for a later item so the unknown type is tested after the
            // watcher has read it, without advancing the expected cursor.
            window.event(&format!(r#"{{"type":"changed","card":{a}}}"#));
            window.take(1).await;
            before.sequence += 1;
            before.observations.insert(A.into(), before.sequence);
        }
        assert_eq!(window.shown(), before);
        assert_eq!(Shown::version(&window.data.approvals), version);
        assert_eq!(
            a_marker != window.data.approvals.grant_visit_marker(Some(COMPUTER), A),
            retire_a
        );
        assert_eq!(
            b_marker != window.data.approvals.grant_visit_marker(Some(COMPUTER), B),
            retire_b
        );
        let observed = window.settle(out, &[&a, &b]);
        assert_eq!(observed.contains(A), !retire_a);
        assert_eq!(observed.contains(B), !retire_b);
        window.end();
        window.take(1).await;
        window.assert_reopened().await;
        assert_eq!(window.shown(), before);
    }
}

fn refusal() -> PairedError {
    PairedError::Refused {
        code: "elicitation_operator_required".into(),
        message: "not shared".into(),
        detail: None,
    }
}

#[tokio::test]
async fn watch_end_and_refusals_retire_early_but_only_fail_the_display_when_reported() {
    let a = row(A);
    for error in [
        None,
        Some(refusal()),
        Some(PairedError::Failed(PairedFailure::TimedOut)),
    ] {
        let mut window =
            Window::new(|link| link.end_watch(WATCH, error.clone().map_or(Ok(()), Err)));
        window.display(&[&a]);
        window.event(&changed(&a, 21));
        window.take(1).await;
        assert_eq!(window.settle(window.start(), &[&a]).len(), 1);
        let mut before = window.shown();
        let old_opening = window.data.approvals.grant_visit_marker(Some(COMPUTER), A);
        let out = window.start();
        window.end();
        window.take(if error.is_some() { 2 } else { 1 }).await;
        window.assert_reopened().await;
        assert!(old_opening != window.data.approvals.grant_visit_marker(Some(COMPUTER), A));
        assert!(window.opening(A).is_none());
        assert!(window.settle(out, &[&a]).is_empty());
        let failed = window.shown().read.failed;
        assert_eq!(failed.is_some(), error.is_some());
        before.read.failed = failed;
        assert_eq!(window.shown(), before);
    }

    let mut window = Window::new(|link| link.refuse_subscribe(WATCH, refusal()));
    window.display(&[&a]);
    let marker = window.data.approvals.grant_visit_marker(Some(COMPUTER), A);
    window.take(2).await;
    window.assert_reopened().await;
    assert!(
        window
            .data
            .approvals
            .listed_on(COMPUTER)
            .unwrap()
            .failed
            .is_some()
    );
    assert!(marker != window.data.approvals.grant_visit_marker(Some(COMPUTER), A));
}

#[tokio::test]
async fn obsolete_watch_deliveries_cannot_reach_a_replacement_with_the_same_number() {
    let a = row(A);
    for replace in [false, true] {
        let mut window = Window::new(|_| {});
        let number = window.routes.1;
        window.event(&format!(
            r#"{{"type":"removed","elicitation_id":"{A}","cursor":5}}"#
        ));
        window.event("{");
        window.wait_for_arrivals(2).await;
        if replace {
            window.routes = bind(&mut window.data, &Recorder::new());
            assert_eq!(window.routes.1, number);
        } else {
            *Shown::quiet(&mut window.data.computer_bindings) = ComputerBindings::default();
        }
        window.display(&[&a]);
        assert_eq!(window.settle(window.start(), &[&a]).len(), 1);
        let opening = window.opening(A).unwrap();
        let before = window.shown();
        window.drain();
        assert_eq!(window.shown(), before);
        assert_eq!(window.opening(A), Some(opening));
    }
}

#[tokio::test]
async fn current_watch_removal_vetoes_stale_typed_introductions() {
    let a = row(A);
    let b = row(B);
    for kind in [ReadKind::Get(B.into()), ReadKind::List] {
        let mut window = Window::new(|_| {});
        window.display(&[&a]);
        assert_eq!(window.settle(window.start(), &[&a]).len(), 1);
        let route = window.routes.paired(COMPUTER).unwrap();
        let start = window
            .data
            .approvals
            .begin_read(
                &route,
                &window.routes.0,
                kind,
                &window.routes,
                &window.data.approval_keys.registration,
            )
            .unwrap();
        let reply = start
            .parse_get(Some(format!(r#"{{"result":{b}}}"#).as_bytes()))
            .unwrap_or_else(|| start.parse_list(&[&list(&[&a, &b], false)]).unwrap());
        let marker = window.data.approvals.grant_visit_marker(Some(COMPUTER), B);
        window.event(&format!(
            r#"{{"type":"removed","elicitation_id":"{B}","cursor":5}}"#
        ));
        window.take(1).await;
        assert!(marker != window.data.approvals.grant_visit_marker(Some(COMPUTER), B));
        assert_eq!(
            window.data.approval_keys.cards_left,
            [(COMPUTER.into(), B.into())]
        );
        window.data.approvals.apply_observed(
            &route,
            &window.routes.0,
            start,
            reply,
            &window.routes,
            &window.data.approval_keys.registration,
        );
        assert!(!window.data.approvals.cards.contains_key(B));
        assert!(window.opening(B).is_none());
    }
}

#[tokio::test]
async fn a_change_and_reversal_in_one_drain_still_end_the_earlier_opening() {
    let a = row(A);
    let changed_a = a.replacen('{', "{ ", 1);
    let mut window = Window::new(|_| {});
    window.display(&[&a]);
    assert!(window.data.approval_keys.current_device().is_none());
    assert_eq!(window.settle(window.start(), &[&a]).len(), 1);
    let early = window.start();
    let marker = window.data.approvals.grant_visit_marker(Some(COMPUTER), A);
    let before = window.shown();
    window.event(&changed(&changed_a, 1));
    window.event(&changed(&a, 2));
    window.take(2).await;
    assert_eq!(window.shown().cards, before.cards);
    assert_eq!(window.shown().sequence, before.sequence + 2);
    assert!(marker != window.data.approvals.grant_visit_marker(Some(COMPUTER), A));
    assert!(window.opening(A).is_none());
    assert!(window.settle(early, &[&a]).is_empty());
    assert!(window.data.approval_keys.cards_left.is_empty());
}
