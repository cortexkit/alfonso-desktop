use super::flight::Flight;
use super::{Action, ApprovalKeys, Busy, Data, Live, LiveRoute, LocalState, Planned, Visit};
use super::{RouteGeneration, Shown};

impl Live {
    pub(super) fn demand_grant_list(
        &self,
        data: &mut Data,
        route: LiveRoute,
        visit: &mut Visit,
        id: &str,
    ) {
        if visit.listed.is_some() || !visit.current(data, id) {
            return;
        }
        let approvals = &data.approvals;
        let computer = approvals.computer_of(id);
        let healthy = match computer {
            None => approvals.read && approvals.failed.is_none(),
            Some(computer) => approvals
                .listed_on(computer)
                .is_some_and(|list| list.read && list.failed.is_none()),
        };
        let keys = &mut data.approval_keys;
        if !healthy || !keys.grant_list_idle(&route) {
            return;
        }
        let bucket = computer.map(str::to_owned);
        if let Some(flight) = keys.grant_lists.get(&bucket) {
            if approvals.can_join_grant_list(flight.stamp(), computer, id) {
                visit.listed = Some(flight.outcome());
            }
            return;
        }

        let device = keys.current_device();
        let routes = self.routes(
            &data.sign_ins_transport_epoch,
            Shown::peek(&data.computers),
            Shown::peek(&data.computer_bindings),
            device.as_ref(),
        );
        let Some(conn) = route.conn().cloned() else {
            return;
        };
        let Some((start, stamp)) =
            approvals.begin_grant_list(&route, &conn, &routes, &keys.registration)
        else {
            return;
        };
        let flight = Flight::send(self, keys, route, bucket.clone(), conn, start, stamp);
        visit.listed = Some(flight.outcome());
        keys.grant_lists.insert(bucket, flight);
    }
}

impl Live {
    /// Reads this computer's own list once more, for a permission whose
    /// Allow set this computer's approvals up a moment ago. It is the same
    /// read a review makes to corroborate its card. None while it can't go
    /// yet: another one is out, or the key store or a set-up is at work.
    pub(in crate::source::approval_key) fn reread_grants_here(
        &self,
        data: &mut Data,
    ) -> Option<super::flight::Outcome> {
        let device = data.approval_keys.current_device();
        let routes = self.routes(
            &data.sign_ins_transport_epoch,
            Shown::peek(&data.computers),
            Shown::peek(&data.computer_bindings),
            device.as_ref(),
        );
        let route = super::LiveRoutes::here(&routes)?;
        let keys = &mut data.approval_keys;
        if !keys.grant_list_idle(&route) || keys.grant_lists.contains_key(&None) {
            return None;
        }
        let conn = route.conn().cloned()?;
        let (start, stamp) =
            data.approvals
                .begin_grant_list(&route, &conn, &routes, &keys.registration)?;
        let flight = Flight::send(self, keys, route, None, conn, start, stamp);
        let outcome = flight.outcome();
        keys.grant_lists.insert(None, flight);
        Some(outcome)
    }
}

impl ApprovalKeys {
    /// A list is independent of status reads, but must wait for changes that
    /// could replace the approval key or change a paired registration.
    pub(super) fn grant_list_idle(&self, route: &LiveRoute) -> bool {
        let rules = &self.registration;
        if self.cleanup_out.strong_count() != 0
            || self.look_out.strong_count() != 0
            || self.changes.try_take().is_none()
            || self.planned.iter().any(|work| {
                matches!(
                    work,
                    Planned::Look | Planned::DeleteKeys(_) | Planned::Run(Action::Key(..))
                )
            })
            || rules.local_state() == Some(LocalState::SettingUp)
            || self
                .computers
                .keys()
                .any(|computer| rules.busy(computer) == Some(Busy::SettingUp))
        {
            return false;
        }
        match route.generation() {
            RouteGeneration::Here(_) => true,
            RouteGeneration::Paired(_) => {
                let computer = route.computer();
                !self.rules_write_pending(computer)
                    && rules.confirmation_summary(computer).is_none()
                    && rules.setup_again_confirmation(computer).is_none()
            }
        }
    }
}
