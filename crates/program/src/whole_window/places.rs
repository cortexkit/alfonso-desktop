//! A link that was gone for a moment, under every place and its states.

use subc_client_rs::ConnectionState;

use alfonso_desktop::holder::pane_key;
use alfonso_desktop::state::{App, FIRST};
use alfonso_desktop::test_support::connection_changed;
use alfonso_desktop::test_support::still::{Still, on_each, scene};
use alfonso_desktop::test_support::{click, rect_of, settle, window_of};
use rune::Runtime;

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
    super::set_areas();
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

const ANSWERED_PLACES: &[(&str, &str)] = &[
    ("Rooms", "rooms-live"),
    ("Artifacts", "reader-review"),
    ("Flows", "flows-live"),
    ("Catalog", "catalog-index-answered"),
    ("Computers", "computers-live"),
    ("Permissions", "computers-live"),
    ("Backup & Restore", "backup-rest"),
    ("Sign-ins & keys", "01-rest"),
    ("Projects & Workspaces", "projects-project"),
    ("Memories", "magic-context-you"),
    ("Usage", "usage-live"),
    ("Analytics", "analytics-live"),
    ("Needs you", "pane-needs-live"),
    ("Settings", "settings-fields"),
    (alfonso_core::views::STATUS_PAGE_PLACE, "status-page"),
];

fn show(rt: &mut Runtime<App>, place: &str) {
    rt.update(|s, tx| s.open_view_keyed(place, tx));
    rt.frame(0.);
    assert_eq!(
        rt.state.view_of(FIRST).id,
        alfonso_desktop::views::place_key(place)
    );
}

fn texts(rt: &Runtime<App>, roots: &[String]) -> Vec<String> {
    let mut list: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.visible[2] > 0. && e.visible[3] > 0.)
        .filter(|e| {
            e.path
                .split('/')
                .any(|key| roots.iter().any(|root| root == key))
        })
        .filter_map(|e| e.text.map(|text| text.to_string()))
        .collect();
    list.sort();
    list
}

fn page_text(rt: &Runtime<App>) -> Vec<String> {
    let roots: Vec<_> = rt
        .state
        .shown_panes(FIRST)
        .into_iter()
        .map(|(pane, _)| pane_key(pane))
        .collect();
    texts(rt, &roots)
}

fn toggle(rt: &mut Runtime<App>, key: &str) {
    let button = rect_of(rt, key).unwrap_or_else(|| panic!("{key} isn't drawn"));
    click(rt, button);
    rt.frame(0.);
}

#[test]
fn answered_rail_places_keep_every_line_in_the_reopening_frame() {
    super::set_areas();
    let mut faults = Vec::new();
    for &(place, fixture) in ANSWERED_PLACES {
        let mut rt = scene(fixture);
        show(&mut rt, place);
        settle(&mut rt, 4);
        let before = page_text(&rt);
        let elsewhere = if place == "Rooms" {
            "Computers"
        } else {
            "Rooms"
        };
        show(&mut rt, elsewhere);
        settle(&mut rt, 2);
        show(&mut rt, place);
        let after = page_text(&rt);
        if before.is_empty() || after != before {
            faults.push(format!("{place}: before {before:?}, after {after:?}"));
        }
    }
    for (fixture, trigger, root) in [
        ("approvals-list", "approvals", "approvals-list"),
        ("notices-open", "notices", "notices-list"),
    ] {
        let mut rt = scene(fixture);
        let roots = [root.to_owned()];
        // The reference and returning frame both come from the real button,
        // not an already expanded notice arranged for a picture.
        toggle(&mut rt, trigger);
        toggle(&mut rt, trigger);
        let before = texts(&rt, &roots);
        toggle(&mut rt, trigger);
        assert!(texts(&rt, &roots).is_empty(), "{fixture} didn't close");
        toggle(&mut rt, trigger);
        let after = texts(&rt, &roots);
        if before.is_empty() || after != before {
            faults.push(format!("{fixture}: before {before:?}, after {after:?}"));
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

fn opens_with_answered_content(place: &str, fixture: &str) {
    super::set_areas();
    let mut rt = window_of((1440., 900.));
    show(&mut rt, "Computers");
    let (_, answer) = alfonso_desktop::test_support::picture_scenes()
        .iter()
        .find(|(name, _)| *name == fixture)
        .unwrap_or_else(|| panic!("missing scene {fixture}"));
    rt.update(|s, _| {
        answer(s);
        if place == "Artifacts" {
            use alfonso_core::wire::artifacts::{Address, Content};

            // The review has answered, but the file it names has not. The
            // reader title, version strip and review facts must not wait for it.
            for id in ["<snapshot-artifact-1>", "<snapshot-artifact-2>"] {
                s.data
                    .artifacts
                    .set_content(Address::Artifact(id.to_owned()).key(), Content::Reading);
            }
        }
        s.show_view_keyed("Computers");
    });
    assert_eq!(rt.state.view_of(FIRST).id, "Computers");
    settle(&mut rt, 4);
    show(&mut rt, place);
    let first = page_text(&rt);
    assert!(!first.is_empty(), "{place} had no text on opening");
    let waiting: Vec<_> = first
        .iter()
        .filter(|text| {
            place != "Artifacts" || text.as_str() != alfonso_core::panes::reader::READING
        })
        .filter(|text| {
            ["Reading", "Finding", "Looking", "Checking", "Loading"]
                .iter()
                .any(|word| text.starts_with(word))
        })
        .collect();
    assert!(waiting.is_empty(), "{place} opened with {waiting:?}");
    settle(&mut rt, 4);
    assert_eq!(first, page_text(&rt), "{place} didn't open whole");
}

macro_rules! opens_with_answer {
    ($test:ident, $place:literal, $fixture:literal) => {
        #[test]
        fn $test() {
            opens_with_answered_content($place, $fixture);
        }
    };
}

opens_with_answer!(
    answered_rail_artifacts_open_whole,
    "Artifacts",
    "reader-review"
);
opens_with_answer!(answered_rail_automations_open_whole, "Flows", "flows-live");
opens_with_answer!(
    answered_rail_catalog_opens_whole,
    "Catalog",
    "catalog-index-answered"
);
opens_with_answer!(
    answered_rail_backup_opens_whole,
    "Backup & Restore",
    "backup-rest"
);
opens_with_answer!(
    answered_rail_projects_open_whole,
    "Projects & Workspaces",
    "projects-project"
);
opens_with_answer!(
    answered_rail_memories_open_whole,
    "Memories",
    "magic-context-you"
);
opens_with_answer!(
    answered_rail_permissions_open_whole,
    "Permissions",
    "computers-live"
);
opens_with_answer!(
    answered_rail_vault_opens_whole,
    "Sign-ins & keys",
    "01-rest"
);
