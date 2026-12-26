use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::{mpsc, oneshot},
    task::{JoinHandle, JoinSet},
    time::timeout,
};

use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{handshake::derive_accept_key, protocol::Role},
};

pub(super) const LIMIT: Duration = Duration::from_secs(8);

/// Each received request remains recorded until the test takes it. The test
/// controls when its reply is sent, or drops it to close the connection.
pub(super) struct Rendezvous {
    pub(super) url: String,
    requests: mpsc::UnboundedReceiver<Request>,
    controls: mpsc::UnboundedReceiver<Control>,
    /// The body of the "too old" answer (HTTP 426) that every control
    /// connection gets, while there is one.
    pub(super) too_old: Arc<Mutex<Option<Value>>>,
    task: JoinHandle<()>,
}

pub(super) type Control = WebSocketStream<BufReader<TcpStream>>;

pub(super) struct Request {
    pub(super) body: Value,
    /// It asks for the certificate of the account's signing key.
    pub(super) asks_for_certificate: bool,
    method: String,
    path: String,
    reply: oneshot::Sender<Reply>,
}

struct Reply {
    code: u16,
    retry: u64,
    body: Value,
}

impl Rendezvous {
    pub(super) async fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (incoming, requests) = mpsc::unbounded_channel();
        let (upgrades, controls) = mpsc::unbounded_channel();
        let too_old = Arc::new(Mutex::new(None));
        let refusal = too_old.clone();
        let task = tokio::spawn(async move {
            let mut connections = JoinSet::new();
            loop {
                tokio::select! {
                    result = listener.accept() => {
                        let (socket, _) = result.unwrap();
                        connections.spawn(handle(
                            socket,
                            incoming.clone(),
                            upgrades.clone(),
                            refusal.clone(),
                        ));
                    }
                    Some(result) = connections.join_next() => result.unwrap(),
                }
            }
        });
        Self {
            url,
            requests,
            controls,
            too_old,
            task,
        }
    }

    pub(super) async fn control(&mut self) -> Control {
        timeout(LIMIT, self.controls.recv())
            .await
            .expect("no control WebSocket")
            .expect("fake rendezvous is running")
    }

    pub(super) async fn quiet_control(&mut self, delay: Duration) {
        assert!(
            timeout(delay, self.controls.recv()).await.is_err(),
            "unexpected control WebSocket"
        );
    }

    pub(super) async fn next(&mut self, method: &str, path: &str) -> Request {
        let request = timeout(LIMIT, self.requests.recv())
            .await
            .unwrap_or_else(|_| panic!("no request for {method} {path}"))
            .expect("fake rendezvous is running");
        assert_eq!(
            (request.method.as_str(), request.path.as_str()),
            (method, path)
        );
        request
    }

    pub(super) async fn quiet(&mut self, delay: Duration) {
        if let Ok(request) = timeout(delay, self.requests.recv()).await {
            let request = request.expect("fake rendezvous is running");
            panic!("unexpected request: {} {}", request.method, request.path);
        }
    }
}

impl Drop for Rendezvous {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Request {
    pub(super) fn reply(self, code: u16, retry: u64, body: Value) {
        assert!(self.reply.send(Reply { code, retry, body }).is_ok());
    }
}

async fn handle(
    socket: TcpStream,
    incoming: mpsc::UnboundedSender<Request>,
    controls: mpsc::UnboundedSender<Control>,
    too_old: Arc<Mutex<Option<Value>>>,
) {
    let mut socket = BufReader::new(socket);
    let mut line = String::new();
    if socket.read_line(&mut line).await.unwrap() == 0 {
        return;
    }
    let mut start = line.split_whitespace();
    let method = start.next().unwrap().to_owned();
    let path = start.next().unwrap().to_owned();
    let mut length = 0;
    let (mut websocket_key, mut websocket_protocol) = (None, None);
    let mut asks_for_certificate = false;
    loop {
        line.clear();
        assert_ne!(socket.read_line(&mut line).await.unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        let (name, value) = line.split_once(':').unwrap();
        if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().unwrap();
        }
        if name.eq_ignore_ascii_case("ck-account-key") {
            assert_eq!(value.trim(), "1");
            asks_for_certificate = true;
        }
        if name.eq_ignore_ascii_case("sec-websocket-key") {
            websocket_key = Some(derive_accept_key(value.trim().as_bytes()));
        } else if name.eq_ignore_ascii_case("sec-websocket-protocol") {
            websocket_protocol = Some(value.trim().to_owned());
        }
    }
    if let Some(key) = websocket_key {
        assert_eq!((method.as_str(), path.as_str()), ("GET", "/v1/ws"));
        assert_eq!(websocket_protocol.as_deref(), Some("rdv-v1"));
        let refusal = too_old.lock().unwrap().clone();
        if let Some(body) = refusal {
            respond(&mut socket, 426, 0, &body).await;
            return;
        }
        let response = format!(
            "HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: {key}\r\nSec-WebSocket-Protocol: rdv-v1\r\n\r\n"
        );
        if socket.write_all(response.as_bytes()).await.is_ok() {
            let _ =
                controls.send(WebSocketStream::from_raw_socket(socket, Role::Server, None).await);
        }
        return;
    }
    let mut bytes = vec![0; length];
    socket.read_exact(&mut bytes).await.unwrap();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    let (reply, response) = oneshot::channel();
    if incoming
        .send(Request {
            method,
            path,
            body,
            asks_for_certificate,
            reply,
        })
        .is_err()
    {
        return;
    }
    if let Ok(Reply { code, retry, body }) = response.await {
        respond(&mut socket, code, retry, &body).await;
    }
    let _ = socket.shutdown().await;
}

async fn respond(socket: &mut BufReader<TcpStream>, code: u16, retry: u64, body: &Value) {
    let body = body.to_string();
    let len = body.len();
    let response = format!(
        "HTTP/1.1 {code} Test\r\nContent-Type: application/json\r\nRetry-After: {retry}\r\nConnection: close\r\nContent-Length: {len}\r\n\r\n{body}"
    );
    let _ = socket.write_all(response.as_bytes()).await;
    let _ = socket.shutdown().await;
}
