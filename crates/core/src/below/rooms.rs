//! Tests of `crate::wire::rooms` that need a page: its words, rows or controls.

use crate::wire::Op;
use crate::wire::rooms::*;
use serde_json::Value;
use subc_client_rs::CallError;

#[cfg(test)]
fn empty_feed(room: &str, served: u64) -> RoomFeed {
    RoomFeed::showing(
        room,
        Some(RoomRead {
            events: Vec::new(),
            members: Vec::new(),
            can_post: true,
            served,
        }),
    )
}

#[cfg(test)]
fn room_module_refusal(code: &str, detail: Option<Value>) -> CallError {
    let mut error = subc_protocol::ErrorBody::new(
        code,
        "WRONG-NAME is a test probe, so it can share a room only with members of its own test workspace.",
    );
    error.detail = detail;
    CallError::Module(error)
}

#[test]
fn probe_room_mix_post_is_kept_as_not_sent_and_never_retried() {
    let mut writes = RoomWrites::default();
    let mut feed = empty_feed("rm_one", 0);
    let params = post_params("rm_one", "Draft words", "post-1", 1, false);
    let id = writes.begin_send(&mut feed, Op::CoreRoomPost, params.clone());
    let error = room_module_refusal(
        "forbidden",
        Some(serde_json::json!({"reason": "probe_room_mix", "probe": "Trial B"})),
    );
    let result = post_outcome(Op::CoreRoomPost, Err(error));
    writes.apply_post_reply(&mut feed, "rm_one", &id, result);

    let pending = &writes.pending("rm_one")[0];
    let status = crate::panes::room::posting::sending_status(&pending.state);
    assert_eq!(
        status.line,
        "Not sent: Trial B is a test Fonso. It can only share rooms with members of its test workspace."
    );
    assert!(!status.retry);
    let saved = &writes.saved_posts()["rm_one"][0];
    assert_eq!(saved.params, params);
    assert_eq!(saved.state, SavedState::Refused);
    assert!(writes.retry("rm_one", &id).is_none());
    for now in [0., 3600.] {
        let retries = writes.due_retries(now);
        assert!(retries.due.is_empty());
        assert_eq!(retries.next, None);
    }
}
