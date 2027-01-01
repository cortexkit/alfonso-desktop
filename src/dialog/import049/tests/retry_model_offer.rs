use super::*;
use crate::dialog::import049::scenes::retry_model as sample;

fn waiting(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..120 {
        if ready(rt) {
            return;
        }
        rt.frame(0.05);
    }
    panic!("never reached: {what}");
}

fn version(rt: &mut Runtime<App>, offered: bool) {
    let mut row = sample::recorded()["rows"][1].clone();
    if !offered {
        row["stopped"].as_object_mut().unwrap().remove("retryWith");
    }
    let frame = json!({"kind":"row", "row":row}).to_string();
    let frame = alfonso_core::wire::import_run::notice(frame.as_bytes()).unwrap();
    rt.update(move |s, _| {
        Shown::apply(&mut s.data.import049, |held| held.followed.apply(frame));
    });
}

#[test]
fn import_retry_model_withdrawal_closes_the_menu_and_forgets_the_pick() {
    let (mut rt, sent) = window(Stage::Import, Some(sample::recorded()), Watch::Unknown);
    rt.update(|s, _| {
        let list = crate::dialog::agent_scenes::billed_choices(&[(
            "openai",
            "gpt-6-luna",
            "subscription",
        )]);
        s.data
            .import049
            .models
            .insert("pi".into(), Listing::read(list, false));
    });
    let key = retry_model::key(sample::ROW);
    waiting(&mut rt, "model field", |rt| rect_of(rt, &key).is_some());
    press(&mut rt, &key);
    rt.key(KeyEvent::from(Key::Text("luna".into())));
    settle(&mut rt, 3);
    rt.key(KeyEvent::from(Key::Enter));
    waiting(&mut rt, "chosen model in the row", |rt| {
        rect_of(rt, crate::dialog::model::SEARCH).is_none()
            && rt.elements().iter().any(|e| {
                !e.exiting
                    && e.key.as_deref() == Some(&key)
                    && e.label
                        .as_deref()
                        .is_some_and(|label| label.starts_with("Model, GPT-6 Luna"))
            })
    });
    press(&mut rt, &key);
    waiting(&mut rt, "model picker", |rt| {
        rect_of(rt, crate::dialog::model::SEARCH).is_some()
    });
    version(&mut rt, false);
    waiting(&mut rt, "picker and field gone", |rt| {
        rect_of(rt, crate::dialog::model::SEARCH).is_none() && rect_of(rt, &key).is_none()
    });
    assert!(rect_of(&rt, &row_button_key(sample::ROW)).is_some());
    version(&mut rt, true);
    waiting(&mut rt, "the restored offer has the original model", |rt| {
        rt.elements().iter().any(|e| {
            !e.exiting
                && e.key.as_deref() == Some(&key)
                && e.label
                    .as_deref()
                    .is_some_and(|label| label.starts_with("Model, claude"))
        })
    });
    assert!(sent_of(&sent, Op::CoreImportRetry).is_empty());
}
