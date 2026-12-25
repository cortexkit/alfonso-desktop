use super::super::super::through::{Reading, take_notice};
use super::*;
use tokio::sync::mpsc;

fn asserted_page(name: &str, map: Value) -> Page {
    page(&edited(name, |body| body["turnSaid"] = map)).unwrap()
}

fn matched(vouch: &str, map: Value) -> Value {
    json!({"claim":"matched", "vouchedFromMessageId":vouch, "turnSaid":map})
}

fn watch(all: &Transcripts, body: &Value) -> mpsc::UnboundedReceiver<Update> {
    let (tx, rx) = mpsc::unbounded_channel();
    let mut claim = held(all).held.clone().unwrap();
    assert_eq!(
        take_notice(
            &mut claim,
            &mut false,
            &key().1,
            &serde_json::to_vec(body).unwrap(),
            &tx
        ),
        Watch::Kept
    );
    rx
}

#[test]
fn omitted_and_malformed_maps_establish_nothing_and_keep_known_answers() {
    let mut all = show(asserted_page(NO_OPT_IN, json!({"m6":false, "absent":true})));
    assert_eq!(held(&all).turn_said("absent"), None);
    let revision = held(&all).content_revision();
    let omitted = json!({"claim":"matched", "vouchedFromMessageId":"m3"});
    for body in [
        omitted,
        matched("m3", json!(null)),
        matched("m3", json!([])),
        matched("m3", json!({"m4":null,"m6":true})),
        matched("m3", json!({"":false,"m6":true})),
    ] {
        let mut updates = watch(&all, &body);
        drain(&mut all, &mut updates);
        assert_eq!(held(&all).turn_said("m6"), Some(false), "{body}");
        assert_eq!(held(&all).turn_said("m4"), None, "{body}");
    }
    assert_eq!(held(&all).content_revision(), revision);
    let fresh = show(asserted_page(NO_OPT_IN, json!({"m4":true,"m6":"false"})));
    assert_eq!(held(&fresh).messages.len(), 4);
    assert_eq!(held(&fresh).turn_said("m4"), None);
}

#[test]
fn covering_answers_learn_only_comparisons_and_rows_actually_carried() {
    let mut all = show(read(NO_OPT_IN));
    let mut marks = watch(&all, &matched("m5", json!({"m4":true,"m6":false})));
    drain(&mut all, &mut marks);
    assert_eq!(held(&all).turn_said("m4"), None);
    assert_eq!(held(&all).turn_said("m6"), Some(false));
    let missed = edited(MISSED, |body| {
        body["vouchedFromMessageId"] = json!("unheld");
        body["turnSaid"] = json!({"m6":true,"m8":false,"unheld":true});
    });
    apply(&mut all, &claim_reply(&missed).unwrap());
    assert_eq!(held(&all).turn_said("m6"), Some(false));
    assert_eq!(held(&all).turn_said("m8"), Some(false));
    assert_eq!(held(&all).turn_said("unheld"), None);

    let floor = Held::of(
        &held(&all).messages[2..],
        Some(&held(&all).held.as_ref().unwrap().version),
    )
    .unwrap();
    all.apply_test(&key(), Update::Held(Some(floor)));
    let diverged = edited(DIVERGED, |body| {
        body["turnSaid"] = json!({"m4":true,"m6":true,"m8":true})
    });
    apply(&mut all, &claim_reply(&diverged).unwrap());
    assert_eq!(held(&all).turn_said("m4"), None);
    assert_eq!(held(&all).turn_said("m6"), Some(true));
    assert_eq!(held(&all).turn_said("m8"), Some(true));

    let replacement = edited(REPLACED, |body| {
        body["turnSaid"] = json!({"m4":false,"m8":true})
    });
    apply(&mut all, &claim_reply(&replacement).unwrap());
    assert_eq!(held(&all).turn_said("m4"), Some(false));
    assert_eq!(held(&all).turn_said("m6"), None);
    assert_eq!(held(&all).turn_said("m8"), None);
}

#[test]
fn older_pages_only_supply_answers_for_admitted_rows_in_the_same_history() {
    let mut all = show(read(NEWEST));
    let earlier = asserted_page(EARLIER, json!({"m2":true,"m6":true}));
    all.apply_test(&key(), Update::Older(earlier.clone()));
    assert_eq!(held(&all).turn_said("m2"), Some(true));
    assert_eq!(held(&all).turn_said("m6"), None);

    let mut all = show(read(NEWEST));
    let mut earlier = earlier;
    earlier.version = Some("other-version".into());
    all.apply_test(&key(), Update::Older(earlier));
    assert!(ids(&all).contains(&"m2"));
    assert_eq!(held(&all).turn_said("m2"), None);
}

#[test]
fn replacement_version_change_and_another_chat_do_not_inherit_answers() {
    let initial = || show(asserted_page(NO_OPT_IN, json!({"m4":true,"m6":false})));
    let mut all = initial();
    let other = (key().0, "alfonso:other".into());
    all.apply_test(&other, Update::Page(read(NO_OPT_IN)));
    assert_eq!(all.of(&other).unwrap().turn_said("m6"), None);

    let mut replacement = reply(REPLACED);
    replacement.outcome = Outcome::OutsideWindow;
    replacement.version = held(&all).held.as_ref().map(|held| held.version.clone());
    apply(&mut all, &replacement);
    assert!(ids(&all).contains(&"m6"));
    assert_eq!(held(&all).turn_said("m6"), None);

    let mut all = initial();
    let changed = json!({"claim":"matched", "vouchedFromMessageId":"m3", "version":"different"});
    let mut updates = watch(&all, &changed);
    drain(&mut all, &mut updates);
    assert!(ids(&all).contains(&"m6"));
    assert_eq!(held(&all).turn_said("m6"), None);
}

#[test]
fn a_rewritten_method_removes_the_old_answer_without_affecting_siblings() {
    let rewritten = edited(NO_OPT_IN, |body| {
        body["messages"][3]["replyMethod"] = json!("text");
    });
    let recorded = page(&rewritten).unwrap().messages.pop().unwrap();
    assert_eq!(recorded.message_id, "m6");
    for update in [
        Update::Rewritten(vec![recorded.clone()]),
        Update::Turns(vec![recorded]),
    ] {
        let mut all = show(asserted_page(NO_OPT_IN, json!({"m4":true,"m6":false})));
        all.apply_test(&key(), update);
        assert_eq!(
            held(&all).messages.last().unwrap().reply_method,
            ReplyMethod::Text
        );
        assert_eq!(held(&all).turn_said("m6"), None);
        assert_eq!(held(&all).turn_said("m4"), Some(true));

        let previous = read(NO_OPT_IN).messages.pop().unwrap();
        all.apply_test(&key(), Update::Turns(vec![previous]));
        assert_eq!(held(&all).turn_said("m6"), None);
    }
}

#[test]
fn a_cut_rejects_late_rows_and_does_not_guess_coverage_on_a_missing_vouch() {
    let page = page(&edited(NEWEST, |body| {
        body["messages"] = Value::Array((1..=401).map(|id| {
            json!({"messageId":format!("m{id}"),"ordinal":id,"role":"assistant","parts":[]})
        }).collect());
        body["turnSaid"] = json!({"m2":true,"m401":false});
    }))
    .unwrap();
    let mut all = show(page);
    assert_eq!(held(&all).turn_said("m2"), Some(true));
    let mut missing_vouch = watch(&all, &matched("m2", json!({"m400":true})));
    let mut with_cut_row = matched("m399", json!({"m400":true,"m2":false}));
    with_cut_row["newTurns"] =
        json!([{"messageId":"m2","ordinal":2,"role":"assistant","parts":[]}]);
    let mut with_cut_row = watch(&all, &with_cut_row);
    all.release(&key()).unwrap();
    assert_eq!(held(&all).messages.len(), 300);
    assert_eq!(held(&all).turn_said("m401"), Some(false));
    assert_eq!(held(&all).turn_said("m2"), None);
    drain(&mut all, &mut missing_vouch);
    assert_eq!(held(&all).turn_said("m400"), None);
    drain(&mut all, &mut with_cut_row);
    assert_eq!(held(&all).turn_said("m400"), None);
    assert_eq!(held(&all).turn_said("m2"), None);
    assert!(!ids(&all).contains(&"m2"));
}

#[tokio::test]
async fn a_watch_from_an_obsolete_follow_cannot_attribute_the_held_rows() {
    let mut all = show(read(NO_OPT_IN));
    let mut old = watch(&all, &matched("m3", json!({"m6":true})));
    let (shown, _) = tokio::sync::watch::channel(true);
    let task = tokio::spawn(std::future::pending::<()>());
    assert_ne!(
        all.begin_follow(&key(), Reading::new(task.abort_handle(), shown, None)),
        0
    );
    while let Ok(update) = old.try_recv() {
        all.apply_update(&key(), 0, update);
    }
    assert_eq!(held(&all).turn_said("m6"), None);
    all.forget(&key());
    assert!(task.await.unwrap_err().is_cancelled());
}
