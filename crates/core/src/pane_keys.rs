//! The keys each pane names in the status bar and the palette.

pub use crate::input::Hint;
use crate::sign_ins::words::SIGN_IN_AGAIN;

/// The ordered hints for a pane.
pub type Hints = &'static [Hint];

const COPY_STEP_ID: &str = if cfg!(target_os = "macos") {
    "⌥⌘C"
} else {
    "Ctrl+Alt+C"
};

/// Alfonso has no keys of its own.
pub const ALFONSO: Hints = &[];

/// The keys for Board.
pub const BOARD: Hints = &[
    ("\u{2191}\u{2193}", "Lane"),
    ("Enter", "Open or fold"),
    ("f", "Finished items"),
];

/// The keys for Notes.
pub const NOTES: Hints = &[("\u{2191}\u{2193}", "Note"), ("Enter", "Open")];

/// The keys for Asks.
pub const ASKS: Hints = &[
    ("\u{2191}\u{2193}", "Ask"),
    ("Enter", "Open"),
    ("c", "Open or closed"),
];

/// The keys for Cache.
pub const CACHE: Hints = &[
    ("\u{2190}\u{2192}", "Step"),
    ("\u{2191}\u{2193}", "Turn"),
    ("Enter", "Open or fold"),
    ("+ \u{2212}", "Zoom"),
    ("Home End", "First or last"),
];

/// The keys for the Rooms list.
pub const ROOM_LIST: Hints = &[
    ("\u{2191}\u{2193}", "Room"),
    ("n", "New room"),
    ("e", "Ended rooms"),
];

const SEARCH_ROOMS: Hint = ("/", crate::panes::rooms::SEARCH_ROOMS);

/// The room list's shortcuts when its search is available.
pub const ROOM_LIST_WITH_SEARCH: Hints = &[ROOM_LIST[0], ROOM_LIST[1], ROOM_LIST[2], SEARCH_ROOMS];

/// Filtered rooms can be reached without opening one.
pub const ROOM_SEARCH_RESULTS: Hints =
    &[ROOM_LIST[0], ("Return", "Open"), SEARCH_ROOMS, ROOM_LIST[1]];

/// Typing in the room search takes precedence over list shortcuts.
pub const ROOM_SEARCH_FIELD: Hints = &[
    ("↓", "First room"),
    ("Return", "Open"),
    ("Esc", "Clear or leave search"),
];

/// The keys for Computers.
pub const COMPUTERS: Hints = &[
    ("\u{2191}\u{2193}", "Computer"),
    ("Enter", "Open or close"),
    ("\u{2192}\u{2190}", "Open or close"),
    ("Space", "Turn use on or off"),
    ("m n", "Codes match, or don\u{2019}t"),
    ("c", "Cancel pairing"),
    ("p", "Pair"),
    ("e", "Removed computers"),
];

pub const COMPUTERS_SAVE: Hint = ("Return", "Save when ready");

/// The keys for Computers while the open row's pairing id can be copied.
pub const COMPUTERS_WITH_ID: Hints = &[
    ("\u{2191}\u{2193}", "Computer"),
    ("Enter", "Open or close"),
    ("\u{2192}\u{2190}", "Open or close"),
    ("Space", "Turn use on or off"),
    ("m n", "Codes match, or don\u{2019}t"),
    ("c", "Cancel pairing"),
    ("p", "Pair"),
    ("y", crate::menus::COPY_PAIRING_ID),
    ("e", "Removed computers"),
];

/// The keys for Computers while this computer's row is open and has the
/// cursor: `r` opens the field that renames it.
pub const COMPUTERS_RENAMEABLE: Hints = &[
    ("\u{2191}\u{2193}", "Computer"),
    ("Enter", "Open or close"),
    ("\u{2192}\u{2190}", "Open or close"),
    ("Space", "Turn use on or off"),
    ("m n", "Codes match, or don\u{2019}t"),
    ("c", "Cancel pairing"),
    ("p", "Pair"),
    ("r", "Rename this computer"),
    ("y", "Copy pairing id"),
    ("e", "Removed computers"),
];

/// The keys for Computers while the field that renames this computer is
/// open.
pub const COMPUTERS_RENAMING: Hints = &[("Return", "Rename"), ("Esc", "Cancel")];

/// The keys for Computers while a new name for this computer is on its way:
/// none act until Callosum answers.
pub const COMPUTERS_RENAME_SENT: Hints = &[];

/// The keys for Projects & Workspaces while a project's card is picked, or
/// nothing is: the arrows move through the cards, which stand several to a
/// row, and the workspace headings between them.
pub const PROJECTS: Hints = &[
    ("←→↑↓", "Project or workspace"),
    ("Enter", "Open or act"),
    ("/", "Search projects"),
    ("Tab Shift+Tab", "Next or previous control"),
    ("Esc", "Back"),
];

/// The keys for Projects & Workspaces while a workspace's heading is
/// picked: left and right close and open it.
pub const PROJECTS_WORKSPACE: Hints = &[
    ("↑↓", "Project or workspace"),
    ("←→", "Close or open workspace"),
    ("Enter", "Open or act"),
    ("/", "Search projects"),
    ("Tab Shift+Tab", "Next or previous control"),
    ("Esc", "Back"),
];

/// The keys for Magic Context. Its memories stand as cards, two to a row
/// when there is room, so all four arrows move among them.
pub const MAGIC_CONTEXT: Hints = &[
    ("←→↑↓", "Move"),
    ("Enter", "Open"),
    ("Space", "Pick"),
    ("Shift+↑↓", "Pick a range"),
    ("Esc", "Back"),
];

pub const MEMORIES: Hints = &[("↑↓", "Memory"), ("Enter", "Open")];
pub const DREAMER: Hints = &[];

/// The keys for Artifacts: Return opens the picked artifact in the reader.
pub const ARTIFACTS: Hints = &[("\u{2191}\u{2193}", "Artifact"), ("Return", "Open")];

/// The keys for Permissions.
pub const PERMISSIONS: Hints = &[
    ("\u{2191}\u{2193}", "Permission"),
    ("x", "Revoke"),
    ("e", "Workers’ permissions"),
];

/// The keys for Device Approvals.
pub const DEVICE_APPROVALS: Hints = &[
    ("\u{2191}\u{2193}", "Request"),
    ("a", "Approve"),
    ("c", "Cancel"),
    ("t", "Check again"),
];

/// The keys for the file reader while it shows something that is not under
/// review (a stored file, a link, a file sent with a message). It only
/// scrolls then: versions and notes belong to a review, so their keys are
/// named for a review alone.
pub const READER: Hints = &[("\u{2191}\u{2193}", "Scroll")];

/// The keys for a review in the reader.
const REVIEW: [Hint; 8] = [
    READER[0],
    ("v", "Version"),
    ("c", "The file or its changes"),
    ("n p", "Next or previous note"),
    ("Enter", "Reply"),
    ("d", "Done"),
    ("f", "Won’t fix"),
    ("o", "Reopen"),
];

/// Takes back the state waiting on the note reached.
const UNDO: Hint = ("u", "Undo");

/// Sends the person's drafts on the review.
const SEND: Hint = (
    if cfg!(target_os = "macos") {
        "\u{2318}Return"
    } else {
        "Ctrl+Return"
    },
    "Send",
);

/// The review's keys, then the ones that act on the person's drafts.
const REVIEW_UNDO: Hints = &[
    REVIEW[0], REVIEW[1], REVIEW[2], REVIEW[3], REVIEW[4], REVIEW[5], REVIEW[6], REVIEW[7], UNDO,
];
const REVIEW_SEND: Hints = &[
    REVIEW[0], REVIEW[1], REVIEW[2], REVIEW[3], REVIEW[4], REVIEW[5], REVIEW[6], REVIEW[7], SEND,
];
const REVIEW_UNDO_SEND: Hints = &[
    REVIEW[0], REVIEW[1], REVIEW[2], REVIEW[3], REVIEW[4], REVIEW[5], REVIEW[6], REVIEW[7], UNDO,
    SEND,
];

/// The reader's status hints for what it is showing: a review or not, and
/// on a review whether `u` takes back a state waiting on the note reached
/// (`undo`) and whether the person has drafts the send chord sends (`send`).
pub fn reader(shows_review: bool, undo: bool, send: bool) -> Hints {
    match (shows_review, undo, send) {
        (false, ..) => READER,
        (true, false, false) => &REVIEW,
        (true, true, false) => REVIEW_UNDO,
        (true, false, true) => REVIEW_SEND,
        (true, true, true) => REVIEW_UNDO_SEND,
    }
}

/// Whether `key`, as a hint names it, types a character in a text field:
/// every key it names is a single letter, digit or sign (`q`, `1–4`), with
/// Shift or without, or Space. Another key's name (`Enter`), an arrow and a
/// shortcut are none.
pub fn types(key: &str) -> bool {
    key.split([' ', '\u{2013}']).all(|key| {
        let key = key.strip_prefix("Shift+").unwrap_or(key);
        if key == "Space" {
            return true;
        }
        let mut signs = key.chars();
        signs.next().is_some_and(|sign| sign.is_ascii_graphic()) && signs.next().is_none()
    })
}

/// The keys for Room.
pub const ROOM: Hints = &[
    ("\u{2191}\u{2193}", "Scroll"),
    ("Enter", "Write"),
    ("q", "Quote"),
    ("a", "Agree"),
    ("m", "Show more"),
    ("f", "Next link"),
    ("o", "Room menu"),
    ("Home", "Earlier posts"),
];

/// The keys while the person types in a room's message box. A letter is text
/// there, not one of the shortcuts above, and Tab doesn't leave the box.
pub const ROOM_TYPING: Hints = &[
    ("Enter", "Post"),
    ("Shift+Enter", "New line"),
    ("@", "Name a Fonso"),
    ("Esc", "Leave the box"),
];

/// The keys for Transcript.
pub const TRANSCRIPT: Hints = &[
    ("\u{2191}\u{2193}", "Scroll"),
    ("Enter", "Write"),
    ("q", "Quote"),
    ("s", "Send now"),
    // Listed before "What it said" and "Open the approval": a
    // narrow window cuts the end of this row off, and the changes
    // open no other way without the pointer.
    ("c", "Open the changes"),
    ("e", "What it said"),
    ("o", "Open the approval"),
];

/// The keys in the chat pane with no ring and a model picker.
pub const RUNE_CHAT: Hints = &[
    ("Enter", "Write"),
    ("↑↓", "Move"),
    ("1–4", "Detail"),
    ("m", "Model"),
    ("d", "Chat settings"),
    ("q", "Quote"),
    ("s", "Send now"),
];

/// The keys listed while the Chat detail panel is open.
pub const CHAT_DETAIL: Hints = &[
    ("Tab Shift+Tab", "Next or previous control"),
    ("←→", "Choose"),
    ("Space Enter", "Change or open"),
    ("Esc", "Close"),
];

/// The distance in points that an arrow key moves the chat.
pub const CHAT_SCROLL_STEP: f32 = 60.;

/// The keys for Chat.
pub const CHAT: Hints = TRANSCRIPT;

/// The keys for Needs you.
pub const NEEDS: Hints = &[
    ("\u{2191}\u{2193}", "Ask"),
    ("\u{2190}\u{2192}", "Fonso column"),
    ("Enter", "Open"),
    ("c", "Columns or Grouped"),
    ("o", "Oldest or newest first"),
];

/// The keys for Room Members.
pub const ROOM_MEMBERS: Hints = &[
    ("\u{2191}\u{2193}", "Member"),
    ("i", "Pick one to add"),
    ("a", "Add"),
    ("x", "Remove"),
];

/// The keys for Fleet.
pub const FLEET: Hints = &[("Arrows", "Fonso"), ("Enter", "Show it")];

/// Tab where it goes through a page's own controls instead of its panes.
const CONTROLS: Hint = ("Tab Shift+Tab", "Next or previous control");

/// The keys for Sign-ins & keys.
pub const SIGN_INS: Hints = &[
    ("\u{2191}\u{2193}", "Sign-in or key"),
    ("Enter", "Open or close"),
    CONTROLS,
    ("Esc", "Back"),
];

/// The keys for Sign-ins & keys while a login that went with a removed
/// computer is picked. It has nothing to open; letters press its buttons.
pub const SIGN_INS_LOST: Hints = &[
    ("\u{2191}\u{2193}", "Sign-in or key"),
    ("s", SIGN_IN_AGAIN),
    ("i", "Dismiss"),
    CONTROLS,
    ("Esc", "Back"),
];

/// The same keys for a lost login that can only be dismissed: the app can't
/// sign in to it again.
pub const SIGN_INS_LOST_FOR_GOOD: Hints = &[
    ("\u{2191}\u{2193}", "Sign-in or key"),
    ("i", "Dismiss"),
    CONTROLS,
    ("Esc", "Back"),
];

/// The keys for Settings.
pub const SETTINGS: Hints = &[
    ("\u{2191}\u{2193}", "Setting"),
    ("\u{2190}\u{2192}", "Change it"),
    ("Enter", "Open, flip or edit"),
    ("Ctrl+Tab", "Next page"),
    CONTROLS,
];

/// A focused Theme radio takes the arrows; the pane itself changes Accent.
pub fn appearance(theme_focused: bool) -> Hints {
    if theme_focused {
        &[
            ("\u{2190}\u{2192}", "Change theme"),
            ("Ctrl+Tab", "Next page"),
            CONTROLS,
        ]
    } else {
        &[
            ("\u{2190}\u{2192}", "Change accent"),
            ("Ctrl+Tab", "Next page"),
            CONTROLS,
        ]
    }
}

/// The keys on the App icon row's tiles, where the arrows only move and
/// Return picks.
pub const APP_ICON: Hints = &[
    ("Arrows", "App icon"),
    ("Enter", "Pick it"),
    ("Ctrl+Tab", "Next page"),
    CONTROLS,
];

/// The keys for Work.
pub const WORK: Hints = &[
    ("\u{2191}\u{2193}", "Work"),
    ("Enter", "Show how it ran"),
    ("f", "Filter"),
];

/// The keys for Shells.
pub const SHELLS: Hints = &[
    ("\u{2191}\u{2193}", "Command"),
    ("Enter", "Open"),
    (crate::panes::shells::STOP_KEY, "Hold to stop"),
    (crate::panes::shells::SWITCH_KEY, "Its own or its workers"),
];

const ANALYTICS_TABS: Hint = ("1 2 3 4 5 6", "Tab");

/// A run is a single selection, not a row of cells as in Explore.
pub const RUNS_TAB: Hints = &[
    ("↑↓", "Run"),
    ("Return", "Open details"),
    ("f", "Filters"),
    ANALYTICS_TABS,
];

/// A selection from Explore that Runs can't represent has no list or filters.
pub const RUNS_BLOCKED: Hints = &[ANALYTICS_TABS];

/// Budgets has no date or cell cursor. Tab visits the row controls.
pub const BUDGETS: Hints = &[("Tab", "Next control"), ("Enter", "Open"), ANALYTICS_TABS];

/// The keys for Analytics: its rows and cells, the date picker (`t`), and
/// the arrows beside the date button (`,` later, `.` earlier).
pub const ANALYTICS: Hints = &[
    ("\u{2191}\u{2193}\u{2190}\u{2192}", "Rows and cells"),
    ("Enter", "Look closer"),
    ("\u{232b}", "Back up"),
    ("t", "Open span"),
    (", .", "Move span"),
    ANALYTICS_TABS,
    ("m", "Figure"),
    ("s", "Split"),
    ("c", "Compare"),
    ("y x", "Explore rows, columns"),
    ("e", "Scores effort"),
];

/// The keys for Flows.
pub const FLOWS: Hints = &[
    ("\u{2191}\u{2193}", "Automation"),
    ("t", "Tabs"),
    ("/", "Search"),
    ("a", "Fonsos"),
    ("e", "Removed"),
];

/// The keys for Flow details.
pub const FLOW_DETAILS: Hints = &[("\u{2191}\u{2193}", "Scroll")];
pub const FLOW_UNINSTALL: Hints = &[("\u{2191}\u{2193}", "Scroll"), ("x", "Uninstall")];
pub const FLOW_TURN_OFF: Hints = &[("\u{2191}\u{2193}", "Scroll"), ("t", "Turn off")];

/// The keys for the Catalog list.
pub const CATALOG: Hints = &[
    ("\u{2191}\u{2193}", "Package"),
    ("\u{2190}\u{2192}", "Kind"),
    ("/", "Search"),
];

/// The keys for the Catalog list where Install MCP server… stands over it.
pub const CATALOG_SERVERS: Hints = &[
    ("\u{2191}\u{2193}", "Package"),
    ("\u{2190}\u{2192}", "Kind"),
    ("/", "Search"),
    ("n", "Install MCP server"),
];

/// The same where the open directory's switch shows.
pub const CATALOG_MORE: Hints = &[
    ("\u{2191}\u{2193}", "Package"),
    ("\u{2190}\u{2192}", "Kind"),
    ("/", "Search"),
    ("n", "Install MCP server"),
    ("m", "More"),
];

/// The keys for the Catalog list where New persona… stands over it.
pub const CATALOG_PERSONAS: Hints = &[
    ("\u{2191}\u{2193}", "Package"),
    ("\u{2190}\u{2192}", "Kind"),
    ("/", "Search"),
    ("n", "New persona"),
];

/// The keys for the package picked in the Catalog.
pub const PACKAGE: Hints = &[("\u{2191}\u{2193}", "Scroll")];

/// The same where its page has buttons or tools, which Tab goes through.
pub const PACKAGE_CONTROLS: Hints = &[
    ("\u{2191}\u{2193}", "Scroll"),
    ("Tab Shift+Tab", "Next or previous control"),
];

/// The keys for the Backup & Restore place's restore point list.
pub const BACKUP: Hints = &[
    ("\u{2191} \u{2193}", "Move"),
    ("Return", "Open"),
    ("Esc", "Back"),
    ("p", "Pause backups"),
];

/// The same list while backups are paused, where p resumes them.
pub const BACKUP_PAUSED: Hints = &[
    ("\u{2191} \u{2193}", "Move"),
    ("Return", "Open"),
    ("Esc", "Back"),
    ("p", "Resume backups"),
];

/// The same list while backup isn't on for this computer: there is nothing to
/// pause.
pub const BACKUP_OFF: Hints = &[
    ("\u{2191} \u{2193}", "Move"),
    ("Return", "Open"),
    ("Esc", "Back"),
];

/// The keys inside a restore point the place has opened.
pub const BACKUP_OPENED: Hints = &[
    ("\u{2191} \u{2193}", "Move"),
    ("Return", "Open"),
    ("r", "Restore"),
    ("Esc", "Back to restore points"),
];
pub const FLOW_TURN_ON: Hints = &[("\u{2191}\u{2193}", "Scroll"), ("t", "Turn on")];

/// The keys for Quotas.
pub const QUOTAS: Hints = &[("\u{2191}\u{2193}", "Account"), ("Return", "Open account")];

/// The keys for Stats for nerds, while it has room for more than the three
/// averages.
pub const STATS: Hints = &[("\u{2190}\u{2192}", "1 min, 5 min or 1 h")];

/// The additional keys in an account dialog that offers a reset.
pub const USAGE_ACCOUNT: &[(&[&str], &str)] =
    &[(&["Tab"], "Next control"), (&["Return"], "Hold to use")];

/// The keys for Context Map.
pub const CONTEXT_MAP: Hints = &[
    ("\u{2190}\u{2192}", "Box"),
    ("Enter", "Open in the chat"),
    ("b", "By message or kind"),
    ("c", "Conversation only"),
];

/// The keys for Step Log.
pub const STEP_LOG: Hints = &[
    ("↑↓", "Step"),
    ("Return", "Open step"),
    (COPY_STEP_ID, "Copy message id"),
];

/// Timeline has no keys of its own.
pub const TIMELINE: Hints = &[];

/// Context has no keys of its own.
pub const CONTEXT: Hints = &[];

/// The keys for Context breakdown.
pub const BREAKDOWN: Hints = &[("↑↓", "Part"), ("Enter", "Open part")];

/// The keys for an empty pane.
pub const EMPTY: Hints = &[("r", "Pick what it shows")];

/// The keys for CortexKit on this computer while its module list holds the
/// keyboard. Every pointer action on the brain beside the list has a key
/// here: Shift with an arrow turns it and keeps it at that angle, and `r`
/// sets it back to where it started.
pub const STATUS_PAGE: Hints = &[
    ("\u{2191}\u{2193}", "Module"),
    ("Home End", "First or last"),
    ("Enter Space", "Details"),
    ("Esc", "Close details"),
    ("Shift+\u{2190}\u{2192}\u{2191}\u{2193}", "Turn the brain"),
    ("r", "Turn it back"),
];

#[cfg(test)]
mod tests {
    #[test]
    fn a_hints_key_types_only_where_it_names_letters_digits_or_signs() {
        for key in ["q", "1–4", "m n", "/", "Shift+f", "Space"] {
            assert!(super::types(key), "{key}");
        }
        for key in [
            "Enter",
            "↑↓",
            "←",
            "Tab",
            "Home End",
            "Shift+Enter",
            "⌘K",
            "Ctrl+K",
            "Page Up",
        ] {
            assert!(!super::types(key), "{key}");
        }
    }

    #[test]
    fn return_opens_a_runs_details_and_is_not_named_while_they_cannot_open() {
        assert_eq!(super::RUNS_TAB[1], ("Return", "Open details"));
        assert!(!super::RUNS_BLOCKED.contains(&("Return", "Open details")));
    }
}
