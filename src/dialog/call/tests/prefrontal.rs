use super::*;

#[test]
fn prefrontal_calls_open_their_reading_parts_from_chat() {
    for (name, text) in [
        ("board-show", "ITEMS"),
        ("work-run", "A worker, in its own checkout"),
        ("sidekick", "ASKED"),
        ("ask-create", "WHY IT MATTERS"),
        ("notify", "THE NOTICE"),
        ("athena", "ASKED"),
        ("athena-view", "Reference"),
        ("review", "REPLY TO THE NOTE"),
        ("peer-send", "Low urgency: waits until WREN is free"),
        ("peer-inbox", "INBOX READ"),
        ("peer-list", "Search"),
        ("inbox", "Limit"),
        ("room-post", "answers #801"),
        ("room-wait", "ROOM POSTS"),
        ("knowhow-search", "SEARCHED FOR"),
    ] {
        let (part, _) = crate::dialog::call::scenes::prefrontal::fixture(
            &format!("prefrontal-{name}"),
            "FINCH",
            "WREN",
        )
        .unwrap();
        let mut message = conversation();
        // A filed ask and a sent message have their own chat cards. The call
        // reader can reach either by stepping from the preceding tool row.
        let via_neighbour = matches!(name, "ask-create" | "peer-send");
        message.parts = if via_neighbour {
            vec![shell_message().parts.remove(0), part]
        } else {
            vec![part]
        };
        let mut rt = window_with_message((1180., 800.), message);
        eprintln!("Open the {name} fixture");
        reached(&mut rt, |rt| rect_of(rt, FIRST).is_some());
        hit(&mut rt, FIRST);
        if via_neighbour {
            press(&mut rt, Key::Right);
        }
        reached(&mut rt, |rt| {
            rect_of(rt, "call-view-0").is_some() && has_text(rt, text)
        });
        assert_eq!(selected(&rt), Tab::View, "{name} did not open on View");
    }
}

#[test]
fn opening_prefrontal_call_does_not_change_the_neighbouring_shell_view() {
    let (part, _) =
        crate::dialog::call::scenes::prefrontal::fixture("prefrontal-notify", "FINCH", "WREN")
            .unwrap();
    let mut message = shell_message();
    message.parts.insert(0, part);
    // The chat holds no output for the ended shell call, so its view waits
    // for the whole message, which the dialog reads when it opens.
    let mut whole = message.clone();
    if let Part::Tool { content, .. } = &mut whole.parts[1] {
        *content = Some("Station clock: 09:00".into());
    }
    let mut rt = window_with_message((1180., 800.), message);
    reached(&mut rt, |rt| rect_of(rt, FIRST).is_some());
    hit(&mut rt, FIRST);
    reached(&mut rt, |rt| has_text(rt, "THE NOTICE"));
    press(&mut rt, Key::Right);
    land_whole(
        &mut rt,
        Ok(ExactMessage {
            message: whole,
            unavailable: None,
        }),
    );
    reached(&mut rt, |rt| has_text(rt, COMMAND));
    assert_eq!(selected(&rt), Tab::View);
    assert!(top_of(&rt, "/workspace/site").is_some());
    assert!(!has_text(&rt, "THE NOTICE"));
}

fn open_report(name: &str) -> Runtime<App> {
    let (part, _) =
        crate::dialog::call::scenes::prefrontal::fixture(name, "FINCH", "WREN").unwrap();
    let mut message = conversation();
    message.parts = vec![part];
    let mut rt = window_with_message((1180., 800.), message);
    reached(&mut rt, |rt| rect_of(rt, FIRST).is_some());
    hit(&mut rt, FIRST);
    reached(&mut rt, |rt| {
        rect_of(rt, "call-view-0").is_some() && has_text(rt, "The missing hour is marked")
    });
    assert_eq!(selected(&rt), Tab::View);
    assert!(has_text(&rt, "observations.md"));
    assert!(!has_text(&rt, "[]"));
    rt
}

#[test]
fn opening_a_submitted_result_shows_the_report() {
    let rt = open_report("prefrontal-submit-result");
    assert!(has_text(&rt, "Submitted the result"));
    assert!(has_text(&rt, "Commit: 83241ade"));
    assert!(!has_text(&rt, "83241ade576967a69c3d6c3eaa2383614adeb764"));
    assert!(rect_of(&rt, "call-view-0-fact-1-copy").is_some());
}

#[test]
fn opening_a_work_transcript_shows_its_submitted_result() {
    let rt = open_report("prefrontal-work-transcript");
    assert!(has_text(&rt, "Read the work"));
    assert!(has_text(&rt, "Message 24 · assistant"));
    assert!(has_text(&rt, "SUBMITTED THE RESULT"));
    assert!(has_text(&rt, "No commit"));
}
