use std::cell::RefCell;
use std::net::{IpAddr, SocketAddr};

use url::Url;

use super::body::{Format, Unusable, usable};
use super::find::{Found, Request, Response, find};
use super::host::{
    Refusal, allowed_address, allowed_name, checked_addresses, redirect_allowed, registrable,
    same_site, website,
};
use super::links::icon_links;
use super::queue::Queue;
use super::record::{FOUND_FOR_MS, MISSED_FOR_MS, Outcome, Record, file_names};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
const HTML: &[u8] = b"<!doctype html><html><head><title>Not found</title></head></html>";

fn url(text: &str) -> Url {
    Url::parse(text).unwrap()
}

/// Runs `future`, whose stand-in requests are all answered at once.
fn now<T>(future: impl std::future::Future<Output = T>) -> T {
    use std::task::{Context, Poll, Waker};
    let mut future = std::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("a stand-in answers at once"),
    }
}

/// What a stand-in answers an address with: its status, its body and,
/// after a redirect, where the answer finally came from; or why the request
/// failed.
type Answer = Result<(u16, Vec<u8>, Option<&'static str>), &'static str>;

/// A stand-in website: each address it knows answers with its status,
/// body and, for a redirect, where the answer finally came from. Every
/// request is recorded.
struct Site {
    answers: Vec<(&'static str, Answer)>,
    asked: RefCell<Vec<String>>,
}

impl Site {
    fn new(answers: Vec<(&'static str, Answer)>) -> Self {
        Self {
            answers,
            asked: RefCell::default(),
        }
    }

    fn find(&self, host: &str) -> Found {
        now(find(host, |request: Request| {
            self.asked.borrow_mut().push(request.url.to_string());
            let answer = self
                .answers
                .iter()
                .find(|(at, _)| *at == request.url.as_str())
                .map(|(_, answer)| answer.clone())
                .unwrap_or(Ok((404, HTML.to_vec(), None)));
            std::future::ready(
                answer
                    .map_err(str::to_owned)
                    .map(|(status, mut body, moved)| {
                        let cut = body.len() > request.limit;
                        body.truncate(request.limit);
                        Response {
                            url: moved.map_or(request.url, url),
                            status,
                            body,
                            cut,
                        }
                    }),
            )
        }))
    }

    fn asked(&self) -> Vec<String> {
        self.asked.borrow().clone()
    }
}

fn page(head: &str) -> Vec<u8> {
    format!("<!doctype html><html><head>{head}</head><body></body></html>").into_bytes()
}

fn icon(at: &str) -> Found {
    Found::Icon {
        url: url(at),
        format: Format::Png,
        bytes: PNG.to_vec(),
    }
}

#[test]
fn site_icons_ask_only_public_https_names() {
    assert_eq!(
        website("app.example.com").as_deref(),
        Some("app.example.com")
    );
    assert_eq!(
        website("https://WWW.Example.org/login?next=1").as_deref(),
        Some("www.example.org")
    );
    assert_eq!(
        website(" api.example.com. ").as_deref(),
        Some("api.example.com")
    );
    for refused in [
        "http://www.example.org",
        "ftp://files.example.com",
        "https://example.com:8443",
        "https://person:secret@example.com",
        "203.0.113.7",
        "https://203.0.113.7/",
        "[2001:db8::1]",
        "https://[::1]/",
        "0x7f.1",
        "127.1",
        "2130706433",
        "localhost",
        "https://localhost/",
        "app.localhost",
        "printer.local",
        "build.internal",
        "nas.lan",
        "router.home.arpa",
        "intranet",
        "*.example.com",
        "",
    ] {
        assert_eq!(website(refused), None, "{refused}");
    }
    assert!(allowed_name("x.test"));
    assert!(!allowed_name("a/b.example.com"));
    assert!(!allowed_name(".."));
}

#[test]
fn site_icons_connect_only_to_public_addresses() {
    for refused in [
        "127.0.0.1",
        "10.1.2.3",
        "172.20.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "100.100.100.100",
        "0.0.0.0",
        "0.1.2.3",
        "255.255.255.255",
        "224.0.0.1",
        "::1",
        "::",
        "fe80::1",
        "fd12:3456::1",
        "fc00::1",
        "::ffff:192.168.0.1",
        "ff02::1",
    ] {
        assert!(!allowed_address(refused.parse().unwrap()), "{refused}");
    }
    for allowed in [
        "93.184.216.34",
        "1.1.1.1",
        "2606:4700::1111",
        "::ffff:1.1.1.1",
    ] {
        assert!(allowed_address(allowed.parse().unwrap()), "{allowed}");
    }
}

/// A public name that looks up to one address on this computer's own
/// network is refused whole, even when its other addresses are public: a
/// request may connect only to an address that was checked.
#[test]
fn site_icons_refuse_a_name_that_resolves_to_a_private_address() {
    let ip = |address: SocketAddr| address.ip();
    let at = |text: &str| SocketAddr::new(text.parse::<IpAddr>().unwrap(), 443);
    assert_eq!(
        checked_addresses([at("93.184.216.34"), at("10.0.0.5")], ip),
        Err(Refusal::PrivateAddress)
    );
    assert_eq!(
        checked_addresses([at("fd00::5")], ip),
        Err(Refusal::PrivateAddress)
    );
    assert_eq!(
        checked_addresses(Vec::<SocketAddr>::new(), ip),
        Err(Refusal::NoAddress)
    );
    assert_eq!(
        checked_addresses([at("93.184.216.34"), at("2606:4700::1111")], ip),
        Ok(vec![at("93.184.216.34"), at("2606:4700::1111")])
    );
}

#[test]
fn site_icons_stay_on_the_registrable_domain() {
    assert_eq!(
        registrable("api.example.com").as_deref(),
        Some("example.com")
    );
    assert_eq!(
        registrable("www.example.co.uk").as_deref(),
        Some("example.co.uk")
    );
    assert_eq!(registrable("co.uk"), None);
    assert!(same_site("app.example.com", "example.com"));
    assert!(!same_site("unrelated.co.uk", "example.co.uk"));
    let from = url("https://api.example.com/");
    assert!(redirect_allowed(&from, &url("https://www.example.com/")));
    assert!(!redirect_allowed(&from, &url("http://www.example.com/")));
    assert!(!redirect_allowed(&from, &url("https://example.org/")));
    assert!(!redirect_allowed(&from, &url("https://localhost/")));
}

#[test]
fn site_icons_read_the_first_icon_link_of_the_head() {
    let base = url("https://www.example.com/start/here");
    let found = |head: &str| -> Vec<String> {
        icon_links(&page(head), &base)
            .into_iter()
            .map(String::from)
            .collect()
    };
    // A relative address is resolved against where the page came from.
    assert_eq!(
        found(r#"<link rel="icon" href="img/fav.png">"#),
        ["https://www.example.com/start/img/fav.png"]
    );
    assert_eq!(
        found(r#"<LINK HREF='/f.ico' REL='Shortcut Icon'/>"#),
        ["https://www.example.com/f.ico"]
    );
    assert_eq!(
        found(r#"<link rel=apple-touch-icon href=//cdn.example.com/t.png>"#),
        ["https://cdn.example.com/t.png"]
    );
    assert_eq!(
        found(r#"<link rel="icon" href="/i.png?a=1&amp;b=2">"#),
        ["https://www.example.com/i.png?a=1&b=2"]
    );
    // In order, and only icons: a stylesheet, a Safari mask, a link in a
    // comment or a script, and one past the head are not.
    assert_eq!(
        found(concat!(
            r#"<link rel="stylesheet" href="/s.css"><link rel="mask-icon" href="/m.svg">"#,
            r#"<!-- <link rel="icon" href="/old.png"> -->"#,
            r#"<script>document.write('<link rel="icon" href="/js.png">')</script>"#,
            r#"<link rel="apple-touch-icon" href="/touch.png"><link rel="icon" href="/second.png">"#,
        )),
        [
            "https://www.example.com/touch.png",
            "https://www.example.com/second.png"
        ]
    );
    assert_eq!(
        icon_links(
            br#"<html><head></head><body><link rel="icon" href="/late.png"></body>"#,
            &base
        ),
        Vec::<Url>::new()
    );
    // None found.
    assert!(found(r#"<meta charset="utf-8"><title>Hi</title>"#).is_empty());
    assert!(found(r#"<link rel="icon">"#).is_empty());
}

/// An icon on another part of the same website (its own image server)
/// is fetched; the address resolved from the page counts, not how the
/// link was written.
#[test]
fn site_icons_follow_a_link_within_the_registrable_domain() {
    let site = Site::new(vec![
        (
            "https://www.example.com/",
            Ok((
                200,
                page(r#"<link rel="icon" href="//static.example.com/i.png">"#),
                None,
            )),
        ),
        (
            "https://static.example.com/i.png",
            Ok((200, PNG.to_vec(), None)),
        ),
    ]);
    assert_eq!(
        site.find("www.example.com"),
        icon("https://static.example.com/i.png")
    );
}

#[test]
fn site_icons_take_the_page_link_first() {
    let site = Site::new(vec![
        (
            "https://www.example.com/",
            Ok((200, page(r#"<link rel="icon" href="/brand.png">"#), None)),
        ),
        (
            "https://www.example.com/brand.png",
            Ok((200, PNG.to_vec(), None)),
        ),
    ]);
    assert_eq!(
        site.find("www.example.com"),
        icon("https://www.example.com/brand.png")
    );
    assert_eq!(
        site.asked(),
        [
            "https://www.example.com/",
            "https://www.example.com/brand.png"
        ]
    );
}

#[test]
fn site_icons_fall_back_to_favicon_then_the_registrable_domain() {
    // No link: the host's favicon.ico.
    let site = Site::new(vec![
        ("https://app.example.com/", Ok((200, page(""), None))),
        (
            "https://app.example.com/favicon.ico",
            Ok((200, PNG.to_vec(), None)),
        ),
    ]);
    assert_eq!(
        site.find("app.example.com"),
        icon("https://app.example.com/favicon.ico")
    );
    // A link that isn't an icon (an error page), one a request may not go
    // to, or one on another website, gives way to favicon.ico too: nothing
    // is asked of the other website.
    let site = Site::new(vec![
        (
            "https://app.example.com/",
            Ok((
                200,
                page(concat!(
                    r#"<link rel="icon" href="https://icons.tracker.example.net/a.png">"#,
                    r#"<link rel="icon" href="//cdn.example.org/a.png">"#,
                    r#"<link rel="icon" href="http://app.example.com/plain.png">"#,
                    r#"<link rel="icon" href="https://192.0.2.1/x.png">"#,
                    r#"<link rel="icon" href="/missing.png">"#,
                )),
                None,
            )),
        ),
        (
            "https://app.example.com/favicon.ico",
            Ok((200, PNG.to_vec(), None)),
        ),
    ]);
    assert_eq!(
        site.find("app.example.com"),
        icon("https://app.example.com/favicon.ico")
    );
    assert_eq!(
        site.asked(),
        [
            "https://app.example.com/",
            "https://app.example.com/missing.png",
            "https://app.example.com/favicon.ico"
        ]
    );
    // Nothing on the host: its registrable domain, once, and never above.
    let site = Site::new(vec![
        (
            "https://example.co.uk/",
            Ok((200, page(r#"<link rel="icon" href="/e.png">"#), None)),
        ),
        ("https://example.co.uk/e.png", Ok((200, PNG.to_vec(), None))),
    ]);
    assert_eq!(
        site.find("deep.api.example.co.uk"),
        icon("https://example.co.uk/e.png")
    );
    assert_eq!(
        site.asked(),
        [
            "https://deep.api.example.co.uk/",
            "https://deep.api.example.co.uk/favicon.ico",
            "https://example.co.uk/",
            "https://example.co.uk/e.png"
        ]
    );
    // A host that is its own registrable domain is asked once.
    let site = Site::new(Vec::new());
    assert_eq!(site.find("example.com"), Found::None);
    assert_eq!(
        site.asked(),
        ["https://example.com/", "https://example.com/favicon.ico"]
    );
}

#[test]
fn site_icons_end_as_none_or_failed() {
    // Every place answered without an icon.
    let site = Site::new(Vec::new());
    assert_eq!(site.find("api.example.com"), Found::None);
    assert_eq!(site.asked().len(), 4);
    // A request that failed says why.
    let site = Site::new(vec![(
        "https://api.example.com/",
        Err("the name points into this computer or its own network"),
    )]);
    assert_eq!(
        site.find("api.example.com"),
        Found::Failed("the name points into this computer or its own network".into())
    );
    // An answer that came from another website, after a redirect, is
    // refused even when whatever ran the request followed it.
    let site = Site::new(vec![(
        "https://api.example.com/favicon.ico",
        Ok((
            200,
            PNG.to_vec(),
            Some("https://tracker.example.net/favicon.ico"),
        )),
    )]);
    assert!(matches!(site.find("api.example.com"), Found::Failed(_)));
    // A redirect within the registrable domain is followed.
    let site = Site::new(vec![(
        "https://api.example.com/favicon.ico",
        Ok((
            200,
            PNG.to_vec(),
            Some("https://static.example.com/favicon.ico"),
        )),
    )]);
    assert_eq!(
        site.find("api.example.com"),
        icon("https://static.example.com/favicon.ico")
    );
}

#[test]
fn site_icons_take_only_small_png_ico_jpeg_or_svg() {
    assert_eq!(usable(PNG), Ok(Format::Png));
    assert_eq!(usable(&[0, 0, 1, 0, 1, 0, 16, 16]), Ok(Format::Ico));
    assert_eq!(usable(&[0xff, 0xd8, 0xff, 0xe0]), Ok(Format::Jpeg));
    assert_eq!(
        usable(b"\xef\xbb\xbf<?xml version=\"1.0\"?>\n<!-- logo -->\n<!DOCTYPE svg>\n<svg xmlns=\"http://www.w3.org/2000/svg\"/>"),
        Ok(Format::Svg)
    );
    assert_eq!(usable(b""), Err(Unusable::Empty));
    assert_eq!(usable(HTML), Err(Unusable::NotAnIcon));
    assert_eq!(usable(b"GIF89a"), Err(Unusable::NotAnIcon));
    assert_eq!(usable(b"<svgfoo/>"), Err(Unusable::NotAnIcon));
    assert_eq!(usable(&[0, 0, 1, 0, 0, 0]), Err(Unusable::NotAnIcon));
    let mut largest = PNG.to_vec();
    largest.resize(super::ICON_LIMIT, 0);
    assert_eq!(usable(&largest), Ok(Format::Png));
    largest.push(0);
    assert_eq!(usable(&largest), Err(Unusable::TooLarge));
    // An icon whose answer went past the limit is never taken, cut short.
    let mut big = PNG.to_vec();
    big.resize(super::ICON_LIMIT + 1, 0);
    let site = Site::new(vec![(
        "https://example.com/favicon.ico",
        Ok((200, big, None)),
    )]);
    assert_eq!(site.find("example.com"), Found::None);
}

#[test]
fn site_icons_are_kept_thirty_days_and_misses_seven() {
    let day = 24 * 60 * 60 * 1000;
    let at = 1_700_000_000_000;
    let found = Record {
        fetched_at_ms: at,
        outcome: Outcome::Found,
    };
    assert!(!found.due(at + 29 * day));
    assert!(found.due(at + 30 * day));
    assert_eq!(FOUND_FOR_MS, 30 * day);
    for outcome in [Outcome::None, Outcome::Failed] {
        let missed = Record {
            fetched_at_ms: at,
            outcome,
        };
        assert!(!missed.due(at + 6 * day), "{outcome:?}");
        assert!(missed.due(at + 7 * day), "{outcome:?}");
    }
    assert_eq!(MISSED_FOR_MS, 7 * day);
    // A record from the future is due: the clock was moved back.
    assert!(found.due(at - 1));
    assert_eq!(Record::decode(&found.encode()), Some(found));
    assert_eq!(
        String::from_utf8(found.encode()).unwrap(),
        r#"{"fetched_at_ms":1700000000000,"outcome":"found"}"#
    );
    assert_eq!(Record::decode(b"{}"), None);
    // Named by the digest of the website's name, never the name itself.
    let digest = "28059829b1051f04ef03119067c0ce09e05277612890f8e0874f1d8ece1ae034";
    assert_eq!(
        file_names("App.Example.com"),
        Some((format!("{digest}.png"), format!("{digest}.json")))
    );
    assert_eq!(
        file_names("app.example.com."),
        file_names("app.example.com")
    );
    assert_ne!(file_names("con.example.com"), file_names("app.example.com"));
    assert_eq!(file_names("../x"), None);
    assert_eq!(file_names("localhost"), None);
}

#[test]
fn site_icons_download_four_at_once_and_one_per_website() {
    let mut queue = Queue::default();
    for host in [
        "a.example",
        "b.example",
        "c.example",
        "d.example",
        "e.example",
    ] {
        assert!(queue.ask(host));
    }
    assert!(!queue.ask("a.example"));
    let started: Vec<_> = std::iter::from_fn(|| queue.start_next()).collect();
    assert_eq!(
        started,
        ["a.example", "b.example", "c.example", "d.example"]
    );
    assert!(!queue.ask("b.example"), "one download per website");
    queue.done("b.example");
    assert_eq!(queue.start_next().as_deref(), Some("e.example"));
    assert_eq!(queue.start_next(), None);
    assert_eq!(queue.running(), 4);
}
