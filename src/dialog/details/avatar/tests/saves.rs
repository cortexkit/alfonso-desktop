use super::*;

fn acknowledged(op: Op, params: &Value) -> Vec<u8> {
    let reply = match op {
        Op::AgentRename => {
            let mut reply = scenes::write_case("rename-agent")["reply"].clone();
            reply["result"]["agent"]["agent_id"] = params["agent_id"].clone();
            reply["result"]["agent"]["name"] = params["name"].clone();
            reply
        }
        Op::AgentSetAvatar => {
            let mut reply = scenes::write_case("avatar-agent")["reply"].clone();
            for key in ["type", "version", "genome"] {
                reply["result"]["avatar"][key] = params[key].clone();
            }
            reply
        }
        _ => unreachable!(),
    };
    // Both write decoders accept the live reply with its result envelope.
    reply.to_string().into_bytes()
}

fn replies(rt: &mut Runtime<App>, calls: &Calls, refuse: Option<Op>, lose: Option<Op>) {
    let calls = calls.clone();
    rt.update(|s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            if !matches!(op, Op::AgentRename | Op::AgentSetAvatar) || Some(op) == refuse {
                return default_reply(&calls, op, params);
            }
            let answer = if Some(op) == lose {
                // Bytes that cannot tell whether the daemon applied the write.
                b"{}".to_vec()
            } else {
                acknowledged(op, &params)
            };
            calls.borrow_mut().push((op, params));
            Ok(answer)
        }));
    });
}

fn changes(rt: &mut Runtime<App>, id: &str) {
    show(rt, id);
    press(rt, RENAME);
    key(rt, Key::Text("Mira".into()));
    key(rt, Key::Tab);
    key(rt, Key::Right);
    assert!(focused(rt, &tile_key(1)));
}

fn writes(calls: &Calls) -> Vec<Op> {
    calls
        .borrow()
        .iter()
        .map(|(op, _)| *op)
        .filter(|op| matches!(op, Op::AgentRename | Op::AgentSetAvatar))
        .collect()
}

#[test]
fn waiting_controls_identity_save() {
    use crate::dialog::details::tests::bring_into_sight;
    use crate::screen_tests::{rect_of, settle};
    use crate::test_support::waiting::observe;

    for (lost, retry) in [
        (None, false),
        (Some(Op::AgentRename), false),
        (Some(Op::AgentSetAvatar), false),
        (None, true),
    ] {
        let (mut rt, id, calls) = avatar_window();
        changes(&mut rt, &id);
        if retry {
            replies(&mut rt, &calls, Some(Op::AgentSetAvatar), None);
            key(&mut rt, Key::Enter);
            assert!(text(
                &rt,
                "Verifying it’s you didn’t complete, so the avatar wasn’t changed."
            ));
        }
        let prior = writes(&calls);
        replies(&mut rt, &calls, None, lost);
        until(&mut rt, ready);
        bring_into_sight(&mut rt, SAVE);
        rt.update(|s, tx| {
            s.data.agent_dialogs.held_details_replies = Some(Vec::new());
            crate::ui::focus(tx, SAVE);
        });
        settle(&mut rt, 3);

        let seen = observe(
            &mut rt,
            SAVE,
            |rt| {
                let sent = writes(&calls).len() > prior.len();
                if sent {
                    assert!(!text(rt, "Saving…"), "the words changed at once");
                }
                sent
            },
            |rt| {
                assert!(text(rt, "Saving…"), "the long wait was not named");
                if retry {
                    assert!(text(
                        rt,
                        "Verifying it’s you didn’t complete, so the avatar wasn’t changed."
                    ));
                }
                rt.update(|s, _| {
                    let mut replies = s.data.agent_dialogs.held_details_replies.take().unwrap();
                    s.data.agent_dialogs.replies.append(&mut replies);
                });
            },
            |rt| {
                if lost.is_some() {
                    text(rt, rules::UNANSWERED)
                } else {
                    rect_of(rt, SAVE).is_none()
                }
            },
        );
        let moved = seen.while_waiting();
        assert!(moved.is_empty(), "{lost:?} retry={retry}: {moved:?}");
        assert!(seen.waits_with_focus(), "{:?}", seen.focus_problem());
        assert!(!text(&rt, "Saving…"), "the face outlasted the answer");
        let mut expected = prior;
        if !retry {
            expected.push(Op::AgentRename);
        }
        if lost != Some(Op::AgentRename) {
            expected.push(Op::AgentSetAvatar);
        }
        assert_eq!(writes(&calls), expected);
    }
}

#[test]
fn details_identity_sends_both_in_order_for_one_exact_press() {
    let (mut rt, id, calls) = avatar_window();
    replies(&mut rt, &calls, None, None);
    changes(&mut rt, &id);
    key(&mut rt, Key::Enter);
    assert_eq!(writes(&calls), [Op::AgentRename, Op::AgentSetAvatar]);
    let admitted = crate::gate::take_authorized();
    assert_eq!(admitted.len(), 1);
    assert_eq!(admitted[0].kind, rules::RENAME_AND_SET_AVATAR);
    let exact = admitted[0]
        .choice
        .lines()
        .map(|body| serde_json::from_str::<Value>(body).unwrap()["params"].clone())
        .collect::<Vec<_>>();
    assert_eq!(
        exact,
        [
            sent(&calls, Op::AgentRename)[0].clone(),
            sent(&calls, Op::AgentSetAvatar)[0].clone()
        ]
    );
    assert!(focused(&rt, RENAME));
}

#[test]
fn details_identity_name_refusal_stops_before_avatar_without_moving_controls() {
    use crate::screen_tests::rect_of;

    let (mut rt, id, calls) = avatar_window();
    replies(&mut rt, &calls, Some(Op::AgentRename), None);
    changes(&mut rt, &id);
    let controls = [NAME, "details-avatar-preview", RANDOMIZE, CANCEL, SAVE];
    let before = controls.map(|key| rect_of(&rt, key).unwrap());
    key(&mut rt, Key::Enter);
    assert_eq!(writes(&calls), [Op::AgentRename]);
    assert!(text(
        &rt,
        "Another Fonso in this workspace already has that name."
    ));
    assert_eq!(before, controls.map(|key| rect_of(&rt, key).unwrap()));
}

#[test]
fn details_identity_avatar_refusal_retries_avatar_alone() {
    let (mut rt, id, calls) = avatar_window();
    replies(&mut rt, &calls, Some(Op::AgentSetAvatar), None);
    changes(&mut rt, &id);
    key(&mut rt, Key::Enter);
    assert_eq!(writes(&calls), [Op::AgentRename, Op::AgentSetAvatar]);
    assert!(text(&rt, rules::NAME_SAVED));
    assert!(text(
        &rt,
        "Verifying it’s you didn’t complete, so the avatar wasn’t changed."
    ));
    assert!(!text(
        &rt,
        "Verifying it’s you didn’t complete, so nothing was changed."
    ));
    replies(&mut rt, &calls, None, None);
    press(&mut rt, SAVE);
    assert_eq!(
        writes(&calls),
        [Op::AgentRename, Op::AgentSetAvatar, Op::AgentSetAvatar]
    );
    let admitted = crate::gate::take_authorized();
    assert_eq!(admitted.len(), 2);
    assert_eq!(admitted[1].kind, "agent.set_avatar");
}

#[test]
fn details_identity_lost_rename_waits_for_read_back_and_a_new_press() {
    let (mut rt, id, calls) = avatar_window();
    replies(&mut rt, &calls, None, Some(Op::AgentRename));
    changes(&mut rt, &id);
    key(&mut rt, Key::Enter);
    assert_eq!(writes(&calls), [Op::AgentRename]);
    assert!(text(&rt, rules::UNANSWERED));
    rt.update(|s, _| {
        s.model
            .agents
            .iter_mut()
            .find(|agent| agent.id == id)
            .unwrap()
            .name = "Mira".into();
    });
    crate::screen_tests::settle(&mut rt, 3);
    assert_eq!(writes(&calls), [Op::AgentRename]);
    assert!(!text(&rt, rules::UNANSWERED));
    press(&mut rt, SAVE);
    assert_eq!(writes(&calls), [Op::AgentRename, Op::AgentSetAvatar]);
}

#[test]
fn details_identity_lost_avatar_waits_for_read_back_and_never_resends() {
    let (mut rt, id, calls) = avatar_window();
    replies(&mut rt, &calls, None, Some(Op::AgentSetAvatar));
    changes(&mut rt, &id);
    key(&mut rt, Key::Enter);
    assert!(text(&rt, rules::NAME_SAVED));
    assert!(text(&rt, rules::UNANSWERED));
    let request = sent(&calls, Op::AgentSetAvatar).pop().unwrap();
    rt.update(|s, _| {
        let fingerprint = "read-back-avatar".to_owned();
        s.model
            .agents
            .iter_mut()
            .find(|agent| agent.id == id)
            .unwrap()
            .creature = Some(fingerprint.clone());
        s.data.genomes.by_agent.insert(
            id.clone(),
            (
                fingerprint,
                StoredGenome {
                    agent_id: id.clone(),
                    avatar_type: request["type"].as_str().unwrap().into(),
                    version: Some(request["version"].as_u64().unwrap() as u32),
                    genome: request["genome"].as_str().unwrap().into(),
                },
            ),
        );
    });
    crate::screen_tests::settle(&mut rt, 3);
    assert!(!text(&rt, rules::UNANSWERED));
    assert!(element(&rt, |e| e.key.as_deref() == Some(SAVE) && !e.focusable).is_some());
    assert_eq!(writes(&calls), [Op::AgentRename, Op::AgentSetAvatar]);
}

#[test]
fn details_identity_r_in_the_name_field_is_text_and_return_saves_only_name() {
    let (mut rt, id, calls) = avatar_window();
    replies(&mut rt, &calls, None, None);
    show(&mut rt, &id);
    press(&mut rt, RENAME);
    let before = picker(&rt.state, crate::state::FIRST)
        .unwrap()
        .candidate()
        .clone();
    key(&mut rt, Key::Text("r".into()));
    assert_eq!(
        picker(&rt.state, crate::state::FIRST).unwrap().candidate(),
        &before
    );
    key(&mut rt, Key::Enter);
    assert_eq!(writes(&calls), [Op::AgentRename]);
    assert_eq!(sent(&calls, Op::AgentRename)[0]["name"], "r");
}

#[test]
fn details_identity_an_old_press_does_not_save_a_new_draft() {
    let (mut rt, id, calls) = avatar_window();
    changes(&mut rt, &id);
    let held = opened(&rt.state, crate::state::FIRST).unwrap();
    let Page::Identity(edit) = &held.page else {
        unreachable!()
    };
    let drawn = for_save(&rt.state, held, edit).unwrap();
    rt.update(|s, tx| {
        opened_mut(s, crate::state::FIRST).unwrap().edit = TextEdit::new("Neri");
        crate::gate::take_attempted();
        save(s, tx, Some(&drawn));
        assert!(crate::gate::take_attempted().is_empty());
    });
    assert!(writes(&calls).is_empty());
    crate::screen_tests::settle(&mut rt, 3);
    press(&mut rt, SAVE);
    assert_eq!(sent(&calls, Op::AgentRename)[0]["name"], "Neri");
}

#[test]
fn details_identity_closing_with_either_unsaved_half_asks_before_discarding() {
    for name in [false, true] {
        let (mut rt, id, calls) = avatar_window();
        show(&mut rt, &id);
        press(&mut rt, RENAME);
        if name {
            key(&mut rt, Key::Text("Mira".into()));
        } else {
            key(&mut rt, Key::Tab);
            key(&mut rt, Key::Right);
        }
        press(&mut rt, crate::dialog::CLOSE_BUTTON);
        assert!(focused(&rt, "details-closing-keep"));
        assert!(opened(&rt.state, crate::state::FIRST).is_some());
        press(&mut rt, "details-closing-discard");
        assert!(opened(&rt.state, crate::state::FIRST).is_none());
        assert!(writes(&calls).is_empty());
    }
}

#[test]
fn details_identity_a_move_keeps_both_drafts_but_invalidates_the_old_press() {
    let (mut rt, id, calls) = avatar_window();
    replies(&mut rt, &calls, None, None);
    changes(&mut rt, &id);
    let held = opened(&rt.state, crate::state::FIRST).unwrap();
    let Page::Identity(edit) = &held.page else {
        unreachable!()
    };
    let drawn = for_save(&rt.state, held, edit).unwrap();
    let candidate = edit.avatar.as_ref().unwrap().candidate().clone();
    rt.update(|s, tx| {
        let agent = s
            .model
            .agents
            .iter_mut()
            .find(|agent| agent.id == id)
            .unwrap();
        agent.place = Some(Place {
            agent_id: id.clone(),
            status: "held_elsewhere".into(),
            holder_name: Some("Workshop".into()),
            holder_box: Some("workshop-box".into()),
            archive_id: None,
            archived_on: None,
            archived_on_name: None,
            stale: false,
            moving: None,
        });
        crate::gate::take_attempted();
        save(s, tx, Some(&drawn));
        assert!(crate::gate::take_attempted().is_empty());
    });
    crate::screen_tests::settle(&mut rt, 3);
    assert!(writes(&calls).is_empty());
    assert_eq!(
        opened(&rt.state, crate::state::FIRST).unwrap().edit.text,
        "Mira"
    );
    assert_eq!(
        picker(&rt.state, crate::state::FIRST).unwrap().candidate(),
        &candidate
    );
    press(&mut rt, SAVE);
    assert_eq!(writes(&calls), [Op::AgentRename, Op::AgentSetAvatar]);
}
