//! A form can reopen under the same id. The watch and the reply to
//! Send answers take different routes back to the window.

use super::*;

fn form_pending() -> (Runtime<App>, Shared, String, Pending) {
    let (mut rt, wire) = live(AskScene::Form, vec![]);
    let id = opened(&rt).unwrap();
    let records: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/ask-form-v1.1/records.json"
    ))
    .unwrap();
    let mut second = records["two_round_open_get"].clone();
    second["requestID"] = Value::from(id.as_str());
    let mut first = second.clone();
    first["round"] = Value::from(1);
    first["revision"] = Value::from(1);
    first["rounds"] =
        serde_json::json!([{"round": 1, "questions": second["rounds"][0]["questions"]}]);
    first.as_object_mut().unwrap().remove("revisions");
    let read = |record| {
        let body = serde_json::to_vec(&serde_json::json!({"result":[record]})).unwrap();
        let (mut rows, errors) = asks::pending(&body).unwrap();
        assert!(errors.is_empty());
        let mut row = rows.pop().unwrap();
        let original = rt.state.data.asks.listed_on(None, &id).unwrap();
        row.ask.agent.clone_from(&original.ask.agent);
        row.asker_agent.clone_from(&original.asker_agent);
        row
    };
    let first = read(first);
    let second = read(second);
    list(&mut rt, first);
    settle(&mut rt, 3);
    write(&mut rt, "form/codename", "Lighthouse");
    physical_chord(&mut rt);
    assert_eq!(sent(&wire).len(), 1);
    assert_eq!(sent(&wire)[0]["expectedRevision"], 1);
    assert_eq!(sent(&wire)[0]["answers"]["codename"], "Lighthouse");
    (rt, wire, id, second)
}

fn list(rt: &mut Runtime<App>, row: Pending) {
    rt.update(move |s, _| {
        let ask = row.ask.clone();
        s.data.asks.apply(Update::All {
            rows: vec![row],
            at: None,
        });
        s.model.asks.retain(|held| held.id != ask.id);
        if s.data.asks.waiting().iter().any(|r| r.ask.id == ask.id) {
            s.model.asks.push(ask);
        }
    });
}

fn recorded(rt: &mut Runtime<App>, wire: &Shared) {
    let (sent, send) = wire.borrow_mut().held.take().unwrap();
    rt.update(move |s, _| {
        s.data.ask_replies.push(AskReply {
            sent,
            send,
            result: Ok(None),
        })
    });
    settle(rt, 3);
}

fn assert_follow_up(rt: &Runtime<App>, id: &str) {
    let ask = rt
        .state
        .model
        .asks
        .iter()
        .find(|ask| ask.id == id)
        .expect("the follow-up disappeared");
    assert_eq!(ask.form.as_ref().unwrap().revision, 2);
    assert!(!rt.state.data.asks.over(id));
    assert!(
        rt.state
            .data
            .asks
            .waiting()
            .iter()
            .any(|r| r.ask.id == id && r.revision == 2)
    );
}

#[test]
fn the_follow_up_is_still_available_when_it_beats_the_first_receipt() {
    let (mut rt, wire, id, second) = form_pending();
    list(&mut rt, second);
    settle(&mut rt, 3);
    assert_follow_up(&rt, &id);
    recorded(&mut rt, &wire);
    assert_follow_up(&rt, &id);
    assert_eq!(sent(&wire).len(), 1);
    assert_eq!(opened(&rt).as_deref(), Some(id.as_str()));
    write(&mut rt, "form/beta_seats", "123");
    physical_chord(&mut rt);
    assert_eq!(sent(&wire).len(), 2);
    assert_eq!(sent(&wire)[1]["expectedRevision"], 2);
    assert_eq!(sent(&wire)[1]["answers"]["beta_seats"], 123);
}

#[test]
fn a_full_read_can_reopen_a_form_without_an_intermediate_empty_list() {
    let (mut rt, wire, id, second) = form_pending();
    recorded(&mut rt, &wire);
    assert!(rt.state.data.asks.over(&id));
    list(&mut rt, second);
    assert_follow_up(&rt, &id);
    assert_eq!(sent(&wire).len(), 1);
}
