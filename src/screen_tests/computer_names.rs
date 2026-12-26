//! What a computer is called reads the same on every page that names it: two
//! computers of one name each carry their id, a rename shows with the next
//! draw, and a row too narrow for the name still shows the id.

use alfonso_core::computer_labels::parts;
use alfonso_core::model::{Moving, Place};
use alfonso_core::panes::quick_sessions::OwnerKey;
use alfonso_core::panes::words::LinkOrigin;
use alfonso_core::wire::computers::{Device, DeviceEvent, Inventory};
use rune::Runtime;

use super::{settle, window_of};
use crate::source::quick_sessions::forms;
use crate::state::App;

const HERE: &str = "a94e3b17c0d258f671ab9e04d3c5620f";
const ROOMY: (f32, f32) = (1440., 900.);

fn scene(name: &str, size: (f32, f32)) -> Runtime<App> {
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .1;
    let mut rt = window_of(size);
    rt.update(|s, _| show(s));
    settle(&mut rt, 8);
    rt
}

/// All the window says, in its text and its spoken labels.
fn said(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .flat_map(|e| [e.text, e.label].into_iter().flatten())
        .map(|words| words.replace(['\u{2066}', '\u{2069}'], ""))
        .collect()
}

fn says(rt: &Runtime<App>, words: &str) -> bool {
    said(rt).iter().any(|said| said.contains(words))
}

/// Connected Devices names this computer and `ids`, each with `name`, as its
/// watch does after a rename.
fn name_all(s: &mut App, ids: &[String], name: &str) {
    let device = |id: &String| Device {
        fingerprint: id.clone(),
        name: Some(name.into()),
        class: "computer".into(),
        trust: Some("verified".into()),
        tunnel: "established".into(),
        ..Device::default()
    };
    s.data
        .apply_computer_devices(DeviceEvent::Snapshot(Inventory {
            fingerprint: Some(HERE.into()),
            name: Some(name.into()),
            devices: ids.iter().map(device).collect(),
            ..Inventory::default()
        }));
}

/// The label of `id` while this computer has the same name.
fn expected(name: &str, id: &str) -> String {
    format!("{name} \u{b7} {}", id.get(..8).unwrap_or(id))
}

/// The page of `scene` calls each of the computers `ids` finds in it by the
/// label with its id, and by another name once each has that.
fn follows(scene_name: &str, ids: impl Fn(&mut App) -> Vec<String>) {
    let mut rt = scene(scene_name, ROOMY);
    let mut found = Vec::new();
    rt.update(|s, _| found = ids(s));
    let ids = found;
    assert!(!ids.is_empty(), "{scene_name} names a computer");
    for name in ["Twin", "Renamed twin"] {
        rt.update(|s, _| name_all(s, &ids, name));
        settle(&mut rt, 2);
        for id in &ids {
            let label = rt.state.data.computer_label(id).expect("a name").to_owned();
            assert!(label.starts_with(&format!("{name} \u{b7} ")), "{label}");
            assert!(
                says(&rt, &label),
                "{scene_name} doesn't say {label}: {:#?}",
                said(&rt)
                    .iter()
                    .filter(|said| said.contains("win"))
                    .collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn the_computers_page_tells_two_of_one_name_apart_and_shows_a_rename() {
    follows("computers-pair-online-list", |s| {
        let list = s.data.computers.read.as_ref().unwrap().as_ref().unwrap();
        let there = list.devices.iter().filter(|d| d.state != "unavailable");
        there.map(|d| d.fingerprint.clone()).collect()
    });
}

#[test]
fn the_rails_sessions_tell_two_of_one_name_apart_and_show_a_rename() {
    follows("rail-sessions-untitled", |_| vec!["2".repeat(32)]);
}

#[test]
fn new_fonsos_choice_of_a_computer_tells_two_of_one_name_apart_and_shows_a_rename() {
    follows("hire-computer-choice-menu", |s| {
        let paired = s.data.links.paired_entries();
        paired.iter().map(|p| p.fingerprint.to_owned()).collect()
    });
}

/// The form keeps what it read of its computer, but not the name.
#[test]
fn new_fonsos_open_form_follows_a_rename_of_its_computer() {
    const FIELD: &str = "Computer, ";
    let mut rt = scene("hire-computer-namesakes", ROOMY);
    let paired = rt.state.data.links.paired_entries();
    let ids: Vec<String> = paired.iter().map(|p| p.fingerprint.to_owned()).collect();
    for name in ["MacBook Pro", "Attic"] {
        rt.update(|s, _| name_all(s, &ids, name));
        settle(&mut rt, 2);
        let label = expected(name, &ids[0]);
        let field = format!("{FIELD}{label}");
        assert!(
            said(&rt).iter().any(|said| said.starts_with(&field)),
            "{field}: {:#?}",
            said(&rt)
        );
        assert!(says(&rt, &format!("works on {label}")));
    }
}

#[test]
fn an_approval_cards_line_tells_two_of_one_name_apart_and_shows_a_rename() {
    follows("approvals-list-paired", |s| {
        s.data.approvals.computers().map(str::to_owned).collect()
    });
}

/// Gives each other computer of the backup a machine id, by which Connected
/// Devices knows it.
fn backup_machines(s: &mut App) -> Vec<String> {
    let listed = s.data.backup.computers.iter_mut().flatten();
    listed
        .filter(|computer| !computer.this_computer)
        .enumerate()
        .map(|(at, computer)| {
            let machine = format!("{:032x}", 0xabcd_1234_u128 + ((at as u128) << 100));
            computer.machine = Some(machine.clone());
            machine
        })
        .collect()
}

#[test]
fn backup_tells_two_of_one_name_apart_and_shows_a_rename() {
    follows("backup-rest", backup_machines);
}

/// The row of a computer whose removal isn't finished, too, whose button says
/// which computer it is for.
#[test]
fn a_removal_to_finish_names_its_computer_as_every_page_does() {
    let mut rt = scene("backup-removal-unfinished", ROOMY);
    let mut ids = Vec::new();
    rt.update(|s, _| {
        ids = backup_machines(s);
        name_all(s, &ids, "Twin");
    });
    settle(&mut rt, 2);
    let finish = alfonso_core::panes::backup::removal::FINISH;
    let owed = to_remove(&rt);
    let label = rt.state.data.computer_label(&owed).expect("a name");
    assert!(label.starts_with("Twin \u{b7} "), "{label}");
    assert!(says(&rt, &format!("{finish} {label}")), "{:#?}", said(&rt));
}

/// The machine id of the computer whose removal is to be finished.
fn to_remove(rt: &Runtime<App>) -> String {
    let mut listed = rt.state.data.backup.computers.iter().flatten();
    let owed = listed.find(|computer| computer.key_change_owed);
    let machine = owed.and_then(|computer| computer.machine.clone());
    machine.expect("a computer whose removal isn't finished")
}

#[test]
fn permissions_tell_two_of_one_name_apart_and_show_a_rename() {
    follows("permission-results-detail", |s| {
        let inventory = s.data.permissions.inventory.as_ref().expect("a list");
        let shared = inventory.grants.iter().filter_map(|g| g.shared.as_ref());
        shared
            .flat_map(|shared| &shared.computers)
            .filter(|computer| !computer.this_computer)
            .map(|computer| computer.machine_id.clone())
            .collect()
    });
}

/// The places that name a computer by what another module sent, all from one
/// state: what they say is what the Computers page says.
#[test]
fn an_archive_a_move_and_a_session_say_what_the_computers_page_says() {
    let studio = "9f72ea0cf49536e3c66c787f705186df".to_owned();
    let mut rt = window_of(ROOMY);
    rt.update(|s, _| name_all(s, std::slice::from_ref(&studio), "Studio"));
    let place = Place {
        agent_id: "ada".into(),
        status: "archived".into(),
        holder_name: Some("An old name".into()),
        holder_box: Some(studio.clone()),
        archive_id: Some("file".into()),
        archived_on: Some(studio.clone()),
        archived_on_name: Some("An old name".into()),
        stale: false,
        moving: Some(Moving {
            side: "source".into(),
            peer: Some(studio.clone()),
            peer_name: Some("An old name".into()),
        }),
    };
    for (name, label) in [
        ("Studio", expected("Studio", &studio)),
        ("Attic", expected("Attic", &studio)),
    ] {
        rt.update(|s, _| name_all(s, std::slice::from_ref(&studio), name));
        let s = &rt.state;
        let named = place.named(&s.data.machines());
        let owner = OwnerKey::new(&studio);
        assert_eq!(s.data.computer_label(&studio), Some(label.as_str()));
        assert_eq!(s.data.approval_computer_name(&studio), label);
        assert_eq!(s.lasting_computer(&studio), Some(label.clone()));
        assert_eq!(s.lasting_computer(HERE), Some(expected(name, HERE)));
        let words = s.data.words_elsewhere(&LinkOrigin {
            chat: None,
            agent: None,
            computer: Some(studio.clone()),
        });
        assert_eq!(words.expect("another computer").name, Some(label.clone()));
        assert_eq!(forms::owner_called(s, &owner, "An old name"), label);
        assert_eq!(named.archived_on_name.as_deref(), Some(label.as_str()));
        assert_eq!(named.holder_name.as_deref(), Some(label.as_str()));
        assert_eq!(
            named.moving.and_then(|moving| moving.peer_name),
            Some(label)
        );
        assert_eq!(s.data.this_label(), Some(expected(name, HERE).as_str()));
    }
    // A computer nobody here is paired with keeps the name its module sent.
    let owner = OwnerKey::new("cccccccc000000000000000000000001");
    assert_eq!(forms::owner_called(&rt.state, &owner, "Shed"), "Shed");
}

/// In a row too narrow for the whole label, the id is drawn whole and the
/// name before it is cut.
#[test]
fn a_long_name_in_a_narrow_row_keeps_its_id_in_sight() {
    for (name, size, within) in [
        ("computers-namesakes-narrow", (980., 640.), ""),
        (
            "hire-computer-namesakes-long",
            (980., 640.),
            crate::dialog::SURFACE,
        ),
    ] {
        let rt = scene(name, size);
        let names = rt.state.data.computers.names();
        let elements = rt.elements();
        let mut seen = 0;
        for (_, label) in names.iter() {
            let (long, id, _) = parts(label);
            if id.is_empty() || long.len() < 40 {
                continue;
            }
            for e in &elements {
                let text = e.text.as_deref().unwrap_or_default();
                if e.exiting
                    || !e.path.contains(within)
                    || text.replace(['\u{2066}', '\u{2069}'], "") != id
                {
                    continue;
                }
                let [x, y, w, h] = e.rect;
                assert!(
                    w > 0. && h > 0. && x >= 0. && x + w <= size.0,
                    "{name}: {id}"
                );
                let before = elements
                    .iter()
                    .filter(|other| other.text.as_deref().is_some_and(|t| t.contains(long)))
                    .find(|other| {
                        (other.rect[1] - y).abs() < 1.
                            && (other.rect[0] + other.rect[2] - x).abs() < 1.
                    });
                assert!(before.is_some(), "{name}: the name ends where {id} begins");
                seen += 1;
            }
        }
        assert!(seen > 0, "{name}: no id drawn");
    }
}
