//! Read and watch routing to this computer or to the computer holding an Alfonso.

use std::{
    collections::HashSet,
    error::Error,
    fmt,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use serde::Serialize;
use serde_json::Value;
pub use subc_client_rs::{CallError, CallOptions, SubcConsumer, SubscribeOptions, Subscription};
use subc_protocol::ErrorBody;
use tokio::{
    sync::watch,
    time::{Instant, sleep},
};

use super::paired_approval::presence::PresenceWatchMode;
use super::{ChangeOrder, Op, busy_wait, request};

/// Ends the time a restarting part has to finish its work, at most once.
/// Returns whether there was such a time left to end.
pub async fn drain_now(consumer: &SubcConsumer, module_id: &str) -> Result<bool, String> {
    let reply = consumer
        .supervisor_drain_now(module_id)
        .await
        .map_err(|error| error.to_string())?;
    if reply.module_id != module_id {
        return Err("supervisor.drain_now answered for a different part".into());
    }
    Ok(reply.ended)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// The transport can reach a paired computer. The caller chooses the
    /// destination; it need not be where the agent is running.
    Holder,
    ThisComputer,
}

#[derive(Clone)]
pub enum Conn {
    Here(Arc<SubcConsumer>),
    Paired {
        fingerprint: String,
        link: Arc<dyn PairedLink>,
        name: Option<String>,
    },
}

impl Conn {
    /// A paired link can reconnect without changing which computer it reaches.
    pub fn same_connection(&self, other: &Self) -> bool {
        same_paired_connection(self.paired_fingerprint(), other.paired_fingerprint())
    }

    pub fn paired_fingerprint(&self) -> Option<&str> {
        match self {
            Self::Here(_) => None,
            Self::Paired { fingerprint, .. } => Some(fingerprint),
        }
    }

    pub async fn call(
        &self,
        op: Op,
        params: &impl Serialize,
        options: CallOptions,
    ) -> Result<Vec<u8>, CallError> {
        match self {
            Self::Here(consumer) => {
                let (target, identity, body) = request(op, params);
                super::call(consumer, target, identity, body, options).await
            }
            Self::Paired { link, name, .. } => {
                let module = paired_module(op)?;
                let (_, _, body) = request(op, params);
                let started = Instant::now();
                let mut left = options.timeout;
                loop {
                    let result = link
                        .call(module, body.clone(), left)
                        .await
                        .map_err(|error| error.call_error(Some(op.name()), name.as_deref()));
                    if let Some(wait) = busy_wait(module, &result)
                        && wait < options.timeout.saturating_sub(started.elapsed())
                    {
                        sleep(wait).await;
                        // A task may not be polled again right when the timer fires.
                        left = options.timeout.saturating_sub(started.elapsed());
                        if !left.is_zero() {
                            continue;
                        }
                    }
                    return result;
                }
            }
        }
    }

    pub async fn watch(
        &self,
        op: Op,
        params: &impl Serialize,
        options: SubscribeOptions,
    ) -> Result<Watch, CallError> {
        match self {
            Self::Here(consumer) => {
                let (target, identity, body) = request(op, params);
                let opened = consumer.subscribe(target.clone(), identity, body, options);
                super::copy_refused::seen(consumer, target, opened)
                    .await
                    .map(Watch::Here)
            }
            Self::Paired { link, name, .. } => {
                let module = paired_module(op)?;
                let params = serde_json::to_value(params).expect("watch params encode");
                let params = if params.is_null() {
                    b"{}".to_vec()
                } else {
                    serde_json::to_vec(&params).expect("watch params encode")
                };
                let stream = link
                    .watch(module, op.name(), params, options.route_open_timeout)
                    .await
                    .map_err(|error| error.call_error(None, name.as_deref()))?;
                Ok(Watch::Paired(PairedWatch::new(stream)))
            }
        }
    }

    /// Opens presence on the existing paired link; there is no local module
    /// fallback. The daemon's local review watch is a separate SDK operation.
    pub async fn watch_presence(
        &self,
        ready: bool,
        options: SubscribeOptions,
    ) -> Result<Watch, CallError> {
        let Self::Paired { link, name, .. } = self else {
            return Err(PairedError::Failed(PairedFailure::CannotBeReached).into());
        };
        let stream = link
            .watch_presence(ready, options.route_open_timeout)
            .await
            .map_err(|error| error.call_error(None, name.as_deref()))?;
        Ok(Watch::Paired(PairedWatch::new(stream)))
    }
}

/// Stops the remaining steps of one write without abandoning a call that
/// might already have reached its destination.
#[derive(Clone, Debug)]
pub struct CancelWrite(watch::Sender<bool>);

impl Default for CancelWrite {
    fn default() -> Self {
        Self(watch::channel(false).0)
    }
}

impl CancelWrite {
    pub fn cancel(&self) {
        self.0.send_replace(true);
    }

    pub fn cancelled(&self) -> bool {
        *self.0.borrow()
    }

    pub async fn wait(&self) {
        let _ = self.0.subscribe().wait_for(|cancelled| *cancelled).await;
    }
}

/// One authorized write and any supporting calls. All its steps use the
/// same connection, even if the Alfonso moves before the write finishes.
#[derive(Clone)]
pub struct Write {
    conn: Conn,
    cancel: Arc<CancelWrite>,
    retry_paired_move: bool,
}

impl Write {
    pub fn new(conn: Conn, cancel: Arc<CancelWrite>) -> Self {
        Self {
            conn,
            cancel,
            retry_paired_move: false,
        }
    }

    /// A page that holds its other changes to this target until the reply
    /// can wait through a freeze even on a paired link. That link doesn't
    /// hold its place in the queue between attempts.
    pub fn with_move_retry(mut self) -> Self {
        self.retry_paired_move = true;
        self
    }

    /// The connection every step of the write goes over.
    pub fn conn(&self) -> &Conn {
        &self.conn
    }

    /// What stops this write while it still waits to go out. It is gone
    /// once the write is.
    pub fn canceller(&self) -> std::sync::Weak<CancelWrite> {
        Arc::downgrade(&self.cancel)
    }

    fn check(&self) -> Result<(), CallError> {
        if self.cancel.cancelled() {
            return Err(PairedError::NotSent(PairedFailure::CannotBeReached).into());
        }
        Ok(())
    }

    pub async fn read(
        &self,
        op: Op,
        params: &impl Serialize,
        options: CallOptions,
    ) -> Result<Vec<u8>, CallError> {
        self.check()?;
        self.conn.call(op, params, options).await
    }

    pub async fn call(
        &self,
        op: Op,
        params: &impl Serialize,
        options: CallOptions,
    ) -> Result<Vec<u8>, CallError> {
        self.check()?;
        match &self.conn {
            Conn::Here(consumer) => {
                let (target, identity, body) = request(op, params);
                super::call(consumer, target, identity, body, options).await
            }
            Conn::Paired { .. } => self.send(op, management_body(op, params), options).await,
        }
    }

    /// Like an ordinary write, but without the usual local busy-store retry.
    /// When a move freezes the data, Prefrontal says it saved nothing; the
    /// same write can wait for the freeze to end.
    pub(super) async fn call_move_only(
        &self,
        op: Op,
        params: &impl Serialize,
        options: CallOptions,
    ) -> Result<Vec<u8>, CallError> {
        let Conn::Here(consumer) = &self.conn else {
            return self.call(op, params, options).await;
        };
        let (target, identity, body) = request(op, params);
        super::change_move::retry(options.timeout, Some(&self.cancel), |timeout| {
            consumer.call(
                target.clone(),
                identity.clone(),
                body.clone(),
                CallOptions {
                    timeout,
                    ..options.clone()
                },
            )
        })
        .await
    }

    /// Sends `body`, a `{method, params}` request for `op` built once and
    /// kept, so that a retry the person asks for sends the very same bytes.
    pub async fn send(
        &self,
        op: Op,
        body: Vec<u8>,
        options: CallOptions,
    ) -> Result<Vec<u8>, CallError> {
        self.check()?;
        match &self.conn {
            Conn::Here(consumer) => {
                let (target, identity, _) = request(op, &Value::Null);
                super::call(consumer, target, identity, body, options).await
            }
            Conn::Paired { link, name, .. } => {
                let module = paired_module(op)?;
                if self.retry_paired_move && super::is_prefrontal(module) {
                    return super::change_move::retry(
                        options.timeout,
                        Some(&self.cancel),
                        |left| {
                            let sent = link.change(
                                module,
                                op.change_order(),
                                body.clone(),
                                None,
                                left,
                                &self.cancel,
                            );
                            async move {
                                sent.await
                                    .map_err(|error| error.call_error(None, name.as_deref()))
                            }
                        },
                    )
                    .await;
                }
                link.change(
                    module,
                    op.change_order(),
                    body,
                    None,
                    options.timeout,
                    &self.cancel,
                )
                .await
                .map_err(|error| error.call_error(None, name.as_deref()))
            }
        }
    }

    pub async fn framed(
        &self,
        op: Op,
        params: &impl Serialize,
        payload: Vec<u8>,
        options: CallOptions,
    ) -> Result<Vec<u8>, CallError> {
        self.check()?;
        match &self.conn {
            Conn::Here(consumer) => {
                let (target, identity, _) = request(op, params);
                let head = serde_json::json!({"method": op.name(), "params": params});
                let reply = consumer
                    .call_framed_with_reply(target, identity, head, payload, options)
                    .await?;
                Ok(reply.body().to_vec())
            }
            Conn::Paired { link, name, .. } => {
                let module = paired_module(op)?;
                link.change(
                    module,
                    op.change_order(),
                    management_body(op, params),
                    Some(payload),
                    options.timeout,
                    &self.cancel,
                )
                .await
                .map_err(|error| error.call_error(None, name.as_deref()))
            }
        }
    }
}

pub fn management_body(op: Op, params: &impl Serialize) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({"method": op.name(), "params": params}))
        .expect("a request encodes")
}

fn same_paired_connection(left: Option<&str>, right: Option<&str>) -> bool {
    matches!((left, right), (Some(left), Some(right)) if left == right)
}

pub fn paired_module(op: Op) -> Result<&'static str, CallError> {
    let Some(module) = op.far_module().filter(|_| op.reach() == Reach::Holder) else {
        let error = LocalOnly(op);
        static LOGGED: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
        let mut logged = LOGGED
            .get_or_init(|| Mutex::new(HashSet::new()))
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if logged.insert(op.name()) {
            log_line!("{error}");
        }
        return Err(CallError::NotSent(Box::new(error)));
    };
    Ok(module)
}

/// The app has no link to this computer's daemon, so it handed the client
/// nothing.
#[derive(Debug)]
pub(super) struct NoLink;

impl fmt::Display for NoLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("no link")
    }
}

impl Error for NoLink {}

/// The app decided not to send a request, for the reason it holds.
#[derive(Debug)]
pub(super) struct Withheld(pub(super) &'static str);

impl fmt::Display for Withheld {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl Error for Withheld {}

#[derive(Debug)]
pub struct LocalOnly(pub Op);

impl fmt::Display for LocalOnly {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} can only be sent to this computer", self.0.name())
    }
}

impl Error for LocalOnly {}

pub type PairedFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// One link per paired computer. The link manages reconnects and reports when
/// the computer can't be reached; core decides which operations may be sent.
pub trait PairedLink: Send + Sync {
    /// Links without catalog evidence do not offer paired Details actions.
    fn details_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        None
    }

    /// What the computer's catalog says of the checked Dismiss
    /// ([`CatalogOp::checked_dismiss`]), observed from the catalog the link
    /// already holds. None for a link with no catalog evidence: whether the
    /// computer offers it stays unknown, and Dismiss stays offered.
    fn question_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        None
    }

    /// What the computer's catalog says of the history of answers
    /// ([`CatalogOp::answer_history`]), observed in the same way. None for a
    /// link with no catalog evidence: that computer is never asked for it.
    fn history_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        None
    }

    /// The chart operation as the computer itself advertises it.
    fn steps_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        None
    }

    /// What the computer's catalog says of registering a second key there
    /// ([`CatalogOp::second_key`]), observed in the same way. None for a link
    /// with no catalog evidence: nothing is registered there.
    fn second_key_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        None
    }

    /// Which restore review operations the paired computer offers on this link.
    fn automation_restore_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        None
    }

    fn call(
        &self,
        module: &'static str,
        body: Vec<u8>,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>>;

    /// `order` says which of the app's earlier changes to this computer have
    /// to be settled before this one goes out.
    fn change<'a>(
        &'a self,
        _module: &'static str,
        _order: ChangeOrder,
        _head: Vec<u8>,
        _payload: Option<Vec<u8>>,
        _deadline: Duration,
        _cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        Box::pin(async { Err(PairedError::NotSent(PairedFailure::CannotBeReached)) })
    }

    /// Send only on the session that supplied this capability. A link that
    /// can't check the route must refuse it rather than use ordinary change.
    fn answer_presence<'a>(
        &'a self,
        _route: &'a PresenceReplyRoute,
        _body: Vec<u8>,
        _cutoff: std::time::Instant,
        _cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        Box::pin(async { Err(PairedError::NotSent(PairedFailure::CannotBeReached)) })
    }

    /// The deadline is for opening the watch, not for receiving its events.
    fn watch(
        &self,
        module: &'static str,
        method: &'static str,
        params: Vec<u8>,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>>;

    fn watch_presence(
        &self,
        _ready: bool,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        self.watch(
            "callosum",
            Op::CallosumPresenceWatch.name(),
            br#"{"any_device":true}"#.to_vec(),
            deadline,
        )
    }
}

pub trait PairedStream: Send {
    /// Yields events until a clean end (`Ok(None)`) or one terminal error.
    /// Dropping a pending read must not lose an event: readers can time out
    /// a read to check whether the watch is still wanted.
    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>>;

    /// Transport doubles without session evidence can only supply short notices.
    fn delivered_presence_mode(&self) -> PresenceWatchMode {
        PresenceWatchMode::Shared
    }

    fn presence_reply_route(&self) -> Option<PresenceReplyRoute> {
        None
    }

    /// Let a test delay delivery of the terminal result, not the
    /// event (or end of events) that precedes it.
    #[cfg(feature = "test-support")]
    fn test_end_delay(&mut self) -> Option<tokio::sync::oneshot::Receiver<()>> {
        None
    }
}

#[derive(Clone, Debug)]
pub enum PairedError {
    Refused {
        code: String,
        message: String,
        detail: Option<Value>,
    },
    Failed(PairedFailure),
    NotSent(PairedFailure),
    OperationNotShared,
}

#[derive(Debug)]
pub(super) struct PairedNotSent(pub(super) PairedFailure);

impl fmt::Display for PairedNotSent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl Error for PairedNotSent {}

#[derive(Debug)]
pub(super) struct ReadNotShared {
    pub(super) method: Option<&'static str>,
    pub(super) computer: Option<String>,
}

impl fmt::Display for ReadNotShared {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", PairedFailure::ReadNotShared)?;
        if let Some(method) = self.method {
            write!(f, " (method={method:?})")?;
        }
        Ok(())
    }
}

impl Error for ReadNotShared {}

/// Nothing was sent, because the paired computer and this app share no
/// version of their protocol. Only an update of one of them helps; the link
/// tries again by itself.
#[derive(Debug)]
pub struct TooOld {
    /// Whether this app is the older one, not the computer.
    app: bool,
    computer: Option<String>,
}

impl fmt::Display for TooOld {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}",
            if self.app {
                PairedFailure::AppTooOld
            } else {
                PairedFailure::ComputerTooOld
            }
        )
    }
}

impl Error for TooOld {}

impl TooOld {
    pub fn from_call(error: &CallError) -> Option<&Self> {
        match error {
            CallError::NotSent(source) => source.downcast_ref(),
            _ => None,
        }
    }

    /// Whether this app is the one to update, not the computer.
    pub fn app_is_older(&self) -> bool {
        self.app
    }

    /// The same in words for the person.
    pub fn words(&self) -> String {
        let computer = self.computer.as_deref();
        if self.app {
            app_too_old(computer.unwrap_or("the other computer"))
        } else {
            let computer = computer.unwrap_or("The other computer");
            format!("{computer}{COMPUTER_IS_OLDER}")
        }
    }
}

const APP_IS_OLDER: &str = "This Alfonso is too old to connect to ";
const COMPUTER_IS_OLDER: &str = " needs a CortexKit update before Alfonso can connect.";

/// [`TooOld::words`] for an app that is older than `computer` needs.
pub fn app_too_old(computer: &str) -> String {
    format!("{APP_IS_OLDER}{computer}. Update Alfonso.")
}

/// Whether a failure's words for the person are [`TooOld::words`].
pub fn says_too_old(words: &str) -> bool {
    words.starts_with(APP_IS_OLDER) || words.ends_with(COMPUTER_IS_OLDER)
}

impl ReadNotShared {
    pub(super) fn from_call(error: &CallError) -> Option<&Self> {
        match error {
            CallError::NotSent(source) => source.downcast_ref(),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairedFailure {
    TimedOut,
    Restoring,
    CannotBeReached,
    /// A change ran on the other computer, but its answer is missing here.
    /// Never a reason to send it again.
    AnswerGone,
    ReadNotShared,
    PermissionsNotShared,
    /// The computer and this app share no version of their protocol, and the
    /// app is the older one.
    AppTooOld,
    /// The same, and the computer is the older one.
    ComputerTooOld,
}

impl fmt::Display for PairedFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TimedOut => "paired link timed out",
            Self::Restoring => "paired computer is being restored",
            Self::CannotBeReached => "paired computer is not reachable",
            Self::AnswerGone => "the change ran on the other computer, but its answer is missing",
            Self::ReadNotShared => "paired computer’s catalog doesn’t share this read",
            Self::PermissionsNotShared => {
                "paired computer doesn’t share the list of its permissions or their removal"
            }
            Self::AppTooOld => "this app is too old for the paired computer",
            Self::ComputerTooOld => "paired computer is too old for this app",
        })
    }
}

impl Error for PairedFailure {}

/// Whether a call failed on its way to another computer, or because only
/// this computer or only a paired one takes it. None of these says anything
/// about this computer's own service.
pub(super) fn through_paired(error: &CallError) -> bool {
    match error {
        CallError::NotSent(source) | CallError::OutcomeUnknown(source) => {
            source.is::<PairedNotSent>()
                || source.is::<PairedFailure>()
                || source.is::<TooOld>()
                || source.is::<DetailsUnavailable>()
                || source.is::<LocalOnly>()
        }
        _ => false,
    }
}

impl From<PairedError> for CallError {
    fn from(error: PairedError) -> Self {
        error.call_error(None, None)
    }
}

impl PairedError {
    fn call_error(self, method: Option<&'static str>, computer: Option<&str>) -> CallError {
        match self {
            Self::Refused {
                code,
                message,
                detail,
            } => CallError::Module(ErrorBody {
                code,
                message,
                detail,
            }),
            Self::NotSent(PairedFailure::ReadNotShared)
            | Self::Failed(PairedFailure::ReadNotShared) => {
                CallError::NotSent(Box::new(ReadNotShared {
                    method,
                    computer: computer
                        .filter(|name| !name.trim().is_empty())
                        .map(str::to_owned),
                }))
            }
            Self::Failed(reason @ (PairedFailure::AppTooOld | PairedFailure::ComputerTooOld))
            | Self::NotSent(reason @ (PairedFailure::AppTooOld | PairedFailure::ComputerTooOld)) => {
                CallError::NotSent(Box::new(TooOld {
                    app: reason == PairedFailure::AppTooOld,
                    computer: computer
                        .filter(|name| !name.trim().is_empty())
                        .map(str::to_owned),
                }))
            }
            Self::Failed(reason) => CallError::OutcomeUnknown(Box::new(reason)),
            Self::NotSent(reason) => CallError::NotSent(Box::new(PairedNotSent(reason))),
            Self::OperationNotShared => CallError::NotSent(Box::new(DetailsUnavailable)),
        }
    }
}

/// Owns the subscription so dropping the watch also ends the stream.
pub enum Watch {
    Here(Subscription),
    Paired(PairedWatch),
}

pub struct PairedWatch {
    stream: Box<dyn PairedStream>,
    end: Option<Result<(), PairedError>>,
    delivered: bool,
}

impl PairedWatch {
    fn new(stream: Box<dyn PairedStream>) -> Self {
        Self {
            stream,
            end: None,
            delivered: false,
        }
    }
}

impl Watch {
    pub async fn next(&mut self) -> Option<Vec<u8>> {
        match self {
            Self::Here(watch) => watch.events().recv().await,
            Self::Paired(watch) => {
                if watch.end.is_none() {
                    watch.end = Some(match watch.stream.next().await {
                        Ok(Some(bytes)) => {
                            watch.delivered = true;
                            return Some(bytes);
                        }
                        Ok(None) => Ok(()),
                        Err(error) => Err(error),
                    });
                }
                None
            }
        }
    }

    /// Keeps the mode paired with the original bytes, before JSON decoding.
    pub async fn next_presence(&mut self) -> Option<(PresenceWatchMode, Vec<u8>)> {
        let bytes = self.next().await?;
        match self {
            Self::Paired(watch) => Some((watch.stream.delivered_presence_mode(), bytes)),
            Self::Here(_) => None,
        }
    }

    /// Ask after [`Self::next`] returns `None`: a refusal may arrive only
    /// when the provider has examined the request and closed the stream.
    /// Asked earlier, it waits for the end, as it does for a `Here` watch,
    /// and the events still to come are not delivered: the caller has
    /// stopped reading them.
    pub async fn ended(&mut self) -> Result<(), CallError> {
        match self {
            Self::Here(watch) => super::ended(watch).await,
            Self::Paired(watch) => loop {
                // Events consumed here are not delivered to the caller.
                watch.delivered = false;
                if let Some(end) = &watch.end {
                    #[cfg(feature = "test-support")]
                    if let Some(resume) = watch.stream.test_end_delay() {
                        let _ = resume.await;
                    }
                    return end.clone().map_err(Into::into);
                }
                watch.end = match watch.stream.next().await {
                    Ok(Some(_)) => None,
                    Ok(None) => Some(Ok(())),
                    Err(error) => Some(Err(error)),
                };
            },
        }
    }
}

pub mod details_catalog;
pub use details_catalog::{
    CatalogKind, CatalogOp, DETAILS_OFFERS, DetailsCatalog, DetailsCatalogWatch,
    DetailsUnavailable, PairedCatalogView, PairedCatalogWatch, PairedPermissions,
};

mod snapshot;
pub(crate) use snapshot::not_offered_code;
pub use snapshot::{watch_persona_list, watch_snapshot_params};

mod presence_reply;
pub use presence_reply::PresenceReplyRoute;

#[cfg(any(test, feature = "test-support"))]
pub mod fake;
#[cfg(any(test, feature = "test-support"))]
pub mod reach_table;
#[cfg(test)]
pub mod tests;
