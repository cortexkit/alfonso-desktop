use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

use super::{App, Dialog, Reply, SURFACE, active, open, sample_key, scenes};
use crate::screen_tests::{
    menus::{dismiss, labels, pick, secondary},
    rect_of, settle, top_of, window_of,
};

fn reader(markdown: &str, attached: bool) -> Runtime<App> {
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, tx| {
        if attached {
            scenes::files(s, 180);
            scenes::attached(s, Some(0));
            let key = sample_key(&active(s, tx.window_key()).unwrap().document);
            let content = scenes::content("text/markdown", markdown.as_bytes().to_vec());
            s.documents
                .samples
                .insert(key, Reply::Stored(None, content));
        } else {
            scenes::files(s, 180);
            s.documents.samples.insert(
                scenes::MARKDOWN_PATH.into(),
                Reply::File(markdown.as_bytes().to_vec().into()),
            );
            open(
                s,
                scenes::file(scenes::MARKDOWN_PATH, None, false),
                Some(tx),
            );
        }
    });
    settle(&mut rt, 4);
    rt
}

#[test]
fn reader_open_in_menu_has_copy_folder_path_below_copy_path() {
    let mut rt = reader("# Station", false);
    let anchor = super::draw::file_menu_key(active(&rt.state, crate::state::FIRST).unwrap());
    let rect = rect_of(&rt, &anchor).expect("the reader has an Open in button");
    crate::screen_tests::click(&mut rt, rect);
    settle(&mut rt, 3);
    assert!(labels(&rt).ends_with(&["Copy path".into(), "Copy folder path".into()]));
    assert_eq!(
        rt.state
            .windows
            .first()
            .menu
            .as_ref()
            .unwrap()
            .separator_positions(),
        &[3]
    );

    for apps in [Err("Lookup failed".into()), Ok(Vec::new())] {
        rt.update(move |s, _| super::outside::show_menu(s, crate::state::FIRST, Some(apps)));
        settle(&mut rt, 3);
        assert_eq!(
            rt.state
                .windows
                .first()
                .menu
                .as_ref()
                .unwrap()
                .separator_positions(),
            &[3]
        );
    }

    rt.update(|s, _| {
        super::outside::show_menu(s, crate::state::FIRST, Some(Ok(scenes::sample_apps())))
    });
    settle(&mut rt, 3);
    assert!(
        labels(&rt).ends_with(&[
            "Open in default app".into(),
            alfonso_core::panes::document::FileCommand::ShowInFolder
                .label()
                .into(),
            "Copy path".into(),
            "Copy folder path".into(),
        ])
    );
    assert_eq!(
        rt.state
            .windows
            .first()
            .menu
            .as_ref()
            .unwrap()
            .separator_positions(),
        &[4, 6],
        "separate the app choices and the two copy commands from the open and reveal commands"
    );
}

fn paragraph(rt: &Runtime<App>, words: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| {
            // Markdown isolates paths from the direction of the surrounding text.
            e.path.contains("reader-markdown/")
                && e.text
                    .as_deref()
                    .is_some_and(|text| text.replace(['\u{2066}', '\u{2069}'], "") == words)
        })
        .unwrap_or_else(|| panic!("reader did not draw {words:?}"))
}

fn selected(rt: &mut Runtime<App>) -> Option<String> {
    let mut text = None;
    rt.update(|_, tx| text = tx.text_selection().map(|selection| selection.text().into()));
    text
}

fn select(rt: &mut Runtime<App>, words: &str, range: std::ops::Range<usize>) -> [f32; 4] {
    let text = paragraph(rt, words);
    let rendered = text.text.as_deref().unwrap();
    let bytes = if range == (0..words.len()) {
        0..rendered.len()
    } else {
        assert_eq!(rendered, words);
        range.clone()
    };
    rt.update(|_, tx| tx.select_text(text.path, bytes));
    settle(rt, 2);
    assert_eq!(selected(rt).as_deref(), Some(&words[range]));
    text.visible
}

fn drag(rt: &mut Runtime<App>, start: &ElementInfo, end: &ElementInfo) {
    let x0 = start.rect[0] + 0.5;
    let y0 = start.rect[1] + start.text_style.as_ref().unwrap().line_height / 2.;
    let x1 = end.rect[0] + end.text_size.unwrap()[0] + 4.;
    let y1 = end.rect[1] + end.rect[3] / 2.;
    rt.pointer_move(x0, y0);
    rt.pointer_down(x0, y0);
    rt.pointer_move(x1, y1);
    rt.pointer_up(x1, y1);
    settle(rt, 2);
}

#[test]
fn right_clicking_a_markdown_link_leaves_the_menu_to_the_app() {
    const WORDS: &str = "Release notes";
    const LINK: &str = "[Release notes](https://example.com/notes)";
    let hit = |e: ElementInfo| [e.rect[0], e.rect[1], e.text_size.unwrap()[0], e.rect[3]];
    let size = (420., 200.);
    let mut plain = rune::App::new(rune::AppSpec::new("Reader", size, App::new, |s, _| {
        let s = &crate::state::InWindow::new(s, crate::state::FIRST);
        super::draw::markdown(s, LINK.into(), |_, _, _| {}).key("reader-markdown")
    }))
    .headless_runtime(size, rune::Env::new(false, 1.));
    // This window is not testing the selectable-text Copy menu.
    plain.update(|s, _| s.windows.first_mut().gate.look_only());
    settle(&mut plain, 2);
    let at = hit(paragraph(&plain, WORDS));
    secondary(&mut plain, at);
    assert!(
        plain.popup_menu().is_none(),
        "Rune opened its link menu without an app menu"
    );
    assert!(labels(&plain).is_empty());

    let mut reader = reader(LINK, false);
    select(&mut reader, WORDS, 0..WORDS.len());
    let at = hit(paragraph(&reader, WORDS));
    right_click(&mut reader, at);
    assert_eq!(labels(&reader), ["Open Link", "Copy Link", "Copy"]);
    assert!(reader.popup_menu().is_none());
}

/// A right click as a pointer makes it, which comes to the place first.
fn right_click(rt: &mut Runtime<App>, at: [f32; 4]) {
    rt.pointer_move(at[0] + at[2] / 2., at[1] + at[3] / 2.);
    settle(rt, 1);
    secondary(rt, at);
}

/// The line of the document that says `words`, where its first word is.
fn at_words(rt: &Runtime<App>, words: &str) -> [f32; 4] {
    let line = paragraph(rt, words);
    [line.rect[0], line.rect[1], 40., line.rect[3]]
}

/// A window that notes what would leave it for the system.
fn noting(markdown: &str) -> Runtime<App> {
    let mut rt = reader(markdown, false);
    rt.update(|s, _| {
        s.model.source = alfonso_core::model::Source::Live;
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        s.documents.outside = Some(Vec::new());
    });
    settle(&mut rt, 2);
    rt
}

fn left_for(rt: &Runtime<App>) -> Vec<super::outside::Action> {
    rt.state.documents.outside.clone().unwrap()
}

#[test]
fn a_right_click_on_a_link_opens_it_or_copies_its_address() {
    const ADDRESS: &str = "https://example.com/notes?of=may";
    let mut rt = noting(&format!("[Release notes]({ADDRESS}) of May"));
    let words = "Release notes of May";
    super::outside::start_recording_copies();
    let at = at_words(&rt, words);
    right_click(&mut rt, at);
    assert_eq!(labels(&rt), ["Open Link", "Copy Link"]);
    pick(&mut rt, "Copy Link");
    assert_eq!(super::outside::finish_recording_copies(), [ADDRESS]);
    assert!(left_for(&rt).is_empty());
    right_click(&mut rt, at);
    pick(&mut rt, "Open Link");
    assert_eq!(left_for(&rt), [super::outside::Action::Web(ADDRESS.into())]);
}

#[test]
fn a_link_shows_its_whole_address_while_the_pointer_rests_on_it() {
    let mut rt = noting("[Release notes](https://example.com/a/\u{202e}b) of May");
    let [x, y, w, h] = at_words(&rt, "Release notes of May");
    rt.pointer_move(x + w / 2., y + h / 2.);
    for _ in 0..60 {
        rt.frame(0.05);
    }
    let (tip, _) = rt.help_tooltip().expect("the link has a tip");
    assert_eq!(
        tip.replace('\u{200b}', ""),
        r"https://example.com/a/\u{202E}b"
    );
}

/// Asked by a press, by the keyboard and from the menu alike; only the
/// question's own button opens the link.
#[test]
fn a_link_that_names_another_site_opens_only_after_its_question() {
    use crate::dialog::link_question::{CANCEL, OPEN};
    const WORDS: &str = "github.com/login to sign in";
    let web = super::outside::Action::Web("https://evil.example/login".into());
    let mut rt = noting("[github.com/login](https://evil.example/login) to sign in");
    let at = at_words(&rt, WORDS);
    let asked = |rt: &Runtime<App>| rect_of(rt, OPEN).is_some();
    let enter = |rt: &mut Runtime<App>| {
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        settle(rt, 3);
    };

    crate::screen_tests::click(&mut rt, at);
    settle(&mut rt, 3);
    assert!(asked(&rt));
    for words in [
        "This link says github.com, but it leads to evil.example.",
        "https://evil.example/login",
        "Open evil.example",
        "Cancel",
    ] {
        assert!(top_of(&rt, words).is_some(), "{words}");
    }
    // Return on the question itself opens nothing.
    enter(&mut rt);
    assert!(!asked(&rt) && active(&rt.state, crate::state::FIRST).is_some());

    right_click(&mut rt, at);
    pick(&mut rt, "Open Link");
    assert!(asked(&rt));
    let cancel = rect_of(&rt, CANCEL).unwrap();
    crate::screen_tests::click(&mut rt, cancel);
    settle(&mut rt, 3);
    assert!(!asked(&rt) && left_for(&rt).is_empty());

    crate::screen_tests::click(&mut rt, at);
    settle(&mut rt, 3);
    let open = rect_of(&rt, OPEN).unwrap();
    crate::screen_tests::click(&mut rt, open);
    settle(&mut rt, 3);
    assert!(!asked(&rt) && active(&rt.state, crate::state::FIRST).is_some());
    assert_eq!(left_for(&rt), [web]);
}

#[test]
fn document_menu_copy_uses_the_words_selected_at_right_click_even_after_selection_is_dropped() {
    let words = "Did the build pass?";
    let mut rt = reader(words, false);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let hit = select(&mut rt, words, 3..14);
    secondary(&mut rt, hit);
    assert_eq!(labels(&rt), ["Copy"]);
    assert!(selected(&mut rt).is_none());
    assert!(clipboard.content().is_none());
    pick(&mut rt, "Copy");
    assert_eq!(clipboard.content().unwrap().text(), " the build ");
}

#[test]
fn document_menu_does_not_open_for_no_selection_or_only_blanks() {
    let words = "Before after";
    let mut rt = reader(words, false);
    let hit = paragraph(&rt, words).visible;
    assert!(selected(&mut rt).is_none());
    secondary(&mut rt, hit);
    assert!(rect_of(&rt, crate::menu::SURFACE).is_none());
    let hit = select(&mut rt, words, 6..7);
    secondary(&mut rt, hit);
    assert!(rect_of(&rt, crate::menu::SURFACE).is_none());
}

#[test]
fn document_menu_opens_the_path_selected_at_right_click_and_can_go_back_to_reader_or_ask() {
    let words = "./season.md";
    for attached in [false, true] {
        let mut rt = reader(words, attached);
        let original = active(&rt.state, crate::state::FIRST)
            .unwrap()
            .document
            .clone();
        let text = paragraph(&rt, words);
        drag(&mut rt, &text, &text);
        assert_eq!(selected(&mut rt).as_deref(), Some(words));
        secondary(&mut rt, text.visible);
        let expected: &[_] = if attached {
            &["Copy", "Quote", "Open season.md"]
        } else {
            &["Copy", "Open season.md"]
        };
        assert_eq!(labels(&rt), expected);
        assert!(selected(&mut rt).is_none());
        pick(&mut rt, "Open season.md");
        assert!(matches!(
            rt.state.windows.first().dialog.as_ref(),
            Some(Dialog::Document(view)) if view.document == scenes::file(scenes::SIDE_PATH, None, false)
        ));
        assert!(top_of(&rt, "Season notes").is_some());
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        settle(&mut rt, 3);
        assert_eq!(
            active(&rt.state, crate::state::FIRST).unwrap().document,
            original
        );
        assert_eq!(
            matches!(*rt.state.windows.first().dialog, Some(Dialog::Ask(_))),
            attached
        );
        assert!(paragraph(&rt, words).visible[3] > 0.);
    }
}

#[test]
fn document_menu_opens_a_path_in_prose_punctuation_but_offers_only_copy_for_words() {
    let mut rt = reader("season.md.\n\n\\`season.md\\`.\n\nnot a file", false);
    for words in ["season.md.", "`season.md`."] {
        let hit = select(&mut rt, words, 0..words.len());
        secondary(&mut rt, hit);
        assert_eq!(labels(&rt), ["Copy", "Open season.md"]);
        dismiss(&mut rt, true);
    }
    let words = "not a file";
    let hit = select(&mut rt, words, 0..words.len());
    secondary(&mut rt, hit);
    assert_eq!(labels(&rt), ["Copy"], "prose does not name a file");
}

#[test]
fn document_menu_uses_a_line_in_a_relative_path_but_refuses_a_bare_name_with_a_colon() {
    let bare = "season.md:12";
    let path = "./season.md:12";
    let mut rt = reader(&format!("{bare}\n\n{path}"), false);
    rt.update(|s, _| {
        let lines = (1..=20).map(|i| format!("Line {i}\n")).collect::<String>();
        s.documents.samples.insert(
            scenes::SIDE_PATH.into(),
            Reply::File(lines.into_bytes().into()),
        );
    });
    let hit = select(&mut rt, bare, 0..bare.len());
    secondary(&mut rt, hit);
    assert_eq!(labels(&rt), ["Copy"]);
    dismiss(&mut rt, true);
    let hit = select(&mut rt, path, 0..path.len());
    secondary(&mut rt, hit);
    assert_eq!(labels(&rt), ["Copy", "Open season.md"]);
    pick(&mut rt, "Open season.md");
    assert_eq!(
        active(&rt.state, crate::state::FIRST).unwrap().document,
        scenes::file(scenes::SIDE_PATH, Some(12), false)
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("document-linked-lines")
                && e.role == "mark"
                && e.visible[3] > 0.),
        "the selected path opens formatted Markdown with the named line marked"
    );
}

#[test]
fn document_menu_closes_on_escape_and_outside_press_with_focus_restored_but_selection_dropped() {
    let words = "season.md";
    let mut rt = reader(words, false);
    for escape in [true, false] {
        let hit = select(&mut rt, words, 0..words.len());
        secondary(&mut rt, hit);
        dismiss(&mut rt, escape);
        let mut focus = None;
        rt.update(|_, tx| focus = tx.focused().map(str::to_owned));
        assert_eq!(focus.as_deref(), Some(SURFACE));
        assert!(selected(&mut rt).is_none(), "escape={escape}");
    }
}

#[test]
fn document_menu_reads_the_window_selection_even_if_it_is_outside_the_attachment() {
    let path = "season.md";
    let mut rt = reader(path, true);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let question = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.path.contains("ask-question/")
                && e.text.as_deref().is_some_and(|words| words.contains('?'))
        })
        .expect("the ask's question");
    let document = paragraph(&rt, path);
    let words = question.text.unwrap();
    rt.update(|_, tx| tx.select_text(question.path, 0..words.len()));
    settle(&mut rt, 2);
    assert_eq!(selected(&mut rt).as_deref(), Some(words.as_str()));
    secondary(&mut rt, document.visible);
    assert_eq!(labels(&rt), ["Copy"]);
    pick(&mut rt, "Copy");
    assert_eq!(clipboard.content().unwrap().text(), words);
}

#[test]
fn document_menu_copies_every_selected_paragraph_instead_of_opening_a_path_in_one() {
    let first = "season.md";
    let last = "More words";
    let mut rt = reader(&format!("{first}\n\n{last}"), false);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let start = paragraph(&rt, first);
    let end = paragraph(&rt, last);
    drag(&mut rt, &start, &end);
    let whole = selected(&mut rt).unwrap();
    assert!(
        whole.starts_with(first) && whole.ends_with(last),
        "{whole:?}"
    );
    secondary(&mut rt, end.visible);
    assert_eq!(labels(&rt), ["Copy"]);
    pick(&mut rt, "Copy");
    assert_eq!(clipboard.content().unwrap().text(), whole);
}
