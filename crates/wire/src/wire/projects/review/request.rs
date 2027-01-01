//! The review requests, as the service's recordings show them. Removal and
//! hiring have their own paths and are never built here.

use serde_json::{Value, json};
use subc_client_rs::CatalogList;

use super::super::{Op, Request};
use super::{PackageRef, ReviewDigest, ReviewId, SourceRef};
use crate::permission_sign::review::SignedGrant;
use crate::wire::card_picks::Selections;

/// How much of a script one source read asks for. Every read asks for
/// this much, the last one too: the service answers with what remains.
pub const SOURCE_LENGTH: u64 = 16_384;

/// The change a review is prepared for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change<'a> {
    /// Add a package, at this version, for the fleet.
    Add { name: &'a str, version: &'a str },
    /// Move the fleet's install of a package to this version.
    Update { name: &'a str, version: &'a str },
    /// Move the fleet's installs of several packages, each to its version,
    /// by one approval that applies all of them or none. Only this
    /// computer's own service takes a list, of 1 to 16 packages.
    Updates(&'a [PackageRef]),
    /// Approve this selected release on this computer, without changing the fleet selection.
    ApproveHere { name: &'a str, version: &'a str },
}

impl Change<'_> {
    fn params(self) -> Value {
        match self {
            Self::Add { name, version } => json!({"add": {"name": name, "version": version}}),
            Self::Update { name, version } => {
                json!({"update": {"name": name, "version": version}})
            }
            Self::Updates(packages) => {
                let list: Vec<Value> = packages
                    .iter()
                    .map(|one| json!({"name": one.package, "version": one.version}))
                    .collect();
                json!({"update": list})
            }
            Self::ApproveHere { name, version } => {
                json!({"approve_here": {"name": name, "version": version}})
            }
        }
    }
}

/// Prepares a review of `change`. A review prepared again in the same
/// opening, after the service said the first one changed or ran out, names
/// that one in `replaces` so the service retires it.
pub fn prepare(change: Change<'_>, replaces: Option<&ReviewId>) -> Request {
    let mut params = json!({"change": change.params(), "review": "v2"});
    if let Some(replaced) = replaces {
        params["replaces"] = json!(replaced.as_str());
    }
    Request::new(Op::CatalogReviewPrepare, params)
}

/// Reads a review again by its id.
pub fn get(review_id: &ReviewId) -> Request {
    Request::new(
        Op::CatalogReviewGet,
        json!({"review_id": review_id.as_str()}),
    )
}

/// What Agents and Projects advertises once it can ask one question for
/// several plugins of a review.
const SHARED_LISTS: &str = "catalog-review-picks-packages/v1";
/// The name this app says it accepts such a list by.
const ACCEPTED: &str = "picks.packages";

/// Whether `catalog`, the module list of one daemon connection, says that
/// its Agents and Projects can ask one question for several plugins.
pub fn shared_lists_served(catalog: &CatalogList) -> bool {
    served(catalog, SHARED_LISTS)
}

/// What Agents and Projects advertises once a list can carry the permissions
/// that its ticks give.
const SIGNED_PICKS: &str = "catalog-review-picks-grant/v1";
/// The name this app says it accepts such a list by.
const ACCEPTED_SIGNED: &str = "picks.grant";

/// The name this app says by that it reads the sentence with an operation that
/// a flow may use anew ([`super::Growth`]). The service advertises nothing for
/// it, and one that looks at such names passes over those it doesn't know.
const ACCEPTED_GROWTH_TEXT: &str = "flow.growth_text";

/// Whether `catalog` says that its Agents and Projects takes the permissions
/// that a review's ticks give, signed by the person.
pub fn signed_picks_served(catalog: &CatalogList) -> bool {
    served(catalog, SIGNED_PICKS)
}

fn served(catalog: &CatalogList, feature: &str) -> bool {
    let module = Op::CatalogReviewPrepare.module();
    catalog
        .modules
        .iter()
        .filter(|row| row.module_id == module)
        .filter_map(|row| row.capabilities.as_ref())
        .any(|capabilities| capabilities.provides.iter().any(|one| one == feature))
}

/// `request` for a service that can ask one question for several plugins:
/// preparing a review and reading one again say that this app shows such a
/// list. The service refuses to hand out a review with one otherwise. Every
/// other request is as it was, and a service that doesn't advertise the
/// feature ([`shared_lists_served`]) is never sent this.
pub fn accepting_shared_lists(request: Request) -> Request {
    accepting(request, ACCEPTED)
}

/// The same for lists that carry the permissions their ticks give
/// ([`signed_picks_served`]), for an app that shows and signs them.
pub fn accepting_signed_picks(request: Request) -> Request {
    accepting(request, ACCEPTED_SIGNED)
}

/// The same for the sentence with an operation that a flow may use anew.
pub fn accepting_growth_text(request: Request) -> Request {
    accepting(request, ACCEPTED_GROWTH_TEXT)
}

/// Requests the service's explanation of a changed automation template. The
/// service gives it only to an app that reads the sentence with an operation
/// ([`accepting_growth_text`]), too.
pub fn accepting_template_text(request: Request) -> Request {
    accepting(accepting_growth_text(request), "flow.template_text")
}

/// Requests publisher notes without changing the review or its approval.
/// Older services that take a feature list ignore an unknown name.
pub fn accepting_changelog(request: Request) -> Request {
    accepting(request, "package.changelog")
}

/// `request` saying that this app also accepts `feature`, where it is one that
/// hands out a review.
fn accepting(request: Request, feature: &str) -> Request {
    if !matches!(
        request.op(),
        Op::CatalogReviewPrepare | Op::CatalogReviewGet
    ) {
        return request;
    }
    let mut params = request.params().clone();
    match params.get_mut("accepts").and_then(Value::as_array_mut) {
        Some(accepts) if accepts.iter().any(|name| name == feature) => return request,
        Some(accepts) => accepts.push(feature.into()),
        None => params["accepts"] = json!([feature]),
    }
    Request::new(request.op(), params)
}

/// Asks which permissions the ticks `selections` in the review give. The
/// service keeps nothing of the question.
pub fn picked_grants(
    review_id: &ReviewId,
    review_digest: &ReviewDigest,
    selections: &Selections,
) -> Request {
    Request::new(
        Op::CatalogReviewPickedGrants,
        json!({
            "review_id": review_id.as_str(),
            "review_digest": review_digest.as_str(),
            "selections": selections,
        }),
    )
}

/// The apply `request` with the permissions its ticks give, `signed` by the
/// person.
pub fn with_grants(request: Request, signed: &[SignedGrant]) -> Request {
    if request.op() != Op::CatalogReviewApply || signed.is_empty() {
        return request;
    }
    let mut params = request.params().clone();
    let containers = signed.iter().map(|one| {
        json!({
            "section": one.section,
            "grant_id": one.grant_id,
            "container_b64url": one.container_b64url,
        })
    });
    params["grant_containers"] = containers.collect();
    Request::new(request.op(), params)
}

/// Reads the range of a review's script that starts at `offset`.
pub fn source(review_id: &ReviewId, source_ref: &SourceRef, offset: u64) -> Request {
    Request::new(
        Op::CatalogReviewSource,
        json!({
            "review_id": review_id.as_str(),
            "source_ref": source_ref.as_str(),
            "offset": offset,
            "length": SOURCE_LENGTH,
        }),
    )
}

/// Compares the two archives an update review names for `package`.
pub fn compare(review_id: &ReviewId, package: &str) -> Request {
    Request::new(
        Op::CatalogReviewCompare,
        json!({"review_id": review_id.as_str(), "package": package}),
    )
}

/// Applies the review the person read. `request_key` belongs to this one
/// press of this one review and digest; a retry of the same attempt sends
/// the same key, and the service answers it with its first reply.
/// `selections` is what the person picked, by each list's key, for a
/// review that offers lists; a review that offers none sends no member.
pub fn apply(
    review_id: &ReviewId,
    review_digest: &ReviewDigest,
    request_key: &str,
    selections: Option<&Selections>,
) -> Request {
    let mut params = json!({
        "review_id": review_id.as_str(),
        "review_digest": review_digest.as_str(),
        "request_key": request_key,
    });
    if let Some(selections) = selections {
        params["selections"] = json!(selections);
    }
    Request::new(Op::CatalogReviewApply, params)
}

/// How the apply sent under `request_key` ended. Always by the key of the
/// attempt, never by the review's id: a review can be applied under one key
/// only, and the key says which attempt the answer is for.
pub fn status(request_key: &str) -> Request {
    Request::new(Op::CatalogReviewStatus, json!({"request_key": request_key}))
}
