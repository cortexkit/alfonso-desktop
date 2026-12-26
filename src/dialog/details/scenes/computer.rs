//! Pictures of moving an Alfonso to another computer, one per state: the
//! Computer row at rest, choosing, refused, each kind of step, too late to
//! stop, done with and without what the person should know, stopped, a stop
//! that got stuck, and the rail's line. They are set by hand from Entorhinal's
//! pinned samples (`fixtures/agent-move-v1`), renamed for these scenes, and
//! never press a write.

use alfonso_core::model::Moving;
use alfonso_core::panes::details_dialog::Page;
use alfonso_core::panes::details_dialog::computer::{Follow, Picker};
use alfonso_core::wire::agent_move::{self as wire, Hold, Move};
use alfonso_core::wire::archive::{TargetReason, Targets};
use alfonso_core::wire::computers;
use alfonso_core::wire::health::ModuleNames;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use crate::Scene;
use crate::state::{App, SCENE};

pub(crate) const SCENES: &[Scene] = &[
    ("computer-move-rest", rest),
    ("computer-move-pick", pick),
    ("computer-move-away", away),
    ("computer-move-waits", waits),
    ("computer-move-named-here", named_here),
    ("computer-move-busy", busy),
    ("computer-move-unread", unread),
    ("computer-move-running", running),
    ("computer-move-waiting", waiting),
    ("computer-move-retrying", |s| {
        moving(s, "status-lease-acquiring", |record| {
            record.hold.as_mut().unwrap().module_id = Some("prefrontal".into());
        });
    }),
    ("computer-move-late", late),
    ("computer-move-done", done),
    ("computer-move-losses", losses),
    ("computer-move-unenforced", unenforced),
    ("computer-move-stopped", stopped),
    ("computer-move-stuck", stuck),
    ("computer-move-long", long),
    ("computer-move-long-moving", long_moving),
    ("computer-move-rail", rail),
];

const SETS: [&str; 4] = [
    include_str!("../../../../fixtures/agent-move-v1/admission.json"),
    include_str!("../../../../fixtures/agent-move-v1/progress.json"),
    include_str!("../../../../fixtures/agent-move-v1/outcomes.json"),
    include_str!("../../../../fixtures/agent-move-v1/participant-refused.json"),
];

/// This computer and the one the move goes to, by member id.
const HERE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const TEST_VM: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

/// Entorhinal's recorded case called `name`.
pub(crate) fn case(name: &str) -> Value {
    SETS.iter()
        .flat_map(|set| serde_json::from_str::<Vec<Value>>(set).expect("a sample set"))
        .find(|case| case["case"] == name)
        .unwrap_or_else(|| panic!("no case {name}"))
}

/// What the call returns for a recorded case: its bytes, or its refusal.
pub(crate) fn answer(name: &str) -> Result<Vec<u8>, CallError> {
    let case = case(name);
    let bytes = case["reply_bytes"].as_str().unwrap().as_bytes().to_vec();
    if case["outcome"] == "error" {
        Err(CallError::Module(serde_json::from_slice(&bytes).unwrap()))
    } else {
        Ok(bytes)
    }
}

/// A recorded move named for these scenes: to Test VM, for `agent`.
pub(crate) fn record(name: &str, agent: &str) -> Move {
    let mut record = match wire::status_reply(answer(name)) {
        Ok(record) => record,
        Err(_) => wire::abort_reply(answer(name)).expect("a recorded move"),
    };
    record.agent_id = agent.into();
    record.peer_name = Some("Test VM".into());
    record
}

/// Entorhinal's list of computers: Test VM can take the Alfonso, and a
/// MacBook Air whose memory module reads an older form can't yet.
pub(crate) fn targets(agent: &str, long: bool) -> Targets {
    let (vm, air) = if long {
        (
            "A computer with an unusually long name for its tile".to_owned(),
            "AnotherComputerWhoseNameRunsOnWithoutAnyBreak".repeat(2),
        )
    } else {
        ("Test VM".into(), "MacBook Air".into())
    };
    serde_json::from_value(json!({"agent_id": agent, "targets": [
        {"box": HERE, "can_take": true, "name": "mac-garden", "reasons": [], "record_written_at": 700},
        {"box": TEST_VM, "can_take": true, "name": vm, "reasons": [], "record_written_at": 700},
        {"box": "c".repeat(32), "can_take": false, "name": air, "reasons": [
            {"kind": "version_pair_untested", "module": "magic-context", "ref_kind": "agent",
             "writes": "magic-context/v3", "reads": ["magic-context/v2"]},
        ], "record_written_at": 700},
    ]}))
    .expect("targets")
}

/// The details dialog of Clio, held on mac-garden, with the modules'
/// names as the catalog gives them.
fn begin(s: &mut App, long: bool) -> String {
    let id = super::harness::begin(s, long);
    if let Some(place) = s
        .model
        .agents
        .iter_mut()
        .find(|agent| agent.id == id)
        .and_then(|agent| agent.place.as_mut())
    {
        place.holder_box = Some(HERE.into());
        place.holder_name = Some("mac-garden".into());
    }
    s.data.apply_module_names(ModuleNames::from_catalog(
        &serde_json::from_value(json!({"op":"catalog.list","generation":1,"modules":[
            {"module_id":"magic-context","display_name":"Magic Context","roles":[],"control_ops":[]},
            {"module_id":"colliculus","display_name":"Voice & Media","roles":[],"control_ops":[]},
        ]}))
        .expect("module names"),
    ));
    id
}

fn follow(s: &mut App, record: Move) {
    let opened = super::super::opened_mut(s, SCENE).unwrap();
    opened.computer = Follow::showing(record);
}

fn moving(s: &mut App, name: &str, change: impl FnOnce(&mut Move)) -> String {
    let id = begin(s, false);
    let mut record = record(name, &id);
    change(&mut record);
    follow(s, record);
    id
}

/// Agents and Projects has no name for the computer the Fonso may move to, and
/// Connected Devices does.
pub(crate) fn named_here(s: &mut App) {
    use crate::source::moved_away::BIRCH;
    let id = begin(s, false);
    s.data.scene_birch(Some(BIRCH[2]));
    let list = json!({"agent_id": id, "targets": [
        {"box": BIRCH[0], "can_take": true, "name": null, "reasons": [], "record_written_at": 700},
    ]});
    let opened = super::super::opened_mut(s, SCENE).unwrap();
    let list = serde_json::from_value(list).expect("a list of computers");
    opened.computer.listed(Ok(list));
    opened.change_page(Page::Computer(Picker::default()));
}

fn choosing(s: &mut App, long: bool) -> String {
    let id = begin(s, long);
    let opened = super::super::opened_mut(s, SCENE).unwrap();
    opened.computer.listed(Ok(targets(&id, long)));
    opened.change_page(Page::Computer(Picker::default()));
    id
}

fn rest(s: &mut App) {
    begin(s, false);
}

pub(crate) fn pick(s: &mut App) {
    choosing(s, false);
}

/// Test VM is picked while it is off: its tile and the line over the button
/// say what a move there means.
fn away(s: &mut App) {
    choosing(s, false);
    connection(s, "closed:not_running");
}

/// Test VM can take the Alfonso and doesn't run Voice & Media, whose part
/// waits there.
fn waits(s: &mut App) {
    let id = choosing(s, false);
    let mut listed = targets(&id, false);
    listed.targets[1]
        .reasons
        .push(TargetReason::WaitsForModule {
            module: "colliculus".into(),
        });
    super::super::opened_mut(s, SCENE)
        .unwrap()
        .computer
        .listed(Ok(listed));
}

/// What Connected Devices last said of its connection to Test VM, last heard
/// from three hours ago. The app has a link to it either way.
pub(crate) fn connection(s: &mut App, tunnel: &str) {
    const PAIRED: &str = "5ce5ce5ce5ce5ce5ce5ce5ce5ce5ce01";
    s.data.links.scene(&[(PAIRED, TEST_VM, true)]);
    let inventory = json!({
        "self": {"fingerprint": "5ce5ce5ce5ce5ce5ce5ce5ce5ce5ce02", "account_name": "mac-garden"},
        "devices": [{
            "fingerprint": PAIRED, "device_class": "computer", "name": "Test VM",
            "platform": "linux", "trust": "verified", "tunnel": tunnel,
            "last_seen_unix_ms": s.model.now - 3 * 3_600_000,
        }],
    });
    let (inventory, _) = computers::inventory(inventory.to_string().as_bytes()).expect("inventory");
    s.data.computers.inventory = Some(inventory);
}

fn long(s: &mut App) {
    choosing(s, true);
}

/// A start Entorhinal refused: the chat was writing a reply.
fn busy(s: &mut App) {
    let id = choosing(s, false);
    let tiles = {
        let opened = super::super::opened(s, SCENE).unwrap();
        super::super::computer::tiles(s, opened)
    };
    let opened = super::super::opened_mut(s, SCENE).unwrap();
    let Page::Computer(picker) = &mut opened.page else {
        return;
    };
    let (_, req) = picker
        .request(&opened.computer, &id, &tiles, || "scene".into())
        .expect("a start");
    picker.start(&mut opened.computer, &req, "Test VM");
    opened.computer.started(
        Some(picker),
        wire::start_reply(answer("participant-run-active")),
    );
}

/// The list of computers couldn't be read.
fn unread(s: &mut App) {
    begin(s, false);
    let opened = super::super::opened_mut(s, SCENE).unwrap();
    opened.computer.listed(Err(wire::Failure::Unanswered));
    opened.change_page(Page::Computer(Picker::default()));
}

pub(crate) fn running(s: &mut App) {
    moving(s, "status-published", |_| {});
}

/// Test VM can't be reached, so the step waits.
fn waiting(s: &mut App) {
    moving(s, "status-published", |record| {
        record.hold = Some(Hold {
            code: "door_unavailable".into(),
            module_id: None,
        });
    });
}

/// Test VM holds the Alfonso already: too late to stop.
fn late(s: &mut App) {
    let id = moving(s, "status-published", |_| {});
    held_elsewhere(s, &id);
}

fn held_elsewhere(s: &mut App, id: &str) {
    if let Some(place) = s
        .model
        .agents
        .iter_mut()
        .find(|agent| agent.id == id)
        .and_then(|agent| agent.place.as_mut())
    {
        place.status = "held_elsewhere".into();
        place.holder_box = Some(TEST_VM.into());
        place.holder_name = Some("Test VM".into());
    }
}

fn done(s: &mut App) {
    let id = moving(s, "status-released-unenforced", |record| {
        record.warnings.clear();
    });
    held_elsewhere(s, &id);
}

/// Test VM doesn't run Voice & Media, so its part stayed here.
fn losses(s: &mut App) {
    let id = moving(s, "status-released-with-losses", |record| {
        for loss in &mut record.losses {
            loss.participant = "colliculus".into();
        }
    });
    held_elsewhere(s, &id);
}

/// Magic Context here couldn't lock its old copy: the finished move shows
/// no notice about it.
fn unenforced(s: &mut App) {
    let id = moving(s, "status-released-unenforced", |record| {
        for warning in &mut record.warnings {
            warning.module_id = Some("magic-context".into());
        }
    });
    held_elsewhere(s, &id);
}

fn stopped(s: &mut App) {
    moving(s, "status-aborted", |_| {});
}

/// Magic Context wouldn't undo its part, so stopping is stuck.
fn stuck(s: &mut App) {
    moving(s, "status-abort-stuck", |record| {
        if let Some(hold) = &mut record.hold {
            hold.module_id = Some("magic-context".into());
        }
    });
}

/// A move with long names wherever one goes.
fn long_moving(s: &mut App) {
    let id = begin(s, true);
    let mut record = record("status-published", &id);
    record.peer_name = Some("AnotherComputerWhoseNameRunsOnWithoutAnyBreak".repeat(2));
    follow(s, record);
}

/// The rail while Clio leaves for Test VM, with no dialog over it.
fn rail(s: &mut App) {
    let id = moving(s, "status-published", |_| {});
    if let Some(place) = s
        .model
        .agents
        .iter_mut()
        .find(|agent| agent.id == id)
        .and_then(|agent| agent.place.as_mut())
    {
        place.moving = Some(Moving {
            side: "source".into(),
            peer: None,
            peer_name: Some("Test VM".into()),
        });
    }
    s.close_dialog(SCENE);
}
