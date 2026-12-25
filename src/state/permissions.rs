//! The app's permission writes and the list read owed after them: a
//! single-target revoke, and the removal of a permission shared across
//! computers that its review sends, each sent once after its press passed
//! the input gate.

use std::collections::BTreeSet;

#[cfg(test)]
use alfonso_core::wire::Op;
use alfonso_core::wire::permissions::{self, Grant, Identity, RemovalScope, Revoke};

use super::App;

impl App {
    /// Sends one revoke after the control has passed the input gate.
    /// Without a connection, or while it is down, nothing is sent and the
    /// row says so.
    pub(crate) fn revoke_permission(&mut self, grant: Grant) {
        if !self.data.permission_reads.down() {
            #[cfg(test)]
            if !self.sample()
                && let Some(calls) = &mut self.computer_calls
            {
                let link = self.data.sending_permission_revoke(&grant);
                calls.call(
                    Op::PermissionsRevoke,
                    permissions::revoke_params(&grant),
                    move |s, reply| {
                        s.data
                            .permission_revoked(link, &grant, permissions::revoke_outcome(reply));
                    },
                );
                return;
            }
            if self
                .live
                .as_ref()
                .is_some_and(|live| live.revoke_permission(&mut self.data, &grant))
            {
                return;
            }
        }
        self.data
            .permissions
            .revoked(&grant, Revoke::Refused(permissions::NO_LINK.into()), None);
    }

    /// Whether a removal can go out now: a connection was made and hasn't
    /// dropped. A review's press is refused without one before the input
    /// gate is asked.
    pub(crate) fn permissions_link(&self) -> bool {
        if self.data.permission_reads.down() {
            return false;
        }
        #[cfg(test)]
        if !self.sample() && self.computer_calls.is_some() {
            return true;
        }
        self.live.as_ref().is_some_and(|live| live.has_consumer())
    }

    /// Sends the removal of the shared permission `grant` for `scope` from
    /// the computers `frozen`, after the review's press has passed the input
    /// gate. Both the live connection and the recorder queue their answers
    /// for the window thread. Reserve the reviewed computers here, before
    /// that thread can apply any list or receipt, but only for a queued send.
    pub(crate) fn revoke_shared_permission(
        &mut self,
        grant: &Grant,
        scope: RemovalScope,
        frozen: BTreeSet<String>,
    ) -> bool {
        let Some(identity) = grant.identity() else {
            return false;
        };
        if !self.send_shared_revoke(&identity, scope) {
            return false;
        }
        self.data.permission_removals.press(grant, scope, frozen);
        true
    }

    /// Sends the one `permissions.revoke` for `identity` and `scope`, with
    /// a single target. False when there is no connection to send it on.
    fn send_shared_revoke(&mut self, identity: &Identity, scope: RemovalScope) -> bool {
        if self.data.permission_reads.down() {
            return false;
        }
        #[cfg(test)]
        if !self.sample()
            && let Some(calls) = &mut self.computer_calls
        {
            let link = self.data.sending_shared_revoke(identity);
            let params = permissions::scoped_revoke_params(identity, scope);
            let sent = params.clone();
            let identity = identity.clone();
            calls.call(Op::PermissionsRevoke, params, move |s, reply| {
                let outcome = permissions::scoped_revoke_outcome(reply, &sent);
                s.data.shared_revoked(link, &identity, outcome);
            });
            return true;
        }
        self.live
            .as_ref()
            .is_some_and(|live| live.revoke_shared_permission(&mut self.data, identity, scope))
    }

    /// Starts the list read due when no daemon connection runs the reads,
    /// as in a window test. A test that records list calls gets every read
    /// the schedule starts, as a live connection would; one that records
    /// only the other calls gets just the read owed after a revoke, as the
    /// permission tests always have.
    #[cfg(test)]
    pub(super) fn read_permissions_for_test(&mut self) {
        if self.data.permission_calls.is_some() {
            let shown = crate::source::permission_reads::in_sight(self);
            if let Some((ticket, call)) = self.data.begin_permission_read(shown)
                && let Some(calls) = &mut self.data.permission_calls
            {
                calls.started(ticket, call);
            }
            return;
        }
        let Some(calls) = &mut self.computer_calls else {
            return;
        };
        let Some((ticket, call)) = self.data.begin_permission_read(false) else {
            return;
        };
        calls.call(Op::PermissionsList, call.params(), move |s, reply| {
            s.data
                .permission_reply_landed(ticket, permissions::list_outcome_with_coverage(reply));
        });
    }
}
