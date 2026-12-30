//! This computer's own registration status, read by the app over a real
//! client connected to an offline daemon on a private endpoint
//! ([`super::service::listen`]). The daemon writes down every request it is
//! sent before deciding anything about it. It answers the status read and,
//! if scripted, pending consent lists or card reads. It refuses writes,
//! except that a consent route scripted with card reads takes each answer
//! and then loses it in transport, and that a daemon scripted with replies
//! gives those for the operations they name. Each window's connection
//! slot is filled once here, so the reads the registration rules bind to
//! the connection go over that very client.

use std::{
    cell::Cell,
    collections::{HashMap, VecDeque},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use alfonso_approval_key::{
    GuardKind, KeyForm, KeyKind as StoredKind,
    memory::{Failure as Injected, MemoryStore},
};
use alfonso_core::{
    approval_registration::{GrantBinding, LocalState, Slot},
    gate::Gate,
    panes::{
        approval_key::{KeyState, System},
        computers::LOCAL_ROW,
    },
    wire::{Op, call_options, computers::Inventory, conn::Conn},
};
use rune::Runtime;
use serde_json::{Value, json};
use subc_client_rs::{CallError, ConnectionState, SubcConsumer};
use subc_protocol::{ErrorBody, Flags, Frame, FrameType, Priority};
use subc_transport::{read_frame, write_frame};
use tokio::{
    io::{AsyncWrite, AsyncWriteExt},
    sync::mpsc,
    task::JoinHandle,
};

use super::service::{Accept, ConnectionFile, answer, listen, operation};
use crate::{
    screen_tests::window_of,
    source::{Live, approval_key::store, connection::connection_changed},
    state::App,
};

/// This computer as its inventory names it.
const HERE: &str = "c0ffee00c0ffee00c0ffee00c0ffee00";
const STATUS: &str = "callosum.local_approval_key_status";
const REMOVE: &str = "callosum.local_approval_key_remove";
const LIST: &str = "consent.list_pending";
const ANSWER: &str = "consent.answer";
const GET: &str = "consent.get";
const TRANSFER: &str = "approver.transfer_allow";
const ROUTE: u16 = 9;
/// Each opening of the consent route takes the next channel from here on.
const CONSENT_ROUTE: u16 = 10;
const VAULT_ROUTE: u16 = 1000;
const LIMIT: Duration = Duration::from_secs(10);

type ListScript = VecDeque<(Value, Vec<u8>)>;
/// One step per card read: the raw reply body, or None for a refusal.
type GetScript = VecDeque<Option<Vec<u8>>>;
type Transcript = Arc<Mutex<Vec<(String, Value)>>>;

/// What the pending consent route serves. Without card reads scripted, a
/// card read or an answer is refused like any other unserved operation.
#[derive(Default)]
struct Consent {
    lists: ListScript,
    gets: Option<GetScript>,
    /// An answered card can leave the pending list before its reply arrives.
    answer_after: Option<tokio::sync::oneshot::Receiver<()>>,
    transfer: Option<tokio::sync::oneshot::Receiver<Option<Value>>>,
    /// The raw reply bodies of an operation of Approvals or the vault, in
    /// order. The last one is given again each time after it.
    replies: HashMap<&'static str, VecDeque<Vec<u8>>>,
}

impl Consent {
    fn reply(&mut self, op: &str) -> Option<Vec<u8>> {
        let replies = self.replies.get_mut(op)?;
        if replies.len() > 1 {
            replies.pop_front()
        } else {
            replies.front().cloned()
        }
    }
}

/// An offline daemon that answers this computer's registration status.
pub(in crate::source) struct StatusService {
    _file: ConnectionFile,
    worker: JoinHandle<()>,
    pub(in crate::source) consumer: Arc<SubcConsumer>,
    /// Every request's operation and parameters, in arrival order.
    asked: Transcript,
    /// While set, status reads wait for [`StatusService::release`].
    holding: Arc<AtomicBool>,
    release: mpsc::UnboundedSender<usize>,
    /// Ends the route of an answer the daemon holds ([`StatusService::lose_answer`]).
    lose: mpsc::UnboundedSender<()>,
}

impl StatusService {
    /// A daemon whose status read answers `status`.
    pub(in crate::source) fn start(runtime: &tokio::runtime::Runtime, status: Value) -> Self {
        Self::start_with(runtime, status, None)
    }

    /// Also opens a pending consent route that loses every answer and serves
    /// card reads from `gets`, one step per read in order: the raw reply
    /// body, or a refusal for None.
    ///
    /// An answer is written down and held without a reply until
    /// [`StatusService::lose_answer`]. Its route is then ended, so the client
    /// knows the answer may have arrived but not whether it did. The
    /// connection stays up, and a later call opens the consent route again
    /// over it.
    pub(in crate::source) fn with_gets(
        runtime: &tokio::runtime::Runtime,
        status: Value,
        gets: Vec<Option<Vec<u8>>>,
    ) -> Self {
        let consent = Consent {
            gets: Some(gets.into()),
            ..Consent::default()
        };
        Self::start_with(runtime, status, Some(consent))
    }

    /// Simulates a vault check that the test can finish or lose independently of Approvals.
    pub(in crate::source) fn with_transfer(
        runtime: &tokio::runtime::Runtime,
        gets: Vec<Option<Vec<u8>>>,
        transfer: tokio::sync::oneshot::Receiver<Option<Value>>,
    ) -> Self {
        Self::start_with(
            runtime,
            json!({"registered": false}),
            Some(Consent {
                gets: Some(gets.into()),
                transfer: Some(transfer),
                ..Consent::default()
            }),
        )
    }

    /// Also opens a pending consent route and serves one raw page per exact request in `lists`.
    pub(in crate::source) fn with_lists(
        runtime: &tokio::runtime::Runtime,
        status: Value,
        lists: Vec<(Value, Vec<u8>)>,
    ) -> Self {
        let consent = Consent {
            lists: lists.into(),
            ..Consent::default()
        };
        Self::start_with(runtime, status, Some(consent))
    }

    /// Also opens routes to Approvals and the vault and gives `replies` for
    /// the operations they name, each in order.
    pub(in crate::source) fn with_replies(
        runtime: &tokio::runtime::Runtime,
        status: Value,
        replies: Vec<(&'static str, Vec<u8>)>,
    ) -> Self {
        Self::with_answer_after(runtime, status, replies, None)
    }

    pub(in crate::source) fn with_answer_after(
        runtime: &tokio::runtime::Runtime,
        status: Value,
        replies: Vec<(&'static str, Vec<u8>)>,
        answer_after: Option<tokio::sync::oneshot::Receiver<()>>,
    ) -> Self {
        let mut consent = Consent {
            answer_after,
            ..Consent::default()
        };
        for (op, body) in replies {
            consent.replies.entry(op).or_default().push_back(body);
        }
        Self::start_with(runtime, status, Some(consent))
    }

    fn start_with(
        runtime: &tokio::runtime::Runtime,
        status: Value,
        consent: Option<Consent>,
    ) -> Self {
        let (file, accept) = listen(runtime);
        let asked = Arc::new(Mutex::new(Vec::new()));
        let holding = Arc::new(AtomicBool::new(false));
        let (release, released) = mpsc::unbounded_channel();
        let (lose, lost) = mpsc::unbounded_channel();
        let worker = runtime.spawn(serve(
            accept,
            asked.clone(),
            status,
            holding.clone(),
            released,
            lost,
            consent,
        ));
        let consumer = file.connect(runtime);
        Self {
            _file: file,
            worker,
            consumer,
            asked,
            holding,
            release,
            lose,
        }
    }

    pub(in crate::source) fn operations(&self) -> Vec<String> {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .map(|(op, _)| op.clone())
            .collect()
    }

    pub(in crate::source) fn params(&self, operation: &str) -> Vec<Value> {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|(op, _)| op == operation)
            .map(|(_, params)| params.clone())
            .collect()
    }

    pub(in crate::source) fn asked(&self, op: &str) -> usize {
        assert!(
            !self.worker.is_finished(),
            "the status daemon stopped early"
        );
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|(asked, _)| asked == op)
            .count()
    }

    pub(in crate::source) fn hold(&self) {
        self.holding.store(true, Ordering::SeqCst);
    }

    /// Answers the status read that was held `nth` (from zero).
    pub(in crate::source) fn release(&self, nth: usize) {
        self.release.send(nth).unwrap();
    }

    /// Ends the route of the answer the daemon holds, or of the next answer
    /// it takes, without replying to it.
    pub(in crate::source) fn lose_answer(&self) {
        self.lose.send(()).unwrap();
    }
}

impl Drop for StatusService {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

fn refusal() -> Value {
    serde_json::to_value(ErrorBody::new("not_served", "outside the test service")).unwrap()
}

async fn answer_list(stream: &mut (impl AsyncWrite + Unpin), request: &Frame, body: Vec<u8>) {
    // Reserializing a JSON value would change the bytes that identify the grant frame.
    let response = Frame::build_with_version(
        request.header.ver,
        FrameType::Response,
        Flags::new(false, Priority::Interactive, false),
        request.header.channel,
        request.header.epoch,
        request.header.corr,
        body,
    )
    .unwrap();
    write_frame(stream, &response).await.unwrap();
    stream.flush().await.unwrap();
}

/// Ends the route `request` came over without replying to it. The client
/// had already written the request, so it cannot tell whether it arrived.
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

async fn serve(
    mut accept: Accept,
    asked: Transcript,
    status: Value,
    holding: Arc<AtomicBool>,
    mut released: mpsc::UnboundedReceiver<usize>,
    mut lost: mpsc::UnboundedReceiver<()>,
    mut consent: Option<Consent>,
) {
    let (mut reader, mut writer) = tokio::io::split(accept.next().await);
    let mut held: Vec<Option<Frame>> = Vec::new();
    // An answer waits here until the test asks for it to be lost; once it
    // has, later answers are lost as they arrive.
    let mut held_answer = None;
    let mut losing = false;
    // Each opening of the consent route gets a channel of its own, so a
    // request on a route that was ended can never pass for the current one.
    let mut consent_opens = 0;
    let mut consent_route = None;
    loop {
        let read = read_frame(&mut reader);
        tokio::pin!(read);
        let frame = loop {
            tokio::select! {
                result = &mut read => match result {
                    Ok(Some(frame)) => break frame,
                    _ => return,
                },
                nth = released.recv() => {
                    let Some(nth) = nth else { return };
                    let request = held[nth].take().expect("a held status read");
                    let corr = request.header.corr;
                    answer(&mut writer, &request, FrameType::Response, corr, status.clone()).await;
                }
                signal = lost.recv() => {
                    let Some(()) = signal else { return };
                    losing = true;
                    if let Some(request) = held_answer.take() {
                        end_route(&mut writer, &request).await;
                    }
                }
            }
        };
        if frame.header.ty != FrameType::Request {
            continue;
        }
        let body: Value = serde_json::from_slice(&frame.body).unwrap_or_default();
        let op = operation(&body).to_owned();
        // Written down before anything is decided about it.
        let params = &body["params"];
        asked.lock().unwrap().push((op.clone(), params.clone()));
        let corr = frame.header.corr;
        let on_consent = consent_route == Some(frame.header.channel);
        let loses_answers = on_consent && consent.as_ref().is_some_and(|c| c.gets.is_some());
        let reply = match op.as_str() {
            "route.open" if body["target"]["module_id"] == "callosum" => {
                json!({"op":"route.open","route_channel":ROUTE,"route_epoch":1})
            }
            "route.open" if consent.is_some() && body["target"]["module_id"] == "cingulate" => {
                let channel = CONSENT_ROUTE + consent_opens;
                consent_opens += 1;
                consent_route = Some(channel);
                json!({"op":"route.open","route_channel":channel,"route_epoch":1})
            }
            "route.open" if consent.is_some() && body["target"]["module_id"] == "claustrum" => {
                json!({"op":"route.open","route_channel":VAULT_ROUTE,"route_epoch":1})
            }
            TRANSFER
                if frame.header.channel == VAULT_ROUTE
                    && let Some(reply) = consent.as_mut().and_then(|c| c.transfer.take()) =>
            {
                match reply.await.ok().flatten() {
                    Some(value) => {
                        let kind = if value.get("code").is_some() {
                            FrameType::Error
                        } else {
                            FrameType::Response
                        };
                        answer(&mut writer, &frame, kind, corr, value).await;
                    }
                    None => end_route(&mut writer, &frame).await,
                }
                continue;
            }
            _ if frame.header.channel != 0
                && let Some(body) = consent.as_mut().and_then(|consent| consent.reply(&op)) =>
            {
                if op == ANSWER
                    && let Some(wait) = consent.as_mut().and_then(|c| c.answer_after.take())
                {
                    let _ = wait.await;
                }
                answer_list(&mut writer, &frame, body).await;
                continue;
            }
            LIST if on_consent
                && let Some(Consent { lists, .. }) = &mut consent
                && lists
                    .front()
                    .is_some_and(|(expected, _)| expected == params) =>
            {
                let (_, page) = lists.pop_front().unwrap();
                answer_list(&mut writer, &frame, page).await;
                continue;
            }
            ANSWER if loses_answers => {
                if losing {
                    end_route(&mut writer, &frame).await;
                } else {
                    held_answer = Some(frame);
                }
                continue;
            }
            GET if on_consent
                && let Some(step) = consent
                    .as_mut()
                    .and_then(|consent| consent.gets.as_mut())
                    .and_then(VecDeque::pop_front) =>
            {
                match step {
                    Some(body) => answer_list(&mut writer, &frame, body).await,
                    None => answer(&mut writer, &frame, FrameType::Error, corr, refusal()).await,
                }
                continue;
            }
            STATUS if holding.load(Ordering::SeqCst) => {
                held.push(Some(frame));
                continue;
            }
            STATUS => status.clone(),
            _ => {
                answer(&mut writer, &frame, FrameType::Error, corr, refusal()).await;
                continue;
            }
        };
        answer(&mut writer, &frame, FrameType::Response, corr, reply).await;
    }
}

fn absent() -> Value {
    json!({"registered": false})
}

fn registered(fingerprint: &str) -> Value {
    json!({"registered": true, "fingerprint": fingerprint, "registered_at_ms": 100})
}

/// A store in memory holding an approval key, and its fingerprint in hex.
fn store_with_key() -> (MemoryStore, String) {
    let memory = MemoryStore::default();
    memory
        .open(KeyForm::P256, GuardKind::BiometryOrPassword)
        .make_approval_if_absent(&store::slot())
        .unwrap();
    let (found, _) = store::look(&store::Store::default(), &opener(&memory));
    let Slot::Found(key) = found.approval else {
        panic!("the key in memory");
    };
    (memory, hex::encode(key.fingerprint()))
}

fn opener(memory: &MemoryStore) -> store::Opener {
    store::Opener::Memory(memory.clone(), KeyForm::P256, GuardKind::BiometryOrPassword)
}

/// A window whose connection slot holds `consumer`, filled once.
fn live_over(consumer: &Arc<SubcConsumer>) -> Live {
    let live = Live::for_avatar_benchmark(Arc::new(|| {}));
    assert!(
        live.consumer.set(consumer.clone()).is_ok(),
        "one connection"
    );
    live
}

struct Window {
    rt: Runtime<App>,
    service: StatusService,
    /// The daemons and their clients run here, apart from any window.
    _daemons: tokio::runtime::Runtime,
}

fn daemons() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

/// A window on `system` with its keys in `memory`, connected to a daemon
/// that answers `status`. The connection callback has reported nothing.
fn window(system: System, memory: &MemoryStore, status: Value) -> Window {
    let runtime = daemons();
    let service = StatusService::start(&runtime, status);
    let rt = window_over(system, memory, live_over(&service.consumer));
    Window {
        rt,
        service,
        _daemons: runtime,
    }
}

fn window_over(system: System, memory: &MemoryStore, live: Live) -> Runtime<App> {
    let mut rt = window_of((1200., 900.));
    let opener = opener(memory);
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.test_clock = Some(Rc::new(Cell::new(1_800_000_000_000)));
        s.data.computers.inventory = Some(Inventory {
            fingerprint: Some(HERE.into()),
            name: Some("Mac Studio".into()),
            devices: Vec::new(),
            unpaired_hub: None,
            local_network_refused: false,
            ..Inventory::default()
        });
        let keys = &mut s.data.approval_keys;
        keys.system = system;
        keys.opener = opener;
        *s.live = Some(live);
    });
    rt
}

#[track_caller]
fn until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + LIMIT;
    loop {
        rt.frame(0.);
        if ready(&rt.state) {
            return;
        }
        assert!(Instant::now() < deadline, "never saw {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

/// Draws frames for a while, so a call that would go out has gone.
fn idle(rt: &mut Runtime<App>) {
    for _ in 0..30 {
        rt.frame(0.);
        thread::sleep(Duration::from_millis(5));
    }
}

fn state(s: &App) -> Option<LocalState> {
    s.data.approval_keys.registration.local_state()
}

fn binding(s: &App) -> Option<GrantBinding> {
    s.live
        .as_ref()
        .and_then(|live| live.test_local_binding(&s.data))
}

fn answers(s: &App) -> usize {
    s.data.approval_keys.test_local_answers()
}

fn report(rt: &mut Runtime<App>, epoch: u64) {
    rt.update(move |s, _| connection_changed(&mut s.data, ConnectionState::Restored { epoch }));
}

impl Window {
    fn epoch(&self) -> u64 {
        self.service.consumer.current_epoch()
    }

    #[track_caller]
    fn until_asked(&mut self, op: &str, count: usize) {
        let deadline = Instant::now() + LIMIT;
        while self.service.asked(op) < count {
            assert!(Instant::now() < deadline, "never saw {count} of {op}");
            self.rt.frame(0.);
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(self.service.asked(op), count);
    }
}

/// The daemon writes down an operation it refuses, so a transcript that
/// shows no write proves none was attempted.
#[test]
fn the_transcript_records_a_refused_write() {
    let runtime = daemons();
    let service = StatusService::start(&runtime, absent());
    let conn = Conn::Here(service.consumer.clone());
    let removed = runtime.block_on(conn.call(
        Op::CallosumLocalApprovalKeyRemove,
        &json!({}),
        call_options(),
    ));
    assert!(
        matches!(removed, Err(CallError::Module(_))),
        "a removal is refused"
    );
    assert_eq!(service.asked(REMOVE), 1);
    let read = runtime.block_on(conn.call(
        Op::CallosumLocalApprovalKeyStatus,
        &json!({}),
        call_options(),
    ));
    assert_eq!(
        serde_json::from_slice::<Value>(&read.unwrap()).unwrap(),
        absent()
    );
    assert_eq!(service.asked(STATUS), 1);
}

/// Before the connection callback reports the epoch, the one read is the
/// unbound one, made once. Its answer arriving after the report, while the
/// bound read is out, fills nothing in and looks at no key store; the
/// report gives exactly one bound read, whose answer alone vouches for the
/// registration.
#[test]
fn an_unbound_read_out_at_the_report_is_set_aside_and_one_bound_read_follows() {
    let (memory, ours) = store_with_key();
    let mut w = window(System::Mac, &memory, registered(&ours));
    w.service.hold();
    w.until_asked(STATUS, 1);
    idle(&mut w.rt);
    assert_eq!(
        w.service.asked(STATUS),
        1,
        "polls before the report read nothing more"
    );
    assert!(binding(&w.rt.state).is_none());

    let epoch = w.epoch();
    report(&mut w.rt, epoch);
    w.until_asked(STATUS, 2);
    assert_eq!(state(&w.rt.state), Some(LocalState::Reading));
    assert!(
        binding(&w.rt.state).is_none(),
        "no proof before the bound answer"
    );

    let before = answers(&w.rt.state);
    w.service.release(0);
    until(&mut w.rt, "the unbound answer taken", |s| {
        answers(s) > before
    });
    idle(&mut w.rt);
    let keys = &w.rt.state.data.approval_keys;
    assert_eq!(
        state(&w.rt.state),
        Some(LocalState::Reading),
        "it filled nothing in"
    );
    assert_eq!(
        keys.here_view().key,
        KeyState::Unknown,
        "it looked at no key store"
    );
    assert!(!keys.test_planned().contains(&"look"));
    assert!(binding(&w.rt.state).is_none());

    w.service.release(1);
    until(&mut w.rt, "this computer on", |s| {
        state(s) == Some(LocalState::On)
    });
    assert!(matches!(
        w.rt.state.data.approval_keys.here_view().key,
        KeyState::Found { .. }
    ));
    assert!(binding(&w.rt.state).is_some(), "the bound answer vouches");
    idle(&mut w.rt);
    assert_eq!(w.service.asked(STATUS), 2);
    assert_eq!(w.service.asked(REMOVE), 0);
}

/// An unbound answer settled before the report, and the row's own read
/// when it opens, fill the row in but vouch for nothing; the report still
/// gives exactly one bound read.
#[test]
fn unbound_answers_settled_before_the_report_are_not_proof() {
    let (memory, ours) = store_with_key();
    let mut w = window(System::Mac, &memory, registered(&ours));
    until(&mut w.rt, "the unbound answer", |s| {
        state(s) == Some(LocalState::On)
    });
    assert_eq!(w.service.asked(STATUS), 1);
    w.rt.update(|s, tx| crate::panes::computers::open_on(s, LOCAL_ROW, tx));
    w.until_asked(STATUS, 2);
    idle(&mut w.rt);
    assert_eq!(w.service.asked(STATUS), 2);
    assert_eq!(state(&w.rt.state), Some(LocalState::On));

    w.service.hold();
    let epoch = w.epoch();
    report(&mut w.rt, epoch);
    w.until_asked(STATUS, 3);
    assert!(
        binding(&w.rt.state).is_none(),
        "the unbound answers are not proof"
    );
    w.service.release(0);
    until(&mut w.rt, "the bound answer", |s| binding(s).is_some());
    idle(&mut w.rt);
    assert_eq!(w.service.asked(STATUS), 3, "one bound read, never replayed");
}

/// A report already known when the connection is first seen gives the
/// connection its bound read and no unbound one.
#[test]
fn a_report_known_at_first_sight_gets_only_the_bound_read() {
    let (memory, ours) = store_with_key();
    let runtime = daemons();
    let service = StatusService::start(&runtime, registered(&ours));
    let epoch = service.consumer.current_epoch();
    let mut rt = window_of((1200., 900.));
    report(&mut rt, epoch);
    let live = live_over(&service.consumer);
    let opener = opener(&memory);
    rt.update(move |s, _| {
        s.data.computers.inventory = Some(Inventory {
            fingerprint: Some(HERE.into()),
            name: None,
            devices: Vec::new(),
            unpaired_hub: None,
            local_network_refused: false,
            ..Inventory::default()
        });
        let keys = &mut s.data.approval_keys;
        keys.system = System::Mac;
        keys.opener = opener;
        *s.live = Some(live);
    });
    until(&mut rt, "the bound answer", |s| binding(s).is_some());
    idle(&mut rt);
    assert_eq!(service.asked(STATUS), 1);
    drop(rt);
}

#[derive(Clone, Copy, Debug)]
enum Order {
    StaleFirst,
    FreshFirst,
}

/// The approval key changes, and changes back, while the bound read is
/// out. The read is set aside and made again once over the same
/// connection; the old answer, in either order, settles nothing, and
/// nothing more is read on later frames.
#[test]
fn a_key_change_while_the_bound_read_is_out_reads_again_once() {
    for order in [Order::StaleFirst, Order::FreshFirst] {
        key_change(order);
    }
}

fn key_change(order: Order) {
    let (memory, ours) = store_with_key();
    let mut w = window(System::Mac, &memory, registered(&ours));
    w.rt.update(|s, _| s.data.approval_keys.test_look());
    w.service.hold();
    let epoch = w.epoch();
    report(&mut w.rt, epoch);
    w.until_asked(STATUS, 1);

    memory
        .fail_next(
            &store::slot(),
            StoredKind::Approval,
            Injected::FindUnavailable,
        )
        .unwrap();
    w.rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        keys.test_look();
        assert!(keys.registration.local_state() != Some(LocalState::On));
        keys.test_look();
    });
    assert!(binding(&w.rt.state).is_none(), "{order:?}");

    let before = answers(&w.rt.state);
    match order {
        Order::StaleFirst => {
            w.service.release(0);
            until(&mut w.rt, "the old answer taken", |s| answers(s) > before);
            assert_eq!(state(&w.rt.state), Some(LocalState::Reading), "{order:?}");
            assert!(binding(&w.rt.state).is_none(), "{order:?}");
            w.until_asked(STATUS, 2);
            w.service.release(1);
        }
        Order::FreshFirst => {
            w.until_asked(STATUS, 2);
            w.service.release(1);
            until(&mut w.rt, "the fresh answer", |s| binding(s).is_some());
            let fresh = binding(&w.rt.state);
            w.service.release(0);
            until(&mut w.rt, "the old answer taken", |s| {
                answers(s) > before + 1
            });
            assert!(binding(&w.rt.state) == fresh, "{order:?}");
        }
    }
    until(&mut w.rt, "this computer on", |s| {
        state(s) == Some(LocalState::On) && binding(s).is_some()
    });
    assert!(
        !w.rt
            .state
            .data
            .approval_keys
            .test_planned()
            .contains(&"look")
    );
    idle(&mut w.rt);
    assert_eq!(w.service.asked(STATUS), 2, "{order:?}");
}

/// A replacement window connection at the same epoch, for the same
/// computer, is a new consumer: what the old one had queued (a removal)
/// and its check of the person are set aside before anything is sent, and
/// the new one gets exactly one read of its own.
#[test]
fn a_replacement_consumer_at_the_same_epoch_gets_only_its_own_read() {
    let (memory, ours) = store_with_key();
    let runtime = daemons();
    let first = StatusService::start(&runtime, registered(&ours));
    let second = StatusService::start(&runtime, registered(&ours));
    let epoch = first.consumer.current_epoch();
    assert_eq!(second.consumer.current_epoch(), epoch, "the same epoch");
    let mut rt = window_over(System::Linux, &memory, live_over(&first.consumer));
    rt.update(|s, _| *s.data.app_confirm_advertised = Some(true));
    report(&mut rt, epoch);
    until(&mut rt, "the first connection's answer", |s| {
        state(s) == Some(LocalState::On) && binding(s).is_some()
    });
    let daemon = |s: &App| {
        s.data
            .approval_keys
            .daemon
            .as_ref()
            .map(|d| d.consumer.clone())
    };
    assert!(Arc::ptr_eq(&daemon(&rt.state).unwrap(), &first.consumer));
    let before = binding(&rt.state);

    let mut old = None;
    let next = live_over(&second.consumer);
    rt.update(|s, _| {
        s.test_local_turn_off();
        assert!(
            s.data
                .approval_keys
                .test_planned()
                .contains(&"local remove")
        );
        old = s.live.replace(next);
    });
    until(&mut rt, "the new connection's answer", |s| {
        binding(s).is_some()
    });
    assert!(binding(&rt.state) != before);
    assert!(Arc::ptr_eq(&daemon(&rt.state).unwrap(), &second.consumer));
    idle(&mut rt);
    assert_eq!(second.asked(STATUS), 1);
    assert_eq!(
        second.asked(REMOVE),
        0,
        "no old removal reaches the new consumer"
    );
    assert_eq!(first.asked(REMOVE), 0);
    assert_eq!(first.asked(STATUS), 1);
    drop(rt);
    drop(old);
}

/// A drop reported while a bound connection had a read queued sets that
/// read aside, and the restored report reads once more.
#[test]
fn a_drop_sets_aside_the_bound_connections_queued_read() {
    let (memory, ours) = store_with_key();
    let mut w = window(System::Mac, &memory, registered(&ours));
    let epoch = w.epoch();
    report(&mut w.rt, epoch);
    until(&mut w.rt, "this computer on", |s| binding(s).is_some());
    assert_eq!(w.service.asked(STATUS), 1);
    w.rt.update(|s, _| {
        s.test_local_check_again();
        connection_changed(&mut s.data, ConnectionState::Dropped);
    });
    idle(&mut w.rt);
    assert_eq!(
        w.service.asked(STATUS),
        1,
        "nothing goes over a dropped report"
    );
    assert!(binding(&w.rt.state).is_none());
    report(&mut w.rt, epoch);
    until(&mut w.rt, "the restored answer", |s| binding(s).is_some());
    idle(&mut w.rt);
    assert_eq!(w.service.asked(STATUS), 2);
}
