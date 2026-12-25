//! What the Catalog offers for approval here, from the recorded installed
//! lists in `fixtures/catalog-installed-v1/approval-here.json` and lists
//! made here from the same rows.

use serde_json::{Value, json};

use super::*;
use crate::panes::catalog::Pick;
use crate::panes::catalog::review::ServiceContinuity;
use crate::wire::projects::kinds::{Answer, Installed, installed_reply};

const PERSONA: &str = "@example/persona-cto";
const SECOND: &str = "@example/persona-second-root";
const FLOW: &str = "@example/flow-board-tidy";
const SKILL: &str = "@example/hello-skill";

fn release(name: &str, version: &str) -> PackageRef {
    PackageRef {
        package: name.into(),
        version: version.into(),
    }
}

fn read(reply: &Value) -> Answer<Vec<Installed>> {
    Answer::Read(installed_reply(&serde_json::to_vec(reply).unwrap()).unwrap())
}

fn transitions() -> Vec<Answer<Vec<Installed>>> {
    let records: Vec<Value> =
        serde_json::from_str(fixture!("catalog-installed-v1/approval-here.json")).unwrap();
    records
        .iter()
        .map(|record| read(&record["reply"]))
        .collect()
}

/// A selected row at 1.0.0, marked or not, with the parents given.
fn row(name: &str, kind: &str, marked: bool, parents: Option<&[&str]>) -> Value {
    let mut row = json!({
        "name": name, "version": "1.0.0", "kind": kind, "pinned": true,
        "here": "unknown", "publisher": {"scope": "@example"},
        "used_by": {"agents": [], "projects": []}
    });
    if marked {
        row["approval_here"] = json!("needed");
    }
    if let Some(parents) = parents {
        row["required_by"] = json!(parents);
    }
    row
}

fn list(rows: impl IntoIterator<Item = Value>) -> Answer<Vec<Installed>> {
    let rows: Vec<Value> = rows.into_iter().collect();
    read(&json!({"result": {"packages": rows}}))
}

fn current(answer: &Answer<Vec<Installed>>, revision: u64) -> Inventory<'_> {
    Inventory {
        answer: Some(answer),
        current: true,
        revision,
    }
}

fn origin(connection: u64, incarnation: &str, watch: u64) -> AttemptOrigin {
    AttemptOrigin {
        connection,
        epoch: 1,
        service: Some(ServiceContinuity {
            incarnation: incarnation.into(),
            watch,
        }),
        computer: Some("studio-id".into()),
    }
}

fn offers(inventory: Inventory<'_>) -> Offers {
    let here = origin(1, "projects", 1);
    follow(&Offers::default(), inventory, Some(&here), false)
}

/// Whether `offers` hold nothing and can't be acted on.
fn retired(offers: &Offers) -> bool {
    offers.is_empty() && !offers.current()
}

fn subjects(offers: &[&Offer]) -> Vec<(String, String, bool)> {
    offers
        .iter()
        .map(|offer| {
            (
                offer.subject.package.clone(),
                offer.subject.version.clone(),
                offer.marked,
            )
        })
        .collect()
}

fn package(name: &str, kind: &str, version: &str) -> Package {
    serde_json::from_value(json!({
        "name": name, "kind": kind, "latest_version": version,
        "summary": "A public listing.", "first_party": false,
        "published_at": "2026-01-01T00:00:00Z"
    }))
    .unwrap()
}

/// Each recorded transition offers exactly the releases it marks, each on
/// its own: with no parent links, a marked persona never brings its flow.
#[test]
fn each_recorded_transition_offers_exactly_its_marked_releases() {
    let lists = transitions();
    let expected: [&[(&str, &str)]; 4] = [
        &[(FLOW, "1.0.0"), (PERSONA, "1.0.0")],
        &[(FLOW, "1.0.0")],
        &[],
        &[(PERSONA, "2.0.0")],
    ];
    for (at, (answer, expected)) in lists.iter().zip(expected).enumerate() {
        let offers = offers(current(answer, 1));
        let rows = offers.unlisted(None);
        assert_eq!(
            subjects(&rows),
            expected
                .iter()
                .map(|(name, version)| (name.to_string(), version.to_string(), true))
                .collect::<Vec<_>>(),
            "transition {at}"
        );
        for offer in rows {
            assert_eq!(
                offer.affected,
                std::slice::from_ref(&offer.subject),
                "transition {at}"
            );
        }
    }
}

/// Two personas that require the same marked flow each offer the flow's
/// review on their own side, and the flow, listed publicly by neither,
/// has one row of its own, not one per path.
#[test]
fn two_roots_sharing_a_marked_flow_list_it_once() {
    let answer = list([
        row(PERSONA, "persona", false, None),
        row(SECOND, "persona", false, None),
        row(FLOW, "flow", true, Some(&[PERSONA, SECOND])),
    ]);
    let offers = offers(current(&answer, 1));
    let flow = release(FLOW, "1.0.0");
    for root in [PERSONA, SECOND] {
        let offer = offers
            .of(root)
            .expect("a parent of a marked flow offers it");
        assert!(!offer.marked);
        assert_eq!(offer.affected, std::slice::from_ref(&flow));
        assert_eq!(
            offer.lines(),
            ["@example/flow-board-tidy 1.0.0 needs approval."]
        );
    }
    let rows = offers.unlisted(None);
    assert_eq!(subjects(&rows), [(FLOW.into(), "1.0.0".into(), true)]);
    // Listed publicly, the personas' own rows hide nothing of the flow.
    let public = [
        package(PERSONA, "persona", "1.0.0"),
        package(SECOND, "persona", "1.0.0"),
    ];
    assert_eq!(subjects(&offers.unlisted(Some(&public))), subjects(&rows));
}

/// The public list takes the place of a row of its own only where it shows
/// the package itself, at whatever version: the offer still opens on the
/// version selected here. A kind newer than this app isn't shown, so it
/// hides nothing; a failed or unread list hides nothing either.
#[test]
fn only_a_shown_public_package_takes_the_place_of_a_row_of_its_own() {
    let answer = list([
        row(FLOW, "flow", true, None),
        row(SKILL, "skill", true, None),
    ]);
    let offers = offers(current(&answer, 1));
    let newer = [package(FLOW, "flow", "2.0.0")];
    assert_eq!(
        subjects(&offers.unlisted(Some(&newer))),
        [(SKILL.into(), "1.0.0".into(), true)]
    );
    assert_eq!(offers.of(FLOW).unwrap().subject, release(FLOW, "1.0.0"));
    let newer_kind = [package(FLOW, "theme", "1.0.0")];
    assert_eq!(newer_kind[0].kind, Kind::Other);
    assert_eq!(offers.unlisted(Some(&newer_kind)).len(), 2);
    assert_eq!(offers.unlisted(Some(&[])).len(), 2);
    assert_eq!(offers.unlisted(None).len(), 2);
    assert!(offers.unlisted_row(Some(&newer), FLOW, "1.0.0").is_none());
    assert!(offers.unlisted_row(None, FLOW, "1.0.0").is_some());
    assert!(offers.unlisted_row(None, FLOW, "2.0.0").is_none());
}

/// Neither an unmarked release, one no longer selected, two selections of
/// one name, a kind this app can't show, nor a list that isn't current
/// offers anything.
#[test]
fn only_a_uniquely_selected_marked_release_of_a_shown_kind_is_offered() {
    let mut previous = row(FLOW, "flow", true, None);
    previous["pinned"] = json!(false);
    previous["here"] = json!("active");
    let mut twice = row(SECOND, "persona", true, None);
    twice["version"] = json!("2.0.0");
    let answer = list([
        row(SKILL, "skill", false, None),
        previous,
        row(SECOND, "persona", true, None),
        twice,
        row("@example/new-kind", "theme", true, None),
    ]);
    let held = offers(current(&answer, 1));
    assert!(held.unlisted(None).is_empty());
    for name in [SKILL, FLOW, SECOND, "@example/new-kind"] {
        assert!(held.of(name).is_none(), "{name}");
    }
    let marked = list([row(FLOW, "flow", true, None)]);
    let stale = Inventory {
        answer: Some(&marked),
        current: false,
        revision: 1,
    };
    assert!(retired(&offers(stale)));
}

/// The offers `offers` leave after `inventory`, as they were when the
/// facts leave them unchanged.
fn follow(
    offers: &Offers,
    inventory: Inventory<'_>,
    origin: Option<&AttemptOrigin>,
    rereading: bool,
) -> Offers {
    offers
        .follow(&Facts {
            inventory,
            origin,
            rereading,
        })
        .unwrap_or_else(|| offers.clone())
}

/// While the same connection and service read the list again, the offers
/// stay, not current; a replaced service, a lost connection, a failed
/// read or a read that no longer marks the release retires them.
#[test]
fn offers_stay_through_a_reread_on_the_same_service_only() {
    let marked = list([row(FLOW, "flow", true, None)]);
    let cleared = list([row(FLOW, "flow", false, None)]);
    let here = origin(1, "projects", 1);
    let held = follow(&Offers::default(), current(&marked, 1), Some(&here), false);
    assert!(held.current());
    assert_eq!(held.unlisted(None).len(), 1);
    let reading = Inventory {
        answer: Some(&marked),
        current: false,
        revision: 2,
    };
    // A directory that learned the computer's id changes nothing.
    let mut named = here.clone();
    named.computer = Some("another-id".into());
    let kept = follow(&held, reading, Some(&named), true);
    assert!(!kept.current());
    assert_eq!(kept.unlisted(None), held.unlisted(None));
    // The same reread, a second time, keeps them still: nothing changes.
    let facts = Facts {
        inventory: reading,
        origin: Some(&here),
        rereading: true,
    };
    assert_eq!(kept.follow(&facts), None);

    for (why, now, rereading) in [
        ("replaced service", Some(origin(1, "projects-2", 2)), true),
        ("restarted watch", Some(origin(1, "projects", 2)), true),
        ("new connection", Some(origin(2, "projects", 1)), true),
        ("lost connection", None, true),
        ("failed read", Some(here.clone()), false),
    ] {
        assert!(
            retired(&follow(&kept, reading, now.as_ref(), rereading)),
            "{why}"
        );
    }
    let read_again = follow(&kept, current(&cleared, 3), Some(&here), false);
    assert!(read_again.current());
    assert!(read_again.unlisted(None).is_empty());
    // Read before the watch proved its service: the first service it proves
    // keeps them through the reread that proof asks for, on the same
    // connection only.
    let mut early = here.clone();
    early.service = None;
    let unproven = follow(&Offers::default(), current(&marked, 1), Some(&early), false);
    assert_eq!(unproven.unlisted(None).len(), 1);
    let proven = follow(&unproven, reading, Some(&here), true);
    assert!(!proven.current());
    assert_eq!(proven.unlisted(None).len(), 1);
    assert!(retired(&follow(
        &unproven,
        reading,
        Some(&origin(2, "projects", 1)),
        true
    )));
    // Read with no local connection proven, nothing outlasts a reread.
    let unlinked = follow(&Offers::default(), current(&marked, 1), None, false);
    assert_eq!(unlinked.unlisted(None).len(), 1);
    assert!(retired(&follow(&unlinked, reading, Some(&here), true)));
}

/// The chips and the words typed narrow the rows of their own after the
/// public list has hidden its own, by kind, full name or version.
#[test]
fn rows_of_their_own_narrow_by_chip_name_and_version() {
    let mut skill = row(SKILL, "skill", true, None);
    skill["version"] = json!("3.1.4");
    let answer = list([row(FLOW, "flow", true, None), skill]);
    let offers = offers(current(&answer, 1));
    let names = |chip, query: &str| {
        shown(offers.unlisted(None), chip, query)
            .iter()
            .map(|offer| offer.subject.package.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(Chip::All, ""), [FLOW, SKILL]);
    assert_eq!(names(Chip::Flows, ""), [FLOW]);
    assert_eq!(names(Chip::Skills, ""), [SKILL]);
    assert!(names(Chip::Plugins, "").is_empty());
    assert_eq!(names(Chip::All, " BOARD-tidy "), [FLOW]);
    assert_eq!(names(Chip::All, "3.1"), [SKILL]);
    assert!(names(Chip::Flows, "3.1").is_empty());
    // A public flow hidden by the Skills chip still takes the flow's place.
    let public = [package(FLOW, "flow", "1.0.0")];
    assert!(shown(offers.unlisted(Some(&public)), Chip::Flows, "").is_empty());
    assert_eq!(
        offers.unlisted(None)[1].row_line(),
        "Skill \u{00b7} 3.1.4 \u{00b7} Needs approval"
    );
    assert_eq!(approval_needed("Studio"), "Approval needed on Studio");
}

#[test]
fn the_installed_list_names_kinds_as_the_catalog_does() {
    for (word, kind) in [
        ("plugin", Kind::Plugin),
        ("skill", Kind::Skill),
        ("flow", Kind::Flow),
        ("persona", Kind::Persona),
        ("memory-profile", Kind::MemoryProfile),
        ("ability", Kind::Ability),
        ("theme", Kind::Other),
    ] {
        assert_eq!(kind_of(word), kind);
    }
}

/// Rows of their own come after the public packages and before the
/// directory's entries, by full name.
#[test]
fn rows_of_their_own_step_between_the_packages_and_the_directory() {
    let answer = list([
        row(SKILL, "skill", true, None),
        row(FLOW, "flow", true, None),
    ]);
    let offers = offers(current(&answer, 1));
    let public = [package(PERSONA, "persona", "1.0.0")];
    let packages: Vec<&Package> = public.iter().collect();
    let local = offers.unlisted(Some(&public));
    let all: Value =
        serde_json::from_str(fixture!("connectors-directory-v1/replies.json")).unwrap();
    let body: Value = serde_json::from_str(all["snapshot"]["body"].as_str().unwrap()).unwrap();
    let entry: crate::wire::cloud_catalog::directory::Entry =
        serde_json::from_value(body["entries"][0].clone()).unwrap();
    assert_eq!(entry.id, "paper");
    assert_eq!(
        crate::panes::catalog::rows(&[], &[], &[], &packages, &local, &[], &[&entry]),
        [
            Pick::Package(PERSONA.into()),
            Pick::LocalOnly {
                name: FLOW.into(),
                version: "1.0.0".into()
            },
            Pick::LocalOnly {
                name: SKILL.into(),
                version: "1.0.0".into()
            },
            Pick::Entry("paper".into()),
        ]
    );
}

/// A poll that finds the same list over the same link changes nothing and
/// copies no row: every holder shares the one snapshot. A new revision is
/// read into a new, newer snapshot, and a changed release takes the place
/// of the old one's row.
#[test]
fn an_unchanged_list_keeps_one_shared_snapshot() {
    let marked = list([row(FLOW, "flow", true, None)]);
    let here = origin(1, "projects", 1);
    let facts = Facts {
        inventory: current(&marked, 1),
        origin: Some(&here),
        rereading: false,
    };
    let first = Offers::default().follow(&facts).expect("a first read");
    assert_eq!(first.follow(&facts), None);
    assert_eq!(first.follow(&facts), None);
    let held = first.clone();
    assert!(held.same(&first));
    assert!(std::ptr::eq(
        held.of(FLOW).unwrap(),
        first.of(FLOW).unwrap()
    ));
    // The directory learning which computer this is changes nothing.
    let mut named = here.clone();
    named.computer = Some("another-id".into());
    assert_eq!(
        first.follow(&Facts {
            origin: Some(&named),
            ..facts
        }),
        None
    );

    let again = first
        .follow(&Facts {
            inventory: current(&marked, 2),
            ..facts
        })
        .expect("a new revision is read again");
    assert!(!again.same(&first) && again.newer_than(&first));
    assert_eq!(again.unlisted(None), first.unlisted(None));

    let mut later = row(FLOW, "flow", true, None);
    later["version"] = json!("2.0.0");
    let later = list([later]);
    let replaced = again
        .follow(&Facts {
            inventory: current(&later, 3),
            ..facts
        })
        .expect("a changed release is read");
    assert!(replaced.unlisted_row(None, FLOW, "1.0.0").is_none());
    assert_eq!(
        replaced
            .unlisted_row(None, FLOW, "2.0.0")
            .map(|offer| &offer.subject),
        Some(&release(FLOW, "2.0.0"))
    );
}

/// Reading the graph once for every release offers exactly what reading it
/// for each release on its own would: shared and three-deep paths, a cycle,
/// two selections of one name, an unmarked list and the four recorded
/// installed lists.
#[test]
fn one_reading_of_the_graph_offers_what_each_release_would() {
    let mut conflicting = row(SKILL, "skill", true, None);
    conflicting["version"] = json!("2.0.0");
    let mut lists = transitions();
    lists.extend([
        list([
            row(PERSONA, "persona", false, None),
            row(SECOND, "persona", false, None),
            row(FLOW, "flow", true, Some(&[PERSONA, SECOND])),
        ]),
        list([
            row(PERSONA, "persona", false, None),
            row(SECOND, "persona", false, Some(&[PERSONA])),
            row(FLOW, "flow", true, Some(&[SECOND])),
        ]),
        list([
            row(PERSONA, "persona", true, Some(&[FLOW])),
            row(FLOW, "flow", false, Some(&[PERSONA])),
        ]),
        list([
            row(SKILL, "skill", true, None),
            conflicting,
            row(FLOW, "flow", true, None),
        ]),
        list([row(FLOW, "flow", false, None)]),
    ]);
    for (at, answer) in lists.iter().enumerate() {
        let inventory = current(answer, 1);
        let mut once: Vec<_> = inventory
            .affected_approvals()
            .into_iter()
            .map(|(row, affected)| (release(&row.name, &row.version), affected))
            .collect();
        once.sort_by(|a, b| a.0.package.cmp(&b.0.package));
        let mut each: Vec<_> = answer
            .read()
            .unwrap()
            .iter()
            .filter(|row| matches!(row.local, crate::wire::projects::kinds::Local::Selected(_)))
            .filter_map(|row| {
                let subject = release(&row.name, &row.version);
                Some((subject.clone(), inventory.affected_approval(&subject)?))
            })
            .collect();
        each.sort_by(|a, b| a.0.package.cmp(&b.0.package));
        assert_eq!(once, each, "list {at}");
    }
}
