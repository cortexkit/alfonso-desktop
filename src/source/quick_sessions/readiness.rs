//! Readiness for new quick-session interactions. A binding is ready only once
//! it was registered.
//!
//! This computer's connection is registered while the module catalog read
//! over it lists every operation a quick session needs ([`NEEDS`]). A paired
//! computer's link is registered while that computer's own catalog, which the
//! link holds, offers them all. Neither catalog says anything about another
//! computer. Tests can register stand-ins with a folder of their own for
//! saved chats.

use std::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
use std::path::PathBuf;
use std::sync::Arc;

use alfonso_core::panes::hire::computers::Reach;
use alfonso_core::panes::projects::placement::Computers;

use alfonso_core::panes::projects::removal::served::serves;
use alfonso_core::wire::Op;
use alfonso_core::wire::bindings::Computer;
use alfonso_core::wire::quick_sessions::RENAME_CAPABILITY;
use subc_client_rs::CatalogList;

use super::{App, Binding, Conn, Data, LinkAnswer, OwnerKey, Shown, local_link};
use crate::source::project_computers::reach_for;

/// Every operation of Agent Coordination a quick session needs: its list and
/// the watch over it, the first message, the personas to choose from and the
/// change of the three offered, and deleting it. The chat itself is read and
/// written as any other.
pub(crate) const NEEDS: [Op; 6] = [
    Op::CoreSessionList,
    Op::CoreSessionWatch,
    Op::CoreSessionOpen,
    Op::CoreSessionPersonas,
    Op::CoreSessionSetPersonas,
    Op::CoreSessionDelete,
];

/// Records whether the module catalog of the daemon connection `epoch` lists
/// every operation a quick session needs. The next pass acts on it.
pub(in crate::source) fn observe_served(data: &mut Data, epoch: u64, catalog: &CatalogList) {
    crate::source::programs::observe(data, Some((epoch, serves(catalog, Op::CoreChatHosts))));
    super::restore::observe(
        data,
        serves(catalog, Op::HarnessChooseFolder).then_some(epoch),
    );
    data.quick_sessions.interactions.served = Some(Served {
        epoch,
        all: NEEDS.into_iter().all(|op| serves(catalog, op)),
        rename: catalog.modules.iter().any(|module| {
            module.is_running()
                && alfonso_core::wire::served::lists(module, Op::CoreSessionRename)
                && module
                    .capabilities
                    .as_ref()
                    .is_some_and(|caps| caps.provides.iter().any(|cap| cap == RENAME_CAPABILITY))
        }),
    });
}

/// A rename belongs to the computer that listed the session. Older
/// computers can still offer all the other quick-session operations.
pub(super) fn rename_offered(s: &App, owner: &OwnerKey) -> bool {
    let Some(ready) = ready_for(s, owner) else {
        return false;
    };
    let data = &s.data;
    if s.live.is_none() && data.quick_sessions.interactions.rename_picture.as_ref() == Some(owner) {
        return true;
    }
    match &ready.binding.conn {
        Conn::Here(consumer) => data
            .quick_sessions
            .interactions
            .served
            .is_some_and(|served| served.epoch == consumer.current_epoch() && served.rename),
        Conn::Paired {
            fingerprint, link, ..
        } => {
            let Some(current) = data.computer_bindings.get(fingerprint) else {
                return false;
            };
            if !matches!(&current.computer, Computer::Paired { link: held, .. } if Arc::ptr_eq(held, link))
            {
                return false;
            }
            data.details_actions
                .offers
                .catalog(fingerprint, current)
                .is_some_and(|catalog| {
                    catalog.provides_for(current, Op::CoreSessionRename, RENAME_CAPABILITY)
                })
        }
    }
}

/// The paired computers, by fingerprint, whose offers quick sessions need
/// observed: every one with a link, since the New menu and a form's list of
/// computers say of each whether a session can start there. The observation
/// reads what a link already holds and asks the computer nothing.
pub(crate) fn offers_needed(data: &Data) -> BTreeSet<String> {
    #[cfg(test)]
    if data.quick_sessions.interactions.isolated.is_some() {
        return BTreeSet::new();
    }
    Shown::peek(&data.computer_bindings)
        .iter()
        .filter(|(_, binding)| matches!(binding.computer, Computer::Paired { .. }))
        .map(|(fingerprint, _)| fingerprint.to_owned())
        .collect()
}

/// How the paired computer `fingerprint` can be reached for a quick session
/// now.
fn paired_reach(data: &Data, fingerprint: &str) -> Reach {
    reach_for(data, NEEDS, fingerprint)
}

/// Those of `bindings` over a paired computer's link whose catalog, read
/// over that very link, offers all a quick session needs.
pub(super) fn serving(data: &Data, bindings: &[Binding]) -> BTreeSet<OwnerKey> {
    #[cfg(test)]
    if data.quick_sessions.interactions.isolated.is_some() {
        return BTreeSet::new();
    }
    let held = Shown::peek(&data.computer_bindings);
    bindings
        .iter()
        .filter(|binding| {
            let Conn::Paired {
                fingerprint, link, ..
            } = &binding.conn
            else {
                return false;
            };
            let same = held.get(fingerprint).is_some_and(|held| {
                matches!(&held.computer, Computer::Paired { link: now, .. }
                    if Arc::ptr_eq(now, link))
            });
            same && paired_reach(data, fingerprint) == Reach::Ready
        })
        .map(|binding| binding.owner.clone())
        .collect()
}

/// Whether a computer this app is paired with, or this one, lists what a
/// quick session needs. The pass then
/// works out the links before a window shows the Sessions list, so that the
/// New menu can offer one.
pub(super) fn wanted(s: &App) -> bool {
    let held = &s.data.quick_sessions.interactions;
    #[cfg(test)]
    if held.isolated.is_some() {
        return false;
    }
    held.served.is_some_and(|served| served.all)
        || offers_needed(&s.data)
            .iter()
            .any(|fingerprint| paired_reach(&s.data, fingerprint) == Reach::Ready)
}

/// How the computer `owner` can be reached for a quick session now, the
/// paired one with `fingerprint` or, with none, this one.
pub(super) fn reach(s: &App, owner: Option<&OwnerKey>, fingerprint: Option<&str>) -> Reach {
    if owner.is_some_and(|owner| ready_for(s, owner).is_some()) {
        return Reach::Ready;
    }
    let reach = match fingerprint {
        Some(fingerprint) => paired_reach(&s.data, fingerprint),
        None if !s.data.link.is_connected() => Reach::Away,
        None => match s.data.quick_sessions.interactions.served {
            Some(served) if !served.all => Reach::TooOld,
            _ => Reach::Checking,
        },
    };
    // Its catalog has all, but the pass hasn't proved its link yet.
    if reach == Reach::Ready {
        Reach::Checking
    } else {
        reach
    }
}

/// The connection changed: what the earlier one served no longer applies.
pub(in crate::source) fn forget_served(data: &mut Data) {
    crate::source::programs::observe(data, None);
    suspend(data);
}

pub(in crate::source) fn catalog_relisting(data: &mut Data) {
    crate::source::programs::relist_here(data);
    suspend(data);
}

fn suspend(data: &mut Data) {
    super::restore::observe(data, None);
    data.quick_sessions.interactions.served = None;
}

/// What this computer's module catalog said over one daemon connection.
#[derive(Clone, Copy)]
struct Served {
    epoch: u64,
    /// Whether it lists all of [`NEEDS`].
    all: bool,
    rename: bool,
}

#[derive(Default)]
pub(super) struct Readiness {
    links: BTreeMap<OwnerKey, Registered>,
    /// None until the catalog of the connection now was read.
    served: Option<Served>,
    rename_picture: Option<OwnerKey>,
    #[cfg(test)]
    isolated: Option<Isolation>,
}

impl Readiness {
    /// The folder a test's interactions save their chats in.
    #[cfg(test)]
    pub(super) fn cache(&self) -> Option<&std::path::Path> {
        self.isolated.as_ref().map(|held| held.cache.as_path())
    }

    /// Whether the catalog of some connection to this computer lists what a
    /// quick session needs.
    #[cfg(test)]
    pub(super) fn serves(&self) -> bool {
        self.served.is_some_and(|served| served.all)
    }

    /// Registers each link among `bindings` whose own computer's catalog has
    /// what a quick session needs, and lets go of the others: this
    /// computer's by the module catalog read over the same connection, and a
    /// paired one's while it is in `serving` ([`serving`]). A link a test
    /// registered stays that test's.
    pub(super) fn follow(&mut self, bindings: &[Binding], serving: &BTreeSet<OwnerKey>) {
        #[cfg(test)]
        if self.isolated.is_some() {
            return;
        }
        self.links = bindings
            .iter()
            .filter_map(|binding| {
                let local_epoch = match &binding.conn {
                    Conn::Here(consumer) => {
                        let epoch = consumer.current_epoch();
                        self.served
                            .filter(|served| served.all && served.epoch == epoch)?;
                        Some(epoch)
                    }
                    Conn::Paired { .. } => {
                        serving.contains(&binding.owner).then_some(())?;
                        None
                    }
                };
                let registered = Registered {
                    binding: binding.clone(),
                    local_epoch,
                    scene: false,
                };
                Some((binding.owner.clone(), registered))
            })
            .collect();
    }
}

#[cfg(test)]
impl super::Host {
    /// Has quick sessions need nothing of any computer, for a test of what
    /// other places need.
    pub(crate) fn need_nothing(&mut self) {
        let directory = super::recorders::Sandbox::new();
        self.interactions.isolated = Some(Isolation {
            cache: directory.0.clone(),
            _directory: directory,
        });
    }
}

#[cfg(test)]
struct Isolation {
    cache: PathBuf,
    _directory: super::recorders::Sandbox,
}

struct Registered {
    binding: Binding,
    /// A local consumer keeps the same address across reconnections.
    local_epoch: Option<u64>,
    /// Stands in a picture, over a link that carries nothing.
    scene: bool,
}

/// A checked route, not a gate authorization. Check again before each
/// delayed step rather than keeping this across an update.
pub(crate) struct Ready<'a> {
    pub(crate) binding: &'a Binding,
}

/// Allows an entry before a computer is chosen, not any operation on it.
pub(crate) fn entry_ready(s: &App) -> bool {
    s.data
        .quick_sessions
        .bindings
        .iter()
        .any(|binding| ready_for(s, &binding.owner).is_some())
}

/// The chosen computer's current readiness, for both reads and gated writes.
pub(crate) fn ready_for<'a>(s: &'a App, owner: &OwnerKey) -> Option<Ready<'a>> {
    let host = &s.data.quick_sessions;
    let registered = host.interactions.links.get(owner)?;
    let current = host
        .bindings
        .iter()
        .find(|binding| &binding.owner == owner)?;
    if host.dropped.contains(owner) || !registered.matches(current) {
        return None;
    }
    if registered.scene {
        // No picture has a connection, so none can show a link that a
        // window with one would act on.
        return s.live.is_none().then_some(Ready { binding: current });
    }

    // The account or directory can learn of a change before the rail's
    // next pass. Do not send to the link that pass is about to replace.
    let here = Shown::peek(&s.data.project_computers).this_computer();
    let paired = s.data.links.paired_entries();
    let unchanged = match &current.conn {
        Conn::Here(consumer) => {
            here == Some(owner.as_str())
                && !paired.iter().any(|entry| entry.box_id == here)
                && s.live
                    .as_ref()
                    .and_then(|live| local_link(live, &s.data))
                    .is_some_and(|local| {
                        Arc::ptr_eq(consumer, &local.consumer)
                            && registered.local_epoch == Some(local.epoch)
                    })
        }
        Conn::Paired {
            fingerprint, link, ..
        } => {
            matches!(s.data.links.link_for(fingerprint), LinkAnswer::Ready(now) if Arc::ptr_eq(&now, link))
                && Computers::new(here, paired)
                    .candidates()
                    .iter()
                    .any(|entry| {
                        entry.fingerprint == fingerprint && entry.machine == owner.as_str()
                    })
        }
    };
    unchanged.then_some(Ready { binding: current })
}

impl Registered {
    fn matches(&self, current: &Binding) -> bool {
        self.binding.owner == current.owner
            && self.binding.generation == current.generation
            && exact_transport(&self.binding.conn, &current.conn)
    }
}

/// Whether `a` and `b` are the very same transport: one local client, or
/// one paired computer's link under the same fingerprint.
pub(crate) fn exact_transport(a: &Conn, b: &Conn) -> bool {
    match (a, b) {
        (Conn::Here(a), Conn::Here(b)) => Arc::ptr_eq(a, b),
        (
            Conn::Paired {
                fingerprint: af,
                link: a,
                ..
            },
            Conn::Paired {
                fingerprint: bf,
                link: b,
                ..
            },
        ) => af == bf && Arc::ptr_eq(a, b),
        _ => false,
    }
}

impl super::Host {
    pub(crate) fn show_rename_in_picture(&mut self, owner: OwnerKey) {
        self.interactions.rename_picture = Some(owner);
    }

    /// Has a picture show each of `bindings` as ready.
    pub(super) fn register_scene(&mut self, bindings: Vec<Binding>) {
        self.interactions.links = bindings
            .iter()
            .map(|binding| {
                let registered = Registered {
                    binding: binding.clone(),
                    local_epoch: None,
                    scene: true,
                };
                (binding.owner.clone(), registered)
            })
            .collect();
        self.bindings = bindings;
    }
}

#[cfg(test)]
impl super::Host {
    /// Only typed recording stand-ins can grant readiness, and the cache
    /// follows the lifetime of the app that registered them.
    pub(super) fn register_recording(
        &mut self,
        owner: &OwnerKey,
        transport: super::recorders::StandIn<'_>,
    ) -> bool {
        let Some(binding) = self.bindings.iter().find(|binding| &binding.owner == owner) else {
            return false;
        };
        use super::recorders::StandIn;
        let conn = match (transport, &binding.conn) {
            (StandIn::Local(service), Conn::Here(_)) => Conn::Here(service.consumer.clone()),
            (StandIn::Paired(recorder), Conn::Paired { fingerprint, .. }) => {
                recorder.conn(fingerprint)
            }
            _ => return false,
        };
        if !exact_transport(&binding.conn, &conn) {
            return false;
        }
        let local_epoch = match &conn {
            Conn::Here(consumer) => Some(consumer.current_epoch()),
            Conn::Paired { .. } => None,
        };
        if self.interactions.isolated.is_none() {
            let directory = super::recorders::Sandbox::new();
            let cache = directory.0.join("quick-chat-cache");
            std::fs::create_dir(&cache).unwrap();
            self.interactions.links.clear();
            self.interactions.isolated = Some(Isolation {
                cache,
                _directory: directory,
            });
        }
        self.interactions.links.insert(
            owner.clone(),
            Registered {
                binding: binding.clone(),
                local_epoch,
                scene: false,
            },
        );
        true
    }
}
