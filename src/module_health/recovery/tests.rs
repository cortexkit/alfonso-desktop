use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

use alfonso_core::wire::recognition::Cdhash;
use rune::accesskit::Action;
use rune::clipboard::MemoryClipboard;
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::dialog::Dialog;
use crate::module_health::{scenes, welcome};
use crate::screen_tests::{click, rect_of, settle, window_of, window_starting};
use crate::source::connection::testing::LinkControl;

mod behind;

/// The size of the pictures the page was designed in and its look agreed on,
/// and the least size a window can have.
const APPROVED: (f32, f32) = (1280., 800.);
const LEAST: (f32, f32) = alfonso_core::placement::MIN_SIZE;

const SCENES: [fn(&mut App); 5] = [
    scenes::untrusted,
    scenes::untrusted_long_path,
    scenes::installed,
    scenes::unchecked,
    scenes::unchecked_without_build,
];

/// Every state of the page, those of asking to trust this build included.
fn every_scene() -> impl Iterator<Item = fn(&mut App)> {
    SCENES
        .into_iter()
        .chain(scenes::TRUST.iter().map(|(_, scene)| *scene))
}

thread_local! {
    static PRESSED: RefCell<Vec<Button>> = const { RefCell::new(Vec::new()) };
    /// The number of the file at the running program's path.
    static FILE: Cell<u64> = const { Cell::new(1) };
}

/// Notes each press that reached the page's first button.
pub(super) fn pressed(button: Button) {
    PRESSED.with_borrow_mut(|pressed| pressed.push(button));
}

thread_local! {
    static SPOKEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Notes each sentence a screen reader was given about an attempt to have
/// this build trusted.
pub(super) fn spoke(words: &str) {
    SPOKEN.with_borrow_mut(|spoken| spoken.push(words.to_owned()));
}

pub(crate) fn take_spoken() -> Vec<String> {
    SPOKEN.with_borrow_mut(std::mem::take)
}

fn take_pressed() -> Vec<Button> {
    PRESSED.with_borrow_mut(std::mem::take)
}

fn look(_: &Path) -> Option<FileIdentity> {
    Some(FileIdentity {
        device: 1,
        file: FILE.get(),
        size: 2,
        modified: (3, 4),
    })
}

fn with(size: (f32, f32), scene: fn(&mut App)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| scene(s));
    settle(&mut rt, 4);
    rt
}

fn untrusted() -> Recovery {
    Recovery::Untrusted {
        cdhash: Cdhash::read(&"0a".repeat(20)).unwrap(),
        can_ask: false,
    }
}

/// The running program is in `bundle`, and its file is the one it started
/// from until `FILE` changes.
pub(crate) fn runs_from(s: &mut App, bundle: &str) {
    FILE.set(1);
    let program = PathBuf::from(bundle).join("Contents/MacOS/alfonso-desktop");
    *s.trust_command = TrustCommand::of(RunningProgram::remember_as(program, look), look);
}

/// Another build lies at the program's path from now on.
pub(crate) fn replace_program() {
    FILE.set(2);
}

/// A window whose tries `LinkControl` answers, on the page after its first.
fn live(state: Recovery) -> (Runtime<App>, LinkControl, impl FnOnce()) {
    let mut rt = window_of(APPROVED);
    let (live, control) = LinkControl::start();
    rt.update(|s, _| {
        runs_from(s, "/Applications/Alfonso.app");
        s.model.source = alfonso_core::model::Source::Live;
        *s.data.link = Link::Connecting;
        *s.live = Some(live);
    });
    control.attempt().send(Link::Recovery(state)).unwrap();
    let timer = control.timer(1);
    refresh(&mut rt);
    (rt, control, timer)
}

/// Lets the window take what arrived, as a wake does.
fn refresh(rt: &mut Runtime<App>) {
    rt.update(|_, _| {});
    settle(rt, 3);
}

fn drawn(rt: &Runtime<App>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn keyed(rt: &Runtime<App>, key: &str) -> ElementInfo {
    drawn(rt)
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not drawn"))
}

fn texts(rt: &Runtime<App>) -> Vec<String> {
    drawn(rt).into_iter().filter_map(|e| e.text).collect()
}

fn holding(rt: &Runtime<App>, words: &str) -> ElementInfo {
    drawn(rt)
        .into_iter()
        .find(|e| e.text.as_deref() == Some(words))
        .unwrap_or_else(|| panic!("{words:?} is not drawn"))
}

fn keyboard_at(rt: &Runtime<App>) -> Option<String> {
    drawn(rt)
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

fn focus(rt: &mut Runtime<App>, key: &str) {
    rt.update(|_, tx| tx.focus(key, true));
    settle(rt, 1);
    assert_eq!(keyboard_at(rt).as_deref(), Some(key));
}

fn press_key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    // Each tap is its own click, never the second of a double click.
    settle(rt, 35);
    let at = keyed(rt, key).rect;
    click(rt, at);
    settle(rt, 3);
}

fn doctor_open(rt: &Runtime<App>) -> bool {
    matches!(&*rt.state.windows.first().dialog, Some(Dialog::Doctor(_)))
}

fn clipboard(rt: &mut Runtime<App>) -> MemoryClipboard {
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    clipboard.set_text("unchanged");
    clipboard
}

fn copied(clipboard: &MemoryClipboard) -> String {
    clipboard.content().unwrap().text().to_owned()
}

/// What the page says, from top to bottom, and what its controls are called.
fn page(s: &App) -> Page {
    trust::page(
        s,
        shows(s).expect("Subconscious doesn't recognise this copy"),
    )
}

fn frame_drawn(rt: &Runtime<App>) -> bool {
    ["title-bar", "rail", "link", "view"]
        .iter()
        .any(|key| rect_of(rt, key).is_some())
}

#[test]
fn a_page_state_takes_every_window_until_a_later_try_opens_the_workspace() {
    let (mut rt, control, timer) = live(untrusted());
    crate::windows::let_tests_open_windows();
    rt.update(crate::windows::new_window);
    settle(&mut rt, 2);
    let b = rt.shared_window_keys()[0].to_owned();
    let each = |rt: &mut Runtime<App>, page: bool, when: &str| {
        for window in ["the first window", "the second window"] {
            let check = |rt: &mut Runtime<App>| {
                settle(rt, 3);
                assert_eq!(rect_of(rt, RECOVERY).is_some(), page, "{window} {when}");
                assert_eq!(frame_drawn(rt), !page, "{window} {when}");
            };
            if window == "the first window" {
                check(rt);
            } else {
                rt.with_window(&b, check)
                    .expect("the second window is open");
            }
        }
        for window in rt.state.windows.ids() {
            assert_eq!(welcome::covers(&rt.state, window), page, "{when}");
        }
    };
    each(&mut rt, true, "after the first try");

    timer();
    control
        .attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    // The answer comes over another thread, which may take a moment.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !matches!(*rt.state.data.link, Link::Connected { .. }) {
        assert!(std::time::Instant::now() < until, "the link never came");
        std::thread::sleep(std::time::Duration::from_millis(1));
        refresh(&mut rt);
    }
    refresh(&mut rt);
    each(&mut rt, false, "once the workspace opens");
}

/// These are the tops of each state's parts in the window, measured for a state
/// whose sentences take two lines. The system's font decides how many lines they
/// take: a line fewer moves what is above it down and what is below it up by half a
/// line, because the whole stays in the middle.
#[test]
fn each_state_stands_in_its_measured_places() {
    const LINE: f32 = 21.;
    type Picture = (fn(&mut App), [Option<f32>; 6]);
    /// Before a press on Trust this build, and while the person decides.
    const ASKS: [Option<f32>; 6] = [
        Some(275.),
        Some(355.),
        Some(405.),
        None,
        Some(463.),
        Some(497.),
    ];
    let pictures: [Picture; 6] = [
        (
            scenes::untrusted,
            [248.5, 328.5, 378.5, 436.5, 489.5, 523.5].map(Some),
        ),
        (
            scenes::unchecked,
            [
                Some(275.),
                Some(355.),
                Some(405.),
                None,
                Some(463.),
                Some(497.),
            ],
        ),
        (
            scenes::installed,
            [Some(292.), Some(372.), Some(422.), None, None, Some(480.)],
        ),
        (scenes::TRUST[0].1, ASKS),
        (scenes::TRUST[1].1, ASKS),
        // Trusted, and connecting again.
        (
            scenes::TRUST[2].1,
            [Some(314.), Some(394.), Some(444.), None, None, None],
        ),
    ];
    for (scene, tops) in pictures {
        let rt = with(APPROVED, scene);
        let page = page(&rt.state);
        let sentence = holding(&rt, page.line()).rect;
        let lines = (sentence[3] / LINE).round();
        assert!((sentence[3] - lines * LINE).abs() < 0.01);
        let up = (2. - lines) * LINE / 2.;
        let parts = [
            Some(keyed(&rt, COLUMN).rect),
            Some(holding(&rt, page.heading()).rect),
            Some(sentence),
            page.command().map(|_| keyed(&rt, COMMAND).rect),
            page.build().map(|words| holding(&rt, words).rect),
            page.button().map(|_| keyed(&rt, PRIMARY).rect),
        ];
        for (at, (part, top)) in parts.iter().zip(tops).enumerate() {
            let expected = top.map(|top| if at < 3 { top + up } else { top - up });
            let y = part.map(|[_, y, _, _]| y);
            assert!(
                match (y, expected) {
                    (Some(y), Some(expected)) => (y - expected).abs() < 0.01,
                    (y, expected) => y == expected,
                },
                "{page:?}: part {at} is at {y:?}, not {expected:?}"
            );
        }
        // The tile is the column's first part, and the command, Copy and the
        // buttons are as large as they were drawn.
        let tile = drawn(&rt)
            .into_iter()
            .find(|e| e.rect[2..] == [64., 64.])
            .expect("the tile is drawn");
        assert_eq!(tile.rect[0], 608.);
        assert_eq!(tile.rect[1], keyed(&rt, COLUMN).rect[1]);
        if page.button().is_some() {
            assert_eq!(keyed(&rt, PRIMARY).rect[3], 28.);
            assert_eq!(keyed(&rt, DOCTOR).rect[3], 28.);
        }
        if page.command().is_some() {
            assert_eq!(keyed(&rt, COMMAND).rect[3], 37.);
            assert_eq!(keyed(&rt, COPY).rect[2..], [34., 34.]);
        }
    }
}

/// Every part in the middle of the window, none cut or over another, and
/// every control in view, with long and short words alike.
#[test]
fn the_page_fits_at_its_least_size_and_with_a_long_path() {
    for size in [APPROVED, LEAST] {
        for (at, scene) in every_scene().enumerate() {
            let rt = with(size, scene);
            let page = page(&rt.state);
            let what = format!("scene {at} at {size:?}");
            let column = keyed(&rt, COLUMN).rect;
            assert!(
                (column[0] + column[2] / 2. - size.0 / 2.).abs() < 0.51
                    && (column[1] + column[3] / 2. - size.1 / 2.).abs() < 0.51,
                "{what}: the page is at {column:?}"
            );
            for element in drawn(&rt) {
                if element.text.is_none() && element.role != "button" {
                    continue;
                }
                let [x, y, w, h] = element.rect;
                assert!(
                    x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1,
                    "{what}: {element:?} leaves the window"
                );
                assert_eq!(element.visible, element.rect, "{what}: {element:?} is cut");
                assert!(!element.text_cut, "{what}: {element:?} is cut");
            }
            // From top to bottom, each part below the one before.
            let mut below = column[1] + 64.;
            let mut part = |rect: [f32; 4], name: &str| {
                assert!(rect[1] >= below, "{what}: {name} is over the part above");
                below = rect[1] + rect[3];
            };
            part(holding(&rt, page.heading()).rect, "the heading");
            part(holding(&rt, page.line()).rect, "the sentence");
            if let Some(words) = page.command() {
                let [x, y, w, h] = keyed(&rt, COMMAND).rect;
                part([x, y, w, h], "the command");
                // The words the box holds are the whole command, inside it.
                let words = holding(&rt, words);
                let [tx, ty, tw, th] = words.rect;
                let [_, laid_out] = words.text_size.expect("the command is text");
                assert!(tx >= x && ty >= y && tx + tw <= x + w && ty + th <= y + h);
                assert!(laid_out <= th + 0.01, "{what}: a line is cut");
                let copy = keyed(&rt, COPY).rect;
                assert!(copy[0] >= x + w && copy[0] + copy[2] <= column[0] + column[2]);
                assert!(copy[1] >= y - 0.01 && copy[1] + copy[3] <= y + h + 0.01);
            }
            if let Some(words) = page.build() {
                part(holding(&rt, words).rect, "the build");
            }
            if page.button().is_none() {
                assert!(rect_of(&rt, PRIMARY).is_none() && rect_of(&rt, DOCTOR).is_none());
                continue;
            }
            let (primary, doctor) = (keyed(&rt, PRIMARY).rect, keyed(&rt, DOCTOR).rect);
            part(primary, "the buttons");
            assert_eq!(doctor[0], primary[0] + primary[2] + 8., "{what}");
            assert_eq!(doctor[1], primary[1], "{what}");
        }
    }
    let rt = with(LEAST, scenes::untrusted_long_path);
    assert!(
        keyed(&rt, COMMAND).rect[3] > 2. * 19. + 18.,
        "the long path fits on two lines, so nothing here tested a wrap"
    );
}

#[test]
fn the_page_has_only_its_own_words_and_controls_and_calls_them_what_it_shows() {
    for scene in every_scene() {
        let rt = with(APPROVED, scene);
        let page = page(&rt.state);
        let button = page.button().map(Button::label);
        let mut words = vec![page.heading(), page.line()];
        words.extend(page.command());
        words.extend(page.build());
        words.extend(
            button
                .into_iter()
                .flat_map(|button| [button, CHECK_COMPUTER]),
        );
        assert_eq!(texts(&rt), words);
        assert!(!frame_drawn(&rt), "{page:?}: the frame is drawn");
        assert_eq!(
            rect_of(&rt, "dialog-surface"),
            None,
            "{page:?}: a dialog is drawn"
        );

        let elements = drawn(&rt);
        let named: Vec<_> = elements
            .iter()
            .filter(|e| e.focusable)
            .map(|e| {
                assert_eq!(e.role, "button");
                (e.key.as_deref().unwrap(), e.label.as_deref().unwrap())
            })
            .collect();
        let mut expected: Vec<_> = button
            .into_iter()
            .flat_map(|button| [(PRIMARY, button), (DOCTOR, "Check this computer")])
            .collect();
        if page.command().is_some() {
            expected.insert(0, (COPY, "Copy the command"));
        }
        assert_eq!(named, expected);
        let heading: Vec<_> = elements.iter().filter(|e| e.role == "heading").collect();
        assert_eq!(heading.len(), 1);
        assert_eq!(heading[0].label.as_deref(), Some(page.heading()));
    }
}

/// The command needs a look at the disk, which no draw takes. The page still
/// has it, and the keyboard, on the first frame it is in.
#[test]
fn the_command_is_there_from_the_first_frame_of_the_page() {
    let rt = window_starting(APPROVED, scenes::untrusted);
    assert_eq!(
        page(&rt.state).command(),
        Some("ck app trust \"/Users/ada/Applications/Alfonso.app\"")
    );
    assert!(rect_of(&rt, COMMAND).is_some() && rect_of(&rt, COPY).is_some());
    assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));

    let mut rt = window_of(APPROVED);
    assert!(rect_of(&rt, RECOVERY).is_none());
    rt.update(|s, _| scenes::untrusted(s));
    rt.frame(0.);
    assert!(rect_of(&rt, COMMAND).is_some() && rect_of(&rt, COPY).is_some());
    assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));
}

#[test]
fn copy_puts_exactly_the_shown_command_on_the_clipboard_even_when_it_is_wrapped() {
    for (bundle, wraps) in [
        ("/Users/ada/Ada's Apps/Alfonso.app".to_owned(), false),
        (
            format!(
                "/Users/ada/Ada's {}/Alfonso.app",
                "builds and tries/".repeat(9)
            ),
            true,
        ),
    ] {
        let mut rt = window_of(LEAST);
        rt.update(|s, _| {
            runs_from(s, &bundle);
            *s.data.link = Link::Recovery(untrusted());
        });
        settle(&mut rt, 3);
        let clipboard = clipboard(&mut rt);
        let command = format!("ck app trust \"{bundle}\"");
        assert_eq!(page(&rt.state).command(), Some(command.as_str()));
        let line = holding(&rt, &command);
        assert_eq!(line.rect[3] > 19., wraps, "{line:?}");
        tap(&mut rt, COPY);
        assert_eq!(copied(&clipboard), command);
        assert!(take_pressed().is_empty() && rect_of(&rt, RECOVERY).is_some());
    }
}

#[test]
fn a_program_replaced_while_its_command_shows_is_neither_copied_nor_offered_again() {
    let (mut rt, control, timer) = live(untrusted());
    let clipboard = clipboard(&mut rt);
    assert!(rect_of(&rt, COMMAND).is_some());
    focus(&mut rt, COPY);
    assert_eq!(keyboard_at(&rt).as_deref(), Some(COPY));
    FILE.set(2);
    press_key(&mut rt, Key::Enter);
    assert_eq!(copied(&clipboard), "unchanged");
    let neutral = |rt: &Runtime<App>, build: Option<&str>| {
        let page = Page::Unchecked {
            build: build.map(str::to_owned),
        };
        assert!(texts(rt).contains(&page.heading().to_owned()));
        assert!(texts(rt).contains(&page.line().to_owned()));
        assert_eq!(self::page(&rt.state), page);
        assert!(rect_of(rt, COPY).is_none() && rect_of(rt, COMMAND).is_none());
    };
    neutral(&rt, Some("Build 0a0a0a0a0a0a0a0a"));
    // Copy had the keyboard, and has gone.
    assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));

    // Each later answer looks again, though it is the same answer: the file
    // is back, and then another build has taken its place.
    FILE.set(1);
    timer();
    control.attempt().send(Link::Recovery(untrusted())).unwrap();
    let timer = control.timer(2);
    refresh(&mut rt);
    assert!(
        rect_of(&rt, COMMAND).is_some(),
        "the build's own file is back"
    );
    FILE.set(3);
    timer();
    control.attempt().send(Link::Recovery(untrusted())).unwrap();
    let _next = control.timer(3);
    refresh(&mut rt);
    neutral(&rt, Some("Build 0a0a0a0a0a0a0a0a"));
}

/// A try that ends with other parts on the page leaves the keyboard on the
/// control that had it.
#[test]
fn the_keyboard_stays_on_a_button_when_the_parts_above_it_change() {
    let mut rt = with(APPROVED, scenes::untrusted);
    for key in [PRIMARY, DOCTOR] {
        focus(&mut rt, key);
        for state in [
            Recovery::Installed,
            Recovery::Unchecked { cdhash: None },
            untrusted(),
        ] {
            rt.update(|s, _| *s.data.link = Link::Recovery(state));
            settle(&mut rt, 3);
            assert_eq!(keyboard_at(&rt).as_deref(), Some(key));
        }
    }
}

#[test]
fn an_untrusted_build_without_a_safe_command_gets_the_neutral_words_and_no_copy() {
    for bundle in [None, Some("/Users/ada/$HOME/Alfonso.app")] {
        let mut rt = window_of(APPROVED);
        rt.update(|s, _| {
            if let Some(bundle) = bundle {
                runs_from(s, bundle);
            }
            *s.data.link = Link::Recovery(untrusted());
        });
        settle(&mut rt, 3);
        let neutral = Page::Unchecked { build: None };
        assert!(texts(&rt).contains(&neutral.heading().to_owned()));
        assert!(texts(&rt).contains(&neutral.line().to_owned()));
        assert!(texts(&rt).contains(&"Build 0a0a0a0a0a0a0a0a".to_owned()));
        assert!(rect_of(&rt, COPY).is_none());
        assert_eq!(
            texts(&rt).iter().filter(|t| t.contains("ck app")).count(),
            0
        );
    }
}

/// The keyboard starts on the first button and goes round the controls, and
/// Return and a screen reader's press do on each what a click does.
#[test]
fn the_keyboard_and_a_screen_reader_reach_every_control() {
    for scene in SCENES {
        let mut rt = with(APPROVED, scene);
        let clipboard = clipboard(&mut rt);
        let _ = take_pressed();
        let page = page(&rt.state);
        let button = page.button().unwrap();
        let copy = page.command().map(str::to_owned);
        assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));

        let mut round = vec![DOCTOR, PRIMARY];
        if copy.is_some() {
            round.insert(1, COPY);
        }
        for key in round.iter().chain(&round) {
            press_key(&mut rt, Key::Tab);
            assert_eq!(keyboard_at(&rt).as_deref(), Some(*key), "{page:?}");
        }

        for by_key in [true, false] {
            let act = |rt: &mut Runtime<App>, key: &str| {
                if by_key {
                    focus(rt, key);
                    press_key(rt, Key::Enter);
                } else {
                    assert!(rt.accessibility_action(key, Action::Click, None));
                    settle(rt, 3);
                }
            };
            act(&mut rt, PRIMARY);
            assert_eq!(take_pressed(), [button], "{page:?}");
            if let Some(command) = &copy {
                clipboard.set_text("unchanged");
                act(&mut rt, COPY);
                assert_eq!(&copied(&clipboard), command);
            }
            act(&mut rt, DOCTOR);
            assert!(doctor_open(&rt), "{page:?}");
            assert!(rect_of(&rt, RECOVERY).is_some() && !frame_drawn(&rt));
            press_key(&mut rt, Key::Escape);
            assert!(!doctor_open(&rt), "{page:?}");
            // Not back on the button that opened it.
            assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY), "{page:?}");
        }
    }
}

#[test]
fn a_try_disables_the_first_button_in_place_and_never_moves_the_keyboard() {
    let (mut rt, control, first) = live(untrusted());
    let rested = keyed(&rt, PRIMARY);
    assert!(!rested.disabled);

    // Check again is the ordinary try: one at a time, with its own answer.
    tap(&mut rt, PRIMARY);
    let manual = control.attempt();
    let busy = keyed(&rt, PRIMARY);
    assert!(busy.disabled && busy.label == rested.label);
    assert_eq!(busy.rect, rested.rect, "the button changed size or place");
    assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));
    // A second click on it, a double click's among them, takes neither a try
    // nor the keyboard.
    click(&mut rt, busy.rect);
    press_key(&mut rt, Key::Enter);
    control.assert_no_attempt();
    assert_eq!(keyboard_at(&rt).as_deref(), Some(PRIMARY));
    manual.send(Link::Recovery(untrusted())).unwrap();
    let timer = control.timer(2);
    refresh(&mut rt);
    first();
    control.assert_no_attempt();

    // Whole tries by the timer, with the keyboard on each control.
    let mut timer: Box<dyn FnOnce()> = Box::new(timer);
    for (key, pause) in [(COPY, 3), (PRIMARY, 5)] {
        focus(&mut rt, key);
        timer();
        let attempt = control.attempt();
        refresh(&mut rt);
        assert!(keyed(&rt, PRIMARY).disabled);
        assert_eq!(keyboard_at(&rt).as_deref(), Some(key), "as the try starts");
        attempt.send(Link::Recovery(untrusted())).unwrap();
        timer = Box::new(control.timer(pause));
        refresh(&mut rt);
        assert!(!keyed(&rt, PRIMARY).disabled);
        assert_eq!(keyboard_at(&rt).as_deref(), Some(key), "as the try ends");
    }
    press_key(&mut rt, Key::Enter);
    let _again = control.attempt();
}

#[test]
fn a_window_that_only_looks_adds_no_try_and_a_picture_of_the_page_has_no_link() {
    let (mut rt, control, timer) = live(untrusted());
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let clipboard = clipboard(&mut rt);
    tap(&mut rt, PRIMARY);
    tap(&mut rt, COPY);
    control.assert_no_attempt();
    assert!(!keyed(&rt, PRIMARY).disabled);
    assert_eq!(copied(&clipboard), "unchanged");
    // Its tries still come by their own timer.
    timer();
    let _timed = control.attempt();

    for scene in SCENES {
        let mut rt = with(APPROVED, scene);
        assert!(rt.state.live.is_none());
        tap(&mut rt, PRIMARY);
        assert!(!*rt.state.data.trying_link);
    }
}

/// A picture of Trust this build has no connection behind it either: a press
/// on it passes nothing at the gate and leaves the page as it is.
#[test]
fn a_picture_of_trust_this_build_asks_for_nothing() {
    let mut rt = with(APPROVED, scenes::TRUST[0].1);
    rt.update(|s, _| {
        let now = crate::gate::now(s);
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(now);
    });
    let _ = (take_pressed(), crate::gate::take_attempted());
    tap(&mut rt, PRIMARY);
    assert_eq!(take_pressed(), [Button::Trust]);
    assert!(crate::gate::take_attempted().is_empty());
    assert_eq!(rt.state.data.trust.changes(), 0);
}

/// A scene has no connection behind it, so the page it draws after a start
/// asks for no quit either.
#[test]
fn a_scene_of_a_start_and_then_of_the_page_never_quits() {
    let mut rt = with(APPROVED, crate::dialog::setup::scenes::not_running);
    rt.update(|s, _| {
        s.service.plays_starts = true;
        let now = crate::gate::now(s);
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(now);
    });
    tap(&mut rt, crate::module_health::START_BUTTON);
    assert_eq!(
        rt.state.data.stack.start,
        alfonso_core::stack::Start::Waiting
    );
    rt.update(|s, _| scenes::installed(s));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, PRIMARY).is_some());
    assert_eq!(rt.shell_request, None);
}

/// A build put in this one's place while the app starts must not pass for
/// the one that is running, so only three calls into the Linux kernel, which
/// take no time and start no thread, may come before the note of its file: the
/// guard against another process attaching, the name of this process, and what
/// it was started with staying its own. `linux_startup` tests each of them.
#[test]
fn the_start_notes_the_running_program_before_anything_slow() {
    let source = include_str!("../../lib.rs");
    let (_, body) = source
        .split_once("\npub fn run(areas: &'static area::Areas) {\n")
        .expect("run");
    let first: Vec<_> = body
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("//"))
        .take(7)
        .collect();
    assert_eq!(
        first,
        [
            "#[cfg(target_os = \"linux\")]",
            "linux_startup::disable_dumps();",
            "#[cfg(target_os = \"linux\")]",
            "linux_startup::name_process();",
            "#[cfg(target_os = \"linux\")]",
            "linux_startup::pass_no_open_files_on();",
            "module_health::recovery::remember_program();",
        ]
    );
}
