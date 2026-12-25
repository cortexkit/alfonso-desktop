use std::{
    ffi::{OsStr, OsString},
    io::{BufReader, BufWriter, Read},
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, OnceLock, mpsc},
    thread,
    time::{Duration, Instant},
};

use alfonso_core::{
    panes::page_view::{WAYLAND, helper_link},
    wire::page::Bundle,
};
use raw_window_handle::{RawWindowHandle, WindowHandle};

use crate::protocol::{self, Command as Request, Event, MeasurementReport, Rect};

const HELPER: &str = "alfonso-desktop-page-view";
const STARTUP: Duration = Duration::from_secs(20);
const CLOSE: Duration = Duration::from_millis(500);

fn page_view_helper_path() -> Result<PathBuf, String> {
    match alfonso_own_files::installed("Helpers", HELPER) {
        Some(path) if path.is_file() => Ok(path),
        Some(path) => Err(format!("page view helper is missing at {}", path.display())),
        None => Err("cannot locate the page view helper: no home or data directory".into()),
    }
}

fn private_config() -> std::io::Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    builder
        .prefix("alfonso-page-view-")
        .permissions(std::fs::Permissions::from_mode(0o700));
    if let Some(path) = dirs::runtime_dir().filter(|path| path.is_absolute())
        && let Ok(config) = builder.tempdir_in(path)
    {
        return Ok(config);
    }
    builder.tempdir_in(std::fs::canonicalize(std::env::temp_dir())?)
}

fn system_plugins() -> &'static OsStr {
    static PATH: OnceLock<OsString> = OnceLock::new();
    PATH.get_or_init(|| {
        // Use the system GStreamer's pkg-config metadata, not the caller's
        // PATH or PKG_CONFIG_PATH. Installations without development metadata
        // fall back to the system lib directories on supported Linux builds.
        if let Some(path) = Command::new("/usr/bin/pkg-config")
            .env_clear()
            .args(["--variable=pluginsdir", "gstreamer-1.0"])
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .map(|path| PathBuf::from(path.trim()))
            .filter(|path| path.is_absolute() && path.is_dir())
            .and_then(|path| std::env::join_paths([path]).ok())
        {
            return path;
        }
        let multiarch = match std::env::consts::ARCH {
            "aarch64" => "/usr/lib/aarch64-linux-gnu/gstreamer-1.0",
            _ => "/usr/lib/x86_64-linux-gnu/gstreamer-1.0",
        };
        std::env::join_paths([
            multiarch,
            "/usr/lib64/gstreamer-1.0",
            "/usr/lib/gstreamer-1.0",
        ])
        .expect("fixed system plugin paths have no separator")
    })
}

fn helper_command(
    path: &Path,
    vars: impl IntoIterator<Item = (OsString, OsString)>,
    config: &Path,
    plugins: &OsStr,
) -> Command {
    let mut command = Command::new(path);
    command
        .env_clear()
        .envs(vars.into_iter().filter(|(key, _)| {
            let key = key.as_encoded_bytes();
            matches!(
                key,
                b"HOME"
                    | b"USER"
                    | b"LOGNAME"
                    | b"PATH"
                    | b"LANG"
                    | b"TZ"
                    | b"DISPLAY"
                    | b"XAUTHORITY"
                    | b"WAYLAND_DISPLAY"
                    | b"XDG_RUNTIME_DIR"
                    | b"XDG_DATA_HOME"
                    | b"XDG_STATE_HOME"
                    | b"XDG_CACHE_HOME"
                    | b"DBUS_SESSION_BUS_ADDRESS"
                    | b"RUNE_LINUX_FRAME"
            ) || key.starts_with(b"LC_")
        }))
        // GTK reads GTK_MODULES and separately reads the settings.ini under
        // XDG_CONFIG_HOME. Leave XDG_DATA_HOME and XDG_CACHE_HOME alone: the
        // view has an ephemeral WebKit profile but caches its content filter.
        // https://docs.gtk.org/gtk3/running.html
        // https://docs.gtk.org/gtk3/class.Settings.html
        .env("GTK_MODULES", "")
        .env("XDG_CONFIG_HOME", config)
        // Setting the system list replaces GStreamer's default list, which
        // includes the user's data directory. No extra search path or old
        // cache should reintroduce a user plugin. env_clear also removes the
        // higher-priority _1_0 overrides.
        // https://gstreamer.freedesktop.org/documentation/gstreamer/running.html
        // https://gstreamer.freedesktop.org/documentation/gstreamer/gstregistry.html
        .env("GST_PLUGIN_SYSTEM_PATH", plugins)
        .env("GST_PLUGIN_PATH", "")
        .env("GST_REGISTRY", config.join("gst-registry.bin"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    command
}

type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct State {
    ready: bool,
    failure: Option<String>,
    keyboard_return: bool,
    link: Option<String>,
    report: Option<MeasurementReport>,
    wake: Option<Wake>,
}

impl State {
    fn update(state: &Mutex<Self>, change: impl FnOnce(&mut Self) -> bool) {
        let wake = {
            let mut state = state.lock().expect("page view state");
            if change(&mut state) {
                state.wake.clone()
            } else {
                None
            }
        };
        if let Some(wake) = wake {
            wake();
        }
    }

    fn fail(state: &Mutex<Self>, reason: String) {
        Self::update(state, |state| {
            state.failure = Some(reason);
            state.link = None;
            state.report = None;
            true
        });
    }
}

enum Outgoing {
    Page(u32, Rect, Arc<Bundle>),
    Request(Request),
}

#[cfg_attr(test, derive(Debug, Eq, PartialEq))]
enum Monitor {
    Ready,
    Failed(String),
    Close,
}

/// A pipe to the native page. The app does not load the rendering engine.
pub struct NativeView {
    commands: mpsc::SyncSender<Outgoing>,
    monitor: mpsc::Sender<Monitor>,
    state: Arc<Mutex<State>>,
}

fn xid(window: WindowHandle<'_>) -> Result<u32, String> {
    match window.as_raw() {
        RawWindowHandle::Xlib(x) => u32::try_from(x.window).map_err(|error| error.to_string()),
        RawWindowHandle::Xcb(x) => Ok(x.window.get()),
        RawWindowHandle::Wayland(_) => Err(WAYLAND.into()),
        _ => Err("The page view requires an X11 window.".into()),
    }
}

pub fn make_child(
    bundle: &Arc<Bundle>,
    window: WindowHandle<'_>,
    bounds: Rect,
) -> Result<NativeView, String> {
    NativeView::start(Outgoing::Page(xid(window)?, bounds, bundle.clone()))
}

impl NativeView {
    fn start(first: Outgoing) -> Result<Self, String> {
        let path = page_view_helper_path()?;
        let (commands, requests) = mpsc::sync_channel(64);
        let (monitor, signals) = mpsc::channel();
        let state = Arc::new(Mutex::new(State::default()));
        let helper_state = state.clone();
        let helper_monitor = monitor.clone();
        thread::spawn(move || {
            // Hold the empty config directory until the child has been reaped.
            let config = match private_config() {
                Ok(config) => config,
                Err(error) => {
                    State::fail(
                        &helper_state,
                        format!("cannot set up the page view helper: {error}"),
                    );
                    return;
                }
            };
            match helper_command(&path, std::env::vars_os(), config.path(), system_plugins())
                .spawn()
            {
                Ok(child) => supervise(
                    child,
                    first,
                    requests,
                    signals,
                    helper_monitor,
                    helper_state,
                ),
                Err(error) => State::fail(
                    &helper_state,
                    format!("cannot start {}: {error}", path.display()),
                ),
            }
        });
        Ok(Self {
            commands,
            monitor,
            state,
        })
    }

    fn send(&self, command: Request) -> Result<(), String> {
        self.commands
            .try_send(Outgoing::Request(command))
            .map_err(|error| format!("cannot send to the page view helper: {error}"))
    }

    pub fn poll_ready(&mut self) -> Result<bool, String> {
        let state = self.state.lock().expect("page view state");
        state.failure.clone().map_or(Ok(state.ready), Err)
    }

    pub fn failure(&self) -> Option<String> {
        self.state.lock().expect("page view state").failure.clone()
    }

    pub fn place(&self, bounds: Rect) -> Result<(), String> {
        self.send(Request::SetBounds(bounds))
    }

    pub fn set_visible(&self, visible: bool) -> Result<(), String> {
        self.send(Request::SetVisible(visible))
    }

    pub fn return_keyboard(&self) {
        let _ = self.send(Request::ReturnKeyboard);
    }

    pub fn set_keyboard_waker(&self, wake: impl Fn() + Send + Sync + 'static) {
        let wake: Wake = Arc::new(wake);
        self.state.lock().expect("page view state").wake = Some(wake.clone());
        // The helper may already have answered before the waker was installed.
        wake();
    }

    pub fn take_keyboard_return(&self) -> bool {
        std::mem::take(&mut self.state.lock().expect("page view state").keyboard_return)
    }

    pub fn take_link(&self) -> Option<String> {
        self.state.lock().expect("page view state").link.take()
    }
}

impl Drop for NativeView {
    fn drop(&mut self) {
        let _ = self.send(Request::Close);
        let _ = self.monitor.send(Monitor::Close);
    }
}

fn supervise(
    mut child: Child,
    first: Outgoing,
    requests: mpsc::Receiver<Outgoing>,
    signals: mpsc::Receiver<Monitor>,
    monitor: mpsc::Sender<Monitor>,
    state: Arc<Mutex<State>>,
) {
    let measuring =
        cfg!(feature = "measure") && matches!(first, Outgoing::Request(Request::Measure { .. }));
    let pipe = child.stdin.take().expect("helper stdin is piped");
    let write_monitor = monitor.clone();
    thread::spawn(move || {
        let mut pipe = BufWriter::new(pipe);
        for request in std::iter::once(first).chain(requests) {
            let close = matches!(request, Outgoing::Request(Request::Close));
            let sent = match request {
                Outgoing::Page(parent, bounds, bundle) => {
                    protocol::send_page(&mut pipe, parent, bounds, &bundle)
                }
                Outgoing::Request(request) => protocol::send(&mut pipe, &request),
            };
            if let Err(error) = sent {
                let _ = write_monitor.send(Monitor::Failed(error.to_string()));
                break;
            }
            if close {
                break;
            }
        }
    });
    let pipe = child.stdout.take().expect("helper stdout is piped");
    let read_state = state.clone();
    thread::spawn(move || read_events(BufReader::new(pipe), &monitor, &read_state, measuring));
    let startup_deadline = Instant::now() + STARTUP;
    let mut ready = false;
    let failure = loop {
        match signals.recv_timeout(Duration::from_millis(100)) {
            Ok(Monitor::Ready) => ready = true,
            Ok(Monitor::Failed(reason)) => break Some(reason),
            Ok(Monitor::Close) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                let deadline = Instant::now() + CLOSE;
                while Instant::now() < deadline {
                    if matches!(child.try_wait(), Ok(Some(_))) {
                        return;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                break None;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // A renderer's subprocess may still hold stdout open after
                // the helper exits, so EOF alone cannot report every death.
                match child.try_wait() {
                    Ok(Some(status)) => break Some(format!("page view helper exited: {status}")),
                    Err(error) => break Some(format!("cannot check page view helper: {error}")),
                    Ok(None) if !ready && Instant::now() >= startup_deadline => {
                        break Some("page view helper did not become ready".into());
                    }
                    Ok(None) => {}
                }
            }
        }
    };
    if let Some(reason) = failure {
        State::fail(&state, reason);
    }
    // Keep ownership of the exact child. A stale PID or another running copy
    // of the helper must not become a target when the reader closes.
    let _ = child.kill();
    let _ = child.wait();
}

fn read_events(
    mut pipe: impl Read,
    monitor: &mpsc::Sender<Monitor>,
    state: &Mutex<State>,
    measuring: bool,
) {
    let mut ready = false;
    let mut warned_link = false;
    let mut reported = false;
    let failure = loop {
        match protocol::receive(&mut pipe) {
            Ok(Some(Event::Ready)) if !ready => {
                ready = true;
                let _ = monitor.send(Monitor::Ready);
                State::update(state, |state| {
                    state.ready = true;
                    true
                });
            }
            Ok(Some(Event::OpenLink(raw))) if !measuring => match helper_link(&raw) {
                Some(url) if ready => State::update(state, |state| {
                    // A blocked or busy window must not accumulate link requests.
                    if state.link.is_some() || state.failure.is_some() {
                        return false;
                    }
                    state.link = Some(url);
                    true
                }),
                None if !warned_link => {
                    warned_link = true;
                    alfonso_core::log_line!("page view helper requested an invalid or local link");
                }
                _ => {}
            },
            Ok(Some(Event::KeyboardReturn)) if ready => State::update(state, |state| {
                !std::mem::replace(&mut state.keyboard_return, true)
            }),
            Ok(Some(Event::Report(report))) if measuring && !reported => {
                if !valid_report(&report) {
                    break "invalid page view measurement report".into();
                }
                reported = true;
                State::update(state, |state| {
                    if state.failure.is_some() {
                        return false;
                    }
                    state.report = Some(report);
                    true
                });
            }
            Ok(Some(Event::Failed(reason))) => {
                break if plain_text(&reason, 2048) {
                    reason
                } else {
                    "page view helper failed".into()
                };
            }
            Ok(Some(_)) => {}
            Ok(None) => break "page view helper closed its output".into(),
            Err(error) => break error.to_string(),
        }
    };
    let _ = monitor.send(Monitor::Failed(failure));
}

fn plain_text(text: &str, max_bytes: usize) -> bool {
    !text.is_empty() && text.len() <= max_bytes && !text.chars().any(char::is_control)
}

fn valid_report(report: &MeasurementReport) -> bool {
    // The fixed probe has a small list of result rows and two listener counters.
    (0..=2).contains(&report.code)
        && report.rows.len() <= 128
        && report.rows.iter().all(|row| plain_text(row, 2048))
        && report.tcp <= 1_000_000
        && report.udp <= 1_000_000
        && plain_text(&report.verdict, 2048)
}

#[cfg(feature = "measure")]
pub struct Measurement(NativeView);

#[cfg(feature = "measure")]
pub fn measure(window: WindowHandle<'_>, bounds: Rect) -> Result<Measurement, String> {
    NativeView::start(Outgoing::Request(Request::Measure {
        parent: xid(window)?,
        bounds,
    }))
    .map(Measurement)
}

#[cfg(feature = "measure")]
impl Measurement {
    pub fn view(&self) -> &NativeView {
        &self.0
    }

    pub fn poll_ready(&mut self) -> Result<bool, String> {
        self.0.poll_ready()
    }

    pub fn poll_report(&mut self) -> Option<MeasurementReport> {
        self.0.state.lock().expect("page view state").report.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(bytes: &[u8], measuring: bool) -> (State, Vec<Monitor>) {
        let state = Mutex::new(State::default());
        let (monitor, signals) = mpsc::channel();
        read_events(bytes, &monitor, &state, measuring);
        (state.into_inner().unwrap(), signals.try_iter().collect())
    }

    fn events(events: impl IntoIterator<Item = Event>) -> Vec<u8> {
        let mut bytes = Vec::new();
        for event in events {
            protocol::send(&mut bytes, &event).unwrap();
        }
        bytes
    }

    #[test]
    fn page_view_helper_rejects_bad_frames_once_and_stops_reading() {
        let good = events([Event::Ready]);
        for (frame, reason) in [
            (&b"\x01\0\x01\0\x01"[..], "invalid page view message length"),
            (&b"\x01\0\0\0\x01{"[..], "invalid page view message JSON"),
            (
                &b"\x01\0\0\0\x09\"Unknown\""[..],
                "invalid page view message JSON",
            ),
        ] {
            let (state, signals) = feed(&[frame, &good].concat(), false);
            assert_eq!(signals, [Monitor::Failed(reason.into())], "{frame:?}");
            assert!(!state.ready);
            assert!(state.link.is_none());
        }
        let (_, signals) = feed(b"\x01\0\0\0\x07\"Cl", false);
        assert_eq!(
            signals,
            [Monitor::Failed("page view message body ended early".into())]
        );
    }

    #[test]
    fn page_view_helper_drops_non_web_and_local_links_without_closing() {
        let good = "https://example.org/help";
        for raw in [
            "file:///example",
            "https://localhost./",
            "http://printer.local/",
            "http://service/",
            "http://test.home.arpa/",
            "http://127.0.0.1/",
            "http://127.1/",
            "http://2130706433/",
            "http://192.168.1.1/",
            "http://169.254.1.1/",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[fd00::1]/",
            "https://user@example.org/",
            "https://example.org\\/",
            "https://www.example\n.org/",
            "https:///example.org/",
            &format!("https://example.org/{}", "a".repeat(4096)),
        ] {
            let bytes = events([
                Event::Ready,
                Event::OpenLink(raw.into()),
                Event::OpenLink(good.into()),
            ]);
            let (state, signals) = feed(&bytes, false);
            assert_eq!(
                state.link.as_deref(),
                Some(good),
                "unsafe link took the slot: {raw:?}"
            );
            assert_eq!(
                signals,
                [
                    Monitor::Ready,
                    Monitor::Failed("page view helper closed its output".into())
                ]
            );
        }
    }

    #[test]
    fn page_view_helper_holds_only_one_link_and_one_ready_signal() {
        let bytes = events([
            Event::OpenLink("https://example.org/not-ready".into()),
            Event::Ready,
            Event::OpenLink("https://ExAmple.org/first".into()),
            Event::Ready,
            Event::OpenLink("https://example.org/second".into()),
            Event::NavigationRefused("file:///example".into()),
            Event::KeyboardReturn,
        ]);
        let (state, signals) = feed(&bytes, false);
        assert_eq!(state.link.as_deref(), Some("https://example.org/first"));
        assert!(state.keyboard_return);
        assert_eq!(signals.len(), 2);
        assert_eq!(signals[0], Monitor::Ready);
    }

    #[test]
    fn page_view_helper_checks_probe_reports_and_never_uses_them_for_a_page() {
        let report = || MeasurementReport {
            code: 0,
            rows: vec!["same page: blocked".into()],
            tcp: 0,
            udp: 0,
            verdict: "closed".into(),
        };
        let bytes = events([
            Event::Ready,
            Event::Report(report()),
            Event::Report(MeasurementReport {
                code: 1,
                ..report()
            }),
        ]);
        assert!(feed(&bytes, false).0.report.is_none());
        assert_eq!(feed(&bytes, true).0.report.unwrap().code, 0);

        for bad in [
            MeasurementReport {
                code: 255,
                ..report()
            },
            MeasurementReport {
                rows: vec!["row".into(); 129],
                ..report()
            },
            MeasurementReport {
                tcp: usize::MAX,
                ..report()
            },
            MeasurementReport {
                udp: usize::MAX,
                ..report()
            },
            MeasurementReport {
                verdict: "\x1bnot a printable verdict".into(),
                ..report()
            },
        ] {
            let (state, signals) = feed(&events([Event::Report(bad)]), true);
            assert!(state.report.is_none());
            assert_eq!(
                signals,
                [Monitor::Failed(
                    "invalid page view measurement report".into()
                )]
            );
        }
        let (_, signals) = feed(&events([Event::Failed("\x1bnot printable".into())]), false);
        assert_eq!(signals, [Monitor::Failed("page view helper failed".into())]);
    }

    #[test]
    fn page_view_helper_inherits_only_allowed_environment() {
        let env = [
            ("DISPLAY", ":16"),
            ("LC_TIME", "C"),
            ("GTK_MODULES", "not-allowed"),
            ("GTK3_MODULES", "not-allowed"),
            ("XDG_CONFIG_HOME", "/user/config"),
            ("XDG_DATA_HOME", "/user/data"),
            ("XDG_CACHE_HOME", "/user/cache"),
            ("GST_PLUGIN_SYSTEM_PATH", "/user/plugins"),
            ("GST_PLUGIN_SYSTEM_PATH_1_0", "/user/plugins"),
            ("GST_PLUGIN_PATH", "/user/plugins"),
            ("GST_PLUGIN_PATH_1_0", "/user/plugins"),
            ("GST_REGISTRY", "/user/registry"),
            ("GST_REGISTRY_1_0", "/user/registry"),
            ("WGPU_BACKEND", "not-allowed"),
        ]
        .map(|(key, value)| (key.into(), value.into()));
        let output = helper_command(
            Path::new("/usr/bin/env"),
            env,
            Path::new("/private/config"),
            OsStr::new("/system/plugins"),
        )
        .output()
        .unwrap();
        assert!(output.status.success());
        let contents = String::from_utf8(output.stdout).unwrap();
        let mut lines: Vec<_> = contents.lines().collect();
        lines.sort_unstable();
        assert_eq!(
            lines,
            [
                "DISPLAY=:16",
                "GST_PLUGIN_PATH=",
                "GST_PLUGIN_SYSTEM_PATH=/system/plugins",
                "GST_REGISTRY=/private/config/gst-registry.bin",
                "GTK_MODULES=",
                "LC_TIME=C",
                "XDG_CACHE_HOME=/user/cache",
                "XDG_CONFIG_HOME=/private/config",
                "XDG_DATA_HOME=/user/data",
            ]
        );
    }
}

#[cfg(test)]
#[path = "startup_test.rs"]
mod startup_test;
