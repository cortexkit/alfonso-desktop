//! Whether this computer serves every operation the review of a removal
//! with a choice of records needs. A module declares no capability for
//! them; its entry in the daemon's module catalog lists each operation it
//! serves by name. While one of them isn't listed, the app offers only the
//! review that removes the registration.

use serde_json::json;
use subc_client_rs::CatalogList;
use subc_protocol::{RouteTarget, manifest::ProviderRole};

use crate::wire::{Op, is_prefrontal, request};

/// The reviews and the status reads of the three services that hold a
/// project's records, and the read that names this computer.
const REVIEW: [Op; 7] = [
    Op::CoreProjectRemovalReview,
    Op::CoreProjectRemovalStatus,
    Op::McProjectRemovalReview,
    Op::McProjectRemovalStatus,
    Op::OccipitalRemovalPreview,
    Op::OccipitalRemovalStatus,
    Op::NodeSelf,
];

/// What this computer serves of the review, from one module catalog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Served {
    review: bool,
    members: bool,
}

impl Served {
    /// Every operation, for tests that open the review.
    #[cfg(any(test, feature = "test-support"))]
    pub const ALL: Self = Self {
        review: true,
        members: true,
    };

    /// What a computer that can't list a shared project's computers serves.
    #[cfg(any(test, feature = "test-support"))]
    pub const WITHOUT_MEMBERS: Self = Self {
        review: true,
        members: false,
    };

    pub fn from_catalog(catalog: &CatalogList) -> Self {
        Self {
            review: REVIEW.into_iter().all(|op| serves(catalog, op)),
            members: serves(catalog, Op::HubMembers),
        }
    }

    /// Whether the review can open at all.
    pub fn review(self) -> bool {
        self.review
    }

    /// Whether it can also open for a shared project, whose computers only
    /// the hub's own member list names.
    pub fn members(self) -> bool {
        self.members
    }
}

/// Whether a running module lists `op` on the surface the app sends it to.
pub fn serves(catalog: &CatalogList, op: Op) -> bool {
    let (target, _, _) = request(op, &json!({}));
    catalog
        .modules
        .iter()
        .filter(|module| module.is_running())
        .any(|module| match &target {
            RouteTarget::ManagementSurface { module_id } => {
                (module.module_id == *module_id
                    || (is_prefrontal(module_id) && is_prefrontal(&module.module_id)))
                    && module.roles.iter().any(|role| {
                        matches!(role, ProviderRole::ManagementSurface { operations, .. }
                            if operations.iter().any(|served| served.name == op.name()))
                    })
            }
            RouteTarget::InternalService {
                module_id,
                service_id,
            } => {
                module.module_id == *module_id
                    && module.roles.iter().any(|role| {
                        matches!(role, ProviderRole::InternalService { service_id: id, operations, .. }
                            if id == service_id && operations.iter().any(|served| served == op.name()))
                    })
            }
            RouteTarget::ToolProvider { .. } => false,
        })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// A catalog serving each operation of `ops` on the surface the app
    /// sends it to.
    fn catalog(ops: &[Op]) -> CatalogList {
        let modules: Vec<Value> = ops
            .iter()
            .map(|&op| {
                let (module, role) = match request(op, &json!({})).0 {
                    RouteTarget::ManagementSurface { module_id } => (
                        module_id,
                        json!({
                            "role": "management_surface",
                            "operations": [{"name": op.name(), "kind": "query"}],
                            "config_schema": {}, "observability": [], "identity_scope": [],
                        }),
                    ),
                    RouteTarget::InternalService {
                        module_id,
                        service_id,
                    } => (
                        module_id,
                        json!({
                            "role": "internal_service", "service_id": service_id,
                            "transport": "bulk", "agent_facing": false,
                            "operations": [op.name()],
                        }),
                    ),
                    other => panic!("no removal operation goes to {other:?}"),
                };
                json!({"module_id": module, "control_ops": [], "roles": [role]})
            })
            .collect();
        serde_json::from_value(json!({"generation": 1, "modules": modules})).unwrap()
    }

    #[test]
    fn the_review_needs_every_operation_and_members_only_for_a_shared_project() {
        let every: Vec<Op> = REVIEW.into_iter().chain([Op::HubMembers]).collect();
        assert_eq!(Served::from_catalog(&catalog(&every)), Served::ALL);
        assert_eq!(
            Served::from_catalog(&catalog(&REVIEW)),
            Served::WITHOUT_MEMBERS
        );
        for missing in REVIEW {
            let some: Vec<Op> = every.iter().copied().filter(|op| *op != missing).collect();
            assert!(
                !Served::from_catalog(&catalog(&some)).review(),
                "without {missing:?}"
            );
        }
        assert_eq!(Served::from_catalog(&catalog(&[])), Served::default());
    }

    /// Agent Coordination and Magic Context name their reviews alike, so an
    /// operation counts only on the module and surface it is sent to.
    #[test]
    fn another_module_with_the_same_operation_name_does_not_count() {
        let agents = catalog(&[Op::CoreProjectRemovalReview]);
        assert!(serves(&agents, Op::CoreProjectRemovalReview));
        assert!(!serves(&agents, Op::McProjectRemovalReview));
        let context = catalog(&[Op::McProjectRemovalReview]);
        assert!(serves(&context, Op::McProjectRemovalReview));
        assert!(!serves(&context, Op::CoreProjectRemovalReview));
    }

    #[test]
    fn a_stopped_module_serves_nothing() {
        let mut stopped = serde_json::to_value(json!({"generation": 1, "modules": [{
            "module_id": "entorhinal", "control_ops": [], "state": "stopped",
            "roles": [{
                "role": "management_surface",
                "operations": [{"name": "node.self", "kind": "query"}],
                "config_schema": {}, "observability": [], "identity_scope": [],
            }],
        }]}))
        .unwrap();
        let read = |value: &Value| serde_json::from_value::<CatalogList>(value.clone()).unwrap();
        assert!(!serves(&read(&stopped), Op::NodeSelf));
        stopped["modules"][0]
            .as_object_mut()
            .unwrap()
            .remove("state");
        assert!(serves(&read(&stopped), Op::NodeSelf));
    }
}
