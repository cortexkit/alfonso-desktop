//! A picker: a button that opens a floating list of named choices under
//! it, with a search field at the top that narrows the list as the person
//! types. It is for lists too long for a menu, such as the fleet's
//! Alfonsos. A window holds at most one open picker, drawn over its body
//! (`draw`), so the list can hang over whatever lies under the button, a
//! dialog included. The rules without the window (which rows the typing
//! keeps, how the highlight moves, what Return and Escape do) are
//! `alfonso_core::picker`.
//!
//! The search field holds the keyboard while the list is open: the arrows
//! move the highlight, Return picks, Escape clears the typed words and then
//! closes, and Tab leaves. A press outside the list closes it. However it
//! closes, the keyboard goes back to the button, unless something else took
//! it. A row marked with why it can't be picked (`Row::mark`) is shown but
//! never picked: the arrows pass over it and a press on it does nothing.

use std::borrow::Cow;
use std::rc::Rc;

use alfonso_core::picker::{self as rules, Escape, Highlight};
use rune::{
    Align, Color, Cursor, Cx, El, GrowthSpec, HasPopup, Icon, Key, KeyEvent, Mods, ScrollSpec,
    Side, TextEdit, TextStyle, Tx, col, el, row, text, text_input,
};

use crate::icons;
use crate::panes::LINE_HEIGHT;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::scale::{CAPTION, META, PICKER_VALUE, RADIUS_CONTROL, S4, S6, S8, S10, S12, TITLE};
use crate::ui::{REGULAR, avatar, icon, label};

pub(crate) const PANEL: &str = "picker-panel";
pub(crate) const FIELD: &str = "picker-find";
const LIST: &str = "picker-list";
const OUTSIDE: &str = "picker-outside";
/// Wide enough for a long name beside its creature and the check mark, and
/// narrow enough to hang under a button at the edge of a narrow pane.
const WIDTH: f32 = 280.;
const ROW: f32 = 32.;
/// The size of the mark under the words of a row that can't be picked.
const MARK_TEXT: f32 = 11.;
/// How high a marked row stands: a one-line row and the mark's line under
/// its words (text's line is 1.25 times its size), so the room above and
/// below the words is the same as in a one-line row.
const MARKED_ROW: f32 = ROW + MARK_TEXT * 1.25;
/// Room around the rows inside the scrolling list.
const INSET: f32 = S6;
/// How many rows show before the list scrolls.
const ROWS_SHOWN: usize = 8;
/// The size of a row's creature or mark.
const LEAD: f32 = 18.;
/// The size of the words on the button that opens a picker.
const BUTTON_TEXT: f32 = 12.;
/// The room above and below the button's words.
const BUTTON_PAD_Y: f32 = 5.;

/// What stands at the start of a row.
pub(crate) enum Lead {
    /// An Alfonso's creature, by the Alfonso's id.
    Creature(String),
    /// A mark, such as the group of people on a row that stands for every
    /// Alfonso.
    Mark(&'static Icon),
    /// A mark drawn in the window's palette, with its source spoken before the row.
    Picture(&'static str, fn(&InWindow, f32) -> El),
    /// A named group, or one choice indented under it. A match can appear
    /// without its group, so keep its parent in the search and spoken name.
    Named {
        kind: &'static str,
        parent: Option<String>,
    },
    /// Nothing: the words alone. The search finds the row by `also` as well,
    /// which it neither shows nor speaks, such as `New York` for the time
    /// zone `America/New_York`.
    Plain { also: String },
}

/// One choice in a picker.
pub(crate) struct Row {
    /// The choice's own name. Search and speech also use its parent's name.
    pub label: String,
    pub lead: Lead,
    /// An explanation shown and spoken under the name. A marked row is
    /// unavailable unless the address picker gives it an enabled end.
    pub mark: Option<String>,
    /// A quiet line under the words of a row that can be picked, which tells
    /// it from another with the same name.
    pub line: Option<String>,
}

impl Row {
    /// The row of the Fonso `id`: its avatar and its name.
    pub(crate) fn fonso(id: String, name: String) -> Self {
        Self {
            label: name,
            lead: Lead::Creature(id),
            mark: None,
            line: None,
        }
    }

    fn full_name(&self) -> Cow<'_, str> {
        match &self.lead {
            Lead::Named {
                parent: Some(name), ..
            } => format!("{name} / {}", self.label).into(),
            _ => self.label.as_str().into(),
        }
    }

    /// The words a search looks through.
    fn searched(&self) -> Cow<'_, str> {
        match &self.lead {
            Lead::Plain { also } => format!("{} {also}", self.label).into(),
            _ => self.full_name(),
        }
    }
}

/// The words a picker shows and speaks.
#[derive(Clone, Copy)]
pub(crate) struct Words {
    /// What a screen reader calls the list.
    pub list: &'static str,
    /// The search field's placeholder and spoken name.
    pub find: &'static str,
    /// The one quiet line when the typed words match no row.
    pub none: &'static str,
}

/// The words of a list of the fleet's Fonsos.
pub(crate) const FONSOS: Words = Words {
    list: "Fonsos",
    find: "Find a Fonso",
    none: "No Fonso has that name",
};

type Pick = Rc<dyn Fn(&mut App, usize, &mut Tx)>;

#[derive(Default)]
pub(crate) struct End {
    pub id: String,
    pub words: Option<String>,
    pub avatar: Option<String>,
    pub reason: Option<String>,
    pub disabled: bool,
    pub dim: bool,
}

/// An open picker: the button it hangs under, its rows as they were when it
/// opened, and the typing and highlight that narrow them.
pub(crate) struct Opened {
    anchor: String,
    width: f32,
    align: Align,
    words: Words,
    rows: Vec<Row>,
    /// The row picked before the list opened, which shows a check mark.
    picked: Option<usize>,
    pick: Pick,
    /// The rows the typed words keep, by their place in `rows`, best first.
    shown: Vec<usize>,
    /// Those of `shown` that can be picked, in the same order: the ones the
    /// highlight moves through.
    pickable: Vec<usize>,
    highlight: Highlight,
    /// Changes whenever `shown` does, so the scrolling list knows its rows'
    /// keys changed.
    version: u64,
    ends: Vec<End>,
    fixed_order: bool,
    last_action: bool,
    note: Option<String>,
}

impl Opened {
    /// A picker under the button keyed `anchor`, offering `rows`, of which
    /// `picked` is the current pick; picking one calls `pick` with its place
    /// in `rows`.
    pub(crate) fn new(
        anchor: impl Into<String>,
        words: Words,
        rows: Vec<Row>,
        picked: Option<usize>,
        pick: impl Fn(&mut App, usize, &mut Tx) + 'static,
    ) -> Self {
        let mut opened = Self {
            anchor: anchor.into(),
            width: WIDTH,
            align: Align::End,
            words,
            rows,
            picked,
            pick: Rc::new(pick),
            shown: Vec::new(),
            pickable: Vec::new(),
            highlight: Highlight::opened(picked),
            version: 0,
            ends: Vec::new(),
            fixed_order: false,
            last_action: false,
            note: None,
        };
        opened.narrow("");
        opened
    }

    pub(crate) fn panel(mut self, width: f32, align: Align) -> Self {
        self.width = width;
        self.align = align;
        self
    }

    /// Lines the list up with its button's start.
    pub(crate) fn align_start(mut self) -> Self {
        self.align = Align::Start;
        self
    }

    pub(crate) fn address_rows(mut self, ends: Vec<End>, note: Option<String>) -> Self {
        self.ends = ends;
        self.fixed_order = true;
        self.last_action = true;
        self.note = note;
        self.narrow("");
        self
    }

    fn disabled(&self, index: usize) -> bool {
        self.ends
            .get(index)
            .map_or_else(|| self.rows[index].mark.is_some(), |end| end.disabled)
    }

    fn reason(&self, index: usize) -> Option<&str> {
        self.ends.get(index)?.reason.as_deref()
    }

    fn caption(&self, row: Option<usize>) -> Option<&str> {
        row.and_then(|row| self.reason(row))
            .or(self.note.as_deref())
    }

    fn narrow(&mut self, query: &str) {
        let labels: Vec<_> = self.rows.iter().map(Row::searched).collect();
        let last = self.last_action.then(|| self.rows.len().saturating_sub(1));
        self.shown = if self.fixed_order {
            let query = query.trim().to_ascii_lowercase();
            labels
                .iter()
                .enumerate()
                .filter(|(index, label)| {
                    Some(*index) != last && label.to_ascii_lowercase().contains(&query)
                })
                .map(|(index, _)| index)
                .chain(last)
                .collect()
        } else {
            rules::matches(&labels, query)
        };
        self.pickable = self
            .shown
            .iter()
            .copied()
            .filter(|&row| !self.disabled(row) || self.reason(row).is_some())
            .collect();
        if self.last_action
            && query.trim().is_empty()
            && let Some(picked) = self.picked.filter(|picked| self.shown.contains(picked))
        {
            // An assigned address is checked but can't start a new review.
            // Leave it highlighted on opening, just as when it is picked.
            if !self.pickable.contains(&picked) {
                self.pickable.push(picked);
            }
        }
        self.version += 1;
    }
}

/// A window's picker: the one open, if any, and its search field's words.
/// The words live here rather than in the open picker, so the field's edit
/// handler always has them to change, even while the picker is closing. They
/// stay when it closes and are cleared when it next opens.
#[derive(Default)]
pub(crate) struct Window {
    opened: Option<Opened>,
    edit: TextEdit,
    /// A picture of the open picker gives its search field the keyboard
    /// once it is laid out, as an opening press would.
    scene_focus: bool,
}

impl Window {
    /// The picker of a picture: `opened`, with `query` typed.
    pub(crate) fn scene(mut opened: Opened, query: &str) -> Self {
        opened.narrow(query);
        Self {
            opened: Some(opened),
            edit: TextEdit::new(query),
            scene_focus: true,
        }
    }

    #[cfg(test)]
    pub(crate) fn is_open(&self) -> bool {
        self.opened.is_some()
    }
}

/// Opens `opened` under its button, in place of any picker open in the
/// window, and gives the keyboard to its search field.
pub(crate) fn open(s: &mut App, opened: Opened, tx: &mut Tx) {
    // Return can pick the current row immediately, even when it would
    // start below the fold. Show that row before the first key press.
    let current = opened.highlight.row(&opened.pickable);
    *s.windows.get_mut(tx.window_key()).picker = Window {
        opened: Some(opened),
        ..Window::default()
    };
    tx.instant();
    crate::ui::focus_when_shown(tx, FIELD);
    if let Some(row) = current {
        tx.scroll_into_view_in(LIST, row_key(row));
    }
}

/// A list that arrives after its button was pressed replaces the loading
/// rows, not the person's query or another window's open picker. Indices
/// in the previous list say nothing about the order of the new one.
pub(crate) fn refresh(
    s: &mut App,
    mut next: Opened,
    locate: impl FnOnce(usize) -> Option<usize>,
    tx: &mut Tx,
) {
    let held = &mut s.windows.get_mut(tx.window_key()).picker;
    if let Some(old) = &held.opened
        && old.anchor == next.anchor
    {
        next.version = old.version;
        next.narrow(&held.edit.text);
        next.highlight = old.highlight.refreshed(&next.pickable, |index| {
            if old.last_action && next.last_action {
                if index + 1 == old.rows.len() {
                    return next.rows.len().checked_sub(1);
                }
                let id = &old.ends.get(index)?.id;
                next.ends.iter().position(|row| row.id == *id)
            } else {
                locate(index)
            }
        });
        let current = next.highlight.row(&next.pickable);
        held.opened = Some(next);
        tx.instant();
        if let Some(row) = current {
            tx.scroll_into_view_in(LIST, row_key(row));
        }
    }
}

/// Whether the picker open in the window hangs under the button `anchor`.
pub(crate) fn open_from(s: &App, which: impl Which, anchor: &str) -> bool {
    s.windows
        .get(which)
        .picker
        .opened
        .as_ref()
        .is_some_and(|opened| opened.anchor == anchor)
}

/// Drops the picker without focusing its button when another list takes over.
pub(crate) fn dismiss(s: &mut App, which: impl Which) {
    if s.windows.get(which).picker.opened.is_some() {
        s.windows.get_mut(which).picker.opened = None;
    }
}

/// Closes the window's picker. The keyboard goes back to its button when
/// `give_back`; it doesn't when something else has taken the keyboard.
fn close(s: &mut App, tx: &mut Tx, give_back: bool) {
    // Only a picker that is open is written to, so a close that finds none
    // builds nothing again.
    if s.windows.get(tx.window_key()).picker.opened.is_none() {
        return;
    }
    if let Some(opened) = s.windows.get_mut(tx.window_key()).picker.opened.take() {
        tx.instant();
        if give_back {
            crate::ui::focus(tx, opened.anchor);
        }
    }
}

fn choose(s: &mut App, row: usize, tx: &mut Tx) {
    // An unavailable row is never picked, whatever reached it.
    let Some((pick, stay)) = s
        .windows
        .get(tx.window_key())
        .picker
        .opened
        .as_ref()
        .filter(|opened| opened.pickable.contains(&row) && !opened.disabled(row))
        .map(|opened| {
            (
                opened.pick.clone(),
                opened.last_action && row + 1 == opened.rows.len(),
            )
        })
    else {
        return;
    };
    // The address picker's last row opens another window. Keep the query
    // and highlight here so returning to this window returns to the list.
    if !stay {
        close(s, tx, true);
    }
    pick(s, row, tx);
}

fn typed(s: &mut App, tx: &mut Tx) {
    let window = &mut s.windows.get_mut(tx.window_key()).picker;
    let query = window.edit.text.clone();
    if let Some(opened) = &mut window.opened {
        opened.narrow(&query);
        opened.highlight = Highlight::typed();
        tx.instant();
        tx.scroll_to_instant(LIST, 0., 0.);
    }
}

/// The search field's keys, before the field takes them.
fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let shift_only = Mods {
        shift: true,
        ..Mods::default()
    };
    let plain = ev.mods == Mods::default();
    // Read first: a key the list doesn't take, such as a typed letter,
    // writes nothing here.
    let held = &s.windows.get(tx.window_key()).picker;
    let Some(opened) = &held.opened else {
        return false;
    };
    match ev.key {
        Key::Up | Key::Down if plain => {
            let by = if ev.key == Key::Up { -1 } else { 1 };
            let highlight = opened.highlight.step(&opened.pickable, by);
            let row = highlight.row(&opened.pickable);
            if highlight != opened.highlight
                && let Some(opened) = &mut s.windows.get_mut(tx.window_key()).picker.opened
            {
                opened.highlight = highlight;
            }
            if let Some(row) = row {
                tx.instant();
                tx.scroll_into_view_in(LIST, row_key(row));
            }
        }
        Key::Enter if plain => {
            if !tx.key_repeat()
                && let Some(row) = opened.highlight.row(&opened.pickable)
            {
                choose(s, row, tx);
            }
        }
        Key::Escape if plain => match rules::escape(&held.edit.text) {
            Escape::Clear => {
                // `clear` keeps the field's keyboard; a fresh edit would
                // put it down and so close the list.
                s.windows.get_mut(tx.window_key()).picker.edit.clear();
                typed(s, tx);
            }
            Escape::Close => close(s, tx, true),
        },
        // Tab leaves the list for the button it hangs under, the way the
        // keyboard came in.
        Key::Tab if plain || ev.mods == shift_only => close(s, tx, true),
        _ => return false,
    }
    true
}

/// The keyboard left the list without the list closing it: a shortcut gave
/// it to another control, or the list's button went out of sight. Presses
/// outside the list never put the keyboard down (see `draw`), so this is
/// never a click, and the keyboard stays where it went.
fn left(s: &mut App, tx: &mut Tx) {
    close(s, tx, false);
}

fn row_key(row: usize) -> String {
    format!("picker-row-{row}")
}

/// How high `row` stands in the list: taller with a line under its words.
fn row_height(opened: &Opened, index: usize) -> f32 {
    let row = &opened.rows[index];
    if row.mark.is_some() && !opened.disabled(index) {
        return MARKED_ROW + MARK_TEXT * 1.25;
    }
    if row.mark.is_some() || row.line.is_some() {
        MARKED_ROW
    } else {
        ROW
    }
}

/// What a button that opens a picker says of it to a screen reader.
pub(crate) fn trigger(button: El, open: bool) -> El {
    button
        .has_popup(HasPopup::Listbox)
        .expanded(open)
        .controls(PANEL)
}

/// The button that opens a picker, drawn as a value to pick: what is picked
/// now, with an optional icon or creature, and the up-and-down mark
/// at its end. A press, or Return, Space or ↓ while it holds the keyboard,
/// calls `open`. `spoken` says what the button narrows and the current pick.
pub(crate) fn button(
    s: &App,
    key: String,
    shown: &str,
    lead: Option<Lead>,
    spoken: String,
    expanded: bool,
    open: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let p = &s.palette;
    let keys = open.clone();
    // A field with an icon is a little tighter than a toolbar picker. Keep its
    // height content-driven so a long computer name can use another line.
    let marked = matches!(lead, Some(Lead::Mark(_)));
    let image = match lead {
        Some(Lead::Mark(mark)) => Some(icon(mark, 15., p.ink_2)),
        Some(Lead::Creature(id)) => s.agent(&id).map(|agent| avatar(s, agent, 16.)),
        Some(Lead::Picture(..) | Lead::Named { .. } | Lead::Plain { .. }) | None => None,
    };
    let style = if marked {
        PICKER_VALUE
    } else {
        TextStyle::new(BUTTON_TEXT, REGULAR).lh(BUTTON_TEXT * LINE_HEIGHT)
    };
    row()
        .key(key)
        .role("button")
        .label(spoken)
        .has_popup(HasPopup::Listbox)
        .expanded(expanded)
        .controls(PANEL)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .min_w(0.)
        .shrink()
        .gap(S8)
        .center_y()
        .justify_between()
        .px(9.)
        .py(if marked { S4 } else { BUTTON_PAD_Y })
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .child(
            row()
                .min_w(0.)
                .shrink()
                .gap(if marked { S8 } else { S6 })
                .center_y()
                .children(image.map(El::a11y_hidden))
                .child(
                    text(shown)
                        .font(style)
                        .color(p.ink)
                        .min_w(0.)
                        .shrink()
                        .wrap_anywhere(),
                ),
        )
        .child(
            icon(
                &icons::CHEVRONS_UP_DOWN,
                if marked { 14. } else { 12. },
                p.ink_3,
            )
            .a11y_hidden(),
        )
        .on_press(open)
        .on_key(move |s: &mut App, ev, tx| {
            if ev.mods != Mods::default() || !matches!(ev.key, Key::Enter | Key::Down) {
                return false;
            }
            if !tx.key_repeat() {
                keys(s, tx);
            }
            true
        })
}

/// Draws the window's open picker over its body: a press-catcher over the
/// whole window that closes it, and the list hanging under its button,
/// lined up with the button's end by default. Nothing is drawn while the button isn't
/// on screen.
pub(crate) fn draw(s: &App, window: WindowId, cx: &Cx<App>, layer: &mut Vec<El>) {
    let held = &s.windows.get(window).picker;
    let Some(opened) = &held.opened else {
        return;
    };
    if cx.layout(&opened.anchor).is_none() {
        return;
    }
    let p = &s.palette;
    let words = opened.words;
    let mut field = text_input(&held.edit, TextStyle::new(13., REGULAR))
        .key(FIELD)
        .label(words.find)
        .single_line()
        .placeholder(words.find, p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .grow(1.)
        .min_w(0.)
        // The caret says where the keyboard is, as in the command list.
        .no_focus_ring()
        .on_edit(move |s: &mut App| &mut s.windows.get_mut(window).picker.edit)
        .on_input_change(typed)
        .on_input_key(key);
    if let Some(row) = opened.highlight.row(&opened.pickable) {
        field = field.active_descendant(row_key(row));
    }
    let search = row()
        .w_full()
        .h(38.)
        .px(S12)
        .gap(S8)
        .center_y()
        .child(icon(&icons::SEARCH, 14., p.ink_3).a11y_hidden())
        .child(field);
    let count = opened.shown.len();
    let no_addresses = opened.last_action && count == 1 && !held.edit.text.trim().is_empty();
    // A group heading and wrapped project names need their actual height.
    // Let a short group size itself; keep the same cap when the whole
    // registry would be too large to build at once.
    let grouped = opened
        .shown
        .iter()
        .take(ROWS_SHOWN)
        .any(|&i| matches!(opened.rows[i].lead, Lead::Named { .. }));
    let group_height = ROWS_SHOWN as f32 * (ROW + S6) + 2. * INSET;
    let rows_high: f32 = opened
        .shown
        .iter()
        .take(ROWS_SHOWN)
        .map(|&row| row_height(opened, row))
        .sum();
    let list = if rules::none_match(&held.edit.text, &opened.shown) {
        label(words.none, 13., REGULAR, p.ink_3)
            .key("picker-none")
            .role("status")
            .label(words.none)
            .px(S12)
            .py(S10)
    } else if grouped && count <= ROWS_SHOWN {
        col()
            .key(LIST)
            .role("listbox")
            .label(words.list)
            .w_full()
            .max_h(group_height)
            .min_h(0.)
            .shrink()
            .scroll(ScrollSpec::default())
            .child(
                col()
                    .w_full()
                    .padding(INSET)
                    .shrink_by(0.)
                    .children((0..count).map(|at| draw_row(s, window, at))),
            )
    } else {
        col()
            .key(LIST)
            .role("listbox")
            .label(words.list)
            .w_full()
            .h(if grouped {
                group_height
            } else {
                rows_high + 2. * INSET
            })
            .min_h(0.)
            .shrink()
            .scroll(ScrollSpec::default())
            .child(
                col()
                    .w_full()
                    .padding(INSET)
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        count,
                        ROW,
                        move |s: &App, at| {
                            let shown = s.windows.get(window).picker.opened.as_ref();
                            shown
                                .and_then(|opened| opened.shown.get(at))
                                .map_or(Cow::Borrowed(""), |&row| Cow::Owned(row_key(row)))
                        },
                        move |s: &App, at| draw_row(s, window, at),
                    )
                    .virtual_rows_version(opened.version),
            )
    };
    let mut panel = col()
        .key(PANEL)
        .role("dialog")
        .label(words.list)
        .anchored_fit(&opened.anchor, Side::Bottom, opened.align, 4.)
        .w(opened.width)
        .min_h(0.)
        .shrink()
        .instant_changes()
        // A press on the list's background keeps the keyboard in the
        // search field instead of putting it down.
        .preserve_focus_on_press(true)
        .on_focus_within_change(|s: &mut App, within, tx| {
            if !within {
                left(s, tx);
            }
        })
        .child(search)
        .child(el().w_full().h(1.).fill(p.rule))
        .children(no_addresses.then(|| {
            label(words.none, crate::ui::scale::BODY.size, REGULAR, p.ink_3)
                .role("status")
                .px(S12)
                .py(S10)
        }))
        .child(list)
        .children(
            opened
                .caption(opened.highlight.row(&opened.pickable))
                .map(|words| {
                    text(words.to_owned())
                        .font(META)
                        .color(p.ink_3)
                        .wrap()
                        .role("status")
                        .px(S12)
                        .pb(S8)
                }),
        );
    if held.scene_focus {
        panel = panel.on_layout_tx(|s: &mut App, _, tx| {
            if s.windows.get(tx.window_key()).picker.scene_focus {
                s.windows.get_mut(tx.window_key()).picker.scene_focus = false;
                tx.focus(FIELD, false);
            }
        });
    }
    // A dialog keeps presses and the keyboard inside itself. A list opened
    // from one stands over it in the same way, and a press outside the list
    // closes the list, not the dialog.
    if s.windows.get(window).dialog.is_some() {
        let panel = panel.modal_tx(true, |s: &mut App, tx: &mut Tx| close(s, tx, true));
        layer.push(crate::ui::floating(panel, p, 12.));
        return;
    }
    // A press outside closes the list and hands the keyboard back to the
    // button. The press keeps the keyboard where it is until then, so the
    // field going quiet doesn't close the list first, without the hand-back.
    layer.push(
        rune_kit::scrim_tx(OUTSIDE, |s: &mut App, tx| close(s, tx, true))
            .preserve_focus_on_press(true)
            // It only closes the list, so it keeps the arrow, not the hand
            // the window gives whatever takes a press.
            .cursor(Cursor::Default),
    );
    layer.push(crate::ui::floating(panel, p, 12.));
}

/// The `at`th row the typing keeps.
fn draw_row(s: &App, window: WindowId, at: usize) -> El {
    let Some(opened) = &s.windows.get(window).picker.opened else {
        return el();
    };
    let Some(&index) = opened.shown.get(at) else {
        return el();
    };
    let p = &s.palette;
    let choice = &opened.rows[index];
    let highlighted = opened.highlight.row(&opened.pickable) == Some(index);
    let picked = opened.picked == Some(index);
    let lead = match &choice.lead {
        Lead::Creature(id) => s.agent(id).map(|agent| avatar(s, agent, LEAD)),
        Lead::Mark(mark) => Some(icon(mark, 14., p.ink_3)),
        Lead::Picture(_, draw) => Some(draw(&InWindow::new(s, window), LEAD)),
        Lead::Named { .. } | Lead::Plain { .. } => None,
    };
    let full = choice.full_name();
    let filtering = !s.windows.get(window).picker.edit.text.trim().is_empty();
    let (indent, kind, spoken) = match &choice.lead {
        Lead::Named { parent, kind } => (
            parent.is_some() && !filtering,
            Some(*kind),
            format!("{kind}: {full}"),
        ),
        Lead::Plain { .. } => (false, None, choice.label.clone()),
        Lead::Picture(source, _) => (true, None, format!("{source}: {}", choice.label)),
        _ => (true, None, choice.label.clone()),
    };
    let visible = if filtering {
        full.as_ref()
    } else {
        choice.label.as_str()
    };
    let grouped = matches!(choice.lead, Lead::Named { .. });
    let tail = opened.ends.get(index);
    let spoken = match tail.and_then(|end| end.reason.as_ref().or(end.words.as_ref())) {
        Some(end) => format!("{spoken}, {end}"),
        None => spoken,
    };
    let disabled = opened.disabled(index);
    let dim = tail.is_some_and(|end| end.dim);
    let lead = lead.map(|one| if dim { one.opacity(0.5) } else { one });
    let last = opened.last_action && index + 1 == opened.rows.len();
    let base = row()
        .key(row_key(index))
        .role("option")
        .label(match &choice.line {
            Some(line) => format!("{spoken}, {line}"),
            None => spoken,
        })
        .checked(picked)
        .aria_disabled(disabled)
        .position_in_set(at + 1, opened.shown.len())
        .focusable(true)
        .tab_index(-1)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .focus_selected(highlighted)
        .w_full()
        .min_h(row_height(opened, index))
        .px(S8)
        .gap(S10)
        .center_y()
        .radius(7.)
        .fill(if highlighted {
            p.sheet_2
        } else {
            Color::TRANSPARENT
        })
        .children(indent.then(|| {
            row()
                .size(LEAD, LEAD)
                .center()
                .children(lead.map(El::a11y_hidden))
        }));
    // Two projects can differ only at the end of their names. Show that
    // ending in the list, not only in the screen reader's label.
    let base = if grouped {
        base.py(S8)
    } else {
        base.h(row_height(opened, index))
    };
    let name = |colour| {
        let words = label(visible, 13., REGULAR, colour).min_w(0.).shrink();
        if grouped {
            words.font(TITLE).wrap_anywhere()
        } else {
            words.truncate()
        }
    };
    let with_heading = |row: El| {
        if last {
            col()
                .w_full()
                .child(el().w_full().h(1.).fill(p.rule))
                .child(row)
        } else if grouped
            && !filtering
            && index > 0
            && !matches!(opened.rows[index - 1].lead, Lead::Named { .. })
        {
            col()
                .w_full()
                .child(
                    text(opened.words.list.to_uppercase())
                        .font(CAPTION)
                        .color(p.ink_3)
                        .px(S8)
                        .pt(S12)
                        .pb(S8),
                )
                .child(row)
        } else {
            row
        }
    };
    if let Some(mark) = &choice.mark
        && disabled
    {
        // A row that can't be picked reads as unavailable everywhere: its
        // name is in the mark's quiet ink with the mark under it, the
        // pointer neither highlights nor presses it, and a screen reader
        // hears it disabled, with the mark after its name. It stays
        // focusable as the other rows are, so a press on it keeps the
        // keyboard in the search field and the list open rather than
        // closing it.
        let reason = label(mark, MARK_TEXT, REGULAR, p.ink_3).min_w(0.).shrink();
        return with_heading(
            base.aria_disabled(true).description(mark).child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .shrink()
                    .child(name(p.ink_3))
                    .child(if grouped {
                        reason.wrap_anywhere()
                    } else {
                        reason.truncate()
                    }),
            ),
        );
    }
    let base = if let Some(mark) = &choice.mark {
        base.description(mark)
    } else {
        base
    };
    // A row press can arrive after a refresh reused this index. It must
    // never select the new row through the replacement picker's callback.
    let drawn = Rc::clone(&opened.pick);
    with_heading(
        base.cursor(if disabled {
            Cursor::Default
        } else {
            Cursor::Pointer
        })
        .on_pointer_move_local(move |s: &mut App, _, tx| {
            // Every pointer move over the row checks whether it is already
            // the highlighted one; only a move onto a different row changes
            // the highlight, so moving within a row writes nothing.
            let elsewhere = s
                .windows
                .get(tx.window_key())
                .picker
                .opened
                .as_ref()
                .is_some_and(|opened| {
                    opened.pickable.contains(&index)
                        && opened.highlight.row(&opened.pickable) != Some(index)
                });
            if elsewhere && let Some(opened) = &mut s.windows.get_mut(tx.window_key()).picker.opened
            {
                opened.highlight = Highlight::hovered(index);
                tx.instant();
            }
        })
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if s.windows
                .get(window)
                .picker
                .opened
                .as_ref()
                .is_some_and(|now| Rc::ptr_eq(&drawn, &now.pick))
            {
                choose(s, index, tx);
            }
        })
        .child(match choice.mark.as_ref().or(choice.line.as_ref()) {
            Some(line) => {
                let words = label(line, MARK_TEXT, REGULAR, p.ink_3).min_w(0.).shrink();
                col().grow(1.).min_w(0.).shrink().child(name(p.ink)).child(
                    if choice.mark.is_some() {
                        words.wrap_anywhere()
                    } else {
                        words.truncate()
                    },
                )
            }
            None => name(if dim { p.ink_3 } else { p.ink }).grow(1.),
        })
        .children(
            tail.and_then(|end| end.avatar.as_deref())
                .and_then(|id| s.agent(id))
                .map(|agent| avatar(s, agent, LEAD).a11y_hidden().shrink_by(0.)),
        )
        .children(tail.and_then(|end| end.words.as_ref()).map(|words| {
            text(words.clone())
                .font(META)
                .color(p.ink_3)
                .max_w(126.)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden()
        }))
        .children(
            kind.filter(|_| !picked)
                .map(|name| text(name).font(META).color(p.ink_3).a11y_hidden()),
        )
        .children(picked.then(|| icon(&icons::CHECK, 14., p.ink_2).a11y_hidden())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_row_is_found_by_the_words_it_does_not_show() {
        let rows = [
            ("America/New_York", "New York America"),
            ("Europe/York", "York Europe"),
        ];
        let rows = rows.map(|(name, also)| Row {
            label: name.into(),
            lead: Lead::Plain { also: also.into() },
            mark: None,
            line: None,
        });
        let words = Words {
            list: "Time zones",
            find: "Find a time zone",
            none: "No time zone has that name",
        };
        let mut opened = Opened::new("zone", words, rows.into(), None, |_, _, _| {});
        opened.narrow("new york");
        assert_eq!(opened.shown, [0]);
        opened.narrow("america/new_york");
        assert_eq!(opened.shown, [0]);
        assert_eq!(opened.rows[0].full_name(), "America/New_York");
        opened.narrow("york");
        assert_eq!(opened.shown.len(), 2);
    }

    #[test]
    fn a_search_for_a_parent_finds_only_its_own_child_among_equal_names() {
        let rows = ["Studio", "Research"].map(|name| Row {
            label: "Billing".into(),
            lead: Lead::Named {
                kind: "Project",
                parent: Some(name.into()),
            },
            mark: None,
            line: None,
        });
        let mut opened = Opened::new(
            "scope",
            Words {
                list: "Scope",
                find: "Search",
                none: "No match",
            },
            rows.into(),
            Some(0),
            |_, _, _| {},
        )
        .panel(crate::ui::scale::SETTINGS_SCOPE_WIDTH, Align::End);
        opened.narrow("Billing");
        assert_eq!(opened.shown, [0, 1]);
        opened.narrow("Research");
        assert_eq!(opened.pickable, [1]);
        assert_eq!(opened.rows[1].full_name(), "Research / Billing");
    }
}
