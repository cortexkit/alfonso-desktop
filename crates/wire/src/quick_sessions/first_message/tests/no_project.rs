//! A first message whose session has no project, over recorded replies turned
//! into that shape by [`described`].

use super::*;
use crate::wire::quick_sessions::described;

/// The recorded chat session, opened without a project.
fn row() -> Value {
    let mut row = chat_row();
    described::without_project(&mut row);
    row
}

/// The personas read of a computer that needs a project for each session.
fn without_the_offer() -> Value {
    let mut reply = personae("read-default.json");
    let result = reply["result"].as_object_mut().unwrap();
    result.remove("without_project");
    reply
}

/// An editor with no project picked, on a computer whose personas read says
/// that it can do without one where `offered`.
fn setup(offered: bool) -> Setup {
    let mut s = Setup::chat();
    let reply = if offered {
        personae("read-default.json")
    } else {
        without_the_offer()
    };
    read(&mut s.sessions, &s.input.owner, &reply);
    s.input.picks.place = OpenPlace::OwnFolder;
    s.input.folders.clear();
    s.sessions.set_open_picks(s.id, s.input.picks.clone());
    s
}

#[test]
fn an_open_names_neither_key_and_its_receipt_confirms_it() {
    let mut s = setup(true);
    let (ticket, request) = s.send(OPEN_KEY);
    let params = request.params().as_object().unwrap();
    assert!(!params.contains_key("project_id"));
    assert!(!params.contains_key("folder"));
    assert!(s.open_reply(&ticket, &row()));
    assert!(matches!(
        s.sessions.open_state(s.id),
        Some(OpenState::Confirmed { row, .. })
            if row.project_id.is_none() && row.own_folder && row.folder == described::OWN_FOLDER
    ));
}

/// A folder the person picked goes out exactly as picked, and comes back by
/// its real path, which a link in it can change.
#[test]
fn an_open_in_a_picked_folder_names_it_and_no_project() {
    let mut s = setup(true);
    s.input.picks.place = OpenPlace::Folder("/Users/ada/Bread".into());
    s.sessions.set_open_picks(s.id, s.input.picks.clone());
    let (ticket, request) = s.send(OPEN_KEY);
    let params = request.params().as_object().unwrap();
    assert!(!params.contains_key("project_id"));
    assert_eq!(params["folder"], "/Users/ada/Bread");
    let mut row = chat_row();
    described::in_picked_folder(&mut row);
    assert!(s.open_reply(&ticket, &row));
    assert!(matches!(
        s.sessions.open_state(s.id),
        Some(OpenState::Confirmed { row, .. }) if row.folder == described::PICKED_FOLDER
    ));
    // One with a folder of its own isn't the session asked for.
    let mut s = setup(true);
    s.input.picks.place = OpenPlace::Folder("/Users/ada/Bread".into());
    s.sessions.set_open_picks(s.id, s.input.picks.clone());
    let (ticket, _) = s.send(OPEN_KEY);
    assert!(s.open_reply(&ticket, &self::row()));
    assert!(matches!(
        s.sessions.open_state(s.id),
        Some(OpenState::Conflict(_))
    ));
}

/// A session in a project is not the one asked for, whatever its key says.
#[test]
fn a_receipt_that_names_a_project_conflicts() {
    let mut s = setup(true);
    let (ticket, _) = s.send(OPEN_KEY);
    assert!(s.open_reply(&ticket, &chat_row()));
    assert!(matches!(
        s.sessions.open_state(s.id),
        Some(OpenState::Conflict(_))
    ));
    let mut s = Setup::chat();
    let (ticket, _) = s.send(OPEN_KEY);
    assert!(s.open_reply(&ticket, &row()));
    assert!(matches!(
        s.sessions.open_state(s.id),
        Some(OpenState::Conflict(_))
    ));
}

/// The computer's latest answer decides, also between the review and the
/// press, and it stands only as long as the link it came over.
#[test]
fn only_a_computer_that_offers_it_is_asked() {
    let s = setup(false);
    assert_eq!(
        s.sessions.can_open(s.id, s.input.snapshots()),
        Err(OpenBlock::ProjectNeeded)
    );
    let mut s = setup(true);
    let press = s.review();
    read(&mut s.sessions, &s.input.owner, &without_the_offer());
    assert_eq!(
        s.send_with(&press, OPEN_KEY).unwrap_err(),
        OpenBlock::ProjectNeeded
    );
    let mut s = setup(true);
    s.lose();
    s.sessions.connect(&s.input.owner, generation(2));
    assert_eq!(
        s.sessions.can_open(s.id, s.input.snapshots()),
        Err(OpenBlock::ProjectNeeded)
    );
}

/// After a lost answer nothing goes again: Check again looks for the session
/// among all of the computer's, since no filter names those without a project.
#[test]
fn check_again_reads_every_session_and_finds_it_by_its_key() {
    let mut s = setup(true);
    ambiguous(&mut s);
    s.sessions.check_again(s.id).unwrap();
    let watch = watch(&mut s.sessions);
    baseline(&mut s.sessions, &watch);
    let (ticket, request) = check_page(&mut s);
    assert_eq!(request.params(), &json!({"limit": LIMIT}));
    let mut other =
        recording("quick-sessions-v1.4", "open-code.json")["reply"]["result"]["session"].clone();
    other["title"] = json!("Another session");
    page(&mut s.sessions, &ticket, &[other, row()], None).unwrap();
    assert!(matches!(
        s.sessions.open_state(s.id),
        Some(OpenState::Confirmed { row, .. }) if row.id == "qs_chat"
    ));
}

/// The request whose folder didn't answer may go again as it was, under the
/// same key and message id. After the other refusals of a folder only a new
/// request goes, and never under the key that was refused.
#[test]
fn only_a_folder_that_did_not_answer_lets_the_same_request_go_again() {
    for (code, words) in described::FOLDER_REFUSALS {
        let mut s = setup(true);
        s.input.picks.place = OpenPlace::Folder("/Users/ada/Bread".into());
        s.sessions.set_open_picks(s.id, s.input.picks.clone());
        let (ticket, first) = s.send(OPEN_KEY);
        let refusal = CallError::Module(subc_protocol::ErrorBody::new(code, words));
        assert!(s.sessions.open_reply(&ticket, Err(&refusal)));
        let retry = s.sessions.review_open_retry(s.id, s.input.snapshots());
        if code != "folder_unavailable" {
            assert_eq!(retry.unwrap_err(), OpenBlock::NotRetryable, "{code}");
            let press = s.review();
            assert_eq!(s.send_with(&press, OPEN_KEY), Err(OpenBlock::KeyUsed));
            continue;
        }
        let (again, second) = s
            .sessions
            .press_open_retry(s.id, &retry.unwrap(), s.input.snapshots())
            .unwrap();
        assert_eq!(second, first);
        assert_ne!(again, ticket);
        // One press sends it once.
        assert_eq!(s.sessions.open_state(s.id), Some(&OpenState::Sending));
        assert!(s.sessions.open_reply(&again, Err(&refusal)));
        // Other words are another request.
        s.sessions.set_open_text(s.id, "Another".into());
        assert_eq!(
            s.sessions
                .review_open_retry(s.id, s.input.snapshots())
                .unwrap_err(),
            OpenBlock::NotRetryable
        );
    }
}
