//! Which computers the quick-session rail lists, and the one exact link each
//! listed computer may be read over. It decides from evidence the app
//! already holds: this computer's id as the directory read on the current
//! local connection gave it, the account's paired inventory, and each
//! paired computer's link as the shared binding table holds it. It starts
//! no read and opens no link.
//!
//! A computer is known by the machine id the service attributes its rows
//! to. A pairing fingerprint only finds a computer's link; a name, a folder
//! or an inventory position never identifies one.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Weak};

use alfonso_core::panes::projects::placement::Computers;
use alfonso_core::panes::quick_sessions::OwnerKey;
use alfonso_core::wire::conn::{Conn, PairedLink};
use alfonso_core::wire::places::PairedComputer;
use alfonso_core::wire::quick_sessions::driver::Binding;
use subc_client_rs::SubcConsumer;

/// Where a listed computer stands after one pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    /// Listed, with one exact link handed to the driver.
    Bound,
    /// Listed, with no link the app can prove is this computer's: its rows
    /// stay as they were, out of date, and nothing is read for it.
    Unavailable,
    /// No longer listed: its pairing went, or its record now names another
    /// computer. Its rail consumers are released.
    Exit,
}

/// This computer's own connection, as the directory was read over it.
pub(super) struct LocalLink {
    pub(super) consumer: Arc<SubcConsumer>,
    /// The connection's transport epoch, which the app has also been told.
    pub(super) epoch: u64,
}

/// A paired computer's link, as the shared binding table holds it.
pub(super) struct Route {
    /// The binding table's number for this stay on the link.
    pub(super) number: u64,
    pub(super) link: Arc<dyn PairedLink>,
    /// The connection the reads go over, with the computer's name.
    pub(super) conn: Conn,
    /// Whether the account still offers this very link. It may have changed
    /// after the binding table was worked out in this poll; the table then
    /// catches up on the next poll.
    pub(super) current: bool,
}

/// What one pass observes.
pub(super) struct Evidence<'a> {
    /// This computer's id from the directory read on the current local
    /// connection. The directory forgets it when that connection changes.
    pub(super) this_computer: Option<&'a str>,
    /// The local connection, when it is the one the directory reads over.
    pub(super) local: Option<LocalLink>,
    /// Every entry of the account's paired inventory.
    pub(super) paired: Vec<PairedComputer<'a>>,
    /// Each paired fingerprint's link, by fingerprint.
    pub(super) routes: BTreeMap<String, Route>,
}

/// What one pass decided.
#[derive(Default)]
pub(super) struct Outcome {
    /// Every listed computer, in key order.
    pub(super) listed: Vec<OwnerKey>,
    /// The links to hand to the driver, one per bound computer.
    pub(super) bindings: Vec<Binding>,
    /// Computers that left the list in this pass, including any that came
    /// back in the same pass after an account change dropped them.
    pub(super) exits: Vec<OwnerKey>,
    /// How each computer listed or dropped in this pass stands.
    pub(super) standings: BTreeMap<OwnerKey, Standing>,
    /// A paired link was withheld because the account changed it after the
    /// binding table was worked out: the next poll's table settles it.
    pub(super) recheck: bool,
}

/// How what is known of the Alfonsos names a listed computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum On<'a> {
    /// This computer.
    Here,
    /// A paired one, by its pairing's fingerprint.
    Paired(&'a str),
}

/// The computers the rail has listed and the link each was bound over.
#[derive(Default)]
pub(super) struct Owners {
    known: BTreeMap<OwnerKey, Known>,
    /// The id the directory last gave for this computer.
    local: Option<OwnerKey>,
    /// The last sequence number handed to the driver, for any computer.
    sequence: u64,
    /// Which computer each live paired link was seen for. A link stays tied
    /// to the computer whose pairing it was made for, so it never proves a
    /// different computer, even when the pairing's record changes under it.
    /// Entries go once the link itself is dropped.
    seen: Vec<(Weak<dyn PairedLink>, OwnerKey)>,
}

struct Known {
    /// The pairing the computer was last proven under; none for one only
    /// ever listed as this computer.
    fingerprint: Option<String>,
    /// The link the driver holds for it, if it is bound now.
    association: Option<Association>,
}

struct Association {
    sequence: u64,
    via: Via,
}

#[derive(Clone)]
enum Via {
    Here {
        consumer: Weak<SubcConsumer>,
        epoch: u64,
    },
    Paired {
        fingerprint: String,
        link: Weak<dyn PairedLink>,
        number: u64,
    },
}

impl Via {
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Here { consumer, epoch },
                Self::Here {
                    consumer: other,
                    epoch: other_epoch,
                },
            ) => epoch == other_epoch && Weak::ptr_eq(consumer, other),
            (
                Self::Paired {
                    fingerprint,
                    link,
                    number,
                },
                Self::Paired {
                    fingerprint: other_fingerprint,
                    link: other_link,
                    number: other_number,
                },
            ) => {
                fingerprint == other_fingerprint
                    && number == other_number
                    && Weak::ptr_eq(link, other_link)
            }
            _ => false,
        }
    }
}

/// Whether `id` is spelled as a daemon's machine id: 32 lowercase hex
/// digits, the rule the directory and the Projects place apply.
fn machine_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The pairings the inventory tells apart, as (machine id, fingerprint):
/// each names a valid machine id no other entry names, under a fingerprint
/// that is not blank and that no other entry has. Unlike a Projects
/// candidate this does not need this computer's id.
fn identified<'a>(paired: &[PairedComputer<'a>]) -> Vec<(&'a str, &'a str)> {
    paired
        .iter()
        .filter_map(|entry| {
            let machine = entry.box_id.filter(|machine| machine_id(machine))?;
            let unique = paired
                .iter()
                .filter(|other| {
                    other.box_id == Some(machine) || other.fingerprint == entry.fingerprint
                })
                .count()
                == 1;
            (unique && !entry.fingerprint.trim().is_empty()).then_some((machine, entry.fingerprint))
        })
        .collect()
}

impl Owners {
    /// The computers the account change to `paired` takes out of scope:
    /// each paired computer listed now that no entry of `paired` still
    /// claims. Called for every account change, before the links follow it.
    pub(super) fn unclaimed(&self, paired: &[PairedComputer<'_>]) -> Vec<OwnerKey> {
        self.known
            .iter()
            .filter(|(key, known)| {
                known.fingerprint.is_some()
                    && self.local.as_ref() != Some(*key)
                    && !self.claimed(
                        key,
                        known,
                        paired,
                        self.local.as_ref().map(OwnerKey::as_str),
                    )
            })
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// Whether some entry still claims a computer listed before: one
    /// carries its id, or the pairing it was proven under is still there
    /// with no other computer's valid id in its place.
    fn claimed(
        &self,
        key: &OwnerKey,
        known: &Known,
        paired: &[PairedComputer<'_>],
        here: Option<&str>,
    ) -> bool {
        paired.iter().any(|entry| {
            entry.box_id == Some(key.as_str())
                || (known.fingerprint.as_deref() == Some(entry.fingerprint)
                    && entry
                        .box_id
                        .is_none_or(|machine| !machine_id(machine) || Some(machine) == here))
        })
    }

    /// Work out the listed computers and their links. `dropped` names the
    /// computers an account change took out of scope since the last pass,
    /// even if a later change in the same batch brought them back.
    pub(super) fn observe(
        &mut self,
        evidence: &Evidence<'_>,
        dropped: &BTreeSet<OwnerKey>,
    ) -> Outcome {
        let mut outcome = Outcome::default();
        for key in dropped {
            if self.known.remove(key).is_some() {
                outcome.exits.push(key.clone());
            }
        }
        self.witness(&evidence.paired, |fingerprint| {
            evidence
                .routes
                .get(fingerprint)
                .map(|route| route.link.clone())
        });
        let computers = Computers::new(evidence.this_computer, evidence.paired.iter().copied());
        let here = computers.this_computer().map(OwnerKey::new);
        let local_id = here.clone().or_else(|| self.local.clone());
        let mut listed = BTreeSet::new();
        if let Some(here) = &here {
            listed.insert(here.clone());
        }
        for candidate in computers.candidates() {
            listed.insert(OwnerKey::new(candidate.machine));
        }
        for (key, known) in &self.known {
            let lost_local = self.local.as_ref() == Some(key) && here.is_none();
            if lost_local
                || (known.fingerprint.is_some()
                    && self.claimed(
                        key,
                        known,
                        &evidence.paired,
                        local_id.as_ref().map(OwnerKey::as_str),
                    ))
            {
                listed.insert(key.clone());
            }
        }
        let gone: Vec<OwnerKey> = self
            .known
            .keys()
            .filter(|key| !listed.contains(*key))
            .cloned()
            .collect();
        for key in gone {
            self.known.remove(&key);
            outcome.exits.push(key);
        }
        if here.is_some() {
            self.local = here.clone();
        }

        // Each paired candidate's link, unless the link was already seen
        // for another computer or the account no longer offers it.
        let mut via = BTreeMap::new();
        for candidate in computers.candidates() {
            let key = OwnerKey::new(candidate.machine);
            let known = self.known.entry(key.clone()).or_insert(Known {
                fingerprint: None,
                association: None,
            });
            known.fingerprint = Some(candidate.fingerprint.to_owned());
            let Some(route) = evidence.routes.get(candidate.fingerprint) else {
                continue;
            };
            if self.seen_for_another(&key, &route.link) {
                continue;
            }
            if !route.current {
                outcome.recheck = true;
                continue;
            }
            via.insert(
                key,
                (
                    Via::Paired {
                        fingerprint: candidate.fingerprint.to_owned(),
                        link: Arc::downgrade(&route.link),
                        number: route.number,
                    },
                    route.conn.clone(),
                ),
            );
        }
        // This computer, unless a paired entry claims its id too: then
        // neither side's word settles which computer the rows come from.
        if let (Some(here), Some(local)) = (&here, &evidence.local) {
            self.known.entry(here.clone()).or_insert(Known {
                fingerprint: None,
                association: None,
            });
            let contested = evidence
                .paired
                .iter()
                .any(|entry| entry.box_id == Some(here.as_str()));
            if !contested {
                via.insert(
                    here.clone(),
                    (
                        Via::Here {
                            consumer: Arc::downgrade(&local.consumer),
                            epoch: local.epoch,
                        },
                        Conn::Here(local.consumer.clone()),
                    ),
                );
            }
        } else if let Some(here) = &here {
            self.known.entry(here.clone()).or_insert(Known {
                fingerprint: None,
                association: None,
            });
        }

        for key in &listed {
            let known = self
                .known
                .get_mut(key)
                .expect("every listed computer is known");
            let Some((next, conn)) = via.remove(key) else {
                // A link withheld is gone for good: the same number is never
                // handed back, so a restored link gets a fresh one.
                known.association = None;
                outcome.standings.insert(key.clone(), Standing::Unavailable);
                continue;
            };
            let sequence = match &known.association {
                Some(held) if held.via.same(&next) => held.sequence,
                _ => {
                    self.sequence += 1;
                    self.sequence
                }
            };
            known.association = Some(Association {
                sequence,
                via: next,
            });
            outcome.bindings.push(Binding {
                owner: key.clone(),
                generation: sequence,
                conn,
            });
            outcome.standings.insert(key.clone(), Standing::Bound);
        }
        for key in &outcome.exits {
            if !listed.contains(key) {
                outcome.standings.insert(key.clone(), Standing::Exit);
            }
        }
        outcome.listed = listed.into_iter().collect();
        outcome
    }

    /// Notes which computer each paired link was made for: the computer
    /// the pairing names, where the inventory tells it apart from every
    /// other. A link first seen for one computer is never noted for another,
    /// so it can never prove that other computer, even after the pairing's
    /// record changes under it. This needs no directory read, so it holds
    /// from the first poll on, before the Sessions list is ever shown.
    pub(super) fn witness(
        &mut self,
        paired: &[PairedComputer<'_>],
        link_of: impl Fn(&str) -> Option<Arc<dyn PairedLink>>,
    ) {
        self.seen.retain(|(link, _)| link.strong_count() > 0);
        for (machine, fingerprint) in identified(paired) {
            let Some(link) = link_of(fingerprint) else {
                continue;
            };
            let key = OwnerKey::new(machine);
            let noted = self
                .seen
                .iter()
                .any(|(seen, _)| std::ptr::addr_eq(seen.as_ptr(), Arc::as_ptr(&link)));
            if !noted {
                self.seen.push((Arc::downgrade(&link), key));
            }
        }
    }

    /// Whether `link` was first seen for a computer other than `key`.
    fn seen_for_another(&self, key: &OwnerKey, link: &Arc<dyn PairedLink>) -> bool {
        self.seen.iter().any(|(seen, owner)| {
            owner != key && std::ptr::addr_eq(seen.as_ptr(), Arc::as_ptr(link))
        })
    }

    /// Which computer `key` is, while it is listed and told from the others.
    pub(super) fn on(&self, key: &OwnerKey) -> Option<On<'_>> {
        if self.local.as_ref() == Some(key) {
            return Some(On::Here);
        }
        let fingerprint = self.known.get(key)?.fingerprint.as_deref()?;
        Some(On::Paired(fingerprint))
    }

    /// Whether a directory read on the current local connection has named
    /// this computer since the app started.
    pub(super) fn identified(&self) -> bool {
        self.local.is_some()
    }

    #[cfg(test)]
    pub(super) fn sequence_of(&self, key: &OwnerKey) -> Option<u64> {
        Some(self.known.get(key)?.association.as_ref()?.sequence)
    }
}

#[cfg(all(test, tests_in = "source"))]
mod tests;
