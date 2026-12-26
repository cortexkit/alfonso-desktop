use std::sync::{Arc, Mutex};

use alfonso_core::gate::Operation;
use alfonso_core::panes::catalog::ask_for_access::OFF;
use rune::accesskit::Action as Access;
use rune::{Key, KeyEvent, Mods};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{click, rect_of, shows, wait, window};
use crate::panes::catalog::connection_scenes::{ACCESS_OFF, ACCESS_ON};
use crate::source::connections::answer_held_for_test;

const SET: &str = "connections.ask_for_access.set";
const OVERVIEW: &str = "connections.overview";
const CONNECTION: &str = "plugin-cortexkit__cloudflare";

#[test]
fn ask_for_access_pointer_and_keyboard_send_once_and_wait_for_confirmation() {
    for (keyboard, lose_reply) in [(false, false), (true, true)] {
        let (mut rt, pane) = window("catalog-ask-for-access-on", |_| {});
        let requests = Arc::new(Mutex::new(Vec::new()));
        let refreshes = Arc::new(Mutex::new(0));
        let writes = requests.clone();
        let reads = refreshes.clone();
        rt.update(move |s, _| {
            s.data.connections.calls = Some(Arc::new(move |request| {
                let body: Value = serde_json::from_slice(&request.2).unwrap();
                match body["method"].as_str().unwrap() {
                    SET => {
                        writes.lock().unwrap().push(body);
                        None
                    }
                    OVERVIEW if writes.lock().unwrap().is_empty() => Some(Ok(ACCESS_ON.to_vec())),
                    OVERVIEW => {
                        *reads.lock().unwrap() += 1;
                        None
                    }
                    other => panic!("unexpected call {other}"),
                }
            }));
        });
        let control = format!("catalog-{pane}-ask-for-access");
        let _ = crate::gate::take_authorized();
        if keyboard {
            assert!(rt.accessibility_action(&control, Access::Focus, None));
            rt.frame(0.);
            rt.key(KeyEvent {
                key: Key::Text(" ".into()),
                mods: Mods::default(),
            });
        } else {
            let rect = rect_of(&rt, &control).expect("ask for access switch");
            click(&mut rt, rect);
        }
        wait(&mut rt, "one request was sent", |_| {
            !requests.lock().unwrap().is_empty()
        });
        assert_eq!(
            crate::gate::take_authorized(),
            [Operation {
                kind: SET,
                target: CONNECTION.into(),
                choice: "false".into(),
            }]
        );
        assert!(
            !shows(&rt, OFF),
            "press alone did not turn the preference off"
        );
        rt.update(move |s, _| {
            let reply = if lose_reply {
                Err(CallError::OutcomeUnknown(Box::new(std::io::Error::other(
                    "answer lost",
                ))))
            } else {
                Ok(serde_json::to_vec(
                    &json!({"result": {"connection_id": CONNECTION, "ask_for_access": false}}),
                )
                .unwrap())
            };
            assert!(answer_held_for_test(s, SET, reply));
        });
        wait(&mut rt, "the next overview was requested", |_| {
            *refreshes.lock().unwrap() > 0
        });
        assert_eq!(
            shows(&rt, OFF),
            !lose_reply,
            "only the confirmed answer changes the switch before the overview"
        );
        rt.update(|s, _| assert!(answer_held_for_test(s, OVERVIEW, Ok(ACCESS_OFF.to_vec()))));
        wait(
            &mut rt,
            "the overview confirms the preference is off",
            |rt| shows(rt, OFF),
        );
        assert_eq!(
            *requests.lock().unwrap(),
            [json!({"method": SET, "params": {"connection_id": CONNECTION, "on": false}})]
        );
    }
}

#[test]
fn ask_for_access_opens_a_known_card_and_drops_the_button_when_it_leaves() {
    let (mut rt, pane) = window("catalog-ask-for-access-open", |_| {});
    let key = format!("catalog-{pane}-open-access-card");
    assert!(shows(&rt, "Waits for your answer: workers:write"));
    let rect = rect_of(&rt, &key).expect("the waiting card can be opened");
    click(&mut rt, rect);
    wait(&mut rt, "the approval card opened", |rt| {
        rt.state.windows.first().dialog.is_some()
    });

    let (mut rt, _) = window("catalog-ask-for-access-open", |_| {});
    rt.update(|s, _| {
        s.data
            .approvals
            .apply(alfonso_core::wire::consent::Update::All(Vec::new()));
        s.model.asks.retain(|ask| ask.id != "el_1");
    });
    wait(&mut rt, "the closed card can no longer be opened", |rt| {
        rect_of(rt, &key).is_none()
    });
    assert!(shows(&rt, "Waits for your answer: workers:write"));
}
