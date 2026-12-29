//! Recording stand-ins for the links the Sessions list reads over, for
//! tests here and in the rail's own tests: a paired computer's link, and a
//! local service a real `SubcConsumer` connects to, standing in for this
//! computer's daemon. Each records the quick-session requests it carried
//! (`session.watch`, `session.list`, `session.personas`) apart from what
//! other readers send, answers list pages and persona reads from the
//! recorded samples with the test's computer id in place, and opens each
//! session watch with its first notice unless the test holds it silent. The
//! other lists a form chooses from answer as a test sets them
//! ([`Script::always`]).

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use alfonso_chat::list::sample::Sample;
use alfonso_chat::list::shared::{Answer, View};
use alfonso_core::wire::conn::{
    CancelWrite, Conn, PairedError, PairedFailure, PairedFuture, PairedLink, PairedStream,
};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

mod replay;
mod service;

pub(crate) use replay::Archive;
use replay::{Replay, Reply};
pub(super) use service::Sandbox;
pub(crate) use service::{Received, Service};

/// A typed stand-in, never a connection supplied by the app's live lookup.
pub(super) enum StandIn<'a> {
    Local(&'a Service),
    Paired(&'a Arc<Recorder>),
}

/// The only methods the Sessions list sends.
pub(crate) const SESSION_METHODS: [&str; 3] = ["session.watch", "session.list", "session.personas"];

/// The notice every session watch opens with: nothing changed yet.
pub(crate) fn opening_notice() -> Value {
    json!({ "version": 0, "changed": [] })
}

fn recording(archive: &str, name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(archive)
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// The recorded chat row, moved to computer `owner` (named `name`) as row
/// `id`, in `folder`.
pub(crate) fn row(owner: &str, name: &str, id: &str) -> Value {
    row_of("open-chat", owner, name, id)
}

/// The row recorded in open receipt `sample`, moved to computer `owner`
/// (named `name`) as row `id`.
pub(crate) fn row_of(sample: &str, owner: &str, name: &str, id: &str) -> Value {
    let mut row =
        recording("quick-sessions-v1.4", &format!("{sample}.json"))["reply"]["result"]["session"]
            .clone();
    rehome_row(&mut row, owner, name, id);
    row
}

fn rehome_row(row: &mut Value, owner: &str, name: &str, id: &str) {
    assert!(row.is_object(), "a recorded session row");
    row["computer"]["id"] = json!(owner);
    row["computer"]["name"] = json!(name);
    row["id"] = json!(id);
    // The tests give each session the title and the run they are about. Until
    // they do it has neither, like one whose computer hasn't said yet.
    let row = row.as_object_mut().expect("a recorded session row");
    for member in ["title", "activity", "last_activity_at_ms"] {
        row.remove(member);
    }
}

/// The answer `reply` about personas as a computer gives it that neither opens
/// a session without a project nor changes the model of one. A test about
/// either has the computer say so (`described`).
fn of_an_older_computer(mut reply: Value) -> Value {
    let result = reply["result"].as_object_mut().expect("a persona read");
    result.remove("without_project");
    result.remove("set_model");
    reply
}

/// A list page holding `rows`, continued at `cursor` if there is one.
pub(crate) fn page(rows: &[Value], cursor: Option<&str>) -> Value {
    let mut result = json!({ "sessions": rows });
    if let Some(cursor) = cursor {
        result["next_cursor"] = json!(cursor);
    }
    json!({ "result": result })
}

/// The recorded persona read: the starter choices, without what the computer
/// says of its sessions ([`of_an_older_computer`]).
pub(crate) fn personas_reply() -> Value {
    personas_of("read-default")
}

/// What a link was asked and how it answers, shared by both stand-ins.
#[derive(Default)]
pub(crate) struct Script {
    /// The quick-session requests, as `method params`.
    sent: Mutex<Vec<String>>,
    /// Pages to answer the next list requests with, in order.
    pages: Mutex<VecDeque<Value>>,
    /// The rows of the page given once `pages` runs out.
    rows: Mutex<Vec<Value>>,
    /// Whether a new session watch stays silent instead of opening with
    /// its first notice.
    silent: AtomicBool,
    /// Whether the stand-in daemon keeps its list answers until the test
    /// releases them.
    hold_lists: AtomicBool,
    /// The answer to every request of a method, until a test changes it, by
    /// the method. A read of one harness's models is named with that
    /// harness after the method.
    standing: Mutex<BTreeMap<String, Value>>,
    replay: Mutex<Replay>,
    /// The chat whose list was queued last, for what its watch says next.
    list: Mutex<Option<Sample>>,
    /// Whether that list answers every further watch, too ([`Self::serve_list`]).
    serves_list: AtomicBool,
}

/// What a form reads of a computer beside its personas.
pub(crate) const PROJECTS: &str = "enumerate";
pub(crate) const MODELS: &str = "route.head_choices";

/// A project a test's computer lists: its id, name, the name of its
/// workspace if it is in one, and its folders with whether each is approved.
pub(crate) type ListedProject<'a> = (&'a str, &'a str, Option<&'a str>, &'a [(&'a str, bool)]);

/// A project list as a computer gives it. There is no recording of one with
/// the recorded sessions' projects.
pub(crate) fn projects_reply(projects: &[ListedProject<'_>]) -> Value {
    let rows: Vec<Value> = projects
        .iter()
        .map(|(id, name, workspace, folders)| {
            let records: Vec<Value> = folders
                .iter()
                .map(|(path, approved)| {
                    let state = if *approved { "approved" } else { "unapproved" };
                    json!({"root": path, "approval": {"state": state}})
                })
                .collect();
            let roots: Vec<&str> = folders.iter().map(|(path, _)| *path).collect();
            json!({"projectId": id, "name": name, "workspaceId": workspace, "roots": roots,
                "rootRecords": records})
        })
        .collect();
    let mut names: Vec<&str> = projects.iter().filter_map(|project| project.2).collect();
    names.sort_unstable();
    names.dedup();
    let workspaces: Vec<Value> = names
        .iter()
        .map(|name| json!({"workspaceId": name, "name": name, "root": null}))
        .collect();
    json!({"result": {"projects": rows, "workspaces": workspaces}})
}

/// The models a computer's runner offers, each by its provider and id and
/// whether it is charged by the token.
pub(crate) fn models_reply(models: &[(&str, &str, bool)]) -> Value {
    let rows: Vec<Value> = models
        .iter()
        .map(|(provider, model, paid)| {
            let billing = if *paid { "per_token" } else { "subscription" };
            json!({"provider": provider, "model": model, "service_tiers": ["standard"],
                "billing": billing})
        })
        .collect();
    json!({"result": {"catalog_version": "41", "runner_module": "broca", "models": rows}})
}

/// This computer's modules, one of which does its routing: a model read
/// looks up which before it asks.
pub(crate) fn routing_catalog() -> Value {
    json!({"op": "catalog.list", "generation": 1, "subc_ops": [], "modules": [{
        "module_id": "routing-stand-in", "display_name": "Routing", "roles": [],
        "control_ops": [], "ready": true, "nonce_verified": true,
        "capabilities": {"provides": ["routing/v1"], "requires": [], "must_never_reach": []}
    }]})
}

/// The recorded persona read `sample`, as [`personas_reply`] gives it.
pub(crate) fn personas_of(sample: &str) -> Value {
    let read = recording("session-personas-v1.3", &format!("{sample}.json"));
    of_an_older_computer(read["reply"].clone())
}

impl Script {
    /// Every quick-session request so far, as `method params`.
    pub(crate) fn sent(&self) -> Vec<String> {
        self.sent.lock().unwrap().clone()
    }

    /// Only the list, watch and persona reads in `SESSION_METHODS` pass
    /// through this log. Inspect the receiving service for writes.
    fn count(&self, method: &str) -> usize {
        assert!(SESSION_METHODS.contains(&method));
        self.sent()
            .iter()
            .filter(|line| line.split(' ').next() == Some(method))
            .count()
    }

    pub(crate) fn watches(&self) -> usize {
        self.count("session.watch")
    }

    pub(crate) fn lists(&self) -> usize {
        self.count("session.list")
    }

    pub(crate) fn persona_reads(&self) -> usize {
        self.count("session.personas")
    }

    /// Every list request's parameters, in order.
    pub(crate) fn list_params(&self) -> Vec<Value> {
        self.sent()
            .iter()
            .filter_map(|line| line.strip_prefix("session.list "))
            .map(|params| serde_json::from_str(params).unwrap())
            .collect()
    }

    pub(crate) fn queue_page(&self, page: Value) {
        self.pages.lock().unwrap().push_back(page);
    }

    pub(crate) fn set_rows(&self, rows: Vec<Value>) {
        *self.rows.lock().unwrap() = rows;
    }

    /// Lists `row` beside the rows listed already.
    pub(crate) fn add_row(&self, row: Value) {
        self.rows.lock().unwrap().push(row);
    }

    pub(crate) fn hold_silent(&self, silent: bool) {
        self.silent.store(silent, Ordering::SeqCst);
    }

    /// Keep the stand-in daemon's list answers back until
    /// [`Service::release`], or answer at once again.
    pub(crate) fn hold_lists(&self, hold: bool) {
        self.hold_lists.store(hold, Ordering::SeqCst);
    }

    fn holding_lists(&self) -> bool {
        self.hold_lists.load(Ordering::SeqCst)
    }

    fn silent(&self) -> bool {
        self.silent.load(Ordering::SeqCst)
    }

    /// Records one request and gives the answer to a call, or `None` for
    /// a method the stand-in does not serve.
    fn answer(&self, method: &str, params: &Value) -> Option<Value> {
        // Another reader's request finds nothing here.
        if !SESSION_METHODS.contains(&method) {
            return None;
        }
        self.sent.lock().unwrap().push(format!("{method} {params}"));
        match method {
            "session.list" => Some(
                self.pages
                    .lock()
                    .unwrap()
                    .pop_front()
                    .unwrap_or_else(|| page(&self.rows.lock().unwrap(), None)),
            ),
            "session.personas" => Some(
                self.standing
                    .lock()
                    .unwrap()
                    .get(method)
                    .cloned()
                    .unwrap_or_else(personas_reply),
            ),
            _ => None,
        }
    }

    /// Answer every request of `method` with `body` from now on. For the
    /// models of one harness, name it after the method and a space.
    pub(crate) fn always(&self, method: &str, body: Value) {
        self.standing
            .lock()
            .unwrap()
            .insert(method.to_owned(), body);
    }

    /// Refuse every request of `method`, as before any answer was set.
    pub(crate) fn never(&self, method: &str) {
        self.standing.lock().unwrap().remove(method);
    }

    /// The standing answer to a request of `method`.
    fn standing(&self, method: &str, params: &Value) -> Option<Value> {
        let standing = self.standing.lock().unwrap();
        let harness = params["harness"].as_str().unwrap_or_default();
        standing
            .get(&format!("{method} {harness}"))
            .or_else(|| standing.get(method))
            .cloned()
    }

    /// Queue the exact recorded reply; return the expected request for the
    /// test to compare with what its own operation actually sends.
    pub(crate) fn queue_reply(&self, archive: Archive, sample: &str) -> Value {
        self.replay.lock().unwrap().queue_reply(archive, sample)
    }

    /// Queue the recorded reply `sample` with `change` made to it, and
    /// return the recorded request: for a test of an answer this app must
    /// not take.
    pub(crate) fn queue_altered(
        &self,
        archive: Archive,
        sample: &str,
        change: impl FnOnce(&mut Value),
    ) -> Value {
        self.replay
            .lock()
            .unwrap()
            .queue_altered(archive, sample, change)
    }

    /// Queue a refusal of the next `method` with `code`. A test names a code
    /// the recordings give, though they give none for every method.
    pub(crate) fn queue_refusal(&self, method: &str, code: &str) {
        self.replay.lock().unwrap().queue_refusal(method, code);
    }

    pub(crate) fn queue_open(&self, sample: &str, owner: &str, name: &str, id: &str) -> Value {
        self.replay
            .lock()
            .unwrap()
            .queue_open(sample, owner, name, id)
    }

    /// Queue `body` as the next answer to `method`: sample content made up for a
    /// picture, never a behaviour test's answer.
    pub(crate) fn queue_made(&self, method: &str, body: Value) {
        self.replay.lock().unwrap().queue_made(method, body);
    }

    /// Queue made-up `frames` as the next subscription to `watch`, leaving
    /// the stream open after them, as [`Self::queue_made`] does for a call.
    pub(crate) fn queue_made_watch(&self, watch: &str, frames: Vec<Value>) {
        self.replay.lock().unwrap().queue_made_watch(watch, frames);
    }

    /// The next watch of a chat's list opens with all of the chat that `page` has,
    /// and tells later what [`Recorder::tells`] says.
    pub(crate) fn queue_list(&self, page: &Value) {
        let list = Sample::of_page(page);
        self.queue_made_watch("session.chat_watch", vec![json!(list.opening())]);
        *self.list.lock().unwrap() = Some(list);
    }

    /// The next read of that list brings what `page` has, which stands above all
    /// that it told.
    pub(crate) fn queue_above(&self, page: &Value) {
        let mut list = self.list.lock().unwrap();
        let answer = list.as_mut().expect("a list was queued").reads_above(page);
        self.queue_made("session.chat_read", json!({"result": answer}));
    }

    /// The next watch of that list goes on from what it told so far.
    pub(crate) fn queue_list_again(&self) {
        let list = self.list.lock().unwrap();
        let stands = list.as_ref().expect("a list was queued").opening();
        let nothing_new = Answer::told(&stands.log, View::Full, stands.as_of, stands.as_of);
        self.queue_made_watch("session.chat_watch", vec![json!(nothing_new)]);
    }

    /// Every further watch of that list goes on from what it told so far, however
    /// often it is opened: a slow computer proves a session more than once after
    /// its link is back, and opens the watch anew each time.
    pub(crate) fn serve_list(&self) {
        self.serves_list.store(true, Ordering::Relaxed);
    }

    fn list_again(&self, method: &str) -> Option<Vec<Value>> {
        if method != "session.chat_watch" || !self.serves_list.load(Ordering::Relaxed) {
            return None;
        }
        self.queue_list_again();
        self.replay.lock().unwrap().watched(method)
    }

    /// Queue the refusal `body` (its `code`, `message` and `detail`) of the
    /// next request `name` ([`asked`]).
    pub(crate) fn queue_refused(&self, name: &str, body: Value) {
        self.replay.lock().unwrap().queue_refused(name, body);
    }

    /// Answer each request `name` ([`asked`]) that nothing is queued for with
    /// what `answer` makes of its params.
    pub(crate) fn serve(&self, name: &str, answer: impl Fn(&Value) -> Value + Send + 'static) {
        self.replay.lock().unwrap().serve(name, Box::new(answer));
    }

    /// Answer each request of the recorded reply `sample` that nothing is
    /// queued for with that reply.
    pub(crate) fn serve_reply(&self, archive: Archive, sample: &str) {
        self.replay.lock().unwrap().serve_reply(archive, sample);
    }

    fn response(&self, method: &str, params: &Value) -> Option<Reply> {
        self.answer(method, params)
            .or_else(|| self.standing(method, params))
            .map(Reply::success)
            .or_else(|| self.replay.lock().unwrap().response(method, params))
    }

    fn watched(&self, method: &str, params: &Value) -> Option<Vec<Value>> {
        if method == "session.watch" {
            self.answer(method, params);
            return Some(if self.silent() {
                vec![]
            } else {
                vec![opening_notice()]
            });
        }
        let queued = self.replay.lock().unwrap().watched(method);
        queued.or_else(|| self.list_again(method))
    }
}

/// What a test calls the request of `method` with `params`: by its method,
/// and where it reads one of several sections, by that too.
pub(crate) fn asked(method: &str, params: &Value) -> String {
    match params["section"].as_str() {
        Some(section) => format!("{method} {section}"),
        None => method.to_owned(),
    }
}

/// One step of an open watch: a frame, or a clean end (`None`).
type Frame = Option<Vec<u8>>;

/// A paired computer's link that records what it carries.
#[derive(Default)]
pub(crate) struct Recorder {
    pub(crate) script: Script,
    captured: Mutex<Vec<Captured>>,
    /// The test's end of each watch opened, newest last.
    streams: Mutex<Vec<(&'static str, mpsc::UnboundedSender<Frame>)>>,
    /// What becomes of the answers to the next requests of a method, in
    /// order; every other request is answered at once.
    fates: Mutex<BTreeMap<String, VecDeque<Fate>>>,
}

/// What becomes of the answer to a request the link carried.
enum Fate {
    /// It is lost on the way back, so nobody can tell what the request did.
    Lost,
    /// It comes once the test lets it.
    Held(oneshot::Receiver<()>),
    /// It comes at once, before one whose fate is another.
    Prompt,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Captured {
    pub(crate) module: &'static str,
    pub(crate) body: Vec<u8>,
    pub(crate) kind: Kind,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Kind {
    Call,
    Change(Option<Vec<u8>>),
    Watch,
}

impl Recorder {
    pub(crate) fn new() -> Arc<Self> {
        Arc::default()
    }

    pub(crate) fn link(self: &Arc<Self>) -> Arc<dyn PairedLink> {
        self.clone()
    }

    /// A connection over this link under the pairing fingerprint.
    pub(crate) fn conn(self: &Arc<Self>, fingerprint: &str) -> Conn {
        Conn::Paired {
            fingerprint: fingerprint.into(),
            link: self.link(),
            name: None,
        }
    }

    /// Takes the exact request bytes, including any separately sent payload.
    pub(crate) fn take_captured(&self) -> Vec<Captured> {
        std::mem::take(&mut *self.captured.lock().unwrap())
    }

    /// Observe the write before releasing its reply without taking it away
    /// from the final check of the request bytes and number of writes.
    pub(crate) fn received_change(&self, method: &str) -> bool {
        self.captured.lock().unwrap().iter().any(|call| {
            matches!(call.kind, Kind::Change(_))
                && serde_json::from_slice::<Value>(&call.body).unwrap()["method"] == method
        })
    }

    /// The answer to the next request of `method` is lost on the way back.
    pub(crate) fn lose_next(&self, method: &str) {
        self.fate(method, Fate::Lost);
    }

    /// The answer to the next request `method` ([`asked`]) waits until the
    /// test sends on, or drops, what this gives.
    pub(crate) fn hold_next(&self, method: &str) -> oneshot::Sender<()> {
        let (release, held) = oneshot::channel();
        self.fate(method, Fate::Held(held));
        release
    }

    /// The answer to the next request `method` comes at once, so the fate
    /// named after this is the one after it's.
    pub(crate) fn answer_next(&self, method: &str) {
        self.fate(method, Fate::Prompt);
    }

    fn fate(&self, method: &str, fate: Fate) {
        self.fates
            .lock()
            .unwrap()
            .entry(method.to_owned())
            .or_default()
            .push_back(fate);
    }

    /// The answer to a request, captured as it goes, once its fate lets it
    /// come.
    async fn answered(
        &self,
        module: &'static str,
        body: Vec<u8>,
        kind: Kind,
    ) -> Result<Vec<u8>, PairedError> {
        let request: Value = serde_json::from_slice(&body).unwrap();
        let method = request["method"].as_str().unwrap_or_default();
        let fate = self
            .fates
            .lock()
            .unwrap()
            .get_mut(&asked(method, &request["params"]))
            .and_then(VecDeque::pop_front);
        let response = self.response(module, body, kind);
        match fate {
            None | Some(Fate::Prompt) => response,
            Some(Fate::Lost) => Err(PairedError::Failed(PairedFailure::TimedOut)),
            Some(Fate::Held(held)) => {
                let _ = held.await;
                response
            }
        }
    }

    fn response(
        &self,
        module: &'static str,
        body: Vec<u8>,
        kind: Kind,
    ) -> Result<Vec<u8>, PairedError> {
        let request: Value = serde_json::from_slice(&body).unwrap();
        let method = request["method"].as_str().unwrap_or_default();
        self.captured
            .lock()
            .unwrap()
            .push(Captured { module, body, kind });
        self.script
            .response(method, &request["params"])
            .ok_or(PairedError::NotSent(PairedFailure::CannotBeReached))?
            .paired()
    }

    /// Send `notice` on the newest session watch.
    pub(crate) fn notice(&self, notice: &Value) {
        self.frame("session.watch", notice);
    }

    /// The watch of the chat queued last ([`Script::queue_list`]) tells what `say`
    /// does to it.
    #[track_caller]
    pub(crate) fn tells(&self, say: impl FnOnce(&mut Sample) -> Answer) {
        let answer = say(self.script.list.lock().unwrap().as_mut().expect("a list"));
        self.frame("session.chat_watch", &json!(answer));
    }

    /// Send `frame` on the newest watch opened with `watch`.
    pub(crate) fn frame(&self, watch: &str, frame: &Value) {
        let streams = self.streams.lock().unwrap();
        let (_, stream) = streams
            .iter()
            .rev()
            .find(|(method, _)| *method == watch)
            .expect("an open watch");
        let _ = stream.send(Some(serde_json::to_vec(frame).unwrap()));
    }

    /// End the newest session watch cleanly, as a service that restarts does.
    pub(crate) fn end_watch(&self) {
        let streams = self.streams.lock().unwrap();
        let (_, stream) = streams
            .iter()
            .rev()
            .find(|(method, _)| *method == "session.watch")
            .expect("an open session watch");
        let _ = stream.send(None);
    }

    /// How many session watches opened are still held by the driver.
    pub(crate) fn open_watches(&self) -> usize {
        self.streams
            .lock()
            .unwrap()
            .iter()
            .filter(|(method, stream)| *method == "session.watch" && !stream.is_closed())
            .count()
    }
}

struct Frames(mpsc::UnboundedReceiver<Frame>);

impl PairedStream for Frames {
    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
        Box::pin(async move {
            match self.0.recv().await {
                Some(frame) => Ok(frame),
                // The test let go of the stream without ending it.
                None => std::future::pending().await,
            }
        })
    }
}

impl PairedLink for Recorder {
    fn call(
        &self,
        module: &'static str,
        body: Vec<u8>,
        _deadline: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        Box::pin(self.answered(module, body, Kind::Call))
    }

    fn change<'a>(
        &'a self,
        module: &'static str,
        _: alfonso_core::wire::ChangeOrder,
        head: Vec<u8>,
        payload: Option<Vec<u8>>,
        _deadline: Duration,
        cancel: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        Box::pin(async move {
            if cancel.cancelled() {
                return Err(PairedError::NotSent(PairedFailure::CannotBeReached));
            }
            self.answered(module, head, Kind::Change(payload)).await
        })
    }

    fn watch(
        &self,
        module: &'static str,
        method: &'static str,
        params: Vec<u8>,
        _deadline: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        let params: Value = serde_json::from_slice(&params).unwrap_or_default();
        self.captured.lock().unwrap().push(Captured {
            module,
            body: serde_json::to_vec(&json!({"method": method, "params": params})).unwrap(),
            kind: Kind::Watch,
        });
        let opened = self.script.watched(method, &params).map(|notices| {
            let (frames, received) = mpsc::unbounded_channel();
            for notice in notices {
                let _ = frames.send(Some(serde_json::to_vec(&notice).unwrap()));
            }
            self.streams.lock().unwrap().push((method, frames));
            Box::new(Frames(received)) as Box<dyn PairedStream>
        });
        Box::pin(async move { opened.ok_or(PairedError::NotSent(PairedFailure::CannotBeReached)) })
    }
}
