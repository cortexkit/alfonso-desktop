use super::*;
use std::collections::BTreeMap;

/// One object read back from a generated file.
enum Body<'a> {
    Dict(&'a str),
    Stream { dict: &'a str, data: &'a [u8] },
}

/// A generated file read back the way a reader starts: from the trailer's
/// pointer to the cross-reference table, and from each entry there to its
/// object. Reading it checks that every offset and stream length is right.
struct Parsed<'a> {
    objects: BTreeMap<u32, Body<'a>>,
    trailer: &'a str,
}

fn ascii(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("this part of the file is text")
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn parse(bytes: &[u8]) -> Parsed<'_> {
    assert!(bytes.starts_with(b"%PDF-1.7\n"), "header");
    assert!(bytes.ends_with(b"%%EOF\n"), "end marker");
    let start = bytes
        .windows(10)
        .rposition(|w| w == b"startxref\n")
        .expect("startxref");
    let xref: usize = ascii(&bytes[start + 10..bytes.len() - 6])
        .trim_end()
        .parse()
        .expect("table offset");
    let mut lines = ascii(&bytes[xref..]).split('\n');
    assert_eq!(lines.next(), Some("xref"));
    let size: u32 = lines
        .next()
        .and_then(|line| line.strip_prefix("0 "))
        .and_then(|n| n.parse().ok())
        .expect("table size");
    assert_eq!(lines.next(), Some("0000000000 65535 f "));
    let mut objects = BTreeMap::new();
    for number in 1..size {
        let entry = lines.next().expect("table entry");
        assert_eq!(entry.len(), 19, "every entry is 20 bytes with its line end");
        let offset: usize = entry.strip_suffix(" 00000 n ").unwrap().parse().unwrap();
        let head = format!("{number} 0 obj\n");
        assert!(
            bytes[offset..].starts_with(head.as_bytes()),
            "object {number} isn't at its offset"
        );
        let body = &bytes[offset + head.len()..];
        let object = if body.starts_with(b"<< /Length ") {
            let end = find(body, b" >>\nstream\n").expect("stream dictionary");
            let dict = ascii(&body[..end + 3]);
            let length: usize = dict["<< /Length ".len()..]
                .split(' ')
                .next()
                .unwrap()
                .parse()
                .unwrap();
            let data = &body[end + 11..end + 11 + length];
            assert!(
                body[end + 11 + length..].starts_with(b"\nendstream\nendobj\n"),
                "object {number}'s stream length is wrong"
            );
            Body::Stream { dict, data }
        } else {
            let end = find(body, b"\nendobj\n").expect("end of object");
            Body::Dict(ascii(&body[..end]))
        };
        objects.insert(number, object);
    }
    assert_eq!(lines.next(), Some("trailer"));
    let trailer = lines.next().expect("trailer dictionary");
    assert_eq!(lines.next(), Some("startxref"));
    assert_eq!(lines.next(), Some(xref.to_string().as_str()));
    assert_eq!(lines.next(), Some("%%EOF"));
    assert_eq!(lines.next(), Some(""));
    assert!(trailer.contains(&format!("/Size {size} ")));
    Parsed { objects, trailer }
}

impl<'a> Parsed<'a> {
    fn dict(&self, number: u32) -> &'a str {
        match self.objects.get(&number) {
            Some(Body::Dict(dict) | Body::Stream { dict, .. }) => dict,
            None => panic!("object {number} is missing"),
        }
    }

    fn data(&self, number: u32) -> &'a [u8] {
        match self.objects.get(&number) {
            Some(Body::Stream { data, .. }) => data,
            _ => panic!("object {number} isn't a stream"),
        }
    }

    fn root(&self) -> u32 {
        let catalog = reference(self.trailer, "/Root").expect("catalog");
        reference(self.dict(catalog), "/Pages").expect("page tree")
    }

    /// The pages in reading order, through every level of the tree.
    fn pages(&self) -> Vec<u32> {
        let mut out = Vec::new();
        self.walk(self.root(), &mut out);
        out
    }

    fn walk(&self, node: u32, out: &mut Vec<u32>) {
        let dict = self.dict(node);
        if dict.contains("/Type /Pages ") {
            for kid in kids(dict) {
                self.walk(kid, out);
            }
        } else {
            assert!(dict.contains("/Type /Page "), "object {node} isn't a page");
            out.push(node);
        }
    }

    /// An entry of `page` or, failing that, of the nearest node above it.
    fn inherited<T>(&self, page: u32, read: impl Fn(&str) -> Option<T>) -> Option<T> {
        let mut node = Some(page);
        while let Some(number) = node {
            let dict = self.dict(number);
            if let Some(value) = read(dict) {
                return Some(value);
            }
            node = reference(dict, "/Parent");
        }
        None
    }

    /// The box shown before rotation, and the rotation in degrees.
    fn shown_box(&self, page: u32) -> ([f32; 4], u32) {
        let media = self
            .inherited(page, |d| rect(d, "/MediaBox"))
            .expect("media box");
        let crop = self.inherited(page, |d| rect(d, "/CropBox"));
        let rotate = self
            .inherited(page, |d| number(d, "/Rotate"))
            .unwrap_or(0.0);
        (
            crop.unwrap_or(media),
            (rotate as i32).rem_euclid(360) as u32,
        )
    }

    /// The page's size as the written boxes and rotation give it.
    fn measured(&self, page: u32) -> PageSize {
        let ([left, bottom, right, top], degrees) = self.shown_box(page);
        let (width, height) = if degrees % 180 == 0 {
            (right - left, top - bottom)
        } else {
            (top - bottom, right - left)
        };
        PageSize::new(width, height, Rotation::from_degrees(degrees).unwrap()).unwrap()
    }

    fn contents(&self, page: u32) -> &'a [u8] {
        self.data(reference(self.dict(page), "/Contents").expect("contents"))
    }
}

fn after<'a>(dict: &'a str, key: &str) -> Option<&'a str> {
    let at = dict.find(&format!("{key} "))?;
    Some(&dict[at + key.len() + 1..])
}

fn reference(dict: &str, key: &str) -> Option<u32> {
    let (number, rest) = after(dict, key)?.split_once(' ')?;
    if !rest.starts_with("0 R") {
        return None;
    }
    number.parse().ok()
}

fn number(dict: &str, key: &str) -> Option<f32> {
    after(dict, key)?.split([' ', '>']).next()?.parse().ok()
}

fn rect(dict: &str, key: &str) -> Option<[f32; 4]> {
    let inside = after(dict, key)?.strip_prefix('[')?.split(']').next()?;
    let values: Vec<f32> = inside.split(' ').map(|v| v.parse().unwrap()).collect();
    values.try_into().ok()
}

fn kids(dict: &str) -> Vec<u32> {
    let inside = after(dict, "/Kids").unwrap().strip_prefix('[').unwrap();
    let inside = inside.split(']').next().unwrap();
    inside
        .split(" 0 R")
        .map(str::trim)
        .filter(|kid| !kid.is_empty())
        .map(|kid| kid.parse().unwrap())
        .collect()
}

fn size(width: f32, height: f32, rotation: Rotation) -> PageSize {
    PageSize::new(width, height, rotation).unwrap()
}

/// Every fixture's file reads back, and its stated sizes are what its
/// written boxes and rotations give.
fn check(fixture: &Fixture) -> Parsed<'_> {
    let parsed = parse(&fixture.bytes);
    let pages = parsed.pages();
    let measured: Vec<PageSize> = pages.iter().map(|&p| parsed.measured(p)).collect();
    assert_eq!(measured, fixture.pages);
    assert!(
        parsed
            .dict(parsed.root())
            .contains(&format!("/Count {} ", pages.len()))
    );
    parsed
}

#[test]
fn md5_matches_rfc_1321() {
    let cases: [(&[u8], &str); 7] = [
        (b"", "d41d8cd98f00b204e9800998ecf8427e"),
        (b"a", "0cc175b9c0f1b6a831c399e269772661"),
        (b"abc", "900150983cd24fb0d6963f7d28e17f72"),
        (b"message digest", "f96b697d7cb7938d525a2f31aaf161d0"),
        (
            b"abcdefghijklmnopqrstuvwxyz",
            "c3fcd3d76192e4007dfb496cca67e13b",
        ),
        (
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
            "d174ab98d277d9f5a5611c2c9f419d9f",
        ),
        (
            b"12345678901234567890123456789012345678901234567890123456789012345678901234567890",
            "57edf4a22be3c955ac49da2e2107b67a",
        ),
    ];
    for (input, expected) in cases {
        let digest: String = crypt::md5(input)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(digest, expected);
    }
}

#[test]
fn rc4_matches_published_vectors() {
    let cases: [(&[u8], &[u8], &[u8]); 3] = [
        (
            b"Key",
            b"Plaintext",
            &[0xBB, 0xF3, 0x16, 0xE8, 0xD9, 0x40, 0xAF, 0x0A, 0xD3],
        ),
        (b"Wiki", b"pedia", &[0x10, 0x21, 0xBF, 0x04, 0x20]),
        (
            b"Secret",
            b"Attack at dawn",
            &[
                0x45, 0xA0, 0x1F, 0x64, 0x5F, 0xC3, 0x5B, 0x38, 0x35, 0x52, 0x54, 0x4B, 0x9B, 0xF5,
            ],
        ),
    ];
    for (key, plain, expected) in cases {
        assert_eq!(crypt::rc4(key, plain), expected);
    }
}

#[test]
fn mixed_geometry_has_every_size_orientation_rotation_and_crop() {
    let fixture = mixed_geometry();
    assert_eq!(
        fixture.pages,
        [
            size(612.0, 792.0, Rotation::None),
            size(842.0, 595.0, Rotation::None),
            size(288.0, 432.0, Rotation::None),
            size(792.0, 612.0, Rotation::Clockwise90),
            size(595.0, 842.0, Rotation::Clockwise180),
            size(792.0, 612.0, Rotation::Clockwise270),
            size(540.0, 648.0, Rotation::None),
            size(300.0, 400.0, Rotation::Clockwise90),
            size(300.0, 500.0, Rotation::Clockwise90),
        ]
    );
    let parsed = check(&fixture);
    let pages = parsed.pages();
    // The fourth page is turned by its own /Rotate; the last inherits both
    // its media box and its rotation from the node above it.
    assert!(parsed.dict(pages[3]).contains("/Rotate 90"));
    assert!(parsed.dict(pages[6]).contains("/CropBox [36 72 576 720]"));
    let last = parsed.dict(pages[8]);
    assert!(!last.contains("/MediaBox") && !last.contains("/Rotate"));
    let parent = reference(last, "/Parent").unwrap();
    assert_ne!(parent, parsed.root());
    assert!(
        parsed
            .dict(parent)
            .contains("/MediaBox [0 0 500 300] /Rotate 90")
    );
}

#[test]
fn every_mixed_geometry_page_marks_the_corner_shown_top_left() {
    let fixture = mixed_geometry();
    let parsed = parse(&fixture.bytes);
    for (index, page) in parsed.pages().into_iter().enumerate() {
        let ([left, bottom, right, top], degrees) = parsed.shown_box(page);
        let content = ascii(parsed.contents(page));
        let square = content.lines().next().unwrap();
        let fields: Vec<&str> = square.split(' ').collect();
        assert_eq!(
            (fields[0], fields[1], &fields[6..]),
            ("0", "g", &["re", "f"][..])
        );
        let [x, y, side, other] = [2, 3, 4, 5].map(|i| fields[i].parse::<f32>().unwrap());
        assert_eq!(side, other);
        let (width, height) = (right - left, top - bottom);
        assert!((side - 0.15 * width.min(height)).abs() < 0.01);
        // The square's centre, measured from the drawing's top left with y
        // downwards, then turned clockwise the way the page is shown.
        let (u, v) = (x + side / 2.0 - left, top - (y + side / 2.0));
        let (u, v, shown_width, shown_height) = match degrees {
            0 => (u, v, width, height),
            90 => (height - v, u, height, width),
            180 => (width - u, height - v, width, height),
            270 => (v, width - u, height, width),
            other => panic!("rotation {other}"),
        };
        assert!(
            u < 0.1 * shown_width && v < 0.1 * shown_height,
            "page {}: the square shows at {u}, {v}",
            index + 1
        );
    }
}

#[test]
fn the_long_document_turns_between_portrait_and_landscape_over_240_pages() {
    let fixture = long_mixed();
    assert_eq!(fixture.pages.len(), LONG_PAGES as usize);
    for (index, page) in fixture.pages.iter().enumerate() {
        let expected = if index % 2 == 0 {
            size(612.0, 792.0, Rotation::None)
        } else {
            size(792.0, 612.0, Rotation::None)
        };
        assert_eq!(*page, expected, "page {}", index + 1);
    }
    let parsed = check(&fixture);
    for (number, page) in (1..).zip(parsed.pages()) {
        let content = ascii(parsed.contents(page));
        assert!(content.contains(&format!("(Page {number} of 240) Tj")));
    }
}

#[test]
fn the_text_image_and_vector_pages_draw_only_their_kind() {
    let text = text_page();
    let parsed = check(&text);
    let content = ascii(parsed.contents(parsed.pages()[0]));
    assert_eq!(content.matches(" Tj ET").count(), 31);
    assert!(!content.contains(" re f") && !content.contains(" Do"));

    let images = image_only();
    let parsed = check(&images);
    assert_eq!(images.pages.len(), 2);
    assert!(!images.bytes.windows(5).any(|w| w == b"/Font"));
    for page in parsed.pages() {
        let content = ascii(parsed.contents(page));
        assert!(content.ends_with(" cm /Im1 Do Q\n"));
        assert!(!content.contains("BT") && !content.contains(" re "));
    }
    let image = parsed
        .objects
        .iter()
        .find_map(|(number, body)| match body {
            Body::Stream { dict, .. } if dict.contains("/Subtype /Image") => Some(*number),
            _ => None,
        })
        .expect("the picture");
    assert!(parsed.dict(image).contains("/Width 96 /Height 64"));
    assert_eq!(parsed.data(image).len(), 96 * 64 * 3);

    let vector = vector_page();
    let parsed = check(&vector);
    let content = ascii(parsed.contents(parsed.pages()[0]));
    for operator in [" re f\n", " c S\n", " l S\n", " c b\n", "[12 6] 0 d"] {
        assert!(content.contains(operator), "{operator}");
    }
    assert!(!content.contains("BT") && !content.contains(" Do"));
    assert!(!vector.bytes.windows(8).any(|w| w == b"/XObject"));
}

#[test]
fn the_encrypted_document_opens_only_with_its_password() {
    let bytes = encrypted();
    let parsed = parse(&bytes);
    let encryption = reference(parsed.trailer, "/Encrypt").expect("an encryption dictionary");
    let lock = lock();
    assert_eq!(parsed.dict(encryption), lock.dictionary());
    assert!(parsed.trailer.contains(&lock.id_entry()));
    assert!(lock.opens_with(b"secret"));
    let wrong: [&[u8]; 4] = [b"", b"Secret", b"secret ", b"owner"];
    for wrong in wrong {
        assert!(!lock.opens_with(wrong));
    }
    // The text is only readable after decryption with the object's key.
    assert!(find(&bytes, b"This page is locked").is_none());
    let contents = reference(parsed.dict(parsed.pages()[0]), "/Contents").unwrap();
    let plain = crypt::rc4(&lock.key_for(contents), parsed.data(contents));
    assert!(find(&plain, b"(This page is locked) Tj").is_some());
}

#[test]
fn each_damaged_document_is_broken_as_named() {
    let not_pdf = damaged(Damage::NotPdf);
    assert!(!not_pdf.starts_with(b"%PDF"));

    let truncated = damaged(Damage::Truncated);
    assert_eq!(truncated.len(), 32);
    assert!(text_page().bytes.starts_with(&truncated));
    assert!(find(&truncated, b"/Pages").is_none());

    let empty = damaged(Damage::NoPages);
    let parsed = parse(&empty);
    assert!(parsed.pages().is_empty());
    assert!(parsed.dict(parsed.root()).contains("/Kids [] /Count 0 "));

    let missing = damaged(Damage::MissingPageTree);
    let parsed = parse(&missing);
    let catalog = reference(parsed.trailer, "/Root").unwrap();
    let tree = reference(parsed.dict(catalog), "/Pages").unwrap();
    assert!(!parsed.objects.contains_key(&tree));
}

#[test]
fn the_over_long_document_has_one_page_too_many() {
    let bytes = over_page_limit();
    let parsed = parse(&bytes);
    assert_eq!(parsed.pages().len(), MAX_PAGES as usize + 1);
    assert!(
        parsed
            .dict(parsed.root())
            .contains(&format!("/Count {} ", MAX_PAGES + 1))
    );
}

#[test]
fn every_document_is_the_same_each_time() {
    assert_eq!(mixed_geometry(), mixed_geometry());
    assert_eq!(long_mixed(), long_mixed());
    assert_eq!(encrypted(), encrypted());
}
