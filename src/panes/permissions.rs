//! Draw core's groups of standing permissions and their workers' disclosure.

use std::collections::{BTreeSet, HashMap};
use std::mem;
use std::rc::Rc;

use alfonso_core::model::Model;
use alfonso_core::panes::empty::Empty;
use alfonso_core::panes::lasting::Switched;
use alfonso_core::panes::permissions::everywhere::{
    self, Asks, ConfirmAll, Everywhere, RowId, Standing,
};
use alfonso_core::panes::permissions::{
    self as rules, HolderGroup, Notice, Row, SharedRow, View, WorkersSection,
};
use alfonso_core::wire::permissions::{Grant, Holder, Identity, Permissions};
use rune::{Cursor, El, GrowthSpec, Key, KeyEvent, LiveRegion, Mods, Tx, col, el, row};

use super::device_approvals::button_face;
use super::room_list::{END, scroll, step_key, words};
use super::{Drawn, GUTTER, LINE_HEIGHT, note, notice, room};
use crate::icons;
use crate::palette::Palette;
use crate::shown::Shown;
use crate::source::Data;
use crate::source::permission_reads::email_offer::Opening;
use crate::source::permission_reads::paired::{Interest, PairedRows};
use crate::source::screen_reader::{self, Target};
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{CONTROL_REGULAR, S2, S4, S6, S8, S10, S12, S16, TEXT};
use crate::ui::{REGULAR, SEMIBOLD, avatar, icon};
use crate::views::{Component, Node, NodeView};

pub(crate) mod email_rule_scenes;
pub(crate) mod everywhere_scenes;
#[cfg(test)]
mod everywhere_tests;
pub(crate) mod history;
pub(crate) mod removal_note;
pub(crate) mod scenes;
mod shared;

/// A list refresh can put another permission at the same position before
/// the next key press. Only a shared permission has a stable record identity
/// across changes to its computers' answers.
#[derive(PartialEq, Eq)]
enum Selection {
    Shared(Identity),
    Individual(Box<Grant>),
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
    workers: rules::Workers,
    cursor: HashMap<u64, Option<usize>>,
    reached: HashMap<u64, Selection>,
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
    /// The permissions that wait for the person, the "no"s that hold on
    /// several computers and what those stop.
    everywhere: Switched<Everywhere>,
    #[cfg(test)]
    built: std::cell::Cell<usize>,
}

impl State {
    /// What is known of the rows beyond the list itself, while it is shown.
    pub(crate) fn everywhere(&self) -> Option<&Everywhere> {
        self.everywhere.get()
    }

    /// Whether `grant` is a "no" that only the person's signature lifts.
    fn is_no(&self, grant: &Grant) -> bool {
        self.everywhere().is_some_and(|held| {
            grant
                .identity()
                .is_some_and(|identity| held.is_no(&RowId::of(&identity)))
        })
    }

    /// Pane `pane`'s cursor, unless the row now in its place is not the
    /// permission it reached. `alfonso` is the Alfonso of the pane's group.
    fn cursor(&self, held: &Permissions, alfonso: Option<&str>, pane: u64) -> Option<usize> {
        let at = self.cursor.get(&pane).copied().flatten()?;
        let now = rules::picked(held, alfonso, self.workers, Some(at))?;
        let same = match self.reached.get(&pane)? {
            Selection::Shared(id) => now.identity().as_ref() == Some(id),
            Selection::Individual(grant) => **grant == now,
        };
        same.then_some(at)
    }

    /// Puts pane `pane`'s cursor on `at`, the permission `grant`.
    fn reach(&mut self, pane: u64, at: Option<usize>, grant: Option<Grant>) {
        self.cursor.insert(pane, at);
        self.led.remove(&pane);
        if let Some(grant) = grant {
            self.reached.insert(pane, grant.into());
        } else {
            self.reached.remove(&pane);
        }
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
/// The logo of a service before its name.
const LOGO: f32 = 16.;
/// One holder heading's line box, also used to centre its avatar.
const HOLDER_LINE: f32 = 12. * LINE_HEIGHT;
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
        installed_module: bool,
        everyone: bool,
        occurrence: usize,
        first: bool,
    },
    /// A permission's card, by its place in [`ListRows::cards`].
    Card(usize),
    /// One computer under an unfolded shared card: the card's place in
    /// [`ListRows::cards`] and the computer's among the card's.
    Computer { card: usize, at: usize },
    /// A removal whose row left the list, under its holder's cards.
    Notice(Notice),
    /// The heading that folds and unfolds the workers' permissions.
    Workers(WorkersSection),
    /// A closing note, such as that the list may be out of date.
    Note(&'static str),
    /// What the list says when it is empty.
    Empty(Empty),
}

/// One draw's rows. The list builds a row only when it comes into sight,
/// after the pane has returned, so the rows are kept here for those builds.
struct ListRows {
    lines: Vec<Line>,
    cards: Vec<Row>,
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
    /// The identity of the shared permission on card `at`; none for an
    /// ordinary one.
    fn identity(&self, at: usize) -> Option<&Identity> {
        match &self.cards[at].shared {
            Some(SharedRow::Card(card)) => Some(&card.identity),
            Some(SharedRow::Flagged) => self.flagged.get(&at),
            None => None,
        }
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
            Self::ConfirmAll(_) => format!("permission-confirm-all-{pane}"),
            Self::Holder {
                name, occurrence, ..
            } => {
                format!("permission-holder-{pane}-{occurrence}-{name}")
            }
            Self::Card(at) => match rows.identity(*at) {
                Some(identity) => shared::row_key(pane, identity),
                None => {
                    let item = &rows.cards[*at];
                    card_row_key(pane, item.index, item.revoke.as_ref().map(|c| &c.grant))
                }
            },
            Self::Computer { card, at } => match rows.shared(*card) {
                Some(shared) => {
                    shared::computer_key(pane, &shared.identity, &shared.computers[*at].machine_id)
                }
                None => format!("permission-computer-{pane}-{index}"),
            },
            Self::Notice(notice) => shared::notice_key(pane, &notice.identity),
            Self::Workers(_) => format!("permission-workers-row-{pane}"),
            Self::Note(_) | Self::Empty(_) => note_key(pane, index),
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

    fn estimate(&self, rows: &ListRows) -> f32 {
        let line = 2. + 11.5 * LINE_HEIGHT;
        match self {
            Self::Missing(_) => 12. * LINE_HEIGHT,
            Self::ConfirmAll(_) => 2. * S8 + CONTROL_REGULAR,
            Self::Holder { .. } => 8. + HOLDER_LINE,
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
                    Some(Standing::No | Standing::Stopped { .. })
                ));
                CARD_LINE_HEIGHT + lines as f32 * line
            }
            Self::Computer { .. } => 1. + S8 + S2 + 13. * LINE_HEIGHT,
            Self::Notice(_) => 2. * S8 + (12.5 + 12.) * LINE_HEIGHT + 2. * line,
            Self::Workers(_) => 12. + 12. * LINE_HEIGHT,
            Self::Note(_) | Self::Empty(_) => 2. * super::NOTE_Y + 12.5 * LINE_HEIGHT,
        }
    }

    fn build(&self, rows: &ListRows, s: &App, window: WindowId, pane: u64) -> El {
        let (cards, p) = (&rows.cards, &s.palette);
        match self {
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
                installed_module,
                everyone,
                occurrence,
                first,
            } => {
                let face = agent.as_deref().and_then(|id| s.agent(id)).map(|agent| {
                    avatar(s, agent, 16.)
                        .key(format!(
                            "permission-holder-avatar-{pane}-{occurrence}-{name}"
                        ))
                        .a11y_hidden()
                });
                let face = face.or_else(|| {
                    installed_module.then(|| {
                        icon(icons::module_icon(Some("package")), 16., p.ink_3).a11y_hidden()
                    })
                });
                let face = face.or_else(|| everyone.then(|| crate::ui::faces::everyone(s, 16.)));
                el().pt(if *first { S6 } else { S8 }).child(
                    row()
                        .w_full()
                        .min_w(0.)
                        .items_start()
                        .gap(S6)
                        .children(face.map(|face| el().h(HOLDER_LINE).center_y().child(face)))
                        .child(
                            words(name, 12., SEMIBOLD, p.ink_2)
                                .min_w(0.)
                                .shrink()
                                .wrap_anywhere(),
                        ),
                )
            }
            Self::Card(at) => {
                #[cfg(test)]
                {
                    let built = &s.windows.get(window).panes.permissions.built;
                    built.set(built.get() + 1);
                }
                let logo = cards[*at].service.as_deref().map(|package| {
                    super::catalog::mark::service(&InWindow::new(s, window), package, LOGO)
                });
                card(rows, *at, logo, pane, p)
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
    if history::offered(s) {
        return history::pane(s, pane);
    }
    allowed_now(s, pane)
}

/// Whether Tab steps through the page's own controls before it leaves the
/// pane: while the history is offered, whose tabs it reaches, or while rows
/// can carry a button that no other key presses.
pub(crate) fn tabs_through(s: &App, window: WindowId) -> bool {
    history::offered(s)
        || s.windows
            .get(window)
            .panes
            .permissions
            .everywhere()
            .is_some()
}

fn allowed_now(s: &InWindow, pane: u64) -> Option<Drawn> {
    let [_, h] = room(pane)?;
    let window = s.id();
    let state = &s.window().panes.permissions;
    let held = &s.data.permissions;
    let alfonso = allowed_fonso(s, window, pane);
    let computers = held
        .needs_computer_names()
        .then(|| super::projects::computer_labels(s));
    let mut shown = match rules::view_of(
        held,
        &s.data.permission_removals,
        &s.model,
        rules::Shown {
            alfonso,
            names: &s.data.module_names,
            computers: computers.as_ref(),
            connections: mail_connections(&s.data),
            // Only a line about a module's last read names the computer. Read
            // nothing of the connections otherwise, so that one lost or won
            // back doesn't build the pane again.
            computer: held
                .inventory
                .as_ref()
                .filter(|inventory| !inventory.last_read.is_empty())
                .and_then(|_| s.data.this_computer.as_deref())
                .filter(|_| !s.data.links.paired_computers().is_empty()),
            zone: s.zone(),
        },
        state.workers,
        // The card the arrows reached shows its ring, and its revoke
        // control, only while the pane holds the keyboard.
        {
            let at = state.cursor(held, alfonso, pane);
            if state.led.contains(&pane) {
                at
            } else {
                super::ringed(s, pane, at)
            }
        },
        s.fleet_model().now,
    ) {
        View::Reading => return Some(notice(s, pane, Component::Permissions, rules::READING)),
        View::Failed(reason) => return Some(notice(s, pane, Component::Permissions, &reason)),
        View::List(list) => *list,
    };
    if let Some(everywhere) = state.everywhere() {
        everywhere.mark(&mut shown);
    }
    let mut list_rows = ListRows {
        lines: shown.missing.into_iter().map(Line::Missing).collect(),
        cards: Vec::new(),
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
            && let Some(identity) = rules::picked(held, alfonso, state.workers, Some(item.index))
                .and_then(|grant| grant.identity())
        {
            list_rows.flagged.insert(at, identity);
        }
    }
    if let Some(empty) = shown.empty {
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
        .pb(END)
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
                    Some(_) => GAP,
                };
                let item = col()
                    .role("listitem")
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
    let body = if saved.is_empty() {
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
            .child(list)
    };
    Some(Drawn {
        body,
        count: Some(shown.count),
        bare: false,
        trailing: None,
        recessed: true,
        column: None,
    })
}

fn group_rows(list: &mut ListRows, holders: &mut HashMap<String, usize>, groups: Vec<HolderGroup>) {
    for group in groups {
        // Two different holders can have the same displayed name.
        let occurrence = holders.entry(group.name.clone()).or_default();
        list.lines.push(Line::Holder {
            name: group.name,
            agent: group.agent,
            installed_module: group.installed_module,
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

/// A permission's card; `logo` is that of the service its title names.
fn card(rows: &ListRows, at: usize, logo: Option<El>, pane: u64, p: &Palette) -> El {
    let item = &rows.cards[at];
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
    let card = row()
        .key(match rows.identity(at) {
            Some(identity) => shared::card_key(pane, identity),
            None => card_key(pane, item.index),
        })
        .w_full()
        .min_w(0.)
        .items_start()
        .gap(S10)
        .px(S12)
        .pt(S10)
        .pb(foot)
        .fill(p.sheet);
    // An unfolded card runs on into the lines of its computers below it.
    let mut card = if open {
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
        Some(SharedRow::Card(shared)) => shared::card_lines(shared, waits, open, pane, p),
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
    let (subject_ink, scope_ink) = if waits {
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
        .children(logo)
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
                .filter(|_| item.standing != Some(Standing::No))
                .map(|word| {
                    let ink = if alfonso_core::wire::busy_write(word) {
                        p.warn
                    } else {
                        p.ink_2
                    };
                    words(word, 11., SEMIBOLD, ink).nowrap()
                }),
        );
    card = card.child(
        col()
            .grow(1.)
            .min_w(0.)
            .shrink()
            .gap(S2)
            .child(
                col()
                    .min_w(0.)
                    .child(subject)
                    .child(under(&item.scope, scope_ink)),
            )
            .children(
                item.installed_module
                    .as_deref()
                    .map(|name| under(name, p.ink_2)),
            )
            .child(match &item.unchecked {
                None => quiet(&item.detail, p.ink_3).min_w(0.).pt(S2).truncate(),
                // The rest of the line gives way first, so the words that
                // tell this row from one just read stay whole.
                Some(unchecked) => row()
                    .min_w(0.)
                    .pt(S2)
                    .gap(S4)
                    .child(quiet(unchecked, p.warn).nowrap())
                    .child(
                        quiet(&format!("\u{b7} {}", item.detail), p.ink_3)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    ),
            })
            .children(
                item.standing
                    .as_ref()
                    .zip(rows.shared(at))
                    .map(|(standing, card)| shared::standing_line(standing, card, open, pane, p)),
            )
            .children(status.map(|line| {
                words(line, 11.5, REGULAR, p.ink_2)
                    .min_w(0.)
                    .wrap_anywhere()
            }))
            .children(extra),
    );
    if let Some(control) = &item.revoke {
        let key = format!("permission-revoke-{pane}-{}", item.index);
        let (at, grant) = (item.index, control.grant.clone());
        let mut face = button_face(control.label, false, p);
        if !item.reached {
            // Keep the control's place and its spoken label even while its
            // face is hidden. Hovering the card reveals it without reflow.
            face = face.group_opacity(0., 1.);
        }
        card = card.child(
            el().key(&key)
                .role("button")
                .label(control.label)
                .cursor(Cursor::Pointer)
                .child(face)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    revoke(s, pane, By::Button(at), &grant, tx)
                }),
        );
    }
    // A shared row's Revoke… only opens its review, and is drawn only while
    // the row offers one.
    if let Some(SharedRow::Card(shared)) = &item.shared
        && shared.scopes.is_some()
        && item.standing != Some(Standing::No)
    {
        card = card.child(shared::review_control(
            &shared.identity,
            pane,
            item.reached,
            p,
        ));
    }
    if let Some(SharedRow::Card(shared)) = &item.shared
        && let Some((words, asks)) = match item.standing {
            Some(Standing::Waiting { .. }) => Some((everywhere::CONFIRM_ROW, Asks::Confirm)),
            Some(Standing::No) => Some((everywhere::ALLOW_AGAIN_ROW, Asks::AllowAgain)),
            _ => None,
        }
    {
        let rows = vec![RowId::of(&shared.identity)];
        let key = shared::ask_key(pane, &shared.identity);
        card = card.child(shared::ask_control(key, words, asks, rows, pane, p));
    }
    card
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
        let alfonso = allowed_fonso(s, owner, self.pane);
        let at = self.by.at();
        alfonso == self.alfonso.as_deref()
            && rules::revocable(held, &self.grant)
            && rules::picked(held, alfonso, own.workers, Some(at)).as_ref() == Some(&self.grant)
            && (matches!(self.by, By::Button(_))
                || own.cursor(held, alfonso, self.pane) == Some(at))
            && rules::group_name(held, &s.model, &self.grant) == self.heading
            && mail_connections(&s.data).label(&self.grant) == self.connection_label
    }
}

/// A provider's note needs a review before the removal. Other rows keep
/// their direct press on Revoke.
fn revoke(s: &mut App, pane: u64, by: By, grant: &Grant, tx: &mut Tx) {
    if tx.key_repeat() || !rules::revocable(&s.data.permissions, grant) {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let alfonso = allowed_fonso(s, window, pane).map(str::to_owned);
    let pressed = Pressed {
        pane,
        by,
        grant: grant.clone(),
        alfonso,
        heading: rules::group_name(&s.data.permissions, &s.model, grant),
        connection_label: mail_connections(&s.data).label(grant),
    };
    if grant.removal_note.is_some() || rules::installed_module_denial(grant) {
        removal_note::open_local(s, pressed, tx);
    } else {
        send_revoke(s, pressed, None, tx);
    }
}

/// Uses the same write and computer check for a row press and a reviewed press.
fn send_revoke(s: &mut App, pressed: Pressed, review: Option<u64>, tx: &mut Tx) {
    // Clicks on different rows or reviews never make one double click.
    let press = match (review, pressed.by) {
        (Some(serial), _) => {
            s.press_kind(&crate::dialog::permission_review::revoke_key(serial, 0), tx)
        }
        (None, By::Button(at)) => {
            s.press_kind(&format!("permission-revoke-{}-{at}", pressed.pane), tx)
        }
        (None, By::Key(_)) => s.press_kind("permission-revoke", tx),
    };
    let window = s.windows.id_of(tx.window_key());
    let agent = named_agent(&pressed.grant);
    // What the pane listed, for the connection's arrivals: whether the
    // workers' permissions were unfolded at the press, as none of them is
    // listed while they are folded, and the fleet's own name for an agent
    // over the grant's group, which the model takes up only after the
    // arrivals.
    let workers = s.windows.get(window).panes.permissions.workers;
    let fleet_name = agent.and_then(|agent| s.data.fleet.name(agent).map(str::to_owned));
    let mut seen = (
        Shown::version(&s.data.permissions),
        Shown::version(&s.data.fleet),
        Shown::version(&s.data.connections),
        Shown::version(&s.data.project_computers),
    );
    let arrived = pressed.clone();
    let arrival = move |data: &Data, model: &Model| {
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
                || state.dialog.is_none(),
                |serial| removal_note::current(s, owner, serial),
            ) && state.menu.is_none()
                && s.shown_panes(owner)
                    .contains(&(pressed.pane, Component::Permissions))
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
                    format!("Remove the \"Don't allow\" rule for {name}")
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
                crate::dialog::close(s, tx);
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
/// a press on another row's line about it. Nothing moves once the list has
/// no such row.
fn go_to(s: &mut App, pane: u64, id: &RowId, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let alfonso = allowed_fonso(s, window, pane).map(str::to_owned);
    let alfonso = alfonso.as_deref();
    let held = &s.data.permissions;
    let state = &mut *s.windows.get_mut(window).panes.permissions;
    let workers = state.workers;
    let Some((at, grant)) = (0..)
        .map_while(|at| Some((at, rules::picked(held, alfonso, workers, Some(at))?)))
        .find(|(_, grant)| {
            grant
                .identity()
                .is_some_and(|identity| RowId::of(&identity) == *id)
        })
    else {
        return;
    };
    tx.scroll_into_view_in(viewport(pane), row_key(pane, at, &grant, held));
    state.reach(pane, Some(at), Some(grant));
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
    let alfonso = allowed_fonso(s, window, pane).map(str::to_owned);
    let alfonso = alfonso.as_deref();
    let held = &s.data.permissions;
    let removals = &s.data.permission_removals;
    let state = &mut *s.windows.get_mut(tx.window_key()).panes.permissions;
    // A row that took the place of the one reached is not reached.
    let cursor = state.cursor(held, alfonso, pane);
    if let Some(by) = step_key(&ev.key) {
        let at = rules::step(held, alfonso, state.workers, cursor, by);
        let grant = at.and_then(|at| rules::picked(held, alfonso, state.workers, Some(at)));
        if let Some(index) = at
            && let Some(grant) = &grant
        {
            tx.scroll_into_view_in(viewport(pane), row_key(pane, index, grant, held));
        }
        state.reach(pane, at, grant);
        return true;
    }
    if unfolds(&ev.key) {
        // Only a shared permission read completely has computers to show.
        let Some(grant) = rules::picked(held, alfonso, state.workers, cursor)
            .filter(|grant| grant.shared.is_some() && !grant.flagged())
        else {
            return false;
        };
        let Some(identity) = grant.identity() else {
            return false;
        };
        state.toggle(pane, identity, rules::starts_unfolded(removals, &grant));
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
            state
                .workers
                .toggle_from_key(state.cursor.entry(pane).or_default());
            state.reached.remove(&pane);
            true
        }
        Some(rules::Key::Revoke) => {
            if let Some(at) = cursor
                && let Some(grant) = rules::picked(held, alfonso, state.workers, Some(at))
            {
                // On a shared row the key opens its review, as Revoke…
                // does; it never removes anything itself. On a "no" that
                // only a signature lifts it does nothing: the key takes
                // away, and lifting a "no" gives.
                if state.is_no(&grant) {
                    return true;
                }
                if grant.shared.is_none() {
                    revoke(s, pane, By::Key(at), &grant, tx);
                } else if let Some(identity) = grant.identity() {
                    crate::dialog::permission_review::open(s, pane, &identity, tx);
                }
            }
            true
        }
        None => false,
    }
}

// ---- The email rule form and paired computers' lists
//
// The page's own way into the standing email rule form and into another
// computer's list of permissions. Used by tests only, through the window as a
// person would.

/// Opens the email rule form over the window `tx` runs in, from the
/// Permissions pane `pane` shown there, and keeps the element that has the
/// keyboard now, or else the pane itself, to give it back once a save
/// closes the form. Nothing opens from a window that doesn't show that
/// pane. Returns the form's opening.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn open_email_rule(s: &mut App, pane: u64, tx: &mut Tx) -> Option<Opening> {
    let window = s.windows.id(tx.window_key())?;
    if !s
        .shown_panes(window)
        .contains(&(pane, Component::Permissions))
    {
        return None;
    }
    let focus = tx
        .focused()
        .map_or_else(|| crate::holder::pane_key(pane), str::to_owned);
    crate::dialog::email_rule::open(s, window, Some(focus))
}

/// A Permissions pane's want of one paired computer's list: the computer,
/// by its machine id, and the want, which no other pane or form shares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PairedList {
    machine: String,
    interest: Interest,
    pane: u64,
}

impl PairedList {
    /// The paired computer whose list this is, by its machine id.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn machine(&self) -> &str {
        &self.machine
    }
}

/// Declares that the Permissions pane `pane` in `window` wants the list of
/// the paired computer `machine` read, over that computer's own link, and
/// returns the want to read its rows by and to withdraw. None, and nothing
/// is kept, unless the window shows that pane and `machine` is a machine
/// id: a name or a pairing's fingerprint never finds a computer. Nothing is
/// read until the app can tell that computer apart from every other, by
/// its machine id over its own pairing ([`Data::want_paired_permissions`]).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn want_paired_list(
    s: &mut App,
    window: WindowId,
    pane: u64,
    machine: &str,
) -> Option<PairedList> {
    if !s.windows.has(window)
        || !s
            .shown_panes(window)
            .contains(&(pane, Component::Permissions))
    {
        return None;
    }
    let interest = Interest {
        window,
        opening: crate::dialog::email_rule::next_serial(),
    };
    s.data
        .want_paired_permissions(machine, interest)
        .then(|| PairedList {
            machine: machine.to_owned(),
            interest,
            pane,
        })
}

/// Withdraws `list`'s want: the computer is read no more for it, while
/// every other want, save or revoke still has its own reads.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn withdraw_paired_list(s: &mut App, list: &PairedList) {
    s.data
        .withdraw_paired_permissions(&list.machine, list.interest);
}

/// The rows of `list`'s computer as held now, and whether they may be
/// revoked: they were read over that computer's current link with no
/// failed read since. None until its list was read.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn paired_rows<'a>(s: &'a App, list: &PairedList) -> Option<PairedRows<'a>> {
    s.data.paired_permissions(&list.machine)
}

/// Revokes `grant`, a row of `list`'s computer, for the press `tx` handles
/// in the window that wants the list, through that window's input gate
/// ([`App::revoke_paired_email`]). A press in any other window revokes
/// nothing. Says whether the revoke went.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn revoke_paired_row(
    s: &mut App,
    list: &PairedList,
    grant: &Grant,
    tx: &mut Tx,
) -> bool {
    if s.windows.id(tx.window_key()) != Some(list.interest.window) {
        return false;
    }
    if grant.removal_note.is_some() {
        removal_note::open_paired(s, list, grant, tx);
        return false;
    }
    s.revoke_paired_email(&list.machine, grant, tx)
}

#[cfg(test)]
mod email_tests;
#[cfg(test)]
mod failed_tests;
#[cfg(test)]
mod last_read_tests;
#[cfg(test)]
mod shared_tests;
#[cfg(test)]
pub(crate) mod tests;
