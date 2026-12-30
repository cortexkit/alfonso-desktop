//! Runs one local review subscription on the app's marked daemon connection.
//! The window gets checked facts and authority tokens, never an SDK handle.

use std::{
    collections::HashMap,
    future::{Future, poll_fn},
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    task::Poll,
    time::{Duration, Instant},
};

use alfonso_core::gate::Verifying;
use alfonso_core::operator_review::{
    ReceiptClock, ReviewDeadline, ReviewFacts, ReviewIdentity,
    local::{
        LocalAnswerUpdate, LocalAttempt, LocalAuthority, LocalGeneration, LocalReviews,
        LocalStatus, LocalWatchUpdate,
    },
};
use alfonso_core::panes::approval_key as words;
use subc_client_rs::{
    CallError, CatalogList, OperatorReviewAnswerOutcome, OperatorReviewDecision,
    OperatorReviewEndReason, OperatorReviewSubscription, ReviewWatchEvent, SubcConsumer,
    VerifiedOperatorReview,
};
use tokio::sync::{mpsc, oneshot, watch};

use super::{FIRST_PAUSE, LONGEST_PAUSE};
use crate::source::{Data, Out, module_catalog::Report};

/// Whether this run shows complete requests to confirm. A run that doesn't
/// never asks for them, from this computer or a paired one, so that no
/// service takes it for a place where the person can read and answer one.
#[derive(Clone, Copy)]
pub(crate) struct Readiness(bool);

impl Readiness {
    /// A look-only run, such as one that draws a picture with no window,
    /// has nobody in front of it.
    pub(crate) fn for_run(looks_only: bool) -> Self {
        Self(!looks_only)
    }

    pub(super) fn allowed(&self) -> bool {
        self.0
    }
}

struct Offer {
    consumer: Arc<SubcConsumer>,
    epoch: u64,
}

#[derive(Default)]
struct Offered {
    connection: Option<Arc<Offer>>,
    // A catalog read can pause answers without ending a working review watch.
    report: Option<Report>,
}

impl Offered {
    fn carries(&self, offer: &Arc<Offer>) -> bool {
        offer.consumer.current_epoch() == offer.epoch
            && self
                .connection
                .as_ref()
                .is_some_and(|held| Arc::ptr_eq(held, offer))
    }
}

/// Tells the local reviews which connection offers them. The default tells
/// nothing: the reviews are switched off.
#[derive(Clone, Default)]
pub(in crate::source) struct Offers(Option<watch::Sender<Offered>>);

impl Offers {
    pub(in crate::source) fn publish(
        &self,
        consumer: &Arc<SubcConsumer>,
        epoch: u64,
        report: Report,
        catalog: &CatalogList,
    ) -> bool {
        let Some(send) = &self.0 else { return false };
        let served = ["operator.review_watch", "operator.review_answer"]
            .iter()
            .all(|needed| catalog.subc_ops.iter().any(|op| op == needed));
        if !served {
            return self.clear();
        }
        send.send_if_modified(|held| {
            // Answers use the new report even when the watch stays the same.
            held.report = Some(report);
            if held
                .connection
                .as_ref()
                .is_some_and(|offer| offer.epoch == epoch && Arc::ptr_eq(&offer.consumer, consumer))
            {
                return false;
            }
            held.connection = Some(Arc::new(Offer {
                consumer: consumer.clone(),
                epoch,
            }));
            true
        });
        false
    }

    pub(in crate::source) fn clear(&self) -> bool {
        self.0.as_ref().is_some_and(|send| {
            send.send_if_modified(|held| {
                held.report = None;
                held.connection.take().is_some()
            })
        })
    }
}

pub(in crate::source) fn start(out: Out, readiness: Readiness) -> Offers {
    start_if_ready(
        readiness,
        out,
        Arc::new(|| (crate::state::now_ms(), Instant::now())),
    )
}

type Clock = Arc<dyn Fn() -> (i64, Instant) + Send + Sync>;

fn start_if_ready(readiness: Readiness, out: Out, clock: Clock) -> Offers {
    if !readiness.allowed() {
        return Offers::default();
    }
    let (sender, offers) = watch::channel(Offered::default());
    let (send, input) = mpsc::channel(1);
    let verification = Arc::new(AtomicU64::new(0));
    let service = Service {
        out,
        clock,
        reviews: LocalReviews::default(),
        input,
        endpoint: (send, verification),
        replies: Vec::new(),
        published: false,
    };
    tokio::spawn(service.run(offers));
    Offers(Some(sender))
}

// The window passes the authority displayed on the pressed button. The
// service compares it with the current review before asking the daemon.
type Endpoint = (mpsc::Sender<Press>, Arc<AtomicU64>);
type Row = (
    ReviewFacts,
    ReviewDeadline,
    LocalGeneration,
    LocalStatus,
    Option<LocalAuthority>,
);
pub(super) type Published = (Endpoint, Vec<Row>);

pub(in crate::source) fn clear(data: &mut Data) {
    if data.approval_keys.local_reviews.take().is_some() {
        data.approval_keys.changed();
    }
}

pub(super) struct Press {
    identity: ReviewIdentity,
    authority: LocalAuthority,
    decision: OperatorReviewDecision,
    verification: u64,
    accepted: oneshot::Sender<bool>,
    /// For Approve, the app's one system check of the person, which the
    /// window took at the press. The press carries it while it waits in
    /// the queue, and the daemon's answer carries it until its reply has
    /// come back, so the check stays taken while the daemon may still be
    /// checking the person, even if the window has stopped listening.
    ticket: Option<Verifying>,
}

impl Press {
    /// The service won't send this answer. The check it held is given back
    /// before the window hears so, so the window never sees the refusal
    /// while the check still looks taken.
    fn refuse(self) {
        let Press {
            accepted, ticket, ..
        } = self;
        drop(ticket);
        let _ = accepted.send(false);
    }
}

/// Hands the window's press on a local review to the service. A press the
/// service can't take is dropped here with the check `ticket` holds.
pub(super) fn answer(
    (send, verification): &Endpoint,
    identity: ReviewIdentity,
    authority: LocalAuthority,
    decision: OperatorReviewDecision,
    ticket: Option<Verifying>,
) -> Option<oneshot::Receiver<bool>> {
    let verification = verification.load(Ordering::Acquire);
    if decision == OperatorReviewDecision::Approve && !verification.is_multiple_of(2) {
        return None;
    }
    let (accepted, heard) = oneshot::channel();
    send.try_send(Press {
        identity,
        authority,
        decision,
        verification,
        accepted,
        ticket,
    })
    .ok()?;
    Some(heard)
}

struct Reply {
    attempt: LocalAttempt,
    result: Result<OperatorReviewAnswerOutcome, CallError>,
    /// The check the press held, given back once the reply is applied.
    ticket: Option<Verifying>,
}
type PendingReply = Pin<Box<dyn Future<Output = Reply> + Send>>;
type Handles = HashMap<String, Arc<VerifiedOperatorReview>>;

struct Service {
    out: Out,
    clock: Clock,
    reviews: LocalReviews,
    input: mpsc::Receiver<Press>,
    endpoint: Endpoint,
    replies: Vec<PendingReply>,
    published: bool,
}

enum End {
    Clean,
    Failed,
    Replaced,
}

impl Service {
    async fn run(mut self, mut offers: watch::Receiver<Offered>) {
        let mut pause = FIRST_PAUSE;
        loop {
            if offers.has_changed().is_err() {
                break;
            }
            let offer = offers
                .borrow_and_update()
                .connection
                .clone()
                .filter(|offer| offer.consumer.current_epoch() == offer.epoch);
            let Some(offer) = offer else {
                if self.without_watch(offers.changed()).await.is_err() {
                    break;
                }
                pause = FIRST_PAUSE;
                continue;
            };
            let ended = match self
                .without_watch(offer.consumer.operator_review_watch())
                .await
            {
                Ok(mut subscription) => {
                    alfonso_core::log_line!("approval key: watching the service for long lists");
                    let generation = self.reviews.begin_watch();
                    let mut handles = Handles::new();
                    let ended = self
                        .follow(
                            &offer,
                            &mut offers,
                            generation,
                            &mut subscription,
                            &mut handles,
                            &mut pause,
                        )
                        .await;
                    self.reviews.lose_watch(generation);
                    if std::mem::take(&mut self.published) {
                        self.out.change(clear);
                    }
                    drop(handles);
                    // Finish retiring the old subscription even if another offer
                    // has already arrived. The next watch cannot overlap it.
                    let _ = subscription.unsubscribe();
                    ended
                }
                Err(_) => End::Failed,
            };
            if matches!(ended, End::Replaced) || !offers.borrow().carries(&offer) {
                pause = FIRST_PAUSE;
                continue;
            }
            let delay = match ended {
                End::Clean => FIRST_PAUSE,
                End::Failed => {
                    let delay = pause;
                    pause = (pause * 2).min(LONGEST_PAUSE);
                    delay
                }
                End::Replaced => unreachable!(),
            };
            self.without_watch(async {
                tokio::select! {
                    () = tokio::time::sleep(delay) => {},
                    _ = offers.changed() => {},
                }
            })
            .await;
        }
        self.input.close();
        while let Ok(press) = self.input.try_recv() {
            press.refuse();
        }
        while !self.replies.is_empty() {
            let reply = next_reply(&mut self.replies).await;
            self.complete(reply);
        }
    }

    // Keep dispatched attempts alive through loss, unsubscribe and backoff.
    // New input during those phases cannot wait for the next snapshot.
    async fn without_watch<T>(&mut self, work: impl Future<Output = T>) -> T {
        tokio::pin!(work);
        loop {
            tokio::select! {
                biased;
                result = &mut work => return result,
                reply = next_reply(&mut self.replies) => { self.complete(reply); }
                Some(press) = self.input.recv() => press.refuse(),
            }
        }
    }

    async fn follow(
        &mut self,
        offer: &Arc<Offer>,
        offers: &mut watch::Receiver<Offered>,
        generation: LocalGeneration,
        subscription: &mut OperatorReviewSubscription,
        handles: &mut Handles,
        pause: &mut Duration,
    ) -> End {
        let mut endings = Vec::new();
        loop {
            // Keep the read across answers so its terminal result cannot be
            // lost to a concurrent press or reply.
            let notice = subscription.next();
            tokio::pin!(notice);
            let event = loop {
                if !offers.borrow().carries(offer) {
                    return End::Replaced;
                }
                tokio::select! {
                    biased;
                    _ = offers.changed() => return End::Replaced,
                    result = &mut notice => match result {
                        Ok(Some(event)) => break event,
                        Ok(None) if self.reviews.snapshot_ready() => return End::Clean,
                        _ => return End::Failed,
                    },
                    reply = next_reply(&mut self.replies) => {
                        match self.complete(reply) {
                            LocalAnswerUpdate::Refresh => return End::Failed,
                            LocalAnswerUpdate::Applied | LocalAnswerUpdate::Released if self.reviews.snapshot_ready() => {
                                self.publish(offer, offers, (self.clock)().1, Vec::new());
                            }
                            _ => {},
                        }
                    }
                    Some(press) = self.input.recv() => {
                        match self.dispatch(offer, offers, handles, press).await {
                            LocalAnswerUpdate::Refresh => return End::Failed,
                            LocalAnswerUpdate::Applied if self.reviews.snapshot_ready() => {
                                self.publish(offer, offers, (self.clock)().1, Vec::new());
                            }
                            _ => {},
                        }
                    }
                }
            };
            let (wall, now) = (self.clock)();
            let update = self
                .reviews
                .event(generation, &event, ReceiptClock::new(wall, now));
            match update {
                LocalWatchUpdate::Refresh | LocalWatchUpdate::WithdrawnHere => return End::Failed,
                LocalWatchUpdate::Ignored => continue,
                LocalWatchUpdate::SnapshotReady => *pause = FIRST_PAUSE,
                _ => {}
            }
            match event {
                ReviewWatchEvent::Open(open) => {
                    handles.insert(open.header().request_id.clone(), Arc::new(open));
                }
                ReviewWatchEvent::Ended {
                    request_id, reason, ..
                } => {
                    // Losing this connection's right to answer isn't a
                    // withdrawal of the request itself.
                    let words = match reason {
                        OperatorReviewEndReason::Expired => Some(words::EXPIRED),
                        OperatorReviewEndReason::Withdrawn => Some(words::WITHDRAWN),
                        _ => None,
                    };
                    if let Some(handle) = handles.remove(&request_id)
                        && let Some(words) = words
                    {
                        endings.push((ReviewFacts::from_local(&handle).identity().clone(), words));
                    }
                }
                _ => {}
            }
            if self.reviews.snapshot_ready() {
                self.publish(offer, offers, now, std::mem::take(&mut endings));
            }
        }
    }

    fn publish(
        &mut self,
        offer: &Arc<Offer>,
        offers: &watch::Receiver<Offered>,
        now: Instant,
        endings: Vec<(ReviewIdentity, &'static str)>,
    ) {
        let rows: Vec<Row> = self
            .reviews
            .reviews(now)
            .map(|row| {
                (
                    row.facts.clone(),
                    row.deadline,
                    row.generation,
                    row.status,
                    row.authority,
                )
            })
            .collect();
        let offer = offer.clone();
        let offers = offers.clone();
        let endpoint = self.endpoint.clone();
        self.published |= self.out.change(move |data| {
            if offers.has_changed().is_ok() && offers.borrow().carries(&offer) {
                for (identity, words) in endings {
                    super::presence_ui::review_gate::ended_here(
                        &mut data.approval_keys,
                        &identity,
                        words,
                        now,
                    );
                }
                if data
                    .approval_keys
                    .local_reviews
                    .as_ref()
                    .is_some_and(|(_, before)| {
                        before.iter().any(|(facts, ..)| {
                            !rows
                                .iter()
                                .any(|(row, ..)| row.identity() == facts.identity())
                        })
                    })
                {
                    crate::source::approvers::refresh(data);
                }
                data.approval_keys.local_reviews = Some((endpoint, rows));
                data.approval_keys.changed();
            }
        });
    }

    async fn dispatch(
        &mut self,
        offer: &Arc<Offer>,
        offers: &watch::Receiver<Offered>,
        handles: &Handles,
        press: Press,
    ) -> LocalAnswerUpdate {
        let check = self.endpoint.1.load(Ordering::Acquire);
        let approve = press.decision == OperatorReviewDecision::Approve;
        let handle = handles
            .get(press.identity.request_id())
            .filter(|handle| handle.digest() == press.identity.digest());
        let Some(handle) = handle.filter(|_| {
            let connected = offers.has_changed().is_ok();
            let held = offers.borrow();
            connected
                && held.carries(offer)
                && held.report.as_ref().is_some_and(Report::current)
                && (!approve || check.is_multiple_of(2) && check == press.verification)
        }) else {
            press.refuse();
            return LocalAnswerUpdate::Ignored;
        };
        let Some(attempt) = self.reviews.dispatch(
            &press.identity,
            press.authority,
            press.decision,
            (self.clock)().1,
        ) else {
            press.refuse();
            return LocalAnswerUpdate::Ignored;
        };
        if approve {
            self.endpoint.1.fetch_add(1, Ordering::AcqRel);
        }
        let (consumer, handle) = (offer.consumer.clone(), handle.clone());
        let Press {
            accepted, ticket, ..
        } = press;
        let mut reply: PendingReply = Box::pin(async move {
            let result = consumer
                .operator_review_answer(&handle, attempt.decision())
                .await;
            Reply {
                attempt,
                result,
                ticket,
            }
        });
        // Poll the SDK handoff before processing any later input. A pending
        // result belongs to this attempt even after the watch goes away.
        let first = poll_fn(|cx| Poll::Ready(reply.as_mut().poll(cx))).await;
        let _ = accepted.send(true);
        match first {
            Poll::Ready(reply) => self.complete(reply),
            Poll::Pending => {
                self.replies.push(reply);
                LocalAnswerUpdate::Applied
            }
        }
    }

    fn complete(
        &mut self,
        Reply {
            attempt,
            result,
            ticket,
        }: Reply,
    ) -> LocalAnswerUpdate {
        // The daemon's check is over: the app's check is given back before
        // the count moves on, so a window that sees the count move on never
        // finds the check still taken.
        drop(ticket);
        if attempt.decision() == OperatorReviewDecision::Approve {
            self.endpoint.1.fetch_add(1, Ordering::AcqRel);
        }
        // The end of the review can come over the watch before this reply.
        // Only the reply says whether the person's own answer ended it.
        let taken = matches!(
            (&result, attempt.decision()),
            (
                Ok(OperatorReviewAnswerOutcome::Confirmed),
                OperatorReviewDecision::Approve
            ) | (
                Ok(OperatorReviewAnswerOutcome::Declined),
                OperatorReviewDecision::Decline
            )
        );
        let identity = attempt.identity().clone();
        let update = self.reviews.complete(&attempt, result, (self.clock)().1);
        self.out.change(move |data| {
            super::presence_ui::review_gate::replied_here(
                &mut data.approval_keys,
                &identity,
                taken,
            );
        });
        update
    }
}

async fn next_reply(pending: &mut Vec<PendingReply>) -> Reply {
    poll_fn(|cx| {
        for (index, reply) in pending.iter_mut().enumerate() {
            if let Poll::Ready(result) = reply.as_mut().poll(cx) {
                drop(pending.swap_remove(index));
                return Poll::Ready(result);
            }
        }
        Poll::Pending
    })
    .await
}

#[cfg(test)]
pub(super) mod tests {
    use std::{
        collections::BTreeMap,
        fs,
        path::PathBuf,
        sync::{LazyLock, Mutex, mpsc as window_channel},
    };

    use alfonso_core::wire::Link;
    use serde_json::{Value, json};
    use subc_client_rs::ConsumerOptions;
    use subc_protocol::{Flags, Frame, FrameType, Priority};
    use subc_transport::{
        authenticate_server,
        connection_file::{
            ConnectionInfo, Endpoint as SocketEndpoint, LocalEndpoint, SCHEMA_VERSION,
        },
        read_frame, write_atomic_with_local_endpoint, write_frame,
    };
    use tokio::{
        io::{AsyncWriteExt, WriteHalf},
        sync::Notify,
        task::JoinHandle,
        time::timeout,
    };

    use super::*;
    use crate::source::Change;
    use OperatorReviewDecision::{Approve, Decline};

    const LIMIT: Duration = Duration::from_secs(8);
    const WALL: i64 = 1_796_687_999_000;
    pub(in crate::source::approval_key) const OPS: [&str; 2] =
        ["operator.review_watch", "operator.review_answer"];

    static VECTORS: LazyLock<Value> = LazyLock::new(|| {
        serde_json::from_str(include_str!(
            "../../../fixtures/operator-review-v1/samples.json"
        ))
        .unwrap()
    });

    fn steps(number: usize, case: usize) -> &'static [Value] {
        let sample = &VECTORS["samples"][number - 1];
        assert_eq!(sample["number"], number);
        sample["cases"][case]["steps"].as_array().unwrap()
    }

    #[cfg(unix)]
    type Stream = tokio::net::UnixStream;
    #[cfg(windows)]
    type Stream = tokio::net::windows::named_pipe::NamedPipeServer;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let root = PathBuf::from("target/scratch");
            fs::create_dir_all(&root).unwrap();
            let directory = root.join(format!(
                "local-review-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            subc_os::create_private_directory_exclusive(&directory).unwrap();
            Self(directory)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(unix)]
    fn listen(scratch: &Scratch) -> (LocalEndpoint, impl Future<Output = Stream>) {
        let path = scratch.0.join("s");
        let listener = tokio::net::UnixListener::bind(&path).unwrap();
        (LocalEndpoint::Unix { path }, async move {
            listener.accept().await.unwrap().0
        })
    }

    #[cfg(windows)]
    fn listen(_: &Scratch) -> (LocalEndpoint, impl Future<Output = Stream>) {
        let (_, id) = alfonso_core::wire::attempt();
        let name = format!(r"\\.\pipe\alfonso-test-review-{id}");
        let server = tokio::net::windows::named_pipe::ServerOptions::new()
            .first_pipe_instance(true)
            .create(&name)
            .unwrap();
        (LocalEndpoint::Pipe { name }, async move {
            server.connect().await.unwrap();
            server
        })
    }

    pub(in crate::source::approval_key) struct Wire {
        _dir: Scratch,
        pub(in crate::source::approval_key) consumer: Arc<SubcConsumer>,
        writer: WriteHalf<Stream>,
        input: mpsc::UnboundedReceiver<Frame>,
        reader: JoinHandle<()>,
    }

    impl Wire {
        pub(in crate::source::approval_key) async fn connect() -> Self {
            const KEY: [u8; 32] = [19; 32];
            const DAEMON: [u8; 16] = [27; 16];
            const VERSION: &str = "0.52.0";
            let dir = Scratch::new();
            let (endpoint, accept) = listen(&dir);
            let file = dir.0.join("connection.json");
            write_atomic_with_local_endpoint(
                &file,
                &ConnectionInfo {
                    schema: SCHEMA_VERSION,
                    wire_version: None,
                    endpoints: vec![SocketEndpoint {
                        host: "127.0.0.1".into(),
                        port: 1,
                    }],
                    key: KEY.to_vec(),
                    daemon_id: DAEMON,
                    pid: std::process::id(),
                    daemon_ver: VERSION.into(),
                },
                Some(&endpoint),
            )
            .unwrap();
            let options = ConsumerOptions {
                handshake_timeout: LIMIT,
                ..ConsumerOptions::default()
            };
            let (consumer, stream) = timeout(LIMIT, async {
                tokio::join!(SubcConsumer::connect_local(&file, options), async {
                    let mut stream = accept.await;
                    authenticate_server(&mut stream, &KEY, &DAEMON, VERSION, LIMIT)
                        .await
                        .unwrap();
                    stream
                })
            })
            .await
            .expect("offline handshake");
            let (mut wire, writer) = tokio::io::split(stream);
            let (send, input) = mpsc::unbounded_channel();
            let reader = tokio::spawn(async move {
                while let Ok(Some(frame)) = read_frame(&mut wire).await {
                    if send.send(frame).is_err() {
                        break;
                    }
                }
            });
            Self {
                _dir: dir,
                consumer: Arc::new(consumer.unwrap()),
                writer,
                input,
                reader,
            }
        }

        pub(in crate::source::approval_key) async fn next(&mut self) -> Frame {
            self.next_within(LIMIT).await
        }

        pub(in crate::source::approval_key) async fn next_within(
            &mut self,
            limit: Duration,
        ) -> Frame {
            timeout(limit, self.input.recv())
                .await
                .expect("expected an SDK frame")
                .expect("offline connection closed")
        }

        pub(in crate::source::approval_key) async fn quiet(&mut self) {
            assert!(
                timeout(Duration::from_millis(75), self.input.recv())
                    .await
                    .is_err(),
                "unexpected SDK traffic"
            );
        }

        pub(in crate::source::approval_key) async fn send(
            &mut self,
            on: &Frame,
            kind: FrameType,
            body: &Value,
        ) {
            self.send_at(on, on.header.corr, kind, body).await;
        }

        async fn send_at(&mut self, on: &Frame, correlation: u64, kind: FrameType, body: &Value) {
            let frame = Frame::build_with_version(
                on.header.ver,
                kind,
                Flags::new(false, Priority::Interactive, false),
                on.header.channel,
                on.header.epoch,
                correlation,
                serde_json::to_vec(body).unwrap(),
            )
            .unwrap();
            write_frame(&mut self.writer, &frame).await.unwrap();
            self.writer.flush().await.unwrap();
        }
    }

    impl Drop for Wire {
        fn drop(&mut self) {
            self.reader.abort();
        }
    }

    pub(in crate::source::approval_key) struct Play {
        out: Out,
        offers: Offers,
        reports: Arc<AtomicU64>,
        pub(in crate::source::approval_key) time: Arc<Mutex<(i64, Instant)>>,
        stamped: mpsc::UnboundedReceiver<()>,
        pub(in crate::source::approval_key) changes: window_channel::Receiver<Change>,
        pub(in crate::source::approval_key) wake: Arc<Notify>,
        data: Data,
    }

    /// The real local service, allowed to run, for a window test that takes
    /// its changes itself ([`Play::changes`]).
    pub(in crate::source::approval_key) fn serving() -> Play {
        Play::new(Readiness(true))
    }

    impl Play {
        fn new(readiness: Readiness) -> Self {
            let (send, changes) = window_channel::channel();
            let wake = Arc::new(Notify::new());
            let waker = wake.clone();
            let out = Out {
                send,
                waker: Arc::new(move || waker.notify_one()),
            };
            let time = Arc::new(Mutex::new((WALL, Instant::now())));
            let clock = time.clone();
            let (stamp, stamped) = mpsc::unbounded_channel();
            let offers = start_if_ready(
                readiness,
                out.clone(),
                Arc::new(move || {
                    let _ = stamp.send(());
                    *clock.lock().unwrap()
                }),
            );
            Self {
                out,
                offers,
                reports: Arc::default(),
                time,
                stamped,
                changes,
                wake,
                data: Data::new(Link::Connecting),
            }
        }

        pub(in crate::source::approval_key) fn offer(&self, wire: &Wire, ops: &[&str]) {
            self.offer_at(wire, wire.consumer.current_epoch(), ops);
        }

        fn offer_at(&self, wire: &Wire, epoch: u64, ops: &[&str]) {
            let catalog =
                serde_json::from_value(json!({"generation": 1, "modules": [], "subc_ops": ops}))
                    .unwrap();
            self.offers.publish(
                &wire.consumer,
                epoch,
                Report::advance(&self.reports),
                &catalog,
            );
        }

        pub(in crate::source::approval_key) fn follow_catalog(
            &self,
            wire: &Wire,
        ) -> mpsc::UnboundedSender<subc_client_rs::ConnectionState> {
            let (send, states) = mpsc::unbounded_channel();
            let catalog = serde_json::from_value(catalog_reply(1, &OPS)).unwrap();
            tokio::spawn(crate::source::module_catalog::follow_offers(
                wire.consumer.clone(),
                self.out.clone(),
                states,
                wire.consumer.current_epoch(),
                catalog,
                self.offers.clone(),
                None,
            ));
            send
        }

        fn suspend(&self) {
            Report::advance(&self.reports);
            self.offers.clear();
        }

        fn take(&mut self) {
            while let Ok(change) = self.changes.try_recv() {
                (change.apply)(&mut self.data, WALL);
            }
        }

        async fn until(
            &mut self,
            what: &str,
            check: impl Fn(Option<&Published>) -> bool,
        ) -> Option<Published> {
            timeout(LIMIT, async {
                loop {
                    self.take();
                    let view = self.data.approval_keys.local_reviews.as_ref();
                    if check(view) {
                        return view.cloned();
                    }
                    self.wake.notified().await;
                }
            })
            .await
            .unwrap_or_else(|_| panic!("expected {what}"))
        }

        async fn drawn(&mut self, id: &str) -> (Endpoint, ReviewIdentity, LocalAuthority) {
            let (endpoint, rows) = self
                .until("actionable review", |view| {
                    view.is_some_and(|(_, rows)| {
                        rows.iter().any(|(facts, _, _, _, authority)| {
                            facts.identity().request_id() == id && authority.is_some()
                        })
                    })
                })
                .await
                .unwrap();
            let row = rows
                .iter()
                .find(|row| row.0.identity().request_id() == id)
                .unwrap();
            (endpoint, row.0.identity().clone(), row.4.unwrap())
        }

        async fn rejected(drawn: &(Endpoint, ReviewIdentity, LocalAuthority)) {
            if let Some(reply) = answer(&drawn.0, drawn.1.clone(), drawn.2, Approve, None) {
                assert!(
                    !timeout(LIMIT, reply).await.unwrap().unwrap(),
                    "accepted a stale press"
                );
            }
        }
    }

    pub(in crate::source::approval_key) fn catalog_reply(generation: u64, ops: &[&str]) -> Value {
        json!({"op":"catalog.list", "generation": generation, "subc_ops": ops, "modules": [{
            "module_id":"example", "display_name":format!("Example {generation}"),
            "ready":true, "nonce_verified":true, "roles":[], "control_ops":[]
        }]})
    }

    pub(in crate::source::approval_key) fn operation(frame: &Frame) -> String {
        assert_eq!(frame.header.ty, FrameType::Request);
        serde_json::from_slice::<Value>(&frame.body).unwrap()["op"]
            .as_str()
            .unwrap()
            .into()
    }

    pub(in crate::source::approval_key) async fn recorded_call(
        wire: &mut Wire,
        step: &Value,
    ) -> Frame {
        let frame = wire.next().await;
        assert_eq!(frame.header.ty, FrameType::Request);
        assert_eq!(frame.header.channel, 0);
        assert_eq!(
            frame.header.flags.is_subscription(),
            step["subscription"].as_bool().unwrap_or(false)
        );
        let actual: Value = serde_json::from_slice(&frame.body).unwrap();
        assert!(
            actual == step["body"],
            "SDK request did not match the recorded body"
        );
        frame
    }

    async fn replay(number: usize, case: usize) {
        let mut play = Play::new(Readiness(true));
        let mut wire = Wire::connect().await;
        play.offer(&wire, &OPS);
        let mut requests = BTreeMap::new();
        let mut stale = None;
        let mut post_revocation = None;
        for step in steps(number, case) {
            if step["event"] == "connection_closed" && step["peer"] == "desktop" {
                drop(wire);
                play.suspend();
                play.until("revoked watch", |view| view.is_none()).await;
                wire = Wire::connect().await;
                play.offer(&wire, &OPS);
                continue;
            }
            if step["event"] == "set_wall_clock" {
                play.time.lock().unwrap().0 = step["now_ms"].as_i64().unwrap();
            }
            if step["kind"] != "frame"
                || !matches!(step["peer"].as_str(), Some("desktop" | "desktop_reopened"))
            {
                continue;
            }
            let corr = step["correlation"].as_u64().unwrap();
            let body = &step["body"];
            match step["type"].as_str().unwrap() {
                "REQUEST" if number == 10 && corr == 203 => {
                    // The daemon stopped accepting answers from this connection.
                    // Replay the refusal without sending a post-withdrawal answer.
                    Play::rejected(stale.as_ref().unwrap()).await;
                    post_revocation = Some(corr);
                }
                "REQUEST" => {
                    if body["op"] == "operator.review_answer" {
                        let drawn = play.drawn(body["request_id"].as_str().unwrap()).await;
                        if number == 5 {
                            let (_, rows) = play.data.approval_keys.local_reviews.as_ref().unwrap();
                            let facts = &rows[0].0;
                            let presentation = facts.presentation();
                            assert_eq!(presentation.check_code(), "0A1-1C2");
                            assert!(presentation.sections()[1].entries().is_none());
                            let diagnostic = format!("{rows:?}");
                            for private in ["0A1-1C2", "Büro / Cal", "Example Computer"] {
                                assert!(!diagnostic.contains(private));
                            }
                        }
                        if let Some(old) = &stale {
                            Play::rejected(old).await;
                            assert_ne!(drawn.2, old.2);
                        }
                        let decision = if body["decision"] == "approve" {
                            Approve
                        } else {
                            Decline
                        };
                        let accepted = answer(&drawn.0, drawn.1.clone(), drawn.2, decision, None)
                            .expect("queue a fresh press");
                        assert!(timeout(LIMIT, accepted).await.unwrap().unwrap());
                        stale = Some(drawn);
                    }
                    requests.insert(corr, recorded_call(&mut wire, step).await);
                }
                "PUSH" => {
                    wire.send(&requests[&corr], FrameType::Push, body).await;
                    if number == 11 && body["event"] == "open" {
                        stale = Some(play.drawn(body["request_id"].as_str().unwrap()).await);
                    }
                    if body["event"] == "ended" && number == 10 {
                        play.until("withdrawn carrier", |view| view.is_none()).await;
                        assert_eq!(wire.next().await.header.ty, FrameType::Cancel);
                        play.suspend();
                    }
                }
                "RESPONSE" => {
                    wire.send(&requests[&corr], FrameType::Response, body).await;
                    let status = match body["outcome"].as_str() {
                        Some("confirmed") => LocalStatus::Confirmed,
                        Some("declined") => LocalStatus::Declined,
                        Some("busy") => LocalStatus::CheckUnavailable,
                        Some("check_failed") => LocalStatus::CheckFailed,
                        Some("not_open") => continue,
                        _ => panic!("unexpected recorded response"),
                    };
                    play.until("bound answer status", |view| {
                        view.is_some_and(|(_, rows)| rows.iter().any(|row| row.3 == status))
                    })
                    .await;
                }
                "ERROR" if post_revocation == Some(corr) => {
                    assert!(body["code"] == "operator_carrier_required");
                    let watch = &requests[&201];
                    let mut refusal = body.clone();
                    refusal["message"] = json!("The connection is no longer allowed to answer.");
                    wire.send_at(
                        watch,
                        watch.header.corr ^ (1 << 60),
                        FrameType::Error,
                        &refusal,
                    )
                    .await;
                }
                _ => panic!("unexpected Desktop frame in case {number}"),
            }
        }
        if number == 10 {
            assert!(post_revocation.is_some());
        } else {
            play.until("live watch with no remaining reviews", |view| {
                view.is_some_and(|(_, rows)| rows.is_empty())
            })
            .await;
        }
        if let Some(stale) = &stale {
            Play::rejected(stale).await;
        }
        wire.quiet().await;
    }

    #[tokio::test]
    async fn local_review_sdk_replays_confirm_busy_cancel_and_decline() {
        for number in 5..=7 {
            replay(number, 0).await;
        }
    }

    #[tokio::test]
    async fn local_review_sdk_replays_end_before_reply_and_connection_replacement() {
        for number in 8..=9 {
            replay(number, 0).await;
        }
    }

    #[tokio::test]
    async fn local_review_sdk_replays_withdrawal_expiry_and_empty_snapshots() {
        for (number, case) in [(10, 0), (11, 0), (12, 0), (14, 0), (14, 1)] {
            replay(number, case).await;
        }
    }

    pub(in crate::source::approval_key) fn watch_record() -> &'static Value {
        steps(5, 0)
            .iter()
            .find(|step| step["body"]["op"] == OPS[0])
            .unwrap()
    }

    pub(in crate::source::approval_key) fn push_record(
        number: usize,
        event: &str,
    ) -> &'static Value {
        &steps(number, 0)
            .iter()
            .find(|step| {
                step["peer"] == "desktop"
                    && step["type"] == "PUSH"
                    && step["body"]["event"] == event
            })
            .unwrap()["body"]
    }

    #[tokio::test]
    async fn local_review_offer_requires_readiness_joint_ops_and_current_epoch() {
        let mut wire = Wire::connect().await;
        let mut off = Play::new(Readiness::for_run(true));
        off.offer(&wire, &OPS);
        wire.quiet().await;
        off.take();
        assert!(off.data.approval_keys.local_reviews.is_none());

        let on = Play::new(Readiness(true));
        on.offer(&wire, &OPS[..1]);
        wire.quiet().await;
        on.offer(&wire, &OPS[1..]);
        wire.quiet().await;
        on.offer_at(&wire, wire.consumer.current_epoch() + 1, &OPS);
        wire.quiet().await;
        on.offer(&wire, &OPS);
        let watch = recorded_call(&mut wire, watch_record()).await;
        on.suspend();
        let cancel = wire.next().await;
        assert_eq!(cancel.header.ty, FrameType::Cancel);
        assert_eq!(cancel.header.corr, watch.header.corr);
        wire.quiet().await;

        on.offer(&wire, &OPS);
        let watch = recorded_call(&mut wire, watch_record()).await;
        drop(on);
        let cancel = wire.next().await;
        assert_eq!(cancel.header.ty, FrameType::Cancel);
        assert_eq!(cancel.header.corr, watch.header.corr);
        wire.quiet().await;
    }

    #[tokio::test]
    async fn local_review_sdk_restarts_invalid_and_truncated_snapshots() {
        for fault in ["truncated", "other watch", "count mismatch", "duplicate"] {
            let mut wire = Wire::connect().await;
            let mut play = Play::new(Readiness(true));
            play.offer(&wire, &OPS);
            let watch = recorded_call(&mut wire, watch_record()).await;
            let mut begin = push_record(5, "snapshot_begin").clone();
            if matches!(fault, "count mismatch" | "duplicate") {
                begin["count"] = json!(2);
            }
            let open = push_record(5, "open");
            let mut end = push_record(5, "snapshot_end").clone();
            wire.send(&watch, FrameType::Push, &begin).await;
            wire.send(&watch, FrameType::Push, open).await;
            for _ in 0..2 {
                timeout(LIMIT, play.stamped.recv()).await.unwrap().unwrap();
            }
            play.take();
            assert!(play.data.approval_keys.local_reviews.is_none());
            match fault {
                "truncated" => {
                    wire.send(&watch, FrameType::Response, &json!({"op": OPS[0]}))
                        .await
                }
                "other watch" => {
                    end["watch"] = json!(8);
                    wire.send(&watch, FrameType::Push, &end).await;
                }
                "duplicate" => wire.send(&watch, FrameType::Push, open).await,
                _ => wire.send(&watch, FrameType::Push, &end).await,
            }

            let mut next = wire.next().await;
            if next.header.ty == FrameType::Cancel {
                assert_eq!(next.header.corr, watch.header.corr);
                next = wire.next().await;
            } else {
                assert_eq!(
                    fault, "truncated",
                    "a live watch must be cancelled before reopening"
                );
            }
            assert_eq!(next.header.ty, FrameType::Request);
            assert_ne!(next.header.corr, watch.header.corr);
            let actual: Value = serde_json::from_slice(&next.body).unwrap();
            assert!(actual == watch_record()["body"]);
            play.take();
            assert!(play.data.approval_keys.local_reviews.is_none());
            for event in ["snapshot_begin", "open", "snapshot_end"] {
                wire.send(&next, FrameType::Push, push_record(5, event))
                    .await;
            }
            play.drawn(open["request_id"].as_str().unwrap()).await;
        }
    }

    #[tokio::test]
    async fn local_review_deadline_uses_open_receipt_and_is_rechecked_at_press() {
        let mut wire = Wire::connect().await;
        let mut play = Play::new(Readiness(true));
        play.offer(&wire, &OPS);
        let received = play.time.lock().unwrap().1;
        let watch = recorded_call(&mut wire, watch_record()).await;
        for event in ["snapshot_begin", "open"] {
            wire.send(&watch, FrameType::Push, push_record(5, event))
                .await;
        }
        for _ in 0..2 {
            timeout(LIMIT, play.stamped.recv()).await.unwrap().unwrap();
        }
        *play.time.lock().unwrap() = (WALL - 5_000, received + Duration::from_millis(999));
        wire.send(&watch, FrameType::Push, push_record(5, "snapshot_end"))
            .await;
        let drawn = play
            .drawn(push_record(5, "open")["request_id"].as_str().unwrap())
            .await;
        play.time.lock().unwrap().1 = received + Duration::from_secs(1);
        Play::rejected(&drawn).await;
        wire.quiet().await;
    }

    #[tokio::test]
    async fn local_review_decline_can_dispatch_during_another_reviews_check() {
        let mut wire = Wire::connect().await;
        let mut play = Play::new(Readiness(true));
        play.offer(&wire, &OPS);
        let watch = recorded_call(&mut wire, watch_record()).await;
        let mut begin = push_record(5, "snapshot_begin").clone();
        begin["count"] = json!(2);
        wire.send(&watch, FrameType::Push, &begin).await;
        for number in [5, 6] {
            let mut open = push_record(number, "open").clone();
            open["watch"] = begin["watch"].clone();
            wire.send(&watch, FrameType::Push, &open).await;
        }
        wire.send(&watch, FrameType::Push, push_record(5, "snapshot_end"))
            .await;
        let mut drawn = Vec::new();
        for number in [5, 6] {
            drawn.push(
                play.drawn(push_record(number, "open")["request_id"].as_str().unwrap())
                    .await,
            );
        }
        let (endpoint, identity, authority) = &drawn[0];
        let accepted = answer(endpoint, identity.clone(), *authority, Approve, None).unwrap();
        assert!(timeout(LIMIT, accepted).await.unwrap().unwrap());
        let in_check = wire.next().await;
        assert_eq!(in_check.header.ty, FrameType::Request);
        let accepted = answer(endpoint, identity.clone(), *authority, Decline, None).unwrap();
        assert!(!timeout(LIMIT, accepted).await.unwrap().unwrap());

        let (endpoint, identity, authority) = &drawn[1];
        assert!(answer(endpoint, identity.clone(), *authority, Approve, None).is_none());
        let accepted = answer(endpoint, identity.clone(), *authority, Decline, None).unwrap();
        assert!(timeout(LIMIT, accepted).await.unwrap().unwrap());
        let mut decline = steps(6, 0)
            .iter()
            .find(|step| step["type"] == "REQUEST" && step["body"]["op"] == OPS[1])
            .unwrap()
            .clone();
        decline["body"]["decision"] = json!("decline");
        decline["body"]["watch"] = begin["watch"].clone();
        let declining = recorded_call(&mut wire, &decline).await;
        wire.send(
            &declining,
            FrameType::Response,
            &json!({"op": OPS[1], "outcome": "malformed-private-reply"}),
        )
        .await;
        play.until("only the decline has unknown outcome", |view| {
            view.is_some_and(|(_, rows)| {
                rows.iter()
                    .any(|row| row.0.identity() == identity && row.3 == LocalStatus::OutcomeUnknown)
                    && rows.iter().any(|row| {
                        row.0.identity() == &drawn[0].1 && row.3 == LocalStatus::AwaitingReply
                    })
            })
        })
        .await;
        wire.send(
            &in_check,
            FrameType::Response,
            &json!({"op": OPS[1], "outcome": "confirmed"}),
        )
        .await;
        play.until("the first attempt has confirmed", |view| {
            view.is_some_and(|(_, rows)| {
                rows.iter()
                    .any(|row| row.0.identity() == &drawn[0].1 && row.3 == LocalStatus::Confirmed)
            })
        })
        .await;
        Play::rejected(&drawn[1]).await;
        wire.quiet().await;
    }
}
