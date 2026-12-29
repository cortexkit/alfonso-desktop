//! A question that a Fonso on a paired computer asked the one it reports to there: the
//! computer that has the chat says who has it, and is asked again once its call ended.

use std::collections::BTreeSet;

use super::*;

const ASK: &str = "ask_hire";

fn sample(text: &str) -> Value {
    json_of(text)["reply"].clone()
}

#[test]
fn a_paired_computer_says_who_has_a_question_that_its_fonso_asked() {
    let mut w = window();
    let agent = w.agent.clone();
    let workshop = computer(&[&agent]);
    let mut page = json_of(include_str!(
        "../../../fixtures/phone-reader-broca-renumber-v1/02-after-newest-page.json"
    ));
    page["result"]["messages"] = json!([{
        "messageId": "m0", "ordinal": 1, "role": "assistant", "createdAtMs": 1_793_749_299_455_i64,
        "network": "no", "parts": [{
            "type": "tool", "tool": "ask", "callId": "call_ask", "callKey": "ck_ask",
            "partIndex": 0, "partKey": "0", "startedAtMs": 2_000, "finishedAtMs": 2_400,
            "input": {"question": "Should I continue?", "options": ["Continue", "Wait"]},
            "inputTruncatedFields": [], "outputBytes": 2,
        }],
    }]);
    let session = json!({"session": remote_home(&agent).1});
    workshop.replace_reply_when("session.transcript_page", session, &bytes(&page));
    let record = json_of(include_str!(
        "../../../fixtures/ask-recipient-v1/record-open.json"
    ));
    workshop.records(&bytes(&json!({"result": {
        "calls": {"ck_ask": {"detail": false, "record": record}}, "loadingWindowMs": 5_000,
    }})));
    let open = include_str!("../../../fixtures/ask-recipient-v1/get-open.json");
    let answered = include_str!("../../../fixtures/ask-recipient-v1/get-answered.json");
    workshop.reply("ask.get", bytes(&sample(open)));
    // An ask is read only once the computer has said which ones wait on the person.
    super::remote_panes::lists_asks(&workshop, &json!({"result": []}));
    let on = (WORKSHOP_BOX, "Workshop");
    w.hold_elsewhere(&agent, &[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))], on);
    // This app's fleet doesn't know the Fonso of the recording, so its name comes from
    // the ask's record.
    w.until("who has the question", |rt| drawn(rt, "Waits for Ada"));
    assert!(drawn(&w.rt, "Asked Ada"));
    w.idle();
    let asked = |computer: &Recorder| {
        let asked = computer.asked().into_iter();
        let asked = asked.filter(|asked| asked.method == "ask.get");
        asked.map(|asked| asked.params).collect::<Vec<_>>()
    };
    let sent = json!({"requestID": ASK, "with_recipient": true});
    let once = std::slice::from_ref(&sent);
    assert_eq!(asked(&workshop), once, "read once, there");
    assert!(asked(&w.here).is_empty());
    let place = |s: &App| s.data.ask_computer(ASK).map(str::to_owned);
    assert_eq!(place(&w.rt.state).as_deref(), Some(WORKSHOP));

    workshop.replace_reply_when("ask.get", json!({}), &bytes(&sample(answered)));
    w.rt.update(|s, _| {
        s.data.ask_calls.over(&BTreeSet::from([ASK.to_owned()]));
    });
    w.until("the answer", |rt| drawn(rt, "Ada answered \u{b7} Continue"));
    assert_eq!(asked(&workshop), [sent.clone(), sent]);
}
