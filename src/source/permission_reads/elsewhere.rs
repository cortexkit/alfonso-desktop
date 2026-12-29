//! What the Permissions page draws of the person's other computers: which are
//! paired, how each one's list can be read now, and the lists themselves,
//! which their schedules ([`super::paired`]) hold.
//!
//! The schedules change with every read. A pane is built again only when
//! [`Elsewhere`] is written, and that happens only when something it draws
//! changed: a list that says the same as before, or another time of the same
//! list, writes nothing.

use std::collections::HashSet;
use std::sync::LazyLock;

use alfonso_core::panes::permissions::Removals;
use alfonso_core::panes::permissions::elsewhere::Reach;
use alfonso_core::wire::permissions::{ListSource, Permissions};

use super::paired::{self, Interest, machine_id, route_now};
use crate::shown::Shown;
use crate::source::Data;
use crate::state::App;
use crate::views::Component;

/// What the page draws of the paired computers beside their lists.
#[derive(Default)]
pub(crate) struct Elsewhere {
    computers: Vec<Computer>,
    /// How many times it was written.
    written: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Computer {
    /// Its machine id; none where its pairing doesn't give one, or gives one
    /// that names no single computer.
    machine: Option<String>,
    fingerprint: String,
    reach: Reach,
    // The Dismiss operation can be given or withdrawn without changing
    // the paired computer's permission to share or revoke grants.
    notice_link: Option<u64>,
}

/// One paired computer as the page draws it, without its name.
pub(crate) struct Held<'a> {
    /// Its machine id, or for one that can't be read the key of its pairing.
    pub(crate) machine: &'a str,
    pub(crate) fingerprint: &'a str,
    pub(crate) reach: Reach,
    pub(crate) held: &'a Permissions,
    pub(crate) removals: &'a Removals,
    pub(crate) read_at: Option<i64>,
}

/// Stands for the list of a computer that was never read.
static UNREAD: LazyLock<(Permissions, Removals)> = LazyLock::new(Default::default);

/// Whether the account's list of computers doesn't say that the paired
/// computer `fingerprint` is out of reach. A link can still be there then,
/// and a read over it would only run into its time limit.
pub(crate) fn connected(data: &Data, fingerprint: &str) -> bool {
    let inventory = Shown::peek(&data.computers).inventory.as_ref();
    let device = inventory.and_then(|inventory| {
        inventory
            .devices
            .iter()
            .find(|device| device.fingerprint == fingerprint)
    });
    device.is_none() || alfonso_core::panes::computers::connected(device)
}

fn reach(data: &Data, machine: Option<&str>, fingerprint: &str) -> Reach {
    let Some(machine) = machine else {
        return Reach::Away;
    };
    if !connected(data, fingerprint)
        || Shown::peek(&data.computer_bindings)
            .get(fingerprint)
            .is_none()
    {
        return Reach::Away;
    }
    // Its catalog comes a moment after its link.
    let Some(route) = route_now(data, machine) else {
        return Reach::Reading;
    };
    match route.lists(machine) {
        None => return Reach::Reading,
        Some(false) => return Reach::Older,
        Some(true) => {}
    }
    match data.permission_reads.paired.machines.get(machine) {
        Some(schedule) if schedule.current_over(&route) => {
            if route.shared(machine) == Some(true) {
                Reach::Ready
            } else {
                Reach::ReadOnly
            }
        }
        Some(schedule) if schedule.failed_over(&route) => Reach::Failed,
        _ => Reach::Reading,
    }
}

impl Data {
    /// The paired computers the page lists permissions of, in the account's
    /// order. A draw that reads them is built again when any of it changes.
    pub(crate) fn permissions_elsewhere(&self) -> Vec<Held<'_>> {
        self.permission_computers().collect()
    }

    /// Details uses only the computer holding its Fonso.
    pub(crate) fn permission_computer(&self, machine: &str) -> Option<Held<'_>> {
        self.permission_computers()
            .find(|one| one.machine == machine)
    }

    fn permission_computers(&self) -> impl Iterator<Item = Held<'_>> {
        let schedules = &self.permission_reads.paired.machines;
        self.elsewhere.computers.iter().map(move |computer| {
            let machine = computer.machine.as_deref();
            let schedule = machine.and_then(|machine| schedules.get(machine));
            let (held, removals) = schedule.map_or((&UNREAD.0, &UNREAD.1), |schedule| {
                (&schedule.held, &schedule.removals)
            });
            Held {
                machine: machine.unwrap_or(&computer.fingerprint),
                fingerprint: &computer.fingerprint,
                reach: computer.reach,
                held,
                removals,
                read_at: schedule.and_then(|schedule| schedule.read_at),
            }
        })
    }
}

/// The panes of the Permissions page now in sight in any window want every
/// paired computer's list.
pub(crate) fn follow_pages(s: &mut App) {
    let mut pages = HashSet::new();
    if !s.sample() {
        for window in s.windows.ids() {
            for (pane, component) in s.panes_in_sight(window) {
                if component == Component::Permissions {
                    pages.insert(Interest {
                        window,
                        opening: pane,
                    });
                }
            }
        }
    }
    s.data.page_wants(pages);
    let details = if s.sample() {
        Vec::new()
    } else {
        s.windows
            .ids()
            .into_iter()
            .filter_map(|window| {
                let agent = crate::dialog::details::permissions_in_sight(s, window)?;
                Some((
                    window,
                    crate::dialog::details::permissions_machine(&s.data, agent)?.to_owned(),
                ))
            })
            .collect()
    };
    s.data.details_want(details);
}

/// Brings what the page draws of the other computers up to date with their
/// schedules, their links and what they share. Says whether any of it
/// changed. The design sample keeps what its picture was given.
pub(crate) fn settle(s: &mut App) -> bool {
    if s.sample() {
        return false;
    }
    let now = s.app_clock_ms();
    let data = &mut s.data;
    let entries = data.links.paired_entries();
    let computers: Vec<(Option<String>, String)> = entries
        .iter()
        .map(|entry| {
            // Two pairings with one machine id say nothing of which is it.
            let machine = entry.box_id.filter(|machine| {
                machine_id(machine)
                    && entries
                        .iter()
                        .filter(|other| other.box_id == Some(machine))
                        .count()
                        == 1
            });
            (machine.map(str::to_owned), entry.fingerprint.to_owned())
        })
        .collect();
    let mut changed = false;
    for (machine, fingerprint) in &computers {
        let name = data.known_computer_name(fingerprint);
        let Some(schedule) = machine
            .as_ref()
            .and_then(|machine| data.permission_reads.paired.machines.get_mut(machine))
        else {
            continue;
        };
        if std::mem::take(&mut schedule.answered) {
            // Only drawn once the computer is out of reach, which is a
            // change of its own.
            schedule.read_at = Some(now);
        }
        let source = ListSource::Paired(name.unwrap_or_default());
        if schedule.held.source != source {
            schedule.held.source = source;
            schedule.changed = true;
        }
        changed |= std::mem::take(&mut schedule.changed);
    }
    let computers: Vec<Computer> = computers
        .into_iter()
        .map(|(machine, fingerprint)| Computer {
            reach: reach(data, machine.as_deref(), &fingerprint),
            notice_link: machine.as_deref().and_then(|id| {
                let notice = data
                    .permission_reads
                    .paired
                    .machines
                    .get(id)?
                    .held
                    .inventory
                    .as_ref()?
                    .restored?;
                paired::dismissal::Target::for_notice(data, Some(id), notice)
                    .map(|target| target.binding())
            }),
            machine,
            fingerprint,
        })
        .collect();
    changed |= Shown::peek(&data.elsewhere).computers != computers;
    if changed {
        Shown::apply(&mut data.elsewhere, |held| {
            held.computers = computers;
            held.written += 1;
            true
        });
    }
    changed
}

/// How many times what the page draws of the other computers was written.
pub(crate) fn written(data: &Data) -> u64 {
    Shown::peek(&data.elsewhere).written
}

/// Whether a press on a row of the paired computer `machine` may go there:
/// the page draws its buttons as working, and nothing changed since.
pub(crate) fn ready(data: &Data, machine: &str) -> bool {
    Shown::peek(&data.elsewhere)
        .computers
        .iter()
        .any(|held| held.machine.as_deref() == Some(machine) && held.reach == Reach::Ready)
        && paired::removal_link(data, machine).is_some()
}

/// For a picture: the page lists `computers`, each by its machine id with
/// what `held` gives of it. A picture has no link, so nothing is read or
/// revoked.
pub(crate) fn scene(
    s: &mut App,
    computers: Vec<(String, String, Reach, Option<i64>, Permissions)>,
) {
    let listed = computers
        .into_iter()
        .map(|(machine, fingerprint, reach, read_at, held)| {
            let schedule = s
                .data
                .permission_reads
                .paired
                .machines
                .entry(machine.clone())
                .or_default();
            schedule.held = held;
            schedule.read_at = read_at;
            Computer {
                machine: Some(machine),
                fingerprint,
                reach,
                notice_link: None,
            }
        })
        .collect();
    Shown::apply(&mut s.data.elsewhere, |held| {
        held.computers = listed;
        true
    });
}
