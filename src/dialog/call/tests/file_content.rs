use rune::{Runtime, runtime::ElementInfo};

use super::{active_mut, hit, letter, rect_of, scenes, settle, window_of};
use crate::{
    screen_tests::{click, gpu::Pictures},
    state::App,
};

const SOURCE: &str = "call-file-content-[1]-source";
const FORMATTED: &str = "call-file-content-[1]-formatted";
const FOLD: &str = "call-file-content-[1]-all";
const COPY: &str = "call-file-content-[1]-copy";
const SENDING: &str = "# Sending\n\nA held message is **sent again** once the runner is back.\n";
const SIZE: (u32, u32) = (1000, 800);

fn write(name: &str) -> Runtime<App> {
    let mut rt = window_of((SIZE.0 as f32, SIZE.1 as f32));
    let (_, show) = scenes::FILE_SCENES
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap();
    rt.update(|s, _| show(s));
    settle(&mut rt, 3);
    rt
}

fn element(rt: &Runtime<App>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|node| node.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} did not draw"))
}

#[test]
fn written_markdown_opens_formatted_and_switches_to_source() {
    let mut rt = write("call-write-markdown");
    assert!(
        rect_of(&rt, FORMATTED).is_some(),
        "a written Markdown file did not open Formatted"
    );
    assert!(rect_of(&rt, SOURCE).is_none());
    let formatted = element(&rt, FORMATTED);
    assert!(
        rt.elements().iter().any(|node| {
            node.path.starts_with(&formatted.path) && node.text.as_deref() == Some("Sending")
        }),
        "the heading should draw without its Markdown marker"
    );

    let segment = |rt: &Runtime<App>, label: &str| {
        rt.elements()
            .into_iter()
            .find(|node| {
                node.path.contains("call-file-content-[1]-face/")
                    && node.label.as_deref() == Some(label)
            })
            .unwrap_or_else(|| panic!("the {label} choice did not draw"))
    };
    assert!(segment(&rt, "Formatted").item_selected);
    let source = segment(&rt, "Source");
    click(&mut rt, source.rect);
    settle(&mut rt, 2);
    assert!(segment(&rt, "Source").item_selected);
    assert_eq!(element(&rt, SOURCE).text.as_deref(), Some(SENDING));
    assert!(rect_of(&rt, FORMATTED).is_none());
}

#[test]
fn written_code_uses_language_colours_and_plain_text_has_no_switch() {
    let mut rt = write("call-write-code");
    let code = element(&rt, SOURCE);
    assert!(code.text.as_ref().unwrap().starts_with("fn send("));
    assert!(rect_of(&rt, FOLD).is_none());
    let mut pictures = Pictures::sized(SIZE.0, SIZE.1);
    let coloured = pictures.capture(&mut rt);
    // Keep the text, card and its geometry the same. A file name no
    // highlighter knows should remove only the colours inside the text.
    rt.update(|s, _| {
        use alfonso_core::panes::call_dialog::page::{DisplayText, TreeNode, TreeValue};
        let opened = active_mut(s, crate::state::FIRST).unwrap();
        let TreeNode::Component { props, .. } = &mut opened.scene_page.as_mut().unwrap().blocks[1]
        else {
            panic!("the Write scene did not hold a FileContent part");
        };
        props
            .iter_mut()
            .find(|(key, _)| key.as_str() == "path")
            .unwrap()
            .1 = TreeValue::String(DisplayText::new("src/send.txt"));
    });
    settle(&mut rt, 2);
    assert_eq!(element(&rt, SOURCE).rect, code.rect);
    let plain = pictures.capture(&mut rt);
    let [x, y, _, _] = code.rect;
    let [w, h] = code.text_size.unwrap();
    let mut changed = 0;
    for row in y.floor() as usize..(y + h).ceil() as usize {
        for col in x.floor() as usize..(x + w).ceil() as usize {
            let at = (row * SIZE.0 as usize + col) * 4;
            changed += usize::from(coloured[at..at + 3] != plain[at..at + 3]);
        }
    }
    assert!(
        changed > 20,
        "the Rust file painted like the same plain text ({changed} changed pixels)"
    );
    let rt = write("call-write-plain");
    assert_eq!(
        element(&rt, SOURCE).text.as_deref(),
        Some("Check the held messages.\nThen restart.\n")
    );
    assert!(rect_of(&rt, "call-file-content-[1]-face").is_none());
}

#[test]
fn written_preview_shows_only_its_lines_but_copy_keeps_the_whole_file() {
    let mut rt = write("call-write-long");
    let preview = format!(
        "fn send(sent: Message) {{\n{}",
        "    queue.push(sent);\n".repeat(16)
    );
    let full =
        format!("{preview}    queue.push(sent);\n    queue.push(sent);\n    notify(sent);\n}}\n");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    assert_eq!(element(&rt, SOURCE).text.as_deref(), Some(preview.as_str()));
    hit(&mut rt, COPY);
    assert_eq!(clipboard.content().unwrap().text(), full);
    hit(&mut rt, FOLD);
    assert_eq!(element(&rt, SOURCE).text.as_deref(), Some(full.as_str()));
    assert!(rect_of(&rt, FOLD).is_none());

    clipboard.set_text("unchanged");
    letter(&mut rt, "c");
    // The sample page also includes the provider heading, which the page's
    // keyboard copy includes along with the exact source.
    assert!(clipboard.content().unwrap().text().ends_with(&full));
}
