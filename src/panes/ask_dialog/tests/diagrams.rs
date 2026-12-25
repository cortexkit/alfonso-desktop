use super::*;
use crate::screen_tests::menus;

#[test]
#[ignore = "needs a headless graphics adapter"]
fn capture_ask_diagrams() {
    for (width, reply, file) in [(1400, true, "thread.png"), (980, false, "context.png")] {
        let mut rt = example(width as f32, reply, SEQUENCE);
        let mut pictures = crate::screen_tests::gpu::Pictures::sized(width, 1200);
        let rgba = pictures.capture(&mut rt);
        rune::render::write_png(std::path::Path::new(file), width, 1200, &rgba).unwrap();
    }
}

const SEQUENCE: &str = "sequenceDiagram
    participant H as Order page and tills
    participant A as Box
    H->>A: This order has 2 slips
    H->>A: Slip 2: print the price
    Note over A: Price waits for slip 1 (the cake)
    Note over H: Slip 1 is dropped at the till and never sent
    alt Today
        Note over A: Waits the full 2 minutes, then prints it
    else With the notice
        H->>A: Slip 1 will not come
        Note over A: Prints the price at once
    end
    A-->>H: Printed slip";

fn example(width: f32, in_reply: bool, code: &'static str) -> Runtime<App> {
    let mut rt = window_of((width, 1200.));
    rt.update(move |s, _| {
        let mut ask = scenes::long_ask(s, 0);
        ask.q = "Should the price print as soon as the cake is cancelled?".into();
        ask.why = None;
        ask.scope = None;
        ask.context = None;
        let words = format!("How it works:\n\n```mermaid\n{code}\n```\n\nA price still waits for a cake that was sent.");
        if in_reply {
            ask.thread.truncate(2);
            ask.thread[0].text = "What if the cake never arrives?".into();
            ask.thread[1].text = words;
        } else {
            ask.thread.clear();
            ask.context = Some(words);
        }
        scenes::show_long(s, ask, width - 80., None);
    });
    settle(&mut rt, 6);
    rt
}

#[test]
fn mermaid_fits_the_ask_context_and_clarification_bubble() {
    for (reply, container) in [(true, "ask-bubble-1"), (false, "ask-passage-context")] {
        let mut rt = example(1728., reply, SEQUENCE);
        for width in [1728., 980., 740., 1728.] {
            rt.set_viewport((width, 1200.), 1.);
            settle(&mut rt, 6);
            let outer = element(&rt, container);
            let drawing = element(&rt, "diagram");
            assert!(drawing.path.starts_with(&outer.path));
            let [x, _, w, h] = drawing.rect;
            let [left, _, room, _] = outer.rect;
            assert!(
                w > 0. && h > 0. && x >= left - 0.5 && x + w <= left + room + 0.5,
                "{container} at {width}: {:?} inside {:?}",
                drawing.rect,
                outer.rect
            );
            assert!(rt.elements().iter().any(|e| {
                !e.exiting
                    && e.text
                        .as_deref()
                        .is_some_and(|s| s.contains("A price still waits"))
            }));
        }
    }
}

#[test]
fn mermaid_menu_in_a_clarification_keeps_the_ask_open() {
    let code = "graph LR\nAlpha --> Omega";
    let mut rt = example(1400., true, code);
    let id = opened(&rt).unwrap();
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let drawing = element(&rt, "diagram");
    menus::secondary(&mut rt, drawing.rect);
    assert_eq!(menus::labels(&rt), ["Copy diagram code"]);
    menus::pick(&mut rt, "Copy diagram code");
    assert_eq!(clipboard.content().unwrap().text(), code);
    let figure = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "figure" && drawing.path.starts_with(&e.path))
        .unwrap();
    let key = figure.key.unwrap();
    rt.update(move |_, tx| tx.focus(&key, true));
    settle(&mut rt, 2);
    press(&mut rt, Key::ContextMenu);
    assert_eq!(menus::labels(&rt), ["Copy diagram code"]);
    press(&mut rt, Key::Escape);
    assert_eq!(opened(&rt), Some(id));
    let words = menus::words(&rt, "How it works:");
    menus::secondary(&mut rt, words.rect);
    assert_eq!(menus::labels(&rt), ["Copy message", "Quote message"]);
}
