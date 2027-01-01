//! The app's named sizes: type, spacing, corner radii and control heights.
//! Colours come from the palette (`crate::palette`); everything else a pane
//! measures comes from here, so a new screen takes the sizes the others use
//! instead of picking its own. `DESIGN.md` at the repository's root says
//! what each is for, and the fence beside this file fails on a new literal
//! size, spacing, radius or control height anywhere else under `src/`.
//!
//! A type style is a whole `TextStyle`, line height included, and is never resized
//! where it is used. Its line height is its size times [`LINE_HEIGHT`], except the
//! chat's styles of running text and code (`BODY`, `TEXT`, `CODE`, `CODE_SMALL`),
//! whose lines are set closer.

// The scale names every size a screen may take, so some have no user until
// the screens that need them move to the scale.
#![allow(dead_code, reason = "some sizes have no user yet")]

use rune::TextStyle;

use super::{MEDIUM, REGULAR, SEMIBOLD};

#[cfg(test)]
mod fence;

/// A line's height as a multiple of its type's size, the golden ratio, for
/// type that has no line height of its own.
#[allow(clippy::approx_constant, reason = "Keep the exact layout multiplier")]
pub const LINE_HEIGHT: f32 = 1.618_034;

/// The fade where messages scroll under the head of a chat or ask.
pub(crate) const CONVERSATION_FADE: f32 = 18.;

/// Pane and section labels ("BOARD", "FOLDERS"), whose words the caller
/// writes in capitals.
pub(crate) const CAPTION: TextStyle = TextStyle::new(10.5, SEMIBOLD).lh(10.5 * LINE_HEIGHT);
/// Times, counts, and the secondary line under a title.
pub(crate) const META: TextStyle = TextStyle::new(11.5, REGULAR).lh(11.5 * LINE_HEIGHT);
/// The time of a call that runs, on its card in a step: as the quiet words beside it.
pub(crate) const STEP_TIME: TextStyle = TextStyle::new(12., REGULAR).lh(12. * LINE_HEIGHT);
/// Rows, notes, and most of the app's words.
pub const TEXT: TextStyle = TextStyle::new(12., REGULAR).lh(16.);
/// Buttons, chips, field labels and tabs.
pub(crate) const LABEL: TextStyle = TextStyle::new(12., MEDIUM).lh(12. * LINE_HEIGHT);
/// A command label has the same line box at both button heights.
pub(crate) const ACTION_LABEL: TextStyle = TextStyle::new(12., MEDIUM).lh(16.);
pub(crate) const PLAIN_ACTION_LABEL: TextStyle =
    TextStyle::new(12.5, REGULAR).lh(12.5 * LINE_HEIGHT);
/// The label in a file card's compact Open button.
pub(crate) const FILE_OPEN_LABEL: TextStyle = TextStyle::new(11., MEDIUM).lh(14.);
/// The arrow in the Open button and on a highlighted file line.
pub(crate) const FILE_OPEN_ICON: f32 = 11.;
/// Supplementary counts in a file card's head.
pub(crate) const FILE_CHANGE_NOTE: TextStyle = TextStyle::new(11., REGULAR).lh(16.);
/// A repair step occupies the same line box as the doctor's waiting text.
pub(crate) const DOCTOR_PROGRESS_HEIGHT: f32 = 17.;
pub(crate) const DOCTOR_PROGRESS: TextStyle =
    TextStyle::new(12., REGULAR).lh(DOCTOR_PROGRESS_HEIGHT);
pub(crate) const ACTION_ROW_INSET: f32 = 9.;
pub(crate) const ACTION_MAX_WIDTH: f32 = 280.;
/// The words of a question in a small dialog.
pub(crate) const QUESTION: TextStyle = TextStyle::new(12.5, REGULAR).lh(12.5 * LINE_HEIGHT);
/// A selected value beside its icon in a form.
pub(crate) const PICKER_VALUE: TextStyle = TextStyle::new(12.5, MEDIUM).lh(20.);
/// A project or workspace and its location share a heading across its detail and review pages.
pub(crate) const PROJECT_TITLE: TextStyle = TextStyle::new(17., SEMIBOLD).lh(17. * LINE_HEIGHT);
pub(crate) const PROJECT_SUBTITLE: TextStyle = TextStyle::new(12., REGULAR).lh(12. * LINE_HEIGHT);
/// A folder's computer, above its path in Projects.
pub(crate) const FOLDER_COMPUTER: TextStyle = TextStyle::new(12., SEMIBOLD).lh(12. * LINE_HEIGHT);
/// Help below a project folder's warning.
pub(crate) const FOLDER_NOTE: TextStyle = TextStyle::new(11., REGULAR).lh(11. * LINE_HEIGHT);
/// A computer's name in the list of computers, and the line under it.
pub(crate) const COMPUTER_NAME: TextStyle = TextStyle::new(13., MEDIUM).lh(13. * LINE_HEIGHT);
pub(crate) const COMPUTER_NOTE: TextStyle = TextStyle::new(12., REGULAR).lh(12. * LINE_HEIGHT);
/// A paired computer's permission and the warning under one that needs review.
pub(crate) const COMPUTER_PERMISSION: TextStyle =
    TextStyle::new(12.5, REGULAR).lh(12.5 * LINE_HEIGHT);
pub(crate) const COMPUTER_PERMISSION_REVIEW: TextStyle =
    TextStyle::new(11., REGULAR).lh(11. * LINE_HEIGHT);
/// The space after a comma in the paired computer's list of programs.
pub(crate) const COMPUTER_PROGRAM_GAP: f32 = 3.;
/// The words of a program in the review of changed programs, what became of it, and
/// "Before" and "After" over a value.
pub(crate) const PROGRAM_NOTE: TextStyle = TextStyle::new(12.5, REGULAR).lh(12.5 * LINE_HEIGHT);
pub(crate) const PROGRAM_BADGE: TextStyle = TextStyle::new(12., REGULAR).lh(12. * LINE_HEIGHT);
pub(crate) const PROGRAM_SIDE: TextStyle = TextStyle::new(11., REGULAR).lh(11. * LINE_HEIGHT);
/// The question after a restore, on the page Automations.
pub(crate) const FLOW_RESTORE_TEXT: TextStyle = TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT);
pub(crate) const FLOW_RESTORE_NOTE: TextStyle = TextStyle::new(12., REGULAR).lh(12. * LINE_HEIGHT);
/// Prose: chat, dialogs and documents.
pub const BODY: TextStyle = TextStyle::new(13., REGULAR).lh(18.);
/// The two centred lines that stand in for an incomplete page of chat.
pub(crate) const HISTORY_TITLE: TextStyle = TextStyle::new(14., SEMIBOLD);
pub(crate) const HISTORY_NOTE: TextStyle = TextStyle::new(13., REGULAR);
pub(crate) const HISTORY_INSET: f32 = 20.;
/// Maximum line width of a notice that stands in place of the chat history.
pub(crate) const CHAT_NOTICE_WIDTH: f32 = 480.;
/// A paragraph that stands in place of a page whose data can't be read.
pub(crate) const DAMAGED_NOTICE_TEXT: TextStyle = TextStyle::new(13., REGULAR).lh(19.);
pub(crate) const DAMAGED_NOTICE_WIDTH: f32 = 420.;
pub(crate) const DAMAGED_NOTICE_TOP: f32 = 76.;
pub(crate) const DAMAGED_NOTICE_MAX_TOP: f32 = 88.;
/// A refusal printed below the chat's message box.
pub(crate) const CHAT_BOX_NOTE: TextStyle = TextStyle::new(12., REGULAR).lh(12. * LINE_HEIGHT);
pub(crate) const CHAT_BOX_NOTE_INSET: f32 = 14.;
/// A row's or a card's title.
pub const TITLE: TextStyle = TextStyle::new(13., SEMIBOLD).lh(13. * LINE_HEIGHT);
/// A dialog's or a section's title.
pub const HEADING: TextStyle = TextStyle::new(15., SEMIBOLD).lh(15. * LINE_HEIGHT);
/// A place's page title.
pub(crate) const PAGE: TextStyle = TextStyle::new(20., SEMIBOLD).lh(20. * LINE_HEIGHT);
/// A restore question can run to two lines when it names the computer.
pub const RESTORE_HEADING: TextStyle = TextStyle::new(20., SEMIBOLD).lh(26.);
/// One big number, as Analytics and Usage show.
pub(crate) const FIGURE: TextStyle = TextStyle::new(30., SEMIBOLD).lh(30. * LINE_HEIGHT);
/// Commands, paths and code.
pub const CODE: TextStyle = TextStyle::new(12., REGULAR).mono().lh(18.);
/// A code read from this screen and typed on another computer.
pub(crate) const COMPUTER_ADD_CODE: TextStyle = TextStyle::new(26., SEMIBOLD).mono().lh(34.);
/// The field where a code displayed on another computer is entered.
pub(crate) const COMPUTER_ADD_CODE_FIELD: f32 = 48.;
/// Commands, paths and code set small, beside smaller words.
pub(crate) const CODE_SMALL: TextStyle = TextStyle::new(11., REGULAR).mono().lh(16.);

// Spacing: every gap and padding takes one of these steps, in points. The
// inside edge of a pane is not a step: it stays `panes::GUTTER` (14).

/// The smallest spacing step, 2 points, for a gap or padding.
pub const S2: f32 = 2.;
/// The 4-point spacing step, for a gap or padding.
pub const S4: f32 = 4.;
/// The 6-point spacing step, for a gap or padding.
pub const S6: f32 = 6.;
/// The 8-point spacing step, for a gap or padding.
pub const S8: f32 = 8.;
/// The 10-point spacing step, for a gap or padding.
pub const S10: f32 = 10.;
/// The 12-point spacing step, for a gap or padding.
pub const S12: f32 = 12.;
/// The 16-point spacing step, for a gap or padding.
pub const S16: f32 = 16.;
/// The largest spacing step, 24 points, for a gap or padding.
pub const S24: f32 = 24.;

/// A hairline that still takes room in layout.
pub(crate) const BORDER_LINE: f32 = 1.;
/// Room for the sign-in choice within the removal question's sentence.
pub(crate) const DEVICE_REMOVAL_WIDTH: f32 = 512.;
/// The widest one action in a dialog footer needs to be.
pub(crate) const FOOT_ACTION_MAX: f32 = 240.;

// Nothing touches: words keep clear of the next thing drawn beside them, as
// `DESIGN.md` asks. These name that clearance where a list draws a group
// heading over its rows, so every list keeps the same room.

/// The least room between words and the next unlike thing: a row's fill, a
/// card's edge, a divider, a control or other words.
pub(crate) const CLEAR: f32 = S8;
/// The room above a group heading that follows other rows of its list.
pub const GROUP_ABOVE: f32 = S12;
/// The room between a group heading and the first row under it, whose
/// picked or hovered fill would otherwise run up to the heading's words.
pub const GROUP_BELOW: f32 = S8;

/// The corners of a chip.
pub(crate) const RADIUS_CHIP: f32 = 4.;
/// The corners of a control: a button, a field, a choice.
pub const RADIUS_CONTROL: f32 = 6.;
/// The corners of a card or a row.
pub const RADIUS_CARD: f32 = 8.;
/// The corners of a panel inside a pane.
pub(crate) const RADIUS_PANEL: f32 = 12.;
/// The corners of a dialog.
pub(crate) const RADIUS_DIALOG: f32 = 14.;

/// The radius that rounds the ends of something `height` points high into
/// half circles: a pill.
pub(crate) const fn pill(height: f32) -> f32 {
    height / 2.
}

/// The height of a chip.
pub(crate) const CONTROL_CHIP: f32 = 20.;

// Small source and state marks beside titles on cards.
pub(crate) const CARD_MARK_GAP: f32 = 3.;
pub(crate) const CARD_MARK_INSET: f32 = 5.;
pub(crate) const CARD_MARK_RADIUS: f32 = 7.;
pub(crate) const CARD_MARK_ICON: f32 = 10.;
pub(crate) const CARD_MARK_TEXT: TextStyle = TextStyle::new(11., REGULAR).lh(11. * LINE_HEIGHT);

/// A state tag's line, including when a narrow card puts it below the name.
pub(crate) const STATE_TAG_HEIGHT: f32 = 18.;

// A shortcut key drawn in its box (`crate::ui::key_cap`), the one look every
// place that names a key takes: the status bar, the title bar's search, the
// rail, a dialog's foot, the command list and an approval's numbers.

/// How high a key's box stands, and the least it is wide, so the box of a
/// key named by one character is square.
pub(crate) const KEY_CAP: f32 = 18.;
/// The room either side of a key's name inside its box.
pub(crate) const KEY_CAP_PAD: f32 = 5.;
/// A key's name inside its box.
pub(crate) const KEY_CAP_TEXT: TextStyle = TextStyle::new(11., MEDIUM).lh(14.);
/// The height of a small button, field or segmented choice.
pub(crate) const CONTROL_SMALL: f32 = 24.;
/// The height of a regular button, field or segmented choice.
pub(crate) const CONTROL_REGULAR: f32 = 28.;
/// The height of a large button, field or segmented choice.
pub(crate) const CONTROL_LARGE: f32 = 32.;
/// The height of a text field a form is filled in on: a point taller than a large
/// control, level with a menu's face beside it.
pub(crate) const CONTROL_FIELD: f32 = 33.;

/// A standing permission’s date drops below its words below this card width.
pub(crate) const PERMISSION_NARROW: f32 = 560.;
/// The service tile and the minimum height of an extra permission line.
pub(crate) const PERMISSION_TILE: f32 = 36.;

/// Keep the computer-switch page's frame in place while its message changes.
pub(crate) const MACHINE_PAGE_WIDTH: f32 = 520.;
pub(crate) const MACHINE_TITLE_SIZE: f32 = 26.;
pub(crate) const MACHINE_NOTE_SIZE: f32 = 13.;
pub(crate) const MACHINE_REASON_HEIGHT: f32 = 63.;
pub(crate) const MACHINE_MESSAGE_HEIGHT: f32 = 80.;
pub(crate) const MACHINE_NOTE_HEIGHT: f32 = 34.;
pub(crate) const MACHINE_PHASE_ICON: f32 = 14.;
/// The recovery prompt fits four columns of fields that hide their contents.
pub(crate) const MACHINE_QUESTION_WIDTH: f32 = 580.;
pub(crate) const MACHINE_QUESTION_GAP: f32 = 14.;

/// A saved server uses the same spacing and origin line as a Catalog entry.
pub(crate) const CATALOG_ROW_GAP: f32 = 3.;
pub(crate) const CATALOG_ORIGIN: TextStyle = TextStyle::new(11., REGULAR).lh(11. * LINE_HEIGHT);

/// A tool card puts the server's description between two lines of chips.
/// Give wrapped descriptions the same line spacing as the Catalog heading.
pub(crate) const TOOL_DESCRIPTION: TextStyle = TextStyle::new(12., REGULAR).lh(12. * LINE_HEIGHT);
/// A tool's title where many tools are listed to be approved together.
pub(crate) const TOOL_TITLE: TextStyle = TextStyle::new(13., MEDIUM).lh(18.);
pub(crate) const TOOL_TAG: TextStyle = TextStyle::new(11., SEMIBOLD).lh(11. * LINE_HEIGHT);
pub(crate) const TOOL_CHOICE: TextStyle = TextStyle::new(12.5, REGULAR).lh(12.5 * LINE_HEIGHT);
pub(crate) const TOOL_GAP: f32 = 7.;
pub(crate) const TOOL_TAG_PAD: f32 = 3.;
pub(crate) const TOOL_TAG_RADIUS: f32 = 5.;
pub(crate) const TOOL_CARD_RADIUS: f32 = 10.;
pub(crate) const TOOL_LOCK: f32 = 13.;
pub(crate) const TOOL_MARK: f32 = 14.;

// Bring files, the review that copies a project's backed-up files from a folder on
// one computer into a folder on another.

/// The room between the parts of a Bring files review, top to bottom.
pub(crate) const BRING_GAP: f32 = 14.;
/// A review's sentences, its warnings, and the From and To labels.
pub(crate) const BRING_TEXT: TextStyle = TextStyle::new(12., REGULAR).lh(12. * LINE_HEIGHT);
/// A folder's path in a review, whole however long, on as many lines as
/// it takes.
pub(crate) const BRING_PATH: TextStyle = TextStyle::new(11.5, REGULAR).mono().lh(16.);
/// The words of one row of a preview's or a copy's counts.
pub(crate) const BRING_COUNT: TextStyle = TextStyle::new(12.5, REGULAR).lh(12.5 * LINE_HEIGHT);
/// A count's number, the words of a count that asks for a look (files
/// whose two versions both stay), and the two computers of a pair brought
/// through before.
pub(crate) const BRING_COUNT_STRONG: TextStyle =
    TextStyle::new(12.5, SEMIBOLD).lh(12.5 * LINE_HEIGHT);
/// The room above and below a From or To row.
pub(crate) const BRING_PLACE_PAD: f32 = 5.;
/// The room above and below a warning's words on its amber ground.
pub(crate) const BRING_WARNING_PAD: f32 = 9.;
/// The room between a computer that is away and the line under it.
pub(crate) const BRING_AWAY_GAP: f32 = 3.;

// The rail header and its menus have their own sizes. The rows below
// keep the same spacing whether a filter is active or not.

pub(crate) const RAIL_BRANCH: TextStyle = TextStyle::new(12.5, SEMIBOLD).lh(18.);
pub(crate) const RAIL_SORT: TextStyle = TextStyle::new(12., SEMIBOLD).lh(16.);
pub(crate) const RAIL_MENU_TEXT: TextStyle = TextStyle::new(12.5, REGULAR).lh(18.);
/// Allow the same room for the label on each platform, independent of
/// how wide the interface font makes Cancel and Apply.
pub(crate) const RAIL_CANCEL_WIDTH: f32 = 64.;
pub(crate) const RAIL_APPLY_WIDTH: f32 = 55.;
/// The room between the rail's edge and its header's controls, and inside
/// a line of the rail's menus before its icon.
pub(crate) const RAIL_INSET: f32 = 9.;
/// How high the open rail's header stands, including the room below its controls.
pub(crate) const RAIL_HEAD: f32 = S4 + CONTROL_LARGE + 7.;
/// How high the collapsed rail's header stands: its one list button.
pub(crate) const RAIL_HEAD_COLLAPSED: f32 = S4 + CONTROL_LARGE + S4;
/// Width of the collapsed rail's list button, including its side padding.
pub(crate) const RAIL_LIST_BUTTON: f32 = 50.;
/// The list switch, the square Filter and New buttons, and the filter search field.
pub(crate) const CONTROL_FILTER: f32 = 30.;
/// The panel's choice of order.
pub(crate) const CONTROL_SORT: f32 = 31.;
/// The corners of the rail's panels, and of the controls in them and in
/// the header.
pub(crate) const RADIUS_RAIL_PANEL: f32 = 13.;
pub(crate) const RADIUS_RAIL_CONTROL: f32 = 7.;
/// The widths of the Filter and sort panel and of the rail's menus.
pub(crate) const RAIL_FILTER_WIDTH: f32 = 304.;
pub(crate) const RAIL_MENU_WIDTH: f32 = 206.;
/// A line of the rail's menus, and a row of the filter's tree.
pub(crate) const RAIL_MENU_LINE: f32 = 34.;
pub(crate) const RAIL_TICK_ROW: f32 = 29.;
/// The room above and below the rule between a menu's lines.
pub(crate) const RAIL_MENU_RULE: f32 = 5.;
/// How high the heading of the New menu stands.
pub(crate) const RAIL_MENU_HEADING: f32 = 14.;
/// The menus' icons.
pub(crate) const RAIL_MENU_ICON: f32 = 16.;
/// How far each level of the filter's tree stands in from the one above.
pub(crate) const RAIL_TICK_INDENT: f32 = 18.;
/// The button before a workspace's box in the tree that shows or hides its
/// projects, as wide as it stands in from the edge of its row's box.
pub(crate) const RAIL_TICK_CHEVRON: f32 = 15.;
pub(crate) const RAIL_TICK_CHEVRON_HIGH: f32 = 26.;
/// The heading lines of the Filter and sort panel: its order's, and its
/// workspaces' and projects', which also holds Clear filters.
pub(crate) const RAIL_FILTER_LINE: f32 = 18.;
pub(crate) const RAIL_FILTER_LINE_TALL: f32 = 22.;
/// The room around the rule between the order and the workspaces.
pub(crate) const RAIL_FILTER_RULE_ABOVE: f32 = S12;
pub(crate) const RAIL_FILTER_RULE_BELOW: f32 = S10;
/// The room between the search field and the tree.
pub(crate) const RAIL_FILTER_TREE_ABOVE: f32 = 7.;
/// The room between the panels' heading lines and the next control.
pub(crate) const RAIL_FILTER_GAP: f32 = 9.;
/// The room between the tree and the rule over the panel's foot, and
/// between that rule and the buttons.
pub(crate) const RAIL_FILTER_FOOT_GAP: f32 = S10;
/// How many rows of the filter's tree show before it scrolls.
pub(crate) const RAIL_TICK_ROWS_SHOWN: f32 = 9.;
/// How far the rail's panels stand from the rail, and below the title bar.
pub(crate) const RAIL_PANEL_GAP: f32 = 3.;
/// How far the collapsed rail's menu stands from the rail.
pub(crate) const RAIL_PANEL_GAP_COLLAPSED: f32 = 5.;

// The Flows tab uses the usual spacing steps, RADIUS_CARD for a sign's
// tile and RADIUS_PANEL for a card.

/// A Flows section's heading, such as "Active for …" or "Available to …".
pub(crate) const FLOW_HEADING: TextStyle = TextStyle::new(14., SEMIBOLD).lh(20.);
/// A copy's title, and a kind group's or a choice's.
pub(crate) const FLOW_TITLE: TextStyle = TextStyle::new(13., MEDIUM).lh(18.);
/// The line under a title, a count, a package and a disclosure's facts.
pub(crate) const FLOW_SECONDARY: TextStyle = TextStyle::new(12., REGULAR).lh(17.);
/// When a copy runs, and a kind's name inside its group.
pub(crate) const FLOW_TRIGGER: TextStyle = TextStyle::new(12.5, REGULAR).lh(18.);
/// A chip's words.
pub(crate) const FLOW_CHIP: TextStyle = TextStyle::new(11.5, MEDIUM).lh(15.);
/// Where a flow runs, in its details, and what its computer can't do now.
pub(crate) const FLOW_THERE: TextStyle = TextStyle::new(12., REGULAR).lh(12. * LINE_HEIGHT);
/// The computer all flows of a group run on, under its purpose.
pub(crate) const FLOW_GROUP_PLACE: TextStyle = TextStyle::new(11., REGULAR).lh(11. * LINE_HEIGHT);
/// The column that says when a copy runs and how often.
pub(crate) const FLOW_WHEN_WIDTH: f32 = 252.;
/// A kind's name column inside its group.
pub(crate) const FLOW_KIND_NAME_WIDTH: f32 = 208.;
/// A disclosure fact's label column.
pub(crate) const FLOW_FACT_LABEL_WIDTH: f32 = 94.;
/// The square tile behind a copy's sign.
pub(crate) const FLOW_GLYPH_TILE: f32 = 30.;
/// A chip's room beside its words, and above and below them.
pub(crate) const FLOW_CHIP_PAD_X: f32 = 7.;
pub(crate) const FLOW_CHIP_PAD_Y: f32 = 3.;
/// A chip's corners.
pub(crate) const FLOW_CHIP_RADIUS: f32 = 5.;
/// The room between a row's sign, its words and its when column.
pub(crate) const FLOW_ITEM_GAP: f32 = 14.;
/// The room above and below a copy's row.
pub(crate) const FLOW_ITEM_PAD_Y: f32 = 11.;
/// The room above and below a kind's row inside its group.
pub(crate) const FLOW_KIND_PAD_Y: f32 = 9.;
/// How far a kind's row starts in from its card's edge, under its group's
/// title.
pub(crate) const FLOW_KIND_INSET: f32 = 46.;
/// How far a copy's disclosure starts in from its row's padding, under the
/// copy's title.
pub(crate) const FLOW_DISCLOSURE_INSET: f32 = 44.;
/// A copy's sign inside its tile.
pub(crate) const FLOW_GLYPH_ICON: f32 = 16.;
/// The arrow that opens or closes a section, a group or a copy.
pub(crate) const FLOW_CHEVRON: f32 = 15.;

/// Preferred track width for a two-handle range control; it can shrink in a split pane.
pub(crate) const RANGE_SLIDER_WIDTH: f32 = 220.;

/// The least height a stored PDF's preview takes in a review, its toolbar
/// included, and the height it keeps until the reader pane is measured.
pub(crate) const PDF_REVIEW_LEAST: f32 = 200.;
/// The most height a stored PDF's preview takes in a review, its toolbar
/// included, so the notes under it stay close in a tall pane.
pub(crate) const PDF_REVIEW_MOST: f32 = 440.;

/// Settings keeps the page list in a separate column only when the pane
/// is wide enough. These widths describe the pane, not the whole window.
pub(crate) const SETTINGS_LIST_WIDTH: f32 = 226.;
pub(crate) const SETTINGS_COLUMN_WIDTH: f32 = 1044.;
pub(crate) const SETTINGS_FOLD_WIDTH: f32 = 900.;
pub(crate) const SETTINGS_BAR_HEIGHT: f32 = 52.;
pub(crate) const SETTINGS_ROW_MIN: f32 = 46.;
pub(crate) const SETTINGS_DIALOG_WIDTH: f32 = 568.;
pub(crate) const SETTINGS_SCOPE_WIDTH: f32 = 350.;
pub(crate) const SETTINGS_PAGES_WIDTH: f32 = 255.;
/// The type size of a key's name on a setting's own page: a map's key in
/// code type, or the provider a Voice and Media request limit is for.
pub(crate) const SETTINGS_KEY: f32 = 13.;

/// The track of the labels in the Projects form for a new project in a workspace
/// that is already there: each label ("Start with", "GitHub App") stands in a
/// column this wide, gap included, and every value starts where it ends.
pub(crate) const PROJECTS_LABEL_TRACK: f32 = 94.;

// A settings card's parts beside its changed settings (`panes/settings/
// plan_parts.rs`), which take the sizes of a changed setting's row.

/// An answer's words on the card of an approval.
pub(crate) const ANSWER: TextStyle = TextStyle::new(13., SEMIBOLD).lh(18.);

/// The name over a card of rows.
pub(crate) const PLAN_TITLE: TextStyle = TextStyle::new(13., SEMIBOLD).lh(18.);
/// What a row says, in the type of a setting's new value.
pub(crate) const PLAN_SAYS: TextStyle = TextStyle::new(12.5, MEDIUM).lh(18.);
/// A file's whole path, in the type of a setting's path.
pub(crate) const PLAN_PATH: TextStyle = TextStyle::new(11.5, REGULAR).mono().lh(18.);
/// The room at each side of a row.
pub(crate) const PLAN_INSET: f32 = 14.;
/// The corners of a card of rows.
pub(crate) const PLAN_RADIUS: f32 = 10.;

/// A Before or After box needs this much room to sit beside the other one.
pub(crate) const SETTING_CHANGE_MIN_BOX: f32 = 120.;
/// The new value keeps its monospace face when it shows the file’s spelling.
pub(crate) const SETTING_CHANGE_CODE_AFTER: TextStyle = TextStyle::new(CODE.size, SEMIBOLD)
    .mono()
    .lh(CODE.line_height);

// Settings' Updates page.

/// A row's title on a Settings card: an update, a package.
pub(crate) const SETTINGS_ROW_TITLE: TextStyle = TextStyle::new(14., MEDIUM).lh(14. * LINE_HEIGHT);
/// A section's heading on the Updates page, including skipped software.
pub(crate) const UPDATES_SECTION: TextStyle = TextStyle::new(16., SEMIBOLD).lh(16. * LINE_HEIGHT);
/// Space between consecutive sections of the Updates page.
pub(crate) const UPDATES_SECTION_GAP: f32 = S24 + S4;
/// Versions, reasons and other secondary text on the Updates page.
pub(crate) const UPDATES_DETAIL_LINE: f32 = 12.5 * LINE_HEIGHT;
pub(crate) const UPDATES_DETAIL: TextStyle = TextStyle::new(12.5, REGULAR).lh(UPDATES_DETAIL_LINE);
/// A narrow card leaves room for the switch's ordinary answers to wrap once.
pub(crate) const AUTOMATIC_NOTE_NARROW: f32 = 420.;
/// A version card's Markdown and its quiet Markdown headings.
pub(crate) const UPDATES_NOTE_TEXT: TextStyle = TEXT;
pub(crate) const UPDATES_NOTE_HEADING: TextStyle = TITLE;
pub(crate) const UPDATES_NOTE_RADIUS: f32 = 9.;
/// The least height of each row on the Updates page's cards. Rows grow when
/// their words wrap.
pub(crate) const UPDATES_ROW: f32 = 40.;
/// Height of the status and restart cards, which keep their longer messages.
pub(crate) const UPDATES_STATUS_ROW: f32 = 74.;
pub(crate) const UPDATES_NARROW: f32 = 500.;
pub(crate) const UPDATES_CHEVRON: f32 = 14.;
pub(crate) const UPDATES_DIVIDER: f32 = 1.;
/// The room inside a card's edge before a row's words and either end of
/// the line between rows; with the edge, 18 points from the card's outside.
pub(crate) const UPDATES_ROW_START: f32 = 17.;
/// The room inside a card's edge after a row's button; with the edge, 19
/// points from the card's outside.
pub(crate) const UPDATES_ROW_END: f32 = 18.;

/// The question mark and the raised card with a setting's longer explanation.
pub(crate) const MORE_INFO_ICON: f32 = 14.;
pub(crate) const MORE_INFO_WIDTH: f32 = 340.;
pub(crate) const MORE_INFO_INSET: f32 = 14.;
pub(crate) const MORE_INFO_TEXT: TextStyle = QUESTION;

// A sign-in row's name, and the details beside it such as the account and date.
pub(crate) const SIGN_IN_ROW_TITLE: f32 = 14.;
pub(crate) const SIGN_IN_ROW_FACTS: f32 = 12.5;

// Budgets in Analytics, at its three window sizes: 980 by 640 (compact), 1280 by
// 800 and 1728 by 1080 (regular). The rail beside the pane takes 252 points of
// each.

/// The widest Budgets' list grows; wider panes centre it.
pub(crate) const BUDGETS_BODY: f32 = 1070.;
/// The width of Budgets' dialogs.
pub(crate) const BUDGETS_DIALOG: f32 = 544.;
/// A period's amount column in the regular layout, and in the compact one.
pub(crate) const BUDGETS_AMOUNT: f32 = 168.;
pub(crate) const BUDGETS_AMOUNT_COMPACT: f32 = 130.;
/// A row's action column in the regular layout, and in the compact one.
pub(crate) const BUDGETS_ACTION: f32 = 114.;
pub(crate) const BUDGETS_ACTION_COMPACT: f32 = 100.;
/// The narrowest pane that takes the regular layout: the 1140 point window
/// breakpoint less the rail.
pub(crate) const BUDGETS_REGULAR_MIN: f32 = 888.;
/// The narrowest pane the columns fit without wrapping: the pane of the
/// 980 point reference window. Below it a row's amounts and actions wrap
/// under its name.
pub(crate) const BUDGETS_COMPACT_MIN: f32 = 728.;

/// The narrowest Catalog content width that puts a connection's Rules and
/// history button beside its state and account, rather than beneath them.
pub(crate) const CATALOG_CONNECTION_ROW: f32 = 430.;

// The review of a Catalog install or update, at the same three window sizes. Below
// the narrow breakpoint the dialog tightens.

/// The review's width while it shows a review, or the computers a saved
/// choice is ready on.
pub(crate) const PACKAGE_DIALOG: f32 = 680.;
/// Its width while it checks, saves or stands in place of a review, and
/// for a skill reviewed alone.
pub(crate) const PACKAGE_DIALOG_COMPACT: f32 = 518.;
/// The narrowest window that takes the review's regular spacing.
pub(crate) const PACKAGE_NARROW: f32 = 1000.;
/// Fonso access in a plugin review. Four rows leave both the search and
/// the dialog buttons in reach at the smallest reference size.
pub(crate) const PACKAGE_PICK_ROW: f32 = 36.;
pub(crate) const PACKAGE_PICK_SEARCH: f32 = 34.;
pub(crate) const PACKAGE_PICK_ROWS: usize = 6;
pub(crate) const PACKAGE_PICK_NARROW_ROWS: usize = 4;
/// The package's mark beside its name, in the regular and the narrow
/// spacing, and the icon inside it.
pub(crate) const PACKAGE_LOGO: f32 = 44.;
pub(crate) const PACKAGE_LOGO_NARROW: f32 = 40.;
pub(crate) const PACKAGE_LOGO_ICON: f32 = 23.;
/// Where every value of a label-and-value row in the review starts, measured
/// from the card's text edge: a card's facts ("Address", "Sign-in before"),
/// a change's word ("Kept", "Removed") and the Fonso access line. It holds
/// the widest label the review shows, with its icon, at the body size, and
/// the room after it, so labels never wrap.
pub(crate) const REVIEW_VALUE_COLUMN: f32 = 136.;
/// How far every card of the review keeps its words from its left and
/// right edges.
pub(crate) const REVIEW_CARD_INSET: f32 = S12;
/// A Fonso under an update's Used by, and the line it stands on.
pub(crate) const USED_BY_AVATAR: f32 = 22.;
pub(crate) const USED_BY_ROW: f32 = 30.;
/// The least height of the line that stands in place of a review.
pub(crate) const PACKAGE_POINT: f32 = 66.;
/// The icons of a card's facts and rows, of the line in place of a review,
/// of the line under the package's name, and of a computer's status.
pub(crate) const PACKAGE_ICON: f32 = 15.;
pub(crate) const PACKAGE_POINT_ICON: f32 = 18.;
pub(crate) const PACKAGE_META_ICON: f32 = 13.;
pub(crate) const PACKAGE_STATUS_ICON: f32 = 14.;

/// An Alfonso's details as a window with pages: its name and its purpose over
/// the list of pages, the title of the shown page, a page in the list, the
/// shown one there, and the title of a row on a card.
pub(crate) const DETAILS_NAME: TextStyle = TextStyle::new(24., SEMIBOLD).lh(30.);
pub(crate) const DETAILS_PURPOSE: TextStyle = TextStyle::new(13., REGULAR).lh(20.);
pub(crate) const DETAILS_PAGE: TextStyle = TextStyle::new(18., SEMIBOLD).lh(24.);
pub(crate) const DETAILS_LISTED: TextStyle = TextStyle::new(13.5, REGULAR).lh(20.);
pub(crate) const DETAILS_SHOWN: TextStyle = TextStyle::new(13.5, MEDIUM).lh(20.);
pub(crate) const DETAILS_ROW: TextStyle = TextStyle::new(13.5, MEDIUM).lh(20.);
/// The room above and below a row on a card, and between its picture and its
/// words; and the room above and below what fills a card by itself.
pub(crate) const DETAILS_ROW_PAD: f32 = 13.;
pub(crate) const DETAILS_ROW_GAP: f32 = 14.;
pub(crate) const DETAILS_CARD_PAD: f32 = 14.;
/// The height of a row of the details' list of abilities while it is closed:
/// its picture with the room of every row around it. It has the same with one
/// line under its name, with none, and with any of the lines that take turns
/// there, so nothing moves when a switch or an answer changes them.
pub(crate) const DETAILS_LIST_ROW: f32 = 62.;
/// The room a switch takes at a row's end, whatever the system's own is wide.
pub(crate) const DETAILS_SWITCH: f32 = 44.;
/// The column at the left in a narrow window, and the room beside a picture
/// in it.
pub(crate) const DETAILS_NARROW: f32 = 60.;
/// The room under the last row of a page that scrolls.
pub(crate) const DETAILS_PAGE_END: f32 = 20.;

// The compact dialog fits inside the regular one, and both inside the
// smallest reference window less its margins; the narrow breakpoint falls
// between the two smaller reference windows.
const _: () = {
    assert!(PACKAGE_DIALOG_COMPACT < PACKAGE_DIALOG);
    assert!(PACKAGE_DIALOG + 2. * S24 < 980.);
    assert!(PACKAGE_NARROW > 980. && PACKAGE_NARROW < 1280.);
    assert!(PACKAGE_LOGO_NARROW < PACKAGE_LOGO);
};
