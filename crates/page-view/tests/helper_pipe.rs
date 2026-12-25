#![cfg(target_os = "linux")]

use std::{
    io::Write,
    process::{Command, Stdio},
};

use alfonso_core::wire::page::{Bundle, Network};
use alfonso_page_view_client::protocol::{self, Event, Rect};

fn assert_failed(frame: &[u8], expected: &str) {
    let mut helper = Command::new(env!("CARGO_BIN_EXE_alfonso-desktop-page-view"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    helper.stdin.take().unwrap().write_all(frame).unwrap();
    let output = helper.wait_with_output().unwrap();
    assert!(!output.status.success());
    let event = protocol::receive(&mut output.stdout.as_slice()).unwrap();
    assert!(matches!(
        event,
        Some(Event::Failed(reason)) if reason == expected
    ));
}

#[test]
fn page_view_helper_replies_failed_to_a_truncated_header() {
    // The declared length fits the limit, but the writer closes before
    // completing the header. The helper can reject it without a display.
    assert_failed(b"\x01\0\0\0\x07\"Cl", "page view message body ended early");
}

#[test]
fn page_view_helper_replies_failed_to_a_truncated_file() {
    let bundle = Bundle::from_files(
        "index.html",
        Network::No,
        [(
            "index.html".into(),
            "text/html".into(),
            b"<p>Page</p>".to_vec(),
        )],
    );
    let mut pipe = Vec::new();
    let bounds = Rect {
        x: 0.,
        y: 0.,
        width: 100.,
        height: 100.,
        scale: 1.,
    };
    protocol::send_page(&mut pipe, 1, bounds, &bundle).unwrap();
    pipe.pop();
    assert_failed(&pipe, "page view file body ended early");
}
