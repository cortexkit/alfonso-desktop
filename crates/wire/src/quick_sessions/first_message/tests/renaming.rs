use super::*;
use crate::wire::quick_chat::QuickChatKey;

fn listed() -> (Setup, Value, RowKey, QuickChatKey) {
    let mut setup = Setup::chat();
    let row = chat_row();
    let key = row_key(&row);
    let (_, _, ticket) = start_rail(&mut setup, None);
    page(
        &mut setup.sessions,
        &ticket,
        std::slice::from_ref(&row),
        None,
    )
    .unwrap();
    let chat = QuickChatKey::of_row(setup.sessions.row(&key).unwrap());
    (setup, row, key, chat)
}

// The loss test changes the returned title to simulate someone else's rename.
fn named(mut row: Value, title: &str) -> Value {
    row["title"] = title.into();
    row["title_by"] = "person".into();
    row["auto_title"] = "just say ack".into();
    row
}

#[test]
fn rename_receipt_and_reset_set_only_the_returned_name() {
    let records = recording("quick-session-rename-v1", "rename.json");
    let mut setup = Setup::chat();
    let row = &records["reset"]["reply"]["result"]["session"];
    let key = row_key(row);
    let (_, _, read) = start_rail(&mut setup, None);
    page(&mut setup.sessions, &read, std::slice::from_ref(row), None).unwrap();
    let session = &mut setup.sessions;
    let chat = QuickChatKey::of_row(session.row(&key).unwrap());
    for sample in ["renamed", "reset"] {
        let frame = &records[sample];
        let params = &frame["request"]["params"];
        let title = params["title"].as_str().map(str::trim);
        let request_key = as_str(&params["request_key"]);
        let (ticket, request) = session
            .press_rename(&key, &chat, title.map(str::to_owned), request_key.into())
            .unwrap();
        assert_eq!(request.op(), Op::CoreSessionRename);
        assert_eq!(
            request.params(),
            &json!({"id": params["id"], "title": title, "request_key": request_key})
        );
        assert!(session.rename_reply(&ticket, Ok(&body(&frame["reply"]))));
        assert_eq!(
            session.row(&key).unwrap().title.as_deref(),
            frame["reply"]["result"]["session"]["title"].as_str()
        );
        assert_eq!(
            session.row(&key).unwrap().auto_title.as_deref(),
            frame["reply"]["result"]["session"]["auto_title"].as_str()
        );
        assert!(session.rename_change(&key).is_none());
    }
}

#[test]
fn a_lost_rename_reads_the_row_and_requires_a_new_press_to_use_its_key() {
    let (mut setup, row, key, chat) = listed();
    let session = &mut setup.sessions;
    let title = Some("Holiday plans".to_owned());
    let (ticket, request) = session
        .press_rename(&key, &chat, title.clone(), "first".into())
        .unwrap();
    assert!(session.rename_reply(&ticket, Err(&uncertain())));
    assert_eq!(
        session.rename_change(&key).unwrap().state,
        RenameState::Reading
    );
    assert!(
        session
            .press_rename(&key, &chat, title.clone(), "too soon".into())
            .is_none()
    );
    let (again, _) = take(session, ListPurpose::Rail);
    page(session, &again, std::slice::from_ref(&row), None).unwrap();
    assert_eq!(
        session.rename_change(&key).unwrap().state,
        RenameState::Failed(RenameFailure::NotSaved)
    );
    let (retry, again) = session
        .press_rename(&key, &chat, title.clone(), "unused".into())
        .unwrap();
    assert_eq!(again.params(), request.params());
    let current = json!({"result": {"session": named(row, "A different name")}});
    assert!(session.rename_reply(&retry, Ok(current.to_string().as_bytes())));
    assert_eq!(
        session.row(&key).unwrap().title.as_deref(),
        Some("A different name")
    );
    let (_, another) = session
        .press_rename(&key, &chat, title, "new press".into())
        .unwrap();
    assert_eq!(another.params()["request_key"], "new press");
}
