//! How many computers hold a folder of one project, and when that can't be
//! said.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::*;

fn listing(projects: Value) -> Listing {
    serde_json::from_value(json!({"projects": projects, "workspaces": []})).unwrap()
}

fn project(id: &str, roots: Value) -> Value {
    json!({"projectId": id, "name": id, "workspaceId": null, "roots": roots})
}

fn row(machine: &str) -> Value {
    json!({"machine": machine, "rootKeys": ["k"], "unkeyed": false})
}

/// This computer, A, and the paired B and C, with B and A listed for
/// `pj-x` in the directory, and B away: only the directory speaks for it.
struct Fleet {
    paired: Vec<(&'static str, Option<&'static str>)>,
    directory: Option<Locations>,
    listings: BTreeMap<&'static str, Listing>,
}

impl Fleet {
    fn new() -> Self {
        let directory = directory(
            json!([{"projectId": "pj-x", "computers": [row(A), row(B)]}]),
            json!([]),
        );
        Self {
            paired: vec![("fp-b", Some(B)), ("fp-c", Some(C))],
            directory: Some(directory),
            listings: BTreeMap::from([(A, listing(json!([project("pj-x", json!(["/a/x"]))])))]),
        }
    }

    fn with_c(mut self, projects: Value) -> Self {
        self.listings.insert(C, listing(projects));
        self
    }

    fn count(&self) -> Option<usize> {
        let computers = Computers::new(Some(A), paired(&self.paired));
        computers.folder_count("pj-x", self.directory.as_ref(), |machine| {
            self.listings.get(machine)
        })
    }
}

#[test]
fn the_approved_three_computers_are_counted_and_said() {
    let fleet = Fleet::new().with_c(json!([project("pj-x", json!(["C:\\x"]))]));
    assert_eq!(fleet.count(), Some(3));
    assert_eq!(
        computers_on_card(fleet.count()).as_deref(),
        Some("3 computers")
    );
    assert_eq!(
        computers_in_detail(fleet.count()).as_deref(),
        Some("Folders on 3 computers")
    );
    // One computer, or none, is nothing to say.
    for few in [Some(0), Some(1), None] {
        assert_eq!(
            (computers_on_card(few), computers_in_detail(few)),
            (None, None)
        );
    }
    assert_eq!(computers_on_card(Some(2)).as_deref(), Some("2 computers"));
}

#[test]
fn a_current_listing_decides_for_its_computer_even_against_the_directory() {
    let explicit_zero = [
        json!([project("pj-x", json!([]))]),
        json!([{"projectId": "pj-x", "name": "x", "workspaceId": null, "roots": [], "rootless": true}]),
        json!([project("pj-other", json!(["/c/other"]))]),
        json!([]),
    ];
    for projects in explicit_zero {
        assert_eq!(
            Fleet::new().with_c(projects.clone()).count(),
            Some(2),
            "{projects}"
        );
    }
    // A listing that says B has none outweighs the directory's row for it.
    let mut fleet = Fleet::new().with_c(json!([]));
    fleet.listings.insert(B, listing(json!([])));
    assert_eq!(fleet.count(), Some(1));
    // Without C's listing nothing covers C: the count can't be said.
    let uncovered = Fleet::new();
    assert_eq!(uncovered.count(), None);
    assert_eq!(computers_on_card(uncovered.count()), None);
    assert_eq!(computers_in_detail(uncovered.count()), None);
}

#[test]
fn incomplete_or_contradictory_evidence_never_becomes_a_folder_count() {
    let same_path = project("pj-x", json!(["/a/x"]));
    assert_eq!(Fleet::new().with_c(json!([same_path])).count(), Some(3));
    let incomplete = [
        json!([same_path, {"name":"no id", "roots":[]}]),
        json!([same_path, project("pj-x", json!([]))]),
        json!([{"projectId":"pj-x", "name":"x", "rootless":true, "roots":["/a/x"]}]),
        json!([{"projectId":"pj-x", "name":"x", "roots":[], "rootRecords":[{"root":"/a/x"}]}]),
        json!([project("pj-x", json!([""]))]),
    ];
    for rows in incomplete {
        assert_eq!(Fleet::new().with_c(rows.clone()).count(), None, "{rows}");
    }
}

#[test]
fn an_away_computer_without_a_positive_folder_fact_does_not_count() {
    let mut fleet = Fleet::new().with_c(json!([]));
    assert_eq!(fleet.count(), Some(2));
    let directory = fleet.directory.as_mut().unwrap();
    directory.projects.get_mut("pj-x").unwrap()[1]
        .root_keys
        .clear();
    assert_eq!(fleet.count(), None);
}

#[test]
fn one_link_cannot_choose_between_two_computers() {
    let inventory = paired(&[("same", Some(B)), ("same", Some(C)), ("fp-d", Some(D))]);
    let computers = Computers::new(Some(A), inventory);
    assert_eq!(machines(&computers), [(D, "fp-d")]);
}

#[test]
fn folders_count_by_computer_not_by_root() {
    let mut fleet = Fleet::new().with_c(json!([project("pj-x", json!(["/c/x", "/c/y"]))]));
    fleet.listings.insert(
        A,
        listing(json!([project("pj-x", json!(["/a/x", "/a/y", "/a/z"]))])),
    );
    assert_eq!(fleet.count(), Some(3));
    // Root records alone also show a folder.
    fleet.listings.insert(
        C,
        listing(
            json!([{"projectId": "pj-x", "name": "x", "workspaceId": null,
            "rootRecords": [{"root": "/c/x"}, {"root": "/c/y"}]}]),
        ),
    );
    assert_eq!(fleet.count(), Some(3));
}

#[test]
fn an_away_computer_and_an_unnamed_one_count_once_from_the_directory() {
    let mut fleet = Fleet::new().with_c(json!([]));
    fleet.directory = Some(directory(
        json!([{"projectId": "pj-x", "computers": [
            {"machine": A, "name": "Studio", "rootKeys": [], "unkeyed": true},
            {"machine": B, "rootKeys": ["one", "two"], "unkeyed": true},
        ]}]),
        json!([]),
    ));
    assert_eq!(fleet.count(), Some(2));
}

#[test]
fn every_gap_in_the_sources_leaves_the_count_unsaid() {
    let complete = || Fleet::new().with_c(json!([project("pj-x", json!(["/c/x"]))]));
    assert_eq!(complete().count(), Some(3));
    let mut gaps: Vec<(&str, Fleet)> = Vec::new();

    let mut skipped = complete();
    skipped.directory.as_mut().unwrap().skipped = 1;
    gaps.push(("a skipped directory entry", skipped));

    let mut unidentified = complete();
    unidentified.paired.push(("fp-unknown", None));
    gaps.push(("a paired computer with no box id", unidentified));

    let mut duplicate = complete();
    duplicate.paired.push(("fp-b-again", Some(B)));
    gaps.push(("two pairings of one box", duplicate));

    let mut stale = complete();
    stale.directory = None;
    gaps.push(("an out-of-date directory", stale));

    let mut other_computer = complete();
    other_computer.directory.as_mut().unwrap().this_computer = Some(D.into());
    gaps.push(("a directory from another computer", other_computer));

    let mut no_local = complete();
    no_local.listings.remove(A);
    gaps.push(("no current listing here", no_local));

    let contradicting = complete().with_directory(json!([row(A), row(B), row(B)]));
    gaps.push(("one computer listed twice", contradicting));

    let unpaired = complete().with_directory(json!([row(A), row(B), row(D)]));
    gaps.push(("an unpaired computer in the directory", unpaired));

    let omitted = complete().with_directory(json!([row(A)]));
    gaps.push(("an away computer the directory leaves out", omitted));

    let mut no_array = complete();
    no_array.listings.insert(
        C,
        serde_json::from_value(json!({"workspaces": []})).unwrap(),
    );
    gaps.push(("a listing with no project list", no_array));

    let unidentifiable = complete().with_c(json!([
        {"name": "x", "workspaceId": null, "roots": ["/c/x"]}
    ]));
    gaps.push(("a project with no id", unidentifiable));

    let uninterpretable = complete().with_c(json!([
        {"projectId": "pj-x", "name": "x", "workspaceId": null}
    ]));
    gaps.push((
        "the project with nothing about its folders",
        uninterpretable,
    ));

    for (gap, fleet) in gaps {
        assert_eq!(fleet.count(), None, "{gap}");
        assert_eq!(computers_on_card(fleet.count()), None, "{gap}");
    }
    let unknown_here = Computers::new(None, paired(&[("fp-b", Some(B))]));
    let fleet = complete();
    assert_eq!(
        unknown_here.folder_count("pj-x", fleet.directory.as_ref(), |machine| {
            fleet.listings.get(machine)
        }),
        None
    );
}

impl Fleet {
    fn with_directory(mut self, computers: Value) -> Self {
        self.directory = Some(directory(
            json!([{"projectId": "pj-x", "computers": computers}]),
            json!([]),
        ));
        self
    }
}

#[test]
fn the_recorded_directories_count_with_current_listings() {
    let fleet = read(fixture!("project-computers-v1/fleet-v1.1.json"));
    let here = listing(json!([
        project("pj-field", json!(["/studio/field"])),
        project("pj-plain", json!(["/studio/plain"])),
        project("pj-absent", json!(["/studio/absent"])),
    ]));
    let computers = Computers::new(fleet.this_computer.as_deref(), paired(&[("fp-b", Some(B))]));
    let only_here = |machine: &str| (machine == A).then_some(&here);
    // B is unnamed and keyed, A also has an unkeyed folder: two computers.
    assert_eq!(
        computers.folder_count("pj-field", Some(&fleet), only_here),
        Some(2)
    );
    // B has published nothing for these, so only its listing can say.
    for unpublished in ["pj-plain", "pj-absent"] {
        assert_eq!(
            computers.folder_count(unpublished, Some(&fleet), only_here),
            None
        );
    }
    let b = listing(json!([project("pj-field", json!(["/workshop/field"]))]));
    let both = |machine: &str| match machine {
        A => Some(&here),
        B => Some(&b),
        _ => None,
    };
    assert_eq!(
        computers.folder_count("pj-plain", Some(&fleet), both),
        Some(1)
    );
    assert_eq!(
        computers.folder_count("pj-absent", Some(&fleet), both),
        Some(1)
    );

    // An older member's empty directory: B's own listing speaks for it.
    let empty = read(fixture!("project-computers-v1/old-member-v1.1.json"));
    let b = listing(json!([project("pj-plain", json!(["/workshop/plain"]))]));
    let both = |machine: &str| match machine {
        A => Some(&here),
        B => Some(&b),
        _ => None,
    };
    assert_eq!(
        computers.folder_count("pj-plain", Some(&empty), both),
        Some(2)
    );

    // Sharing off: one local folder, and nobody else to ask.
    let local = read(fixture!("project-computers-v1/sharing-disabled-v1.1.json"));
    let alone = Computers::new(local.this_computer.as_deref(), []);
    let here = listing(json!([project("pj-local", json!(["/studio/local"]))]));
    assert_eq!(
        alone.folder_count("pj-local", Some(&local), |_| Some(&here)),
        Some(1)
    );

    // A reply without this computer's id counts nothing.
    let older = read(fixture!("project-computers-v1/fleet.json"));
    let unknown = Computers::new(older.this_computer.as_deref(), []);
    assert_eq!(
        unknown.folder_count("pj-field", Some(&older), |_| Some(&here)),
        None
    );
}
