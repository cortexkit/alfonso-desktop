//! A change someone made in a settings file outside the app, over the
//! Settings scenes' list of modules like a real computer's (`fleet.rs`):
//! Magic Context's settings file sets the clock note to an hour and the
//! reranking candidates to ten, and the Model Catalog's sets another store.
//! The change's plan is Subconscious's pinned card sample
//! (`fixtures/config-settings-v1/settings-card-open.json`) with these
//! settings in place of its own.
//!
//! Other scenes show a change that Fonsos made. Who made it, why, and how
//! many changes came in later isn't in Subconscious's replies yet, so these
//! scenes make it up.

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::file_change::{Act, Answer, Author, Origin, Read};
use alfonso_core::wire::settings::file_change::decode_status;
use alfonso_core::wire::settings::{
    Level, Modules, PlanView, decode_modules, decode_plan, decode_schema,
};
use rune::Tx;
use serde_json::{Value, json};

use super::super::sample;
use crate::shown::Shown;
use crate::state::App;

/// Which of the drawn states a scene shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::panes::settings) enum Scene {
    /// The module's page, with its note and the settings the file changed.
    Waiting,
    /// The review over the page.
    Review,
    /// Approve sent, waiting for the computer's own check.
    Checking,
    /// Approve refused because a file changed again after the review.
    Changed,
    /// The review with names, paths and values too long for their room.
    Long,
    /// The review of one Fonso's changes, with its reason.
    Cedars,
    /// The same changes with nobody known to have made them.
    Nobodys,
    /// The same review after one more change came in while it was open.
    CameIn,
    /// The review of two Fonsos' changes, one of them for one project alone.
    Several,
}

const SAMPLE: &[u8] =
    include_bytes!("../../../../fixtures/config-settings-v1/settings-card-open.json");

/// The module the scenes add beside the fleet's: the Model Catalog, whose
/// store applies after it restarts.
const CATALOG: &str = "fusiform";

fn field(module: &str, path: &str, old: Value, new: Value, apply: &str) -> Value {
    json!({
        "apply": apply, "module_id": module, "path": path, "project_id": null,
        "old": {"kind": "value", "value": old}, "new": {"kind": "value", "value": new},
        "old_source": "user", "new_source": "user", "reasons": []
    })
}

pub(super) fn file(module: &str, name: &str) -> Value {
    json!({"affected_projects": [], "layer": "user", "module_id": module,
        "path": format!("/Users/example/.config/cortexkit/{name}"), "workspace_id": null})
}

/// The change's plan, as `config.plan_get` would answer it.
pub(crate) fn plan(long: bool) -> PlanView {
    let store = if long {
        "https://models.example.org/a-store-address-long-enough-to-run-past-the-dialogs-edge-and-on"
    } else {
        "https://models.example.org"
    };
    let catalog_path = if long {
        "/catalog/store_url_for_every_model_family_this_computer_reads"
    } else {
        "/catalog/store_url"
    };
    let fields = json!([
        field(
            "magic-context",
            "/clock_note",
            json!("30m"),
            json!("1h"),
            "live"
        ),
        field(
            "magic-context",
            "/rerank/top_n",
            json!(20),
            json!(10),
            "live"
        ),
        field(
            CATALOG,
            catalog_path,
            json!("https://models.cortexkit.io"),
            json!(store),
            "module_restart"
        ),
    ]);
    let files = json!([
        file("magic-context", "magic-context.jsonc"),
        file(
            CATALOG,
            if long {
                "fusiform-settings-with-a-file-name-much-longer-than-its-heading-has-room-for.jsonc"
            } else {
                "fusiform.jsonc"
            }
        ),
    ]);
    plan_of(fields, files)
}

/// Three settings of two modules, one of which gives a protection up.
/// `more` adds the fourth, which makes it another plan.
pub(crate) fn fonsos_plan(more: bool) -> PlanView {
    let mut fields = vec![
        field(
            "magic-context",
            "/clock_note",
            json!("30m"),
            json!("1h"),
            "live",
        ),
        field(
            "magic-context",
            "/rerank/top_n",
            json!(20),
            json!(10),
            "live",
        ),
        field(
            "aft",
            "/restrict_to_project_root",
            json!(true),
            json!(false),
            "live",
        ),
    ];
    if more {
        fields.push(field(
            "magic-context",
            "/keep_subagents",
            json!(false),
            json!(true),
            "live",
        ));
    }
    let files = json!([
        file("magic-context", "magic-context.jsonc"),
        file("aft", "aft.jsonc"),
    ]);
    let mut view = view_of(json!(fields), files);
    view["field_directions"] = json!([
        {"module_id": "aft", "path": "/restrict_to_project_root", "direction": "loosens"},
        {"module_id": "magic-context", "path": "/clock_note", "direction": "unknown"},
    ]);
    if more {
        view["digest"] = json!(format!("sha256:{}", "d".repeat(64)));
    }
    decoded(view)
}

/// The Fonso that stands for the change's author in these scenes, by its id
/// and with its creature.
fn cedar(s: &mut App) -> Option<String> {
    let agent = s.model.agents.iter_mut().find(|agent| agent.id != MAE)?;
    agent.name = "Cedar".into();
    Some(agent.id.clone())
}

/// Another Fonso of the design sample.
const MAE: &str = "Mae";

const REASON: &str = "The clock notes crowded long chats, and ten candidates are enough for the \
     reranker. I need to edit the shared scripts folder, which is outside this project.";

/// One Fonso's authorship, as Subconscious may tell it one day.
fn by_cedar(s: &mut App, came_in: Option<usize>) -> Origin {
    Origin {
        authors: vec![Author {
            name: "Cedar".into(),
            agent: cedar(s),
            reason: Some(REASON.into()),
            ..Author::default()
        }],
        came_in,
    }
}

/// One Fonso's changes, waiting.
pub(crate) fn install_fonsos_change(s: &mut App) {
    let origin = by_cedar(s, None);
    wait_told(s, fonsos_plan(false), origin);
}

/// Two Fonsos' changes: Mae's is for one project alone.
fn install_several(s: &mut App) {
    let mut fields = json!([
        field(
            "aft",
            "/restrict_to_project_root",
            json!(true),
            json!(false),
            "live"
        ),
        field(
            "magic-context",
            "/clock_note",
            json!("30m"),
            json!("1h"),
            "live"
        ),
        field(
            "magic-context",
            "/rerank/top_n",
            json!(20),
            json!(10),
            "live"
        ),
    ]);
    fields[2]["project_id"] = json!(super::fleet::PROJECT);
    let mut project_file = file("magic-context", "trail-club/magic-context.jsonc");
    project_file["layer"] = json!("project");
    let files = json!([
        file("aft", "aft.jsonc"),
        file("magic-context", "magic-context.jsonc"),
        project_file
    ]);
    let mut view = view_of(fields, files);
    view["field_directions"] = json!([
        {"module_id": "aft", "path": "/restrict_to_project_root", "direction": "loosens"},
    ]);
    let setting = |module: &str, path: &str| (module.to_owned(), path.to_owned());
    let mut origin = by_cedar(s, None);
    origin.authors[0].changed = [
        setting("aft", "/restrict_to_project_root"),
        setting("magic-context", "/clock_note"),
    ]
    .into();
    // Longer than the lines a reason shows at first.
    origin.authors[0].reason = Some([REASON; 3].join(" "));
    origin.authors.push(Author {
        name: MAE.into(),
        agent: Some(MAE.into()),
        reason: None,
        changed: [setting("magic-context", "/rerank/top_n")].into(),
    });
    wait_told(s, decoded(view), origin);
}

/// The pinned change's plan with these changes and files.
fn plan_of(fields: Value, files: Value) -> PlanView {
    decoded(view_of(fields, files))
}

fn view_of(fields: Value, files: Value) -> Value {
    let mut view =
        serde_json::from_slice::<Value>(SAMPLE).expect("the pinned sample reads")["plan_get_view"]
            .clone();
    view["plan"]["changeset"]["fields"] = fields;
    view["settings_file_change"]["files"] = files;
    view
}

fn decoded(view: Value) -> PlanView {
    decode_plan(
        json!({"op": "config.plan_get", "view": view})
            .to_string()
            .as_bytes(),
    )
    .expect("the scene's plan reads")
}

const MODULE: &str = "magic-context";
const PROJECT_PATH: &str = "/home/example/Studio/atlas-web/.cortexkit/magic-context.jsonc";

pub(super) fn project_files(s: &mut App, two: bool) {
    use super::project_rows::{ATLAS, BILLING, listing};
    crate::source::settings_reads::take_registry(&mut s.data, Some(listing()));
    let mut files = vec![json!({"module_id": MODULE, "project_id": ATLAS, "path": PROJECT_PATH})];
    if two {
        files.push(json!({"module_id": "aft", "project_id": BILLING,
            "path": "/home/example/Studio/billing/.cortexkit/aft.jsonc"}));
    }
    let reply = json!({"op": "config.status", "status": {"waiting_project_files": files}});
    let status = decode_status(reply.to_string().as_bytes()).unwrap();
    let waiting = &mut s.data.settings_waiting.waiting;
    waiting.recheck();
    let serial = waiting
        .begin_read()
        .expect("no read is under way in the scene");
    waiting.take_project_files(serial, status.waiting_project_files);
    waiting.read_answered(serial, Read::Nothing);
}

pub(in crate::panes::settings) fn project_waits(s: &mut App, project: bool) {
    use super::project_rows::{ATLAS, project_pair};
    super::fleet::magic_context(s);
    super::fleet::named_today(s);
    project_files(s, false);
    project_pair(s, MODULE, ATLAS);
    s.windows.scene_mut().panes.settings.level = if project {
        Level::Project(ATLAS.into())
    } else {
        Level::User
    };
}

pub(super) fn project_review(s: &mut App) {
    use super::project_rows::{ATLAS, BILLING};
    project_waits(s, true);
    let own = field(MODULE, "/clock_note", json!("30m"), json!("1h"), "live");
    let mut in_project = field(MODULE, "/rerank/top_n", json!(20), json!(10), "live");
    in_project["project_id"] = json!(ATLAS);
    in_project["new_source"] = json!("project");
    let mut view = view_of(
        json!([own, in_project]),
        json!([
            file(MODULE, "magic-context.jsonc"),
            {"module_id": MODULE, "layer": "project", "project_id": ATLAS, "path": PROJECT_PATH}
        ]),
    );
    view["skipped"] = json!([{"module_id": "aft", "project_id": BILLING, "code": "config_unavailable", "path": ""}]);
    let waiting = &mut s.data.settings_waiting.waiting;
    assert!(waiting.open_capture());
    let list = waiting.begin_capture().unwrap();
    waiting.capture_answered(list, Read::Plan(Box::new(decoded(view))));
    s.open_dialog(s.windows.first_id(), crate::dialog::Dialog::SettingsChange);
}

/// The module rows of `fleet.rs`, with Magic Context's row and the Model
/// Catalog's saying a change waits, and
/// the Model Catalog listed with a setting of its own.
fn roster(s: &mut App, long: bool) {
    let Some(Ok(modules)) = s.data.settings.modules.take() else {
        return;
    };
    let mut rows: Vec<Value> = modules
        .modules
        .iter()
        .map(|row| {
            let mut value = json!({
                "module_id": row.module_id, "gated": row.gated, "approved_generation": 0,
                "status": if row.gated { "adopted" } else { "ungated" },
            });
            if let Some(name) = &row.display_name {
                value["display_name"] = json!(name);
            }
            if row.module_id == "magic-context" {
                value["status"] = json!("pending_proposal");
            }
            value
        })
        .collect();
    let name = if long {
        "Model Catalog of Every Provider This Computer Has Ever Reached"
    } else {
        "Model Catalog"
    };
    rows.push(
        json!({"module_id": CATALOG, "display_name": name, "gated": true,
        "approved_generation": 0, "status": "pending_proposal"}),
    );
    let mut list: Modules = decode_modules(
        json!({"stamped": true, "modules": rows})
            .to_string()
            .as_bytes(),
    )
    .expect("the scene's module rows read");
    list.projects = modules.projects;
    s.data.settings.modules = Some(Ok(list));
    let schema = decode_schema(
        json!({"module_id": CATALOG, "schema_digest": "scene", "schema": {
            "type": "object", "x-ck-apply": "module_restart", "properties": {
                "catalog": {"type": "object", "title": "Catalog", "properties": {
                    "store_url": {"type": "string", "title": "Store URL",
                        "default": "https://models.cortexkit.io"}}}}}})
        .to_string()
        .as_bytes(),
    )
    .expect("the scene's catalog schema reads");
    sample::install(s, sample::with_defaults(schema));
}

/// The long change, made by a Fonso with a long name for a long reason.
fn install_long(s: &mut App) {
    let mut origin = by_cedar(s, None);
    let author = &mut origin.authors[0];
    author.name =
        "Cedar of the Very Long Name That Nobody Would Give a Fonso but Somebody Will".into();
    author.reason = Some(format!(
        "{REASON} {}",
        "Uncharacteristicallylongword".repeat(12)
    ));
    wait_told(s, plan(true), origin);
}

/// The change as a read of it would leave it.
pub(crate) fn install_change(s: &mut App, long: bool) {
    wait(s, plan(long));
}

/// A change of `fields` in `files`, as a read of it would leave it.
pub(super) fn install(s: &mut App, fields: Value, files: Value) {
    wait(s, plan_of(fields, files));
}

/// A waiting change whose whole `plan` the caller read from a sample.
pub(super) fn install_plan(s: &mut App, plan: PlanView) {
    wait(s, plan);
}

fn wait(s: &mut App, plan: PlanView) {
    wait_told(s, plan, Origin::default());
}

fn wait_told(s: &mut App, plan: PlanView, origin: Origin) {
    Shown::apply(&mut s.data.settings_waiting, |inbox| {
        inbox.waiting.recheck();
        let serial = inbox.waiting.begin_read().expect("a read is due");
        inbox
            .waiting
            .read_told(serial, Read::Plan(Box::new(plan)), origin)
    });
}

pub(in crate::panes::settings) fn show(s: &mut App, scene: Scene) {
    let long = scene == Scene::Long;
    super::fleet::magic_context(s);
    super::fleet::named_today(s);
    roster(s, long);
    if long {
        s.windows.scene_mut().panes.settings.page = Page::Module(CATALOG.into());
    }
    match scene {
        Scene::Cedars | Scene::CameIn => install_fonsos_change(s),
        Scene::Nobodys => wait(s, fonsos_plan(false)),
        Scene::Several => install_several(s),
        Scene::Long => install_long(s),
        Scene::Waiting | Scene::Review | Scene::Checking | Scene::Changed => {
            install_change(s, false);
        }
    }
    if scene == Scene::Waiting {
        return;
    }
    super::super::file_change::open(s, &mut Tx::default());
    if scene == Scene::CameIn {
        let origin = by_cedar(s, Some(1));
        wait_told(s, fonsos_plan(true), origin);
    }
    let operation = |s: &App| s.data.settings_waiting.waiting.operation(Act::Approve);
    if matches!(scene, Scene::Checking | Scene::Changed)
        && let Some(approve) = operation(s)
    {
        // Only the review's own bookkeeping: a picture sends nothing.
        Shown::apply(&mut s.data.settings_waiting, |inbox| {
            let sent = inbox.waiting.send(Act::Approve, &approve);
            if scene == Scene::Changed
                && let Some(request) = sent
            {
                inbox.waiting.answered(&request, Answer::Changed);
            }
            true
        });
    }
}
