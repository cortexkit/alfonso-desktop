//! Which operations the modules of this computer list in the daemon's module
//! catalog. An operation that no capability stands for is asked for only
//! while it is listed there.

use serde_json::json;
use subc_client_rs::{CatalogEntry, CatalogList};
use subc_protocol::{RouteTarget, manifest::ProviderRole};

use super::{Op, is_prefrontal, request};

/// Whether a running module lists `op` on the surface the app sends it to.
pub fn serves(catalog: &CatalogList, op: Op) -> bool {
    catalog
        .modules
        .iter()
        .filter(|module| module.is_running())
        .any(|module| lists(module, op))
}

/// Whether `module` lists `op` on the surface the app sends it to, running or
/// not. A module's `control_ops` are what CortexKit itself calls, never these.
pub fn lists(module: &CatalogEntry, op: Op) -> bool {
    match request(op, &json!({})).0 {
        RouteTarget::ManagementSurface { module_id } => {
            (module.module_id == module_id
                || (is_prefrontal(&module_id) && is_prefrontal(&module.module_id)))
                && module.roles.iter().any(|role| {
                    matches!(role, ProviderRole::ManagementSurface { operations, .. }
                        if operations.iter().any(|served| served.name == op.name()))
                })
        }
        RouteTarget::InternalService {
            module_id,
            service_id,
        } => {
            module.module_id == module_id
                && module.roles.iter().any(|role| {
                    matches!(role, ProviderRole::InternalService { service_id: id, operations, .. }
                        if *id == service_id && operations.iter().any(|served| served == op.name()))
                })
        }
        RouteTarget::ToolProvider { .. } => false,
    }
}
