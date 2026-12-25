use super::*;
use std::ops::RangeInclusive;

const DOCUMENT: &[u8] = b"%PDF-1.7 a stand-in document";

fn frame(marker: [u8; 4], version: u16, operation: u16, length: u32, body: &[u8]) -> Vec<u8> {
    let mut out = marker.to_vec();
    out.extend(version.to_le_bytes());
    out.extend(operation.to_le_bytes());
    out.extend(length.to_le_bytes());
    out.extend(body);
    out
}

/// A frame whose stated length is right for `body`.
fn framed(marker: [u8; 4], operation: u16, body: &[u8]) -> Vec<u8> {
    let length = (HEADER_LEN + body.len()) as u32;
    frame(marker, VERSION, operation, length, body)
}

fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn opaque(width: u32, height: u32) -> Vec<u8> {
    (0..width * height)
        .flat_map(|i| [i as u8, (i >> 8) as u8, 200, 255])
        .collect()
}

fn page(width: f32, height: f32, degrees: u32) -> (f32, f32, u32) {
    (width, height, degrees)
}

fn measure_body(count: u32, pages: &[(f32, f32, u32)]) -> Vec<u8> {
    let mut body = count.to_le_bytes().to_vec();
    for (width, height, degrees) in pages {
        body.extend(width.to_le_bytes());
        body.extend(height.to_le_bytes());
        body.extend(degrees.to_le_bytes());
    }
    body
}

fn render_body(count: u32, page: u32, width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    [words(&[count, page, width, height]), rgba.to_vec()].concat()
}

fn expect(count: u32, page: u32, width: u32, heights: RangeInclusive<u32>) -> RenderExpect {
    RenderExpect {
        count,
        page,
        width,
        heights,
    }
}

fn read_request(bytes: &[u8]) -> Result<Request<'static>, WireError> {
    Request::read_from(&mut &bytes[..])
}

fn read_measure(bytes: &[u8]) -> Result<Measure, WireError> {
    Measure::read_from(&mut &bytes[..])
}

fn read_render(bytes: &[u8], expect: &RenderExpect) -> Result<Render, WireError> {
    Render::read_from(&mut &bytes[..], expect)
}

// The layout pinned byte for byte, so the renderer and the app can't drift
// apart on field order, width or byte order.

#[test]
fn a_render_request_has_the_documented_layout() {
    let request = Request::render(&b"%PDF"[..], 2, 300).unwrap();
    let mut expected = b"APWQ".to_vec();
    expected.extend([1, 0, 2, 0, 24, 0, 0, 0]);
    expected.extend([2, 0, 0, 0, 0x2C, 0x01, 0, 0]);
    expected.extend(b"%PDF");
    assert_eq!(request.encode(), expected);
    assert_eq!(request.encoded_len(), expected.len());
}

#[test]
fn a_measure_request_has_the_documented_layout() {
    let request = Request::measure(&b"%PDF"[..]).unwrap();
    let mut expected = b"APWQ".to_vec();
    expected.extend([1, 0, 1, 0, 16, 0, 0, 0]);
    expected.extend(b"%PDF");
    assert_eq!(request.encode(), expected);
}

#[test]
fn a_measure_reply_has_the_documented_layout() {
    let reply = Measure::new(vec![
        PageSize::new(792.0, 612.0, Rotation::Clockwise90).unwrap(),
    ])
    .unwrap();
    let mut expected = b"APWR".to_vec();
    expected.extend([1, 0, 1, 0, 28, 0, 0, 0]);
    expected.extend([1, 0, 0, 0]);
    expected.extend(792.0f32.to_le_bytes());
    expected.extend(612.0f32.to_le_bytes());
    expected.extend([90, 0, 0, 0]);
    assert_eq!(reply.encode(), expected);
}

#[test]
fn a_render_reply_has_the_documented_layout() {
    let reply = Render::new(3, 1, 1, 1, vec![10, 20, 30, 255]).unwrap();
    let mut expected = b"APWR".to_vec();
    expected.extend([1, 0, 2, 0, 32, 0, 0, 0]);
    expected.extend(words(&[3, 1, 1, 1]));
    expected.extend([10, 20, 30, 255]);
    assert_eq!(reply.encode(), expected);
}

#[test]
fn requests_round_trip() {
    for request in [
        Request::measure(DOCUMENT).unwrap(),
        Request::measure(DOCUMENT.to_vec()).unwrap(),
        Request::render(DOCUMENT, 0, 1).unwrap(),
        Request::render(DOCUMENT, MAX_PAGES - 1, MAX_WIDTH).unwrap(),
    ] {
        let read = read_request(&request.encode()).unwrap();
        assert_eq!(read.job(), request.job());
        assert_eq!(read.document(), DOCUMENT);
    }
}

#[test]
fn the_largest_document_round_trips_and_one_byte_more_is_refused() {
    let largest = vec![b'%'; MAX_DOCUMENT_BYTES];
    let request = Request::render(&largest[..], 7, 640).unwrap();
    let read = read_request(&request.encode()).unwrap();
    assert_eq!(
        read.job(),
        Job::Render {
            page: 7,
            width: 640
        }
    );
    assert_eq!(read.document().len(), MAX_DOCUMENT_BYTES);
    let over = vec![b'%'; MAX_DOCUMENT_BYTES + 1];
    assert_eq!(Request::measure(&over[..]), Err(WireError::Document));
    assert_eq!(Request::measure(Vec::new()), Err(WireError::Document));
}

#[test]
fn measure_replies_round_trip() {
    let pages = vec![
        PageSize::new(612.0, 792.0, Rotation::None).unwrap(),
        PageSize::new(841.89, 595.28, Rotation::Clockwise90).unwrap(),
        PageSize::new(0.5, 14_400.0, Rotation::Clockwise180).unwrap(),
        PageSize::new(300.25, 400.75, Rotation::Clockwise270).unwrap(),
    ];
    let reply = Measure::new(pages.clone()).unwrap();
    let read = read_measure(&reply.encode()).unwrap();
    assert_eq!(read.pages(), &pages[..]);
    assert_eq!(read.count(), 4);
}

#[test]
fn a_measure_reply_of_the_most_pages_round_trips() {
    let pages = vec![PageSize::new(612.0, 792.0, Rotation::None).unwrap(); MAX_PAGES as usize];
    let read = read_measure(&Measure::new(pages).unwrap().encode()).unwrap();
    assert_eq!(read.count(), MAX_PAGES);
}

#[test]
fn render_replies_round_trip() {
    let rgba = opaque(3, 2);
    let reply = Render::new(12, 11, 3, 2, rgba.clone()).unwrap();
    let read = read_render(&reply.encode(), &expect(12, 11, 3, 1..=3)).unwrap();
    assert_eq!(
        (read.count(), read.page(), read.width(), read.height()),
        (12, 11, 3, 2)
    );
    assert_eq!(read.rgba(), &rgba[..]);
    assert_eq!(read.into_rgba(), rgba);
}

#[test]
fn a_render_reply_at_the_pixel_limit_round_trips() {
    // 4,000 × 3,000 is exactly the 12 million pixel limit.
    let reply = Render::new(1, 0, 4_000, 3_000, opaque(4_000, 3_000)).unwrap();
    let read = read_render(&reply.encode(), &expect(1, 0, 4_000, 2_999..=3_001)).unwrap();
    assert_eq!(read.height(), 3_000);
}

// Headers.

#[test]
fn a_message_without_its_directions_marker_is_refused() {
    let request = Request::measure(DOCUMENT).unwrap().encode();
    let measure = Measure::new(vec![PageSize::new(1.0, 1.0, Rotation::None).unwrap()])
        .unwrap()
        .encode();
    let render = Render::new(1, 0, 1, 1, vec![0, 0, 0, 255])
        .unwrap()
        .encode();
    assert_eq!(read_request(&measure), Err(WireError::Marker));
    assert_eq!(read_measure(&request), Err(WireError::Marker));
    assert_eq!(
        read_render(&request, &expect(1, 0, 1, 1..=1)),
        Err(WireError::Marker)
    );
    assert_eq!(read_request(&render), Err(WireError::Marker));
    let prose = b"thread 'main' panicked at src/main.rs";
    assert_eq!(read_request(prose), Err(WireError::Marker));
    assert_eq!(read_measure(prose), Err(WireError::Marker));
}

#[test]
fn an_unknown_version_is_refused_before_the_rest_is_read() {
    for version in [0, 2, u16::MAX] {
        // The rest is nonsense in version 1; a later version may mean
        // something else by it, so the version is all that is judged.
        let request = frame(REQUEST_MARKER, version, 99, 0, b"");
        assert_eq!(read_request(&request), Err(WireError::Version(version)));
        let reply = frame(REPLY_MARKER, version, 99, 0, b"");
        assert_eq!(read_measure(&reply), Err(WireError::Version(version)));
        assert_eq!(
            read_render(&reply, &expect(1, 0, 1, 1..=1)),
            Err(WireError::Version(version))
        );
    }
}

#[test]
fn an_unknown_or_unexpected_operation_is_refused() {
    for operation in [0, 3, u16::MAX] {
        let request = framed(REQUEST_MARKER, operation, DOCUMENT);
        assert_eq!(read_request(&request), Err(WireError::Operation(operation)));
    }
    let measure = Measure::new(vec![PageSize::new(1.0, 1.0, Rotation::None).unwrap()])
        .unwrap()
        .encode();
    let render = Render::new(1, 0, 1, 1, vec![0, 0, 0, 255])
        .unwrap()
        .encode();
    assert_eq!(read_measure(&render), Err(WireError::Operation(RENDER)));
    assert_eq!(
        read_render(&measure, &expect(1, 0, 1, 1..=1)),
        Err(WireError::Operation(MEASURE))
    );
}

// Requests.

#[test]
fn a_request_length_outside_its_bounds_is_refused_unread() {
    // No document follows these headers: refusing them with Length rather
    // than Short shows the length was judged before anything was allocated
    // or read for the document.
    let most = (HEADER_LEN + MAX_DOCUMENT_BYTES) as u32;
    for length in [0, 11, 12, most + 1, u32::MAX] {
        let measure = frame(REQUEST_MARKER, VERSION, MEASURE, length, b"");
        assert_eq!(read_request(&measure), Err(WireError::Length), "{length}");
    }
    for length in [0, 20, most + 9, u32::MAX] {
        let render = frame(REQUEST_MARKER, VERSION, RENDER, length, &words(&[0, 100]));
        assert_eq!(read_request(&render), Err(WireError::Length), "{length}");
    }
}

#[test]
fn a_render_requests_page_and_width_are_checked_before_its_document_is_read() {
    let length = (HEADER_LEN + 8 + 1_000) as u32;
    let cases = [
        (MAX_PAGES, 100, WireError::Page(MAX_PAGES)),
        (u32::MAX, 100, WireError::Page(u32::MAX)),
        (0, 0, WireError::Width(0)),
        (0, MAX_WIDTH + 1, WireError::Width(MAX_WIDTH + 1)),
        (0, u32::MAX, WireError::Width(u32::MAX)),
    ];
    for (page, width, error) in cases {
        let render = frame(
            REQUEST_MARKER,
            VERSION,
            RENDER,
            length,
            &words(&[page, width]),
        );
        assert_eq!(read_request(&render), Err(error));
        assert_eq!(Request::render(DOCUMENT, page, width), Err(error));
    }
}

#[test]
fn a_short_request_is_refused() {
    for request in [
        Request::measure(DOCUMENT).unwrap().encode(),
        Request::render(DOCUMENT, 3, 900).unwrap().encode(),
    ] {
        for cut in 0..request.len() {
            assert_eq!(
                read_request(&request[..cut]),
                Err(WireError::Short),
                "cut at {cut}"
            );
        }
    }
}

#[test]
fn data_after_a_request_is_refused() {
    let mut request = Request::render(DOCUMENT, 3, 900).unwrap().encode();
    request.push(0);
    assert_eq!(read_request(&request), Err(WireError::Trailing));
}

// Measure replies.

#[test]
fn a_page_count_outside_its_bounds_is_refused() {
    let one = page(612.0, 792.0, 0);
    // Count 0 with a length that holds one page.
    let zero = framed(REPLY_MARKER, MEASURE, &measure_body(0, &[one]));
    assert_eq!(read_measure(&zero), Err(WireError::PageCount(0)));
    let most = (HEADER_LEN + 4 + 12 * MAX_PAGES as usize) as u32;
    for count in [MAX_PAGES + 1, u32::MAX] {
        // No pages follow: the count is judged before they are read.
        let reply = frame(REPLY_MARKER, VERSION, MEASURE, most, &words(&[count]));
        assert_eq!(read_measure(&reply), Err(WireError::PageCount(count)));
    }
    assert_eq!(Measure::new(Vec::new()), Err(WireError::PageCount(0)));
    let too_many = vec![PageSize::new(1.0, 1.0, Rotation::None).unwrap(); MAX_PAGES as usize + 1];
    assert_eq!(
        Measure::new(too_many),
        Err(WireError::PageCount(MAX_PAGES + 1))
    );
}

#[test]
fn a_measure_length_that_disagrees_with_its_count_is_refused() {
    let one = page(612.0, 792.0, 0);
    let fewer = framed(REPLY_MARKER, MEASURE, &measure_body(3, &[one, one]));
    assert_eq!(read_measure(&fewer), Err(WireError::Length));
    let more = framed(REPLY_MARKER, MEASURE, &measure_body(2, &[one, one, one]));
    assert_eq!(read_measure(&more), Err(WireError::Length));
    let most = (HEADER_LEN + 4 + 12 * MAX_PAGES as usize) as u32;
    for length in [0, 16, 27, most + 1, u32::MAX] {
        let reply = frame(REPLY_MARKER, VERSION, MEASURE, length, &words(&[1]));
        assert_eq!(read_measure(&reply), Err(WireError::Length), "{length}");
    }
}

#[test]
fn a_page_size_that_isnt_positive_and_finite_is_refused() {
    let bad = [0.0, -0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
    for value in bad {
        for (width, height) in [(value, 792.0), (612.0, value)] {
            let pages = [page(612.0, 792.0, 0), page(width, height, 0)];
            let reply = framed(REPLY_MARKER, MEASURE, &measure_body(2, &pages));
            assert_eq!(read_measure(&reply), Err(WireError::Dimension));
            assert_eq!(
                PageSize::new(width, height, Rotation::None),
                Err(WireError::Dimension)
            );
        }
    }
}

#[test]
fn a_rotation_other_than_quarter_turns_is_refused() {
    for degrees in [1, 45, 360, 450, u32::MAX] {
        let reply = framed(
            REPLY_MARKER,
            MEASURE,
            &measure_body(1, &[page(612.0, 792.0, degrees)]),
        );
        assert_eq!(read_measure(&reply), Err(WireError::Rotation(degrees)));
        assert_eq!(
            Rotation::from_degrees(degrees),
            Err(WireError::Rotation(degrees))
        );
    }
    for rotation in [
        Rotation::None,
        Rotation::Clockwise90,
        Rotation::Clockwise180,
        Rotation::Clockwise270,
    ] {
        assert_eq!(Rotation::from_degrees(rotation.degrees()), Ok(rotation));
    }
}

#[test]
fn a_short_measure_reply_is_refused() {
    let reply = Measure::new(vec![
        PageSize::new(612.0, 792.0, Rotation::None).unwrap(),
        PageSize::new(792.0, 612.0, Rotation::Clockwise270).unwrap(),
    ])
    .unwrap()
    .encode();
    for cut in 0..reply.len() {
        assert_eq!(
            read_measure(&reply[..cut]),
            Err(WireError::Short),
            "cut at {cut}"
        );
    }
}

#[test]
fn data_after_a_measure_reply_is_refused() {
    let mut reply = Measure::new(vec![PageSize::new(1.0, 1.0, Rotation::None).unwrap()])
        .unwrap()
        .encode();
    reply.extend(b"done\n");
    assert_eq!(read_measure(&reply), Err(WireError::Trailing));
}

// Render replies.

#[test]
fn a_render_replys_count_and_page_must_be_in_bounds_and_requested() {
    let rgba = opaque(2, 2);
    let cases = [
        (0, 0, WireError::PageCount(0)),
        (MAX_PAGES + 1, 0, WireError::PageCount(MAX_PAGES + 1)),
        (u32::MAX, 0, WireError::PageCount(u32::MAX)),
        (9, 4, WireError::PageCount(9)),
        (10, 10, WireError::Page(10)),
        (10, u32::MAX, WireError::Page(u32::MAX)),
        (10, 5, WireError::Page(5)),
    ];
    for (count, page, error) in cases {
        let reply = framed(REPLY_MARKER, RENDER, &render_body(count, page, 2, 2, &rgba));
        assert_eq!(read_render(&reply, &expect(10, 4, 2, 2..=2)), Err(error));
    }
    assert_eq!(
        Render::new(0, 0, 2, 2, rgba.clone()),
        Err(WireError::PageCount(0))
    );
    assert_eq!(Render::new(10, 10, 2, 2, rgba), Err(WireError::Page(10)));
}

#[test]
fn a_render_replys_size_is_checked_before_its_pixels_are_read() {
    // Each header states the longest length a reply may have, and no pixels
    // follow it: a refusal other than Short shows the size was judged
    // before any pixel memory was allocated.
    let length = 28 + 4 * MAX_PIXELS;
    let cases = [
        (0, 1),
        (1, 0),
        (MAX_WIDTH + 1, 1),
        (1, MAX_HEIGHT + 1),
        (4_000, 3_001),
        (MAX_WIDTH, MAX_HEIGHT),
        (u32::MAX, u32::MAX),
        // Within the limits, but not the size requested.
        (MAX_WIDTH, 2_929),
        (100, 151),
        (100, 148),
    ];
    for (width, height) in cases {
        let fields = words(&[1, 0, width, height]);
        let reply = frame(REPLY_MARKER, VERSION, RENDER, length, &fields);
        assert_eq!(
            read_render(&reply, &expect(1, 0, 100, 149..=150)),
            Err(WireError::Raster { width, height }),
            "{width}x{height}"
        );
    }
}

#[test]
fn a_render_length_that_disagrees_with_its_size_is_refused() {
    let rgba = opaque(2, 2);
    for extra in [-4i64, -1, 1, 4] {
        let length = (28 + rgba.len() as i64 + extra) as u32;
        let reply = frame(
            REPLY_MARKER,
            VERSION,
            RENDER,
            length,
            &render_body(1, 0, 2, 2, &rgba),
        );
        assert_eq!(
            read_render(&reply, &expect(1, 0, 2, 2..=2)),
            Err(WireError::Length)
        );
    }
    for length in [0, 31, 28 + 4 * MAX_PIXELS + 1, u32::MAX] {
        let reply = frame(REPLY_MARKER, VERSION, RENDER, length, b"");
        assert_eq!(
            read_render(&reply, &expect(1, 0, 2, 2..=2)),
            Err(WireError::Length),
            "{length}"
        );
    }
    assert_eq!(
        Render::new(1, 0, 2, 2, opaque(2, 3)),
        Err(WireError::Raster {
            width: 2,
            height: 2
        })
    );
}

#[test]
fn a_render_reply_that_isnt_opaque_is_refused() {
    let mut rgba = opaque(3, 3);
    let last = rgba.len() - 1;
    rgba[last] = 254;
    let reply = framed(REPLY_MARKER, RENDER, &render_body(1, 0, 3, 3, &rgba));
    assert_eq!(
        read_render(&reply, &expect(1, 0, 3, 3..=3)),
        Err(WireError::Transparent)
    );
    assert_eq!(Render::new(1, 0, 3, 3, rgba), Err(WireError::Transparent));
}

#[test]
fn a_short_render_reply_is_refused() {
    let reply = Render::new(2, 1, 2, 3, opaque(2, 3)).unwrap().encode();
    for cut in 0..reply.len() {
        assert_eq!(
            read_render(&reply[..cut], &expect(2, 1, 2, 3..=3)),
            Err(WireError::Short),
            "cut at {cut}"
        );
    }
}

#[test]
fn data_after_a_render_reply_is_refused() {
    let mut reply = Render::new(2, 1, 2, 3, opaque(2, 3)).unwrap().encode();
    reply.push(b'\n');
    assert_eq!(
        read_render(&reply, &expect(2, 1, 2, 3..=3)),
        Err(WireError::Trailing)
    );
}

// Streams.

/// Hands out its bytes one at a time, failing once with `error` at `at`.
struct Flaky {
    bytes: Vec<u8>,
    at: usize,
    error: Option<io::ErrorKind>,
    read: usize,
}

impl io::Read for Flaky {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.read == self.at
            && let Some(kind) = self.error.take()
        {
            return Err(kind.into());
        }
        let Some(&byte) = self.bytes.get(self.read) else {
            return Ok(0);
        };
        buf[0] = byte;
        self.read += 1;
        Ok(1)
    }
}

#[test]
fn an_interrupted_read_is_resumed_and_another_failure_is_refused() {
    let reply = Render::new(1, 0, 2, 2, opaque(2, 2)).unwrap().encode();
    let check = expect(1, 0, 2, 2..=2);
    for at in [0, 5, 20, reply.len()] {
        let mut interrupted = Flaky {
            bytes: reply.clone(),
            at,
            error: Some(io::ErrorKind::Interrupted),
            read: 0,
        };
        assert!(Render::read_from(&mut interrupted, &check).is_ok(), "{at}");
        let mut broken = Flaky {
            bytes: reply.clone(),
            at,
            error: Some(io::ErrorKind::BrokenPipe),
            read: 0,
        };
        assert_eq!(
            Render::read_from(&mut broken, &check),
            Err(WireError::Io(io::ErrorKind::BrokenPipe)),
            "{at}"
        );
    }
}
