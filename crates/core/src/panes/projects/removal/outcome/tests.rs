//! Every removal here is built the way the app builds one: the recorded
//! reviews of both services for each member, the person's checks, a
//! combined preview and the registry's receipt. The preview, the receipt,
//! the Chat Views counts and the status replies are synthetic, in the
//! shapes of the recordings in `fixtures/project-removal-v1`,
//! `fixtures/phone-reader-project-removal-v1` and the services' status
//! recordings, for this test's project and computers.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::projects::{
    Request,
    removal::{
        Plan, Target, preview,
        selection::{Reading, confirmation::Reviewed},
    },
};

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccc";
/// Both recorded reviews expire at this time.
const END: u64 = 1_802_592_000_000;
const NOW: u64 = END - 1;
const PROJECT: &str = "notes";
const RECEIPT: &str = "e406b4d621bd4ce9b8cb6196ecb90c5d";
const MC: Owner = Owner::MagicContext;
const AC: Owner = Owner::AgentCoordination;
const CV: Owner = Owner::ChatViews;
const SHARED: &str = "all_computers";
const LOCAL: &str = "this_computer";
/// Chat Views' counts for the one chat checked on a computer: 4 tool
/// records and 2 delivery records.
const TOOL_RECORDS: u64 = 4;
const DELIVERY_RECORDS: u64 = 2;

fn name(id: &str) -> &'static str {
    match id {
        A => "Studio",
        B => "Workshop",
        _ => "Attic",
    }
}

/// The review's list: Studio serves it, then Attic and Workshop by label.
fn computers(members: &[&str]) -> Vec<Computer> {
    [A, C, B]
        .into_iter()
        .filter(|id| members.contains(id))
        .map(|id| Computer {
            id: id.into(),
            name: name(id).into(),
            label: if id == A {
                "Studio · This computer".into()
            } else {
                name(id).into()
            },
            this_computer: id == A,
        })
        .collect()
}

fn bytes(body: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(body).unwrap())
}

/// The recorded first review each service gives on `computer`.
fn review(module: &str, computer: &str, sharing: bool) -> Vec<u8> {
    let mut answer: Value = match (module, sharing) {
        ("magic-context", true) => {
            serde_json::from_str(fixture!("mc-project-removal-v2/review-sharing-on.json")).unwrap()
        }
        ("magic-context", false) => {
            serde_json::from_str(fixture!("mc-project-removal-v2/review-sharing-off.json")).unwrap()
        }
        ("prefrontal", _) => {
            serde_json::from_str::<Value>(fixture!("prefrontal-project-removal-v1.1/review.json"))
                .unwrap()["reply"]
                .take()
        }
        (other, _) => panic!("no initial review from {other}"),
    };
    answer["result"]["computer"] = json!(computer);
    serde_json::to_vec(&answer).unwrap()
}

/// Chat Views' count of the records of the one chat checked on `computer`.
fn record_review(computer: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": {
        "computer": computer,
        "groups": [
            {"cards": TOOL_RECORDS, "chats": 1, "group": "display", "notices": 0,
                "outputBytes": 0, "outputs": 0},
            {"chats": 1, "group": "send_records", "held": 0, "records": DELIVERY_RECORDS},
        ],
        "projectId": PROJECT,
        "reviewDigest": "e7".repeat(32),
    }}))
    .unwrap()
}

/// The registration-only preview, and the matching combined preview reply
/// with one affected row for each entry of the request.
fn registration(shared: bool) -> Plan {
    preview(
        &Target::Project(PROJECT.into()),
        bytes(&json!({"result": {
            "project": {"project_id": PROJECT, "name": "field-notes"},
            "shared": shared,
            "computers": [{"machine_id": A, "name": "Studio", "folders": 1}],
            "effects": [{"code": "registration_removed"}, {"code": "folders_kept"}],
            "plan_digest": "a".repeat(64),
        }})),
    )
    .unwrap()
}

fn previewed(request: &Request, shared: bool) -> Value {
    let rows: Vec<Value> = request.params()["owners"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let ids = match entry.get("shared_with") {
                Some(list) => list.as_array().unwrap().clone(),
                None => vec![entry["computer"].clone()],
            };
            let computers: Vec<_> = ids
                .iter()
                .map(|id| json!({"id": id, "name": name(id.as_str().unwrap())}))
                .collect();
            json!({
                "computers": computers,
                "module": entry["module"],
                "scope": entry["scope"],
                "selected_groups": entry["selected"].as_array().unwrap().len(),
            })
        })
        .collect();
    json!({"result": {
        "project": {"project_id": PROJECT, "name": "field-notes"},
        "shared": shared,
        "computers": [{"machine_id": A, "name": "Studio", "folders": 1}],
        "effects": [{"code": "registration_removed"}, {"code": "folders_kept"}],
        "plan_digest": "b".repeat(64),
        "affected": rows,
        "operator_summary": "Remove project \"field-notes\" and delete the selected groups",
    }})
}

/// A confirmed removal of `picks` from a project `members` share, with
/// Magic Context's sharing off on the computers `off` names.
struct Removal {
    reviewed: Reviewed,
    progress: Progress,
    computers: Vec<Computer>,
}

fn confirmed(members: &[&str], off: &[&str], picks: &[(&str, GroupId)]) -> Removal {
    let ids: Vec<String> = members.iter().map(|id| id.to_string()).collect();
    let (mut reading, queries) = Reading::start(PROJECT, &ids).unwrap();
    for query in queries {
        let module = query.request().op().far_module().unwrap();
        let body = review(module, query.computer(), !off.contains(&query.computer()));
        reading.accept(query, &body).unwrap();
    }
    let mut selection = reading.finish(NOW).unwrap();
    let records = |id: GroupId| id.owner() == CV;
    for &(computer, id) in picks.iter().filter(|(_, id)| !records(*id)) {
        selection.set(computer, id, true).unwrap();
    }
    for &computer in members {
        let Some(query) = selection.begin_records(computer, NOW).unwrap() else {
            continue;
        };
        selection
            .accept_records(query, &record_review(computer), NOW)
            .unwrap();
        let shown = selection.record_review(computer).unwrap().clone();
        for &(_, id) in picks
            .iter()
            .filter(|(c, id)| *c == computer && records(*id))
        {
            selection.set_record(&shown, id, true, NOW).unwrap();
        }
    }
    let shared = members.len() > 1;
    let pending = selection.into_preview(NOW).unwrap();
    let reply = previewed(pending.request(), shared);
    let reviewed = pending
        .accept(&registration(shared), bytes(&reply), NOW)
        .unwrap();
    let progress = reviewed
        .progress(bytes(&json!({"result": {
            "generation": 11, "project_id": PROJECT, "removal_id": RECEIPT,
        }})))
        .unwrap();
    Removal {
        reviewed,
        progress,
        computers: computers(members),
    }
}

impl Removal {
    fn read(&mut self, owner: Owner, computer: &str, body: Vec<u8>) {
        let query = self
            .progress
            .queries()
            .into_iter()
            .find(|q| q.owner() == owner && q.computer() == computer)
            .expect("a read for this service and computer");
        self.progress.accept(query, &body).unwrap();
    }

    fn outcomes_with(&self, doubts: &Doubts) -> Outcomes {
        outcomes(
            &self.progress,
            self.reviewed.selection(),
            &self.computers,
            doubts,
        )
        .unwrap()
    }

    fn outcomes(&self) -> Outcomes {
        self.outcomes_with(&Doubts::default())
    }

    /// Each section's heading with its groups' marks, in order.
    fn marks_with(&self, doubts: &Doubts) -> Vec<(String, Vec<(GroupId, Mark)>)> {
        self.outcomes_with(doubts)
            .sections
            .into_iter()
            .map(|s| {
                let marks = s.entries.iter().map(|e| (e.group, e.mark)).collect();
                (s.heading, marks)
            })
            .collect()
    }

    fn marks(&self) -> Vec<(String, Vec<(GroupId, Mark)>)> {
        self.marks_with(&Doubts::default())
    }

    /// The one mark of the only checked group.
    fn mark_with(&self, doubts: &Doubts) -> Mark {
        let marks = self.marks_with(doubts);
        let [(_, groups)] = marks.as_slice() else {
            panic!("expected one section, got {marks:?}")
        };
        let [(_, mark)] = groups.as_slice() else {
            panic!("expected one group, got {groups:?}")
        };
        *mark
    }

    fn mark(&self) -> Mark {
        self.mark_with(&Doubts::default())
    }

    /// The mark of the group `id`, wherever it is checked first.
    fn mark_of(&self, id: GroupId) -> Mark {
        self.outcomes()
            .sections
            .iter()
            .flat_map(|s| &s.entries)
            .find(|e| e.group == id)
            .expect("the group is checked")
            .mark
    }

    /// The parts of the group `id` checked in the section `heading`.
    fn parts(&self, heading: &str, id: GroupId) -> Vec<Part> {
        self.outcomes()
            .sections
            .into_iter()
            .find(|s| s.heading == heading)
            .and_then(|s| s.entries.into_iter().find(|e| e.group == id))
            .expect("the group in that section")
            .parts
    }
}

/// A status reply from Magic Context or Agent Coordination that has the
/// removal's receipt.
fn known(computer: &str, groups: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": {
        "computer": computer, "groups": groups, "receipt": "known", "removal_id": RECEIPT,
    }}))
    .unwrap()
}

fn no_receipt(computer: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"result": {
        "computer": computer, "groups": [], "receipt": "none", "removal_id": RECEIPT,
    }}))
    .unwrap()
}

fn verdict(group: &str, scope: &str, status: &str) -> Value {
    json!({"group": group, "scope": scope, "status": status})
}

fn done(group: &str, deleted: u64, kept_changed: u64) -> Value {
    json!({"group": group, "scope": LOCAL, "status": "done",
        "deleted": deleted, "kept_changed": kept_changed})
}

/// A shared group's issuer: `[deleted, kept_changed, tombstones_sent,
/// not_sent]`, where tombstones are the deletion records it sends to the
/// other computers.
fn issuer(status: &str, counts: [u64; 4]) -> Value {
    let [deleted, kept_changed, tombstones_sent, not_sent] = counts;
    json!({"group": "memories_shared", "scope": SHARED, "status": status,
        "deleted": deleted, "kept_changed": kept_changed,
        "tombstones_sent": tombstones_sent, "not_sent": not_sent})
}

fn received(deleted: u64, kept_changed: u64) -> Value {
    json!({"group": "memories_shared", "scope": SHARED, "status": "received",
        "deleted": deleted, "kept_changed": kept_changed})
}

/// Chat Views' status with only tool records checked:
/// `[deleted, already_gone, changed, kept]` of the tool records, under the
/// group state `state`. The unchecked delivery records stay.
fn tool_records(state: &str, counts: [u64; 4]) -> Vec<u8> {
    let [deleted, gone, changed, kept] = counts;
    let waiting = state == "waiting";
    // While anything waits, every later group waits too, with no counts.
    let delivery = if waiting {
        json!({"group": "send_records", "state": "waiting", "selected": false,
            "deleted": 0, "alreadyGone": 0, "changed": 0, "kept": 0})
    } else {
        json!({"group": "send_records", "state": "none_removed", "selected": false,
            "deleted": 0, "alreadyGone": 0, "changed": 0, "kept": DELIVERY_RECORDS})
    };
    serde_json::to_vec(&json!({"result": {
        "removalId": RECEIPT,
        "state": if waiting { "waiting" } else { "done" },
        "groups": [
            {"group": "display", "state": state, "selected": true, "deleted": deleted,
                "alreadyGone": gone, "changed": changed, "kept": kept},
            delivery,
        ],
    }}))
    .unwrap()
}

fn failed(owner: Owner, computer: &str) -> Doubts {
    Doubts {
        failed: [(owner, computer.to_owned())].into(),
        abandoned: false,
    }
}

fn abandoned() -> Doubts {
    Doubts {
        abandoned: true,
        ..Doubts::default()
    }
}

fn items(deleted: u64, kept_changed: u64, not_sent: Option<u64>, settled: bool) -> State {
    State::Counted {
        counts: Counted::Items {
            deleted,
            kept_changed,
            not_sent,
        },
        settled,
    }
}

const HERE: &str = "Studio · This computer";

#[test]
fn deletion_records_not_sent_outrank_every_other_mark() {
    let mut removal = confirmed(&[A, B], &[], &[(A, GroupId::MemoriesShared)]);
    assert_eq!(removal.mark(), Mark::Waiting);
    removal.read(MC, A, known(A, json!([issuer("pending", [1, 0, 0, 1])])));
    // Workshop hasn't answered and its read failed, yet the records the
    // issuer gave up sending decide the mark.
    assert_eq!(removal.mark(), Mark::NotSent(1));
    assert_eq!(removal.mark_with(&failed(MC, B)), Mark::NotSent(1));
    assert_eq!(removal.mark_with(&abandoned()), Mark::NotSent(1));
    removal.read(MC, A, known(A, json!([issuer("done", [1, 0, 0, 2])])));
    assert!(removal.progress.settled());
    assert_eq!(removal.mark(), Mark::NotSent(2));
    assert_eq!(Mark::NotSent(2).text().as_deref(), Some("2 not sent"));
    assert_eq!(Mark::NotSent(2).icon(), Icon::Warning);
    let parts = removal.parts("Shared records", GroupId::MemoriesShared);
    assert_eq!(parts[0].state, items(1, 0, Some(2), true));
    // The issuer sent nothing, so Workshop had nothing to apply.
    assert_eq!(parts[1].state, State::NothingToReceive);
}

#[test]
fn a_failed_read_stopped_reads_or_a_refusing_service_are_not_confirmed() {
    let mut removal = confirmed(&[A, B], &[], &[(A, GroupId::MemoriesShared)]);
    removal.read(MC, A, known(A, json!([issuer("done", [1, 0, 1, 0])])));
    assert_eq!(removal.mark(), Mark::InProgress);
    // Workshop's read failed: the issuer's accepted counts stay.
    let doubts = failed(MC, B);
    assert_eq!(removal.mark_with(&doubts), Mark::NotConfirmed);
    assert_eq!(Mark::NotConfirmed.text().as_deref(), Some("Not confirmed"));
    assert_eq!(Mark::NotConfirmed.icon(), Icon::Warning);
    let shared = &removal.outcomes_with(&doubts).sections[0].entries[0];
    assert_eq!(shared.parts[0].state, items(1, 0, Some(0), true));
    assert!(!shared.parts[0].unconfirmed);
    assert_eq!(shared.parts[1].state, State::NotRead);
    assert!(shared.parts[1].unconfirmed);
    // A doubt about a part that settled changes nothing.
    assert_eq!(removal.mark_with(&failed(MC, A)), Mark::InProgress);
    // Reads stopped on a changed connection leave the open part unconfirmed.
    assert_eq!(removal.mark_with(&abandoned()), Mark::NotConfirmed);
    removal.read(MC, B, known(B, json!([received(1, 0)])));
    assert_eq!(removal.mark_with(&abandoned()), Mark::Deleted);
    assert_eq!(removal.mark_with(&doubts), Mark::Deleted);

    let mut refused = confirmed(&[A, B], &[], &[(A, GroupId::Notes), (B, GroupId::Notes)]);
    refused.read(
        MC,
        A,
        known(A, json!([verdict("notes", LOCAL, "review_mismatch")])),
    );
    refused.read(
        MC,
        B,
        known(B, json!([verdict("notes", LOCAL, "not_reviewed_here")])),
    );
    assert!(refused.progress.settled());
    assert_eq!(
        refused.marks(),
        [
            (HERE.to_owned(), vec![(GroupId::Notes, Mark::NotConfirmed)]),
            (
                "Workshop".to_owned(),
                vec![(GroupId::Notes, Mark::NotConfirmed)]
            ),
        ]
    );
    assert_eq!(
        refused.parts(HERE, GroupId::Notes)[0].state,
        State::Mismatch
    );
    assert_eq!(
        refused.parts("Workshop", GroupId::Notes)[0].state,
        State::NotReviewed
    );
}

#[test]
fn pending_sending_or_partly_received_work_is_in_progress() {
    let mut local = confirmed(&[A], &[], &[(A, GroupId::Notes)]);
    local.read(MC, A, known(A, json!([verdict("notes", LOCAL, "pending")])));
    assert_eq!(local.mark(), Mark::InProgress);
    assert_eq!(local.parts(HERE, GroupId::Notes)[0].state, State::Pending);
    assert_eq!(Mark::InProgress.text().as_deref(), Some("In progress"));
    assert_eq!(Mark::InProgress.icon(), Icon::Clock);

    let mut shared = confirmed(&[A, B, C], &[], &[(A, GroupId::MemoriesShared)]);
    shared.read(MC, A, known(A, json!([issuer("pending", [3, 0, 1, 0])])));
    assert_eq!(shared.mark(), Mark::InProgress);
    shared.read(MC, A, known(A, json!([issuer("done", [3, 0, 3, 0])])));
    // The issuer is done, but neither receiver has applied the records.
    shared.read(MC, B, no_receipt(B));
    assert_eq!(shared.mark(), Mark::InProgress);
    shared.read(MC, B, known(B, json!([received(3, 0)])));
    shared.read(MC, C, known(C, json!([received(1, 0)])));
    assert_eq!(shared.mark(), Mark::InProgress);
    let parts = shared.parts("Shared records", GroupId::MemoriesShared);
    assert_eq!(parts[1].label, "Attic");
    assert_eq!(parts[1].state, items(1, 0, None, false));
    assert_eq!(parts[2].state, items(3, 0, None, true));
}

#[test]
fn nothing_but_missing_receipts_is_waiting() {
    let mut removal = confirmed(&[A, B], &[], &[(A, GroupId::MemoriesShared)]);
    assert_eq!(removal.mark(), Mark::Waiting);
    removal.read(MC, B, no_receipt(B));
    assert_eq!(removal.mark(), Mark::Waiting);
    removal.read(MC, A, no_receipt(A));
    assert_eq!(removal.mark(), Mark::Waiting);
    assert_eq!(Mark::Waiting.text().as_deref(), Some("Waiting"));
    assert_eq!(Mark::Waiting.icon(), Icon::Clock);
    let parts = removal.parts("Shared records", GroupId::MemoriesShared);
    assert_eq!(
        parts.iter().map(|p| &p.state).collect::<Vec<_>>(),
        [&State::NoReceipt, &State::NoReceipt]
    );
}

#[test]
fn an_expired_review_or_records_kept_with_their_chats_are_kept() {
    let mut expired = confirmed(&[A, B], &[], &[(A, GroupId::MemoriesShared)]);
    expired.read(
        MC,
        A,
        known(
            A,
            json!([verdict("memories_shared", SHARED, "review_expired")]),
        ),
    );
    assert!(expired.progress.settled());
    assert_eq!(expired.mark(), Mark::Kept);
    assert_eq!(Mark::Kept.text().as_deref(), Some("Kept"));
    assert_eq!(Mark::Kept.icon(), Icon::Minus);
    let parts = expired.parts("Shared records", GroupId::MemoriesShared);
    assert_eq!(parts[0].state, State::Expired);
    assert_eq!(parts[1].state, State::NothingToReceive);

    let mut stayed = confirmed(
        &[A],
        &[],
        &[(A, GroupId::QuickSessions), (A, GroupId::Display)],
    );
    stayed.read(CV, A, tool_records("none_removed", [0, 0, 0, TOOL_RECORDS]));
    assert_eq!(stayed.mark_of(GroupId::Display), Mark::Kept);
}

#[test]
fn kept_items_count_the_issuer_alone() {
    let mut shared = confirmed(&[A, B, C], &[], &[(A, GroupId::MemoriesShared)]);
    shared.read(MC, A, known(A, json!([issuer("done", [3, 1, 3, 0])])));
    shared.read(MC, B, known(B, json!([received(3, 0)])));
    shared.read(MC, C, known(C, json!([received(2, 1)])));
    assert!(shared.progress.settled());
    // Attic kept one too, but only the issuer's own kept items are counted.
    assert_eq!(shared.mark(), Mark::KeptSome(1));
    assert_eq!(Mark::KeptSome(1).text().as_deref(), Some("1 kept"));
    assert_eq!(Mark::KeptSome(1).icon(), Icon::Warning);

    let mut local = confirmed(&[A], &[], &[(A, GroupId::Notes)]);
    local.read(MC, A, known(A, json!([done("notes", 1, 1)])));
    assert_eq!(local.mark(), Mark::KeptSome(1));

    let mut records = confirmed(
        &[A],
        &[],
        &[(A, GroupId::QuickSessions), (A, GroupId::Display)],
    );
    records.read(CV, A, tool_records("done", [2, 0, 1, 1]));
    assert_eq!(records.mark_of(GroupId::Display), Mark::KeptSome(2));
}

#[test]
fn receivers_that_alone_kept_items_make_the_group_kept() {
    let mut removal = confirmed(&[A, B], &[], &[(A, GroupId::MemoriesShared)]);
    removal.read(MC, A, known(A, json!([issuer("done", [2, 0, 2, 0])])));
    removal.read(MC, B, known(B, json!([received(1, 1)])));
    assert!(removal.progress.settled());
    assert_eq!(removal.mark(), Mark::Kept);
    let parts = removal.parts("Shared records", GroupId::MemoriesShared);
    assert_eq!(parts[0].state, items(2, 0, Some(0), true));
    assert_eq!(parts[1].state, items(1, 1, None, true));
}

#[test]
fn deleted_needs_a_deletion_and_already_gone_needs_every_item_gone() {
    let mut deleted = confirmed(&[A], &[], &[(A, GroupId::Notes)]);
    deleted.read(MC, A, known(A, json!([done("notes", 2, 0)])));
    assert_eq!(deleted.mark(), Mark::Deleted);
    assert_eq!(Mark::Deleted.text().as_deref(), Some("Deleted"));
    assert_eq!(Mark::Deleted.icon(), Icon::Check);

    // Magic Context reports no count of items already gone, so deleting
    // and keeping nothing claims neither.
    let mut nothing = confirmed(&[A], &[], &[(A, GroupId::Notes)]);
    nothing.read(MC, A, known(A, json!([done("notes", 0, 0)])));
    assert_eq!(nothing.mark(), Mark::NoDeletions);
    assert_eq!(Mark::NoDeletions.text(), None);
    assert_eq!(Mark::NoDeletions.icon(), Icon::Minus);

    let mut gone = confirmed(
        &[A],
        &[],
        &[(A, GroupId::QuickSessions), (A, GroupId::Display)],
    );
    gone.read(CV, A, tool_records("done", [0, TOOL_RECORDS, 0, 0]));
    assert_eq!(gone.mark_of(GroupId::Display), Mark::AlreadyGone);
    assert_eq!(Mark::AlreadyGone.text().as_deref(), Some("Already gone"));
    assert_eq!(Mark::AlreadyGone.icon(), Icon::Minus);

    // A deletion makes it Deleted even when other records were gone.
    let mut partly = confirmed(
        &[A],
        &[],
        &[(A, GroupId::QuickSessions), (A, GroupId::Display)],
    );
    partly.read(CV, A, tool_records("done", [1, 3, 0, 0]));
    assert_eq!(partly.mark_of(GroupId::Display), Mark::Deleted);

    // The issuer sent no deletion records: the receiver adds nothing.
    let mut shared = confirmed(&[A, B], &[], &[(A, GroupId::MemoriesShared)]);
    shared.read(MC, A, known(A, json!([issuer("done", [0, 0, 0, 0])])));
    assert!(shared.progress.settled());
    assert_eq!(shared.mark(), Mark::NoDeletions);
    let parts = shared.parts("Shared records", GroupId::MemoriesShared);
    assert_eq!(parts[1].state, State::NothingToReceive);
}

#[test]
fn a_mixed_computer_keeps_one_row_per_group_until_each_settles() {
    let mut removal = confirmed(
        &[A, B],
        &[],
        &[
            (B, GroupId::QuickSessions),
            (B, GroupId::Display),
            (B, GroupId::Notes),
            (A, GroupId::Notes),
        ],
    );
    let order: Vec<GroupId> = removal
        .progress
        .rows()
        .iter()
        .filter(|r| r.issuer() == B)
        .map(Row::group)
        .collect();
    removal.read(MC, B, known(B, json!([done("notes", 2, 0)])));
    removal.read(
        AC,
        B,
        known(B, json!([verdict("quick_sessions", LOCAL, "pending")])),
    );
    let doubts = failed(CV, B);
    let outcomes = removal.outcomes_with(&doubts);
    let [here, workshop] = outcomes.sections.as_slice() else {
        panic!("expected this computer and Workshop, got {outcomes:?}")
    };
    // A section holding one group needs no group label before its line.
    assert_eq!(here.heading, HERE);
    assert!(!here.entries[0].labelled);
    assert_eq!(workshop.heading, "Workshop");
    assert!(!workshop.shared);
    let shown: Vec<GroupId> = workshop.entries.iter().map(|e| e.group).collect();
    assert_eq!(shown, order, "Workshop's rows keep the reading's order");
    assert_eq!(shown.len(), 3);
    assert!(workshop.entries.iter().all(|e| e.labelled));
    let mark = |group| {
        workshop
            .entries
            .iter()
            .find(|e| e.group == group)
            .unwrap()
            .mark
    };
    assert_eq!(mark(GroupId::Notes), Mark::Deleted);
    assert_eq!(mark(GroupId::QuickSessions), Mark::InProgress);
    assert_eq!(mark(GroupId::Display), Mark::NotConfirmed);
    let names: Vec<(&str, Option<u64>, bool)> = workshop
        .entries
        .iter()
        .map(|e| (e.name.label, e.reviewed, e.name.records))
        .collect();
    assert!(names.contains(&("Notes", Some(2), false)));
    assert!(names.contains(&("Quick sessions", Some(1), false)));
    assert!(names.contains(&("Tool records", Some(TOOL_RECORDS), true)));

    // Each row moves on its own as its report arrives.
    removal.read(AC, B, known(B, json!([done("quick_sessions", 1, 0)])));
    let marks = removal.marks_with(&doubts);
    assert_eq!(marks[1].0, "Workshop");
    assert!(
        marks[1]
            .1
            .contains(&(GroupId::QuickSessions, Mark::Deleted))
    );
    assert!(marks[1].1.contains(&(GroupId::Display, Mark::NotConfirmed)));
    removal.read(CV, B, tool_records("waiting", [0, 0, 0, 0]));
    let marks = removal.marks();
    assert!(marks[1].1.contains(&(GroupId::Display, Mark::InProgress)));
    removal.read(CV, B, tool_records("done", [TOOL_RECORDS, 0, 0, 0]));
    let marks = removal.marks();
    assert!(marks[1].1.contains(&(GroupId::Display, Mark::Deleted)));
    assert!(marks[1].1.contains(&(GroupId::Notes, Mark::Deleted)));
    assert_eq!(marks[0].1, [(GroupId::Notes, Mark::Waiting)]);
}

#[test]
fn shared_receivers_report_their_own_counts_after_the_issuer() {
    let mut removal = confirmed(
        &[A, B, C],
        &[],
        &[(A, GroupId::MemoriesShared), (A, GroupId::Notes)],
    );
    removal.read(
        MC,
        A,
        known(
            A,
            json!([issuer("done", [5, 0, 5, 0]), done("notes", 2, 0)]),
        ),
    );
    removal.read(MC, B, known(B, json!([received(5, 0)])));
    removal.read(MC, C, known(C, json!([received(4, 1)])));
    let outcomes = removal.outcomes();
    let [shared, here] = outcomes.sections.as_slice() else {
        panic!("expected the shared records and this computer, got {outcomes:?}")
    };
    assert_eq!(shared.heading, "Shared records");
    assert!(shared.shared);
    assert_eq!(here.heading, HERE);
    let entry = &shared.entries[0];
    assert_eq!(entry.scope, Scope::Shared);
    assert_eq!(entry.reviewed, Some(1));
    assert_eq!(
        (entry.name.one, entry.name.many, entry.name.label),
        ("memory", "memories", "Memories")
    );
    // The issuer, then each receiver in the list's order, each with only
    // its own counts: 5 deleted here, 5 on Workshop and 4 on Attic, never 14.
    let parts: Vec<(&str, bool, Role, &State)> = entry
        .parts
        .iter()
        .map(|p| (p.label.as_str(), p.this_computer, p.role, &p.state))
        .collect();
    assert_eq!(
        parts,
        [
            (HERE, true, Role::Issuer, &items(5, 0, Some(0), true)),
            ("Attic", false, Role::Receiver, &items(4, 1, None, true)),
            ("Workshop", false, Role::Receiver, &items(5, 0, None, true)),
        ]
    );
    assert_eq!(entry.mark, Mark::Kept);
    assert_eq!(here.entries[0].mark, Mark::Deleted);
}

#[test]
fn the_shared_heading_names_the_computers_taking_part_when_not_all_do() {
    // Workshop's Magic Context doesn't share the project: it keeps its own
    // memories and is no receiver, but is still a member of the review.
    let mut removal = confirmed(
        &[A, B, C],
        &[B],
        &[(A, GroupId::MemoriesShared), (B, GroupId::MemoriesLocal)],
    );
    let outcomes = removal.outcomes();
    let headings: Vec<&str> = outcomes
        .sections
        .iter()
        .map(|s| s.heading.as_str())
        .collect();
    assert_eq!(
        headings,
        ["Shared records · Studio · This computer, Attic", "Workshop"]
    );
    let labels: Vec<&str> = outcomes.sections[0].entries[0]
        .parts
        .iter()
        .map(|p| p.label.as_str())
        .collect();
    assert_eq!(labels, [HERE, "Attic"]);
    assert_eq!(outcomes.sections[1].entries[0].reviewed, Some(7));
    removal.read(MC, B, known(B, json!([done("memories_local", 7, 0)])));
    assert_eq!(
        removal.marks()[1],
        (
            "Workshop".to_owned(),
            vec![(GroupId::MemoriesLocal, Mark::Deleted)]
        )
    );
}

#[test]
fn nothing_checked_has_no_sections_and_an_unknown_computer_is_refused() {
    let removal = confirmed(&[A, B], &[], &[]);
    assert!(removal.progress.rows().is_empty());
    assert_eq!(removal.outcomes(), Outcomes { sections: vec![] });

    let checked = confirmed(&[A, B], &[], &[(B, GroupId::Notes)]);
    assert_eq!(
        outcomes(
            &checked.progress,
            checked.reviewed.selection(),
            &computers(&[A]),
            &Doubts::default(),
        ),
        Err(Unnamed)
    );
}

#[test]
fn every_group_has_its_own_name() {
    let names: Vec<(&str, &str, bool)> = [
        GroupId::QuickSessions,
        GroupId::WorkerChats,
        GroupId::MemoriesShared,
        GroupId::MemoriesLocal,
        GroupId::AnswersShared,
        GroupId::AnswersLocal,
        GroupId::Chats,
        GroupId::Notes,
        GroupId::Records,
        GroupId::Display,
        GroupId::SendRecords,
    ]
    .into_iter()
    .map(|g| {
        let n = name_of(g);
        (n.one, n.many, n.records)
    })
    .collect();
    assert_eq!(
        names,
        [
            ("quick session", "quick sessions", false),
            ("worker chat", "worker chats", false),
            ("memory", "memories", false),
            ("memory", "memories", false),
            ("saved answer", "saved answers", false),
            ("saved answer", "saved answers", false),
            ("chat summary", "chat summaries", true),
            ("note", "notes", false),
            ("project record", "project records", true),
            ("tool record", "tool records", true),
            ("delivery record", "delivery records", false),
        ]
    );
}

fn name_of(group: GroupId) -> Name {
    super::name(group)
}

mod wording;
