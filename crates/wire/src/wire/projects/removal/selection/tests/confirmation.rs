use subc_client_rs::CallError;

use super::*;
use crate::wire::projects::removal::{
    self, Failure as Answer, Plan, Target,
    selection::confirmation::{
        Attempt, Completion, Failure, Held, Pending, Reviewed, Stage, Ticket,
    },
    status::Scope,
};

const NOW: u64 = END - 1;
const KEY: &str = "confirm-receipt";
const RECEIPT: &str = "e406b4d621bd4ce9b8cb6196ecb90c5d";

#[test]
fn the_recorded_two_computer_selection_round_trips_without_rewriting_the_reply() {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("project-removal-v1/combined-owners.json")).unwrap();
    let [plan, write, get, list] = rows.as_slice() else {
        panic!("expected a complete registry exchange")
    };
    let mut selection = complete(|_, _| {});
    for group in [
        GroupId::MemoriesShared,
        GroupId::AnswersShared,
        GroupId::MemoriesLocal,
        GroupId::Notes,
    ] {
        selection.set(A, group, true).unwrap();
    }
    let pending = selection.into_preview(NOW).unwrap();
    assert_eq!(pending.request().params(), &plan["request"]);
    let registration = registration(registration_body());
    let reviewed = pending
        .accept(&registration, ok(&plan["reply"]), NOW)
        .unwrap();
    assert_eq!(
        reviewed.summary(),
        plan["reply"]["result"]["operator_summary"]
            .as_str()
            .unwrap()
    );
    let counts = reviewed
        .affected()
        .iter()
        .map(|row| row.selected_groups())
        .collect::<Vec<_>>();
    assert_eq!(counts, [2, 2, 0, 0, 0]);
    let (built, gate) = reviewed.removal("confirm-combined-owners", NOW).unwrap();
    assert_eq!(built.params(), &write["request"]);
    assert_eq!(built.op().name(), write["method"].as_str().unwrap());
    assert_eq!(gate.choice.as_bytes(), built.body());
    let receipt = reviewed.receipt(ok(&write["reply"])).unwrap();
    assert_eq!(receipt.generation(), 23);
    assert_eq!(
        receipt.removal_id(),
        get["request"]["removal_id"].as_str().unwrap()
    );
    assert_eq!(get["reply"]["result"]["owners"], built.params()["owners"]);
    assert_eq!(
        get["reply"]["result"],
        list["reply"]["result"]["receipts"][0]
    );
    assert_eq!(
        reviewed.removal("confirm-combined-owners", END).err(),
        Some(Problem::Expired)
    );
}

fn served(case: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/project-removal-v1/served.json");
    let rows: Vec<Value> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    rows.into_iter().find(|row| row["case"] == case).unwrap()
}

fn ok(body: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(body).unwrap())
}

fn wrapped(result: Value) -> Value {
    json!({ "result": result })
}

/// The published reply to a reviewed preview, moved onto this project. Its
/// own affected rows describe groups of another selection and are replaced.
fn published() -> Value {
    let mut reply = served("preview-reviewed-groups")["reply"]["result"].take();
    reply["project"]["project_id"] = json!(PROJECT);
    reply
}

/// The registration-only preview of the same project: no reviewed parts,
/// and a digest of its own.
pub(super) fn registration_body() -> Value {
    let mut body = published();
    let members = body.as_object_mut().unwrap();
    members.remove("affected");
    members.remove("operator_summary");
    body["plan_digest"] = json!("fe".repeat(32));
    body
}

fn registration(body: Value) -> Plan {
    removal::preview(&Target::Project(PROJECT.into()), ok(&wrapped(body))).unwrap()
}

/// A reply whose affected rows are written from the request's own entries,
/// naming each computer as the registration preview does.
pub(super) fn reply_for(request: &Request) -> Value {
    let name = |id: &Value| match id.as_str().unwrap() {
        A => "Studio",
        B => "Workshop",
        _ => unreachable!(),
    };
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
                .map(|id| json!({"id": id, "name": name(id)}))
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
    reply
}

fn picked() -> Selection {
    let mut s = complete(|_, _| {});
    s.set(A, GroupId::MemoriesShared, true).unwrap();
    s.set(A, GroupId::Notes, true).unwrap();
    s
}

fn accept(pending: Pending, reply: Value) -> Result<Reviewed, Failure> {
    pending.accept(&registration(registration_body()), ok(&wrapped(reply)), NOW)
}

#[test]
fn a_reviewed_preview_builds_only_the_removal_it_reviewed() {
    let s = picked();
    let preview = s.preview(NOW).unwrap();
    let pending = s.into_preview(NOW).unwrap();
    assert_eq!(pending.request(), &preview);
    let reviewed = accept(pending, reply_for(&preview)).unwrap();
    assert_eq!(
        reviewed.summary(),
        published()["operator_summary"].as_str().unwrap()
    );
    assert_eq!(reviewed.selection().preview(NOW).unwrap(), preview);
    let rows: Vec<_> = reviewed
        .affected()
        .iter()
        .map(|row| {
            let computers: Vec<_> = row.computers().iter().map(|c| (c.id(), c.name())).collect();
            (row.owner(), row.scope(), row.selected_groups(), computers)
        })
        .collect();
    assert_eq!(
        rows,
        [
            (
                Owner::MagicContext,
                Scope::Shared,
                1,
                vec![(A, "Studio"), (B, "Workshop")]
            ),
            (Owner::MagicContext, Scope::Local, 1, vec![(A, "Studio")]),
            (
                Owner::AgentCoordination,
                Scope::Local,
                0,
                vec![(A, "Studio")]
            ),
            (Owner::MagicContext, Scope::Local, 0, vec![(B, "Workshop")]),
            (
                Owner::AgentCoordination,
                Scope::Local,
                0,
                vec![(B, "Workshop")]
            ),
        ]
    );

    let (request, operation) = reviewed.removal(KEY, NOW).unwrap();
    let mut params = preview.params().clone();
    params["plan_digest"] = published()["plan_digest"].clone();
    params["request_key"] = json!(KEY);
    // Published requests order every object's members by name.
    params.sort_all_objects();
    // The digest is the reviewed preview's, never the registration's.
    assert_ne!(params["plan_digest"], registration_body()["plan_digest"]);
    assert_eq!(request.op(), Op::ProjectRemove);
    assert!(crate::wire::projects::is_write(request.op()));
    assert_eq!(request.params(), &params);
    let body = serde_json::to_vec(&json!({"method": "project.remove", "params": params})).unwrap();
    assert_eq!(request.body(), body);
    assert_eq!(operation.kind, "project.remove");
    assert_eq!(operation.target, PROJECT);
    assert_eq!(operation.choice.as_bytes(), body);

    let mut answer = served("remove-reviewed-groups")["reply"].take();
    answer["result"]["project_id"] = json!(PROJECT);
    let receipt = reviewed.receipt(ok(&answer)).unwrap();
    assert_eq!(receipt.generation(), 11);
    assert_eq!(receipt.removal_id(), RECEIPT);
}

#[test]
fn a_removal_with_nothing_checked_still_names_every_review() {
    let pending = complete(|_, _| {}).into_preview(NOW).unwrap();
    let reply = reply_for(pending.request());
    let reviewed = accept(pending, reply).unwrap();
    assert_eq!(reviewed.affected().len(), 5);
    assert!(
        reviewed
            .affected()
            .iter()
            .all(|row| row.selected_groups() == 0)
    );
    let (request, operation) = reviewed.removal(KEY, NOW).unwrap();
    assert_eq!(
        request.params(),
        &json!({"project_id":PROJECT,"plan_digest":published()["plan_digest"],"request_key":KEY,"owners":[
            {"computer":A,"module":"magic-context","scope":"all_computers","review_digest":"a".repeat(64),"shared_with":[A,B],"selected":[]},
            {"computer":A,"module":"magic-context","scope":"this_computer","review_digest":"a".repeat(64),"selected":[]},
            {"computer":A,"module":"prefrontal","scope":"this_computer","review_digest":"c".repeat(64),"selected":[]},
            {"computer":B,"module":"magic-context","scope":"this_computer","review_digest":"d".repeat(64),"selected":[]},
            {"computer":B,"module":"prefrontal","scope":"this_computer","review_digest":"e".repeat(64),"selected":[]}
        ]})
    );
    assert_eq!(operation.choice.as_bytes(), request.body());
}

#[test]
fn namesakes_and_a_shorter_shared_roster_are_matched_by_id() {
    let s = complete(|query, r| {
        if query.computer() == A && query.owner == Owner::MagicContext {
            r["sharing"] = json!("off");
            r["groups"]
                .as_array_mut()
                .unwrap()
                .retain(|g| g["scope"] == "this_computer");
        }
    });
    assert_eq!(s.shared_with(), [B]);
    let pending = s.into_preview(NOW).unwrap();
    // Both computers are called Studio; only their ids tell them apart.
    let mut reply = reply_for(pending.request());
    for row in reply["affected"].as_array_mut().unwrap() {
        for computer in row["computers"].as_array_mut().unwrap() {
            computer["name"] = json!("Studio");
        }
    }
    reply["computers"][1]["name"] = json!("Studio");
    let mut body = registration_body();
    body["computers"][1]["name"] = json!("Studio");
    let reviewed = pending
        .accept(&registration(body), ok(&wrapped(reply)), NOW)
        .unwrap();
    let rows = reviewed.affected();
    assert_eq!(rows.len(), 5);
    assert_eq!(
        (rows[2].owner(), rows[2].scope()),
        (Owner::MagicContext, Scope::Shared)
    );
    assert_eq!(rows[2].computers().len(), 1);
    assert_eq!(rows[2].computers()[0].id(), B);
    assert_eq!(rows[0].computers()[0].id(), A);
    assert!(
        rows.iter()
            .flat_map(|row| row.computers())
            .all(|c| c.name() == "Studio")
    );
}

type Edit = (String, Box<dyn Fn(&mut Value)>);

fn set(at: &str, value: Value) -> Edit {
    let path = at.to_owned();
    (
        format!("{at} = {value}"),
        Box::new(move |body| *body.pointer_mut(&path).unwrap() = value.clone()),
    )
}

fn put(at: &str, key: &'static str, value: Value) -> Edit {
    let path = at.to_owned();
    (
        format!("{at}/{key} added as {value}"),
        Box::new(move |body| {
            body.pointer_mut(&path).unwrap()[key] = value.clone();
        }),
    )
}

fn drop_member(at: &str, key: &'static str) -> Edit {
    let path = at.to_owned();
    (
        format!("{at}/{key} removed"),
        Box::new(move |body| {
            body.pointer_mut(&path)
                .unwrap()
                .as_object_mut()
                .unwrap()
                .remove(key)
                .unwrap();
        }),
    )
}

fn rows(label: &str, edit: impl Fn(&mut Vec<Value>) + 'static) -> Edit {
    (
        label.to_owned(),
        Box::new(move |body| edit(body["result"]["affected"].as_array_mut().unwrap())),
    )
}

/// Reads one edited reply to a fresh preview of the same selection.
fn read(edit: impl FnOnce(&mut Value)) -> Result<Reviewed, Failure> {
    let pending = picked().into_preview(NOW).unwrap();
    let mut body = wrapped(reply_for(pending.request()));
    edit(&mut body);
    pending.accept(&registration(registration_body()), ok(&body), NOW)
}

#[test]
fn a_reply_that_differs_from_its_request_or_the_registry_is_refused() {
    assert!(read(|_| {}).is_ok());
    let a_and_b = json!([{"id":A,"name":"Studio"},{"id":B,"name":"Workshop"}]);
    let edits: Vec<Edit> = vec![
        // Rows that describe other entries than the request's.
        set("/result/affected/0/module", json!("prefrontal")),
        set("/result/affected/2/module", json!("magic-context")),
        set("/result/affected/0/scope", json!("this_computer")),
        set("/result/affected/1/scope", json!("all_computers")),
        set("/result/affected/0/selected_groups", json!(2)),
        set("/result/affected/1/selected_groups", json!(0)),
        set("/result/affected/2/selected_groups", json!(1)),
        set("/result/affected/0/selected_groups", json!("1")),
        set("/result/affected/0/computers/0/id", json!(B)),
        set(
            "/result/affected/0/computers",
            json!([{"id":A,"name":"Studio"}]),
        ),
        set(
            "/result/affected/0/computers",
            json!([{"id":B,"name":"Workshop"},{"id":A,"name":"Studio"}]),
        ),
        set("/result/affected/1/computers/0/id", json!(B)),
        set("/result/affected/1/computers", a_and_b),
        set("/result/affected/1/computers", json!([])),
        set("/result/affected/0/computers/1/name", json!("  ")),
        set("/result/affected/0/computers/0/name", json!("")),
        set("/result/affected/1/computers/0/name", json!("Studio 2")),
        set("/result/affected/3/computers/0/name", json!("Studio")),
        rows("last row missing", |r| drop(r.pop())),
        rows("extra row", |r| r.push(r[4].clone())),
        rows("rows swapped", |r| r.swap(3, 4)),
        rows("no rows", Vec::clear),
        // Confirmation words that cannot be shown as one line.
        set("/result/operator_summary", json!("")),
        set("/result/operator_summary", json!("   ")),
        set("/result/operator_summary", json!("x".repeat(201))),
        set("/result/operator_summary", json!("é".repeat(201))),
        set("/result/operator_summary", json!("Remove\nproject")),
        set("/result/operator_summary", json!("Remove\tproject")),
        set("/result/operator_summary", json!("Remove\u{7f}")),
        // The registry changed since the registration preview.
        set("/result/shared", json!(false)),
        set("/result/computers/1/folders", json!(2)),
        set("/result/computers/1/name", json!("Other")),
        drop_member("/result/computers/1", "name"),
        set(
            "/result/computers",
            json!([{"folders":0,"machine_id":A,"name":"Studio"}]),
        ),
        set("/result/project/name", json!("Atlas")),
        set("/result/project/project_id", json!("pj-other")),
        put(
            "/result",
            "workspace",
            json!({"workspace_id":"ws-field","name":"Desk"}),
        ),
        (
            "an effect added".to_owned(),
            Box::new(|body: &mut Value| {
                body["result"]["effects"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"code":"project_kind_cleared"}))
            }) as Box<dyn Fn(&mut Value)>,
        ),
        set("/result/plan_digest", json!("AF".repeat(32))),
        set("/result/plan_digest", json!("")),
        // Null where a member may only be omitted, and missing members.
        put("/result", "workspace", Value::Null),
        set("/result/computers/0/name", Value::Null),
        put("/result/effects/0", "count", Value::Null),
        set("/result/operator_summary", Value::Null),
        set("/result/affected", Value::Null),
        set("/result/affected/0/computers/0/name", Value::Null),
        set("/result", Value::Null),
        drop_member("/result", "affected"),
        drop_member("/result", "operator_summary"),
        drop_member("/result", "plan_digest"),
        drop_member("/result/affected/0", "selected_groups"),
        drop_member("/result/affected/0/computers/0", "name"),
        // Unknown members.
        put("", "id", json!(1)),
        put("/result", "removal_id", json!(RECEIPT)),
        put("/result/project", "kind", json!("notes")),
        put("/result/computers/0", "online", json!(true)),
        put("/result/affected/0", "groups", json!([])),
        put("/result/affected/0/computers/0", "folders", json!(0)),
        // Positional arrays in place of objects, in each member order.
        set("/result/project", json!([PROJECT, "Field notes"])),
        set("/result/computers/0", json!([A, "Studio", 0])),
        set("/result/effects/0", json!(["registration_removed"])),
        set("/result/affected/0/computers/0", json!([A, "Studio"])),
        set(
            "/result/affected/2",
            json!([[{"id":A,"name":"Studio"}], "prefrontal", "this_computer", 0]),
        ),
    ];
    for (label, edit) in edits {
        assert_eq!(
            read(|body| edit(body)).err(),
            Some(Failure::Reply(Answer::Unreadable)),
            "{label}"
        );
    }
    let mut longest = "é".repeat(200);
    let reviewed = read(|body| body["result"]["operator_summary"] = json!(longest)).unwrap();
    assert_eq!(reviewed.summary(), longest);
    longest.push('.');
    assert!(read(|body| body["result"]["operator_summary"] = json!(longest)).is_err());
}

#[test]
fn the_confirmation_needs_a_single_line_but_preserves_the_registrys_escapes() {
    let summary = r#"Remove project "Field notes" on ‹Studio\u{2028}West›"#;
    let reviewed = read(|value| value["result"]["operator_summary"] = json!(summary)).unwrap();
    assert_eq!(reviewed.summary(), summary);
    for ch in ['\u{061c}', '\u{200e}', '\u{200f}']
        .into_iter()
        .chain('\u{2028}'..='\u{202e}')
        .chain('\u{2066}'..='\u{2069}')
    {
        let answer =
            read(|value| value["result"]["operator_summary"] = json!(format!("Studio{ch}West")));
        assert_eq!(
            answer.err(),
            Some(Failure::Reply(Answer::Unreadable)),
            "{ch:?}"
        );
    }
}

#[test]
fn repeated_members_and_arrays_in_the_raw_reply_are_refused() {
    let raw = |edit: &dyn Fn(String) -> String| {
        let pending = picked().into_preview(NOW).unwrap();
        let text = serde_json::to_string(&wrapped(reply_for(pending.request()))).unwrap();
        let bytes = edit(text).into_bytes();
        pending
            .accept(&registration(registration_body()), Ok(bytes), NOW)
            .err()
    };
    assert_eq!(raw(&|text| text), None);
    let unreadable = Some(Failure::Reply(Answer::Unreadable));
    // Each member is sent twice: first with the given value, then as before.
    let machine = format!("\"machine_id\":\"{A}\",");
    for (member, first) in [
        ("\"operator_summary\":", "\"operator_summary\":\"Remove\","),
        ("\"shared\":", "\"shared\":true,"),
        ("\"machine_id\":", machine.as_str()),
        ("\"selected_groups\":", "\"selected_groups\":1,"),
        ("\"result\":", "\"result\":{},"),
    ] {
        let doubled = |text: String| text.replacen(member, &format!("{first}{member}"), 1);
        assert_eq!(raw(&doubled), unreadable, "{member}");
    }
    let bare = |text: String| {
        let value: Value = serde_json::from_str(&text).unwrap();
        serde_json::to_string(&value["result"]).unwrap()
    };
    assert_eq!(raw(&bare), unreadable);
    let listed = |text: String| format!("[{text}]");
    assert_eq!(raw(&listed), unreadable);
}

#[test]
fn a_refused_or_lost_preview_keeps_the_service_answer() {
    let refusal = |body: Value| CallError::Module(serde_json::from_value(body).unwrap());
    let busy =
        json!({"code":"bound_by_live_agent","message":"busy","detail":{"agent_ids":["agent-one"]}});
    for (error, answer) in [
        (
            refusal(served("changed-roster-after-preview")["reply"].take()),
            Answer::Refused("operator_approval_stale".into()),
        ),
        (refusal(busy), Answer::InUse(vec!["agent-one".into()])),
        (CallError::NotSent("no route".into()), Answer::NoAnswer),
    ] {
        let pending = picked().into_preview(NOW).unwrap();
        let plan = registration(registration_body());
        assert_eq!(
            pending.accept(&plan, Err(error), NOW).err(),
            Some(Failure::Reply(answer))
        );
    }
}

#[test]
fn every_step_refuses_an_expired_review() {
    assert_eq!(picked().into_preview(END).err(), Some(Problem::Expired));
    let pending = picked().into_preview(NOW).unwrap();
    let reply = reply_for(pending.request());
    let plan = registration(registration_body());
    assert_eq!(
        pending
            .accept(&plan, ok(&wrapped(reply.clone())), END)
            .err(),
        Some(Failure::Expired)
    );
    let reviewed = accept(picked().into_preview(NOW).unwrap(), reply).unwrap();
    assert_eq!(reviewed.removal(KEY, END).err(), Some(Problem::Expired));
    for key in ["", "  "] {
        assert_eq!(reviewed.removal(key, NOW).err(), Some(Problem::NoKey));
    }
    assert!(reviewed.removal(KEY, NOW).is_ok());
}

#[test]
fn only_this_projects_unchanged_registration_confirms_it() {
    let mut body = registration_body();
    body["project"]["project_id"] = json!("pj-other");
    let other = removal::preview(&Target::Project("pj-other".into()), ok(&wrapped(body))).unwrap();
    let space = json!({"workspace":{"workspace_id":"space","name":"Desk"},"shared":false,
        "computers":[],"projects":[],"projects_total":0,
        "effects":[{"code":"workspace_removed"}],"plan_digest":"0f".repeat(32)});
    let space = removal::preview(&Target::Workspace("space".into()), ok(&wrapped(space))).unwrap();
    for plan in [other, space] {
        let pending = picked().into_preview(NOW).unwrap();
        let reply = reply_for(pending.request());
        assert_eq!(
            pending.accept(&plan, ok(&wrapped(reply)), NOW).err(),
            Some(Failure::WrongRegistration)
        );
    }
    let edits: [fn(&mut Value); 4] = [
        |b| b["computers"][1]["folders"] = json!(2),
        |b| drop(b["computers"][1].as_object_mut().unwrap().remove("name")),
        |b| {
            b["effects"]
                .as_array_mut()
                .unwrap()
                .push(json!({"code":"project_kind_cleared"}))
        },
        |b| b["project"]["name"] = json!("Atlas"),
    ];
    for edit in edits {
        let mut body = registration_body();
        edit(&mut body);
        let pending = picked().into_preview(NOW).unwrap();
        let reply = reply_for(pending.request());
        assert_eq!(
            pending
                .accept(&registration(body), ok(&wrapped(reply)), NOW)
                .err(),
            Some(Failure::Reply(Answer::Unreadable))
        );
    }
}

#[test]
fn the_registration_only_reader_refuses_a_reviewed_preview() {
    let pending = picked().into_preview(NOW).unwrap();
    let reply = reply_for(pending.request());
    assert_eq!(
        removal::preview(&Target::Project(PROJECT.into()), ok(&wrapped(reply))),
        Err(Answer::Unreadable)
    );
}

fn reviewed_in(workspace: bool) -> Reviewed {
    let pending = picked().into_preview(NOW).unwrap();
    let mut reply = reply_for(pending.request());
    let mut body = registration_body();
    if workspace {
        for value in [&mut reply, &mut body] {
            value["workspace"] = json!({"workspace_id":"ws-field","name":"Desk"});
            value["effects"]
                .as_array_mut()
                .unwrap()
                .push(json!({"code":"workspace_kept"}));
        }
    }
    pending
        .accept(&registration(body), ok(&wrapped(reply)), NOW)
        .unwrap()
}

#[test]
fn a_receipt_must_name_this_removal_exactly() {
    let answer = |edit: &dyn Fn(&mut Value)| {
        let mut result = json!({"project_id":PROJECT,"removal_id":RECEIPT,"generation":11});
        edit(&mut result);
        ok(&wrapped(result))
    };
    let unplaced = reviewed_in(false);
    let placed = reviewed_in(true);
    let in_space = |r: &mut Value| r["workspace_id"] = json!("ws-field");
    let read = |reviewed: &Reviewed, edit: &dyn Fn(&mut Value)| {
        reviewed
            .receipt(answer(edit))
            .map(|r| (r.generation(), r.removal_id().to_owned()))
    };
    let receipt = Ok((11, RECEIPT.to_owned()));
    assert_eq!(read(&unplaced, &|_| {}), receipt);
    assert_eq!(read(&placed, &in_space), receipt);
    let unreadable = Err(Answer::Unreadable);
    assert_eq!(read(&unplaced, &in_space), unreadable);
    assert_eq!(read(&placed, &|_| {}), unreadable);
    let edits: [fn(&mut Value); 3] = [
        |r| r["workspace_id"] = json!("ws-other"),
        |r| r["workspace_id"] = Value::Null,
        |r| r["project_id"] = json!("pj-other"),
    ];
    for edit in edits {
        assert_eq!(read(&placed, &edit), unreadable);
    }
    let edits: [fn(&mut Value); 12] = [
        |r| r["removal_id"] = json!(RECEIPT.to_uppercase()),
        |r| r["removal_id"] = json!(&RECEIPT[1..]),
        |r| r["removal_id"] = json!(format!("{RECEIPT}0")),
        |r| r["removal_id"] = json!(format!("g{}", &RECEIPT[1..])),
        |r| r["removal_id"] = Value::Null,
        |r| drop(r.as_object_mut().unwrap().remove("removal_id")),
        |r| drop(r.as_object_mut().unwrap().remove("generation")),
        |r| r["generation"] = Value::Null,
        |r| r["generation"] = json!(-1),
        |r| r["deleted"] = json!(3),
        |r| r["project_id"] = json!("pj-other"),
        |r| *r = json!([PROJECT, Value::Null, 11, RECEIPT]),
    ];
    for edit in edits {
        assert_eq!(read(&unplaced, &edit), unreadable);
    }
    let body = |text: &str| Ok(text.as_bytes().to_vec());
    let text = format!(
        "{{\"result\":{{\"generation\":11,\"project_id\":\"{PROJECT}\",\"removal_id\":\"{RECEIPT}\"}}}}"
    );
    assert!(unplaced.receipt(body(&text)).is_ok());
    for wrong in [
        text.replacen(
            "\"generation\":11",
            "\"generation\":11,\"generation\":11",
            1,
        ),
        text.replacen("{\"result\":", "{\"result\":{},\"result\":", 1),
        format!("[{text}]"),
        text["{\"result\":".len()..text.len() - 1].to_owned(),
    ] {
        assert_eq!(
            unplaced.receipt(body(&wrong)).map(|r| r.generation()),
            Err(Answer::Unreadable),
            "{wrong}"
        );
    }
    let stale = CallError::Module(
        serde_json::from_value(served("changed-roster-after-preview")["reply"].take()).unwrap(),
    );
    assert_eq!(
        unplaced.receipt(Err(stale)).err(),
        Some(Answer::Refused("operator_approval_stale".into()))
    );
    assert_eq!(
        unplaced
            .receipt(Err(CallError::NotSent("no route".into())))
            .err(),
        Some(Answer::NoAnswer)
    );
}

const OPENING: u64 = 7;

fn reviewed_pick() -> Reviewed {
    let pending = picked().into_preview(NOW).unwrap();
    let reply = reply_for(pending.request());
    accept(pending, reply).unwrap()
}

fn attempt() -> Attempt {
    reviewed_pick().into_attempt(A, OPENING, KEY, NOW).unwrap()
}

fn removed() -> Result<Vec<u8>, CallError> {
    ok(&wrapped(
        json!({"project_id":PROJECT,"removal_id":RECEIPT,"generation":11}),
    ))
}

fn refused(code: &str) -> Result<Vec<u8>, CallError> {
    let error = json!({"code": code, "message": "no", "detail": {"agent_ids": ["agent-one"]}});
    Err(CallError::Module(serde_json::from_value(error).unwrap()))
}

/// A press on the button drawn now, from the attempt's own computer and
/// opening.
fn press(attempt: &mut Attempt) -> (Request, Ticket) {
    let revision = attempt.press_revision();
    attempt.dispatch(A, OPENING, revision, NOW).unwrap()
}

fn generation(completion: Completion) -> u64 {
    match completion {
        Completion::Removed(progress) => progress.generation(),
        other => panic!("expected a removal, got {other:?}"),
    }
}

#[test]
fn an_attempt_sends_exactly_the_reviewed_removal_and_nothing_after_its_receipt() {
    let (expected, operation) = reviewed_pick().removal(KEY, NOW).unwrap();
    let mut attempt = attempt();
    assert_eq!(attempt.stage(), Stage::Unsent);
    assert_eq!(attempt.operation(), &operation);
    assert_eq!(attempt.operation().choice.as_bytes(), expected.body());
    assert_eq!(attempt.summary(), reviewed_pick().summary());
    assert_eq!(attempt.affected(), reviewed_pick().affected());
    assert_eq!(
        attempt.selection().preview(NOW).unwrap(),
        picked().preview(NOW).unwrap()
    );
    assert_eq!((attempt.computer(), attempt.opening()), (A, OPENING));
    assert_eq!(attempt.key(), KEY);
    assert!(attempt.receipt().is_none());

    let (sent, ticket) = press(&mut attempt);
    assert_eq!(sent, expected);
    assert_eq!(sent.body(), expected.body());
    assert_eq!(sent.params()["request_key"], KEY);
    assert_eq!(sent.params()["plan_digest"], published()["plan_digest"]);
    assert_eq!(attempt.stage(), Stage::Sending);
    // While a send is on its way, even a press on the current button waits.
    let now = attempt.press_revision();
    assert_eq!(
        attempt.dispatch(A, OPENING, now, NOW).err(),
        Some(Held::Sending)
    );
    assert_eq!(generation(attempt.complete(ticket, removed())), 11);
    let receipt = attempt.receipt().unwrap();
    assert_eq!((receipt.generation(), receipt.removal_id()), (11, RECEIPT));
    assert!(matches!(attempt.stage(), Stage::Removed(r) if r.removal_id() == RECEIPT));
    let now = attempt.press_revision();
    assert_eq!(
        attempt.dispatch(A, OPENING, now, NOW).err(),
        Some(Held::Settled)
    );
}

#[test]
fn only_an_unknown_outcome_offers_try_again_with_the_original_bytes() {
    let mismatched = |edit: fn(&mut Value)| {
        let mut body = json!({"project_id":PROJECT,"removal_id":RECEIPT,"generation":11});
        edit(&mut body);
        ok(&wrapped(body))
    };
    type Answered = Result<Vec<u8>, CallError>;
    let unknown: Vec<(&str, Answered, Answer)> = vec![
        (
            "not sent",
            Err(CallError::NotSent("no route".into())),
            Answer::NoAnswer,
        ),
        (
            "unreadable",
            Ok(b"{\"result\":".to_vec()),
            Answer::Unreadable,
        ),
        (
            "another project",
            mismatched(|b| b["project_id"] = json!("pj-other")),
            Answer::Unreadable,
        ),
        (
            "a workspace this project is not in",
            mismatched(|b| b["workspace_id"] = json!("ws-field")),
            Answer::Unreadable,
        ),
        (
            "a malformed removal id",
            mismatched(|b| b["removal_id"] = json!("not-a-receipt")),
            Answer::Unreadable,
        ),
    ];
    let mut attempt = attempt();
    let (first, mut ticket) = press(&mut attempt);
    for (label, answer, failure) in unknown {
        match attempt.complete(ticket, answer) {
            Completion::Failed(got) => assert_eq!(got, failure, "{label}"),
            other => panic!("{label}: {other:?}"),
        }
        assert_eq!(attempt.stage(), Stage::Unknown(failure), "{label}");
        assert!(attempt.receipt().is_none(), "{label}");
        // Try removal again, also after the connection to the same computer
        // came back: the same computer id and opening, the same bytes.
        let (again, next) = press(&mut attempt);
        assert_eq!(again, first, "{label}");
        assert_eq!(again.body(), first.body(), "{label}");
        ticket = next;
    }
    assert_eq!(generation(attempt.complete(ticket, removed())), 11);
}

#[test]
fn a_refusal_is_final() {
    let stale = CallError::Module(
        serde_json::from_value(served("changed-roster-after-preview")["reply"].take()).unwrap(),
    );
    for (answer, failure) in [
        (
            Err(stale),
            Answer::Refused("operator_approval_stale".into()),
        ),
        (
            refused("bound_by_live_agent"),
            Answer::InUse(vec!["agent-one".into()]),
        ),
        (
            refused("unknown_code"),
            Answer::Refused("unknown_code".into()),
        ),
    ] {
        let mut attempt = attempt();
        let (_, ticket) = press(&mut attempt);
        assert!(matches!(
            attempt.complete(ticket, answer),
            Completion::Failed(got) if got == failure
        ));
        assert_eq!(attempt.stage(), Stage::Refused(failure));
        let now = attempt.press_revision();
        assert_eq!(
            attempt.dispatch(A, OPENING, now, NOW).err(),
            Some(Held::Settled)
        );
    }
}

#[test]
fn a_press_counts_only_with_the_revision_drawn_for_the_current_stage() {
    let mut attempt = attempt();
    let mut seen = std::collections::BTreeSet::new();
    let unsent = attempt.press_revision();
    seen.insert(unsent);
    // A press from another opening, or with a wrong revision, spends nothing.
    assert_eq!(
        attempt.dispatch(A, OPENING + 1, unsent, NOW).err(),
        Some(Held::Elsewhere)
    );
    assert_eq!(
        attempt.dispatch(A, OPENING, unsent + 1, NOW).err(),
        Some(Held::StalePress)
    );
    assert_eq!(attempt.press_revision(), unsent);
    assert_eq!(attempt.stage(), Stage::Unsent);

    let (first, ticket) = attempt.dispatch(A, OPENING, unsent, NOW).unwrap();
    // The same press queued twice.
    assert_eq!(
        attempt.dispatch(A, OPENING, unsent, NOW).err(),
        Some(Held::StalePress)
    );
    let sending = attempt.press_revision();
    assert!(seen.insert(sending));
    assert!(matches!(
        attempt.complete(ticket, Err(CallError::NotSent("lost".into()))),
        Completion::Failed(Answer::NoAnswer)
    ));
    let unknown = attempt.press_revision();
    assert!(seen.insert(unknown));
    // A press made while Remove, or the sending state, was on screen arrives
    // only now. It must not become a Try removal again nobody saw.
    for late in [unsent, sending] {
        assert_eq!(
            attempt.dispatch(A, OPENING, late, NOW).err(),
            Some(Held::StalePress)
        );
    }
    assert_eq!(attempt.stage(), Stage::Unknown(Answer::NoAnswer));
    let (again, ticket) = attempt.dispatch(A, OPENING, unknown, NOW).unwrap();
    assert_eq!(again.body(), first.body());
    assert!(seen.insert(attempt.press_revision()));
    attempt.complete(ticket, removed());
    assert!(seen.insert(attempt.press_revision()));
    assert_eq!(
        attempt.dispatch(A, OPENING, unknown, NOW).err(),
        Some(Held::StalePress)
    );
}

#[test]
fn another_computer_or_opening_never_sends_the_removal() {
    let mut attempt = attempt();
    for (computer, opening) in [(B, OPENING), (A, OPENING + 1), (B, OPENING + 1)] {
        let now = attempt.press_revision();
        assert_eq!(
            attempt.dispatch(computer, opening, now, NOW).err(),
            Some(Held::Elsewhere)
        );
    }
    let (_, ticket) = press(&mut attempt);
    attempt.complete(ticket, Err(CallError::NotSent("lost".into())));
    // An unknown outcome offers Try again only on the original computer and
    // opening.
    for (computer, opening) in [(B, OPENING), (A, OPENING + 1)] {
        let now = attempt.press_revision();
        assert_eq!(
            attempt.dispatch(computer, opening, now, NOW).err(),
            Some(Held::Elsewhere)
        );
    }
    assert_eq!(attempt.stage(), Stage::Unknown(Answer::NoAnswer));
    let (again, _) = press(&mut attempt);
    assert_eq!(again.body(), attempt.operation().choice.as_bytes());

    for computer in ["", "  ", "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA", "aaaa"] {
        assert_eq!(
            reviewed_pick()
                .into_attempt(computer, OPENING, KEY, NOW)
                .err(),
            Some(Problem::InvalidRoster),
            "{computer:?}"
        );
    }
    for key in ["", "  "] {
        assert_eq!(
            reviewed_pick().into_attempt(A, OPENING, key, NOW).err(),
            Some(Problem::NoKey)
        );
    }
    assert_eq!(
        reviewed_pick().into_attempt(A, OPENING, KEY, END).err(),
        Some(Problem::Expired)
    );
}

#[test]
fn expiry_ends_try_again_but_a_late_receipt_of_the_send_still_counts() {
    let mut attempt = attempt();
    assert!(!attempt.expired(NOW));
    let now = attempt.press_revision();
    assert_eq!(
        attempt.dispatch(A, OPENING, now, END).err(),
        Some(Held::Expired)
    );
    assert_eq!(attempt.stage(), Stage::Unsent);
    let (_, ticket) = press(&mut attempt);
    attempt.complete(ticket, Err(CallError::NotSent("lost".into())));
    assert!(attempt.expired(END));
    let now = attempt.press_revision();
    assert_eq!(
        attempt.dispatch(A, OPENING, now, END).err(),
        Some(Held::Expired)
    );
    assert_eq!(attempt.press_revision(), now);

    // The send left while the review was current; its receipt arrives after
    // the review expired and still settles the removal.
    let (_, ticket) = press(&mut attempt);
    assert!(attempt.expired(END));
    assert_eq!(generation(attempt.complete(ticket, removed())), 11);
    assert_eq!(attempt.receipt().unwrap().removal_id(), RECEIPT);
}

#[test]
fn tickets_and_presses_belong_to_one_attempt_even_when_every_input_is_the_same() {
    let mut first = attempt();
    let mut second = attempt();
    assert_ne!(first.press_revision(), second.press_revision());
    let other = second.press_revision();
    assert_eq!(
        first.dispatch(A, OPENING, other, NOW).err(),
        Some(Held::StalePress)
    );
    assert_eq!(first.stage(), Stage::Unsent);

    let (one, first_ticket) = press(&mut first);
    let (two, second_ticket) = press(&mut second);
    assert_eq!(one.body(), two.body());
    assert_ne!(first.press_revision(), second.press_revision());
    // The first attempt's receipt handed to the second changes nothing there.
    assert!(matches!(
        second.complete(first_ticket, removed()),
        Completion::Stale
    ));
    assert_eq!(second.stage(), Stage::Sending);
    assert!(second.receipt().is_none());
    assert!(matches!(
        second.complete(second_ticket, Err(CallError::NotSent("lost".into()))),
        Completion::Failed(Answer::NoAnswer)
    ));
    assert_eq!(second.stage(), Stage::Unknown(Answer::NoAnswer));
    // The first attempt never heard its answer, so it never sends again.
    assert_eq!(first.stage(), Stage::Sending);
    let now = first.press_revision();
    assert_eq!(
        first.dispatch(A, OPENING, now, NOW).err(),
        Some(Held::Sending)
    );
}

#[test]
fn a_removal_with_a_record_review_goes_only_to_its_own_computer() {
    let mut selection = complete(|_, _| {});
    selection.set(A, GroupId::QuickSessions, true).unwrap();
    super::records::empty(&mut selection, A);
    let pending = selection.into_preview(NOW).unwrap();
    let reply = reply_for(pending.request());
    let reviewed = accept(pending, reply).unwrap();
    let (expected, _) = reviewed.removal(KEY, NOW).unwrap();
    // The removal is served by B, although the records are read on A.
    let mut attempt = reviewed.into_attempt(B, OPENING, KEY, NOW).unwrap();
    assert!(attempt.selection().record_review(A).is_some());
    let revision = attempt.press_revision();
    assert_eq!(
        attempt.dispatch(A, OPENING, revision, NOW).err(),
        Some(Held::Elsewhere)
    );
    let (sent, ticket) = attempt.dispatch(B, OPENING, revision, NOW).unwrap();
    assert_eq!(sent.body(), expected.body());
    let owners = sent.params()["owners"].as_array().unwrap();
    assert_eq!(owners.len(), 6);
    assert_eq!(owners[2]["module"], "occipital");
    assert_eq!(owners[2]["computer"], A);
    attempt.complete(ticket, Err(CallError::NotSent("lost".into())));
    let revision = attempt.press_revision();
    let (again, ticket) = attempt.dispatch(B, OPENING, revision, NOW).unwrap();
    assert_eq!(again.body(), expected.body());
    let Completion::Removed(progress) = attempt.complete(ticket, removed()) else {
        panic!("expected a removal")
    };
    assert!(
        progress
            .rows()
            .iter()
            .any(|row| row.issuer() == A && row.group() == GroupId::QuickSessions)
    );
    assert!(attempt.selection().record_review(A).is_some());
}
