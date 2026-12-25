//! The icon turns as the app runs them: on a real runtime of the test's
//! own, over a stand-in for the websites that answers each request at once
//! and records it, and a scratch cache folder. No test reaches a website.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use alfonso_core::site_icons::body::Format;
use alfonso_core::site_icons::find::{Request, Response};
use alfonso_core::site_icons::record::{MISSED_FOR_MS, Outcome, Record, file_names};

use super::job::Tools;
use super::*;
use crate::state::Options;

const NOW: i64 = 1_700_000_000_000;
const SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" rx="2" fill="#2a6"/></svg>"##;

/// The addresses a stand-in serves, with the body each answers.
type Pages = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// Stands in for every website: the addresses it knows answer 200 with
/// their bytes, any other 404. Each request is recorded.
#[derive(Clone, Default)]
pub(crate) struct Websites {
    pages: Pages,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Websites {
    pub(crate) fn serving(self, url: &str, body: &[u8]) -> Self {
        self.pages
            .lock()
            .unwrap()
            .push((url.to_owned(), body.to_vec()));
        self
    }

    fn answer(&self, request: Request) -> Result<Response, String> {
        self.asked.lock().unwrap().push(request.url.to_string());
        let page = self
            .pages
            .lock()
            .unwrap()
            .iter()
            .find(|(url, _)| url == request.url.as_str())
            .map(|(_, body)| body.clone());
        let (status, mut body) = page.map_or((404, b"missing".to_vec()), |body| (200, body));
        let cut = body.len() > request.limit;
        body.truncate(request.limit);
        Ok(Response {
            url: request.url,
            status,
            body,
            cut,
        })
    }

    pub(crate) fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    /// The app's tools with these websites in place of the real ones.
    pub(crate) fn tools(&self) -> Tools {
        let websites = self.clone();
        Tools {
            fetch: Arc::new(move |request| Box::pin(std::future::ready(websites.answer(request)))),
            ..Tools::app()
        }
    }
}

/// Stands in for the app's runtime, cache folder and websites. Turns run
/// on a runtime of the test's own, with threads for slow work as the app's
/// has, and hand back what they learn for the next poll.
pub(crate) struct StandIn {
    runtime: Arc<tokio::runtime::Runtime>,
    watch: Watch,
    pub(crate) tools: Tools,
    pub(crate) folder: Option<PathBuf>,
    /// Whether the window counts as the person's own live one.
    pub(crate) downloads: bool,
}

impl StandIn {
    pub(crate) fn new(folder: &Folder, tools: Tools, downloads: bool) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_time()
            .build()
            .unwrap();
        Self {
            runtime: Arc::new(runtime),
            watch: Watch::default(),
            tools,
            folder: Some(folder.0.clone()),
            downloads,
        }
    }

    /// What the test watches the turns through, once the app holds this.
    pub(crate) fn watch(&self) -> Watch {
        self.watch.clone()
    }

    pub(super) fn take(&self) -> Vec<Arrival> {
        std::mem::take(&mut self.watch.0.0.lock().unwrap().inbox)
    }

    pub(super) fn start(&self, turn: Turn) {
        let watch = self.watch.clone();
        self.runtime
            .spawn(job::run(turn, self.tools.clone(), move |arrival| {
                watch.arrived(arrival);
            }));
    }
}

/// What the turns have handed back, and which websites' turns ended.
#[derive(Default)]
pub(crate) struct Turns {
    inbox: Vec<Arrival>,
    ended: Vec<String>,
}

/// Lets a test wait for a particular website's turn to end, woken by each
/// arrival rather than by a clock.
#[derive(Clone, Default)]
pub(crate) struct Watch(Arc<(Mutex<Turns>, Condvar)>);

impl Watch {
    fn arrived(&self, arrival: Arrival) {
        let (turns, changed) = &*self.0;
        let mut turns = turns.lock().unwrap();
        if let Arrival::Ended { host, .. } = &arrival {
            turns.ended.push(host.clone());
        }
        turns.inbox.push(arrival);
        changed.notify_all();
    }

    /// How many of `host`'s turns have ended.
    pub(crate) fn ended(&self, host: &str) -> usize {
        let turns = self.0.0.lock().unwrap();
        turns.ended.iter().filter(|each| *each == host).count()
    }

    /// Waits until `host` has had `count` turns end. The time limit only
    /// stops a broken test from hanging.
    pub(crate) fn until_ended(&self, host: &str, count: usize) {
        let (turns, changed) = &*self.0;
        let turns = turns.lock().unwrap();
        let (_turns, waited) = changed
            .wait_timeout_while(turns, Duration::from_secs(20), |turns| {
                turns.ended.iter().filter(|each| *each == host).count() < count
            })
            .unwrap();
        assert!(!waited.timed_out(), "{host}'s turn never ended");
    }
}

/// A scratch cache folder, removed after the test.
pub(crate) struct Folder(pub(crate) PathBuf);

impl Folder {
    pub(crate) fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("alfonso-site-icons-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// Saves `host`'s icon and record as a download would have.
    pub(crate) fn save(&self, host: &str, record: Record, png: Option<&[u8]>) {
        cache::write(&self.0, host, record, png).unwrap();
    }

    /// Where `host`'s picture and record are kept.
    fn files(&self, host: &str) -> (PathBuf, PathBuf) {
        let (picture, record) = file_names(host).unwrap();
        (self.0.join(picture), self.0.join(record))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A gate a stand-in's slow work waits at until the test opens it.
#[derive(Clone, Default)]
struct Gate(Arc<(Mutex<bool>, Condvar)>);

impl Gate {
    fn wait(&self) {
        let (open, turn) = &*self.0;
        let open = open.lock().unwrap();
        let (open, _) = turn
            .wait_timeout_while(open, Duration::from_secs(20), |open| !*open)
            .unwrap();
        assert!(*open, "the test never opened the gate");
    }

    fn open(&self) {
        let (open, turn) = &*self.0;
        *open.lock().unwrap() = true;
        turn.notify_all();
    }
}

fn app(stand_in: StandIn) -> App {
    let mut app = App::with_config(Options::default(), None, false);
    app.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(NOW)));
    Shown::quiet(&mut app.data.site_icons).stand_in = Some(stand_in);
    app
}

fn watch(app: &App) -> Watch {
    Shown::peek(&app.data.site_icons)
        .stand_in
        .as_ref()
        .unwrap()
        .watch()
}

/// Whether a row in sight has named `host` and the app has queued it.
pub(crate) fn knows(app: &App, host: &str) -> bool {
    Shown::peek(&app.data.site_icons).known.contains_key(host)
}

/// Whether the app holds a picture of `host`'s icon for its rows.
pub(crate) fn saved(app: &App, host: &str) -> bool {
    Shown::peek(&app.data.site_icons)
        .known
        .get(host)
        .is_some_and(|known| known.png.is_some())
}

/// When a row in sight may ask for `host` again; outer None before the
/// app knows the website.
fn again_at(app: &App, host: &str) -> Option<Option<i64>> {
    Shown::peek(&app.data.site_icons)
        .known
        .get(host)
        .map(|known| known.again_at)
}

/// Waits for `host`'s turn number `count` to end, then polls once to take
/// what it handed back.
fn finish(app: &mut App, host: &str, count: usize) {
    watch(app).until_ended(host, count);
    poll(app);
}

/// A row in sight names `host`, and the app polls as its next frame
/// would. When that gave the website a turn, waits for that turn to end
/// and takes what it handed back.
fn row_in_sight(app: &mut App, host: &str) {
    let before = again_at(app, host);
    let ended = watch(app).ended(host);
    let _ = picture(app, host);
    poll(app);
    // A new website gets a turn; a known one only when its record was due,
    // which clears its time to ask again.
    let turn = match before {
        None => true,
        Some(at) => at.is_some() && again_at(app, host) == Some(None),
    };
    if turn {
        finish(app, host, ended + 1);
    }
}

fn found(at: i64) -> Record {
    Record {
        fetched_at_ms: at,
        outcome: Outcome::Found,
    }
}

#[test]
fn site_icons_download_once_and_keep_the_picture() {
    let folder = Folder::new("download");
    let websites = Websites::default()
        .serving(
            "https://app.example.com/",
            br#"<html><head><link rel="icon" href="/brand.svg"></head></html>"#,
        )
        .serving("https://app.example.com/brand.svg", SVG);
    let mut app = app(StandIn::new(&folder, websites.tools(), true));
    row_in_sight(&mut app, "app.example.com");
    assert_eq!(
        websites.asked(),
        [
            "https://app.example.com/",
            "https://app.example.com/brand.svg"
        ]
    );
    let (record, png) = cache::read(&folder.0, "app.example.com");
    assert_eq!(record, Some(found(NOW)));
    assert!(cache::drawable(&png.expect("the picture is saved")));
    assert!(saved(&app, "app.example.com"));
    // The files are named by the website's digest, not its name.
    let names: Vec<_> = std::fs::read_dir(&folder.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert!(
        names.iter().all(|name| !name.contains("daytona")),
        "{names:?}"
    );
    // The row drawn again, and a new run within the month, ask nothing.
    row_in_sight(&mut app, "app.example.com");
    let mut again = self::app(StandIn::new(&folder, websites.tools(), true));
    row_in_sight(&mut again, "app.example.com");
    assert!(
        saved(&again, "app.example.com"),
        "the saved picture arrives"
    );
    assert_eq!(websites.asked().len(), 2);
}

#[test]
fn site_icons_ask_again_only_when_the_record_is_due() {
    let folder = Folder::new("due");
    let websites = Websites::default();
    let miss = |at| Record {
        fetched_at_ms: at,
        outcome: Outcome::None,
    };
    folder.save("fresh.example.com", miss(NOW - MISSED_FOR_MS + 1), None);
    folder.save("stale.example.com", miss(NOW - MISSED_FOR_MS), None);
    let mut app = app(StandIn::new(&folder, websites.tools(), true));
    row_in_sight(&mut app, "fresh.example.com");
    assert!(websites.asked().is_empty(), "a miss is kept for 7 days");
    row_in_sight(&mut app, "stale.example.com");
    assert_eq!(websites.asked()[0], "https://stale.example.com/");
    // Nothing found again: recorded, and not asked again in this run.
    let asked = websites.asked().len();
    assert_eq!(
        cache::read(&folder.0, "stale.example.com").0,
        Some(miss(NOW))
    );
    row_in_sight(&mut app, "stale.example.com");
    assert_eq!(websites.asked().len(), asked, "no retry loop");
}

/// A window drawn for a picture, a script or the review copy only looks:
/// it shows what the cache holds and never asks a website anything.
#[test]
fn site_icons_look_only_windows_never_download() {
    let folder = Folder::new("look-only");
    let png = picture::picture(Format::Svg, SVG).unwrap();
    folder.save(
        "saved.example.com",
        found(NOW - 40 * 24 * 60 * 60 * 1000),
        Some(&png),
    );
    let websites = Websites::default().serving("https://new.example.com/favicon.ico", &png);
    let mut app = app(StandIn::new(&folder, websites.tools(), true));
    app.windows.first_mut().gate.look_only();
    row_in_sight(&mut app, "new.example.com");
    row_in_sight(&mut app, "saved.example.com");
    assert!(websites.asked().is_empty(), "{:?}", websites.asked());
    assert!(saved(&app, "saved.example.com"), "the cache is read");
    assert!(!saved(&app, "new.example.com"));
    // The same rows in the person's own window download, even the saved
    // icon whose month is over.
    let mut live = self::app(StandIn::new(&folder, websites.tools(), true));
    row_in_sight(&mut live, "new.example.com");
    row_in_sight(&mut live, "saved.example.com");
    assert_eq!(
        websites.asked(),
        [
            "https://new.example.com/",
            "https://new.example.com/favicon.ico",
            "https://saved.example.com/",
            "https://saved.example.com/favicon.ico",
            "https://example.com/",
            "https://example.com/favicon.ico",
        ]
    );
    // A refresh that found nothing drops the old icon.
    assert!(!saved(&live, "saved.example.com"));
    assert!(!folder.files("saved.example.com").0.exists());
}

/// The cache is read on a thread for slow work: while a read is held on
/// that thread, the poll has returned and the row keeps its generic glyph.
#[test]
fn site_icons_read_the_cache_off_the_window_thread() {
    let folder = Folder::new("held-read");
    let png = picture::picture(Format::Svg, SVG).unwrap();
    folder.save("slow.example.com", found(NOW), Some(&png));
    let gate = Gate::default();
    let held = gate.clone();
    let (entered, reader) = std::sync::mpsc::channel();
    let tools = Tools {
        read: Arc::new(move |folder, host| {
            entered.send(std::thread::current().id()).unwrap();
            held.wait();
            cache::read(folder, host)
        }),
        ..Websites::default().tools()
    };
    let mut app = app(StandIn::new(&folder, tools, false));
    let _ = picture(&app, "slow.example.com");
    poll(&mut app);
    // The poll has returned; the read starts on its own thread and waits
    // there. The time limit only stops a broken test from hanging.
    let worker = reader
        .recv_timeout(Duration::from_secs(20))
        .expect("the cache read never started");
    assert_ne!(worker, std::thread::current().id());
    poll(&mut app);
    assert_eq!(watch(&app).ended("slow.example.com"), 0, "the read is held");
    assert!(!saved(&app, "slow.example.com"));
    assert!(picture(&app, "slow.example.com").is_none());
    gate.open();
    finish(&mut app, "slow.example.com", 1);
    assert!(saved(&app, "slow.example.com"), "the held read lands");
}

/// An icon the page names on another website is never fetched, not even
/// asked about: the website's own favicon.ico is taken instead.
#[test]
fn site_icons_never_follow_a_link_to_another_website() {
    let folder = Folder::new("foreign");
    let png = picture::picture(Format::Svg, SVG).unwrap();
    let websites = Websites::default()
        .serving(
            "https://app.example.com/",
            br#"<head><link rel="icon" href="https://icons.example.net/app.png"></head>"#,
        )
        .serving("https://icons.example.net/app.png", &png)
        .serving("https://app.example.com/favicon.ico", &png);
    let mut app = app(StandIn::new(&folder, websites.tools(), true));
    row_in_sight(&mut app, "app.example.com");
    assert_eq!(
        websites.asked(),
        [
            "https://app.example.com/",
            "https://app.example.com/favicon.ico"
        ]
    );
    assert!(saved(&app, "app.example.com"));
}

/// A decode that runs past its time gives its icon up, but keeps its
/// website's place among the four until its thread is done: a fifth website
/// waits, however long the stuck decodes take.
#[test]
fn site_icons_hold_a_place_until_a_timed_out_decode_ends() {
    let folder = Folder::new("guard");
    let png = picture::picture(Format::Svg, SVG).unwrap();
    let hosts = [
        "a.example.com",
        "b.example.com",
        "c.example.com",
        "d.example.com",
        "e.example.com",
    ];
    let mut websites = Websites::default();
    for host in hosts {
        websites = websites.serving(&format!("https://{host}/favicon.ico"), &png);
    }
    let gate = Gate::default();
    let decoding = Arc::new(AtomicUsize::new(0));
    let timed_out = Count::default();
    let (held, counted, seen) = (gate.clone(), decoding.clone(), timed_out.clone());
    let tools = Tools {
        decode: Arc::new(move |format, bytes| {
            counted.fetch_add(1, Ordering::SeqCst);
            held.wait();
            picture::picture(format, bytes)
        }),
        // Long enough for the fifth decode, which nothing holds.
        decode_limit: Duration::from_millis(500),
        timed_out: Some(Arc::new(move || seen.bump())),
        ..websites.tools()
    };
    let mut app = app(StandIn::new(&folder, tools, true));
    for host in hosts {
        let _ = picture(&app, host);
    }
    poll(&mut app);
    // Each of the four held decodes has run past its time and been given up.
    timed_out.until(4);
    poll(&mut app);
    assert_eq!(Shown::peek(&app.data.site_icons).queue.running(), 4);
    assert!(
        !websites
            .asked()
            .iter()
            .any(|url| url.contains("e.example.com")),
        "{:?}",
        websites.asked()
    );
    gate.open();
    for host in hosts {
        finish(&mut app, host, 1);
    }
    assert_eq!(decoding.load(Ordering::SeqCst), 5);
    assert_eq!(timed_out.get(), 4);
    // The fifth website's icon was found and saved.
    assert!(saved(&app, "e.example.com"));
    assert_eq!(cache::read(&folder.0, "e.example.com").0, Some(found(NOW)));
    // The four decodes given up leave their rows' generic glyph.
    assert!(hosts[..4].iter().all(|host| !saved(&app, host)));
}

/// A count a stand-in's slow work raises, which a test waits on.
#[derive(Clone, Default)]
struct Count(Arc<(Mutex<usize>, Condvar)>);

impl Count {
    fn bump(&self) {
        let (count, changed) = &*self.0;
        *count.lock().unwrap() += 1;
        changed.notify_all();
    }

    fn get(&self) -> usize {
        *self.0.0.lock().unwrap()
    }

    /// Waits for the count to reach `at_least`. The time limit only stops
    /// a broken test from hanging.
    fn until(&self, at_least: usize) {
        let (count, changed) = &*self.0;
        let count = count.lock().unwrap();
        let (_count, waited) = changed
            .wait_timeout_while(count, Duration::from_secs(20), |count| *count < at_least)
            .unwrap();
        assert!(!waited.timed_out(), "the count never reached {at_least}");
    }
}

/// An icon that can't be read leaves its row's generic glyph and holds up
/// no other website.
#[test]
fn site_icons_leave_the_glyph_for_an_icon_that_cannot_be_read() {
    let folder = Folder::new("broken");
    let png = picture::picture(Format::Svg, SVG).unwrap();
    let mut broken = b"\x89PNG\r\n\x1a\n".to_vec();
    broken.extend_from_slice(&[7; 64]);
    let websites = Websites::default()
        .serving("https://broken.example.com/favicon.ico", &broken)
        .serving("https://fine.example.com/favicon.ico", &png);
    let mut app = app(StandIn::new(&folder, websites.tools(), true));
    let _ = picture(&app, "broken.example.com");
    let _ = picture(&app, "fine.example.com");
    poll(&mut app);
    finish(&mut app, "broken.example.com", 1);
    finish(&mut app, "fine.example.com", 1);
    assert!(!saved(&app, "broken.example.com"));
    assert!(saved(&app, "fine.example.com"));
    assert_eq!(
        cache::read(&folder.0, "broken.example.com")
            .0
            .map(|record| record.outcome),
        Some(Outcome::None)
    );
}

/// The cache's files are read only up to their size limits, and a saved
/// picture is kept only when it can be drawn; a found icon whose picture
/// is broken reads as no record, so it is fetched again.
#[test]
fn site_icons_read_only_small_drawable_saved_pictures() {
    let folder = Folder::new("saved");
    let png = picture::picture(Format::Svg, SVG).unwrap();
    folder.save("good.example.com", found(NOW), Some(&png));
    assert_eq!(
        cache::read(&folder.0, "good.example.com"),
        (Some(found(NOW)), Some(png.clone()))
    );
    let mut junk = b"\x89PNG\r\n\x1a\n".to_vec();
    junk.extend_from_slice(&[1; 40]);
    let big = image::RgbaImage::new(64, 64);
    let mut wrong_size = Vec::new();
    image::DynamicImage::ImageRgba8(big)
        .write_to(
            &mut std::io::Cursor::new(&mut wrong_size),
            image::ImageFormat::Png,
        )
        .unwrap();
    for (host, picture) in [("junk.example.com", junk), ("wide.example.com", wrong_size)] {
        folder.save(host, found(NOW), Some(&picture));
        assert_eq!(cache::read(&folder.0, host), (None, None), "{host}");
    }
    // A record past its limit isn't read at all.
    folder.save("long.example.com", found(NOW), Some(&png));
    let record = folder.files("long.example.com").1;
    let mut padded = found(NOW).encode();
    padded.resize(2048, b' ');
    std::fs::write(&record, padded).unwrap();
    assert_eq!(cache::read(&folder.0, "long.example.com"), (None, None));
    // Nor a picture past its limit.
    folder.save("huge.example.com", found(NOW), Some(&png));
    let mut huge = png.clone();
    huge.resize(128 * 1024, 0);
    std::fs::write(folder.files("huge.example.com").0, huge).unwrap();
    assert_eq!(cache::read(&folder.0, "huge.example.com"), (None, None));
}

#[test]
fn site_icons_become_small_pngs_from_each_format() {
    let side = alfonso_core::site_icons::PIXELS;
    let square = |format: image::ImageFormat, width: u32, height: u32| {
        let pixels = image::RgbaImage::from_pixel(width, height, image::Rgba([30, 120, 200, 255]));
        let mut bytes = Vec::new();
        let picture = if format == image::ImageFormat::Jpeg {
            image::DynamicImage::ImageRgb8(image::DynamicImage::ImageRgba8(pixels).to_rgb8())
        } else {
            image::DynamicImage::ImageRgba8(pixels)
        };
        picture
            .write_to(&mut std::io::Cursor::new(&mut bytes), format)
            .unwrap();
        bytes
    };
    for (format, bytes) in [
        (Format::Png, square(image::ImageFormat::Png, 180, 180)),
        (Format::Ico, square(image::ImageFormat::Ico, 32, 32)),
        (Format::Jpeg, square(image::ImageFormat::Jpeg, 64, 32)),
        (Format::Svg, SVG.to_vec()),
    ] {
        assert_eq!(
            alfonso_core::site_icons::body::usable(&bytes),
            Ok(format),
            "{format:?}"
        );
        let png = picture::picture(format, &bytes).unwrap();
        assert!(cache::drawable(&png), "{format:?}");
        let made = image::load_from_memory_with_format(&png, image::ImageFormat::Png).unwrap();
        assert_eq!((made.width(), made.height()), (side, side), "{format:?}");
    }
    // A wide icon keeps its shape, centred on a clear square.
    let wide = picture::picture(Format::Jpeg, &square(image::ImageFormat::Jpeg, 64, 32)).unwrap();
    let wide = image::load_from_memory(&wide).unwrap().to_rgba8();
    assert_eq!(wide.get_pixel(side / 2, 2)[3], 0);
    assert_eq!(wide.get_pixel(side / 2, side / 2)[3], 255);
    // A picture far larger than any icon is not decoded.
    assert!(picture::picture(Format::Png, &square(image::ImageFormat::Png, 4000, 8)).is_err());
    assert!(picture::picture(Format::Svg, b"<svg").is_err());
    // A drawing draws none of the pictures nested in it, embedded or named.
    let nested = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 8 8"><image width="8" height="8" xlink:href="data:image/png;base64,{}"/><image width="8" height="8" xlink:href="/etc/hosts"/></svg>"#,
        base64_png(&square(image::ImageFormat::Png, 8, 8))
    );
    let drawn = picture::picture(Format::Svg, nested.as_bytes()).unwrap();
    let drawn = image::load_from_memory(&drawn).unwrap().to_rgba8();
    assert!(
        drawn.pixels().all(|pixel| pixel[3] == 0),
        "a nested picture was drawn"
    );
}

fn base64_png(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}
