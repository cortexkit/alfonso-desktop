//! Documents and requests the real renderer refuses. Each refusal is an exit
//! status alone: no reply, and nothing written to standard error.

use super::support;

use alfonso_pdf_wire::synthetic::{self, Damage};
use alfonso_pdf_wire::{MAX_DOCUMENT_BYTES, Request};
use support::{measure, patched, render, run, run_with, status};

#[test]
fn damaged_documents_are_refused() {
    for damage in [
        Damage::NotPdf,
        Damage::Truncated,
        Damage::NoPages,
        Damage::MissingPageTree,
    ] {
        let document = synthetic::damaged(damage);
        let measured = measure(&document);
        assert_eq!(measured.status.code(), Some(status::DOCUMENT), "{damage:?}");
        measured.assert_failed(status::DOCUMENT);
        render(&document, 0, 100).assert_failed(status::DOCUMENT);
    }
}

#[test]
fn a_document_locked_with_a_password_is_refused() {
    let document = synthetic::encrypted();
    measure(&document).assert_failed(status::DOCUMENT);
    render(&document, 0, 100).assert_failed(status::DOCUMENT);
}

#[test]
fn a_document_with_more_pages_than_the_limit_is_refused() {
    measure(&synthetic::over_page_limit()).assert_failed(status::DOCUMENT);
}

#[test]
fn a_page_past_the_last_is_refused() {
    let fixture = synthetic::mixed_geometry();
    let last = fixture.pages.len() as u32 - 1;
    assert!(render(&fixture.bytes, last, 100).status.success());
    render(&fixture.bytes, last + 1, 100).assert_failed(status::PAGE);
    render(&fixture.bytes, 4_999, 100).assert_failed(status::PAGE);
}

#[test]
fn a_page_without_a_finite_size_fails_the_measure() {
    let fixture = synthetic::text_page();
    assert!(measure(&fixture.bytes).status.success());
    // The page's height becomes 10^39 points, past the largest number the
    // parser keeps sizes in, so it reads as infinite. The patch keeps the
    // file's length by giving up the page's font, which a measure never uses.
    let from = " /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >>";
    let to = format!(
        "{:<width$}",
        " /MediaBox [0 0 612 1000000000000000000000000000000000000000]",
        width = from.len()
    );
    let document = patched(&fixture.bytes, from, &to);
    measure(&document).assert_failed(status::DOCUMENT);
    render(&document, 0, 100).assert_failed(status::PAGE);
}

/// A valid render request for page 1 of the text page, 100 pixels wide.
fn render_request() -> Vec<u8> {
    Request::render(synthetic::text_page().bytes, 0, 100)
        .expect("a valid request")
        .encode()
}

/// `request` with the four bytes at `at` set to `value`.
fn with_u32(mut request: Vec<u8>, at: usize, value: u32) -> Vec<u8> {
    request[at..at + 4].copy_from_slice(&value.to_le_bytes());
    request
}

#[test]
fn a_request_outside_the_limits_is_refused() {
    assert!(run(render_request()).status.success());
    // After the 12-byte header: the page number, then the width.
    for (field, at, value) in [
        ("width 0", 16, 0),
        ("width 4,097", 16, 4_097),
        ("page number 5,000, counted from zero", 12, 5_000),
    ] {
        let refused = run(with_u32(render_request(), at, value));
        assert_eq!(refused.status.code(), Some(status::REQUEST), "{field}");
        refused.assert_failed(status::REQUEST);
    }
}

#[test]
fn a_malformed_request_is_refused() {
    let valid = render_request();
    let mut reply_marker = valid.clone();
    reply_marker[0..4].copy_from_slice(b"APWR");
    let mut version = valid.clone();
    version[4..6].copy_from_slice(&2_u16.to_le_bytes());
    let mut operation = valid.clone();
    operation[6..8].copy_from_slice(&3_u16.to_le_bytes());
    let short = valid[..valid.len() - 10].to_vec();
    let mut trailing = valid.clone();
    trailing.push(b'\n');
    for (fault, request) in [
        ("a reply's marker", reply_marker),
        ("another codec version", version),
        ("an unknown operation", operation),
        (
            "a stated length past the cap",
            with_u32(valid.clone(), 8, u32::MAX),
        ),
        ("a request cut short", short),
        ("data after the request", trailing),
        ("no request at all", Vec::new()),
    ] {
        let refused = run(request);
        assert_eq!(refused.status.code(), Some(status::REQUEST), "{fault}");
        refused.assert_failed(status::REQUEST);
    }
}

#[test]
fn a_document_up_to_the_input_cap_is_read_and_one_byte_more_is_not() {
    // A measure request is the 12-byte header and the document.
    let request = |document_len: usize| {
        let length = u32::try_from(12 + document_len).expect("fits");
        let mut out = b"APWQ".to_vec();
        out.extend_from_slice(&1_u16.to_le_bytes());
        out.extend_from_slice(&1_u16.to_le_bytes());
        out.extend_from_slice(&length.to_le_bytes());
        out.resize(12 + document_len, b' ');
        out
    };
    // A document of exactly the cap is read whole and reaches the parser,
    // which finds no PDF in it.
    run(request(MAX_DOCUMENT_BYTES)).assert_failed(status::DOCUMENT);
    // One byte more is refused from the header, before any is read.
    run(request(MAX_DOCUMENT_BYTES + 1)).assert_failed(status::REQUEST);
}

#[test]
fn any_argument_is_refused() {
    let request = Request::measure(synthetic::text_page().bytes)
        .expect("a valid request")
        .encode();
    assert!(run(request.clone()).status.success());
    for argument in ["--help", "measure", ""] {
        run_with(&[argument], request.clone()).assert_failed(status::REQUEST);
    }
}
