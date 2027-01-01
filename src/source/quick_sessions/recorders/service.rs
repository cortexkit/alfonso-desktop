//! A stand-in for this computer's daemon: a local socket a real
//! `SubcConsumer` connects to, which answers this computer's directory
//! (`project.computers`) with the id the test gives, serves the
//! quick-session reads from the shared [`Script`], and holds every other
//! subscription open and silent. Every other call is refused, so the app's
//! other readers find nothing here and send nothing twice. Every request is
//! recorded, served or refused, for a test that compares all the app asked.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use subc_client_rs::{ConsumerOptions, SubcConsumer};
use subc_protocol::{ErrorBody, Flags, Frame, FrameType, Priority};
use subc_transport::{
    authenticate_server,
    connection_file::{ConnectionInfo, Endpoint, LocalEndpoint, SCHEMA_VERSION},
    read_frame, write_atomic_with_local_endpoint, write_frame,
};
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::Script;

const LIMIT: Duration = Duration::from_secs(5);
const KEY: [u8; 32] = [23; 32];
const DAEMON: [u8; 16] = [29; 16];
const VERSION: &str = "0.52.0";

pub(in crate::source::quick_sessions) struct Sandbox(pub(in crate::source::quick_sessions) PathBuf);

impl Sandbox {
    pub(in crate::source::quick_sessions) fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let parent = PathBuf::from("target/scratch");
        fs::create_dir_all(&parent).unwrap();
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!("sessions-{}-{id}", std::process::id()));
            // The real client requires a private parent for its connection file.
            match subc_os::create_private_directory_exclusive(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create isolated service directory: {error}"),
            }
        }
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
mod local {
    use super::{LocalEndpoint, Sandbox};
    use tokio::net::{UnixListener, UnixStream};

    pub(super) struct Listener(UnixListener);

    impl Listener {
        pub(super) fn bind(directory: &Sandbox) -> (Self, LocalEndpoint) {
            let path = directory.0.join("s");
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
    use super::{LocalEndpoint, Sandbox};
    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

    pub(super) struct Listener {
        name: String,
        next: NamedPipeServer,
    }

    impl Listener {
        pub(super) fn bind(_: &Sandbox) -> (Self, LocalEndpoint) {
            let (_, id) = alfonso_core::wire::attempt();
            let name = format!(r"\\.\pipe\alfonso-test-sessions-{id}");
            let next = ServerOptions::new()
                .first_pipe_instance(true)
                .create(&name)
                .unwrap();
            let endpoint = LocalEndpoint::Pipe { name: name.clone() };
            (Self { name, next }, endpoint)
        }

        pub(super) async fn accept(&mut self) -> NamedPipeServer {
            self.next.connect().await.unwrap();
            let next = ServerOptions::new().create(&self.name).unwrap();
            std::mem::replace(&mut self.next, next)
        }
    }
}

enum Command {
    /// Send a notice on the newest session watch.
    Notice(Value),
    /// Send every list answer held back so far.
    Release,
    /// Close the connection; the client reconnects only after `Reconnect`.
    Disconnect,
    Reconnect,
}

/// One request the service received, whatever it asked and whether or not
/// the service serves it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Received {
    /// The operation named, as `op` or `method` in the request.
    pub(crate) op: String,
    /// The whole request as sent.
    pub(crate) body: Value,
    /// Whether it opened a subscription rather than asking once.
    pub(crate) subscription: bool,
}

/// What the service holds for the test besides the shared script.
#[derive(Default)]
struct Shared {
    /// The id the directory gives for this computer.
    this_computer: Option<String>,
    /// How many directory reads it answered.
    directory_reads: usize,
    /// An older daemon has no quick-session operations.
    without_sessions: bool,
    /// Every request received, in order, including those it refuses, so a
    /// test can see everything the app asked of this computer.
    received: Vec<Received>,
}

pub(crate) struct Service {
    _directory: Sandbox,
    worker: JoinHandle<()>,
    pub(crate) consumer: Arc<SubcConsumer>,
    pub(crate) script: Arc<Script>,
    shared: Arc<Mutex<Shared>>,
    commands: mpsc::UnboundedSender<Command>,
}

impl Service {
    /// Starts the service on `runtime` and connects a client to it. The
    /// directory names this computer `this_computer`.
    pub(crate) fn start(runtime: &Handle, this_computer: &str) -> Self {
        let directory = Sandbox::new();
        let file = directory.0.join("connection.json");
        let (bound, endpoint) = {
            let _entered = runtime.enter();
            local::Listener::bind(&directory)
        };
        write_atomic_with_local_endpoint(
            &file,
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
        let script = Arc::new(Script::default());
        let shared = Arc::new(Mutex::new(Shared {
            this_computer: Some(this_computer.to_owned()),
            ..Shared::default()
        }));
        let (commands, inbox) = mpsc::unbounded_channel();
        let worker = runtime.spawn(serve(bound, script.clone(), shared.clone(), inbox));
        let consumer = runtime.block_on(SubcConsumer::connect_local(
            &file,
            ConsumerOptions {
                handshake_timeout: LIMIT,
                ..ConsumerOptions::default()
            },
        ));
        Self {
            _directory: directory,
            worker,
            consumer: Arc::new(consumer.unwrap()),
            script,
            shared,
            commands,
        }
    }

    /// Lists no quick-session operations and refuses both calls and watches
    /// for them. The directory still names this computer.
    pub(crate) fn without_sessions(&self) {
        self.shared.lock().unwrap().without_sessions = true;
        self.script.always("catalog.list", super::routing_catalog());
    }

    /// How many directory reads the service answered.
    pub(crate) fn directory_reads(&self) -> usize {
        assert!(
            !self.worker.is_finished(),
            "the stand-in service stopped early"
        );
        self.shared.lock().unwrap().directory_reads
    }

    /// Every request the service received so far, served or refused.
    pub(crate) fn received(&self) -> Vec<Received> {
        assert!(
            !self.worker.is_finished(),
            "the stand-in service stopped early"
        );
        self.shared.lock().unwrap().received.clone()
    }

    pub(crate) fn notice(&self, notice: Value) {
        self.commands.send(Command::Notice(notice)).unwrap();
    }

    /// Sends the list answers held back on the current connection.
    pub(crate) fn release(&self) {
        self.commands.send(Command::Release).unwrap();
    }

    pub(crate) fn disconnect(&self) {
        self.commands.send(Command::Disconnect).unwrap();
    }

    pub(crate) fn reconnect(&self) {
        self.commands.send(Command::Reconnect).unwrap();
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

async fn answer(
    stream: &mut (impl AsyncWrite + Unpin),
    request: &Frame,
    kind: FrameType,
    body: Value,
) {
    let response = Frame::build_with_version(
        request.header.ver,
        kind,
        Flags::new(false, Priority::Interactive, false),
        request.header.channel,
        request.header.epoch,
        request.header.corr,
        serde_json::to_vec(&body).unwrap(),
    )
    .unwrap();
    write_frame(stream, &response).await.unwrap();
    stream.flush().await.unwrap();
}

fn operation(body: &Value) -> &str {
    body["op"]
        .as_str()
        .or_else(|| body["method"].as_str())
        .unwrap_or_default()
}

async fn serve(
    mut bound: local::Listener,
    script: Arc<Script>,
    shared: Arc<Mutex<Shared>>,
    mut commands: mpsc::UnboundedReceiver<Command>,
) {
    let mut channels: u16 = 6;
    loop {
        let mut stream = bound.accept().await;
        authenticate_server(&mut stream, &KEY, &DAEMON, VERSION, LIMIT)
            .await
            .unwrap();
        let (mut reader, mut writer) = tokio::io::split(stream);
        // The session watches open on this connection, newest last.
        let mut watches: Vec<Frame> = Vec::new();
        // List answers held back on this connection, with their requests.
        let mut held: Vec<(Frame, Value)> = Vec::new();
        'requests: loop {
            let read = read_frame(&mut reader);
            tokio::pin!(read);
            let frame = loop {
                tokio::select! {
                    result = &mut read => match result {
                        Ok(Some(frame)) => break frame,
                        _ => break 'requests,
                    },
                    command = commands.recv() => match command {
                        Some(Command::Notice(notice)) => {
                            let watch = watches.last().expect("an open session watch").clone();
                            answer(&mut writer, &watch, FrameType::StreamData, notice).await;
                        }
                        Some(Command::Release) => {
                            for (request, reply) in held.drain(..) {
                                answer(&mut writer, &request, FrameType::Response, reply).await;
                            }
                        }
                        Some(Command::Disconnect) => break 'requests,
                        Some(Command::Reconnect) => unreachable!("the link is connected"),
                        None => return,
                    }
                }
            };
            if frame.header.ty != FrameType::Request {
                continue;
            }
            let body: Value = serde_json::from_slice(&frame.body).unwrap_or_default();
            let op = operation(&body).to_owned();
            let without_sessions = {
                let mut shared = shared.lock().unwrap();
                shared.received.push(Received {
                    op: op.clone(),
                    body: body.clone(),
                    subscription: frame.header.flags.is_subscription(),
                });
                shared.without_sessions
            };
            match op.as_str() {
                "route.open" => {
                    channels += 1;
                    let opened =
                        json!({"op": "route.open", "route_channel": channels, "route_epoch": 1});
                    answer(&mut writer, &frame, FrameType::Response, opened).await;
                }
                "project.computers" => {
                    let this_computer = {
                        let mut shared = shared.lock().unwrap();
                        shared.directory_reads += 1;
                        shared.this_computer.clone()
                    };
                    let reply = json!({"result": {
                        "generation": 1,
                        "projects": [],
                        "workspaces": [],
                        "thisComputer": this_computer,
                    }});
                    answer(&mut writer, &frame, FrameType::Response, reply).await;
                }
                // No computer is paired. Refused, it would be asked for again
                // after a pause, and no window here would come to rest.
                "callosum.computers_read" => {
                    let reply = json!({"result": {"computers": []}});
                    answer(&mut writer, &frame, FrameType::Response, reply).await;
                }
                op if without_sessions && op.starts_with("session.") => {
                    let refusal = ErrorBody::new("unknown_method", "unknown session operation");
                    let refusal = serde_json::to_value(refusal).unwrap();
                    answer(&mut writer, &frame, FrameType::Error, refusal).await;
                }
                _ if frame.header.flags.is_subscription() => {
                    if op == "callosum.computer_add_watch"
                        && let Some(reply) = script
                            .response(&op, &body["params"])
                            .filter(|reply| reply.error)
                    {
                        answer(&mut writer, &frame, FrameType::Error, reply.body).await;
                        continue;
                    }
                    // A watch without a script is held open and silent.
                    if let Some(notices) = script.watched(&op, &body["params"]) {
                        for notice in notices {
                            answer(&mut writer, &frame, FrameType::StreamData, notice).await;
                        }
                    }
                    if op == "session.watch" {
                        watches.push(frame);
                    }
                }
                _ => match script.response(&op, &body["params"]) {
                    Some(reply) if op == "session.list" && script.holding_lists() => {
                        held.push((frame, reply.body));
                    }
                    Some(reply) => {
                        let kind = if reply.error {
                            FrameType::Error
                        } else {
                            FrameType::Response
                        };
                        answer(&mut writer, &frame, kind, reply.body).await;
                    }
                    None => {
                        let refusal = ErrorBody::new("not_served", "outside the test service");
                        let refusal = serde_json::to_value(refusal).unwrap();
                        answer(&mut writer, &frame, FrameType::Error, refusal).await;
                    }
                },
            }
        }
        drop(reader);
        drop(writer);
        match commands.recv().await {
            Some(Command::Reconnect) => {}
            None => return,
            Some(_) => panic!("expected a reconnect after the connection closed"),
        }
    }
}
