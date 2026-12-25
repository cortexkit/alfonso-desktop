//! What each computer says of an approved change, from the installed lists
//! recorded in `fixtures/catalog-installed-v1/`: the package and each part
//! by their exact version, waiting with and without a reason, a part this
//! computer can't run, a missing readiness, offline, and a computer that
//! stopped sharing.

use super::*;
use crate::wire::projects::review::{InstalledList, InstalledRow, PackageRef, readiness};

/// The installed list of each recorded `catalog.installed` answer in
/// `name`, in order.
fn recorded(name: &str) -> Vec<InstalledList> {
    let records: Vec<Value> = serde_json::from_str(match name {
        "readiness.json" => fixture!("catalog-installed-v1/readiness.json"),
        "mixed.json" => fixture!("catalog-installed-v1/mixed.json"),
        "approval-here.json" => fixture!("catalog-installed-v1/approval-here.json"),
        other => panic!("no recording {other}"),
    })
    .unwrap();
    records
        .iter()
        .map(|record| readiness(&serde_json::to_vec(&record["reply"]).unwrap()).unwrap())
        .collect()
}

fn one(package: &str, version: &str) -> PackageRef {
    PackageRef {
        package: package.into(),
        version: version.into(),
    }
}

const FLOW: &str = "@cortexkit/flow";
const PERSONA: &str = "@cortexkit/persona";

#[test]
fn a_marked_saved_part_overrides_the_root_status_without_moving_the_pin() {
    let lists = recorded("approval-here.json");
    let persona = one("@example/persona-cto", "1.0.0");
    let flow = one("@example/flow-board-tidy", "1.0.0");
    let mut rows = lists[1].clone();
    rows.rows
        .iter_mut()
        .find(|row| row.name == persona.package)
        .unwrap()
        .here = wire::Here::Active;
    let report = computers::computer(
        computers::Reading::Rows(&rows),
        &persona,
        std::slice::from_ref(&flow),
    )
    .unwrap();
    assert_eq!(report.root, Ready::Ready);
    assert_eq!(report.parts, [(flow.clone(), Ready::NeedsApproval)]);
    assert_eq!(report.fleet_status().words(), "Needs approval");
    let other_version = computers::computer(
        computers::Reading::Rows(&rows),
        &persona,
        &[one(&flow.package, "2.0.0")],
    )
    .unwrap();
    assert_eq!(other_version.fleet_status(), &Ready::Ready);
    let ordered = [
        Ready::NeedsApproval,
        Ready::Unavailable,
        Ready::Unknown,
        Ready::Waiting(vec!["automations".into()]),
        Ready::Ready,
    ];
    assert!(
        ordered
            .windows(2)
            .all(|pair| pair[0].rank() > pair[1].rank())
    );
}

/// Every computer that still needs an approval names each release it has
/// to approve, by its exact name and version, beside its other reasons:
/// the row's own Review… approves them on that computer.
#[test]
fn a_row_that_needs_approval_names_each_release_it_has_to_approve() {
    let lists = recorded("approval-here.json");
    let persona = one("@example/persona-cto", "1.0.0");
    let flow = one("@example/flow-board-tidy", "1.0.0");
    // The first recording marks both the persona and its flow.
    let both = &lists[0];
    let reading = computers::Reading::Rows(both);
    let report = computers::computer(reading, &persona, std::slice::from_ref(&flow)).unwrap();
    assert_eq!(
        report.fleet_reasons(reading, &persona),
        [
            "@example/persona-cto \u{b7} 1.0.0",
            "@example/flow-board-tidy \u{b7} 1.0.0",
        ]
    );

    // The second marks only the flow; the persona here waits for a module.
    let mut waiting = lists[1].clone();
    let root = waiting
        .rows
        .iter_mut()
        .find(|row| row.name == persona.package)
        .unwrap();
    root.here = wire::Here::Waiting;
    root.waiting_for = Some(vec!["automations".into()]);
    let reading = computers::Reading::Rows(&waiting);
    let report = computers::computer(reading, &persona, std::slice::from_ref(&flow)).unwrap();
    let why = Ready::Waiting(vec!["automations".into()]).reason().unwrap();
    assert_eq!(
        report.fleet_reasons(reading, &persona),
        [why, "@example/flow-board-tidy \u{b7} 1.0.0".into()],
    );
    // Nothing marked: the row names no release to approve.
    let approved = &lists[2];
    let reading = computers::Reading::Rows(approved);
    let report = computers::computer(reading, &persona, std::slice::from_ref(&flow)).unwrap();
    assert!(
        report
            .fleet_reasons(reading, &persona)
            .iter()
            .all(|line| !line.contains('\u{b7}'))
    );
}

/// What `rows` say of `root` alone.
fn root_of(rows: &InstalledList, root: &PackageRef) -> Ready {
    computers::computer(computers::Reading::Rows(rows), root, &[])
        .unwrap()
        .root
}

#[test]
fn each_recorded_readiness_reads_as_the_approved_version_says() {
    let lists = recorded("readiness.json");
    // No local generation for the selection yet: the computer can't tell.
    assert_eq!(root_of(&lists[0], &one(FLOW, "1.0.0")), Ready::Unknown);
    // A fresh install waiting for one module, named.
    let waiting = root_of(&lists[1], &one(FLOW, "1.0.0"));
    assert_eq!(waiting, Ready::Waiting(vec!["automations".into()]));
    assert_eq!(
        (waiting.words(), waiting.reason().as_deref()),
        ("Not ready yet", Some("Waiting for Automations."))
    );
    // An update being prepared while the version before is still ready:
    // the version approved is still waiting, with no reason given when
    // the computer names none, and the previous one is ready.
    let preparing = root_of(&lists[2], &one(FLOW, "2.0.0"));
    assert_eq!(
        (preparing.words(), preparing.reason()),
        ("Not ready yet", None)
    );
    assert_eq!(root_of(&lists[2], &one(FLOW, "1.0.0")), Ready::Ready);
    assert_eq!(
        root_of(&lists[3], &one(FLOW, "2.0.0")).reason().as_deref(),
        Some("Waiting for Automations.")
    );
    // The update now active; the persona added beside it waits for two
    // modules, which share a name.
    assert_eq!(root_of(&lists[4], &one(FLOW, "2.0.0")), Ready::Ready);
    let persona = root_of(&lists[4], &one(PERSONA, "1.0.0"));
    assert_eq!(
        persona.reason().as_deref(),
        Some("Waiting for Automations.")
    );
    // Matched by its version, not by being the selection: a version no
    // longer selected but still active reads as ready.
    assert_eq!(root_of(&lists[6], &one(PERSONA, "1.0.0")), Ready::Ready);
    // A version the computer doesn't list says nothing.
    assert_eq!(root_of(&lists[6], &one(PERSONA, "2.0.0")), Ready::Unknown);
}

#[test]
fn a_part_this_computer_cant_run_is_reported_apart_from_the_package() {
    let lists = recorded("readiness.json");
    let persona = one(PERSONA, "1.0.0");
    let flow = one(FLOW, "1.0.0");
    let report = computers::computer(
        computers::Reading::Rows(&lists[5]),
        &persona,
        std::slice::from_ref(&flow),
    )
    .unwrap();
    assert_eq!(report.root, Ready::Ready);
    assert_eq!(report.root.words(), "Ready to use");
    assert_eq!(report.parts, vec![(flow.clone(), Ready::Unavailable)]);
    assert_eq!(report.unavailable_parts().collect::<Vec<_>>(), [&flow]);
    // The flow on its own, skipped, is unavailable.
    let skipped = root_of(&lists[5], &flow);
    assert_eq!((skipped.words(), skipped.reason()), ("Unavailable", None));
    // A skipped row of another version, or of a package the review didn't
    // bring, is never put on this change.
    let report = computers::computer(
        computers::Reading::Rows(&lists[5]),
        &persona,
        &[one(FLOW, "2.0.0")],
    )
    .unwrap();
    assert_eq!(report.parts, vec![(one(FLOW, "2.0.0"), Ready::Unknown)]);
    assert_eq!(report.unavailable_parts().count(), 0);
}

#[test]
fn two_computers_with_different_modules_each_say_their_own() {
    let lists = recorded("readiness.json");
    let persona = one(PERSONA, "1.0.0");
    let parts = [one(FLOW, "2.0.0")];
    // One computer runs the flow but still waits for the persona.
    let studio = computers::computer(computers::Reading::Rows(&lists[4]), &persona, &parts);
    // The other has no row of the flow at that version.
    let workshop = computers::computer(computers::Reading::Rows(&lists[5]), &persona, &parts);
    assert_eq!(
        studio.unwrap(),
        Computer {
            root: Ready::Waiting(vec!["automations".into(), "basal".into()]),
            parts: vec![(one(FLOW, "2.0.0"), Ready::Ready)],
        }
    );
    assert_eq!(
        workshop.unwrap(),
        Computer {
            root: Ready::Ready,
            parts: vec![(one(FLOW, "2.0.0"), Ready::Unknown)],
        }
    );
}

#[test]
fn a_missing_unknown_or_unclear_readiness_is_status_unknown() {
    // Rows from before readiness was reported leave `here` out.
    let mixed = recorded("mixed.json");
    let unknown = root_of(&mixed[0], &one(FLOW, "1.0.0"));
    assert_eq!(
        (unknown.words(), unknown.reason()),
        ("Status unknown", None)
    );
    // A readiness word no recording shows, and two rows of one version.
    let rows: InstalledList = serde_json::from_value::<Vec<InstalledRow>>(json!([
        {"kind": "flow", "name": FLOW, "version": "1.0.0", "pinned": true, "here": "paused"},
        {"kind": "skill", "name": "@example/twice", "version": "1.0.0", "pinned": true, "here": "active"},
        {"kind": "skill", "name": "@example/twice", "version": "1.0.0", "pinned": false, "here": "active"},
    ]))
    .unwrap()
    .into();
    assert_eq!(root_of(&rows, &one(FLOW, "1.0.0")), Ready::Unknown);
    assert_eq!(
        root_of(&rows, &one("@example/twice", "1.0.0")),
        Ready::Unknown
    );
}

#[test]
fn offline_unread_and_no_longer_shared_computers() {
    let root = one(PERSONA, "1.0.0");
    let parts = [one(FLOW, "1.0.0")];
    let offline = computers::computer(computers::Reading::Offline, &root, &parts).unwrap();
    assert_eq!(offline.root, Ready::Offline);
    assert_eq!(
        (offline.root.words(), offline.root.reason().as_deref()),
        ("Offline", Some("Status will update when it reconnects."))
    );
    assert_eq!(offline.parts, vec![(one(FLOW, "1.0.0"), Ready::Offline)]);
    let unread = computers::computer(computers::Reading::Unread, &root, &parts).unwrap();
    assert_eq!(unread.root, Ready::Unknown);
    // A computer that stopped sharing its list is left out, whatever it
    // said before.
    assert_eq!(
        computers::computer(computers::Reading::Unshared, &root, &parts),
        None
    );
}

#[test]
fn the_parts_of_a_saved_approval_are_the_reviewed_packages_at_their_versions() {
    let mut attempts = Attempts::default();
    let installed = super::lifetime::absent();
    let now = super::lifetime::current(&installed, 1);
    let mut dialog = super::lifetime::shown(
        "states.json",
        "phone-prepare",
        result("states.json", "phone-prepare"),
        &attempts,
        "saved",
    );
    super::lifetime::press(&mut dialog, &mut attempts, &now).unwrap();
    attempts.apply_answered(
        "saved",
        crate::wire::projects::review::apply_reply(result("plain-skill.json", "phone-apply")),
    );
    let saved = attempts.saved_fleet(ROUTE, "@example/hello-skill").unwrap();
    assert_eq!(
        (saved.tuple.package.as_str(), saved.tuple.version.as_str()),
        ("@example/hello-skill", "1.0.0")
    );
    // The skill brings nothing else.
    assert!(saved.parts.is_empty());
}
