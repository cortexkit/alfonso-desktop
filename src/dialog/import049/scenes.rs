//! Pictures of the import sheet, one for each of the eight states: what the
//! scan found, the chats, a project's page, its workspace menu, the review, the
//! run going, a name already in use, and the end; and one with long words. Five
//! more draw the chats, the project's page, the review, the run and its end
//! when billing-api already has a head, Ada. Drawn from sample data with no
//! link: nothing here sends. The scan's rows have the members of Magic
//! Context's samples in `fixtures/mc-import-v1/`; the runs are made of
//! Prefrontal's recorded rows and stops in `fixtures/import-run-app-v1/`, each
//! given the picture's ids, projects, names and step states.

use alfonso_core::panes::details_dialog::harness::Offered;
use alfonso_core::panes::import049::programs::Installs;
use alfonso_core::panes::import049::setup::Listing as Models;
use alfonso_core::panes::import049::setup::Workspace;
use alfonso_core::panes::import049::{Stage, chats};
use alfonso_core::wire::harness_programs::{self, PI, Program, Programs, State};
use alfonso_core::wire::harness_switch::ModelRef;
use alfonso_core::wire::head_model::Selection;
use alfonso_core::wire::import_run::Run;
use alfonso_core::wire::mc_import::{
    Chat, History, Imported, Listing, Listings, Reason, Scan, Store, StoreState, Subagent,
};
use rune::{TextEdit, Tx};
use serde_json::{Value, json};

use super::opened_mut;
use crate::Scene;
use crate::shown::Shown;
use crate::state::App;

mod counts;
pub(crate) mod places;
pub(crate) mod retry_model;
pub(super) mod walk;

/// Registered in `scene_table.rs`.
pub(crate) const SCENES: &[Scene] = &[
    ("import049-found", found),
    ("import049-resume", resume),
    ("import049-copy-stopped", copy_stopped),
    ("import049-chat-interrupted", chat_interrupted),
    ("import049-count-unknown", count_unknown),
    ("import049-chats", chats_page),
    ("import049-project", project),
    ("import049-project-workspace", project_workspace),
    ("import049-project-models", project_models),
    ("import049-retry-model", retry_model::row),
    ("import049-retry-model-picker", retry_model::picker),
    ("import049-retry-model-chat", retry_model::chat),
    ("import049-review", review),
    ("import049-review-labelled", review_labelled),
    ("import049-review-unlisted", review_unlisted),
    ("import049-project-labelled", project_labelled),
    ("import049-running", running),
    ("import049-link-down", link_down),
    ("import049-link-back", done),
    ("import049-name-conflict", name_conflict),
    ("import049-invalid-name", invalid_name),
    ("import049-invalid-tag", invalid_tag),
    ("import049-persona-catalog", persona_catalog),
    ("import049-done", done),
    ("import049-long", long),
    ("import049-project-avatar-picker", project_avatar_picker),
    ("import049-head-chats", head_chats),
    ("import049-head-project", head_project),
    ("import049-head-review", head_review),
    ("import049-head-running", head_running),
    ("import049-head-done", head_done),
    ("import049-program-install", program_install),
    ("import049-program-broken", program_broken),
    ("import049-program-kept-out", program_kept_out),
    ("import049-program-chats", program_chats),
    ("import049-program-none-left", program_none_left),
    ("import049-program-installing", program_installing),
    ("import049-program-failed", program_failed),
    ("import049-program-installed", program_installed),
    ("import049-memories-found", memories_found),
    ("import049-memories-chats", memories_chats),
    ("import049-memories-project", memories_project),
    ("import049-memories-review", memories_review),
    ("import049-memories-running", memories_running),
    ("import049-memories-done", memories_done),
    ("import049-memories-stopped", memories_stopped),
    ("import049-memories-only-chats", memories_only_chats),
    ("import049-memories-only-review", memories_only_review),
    ("import049-memories-only-done", memories_only_done),
    ("import049-counts-chats", counts::chats),
    ("import049-counts-reading", counts::reading),
    ("import049-counts-no-chats", counts::no_chats),
    ("import049-counts-gone", counts::gone),
    ("import049-counts-missing", counts::missing),
    ("import049-counts-review", counts::review),
    ("import049-counts-long", counts::long),
    ("import049-places-gone", places::gone),
    ("import049-places-chosen", places::chosen),
    ("import049-places-menu", places::menu),
    ("import049-places-clear", places::clear),
    ("import049-places-unplugged", places::unplugged),
    ("import049-places-worktree", places::worktree),
    ("import049-places-worktree-own", places::worktree_own),
    ("import049-places-no-chat", places::no_chat),
    ("import049-places-later", places::later),
    ("import049-places-project", places::project),
    ("import049-places-review", places::review),
    ("import049-places-long", places::long),
    ("import049-calm", places::calm),
    ("import049-calm-found", places::calm_found),
    ("import049-calm-drive", places::unplugged),
    ("import049-calm-one-program", places::gone),
    ("import049-calm-no-missing", places::calm_no_missing),
    ("import049-calm-narrow", places::long),
    ("import049-calm-dark", places::calm_dark),
    ("import049-walk-missing", walk::missing),
    ("import049-walk-installing", walk::installing),
    ("import049-walk-no-model", walk::no_model),
    ("import049-found-no-model", walk::found_no_model),
    ("import049-walk-keys-withheld", walk::keys_withheld),
    ("import049-walk-unread", walk::unread),
    ("import049-walk-workspace", walk::workspace),
    ("import049-walk-review", walk::review),
    ("import049-walk-declined", walk::declined),
    ("import049-cannot-ask", walk::cannot_ask),
    ("import049-walk-long", walk::long),
    ("import049-walk-starting", walk::starting),
    ("import049-walk-gone", walk::gone),
    ("import049-walk-gone-review", walk::gone_review),
    ("import049-walk-moved", walk::moved),
];

/// How the programs stand on this computer, from samples written by hand
/// (`fixtures/harness-install-made-up`): OpenCode 2 can be installed in all
/// but the one that doesn't offer it, and Pi never can.
macro_rules! opencode {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/harness-install-made-up/status-opencode-",
            $name,
            ".reply.json"
        ))
    };
}
pub(super) const OPENCODE_MISSING: &[u8] = opencode!("missing");
pub(super) const OPENCODE_NOT_OFFERED: &[u8] = opencode!("not-offered");
pub(super) const OPENCODE_BROKEN: &[u8] = opencode!("broken");
pub(super) const OPENCODE_INSTALLING: &[u8] = opencode!("installing");
pub(super) const OPENCODE_FAILED: &[u8] = opencode!("failed");
pub(super) const OPENCODE_READY: &[u8] = opencode!("ready");

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;

fn home() -> String {
    dirs::home_dir()
        .and_then(|path| path.into_os_string().into_string().ok())
        .unwrap_or_else(|| "/home/ada".into())
}

pub(super) fn folder(name: &str) -> String {
    format!("{}/Work/{name}", home())
}

fn chat(
    now: i64,
    harness: &str,
    title: &str,
    project: &str,
    ago: i64,
    messages: u64,
    summaries: Option<u64>,
) -> Chat {
    Chat {
        harness: harness.into(),
        session: format!("ses-{}", title.to_lowercase().replace(' ', "-")),
        title: title.into(),
        folder: folder(project),
        created_ms: now - 40 * DAY,
        updated_ms: now - ago,
        messages,
        subagent: Subagent::No,
        history: summaries.map(|summaries| History {
            summaries,
            highest_tag: summaries * 40,
        }),
        importable: true,
        reason: None,
        code: None,
        imported: None,
        writer_version: None,
        old_projects: Vec::new(),
    }
}

/// The picture's chats: billing-api, already a project, and field-notes,
/// a folder that is none yet.
fn scan(now: i64, imported_by: Option<String>) -> Scan {
    let mut ledger = chat(
        now,
        "opencode2",
        "Ledger migration, first try",
        "billing-api",
        26 * DAY,
        500,
        None,
    );
    ledger.importable = false;
    ledger.reason = Some(Reason::Unsupported);
    ledger.code = Some("unproven_version".into());
    let mut subagent = chat(
        now,
        "pi",
        "Search the notes",
        "field-notes",
        6 * DAY,
        95,
        None,
    );
    subagent.subagent = Subagent::Maybe;
    let mut photo = chat(
        now,
        "pi",
        "Photo import",
        "field-notes",
        6 * DAY + HOUR,
        120,
        None,
    );
    photo.importable = false;
    photo.reason = Some(Reason::Imported);
    photo.imported = Some(Imported {
        agent_id: imported_by.unwrap_or_else(|| "agent-gone".into()),
        session_ref: "session:imported/pi".into(),
        at_ms: now - 6 * DAY,
    });
    Scan {
        store: Store {
            state: StoreState::Plugin,
            schema: Some(105),
        },
        listings: Listings {
            thalamus: Listing::Ok,
            model_runner: Listing::Unavailable,
            harnesses: Default::default(),
        },
        opencode1_chats: Some(3),
        chats: vec![
            chat(
                now,
                "opencode2",
                "Billing API: invoices and retries",
                "billing-api",
                2 * HOUR,
                2140,
                Some(6),
            ),
            chat(
                now,
                "opencode2",
                "Stripe webhooks rewrite",
                "billing-api",
                DAY,
                860,
                Some(2),
            ),
            chat(
                now,
                "pi",
                "Load test for the ledger",
                "billing-api",
                3 * DAY,
                310,
                None,
            ),
            ledger,
            chat(
                now,
                "opencode2",
                "Field notes app",
                "field-notes",
                5 * HOUR,
                4380,
                Some(11),
            ),
            chat(
                now,
                "pi",
                "Sync conflicts",
                "field-notes",
                5 * DAY,
                640,
                Some(1),
            ),
            subagent,
            photo,
        ],
    }
}

/// The registry the pictures show: billing-api in Acme, and Acme's and
/// Personal's other projects.
pub(super) fn registry() -> Value {
    let mut projects = vec![json!({
        "projectId": "pj-billing-api", "name": "billing-api", "workspaceId": "wk-acme",
        "roots": [folder("billing-api")]
    })];
    for (at, (name, space)) in [
        ("invoices-web", "wk-acme"),
        ("ledger-core", "wk-acme"),
        ("ops-runbooks", "wk-acme"),
        ("garden-planner", "wk-personal"),
        ("recipes", "wk-personal"),
    ]
    .into_iter()
    .enumerate()
    {
        projects.push(json!({
            "projectId": format!("pj-{at}-{name}"), "name": name, "workspaceId": space,
            "roots": [folder(name)]
        }));
    }
    json!({
        "workspaces": [
            {"workspaceId": "wk-acme", "name": "Acme"},
            {"workspaceId": "wk-personal", "name": "Personal"}
        ],
        "projects": projects
    })
}

fn offered(provider: &str, model: &str) -> Offered {
    Offered {
        model: ModelRef {
            provider: provider.into(),
            model: model.into(),
        },
        billing: alfonso_core::wire::head_model::Billing::Unknown,
    }
}

/// The Projects place with the sheet open over it at `stage`, drawn for a
/// picture: its window sends nothing.
fn open(s: &mut App, stage: Stage, run: Option<Value>) {
    prepare(s, stage, run);
    s.windows.scene_mut().gate.look_only();
}

/// The Projects place with the sheet open over it at `stage`, its picks
/// and names as the pictures have them.
pub(super) fn prepare(s: &mut App, stage: Stage, run: Option<Value>) {
    crate::panes::projects::scene(s, "");
    s.data.projects.registry =
        Some(serde_json::from_value(registry()).expect("the scene's registry"));
    let now = s.fleet_model().now;
    // A chat imported before names the Alfonso continuing it: one of the
    // sample fleet's, the first by id so the picture comes out the same.
    let mut fleet: Vec<_> = s.data.fleet.agents.keys().cloned().collect();
    fleet.sort();
    let models = [
        ("opencode2", offered("anthropic", "claude-opus-4-7")),
        ("pi", offered("openai", "gpt-6.2")),
    ]
    .into_iter()
    .map(|(harness, one)| (harness.to_owned(), Models::plain(&[one])))
    .collect();
    let run: Option<Run> = run.map(|run| serde_json::from_value(run).expect("a scene's run"));
    Shown::quiet(&mut s.data.import049).seed(
        scan(now, fleet.first().cloned()),
        models,
        run.clone(),
    );
    super::open(s, &mut Tx::default());
    let window = s.windows.first_id();
    let scan = s
        .data
        .import049
        .scan
        .clone()
        .and_then(Result::ok)
        .expect("the seeded scan");
    let known = super::known(s);
    let groups = chats::groups(&scan, &known);
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    opened.picks.seed(&scan);
    let mut kinds = 0u8;
    opened.setup.follow(&groups, &opened.picks, || {
        kinds += 1;
        super::art::random(Some(kinds.wrapping_mul(37))).expect("an avatar")
    });
    let names = [
        ["Ledger", "Hook", "Load"].as_slice(),
        ["", "Sync"].as_slice(),
    ];
    for (project, names) in opened.setup.projects.iter_mut().zip(names) {
        for (one, name) in project.alfonsos.iter_mut().zip(names) {
            one.name = (*name).into();
            opened.names.insert(one.chat.clone(), TextEdit::new(*name));
        }
    }
    opened.stage = stage;
    if let Some(run) = &run {
        opened.run = Some(run.import_id.clone());
        opened.projects = [
            ("pj-billing-api".to_owned(), "billing-api".to_owned()),
            ("pj-field-notes".to_owned(), "field-notes".to_owned()),
        ]
        .into();
        opened.avatars = opened
            .setup
            .projects
            .iter()
            .flat_map(|project| &project.alfonsos)
            .map(|one| (one.chat.clone(), one.avatar.clone()))
            .collect();
    }
    let wanted = super::wanted_art(opened);
    opened.art.draw_now(wanted, 2.);
}

/// Names the field-notes head, as the review and the run have it, and
/// puts that project in Personal.
pub(super) fn named(s: &mut App) {
    let window = s.windows.first_id();
    if let Some(opened) = opened_mut(s, window)
        && let Some(project) = opened.setup.projects.get_mut(1)
    {
        project.workspace = Workspace::Existing("wk-personal".into());
        if let Some(head) = project.alfonsos.first_mut() {
            head.name = "Notes".into();
            opened
                .names
                .insert(head.chat.clone(), TextEdit::new("Notes"));
        }
    }
}

/// How the reply `body` says the programs stand, with Pi on this computer.
pub(super) fn beside_pi(body: &[u8]) -> Vec<Program> {
    let mut rows = harness_programs::status(body).expect("the sample reply reads");
    for row in rows.iter_mut().filter(|row| row.harness == PI) {
        row.state = State::Ready;
    }
    rows
}

/// The sheet at `stage` while the programs stand as `rows` say.
fn with_programs(s: &mut App, stage: Stage, rows: Vec<Program>) {
    open(s, stage, None);
    named(s);
    s.data.harness_programs.programs = Programs::shown(rows);
    super::programs::settle(s, s.windows.first_id());
}

fn program_install(s: &mut App) {
    with_programs(s, Stage::Review, beside_pi(OPENCODE_MISSING));
}

fn program_broken(s: &mut App) {
    with_programs(s, Stage::Review, beside_pi(OPENCODE_BROKEN));
}

/// OpenCode 2 was found missing only on Review, and CortexKit can't install
/// it: its chats left, and Pi's can still come.
fn program_kept_out(s: &mut App) {
    with_programs(s, Stage::Review, beside_pi(OPENCODE_NOT_OFFERED));
}

fn program_chats(s: &mut App) {
    with_programs(s, Stage::Chats, beside_pi(OPENCODE_NOT_OFFERED));
}

/// Neither OpenCode 2 nor Pi is there, so no chat can come.
fn program_none_left(s: &mut App) {
    let rows = harness_programs::status(OPENCODE_NOT_OFFERED).expect("the sample reply reads");
    with_programs(s, Stage::Chats, rows);
}

/// The run page after a press on Import that installs OpenCode 2 first,
/// which now stands as the reply `body` says.
fn preparing(s: &mut App, body: &[u8]) {
    program_install(s);
    let window = s.windows.first_id();
    let sheet = super::opened(s, window).expect("the sheet");
    let programs = &s.data.harness_programs.programs;
    let mut installs =
        Installs::for_import(&sheet.setup, programs, &sheet.missing).expect("a program to install");
    let launch = super::reviewed(s, sheet).expect("a review to send");
    installs.next(programs);
    s.data.harness_programs.programs = Programs::shown(beside_pi(body));
    installs.next(&s.data.harness_programs.programs);
    let sheet = opened_mut(s, window).expect("the sheet");
    sheet.stage = Stage::Import;
    sheet.preparing = Some(super::programs::Preparing { launch, installs });
}

fn program_installing(s: &mut App) {
    preparing(s, OPENCODE_INSTALLING);
}

fn program_failed(s: &mut App) {
    preparing(s, OPENCODE_FAILED);
}

/// The run going after OpenCode 2 was installed for it.
fn program_installed(s: &mut App) {
    running(s);
    let window = s.windows.first_id();
    if let Some(opened) = opened_mut(s, window) {
        opened.installed = vec![harness_programs::OPENCODE];
    }
}

/// Pi's chats can come and OpenCode's can't. billing-api has one of each, so
/// its Pi chat is picked; field-notes has only OpenCode's; the recipes have a
/// Pi chat that isn't picked.
pub(super) fn mixed_chats(now: i64) -> Vec<Chat> {
    let one = |harness, title, project, ago, messages| {
        chat(now, harness, title, project, ago, messages, Some(2))
    };
    vec![
        one(
            "opencode2",
            "Billing API: invoices and retries",
            "billing-api",
            2 * HOUR,
            2140,
        ),
        one(
            "pi",
            "Load test for the ledger",
            "billing-api",
            3 * DAY,
            310,
        ),
        one(
            "opencode2",
            "Field notes app",
            "field-notes",
            5 * HOUR,
            4380,
        ),
        one("opencode2", "Sync conflicts", "field-notes", 5 * DAY, 640),
        one("pi", "Weekly menu", "recipes", 4 * DAY, 95),
    ]
}

/// The sheet at `stage` where a project can come with its memories and notes
/// alone, with `chats` in the scan and OpenCode's kept out.
pub(super) fn with_memories(s: &mut App, stage: Stage, chats: Vec<Chat>, run: Option<Value>) {
    prepare(s, stage, run);
    s.data.harness_programs.programs = Programs::shown(beside_pi(OPENCODE_NOT_OFFERED));
    let held = Shown::quiet(&mut s.data.import049);
    held.memories_alone = true;
    if let Some(Ok(scan)) = &mut held.scan {
        scan.chats = chats;
    }
    let window = s.windows.first_id();
    let sheet = opened_mut(s, window).expect("the sheet");
    sheet.picks = Default::default();
    sheet.setup = Default::default();
    let menu = chat_ref("pi", "Weekly menu");
    let sheet = super::opened(s, window).expect("the sheet");
    let scan = super::programs::scan(s, sheet)
        .expect("a scan")
        .into_owned();
    let mut picks = chats::Picks::default();
    picks.seed(&scan);
    picks.toggle(&menu, &scan);
    let known = super::known(s);
    let groups = super::groups(s, sheet, &scan, &known);
    let mut setup = alfonso_core::panes::import049::setup::Setup::default();
    let mut kinds = 0u8;
    setup.follow(&groups, &picks, || {
        kinds += 1;
        super::art::random(Some(kinds.wrapping_mul(37))).expect("an avatar")
    });
    for project in &mut setup.projects {
        if project.workspace == Workspace::Unpicked {
            project.workspace = Workspace::Existing("wk-personal".into());
        }
        for one in &mut project.alfonsos {
            one.name = "Load".into();
        }
    }
    let sheet = opened_mut(s, window).expect("the sheet");
    for one in setup.projects.iter().flat_map(|project| &project.alfonsos) {
        sheet
            .names
            .insert(one.chat.clone(), TextEdit::new(one.name.clone()));
        sheet.avatars.insert(one.chat.clone(), one.avatar.clone());
    }
    sheet.picks = picks;
    sheet.setup = setup;
    let wanted = super::wanted_art(sheet);
    sheet.art.draw_now(wanted, 2.);
}

fn chat_ref(harness: &str, title: &str) -> alfonso_core::panes::import049::ChatRef {
    alfonso_core::panes::import049::ChatRef {
        harness: harness.into(),
        session: session(title),
    }
}

/// The same for a picture, which sends nothing.
fn memories(s: &mut App, stage: Stage, run: Option<Value>) {
    let now = s.fleet_model().now;
    with_memories(s, stage, mixed_chats(now), run);
    s.windows.scene_mut().gate.look_only();
}

/// Only OpenCode's chats, in two projects.
pub(super) fn opencode_only(s: &App) -> Vec<Chat> {
    let mut chats = mixed_chats(s.fleet_model().now);
    chats.retain(|chat| chat.harness == "opencode2");
    chats
}

fn memories_only(s: &mut App, stage: Stage, run: Option<Value>) {
    let chats = opencode_only(s);
    with_memories(s, stage, chats, run);
    s.windows.scene_mut().gate.look_only();
}

fn memories_found(s: &mut App) {
    memories(s, Stage::Found, None);
}

fn memories_chats(s: &mut App) {
    memories(s, Stage::Chats, None);
}

fn memories_project(s: &mut App) {
    memories(s, Stage::Project(1), None);
}

fn memories_review(s: &mut App) {
    memories(s, Stage::Review, None);
}

/// `row` as Prefrontal ends it, with how much the picture's project holds.
fn brought(mut row: Value, memories: u64, notes: u64) -> Value {
    row["brought"] = json!({"memories": memories, "notes": notes});
    row
}

/// The run of billing-api with its Pi chat, and of field-notes without one.
fn memories_run(state: &str, load: [&str; 8], notes: Value) -> Value {
    let done = if load == [D; 8] { D } else { R };
    let mut row = row(
        "r-load",
        "pj-billing-api",
        "head",
        "Load",
        "pi",
        "Load test for the ledger",
        done,
        load,
    );
    row["agentId"] = json!("agent-load");
    run_of(
        state,
        vec![
            brought(knowledge("r-kb", "pj-billing-api", D), 812, 14),
            row,
            notes,
        ],
    )
}

fn memories_running(s: &mut App) {
    let run = memories_run(
        "running",
        [D, D, D, R, P, P, P, P],
        knowledge("r-kf", "pj-field-notes", R),
    );
    memories(s, Stage::Import, Some(run));
}

fn memories_done(s: &mut App) {
    let notes = brought(knowledge("r-kf", "pj-field-notes", D), 1204, 1);
    memories(s, Stage::Import, Some(memories_run("done", [D; 8], notes)));
}

/// field-notes stopped as the recorded project without a chat did.
fn memories_stopped(s: &mut App) {
    let mut notes = knowledge("r-kf", "pj-field-notes", F);
    notes["stopped"] = recorded_run(STATUS_KNOWLEDGE_STOPPED)["rows"][0]["stopped"].clone();
    memories(
        s,
        Stage::Import,
        Some(memories_run("stopped", [D; 8], notes)),
    );
}

fn memories_only_chats(s: &mut App) {
    memories_only(s, Stage::Chats, None);
}

fn memories_only_review(s: &mut App) {
    memories_only(s, Stage::Review, None);
}

/// One project held nothing, and of the other the version doesn't say.
fn memories_only_done(s: &mut App) {
    let run = run_of(
        "done",
        vec![
            brought(knowledge("r-kb", "pj-billing-api", D), 0, 0),
            knowledge("r-kf", "pj-field-notes", D),
        ],
    );
    memories_only(s, Stage::Import, Some(run));
}

fn found(s: &mut App) {
    open(s, Stage::Found, None);
}

/// Copying undo history failed after the chat gained its new owner. A
/// retry must keep that agent ID instead of starting another import.
fn stopped_at_copy() -> Value {
    let mut chat = row(
        "r-ledger",
        "pj-billing-api",
        "head",
        "Ledger",
        "opencode2",
        "Billing API: invoices and retries",
        F,
        [D, D, D, D, F, P, P, P],
    );
    chat["agentId"] = json!("agent-ledger");
    chat["stopped"] = recorded_stop(STATUS_HISTORY_COPY_STOPPED);
    run_of(
        "stopped",
        vec![knowledge("r-kb", "pj-billing-api", D), chat],
    )
}

fn resume(s: &mut App) {
    found(s);
    Shown::quiet(&mut s.data.import049).runs =
        Some(vec![serde_json::from_value(stopped_at_copy()).unwrap()]);
}

fn copy_stopped(s: &mut App) {
    open(s, Stage::Import, Some(stopped_at_copy()));
}

fn chat_interrupted(s: &mut App) {
    let mut chat = row(
        "r-ledger",
        "pj-billing-api",
        "head",
        "Ledger",
        "pi",
        "Billing API: invoices and retries",
        F,
        [F, P, P, P, P, P, P, P],
    );
    chat["stopped"] = json!({
        "code": "claim_unavailable",
        "message": "This chat’s import stopped (claim_unavailable).",
        "retryable": true,
    });
    open(
        s,
        Stage::Import,
        Some(run_of(
            "stopped",
            vec![knowledge("r-kb", "pj-billing-api", D), chat],
        )),
    );
    named(s);
}

fn count_unknown(s: &mut App) {
    found(s);
    let scan = Shown::quiet(&mut s.data.import049)
        .scan
        .as_mut()
        .expect("sample scan")
        .as_mut()
        .expect("scan answered");
    scan.opencode1_chats = None;
}

fn chats_page(s: &mut App) {
    open(s, Stage::Chats, None);
}

fn project(s: &mut App) {
    open(s, Stage::Project(0), None);
}

/// The first project's page with the creature picker open under its first
/// Alfonso's card.
fn project_avatar_picker(s: &mut App) {
    open(s, Stage::Project(0), None);
    super::avatar::scene(s);
}

fn project_workspace(s: &mut App) {
    open(s, Stage::Project(1), None);
    super::draw::open_workspaces(s, 1, &mut Tx::default());
}

/// "Choose a model" open from the first card of the first project's page.
fn project_models(s: &mut App) {
    open(s, Stage::Project(0), None);
    let list = crate::dialog::agent_scenes::sample_choices();
    s.data
        .import049
        .models
        .insert("opencode2".into(), Models::read(list, false));
    let window = s.windows.first_id();
    if let Some(chat) = opened_mut(s, window).and_then(|opened| {
        let card = opened.setup.projects.first()?.alfonsos.first()?;
        Some(card.chat.clone())
    }) {
        super::draw::open_models(s, chat, 0, &mut Tx::default());
    }
}

fn review(s: &mut App) {
    open(s, Stage::Review, None);
    named(s);
}

/// The review while the list of projects can't be read: Import is off, and
/// the foot says why.
fn review_unlisted(s: &mut App) {
    review(s);
    unlist(s);
    // Without the list there is no workspace to pick either, only a new one.
    let window = s.windows.first_id();
    if let Some(sheet) = opened_mut(s, window) {
        for at in 0..sheet.setup.projects.len() {
            let page = &sheet.setup.projects[at];
            if matches!(page.workspace, Workspace::Existing(_)) {
                let key = page.key.clone();
                sheet.setup.make_workspace(at);
                sheet.setup.name_workspace(&key, "Personal".into());
            }
        }
    }
}

/// Sets the project pages up without the list of projects, as Next on the
/// chats' page does while it can't be read, with a new workspace on the page
/// of billing-api, which then stands as a folder like any other.
pub(super) fn unlist(s: &mut App) {
    s.data.projects.registry = None;
    s.data.projects.failed = true;
    let window = s.windows.first_id();
    super::fill(s, window);
    if let Some(sheet) = opened_mut(s, window) {
        let pages = &sheet.setup.projects;
        let at = pages
            .iter()
            .position(|page| page.workspace == Workspace::Unpicked)
            .expect("the page of billing-api");
        let page = pages[at].key.clone();
        sheet.setup.make_workspace(at);
        sheet.setup.name_workspace(&page, "Acme".into());
    }
}

/// Routing's lists for pictures of how a model's provider and billing show:
/// OpenCode 2 offers GPT-6 Luna through OpenAI on the plan and through
/// OpenAI Platform by the token, and Pi offers Claude Opus 5.5 the same two
/// ways. Hook and Load take the ones billed by the token.
fn labelled(s: &mut App) {
    use crate::dialog::agent_scenes::billed_choices;
    let list = |models: &[(&str, &str, &str)]| Models::read(billed_choices(models), false);
    Shown::quiet(&mut s.data.import049).models = [
        (
            "opencode2".to_owned(),
            list(&[
                ("openai", "gpt-6-luna", "subscription"),
                ("openai-platform", "gpt-6-luna", "per_token"),
            ]),
        ),
        (
            "pi".to_owned(),
            list(&[
                ("anthropic", "claude-opus-5-5", "subscription"),
                ("anthropic-platform", "claude-opus-5-5", "per_token"),
            ]),
        ),
    ]
    .into();
    let window = s.windows.first_id();
    let Some(opened) = opened_mut(s, window) else {
        return;
    };
    let paid = [
        ("Hook", "openai-platform", "gpt-6-luna"),
        ("Load", "anthropic-platform", "claude-opus-5-5"),
    ];
    for one in opened
        .setup
        .projects
        .iter_mut()
        .flat_map(|project| &mut project.alfonsos)
    {
        if let Some((_, provider, model)) = paid.iter().find(|(name, ..)| *name == one.name) {
            one.model = Some(Selection::plain(provider, model));
        }
    }
}

fn review_labelled(s: &mut App) {
    review(s);
    labelled(s);
}

fn project_labelled(s: &mut App) {
    project(s);
    labelled(s);
}

// The sample windows depict an older run, where Create preceded Check.
const LEGACY_STEPS: [&str; 8] = [
    "create",
    "scope",
    "check",
    "install",
    "code_history",
    "history",
    "first_view",
    "adopt",
];

fn steps(states: [&str; 8]) -> Value {
    json!(
        LEGACY_STEPS
            .iter()
            .zip(states)
            .map(|(name, state)| json!({"name": name, "state": state}))
            .collect::<Vec<_>>()
    )
}

fn session(title: &str) -> String {
    format!("ses-{}", title.to_lowercase().replace(' ', "-"))
}

/// Prefrontal's recorded reply to `import.status` while a run goes, whose
/// run and rows the scenes' runs are made from.
const STATUS_RUNNING: &str =
    include_str!("../../../fixtures/import-run-app-v1/status-running.json");
/// Its recorded runs that stopped: a chat another Alfonso already continues,
/// a name already in use, and a workspace that couldn't be found.
const STATUS_STOPPED: &str =
    include_str!("../../../fixtures/import-run-app-v1/status-stopped.json");
const STATUS_NAME_CONFLICT: &str =
    include_str!("../../../fixtures/import-run-app-v1/status-name-conflict.json");
const STATUS_INVALID_NAME: &str =
    include_str!("../../../fixtures/import-run-app-v1/status-invalid-name.json");
const STATUS_INVALID_TAG: &str =
    include_str!("../../../fixtures/import-run-app-v1/status-invalid-tag.json");
const STATUS_UNRESOLVED_WORKSPACE: &str =
    include_str!("../../../fixtures/import-run-app-v1/status-unresolved-workspace.json");

/// The recorded run whose chat stopped while its undo history was copied, for
/// which Prefrontal gives a sentence of its own.
const STATUS_HISTORY_COPY_STOPPED: &str =
    include_str!("../../../fixtures/import-run-app-v1/status-code-history-stopped.json");

/// The recorded run whose chat needs a persona from a publisher that this
/// computer doesn't trust.
const STATUS_PERSONA_UNTRUSTED: &str =
    include_str!("../../../fixtures/import-run-app-v1/status-persona-needs-the-person.json");

/// The recorded run of a project without a chat, stopped for good.
const STATUS_KNOWLEDGE_STOPPED: &str =
    include_str!("../../../fixtures/import-run-app-v1/status-knowledge-only-stopped.json");

/// The run a recorded `import.status` reply holds.
fn recorded_run(sample: &str) -> Value {
    let sample: Value = serde_json::from_str(sample).expect("a recorded sample");
    sample["replies"][0]["import"].clone()
}

/// The stop of the recorded row that stopped in `sample`.
fn recorded_stop(sample: &str) -> Value {
    let stop = recorded_run(sample)["rows"][1]["stopped"].clone();
    assert!(stop.is_object(), "the recorded row stopped");
    stop
}

/// The id of the recorded run, which the scenes' runs keep.
#[cfg(test)]
pub(super) fn recorded_import() -> String {
    recorded_run(STATUS_RUNNING)["importId"]
        .as_str()
        .expect("a recorded import id")
        .to_owned()
}

/// A chat row: the recorded one, with the picture's id, project, name,
/// chat and step states.
#[allow(clippy::too_many_arguments)]
fn row(
    id: &str,
    project: &str,
    role: &str,
    name: &str,
    harness: &str,
    title: &str,
    state: &str,
    states: [&str; 8],
) -> Value {
    let mut row = recorded_run(STATUS_RUNNING)["rows"][1].clone();
    let step = LEGACY_STEPS
        .iter()
        .zip(states)
        .find(|(_, state)| *state != D)
        .map_or("adopt", |(step, _)| *step);
    for (member, value) in [
        ("rowId", json!(id)),
        ("projectId", json!(project)),
        ("role", json!(role)),
        ("name", json!(name)),
        ("tag", json!(name.to_uppercase())),
        (
            "chat",
            json!({"harness": harness, "session": session(title)}),
        ),
        (
            "agentId",
            json!((state == D).then(|| format!("agent-{id}"))),
        ),
        ("state", json!(state)),
        ("waitingOn", Value::Null),
        ("step", json!(step)),
        ("steps", steps(states)),
    ] {
        row[member] = value;
    }
    row
}

/// A project's knowledge row: the recorded one, with the picture's id,
/// project and state.
fn knowledge(id: &str, project: &str, state: &str) -> Value {
    let mut row = recorded_run(STATUS_RUNNING)["rows"][0].clone();
    row["rowId"] = json!(id);
    row["projectId"] = json!(project);
    row["state"] = json!(state);
    row["steps"][0]["state"] = json!(state);
    row
}

/// The recorded run with the picture's state and rows.
fn run_of(state: &str, rows: Vec<Value>) -> Value {
    let mut run = recorded_run(STATUS_RUNNING);
    run["state"] = json!(state);
    run["rows"] = json!(rows);
    run
}

const P: &str = "pending";
const D: &str = "done";
const R: &str = "running";
const F: &str = "failed";

/// The run going, with Hook stopped as the recorded row another Alfonso already
/// continues did.
fn running(s: &mut App) {
    let mut hook = row(
        "r-hook",
        "pj-billing-api",
        "hire",
        "Hook",
        "opencode2",
        "Stripe webhooks rewrite",
        F,
        [D, D, F, P, P, P, P, P],
    );
    hook["stopped"] = recorded_stop(STATUS_STOPPED);
    let mut notes = row(
        "r-notes",
        "pj-field-notes",
        "head",
        "Notes",
        "opencode2",
        "Field notes app",
        "waiting",
        [P; 8],
    );
    notes["waitingOn"] = json!("r-kf");
    let mut sync = row(
        "r-sync",
        "pj-field-notes",
        "hire",
        "Sync",
        "pi",
        "Sync conflicts",
        "waiting",
        [P; 8],
    );
    sync["waitingOn"] = json!("r-notes");
    let run = run_of(
        "running",
        vec![
            knowledge("r-kb", "pj-billing-api", D),
            row(
                "r-ledger",
                "pj-billing-api",
                "head",
                "Ledger",
                "opencode2",
                "Billing API: invoices and retries",
                R,
                [D, D, D, D, D, R, P, P],
            ),
            hook,
            row(
                "r-load",
                "pj-billing-api",
                "hire",
                "Load",
                "pi",
                "Load test for the ledger",
                R,
                [D, D, D, R, P, P, P, P],
            ),
            knowledge("r-kf", "pj-field-notes", R),
            notes,
            sync,
        ],
    );
    open(s, Stage::Import, Some(run));
    named(s);
}

fn link_down(s: &mut App) {
    running(s);
    Shown::apply(&mut s.data.import049, |held| {
        held.disconnected = true;
        true
    });
}

/// A row stopped at `create` as the recorded row whose name was taken.
fn name_conflict_value() -> Value {
    let mut hook = row(
        "r-hook",
        "pj-billing-api",
        "hire",
        "Hook",
        "opencode2",
        "Stripe webhooks rewrite",
        F,
        [F, P, P, P, P, P, P, P],
    );
    hook["stopped"] = recorded_stop(STATUS_NAME_CONFLICT);
    run_of(
        "running",
        vec![
            knowledge("r-kb", "pj-billing-api", D),
            row(
                "r-ledger",
                "pj-billing-api",
                "head",
                "Ledger",
                "opencode2",
                "Billing API: invoices and retries",
                D,
                [D; 8],
            ),
            hook,
            row(
                "r-load",
                "pj-billing-api",
                "hire",
                "Load",
                "pi",
                "Load test for the ledger",
                D,
                [D; 8],
            ),
        ],
    )
}

fn name_conflict(s: &mut App) {
    open(s, Stage::Import, Some(name_conflict_value()));
    named(s);
    let window = s.windows.first_id();
    if let Some(opened) = opened_mut(s, window) {
        opened
            .renames
            .insert("r-hook".into(), TextEdit::new("Hookline"));
    }
}

/// Use the recorded rejected value and stop, keeping the picture's chat
/// so its creature still comes from the same chat as in the other scenes.
fn invalid_value(sample: &str) -> Value {
    let mut run = name_conflict_value();
    let record = recorded_run(sample);
    run["state"] = record["state"].clone();
    let hook = &mut run["rows"][2];
    for member in ["name", "tag", "stopped"] {
        hook[member] = record["rows"][1][member].clone();
    }
    run
}

fn invalid_name(s: &mut App) {
    open(s, Stage::Import, Some(invalid_value(STATUS_INVALID_NAME)));
    named(s);
}

fn invalid_tag(s: &mut App) {
    open(s, Stage::Import, Some(invalid_value(STATUS_INVALID_TAG)));
    named(s);
}

/// A row stopped at `create` because its persona's package needs its
/// publisher's trust first. Before Try again it offers Open the Catalog, and
/// the rest of the run goes on.
fn persona_catalog(s: &mut App) {
    let mut hook = row(
        "r-hook",
        "pj-billing-api",
        "hire",
        "Hook",
        "opencode2",
        "Stripe webhooks rewrite",
        F,
        [F, P, P, P, P, P, P, P],
    );
    hook["stopped"] = recorded_stop(STATUS_PERSONA_UNTRUSTED);
    let run = run_of(
        "running",
        vec![
            knowledge("r-kb", "pj-billing-api", D),
            row(
                "r-ledger",
                "pj-billing-api",
                "head",
                "Ledger",
                "opencode2",
                "Billing API: invoices and retries",
                R,
                [D, D, D, D, R, P, P, P],
            ),
            hook,
        ],
    );
    open(s, Stage::Import, Some(run));
}

/// The run ended with one row Try again can't help: Sync stopped as the
/// recorded row whose workspace couldn't be found.
fn done(s: &mut App) {
    let mut sync = row(
        "r-sync",
        "pj-field-notes",
        "hire",
        "Sync",
        "pi",
        "Sync conflicts",
        F,
        [F, P, P, P, P, P, P, P],
    );
    sync["stopped"] = recorded_stop(STATUS_UNRESOLVED_WORKSPACE);
    let run = run_of(
        "stopped",
        vec![
            knowledge("r-kb", "pj-billing-api", D),
            row(
                "r-ledger",
                "pj-billing-api",
                "head",
                "Ledger",
                "opencode2",
                "Billing API: invoices and retries",
                D,
                [D; 8],
            ),
            row(
                "r-hook",
                "pj-billing-api",
                "hire",
                "Hookline",
                "opencode2",
                "Stripe webhooks rewrite",
                D,
                [D; 8],
            ),
            row(
                "r-load",
                "pj-billing-api",
                "hire",
                "Load",
                "pi",
                "Load test for the ledger",
                D,
                [D; 8],
            ),
            knowledge("r-kf", "pj-field-notes", D),
            row(
                "r-notes",
                "pj-field-notes",
                "head",
                "Notes",
                "opencode2",
                "Field notes app",
                D,
                [D; 8],
            ),
            sync,
        ],
    );
    open(s, Stage::Import, Some(run));
    named(s);
}

/// Ada, the head billing-api already has, by agent id.
pub(super) const ADA: &str = "agent-ada";

/// Ada as the fleet lists her: the head of billing-api, in Acme.
pub(super) fn ada() -> cortexkit_agent_identity::FleetAgentIdentity {
    serde_json::from_value(json!({
        "agentId": ADA, "displayName": "Ada", "tag": "ADA", "labels": [], "role": "head",
        "workspace": {"id": "wk-acme", "name": "Acme"},
        "project": {"id": "pj-billing-api", "name": "billing-api",
                    "canonicalRoot": folder("billing-api")},
    }))
    .expect("Ada's identity")
}

/// The sheet open at `stage` as `open` draws it, with Ada heading
/// billing-api in the fleet, so the registry's project has a head.
fn open_headed(s: &mut App, stage: Stage, run: Option<Value>) {
    open(s, stage, run);
    s.data.fleet.agents.insert(ADA.into(), ada());
}

fn head_chats(s: &mut App) {
    open_headed(s, Stage::Chats, None);
}

fn head_project(s: &mut App) {
    open_headed(s, Stage::Project(0), None);
}

fn head_review(s: &mut App) {
    open_headed(s, Stage::Review, None);
    named(s);
}

/// A billing-api hire as Prefrontal reports it under Ada, by her id.
fn under_ada(
    id: &str,
    name: &str,
    harness: &str,
    title: &str,
    state: &str,
    states: [&str; 8],
) -> Value {
    let mut hire = row(
        id,
        "pj-billing-api",
        "hire",
        name,
        harness,
        title,
        state,
        states,
    );
    hire["supervisorAgentId"] = json!(ADA);
    hire
}

/// field-notes' head and its hire, waiting as the run going has them, or
/// done.
fn field_notes(state: &str) -> Vec<Value> {
    let states = if state == D { [D; 8] } else { [P; 8] };
    let mut notes = row(
        "r-notes",
        "pj-field-notes",
        "head",
        "Notes",
        "opencode2",
        "Field notes app",
        state,
        states,
    );
    let mut sync = row(
        "r-sync",
        "pj-field-notes",
        "hire",
        "Sync",
        "pi",
        "Sync conflicts",
        state,
        states,
    );
    if state != D {
        notes["waitingOn"] = json!("r-kf");
        sync["waitingOn"] = json!("r-notes");
    }
    vec![
        knowledge("r-kf", "pj-field-notes", if state == D { D } else { R }),
        notes,
        sync,
    ]
}

/// The run going, every billing-api chat a hire under Ada.
pub(super) fn head_running_run() -> Value {
    let mut rows = vec![
        knowledge("r-kb", "pj-billing-api", D),
        under_ada(
            "r-ledger",
            "Ledger",
            "opencode2",
            "Billing API: invoices and retries",
            R,
            [D, D, D, D, D, R, P, P],
        ),
        under_ada(
            "r-hook",
            "Hook",
            "opencode2",
            "Stripe webhooks rewrite",
            R,
            [D, D, R, P, P, P, P, P],
        ),
        under_ada(
            "r-load",
            "Load",
            "pi",
            "Load test for the ledger",
            P,
            [P; 8],
        ),
    ];
    rows.extend(field_notes("waiting"));
    run_of("running", rows)
}

fn head_running(s: &mut App) {
    open_headed(s, Stage::Import, Some(head_running_run()));
    named(s);
}

/// The run ended after Ada was retired: Ledger and Hook were made under
/// her; Load, still to be made, stopped for good.
pub(super) fn head_done_run() -> Value {
    let mut load = under_ada(
        "r-load",
        "Load",
        "pi",
        "Load test for the ledger",
        F,
        [F, P, P, P, P, P, P, P],
    );
    // The recorded stop Try again can't help, as Prefrontal stops a hire
    // whose head was retired.
    load["stopped"] = recorded_stop(STATUS_UNRESOLVED_WORKSPACE);
    load["stopped"]["code"] = json!("import_supervisor_gone");
    load["stopped"]["message"] = Value::Null;
    let mut rows = vec![
        knowledge("r-kb", "pj-billing-api", D),
        under_ada(
            "r-ledger",
            "Ledger",
            "opencode2",
            "Billing API: invoices and retries",
            D,
            [D; 8],
        ),
        under_ada(
            "r-hook",
            "Hook",
            "opencode2",
            "Stripe webhooks rewrite",
            D,
            [D; 8],
        ),
        load,
    ];
    rows.extend(field_notes(D));
    run_of("stopped", rows)
}

/// The end of that run: Ledger and Hook say only that they are hires, since
/// the fleet no longer names Ada; Load names her by the name the import saw
/// while she headed the project.
fn head_done(s: &mut App) {
    open_headed(s, Stage::Import, Some(head_done_run()));
    named(s);
    // The import saw Ada's name while she headed billing-api and the sheet
    // followed the run; then she was retired, and the fleet dropped her.
    let window = s.windows.first_id();
    let followed = opened_mut(s, window).and_then(|opened| opened.run.clone());
    crate::source::import049::remember_supervisors(s, followed.as_deref());
    s.data.fleet.agents.remove(ADA);
}

/// Long words in every place a name or a title goes, on the chats' page.
fn long(s: &mut App) {
    open(s, Stage::Chats, None);
    let long = "A chat whose title runs on far longer than any row has room for, and further";
    let mut scan = s
        .data
        .import049
        .scan
        .clone()
        .and_then(Result::ok)
        .expect("the seeded scan");
    for chat in &mut scan.chats {
        chat.title = format!("{long}: {}", chat.title);
        chat.folder = format!(
            "{}-with-a-folder-name-that-goes-on-and-on-and-on",
            chat.folder
        );
    }
    // Titles as harnesses give them: a first message over several lines
    // with a migration's comment and Markdown marks, and one with no words.
    if let [first, second, ..] = &mut scan.chats[..] {
        first.title = "<!-- migrated from OpenCode session ses_example at 2026-06-14 -->\n**BEFORE (steady, page = 4 parts):**\n`~/order-page-notes`\n\n- First slow cake picture".into();
        second.title = String::new();
    }
    Shown::quiet(&mut s.data.import049).scan = Some(Ok(scan));
}

/// The chat with `title` in the seeded scan.
#[cfg(test)]
pub(super) fn chat_named(s: &App, title: &str) -> alfonso_core::panes::import049::ChatRef {
    let scan = s
        .data
        .import049
        .scan
        .clone()
        .and_then(Result::ok)
        .expect("a scan");
    chats::key(
        scan.chats
            .iter()
            .find(|chat| chat.title == title)
            .expect("the chat"),
    )
}

/// The run a scene shows with a name already in use, for a test.
#[cfg(test)]
pub(super) fn name_conflict_run() -> Value {
    name_conflict_value()
}

#[cfg(test)]
pub(super) fn invalid_tag_run() -> Value {
    invalid_value(STATUS_INVALID_TAG)
}
