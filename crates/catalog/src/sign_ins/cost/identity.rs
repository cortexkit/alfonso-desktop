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
