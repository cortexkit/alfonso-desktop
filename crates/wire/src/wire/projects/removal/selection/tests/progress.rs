use subc_client_rs::CallError;

use super::*;
use crate::wire::projects::removal::{
    self, Failure as Answer, Target,
    selection::{
        confirmation::Reviewed,
        progress::{Error, Phase, Progress, Report, Role},
    },
    status::{Outcome, Scope},
};

const NOW: u64 = END - 1;
const RECEIPT: &str = "e406b4d621bd4ce9b8cb6196ecb90c5d";
const MC: Owner = Owner::MagicContext;
const AC: Owner = Owner::AgentCoordination;
const SHARED: &str = "all_computers";
const LOCAL: &str = "this_computer";

fn fixture(file: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(file);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn ok(body: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(body).unwrap())
}

/// The published reviewed preview, moved onto this project.
fn published() -> Value {
    let rows: Vec<Value> =
        serde_json::from_value(fixture("project-removal-v1/served.json")).unwrap();
    let mut row = rows
        .into_iter()
        .find(|row| row["case"] == "preview-reviewed-groups")
        .unwrap();
    let mut reply = row["reply"]["result"].take();
    reply["project"]["project_id"] = json!(PROJECT);
    reply
}

/// Confirms the selection through a reply whose affected rows are written
/// from the preview request's own entries.
fn reviewed(mut selection: Selection) -> Reviewed {
    // These runs only select chat groups themselves. The record review
    // still belongs in the receipt, with neither record group checked.
    for computer in [A, B, C] {
        if selection.checked(computer, GroupId::QuickSessions)
            || selection.checked(computer, GroupId::WorkerChats)
        {
            super::records::empty(&mut selection, computer);
        }
    }
    let pending = selection.into_preview(NOW).unwrap();
    let rows: Vec<Value> = pending.request().params()["owners"]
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
                .map(|id| json!({"id": id, "name": if id == A { "Studio" } else { "Workshop" }}))
                .collect();
            json!({
                "computers": computers,
                "module": entry["module"],
                "scope": entry["scope"],
                "selected_groups": entry["selected"].as_array().unwrap().len(),
            })
        })
        .collect();
    let mut reply = published();
    reply["affected"] = json!(rows);
    let mut registration = published();
    let members = registration.as_object_mut().unwrap();
    members.remove("affected");
    members.remove("operator_summary");
    registration["plan_digest"] = json!("fe".repeat(32));
    let plan = removal::preview(
        &Target::Project(PROJECT.into()),
        ok(&json!({ "result": registration })),
    )
    .unwrap();
    pending
        .accept(&plan, ok(&json!({ "result": reply })), NOW)
        .unwrap()
}

fn removed() -> Result<Vec<u8>, CallError> {
    ok(&json!({"result": {"project_id": PROJECT, "removal_id": RECEIPT, "generation": 11}}))
}

fn start(picks: &[(&str, GroupId)]) -> Progress {
    start_from(|_, _| {}, picks)
}

fn start_from(edit: impl Fn(&Query, &mut Value), picks: &[(&str, GroupId)]) -> Progress {
    let mut selection = complete(edit);
    for &(computer, id) in picks {
        selection.set(computer, id, true).unwrap();
    }
    reviewed(selection).progress(removed()).unwrap()
}

/// Agent Coordination's published review lists one chat in each group,
/// while its published finished status accounts for two in each: the two
/// recordings come from different stores. This review lists two chats with
/// distinct ids in each group, so it matches that status.
fn two_chats(query: &Query, review: &mut Value) {
    if query.owner != Owner::AgentCoordination {
        return;
    }
    for group in review["groups"].as_array_mut().unwrap() {
        let mut second = group["chats"][0].clone();
        let id = format!("{}-second", second["session_id"].as_str().unwrap());
        second["session_id"] = json!(id);
        group["chats"].as_array_mut().unwrap().push(second);
        group["counts"]["chats"] = json!(2);
        group["label"] = json!("2 chats");
    }
}

fn body(computer: &str, groups: Value) -> Vec<u8> {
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

/// A published status reply, moved onto this removal and computer.
fn recorded(file: &str, computer: &str) -> Vec<u8> {
    let mut reply = fixture(file);
    if reply.get("reply").is_some() {
        reply = reply["reply"].take();
    }
    reply["result"]["computer"] = json!(computer);
    reply["result"]["removal_id"] = json!(RECEIPT);
    serde_json::to_vec(&reply).unwrap()
}

fn verdict(group: &str, scope: &str, status: &str) -> Value {
    json!({"group": group, "scope": scope, "status": status})
}

fn pending(group: &str, scope: &str) -> Value {
    verdict(group, scope, "pending")
}

fn done(group: &str, deleted: u64, kept_changed: u64) -> Value {
    json!({"group": group, "scope": LOCAL, "status": "done",
        "deleted": deleted, "kept_changed": kept_changed})
}

fn shared(group: &str, status: &str, counts: [u64; 4]) -> Value {
    let [deleted, kept_changed, tombstones_sent, not_sent] = counts;
    json!({"group": group, "scope": SHARED, "status": status,
        "deleted": deleted, "kept_changed": kept_changed,
        "tombstones_sent": tombstones_sent, "not_sent": not_sent})
}

fn received(group: &str, deleted: u64, kept_changed: u64) -> Value {
    json!({"group": group, "scope": SHARED, "status": "received",
        "deleted": deleted, "kept_changed": kept_changed})
}

fn pairs(progress: &Progress) -> Vec<(Owner, String)> {
    progress
        .queries()
        .iter()
        .map(|q| (q.owner(), q.computer().to_owned()))
        .collect()
}

fn read(progress: &mut Progress, owner: Owner, computer: &str, bytes: &[u8]) -> Result<(), Error> {
    let query = progress
        .queries()
        .into_iter()
        .find(|q| q.owner() == owner && q.computer() == computer)
        .expect("a read for this service and computer");
    progress.accept(query, bytes)
}

/// A refused reply leaves every row exactly as it was.
fn refused(progress: &mut Progress, owner: Owner, computer: &str, bytes: &[u8]) -> Error {
    let before = progress.rows().to_vec();
    let error = read(progress, owner, computer, bytes).unwrap_err();
    assert_eq!(progress.rows(), before);
    error
}

fn phases(progress: &Progress) -> Vec<Vec<Phase>> {
    progress
        .rows()
        .iter()
        .map(|row| row.parts().iter().map(|part| part.phase()).collect())
        .collect()
}

#[test]
fn one_shared_deletion_must_reach_both_computers_with_the_same_name() {
    let (mut reading, queries) = Reading::start(PROJECT, &[C.into(), A.into(), B.into()]).unwrap();
    assert_eq!(queries.len(), 6);
    for query in queries {
        let bytes = serde_json::to_vec(&reply(&query)).unwrap();
        reading.accept(query, &bytes).unwrap();
    }
    let mut selection = reading.finish(NOW).unwrap();
    selection.set(A, GroupId::MemoriesShared, true).unwrap();
    let confirmed = reviewed(selection);
    let names = confirmed.affected()[0]
        .computers()
        .iter()
        .map(|c| c.name())
        .collect::<Vec<_>>();
    assert_eq!(names, ["Studio", "Workshop", "Workshop"]);
    let mut progress = confirmed.progress(removed()).unwrap();
    assert_eq!(progress.rows().len(), 1);
    assert_eq!(
        pairs(&progress),
        [(MC, A.into()), (MC, B.into()), (MC, C.into())]
    );
    read(
        &mut progress,
        MC,
        C,
        &body(C, json!([received("memories_shared", 1, 0)])),
    )
    .unwrap();
    read(
        &mut progress,
        MC,
        A,
        &body(A, json!([shared("memories_shared", "done", [1, 0, 1, 0])])),
    )
    .unwrap();
    assert_eq!(
        phases(&progress),
        [vec![Phase::Terminal, Phase::NotRead, Phase::Terminal]]
    );
    assert_eq!(pairs(&progress), [(MC, B.into())]);
    assert_eq!(
        refused(
            &mut progress,
            MC,
            B,
            &body(C, json!([received("memories_shared", 1, 0)]))
        ),
        Error::Unreadable
    );
    read(
        &mut progress,
        MC,
        B,
        &body(B, json!([received("memories_shared", 0, 1)])),
    )
    .unwrap();
    assert!(progress.settled());
    assert!(progress.queries().is_empty());
    let [issuer, first, second] = progress.rows()[0].parts() else {
        panic!("expected one issuer and two receivers")
    };
    assert_eq!(
        [issuer.computer(), first.computer(), second.computer()],
        [A, B, C]
    );
    assert_eq!(
        first.report(),
        &Report::Outcome(Outcome::Received {
            deleted: 0,
            kept_changed: 1
        })
    );
    assert_eq!(
        second.report(),
        &Report::Outcome(Outcome::Received {
            deleted: 1,
            kept_changed: 0
        })
    );
}

#[test]
fn rows_follow_only_the_checked_groups_and_reads_name_this_removal() {
    let progress = start(&[
        (A, GroupId::MemoriesShared),
        (A, GroupId::Notes),
        (B, GroupId::QuickSessions),
    ]);
    assert_eq!(progress.generation(), 11);
    let rows: Vec<_> = progress
        .rows()
        .iter()
        .map(|row| {
            let parts: Vec<_> = row
                .parts()
                .iter()
                .map(|p| (p.computer(), p.role(), p.report().clone()))
                .collect();
            (row.group(), row.owner(), row.scope(), row.issuer(), parts)
        })
        .collect();
    let unread = |computer, role| (computer, role, Report::NotRead);
    assert_eq!(
        rows,
        [
            (
                GroupId::MemoriesShared,
                MC,
                Scope::Shared,
                A,
                vec![unread(A, Role::Issuer), unread(B, Role::Receiver)]
            ),
            (
                GroupId::Notes,
                MC,
                Scope::Local,
                A,
                vec![unread(A, Role::Issuer)]
            ),
            (
                GroupId::QuickSessions,
                AC,
                Scope::Local,
                B,
                vec![unread(B, Role::Issuer)]
            ),
        ]
    );
    assert!(!progress.settled());
    let queries = progress.queries();
    let asked: Vec<_> = queries
        .iter()
        .map(|q| {
            let request = q.request();
            assert_eq!(request.op().name(), "project.removal_status");
            assert_eq!(request.params(), &json!({"removal_id": RECEIPT}));
            (q.owner(), q.computer(), request.op())
        })
        .collect();
    assert_eq!(
        asked,
        [
            (MC, A, Op::McProjectRemovalStatus),
            (MC, B, Op::McProjectRemovalStatus),
            (AC, B, Op::CoreProjectRemovalStatus),
        ]
    );
    // Debug output names no computer and no receipt.
    let shown = format!("{progress:?} {queries:?}");
    for secret in [A, B, RECEIPT] {
        assert!(!shown.contains(secret), "{shown}");
    }
}

#[test]
fn only_a_matching_removal_reply_starts_a_reading() {
    let mut selection = complete(|_, _| {});
    selection.set(A, GroupId::Notes, true).unwrap();
    let confirmed = reviewed(selection);
    assert_eq!(
        confirmed
            .progress(Err(CallError::NotSent("no route".into())))
            .err(),
        Some(Answer::NoAnswer)
    );
    let other =
        ok(&json!({"result": {"project_id": "pj-other", "removal_id": RECEIPT, "generation": 11}}));
    assert_eq!(confirmed.progress(other).err(), Some(Answer::Unreadable));
    assert!(confirmed.progress(removed()).is_ok());
}

#[test]
fn nothing_checked_needs_no_reads() {
    let progress = start(&[]);
    assert!(progress.rows().is_empty());
    assert!(progress.queries().is_empty());
    assert!(progress.settled());
}

#[test]
fn shared_and_local_groups_on_one_computer_are_read_together() {
    let mut progress = start(&[
        (A, GroupId::MemoriesShared),
        (A, GroupId::MemoriesLocal),
        (B, GroupId::MemoriesLocal),
    ]);
    assert_eq!(pairs(&progress), [(MC, A.into()), (MC, B.into())]);
    // Each computer lists every group it has a part in, in any order.
    let wrong: [(&str, Value, Error); 6] = [
        (
            B,
            json!([pending("memories_local", LOCAL)]),
            Error::DifferentGroups,
        ),
        (
            B,
            json!([
                pending("memories_local", SHARED),
                pending("memories_shared", SHARED)
            ]),
            Error::DifferentGroups,
        ),
        (
            B,
            json!([
                shared("memories_shared", "done", [1, 0, 1, 0]),
                pending("memories_local", LOCAL)
            ]),
            Error::WrongRole,
        ),
        (
            A,
            json!([
                received("memories_shared", 1, 0),
                pending("memories_local", LOCAL)
            ]),
            Error::WrongRole,
        ),
        (
            A,
            json!([
                pending("memories_shared", SHARED),
                pending("memories_local", LOCAL),
                pending("notes", LOCAL)
            ]),
            Error::DifferentGroups,
        ),
        (A, json!([]), Error::DifferentGroups),
    ];
    for (computer, groups, error) in wrong {
        assert_eq!(
            refused(&mut progress, MC, computer, &body(computer, groups.clone())),
            error,
            "{groups}"
        );
    }
    read(
        &mut progress,
        MC,
        B,
        &body(
            B,
            json!([
                pending("memories_local", LOCAL),
                received("memories_shared", 1, 0)
            ]),
        ),
    )
    .unwrap();
    read(
        &mut progress,
        MC,
        A,
        &body(
            A,
            json!([
                shared("memories_shared", "done", [1, 0, 1, 0]),
                done("memories_local", 7, 0)
            ]),
        ),
    )
    .unwrap();
    assert_eq!(
        phases(&progress),
        [
            vec![Phase::Terminal, Phase::Terminal],
            vec![Phase::Terminal],
            vec![Phase::Pending],
        ]
    );
    assert_eq!(pairs(&progress), [(MC, B.into())]);
    // A settled group of the same computer must still be listed.
    assert_eq!(
        refused(
            &mut progress,
            MC,
            B,
            &body(B, json!([done("memories_local", 7, 2)]))
        ),
        Error::DifferentGroups
    );
    read(
        &mut progress,
        MC,
        B,
        &body(
            B,
            json!([
                received("memories_shared", 1, 0),
                done("memories_local", 7, 2)
            ]),
        ),
    )
    .unwrap();
    assert!(progress.settled());
    assert!(progress.queries().is_empty());
}

#[test]
fn a_receiver_is_partial_until_it_applies_all_the_issuer_finally_sent() {
    let issuer_done = shared("memories_shared", "done", [3, 1, 4, 0]);
    // The issuer's verdict first, then the receiver catching up.
    let mut forward = start(&[(A, GroupId::MemoriesShared)]);
    read(&mut forward, MC, A, &body(A, json!([issuer_done]))).unwrap();
    assert_eq!(phases(&forward), [vec![Phase::Terminal, Phase::NotRead]]);
    assert_eq!(pairs(&forward), [(MC, B.into())]);
    read(
        &mut forward,
        MC,
        B,
        &body(B, json!([pending("memories_shared", SHARED)])),
    )
    .unwrap();
    assert_eq!(phases(&forward), [vec![Phase::Terminal, Phase::Pending]]);
    read(
        &mut forward,
        MC,
        B,
        &body(B, json!([received("memories_shared", 2, 1)])),
    )
    .unwrap();
    assert_eq!(phases(&forward), [vec![Phase::Terminal, Phase::Partial]]);
    read(
        &mut forward,
        MC,
        B,
        &body(B, json!([received("memories_shared", 3, 1)])),
    )
    .unwrap();
    assert_eq!(phases(&forward), [vec![Phase::Terminal, Phase::Terminal]]);
    assert!(forward.settled());

    // The receiver first: while the issuer is still sending, its count can
    // grow, so even a receiver ahead of it is only partial.
    let mut reverse = start(&[(A, GroupId::MemoriesShared)]);
    read(
        &mut reverse,
        MC,
        B,
        &body(B, json!([received("memories_shared", 3, 1)])),
    )
    .unwrap();
    assert_eq!(phases(&reverse), [vec![Phase::NotRead, Phase::Partial]]);
    read(
        &mut reverse,
        MC,
        A,
        &body(
            A,
            json!([shared("memories_shared", "pending", [3, 1, 2, 0])]),
        ),
    )
    .unwrap();
    assert_eq!(phases(&reverse), [vec![Phase::Partial, Phase::Partial]]);
    assert_eq!(pairs(&reverse), [(MC, A.into()), (MC, B.into())]);
    read(&mut reverse, MC, A, &body(A, json!([issuer_done]))).unwrap();
    assert_eq!(phases(&reverse), [vec![Phase::Terminal, Phase::Terminal]]);
    assert!(reverse.queries().is_empty());
    // The issuer's own counts are kept exactly as it sent them.
    assert_eq!(
        reverse.rows()[0].parts()[0].report(),
        &Report::Outcome(Outcome::Done {
            deleted: 3,
            kept_changed: 1,
            not_sent: Some(0),
            tombstones_sent: Some(4),
        })
    );
}

#[test]
fn receiver_counts_that_disagree_with_the_issuer_are_refused() {
    let not_sent = "mc-project-removal-v2/status-not-sent.json";
    let applied_three = "mc-project-removal-v2/status-received.json";
    // The published issuer reply sent one record and left one unsent; the
    // published receiver reply applied three.
    let mut issuer_first = start(&[(A, GroupId::MemoriesShared)]);
    read(&mut issuer_first, MC, A, &recorded(not_sent, A)).unwrap();
    assert_eq!(
        refused(&mut issuer_first, MC, B, &recorded(applied_three, B)),
        Error::DifferentTotals
    );
    // Records left unsent are never counted as received.
    assert_eq!(
        refused(
            &mut issuer_first,
            MC,
            B,
            &body(B, json!([received("memories_shared", 1, 1)]))
        ),
        Error::DifferentTotals
    );
    read(
        &mut issuer_first,
        MC,
        B,
        &body(B, json!([received("memories_shared", 0, 1)])),
    )
    .unwrap();
    assert_eq!(
        phases(&issuer_first),
        [vec![Phase::Terminal, Phase::Terminal]]
    );

    // A final issuer count arriving second is checked the same way.
    let mut receiver_first = start(&[(A, GroupId::MemoriesShared)]);
    read(&mut receiver_first, MC, B, &recorded(applied_three, B)).unwrap();
    assert_eq!(
        refused(&mut receiver_first, MC, A, &recorded(not_sent, A)),
        Error::DifferentTotals
    );
    assert_eq!(
        receiver_first.rows()[0].parts()[0].report(),
        &Report::NotRead
    );
    // A sending issuer is not final, so it does not conflict.
    read(
        &mut receiver_first,
        MC,
        A,
        &body(
            A,
            json!([shared("memories_shared", "pending", [2, 1, 1, 1])]),
        ),
    )
    .unwrap();
    assert_eq!(
        phases(&receiver_first),
        [vec![Phase::Partial, Phase::Partial]]
    );

    // Counts too large to add are refused rather than wrapped.
    let mut huge = start(&[(A, GroupId::MemoriesShared)]);
    assert_eq!(
        refused(
            &mut huge,
            MC,
            B,
            &body(B, json!([received("memories_shared", u64::MAX, 1)]))
        ),
        Error::DifferentTotals
    );
}

#[test]
fn a_receiver_has_nothing_to_receive_when_the_issuer_sent_nothing() {
    for issuer in [
        shared("memories_shared", "done", [0, 2, 0, 0]),
        // Records left unsent stay in the issuer's report; they are not
        // received anywhere, and the reading does not call them removed.
        shared("memories_shared", "done", [2, 0, 0, 2]),
        verdict("memories_shared", SHARED, "review_expired"),
        verdict("memories_shared", SHARED, "review_mismatch"),
        verdict("memories_shared", SHARED, "not_reviewed_here"),
    ] {
        let mut progress = start(&[(A, GroupId::MemoriesShared)]);
        read(&mut progress, MC, A, &body(A, json!([issuer.clone()]))).unwrap();
        assert_eq!(
            phases(&progress),
            [vec![Phase::Terminal, Phase::NothingToReceive]],
            "{issuer}"
        );
        assert_eq!(progress.rows()[0].parts()[1].report(), &Report::NotRead);
        assert!(progress.queries().is_empty());
        assert!(progress.settled());
    }

    // The receiver is still read for its own group, and its part of the
    // shared group may stay pending or without a receipt.
    let mut progress = start(&[(A, GroupId::MemoriesShared), (B, GroupId::Notes)]);
    read(&mut progress, MC, B, &no_receipt(B)).unwrap();
    read(
        &mut progress,
        MC,
        A,
        &body(
            A,
            json!([verdict("memories_shared", SHARED, "review_mismatch")]),
        ),
    )
    .unwrap();
    assert_eq!(pairs(&progress), [(MC, B.into())]);
    assert_eq!(
        phases(&progress),
        [
            vec![Phase::Terminal, Phase::NothingToReceive],
            vec![Phase::NoReceipt]
        ]
    );
    // Having nothing to receive, it cannot have applied anything.
    assert_eq!(
        refused(
            &mut progress,
            MC,
            B,
            &body(
                B,
                json!([received("memories_shared", 1, 0), pending("notes", LOCAL)])
            )
        ),
        Error::DifferentTotals
    );
    read(
        &mut progress,
        MC,
        B,
        &body(
            B,
            json!([pending("memories_shared", SHARED), done("notes", 2, 0)]),
        ),
    )
    .unwrap();
    assert!(progress.settled());

    // An issuer verdict that sent nothing, after a receiver applied records.
    let mut late = start(&[(A, GroupId::MemoriesShared)]);
    read(
        &mut late,
        MC,
        B,
        &body(B, json!([received("memories_shared", 1, 0)])),
    )
    .unwrap();
    assert_eq!(
        refused(
            &mut late,
            MC,
            A,
            &body(
                A,
                json!([verdict("memories_shared", SHARED, "review_expired")])
            )
        ),
        Error::DifferentTotals
    );
}

#[test]
fn a_final_verdict_never_changes_and_nothing_goes_back() {
    let mut progress = start(&[(A, GroupId::Notes), (A, GroupId::Records)]);
    read(&mut progress, MC, A, &no_receipt(A)).unwrap();
    assert_eq!(
        phases(&progress),
        [vec![Phase::NoReceipt], vec![Phase::NoReceipt]]
    );
    read(
        &mut progress,
        MC,
        A,
        &body(A, json!([pending("records", LOCAL), done("notes", 2, 0)])),
    )
    .unwrap();
    assert_eq!(
        phases(&progress),
        [vec![Phase::Terminal], vec![Phase::Pending]]
    );
    assert_eq!(pairs(&progress), [(MC, A.into())]);
    // Each refusal also drops the other group's new outcome.
    for changed in [
        done("notes", 3, 0),
        done("notes", 2, 1),
        pending("notes", LOCAL),
        verdict("notes", LOCAL, "review_mismatch"),
        verdict("notes", LOCAL, "review_expired"),
    ] {
        assert_eq!(
            refused(
                &mut progress,
                MC,
                A,
                &body(A, json!([changed.clone(), done("records", 3, 0)]))
            ),
            Error::Regressed,
            "{changed}"
        );
    }
    assert_eq!(
        refused(&mut progress, MC, A, &no_receipt(A)),
        Error::Regressed
    );
    // The same verdict again is no change.
    read(
        &mut progress,
        MC,
        A,
        &body(A, json!([done("notes", 2, 0), done("records", 3, 0)])),
    )
    .unwrap();
    assert!(progress.settled());

    let mut shared_group = start(&[(A, GroupId::MemoriesShared)]);
    read(
        &mut shared_group,
        MC,
        A,
        &body(
            A,
            json!([shared("memories_shared", "pending", [1, 0, 1, 0])]),
        ),
    )
    .unwrap();
    for back in [json!([pending("memories_shared", SHARED)]), json!([])] {
        let bytes = if back == json!([]) {
            no_receipt(A)
        } else {
            body(A, back)
        };
        assert_eq!(refused(&mut shared_group, MC, A, &bytes), Error::Regressed);
    }
    read(
        &mut shared_group,
        MC,
        B,
        &body(B, json!([received("memories_shared", 2, 1)])),
    )
    .unwrap();
    for back in [
        received("memories_shared", 1, 1),
        received("memories_shared", 2, 0),
        pending("memories_shared", SHARED),
    ] {
        assert_eq!(
            refused(&mut shared_group, MC, B, &body(B, json!([back.clone()]))),
            Error::Regressed,
            "{back}"
        );
    }
    assert_eq!(
        refused(&mut shared_group, MC, B, &no_receipt(B)),
        Error::Regressed
    );
}

#[test]
fn verdicts_belong_to_the_issuer_and_received_records_to_the_others() {
    let mut progress = start(&[(A, GroupId::AnswersLocal), (A, GroupId::AnswersShared)]);
    // The published refusals: one names a group that was never checked.
    assert_eq!(
        refused(
            &mut progress,
            MC,
            A,
            &recorded("mc-project-removal-v2/status-mismatch.json", A)
        ),
        Error::DifferentGroups
    );
    // A local group cannot be still sending records.
    let sending_local = json!({"group": "answers_local", "scope": LOCAL, "status": "pending",
        "deleted": 1, "kept_changed": 0, "tombstones_sent": 0, "not_sent": 0});
    assert_eq!(
        refused(
            &mut progress,
            MC,
            A,
            &body(A, json!([sending_local, pending("answers_shared", SHARED)]))
        ),
        Error::Unreadable
    );
    for (outcome, error) in [
        (
            shared("answers_shared", "pending", [1, 0, 1, 0]),
            Error::WrongRole,
        ),
        (
            shared("answers_shared", "done", [1, 0, 1, 0]),
            Error::WrongRole,
        ),
        (
            verdict("answers_shared", SHARED, "review_expired"),
            Error::WrongRole,
        ),
    ] {
        // Only the issuer reports these; the other computer only receives.
        let by_receiver = body(B, json!([outcome.clone()]));
        assert_eq!(
            refused(&mut progress, MC, B, &by_receiver),
            error,
            "{outcome}"
        );
    }
    assert_eq!(
        refused(
            &mut progress,
            MC,
            A,
            &body(
                A,
                json!([
                    done("answers_local", 1, 0),
                    received("answers_shared", 1, 0)
                ])
            )
        ),
        Error::WrongRole
    );
    read(
        &mut progress,
        MC,
        A,
        &body(
            A,
            json!([
                verdict("answers_shared", SHARED, "not_reviewed_here"),
                done("answers_local", 1, 0)
            ]),
        ),
    )
    .unwrap();
    assert!(progress.settled());
}

#[test]
fn replies_are_matched_to_their_reading_by_removal_service_and_computer_id() {
    let mut selection = complete(two_chats);
    for (computer, id) in [
        (A, GroupId::Notes),
        (B, GroupId::Notes),
        (B, GroupId::QuickSessions),
        (B, GroupId::WorkerChats),
    ] {
        selection.set(computer, id, true).unwrap();
    }
    let confirmed = reviewed(selection);
    let mut progress = confirmed.progress(removed()).unwrap();
    let mut again = confirmed.progress(removed()).unwrap();
    let a_done = body(A, json!([done("notes", 2, 0)]));
    // A read made for another reading of the same removal.
    let stray = again.queries().remove(0);
    let before = progress.rows().to_vec();
    assert_eq!(
        progress.accept(stray, &a_done),
        Err(Error::DifferentRemoval)
    );
    assert_eq!(progress.rows(), before);
    // Both computers have a notes group; only the id in the reply decides.
    assert_eq!(refused(&mut progress, MC, B, &a_done), Error::Unreadable);
    let mut other_removal: Value = serde_json::from_slice(&a_done).unwrap();
    other_removal["result"]["removal_id"] = json!("f".repeat(32));
    let other_removal = serde_json::to_vec(&other_removal).unwrap();
    assert_eq!(
        refused(&mut progress, MC, A, &other_removal),
        Error::Unreadable
    );
    let bare =
        serde_json::to_vec(&serde_json::from_slice::<Value>(&a_done).unwrap()["result"]).unwrap();
    assert_eq!(refused(&mut progress, MC, A, &bare), Error::Unreadable);
    let twice = body(A, json!([done("notes", 2, 0), done("notes", 2, 0)]));
    assert_eq!(refused(&mut progress, MC, A, &twice), Error::Unreadable);
    // Another service's groups on the same computer.
    let chats = recorded("prefrontal-project-removal-v1.1/status-done.json", B);
    assert_eq!(
        refused(&mut progress, MC, B, &chats),
        Error::DifferentGroups
    );
    assert_eq!(
        refused(&mut progress, AC, B, &body(B, json!([done("notes", 2, 0)]))),
        Error::DifferentGroups
    );

    read(&mut progress, MC, A, &a_done).unwrap();
    read(
        &mut progress,
        AC,
        B,
        &recorded("prefrontal-project-removal-v1.1/status-pending.json", B),
    )
    .unwrap();
    read(
        &mut progress,
        MC,
        B,
        &body(B, json!([pending("notes", LOCAL)])),
    )
    .unwrap();
    let issuers: Vec<_> = progress
        .rows()
        .iter()
        .map(|row| {
            (
                row.owner(),
                row.group(),
                row.issuer(),
                row.parts()[0].phase(),
            )
        })
        .collect();
    assert_eq!(
        issuers,
        [
            (MC, GroupId::Notes, A, Phase::Terminal),
            (MC, GroupId::Notes, B, Phase::Pending),
            (AC, GroupId::QuickSessions, B, Phase::Pending),
            (AC, GroupId::WorkerChats, B, Phase::Pending),
        ]
    );
    read(&mut progress, AC, B, &chats).unwrap();
    assert_eq!(pairs(&progress), [(MC, B.into())]);
    // The other reading took none of these replies.
    assert!(
        again
            .rows()
            .iter()
            .all(|row| row.parts()[0].report() == &Report::NotRead)
    );
    let first = again.queries().remove(0);
    again.accept(first, &a_done).unwrap();
}

#[test]
fn a_sending_issuer_keeps_its_counts_and_never_unsends_given_up_records() {
    let sending = |counts| body(A, json!([shared("memories_shared", "pending", counts)]));
    let finished = |counts| body(A, json!([shared("memories_shared", "done", counts)]));
    let mut progress = start(&[(A, GroupId::MemoriesShared)]);
    read(&mut progress, MC, A, &sending([3, 1, 2, 2])).unwrap();
    // Two records the issuer gave up sending cannot later become none.
    assert_eq!(
        read(&mut progress, MC, A, &finished([3, 1, 4, 0])),
        Err(Error::Regressed)
    );
    assert_eq!(phases(&progress), [vec![Phase::Partial, Phase::NotRead]]);
    // Local counts are fixed once sending starts; sent and unsent records
    // never go down.
    for counts in [[4, 1, 2, 2], [3, 0, 2, 2], [3, 1, 1, 2], [3, 1, 2, 1]] {
        assert_eq!(
            refused(&mut progress, MC, A, &sending(counts)),
            Error::Regressed,
            "{counts:?}"
        );
        assert_eq!(
            refused(&mut progress, MC, A, &finished(counts)),
            Error::Regressed,
            "{counts:?}"
        );
    }
    // A sending issuer can only go on sending or finish as done.
    for status in ["review_expired", "review_mismatch", "not_reviewed_here"] {
        let refusal = body(A, json!([verdict("memories_shared", SHARED, status)]));
        assert_eq!(
            refused(&mut progress, MC, A, &refusal),
            Error::Regressed,
            "{status}"
        );
    }
    read(&mut progress, MC, A, &sending([3, 1, 2, 2])).unwrap();
    read(&mut progress, MC, A, &sending([3, 1, 3, 3])).unwrap();
    read(&mut progress, MC, A, &finished([3, 1, 4, 3])).unwrap();
    assert_eq!(phases(&progress), [vec![Phase::Terminal, Phase::NotRead]]);
}

#[test]
fn agent_coordination_finishes_a_chat_group_with_every_reviewed_chat() {
    let picks = [(B, GroupId::QuickSessions), (B, GroupId::WorkerChats)];
    let pending = recorded("prefrontal-project-removal-v1.1/status-pending.json", B);
    let finished = recorded("prefrontal-project-removal-v1.1/status-done.json", B);
    // The published review lists one chat in each group; the published
    // status, from another store, deleted or kept two in each.
    let mut other_store = start(&picks);
    read(&mut other_store, AC, B, &pending).unwrap();
    assert_eq!(
        read(&mut other_store, AC, B, &finished),
        Err(Error::DifferentTotals)
    );
    assert_eq!(
        phases(&other_store),
        [vec![Phase::Pending], vec![Phase::Pending]]
    );

    let mut progress = start_from(two_chats, &picks);
    read(&mut progress, AC, B, &pending).unwrap();
    for (deleted, kept_changed) in [(1, 0), (2, 1), (0, 3), (u64::MAX, 1)] {
        let wrong = body(
            B,
            json!([
                done("quick_sessions", deleted, kept_changed),
                done("worker_chats", 1, 1)
            ]),
        );
        assert_eq!(
            refused(&mut progress, AC, B, &wrong),
            Error::DifferentTotals,
            "{deleted} + {kept_changed}"
        );
    }
    read(&mut progress, AC, B, &finished).unwrap();
    assert_eq!(
        phases(&progress),
        [vec![Phase::Terminal], vec![Phase::Terminal]]
    );
    assert!(progress.settled());
    // Each group is checked against its own count, kept or deleted alike.
    let mut split = start_from(two_chats, &picks);
    let both_ways = body(
        B,
        json!([done("worker_chats", 0, 2), done("quick_sessions", 2, 0)]),
    );
    read(&mut split, AC, B, &both_ways).unwrap();
    assert!(split.settled());
}

#[test]
fn a_correct_total_cannot_hide_a_chat_in_the_wrong_group() {
    let mut progress = start_from(
        |query, review| {
            if query.owner == AC {
                let quick = review["groups"][0].clone();
                assert_eq!(quick["group"], "quick_sessions");
                two_chats(query, review);
                review["groups"][0] = quick;
            }
        },
        &[(B, GroupId::QuickSessions), (B, GroupId::WorkerChats)],
    );
    let report = |quick, workers| {
        body(
            B,
            json!([
                done("worker_chats", 0, workers),
                done("quick_sessions", quick, 0)
            ]),
        )
    };
    assert_eq!(
        refused(&mut progress, AC, B, &report(2, 1)),
        Error::DifferentTotals
    );
    read(&mut progress, AC, B, &report(1, 2)).unwrap();
    assert!(progress.settled());
}
