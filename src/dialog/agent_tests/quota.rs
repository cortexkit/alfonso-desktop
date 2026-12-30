use super::*;
use alfonso_core::attachments::Staged;
use alfonso_core::wire::outbox::{self, SendState};

const MESSAGE: &str = "own-quota-message";

mod listed;

/// A terminal refusal with fifteen minutes left on the account clock. Only
/// a service that can replace the original message in one operation may send.
fn waiting(guarded: bool) -> (Runtime<App>, String) {
    blocked(guarded, false)
}

fn older_sender() -> (Runtime<App>, String) {
    let (mut rt, agent) = waiting(false);
    rt.update(|s, _| {
        let chat = s.data.chat_of(&agent).unwrap();
        s.data
            .chat_stands_now(&chat, json!({"sender":{"steer":true}}));
    });
    settle(&mut rt, 4);
    (rt, agent)
}

fn blocked(guarded: bool, several: bool) -> (Runtime<App>, String) {
    let (mut rt, agent, _) = window(true, ChangeReply::Applied, StopReply::Partial);
    rt.update(|s, _| {
        s.chat_sends = Some(Vec::new());
        let chat = s.data.chat_of(&agent).unwrap();
        s.data.scene_head(&agent, &chat);
        let now = s.clock.now();
        let picture = Staged {
            name: "example.png".into(),
            mime: "image/png".into(),
            bytes: std::sync::Arc::from([1, 2, 3]),
        };
        let busy = outbox::Stands {
            readable: alfonso_core::wire::transcript::Readable::Ready,
            takes_steer: true,
            in_turn: true,
        };
        let mut sent = outbox::new_sent(
            &agent, &chat, "Please read this".into(), vec![picture.clone()], now, true, Some(busy),
        ).with_runner(Some("broca"));
        sent.id = MESSAGE.into();
        sent.state = SendState::Taken;
        s.data.outbox.sent.push(sent);
        let mut list=json!({"log":"local-quota","asOf":2,"stretches":[{}],"entries":[{
            "id":"chat","kind":"chat","simple":true,"rev":1,"place":"~",
            "content":{"sender":{"retryUnsent":guarded},"activity":{"state":"idle"}}
        },{
            "id":MESSAGE,"kind":"person","state":"refused","simple":true,"rev":2,
            "place":"~001797940800000","atMs":now,
            "content":{"state":"unsent","reason":"error","runnerCode":"account_limit_exhausted","endedAtMs":now,"retryAfterMs":900_000,"text":"Please read this"}
        }]});
        if several {
            let mut later=outbox::new_sent(&agent,&chat,"Now explain it".into(),vec![picture],now,false,Some(busy)).with_runner(Some("broca"));
            later.id="later".into();
            later.state=SendState::Taken;
            // Reverse the local order so the test cannot pass just by
            // dispatching everything at once in outbox order.
            s.data.outbox.sent.insert(0,later);
            let mut row=list["entries"][1].clone();
            row["id"]="later".into();
            row["rev"]=3.into();
            row["place"]="~001797940800001".into();
            row["content"]["text"]="Now explain it".into();
            list["entries"].as_array_mut().unwrap().push(row);
            list["asOf"]=3.into();
        }
        s.data.hold_chat_as(&chat, &serde_json::from_value(list).unwrap(), now);
        s.data.agent_dialogs.calls = Some(Box::new(|op, params| {
            let reply = match op {
                Op::RoutingHeadChoices => agent_scenes::value(agent_scenes::CHOICES)["reply"].clone(),
                Op::CoreRunnerHeadSetModel => json!({"result":{"agent_id":params["agent_id"],"changed":true,"model":params["model"]}}),
                _ => panic!("a model change must not send through {op:?}"),
            };
            Ok(serde_json::to_vec(&reply).unwrap())
        }));
    });
    settle(&mut rt, 4);
    let sent = rt.state.data.outbox.get(MESSAGE).unwrap();
    assert!(
        matches!(sent.state, SendState::TryLater(_)),
        "{:?}",
        sent.state
    );
    assert!(sent.waiting(|| rt.state.clock.now()));
    assert!(rect_of(&rt, &format!("sent-retry-{MESSAGE}")).is_none());
    open_model(&mut rt, &agent);
    person(&mut rt);
    press(&mut rt, Key::Up);
    model_button(
        &rt,
        if guarded {
            "Change model and retry"
        } else {
            "Change model"
        },
    );
    assert!(!find(&rt, CHANGE).disabled);
    (rt, agent)
}

#[test]
fn two_quota_retries_with_files_follow_the_reviewed_chat_order() {
    let (mut rt, _) = blocked(true, true);
    assert!(
        line(
            &rt,
            "Retry 2 unsent messages in order on this model · 2 attachments"
        )
        .is_some()
    );
    if let Some(path) = std::env::var_os("ALFONSO_RETRY_BATCH_PICTURE") {
        let mut renderer = crate::screen_tests::gpu::Pictures::sized(1200, 820);
        renderer.capture(&mut rt);
        rune::render::write_png(
            std::path::Path::new(&path),
            1200,
            820,
            &renderer.capture(&mut rt),
        )
        .unwrap();
    }
    crate::gate::take_authorized();
    press_change(&mut rt, Way::PhysicalKey);
    settle(&mut rt, 5);
    let auth = crate::gate::take_authorized();
    assert_eq!(auth.len(), 1);
    let choice = &auth[0].choice;
    assert!(choice.find(MESSAGE).unwrap() < choice.find("later").unwrap());
    rt.frame(30.);
    let sends = rt.state.chat_sends.as_ref().unwrap();
    assert_eq!(sends.len(), 1, "no second send until the first receipt");
    assert_eq!(sends[0].replacing(), Some(MESSAGE));
    assert_eq!(sends[0].files.len(), 1);
    let id = sends[0].id.clone();
    let receipt = json!({"result":{"ok":true,"clientMessageId":id,"held":true}});
    let delivery = sends[0].recorded_delivery(Ok(serde_json::to_vec(&receipt).unwrap()));
    rt.update(|s, _| s.data.outbox.apply_delivery(&id, delivery));
    settle(&mut rt, 6);
    let sends = rt.state.chat_sends.as_ref().unwrap();
    assert_eq!(sends.len(), 2);
    assert_eq!(sends[1].replacing(), Some("later"));
    assert_eq!(sends[1].text, "Now explain it");
    assert_eq!(sends[1].files.len(), 1);
    assert!(!sends[1].steer);
}

#[test]
fn the_second_retry_cannot_use_an_expired_permission_or_an_ordinary_send() {
    let (mut rt, agent) = blocked(true, true);
    press_change(&mut rt, Way::PhysicalKey);
    settle(&mut rt, 5);
    let [first] = rt.state.chat_sends.as_ref().unwrap().as_slice() else {
        panic!("only the first retry should be sent")
    };
    let id = first.id.clone();
    let receipt = json!({"result":{"ok":true,"clientMessageId":id,"held":true}});
    let delivery = first.recorded_delivery(Ok(serde_json::to_vec(&receipt).unwrap()));
    rt.update(|s, _| {
        let chat = s.data.chat_of(&agent).unwrap();
        s.data
            .chat_stands_now(&chat, json!({"sender":{"retryUnsent":false}}));
        s.data.outbox.apply_delivery(&id, delivery);
    });
    settle(&mut rt, 6);
    assert_eq!(rt.state.chat_sends.as_ref().unwrap().len(), 1);
    let paused = rt
        .state
        .data
        .outbox
        .sent
        .iter()
        .find(|sent| sent.replacing() == Some("later"))
        .unwrap();
    assert_eq!(paused.text, "Now explain it");
    assert!(matches!(paused.state, SendState::Unknown(_)));
}

#[test]
fn a_confirmed_model_change_unlocks_send_again_without_dispatching_on_an_older_service() {
    let (mut rt, _) = older_sender();
    let original = rt.state.data.outbox.get(MESSAGE).unwrap();
    press_on(&mut rt, CHANGE);
    settle(&mut rt, 6);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(rt.state.chat_sends.as_ref().unwrap().is_empty());
    let pending = rt.state.data.outbox.get(MESSAGE).unwrap();
    assert_eq!(pending.files, original.files);
    assert_eq!(pending.text, original.text);
    assert!(
        pending.not_before.is_none(),
        "the old model still prevents retry"
    );
    let retry = format!("sent-retry-{MESSAGE}");
    assert!(rect_of(&rt, &retry).is_some(), "Send again must be visible");
    let_pass(&mut rt, 1.);
    press_on(&mut rt, &retry);
    settle(&mut rt, 3);
    let sent = rt.state.chat_sends.as_ref().unwrap();
    assert_eq!(sent.len(), 1);
    assert_ne!(sent[0].id, MESSAGE);
    assert_eq!(sent[0].text, original.text);
    assert_eq!(sent[0].files, original.files);
}

#[test]
fn a_withdrawn_retry_must_not_release_the_wait_or_take_back_a_message() {
    let (mut rt, agent) = waiting(false);
    press_on(&mut rt, CHANGE);
    settle(&mut rt, 5);
    let original = rt.state.data.outbox.get(MESSAGE).unwrap();
    assert!(
        original.not_before.is_some(),
        "a restricted sender is not an older sender"
    );
    assert!(rt.state.chat_sends.as_ref().unwrap().is_empty());
    rt.update(|s, _| {
        s.data
            .outbox
            .sent
            .iter_mut()
            .find(|sent| sent.id == MESSAGE)
            .unwrap()
            .not_before = None;
    });
    let chat = rt.state.data.chat_of(&agent).unwrap();
    for badges in [
        json!({"sender":{"retryUnsent":false}}),
        json!({"sender":null}),
        json!({"sender":{"retryUnsent":null}}),
    ] {
        rt.update(|s, _| s.data.chat_stands_now(&chat, badges.clone()));
        settle(&mut rt, 4);
        assert!(
            rect_of(&rt, &format!("sent-retry-{MESSAGE}")).is_none(),
            "{badges}"
        );
    }
}

#[test]
fn a_manual_retry_makes_the_same_claim_when_the_service_offers_it() {
    let (mut rt, agent) = older_sender();
    press_on(&mut rt, CHANGE);
    settle(&mut rt, 6);
    rt.update(|s, _| {
        let chat = s.data.chat_of(&agent).unwrap();
        s.data
            .chat_stands_now(&chat, json!({"sender":{"retryUnsent":true}}));
    });
    settle(&mut rt, 4);
    let_pass(&mut rt, 1.);
    crate::gate::take_authorized();
    press_on(&mut rt, &format!("sent-retry-{MESSAGE}"));
    settle(&mut rt, 5);
    let sends = rt.state.chat_sends.as_ref().unwrap();
    assert_eq!(sends.len(), 1);
    assert_eq!(sends[0].replacing(), Some(MESSAGE));
    assert_eq!(sends[0].files.len(), 1);
    assert!(!sends[0].steer);
    let auth = crate::gate::take_authorized();
    assert_eq!(auth.len(), 1);
    assert_eq!(auth[0].kind, "session.retry_unsent");
}

#[test]
fn changing_a_sleeping_fonsos_model_does_not_authorise_a_wake_or_a_message() {
    let (mut rt, agent) = waiting(true);
    rt.update(|s, _| {
        let claim = alfonso_core::model::DndLayer {
            layer: "move_hold".into(),
            until_ms: None,
            held_by: vec![alfonso_core::model::HoldClaim {
                claim: "person".into(),
                until_ms: None,
            }],
        };
        s.data.residences.rows.get_mut(&agent).unwrap().dnd_layers = vec![claim.clone()];
        s.model
            .agents
            .iter_mut()
            .find(|a| a.id == agent)
            .unwrap()
            .dnd = vec![claim];
    });
    settle(&mut rt, 4);
    assert!(rt.state.person_sleeping(&agent));
    model_button(&rt, "Change model");
    crate::gate::take_authorized();
    press_on(&mut rt, CHANGE);
    settle(&mut rt, 5);
    assert!(rt.state.chat_sends.as_ref().unwrap().is_empty());
    let auth = crate::gate::take_authorized();
    assert_eq!(auth.len(), 1);
    assert_eq!(auth[0].kind, "runner_head.set_model");
}

#[test]
fn changing_model_retries_the_reviewed_message_once_after_confirmation() {
    let (mut rt, _) = waiting(true);
    let dir = std::env::temp_dir().join(format!("alfonso-retry-{}", outbox::new_id()));
    std::fs::create_dir(&dir).unwrap();
    rt.update(|s, _| *s.drafts = crate::drafts::DraftsFile::open(Some(&dir)));
    let original = rt.state.data.outbox.get(MESSAGE).unwrap();
    assert!(original.steer);
    if let Some(path) = std::env::var_os("ALFONSO_RETRY_PICTURE") {
        let mut renderer = crate::screen_tests::gpu::Pictures::sized(1200, 820);
        renderer.capture(&mut rt);
        rune::render::write_png(
            std::path::Path::new(&path),
            1200,
            820,
            &renderer.capture(&mut rt),
        )
        .unwrap();
    }
    rt.state.data.agent_dialogs.held_model_replies = Some(Vec::new());
    crate::gate::take_authorized();
    press_on(&mut rt, CHANGE);
    settle(&mut rt, 3);
    assert!(rt.state.chat_sends.as_ref().unwrap().is_empty());
    let auth = crate::gate::take_authorized();
    assert_eq!(auth.len(), 1);
    assert_eq!(auth[0].kind, "runner_head.set_model+session.retry_unsent");
    assert!(auth[0].choice.contains(MESSAGE));
    let inbox = &mut *rt.state.data.agent_dialogs;
    inbox
        .replies
        .extend(inbox.held_model_replies.take().unwrap());
    settle(&mut rt, 8);
    let sends = rt.state.chat_sends.as_ref().unwrap();
    assert_eq!(sends.len(), 1);
    assert_eq!(sends[0].replacing(), Some(MESSAGE));
    assert_ne!(sends[0].id, MESSAGE);
    assert_eq!(sends[0].text, original.text);
    assert_eq!(sends[0].files, original.files);
    assert!(!sends[0].steer);
    let at_dispatch = rt.state.chat_sends_on_disk[0].to_string();
    assert!(at_dispatch.contains(&sends[0].id) && at_dispatch.contains(MESSAGE));
    let saved = crate::drafts::DraftsFile::open(Some(&dir));
    let mut again = outbox::Outbox::default();
    again.restore_kept(&original.agent, &saved.sent()[&original.agent], "closed");
    let recovered = again.get(&sends[0].id).unwrap();
    assert_eq!(recovered.replacing(), Some(MESSAGE));
    assert_eq!(recovered.files, original.files);
    assert_eq!(recovered.replacing_on(), sends[0].replacing_on());
    drop(rt);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_screen_reader_confirms_the_message_as_well_as_the_model() {
    let (mut rt, _) = waiting(true);
    record_checks(&mut rt);
    press_change(&mut rt, Way::ScreenReader);
    assert!(rt.state.chat_sends.as_ref().unwrap().is_empty());
    let asked = summaries(&mut rt);
    assert_eq!(asked.len(), 1);
    assert!(asked[0].0.contains("retry the unsent message"));
    assert!(confirm(&mut rt, 0));
    settle(&mut rt, 8);
    assert_eq!(rt.state.chat_sends.as_ref().unwrap().len(), 1);
}

#[test]
fn lost_permission_or_a_different_model_receipt_never_downgrades_to_enqueue() {
    for mode in [
        "permission",
        "different",
        "unchanged",
        "other-agent",
        "lost",
    ] {
        let (mut rt, agent) = waiting(true);
        rt.state.data.agent_dialogs.held_model_replies = Some(Vec::new());
        press_change(&mut rt, Way::PhysicalKey);
        rt.update(|s, _| {
            let chat = s.data.chat_of(&agent).unwrap();
            if mode == "permission" {
                s.data
                    .chat_stands_now(&chat, json!({"sender":{"modes":["steer"]}}));
            }
            let inbox = &mut *s.data.agent_dialogs;
            let mut replies = inbox.held_model_replies.take().unwrap();
            let [Reply::Changed(_, result)] = replies.as_mut_slice() else {
                panic!("the model change went out")
            };
            match mode {
                "permission" => {}
                "different" => result.as_mut().unwrap().model.provider = "other".into(),
                "unchanged" => result.as_mut().unwrap().changed = false,
                "other-agent" => result.as_mut().unwrap().agent_id = Some("someone-else".into()),
                "lost" => *result = Err(head_model::Refused::Unknown("lost".into())),
                _ => unreachable!(),
            }
            inbox.replies.extend(replies);
        });
        settle(&mut rt, 6);
        assert!(rt.state.chat_sends.as_ref().unwrap().is_empty(), "{mode}");
        assert!(
            rt.state
                .data
                .outbox
                .get(MESSAGE)
                .unwrap()
                .waiting(|| rt.state.clock.now())
        );
    }
}

#[test]
fn deleting_the_message_before_the_model_reply_cancels_the_retry() {
    let (mut rt, _) = waiting(true);
    rt.state.data.agent_dialogs.held_model_replies = Some(Vec::new());
    press_on(&mut rt, CHANGE);
    settle(&mut rt, 3);
    rt.update(|s, _| {
        s.data.outbox.drop_ids(&[MESSAGE.into()]);
        let inbox = &mut *s.data.agent_dialogs;
        let replies = inbox.held_model_replies.take().unwrap();
        assert_eq!(replies.len(), 1);
        inbox.replies.extend(replies);
    });
    settle(&mut rt, 6);
    assert!(rt.state.chat_sends.as_ref().unwrap().is_empty());
    assert!(rt.state.data.outbox.sent.is_empty());
}
