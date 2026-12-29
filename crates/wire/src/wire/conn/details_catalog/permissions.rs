//! The permissions that count on a named paired computer: its list, and the
//! removal of one row of it. The catalog watch can see these offers, but only
//! this route builds requests from them.

use super::{
    CatalogKind, CatalogOp, DetailsCatalog, PairedCatalogView, PairedError, PairedFailure, detached,
};
use crate::wire::permissions::revocable;
use crate::wire::projects::computers::Candidate;
use crate::wire::{
    Op, Request,
    bindings::{Binding, Computer},
    call_options, confirmation_options,
    conn::CancelWrite,
    permissions::{
        Grant, Identity, Permissions, RemovalScope, ScopeKind, list_params_to_sign,
        list_params_with_features, revoke_params, scoped_revoke_params,
    },
    projects::computers::is_machine_id,
    request,
};
use serde_json::Value;
use subc_client_rs::CallError;

#[derive(Clone, Copy)]
enum PermissionOp {
    List,
    Revoke,
    Seen,
}

use PermissionOp::{List, Revoke, Seen};

impl PermissionOp {
    fn op(self) -> Op {
        match self {
            List => Op::PermissionsList,
            Revoke => Op::PermissionsRevoke,
            Seen => Op::PermissionsWentBackSeen,
        }
    }

    fn catalog(self) -> CatalogOp {
        let op = self.op();
        CatalogOp {
            module: op.module(),
            method: op.name(),
            kind: match self {
                List => CatalogKind::Query,
                Revoke | Seen => CatalogKind::Mutate,
            },
        }
    }
}

const INVENTORY: [PermissionOp; 1] = [List];
/// A revoke needs the list as well: it is checked
/// against the row as that list gave it.
const REMOVE: [PermissionOp; 2] = [List, Revoke];
// Dismiss is independent of permission removal. Neither operation grants
// access to the other, even though both need the same inventory.
const DISMISS: [PermissionOp; 2] = [List, Seen];
const ALL: [PermissionOp; 3] = [List, Revoke, Seen];

pub(super) fn offers() -> impl Iterator<Item = CatalogOp> {
    ALL.into_iter().map(PermissionOp::catalog)
}

pub(super) fn contains(op: Op) -> bool {
    ALL.into_iter().any(|one| one.op() == op)
}

/// A catalog snapshot on the connection of the verified sending computer.
/// Requests never follow the agent to the computer where it runs, or follow
/// the link to a replacement connection.
pub struct PairedPermissions<'a> {
    machine: &'a str,
    view: &'a dyn PairedCatalogView,
}

impl DetailsCatalog {
    /// `computer` must be a current candidate from the paired inventory and
    /// `binding` the verified connection to that computer, independent of
    /// where the agent receiving the permission runs.
    pub fn paired_permissions<'a>(
        &'a self,
        binding: &Binding,
        computer: Candidate<'a>,
    ) -> Result<PairedPermissions<'a>, CallError> {
        if !is_machine_id(computer.machine)
            || !matches!(&binding.computer, Computer::Paired { fingerprint, .. }
                if fingerprint == computer.fingerprint)
        {
            return Err(detached().into());
        }
        Ok(PairedPermissions {
            machine: computer.machine,
            view: self.view(binding).map_err(call_error)?,
        })
    }
}

impl PairedPermissions<'_> {
    /// Whether this connection's catalog shares the list. A catalog whose
    /// session is starting over says nothing yet.
    pub fn lists(&self) -> Option<bool> {
        match self.view.recheck(&INVENTORY.map(PermissionOp::catalog)) {
            Ok(()) => Some(true),
            Err(PairedError::OperationNotShared) => Some(false),
            Err(_) => None,
        }
    }

    /// Whether the computer shares its list and the removal with this app;
    /// none while its session is starting over, which says nothing of it.
    pub fn shared(&self) -> Option<bool> {
        match self.view.recheck(&REMOVE.map(PermissionOp::catalog)) {
            Ok(()) => Some(true),
            Err(PairedError::OperationNotShared) => Some(false),
            Err(_) => None,
        }
    }

    pub fn check_list(&self) -> Result<(), CallError> {
        self.check(&INVENTORY.map(PermissionOp::catalog))
    }

    pub fn check_revoke(&self) -> Result<(), CallError> {
        self.check(&REMOVE.map(PermissionOp::catalog))
    }

    pub fn check_dismiss(&self) -> Result<(), CallError> {
        self.check(&DISMISS.map(PermissionOp::catalog))
    }

    pub async fn dismiss(
        &self,
        notice: crate::wire::permissions::Restored,
        cancel: &CancelWrite,
    ) -> Result<Vec<u8>, CallError> {
        self.change(
            Seen,
            &DISMISS.map(PermissionOp::catalog),
            request(Seen.op(), &notice.seen_params()),
            cancel,
        )
        .await
    }

    /// Requests the whole list, declaring what this app can show of it as it
    /// does on this computer. A computer that doesn't share the removal gives
    /// it as well.
    pub async fn list(&self, since: Option<String>) -> Result<Vec<u8>, CallError> {
        let params = if crate::permission_sign::offered() {
            list_params_to_sign(since)
        } else {
            list_params_with_features(since)
        };
        self.query(
            List,
            &INVENTORY.map(PermissionOp::catalog),
            request(List.op(), &params),
        )
        .await
    }

    /// Checks the exact row before a press can authorize it. The caller
    /// must also check the revoke offers and prove that the inventory was
    /// read on this binding and session. A row of a module that can't be
    /// reached counts as on this computer: the service there keeps its removal
    /// until the module can take it. An email rule must name that computer.
    pub fn can_revoke(&self, held: &Permissions, row: &Grant) -> bool {
        let unique = held.inventory.as_ref().is_some_and(|inventory| {
            let mut same = inventory
                .shown()
                .filter(|other| other.module == row.module && other.id == row.id);
            same.next().is_some() && same.next().is_none()
        });
        let there = match &row.scope_kind {
            Some(ScopeKind::Email(Some(scope))) => scope.computer == self.machine,
            _ => true,
        };
        !row.module.is_empty()
            && !row.id.is_empty()
            && there
            && unique
            && held.failed.is_none()
            && revocable(held, row)
    }

    /// Revokes one uniquely named ordinary permission. The caller supplies
    /// the current inventory for this session and authorizes the exact row
    /// at handoff; the route checks the row and its revoke offers again.
    pub async fn revoke(
        &self,
        held: &Permissions,
        row: &Grant,
        cancel: &CancelWrite,
    ) -> Result<Vec<u8>, CallError> {
        if !self.can_revoke(held, row) {
            return Err(detached().into());
        }
        self.remove(&revoke_params(row), cancel).await
    }

    /// Removes the row `identity`, which counts on several computers, for
    /// `scope`: on that computer alone, or on all of them. The caller
    /// authorizes what its review showed at handoff.
    pub async fn revoke_shared(
        &self,
        identity: &Identity,
        scope: RemovalScope,
        cancel: &CancelWrite,
    ) -> Result<Vec<u8>, CallError> {
        self.remove(&scoped_revoke_params(identity, scope), cancel)
            .await
    }

    async fn remove(&self, params: &Value, cancel: &CancelWrite) -> Result<Vec<u8>, CallError> {
        self.change(
            Revoke,
            &REMOVE.map(PermissionOp::catalog),
            request(Revoke.op(), params),
            cancel,
        )
        .await
    }

    fn check(&self, required: &[CatalogOp]) -> Result<(), CallError> {
        self.view.recheck(required).map_err(call_error)
    }

    async fn query(
        &self,
        op: PermissionOp,
        required: &[CatalogOp],
        (_, _, body): Request,
    ) -> Result<Vec<u8>, CallError> {
        self.check(required)?;
        self.view
            .call(op.catalog(), body, call_options().timeout)
            .await
            .map_err(call_error)
    }

    async fn change(
        &self,
        op: PermissionOp,
        required: &[CatalogOp],
        (_, _, body): Request,
        cancel: &CancelWrite,
    ) -> Result<Vec<u8>, CallError> {
        if cancel.cancelled() {
            return Err(detached().into());
        }
        self.check(required)?;
        self.view
            .change(
                op.catalog(),
                required,
                body,
                confirmation_options().timeout,
                cancel,
            )
            .await
            .map_err(call_error)
    }
}

fn call_error(error: PairedError) -> CallError {
    match error {
        // The binding-specific transport refuses withdrawn offers before
        // forwarding; the app need not reconcile a write that never left.
        PairedError::OperationNotShared => {
            PairedError::NotSent(PairedFailure::PermissionsNotShared).into()
        }
        PairedError::Failed(reason) => CallError::OutcomeUnknown(Box::new(reason)),
        other => other.into(),
    }
}

#[cfg(test)]
mod tests;
