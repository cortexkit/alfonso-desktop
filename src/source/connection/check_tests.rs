use super::*;
use crate::chat::files::Files;
use crate::source::{Live, connect};
use alfonso_core::log;
use alfonso_core::wire::{outbox, recognition::Recovery, rooms, unsent};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::MutexGuard;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;
use subc_client_rs::{ConsumerError, ConsumerOptions, DEFAULT_CALL_TIMEOUT};
use subc_protocol::{ErrorBody, Flags, Frame, FrameType, Priority};
use subc_transport::{
    authenticate_server,
    connection_file::{ConnectionInfo, Endpoint, LocalEndpoint, SCHEMA_VERSION},
    read_frame, write_atomic_with_local_endpoint, write_frame,
};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::watch;

mod pending;
mod refused;
mod reopen;
mod trust;

/// How long a test waits for something that should happen at once.
const LIMIT: Duration = Duration::from_secs(20);
/// What a check asks about a build nobody trusted yet: the client describes
/// the connection once more to say whether trust can be asked for over it.
const TRUST_CHECK: [&str; 3] = [DESCRIBE, DESCRIBE, SERVICE];
/// How long a call may take in a test whose daemon never answers one.
const SHORT: Duration = Duration::from_secs(1);
const KEY: [u8; 32] = [31; 32];
const DAEMON: [u8; 16] = [37; 16];
const VERSION: &str = "0.52.0";

const DESCRIBE: &str = "connection.describe";
const LAUNCH: &str = "app.trusted";
const CATALOG: &str = "catalog.list";
const CHAT_SEND: &str = "session.enqueue_user_message";
const ROOM_POST: &str = "rooms.post";
const OPEN: &str = "app.open";
const SERVICE: &str = "server.describe";
const TRUST: &str = "app.trust";
const ROOM: &str = "rm_waiting";

/// Hash and words that must never reach the log.
const HASH: &str = "0123456789abcdef0123456789abcdef01234567";
const RAW: &str = "the daemon's own words";

#[derive(Clone, Debug)]
enum Reply {
    Body(Value),
    Refuse(&'static str),
    /// A refusal with everything in it.
    Error(Value),
    Never,
}

/// Where the daemon ends its connection, once.
#[derive(Clone, Copy, Debug)]
enum Cut {
    /// On this request, unanswered.
    At(&'static str),
    /// Right after its answer to this request.
    After(&'static str),
}

struct Script {
    /// Its first descriptions of a connection, each given once, before it
    /// gives `describe` every time.
    at_first: VecDeque<Reply>,
    describe: Reply,
    launch: Reply,
    catalog: Reply,
    open: Reply,
    /// What it says of itself.
    service: Reply,
    /// The refusal of a route to the module it is given, if it refuses it.
    refuse_route: fn(&str) -> Option<Value>,
    /// An override for a request sent over an open route.
    module_reply: fn(&str) -> Option<Reply>,
    /// Runs as a request to open the installed copy comes in.
    on_open: Option<Arc<dyn Fn() + Send + Sync>>,
    cut: Option<Cut>,
    /// Whether it takes connections again once it has cut one.
    returns: bool,
}

impl Script {
    fn new(describe: Reply, launch: Reply) -> Self {
        Self {
            at_first: VecDeque::new(),
            describe,
            launch,
            catalog: Reply::Body(json!({
                "op": CATALOG, "generation": 1, "subc_ops": [], "modules": [{
                    "module_id": "northstar", "ready": true, "roles": [], "control_ops": []
                }]
            })),
            open: Reply::Body(json!({"op": OPEN, "status": "launched", "pid": 4242})),
            service: Reply::Refuse("not_served"),
            refuse_route: |_| None,
            module_reply: |_| None,
            on_open: None,
            cut: None,
            returns: true,
        }
    }
}

type Writer = Arc<tokio::sync::Mutex<Box<dyn AsyncWrite + Send + Unpin>>>;

#[derive(Default)]
struct Connection {
    asked: Vec<Value>,
    over: bool,
    /// A request for trust, which waits until the test answers it.
    trust: Option<(Writer, Frame)>,
}

struct Held {
    script: Script,
    /// Every connection a client completed, oldest first.
    connections: Vec<Connection>,
}

impl Held {
    /// What each connection was asked, by operation.
    fn asked(&self) -> Vec<Vec<&str>> {
        self.connections
            .iter()
            .map(|connection| connection.asked.iter().map(operation).collect())
            .collect()
    }

    fn requests(&self, op: &str) -> Vec<&Value> {
        self.connections
            .iter()
            .flat_map(|connection| &connection.asked)
            .filter(|body| operation(body) == op)
            .collect()
    }
}

fn operation(body: &Value) -> &str {
    body["op"]
        .as_str()
        .or_else(|| body["method"].as_str())
        .unwrap_or_default()
}

struct Daemon {
    runtime: Runtime,
    held: Arc<Mutex<Held>>,
    ends: watch::Sender<()>,
    folder: PathBuf,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// A folder only this user can open, which the client asks of the one
/// that holds a connection file. The path is short and relative because
/// a Unix socket's path has a small limit.
fn private_folder() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let parent = Path::new("target/scratch");
    std::fs::create_dir_all(parent).unwrap();
    loop {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = parent.join(format!("check-{}-{id}", std::process::id()));
        match subc_os::create_private_directory_exclusive(&folder) {
            Ok(()) => return folder,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => panic!("create a private folder: {error}"),
        }
    }
}

#[cfg(unix)]
mod local {
    use super::{LocalEndpoint, Path};
    use tokio::net::{UnixListener, UnixStream};

    pub(super) struct Listener(UnixListener);

    impl Listener {
        pub(super) fn bind(folder: &Path) -> (Self, LocalEndpoint) {
            let path = folder.join("s");
            let listener = UnixListener::bind(&path).unwrap();
            (Self(listener), LocalEndpoint::Unix { path })
        }

        pub(super) async fn accept(&mut self) -> UnixStream {
            self.0.accept().await.unwrap().0
        }
    }
}

#[cfg(windows)]
mod local {
    use super::{LocalEndpoint, Path};
    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

    pub(super) struct Listener {
        name: String,
        next: NamedPipeServer,
    }

    impl Listener {
        pub(super) fn bind(_: &Path) -> (Self, LocalEndpoint) {
            let (_, id) = alfonso_core::wire::attempt();
            let name = format!(r"\\.\pipe\alfonso-test-check-{id}");
            let next = ServerOptions::new()
                .first_pipe_instance(true)
                .create(&name)
                .unwrap();
            let endpoint = LocalEndpoint::Pipe { name: name.clone() };
            (Self { name, next }, endpoint)
        }

        pub(super) async fn accept(&mut self) -> NamedPipeServer {
            loop {
                let taken = self.next.connect().await;
                let next = ServerOptions::new().create(&self.name).unwrap();
                let stream = std::mem::replace(&mut self.next, next);
                // An error means the client disconnected before the server
                // accepted it, so this waits for the next one.
                if taken.is_ok() {
                    return stream;
                }
            }
        }
    }
}

impl Daemon {
    fn start(script: Script) -> Self {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let folder = private_folder();
        let (listener, endpoint) = {
            let _entered = runtime.enter();
            local::Listener::bind(&folder)
        };
        write_atomic_with_local_endpoint(
            folder.join("connection.json"),
            &ConnectionInfo {
                schema: SCHEMA_VERSION,
                wire_version: None,
                endpoints: vec![Endpoint {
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
        let held = Arc::new(Mutex::new(Held {
            script,
            connections: Vec::new(),
        }));
        let (ends, _) = watch::channel(());
        runtime.spawn(listen(listener, held.clone(), ends.clone()));
        Self {
            runtime,
            held,
            ends,
            folder,
        }
    }

    fn file(&self) -> PathBuf {
        self.folder.join("connection.json")
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap()
    }

    /// Ends every connection open now.
    fn end_connections(&self) {
        self.ends.send_replace(());
    }

    fn wait_for(&self, what: &str, ready: impl Fn(&Held) -> bool) {
        let until = Instant::now() + LIMIT;
        while !ready(&self.held()) {
            assert!(Instant::now() < until, "{what}: {:?}", self.held().asked());
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Waits until the client has let go of every connection it made.
    fn wait_for_closed(&self) {
        self.wait_for("a connection stayed open", |held| {
            held.connections.iter().all(|connection| connection.over)
        });
    }
}

async fn listen(mut listener: local::Listener, held: Arc<Mutex<Held>>, ends: watch::Sender<()>) {
    let (stop, mut stopped) = watch::channel(());
    loop {
        // Once it stops taking connections, a client's new one waits for
        // its handshake for as long as the listener is held here.
        let stream = tokio::select! {
            biased;
            _ = stopped.changed() => std::future::pending().await,
            stream = listener.accept() => stream,
        };
        tokio::spawn(serve(stream, held.clone(), stop.clone(), ends.subscribe()));
    }
}

async fn serve(
    mut stream: impl AsyncRead + AsyncWrite + Send + Unpin + 'static,
    held: Arc<Mutex<Held>>,
    stop: watch::Sender<()>,
    mut ends: watch::Receiver<()>,
) {
    if authenticate_server(&mut stream, &KEY, &DAEMON, VERSION, LIMIT)
        .await
        .is_err()
    {
        // The client gave this connection up before it was taken.
        return;
    }
    let this = {
        let mut held = held.lock().unwrap();
        held.connections.push(Connection::default());
        held.connections.len() - 1
    };
    let (mut reader, writer) = tokio::io::split(stream);
    let writer: Writer = Arc::new(tokio::sync::Mutex::new(Box::new(writer)));
    let mut channels: u16 = 6;
    loop {
        let read = tokio::select! {
            read = read_frame(&mut reader) => read,
            _ = ends.changed() => break,
        };
        let Ok(Some(frame)) = read else { break };
        if frame.header.ty != FrameType::Request {
            continue;
        }
        let body: Value = serde_json::from_slice(&frame.body).unwrap_or_default();
        let op = operation(&body).to_owned();
        let module = body["target"]["module_id"].as_str().unwrap_or_default();
        let refused = (held.lock().unwrap().script.refuse_route)(module);
        let (reply, cut, returns, on_open) = {
            let mut held = held.lock().unwrap();
            held.connections[this].asked.push(body);
            if op == TRUST {
                held.connections[this].trust = Some((writer.clone(), frame.clone()));
            }
            let script = &mut held.script;
            let reply = match op.as_str() {
                DESCRIBE => {
                    (script.at_first.pop_front()).unwrap_or_else(|| script.describe.clone())
                }
                LAUNCH => script.launch.clone(),
                CATALOG => script.catalog.clone(),
                OPEN => script.open.clone(),
                SERVICE => script.service.clone(),
                "route.open" if let Some(refusal) = refused => Reply::Error(refusal),
                "route.open" => {
                    channels += 1;
                    Reply::Body(json!({"op": op, "route_channel": channels, "route_epoch": 1}))
                }
                TRUST => Reply::Never,
                _ => (script.module_reply)(&op).unwrap_or_else(|| match op.as_str() {
                    CHAT_SEND => Reply::Body(json!({"result": {"ok": true}})),
                    ROOM_POST => Reply::Body(json!({"result": {
                        "roomId": ROOM, "eventId": "event-1", "state": "committed"
                    }})),
                    // A watch stays open and is told nothing.
                    _ if frame.header.flags.is_subscription() => Reply::Never,
                    _ => Reply::Refuse("not_served"),
                }),
            };
            let cut = script
                .cut
                .take_if(|cut| matches!(cut, Cut::At(at) | Cut::After(at) if *at == op));
            let on_open = script.on_open.clone().filter(|_| op == OPEN);
            (reply, cut, script.returns, on_open)
        };
        if let Some(on_open) = on_open {
            on_open();
        }
        if !matches!(cut, Some(Cut::At(_))) {
            answer(&mut *writer.lock().await, &frame, reply).await;
        }
        if cut.is_some() {
            if !returns {
                stop.send_replace(());
            }
            break;
        }
    }
    let this = &mut held.lock().unwrap().connections[this];
    this.trust = None;
    this.over = true;
}

async fn answer(stream: &mut (impl AsyncWrite + Unpin), request: &Frame, reply: Reply) {
    let (kind, body) = match reply {
        Reply::Body(body) => (FrameType::Response, body),
        Reply::Refuse(code) => (
            FrameType::Error,
            serde_json::to_value(refusal(code)).unwrap(),
        ),
        Reply::Error(body) => (FrameType::Error, body),
        Reply::Never => return,
    };
    let frame = Frame::build_with_version(
        request.header.ver,
        kind,
        Flags::new(false, Priority::Interactive, false),
        request.header.channel,
        request.header.epoch,
        request.header.corr,
        serde_json::to_vec(&body).unwrap(),
    )
    .unwrap();
    // The client may have left since it asked.
    if write_frame(stream, &frame).await.is_ok() {
        let _ = stream.flush().await;
    }
}

fn refusal(code: &str) -> ErrorBody {
    ErrorBody::new(code, RAW)
}

fn described(member: Value) -> Reply {
    let mut body = json!({"op": DESCRIBE, "local": true});
    body.as_object_mut()
        .unwrap()
        .extend(member.as_object().unwrap().clone());
    Reply::Body(body)
}

fn recognised() -> Reply {
    described(json!({"operator_app": {"app": "alfonso-desktop", "pid": std::process::id()}}))
}

fn untrusted() -> Reply {
    described(json!({"dev_build": {"status": "untrusted", "cdhash": HASH}}))
}

/// A development build with its hash missing, which spoils the answer.
fn unreadable() -> Reply {
    described(json!({"dev_build": {"status": "untrusted"}}))
}

fn neither() -> Reply {
    described(json!({}))
}

/// The service is still looking at the program behind the connection.
fn unfinished() -> Reply {
    Reply::Body(sample("connection-describe-check-incomplete.json"))
}

/// One of the service's own samples of these answers.
fn sample(name: &str) -> Value {
    let file = Path::new("fixtures/app-trust-v1").join(name);
    serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
}

fn refused() -> Reply {
    Reply::Refuse("not_allowed")
}

/// An older Subconscious, which knows no such operation.
fn unsupported() -> Reply {
    Reply::Refuse("unknown_control_op")
}

fn launch(reason: &str) -> Reply {
    Reply::Body(json!({"op": LAUNCH, "entries": [], "launch_check": {
        "reason": reason, "message": RAW
    }}))
}

const MAC: Platform = Platform::MacOs;
const ELSEWHERE: Platform = Platform::WindowsOrLinux;

/// Each answer to the description that opens the workspace, but for the
/// one of an older Subconscious, on a system where it does.
fn opening() -> [(&'static str, Platform, Reply); 7] {
    [
        ("recognised", MAC, recognised()),
        ("neither on macOS", MAC, neither()),
        ("neither elsewhere", ELSEWHERE, neither()),
        ("untrusted elsewhere", ELSEWHERE, untrusted()),
        ("unreadable elsewhere", ELSEWHERE, unreadable()),
        ("refused", MAC, refused()),
        ("never finished", MAC, unfinished()),
    ]
}

async fn dial(file: PathBuf, call_timeout: Duration) -> Result<SubcConsumer, ConsumerError> {
    let options = ConsumerOptions {
        handshake_timeout: LIMIT,
        call_timeout,
        restored_debounce: Duration::from_millis(1),
        ..ConsumerOptions::default()
    };
    SubcConsumer::connect_local(&file, options).await
}

fn ended() -> Link {
    Link::Unavailable("The connection to CortexKit ended during the check.".into())
}

const CONNECTED: Link = Link::Connected {
    modules: 1,
    ready: 1,
};

fn waiting_message() -> outbox::SavedMessage {
    serde_json::from_value(json!({
        "id": "message-1", "chat": ["broca", "ses_waiting"], "text": "Still here", "at": 0,
        "state": {"try_later": "there is no link to CortexKit"}, "waits": true
    }))
    .unwrap()
}

/// The app's own connection with its real tries, whose pauses the test
/// ends itself.
struct Tries {
    live: Live,
    data: Data,
    files: Shown<Files>,
    timers: Receiver<(Duration, RetryTask)>,
    dials: Arc<AtomicUsize>,
}

fn live(
    file: PathBuf,
    platform: Platform,
    call_timeout: Duration,
) -> (Live, Receiver<(Duration, RetryTask)>, Arc<AtomicUsize>) {
    let (schedule, timers) = channel();
    let dials = Arc::new(AtomicUsize::new(0));
    let dialed = dials.clone();
    let readiness = crate::source::approval_key::operator_local::Readiness::for_run(true);
    let live = Live::start_with(Arc::new(|| {}), readiness, move |out, slot| {
        // Shared by every try of one connection, as the app shares it.
        let machine_job = crate::source::machine::jobs();
        Calls::new(
            move || {
                dialed.fetch_add(1, Ordering::SeqCst);
                let dial = dial(file.clone(), call_timeout);
                connect(
                    out.clone(),
                    slot.clone(),
                    dial,
                    platform,
                    readiness,
                    machine_job.clone(),
                )
            },
            move |after, fire| {
                let _ = schedule.send((after, fire));
            },
        )
    });
    (live, timers, dials)
}

impl Tries {
    fn start(file: PathBuf, platform: Platform, call_timeout: Duration) -> Self {
        let (live, timers, dials) = live(file, platform, call_timeout);
        let mut data = Data::new(Link::Connecting);
        // Its wait of five seconds starts at the test's zero.
        Shown::quiet(&mut data.outbox).restore_kept(
            "agent-1",
            &[waiting_message()],
            unsent::CLOSED_WHILE_SENDING,
        );
        data.outbox.due_retries_at(0., 0);
        Self {
            live,
            data,
            files: Shown::default(),
            timers,
            dials,
        }
    }

    fn take(&mut self) {
        self.live.take(&mut self.data, &mut self.files);
    }

    fn wait_for(&mut self, what: &str, ready: impl Fn(&Data) -> bool) {
        let until = Instant::now() + LIMIT;
        loop {
            self.take();
            if ready(&self.data) {
                return;
            }
            assert!(Instant::now() < until, "{what}: {:?}", *self.data.link);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Waits for the try that is out to fail, and gives the pause before
    /// the next with what ends it. Nothing of the failed try is left.
    #[track_caller]
    fn failed(&mut self) -> (Duration, RetryTask) {
        let until = Instant::now() + LIMIT;
        let timer = loop {
            if let Ok(timer) = self.timers.recv_timeout(Duration::from_millis(5)) {
                break timer;
            }
            self.take();
            assert!(!self.data.link.is_connected(), "the try gave a link");
            assert!(Instant::now() < until, "the try never ended");
        };
        self.take();
        assert!(self.live.document_consumer().is_none(), "the slot is full");
        // Each change of a followed connection sets this, and so does the
        // follower's first catalog.
        assert_eq!(self.data.sign_ins_transport_epoch, None, "a follower ran");
        let retries = self.data.outbox.due_retries_at(1., 0);
        assert!(retries.due.is_empty(), "a waiting message was woken");
        assert_eq!(retries.next, Some(5.));
        timer
    }

    fn connected(&mut self) {
        self.wait_for("the try should give a link", |data| {
            data.link.is_connected()
        });
        assert_eq!(*self.data.link, CONNECTED);
        assert!(self.live.document_consumer().is_some());
    }

    fn dials(&self) -> usize {
        self.dials.load(Ordering::SeqCst)
    }
}

/// Nothing but the check goes out on a connection whose answer is a page:
/// no catalog read, no route and no call. Each is closed before the next
/// try starts, and the pauses between tries are those of a daemon that
/// isn't running.
#[test]
fn a_page_closes_its_connection_and_is_tried_again_like_a_daemon_that_is_not_running() {
    let not_running = Link::Unavailable("CortexKit isn\u{2019}t running on this computer.".into());
    let folder = private_folder();
    let mut tries = Tries::start(folder.join("connection.json"), MAC, LIMIT);
    let mut pauses = Vec::new();
    for _ in 0..5 {
        let (pause, next) = tries.failed();
        assert_eq!(*tries.data.link, not_running);
        pauses.push(pause);
        next();
    }
    drop(tries);
    let _ = std::fs::remove_dir_all(folder);

    let hash = alfonso_core::wire::recognition::Cdhash::read(HASH).unwrap();
    for (platform, describe, page, asked) in [
        (
            MAC,
            untrusted(),
            Recovery::Untrusted {
                cdhash: hash,
                can_ask: false,
            },
            &TRUST_CHECK[..],
        ),
        (
            MAC,
            unreadable(),
            Recovery::Unchecked { cdhash: None },
            &[DESCRIBE][..],
        ),
        (
            ELSEWHERE,
            neither(),
            Recovery::Installed,
            &[DESCRIBE, LAUNCH][..],
        ),
    ] {
        let daemon = Daemon::start(Script::new(describe, launch("ready_release")));
        let mut tries = Tries::start(daemon.file(), platform, DEFAULT_CALL_TIMEOUT);
        for (done, expected) in pauses.iter().enumerate() {
            let (pause, next) = tries.failed();
            assert_eq!(*tries.data.link, Link::Recovery(page.clone()));
            assert_eq!(pause, *expected, "the pause after try {}", done + 1);
            daemon.wait_for_closed();
            assert_eq!(daemon.held().asked(), vec![asked; done + 1]);
            assert_eq!(tries.dials(), done + 1, "a try started by itself");
            next();
        }
    }
}

/// The client can drop and reconnect by itself before the check's first
/// answer. Then no answer counts, whichever it is, except an older
/// Subconscious's word that it has no such check.
#[test]
fn an_answer_from_another_connection_decides_nothing() {
    let client = Runtime::new().unwrap();
    let pages = [
        ("untrusted on macOS", MAC, untrusted()),
        ("unreadable on macOS", MAC, unreadable()),
    ];
    for (name, platform, describe) in opening().into_iter().chain(pages) {
        let daemon = Daemon::start(Script::new(describe, launch("ready_release")));
        let opened = moved_on(&daemon, &client);
        let checked = client.block_on(opened.check(platform, &Slot::default()));
        assert_eq!(checked.err(), Some(ended()), "{name}");
        assert_eq!(daemon.held().asked()[1], [DESCRIBE], "{name}");
    }

    let daemon = Daemon::start(Script::new(unsupported(), Reply::Never));
    let opened = moved_on(&daemon, &client);
    let checked = client.block_on(opened.check(ELSEWHERE, &Slot::default()));
    let (_, checked) = checked.ok().unwrap();
    assert!(!checked.answered);
    assert_eq!(checked.unrecognised, Some("no such check"));
}

/// A connection as a try takes it, which has dropped and come back since.
fn moved_on(daemon: &Daemon, client: &Runtime) -> Opened {
    let consumer = client.block_on(dial(daemon.file(), DEFAULT_CALL_TIMEOUT));
    let opened = Opened::new(consumer.unwrap());
    assert_eq!(opened.epoch, 1);
    daemon.wait_for("the first connection", |held| held.connections.len() == 1);
    daemon.end_connections();
    daemon.wait_for("the client should come back", |held| {
        held.connections.len() == 2 && opened.consumer.current_epoch() == 2
    });
    opened
}

/// The client reports a drop only after it has failed the calls the drop
/// cut off, and a replacement can be in use by then, so each sign of a
/// changed connection counts without the others.
#[test]
fn each_sign_of_a_changed_connection_counts_alone() {
    let client = Runtime::new().unwrap();
    let answered: Result<(), CallError> = Ok(());
    // Stays open, so an empty queue is one nothing was reported to.
    let (_silent, silence) = mpsc::unbounded_channel();

    let daemon = Daemon::start(Script::new(recognised(), Reply::Never));
    let mut replaced = moved_on(&daemon, &client);
    replaced.states = silence;
    assert_eq!(
        replaced.still_the_same(&answered),
        Err(ended()),
        "a new connection whose drop wasn't reported yet"
    );

    // Never taken again, so its number stays the same.
    let mut script = Script::new(Reply::Never, Reply::Never);
    script.cut = Some(Cut::At(DESCRIBE));
    script.returns = false;
    let daemon = Daemon::start(script);
    let consumer = client.block_on(dial(daemon.file(), DEFAULT_CALL_TIMEOUT));
    let mut dropped = Opened::new(consumer.unwrap());
    let cut_off = client.block_on(dropped.consumer.describe_connection());
    assert!(cut_off.is_err());
    let until = Instant::now() + LIMIT;
    while dropped.states.is_empty() {
        assert!(Instant::now() < until, "the drop was never reported");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(dropped.consumer.current_epoch(), 1);
    assert_eq!(
        dropped.still_the_same(&answered),
        Err(ended()),
        "a reported drop"
    );
    let (_silent, silence) = mpsc::unbounded_channel();
    dropped.states = silence;
    assert_eq!(dropped.still_the_same(&answered), Ok(()));
    assert_eq!(
        dropped.still_the_same(&cut_off),
        Err(ended()),
        "a read the drop cut off"
    );
}

/// A drop and return between any two reads, or during one, ends the try
/// with its own reason and leaves nothing of it behind. The next try
/// starts from nothing and connects.
#[test]
fn a_drop_between_the_reads_fails_the_try_and_a_later_one_connects() {
    let mut cases = Vec::new();
    for (name, platform, describe) in opening() {
        let mut cuts = vec![Cut::After(DESCRIBE), Cut::At(CATALOG)];
        if name == "neither elsewhere" {
            cuts.extend([Cut::At(LAUNCH), Cut::After(LAUNCH)]);
            // This answer alone would give a page.
            for cut in [Cut::After(DESCRIBE), Cut::At(LAUNCH)] {
                cases.push(("ready", platform, neither(), launch("ready_release"), cut));
            }
        }
        for cut in cuts {
            let launch = launch("already_running");
            cases.push((name, platform, describe.clone(), launch, cut));
        }
    }
    for (name, platform, describe, launch_check, cut) in cases {
        let mut script = Script::new(describe, launch_check);
        script.cut = Some(cut);
        let daemon = Daemon::start(script);
        let mut tries = Tries::start(daemon.file(), platform, DEFAULT_CALL_TIMEOUT);
        let (pause, next) = tries.failed();
        assert_eq!(*tries.data.link, ended(), "{name}, {cut:?}");
        assert_eq!(pause, Duration::from_secs(1));
        daemon.wait_for_closed();
        for op in daemon.held().asked().concat() {
            // The service is asked whether this computer is a copy, too.
            assert!(
                [DESCRIBE, SERVICE, LAUNCH, CATALOG].contains(&op),
                "{name}: {op}"
            );
        }

        let before = daemon.held().connections.len();
        daemon.held().script.launch = launch("already_running");
        next();
        tries.connected();
        assert_eq!(tries.dials(), 2);
        // The client of the try before can come back once more by itself.
        // Nobody asks anything over that connection.
        let held = daemon.held();
        let asked = held.asked();
        let first = asked[before..].iter().find(|asked| !asked.is_empty());
        assert_eq!(first.unwrap()[0], DESCRIBE, "{name}");
    }
}

/// The drop is the reason even when the read it broke has words of its
/// own, whether or not the connection comes back.
#[test]
fn a_drop_wins_over_the_failure_of_the_read_it_broke() {
    let mut cases = vec![("description", MAC, recognised(), Cut::At(DESCRIBE))];
    cases.push(("launch check", ELSEWHERE, neither(), Cut::At(LAUNCH)));
    for (name, platform, describe) in opening() {
        cases.push((name, platform, describe, Cut::At(CATALOG)));
    }
    for (name, platform, describe, cut) in cases {
        for returns in [true, false] {
            let mut script = Script::new(describe.clone(), launch("not_trusted"));
            script.catalog = refused();
            script.cut = Some(cut);
            script.returns = returns;
            let daemon = Daemon::start(script);
            let mut tries = Tries::start(daemon.file(), platform, SHORT);
            let (pause, _) = tries.failed();
            assert_eq!(*tries.data.link, ended(), "{name}, returns: {returns}");
            assert_eq!(pause, Duration::from_secs(1));
        }
    }
}

#[test]
fn a_read_that_fails_on_the_same_connection_keeps_its_own_words() {
    let not_listed = Link::Unavailable(format!(
        "CortexKit did not list its modules: {}.",
        CallError::Module(refusal("not_allowed"))
    ));
    let older = ("an older Subconscious", MAC, unsupported());
    for (name, platform, describe) in opening().into_iter().chain([older]) {
        let mut script = Script::new(describe, launch("not_trusted"));
        script.catalog = refused();
        let daemon = Daemon::start(script);
        let mut tries = Tries::start(daemon.file(), platform, DEFAULT_CALL_TIMEOUT);
        for seconds in [1, 2] {
            let (pause, next) = tries.failed();
            assert_eq!(*tries.data.link, not_listed, "{name}");
            assert_eq!(pause, Duration::from_secs(seconds));
            next();
        }
    }

    let daemon = Daemon::start(Script::new(Reply::Never, Reply::Never));
    let mut tries = Tries::start(daemon.file(), MAC, SHORT);
    for seconds in [1, 2] {
        let (pause, next) = tries.failed();
        let Link::Unavailable(reason) = &*tries.data.link else {
            panic!("{:?}", *tries.data.link);
        };
        let error = reason
            .strip_prefix("CortexKit did not accept the connection: ")
            .and_then(|rest| rest.strip_suffix('.'));
        assert!(error.is_some_and(|error| !error.is_empty()), "{reason}");
        assert_eq!(pause, Duration::from_secs(seconds));
        next();
    }
    assert!(daemon.held().requests(CATALOG).is_empty());
}

/// An older Subconscious was asked nothing a later connection could
/// change, so its try goes on over a drop as it did before the check: a
/// catalog that was read gives a link whose follower hears of the drop,
/// and one that wasn't read says so in its own words.
#[test]
fn a_drop_after_no_such_check_only_matters_if_the_catalog_is_not_read() {
    let mut script = Script::new(unsupported(), Reply::Never);
    script.cut = Some(Cut::At(CATALOG));
    let daemon = Daemon::start(script);
    let mut tries = Tries::start(daemon.file(), ELSEWHERE, DEFAULT_CALL_TIMEOUT);
    tries.connected();
    tries.wait_for("the follower should hear of the return", |data| {
        data.sign_ins_transport_epoch == Some(2)
    });
    {
        let held = daemon.held();
        let asked = held.asked();
        assert_eq!(asked[0], [DESCRIBE, CATALOG]);
        assert_eq!(asked[1][0], CATALOG);
        assert_eq!(held.requests(DESCRIBE).len(), 1);
    }
    assert_eq!(tries.dials(), 1);

    for returns in [true, false] {
        let mut script = Script::new(unsupported(), Reply::Never);
        script.catalog = refused();
        script.cut = Some(Cut::At(CATALOG));
        script.returns = returns;
        let daemon = Daemon::start(script);
        let mut tries = Tries::start(daemon.file(), ELSEWHERE, SHORT);
        let _ = tries.failed();
        let Link::Unavailable(reason) = &*tries.data.link else {
            panic!("{:?}", *tries.data.link);
        };
        assert!(
            reason.starts_with("CortexKit did not list its modules: "),
            "{reason}"
        );
    }
}

/// A copy on macOS is known by its signature, which a restart of the service
/// doesn't change. An older Windows or Linux service that has no recognition
/// check isn't asked again either.
#[test]
fn a_link_that_drops_and_returns_is_not_checked_again_where_nothing_is_forgotten() {
    for (platform, describe) in [(MAC, recognised()), (ELSEWHERE, unsupported())] {
        let daemon = Daemon::start(Script::new(describe, launch("not_trusted")));
        let mut tries = Tries::start(daemon.file(), platform, DEFAULT_CALL_TIMEOUT);
        tries.connected();
        tries.wait_for("the first catalog", |data| {
            data.sign_ins_transport_epoch == Some(1)
        });
        daemon.held().script.describe = if platform == MAC {
            untrusted()
        } else {
            neither()
        };
        daemon.held().script.launch = launch("ready_release");
        daemon.end_connections();
        tries.wait_for("the return", |data| {
            data.sign_ins_transport_epoch == Some(2)
        });
        daemon.wait_for("the follower should read the catalog again", |held| {
            held.asked()[1..].concat().contains(&CATALOG)
        });
        tries.take();
        assert_eq!(*tries.data.link, CONNECTED);
        for op in daemon.held().asked()[1..].concat() {
            assert!(![DESCRIBE, LAUNCH].contains(&op), "checked again: {op}");
        }
        assert_eq!(tries.dials(), 1);
        assert!(tries.timers.try_recv().is_err(), "a retry was scheduled");
    }
}

/// Only a description that names nothing leads to the launch check, and
/// only on Windows and Linux. Whatever comes of it, short of a ready
/// installed copy, the workspace opens.
#[test]
fn the_launch_check_is_asked_only_where_it_can_help() {
    let answered = launch("app_not_installed");
    let left_out = Reply::Body(json!({"op": LAUNCH, "entries": []}));
    let mut cases = vec![
        (ELSEWHERE, neither(), answered.clone(), true),
        (ELSEWHERE, neither(), left_out, true),
        (ELSEWHERE, neither(), unsupported(), true),
        (ELSEWHERE, neither(), refused(), true),
        (ELSEWHERE, neither(), Reply::Never, true),
    ];
    for describe in [recognised(), refused(), unsupported()] {
        for platform in [MAC, ELSEWHERE] {
            cases.push((platform, describe.clone(), answered.clone(), false));
        }
    }
    cases.push((MAC, neither(), answered.clone(), false));
    cases.push((ELSEWHERE, untrusted(), answered.clone(), false));
    cases.push((ELSEWHERE, unreadable(), answered, false));
    for (platform, describe, launch, asks) in cases {
        let name = format!("{platform:?}, {describe:?}, {launch:?}");
        let daemon = Daemon::start(Script::new(describe, launch));
        let mut tries = Tries::start(daemon.file(), platform, SHORT);
        tries.connected();
        let held = daemon.held();
        let expected = if asks {
            &[DESCRIBE, LAUNCH, CATALOG][..]
        } else {
            &[DESCRIBE, CATALOG]
        };
        assert_eq!(held.asked()[0][..expected.len()], *expected, "{name}");
        assert_eq!(held.requests(LAUNCH).len(), usize::from(asks), "{name}");
        assert_eq!(held.requests(DESCRIBE).len(), 1, "{name}");
    }
}

/// "I am still looking" is neither yes nor no. The same connection is asked
/// again until the service has made up its mind, and nothing shows and
/// nothing else is asked meanwhile. That answer alone counts then.
#[test]
fn a_service_that_is_still_looking_is_asked_until_it_has_looked() {
    let untrusted_page = Recovery::Untrusted {
        cdhash: alfonso_core::wire::recognition::Cdhash::read(HASH).unwrap(),
        can_ask: false,
    };
    for (name, platform, describe, then, page) in [
        ("recognised", MAC, recognised(), &[CATALOG][..], None),
        ("recognised", ELSEWHERE, recognised(), &[CATALOG], None),
        ("nothing on macOS", MAC, neither(), &[CATALOG], None),
        (
            "untrusted",
            MAC,
            untrusted(),
            &TRUST_CHECK[1..],
            Some(untrusted_page),
        ),
        (
            "nothing elsewhere",
            ELSEWHERE,
            neither(),
            &[LAUNCH],
            Some(Recovery::Installed),
        ),
    ] {
        let mut script = Script::new(describe, launch("ready_release"));
        script.at_first = vec![unfinished(); 3].into();
        let daemon = Daemon::start(script);
        let mut tries = Tries::start(daemon.file(), platform, DEFAULT_CALL_TIMEOUT);
        let until = Instant::now() + LIMIT;
        while *tries.data.link == Link::Connecting {
            assert!(Instant::now() < until, "{name}: no end");
            std::thread::sleep(Duration::from_millis(1));
            tries.take();
        }
        assert_eq!(
            *tries.data.link,
            page.map_or(CONNECTED, Link::Recovery),
            "{name} on {platform:?}"
        );
        let expected = [&[DESCRIBE; 4], then].concat();
        assert_eq!(
            daemon.held().asked()[0][..expected.len()],
            expected,
            "{name}"
        );
        assert_eq!(tries.dials(), 1, "{name}");
    }
}

/// A service that never makes up its mind doesn't stop the app reading the
/// catalog. An answer that names this app is enough, whatever else the service
/// still looks at.
#[test]
fn a_service_that_never_finishes_looking_still_gets_a_catalog() {
    let named = described(json!({
        "operator_app": {"app": "alfonso-desktop", "pid": std::process::id()},
        "check_incomplete": true,
    }));
    for platform in [MAC, ELSEWHERE] {
        for (describe, times) in [(unfinished(), LOOKED_AT_MOST), (named.clone(), 1)] {
            let daemon = Daemon::start(Script::new(describe, launch("ready_release")));
            let mut tries = Tries::start(daemon.file(), platform, DEFAULT_CALL_TIMEOUT);
            tries.connected();
            let held = daemon.held();
            assert_eq!(
                held.asked()[0][..times],
                vec![DESCRIBE; times],
                "{platform:?}"
            );
            assert!(held.requests(LAUNCH).is_empty(), "{platform:?}");
            assert_eq!(held.asked()[0][times], CATALOG, "{platform:?}");
        }
    }
}

#[test]
fn opening_for_a_copy_not_recognised_writes_one_line_that_names_the_report() {
    let client = Runtime::new().unwrap();
    for (platform, describe, launch, report) in [
        (MAC, recognised(), Reply::Never, None),
        (ELSEWHERE, recognised(), Reply::Never, None),
        (MAC, unsupported(), Reply::Never, Some("no such check")),
        (MAC, refused(), Reply::Never, Some("the check was refused")),
        (MAC, neither(), Reply::Never, Some("not recognised")),
        (
            MAC,
            unfinished(),
            Reply::Never,
            Some("its check of this copy didn’t finish"),
        ),
        (
            ELSEWHERE,
            unfinished(),
            Reply::Never,
            Some("its check of this copy didn’t finish"),
        ),
        (
            ELSEWHERE,
            untrusted(),
            Reply::Never,
            Some("an untrusted development build"),
        ),
        (
            ELSEWHERE,
            neither(),
            launch("not_trusted"),
            Some("not recognised, launch check not_trusted"),
        ),
        (
            ELSEWHERE,
            neither(),
            launch(RAW),
            Some("not recognised, launch check with another reason"),
        ),
        (
            ELSEWHERE,
            neither(),
            refused(),
            Some("not recognised, launch check refused"),
        ),
    ] {
        let daemon = Daemon::start(Script::new(describe, launch));
        let (send, _changes) = channel();
        let out = Out {
            send,
            waker: Arc::new(|| {}),
        };
        let slot = Arc::new(Slot::default());
        let mut link = None;
        // The try runs on this thread, where its lines are captured, and
        // the followers it starts run on the runtime's own.
        let lines = log::capture(|| {
            let dial = dial(daemon.file(), DEFAULT_CALL_TIMEOUT);
            link = Some(client.block_on(connect(
                out,
                slot.clone(),
                dial,
                platform,
                crate::source::approval_key::operator_local::Readiness::for_run(true),
                crate::source::machine::jobs(),
            )));
        });
        assert_eq!(link, Some(CONNECTED), "{report:?}");
        assert!(slot.get().is_some());
        let expected: Vec<String> = report
            .iter()
            .map(|report| format!("Subconscious did not confirm this copy of Alfonso: {report}\n"))
            .collect();
        assert_eq!(lines.len(), expected.len(), "{lines:?}");
        for (line, expected) in lines.iter().zip(&expected) {
            assert!(line.ends_with(expected), "{line}");
            assert!(!line.contains(HASH) && !line.contains(RAW), "{line}");
        }
    }
}

/// A window whose connection is `live`, with a chat message and a room
/// post that have waited for a link since before it opened.
fn window(live: Live) -> rune::Runtime<crate::state::App> {
    let mut rt = crate::screen_tests::window_of((1200., 800.));
    rt.update(move |s, _| {
        s.model.source = alfonso_core::model::Source::Live;
        *s.data.link = Link::Connecting;
        let row = json!({
            "agentId": "agent-1", "activity": "idle",
            "residence": {"harness": "broca", "session": "ses_waiting", "state": "active"}
        });
        let row = serde_json::from_value(row).unwrap();
        s.data.residences.rows.insert("agent-1".into(), row);
        s.data.hold_chat_page(
            &("broca".into(), "ses_waiting".into()),
            &json!({"messages": []}),
        );
        Shown::quiet(&mut s.data.outbox).restore_kept(
            "agent-1",
            &[waiting_message()],
            unsent::CLOSED_WHILE_SENDING,
        );
        let post = rooms::SavedPost {
            params: rooms::post_params(ROOM, "Still here", "post-1", 1_000, false),
            state: rooms::SavedState::Waiting,
            reason: None,
            unreachable: true,
            after: None,
        };
        let closed = unsent::CLOSED_WHILE_SENDING;
        Shown::quiet(&mut s.data.room_writes).restore(ROOM, &[post], closed);
        *s.live = Some(live);
    });
    rt.frame(0.);
    rt
}

/// Draws frames that take no time on the window's clock until `ready`.
#[track_caller]
fn frames_until(
    rt: &mut rune::Runtime<crate::state::App>,
    what: &str,
    ready: impl Fn(&crate::state::App) -> bool,
) {
    let until = Instant::now() + LIMIT;
    while !ready(&rt.state) {
        assert!(Instant::now() < until, "{what}: {:?}", *rt.state.data.link);
        std::thread::sleep(Duration::from_millis(1));
        pass(rt, 0.);
    }
}

/// Lets the window look at what arrived once `seconds` have passed on its
/// clock.
fn pass(rt: &mut rune::Runtime<crate::state::App>, seconds: f64) {
    rt.update(|_, _| {});
    rt.frame(seconds);
}

/// The messages that waited stay where they are while the page stands,
/// and the link that comes later wakes none of them: each goes at its own
/// next try, once, as the request it first was.
#[test]
fn a_later_try_that_opens_starts_the_feeds_once_and_each_waiting_message_goes_once() {
    let daemon = Daemon::start(Script::new(untrusted(), Reply::Never));
    let (live, timers, dials) = live(daemon.file(), MAC, DEFAULT_CALL_TIMEOUT);
    let mut rt = window(live);
    let sends = |held: &Held| {
        let sent = |op| held.requests(op).len();
        (sent(CHAT_SEND), sent(ROOM_POST))
    };
    for tries in 1..=2 {
        let (_, next) = timers.recv_timeout(LIMIT).expect("the try should fail");
        frames_until(&mut rt, "the page", |s| {
            matches!(*s.data.link, Link::Recovery(_))
        });
        // Longer than the five seconds between a message's own tries.
        pass(&mut rt, 6.);
        pass(&mut rt, 0.);
        daemon.wait_for_closed();
        assert_eq!(daemon.held().asked(), vec![TRUST_CHECK; tries]);
        if tries == 2 {
            daemon.held().script.describe = recognised();
        }
        next();
    }
    frames_until(&mut rt, "the link", |s| s.data.link.is_connected());
    pass(&mut rt, 0.);
    assert_eq!(sends(&daemon.held()), (0, 0), "the link woke a message");

    pass(&mut rt, 6.);
    frames_until(&mut rt, "both messages should be taken", |s| {
        let taken =
            s.data.outbox.get("message-1").map(|sent| sent.state) == Some(outbox::SendState::Taken);
        taken && s.data.room_writes.saved_posts().is_empty()
    });
    for _ in 0..8 {
        pass(&mut rt, 6.);
    }
    assert_eq!(sends(&daemon.held()), (1, 1));
    let held = daemon.held();
    let id = |op: &str, name: &str| held.requests(op)[0]["params"][name].clone();
    assert_eq!(id(CHAT_SEND, "clientMessageId"), "message-1");
    assert_eq!(id(ROOM_POST, "sendId"), "post-1");
    assert_eq!(held.connections.len(), 3);
    for feed in ["catalog.watch", "supervisor.spawn_subscribe"] {
        assert_eq!(held.requests(feed).len(), 1, "{feed}");
    }
    assert_eq!(dials.load(Ordering::SeqCst), 3);
}

/// A run that only draws pictures of the live app reads as any other,
/// at the same times, and its presses add no try.
#[test]
fn a_window_that_only_looks_checks_at_its_usual_times_and_one_with_no_link_never() {
    let press = |rt: &mut rune::Runtime<crate::state::App>| {
        rt.update(|s, _| crate::module_health::connect_now(s, crate::state::FIRST));
    };
    let daemon = Daemon::start(Script::new(untrusted(), Reply::Never));
    let (live, timers, dials) = live(daemon.file(), MAC, DEFAULT_CALL_TIMEOUT);
    let mut rt = window(live);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    for tries in 1..=3 {
        let (_, next) = timers.recv_timeout(LIMIT).expect("the try should fail");
        frames_until(&mut rt, "the page", |s| {
            matches!(*s.data.link, Link::Recovery(_))
        });
        press(&mut rt);
        daemon.wait_for_closed();
        assert_eq!(dials.load(Ordering::SeqCst), tries, "a press made a try");
        assert_eq!(daemon.held().asked(), vec![TRUST_CHECK; tries]);
        next();
    }

    let mut sample = crate::screen_tests::window_of((1200., 800.));
    press(&mut sample);
    sample.frame(6.);
    assert!(sample.state.live.is_none());
    assert!(!*sample.state.data.trying_link);
}
