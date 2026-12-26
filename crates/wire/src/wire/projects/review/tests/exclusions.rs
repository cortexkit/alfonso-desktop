//! Recordings no request of the review flow comes from, each row named with
//! the reason it is left out. A row added to one of them fails here until it
//! is named.

use super::*;

const AGENT_COORDINATION: &str =
    "catalog.hire_prepare and agent.create belong to Agent Coordination; the app never sends them";
const PROPOSAL_TOOL: &str = "the fleet proposal tool is called by a Fonso, never by the app";

/// Names every row of `file` as left out for `reason`, and checks that the
/// rows send exactly `methods`, which is what the reason rests on.
fn excluded(
    file: &'static str,
    text: &str,
    reason: &'static str,
    cases: &[&str],
    methods: &[&str],
) {
    let table: Vec<_> = cases
        .iter()
        .map(|case| (*case, Use::Excluded(reason)))
        .collect();
    let recording = recording(file, text, &table);
    let sent: BTreeSet<String> = recording
        .rows
        .iter()
        .map(|row| {
            let request: Value = serde_json::from_str(&row.request).unwrap();
            let method = request.get("method").or_else(|| request.get("name"));
            method.and_then(Value::as_str).unwrap().to_owned()
        })
        .collect();
    let methods: BTreeSet<String> = methods.iter().map(|one| (*one).to_owned()).collect();
    assert_eq!(sent, methods, "{file}");
    recording.done();
}

/// Removal isn't reviewed through this flow: the app builds no `remove`
/// change, and never applies a review it didn't prepare.
#[test]
fn removal_rows_are_left_out() {
    let text = fixture!("catalog-review-v2/removal.json");
    excluded(
        "removal.json",
        text,
        "removal is not reviewed through this flow; the app builds no remove change",
        &[
            "prepare-remove-retained-root",
            "apply-remove-retained-root",
            "prepare-remove-last-root",
            "apply-remove-last-root",
        ],
        &["catalog.review_prepare", "catalog.review_apply"],
    );
    let rows: Vec<Value> = serde_json::from_str(text).unwrap();
    for row in rows.iter().filter(|row| {
        row["request_bytes"]
            .as_str()
            .unwrap()
            .contains("catalog.review_prepare")
    }) {
        let request: Value = serde_json::from_str(row["request_bytes"].as_str().unwrap()).unwrap();
        assert!(request["params"]["change"].get("remove").is_some());
    }
}

#[test]
fn old_client_rows_are_left_out() {
    excluded(
        "old-client.json",
        fixture!("catalog-review-v2/old-client.json"),
        AGENT_COORDINATION,
        &["old-client-after-cutover"],
        &["agent.create"],
    );
}

/// The hiring and install exchanges from before the review: Agent
/// Coordination's hiring requests, the proposal tool, and the install
/// review the app's current install path sends, which that path's own tests
/// cover until it is retired.
#[test]
fn catalog_hire_v1_8_rows_are_left_out() {
    excluded(
        "catalog-hire-v1.8/app-approval.json",
        fixture!("catalog-hire-v1.8/app-approval.json"),
        AGENT_COORDINATION,
        &[
            "prepare_app_picks",
            "app_picks_declined",
            "app_picks_installed",
            "prepare_app_no_picks",
            "app_no_picks_installed",
        ],
        &["agent.create", "catalog.hire_prepare"],
    );
    excluded(
        "catalog-hire-v1.8/hire.json",
        fixture!("catalog-hire-v1.8/hire.json"),
        "catalog.hire_prepare, agent.create and catalog.card_status belong to Agent Coordination's hiring; the app never sends them",
        &[
            "prepare",
            "prepare_reused_agent_id",
            "create_installed",
            "card_status",
            "agent_id_taken",
            "already",
            "create_already",
            "review_changed",
            "kind_not_allowed",
            "review_expired",
            "prepare_workspace",
            "create_workspace_head",
        ],
        &[
            "agent.create",
            "catalog.card_status",
            "catalog.hire_prepare",
        ],
    );
    excluded(
        "catalog-hire-v1.8/refusals.json",
        fixture!("catalog-hire-v1.8/refusals.json"),
        AGENT_COORDINATION,
        &[
            "caller_forbidden",
            "flow_scope_not_admitted",
            "invalid_request",
            "request_key_required",
            "invalid_request_key",
            "invalid_name",
            "invalid_tag",
            "invalid_role_shape",
            "invalid_supervisor",
            "name_conflict",
            "agent_project_taken",
            "pick_invalid",
            "consumer_refused",
            "consumer_contract_violation",
            "card_facts_too_large",
            "card_picks_too_large",
            "review_changed",
            "review_expired",
            "not_found",
            "operator_declined",
            "unresolved_workspace",
            "agent_id_taken",
        ],
        &["agent.create"],
    );
    excluded(
        "catalog-hire-v1.8/create-role-shape-refusals.json",
        fixture!("catalog-hire-v1.8/create-role-shape-refusals.json"),
        AGENT_COORDINATION,
        &["shape", "invalid_project_id", "invalid_workspace_id"],
        &["agent.create"],
    );
    excluded(
        "catalog-hire-v1.8/retry-refusals.json",
        fixture!("catalog-hire-v1.8/retry-refusals.json"),
        AGENT_COORDINATION,
        &["package_not_installed", "pin_conflict"],
        &["agent.create"],
    );
    excluded(
        "catalog-hire-v1.8/new-root-reviews.json",
        fixture!("catalog-hire-v1.8/new-root-reviews.json"),
        "catalog.install_target_set's review belongs to the install path in use now, whose own tests cover it",
        &["skill", "flow", "persona"],
        &["catalog.install_target_set"],
    );
    excluded(
        "catalog-hire-v1.8/catalog-install-tool.json",
        fixture!("catalog-hire-v1.8/catalog-install-tool.json"),
        PROPOSAL_TOOL,
        &[
            "preparing",
            "waiting_for_approval",
            "installed",
            "already",
            "already_latest",
        ],
        &["catalog_install"],
    );
    excluded(
        "catalog-hire-v1.8/catalog-install-no-question.json",
        fixture!("catalog-hire-v1.8/catalog-install-no-question.json"),
        PROPOSAL_TOOL,
        &["no_question"],
        &["catalog_install"],
    );
    excluded(
        "catalog-hire-v1.8/tool-catalog.json",
        fixture!("catalog-hire-v1.8/tool-catalog.json"),
        "the proposal tool's description is read by the model, never by the app",
        &["all_tools", "catalog_install_only", "digest_only"],
        &["tool.catalog"],
    );
}
