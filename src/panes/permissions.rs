//! Draw core's groups of standing permissions and their workers' disclosure.

use std::collections::{BTreeSet, HashMap};
use std::mem;
use std::rc::Rc;

use alfonso_core::clock::Zone;
use alfonso_core::model::Model;
use alfonso_core::panes::empty::Empty;
use alfonso_core::panes::permissions::everywhere::asked::{Asked, Shown as SignedRows};
use alfonso_core::panes::permissions::everywhere::{
    self, Asks, ConfirmAll, Everywhere, RowId, Standing,
};
use alfonso_core::panes::permissions::{
    self as rules, About, HolderGroup, Notice, Row, SharedRow, View, WorkersSection,
};
use alfonso_core::spoken;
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
use crate::ui::scale::{CONTROL_REGULAR, S2, S4, S6, S8, S10, S12, S16, TEXT};
use crate::ui::{REGULAR, SEMIBOLD, avatar, icon};
use crate::views::{Component, Node, NodeView};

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
    /// The shared permissions each pane shows unfolded, by identity, so a
    /// row that replaces one starts folded.
    open: HashMap<u64, BTreeSet<Identity>>,
    /// The shared permissions whose computers show from the start
    /// ([`rules::Card::starts_unfolded`]) that each pane folded, by
    /// identity.
    folded: HashMap<u64, BTreeSet<Identity>>,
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

    /// Unfolds or folds the computers of the shared permission `identity`
    /// in pane `pane`. `starts_unfolded`: its card shows them before any
    /// press, so folding it is what the pane keeps.
    fn toggle(&mut self, pane: u64, identity: Identity, starts_unfolded: bool) {
        let open = self.open.entry(pane).or_default();
        let folded = self.folded.entry(pane).or_default();
        if unfolded(open, folded, &identity, starts_unfolded) {
            open.remove(&identity);
            if starts_unfolded {
                folded.insert(identity);
            }
        } else {
            folded.remove(&identity);
            open.insert(identity);
        }
    }
}

/// Whether a shared permission's computers show, with `open` and `folded`
/// one pane's unfolded and folded permissions: a card that shows them from
/// the start until the pane folds it, any other once the pane unfolds it.
fn unfolded(
    open: &BTreeSet<Identity>,
    folded: &BTreeSet<Identity>,
    identity: &Identity,
    starts_unfolded: bool,
) -> bool {
    !folded.contains(identity) && (starts_unfolded || open.contains(identity))
}

/// The space between two rows of the list.
const GAP: f32 = 8.;
/// The icon at the start of a permission: its service's logo, or the icon of
/// the kind of thing it is about. Every line of the card stands after it, and
/// so do the lines of the computers under an unfolded one.
const MARK: f32 = 16.;
const MARKED: f32 = MARK + S8;
/// The picture before a holder's name, large enough to tell one Fonso from
/// another, and the heading's height with it.
const HOLDER_FACE: f32 = 20.;
/// The widest the list's rows grow: in a wider pane they stand in a
/// centred column this wide, so a card's lines stay short enough to read
/// across, while the pane's title keeps to its edge.
const COLUMN: f32 = 980.;
/// A card's height when none of its lines wraps: its subject, scope and
/// detail lines (13, 12 and 11.5 point text), the two 2 point gaps between
/// them, and its 10 point padding and 1 point border at the top and foot.
/// Used only to estimate the list's length before a card is measured.
const CARD_LINE_HEIGHT: f32 = (13. + 12. + 11.5) * LINE_HEIGHT + 2. * 2. + 2. * (10. + 1.);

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
    /// A permission's card, by its place in [`ListRows::cards`].
    Card(usize),
    /// One computer under an unfolded shared card: the card's place in
    /// [`ListRows::cards`] and the computer's among the card's.
    Computer {
        card: usize,
        at: usize,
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
    confirms_here_together: bool,
    /// The identity of each shared row that couldn't be read completely,
    /// by its place in `cards`: its card carries none.
    flagged: HashMap<usize, Identity>,
    /// The shared permissions unfolded in this pane.
    open: BTreeSet<Identity>,
    /// The shared permissions this pane folded that show their computers
    /// from the start.
    folded: BTreeSet<Identity>,
    /// The width and height an empty list's look may fill.
    room: Option<[f32; 2]>,
}

impl ListRows {
    /// Only join adjacent actions from the same answer. The keyboard still
    /// reaches every action by its own row id, even when it shares a border.
    fn continues(&self, at: usize) -> bool {
        let Some(previous) = at.checked_sub(1) else {
            return false;
        };
        self.cards[at].continues(&self.cards[previous])
    }

    /// Whether a row of a group would only name again what its first row names,
    /// as each action a GitHub bot has in one repository does. Its scope then
    /// says what it is.
    fn repeats_subject(&self, at: usize) -> bool {
        let mut first = at;
        while self.continues(first) {
            first -= 1;
        }
        let (row, first_row) = (&self.cards[at], &self.cards[first]);
        first != at
            && row.subject == first_row.subject
            && !row.scope.is_empty()
            && !row.repeats_scope_of(&first_row.scope)
    }

    fn repeats_scope(&self, at: usize) -> bool {
        let mut first = at;
        while self.continues(first) {
            first -= 1;
        }
        first != at && self.cards[at].repeats_scope_of(&self.cards[first].scope)
    }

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

    /// Whether the shared card `card` shows its computers.
    fn unfolded(&self, card: &rules::Card) -> bool {
        unfolded(
            &self.open,
            &self.folded,
            &card.identity,
            card.starts_unfolded,
        )
    }
}

fn viewport(pane: u64) -> String {
    format!("permissions-{pane}")
}

fn card_key(pane: u64, index: usize) -> String {
    format!("permission-{pane}-{index}")
}

fn card_row_key(pane: u64, index: usize, grant: Option<&Grant>) -> String {
    match grant {
        Some(grant) => format!("permission-row-{pane}-{:?}-{:?}", grant.module, grant.id),
        // The view no longer carries the grant on a row showing a revoke outcome.
        None => format!("row-{}", card_key(pane, index)),
    }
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
            Self::Card(at) => match (&rows.cards[*at].there, rows.identity(*at)) {
                (Some(place), _) => elsewhere::row_key(pane, &place.machine, &place.grant),
                (None, Some(identity)) => shared::row_key(pane, identity),
                (None, None) => {
                    let item = &rows.cards[*at];
                    card_row_key(pane, item.index, item.revoke.as_ref().map(|c| &c.grant))
                }
            },
            Self::Computer { card, at } => match rows.shared(*card) {
                Some(shared) => elsewhere::on(
                    shared::computer_key(pane, &shared.identity, &shared.computers[*at].machine_id),
                    rows.machine(*card),
                ),
                None => format!("permission-computer-{pane}-{index}"),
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
            Self::Card(at) => match rows.shared(*at) {
                Some(shared) => shared.message,
                None => rows.cards[*at].status.as_deref(),
            },
            _ => None,
        }
    }

    /// The row's name for a screen reader, from the words it shows.
    fn spoken(&self, rows: &ListRows, zone: Zone) -> String {
        match self {
            Self::Missing(line) => line.clone(),
            Self::Restored(card) => card.words.clone(),
            Self::ConfirmAll(confirm) => confirm.line.clone(),
            Self::Holder { name, .. } => name.clone(),
            Self::Card(at) => rows.cards[*at].name(),
            Self::Computer { card, at } => rows
                .shared(*card)
                .map(|shared| shared.computers[*at].spoken(zone))
                .unwrap_or_default(),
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
            Self::Holder { .. } => 8. + HOLDER_FACE,
            Self::Card(at) => {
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
                CARD_LINE_HEIGHT + lines as f32 * line
            }
            Self::Computer { .. } => 1. + S8 + S2 + 13. * LINE_HEIGHT,
            Self::Notice(_) => 2. * S8 + (12.5 + 12.) * LINE_HEIGHT + 2. * line,
            Self::Workers(_) => 12. + 12. * LINE_HEIGHT,
            Self::Note(_) | Self::Empty(_) | Self::Nothing(_) => {
                2. * super::NOTE_Y + 12.5 * LINE_HEIGHT
            }
        }
    }

    fn build(&self, rows: &ListRows, s: &App, window: WindowId, pane: u64) -> El {
        let (cards, p) = (&rows.cards, &s.palette);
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
            Self::Card(at) => {
                #[cfg(test)]
                {
                    let built = &s.windows.get(window).panes.permissions.built;
                    built.set(built.get() + 1);
                }
                let item = &cards[*at];
                let mark = service_mark(s, window, item, MARK);
                card(rows, *at, mark, pane, p)
            }
            Self::Computer { card, at } => match rows.shared(*card) {
                Some(shared) => shared::computer_line(
                    shared,
                    *at,
                    s.zone(),
                    card_border(cards[*card].reached, p),
                    p,
                ),
                None => el(),
            },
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
/// pane: while the history is offered, whose tabs it reaches, or while rows
/// can carry a button that no other key presses.
pub(crate) fn tabs_through(s: &App, window: WindowId) -> bool {
    s.view_of(window).id == "Permissions"
        || history::offered(s)
        || s.data
            .permissions
            .inventory
            .as_ref()
            .is_some_and(|list| list.restored.is_some())
        || s.data.permissions_elsewhere().iter().any(|computer| {
            computer
                .held
                .inventory
                .as_ref()
                .is_some_and(|list| list.restored.is_some())
        })
        || s.data
            .permissions
            .inventory
            .as_ref()
            .is_some_and(|list| list.shown().any(|row| row.waiting || row.is_shared_no()))
        || (s.data.permissions.inventory.is_some() && unpaired::has_computers(s))
}

fn allowed_now(s: &InWindow, pane: u64) -> Option<Drawn> {
    let [_, h] = room(pane)?;
    let window = s.id();
    let state = &s.window().panes.permissions;
    let held = &s.data.permissions;
    let alfonso = allowed_fonso(s, window, pane);
    let others = elsewhere::Others::of(s);
    let there = others.there();
    let computers = (held.needs_computer_names() || !there.is_empty())
        .then(|| super::projects::computer_labels(s));
    let (reached, visible) = {
        let order = elsewhere::Order::of(held, &others, state, alfonso, pane);
        // The card the arrows reached shows its ring, and its revoke
        // control, only while the pane holds the keyboard.
        let reached = if state.led.contains(&pane) {
            order.reached()
        } else {
            super::ringed(s, pane, order.reached())
        };
        (reached, state.filter(pane).map(|_| order.visible()))
    };
    let mut shown = match rules::elsewhere::view(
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
    ) {
        View::Reading => return Some(notice(s, pane, Component::Permissions, rules::READING)),
        View::Failed(reason) => return Some(notice(s, pane, Component::Permissions, &reason)),
        View::List(list) => *list,
    };
    if let Some(visible) = &visible {
        let keep = |groups: &mut Vec<HolderGroup>| {
            groups.retain_mut(|group| {
                group.rows.retain(|row| {
                    visible.contains(&(
                        row.there.as_ref().map(|place| place.machine.clone()),
                        row.index,
                    ))
                });
                !group.rows.is_empty() || !group.notices.is_empty()
            });
        };
        keep(&mut shown.given);
        if let Some(workers) = &mut shown.workers {
            keep(&mut workers.groups);
        }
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
        confirms_here_together: shown.confirm.is_some(),
        flagged: HashMap::new(),
        open: state.open.get(&pane).cloned().unwrap_or_default(),
        folded: state.folded.get(&pane).cloned().unwrap_or_default(),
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
    if visible.is_some() && list_rows.cards.is_empty() && !shown.catalog_incomplete {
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
                // An unfolded card runs on into its computers' lines.
                let after = match rows.lines.get(index + 1) {
                    None | Some(Line::Computer { .. }) => 0.,
                    Some(Line::Card(at)) if rows.continues(*at) => 0.,
                    Some(_) => GAP,
                };
                let item = col()
                    .role("listitem")
                    .label(rows.lines[index].spoken(&rows, s.zone()))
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
        body,
        count: (!shown.catalog_incomplete).then_some(shown.count),
        bare: false,
        trailing: None,
        recessed: true,
        column: Some(COLUMN + 2. * GUTTER),
    })
}

fn group_rows(list: &mut ListRows, holders: &mut HashMap<String, usize>, groups: Vec<HolderGroup>) {
    for group in groups {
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
        for row in group.rows {
            let card = list.cards.len();
            list.lines.push(Line::Card(card));
            // An unfolded card's computers are rows of the list, so a long
            // list of computers is built only where it is in sight.
            if let Some(SharedRow::Card(shared)) = &row.shared
                && list.unfolded(shared)
            {
                list.lines
                    .extend((0..shared.computers.len()).map(|at| Line::Computer { card, at }));
            }
            list.cards.push(row);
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

/// A permission's card, with `mark` before its lines.
fn card(rows: &ListRows, at: usize, mark: El, pane: u64, p: &Palette) -> El {
    let item = &rows.cards[at];
    let joined = rows.continues(at);
    let another = at + 1 < rows.cards.len() && rows.continues(at + 1);
    let compact = joined
        && item.shared.is_none()
        && item.danger.is_none()
        && item.refusal.is_none()
        && item.unchecked.is_none()
        && item.only.is_none()
        && item.problem.is_none()
        && item.standing.is_none()
        && item.installed_module.is_none();
    let open = rows.shared(at).is_some_and(|card| rows.unfolded(card));
    let border = card_border(item.reached, p);
    // A shared card's disclosure is its last line, a control, with more
    // room under it than an ordinary card's last line has. Unfolded, its
    // computers' lines follow it a little closer.
    let foot = match (&item.shared, open) {
        (Some(SharedRow::Card(_)), true) => S12,
        (Some(SharedRow::Card(_)), false) => S16,
        _ => S10,
    };
    let key = match (&item.there, rows.identity(at)) {
        (Some(place), _) => elsewhere::card_key(pane, &place.machine, &place.grant),
        (None, Some(identity)) => shared::card_key(pane, identity),
        (None, None) => card_key(pane, item.index),
    };
    // The mark stands in the middle of the title's line.
    let mark = row()
        .key(format!("{key}-mark"))
        .h(13. * LINE_HEIGHT)
        .shrink_by(0.)
        .center_y()
        .child(if compact { el().w(MARK) } else { mark });
    let card = row()
        .key(key)
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S8)
        .px(S12)
        .pt(S10)
        .pb(foot)
        .fill(p.sheet);
    // An unfolded card runs on into the lines of its computers below it.
    let mut card = if joined {
        let foot = if another || open { 0. } else { shared::RADIUS };
        card.corners([0., 0., foot, foot])
            .border_sides([1., 1., if another || open { 0. } else { 1. }, 1.], border)
    } else if open || another {
        card.corners([shared::RADIUS, shared::RADIUS, 0., 0.])
            .border_sides([1., 1., 0., 1.], border)
    } else {
        card.radius(shared::RADIUS).border(1., border)
    }
    .border_layout()
    .hover_group();
    // A shared card says how a removal is going in its own lines, and never
    // offers the single-target Revoke.
    let status = match &item.shared {
        Some(SharedRow::Card(_)) => None,
        _ => item.status.as_deref(),
    };
    let waits = matches!(item.standing, Some(Standing::Waiting { .. }));
    let extra = match &item.shared {
        Some(SharedRow::Card(shared)) => shared::card_lines(item, shared, waits, open, pane, p),
        Some(SharedRow::Flagged) => vec![
            words(rules::INCOMPLETE, 11.5, REGULAR, p.ink_2)
                .min_w(0.)
                .wrap_anywhere(),
        ],
        None => Vec::new(),
    };
    let quiet = |line: &str, ink| words(line, 11.5, REGULAR, ink);
    // A permission that waits doesn't count here yet, so it never reads
    // like one that does.
    // Neither does one whose computer can't be read now.
    let off = item.there.as_ref().and_then(|place| place.off.as_deref());
    let (subject_ink, scope_ink) = if waits || off.is_some() {
        (p.ink_3, p.ink_3)
    } else {
        (p.ink, p.ink_2)
    };
    let under = |line: &str, ink| words(line, 12., REGULAR, ink).min_w(0.).wrap_anywhere();
    // What the permission is for and what it covers read as one block; how
    // long it lasts stands a little apart under them.
    let subject = row()
        .min_w(0.)
        .shrink()
        .gap(S8)
        .center_y()
        .child(
            words(&item.subject, 13., SEMIBOLD, subject_ink)
                .min_w(0.)
                .shrink()
                // A site may end with the access level, not just its name.
                .wrap_anywhere(),
        )
        .children(
            item.danger
                .map(|word| words(word, 11., SEMIBOLD, p.danger).nowrap()),
        )
        // A "no" on several computers says so in its status line.
        .children(
            item.refusal
                .filter(|_| !item.standing.as_ref().is_some_and(Standing::is_no))
                .map(|word| {
                    let ink = if alfonso_core::wire::busy_write(word) {
                        p.page_warning
                    } else {
                        p.ink_2
                    };
                    words(word, 11., SEMIBOLD, ink).nowrap()
                }),
        );
    card = card.child(mark).child(
        col()
            .grow(1.)
            .min_w(0.)
            .shrink()
            .gap(S2)
            .child(
                col()
                    .min_w(0.)
                    .children((!compact || !rows.repeats_subject(at)).then_some(subject))
                    .children(
                        (!item.scope.is_empty() && !rows.repeats_scope(at))
                            .then(|| under(&item.scope, scope_ink)),
                    ),
            )
            .children(
                item.installed_module
                    .as_deref()
                    .map(|name| under(name, p.ink_2)),
            )
            .children(item.problem.as_deref().map(|problem| {
                row()
                    .min_w(0.)
                    .pt(S2)
                    .gap(S6)
                    .items_start()
                    .child(el().pt(S2).child(icon(&icons::TRIANGLE_ALERT, 12., p.warn)))
                    .child(under(problem, p.page_warning).shrink())
            }))
            .children((!compact).then(|| {
                match (&item.unchecked, &item.only) {
                    (None, None) => quiet(&item.detail, p.ink_3)
                        .min_w(0.)
                        .pt(S2)
                        .wrap_anywhere(),
                    // Keep the computer and the service legible even with the
                    // rail open in a narrow window.
                    (unchecked, only) => {
                        let detail = match unchecked {
                            Some(_) => format!("\u{b7} {}", item.detail),
                            None => item.detail.clone(),
                        };
                        row()
                            .min_w(0.)
                            .flex_wrap()
                            .pt(S2)
                            .gap(S4)
                            .children(
                                unchecked
                                    .as_deref()
                                    .map(|unchecked| quiet(unchecked, p.page_warning).nowrap()),
                            )
                            .child(quiet(&detail, p.ink_3).min_w(0.).shrink().wrap_anywhere())
                            .children(only.as_deref().map(|only| {
                                let ink = if off.is_some() { p.ink_3 } else { p.ink_2 };
                                quiet(&format!("\u{b7} {only}"), ink)
                                    .min_w(0.)
                                    .shrink()
                                    .wrap_anywhere()
                            }))
                    }
                }
            }))
            .children(item.standing.as_ref().and_then(|standing| {
                shared::standing_line(
                    standing,
                    item,
                    rows.shared(at),
                    rows.confirms_here_together,
                    open,
                    pane,
                    p,
                )
            }))
            .children(status.map(|line| {
                words(line, 11.5, REGULAR, p.ink_2)
                    .min_w(0.)
                    .wrap_anywhere()
            }))
            .children(extra),
    );
    if let Some(control) = &item.revoke {
        let key = match &item.there {
            Some(place) => elsewhere::revoke_key(pane, &place.machine, &place.grant),
            None => format!("permission-revoke-{pane}-{}", item.index),
        };
        let (at, grant) = (item.index, control.grant.clone());
        let mut face = button_face(control.label, false, p);
        if !item.reached && !joined && !item.has_dependents {
            // Keep the control's place and its spoken label even while its
            // face is hidden. Hovering the card reveals it without reflow.
            face = face.group_opacity(0., 1.);
        }
        let button = el().key(&key).role("button").label(spoken::on(
            control.label,
            &item.called(),
            sentences::Language::English,
        ));
        card = card.child(match (off, &item.there) {
            (Some(why), _) => turned_off(button, control.label, why, item.reached, p),
            (None, Some(place)) => {
                let machine = place.machine.clone();
                button.cursor(Cursor::Pointer).child(face).on_press(
                    move |s: &mut App, tx: &mut Tx| {
                        removal_note::open_there(s, pane, &machine, &grant, tx)
                    },
                )
            }
            (None, None) => button.cursor(Cursor::Pointer).child(face).on_press(
                move |s: &mut App, tx: &mut Tx| revoke(s, pane, By::Button(at), &grant, tx),
            ),
        });
    }
    // A shared row's Revoke… only opens its review, and is drawn only while
    // the row offers one.
    if let Some(SharedRow::Card(shared)) = &item.shared
        && shared.scopes.is_some()
        && !item.standing.as_ref().is_some_and(Standing::is_no)
    {
        card = card.child(shared::review_control(
            &shared.identity,
            rows.machine(at),
            off,
            item,
            pane,
            p,
        ));
    }
    if let Some(SharedRow::Card(shared)) = &item.shared
        && let Some((words, asks, said)) = match item.standing {
            Some(Standing::Waiting { asks: true, .. }) => {
                let said = spoken::on(
                    everywhere::CONFIRM_ROW,
                    &item.called(),
                    sentences::Language::English,
                );
                Some((everywhere::CONFIRM_ROW, Asks::Confirm, said))
            }
            Some(Standing::No) => {
                let said = spoken::about(
                    everywhere::ALLOW_AGAIN_ROW,
                    &item.called(),
                    sentences::Language::English,
                );
                Some((everywhere::ALLOW_AGAIN_ROW, Asks::Lift, said))
            }
            _ => None,
        }
    {
        let rows = vec![item.id.clone()];
        let key = shared::ask_key(pane, &shared.identity);
        card = card.child(shared::ask_control(key, words, asks, rows, pane, p).label(said));
    }
    card
}

/// The place of a Revoke that can't be pressed now, with the reason beside
/// it. Both show where the working one would: on the card the arrows reached
/// or the pointer is over.
fn turned_off(button: El, words_: &str, why: &str, reached: bool, p: &Palette) -> El {
    let shown = row()
        .min_w(0.)
        .shrink()
        .gap(S8)
        .center_y()
        .child(
            rune::text(why)
                .font(TEXT)
                .color(p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(crate::ui::action::button(
            p,
            words_,
            crate::ui::action::Weight::Plain,
            crate::ui::action::Size::Form,
            false,
        ));
    let shown = if reached {
        shown
    } else {
        shown.group_opacity(0., 1.)
    };
    button
        .description(why)
        .disabled(true)
        .min_w(0.)
        .max_w(300.)
        .child(shown)
}

fn card_border(reached: bool, p: &Palette) -> rune::Color {
    if reached { p.picked_rule } else { p.rule }
}

/// How a press reached an ordinary permission's Revoke, with the place `at`
/// of its permission among those the pane lists: the card's own button, by
/// pointer or screen reader, or the keyboard's shortcut on the card the
/// arrows reached. A button stands for the permission drawn in its place
/// whether or not the arrows are on it.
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
fn row_key(pane: u64, index: usize, grant: &Grant, held: &Permissions) -> String {
    match grant.identity() {
        Some(identity) => shared::row_key(pane, &identity),
        None => {
            // Only a row drawn with its Revoke control carries its grant.
            let identified =
                grant.ordinary() && !grant.revoke_pending && held.revoke_of(grant).is_none();
            card_row_key(pane, index, identified.then_some(grant))
        }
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
        let order = elsewhere::Order::of(held, &others, state, alfonso, pane);
        let Some(row) = order.find(machine, id, held).and_then(|at| order.row(at)) else {
            return;
        };
        tx.scroll_into_view_in(viewport(pane), row.key(pane, held));
        row
    };
    let state = &mut *s.windows.get_mut(window).panes.permissions;
    state.reach_row(pane, row);
    state.led.insert(pane);
    crate::ui::focus(tx, crate::holder::pane_key(pane));
}

/// Whether `key` is Enter or Space, which unfold a shared permission.
fn unfolds(key: &Key) -> bool {
    match key {
        Key::Enter => true,
        Key::Text(text) => text == " ",
        _ => false,
    }
}

/// Handles the pane's navigation, folds and Revoke shortcut.
pub fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    // The keys move through the permissions the pane lists, which in a
    // group are only its Alfonso's.
    let window = s.windows.id_of(tx.window_key());
    if history::active(s, window, pane) {
        return false;
    }
    // The row reached, unless another took its place.
    let (reached, stepped) = {
        let alfonso = allowed_fonso(s, window, pane);
        let held = &s.data.permissions;
        let others = elsewhere::Others::of(s);
        let state = &s.windows.get(window).panes.permissions;
        let order = elsewhere::Order::of(held, &others, state, alfonso, pane);
        let stepped = step_key(&ev.key).map(|by| {
            let row = order.step(by).and_then(|at| order.row(at));
            if let Some(row) = &row {
                tx.scroll_into_view_in(viewport(pane), row.key(pane, held));
            }
            row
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
    if unfolds(&ev.key) {
        // Only a shared permission read completely has computers to show.
        let Some(row) = reached.filter(|row| row.grant.shared.is_some() && !row.grant.flagged())
        else {
            return false;
        };
        let Some(identity) = row.grant.identity() else {
            return false;
        };
        let starts_unfolded = match &row.machine {
            None => rules::starts_unfolded(&s.data.permission_removals, &row.grant),
            Some(machine) => elsewhere::with(s, machine, |one| {
                Some(rules::starts_unfolded(one.removals, &row.grant))
            })
            .unwrap_or_default(),
        };
        let state = &mut *s.windows.get_mut(window).panes.permissions;
        state.toggle(pane, identity, starts_unfolded);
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
