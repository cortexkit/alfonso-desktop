//! Window probes for the arrival and typing tables. They never connect to a daemon.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use alfonso_core::views::Component;
use rune::Runtime;

use super::{busy_fleet, pane_cells, rect_of, settle, window_of};
use crate::{shown_fields, state::App};

mod inputs;
mod quiet;

pub(super) const WIDTH: u32 = 1728;
pub(super) const HEIGHT: u32 = 1080;
const CHROME: [&str; 3] = ["rail", "status", "title-bar"];
type Reads = BTreeMap<String, BTreeSet<u64>>;
type Sites = BTreeSet<(&'static str, u32)>;

#[derive(Default)]
struct Trace {
    enabled: bool,
    current: Option<(String, BTreeSet<u64>)>,
    reads: Reads,
}

thread_local! {
    static TRACE: RefCell<Trace> = RefCell::new(Trace::default());
}

pub(crate) struct Region;

// Whether Rune is recording a region's reads now. `pause` returns the
// recording depth and leaves the reads collected so far in place, so pausing
// and resuming at once only looks. In a debug build Rune builds every region
// it kept once more, to compare the result with what it kept, and throws that
// build away; it records no reads for it, so this is false there and such a
// build is not counted as the region's.
fn recording() -> bool {
    let depth = rune::tracked::pause();
    rune::tracked::resume(depth);
    depth > 0
}

pub(crate) fn region(key: &str) -> Option<Region> {
    TRACE.with_borrow_mut(|trace| {
        if !trace.enabled || !recording() {
            return None;
        }
        assert!(
            trace
                .current
                .replace((key.into(), BTreeSet::new()))
                .is_none()
        );
        Some(Region)
    })
}

pub(crate) fn read(id: u64) {
    TRACE.with_borrow_mut(|trace| {
        if let Some((_, reads)) = &mut trace.current
            && recording()
        {
            reads.insert(id);
        }
    });
}

impl Drop for Region {
    fn drop(&mut self) {
        TRACE.with_borrow_mut(|trace| {
            let (key, reads) = trace.current.take().unwrap();
            trace.reads.insert(key, reads);
        });
    }
}

fn trace() {
    TRACE.with_borrow_mut(|trace| {
        *trace = Trace {
            enabled: true,
            ..Trace::default()
        }
    });
}

fn reads() -> Reads {
    TRACE.with_borrow(|trace| trace.reads.clone())
}

fn parts(rt: &Runtime<App>) -> BTreeMap<String, String> {
    rt.state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .map(|(id, kind)| {
            (
                crate::holder::pane_key(id),
                format!("{} #{id}", kind.title()),
            )
        })
        .chain(CHROME.map(|key| (key.into(), key.into())))
        .collect()
}

fn names(app: &App) -> BTreeMap<u64, &'static str> {
    shown_fields::versions(app)
        .into_iter()
        .map(|cell| (cell.id, cell.name))
        .chain(app.keyed_cell_names())
        .collect()
}

fn cell_names(
    reads: Option<&BTreeSet<u64>>,
    names: &BTreeMap<u64, &'static str>,
) -> BTreeSet<&'static str> {
    reads.into_iter().flatten().map(|id| names[id]).collect()
}

fn list(items: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    let joined = items
        .into_iter()
        .map(|item| item.as_ref().to_owned())
        .collect::<Vec<_>>()
        .join(", ");
    if joined.is_empty() {
        "—".into()
    } else {
        joined
    }
}

const PAGES: &[&str] = &[
    "Focus",
    "Transcripts",
    "Fleet",
    busy_fleet::EIGHT_CHATS,
    busy_fleet::FOUR_BOARDS,
    busy_fleet::REARRANGED_FOCUS,
    "Rooms",
    "Usage",
    "Flows",
    "Computers",
    "Artifacts",
    "Analytics",
    "Settings",
    "Asks",
];

fn page_reads(rt: &Runtime<App>, page: &str, table: &mut BTreeMap<String, BTreeSet<&'static str>>) {
    let names = names(&rt.state);
    let reads = reads();
    for (key, part) in parts(rt) {
        assert!(reads.contains_key(&key), "no trace for {page}/{part}");
        let name = part
            .split_once(" #")
            .map_or(part.as_str(), |(kind, _)| kind);
        table
            .entry(name.into())
            .or_default()
            .extend(cell_names(reads.get(&key), &names));
    }
}

#[test]
#[ignore = "prints pane dependencies; run cargo test --locked arrivals::pane_reads -- --ignored --nocapture"]
fn pane_reads() {
    let mut table = BTreeMap::new();
    for page in PAGES {
        trace();
        let mut rt = busy_fleet::window(page);
        settle(&mut rt, 4);
        page_reads(&rt, page, &mut table);
    }
    for scene in [
        "chat-context-map-picked",
        "reader-markdown",
        "reader-review",
        "pane-permissions-live",
    ] {
        trace();
        let mut rt = window_of((WIDTH as f32, HEIGHT as f32));
        let (_, open) = crate::SCENES
            .iter()
            .find(|(name, _)| *name == scene)
            .unwrap();
        rt.update(|s, _| open(s));
        settle(&mut rt, 4);
        page_reads(&rt, scene, &mut table);
    }
    for kind in Component::PICKABLE
        .iter()
        .copied()
        .chain([Component::Settings])
    {
        if table.contains_key(kind.title()) {
            continue;
        }
        trace();
        let mut rt = window_of((WIDTH as f32, HEIGHT as f32));
        rt.update(|s, _| crate::pane_alone(s, kind));
        settle(&mut rt, 4);
        page_reads(&rt, kind.title(), &mut table);
        assert!(table.contains_key(kind.title()));
    }
    for (kind, reads) in table {
        println!("READ|{kind}|{}", list(reads));
    }
}

pub(super) use super::gpu::Pictures;

pub(super) fn crop(image: &[u8], [x, y, w, h]: [f32; 4]) -> Vec<u8> {
    let x0 = x.ceil().clamp(0., WIDTH as f32) as usize;
    let y0 = y.ceil().clamp(0., HEIGHT as f32) as usize;
    let x1 = (x + w).floor().clamp(0., WIDTH as f32) as usize;
    let y1 = (y + h).floor().clamp(0., HEIGHT as f32) as usize;
    (y0..y1)
        .flat_map(|y| {
            let start = (y * WIDTH as usize + x0) * 4;
            let end = (y * WIDTH as usize + x1.max(x0)) * 4;
            image[start..end].iter().copied()
        })
        .collect()
}

#[derive(Default)]
struct Rank {
    panes: BTreeMap<&'static str, usize>,
    sites: BTreeMap<&'static str, Sites>,
    readers: BTreeMap<&'static str, BTreeSet<String>>,
}

impl Rank {
    fn print(self, name: &str) {
        let mut rows: Vec<_> = self.panes.into_iter().collect();
        rows.sort_by_key(|(cell, count)| (std::cmp::Reverse(*count), *cell));
        for (cell, count) in rows {
            let sites = list(
                self.sites[&cell]
                    .iter()
                    .map(|(path, line)| format!("{path}:{line}")),
            );
            println!(
                "RANK|{name}|{cell}|{count}|{sites}|{}",
                list(&self.readers[&cell])
            );
        }
    }
}

struct Probe {
    pictures: Pictures,
    rank: Rank,
    readers: BTreeMap<String, BTreeSet<&'static str>>,
}

impl Probe {
    fn new() -> Self {
        Self {
            pictures: Pictures::new(),
            rank: Rank::default(),
            readers: BTreeMap::new(),
        }
    }
}

trait Frames {
    fn one_frame(
        &mut self,
        rt: &mut Runtime<App>,
        case: &str,
        page: &str,
        run: impl FnOnce(&mut Runtime<App>),
    );

    fn another_frame(
        &mut self,
        rt: &mut Runtime<App>,
        case: &str,
        page: &str,
        run: impl FnOnce(&mut Runtime<App>),
    ) {
        self.one_frame(rt, case, page, run);
    }

    /// The reply's own pane isn't shown. Compare the picture, not which
    /// regions the reply normally rebuilds when its pane is present.
    fn off_page_frame(
        &mut self,
        _rt: &mut Runtime<App>,
        _case: &str,
        _page: &str,
        _run: impl FnOnce(&mut Runtime<App>),
    ) {
    }
}

impl Frames for Probe {
    fn one_frame(
        &mut self,
        rt: &mut Runtime<App>,
        case: &str,
        page: &str,
        run: impl FnOnce(&mut Runtime<App>),
    ) {
        let parts = parts(rt);
        let before_pixels = self.pictures.capture(rt);
        let old_boxes: BTreeMap<_, _> = parts
            .keys()
            .filter_map(|key| rect_of(rt, key).map(|rect| (key.clone(), rect)))
            .collect();
        let before = shown_fields::versions(&rt.state);
        let names = names(&rt.state);
        let deps = reads();
        let pane_builds: BTreeMap<_, _> = rt
            .state
            .shown_panes(crate::state::FIRST)
            .into_iter()
            .map(|(id, _)| (id, pane_cells::builds_of(id)))
            .collect();
        let chrome_builds = CHROME.map(pane_cells::chrome_builds);
        let (_, writes) = pane_cells::record_frame(rt, run);
        let after = shown_fields::versions(&rt.state);
        page_reads(rt, page, &mut self.readers);
        let mut cells = BTreeSet::new();
        for (was, now) in before.iter().zip(&after) {
            assert_eq!((was.id, was.name), (now.id, now.name));
            if was.version != now.version {
                cells.insert(now.name);
                self.rank.sites.entry(now.name).or_default().extend(
                    writes
                        .get(&now.id)
                        .into_iter()
                        .flat_map(|w| w.keys().copied()),
                );
            }
        }
        let rebuilt: BTreeSet<_> = pane_builds
            .into_iter()
            .filter(|(id, n)| pane_cells::builds_of(*id) != *n)
            .map(|(id, _)| crate::holder::pane_key(id))
            .chain(
                CHROME
                    .into_iter()
                    .zip(chrome_builds)
                    .filter(|(key, n)| pane_cells::chrome_builds(key) != *n)
                    .map(|(key, _)| key.to_owned()),
            )
            .collect();
        let after_pixels = self.pictures.capture(rt);
        let mut needed = Vec::new();
        let mut wasted = Vec::new();
        for key in &rebuilt {
            let old = old_boxes
                .get(key)
                .unwrap_or_else(|| panic!("{page}/{case}: no box for {key}"));
            let new =
                rect_of(rt, key).unwrap_or_else(|| panic!("{page}/{case}: lost box for {key}"));
            let name = &parts[key];
            if *old != new || crop(&before_pixels, *old) != crop(&after_pixels, new) {
                needed.push(name);
            } else {
                wasted.push(name);
                if !CHROME.contains(&key.as_str()) && case != "forced quiet commit" {
                    for cell in cell_names(deps.get(key), &names).intersection(&cells) {
                        *self.rank.panes.entry(cell).or_default() += 1;
                        self.rank
                            .readers
                            .entry(cell)
                            .or_default()
                            .insert(name.split(" #").next().unwrap().to_owned());
                    }
                }
            }
        }
        let panes = list(
            rebuilt
                .iter()
                .filter(|key| !CHROME.contains(&key.as_str()))
                .map(|key| &parts[key]),
        );
        let chrome = list(rebuilt.iter().filter(|key| CHROME.contains(&key.as_str())));
        println!(
            "ROW|{case}|{page}|{}|{panes}|{chrome}|{}|{}",
            list(cells),
            list(needed),
            list(wasted)
        );
        for (id, sites) in writes {
            println!(
                "WRITE|{case}|{page}|{}|{}",
                names[&id],
                list(sites.keys().map(|(path, line)| format!("{path}:{line}")))
            );
        }
    }
}

#[test]
#[ignore = "prints arrival measurements; run cargo test --locked arrivals::arrival_matrix -- --ignored --nocapture"]
fn arrival_matrix() {
    let mut probe = Probe::new();
    inputs::matrix(&mut probe);
    for (kind, reads) in probe.readers {
        println!("READ-LIVE|{kind}|{}", list(reads));
    }
    probe.rank.print("arrivals");
}

#[test]
#[ignore = "prints typing measurements; run cargo test --locked arrivals::typing_matrix -- --ignored --nocapture"]
fn typing_matrix() {
    use super::{click, focus_message_box, press_key, press_text};
    use alfonso_core::model::AskKind;
    use rune::Key;

    let mut probe = Probe::new();
    for page in [
        "Focus",
        busy_fleet::EIGHT_CHATS,
        "Rooms",
        "Fleet",
        "Settings",
        "Ask question",
    ] {
        trace();
        let mut rt = busy_fleet::window(if page == "Ask question" {
            "Focus"
        } else {
            page
        });
        settle(&mut rt, 4);
        let chat = match page {
            "Focus" | busy_fleet::EIGHT_CHATS => Some(focus_message_box(&mut rt)),
            "Rooms" => {
                let (pane, _) = rt
                    .state
                    .shown_panes(crate::state::FIRST)
                    .into_iter()
                    .find(|(_, kind)| *kind == Component::Room)
                    .unwrap();
                let field = rect_of(&rt, &crate::panes::room_posts::box_key(pane)).unwrap();
                click(&mut rt, field);
                None
            }
            "Fleet" => {
                press_key(&mut rt, Key::Command('k'));
                None
            }
            "Settings" => {
                let field = rt
                    .elements()
                    .into_iter()
                    .find(|el| {
                        el.visible[2] > 0.
                            && el.visible[3] > 0.
                            && el
                                .key
                                .as_deref()
                                .is_some_and(|key| key.starts_with("settings-value-"))
                            && matches!(el.role, "textbox" | "text field" | "text input")
                    })
                    .unwrap();
                click(&mut rt, field.rect);
                None
            }
            "Ask question" => {
                rt.update(|s, _| {
                    let id = s
                        .model
                        .asks
                        .iter()
                        .find(|ask| ask.kind == AskKind::Ask)
                        .unwrap()
                        .id
                        .clone();
                    assert!(crate::panes::ask_dialog::open(
                        s,
                        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
                        &id
                    ));
                });
                settle(&mut rt, 4);
                press_text(&mut rt, "q");
                None
            }
            _ => unreachable!(),
        };
        settle(&mut rt, 4);
        let focused = |rt: &Runtime<App>| {
            rt.elements()
                .into_iter()
                .find(|el| el.focused && el.caret.is_some())
                .unwrap_or_else(|| panic!("{page}: no focused input"))
                .text
                .unwrap_or_default()
        };
        let before = focused(&rt);
        probe.one_frame(&mut rt, "letter x", page, |rt| press_text(rt, "x"));
        let after = focused(&rt);
        assert_ne!(before, after, "{page}: the letter was not shown");
        assert!(after.contains('x'));
        if let Some(chat) = chat {
            assert!(rt.state.composer(&chat).unwrap().draft.text.contains('x'));
        }
    }
    probe.rank.print("typing");
}
