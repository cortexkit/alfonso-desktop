//! The board: lanes of work and what each waits on, drawn to fit the pane.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use alfonso_core::model::{Agent, Item, ItemState, Lane};
use alfonso_core::panes::board::{
    self as rules, BoardRep, BoardRow, FinishedChange, Fold, ItemMark, ItemMeta, MetaMark, Segment,
};
use alfonso_core::spoken;
use rune::{
    Color, Cursor, El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, TextStyle, Tx, col, el, row,
    text,
};

use super::Drawn;
use crate::icons::{
    BELL, BOOKMARK, CHECK, CHEVRON_DOWN, CHEVRON_RIGHT, CIRCLE_MINUS, CORNER_DOWN_RIGHT,
    EXTERNAL_LINK, KANBAN, SETTINGS,
};
use crate::palette::{Palette, Srgb};
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{RADIUS_CARD, S2, S4, S6, S8, S10};
use crate::ui::{REGULAR, SEMIBOLD, accent, avatar, icon};

const GUTTER: f32 = 14.;
const END: f32 = 14.;
const CARD_GAP: f32 = 10.;
const CARD_X: f32 = 12.;
const CARD_Y: f32 = 10.;
const STRIP_GAP: f32 = 12.;
const FADE: f32 = 18.;
const ROW_LINE: f32 = 20.;
const ITEM_Y: f32 = 4.;
const LANE_ICON: f32 = 12.;
const LANE_ICON_GAP: f32 = 8.;
const LANE_TEXT: f32 = CARD_X + LANE_ICON + LANE_ICON_GAP;

/// Each pane keeps one cursor and remembers folds separately for each board it shows.
/// A window keeps its own (in its `PaneViews`), so a cursor moved in one
/// window leaves the same board in another where it was.
/// In tests the second field counts the lane cards built, so a test can tell
/// how many of a long board's lanes one draw builds.
#[derive(Default)]
pub struct State(HashMap<u64, PaneState>, #[cfg(test)] std::cell::Cell<usize>);

#[derive(Default)]
struct PaneState {
    cursor: Option<usize>,
    boards: HashMap<String, BoardState>,
    /// Counts the cursor moves made by key, so that the check of a reached
    /// row ([`reveal_marker`]) belongs to one move and never runs for an
    /// earlier one.
    reveal_serial: u64,
    /// The row the last key reached, until its height has been checked
    /// against the pane's. A wheel or a scroll bar never sets it.
    reveal: Option<ReachedRow>,
}

/// A row a key has just moved the cursor to.
struct ReachedRow {
    /// The row's key in the list.
    key: String,
    /// The list's viewport when the key was pressed, in window points.
    viewport: [f32; 4],
}

#[derive(Default)]
struct BoardState {
    note: Option<String>,
    open: HashMap<String, bool>,
    finished: HashSet<String>,
    later: bool,
}

#[cfg(test)]
impl State {
    /// The lane pane `pane`'s cursor reached, for tests of whose cursor a
    /// key moved.
    pub(crate) fn cursor(&self, pane: u64) -> Option<usize> {
        self.0.get(&pane)?.cursor
    }

    /// Whether pane `pane` folded (false) or opened (true) lane `lane` of
    /// `agent`'s board, where the person chose either.
    pub(crate) fn lane_choice(&self, pane: u64, agent: &str, lane: &str) -> Option<bool> {
        self.0
            .get(&pane)?
            .boards
            .get(agent)?
            .open
            .get(lane)
            .copied()
    }
}

impl BoardState {
    fn is_open(&self, lane: &Lane, rep: BoardRep) -> bool {
        rules::is_open(lane, rep, self.open.get(&lane.id).copied())
    }

    fn toggle_finished(&mut self, lane: &Lane, rep: BoardRep) {
        match rules::toggle_finished(lane, self.is_open(lane, rep)) {
            Some(FinishedChange::OpenAndShow) => {
                self.open.insert(lane.id.clone(), true);
                self.finished.insert(lane.id.clone());
            }
            Some(FinishedChange::Toggle) => {
                rules::toggle_membership(&mut self.finished, lane.id.clone())
            }
            None => {}
        }
    }
}

fn state_for<'a>(s: &'a mut App, which: impl Which, pane: u64, agent: &str) -> &'a mut BoardState {
    s.windows
        .get_mut(which)
        .panes
        .board
        .0
        .entry(pane)
        .or_default()
        .boards
        .entry(agent.to_string())
        .or_default()
}

#[cfg(any(test, feature = "tooling"))]
pub(crate) fn open_scene_lane(s: &mut App, pane: u64, agent: &str, lane: &str) {
    let window = s.windows.first_id();
    let board = state_for(s, window, pane, agent);
    board.open.insert(lane.into(), true);
    board.finished.insert(lane.into());
}

fn shape(pane: u64) -> (BoardRep, f32) {
    match super::room(pane) {
        Some([w, h]) => (BoardRep::for_size(w, h), w),
        None => (BoardRep::Full, f32::INFINITY),
    }
}

fn list_key(pane: u64) -> String {
    format!("board-{pane}")
}

fn lane_key(pane: u64, lane: &Lane) -> String {
    format!("board-{pane}-lane-{}", lane.id)
}

fn row_key(pane: u64, lane: &Lane, later_line: bool) -> String {
    let kind = if later_line { "later" } else { "lane" };
    format!("board-rows-{pane}-{kind}-{}", lane.id)
}

/// A key pressed while the pane holds the keyboard.
pub fn key(s: &mut App, pane: u64, agent: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let Some(lanes) = s.agent_model(agent).lanes() else {
        return false;
    };
    let (rep, _) = shape(pane);
    let now = s.fleet_model().now;
    let window = s.windows.id_of(tx.window_key());
    let state = s
        .windows
        .get_mut(window)
        .panes
        .board
        .0
        .entry(pane)
        .or_default();
    let board = state.boards.entry(agent.to_string()).or_default();
    let reached = state.cursor.and_then(|at| lanes.get(at));
    let by = match &ev.key {
        Key::Up | Key::Left => -1,
        Key::Down | Key::Right => 1,
        Key::Home => isize::MIN,
        Key::End => isize::MAX,
        Key::Text(letter) if matches!(letter.as_str(), "h" | "k") => -1,
        Key::Text(letter) if matches!(letter.as_str(), "j" | "l") => 1,
        Key::Enter => {
            // Return belongs to a focused button; the pane's Return acts on its cursor.
            if tx
                .focused()
                .is_some_and(|key| key != crate::holder::pane_key(pane))
            {
                return false;
            }
            if let Some(lane) = reached {
                match rules::confirm(lane, now, board.later, board.is_open(lane, rep)) {
                    Fold::OpenLater => {
                        board.later = true;
                        // The folded line no longer exists after Later opens.
                        state.reveal = None;
                    }
                    Fold::SetLane(open) => {
                        board.open.insert(lane.id.clone(), open);
                    }
                }
            }
            return true;
        }
        Key::Text(letter) if letter == rules::FINISHED_KEY => {
            if let Some(lane) = reached {
                board.toggle_finished(lane, rep);
            }
            return true;
        }
        _ => return false,
    };
    if let Some(next) = rules::next_cursor(state.cursor, by, lanes.len()) {
        state.cursor = Some(next);
    }
    state.reveal = None;
    crate::ui::focus(tx, crate::holder::pane_key(pane));
    if rep != BoardRep::Summary
        && let Some(lane) = state.cursor.and_then(|at| lanes.get(at))
    {
        let key = row_key(pane, lane, rules::folded_later(lane, now, board.later));
        let viewport = list_key(pane);
        tx.scroll_into_view_in(viewport.clone(), key.clone());
        state.reveal_serial = state.reveal_serial.wrapping_add(1);
        // The window may have closed by the time its layout is read.
        tx.read_layout(viewport, move |s: &mut App, rect, _| {
            if let Some(viewport) = rect
                && let Some(window) = s.windows.live_mut(window)
            {
                window.panes.board.0.entry(pane).or_default().reveal =
                    Some(ReachedRow { key, viewport });
            }
        });
    }
    true
}

/// The pane's content for `agent`, in pane `pane`.
pub fn pane(s: &InWindow, pane: u64, agent: &Agent) -> Option<Drawn> {
    let Some(lanes) = s.agent_model(&agent.id).lanes() else {
        let why = s.data.board_notice(&agent.id);
        return Some(super::notice(s, pane, crate::views::Component::Board, &why));
    };
    let (rep, width) = shape(pane);
    let around = Around {
        s: *s,
        pane,
        agent: &agent.id,
        tint: accent(Some(agent), &s.palette),
        rep,
        width,
    };
    if rep == BoardRep::Summary {
        return Some(Drawn {
            recessed: false,
            column: None,
            body: board_summary(
                &lanes,
                rules::summary_vertical(width),
                around.tint,
                &s.palette,
            ),
            count: None,
            bare: true,
            trailing: None,
        });
    }
    Some(Drawn {
        recessed: false,
        column: None,
        count: Some(rules::header_count(&lanes)),
        body: board_list(lanes, &agent.name, &around),
        bare: false,
        trailing: None,
    })
}

struct Around<'a> {
    s: InWindow<'a>,
    pane: u64,
    agent: &'a str,
    tint: Srgb,
    rep: BoardRep,
    width: f32,
}

/// What one row of the board draws, with what this draw decided for it. The
/// list builds a row only when it comes into sight, after the pane has
/// returned, so the cursor, the folds and the prepared words are kept here.
enum RowBody {
    /// The heading over the lanes that are due later.
    Later { text: String, label: String },
    /// A later lane folded to one line.
    LaterLane { text: String, reached: bool },
    /// A lane's card.
    Lane {
        open: bool,
        reached: bool,
        finished: bool,
    },
}

/// One row of the board's list.
struct Row {
    /// The row's key in the list, which names the pane and the lane, so Rune
    /// keeps a row's measured height while lanes come and go around it.
    key: String,
    /// The lane's place in this draw's lanes. The heading has none and
    /// holds the next lane's.
    lane: usize,
    body: RowBody,
}

impl Row {
    fn build(&self, lanes: &[Lane], later_open: bool, gap: f32, a: &Around<'_>) -> El {
        let body = match &self.body {
            RowBody::Later { text, label } => {
                later_head(text.clone(), label.clone(), later_open, a)
            }
            RowBody::LaterLane { text, reached } => later_line(text.clone(), *reached, a),
            RowBody::Lane {
                open,
                reached,
                finished,
            } => lane_card(&lanes[self.lane], *open, *reached, *finished, a),
        };
        let spoken = match &self.body {
            RowBody::Later { label, .. } => label.clone(),
            RowBody::LaterLane { text, .. } => text.clone(),
            RowBody::Lane { .. } => {
                let lane = &lanes[self.lane];
                format!("{}, {}", lane.title, rules::lane_done(lane))
            }
        };
        col()
            .role("listitem")
            .label(spoken)
            .pb(gap)
            .child(body)
            .children(reveal_marker(&a.s, a.pane, &self.key))
    }
}

/// An empty element inside the row a key has just reached, there to run one
/// check when that row is laid out: a lane taller than the pane must show
/// its start. Rune's own reveal brings the nearest edge into sight, which
/// for a tall lane reached from above is its end, with the title out of
/// sight. The check runs once for one key press and schedules nothing.
fn reveal_marker(s: &InWindow, pane: u64, key: &str) -> Option<El> {
    let window = s.id();
    let state = s.window().panes.board.0.get(&pane)?;
    let reached = state.reveal.as_ref().filter(|reached| reached.key == key)?;
    let serial = state.reveal_serial;
    let viewport = reached.viewport;
    let key = key.to_owned();
    // Mount once per key press, even when the row was already built. A newly
    // revealed row mounts in the same frame, after its size is known.
    Some(
        el().key(format!("board-reveal-{serial}"))
            .h(0.)
            .on_mount(move |_: &mut App, tx| {
                let key = key.clone();
                tx.read_layout(key.clone(), move |s: &mut App, rect, tx| {
                    let Some(state) = s
                        .windows
                        .live_mut(window)
                        .and_then(|window| window.panes.board.0.get_mut(&pane))
                    else {
                        return;
                    };
                    if state.reveal_serial != serial || state.reveal.take().is_none() {
                        return;
                    }
                    if let Some([_, y, _, h]) = rect
                        && h > viewport[3]
                        && (y - viewport[1]).abs() > 0.01
                    {
                        // A minimal reveal from above brings the end of an oversized
                        // card in, leaving its title hidden. Show the start instead.
                        tx.scroll_key_to(key, 0.);
                    }
                });
                tx.live_only();
            }),
    )
}

fn card_estimate(lane: &Lane, width: f32, open: bool, finished: bool) -> f32 {
    // Allow one line each for the title and status, plus one per visible item.
    // Rune measures wraps, item notes and other details when it builds the card.
    let bar = if rules::counts_by_bar(width) { 18. } else { 4. };
    let closed = CARD_Y + ROW_LINE + 6. + bar + CARD_Y + 2.;
    if !open {
        return closed;
    }
    let done = lane
        .items
        .iter()
        .filter(|item| item.state == ItemState::Done)
        .count();
    let visible = lane.items.len() - if finished { 0 } else { done };
    let finished_button = if done > 0 {
        12. * 1.6 + 2. * ITEM_Y
    } else {
        0.
    };
    closed + 13. * 1.6 + 4. + CARD_Y - 4.
        + finished_button
        + visible as f32 * (ROW_LINE + 2. * ITEM_Y)
}

fn board_list(lanes: Vec<Lane>, name: &str, a: &Around<'_>) -> El {
    let p = &a.s.palette;
    let state = a.s.window().panes.board.0.get(&a.pane);
    // The lane the arrows reached shows its ring only while the board holds
    // the keyboard.
    let cursor = super::ringed(&a.s, a.pane, state.and_then(|state| state.cursor));
    let board = state.and_then(|state| state.boards.get(a.agent));
    let later_open = board.is_some_and(|board| board.later);
    // Above the lanes, in the list's scrolling viewport, inside its gutters
    // and its padding at the end.
    let empty = rules::empty_board(&lanes, name).map(|empty| {
        let room = super::empty_room(a.pane, &list_key(a.pane), [2. * GUTTER, END]);
        super::empty(p, &KANBAN, &empty, room, |short| {
            words(short, 12.5, REGULAR, p.ink_3).wrap().py(CARD_Y)
        })
    });
    let pane = a.pane;
    let (mut height, mut lane_index) = (0., 0);
    // `rules::rows` yields one row for each lane, in order, and the heading
    // over the later lanes when there are any. Each is kept as what the list
    // needs to build it later, with the lane's place and no copy of the lane.
    let rows: Vec<_> = rules::rows(
        &lanes,
        a.s.fleet_model().now,
        a.s.zone(),
        later_open,
        cursor,
    )
    .into_iter()
    .map(|row| {
        let (key, body, estimate) = match row {
            BoardRow::Later { text, label } => (
                format!("board-rows-{pane}-later"),
                RowBody::Later { text, label },
                ROW_LINE + CARD_GAP,
            ),
            BoardRow::LaterLane {
                lane,
                text,
                reached,
            } => (
                row_key(pane, lane, true),
                RowBody::LaterLane { text, reached },
                12. * 1.6 + 10.,
            ),
            BoardRow::Lane { lane, reached } => {
                let saved = board.and_then(|board| board.open.get(&lane.id).copied());
                let open = rules::is_open(lane, a.rep, saved);
                let finished = board.is_some_and(|board| board.finished.contains(&lane.id));
                (
                    row_key(pane, lane, false),
                    RowBody::Lane {
                        open,
                        reached,
                        finished,
                    },
                    card_estimate(lane, a.width, open, finished),
                )
            }
        };
        height += estimate;
        let lane = lane_index;
        if !matches!(body, RowBody::Later { .. }) {
            lane_index += 1;
        }
        Row { key, lane, body }
    })
    .collect();
    // Rune takes one estimate for the entire list, not one per row.
    height += rows.len().saturating_sub(1) as f32 * CARD_GAP;
    let estimate = height / rows.len().max(1) as f32;
    let lanes = Rc::new(lanes);
    let rows = Rc::new(rows);
    let keys = Rc::clone(&rows);
    let (rep, width, tint, agent) = (a.rep, a.width, a.tint, a.agent.to_owned());
    let window = a.s.id();
    let list = col()
        .key(format!("board-rows-{pane}"))
        .role("list")
        .label(crate::views::Component::Board.title())
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            rows.len(),
            estimate,
            move |_: &App, i| keys[i].key.clone().into(),
            move |s: &App, i| {
                #[cfg(test)]
                crate::screen_tests::kept_rows::List::Board.built();
                // Rune builds a row later, with the app alone; the row
                // reads the window the list was drawn in.
                let s = InWindow::new(s, window);
                rows[i].build(
                    &lanes,
                    later_open,
                    // Put spacing inside the row so the virtual window does
                    // not mistake a viewport edge in a gap for missing rows.
                    if i + 1 < rows.len() { CARD_GAP } else { 0. },
                    &Around {
                        s,
                        pane,
                        agent: &agent,
                        tint,
                        rep,
                        width,
                    },
                )
            },
        )
        .virtual_overscan(0.0, 0.0);
    crate::ui::scroll_fade(
        col()
            .key(list_key(a.pane))
            .w_full()
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default()),
        FADE,
    )
    .child(
        col()
            .w_full()
            .px(GUTTER)
            .pb(END)
            .children(empty)
            .child(list),
    )
}

pub(super) fn item_colour(state: ItemState, on_you: bool, tint: Srgb, p: &Palette) -> Color {
    match rules::segment(state, on_you) {
        Segment::OnYou => p.ask,
        Segment::Done => tint.color(),
        Segment::Active => p.active_segment(tint),
        Segment::Blocked => p.ink_4,
        Segment::Pending => p.rule_2,
    }
}

fn segments(items: &[Item], tint: Srgb, p: &Palette) -> El {
    row()
        .h(4.)
        .w_full()
        .gap(S2)
        .children(rules::bar_items(items).map(|item| {
            el().grow(1.)
                .min_w(0.)
                .h_full()
                .radius(2.)
                .fill(item_colour(item.state, item.on_you(), tint, p))
        }))
}

fn board_summary(lanes: &[Lane], vertical: bool, tint: Srgb, p: &Palette) -> El {
    let caption = words(rules::CAPTION.to_ascii_uppercase(), 10.5, SEMIBOLD, p.ink_3).nowrap();
    let you =
        rules::summary_on_you(lanes).map(|text| words(text, 11.5, SEMIBOLD, p.ask_ink).nowrap());
    let lanes = lanes.iter().map(|lane| {
        let one = col()
            .min_w(0.)
            .gap(5.)
            .child(words(lane.title.clone(), 11.5, REGULAR, p.ink_2).truncate())
            .child(segments(&lane.items, tint, p));
        if vertical { one } else { one.grow(1.) }
    });
    if vertical {
        // The bottom lanes, not the caption or count, are cut if the column is short.
        col()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .gap(S8)
            .px(GUTTER)
            .py(CARD_Y)
            .child(caption)
            .children(you)
            .child(col().gap(S8).children(lanes))
    } else {
        row()
            .w_full()
            .grow(1.)
            .min_h(0.)
            .gap(STRIP_GAP)
            .px(GUTTER)
            .center_y()
            .child(caption)
            .child(
                row()
                    .grow(1.)
                    .min_w(0.)
                    .gap(STRIP_GAP)
                    .center_y()
                    .children(lanes),
            )
            .children(you)
    }
}

// Use a fixed line height to align titles and item text with their icons.
fn words(words: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(words.into())
        .font(TextStyle::new(size, weight).lh(size * 1.6))
        .rounded_lines()
        .color(color)
}

fn chevron(open: bool, p: &Palette) -> El {
    icon(
        if open { &CHEVRON_DOWN } else { &CHEVRON_RIGHT },
        LANE_ICON,
        p.ink_3,
    )
}

fn button(body: El, key: String, label: String, expanded: bool) -> El {
    body.key(key)
        .role("button")
        .label(label)
        .expanded(expanded)
        .focusable(true)
        .press_on_return()
        .no_focus_ring()
        .cursor(Cursor::Pointer)
}

fn later_head(text: String, label: String, open: bool, a: &Around<'_>) -> El {
    let p = &a.s.palette;
    let pane = a.pane;
    let agent = a.agent.to_owned();
    let window = a.s.id();
    button(
        row()
            .gap(LANE_ICON_GAP)
            .pt(CARD_GAP)
            .px(CARD_X)
            .h(ROW_LINE + CARD_GAP)
            .center_y(),
        format!("board-{pane}-later"),
        label,
        open,
    )
    .on_press(move |s: &mut App| {
        let board = state_for(s, window, pane, &agent);
        board.later = !board.later;
    })
    .child(chevron(open, p))
    .child(words(text, 12., SEMIBOLD, p.ink_2))
}

fn later_line(label: String, reached: bool, a: &Around<'_>) -> El {
    words(label.clone(), 12., REGULAR, a.s.palette.ink_2)
        .truncate()
        .label(label)
        .px(CARD_X)
        .py(S4)
        .radius(RADIUS_CARD)
        .border(
            1.,
            if reached {
                a.tint.color()
            } else {
                Color::TRANSPARENT
            },
        )
        .border_layout()
}

fn lane_card(lane: &Lane, open: bool, reached: bool, finished: bool, a: &Around<'_>) -> El {
    #[cfg(test)]
    {
        let built = &a.s.window().panes.board.1;
        built.set(built.get() + 1);
    }
    let p = &a.s.palette;
    let counts = rules::lane_counts(lane);
    // Without a box round the count, a wider gap keeps it apart from the
    // progress figure beside it.
    let counts = row()
        .gap(S10)
        .center_y()
        .children(counts.on_you.map(|count| needs_badge(count, p)))
        .child(words(counts.progress, 10.5, SEMIBOLD, p.ink_3).nowrap());
    let (counts_by_title, counts_by_bar) = if rules::counts_by_bar(a.width) {
        (None, Some(counts))
    } else {
        (Some(counts), None)
    };
    let pane = a.pane;
    let agent = a.agent.to_owned();
    let window = a.s.id();
    let id = lane.id.clone();
    let head = button(
        row()
            .gap(LANE_ICON_GAP)
            .pt(CARD_Y)
            .pb(S6)
            .px(CARD_X)
            .items_start(),
        lane_key(pane, lane),
        lane.title.clone(),
        open,
    )
    .on_press(move |s: &mut App| {
        state_for(s, window, pane, &agent)
            .open
            .insert(id.clone(), !open);
    })
    .child(row().h(ROW_LINE).center_y().child(chevron(open, p)))
    .child(
        text(lane.title.clone())
            .font(TextStyle::new(12.5, SEMIBOLD).lh(ROW_LINE))
            .color(p.ink)
            .grow(1.)
            .min_w(0.)
            .max_lines(2),
    )
    .children(counts_by_title.map(|counts| row().h(ROW_LINE).center_y().child(counts)));
    col()
        .radius(11.)
        .fill(p.sheet_2)
        // Reaching a lane changes only the colour of its existing border.
        .border(1., if reached { a.tint.color() } else { p.rule })
        .border_layout()
        .child(head)
        .child(
            row()
                .gap(S8)
                .ml(LANE_TEXT)
                .mr(CARD_X)
                .mb(CARD_Y)
                .center_y()
                .child(
                    el().grow(1.)
                        .min_w(0.)
                        .child(segments(&lane.items, a.tint, p)),
                )
                .children(counts_by_bar),
        )
        .children(open.then(|| {
            words(lane.status.clone(), 13., REGULAR, p.ink_2)
                .wrap()
                .mt(-2.)
                .ml(LANE_TEXT)
                .mr(CARD_X)
                .mb(6.)
        }))
        .children(open.then(|| lane_items(lane, finished, a)))
}

fn lane_items(lane: &Lane, finished: bool, a: &Around<'_>) -> El {
    let p = &a.s.palette;
    let pane = a.pane;
    let agent = a.agent.to_owned();
    let window = a.s.id();
    let id = lane.id.clone();
    let items = rules::lane_items(lane, finished);
    let gathered = items.finished_label.map(|label| {
        // Every lane has this button, so its spoken name says whose it is.
        button(
            row().gap(LANE_ICON_GAP).py(S4).center_y(),
            format!("board-{pane}-finished-{id}"),
            spoken::about(&label, &lane.title, sentences::Language::English),
            finished,
        )
        .on_press(move |s: &mut App| {
            rules::toggle_membership(&mut state_for(s, window, pane, &agent).finished, id.clone())
        })
        .child(
            row()
                .size(LANE_ICON, 18.)
                .center()
                .child(icon(&CHECK, 12., p.ink_4)),
        )
        .child(words(label, 12., REGULAR, p.ink_2))
    });
    let draw = |(i, item)| item_row(item, &format!("board-{pane}-{}-{i}", lane.id), &lane.id, a);
    col()
        .px(CARD_X)
        .pb(CARD_Y - 4.)
        .children(gathered)
        .children(
            (!items.finished.is_empty())
                .then(|| col().children(items.finished.into_iter().map(draw))),
        )
        .children(items.unfinished.into_iter().map(draw))
}

/// How many of a lane's items wait on the person: a bell and a count beside
/// the lane's progress, in the same type as the progress, with no box.
fn needs_badge(count: usize, p: &Palette) -> El {
    row()
        .h(18.)
        .gap(3.)
        .center_y()
        .child(icon(&BELL, 10., p.ink_2))
        .child(words(count.to_string(), 10.5, SEMIBOLD, p.ink_2).nowrap())
}

fn item_row(item: &Item, key: &str, lane: &str, a: &Around<'_>) -> El {
    let p = &a.s.palette;
    let item_id = item.id.as_deref();
    let item = rules::item_row_with(
        item,
        a.s.fleet_model().now,
        |id| {
            let ask = a.s.model.asks.iter().find(|ask| ask.id == id)?;
            Some(rules::HeldAsk {
                asked_by: (ask.agent != a.agent)
                    .then(|| a.s.agent(&ask.agent))
                    .flatten()
                    .map(|agent| agent.name.as_str()),
            })
        },
        |wait| {
            wait.agent
                .as_deref()
                .and_then(|id| a.s.agent(id))
                .or_else(|| {
                    a.s.model
                        .agents
                        .iter()
                        .find(|agent| agent.name.eq_ignore_ascii_case(&wait.on))
                })
        },
        |id| a.s.agent(id),
    );
    let done = item.mark == ItemMark::Done;
    let dot = || el().size(8., 8.).radius(4.);
    let glyph = match item.mark {
        ItemMark::Done => icon(&CHECK, 12., p.ink_4),
        ItemMark::OnYou => dot().fill(p.ask),
        ItemMark::Active => dot().fill(a.tint.color()),
        ItemMark::Blocked => dot().border(1.5, p.ink_3).border_layout(),
        ItemMark::Pending => dot().border(1.5, p.ink_4).border_layout(),
    };
    let meta = item.meta.map(|meta| item_meta(meta, key, a));
    // Where the item's chain of waits ends, under the wait's first step.
    let end = item.end.map(|end| {
        let key = format!("{key}-end");
        row()
            .min_w(0.)
            .gap(5.)
            .center_y()
            .pl(S4)
            .child(icon(&CORNER_DOWN_RIGHT, 11., p.ink_4).a11y_hidden())
            .child(item_meta(end, &key, a).min_w(0.).shrink())
            .key(key)
    });
    let mut title = row()
        .w_full()
        .items_start()
        .gap(LANE_ICON_GAP)
        .child(row().size(LANE_ICON, ROW_LINE).center().child(glyph))
        .child(
            text(item.text)
                .font(TextStyle::new(12.5, REGULAR).lh(ROW_LINE))
                .color(if done { p.ink_3 } else { p.ink })
                .grow(1.)
                .min_w(0.)
                .wrap(),
        );
    let mut expanded = false;
    if item.follow_up.is_some() {
        let (pane, window, agent) = (a.pane, a.s.id(), a.agent.to_owned());
        let note_key = match item_id {
            Some(id) => format!("board-note-{pane}-{agent}-{lane}-{id}"),
            None => format!("{key}-{}", item.text),
        };
        expanded =
            a.s.window()
                .panes
                .board
                .0
                .get(&pane)
                .and_then(|state| state.boards.get(a.agent))
                .and_then(|board| board.note.as_ref())
                == Some(&note_key);
        // The question below has its own button. Opening it must not toggle the note.
        title = title
            .key(note_key.clone())
            .role("button")
            .label(spoken::about(
                if expanded { "Hide note" } else { "Show note" },
                item.text,
                sentences::Language::English,
            ))
            .expanded(expanded)
            .focusable(true)
            .press_on_return()
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut App| {
                let board = state_for(s, window, pane, &agent);
                board.note = (board.note.as_ref() != Some(&note_key)).then(|| note_key.clone());
            });
    }
    let follow_up = item.follow_up.filter(|_| expanded).map(|note| {
        text(note)
            .key(format!("{key}-note"))
            .font(TextStyle::new(11.5, REGULAR).lh(11.5 * 1.6).italic())
            .rounded_lines()
            .color(p.ink_3)
            .wrap_anywhere()
    });
    let mut body = col().min_w(0.).py(ITEM_Y).child(title);
    if meta.is_some() || end.is_some() || follow_up.is_some() {
        body = body.child(
            col()
                .min_w(0.)
                .ml(LANE_ICON + LANE_ICON_GAP)
                .mt(5.)
                .gap(5.)
                .children(meta)
                .children(end)
                .children(follow_up),
        );
    }
    body
}

fn item_meta(meta: ItemMeta<'_>, key: &str, a: &Around<'_>) -> El {
    let p = &a.s.palette;
    let line = |icon: Option<El>, text: String, color| {
        row()
            .gap(5.)
            .center_y()
            .children(icon)
            .child(words(text, 11.5, REGULAR, color).truncate())
    };
    let quiet_icon = |glyph| Some(icon(glyph, 11., p.ink_3));
    match meta {
        ItemMeta::Answer { text, age, link } => answer_chip(text, age, link, false, key, a),
        ItemMeta::Kept { text, age, link } => answer_chip(text.into(), age, link, true, key, a),
        ItemMeta::Line { mark, text } => match mark {
            MetaMark::Due => line(None, text, p.ink_3),
            MetaMark::Overdue => line(None, text, p.danger),
            MetaMark::Ended => line(quiet_icon(&CHECK), text, p.ink_3),
            MetaMark::Removed => line(quiet_icon(&CIRCLE_MINUS), text, p.ink_3),
            MetaMark::Outside => line(quiet_icon(&EXTERNAL_LINK), text, p.ink_3),
            MetaMark::Ci => line(quiet_icon(&SETTINGS), text, p.ink_3),
            MetaMark::Agent(creature) => line(
                creature.map(|agent| avatar(&a.s, agent, 16.)),
                text,
                p.ink_2,
            ),
        },
    }
}

/// "Your answer" on the needs-you colour, for an item that waits on the
/// person, with the asker's name when another Alfonso asked; or, once the
/// person `kept` the question for later, "Parked for later" in quiet grey, as
/// it no longer waits on them now. When the wait names an ask the app
/// holds, a press opens that ask.
fn answer_chip(
    text: String,
    age: String,
    link: Option<rules::AnswerLink<'_>>,
    kept: bool,
    key: &str,
    a: &Around<'_>,
) -> El {
    let p = &a.s.palette;
    let (glyph, ink) = if kept {
        (&BOOKMARK, p.ink_2)
    } else {
        (&BELL, p.ask_ink)
    };
    let chip = row()
        .key(format!("{key}-answer"))
        .gap(5.)
        .px(S8)
        .py(S2)
        .center_y()
        .radius(99.);
    let chip = if kept {
        chip.fill(p.sheet_3)
    } else {
        chip.fill(p.ask_wash)
            .border(1., Color { a: 0.35, ..p.ask })
            .border_layout()
    };
    let chip = chip
        .child(icon(glyph, 11., ink))
        .child(words(text, 11.5, SEMIBOLD, ink).nowrap())
        .children(
            (!age.is_empty()).then(|| words(age, 11.5, SEMIBOLD, ink).nowrap().opacity(0.75)),
        );
    let chip = if let Some(link) = link {
        let (pane, ask) = (a.pane, link.ask.to_string());
        chip.role("button")
            .label(link.label)
            .focusable(true)
            .press_on_return()
            .no_focus_ring()
            .cursor(Cursor::Pointer)
            .child(icon(&CHEVRON_RIGHT, 10., ink))
            // The pane holds the keyboard, which goes back to it when the
            // dialog closes.
            .on_press(move |s: &mut App, tx: &mut Tx| {
                crate::ui::focus(tx, crate::holder::pane_key(pane));
                super::ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), &ask);
            })
    } else {
        chip
    };
    row().child(chip)
}

#[cfg(test)]
mod virtual_tests;
pub(crate) mod wait_scenes;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::holder::pane_key;
    use crate::palette::Theme;
    use crate::screen_tests::{click, labelled, offered, rect_of, settle, top_of, window_of};
    use crate::views::Component;
    use rune::Runtime;

    const LANE: &str = "Pickup planner";
    const ACTIVE: &str = "Sketch of the week and day pages, for phones first";
    const DONE: &str = "Real photos for the cakes";

    #[test]
    fn item_colours_tell_finished_active_blocked_pending_and_waiting_apart() {
        let p = Palette::of(&Theme::DEFAULT_LIGHT);
        let tint = Srgb::rgb(0x995c3a);
        let colour = |state, on_you| item_colour(state, on_you, tint, &p);
        assert_eq!(colour(ItemState::Done, false), tint.color());
        let active = colour(ItemState::Active, false);
        assert!(
            active.r > tint.color().r && active.g > tint.color().g && active.b > tint.color().b
        );
        assert_eq!(colour(ItemState::Blocked, false), p.ink_4);
        assert_eq!(colour(ItemState::Pending, false), p.rule_2);
        assert_eq!(colour(ItemState::Blocked, true), p.ask);
    }

    fn board_window(size: (f32, f32)) -> Runtime<App> {
        let mut rt = window_of(size);
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        rt.update(move |s, _| s.show_pane_alone(agent, Component::Board));
        settle(&mut rt, 3);
        rt
    }

    fn press(rt: &mut Runtime<App>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.);
    }

    #[test]
    fn a_press_folds_the_lane_and_unfolds_finished_items() {
        let mut rt = board_window((520., 900.));
        assert!(top_of(&rt, ACTIVE).is_some());
        assert!(top_of(&rt, DONE).is_none());
        let finished = offered(&rt, "3 finished").expect("finished items control");
        click(&mut rt, finished);
        assert!(top_of(&rt, DONE).unwrap() < top_of(&rt, ACTIVE).unwrap());
        assert!(offered(&rt, "Hide finished").is_some());
        let lane = labelled(&rt, LANE).expect("lane title control");
        click(&mut rt, lane);
        assert!(top_of(&rt, ACTIVE).is_none());
        assert!(top_of(&rt, DONE).is_none());
        press(&mut rt, Key::Enter);
        assert!(top_of(&rt, ACTIVE).is_some());
        assert!(top_of(&rt, DONE).is_some());
    }

    /// Prefrontal's sample waits on the board: one whose target was
    /// removed says so, never that the other Alfonso's part is done, and a
    /// chain's end shows under the wait it starts from.
    #[test]
    fn a_wait_whose_target_was_removed_says_so() {
        let mut rt = window_of((760., 900.));
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        rt.update(move |s, _| {
            wait_scenes::samples(s);
            s.show_pane_alone(agent, Component::Board);
        });
        settle(&mut rt, 3);
        assert!(
            top_of(&rt, "Theodore\u{2019}s part was removed \u{b7} 2h").is_some(),
            "the removed target isn't shown"
        );
        assert!(top_of(&rt, "Theodore\u{2019}s part is done \u{b7} 2h").is_none());
        assert!(
            top_of(&rt, "Theodore \u{b7} 2h").is_some(),
            "a chain's end isn't shown under its wait"
        );
    }

    /// The chip on an item that waits on the person opens the ask the wait
    /// names, and a wait that names an ask the app doesn't hold offers no
    /// press.
    #[test]
    fn a_press_on_your_answer_opens_the_ask_the_item_waits_on() {
        let waiting = |reference: String| Item {
            text: "An item".into(),
            state: ItemState::Blocked,
            wait: Some(alfonso_core::model::Wait {
                on: "you".into(),
                at: 0,
                reference: Some(reference),
                ended: false,
                ended_at: None,
                agent: None,
                name: None,
                removed: false,
                root: None,
                kept: false,
            }),
            eta: None,
            id: Some("first".into()),
            eta_from_wait: false,
            follow_up: Some("The private follow-up".into()),
        };
        let board = |item: Item| {
            let mut rt = window_of((760., 900.));
            let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
            rt.update(move |s, _| {
                let lane = Lane {
                    id: "lane".into(),
                    title: "A lane".into(),
                    status: "Waiting".into(),
                    items: vec![item],
                };
                s.model.boards.insert(agent.clone(), vec![lane].into());
                s.show_pane_alone(agent, Component::Board);
            });
            settle(&mut rt, 3);
            rt
        };
        const CHIP: &str = "Open the ask waiting on your answer";

        let ask = window_of((760., 900.)).state.model.asks[0].id.clone();
        let mut rt = board(waiting(format!("ask:{ask}")));
        assert!(rt.state.windows.first().dialog.is_none());
        assert!(top_of(&rt, "The private follow-up").is_none());
        assert!(top_of(&rt, "Your answer").is_some());
        let chip = labelled(&rt, CHIP).expect("the chip");
        click(&mut rt, chip);
        assert!(
            matches!(&*rt.state.windows.first().dialog, Some(crate::dialog::Dialog::Ask(opened)) if opened.id == ask),
            "the ask did not open"
        );

        let rt = board(waiting("ask:not-held".into()));
        assert!(top_of(&rt, "Your answer").is_some());
        assert!(labelled(&rt, CHIP).is_none());
    }

    #[test]
    fn a_short_window_uses_the_strip_and_a_tall_window_uses_full_lanes() {
        let short = board_window((760., 170.));
        let sheet = rect_of(&short, &pane_key(2)).unwrap();
        assert!(sheet[3] < 110.);
        assert!(top_of(&short, "BOARD").is_some());
        assert!(top_of(&short, "3 on you").is_some());
        assert!(top_of(&short, LANE).is_some());
        assert!(labelled(&short, LANE).is_none());
        assert!(top_of(&short, ACTIVE).is_none());
        let tall = board_window((520., 900.));
        assert!(labelled(&tall, LANE).is_some());
        assert!(top_of(&tall, ACTIVE).is_some());
        assert!(top_of(&tall, "3 on you").is_none());
    }

    #[test]
    fn the_lane_cursor_opens_later_and_toggles_finished_items_from_the_keyboard() {
        let mut rt = board_window((520., 900.));
        rt.update(|s, tx| {
            let agent = crate::rail::order(&s.model, None)[0].id.clone();
            let now = s.fleet_model().now;
            let lanes = s.model.boards.get_mut(&agent).unwrap();
            let mut lane = lanes[0].clone();
            lane.id = "future".into();
            lane.title = "Future work".into();
            for item in &mut lane.items {
                if item.state != ItemState::Done {
                    item.state = ItemState::Blocked;
                    item.eta_from_wait = true;
                    item.eta = Some(now + 172_800_000);
                }
            }
            lanes.insert(0, lane);
            tx.focus(pane_key(2), false);
        });
        rt.frame(0.);
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        let lanes = rules::lanes_for(&rt.state.model, &agent).unwrap();
        let rows = rules::rows(&lanes, rt.state.model.now, rt.state.zone(), false, None);
        assert!(
            matches!(rows[rows.len() - 2], BoardRow::Later { ref label, .. } if label == "Later, 1 lane")
        );
        assert!(
            matches!(rows.last(), Some(BoardRow::LaterLane { lane, .. }) if lane.title == "Future work")
        );
        press(&mut rt, Key::End);
        assert!(labelled(&rt, "Later, 1 lane").is_some());
        press(&mut rt, Key::Enter);
        press(&mut rt, Key::Down);
        assert!(labelled(&rt, "Future work").is_some());
        let later = labelled(&rt, "Later, 1 lane").expect("Later header");
        click(&mut rt, later);
        assert!(labelled(&rt, "Future work").is_none());
        press(&mut rt, Key::Home);
        press(&mut rt, Key::Text("f".into()));
        assert!(top_of(&rt, DONE).is_some());
        press(&mut rt, Key::Text("f".into()));
        assert!(top_of(&rt, DONE).is_none());
    }
}
