//! Where a website's front page names its icon: a `<link>` in its head
//! whose `rel` is `icon`, `shortcut icon` or `apple-touch-icon`.
//!
//! The page is read with a small scanner rather than a full HTML parser: it
//! looks at tags only until the head ends (or the body begins), skips
//! comments and what scripts and styles hold, and reads each `<link>`'s
//! attributes, quoted or not.

use url::Url;

/// The icons `page` names, in the order it names them, each resolved
/// against `base`, the address the page was finally read from. Links that
/// don't resolve to an address are left out; whether a request may go to
/// one is the caller's rule.
pub fn icon_links(page: &[u8], base: &Url) -> Vec<Url> {
    let page = String::from_utf8_lossy(page);
    let mut found = Vec::new();
    let mut rest: &str = &page;
    while let Some(open) = rest.find('<') {
        rest = &rest[open + 1..];
        if let Some(after) = rest.strip_prefix("!--") {
            rest = after.find("-->").map_or("", |end| &after[end + 3..]);
            continue;
        }
        let name_end = rest
            .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
            .unwrap_or(rest.len());
        let name = rest[..name_end].to_ascii_lowercase();
        let Some((attributes, after)) = tag_body(&rest[name_end..]) else {
            break;
        };
        rest = after;
        match name.as_str() {
            "/head" | "body" => break,
            "script" | "style" | "noscript" | "template" | "title" => {
                // Their contents are text, never tags: skip to the close.
                let close = format!("</{name}");
                rest = find_ignoring_case(rest, &close).map_or("", |at| &rest[at..]);
            }
            "link" => {
                let attributes = attributes_of(attributes);
                let value = |key: &str| {
                    attributes
                        .iter()
                        .find(|(name, _)| name == key)
                        .map(|(_, value)| value.as_str())
                };
                if value("rel").is_some_and(names_icon)
                    && let Some(href) = value("href").map(str::trim).filter(|h| !h.is_empty())
                    && let Ok(url) = base.join(&decode_entities(href))
                {
                    found.push(url);
                }
            }
            _ => {}
        }
    }
    found
}

/// Whether a `rel` value names an icon: its words hold `icon` (so
/// `shortcut icon` too), or `apple-touch-icon`.
fn names_icon(rel: &str) -> bool {
    rel.split_ascii_whitespace().any(|word| {
        word.eq_ignore_ascii_case("icon") || word.eq_ignore_ascii_case("apple-touch-icon")
    })
}

/// A tag's attributes up to its closing `>`, which quoted values may hold,
/// and what follows it. None when the page ends inside the tag.
fn tag_body(rest: &str) -> Option<(&str, &str)> {
    let mut quote = None;
    for (at, c) in rest.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some((&rest[..at], &rest[at + 1..])),
            _ => {}
        }
    }
    None
}

/// The attributes written in a tag, names in lowercase.
fn attributes_of(mut text: &str) -> Vec<(String, String)> {
    let mut attributes = Vec::new();
    loop {
        text = text.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        if text.is_empty() {
            return attributes;
        }
        let name_end = text
            .find(|c: char| c.is_ascii_whitespace() || c == '=' || c == '/')
            .unwrap_or(text.len());
        let name = text[..name_end].to_ascii_lowercase();
        text = text[name_end..].trim_start();
        let value = if let Some(after) = text.strip_prefix('=') {
            let after = after.trim_start();
            match after.chars().next() {
                Some(quote @ ('"' | '\'')) => {
                    let inner = &after[1..];
                    let end = inner.find(quote).unwrap_or(inner.len());
                    text = inner.get(end + 1..).unwrap_or("");
                    inner[..end].to_owned()
                }
                _ => {
                    let end = after
                        .find(|c: char| c.is_ascii_whitespace())
                        .unwrap_or(after.len());
                    text = &after[end..];
                    after[..end].to_owned()
                }
            }
        } else {
            String::new()
        };
        if name.is_empty() {
            // A stray character: step over it.
            text = text.get(1..).unwrap_or("");
            continue;
        }
        attributes.push((name, value));
    }
}

fn find_ignoring_case(haystack: &str, needle: &str) -> Option<usize> {
    haystack
        .as_bytes()
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

/// The few character references an address in an attribute uses.
fn decode_entities(text: &str) -> String {
    text.replace("&amp;", "&")
        .replace("&#38;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}
