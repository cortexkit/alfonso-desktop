//! Disconnected archive screens built from recorded locations and file replies.

use alfonso_core::{
    model::Place,
    wire::archive::{Listing, Stage, Status, Targets},
};
use serde_json::{Value, json};

use super::*;
use crate::dialog::agent_scenes::value;
use crate::source::archive_fleet::{Import, Track, Write};

const PLACES: &str = include_str!("../../../fixtures/agent-sessions-v1/where-many-archived.json");
const ACCOUNT: &str =
    include_str!("../../../fixtures/engram-archive-v1/list-account-archives.json");
pub(super) const ROUNDTRIP: &str =
    include_str!("../../../fixtures/agent-archive-v1/roundtrip.json");
pub(super) const WRONG: &str =
    include_str!("../../../fixtures/engram-archive-v1/ticket-wrong-password.json");
pub(super) const IN_USE: &str =
    include_str!("../../../fixtures/engram-archive-v1/delete-in-use.json");
const FAILED: &str = include_str!("../../../fixtures/agent-archive-v1/restore-failures.json");
const NOVEMBER_30: i64 = 1_795_996_800_000;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("fleet-archived", |s| {
        seed(s);
    }),
    ("fleet-archived-picked", |s| {
        let data = seed(s);
        pick(s, &data.account);
    }),
    ("fleet-archive-unread", unread),
    ("fleet-archived-delete-held", held),
    ("fleet-archived-delete-refused", delete_refused),
    ("restore-ready", |s| ready(s, Mode::Ready)),
    ("restore-different-runner", |s| ready(s, Mode::Runner)),
    ("restore-version-untested", |s| ready(s, Mode::Version)),
    ("restore-older-file", |s| ready(s, Mode::Old)),
    ("restore-locked", |s| locked(s, false)),
    ("restore-wrong-password", |s| locked(s, true)),
    ("restore-progress-checking", |s| {
        progress(
            s,
            |stage| matches!(stage, Stage::Checking { .. }),
            ROUNDTRIP,
        )
    }),
    ("restore-progress-importing", |s| {
        progress(
            s,
            |stage| matches!(stage, Stage::Importing { .. }),
            ROUNDTRIP,
        )
    }),
    ("restore-done", |s| {
        progress(s, |stage| matches!(stage, Stage::Done), ROUNDTRIP)
    }),
    ("restore-failed", |s| {
        progress(
            s,
            |stage| matches!(stage, Stage::Failed { code, .. } if code != "archive_ticket_unknown" && code != "cancelled"),
            FAILED,
        )
    }),
    ("restore-open-picked-file", picked_file),
    ("restore-long", long),
];

pub(super) struct Seeds {
    pub(super) account: String,
    pub(super) password: String,
    pub(super) elsewhere: String,
    pub(super) agent: String,
}

pub(super) fn seed(s: &mut App) -> Seeds {
    let rows = value(PLACES);
    let original = &rows[0]["reply"]["result"]["agents"][0];
    let mut listing: Listing = wire::body(value(ACCOUNT)["reply"].to_string().as_bytes()).unwrap();
    listing.archives.truncate(2);
    let elsewhere = "archive-elsewhere".to_owned();
    let result = Seeds {
        account: listing.archives[0].archive_id.clone(),
        password: listing.archives[1].archive_id.clone(),
        elsewhere,
        agent: s.model.agents[0].id.clone(),
    };
    s.show_page("Fleet");
    s.model.agents.truncate(3);
    let archives = [&result.account, &result.password, &result.elsewhere];
    for (i, agent) in s.model.agents.iter_mut().enumerate() {
        agent.name = ["Clio", "Celia", "Milo"][i].into();
        agent.harness = "opencode".into();
        let mut row = original.clone();
        row["agent_id"] = json!(agent.id);
        row["archive_id"] = json!(archives[i]);
        if i != 1 {
            row["archived_on_name"] = json!("mac-garden");
        }
        agent.place = Some(serde_json::from_value(row).unwrap());
    }
    let first = &mut listing.archives[0];
    first.created_at = NOVEMBER_30;
    first.size = 218_000_000;
    let label = first.label.as_mut().unwrap();
    label.name = "Clio".into();
    label.agent_id = result.agent.clone();
    label.computer_name = "mac-garden".into();
    listing.archives[1].created_at = NOVEMBER_30;
    listing.archives[1].size = first_size();
    listing.archives[1].spent = false;
    *s.data.this_computer = Some("Test VM".into());
    s.data.archive_fleet.listing = Some(listing);
    result
}

fn first_size() -> u64 {
    218_000_000
}

pub(super) fn pane(s: &App) -> u64 {
    s.shown_panes(s.windows.first_id())
        .into_iter()
        .find(|&(_, component)| component == crate::views::Component::Fleet)
        .unwrap()
        .0
}

fn pick(s: &mut App, file: &str) {
    crate::panes::fleet::archived::pick_recording(s, pane(s), file);
}

/// Fleet while the archive files on this computer couldn't be read, with a
/// Fonso known to be archived beside two at work.
fn unread(s: &mut App) {
    seed(s);
    for agent in s.model.agents.iter_mut().skip(1) {
        agent.place = None;
    }
    s.data.archive_fleet.seed_unread();
}

fn held(s: &mut App) {
    let seeds = seed(s);
    pick(s, &seeds.account);
    s.data.archive_fleet.delete_preview = Some(seeds.account);
}

fn delete_refused(s: &mut App) {
    let seeds = seed(s);
    pick(s, &seeds.account);
    let refused =
        wire::body::<wire::Deleted>(value(IN_USE)["reply"].to_string().as_bytes()).unwrap_err();
    s.data
        .archive_fleet
        .deletes
        .insert(seeds.account, Write::Failed(refused));
}

#[derive(Clone, Copy)]
enum Mode {
    Ready,
    Runner,
    Version,
    Old,
}

fn ready(s: &mut App, mode: Mode) {
    let seeds = seed(s);
    let trace = value(ROUNDTRIP);
    let mut targets: Targets = recorded(&trace, "agent.archive_targets", |_| true);
    targets.agent_id = seeds.agent.clone();
    targets.targets[0].name = Some("mac-garden".into());
    let local = match mode {
        Mode::Ready | Mode::Old => 1,
        Mode::Runner | Mode::Version => 2,
    };
    targets.targets[local].name = Some("Test VM".into());
    if matches!(mode, Mode::Runner) {
        targets.targets[local]
            .reasons
            .retain(|reason| matches!(reason, wire::TargetReason::DifferentRunner { .. }));
    }
    let mut active = s.model.agents[2].clone();
    active.id = "another-active-alfonso".into();
    active.name = "Sam".into();
    active.place = Some(Place {
        agent_id: active.id.clone(),
        status: "held_here".into(),
        holder_box: Some(targets.targets[local].box_id.clone()),
        holder_name: None,
        archive_id: None,
        archived_on: None,
        archived_on_name: None,
        stale: false,
        moving: None,
    });
    s.model.agents.push(active);
    let mut file = source::local_file(s, &seeds.account).unwrap().clone();
    if matches!(mode, Mode::Old) {
        file.spent = true;
    }
    ensure_restore(s, file);
    s.data
        .archive_fleet
        .restores
        .get_mut(&seeds.account)
        .unwrap()
        .start = RestoreStart::Ready;
    s.data
        .archive_fleet
        .restores
        .get_mut(&seeds.account)
        .unwrap()
        .targets = Some(Ok(targets));
    s.open_dialog(
        s.windows.first_id(),
        Dialog::Restore(Box::new(Opened::new(Input::File(seeds.account)))),
    );
}

pub(super) fn recorded<T: serde::de::DeserializeOwned>(
    trace: &Value,
    op: &str,
    take: impl Fn(&Value) -> bool,
) -> T {
    trace
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["op"] == op && take(&row["reply"]))
        .find_map(|row| wire::body::<T>(row["reply"].to_string().as_bytes()).ok())
        .unwrap()
}

fn locked(s: &mut App, wrong: bool) {
    let seeds = seed(s);
    s.model.agents[1].place = None;
    let file = source::local_file(s, &seeds.password).unwrap().clone();
    ensure_restore(s, file);
    s.data
        .archive_fleet
        .restores
        .get_mut(&seeds.password)
        .unwrap()
        .start = RestoreStart::Ready;
    if wrong {
        let error = wire::body::<wire::RestoreTicket>(value(WRONG)["reply"].to_string().as_bytes())
            .unwrap_err();
        s.data
            .archive_fleet
            .restores
            .get_mut(&seeds.password)
            .unwrap()
            .error = Some(error);
    }
    // Screenshots never hold even a dummy password in the secure editor.
    s.open_dialog(
        s.windows.first_id(),
        Dialog::Restore(Box::new(Opened::new(Input::File(seeds.password)))),
    );
}

fn progress(s: &mut App, check: fn(&Stage) -> bool, trace: &str) {
    ready(s, Mode::Ready);
    let Input::File(file) = &opened(s, s.windows.first_id()).unwrap().input else {
        unreachable!()
    };
    let file = file.clone();
    let trace = value(trace);
    let status: Status = recorded(&trace, "agent.restore_status", |reply| {
        wire::body::<Status>(reply.to_string().as_bytes()).is_ok_and(|status| check(&status.state))
    });
    let agent = s.data.archive_fleet.restores[&file]
        .label
        .as_ref()
        .unwrap()
        .agent_id
        .clone();
    s.data.archive_fleet.restores.get_mut(&file).unwrap().start =
        RestoreStart::Tracking(Box::new(Track::new(status.cut_id.clone(), agent.clone())));
    for mut row in trace
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["op"] == "agent.restore_status")
        .filter_map(|row| wire::body::<Status>(row["reply"].to_string().as_bytes()).ok())
        .filter(|row| row.cut_id == status.cut_id)
    {
        let last = row == status;
        row.agent_id.clone_from(&agent);
        source::frame(&mut s.data, &file, row);
        if last {
            break;
        }
    }
}

fn picked_file(s: &mut App) {
    seed(s);
    let key = "picked-scene-file".to_owned();
    s.data.archive_fleet.import = Some(Import {
        key: key.clone(),
        name: "Clio.alfonso".into(),
        state: ImportState::picked(&key, vec![0_u8; 434]),
    });
    s.open_dialog(
        s.windows.first_id(),
        Dialog::Restore(Box::new(Opened::new(Input::Import(key)))),
    );
}

fn long(s: &mut App) {
    ready(s, Mode::Version);
    let Input::File(file) = &opened(s, s.windows.first_id()).unwrap().input else {
        unreachable!()
    };
    let file = file.clone();
    let restore = s.data.archive_fleet.restores.get_mut(&file).unwrap();
    restore.label.as_mut().unwrap().name =
        "AnAlfonsoWithAnUnbrokenNameLongerThanTheWholeWidthOfItsArchiveCard".into();
    restore.origin_name =
        Some("AComputerWithAVeryLongUnbrokenNameThatDoesNotIdentifyItsCurrentFileHolder".into());
    if let Some(Ok(targets)) = &mut restore.targets {
        targets.targets[0].name =
            Some("AComputerThatCanBringBackThisAlfonsoWithAnUnbrokenName".into());
    }
}
