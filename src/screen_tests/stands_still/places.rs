//! A link that was gone for a moment, under every place and its states.

use subc_client_rs::ConnectionState;

use super::{Still, on_each, scene};
use crate::source::connection::connection_changed;

/// One picture of each place, and of the states of each that a person can
/// leave standing while they do something else.
const PLACES: &[&str] = &[
    "fleet",
    "rooms-live",
    "artifacts-live",
    "artifact-filtered",
    "reader-markdown",
    "reader-review",
    "flows-live",
    "flows-story-rest",
    "flows-story-group",
    "flows-key-update",
    "catalog-all",
    "catalog-installed",
    "catalog-directory",
    "catalog-ok",
    "catalog-pack-in-use",
    "catalog-tools-held",
    "server-tools",
    "skill-update",
    "computers-live",
    "computers-opened",
    "computers-all-rest",
    "computers-approvals-on",
    "computers-devices-rest",
    "computers-devices-opened",
    "computers-hub-both",
    "computers-permissions-here",
    "computers-permissions-paired",
    "computers-vault-key-on",
    "desktop-joined",
    "backup-rest",
    "backup-opened",
    "backup-older",
    "backup-recovery-ready",
    "01-rest",
    "02-opened",
    "13-added",
    "30-gateway-opened",
    "sign-ins-names-opened",
    "sign-ins-shared",
    "sign-ins-v2-rows",
    "sign-ins-server-connect",
    "projects-project",
    "projects-workspace",
    "projects-kind-use",
    "projects-pack-set",
    "projects-heads",
    "projects-many",
    "magic-context-memories",
    "magic-context-opened",
    "magic-context-you",
    "magic-context-dreamer",
    "magic-context-panes",
    "mc-workspace-page",
    "usage-live",
    "analytics-live",
    "analytics-budgets",
    "budgets-details",
    "media-budgets-home",
    "budget-lists-local",
    "pane-analytics-live",
    "pane-analytics-plans",
    "pane-analytics-runs",
    "runs-state-detail",
    "settings-fields",
    "settings-accounts-rows",
    "settings-app-icon",
    "settings-approval-on",
    "settings-browser-found",
    "settings-capy-table",
    "settings-dependencies-shown",
    "settings-file-waiting",
    "settings-fleet-modules",
    "settings-fleet-magic-context",
    "settings-hints-table",
    "settings-input",
    "settings-licenses",
    "settings-mc-tasks-v2",
    "settings-mcp-servers",
    "settings-project-rows-override",
    "settings-routing-tasks",
    "settings-routing-task",
    "settings-routing-models",
    "settings-routing-plans",
    "settings-safety-matched",
    "settings-schedule-daily",
    "settings-scope-project",
    "settings-units",
    "settings-updates-mixed",
    "status-page",
    "status-page-details",
    "approvals-list",
    "notices-open",
    "permission-installed-module",
    "pane-permissions-live",
    "pane-needs-live",
    "rail-lists-project",
    "run-chart",
];

#[test]
fn a_link_gone_for_a_moment_leaves_every_place_standing() {
    on_each(PLACES.iter().copied(), |name| {
        let mut rt = scene(name);
        let mut still = Still::at_rest(&mut rt, name);
        // The status bar says how the link is, and that did change.
        let news = &["status"];
        for (step, state) in [
            ("the link drops", ConnectionState::Dropped),
            ("the link is back", ConnectionState::Restored { epoch: 2 }),
            ("the link drops again", ConnectionState::Dropped),
            (
                "the link is back again",
                ConnectionState::Restored { epoch: 3 },
            ),
        ] {
            still.through(&mut rt, step, news, |rt| {
                rt.update(|s, _| connection_changed(&mut s.data, state));
                rt.frame(0.);
            });
        }
        still.found()
    });
}
