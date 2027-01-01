//! The card's window, opened by a press as the page in Settings opens it, with
//! no screen. The test answers for the system, so nothing here opens System
//! Settings or Finder. Each test makes its own program file.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use alfonso_core::wire::Link;
use alfonso_core::wire::permission_setup::VerifiedFile;
use rune::{ElementInfo, Mods, Runtime, TitlebarAction};
use subc_client_rs::{
    PermissionSetupFeature as Feature, PermissionSetupFileIdentity, PermissionSetupInstallId,
    PermissionSetupPermission as Permission, PermissionSetupProgram as Program,
    PermissionSetupResolveReply,
};

use super::draw::{CHANGED, CLOSE, TILE};
use super::*;
use crate::screen_tests::{click, window_of};

#[cfg(target_os = "macos")]
#[path = "carrier_tests.rs"]
mod carrier_tests;

/// Answers for the system, and keeps what it was asked.
#[derive(Default)]
struct Asked {
    settings: Option<Rect>,
    lists: Mutex<Vec<String>>,
    revealed: Mutex<Vec<PathBuf>>,
    waited: Mutex<Vec<Duration>>,
}

impl System for Asked {
    fn open_list(&self, address: &str) -> bool {
        self.lists.lock().unwrap().push(address.into());
        true
    }

    fn settings_window(&self) -> Option<Rect> {
        self.settings
    }

    fn reveal(&self, path: PathBuf) {
        self.revealed.lock().unwrap().push(path);
    }

    fn icon(&self, _: &Path, side: u32) -> Option<Vec<u8>> {
        Some(vec![255; (side * side * 4) as usize])
    }

    fn pause(&self, time: Duration) {
        self.waited.lock().unwrap().push(time);
    }
}

/// A program's file, and the folder made for it, which goes with the test.
struct Installed(PathBuf, PathBuf);

impl Installed {
    fn new(name: &str, program: Program) -> Self {
        let dir = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("alfonso-card-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let path = dir.join(program.as_str());
        fs::write(&path, "program").unwrap();
        Self(path, dir)
    }

    /// The same program as the one of the macOS app `Computer Helper.app`.
    fn in_an_app(name: &str, program: Program) -> Self {
        Self::named_app(name, program, "Computer Helper")
    }

    fn named_app(name: &str, program: Program, title: &str) -> Self {
        let mut installed = Self::new(name, program);
        let programs = installed.1.join(format!("{title}.app/Contents/MacOS"));
        fs::create_dir_all(&programs).unwrap();
        let path = programs.join(program.as_str());
        fs::rename(&installed.0, &path).unwrap();
        installed.0 = path;
        installed
    }

    fn handoff(&self, feature: Feature, permission: Permission, program: Program) -> Handoff {
        let found = fs::symlink_metadata(&self.0).unwrap();
        let reply = PermissionSetupResolveReply::new(
            PermissionSetupInstallId::new("i1").unwrap(),
            program,
            self.0.clone(),
            "a".repeat(64),
            PermissionSetupFileIdentity {
                device: found.dev(),
                inode: found.ino(),
                mtime_sec: found.mtime(),
                mtime_nsec: found.mtime_nsec() as u32,
                ctime_sec: found.ctime(),
                ctime_nsec: found.ctime_nsec() as u32,
            },
        )
        .unwrap();
        Handoff {
            feature,
            permission,
            program,
            file: VerifiedFile::of(&reply),
        }
    }

    fn computer_use(&self) -> Handoff {
        self.handoff(
            Feature::ComputerUse,
            Permission::Accessibility,
            Program::Cerebellum,
        )
    }

    /// Puts another file with the same bytes in its place, as an update does.
    fn replace(&self) {
        let other = self.0.with_file_name("other");
        fs::write(&other, "program").unwrap();
        fs::rename(&other, &self.0).unwrap();
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.1);
    }
}

/// The app's window with a link to the service, and what answers for the
/// system.
fn app(settings: Option<Rect>) -> (Runtime<App>, Arc<Asked>) {
    let asked = Arc::new(Asked {
        settings,
        ..Asked::default()
    });
    let mut rt = window_of((1280., 800.));
    let system = asked.clone();
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 1,
            ready: 1,
        };
        Shown::quiet(&mut s.permission_card).system = Some(system);
    });
    rt.frame(0.);
    (rt, asked)
}

/// Answers for the system in a test of another page, whose press opens the
/// card.
pub(crate) fn stand_in(s: &mut App) {
    Shown::quiet(&mut s.permission_card).system = Some(Arc::new(Asked::default()));
}

fn cards(rt: &Runtime<App>) -> Vec<String> {
    rt.shared_window_keys()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// Frames until `ready`, with a time limit: the look for System Settings'
/// window ends on a thread of its own.
fn until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let limit = Instant::now() + Duration::from_secs(20);
    while !ready(rt) {
        assert!(Instant::now() < limit, "still waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
        rt.frame(0.);
    }
}

/// Opens the card for `handoff` and returns its window's key.
fn open_card(rt: &mut Runtime<App>, handoff: Handoff) -> String {
    let before = Shown::peek(&rt.state.permission_card).opened;
    rt.update(|s, tx| open(handoff, s, tx));
    until(rt, "the card", |rt| {
        Shown::peek(&rt.state.permission_card).opened > before
            && Shown::peek(&rt.state.permission_card).card.is_some()
    });
    rt.frame(0.);
    let open = cards(rt);
    assert_eq!(open.len(), 1, "one card is open: {open:?}");
    open.into_iter().next().unwrap()
}

/// Runs `f` in the card's window, after a frame that builds it.
fn in_card<R>(rt: &mut Runtime<App>, key: &str, f: impl FnOnce(&mut Runtime<App>) -> R) -> R {
    let out = rt.with_window(key, |window| {
        window.frame(0.);
        f(window)
    });
    let out = out.unwrap_or_else(|| panic!("{key} is open"));
    rt.frame(0.);
    out
}

fn find(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
}

fn control(rt: &Runtime<App>, key: &str) -> ElementInfo {
    find(rt, key).unwrap_or_else(|| panic!("{key} is drawn"))
}

fn says(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.text.as_deref() == Some(words) && !element.exiting)
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

/// Presses Tab until the control keyed `key` has the keyboard.
fn tab_to(rt: &mut Runtime<App>, key: &str) {
    for _ in 0..4 {
        if control(rt, key).focused {
            return;
        }
        press(rt, Key::Tab);
    }
    panic!("Tab never reached {key}");
}

/// A press on the tile that goes `far` points and back, and lets go there.
fn drag(rt: &mut Runtime<App>, far: f32) {
    let [x, y, w, h] = control(rt, TILE).rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.pointer_move(x + far, y);
    rt.frame(0.);
    rt.pointer_move(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
    rt.frame(0.);
}

fn offered(rt: &Runtime<App>) -> Vec<DragItem> {
    Shown::peek(&rt.state.permission_card).offered.take()
}

fn revealed(asked: &Asked) -> Vec<PathBuf> {
    std::mem::take(&mut asked.revealed.lock().unwrap())
}

/// The parts stand where this card's layout places them and say their words.
#[test]
fn a_press_opens_the_list_and_places_each_part_of_the_card() {
    let file = Installed::new("opens", Program::Cerebellum);
    let settings = Rect::new(100., 100., 735., 650.);
    let (mut rt, asked) = app(Some(settings));
    let key = open_card(&mut rt, file.computer_use());
    assert_eq!(
        *asked.lists.lock().unwrap(),
        [
            "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Accessibility"
        ]
    );
    in_card(&mut rt, &key, |w| {
        for (key, rect) in [
            ("permission-card", [0., 0., 318., 194.]),
            (TILE, [15.5, 49.5, 287., 51.]),
            (CLOSE, [277., 14., 26., 26.]),
        ] {
            assert_eq!(control(w, key).rect, rect, "{key}");
        }
        for words in [
            "Computer Use",
            "ck-cerebellum",
            "Listed?",
            "Turn it on in Settings.",
            "Missing?",
            "Drag the file into the list.",
            "If it\u{2019}s already on, you\u{2019}re done.",
        ] {
            assert!(says(w, words), "the card says {words:?}");
        }
        let tile = control(w, TILE);
        assert_eq!((tile.role, tile.focusable), ("button", true));
        assert_eq!(
            tile.label.as_deref(),
            Some("ck-cerebellum. Drag into the list, or press to show in Finder.")
        );
        let close = control(w, CLOSE);
        assert_eq!(
            (close.role, close.label.as_deref()),
            ("button", Some("Close"))
        );
    });
}

#[test]
fn mail_and_messages_open_the_folder_list_with_distinct_instructions() {
    for (feature, expected, other) in [
        (
            Feature::Mail,
            rules::Guide::MailFolders,
            "scroll down to Messages",
        ),
        (
            Feature::Messages,
            rules::Guide::MessageFolders,
            "scroll down to Mail",
        ),
    ] {
        let program = Program::CerebellumFda;
        let app_name = "Mail and Messages for Fonsos";
        let file = Installed::named_app("folders", program, app_name);
        let (mut rt, asked) = app(None);
        rt.update(|s, _| s.data.permission_setup.show_version((27, 3)));
        let key = open_card(
            &mut rt,
            file.handoff(feature, Permission::FullDiskAccess, program),
        );
        assert_eq!(
            *asked.lists.lock().unwrap(),
            ["x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders"]
        );
        in_card(&mut rt, &key, |w| {
            assert!(says(w, expected.heading(feature)));
            let name = w
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.text.as_deref() == Some(app_name))
                .unwrap();
            let [x, y, width, height] = name.rect;
            let [left, top, tile_width, tile_height] = control(w, TILE).rect;
            assert!(
                x > left
                    && y >= top
                    && x + width <= left + tile_width
                    && y + height <= top + tile_height,
                "{:?}",
                name.rect
            );
            // The window that + opens takes the app; the list itself doesn't.
            assert!(control(w, TILE).drag_out);
            assert_eq!(
                control(w, TILE).label.as_deref(),
                Some(
                    "Mail and Messages for Fonsos. Drag into the window that + opens, or press to show in Finder."
                )
            );
            let [_, _, width, height] = control(w, "permission-card").rect;
            for step in expected.steps() {
                assert!(!step.contains(other));
                let part = w
                    .elements()
                    .into_iter()
                    .find(|e| e.text.as_deref() == Some(*step) && !e.exiting)
                    .unwrap();
                let [x, y, w, h] = part.rect;
                assert!(
                    x > 0. && y > 100. && w > 0. && h > 0. && x + w < width && y + h < height,
                    "{step}: {:?}",
                    part.rect
                );
            }
        });
        assert!(offered(&rt).is_empty());
    }
}

#[test]
fn a_denied_input_switch_needs_no_drag_and_names_the_program_to_reopen() {
    check_steps(
        "input-off",
        Permission::InputMonitoring,
        rules::Guide::Monitoring,
    );
}

#[test]
fn the_new_mac_guide_keeps_finder_but_never_offers_a_drop() {
    check_steps(
        "new-lists",
        Permission::Accessibility,
        rules::Guide::Control,
    );
}

fn check_steps(name: &str, permission: Permission, expected: rules::Guide) {
    let feature = Feature::ComputerUse;
    let program = Program::Cerebellum;
    let file = Installed::in_an_app(name, program);
    let (mut rt, asked) = app(None);
    rt.update(|s, _| s.data.permission_setup.show_version((27, 3)));
    let key = open_card(&mut rt, file.handoff(feature, permission, program));
    in_card(&mut rt, &key, |w| {
        let tile = control(w, TILE);
        assert!(!tile.drag_out);
        assert_eq!(
            tile.label.as_deref(),
            Some("Computer Helper. Press to show in Finder.")
        );
        assert!(!says(w, "Drag the app into the list."));
        let [_, _, width, height] = control(w, "permission-card").rect;
        assert_eq!(
            (width, height),
            (expected.size().0 as f32, expected.size().1 as f32)
        );
        for step in expected.steps() {
            let part = w
                .elements()
                .into_iter()
                .find(|e| e.text.as_deref() == Some(*step) && !e.exiting)
                .expect("step is visible");
            let [x, y, w, h] = part.rect;
            assert!(
                x > 0. && y > 100. && w > 0. && h > 0. && x + w < width && y + h < height,
                "{step}: {:?}",
                part.rect
            );
        }
        tab_to(w, TILE);
        press(w, Key::Enter);
    });
    assert!(offered(&rt).is_empty());
    assert_eq!(revealed(&asked), [file.1.join("Computer Helper.app")]);
}

/// The card doesn't wait for ever for a window that never comes.
#[test]
fn the_card_opens_after_about_a_second_without_a_settings_window() {
    let file = Installed::new("alone", Program::Cerebellum);
    let (mut rt, asked) = app(None);
    open_card(&mut rt, file.computer_use());
    let waited: Duration = asked.waited.lock().unwrap().iter().sum();
    assert!(
        (0.9..=1.3).contains(&waited.as_secs_f64()),
        "it waited {waited:?}"
    );
}

#[test]
fn a_drag_offers_the_file_to_copy_or_link_and_never_to_move() {
    let file = Installed::new("drag", Program::Cerebellum);
    let (mut rt, asked) = app(None);
    let key = open_card(&mut rt, file.computer_use());
    in_card(&mut rt, &key, |w| {
        assert!(control(w, TILE).drag_out, "the tile drags out");
        // A press that hardly moves is a press.
        drag(w, 3.);
    });
    assert!(offered(&rt).is_empty(), "3 points started a drag");
    assert_eq!(revealed(&asked), [file.0.as_path()]);

    in_card(&mut rt, &key, |w| drag(w, 4.));
    let items = offered(&rt);
    assert_eq!(items.len(), 1, "one drag, one offer");
    let item = &items[0];
    assert_eq!(item.paths(), [file.0.as_path()]);
    assert!(item.offers(DragOperation::Copy) && item.offers(DragOperation::Link));
    for never in [DragOperation::Move, DragOperation::Ask] {
        assert!(!item.offers(never), "it offers {never:?}");
    }
    assert!(item.png_data().is_none() && item.plain_text().is_none());
    assert!(item.promises().is_empty() && item.custom_data().next().is_none());
    assert!(!item.drops_within_app());
    assert!(revealed(&asked).is_empty(), "a drag is no click");
    in_card(&mut rt, &key, |w| {
        assert!(find(w, CHANGED).is_none(), "the file is as it was")
    });
}

/// macOS lists a program that is installed as an app by the app, so the card
/// names, shows and gives the app.
#[test]
fn a_program_inside_an_app_is_named_and_dragged_as_the_app() {
    let file = Installed::in_an_app("app", Program::Cerebellum);
    let app_folder = file.1.join("Computer Helper.app");
    let (mut rt, asked) = app(None);
    let key = open_card(&mut rt, file.computer_use());
    in_card(&mut rt, &key, |w| {
        assert!(says(w, "Computer Helper") && says(w, "Drag the app into the list."));
        assert!(!says(w, "ck-cerebellum"));
        assert_eq!(
            control(w, TILE).label.as_deref(),
            Some("Computer Helper. Drag into the list, or press to show in Finder.")
        );
        drag(w, 3.);
    });
    assert_eq!(revealed(&asked), [app_folder.as_path()]);
    in_card(&mut rt, &key, |w| drag(w, 4.));
    let items = offered(&rt);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].paths(), [app_folder.as_path()]);
}

/// The file is looked at again as the drag starts, not only at the press
/// that opened the card.
#[test]
fn a_replaced_file_is_not_dragged_and_the_card_says_so() {
    let file = Installed::new("replaced", Program::Cerebellum);
    let (mut rt, asked) = app(None);
    let key = open_card(&mut rt, file.computer_use());
    file.replace();
    in_card(&mut rt, &key, |w| drag(w, 30.));
    let items = offered(&rt);
    assert!(items.is_empty(), "a replaced file was offered: {items:?}");
    in_card(&mut rt, &key, |w| {
        assert!(says(
            w,
            "This program changed. Close this and press Open System Settings again."
        ));
        let [x, y, width, height] = control(w, CHANGED).rect;
        assert_eq!((y, height), (49.5, 51.), "it stands in the tile's place");
        let sentence = w
            .elements()
            .into_iter()
            .find(|element| element.text.as_deref() == Some(rules::CHANGED))
            .expect("the sentence is drawn")
            .rect;
        assert_eq!(
            (sentence[1], sentence[3]),
            (57., 36.),
            "the whole sentence takes two lines, in the middle of that place"
        );
        assert!(sentence[0] >= x && sentence[0] + sentence[2] <= x + width);
        assert!(find(w, TILE).is_none(), "the tile is gone");
    });
    assert!(
        revealed(&asked).is_empty(),
        "letting go after a refused drag showed the file"
    );
}

#[test]
fn a_replaced_file_is_not_shown_in_finder_either() {
    let file = Installed::new("finder", Program::Cerebellum);
    let (mut rt, asked) = app(None);
    let key = open_card(&mut rt, file.computer_use());
    in_card(&mut rt, &key, |w| {
        let rect = control(w, TILE).rect;
        click(w, rect);
    });
    assert_eq!(revealed(&asked), [file.0.as_path()]);
    file.replace();
    in_card(&mut rt, &key, |w| {
        let rect = control(w, TILE).rect;
        click(w, rect);
    });
    assert!(revealed(&asked).is_empty(), "a replaced file was shown");
    in_card(&mut rt, &key, |w| assert!(find(w, CHANGED).is_some()));
}

/// macOS takes no file into these lists.
#[test]
fn the_calendar_card_has_no_grip_and_no_drag() {
    let file = Installed::new("calendar", Program::CerebellumPim);
    let (mut rt, asked) = app(None);
    let handoff = file.handoff(
        Feature::Calendar,
        Permission::Calendars,
        Program::CerebellumPim,
    );
    let key = open_card(&mut rt, handoff);
    in_card(&mut rt, &key, |w| {
        assert!(says(w, "Calendar"));
        assert!(says(w, "Ask a Fonso to use Calendar first."));
        assert!(!says(w, "Drag the file into the list."));
        assert!(!control(w, TILE).drag_out, "the tile drags out");
        drag(w, 30.);
    });
    assert!(offered(&rt).is_empty());
    revealed(&asked);
    in_card(&mut rt, &key, |w| {
        assert!(find(w, CHANGED).is_none());
        let rect = control(w, TILE).rect;
        click(w, rect);
    });
    assert_eq!(revealed(&asked), [file.0.as_path()]);
}

/// A step in the card's window.
type Act = fn(&mut Runtime<App>);

#[test]
fn escape_in_the_window_that_opened_the_guide_closes_it_after_a_drag() {
    let file = Installed::new("guide-escape", Program::Cerebellum);
    let mut rt = crate::source::permission_setup::tests::window((1280., 800.));
    crate::source::permission_setup::tests::on_page(&mut rt);
    rt.update(|s, _| {
        Shown::quiet(&mut s.permission_card).system = Some(Arc::new(Asked::default()));
    });
    let key = open_card(&mut rt, file.computer_use());
    in_card(&mut rt, &key, |w| drag(w, 30.));
    assert_eq!(offered(&rt).len(), 1);
    assert!(held(&rt.state).is_some());
    press(&mut rt, Key::Escape);
    until(&mut rt, "the guide closing", |rt| cards(rt).is_empty());
    assert!(held(&rt.state).is_none());
    assert!(crate::panes::settings::computer_permissions::in_sight(
        &rt.state,
        rt.state.windows.first_id()
    ));
}

#[test]
fn escape_and_the_cross_close_the_card() {
    let file = Installed::new("close", Program::Cerebellum);
    let (mut rt, _) = app(None);
    let ways: [(&str, Act); 3] = [
        ("Escape", |w| press(w, Key::Escape)),
        ("×", |w| {
            let rect = control(w, CLOSE).rect;
            click(w, rect);
        }),
        ("× by Return", |w| {
            tab_to(w, CLOSE);
            press(w, Key::Enter);
        }),
    ];
    for (way, act) in ways {
        let key = open_card(&mut rt, file.computer_use());
        in_card(&mut rt, &key, act);
        assert!(cards(&rt).is_empty(), "{way} left {:?}", cards(&rt));
        assert!(held(&rt.state).is_none(), "{way}");
    }
}

#[test]
fn tab_reaches_the_tile_first_and_return_shows_the_file() {
    let file = Installed::new("keys", Program::Cerebellum);
    let (mut rt, asked) = app(None);
    let key = open_card(&mut rt, file.computer_use());
    in_card(&mut rt, &key, |w| {
        press(w, Key::Tab);
        assert!(control(w, TILE).focused, "Tab starts at the program");
        press(w, Key::Enter);
        press(w, Key::Tab);
        assert!(control(w, CLOSE).focused, "then comes the ×");
    });
    assert_eq!(revealed(&asked), [file.0.as_path()]);
    assert_eq!(cards(&rt).len(), 1, "the card stays");
}

#[test]
fn a_second_press_replaces_the_card() {
    let first = Installed::new("first", Program::Cerebellum);
    let second = Installed::new("second", Program::CerebellumFda);
    let (mut rt, asked) = app(None);
    let old = open_card(&mut rt, first.computer_use());
    let mail = second.handoff(
        Feature::Mail,
        Permission::FullDiskAccess,
        Program::CerebellumFda,
    );
    let new = open_card(&mut rt, mail.clone());
    assert_ne!(old, new);
    assert_eq!(asked.lists.lock().unwrap().len(), 2);
    in_card(&mut rt, &new, |w| {
        assert!(says(w, "Mail and Messages") && says(w, "ck-cerebellum-fda"));
        assert!(!says(w, "Computer Use"));
    });

    // Two presses before the first card is there make one card.
    rt.update(|s, tx| open(first.computer_use(), s, tx));
    let last = open_card(&mut rt, mail);
    in_card(&mut rt, &last, |w| assert!(says(w, "Mail and Messages")));
}

#[test]
fn the_card_goes_with_the_link_and_when_the_page_closes_it() {
    let file = Installed::new("link", Program::Cerebellum);
    let (mut rt, _) = app(None);
    assert_eq!(open_for(&rt.state), None);
    rt.update(|s, tx| {
        open(file.computer_use(), s, tx);
        assert_eq!(open_for(s), Some(Permission::Accessibility), "it waits");
    });
    open_card(&mut rt, file.computer_use());
    assert_eq!(open_for(&rt.state), Some(Permission::Accessibility));
    rt.update(|s, _| close(s));
    rt.frame(0.);
    assert!(cards(&rt).is_empty(), "close() left the card");
    assert_eq!(open_for(&rt.state), None);

    open_card(&mut rt, file.computer_use());
    rt.update(|s, _| *s.data.link = Link::Connecting);
    rt.frame(0.);
    rt.frame(0.);
    assert!(cards(&rt).is_empty(), "a lost link left the card");

    // One that is still waiting for System Settings doesn't open either.
    rt.update(|s, tx| open(file.computer_use(), s, tx));
    rt.update(|s, _| close(s));
    let opened = Shown::peek(&rt.state.permission_card).opened;
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(2));
        rt.frame(0.);
    }
    assert_eq!(Shown::peek(&rt.state.permission_card).opened, opened);
}

/// Only a check's own answer that the card's permission is allowed closes it:
/// not a list without states, and not another permission's answer.
#[test]
fn the_card_goes_once_a_check_says_its_permission_is_allowed() {
    use crate::panes::settings::computer_permissions::scenes::{reading, usual};
    use crate::source::permission_setup::close_card_once_allowed;
    let file = Installed::new("allowed", Program::Cerebellum);
    let (mut rt, _) = app(None);
    let mut recording = file.computer_use();
    recording.permission = Permission::ScreenRecording;
    open_card(&mut rt, recording);
    let others = reading(&usual("denied"));
    for not_yet in [others.without_states(), others] {
        rt.update(|s, _| close_card_once_allowed(s, &not_yet));
        rt.frame(0.);
        assert_eq!(cards(&rt).len(), 1);
    }
    rt.update(|s, _| close_card_once_allowed(s, &reading(&usual("granted"))));
    rt.frame(0.);
    assert!(cards(&rt).is_empty(), "allowed, and still open");
}

/// A newly granted permission can restart the program that reports it.
/// During that gap the inventory is empty, with no evidence of a grant.
fn while_restarting(name: &str) -> (Installed, Runtime<App>, u64) {
    use crate::source::permission_setup::{Answer, Call, tests as checks};
    use alfonso_core::wire::permission_setup::Gone;
    let file = Installed::new(name, Program::Cerebellum);
    let (mut rt, _) = app(None);
    checks::on_mac(&mut rt);
    checks::on_page(&mut rt);
    let mut recording = file.computer_use();
    recording.permission = Permission::ScreenRecording;
    open_card(&mut rt, recording);
    checks::back_from_settings(&mut rt);
    let (call, n) = checks::only(&mut rt);
    assert_eq!(call, Call::Check(n));
    checks::answer(&mut rt, Answer::Read(n, Err(Gone::Empty)));
    assert_eq!(cards(&rt).len(), 1);
    (file, rt, n)
}

#[test]
fn the_guide_waits_for_a_fresh_status_after_a_temporary_empty_inventory() {
    use crate::panes::settings::computer_permissions::scenes::{reading, usual};
    use crate::source::permission_setup::{Answer, Call, tests as checks};
    let (_file, mut rt, n) = while_restarting("permission-retry");
    assert!(says(
        &rt,
        "The permission list isn’t available yet. Alfonso will check again."
    ));
    checks::next_retry(&mut rt);
    let (call, n2) = checks::only(&mut rt);
    assert_eq!(call, Call::Check(n2));
    assert_ne!(n2, n);
    checks::answer(&mut rt, Answer::Read(n2, Ok(reading(&usual("granted")))));
    assert!(cards(&rt).is_empty());
    assert!(checks::calls(&mut rt).is_empty());
}

#[test]
fn leaving_the_page_dismisses_the_guide_without_another_permission_read() {
    use crate::source::permission_setup::{Call, tests as checks};
    use alfonso_core::panes::settings::Page;
    let (_file, mut rt, _) = while_restarting("permission-leave");
    checks::go_to(&mut rt, Page::Appearance);
    checks::next_retry(&mut rt);
    assert!(cards(&rt).is_empty());
    assert!(open_for(&rt.state).is_none());
    assert!(
        !checks::calls(&mut rt)
            .iter()
            .any(|c| matches!(c, Call::Check(_)))
    );
}

/// A window that a script drives runs on a real computer, so it must open and
/// change nothing there.
#[test]
fn a_run_that_only_looks_opens_drags_and_shows_nothing() {
    let file = Installed::new("looks", Program::Cerebellum);
    let (mut rt, asked) = app(None);
    let key = open_card(&mut rt, file.computer_use());
    asked.lists.lock().unwrap().clear();
    rt.update(|s, _| {
        for window in s.windows.iter_mut() {
            window.gate.look_only();
        }
    });
    in_card(&mut rt, &key, |w| {
        drag(w, 30.);
        tab_to(w, TILE);
        press(w, Key::Enter);
    });
    assert!(offered(&rt).is_empty(), "it started a drag");
    assert!(revealed(&asked).is_empty(), "it showed the file in Finder");
    rt.update(|s, tx| open(file.computer_use(), s, tx));
    assert!(asked.lists.lock().unwrap().is_empty(), "it opened a list");
    assert!(
        Shown::peek(&rt.state.permission_card).opening.is_none(),
        "it opens a card"
    );
}

/// System Settings leaves the list the open card is about, so the card goes.
#[test]
fn a_list_without_a_card_opens_and_takes_an_open_card_away() {
    let file = Installed::new("alone", Program::Cerebellum);
    let (mut rt, asked) = app(None);
    open_card(&mut rt, file.computer_use());
    asked.lists.lock().unwrap().clear();
    rt.update(|s, _| open_without_card(rules::LOCAL_NETWORK, s));
    rt.frame(0.);
    assert_eq!(*asked.lists.lock().unwrap(), [rules::LOCAL_NETWORK]);
    assert!(cards(&rt).is_empty(), "the card stayed");
    assert_eq!(open_for(&rt.state), None);

    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        open_without_card(rules::LOCAL_NETWORK, s);
    });
    assert_eq!(asked.lists.lock().unwrap().len(), 1, "a look opened it");
}

/// The window has no title bar, so its bare parts move it, and only those.
#[test]
fn the_bare_card_moves_its_window_and_its_controls_dont() {
    let file = Installed::new("moves", Program::Cerebellum);
    let (mut rt, _) = app(None);
    let key = open_card(&mut rt, file.computer_use());
    in_card(&mut rt, &key, |w| {
        for ((x, y), moves) in [
            ((200., 25.), true),
            ((250., 170.), true),
            ((150., 75.), false),
        ] {
            let _ = w.take_titlebar_action();
            w.pointer_move(x, y);
            w.pointer_down(x, y);
            w.pointer_move(x + 20., y);
            let action = w.take_titlebar_action();
            w.pointer_up(x + 20., y);
            w.frame(0.);
            let moved = matches!(action, Some(TitlebarAction::Drag));
            assert_eq!(moved, moves, "at {x}, {y}");
        }
    });
}

/// macOS gives another program's window in points; Rune counts a screen in
/// its own pixels, so a second screen's place is scaled by its own scale.
#[test]
fn a_screen_is_counted_in_points() {
    let display = Display {
        id: None,
        name: None,
        position: (-3200, 240),
        size: (3200, 2000),
        scale: 2.,
        primary: false,
    };
    let points = Rect::new(-1600., 120., 1600., 1000.);
    assert_eq!(
        screen(&display),
        Screen {
            bounds: points,
            room: points
        }
    );
}
