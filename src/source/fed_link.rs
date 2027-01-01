//! Core's connection to a paired computer (`PairedLink`) over the account's
//! link to it (`alfonso_fed::Link`).
//!
//! The account's link reconnects by itself and says when the computer can't
//! be reached; core decides which operations may be sent over it. This file
//! only translates between the two: errors, watch events and catalog offers.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use alfonso_core::presence_approval::PresenceWatchMode;
use alfonso_core::wire::ChangeOrder;
use alfonso_core::wire::conn::{
    CancelWrite, CatalogKind, CatalogOp, PairedCatalogView, PairedCatalogWatch, PairedError,
    PairedFailure, PairedFuture, PairedLink, PairedStream, PresenceReplyRoute,
};
use alfonso_fed::{CatalogView, CatalogWatch, Link, LinkError, LinkWatch};

pub(crate) struct FedLink(pub(crate) Link);

impl PairedLink for FedLink {
    fn details_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        // Include Third-Party Harnesses in the catalog projection for its
        // read-ahead capability. Observing the existing catalog doesn't send a status request.
        let harness = alfonso_fed::CatalogOp {
            module: "thalamus-harness",
            method: alfonso_core::wire::Op::HarnessStatus.name(),
            kind: alfonso_fed::CatalogKind::Query,
        };
        let operations = CatalogOp::details_offers()
            .map(fed_operation)
            .chain([harness])
            .collect();
        Some(Box::new(Offers(self.0.catalog(operations))))
    }

    fn question_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        let operations = CatalogOp::question_writes()
            .into_iter()
            .map(fed_operation)
            .collect();
        Some(Box::new(Offers(self.0.catalog(operations))))
    }

    fn history_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        let operations = CatalogOp::answer_history().map(fed_operation).into();
        Some(Box::new(Offers(self.0.catalog(operations))))
    }

    fn steps_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        let op = alfonso_core::wire::steps::current::paired_operation();
        Some(Box::new(Offers(self.0.catalog([fed_operation(op)].into()))))
    }

    fn second_key_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        let operations = CatalogOp::second_key().map(fed_operation).into();
        Some(Box::new(Offers(self.0.catalog(operations))))
    }

    fn automation_restore_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        let operations = CatalogOp::automation_restore().map(fed_operation).into();
        Some(Box::new(Offers(self.0.catalog(operations))))
    }

    fn call(
        &self,
        module: &'static str,
        body: Vec<u8>,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        Box::pin(async move {
            self.0
                .call(module, body, deadline)
                .await
                .map_err(paired_error)
        })
    }

    fn watch(
        &self,
        module: &'static str,
        method: &'static str,
        params: Vec<u8>,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        Box::pin(async move {
            let watch = self
                .0
                .watch(module, method, params, deadline)
                .await
                .map_err(paired_error)?;
            Ok(Box::new(Events(watch)) as Box<dyn PairedStream>)
        })
    }

    fn watch_presence(
        &self,
        ready: bool,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        Box::pin(async move {
            let watch = self
                .0
                .watch_presence(ready, deadline)
                .await
                .map_err(paired_error)?;
            Ok(Box::new(Events(watch)) as Box<dyn PairedStream>)
        })
    }

    fn change<'a>(
        &'a self,
        module: &'static str,
        order: ChangeOrder,
        head: Vec<u8>,
        payload: Option<Vec<u8>>,
        deadline: Duration,
        cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        Box::pin(async move {
            self.0
                .change(
                    module,
                    fed_order(order),
                    head,
                    payload,
                    deadline,
                    cancel.wait(),
                )
                .await
                .map_err(paired_error)
        })
    }

    fn answer_presence<'a>(
        &'a self,
        route: &'a PresenceReplyRoute,
        body: Vec<u8>,
        cutoff: Instant,
        cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        Box::pin(async move {
            let route = route
                .for_transport::<alfonso_fed::PresenceReplyRoute>()
                .ok_or(PairedError::NotSent(PairedFailure::CannotBeReached))?;
            self.0
                .answer_presence(route, body, cutoff, cancel.wait())
                .await
                .map_err(paired_error)
        })
    }
}

fn fed_order(order: ChangeOrder) -> alfonso_fed::ChangeOrder {
    match order {
        ChangeOrder::Now => alfonso_fed::ChangeOrder::Now,
        ChangeOrder::InTurn => alfonso_fed::ChangeOrder::InTurn,
    }
}

fn fed_operation(op: CatalogOp) -> alfonso_fed::CatalogOp {
    let kind = match op.kind {
        CatalogKind::Query => alfonso_fed::CatalogKind::Query,
        CatalogKind::Mutate => alfonso_fed::CatalogKind::Mutate,
        CatalogKind::Watch => alfonso_fed::CatalogKind::Watch,
    };
    alfonso_fed::CatalogOp {
        module: op.module,
        method: op.method,
        kind,
    }
}

struct Offers(CatalogWatch);

impl PairedCatalogWatch for Offers {
    fn next(&mut self) -> PairedFuture<'_, Option<Arc<dyn PairedCatalogView>>> {
        Box::pin(async move {
            self.0
                .next()
                .await
                .map(|view| Arc::new(View(view)) as Arc<dyn PairedCatalogView>)
        })
    }
}

struct View(CatalogView);

impl PairedCatalogView for View {
    fn generation(&self) -> u64 {
        self.0.generation()
    }

    fn offers(&self, op: CatalogOp) -> bool {
        self.0.offers(fed_operation(op))
    }

    fn provides(&self, module: &str, capability: &str) -> bool {
        self.0.provides(module, capability)
    }

    fn recheck(&self, required: &[CatalogOp]) -> Result<(), PairedError> {
        let required: Vec<_> = required.iter().copied().map(fed_operation).collect();
        self.0.recheck(&required).map_err(paired_error)
    }

    fn call(
        &self,
        op: CatalogOp,
        body: Vec<u8>,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        Box::pin(async move {
            self.0
                .call(fed_operation(op), body, deadline)
                .await
                .map_err(paired_error)
        })
    }

    fn watch(
        &self,
        op: CatalogOp,
        params: Vec<u8>,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        Box::pin(async move {
            let watch = self
                .0
                .watch(fed_operation(op), params, deadline)
                .await
                .map_err(paired_error)?;
            Ok(Box::new(Events(watch)) as Box<dyn PairedStream>)
        })
    }

    fn change<'a>(
        &'a self,
        op: CatalogOp,
        required: &'a [CatalogOp],
        body: Vec<u8>,
        deadline: Duration,
        cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        Box::pin(async move {
            let required: Vec<_> = required.iter().copied().map(fed_operation).collect();
            self.0
                .change(fed_operation(op), &required, body, deadline, || {
                    cancel.cancelled()
                })
                .await
                .map_err(paired_error)
        })
    }
}

/// A watch's events as core reads them. Core's watch owns this, and this
/// owns the account's watch, so dropping core's watch drops the account's,
/// which asks the other computer to stop it. A read core gives up on loses
/// no event: the account's watch takes nothing until one is ready.
struct Events<W>(W);

/// The one thing the adapter asks of the account's watch.
trait NextEvent: Send {
    fn next_event(&mut self) -> PairedFuture<'_, Option<Result<Vec<u8>, LinkError>>>;

    fn delivered_presence_mode(&self) -> PresenceWatchMode {
        PresenceWatchMode::Shared
    }

    fn presence_reply_route(&self) -> Option<PresenceReplyRoute> {
        None
    }
}

impl NextEvent for LinkWatch {
    fn next_event(&mut self) -> PairedFuture<'_, Option<Result<Vec<u8>, LinkError>>> {
        Box::pin(LinkWatch::next_event(self))
    }

    fn delivered_presence_mode(&self) -> PresenceWatchMode {
        match LinkWatch::delivered_presence_mode(self) {
            Some(alfonso_fed::PresenceWatchMode::Reviews) => PresenceWatchMode::Reviews,
            Some(alfonso_fed::PresenceWatchMode::Targeted) => PresenceWatchMode::Targeted,
            Some(alfonso_fed::PresenceWatchMode::Shared) | None => PresenceWatchMode::Shared,
            Some(alfonso_fed::PresenceWatchMode::TargetedResults) => {
                PresenceWatchMode::TargetedResults
            }
            Some(alfonso_fed::PresenceWatchMode::SharedResults) => PresenceWatchMode::SharedResults,
            Some(alfonso_fed::PresenceWatchMode::ReviewResults) => PresenceWatchMode::ReviewResults,
        }
    }

    fn presence_reply_route(&self) -> Option<PresenceReplyRoute> {
        LinkWatch::presence_reply_route(self).map(PresenceReplyRoute::from_transport)
    }
}

impl<W: NextEvent> PairedStream for Events<W> {
    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
        Box::pin(async move {
            match self.0.next_event().await {
                Some(Ok(event)) => Ok(Some(event)),
                Some(Err(error)) => Err(paired_error(error)),
                None => Ok(None),
            }
        })
    }

    fn delivered_presence_mode(&self) -> PresenceWatchMode {
        self.0.delivered_presence_mode()
    }

    fn presence_reply_route(&self) -> Option<PresenceReplyRoute> {
        self.0.presence_reply_route()
    }
}

/// A refusal keeps the module's code, words and detail. Otherwise core
/// needs to know whether the link ruled out dispatch.
pub(super) fn paired_error(error: LinkError) -> PairedError {
    match error {
        LinkError::Refused {
            code,
            message,
            detail,
        } => PairedError::Refused {
            code,
            message,
            detail: detail.and_then(|text| serde_json::from_slice(&text).ok()),
        },
        LinkError::TimedOut => PairedError::Failed(PairedFailure::TimedOut),
        LinkError::AnswerGone => PairedError::Failed(PairedFailure::AnswerGone),
        LinkError::CannotBeReached => PairedError::Failed(PairedFailure::CannotBeReached),
        LinkError::ReadNotShared => PairedError::NotSent(PairedFailure::ReadNotShared),
        LinkError::OperationNotShared => PairedError::OperationNotShared,
        LinkError::AppTooOld => PairedError::NotSent(PairedFailure::AppTooOld),
        LinkError::ComputerTooOld => PairedError::NotSent(PairedFailure::ComputerTooOld),
        LinkError::NotSentRestoring => PairedError::NotSent(PairedFailure::Restoring),
        LinkError::NotSent { timed_out } => PairedError::NotSent(if timed_out {
            PairedFailure::TimedOut
        } else {
            PairedFailure::CannotBeReached
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use alfonso_core::wire::Op;
    use alfonso_core::wire::conn::{Conn, Watch, Write};
    use serde_json::json;

    use super::*;

    #[test]
    fn a_refusal_keeps_its_code_words_and_detail_and_other_errors_fail() {
        let refused = paired_error(LinkError::Refused {
            code: "not_found".into(),
            message: "No such agent".into(),
            detail: Some(br#"{"agent":"planner"}"#.to_vec()),
        });
        let PairedError::Refused {
            code,
            message,
            detail,
        } = refused
        else {
            panic!("a refusal should stay one");
        };
        assert_eq!(
            (code.as_str(), message.as_str()),
            ("not_found", "No such agent")
        );
        assert_eq!(detail, Some(json!({"agent": "planner"})));
        let unreadable = paired_error(LinkError::Refused {
            code: "x".into(),
            message: String::new(),
            detail: Some(b"not json".to_vec()),
        });
        assert!(matches!(
            unreadable,
            PairedError::Refused { detail: None, .. }
        ));
        assert!(matches!(
            paired_error(LinkError::TimedOut),
            PairedError::Failed(PairedFailure::TimedOut)
        ));
        assert!(matches!(
            paired_error(LinkError::CannotBeReached),
            PairedError::Failed(PairedFailure::CannotBeReached)
        ));
        assert!(matches!(
            paired_error(LinkError::AppTooOld),
            PairedError::NotSent(PairedFailure::AppTooOld)
        ));
        assert!(matches!(
            paired_error(LinkError::ComputerTooOld),
            PairedError::NotSent(PairedFailure::ComputerTooOld)
        ));
        assert_eq!(fed_order(ChangeOrder::Now), alfonso_fed::ChangeOrder::Now);
        assert_eq!(
            fed_order(ChangeOrder::InTurn),
            alfonso_fed::ChangeOrder::InTurn
        );
    }

    #[test]
    fn a_change_whose_answer_is_gone_maps_to_an_outcome_unknown_that_may_have_been_sent() {
        let error = paired_error(LinkError::AnswerGone);
        assert!(matches!(
            error,
            PairedError::Failed(PairedFailure::AnswerGone)
        ));
        let call: subc_client_rs::CallError = error.into();
        assert!(matches!(call, subc_client_rs::CallError::OutcomeUnknown(_)));
        assert!(alfonso_core::wire::maybe_sent(&call));
        assert_eq!(
            alfonso_core::wire::out_of_reach("callosum", &call),
            "The change ran on the other computer, but its answer is missing."
        );
    }

    /// Two events, then pending for ever; it records being dropped.
    struct Held {
        events: Vec<Result<Vec<u8>, LinkError>>,
        dropped: Arc<AtomicBool>,
    }

    impl NextEvent for Held {
        fn next_event(&mut self) -> PairedFuture<'_, Option<Result<Vec<u8>, LinkError>>> {
            if self.events.is_empty() {
                Box::pin(std::future::pending())
            } else {
                let event = self.events.remove(0);
                Box::pin(async move { Some(event) })
            }
        }
    }

    impl Drop for Held {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::SeqCst);
        }
    }

    /// A link whose one watch is `Held`.
    struct OneWatch(std::sync::Mutex<Option<Held>>);

    impl PairedLink for OneWatch {
        fn call(
            &self,
            _: &'static str,
            _: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
            Box::pin(async { Err(PairedError::Failed(PairedFailure::CannotBeReached)) })
        }

        fn watch(
            &self,
            _: &'static str,
            _: &'static str,
            _: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
            let held = self.0.lock().unwrap().take().expect("one watch");
            Box::pin(async move { Ok(Box::new(Events(held)) as Box<dyn PairedStream>) })
        }
    }

    #[tokio::test]
    async fn the_watch_delivers_events_in_order_ends_on_an_error_and_drops_with_cores_watch() {
        let dropped = Arc::new(AtomicBool::new(false));
        let held = Held {
            events: vec![Ok(b"one".to_vec()), Ok(b"two".to_vec())],
            dropped: dropped.clone(),
        };
        let conn = Conn::Paired {
            fingerprint: "workshop".into(),
            name: None,
            link: Arc::new(OneWatch(std::sync::Mutex::new(Some(held)))),
        };
        let mut watch: Watch = conn
            .watch(
                Op::OccipitalChatWatch,
                &json!({"harness": "broca", "session": "ses_1"}),
                Default::default(),
            )
            .await
            .unwrap_or_else(|_| panic!("the watch should open"));
        assert_eq!(watch.next().await, Some(b"one".to_vec()));
        assert!(watch.presence_reply_route().is_none());
        assert_eq!(watch.next().await, Some(b"two".to_vec()));
        // Nothing more has come: a read given up on takes nothing.
        let waited = tokio::time::timeout(Duration::from_millis(20), watch.next()).await;
        assert!(waited.is_err());
        assert!(!dropped.load(Ordering::SeqCst));
        drop(watch);
        assert!(dropped.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn an_error_ends_the_watch_once() {
        let dropped = Arc::new(AtomicBool::new(false));
        let held = Held {
            events: vec![Ok(b"one".to_vec()), Err(LinkError::CannotBeReached)],
            dropped,
        };
        let mut events = Events(held);
        assert_eq!(events.next().await.ok().flatten(), Some(b"one".to_vec()));
        assert!(matches!(
            events.next().await,
            Err(PairedError::Failed(PairedFailure::CannotBeReached))
        ));
    }

    const ANSWER: &[u8] = br#"{"method":"callosum.presence_answer","params":{}}"#;

    struct ReviewLink {
        identity: Arc<()>,
        answers: std::sync::Mutex<Vec<(Vec<u8>, Instant)>>,
        hold_end: bool,
    }

    struct ReviewEvent {
        link: std::sync::Weak<()>,
        watch: Option<Arc<()>>,
        delivered: bool,
        hold_end: bool,
    }

    struct ReviewRoute {
        link: std::sync::Weak<()>,
        watch: std::sync::Weak<()>,
    }

    impl NextEvent for ReviewEvent {
        fn next_event(&mut self) -> PairedFuture<'_, Option<Result<Vec<u8>, LinkError>>> {
            Box::pin(async move {
                if std::mem::replace(&mut self.delivered, true) {
                    if self.hold_end {
                        std::future::pending::<()>().await;
                    }
                    self.watch = None;
                    None
                } else {
                    Some(Ok(b"review event".to_vec()))
                }
            })
        }

        fn delivered_presence_mode(&self) -> PresenceWatchMode {
            if self.delivered {
                PresenceWatchMode::Reviews
            } else {
                PresenceWatchMode::Shared
            }
        }

        fn presence_reply_route(&self) -> Option<PresenceReplyRoute> {
            let watch = self.watch.as_ref().filter(|_| self.delivered)?;
            Some(PresenceReplyRoute::from_transport(ReviewRoute {
                link: self.link.clone(),
                watch: Arc::downgrade(watch),
            }))
        }
    }

    impl PairedLink for ReviewLink {
        fn call(
            &self,
            _: &'static str,
            _: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
            panic!("a review answer must not use a generic call")
        }

        fn change<'a>(
            &'a self,
            _: &'static str,
            _: ChangeOrder,
            _: Vec<u8>,
            _: Option<Vec<u8>>,
            _: Duration,
            _: &'a CancelWrite,
        ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
            panic!("a review answer must not fall back to a generic write")
        }

        fn watch(
            &self,
            _: &'static str,
            _: &'static str,
            _: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
            Box::pin(async move {
                Ok(Box::new(Events(ReviewEvent {
                    link: Arc::downgrade(&self.identity),
                    watch: Some(Arc::new(())),
                    delivered: false,
                    hold_end: self.hold_end,
                })) as Box<dyn PairedStream>)
            })
        }

        fn answer_presence<'a>(
            &'a self,
            route: &'a PresenceReplyRoute,
            body: Vec<u8>,
            cutoff: Instant,
            cancel: &'a CancelWrite,
        ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
            Box::pin(async move {
                if !route.for_transport::<ReviewRoute>().is_some_and(|route| {
                    route.link.ptr_eq(&Arc::downgrade(&self.identity))
                        && route.watch.upgrade().is_some()
                }) || cancel.cancelled()
                {
                    return Err(PairedError::NotSent(PairedFailure::CannotBeReached));
                }
                self.answers.lock().unwrap().push((body, cutoff));
                Ok(b"{}".to_vec())
            })
        }
    }

    #[tokio::test]
    async fn presence_reply_transport_core_watch_and_write_share_only_the_delivered_capability() {
        let link = Arc::new(ReviewLink {
            identity: Arc::new(()),
            answers: Default::default(),
            hold_end: false,
        });
        let wrong_link = Arc::new(ReviewLink {
            identity: Arc::new(()),
            answers: Default::default(),
            hold_end: false,
        });
        let conn = |link: Arc<dyn PairedLink>| Conn::Paired {
            fingerprint: "same-fingerprint".into(),
            name: None,
            link,
        };
        let current = conn(link.clone());
        let mut watch = current
            .watch_presence(true, Default::default())
            .await
            .unwrap();
        assert!(watch.presence_reply_route().is_none());
        assert_eq!(
            watch.next_presence().await,
            Some((PresenceWatchMode::Reviews, b"review event".to_vec()))
        );
        let route = watch
            .presence_reply_route()
            .expect("route travels with the delivered event");
        let cancel = Arc::new(CancelWrite::default());
        let send = Write::new(current, cancel.clone());
        let wrong = Write::new(conn(wrong_link.clone()), cancel.clone());
        let cutoff = Instant::now() + Duration::from_secs(30);

        assert!(matches!(
            wrong.answer_presence(&route, ANSWER.to_vec(), cutoff).await,
            Err(subc_client_rs::CallError::NotSent(_))
        ));
        assert!(matches!(
            send.answer_presence(&route, ANSWER.to_vec(), Instant::now())
                .await,
            Err(subc_client_rs::CallError::NotSent(_))
        ));
        assert_eq!(
            send.answer_presence(&route, ANSWER.to_vec(), cutoff)
                .await
                .unwrap(),
            b"{}"
        );
        let cancelled = Arc::new(CancelWrite::default());
        cancelled.cancel();
        let stopped = Write::new(conn(link.clone()), cancelled);
        assert!(matches!(
            stopped
                .answer_presence(&route, ANSWER.to_vec(), cutoff)
                .await,
            Err(subc_client_rs::CallError::NotSent(_))
        ));
        assert_eq!(watch.next_presence().await, None);
        assert!(watch.presence_reply_route().is_none());
        assert!(matches!(
            send.answer_presence(&route, ANSWER.to_vec(), cutoff).await,
            Err(subc_client_rs::CallError::NotSent(_))
        ));
        assert_eq!(*link.answers.lock().unwrap(), [(ANSWER.to_vec(), cutoff)]);
        assert!(wrong_link.answers.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn presence_reply_transport_core_does_not_expose_a_notice_it_discarded_waiting_for_end() {
        let conn = Conn::Paired {
            fingerprint: "workshop".into(),
            name: None,
            link: Arc::new(ReviewLink {
                identity: Arc::new(()),
                answers: Default::default(),
                hold_end: true,
            }),
        };
        let mut watch = conn.watch_presence(true, Default::default()).await.unwrap();
        tokio::select! {
            biased;
            _ = watch.ended() => panic!("the fake peer hasn't ended its watch"),
            () = std::future::ready(()) => {},
        }
        assert!(watch.presence_reply_route().is_none());
    }
}
