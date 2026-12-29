//! The PDF preview in a whole window with the real renderer program,
//! `alfonso-desktop-pdf`, run by the app's own client: the client the app
//! runs, given the program Cargo built in the same profile as these tests
//! in place of the one installed beside the app.
//!
//! An ordinary test run builds neither the renderer nor the stand-in
//! renderer one test starts, so these tests are ignored there. Build both
//! in the profile the tests use, then run these tests alone:
//!
//! ```text
//! cargo build --locked -p alfonso-pdf-renderer --bin alfonso-desktop-pdf
//! cargo build --locked -p alfonso-pdf-client --features test-support --bin alfonso-pdf-fake-renderer
//! cargo test --locked -p alfonso-desktop --lib -- --ignored panes::pdf::tests::real_renderer
//! ```
//!
//! A test whose program isn't built fails, saying how to build it; none
//! skips. The documents are generated in code, the window draws with no
//! screen, and anything the reader would hand to another app is kept back.

use std::collections::{BTreeSet, HashMap};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use alfonso_core::panes::pdf::{GUTTER, preview as words};
use alfonso_pdf_client::{Demand, Outcome, PageSize, Pending, Refused, Render, Service};
use alfonso_pdf_wire::synthetic::{self, Damage, Fixture, LONG_PAGES};
use rune::{Key, Runtime};

use super::{PLAIN, focus_paper, page_rect, place, press, preview, shows, wheel};
use crate::panes::document::pdf_scenes;
use crate::panes::pdf::transport::{Renderer, Viewer, Wake};
use crate::state::App;

const SIZE: (f32, f32) = (1280., 800.);

/// Why these tests don't run in an ordinary test run.
const IGNORED: &str = "runs the PDF renderer, which an ordinary test run doesn't build";

const RENDERER: &str = "alfonso-desktop-pdf";
const BUILD_RENDERER: &str =
    "cargo build --locked -p alfonso-pdf-renderer --bin alfonso-desktop-pdf";
const STAND_IN: &str = "alfonso-pdf-fake-renderer";
const BUILD_STAND_IN: &str = "cargo build --locked -p alfonso-pdf-client --features test-support --bin alfonso-pdf-fake-renderer";

/// Each run's time limit for the real renderer. The app gives five seconds;
/// a test build on a busy machine gets more, so only a renderer that hangs
/// fails here.
const DEADLINE: Duration = Duration::from_secs(30);

/// The longest a test waits for the window to show something.
const PATIENCE: Duration = Duration::from_secs(90);

#[test]
#[ignore = "runs the PDF renderer, which an ordinary test run doesn't build"]
fn the_long_document_shows_its_first_middle_and_last_pages_without_drawing_the_rest() {
    let fixture = synthetic::long_mixed();
    let (renderer, notes) = Noted::new(real_service());
    let mut rt = ask_window(
        renderer,
        vec![(
            "Long walkthrough.pdf",
            "application/pdf",
            fixture.bytes.clone(),
        )],
    );
    let last = LONG_PAGES as usize - 1;
    let middle = last / 2;

    wait_for(&mut rt, "the first page's picture", |rt| shown(rt, 0));
    assert!(
        shows(&rt, "Page 1 of 240"),
        "the counter names the first page"
    );
    assert_long_page(&rt, &notes, &fixture, 0);

    focus_paper(&mut rt);
    // A zoom label alone doesn't show that a sharper page arrived. Wait
    // for the window to take a wider raster from the real renderer.
    let fit = drawn(&rt, &notes, 0).width();
    press(&mut rt, Key::Text("=".into()), PLAIN);
    assert_eq!(place(&rt), Some((0, "125%".into())));
    wait_for(&mut rt, "the sharper first page", |rt| {
        preview(rt)
            .and_then(|p| p.pictures.get(&0))
            .is_some_and(|picture| picture.size().0 > fit)
    });
    assert_long_page(&rt, &notes, &fixture, 0);
    press(&mut rt, Key::Text("0".into()), PLAIN);
    assert_eq!(place(&rt), Some((0, "100%".into())));
    press(&mut rt, Key::End, PLAIN);
    wait_for(&mut rt, "the last page's picture", |rt| shown(rt, last));
    assert!(shows(&rt, "Page 240 of 240"), "End reached the last page");
    assert_long_page(&rt, &notes, &fixture, last);

    // One turn of the wheel brings the middle page's top just inside the
    // top gutter, so no page between the end and the middle comes in sight.
    let top = preview(&rt)
        .and_then(|p| p.rules.view()?.page_rect(middle))
        .expect("the middle page has a place")[1];
    wheel(&mut rt, GUTTER - 2. - top);
    assert_eq!(
        place(&rt).map(|(page, _)| page),
        Some(middle),
        "the wheel reached the middle page"
    );
    wait_for(&mut rt, "the middle page's picture", |rt| shown(rt, middle));
    assert!(
        shows(&rt, "Page 120 of 240"),
        "the counter follows the wheel"
    );
    assert_long_page(&rt, &notes, &fixture, middle);

    let asked = lock(&notes).asked.clone();
    assert!(
        [0, middle, last]
            .iter()
            .all(|page| asked.contains(&(*page as u32))),
        "pages asked for: {asked:?}"
    );
    assert!(
        asked.len() < LONG_PAGES as usize / 10,
        "only the pages in sight and one ahead are drawn, not the document: {asked:?}"
    );
    assert_nothing_left_the_app(&rt);
}

#[test]
#[ignore = "runs the PDF renderer, which an ordinary test run doesn't build"]
fn a_damaged_file_fails_alone_and_the_next_file_opens_on_the_same_renderer() {
    let good = synthetic::mixed_geometry();
    let (renderer, notes) = Noted::new(real_service());
    let mut rt = ask_window(
        renderer,
        vec![
            (
                "Damaged walkthrough.pdf",
                "application/pdf",
                synthetic::damaged(Damage::Truncated),
            ),
            ("Walkthrough.pdf", "application/pdf", good.bytes.clone()),
        ],
    );
    wait_for(&mut rt, "the damaged file's failure", |rt| {
        shows(rt, words::file_failed(true))
    });
    assert!(
        !shows(&rt, words::UNAVAILABLE),
        "the renderer ran and refused the file"
    );
    assert!(
        lock(&notes).drawn.is_empty(),
        "nothing was drawn for the damaged file"
    );

    // The ask's own key for the next file, as a person would press it.
    press(&mut rt, Key::Right, PLAIN);
    wait_for(&mut rt, "the next file's first page", |rt| shown(rt, 0));
    assert!(
        !shows(&rt, words::file_failed(true)),
        "the failure stayed behind"
    );
    assert!(shows(&rt, &format!("Page 1 of {}", good.pages.len())));
    let image = drawn(&rt, &notes, 0);
    assert_paper(&image, good.pages[0], 0);
    // The first page draws a black square in its top left corner.
    let side = image.width() as usize / 20;
    assert!(
        pixel(&image, side, side)[..3].iter().all(|c| *c < 64),
        "the first page's top left corner isn't dark"
    );
    assert_nothing_left_the_app(&rt);
}

#[test]
#[ignore = "runs the PDF renderer, which an ordinary test run doesn't build"]
fn a_renderer_that_hangs_fails_its_file_at_the_time_limit_and_the_reader_then_opens_files() {
    // Both programs are checked first, so a missing one fails at once.
    let real = real_service();
    let stall = Stall::new();
    let first = synthetic::text_page();
    let second = synthetic::mixed_geometry();
    let opened = Instant::now();
    let mut rt = ask_window(
        // The app's own time limit, which the stand-in never answers within.
        Service::with_renderer(&stall.program, alfonso_pdf_client::DEADLINE),
        vec![
            ("Walkthrough.pdf", "application/pdf", first.bytes.clone()),
            ("Planting plan.pdf", "application/pdf", second.bytes.clone()),
        ],
    );
    wait_for(&mut rt, "the stand-in to read the request and hang", |_| {
        stall.hung()
    });
    assert_eq!(stall.running(), 1, "the stand-in must hold its lock first");
    assert!(
        shows(&rt, words::OPENING) && !shows(&rt, words::file_failed(true)),
        "the file is still opening while the stand-in hangs"
    );
    wait_for(&mut rt, "the file's failure at the time limit", |rt| {
        shows(rt, words::file_failed(true))
    });
    assert!(
        opened.elapsed() >= alfonso_pdf_client::DEADLINE,
        "the file failed before the time limit, after {:?}",
        opened.elapsed()
    );
    assert!(!shows(&rt, words::UNAVAILABLE), "the stand-in did start");
    stall.wait_until_stopped();

    // The same window and reader, with the app's client now running the
    // real renderer: the next file opens, and so does the one that failed,
    // afresh.
    let (renderer, notes) = Noted::new(real);
    rt.update(move |s, _| s.pdf.install(renderer));
    press(&mut rt, Key::Right, PLAIN);
    wait_for(&mut rt, "the next file's first page", |rt| shown(rt, 0));
    assert!(shows(&rt, &format!("Page 1 of {}", second.pages.len())));
    assert_paper(&drawn(&rt, &notes, 0), second.pages[0], 0);
    lock(&notes).drawn.clear();

    press(&mut rt, Key::Left, PLAIN);
    wait_for(
        &mut rt,
        "the failed file's first page, opened afresh",
        |rt| shown(rt, 0) && lock(&notes).drawn.contains_key(&0),
    );
    assert!(shows(&rt, "Page 1 of 1"));
    assert!(
        !shows(&rt, words::file_failed(true)),
        "the failure wasn't kept"
    );
    assert_paper(&drawn(&rt, &notes, 0), first.pages[0], 0);
    assert_nothing_left_the_app(&rt);
}

/// A test window showing an ask with `files`, the first file open and the
/// ask's keys ready to change files. `renderer` draws the PDF previews.
fn ask_window(
    renderer: impl Renderer + 'static,
    files: Vec<(&'static str, &'static str, Vec<u8>)>,
) -> Runtime<App> {
    let mut rt = crate::screen_tests::window_of(SIZE);
    rt.update(move |s, _| {
        // Anything the reader would hand to another app or the clipboard
        // is kept here instead.
        s.documents.outside = Some(Vec::new());
        s.pdf.install(renderer);
        let id = pdf_scenes::ask_holding(s, files);
        crate::panes::ask_dialog::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id,
        );
    });
    rt.frame(0.);
    // Opened from the ask once it is drawn, as a press on the file does, so
    // the ask takes the keyboard and its own keys change files.
    rt.update(|s, tx| crate::panes::ask_dialog::set_reading(s, Some(0), Some(tx)));
    rt.frame(0.);
    rt
}

/// Draws frames, a little apart in real time, until `ready` holds, failing
/// with `what` after [`PATIENCE`]. The renderer's answers arrive from other
/// threads, as they do in the app.
fn wait_for(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let end = Instant::now() + PATIENCE;
    while !ready(rt) {
        assert!(Instant::now() < end, "waited {PATIENCE:?} for {what}");
        rt.frame(1. / 60.);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Whether the first window holds a picture of `page` and draws the page.
fn shown(rt: &Runtime<App>, page: usize) -> bool {
    preview(rt).is_some_and(|p| p.pictures.contains_key(&page)) && page_rect(rt, page).is_some()
}

/// The image of `page` the renderer drew and the window took, checked to be
/// the one the window shows.
fn drawn(rt: &Runtime<App>, notes: &Arc<Mutex<Notes>>, page: usize) -> Render {
    let image = lock(notes)
        .drawn
        .get(&(page as u32))
        .cloned()
        .unwrap_or_else(|| panic!("the renderer drew page {}", page + 1));
    let picture = preview(rt)
        .and_then(|p| p.pictures.get(&page))
        .map(rune::Pixels::size);
    assert_eq!(
        picture,
        Some((image.width(), image.height())),
        "the window shows the renderer's image of page {}",
        page + 1
    );
    image
}

/// Checks that `image` is page `page`, shaped as `size` within the
/// renderer's rounding, on opaque white paper.
fn assert_paper(image: &Render, size: PageSize, page: usize) {
    assert_eq!(image.page() as usize, page);
    let exact = f64::from(size.height()) * f64::from(image.width()) / f64::from(size.width());
    assert!(
        (f64::from(image.height()) - exact).abs() <= 1.,
        "page {} is {}x{}, not shaped as {size:?}",
        page + 1,
        image.width(),
        image.height()
    );
    assert!(
        image.rgba().as_chunks::<4>().0.iter().all(|p| p[3] == 255),
        "page {} isn't opaque",
        page + 1
    );
    let corner = pixel(
        image,
        image.width() as usize - 3,
        image.height() as usize - 3,
    );
    assert!(
        corner[..3].iter().all(|c| *c > 245),
        "page {}'s bottom right corner isn't white paper: {corner:?}",
        page + 1
    );
}

/// Checks the window shows the renderer's image of the long document's
/// `page`: its own shape, white paper and the blue rule every page draws
/// under its heading, 84 to 88 points from its top.
fn assert_long_page(rt: &Runtime<App>, notes: &Arc<Mutex<Notes>>, fixture: &Fixture, page: usize) {
    let image = drawn(rt, notes, page);
    assert_eq!(image.count(), LONG_PAGES);
    assert_paper(&image, fixture.pages[page], page);
    let scale = f64::from(image.width()) / f64::from(fixture.pages[page].width());
    let rule = (84. * scale).floor() as usize..=(88. * scale).ceil() as usize;
    let middle = image.width() as usize / 2;
    assert!(
        rule.into_iter().any(|y| {
            let [r, _, b, _] = pixel(&image, middle, y);
            b > 120 && r < 100
        }),
        "page {} has no blue rule under its heading",
        page + 1
    );
}

fn pixel(image: &Render, x: usize, y: usize) -> [u8; 4] {
    let at = 4 * (y * image.width() as usize + x);
    let mut out = [0; 4];
    out.copy_from_slice(&image.rgba()[at..at + 4]);
    out
}

fn assert_nothing_left_the_app(rt: &Runtime<App>) {
    assert!(
        rt.state
            .documents
            .outside
            .as_ref()
            .is_some_and(Vec::is_empty),
        "something was handed to another app: {:?}",
        rt.state.documents.outside
    );
}

/// The folder Cargo puts the programs of this build in, `target/<profile>`,
/// or `target/<target>/<profile>` when a target was named.
///
/// The test program itself may sit elsewhere: Cargo's build folder setting
/// (`build.build-dir`) keeps intermediate files, test programs among them,
/// apart from the programs it builds, as the build servers do. So this asks
/// Cargo where both folders are, and takes the profile, with any target, from
/// where the test program sits in the build folder: `<profile>/deps/…`, or
/// `<profile>/build/…` in Cargo's newer layout.
fn build_folder() -> PathBuf {
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
            "--locked",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("run cargo metadata");
    assert!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("cargo metadata's answer");
    let folder = |key: &str| metadata[key].as_str().map(PathBuf::from);
    let target = folder("target_directory").expect("Cargo's target folder");
    // Without a build folder of its own, intermediate files go in the
    // target folder.
    let build = folder("build_directory").unwrap_or_else(|| target.clone());
    let canonical = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let test = canonical(&std::env::current_exe().expect("the test program's path"));
    let inside: Vec<_> = test
        .strip_prefix(canonical(&build))
        .unwrap_or_else(|_| {
            panic!(
                "the test program {} isn't in Cargo's build folder {}",
                test.display(),
                build.display()
            )
        })
        .components()
        .collect();
    let profile = inside
        .iter()
        .position(|part| matches!(part.as_os_str().to_str(), Some("deps" | "build")))
        .filter(|at| *at > 0)
        .unwrap_or_else(|| panic!("no profile folder in {}", test.display()));
    inside[..profile]
        .iter()
        .fold(target, |folder, part| folder.join(part))
}

/// The program `name` Cargo built in the same profile as these tests. A test
/// whose program isn't there fails, saying how to build it.
fn built(name: &str, build: &str) -> PathBuf {
    let path = build_folder().join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    assert!(
        path.is_file(),
        "{} isn't built; {IGNORED}. Run `{build}` first",
        path.display()
    );
    path
}

/// The app's own client running the real renderer Cargo built in the same
/// profile as these tests.
fn real_service() -> Service {
    Service::with_renderer(built(RENDERER, BUILD_RENDERER), DEADLINE)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a [`Noted`] client saw.
#[derive(Default)]
struct Notes {
    /// Every page any viewer asked for, in sight or ahead.
    asked: BTreeSet<u32>,
    /// The latest image of each page the window took.
    drawn: HashMap<u32, Render>,
}

/// The app's own client, passing every request and answer through
/// unchanged while noting the pages asked for and the images taken.
struct Noted {
    service: Service,
    notes: Arc<Mutex<Notes>>,
}

impl Noted {
    fn new(service: Service) -> (Self, Arc<Mutex<Notes>>) {
        let notes = Arc::new(Mutex::new(Notes::default()));
        let noted = Self {
            service,
            notes: notes.clone(),
        };
        (noted, notes)
    }
}

impl Renderer for Noted {
    fn viewer(&self, wake: Wake) -> Box<dyn Viewer> {
        Box::new(NotedViewer {
            viewer: self.service.viewer(move || wake()),
            notes: self.notes.clone(),
        })
    }
}

struct NotedViewer {
    viewer: alfonso_pdf_client::Viewer,
    notes: Arc<Mutex<Notes>>,
}

impl Viewer for NotedViewer {
    fn demand(&self, document: &Arc<Vec<u8>>, demand: Demand) -> Result<(), Refused> {
        if let Demand::Pages { visible, ahead, .. } = &demand {
            lock(&self.notes)
                .asked
                .extend(visible.iter().chain(ahead).map(|p| p.page));
        }
        self.viewer.demand(document, demand)
    }

    fn clear(&self) {
        self.viewer.clear();
    }

    fn take(&self) -> Vec<Outcome> {
        let outcomes = self.viewer.take();
        let mut notes = lock(&self.notes);
        for outcome in &outcomes {
            if let Outcome::Rendered(image) = outcome {
                notes.drawn.insert(image.page(), image.clone());
            }
        }
        outcomes
    }

    fn pending(&self) -> Vec<Pending> {
        self.viewer.pending()
    }
}

/// A folder of its own in Cargo's build folder holding the stand-in
/// renderer and a script that has it read the page-size request, note in
/// its log that it did, and hang without answering. The stand-in holds a
/// lock on a file of its own until it ends, so a test can tell when the
/// client has stopped it.
struct Stall {
    folder: PathBuf,
    program: PathBuf,
}

impl Stall {
    fn new() -> Self {
        let stand_in = built(STAND_IN, BUILD_STAND_IN);
        let folder = build_folder().join(format!("pdf-stall-{}", std::process::id()));
        fs::create_dir(&folder).expect("a new folder for the stand-in");
        let program = folder.join(format!("{RENDERER}{}", std::env::consts::EXE_SUFFIX));
        // A link rather than a copy where the system allows: a copy still
        // open for writing when another test starts a program can be
        // inherited by that program, and then refuses to run.
        if fs::hard_link(&stand_in, &program).is_err() {
            fs::copy(&stand_in, &program).expect("copy the stand-in");
        }
        // For a page-size request (`m`) from any document (`*`): take the
        // lock, write `hung` to the log, then sleep for ever.
        fs::write(folder.join("fake-script"), "* m alive log hung hang\n")
            .expect("the stand-in's script");
        Self { folder, program }
    }

    /// Whether the stand-in has read a whole page-size request and gone on
    /// to hang.
    fn hung(&self) -> bool {
        fs::read_to_string(self.folder.join("log"))
            .unwrap_or_default()
            .lines()
            .any(|line| line.starts_with("hung ") && line.ends_with(" m"))
    }

    /// How many stand-ins still hold their lock, so are still running. The
    /// probe takes a shared lock, which never makes a stand-in's own lock
    /// fail.
    fn running(&self) -> usize {
        fs::read_dir(&self.folder)
            .expect("list the stand-in's folder")
            .map(|entry| entry.expect("read the stand-in's folder entry"))
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("alive-"))
            .filter(|entry| {
                let file = File::open(entry.path()).expect("open the stand-in's lock file");
                match file.try_lock_shared() {
                    Ok(()) => false,
                    Err(fs::TryLockError::WouldBlock) => true,
                    Err(error) => panic!("checking the stand-in's lock failed: {error}"),
                }
            })
            .count()
    }

    /// Waits for the system to let go of a stopped stand-in's lock, which
    /// Windows may do a moment after the program has ended.
    fn wait_until_stopped(&self) {
        let end = Instant::now() + PATIENCE;
        while self.running() > 0 {
            assert!(
                Instant::now() < end,
                "the stand-in still runs after its file failed"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Stall {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}
