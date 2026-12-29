use super::*;

/// Identifies one incarnation of a pairing in these registration rules.
/// Identical pairing facts after an unpair are not the same incarnation.
#[derive(Clone)]
pub struct PairingStamp {
    origin: Arc<()>,
    incarnation: u64,
}

impl PairingStamp {
    pub(super) fn belongs_to(&self, origin: &Arc<()>) -> bool {
        Arc::ptr_eq(&self.origin, origin)
    }
}

impl PartialEq for PairingStamp {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.origin, &other.origin) && self.incarnation == other.incarnation
    }
}

impl Eq for PairingStamp {}

/// The desktop device that answers on a pairing. It does not depend on the
/// desktop having an approval key or a registration on that computer.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingIdentity {
    pairing_id: String,
    remote_static_key: String,
    device_fingerprint: String,
    stamp: PairingStamp,
}

impl PairingIdentity {
    pub fn pairing_id(&self) -> &str {
        &self.pairing_id
    }

    pub fn remote_static_key(&self) -> &str {
        &self.remote_static_key
    }

    pub fn device_fingerprint(&self) -> &str {
        &self.device_fingerprint
    }

    pub fn incarnation(&self) -> u64 {
        self.stamp.incarnation
    }

    pub fn stamp(&self) -> &PairingStamp {
        &self.stamp
    }
}

/// A checked grant approval registration. Only these rules can make it.
#[derive(Clone, PartialEq, Eq)]
pub struct GrantBinding {
    route: ConnectionIdentity,
    approval_key: ApprovalKey,
    /// The Credential Vault keeps the key, not the system's store.
    the_vaults: bool,
    revision: Revision,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Revision {
    pub(super) origin: PairingStamp,
    changes: u64,
}

impl GrantBinding {
    pub fn approval_key(&self) -> &ApprovalKey {
        &self.approval_key
    }

    /// Whether the Credential Vault keeps the key and has to sign with it.
    pub(crate) fn is_the_vaults(&self) -> bool {
        self.the_vaults
    }

    /// Registration revision for constructing the approval operation. The two
    /// numbers are scoped to the originating [`Rules`]; equal numbers do not
    /// prove that two bindings are equal. Compare the bindings themselves.
    pub fn revision_numbers(&self) -> [u64; 2] {
        [self.revision.origin.incarnation, self.revision.changes]
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct PairedRead {
    route: ConnectionIdentity,
    pairing: PairingStamp,
}

impl PairedRead {
    pub(super) fn proven(self, ticket: &Ticket) -> ProvenPairedRead {
        ProvenPairedRead {
            read: self,
            ticket: ticket.clone(),
        }
    }
}

pub(super) struct ProvenPairedRead {
    read: PairedRead,
    ticket: Ticket,
}

pub(super) struct PairedRegistration {
    incarnation: u64,
    changes: u64,
    link: Option<ConnectionIdentity>,
    link_revision: u64,
    read: Option<ProvenPairedRead>,
}

impl PairedRegistration {
    pub(super) fn new(incarnation: u64) -> Self {
        Self {
            incarnation,
            changes: 0,
            link: None,
            link_revision: 0,
            read: None,
        }
    }

    pub(super) fn advance(&mut self) {
        advance_revision(&mut self.changes);
    }

    pub(super) fn link_revision(&self, route: &ConnectionIdentity) -> Option<u64> {
        (self.link.as_ref() == Some(route)).then_some(self.link_revision)
    }

    pub(super) fn set_read(&mut self, next: Option<ProvenPairedRead>) {
        // A new ticket proves where the reply came from. Its number alone
        // does not change the facts of an otherwise identical refresh.
        if self.read.as_ref().map(|proof| &proof.read) != next.as_ref().map(|proof| &proof.read) {
            self.advance();
        }
        self.read = next;
    }

    pub(super) fn forget_link(&mut self) {
        self.link = None;
        advance_revision(&mut self.link_revision);
        self.set_read(None);
        self.advance();
    }
}

pub(super) fn advance_revision(revision: &mut u64) {
    *revision = revision
        .checked_add(1)
        .expect("grant registration revision overflow");
}

impl Record {
    pub(super) fn invalidate_unticketed_grant_read(&mut self) {
        self.grant.set_read(None);
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.live_read.is_some())
        {
            self.pending = None;
        }
    }
}

impl Rules {
    /// Settings uses this device's approval key, not its vault permissions.
    /// Require the status read for this link and pairing, not just the key
    /// remembered from the last connection to the same computer.
    pub(crate) fn settings_binding(
        &self,
        route: &LiveRoute,
    ) -> Option<(PresenceBinding, PairingIdentity, u64)> {
        let RouteGeneration::Paired(_) = route.generation() else {
            return None;
        };
        let revision = self.status_revision_on(&route.identity())?;
        let identity = self.pairing_identity(route.computer())?;
        let binding = self.presence_binding(route.computer())?;
        Some((binding, identity, revision.changes))
    }

    pub(super) fn next_pairing_incarnation(&mut self) -> u64 {
        advance_revision(&mut self.pairing_sequence);
        self.pairing_sequence
    }

    /// Read the current answering device identity without reading or changing
    /// the desktop's approval-key registration.
    pub fn pairing_identity(&self, computer: &str) -> Option<PairingIdentity> {
        let record = self.records.get(computer)?;
        Some(PairingIdentity {
            pairing_id: record.pairing.pairing_id.clone(),
            remote_static_key: record.pairing.remote_static_key.clone(),
            device_fingerprint: permission::device_fingerprint(&record.pairing.device_key),
            stamp: PairingStamp {
                origin: self.origin.clone(),
                incarnation: record.grant.incarnation,
            },
        })
    }

    /// Check the current grant approval registration for this exact route.
    /// Passing a route snapshot never skips consulting its live owner.
    pub fn grant_binding(
        &self,
        route: &LiveRoute,
        routes: &dyn LiveRoutes,
    ) -> Option<GrantBinding> {
        self.binding_for(&route.identity(), routes)
    }

    pub(crate) fn binding_for(
        &self,
        route: &ConnectionIdentity,
        routes: &dyn LiveRoutes,
    ) -> Option<GrantBinding> {
        if !route.matches_live(routes) {
            return None;
        }
        self.registered_on(route)
    }

    /// Whether `binding`, which [`Self::binding_for`] checked earlier, is
    /// still exactly the registration these rules hold for its own route:
    /// the same route, approval key and revision, the revision's origin
    /// included. A status read in progress fails it. It does not consult the
    /// live connection, so it can only tell that a binding no longer holds,
    /// never that one may be used: that needs [`Self::binding_for`] again.
    pub(crate) fn still_registered(&self, binding: &GrantBinding) -> bool {
        self.registered_on(&binding.route)
            .is_some_and(|now| now == *binding)
    }

    /// The registration part of [`Self::binding_for`], for a route whose
    /// live connection the caller has checked or does not rely on: the
    /// approval key, and the registration's revision on that route while
    /// nothing is reading or changing it.
    fn registered_on(&self, route: &ConnectionIdentity) -> Option<GrantBinding> {
        // The vault keeps a key for this computer's own requests alone. While
        // it is the registered one it signs, whatever the store holds.
        let kept = match route.generation() {
            RouteGeneration::Here(_) => self.kept_key(),
            RouteGeneration::Paired(_) => None,
        };
        if kept.is_some() && !local::vault_kept::vault_key_signs() {
            return None;
        }
        let approval_key = kept.or(self.keys.approval.found())?;
        let revision = self.status_revision_on(route)?;
        let registered = match route.generation() {
            RouteGeneration::Here(_) => self.local_state() == Some(LocalState::On),
            RouteGeneration::Paired(_) => {
                self.permission(route.computer()) == Some(Permission::Eligible)
            }
        };
        registered.then(|| GrantBinding {
            route: route.clone(),
            approval_key: approval_key.clone(),
            the_vaults: kept.is_some(),
            revision,
        })
    }

    /// Registration-independent evidence from the exact selected route.
    pub(super) fn status_revision_on(&self, route: &ConnectionIdentity) -> Option<Revision> {
        let computer = route.computer();
        Some(match route.generation() {
            RouteGeneration::Here(epoch) => Revision {
                origin: PairingStamp {
                    origin: self.origin.clone(),
                    incarnation: 0,
                },
                changes: self.local_grant_revision(route, epoch)?,
            },
            RouteGeneration::Paired(link) => {
                let record = self.records.get(computer)?;
                let proof = record.grant.read.as_ref()?;
                let pairing = self.pairing_identity(computer)?;
                if proof.read.route != *route
                    || proof.read.pairing != pairing.stamp
                    || !Arc::ptr_eq(&proof.ticket.origin, &self.origin)
                    || proof.ticket.computer() != computer
                    || proof.ticket.link() != Some(link)
                    || self.links.get(computer) != Some(&link)
                    || record.reading
                    || record
                        .pending
                        .as_ref()
                        .is_some_and(|pending| !matches!(pending.flight, Flight::Status(None)))
                    || record.challenge.is_some()
                {
                    return None;
                }
                Revision {
                    origin: pairing.stamp,
                    changes: record.grant.changes,
                }
            }
        })
    }

    /// Issue a Connected Devices status read bound to the exact selected link.
    /// Execute the action only on the returned route and finish it with
    /// [`Self::status_finished_on`]. No writes are authorized by this read.
    pub fn read_status_on(
        &mut self,
        computer: &str,
        routes: &dyn LiveRoutes,
    ) -> Option<(LiveRoute, Action)> {
        self.begin_paired_read(computer, routes, Self::read_status)
    }

    /// Read permissions like [`Self::check_again`], binding the selected link.
    pub fn check_again_on(
        &mut self,
        computer: &str,
        routes: &dyn LiveRoutes,
    ) -> Option<(LiveRoute, Action)> {
        self.begin_paired_read(computer, routes, Self::check_again)
    }

    fn begin_paired_read(
        &mut self,
        computer: &str,
        routes: &dyn LiveRoutes,
        issue: fn(&mut Self, &str) -> Option<Action>,
    ) -> Option<(LiveRoute, Action)> {
        let live = routes.paired(computer)?;
        let RouteGeneration::Paired(link) = live.generation() else {
            return None;
        };
        if live.computer() != computer || self.links.get(computer) != Some(&link) {
            return None;
        }
        let pairing = self.pairing_identity(computer)?.stamp;
        let route = live.identity();
        let record = self.records.get_mut(computer)?;
        if record.grant.link.as_ref() != Some(&route) {
            if record.grant.link.is_some() {
                record.forget_permission();
            }
            record.grant.link = Some(route.clone());
            record.grant.advance();
        }
        let action = issue(self, computer)?;
        self.records.get_mut(computer)?.pending.as_mut()?.live_read =
            Some(PairedRead { route, pairing });
        Some((live, action))
    }

    pub(super) fn live_paired_read(&self, ticket: &Ticket) -> Option<&PairedRead> {
        let pending = self.records.get(ticket.computer())?.pending.as_ref()?;
        (pending.ticket == *ticket).then_some(())?;
        pending.live_read.as_ref()
    }

    /// Bind the read already planned by a paired setup write, including its
    /// one status check after a lost reply. The original pairing and link
    /// must still own the exact pending ticket.
    pub fn bind_paired_status_after_setup(
        &mut self,
        ticket: &Ticket,
        pairing: &PairingStamp,
        routes: &dyn LiveRoutes,
    ) -> Option<LiveRoute> {
        let computer = ticket.computer();
        let live = routes.paired(computer)?;
        let RouteGeneration::Paired(link) = live.generation() else {
            return None;
        };
        if !live.is_current()
            || live.computer() != computer
            || ticket.link() != Some(link)
            || self.links.get(computer) != Some(&link)
            || self.pairing_identity(computer)?.stamp() != pairing
            || !matches!(
                self.flight(ticket),
                Some(Flight::Permission(PermissionRead::SetupSettlement) | Flight::Status(Some(_)))
            )
        {
            return None;
        }
        let record = self.records.get_mut(computer)?;
        let route = live.identity();
        let pending = record.pending.as_mut()?;
        if record.grant.link.as_ref() != Some(&route) || pending.live_read.is_some() {
            return None;
        }
        pending.live_read = Some(PairedRead {
            route,
            pairing: pairing.clone(),
        });
        Some(live)
    }

    /// Apply only the current read, still on the same connection and pairing.
    pub fn status_finished_on(
        &mut self,
        routes: &dyn LiveRoutes,
        ticket: &Ticket,
        result: Result<StatusObservation, Failure<StatusRefusal>>,
    ) -> Option<Action> {
        let read = self.live_paired_read(ticket).cloned()?;
        let computer = ticket.computer();
        if !read.route.matches_live(routes)
            || self
                .pairing_identity(computer)
                .is_none_or(|pairing| pairing.stamp != read.pairing)
        {
            self.records
                .get_mut(computer)
                .expect("the read's pairing")
                .forget_permission();
            return None;
        }
        // Only a status check already planned by a setup write can continue
        // that write. Explicit reads and Check again never do so.
        self.finish_paired_status(ticket, result, Some(read))
    }
}

#[cfg(test)]
mod tests;
