use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use alfonso_core::panes::spending::settings as limits;
use serde_json::{Value, json};
use subc_client_rs::{ConsumerOptions, SubcConsumer};
use subc_protocol::{ErrorBody, Flags, Frame, FrameType, Priority};
use subc_transport::{
    authenticate_server,
    connection_file::{ConnectionInfo, Endpoint, LocalEndpoint, SCHEMA_VERSION},
    read_frame, write_atomic_with_local_endpoint, write_frame,
};
use tokio::{
    io::{AsyncWrite, AsyncWriteExt},
    runtime::Runtime,
    sync::mpsc,
    task::JoinHandle,
};

use super::samples::{Register, Samples};

const LIMIT: Duration = Duration::from_secs(5);
const KEY: [u8; 32] = [19; 32];
const DAEMON: [u8; 16] = [27; 16];
const VERSION: &str = "0.52.0";
pub(super) const REGISTER: &str = "callosum.local_approval_key_register";
pub(super) const KEY_STATUS: &str = "callosum.local_approval_key_status";
/// What the typed confirmation of a registration says.
pub(super) const TYPED: &str = "Register this computer for approvals? Enter PROCEED.";
const PUBLISH: &str = "fleet.setting_publish";
pub(super) const FLEET_COMPUTERS: &str = "callosum.fleet_computers_read";
const ROUTE: u16 = 7;
const DELIVERY_ROUTE: u16 = 8;
const VAULT_ROUTE: u16 = 9;
const KEPT_KEY: &str = "approver.key_status";

struct Sandbox(PathBuf);

impl Sandbox {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let parent = PathBuf::from("target/scratch");
        fs::create_dir_all(&parent).unwrap();
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!("shared-{}-{id}", std::process::id()));
            // The real client requires a private parent for its connection
            // file. Inheriting the checkout's permissions can fail on Windows.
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

#[derive(Clone)]
pub(super) struct Request {
    pub channel: u16,
    pub body: Value,
    pub bytes: Vec<u8>,
}

impl Request {
    pub fn operation(&self) -> &str {
        operation(&self.body)
    }
}

pub(super) fn operation(body: &Value) -> &str {
    body["op"]
        .as_str()
        .or_else(|| body["method"].as_str())
        .unwrap_or_default()
}

pub(super) struct Service {
    _file: ConnectionFile,
    worker: JoinHandle<()>,
    pub consumer: Arc<SubcConsumer>,
    calls: Arc<Mutex<Vec<Request>>>,
    commands: mpsc::UnboundedSender<Command>,
    pair_held: Arc<AtomicBool>,
    pair: Arc<Mutex<(Value, Value)>>,
}

pub(super) enum Reply {
    Sample,
    Body(Value),
    Refusal(ErrorBody),
    Lost,
}

enum Command {
    Reply(usize, Reply),
    Disconnect,
    Reconnect,
}

// Unix sockets and Windows pipes use the same test protocol. After a
// disconnect, the test decides when the service can accept a new handshake.
#[cfg(unix)]
mod local {
    use super::{LocalEndpoint, Sandbox};
    use tokio::net::{UnixListener, UnixStream};

    pub(super) struct Listener(UnixListener);

    impl Listener {
        pub(super) fn bind(directory: &Sandbox) -> (Self, LocalEndpoint) {
            // A relative socket path also works in a checkout with a long path.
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
            let name = format!(r"\\.\pipe\alfonso-test-budget-{id}");
            let next = ServerOptions::new()
                .first_pipe_instance(true)
                .create(&name)
                .unwrap();
            let endpoint = LocalEndpoint::Pipe { name: name.clone() };
            (Self { name, next }, endpoint)
        }

        pub(super) async fn accept(&mut self) -> NamedPipeServer {
            self.next.connect().await.unwrap();
            // Each instance accepts one client. Keep the name bound across
            // a disconnect so a reconnect cannot race the next listener.
            let next = ServerOptions::new().create(&self.name).unwrap();
            std::mem::replace(&mut self.next, next)
        }
    }
}

/// The private endpoint an offline daemon listens on: the directory that
/// holds it, removed with it, and the connection file the real client reads.
pub(in crate::source) struct ConnectionFile {
    _directory: Sandbox,
    file: PathBuf,
}

/// Takes the real client's connections to that endpoint, each past its
/// handshake.
pub(in crate::source) struct Accept(local::Listener);

/// A connection the real client made to an offline daemon.
#[cfg(unix)]
pub(in crate::source) type Stream = tokio::net::UnixStream;
#[cfg(windows)]
pub(in crate::source) type Stream = tokio::net::windows::named_pipe::NamedPipeServer;

/// Binds a new private endpoint and writes its connection file.
pub(in crate::source) fn listen(runtime: &Runtime) -> (ConnectionFile, Accept) {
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
    (
        ConnectionFile {
            _directory: directory,
            file,
        },
        Accept(bound),
    )
}

impl ConnectionFile {
    /// The real client, connected to this endpoint.
    pub(in crate::source) fn connect(&self, runtime: &Runtime) -> Arc<SubcConsumer> {
        let consumer = runtime.block_on(SubcConsumer::connect_local(
            &self.file,
            ConsumerOptions {
                handshake_timeout: LIMIT,
                ..ConsumerOptions::default()
            },
        ));
        Arc::new(consumer.unwrap())
    }
}

impl Accept {
    pub(in crate::source) async fn next(&mut self) -> Stream {
        let mut stream = self.0.accept().await;
        authenticate_server(&mut stream, &KEY, &DAEMON, VERSION, LIMIT)
            .await
            .unwrap();
        stream
    }
}

impl Service {
    pub fn start(runtime: &Runtime, samples: Samples) -> Self {
        let (file, accept) = listen(runtime);
        let calls = Arc::new(Mutex::new(Vec::new()));
        let pair_held = Arc::new(AtomicBool::new(false));
        let pair = Arc::new(Mutex::new((samples.here.clone(), samples.fleet.clone())));
        let (commands, inbox) = mpsc::unbounded_channel();
        let worker = runtime.spawn(serve(
            accept,
            samples,
            calls.clone(),
            pair_held.clone(),
            pair.clone(),
            inbox,
        ));
        let consumer = file.connect(runtime);
        Self {
            _file: file,
            worker,
            consumer,
            calls,
            commands,
            pair_held,
            pair,
        }
    }

    pub fn calls(&self) -> Vec<Request> {
        assert!(
            !self.worker.is_finished(),
            "the injected service stopped early"
        );
        self.calls.lock().unwrap().clone()
    }

    pub fn answer_publish(&self) {
        self.reply(self.last(PUBLISH), Reply::Sample);
    }

    pub fn answer_proof(&self) {
        self.reply(self.last("config.fleet_status"), Reply::Sample);
    }

    fn last(&self, op: &str) -> usize {
        self.calls()
            .iter()
            .rposition(|r| r.operation() == op)
            .unwrap()
    }

    pub fn hold_pair(&self, hold: bool) {
        self.pair_held.store(hold, Ordering::SeqCst);
    }

    pub fn replace_pair(&self, samples: &Samples) {
        *self.pair.lock().unwrap() = (samples.here.clone(), samples.fleet.clone());
    }

    pub fn reply(&self, index: usize, reply: Reply) {
        self.commands.send(Command::Reply(index, reply)).unwrap();
    }

    pub fn disconnect(&self) {
        self.commands.send(Command::Disconnect).unwrap();
    }

    pub fn reconnect(&self) {
        self.commands.send(Command::Reconnect).unwrap();
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

pub(in crate::source) async fn answer(
    stream: &mut (impl AsyncWrite + Unpin),
    request: &Frame,
    kind: FrameType,
    corr: u64,
    body: Value,
) {
    let response = Frame::build_with_version(
        request.header.ver,
        kind,
        Flags::new(false, Priority::Interactive, false),
        request.header.channel,
        request.header.epoch,
        corr,
        serde_json::to_vec(&body).unwrap(),
    )
    .unwrap();
    write_frame(stream, &response).await.unwrap();
    stream.flush().await.unwrap();
}

async fn serve(
    mut bound: Accept,
    samples: Samples,
    calls: Arc<Mutex<Vec<Request>>>,
    pair_held: Arc<AtomicBool>,
    pair: Arc<Mutex<(Value, Value)>>,
    mut commands: mpsc::UnboundedReceiver<Command>,
) {
    let mut dispatched = false;
    let mut registered = samples.registered.clone();
    let mut typed = samples.register == Some(Register::Typed);
    loop {
        let stream = bound.next().await;
        let (mut reader, mut writer) = tokio::io::split(stream);
        let mut pending = BTreeMap::<usize, (Frame, Value)>::new();
        'requests: loop {
            // Keep a partially read frame alive while answering an earlier request.
            let read = read_frame(&mut reader);
            tokio::pin!(read);
            let frame = loop {
                tokio::select! {
                    result = &mut read => match result {
                        Ok(Some(frame)) => break frame,
                        _ => break 'requests,
                    },
                    command = commands.recv() => match command {
                        Some(Command::Reply(index, reply)) => {
                            let (request, sample) = pending.remove(&index).expect("reply to a held call");
                            let (kind, body) = match reply {
                                Reply::Sample => (FrameType::Response, sample),
                                Reply::Body(body) => (FrameType::Response, body),
                                Reply::Refusal(error) => (FrameType::Error, serde_json::to_value(error).unwrap()),
                                Reply::Lost => (FrameType::Error, serde_json::to_value(
                                    ErrorBody::new("outcome_unknown", "the reply was lost")
                                ).unwrap()),
                            };
                            answer(&mut writer, &request, kind, request.header.corr, body).await;
                        }
                        Some(Command::Disconnect) => break 'requests,
                        Some(Command::Reconnect) => unreachable!("link is already connected"),
                        None => return,
                    }
                }
            };
            if frame.header.ty != FrameType::Request {
                continue;
            }
            let body: Value = serde_json::from_slice(&frame.body).unwrap();
            let corr = frame.header.corr;
            let op = operation(&body);
            let response = match op {
                "config.schema" => samples.schema.clone(),
                "config.show" if body["through"] == "fleet" => pair.lock().unwrap().1.clone(),
                "config.show" => pair.lock().unwrap().0.clone(),
                "config.fleet_status" if dispatched && samples.status_after_publish.is_some() => {
                    samples.status_after_publish.as_ref().unwrap().clone()
                }
                "config.fleet_status" if dispatched => samples.proof(),
                "config.fleet_status" => samples.status.clone(),
                "config.plan" => {
                    if let Some((code, words)) = samples.refuse_plan {
                        let refusal = serde_json::to_value(ErrorBody::new(code, words)).unwrap();
                        answer(&mut writer, &frame, FrameType::Error, corr, refusal).await;
                        continue;
                    }
                    match &samples.zone {
                        Some((plan, _)) if body["edits"][0]["path"] == limits::TIME_ZONE => {
                            plan.clone()
                        }
                        _ => samples.plan.clone(),
                    }
                }
                "route.open" if body["target"]["module_id"] == "cingulate" => {
                    if samples.refuse_route {
                        answer(
                            &mut writer,
                            &frame,
                            FrameType::Error,
                            corr,
                            serde_json::to_value(ErrorBody::new(
                                "unknown_module",
                                "service unavailable",
                            ))
                            .unwrap(),
                        )
                        .await;
                        continue;
                    }
                    json!({"op":"route.open","route_channel":ROUTE,"route_epoch":1})
                }
                "route.open"
                    if body["target"]["module_id"] == "callosum"
                        && samples.deliveries.is_some() =>
                {
                    json!({"op":"route.open","route_channel":DELIVERY_ROUTE,"route_epoch":1})
                }
                "route.open"
                    if body["target"]["module_id"] == "callosum" && samples.register.is_some() =>
                {
                    json!({"op":"route.open","route_channel":DELIVERY_ROUTE,"route_epoch":1})
                }
                REGISTER if samples.register == Some(Register::Declined) || typed => {
                    calls.lock().unwrap().push(Request {
                        channel: frame.header.channel,
                        bytes: frame.body.to_vec(),
                        body: body.clone(),
                    });
                    let refusal = if std::mem::take(&mut typed) {
                        json!({"code":"fed_operator_typed_confirmation_required",
                            "message":"type confirmation",
                            "detail":{"confirm":"setup-token", "summary":TYPED}})
                    } else {
                        json!({"code":"fed_operator_confirmation_refused",
                            "message":"You declined. Nothing was sent.",
                            "detail":{"reason":"declined"}})
                    };
                    answer(&mut writer, &frame, FrameType::Error, corr, refusal).await;
                    continue;
                }
                REGISTER if samples.register == Some(Register::Asks) => {
                    calls.lock().unwrap().push(Request {
                        channel: frame.header.channel,
                        bytes: frame.body.to_vec(),
                        body,
                    });
                    continue;
                }
                KEY_STATUS | REGISTER if samples.register.is_some() => {
                    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
                    use sha2::{Digest as _, Sha256};
                    if op == REGISTER {
                        let key = body["params"]["public_key_b64url"].as_str().unwrap();
                        let key = URL_SAFE_NO_PAD.decode(key).unwrap();
                        registered = Some(hex::encode(Sha256::digest(key)));
                    }
                    match &registered {
                        Some(key) => json!({"registered":true, "registered_at_ms":100,
                            "fingerprint":key}),
                        None => json!({"registered":false}),
                    }
                }
                "callosum.fleet_record_status" if samples.deliveries.is_some() => {
                    assert_eq!(frame.header.channel, DELIVERY_ROUTE);
                    let snapshot = samples.deliveries.as_ref().unwrap();
                    for asked in body["params"]["records"].as_array().unwrap() {
                        assert!(snapshot["records"].as_array().unwrap().iter().any(|sent| {
                            asked["id"] == sent["id"] && asked["digest"] == sent["digest"]
                        }));
                    }
                    snapshot.clone()
                }
                PUBLISH => match &samples.zone {
                    Some((plan, published))
                        if body["params"]["record_b64url"] == plan["record_b64url"] =>
                    {
                        published.clone()
                    }
                    _ => samples.published.clone(),
                },
                FLEET_COMPUTERS => {
                    assert_eq!(frame.header.channel, DELIVERY_ROUTE);
                    assert_eq!(body["params"], json!({}));
                    samples.fleet_computers.clone().unwrap_or(Value::Null)
                }
                "config.fleet_renew"
                    if samples.renewals.iter().any(|(request, _)| *request == body) =>
                {
                    let (_, reply) = samples
                        .renewals
                        .iter()
                        .find(|(request, _)| *request == body)
                        .unwrap();
                    reply.clone()
                }
                "config.fleet_renew" => {
                    calls.lock().unwrap().push(Request {
                        channel: frame.header.channel,
                        bytes: frame.body.to_vec(),
                        body,
                    });
                    let refusal = ErrorBody::new("unknown_control_op", "no such operation");
                    let refusal = serde_json::to_value(refusal).unwrap();
                    answer(&mut writer, &frame, FrameType::Error, corr, refusal).await;
                    continue;
                }
                // The vault is there and keeps no key.
                "route.open"
                    if body["target"]["module_id"] == "claustrum"
                        && samples.registered.is_some() =>
                {
                    json!({"op":"route.open","route_channel":VAULT_ROUTE,"route_epoch":1})
                }
                KEPT_KEY if samples.registered.is_some() => json!({"result":{"state":"none"}}),
                _ => {
                    // Refuse the sample window's unrelated reads without opening
                    // their routes. Keep all settings calls in the transcript.
                    if op.starts_with("config.") {
                        calls.lock().unwrap().push(Request {
                            channel: frame.header.channel,
                            bytes: frame.body.to_vec(),
                            body,
                        });
                    }
                    answer(
                        &mut writer,
                        &frame,
                        FrameType::Error,
                        corr,
                        serde_json::to_value(ErrorBody::new(
                            "not_served",
                            "outside the test service",
                        ))
                        .unwrap(),
                    )
                    .await;
                    continue;
                }
            };
            let held = if op == PUBLISH {
                // An otherwise valid answer to someone else's request must not settle this one.
                answer(
                    &mut writer,
                    &frame,
                    FrameType::Response,
                    corr ^ (1 << 60),
                    response.clone(),
                )
                .await;
                dispatched = true;
                true
            } else if op == FLEET_COMPUTERS {
                true
            } else if op == "config.fleet_status" {
                dispatched && samples.status_after_publish.is_none()
            } else {
                matches!(op, "config.schema" | "config.show") && pair_held.load(Ordering::SeqCst)
            };
            let index = {
                let mut calls = calls.lock().unwrap();
                let index = calls.len();
                calls.push(Request {
                    channel: frame.header.channel,
                    bytes: frame.body.to_vec(),
                    body,
                });
                index
            };
            if held {
                pending.insert(index, (frame, response));
            } else {
                answer(&mut writer, &frame, FrameType::Response, corr, response).await;
            }
        }
        drop(reader);
        drop(writer);
        match commands.recv().await {
            Some(Command::Reconnect) => {}
            None => return,
            _ => panic!("expected a reconnect after the connection closed"),
        }
    }
}
