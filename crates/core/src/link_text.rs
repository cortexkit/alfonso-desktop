//! What the words of a link say, beside where it leads. A link's words are
//! its writer's own, so "github.com" can lead anywhere: a tip shows the
//! address, and a link whose words name another place than its own asks before
//! it opens.

use std::ops::Range;

use pulldown_cmark::{Event, Parser, Tag};
use url::{Host, Url};

use crate::links::Target;
use crate::site_icons::host::{known_name, registrable};
use crate::visible_text;

/// Whether an address may be handed to the computer to open: web pages and
/// mail alone. Whatever else a link names stays in the app or goes nowhere.
pub fn goes_out(address: &str) -> bool {
    let scheme = address.trim().split_once(':').map(|(scheme, _)| scheme);
    scheme.is_some_and(|scheme| {
        ["https", "http", "mailto"]
            .iter()
            .any(|own| scheme.eq_ignore_ascii_case(own))
    })
}

/// A link whose words name one place while it leads to another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Misled {
    says: String,
    leads: String,
    address: String,
}

impl Misled {
    /// The question a press asks first.
    pub fn question(&self) -> String {
        format!(
            "This link says {}, but it leads to {}.",
            self.says, self.leads
        )
    }

    /// The whole address, under the question.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The answer that opens it all the same.
    pub fn open(&self) -> String {
        format!("Open {}", self.leads)
    }
}

/// The answer that leaves it.
pub const CANCEL: &str = "Cancel";
pub const OPEN_LINK: &str = "Open Link";
pub const COPY_LINK: &str = "Copy Link";

/// Whether the words `text` of the web link to `href` read as an address or a
/// host's name, and that isn't where the link leads. "www." and case make no
/// difference, and neither does a part of the same site that the words leave
/// out: "example.com" may lead to `docs.example.com`, not the other way round.
pub fn misled(text: &str, href: &str) -> Option<Misled> {
    let href = href.trim();
    let url = Url::parse(href).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let leads = url.host_str()?.trim_end_matches('.').to_lowercase();
    let said = said(text)
        .into_iter()
        .find(|said| !leads_there(&said.host, &leads))?;
    if said.bare && reads_as_file(&said.written, &url) {
        return None;
    }
    Some(Misled {
        says: named(&said.written, &said.host),
        leads: named(written_host(href).unwrap_or(&leads), &leads),
        address: address(href),
    })
}

/// A host that a link's words name.
struct Said {
    /// In lower-case ASCII, as an address has it.
    host: String,
    /// As it is written.
    written: String,
    /// The words are the name alone: no scheme, no "www." and no path.
    bare: bool,
}

/// The hosts `text` names: each address in it that starts with a scheme, or
/// the one name or address that is all of it.
fn said(text: &str) -> Vec<Said> {
    // Nobody reads what isn't drawn. Turning the direction round draws the
    // letters in the other order.
    let turned = text.contains(['\u{202e}', '\u{202d}']);
    let text: String = text
        .chars()
        .filter(|c| c.is_whitespace() || visible_text::shows(*c))
        .collect();
    let mut readings = vec![text.clone()];
    if turned {
        readings.push(text.chars().rev().collect());
    }
    let edge = |c: char| {
        matches!(
            c,
            '"' | '\'' | '`' | '(' | ')' | '[' | ']' | '<' | '>' | '.' | ',' | ';' | ':'
        ) || matches!(c, '!' | '…' | '“' | '”' | '‘' | '’' | '«' | '»' | '→')
    };
    let mut found = Vec::new();
    for reading in &readings {
        let words: Vec<&str> = reading
            .split_whitespace()
            .map(|word| word.trim_matches(edge))
            .filter(|word| !word.is_empty())
            .collect();
        for word in &words {
            let lower = word.to_ascii_lowercase();
            let address = lower.starts_with("https://") || lower.starts_with("http://");
            if address {
                found.extend(said_by(word, false));
            } else if words.len() == 1 {
                found.extend(said_by(&format!("http://{word}"), true));
            }
        }
    }
    found
}

/// The host the address `word` reads as. `added` says that the words had no
/// scheme, so they have to look like a host's name.
fn said_by(word: &str, added: bool) -> Option<Said> {
    let rest = word.split_once("://")?.1;
    let name = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    // What stands before an "@" is nobody's host to a browser, but it is what
    // a person reads: `https://github.com@elsewhere.example`.
    let (written, before) = match name.split_once('@') {
        Some(_) if added => return None,
        Some((before, _)) => (before.split(':').next().unwrap_or(before), true),
        None => (name.split(':').next().unwrap_or(name), false),
    };
    let host = match Host::parse(written).ok()? {
        Host::Domain(host) => host.trim_end_matches('.').to_owned(),
        Host::Ipv4(host) => host.to_string(),
        Host::Ipv6(_) => return None,
    };
    let www = host.starts_with("www.");
    // A name of one word, or one with an ending no site has, such as a field
    // in code (`order.amount`), is no address by itself.
    if (added || before) && !(host.contains('.') && (www || known_name(&host))) {
        return None;
    }
    Some(Said {
        host,
        written: visible_text::confirmation(&written.to_lowercase()),
        bare: added && !www && rest == written,
    })
}

fn leads_there(said: &str, leads: &str) -> bool {
    let bare = |host: &str| host.strip_prefix("www.").unwrap_or(host).to_owned();
    let (said, leads) = (bare(said), bare(leads));
    said == leads
        || leads.ends_with(&format!(".{said}"))
            && registrable(&said).is_some()
            && registrable(&said) == registrable(&leads)
}

/// Endings that both files and sites have.
const FILES: &[&str] = &["cc", "md", "mov", "pl", "ps", "py", "rs", "sh", "so", "zip"];

/// Whether `name`, the whole of a link's words, reads as a file: `README.md`,
/// or the name the link's own path ends with.
fn reads_as_file(name: &str, url: &Url) -> bool {
    let Some((stem, ending)) = name.rsplit_once('.') else {
        return false;
    };
    let ends_so = url
        .path_segments()
        .and_then(|mut parts| parts.next_back())
        .is_some_and(|last| last.eq_ignore_ascii_case(name));
    FILES.contains(&ending) && (ends_so || matches!(stem, "readme" | "changelog" | "license"))
}

/// The host in `href` as it is written, in lower case.
fn written_host(href: &str) -> Option<&str> {
    let rest = href.split_once("://")?.1;
    let name = rest.split(['/', '?', '#', '\\']).next()?;
    let name = name.rsplit('@').next()?;
    Some(name.split(':').next().unwrap_or(name)).filter(|name| !name.is_empty())
}

/// `written`, with its ASCII form beside it when that is another: letters of
/// two alphabets can look the same.
fn named(written: &str, host: &str) -> String {
    let written = visible_text::confirmation(&written.to_lowercase());
    if written.trim_end_matches('.') == host {
        written
    } else {
        format!("{written} ({host})")
    }
}

/// `href` as a person can read it, whole.
fn address(href: &str) -> String {
    visible_text::confirmation(href.trim())
}

/// What the tip of a link says: where `target`, which `href` names, leads.
/// `name` gives what the app calls the ask, the artifact or the work with an
/// id. None where the link leads nowhere, or to something without a name yet.
pub fn tip(href: &str, target: &Target, name: impl Fn(&str) -> Option<String>) -> Option<String> {
    let tip = match target {
        Target::Web(_) => {
            let shown = address(href);
            let host = Url::parse(href.trim()).ok();
            let host = host.as_ref().and_then(Url::host_str);
            match (host, written_host(href)) {
                (Some(host), Some(written)) if !written.eq_ignore_ascii_case(host) => {
                    format!("{shown}\n{host}")
                }
                _ => shown,
            }
        }
        Target::File {
            path,
            line,
            last_line,
        } => {
            let path = visible_text::folder(path);
            match (line, last_line) {
                (Some(line), Some(last)) if last > line => {
                    format!("{path}, lines {line} to {last}")
                }
                (Some(line), _) => format!("{path}, line {line}"),
                (None, _) => path,
            }
        }
        Target::Ask(id) | Target::Artifact(id) | Target::Work(id) => {
            visible_text::confirmation(name(id)?.lines().next()?.trim())
        }
        Target::Other => return None,
    };
    Some(breaks(&tip))
}

/// How many letters may follow one another before a line may break.
const RUN: usize = 24;

/// `tip` with places to break in it, so that a long address wraps instead of
/// being cut. The marks take no room and show nothing.
fn breaks(tip: &str) -> String {
    let mut shown = String::with_capacity(tip.len() + tip.len() / 8);
    let mut run = 0;
    for c in tip.chars() {
        shown.push(c);
        run += 1;
        if c.is_whitespace() {
            run = 0;
        } else if matches!(c, '/' | '\\' | '?' | '&' | '=' | '#' | '-' | '_') || run >= RUN {
            shown.push('\u{200b}');
            run = 0;
        }
    }
    shown
}

/// Whether the words `text` of a link already are the address `href`, so that
/// a tip would only say them again.
pub fn says_all(text: &str, href: &str) -> bool {
    let bare = |value: &str| -> String {
        let value: String = value.chars().filter(|c| visible_text::shows(*c)).collect();
        value.trim().trim_end_matches('/').to_owned()
    };
    // An address in letters of another alphabet has more to say than it shows.
    href.is_ascii() && bare(text) == bare(href)
}

/// The characters in the code of the Markdown `source` that turn the direction
/// of the words round, each with the code that shows it. Code runs in the order
/// it is stored in, so it has to read in that order too. Prose keeps them:
/// some languages are written with them.
pub fn turned_in_code(source: &str) -> Vec<(Range<usize>, String)> {
    let turns = |c: char| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    if !source.contains(turns) {
        return Vec::new();
    }
    let mut found = Vec::new();
    for (event, code) in Parser::new(source).into_offset_iter() {
        if !matches!(event, Event::Code(_) | Event::Start(Tag::CodeBlock(_))) {
            continue;
        }
        for (at, c) in source[code.clone()]
            .char_indices()
            .filter(|(_, c)| turns(*c))
        {
            let start = code.start + at;
            let shown = visible_text::confirmation(c.encode_utf8(&mut [0; 4]));
            found.push((start..start + c.len_utf8(), shown));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks(text: &str, href: &str) -> Option<String> {
        misled(text, href).map(|misled| misled.question())
    }

    #[test]
    fn a_link_that_names_another_site_asks_with_both_names() {
        let misled = misled("github.com/login", "https://evil.example/login?next=%2F").unwrap();
        assert_eq!(
            misled.question(),
            "This link says github.com, but it leads to evil.example."
        );
        assert_eq!(misled.address(), "https://evil.example/login?next=%2F");
        assert_eq!(misled.open(), "Open evil.example");
    }

    #[test]
    fn words_that_name_another_place_are_told_from_words_that_do_not() {
        for (text, href) in [
            ("github.com", "https://github.com.evil.example/"),
            ("https://github.com/login", "https://evil.example/"),
            ("HTTPS://GitHub.com", "https://evil.example/"),
            ("www.github.com", "https://evil.example/"),
            ("docs.example.org", "https://example.org/"),
            ("co.uk", "https://example.co.uk/"),
            ("\u{201c}github.com\u{201d}", "https://evil.example/"),
            (
                "Sign in at https://github.com/login",
                "https://evil.example/",
            ),
            // Letters that aren't drawn, and letters drawn the other way round.
            ("git\u{200b}hub.com", "https://evil.example/"),
            ("\u{202e}moc.buhtig\u{202c}", "https://evil.example/"),
            // What stands before the "@" is no host.
            ("github.com", "https://github.com@evil.example/"),
            (
                "https://github.com@evil.example/",
                "https://github.com@evil.example/",
            ),
            ("https://192.0.2.1", "https://192.0.2.2/"),
            // Named after a site in the path only.
            ("github.com", "https://evil.example/github.com"),
        ] {
            assert!(asks(text, href).is_some(), "{text:?} -> {href}");
        }
        for (text, href) in [
            ("github.com", "https://github.com/login"),
            ("GitHub.com", "https://www.github.com/"),
            ("www.github.com", "https://github.com/"),
            ("example.org", "https://docs.example.org/en"),
            ("https://docs.example.org/en", "https://docs.example.org/en"),
            ("the docs", "https://evil.example/"),
            ("GitHub", "https://evil.example/"),
            ("README.md", "https://github.com/a/b/blob/main/README.md"),
            ("README.md", "https://github.com/a/b"),
            ("main.rs", "https://github.com/a/b/blob/main/main.rs#L4"),
            ("order.amount", "https://github.com/a/b"),
            ("v1.2.3", "https://github.com/a/b/releases"),
            ("192.0.2.1", "https://192.0.2.2/"),
            ("zoe@example.com", "https://github.com/zoe"),
            ("github.com", "/fixture/notes.md"),
            ("github.com", "art_1234567890abcdef"),
        ] {
            assert_eq!(asks(text, href), None, "{text:?} -> {href}");
        }
    }

    #[test]
    fn a_name_in_other_letters_shows_its_ascii_form_beside_it() {
        // The first letter is a Cyrillic one.
        assert_eq!(
            asks("\u{430}.example.com", "https://a.example.com/"),
            Some(
                "This link says \u{430}.example.com (xn--80a.example.com), but it leads to a.example.com."
                    .into()
            )
        );
        assert_eq!(
            asks("a.example.com", "https://\u{430}.example.com/"),
            Some(
                "This link says a.example.com, but it leads to \u{430}.example.com (xn--80a.example.com)."
                    .into()
            )
        );
        let href = "https://\u{430}.example.com/";
        assert_eq!(
            tip(href, &crate::links::target(href), |_| None)
                .unwrap()
                .replace('\u{200b}', ""),
            "https://\u{430}.example.com/\nxn--80a.example.com"
        );
    }

    #[test]
    fn a_tip_says_where_a_link_leads_whole_and_with_nothing_hidden() {
        let tip = |href: &str| {
            tip(href, &crate::links::target(href), |id| {
                (id == "art_1234567890abcdef").then(|| "Season report\nsecond line".into())
            })
            .map(|tip| tip.replace('\u{200b}', ""))
        };
        assert_eq!(
            tip("https://evil.example/login").as_deref(),
            Some("https://evil.example/login")
        );
        assert_eq!(
            tip("https://evil.example/\u{202e}moc").as_deref(),
            Some(r"https://evil.example/\u{202E}moc")
        );
        assert_eq!(
            tip("/fixture/invoice%E2%80%AEfdp.jar").as_deref(),
            Some(r"/fixture/invoice\u{202E}fdp.jar")
        );
        assert_eq!(
            tip("/fixture/a.rs:12").as_deref(),
            Some("/fixture/a.rs, line 12")
        );
        assert_eq!(
            tip("art_1234567890abcdef").as_deref(),
            Some("Season report")
        );
        assert_eq!(tip("art_00000000000000ff"), None);
        assert_eq!(tip("javascript:alert(1)"), None);
    }

    #[test]
    fn a_long_address_in_a_tip_can_break_anywhere() {
        let href = format!("https://evil.example/{}", "a".repeat(200));
        let tip = tip(&href, &crate::links::target(&href), |_| None).unwrap();
        assert!(
            tip.split('\u{200b}')
                .all(|part| part.chars().count() <= RUN)
        );
        assert_eq!(tip.replace('\u{200b}', ""), href);
    }

    #[test]
    fn code_shows_what_turns_its_order_round_and_prose_keeps_it() {
        let source = "\u{202b}prose\u{202c} `a\u{202e}b`\n\n```sh\nrm \u{2066}x\u{2069}\n```\n";
        let mut shown = source.to_owned();
        for (range, mark) in turned_in_code(source).into_iter().rev() {
            shown.replace_range(range, &mark);
        }
        assert_eq!(
            shown,
            "\u{202b}prose\u{202c} `a\\u{202E}b`\n\n```sh\nrm \\u{2066}x\\u{2069}\n```\n"
        );
        assert!(turned_in_code("```\nplain\n```").is_empty());
    }

    #[test]
    fn only_web_pages_and_mail_go_out() {
        for address in [
            "https://a.example",
            "HTTP://a.example",
            "mailto:zoe@example.com",
        ] {
            assert!(goes_out(address), "{address}");
        }
        for address in [
            "javascript:alert(1)",
            "file:///etc/hosts",
            "data:text/html,a",
            "vscode://a.example/a",
            "ms-msdt:/id",
            "/fixture/a",
            "",
        ] {
            assert!(!goes_out(address), "{address}");
        }
    }
}
