//! Email permissions on a named paired computer. The catalog watch can see
//! these offers, but only this route builds requests from them.

use super::{
    CatalogKind, CatalogOp, DetailsCatalog, PairedCatalogView, PairedError, PairedFailure,
    PairedWatch, Watch, detached,
};
use crate::wire::permissions::revocable;
use crate::wire::projects::computers::Candidate;
use crate::wire::{
    Op, Request,
    bindings::{Binding, Computer},
    call_options, confirmation_options,
    conn::CancelWrite,
    connection_rules::email::EmailRule,
    connections::{self, email_senders},
    permissions::{Grant, Permissions, ScopeKind, list_params_with_features, revoke_params},
    projects::computers::is_machine_id,
    request,
};
use subc_client_rs::{CallError, SubscribeOptions};

#[derive(Clone, Copy)]
enum EmailOp {
    Senders,
    Overview,
    Watch,
    Add,
    List,
    Revoke,
}

use EmailOp::{Add, List, Overview, Revoke, Senders, Watch as Changes};

impl EmailOp {
    fn op(self) -> Op {
        match self {
            Senders => Op::ConnectionsEmailSenders,
            Overview => Op::ConnectionsOverview,
            Changes => Op::ConnectionsWatch,
            Add => Op::ConnectionRuleAdd,
            List => Op::PermissionsList,
            Revoke => Op::PermissionsRevoke,
        }
    }

    fn catalog(self) -> CatalogOp {
        let op = self.op();
        CatalogOp {
            module: op.module(),
            method: op.name(),
            kind: match self {
                Senders | Overview | List => CatalogKind::Query,
                Add | Revoke => CatalogKind::Mutate,
                Changes => CatalogKind::Watch,
            },
        }
    }
}

const EMAIL: [EmailOp; 6] = [Senders, Overview, Changes, Add, List, Revoke];
const SAVE: [EmailOp; 5] = [Senders, Changes, Add, List, Revoke];
const INVENTORY: [EmailOp; 1] = [List];
const REMOVE: [EmailOp; 2] = [List, Revoke];

pub(super) fn offers() -> impl Iterator<Item = CatalogOp> {
    EMAIL.into_iter().map(EmailOp::catalog)
}

pub(super) fn contains(op: Op) -> bool {
    EMAIL.into_iter().any(|email| email.op() == op)
}

/// A catalog snapshot on the connection of the verified sending computer.
/// Requests never follow the agent to the computer where it runs, or follow
/// the link to a replacement connection.
pub struct PairedEmail<'a> {
    machine: &'a str,
    view: &'a dyn PairedCatalogView,
}

impl DetailsCatalog {
    /// `computer` must be a current candidate from the paired inventory and
    /// `binding` the verified connection to that computer, independent of
    /// where the agent receiving the permission runs.
    pub fn paired_email<'a>(
        &'a self,
        binding: &Binding,
        computer: Candidate<'a>,
    ) -> Result<PairedEmail<'a>, CallError> {
        if !is_machine_id(computer.machine)
            || !matches!(&binding.computer, Computer::Paired { fingerprint, .. }
                if fingerprint == computer.fingerprint)
        {
            return Err(detached().into());
        }
        Ok(PairedEmail {
            machine: computer.machine,
            view: self.view(binding).map_err(call_error)?,
        })
    }
}

impl PairedEmail<'_> {
    pub fn check_save(&self) -> Result<(), CallError> {
        self.check(&SAVE.map(EmailOp::catalog))
    }

    pub fn check_list(&self) -> Result<(), CallError> {
        self.check(&INVENTORY.map(EmailOp::catalog))
    }

    pub fn check_revoke(&self) -> Result<(), CallError> {
        self.check(&REMOVE.map(EmailOp::catalog))
    }

    /// The unscoped sender inventory. A connection-specific provider lookup
    /// cannot go through this route.
    pub async fn senders(&self) -> Result<Vec<u8>, CallError> {
        self.query(
            Senders,
            &SAVE.map(EmailOp::catalog),
            email_senders::request(),
        )
        .await
    }

    /// Names may be missing even while the computer offers every operation
    /// needed to save. This read is never a prerequisite for those operations.
    pub async fn overview(&self) -> Result<Vec<u8>, CallError> {
        self.query(Overview, &[Overview.catalog()], connections::overview())
            .await
    }

    /// The existing notice of connections changes. Use an empty digest
    /// when there is no overview to start from.
    pub async fn watch(&self, digest: &str) -> Result<Watch, CallError> {
        self.check_save()?;
        let params = serde_json::json!({ "digest": digest });
        let stream = self
            .view
            .watch(
                Changes.catalog(),
                params.to_string().into_bytes(),
                SubscribeOptions::default().route_open_timeout,
            )
            .await
            .map_err(call_error)?;
        Ok(Watch::Paired(PairedWatch::new(stream)))
    }

    /// Requests the email-scope inventory regardless of whether the computer
    /// still shares the operations needed to save a new one.
    pub async fn list(&self, since: Option<String>) -> Result<Vec<u8>, CallError> {
        let request = request(List.op(), &list_params_with_features(since));
        self.query(List, &INVENTORY.map(EmailOp::catalog), request)
            .await
    }

    /// Hands off the whole reviewed Gmail rule at most once. The caller
    /// authorizes it at handoff and cancels if the review no longer stands.
    pub async fn add(&self, rule: &EmailRule, cancel: &CancelWrite) -> Result<Vec<u8>, CallError> {
        if rule.computer() != self.machine {
            return Err(detached().into());
        }
        self.change(Add, &SAVE.map(EmailOp::catalog), rule.request(), cancel)
            .await
    }

    /// Checks the exact row before a press can authorize it. The caller
    /// must also check the revoke offers and prove that the inventory was
    /// read on this binding and session. A row of a module that can't
    /// be reached is refused: its last read doesn't prove its id names one row.
    pub fn can_revoke_row(&self, held: &Permissions, row: &Grant) -> bool {
        let unique = held.inventory.as_ref().is_some_and(|inventory| {
            !inventory
                .missing
                .iter()
                .any(|item| item.module == row.module)
                && inventory.has_unique_grant_id(&row.module, &row.id)
        });
        let email = match &row.scope_kind {
            Some(ScopeKind::Email(Some(scope))) => scope.computer == self.machine,
            Some(ScopeKind::Email(None)) => true,
            _ => false,
        };
        row.module == "plexus"
            && !row.id.is_empty()
            && email
            && unique
            && held.failed.is_none()
            && revocable(held, row)
    }

    /// Revokes one uniquely named ordinary email grant. The caller supplies
    /// the current inventory for this session and authorizes the exact row
    /// at handoff; the route checks the row and its revoke offers again.
    pub async fn revoke(
        &self,
        held: &Permissions,
        row: &Grant,
        cancel: &CancelWrite,
    ) -> Result<Vec<u8>, CallError> {
        if !self.can_revoke_row(held, row) {
            return Err(detached().into());
        }
        self.change(
            Revoke,
            &REMOVE.map(EmailOp::catalog),
            request(Revoke.op(), &revoke_params(row)),
            cancel,
        )
        .await
    }

    fn check(&self, required: &[CatalogOp]) -> Result<(), CallError> {
        self.view.recheck(required).map_err(call_error)
    }

    async fn query(
        &self,
        op: EmailOp,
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
        op: EmailOp,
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
            PairedError::NotSent(PairedFailure::EmailOperationNotShared).into()
        }
        PairedError::Failed(reason) => CallError::OutcomeUnknown(Box::new(reason)),
        other => other.into(),
    }
}

#[cfg(test)]
mod tests;
