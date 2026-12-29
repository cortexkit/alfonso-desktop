//! The one list of several computers' permissions, over made-up lists and
//! over Approvals' recorded list of a permission that counts on two.

use serde_json::{Value, json};

use super::super::Connections;
use super::*;
use crate::clock::Zone;
use crate::wire::health::ModuleNames;
use crate::wire::permissions::inventory;

const LAPTOP: &str = "75bc40e39a2f6d18c4b7e0a3d5f1c8b2";
const STUDIO: &str = "f358a05c4d1e9b27a6c3e8f0b5d2a7c1";
const SHED: &str = "2d90b7e4c61f4a3895d2e07ab84c1f63";
const NOW: i64 = 1_792_852_500_000;
const HOUR: i64 = 3_600_000;

/// An ordinary row: `id` in `plexus`, held by the agent `holder`.
fn row(id: &str, holder: &str, subject: &str) -> Value {
    json!({
        "id": id, "module": "plexus", "scope": "action_rule",
        "subject_label": subject, "scope_label": "to anyone",
        "granted_at_ms": NOW - HOUR,
        "holder": {"kind": "agent", "agent_id": holder},
    })
}

/// A row of the record `digest`, for the laptop and studio, as the computer
/// `serving` lists it.
fn shared(id: &str, digest: char, serving: &str) -> Value {
    let mut row = row(id, "cedar", "Calendar");
    let computer = |machine: &str, name: &str| {
        json!({
            "machine_id": machine, "name": name, "name_source": "paired", "reason": null,
            "result_at_ms": NOW - HOUR, "revision": 1, "state": "applied",
            "this_computer": machine == serving,
        })
    };
    row["fleet"] = json!({
        "computers": [computer(LAPTOP, "laptop"), computer(STUDIO, "studio")],
        "grant_id": "7c1f".repeat(8),
        "record_digest": digest.to_string().repeat(64),
        "row_key": "calendar", "revoke_all": true,
    });
    row
}

fn held(rows: &[Value]) -> Permissions {
    let mut held = Permissions::default();
    held.begin_read();
    held.apply_read(inventory(&json!({
        "version": "v",
        "modules": [{"module": "plexus", "status": "ok", "grants": rows}],
    })));
    held
}

/// One paired computer of a test: its machine id, name, how it can be read
/// and what is held of it.
struct Peer(
    &'static str,
    &'static str,
    Reach,
    Permissions,
    Removals,
    Option<i64>,
);

impl Peer {
    fn ready(machine: &'static str, name: &'static str, rows: &[Value]) -> Self {
        Self(
            machine,
            name,
            Reach::Ready,
            held(rows),
            Removals::default(),
            Some(NOW),
        )
    }

    fn there(&self) -> There<'_> {
        There {
            machine: self.0,
            name: self.1,
            reach: self.2,
            held: &self.3,
            removals: &self.4,
            read_at: self.5,
        }
    }
}

fn drawn(here: &Permissions, peers: &[Peer], workers: Workers) -> View {
    let names = ModuleNames::default();
    let there: Vec<There<'_>> = peers.iter().map(Peer::there).collect();
    view(
        &Here {
            held: here,
            removals: &Removals::default(),
            machine: Some(LAPTOP),
            everywhere: None,
        },
        &there,
        &Model::sample(0),
        Shown {
            alfonso: None,
            names: &names,
            computers: None,
            called: &Default::default(),
            connections: Connections::default(),
            computer: None,
            zone: Zone::Utc,
        },
        workers,
        None,
        NOW,
    )
}

fn list(view: View) -> List {
    match view {
        View::List(list) => *list,
        View::Reading => panic!("still reading"),
        View::Failed(reason) => panic!("failed: {reason}"),
    }
}

/// Each row as its computer, its id and what it says of where it counts.
fn rows(list: &List) -> Vec<(Option<&str>, &str, Option<&str>)> {
    list.given
        .iter()
        .chain(list.workers.iter().flat_map(|workers| &workers.groups))
        .flat_map(|group| &group.rows)
        .map(|row| {
            (
                row.there.as_ref().map(|place| place.name.as_str()),
                row.id.id.as_str(),
                row.only.as_deref(),
            )
        })
        .collect()
}

/// Two computers give one Fonso a permission under the same id. They are two
/// permissions, in the Fonso's one group, and each says where it counts.
#[test]
fn the_same_id_on_two_computers_is_two_rows_in_one_group() {
    let here = held(&[row("1", "cedar", "Notion"), row("2", "marble", "Gmail")]);
    let studio = Peer::ready(STUDIO, "studio", &[row("1", "cedar", "Notion")]);
    let list = list(drawn(&here, &[studio], Workers::default()));
    assert_eq!(list.given.len(), 2);
    assert_eq!(
        rows(&list),
        [
            (None, "1", Some("only on this computer")),
            (Some("studio"), "1", Some("only on studio")),
            (None, "2", None),
        ],
        "a group of this computer's rows alone says nothing"
    );
    assert_eq!(list.count, "3");
    let [one, other] = &list.given[0].rows[..] else {
        panic!("two rows");
    };
    assert_ne!(one.name(), other.name(), "a screen reader tells them apart");
    assert!(other.called().ends_with("on studio"));
}

/// Rows without a record are never one, however alike. Those of one record
/// stand once: from this computer's list where it has them, else from one
/// that can be revoked from.
#[test]
fn a_record_stands_once_wherever_it_is_listed() {
    let here = held(&[shared("9", 'a', LAPTOP)]);
    let studio = |reach| {
        Peer(
            STUDIO,
            "studio",
            reach,
            held(&[shared("4", 'a', STUDIO), shared("5", 'b', STUDIO)]),
            Removals::default(),
            Some(NOW),
        )
    };
    let shed = Peer::ready(SHED, "shed", &[shared("7", 'b', SHED)]);
    let joined = list(drawn(
        &here,
        &[studio(Reach::Ready), shed],
        Workers::default(),
    ));
    assert_eq!(
        rows(&joined),
        [(None, "9", None), (Some("studio"), "5", None)]
    );
    let shed = Peer::ready(SHED, "shed", &[shared("7", 'b', SHED)]);
    let away = list(drawn(
        &here,
        &[studio(Reach::Away), shed],
        Workers::default(),
    ));
    assert_eq!(
        rows(&away),
        [(None, "9", None), (Some("shed"), "7", None)],
        "the one that can be revoked from"
    );
}

/// Approvals' own recorded list, as this computer and another give it: the
/// permission stands once, and "This computer" stands beside this one even
/// where another computer's list is the one shown.
#[test]
fn a_recorded_permission_of_two_computers_is_one_row() {
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/permissions-fleet-v1.7/served-list-applied.json"
    ))
    .unwrap();
    let mut here = Permissions::default();
    here.begin_read();
    here.apply_read(inventory(&recorded["reply"]));
    let mut there = recorded["reply"].clone();
    let computers = there
        .pointer_mut("/modules/0/grants/0/fleet/computers")
        .and_then(Value::as_array_mut)
        .unwrap();
    let mine = computers
        .iter()
        .find(|computer| computer["this_computer"] == true)
        .unwrap()["machine_id"]
        .as_str()
        .unwrap()
        .to_owned();
    for computer in computers {
        let was = computer["machine_id"] == *mine;
        computer["this_computer"] = (!was).into();
    }
    let peer = |reply: &Value| {
        let mut held = Permissions::default();
        held.begin_read();
        held.apply_read(inventory(reply));
        Peer(
            STUDIO,
            "studio",
            Reach::Ready,
            held,
            Removals::default(),
            Some(NOW),
        )
    };
    let own = list(drawn(&here, &[], Workers::default()));
    let both = list(drawn(&here, &[peer(&there)], Workers::default()));
    assert_eq!(rows(&both), rows(&own));

    let names = ModuleNames::default();
    let peer = peer(&there);
    let elsewhere = list(view(
        &Here {
            held: &held(&[]),
            removals: &Removals::default(),
            machine: Some(&mine),
            everywhere: None,
        },
        &[peer.there()],
        &Model::sample(0),
        Shown {
            alfonso: None,
            names: &names,
            computers: None,
            called: &Default::default(),
            connections: Connections::default(),
            computer: None,
            zone: Zone::Utc,
        },
        Workers::default(),
        None,
        NOW,
    ));
    let Some(SharedRow::Card(card)) = &elsewhere.given[0].rows[0].shared else {
        panic!("a permission of several computers");
    };
    for computer in &card.computers {
        assert_eq!(
            computer.this_computer.is_some(),
            computer.machine_id == mine,
            "{}",
            computer.name
        );
    }
}

/// The page says of each computer it can't read what it shows of it, and
/// keeps the rows it read before, quiet, with their buttons off.
#[test]
fn a_computer_that_cant_be_read_has_a_line_and_its_rows_stay() {
    let here = held(&[row("1", "cedar", "Notion")]);
    let peer = |reach, read_at: Option<i64>| {
        let rows = [row("1", "cedar", "Gmail")];
        Peer(
            STUDIO,
            "studio",
            reach,
            if read_at.is_some() {
                held(&rows)
            } else {
                Permissions::default()
            },
            Removals::default(),
            read_at,
        )
    };
    let before = Some(NOW - 3 * HOUR);
    for (reach, read_at, line, off) in [
        (
            Reach::Away,
            before,
            "studio isn\u{2019}t connected. Its permissions are as of 3h ago.",
            "studio isn\u{2019}t connected.",
        ),
        (
            Reach::Failed,
            before,
            "studio couldn\u{2019}t be read. Its permissions are as of 3h ago.",
            "studio couldn\u{2019}t be read.",
        ),
        (
            Reach::Older,
            before,
            "studio needs an update to show its permissions here.",
            "studio needs an update.",
        ),
    ] {
        let list = list(drawn(&here, &[peer(reach, read_at)], Workers::default()));
        assert_eq!(list.missing, [line]);
        let there = list.given[0].rows[1].there.as_ref().unwrap();
        assert_eq!(there.off.as_deref(), Some(off));
        assert!(list.given[0].rows[0].there.is_none());
    }
    for (reach, line) in [
        (
            Reach::Away,
            "studio isn\u{2019}t connected, so its permissions aren\u{2019}t here.",
        ),
        (
            Reach::Failed,
            "studio couldn\u{2019}t be read, so its permissions aren\u{2019}t here.",
        ),
    ] {
        let list = list(drawn(&here, &[peer(reach, None)], Workers::default()));
        assert_eq!(list.missing, [line]);
        assert_eq!(rows(&list), [(None, "1", None)]);
    }
    let renewing = list(drawn(
        &here,
        &[peer(Reach::Reading, before)],
        Workers::default(),
    ));
    assert_eq!(renewing.missing, Vec::<String>::new());
    assert!(
        renewing.given[0].rows[1]
            .there
            .as_ref()
            .unwrap()
            .off
            .is_some()
    );
}

/// The first answer shows the page, whichever computer it comes from, and
/// nothing is said to be empty before each has answered.
#[test]
fn the_first_answer_shows_the_page_and_an_empty_one_waits_for_the_rest() {
    let unread = Permissions::default();
    let studio = || Peer::ready(STUDIO, "studio", &[row("1", "cedar", "Notion")]);
    let list_of = list(drawn(&unread, &[studio()], Workers::default()));
    assert_eq!(
        rows(&list_of),
        [(Some("studio"), "1", Some("only on studio"))]
    );
    let mut waiting = Peer::ready(STUDIO, "studio", &[]);
    waiting.2 = Reach::Reading;
    waiting.3 = Permissions::default();
    waiting.5 = None;
    assert!(matches!(
        drawn(&held(&[]), &[waiting], Workers::default()),
        View::Reading
    ));
    let empty = list(drawn(
        &held(&[]),
        &[Peer::ready(STUDIO, "studio", &[])],
        Workers::default(),
    ));
    assert!(empty.empty.is_some());
    let mut failed = Permissions::default();
    failed.begin_read();
    failed.apply_read(Err("Approvals didn\u{2019}t answer.".into()));
    let list_of = list(drawn(&failed, &[studio()], Workers::default()));
    assert_eq!(list_of.missing, ["Approvals didn\u{2019}t answer."]);
    assert_eq!(rows(&list_of).len(), 1);
}

/// The arrow keys go through the rows in the order the page draws them, and
/// another computer's answer moves none of this computer's.
#[test]
fn the_keys_go_through_the_rows_as_drawn() {
    let mut danger = row("5", "cedar", "Whole computer");
    danger["group"] = "danger".into();
    let mut worker = row("6", "cedar", "Example.com");
    worker["holder"] = json!({"kind": "worker", "agent_id": "cedar"});
    let here = held(&[
        row("1", "cedar", "Notion"),
        shared("9", 'a', LAPTOP),
        worker.clone(),
    ]);
    let peers = [
        Peer::ready(
            STUDIO,
            "studio",
            &[
                row("1", "marble", "Notion"),
                worker,
                danger,
                shared("4", 'a', STUDIO),
            ],
        ),
        Peer::ready(SHED, "shed", &[row("1", "cedar", "Notion")]),
    ];
    let there: Vec<There<'_>> = peers.iter().map(Peer::there).collect();
    for open in [false, true] {
        let workers = Workers { open };
        let keys: Vec<(Option<&str>, &str)> = listed(&here, &there, None, workers)
            .iter()
            .map(|row| {
                let name = row.source.checked_sub(1).map(|at| there[at].name);
                (name, row.grant.id.as_str())
            })
            .collect();
        let drawn = list(drawn(&here, &peers, workers));
        let drawn: Vec<(Option<&str>, &str)> = rows(&drawn)
            .into_iter()
            .map(|(name, id, _)| (name, id))
            .collect();
        assert_eq!(keys, drawn, "workers shown: {open}");
        assert_eq!(keys[0], (Some("studio"), "5"), "a dangerous one is first");
        assert_eq!(keys[1..3], [(None, "1"), (None, "9")]);
    }
    let own = listed(&here, &[], None, Workers::default());
    assert_eq!(own.iter().map(|row| row.index).collect::<Vec<_>>(), [0, 1]);
}

/// A "no" and a permission that waits are signed on the computer that lists
/// them: here they say so and have no button.
#[test]
fn what_is_signed_on_another_computer_says_so_and_offers_nothing() {
    let mut no = shared("7", 'c', STUDIO);
    let fleet = no["fleet"].as_object_mut().unwrap();
    let id = fleet.remove("grant_id").unwrap();
    fleet.insert("deny_id".into(), id);
    no["effect"] = "deny".into();
    no["line"] = "No Fonso may use Notion.".into();
    let mut waits = shared("8", 'd', STUDIO);
    waits["waiting"] = json!({"reason": "needs_check"});
    let here = held(&[]);
    let one = list(drawn(
        &here,
        &[Peer::ready(STUDIO, "studio", &[no.clone(), waits])],
        Workers::default(),
    ));
    let standings: Vec<_> = one.given[0]
        .rows
        .iter()
        .map(|row| row.standing.clone().unwrap())
        .collect();
    assert_eq!(
        standings[0],
        Standing::NoThere {
            line: "Not allowed on studio. Change it there.".into()
        }
    );
    let Standing::Waiting { line, asks, .. } = &standings[1] else {
        panic!("it waits");
    };
    assert_eq!(line, "Needs your confirmation on studio");
    assert!(!asks);
    assert!(one.confirm.is_none());
    let two = list(drawn(
        &here,
        &[
            Peer::ready(STUDIO, "studio", std::slice::from_ref(&no)),
            Peer::ready(SHED, "shed", &[no]),
        ],
        Workers::default(),
    ));
    assert_eq!(
        two.given[0].rows[0].standing,
        Some(Standing::NoThere {
            line: "Not allowed on studio and 1 more. Change it there.".into()
        })
    );
}

/// The question and the review name the computer, and so does the operation
/// the input gate is asked for: a press for one never counts for another.
#[test]
fn the_question_the_review_and_the_operation_name_the_computer() {
    let studio = Peer::ready(
        STUDIO,
        "studio",
        &[row("1", "cedar", "Notion"), shared("4", 'a', STUDIO)],
    );
    let there = studio.there();
    let grants = &studio.3.inventory.as_ref().unwrap().grants;
    let names = ModuleNames::default();
    let shown = Shown {
        alfonso: None,
        names: &names,
        computers: None,
        called: &Default::default(),
        connections: Connections::unsaid(),
        computer: Some("studio"),
        zone: Zone::Utc,
    };
    let model = Model::sample(0);
    let asked = question(&there, &model, &grants[0], &shown);
    assert_eq!(asked.title, "Revoke this on studio?");
    assert_eq!(
        asked.paragraphs,
        ["For: A Fonso", "Permission: Notion", "Scope: To anyone"]
    );
    let alone = review(
        &there,
        &model,
        &Default::default(),
        &grants[1],
        RemovalScope::ThisComputer,
    )
    .unwrap();
    assert_eq!(alone.title, "Revoke this on studio?");
    assert_eq!(alone.confirm.as_deref(), Some("Revoke on studio"));
    assert_eq!(alone.choices[0].title, "On studio");
    let all = review(
        &there,
        &model,
        &Default::default(),
        &grants[1],
        RemovalScope::AllComputers,
    )
    .unwrap();
    assert_eq!(all.title, "Revoke this permission?");
    for paired in [&alone, &all] {
        assert_eq!(paired.footer, Some(super::super::FOOTER), "studio asks");
    }
    let operation = all.operation().unwrap();
    assert_ne!(
        operation_on(STUDIO, operation.clone()),
        operation_on(SHED, operation.clone())
    );
    assert_ne!(operation_on(STUDIO, operation.clone()), operation);
}

/// A permission this computer lists too, whose removal on all computers only
/// another one can start: the row offers it, the review shows this computer's
/// choices, and it goes through the one that lists it so and can be reached.
#[test]
fn a_removal_everywhere_goes_through_a_computer_that_can_start_it() {
    let mut mine = shared("9", 'a', LAPTOP);
    mine["fleet"]["revoke_all"] = false.into();
    let here = held(&[mine]);
    let grant = &here.inventory.as_ref().unwrap().grants[0];
    let mut studio = Peer::ready(STUDIO, "studio", &[shared("4", 'a', STUDIO)]);
    let scopes_of = |list: List| match &list.given[0].rows[0].shared {
        Some(SharedRow::Card(card)) => card.scopes.unwrap(),
        _ => panic!("a permission of several computers"),
    };
    let alone = scopes_of(list(drawn(&here, &[], Workers::default())));
    assert!(alone.this_computer && !alone.all_computers);
    {
        let there = [studio.there()];
        let (one, row) = through(&there, grant).unwrap();
        assert_eq!((one.machine, row.id.as_str()), (STUDIO, "4"));
    }
    let model = Model::sample(0);
    let removals = Removals::default();
    let all = review_through(
        &here,
        &removals,
        &model,
        &Default::default(),
        grant,
        RemovalScope::AllComputers,
    )
    .unwrap();
    let titles: Vec<&str> = all.choices.iter().map(|one| one.title.as_str()).collect();
    assert_eq!(titles, ["On this computer", "On all computers"]);
    assert_eq!(all.identity.id, "9", "this computer's row");
    assert_eq!(all.footer, Some(super::super::FOOTER), "studio asks");
    let mine_alone = review_through(
        &here,
        &removals,
        &model,
        &Default::default(),
        grant,
        RemovalScope::ThisComputer,
    )
    .unwrap();
    assert_eq!(mine_alone.footer, None, "done at the press");

    studio.2 = Reach::Away;
    assert!(through(&[studio.there()], grant).is_none());
    studio.2 = Reach::Ready;
    let both = scopes_of(list(drawn(&here, &[studio], Workers::default())));
    assert!(both.this_computer && both.all_computers);
}
