use alfonso_core::wire::residence::{Update, notice_for_tests};
use rune::Runtime;
use serde_json::{Value, json};

use super::{rect_of, settle, window_of};
use crate::chat::served::Served;
use crate::{start_scenes as scenes, state::App};

fn watch(s: &mut App, kind: &str, row: Value) {
    let update = json!({"kind":kind,"cursor":"after","final":true,"agents":[row]});
    s.data.apply_residences(Update::Notice(notice_for_tests(
        update.to_string().as_bytes(),
    )));
}

fn text_is_visible(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|el| !el.exiting && el.visible[3] > 0. && el.text.as_deref() == Some(words))
}

#[test]
fn chat_start_status_keeps_the_ask_count_in_the_rail() {
    let mut rt = window_of((1440., 900.));
    let mut id = String::new();
    rt.update(|s, _| {
        id = scenes::prepare(s, "Cedar").unwrap();
        *s.windows.first_mut().rail_open = true;
        s.model.asks.retain(|ask| ask.agent != id);
        s.model.asks.push(
            serde_json::from_value(json!({
                "id":"cedar-ask", "agent":id, "kind":"ask", "at":1,
                "q":"Which folder should I use?", "options":[]
            }))
            .unwrap(),
        );
        watch(
            s,
            "resync",
            json!({
                "agentId":id, "activity":"idle", "pendingAskCount":1,
                "status":scenes::permanent()
            }),
        );
    });
    let row = format!("rail-{id}");
    let shows_both = |rt: &Runtime<App>| {
        let Some([x, y, w, h]) = rect_of(rt, &row) else {
            return false;
        };
        let elements = rt.elements();
        ["Didn't start", "1"].into_iter().all(|words| {
            elements.iter().any(|el| {
                let [left, top, width, height] = el.visible;
                !el.exiting
                    && width > 0.
                    && height > 0.
                    && el.text.as_deref() == Some(words)
                    && left >= x
                    && top >= y
                    && left + width <= x + w
                    && top + height <= y + h
            })
        })
    };
    for _ in 0..20 {
        rt.frame(1. / 60.);
        if shows_both(&rt) {
            return;
        }
    }
    assert!(
        shows_both(&rt),
        "Cedar's row must show both the start failure and the one ask"
    );
}

#[test]
fn chat_start_status_keeps_existing_messages_above_the_notice() {
    let mut rt = window_of((1440., 900.));
    let old = "Please read these notes.";
    let headline = "Cedar's chat didn't start";
    rt.update(|s, _| {
        let id = scenes::prepare(s, "Cedar").unwrap();
        let mut row = serde_json::from_str::<Value>(scenes::FLEET).unwrap()["agents"][0].clone();
        let session = row["residence"]["session"].as_str().unwrap();
        let chat = ("opencode2".to_owned(), session.to_owned());
        let page = json!({"messages": [{"messageId": "earlier", "ordinal": 1, "role": "user",
            "parts": [{"type": "text", "text": old}]}]});
        Served::new(s, &id, &chat, &page);
        row["agentId"] = json!(id);
        watch(s, "resync", row);
    });
    settle(&mut rt, 3);
    let y = |words| {
        rt.elements()
            .into_iter()
            .find(|el| !el.exiting && el.visible[3] > 0. && el.text.as_deref() == Some(words))
            .map(|el| el.visible[1])
    };
    assert!(
        y(old).unwrap() < y(headline).unwrap(),
        "the notice belongs below the messages"
    );
    assert!(
        !rt.elements()
            .iter()
            .any(|el| !el.exiting && el.role == "button" && el.label.as_deref() == Some("Retire…"))
    );
}

#[test]
fn chat_start_status_follows_the_watch_in_chat_rail_fleet_and_details() {
    let mut rt = window_of((1440., 900.));
    let mut id = String::new();
    let headline = "Cedar's chat didn't start";
    rt.update(|s, _| {
        id = scenes::prepare(s, "Cedar").unwrap();
        *s.windows.first_mut().rail_open = true;
        let record: Value = serde_json::from_str(scenes::DETAILS).unwrap();
        let (detail, _) =
            alfonso_core::wire::details::details(record["reply"].to_string().as_bytes()).unwrap();
        s.data.details.by_agent.insert(id.clone(), detail);
        watch(
            s,
            "resync",
            json!({"agentId":id,"activity":"idle","status":scenes::permanent()}),
        );
    });
    settle(&mut rt, 3);
    assert!(
        text_is_visible(&rt, headline),
        "chat should show the start failure"
    );
    assert!(text_is_visible(
        &rt,
        "The start folder no longer exists. Retire this Fonso and hire it again."
    ));
    assert!(rt.elements().iter().any(|el| !el.exiting
        && el.role == "option"
        && el.label.as_deref() == Some("Cedar, Didn't start")));
    let retire = rt
        .elements()
        .into_iter()
        .find(|el| !el.exiting && el.role == "button" && el.label.as_deref() == Some("Retire…"))
        .unwrap();
    assert!(rt.accessibility_action(&retire.key.unwrap(), rune::accesskit::Action::Click, None));
    settle(&mut rt, 3);
    assert!(text_is_visible(
        &rt,
        &alfonso_core::panes::details_dialog::question("Cedar")
    ));

    rt.update(|s, tx| {
        s.close_dialog(tx.window_key());
        crate::dialog::details::open(s, &id, tx);
    });
    settle(&mut rt, 3);
    assert!(text_is_visible(
        &rt,
        "Couldn't start its chat: the start folder no longer exists. Retire this Fonso and hire it again."
    ));
    rt.update(|s, _| watch(s, "changes", json!({"agentId":id,"status":null})));
    settle(&mut rt, 3);
    assert!(
        !rt.elements()
            .iter()
            .any(|el| !el.exiting && el.key.as_deref() == Some("details-chat-start")),
        "a cleared fleet status must not fall back to stale details"
    );
    assert!(!text_is_visible(&rt, headline));

    rt.update(|s, tx| {
        s.close_dialog(tx.window_key());
        s.open_view("Fleet", tx);
        watch(
            s,
            "changes",
            json!({"agentId":id,"status":scenes::pending()}),
        );
    });
    settle(&mut rt, 3);
    assert!(rt.elements().iter().any(|el| !el.exiting
        && el.role == "button"
        && el.label.as_deref() == Some("Cedar, Starting…")));
    rt.update(|s, _| watch(s, "changes", json!({"agentId":id,"status":null})));
    settle(&mut rt, 3);
    assert!(!text_is_visible(&rt, "Starting…"));
}

/// The card a Fonso waits for opens from its chat, and only while that card
/// is one of those that wait here.
#[test]
fn chat_start_status_opens_the_card_the_fonso_waits_for() {
    let mut rt = window_of((1440., 900.));
    let mut id = String::new();
    let mut card = String::new();
    let says = |rt: &Runtime<App>, words: &str| {
        rt.elements()
            .into_iter()
            .find(|el| !el.exiting && el.role == "button" && el.label.as_deref() == Some(words))
    };
    rt.update(|s, _| {
        id = scenes::prepare(s, "Cedar").unwrap();
        card = s.model.asks[0].id.clone();
        let status = scenes::needs_permission("el_of_another_computer");
        watch(
            s,
            "resync",
            json!({"agentId":id,"activity":"idle","status":status}),
        );
    });
    settle(&mut rt, 3);
    assert!(text_is_visible(&rt, "Cedar waits for a permission"));
    assert!(says(&rt, "Open the card").is_none(), "it isn't held here");

    rt.update(|s, _| {
        let status = scenes::needs_permission(&card);
        watch(s, "changes", json!({"agentId":id,"status":status}));
    });
    settle(&mut rt, 3);
    let button = says(&rt, "Open the card").expect("the card's button");
    assert!(rt.accessibility_action(&button.key.unwrap(), rune::accesskit::Action::Click, None));
    settle(&mut rt, 3);
    let window = rt.state.windows.first();
    assert!(matches!(
        window.dialog.as_ref(),
        Some(crate::dialog::Dialog::Ask(opened)) if opened.id == card
    ));
}
