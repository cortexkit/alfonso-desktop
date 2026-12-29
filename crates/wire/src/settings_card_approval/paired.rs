//! The paired approval names the computer that filed the plan and the
//! device answering it. The fingerprint of the connection is not the
//! fingerprint of the filing computer’s key.

use super::{Card, Refusal, Unreadable, canonical, json};
use crate::approval_registration::{
    ConnectionIdentity, LiveRoute, PairingIdentity, PresenceBinding, RouteGeneration, Rules,
};
use crate::wire::consent::Approvals;
use crate::wire::paired_approval::PairingFacts;

/// A paired card, its serving connection and the registration that was
/// actually checked over that connection. Rebuilt before and after the
/// system check, so a reconnect cannot inherit a press.
#[derive(Clone, PartialEq, Eq)]
pub struct Paired {
    pub(super) binding: PresenceBinding,
    identity: PairingIdentity,
    route: ConnectionIdentity,
    revision: u64,
    standing: u64,
    id: String,
    pub(super) name: String,
}

impl Paired {
    pub fn from_watch(
        approvals: &Approvals,
        id: &str,
        route: &LiveRoute,
        registration: &Rules,
        name: String,
    ) -> Option<Self> {
        let standing = approvals.settings_served(id, route)?;
        let (binding, identity, revision) = registration.settings_binding(route)?;
        if name.trim().is_empty() {
            return None;
        }
        Some(Self {
            binding,
            identity,
            route: route.identity(),
            revision,
            standing,
            id: id.into(),
            name,
        })
    }

    pub fn computer(&self) -> &str {
        &self.binding.computer
    }

    pub fn link(&self) -> u64 {
        let RouteGeneration::Paired(number) = self.route.generation() else {
            unreachable!("a paired watch")
        };
        number
    }

    pub fn matches(&self, route: &LiveRoute) -> bool {
        self.route == route.identity()
    }

    pub(super) fn holds(&self, card: &Card) -> bool {
        self.id == card.id
    }
}

pub(super) fn statement(
    card: &Card,
    pairing: &PairingFacts,
    issued_at_ms: i64,
) -> Result<String, Refusal> {
    let plan = card.plan.as_ref().ok_or(Refusal::NotHere)?;
    let plan = plan.signable().map_err(Refusal::Unreadable)?;
    canonical::encode(&json!({
        "v": "ck-config-consent/v3",
        "computer": pairing.computer,
        "device_fingerprint": pairing.device_fingerprint,
        "pairing_id": pairing.pairing_id,
        "elicitation_id": card.id,
        "round": card.round.to_string(),
        "plan_digest": plan.digest,
        "base_revision": plan.base_revision,
        "decision": "approved",
        "issued_at_ms": issued_at_ms.to_string(),
    }))
    .map_err(|_| Refusal::Unreadable(Unreadable::Card))
}
