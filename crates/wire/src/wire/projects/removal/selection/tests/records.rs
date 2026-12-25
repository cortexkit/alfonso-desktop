use super::confirmation::{registration_body, reply_for};
use super::*;
use crate::wire::projects::removal::{
    self, Target,
    selection::progress::{Error, Phase, Progress, Query as StatusQuery, RecordTotals, Report},
    selection::records::Review as RecordReview,
    status::Outcome,
};

const NOW: u64 = END - 1;
const RECEIPT: &str = "dd09f20a5c807784d1a96b668e71b2a1";

fn recording(name: &str) -> Vec<u8> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/phone-reader-project-removal-v1");
    std::fs::read(dir.join(format!("{name}.json"))).unwrap()
}

fn value(name: &str) -> Value {
    serde_json::from_slice(&recording(name)).unwrap()
}

fn recorded_request(request: &Request, name: &str) {
    let expected = value(&format!("{name}.request"));
    assert_eq!(request.op().name(), expected["method"]);
    assert_eq!(request.params(), &expected["params"]);
    assert_eq!(request.op().far_module(), Some("occipital"));
}

pub(super) fn empty(s: &mut Selection, computer: &str) {
    let query = s.begin_records(computer, NOW).unwrap().unwrap();
    let mut reply = value("12-preview-held-only");
    reply["result"]["computer"] = json!(computer);
    reply["result"]["projectId"] = json!(&*s.project);
    s.accept_records(query, &serde_json::to_vec(&reply).unwrap(), NOW)
        .unwrap();
}

fn selected(ids: &[&str]) -> Selection {
    let mut selection = complete_for("pj-1", |q, r| {
        if q.owner == Owner::AgentCoordination {
            let group = &mut r["groups"][0];
            group["counts"]["chats"] = json!(ids.len());
            group["chats"] = json!(
                ids.iter()
                    .map(|id| json!({"runner":"broca","harness":"broca","session_id":id}))
                    .collect::<Vec<_>>()
            );
        }
    });
    assert!(selection.begin_records(A, NOW).unwrap().is_none());
    selection.set(A, GroupId::QuickSessions, true).unwrap();
    assert_eq!(selection.preview(NOW), Err(Problem::Incomplete));
    selection
}

fn recorded(s: &mut Selection, name: &str) -> Arc<RecordReview> {
    let query = s.begin_records(A, NOW).unwrap().unwrap();
    recorded_request(&query.request(), name);
    assert_eq!(query.computer(), A);
    s.accept_records(query, &recording(name), NOW).unwrap();
    s.record_review(A).unwrap().clone()
}

#[test]
fn changing_the_chat_set_clears_only_its_record_choices_and_blocks_the_preview() {
    let mut s = selected(&["ses-a", "ses-b", "ses-c"]);
    let shown = recorded(&mut s, "01-preview");
    assert_eq!(shown.display.output_bytes, 22);
    assert_eq!(shown.count(GroupId::Display), Some(10));
    assert_eq!(shown.sends.held, 2);
    assert_eq!(shown.count(GroupId::SendRecords), Some(3));
    let unchecked = s.preview(NOW).unwrap();
    let owners = unchecked.params()["owners"].as_array().unwrap();
    assert_eq!(owners.len(), 6);
    assert_eq!(
        owners[2],
        json!({"module":"occipital","computer":A,"scope":"this_computer","review_digest":value("01-preview")["result"]["reviewDigest"],"selected":[]})
    );
    assert_eq!(owners[3]["module"], "prefrontal");
    assert_eq!(s.set(A, GroupId::Display, true), Err(Problem::UnknownGroup));
    for id in [GroupId::SendRecords, GroupId::Display] {
        s.set_record(&shown, id, true, NOW).unwrap();
    }
    s.set(B, GroupId::QuickSessions, true).unwrap();
    let query = s.begin_records(B, NOW).unwrap().unwrap();
    let mut second = value("01-preview");
    second["result"]["computer"] = json!(B);
    second["result"]["reviewDigest"] = json!("0".repeat(64));
    s.accept_records(query, &serde_json::to_vec(&second).unwrap(), NOW)
        .unwrap();
    let other = s.record_review(B).unwrap().clone();
    s.set_record(&other, GroupId::Display, true, NOW).unwrap();
    let both = s.preview(NOW).unwrap();
    assert_eq!(
        both.params()["owners"][2]["selected"],
        json!(["display", "send_records"])
    );
    assert_eq!(both.params()["owners"][5]["selected"], json!(["display"]));
    s.set(A, GroupId::WorkerChats, true).unwrap();
    let late = s.begin_records(A, NOW).unwrap().unwrap();
    assert!(s.record_review(A).is_none());
    assert_eq!(s.preview(NOW), Err(Problem::Incomplete));
    s.set(A, GroupId::WorkerChats, false).unwrap();
    assert_eq!(
        s.accept_records(late, &recording("01-preview"), NOW),
        Err(Problem::DifferentOpening)
    );
    recorded(&mut s, "01-preview");
    assert_eq!(
        s.set_record(&shown, GroupId::Display, true, NOW),
        Err(Problem::DifferentOpening)
    );
    let revised = s.preview(NOW).unwrap();
    assert_eq!(revised.params()["owners"][2]["selected"], json!([]));
    assert_eq!(revised.params()["owners"][5], both.params()["owners"][5]);
    s.set(A, GroupId::QuickSessions, false).unwrap();
    assert!(s.begin_records(A, NOW).unwrap().is_none());
    assert_eq!(
        s.preview(NOW).unwrap().params()["owners"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
}

#[test]
fn a_waiting_message_alone_never_enables_a_record_choice() {
    let mut s = selected(&["ses-c"]);
    let r = recorded(&mut s, "12-preview-held-only");
    assert_eq!(r.sends.held, 1);
    for id in [GroupId::Display, GroupId::SendRecords] {
        assert_eq!(s.set_record(&r, id, true, NOW), Err(Problem::NoItems));
    }
    assert_eq!(
        s.preview(NOW).unwrap().params()["owners"][2]["selected"],
        json!([])
    );
}

#[test]
fn a_refusal_bad_count_or_replaced_request_never_authorises_a_preview() {
    let mut s = selected(&["ses-b"]);
    for name in ["13-preview-empty", "14-preview-computer-unknown"] {
        let query = s.begin_records(A, NOW).unwrap().unwrap();
        assert_eq!(
            s.accept_records(query, &recording(name), NOW),
            Err(Problem::Unreadable(review::Error::Unreadable))
        );
    }
    for (path, v) in [
        ("/computer", json!(B)),
        ("/projectId", json!("other")),
        ("/reviewDigest", json!("0")),
        ("/groups/0/chats", json!(2)),
        ("/groups/1/records", json!(0)),
        ("/groups/0/cards", json!(u64::MAX)),
        ("/groups/0/group", json!("send_records")),
    ] {
        let mut reply = value("05-preview-one-chat");
        *reply["result"].pointer_mut(path).unwrap() = v;
        let query = s.begin_records(A, NOW).unwrap().unwrap();
        assert!(
            s.accept_records(query, &serde_json::to_vec(&reply).unwrap(), NOW)
                .is_err()
        );
        assert_eq!(s.preview(NOW), Err(Problem::Incomplete));
    }
    let late = s.begin_records(A, NOW).unwrap().unwrap();
    let first = recorded(&mut s, "05-preview-one-chat");
    s.set_record(&first, GroupId::Display, true, NOW).unwrap();
    let new = recorded(&mut s, "07-preview-again");
    assert_ne!(first.digest, new.digest);
    assert_eq!(
        s.accept_records(late, &recording("05-preview-one-chat"), NOW),
        Err(Problem::DifferentOpening)
    );
    assert!(!s.checked(A, GroupId::Display));
    assert_eq!(
        s.set_record(&first, GroupId::Display, true, NOW),
        Err(Problem::DifferentOpening)
    );
    assert_eq!(
        s.preview(NOW).unwrap().params()["owners"][2]["review_digest"],
        new.digest
    );
}

fn progress(preview: &str, ids: &[&str], groups: &[GroupId]) -> Progress {
    let mut s = selected(ids);
    let r = recorded(&mut s, preview);
    for &id in groups {
        s.set_record(&r, id, true, NOW).unwrap();
    }
    let pending = s.into_preview(NOW).unwrap();
    let requested = pending.request().params()["owners"].clone();
    let mut before = registration_body();
    let mut after = reply_for(pending.request());
    for body in [&mut before, &mut after] {
        body["project"]["project_id"] = json!("pj-1");
    }
    let wrapped = |v| Ok(serde_json::to_vec(&json!({"result":v})).unwrap());
    let registration = removal::preview(&Target::Project("pj-1".into()), wrapped(before)).unwrap();
    let reviewed = pending.accept(&registration, wrapped(after), NOW).unwrap();
    let affected = &reviewed.affected()[2];
    assert_eq!(affected.owner(), Owner::ChatViews);
    assert_eq!(affected.selected_groups(), groups.len() as u64);
    assert_eq!(affected.computers()[0].id(), A);
    let (built, gate) = reviewed.removal("key", NOW).unwrap();
    assert_eq!(gate.choice.as_bytes(), built.body());
    assert_eq!(built.params()["owners"], requested);
    assert_eq!(requested[2]["review_digest"], r.digest);
    assert_eq!(
        requested[2]["selected"],
        json!(groups.iter().map(|g| g.as_str()).collect::<Vec<_>>())
    );
    reviewed
        .progress(wrapped(
            json!({"project_id":"pj-1","generation":1,"removal_id":RECEIPT}),
        ))
        .unwrap()
}

fn query(p: &Progress) -> StatusQuery {
    let mut queries = p
        .queries()
        .into_iter()
        .filter(|q| q.owner() == Owner::ChatViews);
    let q = queries.next().unwrap();
    assert!(queries.next().is_none());
    assert_eq!(q.computer(), A);
    q
}

// The component recordings use short ids (rm-1 through rm-5). The registry
// supplies a 32-digit hex receipt. Change only that id on both sides here.
fn status(p: &mut Progress, name: &str) {
    let q = query(p);
    let mut reply = value(name);
    let mut expected = value(&format!("{name}.request"));
    assert_eq!(
        expected["params"]["removalId"],
        reply["result"]["removalId"]
    );
    expected["params"]["removalId"] = json!(RECEIPT);
    reply["result"]["removalId"] = json!(RECEIPT);
    let request = q.request();
    assert_eq!(request.op().name(), expected["method"]);
    assert_eq!(request.params(), &expected["params"]);
    p.accept(q, &serde_json::to_vec(&reply).unwrap()).unwrap();
}

fn reports(p: &Progress) -> Vec<Report> {
    p.rows()
        .iter()
        .filter(|r| r.owner() == Owner::ChatViews)
        .map(|r| r.parts()[0].report().clone())
        .collect()
}

fn totals(deleted: u64, changed: u64, kept: u64, none_removed: bool) -> Report {
    Report::Records(RecordTotals {
        deleted,
        already_gone: 0,
        changed,
        kept,
        none_removed,
    })
}

#[test]
fn both_record_groups_follow_their_receipt_without_counting_held_messages() {
    let mut p = progress(
        "01-preview",
        &["ses-a", "ses-b", "ses-c"],
        &[GroupId::Display, GroupId::SendRecords],
    );
    let first = query(&p);
    assert_eq!(
        p.accept(first, &recording("02-status-no-receipt")),
        Err(Error::Unreadable)
    );
    status(&mut p, "02-status-no-receipt");
    assert_eq!(reports(&p), [Report::NoReceipt, Report::NoReceipt]);
    status(&mut p, "03-status-waiting");
    let late = query(&p);
    let mut between = value("03-status-waiting");
    between["result"]["removalId"] = json!(RECEIPT);
    between["result"]["groups"][0] =
        value("04-status-done-one-chat-kept")["result"]["groups"][0].take();
    p.accept(query(&p), &serde_json::to_vec(&between).unwrap())
        .unwrap();
    assert_eq!(
        reports(&p),
        [totals(5, 0, 5, false), Report::Outcome(Outcome::Pending)]
    );
    assert_eq!(p.rows()[0].parts()[0].phase(), Phase::Terminal);
    assert_eq!(p.rows()[1].parts()[0].phase(), Phase::Pending);
    let mut old = value("03-status-waiting");
    old["result"]["removalId"] = json!(RECEIPT);
    assert_eq!(
        p.accept(late, &serde_json::to_vec(&old).unwrap()),
        Err(Error::Regressed)
    );
    let saved = p.rows().to_vec();
    for (path, val) in [
        ("/groups/1/kept", json!(3)),
        ("/groups/1/selected", json!(false)),
        ("/groups/1/deleted", json!(u64::MAX)),
        ("/state", json!("waiting")),
    ] {
        let mut bad = value("04-status-done-one-chat-kept");
        bad["result"]["removalId"] = json!(RECEIPT);
        *bad["result"].pointer_mut(path).unwrap() = val;
        assert!(
            p.accept(query(&p), &serde_json::to_vec(&bad).unwrap())
                .is_err()
        );
        assert_eq!(p.rows(), saved);
    }
    status(&mut p, "04-status-done-one-chat-kept");
    assert_eq!(
        reports(&p),
        [totals(5, 0, 5, false), totals(2, 0, 1, false)]
    );
    assert!(!p.queries().iter().any(|q| q.owner() == Owner::ChatViews));
    assert!(
        !p.settled(),
        "Agent Coordination has not yet reported its own result"
    );
}

#[test]
fn changed_record_verdict_and_expired_review_are_not_deletions() {
    let mut p = progress("05-preview-one-chat", &["ses-b"], &[GroupId::SendRecords]);
    status(&mut p, "06-status-changed-line");
    assert_eq!(reports(&p), [totals(0, 1, 0, false)]);
    let mut p = progress(
        "07-preview-again",
        &["ses-b"],
        &[GroupId::Display, GroupId::SendRecords],
    );
    status(&mut p, "08-status-verdict");
    assert_eq!(reports(&p), [totals(0, 0, 5, true), totals(0, 0, 1, true)]);
    let mut p = progress("07-preview-again", &["ses-b"], &[GroupId::Display]);
    status(&mut p, "11-status-review-expired");
    assert_eq!(reports(&p), [Report::Outcome(Outcome::Expired)]);
    let p = progress("05-preview-one-chat", &["ses-b"], &[]);
    assert!(reports(&p).is_empty());
    assert!(!p.queries().iter().any(|q| q.owner() == Owner::ChatViews));
}

#[test]
fn an_unchecked_record_group_waits_but_never_gains_a_result_row() {
    let mut p = progress("09-preview-display-only", &["ses-b"], &[GroupId::Display]);
    status(&mut p, "10-status-display-only-waiting");
    assert_eq!(reports(&p), [Report::Outcome(Outcome::Pending)]);
    let mut reply = value("10-status-display-only-waiting");
    reply["result"]["removalId"] = json!(RECEIPT);
    reply["result"]["groups"][0]["state"] = json!("done");
    reply["result"]["groups"][0]["deleted"] = json!(5);
    let mut invalid = reply.clone();
    invalid["result"]["groups"][1]["deleted"] = json!(1);
    assert!(
        p.accept(query(&p), &serde_json::to_vec(&invalid).unwrap())
            .is_err()
    );
    assert_eq!(reports(&p), [Report::Outcome(Outcome::Pending)]);
    p.accept(query(&p), &serde_json::to_vec(&reply).unwrap())
        .unwrap();
    assert_eq!(reports(&p), [totals(5, 0, 0, false)]);
    assert!(!p.queries().iter().any(|q| q.owner() == Owner::ChatViews));
}

#[test]
fn a_verdict_can_report_aged_out_records_but_no_deletions_or_changes() {
    let mut p = progress(
        "07-preview-again",
        &["ses-b"],
        &[GroupId::Display, GroupId::SendRecords],
    );
    let mut body = value("08-status-verdict");
    body["result"]["removalId"] = json!(RECEIPT);
    body["result"]["groups"][1]["kept"] = json!(0);
    for field in ["changed", "deleted"] {
        let mut bad = body.clone();
        bad["result"]["groups"][1][field] = json!(1);
        assert_eq!(
            p.accept(query(&p), &serde_json::to_vec(&bad).unwrap()),
            Err(Error::DifferentTotals)
        );
        assert_eq!(reports(&p), [Report::NotRead, Report::NotRead]);
    }
    body["result"]["groups"][1]["alreadyGone"] = json!(1);
    p.accept(query(&p), &serde_json::to_vec(&body).unwrap())
        .unwrap();
    assert_eq!(
        reports(&p)[1],
        Report::Records(RecordTotals {
            none_removed: true,
            already_gone: 1,
            deleted: 0,
            changed: 0,
            kept: 0
        })
    );
}

#[test]
fn a_record_review_expires_seven_days_from_the_request_not_its_reply() {
    let start = NOW - 7 * 86_400_000;
    let mut s = selected(&["ses-b"]);
    let q = s.begin_records(A, start).unwrap().unwrap();
    s.accept_records(q, &recording("05-preview-one-chat"), start + 1000)
        .unwrap();
    let shown = s.record_review(A).unwrap().clone();
    s.set_record(&shown, GroupId::Display, true, NOW - 1)
        .unwrap();
    assert!(s.preview(NOW - 1).is_ok());
    assert_eq!(s.preview(NOW), Err(Problem::Expired));
    assert_eq!(
        s.set_record(&shown, GroupId::SendRecords, true, NOW),
        Err(Problem::Expired)
    );
    assert_eq!(s.into_preview(NOW).err(), Some(Problem::Expired));
}

#[test]
fn the_registry_limit_includes_each_chat_review_even_with_no_records_checked() {
    let computers: Vec<_> = (1..=11).map(|id| format!("{id:032x}")).collect();
    let (mut reading, queries) = Reading::start(PROJECT, &computers).unwrap();
    let (_, examples) = Reading::start(PROJECT, &[A.to_owned()]).unwrap();
    for query in queries {
        let mut body = reply(examples.iter().find(|q| q.owner == query.owner).unwrap());
        body["result"]["computer"] = json!(query.computer());
        reading
            .accept(query, &serde_json::to_vec(&body).unwrap())
            .unwrap();
    }
    let mut s = reading.finish(NOW).unwrap();
    for computer in &computers[..9] {
        s.set(computer, GroupId::QuickSessions, true).unwrap();
        empty(&mut s, computer);
    }
    assert_eq!(
        s.preview(NOW).unwrap().params()["owners"]
            .as_array()
            .unwrap()
            .len(),
        32
    );
    s.set(&computers[9], GroupId::QuickSessions, true).unwrap();
    empty(&mut s, &computers[9]);
    assert_eq!(s.preview(NOW), Err(Problem::TooLarge));
}
