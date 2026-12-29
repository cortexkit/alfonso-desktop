use super::*;

#[test]
fn a_failed_spending_check_keeps_both_ids_but_an_unconfirmed_start_only_reads() {
    for code in ["spend_check_unavailable", "session_open_unconfirmed"] {
        let mut s = Setup::chat();
        let (ticket, original) = s.send(OPEN_KEY);
        let problem = CallError::Module(subc_protocol::ErrorBody::new(code, "ignored"));
        assert!(s.sessions.open_reply(&ticket, Err(&problem)));
        assert_eq!(s.text(), HELLO);
        let retry = s.sessions.review_open_retry(s.id, s.input.snapshots());
        if code == "session_open_unconfirmed" {
            assert!(retry.is_err());
            s.assert_ambiguous();
            continue;
        }
        let press = retry.unwrap();
        let (second, request) = s
            .sessions
            .press_open_retry(s.id, &press, s.input.snapshots())
            .unwrap();
        assert_ne!(second, ticket);
        assert_eq!(body(original.params()), body(request.params()));
        assert_eq!(
            s.sessions
                .press_open_retry(s.id, &press, s.input.snapshots()),
            Err(OpenBlock::StalePress)
        );
    }
}

#[test]
fn sends_exact_folder_and_confirms_each_recorded_open() {
    for file in [
        "open-chat.json",
        "open-code.json",
        "open-code-web.json",
        "open-folder.json",
    ] {
        let capture = recording("quick-sessions-v1.4", file);
        let row = &capture["reply"]["result"]["session"];
        let mut s = Setup::new(row);
        let mut expected = capture["request"]["params"].clone();
        expected["folder"] = row["folder"].clone();
        if file == "open-folder.json" {
            s.input.folders.insert(0, "/Projects/First".into());
            assert_eq!(expected["folder"], "/Projects/Second");
        }
        s.sessions
            .set_open_text(s.id, as_str(&expected["message"]["text"]).into());
        let press = s.review();
        let (ticket, request) = s
            .sessions
            .press_open(
                s.id,
                &press,
                s.input.snapshots(),
                as_str(&expected["request_key"]),
                as_str(&expected["message"]["client_message_id"]),
            )
            .unwrap();
        assert_eq!(request.op(), Op::CoreSessionOpen);
        assert_eq!(request.params(), &expected);
        assert_eq!(ticket.owner(), &s.input.owner);
        assert_eq!(ticket.generation(), generation(1));
        assert!(s.open_reply(&ticket, row));
        assert!(
            matches!(s.sessions.open_state(s.id), Some(OpenState::Confirmed { version_notice: None, row: reply }) if reply.id == row["id"])
        );
        assert_eq!(s.text(), "");
        s.sessions.set_open_text(s.id, "another message".into());
        assert!(!s.open_reply(&ticket, row));
        assert_eq!(s.text(), "another message");
    }
}

#[test]
fn not_sent_permits_each_byte_identical_retry_once() {
    let mut s = Setup::chat();
    let (mut ticket, original) = s.send(OPEN_KEY);
    let bytes = body(original.params());
    for _ in 0..2 {
        assert!(s.sessions.open_reply(&ticket, Err(&not_sent())));
        assert_eq!(s.sessions.open_state(s.id), Some(&OpenState::NotSent));
        let retry = s
            .sessions
            .review_open_retry(s.id, s.input.snapshots())
            .unwrap();
        let (new, request) = s
            .sessions
            .press_open_retry(s.id, &retry, s.input.snapshots())
            .unwrap();
        assert_ne!(ticket, new);
        assert_eq!(body(request.params()), bytes);
        assert_eq!(
            s.sessions
                .press_open_retry(s.id, &retry, s.input.snapshots()),
            Err(OpenBlock::StalePress)
        );
        assert!(!s.open_reply(&ticket, &chat_row()));
        ticket = new;
    }
    assert!(s.sessions.open_reply(&ticket, Err(&not_sent())));
    let retry = s
        .sessions
        .review_open_retry(s.id, s.input.snapshots())
        .unwrap();
    s.lose();
    assert_eq!(
        s.sessions
            .press_open_retry(s.id, &retry, s.input.snapshots()),
        Err(OpenBlock::LinkUnavailable)
    );
    assert_eq!(s.text(), HELLO);
}

#[test]
fn cancel_does_not_bind_and_refusal_keeps_text_but_spends_the_key() {
    let mut s = Setup::chat();
    let press = s.review();
    s.sessions.cancel_open_review(s.id);
    assert_eq!(s.send_with(&press, OPEN_KEY), Err(OpenBlock::StalePress));
    let (ticket, _) = s.send(OPEN_KEY);
    assert!(s.sessions.open_reply(&ticket, Err(&refused())));
    assert!(matches!(
        s.sessions.open_state(s.id),
        Some(OpenState::Refused(_))
    ));
    assert_eq!(s.text(), HELLO);
    for text in ["edited", HELLO] {
        s.sessions.set_open_text(s.id, text.into());
    }
    let fresh = s.review();
    assert_eq!(s.send_with(&fresh, OPEN_KEY), Err(OpenBlock::KeyUsed));
    assert_eq!(s.send_with(&fresh, "unused"), Err(OpenBlock::StalePress));
    assert_eq!(s.send("unused").1.params()["message"]["text"], HELLO);
}

/// The computer's own error can come after the runner took the message. The
/// request is then kept with its ids and nothing else goes from this form, as
/// after an answer that never came, until a check finds the session.
#[test]
fn an_error_that_proves_nothing_keeps_the_request_until_a_check_finds_the_session() {
    for code in [
        "session_store_unavailable",
        "session_open_unconfirmed",
        "a_code_of_tomorrow",
    ] {
        let mut s = Setup::chat();
        let (ticket, _) = s.send(OPEN_KEY);
        let error = CallError::Module(subc_protocol::ErrorBody::new(
            code,
            "This quick-session request couldn't be finished. Try again.",
        ));
        assert!(s.sessions.open_reply(&ticket, Err(&error)));
        s.assert_ambiguous();
        // Neither other words nor the same ones again make a second message.
        for text in ["edited", HELLO] {
            s.sessions.set_open_text(s.id, text.into());
            s.assert_pending();
        }
        assert_eq!(s.sessions.check_again(s.id), Ok(()), "{code}");
    }
}

#[test]
fn evidence_keeps_a_retired_open_key_bound() {
    let mut s = Setup::chat();
    let (_, id, first) = start_rail(&mut s, None);
    let row = chat_row();
    page(&mut s.sessions, &first, std::slice::from_ref(&row), None).unwrap();
    let press = s.review();
    assert_eq!(s.send_with(&press, OPEN_KEY), Err(OpenBlock::KeyUsed));
    s.sessions
        .watch_notice(&id, br#"{"version":1,"deleted":["qs_chat"]}"#);
    assert!(s.sessions.row(&row_key(&row)).is_none());
    let press = s.review();
    assert_eq!(s.send_with(&press, OPEN_KEY), Err(OpenBlock::KeyUsed));
    assert_eq!(s.text(), HELLO);
}

#[test]
fn replacement_watch_preserves_an_open_ticket_but_link_replacement_does_not() {
    let mut s = Setup::chat();
    let (ticket, _) = s.send(OPEN_KEY);
    let (_, old, _) = start_rail(&mut s, None);
    s.sessions.watch_ended(&old);
    let new = watch(&mut s.sessions);
    s.sessions
        .watch_notice(&old, br#"{"version":1,"deleted":["qs_chat"]}"#);
    assert!(s.sessions.is_current_watch(&new));
    assert!(s.open_reply(&ticket, &chat_row()));
    assert!(s.sessions.row(&row_key(&chat_row())).is_some());
    assert!(s.sessions.take_retired().is_empty());

    for lose_first in [false, true] {
        let mut s = Setup::chat();
        let (ticket, _) = s.send(OPEN_KEY);
        if lose_first {
            s.lose();
            assert!(!s.open_reply(&ticket, &chat_row()));
            s.assert_ambiguous();
        }
        s.sessions.connect(&s.input.owner, generation(2));
        assert!(!s.open_reply(&ticket, &chat_row()));
        s.assert_ambiguous();
        assert!(s.sessions.row(&row_key(&chat_row())).is_none());
    }
}

#[test]
fn catalog_version_change_confirms_even_when_the_rail_saw_the_row_first() {
    for listed in [false, true] {
        let mut s = Setup::chat();
        let (ticket, _) = s.send(OPEN_KEY);
        let mut row = chat_row();
        row["persona_version"] = json!("2.0.0");
        row["persona_incarnation"] = json!("opaque installed instance");
        row["model"]["service_tier"] = json!("standard");
        if listed {
            let (_, _, first) = start_rail(&mut s, None);
            page(&mut s.sessions, &first, std::slice::from_ref(&row), None).unwrap();
            assert_eq!(s.sessions.open_state(s.id), Some(&OpenState::Sending));
        }
        assert!(s.open_reply(&ticket, &row));
        assert!(
            matches!(s.sessions.open_state(s.id), Some(OpenState::Confirmed { version_notice: Some(notice), .. }) if notice.reviewed == "1.0.0" && notice.started == "2.0.0")
        );
        assert_eq!(s.text(), "");
    }
}

#[test]
fn open_observations_protect_against_an_older_rail_enumeration() {
    for known in [false, true] {
        let mut s = Setup::chat();
        let (ticket, _) = s.send(OPEN_KEY);
        let (_, watch, first) = start_rail(&mut s, None);
        let mut older = chat_row();
        older["title"] = json!("newer-issued list title");
        let (absence, expected_title) = if known {
            page(&mut s.sessions, &first, std::slice::from_ref(&older), None).unwrap();
            s.sessions
                .watch_notice(&watch, br#"{"version":1,"changed":[]}"#);
            (
                take(&mut s.sessions, ListPurpose::Rail).0,
                "newer-issued list title",
            )
        } else {
            (first, "open title")
        };
        let mut row = chat_row();
        row["title"] = json!("open title");
        assert!(s.open_reply(&ticket, &row));
        page(&mut s.sessions, &absence, &[], None).unwrap();
        assert_eq!(
            s.sessions.row(&row_key(&row)).unwrap().title.as_deref(),
            Some(expected_title)
        );
        assert!(s.sessions.take_retired().is_empty());
    }
}

#[test]
fn an_open_receipt_cannot_replace_known_immutable_evidence() {
    for (field, value) in [
        ("session", json!("different-chat")),
        ("folder", json!("/Other")),
        ("persona_version", json!("2.0.0")),
        ("persona_incarnation", json!("different-install")),
    ] {
        let mut s = Setup::chat();
        let (open, _) = s.send(OPEN_KEY);
        let (_, _, rail) = start_rail(&mut s, None);
        let known = chat_row();
        page(&mut s.sessions, &rail, std::slice::from_ref(&known), None).unwrap();
        let mut contradictory = known.clone();
        contradictory[field] = value;
        assert!(s.open_reply(&open, &contradictory));
        s.assert_ambiguous();
        let applied = s.sessions.row(&row_key(&known)).unwrap();
        assert_eq!(
            applied,
            &crate::wire::quick_sessions::decode_open(&body(&json!({"result":{"session":known}})))
                .unwrap()
        );
    }
}

#[test]
fn each_compared_field_can_conflict_without_clearing_text() {
    for (field, value) in [
        ("folder", json!("/Elsewhere")),
        ("project_id", json!("other-project")),
        ("runner", json!("other-runner")),
        ("harness", json!("other-harness")),
        ("persona", json!(CODE)),
        ("model", json!({"provider":"example","model":"other"})),
        (
            "model",
            json!({"provider":"example","model":"example-model","variant":"high"}),
        ),
        (
            "model",
            json!({"provider":"example","model":"example-model","service_tier":"fast"}),
        ),
    ] {
        let mut s = Setup::chat();
        let (ticket, _) = s.send(OPEN_KEY);
        let mut row = chat_row();
        row[field] = value;
        assert!(s.open_reply(&ticket, &row));
        assert!(
            matches!(s.sessions.open_state(s.id), Some(OpenState::Conflict(rows)) if rows.len() == 1 && rows[0].id == "qs_chat"),
            "{field}"
        );
        assert_eq!(s.text(), HELLO);
        assert_eq!(
            s.sessions.can_open(s.id, s.input.snapshots()),
            Err(OpenBlock::Conflict)
        );
        s.sessions.set_open_text(s.id, "revised".into());
        assert_eq!(s.send("fresh").1.params()["message"]["text"], "revised");
        assert!(s.sessions.take_retired().is_empty());
    }
}

#[test]
fn direct_receipt_cannot_clear_an_edited_or_reopened_editor_or_another_window() {
    for close in [false, true] {
        let mut s = Setup::chat();
        let (ticket, _) = s.send(OPEN_KEY);
        let other = create(&mut s.sessions, 2, &s.input, "window B");
        if close {
            s.sessions.close_open_draft(s.id);
        } else {
            s.sessions.set_open_text(s.id, "edited A".into());
        }
        assert!(s.open_reply(&ticket, &chat_row()));
        assert_eq!(s.sessions.open_draft(other).unwrap().text(), "window B");
        assert_eq!(
            s.sessions.open_draft(s.id).map(OpenDraft::text),
            (!close).then_some("edited A")
        );
        assert!(s.sessions.row(&row_key(&chat_row())).is_some());
    }
}
