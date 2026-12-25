use std::{sync::Arc, time::Instant};

use rune::{Key, KeyEvent, Mods, Runtime};

use super::{active, open};
use crate::{
    dialog::SURFACE,
    screen_tests::{rect_of, settle, window_of},
    state::App,
};
use alfonso_core::history::Document;

fn key(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.);
}

fn chord(rt: &mut Runtime<App>, letter: char, shift: bool) {
    key(
        rt,
        Key::Command(letter),
        Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            shift,
            alt: false,
        },
    );
}

fn type_in(rt: &mut Runtime<App>, words: &str) {
    key(rt, Key::Text(words.to_owned()), Mods::default());
}

fn reader(name: &str, mime: &str, text: String) -> Runtime<App> {
    let mut rt = window_of((1250., 850.));
    rt.update(move |s, tx| {
        s.windows.get_mut(tx.window_key()).gate.look_only();
        open(
            s,
            Document::Held {
                known: None,
                name: name.into(),
                mime: mime.into(),
                bytes: Arc::from(text.into_bytes()),
            },
            Some(tx),
        );
    });
    settle(&mut rt, 4);
    rt
}

fn markdown(words: String) -> Runtime<App> {
    reader("Growing notes.md", "text/markdown", words)
}

fn source(words: String) -> Runtime<App> {
    reader("Survey notes.txt", "text/plain", words)
}

fn field_focused(rt: &Runtime<App>) -> bool {
    rt.elements()
        .iter()
        .any(|el| el.focused && el.path.contains("/document-find-field/"))
}

fn count(rt: &Runtime<App>, label: &str) -> bool {
    rt.elements().iter().any(|el| {
        el.key.as_deref() == Some("document-find-count")
            && el.role == "status"
            && el.label.as_deref() == Some(label)
    })
}

fn mark_visible(rt: &Runtime<App>, at: usize) -> bool {
    let key = format!("document-find-match-{at}");
    rt.elements().iter().any(|el| {
        el.key.as_deref() == Some(&key)
            && el.role == "mark"
            && el.visible[3] >= el.rect[3] - 1.
            && el.visible[3] > 0.
    })
}

fn a11y_at<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    if node["key"].as_str() == Some(key) {
        return Some(node);
    }
    node["children"]
        .as_array()?
        .iter()
        .find_map(|child| a11y_at(child, key))
}

#[test]
fn find_esc_closes_only_the_bar_before_the_reader() {
    let mut rt = markdown("The orchard is open.".into());
    chord(&mut rt, 'f', false);
    assert!(
        rect_of(&rt, "document-find-field").is_some(),
        "the find field is built"
    );
    assert!(
        field_focused(&rt),
        "find opens with its field focused; focused element: {:?}",
        rt.elements()
            .iter()
            .find(|el| el.focused)
            .map(|el| &el.path)
    );
    key(&mut rt, Key::Escape, Mods::default());
    assert!(
        active(&rt.state, crate::state::FIRST).is_some(),
        "the first Escape must leave the document open"
    );
    assert!(rect_of(&rt, "document-find-field").is_none());
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.focused && el.key.as_deref() == Some(SURFACE))
    );
    key(&mut rt, Key::Escape, Mods::default());
    assert!(active(&rt.state, crate::state::FIRST).is_none());
}

#[test]
fn find_closing_removes_the_marks() {
    let mut rt = markdown("The orchard was planned before the old orchard closed.".into());
    chord(&mut rt, 'f', false);
    type_in(&mut rt, "orchard");
    assert!(count(&rt, "1 of 2"), "the count is a labelled status");
    let tree = rt.accessibility_json();
    let status = a11y_at(&tree, "document-find-count")
        .expect("the count is exposed to assistive technology");
    assert_eq!(status["role"], "status");
    assert_eq!(status["name"], "1 of 2");
    assert!(mark_visible(&rt, 0));
    assert!(mark_visible(&rt, 1));
    key(&mut rt, Key::Escape, Mods::default());
    assert!(active(&rt.state, crate::state::FIRST).is_some());
    assert!(
        !rt.elements().iter().any(|el| el
            .key
            .as_deref()
            .is_some_and(|key| key.starts_with("document-find-match-"))),
        "closing find must remove every search mark"
    );
}

#[test]
fn find_counts_and_marks_raw_html_where_the_reader_draws_it_as_text() {
    let mut rt = markdown("Replace <name> with **it**.\n\n<div>kept</div>\n".into());
    // Rune sets literal tags apart with directional isolates.
    let texts: Vec<String> = rt
        .elements()
        .into_iter()
        .filter_map(|el| el.text)
        .map(|text| text.replace(['\u{2066}', '\u{2069}'], ""))
        .collect();
    assert!(
        texts.iter().any(|text| text == "Replace <name> with it."),
        "the reader draws raw HTML as the words written; texts: {texts:?}"
    );
    chord(&mut rt, 'f', false);
    type_in(&mut rt, "<name>");
    assert!(
        count(&rt, "1 of 1"),
        "find matches raw HTML where the reader draws it"
    );
    assert!(mark_visible(&rt, 0));
}

#[test]
fn find_match_after_front_matter_reveals_the_body_text() {
    let mut rt = markdown(format!(
        "---\r\ntitle: Élan\r\nexample: |\r\n  ```\r\n---\r\n{}A **silent orchard**.\n",
        "A field path without shade.\n\n".repeat(80)
    ));
    chord(&mut rt, 'f', false);
    type_in(&mut rt, "silent orchard");
    assert!(count(&rt, "1 of 1"));
    assert!(
        mark_visible(&rt, 0),
        "find reveals the result below front matter"
    );
    let words = rt
        .elements()
        .into_iter()
        .find(|el| el.visible[3] > 0. && el.text.as_deref() == Some("A silent orchard."))
        .expect("find scrolls to the formatted paragraph");
    let mark = rect_of(&rt, "document-find-match-0").unwrap();
    assert!(mark[1] >= words.rect[1] && mark[1] < words.rect[1] + words.rect[3]);
}

#[test]
fn find_steps_wrap_and_reveal_in_a_long_markdown_document() {
    let mut rt = markdown(format!(
        "An orchard at the top.\n\n{}Final orchard.",
        "A field path without shade.\n\n".repeat(100)
    ));
    chord(&mut rt, 'f', false);
    type_in(&mut rt, "orchard");
    assert!(count(&rt, "1 of 2"));
    assert!(mark_visible(&rt, 0));
    assert!(!mark_visible(&rt, 1));
    key(
        &mut rt,
        Key::Enter,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert!(count(&rt, "2 of 2"));
    assert!(mark_visible(&rt, 1));
    key(&mut rt, Key::Enter, Mods::default());
    assert!(count(&rt, "1 of 2"));
    assert!(mark_visible(&rt, 0));
    rt.update(|_, tx| tx.focus(SURFACE, false));
    chord(&mut rt, 'g', false);
    assert!(count(&rt, "2 of 2"));
    assert!(mark_visible(&rt, 1));
    chord(&mut rt, 'g', true);
    assert!(count(&rt, "1 of 2"));
    assert!(mark_visible(&rt, 0));
    chord(&mut rt, 'f', false);
    type_in(&mut rt, "greenhouse");
    assert!(
        count(&rt, "No matches"),
        "refocusing selects the previous query"
    );
}

#[test]
fn find_reveals_a_mark_inside_an_unbuilt_source_block() {
    let mut rt = source(format!(
        "First orchard\n{}Final orchard\n",
        "A field path without shade.\n".repeat(1_000)
    ));
    let last = "source-block-62";
    assert!(rect_of(&rt, last).is_none(), "the target starts unbuilt");
    chord(&mut rt, 'f', false);
    type_in(&mut rt, "orchard");
    assert!(count(&rt, "1 of 2"));
    assert!(mark_visible(&rt, 0));
    assert!(
        rect_of(&rt, last).is_none(),
        "the first match did not mount the far block"
    );
    key(&mut rt, Key::Enter, Mods::default());
    assert!(count(&rt, "2 of 2"));
    assert!(
        mark_visible(&rt, 1),
        "the mark in the unbuilt Source block must be brought into sight"
    );
}

#[test]
fn find_a_letter_rebuilds_no_pane_behind_the_reader() {
    let mut rt = markdown("First orchard, then another orchard.".into());
    chord(&mut rt, 'f', false);
    settle(&mut rt, 4);
    let (built, writes) =
        crate::screen_tests::pane_cells::panes_built(&mut rt, |rt| type_in(rt, "o"));
    assert!(
        built.is_empty(),
        "typing built {built:?} after writing {writes:?}"
    );
    assert!(count(&rt, "1 of 3"));
}

#[test]
fn find_in_an_ask_requires_a_document_and_works_from_the_answer_field() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        super::scenes::attached(s, None);
    });
    settle(&mut rt, 4);
    chord(&mut rt, 'f', false);
    assert!(rect_of(&rt, "document-find-field").is_none());

    rt.update(|s, tx| crate::panes::ask_dialog::set_reading(s, Some(0), Some(tx)));
    settle(&mut rt, 4);
    let editor = rect_of(&rt, "ask-own-words").expect("the ask still shows its answer field");
    crate::screen_tests::click(&mut rt, editor);
    settle(&mut rt, 2);
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.focused && el.path.contains("ask-own-words"))
    );
    let before = rt.accessibility_json();
    let label = a11y_at(&before, SURFACE).unwrap()["name"].clone();
    assert!(label.as_str().is_some_and(|label| !label.is_empty()));
    let head = rect_of(&rt, "document-header").unwrap();
    let body = rect_of(&rt, "reader-markdown").unwrap();
    let foot = rect_of(&rt, crate::dialog::FOOT).unwrap();
    // The file beside an ask has no foot of its own: the ask's foot offers
    // Find, and says what Esc closes while the find field is open.
    let foot_says = |rt: &Runtime<App>, words: &str| {
        rt.elements()
            .iter()
            .any(|el| el.path.contains(crate::dialog::FOOT) && el.text.as_deref() == Some(words))
    };
    assert!(foot_says(&rt, "Find"));
    assert!(!foot_says(&rt, "Close find"));
    chord(&mut rt, 'f', false);
    assert!(field_focused(&rt));
    assert!(foot_says(&rt, "Close find"));
    assert!(foot_says(&rt, "Next"));
    type_in(&mut rt, "north");
    assert!(count(&rt, "1 of 2"));
    let after = rt.accessibility_json();
    assert_eq!(a11y_at(&after, SURFACE).unwrap()["name"], label);
    assert!(
        a11y_at(&after, "document-name").is_none(),
        "the replaced title isn't spoken twice"
    );
    assert_eq!(rect_of(&rt, "document-header"), Some(head));
    assert_eq!(rect_of(&rt, "reader-markdown"), Some(body));
    assert_eq!(rect_of(&rt, crate::dialog::FOOT), Some(foot));
    key(&mut rt, Key::Escape, Mods::default());
    assert!(active(&rt.state, crate::state::FIRST).is_some());
    assert!(rect_of(&rt, "document-find-field").is_none());
}

#[test]
fn find_does_not_open_over_a_picture() {
    let mut rt = window_of((1250., 850.));
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        super::scenes::large_picture(s, 0);
    });
    settle(&mut rt, 4);
    assert!(rect_of(&rt, "reader-image").is_some());
    chord(&mut rt, 'f', false);
    assert!(rect_of(&rt, "document-find-field").is_none());
    assert!(
        !rt.elements()
            .iter()
            .any(|el| el.text.as_deref() == Some("Find"))
    );
}

#[test]
fn find_closes_when_leaving_source_for_a_page() {
    let mut rt = window_of((1250., 850.));
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        super::native_page::scene(s, true);
    });
    settle(&mut rt, 4);
    chord(&mut rt, 'f', false);
    assert!(field_focused(&rt));
    let page = rect_of(&rt, "document-face-Page").expect("the Page command is beside find");
    crate::screen_tests::click(&mut rt, page);
    settle(&mut rt, 2);
    assert!(rect_of(&rt, "document-find-field").is_none());
    chord(&mut rt, 'f', false);
    assert!(rect_of(&rt, "document-find-field").is_none());
    assert!(
        !rt.elements()
            .iter()
            .any(|el| el.text.as_deref() == Some("Find"))
    );
}

#[test]
fn find_narrow_standalone_keeps_the_dialog_name_and_body_position() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| super::scenes::find(s, super::scenes::FindScene::Narrow));
    settle(&mut rt, 3);
    let tree = rt.accessibility_json();
    let name = &a11y_at(&tree, SURFACE).unwrap()["name"];
    assert!(
        name.as_str()
            .is_some_and(|name| name.contains("PlantingPlanBefore"))
    );
    assert!(rect_of(&rt, "document-name").is_none());
    let body = rect_of(&rt, "reader-markdown");
    chord(&mut rt, 'f', false);
    type_in(&mut rt, &"a very long word for a narrow header ".repeat(5));
    assert!(count(&rt, "No matches"));
    let count = rect_of(&rt, "document-find-count").unwrap();
    let editor = rt
        .elements()
        .into_iter()
        .find(|el| el.focused && el.path.contains("/document-find-field/"))
        .unwrap();
    assert!(
        editor.rect[0] + editor.rect[2] <= count[0],
        "typed text cannot enter the count's slot"
    );
    key(&mut rt, Key::Escape, Mods::default());
    assert!(rect_of(&rt, "document-name").is_some());
    assert_eq!(rect_of(&rt, "reader-markdown"), body);
    assert_eq!(
        &a11y_at(&rt.accessibility_json(), SURFACE).unwrap()["name"],
        name
    );
}

#[test]
fn find_narrow_standalone_still_opens_the_file_menu_by_key() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        super::scenes::find(s, super::scenes::FindScene::Narrow);
    });
    settle(&mut rt, 3);
    chord(&mut rt, 'f', false);
    assert!(field_focused(&rt));
    assert!(
        !rt.elements()
            .iter()
            .any(|el| el.label.as_deref() == Some("Open in…"))
    );
    chord(&mut rt, 'o', true);
    settle(&mut rt, 2);
    assert!(
        rt.elements().iter().any(|el| {
            el.role == "menuitem"
                && el.label.as_deref() == Some("Open in default app")
                && el.visible[3] > 0.
        }),
        "the shortcut still opens a visible menu with the Open in button replaced"
    );
}

#[test]
fn find_respects_escape_in_a_note_field() {
    let mut rt = window_of((1250., 850.));
    rt.update(|s, _| super::scenes::note_scene(s, super::scenes::NoteScene::Rest));
    settle(&mut rt, 4);
    chord(&mut rt, 'f', false);
    type_in(&mut rt, "tail");
    assert!(mark_visible(&rt, 0));
    rt.update(super::notes::whole);
    settle(&mut rt, 4);
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.focused && el.key.as_deref() == Some("note-text"))
    );
    key(&mut rt, Key::Escape, Mods::default());
    assert!(active(&rt.state, crate::state::FIRST).is_some());
    assert!(rect_of(&rt, "note-text").is_none());
    assert!(mark_visible(&rt, 0), "keeping a note leaves find as it was");
}

#[test]
fn find_release_timing() {
    if cfg!(debug_assertions) {
        return;
    }
    let paragraph = "The eastern orchard sits behind a long stone wall. Measurements vary by season, and the teams leave a marker by each gate to note how long the soil stays dry. Each week a gardener walks the same circuit, checks the lower beds, and puts the readings in the log next to the gate. We check the log when it rains.\n\n";
    let paragraphs = 300_000 / paragraph.len();
    let md = paragraph.repeat(paragraphs);
    let lines = "The eastern orchard sits behind a long stone wall.\n".repeat(20_000);
    for (kind, mut rt, expected) in [
        (
            format!("Markdown ({} bytes)", md.len()),
            markdown(md),
            format!("1 of {paragraphs}"),
        ),
        (
            "Source (20000 lines)".into(),
            source(lines),
            "1 of 20000".into(),
        ),
    ] {
        let start = Instant::now();
        chord(&mut rt, 'f', false);
        let opened = start.elapsed();
        assert!(field_focused(&rt));
        type_in(&mut rt, "o");
        let start = Instant::now();
        type_in(&mut rt, "r");
        let typed = start.elapsed();
        assert!(count(&rt, &expected));
        eprintln!(
            "reader find {kind}: open {:.2} ms; second letter {:.2} ms",
            opened.as_secs_f64() * 1000.,
            typed.as_secs_f64() * 1000.
        );
    }
}
