//! The panels the rail's header opens beside the rail: Filter and sort,
//! which changes the window's rail list ([`filter`]), the New menu, and the
//! collapsed rail's one menu, which offers both. A window holds at most one
//! of them, and opening one puts it in place of any other.
//!
//! Each opens inside the window, beside the rail and above the body, and
//! holds the keyboard until it closes: the rest of the window is inert, a
//! press outside closes it without reaching what lies under it, and the
//! window's own keys wait. Escape closes it too. However it closes, the
//! keyboard goes back to the control that opened it. A native page view
//! under it is hidden while it is open (`panes::document::native_page`).

use alfonso_core::panes::rail::Choice;
use rune::{
    Align, Color, Cx, El, Icon, Key, KeyEvent, Mods, Side, TextEdit, Tx, col, el, row, text,
};

use crate::chat::quick::{ACTIONS, MORE};
use crate::icons;
use crate::shell::{RAIL, RAIL_OPEN, TITLE_BAR};
use crate::shown::Shown;
use crate::source::quick_sessions::Sort;
use crate::source::quick_sessions::area::{self, visit::At};
use crate::source::quick_sessions::deletes::Asked;
use crate::source::quick_sessions::readiness::entry_ready;
use crate::state::{App, InWindow, Which};
use crate::ui::icon;
use crate::ui::scale::{
    CAPTION, RADIUS_CONTROL, RADIUS_RAIL_CONTROL, RADIUS_RAIL_PANEL, RAIL_INSET, RAIL_MENU_HEADING,
    RAIL_MENU_ICON, RAIL_MENU_LINE, RAIL_MENU_RULE, RAIL_MENU_TEXT, RAIL_MENU_WIDTH,
    RAIL_PANEL_GAP, RAIL_PANEL_GAP_COLLAPSED, S6, S10,
};

pub(crate) mod filter;

/// The open rail's Filter and sort button.
pub(crate) const FILTER_BUTTON: &str = "rail-filter";
/// The open rail's New button.
pub(crate) const NEW_BUTTON: &str = "rail-new";
/// The collapsed rail's one button, which opens its list menu.
pub(crate) const LISTS_BUTTON: &str = "rail-lists";
/// The open panel, whichever it is.
pub(crate) const PANEL: &str = "rail-panel";
/// The first line of the New menu and of the collapsed rail's menu.
pub(crate) const FIRST_LINE: &str = "rail-menu-0";

/// What the New menu and the collapsed rail's menu call themselves.
const NEW_MENU: &str = "New";
const LISTS_MENU: &str = "Fonsos";
/// What the Sessions list's sort button and its menu are called.
pub(crate) const SORT_WORDS: &str = "Sort sessions by";
/// The New menu's line that starts a quick session.
pub(crate) const QUICK_WORDS: &str = "Quick session\u{2026}";

/// A window's rail panel: the one open, if any, and the filter's search
/// words. The words live here, outside the open panel, so the search
/// field's edit handler always has them to change, even while the panel
/// is closing.
#[derive(Default)]
pub(crate) struct Window {
    open: Option<Open>,
    pub(super) search: TextEdit,
    /// A picture of an open panel gives it the keyboard once it is laid
    /// out, as the press that opens it would.
    scene_focus: bool,
    /// A rendered scene can show the filter button holding the keyboard
    /// without opening its panel.
    pub(super) scene_focus_filter: bool,
}

/// An open panel and the control that opened it, which the keyboard goes
/// back to when it closes.
pub(crate) struct Open {
    kind: Kind,
    opener: &'static str,
}

pub(crate) enum Kind {
    /// Filter and sort, with the changes not yet applied.
    Filter(Box<filter::Draft>),
    /// The New menu: Alfonso, a quick session where the window offers
    /// one, Project and Workspace.
    New,
    /// The collapsed rail's menu: Filter and sort, and New.
    Lists,
    /// The Sessions list's sort menu: Most recent and Folder.
    Sort,
    /// A quick session's actions, under their button in its chat's header:
    /// Delete session…, for that very session in that very visit.
    Actions(Box<Asked>),
}

impl Window {
    pub(crate) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub(crate) fn searches(&self) -> bool {
        self.draft().is_some()
    }

    /// Closes the panel without giving the keyboard anywhere, as leaving
    /// the page does.
    pub(crate) fn close(&mut self) {
        self.open = None;
    }

    pub(super) fn draft(&self) -> Option<&filter::Draft> {
        match &self.open {
            Some(Open {
                kind: Kind::Filter(draft),
                ..
            }) => Some(draft),
            _ => None,
        }
    }

    pub(super) fn draft_mut(&mut self) -> Option<&mut filter::Draft> {
        match &mut self.open {
            Some(Open {
                kind: Kind::Filter(draft),
                ..
            }) => Some(draft),
            _ => None,
        }
    }

    /// Whether the panel open is the one `opener` opened, for the button's
    /// pressed look and its spoken state.
    pub(crate) fn opened_by(&self, opener: &str) -> bool {
        self.open.as_ref().is_some_and(|open| open.opener == opener)
    }

    /// Whether Filter and sort is open.
    pub(crate) fn filtering(&self) -> bool {
        self.draft().is_some()
    }

    /// What is typed in the filter's search.
    #[cfg(test)]
    pub(crate) fn search_words(&self) -> &str {
        &self.search.text
    }

    /// The visit and panes the quick session's actions open now were opened
    /// from; none while they aren't open.
    pub(crate) fn actions_at(&self) -> Option<At> {
        match &self.open {
            Some(Open {
                kind: Kind::Actions(asked),
                ..
            }) => asked.visit_at(),
            _ => None,
        }
    }

    /// Whether the New menu is open.
    pub(crate) fn new_open(&self) -> bool {
        matches!(
            &self.open,
            Some(Open {
                kind: Kind::New,
                ..
            })
        )
    }
}

/// Whether a rail panel holds the keyboard in window `which`, so the
/// window's own keys wait: words typed in the filter's search never reach
/// a shortcut.
pub(crate) fn holds_keys(s: &App, which: impl Which) -> bool {
    s.windows.get(which).rail_panel.is_open()
}

/// Whether some window has Filter and sort open, whose tree names the
/// workspaces and projects the Projects registry lists.
pub(crate) fn wants_registry(s: &App) -> bool {
    s.windows
        .ids()
        .into_iter()
        .any(|window| s.windows.get(window).rail_panel.filtering())
}

/// Puts `kind` open in the window `tx` runs in, in place of any other
/// rail panel, unless a dialog holds the window.
fn show(s: &mut App, kind: Kind, opener: &'static str, tx: &mut Tx) -> bool {
    let window = &mut s.windows.get_mut(tx.window_key());
    if window.dialog.is_some() {
        return false;
    }
    window.rail_panel.open = Some(Open { kind, opener });
    tx.instant();
    true
}

/// Opens Filter and sort from `opener`, or closes it, dropping its changes,
/// when it is open already. It opens on the window's list as applied, with
/// the keyboard in its search, which starts empty.
pub(crate) fn toggle_filter(s: &mut App, opener: &'static str, tx: &mut Tx) {
    if s.windows.get(tx.window_key()).rail_panel.filtering() {
        close(s, tx);
        return;
    }
    let draft = filter::Draft::new(s, tx.window_key());
    if show(s, Kind::Filter(Box::new(draft)), opener, tx) {
        s.windows.get_mut(tx.window_key()).rail_panel.search = TextEdit::new("");
        crate::ui::focus_when_shown(tx, filter::SEARCH);
    }
}

/// Opens the New menu from `opener`, or closes it when it is open already,
/// with its first line highlighted.
pub(crate) fn toggle_new(s: &mut App, opener: &'static str, tx: &mut Tx) {
    if s.windows.get(tx.window_key()).rail_panel.new_open() {
        close(s, tx);
        return;
    }
    if show(s, Kind::New, opener, tx) {
        crate::ui::focus_when_shown(tx, FIRST_LINE);
    }
}

/// Opens the collapsed rail's menu, or closes it when it is open already,
/// with its first line highlighted.
pub(crate) fn toggle_lists(s: &mut App, tx: &mut Tx) {
    if s.windows
        .get(tx.window_key())
        .rail_panel
        .opened_by(LISTS_BUTTON)
    {
        close(s, tx);
        return;
    }
    if show(s, Kind::Lists, LISTS_BUTTON, tx) {
        crate::ui::focus_when_shown(tx, FIRST_LINE);
    }
}

/// Opens the Sessions list's sort menu from `opener`, or closes it when it
/// is open already, with the order the window shows highlighted. Closing
/// it without picking leaves the order as it was.
pub(crate) fn toggle_sort(s: &mut App, opener: &'static str, tx: &mut Tx) {
    let window = s.windows.get(tx.window_key());
    if matches!(
        &window.rail_panel.open,
        Some(Open {
            kind: Kind::Sort,
            ..
        })
    ) {
        close(s, tx);
        return;
    }
    let at = sort_line(Shown::peek(&window.quick_sessions).sort);
    if show(s, Kind::Sort, opener, tx) {
        crate::ui::focus_when_shown(tx, line_key(at));
    }
}

/// Opens the actions of the session `asked` names under their button in its
/// chat's header, or closes them when they are open already. Nothing opens
/// once the window's visit or its panes are no longer those `asked` is of.
pub(crate) fn toggle_actions(s: &mut App, asked: &Asked, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    if s.windows.get(which).rail_panel.opened_by(MORE) {
        close(s, tx);
        return;
    }
    if area::visit(s, which).is_none_or(|visit| Some(visit.at()) != asked.visit_at()) {
        return;
    }
    if show(s, Kind::Actions(Box::new(asked.clone())), MORE, tx)
        && let Some(first) = line_keys(s, which).into_iter().next()
    {
        crate::ui::focus_when_shown(tx, first);
    }
}

/// The sort menu's line for `sort`.
fn sort_line(sort: Sort) -> usize {
    match sort {
        Sort::MostRecent => 0,
        Sort::Folder => 1,
    }
}

/// Puts the Sessions list of the window the menu was open in in `sort`
/// order, closing the menu. The rows and the selection stay as they are;
/// only the order they are drawn in changes.
fn pick_sort(s: &mut App, sort: Sort, tx: &mut Tx) {
    pick(s, tx, |s, tx| {
        let window = s.windows.get_mut(tx.window_key());
        if Shown::peek(&window.quick_sessions).sort != sort {
            window.quick_sessions.sort = sort;
        }
        crate::ui::focus(tx, FILTER_BUTTON);
    });
}

/// Closes the panel open in the window `tx` runs in, dropping what Filter
/// and sort changed, and gives the keyboard back to the control that
/// opened it.
pub(crate) fn close(s: &mut App, tx: &mut Tx) {
    let Some(open) = s.windows.get_mut(tx.window_key()).rail_panel.open.take() else {
        return;
    };
    tx.instant();
    crate::ui::focus(tx, open.opener);
}

/// Closes the menu and runs `then`, which moves the keyboard on itself.
fn pick(s: &mut App, tx: &mut Tx, then: impl FnOnce(&mut App, &mut Tx)) {
    if s.windows
        .get_mut(tx.window_key())
        .rail_panel
        .open
        .take()
        .is_none()
    {
        return;
    }
    tx.instant();
    then(s, tx);
}

/// The panel's keys before its controls take them: Escape closes it, and
/// in a menu the arrows move between its lines, Home and End to its ends.
fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    if ev.key == Key::Escape {
        close(s, tx);
        return true;
    }
    let lines = line_keys(s, tx.window_key());
    let Some(last) = lines.len().checked_sub(1) else {
        return false;
    };
    let at = tx
        .focused()
        .and_then(|key| lines.iter().position(|line| line == key));
    let to = match (&ev.key, at) {
        (Key::Down, Some(at)) => (at + 1) % lines.len(),
        (Key::Up, Some(at)) => (at + last) % lines.len(),
        (Key::Down | Key::Home, None) | (Key::Home, _) => 0,
        (Key::Up | Key::End, None) | (Key::End, _) => last,
        _ => return false,
    };
    crate::ui::focus(tx, lines[to].clone());
    true
}

/// The keys of the lines of the menu open in window `which`, top to bottom,
/// as the menu draws them now; none while no menu is open. The New menu
/// holds Alfonso, Project and Workspace, and a quick session after Alfonso
/// where the window's New entry is ready.
fn line_keys(s: &App, which: impl Which) -> Vec<String> {
    let count = match &s.windows.get(which).rail_panel.open {
        Some(Open {
            kind: Kind::New, ..
        }) => {
            let mut keys: Vec<String> = (0..NEW_LINES).map(line_key).collect();
            if entry_ready(s) {
                keys.insert(1, QUICK_LINE.to_owned());
            }
            return keys;
        }
        Some(Open {
            kind: Kind::Lists, ..
        }) => LISTS_LINES,
        Some(Open {
            kind: Kind::Sort, ..
        }) => SORT_LINES,
        Some(Open {
            kind: Kind::Actions(asked),
            ..
        }) => {
            let rename = can_pick_rename(s, asked);
            return rename
                .then(|| RENAME_LINE.to_owned())
                .into_iter()
                .chain(
                    crate::source::quick_sessions::rename::review_reset(s, which, asked)
                        .map(|draft| draft.reset_key()),
                )
                .chain([FIRST_LINE.to_owned()])
                .collect();
        }
        _ => 0,
    };
    (0..count).map(line_key).collect()
}

/// How many lines the New menu always holds, and the collapsed rail's menu
/// and the sort menu hold.
const NEW_LINES: usize = 3;
const LISTS_LINES: usize = 2;
const SORT_LINES: usize = 2;
/// A separate key keeps a press on Rename from becoming Delete if the
/// computer stops offering Rename while the pointer is down.
const RENAME_LINE: &str = "rail-menu-rename-session";
const RESET_NAME_LINE: &str = "rail-menu-reset-session-name";
/// The start of a menu line's key; its place among the lines its menu
/// always holds follows.
const LINE_KEY: &str = "rail-menu-";
/// The key of the New menu's quick session line. It comes and goes with
/// readiness, so it has a key of its own: a pointer held on a line, or the
/// keyboard on it, never finds another line under that key once it goes.
pub(crate) const QUICK_LINE: &str = "rail-menu-quick";

fn line_key(at: usize) -> String {
    format!("{LINE_KEY}{at}")
}

/// A picture of Filter and sort open over the scene's window, as the
/// rail's button leaves it, with the keyboard in its search.
pub(crate) fn scene_filter(s: &mut App) {
    let draft = filter::Draft::new(s, crate::state::SCENE);
    scene_open(s, Kind::Filter(Box::new(draft)), FILTER_BUTTON);
}

/// A picture of Filter and sort part way through a change: `choices`
/// ticked but not applied, and the projects shown of each workspace they
/// choose part of.
pub(crate) fn scene_filter_drafting(s: &mut App, choices: Vec<Choice>) {
    let draft = filter::Draft::new(s, crate::state::SCENE).drafting(s, choices);
    scene_open(s, Kind::Filter(Box::new(draft)), FILTER_BUTTON);
}

/// A picture of the New menu open from the open rail's New, its first
/// line holding the keyboard.
pub(crate) fn scene_new(s: &mut App) {
    scene_open(s, Kind::New, NEW_BUTTON);
}

/// A picture of the collapsed rail's menu open from its one button, its
/// first line holding the keyboard.
pub(crate) fn scene_lists(s: &mut App) {
    scene_open(s, Kind::Lists, LISTS_BUTTON);
}

/// Opens `kind` over the scene's window as a press on `opener` would, the
/// keyboard going where that press puts it once the panel is laid out.
fn scene_open(s: &mut App, kind: Kind, opener: &'static str) {
    let window = s.windows.get_mut(crate::state::SCENE);
    window.rail_panel.open = Some(Open { kind, opener });
    window.rail_panel.scene_focus = true;
}

/// Draws the window's open panel over its body, beside the rail and just
/// under the title bar, at most as tall as the window leaves it.
pub(crate) fn draw(s: &InWindow, cx: &Cx<App>, layer: &mut Vec<El>) {
    let held = &*s.window().rail_panel;
    let Some(open) = &held.open else {
        return;
    };
    // A dialog that opened meanwhile stands over the window; the panel
    // shows again when it closes.
    if s.window().dialog.is_some() {
        return;
    }
    let rail_open = *s.window().rail_open;
    let left = if rail_open {
        RAIL_OPEN + RAIL_PANEL_GAP
    } else {
        RAIL + RAIL_PANEL_GAP_COLLAPSED
    };
    let top = TITLE_BAR + RAIL_PANEL_GAP;
    let room = (cx.window_size().1 - top - RAIL_PANEL_GAP).max(0.);
    let (panel, focus) = match &open.kind {
        Kind::Filter(draft) => (filter::draw(s, draft, room), filter::SEARCH),
        Kind::New => (new_menu(s), FIRST_LINE),
        Kind::Lists => (lists_menu(s), FIRST_LINE),
        Kind::Sort => (sort_menu(s), FIRST_LINE),
        Kind::Actions(asked) => (actions_menu(s, asked), FIRST_LINE),
    };
    // A session's actions hang under the button in its chat's header that
    // opened them, and show only while that button does; the others stand
    // beside the rail.
    let panel = match &open.kind {
        Kind::Actions(_) => {
            if cx.layout(MORE).is_none() {
                return;
            }
            panel.anchored_fit(MORE, Side::Bottom, Align::End, ACTIONS_BELOW)
        }
        _ => panel.absolute(left, top),
    };
    let mut panel = panel
        .key(PANEL)
        .max_h(room)
        .instant_changes()
        .on_key(key)
        // A press outside closes the panel, and is not passed on to what
        // lies under it. The keyboard stays inside while it is open.
        .modal_tx(true, |s: &mut App, tx: &mut Tx| close(s, tx));
    if held.scene_focus {
        panel = panel.on_layout_tx(move |s: &mut App, _, tx| {
            let held = &mut s.windows.get_mut(tx.window_key()).rail_panel;
            if held.scene_focus {
                held.scene_focus = false;
                tx.focus(focus, false);
            }
        });
    }
    layer.push(crate::ui::floating(panel, &s.palette, RADIUS_RAIL_PANEL));
}

/// One line of the rail's menus, keyed `key`: an icon and its words,
/// highlighted while it holds the keyboard or the pointer is over it.
fn menu_line(
    s: &InWindow,
    key: String,
    glyph: &'static Icon,
    words: &'static str,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    line(s, key, glyph, words, None, press)
}

/// A line of a menu like [`menu_line`], which `chosen`, when given, makes a
/// choice of several: it says whether the line is the one chosen, and the
/// chosen one shows a tick at its end.
fn line(
    s: &InWindow,
    key: String,
    glyph: &'static Icon,
    words: &'static str,
    chosen: Option<bool>,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let p = &s.palette;
    let visual = row()
        .w_full()
        .h(RAIL_MENU_LINE)
        .pl(RAIL_INSET)
        .gap(S10)
        .center_y()
        .radius(RADIUS_RAIL_CONTROL)
        .hover_fill(p.sheet_2)
        .focus_highlight(p.sheet_2)
        .child(icon(glyph, RAIL_MENU_ICON, p.ink_2).a11y_hidden())
        .child(
            text(words)
                .font(RAIL_MENU_TEXT)
                .color(p.ink)
                .truncate()
                .min_w(0.)
                .shrink()
                .a11y_hidden(),
        );
    let item = rune_kit::headless::MenuItem::new(key.as_str(), words);
    let (visual, item) = match chosen {
        Some(chosen) => (
            visual
                .pr(RAIL_INSET)
                .child(el().grow(1.).min_w(0.))
                .children(
                    chosen.then(|| icon(&icons::CHECK, RAIL_MENU_ICON, p.ink_2).a11y_hidden()),
                ),
            item.radio(chosen),
        ),
        None => (visual, item),
    };
    item.visual(visual)
        .build_menu_item(key, false)
        .preserve_focus_on_press(true)
        .on_press(press)
        .cursor(rune::Cursor::Default)
}

/// The frame of a menu: its lines one under another, the arrows moving
/// between them.
fn menu_frame(label: &'static str) -> El {
    col()
        .role("menu")
        .label(label)
        .w(RAIL_MENU_WIDTH)
        .padding(S6)
        .focus_group()
}

/// The New menu: a heading, Alfonso and, where the window offers one, a
/// quick session, then Project and Workspace. Each opens the app's own way
/// to make one, as the command list and the Projects place do, and sends
/// nothing itself.
fn new_menu(s: &InWindow) -> El {
    let p = &s.palette;
    let quick = entry_ready(s);
    let heading = row()
        .h(RAIL_MENU_HEADING)
        .my(S6)
        .pl(RAIL_INSET)
        .child(text("NEW").font(CAPTION).color(p.ink_3).a11y_hidden());
    let rule = el()
        .w_full()
        .h(1.)
        .my(RAIL_MENU_RULE)
        .fill(p.rule)
        .a11y_hidden();
    // The lines stand in a column keyed by which lines there are. When the
    // quick session line comes or goes, every line is a new element, so a
    // press held on one ends with no choice instead of landing on the line
    // that moved under the pointer.
    let lines = col()
        .key(if quick {
            "rail-new-lines-quick"
        } else {
            "rail-new-lines"
        })
        .w_full()
        .child(heading)
        .child(menu_line(
            s,
            line_key(0),
            &icons::USER_ROUND_PLUS,
            "Fonso\u{2026}",
            |s, tx| {
                pick(s, tx, |s, tx| {
                    crate::panes::commands::new_alfonso::begin(s, "", tx)
                })
            },
        ))
        .children(quick.then(|| {
            menu_line(
                s,
                QUICK_LINE.to_owned(),
                crate::rail::quick_area::new_icon(),
                QUICK_WORDS,
                |s, tx| pick(s, tx, crate::rail::quick_area::start),
            )
        }))
        .child(rule)
        .child(menu_line(
            s,
            line_key(1),
            &icons::FOLDER_PLUS,
            "Project\u{2026}",
            |s, tx| {
                pick(s, tx, |s, tx| {
                    crate::panes::projects::add_project(s, None, tx)
                })
            },
        ))
        .child(menu_line(
            s,
            line_key(2),
            &icons::LAYOUT_GRID,
            "Workspace\u{2026}",
            |s, tx| {
                pick(s, tx, |s, tx| {
                    crate::panes::projects::add_workspace(s, None, tx)
                })
            },
        ));
    menu_frame(NEW_MENU).child(lines)
}

/// The Sessions list's sort menu: a heading, then Most recent and Folder,
/// the window's order ticked. Picking one puts the list in that order and
/// closes the menu.
fn sort_menu(s: &InWindow) -> El {
    let p = &s.palette;
    let sort = s.window().quick_sessions.sort;
    let heading = row().h(RAIL_MENU_HEADING).my(S6).pl(RAIL_INSET).child(
        text("SORT SESSIONS BY")
            .font(CAPTION)
            .color(p.ink_3)
            .a11y_hidden(),
    );
    menu_frame(SORT_WORDS)
        .child(heading)
        .child(line(
            s,
            line_key(sort_line(Sort::MostRecent)),
            &icons::CLOCK,
            "Most recent",
            Some(sort == Sort::MostRecent),
            |s, tx| pick_sort(s, Sort::MostRecent, tx),
        ))
        .child(line(
            s,
            line_key(sort_line(Sort::Folder)),
            &icons::FOLDER,
            "Folder",
            Some(sort == Sort::Folder),
            |s, tx| pick_sort(s, Sort::Folder, tx),
        ))
}

/// A quick session's actions: Delete session…, in the colour of what can't
/// be undone. It opens the sheet that asks; the menu itself sends nothing.
/// The keyboard goes back to the actions' button first, so it is there again
/// once the sheet closes.
fn actions_menu(s: &InWindow, asked: &Asked) -> El {
    use super::quick_delete::{DELETE_WORDS, delete_icon, open};
    use super::session_name::{AUTOMATIC, WORDS, start};
    use crate::source::quick_sessions::rename;
    let p = &s.palette;
    let renaming = rename::offers(s, &asked.shown.row);
    let reset = renaming && rename::personally_named(s, &asked.shown.row);
    let words = [
        Some(DELETE_WORDS),
        renaming.then_some(WORDS),
        reset.then_some(AUTOMATIC),
    ]
    .into_iter()
    .flatten()
    .map(|words| {
        rune::text::measure(words, &[], RAIL_MENU_TEXT, None)
            .0
            .ceil()
    })
    .fold(0., f32::max);
    let room = 2. * (ACTIONS_PADDING + ACTIONS_LINE_X) + RAIL_MENU_ICON + ACTIONS_GAP;
    let visual = row()
        .w_full()
        .h(ACTIONS_LINE)
        .px(ACTIONS_LINE_X)
        .gap(ACTIONS_GAP)
        .center_y()
        .radius(RADIUS_CONTROL)
        .hover_fill(p.sheet_2)
        .focus_highlight(p.sheet_2)
        .child(icon(delete_icon(), RAIL_MENU_ICON, p.danger).a11y_hidden())
        .child(
            text(DELETE_WORDS)
                .font(RAIL_MENU_TEXT)
                .color(p.danger)
                .nowrap()
                .a11y_hidden(),
        );
    let reviewed = rename::review_reset(s, s.id(), asked);
    let name_item = |key: String, words: &'static str, glyph, is_reset: bool| {
        let asked = asked.clone();
        let review = reviewed.clone();
        let enabled = if is_reset {
            review.is_some()
        } else {
            can_pick_rename(s, &asked)
        };
        let visual = row()
            .w_full()
            .h(ACTIONS_LINE)
            .px(ACTIONS_LINE_X)
            .gap(ACTIONS_GAP)
            .center_y()
            .radius(RADIUS_CONTROL)
            .hover_fill(p.sheet_2)
            .focus_highlight(p.sheet_2)
            .child(icon(glyph, RAIL_MENU_ICON, p.ink_2).a11y_hidden())
            .child(
                text(words)
                    .font(RAIL_MENU_TEXT)
                    .color(p.ink)
                    .nowrap()
                    .a11y_hidden(),
            );
        let item = rune_kit::headless::MenuItem::new(&key, words)
            .visual(visual)
            .build_menu_item(key, !enabled)
            .preserve_focus_on_press(true);
        if enabled {
            item.on_press(move |s: &mut App, tx: &mut Tx| {
                pick(s, tx, |s, tx| {
                    crate::ui::focus(tx, MORE);
                    if is_reset {
                        if let Some(review) = &review {
                            rename::reset(s, review, tx);
                        }
                    } else {
                        start(s, &asked, tx);
                    }
                });
            })
        } else {
            item.opacity(0.55)
                .help("This session’s name can’t be changed right now.")
        }
    };
    let rename_line =
        renaming.then(|| name_item(RENAME_LINE.to_owned(), WORDS, &icons::PENCIL, false));
    let auto_line = reset.then(|| {
        let key = reviewed
            .as_ref()
            .map_or_else(|| RESET_NAME_LINE.to_owned(), |draft| draft.reset_key());
        name_item(key, AUTOMATIC, &icons::UNDO_2, true)
    });
    let asked = asked.clone();
    col()
        .role("menu")
        .label(ACTIONS)
        .w(ACTIONS_WIDTH.max(words + room))
        .padding(ACTIONS_PADDING)
        .focus_group()
        .children(rename_line)
        .children(auto_line)
        .child(
            rune_kit::headless::MenuItem::new(FIRST_LINE, DELETE_WORDS)
                .visual(visual)
                .build_menu_item(FIRST_LINE.to_owned(), false)
                .preserve_focus_on_press(true)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    pick(s, tx, |s, tx| {
                        crate::ui::focus(tx, MORE);
                        open(s, &asked, tx);
                    });
                })
                .cursor(rune::Cursor::Default),
        )
}

fn can_pick_rename(s: &App, asked: &Asked) -> bool {
    crate::source::quick_sessions::rename::offers(s, &asked.shown.row)
        && !crate::source::quick_sessions::rename::saving(s, &asked.shown.row)
        && crate::source::quick_sessions::deletes::blocked(s, &asked.shown.row).is_none()
}

/// The measures of a quick session's actions: the menu's width, which its words
/// fit, and its line.
const ACTIONS_WIDTH: f32 = 151.;
const ACTIONS_PADDING: f32 = 5.;
const ACTIONS_LINE: f32 = 31.;
const ACTIONS_LINE_X: f32 = 10.;
const ACTIONS_GAP: f32 = 7.;
/// How far under its button the menu hangs, as the chat's detail panel does.
const ACTIONS_BELOW: f32 = 4.;

/// The collapsed rail's menu: Filter and sort, and New, each opening its
/// panel in this one's place. The keyboard still goes back to the
/// collapsed rail's button when that panel closes.
fn lists_menu(s: &InWindow) -> El {
    menu_frame(LISTS_MENU)
        .child(menu_line(
            s,
            line_key(0),
            &icons::SLIDERS_HORIZONTAL,
            "Filter and sort\u{2026}",
            |s, tx| {
                s.windows.get_mut(tx.window_key()).rail_panel.open = None;
                toggle_filter(s, LISTS_BUTTON, tx);
            },
        ))
        .child(menu_line(
            s,
            line_key(1),
            &icons::PLUS,
            "New\u{2026}",
            |s, tx| {
                s.windows.get_mut(tx.window_key()).rail_panel.open = None;
                toggle_new(s, LISTS_BUTTON, tx);
            },
        ))
}

/// The fill of a header button while the panel it opened is open, as a
/// pressed button stands.
pub(crate) fn pressed_fill(s: &App, which: impl Which, opener: &str) -> Color {
    if s.windows.get(which).rail_panel.opened_by(opener) {
        s.palette.rail_pressed()
    } else {
        Color::TRANSPARENT
    }
}
