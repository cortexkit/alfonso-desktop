use super::*;

const PHOTO: &str = "phone-photo";
const CAPTION: &str = "Please look at the photo from my phone.";
const BUTTON: &str = "sent-retry-phone-photo";
const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        rt.frame(0.);
        if ready(rt) {
            return;
        }
        assert!(std::time::Instant::now() < deadline, "never saw {what}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn photo() -> Value {
    json!({
        "id": PHOTO, "kind": "person", "state": "refused", "simple": true,
        "rev": 2, "place": "~001797940800000",
        "content": {
            "state": "unsent", "reason": "error", "runnerCode": "account_limit_exhausted",
            "text": CAPTION,
            "parts": [
                {"type": "text", "text": CAPTION, "partIndex": 0},
                {"type": "file", "filename": "phone.png", "mime": "image/png", "partIndex": 1,
                 "width": 360, "height": 240, "sha256": DIGEST}
            ]
        }
    })
}

fn listed(row: Value, sender: Value) -> (Runtime<App>, String) {
    let (mut rt, agent, _) = window(true, ChangeReply::Applied, StopReply::Partial);
    rt.update(|s, _| {
        s.chat_sends = Some(Vec::new());
        let chat = s.data.chat_of(&agent).unwrap();
        s.data.scene_head(&agent, &chat);
        let page = json!({"log":"phone-photo", "asOf":2, "stretches":[{}], "entries":[{
            "id":"chat", "kind":"chat", "simple":true, "rev":1, "place":"~",
            "content":{"sender":sender, "activity":{"state":"idle"}}
        }, row]});
        s.data.hold_chat_as(
            &chat,
            &serde_json::from_value(page).unwrap(),
            s.app_clock_ms(),
        );
    });
    until(&mut rt, "the phone caption", |rt| {
        line(rt, CAPTION).is_some()
    });
    (rt, agent)
}

#[test]
fn a_photo_refused_on_the_phone_can_be_retried_here() {
    let (mut rt, _) = listed(photo(), json!({"retryUnsent":true}));
    until(&mut rt, "Send again", |rt| rect_of(rt, BUTTON).is_some());
    if let Some(path) = std::env::var_os("ALFONSO_RETRY_PHONE_PICTURE") {
        rt.update(|s, _| {
            crate::chat::files::scene_stored_picture(
                s,
                DIGEST,
                crate::chat::scenes::map_png(360, 240, 0),
            );
        });
        settle(&mut rt, 3);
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
    person(&mut rt);
    let_pass(&mut rt, 1.);
    crate::gate::take_authorized();
    press_on(&mut rt, BUTTON);
    until(&mut rt, "the one guarded retry", |rt| sends(rt).len() == 1);
    let sends = rt.state.chat_sends.as_ref().unwrap();
    assert_eq!(sends.len(), 1);
    assert_eq!(sends[0].replacing(), Some(PHOTO));
    assert!(sends[0].text.is_empty() && sends[0].files.is_empty());
    assert_eq!(
        crate::gate::take_authorized()[0].kind,
        "session.retry_unsent"
    );
    assert!(line(&rt, CAPTION).is_some());
    assert!(rect_of(&rt, BUTTON).is_none());
}

fn sends(rt: &Runtime<App>) -> &[outbox::Sent] {
    rt.state.chat_sends.as_deref().unwrap()
}

#[test]
fn listed_photo_retry_agrees_with_the_shared_refusal_and_current_sender() {
    for (state, reason, sender, offers) in [
        ("refused", "error", json!({"retryUnsent":true}), true),
        ("refused", "error", json!({"retryUnsent":false}), false),
        ("refused", "error", json!({"steer":true}), false),
        ("refused", "error", Value::Null, false),
        (
            "refused",
            "host_refused",
            json!({"retryUnsent":true}),
            false,
        ),
        ("unknown", "error", json!({"retryUnsent":true}), false),
    ] {
        let mut row = photo();
        row["state"] = state.into();
        row["content"]["reason"] = reason.into();
        row["content"].as_object_mut().unwrap().remove("runnerCode");
        let (mut rt, _) = listed(row, sender);
        assert_eq!(rect_of(&rt, BUTTON).is_some(), offers, "{state}/{reason}");
        if offers {
            person(&mut rt);
            let_pass(&mut rt, 1.);
            press_on(&mut rt, BUTTON);
            until(&mut rt, "the non-quota retry", |rt| sends(rt).len() == 1);
            assert_eq!(sends(&rt)[0].replacing(), Some(PHOTO));
        } else {
            assert!(sends(&rt).is_empty());
        }
    }
}

#[test]
fn a_press_after_missing_readback_repeats_the_same_listed_photo_retry() {
    let (mut rt, _) = listed(photo(), json!({"retryUnsent":true}));
    person(&mut rt);
    let_pass(&mut rt, 1.);
    press_on(&mut rt, BUTTON);
    until(&mut rt, "the first retry", |rt| sends(rt).len() == 1);
    let sent = sends(&rt)[0].clone();
    let lost = sent.recorded_delivery(Ok(b"{}".to_vec()));
    rt.update(|s, _| s.data.outbox.apply_delivery(&sent.id, lost));
    let mut read = alfonso_chat::list::shared::Held::new();
    read.opened(
        &serde_json::from_value(json!({
            "log":"phone-photo", "asOf": 2, "stretches": [{}], "entries": [photo()]
        }))
        .unwrap(),
    );
    rt.update(|s, _| {
        let ids = [sent.id.clone()];
        s.data.outbox.asked(&ids);
        assert!(s.data.outbox.confirm_missing_listed_retries(&ids, &read));
        s.data.outbox.answered(&ids);
    });
    until(&mut rt, "Send again after readback", |rt| {
        rect_of(rt, BUTTON).is_some()
    });
    assert_eq!(sends(&rt).len(), 1, "readback never sends by itself");
    let_pass(&mut rt, 1.);
    press_on(&mut rt, BUTTON);
    until(&mut rt, "the second press", |rt| sends(rt).len() == 2);
    assert_eq!(sends(&rt)[1].id, sent.id);
    assert_eq!(sends(&rt)[1].replacing(), Some(PHOTO));
    assert!(sends(&rt)[1].text.is_empty() && sends(&rt)[1].files.is_empty());
}

#[test]
fn a_lost_listed_photo_retry_that_arrived_never_creates_a_second_row_or_send() {
    let (mut rt, agent) = listed(photo(), json!({"retryUnsent":true}));
    person(&mut rt);
    let_pass(&mut rt, 1.);
    let stale = find(&rt, BUTTON).rect;
    press_on(&mut rt, BUTTON);
    until(&mut rt, "the first retry", |rt| sends(rt).len() == 1);
    let pending = sends(&rt)[0].clone();
    let id = pending.id.clone();
    click(&mut rt, stale);
    assert_eq!(sends(&rt).len(), 1, "a press in flight does nothing");
    let lost = pending.recorded_delivery(Ok(b"{}".to_vec()));
    rt.update(|s, _| s.data.outbox.apply_delivery(&id, lost));
    until(&mut rt, "the lost answer", |rt| {
        rt.state
            .data
            .outbox
            .get(&id)
            .is_some_and(|sent| matches!(sent.state, SendState::Unknown(_)))
    });
    click(&mut rt, stale);
    assert_eq!(sends(&rt).len(), 1, "a press before readback does nothing");
    assert!(rect_of(&rt, BUTTON).is_none());
    assert!(line(&rt, CAPTION).is_some());

    let mut arrived = photo();
    arrived["id"] = id.clone().into();
    arrived["message"] = "stored-photo".into();
    arrived["rev"] = 3.into();
    arrived.as_object_mut().unwrap().remove("state");
    for key in ["state", "reason", "runnerCode"] {
        arrived["content"].as_object_mut().unwrap().remove(key);
    }
    let file = arrived["content"]["parts"][1].clone();
    rt.update(|s, _| {
        let chat = s.data.chat_of(&agent).unwrap();
        let page = json!({"log":"phone-photo-readback", "asOf":3, "stretches":[{}], "entries":[{
            "id":"chat", "kind":"chat", "simple":true, "rev":1, "place":"~",
            "content":{"sender":{"retryUnsent":true}, "activity":{"state":"idle"}}
        }, arrived]});
        s.data.hold_chat_as(
            &chat,
            &serde_json::from_value(page).unwrap(),
            s.app_clock_ms(),
        );
    });
    until(&mut rt, "the stored retry", |rt| {
        rt.state.data.outbox.get(&id).is_none()
    });
    let chat = rt.state.data.chat_of(&agent).unwrap();
    let held = rt.state.data.held_chat_list(&chat).unwrap().held();
    assert!(held.entry(PHOTO).is_none());
    assert_eq!(held.entry(&id).unwrap().content["parts"][1], file);
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| !e.exiting && e.text.as_deref() == Some(CAPTION))
            .count(),
        1
    );
    click(&mut rt, stale);
    assert_eq!(sends(&rt).len(), 1);
}
