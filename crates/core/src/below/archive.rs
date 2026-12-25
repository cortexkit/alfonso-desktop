//! Tests of `crate::wire::archive` that need a page: its words, rows or controls.

use crate::wire::Op;
use crate::wire::archive::file;
use crate::wire::archive::*;
use serde_json::Value;
use serde_json::json;

#[test]
fn archive_exact_requests_and_redacted_passwords() {
    use crate::panes::archive::PasswordEntry;

    let text = "only the ticket gets this";
    let entry = PasswordEntry::typed(text.into(), text.into());
    assert!(!format!("{entry:?}").contains(text));
    let password = entry.take_confirmed().unwrap();
    assert!(!format!("{password:#?}").contains(text));
    let ticket = Ticket::from("opaque ticket".to_owned());
    assert!(!format!("{ticket:?}").contains("opaque ticket"));
    for (op, params, expected) in [
        (
            Op::AgentArchive,
            archive_params("a", "k", None),
            json!({"agent_id":"a","request_key":"k"}),
        ),
        (
            Op::AgentRestore,
            restore_params("a", "f", "k", Some(&ticket)),
            json!({"agent_id":"a","archive_id":"f","request_key":"k","protection":{"ticket":"opaque ticket"}}),
        ),
        (
            Op::AgentArchiveStatus,
            cut_params("c"),
            json!({"cut_id":"c"}),
        ),
        (
            Op::AgentRestoreStatus,
            cut_params("c"),
            json!({"cut_id":"c"}),
        ),
        (
            Op::AgentArchiveWatch,
            cut_params("c"),
            json!({"cut_id":"c"}),
        ),
        (
            Op::AgentRestoreWatch,
            cut_params("c"),
            json!({"cut_id":"c"}),
        ),
        (
            Op::AgentArchiveCancel,
            cancel_params("c", "k"),
            json!({"cut_id":"c","request_key":"k"}),
        ),
        (
            Op::AgentRestoreCancel,
            cancel_params("c", "k"),
            json!({"cut_id":"c","request_key":"k"}),
        ),
        (
            Op::AgentArchiveTargets,
            targets_params("a"),
            json!({"agent_id":"a"}),
        ),
        (Op::ArchiveList, list_params(), json!({})),
        (
            Op::ArchiveRead,
            read_params("f", 1, 2).unwrap(),
            json!({"archiveId":"f","offset":1,"length":2}),
        ),
        (
            Op::ArchiveDelete,
            file_params("f"),
            json!({"archiveId":"f"}),
        ),
        (
            Op::ArchiveImportBegin,
            import_begin_params("k", 2),
            json!({"callerKey":"k","size":2}),
        ),
        (
            Op::ArchiveImportAppend,
            import_append_params("u", 1, b"ab").unwrap(),
            json!({"uploadId":"u","offset":1,"bytes":"6162"}),
        ),
        (
            Op::ArchiveImportStatus,
            import_status_params("u"),
            json!({"uploadId":"u"}),
        ),
        (
            Op::ArchiveImportCommit,
            import_commit_params("u", "digest"),
            json!({"uploadId":"u","sha256":"digest"}),
        ),
    ] {
        let (target, _, request) = crate::wire::request(op, &params);
        let expected_module = if op.name().starts_with("agent.") {
            "entorhinal"
        } else {
            "engram"
        };
        assert!(
            matches!(target, subc_protocol::RouteTarget::ManagementSurface { module_id } if module_id == expected_module)
        );
        assert!(!String::from_utf8_lossy(&request).contains(text));
        assert_eq!(
            serde_json::from_slice::<Value>(&request).unwrap(),
            json!({"method":op.name(),"params":expected})
        );
    }
    let archive: Value = serde_json::to_value(file::archive_ticket_params(&password)).unwrap();
    let restore: Value = serde_json::to_value(file::restore_ticket_params("f", &password)).unwrap();
    for (params, expected) in [
        (archive, json!({"purpose":"archive","password":text})),
        (
            restore,
            json!({"purpose":"restore","archiveId":"f","password":text}),
        ),
    ] {
        let (_target, _, request) = crate::wire::request(Op::ArchiveTicket, &params);
        assert_eq!(
            serde_json::from_slice::<Value>(&request).unwrap(),
            json!({"method":"archive.ticket","params":expected})
        );
    }
}
