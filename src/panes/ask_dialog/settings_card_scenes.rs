//! Pictures of a card that asks to change this computer's settings, on its own
//! list, made from the card Approvals' samples record with other changes in it.
//! A picture's window approves nothing, so the state a registration would give
//! the card is stood in for the picture alone.

use alfonso_core::panes::approval_key::CardStage;
use alfonso_core::panes::approval_key::first_allow::Step;
use alfonso_core::wire::consent::{self, Update};
use serde_json::{Value, json};

use super::open;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("settings-here-ready", |s| {
        crate::panes::settings::context_card_schema(s);
        show(s, &two_changes(), Some(CardStage::Ready))
    }),
    ("settings-here-returned", returned),
    ("settings-here-set-up", |s| {
        show(s, &two_changes(), Some(CardStage::NotSetUp))
    }),
    ("settings-here-waiting", |s| {
        show(s, &two_changes(), Some(CardStage::Waiting))
    }),
    ("settings-here-first", |s| {
        show(s, &two_changes(), Some(CardStage::First(None)))
    }),
    ("settings-here-first-key", |s| {
        let step = Step::Key { numbered: true };
        show(s, &two_changes(), Some(CardStage::First(Some(step))))
    }),
    ("settings-here-first-moment", |s| {
        show(
            s,
            &two_changes(),
            Some(CardStage::First(Some(Step::Moment))),
        )
    }),
    ("settings-here-first-request", |s| {
        let step = Step::Request { numbered: true };
        show(s, &two_changes(), Some(CardStage::First(Some(step))))
    }),
    ("settings-here-phone", |s| show(s, &unshown(), None)),
    ("settings-here-long", |s| {
        let mut plan = plan_of(&long());
        let restarts = sample_plan("module_restart")["apply"]["modules"][0].clone();
        for module in ["magic-context", "fusiform"] {
            let mut affected = restarts.clone();
            affected["module_id"] = module.into();
            if module == "fusiform" {
                affected["transition"] = "live".into();
            }
            plan["apply"]["modules"]
                .as_array_mut()
                .expect("the sample's list")
                .push(affected);
        }
        show_plan(s, plan, Some(CardStage::Ready));
    }),
    ("settings-here-restart", |s| {
        show_plan(s, sample_plan("module_restart"), Some(CardStage::Ready))
    }),
    ("settings-here-restart-later", |s| {
        show_plan(
            s,
            sample_plan("module_setting_waits_for_core_restart"),
            Some(CardStage::Ready),
        )
    }),
    ("settings-here-hidden", |s| {
        show_plan(
            s,
            sample_plan("credential_reference"),
            Some(CardStage::Ready),
        )
    }),
    ("settings-here-every-part", |s| {
        show_plan(s, served_plan(EVERY_PART), Some(CardStage::Ready))
    }),
    ("settings-here-file-moved", |s| {
        show_plan(s, served_plan(MOVED), Some(CardStage::Ready))
    }),
    ("settings-here-port", |s| {
        show_plan(s, sample_plan("core_service_port"), Some(CardStage::Ready))
    }),
    ("settings-here-unreadable", |s| {
        show_plan(
            s,
            sample_plan("unreadable_settings_replaced"),
            Some(CardStage::Ready),
        )
    }),
    ("settings-here-long-paths", |s| {
        show_plan(s, long_paths(), Some(CardStage::Ready))
    }),
    ("settings-here-words", |s| {
        show_card(s, worded(BOTH_LISTS), Some(CardStage::Ready))
    }),
    ("settings-here-words-project", |s| {
        show_card(s, worded(PROJECT_SETTING), Some(CardStage::Ready))
    }),
    ("settings-here-words-missing", |s| {
        show_card(s, worded(DIRECTIONS_ONLY), Some(CardStage::Ready))
    }),
    ("settings-here-words-exact", |s| {
        let mut card = worded(PROJECT_SETTING);
        card["fieldDirections"][1]["direction"] = "tightens".into();
        show_card(s, card, Some(CardStage::Ready));
        show_exact(s, 0);
        show_exact(s, 1);
    }),
    ("settings-here-words-long", |s| {
        show_card(s, long_words(), Some(CardStage::Ready))
    }),
    ("settings-here-replaced", |s| replaced(s)),
    ("settings-here-row", |s| {
        let card = card(s, plan_of(&two_changes()), Some(CardStage::Ready));
        crate::approvals_panel::scenes::only(s, vec![card]);
    }),
];

const SAMPLE: &str = include_str!("../../../fixtures/config-plan-local-v1.1/dedup-key.json");

const EVERY_PART: &str =
    include_str!("../../../fixtures/config-plan-files-v1/local-desktop-approve.json");
const MOVED: &str =
    include_str!("../../../fixtures/config-plan-files-v1/file-moved-between-folders.json");

const BOTH_LISTS: &str = include_str!("../../../fixtures/config-plan-texts-v1/both-lists.json");
const PROJECT_SETTING: &str =
    include_str!("../../../fixtures/config-plan-texts-v1/project-setting.json");
const DIRECTIONS_ONLY: &str =
    include_str!("../../../fixtures/config-plan-texts-v1/directions-only.json");

/// The recorded card, asking for the plan of one of Approvals' samples of
/// cards that say their changes in words, in those words.
fn worded(sample: &str) -> Value {
    let sample: Value = serde_json::from_str(sample).expect("the pinned sample reads");
    let theirs = &sample["operator_reads"][0]["reply"]["result"]["records"][0];
    let mut card = served();
    for member in ["configPlan", "fieldTexts", "fieldDirections"] {
        card[member] = theirs[member].clone();
    }
    card
}

/// Words as long as Approvals takes them, everywhere it takes any.
fn long_words() -> Value {
    let mut card = worded(PROJECT_SETTING);
    let long = |words: &str| -> Value {
        format!(
            "{words} {}",
            "and on for as long as a line may be ".repeat(3)
        )
        .chars()
        .take(119)
        .collect::<String>()
        .trim()
        .into()
    };
    for (at, name) in [(0, "Ask before sending"), (1, "Waiting time")] {
        let row = &mut card["fieldTexts"][at];
        row["title"] = long(name);
        row["module_name"] = long("Example Tools");
        row["from"] = long("Thirty minutes");
        row["to"] = "x".repeat(120).into();
    }
    card
}

/// Shows what the settings file holds for the change at `at` of the open
/// card.
fn show_exact(s: &mut App, at: usize) {
    if let Some(crate::dialog::Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
        opened.approval_folds.exact_settings.insert(at);
    }
}

/// The plan of the first card one of Approvals' samples serves.
fn served_plan(sample: &str) -> Value {
    let sample: Value = serde_json::from_str(sample).expect("the pinned sample reads");
    let reply = &sample["operator_reads"][0]["reply"]["result"];
    reply
        .pointer("/records/0/configPlan")
        .unwrap_or(&reply["configPlan"])
        .clone()
}

/// Every part at once, with a folder and names long enough to wrap.
pub(super) fn long_paths() -> Value {
    let mut plan = served_plan(EVERY_PART);
    let folder = format!(
        "/home/example/{}repos/project",
        "a-folder-inside-another/".repeat(12)
    );
    plan["replaces_unreadable_settings"]["path"] = format!("{folder}/settings.jsonc").into();
    for file in 0..3 {
        plan["files"][file]["folder"] = folder.clone().into();
    }
    plan["files"][0]["scope_id"] = "long-project".into();
    plan["files"][1]["file"] = ".cortexkit/yet-another-module.jsonc".into();
    plan["affected_projects"] = json!(["example-project", "long-project"]);
    plan
}

fn change(module: &str, path: &str, old: Value, new: Value) -> Value {
    json!({
        "module_id": module, "path": path, "old": old, "new": new,
        "old_source": "default", "new_source": "user", "apply": "live",
        "project_id": null,
    })
}

fn for_project(mut change: Value, project: &str) -> Value {
    change["project_id"] = project.into();
    change["new_source"] = "project".into();
    change
}

/// One change for the whole computer and one for a single project.
fn two_changes() -> Value {
    json!([
        change("magic-context", "/clock_note", json!("30m"), json!("1h")),
        for_project(
            change("magic-context", "/rerank/top_n", json!(20), json!(10)),
            "example-project"
        ),
    ])
}

/// A change for a project this computer has no name for.
fn unshown() -> Value {
    json!([
        change("magic-context", "/clock_note", json!("30m"), json!("1h")),
        for_project(
            change("magic-context", "/rerank/top_n", json!(20), json!(10)),
            "unlisted-project"
        ),
    ])
}

fn long() -> Value {
    let store = "https://models.example.org/a-store-address-long-enough-to-run-past-the-dialogs-edge-and-on-for-a-second-line";
    let mut removed = for_project(
        change("magic-context", "/clock_note", json!("1h"), Value::Null),
        "long-project",
    );
    removed["old_source"] = "project".into();
    removed["new_source"] = "default".into();
    let mut later = change(
        "magic-context",
        "/embedding/model",
        json!("small-embedding"),
        json!("large-embedding"),
    );
    later["apply"] = "module_restart".into();
    json!([
        change("magic-context", "/rerank/top_n", json!(20), json!(10)),
        removed,
        for_project(later, "example-project"),
        for_project(
            change(
                "fusiform",
                "/catalog/store_url_for_every_model_family_this_computer_reads",
                json!("https://models.cortexkit.io"),
                json!(store)
            ),
            "long-project"
        ),
        change(
            "fusiform",
            "/catalog/sources",
            json!(["https://models.cortexkit.io"]),
            json!([store, "https://models.cortexkit.io"])
        ),
    ])
}

/// The plan of Connected Devices' own sample `name`.
fn sample_plan(name: &str) -> Value {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../fixtures/config-consent-v8.1/cases.json"
    ))
    .expect("the pinned samples read");
    samples["cases"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|case| case["name"] == name)
        .expect("the named sample")["card"]["consent_request_params"]["config_plan"]
        .clone()
}

fn show(s: &mut App, changes: &Value, stage: Option<CardStage>) {
    show_plan(s, plan_of(changes), stage);
}

fn show_plan(s: &mut App, plan: Value, stage: Option<CardStage>) {
    let mut served = served();
    served["configPlan"] = plan;
    show_card(s, served, stage);
}

fn show_card(s: &mut App, served: Value, stage: Option<CardStage>) {
    let card = drawn(s, &served, stage);
    let id = card.id.clone();
    s.data.approvals.apply(Update::All(vec![card]));
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    assert!(open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id
    ));
}

fn returned(s: &mut App) {
    use alfonso_core::settings_card_approval::Accepted;

    s.pick_theme(alfonso_core::appearance::Theme::Light);
    let accepted_at = 1_792_840_080_000;
    let mut record = served();
    record["configPlan"] = plan_of(&two_changes());
    record["createdAtMs"] = (accepted_at - 60_000).into();
    record["expiresAtMs"] = (accepted_at + 240_000).into();
    let first = consent::card(&record).expect("the card that was approved");
    s.data.approval_keys.settings.scene_accepted = Accepted::pictured(&first, accepted_at);
    record["elicitationId"] = "settings-asked-again".into();
    record["createdAtMs"] = (accepted_at + 45_000).into();
    record["configPlan"]["plan_digest"] = format!("sha256:{}", "cd".repeat(32)).into();
    record["configPlan"]["base_revision"] = "104".into();
    show_card(s, record, Some(CardStage::Ready));
}

/// The page right after a newer card took the open one's place: the person had
/// the card with two changes open, and one more came in.
fn replaced(s: &mut App) {
    let change = |path: &str, old: Value, new: Value| change("magic-context", path, old, new);
    let mut changes = vec![
        change("/clock_note", json!("30m"), json!("1h")),
        for_project(
            change("/rerank/top_n", json!(20), json!(10)),
            "example-project",
        ),
    ];
    show(s, &changes.clone().into(), Some(CardStage::Ready));
    s.data.projects.registry = Some(
        serde_json::from_value(json!({
            "workspaces": [],
            "projects": [{"projectId": "example-project", "name": "Garden planner"}],
        }))
        .expect("a project registry"),
    );
    changes.push(change(
        "/embedding/model",
        json!("small-embedding"),
        json!("large-embedding"),
    ));
    let mut old = served();
    let mut new = served();
    let first = old["elicitationId"].clone();
    old["state"] = "withdrawn".into();
    new["elicitationId"] = "the-newer-card".into();
    new["replaces"] = json!([first]);
    new["configPlan"] = plan_of(&changes.into());
    for card in [old, new] {
        let card = consent::card(&card).expect("the sample's card");
        s.data.approvals.apply(Update::Changed(Box::new(card)));
    }
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
}

fn served() -> Value {
    let sample: Value = serde_json::from_str(SAMPLE).expect("the pinned sample reads");
    sample["operator_reads"][0]["reply"]["result"]["records"][0].clone()
}

/// The recorded card's plan, asking for `changes` instead.
fn plan_of(changes: &Value) -> Value {
    let mut plan = served()["configPlan"].clone();
    plan["changes"] = changes.clone();
    plan
}

/// The recorded card asking for `plan`, with what its drawing reads.
fn card(s: &mut App, plan: Value, stage: Option<CardStage>) -> consent::Card {
    let mut served = served();
    served["configPlan"] = plan;
    drawn(s, &served, stage)
}

/// `served` as a card, with what its drawing reads.
fn drawn(s: &mut App, served: &Value, stage: Option<CardStage>) -> consent::Card {
    s.windows.scene_mut().gate.look_only();
    s.data.projects.registry = Some(
        serde_json::from_value(json!({
            "workspaces": [{"workspaceId": "example-workspace", "name": "Example workspace"}],
            "projects": [
                {"projectId": "example-project", "name": "Example project"},
                {"projectId": "garden", "name": "Garden"},
                {"projectId": "long-project",
                 "name": "The release notes and packaging of every orchard and garden service"},
            ],
        }))
        .expect("a project registry"),
    );
    s.data.approval_keys.settings.scene = stage;
    let card = consent::card(served).expect("the sample's card");
    s.model.now = card.created_at + 60_000;
    card
}
