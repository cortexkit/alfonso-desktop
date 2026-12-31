use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};

use tokio::{sync::Notify, time::sleep};

use super::{super::super::read_all, *};
use crate::{
    approval_registration::{Keys, LiveRoute, LiveRoutes, Pairing, Rules, Slot},
    fleet_secret_card::{allow_enabled, switched_for_tests},
    wire::{
        conn::{PairedError, PairedFailure, PairedFuture, PairedLink, PairedStream},
        consent::{Approvals, page},
    },
};

const COMPUTER: &str = "test computer";
const FINAL: &str = r#"{"records":[]}"#;
const MORE: &str = r#"{"records":[],"continuation":"next"}"#;

type Reply = Result<Vec<u8>, PairedError>;

#[derive(Default)]
struct Recording {
    calls: Mutex<Vec<(&'static str, Value, Duration)>>,
    replies: Mutex<VecDeque<(Duration, Reply)>>,
    called: Notify,
}

impl PairedLink for Recording {
    fn call(
        &self,
        module: &'static str,
        body: Vec<u8>,
        timeout: Duration,
    ) -> PairedFuture<'_, Reply> {
        let body = serde_json::from_slice(&body).unwrap();
        self.calls.lock().unwrap().push((module, body, timeout));
        self.called.notify_one();
        let (delay, reply) = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .expect("extra call");
        Box::pin(async move {
            if !delay.is_zero() {
                sleep(delay).await;
            }
            reply
        })
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        panic!("a list must not open a watch")
    }
}

impl Recording {
    fn connection(replies: impl IntoIterator<Item = (Duration, Reply)>) -> (Arc<Self>, Conn) {
        let recording = Arc::new(Self {
            replies: Mutex::new(replies.into_iter().collect()),
            ..Self::default()
        });
        let conn = Conn::Paired {
            fingerprint: COMPUTER.into(),
            name: None,
            link: recording.clone(),
        };
        (recording, conn)
    }

    fn with_pages(pages: &[&str]) -> (Arc<Self>, Conn) {
        Self::connection(pages.iter().map(|body| (Duration::ZERO, raw(body))))
    }

    /// Every call was a list page with the features the app declares now:
    /// the fleet cards' features are included only while the app answers them.
    fn assert_calls(&self, continuations: &[Option<Value>]) {
        let features = if allow_enabled() {
            json!([
                "option-group",
                "secret-use-approval",
                "sandbox-escape-approval",
                "vault-access-approval",
                "sandbox-escape-always",
                "transient-preview",
                "transient-preview-once",
                "option-presence",
                "vault-recovery-passkey",
                "grant-card",
                "grant-card-groups",
                "grant-card-secrets",
                "grant-card-batch",
                "flow-install-grants",
                "flow-install-entry-statements",
                "flow-install-fleet-statements",
                "served-time",
                "secret-rule-port",
                "secret-use-envelope",
                "grant-card-alternatives",
                "secret-hour",
                "grant-hour",
                "secret-sign-in",
                "secret-program-input",
                "folder-choice",
                "grant-card-batch-64",
                "option-grant",
                "config-plan",
                "config-plan-files"
            ])
        } else {
            json!([
                "option-group",
                "secret-use-approval",
                "sandbox-escape-approval",
                "vault-access-approval",
                "sandbox-escape-always",
                "transient-preview",
                "transient-preview-once",
                "option-presence",
                "vault-recovery-passkey",
                "grant-card",
                "grant-card-groups",
                "grant-card-secrets",
                "grant-card-batch",
                "flow-install-grants",
                "flow-install-entry-statements",
                "flow-install-fleet-statements",
                "served-time",
                "secret-rule-port",
                "folder-choice",
                "grant-card-batch-64",
                "option-grant",
                "config-plan",
                "config-plan-files"
            ])
        };
        let expected: Vec<_> = continuations
            .iter()
            .map(|next| {
                let mut params = json!({"clientFeatures": features});
                if let Some(next) = next {
                    params["continuation"] = next.clone();
                }
                (
                    "cingulate",
                    json!({"method": "consent.list_pending", "params": params}),
                    Duration::from_secs(20),
                )
            })
            .collect();
        assert_eq!(*self.calls.lock().unwrap(), expected);
    }
}

fn raw(body: &str) -> Reply {
    Ok(body.as_bytes().to_vec())
}

struct Routes(Conn);

impl LiveRoutes for Routes {
    fn here(&self) -> Option<LiveRoute> {
        None
    }

    fn paired(&self, fingerprint: &str) -> Option<LiveRoute> {
        if fingerprint != COMPUTER {
            return None;
        }
        LiveRoute::paired(3, self.0.clone())
    }
}

fn start(conn: &Conn) -> ReadStart {
    let routes = Routes(conn.clone());
    let route = routes.paired(COMPUTER).unwrap();
    let mut rules = Rules::new(Keys {
        approval: Slot::Missing,
        deposit: Slot::Missing,
    });
    rules.pair(Pairing {
        computer: COMPUTER.into(),
        pairing_id: "pairing".into(),
        remote_static_key: "remote key".into(),
        device_key: [1; 32],
    });
    Approvals::default()
        .begin_grant_list(&route, conn, &routes, &rules)
        .unwrap()
        .0
}

async fn run(conn: Conn) -> ReadEvidence {
    let start = start(&conn);
    // Even when this computer cannot approve its own changes, the paired
    // computer's entire list must have the same features as its watch.
    let (_, reply) = read_grant_list(conn, start, Features::default()).await;
    reply.unwrap().evidence
}

#[tokio::test]
async fn checking_a_grant_keeps_the_local_watches_settings_declaration_on_every_page() {
    for option_grants in [false, true] {
        let (link, conn) = Recording::with_pages(&[MORE, FINAL]);
        let declaration = Features {
            settings: true,
            option_grants,
            ..Features::default()
        };
        read_grant_pages(&conn, Instant::now() + call_options().timeout, declaration)
            .await
            .unwrap();
        let calls = link.calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        for (_, body, _) in calls.iter() {
            let features = body["params"]["clientFeatures"].as_array().unwrap();
            assert!(features.contains(&json!("config-plan")));
            assert!(features.contains(&json!("config-plan-files")));
            assert_eq!(features.contains(&json!("option-grant")), option_grants);
        }
    }
}

fn assert_failed(evidence: ReadEvidence, expected: &str) {
    let ReadEvidence::ListFailed(reason) = evidence else {
        panic!("an incomplete list was not rejected");
    };
    assert_eq!(reason, expected);
}

#[tokio::test]
async fn both_readers_keep_the_same_raw_row_facts_across_pages_and_display_order() {
    let unchanged = r#"{"elicitationId":"same","kind":"grant","state":"pending","grant":{}}"#;
    let grant = |deadline| {
        format!(
            r#"{{"elicitationId":"changed","kind":"grant","state":"pending","expiresAtMs":{deadline},"grant":{{}}}}"#
        )
    };
    let skipped = r#"{"elicitationId":"skip","kind":"consent","state":"answered"}"#;
    let first = format!(
        r#"{{"records":[{unchanged},{}],"continuation":"next"}}"#,
        grant(100)
    );
    let last = format!(
        r#"{{"result":{{"records":[{skipped},{unchanged},{}]}}}}"#,
        grant(90)
    );
    let pages = [first.as_str(), last.as_str()];
    let (link, conn) = Recording::with_pages(&pages);
    let ReadEvidence::List(checked) = run(conn).await else {
        panic!("a complete list must return its row facts");
    };
    link.assert_calls(&[None, Some(json!("next"))]);

    let (link, conn) = Recording::with_pages(&pages);
    let ordinary = read_all(&conn, "test", Features::default()).await.unwrap();
    link.assert_calls(&[None, Some(json!("next"))]);

    assert_eq!(ordinary.cards, checked.cards);
    for list in [ordinary, checked] {
        assert_eq!(
            list.cards
                .iter()
                .map(|card| card.id.as_str())
                .collect::<Vec<_>>(),
            ["same", "changed", "same", "changed"]
        );
        assert!(!list.invalidated);
        assert!(list.authoritative("same"));
        assert_eq!(list.conflicts().collect::<Vec<_>>(), ["changed", "skip"]);
    }
    assert_eq!(page(last.as_bytes()).unwrap().2, ["card skip: no options"]);
}

/// Turning the app's answers to fleet cards on adds their features to every
/// page both readers ask for, and changes nothing else about the calls.
#[tokio::test]
async fn both_readers_declare_the_fleet_feature_only_while_the_app_answers_fleet_cards() {
    for on in [false, true] {
        let _set = switched_for_tests(on);
        for grant_reader in [true, false] {
            let (link, conn) = Recording::with_pages(&[MORE, FINAL]);
            if grant_reader {
                assert!(matches!(run(conn).await, ReadEvidence::List(_)));
            } else {
                assert!(
                    read_all(&conn, "test", Features::default())
                        .await
                        .unwrap()
                        .cards
                        .is_empty()
                );
            }
            link.assert_calls(&[None, Some(json!("next"))]);
            let calls = link.calls.lock().unwrap();
            for (_, body, _) in &*calls {
                let features = body["params"]["clientFeatures"].as_array().unwrap();
                assert_eq!(features.len(), if on { 29 } else { 23 });
                assert!(features.contains(&json!("option-grant")));
                assert!(features.contains(&json!("folder-choice")));
                assert!(features.contains(&json!("grant-card-batch-64")));
                assert_eq!(features.contains(&json!("secret-use-envelope")), on);
                assert_eq!(features.contains(&json!("secret-hour")), on);
                assert_eq!(features.contains(&json!("grant-hour")), on);
                assert_eq!(features.contains(&json!("secret-sign-in")), on);
                assert_eq!(features.contains(&json!("secret-program-input")), on);
            }
        }
    }
}

#[tokio::test]
async fn malformed_nonfinal_envelopes_stop_only_the_grant_list() {
    for (malformed, error) in [
        (r#"{"continuation":"next"}"#, "a list page without records"),
        (
            r#"{"result":{"records":[],"unchanged":true,"continuation":"next"}}"#,
            "a conditional reply is not a full list of cards",
        ),
    ] {
        let (cards, next, skipped) = page(malformed.as_bytes()).unwrap();
        assert!(cards.is_empty() && skipped.is_empty());
        assert_eq!(next, Some(json!("next")));

        let (link, conn) = Recording::with_pages(&[malformed]);
        assert_failed(run(conn).await, error);
        link.assert_calls(&[None]);

        let (link, conn) = Recording::with_pages(&[malformed, FINAL]);
        assert!(
            read_all(&conn, "test", Features::default())
                .await
                .unwrap()
                .cards
                .is_empty()
        );
        link.assert_calls(&[None, Some(json!("next"))]);
    }
}

#[tokio::test]
async fn a_continuation_repeating_any_earlier_page_stops_only_the_grant_list() {
    let pages = [
        r#"{"records":[],"continuation":{"a":1,"b":2}}"#,
        MORE,
        r#"{"records":[],"continuation":{"b":2,"a":1}}"#,
    ];
    let (link, conn) = Recording::with_pages(&pages);
    assert_failed(run(conn).await, "a repeated list continuation");
    let mut calls = vec![None, Some(json!({"a":1,"b":2})), Some(json!("next"))];
    link.assert_calls(&calls);

    let pages = [pages[0], pages[1], pages[2], FINAL];
    let (link, conn) = Recording::with_pages(&pages);
    assert!(
        read_all(&conn, "test", Features::default())
            .await
            .unwrap()
            .cards
            .is_empty()
    );
    calls.push(Some(json!({"b":2,"a":1})));
    link.assert_calls(&calls);
}

#[tokio::test]
async fn invalid_continuations_truncated_pages_and_call_failures_discard_partial_lists() {
    for (body, error) in [
        (
            r#"{"records":[],"continuation":{"page":2,"page":3}}"#,
            "a contradictory or unreadable list field",
        ),
        (r#"{"records": ["#, "an unreadable list of cards"),
    ] {
        let (link, conn) = Recording::with_pages(&[MORE, body]);
        assert_failed(run(conn).await, error);
        link.assert_calls(&[None, Some(json!("next"))]);
    }

    let (link, conn) = Recording::connection([
        (Duration::ZERO, raw(MORE)),
        (
            Duration::ZERO,
            Err(PairedError::Failed(PairedFailure::CannotBeReached)),
        ),
    ]);
    assert_failed(run(conn).await, "the pending card list could not be read");
    link.assert_calls(&[None, Some(json!("next"))]);
}

#[tokio::test(start_paused = true)]
async fn the_twenty_second_deadline_is_shared_by_all_pages() {
    let (link, conn) = Recording::connection([
        (Duration::from_secs(12), raw(MORE)),
        (Duration::from_secs(9), raw(FINAL)),
    ]);
    let began = Instant::now();
    assert_failed(run(conn).await, LIST_TIMEOUT);
    assert_eq!(began.elapsed(), Duration::from_secs(20));
    link.assert_calls(&[None, Some(json!("next"))]);
}

#[tokio::test(start_paused = true)]
async fn a_page_returning_at_the_deadline_cannot_start_another_call() {
    let (link, conn) = Recording::connection([(Duration::from_secs(20), raw(MORE))]);
    assert_failed(run(conn).await, LIST_TIMEOUT);
    link.assert_calls(&[None]);
}

#[tokio::test(start_paused = true)]
async fn aborting_a_pending_page_drops_the_list_and_makes_no_more_calls() {
    let (link, conn) = Recording::connection([
        (Duration::ZERO, raw(MORE)),
        (
            Duration::from_secs(10),
            raw(r#"{"records":[],"continuation":"third"}"#),
        ),
    ]);
    let start = start(&conn);
    let task = tokio::spawn(read_grant_list(conn, start, Features::default()));
    while link.calls.lock().unwrap().len() < 2 {
        link.called.notified().await;
    }
    task.abort();
    assert!(task.await.err().unwrap().is_cancelled());
    tokio::time::advance(Duration::from_secs(20)).await;
    link.assert_calls(&[None, Some(json!("next"))]);
}

#[tokio::test]
async fn the_list_cannot_run_on_another_allocation_with_the_same_fingerprint() {
    let (issued, conn) = Recording::with_pages(&[]);
    let start = start(&conn);
    let (other, conn) = Recording::with_pages(&[]);
    let (_, reply) = read_grant_list(conn, start, Features::default()).await;
    assert!(reply.is_none());
    issued.assert_calls(&[]);
    other.assert_calls(&[]);
}
