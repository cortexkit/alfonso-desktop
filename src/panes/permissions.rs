//! Draw core's groups of standing permissions and their workers' disclosure.

use std::collections::{BTreeSet, HashMap};
use std::mem;
use std::rc::Rc;

use alfonso_core::model::Model;
use alfonso_core::panes::empty::Empty;
use alfonso_core::panes::permissions::display::Query;
use alfonso_core::panes::permissions::everywhere::asked::{Asked, Shown as SignedRows};
use alfonso_core::panes::permissions::everywhere::{
    self, Asks, ConfirmAll, Everywhere, RowId, Standing,
};
use alfonso_core::panes::permissions::{
    self as rules, About, HolderGroup, Notice, Row, SharedRow, View, WorkersSection,
};
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::permissions::{Grant, Holder, Identity, Permissions};
use rune::{Cursor, El, GrowthSpec, Icon, Key, KeyEvent, LiveRegion, Mods, Tx, col, el, row};

use super::device_approvals::button_face;
use super::room_list::{END, scroll, step_key, words};
use super::{Drawn, GUTTER, LINE_HEIGHT, note, notice, room};
use crate::dialog::details::PermissionsPress;
use crate::icons;
use crate::palette::Palette;
use crate::shown::Shown;
use crate::source::Data;
use crate::source::screen_reader::{self, Target};
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{
    BORDER_LINE, CONTROL_REGULAR, META, PERMISSION_NARROW, PERMISSION_TILE, S2, S4, S6, S8, S12,
    S16, TEXT, TITLE,
};
use crate::ui::{REGULAR, SEMIBOLD, avatar, icon};
use crate::views::{Component, Node, NodeView};

pub(crate) mod cards;
pub(crate) mod details;
pub(crate) mod elsewhere;
pub(crate) mod elsewhere_scenes;
pub(crate) mod everywhere_scenes;
#[cfg(test)]
tests_in! { panes: mod everywhere_sign_tests; }
#[cfg(test)]
tests_in! { panes: mod everywhere_tests; }
pub(crate) mod history;
#[cfg(test)]
tests_in! { panes: mod lines_tests; }
pub(crate) mod removal_note;
mod restored;
pub(crate) mod scenes;
mod search;
mod shared;
mod unpaired;

/// A list refresh can put another permission at the same position before
/// the next key press. Only a shared permission has a stable record identity
/// across changes to its computers' answers.
#[derive(PartialEq, Eq)]
enum Selection {
    Shared(Identity),
    Individual(Box<Grant>),
}

impl Selection {
    fn is(&self, grant: &Grant) -> bool {
        match self {
            Self::Shared(id) => grant.identity().as_ref() == Some(id),
            Self::Individual(held) => **held == *grant,
        }
    }
}

impl From<Grant> for Selection {
    fn from(grant: Grant) -> Self {
        match grant.identity() {
            Some(id) => Self::Shared(id),
            None => Self::Individual(Box::new(grant)),
        }
    }
}

/// The fold and each pane's cursor and unfolded rows. Each window keeps its
/// own, in its `PaneViews`, so folding the workers in one window leaves
/// another's open.
#[derive(Default)]
pub struct State {
    history: history::State,
    queries: HashMap<u64, rune::TextEdit>,
    workers: rules::Workers,
    cursor: HashMap<u64, Option<usize>>,
    reached: HashMap<u64, Selection>,
    /// The row of another computer each pane's keyboard is on. `cursor` then
    /// names none: it counts this computer's rows alone, so that another
    /// computer's answer never moves it.
    there: HashMap<u64, elsewhere::Reached>,
    drawn_there: elsewhere::Drawn,
    /// The panes whose list has room for one more view under its last row, so
    /// that a list too short to scroll can still keep a row in its place.
    kept: BTreeSet<u64>,
    /// The panes whose cursor was put on its row by another row's line
    /// about it. The row then shows as reached after a click, too, or the
    /// person couldn't tell which one the line meant.
    led: BTreeSet<u64>,
    /// Settings for showing signing controls in design samples, which have
    /// no live connection.
    everywhere: Everywhere,
    /// What a picture's dialog says for each row that has one, with the Fonso
    /// a "no" is for.
    signed: Vec<(RowId, SignedRows, Option<String>)>,
    #[cfg(test)]
    built: std::cell::Cell<usize>,
}

impl State {
    fn filter(&self, pane: u64) -> Option<&str> {
        self.queries
            .get(&pane)
            .map(|q| q.text.trim())
            .filter(|q| !q.is_empty())
    }

    /// A picture's dialog for the rows `pressed`; none for rows it has
    /// nothing to say of.
    pub(crate) fn sample_asked(&self, asks: Asks, pressed: &[RowId]) -> Option<Asked> {
        let rows = self.signed.iter().filter(|(id, ..)| pressed.contains(id));
        let lets = rows.clone().find_map(|(.., fonso)| fonso.clone());
        let records: Vec<_> = rows.map(|(_, signed, _)| signed.clone()).collect();
        (!records.is_empty()).then(|| Asked::sample(asks, records, lets, 0, None))
    }

    /// Pane `pane`'s cursor, unless the row now in its place is not the
    /// permission it reached. `alfonso` is the Alfonso of the pane's group.
    fn cursor(&self, held: &Permissions, alfonso: Option<&str>, pane: u64) -> Option<usize> {
        let at = self.cursor.get(&pane).copied().flatten()?;
        let now = rules::picked(held, alfonso, self.workers, Some(at))?;
        self.reached.get(&pane)?.is(&now).then_some(at)
    }

    /// Puts pane `pane`'s cursor on `at`, the permission `grant`.
    fn reach(&mut self, pane: u64, at: Option<usize>, grant: Option<Grant>) {
        self.cursor.insert(pane, at);
        self.there.remove(&pane);
        self.led.remove(&pane);
        if let Some(grant) = grant {
            self.reached.insert(pane, grant.into());
        } else {
            self.reached.remove(&pane);
        }
    }

    /// Puts pane `pane`'s cursor on `row`, of whichever computer.
    fn reach_row(&mut self, pane: u64, row: elsewhere::Row) {
        match row.machine {
            None => self.reach(pane, Some(row.index), Some(row.grant)),
            Some(machine) => {
                self.reach(pane, None, None);
                let row = row.grant.into();
                self.there.insert(pane, elsewhere::Reached { machine, row });
            }
        }
    }

    /// Puts pane `pane`'s cursor on `grant` of the paired computer `machine`
    /// for a picture, whose pane holds no keyboard.
    fn reach_there(&mut self, pane: u64, machine: &str, grant: Grant) {
        self.reach(pane, None, None);
        let reached = elsewhere::Reached {
            machine: machine.to_owned(),
            row: grant.into(),
        };
        self.there.insert(pane, reached);
        self.led.insert(pane);
    }
}

/// The space between two rows of the list.
const GAP: f32 = 8.;
/// The icon at the start of a permission: its service's logo, or the icon of
/// the kind of thing it is about, also used in a holder’s heading.
const MARK: f32 = 16.;
#[cfg(test)]
const MARKED: f32 = crate::ui::scale::PERMISSION_TILE + S12;
/// The picture before a holder's name, large enough to tell one Fonso from
/// another, and the heading's height with it.
const HOLDER_FACE: f32 = 20.;
/// The widest the list's rows grow: in a wider pane they stand in a
/// centred column this wide, so a card's lines stay short enough to read
/// across, while the pane's title keeps to its edge.
const COLUMN: f32 = 980.;
/// The common card’s unwrapped head: title and scope, with the date beside
/// them, plus padding and borders. A jump to a distant card starts from this height.
const CARD_LINE_HEIGHT: f32 = TITLE.line_height + S2 + TEXT.line_height + 2. * (S12 + BORDER_LINE);

/// One row of the list, in the order it is drawn.
enum Line {
    Restored(restored::Card),
    /// What the page says of a module whose permissions couldn't be read.
    Missing(String),
    /// The offer to confirm every permission that waits, over the first
    /// holder.
    ConfirmAll(ConfirmAll),
    /// A holder's name over its cards. Two holders can show the same name,
    /// so `occurrence` counts them for the row's key. `first` marks the
    /// list's first line, which stands closer to the pane's title.
    Holder {
        name: String,
        agent: Option<String>,
        /// The icon in place of a Fonso's avatar, by what kind of holder it is.
        mark: &'static Icon,
        everyone: bool,
        occurrence: usize,
        first: bool,
    },
    /// One virtual row for the permission and its linked actions.
    Card {
        first: usize,
        len: usize,
    },
    /// A removal whose row left the list, under its holder's cards.
    Notice(Notice),
    /// The heading that folds and unfolds the workers' permissions.
    Workers(WorkersSection),
    /// A closing note, such as that the list may be out of date.
    Note(&'static str),
    /// What the list says when it is empty.
    Empty(Empty),
    /// That the one Fonso whose permissions it shows has none.
    Nothing(String),
}

/// One draw's rows. The list builds a row only when it comes into sight,
/// after the pane has returned, so the rows are kept here for those builds.
struct ListRows {
    lines: Vec<Line>,
    cards: Vec<Row>,
    /// The identity of each shared row that couldn't be read completely,
    /// by its place in `cards`: its card carries none.
    flagged: HashMap<usize, Identity>,
    width: f32,
    query: Query,
    /// The width and height an empty list's look may fill.
    room: Option<[f32; 2]>,
}

impl ListRows {
    /// The identity of the shared permission on card `at`; none for an
    /// ordinary one.
    fn identity(&self, at: usize) -> Option<&Identity> {
        match &self.cards[at].shared {
            Some(SharedRow::Card(card)) => Some(&card.identity),
            Some(SharedRow::Flagged) => self.flagged.get(&at),
            None => None,
        }
    }

    /// The other computer that card `at` comes from; none for this one.
    fn machine(&self, at: usize) -> Option<&str> {
        self.cards[at].there.as_ref().map(|place| &*place.machine)
    }

    /// The shared card on card `at`, when it could be read completely.
    fn shared(&self, at: usize) -> Option<&rules::Card> {
        match &self.cards[at].shared {
            Some(SharedRow::Card(card)) => Some(card),
            _ => None,
        }
    }

    /// What a control of card `at` does, in words. The holder stands in the
    /// heading and the row's name, so a button says it only where another
    /// holder has the same permission and two buttons would sound alike.
    fn action_name(&self, at: usize, line: &rules::display::Line<'_>, caption: &str) -> String {
        let item = &self.cards[at];
        let name = line.action_name(caption);
        let alike = self.cards.iter().any(|other| {
            other.holder != item.holder
                && other.subject == item.subject
                && other.scope == item.scope
        });
        if alike {
            format!("{name}, {}", item.holder)
        } else {
            name
        }
    }
}

fn viewport(pane: u64) -> String {
    format!("permissions-{pane}")
}

fn card_key(pane: u64, index: usize) -> String {
    format!("permission-{pane}-{index}")
}

fn card_row_key(pane: u64, module: &str, id: &str) -> String {
    format!("permission-row-{pane}-{module:?}-{id:?}")
}

impl Line {
    fn key(&self, rows: &ListRows, pane: u64, index: usize) -> String {
        match self {
            Self::Missing(_) => format!("permission-missing-{pane}-{index}"),
            Self::Restored(card) => card.key(pane),
            Self::ConfirmAll(_) => format!("permission-confirm-all-{pane}"),
            Self::Holder {
                name, occurrence, ..
            } => {
                format!("permission-holder-{pane}-{occurrence}-{name}")
            }
            Self::Card { first: at, .. } => match (&rows.cards[*at].there, rows.identity(*at)) {
                (Some(place), _) => elsewhere::row_key(pane, &place.machine, &place.grant),
                (None, Some(identity)) => shared::row_key(pane, identity),
                (None, None) => {
                    let item = &rows.cards[*at];
                    card_row_key(pane, &item.id.module, &item.id.id)
                }
            },
            Self::Notice(notice) => shared::notice_key(pane, &notice.identity),
            Self::Workers(_) => format!("permission-workers-row-{pane}"),
            Self::Note(_) | Self::Empty(_) | Self::Nothing(_) => note_key(pane, index),
        }
    }

    /// How a revoke of the card's permission is going, for a card that
    /// shows it; none for any other line. A shared card says how the last
    /// send for it went; its summary says the rest.
    fn status<'a>(&self, rows: &'a ListRows) -> Option<&'a str> {
        match self {
            Self::Card { first: at, .. } => match rows.shared(*at) {
                Some(shared) => shared.message,
                None => rows.cards[*at].status.as_deref(),
            },
            _ => None,
        }
    }

    /// The row's name for a screen reader, from the words it shows.
    fn spoken(&self, rows: &ListRows) -> String {
        match self {
            Self::Missing(line) => line.clone(),
            Self::Restored(card) => card.words.clone(),
            Self::ConfirmAll(confirm) => confirm.line.clone(),
            Self::Holder { name, .. } => name.clone(),
            Self::Card { first: at, .. } => rows.cards[*at].name(),
            Self::Notice(notice) => notice.spoken(),
            Self::Workers(workers) => workers.label.clone(),
            Self::Note(line) => (*line).to_owned(),
            Self::Empty(empty) => empty.spoken(),
            Self::Nothing(line) => line.clone(),
        }
    }

    fn estimate(&self, rows: &ListRows) -> f32 {
        let line = 2. + 11.5 * LINE_HEIGHT;
        match self {
            Self::Missing(_) => 12. * LINE_HEIGHT,
            Self::Restored(_) => 2. * S12 + 2. * 18. + S8 + CONTROL_REGULAR,
            Self::ConfirmAll(_) => 2. * S8 + CONTROL_REGULAR,
            Self::Holder { first, .. } => (if *first { S6 } else { S8 }) + HOLDER_FACE,
            Self::Card { first: at, len } => {
                let item = &rows.cards[*at];
                let lines = match &item.shared {
                    Some(SharedRow::Card(card)) => {
                        1 + usize::from(card.incomplete)
                            + usize::from(card.note.is_some())
                            + usize::from(card.message.is_some())
                    }
                    Some(SharedRow::Flagged) => 1 + usize::from(item.status.is_some()),
                    None => usize::from(item.status.is_some()),
                } + usize::from(matches!(
                    item.standing,
                    Some(
                        Standing::No
                            | Standing::NoLocked
                            | Standing::NoThere { .. }
                            | Standing::Stopped { .. }
                    )
                ));
                let below = rows.width < PERMISSION_NARROW;
                let date = |row: &Row| {
                    if below && row.date.is_some() {
                        META.line_height + S2
                    } else {
                        0.
                    }
                };
                let extras = &rows.cards[*at + 1..*at + *len];
                let extra_height =
                    |row| PERMISSION_TILE.max(2. * S4 + TEXT.line_height + date(row));
                CARD_LINE_HEIGHT
                    + date(item)
                    + lines as f32 * (TEXT.line_height + S2)
                    + if extras.is_empty() {
                        0.
                    } else {
                        BORDER_LINE
                            + S8
                            + META.line_height
                            + S6
                            + extras.iter().map(extra_height).sum::<f32>()
                    }
            }
            Self::Notice(_) => 2. * S8 + (12.5 + 12.) * LINE_HEIGHT + 2. * line,
            Self::Workers(_) => 12. + 12. * LINE_HEIGHT,
            Self::Note(_) | Self::Empty(_) | Self::Nothing(_) => {
                2. * super::NOTE_Y + 12.5 * LINE_HEIGHT
            }
        }
    }

    /// Known row heights let the list place a jump directly. Long or unusual
    /// text still uses its measured height.
    fn known_height(&self, rows: &ListRows) -> Option<f32> {
        match self {
            Self::Holder { name, .. }
                if cards::plain_line_fits(name, TEXT, rows.width - HOLDER_FACE - S6) =>
            {
                Some(self.estimate(rows))
            }
            Self::Card { first, len } => {
                cards::known_height(&rows.cards[*first..*first + *len], rows.width)
            }
            _ => None,
        }
    }

    fn build(&self, rows: &ListRows, s: &App, window: WindowId, pane: u64) -> El {
        let p = &s.palette;
        match self {
            Self::Restored(card) => card.draw(s, pane),
            Self::Missing(missing) => row()
                .items_start()
                .min_w(0.)
                .gap(S6)
                .child(el().pt(S2).child(icon(&icons::INFO, 12., p.ink_4)))
                .child(
                    words(missing, 12., REGULAR, p.ink_3)
                        .grow(1.)
                        .min_w(0.)
                        .wrap(),
                ),
            Self::ConfirmAll(confirm) => shared::confirm_all(confirm, pane, p),
            Self::Holder {
                name,
                agent,
                mark,
                everyone,
                occurrence,
                first,
            } => {
                let known = agent.as_deref().and_then(|id| s.agent(id));
                let face = match known {
                    Some(agent) => avatar(s, agent, HOLDER_FACE)
                        .key(format!(
                            "permission-holder-avatar-{pane}-{occurrence}-{name}"
                        ))
                        .a11y_hidden(),
                    None if *everyone => crate::ui::faces::everyone(s, HOLDER_FACE),
                    None => row()
                        .size(HOLDER_FACE, HOLDER_FACE)
                        .shrink_by(0.)
                        .center()
                        .a11y_hidden()
                        .child(icon(mark, MARK, p.ink_3)),
                };
                el().pt(if *first { S6 } else { S8 }).child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .items_start()
                        .gap(S6)
                        .child(face)
                        .child(
                            row()
                                .min_w(0.)
                                .shrink()
                                .min_h(HOLDER_FACE)
                                .center_y()
                                .child(
                                    words(name, 12., SEMIBOLD, p.ink_2)
                                        .min_w(0.)
                                        .shrink()
                                        .wrap_anywhere(),
                                ),
                        ),
                )
            }
            Self::Card { first, len } => {
                #[cfg(test)]
                {
                    let built = &s.windows.get(window).panes.permissions.built;
                    built.set(built.get() + 1);
                }
                card(rows, s, window, pane, *first, *len)
            }
            Self::Notice(notice) => shared::notice(notice, p),
            Self::Workers(workers) => workers_heading(workers, pane, p),
            Self::Note(line) => note(line, p),
            Self::Nothing(line) => note(line, p),
            Self::Empty(empty) => {
                super::empty(p, &icons::SHIELD_CHECK, empty, rows.room, |short| {
                    note(short, p)
                })
            }
        }
    }
}

fn note_key(pane: u64, index: usize) -> String {
    format!("permission-note-{pane}-{index}")
}

/// The notice over the list for a revoke cingulate saved to apply later. Its
/// words are a status, so a screen reader announces them when they appear.
fn saved_notice(line: &str, pane: u64, at: usize, p: &Palette) -> El {
    row()
        .w_full()
        .max_w(COLUMN + 2. * GUTTER)
        .min_w(0.)
        .items_start()
        .gap(S6)
        .px(GUTTER)
        .pb(GAP)
        .child(
            el().pt(S2)
                .child(icon(&icons::INFO, 12., p.ink_3))
                .a11y_hidden(),
        )
        .child(
            rune::text(line)
                .font(TEXT)
                .color(p.ink_2)
                .key(format!("permission-saved-{pane}-{at}"))
                .role("status")
                .live_region(LiveRegion::Polite)
                .grow(1.)
                .min_w(0.)
                // A computer's name can be one long word.
                .wrap_anywhere(),
        )
}

fn mail_connections(data: &Data) -> rules::Connections<'_> {
    if data.permissions.has_gmail()
        && !data.connections.failed
        && let Some(here) = data.project_computers.this_computer()
        && let Some(overview) = data.connections.overview.as_ref()
    {
        return rules::Connections::from_overview(here, overview);
    }
    rules::Connections::default()
}

/// Draws the standing permissions on this computer, or, in an Alfonso's
/// group, only those that Alfonso and its workers hold.
pub fn pane(s: &InWindow, pane: u64) -> Option<Drawn> {
    history::pane(s, pane)
}

/// Whether Tab steps through the page's own controls before it leaves the
/// pane: the place, its history tabs, or the controls on a held list.
pub(crate) fn tabs_through(s: &App, window: WindowId) -> bool {
    s.view_of(window).id == "Permissions"
        || history::offered(s)
        || s.data
            .permissions
            .inventory
            .as_ref()
            .is_some_and(|list| list.restored.is_some() || list.shown().next().is_some())
        || s.data.permissions_elsewhere().iter().any(|computer| {
            computer
                .held
                .inventory
                .as_ref()
                .is_some_and(|list| list.restored.is_some() || list.shown().next().is_some())
        })
        || (s.data.permissions.inventory.is_some() && unpaired::has_computers(s))
}

fn view_now(s: &App, window: WindowId, pane: u64, reached: Option<(usize, usize)>) -> View {
    let state = &s.windows.get(window).panes.permissions;
    let held = &s.data.permissions;
    let alfonso = allowed_fonso(s, window, pane);
    let others = elsewhere::Others::of(s);
    let there = others.there();
    let computers = (held.needs_computer_names() || !there.is_empty())
        .then(|| super::projects::computer_labels(s));
    rules::elsewhere::view(
        &rules::elsewhere::Here {
            held,
            removals: &s.data.permission_removals,
            // Only another computer's list needs this one told apart.
            machine: (!there.is_empty())
                .then(|| s.data.project_computers.this_computer())
                .flatten(),
            everywhere: Some(&state.everywhere),
        },
        &there,
        &s.model,
        rules::Shown {
            alfonso,
            names: &s.data.module_names,
            computers: computers.as_ref(),
            called: &s.data.machines(),
            connections: mail_connections(&s.data),
            // Only a line about a module's last read names the computer. Read
            // nothing of the connections otherwise, so that one lost or won
            // back doesn't build the pane again.
            computer: held
                .inventory
                .as_ref()
                .filter(|inventory| {
                    inventory.catalog_incomplete
                        || (!inventory.last_read.is_empty()
                            && !s.data.links.paired_computers().is_empty())
                })
                .and_then(|_| s.data.this_label()),
            zone: s.zone(),
        },
        state.workers,
        reached,
        s.fleet_model().now,
    )
}

fn allowed_now(s: &InWindow, pane: u64) -> Option<Drawn> {
    let [width, h] = room(pane)?;
    let window = s.id();
    let state = &s.window().panes.permissions;
    let held = &s.data.permissions;
    let alfonso = allowed_fonso(s, window, pane);
    let others = elsewhere::Others::of(s);
    let there = others.there();
    let rereading = s.data.permissions_retry_waiting(None)
        || there
            .iter()
            .any(|one| s.data.permissions_retry_waiting(Some(one.machine)));
    let order = elsewhere::Order::of(held, &others, state, alfonso, pane, None);
    let reached = if state.led.contains(&pane) {
        order.reached()
    } else {
        super::ringed(s, pane, order.reached())
    };
    let query = Query::new(state.filter(pane).unwrap_or_default());
    let mut shown = match view_now(s, window, pane, reached) {
        View::Reading => return Some(notice(s, pane, Component::Permissions, rules::READING)),
        View::Failed(reason) => return Some(notice(s, pane, Component::Permissions, &reason)),
        View::List(list) => *list,
    };
    if query.active() {
        // Confirm all applies to the inventory, never just the search hits.
        shown.confirm = None;
    }
    let mut list_rows = ListRows {
        lines: restored::cards(s, &there)
            .into_iter()
            .map(Line::Restored)
            .chain(shown.missing.into_iter().map(Line::Missing))
            .collect(),
        cards: Vec::new(),
        flagged: HashMap::new(),
        width: width.min(COLUMN + 2. * GUTTER) - 2. * GUTTER,
        query,
        room: None,
    };
    list_rows
        .lines
        .extend(shown.confirm.take().map(Line::ConfirmAll));
    let mut holders = HashMap::new();
    let saved = shown.saved;
    group_rows(&mut list_rows, &mut holders, shown.given);
    if let Some(mut workers) = shown.workers {
        let groups = mem::take(&mut workers.groups);
        list_rows.lines.push(Line::Workers(workers));
        group_rows(&mut list_rows, &mut holders, groups);
    }
    // A shared row that couldn't be read is still keyed by its identity,
    // which its card doesn't carry. Such rows are rare, and each is looked
    // up once per draw.
    for (at, item) in list_rows.cards.iter().enumerate() {
        if matches!(item.shared, Some(SharedRow::Flagged))
            && item.there.is_none()
            && let Some(identity) = rules::picked(held, alfonso, state.workers, Some(item.index))
                .and_then(|grant| grant.identity())
        {
            list_rows.flagged.insert(at, identity);
        }
    }
    if list_rows.query.active() && list_rows.cards.is_empty() && !shown.catalog_incomplete {
        list_rows
            .lines
            .push(Line::Nothing(rules::NOTHING_FOUND.into()));
    } else if let Some(whose) = history::only(s, window, pane).filter(|_| shown.empty.is_some()) {
        // Others can hold some, which the page's own words would deny.
        list_rows.lines.push(Line::Nothing(whose.nothing()));
    } else if let Some(empty) = shown.empty {
        // An empty list's look fills the scrolling viewport inside the
        // list's gutters and its padding at the end, above the note that
        // the latest read failed when there is one.
        let stale = shown.stale.map_or(0., |line| {
            let at = list_rows.lines.len() + 1;
            let measured = rune::memo::layout_size(&note_key(pane, at)).map(|[_, h]| h);
            GAP + measured.unwrap_or_else(|| Line::Note(line).estimate(&list_rows))
        });
        list_rows.room = super::empty_room(pane, &viewport(pane), [2. * GUTTER, END + stale])
            .map(|[w, h]| [w.min(COLUMN), h]);
        list_rows.lines.push(Line::Empty(empty));
    }
    list_rows.lines.extend(shown.stale.map(Line::Note));

    // Use the mix of headings and cards in the draw to estimate the length
    // before Rune has measured the wrapping of each visited row.
    let count = list_rows.lines.len();
    let estimate = (list_rows
        .lines
        .iter()
        .map(|line| line.estimate(&list_rows))
        .sum::<f32>()
        + GAP * count.saturating_sub(1) as f32)
        / count.max(1) as f32;
    // Layout builds rows after the pane returns. Give it this draw's owned
    // rows, including the cursor mark, instead of grouping the grants again.
    let rows = Rc::new(list_rows);
    let keys = rows.clone();
    let sizes = rows.clone();
    let list = col()
        .key(format!("permission-rows-{pane}"))
        .role("list")
        .label(Component::Permissions.title())
        .w_full()
        .min_w(0.)
        .px(GUTTER)
        .pb(if state.kept.contains(&pane) {
            END + h
        } else {
            END
        })
        // Each row keeps to the centred column.
        .items_center()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            estimate,
            move |_: &App, index| keys.lines[index].key(&keys, pane, index).into(),
            move |s, index| {
                #[cfg(test)]
                crate::screen_tests::kept_rows::List::Permissions.built();
                // A viewport edge can land in the spacing. Keep that space
                // in the row so Rune doesn't retry looking for a missing row.
                let after = if index + 1 == rows.lines.len() {
                    0.
                } else {
                    GAP
                };
                let item = col()
                    .role("listitem")
                    .label(rows.lines[index].spoken(&rows))
                    .w_full()
                    .max_w(COLUMN)
                    .min_w(0.)
                    .pb(after)
                    .child(rows.lines[index].build(&rows, s, window, pane));
                // A screen reader reads how a revoke is going as the row's
                // state, after the row itself.
                match rows.lines[index].status(&rows) {
                    Some(status) => item.description(status),
                    None => item,
                }
            },
        )
        .virtual_row_heights(move |_: &App, index| {
            sizes.lines[index].known_height(&sizes).map(|height| {
                height
                    + if index + 1 == sizes.lines.len() {
                        0.
                    } else {
                        GAP
                    }
            })
        })
        .virtual_overscan(0., 0.);
    let list = scroll(viewport(pane), h).child(list);
    // Saved revokes are named over the list, outside the scrolling rows, so
    // their notice is in sight, and a screen reader hears it, wherever the
    // list is scrolled. Without one the pane keeps the list alone.
    let unpaired = held
        .inventory
        .as_ref()
        .and_then(|_| unpaired::line(s, pane, rules::unpaired::Entries::Permissions));
    let body = if saved.is_empty() && unpaired.is_none() {
        list
    } else {
        col()
            .w_full()
            .h_full()
            .min_w(0.)
            .min_h(0.)
            .items_center()
            .children(
                saved
                    .iter()
                    .enumerate()
                    .map(|(at, line)| saved_notice(line, pane, at, &s.palette)),
            )
            .children(unpaired.map(|line| {
                col()
                    .w_full()
                    .max_w(COLUMN + 2. * GUTTER)
                    .min_w(0.)
                    .px(GUTTER)
                    .child(line)
            }))
            .child(list)
    };
    Some(Drawn {
        body: body.opacity(if rereading { 0.55 } else { 1. }),
        count: (!shown.catalog_incomplete).then_some(shown.count),
        bare: false,
        trailing: None,
        recessed: true,
        column: Some(COLUMN + 2. * GUTTER),
    })
}

fn group_rows(list: &mut ListRows, holders: &mut HashMap<String, usize>, groups: Vec<HolderGroup>) {
    for group in groups {
        let visible: Vec<_> = rules::display::groups(&group.rows)
            .map(|card| (card.len(), list.query.finds_card(card)))
            .collect();
        if !visible.iter().any(|&(_, show)| show) && group.notices.is_empty() {
            continue;
        }
        // Two different holders can have the same displayed name.
        let occurrence = holders.entry(group.name.clone()).or_default();
        list.lines.push(Line::Holder {
            name: group.name,
            agent: group.agent,
            mark: holder_icon(&group.holder),
            everyone: group.everyone,
            occurrence: *occurrence,
            first: list.lines.is_empty(),
        });
        *occurrence += 1;
        let mut rows = group.rows.into_iter();
        for (len, show) in visible {
            if show {
                let first = list.cards.len();
                list.lines.push(Line::Card { first, len });
                list.cards.extend(rows.by_ref().take(len));
            } else {
                rows.by_ref().take(len).for_each(drop);
            }
        }
        list.lines
            .extend(group.notices.into_iter().map(Line::Notice));
    }
}

fn workers_heading(workers: &WorkersSection, pane: u64, p: &Palette) -> El {
    row()
        .key(format!("permission-workers-{pane}"))
        .role("button")
        .label(&workers.label)
        .expanded(workers.open)
        .cursor(Cursor::Pointer)
        .pt(S12)
        .gap(S6)
        .center_y()
        .child(icon(
            if workers.open {
                &icons::CHEVRON_DOWN
            } else {
                &icons::CHEVRON_RIGHT
            },
            12.,
            p.ink_3,
        ))
        .child(
            words(&workers.heading, 12., SEMIBOLD, p.ink_2)
                .min_w(0.)
                .wrap(),
        )
        .child(
            words(workers.explanation, 12., REGULAR, p.ink_3)
                .min_w(0.)
                .wrap(),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let own = &mut s.windows.get_mut(tx.window_key()).panes.permissions;
            own.workers.toggle();
            crate::ui::focus(tx, crate::holder::pane_key(pane));
        })
}

/// The icon of the kind of thing a permission is about. One this app can't
/// tell has the icon of the module that keeps it, as Settings shows it.
fn about_icon(about: &About, names: &ModuleNames) -> &'static Icon {
    match about {
        About::Website => &icons::GLOBE,
        About::App => &icons::APP_WINDOW,
        About::Computer => &icons::MONITOR,
        About::Mail => &icons::MAIL,
        About::Calendar => &icons::CALENDAR,
        About::Contacts => icons::module_icon(Some("contact")),
        About::Reminders => icons::module_icon(Some("list-todo")),
        About::Secret => &icons::KEY_ROUND,
        About::Program => &icons::TERMINAL,
        About::Fonsos => &icons::USER_PLUS,
        About::Chats => &icons::MESSAGE_SQUARE,
        About::Service => &icons::PLUG,
        About::KeptBy(module) => match names.icon_name(module) {
            Some(name) => icons::module_icon(Some(name)),
            None => &icons::SHIELD,
        },
    }
}

fn service_mark(s: &App, window: WindowId, item: &Row, size: f32) -> El {
    mark_of(
        s,
        window,
        item.service.as_deref(),
        item.service_id.as_deref(),
        &item.about,
        size,
    )
}

pub(crate) fn mark_of(
    s: &App,
    window: WindowId,
    plugin: Option<&str>,
    service: Option<&str>,
    about: &About,
    size: f32,
) -> El {
    match plugin {
        Some(package) => super::catalog::mark::service(&InWindow::new(s, window), package, size),
        None if service == Some("github") => {
            icon(&icons::GITHUB, size, s.palette.ink).a11y_hidden()
        }
        None if service == Some("calendar") => {
            icon(&icons::CALENDAR, size, s.palette.ink_3).a11y_hidden()
        }
        None => icon(
            about_icon(about, &s.data.module_names),
            size,
            s.palette.ink_3,
        )
        .a11y_hidden(),
    }
}

/// The icon before the name of a holder that has no avatar here.
fn holder_icon(holder: &Holder) -> &'static Icon {
    match holder {
        // A Fonso that is gone, or lives on a computer this app can't see.
        Holder::Agent { .. } | Holder::Worker(_) | Holder::Operator => &icons::USER,
        Holder::Flow { .. } => &icons::WORKFLOW,
        Holder::Any { .. } => &icons::USERS,
        Holder::Project { .. } => &icons::FOLDER,
        Holder::Module { .. } | Holder::InstalledModule { .. } => {
            icons::module_icon(Some("package"))
        }
        Holder::Enrolled { .. } | Holder::Federated { .. } => &icons::MONITOR,
        Holder::Other { .. } => &icons::SHIELD,
    }
}

/// Builds the actions of one card only when it comes into view.
fn card(rows: &ListRows, s: &App, window: WindowId, pane: u64, first: usize, len: usize) -> El {
    let p = &s.palette;
    let items = &rows.cards[first..first + len];
    let head = &items[0];
    let mark = service_mark(s, window, head, crate::ui::scale::S16);
    let mut parts = items.iter().enumerate().map(|(offset, item)| {
        let at = first + offset;
        let extras = if offset == 0 { len - 1 } else { 0 };
        let mut line = item.presentation((offset > 0).then_some(head));
        let machine = rows.machine(at);
        let off = item.there.as_ref().and_then(|place| place.off.as_deref());
        let key = match (&item.there, rows.identity(at)) {
            (Some(place), _) => elsewhere::card_key(pane, &place.machine, &place.grant),
            (None, Some(identity)) => shared::card_key(pane, identity),
            (None, None) => card_key(pane, item.index),
        };
        let mut help = Vec::new();
        if let Some(Standing::Stopped { line: words, .. }) = &item.standing {
            line.notes.retain(|note| note.words != *words);
            help.extend(shared::stopped(item, pane, p));
        }
        if let Some(card) = rows.shared(at) {
            let asks = match item.standing {
                Some(Standing::Waiting { asks: true, .. }) => {
                    Some((everywhere::CONFIRM_ROW, Asks::Confirm))
                }
                Some(Standing::No) => Some((everywhere::ALLOW_AGAIN_ROW, Asks::Lift)),
                _ => None,
            };
            if let Some((caption, asks)) = asks {
                let key = shared::ask_key(pane, &card.identity);
                let for_rows = vec![item.id.clone()];
                help.push(
                    shared::ask_control(key, caption, asks, for_rows, pane, p)
                        .label(rows.action_name(at, &line, caption)),
                );
            }
        }
        let control = if let Some(card) = rows.shared(at) {
            (!item.standing.as_ref().is_some_and(Standing::is_no)
                && rules::display::has_shared_button(card))
            .then(|| {
                let caption = rules::display::caption(rules::display::REVOKE_REVIEW, extras);
                let spoken = rows.action_name(at, &line, caption);
                let control = shared::review_control(
                    &card.identity,
                    machine,
                    off.is_none() && card.scopes.is_some(),
                    caption,
                    spoken,
                    pane,
                    p,
                );
                cards::describe(control, card.message.or(off))
            })
        } else {
            item.revoke_label.map(|resting| {
                let caption = rules::display::caption(resting, extras);
                let spoken = rows.action_name(at, &line, caption);
                let key = match &item.there {
                    Some(place) => elsewhere::revoke_key(pane, &place.machine, &place.grant),
                    None => format!("permission-revoke-{pane}-{}", item.index),
                };
                let Some(control) = item.revoke.as_ref().filter(|_| off.is_none()) else {
                    return cards::describe(
                        cards::disabled(p, key, caption, spoken),
                        item.status.as_deref().or(off),
                    );
                };
                let (index, grant, machine) = (
                    item.index,
                    control.grant.clone(),
                    machine.map(str::to_owned),
                );
                crate::ui::pressable(
                    el().key(key)
                        .role("button")
                        .label(spoken)
                        .focusable(true)
                        .keyboard_focus_only()
                        .cursor(Cursor::Pointer)
                        .child(button_face(caption, false, p).a11y_hidden()),
                    move |s: &mut App, tx: &mut Tx| {
                        if let Some(machine) = &machine {
                            removal_note::open_there(s, pane, machine, &grant, tx);
                        } else {
                            revoke(s, pane, By::Button(index), &grant, tx);
                        }
                    },
                )
            })
        };
        cards::Part {
            key,
            line,
            control,
            help: (!help.is_empty()).then(|| row().min_w(0.).flex_wrap().gap(S4).children(help)),
            copy: item.copy_details(s.zone()),
            reached: item.reached,
            focusable: false,
        }
    });
    let head = parts.next().expect("a card has a head");
    let key = format!("{}-group", head.key);
    cards::draw(p, key, mark, rows.width, &rows.query, head, parts.collect())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    Button(usize),
    Key(usize),
}

impl By {
    fn at(self) -> usize {
        match self {
            Self::Button(at) | Self::Key(at) => at,
        }
    }
}

/// The agent named over the group `grant` is listed in, when its holder is
/// an agent or one of its workers. The fleet's list can rename that agent
/// before the window's model is built again from it.
pub(crate) fn named_agent(grant: &Grant) -> Option<&str> {
    match &grant.holder {
        Holder::Agent { id: agent, .. } | Holder::Worker(agent) => Some(agent),
        _ => None,
    }
}

/// What a press on an ordinary permission's Revoke acted on: the exact
/// grant, in its place among the permissions pane `pane` lists (only one
/// agent's when the pane sits in a group about that agent), and the name
/// over its holder's group. A revoke the computer check holds back still
/// sends only while all of it holds.
#[derive(Clone)]
struct Pressed {
    pane: u64,
    by: By,
    grant: Grant,
    /// The agent whose permissions alone the pane lists, when it sits in a
    /// group about that agent; none outside any group.
    alfonso: Option<String>,
    /// The name over the grant's group as the list showed it. Another row
    /// of the same holder can change it: a paired computer's program is
    /// named by its newest grant that carries a name.
    heading: String,
    connection_label: Option<String>,
    /// Linked actions name the target computer even on a local list.
    target_name: Option<String>,
    details: Option<PermissionsPress>,
}

impl Pressed {
    /// Whether pane `pane` of the window `owner` still lists the same
    /// revocable grant in the same place, for the same agent's group and
    /// under the same name, and, for the shortcut, whether the arrows still
    /// stand on it. A list read that puts another permission in that place,
    /// even with the same name, is not this press's.
    fn holds(&self, s: &App, owner: WindowId) -> bool {
        let held = &s.data.permissions;
        let own = &s.windows.get(owner).panes.permissions;
        let alfonso = self.details.as_ref().map_or_else(
            || allowed_fonso(s, owner, self.pane),
            |pressed| Some(pressed.agent()),
        );
        let workers = self
            .details
            .as_ref()
            .map_or(own.workers, PermissionsPress::workers);
        let at = self.by.at();
        alfonso == self.alfonso.as_deref()
            && rules::revocable(held, &self.grant)
            && self
                .details
                .as_ref()
                .is_none_or(|pressed| pressed.holds(s, owner))
            && rules::picked(held, alfonso, workers, Some(at)).as_ref() == Some(&self.grant)
            && (matches!(self.by, By::Button(_))
                || own.cursor(held, alfonso, self.pane) == Some(at))
            && rules::group_name(held, &s.model, &self.grant) == self.heading
            && mail_connections(&s.data).label(&self.grant) == self.connection_label
            && self
                .target_name
                .as_deref()
                .is_none_or(|name| name == s.data.this_label().unwrap_or("this computer"))
    }
}

/// A provider's note needs a review before the removal. Other rows keep
/// their direct press on Revoke.
fn revoke(s: &mut App, pane: u64, by: By, grant: &Grant, tx: &mut Tx) {
    revoke_from(s, pane, by, grant, None, tx);
}

fn revoke_from(
    s: &mut App,
    pane: u64,
    by: By,
    grant: &Grant,
    details: Option<PermissionsPress>,
    tx: &mut Tx,
) {
    let held = &s.data.permissions;
    if tx.key_repeat()
        || !rules::revocable(held, grant)
        || held.just_moved_up(grant, std::time::Instant::now())
    {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let alfonso = details
        .as_ref()
        .map_or_else(
            || allowed_fonso(s, window, pane),
            |pressed| Some(pressed.agent()),
        )
        .map(str::to_owned);
    let pressed = Pressed {
        pane,
        by,
        grant: grant.clone(),
        alfonso,
        heading: rules::group_name(&s.data.permissions, &s.model, grant),
        connection_label: mail_connections(&s.data).label(grant),
        target_name: (grant.ends_with_row.is_some() || !grant.dependents.is_empty())
            .then(|| s.data.this_label().unwrap_or("this computer").to_owned()),
        details,
    };
    if grant.removal_note.is_some()
        || rules::installed_module_denial(grant)
        || grant.ends_with_row.is_some()
        || !grant.dependents.is_empty()
    {
        removal_note::open_local(s, pressed, tx);
    } else {
        send_revoke(s, pressed, None, tx);
    }
}

/// Uses the same write and computer check for a row press and a reviewed press.
fn send_revoke(s: &mut App, pressed: Pressed, review: Option<u64>, tx: &mut Tx) {
    // Clicks on different rows or reviews never make one double click.
    let press = match (review, &pressed.details, pressed.by) {
        (Some(serial), _, _) => {
            s.press_kind(&crate::dialog::permission_review::revoke_key(serial, 0), tx)
        }
        (None, Some(details), _) => s.press_kind(details.key(), tx),
        (None, None, By::Button(at)) => {
            s.press_kind(&format!("permission-revoke-{}-{at}", pressed.pane), tx)
        }
        (None, None, By::Key(_)) => s.press_kind("permission-revoke", tx),
    };
    let window = s.windows.id_of(tx.window_key());
    let agent = named_agent(&pressed.grant);
    // What the pane listed, for the connection's arrivals: whether the
    // workers' permissions were unfolded at the press, as none of them is
    // listed while they are folded, and the fleet's own name for an agent
    // over the grant's group, which the model takes up only after the
    // arrivals.
    let workers = pressed.details.as_ref().map_or(
        s.windows.get(window).panes.permissions.workers,
        PermissionsPress::workers,
    );
    let fleet_name = agent.and_then(|agent| s.data.fleet.name(agent).map(str::to_owned));
    let mut seen = (
        Shown::version(&s.data.permissions),
        Shown::version(&s.data.fleet),
        Shown::version(&s.data.connections),
        Shown::version(&s.data.project_computers),
    );
    let arrived = pressed.clone();
    let arrival = move |data: &Data, model: &Model| {
        if arrived
            .target_name
            .as_deref()
            .is_some_and(|name| name != data.this_label().unwrap_or("this computer"))
        {
            return false;
        }
        let versions = (
            Shown::version(&data.permissions),
            Shown::version(&data.fleet),
            Shown::version(&data.connections),
            Shown::version(&data.project_computers),
        );
        if versions == seen {
            return true;
        }
        seen = versions;
        if arrived.connection_label.is_some()
            && mail_connections(data).label(&arrived.grant) != arrived.connection_label
        {
            return false;
        }
        let held = &data.permissions;
        let grant = &arrived.grant;
        let alfonso = arrived.alfonso.as_deref();
        rules::revocable(held, grant)
            && rules::picked(held, alfonso, workers, Some(arrived.by.at())).as_ref() == Some(grant)
            && rules::group_name(held, model, grant) == arrived.heading
            && named_agent(grant).and_then(|agent| data.fleet.name(agent)) == fleet_name.as_deref()
    };
    let current = {
        let pressed = pressed.clone();
        move |s: &App, owner: WindowId| {
            let state = s.windows.get(owner);
            (review.map_or_else(
                || {
                    pressed
                        .details
                        .as_ref()
                        .map_or(state.dialog.is_none(), |details| details.can_open(s, owner))
                },
                |serial| removal_note::current(s, owner, serial),
            ) && state.menu.is_none()
                && (pressed.details.is_some()
                    || s.shown_panes(owner)
                        .contains(&(pressed.pane, Component::Permissions)))
                && pressed.holds(s, owner))
            .then(|| rules::revoke_operation(&pressed.grant))
        }
    };
    let grant = pressed.grant;
    screen_reader::perform(
        s,
        tx,
        "permission-revoke",
        rules::installed_module_name(&grant.holder).map_or_else(
            || {
                rules::reply_title(&grant).map_or_else(
                    || "Revoke the selected permission".into(),
                    |title| format!("Revoke permission: {title}"),
                )
            },
            |name| {
                if rules::installed_module_denial(&grant) {
                    format!("Remove the ‘Don’t allow’ rule for {name}")
                } else {
                    format!("Revoke the permission for {name}")
                }
            },
        ),
        press,
        Target::new(current, arrival),
        move |s, tx| {
            tx.instant();
            s.revoke_permission(grant);
            if review.is_some() {
                crate::dialog::permission_review::close_sent(s, tx);
            }
        },
    );
}

/// The Alfonso of the group pane `pane` sits in on the page `root`, whose
/// permissions alone the pane lists; none outside any group.
fn group_alfonso(root: &Node, pane: u64) -> Option<&str> {
    root.pane_subject(pane).map(|(_, agent)| agent)
}

fn allowed_fonso(s: &App, window: WindowId, pane: u64) -> Option<&str> {
    group_alfonso(&s.view_of(window).root, pane).or_else(|| history::allowed_fonso(s, window, pane))
}

/// The list row of `grant`, the permission at `index` among those shown, as
/// [`Line::key`] names it.
fn row_key(pane: u64, grant: &Grant) -> String {
    match grant.identity() {
        Some(identity) => shared::row_key(pane, &identity),
        None => card_row_key(pane, &grant.module, &grant.id),
    }
}

/// Moves pane `pane`'s cursor to the row `id` and brings it into sight, for
/// a press on another row's line about it. `machine` is the other computer
/// whose list says so, if it isn't this one. Nothing moves once the list has
/// no such row.
fn go_to(s: &mut App, pane: u64, machine: Option<&str>, id: &RowId, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let row = {
        let alfonso = allowed_fonso(s, window, pane);
        let held = &s.data.permissions;
        let others = elsewhere::Others::of(s);
        let state = &s.windows.get(window).panes.permissions;
        let visible = matches_in(s, window, pane);
        let order = elsewhere::Order::of(held, &others, state, alfonso, pane, visible.as_ref());
        let Some(at) = order.find(machine, id, held) else {
            return;
        };
        let Some(row) = order.row(at) else { return };
        if let Some(key) = order.scroll_key(at, pane) {
            tx.scroll_into_view_in(viewport(pane), key);
        }
        row
    };
    let state = &mut *s.windows.get_mut(window).panes.permissions;
    state.reach_row(pane, row);
    state.led.insert(pane);
    crate::ui::focus(tx, crate::holder::pane_key(pane));
}

fn matches_in(s: &App, window: WindowId, pane: u64) -> Option<BTreeSet<(Option<String>, usize)>> {
    let query = Query::new(s.windows.get(window).panes.permissions.filter(pane)?);
    let View::List(list) = view_now(s, window, pane, None) else {
        return None;
    };
    Some(
        list.given
            .iter()
            .chain(list.workers.iter().flat_map(|workers| &workers.groups))
            .flat_map(|group| rules::display::groups(&group.rows))
            .filter(|card| query.finds_card(card))
            .flatten()
            .map(|one| {
                (
                    one.there.as_ref().map(|place| place.machine.clone()),
                    one.index,
                )
            })
            .collect(),
    )
}

/// Handles the pane's navigation, folds and Revoke shortcut.
pub fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    if cards::copies(ev) && !history::active(s, window, pane) {
        let state = &s.windows.get(window).panes.permissions;
        let held = &s.data.permissions;
        let others = elsewhere::Others::of(s);
        let order = elsewhere::Order::of(
            held,
            &others,
            state,
            allowed_fonso(s, window, pane),
            pane,
            None,
        );
        if let Some((source, index)) = order.reached()
            && let View::List(list) = view_now(s, window, pane, Some((source, index)))
            && let Some(item) = list
                .given
                .iter()
                .chain(list.workers.iter().flat_map(|workers| &workers.groups))
                .flat_map(|group| &group.rows)
                .find(|row| row.reached)
        {
            let key = match (&item.there, &item.shared) {
                (Some(place), _) => elsewhere::card_key(pane, &place.machine, &place.grant),
                (None, Some(SharedRow::Card(card))) => shared::card_key(pane, &card.identity),
                _ => card_key(pane, item.index),
            };
            cards::copy_menu(s, tx, &key, &item.copy_details(s.zone()));
            return true;
        }
    }
    if ev.mods != Mods::default() {
        return false;
    }
    // The keys move through the permissions the pane lists, which in a
    // group are only its Alfonso's.
    if history::active(s, window, pane) {
        return false;
    }
    // The row reached, unless another took its place.
    let (reached, stepped) = {
        let alfonso = allowed_fonso(s, window, pane);
        let held = &s.data.permissions;
        let others = elsewhere::Others::of(s);
        let state = &s.windows.get(window).panes.permissions;
        let visible = matches_in(s, window, pane);
        let order = elsewhere::Order::of(held, &others, state, alfonso, pane, visible.as_ref());
        let stepped = step_key(&ev.key).map(|by| {
            let at = order.step(by);
            if let Some(key) = at.and_then(|at| order.scroll_key(at, pane)) {
                tx.scroll_into_view_in(viewport(pane), key);
            }
            at.and_then(|at| order.row(at))
        });
        (order.at.and_then(|at| order.row(at)), stepped)
    };
    if let Some(row) = stepped {
        let state = &mut *s.windows.get_mut(window).panes.permissions;
        match row {
            Some(row) => state.reach_row(pane, row),
            None => state.reach(pane, None, None),
        }
        return true;
    }
    let name = match &ev.key {
        Key::Text(key) => key,
        Key::Delete => "delete",
        Key::Backspace => "backspace",
        _ => return false,
    };
    match rules::key(name) {
        Some(rules::Key::ToggleWorkers) => {
            let state = &mut *s.windows.get_mut(window).panes.permissions;
            state
                .workers
                .toggle_from_key(state.cursor.entry(pane).or_default());
            state.reached.remove(&pane);
            state.there.remove(&pane);
            true
        }
        Some(rules::Key::Revoke) => {
            if let Some(row) = reached {
                let grant = &row.grant;
                let machine = row.machine.as_deref();
                // On a shared row the key opens its review, as Revoke…
                // does; it never removes anything itself. On a "no" that
                // only a signature lifts it does nothing: the key takes
                // away, and lifting a "no" gives.
                if grant.is_shared_no() {
                    return true;
                }
                if grant.shared.is_some() {
                    if let Some(identity) = grant.identity() {
                        crate::dialog::permission_review::open(s, pane, machine, &identity, tx);
                    }
                } else if let Some(machine) = machine {
                    removal_note::open_there(s, pane, machine, grant, tx);
                } else {
                    revoke(s, pane, By::Key(row.index), grant, tx);
                }
            }
            true
        }
        None => false,
    }
}

#[cfg(test)]
tests_in! { panes: mod email_tests; }
#[cfg(test)]
tests_in! { panes: mod failed_tests; }
#[cfg(test)]
tests_in! { panes: mod last_read_tests; }
#[cfg(test)]
tests_in! { panes: mod shared_tests; }
#[cfg(test)]
pub(crate) mod tests;
