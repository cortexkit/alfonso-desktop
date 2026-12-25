use super::{binding::Revision, *};

/// Registration work a permission review can offer on its filing route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantSetupAction {
    Local,
    Paired,
    Again,
}

pub(crate) enum SetupRegistration {
    NoStatusProof,
    Unavailable,
    Registered,
    Offer(GrantSetupProof),
}

/// Evidence for starting a chain, not permission to start or continue one.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct GrantSetupProof {
    route: ConnectionIdentity,
    status: Revision,
    route_revision: u64,
    action: GrantSetupAction,
    key_revision: u64,
    missing: bool,
    creation: Option<Box<Ticket>>,
}

impl Rules {
    pub(crate) fn grant_setup_on(
        &self,
        route: &ConnectionIdentity,
        routes: &dyn LiveRoutes,
    ) -> SetupRegistration {
        let computer = route.computer();
        if !route.matches_live(routes) {
            return SetupRegistration::NoStatusProof;
        }
        let Some(status) = self.status_revision_on(route) else {
            return SetupRegistration::NoStatusProof;
        };
        let action = match route.generation() {
            RouteGeneration::Here(_) if self.answered_elsewhere() => {
                return SetupRegistration::Unavailable;
            }
            RouteGeneration::Here(_) => match self.local_state() {
                Some(LocalState::On) => return SetupRegistration::Registered,
                Some(LocalState::Off) if self.prepare_local_setup().is_some() => {
                    GrantSetupAction::Local
                }
                _ => return SetupRegistration::Unavailable,
            },
            RouteGeneration::Paired(_) => {
                let record = &self.records[computer];
                if record.pending.is_some() {
                    return SetupRegistration::NoStatusProof;
                }
                match self.permission(computer) {
                    Some(Permission::Eligible) => return SetupRegistration::Registered,
                    Some(Permission::Off)
                        if record.devices == ConnectedDevices::NotRegistered
                            && matches!(self.keys.deposit, Slot::Found(_) | Slot::Missing)
                            && self
                                .prepare_setup(computer)
                                .is_some_and(|p| p.start == Start::Work) =>
                    {
                        GrantSetupAction::Paired
                    }
                    Some(Permission::Lost) if self.prepare_setup_again(computer).is_some() => {
                        GrantSetupAction::Again
                    }
                    _ => return SetupRegistration::Unavailable,
                }
            }
        };
        let kept = action == GrantSetupAction::Local && self.no_key_store();
        if !kept && !matches!(self.keys.approval, Slot::Found(_) | Slot::Missing) {
            return SetupRegistration::Unavailable;
        }
        let Some(route_revision) = self.setup_route_revision(route, &status) else {
            return SetupRegistration::NoStatusProof;
        };
        SetupRegistration::Offer(GrantSetupProof {
            route: route.clone(),
            status,
            route_revision,
            action,
            key_revision: self.approval_revision,
            missing: self.keys.approval == Slot::Missing,
            creation: None,
        })
    }

    fn setup_route_revision(&self, route: &ConnectionIdentity, status: &Revision) -> Option<u64> {
        let computer = route.computer();
        match route.generation() {
            RouteGeneration::Here(epoch) => {
                status.origin.belongs_to(&self.origin).then_some(())?;
                self.local_route_revision(route, epoch)
            }
            RouteGeneration::Paired(link) => {
                (self.links.get(computer) == Some(&link)
                    && self.pairing_identity(computer)?.stamp() == &status.origin)
                    .then_some(())?;
                self.records.get(computer)?.grant.link_revision(route)
            }
        }
    }
}

impl GrantSetupProof {
    pub(crate) fn action(&self) -> GrantSetupAction {
        self.action
    }

    pub(crate) fn holds(&self, rules: &Rules, routes: &dyn LiveRoutes) -> bool {
        self.same_route(rules, routes) && self.key_revision == rules.approval_revision
    }

    fn same_route(&self, rules: &Rules, routes: &dyn LiveRoutes) -> bool {
        self.route.matches_live(routes)
            && rules.setup_route_revision(&self.route, &self.status) == Some(self.route_revision)
    }

    fn making_approval(&self, rules: &Rules, ticket: &Ticket) -> bool {
        if ticket.computer() != self.route.computer() {
            return false;
        }
        match self.action {
            GrantSetupAction::Local => rules.local_making_approval(ticket),
            GrantSetupAction::Paired => matches!(
                rules.flight(ticket),
                Some(Flight::Key(KeyKind::Approval, KeyAction::MakeIfAbsent, _))
            ),
            GrantSetupAction::Again => false,
        }
    }

    pub(crate) fn track_creation(
        &mut self,
        rules: &Rules,
        routes: &dyn LiveRoutes,
        ticket: &Ticket,
    ) -> bool {
        if !self.missing
            || self.creation.is_some()
            || !self.holds(rules, routes)
            || !self.making_approval(rules, ticket)
        {
            return false;
        }
        self.creation = Some(Box::new(ticket.clone()));
        true
    }

    pub(crate) fn key_created(
        &mut self,
        rules: &Rules,
        routes: &dyn LiveRoutes,
        ticket: &Ticket,
        created: &ApprovalKey,
    ) -> bool {
        // Consume the expected result even if it is stale. Restoring an
        // earlier key cannot restore the slot revision that the press saw.
        if self.creation.take().as_deref() != Some(ticket)
            || !self.same_route(rules, routes)
            || !self.making_approval(rules, ticket)
            || self.key_revision.checked_add(1) != Some(rules.approval_revision)
            || rules.keys.approval.found() != Some(created)
        {
            return false;
        }
        self.missing = false;
        self.key_revision = rules.approval_revision;
        true
    }
}
