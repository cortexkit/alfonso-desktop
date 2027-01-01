//! Pictures of what an Alfonso is made of, one per state the wire can draw,
//! each on the tab that shows it: the page as changed from an Alfonso's
//! details, a second module picked and refused, a newly picked module's own
//! tools and one whose tools can't be read (drawn by `served_scenes`, which
//! says what it holds), the flows of a read from before flows were marked,
//! flows marked to run on their own and when needed, a flow whose module this
//! computer doesn't run, the copies that run for the Alfonso with the Flows
//! tab's parts open or closed (drawn by `flow_scenes`, which says what it
//! holds), the skills (`skill_scenes`), a read with no flows at all,
//! the page from the hire form, a read that failed over a change and before any
//! other answered, the roles its workers run: one picked for this computer, one its persona picked, one that failed
//! its check, and none read yet; and its plugins: as listed, one switched on,
//! one whose check was declined, and none installed, on this computer and on a
//! paired computer (`plugin_scenes`). Every other row is Prefrontal's pinned
//! `agent-configuration-v1.5` or `worker-roles-v1` sample, or Service
//! Connections' pinned `plugin-access-v1` list; the grouped-flow scene supplies
//! a provider and marks how each flow runs because the recorded rows lack both.
//! A plugin's words come from the Catalog place's synthetic sample, with
//! directory entries for the pinned list's two services. Nothing is read or
//! sent.

use std::future::{Future, ready};
use std::task::{Context, Poll, Waker};

use alfonso_core::panes::persona_config::{Item, Mode, Tab};
use alfonso_core::wire::agent_configuration::{self as wire, Configuration, Delivery, Refused};
use alfonso_core::wire::cloud_catalog::{Reply, directory::Directory};
use alfonso_core::wire::health::Health;
use alfonso_core::wire::plugin_access::{self, Access, Refusal, State};
use alfonso_core::wire::worker_roles::{self, Contract};
use rune::Tx;
use serde_json::{Value, json};

use super::Opened;
use crate::dialog::Dialog;
use crate::shown::Shown;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("persona-config-change", change),
    ("persona-config-always-on", always_on),
    ("persona-config-always-on-long", always_on_long),
    ("persona-config-served", served),
    (
        "persona-config-served-new",
        super::served_scenes::new_module,
    ),
    (
        "persona-config-served-new-unchecked",
        super::served_scenes::new_module_unchecked,
    ),
    ("persona-config-served-unread", super::served_scenes::unread),
    ("persona-config-flows", flows),
    ("persona-config-flow-groups", flow_groups),
    ("persona-config-flows-missing", flows_missing),
    ("persona-config-flows-copies", super::flow_scenes::copies),
    (
        "persona-config-flows-opened",
        super::flow_scenes::opened_parts,
    ),
    (
        "persona-config-flows-collapsed",
        super::flow_scenes::collapsed,
    ),
    (
        "persona-config-flows-switch-refused",
        super::flow_scenes::switch_refused,
    ),
    ("persona-config-skills", super::skill_scenes::skills),
    ("persona-config-skills-opened", super::skill_scenes::opened),
    ("persona-config-skills-limit", super::skill_scenes::limit),
    (
        "persona-config-skills-conflict",
        super::skill_scenes::conflict,
    ),
    ("persona-config-skills-locked", super::skill_scenes::locked),
    (
        "persona-config-skills-partial",
        super::skill_scenes::missing_source,
    ),
    (
        "persona-config-skills-not-available",
        super::skill_scenes::not_available,
    ),
    ("persona-config-skills-none", super::skill_scenes::none),
    ("persona-config-skills-many", super::skill_scenes::busy),
    (
        "persona-config-skills-waiting",
        super::skill_scenes::waiting,
    ),
    ("persona-config-skills-failed", super::skill_scenes::failed),
    ("persona-config-nothing", nothing),
    ("persona-config-new", new),
    ("persona-config-saving-waits", saving_waits),
    ("persona-config-read-failed", read_failed),
    ("persona-config-first-read-failed", first_read_failed),
    ("persona-config-long", long),
    ("persona-config-long-flows", long_flows),
    ("persona-config-long-skills", super::skill_scenes::long),
    ("persona-config-long-workers", long_workers),
    ("persona-config-long-plugins", long_plugins),
    ("persona-config-workers-ok", workers_ok),
    ("persona-config-workers-delegate", workers_delegate),
    ("persona-config-workers-invalid", workers_invalid),
    ("persona-config-workers-unknown", workers_unknown),
    ("persona-config-plugins", plugins_rest),
    ("persona-config-plugins-on", plugins_on),
    ("persona-config-plugins-declined", plugins_declined),
    ("persona-config-plugins-none", plugins_none),
    (
        "persona-config-plugins-from-server",
        super::skill_scenes::plugin_from_server,
    ),
    ("persona-config-plugins-paired", super::plugin_scenes::rest),
    ("persona-config-plugins-paired-on", super::plugin_scenes::on),
    (
        "persona-config-plugins-paired-refused",
        super::plugin_scenes::refused,
    ),
    (
        "persona-config-plugins-paired-none",
        super::plugin_scenes::none,
    ),
    (
        "persona-config-long-plugins-paired",
        super::plugin_scenes::long,
    ),
];

const SAMPLES: &str = include_str!("../../../fixtures/agent-configuration-v1.5/samples.json");
const TEMPLATES: &str = include_str!("../../../fixtures/flows-phone-v1/templates.json");
const ROSTER: &str = include_str!("../../../fixtures/supervisor-health-v1/list-ok-degraded.jsonl");
const ROLES_PICKED: &str = include_str!("../../../fixtures/worker-roles-v1/computer-pin.json");
pub(crate) const ROLES_DELEGATE: &str =
    include_str!("../../../fixtures/worker-roles-v1/persona-delegate.json");
const ROLES_INVALID: &str = include_str!("../../../fixtures/worker-roles-v1/invalid-pin.json");
const ROLES_UNREAD: &str = include_str!("../../../fixtures/worker-roles-v1/persona-unread.json");
const PLUGINS: &str = include_str!("../../../fixtures/plugin-access-v1/list.json");
const NOTION: &str = "@cortexkit/plugin-notion";
const DRIVE: &str = "@cortexkit/plugin-drive";

/// A pinned `worker.roles` sample's answer, as Prefrontal's route sends it.
pub(crate) fn roles_reply(sample: &str) -> Value {
    let sample: Value = serde_json::from_str(sample).expect("the pinned roles read");
    json!({"result": sample["result"]})
}

fn roles(sample: &str) -> Vec<Contract> {
    worker_roles::roles(&serde_json::to_vec(&roles_reply(sample)).unwrap())
        .expect("the pinned roles decode")
}

pub(crate) fn case(name: &str) -> Value {
    let samples: Value = serde_json::from_str(SAMPLES).expect("the pinned samples read");
    samples[name].clone()
}

pub(crate) fn always_on_groups() -> Value {
    json!([
        {"tag":"prefrontal:board/v1", "title":"Board",
         "summary":"Keeps a board of open work that the person and other Fonsos can see.",
         "tools":[{"name":"board", "in_chat":true}]},
        {"tag":"prefrontal:rooms/v1", "title":"Rooms and meetings",
         "summary":"Talks with other Fonsos and the person in shared rooms and meetings.",
         "tools":[{"name":"room", "in_chat":true}, {"name":"room_wait", "in_chat":false}]}
    ])
}

pub(super) fn tools_read() -> Value {
    let mut reply = case("fresh")["reply"].clone();
    let result = &mut reply["result"];
    let capabilities = result["capabilities"].as_array_mut().unwrap();
    capabilities.retain(|row| row["tag"] == "code.read/v1");
    let others = result["other"]["capabilities"].as_array_mut().unwrap();
    others.truncate(1);
    reply
}

fn show_always_on(s: &mut App, long: bool) {
    let mut reply = tools_read();
    reply["result"]["alwaysOn"] = always_on_groups();
    if long {
        reply["result"]["alwaysOn"][1]["title"] = json!(
            "Conversations and meetings with every Fonso working across this workspace and other workspaces with the person"
        );
    }
    let read = wire::agent_configuration_reply(Ok(reply.to_string().into_bytes())).unwrap();
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    page_with(s, read, false);
}

fn always_on(s: &mut App) {
    show_always_on(s, false);
}

fn always_on_long(s: &mut App) {
    show_always_on(s, true);
}

/// A read the samples record, as Prefrontal's route sends it.
pub(crate) fn sample(name: &str) -> Configuration {
    wire::configuration(&serde_json::to_vec(&case(name)["reply"]).unwrap())
        .expect("the pinned read decodes")
}

/// The details of the sample Alfonso open at its tools, with the sample
/// `read` held for it.
pub(super) fn page(s: &mut App, read: &str) -> String {
    page_with(s, sample(read), false)
}

/// The details of the Alfonso `id` at the page of `tab`, opened first unless
/// they are, for a picture or a test.
pub(crate) fn on_tab(s: &mut App, id: &str, tab: Tab, tx: &mut Tx) {
    if crate::dialog::details::shown_agent(s, tx.window_key()) != Some(id) {
        crate::dialog::details::open(s, id, tx);
    }
    super::pick_tab(s, tab, tx);
}

pub(super) fn page_with(s: &mut App, read: Configuration, long: bool) -> String {
    crate::dialog::details::scenes::start(s, false, long);
    let id = crate::dialog::agent_scenes::agent(s, true);
    opened(s).take_read(&read);
    Shown::apply(&mut s.data.configurations, |held| {
        held.set(&id, Ok(read));
        true
    });
    on_tab(
        s,
        &id,
        alfonso_core::panes::persona_config::Tab::Tools,
        &mut Tx::default(),
    );
    id
}

pub(super) fn opened(s: &mut App) -> &mut Opened {
    let dialog = s.windows.scene_mut().dialog.as_mut();
    dialog
        .and_then(super::page_in_mut)
        .expect("the page is open")
}

fn draft(s: &mut App) -> &mut alfonso_core::panes::persona_config::Draft {
    opened(s).draft.as_mut().expect("the page holds a read")
}

/// From an Alfonso's details: one of Code reading's tools unchecked in its
/// opened list, and Web search turned on, pinned. Two changes, tinted.
fn change(s: &mut App) {
    page(s, "fresh");
    let read = Item::capability("code.read/v1");
    opened(s).opened.insert(read);
    let draft = draft(s);
    draft.toggle_tool("code.read/v1", "outline");
    draft.toggle(&Item::capability("web.search/v1"), false);
    draft.pick_delivery("web.search/v1", Delivery::Pinned);
}

/// Code reading has two modules that could serve it; the other one picked,
/// Save was refused because two tools would share a name, as Prefrontal's
/// sample refuses it.
fn served(s: &mut App) {
    page(s, "fresh");
    let opened = opened(s);
    opened.opened.insert(Item::capability("code.read/v1"));
    let draft = opened.draft.as_mut().unwrap();
    draft.pick_served_by("code.read/v1", "fixture-conflict");
    refuse(opened, Refused::ToolNameClash);
}

/// The page's changes sent and refused with `refused`.
fn refuse(opened: &mut Opened, refused: Refused) {
    let draft = opened.draft.as_mut().unwrap();
    let batch = draft.batch().expect("a change to send");
    let (_, request) = opened
        .save
        .request_batch("agent_00000002", &batch, || "refused".into())
        .expect("nothing else on its way");
    opened.save.start_batch(batch, request.clone());
    opened.save.finish_batch(draft, &request, Err(refused));
}

/// Basal's flow templates, which give a flow the line saying what it does.
pub(super) fn templates(s: &mut App) {
    let catalog: Value = serde_json::from_str(TEMPLATES).expect("the pinned templates read");
    Shown::quiet(&mut s.data.flows).templates =
        Some(alfonso_core::wire::flows::templates(&catalog));
}

/// The page on the tab `tab`.
pub(super) fn show(s: &mut App, tab: Tab) {
    super::pick_tab(s, tab, &mut Tx::default());
}

/// Holds, for the Alfonso `id` whose details are open, an answer to every
/// read about what it is made of: some of each kind on and some off.
pub(in crate::dialog) fn fill(s: &mut App, id: &str) {
    let mut read = super::skill_scenes::read(Some(super::skill_scenes::ordinary()));
    read.autonomy = wire::Autonomy::Inherited;
    let mut list = plugin_list("granted");
    // The pinned list has one plugin on; another keeps it company.
    if let Some(off) = list.iter_mut().find(|plugin| plugin.package == DRIVE) {
        off.state = State::Granted;
    }
    Shown::apply(&mut s.data.configurations, |held| {
        held.set(id, Ok(read));
        true
    });
    hold_roles(s, id, roles(ROLES_DELEGATE));
    hold_plugins(s, id, list);
    catalog_with_plugins(s);
    super::ability_scenes::hold(s, id);
    super::flow_scenes::hold_reads(s, id, 0);
    let read = s
        .data
        .configurations
        .of(id)
        .and_then(|held| held.read.clone())
        .expect("the read just held");
    opened(s).take_read(&read);
}

/// Three changes that wait for Save, on three of the pages.
pub(in crate::dialog) fn change_three(s: &mut App) {
    let draft = draft(s);
    draft.toggle(&Item::capability("web.search/v1"), false);
    let skill = draft
        .read()
        .skill_inventory
        .as_ref()
        .and_then(|inventory| inventory.items.first())
        .map(|skill| skill.id.clone())
        .expect("a skill to change");
    draft.pick_skill(
        &skill,
        alfonso_core::wire::agent_configuration::SkillMode::Pinned,
    );
    let list = plugin_list("granted");
    let mut list = list;
    if let Some(off) = list.iter_mut().find(|plugin| plugin.package == DRIVE) {
        off.state = State::Granted;
    }
    opened(s).switches.toggle(&list, DRIVE);
}

/// An available on-demand kind, with or without the Save confirmation. Set
/// up the configuration read and the confirmation without sending anything.
pub(in crate::dialog) fn daily_check_in(s: &mut App, id: &str, saved: bool) {
    const DAILY: &str = "daily-check-in";
    let mut read = draft(s).read().clone();
    read.listed.flows.push(
        serde_json::from_value(json!({
            "package": DAILY, "title": "Daily check-in", "need": "optional", "checked": !saved,
            "locked": false, "state": "served", "runs": "on_demand",
        }))
        .expect("the picture's automation"),
    );
    if saved {
        let mut draft = alfonso_core::panes::persona_config::Draft::new(read);
        assert!(draft.toggle(&Item::flow(DAILY), false));
        let batch = draft.batch().expect("the check to save");
        let titles = alfonso_core::panes::persona_config::flow_groups::enabled_on_demand(
            &draft,
            &batch,
            &[],
        );
        let opened = opened(s);
        opened.start_save_feedback(titles);
        if let super::Stand::Details { saved, told, .. } = &mut opened.stand {
            *saved = true;
            *told = true;
        }
        read = draft.edited().clone();
    }
    opened(s).take_read(&read);
    use super::flows::{Group, Section, group_part, section_part};
    let flows = &mut opened(s).flows;
    for section in [
        Section::Active,
        Section::Paused,
        Section::Off,
        Section::Attention,
    ] {
        flows.turn(section_part(section));
    }
    flows.turn(group_part(Group::OnDemand));
    Shown::apply(&mut s.data.configurations, |held| {
        held.set(id, Ok(read));
        true
    });
}

/// The flows of a read from before Prefrontal marked how each runs: all
/// under the plain heading, one checked with its template's inputs saved,
/// which the page doesn't show.
fn flows(s: &mut App) {
    page(s, "after_changes");
    // Set after the details dialog's scene setup, which records that Basal
    // has no flow templates; this scene's flow says what it does from them.
    templates(s);
    show(s, Tab::Flows);
}

/// A separate scene covers missing providers. Show all three groups here:
/// only checked, available flows are grouped by how they run.
fn marked(runs: &[(&str, &str)]) -> Configuration {
    let mut reply = case("fresh")["reply"].clone();
    for flow in reply["result"]["flows"].as_array_mut().unwrap() {
        flow["checked"] = json!(true);
        flow["state"] = json!("served");
        let package = flow["package"].as_str().unwrap().to_owned();
        if let Some((_, mark)) = runs.iter().find(|(named, _)| *named == package) {
            flow["runs"] = json!(mark);
        }
    }
    wire::configuration(&serde_json::to_vec(&reply).unwrap()).expect("the marked read decodes")
}

/// Flows under each heading: one set up to run by itself, one the Alfonso
/// starts when needed, and one with no mark, under the plain heading.
fn flow_groups(s: &mut App) {
    page_with(
        s,
        marked(&[("board-tidy", "automatic"), ("remind-at", "on_demand")]),
        false,
    );
    templates(s);
    show(s, Tab::Flows);
}

/// The flow needs modules this computer's roster doesn't list, so it is
/// greyed, says which, and offers to install them.
fn flows_missing(s: &mut App) {
    let mut reply: Value =
        serde_json::from_str(ROSTER.lines().nth(1).expect("a roster reply")).unwrap();
    let mut health = Health::default();
    health.set_roster(Ok(serde_json::from_value(reply["modules"].take()).unwrap()));
    Shown::apply(&mut s.data.health, |held| {
        *held = health;
        true
    });
    page(s, "fresh");
    templates(s);
    show(s, Tab::Flows);
}

/// A read with no flows and no skills at all: the Flows tab says so.
fn nothing(s: &mut App) {
    let mut read = sample("fresh");
    read.listed.flows.clear();
    read.listed.skills.clear();
    if let Some(other) = &mut read.other {
        other.flows.clear();
        other.skills.clear();
    }
    page_with(s, read, false);
    show(s, Tab::Flows);
}

/// From the hire form, before the Alfonso exists: what a fresh hire on the
/// persona would get. The read for a hire leaves out what only a real
/// Alfonso has, such as the revision.
fn new(s: &mut App) {
    crate::dialog::details::scenes::start(s, false, false);
    let id = crate::dialog::agent_scenes::agent(s, true);
    let persona = s
        .data
        .details
        .by_agent
        .get(&id)
        .and_then(|details| details.persona.as_ref())
        .map(|persona| persona.title.clone());
    let mut reply = case("fresh")["reply"].clone();
    reply["result"].as_object_mut().unwrap().remove("revision");
    let read = wire::configuration(&serde_json::to_vec(&reply).unwrap())
        .expect("the read for a hire decodes");
    let name = case("hire_with_configuration")["request"]["params"]["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let window = s.windows.first_id();
    s.open_dialog(
        window,
        Dialog::PersonaConfig(Box::new(Opened::hire(&name, persona, read))),
    );
    debug_assert_eq!(opened(s).mode, Mode::Hire);
}

/// Older Prefrontal builds refuse a save when they can't preserve the new
/// configuration during a move between computers. The draft stays open.
fn saving_waits(s: &mut App) {
    page(s, "fresh");
    let opened = opened(s);
    let draft = opened.draft.as_mut().unwrap();
    draft.toggle(&Item::capability("shell.exec/v1"), false);
    refuse(opened, Refused::WritesUnavailable);
}

/// The page with a change on it after a later read failed: why, with Check
/// again, over rows that stay as they were.
fn read_failed(s: &mut App) {
    let id = page(s, "fresh");
    draft(s).toggle(&Item::capability("shell.exec/v1"), false);
    fail_read(s, &id);
}

/// The page whose first read failed, so it has no rows.
fn first_read_failed(s: &mut App) {
    crate::dialog::details::scenes::start(s, false, false);
    let id = crate::dialog::agent_scenes::agent(s, true);
    on_tab(
        s,
        &id,
        alfonso_core::panes::persona_config::Tab::Tools,
        &mut Tx::default(),
    );
    fail_read(s, &id);
}

pub(super) fn fail_read(s: &mut App, id: &str) {
    Shown::apply(&mut s.data.configurations, |held| {
        held.set(id, Err(super::source::UNUSABLE.to_owned()));
        true
    });
}

/// Long words in every place a name or a title goes, on the Tools tab.
pub(in crate::dialog) fn long(s: &mut App) {
    long_on(s, Tab::Tools);
}

fn long_flows(s: &mut App) {
    long_on(s, Tab::Flows);
}

fn long_workers(s: &mut App) {
    long_on(s, Tab::Workers);
}

fn long_plugins(s: &mut App) {
    long_on(s, Tab::Abilities);
}

/// Long words in every place a name or a title goes, shown on `tab`: the
/// Alfonso's name, which the headings and the lines under them repeat, a
/// capability's title, summary and tools, the modules that could serve it,
/// a flow's title, the name of the role the sidekicks run, and a plugin's
/// name and description. The flow with the long title is
/// marked to run when needed, so its heading names the Alfonso too.
fn long_on(s: &mut App, tab: Tab) {
    let unbroken = |word: &str| word.repeat(3);
    let mut reply = case("fresh")["reply"].clone();
    let result = &mut reply["result"];
    let row = &mut result["capabilities"][1];
    row["title"] = json!(unbroken("ReadingEveryFileAndFolder"));
    row["summary"] = json!("Reads file contents, whole or by line range, ".repeat(4));
    row["candidates"] = json!([unbroken("a-module-with-a-long-id"), "fixture-read"]);
    row["served_by"] = json!(unbroken("a-module-with-a-long-id"));
    row["tools"] = json!([
        {"name": unbroken("a_tool_whose_name_runs_on"), "unticked": false},
        {"name": "outline", "unticked": true},
    ]);
    result["flows"][0]["title"] = json!(unbroken("AFlowWhoseTitleNeverEnds"));
    result["flows"][0]["runs"] = json!("on_demand");
    let read =
        wire::configuration(&serde_json::to_vec(&reply).unwrap()).expect("the long read decodes");
    let id = page_with(s, read, true);
    opened(s).opened.insert(Item::capability("code.read/v1"));
    let mut picked = roles(ROLES_PICKED);
    picked[1].role = Some(worker_roles::Role::Catalog {
        package: format!("@example/{}", unbroken("a-reader-role-whose-name-runs-on")),
        version: "1.0.0".into(),
    });
    hold_roles(s, &id, picked);
    // A plugin whose package name and description run on, switched on so
    // its confirmation line shows too.
    let long = format!("@example/{}", unbroken("a-plugin-whose-name-runs-on"));
    let mut list = plugin_list("granted");
    list.push(Access {
        package: long.clone(),
        state: State::None,
        shared: false,
        title: None,
        record: None,
    });
    hold_plugins(s, &id, list.clone());
    catalog_with_plugins(s);
    if let Some(packages) = &mut s.data.cloud_catalog.packages
        && let Some(notion) = packages.iter().find(|known| known.name == NOTION).cloned()
    {
        packages.push(alfonso_core::wire::cloud_catalog::browse::Package {
            name: long.clone(),
            summary: "Reads and changes records in a service whose description runs on, ".repeat(4),
            ..notion
        });
    }
    opened(s).switches.toggle(&list, &long);
    show(s, tab);
}

fn hold_roles(s: &mut App, agent: &str, roles: Vec<Contract>) {
    Shown::apply(&mut s.data.configurations, |held| {
        held.set_roles(agent, roles);
        true
    });
}

/// The page with the worker roles of a pinned sample.
fn workers(s: &mut App, sample: &str) {
    let id = page(s, "fresh");
    hold_roles(s, &id, roles(sample));
    show(s, Tab::Workers);
}

/// The sidekicks run a role picked for this computer in the Catalog.
fn workers_ok(s: &mut App) {
    workers(s, ROLES_PICKED);
}

/// The sidekicks run a role the Alfonso's persona picked.
fn workers_delegate(s: &mut App) {
    workers(s, ROLES_DELEGATE);
}

/// The role picked for the masons failed its check, so none start.
fn workers_invalid(s: &mut App) {
    workers(s, ROLES_INVALID);
}

/// Prefrontal hasn't read the Alfonso's persona yet: no role is known.
fn workers_unknown(s: &mut App) {
    workers(s, ROLES_UNREAD);
}

/// A pinned `plugin_access.list` reply, as Service Connections' management
/// surface sends it.
pub(crate) fn plugins_reply(case: &str) -> Value {
    let set: Value = serde_json::from_str(PLUGINS).expect("the pinned plugin lists");
    set[case].clone()
}

pub(super) fn plugin_list(case: &str) -> Vec<Access> {
    plugin_access::listed(&serde_json::to_vec(&plugins_reply(case)).unwrap())
        .expect("the pinned plugin list decodes")
}

pub(super) fn hold_plugins(s: &mut App, agent: &str, list: Vec<Access>) {
    Shown::apply(&mut s.data.configurations, |held| {
        held.set_plugins(agent, Ok(list));
        true
    });
}

/// The catalog as a visit to the Catalog place leaves it. The sample's
/// directory gets entries for the two services of the pinned list, whose
/// names are the plugins' titles, and its list a row for the pinned Drive
/// package, which the sample names otherwise.
fn catalog_with_plugins(s: &mut App) {
    crate::panes::catalog::scenes::fill(s);
    let held = &mut *s.data.cloud_catalog;
    if let Some(packages) = &mut held.packages
        && let Some(drive) = packages
            .iter()
            .find(|known| known.name == "@cortexkit/plugin-google-drive")
            .cloned()
    {
        packages.push(alfonso_core::wire::cloud_catalog::browse::Package {
            name: DRIVE.into(),
            ..drive
        });
    }
    held.directory = plugin_directory();
    // The services' own pictures, as the Catalog gives them.
    crate::panes::catalog::sample_logos::hold(s);
}

/// A directory of two services whose entries name a plugin.
fn plugin_directory() -> Directory {
    let entry = |id: &str, name: &str, plugin: &str| {
        json!({
            "id": id, "seq": 1, "status": "active", "state": "listed", "kind": "service",
            "name": name, "summary": "", "plugin": plugin,
            "connect": {"url": format!("https://mcp.{id}.example/mcp"), "auth": {"method": "oauth"}},
        })
    };
    let body = json!({
        "entries": [entry("notion", "Notion", NOTION), entry("google-drive", "Google Drive", DRIVE)],
        "next_cursor": "v1.1",
    })
    .to_string()
    .into_bytes();
    let mut directory = Directory::default();
    let read = directory.read(|_| {
        ready(Ok(Reply {
            status: 200,
            etag: None,
            body: body.clone(),
        }))
    });
    match std::pin::pin!(read).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(read) => read.expect("the scene's directory reads"),
        Poll::Pending => unreachable!("the scene's answer is at hand"),
    }
    directory
}

/// The page with the pinned list `case` of the Alfonso's plugins, the
/// catalog's words for them, and the roles its persona picked. Returns the
/// list.
pub(super) fn plugins(s: &mut App, case: &str) -> Vec<Access> {
    let id = page(s, "fresh");
    hold_roles(s, &id, roles(ROLES_DELEGATE));
    let list = plugin_list(case);
    hold_plugins(s, &id, list.clone());
    catalog_with_plugins(s);
    show(s, Tab::Abilities);
    list
}

/// Two plugins installed, Notion on.
fn plugins_rest(s: &mut App) {
    plugins(s, "granted");
}

/// Google Drive switched on in the draft: Save will ask this computer to
/// confirm.
fn plugins_on(s: &mut App) {
    let list = plugins(s, "granted");
    opened(s).switches.toggle(&list, DRIVE);
}

/// Google Drive was switched on and saved, and the person declined this
/// computer's check: it stays off, and its row says so.
fn plugins_declined(s: &mut App) {
    let list = plugins(s, "granted");
    let switches = &mut opened(s).switches;
    switches.toggle(&list, DRIVE);
    let sent = switches.changes(
        Some(&list),
        alfonso_core::panes::persona_config::plugins::Servers::NONE,
    );
    switches.start(&sent);
    for switch in &sent {
        switches.finish_after(switch, Err(Refusal::Declined), 0);
    }
}

/// No plugin is installed on this computer.
fn plugins_none(s: &mut App) {
    plugins(s, "empty");
}
