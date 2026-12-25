use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use alfonso_core::wire::page::{Bundle, Network};
use tokio::sync::mpsc;
use wry::raw_window_handle::WindowHandle;

use crate::{NativeView, Rect, make_child};

const PAGE: &str = include_str!("../../examples/tls_probe/index.html");
const RESULT: &str = "globalThis.tlsProbeResult ?? null";
const WAIT: Duration = Duration::from_secs(30);

/// Runs the fixed TLS probe inside a native parent window on its UI thread.
/// `pump` dispatches that window's events while the probe waits for a result.
/// Returns 0 for X25519MLKEM768, 1 for another group, or 2 for no verdict.
pub fn measure_tls(window: WindowHandle<'_>, bounds: Rect, mut pump: impl FnMut()) -> i32 {
    match wry::webview_version() {
        Ok(version) => println!("TLS probe: web view version {version}"),
        Err(error) => eprintln!("TLS probe: could not read the web view version: {error}"),
    }
    let mut step = || {
        pump();
        thread::sleep(Duration::from_millis(20));
    };
    let result = run(window, bounds, &mut step).and_then(|result| {
        let trace = Trace::parse(&result)?;
        println!(
            "TLS probe: kex={} tls={} http={}",
            trace.group, trace.tls, trace.http
        );
        Ok(i32::from(trace.group != "X25519MLKEM768"))
    });
    match result {
        Ok(code) => code,
        Err(error) => {
            eprintln!("TLS probe: no verdict: {error}");
            2
        }
    }
}

fn run(window: WindowHandle<'_>, bounds: Rect, step: &mut impl FnMut()) -> Result<String, String> {
    let bundle = Arc::new(Bundle::from_files(
        "index.html",
        Network::Yes,
        [(
            "index.html".into(),
            "text/html".into(),
            PAGE.as_bytes().to_vec(),
        )],
    ));
    let (links, _) = mpsc::unbounded_channel();
    let mut view = make_child(&bundle, links, window, bounds)?;
    let deadline = Instant::now() + WAIT;
    while !view.poll_ready()? {
        if Instant::now() >= deadline {
            return Err("the load rules never answered".into());
        }
        step();
    }
    view.set_visible(true)?;
    while Instant::now() < deadline {
        if let Some(result) = read_result(&view, deadline, step) {
            return Ok(result);
        }
    }
    Err("the page gave no result in 30 s".into())
}

fn read_result(view: &NativeView, deadline: Instant, step: &mut impl FnMut()) -> Option<String> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let request = view
        .child
        .webview()
        .evaluate_script_with_callback(RESULT, move |result| {
            let _ = tx.send(result);
        });
    step();
    request.ok()?;
    // The guarded load has started, but JavaScript may not have a document yet.
    let until = deadline.min(Instant::now() + Duration::from_secs(1));
    loop {
        match rx.try_recv() {
            Ok(json) => return serde_json::from_str::<String>(&json).ok(),
            Err(mpsc::error::TryRecvError::Empty) if Instant::now() < until => step(),
            Err(_) => return None,
        }
    }
}

#[derive(Debug)]
struct Trace<'a> {
    group: &'a str,
    tls: &'a str,
    http: &'a str,
}

impl<'a> Trace<'a> {
    fn parse(result: &'a str) -> Result<Self, String> {
        let body = result.strip_prefix("trace\n").ok_or_else(|| {
            result.strip_prefix("error\n").map_or_else(
                || "unexpected probe result".into(),
                |error| format!("trace request failed: {error}"),
            )
        })?;
        let group = field(body, "kex=")
            .filter(|group| {
                !["none", "unknown"]
                    .iter()
                    .any(|v| group.eq_ignore_ascii_case(v))
            })
            .ok_or("the trace did not report a key exchange group")?;
        Ok(Trace {
            group,
            tls: field(body, "tls=").unwrap_or("unknown"),
            http: field(body, "http=").unwrap_or("unknown"),
        })
    }
}

fn field<'a>(body: &'a str, prefix: &str) -> Option<&'a str> {
    let mut values = body.lines().filter_map(|line| line.strip_prefix(prefix));
    let value = values.next()?;
    (!value.is_empty()
        && values.next().is_none()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-./_".contains(&b)))
    .then_some(value)
}

#[cfg(test)]
mod tests {
    use super::Trace;

    #[test]
    fn tls_probe_reports_the_group_verbatim() {
        for group in ["X25519MLKEM768", "X25519", "P-256"] {
            let result = format!("trace\nhttp=http/2\r\ntls=TLSv1.3\r\nkex={group}\r\n");
            let trace = Trace::parse(&result).unwrap();
            assert_eq!(trace.group, group);
            assert_eq!(trace.tls, "TLSv1.3");
            assert_eq!(trace.http, "http/2");
        }
    }

    #[test]
    fn tls_probe_does_not_count_an_inconclusive_trace_as_a_group() {
        for result in [
            "trace\ntls=TLSv1.3",
            "trace\nkex=none",
            "trace\nkex=",
            "trace\nkex=X25519\nkex=P-256",
        ] {
            assert!(Trace::parse(result).is_err(), "accepted {result:?}");
        }
        assert_eq!(
            Trace::parse("error\nHTTP 503").unwrap_err(),
            "trace request failed: HTTP 503"
        );
    }
}
