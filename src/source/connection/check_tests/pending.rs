use super::*;

fn quiet_modules(describe: Reply, launch: Reply) -> Script {
    let mut script = Script::new(describe, launch);
    script.module_reply = |_| Some(Reply::Never);
    script
}

#[test]
fn a_long_check_waits_for_approval_then_opens_with_its_waiting_messages() {
    let daemon = Daemon::start(quiet_modules(unfinished(), Reply::Never));
    let (live, _, _) = live(daemon.file(), ELSEWHERE, DEFAULT_CALL_TIMEOUT);
    let mut rt = window(live);
    frames_until(&mut rt, "the check is still unfinished", |s| {
        *s.data.copy_still_checking
    });
    assert!(daemon.held().requests(DESCRIBE).len() > LOOKED_AT_MOST);
    assert!(rt.state.live.as_ref().unwrap().consumer.asking());
    assert!(rt.state.data.link.is_connected());
    for _ in 0..4 {
        pass(&mut rt, 6.);
    }
    assert!(daemon.held().requests(CHAT_SEND).is_empty());
    assert!(daemon.held().requests(ROOM_POST).is_empty());

    {
        let mut held = daemon.held();
        held.script.describe = recognised();
        held.script.module_reply = |_| None;
    }
    frames_until(&mut rt, "recognition restores the workspace", |s| {
        s.data.recognised && !crate::module_health::takes_window(s)
    });
    frames_until(&mut rt, "both waiting messages are taken", |s| {
        s.data
            .outbox
            .get("message-1")
            .is_some_and(|sent| sent.state == outbox::SendState::Taken)
            && s.data.room_writes.saved_posts().is_empty()
    });
    for _ in 0..4 {
        pass(&mut rt, 6.);
    }
    let held = daemon.held();
    assert_eq!(held.connections.len(), 1);
    let chats = held.requests(CHAT_SEND);
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0]["params"]["clientMessageId"], "message-1");
    let posts = held.requests(ROOM_POST);
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0]["params"]["sendId"], "post-1");
}

#[test]
fn the_installed_copy_page_takes_over_when_the_check_refuses_this_one() {
    let daemon = Daemon::start(quiet_modules(unfinished(), launch("ready_release")));
    let mut tries = Tries::start(daemon.file(), ELSEWHERE, DEFAULT_CALL_TIMEOUT);
    tries.wait_for("still checking", |data| *data.copy_still_checking);
    daemon.held().script.describe = neither();
    tries.wait_for("the existing page for the installed copy", |data| {
        *data.link == Link::Recovery(Recovery::Installed)
    });
    assert!(!*tries.data.copy_still_checking);
    assert!(tries.live.document_consumer().is_none());
    assert!(daemon.held().requests(CHAT_SEND).is_empty());
    assert!(daemon.held().requests(ROOM_POST).is_empty());
}

#[test]
fn a_finished_check_without_a_refusal_also_restores_the_workspace() {
    let daemon = Daemon::start(quiet_modules(unfinished(), Reply::Never));
    let mut tries = Tries::start(daemon.file(), ELSEWHERE, DEFAULT_CALL_TIMEOUT);
    tries.wait_for("still checking", |data| *data.copy_still_checking);
    daemon.held().script.describe = unsupported();
    tries.wait_for("the checking page goes by itself", |data| {
        !*data.copy_still_checking
    });
    assert!(!tries.live.consumer.asking());
    assert!(tries.data.link.is_connected());
    assert!(!tries.data.recognised);
}

#[test]
fn a_module_refusal_takes_over_when_the_check_cannot_open_the_installed_copy() {
    let mut script = quiet_modules(unfinished(), launch("index_missing"));
    script.refuse_route =
        |_| Some(json!({"code": "operator_carrier_required", "message": "Copy not recognised."}));
    let daemon = Daemon::start(script);
    let mut tries = Tries::start(daemon.file(), ELSEWHERE, DEFAULT_CALL_TIMEOUT);
    tries.wait_for("still checking", |data| *data.copy_still_checking);
    daemon.held().script.describe = neither();
    tries.wait_for("the existing refusal page", |data| {
        data.copy_refused.is_some()
    });
    assert!(!*tries.data.copy_still_checking);
    assert!(tries.live.consumer.asking());
    assert_eq!(
        tries
            .data
            .copy_refused
            .as_ref()
            .unwrap()
            .notice(false)
            .command,
        Some("ck app open alfonso")
    );
}

#[test]
fn an_unfinished_check_does_not_show_the_page_when_a_module_answers() {
    let daemon = Daemon::start(Script::new(unfinished(), Reply::Never));
    let mut tries = Tries::start(daemon.file(), ELSEWHERE, DEFAULT_CALL_TIMEOUT);
    let before = Shown::version(&tries.data.copy_still_checking);
    tries.wait_for("another check after the first background look", |data| {
        assert!(!*data.copy_still_checking);
        daemon.held().requests(DESCRIBE).len() >= LOOKED_AT_MOST + 2
    });
    assert_eq!(Shown::version(&tries.data.copy_still_checking), before);
    assert!(!tries.live.consumer.asking());
    assert!(tries.data.link.is_connected());
}

#[test]
fn a_copy_recognised_before_the_drop_never_gets_the_checking_page() {
    let daemon = Daemon::start(quiet_modules(recognised(), Reply::Never));
    let mut tries = Tries::start(daemon.file(), ELSEWHERE, DEFAULT_CALL_TIMEOUT);
    tries.wait_for("the first catalog after recognition", |data| {
        data.recognised && data.sign_ins_transport_epoch == Some(1)
    });
    let before = Shown::version(&tries.data.copy_still_checking);
    daemon.held().script.describe = unfinished();
    daemon.end_connections();
    tries.wait_for("the second background look since the return", |data| {
        assert!(!*data.copy_still_checking);
        daemon.held().requests(DESCRIBE).len() >= 1 + LOOKED_AT_MOST + 2
    });
    assert_eq!(Shown::version(&tries.data.copy_still_checking), before);
    assert!(tries.data.recognised);
    assert!(tries.data.link.is_connected());
}
