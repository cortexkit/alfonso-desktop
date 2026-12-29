use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{
    ExactMessage, FIRST, Read, Recorded, Request, SECOND, Tab, hit, land_page, land_whole, letter,
    reached, reads, selected, settle, shell_message, shell_result, template_digest, whole, window,
    window_with_message,
};
use crate::screen_tests::gpu::Pictures;
use crate::state::App;

fn drag_text(
    rt: &mut Runtime<App>,
    matches: impl Fn(&str) -> bool,
    lines: usize,
    through: usize,
) -> String {
    drag_in(rt, matches, |[x, y, w, h], text_w| {
        let line = h / lines as f32;
        (
            (x + 0.5, y + line / 2.),
            (x + w.min(text_w) - 0.5, y + line * (through as f32 - 0.5)),
        )
    })
    .lines()
    .take(through)
    .collect::<Vec<_>>()
    .join("\n")
}

fn drag_in(
    rt: &mut Runtime<App>,
    matches: impl Fn(&str) -> bool,
    points: impl FnOnce([f32; 4], f32) -> ((f32, f32), (f32, f32)),
) -> String {
    let node = rt
        .elements()
        .into_iter()
        .find(|node| {
            node.path.contains("/call-dialog-body/") && node.text.as_deref().is_some_and(&matches)
        })
        .expect("the text to select is in the call body");
    let words = node.text.unwrap();
    let [text_w, _] = node.text_size.expect("measured text");
    let (from, to) = points(node.rect, text_w);
    drag(rt, from, to);
    words
}

fn drag(rt: &mut Runtime<App>, from: (f32, f32), to: (f32, f32)) {
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    rt.frame(0.);
    rt.pointer_move(to.0, to.1);
    rt.frame(0.);
    rt.pointer_up(to.0, to.1);
    settle(rt, 2);
}

fn selection(rt: &mut Runtime<App>) -> Option<String> {
    let mut words = None;
    rt.update(|_, tx| {
        words = tx
            .text_selection()
            .map(|selected| selected.text().to_owned())
    });
    words
}

fn copy_selection(rt: &mut Runtime<App>, passage: &str, surface: &str) {
    assert_eq!(
        selection(rt).as_deref(),
        Some(passage),
        "pointer drag did not select {surface}"
    );
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    copy_key(rt);
    assert_eq!(
        clipboard.content().as_ref().map(|value| value.text()),
        Some(passage),
        "Copy key did not copy {surface}"
    );
    clipboard.set_text("unchanged");
    letter(rt, "c");
    assert_eq!(
        clipboard.content().as_ref().map(|value| value.text()),
        Some(passage),
        "The call's Copy shortcut did not copy {surface}"
    );
}

fn copy_key(rt: &mut Runtime<App>) {
    rt.key(KeyEvent {
        key: Key::Command('c'),
        mods: Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            ..Mods::default()
        },
    });
    settle(rt, 2);
}

#[test]
fn pointer_selects_and_copies_the_provider_page() {
    let mut rt = window((1180., 800.));
    hit(&mut rt, SECOND);
    land_page(&mut rt);
    let words = "let n = after;";
    drag_text(&mut rt, |text| text == words, 1, 1);
    copy_selection(&mut rt, words, "the provider's diff line");
}

#[test]
fn pointer_selects_and_copies_the_built_command_output() {
    let mut rt = window_with_message((1180., 800.), shell_message());
    hit(&mut rt, FIRST);
    let words = "station ready\nwind steady\nclock checked";
    land_whole(&mut rt, Ok(shell_result(words)));
    reached(&mut rt, |rt| super::has_text(rt, words));
    let passage = drag_text(&mut rt, |text| text == words, 3, 2);
    copy_selection(&mut rt, &passage, "the command's View output");
}

#[test]
fn copy_selection_from_expanded_command_output_keeps_blank_lines() {
    let tail: String = (0..100).map(|i| format!("\nObservation {i:03}")).collect();
    let words = format!("station ready\n\n\nwind steady{tail}");
    let mut rt = window_with_message((1180., 800.), shell_message());
    hit(&mut rt, FIRST);
    land_whole(&mut rt, Ok(shell_result(&words)));
    let button = "call-view-4-show";
    reached(&mut rt, |rt| {
        crate::screen_tests::rect_of(rt, button).is_some()
    });
    hit(&mut rt, button);
    let list = "call-view-4-lines";
    reached(&mut rt, |rt| {
        crate::screen_tests::rect_of(rt, list).is_some()
    });
    assert!(!super::has_text(&rt, "Observation 099"));
    rt.update(|_, tx| tx.select_all_text(list));
    settle(&mut rt, 2);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    copy_key(&mut rt);
    assert_eq!(clipboard.content().unwrap().text(), words);
}

fn raw_window() -> Runtime<App> {
    let mut rt = window((1180., 800.));
    hit(&mut rt, FIRST);
    letter(&mut rt, "2");
    land_whole(
        &mut rt,
        Ok(whole("station ready\nwind steady\nclock checked")),
    );
    rt
}

#[test]
fn pointer_selects_and_copies_raw_input() {
    let mut rt = raw_window();
    let passage = drag_text(
        &mut rt,
        |text| text.starts_with("{\n") && text.contains("bounded…"),
        4,
        2,
    );
    copy_selection(&mut rt, &passage, "the Raw input");
}

#[test]
fn pointer_selects_and_copies_raw_output() {
    let mut rt = raw_window();
    let passage = drag_text(
        &mut rt,
        |text| text == "station ready\nwind steady\nclock checked",
        3,
        2,
    );
    copy_selection(&mut rt, &passage, "the Raw output");
}

#[test]
fn pointer_selects_and_copies_the_visible_parts_of_folded_raw_output() {
    use std::fmt::Write as _;

    let output = (1..=35).fold(String::new(), |mut output, line| {
        writeln!(output, "Observation {line:02}").unwrap();
        output
    });
    let mut rt = window((1180., 800.));
    hit(&mut rt, FIRST);
    letter(&mut rt, "2");
    land_whole(&mut rt, Ok(whole(&output)));
    let visible_top = "Observation 01\nObservation 02";
    drag_in(
        &mut rt,
        |text| text.starts_with(visible_top),
        |[x, y, w, _], _| ((x + 0.5, y + 8.5), (x + w.min(160.) - 0.5, y + 25.5)),
    );
    copy_selection(&mut rt, visible_top, "the beginning of folded Raw output");

    hit(&mut rt, "call-show-Output");
    assert!(super::has_text(&rt, "Observation 17"));
}

#[test]
fn pointer_selects_and_copies_tool_metadata() {
    let mut rt = window((1180., 800.));
    rt.update(|s, _| super::super::scenes::show(s, "tool"));
    settle(&mut rt, 3);
    assert_eq!(selected(&rt), Tab::Tool);
    let words = "from AFT";
    drag_text(&mut rt, |text| text == words, 1, 1);
    copy_selection(&mut rt, words, "the Tool tab's provider name");
}

const WRITE_PIN: &str =
    "tp1:write:eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee:1";
const WRITE_BLURB: &str = "Field notes for the station";
const WRITE_START: &str = "# Field notes\nWind is steady";
const WRITE_PICTURE_SIZE: (u32, u32) = (1180, 800);

fn write_window(look_only: bool) -> Runtime<App> {
    let content = (3..=80).fold(WRITE_START.to_owned(), |mut text, line| {
        use std::fmt::Write as _;
        write!(text, "\nObservation {line:02}: the tide gauge is clear.").unwrap();
        text
    });
    let message: alfonso_core::wire::transcript::Message = serde_json::from_value(json!({
        "messageId": "dialog-step", "ordinal": 7, "role": "assistant", "parts": [{
            "type": "tool", "tool": "write", "status": "completed",
            "callKey": "ck_write", "schemaPin": WRITE_PIN,
            "input": {"path": "field-notes.md", "content": content},
            "content": "The file was written."
        }]
    }))
    .unwrap();
    let mut rt = window_with_message((1180., 800.), message.clone());
    if look_only {
        rt.update(|s, _| s.windows.first_mut().gate.look_only());
    }
    hit(&mut rt, FIRST);
    land_whole(
        &mut rt,
        Ok(ExactMessage {
            message,
            unavailable: None,
        }),
    );
    rt
}

fn land_write_page(rt: &mut Runtime<App>) {
    let mut document: Value = serde_json::from_str::<Value>(include_str!(
        "../../../../fixtures/phone-reader-tool-display-v12/04-template.json"
    ))
    .unwrap()["result"]["template"]
        .clone();
    document["profile"] = json!("tool_page");
    document["source"] = json!(format!(
        "<CardHeader title={{input.path}} />\n<ToolText text={WRITE_BLURB:?} />\n<CodeBlock codeString={{input.content}} />"
    ));
    let digest = template_digest(&document);
    let view = reads(rt)
        .iter()
        .find_map(|read| match read {
            Recorded::Page(Request::Page(Read::Views(pins, _)), reply) if pins == &[WRITE_PIN] => {
                Some(reply)
            }
            _ => None,
        })
        .expect("the Write call's provider view request");
    view.send(Ok(serde_json::to_vec(&json!({"result":{"views":{
        WRITE_PIN: {"provider":"aft", "recordSchema":{}, "reads":[], "templateRevision":1, "page":digest}
    }}})).unwrap())).unwrap();
    reached(rt, |rt| {
        reads(rt).iter().any(|read| matches!(
        read, Recorded::Page(Request::Page(Read::Template(template)), _) if template == &digest
    ))
    });
    for read in reads(rt) {
        let (bytes, reply) = match read {
            Recorded::Page(Request::Page(Read::Template(template)), reply)
                if template == &digest =>
            {
                (
                    serde_json::to_vec(&json!({"result":{"template":document}})).unwrap(),
                    reply,
                )
            }
            _ => continue,
        };
        reply.send(Ok(bytes)).unwrap();
    }
    reached(rt, |rt| {
        !super::opened(rt).reads.reading_page() && super::has_text(rt, WRITE_BLURB)
    });
    assert_eq!(selected(rt), Tab::View);
}

fn drag_write_code(rt: &mut Runtime<App>) {
    drag_in(
        rt,
        |text| text.starts_with(WRITE_START),
        |[x, y, w, _], _| {
            // Select the first two visible lines, independent of how many
            // lines are behind Show all.
            ((x + 0.5, y + 7.5), (x + w.min(170.) - 0.5, y + 22.5))
        },
    );
}

fn drag_write_raw(rt: &mut Runtime<App>) {
    drag_in(
        rt,
        |text| text.starts_with("{\n") && text.contains("Observation 80"),
        |[x, y, w, _], _| {
            // Pretty JSON puts the whole Markdown value on one logical line.
            // The Raw card wraps it visually; keep the drag inside that value.
            ((x + 0.5, y + 42.5), (x + w.min(40.) - 0.5, y + 59.5))
        },
    );
}

#[test]
fn pointer_selects_and_copies_write_provider_text() {
    let mut rt = write_window(false);
    land_write_page(&mut rt);
    drag_text(&mut rt, |text| text == WRITE_BLURB, 1, 1);
    copy_selection(&mut rt, WRITE_BLURB, "the Write provider's ToolText");
}

#[test]
fn provider_code_and_copy_are_inside_a_card() {
    let mut rt = write_window(false);
    land_write_page(&mut rt);
    let elements = rt.elements();
    let code = elements
        .iter()
        .find(|node| {
            node.path.contains("/call-dialog-body/")
                && node
                    .text
                    .as_deref()
                    .is_some_and(|text| text.starts_with(WRITE_START))
        })
        .expect("the Write provider's code is drawn");
    let copy = elements
        .iter()
        .find(|node| {
            node.key
                .as_deref()
                .is_some_and(|key| key.starts_with("call-code-copy-"))
        })
        .expect("the Write provider's Copy button is drawn");
    let p = &rt.state.palette;
    let inside = |outer: [f32; 4], inner: [f32; 4]| {
        inner[0] > outer[0]
            && inner[1] > outer[1]
            && inner[0] + inner[2] < outer[0] + outer[2]
            && inner[1] + inner[3] < outer[1] + outer[3]
    };
    let card = elements.iter().find(|node| {
        node.path.contains("/call-dialog-body/")
            && node.fill == p.sheet
            && node.border_color == Some(p.rule)
            && code
                .path
                .strip_prefix(node.path.as_str())
                .is_some_and(|tail| tail.starts_with('/'))
            && inside(node.rect, code.rect)
    });
    assert!(
        card.is_some(),
        "the provider code is not inside the bounds of a white card with a hairline"
    );
    let card = card.unwrap();
    assert!(
        copy.path
            .strip_prefix(card.path.as_str())
            .is_some_and(|tail| tail.starts_with('/'))
            && inside(card.rect, copy.rect)
            && copy.rect[0] > card.rect[0] + card.rect[2] / 2.
            && copy.rect[1] + copy.rect[3] <= code.rect[1],
        "Copy is not inside the card at the top right"
    );
}

#[test]
fn pointer_selects_and_copies_write_provider_code() {
    let mut rt = write_window(false);
    land_write_page(&mut rt);
    drag_write_code(&mut rt);
    copy_selection(&mut rt, WRITE_START, "the Write provider's CodeBlock");

    let copy = rt
        .elements()
        .into_iter()
        .find_map(|node| node.key.filter(|key| key.starts_with("call-code-copy-")))
        .expect("the provider's Copy button");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    hit(&mut rt, &copy);
    let copied = clipboard
        .content()
        .expect("the copy button writes to the clipboard");
    assert!(copied.text().starts_with(WRITE_START));
    assert_eq!(copied.text().lines().count(), 80);
    assert!(super::has_text(
        &rt,
        "Observation 80: the tide gauge is clear."
    ));
    assert!(!super::has_text(
        &rt,
        "Observation 41: the tide gauge is clear."
    ));
    hit(&mut rt, "call-code-all-[2]");
    assert!(super::has_text(&rt, copied.text()));
}

#[test]
fn pointer_selects_and_copies_wrapped_raw_write_input() {
    let mut rt = write_window(false);
    land_write_page(&mut rt);
    letter(&mut rt, "2");
    assert_eq!(selected(&rt), Tab::Raw);
    drag_write_raw(&mut rt);
    let passage = selection(&mut rt).expect("pointer drag across the wrapped Raw Write input");
    assert!(
        passage.starts_with("  \"content\": \"# Field notes\\nWind is steady\\nObservation 03:"),
        "unexpected selection: {passage:?}"
    );
    copy_selection(&mut rt, &passage, "the wrapped Raw Write input");
}

#[test]
fn pointer_cannot_select_write_text_in_a_look_only_window() {
    let mut rt = write_window(true);
    land_write_page(&mut rt);
    drag_write_code(&mut rt);
    assert_eq!(selection(&mut rt), None);
    letter(&mut rt, "2");
    drag_write_raw(&mut rt);
    assert_eq!(selection(&mut rt), None);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    copy_key(&mut rt);
    assert!(clipboard.content().is_none());
}

#[test]
#[ignore = "requires a headless graphics adapter"]
fn write_view_and_raw_selection_have_visible_highlights() {
    let mut rt = write_window(false);
    land_write_page(&mut rt);
    let mut pictures = Pictures::sized(WRITE_PICTURE_SIZE.0, WRITE_PICTURE_SIZE.1);
    check_painted_selection(
        &mut rt,
        &mut pictures,
        "write-view-selected.png",
        drag_write_code,
    );
    letter(&mut rt, "2");
    check_painted_selection(
        &mut rt,
        &mut pictures,
        "write-raw-selected.png",
        drag_write_raw,
    );
}

fn check_painted_selection(
    rt: &mut Runtime<App>,
    pictures: &mut Pictures,
    name: &str,
    select: impl FnOnce(&mut Runtime<App>),
) {
    let (width, height) = WRITE_PICTURE_SIZE;
    let before = pictures.capture(rt);
    select(rt);
    let node = rt
        .elements()
        .into_iter()
        .find(|node| node.selected.is_some())
        .expect("the pointer drag selected the text");
    let selected = pictures.capture(rt);

    // Measure around the start of the selected passage, away from tab and
    // scrollbar hover. A white wash on the light card changes a channel by
    // only a few levels even though the underlying selection exists.
    let [x, y, w, h] = node.rect;
    let mut changed = 0;
    for row in y.ceil() as usize..(y + h.min(70.)).floor() as usize {
        for col in x.ceil() as usize..(x + w.min(140.)).floor() as usize {
            let at = (row * width as usize + col) * 4;
            if (at..at + 3).any(|i| before[i].abs_diff(selected[i]) >= 16) {
                changed += 1;
            }
        }
    }
    println!("{name}: {changed} pixels visibly changed in the text area");
    assert!(
        changed >= 100,
        "{name}: pointer selection was painted too faintly ({changed} pixels)"
    );
    if let Some(folder) = std::env::var_os("ALFONSO_CALL_SELECTION_CAPTURES") {
        let output = std::path::PathBuf::from(folder).join(name);
        rune::render::write_png(&output, width, height, &selected).unwrap();
    }
}
