use super::*;
use crate::chat::{
    items::{self, AskReplyCard, Entry, MessageFile},
    sample,
};
use alfonso_core::wire::outbox::{SendState, Sent};

const PRUNED: &str = "ask-ring-pruned";
const PRUNED_STOP: &str = "ask-reply-ring-pruned";
const PENDING: &str = "ring-unconfirmed";
const DELETE: &str = "sent-delete-ring-unconfirmed";

fn ask_cards() -> (items::AskCard, AskReplyCard) {
    let sample = sample::named("asks").unwrap();
    let mut ask = sample
        .items
        .iter()
        .find_map(|item| match item {
            Item::Ask(ask) if !ask.stub && ask.opens.is_some() => Some(ask.clone()),
            _ => None,
        })
        .unwrap();
    ask.id = "ring-ask".into();
    let opens = ask.opens.clone().unwrap();
    let reply = AskReplyCard {
        id: "ring-ask-reply".into(),
        ask: Some(opens.ask.clone()),
        place: items::ThreadPlace::default(),
        earlier: Some((ask.question.clone(), opens)),
    };
    (ask, reply)
}

fn all_kinds() -> Vec<Item> {
    let sample = sample::named("whole").unwrap();
    let entry = |id: &str| {
        sample
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Work { entries, .. } => entries.iter().find(|entry| entry.id() == id),
                _ => None,
            })
            .next()
            .unwrap()
            .clone()
    };
    let mut arrivals = sample
        .items
        .iter()
        .find_map(|item| match item {
            Item::Arrivals(group) if group.id == "a1" => Some(group.clone()),
            _ => None,
        })
        .unwrap();
    arrivals.rows.truncate(1);
    let sent = sample
        .items
        .iter()
        .find(|item| matches!(item, Item::Message(message) if message.id == "m1"))
        .unwrap()
        .clone();
    let (ask, answered) = ask_cards();
    let mut stub = ask.clone();
    stub.id = "ring-ask-stub".into();
    stub.stub = true;
    let file = |name: &str, mime: &str| MessageFile {
        name: name.into(),
        mime: Some(mime.into()),
        bytes: Some(10),
        picture: None,
        width: None,
        height: None,
        stored_chat: Some(("opencode2".into(), "ses_stop".into())),
        sha256: Some("a".repeat(64)),
    };
    vec![
        Item::User(items::User {
            id: "ring-files".into(),
            text: "The notes and their picture".into(),
            quote: None,
            changed_by: Vec::new(),
            about: Some(items::About {
                label: "About the notes".into(),
                asked: true,
            }),
            photos: 0,
            files: vec![
                file("notes.txt", "text/plain"),
                file("chart.png", "image/png"),
            ],
            sending: None,
            time: String::new(),
        }),
        Item::Work {
            id: "ring-work".into(),
            entries: vec![
                entry("c1"),
                entry("n1"),
                Entry::Reasoning(items::Reasoning {
                    id: "ring-thinking".into(),
                    text: "First line.\n\nSecond line.\n\nThird line.\n\nThis is what changed."
                        .into(),
                    dropped: None,
                }),
            ],
        },
        Item::Arrivals(arrivals),
        sent,
        reply("ring-before-pruned", "Before the removed ask"),
        Item::AskReply(AskReplyCard {
            id: "ring-pruned".into(),
            ask: Some(PRUNED.into()),
            place: items::ThreadPlace::default(),
            earlier: None,
        }),
        Item::Ask(stub),
        Item::Media {
            id: "ring-media-placeholder".into(),
            items: vec![items::Sent {
                media: transcript::SayMedia {
                    kind: "link".into(),
                    title: Some("Attached link".into()),
                    ..Default::default()
                },
                note: None,
                message: None,
                stored_chat: None,
            }],
        },
        Item::Changes(items::Changes {
            id: "ring-summary".into(),
            ..items::Changes::default()
        }),
        reply("ring-after-pruned", "After the removed ask"),
        Item::Ask(ask),
        Item::AskReply(answered),
        Item::Changes(items::Changes {
            id: "ring-changes".into(),
            media: Some(std::sync::Arc::new(transcript::SayMedia {
                kind: "changes".into(),
                artifact: Some("ring-diff".into()),
                repo: Some(transcript::DiffRepo {
                    host: Some("github.com".into()),
                    owner: Some("example".into()),
                    name: "notes".into(),
                }),
                commit: Some("c".repeat(40)),
                ..transcript::SayMedia::default()
            })),
            ..items::Changes::default()
        }),
        Item::Line(items::Line {
            cancelled: false,
            id: "ring-report".into(),
            tone: items::LineTone::Quiet,
            icon: None,
            text: "The run ended".into(),
            countdown: false,
            more: None,
            actions: Vec::new(),
            said: Some(items::SaidBy {
                from: "the runner".into(),
                text: "It spoke.".into(),
                open: false,
            }),
            models: None,
        }),
    ]
}

fn visible_outline(rt: &Runtime<App>, id: &str) {
    // Rune exposes selection, not paint outlines. The same branch sets both.
    let area = format!("/{}/", crate::screen_tests::chat_area(&rt.state, 2));
    let selected: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|element| {
            !element.exiting
                && element.path.contains(&area)
                && element.item_selected
                && element.visible[2] > 0.
                && element.visible[3] > 0.
        })
        .collect();
    let [element] = selected.as_slice() else {
        panic!(
            "expected one visible outline for {id}, found {:?}",
            selected.iter().map(|el| &el.path).collect::<Vec<_>>()
        );
    };
    assert!(
        element.key.as_deref() == Some(id)
            || element.path.ends_with(&format!("/{id}"))
            || element.path.ends_with(&format!("/{id}/message-bubble")),
        "{id} reached a different element: {}",
        element.path
    );
}

// The expected order is written from the sample's authored rows, not from the stop catalog.
fn expected(level: Level) -> Vec<&'static str> {
    let mut order = vec![
        "user-ring-files/message-files/message-file-0",
        "user-ring-files/message-files/message-file-1",
        "user-ring-files",
    ];
    if matches!(level, Level::Activity | Level::Work) {
        order.push("run:c1");
    }
    if level != Level::Conversation {
        order.push("row-c1");
        if level == Level::Everything {
            order.push("notice-n1");
        } else if level == Level::Work {
            order.push("reasoning-ring-thinking");
        }
        order.extend(["message-a1r1", "message-m1"]);
    }
    order.extend([
        "said-ring-before-pruned",
        "said-ring-after-pruned",
        "ask-ring-ask",
    ]);
    if level != Level::Conversation {
        order.push("ask-reply-ring-ask-reply");
    }
    order.extend([
        "changes-ring-changes",
        "changes-repo-ring-changes",
        "changes-revision-ring-changes",
        "what-said-ring-report",
        "user-ring-unconfirmed",
        DELETE,
        "now",
    ]);
    order
}

fn fixture(level: Level) -> (Runtime<App>, String) {
    let mut rt = window_of((1200., 1600.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(|s, _| {
        s.show_alone(agent.clone());
        let session = crate::chat::scenes::running_turn(s, &agent);
        s.data
            .hold_chat_page(&session, &recorded_page("active", "busy"));
        let now = crate::gate::now(s);
        *s.windows.first_mut().gate = Gate::settled(now);
        s.documents.outside = Some(Vec::new());
        s.data.ask_calls.apply_ending(PRUNED, Ok(None), now);
        let mut sent = Sent::for_test("A message that could have arrived", SendState::Unconfirmed);
        sent.id = PENDING.into();
        sent.agent = agent.clone();
        (sent.harness, sent.session) = session;
        let nowhere = alfonso_core::wire::outbox::Computers {
            moved_to: None,
            serving: None,
            naming: Default::default(),
        };
        let unconfirmed = crate::chat::live::outgoing(
            &sent,
            (None, None),
            "Cedar",
            nowhere,
            false,
            s.clock.now(),
            &s.clock,
        );
        s.data.outbox.sent.push(sent);
        // One item of every kind there is, which no chat of a Fonso has together.
        // They are drawn and walked by the same code as a list's rows.
        s.draws_samples = true;
        let mut items = all_kinds();
        items.push(unconfirmed);
        s.put_chat(&agent, Chat::new(items, true, "1 m".into(), level));
        s.chat_pick(crate::state::FIRST, &agent, level);
        if level == Level::Activity {
            s.chat_toggle_stretch(crate::state::FIRST, PANE, &agent, "run:c1");
        }
    });
    take_keyboard(&mut rt);
    assert_eq!(
        rt.state.detail_of(crate::state::FIRST, PANE, &agent).level,
        level
    );
    assert_eq!(
        rect_of(&rt, PRUNED_STOP).is_some()
            || rt
                .state
                .chat_reader(crate::state::FIRST, PANE, &agent)
                .unwrap()
                .row_keys()
                .iter()
                .any(|id| id == "ring-pruned"),
        level != Level::Conversation,
        "Conversation keeps clarifications inside the question"
    );
    (rt, agent)
}

fn arrive(rt: &mut Runtime<App>, agent: &str, key: Key, id: &str) {
    press_key(rt, key);
    assert_ne!(
        ring(rt, agent),
        Some(PRUNED_STOP),
        "a pruned ask reply took the ring"
    );
    assert_eq!(
        ring(rt, agent),
        Some(id),
        "{} reading order",
        rt.state
            .detail_of(crate::state::FIRST, PANE, agent)
            .level
            .name(sentences::Language::English)
    );
    visible_outline(rt, id);
}

fn enter(rt: &mut Runtime<App>, agent: &str, stop: &str) {
    let link = stop.starts_with("changes-repo-") || stop.starts_with("changes-revision-");
    let outside_before = rt.state.documents.outside.as_ref().unwrap().len();
    press_key(rt, Key::Enter);
    match stop {
        "now" => {
            assert!(
                rt.state.windows.first().holds.is_holding(),
                "Working did not start the composer hold"
            );
            rt.key_up(key(Key::Enter));
            rt.frame(0.);
            assert!(!rt.state.windows.first().holds.is_holding());
            assert!(rt.state.chat_stop_operations.is_empty());
        }
        DELETE => assert!(
            rt.state
                .data
                .outbox
                .for_agent(agent)
                .all(|sent| sent.id != PENDING)
        ),
        "run:c1" => {
            assert!(
                rect_of(rt, "row-c1").is_none(),
                "Enter did not close the stretch"
            );
            press_key(rt, Key::Enter);
            assert!(
                rect_of(rt, "row-c1").is_some(),
                "Enter did not reopen the stretch"
            );
        }
        "reasoning-ring-thinking" => {
            assert!(
                top_of(rt, "This is what changed.").is_some(),
                "Enter kept the thinking folded"
            );
            press_key(rt, Key::Enter);
            assert!(top_of(rt, "This is what changed.").is_none());
        }
        "what-said-ring-report" => {
            assert!(
                rect_of(rt, "said-quote-ring-report").is_some(),
                "Enter did not show the report"
            );
            press_key(rt, Key::Enter);
            assert!(rect_of(rt, "said-quote-ring-report").is_none());
        }
        "user-ring-files"
        | "user-ring-unconfirmed"
        | "said-ring-before-pruned"
        | "said-ring-after-pruned" => {
            assert_message_box_focused(rt, agent);
            press_key(rt, Key::Escape);
            assert_eq!(keyboard_at(rt), Some(pane_key(PANE)));
        }
        _ if link => assert_eq!(
            rt.state.documents.outside.as_ref().unwrap().len(),
            outside_before + 1,
            "Enter did not open {stop}"
        ),
        _ => {
            assert!(
                rt.state.windows.first().dialog.is_some(),
                "Enter did not open the reader for {stop}"
            );
            press_key(rt, Key::Escape);
            assert!(
                rt.state.windows.first().dialog.is_none(),
                "the reader for {stop} did not close"
            );
            take_keyboard(rt);
        }
    }
}

#[test]
fn every_chat_stop_draws_and_acts_at_each_level_and_arrows_skip_pruned_asks() {
    for level in Level::ALL {
        let (mut rt, agent) = fixture(level);
        let expected = expected(level);
        for &id in expected.iter().rev() {
            arrive(&mut rt, &agent, Key::Up, id);
        }
        for &id in &expected[1..] {
            arrive(&mut rt, &agent, Key::Down, id);
        }
        press_key(&mut rt, Key::Down);
        assert_eq!(ring(&rt, &agent), None);

        for &id in expected.iter().rev() {
            arrive(&mut rt, &agent, Key::Up, id);
            // Discard removes its row, so exercise it after the rest of the walk.
            if id != DELETE {
                enter(&mut rt, &agent, id);
            }
        }
        press_key(&mut rt, Key::End);
        arrive(&mut rt, &agent, Key::Up, "now");
        arrive(&mut rt, &agent, Key::Up, DELETE);
        enter(&mut rt, &agent, DELETE);
    }
}

#[test]
fn a_later_read_pruning_the_ringed_ask_reply_gives_its_ring_to_the_previous_stop() {
    let (_, reply_card) = ask_cards();
    let ask_id = reply_card.ask.clone().unwrap();
    let (mut rt, agent) = chat(
        vec![
            reply("previous", "Previous stop"),
            Item::AskReply(reply_card),
            reply("next", "Later stop"),
        ],
        Level::Activity,
        (1000., 800.),
    );
    arrive(&mut rt, &agent, Key::Up, "said-next");
    arrive(&mut rt, &agent, Key::Up, "ask-reply-ring-ask-reply");
    let opening = rect_of(&rt, "ask-reply-ring-ask-reply");
    rt.update(|s, _| {
        let now = crate::gate::now(s);
        s.data.ask_calls.apply_ending(&ask_id, Ok(None), now);
    });
    rt.frame(0.);
    assert_eq!(ring(&rt, &agent), Some("said-previous"));
    visible_outline(&rt, "said-previous");
    assert_eq!(
        rect_of(&rt, "ask-reply-ring-ask-reply"),
        opening,
        "pruning changes the action, not the drawn words or layout"
    );
    arrive(&mut rt, &agent, Key::Down, "said-next");
}
