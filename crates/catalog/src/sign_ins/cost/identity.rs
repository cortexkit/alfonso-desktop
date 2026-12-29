use super::super::uses::{Section, sections};
use crate::wire::connectors::cost::{Allowance, Basis, Metadata};
use crate::wire::connectors::{Connector, Kind, Plan, State};
use crate::wire::sync::Synced;

pub(super) fn base_key<'a>(rows: &'a [Connector], key: &str) -> Option<&'a Connector> {
    if key.trim().is_empty() {
        return None;
    }
    let mut matching = rows.iter().filter(|row| row.id == key);
    let row = matching.next()?;
    (matching.next().is_none()
        && row.kind == Kind::ApiKey
        && row.status.state != State::Damaged
        && row.home_computer.is_none()
        && row.sync_conflict.is_none()
        && row.cost != Metadata::Unreadable)
        .then_some(row)
}

/// Keep the facts that identify the saving and its cost, not the inventory row.
#[derive(PartialEq, Eq)]
pub(super) struct Identity {
    pub(super) key: String,
    incarnation: String,
    name: String,
    label: Option<String>,
    catalog_provider: Option<String>,
    model_provider: Option<String>,
    plan: Option<Plan>,
    cost: Metadata,
    uses: Vec<Section>,
    sync: Option<Synced>,
}

impl Identity {
    pub(super) fn of(row: &Connector) -> Self {
        Self {
            key: row.id.clone(),
            incarnation: row.incarnation.clone(),
            name: row.name.clone(),
            label: row.label.clone(),
            catalog_provider: row.provider.clone(),
            model_provider: row.fusiform_provider_id.clone(),
            plan: row.plan.clone(),
            cost: row.cost.clone(),
            uses: sections(row),
            sync: row.sync.clone(),
        }
    }

    /// Whether `self` is the same saving of the key at the same cost, now
    /// with the versions of a synced one: the vault started to sync it, or
    /// another computer changed a version, and what the person was shown of
    /// it still holds.
    pub(super) fn follows(&self, before: &Self) -> bool {
        let Self {
            key,
            incarnation,
            name,
            label,
            catalog_provider,
            model_provider,
            plan,
            cost,
            uses,
            sync,
        } = self;
        sync.as_ref().is_some_and(|sync| sync.set().is_some())
            && *key == before.key
            && *incarnation == before.incarnation
            && *name == before.name
            && *label == before.label
            && *catalog_provider == before.catalog_provider
            && *model_provider == before.model_provider
            && *plan == before.plan
            && *cost == before.cost
            && *uses == before.uses
    }

    pub(super) fn allowance(&self) -> Option<&Allowance> {
        metered_allowance(&self.cost)
    }
}

pub(super) fn metered_allowance(cost: &Metadata) -> Option<&Allowance> {
    match cost {
        Metadata::Known {
            basis: Basis::MeteredApi,
            allowance: Some(allowance),
            ..
        } => Some(allowance),
        _ => None,
    }
}
