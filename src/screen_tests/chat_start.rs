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

/// How many message boxes stand under the chat of `agent`.
fn boxes(rt: &Runtime<App>, agent: &str) -> usize {
    let chat = crate::chat::chat_ref::ChatRef::Agent(agent);
    (0..100)
        .filter(|pane| {
            let key = crate::chat::composer::chat_words_key(*pane, chat);
            rect_of(rt, &key).is_some()
        })
        .count()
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
        ["Didn\u{2019}t start", "1"].into_iter().all(|words| {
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
    let headline = "Cedar\u{2019}s chat didn\u{2019}t start";
    let mut id = String::new();
    rt.update(|s, _| {
        id = scenes::prepare(s, "Cedar").unwrap();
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
    let y = |rt: &Runtime<App>, words: &str| {
        rt.elements()
            .into_iter()
            .find(|el| !el.exiting && el.visible[3] > 0. && el.text.as_deref() == Some(words))
            .map(|el| el.visible[1])
    };
    assert!(
        y(&rt, old).unwrap() < y(&rt, headline).unwrap(),
        "the notice belongs below the messages"
    );
    let retires = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .any(|el| !el.exiting && el.role == "button" && el.label.as_deref() == Some("Retire…"))
    };
    assert!(!retires(&rt));
    // Nothing tries again, but a chat with messages did start once: it keeps
    // its message box, and retiring it isn't what is left.
    rt.update(|s, _| {
        watch(
            s,
            "changes",
            json!({"agentId":id,"status":scenes::permanent()}),
        );
    });
    settle(&mut rt, 3);
    assert!(y(&rt, headline).is_some() && !retires(&rt));
    assert_eq!(boxes(&rt, &id), 1);
}

#[test]
fn chat_start_status_follows_the_watch_in_chat_rail_fleet_and_details() {
    let mut rt = window_of((1440., 900.));
    let mut id = String::new();
    let headline = "Cedar\u{2019}s chat didn\u{2019}t start";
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
        && el.label.as_deref() == Some("Cedar, Didn\u{2019}t start")));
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

/// Nothing can be sent to a chat that never starts, so no message box offers
/// to. While it may still start, the box is there.
#[test]
fn chat_start_status_leaves_no_message_box_once_it_never_starts() {
    let mut rt = window_of((1440., 900.));
    let mut id = String::new();
    rt.update(|s, _| {
        id = scenes::prepare(s, "Cedar").unwrap();
        let status = scenes::pending();
        watch(
            s,
            "resync",
            json!({"agentId":id,"activity":"idle","status":status}),
        );
    });
    settle(&mut rt, 3);
    assert_eq!(
        boxes(&rt, &id),
        1,
        "a chat that may still start has its box"
    );

    rt.update(|s, _| {
        let status = scenes::permanent();
        watch(s, "changes", json!({"agentId":id,"status":status}));
    });
    settle(&mut rt, 3);
    assert!(text_is_visible(
        &rt,
        "Cedar\u{2019}s chat didn\u{2019}t start"
    ));
    assert_eq!(boxes(&rt, &id), 0, "nothing can be sent to it");
}

#[test]
fn chat_start_status_keeps_retirement_off_a_replaced_computer() {
    let mut rt = window_of((1440., 900.));
    let mut id = String::new();
    let words = "The computer was replaced by another one, and messages are answered there.";
    rt.update(|s, _| {
        id = scenes::prepare(s, "Cedar").unwrap();
        scenes::in_a_project(s, &id);
        watch(
            s,
            "resync",
            json!({"agentId":id,"activity":"idle","status":{
                "state":"failed","code":"computer_replaced","text":words,"retrying":false,
                "causes":[{"code":"fonso_admission_wait","values":{"reason":"computer_replaced"}}]
            }}),
        );
    });
    settle(&mut rt, 3);
    assert!(text_is_visible(&rt, words));
    let has_box = |rt: &Runtime<App>| {
        let chat = crate::chat::chat_ref::ChatRef::Agent(&id);
        (0..100)
            .any(|pane| rect_of(rt, &crate::chat::composer::chat_words_key(pane, chat)).is_some())
    };
    assert!(!has_box(&rt));
    assert!(!rt.elements().iter().any(|el| !el.exiting
        && el.role == "button"
        && matches!(el.label.as_deref(), Some("Retire…" | "Hire again…"))));
    rt.update(|s, _| watch(s, "changes", json!({"agentId":id,"status":null})));
    settle(&mut rt, 3);
    assert!(!text_is_visible(&rt, words));
    assert!(has_box(&rt));
}

#[test]
fn chat_start_status_shows_replaced_and_pending_without_hire_actions() {
    let mut rt = window_of((1280., 900.));
    let mut id = String::new();
    rt.update(|s, _| {
        id = scenes::prepare(s, "Cedar").unwrap();
        scenes::in_a_project(s, &id);
        watch(
            s,
            "resync",
            json!({"agentId":id,"activity":"idle","status":scenes::admission("computer-replaced")}),
        );
    });
    for (case, heading, short) in [
        (
            "computer-replaced",
            "Cedar works on another computer now",
            "On another computer",
        ),
        (
            "residence-pending",
            "Cedar can’t take messages yet",
            "Not ready yet",
        ),
    ] {
        rt.update(|s, _| {
            watch(
                s,
                "changes",
                json!({"agentId":id,"status":scenes::admission(case)}),
            )
        });
        for _ in 0..60 {
            rt.frame(1. / 60.);
            if text_is_visible(&rt, heading) {
                break;
            }
        }
        assert!(text_is_visible(&rt, heading), "{case}");
        let body = scenes::admission(case)["text"].as_str().unwrap().to_owned();
        assert!(text_is_visible(&rt, &body), "{case}");
        assert!(
            !rt.elements().iter().any(|el| !el.exiting
                && el.role == "button"
                && matches!(el.label.as_deref(), Some("Retire…" | "Hire again…"))),
            "{case}"
        );
        let status = &rt.state.data.residences.rows[&id].status.as_ref().unwrap();
        assert_eq!(alfonso_core::panes::chat_start::short(status), short);
        assert!(!alfonso_core::panes::chat_start::danger(status));
    }
}

/// Beside Retire stands the way to hire it again, which opens the form for the
/// project it was in, and only where this computer lists that project.
#[test]
fn chat_start_status_hires_again_into_the_same_project() {
    let mut rt = window_of((1440., 900.));
    let mut id = String::new();
    let button = |rt: &Runtime<App>, words: &str| {
        rt.elements()
            .into_iter()
            .find(|el| !el.exiting && el.role == "button" && el.label.as_deref() == Some(words))
    };
    rt.update(|s, _| {
        id = scenes::prepare(s, "Cedar").unwrap();
        let status = scenes::permanent();
        watch(
            s,
            "resync",
            json!({"agentId":id,"activity":"idle","status":status}),
        );
    });
    settle(&mut rt, 3);
    assert!(button(&rt, "Retire…").is_some());
    assert!(button(&rt, "Hire again…").is_none(), "no project is known");

    rt.update(|s, _| scenes::in_a_project(s, &id));
    settle(&mut rt, 3);
    let retire = button(&rt, "Retire…").unwrap().rect;
    let again = button(&rt, "Hire again…").expect("the button beside Retire");
    assert_eq!(again.rect[1], retire[1], "on one line");
    assert!(again.rect[0] >= retire[0] + retire[2]);
    assert!(rt.accessibility_action(&again.key.unwrap(), rune::accesskit::Action::Click, None));
    settle(&mut rt, 3);
    assert!(matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(crate::dialog::Dialog::Hire(_))
    ));
}

/// The card of a Fonso whose chat didn't start says only who it is, where it
/// works and why it didn't start: it has done no work that could be shown.
#[test]
fn chat_start_status_leaves_only_the_reason_on_the_fleet_card() {
    let mut rt = window_of((1440., 900.));
    let (mut id, mut project) = (String::new(), String::new());
    rt.update(|s, tx| {
        id = scenes::prepare(s, "Cedar").unwrap();
        project = s.agent(&id).unwrap().project.clone();
        s.open_view("Fleet", tx);
        watch(
            s,
            "resync",
            json!({"agentId":id,"activity":"idle","status":scenes::pending()}),
        );
    });
    settle(&mut rt, 3);
    let words = |rt: &Runtime<App>, card: &str| {
        let elements = rt.elements();
        let [x, y, w, h] = elements
            .iter()
            .find(|el| !el.exiting && el.role == "button" && el.label.as_deref() == Some(card))
            .unwrap_or_else(|| panic!("no card {card}"))
            .rect;
        let mut words: Vec<String> = elements
            .iter()
            .filter(|el| !el.exiting)
            .filter(|el| {
                let [left, top, ..] = el.rect;
                left >= x && left < x + w && top >= y && top < y + h
            })
            .filter_map(|el| el.text.clone())
            .collect();
        words.sort();
        words
    };
    assert!(
        words(&rt, "Cedar, Starting…").contains(&"BOARD".to_owned()),
        "the sample's card has work to leave out"
    );
    rt.update(|s, _| {
        let status = scenes::permanent();
        watch(s, "changes", json!({"agentId":id,"status":status}));
    });
    settle(&mut rt, 3);
    let mut expected = vec![
        "Cedar".to_owned(),
        "Didn\u{2019}t start".to_owned(),
        "The start folder no longer exists. Retire this Fonso and hire it again.".to_owned(),
        format!("{project} \u{b7} OpenCode 2"),
    ];
    expected.sort();
    assert_eq!(words(&rt, "Cedar, Didn\u{2019}t start"), expected);
}
