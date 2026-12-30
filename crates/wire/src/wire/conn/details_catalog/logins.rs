//! The logins that a paired computer keeps: its vault's list, and the
//! changes that a computer with a copy may send there. They go only over the
//! very connection whose catalog offered them.

use super::{CatalogKind, CatalogOp, DetailsCatalog, PairedCatalogView, PairedError};
use crate::wire::{
    Op,
    bindings::Binding,
    call_options,
    conn::{CancelWrite, paired_module},
    connectors::manage::Order,
    operation_options, request,
};

const CHANGES: [Op; 5] = [
    Op::VaultManageLogout,
    Op::VaultManageRemove,
    Op::VaultManageReactivate,
    Op::VaultManageSetPlan,
    Op::VaultManageClearCondition,
];

fn catalog(op: Op, kind: CatalogKind) -> CatalogOp {
    CatalogOp {
        module: paired_module(op).expect("a login is changed on the computer that keeps it"),
        method: op.name(),
        kind,
    }
}

fn list() -> CatalogOp {
    catalog(Op::ConnectorsList, CatalogKind::Query)
}

/// Everything a computer must share before a copy here offers any change:
/// no change goes without the list it is based on.
pub(super) fn offers() -> impl Iterator<Item = CatalogOp> {
    std::iter::once(list()).chain(CHANGES.map(|op| catalog(op, CatalogKind::Mutate)))
}

/// The vault of one paired computer over one connection to it.
pub struct PairedLogins<'a>(&'a dyn PairedCatalogView);

impl DetailsCatalog {
    /// None while `binding` isn't the connection that this catalog came over,
    /// or that connection is starting over.
    pub fn paired_logins(&self, binding: &Binding) -> Option<PairedLogins<'_>> {
        self.view(binding).ok().map(PairedLogins)
    }
}

impl PairedLogins<'_> {
    /// Whether the computer shares the list and every change with this app.
    pub fn shared(&self) -> bool {
        offers().all(|op| self.0.offers(op))
    }

    pub async fn list(&self) -> Result<Vec<u8>, PairedError> {
        let (_, _, body) = request(Op::ConnectorsList, &serde_json::json!({}));
        self.0.call(list(), body, call_options().timeout).await
    }

    /// Sends `order` once. The vault there answers only after the person
    /// answered the question on this computer.
    pub async fn change(
        &self,
        order: &Order,
        cancel: &CancelWrite,
    ) -> Result<Vec<u8>, PairedError> {
        let op = catalog(order.change.op(), CatalogKind::Mutate);
        let (_, _, body) = order.request();
        self.0
            .change(
                op,
                &[list()],
                body,
                operation_options(order.change.op(), call_options(), None).timeout,
                cancel,
            )
            .await
    }
}
