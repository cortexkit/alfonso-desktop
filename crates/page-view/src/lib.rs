//! An agent's HTML page in the system's own web view, as the iPhone app shows
//! it: WKWebView on macOS, WebKitGTK on Linux and WebView2 on Windows, through
//! wry, as a native child of the app's window. What differs between the
//! systems lives in each one's engine module. The app draws around the view
//! this makes; it is a crate of its own so the measurement ([`measure`],
//! behind the `measure` feature) opens the very same view.
//!
//! The page and every file it may load arrive whole and checked before the
//! view is made ([`alfonso_core::wire::page`]). The view gets them only
//! through the app's own scheme, whose handler looks a path up in those files
//! and nothing else, so nothing the page does reaches the daemon or the
//! computer's folders. Each page gets a fresh view and a data store that keeps
//! nothing.
//!
//! What the page may do, as on the phone:
//! - **Scripts** run only when its agent may use the network or that isn't
//!   known ([`Bundle::scripts`]).
//! - **WebRTC, the camera and the microphone** are off. A script that runs
//!   before the page's own takes them away in every frame ([`NO_WEBRTC`]), and
//!   each engine also turns them off its own way: Lockdown Mode on macOS,
//!   WebKitGTK's WebRTC and media stream settings on Linux, and on Windows
//!   WebRTC held to proxied traffic and every permission a page asks for
//!   refused.
//! - **Loads:** a page whose agent has no network loads only its own files;
//!   one with network loads nothing from this computer or the local network
//!   ([`LOCAL`]), which its scripts could otherwise reach. A name that
//!   resolves to such an address is not caught.
//! - **Navigation** stays among the page's own files. A link to a web address
//!   opens nothing by itself: it goes to the caller, which asks the person
//!   before the browser opens it. New windows and downloads are refused.
//!
//! [`make_child`] makes the view with no address and installs the load rules
//! before it loads the page's entry; the caller polls for the result before
//! showing the native view.

use std::borrow::Cow;

use alfonso_core::wire::page::Bundle;
use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use wry::http::{Request, Response, header};

#[cfg(target_os = "macos")]
mod guard;
mod keyboard;

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod engine;
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod engine;
#[cfg(windows)]
#[path = "windows.rs"]
mod engine;
mod native;

#[cfg(all(feature = "measure", target_os = "linux"))]
pub use native::measure_keyboard;
#[cfg(feature = "measure")]
pub use native::measure_tls;
#[cfg(feature = "measure")]
/// Runs the built-in measurement and exposes its report, never an arbitrary document.
pub use native::{Measurement, MeasurementReport, measure};

/// The limited handle to a page attached directly to a native window.
pub use native::NativeView;
/// A native view's rectangle in its host window's logical coordinates.
pub use native::Rect;
/// Embeds a page directly in a native window.
pub use native::make_child;
/// Turns the native engine's event loop where it is separate from the app's.
pub use native::pump_native_events;
#[cfg(target_os = "linux")]
pub use native::run_helper;
/// A borrowed native parent window, kept valid by its caller.
pub use wry::raw_window_handle::WindowHandle;

/// What the engine needs kept as long as the view lives, such as macOS's UI
/// delegate, which the web view holds only weakly.
pub use engine::Keep;

/// The scheme the page's files are served under, and its one host. WebView2
/// reaches a custom scheme only as an https address under the scheme's name,
/// so on Windows the host is `localhost`, which never resolves beyond this
/// computer, and the page lives at `https://alfonso-page.localhost/`.
const SCHEME: &str = "alfonso-page";
const HOST: &str = if cfg!(windows) { "localhost" } else { "page" };

/// What a path keeps percent-encoded in the page's address.
const PATH: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}');

/// Run before any script of the page, in every frame: takes WebRTC and the
/// camera and microphone away, so neither is reachable even where the engine
/// has them. It removes every interface whose name starts with `RTC` or
/// `webkitRTC`, not a fixed list: the engines define different sets, and a
/// list missed `RTCRtpSender` on macOS.
const NO_WEBRTC: &str = r#"(() => {
  for (const name of Object.getOwnPropertyNames(window)) {
    if (!/^(webkit)?RTC/.test(name)) continue;
    try { delete window[name]; } catch (_) {}
    try { Object.defineProperty(window, name, { value: undefined, configurable: false }); } catch (_) {}
  }
  try { Object.defineProperty(navigator, "mediaDevices", { value: undefined, configurable: false }); } catch (_) {}
})();"#;

/// Where the page's files are, as the view addresses them.
fn base() -> String {
    if cfg!(windows) {
        format!("https://{SCHEME}.{HOST}/")
    } else {
        format!("{SCHEME}://{HOST}/")
    }
}

/// The address of the page's file `path`.
pub fn address(path: &str) -> String {
    format!("{}{}", base(), utf8_percent_encode(path, PATH))
}

/// What the scheme handler answers `request` with: the bundle's file at the
/// request's path, or an empty 404 for anything the bundle doesn't hold. A
/// request for a range of the file gets that range alone, as a 206. A video
/// player reads its file in many small ranges (WKWebView asked for hundreds,
/// most of 8 bytes, for one 1 MB clip), so answering each with the whole
/// file would copy all of it again for every one.
fn respond(bundle: &Bundle, request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let response = match bundle.serve(request.uri().path()) {
        Some(file) => {
            let whole = file.bytes.len();
            let asked = request
                .headers()
                .get(header::RANGE)
                .and_then(|value| value.to_str().ok());
            let builder = Response::builder()
                .header(header::CONTENT_TYPE, file.mime.as_str())
                .header(header::ACCEPT_RANGES, "bytes")
                .header("X-Content-Type-Options", "nosniff");
            match asked.map(|asked| range(asked, whole)) {
                None | Some(Range::Whole) => {
                    builder.status(200).body(Cow::Owned(file.bytes.to_vec()))
                }
                Some(Range::Part(start, end)) => builder
                    .status(206)
                    .header(
                        header::CONTENT_RANGE,
                        format!("bytes {start}-{end}/{whole}"),
                    )
                    .body(Cow::Owned(file.bytes[start..=end].to_vec())),
                Some(Range::Outside) => builder
                    .status(416)
                    .header(header::CONTENT_RANGE, format!("bytes */{whole}"))
                    .body(Cow::Borrowed(&[][..])),
            }
        }
        None => Response::builder().status(404).body(Cow::Borrowed(&[][..])),
    };
    response.unwrap_or_else(|_| Response::new(Cow::Borrowed(&[][..])))
}

/// What a `Range` header asks of a file of `whole` bytes.
#[derive(Debug, PartialEq, Eq)]
enum Range {
    /// The whole file: a header this handler doesn't read, such as several
    /// ranges at once, is answered with the whole file, as HTTP allows.
    Whole,
    /// The bytes from the first to the last, both included.
    Part(usize, usize),
    /// A range that starts past the end, or a file with no bytes.
    Outside,
}

/// Reads `asked`, a `Range` header's value of the form `bytes=a-b`,
/// `bytes=a-` or `bytes=-n`, against a file of `whole` bytes. An end past
/// the file is taken as its last byte.
fn range(asked: &str, whole: usize) -> Range {
    let Some((first, last)) = asked
        .trim()
        .strip_prefix("bytes=")
        .filter(|spec| !spec.contains(','))
        .and_then(|spec| spec.split_once('-'))
    else {
        return Range::Whole;
    };
    let (first, last) = (first.trim(), last.trim());
    let number = |text: &str| text.parse::<usize>().ok();
    let (start, end) = match (first.is_empty(), last.is_empty()) {
        // The last n bytes.
        (true, false) => match number(last) {
            Some(0) => return Range::Outside,
            Some(n) => (whole.saturating_sub(n), whole.saturating_sub(1)),
            None => return Range::Whole,
        },
        (false, true) => match number(first) {
            Some(start) => (start, whole.saturating_sub(1)),
            None => return Range::Whole,
        },
        (false, false) => match (number(first), number(last)) {
            (Some(start), Some(end)) if start <= end => (start, end.min(whole.saturating_sub(1))),
            _ => return Range::Whole,
        },
        (true, true) => return Range::Whole,
    };
    if whole == 0 || start >= whole {
        Range::Outside
    } else {
        Range::Part(start, end)
    }
}

/// Whether the view may go to `url`: one of the page's own files, a frame
/// with nothing in it yet, or a frame whose document the page wrote inline
/// (`srcdoc`). The view is asked about every frame's navigation, not only the
/// page's, and a frame refused here never finishes loading. The two `about:`
/// documents fetch nothing themselves; what they load still goes through the
/// scheme and the load rules.
fn stays(url: &str) -> bool {
    url.starts_with(&base()) || url == "about:blank" || url == "about:srcdoc"
}

/// Whether `url` is a web address the person may choose to open in the
/// browser.
fn web(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// The scheme part of a WebKit content rule's `url-filter`: any scheme, then
/// any user name and password before the host.
const ANY: &str = "^[a-z][a-z0-9+.-]*://([^/@]*@)?";

/// The hosts a page with network may not load from: this computer, private,
/// link-local and shared addresses, `.local` names and IPv6 literals. The
/// engines write every IPv4 address in dotted decimal before the rules see it.
/// A final DNS root dot does not change the host. Match the complete name
/// before the port or path, not a prefix of a public name.
const LOCAL: &[&str] = &[
    "localhost\\.?[:/]",
    "[^/]*\\.localhost\\.?[:/]",
    "127\\.",
    "0\\.",
    "10\\.",
    "192\\.168\\.",
    "169\\.254\\.",
    "172\\.1[6-9]\\.",
    "172\\.2[0-9]\\.",
    "172\\.3[01]\\.",
    "100\\.6[4-9]\\.",
    "100\\.[7-9][0-9]\\.",
    "100\\.1[01][0-9]\\.",
    "100\\.12[0-7]\\.",
    "\\[",
    "[^/]*\\.local\\.?[:/]",
];

/// The content rules for a page, in the rule language WKWebView and
/// WebKitGTK share: with no network, every load but the page's own files is
/// refused; with network, loads from [`LOCAL`] hosts are. The language has
/// no alternation, so each host is its own rule.
#[cfg_attr(windows, allow(dead_code))]
fn rules(network: bool) -> String {
    let block = |filter: String| serde_json::json!({ "trigger": { "url-filter": filter }, "action": { "type": "block" } });
    let rules: Vec<serde_json::Value> = if network {
        LOCAL
            .iter()
            .map(|host| block(format!("{ANY}{host}")))
            .collect()
    } else {
        vec![
            block(".*".into()),
            serde_json::json!({
                "trigger": { "url-filter": format!("^{SCHEME}:") },
                "action": { "type": "ignore-previous-rules" },
            }),
        ]
    };
    serde_json::Value::from(rules).to_string()
}

/// Whether a load of `url` is refused, by the same policy as [`rules`], for
/// an engine that asks about each load in code rather than taking a rule
/// list (WebView2): the page's own files always load; with no network
/// nothing else does; with network, nothing from a [`LOCAL`] host does.
/// Matched without regard to case, as WebKit matches its rules.
#[cfg_attr(not(windows), allow(dead_code))]
fn refused(url: &str, network: bool) -> bool {
    static LOCALS: std::sync::OnceLock<Vec<regex::Regex>> = std::sync::OnceLock::new();
    if url.starts_with(&base()) {
        return false;
    }
    if !network {
        return true;
    }
    LOCALS
        .get_or_init(|| {
            LOCAL
                .iter()
                .map(|host| {
                    regex::Regex::new(&format!("(?i){ANY}{host}")).expect("a valid host rule")
                })
                .collect()
        })
        .iter()
        .any(|rule| rule.is_match(url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_addressed_by_its_path_under_the_scheme() {
        let base = base();
        if cfg!(windows) {
            assert_eq!(base, "https://alfonso-page.localhost/");
        } else {
            assert_eq!(base, "alfonso-page://page/");
        }
        assert_eq!(address("index.html"), format!("{base}index.html"));
        assert_eq!(
            address("img/logo mark.png"),
            format!("{base}img/logo%20mark.png")
        );
        assert!(stays(&format!("{base}notes.html")));
        assert!(!stays("alfonso-page://elsewhere/notes.html"));
        assert!(!stays("https://example.com/"));
        // A frame of the page's own making loads; no other about: address does.
        assert!(stays("about:blank") && stays("about:srcdoc"));
        assert!(!stays("about:srcdoc/x") && !stays("about:config"));
        assert!(web("HTTPS://example.com/"));
        assert!(!web("file:///etc/passwd"));
    }

    /// A video's player reads it by ranges, so a range request gets that
    /// range alone, with the file's size, and one past the end gets nothing.
    #[test]
    fn a_range_request_gets_that_range_alone() {
        let page = Bundle::video("video/mp4", (0u8..10).collect());
        let ask = |range: Option<&str>| {
            let mut request = Request::builder().uri(address("video"));
            if let Some(range) = range {
                request = request.header(header::RANGE, range);
            }
            respond(&page, &request.body(Vec::new()).unwrap())
        };
        let whole = ask(None);
        assert_eq!(whole.status(), 200);
        assert_eq!(whole.headers()[header::ACCEPT_RANGES], "bytes");
        assert_eq!(whole.body().len(), 10);

        let first_two = ask(Some("bytes=0-1"));
        assert_eq!(first_two.status(), 206);
        assert_eq!(first_two.headers()[header::CONTENT_RANGE], "bytes 0-1/10");
        assert_eq!(first_two.body().as_ref(), &[0, 1]);
        assert_eq!(first_two.headers()[header::CONTENT_TYPE], "video/mp4");

        assert_eq!(ask(Some("bytes=8-")).body().as_ref(), &[8, 9]);
        assert_eq!(ask(Some("bytes=-3")).body().as_ref(), &[7, 8, 9]);
        let past = ask(Some("bytes=5-99"));
        assert_eq!(past.headers()[header::CONTENT_RANGE], "bytes 5-9/10");
        assert_eq!(past.body().len(), 5);

        let outside = ask(Some("bytes=10-"));
        assert_eq!(outside.status(), 416);
        assert_eq!(outside.headers()[header::CONTENT_RANGE], "bytes */10");
        // Several ranges at once get the whole file.
        assert_eq!(ask(Some("bytes=0-1,4-5")).status(), 200);
    }

    #[test]
    fn a_page_without_network_loads_only_its_own_files() {
        let rules: serde_json::Value = serde_json::from_str(&rules(false)).unwrap();
        assert_eq!(rules[0]["trigger"]["url-filter"], ".*");
        assert_eq!(rules[0]["action"]["type"], "block");
        assert_eq!(rules[1]["trigger"]["url-filter"], "^alfonso-page:");
        assert_eq!(rules[1]["action"]["type"], "ignore-previous-rules");
        assert_eq!(rules.as_array().unwrap().len(), 2);
        // The same policy as WebView2 checks it, load by load.
        assert!(!refused(&address("index.html"), false));
        assert!(refused("https://example.com/", false));
        assert!(refused("http://127.0.0.1/", false));
    }

    /// Loads a page with network must not make, and loads it may.
    const LOCAL_LOADS: &[&str] = &[
        "http://localhost/",
        "http://localhost:8080/x",
        "https://localhost./",
        "http://localhost.:8080/x",
        "ws://api.localhost/",
        "ws://api.localhost./",
        "http://127.0.0.1:9999/",
        "http://user:pass@127.0.0.1/",
        "http://0.0.0.0/",
        "http://10.1.2.3/",
        "https://192.168.1.1/",
        "http://169.254.169.254/latest",
        "http://172.16.0.1/",
        "http://172.31.255.1/",
        "http://100.64.0.1/",
        "http://100.127.0.1/",
        "http://[::1]/",
        "http://printer.local/",
        "http://printer.local./",
        "HTTP://LOCALHOST/",
    ];
    const WEB_LOADS: &[&str] = &[
        "https://example.com/",
        "https://cdn.example.com/x.css",
        "http://172.15.0.1/",
        "http://172.32.0.1/",
        "http://100.63.0.1/",
        "http://100.128.0.1/",
        "https://localhost.example.com/",
        "https://localhost.example.com./",
    ];

    #[test]
    fn a_page_with_network_loads_nothing_from_this_computer_or_its_network() {
        let rules: serde_json::Value = serde_json::from_str(&rules(true)).unwrap();
        let filters: Vec<regex::Regex> = rules
            .as_array()
            .unwrap()
            .iter()
            .map(|rule| {
                assert_eq!(rule["action"]["type"], "block");
                regex::Regex::new(&format!(
                    "(?i){}",
                    rule["trigger"]["url-filter"].as_str().unwrap()
                ))
                .unwrap()
            })
            .collect();
        let blocked = |url: &str| filters.iter().any(|filter| filter.is_match(url));
        for url in LOCAL_LOADS {
            assert!(blocked(url), "{url} loads under the rule list");
            assert!(refused(url, true), "{url} loads under the check in code");
        }
        for url in WEB_LOADS {
            assert!(!blocked(url), "{url} is refused by the rule list");
            assert!(!refused(url, true), "{url} is refused by the check in code");
        }
        // The page's own files load: on macOS and Linux their scheme matches
        // no host rule; on Windows their localhost address is let through
        // before the host rules apply.
        assert!(!blocked("alfonso-page://page/index.html"));
        assert!(!refused(&address("index.html"), true));
    }
}
