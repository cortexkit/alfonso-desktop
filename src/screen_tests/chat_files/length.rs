use super::*;
use alfonso_core::wire::outbox::size::TooLong;

const LINE: &str = "chat-length-note";

#[test]
fn a_long_chat_draft_comes_and_goes_without_passing_the_gate() {
    let (mut rt, agent) = chat();
    let id = agent.clone();
    let words = "Build output \"quoted\"\n".repeat(3_300);
    let expected = words.clone();
    rt.update(move |s, _| {
        s.chat_sends = Some(Vec::new());
        s.data.scene_chat_limit(65_536, s.clock.now());
        s.chat_draft(crate::state::FIRST, &id).insert(&words);
    });
    settle(&mut rt, 2);
    assert!(at(&rt, LINE)[3] > 0.);
    assert!(rect_of(&rt, "chat-length-attach").is_some());
    let _ = crate::gate::take_attempted();
    send(&mut rt);
    focus(&mut rt, &agent);
    physical_return(&mut rt);
    assert!(crate::gate::take_attempted().is_empty());
    assert!(rt.state.chat_sends.as_ref().unwrap().is_empty());
    assert_eq!(rt.state.composer(&agent).unwrap().draft.text, expected);

    let id = agent.clone();
    rt.update(move |s, _| {
        s.set_chat_draft(
            &id,
            alfonso_core::drafts::Draft {
                text: "It builds now.".into(),
                quotes: Vec::new(),
            },
        );
    });
    settle(&mut rt, 2);
    assert!(rect_of(&rt, LINE).is_none());
    focus(&mut rt, &agent);
    physical_return(&mut rt);
    assert_eq!(
        rt.state.chat_sends.as_ref().unwrap()[0].text,
        "It builds now."
    );
}

#[test]
fn a_long_chat_refusal_says_how_large_it_was_and_only_offers_edit_and_delete() {
    let (mut rt, _) = ready_to_send();
    send(&mut rt);
    let over = TooLong {
        bytes: 77 * 1024,
        max: 65_536,
    };
    let id = reply(&mut rt, SendState::TooLong(over), vec![Upload::NotDone; 2]);
    assert!(top_of(&rt, &over.not_sent()).is_some());
    assert!(top_of(&rt, "Edit").is_some());
    assert!(top_of(&rt, "Delete").is_some());
    assert!(top_of(&rt, "Call the doctor").is_none());
    assert!(rect_of(&rt, &format!("sent-retry-{id}")).is_none());
}

#[test]
fn a_long_chat_draft_uses_its_paired_computers_own_limit_even_when_look_only() {
    let (mut rt, agent) = chat();
    let id = agent.clone();
    rt.update(move |s, _| {
        s.chat_sends = Some(Vec::new());
        s.windows.first_mut().gate.look_only();
        let key = ("broca".into(), "other-session".into());
        s.data.scene_away(&id, "Workshop", true, &key);
        s.data
            .hold_chat_page(&key, &serde_json::json!({"messages": []}));
        s.data.scene_chat_limit(1_048_576, s.clock.now());
        s.data.learn_paired_chat_limit(&id, 65_536, s.clock.now());
        s.chat_draft(crate::state::FIRST, &id)
            .insert(&"x".repeat(77_000));
    });
    settle(&mut rt, 3);
    assert_eq!(
        rt.state.data.fonso_chat_limit(&agent, rt.state.clock.now()),
        65_536
    );
    assert!(rect_of(&rt, LINE).is_some());
    let attach = at(&rt, "chat-length-attach");
    click(&mut rt, attach);
    focus(&mut rt, &agent);
    physical_return(&mut rt);
    let draft = rt.state.composer(&agent).unwrap();
    assert_eq!(draft.draft.text.len(), 77_000);
    assert!(draft.files.staged.is_empty());
    assert!(rt.state.chat_sends.as_ref().unwrap().is_empty());
}

#[test]
fn a_long_chat_send_shows_the_end_of_1500_lines_in_its_first_frame() {
    let (mut rt, agent) = chat();
    let words = (0..1_498).fold(String::from("```text\n"), |mut text, line| {
        use std::fmt::Write as _;
        writeln!(
            text,
            "Build output, line {line:04}: compiling the workspace"
        )
        .unwrap();
        text
    }) + "```";
    assert_eq!(words.lines().count(), 1_500);
    rt.update(move |s, _| {
        s.chat_sends = Some(Vec::new());
        s.chat_draft(crate::state::FIRST, &agent).insert(&words);
    });
    settle(&mut rt, 2);
    let mut pictures = crate::screen_tests::gpu::Pictures::sized(838, 900);
    // Warm the glyph atlas outside the measured frames.
    let _ = pictures.capture(&mut rt);
    let [x, y, w, h] = at(&rt, "send");
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    let mut elapsed = Vec::new();
    let mut drawn = Vec::new();
    let mut end = None;
    for frame in 1..=12 {
        let started = Instant::now();
        rt.frame(1. / 60.);
        elapsed.push(started.elapsed().as_secs_f64() * 1_000.);
        if end.is_none()
            && let Some(sent) = rt.state.chat_sends.as_ref().unwrap().first()
        {
            let key = format!("sent-state-{}", sent.id);
            if rt
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(&key) && e.visible == e.rect)
            {
                end = Some(frame);
            }
        }
        let started = Instant::now();
        let _ = pictures.capture(&mut rt);
        drawn.push(started.elapsed().as_secs_f64() * 1_000.);
    }
    println!(
        "1,500-line send: footer visible at frame {end:?}; frame costs in ms: {elapsed:.2?}; offscreen drawing and readback in ms: {drawn:.2?}"
    );
    assert_eq!(
        end,
        Some(1),
        "the sent message's footer must be in sight immediately"
    );
}
