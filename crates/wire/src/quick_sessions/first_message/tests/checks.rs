use super::*;

#[test]
fn closing_one_check_does_not_consume_a_parallel_check_or_rail_page() {
    let mut s = Setup::chat();
    ambiguous(&mut s);
    let other = create(&mut s.sessions, 2, &s.input, "Second");
    let press = s.sessions.review_open(other, s.input.snapshots()).unwrap();
    let (ticket, _) = s
        .sessions
        .press_open(other, &press, s.input.snapshots(), "other", "other-msg")
        .unwrap();
    assert!(s.sessions.open_reply(&ticket, Err(&uncertain())));
    let (scope, watch, rail) = start_rail(&mut s, Some(PROJECT));
    s.sessions.check_again(s.id).unwrap();
    s.sessions.check_again(other).unwrap();
    let (one, _) = check_page(&mut s);
    let (two, _) = take(&mut s.sessions, ListPurpose::CheckAgain(other));
    s.sessions.close_open_draft(s.id);
    assert!(page(&mut s.sessions, &one, &[chat_row()], None).is_none());
    assert!(s.sessions.row(&row_key(&chat_row())).is_none());
    assert!(s.sessions.check_running(other));
    let mut second = chat_row();
    second["open_request_key"] = json!("other");
    second["id"] = json!("second");
    page(&mut s.sessions, &two, std::slice::from_ref(&second), None).unwrap();
    assert_eq!(s.sessions.open_draft(other).unwrap().text(), "");
    assert!(s.sessions.is_current_watch(&watch));
    page(&mut s.sessions, &rail, &[], None).unwrap();
    assert_eq!(s.sessions.status(scope), Some(ScopeStatus::Complete));
    assert!(s.sessions.row(&row_key(&second)).is_some());
    assert!(s.sessions.take_retired().is_empty());
}

#[test]
fn explicit_check_waits_for_baseline_and_terminal_page_without_touching_rail_demand() {
    let mut s = Setup::chat();
    let (open, _) = s.send(OPEN_KEY);
    assert_eq!(s.sessions.check_again(s.id), Err(CheckBlock::NotAmbiguous));
    assert_eq!(s.sessions.list_demand().count(), 0);
    assert!(s.sessions.open_reply(&open, Err(&uncertain())));
    assert!(!s.open_reply(&open, &chat_row()));
    assert_eq!(s.sessions.check_again(s.id), Ok(()));
    assert_eq!(
        s.sessions.check_again(s.id),
        Err(CheckBlock::AlreadyChecking)
    );
    assert_eq!(s.sessions.subscribe_demand().count(), 1);
    let watch = watch(&mut s.sessions);
    let scope = s.sessions.acquire(&s.input.owner, Some(PROJECT.into()));
    assert_eq!(s.sessions.list_demand().count(), 0);
    baseline(&mut s.sessions, &watch);
    assert_eq!(s.sessions.list_demand().count(), 2);
    let (rail, _) = take(&mut s.sessions, ListPurpose::Rail);
    let (first, request) = check_page(&mut s);
    assert_eq!(
        request.params(),
        &json!({"project_id":PROJECT,"limit":LIMIT})
    );
    page(&mut s.sessions, &first, &[], Some(" opaque cursor ")).unwrap();
    let (second, request) = check_page(&mut s);
    assert_eq!(
        request.params(),
        &json!({"project_id":PROJECT,"limit":LIMIT,"cursor":" opaque cursor "})
    );
    assert_eq!(
        s.sessions.check_again(s.id),
        Err(CheckBlock::AlreadyChecking)
    );
    assert!(page(&mut s.sessions, &first, &[chat_row()], None).is_none());
    assert!(s.sessions.list_reply(&first, Err(&refused())).is_none());
    s.assert_ambiguous();
    page(&mut s.sessions, &second, &[chat_row()], None).unwrap();
    assert!(matches!(
        s.sessions.open_state(s.id),
        Some(OpenState::Confirmed { .. })
    ));
    assert_eq!(s.text(), "");
    assert!(!s.sessions.check_running(s.id));
    assert!(s.sessions.is_current_watch(&watch));
    assert_eq!(s.sessions.status(scope), Some(ScopeStatus::NotYetRead));
    page(&mut s.sessions, &rail, &[], None).unwrap();
    assert_eq!(s.sessions.status(scope), Some(ScopeStatus::Complete));
    assert!(s.sessions.row(&row_key(&chat_row())).is_some());
    assert!(s.sessions.take_retired().is_empty());
}

#[test]
fn every_unsuccessful_check_releases_its_sole_hold_and_allows_a_new_explicit_check() {
    for cause in [
        "no match",
        "failed page",
        "watch end",
        "subscribe failure",
        "dirty",
        "incomplete",
        "lost before baseline",
    ] {
        let mut s = Setup::chat();
        ambiguous(&mut s);
        s.sessions.check_again(s.id).unwrap();
        let epoch = watch(&mut s.sessions);
        match cause {
            "subscribe failure" => s.sessions.watch_ended(&epoch),
            "lost before baseline" => {
                s.lose();
                s.sessions.connect(&s.input.owner, generation(2));
            }
            _ => {
                baseline(&mut s.sessions, &epoch);
                let (first, _) = check_page(&mut s);
                if cause == "no match" {
                    page(&mut s.sessions, &first, &[], None).unwrap();
                } else if cause == "incomplete" {
                    let mut malformed = chat_row();
                    malformed["session"] = json!(" ");
                    page(
                        &mut s.sessions,
                        &first,
                        &[malformed, chat_row()],
                        Some("never sent"),
                    )
                    .unwrap();
                } else {
                    page(&mut s.sessions, &first, &[chat_row()], Some("more")).unwrap();
                    let (second, _) = check_page(&mut s);
                    s.assert_ambiguous();
                    match cause {
                        "failed page" => {
                            s.sessions.list_reply(&second, Err(&refused())).unwrap();
                        }
                        "watch end" => s.sessions.watch_ended(&epoch),
                        "dirty" => s
                            .sessions
                            .watch_notice(&epoch, br#"{"version":2,"deleted":["qs_chat"]}"#),
                        _ => unreachable!(),
                    }
                    assert!(page(&mut s.sessions, &second, &[], None).is_none());
                }
            }
        }
        s.assert_ambiguous();
        assert!(!s.sessions.check_running(s.id), "{cause}");
        assert!(!s.sessions.is_current_watch(&epoch));
        baseline(&mut s.sessions, &epoch);
        assert_eq!(s.sessions.subscribe_demand().count(), 0);
        assert_eq!(s.sessions.list_demand().count(), 0);
        s.sessions.check_again(s.id).unwrap();
        let replacement = watch(&mut s.sessions);
        assert_ne!(replacement, epoch);
        baseline(&mut s.sessions, &replacement);
        let (fresh, _) = check_page(&mut s);
        page(&mut s.sessions, &fresh, &[chat_row()], None).unwrap();
        assert!(matches!(
            s.sessions.open_state(s.id),
            Some(OpenState::Confirmed { .. })
        ));
        assert_eq!(s.text(), "");
        assert_eq!(s.sessions.subscribe_demand().count(), 0);
        assert_eq!(s.sessions.list_demand().count(), 0);
    }
}

#[test]
fn check_never_purges_and_conflicts_only_after_its_terminal_page() {
    for multiple in [false, true] {
        let mut s = Setup::chat();
        ambiguous(&mut s);
        let mut other = chat_row();
        other["id"] = json!("known-unrelated");
        other["open_request_key"] = json!("somebody-elses-key");
        let (_, watch, rail) = start_rail(&mut s, None);
        page(&mut s.sessions, &rail, std::slice::from_ref(&other), None).unwrap();
        s.sessions.check_again(s.id).unwrap();
        let (first, _) = check_page(&mut s);
        let mut candidate = chat_row();
        if !multiple {
            candidate["folder"] = json!("/Another");
        }
        page(&mut s.sessions, &first, &[candidate], Some("more")).unwrap();
        s.assert_ambiguous();
        let (second, _) = check_page(&mut s);
        let more = if multiple {
            let mut duplicate_key = chat_row();
            duplicate_key["id"] = json!("duplicate-key");
            vec![duplicate_key]
        } else {
            Vec::new()
        };
        page(&mut s.sessions, &second, &more, None).unwrap();
        assert!(
            matches!(s.sessions.open_state(s.id), Some(OpenState::Conflict(rows)) if rows.len() == if multiple {2} else {1})
        );
        assert_eq!(s.text(), HELLO);
        assert_eq!(
            s.sessions.can_open(s.id, s.input.snapshots()),
            Err(OpenBlock::Conflict)
        );
        assert!(s.sessions.is_current_watch(&watch));
        assert!(s.sessions.row(&row_key(&other)).is_some());
        assert!(s.sessions.take_retired().is_empty());
        s.sessions.set_open_text(s.id, "new draft revision".into());
        assert_eq!(
            s.send("fresh").1.params()["message"]["text"],
            "new draft revision"
        );
    }
}

#[test]
fn check_confirms_a_catalog_version_change_even_if_the_row_is_already_known() {
    let mut s = Setup::chat();
    ambiguous(&mut s);
    let (_, _, rail) = start_rail(&mut s, None);
    let mut row = chat_row();
    row["persona_version"] = json!("2.0.0");
    row["model"]["service_tier"] = json!("standard");
    page(&mut s.sessions, &rail, std::slice::from_ref(&row), None).unwrap();
    s.sessions.check_again(s.id).unwrap();
    let (page_ticket, _) = check_page(&mut s);
    page(&mut s.sessions, &page_ticket, &[row], None).unwrap();
    assert!(
        matches!(s.sessions.open_state(s.id), Some(OpenState::Confirmed { version_notice: Some(notice), .. }) if notice.reviewed == "1.0.0" && notice.started == "2.0.0")
    );
    assert_eq!(s.text(), "");
}

#[test]
fn a_deleted_early_hit_needs_a_clean_terminal_page_before_it_can_settle() {
    let mut s = Setup::chat();
    ambiguous(&mut s);
    s.sessions.check_again(s.id).unwrap();
    let watch = watch(&mut s.sessions);
    baseline(&mut s.sessions, &watch);
    let (first, _) = check_page(&mut s);
    page(&mut s.sessions, &first, &[chat_row()], Some("more")).unwrap();
    s.sessions
        .watch_notice(&watch, br#"{"version":1,"deleted":["qs_chat"]}"#);
    assert!(s.sessions.check_running(s.id));
    s.assert_ambiguous();
    let (second, _) = check_page(&mut s);
    s.sessions.list_reply(&second, Err(&refused())).unwrap();
    s.assert_ambiguous();
    assert_eq!(s.sessions.take_retired().len(), 1);
    assert!(s.sessions.row(&row_key(&chat_row())).is_none());
    assert_eq!(s.sessions.subscribe_demand().count(), 0);
    assert_eq!(s.sessions.list_demand().count(), 0);
}

#[test]
fn retirement_never_settles_and_known_evidence_is_checked_before_confirmation() {
    for (known, contradicts, check) in [
        (false, true, false),
        (true, true, false),
        (true, true, true),
        (true, false, false),
        (true, false, true),
    ] {
        let mut s = Setup::chat();
        let (open, _) = s.send(OPEN_KEY);
        let (_, watch, first) = start_rail(&mut s, None);
        let row = chat_row();
        let listed = if known { vec![row.clone()] } else { Vec::new() };
        page(&mut s.sessions, &first, &listed, None).unwrap();
        s.sessions
            .watch_notice(&watch, br#"{"version":1,"deleted":["qs_chat"]}"#);
        assert_eq!(s.sessions.open_state(s.id), Some(&OpenState::Sending));
        let mut decisive = row.clone();
        if contradicts {
            decisive["persona"] = json!(CODE);
        }
        if check {
            assert!(s.sessions.open_reply(&open, Err(&uncertain())));
            s.sessions.check_again(s.id).unwrap();
            let (page_ticket, _) = check_page(&mut s);
            let report = page(&mut s.sessions, &page_ticket, &[decisive], None).unwrap();
            assert_eq!(report.rejected.len(), usize::from(contradicts));
        } else {
            assert!(s.open_reply(&open, &decisive));
        }
        match (known, contradicts) {
            (true, true) => s.assert_ambiguous(),
            (false, true) => assert!(matches!(
                s.sessions.open_state(s.id),
                Some(OpenState::Conflict(_))
            )),
            (_, false) => {
                assert!(matches!(
                    s.sessions.open_state(s.id),
                    Some(OpenState::Confirmed { .. })
                ));
                assert_eq!(s.text(), "");
            }
        }
        assert!(s.sessions.row(&row_key(&row)).is_none());
        assert_eq!(
            s.sessions.take_retired(),
            [Retired {
                key: row_key(&row),
                cause: RetirementCause::WatchDeletion
            }]
        );
    }
}

#[test]
fn check_clears_neither_an_edited_draft_nor_a_reopened_editor() {
    for close in [false, true] {
        let mut s = Setup::chat();
        ambiguous(&mut s);
        s.sessions.check_again(s.id).unwrap();
        let watch = watch(&mut s.sessions);
        baseline(&mut s.sessions, &watch);
        let (ticket, _) = check_page(&mut s);
        let other = create(&mut s.sessions, 2, &s.input, "window B");
        if close {
            s.sessions.close_open_draft(s.id);
            assert!(page(&mut s.sessions, &ticket, &[chat_row()], None).is_none());
            assert!(!s.sessions.is_current_watch(&watch));
        } else {
            s.sessions.set_open_text(s.id, "edited A".into());
            page(&mut s.sessions, &ticket, &[chat_row()], None).unwrap();
            assert!(matches!(
                s.sessions.open_state(s.id),
                Some(OpenState::Confirmed { .. })
            ));
            assert_eq!(s.text(), "edited A");
        }
        assert_eq!(s.sessions.open_draft(other).unwrap().text(), "window B");
    }
}

#[test]
fn private_confirmation_requires_the_digest_in_both_metadata_fields() {
    let choices = presses::private_choices();
    let selector = as_str(&choices["result"]["slots"][0]["persona"]);
    let digest = as_str(&choices["result"]["slots"][0]["version"]);
    let mut valid = chat_row();
    valid["persona"] = json!(selector);
    valid["persona_version"] = json!(digest);
    valid["persona_incarnation"] = json!(digest);
    for use_check in [false, true] {
        let fields = [
            ("persona_version", json!("wrong")),
            ("persona_version", json!("")),
            ("persona_incarnation", json!("wrong")),
            ("persona_incarnation", json!("")),
            ("persona_version", json!(digest)),
        ];
        let malformed = [
            "local:persona-a".to_owned(),
            format!("local:persona-a@{}", &digest[..63]),
            format!("local:persona-a@{digest}a"),
            format!("local:persona-a@{}", "A".repeat(64)),
            format!("local:persona-a@{}g", &digest[..63]),
            format!("local:persona-A@{digest}"),
            format!("local:persona-a_b@{digest}"),
            format!("local:persona-a--b@{digest}"),
            format!("local:persona--a@{digest}"),
            format!("local:persona-a-@{digest}"),
            format!("local:persona-a@@{digest}"),
            format!("local:a@{digest}"),
            format!("local:persona-@{digest}"),
            format!("local:persona-{}@{digest}", "a".repeat(115)),
        ];
        for (field, value) in fields
            .into_iter()
            .chain(malformed.map(|selector| ("persona", json!(selector))))
        {
            let mut s = Setup::new(&valid);
            read(&mut s.sessions, &s.input.owner, &choices);
            let mut row = valid.clone();
            let good = row[field] == value;
            row[field] = value.clone();
            if use_check {
                ambiguous(&mut s);
                s.sessions.check_again(s.id).unwrap();
                let watch = watch(&mut s.sessions);
                baseline(&mut s.sessions, &watch);
                let (first, _) = check_page(&mut s);
                let report = page(&mut s.sessions, &first, &[row], Some("more")).unwrap();
                assert_eq!(
                    report.dropped.len(),
                    usize::from(!good),
                    "{field} = {value}"
                );
                s.assert_ambiguous();
                if good {
                    let (final_page, _) = check_page(&mut s);
                    page(&mut s.sessions, &final_page, &[], None).unwrap();
                } else {
                    assert_eq!(s.sessions.list_demand().count(), 0);
                }
            } else {
                let (open, request) = s.send(OPEN_KEY);
                assert_eq!(request.params()["persona"], selector);
                assert!(s.open_reply(&open, &row));
            }
            if good {
                assert!(
                    matches!(s.sessions.open_state(s.id), Some(OpenState::Confirmed { version_notice: None, row }) if row.persona == selector)
                );
                assert_eq!(s.text(), "");
            } else {
                s.assert_ambiguous();
                assert!(s.sessions.row(&row_key(&valid)).is_none());
            }
        }
    }
}
