//! The one place that says which link, if any, reaches a paired computer,
//! and which paired computer holds an Alfonso.
//!
//! An Alfonso held on a paired computer is read from that computer
//! through the link the account provides.

use std::collections::HashSet;

use std::sync::Arc;

use alfonso_core::model::Place;
use alfonso_core::wire::bindings::LinkAnswer;
use alfonso_core::wire::conn::PairedLink;
use alfonso_core::wire::places::{PairedComputer, holder_fingerprint};

/// What the account says of the paired computers, as the lookup needs it.
#[derive(Default)]
pub(crate) struct Links {
    pub(crate) account: account::Account,
    /// The paired computers supplied by a test or a sample picture.
    stand_in: Option<Box<StandIn>>,
    /// Raised whenever a new inventory stands in for the account.
    stood_in: u64,
}

struct StandIn {
    /// Each paired computer's fingerprint and its daemon's box id, if the
    /// pairing records one.
    paired: Vec<(String, Option<String>)>,
    links: std::collections::HashMap<String, Option<Arc<dyn PairedLink>>>,
}

impl Links {
    /// Whether the account can give a link now or is still opening.
    pub(crate) fn can_link(&self) -> bool {
        self.stand_in.is_some() || self.account.joined != account::Joined::No
    }

    /// Whether [`Self::paired_entries`] is what the account says now. Before
    /// it has opened, or once this computer left it, an empty list says
    /// nothing of any computer.
    pub(crate) fn pairings_known(&self) -> bool {
        self.stand_in.is_some() || self.account.joined == account::Joined::Yes
    }

    /// Whether the account is still opening, so that nothing says yet which
    /// computers the app is connected to.
    pub(crate) fn opening(&self) -> bool {
        self.stand_in.is_none() && self.account.joined == account::Joined::NotYet
    }

    /// Raised whenever what the lookup answers may have changed.
    pub(crate) fn revision(&self) -> u64 {
        self.stood_in + self.account.revision
    }

    /// The fingerprint of the paired computer that holds the Alfonso placed
    /// at `place`, or `None` when this computer holds it, nobody does, or
    /// its holder is no computer this one is paired with.
    pub(crate) fn holder(&self, place: Option<&Place>) -> Option<String> {
        if let Some(stand_in) = &self.stand_in {
            let paired = stand_in
                .paired
                .iter()
                .map(|(fingerprint, box_id)| PairedComputer {
                    fingerprint,
                    box_id: box_id.as_deref(),
                });
            return holder_fingerprint(place, paired).map(str::to_owned);
        }
        self.account.holder(place)
    }

    /// The one lookup of a paired computer's link: `Bindings::resolve` asks
    /// it for the link to the computer [`Self::holder`] named.
    pub(crate) fn link_for(&self, fingerprint: &str) -> LinkAnswer {
        if self.account.ended.contains_key(fingerprint) {
            // NoLink would bind the chat to this computer. Keep waiting on
            // the named owner without a connection until the person pairs it.
            return LinkAnswer::NotYet;
        }
        if let Some(stand_in) = &self.stand_in {
            return match stand_in.links.get(fingerprint) {
                Some(Some(link)) => LinkAnswer::Ready(link.clone()),
                Some(None) => LinkAnswer::NotYet,
                None => LinkAnswer::NoLink,
            };
        }
        self.account.link_for(fingerprint)
    }

    pub(crate) fn ended_on(&self, machine: &str, fingerprint: Option<&str>) -> Option<&str> {
        self.account.ended.iter().find_map(|(id, ended)| {
            (ended.machine.as_deref() == Some(machine) || fingerprint == Some(id.as_str()))
                .then_some(id.as_str())
        })
    }

    /// The Computers pane only names computers with a ready read link, not
    /// ones that are paired but have no link yet or have reading turned off.
    pub(crate) fn ready_computers(&self) -> HashSet<String> {
        if let Some(stand_in) = &self.stand_in {
            return stand_in
                .links
                .iter()
                .filter(|(_, link)| link.is_some())
                .map(|(id, _)| id.clone())
                .collect();
        }
        self.account
            .held()
            .into_iter()
            .filter(|id| !self.account.ended.contains_key(id))
            .collect()
    }

    /// The computers this one is paired with, by fingerprint, whether or not
    /// their link is ready.
    pub(crate) fn paired_computers(&self) -> HashSet<String> {
        if let Some(stand_in) = &self.stand_in {
            return stand_in
                .paired
                .iter()
                .map(|(fingerprint, _)| fingerprint.clone())
                .collect();
        }
        self.account
            .paired
            .iter()
            .map(|computer| computer.fingerprint.clone())
            .collect()
    }

    /// Every entry of the account's paired inventory, in its order: each
    /// pairing's fingerprint and its daemon's box id, if recorded. Nothing
    /// is merged or left out first, so two entries that share a box id or a
    /// fingerprint both stay, and so does one with no box id or no link:
    /// the Projects place tells which computers it can name from all of
    /// them.
    pub(crate) fn paired_entries(&self) -> Vec<PairedComputer<'_>> {
        if let Some(stand_in) = &self.stand_in {
            return stand_in
                .paired
                .iter()
                .map(|(fingerprint, box_id)| PairedComputer {
                    fingerprint,
                    box_id: box_id.as_deref(),
                })
                .collect();
        }
        self.account
            .paired
            .iter()
            .map(|computer| PairedComputer {
                fingerprint: &computer.fingerprint,
                box_id: computer.box_id.as_deref(),
            })
            .collect()
    }

    /// Stands in for the account in a test: `paired` lists each paired
    /// computer as a fingerprint and the box id of the daemon on it, and
    /// `links` gives each computer's link, or `None` for a link that has not
    /// answered yet. A computer missing from `links` has no link.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn stand_in(
        &mut self,
        paired: &[(&str, &str)],
        links: impl IntoIterator<Item = (String, Option<Arc<dyn PairedLink>>)>,
    ) {
        let paired: Vec<_> = paired
            .iter()
            .map(|&(fingerprint, box_id)| (fingerprint, Some(box_id)))
            .collect();
        self.stand_in_entries(&paired, links);
    }

    /// As [`Self::stand_in`], for paired entries that may have no box id.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn stand_in_entries(
        &mut self,
        paired: &[(&str, Option<&str>)],
        links: impl IntoIterator<Item = (String, Option<Arc<dyn PairedLink>>)>,
    ) {
        self.set_inventory(paired, links);
    }

    /// A picture can only supply names and reachability. Its links cannot
    /// read or send, even for an operation the picture shows as offered.
    pub(crate) fn scene(&mut self, computers: &[(&str, &str, bool)]) {
        self.scene_over(computers.iter().map(|&(id, machine, ready)| {
            let link = ready.then(super::agent_dialogs::details::offers::scene_link);
            (id, machine, link)
        }));
    }

    /// The same, over links the picture made itself.
    pub(super) fn scene_over<'a>(
        &mut self,
        computers: impl Iterator<Item = (&'a str, &'a str, Option<Arc<dyn PairedLink>>)>,
    ) {
        let (paired, links): (Vec<_>, Vec<_>) = computers
            .map(|(id, machine, link)| ((id, Some(machine)), (id.to_owned(), link)))
            .unzip();
        self.set_inventory(&paired, links);
    }

    fn set_inventory(
        &mut self,
        paired: &[(&str, Option<&str>)],
        links: impl IntoIterator<Item = (String, Option<Arc<dyn PairedLink>>)>,
    ) {
        self.stood_in += 1;
        self.stand_in = Some(Box::new(StandIn {
            paired: paired
                .iter()
                .map(|(fingerprint, box_id)| ((*fingerprint).to_owned(), box_id.map(str::to_owned)))
                .collect(),
            links: links.into_iter().collect(),
        }));
    }
}

/// The account side of the lookup: the account's state, the paired
/// computers with their box ids, and one link per computer.
pub(crate) mod account {
    use std::collections::{BTreeSet, HashMap};

    use alfonso_fed::{PairingLoss, RuntimeState};

    use super::*;

    /// How far the account has come, as the lookup words it.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub(crate) enum Joined {
        /// The account is opening or joining: a link may come.
        NotYet,
        /// Joined: each paired computer can have a link.
        Yes,
        /// No account driver, or an account that cannot give a link.
        #[default]
        No,
    }

    impl Joined {
        pub(crate) fn of(state: &RuntimeState) -> Self {
            match state {
                RuntimeState::Joined { .. } => Self::Yes,
                RuntimeState::Starting | RuntimeState::Installing => Self::NotYet,
                RuntimeState::NotJoined { .. }
                | RuntimeState::Pending(_)
                | RuntimeState::CleanupRequired
                | RuntimeState::Unavailable => Self::No,
            }
        }
    }

    /// One paired computer's link: the account's value, kept to tell a
    /// later link to the same computer from this one, and the connection
    /// made from it, which stays the same `Arc` while the link does.
    pub(crate) struct Made<L> {
        link: L,
        pub(crate) conn: Arc<dyn PairedLink>,
    }

    /// The identity of an account link, and whether it has stopped for good.
    pub(crate) trait SameLink {
        fn same(&self, other: &Self) -> bool;

        fn pairing_loss(&self) -> Option<PairingLoss> {
            None
        }
    }

    impl SameLink for alfonso_fed::Link {
        fn same(&self, other: &Self) -> bool {
            alfonso_fed::Link::same(self, other)
        }

        fn pairing_loss(&self) -> Option<PairingLoss> {
            *self.pairing_ended().borrow()
        }
    }

    pub(crate) struct Ended {
        pub(super) machine: Option<String>,
        loss: PairingLoss,
    }

    pub(crate) struct Account<L = alfonso_fed::Link> {
        pub(crate) joined: Joined,
        pub(crate) paired: Vec<alfonso_fed::PairedComputer>,
        made: HashMap<String, Made<L>>,
        /// A lost pairing still identifies the owner of its saved chats.
        pub(crate) ended: HashMap<String, Ended>,
        /// Raised on every change of state, paired computers or links.
        pub(crate) revision: u64,
        /// The paired computers, by fingerprint, whose link the account was
        /// seen to lose since the approval reads last took this set
        /// ([`Self::take_lost`]). It names each computer once however often
        /// its link went, and it is emptied by each poll that takes it.
        /// The account-wide `revision` can't say which computer changed, and
        /// the final inventory can be the same as before the loss.
        lost: BTreeSet<String>,
    }

    impl<L> Default for Account<L> {
        fn default() -> Self {
            Self {
                joined: Joined::default(),
                paired: Vec::new(),
                made: HashMap::new(),
                ended: HashMap::new(),
                revision: 0,
                lost: BTreeSet::new(),
            }
        }
    }

    impl<L> Account<L> {
        /// The account said these computers left it, or that this desktop
        /// left the account, before a later state that the poll sees in
        /// its place.
        pub(crate) fn lose(&mut self, fingerprints: impl IntoIterator<Item = String>) {
            self.lost.extend(fingerprints);
        }

        /// The computers whose link was seen to go since the last call.
        pub(crate) fn take_lost(&mut self) -> BTreeSet<String> {
            std::mem::take(&mut self.lost)
        }
    }

    impl Account<alfonso_fed::Link> {
        pub(crate) fn no_longer_paired(&mut self, fingerprint: String, machine: Option<String>) {
            let loss = self
                .made
                .get(&fingerprint)
                .map_or(PairingLoss::LeftLocalList, |made| {
                    made.link.no_longer_paired()
                });
            if loss == PairingLoss::LeftLocalList {
                self.made.remove(&fingerprint);
            }
            self.end_pairing(fingerprint, loss, machine);
        }

        pub(crate) fn observe_ended(&mut self) {
            let ended: Vec<_> = self
                .made
                .iter()
                .filter_map(|(id, made)| {
                    let loss = made.link.pairing_loss()?;
                    (!self.ended.contains_key(id)).then(|| (id.clone(), loss))
                })
                .collect();
            for (id, loss) in ended {
                self.end_pairing(id, loss, None);
            }
        }
    }

    impl<L: SameLink> Account<L> {
        pub(crate) fn end_pairing(
            &mut self,
            fingerprint: String,
            loss: PairingLoss,
            machine: Option<String>,
        ) {
            if self.ended.get(&fingerprint).is_some_and(|ended| {
                ended.loss == loss || ended.loss == PairingLoss::RemovedByComputer
            }) {
                return;
            }
            let machine = machine.or_else(|| {
                self.paired
                    .iter()
                    .find(|peer| peer.fingerprint == fingerprint)
                    .and_then(|peer| peer.box_id.clone())
            });
            self.ended
                .insert(fingerprint.clone(), Ended { machine, loss });
            self.lost.insert(fingerprint);
            self.revision += 1;
        }

        /// A later inventory can restore a local pin. Keep the loss recorded
        /// even if both inventories arrive in the same poll.
        pub(crate) fn restore_listed(&mut self, paired: &[alfonso_fed::PairedComputer]) {
            let before = self.ended.len();
            self.ended.retain(|id, ended| {
                ended.loss == PairingLoss::RemovedByComputer
                    || !paired.iter().any(|peer| &peer.fingerprint == id)
            });
            if self.ended.len() != before {
                self.revision += 1;
            }
        }

        pub(crate) fn holder(&self, place: Option<&Place>) -> Option<String> {
            let paired = self.paired.iter().map(|computer| PairedComputer {
                fingerprint: &computer.fingerprint,
                box_id: computer.box_id.as_deref(),
            });
            let ended = self
                .ended
                .iter()
                .filter(|(id, _)| !self.paired.iter().any(|peer| &peer.fingerprint == *id))
                .map(|(fingerprint, ended)| PairedComputer {
                    fingerprint,
                    box_id: ended.machine.as_deref(),
                });
            holder_fingerprint(place, paired.chain(ended)).map(str::to_owned)
        }

        pub(crate) fn link_for(&self, fingerprint: &str) -> LinkAnswer {
            if self.ended.contains_key(fingerprint) {
                return LinkAnswer::NotYet;
            }
            match self.joined {
                Joined::No => LinkAnswer::NoLink,
                Joined::NotYet => LinkAnswer::NotYet,
                Joined::Yes => {
                    if !self.paired.iter().any(|c| c.fingerprint == fingerprint) {
                        return LinkAnswer::NoLink;
                    }
                    match self.made.get(fingerprint) {
                        Some(made) => LinkAnswer::Ready(made.conn.clone()),
                        None => LinkAnswer::NotYet,
                    }
                }
            }
        }

        /// The paired computers whose link is still to be asked for.
        pub(crate) fn wanted(&self) -> Vec<String> {
            if self.joined != Joined::Yes {
                return Vec::new();
            }
            self.paired
                .iter()
                .filter(|computer| computer.box_id.is_some())
                .map(|computer| computer.fingerprint.clone())
                .filter(|fingerprint| !self.made.contains_key(fingerprint))
                .collect()
        }

        /// Do these pairings name a different set of machines from the ones held?
        pub(crate) fn machine_map_changed(&self, paired: &[alfonso_fed::PairedComputer]) -> bool {
            fn machine_ids(paired: &[alfonso_fed::PairedComputer]) -> BTreeSet<(&str, &str)> {
                paired
                    .iter()
                    .filter_map(|entry| {
                        Some((entry.fingerprint.as_str(), entry.box_id.as_deref()?))
                    })
                    .collect()
            }
            self.paired != paired && machine_ids(&self.paired) != machine_ids(paired)
        }

        /// Takes the account's new state. Leaving the account ends every
        /// link, so none is kept past it.
        pub(crate) fn set_state(
            &mut self,
            joined: Joined,
            paired: Vec<alfonso_fed::PairedComputer>,
        ) {
            if self.joined == joined && self.paired == paired {
                return;
            }
            self.revision += 1;
            let lost = &mut self.lost;
            self.made.retain(|fingerprint, _| {
                let kept =
                    joined == Joined::Yes && paired.iter().any(|c| &c.fingerprint == fingerprint);
                if !kept {
                    lost.insert(fingerprint.clone());
                }
                kept
            });
            self.joined = joined;
            self.paired = paired;
            if joined != Joined::Yes {
                self.ended.clear();
            }
        }

        /// Takes a link the account gave for `fingerprint`. The same live
        /// link keeps the connection made before, so no Alfonso read through
        /// it is read again; a different one replaces it.
        pub(crate) fn take_link(
            &mut self,
            fingerprint: String,
            link: L,
            conn: impl FnOnce(&L) -> Arc<dyn PairedLink>,
        ) {
            if self.joined != Joined::Yes
                || !self.paired.iter().any(|c| c.fingerprint == fingerprint)
            {
                return;
            }
            if self
                .made
                .get(&fingerprint)
                .is_some_and(|made| made.link.same(&link))
            {
                return;
            }
            match link.pairing_loss() {
                // This reply may have been queued before a pin was restored.
                Some(PairingLoss::LeftLocalList) => return,
                Some(loss @ PairingLoss::RemovedByComputer) => {
                    self.end_pairing(fingerprint.clone(), loss, None);
                }
                None => {
                    self.ended.remove(&fingerprint);
                }
            }
            let conn = conn(&link);
            if self.made.contains_key(&fingerprint) {
                // The link it replaces is gone.
                self.lost.insert(fingerprint.clone());
            }
            self.made.insert(fingerprint, Made { link, conn });
            self.revision += 1;
        }

        /// The links held now, to ask the account for again: after the
        /// account's state changes a computer may give a different one.
        pub(crate) fn held(&self) -> Vec<String> {
            self.made.keys().cloned().collect()
        }
    }
}

#[cfg(test)]
#[test]
fn computers_an_ended_pairing_never_rebinds_the_fonso_to_this_computer() {
    use alfonso_core::wire::bindings::{BindingState, Bindings};

    let machine = "0123456789abcdef0123456789abcdef";
    let place: Place = serde_json::from_value(serde_json::json!({
        "agent_id": "oak", "status": "held_elsewhere", "holder_box": machine, "stale": false
    }))
    .unwrap();
    let mut links = Links::default();
    let paired = alfonso_fed::PairedComputer {
        fingerprint: "studio".into(),
        box_id: Some(machine.into()),
    };
    links.account.set_state(account::Joined::Yes, vec![paired]);
    links.account.end_pairing(
        "studio".into(),
        alfonso_fed::PairingLoss::RemovedByComputer,
        None,
    );
    links.account.set_state(account::Joined::Yes, vec![]);
    let mut bindings = Bindings::default();
    let holder = links.holder(Some(&place));
    bindings.resolve("oak", holder.as_deref(), |id| links.link_for(id));
    assert!(
        matches!(bindings.binding("oak"), BindingState::Waiting { fingerprint } if fingerprint == "studio")
    );
}

#[cfg(test)]
tests_in! { source: mod tests; }
