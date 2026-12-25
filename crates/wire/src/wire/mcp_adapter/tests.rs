//! The adapter's list and watch, pinned by its own recordings, and by the
//! written stand-ins ([`stand_ins`]) for what those don't show.

use subc_protocol::{ErrorBody, RouteTarget};

use super::stand_ins::{choice, with_choices, with_status};
use super::*;

const LIST: &[u8] = fixture_bytes!("connectors-local-mcp-v1/list.json");
const NO_SANDBOX: &[u8] = fixture_bytes!("connectors-local-mcp-v1/list-windows.json");
const NO_SERVERS: &[u8] = fixture_bytes!("connectors-local-mcp-v1/list-no-servers.json");
const NOTICE: &[u8] = fixture_bytes!("connectors-local-mcp-v1/watch-notice.json");
const REFUSED_CALLER: &[u8] = fixture_bytes!("connectors-local-mcp-v1/caller-refused.json");

fn decoded(body: &[u8]) -> List {
    decode_list(body).expect("a list")
}

fn value(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

fn unavailable(reason: Option<&str>) -> Choice {
    Choice::Unavailable {
        reason: reason.map(str::to_owned),
    }
}

fn status(state: &str, reason: Option<&str>) -> Status {
    Status {
        state: state.into(),
        reason: reason.map(str::to_owned),
    }
}

/// Both reads go to the adapter's management surface, byte for byte as its
/// recorded requests, and never over a paired link.
#[test]
fn both_reads_are_sent_as_the_adapter_recorded_them() {
    for (sent, op, recorded) in [
        (
            list(),
            Op::McpAdapterList,
            fixture_bytes!("connectors-local-mcp-v1/list-request.json").as_slice(),
        ),
        (
            watch(),
            Op::McpAdapterWatch,
            fixture_bytes!("connectors-local-mcp-v1/watch-request.json").as_slice(),
        ),
    ] {
        let (target, _, body) = sent;
        assert_eq!(
            target,
            RouteTarget::ManagementSurface {
                module_id: "mcp-stdio-adapter".into()
            }
        );
        assert_eq!(body, recorded, "{op:?}");
        assert!(crate::wire::conn::paired_module(op).is_err());
        assert_eq!(crate::wire::method_of(&body), op.name());
    }
}

/// The recorded list, every member of its rows, bare and wrapped.
#[test]
fn the_recorded_list_reads_whole() {
    let list = decoded(LIST);
    assert_eq!(
        list.version,
        "6f79a88b59254edd62bc1b6a34ad844bb5ce24ac1250eae1efddde72e84a4f7b"
    );
    assert!(list.watch);
    let row = |slug: &str, status, access: &str, folders: &[&str], working: Option<&str>| Row {
        id: format!("mcp:{slug}"),
        kind: Some("mcp_server".into()),
        transport: Some("local".into()),
        category: Some("other".into()),
        name: Some(slug.into()),
        status,
        settings: Some(Place {
            module: "mcp-stdio-adapter".into(),
            path: format!("/servers/{slug}"),
        }),
        effective: access.into(),
        folders: folders.iter().map(|&folder| folder.into()).collect(),
        working_folder: working.map(str::to_owned),
        can: None,
        credentials: Vec::new(),
    };
    let expected = [
        Row {
            can: Some(Can {
                reads: Some(2),
                writes: Some(1),
                highest_risk: Some("destructive".into()),
            }),
            credentials: vec!["apikey:issue-tracker".into()],
            ..row("issue-tracker", status("running", None), "full", &[], None)
        },
        row(
            "notes",
            status("ready", None),
            "folders_internet",
            &["/Users/sam/Projects/notes", "/Users/sam/Projects/journal"],
            Some("/Users/sam/Projects/notes"),
        ),
        row("old-calendar", status("disabled", None), "full", &[], None),
        row(
            "scratchpad",
            status("refused", Some("cwd_outside_folders")),
            "folders_offline",
            &[],
            Some("/Users/sam/Projects/scratch"),
        ),
    ];
    assert_eq!(list.rows().cloned().collect::<Vec<_>>(), expected);
    let choices = list.choices.as_ref().unwrap();
    for access in Access::ALL {
        assert_eq!(*choices.of(access), Choice::Available, "{access:?}");
    }

    let wrapped = serde_json::to_vec(&json!({ "result": value(LIST) })).unwrap();
    assert_eq!(decoded(&wrapped), list);
}

/// A refused server's saved sandbox is what the person chose, and limits
/// nothing: the server doesn't run.
#[test]
fn a_refused_servers_sandbox_is_never_in_force() {
    let list = decoded(LIST);
    let refused = list.server("scratchpad").unwrap();
    assert_eq!(refused.status.state, "refused");
    assert_eq!(refused.access(), Some(Access::FoldersOffline));
    assert_eq!(refused.in_force(), None);
    for (server, access) in [
        ("notes", Access::FoldersInternet),
        ("issue-tracker", Access::Full),
        ("old-calendar", Access::Full),
    ] {
        let row = list.server(server).unwrap();
        assert_eq!(row.access(), Some(access));
        assert_eq!(row.in_force(), Some(access));
    }
}

/// A computer that offers no sandbox says so for both limited ones, and
/// refuses a server that asks for one.
#[test]
fn a_computer_without_a_sandbox_reads_as_offering_none() {
    let list = decoded(NO_SANDBOX);
    let ready = list.server("issue-tracker").unwrap();
    assert_eq!(ready.status, status("ready", None));
    let refused = list.server("notes").unwrap();
    assert_eq!(
        refused.status,
        status("refused", Some("access_unavailable"))
    );
    assert_eq!(refused.folders, ["C:\\Users\\sam\\Projects\\notes"]);
    // The sandbox it was saved with, which protects nothing there.
    assert_eq!(refused.access(), Some(Access::FoldersInternet));
    assert_eq!(refused.in_force(), None);
    let choices = list.choices.unwrap();
    assert_eq!(*choices.of(Access::Full), Choice::Available);
    for access in [Access::FoldersInternet, Access::FoldersOffline] {
        assert_eq!(
            *choices.of(access),
            unavailable(Some("windows_runs_as_you"))
        );
    }
}

#[test]
fn a_list_with_no_servers_still_says_which_sandboxes_there_are() {
    let list = decoded(NO_SERVERS);
    assert_eq!(list.rows().count(), 0);
    assert_eq!(list.server("notes"), Err(NoRow::Missing));
    let choices = list.choices.unwrap();
    assert_eq!(*choices.of(Access::Full), Choice::Available);
    for access in [Access::FoldersInternet, Access::FoldersOffline] {
        assert_eq!(*choices.of(access), unavailable(Some("bubblewrap_missing")));
    }
}

/// States, reasons and sandboxes the app doesn't know keep their rows.
#[test]
fn every_code_is_an_open_string() {
    for (state, reason) in [
        ("starting", None),
        ("failed", Some("launcher_missing")),
        ("failed", Some("sandbox_failed")),
        ("failed", Some("exec")),
        ("failed", Some("initialize_timeout")),
        ("failed", Some("credential_resolution")),
        ("failed", Some("early_exit")),
        ("failed", None),
        ("a state from later", Some("a reason from later")),
    ] {
        let list = decoded(&with_status(state, reason));
        let row = list.server("notes").unwrap();
        assert_eq!(row.status, status(state, reason));
        assert_eq!(row.access(), Some(Access::FoldersInternet));
    }
    let mut list = value(LIST);
    list["rows"][1]["access"]["effective"] = json!("a sandbox from later");
    list["rows"][1]["kind"] = json!(7);
    list["rows"][0]["can"] = json!({ "reads": "many" });
    let list = decoded(&serde_json::to_vec(&list).unwrap());
    let row = list.server("notes").unwrap();
    assert_eq!((row.access(), &row.kind), (None, &None));
    assert_eq!(
        list.server("issue-tracker").unwrap().can,
        Some(Can {
            reads: None,
            writes: None,
            highest_risk: None
        }),
        "a count that isn't given is never 0"
    );
}

/// A choice says whether it is available, and only an unavailable one a
/// reason, which may be missing or new. A sandbox the app doesn't know is
/// passed over.
#[test]
fn choices_read_with_any_reason() {
    for reason in [
        Some("launcher_missing"),
        Some("user_namespaces_blocked"),
        Some("landlock_unavailable"),
        Some("network_off_unenforceable"),
        Some("a reason from later"),
        None,
    ] {
        let body = with_choices(Some(json!([
            choice("full", None),
            choice("a sandbox from later", None),
            choice("folders_offline", Some(reason)),
            choice("folders_internet", None),
        ])));
        let choices = decoded(&body).choices.unwrap();
        assert_eq!(*choices.of(Access::Full), Choice::Available);
        assert_eq!(*choices.of(Access::FoldersInternet), Choice::Available);
        assert_eq!(*choices.of(Access::FoldersOffline), unavailable(reason));
    }
}

/// Choices that are missing, malformed, incomplete or repeated are no
/// choices, and leave the rows readable. The log says which it was.
#[test]
fn unreadable_choices_are_none_and_never_full_access() {
    let (internet, offline, full) = (
        choice("folders_internet", None),
        choice("folders_offline", None),
        choice("full", None),
    );
    for (choices, why) in [
        (None, "missing"),
        (Some(Value::Null), "missing"),
        (Some(json!({ "full": true })), "unreadable"),
        (Some(json!(["full"])), "unreadable"),
        (
            Some(json!([internet, offline, ["full", true]])),
            "unreadable",
        ),
        (
            Some(json!([internet, offline, { "access": "full" }])),
            "unreadable",
        ),
        (
            Some(json!([internet, offline, { "access": "full", "available": "yes" }])),
            "unreadable",
        ),
        (
            Some(json!([internet, offline, { "available": true }])),
            "unreadable",
        ),
        (
            Some(json!([internet, offline,
                { "access": "full", "available": false, "reason": 3 }])),
            "unreadable",
        ),
        (Some(json!([])), "incomplete"),
        (Some(json!([full])), "incomplete"),
        (Some(json!([internet, full])), "incomplete"),
        (Some(json!([internet, offline, full, full])), "repeated"),
        (
            Some(json!([internet, offline, full, choice("full", Some(None))])),
            "repeated",
        ),
    ] {
        let body = with_choices(choices.clone());
        let mut read = None;
        let log = crate::log::capture(|| read = Some(decoded(&body)));
        let read = read.unwrap();
        assert_eq!(read.choices, None, "{choices:?}");
        assert_eq!(read.rows().count(), 4);
        assert_eq!(log.len(), 1, "{log:?}");
        assert!(
            log[0].ends_with(&format!(
                "mcp-stdio-adapter connectors.list: access_choices {why}\n"
            )),
            "{log:?}"
        );
    }
}

/// A server is shown only from its one readable row, and the log counts the
/// others without naming them.
#[test]
fn a_missing_repeated_or_unreadable_row_shows_nothing() {
    let mut list = value(LIST);
    let mut twin = list["rows"][2].clone();
    twin["status"]["state"] = json!("running");
    list["rows"].as_array_mut().unwrap().push(twin);
    list["rows"][1]["access"]["folders"] = json!("/Users/sam/Projects/notes");
    list["rows"][3].as_object_mut().unwrap().remove("status");
    let body = serde_json::to_vec(&list).unwrap();
    let log = crate::log::capture(|| {
        let list = decoded(&body);
        assert_eq!(list.server("old-calendar"), Err(NoRow::Repeated));
        assert_eq!(list.server("notes"), Err(NoRow::Unreadable));
        assert_eq!(list.server("scratchpad"), Err(NoRow::Unreadable));
        assert_eq!(list.server("note"), Err(NoRow::Missing));
        assert_eq!(list.server("mcp:notes"), Err(NoRow::Missing));
        assert!(list.server("issue-tracker").is_ok());
        assert_eq!(list.rows().count(), 3);
    });
    assert_eq!(log.len(), 1, "{log:?}");
    assert!(log[0].ends_with("mcp-stdio-adapter connectors.list: 2 unreadable rows\n"));

    // A readable row beside an unreadable one of the same server can't be
    // told to be the right one.
    let mut list = value(LIST);
    list["rows"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "id": "mcp:notes" }));
    let list = decoded(&serde_json::to_vec(&list).unwrap());
    assert_eq!(list.server("notes"), Err(NoRow::Repeated));
}

#[test]
fn a_failed_read_says_how_and_logs_nothing_the_adapter_wrote() {
    let refused: ErrorBody = serde_json::from_slice(REFUSED_CALLER).unwrap();
    assert_eq!(refused.code, "not admitted");
    let in_body = |code: &str| {
        let error = json!({ "error": { "code": code, "message": "SECRET-MARKER" } });
        Ok(serde_json::to_vec(&error).unwrap())
    };
    for (reply, failure) in [
        (Err(CallError::Module(refused)), Failure::Refused),
        (
            Err(CallError::Module(ErrorBody::new(
                "SECRET-MARKER",
                "SECRET-MARKER",
            ))),
            Failure::Refused,
        ),
        (
            Err(CallError::Module(ErrorBody::new(
                "unknown_method",
                "SECRET-MARKER",
            ))),
            Failure::NotOffered,
        ),
        (in_body("SECRET-MARKER"), Failure::Refused),
        (in_body("unknown_op"), Failure::NotOffered),
        (
            Err(CallError::OutcomeUnknown("SECRET-MARKER".into())),
            Failure::NoAnswer,
        ),
        (Ok(REFUSED_CALLER.to_vec()), Failure::Unreadable),
        (Ok(b"SECRET-MARKER".to_vec()), Failure::Unreadable),
        (Ok(br#"{"version":"1"}"#.to_vec()), Failure::Unreadable),
        (Ok(br#"{"rows":[]}"#.to_vec()), Failure::Unreadable),
    ] {
        let mut read = None;
        let log = crate::log::capture(|| read = Some(list_reply(reply)));
        assert_eq!(read, Some(Err(failure)));
        assert_eq!(log.len(), 1, "{log:?}");
        assert!(!log[0].contains("SECRET-MARKER"), "{log:?}");
    }
}

#[test]
fn a_watch_notice_reads_and_anything_else_is_no_change() {
    let change = Change {
        epoch: "cccccccccccccccccccccccccccccccc".into(),
        seq: 1,
        version: decoded(LIST).version,
    };
    assert_eq!(decode_change(NOTICE), Some(change.clone()));
    let wrapped = serde_json::to_vec(&json!({ "result": value(NOTICE) })).unwrap();
    assert_eq!(decode_change(&wrapped), Some(change));
    for (member, other) in [
        ("kind", json!("a kind from later")),
        ("epoch", json!(1)),
        ("seq", json!("1")),
        ("version", Value::Null),
    ] {
        let mut notice = value(NOTICE);
        notice[member] = other;
        let body = serde_json::to_vec(&notice).unwrap();
        assert_eq!(decode_change(&body), None, "{member}");
    }
    assert_eq!(decode_change(b"not json"), None);
}
