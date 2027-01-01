//! What the small card beside System Settings says, which list it stands
//! beside, and where it stands.
//!
//! A program CortexKit installs on a Mac can need a permission that only the
//! person can give, in one of the lists under Privacy & Security in System
//! Settings. The card beside the window names the verified program and
//! describes how to find it in that version of System Settings.
//!
//! Every place here is in points with the origin at the top left of the
//! screen that has the menu bar, x to the right and y down. That is how macOS
//! gives the windows of other programs.

use subc_client_rs::{PermissionSetupFeature, PermissionSetupPermission};

use crate::wire::permission_setup::takes_file;

/// How large the card is, its border included.
pub const SIZE: (f64, f64) = (318., 194.);

/// A list that lets the person pick a file need not accept a dropped file.
/// Keep the visible instructions, spoken instructions and drag in agreement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guide {
    List,
    Listed,
    Control,
    MailFolders,
    MessageFolders,
    Monitoring,
}

impl Guide {
    pub fn separate_folders(version: (i64, i64)) -> bool {
        version >= (27, 3)
    }

    /// The permission list names the same permission for both readers. On newer
    /// systems the feature determines which folders the person can select.
    pub fn for_row(
        feature: PermissionSetupFeature,
        permission: PermissionSetupPermission,
        version: (i64, i64),
    ) -> Self {
        if permission == PermissionSetupPermission::FullDiskAccess
            && Self::separate_folders(version)
        {
            match feature {
                PermissionSetupFeature::Mail => return Self::MailFolders,
                PermissionSetupFeature::Messages => return Self::MessageFolders,
                _ => {}
            }
        }
        Self::for_mac(permission, version)
    }

    pub fn address(self, permission: PermissionSetupPermission) -> &'static str {
        match self {
            Self::MailFolders | Self::MessageFolders => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders"
            }
            _ => list_address(permission),
        }
    }

    pub fn heading(self, feature: PermissionSetupFeature) -> &'static str {
        match self {
            Self::MailFolders => "Mail folders",
            Self::MessageFolders => "Messages folders",
            _ => title(feature),
        }
    }

    pub fn for_mac(permission: PermissionSetupPermission, version: (i64, i64)) -> Self {
        use PermissionSetupPermission as P;
        match permission {
            P::Accessibility if version >= (27, 3) => Self::Control,
            // Only shown when macOS has already listed the app with its switch off.
            P::InputMonitoring => Self::Monitoring,
            _ => Self::List,
        }
    }

    pub fn draggable(self, permission: PermissionSetupPermission) -> bool {
        match self {
            Self::List => takes_file(permission),
            // The list takes no file, but the window that its + opens does.
            // The app is in a folder that Finder hides, so nobody would find
            // it there.
            Self::MailFolders | Self::MessageFolders => true,
            Self::Listed | Self::Control | Self::Monitoring => false,
        }
    }

    pub fn size(self) -> (f64, f64) {
        match self {
            Self::List | Self::Listed => SIZE,
            Self::Monitoring => (SIZE.0, 222.),
            Self::Control => (SIZE.0, 352.),
            Self::MailFolders | Self::MessageFolders => (SIZE.0, 362.),
        }
    }

    pub fn steps(self) -> &'static [&'static str] {
        match self {
            Self::List | Self::Listed => &[],
            // macOS puts the app on this list only once somebody adds it, and
            // the folder window opens with all of Library chosen.
            Self::MailFolders => &[
                "Press +, drag the app above into the window that opens, then press Add. If the app is in the list already, press the small i beside it.",
                "Press + again. In the second column, scroll down to Mail and choose it. Don’t leave Library chosen. If Mail is in the list already, only switch it on.",
                "Press Continue, then Allow, and enter your Mac’s password. The app can then read, change and delete files in this folder.",
            ],
            Self::MessageFolders => &[
                "Press +, drag the app above into the window that opens, then press Add. If the app is in the list already, press the small i beside it.",
                "Press + again. In the second column, scroll down to Messages and choose it. Don’t leave Library chosen. If Messages is in the list already, only switch it on.",
                "Press Continue, then Allow, and enter your Mac’s password. The app can then read, change and delete files in this folder.",
            ],
            Self::Monitoring => &[
                "In Input Monitoring, switch on the app shown above.",
                "If macOS asks, choose Later. The app restarts when no Fonso is using it.",
            ],
            Self::Control => &[
                "If the app isn’t listed, press + and choose it under Recently Requested.",
                "Choose Override System Protections. “Choose Apps” isn’t enough, because Computer Use has to notice in every app when you take over.",
                "macOS shows five warnings about what the app could do. Your Fonsos can still use only what you allow in Alfonso. Confirm the warnings, or cancel and leave Computer Use off.",
            ],
        }
    }
}

/// The two questions the card answers, each at the start of its own line.
pub const LISTED: &str = "Listed?";
pub const MISSING: &str = "Missing?";
/// What to do with a program that is in the list.
pub const TURN_ON: &str = "Turn it on in Settings.";
/// The card's last line.
pub const DONE: &str = "If it\u{2019}s already on, you\u{2019}re done.";
/// What stands in place of the program once its file is not the one that was
/// checked for this press.
pub const CHANGED: &str = "This program changed. Close this and press Open System Settings again.";
/// What a screen reader says for the × at the top right.
pub const CLOSE: &str = "Close";

/// The title for a feature with one guide. Folder guides use the name of
/// the reader, even though both belong to the same app.
pub fn title(feature: PermissionSetupFeature) -> &'static str {
    use PermissionSetupFeature as F;
    match feature {
        F::ComputerUse => "Computer Use",
        F::Calendar => "Calendar",
        F::Reminders => "Reminders",
        F::Contacts => "Contacts",
        F::Mail | F::Messages => "Mail and Messages",
    }
}

/// What to do when the program is not in the list. A list that takes no file
/// gets a program only once the program has asked macOS, and these ask the
/// first time a Fonso, one of the person's AI partners, uses them. `app` says
/// whether the program is a whole app or a single file.
pub fn when_missing(
    feature: PermissionSetupFeature,
    permission: PermissionSetupPermission,
    app: bool,
) -> String {
    if takes_file(permission) {
        let what = if app { "app" } else { "file" };
        format!("Drag the {what} into the list.")
    } else {
        format!("Ask a Fonso to use {} first.", title(feature))
    }
}

/// What a screen reader says for the program's tile.
pub fn tile_label(name: &str, permission: PermissionSetupPermission, guide: Guide) -> String {
    if matches!(guide, Guide::MailFolders | Guide::MessageFolders) {
        format!("{name}. Drag into the window that + opens, or press to show in Finder.")
    } else if guide.draggable(permission) {
        format!("{name}. Drag into the list, or press to show in Finder.")
    } else {
        format!("{name}. Press to show in Finder.")
    }
}

/// What the tile says while the pointer rests on it.
pub fn tile_help(name: &str) -> String {
    format!("Show {name} in Finder")
}

/// The address that opens the list of `permission` in System Settings, for
/// macOS 14 and later.
///
/// An address is `x-apple.systempreferences:`, the id of a page of System
/// Settings, `?` and the name of a part of that page. How each half was found:
///
/// - The page's id is the `CFBundleIdentifier` of the page itself,
///   `/System/Library/ExtensionKit/Extensions/SecurityPrivacyExtension.appex`.
///   Its `Info.plist` also allows the address scheme
///   (`allowsXAppleSystemPreferencesURLScheme`). macOS uses the same address
///   for its own prompts: `/usr/libexec/replayd` holds the whole of the one
///   for screen recording.
/// - The part's name is the page's own name for each list. It is the
///   `revealElementKeyName` of the list's entry in the page's
///   `Contents/Resources/TCCServiceList.plist`, and for the lists the page
///   builds in code (accessibility, screen recording, calendars) it stands in
///   the page's program.
///
/// Read that way on macOS 27.2. All seven whole addresses are also among the
/// ones macOS's own programs held in March 2025, when macOS 15 was current
/// (gist.github.com/rmcdongit/f66ff91e0dad78d4d6346a75ded4b751), and the parts
/// had the same names on macOS 13 (github.com/bvanpeski/SystemPreferences).
/// None differs between those versions, so the table takes no version. A
/// macOS that doesn't know a part's name opens the whole Privacy & Security
/// page instead.
pub fn list_address(permission: PermissionSetupPermission) -> &'static str {
    use PermissionSetupPermission as P;
    macro_rules! list {
        ($part:literal) => {
            concat!(
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?",
                $part
            )
        };
    }
    match permission {
        P::Accessibility => list!("Privacy_Accessibility"),
        P::ScreenRecording => list!("Privacy_ScreenCapture"),
        P::InputMonitoring => list!("Privacy_ListenEvent"),
        P::Calendars => list!("Privacy_Calendars"),
        P::Reminders => list!("Privacy_Reminders"),
        P::Contacts => list!("Privacy_Contacts"),
        P::FullDiskAccess => list!("Privacy_AllFiles"),
    }
}

/// The address for the list of programs that may use the local network. No
/// card stands beside it: macOS puts a program there by itself, and the person
/// only turns it on.
///
/// Tried on macOS 27.2.1, this opens the whole Privacy & Security page, one
/// level above the list. That page gives a name to every other list an address
/// can lead to and none to this one. `Privacy_LocalNetwork` follows the
/// pattern of the others' names, so the address leads to the list itself if
/// macOS takes that name up.
pub const LOCAL_NETWORK: &str =
    "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_LocalNetwork";

pub const AUTOMATION: &str =
    "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Automation";

/// A rectangle on the desktop.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn right(self) -> f64 {
        self.x + self.width
    }

    fn bottom(self) -> f64 {
        self.y + self.height
    }

    /// How much of `other` lies in this one.
    fn shared_with(self, other: Rect) -> f64 {
        let width = self.right().min(other.right()) - self.x.max(other.x);
        let height = self.bottom().min(other.bottom()) - self.y.max(other.y);
        width.max(0.) * height.max(0.)
    }
}

/// One screen of the desktop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    /// All of it.
    pub bounds: Rect,
    /// What the menu bar and the Dock leave free.
    pub room: Rect,
}

/// Whether a window of System Settings is the one with the lists: an
/// ordinary window (`layer` 0), not a menu or a tip, and of a size only that
/// window has.
pub fn holds_the_lists(layer: i64, frame: Rect) -> bool {
    layer == 0 && frame.width >= 500. && frame.height >= 350.
}

/// The room between the card and System Settings' window.
const BESIDE: f64 = 12.;
/// The room between the card and the edge of the screen.
const INSET: f64 = 8.;
/// How far left of System Settings' window and above it the card for an app's
/// folders stands, as measured on macOS 27.3. The window in which the app is
/// chosen then lies under nearly all of the tile, so a hand that rests on the
/// tile at the start of the drag rests over System Settings: macOS brings the
/// app forward whose window a drag rests over. The card covers neither "+" nor
/// the column with the folder to choose.
const FOLDERS_LEFT: f64 = 179.;
const FOLDERS_ABOVE: f64 = 12.;

/// Where the card's top left corner goes: beside `settings`, the window of
/// System Settings, on the screen that shows most of it. Right of it where
/// there is room, else left of it. Where neither side has room the card
/// stands in the screen's upper left corner, over the window's list of pages:
/// the switches at the right of the open list stay in reach, and so does the
/// "+" at the lower left of the window that macOS opens for an app's folders.
/// The guides for an app's folders have a place of their own (`FOLDERS_LEFT`),
/// and that same corner where the screen has no room for it.
///
/// With no such window it stands at the left edge of the screen at `home` in
/// `screens`, the one the app is on. `None` only when there is no screen.
pub fn place(
    settings: Option<Rect>,
    screens: &[Screen],
    home: usize,
    guide: Guide,
) -> Option<(f64, f64)> {
    let (width, height) = guide.size();
    let shown = settings.and_then(|frame| {
        let (screen, shared) = screens
            .iter()
            .map(|screen| (screen, screen.bounds.shared_with(frame)))
            .max_by(|a, b| a.1.total_cmp(&b.1))?;
        (shared > 0.).then_some((frame, screen.room))
    });
    let Some((frame, room)) = shown else {
        let room = screens.get(home).or(screens.first())?.room;
        let y = room.y + (room.height - height) / 2.;
        return Some((room.x + INSET, y));
    };
    let lowest = room.bottom() - height - INSET;
    if matches!(guide, Guide::MailFolders | Guide::MessageFolders) {
        let x = frame.x - FOLDERS_LEFT;
        if x < room.x + INSET {
            return Some((room.x + INSET, room.y + INSET));
        }
        let y = (frame.y - FOLDERS_ABOVE).max(room.y + INSET).min(lowest);
        return Some((x, y));
    }
    let needed = width + BESIDE + INSET;
    let x = if room.right() - frame.right() >= needed {
        frame.right() + BESIDE
    } else if frame.x - room.x >= needed {
        frame.x - width - BESIDE
    } else {
        return Some((room.x + INSET, room.y + INSET));
    };
    // Its middle stands about where the open list starts: a third of the way
    // down the window, and no further than 240 points in a tall one.
    let middle = frame.y + (frame.height * 0.35).min(240.);
    let y = (middle - height / 2.).max(room.y + INSET).min(lowest);
    Some((x, y))
}

#[cfg(test)]
mod tests {
    use PermissionSetupFeature as F;
    use PermissionSetupPermission as P;
    use subc_client_rs::PERMISSION_SETUP_MACOS_ROWS;

    use super::*;

    #[test]
    fn each_feature_has_its_words() {
        assert_eq!(title(F::ComputerUse), "Computer Use");
        assert_eq!(title(F::Mail), "Mail and Messages");
        assert_eq!(title(F::Messages), "Mail and Messages");
        assert_eq!(
            when_missing(F::ComputerUse, P::Accessibility, false),
            "Drag the file into the list."
        );
        assert_eq!(
            when_missing(F::Mail, P::FullDiskAccess, true),
            "Drag the app into the list."
        );
        for (feature, permission, words) in [
            (
                F::Calendar,
                P::Calendars,
                "Ask a Fonso to use Calendar first.",
            ),
            (
                F::Reminders,
                P::Reminders,
                "Ask a Fonso to use Reminders first.",
            ),
            (
                F::Contacts,
                P::Contacts,
                "Ask a Fonso to use Contacts first.",
            ),
        ] {
            assert_eq!(when_missing(feature, permission, true), words);
        }
        assert_eq!(
            CHANGED,
            "This program changed. Close this and press Open System Settings again."
        );
    }

    /// The card promises a drag only where the list takes a file.
    #[test]
    fn a_drag_is_named_only_where_the_list_takes_a_file() {
        for row in PERMISSION_SETUP_MACOS_ROWS {
            let label = tile_label(row.program.as_str(), row.permission, Guide::List);
            let missing = when_missing(row.feature, row.permission, false);
            assert!(label.starts_with(row.program.as_str()), "{label}");
            assert!(label.ends_with("to show in Finder."), "{label}");
            for words in [label, missing] {
                assert_eq!(
                    words.contains("Drag"),
                    takes_file(row.permission),
                    "{words}"
                );
            }
        }
    }

    #[test]
    fn a_denied_monitoring_permission_points_to_the_existing_switch() {
        for version in [(15, 0), (26, 0), (27, 2), (27, 3)] {
            let guide = Guide::for_mac(P::InputMonitoring, version);
            assert_eq!(guide, Guide::Monitoring);
            assert!(!guide.draggable(P::InputMonitoring));
            assert!(guide.steps()[0].contains("switch on"));
            assert!(guide.steps()[1].contains("choose Later"));
            assert!(guide.steps()[1].contains("restarts when no Fonso is using it"));
        }
    }

    #[test]
    fn the_new_mac_control_list_is_not_a_drop_target() {
        let permission = P::Accessibility;
        let guide = Guide::Control;
        assert_eq!(Guide::for_mac(permission, (27, 2)), Guide::List);
        for version in [(27, 3), (28, 0)] {
            assert_eq!(Guide::for_mac(permission, version), guide);
        }
        assert!(!guide.draggable(permission));
        assert_eq!(
            tile_label("Helper", permission, guide),
            "Helper. Press to show in Finder."
        );
        assert!(!guide.steps().is_empty());
        let display = screen(0., 0., 1024., 486.);
        let (_, y) = super::place(
            Some(Rect::new(200., 100., 720., 480.)),
            &[display],
            0,
            guide,
        )
        .unwrap();
        assert!(y >= display.room.y && y + guide.size().1 <= display.room.bottom());
        for other in [P::ScreenRecording, P::FullDiskAccess] {
            assert_eq!(Guide::for_mac(other, (27, 3)), Guide::List);
        }
    }

    fn place(settings: Option<Rect>, screens: &[Screen], home: usize) -> Option<(f64, f64)> {
        super::place(settings, screens, home, Guide::List)
    }

    /// Written out whole, so that a slip in the table can't also be in the
    /// expected value.
    #[test]
    fn every_permission_opens_its_own_list() {
        let expected = [
            (
                P::Accessibility,
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Accessibility",
            ),
            (
                P::ScreenRecording,
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_ScreenCapture",
            ),
            (
                P::InputMonitoring,
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_ListenEvent",
            ),
            (
                P::Calendars,
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Calendars",
            ),
            (
                P::Reminders,
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Reminders",
            ),
            (
                P::Contacts,
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Contacts",
            ),
            (
                P::FullDiskAccess,
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_AllFiles",
            ),
        ];
        for (permission, address) in expected {
            assert_eq!(list_address(permission), address);
        }
        for row in PERMISSION_SETUP_MACOS_ROWS {
            assert!(
                expected.iter().any(|(p, _)| *p == row.permission),
                "{:?} is served and has no address here",
                row.permission
            );
        }
    }

    #[test]
    fn the_local_network_has_its_own_address() {
        assert_eq!(
            LOCAL_NETWORK,
            "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_LocalNetwork"
        );
    }

    /// A screen with a 25-point menu bar and an 80-point Dock.
    fn screen(x: f64, y: f64, width: f64, height: f64) -> Screen {
        Screen {
            bounds: Rect::new(x, y, width, height),
            room: Rect::new(x, y + 25., width, height - 105.),
        }
    }

    fn card(at: (f64, f64)) -> Rect {
        Rect::new(at.0, at.1, SIZE.0, SIZE.1)
    }

    fn inside(card: Rect, room: Rect) -> bool {
        card.x >= room.x
            && card.y >= room.y
            && card.right() <= room.right()
            && card.bottom() <= room.bottom()
    }

    #[test]
    fn the_card_stands_beside_the_window_on_the_screen_that_shows_it() {
        let main = screen(0., 0., 1728., 1117.);
        let left = screen(-1440., 100., 1440., 900.);
        let right = screen(1728., -200., 1920., 1200.);
        let screens = [main, left, right];
        for (name, on, frame, x) in [
            ("main, room right", main, (300., 120., 735., 800.), 1047.),
            ("main, room left", main, (900., 120., 735., 800.), 570.),
            ("left screen", left, (-1300., 200., 735., 700.), -553.),
            (
                "left screen, at its right edge",
                left,
                (-735., 200., 735., 700.),
                -1065.,
            ),
            ("right screen", right, (1800., 0., 735., 700.), 2547.),
            (
                "right screen, at its right edge",
                right,
                (2913., 0., 735., 700.),
                2583.,
            ),
            // Mostly on the main screen, a little on the left one.
            ("across two screens", main, (-100., 120., 735., 800.), 647.),
        ] {
            let frame = Rect::new(frame.0, frame.1, frame.2, frame.3);
            let card = card(place(Some(frame), &screens, 0).unwrap());
            assert_eq!(card.x, x, "{name}");
            assert!(inside(card, on.room), "{name}: {card:?} leaves the screen");
            assert_eq!(card.shared_with(frame), 0., "{name}: it covers the window");
            assert!(
                card.y >= frame.y && card.bottom() <= frame.bottom(),
                "{name}: {card:?} isn't beside {frame:?}"
            );
        }
        // Beside the start of the open list, 240 points down a tall window.
        let tall = Rect::new(300., 120., 735., 800.);
        assert_eq!(place(Some(tall), &screens, 0).unwrap().1, 120. + 240. - 97.);
        let short = Rect::new(300., 120., 735., 400.);
        assert_eq!(
            place(Some(short), &screens, 0).unwrap().1,
            120. + 140. - 97.
        );
    }

    #[test]
    fn a_small_screen_keeps_the_card_inside_and_the_switches_in_reach() {
        let small = screen(0., 0., 1000., 700.);
        for frame in [
            Rect::new(130., 40., 735., 600.),
            Rect::new(0., 25., 1000., 595.),
            Rect::new(265., 300., 735., 400.),
        ] {
            let card = card(place(Some(frame), &[small], 0).unwrap());
            assert!(inside(card, small.room), "{card:?}");
            assert!(
                card.right() < frame.x + frame.width / 2.,
                "{card:?} covers the switches of {frame:?}"
            );
        }
        // The window for an app's folders has its "+" 445 points down and 338
        // to the right on such a screen, as measured on macOS 27.3.
        let small = screen(0., 0., 1024., 768.);
        let frame = Rect::new(142., 57., 741., 625.);
        for guide in [Guide::MailFolders, Guide::MessageFolders] {
            let (_, y) = super::place(Some(frame), &[small], 0, guide).unwrap();
            assert!(y + guide.size().1 <= 430., "{guide:?} covers the +");
        }
        // A window hanging far below the screen's edge.
        let low = Rect::new(0., 650., 735., 800.);
        let card = card(place(Some(low), &[screen(0., 0., 1728., 800.)], 0).unwrap());
        assert_eq!(card.bottom(), 720. - INSET);
    }

    /// Measured on macOS 27.3.1 on a screen 1280 points wide: System Settings
    /// at (270, 102), its window for choosing an app from 128 points on, the
    /// first "+" at 534 and the second one from 415.
    #[test]
    fn the_card_for_an_apps_folders_lies_over_the_window_that_takes_the_app() {
        let display = screen(0., 0., 1280., 960.);
        let frame = Rect::new(270., 102., 741., 625.);
        for guide in [Guide::MailFolders, Guide::MessageFolders] {
            let (x, y) = super::place(Some(frame), &[display], 0, guide).unwrap();
            assert_eq!((x, y), (91., 90.), "{guide:?}");
            assert!(x + guide.size().0 < 415., "{guide:?} covers a +");
            // On a large screen the same place, not beside the window.
            let large = screen(0., 0., 2560., 1440.);
            let (x, y) = super::place(Some(frame), &[large], 0, guide).unwrap();
            assert_eq!((x, y), (91., 90.), "{guide:?}");
            // Hanging over the screen's lower edge.
            let low = Rect::new(270., 700., 741., 625.);
            let (_, y) = super::place(Some(low), &[display], 0, guide).unwrap();
            assert_eq!(y + guide.size().1, display.room.bottom() - INSET);
        }
    }

    #[test]
    fn with_no_window_the_card_stands_at_the_left_edge_of_the_apps_own_screen() {
        let screens = [
            screen(0., 0., 1728., 1117.),
            screen(1728., -200., 1920., 1200.),
        ];
        for (home, screen) in screens.iter().enumerate() {
            let card = card(place(None, &screens, home).unwrap());
            assert_eq!(card.x, screen.room.x + INSET);
            assert_eq!(
                card.y - screen.room.y,
                screen.room.bottom() - card.bottom(),
                "it isn't in the middle"
            );
        }
        // A window on no screen counts as none, and a screen that has gone
        // leaves the first.
        let nowhere = Rect::new(9000., 9000., 735., 700.);
        assert_eq!(place(Some(nowhere), &screens, 1), place(None, &screens, 1));
        assert_eq!(place(None, &screens, 7), place(None, &screens, 0));
        assert_eq!(place(None, &[], 0), None);
    }

    #[test]
    fn only_an_ordinary_window_of_its_size_holds_the_lists() {
        let window = Rect::new(0., 0., 735., 650.);
        assert!(holds_the_lists(0, window));
        assert!(!holds_the_lists(3, window));
        assert!(!holds_the_lists(0, Rect::new(0., 0., 300., 650.)));
        assert!(!holds_the_lists(0, Rect::new(0., 0., 735., 90.)));
    }
}
