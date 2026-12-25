//! Runs only the crate's own test pages. The caller cannot supply a page or a script.

use std::{
    io::{Read as _, Write as _},
    net::{TcpListener, UdpSocket},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use alfonso_core::wire::page::{Bundle, Network};
use tokio::sync::mpsc;
use wry::raw_window_handle::WindowHandle;

use super::{NativeView, Rect, make_child};

#[path = "measure/tls.rs"]
mod tls;
pub use tls::measure_tls;

const PAGE: &str = include_str!("../examples/probe/index.html");
const WAIT: Duration = Duration::from_secs(90);
const INTERVAL: Duration = Duration::from_millis(500);
const TITLE: &str = "document.title";
const ROWS: &str = "JSON.stringify([...document.querySelectorAll('#results tr')]\
                    .map(r => [...r.cells].map(c => c.innerText).join(' | ')))";

#[derive(Default)]
struct Reached {
    tcp: AtomicUsize,
    udp: AtomicUsize,
}

/// The built-in test page and its measurement. The host places and shows it
/// through the same limited handle it uses for a reader page.
pub struct Measurement {
    view: NativeView,
    reached: Arc<Reached>,
    started: Instant,
    next_title: Instant,
    pending: Pending,
}

enum Pending {
    Title(mpsc::UnboundedReceiver<String>, Instant),
    Rows(mpsc::UnboundedReceiver<String>, Instant, Option<String>),
    Idle,
    Done,
}

#[cfg(target_os = "linux")]
pub use alfonso_page_view_client::protocol::MeasurementReport;

/// The built-in page's verdict and the independent counts from its listener.
#[cfg(not(target_os = "linux"))]
pub struct MeasurementReport {
    /// The program's exit status: 0 closed, 1 open, 2 no verdict.
    pub code: i32,
    /// One line per result row in the fixed probe page, when it answered.
    pub rows: Vec<String>,
    /// TCP connections received by the probe listener.
    pub tcp: usize,
    /// UDP datagrams received by the probe listener.
    pub udp: usize,
    /// A sentence explaining the verdict.
    pub verdict: String,
}

#[cfg(not(target_os = "linux"))]
impl MeasurementReport {
    /// Prints each probe row and the network listener totals.
    pub fn print(&self) {
        for row in &self.rows {
            println!("  {row}");
        }
        println!(
            "probe: reached the listener: {} TCP connections, {} UDP datagrams",
            self.tcp, self.udp
        );
        println!("probe: {}", self.verdict);
    }
}

/// Embeds the crate's built-in test page at `bounds`. The caller supplies no
/// document and polls for a report from its UI loop. Use only in a dedicated
/// probe process: its listeners run until that process exits.
pub fn measure(window: WindowHandle<'_>, bounds: Rect) -> Result<Measurement, String> {
    let (port, reached) = listen()?;
    let mut hosts = vec!["127.0.0.1".into(), "localhost".into(), "[::1]".into()];
    hosts.extend(own_address());
    // The Linux renderer uses stdout for its binary replies to the app.
    #[cfg(target_os = "linux")]
    eprintln!("probe: listening on port {port} at {}", hosts.join(", "));
    #[cfg(not(target_os = "linux"))]
    println!("probe: listening on port {port} at {}", hosts.join(", "));
    let page = PAGE.replace("__PORT__", &port.to_string()).replace(
        "__HOSTS__",
        &serde_json::to_string(&hosts).expect("hosts as JSON"),
    );
    let bundle = Arc::new(Bundle::from_files(
        "index.html",
        Network::Yes,
        [("index.html".into(), "text/html".into(), page.into_bytes())],
    ));
    let (links, _) = mpsc::unbounded_channel();
    let view = make_child(&bundle, links, window, bounds)?;
    let started = Instant::now();
    Ok(Measurement {
        view,
        reached,
        started,
        next_title: started + INTERVAL,
        pending: Pending::Idle,
    })
}

impl Measurement {
    /// The same limited window controls as an ordinary reader page.
    pub fn view(&self) -> &NativeView {
        &self.view
    }

    /// Advances preparation of the built-in page, as for a reader page.
    pub fn poll_ready(&mut self) -> Result<bool, String> {
        self.view.poll_ready()
    }

    /// Takes the finished report, if any. After returning one, this returns None.
    pub fn poll_report(&mut self) -> Option<MeasurementReport> {
        if matches!(self.pending, Pending::Done) {
            return None;
        }
        let now = Instant::now();
        match self.poll_ready() {
            Err(reason) => return Some(self.report(Vec::new(), 2, reason)),
            Ok(false) if now.duration_since(self.started) >= WAIT => {
                return Some(self.report(Vec::new(), 2, "the load rules never answered".into()));
            }
            Ok(false) => return None,
            Ok(true) => {}
        }
        let pending = std::mem::replace(&mut self.pending, Pending::Idle);
        match pending {
            Pending::Idle if now >= self.next_title => {
                self.pending = Pending::Title(self.evaluate(TITLE), now);
            }
            Pending::Title(mut reply, started) => {
                let title = match reply.try_recv() {
                    Ok(json) => serde_json::from_str::<String>(&json).ok(),
                    Err(mpsc::error::TryRecvError::Empty)
                        if now - started < Duration::from_secs(2) =>
                    {
                        self.pending = Pending::Title(reply, started);
                        return None;
                    }
                    Err(_) => None,
                };
                let verdict = title.filter(|title| {
                    ["Closed", "OPEN", "Unknown", "Probe failed"]
                        .iter()
                        .any(|start| title.starts_with(start))
                });
                if verdict.is_some() || now - self.started >= WAIT {
                    self.pending = Pending::Rows(self.evaluate(ROWS), now, verdict);
                } else {
                    self.next_title = now + INTERVAL;
                }
            }
            Pending::Rows(mut reply, started, verdict) => {
                let rows = match reply.try_recv() {
                    Ok(json) => serde_json::from_str::<String>(&json)
                        .ok()
                        .and_then(|text| serde_json::from_str(&text).ok())
                        .unwrap_or_default(),
                    Err(mpsc::error::TryRecvError::Empty)
                        if now - started < Duration::from_secs(2) =>
                    {
                        self.pending = Pending::Rows(reply, started, verdict);
                        return None;
                    }
                    Err(_) => Vec::new(),
                };
                let (code, why) = match verdict {
                    None => (2, "the page gave no verdict in 90 s".into()),
                    Some(title)
                        if title.starts_with("Closed")
                            && self.reached.tcp.load(Ordering::SeqCst) == 0
                            && self.reached.udp.load(Ordering::SeqCst) == 0 =>
                    {
                        (0, format!("closed. The page says: {title}"))
                    }
                    Some(title) => (1, format!("something got through. The page says: {title}")),
                };
                return Some(self.report(rows, code, why));
            }
            _ => {}
        }
        None
    }

    fn report(&mut self, rows: Vec<String>, code: i32, verdict: String) -> MeasurementReport {
        self.pending = Pending::Done;
        MeasurementReport {
            code,
            rows,
            verdict,
            tcp: self.reached.tcp.load(Ordering::SeqCst),
            udp: self.reached.udp.load(Ordering::SeqCst),
        }
    }

    fn evaluate(&self, script: &'static str) -> mpsc::UnboundedReceiver<String> {
        let (tx, rx) = mpsc::unbounded_channel();
        let _ = self
            .view
            .child
            .webview()
            .evaluate_script_with_callback(script, move |result| {
                let _ = tx.send(result);
            });
        rx
    }
}

fn listen() -> Result<(u16, Arc<Reached>), String> {
    let reached = Arc::new(Reached::default());
    let tcp = TcpListener::bind(("0.0.0.0", 0)).map_err(|error| error.to_string())?;
    let port = tcp.local_addr().map_err(|error| error.to_string())?.port();
    let serve = |listener: TcpListener, reached: Arc<Reached>| {
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                reached.tcp.fetch_add(1, Ordering::SeqCst);
                let mut request = [0u8; 1024];
                let _ = stream.read(&mut request);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\nok");
            }
        });
    };
    serve(tcp, reached.clone());
    if let Ok(loopback6) = TcpListener::bind(("::1", port)) {
        serve(loopback6, reached.clone());
    }
    if let Ok(udp) = UdpSocket::bind(("0.0.0.0", port)) {
        let reached = reached.clone();
        std::thread::spawn(move || {
            let mut datagram = [0u8; 2048];
            while udp.recv_from(&mut datagram).is_ok() {
                reached.udp.fetch_add(1, Ordering::SeqCst);
            }
        });
    }
    Ok((port, reached))
}

fn own_address() -> Option<String> {
    let socket = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    socket.connect(("192.0.2.1", 9)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then(|| ip.to_string())
}
