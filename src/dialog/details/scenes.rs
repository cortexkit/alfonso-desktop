//! Disconnected states set from recorded replies, without pressing a write.

use std::sync::OnceLock;

use alfonso_core::model::{Place, Workspace};
use alfonso_core::wire::archive as archive_wire;
use alfonso_core::wire::{avatars::StoredGenome, projects};
use rune::Tx;
use serde_json::{Value, json};

use super::{Page, Part, Reading, opened_mut, rules, wire};
use crate::Scene;
use crate::dialog::agent_scenes;
use crate::state::App;

const CHOICES: &str = include_str!("../../../fixtures/agent-persona-v1/choices-builtin.json");
const DETAILS: &str = include_str!("../../../fixtures/agent-persona-v1/details-builtin.json");
const LOCAL_CHOICES: &str = include_str!("../../../fixtures/agent-persona-v1/choices-local.json");
const REFUSED_CATALOG: &str =
    include_str!("../../../fixtures/agent-persona-v1/refused-catalog.json");
const WORK: &str = include_str!("../../../fixtures/agent-open-work-v1/all-kinds.json");
const CLEAR: &str = include_str!("../../../fixtures/agent-open-work-v1/empty.json");
const WRITES: &str = include_str!("../../../fixtures/projects-place-v1/alfonso-writes.json");
const FOLDER_WRITES: &str = include_str!("../../../fixtures/projects-place-v1/folder-writes.json");
const LOCAL_PACK: &str =
    include_str!("../../../fixtures/memory-pack-v1/project-pack-set-local.json");
const MISSING_PACK: &str =
    include_str!("../../../fixtures/memory-pack-v1/project-pack-set-missing.json");
const BLOCKED_PACK: &str =
    include_str!("../../../fixtures/memory-pack-v1/project-pack-set-blocked.json");
const UNSET_PACK: &str = include_str!("../../../fixtures/memory-pack-v1/project-pack-unset.json");
/// Magic Context's meta rows for a chat whose project records no pack: the
/// built-in pack in use, and no pack installed for the project's kind.
pub(super) const CHAT_BUILT_IN: &str =
    include_str!("../../../fixtures/mc-app-read-samples-v26/meta-memory-pack-chosen.json");
pub(super) const CHAT_UNRESOLVED: &str =
    include_str!("../../../fixtures/mc-app-read-samples-v26/meta-memory-pack-unresolved.json");

pub(super) mod browse;
pub(crate) mod computer;
pub(super) mod elsewhere;
pub(crate) mod harness;
pub(in crate::dialog::details) mod remote;

const SCENES: &[Scene] = &[
    ("details-rest", rest),
    ("details-folders-rest", folders_rest),
    ("details-folders-adding", folders_adding),
    ("details-folders-refused", folders_refused),
    ("details-folders-long", folders_long),
    ("details-avatar", avatar_rest),
    ("details-avatar-type", avatar_type),
    ("details-avatar-random", avatar_random),
    ("details-avatar-refused", avatar_refused),
    ("details-avatar-loading", avatar_loading),
    ("details-avatar-narrow", avatar_narrow),
    ("details-avatar-older-kind", avatar_older_kind),
    ("details-identity", avatar_rest),
    ("details-identity-changed", identity_changed),
    ("details-identity-name-refused", identity_name_refused),
    ("details-identity-avatar-refused", identity_avatar_refused),
    ("details-rename", rename),
    ("details-refused", refused),
    ("details-persona-today", persona_today),
    ("details-persona-waiting", persona_waiting),
    ("details-persona-and-base-waiting", persona_and_base_waiting),
    ("details-instructions-pending", instructions_pending),
    ("details-instructions-use-now", instructions_use_now),
    ("details-persona-catalog", |s| {
        persona_catalog(s, false, false)
    }),
    ("details-persona-private", persona_private),
    ("details-persona-catalog-refused", |s| {
        persona_catalog(s, false, true)
    }),
    ("details-persona-saved", persona_saved),
    ("details-persona-catalog-long", |s| {
        persona_catalog(s, true, false)
    }),
    ("details-retire", retire),
    ("details-retire-automations", retire_automations),
    ("details-retire-clear", retire_clear),
    ("details-retired", retired),
    ("details-prompt", prompt),
    ("details-prompt-unavailable", unavailable),
    ("details-prompt-busy", busy),
    ("details-long", long),
    ("details-long-persona", long_persona),
    ("details-memory-missing", memory_missing),
    ("details-memory-blocked", memory_blocked),
    ("details-memory-built-in", memory_built_in),
    ("details-memory-unresolved", memory_unresolved),
    ("details-memory-chosen-long", memory_chosen_long),
    ("details-archive-blocked", archive_blocked),
    ("details-archive-ready", archive_ready),
    ("details-archive-setup-required", archive_setup_required),
    ("details-archive-password", archive_password),
    ("details-archive-mismatch", archive_mismatch),
    ("details-archive-progress-saving", archive_saving),
    ("details-archive-progress-writing", archive_writing),
    ("details-archive-turn", archive_turn),
    ("details-archive-failed", archive_failed),
    ("details-archive-done", archive_done),
    ("details-archive-copy", archive_copy),
    ("details-archive-long", archive_long),
    ("hire-details-story-hired", hired),
    ("hire-details-story-cto", cto),
    ("details-heads-place", |s| heads(s, "")),
    ("details-heads-more", |s| heads(s, "more")),
    ("details-heads-top", |s| heads(s, "top")),
    ("details-heads-long", |s| heads(s, "long")),
    ("details-heads-menu", |s| {
        heads(s, "");
        super::place::open_choices(s, &mut Tx::default());
    }),
    ("details-heads-confirming", |s| heads(s, "confirming")),
    ("details-heads-declined", |s| heads(s, "declined")),
    ("details-elsewhere", elsewhere::rest),
    ("details-elsewhere-waiting", elsewhere::waiting),
    ("details-elsewhere-refused", elsewhere::refused),
    ("details-elsewhere-sending", elsewhere::sending),
    ("details-elsewhere-long", elsewhere::long),
    ("remote-actions", remote::actions),
    ("remote-key", remote::key),
    ("remote-move", remote::moving),
    ("remote-archive", remote::archive),
    ("remote-password", remote::password),
    ("remote-retire", remote::retire),
    ("remote-retire-instead", remote::retire_instead),
    ("browse-start", browse::start),
    ("browse-list", browse::list),
    ("browse-pick", browse::pick),
    ("browse-windows", browse::windows),
    ("browse-denied", browse::denied),
    ("browse-moved", browse::moved),
    ("browse-busy", browse::busy),
    ("browse-conflict", browse::conflict),
];

/// The app's scene table with this dialog's scenes added. Drawing a scene
/// by name and printing the list of scene names both read this one table,
/// so a scene can't be drawable and missing from the list.
pub(crate) fn with_base(base: impl IntoIterator<Item = &'static [Scene]>) -> &'static [Scene] {
    static ALL: OnceLock<Vec<Scene>> = OnceLock::new();
    ALL.get_or_init(|| {
        base.into_iter()
            .chain([
                SCENES,
                super::window::scenes::SCENES,
                super::window::MAIL_SCENES,
            ])
            .flatten()
            .copied()
            .collect()
    })
}

pub(super) fn write_case(case: &str) -> Value {
    agent_scenes::value(WRITES)
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["case"] == case)
        .unwrap()
        .clone()
}

pub(super) fn folder_reply(case: &str) -> Value {
    agent_scenes::value(FOLDER_WRITES)
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["case"] == case)
        .unwrap()["reply"]
        .clone()
}

pub(super) fn refusal(reply: Value) -> subc_client_rs::CallError {
    subc_client_rs::CallError::Module(serde_json::from_value(reply).expect("recorded refusal"))
}

pub(in crate::dialog) fn start(s: &mut App, no_chat: bool, long: bool) {
    with_pack(s, no_chat, long, LOCAL_PACK);
}

fn with_pack(s: &mut App, no_chat: bool, long: bool, sample: &str) {
    let pinned = agent_scenes::value(sample);
    let body = json!({"result": pinned[0]["reply"]["result"]["project_pack"]});
    let pack = projects::pack(body.to_string().as_bytes()).expect("the pinned project pack reads");
    s.windows.scene_mut().gate.look_only();
    let id = agent_scenes::agent(s, true);
    if no_chat {
        s.data.residences.rows.remove(&id);
        s.model.asks.retain(|ask| ask.agent != id);
    }
    if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
        if no_chat {
            agent.name = "BAKERYTEST".into();
            agent.harness.clear();
        } else if long {
            agent.name = "AnAlfonsoWithAVeryLongId".into();
        } else {
            agent.name = "Clio".into();
        }
        agent.project_id = Some(pack.project_id.clone());
        agent.project = "Atlas".into();
        // The disconnected sample can hold the same workspace and placement
        // facts a live window gets from the identity and placement watches.
        agent.workspace = Some(Workspace {
            id: "bakehouse".into(),
            name: "Bakehouse".into(),
        });
        agent.place = Some(Place {
            agent_id: id.clone(),
            status: "held_here".into(),
            holder_name: None,
            holder_box: None,
            archive_id: None,
            archived_on: None,
            archived_on_name: None,
            stale: false,
            moving: None,
        });
        let fingerprint = agent
            .creature
            .get_or_insert_with(|| "details-avatar-scene".into());
        let kind = crate::creatures::AVATAR_KINDS[0];
        s.data.genomes.by_agent.insert(
            id.clone(),
            (
                fingerprint.clone(),
                StoredGenome {
                    agent_id: id.clone(),
                    genome: include_str!("../../../fixtures/avatar-image-v1/wild-port-0022.hex")
                        .trim()
                        .into(),
                    avatar_type: kind.wire.into(),
                    version: Some(kind.current_version),
                },
            ),
        );
    }
    *s.data.this_computer = Some("mac-garden".into());
    let record = agent_scenes::value(DETAILS);
    let (detail, _) =
        alfonso_core::wire::details::details(record["reply"].to_string().as_bytes()).unwrap();
    s.data.details.by_agent.insert(id.clone(), detail);
    s.data.asks.pending.read = true;
    super::open(s, &id, &mut Tx::default());
    if let Some(opened) = opened_mut(s, s.windows.first_id()) {
        let mut reply = folder_reply("before-add");
        reply["result"]["projects"][0]["projectId"] = json!(pack.project_id);
        opened.folders.listing =
            Reading::Read(projects::listing(&serde_json::to_vec(&reply).unwrap()).unwrap());
        opened.pack = Reading::Read(pack);
    }
}

fn rest(s: &mut App) {
    start(s, false, false);
}

/// The details of an Alfonso hired under a head, as Prefrontal's sampled
/// details say: what it is in charge of, and whom it reports to.
fn hired(s: &mut App) {
    start(s, false, false);
    let Some(id) = super::opened(s, s.windows.first_id()).map(|opened| opened.agent().to_owned())
    else {
        return;
    };
    let head = s
        .model
        .agents
        .iter()
        .find(|agent| agent.id != id)
        .map(|agent| agent.id.clone());
    let sampled = crate::dialog::hire::scenes::sample("details-supervised-alfonso");
    let (mut details, _) =
        alfonso_core::wire::details::details(sampled["reply"].to_string().as_bytes()).unwrap();
    details.supervisor = head;
    if let Some(held) = s.data.details.by_agent.get_mut(&id) {
        held.purpose = details.purpose;
        held.supervisor = details.supervisor;
    }
}

/// A workspace's CTO: its fleet row names its seat, and it reports to no
/// head.
fn cto(s: &mut App) {
    start(s, false, false);
    let Some(id) = super::opened(s, s.windows.first_id()).map(|opened| opened.agent().to_owned())
    else {
        return;
    };
    let sampled = crate::dialog::hire::scenes::sample("fleet-hired-agents");
    let mut row = sampled["reply"]["result"]["agents"][1].clone();
    row["agentId"] = json!(id);
    let row: alfonso_core::wire::residence::Residence =
        serde_json::from_value(row).expect("the sampled CTO row");
    s.data.residences.rows.insert(id.clone(), row);
    let details = crate::dialog::hire::scenes::sample("details-workspace-head");
    let (details, _) =
        alfonso_core::wire::details::details(details["reply"].to_string().as_bytes()).unwrap();
    if let Some(held) = s.data.details.by_agent.get_mut(&id) {
        held.purpose = details.purpose;
        held.supervisor = None;
        held.seat = details.seat;
        held.workspace = details.workspace;
    }
}

/// A workspace head's details with its Place row, from the samples' shape of
/// who reports to whom: Juno, under the person, above it, and the heads of
/// two projects under it. `which` gives it a workspace head under it with a
/// report of its own ("more"), puts it at the top under the person ("top"),
/// or gives every name and place its longest form ("long").
pub(super) fn heads(s: &mut App, which: &str) {
    use crate::panes::projects::{SampleHead, place_heads};
    let long = which == "long";
    start(s, false, long);
    let Some(id) = super::opened(s, s.windows.first_id()).map(|opened| opened.agent().to_owned())
    else {
        return;
    };
    let name = s
        .agent(&id)
        .map(|agent| agent.name.clone())
        .unwrap_or_default();
    let (juno, energy, workspace) = if long {
        (
            "JunoWithAVeryLongNameToo",
            ("home-energy", "home-energy-intercontinental-collaboration"),
            "Bakehouse-intercontinental-collaboration",
        )
    } else {
        ("Juno", ("home-energy", "home-energy"), "Bakehouse")
    };
    let top = which == "top";
    let mut heads = Vec::new();
    if !top {
        heads.push(SampleHead::workspace("Theodore", juno, None));
    }
    heads.extend([
        SampleHead::workspace(&id, &name, (!top).then_some("Theodore")),
        SampleHead::project("Celia", "Celia", energy, &id),
        SampleHead::project("Alma", "Alma", ("trail-club", "trail-club"), &id),
    ]);
    if which == "more" || top {
        heads.extend([
            SampleHead::workspace("Conrad", "Mira", Some(&id)),
            SampleHead::project("Milo", "Milo", ("shop-devices", "shop-devices"), "Conrad"),
        ]);
    }
    place_heads(s, ("bakehouse", workspace), &heads);
    // A change to the person, sent and waiting on this computer's check, or
    // declined there, as Prefrontal's sample answers.
    if matches!(which, "confirming" | "declined")
        && let Some(opened) = opened_mut(s, s.windows.first_id())
        && let Some((_, request)) = opened.supervisor.request(&id, None, || "scene".into())
    {
        opened.supervisor.start(request.clone());
        if which == "declined" {
            let declined =
                alfonso_core::wire::agent_details::Failure::Refused("operator_declined".into());
            opened.supervisor.finish(&request, Err(declined));
        }
    }
}

const STORY_MAIN: &str = "~/Work/Projects/bakery-orders";
const STORY_EXTRA: &str = "~/Work/Projects/scratch/slip-printer";

fn folders_story(s: &mut App, roots: &[&str], project_name: &str) -> String {
    rest(s);
    let id = super::opened(s, s.windows.first_id())
        .unwrap()
        .agent()
        .to_owned();
    s.model
        .agents
        .iter_mut()
        .find(|agent| agent.id == id)
        .unwrap()
        .project = project_name.into();
    let opened = opened_mut(s, s.windows.first_id()).unwrap();
    opened.original.project = project_name.into();
    let project = opened.original.project_id.clone().unwrap();
    let mut reply = folder_reply("before-add");
    reply["result"]["projects"][0] =
        json!({"projectId": project, "name": project_name, "roots": roots});
    opened.folders.listing =
        Reading::Read(projects::listing(&serde_json::to_vec(&reply).unwrap()).unwrap());
    let memory = json!({"result":{"project_id": project, "state": "unset"}});
    opened.pack = Reading::Read(projects::pack(&serde_json::to_vec(&memory).unwrap()).unwrap());
    // With no pack recorded, the Memory row says what Magic Context uses.
    chat_meta(s, &id, CHAT_BUILT_IN, |_| {});
    super::window::show(s, Part::Folders, &mut Tx::default());
    project
}

fn folders_rest(s: &mut App) {
    let main = STORY_MAIN.replacen('~', "/Users/example", 1);
    let extra = STORY_EXTRA.replacen('~', "/Users/example", 1);
    let project = folders_story(s, &[&main, &extra], "bakery-orders");
    let id = super::opened(s, s.windows.first_id())
        .unwrap()
        .agent()
        .to_owned();
    let detail = s.data.details.by_agent.get_mut(&id).unwrap();
    detail.project = Some(alfonso_core::references::Project {
        id: project,
        name: Some("bakery-orders".into()),
        repository: None,
    });
    detail.working_root = Some(extra);
}

fn folders_adding(s: &mut App) {
    let project = folders_story(s, &[STORY_MAIN], "bakery-orders");
    opened_mut(s, s.windows.first_id())
        .unwrap()
        .folders
        .pick(&project, STORY_EXTRA.into());
}

fn folders_refused(s: &mut App) {
    let project = folders_story(s, &[STORY_MAIN], "bakery-orders");
    let held = &mut opened_mut(s, s.windows.first_id()).unwrap().folders;
    held.pick(&project, "/fixture/notes".into());
    let write = held.add(&project).unwrap();
    let error = refusal(folder_reply("add-root-owned-folder"));
    held.start_change(true);
    held.finish_change(Err(write.accept(Err(error)).unwrap_err()));
}

fn folders_long(s: &mut App) {
    let long = "LongFolderNameWithoutASpace".repeat(6);
    folders_story(
        s,
        &[&format!("~/Work/{long}"), &format!("~/Extra/{long}")],
        &long,
    );
}

fn show_avatar(
    s: &mut App,
    long: bool,
    ready: bool,
    older: bool,
    change: impl FnOnce(&str, &mut rules::AvatarPicker),
) {
    start(s, false, long);
    let id = super::opened(s, s.windows.first_id())
        .unwrap()
        .agent()
        .to_owned();
    let (_, stored) = &s.data.genomes.by_agent[&id];
    let present = if older {
        serde_json::from_value(write_case("avatar-unknown-agent")["request"]["params"].clone())
            .unwrap()
    } else {
        wire::Avatar {
            wire: stored.avatar_type.clone(),
            version: stored.version.unwrap(),
            genome: hex::decode(&stored.genome).unwrap().into(),
        }
    };
    if long && let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
        agent.name = "AnAlfonsoWithAnExtraordinarilyLongUnbrokenName".repeat(3);
        agent.workspace.as_mut().unwrap().name =
            "AWorkspaceWithAnExtraordinarilyLongUnbrokenName".repeat(3);
        agent.harness = "AHarnessWithAnExtraordinarilyLongUnbrokenName".repeat(3);
    }
    let mut picker = rules::AvatarPicker::new(present, &crate::creatures::AVATAR_KINDS, |bytes| {
        scene_genome(bytes, 22)
    })
    .unwrap();
    change(&id, &mut picker);
    super::avatar::scene(s, picker, ready);
}

fn scene_genome(bytes: &mut [u8], mut seed: u64) -> std::io::Result<()> {
    for (at, byte) in bytes.iter_mut().enumerate() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        *byte = (seed >> (at % 8)) as u8;
    }
    Ok(())
}

fn avatar_rest(s: &mut App) {
    show_avatar(s, false, true, false, |_, _| {});
}

pub(super) fn avatar_type(s: &mut App) {
    show_avatar(s, false, true, false, |_, picker| {
        picker.pick(5);
    });
}

fn avatar_random(s: &mut App) {
    show_avatar(s, false, true, false, |_, picker| {
        picker.pick(5);
        for seed in [57, 91, 165] {
            picker.randomize(|bytes| scene_genome(bytes, seed)).unwrap();
        }
    });
}

fn avatar_refused(s: &mut App) {
    show_avatar(s, false, true, false, |id, picker| {
        picker.pick(5);
        let (_, req) = picker.request(id, || "scene".into()).unwrap();
        picker.start(req.clone());
        picker.finish(
            &req,
            wire::set_avatar_reply(Err(refusal(write_case("avatar-declined")["reply"].clone()))),
        );
    });
}

fn identity_changed(s: &mut App) {
    avatar_type(s);
    opened_mut(s, s.windows.first_id()).unwrap().edit = rune::TextEdit::new("Mira");
}

fn identity_name_refused(s: &mut App) {
    identity_changed(s);
    show_name_refusal(s, "Mira", write_case("rename-name-taken")["reply"].clone());
}

fn identity_avatar_refused(s: &mut App) {
    avatar_refused(s);
    let held = opened_mut(s, s.windows.first_id()).unwrap();
    let observed = held.original.name.clone();
    let request = wire::rename(held.agent(), "Mira", "scene");
    let Page::Identity(edit) = &mut held.page else {
        unreachable!()
    };
    let renamed = wire::Renamed {
        agent: wire::RenamedAgent {
            agent_id: request.agent().into(),
            name: "Mira".into(),
            name_version: 2,
            agent_generation: 2,
        },
        generation: 2,
        incarnation: "scene".into(),
    };
    edit.name.as_mut().unwrap().start("Mira", request.clone());
    edit.finish_name(&request, Ok(renamed), &observed);
    held.edit = rune::TextEdit::new("Mira");
}

fn avatar_loading(s: &mut App) {
    show_avatar(s, false, false, false, |_, _| {});
}

fn avatar_narrow(s: &mut App) {
    show_avatar(s, true, true, false, |id, picker| {
        picker.pick(5);
        let (_, req) = picker.request(id, || "scene".into()).unwrap();
        picker.start(req.clone());
        picker.finish(
            &req,
            Err(wire::Failure::Refused(
                "direct_identity_write_not_admitted".into(),
            )),
        );
    });
}

fn avatar_older_kind(s: &mut App) {
    show_avatar(s, false, true, true, |_, _| {});
}

fn memory_missing(s: &mut App) {
    with_pack(s, false, false, MISSING_PACK);
    super::window::show(s, Part::Memory, &mut Tx::default());
}

fn memory_blocked(s: &mut App) {
    with_pack(s, false, false, BLOCKED_PACK);
    super::window::show(s, Part::Memory, &mut Tx::default());
}

fn memory_built_in(s: &mut App) {
    memory_from_chat(s, CHAT_BUILT_IN, |_| {});
}

fn memory_unresolved(s: &mut App) {
    memory_from_chat(s, CHAT_UNRESOLVED, |_| {});
}

/// A chosen pack other than the built-in one, named at length with nowhere
/// to break.
fn memory_chosen_long(s: &mut App) {
    memory_from_chat(s, CHAT_BUILT_IN, |row| {
        row["memory_packs"]["project"]["name"] =
            format!("@example/{}", "VeryLongMemoryPackName".repeat(5)).into();
    });
}

/// The project records no pack, and Magic Context's meta row for the
/// Alfonso's own chat is the pinned `sample`, after `edit` changes the row.
fn memory_from_chat(s: &mut App, sample: &str, edit: impl FnOnce(&mut Value)) {
    with_pack(s, false, false, UNSET_PACK);
    let id = super::opened(s, s.windows.first_id())
        .unwrap()
        .agent()
        .to_owned();
    chat_meta(s, &id, sample, edit);
    super::window::show(s, Part::Memory, &mut Tx::default());
}

/// Gives the Alfonso `id` a home chat whose meta row Magic Context answered
/// with the pinned `sample`, after `edit` changes the row, as a live window
/// holds it once read.
pub(super) fn chat_meta(s: &mut App, id: &str, sample: &str, edit: impl FnOnce(&mut Value)) {
    use alfonso_core::wire::context::{self, SessionRef};
    let mut sample = agent_scenes::value(sample);
    edit(&mut sample["response"]["result"]["row"]);
    let session: SessionRef =
        serde_json::from_value(sample["request"]["params"]["session"].clone())
            .expect("the pinned chat");
    let row = serde_json::from_value(json!({
        "agentId": id, "activity": "idle",
        "residence": {"harness": session.harness, "session": session.session, "state": "active"},
    }))
    .expect("the chat as the fleet names it");
    s.data.residences.rows.insert(id.into(), row);
    s.data.residences.read = true;
    s.data.runners.answered(
        (session.harness.clone(), session.session.clone()),
        Ok(Some(session.runner.clone())),
        None,
        std::time::Instant::now(),
    );
    let body =
        context::result_of(sample["response"].to_string().as_bytes()).expect("the pinned reply");
    s.data.metas.set_asked(&session);
    s.data.metas.apply(
        &session,
        Ok(context::meta(&body).expect("the pinned meta row")),
    );
}

pub(super) fn rename(s: &mut App) {
    start(s, false, false);
    super::open_name(s, &mut Tx::default());
    opened_mut(s, s.windows.first_id()).unwrap().edit = rune::TextEdit::new("Clio B.");
}

/// The Rename page of Details with `typed_name` typed and refused because
/// this computer's check is not set up. Built through the real rename
/// decoder from an `operator_prompt_setup_required` refusal.
#[cfg(any(feature = "tooling", test))]
pub(in crate::dialog) fn rename_cannot_ask(s: &mut App, typed_name: &str) {
    start(s, false, false);
    rename_answer(
        s,
        typed_name,
        json!({
            "code": "operator_presence_unavailable",
            "message": "Verify it’s you isn’t set up on this computer; run `ck setup operator-prompt`",
            "detail": { "reason": "operator_prompt_setup_required" }
        }),
    );
}

fn rename_answer(s: &mut App, name: &str, answer: Value) {
    super::open_name(s, &mut Tx::default());
    show_name_refusal(s, name, answer);
}

fn show_name_refusal(s: &mut App, name: &str, answer: Value) {
    let opened = opened_mut(s, s.windows.first_id()).unwrap();
    opened.edit = rune::TextEdit::new(name);
    let req = wire::rename(opened.agent(), name, "scene");
    let Page::Identity(edit) = &mut opened.page else {
        unreachable!()
    };
    let rename = edit.name.as_mut().unwrap();
    rename.start(name, req.clone());
    rename.finish(&req, wire::rename_reply(Err(refusal(answer))));
}

fn refused(s: &mut App) {
    start(s, false, false);
    rename_answer(s, "neri", write_case("rename-name-taken")["reply"].clone());
}

fn persona(s: &mut App, long: bool) {
    start(s, false, long);
    super::open_persona(s, None, &mut Tx::default());
    let record = agent_scenes::value(CHOICES);
    let mut choices =
        wire::persona_choices_reply(Ok(record["reply"].to_string().into_bytes())).unwrap();
    if long {
        // On the last row, because the sample may hold only one.
        if let Some(choice) = choices.choices.last_mut() {
            choice.description =
                "ThisLongPersonaDescriptionHasNoSpacesAndNeedsToWrapAtTheWindowEdge".repeat(11);
        }
    }
    let Page::Persona(browser) = &mut opened_mut(s, s.windows.first_id()).unwrap().page else {
        unreachable!()
    };
    browser.finish_read(Ok(choices), "");
}

fn persona_today(s: &mut App) {
    persona(s, false);
}

fn persona_waiting(s: &mut App) {
    start(s, false, false);
    let id = super::opened(s, s.windows.first_id())
        .unwrap()
        .agent()
        .to_owned();
    let record = agent_scenes::value(include_str!(
        "../../../fixtures/agent-persona-v1-0.1.1/details-pending-catalog.json"
    ));
    let (read, _) =
        alfonso_core::wire::details::details(record["reply"].to_string().as_bytes()).unwrap();
    let held = s.data.details.by_agent.get_mut(&id).unwrap();
    held.persona = read.persona;
    held.persona_pending = read.persona_pending;
}

pub(super) fn waiting_base() -> wire::Persona {
    wire::Persona {
        id: "@cortexkit/fonso-base".into(),
        title: "Fonso base".into(),
        source: wire::PersonaSource::Catalog {
            package: "@cortexkit/fonso-base".into(),
            version: "1.3.6".into(),
        },
    }
}

fn persona_and_base_waiting(s: &mut App) {
    persona_waiting(s);
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    let id = super::opened(s, s.windows.first_id())
        .unwrap()
        .agent()
        .to_owned();
    if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
        agent.name = "vesper".into();
    }
    let held = s.data.details.by_agent.get_mut(&id).unwrap();
    held.persona_pending = Some(wire::Persona {
        id: "@cortexkit/persona-swe-head".into(),
        title: "Software Head".into(),
        source: wire::PersonaSource::Catalog {
            package: "@cortexkit/persona-swe-head".into(),
            version: "1.2.8".into(),
        },
    });
    held.persona_base_pending = Some(waiting_base());
    s.data.persona_list.sets_fonso_persona = true;
}

fn instructions_pending(s: &mut App) {
    start(s, false, false);
    let which = s.windows.first_id();
    let id = super::opened(s, which).unwrap().agent().to_owned();
    if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
        agent.name = "vesper".into();
    }
    s.data.details.by_agent.get_mut(&id).unwrap().persona = Some(wire::Persona {
        id: "@cortexkit/persona-assistant".into(),
        title: "Assistant".into(),
        source: wire::PersonaSource::Catalog {
            package: "@cortexkit/persona-assistant".into(),
            version: "1.0.3".into(),
        },
    });
    s.data.persona_list.sets_fonso_persona = true;
    s.data.persona_list.for_fonso = Some(alfonso_core::panes::persona_for_fonso::Method::Together);
    super::instructions_saved(
        s,
        which,
        &id,
        wire::Persona {
            id: "local:assistant-for-vesper".into(),
            title: "Assistant for vesper".into(),
            source: wire::PersonaSource::Local {
                digest: Some("ab".repeat(32)),
            },
        },
    );
}

fn instructions_use_now(s: &mut App) {
    instructions_pending(s);
    super::pending_persona::scene(s, s.windows.first_id());
}

fn long_persona(s: &mut App) {
    persona(s, true);
}

/// The personas a Fonso can take, with the older version of a private one in
/// use, its newest version picked, and another that can't be picked.
fn persona_private(s: &mut App) {
    use crate::panes::catalog::persona_scenes;

    start(s, false, false);
    crate::source::persona_list::scene(s, persona_scenes::private_versions());
    super::open_persona(s, None, &mut Tx::default());
    let window = s.windows.first_id();
    let opened = opened_mut(s, window).unwrap();
    opened.persona_choices.start(true);
    opened
        .persona_choices
        .finish(Ok(persona_scenes::private_choices(true, true)));
    super::follow_versions(s, window);
    let Page::Persona(browser) = &mut opened_mut(s, window).unwrap().page else {
        unreachable!()
    };
    browser.pick(3);
}

pub(super) fn persona_catalog(s: &mut App, long: bool, refused: bool) {
    use wire::PersonaSource;

    start(s, false, long);
    super::open_persona(s, None, &mut Tx::default());
    let record = agent_scenes::value(LOCAL_CHOICES);
    let mut choices =
        wire::persona_choices_reply(Ok(record["reply"].to_string().into_bytes())).unwrap();
    let catalog = choices
        .choices
        .iter()
        .position(|choice| {
            matches!(choice.persona.source, PersonaSource::Catalog { .. }) && choice.selectable
        })
        .unwrap();
    if long {
        for choice in &mut choices.choices {
            choice.persona.title = choice.persona.title.repeat(5);
            choice.description = choice.description.repeat(5);
        }
        if let PersonaSource::Catalog { package, version } =
            &mut choices.choices[catalog].persona.source
        {
            *package = package.repeat(5);
            *version = version.repeat(5);
        }
    }
    let Page::Persona(browser) = &mut opened_mut(s, s.windows.first_id()).unwrap().page else {
        unreachable!()
    };
    browser.finish_read(Ok(choices), "");
    browser.pick(catalog);
    if refused {
        let record = agent_scenes::value(REFUSED_CATALOG);
        browser.start(wire::Apply::Now);
        browser.finish(wire::set_persona_reply(Err(refusal(record["reply"].clone()))).map(|_| ()));
    }
}

fn persona_saved(s: &mut App) {
    persona_catalog(s, false, false);
    let Page::Persona(browser) = &mut opened_mut(s, s.windows.first_id()).unwrap().page else {
        unreachable!()
    };
    let Reading::Read(read) = &browser.choices else {
        unreachable!()
    };
    let mut stored = read.clone();
    let picked = browser.picked().unwrap().persona.id.clone();
    for choice in &mut stored.choices {
        choice.current = choice.persona.id == picked;
    }
    browser.start(wire::Apply::Now);
    browser.finish(Err(wire::PersonaFailure::Other(wire::Failure::Refused(
        "runner_head_refresh_changed".into(),
    ))));
    assert!(browser.read_saved(Ok(stored)));
}

fn retiring(s: &mut App, clear: bool, long: bool) {
    start(s, clear, long);
    super::open_retire(s, &mut Tx::default());
    let record = agent_scenes::value(if clear { CLEAR } else { WORK });
    let mut work = wire::open_work_reply(Ok(record["reply"].to_string().into_bytes())).unwrap();
    if long {
        work.total = 72;
    }
    let Page::Retire(retire) = &mut opened_mut(s, s.windows.first_id()).unwrap().page else {
        unreachable!()
    };
    retire.work = Reading::Read(work);
}

pub(super) fn retire(s: &mut App) {
    retiring(s, false, false);
}

fn retire_automations(s: &mut App) {
    retire(s);
    let id = super::opened(s, s.windows.first_id())
        .unwrap()
        .agent()
        .to_owned();
    hold_retiring_flows(s, &id);
}

pub(super) fn hold_retiring_flows(s: &mut App, agent: &str) {
    let now = s.fleet_model().now;
    let reminder = |id: &str, at: &str| {
        json!({
            "flow_id": id, "title": "Reminder", "state": "enabled", "version": 1,
            "trigger": format!("at {at}"), "template": "remind-at", "owner": agent,
            "audience": {"kind": "agent", "id": agent},
            "when": {"repeats": false, "schedule": {"at": at}},
        })
    };
    let daily = |id: &str, state: &str| {
        json!({
            "flow_id": id, "title": "Daily check-in", "state": state, "version": 1,
            "trigger": "every 1d", "owner": agent, "audience": {"kind": "agent", "id": agent},
        })
    };
    let read = alfonso_core::wire::flows::overview(&json!({"as_of_ms": now, "flows": [
        reminder("reminder-bill", "2026-12-29T09:00:00Z"),
        reminder("reminder-call", "2026-12-30T12:30:00Z"),
        daily("daily-check-in", "enabled"),
        daily("daily-digest", "enabled"),
    ]}))
    .unwrap();
    assert!(read.1.is_empty(), "{:?}", read.1);
    s.data.flows.apply_list(Some(agent.to_owned()), Ok(read));
}
fn retire_clear(s: &mut App) {
    retiring(s, true, false);
}
fn long(s: &mut App) {
    retiring(s, false, true);
}

pub(super) fn retired(s: &mut App) {
    retiring(s, false, false);
    let now = crate::gate::now(s);
    let opened = opened_mut(s, s.windows.first_id()).unwrap();
    let req = wire::dispose(opened.agent(), "scene");
    let Page::Retire(retire) = &mut opened.page else {
        unreachable!()
    };
    retire.start(req.clone());
    retire.finish(
        &req,
        wire::dispose_reply(Ok(write_case("dispose-agent")["reply"]
            .to_string()
            .into_bytes())),
        now,
    );
    retire.start_check(now + rules::CHECK_AFTER);
    let record = agent_scenes::value(WORK);
    retire.finish_check(wire::open_work_reply(Ok(record["reply"]
        .to_string()
        .into_bytes())));
}

pub(super) const ROUNDTRIP: &str =
    include_str!("../../../fixtures/agent-archive-v1/roundtrip.json");
pub(super) const ADMISSION: &str =
    include_str!("../../../fixtures/agent-archive-v1/admission.json");
const ARCHIVE_FAILURES: &str =
    include_str!("../../../fixtures/agent-archive-v1/source-failures.json");
pub(super) const PASSWORD_LIST: &str =
    include_str!("../../../fixtures/engram-archive-v1/list-without-backup.json");
pub(super) const ACCOUNT_LIST: &str =
    include_str!("../../../fixtures/engram-archive-v1/list-account-archives.json");

fn archive_form(s: &mut App, blocked: bool, password: bool, long: bool) {
    start(s, false, long);
    let id = opened_mut(s, s.windows.first_id())
        .unwrap()
        .agent()
        .to_owned();
    if !blocked {
        s.data.residences.rows.remove(&id);
        s.model.asks.retain(|ask| ask.agent != id);
    }
    if long {
        let agent = s
            .model
            .agents
            .iter_mut()
            .find(|agent| agent.id == id)
            .unwrap();
        agent.name = "AnAlfonsoWithAVeryLongNameAndNoSpaces".repeat(3);
        agent.workspace.as_mut().unwrap().name = "AnUnusuallyLongWorkspace".repeat(4);
        *s.data.this_computer = Some("AnUnusuallyLongComputerName".repeat(4));
    }
    super::archive::enter(s, &mut Tx::default());
    let form = opened_mut(s, s.windows.first_id())
        .unwrap()
        .archive
        .as_mut()
        .unwrap();
    form.work = Reading::Read(
        wire::open_work_reply(Ok(agent_scenes::value(if blocked { WORK } else { CLEAR })
            ["reply"]
            .to_string()
            .into_bytes()))
        .unwrap(),
    );
    form.protection = Reading::Read(
        archive_wire::body::<archive_wire::Listing>(
            agent_scenes::value(if password {
                PASSWORD_LIST
            } else {
                ACCOUNT_LIST
            })["reply"]
                .to_string()
                .as_bytes(),
        )
        .unwrap()
        .protection,
    );
}

fn archive_blocked(s: &mut App) {
    archive_form(s, true, false, false);
}
pub(super) fn archive_ready(s: &mut App) {
    archive_form(s, false, false, false);
}
fn archive_setup_required(s: &mut App) {
    archive_ready(s);
    let id = super::opened(s, s.windows.first_id()).unwrap().agent();
    let agent = s.agent(id).unwrap().clone();
    s.data.archives.show_rejection(
        agent,
        archive_wire::Error::Refused(archive_wire::Refusal {
            code: "operator_presence_unavailable".into(),
            detail: None,
        }),
    );
    crate::dialog::setup::scenes::service_setup_required(s);
}
fn archive_password(s: &mut App) {
    archive_form(s, false, true, false);
}
fn archive_mismatch(s: &mut App) {
    archive_password(s);
    opened_mut(s, s.windows.first_id())
        .unwrap()
        .archive
        .as_mut()
        .unwrap()
        .scene_mismatch();
}
fn archive_long(s: &mut App) {
    archive_form(s, false, true, true);
}

pub(super) fn archive_statuses(fixture: &str) -> Vec<archive_wire::Status> {
    agent_scenes::value(fixture)
        .as_array()
        .unwrap()
        .iter()
        .filter(|case| case["op"] == "agent.archive_status")
        .filter_map(|case| archive_wire::body(case["reply"].to_string().as_bytes()).ok())
        .collect()
}

fn archive_progress(s: &mut App, statuses: Vec<archive_wire::Status>, copy: bool) {
    archive_ready(s);
    let agent = opened_mut(s, s.windows.first_id())
        .unwrap()
        .original
        .clone();
    let computer = s
        .data
        .this_computer
        .as_deref()
        .unwrap_or("mac-garden")
        .to_owned();
    let cut = statuses.first().unwrap().cut_id.clone();
    let mut held = crate::source::archive::Accepted::new(cut.clone(), agent.id.clone());
    for mut status in statuses {
        status.agent_id = agent.id.clone();
        held.apply(status);
    }
    held.file = Reading::Read(cut);
    if copy {
        held.copy = crate::source::archive::Copy::recording(62);
    }
    s.data.archives.show_recording(agent, computer, held);
}

fn roundtrip() -> Vec<archive_wire::Status> {
    archive_statuses(ROUNDTRIP)
}
fn archive_saving(s: &mut App) {
    archive_progress(s, roundtrip().into_iter().take(2).collect(), false);
}
fn archive_writing(s: &mut App) {
    archive_progress(s, roundtrip().into_iter().take(4).collect(), false);
}
fn archive_turn(s: &mut App) {
    archive_progress(
        s,
        archive_statuses(ADMISSION)
            .into_iter()
            .filter(|status| matches!(status.state, archive_wire::Stage::WaitingForTurn(_)))
            .take(1)
            .collect(),
        false,
    );
}
fn archive_failed(s: &mut App) {
    archive_progress(
        s,
        archive_statuses(ARCHIVE_FAILURES)
            .into_iter()
            .take(2)
            .collect(),
        false,
    );
}
pub(super) fn archive_done(s: &mut App) {
    archive_progress(s, roundtrip(), false);
}
fn archive_copy(s: &mut App) {
    archive_progress(s, roundtrip(), true);
}

fn prompt(s: &mut App) {
    start(s, false, false);
    rename_answer(
        s,
        "Miriam",
        write_case("agent.rename-cancel")["reply"].clone(),
    );
}

fn unavailable(s: &mut App) {
    start(s, false, false);
    rename_answer(
        s,
        "Miriam",
        write_case("agent.rename-cant-show")["reply"].clone(),
    );
}

fn busy(s: &mut App) {
    start(s, false, false);
    rename_answer(
        s,
        "Miriam",
        json!({"code":"operator_confirmation_busy", "detail":null, "message":"another operator confirmation is outstanding"}),
    );
}
