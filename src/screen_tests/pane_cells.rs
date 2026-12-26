use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::Location;

use rune::Runtime;

use crate::shown_fields;
use crate::state::App;
use crate::views::Component;

use super::{focus_message_box, press_text, settle, window_of};

type Pane = (u64, &'static str);
pub(super) type Writes = BTreeMap<u64, BTreeMap<(&'static str, u32), usize>>;

#[derive(Default)]
struct Frame {
    builds: BTreeMap<Pane, usize>,
    writes: Writes,
}

thread_local! {
    static FRAME: RefCell<Option<Frame>> = const { RefCell::new(None) };
    static BUILDS: RefCell<BTreeMap<u64, usize>> = const { RefCell::new(BTreeMap::new()) };
    static CHROME: RefCell<BTreeMap<&'static str, usize>> = const { RefCell::new(BTreeMap::new()) };
}

/// Counts one build of a part of the window's chrome (`rail`, `status` or
/// `title-bar`), called from inside that part's region. A debug build also
/// builds every kept region once more to compare it with what was kept, and
/// throws that result away; such a build must not count. Rune records a
/// region's reads only for a build it keeps, so the call is counted only
/// while reads are being recorded.
pub(crate) fn chrome_built(name: &'static str) {
    let recording = rune::tracked::pause();
    rune::tracked::resume(recording);
    if recording > 0 {
        CHROME.with_borrow_mut(|builds| *builds.entry(name).or_default() += 1);
    }
}

/// How many times the chrome `name` has been built on this thread.
pub(crate) fn chrome_builds(name: &str) -> usize {
    CHROME.with_borrow(|builds| builds.get(name).copied().unwrap_or(0))
}

const CHROME_PARTS: [&str; 3] = ["rail", "status", "title-bar"];

/// The parts of the chrome built by `one_frame`.
fn chrome_built_by(
    rt: &mut Runtime<App>,
    one_frame: impl FnOnce(&mut Runtime<App>),
) -> Vec<&'static str> {
    let before = CHROME_PARTS.map(chrome_builds);
    one_frame(rt);
    CHROME_PARTS
        .into_iter()
        .zip(before)
        .filter(|(name, before)| chrome_builds(name) != *before)
        .map(|(name, _)| name)
        .collect()
}

pub(crate) fn built(id: u64, component: Component) {
    FRAME.with_borrow_mut(|frame| {
        if let Some(frame) = frame {
            *frame.builds.entry((id, component.title())).or_default() += 1;
        }
    });
    // Rune records a region's cell reads only while it really builds the
    // region. Its debug check of a kept region calls the same closure again
    // outside that recording and throws the result away, so only a call made
    // while reads are recorded is a build that lands.
    let recording = rune::tracked::pause();
    rune::tracked::resume(recording);
    if recording > 0 {
        BUILDS.with_borrow_mut(|builds| *builds.entry(id).or_default() += 1);
    }
}

/// How many times pane `id` has been built on this thread, counting only the
/// builds that land, in a debug build as in a release build.
pub(crate) fn builds_of(id: u64) -> usize {
    BUILDS.with_borrow(|builds| builds.get(&id).copied().unwrap_or(0))
}

pub(crate) fn wrote(id: u64, at: &Location<'static>) {
    FRAME.with_borrow_mut(|frame| {
        if let Some(frame) = frame {
            *frame
                .writes
                .entry(id)
                .or_default()
                .entry((at.file(), at.line()))
                .or_default() += 1;
        }
    });
}

struct Changes {
    builds: BTreeMap<Pane, usize>,
    cells: Vec<&'static str>,
}

fn measure(
    rt: &mut Runtime<App>,
    label: &str,
    one_frame: impl FnOnce(&mut Runtime<App>),
) -> Changes {
    let before = shown_fields::versions(&rt.state);
    eprintln!("BEGIN {label}");
    let (builds, writes) = record_frame(rt, one_frame);
    let mut cells = Vec::new();
    for (was, now) in before.into_iter().zip(shown_fields::versions(&rt.state)) {
        assert_eq!(was.name, now.name);
        assert_eq!(
            was.id, now.id,
            "{} was replaced instead of written",
            was.name
        );
        if was.version != now.version {
            cells.push(now.name);
            eprintln!(
                "  {} cell {} v{} -> v{}",
                now.name, now.id, was.version, now.version
            );
            if let Some(sites) = writes.get(&now.id) {
                for ((path, line), count) in sites {
                    eprintln!("    {path}:{line} ×{count}");
                }
            }
        }
    }
    eprintln!("  pane closures {builds:?}");
    eprintln!("END {label}");
    Changes { builds, cells }
}

pub(super) fn record_frame(
    rt: &mut Runtime<App>,
    one_frame: impl FnOnce(&mut Runtime<App>),
) -> (BTreeMap<Pane, usize>, Writes) {
    FRAME.with_borrow_mut(|frame| assert!(frame.replace(Frame::default()).is_none()));
    one_frame(rt);
    let Frame { builds, writes } = FRAME.with_borrow_mut(|frame| frame.take().unwrap());
    (builds, writes)
}

#[test]
fn idle_frame_writes_no_cells_and_builds_no_panes() {
    let mut rt = window_of((1728., 1080.));
    let views: Vec<_> = rt
        .state
        .views()
        .iter()
        .map(|view| view.id.clone())
        .collect();
    let mut failures = Vec::new();
    for view in views {
        rt.update(|s, _| s.show_view_keyed(&view));
        settle(&mut rt, 12);
        let changes = measure(&mut rt, &format!("idle {view}"), |rt| {
            // Ask for a commit with the same inputs. A window at rest would
            // not ask for a draw, so it would never exercise the pane cache.
            rt.invalidate();
            rt.frame(0.);
        });
        if !changes.cells.is_empty() || (!cfg!(debug_assertions) && !changes.builds.is_empty()) {
            failures.push(view);
        }
    }
    // The loop shows the status page with nothing read. Shown from the
    // scenes' reading, with its brain at rest and with a module's details
    // and log open, it is as still.
    for name in ["status-page", "status-page-details"] {
        let scene = status_page_scene(name);
        rt.update(|s, _| scene(s));
        settle(&mut rt, 12);
        let changes = measure(&mut rt, &format!("idle {name}"), |rt| {
            rt.invalidate();
            rt.frame(0.);
        });
        if !changes.cells.is_empty() || (!cfg!(debug_assertions) && !changes.builds.is_empty()) {
            failures.push(name.into());
        }
    }
    assert!(
        failures.is_empty(),
        "idle frames changed cells or built panes: {failures:?}"
    );
}

/// The status page's picture scene named `name`.
fn status_page_scene(name: &str) -> fn(&mut App) {
    crate::panes::status_page::scenes::SCENES
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .1
}

/// A `supervisor.list` reply whose CPU figures changed but whose modules'
/// health didn't gives the brain no new picture to paint. The brain's
/// compositor paints only when the view the page gives it differs from the
/// one it painted last, and asks for frames of its own only while that
/// view turns or fades; each frame's view is compared here as it compares
/// them. The list's words change, which shows the replies arrived.
#[test]
fn list_replies_that_change_only_cpu_paint_no_new_brain() {
    use std::time::{Duration, Instant};

    let mut rt = window_of((1440., 900.));
    let degraded = status_page_scene("status-page");
    rt.update(|s, _| degraded(s));
    let window = rt.state.windows.first_id();
    let number = rt.state.windows.number(window) as f32;
    let view = |rt: &Runtime<App>| {
        let now = Duration::from_secs_f64(rt.clock.max(0.));
        crate::panes::status_page::brain_view(&rt.state, [number, 0., 0., 0.], now)
            .expect("the page shows the brain")
    };
    // The parts' colours fade in when the page first shows them.
    for _ in 0..600 {
        rt.frame(1. / 60.);
        if !view(&rt).animating {
            break;
        }
    }
    let mut last = view(&rt);
    assert!(!last.animating, "the brain comes to rest");
    let vault_row = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .filter_map(|element| element.label)
            .find(|label| label.starts_with("Credential Vault, degraded"))
            .expect("Credential Vault's row")
    };
    let before = vault_row(&rt);
    let later = Instant::now() + Duration::from_secs(60);
    let mut paints = 0;
    // The second reply's counters grew by two seconds of the sample's CPU
    // in one, so CPU now doubles.
    for (at, seconds) in [(later, 100.), (later + Duration::from_secs(1), 102.)] {
        rt.update(move |s, _| {
            crate::panes::status_page::scenes::read_list(s, true, at, seconds);
        });
        for _ in 0..4 {
            rt.frame(1. / 60.);
            let now = view(&rt);
            assert!(!now.animating, "nothing turns or fades");
            if now != last {
                paints += 1;
                last = now;
            }
        }
    }
    let after = vault_row(&rt);
    assert!(before.contains("CPU 0.2%"), "{before}");
    assert!(after.contains("CPU 0.4%"), "the replies arrived: {after}");
    assert_eq!(paints, 0, "the brain was given a new picture to paint");
}

/// The window's own app can't reach Subconscious in a test, so its connected
/// poll never runs here. This is the nearest a test gets: a live model with
/// its minute clock running, and the stand-in connections the poll's test
/// paths send to (device approvals and permissions, thumbnails, settings,
/// commands and detail pages). On every default page and place, a frame with
/// nothing arriving writes no cell and builds no pane, counting only the
/// builds that land, in a debug build as in a release build.
#[test]
fn idle_frame_with_stand_in_connections_writes_no_cells_and_builds_no_panes() {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| {
        s.model.source = alfonso_core::model::Source::Live;
        s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(s.model.now)));
        s.computer_calls = Some(Default::default());
        s.settings_reads.calls = Some(Vec::new());
        s.data.detail_pages.calls = Some(Vec::new());
        s.data.commands.calls = Some(Box::new(|_, _| None));
    });
    let views: Vec<_> = rt
        .state
        .views()
        .iter()
        .map(|view| view.id.clone())
        .collect();
    let mut failures = Vec::new();
    for view in views {
        rt.update(|s, _| s.show_view_keyed(&view));
        settle(&mut rt, 12);
        let panes: Vec<u64> = rt
            .state
            .shown_panes(crate::state::FIRST)
            .iter()
            .map(|(id, _)| *id)
            .collect();
        let before: Vec<usize> = panes.iter().map(|id| builds_of(*id)).collect();
        let changes = measure(&mut rt, &format!("idle with stand-ins {view}"), |rt| {
            rt.invalidate();
            rt.frame(0.);
        });
        let built: Vec<u64> = panes
            .iter()
            .zip(before)
            .filter(|(id, before)| builds_of(**id) != *before)
            .map(|(id, _)| *id)
            .collect();
        if !changes.cells.is_empty() || !built.is_empty() {
            failures.push((view, changes.cells, built));
        }
    }
    assert!(
        failures.is_empty(),
        "idle frames changed cells or built panes: {failures:?}"
    );
    // The count sees a build that lands when the Focus chat's reader changes.
    rt.update(|s, _| s.show_view_keyed("Focus"));
    settle(&mut rt, 12);
    let panes: Vec<u64> = rt
        .state
        .shown_panes(crate::state::FIRST)
        .iter()
        .map(|(id, _)| *id)
        .collect();
    let before: usize = panes.iter().map(|id| builds_of(*id)).sum();
    rt.update(|s, _| {
        let agent = s.current_agent(crate::state::FIRST).unwrap().to_owned();
        s.edit_chat_reader(crate::state::FIRST, 4, &agent, |_, _| {});
    });
    rt.frame(0.);
    assert!(panes.iter().map(|id| builds_of(*id)).sum::<usize>() > before);
}

/// A frame with nothing arriving writes no cell and builds no pane on a
/// window whose panes have something picked, opened or held: a room with its
/// feed, a run, a flow, artifacts and a review in the reader, a reached
/// permission card, a computer's details, a chat with a draft and one with a
/// staged file, and a module's settings. The default pages show few of
/// these, and a poll that borrows a picked thing's state mutably only to
/// look at it builds its pane on every frame.
#[test]
fn idle_frame_with_things_picked_writes_no_cells_and_builds_no_panes() {
    let states: &[Opened] = &[
        ("rooms-live", |rt| scene(rt, "rooms-live")),
        ("Runs list", |rt| {
            rt.update(|s, _| crate::panes::analytics::runs_scenes::day(s));
        }),
        ("Runs detail with calls", |rt| {
            rt.update(|s, _| crate::panes::analytics::runs_scenes::detail_calls(s));
        }),
        ("flows-live", |rt| scene(rt, "flows-live")),
        ("artifacts-live", |rt| scene(rt, "artifacts-live")),
        ("reader-markdown", |rt| scene(rt, "reader-markdown")),
        ("reader-review", |rt| scene(rt, "reader-review")),
        ("computers-live", |rt| scene(rt, "computers-live")),
        ("chat-composer-send", |rt| scene(rt, "chat-composer-send")),
        ("chat-files-mixed", |rt| scene(rt, "chat-files-mixed")),
        ("settings-fields", |rt| scene(rt, "settings-fields")),
        ("permission reached", |rt| {
            rt.update(|s, tx| {
                crate::live_permission_readings(s);
                crate::pane_outside(s, Component::Permissions);
                tx.focus(crate::holder::pane_key(2), false);
            });
            settle(rt, 4);
            rt.key(rune::KeyEvent {
                key: rune::Key::Down,
                mods: rune::Mods::default(),
            });
            rt.frame(0.);
        }),
    ];
    let mut failures = Vec::new();
    for (name, open) in states {
        let mut rt = window_of((1728., 1080.));
        open(&mut rt);
        settle(&mut rt, 12);
        let (built, cells) = panes_built(&mut rt, |rt| {
            rt.invalidate();
            rt.frame(0.);
        });
        if !cells.is_empty() || !built.is_empty() {
            failures.push((*name, cells, built));
        }
    }
    assert!(
        failures.is_empty(),
        "idle frames changed cells or built panes: {failures:?}"
    );
}

/// A state to rest a window in: its name, and how to open it.
type Opened = (&'static str, fn(&mut Runtime<App>));

/// Opens the picture scene named `name` in the window.
fn scene(rt: &mut Runtime<App>, name: &str) {
    let (_, apply) = crate::SCENES
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"));
    rt.update(|s, _| apply(s));
}

#[test]
fn typing_in_focus_writes_the_draft_and_builds_only_its_chat() {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| s.show_view_keyed("Focus"));
    settle(&mut rt, 12);
    let agent = focus_message_box(&mut rt);
    settle(&mut rt, 12);
    let pane = rt
        .state
        .windows
        .first()
        .focused_pane
        .expect("the chat pane holds the keyboard");
    assert!(rt.state.composer(&agent).unwrap().draft.text.is_empty());
    let changes = measure(&mut rt, "typed x in Focus", |rt| press_text(rt, "x"));
    assert_eq!(
        rt.state.composer(&agent).unwrap().draft.text,
        "x",
        "the edit reached the draft"
    );
    // Debug Rune calls reused closures for comparison, and discards those
    // elements. Only release closure counts measure the builds that land.
    assert!(
        changes.cells == ["App::drafts", "App::chat_composers", "Boxes::chats"]
            && (cfg!(debug_assertions)
                || changes.builds.len() == 1
                    && changes.builds.keys().all(|(built, _)| *built == pane)),
        "typing wrote {:?} and built {:?}",
        changes.cells,
        changes.builds,
    );
}

/// The panes in sight whose build landed during `one_frame`, counted as
/// `builds_of` counts them, so the same in a debug build as in a release one,
/// and the cells written in it, to say why.
pub(crate) fn panes_built(
    rt: &mut Runtime<App>,
    one_frame: impl FnOnce(&mut Runtime<App>),
) -> (Vec<u64>, Vec<String>) {
    let panes: Vec<u64> = rt
        .state
        .shown_panes(crate::state::FIRST)
        .iter()
        .map(|(id, _)| *id)
        .collect();
    let before: Vec<usize> = panes.iter().map(|id| builds_of(*id)).collect();
    // `measure` also prints, with --nocapture, the statements that wrote.
    let cells = measure(rt, "one frame", one_frame)
        .cells
        .into_iter()
        .map(str::to_owned)
        .collect();
    let built = panes
        .iter()
        .zip(before)
        .filter(|(id, before)| builds_of(**id) != *before)
        .map(|(id, _)| *id)
        .collect();
    (built, cells)
}

#[test]
fn a_letter_in_a_chats_box_builds_that_chats_pane_and_no_other() {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| s.show_view_keyed("Focus"));
    settle(&mut rt, 12);
    let agent = focus_message_box(&mut rt);
    settle(&mut rt, 12);
    let pane = rt
        .state
        .windows
        .first()
        .focused_pane
        .expect("the chat pane holds the keyboard");
    let (built, cells) = panes_built(&mut rt, |rt| press_text(rt, "x"));
    assert!(
        rt.state.composer(&agent).unwrap().draft.text.ends_with('x'),
        "the letter reached the draft"
    );
    assert_eq!(
        built,
        [pane],
        "a letter in the chat's box built {built:?}, writing {cells:?}"
    );
}

#[test]
fn a_letter_in_the_command_list_builds_no_pane() {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| s.show_view_keyed("Fleet"));
    settle(&mut rt, 12);
    super::press_key(&mut rt, rune::Key::Command('k'));
    settle(&mut rt, 12);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::Commands(_))
    ));
    assert!(rt.elements().iter().any(|e| e.focused && e.caret.is_some()));
    let (built, cells) = panes_built(&mut rt, |rt| press_text(rt, "x"));
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.text.as_deref() == Some("x")),
        "the letter reached the command list's field"
    );
    assert!(
        built.is_empty(),
        "a letter in the command list built {built:?}, writing {cells:?}"
    );
}

#[test]
fn a_letter_in_an_open_asks_field_builds_no_pane() {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| s.show_view_keyed("Focus"));
    settle(&mut rt, 12);
    rt.update(|s, _| {
        let id = s
            .model
            .asks
            .iter()
            .find(|ask| ask.kind == alfonso_core::model::AskKind::Ask)
            .expect("the sample has an ask")
            .id
            .clone();
        assert!(crate::panes::ask_dialog::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id
        ));
    });
    settle(&mut rt, 12);
    // q moves the keyboard into the field that asks the Alfonso a question.
    press_text(&mut rt, "q");
    settle(&mut rt, 12);
    assert!(rt.elements().iter().any(|e| e.focused && e.caret.is_some()));
    let (built, cells) = panes_built(&mut rt, |rt| press_text(rt, "x"));
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.text.as_deref().is_some_and(|text| text.ends_with('x'))),
        "the letter reached the ask's field"
    );
    assert!(
        built.is_empty(),
        "a letter in the ask built {built:?}, writing {cells:?}"
    );
}

/// Settles the window and checks it is at rest: a frame that builds the
/// window again builds no pane and writes no cell, so every pane in sight is
/// kept from here.
pub(crate) fn assert_kept(rt: &mut Runtime<App>) {
    settle(rt, 12);
    let (built, cells) = panes_built(rt, |rt| {
        rt.invalidate();
        rt.frame(0.);
    });
    assert!(
        built.is_empty() && cells.is_empty(),
        "the window was not at rest: it built {built:?} and wrote {cells:?}"
    );
}

/// Applies `change` to the app's state, as a reply or a notice lands, draws
/// one frame and returns the panes that frame built. Nothing else asks for a
/// build: a pane built here was built because of the change.
pub(crate) fn after_change(rt: &mut Runtime<App>, change: impl FnOnce(&mut App)) -> Vec<u64> {
    panes_built(rt, |rt| {
        rt.update(|s, _| change(s));
        rt.frame(0.);
    })
    .0
}

/// The Focus page at rest, its chat's box holding the keyboard or not.
fn focus_page() -> Runtime<App> {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| s.show_view_keyed("Focus"));
    settle(&mut rt, 12);
    rt
}

/// Applies `change` to the app's state and draws the frame after it,
/// returning the parts of the chrome that frame built.
fn after(rt: &mut Runtime<App>, change: impl FnOnce(&mut App, &mut rune::Tx)) -> Vec<&'static str> {
    chrome_built_by(rt, |rt| {
        rt.update(change);
        rt.frame(0.);
    })
}

#[test]
fn a_letter_in_a_chats_box_builds_none_of_the_windows_chrome() {
    let mut rt = focus_page();
    let agent = focus_message_box(&mut rt);
    settle(&mut rt, 12);
    let built = chrome_built_by(&mut rt, |rt| press_text(rt, "x"));
    assert!(rt.state.composer(&agent).unwrap().draft.text.ends_with('x'));
    assert_eq!(
        built,
        [] as [&str; 0],
        "a letter built the window's {built:?}"
    );
}

#[test]
fn a_need_count_changing_builds_the_rail_and_the_title_bar() {
    let mut rt = focus_page();
    let total = rt.state.model.needs_total();
    assert!(total > 0, "the sample has something that needs the person");
    let built = after(&mut rt, |s, _| {
        s.model.asks.pop();
    });
    assert_eq!(rt.state.model.needs_total(), total - 1);
    assert!(
        built.contains(&"rail") && built.contains(&"title-bar"),
        "a need count changing built {built:?}"
    );
}

#[test]
fn the_alfonso_in_focus_changing_builds_the_rail() {
    let mut rt = focus_page();
    let current = rt
        .state
        .current_agent(crate::state::FIRST)
        .map(str::to_owned);
    let other = rt
        .state
        .model
        .agents
        .iter()
        .map(|agent| agent.id.clone())
        .find(|id| Some(id) != current.as_ref())
        .expect("another Fonso");
    let built = after(&mut rt, |s, tx| s.show_alfonso(&other, tx));
    assert_ne!(
        rt.state
            .current_agent(crate::state::FIRST)
            .map(str::to_owned),
        current
    );
    assert!(
        built.contains(&"rail"),
        "the Fonso in focus changing built {built:?}"
    );
}

#[test]
fn a_room_becoming_unread_builds_the_rail() {
    use alfonso_core::wire::snapshot::Update;
    let mut rt = focus_page();
    let rows = |unread: u64| {
        move |s: &mut App, _: &mut rune::Tx| {
            crate::room_readings(s);
            let rows = s
                .data
                .rooms
                .rows
                .values()
                .cloned()
                .map(|mut room| {
                    room.unread = Some(unread);
                    room
                })
                .collect();
            s.data.apply_rooms(Update::All { rows, at: None });
        }
    };
    rt.update(rows(0));
    settle(&mut rt, 12);
    assert!(super::rect_of(&rt, "rooms-unread").is_none());
    let built = after(&mut rt, rows(3));
    assert!(
        built.contains(&"rail"),
        "a room becoming unread built {built:?}"
    );
    assert!(
        super::rect_of(&rt, "rooms-unread").is_some()
            || super::rect_of(&rt, "rooms-mentions").is_some(),
        "the Rooms place shows nothing unread"
    );
}

#[test]
fn the_rail_opening_and_closing_builds_the_rail() {
    let mut rt = focus_page();
    for _ in 0..2 {
        let built = after(&mut rt, |s, _| {
            *s.windows.first_mut().rail_open = !*s.windows.first().rail_open
        });
        assert!(
            built.contains(&"rail"),
            "the rail opening or closing built {built:?}"
        );
    }
}

#[test]
fn keyboard_focus_moving_to_another_pane_builds_the_status_bar() {
    let mut rt = focus_page();
    let panes: Vec<u64> = rt
        .state
        .shown_panes(crate::state::FIRST)
        .iter()
        .map(|(id, _)| *id)
        .collect();
    assert!(panes.len() > 1);
    let (first, second) = (panes[0], panes[1]);
    rt.update(move |_, tx| tx.focus(crate::holder::pane_key(first), false));
    settle(&mut rt, 12);
    assert_eq!(*rt.state.windows.first().focused_pane, Some(first));
    let built = chrome_built_by(&mut rt, |rt| {
        rt.update(move |_, tx| tx.focus(crate::holder::pane_key(second), false));
        rt.frame(0.);
        rt.frame(0.);
    });
    assert_eq!(*rt.state.windows.first().focused_pane, Some(second));
    assert!(built.contains(&"status"), "focus moving built {built:?}");
}

#[test]
fn the_link_changing_builds_the_status_bar() {
    let mut rt = focus_page();
    let built = after(&mut rt, |s, _| {
        *s.data.link = alfonso_core::wire::Link::Unavailable("recorded refusal".into());
    });
    assert!(
        built.contains(&"status"),
        "the link changing built {built:?}"
    );
}

#[test]
fn a_view_opening_and_a_page_being_added_build_the_title_bar_and_the_rail() {
    let mut rt = focus_page();
    let other = rt
        .state
        .views()
        .iter()
        .find(|view| view.id != rt.state.view_of(crate::state::FIRST).id && view.reach().is_some())
        .expect("another view")
        .id
        .clone();
    let opened = other.clone();
    let built = after(&mut rt, move |s, tx| s.open_view(&opened, tx));
    assert_eq!(rt.state.view_of(crate::state::FIRST).id, other);
    assert!(
        built.contains(&"title-bar") && built.contains(&"rail"),
        "a view opening built {built:?}"
    );
    rt.update(|s, _| s.show_view_keyed("Focus"));
    settle(&mut rt, 12);
    let pages = rt.state.views().len();
    let built = after(&mut rt, |s, tx| {
        crate::pages::act(s, alfonso_core::views::PageAction::Duplicate, tx)
    });
    assert_eq!(rt.state.views().len(), pages + 1, "no page was added");
    assert!(
        built.contains(&"title-bar"),
        "a page being added built {built:?}"
    );
}
