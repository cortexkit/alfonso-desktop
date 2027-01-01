//! A short menu over the window. Rune anchors it to a control or the pointer,
//! keeps the rest of the window inert and gives focus back when it closes.

use alfonso_core::menus::{RailGroup, Row, WindowRailAction};
use rune::{El, HasPopup, Mods, Tx};
use rune_kit::{Menu, MenuItem, Placement};

use crate::state::{App, Which};
pub(crate) mod programs;
use crate::ui::scale::{CONTROL_LARGE, META, S2, S4, S6, S8, S12, S16};

const KEY: &str = "alfonso";
pub(crate) const SURFACE: &str = "alfonso-menu";

/// A command a pane can offer in a menu.
pub struct Item {
    /// The words shown and spoken for the command.
    pub label: String,
    /// What the label shortens, in full: spoken in its place, and its help.
    pub whole: Option<String>,
    /// Whether the command is drawn in the danger colour.
    pub destructive: bool,
    /// Whether the item can be reached by the arrow keys or picked.
    pub disabled: bool,
    /// Acts on the press that picked this command, not the one that opened it.
    pub pick: Pick,
}

impl Item {
    pub fn action(
        label: impl Into<String>,
        pick: impl FnOnce(&mut App, &mut Tx) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            whole: None,
            destructive: false,
            disabled: false,
            pick: Box::new(pick),
        }
    }

    /// The command with `whole` as its name in full, where the label is a
    /// shorter one.
    pub fn named(mut self, whole: String) -> Self {
        self.whole = (whole != self.label).then_some(whole);
        self
    }

    pub fn copy(label: &'static str, text: String) -> Self {
        Self::action(label, move |s, tx| {
            crate::panes::document::copy_text(s, text, tx)
        })
    }
}

/// A command's action, using the press that selected it.
pub type Pick = Box<dyn FnOnce(&mut App, &mut Tx)>;

/// The window's one open menu, including where it was opened.
pub struct Opened {
    anchor: Option<String>,
    point: Option<[f32; 2]>,
    placement: Placement,
    /// Some menus give focus back to the pane rather than the anchor.
    return_to: Option<String>,
    label: &'static str,
    items: Vec<Item>,
    separators: Vec<usize>,
    notes: Vec<(usize, String)>,
    icons: Vec<(usize, &'static rune::Icon)>,
    ends: Vec<(usize, String)>,
    chooser_width: Option<(f32, f32)>,
    warnings: Vec<usize>,
    /// Rows that can be reached but not picked, each with why in `ends`.
    refused: Vec<usize>,
    /// A line under a row's words, such as what a kind of project is for.
    descriptions: Vec<(usize, String)>,
    back: Option<Pick>,
    pub(crate) rail_rows: Option<(String, Vec<Row<WindowRailAction>>, Option<RailGroup>)>,
    pub(crate) session_row: Option<crate::rail::sessions::menu::Commands>,
    /// The page, and the pane or group on it, the menu's rows act on. An
    /// edit from any window that takes either away closes the menu.
    pub(crate) bound: Option<(String, Option<u64>)>,
    /// The panes of a quick session the menu's rows act on, as they stood
    /// when it opened. Other panes in their place close the menu.
    pub(crate) quick: Option<crate::source::quick_sessions::area::visit::At>,
    /// For a list of mutually exclusive choices, the checked row (not the highlight).
    checked: Option<usize>,
    highlight_first: bool,
    /// Opens with the checked row highlighted, so the arrows start from the
    /// current choice; with none checked, the first row is.
    highlight_checked: bool,
}

impl Opened {
    /// Makes a menu for the control keyed `anchor`.
    pub fn new(anchor: String, label: &'static str, items: Vec<Item>) -> Self {
        Self::with_rows(Some(anchor), label, items)
    }

    fn with_rows(anchor: Option<String>, label: &'static str, items: Vec<Item>) -> Self {
        Self {
            anchor,
            point: None,
            placement: Placement::BottomEnd,
            return_to: None,
            label,
            items,
            separators: Vec::new(),
            notes: Vec::new(),
            icons: Vec::new(),
            ends: Vec::new(),
            chooser_width: None,
            warnings: Vec::new(),
            refused: Vec::new(),
            descriptions: Vec::new(),
            back: None,
            rail_rows: None,
            session_row: None,
            bound: None,
            quick: None,
            checked: None,
            highlight_first: false,
            highlight_checked: false,
        }
    }

    /// Binds the menu to the page, and the pane or group on it, its rows act
    /// on, so an edit that takes either away closes it.
    pub fn bound_to(mut self, page: String, node: Option<u64>) -> Self {
        self.bound = Some((page, node));
        self
    }

    /// Binds the menu to the panes of a quick session its rows act on.
    pub(crate) fn bound_to_visit(
        mut self,
        at: crate::source::quick_sessions::area::visit::At,
    ) -> Self {
        self.quick = Some(at);
        self
    }

    /// Opens the shared menu only if one of its rows has a command, or it
    /// opens on a link, whose commands come first.
    pub fn show_at<A>(
        s: &mut App,
        tx: &mut Tx,
        point: rune::PointerPress,
        label: &'static str,
        rows: impl IntoIterator<Item = alfonso_core::menus::Row<A>>,
        bind: impl FnMut(A) -> Item,
    ) {
        let point = [point.x, point.y];
        Self::from_rows_at(point, label, rows, bind)
            .unwrap_or_else(|| Self::at(point, label, Vec::new()))
            .show(s, tx);
    }

    pub fn from_rows_at<A>(
        point: [f32; 2],
        label: &'static str,
        rows: impl IntoIterator<Item = Row<A>>,
        mut bind: impl FnMut(A) -> Item,
    ) -> Option<Self> {
        let mut items = Vec::new();
        let mut separators = Vec::new();
        let mut notes = Vec::new();
        let mut ends = Vec::new();
        for row in rows {
            match row {
                Row::Command(action) => items.push(bind(action)),
                Row::CommandWithEnd(action, end) => {
                    ends.push((items.len(), end));
                    items.push(bind(action));
                }
                Row::Text(note) => notes.push((items.len(), note)),
                Row::Separator => separators.push(items.len()),
            }
        }
        let mut menu = (!items.is_empty()).then(|| Self::at(point, label, items))?;
        menu.separators = separators;
        menu.notes = notes;
        menu.ends = ends;
        Some(menu)
    }

    /// [`Self::from_rows_at`] under the control keyed `anchor` instead of
    /// at a point.
    pub fn from_rows<A>(
        anchor: String,
        label: &'static str,
        rows: impl IntoIterator<Item = Row<A>>,
        bind: impl FnMut(A) -> Item,
    ) -> Option<Self> {
        let mut menu = Self::from_rows_at([0., 0.], label, rows, bind)?;
        menu.anchor = Some(anchor);
        menu.point = None;
        Some(menu)
    }

    pub fn show(mut self, s: &mut App, tx: &mut Tx) {
        if let Some(point) = self.point {
            self.lead(crate::ui::links::commands_at(s, tx.window_key(), point));
            if self.items.is_empty() {
                return;
            }
        }
        s.windows.get_mut(tx.window_key()).work_search.leave();
        let checked = self
            .checked
            .filter(|_| self.highlight_checked)
            .filter(|at| self.items.get(*at).is_some_and(|item| !item.disabled));
        if let Some(at) = checked {
            crate::ui::focus_when_shown(tx, item_key(at));
        } else if (self.highlight_first || self.highlight_checked)
            && let Some(at) = self.first_row()
        {
            crate::ui::focus_when_shown(tx, item_key(at));
        }
        *s.windows.get_mut(tx.window_key()).menu = Some(self);
        tx.instant();
    }

    /// Puts `first` before the menu's own rows, with a line between them.
    fn lead(&mut self, first: Vec<Item>) {
        let by = first.len();
        if by == 0 {
            return;
        }
        let ends = [&mut self.separators, &mut self.warnings, &mut self.refused];
        for at in ends.into_iter().flatten().chain(&mut self.checked) {
            *at += by;
        }
        for (at, _) in &mut self.icons {
            *at += by;
        }
        let words = [&mut self.notes, &mut self.ends, &mut self.descriptions];
        for (at, _) in words.into_iter().flatten() {
            *at += by;
        }
        if !self.items.is_empty() {
            self.separators.push(by);
        }
        self.items.splice(..0, first);
    }

    /// The row the keyboard starts on where none is checked: the first that
    /// can be picked, else the first that can be reached.
    fn first_row(&self) -> Option<usize> {
        let mut reached = (0..self.items.len()).filter(|at| !self.items[*at].disabled);
        reached
            .clone()
            .find(|at| !self.refused.contains(at))
            .or_else(|| reached.next())
    }

    pub fn back_to(mut self, back: impl FnOnce(&mut App, &mut Tx) + 'static) -> Self {
        self.back = Some(Box::new(back));
        self
    }

    pub fn point(&self) -> Option<[f32; 2]> {
        self.point
    }

    pub fn highlight_first(mut self) -> Self {
        self.highlight_first = true;
        self
    }

    /// Opens with the row [`Self::checked`] marks highlighted, or the first
    /// row when none is.
    pub fn highlight_checked(mut self) -> Self {
        self.highlight_checked = true;
        self
    }

    /// Places a menu at a point rather than under a focusable control.
    fn at(point: [f32; 2], label: &'static str, items: Vec<Item>) -> Self {
        let mut menu = Self::with_rows(None, label, items);
        menu.point = Some(point);
        menu
    }

    /// Lines the menu up with the start of a labelled button.
    pub fn align_start(mut self) -> Self {
        self.placement = Placement::BottomStart;
        self
    }

    /// Marks the current choice in a list of mutually exclusive choices.
    pub fn checked(mut self, row: Option<usize>) -> Self {
        self.checked = row;
        self
    }

    /// Inserts a rule before each of these row positions.
    pub fn separators(mut self, at: Vec<usize>) -> Self {
        self.separators = at;
        self
    }

    /// Shows a non-interactive line before the first command.
    pub fn note(mut self, words: String) -> Self {
        self.notes.push((0, words));
        self
    }

    /// Marks the given rows with icons.
    pub fn icons(mut self, icons: Vec<(usize, &'static rune::Icon)>) -> Self {
        self.icons = icons;
        self
    }

    /// Shows a short detail at the end of each named row, also spoken with its label.
    pub fn ends(mut self, ends: Vec<(usize, String)>) -> Self {
        self.ends = ends;
        self
    }

    /// These rows still open an explanation, so they are not disabled.
    pub fn warnings(mut self, rows: Vec<usize>) -> Self {
        self.warnings = rows;
        self
    }

    /// These rows can't be picked now, and say why at their end. The arrows
    /// reach them all the same, so that the reason is read and spoken too; a
    /// press on one leaves the menu open.
    pub fn refused(mut self, rows: Vec<usize>) -> Self {
        self.refused = rows;
        self
    }

    /// Whether this menu shows and speaks the same rows as `other`, so that
    /// one needn't take the other's place while it is open.
    pub(crate) fn draws_as(&self, other: &Self) -> bool {
        let labels = |menu: &Self| -> Vec<String> {
            menu.items.iter().map(|item| item.label.clone()).collect()
        };
        labels(self) == labels(other)
            && self.ends == other.ends
            && self.refused == other.refused
            && self.checked == other.checked
    }

    /// Match a form chooser's width and row height to its field.
    pub fn chooser(mut self, width: f32) -> Self {
        self.chooser_width = Some((width, width));
        self
    }

    /// Keep a chooser's row height but let the rows set its width.
    pub fn fit_chooser(mut self, max: f32) -> Self {
        self.chooser_width = Some((0., max));
        self
    }

    /// Draws a line under each of these rows' words. Kept in row order, so
    /// drawing a long menu finds each row's line without a search through
    /// all of them.
    pub fn descriptions(mut self, mut lines: Vec<(usize, String)>) -> Self {
        lines.sort_by_key(|(at, _)| *at);
        self.descriptions = lines;
        self
    }

    #[cfg(test)]
    pub(crate) fn separator_positions(&self) -> &[usize] {
        &self.separators
    }

    /// Returns the keyboard to the given element rather than the menu's anchor.
    pub fn return_to(mut self, key: String) -> Self {
        self.return_to = Some(key);
        self
    }

    fn focus_target(&self) -> Option<&str> {
        self.return_to.as_deref().or(self.anchor.as_deref())
    }

    /// Whether this menu is open from the given control.
    pub fn anchored_to(&self, key: &str) -> bool {
        self.anchor.as_deref() == Some(key)
    }
}

/// A control that anchors the menu is drawn separately from the overlay.
pub(crate) fn trigger(el: El, open: bool) -> El {
    el.has_popup(HasPopup::Menu)
        .expanded(open)
        .controls(SURFACE)
}

/// The same untrimmed window selection that the Copy key takes.
pub fn selection(tx: &Tx) -> Option<String> {
    let selected = tx.text_selection()?.text();
    alfonso_core::menus::selection(selected).map(str::to_owned)
}

fn close(s: &mut App, tx: &mut Tx) {
    // Even taking a menu that isn't there counts as a change to it, and a
    // menu changing ends a write that waits for the system to confirm a
    // person is at the computer (`source::screen_reader`).
    if s.windows.get(tx.window_key()).menu.is_none() {
        return;
    }
    if let Some(menu) = s.windows.get_mut(tx.window_key()).menu.take() {
        tx.instant();
        if let Some(key) = menu.focus_target() {
            crate::ui::focus(tx, key);
        }
    }
}

pub(crate) fn pick(s: &mut App, tx: &mut Tx, at: usize) {
    // Read first: changing a menu that isn't there, or a row that can't be
    // picked, would still count as a change to the menu ([`close`]).
    let menu = &*s.windows.get(tx.window_key()).menu;
    if menu
        .as_ref()
        .and_then(|menu| menu.items.get(at))
        .is_none_or(|item| item.disabled)
        || menu.as_ref().is_some_and(|menu| menu.refused.contains(&at))
    {
        return;
    }
    let Some(menu) = &mut *s.windows.get_mut(tx.window_key()).menu else {
        return;
    };
    let item = menu.items.remove(at);
    close(s, tx);
    let window = s.windows.id_of(tx.window_key());
    (item.pick)(s, tx);
    crate::source::screen_reader::picked_from_menu(s, window);
}

fn dismiss(s: &mut App, tx: &mut Tx) {
    // A menu opened from another one (an Alfonso's sleep times, opened from
    // its right-click commands) goes back to that list on Escape. An outside
    // press closes the menu and goes back to nothing.
    if tx.by_keys()
        && tx.mods() == Mods::default()
        && let Some(back) = s
            .windows
            .get_mut(tx.window_key())
            .menu
            .as_mut()
            .and_then(|menu| menu.back.take())
    {
        back(s, tx);
    } else {
        close(s, tx);
    }
}

fn item_key(at: usize) -> String {
    format!("menu-item-{at}")
}

/// A choice that needs attention. Keep the menu's normal focus and press
/// behaviour, but give the explanation its own colour and spoken label.
fn warning_choice(s: &App, at: usize, label: &str, end: &str, radio: bool) -> El {
    let key = item_key(at);
    let mut row = rune::row()
        .h(CONTROL_LARGE)
        .pl(S12)
        .pr(S6)
        .gap(S8)
        .center_y()
        .radius(s.kit.radius.sm)
        .focus_highlight(s.kit.c.hover)
        .child(
            rune::text(label)
                .font(s.kit.ty.ui_compact)
                .color(s.palette.ink_3)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
        .child(rune::spacer().a11y_hidden())
        .child(
            rune::text(end)
                .font(META)
                .color(s.palette.ask_ink)
                .a11y_hidden(),
        );
    let mut item = rune_kit::headless::MenuItem::new(&key, format!("{label}, {end}"));
    if radio {
        item = item.radio(false);
        row = row.child(rune::el().w(S16).a11y_hidden());
    }
    item.visual(row)
        .build_menu_item(key, false)
        .on_press(move |s: &mut App, tx: &mut Tx| pick(s, tx, at))
}

/// A choice that can't be made now, with why in the quiet ink at its end, on
/// the kit's own rows' measures so that nothing moves once it can be made.
fn refused_choice(s: &App, at: usize, label: &str, why: &str, checked: Option<bool>) -> El {
    let key = item_key(at);
    let quiet = s.palette.ink_3;
    let mut row = rune::row()
        .h(rune_kit::PopupRowMetrics::kit(&s.kit).height)
        .pl(S12)
        .pr(S6)
        .gap(S8)
        .center_y()
        .radius(s.kit.radius.sm)
        .focus_highlight(s.kit.c.hover)
        // A menu's rows keep the arrow, as the system's own menus do.
        .cursor(rune::Cursor::Default)
        .child(
            rune::text(label)
                .font(s.kit.ty.ui_compact)
                .color(quiet)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden(),
        )
        // The room between them grows, not the name: a name that grew would
        // leave the menu at its least width, with the long ones cut.
        .child(rune::spacer().a11y_hidden())
        .child(
            rune::text(why)
                .font(s.kit.ty.small_medium)
                .color(quiet)
                .nowrap()
                .a11y_hidden(),
        );
    let mut item = rune_kit::headless::MenuItem::new(&key, format!("{label}, {why}"));
    if let Some(on) = checked {
        item = item.radio(on);
        let mark = crate::ui::icon(&crate::icons::CHECK, 14., quiet).a11y_hidden();
        row = row.child(rune::el().w(S16).center().children(on.then_some(mark)));
    }
    item.visual(row)
        .build_menu_item(key, false)
        .on_press(|_: &mut App, _: &mut Tx| {})
}

/// Draws the menu on top of the surface it was opened from.
pub fn draw(s: &App, which: impl Which, layer: &mut Vec<El>) {
    let Some(menu) = &*s.windows.get(which).menu else {
        return;
    };
    let mut kit = Menu::new(KEY)
        .label(menu.label)
        .open(true)
        .on_close_tx(dismiss)
        .surface_fill(s.palette.raised);
    if let Some([x, y]) = menu.point {
        kit = kit.at(x, y);
    } else if let Some(anchor) = &menu.anchor {
        kit = kit.anchor(anchor).placement(menu.placement).gutter(4.);
    }
    if let Some(key) = menu.focus_target() {
        kit = kit.focus_return(key);
    }
    let chooser = menu.chooser_width.map(|width| {
        let mut theme = (*s.kit).clone();
        theme.metrics.popup_row = Some(rune_kit::PopupRowMetrics {
            height: CONTROL_LARGE,
            ..rune_kit::PopupRowMetrics::kit(&theme)
        });
        (width, theme)
    });
    if let Some(((min, max), _)) = &chooser {
        kit = kit
            .min_width(*min)
            .max_width(*max)
            .padding(S4)
            .separator_spacing(S2, S2);
    }
    for (at, command) in menu.items.iter().enumerate() {
        if menu.separators.contains(&at) {
            kit = kit.separator();
        }
        for (_, note) in menu.notes.iter().filter(|(index, _)| *index == at) {
            kit = kit.group_label(note);
        }
        // The rail can replace its commands while the pointer is down.
        // A release at the same row must not activate a new command.
        let key = if menu.rail_rows.is_some() || menu.session_row.is_some() {
            let version = crate::shown::Shown::version(&s.windows.get(which).menu);
            format!("rail-menu-{version}-{at}")
        } else {
            item_key(at)
        };
        let mut item = MenuItem::new(&command.label)
            .key(key)
            .danger(command.destructive)
            .disabled(command.disabled)
            .on_select_tx(move |s, tx| pick(s, tx, at));
        let said = command.whole.as_ref().unwrap_or(&command.label);
        if let Some(whole) = &command.whole {
            item = item.a11y_label(whole).help(whole);
        }
        if let Some(&(_, icon)) = menu.icons.iter().find(|(index, _)| *index == at) {
            item = item.icon(icon);
        }
        if let Some((_, end)) = menu.ends.iter().find(|(index, _)| *index == at) {
            if menu.refused.contains(&at) {
                kit = kit.custom(refused_choice(
                    s,
                    at,
                    &command.label,
                    end,
                    menu.checked.map(|checked| checked == at),
                ));
                continue;
            }
            if !command.disabled && menu.warnings.contains(&at) {
                kit = kit.custom(warning_choice(
                    s,
                    at,
                    &command.label,
                    end,
                    menu.checked.is_some(),
                ));
                continue;
            }
            item = item.shortcut(end).a11y_label(format!("{said}, {end}"));
        }
        // Rune gives the line to a screen reader as the row's description.
        if let Ok(found) = menu
            .descriptions
            .binary_search_by_key(&at, |(index, _)| *index)
        {
            item = item.description(&menu.descriptions[found].1);
        }
        if let Some(checked) = menu.checked {
            item = item.radio(at == checked);
        }
        kit = kit.item(item);
    }
    kit.build(chooser.as_ref().map_or(&*s.kit, |(_, theme)| theme), layer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shown::Shown;

    // A write that waits for the system to confirm a person is at the
    // computer (`source::screen_reader`) ends when its window's menu
    // changes, so closing or picking from a menu that isn't open must not
    // count as a change to it; a menu opened and closed again does.
    #[test]
    fn closing_or_picking_with_no_menu_open_leaves_the_menu_as_it_was() {
        let mut rt = crate::screen_tests::window();
        let version = |rt: &rune::Runtime<App>| Shown::version(&rt.state.windows.first().menu);
        let before = version(&rt);
        rt.update(|s, tx| {
            close(s, tx);
            pick(s, tx, 0);
        });
        assert_eq!(version(&rt), before, "an absent menu counted as changed");
        rt.update(|s, tx| {
            Opened::new(
                "menu-test-anchor".into(),
                "Test menu",
                vec![Item::action("Row", |_, _| {})],
            )
            .show(s, tx);
            close(s, tx);
        });
        assert!(rt.state.windows.first().menu.is_none());
        assert_ne!(version(&rt), before, "a menu that opened left no trace");
    }
}
