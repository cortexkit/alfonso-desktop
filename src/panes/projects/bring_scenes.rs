//! Pictures of Bring files on phrasebook's page, one per state of the review:
//! the page with "Bring files…" and with a pair brought through before; the
//! review of Workshop's folder into this computer's, its list of folders, the
//! question before a backup (of both of Workshop's folders, and of a lone
//! folder not known to be Git), the backup's receipt, the preview, a list of
//! its names, the copy's result, the review of a saved pair (Workshop sharing
//! and away), a backup no longer kept, a copy with no reply, and a receiving
//! computer outside the source's backup account.
//!
//! This computer is Studio. Workshop, a Windows computer, is paired and
//! reachable unless a picture says it is away; Laptop is paired but away. The
//! directory is the recorded `project-computers-v1.1` reply. engram's answers
//! are the recorded `engram-project-files-v1` samples, with the picture's own
//! computers, backup ids and paths put in, and a second folder added to the
//! backup's receipt in the shape of its first. Each review is answered by the
//! same rules the poll applies to a read's answer, and each write by the same
//! record the press makes: the pictures have no connection, so nothing is read,
//! sent or pressed.

use alfonso_core::model::Place as Held;
use alfonso_core::panes::project_transfer::{self as transfer, Kind, NewWrite, Place};
use alfonso_core::wire::computers::{Device, Inventory};
use alfonso_core::wire::paired_approval::PairingFacts;
use alfonso_core::wire::project_files::List;
use alfonso_core::wire::projects::{Listing, computers as directory};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::bring::{Side, Step as Part};
use super::scenes::{CK, MC, NOTES};
use super::*;
use crate::shown::Shown;
use crate::source::project_files as files;

const COMPUTERS: &str = include_str!("../../../fixtures/project-computers-v1/fleet-v1.1.json");
const ENGRAM: &str = include_str!("../../../fixtures/engram-project-files-v1/replies.json");

/// Each computer's machine id. Studio's is the one the recorded directory
/// gives this computer.
const STUDIO: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const WORKSHOP: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const LAPTOP: &str = "cccccccccccccccccccccccccccccccc";
/// The pairings' fingerprints: only the key into the paired links.
const WORKSHOP_PAIRING: &str = "workshop-pairing";
const LAPTOP_PAIRING: &str = "laptop-pairing";
/// Studio's and Workshop's ids in their one backup account.
const STUDIO_BACKUP: &str = "00000000000000000000000000000001";
const WORKSHOP_BACKUP: &str = "00000000000000000000000000000002";

/// phrasebook's folder on Studio, as this computer's list of projects
/// names it.
const STUDIO_MC: &str = "~/Work/Projects/phrasebook";
/// The Bakehouse workspace's folder on Workshop, and phrasebook's two.
const WORKSHOP_CK: &str = r"D:\Work\Projects";
const WORKSHOP_MC: &str = r"D:\Work\Projects\phrasebook";
const WORKSHOP_DOCS: &str = r"D:\Work\Projects\phrasebook-docs";
/// When Workshop's folder was last brought into Studio's: 12 Dec 2025,
/// 14:32 UTC, the sample window's time zone.
const LAST_COPIED: i64 = 1_765_549_920_000;

/// Registered in `scene_table.rs`. Each listed scene draws the state its name
/// names, and `bring-entry` draws the projects page itself, with "Bring
/// files…". Every one needs `--sample`: without it the window is the person's
/// own, and only the Projects page is shown, with nothing made up.
pub(crate) const BRING_SCENES: &[crate::Scene] = &[
    ("bring-entry", |s| offline(s, entry)),
    ("bring-choose", |s| offline(s, choose)),
    ("bring-folders", |s| offline(s, folders)),
    ("bring-backup", |s| offline(s, backup)),
    ("bring-plain", |s| offline(s, plain)),
    ("bring-point", |s| offline(s, point)),
    ("bring-preview", |s| offline(s, previewed)),
    ("bring-both", |s| offline(s, both)),
    ("bring-result", |s| offline(s, result)),
    ("bring-saved", |s| offline(s, saved)),
    ("bring-again", |s| offline(s, again)),
    ("bring-away", |s| offline(s, away)),
    ("bring-expired", |s| offline(s, expired)),
    ("bring-lost", |s| offline(s, lost)),
    ("bring-unavailable", |s| offline(s, unavailable)),
];

/// Sets up the picture `scene` in the sample window only. A window run
/// without `--sample` reads the person's own fleet: it shows the Projects
/// page and gets no made-up computers, folders, reviews or writes.
fn offline(s: &mut App, scene: fn(&mut App)) {
    if s.run().uses_sample_data() && s.sample() && s.live.is_none() {
        scene(s);
    } else {
        s.show_view_keyed(rules::TITLE);
    }
}

/// phrasebook's page: its two folders here and on Workshop, Laptop
/// away, and "Bring files…" beside its folders.
fn entry(s: &mut App) {
    page(s, Workshop::Both);
}

/// The review of Workshop's phrasebook folder into Studio's, once
/// Studio's backup account has named Workshop.
fn choose(s: &mut App) {
    page(s, Workshop::Both);
    open(s, false, roster(true));
}

/// The review's list of folders to copy from, Workshop's picked.
fn folders(s: &mut App) {
    choose(s);
    review(s, |_, bring| {
        bring.step = Part::Folders {
            side: Side::From,
            picked: workshop_folder(),
        };
    });
}

/// The question before a backup of both of phrasebook's folders on
/// Workshop.
fn backup(s: &mut App) {
    choose(s);
    review(s, |_, bring| bring.step = Part::Backup);
}

/// The same question where Workshop holds one folder of phrasebook, not
/// known to be a Git checkout.
fn plain(s: &mut App) {
    page(s, Workshop::One);
    open(s, false, roster(true));
    review(s, |_, bring| bring.step = Part::Backup);
}

/// The receipt of the backup the review made on Workshop: the review keeps
/// that backup, so its next preview is of it rather than of the latest.
fn point(s: &mut App) {
    choose(s);
    review(s, |s, bring| {
        let new = bring
            .review
            .run_write(&actions::transfer_computers(s, MC, &[]));
        if let Some(new) = new {
            write(
                s,
                bring,
                new,
                Ok(sample_bytes("project-run-paired-desktop", ran)),
            );
        }
    });
}

/// The preview of Workshop's latest backup.
fn previewed(s: &mut App) {
    choose(s);
    review(s, |_, bring| preview(bring));
}

/// The names the preview would keep both versions of.
fn both(s: &mut App) {
    previewed(s);
    review(s, |_, bring| bring.step = Part::Names(List::Conflicts));
}

/// What the copy of the previewed backup brought.
fn result(s: &mut App) {
    previewed(s);
    bring_with(
        s,
        Ok(sample_bytes("bring", |reply| {
            named_for_workshop(&mut reply["result"]["conflicts"]);
        })),
    );
}

/// phrasebook's page with the pair Studio brought Workshop's folder
/// through before, and its own "Refresh from Workshop…".
fn saved(s: &mut App) {
    page(s, Workshop::Both);
    saved_pair(s);
}

/// The review of that pair, Workshop sharing its folder.
fn again(s: &mut App) {
    saved(s);
    open(s, true, roster(true));
}

/// The review of that pair while Workshop is away.
fn away(s: &mut App) {
    page(s, Workshop::Away);
    saved_pair(s);
    open(s, true, roster(true));
}

/// The copy of the previewed backup, refused: Workshop no longer keeps that
/// backup.
fn expired(s: &mut App) {
    previewed(s);
    bring_with(s, Err(refusal("bring-generation-unavailable")));
}

/// The copy of the previewed backup, whose answer couldn't be read: Studio
/// may have made it.
fn lost(s: &mut App) {
    previewed(s);
    bring_with(s, Ok(b"{}".to_vec()));
}

/// The review once Studio's backup account names no computer as Workshop:
/// its only other row has no machine.
fn unavailable(s: &mut App) {
    page(s, Workshop::Both);
    open(s, false, roster(false));
}

/// How Workshop stands in a picture.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Workshop {
    /// Reachable, holding both of phrasebook's folders.
    Both,
    /// Reachable, holding phrasebook's own folder only, with no Git
    /// remote known for it.
    One,
    /// Paired, but its link hasn't answered.
    Away,
}

/// phrasebook's page as a window's first reads would give it: this
/// computer's name, its pairings and their names, its directory of
/// computers, Workshop's listing while it answers, and where each of the
/// project's Alfonsos is held.
fn page(s: &mut App, workshop: Workshop) {
    super::scene(s, "project");
    let reachable = workshop != Workshop::Away;
    inventory(s, reachable);
    let listings = match workshop {
        Workshop::Both => vec![(WORKSHOP.to_owned(), workshop_listing(true))],
        Workshop::One => vec![(WORKSHOP.to_owned(), workshop_listing(false))],
        Workshop::Away => Vec::new(),
    };
    let paired = [
        (WORKSHOP_PAIRING, WORKSHOP, reachable),
        (LAPTOP_PAIRING, LAPTOP, false),
    ];
    crate::source::project_computers::scene(s, locations(), &paired, listings);
    if reachable {
        pairing(s);
    }
    for (name, machine) in [("Mae", STUDIO), ("Maeve", WORKSHOP), ("Maja", WORKSHOP)] {
        if let Some(agent) = fleet_id(s, name) {
            held(s, &agent, machine);
        }
    }
}

/// This computer's name, Studio, and each paired computer's name, as the
/// local inventory of computers gives them; Laptop's link is dormant, and
/// Workshop's too when it is away.
fn inventory(s: &mut App, workshop_reachable: bool) {
    let pairings = [
        (WORKSHOP_PAIRING, workshop_reachable, "Workshop"),
        (LAPTOP_PAIRING, false, "Laptop"),
    ];
    let inventory = s.data.computers.inventory.get_or_insert_with(|| Inventory {
        fingerprint: None,
        name: None,
        devices: Vec::new(),
        unpaired_hub: None,
        local_network_refused: false,
        ..Inventory::default()
    });
    inventory.name = Some("Studio".into());
    inventory
        .devices
        .retain(|device| !pairings.iter().any(|(id, ..)| *id == device.fingerprint));
    inventory.devices.extend(
        pairings
            .iter()
            .map(|&(fingerprint, reachable, name)| Device {
                fingerprint: fingerprint.into(),
                name: Some(name.into()),
                platform: None,
                class: "computer".into(),
                trust: None,
                tunnel: if reachable { "established" } else { "dormant" }.into(),
                carrier: None,
                last_seen: None,
                shares: None,
                remote_pairing: None,
                vault_held: None,
                pairing_release_build: None,
                proof: None,
                hub_conflict: None,
                ..Device::default()
            }),
    );
}

/// This computer's directory: Studio, Workshop and Laptop each hold a
/// folder of phrasebook, and the Bakehouse workspace; Studio holds the
/// other projects with folders, and Studio and Workshop hold Side projects.
fn locations() -> directory::Locations {
    let rows: Vec<Value> = serde_json::from_str(COMPUTERS).expect("the recorded directory");
    let mut reply = rows[0]["reply"].clone();
    let holder = |machine: &str, name: &str| json!({"machine": machine, "name": name, "rootKeys": [], "unkeyed": true});
    let member = |machine: &str, name: &str| json!({"machine": machine, "name": name});
    reply["result"]["thisComputer"] = json!(STUDIO);
    reply["result"]["projects"] = json!([
        {"projectId": MC, "computers": [
            holder(STUDIO, "Studio"), holder(WORKSHOP, "Workshop"), holder(LAPTOP, "Laptop"),
        ]},
        {"projectId": "occi", "computers": [holder(STUDIO, "Studio")]},
        {"projectId": NOTES, "computers": [holder(STUDIO, "Studio")]},
    ]);
    reply["result"]["workspaces"] = json!([
        {"workspaceId": CK, "computers": [
            member(STUDIO, "Studio"), member(WORKSHOP, "Workshop"), member(LAPTOP, "Laptop"),
        ]},
        {"workspaceId": "side", "computers": [member(STUDIO, "Studio"), member(WORKSHOP, "Workshop")]},
    ]);
    let bytes = serde_json::to_vec(&reply).expect("a directory reply");
    directory::locations(&bytes).expect("the recorded directory's shape")
}

/// Workshop's own list: the Bakehouse workspace in its Projects folder,
/// with phrasebook's folder approved there and, when `docs`, its docs
/// folder too; and Side projects with no folder. A paired computer's list
/// names no Git remotes.
fn workshop_listing(docs: bool) -> Listing {
    let roots: &[&str] = if docs {
        &[WORKSHOP_MC, WORKSHOP_DOCS]
    } else {
        &[WORKSHOP_MC]
    };
    let records: Vec<Value> = roots
        .iter()
        .map(|root| json!({"root": root, "approval": {"state": "approved"}}))
        .collect();
    serde_json::from_value(json!({
        "workspaces": [
            {"workspaceId": CK, "name": "Bakehouse", "root": WORKSHOP_CK},
            {"workspaceId": "side", "name": "Side projects", "root": null},
        ],
        "projects": [{
            "projectId": MC, "name": "phrasebook", "workspaceId": CK,
            "roots": roots, "rootRecords": records,
        }],
    }))
    .expect("a listing in the served shape")
}

/// This desktop's pairing with Workshop as Connected Devices there reports
/// it, read over Workshop's link: a write sent to or from Workshop can then
/// be shown to have gone to the same pairing, so one whose answer was lost
/// can be tried again.
fn pairing(s: &mut App) {
    use alfonso_core::approval_registration::{ConnectedDevices, Permission};
    use alfonso_core::panes::approval_key::{KeyState, Remote};
    s.data.approval_keys.scene(
        WORKSHOP_PAIRING,
        crate::source::approval_key::View {
            app: None,
            key: KeyState::Found {
                password_only: false,
            },
            remote: Remote::Registered { ours: true },
            devices: Some(ConnectedDevices::Registered),
            permission: Some(Permission::Eligible),
            permission_note: None,
            again_typed: None,
            vault: None,
            busy: None,
            setup_failure: None,
            turn_off_failure: None,
            typed: None,
            typed_expired: false,
        },
    );
    s.scene_pairing(
        WORKSHOP_PAIRING,
        PairingFacts {
            computer: "01".repeat(32),
            device_fingerprint: WORKSHOP_PAIRING.into(),
            pairing_id: "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:0".into(),
        },
    );
}

/// The id of the sample fleet's Alfonso shown as `name`.
fn fleet_id(s: &App, name: &str) -> Option<String> {
    s.data
        .fleet
        .agents
        .values()
        .find(|agent| agent.display_name == name)
        .map(|agent| agent.agent_id.clone())
}

/// Alfonso `agent`'s place: held on the computer with machine id `machine`.
fn held(s: &mut App, agent: &str, machine: &str) {
    let here = machine == STUDIO;
    s.data.places.by_agent.insert(
        agent.to_owned(),
        Held {
            agent_id: agent.to_owned(),
            status: if here { "held_here" } else { "held_elsewhere" }.into(),
            holder_name: None,
            holder_box: Some(machine.to_owned()),
            archive_id: None,
            archived_on: None,
            archived_on_name: None,
            stale: false,
            moving: None,
        },
    );
}

/// Workshop's phrasebook folder, every review's source.
fn workshop_folder() -> Place {
    Place {
        machine: WORKSHOP.into(),
        path: WORKSHOP_MC.into(),
    }
}

/// Studio's read of the pairs it has brought phrasebook's files through:
/// the one from Workshop's folder into its own. The picture has no
/// connection, so the read is answered here, in place of the "not sent" it
/// would otherwise come back with.
fn saved_pair(s: &mut App) {
    let Some(session) = actions::session_of(s, STUDIO) else {
        return;
    };
    files::read_sources(s, None, (STUDIO, MC), session);
    Shown::quiet(&mut s.data.project_files).take_events();
    let Some(read) = Shown::peek(&s.data.project_files)
        .saved(STUDIO, MC)
        .and_then(files::Saved::latest)
        .map(|read| read.number)
    else {
        return;
    };
    let pairs = sample_bytes("sources", |reply| {
        let row = &mut reply["result"][0];
        row["broughtAtMs"] = json!(LAST_COPIED);
        row["lastBring"]["at"] = json!(LAST_COPIED);
        row["from"] = json!({
            "computer": WORKSHOP_BACKUP, "machine": WORKSHOP, "name": "Workshop", "path": WORKSHOP_MC,
        });
        row["targetRoot"] = json!(STUDIO_MC);
        named_for_workshop(&mut row["lastBring"]["conflicts"]["items"]);
    });
    Shown::apply(&mut s.data.project_files, |held| {
        held.sources_answered((STUDIO, MC), read, Ok(pairs), true)
    });
}

/// Opens a review in the picture's window, as "Bring files…" or the pair's
/// "Refresh from Workshop…" does: of the choice the page offers from
/// Workshop's phrasebook folder into Studio's, a refresh of the saved
/// pair when `refresh`. Studio answers its roster read with `roster`.
fn open(s: &mut App, refresh: bool, roster: Vec<u8>) {
    let window = s.windows.first_id();
    let Some(pane) = visible(s, window) else {
        return;
    };
    let source = workshop_folder();
    let choice = {
        let computers = actions::transfer_computers(s, MC, &[]);
        let marks = &Shown::peek(&s.data.project_files).marks;
        transfer::picker(MC, &computers, marks)
            .choices
            .into_iter()
            .find(|choice| {
                choice.source == source
                    && choice.destination.machine == STUDIO
                    && choice.destination.path == STUDIO_MC
                    && matches!(choice.kind, Kind::Refresh(_)) == refresh
                    && choice.ready()
            })
    };
    let Some(choice) = choice else {
        return;
    };
    let id = {
        let state = Shown::quiet(&mut s.panes.projects);
        state.reviews += 1;
        state.reviews
    };
    let (mut review, read) =
        transfer::Review::open(id, choice, &actions::transfer_computers(s, MC, &[]));
    review.selection_answered(read, Ok(roster));
    let destination_session = actions::session_of(s, STUDIO);
    s.windows.get_mut(window).panes.projects.bring = Some(Bring {
        pane,
        review,
        step: Part::Main,
        ended: None,
        spent: false,
        run_held: false,
        destination_session,
    });
}

/// Changes the review open in the picture's window.
fn review(s: &mut App, change: impl FnOnce(&mut App, &mut Bring)) {
    let window = s.windows.first_id();
    let Some(mut bring) = s.windows.get_mut(window).panes.projects.bring.take() else {
        return;
    };
    change(s, &mut bring);
    s.windows.get_mut(window).panes.projects.bring = Some(bring);
}

/// A preview of the latest backup, as its press reads it: Studio's roster
/// names Workshop, then the recorded preview answers.
fn preview(bring: &mut Bring) {
    let Some(read) = bring.review.press_preview(true) else {
        return;
    };
    if let Some((read, _)) = bring.review.preview_roster_answered(read, Ok(roster(true))) {
        let changes = sample_bytes("preview", |reply| {
            named_for_workshop(&mut reply["result"]["conflicts"]);
        });
        bring.review.previewed(read, Ok(changes));
    }
}

/// The copy of the review's preview, answered with `reply`.
fn bring_with(s: &mut App, reply: Result<Vec<u8>, CallError>) {
    review(s, |s, bring| {
        let new = {
            let computers = actions::transfer_computers(s, MC, &[]);
            let marks = &Shown::peek(&s.data.project_files).marks;
            bring.review.bring_write(&computers, marks)
        };
        if let Some(new) = new {
            write(s, bring, new, reply);
        }
    });
}

/// Presses the review's write `new` and answers it with `reply`, as its
/// record and the poll do: the record decides how it ended, the review that
/// pressed it shows that, and a copy that can't be sent again needs a fresh
/// preview.
fn write(s: &mut App, bring: &mut Bring, new: NewWrite, reply: Result<Vec<u8>, CallError>) {
    let owner = actions::owner(s, s.windows.first_id(), bring.review.id());
    let mut settlement = None;
    Shown::apply(&mut s.data.project_files, |held| {
        let attempt = held.records.press(new, owner);
        settlement = attempt.and_then(|attempt| held.records.answered(attempt, reply));
        settlement.is_some()
    });
    let Some(settlement) = settlement else {
        return;
    };
    if let transfer::End::Ran(run) = &settlement.end {
        bring.review.ran(run);
    }
    let copy = matches!(settlement.write, transfer::Write::Bring { .. });
    bring.ended = Some(settlement);
    if copy {
        let again = actions::may_press_again(bring, &actions::transfer_computers(s, MC, &[]));
        bring.spent |= !again;
    }
}

/// Studio's `backup.computers` answer, from the recorded `computers`
/// sample's rows: its own row, then Workshop's in the same account when
/// `named`, or else the sample's other row as it came, which names no
/// machine.
fn roster(named: bool) -> Vec<u8> {
    sample_bytes("computers", |reply| {
        let rows = &mut reply["result"]["items"];
        rows[0]["machine"] = json!(STUDIO);
        rows[0]["computer"] = json!(STUDIO_BACKUP);
        rows[0]["name"] = json!("Studio");
        if named {
            rows[1]["machine"] = json!(WORKSHOP);
            rows[1]["computer"] = json!(WORKSHOP_BACKUP);
            rows[1]["name"] = json!("Workshop");
        }
    })
}

/// The recorded `project-run` receipt as Workshop's backup of both of
/// phrasebook's folders there: the sample's folder as its phrasebook
/// folder, and its docs folder in the same shape.
fn ran(reply: &mut Value) {
    let run = &mut reply["result"];
    run["computer"] = json!({"id": WORKSHOP_BACKUP, "name": "Workshop"});
    let folder = &mut run["folders"][0];
    folder["path"] = json!(WORKSHOP_MC);
    folder["skipped"][0]["path"] = json!(format!(r"{WORKSHOP_MC}\docs"));
    let mut docs = folder.clone();
    docs["path"] = json!(WORKSHOP_DOCS);
    docs["files"] = json!(4);
    docs["bytes"] = json!(2_800);
    docs["skipped"] = json!([]);
    if let Some(folders) = run["folders"].as_array_mut() {
        folders.push(docs);
    }
}

/// Names each incoming copy in `conflicts` for Workshop, the computer it
/// comes from, as engram names it for its source.
fn named_for_workshop(conflicts: &mut Value) {
    for conflict in conflicts.as_array_mut().into_iter().flatten() {
        conflict["copy"] = json!("docs/conflict.from-Workshop");
    }
}

/// The reply of the recorded engram sample `name`, as it came.
fn sample(name: &str) -> Value {
    let set: Value = serde_json::from_str(ENGRAM).expect("the recorded engram samples");
    set["samples"][name]["reply"].clone()
}

/// The reply of the recorded engram sample `name`, changed by `change`, as
/// the bytes an answer carries.
fn sample_bytes(name: &str, change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut reply = sample(name);
    change(&mut reply);
    serde_json::to_vec(&reply).expect("a reply")
}

/// The recorded error frame `name`, as engram's refusal comes back.
fn refusal(name: &str) -> CallError {
    CallError::Module(serde_json::from_value(sample(name)).expect("a recorded error frame"))
}

#[cfg(test)]
tests_in! { projects:
    #[path = "tests/bring_windows.rs"]
    mod tests;
}
