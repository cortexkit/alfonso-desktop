//! The line between the rail's Alfonsos and its places, which the person
//! drags to share the rail between them, and the More row and its panel,
//! which hold the places folded away. What fits, what folds and what More
//! says are rules in `alfonso_core::rail_split`; this draws them and takes
//! the presses and keys. `shell.rs` places these parts in the rail.

use std::cell::Cell;

use alfonso_core::rail_split::{self as rules, Metrics, Split};
use rune::{
    Color, Cursor, Cx, Drag, El, HasPopup, Icon, Key, KeyEvent, Mods, Orientation, Phase, Tx, col,
    el, row,
};

use crate::icons;
use crate::shell::{RAIL, RAIL_OPEN, rail_button};
use crate::state::{App, InWindow, Which};
use crate::title_panel::Focus;
use crate::ui::scale::{S8, S10, S12};
use crate::ui::{MEDIUM, badge, icon, label};
use crate::views;

/// The height of the line between the parts, and the room between two
/// place rows.
const LINE: f32 = 13.;
const PLACE_GAP: f32 = 4.;
/// A place's row, open and collapsed, as [`rail_button`] draws it.
const PLACE: [f32; 2] = [36., 42.];
/// An Alfonso's row on the rail, open and collapsed, the room between two of
/// them, and the list's padding above and below, as `shell.rs` draws them.
const ALFONSO: [f32; 2] = [52., 50.];
const ALFONSO_GAP: [f32; 2] = [2., 6.];
const ALFONSO_PADDING: f32 = 4. + 8.;
/// The Alfonsos' part keeps room for this many of them.
const ALFONSOS_KEPT: f32 = 3.;

/// The key of the More row and of its panel.
pub(crate) const MORE: &str = "rail-more";
const PANEL: &str = "rail-more-panel";
/// The panel's width, the room around its rows and between them, and how
/// far it stands from the rail.
const PANEL_WIDTH: f32 = 232.;
const PANEL_PAD: f32 = 6.;
const PANEL_GAP: f32 = 2.;
const PANEL_OFFSET: f32 = 6.;

/// What the rail keeps of its line and of More's panel.
#[derive(Default)]
pub(crate) struct RailSplit {
    /// The place rows the person moved the line to, More's included; none
    /// where every place fits. Saved with the window's pages.
    pub(crate) rows: Option<u32>,
    /// The height used for the last draw. Drags and keys need the same
    /// split as the visible rail; recording it must not cause another draw.
    room: Cell<Option<f32>>,
    /// Whether the pointer is over the line.
    hover: bool,
    /// The line while the pointer drags it.
    drag: Option<Held>,
    /// More's panel while it is open, with where the keyboard was before.
    panel: Option<Focus>,
    /// Whether the keyboard is on the rail, for the status bar's keys.
    pub(crate) keyboard: bool,
    /// Whether the keyboard is on one of the rail's Alfonsos, whose rows
    /// take Return as well, for the status bar's keys.
    pub(crate) on_alfonso: bool,
}

impl RailSplit {
    /// The line where the window's saved record, or else the saved pages,
    /// left it.
    pub(crate) fn new(rows: Option<u32>) -> Self {
        Self {
            rows,
            ..Self::default()
        }
    }

    /// Whether the rail has been laid out, for a test that waits until the
    /// line knows the room it shares.
    #[cfg(test)]
    pub(crate) fn measured(&self) -> bool {
        self.room.get().is_some()
    }
}

/// A drag of the line: where it stood at the press, what was kept then, and
/// whether it has moved by a row since. A press that never moves a row
/// (the first click of a double-click) changes nothing.
#[derive(Clone, Copy)]
struct Held {
    from: Split,
    before: Option<u32>,
    moved: bool,
}

/// The rail's sizes, open or collapsed, for the rules of what fits.
pub(crate) fn metrics(open: bool) -> Metrics {
    let at = usize::from(!open);
    Metrics {
        place: PLACE[at],
        place_gap: PLACE_GAP,
        alfonsos: ALFONSO_PADDING
            + ALFONSOS_KEPT * ALFONSO[at]
            + (ALFONSOS_KEPT - 1.) * ALFONSO_GAP[at],
        line: LINE,
    }
}

/// A place on the rail: a view the rail lists, or Settings, which comes last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    View(usize),
    Settings,
}

impl Place {
    fn title(self, s: &App) -> &str {
        match self {
            Self::View(index) => s.views()[index].title(),
            Self::Settings => "Settings",
        }
    }

    fn icon(self, s: &App) -> &'static Icon {
        match self {
            Self::View(_) => crate::shell::place_icon(self.title(s)),
            Self::Settings => &icons::SETTINGS,
        }
    }

    /// The key of its row on the rail.
    fn key(self, s: &App) -> String {
        match self {
            Self::View(_) => format!("place-{}", self.title(s)),
            Self::Settings => "open-settings".to_string(),
        }
    }

    /// Whether it is the place the window `which` shows. A quick session
    /// stands in front of every place.
    fn on(self, s: &App, which: impl Which) -> bool {
        if crate::source::quick_sessions::area::stands(s, which) {
            return false;
        }
        let showing = &s.view_of(which).id;
        match self {
            Self::View(index) => s.views()[index].id == *showing,
            Self::Settings => showing == views::SETTINGS_PLACE,
        }
    }

    fn open(self, s: &mut App, tx: &mut Tx) {
        match self {
            Self::View(index) => {
                let id = s.views()[index].id.clone();
                s.press_view(&id, tx);
            }
            Self::Settings => crate::panes::commands::open_settings(s, tx),
        }
    }

    fn is_rooms(self, s: &App) -> bool {
        matches!(self, Self::View(_)) && self.title(s) == alfonso_core::panes::rooms::ROOMS_TITLE
    }

    fn account_needs_attention(self, s: &App) -> bool {
        matches!(self, Self::View(index) if s.views()[index].id == views::COMPUTERS_PLACE)
            && s.panes.computers.account.ended.is_some()
    }
}

/// The places in the rail's order, each by where it stands among the pages.
fn places(s: &App) -> Vec<Place> {
    let views = s.views();
    crate::rail::places(views)
        .filter_map(|place| {
            views
                .iter()
                .position(|view| std::ptr::eq(view, place))
                .map(Place::View)
        })
        .chain([Place::Settings])
        .collect()
}

/// The places, and where the window `which`'s line stands for them in the
/// room its rail has.
pub(crate) fn split(s: &App, which: impl Which) -> (Vec<Place>, Split) {
    let places = places(s);
    let window = s.windows.get(which);
    let held = &*window.rail_split;
    let split = Split::new(
        places.len(),
        held.rows,
        held.room.get(),
        &metrics(*window.rail_open),
    );
    (places, split)
}

/// Rooms' mark: how many rooms name the person, or whether any has
/// something unread.
fn rooms_news(s: &App) -> (usize, usize) {
    alfonso_core::panes::rooms::rooms_unread(&s.data.rooms, &s.data.seen_rooms)
}

/// Whether `place` has something new, which its mark shows.
fn news(s: &App, place: Place) -> bool {
    place.account_needs_attention(s)
        || place.is_rooms(s) && {
            let (unread, named) = rooms_news(s);
            unread > 0 || named > 0
        }
}

/// The mark at the end of a place's row: for Rooms, a count of the rooms
/// that name the person, or a dot while one has something unread.
fn mark(s: &App, place: Place) -> Option<El> {
    if place.account_needs_attention(s) {
        return Some(dot(s.palette.ink_3).key("computers-account-attention"));
    }
    if !place.is_rooms(s) {
        return None;
    }
    let p = &s.palette;
    let (unread, named) = rooms_news(s);
    if named > 0 {
        Some(badge(named, p).key("rooms-mentions"))
    } else {
        (unread > 0).then(|| dot(p.ink_3).key("rooms-unread"))
    }
}

fn dot(fill: Color) -> El {
    el().size(8., 8.).radius(4.).fill(fill)
}

/// The places part: the places that fit, in order, then More with the rest.
pub(crate) fn places_part(s: &InWindow, room: f32) -> El {
    let window = s.id();
    let open = *s.window().rail_open;
    s.window().rail_split.room.set(Some(room));
    let (places, split) = split(s, window);
    let part = col()
        .key("rail-places")
        .w_full()
        .gap(PLACE_GAP)
        .px(if open { S8 } else { 0. });
    let part = if open { part } else { part.items_center() };
    let part = part.children(places[..split.shown()].iter().map(|&place| {
        rail_button(
            place.key(s),
            place.title(s),
            place.icon(s),
            place.on(s, window),
            open,
            mark(s, place),
            &s.palette,
        )
        .on_press(move |s: &mut App, tx: &mut Tx| place.open(s, tx))
    }));
    let news: Vec<bool> = places.iter().map(|&place| news(s, place)).collect();
    let showing = places.iter().position(|place| place.on(s, window));
    match split.more(&news, showing) {
        Some(more) => {
            let open_name = more.open.map(|at| places[at].title(s));
            part.child(more_row(s, &more, open_name))
        }
        None => part,
    }
}

/// More: "⋯ More", how many places it holds and a ›, or ⋯ alone on the
/// collapsed rail; a dot while a folded place has something new, and raised
/// while the place showing is one of them.
fn more_row(s: &InWindow, more: &rules::More, open_name: Option<&str>) -> El {
    let p = &s.palette;
    let open = *s.window().rail_open;
    let news = more.news.then(|| dot(p.ink_3).key("rail-more-news"));
    let end = if open {
        Some(
            row()
                .gap(S8)
                .center_y()
                .children(news)
                .child(label(more.count.to_string(), 12.5, MEDIUM, p.ink_3))
                .child(icon(&icons::CHEVRON_RIGHT, 14., p.ink_3)),
        )
    } else {
        news
    };
    rail_button(
        MORE.to_string(),
        rules::MORE,
        &icons::ELLIPSIS,
        more.open.is_some(),
        open,
        end,
        p,
    )
    .label(more.spoken(open_name))
    .has_popup(HasPopup::Dialog)
    .expanded(s.window().rail_split.panel.is_some())
    .controls(PANEL)
    // Tab stops here, unlike at the places: the folded ones are behind it.
    .tab_index(0)
    // A pointer press leaves the keyboard where it was, for the panel to
    // give back when a press outside closes it.
    .preserve_focus_on_press(true)
    .on_key(|s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
        if ev.key == Key::Right
            && ev.mods == Mods::default()
            && s.windows.get(tx.window_key()).rail_split.panel.is_none()
        {
            open_panel(s, tx);
            return true;
        }
        false
    })
    .on_press(|s: &mut App, tx: &mut Tx| {
        if s.windows.get(tx.window_key()).rail_split.panel.is_some() {
            close_to_more(s, tx);
        } else {
            open_panel(s, tx);
        }
    })
}

/// The line between the Alfonsos and the places. At rest it is a hairline;
/// under the pointer and while dragged it thickens and shows a grip. A drag
/// moves it by whole place rows, and a double-click puts it back where
/// every place fits.
pub(crate) fn line(s: &InWindow) -> El {
    let p = &s.palette;
    let window = s.id();
    let open = *s.window().rail_open;
    let held = &*s.window().rail_split;
    let hot = held.hover || held.drag.is_some();
    let rule = if hot {
        el().h(2.).radius(1.).fill(p.ink_4)
    } else {
        el().h(1.).fill(p.ground_rule)
    };
    let rule = match (open, hot) {
        (true, _) => rule.grow(1.).mx(8.),
        (false, false) => rule.w(28.),
        (false, true) => rule.w(44.),
    };
    let line = row()
        .key("rail-split")
        .role("separator")
        .label(rules::LINE)
        .w_full()
        .h(LINE)
        .center()
        .cursor(Cursor::ResizeRow)
        .child(rule)
        .on_hover_change(move |s: &mut App, over, _| {
            // A window that has just closed keeps nothing.
            if let Some(own) = s.windows.live_mut(window)
                && own.rail_split.hover != over
            {
                own.rail_split.hover = over;
            }
        })
        .on_drag(dragged)
        .on_double_press(|s: &mut App, tx: &mut Tx| {
            s.windows.get_mut(tx.window_key()).rail_split.drag = None;
            keep(s, None, tx);
        });
    if !hot {
        return line;
    }
    // The grip sits over the middle of the line, the last of its parts, so
    // the line keeps its place among them.
    let width = if open { RAIL_OPEN } else { RAIL };
    line.child(
        row()
            .key("rail-split-grip")
            .absolute((width - 28.) / 2., (LINE - 14.) / 2.)
            .size(28., 14.)
            .center()
            .radius(7.)
            .fill(p.sheet)
            .border(1., p.rule_2)
            .border_layout()
            .child(icon(&icons::GRIP_HORIZONTAL, 14., p.ink_3)),
    )
}

/// Whether the keyboard is on the rail, for the status bar's keys.
pub(crate) fn keyboard(s: &mut App, within: bool, tx: &mut Tx) {
    if let Some(own) = s.windows.live_mut(tx.window_key())
        && own.rail_split.keyboard != within
    {
        own.rail_split.keyboard = within;
    }
}

/// Whether the keyboard is on one of the rail's Alfonsos, for the status
/// bar's keys.
pub(crate) fn alfonso_keyboard(s: &mut App, within: bool, tx: &mut Tx) {
    if let Some(own) = s.windows.live_mut(tx.window_key())
        && own.rail_split.on_alfonso != within
    {
        own.rail_split.on_alfonso = within;
    }
}

/// The rail's own keys: ⌥↑ moves the line up a row, for one more place, and
/// ⌥↓ down, for more Alfonsos. The rail takes them while it has the keyboard,
/// and the window takes them while no text field has it, because Tab steps
/// only through the panes and would otherwise leave the line out of reach of
/// the keyboard.
pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let mods = ev.mods;
    if !mods.alt || mods.cmd || mods.ctrl || mods.shift || mods.logo {
        return false;
    }
    let by = match ev.key {
        Key::Up => 1,
        Key::Down => -1,
        _ => return false,
    };
    let (_, split) = split(s, tx.window_key());
    let to = split.moved(by);
    if to != split.rows {
        keep(s, split.kept(to), tx);
    }
    true
}

/// Puts the line of the window `tx` runs in at `rows`. The window's record
/// saves it with the frame; the views file keeps the first window's.
fn keep(s: &mut App, rows: Option<u32>, tx: &mut Tx) {
    let own = s.windows.get_mut(tx.window_key());
    if own.rail_split.rows != rows {
        own.rail_split.rows = rows;
        tx.instant();
        crate::pages::save(s);
    }
}

fn dragged(s: &mut App, drag: &mut Drag, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if drag.phase == Phase::Down {
        let (_, from) = split(s, window);
        let own = s.windows.get_mut(window);
        let before = own.rail_split.rows;
        own.rail_split.drag = Some(Held {
            from,
            before,
            moved: false,
        });
        return;
    }
    let own = s.windows.get_mut(window);
    let Some(held) = own.rail_split.drag else {
        return;
    };
    if drag.phase == Phase::Up && drag.cancelled() {
        own.rail_split.drag = None;
        if own.rail_split.rows != held.before {
            own.rail_split.rows = held.before;
        }
        return;
    }
    let to = held
        .from
        .moved(metrics(*own.rail_open).rows_dragged(drag.dy));
    let moved = held.moved || to != held.from.rows;
    if moved {
        // Back where it started, the line is what was kept before.
        let rows = if to == held.from.rows {
            held.before
        } else {
            held.from.kept(to)
        };
        if own.rail_split.rows != rows {
            tx.instant();
            own.rail_split.rows = rows;
        }
        if !held.moved {
            own.rail_split.drag = Some(Held { moved, ..held });
        }
    }
    if drag.phase == Phase::Up {
        own.rail_split.drag = None;
        if own.rail_split.rows != held.before {
            crate::pages::save(s);
        }
    }
}

/// Opens More's panel and gives its rows the keyboard, on the place showing
/// when it is one of them.
fn open_panel(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if s.windows.get(window).dialog.is_some() {
        return;
    }
    let (places, split) = split(s, window);
    let folded = &places[split.folded()];
    let Some(&first) = folded.first() else {
        return;
    };
    let target = folded
        .iter()
        .copied()
        .find(|place| place.on(s, window))
        .unwrap_or(first);
    s.windows.get_mut(window).rail_split.panel = Some(Focus::capture(tx));
    tx.instant();
    crate::ui::focus(tx, row_key(s, target));
}

/// Closes the panel and leaves the keyboard on More, as Escape does.
fn close_to_more(s: &mut App, tx: &mut Tx) {
    s.windows.get_mut(tx.window_key()).rail_split.panel = None;
    tx.instant();
    crate::ui::focus(tx, MORE);
}

/// Closes the panel on a press outside it, giving the keyboard back to
/// where it was before the panel opened.
fn close_outside(s: &mut App, tx: &mut Tx) {
    if let Some(focus) = s.windows.get_mut(tx.window_key()).rail_split.panel.take() {
        focus.restore(tx);
    }
}

/// Opens a place from the panel, which closes.
fn pick(s: &mut App, place: Place, tx: &mut Tx) {
    if place.on(s, tx.window_key()) {
        close_to_more(s, tx);
        return;
    }
    s.windows.get_mut(tx.window_key()).rail_split.panel = None;
    tx.instant();
    place.open(s, tx);
}

fn row_key(s: &App, place: Place) -> String {
    format!("more-{}", place.key(s))
}

/// Draws More's panel beside the rail, its bottom lined up with More's: the
/// folded places in order, the one showing marked.
pub(crate) fn draw_panel(s: &InWindow, cx: &Cx<App>, layer: &mut Vec<El>) {
    if s.window().rail_split.panel.is_none() || s.window().dialog.is_some() {
        return;
    }
    let (places, split) = split(s, s.id());
    let folded = &places[split.folded()];
    let (Some([_, more_top, _, more_high]), Some([wide, high])) =
        (cx.layout(MORE), crate::title_panel::size(cx))
    else {
        return;
    };
    if folded.is_empty() {
        return;
    }
    let p = &s.palette;
    let count = folded.len() as f32;
    let height = count * PLACE[0] + (count - 1.) * PANEL_GAP + 2. * PANEL_PAD;
    let top = (more_top + more_high - height).max(crate::shell::TITLE_BAR + 4.);
    let left = if *s.window().rail_open {
        RAIL_OPEN
    } else {
        RAIL
    } + PANEL_OFFSET;
    // A press anywhere else only closes the panel; it is not passed on to
    // what lies under it, as the title bar's panels do.
    layer.push(
        el().key(format!("{PANEL}-outside"))
            .absolute(0., 0.)
            .size(wide, high)
            .role("none")
            .instant_changes()
            // It only closes the panel, so it keeps the arrow, not the hand
            // the window gives whatever takes a press.
            .cursor(Cursor::Default)
            .preserve_focus_on_press(true)
            .on_press(close_outside)
            .on_secondary_press(|s: &mut App, _, tx| close_outside(s, tx))
            .press_on_down(),
    );
    let rows = col()
        .key(format!("{PANEL}-rows"))
        .role("list")
        .label(rules::MORE_PLACES)
        .orientation(Orientation::Vertical)
        .focus_group()
        .w_full()
        .gap(PANEL_GAP)
        .children(folded.iter().map(|&place| panel_row(s, place)));
    let panel = col()
        .key(PANEL)
        .role("dialog")
        .label(rules::MORE_PLACES)
        .absolute(left, top)
        .w(PANEL_WIDTH)
        .max_h((high - top).max(0.))
        .padding(PANEL_PAD)
        .instant_changes()
        .focusable(true)
        .tab_index(-1)
        .no_focus_ring()
        .preserve_focus_on_press(true)
        .on_key(panel_key)
        // The keyboard leaving the panel (Tab to a pane, a dialog opening)
        // closes it.
        .on_focus_within_change(|s: &mut App, within, tx| {
            if !within
                && let Some(own) = s.windows.live_mut(tx.window_key())
                && own.rail_split.panel.is_some()
            {
                own.rail_split.panel = None;
            }
        })
        .child(rows);
    layer.push(crate::ui::floating(panel, p, 12.));
}

/// A folded place in More's panel: drawn as the rail draws a place, the one
/// showing marked by the panel's own fill.
fn panel_row(s: &InWindow, place: Place) -> El {
    let p = &s.palette;
    let on = place.on(s, s.id());
    let title = place.title(s).to_string();
    row()
        .key(row_key(s, place))
        .role("button")
        .label(title.clone())
        .w_full()
        .h(PLACE[0])
        .px(S12)
        .gap(S10)
        .center_y()
        .radius(10.)
        .fill(if on { p.sheet_2 } else { Color::TRANSPARENT })
        .hover_fill(p.sheet_2)
        .focusable(true)
        .preserve_focus_on_press(true)
        .child(icon(place.icon(s), 17., if on { p.ink } else { p.ink_3 }))
        .child(
            label(title, 13., MEDIUM, if on { p.ink } else { p.ink_2 })
                .grow(1.)
                .shrink()
                .truncate(),
        )
        .children(mark(s, place))
        .on_press(move |s: &mut App, tx: &mut Tx| pick(s, place, tx))
}

/// The panel's keys: Escape and ← close it and leave the keyboard on More.
/// The arrows up and down move along its rows, and Return opens one.
fn panel_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() || !matches!(ev.key, Key::Escape | Key::Left) {
        return false;
    }
    close_to_more(s, tx);
    true
}

pub(crate) mod scenes;
#[cfg(test)]
mod tests;
