use super::*;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use rune::Runtime;

fn window(size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, tx| {
        crate::live_context_map_scene(s);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    rt
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn box_rect(rt: &Runtime<App>, box_at: usize) -> [f32; 4] {
    rect_of(rt, &format!("context-map-box-2-{box_at}")).expect("the recorded box is laid out")
}

fn button(rt: &Runtime<App>, label: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.role == "button" && e.label.as_deref() == Some(label) && !e.exiting)
        .expect("the control has a spoken label")
        .rect
}

/// The words over a block that opens in the chat.
fn opens_hint() -> String {
    format!(
        "Click, or {}, opens it in the chat.",
        alfonso_core::input::RETURN
    )
}

#[test]
fn the_live_map_draws_the_recorded_boxes_and_keys_reach_the_largest_first() {
    let mut rt = window((900., 700.));
    let boxes: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("context-map-box-2-"))
                && e.role == "button"
        })
        .collect();
    assert_eq!(boxes.len(), 10, "one box per recorded context part");
    assert!(
        boxes
            .iter()
            .any(|e| e.label.as_deref().is_some_and(|label| {
                label.starts_with("read result · ")
                    && label.contains(", read · gate.log, 700 tokens")
            })),
        "the recorded tool tile has core's spoken label"
    );
    assert!(top_of(&rt, "Point at a box to see what it is.").is_some());
    let legend_left = rect_of(&rt, "context-map-legend-2").unwrap()[0];
    let legend_top_of = |text: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.rect[0] >= legend_left && e.text.as_deref() == Some(text))
            .expect("the label is in the legend")
            .rect[1]
    };
    assert!(legend_top_of("Reasoning") < legend_top_of("read results"));

    let largest = box_rect(&rt, 5);
    press(&mut rt, Key::Right);
    assert_eq!(rect_of(&rt, "context-map-box-2-5-picked"), Some(largest));
    assert!(top_of(&rt, &opens_hint()).is_some());
    assert!(rt.elements().into_iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|text| text.starts_with("700 tokens · "))
    }));
    press(&mut rt, Key::Right);
    assert_eq!(
        rect_of(&rt, "context-map-box-2-7-picked"),
        Some(box_rect(&rt, 7))
    );
    assert!(rect_of(&rt, "context-map-box-2-5-picked").is_none());
    assert!(rt.elements().into_iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|text| text.starts_with("668 tokens · "))
    }));
}

#[test]
fn the_switches_change_the_map_and_only_a_scope_change_clears_the_pick() {
    let mut rt = window((900., 700.));
    press(&mut rt, Key::Home);
    let before = box_rect(&rt, 5);
    let by_kind = button(&rt, "By kind");
    click(&mut rt, by_kind);
    assert_ne!(box_rect(&rt, 5), before, "by kind rearranges the boxes");
    // The click keeps the pick, which the pane goes on naming, but draws no
    // ring on it, as a click draws no focus ring.
    assert!(top_of(&rt, &opens_hint()).is_some());
    assert!(rect_of(&rt, "context-map-box-2-5-picked").is_none());
    press(&mut rt, Key::Text("b".into()));
    assert_eq!(box_rect(&rt, 5), before);

    let conversation = button(&rt, "Conversation");
    click(&mut rt, conversation);
    assert!(
        top_of(&rt, "System prompt").is_none(),
        "the fixed start is left out"
    );
    assert!(rect_of(&rt, "context-map-box-2-5-picked").is_none());
    assert!(top_of(&rt, "Point at a box to see what it is.").is_some());
    press(&mut rt, Key::Text("c".into()));
    assert_eq!(box_rect(&rt, 5), before);
    assert!(top_of(&rt, "System prompt").is_some());
}

#[test]
fn a_narrow_map_names_a_hovered_box_and_a_press_keeps_the_pick() {
    let mut rt = window((520., 900.));
    assert!(rect_of(&rt, "context-map-legend-2").is_none());
    let tool = box_rect(&rt, 5);
    rt.pointer_move(tool[0] + tool[2] / 2., tool[1] + tool[3] / 2.);
    rt.frame(0.);
    let tool_shown = |rt: &Runtime<App>| {
        rt.elements().into_iter().any(|e| {
            e.text
                .as_deref()
                .is_some_and(|text| text.starts_with("read · gate.log · 700 tokens"))
        })
    };
    assert!(tool_shown(&rt), "the narrow toolbar names the hovered box");
    click(&mut rt, tool);
    rt.pointer_move(10., 10.);
    rt.frame(0.);
    assert_eq!(
        rect_of(&rt, "context-map-box-2-5-picked"),
        None,
        "a click drew the ring on the box it picked"
    );
    assert!(
        tool_shown(&rt),
        "the picked box stays named after the pointer leaves"
    );
}

#[test]
fn live_map_notices_distinguish_no_session_reading_and_a_failed_read() {
    let mut rt = window((520., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let Some(Mapped::Session(name)) = session(&rt.state, &About::Agent(agent.clone())) else {
        panic!("the Fonso has a session")
    };
    rt.update(|s, _| s.data.breakdowns.keep(|_| false));
    rt.frame(0.);
    assert!(top_of(&rt, map::READING).is_some());
    assert!(rect_of(&rt, "context-map-2").is_none());

    rt.update(|s, _| {
        s.data.breakdowns.set_asked(&name);
        s.data.breakdowns.apply(
            &name,
            Err("Context and Memory Manager didn’t answer in time".into()),
        );
    });
    rt.frame(0.);
    assert!(top_of(&rt, "Context and Memory Manager didn’t answer in time").is_some());

    rt.update(|s, _| {
        s.data.residences.rows.remove(&agent);
    });
    rt.frame(0.);
    assert!(top_of(&rt, "This Fonso has no session to read.").is_some());
    assert!(top_of(&rt, map::READING).is_none());
}

/// Magic Context's recorded answers for a reply with three calls, on Model Runner
/// and on Claude Code. Each call is one box with what was asked of the tool, and
/// pointing at it says how much the call and its result take.
#[test]
fn a_call_with_its_result_is_one_box_that_says_both_sizes() {
    use alfonso_chat::list::sample::Sample;
    use alfonso_core::wire::context;
    use serde_json::{Value, json};

    for (sample, ids) in [
        (
            include_str!(
                "../../../fixtures/mc-context-states-calls-v1/states-calls-model-runner.json"
            ),
            ["call_a", "call_b", "call_c"],
        ),
        (
            include_str!(
                "../../../fixtures/mc-context-states-calls-v1/states-calls-claude-code.json"
            ),
            ["toolu_01A", "toolu_01B", "toolu_01C"],
        ),
    ] {
        let mut rt = window((900., 700.));
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        let Some(Mapped::Session(session)) = session(&rt.state, &About::Agent(agent)) else {
            panic!("the Fonso has a session")
        };
        let mut parts = vec![json!({"type": "text", "text": "Three at once.", "partKey": "0"})];
        for (at, id) in ids.iter().enumerate() {
            let input = json!({"path": format!("notes-{at}.md")});
            parts.push(
                json!({"type": "tool", "tool": "read", "callId": id, "status": "completed",
                "partKey": (at + 1).to_string(), "arguments": input.to_string()}),
            );
        }
        let page = json!({"messages": [{"messageId": "calls", "role": "assistant",
            "createdAtMs": 1_700_000_000_000_i64, "parts": parts}]});
        let answer: Value = serde_json::from_str(sample).unwrap();
        let answer = context::result_of(answer["response"].to_string().as_bytes()).unwrap();
        rt.update(|s, _| {
            let key = session.chat_key();
            s.data.hold_chat_list(&key, &Sample::of_page(&page));
            s.data.tell_chat(&key, &None);
            let now = std::time::Instant::now();
            s.data.map_states.start_over(&session);
            let messages = crate::shown::ShownBy::peek(&s.data.chat_messages);
            let messages = messages.of(&key, None).unwrap();
            let states = &mut s.data.map_states;
            let request = states.request(&session, messages, now).unwrap();
            assert_eq!(request.params()["message_ids"], json!(["calls"]));
            states.begin(&request, now);
            states.apply(&request, context::states(&answer));
        });
        settle(&mut rt, 3);
        let says = |rt: &Runtime<App>, words: &str| {
            let elements = rt.elements().into_iter();
            elements.filter(|e| !e.exiting).any(|e| {
                e.role == "button"
                    && e.label
                        .as_deref()
                        .is_some_and(|label| label.contains(words))
            })
        };
        for words in [
            "read \u{b7} notes-0.md, Call 10 \u{b7} Result 1,500 tokens",
            "read \u{b7} notes-1.md, Call 11 \u{b7} Result 900 tokens",
            "read \u{b7} notes-2.md, Call 8 \u{b7} Result 200 tokens",
        ] {
            assert!(says(&rt, words), "{words}");
        }
        press(&mut rt, Key::Right);
        let is_detail = |text: Option<&str>| {
            text.is_some_and(|text| text.starts_with("Call 10 \u{b7} Result 1,500 tokens \u{b7} "))
        };
        let mut elements = rt.elements().into_iter();
        assert!(
            elements.any(|e| is_detail(e.text.as_deref())),
            "the picked one's"
        );
    }
}

/// Two windows on one page share its pane's number, and nothing the person
/// did in its map: not the pick, which stays when the other window goes to
/// another Fonso, and not the chat that Return opens it in.
#[test]
fn each_window_picks_in_its_own_map() {
    use crate::screen_tests::window_draws::{in_window, two_windows};
    use crate::state::FIRST;
    use crate::views::Node;

    let (mut rt, b) = two_windows();
    let mut other = String::new();
    rt.update(|s, _| {
        crate::live_context_map_scene(s);
        let agent = s.view_of(FIRST).root.pane_subject(2).unwrap().1.to_owned();
        let mut agents = s.model.agents.iter().map(|one| one.id.clone());
        other = agents.find(|id| *id != agent).unwrap();
        s.set_shown_root(Node::Group {
            id: 1,
            agent,
            root: Box::new(Node::Pane {
                id: 2,
                component: Component::ContextMap,
                tabs: vec![Component::ContextMap, Component::Chat],
                chat_detail: None,
            }),
        });
    });
    let page = rt.state.windows.first().pages.shown.clone();
    in_window(&mut rt, &b, |s, tx| {
        s.open_view(&page, tx);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    let picked = |rt: &Runtime<App>| {
        rect_of(rt, "context-map-box-2-5").expect("the map is drawn");
        top_of(rt, map_hint()).is_none()
    };
    rt.with_window(&b, |window| {
        settle(window, 3);
        press(window, Key::Right);
        assert!(picked(window));
    })
    .expect("window b is open");
    settle(&mut rt, 3);
    assert!(!picked(&rt), "the pick shows in the other window");

    rt.update(|s, _| assert!(s.pick_agent(FIRST, 1, &other)));
    settle(&mut rt, 3);
    rt.with_window(&b, |window| {
        settle(window, 3);
        assert!(picked(window), "the other window's Fonso took the pick");
        press(window, Key::Enter);
    })
    .expect("window b is open");
    let tab = |s: &App, which: Option<&str>| s.view_of(which).root.pane_tabs(2).unwrap().0;
    assert_eq!(tab(&rt.state, Some(b.as_str())), Component::Chat);
    assert_eq!(tab(&rt.state, None), Component::ContextMap);
}

/// What the legend says while no box is picked.
fn map_hint() -> &'static str {
    "Point at a box to see what it is."
}
