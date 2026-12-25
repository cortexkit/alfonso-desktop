//! A folder job a Projects form starts on the paired computer it names,
//! and the reads and the cancel that follow it, replayed from that
//! computer's recorded replies through the offers seen there.

use std::collections::VecDeque;

use serde_json::{Value, json};

use super::*;
use crate::wire::projects::folder_jobs::{
    AddRefusal, Answer, Cursor, JobState, Lost, Route, Source, Started, folder_add,
};

const ENTORHINAL: &str = "entorhinal";

fn offer(method: &'static str, kind: CatalogKind) -> CatalogOp {
    CatalogOp {
        module: ENTORHINAL,
        method,
        kind,
    }
}

fn add() -> CatalogOp {
    offer("project.folder_add", CatalogKind::Mutate)
}

fn job() -> CatalogOp {
    offer("project.folder_job", CatalogKind::Query)
}

fn watch() -> CatalogOp {
    offer("project.folder_jobs_watch", CatalogKind::Watch)
}

fn cancel() -> CatalogOp {
    offer("project.folder_cancel", CatalogKind::Mutate)
}

fn all_four() -> Vec<CatalogOp> {
    vec![add(), job(), watch(), cancel()]
}

#[derive(Debug, PartialEq)]
enum Sent {
    Change {
        op: CatalogOp,
        required: Vec<CatalogOp>,
        body: Value,
    },
    Call {
        op: CatalogOp,
        body: Value,
    },
    Watch {
        op: CatalogOp,
        params: Value,
    },
}

/// A paired computer's offers. Like the link, it sends a request only
/// while every operation it needs is offered with its kind, and otherwise
/// refuses it unsent. It answers from queues and records what it sent.
#[derive(Default)]
struct Offers {
    offered: Vec<CatalogOp>,
    sent: Mutex<Vec<Sent>>,
    replies: Mutex<VecDeque<Result<Vec<u8>, PairedError>>>,
    frames: Mutex<VecDeque<Vec<u8>>>,
}

impl Offers {
    fn of(offered: Vec<CatalogOp>) -> Self {
        Self {
            offered,
            ..Default::default()
        }
    }

    fn answering(self, replies: impl IntoIterator<Item = Result<Vec<u8>, PairedError>>) -> Self {
        *self.replies.lock().unwrap() = replies.into_iter().collect();
        self
    }

    fn all(&self, ops: &[CatalogOp]) -> Result<(), PairedError> {
        if ops.iter().all(|op| self.offered.contains(op)) {
            Ok(())
        } else {
            Err(PairedError::OperationNotShared)
        }
    }

    fn reply(&self) -> Result<Vec<u8>, PairedError> {
        self.replies
            .lock()
            .unwrap()
            .pop_front()
            .expect("a reply for every request sent")
    }

    fn sent(&self) -> Vec<Sent> {
        std::mem::take(&mut *self.sent.lock().unwrap())
    }
}

struct Frames(VecDeque<Vec<u8>>);

impl PairedStream for Frames {
    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
        let frame = self.0.pop_front();
        Box::pin(async { Ok(frame) })
    }
}

fn parsed(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

impl PairedCatalogView for Offers {
    fn generation(&self) -> u64 {
        1
    }

    fn offers(&self, op: CatalogOp) -> bool {
        self.offered.contains(&op)
    }

    fn recheck(&self, required: &[CatalogOp]) -> Result<(), PairedError> {
        self.all(required)
    }

    fn call(
        &self,
        op: CatalogOp,
        body: Vec<u8>,
        _deadline: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        let result = self.all(&[op]).and_then(|()| {
            let body = parsed(&body);
            self.sent.lock().unwrap().push(Sent::Call { op, body });
            self.reply()
        });
        Box::pin(async { result })
    }

    fn watch(
        &self,
        op: CatalogOp,
        params: Vec<u8>,
        _deadline: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        let result = self.all(&[op]).map(|()| {
            let params = parsed(&params);
            self.sent.lock().unwrap().push(Sent::Watch { op, params });
            let frames = std::mem::take(&mut *self.frames.lock().unwrap());
            Box::new(Frames(frames)) as Box<dyn PairedStream>
        });
        Box::pin(async { result })
    }

    fn change<'a>(
        &'a self,
        op: CatalogOp,
        required: &'a [CatalogOp],
        body: Vec<u8>,
        _deadline: Duration,
        _cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        let result = self
            .all(&[op])
            .and_then(|()| self.all(required))
            .and_then(|()| {
                let body = parsed(&body);
                let required = required.to_vec();
                self.sent
                    .lock()
                    .unwrap()
                    .push(Sent::Change { op, required, body });
                self.reply()
            });
        Box::pin(async { result })
    }
}

/// The offers seen on the link a form was reviewed on, and that link.
fn observed(view: &Arc<Offers>) -> (DetailsCatalog, Binding) {
    let current = binding(Arc::new(Fake::default()), 42);
    let catalog = DetailsCatalog {
        binding: current.clone(),
        view: Some(view.clone()),
    };
    (catalog, current)
}

fn rows(text: &str) -> Vec<Value> {
    serde_json::from_str(text).unwrap()
}

/// A recorded reply as the link hands it over.
fn reply(row: &Value) -> Result<Vec<u8>, PairedError> {
    let reply = &row["reply"];
    match reply.get("code") {
        None => Ok(serde_json::to_vec(reply).unwrap()),
        Some(code) => Err(PairedError::Refused {
            code: code.as_str().unwrap().into(),
            message: reply["message"].as_str().unwrap().into(),
            detail: None,
        }),
    }
}

fn recorded_github() -> Vec<Value> {
    rows(fixture!("project-folder-v1.4/github.json"))
}

/// The recorded GitHub start, as the app builds it.
fn github_start() -> crate::wire::projects::folder_jobs::AddRequest {
    folder_add(
        "wk-folder",
        "GitHub",
        Source::Github {
            installation_id: 1,
            repository: "Example/checkout",
        },
        "GitHub",
    )
}

fn request_of(row: &Value) -> Value {
    json!({"method": row["op"], "params": row["request"]})
}

#[tokio::test]
async fn a_job_starts_once_on_the_named_computer_while_it_offers_all_four() {
    let rows = recorded_github();
    let view = Arc::new(Offers::of(all_four()).answering([reply(&rows[0]), reply(&rows[1])]));
    let (catalog, current) = observed(&view);
    assert_eq!(catalog.folder_jobs(&current), Offer::Shared);
    let route = Route::Paired {
        catalog: &catalog,
        binding: &current,
    };
    assert_eq!(
        route.add(&github_start(), &CancelWrite::default()).await,
        Answer::Reply(Started {
            job_id: "folder-fixture-01".into()
        })
    );
    assert_eq!(
        view.sent(),
        [Sent::Change {
            op: add(),
            required: all_four(),
            body: request_of(&rows[0]),
        }]
    );
    let Answer::Reply(status) = route.job("folder-fixture-01").await else {
        panic!("the recorded status didn't read");
    };
    assert!(matches!(status.state, JobState::Done(_)));
    assert_eq!(
        view.sent(),
        [Sent::Call {
            op: job(),
            body: request_of(&rows[1]),
        }]
    );
}

#[tokio::test]
async fn a_cancel_and_the_notices_go_once_each_to_the_same_computer() {
    let recorded = rows(fixture!("project-folder-v1.4/cancel.json"));
    let view = Arc::new(Offers::of(all_four()).answering([reply(&recorded[2])]));
    let watched = rows(fixture!("project-folder-v1.4/watch.json"));
    *view.frames.lock().unwrap() = watched[0]["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|frame| serde_json::to_vec(&frame["body"]).unwrap())
        .collect();
    let (catalog, current) = observed(&view);
    let route = Route::Paired {
        catalog: &catalog,
        binding: &current,
    };
    let Answer::Reply(status) = route
        .cancel("folder-fixture-06", &CancelWrite::default())
        .await
    else {
        panic!("the recorded cancel didn't read");
    };
    assert_eq!(status.state, JobState::Cancelled);
    assert_eq!(
        view.sent(),
        [Sent::Change {
            op: cancel(),
            required: all_four(),
            body: request_of(&recorded[2]),
        }]
    );

    let mut notices = route.watch().await.expect("the watch opens");
    let mut seen = vec![];
    while let Some(cursor) = notices.next().await.expect("a clean end") {
        seen.push(cursor);
    }
    let cursor = |seq| Cursor {
        incarnation: "folder-fixture-incarnation".into(),
        seq,
    };
    assert_eq!(seen, [cursor(0), cursor(1)]);
    assert_eq!(
        view.sent(),
        [Sent::Watch {
            op: watch(),
            params: watched[0]["request"].clone(),
        }]
    );
}

#[tokio::test]
async fn a_missing_or_wrong_kind_companion_leaves_add_unoffered_and_unsent() {
    use CatalogKind::*;
    let wrong_kind = |op: CatalogOp| {
        [Query, Mutate, Watch]
            .into_iter()
            .filter(move |&kind| kind != op.kind)
            .map(move |kind| CatalogOp { kind, ..op })
    };
    let mut cases = vec![];
    for companion in [job(), watch(), cancel(), add()] {
        let others: Vec<_> = all_four()
            .into_iter()
            .filter(|op| *op != companion)
            .collect();
        cases.push(others.clone());
        for wrong in wrong_kind(companion) {
            let mut offered = others.clone();
            offered.push(wrong);
            cases.push(offered);
        }
    }
    // The same methods offered by another module are not these.
    cases.push(
        all_four()
            .into_iter()
            .map(|op| CatalogOp {
                module: "prefrontal",
                ..op
            })
            .collect(),
    );
    assert_eq!(cases.len(), 13);
    for offered in cases {
        let view = Arc::new(Offers::of(offered.clone()));
        let (catalog, current) = observed(&view);
        assert_eq!(catalog.folder_jobs(&current), Offer::Absent, "{offered:?}");
        let route = Route::Paired {
            catalog: &catalog,
            binding: &current,
        };
        assert_eq!(
            route.add(&github_start(), &CancelWrite::default()).await,
            Answer::Lost(Lost::NotSent),
            "{offered:?}"
        );
        assert!(view.sent().is_empty(), "{offered:?}");
    }
}

#[tokio::test]
async fn without_a_change_offered_only_cancel_is_withdrawn() {
    let rows = rows(fixture!("project-folder-v1.4/cancel.json"));
    for lost in [add(), cancel()] {
        let offered: Vec<_> = all_four().into_iter().filter(|op| *op != lost).collect();
        let view = Arc::new(Offers::of(offered).answering([reply(&rows[1])]));
        let (catalog, current) = observed(&view);
        let route = Route::Paired {
            catalog: &catalog,
            binding: &current,
        };
        assert_eq!(
            route
                .cancel("folder-fixture-06", &CancelWrite::default())
                .await,
            Answer::Lost(Lost::NotSent),
            "{lost:?}"
        );
        assert!(view.sent().is_empty(), "{lost:?}");
        assert!(matches!(
            route.job("folder-fixture-06").await,
            Answer::Reply(_)
        ));
        assert!(route.watch().await.is_ok());
        assert_eq!(view.sent().len(), 2, "{lost:?}");
    }
    // Reads need both the status and the notices offered.
    for lost in [job(), watch()] {
        let offered: Vec<_> = all_four().into_iter().filter(|op| *op != lost).collect();
        let view = Arc::new(Offers::of(offered));
        let (catalog, current) = observed(&view);
        let route = Route::Paired {
            catalog: &catalog,
            binding: &current,
        };
        assert_eq!(
            route.job("folder-fixture-06").await,
            Answer::Lost(Lost::NotSent),
            "{lost:?}"
        );
        assert!(route.watch().await.is_err(), "{lost:?}");
        assert!(view.sent().is_empty(), "{lost:?}");
    }
}

#[tokio::test]
async fn a_stale_binding_or_unseen_offers_send_nothing() {
    let view = Arc::new(Offers::of(all_four()));
    let (catalog, current) = observed(&view);
    let unobserved = DetailsCatalog {
        binding: current.clone(),
        view: None,
    };
    let stale = [
        (&catalog, binding(Arc::new(Fake::default()), 42)),
        (
            &catalog,
            Binding {
                number: 43,
                ..current.clone()
            },
        ),
        (&unobserved, current.clone()),
    ];
    for (catalog, other) in stale {
        assert_eq!(catalog.folder_jobs(&other), Offer::Unknown);
        let route = Route::Paired {
            catalog,
            binding: &other,
        };
        assert_eq!(
            route.add(&github_start(), &CancelWrite::default()).await,
            Answer::Lost(Lost::NotSent)
        );
        assert_eq!(
            route.job("folder-fixture-01").await,
            Answer::Lost(Lost::NotSent)
        );
        assert_eq!(
            route
                .cancel("folder-fixture-01", &CancelWrite::default())
                .await,
            Answer::Lost(Lost::NotSent)
        );
        assert!(route.watch().await.is_err());
    }
    // A start the form already let go of is not sent either.
    let cancelled = CancelWrite::default();
    cancelled.cancel();
    let route = Route::Paired {
        catalog: &catalog,
        binding: &current,
    };
    assert_eq!(
        route.add(&github_start(), &cancelled).await,
        Answer::Lost(Lost::NotSent)
    );
    assert!(view.sent().is_empty());
}

#[tokio::test]
async fn only_a_folder_start_or_cancel_goes_as_a_folder_change() {
    let view = Arc::new(Offers::of(all_four()));
    let (catalog, current) = observed(&view);
    let cancel = CancelWrite::default();
    for op in [
        // A read or the watch sent as a change has the wrong kind.
        Op::ProjectFolderJob,
        Op::ProjectFolderJobsWatch,
        // Other Projects changes and unrelated operations.
        Op::ProjectRegister,
        Op::ProjectAddRoot,
        Op::AgentArchive,
        // The GitHub reads ask this computer's vault, wherever the job is.
        Op::GithubInstallations,
        Op::GithubInstallationRepositories,
    ] {
        let body = crate::wire::conn::management_body(op, &json!({}));
        assert!(
            matches!(
                catalog
                    .folder_change(&current, op, body, Duration::from_secs(1), &cancel)
                    .await,
                Err(PairedError::OperationNotShared)
            ),
            "{op:?}"
        );
    }
    // A start or a cancel read or watched as a Details read has the wrong
    // kind too.
    let conn = conn(&current);
    for op in [Op::ProjectFolderAdd, Op::ProjectFolderCancel] {
        let error = conn
            .call_details(&current, &catalog, op, &json!({}), call_options())
            .await
            .unwrap_err();
        assert!(
            matches!(error, CallError::NotSent(ref source) if source.is::<DetailsUnavailable>()),
            "{op:?}"
        );
    }
    let watched = conn
        .watch_details(
            &current,
            &catalog,
            Op::ProjectFolderJob,
            &json!({}),
            SubscribeOptions::default(),
        )
        .await;
    assert!(watched.is_err());
    assert!(view.sent().is_empty());
}

/// Whether or not the job is made on a paired computer, neither GitHub read
/// is ever offered there or sent over its link.
#[tokio::test]
async fn both_github_reads_are_refused_on_a_paired_route() {
    for offered in [vec![], all_four()] {
        let view = Arc::new(Offers::of(offered));
        let (catalog, current) = observed(&view);
        let link = Arc::new(Fake::default());
        let paired = Conn::Paired {
            fingerprint: "peer".into(),
            link: link.clone(),
            name: None,
        };
        for op in [Op::GithubInstallations, Op::GithubInstallationRepositories] {
            assert_eq!(operation(op), None, "{op:?}");
            assert_eq!(catalog.offer(&current, op), Offer::Unknown, "{op:?}");
            let params = json!({"installation_id": 1102});
            let read = conn(&current)
                .call_details(&current, &catalog, op, &params, call_options())
                .await;
            assert!(read.is_err(), "{op:?}");
            let call = paired.call(op, &params, call_options()).await;
            let watch = paired.watch(op, &params, SubscribeOptions::default()).await;
            for error in [call.unwrap_err(), watch.err().unwrap()] {
                assert!(
                    matches!(&error, CallError::NotSent(source) if source.is::<crate::wire::conn::LocalOnly>()),
                    "{op:?}"
                );
                assert!(!maybe_sent(&error), "{op:?}");
            }
        }
        assert!(link.sent.lock().unwrap().is_empty());
        assert!(view.sent().is_empty());
    }
}

#[tokio::test]
async fn a_recorded_refusal_of_a_paired_start_keeps_its_code() {
    let refusals = [
        (
            fixture!("project-folder-v1.4/folder-exists.json"),
            AddRefusal::FolderExists,
        ),
        (
            fixture!("project-folder-v1.4/git-missing.json"),
            AddRefusal::GitMissing,
        ),
        (
            fixture!("project-folder-v1.4/workspace-folder-missing.json"),
            AddRefusal::WorkspaceFolderMissing,
        ),
    ];
    for (text, refusal) in refusals {
        let row = rows(text).remove(0);
        let view = Arc::new(Offers::of(all_four()).answering([reply(&row)]));
        let (catalog, current) = observed(&view);
        let route = Route::Paired {
            catalog: &catalog,
            binding: &current,
        };
        let params = &row["request"];
        let start = folder_add(
            params["workspace_id"].as_str().unwrap(),
            params["name"].as_str().unwrap(),
            Source::Empty,
            params["request_key"].as_str().unwrap(),
        );
        assert_eq!(
            route.add(&start, &CancelWrite::default()).await,
            Answer::Refused(refusal)
        );
        assert_eq!(
            view.sent(),
            [Sent::Change {
                op: add(),
                required: all_four(),
                body: request_of(&row),
            }]
        );
    }
    // A link that lost the start after it left can't say whether a job
    // was started; one that never sent it can.
    for (lost, expected) in [
        (PairedError::Failed(PairedFailure::TimedOut), Lost::Unknown),
        (PairedError::NotSent(PairedFailure::TimedOut), Lost::NotSent),
    ] {
        let view = Arc::new(Offers::of(all_four()).answering([Err(lost)]));
        let (catalog, current) = observed(&view);
        let route = Route::Paired {
            catalog: &catalog,
            binding: &current,
        };
        assert_eq!(
            route.add(&github_start(), &CancelWrite::default()).await,
            Answer::Lost(expected)
        );
        assert_eq!(view.sent().len(), 1);
    }
}
