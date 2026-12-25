//! Chat Views supplies the same display format as a reply streams and when
//! its saved message takes over. Neither path should show the markup.
use super::*;
use alfonso_core::panes::reply_text::current_stamp as stamp;
use serde_json::json;

const BOARD: &str = "## Board update\n\n- First change\n- Last change\n\n<Callout tone=\"warning\" title=\"One blocker\">\nThe evening print run stopped: 10 order slips came without a price.\n</Callout>\n\n**Being baked by others:**";

fn texts(rt: &Runtime<App>) -> String {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect::<Vec<_>>()
        .join("\n")
        // The text renderer isolates literal tags in bidirectional text.
        .replace(['\u{2066}', '\u{2069}'], "")
}

fn store(w: &mut SayWindow, source: &str, rich: Option<transcript::RichUi>) {
    let msg = serde_json::from_value(
        json!({"messageId":"board", "ordinal":5, "role":"assistant", "completedAtMs":5000,
        "parts":[{"type":"message","callId":"report","partKey":"0","order":0,"text":source}],"richUi":rich}),
    )
    .unwrap();
    w.rt.update(|s, _| {
        s.data
            .transcripts
            .apply_test(&w.key, Update::Turns(vec![msg]))
    });
}

fn verify_body(w: &mut SayWindow) {
    frame_until(
        &mut w.rt,
        |rt| texts(rt).contains("Being baked by others:"),
        "the end of the board update",
    );
    let text = texts(&w.rt);
    assert!(
        text.contains("Last change") && text.contains("10 order slips came without a price."),
        "{text}"
    );
    assert!(
        !text.contains("<Callout") && !text.contains("</Callout>"),
        "literal tags in chat: {text}"
    );
}

fn verify_warning(w: &mut SayWindow) {
    frame_until(
        &mut w.rt,
        |rt| top_of(rt, "One blocker").is_some(),
        "missing warning heading",
    );
    verify_body(w);
    let warning = &w.rt.state.palette.warn;
    assert!(w.rt.elements().iter().any(|e| !e.exiting
        && e.text.as_deref() == Some("One blocker")
        && e.text_color == Some(*warning)));
}

#[test]
fn mermaid_in_a_message_draws_with_or_without_the_display_stamp() {
    for rich in [Some(stamp()), None] {
        let mut w = SayWindow::new(true);
        store(&mut w, CHART, rich);
        check_chart(&mut w.rt);
    }
}

const CHART: &str = "```mermaid\ngraph LR\nAlpha --> Omega\n```\n\nAfter the diagram.";

#[test]
fn mermaid_fits_the_current_chat_column_after_each_resize() {
    let flow = "flowchart LR\n A[Write] --> B{Review}\n B -->|Yes| C[Publish]\n B -->|No| A";
    for callout in [false, true] {
        let mut w = SayWindow::new(true);
        let chart = format!("```mermaid\n{flow}\n```");
        let body = if callout {
            format!("<Callout>\n{chart}\n</Callout>")
        } else {
            chart
        };
        store(&mut w, &body, Some(stamp()));
        for width in [1200., 448., 1200.] {
            w.rt.set_viewport((width, 1000.), 1.);
            frame_until(
                &mut w.rt,
                |rt| rect_of(rt, "diagram").is_some(),
                "flowchart",
            );
            // The pane's new width is known only after layout. The same saved
            // message must redraw at that width, without a new chat event.
            settle(&mut w.rt, 3);
            let nodes = w.rt.elements();
            let diagram = nodes
                .iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some("diagram"))
                .unwrap();
            let card = nodes
                .iter()
                .find(|e| !e.exiting && e.role == "figure" && diagram.path.starts_with(&e.path))
                .unwrap();
            let [x, _, dw, dh] = diagram.rect;
            let [left, _, cw, _] = card.rect;
            eprintln!(
                "viewport {width}, callout {callout}, card {:?}, drawing {:?}",
                card.rect, diagram.rect
            );
            assert!(dw > 0. && dh > 0.);
            assert!(
                x >= left - 0.5 && x + dw <= left + cw + 0.5,
                "both ends must fit the card"
            );
            if width < 500. {
                assert!(cw < 360.);
            } else {
                assert!(
                    cw > 500. && dw > dh,
                    "keep the horizontal layout when it fits"
                );
            }
            assert_eq!(
                nodes
                    .iter()
                    .any(|e| !e.exiting && e.role == "note" && diagram.path.starts_with(&e.path)),
                callout
            );
            assert!(card.focusable);
            assert_eq!(card.fill, rune::Color::TRANSPARENT);
            assert!(card.border_color.is_none_or(|border| border.a == 0.));
            assert!(
                !nodes
                    .iter()
                    .any(|e| !e.exiting && e.text.as_deref() == Some("Source"))
            );
        }
    }
}

fn check_chart(rt: &mut Runtime<App>) {
    frame_until(
        rt,
        |rt| texts(rt).contains("After the diagram."),
        "the paragraph after the diagram",
    );
    let visible = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .collect::<Vec<_>>();
    assert_eq!(
        visible
            .iter()
            .filter(|e| e.role == "figure" && e.label.as_deref() == Some("Flowchart"))
            .count(),
        1,
        "{}",
        texts(rt)
    );
    assert!(!texts(rt).contains("Alpha --> Omega"));
    let figure = visible
        .iter()
        .find(|e| e.focusable && e.role == "figure")
        .expect("the diagram itself takes focus");
    let key = figure.key.clone().unwrap();
    rt.update(|_, tx| tx.focus(&key, true));
    rt.frame(0.);
    assert_eq!(keyboard_at(rt).as_ref(), Some(&key));
    use crate::panes::document::outside;
    use crate::screen_tests::menus;
    outside::start_recording_copies();
    press_key(rt, Key::ContextMenu);
    settle(rt, 3);
    assert_eq!(menus::labels(rt), ["Copy diagram code"]);
    press_key(rt, Key::Enter);
    settle(rt, 3);
    assert_eq!(keyboard_at(rt), Some(key));
    assert_eq!(
        outside::finish_recording_copies(),
        ["graph LR\nAlpha --> Omega"]
    );
}

#[test]
fn mermaid_right_click_copies_only_the_chosen_diagram() {
    use crate::panes::document::outside;
    use crate::screen_tests::menus;
    let mut w = SayWindow::new(true);
    let second = "sequenceDiagram\n  Alice->>Bob: Hello";
    store(
        &mut w,
        &format!("{CHART}\n\n```mermaid\n{second}\n```\n\nEnd of reply."),
        Some(stamp()),
    );
    let rt = &mut w.rt;
    frame_until(
        rt,
        |rt| texts(rt).contains("End of reply."),
        "the two diagrams",
    );
    let diagrams: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref() == Some("diagram"))
        .collect();
    assert_eq!(diagrams.len(), 2);
    outside::start_recording_copies();
    for (i, code) in [(1, second), (0, "graph LR\nAlpha --> Omega")] {
        menus::secondary(rt, diagrams[i].rect);
        assert_eq!(menus::labels(rt), ["Copy diagram code"]);
        menus::pick(rt, "Copy diagram code");
        assert_eq!(outside::finish_recording_copies(), [code]);
        outside::start_recording_copies();
    }
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    menus::secondary(rt, diagrams[1].rect);
    menus::pick(rt, "Copy diagram code");
    assert!(outside::finish_recording_copies().is_empty());
    let paragraph = menus::words(rt, "After the diagram.");
    menus::secondary(rt, paragraph.rect);
    assert!(
        menus::labels(rt)
            .iter()
            .any(|label| label == "Copy message")
    );
}

#[test]
fn mermaid_in_a_plain_response_draws_and_preserves_its_source() {
    let mut w = SayWindow::new(false);
    let msg = serde_json::from_value(json!({"messageId":"graph","ordinal":5,"role":"assistant","completedAtMs":5000,"parts":[{"type":"text","text":CHART}]})).unwrap();
    w.rt.update(|s, _| {
        let chats = &mut s.data.transcripts;
        chats.apply_test(&w.key, Update::Turns(vec![msg]));
        // A completed step alone could be commentary. The speech report
        // confirms that this turn ended without a separate `say` message.
        let report = chats
            .of(&w.key)
            .unwrap()
            .speech_report_for_test("graph", false);
        chats.apply_test(&w.key, report);
    });
    check_chart(&mut w.rt);
}

#[test]
fn mermaid_unsupported_diagrams_and_literal_examples_keep_the_source() {
    let mut w = SayWindow::new(true);
    let body = "```mermaid\nunknownKind\nKeep this source\n```\n\n````text\n```mermaid\ngraph LR\nAlpha --> Omega\n```\n````\n\nAfter the example.";
    store(&mut w, body, Some(stamp()));
    frame_until(
        &mut w.rt,
        |rt| texts(rt).contains("After the example."),
        "the paragraph after the example",
    );
    let shown = texts(&w.rt);
    assert!(
        shown.contains("Keep this source") && shown.contains("Alpha --> Omega"),
        "{shown}"
    );
    assert!(
        !w.rt
            .elements()
            .iter()
            .any(|e| !e.exiting && e.role == "figure")
    );
}

#[test]
fn a_stored_warning_after_a_list_has_its_own_heading() {
    let mut w = SayWindow::new(true);
    store(&mut w, BOARD, Some(stamp()));
    verify_warning(&mut w);
}

fn stream(w: &mut SayWindow, source: &str) {
    stream_at(w, source, 1);
}

/// The live reply as the display stream holds it after frame `seq`.
fn stream_at(w: &mut SayWindow, source: &str, seq: u64) {
    w.rt.update(|s, _| {
        s.data
            .transcripts
            .apply_test(&w.key, Update::Activity(Activity::Busy));
        s.data.transcripts.apply_test(
            &w.key,
            Update::Display(
                transcript::display(
                    json!({
                        "seq":seq,"frame":{"kind":"display_gap"},"blocks":[{
                            "messageID":"board", "callId":"report", "order":0,
                            "blockKind":"message", "richUi":stamp(), "text":source
                        }]
                    })
                    .to_string()
                    .as_bytes(),
                )
                .unwrap(),
            ),
        );
    });
}

#[test]
fn a_streamed_warning_survives_the_saved_reply() {
    let mut w = SayWindow::new(true);
    stream(&mut w, BOARD);
    verify_warning(&mut w);
    assert!(w.rt.elements().iter().any(|e| {
        !e.exiting
            && e.fill == w.rt.state.palette.warn.alpha(0.08)
            && e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("reply-board"))
    }));
    assert_eq!(texts(&w.rt).matches("One blocker").count(), 1);
    store(&mut w, BOARD, Some(stamp()));
    verify_warning(&mut w);
    assert_eq!(texts(&w.rt).matches("One blocker").count(), 1);
}

/// The reply the language library's published case streams one byte at a
/// time (`fixtures/occipital-open-callout-v34`).
const OPENING: &str = "Status:\n\n<Callout tone=\"warning\" title=\"Before you merge\">\nCheck CI first.\nThen tag it.\n</Callout>\n\nDone.";

#[test]
fn an_open_callout_keeps_one_card_while_it_streams_closes_and_is_saved() {
    let mut w = SayWindow::new(true);
    let mut cards = std::collections::BTreeSet::new();
    let mut check = |w: &mut SayWindow, words: &str| {
        frame_until(
            &mut w.rt,
            |rt| texts(rt).contains(words),
            "the callout's words so far",
        );
        let shown = texts(&w.rt);
        assert!(
            !shown.contains("<Callout") && !shown.contains("Callout>") && !shown.contains("tone="),
            "markup in chat: {shown}"
        );
        assert_eq!(shown.matches("Before you merge").count(), 1, "{shown}");
        assert_eq!(shown.matches("Status:").count(), 1, "{shown}");
        let notes: Vec<_> =
            w.rt.elements()
                .into_iter()
                .filter(|e| !e.exiting && e.role == "note")
                .collect();
        let [note] = notes.as_slice() else {
            panic!("one card for the callout, not {}: {shown}", notes.len())
        };
        assert_eq!(note.fill, w.rt.state.palette.warn.alpha(0.08));
        cards.insert(note.key.clone().expect("a keyed card"));
    };
    // The card shows once the opening tag's line ends, before any of its
    // words, then fills in, closes, and gives way to the saved message.
    let steps = [
        ("merge\">\n", "Before you merge"),
        ("Check CI", "Check CI"),
        ("Then tag it.", "Then tag it."),
        ("</Callout>\n", "Then tag it."),
        ("Done.", "Done."),
    ];
    for (seq, (upto, words)) in steps.into_iter().enumerate() {
        let end = OPENING.find(upto).unwrap() + upto.len();
        stream_at(&mut w, &OPENING[..end], seq as u64 + 1);
        check(&mut w, words);
    }
    store(&mut w, OPENING, Some(stamp()));
    check(&mut w, "Done.");
    assert_eq!(cards.len(), 1, "the card changed identity: {cards:?}");
}

#[test]
fn media_waits_for_the_finished_reply_but_never_for_an_absent_fetch() {
    let reply = concat!(
        "A café.<Citation source={$$tc(12)} />\n\n",
        "<ImageGroup images={[Artifact(\"art_k1\"), Artifact(\"art_k2\")]} aspect=\"4:3\" caption=\"Inside and out\" />\n\n",
        "<Map places={Parse($$tc(14), \"json\")} aspect=\"16:9\" />\n\n",
        "<LinkCard href=\"https://example.com/menu\" title=\"Café menu\" />",
    );
    let mut w = SayWindow::new(true);
    stream(&mut w, reply);
    let waiting = |rt: &Runtime<App>, label: &str| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.label.as_deref() == Some(label))
            .map(|e| e.rect)
    };
    frame_until(
        &mut w.rt,
        |rt| waiting(rt, "Waiting for map details").is_some(),
        "the provisional map",
    );
    let [_, _, width, height] = waiting(&w.rt, "Waiting for image details").unwrap();
    assert!(width > 0. && (height - (width - 2.) * 0.375).abs() < 1.);
    let [_, _, width, height] = waiting(&w.rt, "Waiting for map details").unwrap();
    assert!(width > 0. && (height - width * 9. / 16.).abs() < 1.);
    let live = texts(&w.rt);
    assert!(live.contains("Inside and out") && !live.contains("Images unavailable"));
    assert!(!live.contains("<ImageGroup") && !live.contains("<Map"));

    let check = |w: &mut SayWindow| {
        store(w, reply, Some(stamp()));
        frame_until(
            &mut w.rt,
            |rt| texts(rt).contains("Café menu"),
            "stored menu",
        );
        // Rune exposes a highlighted range both in the paragraph and as
        // a child mark. Check each representation once, not as two lines.
        let elements = w.rt.elements();
        let mut citations = elements.iter().filter(|e| {
            !e.exiting && e.role == "mark" && e.text.as_deref() == Some("Source unavailable")
        });
        let citation = citations.next().unwrap();
        assert!(citations.next().is_none());
        let paragraph = &elements[citation.parent.unwrap()];
        assert_eq!(
            paragraph.text.as_deref(),
            Some("A café. Source unavailable")
        );
        assert!(citation.visible[2] > 0. && citation.visible[3] > 0.);
        let body = elements
            .iter()
            .filter(|e| !e.exiting && e.role != "mark")
            .filter_map(|e| e.text.as_deref())
            .collect::<Vec<_>>()
            .join("\n");
        for expected in [
            "Source unavailable",
            "Images unavailable",
            "Inside and out",
            "Map unavailable",
            "Café menu",
        ] {
            assert_eq!(body.matches(expected).count(), 1, "{body}");
        }
        assert!(!body.contains("$$tc") && !body.contains("Artifact("));
        assert!(waiting(&w.rt, "Waiting for map details").is_none());
        assert!(waiting(&w.rt, "Waiting for image details").is_none());
    };
    check(&mut w);
    check(&mut SayWindow::new(true));
}

#[test]
fn a_streaming_link_is_never_an_action_until_saved() {
    let mut w = SayWindow::new(true);
    let source =
        "<LinkCard href=\"https://example.com/report\" title=\"Report\" />\n\nLast paragraph.";
    stream(&mut w, source);
    frame_until(
        &mut w.rt,
        |rt| texts(rt).contains("Last paragraph"),
        "end of live link example",
    );
    let active = |rt: &Runtime<App>| {
        rt.elements().iter().any(|e| {
            !e.exiting
                && e.focusable
                && e.label
                    .as_deref()
                    .is_some_and(|label| label.contains("https://example.com/report"))
        })
    };
    assert!(!active(&w.rt));
    store(&mut w, source, Some(stamp()));
    frame_until(&mut w.rt, active, "saved link became available");
}

#[test]
fn the_same_words_without_a_stamp_stay_literal() {
    let mut w = SayWindow::new(true);
    store(&mut w, BOARD, None);
    frame_until(
        &mut w.rt,
        |rt| texts(rt).contains("Being baked by others:"),
        "the unformatted example",
    );
    assert!(texts(&w.rt).contains("<Callout tone="));
    assert!(top_of(&w.rt, "One blocker").is_none());
}

fn sample(bytes: &[u8]) -> Runtime<App> {
    let page = transcript::page(bytes).unwrap();
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        let agent = s.model.agents[0].id.clone();
        s.show_alone(agent.clone());
        s.documents.outside = Some(vec![]);
        let name = &s.agent(&agent).unwrap().name;
        let chat = crate::chat::pane::Chat::from_messages(
            &page.messages,
            name,
            Level::Conversation,
            s.zone(),
        );
        s.put_chat(&agent, chat);
    });
    frame_until(
        &mut rt,
        |rt| texts(rt).contains("nightly backup"),
        "the recorded backup reply",
    );
    rt
}

#[test]
fn all_four_tags_in_the_stamped_recording_draw_and_the_link_opens_by_keyboard() {
    use crate::panes::document::outside::Action;
    let mut rt = sample(include_bytes!(
        "../../../fixtures/phone-reader-head-rich-v3/01-newest-page.json"
    ));
    let display = texts(&rt);
    for words in [
        "3 of 3 copied",
        "Sizes come from",
        "One folder was slow",
        "14 minutes",
        "Nightly backup report",
    ] {
        assert!(display.contains(words), "{words}: {display}");
    }
    for tag in ["Badge", "Styled", "Callout", "LinkCard"] {
        assert!(!display.contains(&format!("<{tag}")), "{tag}: {display}");
    }
    let url = "https://example.com/backups/nightly";
    let link = rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting && e.focusable && e.label.as_deref().is_some_and(|text| text.contains(url))
        })
        .expect("a focusable link showing the destination");
    let key = link.key.unwrap();
    rt.update(|_, tx| tx.focus(&key, true));
    rt.frame(0.);
    assert_eq!(keyboard_at(&rt), Some(key));
    press_key(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.documents.outside.as_deref(),
        Some([Action::Web(url.into())].as_slice())
    );
}

#[test]
fn an_older_catalog_keeps_markdown_and_uses_the_badge_label() {
    let rt = sample(include_bytes!(
        "../../../fixtures/phone-reader-head-rich-v4/01-newest-page.json"
    ));
    let display = texts(&rt);
    assert!(
        display.contains("3 of 3 copied") && display.contains("the backup report"),
        "{display}"
    );
    for raw in [
        "**nightly backup**",
        "<Badge",
        "| Folder |",
        "[the backup report]",
    ] {
        assert!(!display.contains(raw), "{raw}: {display}");
    }
}

#[test]
fn examples_and_invalid_tags_stay_literal_beside_a_valid_badge() {
    let mut w = SayWindow::new(true);
    store(
        &mut w,
        "`<Badge>code</Badge>` and <Badge tone=\"invalid\">literal</Badge>. <Badge text=\"Ready\" />\n\n```\n<Callout>example</Callout>\n```",
        Some(stamp()),
    );
    frame_until(
        &mut w.rt,
        |rt| texts(rt).contains("Ready"),
        "the badge and examples",
    );
    let display = texts(&w.rt);
    for literal in [
        "<Badge>code</Badge>",
        "<Badge tone=\"invalid\">literal</Badge>",
        "<Callout>example</Callout>",
    ] {
        assert!(display.contains(literal), "{literal}: {display}");
    }
    assert!(!display.contains("text=\"Ready\""), "{display}");
}

#[test]
#[ignore = "captures the reply surfaces with the shared off-screen GPU"]
fn capture_four_formats() {
    use rune::render::write_png;
    let path = std::path::PathBuf::from(std::env::var_os("REPLY_CAPTURE").unwrap());
    for (width, height) in [(980, 640), (1280, 800), (1728, 1080)] {
        let mut rt = window_of((width as f32, height as f32));
        let words = "## Board update\n\n- New calls keep their titles.\n- Earlier messages stay in order.\n\n<Callout tone=\"warning\" title=\"One blocker\">\nThe evening print run stopped: 10 order slips came out without a price. Stella is looking into it, and I'm printing the missing slips one at a time. The new page goes to the shop tablet once the prints are right.\n</Callout>\n\n**Being baked by others:**\n\n- Search <Badge tone=\"success\">Passed</Badge>\n- Uploads <Badge tone=\"warning\">Waiting</Badge>\n\n<Styled>Last checked two minutes ago.</Styled>\n\n<LinkCard href=\"https://example.com/report\" title=\"Test report\" description=\"Results for all three systems.\" />";
        let msg=serde_json::from_value(json!({"messageId":"board", "ordinal":5, "role":"assistant", "completedAtMs":5000,
        "parts":[{"type":"message","callId":"report","partKey":"0","text":words}],"richUi":stamp()})).unwrap();
        rt.update(|s, _| {
            let agent = s.model.agents[0].id.clone();
            s.show_alone(agent.clone());
            let chat = crate::chat::pane::Chat::from_messages(
                &[msg],
                "North",
                Level::Conversation,
                s.zone(),
            );
            s.put_chat(&agent, chat);
        });
        frame_until(
            &mut rt,
            |rt| top_of(rt, "One blocker").is_some(),
            "the alert",
        );
        let mut pictures = crate::screen_tests::gpu::Pictures::sized(width, height);
        write_png(
            &path.join(format!("warning-{width}.png")),
            width,
            height,
            &pictures.capture(&mut rt),
        )
        .unwrap();
    }
}
