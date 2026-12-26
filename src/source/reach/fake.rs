//! A computer for tests, reached through core's `PairedLink`: it records
//! every operation it is asked and answers each from a pinned reply.

pub(crate) mod chats;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use alfonso_core::wire::Op;
use alfonso_core::wire::conn::{
    CancelWrite, CatalogKind, CatalogOp, Conn, PairedCatalogView, PairedCatalogWatch, PairedError,
    PairedFailure, PairedFuture, PairedLink, PairedStream,
};
use serde_json::{Value, json};
use subc_protocol::{ErrorBody, Flags, Frame, FrameType, Priority};
use subc_transport::{read_frame, write_frame};
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::{JoinHandle, JoinSet};

use crate::source::Live;
use crate::source::settings_reads::shared::offline_transport;

/// One operation the computer was asked.
#[derive(Clone, Debug)]
pub(crate) struct Asked {
    pub(crate) method: String,
    pub(crate) params: Value,
    pub(crate) watch: bool,
    pub(crate) write: bool,
}

impl Asked {
    /// Whether the operation names `word` anywhere in its parameters: an
    /// Alfonso's id or one of its sessions.
    pub(crate) fn names(&self, word: &str) -> bool {
        fn find(value: &Value, word: &str) -> bool {
            match value {
                Value::String(text) => text == word,
                Value::Array(items) => items.iter().any(|item| find(item, word)),
                Value::Object(members) => members.values().any(|item| find(item, word)),
                _ => false,
            }
        }
        find(&self.params, word)
    }
}

#[derive(Default)]
struct Held {
    asked: Vec<Asked>,
    /// Return all other replies, including any prerequisite reads.
    pause: HashMap<String, tokio::sync::oneshot::Receiver<()>>,
    /// A read's replies by method, each for the parameters that hold every
    /// member of its pattern; a read no reply fits is refused.
    replies: HashMap<String, Vec<Reply>>,
    /// A watch's events by method; it then stays open with nothing more.
    events: HashMap<String, Vec<Vec<u8>>>,
    /// What each watch of a method sends after its events, one receiver
    /// for each watch in the order they open.
    live_events: HashMap<String, VecDeque<mpsc::UnboundedReceiver<Vec<u8>>>>,
    subscribe_errors: HashMap<String, PairedError>,
    watch_ends: HashMap<String, Result<(), PairedError>>,
    end_holds: HashMap<String, (oneshot::Sender<()>, oneshot::Receiver<()>)>,
    /// What the lists of all chats say of calls: the records of their makers.
    records: Vec<Value>,
    /// The chats that were asked for as lists.
    chats: Vec<chats::Chat>,
}

type Reply = (Value, Result<Vec<u8>, PairedError>);

/// A paired computer that answers from pinned replies.
pub(crate) struct Recorder {
    held: Mutex<Held>,
    /// While false, every read waits before it answers.
    open: watch::Sender<bool>,
    /// The methods whose every reply waits.
    held_back: watch::Sender<HashSet<String>>,
    /// The reads answered, by method.
    answered: Arc<Mutex<HashMap<String, usize>>>,
    /// The events its watches are done with, by method.
    handled: Arc<Mutex<HashMap<String, usize>>>,
    watching: Arc<AtomicUsize>,
    /// The operations it shares with the details dialog, once a test says.
    /// Without one it gives no catalog, as a link without one doesn't.
    catalog: Mutex<Option<Catalog>>,
    /// Raised by every change of the catalog, for its observations.
    catalog_changes: watch::Sender<u64>,
    /// While false, a reviewed change waits before its last checks, as one
    /// held up on its way to the coordinator would.
    changes_open: watch::Sender<bool>,
    /// While set, every read and every new watch fails as one to a computer
    /// that can't be reached does.
    failing: AtomicBool,
    /// Counts the times every open watch was ended at once.
    ended: watch::Sender<u64>,
    /// Itself, for the catalog views that send through it.
    this: Weak<Recorder>,
}

impl Default for Recorder {
    fn default() -> Self {
        Self {
            held: Mutex::default(),
            open: watch::Sender::new(true),
            held_back: watch::Sender::default(),
            answered: Arc::default(),
            handled: Arc::default(),
            watching: Arc::default(),
            catalog: Mutex::default(),
            catalog_changes: watch::Sender::new(0),
            changes_open: watch::Sender::new(true),
            failing: AtomicBool::default(),
            ended: watch::Sender::new(0),
            this: Weak::new(),
        }
    }
}

impl Recorder {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new_cyclic(|this| Self {
            this: this.clone(),
            ..Self::default()
        })
    }

    /// The connection a read through this computer goes over.
    pub(crate) fn conn(self: &Arc<Self>, fingerprint: &str) -> Conn {
        Conn::Paired {
            fingerprint: fingerprint.into(),
            name: None,
            link: self.clone(),
        }
    }

    /// The same, as the link the account lookup hands out.
    pub(crate) fn link(self: &Arc<Self>) -> Arc<dyn PairedLink> {
        self.clone()
    }

    /// Stands in for this computer in `live`. The reads and watches the app
    /// makes here come to this recorder, and so does every call it sends
    /// over this computer's own client, as the details' Save does: the real
    /// client takes those to a private daemon, which asks the recorder and
    /// answers as it does. Nothing outside the test is reached. The daemon
    /// ends when what this returns is dropped.
    pub(crate) fn serve_here(self: &Arc<Self>, live: &Live) -> Daemon {
        live.stand_in_here(self.conn("this-computer"));
        self.serve_all_here(live)
    }

    /// The same, but the reads and watches made here go over that client
    /// too, as they do in the app. Made of reads this computer's own plugins
    /// and abilities no other way.
    pub(crate) fn serve_all_here(self: &Arc<Self>, live: &Live) -> Daemon {
        let (file, accept) = offline_transport::listen(&live.runtime);
        let worker = live.runtime.spawn(serve(accept, Arc::downgrade(self)));
        let consumer = file.connect(&live.runtime);
        assert!(live.consumer.set(consumer).is_ok(), "one client");
        Daemon {
            _file: file,
            worker,
        }
    }

    pub(crate) fn reply(&self, method: &str, reply: impl Into<Vec<u8>>) -> &Self {
        self.reply_when(method, Value::Object(Default::default()), reply)
    }

    /// The chats' lists have these records on their calls.
    pub(crate) fn records(&self, records: &[u8]) -> &Self {
        let records = serde_json::from_slice(records).expect("records are JSON");
        self.held.lock().unwrap().records.push(records);
        self
    }

    /// Replies to a read of `method` whose parameters hold every member of
    /// `pattern`.
    pub(crate) fn reply_when(
        &self,
        method: &str,
        pattern: Value,
        reply: impl Into<Vec<u8>>,
    ) -> &Self {
        self.answer_when(method, pattern, Ok(reply.into()))
    }

    pub(crate) fn refuse_when(&self, method: &str, pattern: Value, frame: &[u8]) -> &Self {
        self.answer_when(method, pattern, Err(refusal(frame)))
    }

    pub(crate) fn replace_with_refusal(&self, method: &str, pattern: Value, frame: &[u8]) {
        self.replace_answer(method, pattern, Err(refusal(frame)));
    }

    pub(crate) fn fed_error(&self, method: &str, error: alfonso_fed::LinkError) -> &Self {
        self.answer_when(
            method,
            serde_json::json!({}),
            Err(crate::source::fed_link::paired_error(error)),
        )
    }

    /// Changes what the next matching call will see without changing replies in flight.
    pub(crate) fn replace_reply_when(&self, method: &str, pattern: Value, reply: &[u8]) {
        self.replace_answer(method, pattern, Ok(reply.to_vec()));
    }

    pub(crate) fn replace_answer(
        &self,
        method: &str,
        pattern: Value,
        replacement: Result<Vec<u8>, PairedError>,
    ) {
        let mut held = self.held.lock().unwrap();
        let (_, answer) = held
            .replies
            .get_mut(method)
            .unwrap()
            .iter_mut()
            .find(|(was, _)| *was == pattern)
            .expect("replacing a recorded reply");
        *answer = replacement;
    }

    pub(crate) fn answer_when(
        &self,
        method: &str,
        pattern: Value,
        reply: Result<Vec<u8>, PairedError>,
    ) -> &Self {
        self.held
            .lock()
            .unwrap()
            .replies
            .entry(method.into())
            .or_default()
            .push((pattern, reply));
        self
    }

    pub(crate) fn events(&self, method: &str, events: Vec<Vec<u8>>) -> &Self {
        self.held
            .lock()
            .unwrap()
            .events
            .insert(method.into(), events);
        self
    }

    /// Delivers changes to the first watch after it has started; later watches stay open.
    pub(crate) fn live_events(&self, method: &str) -> mpsc::UnboundedSender<Vec<u8>> {
        self.events(method, Vec::new());
        self.held.lock().unwrap().live_events.remove(method);
        self.next_live_events(method)
    }

    /// Delivers changes to the next watch of `method` that has none yet,
    /// after the events every watch of it sends. Dropping the sender ends
    /// that watch cleanly.
    pub(crate) fn next_live_events(&self, method: &str) -> mpsc::UnboundedSender<Vec<u8>> {
        let (send, receive) = mpsc::unbounded_channel();
        self.held
            .lock()
            .unwrap()
            .live_events
            .entry(method.into())
            .or_default()
            .push_back(receive);
        send
    }

    /// The next subscribe fails without opening a stream.
    pub(crate) fn refuse_subscribe(&self, method: &str, error: PairedError) {
        self.held
            .lock()
            .unwrap()
            .subscribe_errors
            .insert(method.into(), error);
    }

    /// Once the next stream has sent its scripted events, it ends with this result.
    pub(crate) fn end_watch(&self, method: &str, result: Result<(), PairedError>) {
        self.held
            .lock()
            .unwrap()
            .watch_ends
            .insert(method.into(), result);
    }

    /// For the next stream, signal when `ended()` is polled and wait until
    /// the test releases it. The watch has already observed its last event.
    pub(crate) fn hold_watch_end(
        &self,
        method: &str,
    ) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
        let (entered, waiting) = oneshot::channel();
        let (release, resume) = oneshot::channel();
        let old = self
            .held
            .lock()
            .unwrap()
            .end_holds
            .insert(method.into(), (entered, resume));
        assert!(old.is_none(), "a hold is already set for {method}");
        (waiting, release)
    }

    /// Holds every read's answer until [`Self::answer`].
    pub(crate) fn hold(&self) {
        self.open.send_replace(false);
    }

    pub(crate) fn answer(&self) {
        self.open.send_replace(true);
    }

    /// Makes every read and new watch from now on fail, or answer again.
    pub(crate) fn fail(&self, failing: bool) {
        self.failing.store(failing, Ordering::SeqCst);
    }

    /// Ends every watch open now, as a module that restarts does. A watch
    /// opened after it starts over with the events its method has.
    pub(crate) fn end_watches(&self) {
        self.ended.send_modify(|times| *times += 1);
    }

    /// Pause the next reply to this method after recording the request.
    pub(crate) fn pause_reply(&self, method: &str) -> tokio::sync::oneshot::Sender<()> {
        let (resume, wait) = tokio::sync::oneshot::channel();
        self.held.lock().unwrap().pause.insert(method.into(), wait);
        resume
    }

    /// Holds back every reply to `method`, however often it is asked, until
    /// [`Self::release_replies`].
    pub(crate) fn hold_replies(&self, method: &str) {
        self.held_back
            .send_modify(|held| assert!(held.insert(method.into()), "held already"));
    }

    pub(crate) fn release_replies(&self, method: &str) {
        self.held_back
            .send_modify(|held| assert!(held.remove(method), "not held"));
    }

    pub(crate) fn asked(&self) -> Vec<Asked> {
        self.held.lock().unwrap().asked.clone()
    }

    /// How many reads of `method` it has answered.
    pub(crate) fn answered(&self, method: &str) -> usize {
        self.answered
            .lock()
            .unwrap()
            .get(method)
            .copied()
            .unwrap_or_default()
    }

    /// How many events its watches of `method` are done with. A watch is
    /// done with one once it asks for the next: whatever the event has the
    /// app do is then waiting for the window, if not taken yet.
    pub(crate) fn handled(&self, method: &str) -> usize {
        let handled = self.handled.lock().unwrap();
        handled.get(method).copied().unwrap_or_default()
    }

    /// How many of its watches are open now.
    pub(crate) fn watching(&self) -> usize {
        self.watching.load(Ordering::SeqCst)
    }

    pub(crate) fn watching_method(&self, method: &str) -> bool {
        self.asked()
            .iter()
            .any(|asked| asked.watch && asked.method == method)
    }

    /// Gives the computer a catalog that shares `ops` with the details
    /// dialog, or changes what it shares. An operation it stops sharing is
    /// seen withdrawn at once: a review made before needs a fresh one, even
    /// once it is shared again.
    pub(crate) fn offer(&self, ops: &[Op]) {
        self.offer_catalog(ops.iter().map(|&op| catalog_op(op)).collect());
    }

    /// Advertise exactly these methods, including any the app doesn't use.
    pub(crate) fn offer_catalog(&self, offered: Vec<CatalogOp>) {
        let mut held = self.catalog.lock().unwrap();
        let catalog = held.get_or_insert_with(Catalog::default);
        catalog.tokens.retain(|(op, valid)| {
            let kept = offered.contains(op);
            if !kept {
                valid.store(false, Ordering::Release);
            }
            kept
        });
        for op in &offered {
            if !catalog.tokens.iter().any(|(held, _)| held == op) {
                catalog.tokens.push((*op, Arc::new(AtomicBool::new(true))));
            }
        }
        catalog.offered = offered;
        catalog.generation += 1;
        catalog.live = true;
        drop(held);
        self.catalog_changes.send_modify(|changes| *changes += 1);
    }

    /// Holds every reviewed change before its last checks until
    /// [`Self::release_changes`].
    pub(crate) fn hold_changes(&self) {
        self.changes_open.send_replace(false);
    }

    pub(crate) fn release_changes(&self) {
        self.changes_open.send_replace(true);
    }

    /// How many reviewed changes wait before their last checks.
    pub(crate) fn changes_waiting(&self) -> usize {
        self.changes_open.receiver_count()
    }

    /// The session its catalog came on ends and another starts, sharing the
    /// same operations: nothing reviewed on the old one goes over the new.
    pub(crate) fn replace_session(&self) {
        let mut held = self.catalog.lock().unwrap();
        let catalog = held.as_mut().expect("a catalog to replace");
        for (_, valid) in catalog.tokens.drain(..) {
            valid.store(false, Ordering::Release);
        }
        catalog.tokens = catalog
            .offered
            .iter()
            .map(|op| (*op, Arc::new(AtomicBool::new(true))))
            .collect();
        catalog.session += 1;
        catalog.generation = 1;
        drop(held);
        self.catalog_changes.send_modify(|changes| *changes += 1);
    }

    fn view(&self) -> Option<CatalogView> {
        let held = self.catalog.lock().unwrap();
        let catalog = held.as_ref().filter(|catalog| catalog.live)?;
        Some(CatalogView {
            recorder: self.this.clone(),
            session: catalog.session,
            generation: catalog.generation,
            offers: catalog.tokens.clone(),
        })
    }

    /// Checks `required` on the session `session`, as the paired transport
    /// checks a reviewed catalog before it sends.
    fn recheck(
        &self,
        session: u64,
        offers: &[(CatalogOp, Arc<AtomicBool>)],
        required: &[CatalogOp],
    ) -> Result<(), PairedError> {
        let held = self.catalog.lock().unwrap();
        let Some(catalog) = held
            .as_ref()
            .filter(|catalog| catalog.live && catalog.session == session)
        else {
            return Err(PairedError::NotSent(PairedFailure::CannotBeReached));
        };
        for op in required {
            let valid = offers
                .iter()
                .find_map(|(held, valid)| (held == op).then_some(valid));
            if !catalog.offered.contains(op) {
                if let Some(valid) = valid {
                    valid.store(false, Ordering::Release);
                }
                return Err(PairedError::OperationNotShared);
            }
            if !valid.is_some_and(|valid| valid.load(Ordering::Acquire)) {
                return Err(PairedError::OperationNotShared);
            }
        }
        Ok(())
    }

    /// Records that a watch of `method` was asked for, and opens it.
    fn open_watch(&self, method: &str, params: Value) -> Result<Events, PairedError> {
        let mut held = self.held.lock().unwrap();
        held.asked.push(Asked {
            method: method.into(),
            params: params.clone(),
            watch: true,
            write: false,
        });
        if let Some(error) = held.subscribe_errors.remove(method) {
            return Err(error);
        }
        if self.failing.load(Ordering::SeqCst) {
            return Err(PairedError::Failed(PairedFailure::CannotBeReached));
        }
        let live = held
            .live_events
            .get_mut(method)
            .and_then(VecDeque::pop_front);
        let (end, hold) = (
            held.watch_ends.remove(method),
            held.end_holds.remove(method),
        );
        let mut events = held.events.get(method).cloned();
        let (mut live, mut end) = (live, end);
        if method == chats::WATCH && events.is_none() {
            match chats::open(&mut held, &params) {
                Some(Ok((opening, rest))) => (events, live) = (Some(vec![opening]), Some(rest)),
                // A refusal is how a watch ends.
                Some(Err(refused)) => (events, end) = (Some(Vec::new()), Some(Err(refused))),
                None => {}
            }
        }
        let events = events.ok_or(PairedError::Failed(PairedFailure::CannotBeReached))?;
        self.watching.fetch_add(1, Ordering::SeqCst);
        Ok(Events {
            events,
            live,
            watching: self.watching.clone(),
            end,
            hold,
            method: method.into(),
            gave: false,
            handled: self.handled.clone(),
            ended: self.ended.subscribe(),
        })
    }

    fn request(
        &self,
        body: Vec<u8>,
        write: bool,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        let body: Value = serde_json::from_slice(&body).unwrap_or_default();
        let method = body["method"].as_str().unwrap_or_default().to_owned();
        let (reply, pause) = {
            let mut held = self.held.lock().unwrap();
            held.asked.push(Asked {
                method: method.clone(),
                params: body["params"].clone(),
                watch: false,
                write,
            });
            let params = &body["params"];
            let reply = held.replies.get(&method).and_then(|replies| {
                replies
                    .iter()
                    .find(|(pattern, _)| fits(params, pattern))
                    .map(|(_, reply)| reply.clone())
            });
            let reply = match reply {
                None if method == chats::READ => chats::read(&mut held, params),
                pinned => pinned,
            };
            if method == chats::SEND
                && let Some(Ok(reply)) = &reply
            {
                chats::takes(&mut held, params, reply);
            }
            (reply, held.pause.remove(&method))
        };
        let mut open = self.open.subscribe();
        let mut held_back = self.held_back.subscribe();
        let answered = self.answered.clone();
        let failing = self.failing.load(Ordering::SeqCst);
        Box::pin(async move {
            let _ = open.wait_for(|open| *open).await;
            let _ = held_back.wait_for(|held| !held.contains(&method)).await;
            if let Some(resume) = pause {
                let _ = resume.await;
            }
            *answered.lock().unwrap().entry(method.clone()).or_default() += 1;
            if failing {
                return Err(PairedError::Failed(PairedFailure::CannotBeReached));
            }
            reply.unwrap_or_else(|| {
                Err(PairedError::Refused {
                    code: "not_here".into(),
                    message: format!("{method} has no pinned reply"),
                    detail: None,
                })
            })
        })
    }
}

impl PairedLink for Recorder {
    fn details_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        self.catalog.lock().unwrap().as_ref()?;
        Some(Box::new(CatalogWatch {
            recorder: self.this.clone(),
            changes: self.catalog_changes.subscribe(),
            initial: true,
            seen: None,
        }))
    }

    /// The same catalog: a test offers the checked Dismiss with the rest.
    fn question_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        self.details_catalog()
    }

    fn history_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        self.details_catalog()
    }

    fn second_key_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        self.details_catalog()
    }

    fn call(
        &self,
        _: &'static str,
        body: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        self.request(body, false)
    }

    fn change<'a>(
        &'a self,
        _: &'static str,
        _: alfonso_core::wire::ChangeOrder,
        head: Vec<u8>,
        _: Option<Vec<u8>>,
        _: Duration,
        cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        if cancel.cancelled() {
            return Box::pin(async { Err(PairedError::NotSent(PairedFailure::CannotBeReached)) });
        }
        self.request(head, true)
    }

    fn watch(
        &self,
        _: &'static str,
        method: &'static str,
        params: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        let params = serde_json::from_slice(&params).unwrap_or_default();
        let opened = self.open_watch(method, params);
        Box::pin(async move { opened.map(|events| Box::new(events) as Box<dyn PairedStream>) })
    }
}

pub(crate) fn refusal(frame: &[u8]) -> PairedError {
    let body: Value = serde_json::from_slice(frame).unwrap();
    PairedError::Refused {
        code: body["code"].as_str().unwrap().into(),
        message: body["message"].as_str().unwrap().into(),
        detail: body.get("detail").cloned(),
    }
}

/// Whether `params` holds every member of `pattern`, recursively.
fn fits(params: &Value, pattern: &Value) -> bool {
    match pattern {
        Value::Object(members) => members
            .iter()
            .all(|(name, member)| fits(&params[name.as_str()], member)),
        other => params == other,
    }
}

struct Events {
    events: Vec<Vec<u8>>,
    live: Option<mpsc::UnboundedReceiver<Vec<u8>>>,
    watching: Arc<AtomicUsize>,
    end: Option<Result<(), PairedError>>,
    hold: Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>,
    method: String,
    /// It gave an event and hasn't been asked for another since.
    gave: bool,
    handled: Arc<Mutex<HashMap<String, usize>>>,
    /// Changes once every watch open then is to end.
    ended: watch::Receiver<u64>,
}

impl PairedStream for Events {
    fn test_end_delay(&mut self) -> Option<oneshot::Receiver<()>> {
        let (entered, resume) = self.hold.take()?;
        let _ = entered.send(());
        Some(resume)
    }

    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
        if std::mem::take(&mut self.gave) {
            let mut handled = self.handled.lock().unwrap();
            *handled.entry(self.method.clone()).or_default() += 1;
        }
        if self.events.is_empty() {
            let ended = &mut self.ended;
            if let Some(live) = &mut self.live {
                let (end, gave) = (&mut self.end, &mut self.gave);
                return Box::pin(async move {
                    let event = tokio::select! {
                        event = live.recv() => event,
                        Ok(()) = ended.changed() => None,
                    };
                    match event {
                        Some(event) => {
                            *gave = true;
                            Ok(Some(event))
                        }
                        None => end.take().unwrap_or(Ok(())).map(|()| None),
                    }
                });
            }
            if let Some(result) = self.end.take() {
                return Box::pin(async move { result.map(|()| None) });
            }
            return Box::pin(async move {
                if ended.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
                Ok(None)
            });
        }
        let event = self.events.remove(0);
        self.gave = true;
        Box::pin(async move { Ok(Some(event)) })
    }
}

impl Drop for Events {
    fn drop(&mut self) {
        self.watching.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The private daemon behind [`Recorder::serve_here`].
pub(crate) struct Daemon {
    _file: offline_transport::ConnectionFile,
    worker: JoinHandle<()>,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

/// Answers the client's one connection from `recorder`. Each call is
/// answered on its own, and so is each watch, so one whose reply the test
/// holds back keeps no other waiting.
async fn serve(mut accept: offline_transport::Accept, recorder: Weak<Recorder>) {
    let (mut reader, writer) = tokio::io::split(accept.next().await);
    let writer = Arc::new(tokio::sync::Mutex::new(writer));
    let mut calls = JoinSet::new();
    // Dropping one of these ends the watch it is kept for.
    let mut watches = HashMap::new();
    let mut routes = 0_u16;
    while let Ok(Some(frame)) = read_frame(&mut reader).await {
        let corr = frame.header.corr;
        if frame.header.ty != FrameType::Request {
            if frame.header.ty == FrameType::Cancel {
                watches.remove(&(frame.header.channel, corr));
            }
            continue;
        }
        let body: Value = serde_json::from_slice(&frame.body).unwrap_or_default();
        if body["op"] == "route.open" {
            routes += 1;
            let opened = json!({"op": "route.open", "route_channel": routes, "route_epoch": 1});
            let writer = &mut *writer.lock().await;
            offline_transport::answer(writer, &frame, FrameType::Response, corr, opened).await;
            continue;
        }
        let Some(recorder) = recorder.upgrade() else {
            return;
        };
        let writer = Arc::clone(&writer);
        if frame.header.flags.is_subscription() {
            let opened = recorder.open_watch(&method(&frame.body), body["params"].clone());
            let (open, closed) = oneshot::channel();
            watches.insert((frame.header.channel, corr), open);
            calls.spawn(give_events(writer, frame, opened, closed));
            continue;
        }
        calls.spawn(async move {
            let write = is_change(&method(&frame.body));
            let reply = recorder.request(frame.body.to_vec(), write).await;
            let writer = &mut *writer.lock().await;
            let (kind, body) = match reply {
                Ok(body) => (
                    FrameType::Response,
                    serde_json::from_slice(&body).expect("a pinned reply is JSON"),
                ),
                Err(PairedError::Refused {
                    code,
                    message,
                    detail,
                }) => (FrameType::Error, error_body(code, message, detail)),
                Err(PairedError::Failed(_)) => return end_route(writer, &frame).await,
                Err(other) => panic!("this computer got the call, so it can't answer {other:?}"),
            };
            offline_transport::answer(writer, &frame, kind, corr, body).await;
        });
    }
}

/// Gives the client the events of the watch it asked for with `request`,
/// until they end or `closed` says the client has stopped it. A watch the
/// recorder doesn't open is refused.
async fn give_events(
    writer: Arc<tokio::sync::Mutex<impl AsyncWrite + Unpin>>,
    request: Frame,
    opened: Result<Events, PairedError>,
    mut closed: oneshot::Receiver<()>,
) {
    let end = match opened {
        Ok(mut events) => loop {
            // Only the wait for an event is given up, never a frame half
            // written.
            let event = tokio::select! {
                _ = &mut closed => return,
                event = events.next() => event,
            };
            match event {
                Ok(Some(event)) => {
                    let event = serde_json::from_slice(&event).expect("an event is JSON");
                    let writer = &mut *writer.lock().await;
                    let (kind, corr) = (FrameType::StreamData, request.header.corr);
                    offline_transport::answer(writer, &request, kind, corr, event).await;
                }
                Ok(None) => break Ok(()),
                Err(error) => break Err(error),
            }
        },
        Err(error) => Err(error),
    };
    let (kind, body) = match end {
        Ok(()) => (FrameType::StreamEnd, json!({})),
        Err(PairedError::Refused {
            code,
            message,
            detail,
        }) => (FrameType::Error, error_body(code, message, detail)),
        Err(other) => {
            let message = format!("the recorder keeps no such watch open: {other:?}");
            (
                FrameType::Error,
                error_body("not_here".into(), message, None),
            )
        }
    };
    let writer = &mut *writer.lock().await;
    offline_transport::answer(writer, &request, kind, request.header.corr, body).await;
}

fn error_body(code: String, message: String, detail: Option<Value>) -> Value {
    serde_json::to_value(ErrorBody {
        code,
        message,
        detail,
    })
    .unwrap()
}

/// Whether `method` changes something, among the operations the details and
/// the pages over them use.
fn is_change(method: &str) -> bool {
    CatalogOp::details_offers().any(|op| op.method == method && op.kind == CatalogKind::Mutate)
}

/// Ends the route `request` came over, with no reply to it: the client knows
/// only that it sent the request, not what became of it.
async fn end_route(stream: &mut (impl AsyncWrite + Unpin), request: &Frame) {
    let goodbye = Frame::build_with_version(
        request.header.ver,
        FrameType::Goodbye,
        Flags::new(false, Priority::Interactive, false),
        request.header.channel,
        request.header.epoch,
        0,
        Vec::new(),
    )
    .unwrap();
    write_frame(stream, &goodbye).await.unwrap();
    stream.flush().await.unwrap();
}

/// What the computer's catalog shares with the details dialog.
#[derive(Default)]
struct Catalog {
    /// The session the catalog came on.
    session: u64,
    generation: u64,
    offered: Vec<CatalogOp>,
    /// Each shared operation's mark that no withdrawal has been seen since
    /// it was reviewed.
    tokens: Vec<(CatalogOp, Arc<AtomicBool>)>,
    live: bool,
}

fn catalog_op(op: Op) -> CatalogOp {
    CatalogOp::details_offers()
        .chain([CatalogOp::checked_dismiss()])
        .chain(CatalogOp::answer_history())
        .chain(CatalogOp::second_key())
        .find(|offered| offered.method == op.name())
        .unwrap_or_else(|| panic!("{} is not a details operation", op.name()))
}

fn method(body: &[u8]) -> String {
    serde_json::from_slice::<Value>(body).unwrap_or_default()["method"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

struct CatalogWatch {
    recorder: Weak<Recorder>,
    changes: watch::Receiver<u64>,
    initial: bool,
    /// The session and generation of the last view given.
    seen: Option<(u64, u64)>,
}

impl PairedCatalogWatch for CatalogWatch {
    fn next(&mut self) -> PairedFuture<'_, Option<Arc<dyn PairedCatalogView>>> {
        Box::pin(async move {
            // Unknown first, as a link's observation starts.
            if std::mem::take(&mut self.initial) {
                return None;
            }
            loop {
                let view = self.recorder.upgrade().and_then(|recorder| recorder.view());
                let key = view.as_ref().map(|view| (view.session, view.generation));
                if key != self.seen {
                    self.seen = key;
                    return view.map(|view| Arc::new(view) as Arc<dyn PairedCatalogView>);
                }
                if self.changes.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
            }
        })
    }
}

struct CatalogView {
    recorder: Weak<Recorder>,
    session: u64,
    generation: u64,
    offers: Vec<(CatalogOp, Arc<AtomicBool>)>,
}

impl CatalogView {
    fn checked(&self, required: &[CatalogOp]) -> Result<Arc<Recorder>, PairedError> {
        let recorder = self
            .recorder
            .upgrade()
            .ok_or(PairedError::NotSent(PairedFailure::CannotBeReached))?;
        recorder.recheck(self.session, &self.offers, required)?;
        Ok(recorder)
    }
}

impl PairedCatalogView for CatalogView {
    fn generation(&self) -> u64 {
        self.generation
    }

    fn offers(&self, op: CatalogOp) -> bool {
        self.offers
            .iter()
            .any(|(held, valid)| *held == op && valid.load(Ordering::Acquire))
    }

    fn recheck(&self, required: &[CatalogOp]) -> Result<(), PairedError> {
        self.checked(required).map(drop)
    }

    fn call(
        &self,
        op: CatalogOp,
        body: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        Box::pin(async move {
            if op.kind != CatalogKind::Query || op.method != method(&body) {
                return Err(PairedError::OperationNotShared);
            }
            let recorder = self.checked(&[op])?;
            recorder.request(body, false).await
        })
    }

    fn watch(
        &self,
        op: CatalogOp,
        params: Vec<u8>,
        deadline: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        Box::pin(async move {
            if op.kind != CatalogKind::Watch {
                return Err(PairedError::OperationNotShared);
            }
            let recorder = self.checked(&[op])?;
            recorder.watch(op.module, op.method, params, deadline).await
        })
    }

    fn change<'a>(
        &'a self,
        op: CatalogOp,
        required: &'a [CatalogOp],
        body: Vec<u8>,
        _: Duration,
        cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        Box::pin(async move {
            if op.kind != CatalogKind::Mutate || op.method != method(&body) {
                return Err(PairedError::OperationNotShared);
            }
            let open = self
                .recorder
                .upgrade()
                .map(|recorder| recorder.changes_open.subscribe());
            if let Some(mut open) = open {
                let _ = open.wait_for(|open| *open).await;
            }
            let mut all = vec![op];
            all.extend_from_slice(required);
            let recorder = self.checked(&all)?;
            if cancel.cancelled() {
                return Err(PairedError::NotSent(PairedFailure::CannotBeReached));
            }
            recorder.request(body, true).await
        })
    }
}
