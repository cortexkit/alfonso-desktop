use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;

const TOOLS: &[u8] = include_bytes!("../../../../../../fixtures/connections-app-v1.17/tools.json");
const APPROVE: &[u8] =
    include_bytes!("../../../../../../fixtures/connections-app-v1.17/tools-approve.json");
const SET: &[u8] =
    include_bytes!("../../../../../../fixtures/connections-app-v1.17/tools-set.json");
const STALE: &[u8] =
    include_bytes!("../../../../../../fixtures/connections-app-v1.17/tools-stale-revision.json");

/// The listed revisions of the sample's two tools, and the later revision of
/// `remove` the approval sample approves.
const REMOVE_LISTED: &str =
    "sha256:7d2dd2079abcb047be15dcd756fd9d7c50b06673659e5a28e21351ae971d2792";
const SEARCH_LISTED: &str =
    "sha256:13fe1bdecf631f942820d952468984d89a59427301ba6f0519b9ab48b3482b26";
const REMOVE_APPROVED: &str =
    "sha256:34834127689321590533c4a2c96e8b25c3bb95fec9edcd155c2b44c850bc60f4";

fn sample(file: &[u8]) -> Value {
    serde_json::from_slice(file).expect("a pinned sample")
}

/// The body a request carries, `{method, params}`.
fn sent((_, _, body): Request) -> Value {
    serde_json::from_slice(&body).unwrap()
}

/// A recorded response frame's body, as the client hands it over.
fn response(frame: &Value) -> Vec<u8> {
    assert_eq!(frame["type"], "Response", "the sample is a response frame");
    serde_json::to_vec(&frame["body"]).unwrap()
}

/// The same body wrapped in `{"result": …}`, as the management surface sends
/// it.
fn wrapped(body: &[u8]) -> Vec<u8> {
    let body: Value = serde_json::from_slice(body).unwrap();
    serde_json::to_vec(&json!({ "result": body })).unwrap()
}

/// A recorded error frame's body, as the client hands it over.
fn frame_refusal(frame: &Value) -> CallError {
    assert_eq!(frame["type"], "Error", "the sample is an error frame");
    let body = &frame["body"];
    let mut error = ErrorBody::new(
        body["code"].as_str().unwrap(),
        body["message"].as_str().unwrap(),
    );
    error.detail = body.get("detail").cloned();
    CallError::Module(error)
}

fn refusal(code: &str, message: &str, detail: Value) -> CallError {
    let mut error = ErrorBody::new(code, message);
    error.detail = Some(detail);
    CallError::Module(error)
}

fn ok(body: Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(&body).unwrap())
}

/// A listed row every reader takes, named `name`.
fn row(name: &str) -> Value {
    json!({
        "name": name,
        "title": format!("Title of {name}"),
        "description": "Does a thing",
        "revision": REMOVE_LISTED,
        "status": "active",
        "label": "read",
        "label_source": "server",
        "tags": [],
    })
}

/// `row` with `key` set to `value`, or left out for `None`.
fn with(mut row: Value, key: &str, value: Option<Value>) -> Value {
    let fields = row.as_object_mut().unwrap();
    match value {
        Some(value) => fields.insert(key.into(), value),
        None => fields.remove(key),
    };
    row
}

fn list_of(rows: Vec<Value>) -> List {
    decode_list(&serde_json::to_vec(&json!({ "tools": rows })).unwrap()).unwrap()
}

#[test]
fn the_list_sample_replays_its_request_and_every_value_of_both_tools() {
    assert_list_sample(TOOLS, Listing::Listed);
}

#[test]
fn the_legacy_list_sample_still_reads_without_a_listing_status() {
    let legacy = fixture_bytes!("connections-app-v1.13/tools.json");
    assert_list_sample(legacy, Listing::Unreported);
}

/// A completed listing is not approval. Changing the local program holds
/// both tools, and accepting one new revision leaves the other on hold.
#[test]
fn a_changed_program_keeps_each_listed_tool_on_hold_until_its_own_approval() {
    let record = sample(include_bytes!(
        "../../../../../../fixtures/connections-local-mcp-v1.6/rehold.json"
    ));
    let read = |key: &str| {
        let body = serde_json::to_vec(&record[key]).unwrap();
        let list = list_reply(Ok(body.clone())).unwrap();
        assert_eq!(list_reply(Ok(wrapped(&body))).unwrap(), list);
        assert_eq!(
            (list.listing, list.skipped, list.tools.len()),
            (Listing::Listed, 0, 2)
        );
        assert_eq!(list.tools[0].name, "read_note");
        assert_eq!(list.tools[1].name, "write_note");
        list.tools
    };
    let before = read("tools_before");
    let held = read("tools_after");
    let after = read("tools_after_approval");
    for (old, new) in before.iter().zip(&held) {
        assert_eq!(old.status, Status::Active);
        assert_ne!(old.revision, new.revision);
        assert_eq!(new.status, Status::Held);
        assert_eq!(new.held_reason, Some(HeldReason::Changed));
    }
    let id = record["row_after"]["connection_id"].as_str().unwrap();
    let stale = &record["stale_approval"];
    assert_eq!(
        sent(approve(id, [("write_note", before[1].revision.as_str())])),
        stale["request"]
    );
    assert_eq!(
        approve_reply(["write_note"], Err(frame_refusal(&stale["reply"]))).map_err(|r| r.refusal),
        Err(Refusal::RevisionChanged)
    );
    let accepted = &record["approval"];
    assert_eq!(
        sent(approve(id, [("write_note", held[1].revision.as_str())])),
        accepted["request"]
    );
    let reply = response(&accepted["reply"]);
    assert_eq!(
        approve_reply(["read_note"], Ok(reply.clone())).map_err(|r| r.refusal),
        Err(Refusal::Unconfirmed)
    );
    assert_eq!(approve_reply(["write_note"], Ok(reply)), Ok(()));
    assert_eq!(after[0], held[0]);
    assert_eq!(after[1].revision, held[1].revision);
    assert_eq!(after[1].status, Status::Active);
    assert_eq!(after[1].held_reason, None);
}

fn assert_list_sample(bytes: &[u8], listing: Listing) {
    let sample = sample(bytes);
    assert_eq!(sent(list("server-demo")), sample["request"]);
    assert_eq!(sample["request"]["method"], "connections.tools");
    assert_eq!(
        sample["request"]["params"],
        json!({ "connection_id": "server-demo" })
    );
    let body = response(&sample["reply"]);
    let read = list_reply(Ok(body.clone())).unwrap();
    assert_eq!(
        read,
        List {
            listing,
            tools: vec![
                Tool {
                    name: "remove".into(),
                    title: "Remove an item".into(),
                    description: Some("Remove an item in the demo service".into()),
                    revision: REMOVE_LISTED.into(),
                    status: Status::Held,
                    label: Label::Destructive,
                    label_source: LabelSource::Server,
                    tags: vec![],
                    held_reason: Some(HeldReason::NewTool),
                    not_offered: None,
                    view_only: false,
                },
                Tool {
                    name: "search".into(),
                    title: "Search".into(),
                    description: Some("Search in the demo service".into()),
                    revision: SEARCH_LISTED.into(),
                    status: Status::Active,
                    label: Label::Read,
                    label_source: LabelSource::Server,
                    tags: vec![],
                    held_reason: None,
                    not_offered: None,
                    view_only: false,
                },
            ],
            skipped: 0,
        }
    );
    assert_eq!(list_reply(Ok(wrapped(&body))).unwrap(), read);
}

#[test]
fn the_approval_sample_replays_its_request_at_a_changed_revision_and_reads_as_approved() {
    let sample = sample(APPROVE);
    let params = &sample["request"]["params"];
    assert_eq!(sample["request"]["method"], "connections.tools.approve");
    assert_eq!(
        params["tools"][0]["revision"], REMOVE_APPROVED,
        "the approval names a later revision than the list sample"
    );
    assert_ne!(REMOVE_APPROVED, REMOVE_LISTED);
    assert_eq!(
        sent(approve("server-demo", [("remove", REMOVE_APPROVED)])),
        sample["request"]
    );
    let body = response(&sample["reply"]);
    assert_eq!(
        sample["reply"]["body"],
        json!({ "outcome": "approved", "tools": ["remove"] })
    );
    assert_eq!(approve_one("remove", Ok(body.clone())), Ok(()));
    assert_eq!(approve_one("remove", Ok(wrapped(&body))), Ok(()));
    // The answer names `remove`: it confirms no other tool.
    assert_eq!(approve_one("search", Ok(body)), Err(Refusal::Unconfirmed));
}

#[test]
fn the_stale_sample_replays_its_request_at_the_listed_revision_and_reads_as_changed() {
    let sample = sample(STALE);
    assert_eq!(sample["request"]["method"], "connections.tools.approve");
    assert_eq!(
        sent(approve("server-demo", [("remove", REMOVE_LISTED)])),
        sample["request"]
    );
    assert_eq!(
        approve_one("remove", Err(frame_refusal(&sample["reply"]))),
        Err(Refusal::RevisionChanged)
    );
    // The same refusal in a reply's body reads the same.
    let body = json!({ "result": { "error": sample["reply"]["body"] } });
    assert_eq!(
        approve_one("remove", ok(body)),
        Err(Refusal::RevisionChanged)
    );
}

/// The recorded set combines `off` and `label`, which the app never sends:
/// its request is checked as data, and its reply through the reader the
/// app's own changes use.
#[test]
fn the_combined_set_sample_is_checked_as_data_and_its_reply_reads_as_updated() {
    let sample = sample(SET);
    assert_eq!(
        sample["request"],
        json!({
            "method": "connections.tools.set",
            "params": {
                "connection_id": "server-demo",
                "tool": "remove",
                "off": true,
                "label": "destructive",
            },
        })
    );
    let body = response(&sample["reply"]);
    assert_eq!(
        sample["reply"]["body"],
        json!({ "outcome": "updated", "tool": "remove" })
    );
    assert_eq!(set_reply("remove", Ok(body.clone())), Ok(()));
    assert_eq!(set_reply("remove", Ok(wrapped(&body))), Ok(()));
    assert_eq!(set_reply("search", Ok(body)), Err(Refusal::Unconfirmed));
}

/// Labelling a destructive tool "write" lifts a restriction, so Service
/// Connections asks the person before it answers. The app sends what it always
/// sent for that label, and reads the answer after a yes and after a declined
/// check.
#[test]
fn a_less_strict_label_goes_as_recorded_and_reads_a_yes_and_a_declined_check() {
    let sample = sample(fixture_bytes!(
        "connections-app-v1.26/tools-set-less-strict.json"
    ));
    assert_eq!(sample["check"]["op"], "operator.confirm");
    assert_eq!(sample["check"]["operation"], sample["request"]["method"]);
    assert_eq!(
        sent(set("server-demo", "remove", Change::MarkWrite)),
        sample["request"]
    );
    let yes = response(&sample["reply"]);
    assert_eq!(set_reply("remove", Ok(yes.clone())), Ok(()));
    assert_eq!(set_reply("remove", Ok(wrapped(&yes))), Ok(()));
    let declined = json!({ "outcome": "declined" });
    for body in [declined.clone(), json!({ "result": declined })] {
        assert_eq!(set_reply("remove", ok(body)), Err(Refusal::Declined));
    }
}

/// Each change the app makes sends exactly its own keys: the keys it doesn't
/// set are left out, never sent as `null`.
#[test]
fn every_change_sends_exactly_its_own_keys() {
    let revision = REMOVE_LISTED;
    let cases = [
        (
            Change::TurnOff,
            json!({ "connection_id": "c", "tool": "t", "off": true }),
        ),
        (
            Change::TurnOn { revision },
            json!({ "connection_id": "c", "tool": "t", "off": false, "revision": revision }),
        ),
        (
            Change::MarkRead { revision },
            json!({ "connection_id": "c", "tool": "t", "label": "read", "revision": revision }),
        ),
        (
            Change::MarkWrite,
            json!({ "connection_id": "c", "tool": "t", "label": "write" }),
        ),
        (
            Change::MarkDestructive,
            json!({ "connection_id": "c", "tool": "t", "label": "destructive" }),
        ),
    ];
    for (change, expected) in cases {
        let body = sent(set("c", "t", change));
        assert_eq!(body["method"], "connections.tools.set", "{change:?}");
        assert_eq!(body["params"], expected, "{change:?}");
        let params = body["params"].as_object().unwrap();
        assert!(
            !(params.contains_key("off") && params.contains_key("label")),
            "{change:?} sends both off and label"
        );
        let needs_revision = matches!(change, Change::TurnOn { .. } | Change::MarkRead { .. });
        assert_eq!(
            params.contains_key("revision"),
            needs_revision,
            "{change:?}"
        );
        assert!(params.values().all(|value| !value.is_null()), "{change:?}");
    }

    let body = sent(approve("c", [("t", revision)]));
    assert_eq!(body["method"], "connections.tools.approve");
    assert_eq!(
        body["params"],
        json!({ "connection_id": "c", "tools": [{ "name": "t", "revision": revision }] })
    );
    let body = sent(list("c"));
    assert_eq!(body["method"], "connections.tools");
    assert_eq!(body["params"], json!({ "connection_id": "c" }));
}

#[test]
fn values_this_app_does_not_know_read_as_unknown_without_their_words() {
    let mut odd = row("odd");
    odd["status"] = json!("zzstatus");
    odd["label"] = json!("zzlabel");
    odd["label_source"] = json!("zzsource");
    odd["tags"] = json!(["repeatable", "zztag", "external"]);
    odd["held_reason"] = json!("zzreason");
    let mut kinds = row("kinds");
    kinds["status"] = json!(5);
    kinds["label"] = json!(null);
    kinds["label_source"] = json!(["server"]);
    kinds["tags"] = json!("repeatable");
    kinds["held_reason"] = json!(7);
    let mut missing = row("missing");
    for key in ["status", "label", "label_source", "tags"] {
        missing = with(missing, key, None);
    }
    let read = list_of(vec![odd, kinds, missing]);
    assert_eq!(read.skipped, 0, "unknown values never leave a row out");
    let [odd, kinds, missing] = read.tools.as_slice() else {
        panic!("three rows: {read:?}")
    };
    assert_eq!(
        (odd.status, odd.label, odd.label_source, odd.held_reason),
        (
            Status::Unknown,
            Label::Unknown,
            LabelSource::Unknown,
            Some(HeldReason::Unknown)
        )
    );
    assert_eq!(odd.tags, [Tag::Repeatable, Tag::Unknown, Tag::External]);
    assert_eq!(
        (
            kinds.status,
            kinds.label,
            kinds.label_source,
            kinds.held_reason
        ),
        (
            Status::Unknown,
            Label::Unknown,
            LabelSource::Unknown,
            Some(HeldReason::Unknown)
        )
    );
    assert_eq!(kinds.tags, [Tag::Unknown]);
    assert_eq!(
        (missing.status, missing.label, missing.label_source),
        (Status::Unknown, Label::Unknown, LabelSource::Unknown)
    );
    assert_eq!(missing.tags, [Tag::Unknown]);
    assert_eq!(missing.held_reason, None);
    let kept = format!("{read:?}");
    assert!(!kept.contains("zz"), "a raw word was kept: {kept}");
}

#[test]
fn every_known_word_reads_as_its_own_value() {
    let mut rows = Vec::new();
    for (index, (status, label, source, reason)) in [
        ("active", "read", "server", json!(null)),
        (
            "held",
            "write",
            "reviewed",
            json!("new_tool_requires_approval"),
        ),
        (
            "held",
            "destructive",
            "you",
            json!("tool_changed_requires_approval"),
        ),
        (
            "off",
            "unclassified",
            "you",
            json!("credential_returning_tool"),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut row = row(&format!("tool-{index}"));
        row["status"] = json!(status);
        row["label"] = json!(label);
        row["label_source"] = json!(source);
        row["held_reason"] = reason;
        rows.push(row);
    }
    let read = list_of(rows);
    let values: Vec<_> = read
        .tools
        .iter()
        .map(|tool| (tool.status, tool.label, tool.label_source, tool.held_reason))
        .collect();
    assert_eq!(
        values,
        [
            (Status::Active, Label::Read, LabelSource::Server, None),
            (
                Status::Held,
                Label::Write,
                LabelSource::Reviewed,
                Some(HeldReason::NewTool)
            ),
            (
                Status::Held,
                Label::Destructive,
                LabelSource::You,
                Some(HeldReason::Changed)
            ),
            (
                Status::Off,
                Label::Unclassified,
                LabelSource::You,
                Some(HeldReason::ReturnsCredentials)
            ),
        ]
    );
}

/// A row that can't be named or shown is left out and counted, and the
/// readable rows around it still show.
#[test]
fn rows_without_a_name_a_title_or_a_well_formed_revision_are_left_out_and_counted() {
    let mut broken = Vec::new();
    for name in [None, Some(json!(null)), Some(json!("")), Some(json!(42))] {
        broken.push(with(row("x"), "name", name));
    }
    for title in [
        None,
        Some(json!(null)),
        Some(json!("")),
        Some(json!(" \t\n")),
    ] {
        broken.push(with(row("titled"), "title", title));
    }
    let upper = REMOVE_LISTED.to_uppercase().replace("SHA256:", "sha256:");
    for revision in [
        None,
        Some(json!(null)),
        Some(json!("")),
        Some(json!("sha256:")),
        Some(json!("sha256:0e75")),
        Some(json!(format!("{REMOVE_LISTED}0"))),
        Some(json!(upper)),
        Some(json!(REMOVE_LISTED.replace("sha256:", "md5:"))),
        Some(json!(REMOVE_LISTED.replace('0', "g"))),
    ] {
        broken.push(with(row("revised"), "revision", revision));
    }
    broken.push(json!(null));
    broken.push(json!("remove"));
    let count = broken.len();
    let mut rows = vec![row("first")];
    rows.extend(broken);
    rows.push(row("last"));
    let read = list_of(rows);
    assert_eq!(read.skipped, count);
    let names: Vec<_> = read.tools.iter().map(|tool| tool.name.as_str()).collect();
    assert_eq!(names, ["first", "last"]);
    assert!(read.tools.iter().all(|tool| !tool.view_only));
}

#[test]
fn a_null_description_is_none_while_a_missing_one_makes_the_row_view_only() {
    let mut null = row("null");
    null["description"] = json!(null);
    let missing = with(row("missing"), "description", None);
    let mut number = row("number");
    number["description"] = json!(3);
    let read = list_of(vec![null, missing, number, row("text")]);
    let seen: Vec<_> = read
        .tools
        .iter()
        .map(|tool| {
            (
                tool.title.as_str(),
                tool.description.as_deref(),
                tool.view_only,
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("Title of null", None, false),
            ("Title of missing", None, true),
            ("Title of number", None, true),
            ("Title of text", Some("Does a thing"), false),
        ]
    );
}

/// Names are counted before rows are left out: a twin that can't be read
/// still makes the readable one view-only.
#[test]
fn every_row_sharing_a_name_is_view_only_even_when_its_twin_was_left_out() {
    let mut malformed_twin = row("twin-left-out");
    malformed_twin["revision"] = json!("sha256:short");
    let read = list_of(vec![
        row("pair"),
        row("alone"),
        row("pair"),
        row("twin-left-out"),
        malformed_twin,
    ]);
    assert_eq!(read.skipped, 1);
    let seen: Vec<_> = read
        .tools
        .iter()
        .map(|tool| (tool.name.as_str(), tool.view_only))
        .collect();
    assert_eq!(
        seen,
        [
            ("pair", true),
            ("alone", false),
            ("pair", true),
            ("twin-left-out", true),
        ]
    );
}

#[test]
fn an_empty_list_has_no_tools_while_a_list_of_unreadable_rows_counts_them() {
    assert_eq!(
        list_of(vec![]),
        List {
            listing: Listing::Unreported,
            tools: vec![],
            skipped: 0
        }
    );
    assert_eq!(
        list_of(vec![json!({}), json!({ "name": "no title" })]),
        List {
            listing: Listing::Unreported,
            tools: vec![],
            skipped: 2
        }
    );
}

#[test]
fn the_first_listing_is_not_inferred_from_the_number_of_tools() {
    for (status, expected) in [
        ("pending", Listing::Pending),
        ("listed", Listing::Listed),
        ("failed", Listing::Failed),
    ] {
        let body = json!({"listing":status, "tools":[]});
        for reply in [body.clone(), json!({"result":body})] {
            assert_eq!(list_reply(ok(reply)).unwrap().listing, expected);
        }
    }
    for status in [Value::Null, json!(true), json!("later")] {
        assert_eq!(
            list_reply(ok(json!({"listing":status,"tools":[]}))),
            Err(Unread)
        );
    }
}

/// A local server whose program changed keeps the tools known from before
/// while they are read again, and when that failed.
#[test]
fn an_unfinished_list_keeps_the_tools_known_from_before() {
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/connections-local-mcp-v1.6/accept-change.json"
    ))
    .unwrap();
    let corrected = &recorded["corrected_after_tools_were_listed"];
    for (tools, listing, status) in [
        (&corrected["before"], Listing::Failed, Status::Held),
        (&corrected["while_reading"], Listing::Pending, Status::Held),
        (&corrected["after"], Listing::Listed, Status::Active),
        (
            &recorded["accepted_program_does_not_start"],
            Listing::Failed,
            Status::Held,
        ),
    ] {
        let list = list_reply(ok(tools["tools"].clone())).unwrap();
        assert_eq!(list.listing, listing);
        assert_eq!((list.tools.len(), list.skipped), (2, 0));
        assert!(list.tools.iter().all(|tool| tool.status == status));
    }
}

#[test]
fn a_server_that_does_not_list_tools_is_not_a_failed_or_empty_list() {
    let code = "tools_not_from_server";
    for reply in [
        Err(refusal(code, "x", json!({}))),
        ok(json!({"result":{"error":{"code":code,"message":"x"}}})),
    ] {
        assert_eq!(list_reply(reply), Err(ListError::NotFromServer));
    }
}

#[test]
fn an_answer_without_the_list_or_with_a_refusal_is_unread_not_empty() {
    for body in [
        json!({}),
        json!({ "tools": null }),
        json!({ "tools": {} }),
        json!({ "result": { "error": { "code": "unknown_connection", "message": "x" } } }),
    ] {
        assert_eq!(list_reply(ok(body.clone())), Err(Unread), "{body}");
    }
    assert_eq!(list_reply(Ok(b"not json".to_vec())), Err(Unread));
    assert_eq!(
        list_reply(Err(refusal("unknown_connection", "x", json!({})))),
        Err(Unread)
    );
    assert_eq!(
        list_reply(Err(crate::wire::route_dead_for_test())),
        Err(Unread)
    );
}

/// What approving the one tool `name` came to.
fn approve_one(name: &str, reply: Result<Vec<u8>, CallError>) -> Result<(), Refusal> {
    approve_reply([name], reply).map_err(|refused| refused.refusal)
}

#[test]
fn many_tools_go_in_one_request_in_the_order_given() {
    let tools = [("b", "sha256:2"), ("a", "sha256:1"), ("c", "sha256:3")];
    let body = sent(approve("conn", tools));
    assert_eq!(body["method"], "connections.tools.approve");
    assert_eq!(
        body["params"],
        json!({ "connection_id": "conn", "tools": [
            { "name": "b", "revision": "sha256:2" },
            { "name": "a", "revision": "sha256:1" },
            { "name": "c", "revision": "sha256:3" },
        ] })
    );
}

#[test]
fn an_approval_of_many_is_confirmed_only_by_naming_exactly_those_tools() {
    let read = |tools: Value| {
        approve_reply(
            ["a", "b"],
            ok(json!({ "outcome": "approved", "tools": tools })),
        )
    };
    assert_eq!(read(json!(["a", "b"])), Ok(()));
    assert_eq!(read(json!(["b", "a"])), Ok(()), "in any order");
    for tools in [
        json!(["a"]),
        json!(["a", "b", "c"]),
        json!(["a", "c"]),
        json!(["a", "a"]),
        json!(["a", "b", "b"]),
        json!(["a", "b", 5]),
        json!([]),
    ] {
        assert_eq!(
            read(tools.clone()),
            Err(Refusal::Unconfirmed.into()),
            "{tools}"
        );
    }
}

/// The recorded refusal of an approval whose tool changed while this
/// computer's check was open names that tool.
#[test]
fn a_refused_approval_names_the_tool_it_is_about_only_when_it_was_asked_for() {
    let recorded: Value = serde_json::from_slice(STALE).unwrap();
    let body = &recorded["reply"]["body"];
    let read = |names: [&'static str; 2]| {
        let frame = approve_reply(
            names,
            Err(refusal(
                body["code"].as_str().unwrap(),
                "x",
                body["detail"].clone(),
            )),
        );
        let bodied = approve_reply(names, ok(json!({ "error": body })));
        assert_eq!(frame, bodied);
        frame
    };
    assert_eq!(
        read(["search", "remove"]),
        Err(Refused {
            refusal: Refusal::RevisionChanged,
            tool: Some("remove".into()),
        })
    );
    // A name the request didn't hold names no row this app can mark.
    assert_eq!(
        read(["search", "add"]),
        Err(Refusal::RevisionChanged.into())
    );
}

#[test]
fn approval_is_confirmed_only_by_approved_naming_exactly_the_one_tool() {
    let read = |body: Value| approve_one("remove", ok(body));
    assert_eq!(
        read(json!({ "outcome": "approved", "tools": ["remove"] })),
        Ok(())
    );
    for body in [
        json!({ "outcome": "approved", "tools": ["search"] }),
        json!({ "outcome": "approved", "tools": ["remove", "search"] }),
        json!({ "outcome": "approved", "tools": [] }),
        json!({ "outcome": "approved", "tools": "remove" }),
        json!({ "outcome": "approved", "tool": "remove" }),
        json!({ "outcome": "approved" }),
        json!({ "outcome": "updated", "tool": "remove" }),
        json!({ "outcome": "approved_later", "tools": ["remove"] }),
        json!({ "outcome": null, "tools": ["remove"] }),
        json!({ "tools": ["remove"] }),
        json!([]),
    ] {
        assert_eq!(read(body.clone()), Err(Refusal::Unconfirmed), "{body}");
    }
    assert_eq!(
        read(json!({ "outcome": "declined" })),
        Err(Refusal::Declined)
    );
    assert_eq!(
        approve_one("remove", Ok(b"{not json".to_vec())),
        Err(Refusal::Unconfirmed)
    );
}

#[test]
fn a_set_is_confirmed_only_by_updated_naming_exactly_the_tool() {
    let read = |body: Value| set_reply("remove", ok(body));
    assert_eq!(
        read(json!({ "outcome": "updated", "tool": "remove" })),
        Ok(())
    );
    for body in [
        json!({ "outcome": "updated", "tool": "search" }),
        json!({ "outcome": "updated", "tool": "Remove" }),
        json!({ "outcome": "updated", "tools": ["remove"] }),
        json!({ "outcome": "updated" }),
        json!({ "outcome": "approved", "tools": ["remove"] }),
        json!({ "outcome": "unchanged", "tool": "remove" }),
        json!({ "tool": "remove" }),
    ] {
        assert_eq!(read(body.clone()), Err(Refusal::Unconfirmed), "{body}");
    }
    assert_eq!(
        read(json!({ "outcome": "declined" })),
        Err(Refusal::Declined)
    );
}

#[test]
fn every_named_refusal_reads_as_its_own_and_any_other_as_other() {
    let cases = [
        (
            "operator_confirmation_unavailable",
            Refusal::ConfirmationUnavailable,
        ),
        ("tool_revision_changed", Refusal::RevisionChanged),
        ("unknown_tool", Refusal::UnknownTool),
        ("tool_not_held", Refusal::NotHeld),
        ("tools_not_from_server", Refusal::NotFromServer),
        ("credential_returning_tool", Refusal::ReturnsCredentials),
        ("invalid_request", Refusal::InvalidRequest),
        ("caller_not_allowed", Refusal::Other),
        ("store_failure", Refusal::Other),
        ("", Refusal::Other),
    ];
    for (code, expected) in cases {
        let detail = json!({ "tool": "remove" });
        let body = json!({ "error": { "code": code, "message": "x", "detail": detail } });
        for (site, read) in [
            (
                "approve frame",
                approve_one("remove", Err(refusal(code, "x", detail.clone()))),
            ),
            ("approve body", approve_one("remove", ok(body.clone()))),
            (
                "set frame",
                set_reply("remove", Err(refusal(code, "x", detail.clone()))),
            ),
            (
                "set body",
                set_reply("remove", ok(json!({ "result": body }))),
            ),
        ] {
            assert_eq!(read, Err(expected), "{code} in the {site}");
        }
    }
}

#[test]
fn a_lost_answer_is_unconfirmed() {
    assert_eq!(
        approve_one("remove", Err(crate::wire::route_dead_for_test())),
        Err(Refusal::Unconfirmed)
    );
    assert_eq!(
        set_reply("remove", Err(crate::wire::route_dead_for_test())),
        Err(Refusal::Unconfirmed)
    );
}

/// However many rows are malformed, and whatever a refusal says, the log
/// gets a few short lines of counts and known codes, none of the server's or
/// Service Connections' words.
#[test]
fn the_log_is_bounded_and_holds_none_of_the_answers_words() {
    const MARK: &str = "QXSECRETWORDS";
    let mut rows = Vec::new();
    for index in 0..5_000 {
        let mut row = row(&format!("{MARK}-{index}"));
        row["description"] = json!(format!("{MARK} description"));
        row["title"] = json!(format!("{MARK} title"));
        let row = match index % 4 {
            0 => with(row, "revision", Some(json!(format!("sha256:{MARK}")))),
            1 => with(row, "title", Some(json!(" "))),
            2 => with(row, "status", Some(json!(MARK))),
            _ => with(row, "description", None),
        };
        rows.push(row);
    }
    let detail = json!({ "tool": MARK, "why": format!("{MARK} detail") });
    let message = format!("{MARK} message");
    let mut answers = Vec::new();
    let lines = crate::log::capture(|| {
        let read = list_of(rows);
        assert_eq!(read.skipped, 2_500);
        assert_eq!(read.tools.len(), 2_500);
        answers.push(format!(
            "{:?}",
            list_reply(Err(refusal(MARK, &message, detail.clone())))
        ));
        for code in [MARK, "tool_revision_changed"] {
            let body = json!({ "error": { "code": code, "message": message, "detail": detail } });
            answers.push(format!(
                "{:?}",
                approve_one(MARK, Err(refusal(code, &message, detail.clone())))
            ));
            answers.push(format!("{:?}", approve_one(MARK, ok(body.clone()))));
            answers.push(format!(
                "{:?}",
                set_reply(MARK, Err(refusal(code, &message, detail.clone())))
            ));
            answers.push(format!("{:?}", set_reply(MARK, ok(body))));
        }
        answers.push(format!(
            "{:?}",
            set_reply(MARK, ok(json!({ "outcome": MARK, "tool": MARK })))
        ));
        answers.push(format!(
            "{:?}",
            approve_one(
                "remove",
                ok(json!({ "outcome": "approved", "tools": [MARK] }))
            )
        ));
    });
    assert!(lines.len() <= answers.len() + 1, "{lines:#?}");
    for line in &lines {
        assert!(line.len() <= 300, "a long log line: {line}");
        assert!(
            !line.contains(MARK),
            "the log holds the answer's words: {line}"
        );
    }
    for answer in &answers {
        assert!(
            !answer.contains(MARK),
            "an error holds the answer's words: {answer}"
        );
    }
}
