use super::*;

const NEW: &str = "example-model-2";

fn fast(model: &str) -> Selection {
    Selection {
        variant: Some("high".into()),
        service_tier: Some("fast".into()),
        ..Selection::plain("example", model)
    }
}

/// The recorded row with `model`.
fn with_model(model: &Selection) -> Value {
    let mut row = chat_row();
    row["model"] = serde_json::to_value(model).unwrap();
    row
}

fn answer(row: &Value, changed: bool) -> Vec<u8> {
    body(&crate::wire::quick_sessions::described::model_changed(
        row, changed,
    ))
}

/// The recorded row listed, with its watch.
fn listed() -> (Setup, WatchId, RowKey) {
    let mut s = Setup::chat();
    let (_, watch, ticket) = start_rail(&mut s, None);
    page(&mut s.sessions, &ticket, &[chat_row()], None).unwrap();
    (s, watch, row_key(&chat_row()))
}

fn state(s: &Setup, row: &RowKey) -> Option<ModelState> {
    s.sessions.model_change(row).map(|(_, state)| state.clone())
}

fn model_of(s: &Setup, row: &RowKey) -> Selection {
    s.sessions.row(row).unwrap().model.clone()
}

/// The watch says that the row `id` changed, which asks for the rows again.
fn says_changed(sessions: &mut Sessions, watch: &WatchId, id: &str) {
    sessions.watch_notice(watch, &body(&json!({"version": 1, "changed": [id]})));
}

fn next_page(s: &mut Sessions) -> PageTicket {
    let demand = s.list_demand().next().expect("a page to read");
    s.take_list(&demand).unwrap().0
}

#[test]
fn an_answer_gives_the_row_its_new_model_at_once() {
    for changed in [true, false] {
        let (mut s, _, row) = listed();
        let to = fast(NEW);
        let (ticket, request) = s.sessions.press_model(&row, &to).unwrap();
        assert_eq!(request.op(), Op::CoreSessionSetModel);
        assert_eq!(
            request.params(),
            &json!({"id": "qs_chat", "model": {
                "provider": "example", "model": NEW, "variant": "high", "service_tier": "fast",
            }})
        );
        assert_eq!(state(&s, &row), Some(ModelState::Sending));
        assert_eq!(
            s.sessions.press_model(&row, &to),
            Err(ModelBlock::Pending),
            "one change at a time"
        );
        assert!(
            s.sessions
                .model_reply(&ticket, Ok(&answer(&with_model(&to), changed)))
        );
        assert_eq!(state(&s, &row), Some(ModelState::Changed));
        assert_eq!(model_of(&s, &row), to);
        assert_eq!(s.sessions.list_demand().count(), 0, "a needless read");
        assert!(
            !s.sessions.model_reply(&ticket, Err(&refused())),
            "a second answer counted"
        );
    }
}

/// A page can be read on the computer before the change and arrive after the
/// answer to it. The old model must not come back with it.
#[test]
fn a_page_asked_for_before_the_answer_brings_no_old_model_back() {
    let (mut s, watch, row) = listed();
    says_changed(&mut s.sessions, &watch, "qs_chat");
    let early = next_page(&mut s.sessions);
    let to = fast(NEW);
    let (ticket, _) = s.sessions.press_model(&row, &to).unwrap();
    s.sessions
        .model_reply(&ticket, Ok(&answer(&with_model(&to), true)));
    page(&mut s.sessions, &early, &[chat_row()], None).unwrap();
    assert_eq!(model_of(&s, &row), to);
}

#[test]
fn a_refusal_and_a_request_that_never_left_keep_the_old_model() {
    for (error, ended) in [
        (
            refused(),
            ModelState::Refused(Some("ignored provider prose".into())),
        ),
        (not_sent(), ModelState::NotSent),
    ] {
        let (mut s, _, row) = listed();
        let old = model_of(&s, &row);
        let (ticket, _) = s.sessions.press_model(&row, &fast(NEW)).unwrap();
        assert!(s.sessions.model_reply(&ticket, Err(&error)));
        assert_eq!(state(&s, &row), Some(ended));
        assert_eq!(model_of(&s, &row), old);
        assert_eq!(s.sessions.list_demand().count(), 0);
        s.sessions
            .press_model(&row, &fast(NEW))
            .expect("a new press may try again");
    }
}

/// No clear answer, a store that couldn't say, and an answer for another
/// session each have the row read once more, and its model decides.
#[test]
fn an_unclear_answer_reads_the_row_once_and_sends_nothing_again() {
    let store = CallError::Module(subc_protocol::ErrorBody::new(
        "session_store_unavailable",
        "The sessions couldn't be saved.",
    ));
    let mut other = with_model(&fast(NEW));
    other["id"] = json!("qs_other");
    let other = answer(&other, true);
    let lost = uncertain();
    let answers: [Result<&[u8], &CallError>; 4] =
        [Err(&lost), Err(&store), Ok(&other), Ok(b"{}".as_slice())];
    for reply in answers {
        for changed in [true, false] {
            let (mut s, _, row) = listed();
            let to = fast(NEW);
            let (ticket, _) = s.sessions.press_model(&row, &to).unwrap();
            assert!(s.sessions.model_reply(&ticket, reply));
            assert_eq!(state(&s, &row), Some(ModelState::Reading));
            let reading = next_page(&mut s.sessions);
            assert_eq!(s.sessions.list_demand().count(), 0, "one read");
            let now = if changed { with_model(&to) } else { chat_row() };
            page(&mut s.sessions, &reading, &[now], None).unwrap();
            assert_eq!(
                state(&s, &row),
                Some(if changed {
                    ModelState::Changed
                } else {
                    ModelState::StillOld
                })
            );
            assert_eq!(s.sessions.list_demand().count(), 0);
        }
    }
}

/// The computer asks its runner on after it couldn't confirm a change. Its
/// sentence stands until the row comes with the new model, however often the
/// row is read with the old one before. Nothing is asked for or sent again by
/// the app itself.
#[test]
fn an_unconfirmed_change_ends_when_the_row_has_the_model() {
    const SAID: &str = "It isn't known yet whether the change arrived.";
    let unconfirmed = CallError::Module(subc_protocol::ErrorBody::new("change_unconfirmed", SAID));
    let stands = Some(ModelState::Unconfirmed(Some(SAID.into())));
    let (mut s, watch, row) = listed();
    says_changed(&mut s.sessions, &watch, "qs_chat");
    let early = next_page(&mut s.sessions);
    let (old, to) = (model_of(&s, &row), fast(NEW));
    let (ticket, _) = s.sessions.press_model(&row, &to).unwrap();
    assert!(s.sessions.model_reply(&ticket, Err(&unconfirmed)));
    assert_eq!(state(&s, &row), stands);
    page(&mut s.sessions, &early, &[chat_row()], None).unwrap();
    assert_eq!(s.sessions.list_demand().count(), 0, "a read by itself");
    for (now, ended) in [
        (chat_row(), stands),
        (with_model(&to), Some(ModelState::Changed)),
    ] {
        assert_eq!(model_of(&s, &row), old);
        says_changed(&mut s.sessions, &watch, "qs_chat");
        let reading = next_page(&mut s.sessions);
        page(&mut s.sessions, &reading, &[now], None).unwrap();
        assert_eq!(state(&s, &row), ended);
    }
    assert_eq!(model_of(&s, &row), to);

    let (mut s, _, row) = listed();
    let (ticket, _) = s.sessions.press_model(&row, &to).unwrap();
    s.sessions.model_reply(&ticket, Err(&unconfirmed));
    s.sessions
        .press_model(&row, &to)
        .expect("the person may press again");
}

#[test]
fn a_page_already_on_its_way_doesnt_settle_an_unclear_answer() {
    let (mut s, watch, row) = listed();
    says_changed(&mut s.sessions, &watch, "qs_chat");
    let early = next_page(&mut s.sessions);
    let to = fast(NEW);
    let (ticket, _) = s.sessions.press_model(&row, &to).unwrap();
    s.sessions.model_reply(&ticket, Err(&uncertain()));
    page(&mut s.sessions, &early, &[chat_row()], None).unwrap();
    assert_eq!(state(&s, &row), Some(ModelState::Reading));
    let late = next_page(&mut s.sessions);
    page(&mut s.sessions, &late, &[with_model(&to)], None).unwrap();
    assert_eq!(state(&s, &row), Some(ModelState::Changed));
}

/// The read can fail, or its watch, its link or its last reader go. Each ends
/// the change as unread, so another press is possible.
#[test]
fn a_row_that_cant_be_read_again_ends_the_change() {
    for end in ["read", "watch", "link", "reader"] {
        let mut s = Setup::chat();
        let (reader, watch, listing) = start_rail(&mut s, None);
        page(&mut s.sessions, &listing, &[chat_row()], None).unwrap();
        let row = row_key(&chat_row());
        let (ticket, _) = s.sessions.press_model(&row, &fast(NEW)).unwrap();
        s.sessions.model_reply(&ticket, Err(&uncertain()));
        let reading = next_page(&mut s.sessions);
        match end {
            "read" => {
                s.sessions.list_reply(&reading, Err(&refused()));
            }
            "watch" => s.sessions.watch_ended(&watch),
            "link" => s.lose(),
            _ => s.sessions.release(reader),
        }
        assert_eq!(state(&s, &row), Some(ModelState::Unread), "{end}");
    }
    // The link can go before any answer, whose own error then tells nothing.
    let (mut s, _, row) = listed();
    let (ticket, _) = s.sessions.press_model(&row, &fast(NEW)).unwrap();
    s.lose();
    assert_eq!(state(&s, &row), Some(ModelState::Unread));
    assert!(!s.sessions.model_reply(&ticket, Err(&uncertain())));
    assert_eq!(
        s.sessions.press_model(&row, &fast(NEW)),
        Err(ModelBlock::LinkUnavailable)
    );
}

#[test]
fn a_deleted_session_takes_its_change_along() {
    let (mut s, watch, row) = listed();
    let (ticket, _) = s.sessions.press_model(&row, &fast(NEW)).unwrap();
    s.sessions.watch_notice(
        &watch,
        &body(&json!({"version": 1, "deleted": ["qs_chat"]})),
    );
    assert_eq!(state(&s, &row), None);
    assert!(
        !s.sessions
            .model_reply(&ticket, Ok(&answer(&with_model(&fast(NEW)), true)))
    );
    assert_eq!(
        s.sessions.press_model(&row, &fast(NEW)),
        Err(ModelBlock::RowUnavailable)
    );
}

#[test]
fn a_computer_says_whether_it_changes_models_and_only_while_that_is_verified() {
    let owner = Setup::chat().input.owner;
    let read = |says: Option<Value>| {
        let mut sessions = Sessions::new(LIMIT);
        sessions.connect(&owner, generation(1));
        let mut reply = personae("read-default.json");
        let result = reply["result"].as_object_mut().unwrap();
        result.remove("set_model");
        if let Some(says) = says {
            result.insert("set_model".into(), says);
        }
        let (ticket, _) = sessions.request_personas(&owner).unwrap();
        sessions.personas_reply(&ticket, Ok(&body(&reply)));
        sessions
    };
    let changes = |s: &Sessions| s.persona_choices(&owner).unwrap().changes_models();
    assert!(!changes(&read(None)));
    assert!(!changes(&read(Some(json!(false)))));
    assert!(!changes(&read(Some(json!("true")))));
    let mut sessions = read(Some(json!(true)));
    assert!(changes(&sessions));
    sessions.link_lost(&owner, generation(1));
    assert!(!changes(&sessions));
}
