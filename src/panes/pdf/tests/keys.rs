//! The preview from the keyboard alone, and the keys it leaves to the ask
//! and the reader around it.

use alfonso_core::panes::ask_dialog::{self as ask_rules, AskLayout};
use alfonso_core::panes::pdf::preview as words;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::{
    PLAIN, SHIFT, ask_window, key_of, page_rect, place, press, preview, shows, until, wheel,
};
use crate::panes::document::pdf_scenes::{self, State};
use crate::panes::pdf::draw::paper_key;
use crate::screen_tests::{labelled, rect_of, settle};
use crate::state::App;

const SIZE: (f32, f32) = (1280., 800.);

fn shown_window() -> Runtime<App> {
    let renderer = pdf_scenes::renderer(State::Page);
    let mut rt = ask_window(SIZE, &renderer);
    until(&mut rt, "the first page's picture", |rt| {
        preview(rt).is_some_and(|p| p.pictures.contains_key(&0)) && page_rect(rt, 0).is_some()
    });
    rt
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

/// Presses Tab until the element keyed `key` has the keyboard.
fn tab_to(rt: &mut Runtime<App>, key: &str) {
    for _ in 0..40 {
        if focused(rt).as_deref() == Some(key) {
            return;
        }
        press(rt, Key::Tab, PLAIN);
    }
    panic!("Tab never reached {key}; it is on {:?}", focused(rt));
}

fn text(rt: &mut Runtime<App>, words: &str, mods: Mods) {
    press(rt, Key::Text(words.into()), mods);
}

#[test]
fn tab_reaches_the_paper_whose_keys_page_scroll_pan_and_zoom() {
    let mut rt = shown_window();
    let paper = paper_key(key_of(&rt));
    tab_to(&mut rt, &paper);
    let at = |rt: &Runtime<App>| place(rt).unwrap();
    press(&mut rt, Key::PageDown, PLAIN);
    assert_eq!(at(&rt), (1, "100%".into()));
    press(&mut rt, Key::PageDown, PLAIN);
    press(&mut rt, Key::PageUp, PLAIN);
    assert_eq!(at(&rt).0, 1);
    let top = page_rect(&rt, 1).unwrap()[1];
    press(&mut rt, Key::Down, PLAIN);
    assert_eq!(page_rect(&rt, 1).unwrap()[1], top - 48., "a line down");
    press(&mut rt, Key::Up, PLAIN);
    assert_eq!(page_rect(&rt, 1).unwrap()[1], top, "a line up");
    press(&mut rt, Key::End, PLAIN);
    assert_eq!(at(&rt).0, 11);
    press(&mut rt, Key::Home, PLAIN);
    assert_eq!(at(&rt).0, 0);
    text(&mut rt, "+", SHIFT);
    assert_eq!(at(&rt).1, "125%");
    text(&mut rt, "=", PLAIN);
    assert_eq!(at(&rt).1, "156%");
    text(&mut rt, "-", PLAIN);
    assert_eq!(at(&rt).1, "125%");
    text(&mut rt, "\u{2212}", PLAIN);
    assert_eq!(at(&rt).1, "100%");
    text(&mut rt, "+", SHIFT);
    // Zooming kept the point under the centre; first pan to the left edge.
    press(&mut rt, Key::Left, SHIFT);
    press(&mut rt, Key::Left, SHIFT);
    let left = page_rect(&rt, 0).unwrap()[0];
    press(&mut rt, Key::Right, SHIFT);
    assert_eq!(
        page_rect(&rt, 0).unwrap()[0],
        left - 48.,
        "Shift+Right pans"
    );
    press(&mut rt, Key::Left, SHIFT);
    assert_eq!(page_rect(&rt, 0).unwrap()[0], left, "Shift+Left pans back");
    text(&mut rt, "0", PLAIN);
    assert_eq!(at(&rt).1, "100%");
    assert_eq!(
        focused(&rt).as_deref(),
        Some(paper.as_str()),
        "it kept the keyboard"
    );
}

#[test]
fn the_toolbar_works_from_tab_and_return_and_its_controls_stop_at_their_limits() {
    let mut rt = shown_window();
    let key = key_of(&rt);
    let disabled = |rt: &Runtime<App>, suffix: &str| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(&format!("pdf-{key}-{suffix}")) && !e.exiting)
            .unwrap_or_else(|| panic!("{suffix} is drawn"))
            .disabled
    };
    assert!(disabled(&rt, "previous") && disabled(&rt, "fit"));
    assert!(!disabled(&rt, "next") && !disabled(&rt, "zoom-in") && !disabled(&rt, "zoom-out"));
    tab_to(&mut rt, &format!("pdf-{key}-next"));
    press(&mut rt, Key::Enter, PLAIN);
    assert_eq!(place(&rt).unwrap().0, 1);
    tab_to(&mut rt, &format!("pdf-{key}-zoom-in"));
    for _ in 0..8 {
        press(&mut rt, Key::Enter, PLAIN);
    }
    assert_eq!(place(&rt).unwrap().1, "300%");
    assert!(disabled(&rt, "zoom-in"), "Zoom in stops at 300%");
    assert!(!disabled(&rt, "fit"));
    assert!(shows(&rt, "Page 2 of 12"));
}

/// Whether the paper's own key handler takes `event`.
fn paper_takes(rt: &mut Runtime<App>, event: KeyEvent) -> bool {
    let key = key_of(rt);
    let mut taken = false;
    rt.update(|s, tx| {
        taken = super::super::key(s, crate::panes::document::PDF, key, &event, tx);
    });
    taken
}

#[test]
fn the_paper_leaves_typing_answers_escape_history_and_file_keys_to_their_owners() {
    let mut rt = shown_window();
    let plain = |key| KeyEvent { key, mods: PLAIN };
    let with = |key, mods| KeyEvent { key, mods };
    let cmd = Mods { cmd: true, ..PLAIN };
    let alt = Mods { alt: true, ..PLAIN };
    for event in [
        plain(Key::Text("1".into())),
        plain(Key::Text("3".into())),
        plain(Key::Text("a".into())),
        plain(Key::Escape),
        plain(Key::Enter),
        plain(Key::Tab),
        plain(Key::Left),
        plain(Key::Right),
        with(Key::Left, alt),
        with(Key::Command('o'), cmd),
        with(Key::Command('['), cmd),
        with(Key::Down, cmd),
    ] {
        assert!(
            !paper_takes(&mut rt, event.clone()),
            "{event:?} is left alone"
        );
    }
    // Keys that can't move the pages pass on too.
    assert!(
        !paper_takes(&mut rt, plain(Key::PageUp)),
        "at the first page"
    );
}

#[test]
fn plain_arrows_on_the_paper_still_change_files_and_escape_goes_back_to_the_details() {
    let mut rt = shown_window();
    let paper = paper_key(key_of(&rt));
    tab_to(&mut rt, &paper);
    press(&mut rt, Key::Right, PLAIN);
    settle(&mut rt, 2);
    assert!(shows(&rt, "2 of 3"), "Right went to the next file");
    assert!(preview(&rt).is_none());
    press(&mut rt, Key::Left, PLAIN);
    until(&mut rt, "the PDF again, afresh", |rt| {
        shows(rt, "1 of 3") && page_rect(rt, 0).is_some()
    });
    let paper = paper_key(key_of(&rt));
    rt.update(move |_, tx| crate::ui::focus(tx, paper));
    rt.frame(0.);
    press(&mut rt, Key::Escape, PLAIN);
    settle(&mut rt, 2);
    assert!(preview(&rt).is_none(), "Escape closed the file");
    assert!(!shows(&rt, "1 of 3"));
}

#[test]
fn a_screen_reader_hears_the_page_and_zoom_only_when_they_change() {
    let mut rt = shown_window();
    let key = key_of(&rt);
    let label = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(&paper_key(key)))
        .and_then(|e| e.label);
    assert_eq!(label.as_deref(), Some(words::label(true)));
    let heard = |rt: &Runtime<App>| preview(rt).unwrap().announcements.clone();
    settle(&mut rt, 4);
    assert!(
        heard(&rt).is_empty(),
        "nothing on opening or pictures arriving"
    );
    let paper = paper_key(key);
    rt.update(move |_, tx| crate::ui::focus(tx, paper));
    rt.frame(0.);
    press(&mut rt, Key::PageDown, PLAIN);
    assert_eq!(heard(&rt), ["Page 2 of 12, 100%"]);
    wheel(&mut rt, -10.);
    press(&mut rt, Key::Down, PLAIN);
    settle(&mut rt, 4);
    assert_eq!(heard(&rt).len(), 1, "scrolling within a page says nothing");
    text(&mut rt, "+", SHIFT);
    settle(&mut rt, 4);
    assert_eq!(heard(&rt), ["Page 2 of 12, 100%", "Page 2 of 12, 125%"]);
}

#[test]
fn in_a_narrow_column_the_toolbar_turns_to_icons_that_keep_their_full_names() {
    let renderer = pdf_scenes::renderer(State::Page);
    let mut rt = crate::screen_tests::window_of((980., 640.));
    rt.update({
        let renderer = renderer.clone();
        move |s, _| {
            s.pdf.install(renderer);
            crate::panes::ask_dialog::scenes::lay_out(
                s,
                AskLayout::default()
                    .with_width(ask_rules::TWO_COLUMNS)
                    .with_right(ask_rules::RIGHT_LEAST),
            );
            super::open_ask(s);
        }
    });
    until(&mut rt, "the first page", |rt| page_rect(rt, 0).is_some());
    settle(&mut rt, 3);
    let key = key_of(&rt);
    assert!(
        shows(&rt, "1 / 12"),
        "the short count, on paper {:?}",
        rect_of(&rt, &paper_key(key))
    );
    assert!(!shows(&rt, "Fit width"), "Fit width is an icon");
    for name in [
        words::PREVIOUS_PAGE,
        words::NEXT_PAGE,
        words::ZOOM_OUT,
        words::ZOOM_IN,
        words::FIT_WIDTH,
    ] {
        let named = rt
            .elements()
            .into_iter()
            .any(|e| e.label.as_deref() == Some(name) && !e.exiting);
        assert!(named, "{name} keeps its name");
    }
    // Those that can act take the keyboard.
    for name in [words::NEXT_PAGE, words::ZOOM_OUT, words::ZOOM_IN] {
        assert!(labelled(&rt, name).is_some(), "{name} is reached by Tab");
    }
    let paper = rect_of(&rt, &paper_key(key)).unwrap();
    for suffix in ["previous", "next", "zoom-out", "zoom-in", "fit"] {
        let [x, _, w, _] = rect_of(&rt, &format!("pdf-{key}-{suffix}")).unwrap();
        assert!(
            x >= paper[0] - 1. && x + w <= paper[0] + paper[2] + 1.,
            "{suffix} stays within the column"
        );
    }
}
