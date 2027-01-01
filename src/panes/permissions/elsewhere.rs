//! The rows of the person's other computers in the Permissions list: which
//! computers they come from and what each is called, how the keyboard and a
//! press name one, and what keeps a row where it is while another computer's
//! answer adds rows above it.
//!
//! The page never tells the computers apart by a name or by a row's id: each
//! row, key and press carries its computer's machine id.

use std::cell::Cell;

use alfonso_core::panes::permissions::Shown;
use alfonso_core::panes::permissions::elsewhere::{self as rules, Listed, There};
use alfonso_core::wire::permissions::{Grant, Permissions};
use rune::Tx;

use super::{Component, Selection, State, shared};
use crate::source::permission_reads::elsewhere::{self as reads, Held};
use crate::state::App;

/// The paired computers whose permissions the page lists, each with its
/// name.
pub(crate) struct Others<'a>(Vec<(Held<'a>, String)>);

/// What the page calls the paired computer `held`. The one place on this
/// page that names another computer.
fn name(s: &App, held: &Held<'_>) -> String {
    s.data
        .known_computer_name(held.fingerprint)
        .unwrap_or_else(|| "Another computer".into())
}

impl<'a> Others<'a> {
    pub(crate) fn of(s: &'a App) -> Self {
        let held = s.data.permissions_elsewhere();
        Self(
            held.into_iter()
                .map(|held| {
                    let name = name(s, &held);
                    (held, name)
                })
                .collect(),
        )
    }

    pub(crate) fn there(&self) -> Vec<There<'_>> {
        self.0
            .iter()
            .map(|(held, name)| There {
                machine: held.machine,
                name,
                reach: held.reach,
                held: held.held,
                removals: held.removals,
                read_at: held.read_at,
            })
            .collect()
    }
}

/// `run` with the paired computer `machine` as the page lists it now; none
/// once it lists it no more.
pub(crate) fn with<T>(
    s: &App,
    machine: &str,
    run: impl FnOnce(&There<'_>) -> Option<T>,
) -> Option<T> {
    with_source(s, machine, false, run)
}

pub(crate) fn with_source<T>(
    s: &App,
    machine: &str,
    in_details: bool,
    run: impl FnOnce(&There<'_>) -> Option<T>,
) -> Option<T> {
    let others = if in_details {
        let held = s.data.permission_computer(machine)?;
        let name = name(s, &held);
        Others(vec![(held, name)])
    } else {
        Others::of(s)
    };
    let there = others.there();
    run(there.iter().find(|one| one.machine == machine)?)
}

/// The question about `grant`, a permission of `machine` alone, as the page
/// would ask it now; none while it can't be revoked.
pub(super) fn question_from(
    s: &App,
    machine: &str,
    grant: &Grant,
    in_details: bool,
) -> Option<rules::Question> {
    reads::ready(&s.data, machine).then(|| asked_from(s, machine, grant, in_details))?
}

/// The words of that question, whether or not it can be revoked.
pub(super) fn asked(s: &App, machine: &str, grant: &Grant) -> Option<rules::Question> {
    asked_from(s, machine, grant, false)
}

fn asked_from(s: &App, machine: &str, grant: &Grant, in_details: bool) -> Option<rules::Question> {
    let labels = super::super::projects::computer_labels(s);
    with_source(s, machine, in_details, |one| {
        let shown = Shown {
            alfonso: None,
            names: &s.data.module_names,
            computers: Some(&labels),
            called: &s.data.machines(),
            connections: alfonso_core::panes::permissions::Connections::unsaid(),
            computer: Some(one.name),
            zone: s.zone(),
        };
        Some(rules::question(one, &s.model, grant, &shown))
    })
}

/// `key` for a row of the paired computer `machine`: ids are unique only
/// within their own computer.
pub(super) fn on(key: String, machine: Option<&str>) -> String {
    match machine {
        Some(machine) => format!("{key}@{}:{machine}", machine.len()),
        None => key,
    }
}

/// The part of a key that names `grant` within its computer's list.
fn grant_key(grant: &Grant) -> String {
    match grant.identity() {
        Some(identity) => shared::identity_key(&identity),
        None => format!("{:?}-{:?}", grant.module, grant.id),
    }
}

/// The list row of `grant` of `machine` in pane `pane`.
pub(super) fn row_key(pane: u64, machine: &str, grant: &Grant) -> String {
    on(
        format!("permission-there-row-{pane}-{}", grant_key(grant)),
        Some(machine),
    )
}

/// Its card.
pub(crate) fn card_key(pane: u64, machine: &str, grant: &Grant) -> String {
    on(
        format!("permission-there-{pane}-{}", grant_key(grant)),
        Some(machine),
    )
}

/// Its Revoke….
pub(crate) fn revoke_key(pane: u64, machine: &str, grant: &Grant) -> String {
    on(
        format!("permission-there-revoke-{pane}-{}", grant_key(grant)),
        Some(machine),
    )
}

/// A permission as the keyboard and a press on another row's line reach it.
pub(super) struct Row {
    /// The paired computer it is on; none for this one.
    pub(super) machine: Option<String>,
    /// Its place among the permissions of its own computer.
    pub(super) index: usize,
    pub(super) grant: Grant,
}

impl Row {
    fn of(listed: &Listed<'_>, there: &[There<'_>]) -> Self {
        Self {
            machine: listed
                .source
                .checked_sub(1)
                .map(|at| there[at].machine.to_owned()),
            index: listed.index,
            grant: listed.grant.clone(),
        }
    }

    pub(super) fn key(&self, pane: u64) -> String {
        match &self.machine {
            Some(machine) => row_key(pane, machine, &self.grant),
            None => super::row_key(pane, &self.grant),
        }
    }
}

/// The rows of a pane in order, and the one its keyboard is on. With no
/// other computer they are the rows of this computer's list, by their places
/// there.
pub(super) struct Order<'a> {
    listed: Vec<Listed<'a>>,
    there: Vec<There<'a>>,
    pub(super) at: Option<usize>,
}

impl<'a> Order<'a> {
    pub(super) fn of(
        held: &'a Permissions,
        others: &'a Others<'_>,
        state: &State,
        alfonso: Option<&str>,
        pane: u64,
        visible: Option<&std::collections::BTreeSet<(Option<String>, usize)>>,
    ) -> Self {
        let there = others.there();
        let mut listed = rules::listed(held, &there, alfonso, state.workers);
        if let Some(visible) = visible {
            listed.retain(|one| {
                let machine = one
                    .source
                    .checked_sub(1)
                    .map(|at| there[at].machine.to_owned());
                visible.contains(&(machine, one.index))
            });
        }
        let on = state.there.get(&pane);
        let own = state.cursor(held, alfonso, pane);
        let at = listed.iter().position(|row| match (on, row.source) {
            (Some(on), 1..) => there[row.source - 1].machine == on.machine && on.row.is(row.grant),
            (None, 0) => own == Some(row.index),
            _ => false,
        });
        Self { listed, there, at }
    }

    pub(super) fn row(&self, at: usize) -> Option<Row> {
        self.listed.get(at).map(|row| Row::of(row, &self.there))
    }

    /// Ask the virtual list to mount the whole card when an arrow reaches
    /// an extra, whose own line is not a virtual row.
    pub(super) fn scroll_key(&self, at: usize, pane: u64) -> Option<String> {
        let line = self.listed.get(at)?;
        let first = line
            .grant
            .ends_with_row
            .as_ref()
            .and_then(|parent| {
                self.listed[..at].iter().rposition(|one| {
                    one.source == line.source
                        && one.grant.module == line.grant.module
                        && &one.grant.id == parent
                        && !one.grant.dependents.is_empty()
                })
            })
            .unwrap_or(at);
        self.row(first).map(|head| head.key(pane))
    }

    pub(super) fn step(&self, by: isize) -> Option<usize> {
        alfonso_core::panes::asks::step(self.at, self.listed.len(), by).or(self.at)
    }

    /// The row that stands for the one with `module` and `id` in the list of
    /// `machine`, which is this computer's where none is given.
    pub(super) fn find(
        &self,
        machine: Option<&str>,
        id: &alfonso_core::panes::permissions::everywhere::RowId,
        held: &Permissions,
    ) -> Option<usize> {
        let (source, inventory) = match machine {
            None => (0, held.inventory.as_ref()?),
            Some(machine) => {
                let at = self.there.iter().position(|one| one.machine == machine)?;
                (at + 1, self.there[at].held.inventory.as_ref()?)
            }
        };
        let grant = inventory.shown().find(|grant| id.names(grant))?;
        rules::place_of(&self.listed, source, grant)
    }

    /// The row the keyboard is on as the rules count it: its list and its
    /// place there.
    pub(super) fn reached(&self) -> Option<(usize, usize)> {
        let row = self.listed.get(self.at?)?;
        Some((row.source, row.index))
    }
}

/// The row of another computer that a pane's keyboard is on.
pub(super) struct Reached {
    pub(super) machine: String,
    pub(super) row: Selection,
}

/// Keeps the row under the pointer, or else the one the keyboard is on,
/// where it is on the screen while another computer's answer adds rows to
/// the list or takes some away. Each window does it in the poll before it
/// draws the change. The room this needs under a short list goes once
/// neither the pointer nor the keyboard is in the list. Says whether the
/// window has to be drawn again.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let changed = reads::settle(s);
    let window = s.windows.id_of(tx.window_key());
    let left: Vec<u64> = s
        .windows
        .get(window)
        .panes
        .permissions
        .kept
        .iter()
        .copied()
        .filter(|pane| {
            !tx.is_hovered(&super::viewport(*pane))
                && !tx.focus_within(&crate::holder::pane_key(*pane))
        })
        .collect();
    if !left.is_empty() {
        let kept = &mut s.windows.get_mut(window).panes.permissions.kept;
        kept.retain(|pane| !left.contains(pane));
    }
    let written = reads::written(&s.data);
    let state = &s.windows.get(window).panes.permissions;
    if state.drawn_there.replace(written) == written {
        return changed || !left.is_empty();
    }
    let panes: Vec<u64> = s
        .shown_panes(window)
        .into_iter()
        .filter(|(pane, component)| {
            *component == Component::Permissions && !super::history::active(s, window, *pane)
        })
        .map(|(pane, _)| pane)
        .collect();
    let mut keep = Vec::new();
    for pane in panes {
        let others = Others::of(s);
        let alfonso = super::allowed_fonso(s, window, pane);
        let held = &s.data.permissions;
        let visible = super::matches_in(s, window, pane);
        let order = Order::of(held, &others, state, alfonso, pane, visible.as_ref());
        let keys = (0..order.listed.len()).filter_map(|at| order.scroll_key(at, pane));
        let under_pointer = keys.into_iter().find(|key| tx.is_hovered(key));
        let row = under_pointer.or_else(|| {
            tx.focus_within(&crate::holder::pane_key(pane))
                .then(|| order.scroll_key(order.at?, pane))
                .flatten()
        });
        keep.extend(row.map(|key| (pane, key)));
    }
    for (pane, key) in keep {
        s.windows
            .get_mut(window)
            .panes
            .permissions
            .kept
            .insert(pane);
        tx.keep_on_screen(key);
    }
    true
}

/// How often the page drew what other computers say, as each window last saw
/// it ([`poll`]).
pub(super) type Drawn = Cell<u64>;
