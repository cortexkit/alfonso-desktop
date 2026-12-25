//! The real renderer's limits: the image size caps, the memory cap, and a
//! failed run leaving the next one unaffected.

use super::support;

use alfonso_pdf_wire::synthetic;
use alfonso_pdf_wire::{MAX_HEIGHT, MAX_PIXELS, MAX_WIDTH, Request};
use std::io::{Read, Write};
use support::{dark, expect, measure, patched, pixel, render, run, spawn, status, swelling, wait};

/// The reply's page width and height, read from its fixed fields after the
/// 12-byte header, page count and page number.
fn reply_size(reply: &[u8]) -> (u32, u32) {
    let field = |at: usize| u32::from_le_bytes(reply[at..at + 4].try_into().expect("4 bytes"));
    (field(20), field(24))
}

#[test]
fn a_tall_page_at_full_width_stays_within_the_image_limits() {
    let fixture = synthetic::text_page();
    let document = patched(
        &fixture.bytes,
        "/MediaBox [0 0 612 792]",
        "/MediaBox [0 0 612 918]",
    );
    let measured = measure(&document).measure();
    assert_eq!(measured.pages()[0].width(), 612.0);
    assert_eq!(measured.pages()[0].height(), 918.0);
    // At 4,096 wide the page would be 6,144 rows and 25 million pixels; the
    // renderer draws it smaller rather than past the 12 million allowed.
    let drawn = render(&document, 0, MAX_WIDTH);
    let (width, height) = reply_size(&drawn.stdout);
    assert!(width < MAX_WIDTH, "{width}");
    assert!(height <= MAX_HEIGHT, "{height}");
    assert!(width * height <= MAX_PIXELS, "{width}x{height}");
    // The page's shape is kept, to the pixel.
    assert!((f64::from(height) - 1.5 * f64::from(width)).abs() <= 1.0);
    // The reply is the 28 bytes of header and fields and the pixels, and
    // nothing more.
    assert_eq!(drawn.stdout.len(), 28 + 4 * (width * height) as usize);
    drawn.render(&expect(1, 0, width));
}

#[test]
fn the_largest_image_is_drawn_under_the_memory_cap() {
    let drawn = render(&synthetic::text_page().bytes, 0, MAX_WIDTH);
    let (width, height) = reply_size(&drawn.stdout);
    assert!(width * height <= MAX_PIXELS);
    // Within a fraction of a percent of the most pixels allowed.
    assert!(width * height > MAX_PIXELS / 1000 * 998, "{width}x{height}");
    drawn.render(&expect(1, 0, width));
}

#[test]
fn a_page_too_long_or_too_wide_to_draw_fails_alone() {
    let fixture = synthetic::mixed_geometry();
    // Page 2, an A4 landscape page, becomes 84,200 × 1 points, then 1 ×
    // 84,200: even one pixel across its narrow side would make the other
    // pass a limit.
    for shape in ["/MediaBox [0 0 84200 1]", "/MediaBox [0 0 1 84200]"] {
        let document = patched(&fixture.bytes, "/MediaBox [0 0 842 595]", shape);
        let measured = measure(&document).measure();
        assert_eq!(measured.pages().len(), fixture.pages.len(), "{shape}");
        render(&document, 1, 100).assert_failed(status::PAGE);
        for page in [0, 2, 8] {
            let drawn = render(&document, page, 100);
            assert!(drawn.status.success(), "{shape}: page {}", page + 1);
            drawn.assert_quiet();
        }
    }
}

/// Twice the renderer's allocation limit, before compression.
const PAST_THE_CAP: usize = 512 << 20;

#[test]
fn a_reply_nobody_reads_ends_the_renderer() {
    let request = Request::render(synthetic::text_page().bytes, 0, 612)
        .expect("a valid request")
        .encode();
    let mut child = spawn(&[]);
    // The reply, about 2 MB, is far more than a pipe holds, so the renderer
    // can't finish writing it once nothing reads the other end.
    drop(child.stdout.take());
    let mut stdin = child.stdin.take().expect("piped");
    stdin.write_all(&request).expect("write the request");
    drop(stdin);
    assert_eq!(wait(&mut child).code(), Some(status::OUTPUT));
    let mut stderr = Vec::new();
    let mut pipe = child.stderr.take().expect("piped");
    pipe.read_to_end(&mut stderr).expect("read standard error");
    assert!(
        stderr.is_empty(),
        "{} bytes on standard error",
        stderr.len()
    );
}

#[test]
fn the_memory_cap_stops_a_page_that_swells_past_it() {
    // The same page with a short run of spaces draws its black fill, so the
    // compressed content decodes.
    let small = swelling(16);
    let drawn = render(&small, 0, 100).render(&expect(1, 0, 100));
    assert!(dark(pixel(&drawn, 50, 64)));
    let swollen = swelling(PAST_THE_CAP);
    assert!(swollen.len() < 8 << 20, "{} bytes", swollen.len());
    // Measuring reads no page's content, so it is unaffected.
    assert_eq!(measure(&swollen).measure().pages().len(), 1);
    render(&swollen, 0, 100).assert_failed(status::MEMORY);
}

#[test]
fn a_failed_run_leaves_the_next_render_unaffected() {
    let document = synthetic::text_page().bytes;
    let first = render(&document, 0, 300);
    assert!(first.status.success());
    let failures: [(&str, fn()); 4] = [
        ("a damaged document", || {
            measure(&synthetic::damaged(synthetic::Damage::Truncated))
                .assert_failed(status::DOCUMENT)
        }),
        ("a malformed request", || {
            run(b"APWQ not a request".to_vec()).assert_failed(status::REQUEST)
        }),
        ("the memory cap", || {
            render(&swelling(PAST_THE_CAP), 0, 300).assert_failed(status::MEMORY)
        }),
        ("a renderer killed mid-request", || {
            let request = Request::measure(synthetic::text_page().bytes)
                .expect("a valid request")
                .encode();
            let mut child = spawn(&[]);
            let mut stdin = child.stdin.take().expect("piped");
            stdin.write_all(&request[..20]).expect("write part");
            child.kill().expect("kill");
            assert!(!wait(&mut child).success());
        }),
    ];
    for (failure, fail) in failures {
        fail();
        let next = render(&document, 0, 300);
        assert!(next.status.success(), "after {failure}");
        next.assert_quiet();
        assert!(
            next.stdout == first.stdout,
            "after {failure} the page differs"
        );
    }
}
