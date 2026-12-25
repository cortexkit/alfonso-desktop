//! Which answers count as an icon: at most [`ICON_LIMIT`](super::ICON_LIMIT)
//! bytes, and PNG, ICO, JPEG or SVG by what the bytes themselves begin with
//! (a website's word for the type is often wrong, and an error page is
//! often sent as if it were the icon).

/// An icon file's format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Ico,
    Jpeg,
    Svg,
}

/// Why an answer isn't taken as an icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unusable {
    Empty,
    TooLarge,
    NotAnIcon,
}

impl std::fmt::Display for Unusable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Empty => "the icon was empty",
            Self::TooLarge => "the icon was larger than 256 KiB",
            Self::NotAnIcon => "the answer was not a PNG, ICO, JPEG or SVG picture",
        })
    }
}

/// The format of `bytes`, when they may be taken as an icon.
pub fn usable(bytes: &[u8]) -> Result<Format, Unusable> {
    if bytes.is_empty() {
        return Err(Unusable::Empty);
    }
    if bytes.len() > super::ICON_LIMIT {
        return Err(Unusable::TooLarge);
    }
    sniff(bytes).ok_or(Unusable::NotAnIcon)
}

/// The format `bytes` begin with, of the four taken.
pub fn sniff(bytes: &[u8]) -> Option<Format> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(Format::Png);
    }
    // An ICO file's header: reserved zero, type 1 (icon), then a count of
    // images, which can't be zero.
    if bytes.len() >= 6 && bytes[..4] == [0, 0, 1, 0] && bytes[4..6] != [0, 0] {
        return Some(Format::Ico);
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some(Format::Jpeg);
    }
    is_svg(bytes).then_some(Format::Svg)
}

/// Whether `bytes` are an SVG document: after a byte order mark, white
/// space, an XML declaration, comments and a doctype, the first element is
/// `<svg`.
fn is_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(4096)];
    // The first 4 KiB may end inside a character: what comes before it.
    let Ok(text) = std::str::from_utf8(head)
        .or_else(|error| std::str::from_utf8(&head[..error.valid_up_to()]))
    else {
        return false;
    };
    let mut rest = text.trim_start_matches('\u{feff}');
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix("<?") {
            let Some(end) = after.find("?>") else {
                return false;
            };
            rest = &after[end + 2..];
        } else if let Some(after) = rest.strip_prefix("<!--") {
            let Some(end) = after.find("-->") else {
                return false;
            };
            rest = &after[end + 3..];
        } else if rest
            .get(..9)
            .is_some_and(|start| start.eq_ignore_ascii_case("<!doctype"))
        {
            let Some(end) = rest.find('>') else {
                return false;
            };
            rest = &rest[end + 1..];
        } else {
            return rest.strip_prefix("<svg").is_some_and(|after| {
                after.starts_with(|c: char| c.is_ascii_whitespace() || c == '>')
            });
        }
    }
}
