use super::super::pending_persona as inline;
use super::*;

fn waiting(private: bool, offered: bool) -> (Runtime<App>, String, Calls) {
    let (mut rt, id, calls) = window();
    let record = if private {
        include_str!("../../../../fixtures/agent-persona-v1-0.1.1/details-pending-private.json")
    } else {
        include_str!("../../../../fixtures/agent-persona-v1-0.1.1/details-pending-version.json")
    };
    let record: Value = serde_json::from_str(record).unwrap();
    let (detail, _) =
        alfonso_core::wire::details::details(record["reply"].to_string().as_bytes()).unwrap();
    let choice = detail.persona_pending.clone().unwrap();
    rt.update(|s, _| {
        s.data.details.by_agent.insert(id.clone(), detail);
        s.data.persona_list.sets_fonso_persona = offered;
    });
    show(&mut rt, &id);
    if private {
        // The completed instructions editor hands back this exact version.
        rt.update(|s, _| instructions_saved(s, s.windows.first_id(), &id, choice));
        settle(&mut rt, 1);
    }
    (rt, id, calls)
}

fn focused(rt: &Runtime<App>, key: &str) -> bool {
    element(rt, |e| e.key.as_deref() == Some(key) && e.focused).is_some()
}

#[test]
fn waiting_controls_pending_persona_confirm() {
    use crate::test_support::waiting::observe;

    for (private, lost) in [(true, false), (false, true)] {
        let (mut rt, _, calls) = waiting(private, true);
        if lost {
            let seen = calls.clone();
            rt.update(move |s, _| {
                s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
                    if op == Op::CoreAgentSetPersona {
                        seen.borrow_mut().push((op, params));
                        Ok(b"{}".to_vec())
                    } else {
                        default_reply(&seen, op, params)
                    }
                }));
            });
        }
        press(&mut rt, inline::LINK);
        bring_into_sight(&mut rt, inline::CONFIRM);
        rt.update(|s, tx| {
            s.data.agent_dialogs.held_details_replies = Some(Vec::new());
            crate::ui::focus(tx, inline::CONFIRM);
        });
        settle(&mut rt, 3);

        let seen = observe(
            &mut rt,
            inline::CONFIRM,
            |rt| {
                let sent = sent(&calls, Op::CoreAgentSetPersona).len() == 1;
                if sent {
                    assert!(!text(rt, "Changing…"), "the words changed at once");
                }
                sent
            },
            |rt| {
                assert!(text(rt, "Changing…"), "the long wait was not named");
                rt.update(|s, _| {
                    let mut replies = s.data.agent_dialogs.held_details_replies.take().unwrap();
                    s.data.agent_dialogs.replies.append(&mut replies);
                });
            },
            |rt| rect_of(rt, inline::CONFIRM).is_none() && (!lost || text(rt, rules::UNANSWERED)),
        );
        let moved = seen.while_waiting();
        assert!(moved.is_empty(), "private={private} lost={lost}: {moved:?}");
        assert!(seen.waits_with_focus(), "{:?}", seen.focus_problem());
        assert_eq!(text(&rt, rules::UNANSWERED), lost);
        assert_eq!(sent(&calls, Op::CoreAgentSetPersona).len(), 1);
    }
}

#[test]
fn details_pending_instructions_question_cancels_to_the_link_and_sends_only_one_exact_version() {
    let (mut rt, id, calls) = waiting(true, true);
    let name = rt.state.agent(&id).unwrap().name.clone();
    assert!(text(
        &rt,
        &format!("Your new instructions count from {name}’s next refresh.")
    ));
    assert!(text(&rt, "Use them now…"));
    press(&mut rt, inline::LINK);
    assert!(text(&rt, "Use the new instructions now?"));
    assert!(text(
        &rt,
        &format!(
            "{name} reads its whole prompt again on its next reply. That one reply costs more. Otherwise they count from its next refresh, at no extra cost."
        )
    ));
    assert!(focused(&rt, inline::CANCEL));
    key(&mut rt, Key::Escape);
    assert!(focused(&rt, inline::LINK));
    key(&mut rt, Key::Enter);
    assert!(focused(&rt, inline::CANCEL));
    press(&mut rt, inline::CANCEL);
    assert!(focused(&rt, inline::LINK));
    assert!(sent(&calls, Op::CoreAgentSetPersona).is_empty());

    key(&mut rt, Key::Enter);
    press(&mut rt, inline::CONFIRM);
    assert_eq!(
        sent(&calls, Op::CoreAgentSetPersona),
        [json!({
            "agent_id": id,
            "apply": "now",
            "persona": {
                "package": "local:persona-local-notes",
                "version": "04798120a5708ae7646fbcf159ea03c26dd265b98437ebd668daac061fba3bfe",
            },
        })]
    );
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert!(!text(&rt, "Use the new instructions now?"));
    assert!(
        text(&rt, "Use them now…"),
        "only the details read confirms it is in effect"
    );
    rt.update(|s, _| {
        let detail = s.data.details.by_agent.get_mut(&id).unwrap();
        detail.persona = detail.persona_pending.take();
    });
    settle(&mut rt, 3);
    assert!(rect_of(&rt, inline::LINK).is_none());
    assert_eq!(sent(&calls, Op::CoreAgentSetPersona).len(), 1);
}

#[test]
fn details_pending_persona_link_is_missing_without_the_operation() {
    let (rt, id, _) = waiting(false, false);
    let name = &rt.state.agent(&id).unwrap().name;
    assert!(text(
        &rt,
        &format!("Notes 2.0.0 counts from {name}’s next refresh.")
    ));
    assert!(rect_of(&rt, inline::LINK).is_none());
}

#[test]
fn pending_persona_base_sends_one_exact_call_and_gate_operation_by_pointer_or_keyboard() {
    for (both, keyboard) in [(false, false), (true, true)] {
        let (mut rt, id, calls) = waiting(false, true);
        let base = scenes::waiting_base();
        rt.update(|s, _| {
            let detail = s.data.details.by_agent.get_mut(&id).unwrap();
            detail.persona.as_mut().unwrap().id = "@example/current-notes".into();
            if !both {
                detail.persona_pending = None;
            }
            detail.persona_base_pending = Some(base.clone());
            assert!(s.data.details.ask(&id, 91).is_some());
        });
        settle(&mut rt, 3);
        let name = &rt.state.agent(&id).unwrap().name;
        let what = if both {
            "Notes 2.0.0 and Fonso base 1.3.6 count"
        } else {
            "Fonso base 1.3.6 counts"
        };
        assert!(text(&rt, &format!("{what} from {name}’s next refresh.")));
        assert!(text(
            &rt,
            if both {
                "Use them now…"
            } else {
                "Use it now…"
            }
        ));

        crate::gate::take_authorized();
        if keyboard {
            bring_into_sight(&mut rt, inline::LINK);
            rt.update(|_, tx| crate::ui::focus(tx, inline::LINK));
            key(&mut rt, Key::Enter);
            assert!(focused(&rt, inline::CANCEL));
            key(&mut rt, Key::Tab);
            assert!(focused(&rt, inline::CONFIRM));
            key(&mut rt, Key::Enter);
        } else {
            press(&mut rt, inline::LINK);
            assert!(text(&rt, "Use the new Fonso base now?"));
            press(&mut rt, inline::CONFIRM);
        }
        let selected = if both {
            "@example/persona-notes"
        } else {
            "@example/current-notes"
        };
        let request = wire::set_persona(&id, selected, wire::Apply::Now);
        assert_eq!(
            sent(&calls, Op::CoreAgentSetPersona),
            [json!({"agent_id": id, "persona": selected, "apply": "now"})]
        );
        let [operation]: [_; 1] = crate::gate::take_authorized().try_into().unwrap();
        let request_operation = request.operation();
        assert_eq!(
            (operation.kind, &operation.target),
            ("agent.set_persona", &id)
        );
        let proof = operation
            .choice
            .strip_prefix(&request_operation.choice)
            .unwrap();
        assert!(proof.contains(if both {
            "version: \"2.0.0\""
        } else {
            "version: \"1.0.0\""
        }));
        assert!(proof.ends_with(&format!("\n{base:?}\n{both}")));
    }
}

#[test]
fn pending_persona_base_shows_without_a_selector_and_rejects_stale_presses() {
    for change in [
        "base version",
        "pending version",
        "present version",
        "no selector",
    ] {
        let (mut rt, id, calls) = waiting(false, true);
        rt.update(|s, _| {
            let detail = s.data.details.by_agent.get_mut(&id).unwrap();
            detail.persona_base_pending = Some(scenes::waiting_base());
            if matches!(change, "present version" | "no selector") {
                detail.persona_pending = None;
            }
            if change == "no selector" {
                detail.persona = None;
            }
        });
        settle(&mut rt, 3);
        if change == "no selector" {
            let name = &rt.state.agent(&id).unwrap().name;
            assert!(text(
                &rt,
                &format!("Fonso base 1.3.6 counts from {name}’s next refresh.")
            ));
            assert!(rect_of(&rt, inline::LINK).is_none());
            continue;
        }
        press(&mut rt, inline::LINK);
        let question = opened(&rt.state, crate::state::FIRST)
            .unwrap()
            .pending_persona
            .question
            .clone()
            .unwrap();
        crate::gate::take_attempted();
        rt.update(|s, tx| {
            let detail = s.data.details.by_agent.get_mut(&id).unwrap();
            let changed = match change {
                "base version" => &mut detail.persona_base_pending,
                "pending version" => &mut detail.persona_pending,
                _ => &mut detail.persona,
            };
            let wire::PersonaSource::Catalog { version, .. } =
                &mut changed.as_mut().unwrap().source
            else {
                unreachable!("the versions in these details come from the catalog");
            };
            *version = "99.0.0".into();
            inline::confirm(s, &question, tx);
        });
        settle(&mut rt, 3);
        assert!(rect_of(&rt, inline::CONFIRM).is_none(), "{change}");
        assert!(crate::gate::take_attempted().is_empty(), "{change}");
        assert!(sent(&calls, Op::CoreAgentSetPersona).is_empty(), "{change}");
    }
}

#[test]
fn details_pending_persona_press_for_a_changed_or_cleared_version_sends_nothing() {
    for clear in [false, true] {
        let (mut rt, id, calls) = waiting(false, true);
        assert!(text(&rt, "Use it now…"));
        press(&mut rt, inline::LINK);
        assert!(text(&rt, "Use the new persona now?"));
        let question = opened(&rt.state, crate::state::FIRST)
            .unwrap()
            .pending_persona
            .question
            .as_ref()
            .unwrap()
            .clone();
        crate::gate::take_attempted();
        // Deliver the old control's press before the next draw has replaced it.
        rt.update(|s, tx| {
            let detail = s.data.details.by_agent.get_mut(&id).unwrap();
            if clear {
                detail.persona = detail.persona_pending.take();
            } else {
                let wire::PersonaSource::Catalog { version, .. } =
                    &mut detail.persona_pending.as_mut().unwrap().source
                else {
                    unreachable!("the recorded selection is from the catalog");
                };
                *version = "3.0.0".into();
            }
            inline::confirm(s, &question, tx);
            assert!(
                opened(s, crate::state::FIRST)
                    .unwrap()
                    .pending_persona
                    .question
                    .is_none()
            );
        });
        settle(&mut rt, 3);
        assert!(!text(&rt, "Use the new persona now?"));
        assert!(
            crate::gate::take_attempted().is_empty(),
            "the stale press must not reach the input gate"
        );
        assert!(sent(&calls, Op::CoreAgentSetPersona).is_empty());
    }
}

#[test]
fn details_pending_persona_refusal_and_lost_answer_are_reported_without_resending() {
    for lost in [false, true] {
        let (mut rt, id, calls) = waiting(false, true);
        let seen = calls.clone();
        rt.update(move |s, _| {
            s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
                if op != Op::CoreAgentSetPersona {
                    return default_reply(&seen, op, params);
                }
                seen.borrow_mut().push((op, params));
                if lost {
                    Ok(b"{}".to_vec())
                } else {
                    Err(scenes::refusal(
                        json!({"code": "hire_in_progress", "message": "Hire in progress."}),
                    ))
                }
            }));
        });
        press(&mut rt, inline::LINK);
        let mut old_read = None;
        rt.update(|s, _| old_read = s.data.details.ask(&id, 91).map(|(read, _)| read));
        let old_read = old_read.expect("the test marked a details read as current");
        press(&mut rt, inline::CONFIRM);
        assert_eq!(
            sent(&calls, Op::CoreAgentSetPersona),
            [json!({
                "agent_id": id,"apply":"now","persona":"@example/persona-notes"
            })]
        );
        let words = if lost {
            rules::UNANSWERED
        } else {
            "This Fonso is still being set up. Try again in a moment."
        };
        assert!(text(&rt, words));
        assert_eq!(rt.state.data.details.current_read(&id, old_read), !lost);
        assert!(text(&rt, "Use it now…"));
    }
}
