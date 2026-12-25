//! The listed computers and their links, worked out from evidence alone:
//! the directory's id for this computer, the paired inventory and the
//! binding table's links, each case from the rules of who is listed, who
//! leaves and which link may be used, with the sequence numbers the driver
//! is handed.

use std::collections::BTreeSet;

use super::*;
use crate::source::quick_sessions::recorders::Recorder;

const HERE: &str = "11111111111111111111111111111111";
const OTHER_HERE: &str = "22222222222222222222222222222222";
const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccc";

fn key(id: &str) -> OwnerKey {
    OwnerKey::new(id)
}

/// One link a paired fingerprint is bound over.
#[derive(Clone)]
struct Bound {
    number: u64,
    link: Arc<Recorder>,
    current: bool,
    name: Option<&'static str>,
}

/// The evidence one pass sees, kept as owned values.
#[derive(Clone, Default)]
struct World {
    this_computer: Option<&'static str>,
    paired: Vec<(&'static str, Option<&'static str>)>,
    routes: BTreeMap<&'static str, Bound>,
}

impl World {
    fn here() -> Self {
        Self {
            this_computer: Some(HERE),
            ..Self::default()
        }
    }

    /// Pair `fingerprint` as computer `machine`.
    fn pair(mut self, fingerprint: &'static str, machine: Option<&'static str>) -> Self {
        self.paired.push((fingerprint, machine));
        self
    }

    /// Bind `fingerprint` over `link` under the binding table's `number`.
    fn route(mut self, fingerprint: &'static str, number: u64, link: &Arc<Recorder>) -> Self {
        self.routes.insert(
            fingerprint,
            Bound {
                number,
                link: link.clone(),
                current: true,
                name: None,
            },
        );
        self
    }

    fn observe(&self, owners: &mut Owners) -> Outcome {
        self.observe_dropping(owners, &[])
    }

    fn observe_dropping(&self, owners: &mut Owners, dropped: &[&str]) -> Outcome {
        let evidence = Evidence {
            this_computer: self.this_computer,
            local: None,
            paired: self
                .paired
                .iter()
                .map(|(fingerprint, box_id)| PairedComputer {
                    fingerprint,
                    box_id: *box_id,
                })
                .collect(),
            routes: self
                .routes
                .iter()
                .map(|(fingerprint, bound)| {
                    let link: Arc<dyn PairedLink> = bound.link.clone();
                    (
                        (*fingerprint).to_owned(),
                        Route {
                            number: bound.number,
                            link: link.clone(),
                            conn: Conn::Paired {
                                fingerprint: (*fingerprint).to_owned(),
                                link,
                                name: bound.name.map(str::to_owned),
                            },
                            current: bound.current,
                        },
                    )
                })
                .collect(),
        };
        let dropped: BTreeSet<OwnerKey> = dropped.iter().map(|id| key(id)).collect();
        owners.observe(&evidence, &dropped)
    }
}

/// A named change of the evidence.
type Case = (&'static str, fn(World) -> World);

fn listed(outcome: &Outcome) -> Vec<&str> {
    outcome.listed.iter().map(OwnerKey::as_str).collect()
}

fn bound(outcome: &Outcome) -> Vec<(&str, u64)> {
    outcome
        .bindings
        .iter()
        .map(|binding| (binding.owner.as_str(), binding.generation))
        .collect()
}

fn exits(outcome: &Outcome) -> Vec<&str> {
    outcome.exits.iter().map(OwnerKey::as_str).collect()
}

fn standing(outcome: &Outcome, id: &str) -> Option<Standing> {
    outcome.standings.get(&key(id)).copied()
}

/// Computer B paired over `f`, listed and bound once.
fn b_bound() -> (Owners, World, Arc<Recorder>) {
    let link = Recorder::new();
    let world = World::here().pair("f", Some(B)).route("f", 1, &link);
    let mut owners = Owners::default();
    let outcome = world.observe(&mut owners);
    assert_eq!(bound(&outcome), [(B, 1)]);
    (owners, world, link)
}

#[test]
fn nothing_is_listed_before_a_directory_read_names_this_computer() {
    let link = Recorder::new();
    let world = World::default().pair("f", Some(B)).route("f", 1, &link);
    let mut owners = Owners::default();
    let outcome = world.observe(&mut owners);
    assert!(outcome.listed.is_empty());
    assert!(outcome.bindings.is_empty());
    assert!(!owners.identified());
}

#[test]
fn a_candidate_is_listed_and_bound_and_this_computer_is_listed_without_its_link() {
    let (mut owners, world, _) = b_bound();
    let outcome = world.observe(&mut owners);
    assert_eq!(listed(&outcome), [HERE, B]);
    assert_eq!(standing(&outcome, B), Some(Standing::Bound));
    // No local connection is offered here, so this computer has no link.
    assert_eq!(standing(&outcome, HERE), Some(Standing::Unavailable));
    assert!(owners.identified());
}

#[test]
fn an_entry_never_identified_is_never_listed() {
    let link = Recorder::new();
    let world = World::here()
        .pair("f", None)
        .pair("g", Some("not-a-machine-id"))
        .pair("h", Some(HERE))
        .route("f", 1, &link);
    let mut owners = Owners::default();
    let outcome = world.observe(&mut owners);
    assert_eq!(listed(&outcome), [HERE]);
    assert!(outcome.bindings.is_empty());
    assert!(outcome.exits.is_empty());
}

#[test]
fn a_computer_still_claimed_after_losing_its_proof_stays_listed_without_a_link() {
    let cases: [Case; 7] = [
        ("box id gone", |w| World {
            paired: vec![("f", None)],
            ..w
        }),
        ("box id malformed", |w| World {
            paired: vec![("f", Some("B-not-hex"))],
            ..w
        }),
        ("fingerprint shared with C", |w| World {
            paired: vec![("f", Some(B)), ("f", Some(C))],
            ..w
        }),
        ("box id shared", |w| World {
            paired: vec![("f", Some(B)), ("g", Some(B))],
            ..w
        }),
        ("fingerprint blank", |w| World {
            paired: vec![("", Some(B))],
            ..w
        }),
        ("pairing names this computer", |w| World {
            paired: vec![("f", Some(HERE))],
            ..w
        }),
        ("this computer's id cleared", |w| World {
            this_computer: None,
            ..w
        }),
    ];
    for (case, change) in cases {
        let (mut owners, world, _) = b_bound();
        let before = owners.sequence_of(&key(B));
        let outcome = change(world).observe(&mut owners);
        assert!(listed(&outcome).contains(&B), "{case}: B is listed");
        assert_eq!(standing(&outcome, B), Some(Standing::Unavailable), "{case}");
        assert!(outcome.exits.is_empty(), "{case}: nothing left");
        assert!(outcome.bindings.is_empty(), "{case}: no link");
        assert!(!listed(&outcome).contains(&C), "{case}: C never identified");
        assert_eq!(before, Some(1));
        assert_eq!(owners.sequence_of(&key(B)), None, "{case}");
    }
}

#[test]
fn a_removed_pairing_and_a_different_valid_id_take_the_computer_out() {
    let (mut owners, world, _) = b_bound();
    let outcome = World {
        paired: vec![],
        ..world
    }
    .observe(&mut owners);
    assert_eq!(exits(&outcome), [B]);
    assert_eq!(standing(&outcome, B), Some(Standing::Exit));
    assert_eq!(listed(&outcome), [HERE]);

    let (mut owners, world, link) = b_bound();
    let outcome = World {
        paired: vec![("f", Some(C))],
        ..world
    }
    .route("f", 1, &link)
    .observe(&mut owners);
    assert_eq!(exits(&outcome), [B]);
    // C is listed, but the link was made for B's pairing.
    assert_eq!(listed(&outcome), [HERE, C]);
    assert_eq!(standing(&outcome, C), Some(Standing::Unavailable));
    assert!(outcome.bindings.is_empty());
}

#[test]
fn this_computer_named_differently_takes_the_old_one_out() {
    let mut owners = Owners::default();
    World::here().observe(&mut owners);
    let outcome = World {
        this_computer: Some(OTHER_HERE),
        ..World::here()
    }
    .observe(&mut owners);
    assert_eq!(exits(&outcome), [HERE]);
    assert_eq!(listed(&outcome), [OTHER_HERE]);
}

#[test]
fn an_unchanged_link_keeps_its_number_even_renamed_and_any_change_takes_a_new_one() {
    let (mut owners, world, link) = b_bound();
    assert_eq!(bound(&world.observe(&mut owners)), [(B, 1)]);
    let mut renamed = world.clone();
    renamed.routes.get_mut("f").unwrap().name = Some("Renamed");
    assert_eq!(bound(&renamed.observe(&mut owners)), [(B, 1)]);
    // The binding table's new stay on the same link is a replacement.
    let renumbered = world.clone().route("f", 2, &link);
    assert_eq!(bound(&renumbered.observe(&mut owners)), [(B, 2)]);
    // A new link is a replacement.
    let replaced = world.clone().route("f", 2, &Recorder::new());
    assert_eq!(bound(&replaced.observe(&mut owners)), [(B, 3)]);
}

#[test]
fn a_link_withheld_and_offered_again_is_never_handed_back_under_its_old_number() {
    let (mut owners, world, link) = b_bound();
    let withdrawn = World {
        routes: BTreeMap::new(),
        ..world.clone()
    };
    let outcome = withdrawn.observe(&mut owners);
    assert_eq!(standing(&outcome, B), Some(Standing::Unavailable));
    assert!(!outcome.recheck);
    let back = world.clone().route("f", 1, &link);
    assert_eq!(bound(&back.observe(&mut owners)), [(B, 2)]);
}

#[test]
fn a_link_the_account_replaced_after_the_table_was_made_is_withheld_for_a_recheck() {
    let (mut owners, world, link) = b_bound();
    let mut stale = world.clone();
    stale.routes.get_mut("f").unwrap().current = false;
    let outcome = stale.observe(&mut owners);
    assert!(outcome.recheck);
    assert!(outcome.bindings.is_empty());
    assert_eq!(standing(&outcome, B), Some(Standing::Unavailable));
    assert!(outcome.exits.is_empty());
    // The table caught up with a new link: a fresh number.
    let caught_up = world.clone().route("f", 2, &Recorder::new());
    let outcome = caught_up.observe(&mut owners);
    assert!(!outcome.recheck);
    assert_eq!(bound(&outcome), [(B, 2)]);
    drop(link);
}

#[test]
fn a_link_made_for_one_computer_never_reaches_the_computer_its_pairing_names_next() {
    let link = Recorder::new();
    let world = World::here().pair("f", Some(A)).route("f", 1, &link);
    let mut owners = Owners::default();
    assert_eq!(bound(&world.observe(&mut owners)), [(A, 1)]);
    let changed = World {
        paired: vec![("f", Some(B))],
        ..world.clone()
    };
    let outcome = changed.observe(&mut owners);
    assert_eq!(exits(&outcome), [A]);
    assert_eq!(standing(&outcome, B), Some(Standing::Unavailable));
    // Not on later passes, nor under a new number on the same link.
    for number in [1, 1, 2, 3] {
        let outcome = changed
            .clone()
            .route("f", number, &link)
            .observe(&mut owners);
        assert!(outcome.bindings.is_empty(), "number {number}");
        assert_eq!(standing(&outcome, B), Some(Standing::Unavailable));
        assert!(outcome.exits.is_empty());
    }
    // A different link for B's pairing proves B.
    let fresh = Recorder::new();
    let outcome = changed.clone().route("f", 4, &fresh).observe(&mut owners);
    assert_eq!(bound(&outcome), [(B, 2)]);
}

#[test]
fn a_re_pair_under_a_new_fingerprint_keeps_the_computer_and_replaces_its_link() {
    let (mut owners, world, _) = b_bound();
    let repaired = World {
        paired: vec![("g", Some(B))],
        routes: BTreeMap::new(),
        ..world
    };
    let outcome = repaired.observe(&mut owners);
    assert!(outcome.exits.is_empty());
    assert_eq!(standing(&outcome, B), Some(Standing::Unavailable));
    let linked = repaired.route("g", 2, &Recorder::new());
    let outcome = linked.observe(&mut owners);
    assert!(outcome.exits.is_empty());
    assert_eq!(bound(&outcome), [(B, 2)]);
}

#[test]
fn two_computers_with_one_name_are_two_computers() {
    let (a, b) = (Recorder::new(), Recorder::new());
    let mut world = World::here()
        .pair("fa", Some(A))
        .pair("fb", Some(B))
        .route("fa", 1, &a)
        .route("fb", 2, &b);
    world.routes.get_mut("fa").unwrap().name = Some("Studio");
    world.routes.get_mut("fb").unwrap().name = Some("Studio");
    let mut owners = Owners::default();
    let outcome = world.observe(&mut owners);
    assert_eq!(bound(&outcome), [(A, 1), (B, 2)]);
    let fingerprints: Vec<_> = outcome
        .bindings
        .iter()
        .map(|binding| binding.conn.paired_fingerprint().unwrap())
        .collect();
    assert_eq!(fingerprints, ["fa", "fb"]);
}

#[test]
fn an_account_change_that_drops_a_computer_takes_it_out_even_if_it_came_back() {
    let (mut owners, world, _) = b_bound();
    let entries = [PairedComputer {
        fingerprint: "g",
        box_id: Some(C),
    }];
    assert_eq!(owners.unclaimed(&entries), [key(B)]);
    // A pairing that lost its box id still claims B.
    let claimed = [PairedComputer {
        fingerprint: "f",
        box_id: None,
    }];
    assert!(owners.unclaimed(&claimed).is_empty());
    let outcome = world.observe_dropping(&mut owners, &[B]);
    assert_eq!(exits(&outcome), [B]);
    assert_eq!(standing(&outcome, B), Some(Standing::Bound));
    assert_eq!(bound(&outcome), [(B, 2)]);
}
