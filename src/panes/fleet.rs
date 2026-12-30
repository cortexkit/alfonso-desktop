//! One card for each Alfonso the window's rail list admits: the workspaces
//! and projects it chose, or the whole fleet.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use alfonso_core::model::{Agent, ItemState};
use alfonso_core::panes::chat_start;
use alfonso_core::panes::fleet::{
    self as rules, Band, BarTop, CardPart, CardRep, Running, Segment, WorkKind,
};
use rune::{Color, Cursor, El, GrowthSpec, Icon, Key, KeyEvent, Mods, ScrollSpec, TextStyle, Tx};
use rune::{col, el, row, text};

use super::cache::{BarColours, StripBar, bar_strip};
use super::{Drawn, alfonso, board, notice, room};
use crate::holder::pane_key;
use crate::icons::{BELL, INBOX, SEARCH};
use crate::palette::{Palette, Srgb};
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{CAPTION, META, S2, S4, S6, S8, S10, S12, S24, STATE_TAG_HEIGHT, TEXT};
use crate::ui::{BOLD, REGULAR, SEMIBOLD, accent, avatar, icon, label};
use crate::views::Component;

pub(crate) mod archived;

const CARD_X: f32 = 12.;
// The column a card's row captions stand in, before the row's content.
const CAPTION_WIDTH: f32 = 44.;
// The gap between two kinds of running work.
const RUNNING_GAP: f32 = 14.;
const RUNNING_ICON: f32 = 12.;
const FADE: f32 = 18.;
const OVERSCAN: f32 = 0.0;
const CARD_EDGE: f32 = 1.;
const CREATURE: f32 = 46.;
/// How many lines a card may take to say why its Fonso's chat didn't start.
const REASON_LINES: usize = 4;
const NEEDS_MARK: f32 = 12.;
const NEEDS_GAP: f32 = 5.;
const NEEDS_TYPE: TextStyle = TextStyle::new(11.5, SEMIBOLD).lh(11.5 * super::LINE_HEIGHT);
const RUNNING_TYPE: TextStyle = TextStyle::new(12., REGULAR).lh(12. * super::LINE_HEIGHT);
const REPLY_TYPE: TextStyle = TextStyle::new(12.5, REGULAR).lh(12.5 * super::LINE_HEIGHT);
const STATUS_TYPE: TextStyle = TextStyle::new(14., REGULAR).lh(20.);
const COMPACT_STATUS_TYPE: TextStyle = TextStyle::new(13., REGULAR).lh(18.);
const INFO_ROW: f32 = 16.;

/// Each pane's focused row and archive pick, and what it last drew. Each
/// window keeps its own, in its `PaneViews`: a key pressed in one window
/// moves only that window's cursor.
#[derive(Default)]
pub struct State {
    /// The card the arrows reached in each pane, by its Alfonso's id, and
    /// the Alfonso the window followed then. Kept by id, not by place, so
    /// a card the rail's list now leaves out is reached by no key, and
    /// Return never opens the card that took its place.
    picks: HashMap<u64, (String, String)>,
    /// Layout reads are only available during drawing. Key handlers use the
    /// columns the last frame actually drew, not a fresh measurement.
    columns: RefCell<HashMap<u64, usize>>,
    archived: HashMap<u64, String>,
    archive_reveal: HashMap<u64, String>,
    archived_columns: RefCell<HashMap<u64, usize>>,
    delete_visible: RefCell<HashMap<u64, archived::DeleteVisibility>>,
    #[cfg(test)]
    built: std::cell::Cell<usize>,
}

impl State {
    /// Where the card the arrows reached in `pane` stands among `agents`,
    /// the cards shown now, while the window still follows `focus`.
    fn cursor(&self, pane: u64, focus: &str, agents: &[&Agent]) -> Option<usize> {
        let (was_focused, card) = self.picks.get(&pane)?;
        if was_focused != focus {
            return None;
        }
        agents.iter().position(|agent| agent.id == *card)
    }
}

/// The cards of the window's Fleet: the Alfonsos still at work that its
/// rail's list admits, most in need first.
fn shown(s: &App, which: impl Which) -> Vec<&Agent> {
    rules::shown(&s.model, &s.windows.get(which).rail_list)
}

fn open(s: &mut App, pane: u64, id: &str, tx: &mut Tx) {
    s.windows
        .get_mut(tx.window_key())
        .panes
        .fleet
        .picks
        .remove(&pane);
    s.show_alfonso(id, tx);
}

fn card_key(pane: u64, id: &str) -> String {
    format!("fleet-{pane}-card-{id}")
}

fn row_key(pane: u64, columns: usize, first: &str) -> String {
    format!("fleet-{pane}-row-{columns}-{first}")
}

/// The controls Tab stops at: those of the archived Fonsos' cards, which
/// stand under the fleet's own. The fleet's cards are the arrows'.
pub(super) fn archive_stops(s: &InWindow, pane: u64) -> Vec<super::stops::Stop> {
    let archives = archived::cards(s, s.id());
    let unread = s.data.archive_fleet.unread();
    if archives.is_empty() {
        // The page may say something else in place of its cards.
        let agents = shown(s, s.id());
        let replaced = rules::notice(s.model.source, agents.len(), &s.data.fleet, &s.data.link)
            .is_some()
            || agents.is_empty() && crate::rail::filter_answered(s, s.id());
        if replaced {
            return Vec::new();
        }
    }
    archived::stops(s, pane, &archives, unread)
}

pub fn pane(s: &InWindow, pane: u64) -> Option<Drawn> {
    let window = s.id();
    let agents = shown(s, s.id());
    let archives = archived::cards(s, s.id());
    if archives.is_empty()
        && let Some(words) =
            rules::notice(s.model.source, agents.len(), &s.data.fleet, &s.data.link)
    {
        return Some(notice(s, pane, Component::Fleet, words));
    }
    // Once the fleet has answered, a filter that leaves no card says so,
    // with a button that clears it.
    if agents.is_empty() && archives.is_empty() && crate::rail::filter_answered(s, window) {
        return Some(Drawn {
            recessed: false,
            column: None,
            body: crate::rail::no_matches(
                s,
                format!("fleet-{pane}-no-matches"),
                &format!("fleet-{pane}-clear-filters"),
            ),
            count: None,
            bare: false,
            trailing: None,
        });
    }
    let [w, h] = room(pane).unwrap_or_default();
    let unread = s.data.archive_fleet.unread();
    let active_height = if archives.is_empty() {
        h - if unread { archived::UNREAD_HEIGHT } else { 0. }
    } else {
        (h - 220.).max(236.)
    };
    let (columns, cw, ch) = rules::grid_fit(w, active_height, agents.len());
    s.window()
        .panes
        .fleet
        .columns
        .borrow_mut()
        .insert(pane, columns);
    let rep = CardRep::for_size(cw, ch);
    let indexed: HashMap<_, _> = s
        .model
        .agents
        .iter()
        .enumerate()
        .map(|(index, agent)| (agent.id.as_str(), index))
        .collect();
    // Keep this draw's order for layout, which builds a row after the pane
    // returns. One row reads only its slice, without sorting the fleet again.
    let order = Rc::new(
        agents
            .iter()
            .map(|agent| indexed[agent.id.as_str()])
            .collect::<Vec<_>>(),
    );
    let keys = order.clone();
    let rows = order.len().div_ceil(columns);
    // The card the arrows reached shows its ring only while the pane holds
    // the keyboard and keys led, and reports itself selected whenever the
    // pane holds the keyboard. Read here, not where a row is built, so the
    // pane is built again when either changes.
    let reached = s
        .window()
        .panes
        .fleet
        .cursor(pane, &s.window().focus, &agents);
    let cursor = super::ringed(s, pane, reached);
    let picked = super::selected(s, pane, reached);
    // The space between two rows of cards belongs to the row above it, and
    // the list itself has no gap. With no rows kept beyond the viewport,
    // Rune checks that the rows it built reach both edges of the viewport.
    // An edge that lies in a gap is inside no row, so Rune builds more rows,
    // checks again, and ends by building every row.
    let grid = col()
        .key(format!("fleet-rows-{pane}"))
        .role("list")
        .label(Component::Fleet.title())
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            rows,
            ch + rules::GRID_GAP,
            move |s: &App, r| row_key(pane, columns, &s.model.agents[keys[r * columns]].id).into(),
            move |s: &App, r| {
                #[cfg(test)]
                crate::screen_tests::kept_rows::List::Fleet.built();
                // Rune builds the rows in sight later, handing each the app.
                let s = &InWindow::new(s, window);
                let start = r * columns;
                let members = &order[start..(start + columns).min(order.len())];
                let below = if r + 1 < rows { rules::GRID_GAP } else { 0. };
                // A line of the list holds the cards that stand side by side.
                // Why a chat didn't start, on the cards of those that didn't.
                let reasons: Vec<Option<String>> = members
                    .iter()
                    .map(|&index| {
                        let start = s.data.chat_start(&s.model.agents[index].id)?;
                        chat_start::failed(start)
                            .then(|| chat_start::explanation(start).unwrap_or_default())
                    })
                    .collect();
                let cards: Vec<_> = members
                    .iter()
                    .zip(&reasons)
                    .map(|(&index, reason)| {
                        let agent = &s.model.agents[index];
                        match reason {
                            Some(reason) => rules::card_not_started(agent, reason),
                            None => rules::card(&s.model, agent, rep, cw),
                        }
                    })
                    .collect();
                let names: Vec<_> = cards.iter().map(|card| card.name).collect();
                let line = el().role("listitem").label(names.join(", "));
                let layout = RowLayout::measure(&cards, rep, [cw.max(0.), ch]);
                line.w_full().pb(below).child(
                    row().w_full().gap(rules::GRID_GAP).children(
                        members
                            .iter()
                            .zip(cards)
                            .enumerate()
                            .map(|(c, (&index, content))| {
                                let agent = &s.model.agents[index];
                                let at = Some(start + c);
                                let (selected, ringed) = (picked == at, cursor == at);
                                card(s, pane, agent, content, &layout, (selected, ringed))
                            }),
                    ),
                )
            },
        )
        // The viewport's rows mount in the scroll frame, so there is no
        // need to lay out the cards beyond it on every key press.
        .virtual_overscan(OVERSCAN, 0.0);
    Some(Drawn {
        recessed: false,
        column: None,
        body: crate::ui::scroll_fade(
            col()
                .key(format!("fleet-scroll-{pane}"))
                .w_full()
                .grow(1.)
                .min_h(0.)
                .scroll(ScrollSpec::default()),
            FADE.min(h / 2.),
        )
        .child(
            col()
                .w_full()
                .padding(rules::GRID_PAD)
                .children((!agents.is_empty() || archives.is_empty()).then_some(grid))
                .children(archived::group(
                    s,
                    pane,
                    w,
                    archives,
                    !agents.is_empty(),
                    unread,
                )),
        ),
        count: None,
        bare: true,
        trailing: None,
    })
}

pub fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    if archived::key(s, pane, ev, tx) {
        return true;
    }
    let agents = shown(s, tx.window_key());
    let own = s.windows.get(tx.window_key());
    let cursor = own.panes.fleet.cursor(pane, &own.focus, &agents);
    let (by, vertical) = match &ev.key {
        Key::Up => (-1, true),
        Key::Down => (1, true),
        Key::Left => (-1, false),
        Key::Right => (1, false),
        Key::Home => (isize::MIN, false),
        Key::End => (isize::MAX, false),
        Key::Text(letter) if letter == "k" => (-1, true),
        Key::Text(letter) if letter == "j" => (1, true),
        Key::Text(letter) if letter == "h" => (-1, false),
        Key::Text(letter) if letter == "l" => (1, false),
        Key::Enter => {
            if tx.focused().is_some_and(|key| key != pane_key(pane)) {
                return false;
            }
            if let Some(id) = rules::picked(&agents, cursor).map(str::to_owned) {
                open(s, pane, &id, tx);
            }
            return true;
        }
        _ => return false,
    };
    let columns = s
        .windows
        .get(tx.window_key())
        .panes
        .fleet
        .columns
        .borrow()
        .get(&pane)
        .copied()
        .unwrap_or(1);
    if let Some(next) = rules::step(cursor, agents.len(), columns, by, vertical) {
        let first = next / columns * columns;
        tx.scroll_into_view(row_key(pane, columns, &agents[first].id));
        let card = agents[next].id.clone();
        let own = s.windows.get_mut(tx.window_key());
        let focus = own.focus.clone();
        own.panes.fleet.picks.insert(pane, (focus, card));
    }
    true
}

struct RowLayout {
    size: [f32; 2],
    rep: CardRep,
    gap: f32,
    inset: f32,
    status_type: TextStyle,
    fit: rules::CardRow,
}

impl RowLayout {
    fn measure(cards: &[rules::Card<'_>], rep: CardRep, size: [f32; 2]) -> Self {
        let tile = rep == CardRep::Tile;
        let gap = if tile { S8 } else { S10 };
        let inset = if tile { CARD_X } else { rules::GRID_PAD };
        let status_type = if matches!(rep, CardRep::Card | CardRep::Rich) {
            STATUS_TYPE
        } else {
            COMPACT_STATUS_TYPE
        };
        let status_line = status_type.line_height;
        let edges = 2. * (inset + CARD_EDGE);
        let width = (size[0] - edges).max(0.);
        let space = rules::CardSpace {
            below_head: size[1] - edges - CREATURE,
            gap,
            foot_gap: S8,
            status_line,
            reply_line: REPLY_TYPE.line_height,
            reply_head: CAPTION.line_height + S4,
            bands: [S24, CAPTION.line_height, RUNNING_TYPE.line_height, INFO_ROW],
        };
        let fit = rules::fit_row(cards, rep, space, |words| {
            if words.is_empty() {
                return 0;
            }
            let (_, height) = rune::text::measure(words, &[], status_type, Some(width));
            (height / status_line).round() as usize
        });
        Self {
            size,
            rep,
            gap,
            inset,
            status_type,
            fit,
        }
    }
}

fn card(
    s: &InWindow,
    pane: u64,
    agent: &Agent,
    content: rules::Card<'_>,
    layout: &RowLayout,
    // Whether the card reports itself selected, and whether it draws the
    // ring (see `panes::selected` and `panes::ringed`).
    (selected, reached): (bool, bool),
) -> El {
    #[cfg(test)]
    {
        let built = &s.window().panes.fleet.built;
        built.set(built.get() + 1);
    }
    let p = &s.palette;
    let tint = accent(Some(agent), p);
    let wash = p.fleet_wash(agent);
    let RowLayout {
        size: [w, h],
        rep,
        gap,
        inset,
        status_type,
        ..
    } = *layout;
    let fit = &layout.fit;
    let tile = rep == CardRep::Tile;
    let big = matches!(rep, CardRep::Card | CardRep::Rich);
    let id = content.id.to_owned();
    let start = s.data.chat_start(&id);
    let pause = (start.is_none() && agent.paused.is_some() && s.data.moved_away(&id).is_none())
        .then(|| alfonso_core::panes::alfonso::pause_words(agent, s.shown_now(), s.zone()))
        .flatten();
    let stopped = (start.is_none() && pause.is_none())
        .then(|| s.stopped_by_error(&id))
        .flatten();
    // Narrow cards give the heading to the Fonso's name. What stopped the
    // chat matters more than the status it wrote before the failed turn.
    let below_head = w < 280.;
    let failed_words = stopped.map(|mark| mark.words(s.model.now, w >= 300.));
    let failed_line = || {
        let mark = stopped?;
        let words = failed_words.as_ref()?.clone();
        let line = if below_head {
            row()
                .h(STATE_TAG_HEIGHT)
                .center_y()
                .min_w(0.)
                .shrink()
                .role("label")
                .label(words.clone())
                .child(
                    text(words)
                        .font(s.kit.ty.text_small_medium)
                        .color(p.danger)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                        .a11y_hidden(),
                )
        } else {
            crate::ui::kit::tag(
                s,
                words,
                crate::ui::kit::Tone::State {
                    ink: p.danger,
                    dot: None,
                },
                None,
            )
        };
        Some(
            line.key(format!("fleet-{pane}-stopped-by-error-{id}"))
                .help(mark.help()),
        )
    };
    let activity = match start {
        Some(start) => {
            let ink = if chat_start::failed(start) {
                p.ink_2
            } else {
                p.ink_3
            };
            Some(
                text(chat_start::short(start))
                    .font(META)
                    .color(ink)
                    .min_w(0.)
                    .shrink()
                    .truncate(),
            )
        }
        None if stopped.is_some() => {
            if below_head {
                None
            } else {
                failed_line()
            }
        }
        None if pause.is_some() => pause.as_ref().filter(|_| !tile).map(|pause| {
            row()
                .h(STATE_TAG_HEIGHT)
                .center_y()
                .min_w(0.)
                .shrink()
                .child(
                    text(pause.line.clone())
                        .font(s.kit.ty.text_small_medium)
                        .color(p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                        .a11y_hidden(),
                )
        }),
        None => content
            .state
            .filter(|_| s.data.moved_away(&agent.id).is_none())
            .map(|state| alfonso::state_chip(s, agent, state)),
    };
    let name = alfonso::identity_lines(
        line(content.name, 14., BOLD, p.ink),
        line(content.place, 11., REGULAR, p.ink_3),
        content
            .badge
            .map(|count| alfonso::needs_badge(s, count))
            .into_iter()
            .chain(activity),
        3.,
    );
    let head = row()
        .center_y()
        .gap(S10)
        .min_w(0.)
        .child(avatar(s, agent, if tile { 34. } else { CREATURE }))
        .child(name);
    let height = status_type.line_height * fit.status_lines as f32;
    let words = || {
        text(content.status)
            .font(status_type)
            .color(if big { p.ink } else { p.ink_2 })
    };
    let status = (fit.status_lines > 0).then(|| {
        // Why its chat didn't start is all that such a card says, so nothing
        // below has to stay level with the row's other cards.
        if !tile && start.is_some_and(chat_start::failed) {
            return words().max_lines(REASON_LINES);
        }
        let status = words().h(height).min_h(height);
        if fit.status_lines == 1 {
            status.truncate()
        } else {
            status.max_lines(fit.status_lines)
        }
    });
    // The words of a stopped chat take the status's room, so that what
    // follows stays level with the other cards of the row.
    let status = match below_head.then(failed_line).flatten() {
        Some(line) => {
            let height = height.max(STATE_TAG_HEIGHT);
            Some(col().h(height).min_h(height).min_w(0.).child(line))
        }
        None => status,
    };
    let mut top = col()
        .min_h(0.)
        .shrink()
        .gap(gap)
        .child(head)
        .children(status);
    let mut bands = Band::ORDER.map(|_| None);
    let mut last = None;
    let mut foot = None;
    for part in content.parts {
        match part {
            CardPart::Cache(cache) => foot = Some(cache_row(cache, tint, p)),
            CardPart::LastReply(caption, reply) => last = Some((caption, reply)),
            part => {
                if let Some(band) = part.band() {
                    bands[band as usize] = Some(part_row(part, w, tint, p));
                }
            }
        }
    }
    for (band, content) in Band::ORDER.into_iter().zip(bands) {
        let height = fit.band(band);
        if height > 0. {
            top = top.child(content.unwrap_or_else(empty_band).h(height).min_h(height));
        }
    }
    if fit.reply_lines > 0 {
        let height = CAPTION.line_height + S4 + REPLY_TYPE.line_height * fit.reply_lines as f32;
        let reply = last.map_or_else(empty_band, |(caption, words)| {
            last_reply(caption, words, fit.reply_lines, p)
        });
        top = top.child(reply.h(height).min_h(height));
    }
    let card = col()
        .key(card_key(pane, &id))
        .size(w, h)
        .min_w(0.)
        .shrink()
        .role("button")
        .label(start.map_or_else(
            || {
                pause
                    .as_ref()
                    .map(|pause| pause.explanation())
                    .or(failed_words.as_deref())
                    .map_or_else(
                        || content.spoken.to_owned(),
                        |words| format!("{}, {words}", content.spoken),
                    )
            },
            |start| format!("{}, {}", content.spoken, chat_start::short(start)),
        ))
        .focusable(false)
        .focus_selected(selected)
        .cursor(Cursor::Pointer)
        .justify_between()
        .gap(S8)
        .padding(inset)
        .radius(14.)
        .linear_gradient(std::f32::consts::PI, [(0., wash), (0.55, p.sheet)])
        .border(CARD_EDGE, if reached { tint.color() } else { p.rule })
        .border_layout()
        .clip_rounded(14.)
        .on_press(move |s: &mut App, tx: &mut Tx| open(s, pane, &id, tx))
        .child(top)
        .children(foot);
    match pause {
        Some(pause) => card.help(pause.explanation().to_owned()),
        None => card,
    }
}

fn line(words: impl Into<String>, size: f32, weight: f32, ink: Color) -> El {
    text(words.into())
        .font(TextStyle::new(size, weight).lh(size * super::LINE_HEIGHT))
        .color(ink)
        .nowrap()
}

fn caption(words: &str, p: &Palette) -> El {
    text(words.to_uppercase())
        .font(CAPTION)
        .color(p.ink_3)
        .nowrap()
}

fn empty_band() -> El {
    el().a11y_hidden()
}

fn last_reply(words: &str, reply: String, lines: usize, p: &Palette) -> El {
    col()
        .gap(S4)
        .child(caption(words, p))
        .child(text(reply).font(REPLY_TYPE).color(p.ink_2).max_lines(lines))
}

/// The row of `part` in a card `w` points wide.
fn part_row(part: CardPart<'_>, w: f32, tint: Srgb, p: &Palette) -> El {
    let info = |words: &str, content| {
        row()
            .min_w(0.)
            .center_y()
            .gap(S10)
            .child(caption(words, p).w(CAPTION_WIDTH))
            .child(content)
    };
    match part {
        CardPart::Needs(words) => row().gap(S6).children(words.into_iter().map(|word| {
            row()
                .h(S24)
                .center_y()
                .min_w(0.)
                .shrink()
                .gap(NEEDS_GAP)
                .child(icon(&BELL, NEEDS_MARK, p.ink))
                .child(
                    text(word)
                        .font(NEEDS_TYPE)
                        .color(p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
        })),
        CardPart::Board(words, lanes) => info(
            words,
            row()
                .grow(1.)
                .min_w(0.)
                .gap(S8)
                .children(lanes.into_iter().map(|lane| {
                    row()
                        .grow(1.)
                        .min_w(0.)
                        .h(5.)
                        .items_start()
                        .gap(S2)
                        .children(lane.into_iter().map(|(segment, count)| {
                            el().grow(count as f32)
                                .min_w(0.)
                                .h(4.)
                                .radius(2.)
                                .fill(segment_colour(segment, tint, p))
                        }))
                })),
        ),
        CardPart::Running(words, kinds) => info(words, running(kinds, w, tint, p)),
        CardPart::Unreadable(words) => row()
            .h(INFO_ROW)
            .center_y()
            .child(line(words, 11.5, REGULAR, p.ink_3).truncate()),
        CardPart::LastReply(..) => {
            unreachable!("the reply only takes the space left by the other rows")
        }
        CardPart::Cache(_) => unreachable!("the cache footer anchors to the card's bottom"),
    }
}

/// The kinds of running work that fit whole in a card `w` points wide, then
/// "+3" for the work of the rest. The card cuts off what runs past its edge,
/// so nothing may.
fn running(kinds: Vec<Running>, w: f32, tint: Srgb, p: &Palette) -> El {
    // A card with rows, unlike a tile, keeps `GRID_PAD` inside its border.
    let room = w - 2. * (1. + rules::GRID_PAD) - CAPTION_WIDTH - S10;
    let wide = |words: &str| rune::text::measure(words, &[], TEXT, None).0.ceil();
    let (drawn, more) = rules::running_fit(
        &kinds,
        room,
        RUNNING_GAP,
        |kind| RUNNING_ICON + S4 + wide(&kind.words),
        wide,
    );
    let said = |words: String, ink| {
        text(words)
            .font(RUNNING_TYPE)
            .color(ink)
            .nowrap()
            .a11y_hidden()
    };
    row()
        .min_w(0.)
        .gap(RUNNING_GAP)
        .role("label")
        .label(rules::running_spoken(&kinds))
        .children(kinds.into_iter().take(drawn).map(|kind| {
            row()
                .center_y()
                .gap(S4)
                .child(icon(work_icon(kind.kind), RUNNING_ICON, tint.color()))
                .child(said(kind.words, p.ink_2))
        }))
        .children(more.map(|more| said(more, p.ink_3)))
}

fn segment_colour(segment: Segment, tint: Srgb, p: &Palette) -> Color {
    let (state, on_you) = match segment {
        Segment::Done => (ItemState::Done, false),
        Segment::Active => (ItemState::Active, false),
        Segment::OnYou => (ItemState::Blocked, true),
        Segment::Blocked => (ItemState::Blocked, false),
        Segment::Pending => (ItemState::Pending, false),
    };
    board::item_colour(state, on_you, tint, p)
}

fn cache_row(cache: rules::Cache<'_>, tint: Srgb, p: &Palette) -> El {
    let colours = BarColours::new(p);
    let (each, bars) = rules::mini_bars(
        cache.turns,
        cache.bars_width,
        rules::FOOT,
        rules::spec_of_turn,
        |bar| bar.size,
    );
    let used = each * bars.len() as f32 + rules::MINI_GAP * bars.len().saturating_sub(1) as f32;
    let bars = bar_strip(
        bars.into_iter().map(|(bar, height)| StripBar {
            width: each,
            height,
            cached_share: bar.share,
            top: match bar.top {
                BarTop::New => colours.new,
                BarTop::Partial => colours.part,
                BarTop::Bust => colours.bad,
            },
        }),
        rules::MINI_GAP,
        rules::FOOT,
        colours.ok,
    );
    let bars = if cache.context.is_none() {
        // Without context figures, keep the chart and its rate together at
        // the start rather than stretching the strip across the spare room.
        bars.max_w(used)
    } else {
        bars
    };
    row()
        .items_end()
        .gap(S12)
        .min_w(0.)
        .child(
            row()
                .grow(1.)
                .min_w(0.)
                .h(rules::FOOT)
                .items_end()
                .gap(S8)
                .child(bars)
                .child(crate::ui::said_as_shown(
                    line(cache.hit.clone(), 11., SEMIBOLD, p.ink_2),
                    &cache.hit,
                )),
        )
        .children(cache.context.map(|context| {
            col()
                .w(92.)
                .gap(S6)
                .child(
                    row()
                        .items_end()
                        .gap(3.)
                        .child(label(context.used, 12., SEMIBOLD, p.ink))
                        .child(label(context.window, 11., REGULAR, p.ink_3)),
                )
                .child(
                    el().w_full().h(5.).radius(2.5).fill(p.sheet_3).child(
                        el().w_frac(context.fill)
                            .h_full()
                            .radius(2.5)
                            .fill(tint.color()),
                    ),
                )
        }))
}

fn work_icon(kind: WorkKind) -> &'static Icon {
    match kind {
        WorkKind::Mason => &ASTERISK,
        WorkKind::Sidekick => &SEARCH,
        WorkKind::Consult => &INBOX,
        WorkKind::Campaign => &LAYERS,
    }
}

// Lucide's two work marks that no other Rune pane draws.
static ASTERISK: Icon = Icon {
    name: "asterisk",
    view: 24.,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M12 6v12M17.2 9 6.8 15M6.8 9l10.4 6"/></g>"#,
};
static LAYERS: Icon = Icon {
    name: "layers",
    view: 24.,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 2 10 5-10 5L2 7zM2 12l10 5 10-5M2 17l10 5 10-5"/></g>"#,
};

#[cfg(test)]
mod tests;
