//! What a saved choice is like on each computer, read from that computer's
//! own installed list, on two computers that can run different parts of
//! the package and three more that each answer differently; and a window
//! that only looks, which changes nothing.

use std::sync::{Arc, Mutex};

use alfonso_core::panes::catalog::review::computers::{
    self, OFFLINE, OFFLINE_ASIDE, Reading, Ready, part_unavailable,
};
use alfonso_core::wire::Op;
use alfonso_core::wire::conn::PairedLink;
use alfonso_core::wire::projects::review::{self as wire, PackageRef};
use rune::Key;
use serde_json::{Value, json};

use super::*;
use crate::panes::catalog::review::results::THIS_COMPUTER;
use crate::panes::catalog::review::{ACT, INSTALL};
use crate::panes::catalog::review_scenes::{self as scenes, Look};

const PERSONA: &str = "@example/persona-cto";
const BOARD: &str = "@example/flow-board-tidy";
const REMINDER: &str = "@example/flow-remind-at";

/// One row of a computer's installed list.
fn listed(kind: &str, name: &str, version: &str, here: Option<&str>, waiting: &[&str]) -> Value {
    let mut row = json!({
        "kind": kind, "name": name, "version": version, "pinned": true,
        "publisher": {"scope": "@example"},
        "used_by": {"agents": [], "computer": [], "projects": []},
    });
    if let Some(here) = here {
        row["here"] = json!(here);
    }
    if !waiting.is_empty() {
        row["waiting_for"] = json!(waiting);
    }
    row
}

/// What each paired computer's list says. The workshop has the persona
/// ready but can't run one flow and has the other waiting with no module
/// named; the office still prepares the new version while the version
/// before it is ready; the studio doesn't say how the persona stands.
fn lists(computer: &str) -> Vec<Value> {
    match computer {
        "workshop" => vec![
            listed("persona", PERSONA, "1.0.0", Some("active"), &[]),
            listed("flow", BOARD, "1.0.0", Some("skipped"), &[]),
            listed("flow", REMINDER, "1.0.0", Some("waiting"), &[]),
        ],
        "office" => {
            let mut before = listed("persona", PERSONA, "0.9.0", Some("active"), &[]);
            before["pinned"] = json!(false);
            vec![
                before,
                listed(
                    "persona",
                    PERSONA,
                    "1.0.0",
                    Some("waiting"),
                    &["prefrontal"],
                ),
                listed("flow", BOARD, "1.0.0", Some("active"), &[]),
                listed("flow", REMINDER, "1.0.0", Some("active"), &[]),
            ]
        }
        "studio" => vec![listed("persona", PERSONA, "1.0.0", None, &[])],
        other => panic!("{other} is never read"),
    }
}

fn reply(computer: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": {"packages": lists(computer)}})).unwrap()
}

/// The paired computers: three connected, the laptop not.
const PAIRED: [&str; 4] = ["laptop", "office", "studio", "workshop"];

fn fingerprint(name: &str) -> String {
    format!("test-device-{name}")
}

/// Pairs each of `paired` with this computer, and, when `connect`, connects
/// every one but the laptop, each list read kept in `reads`.
fn pair(s: &mut App, paired: &[&str], connect: bool, reads: &Arc<Mutex<Vec<String>>>) {
    let devices: Vec<_> = paired
        .iter()
        .map(|name| {
            json!({
                "fingerprint": fingerprint(name), "name": name,
                "device_class": "computer", "tunnel": "established",
            })
        })
        .collect();
    let (inventory, errors) = alfonso_core::wire::computers::inventory(
        &serde_json::to_vec(&json!({"devices": devices})).unwrap(),
    )
    .unwrap();
    assert!(errors.is_empty());
    let entries: Vec<_> = inventory
        .devices
        .iter()
        .map(|device| (device.fingerprint.as_str(), device.name.as_deref().unwrap()))
        .collect();
    s.data.links.stand_in(
        &entries,
        Vec::<(String, Option<Arc<dyn PairedLink>>)>::new(),
    );
    s.data.computers.inventory = Some(inventory);
    if connect {
        let ready: Vec<(String, Arc<dyn PairedLink>)> = paired
            .iter()
            .filter(|name| **name != "laptop")
            .map(|name| (fingerprint(name), crate::source::reach::scene_link()))
            .collect();
        Shown::apply(&mut s.data.computer_bindings, |held| {
            !held.resolve(ready).is_empty()
        });
    }
    let kept = Arc::clone(reads);
    Shown::quiet(&mut s.data.cloud_catalog).paired_calls = Some(Arc::new(move |computer| {
        kept.lock().unwrap().push(computer.to_owned());
        Ok(reply(
            computer
                .strip_prefix("test-device-")
                .expect("read by fingerprint"),
        ))
    }));
}

/// The words of each computer's row in the dialog, by the computer's name.
fn rows(rt: &Runtime<App>) -> Vec<(String, Vec<String>)> {
    let elements = rt.elements();
    let mut found = Vec::new();
    for at in 0.. {
        let key = format!("catalog-review-computer-{at}");
        let Some(row) = elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(&key))
        else {
            break;
        };
        let words: Vec<String> = elements
            .iter()
            .filter(|e| !e.exiting && e.path.starts_with(&format!("{}/", row.path)))
            .filter_map(|e| e.text.clone())
            .collect();
        found.push((words[0].clone(), words));
    }
    found
}

/// What the saved persona reports on each computer, from that computer's
/// own list, matched by exact name and version: the root and each part
/// apart, a part a computer can't run reported on its own line, waiting
/// with no module named given no reason, the new version still waiting
/// while the one before it is ready, a computer that doesn't say as status
/// unknown, and one not connected as offline. Each connected computer's
/// list is read once; a computer that stops sharing leaves the list.
#[test]
fn each_computer_reports_the_saved_choice_from_its_own_list() {
    let root = PackageRef {
        package: PERSONA.into(),
        version: "1.0.0".into(),
    };
    let parts = [
        PackageRef {
            package: BOARD.into(),
            version: "1.0.0".into(),
        },
        PackageRef {
            package: REMINDER.into(),
            version: "1.0.0".into(),
        },
    ];
    // The mapping the rows must follow, computer by computer.
    let read = |computer: &str| wire::readiness(&reply(computer)).expect("a readable list");
    let workshop = read("workshop");
    let workshop = computers::computer(Reading::Rows(&workshop), &root, &parts).unwrap();
    assert_eq!(workshop.root, Ready::Ready);
    assert_eq!(
        workshop
            .parts
            .iter()
            .map(|(_, ready)| ready.clone())
            .collect::<Vec<_>>(),
        [Ready::Unavailable, Ready::Waiting(Vec::new())]
    );
    assert_eq!(Ready::Waiting(Vec::new()).reason(), None);
    let office = read("office");
    let office = computers::computer(Reading::Rows(&office), &root, &parts).unwrap();
    assert_eq!(office.root, Ready::Waiting(vec!["prefrontal".into()]));
    let studio = read("studio");
    let studio = computers::computer(Reading::Rows(&studio), &root, &parts).unwrap();
    assert_eq!(studio.root, Ready::Unknown);
    for size in WIDTHS {
        let reads = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&reads);
        let mut rt = showing(size, move |s| {
            scenes::recorded(s, Look::Ready);
            pair(s, &PAIRED, true, &kept);
        });
        until(&mut rt, "every computer's row", |rt| rows(rt).len() == 5);
        settle(&mut rt, 5);
        let shown = rows(&rt);
        let names: Vec<&str> = shown.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            // This computer first, then the others: those ready or not
            // saying, then those offline, each group by name.
            [THIS_COMPUTER, "office", "studio", "workshop", "laptop"],
            "{size:?}"
        );
        let says = |name: &str, words: &str| {
            shown
                .iter()
                .find(|(shown, _)| shown == name)
                .is_some_and(|(_, lines)| lines.iter().any(|line| line.contains(words)))
        };
        // This computer, from its own recorded list: the persona waits for
        // the two modules it names.
        assert!(
            says(THIS_COMPUTER, computers::NOT_READY),
            "{size:?}: {shown:?}"
        );
        assert!(
            says(
                THIS_COMPUTER,
                "Waiting for Automations and Agent Coordination."
            ),
            "{size:?}: {shown:?}"
        );
        assert!(says("workshop", computers::READY), "{size:?}: {shown:?}");
        assert!(
            says("workshop", &part_unavailable(&parts[0])),
            "{size:?}: {shown:?}"
        );
        assert!(!says("workshop", "Waiting for"), "{size:?}: {shown:?}");
        assert!(
            !says("workshop", computers::UNAVAILABLE),
            "{size:?}: a part it can't run mislabels the persona: {shown:?}"
        );
        assert!(says("office", computers::NOT_READY), "{size:?}: {shown:?}");
        assert!(
            says("office", "Waiting for Agent Coordination."),
            "{size:?}"
        );
        assert!(!says("office", computers::READY), "{size:?}: {shown:?}");
        assert!(says("studio", computers::UNKNOWN), "{size:?}: {shown:?}");
        assert!(says("laptop", OFFLINE), "{size:?}: {shown:?}");
        assert!(says("laptop", OFFLINE_ASIDE), "{size:?}: {shown:?}");
        let mut asked = reads.lock().unwrap().clone();
        asked.sort();
        assert_eq!(
            asked,
            ["office", "studio", "workshop"].map(fingerprint),
            "{size:?}"
        );
        // The workshop stops sharing its list with this computer.
        let kept = Arc::clone(&reads);
        rt.update(move |s, _| {
            pair(s, &["laptop", "office", "studio"], false, &kept);
        });
        until(&mut rt, "the workshop leaves", |rt| rows(rt).len() == 4);
        assert!(
            rows(&rt).iter().all(|(name, _)| name != "workshop"),
            "{size:?}"
        );
    }
}

#[test]
fn unnamed_computers_keep_their_own_results_without_showing_an_identifier() {
    let reads = Arc::new(Mutex::new(Vec::new()));
    let kept = reads.clone();
    let mut rt = showing(WIDTHS[0], move |s| {
        scenes::recorded(s, Look::Ready);
        pair(s, &["office", "studio"], true, &kept);
        let devices = &mut s.data.computers.inventory.as_mut().unwrap().devices;
        devices[0].name = None;
        devices[1].name = Some(devices[1].fingerprint.clone());
    });
    until(&mut rt, "the office's own result", |rt| {
        rows(rt)
            .iter()
            .any(|(_, words)| words.iter().any(|w| w == "Waiting for Agent Coordination."))
    });
    settle(&mut rt, 5);
    let shown = rows(&rt);
    assert_eq!(shown.len(), 3);
    assert_eq!(shown[0].0, THIS_COMPUTER);
    for (name, lines) in &shown[1..] {
        assert_eq!(name, "another computer");
        assert!(lines.iter().all(|word| !word.contains("test-device-")));
    }
    assert!(shown[1].1.iter().any(|w| w == computers::NOT_READY));
    assert!(shown[2].1.iter().any(|w| w == computers::UNKNOWN));
    let mut asked = reads.lock().unwrap().clone();
    asked.sort();
    assert_eq!(asked, ["office", "studio"].map(fingerprint));
}

/// A window that only looks changes nothing: Install, Return on the dialog
/// and Try again there approve nothing and ask the input gate for nothing,
/// and an approval out stays as it was.
#[test]
fn a_look_only_window_makes_no_mutation() {
    for size in WIDTHS {
        for look in [Look::Skill, Look::FetchFailed, Look::Lost] {
            let mut rt = showing(size, move |s| scenes::recorded(s, look));
            let service = Service::default();
            service.queue(
                Op::CatalogReviewApply,
                recorded(scenes::SKILL, "phone-apply"),
            );
            service.install(&mut rt);
            rt.update(|s, _| s.windows.first_mut().gate.look_only());
            let unresolved = |rt: &Runtime<App>| {
                rt.state
                    .data
                    .cloud_catalog
                    .reviews
                    .attempts
                    .unresolved(&alfonso_core::panes::catalog::review::ReviewKey::fleet(
                        crate::source::catalog_reads::reviews::HERE,
                        "@example/hello-skill",
                    ))
                    .is_some()
            };
            let before = unresolved(&rt);
            for control in [INSTALL, "catalog-review-retry", ACT] {
                if let Some(at) = rect_of(&rt, control) {
                    rt.frame(1.);
                    click(&mut rt, at);
                    settle(&mut rt, 3);
                }
            }
            if reviewing(&rt) {
                focus_surface(&mut rt);
                rt.frame(1.);
                key(&mut rt, Key::Enter);
            }
            assert_eq!(service.applies(), 0, "{size:?} {look:?}");
            assert!(
                crate::gate::take_authorized().is_empty(),
                "{size:?} {look:?}"
            );
            assert_eq!(
                unresolved(&rt),
                before,
                "{size:?} {look:?}: an approval changed"
            );
        }
    }
}
