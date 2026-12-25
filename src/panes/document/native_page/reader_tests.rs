//! The Artifacts reader's page in the system's web view, through the
//! recorded host the document dialog's tests use: what the reader asks the
//! host for as rows are picked, faces turned, covers opened, and frames go by
//! with the pane kept.

use super::tests::{Call, Recording};
use super::*;

use alfonso_core::wire::artifacts::{self, Address, Listing, Record};
use rune::{Key, KeyEvent, Mods, PointerPress, Runtime};

use crate::screen_tests::{click, rect_of, settle, top_of, window_of};

/// The row on two questions, and an older page, as Prefrontal's default
/// list sends them.
const TWO_QUESTIONS: &str = "art_00000000000000a3";
const OLDER_PAGE: &str = "art_00000000000000a1";
/// A Markdown file beside them, which shows no page.
const NOTES: &str = "art_notes";
/// An HTML page stored as plain bytes, with no text type.
const MOCK: &str = "art_mock";
const SOURCE: &str = "<!doctype html>\n<h1>Spring plan</h1>\n";

fn records() -> Vec<Record> {
    let sample: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/artifacts-list-v1/list-default.json"
    ))
    .unwrap();
    let mut items = sample["reply"]["result"]["items"]
        .as_array()
        .unwrap()
        .clone();
    items.push(serde_json::json!({
        "artifact_id": NOTES, "title": "notes.md", "kind": "file",
        "mime": "text/markdown", "byte_count": 12, "created_at": 500,
    }));
    items.push(serde_json::json!({
        "artifact_id": MOCK, "title": "mock.html", "kind": "file",
        "mime": "application/octet-stream", "byte_count": 37, "created_at": 400,
    }));
    items
        .into_iter()
        .map(|item| serde_json::from_value(item).unwrap())
        .collect()
}

/// A window on the Artifacts place, its list holding [`records`], with the
/// reader on `picked` and the recorded host standing in for the system's
/// web view. Returns the window, the host, the list's key and the reader
/// pane's id.
fn place(access: Access, picked: &str) -> (Runtime<App>, Recording, String, u64) {
    place_refusing(access, picked, None)
}

/// [`place`], with the host refusing to seal a page for `refused`.
fn place_refusing(
    access: Access,
    picked: &str,
    refused: Option<&str>,
) -> (Runtime<App>, Recording, String, u64) {
    let mut rt = window_of((1440., 960.));
    let host = Recording::new(access);
    *host.refused.borrow_mut() = refused.map(str::to_owned);
    let mut key = String::new();
    rt.update(|s, _| {
        s.windows.first_mut().native_pages.recording = Some(host.clone());
        s.model.source = alfonso_core::model::Source::Live;
        s.show_view_keyed("Artifacts");
        key = crate::panes::artifacts::place_key(s, crate::state::FIRST);
        let mut listing = Listing::default();
        listing.rows = artifacts::rows(records(), Vec::new(), &[]);
        listing.read = true;
        s.data.artifacts.by_agent.insert(key.clone(), listing);
        for (id, mime) in [
            (TWO_QUESTIONS, "text/html"),
            (OLDER_PAGE, "text/html"),
            (MOCK, "application/octet-stream"),
        ] {
            s.data.artifacts.set_content(
                Address::Artifact(id.into()).key(),
                super::super::scenes::content(mime, SOURCE.as_bytes().to_vec()),
            );
        }
        s.windows.first_mut().panes.artifacts.pick(&key, picked);
    });
    settle(&mut rt, 8);
    let pane = rt
        .state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .find(|(_, component)| *component == Component::Reader)
        .map(|(pane, _)| pane)
        .expect("the Artifacts place has a reader");
    (rt, host, key, pane)
}

fn pick(rt: &mut Runtime<App>, key: &str, id: &str) {
    rt.update(|s, _| s.windows.first_mut().panes.artifacts.pick(key, id));
    settle(rt, 5);
}

fn hit(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("missing {key}"));
    click(rt, rect);
    settle(rt, 5);
}

fn escape(rt: &mut Runtime<App>) {
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(rt, 5);
}

fn sealed(host: &Recording) -> Vec<page::Source> {
    host.sealed.borrow().clone()
}

fn artifact(id: &str) -> page::Source {
    page::Source::Artifact {
        artifact: id.into(),
    }
}

fn shows_source(rt: &Runtime<App>) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.text.as_deref() == Some(SOURCE) && !e.exiting)
}

#[test]
fn an_html_row_seals_its_artifact_once_and_shows_one_view_at_the_readers_body() {
    let (mut rt, host, _, pane) = place(Access::Window, TWO_QUESTIONS);
    assert_eq!(sealed(&host), [artifact(TWO_QUESTIONS)]);
    let slot = Id::Reader {
        pane,
        artifact: TWO_QUESTIONS.into(),
    };
    let [x, y, width, height] = rect_of(&rt, &slot.key()).expect("the reader draws the slot");
    assert!(width > 100. && height > 100.);
    let calls = host.drain();
    let [Call::Make(at, entry, None), Call::Show] = calls.as_slice() else {
        panic!("first draw: {calls:?}")
    };
    assert_eq!(entry, "index.html");
    for (made, drawn) in [(at.x, x), (at.y, y), (at.width, width), (at.height, height)] {
        assert!((made - drawn).abs() < 0.02, "view {made} vs slot {drawn}");
    }
    // The switch stands in the reader's head, on Page.
    let page_tab = format!("reader-{pane}-face-Page");
    let source_tab = format!("reader-{pane}-face-Source");
    assert!(rect_of(&rt, &page_tab).is_some_and(|tab| tab[1] < y));
    assert!(!shows_source(&rt));

    hit(&mut rt, &source_tab);
    assert_eq!(host.drain(), [Call::ReturnKeyboard, Call::Hide], "Source");
    assert!(shows_source(&rt), "the source shows under Source");
    assert!(rect_of(&rt, &slot.key()).is_none());
    hit(&mut rt, &page_tab);
    assert_eq!(host.drain(), [Call::Show], "Page again");
    assert_eq!(
        sealed(&host),
        [artifact(TWO_QUESTIONS)],
        "turning back to Page shows the page sealed before"
    );
}

/// Rune keeps the reader pane without building it again on frames that
/// change nothing it draws; its page stays where it is, shown.
#[test]
fn the_page_stays_shown_while_its_pane_is_kept() {
    let (mut rt, host, _, pane) = place(Access::Window, TWO_QUESTIONS);
    assert!(matches!(&host.drain()[..], [Call::Make(..), Call::Show]));
    let built = crate::screen_tests::pane_cells::builds_of(pane);
    for at in 0..3 {
        // The gap between panes lights under the pointer: the window draws
        // again, its panes stay as they were.
        rt.update(|s, _| {
            *s.windows.first_mut().gap_hover = Some(((None, format!("kept-{at}")), 0))
        });
        settle(&mut rt, 4);
    }
    assert_eq!(
        crate::screen_tests::pane_cells::builds_of(pane),
        built,
        "the reader pane was built again, so its keeping went untested"
    );
    assert_eq!(host.drain(), [], "a kept reader pane hid or moved its page");
    assert_eq!(sealed(&host), [artifact(TWO_QUESTIONS)]);
}

#[test]
fn another_row_a_dialog_a_menu_a_panel_arranging_and_a_closed_pane_hide_the_page() {
    let (mut rt, host, key, pane) = place(Access::Window, TWO_QUESTIONS);
    host.drain();

    pick(&mut rt, &key, OLDER_PAGE);
    let calls = host.drain();
    assert!(
        matches!(
            &calls[..],
            [Call::ReturnKeyboard, Call::Drop, Call::Make(..), Call::Show]
        ),
        "another page picked: {calls:?}"
    );
    assert_eq!(
        sealed(&host),
        [artifact(TWO_QUESTIONS), artifact(OLDER_PAGE)]
    );
    pick(&mut rt, &key, NOTES);
    assert_eq!(
        host.drain(),
        [Call::ReturnKeyboard, Call::Drop],
        "a row with no page"
    );
    pick(&mut rt, &key, TWO_QUESTIONS);
    assert!(matches!(&host.drain()[..], [Call::Make(..), Call::Show]));

    rt.update(|s, _| s.open_dialog(crate::state::FIRST, super::tests::a_question()));
    settle(&mut rt, 5);
    assert_eq!(host.drain(), [Call::ReturnKeyboard, Call::Hide], "dialog");
    escape(&mut rt);
    assert_eq!(host.drain(), [Call::Show], "dialog closed");

    rt.update(|s, tx| {
        crate::menu::Opened::show_at(
            s,
            tx,
            PointerPress { x: 280., y: 190. },
            "Context",
            [alfonso_core::menus::Row::Command(())],
            |()| crate::menu::Item::action("Action", |_, _| {}),
        )
    });
    settle(&mut rt, 5);
    assert_eq!(host.drain(), [Call::ReturnKeyboard, Call::Hide], "menu");
    escape(&mut rt);
    assert_eq!(host.drain(), [Call::Show], "menu closed");

    rt.update(|s, tx| crate::notices_panel::reveal(s, 1, tx));
    settle(&mut rt, 5);
    assert_eq!(host.drain(), [Call::ReturnKeyboard, Call::Hide], "Notices");
    rt.update(crate::notices_panel::toggle);
    settle(&mut rt, 5);
    assert_eq!(host.drain(), [Call::Show], "Notices closed");

    rt.update(|s, _| s.windows.first_mut().layout.on = true);
    settle(&mut rt, 5);
    assert_eq!(
        host.drain(),
        [Call::ReturnKeyboard, Call::Hide],
        "arranging"
    );
    rt.update(|s, _| s.windows.first_mut().layout.on = false);
    settle(&mut rt, 5);
    assert_eq!(host.drain(), [Call::Show], "arranged");

    rt.update(|s, _| s.show_view_keyed("Rooms"));
    settle(&mut rt, 5);
    assert_eq!(
        host.drain(),
        [Call::ReturnKeyboard, Call::Drop],
        "another page of the window"
    );
    rt.update(|s, _| s.show_view_keyed("Artifacts"));
    settle(&mut rt, 5);
    assert!(matches!(&host.drain()[..], [Call::Make(..), Call::Show]));

    rt.update(|s, _| {
        s.edit_shown(|page| page.edit_root(|root| alfonso_core::views::close_pane(root, pane)));
    });
    settle(&mut rt, 5);
    assert_eq!(
        host.drain(),
        [Call::ReturnKeyboard, Call::Drop],
        "pane closed"
    );
    assert!(
        Shown::peek(&rt.state.windows.first().native_pages)
            .panes
            .borrow()
            .is_empty()
    );
}

/// The rail's panels open over the window's body: the page in a reader pane
/// under them hides while one is open and shows again once it closes.
#[test]
fn the_rails_panels_hide_the_page_under_them() {
    let (mut rt, host, _, _) = place(Access::Window, TWO_QUESTIONS);
    host.drain();
    for opener in [
        crate::rail::panel::FILTER_BUTTON,
        crate::rail::panel::NEW_BUTTON,
    ] {
        hit(&mut rt, opener);
        assert!(rt.state.windows.first().rail_panel.is_open(), "{opener}");
        assert_eq!(
            host.drain(),
            [Call::ReturnKeyboard, Call::Hide],
            "{opener} open"
        );
        escape(&mut rt);
        assert!(!rt.state.windows.first().rail_panel.is_open());
        assert_eq!(host.drain(), [Call::Show], "{opener} closed");
    }
}

#[test]
fn the_page_hands_the_keyboard_back_to_the_reader_pane() {
    let (mut rt, host, _, pane) = place(Access::Window, TWO_QUESTIONS);
    host.drain();
    let slot = Id::Reader {
        pane,
        artifact: TWO_QUESTIONS.into(),
    };
    host.keyboard.borrow_mut().insert(slot);
    settle(&mut rt, 5);
    assert_eq!(host.drain(), [Call::ReturnKeyboard]);
    let home = crate::holder::pane_key(pane);
    rt.update(|_, tx| assert_eq!(tx.focused(), Some(home.as_str())));
}

#[test]
fn a_refused_seal_says_why_with_the_source_one_press_away() {
    let refusal = "This file isn\u{2019}t an HTML page.";
    let (mut rt, host, _, pane) = place_refusing(Access::Window, TWO_QUESTIONS, Some(refusal));
    assert_eq!(sealed(&host), [artifact(TWO_QUESTIONS)]);
    assert_eq!(host.drain(), [], "no view is made for a page never sealed");
    let said = rules::read_failed(refusal);
    assert!(top_of(&rt, &said).is_some(), "the refusal shows: {said}");
    hit(&mut rt, &format!("reader-{pane}-face-Source"));
    assert!(shows_source(&rt));
    assert_eq!(sealed(&host), [artifact(TWO_QUESTIONS)], "no second seal");
}

/// Whether any words drawn contain `part`.
fn mentions(rt: &Runtime<App>, part: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains(part)))
}

/// Where the window shows no page view, the reader shows the source with no
/// switch, and never asks the host for anything. With no switch, no line
/// points at Source: Wayland gives its reason alone, and a window with no
/// particular reason shows no line at all.
#[test]
fn without_a_page_view_the_reader_shows_the_source_and_no_switch() {
    let (rt, host, _, pane) = place(Access::Wayland, TWO_QUESTIONS);
    assert!(top_of(&rt, rules::WAYLAND_REASON).is_some());
    assert!(!mentions(&rt, "under Source"));
    assert!(shows_source(&rt));
    assert!(rect_of(&rt, &format!("reader-{pane}-face-Page")).is_none());
    assert_eq!(host.drain(), []);
    assert_eq!(sealed(&host), []);

    let (rt, host, _, pane) = place(Access::NoWindow, TWO_QUESTIONS);
    assert!(!mentions(&rt, "under Source"));
    assert!(!mentions(&rt, "Wayland"));
    assert!(shows_source(&rt));
    assert!(rect_of(&rt, &format!("reader-{pane}-face-Page")).is_none());
    assert_eq!(host.drain(), []);
    assert_eq!(sealed(&host), []);
}

/// An HTML file stored with no text type is a page like any other: the
/// reader seals it and shows it, and under Source shows its text.
#[test]
fn an_html_file_stored_as_plain_bytes_shows_its_page_and_its_source() {
    let (mut rt, host, _, pane) = place(Access::Window, MOCK);
    assert_eq!(sealed(&host), [artifact(MOCK)]);
    assert!(matches!(&host.drain()[..], [Call::Make(..), Call::Show]));
    hit(&mut rt, &format!("reader-{pane}-face-Source"));
    assert!(
        shows_source(&rt),
        "the source of a page stored as plain bytes"
    );
    assert!(!mentions(&rt, "can\u{2019}t be shown here"));
}

/// A window a script drives shows no page view at all, whatever the host.
#[test]
fn a_scripted_window_shows_the_source_and_never_seals() {
    use crate::instance::Run;
    let options = crate::state::Options {
        sample: true,
        ..crate::state::Options::default()
    };
    let run = Run::classify(true, false, true, false, false);
    let mut rt = crate::app()
        .init(move || App::with_clock(options, None, run, run.clock(true)))
        .headless_runtime((1440., 960.), rune::Env::new(false, 1.));
    let host = Recording::new(Access::Window);
    rt.update(|s, _| {
        s.windows.first_mut().native_pages.recording = Some(host.clone());
        s.model.source = alfonso_core::model::Source::Live;
        s.show_view_keyed("Artifacts");
        let key = crate::panes::artifacts::place_key(s, crate::state::FIRST);
        let mut listing = Listing::default();
        listing.rows = artifacts::rows(records(), Vec::new(), &[]);
        listing.read = true;
        s.data.artifacts.by_agent.insert(key.clone(), listing);
        s.data.artifacts.set_content(
            Address::Artifact(TWO_QUESTIONS.into()).key(),
            super::super::scenes::content("text/html", SOURCE.as_bytes().to_vec()),
        );
        s.windows
            .first_mut()
            .panes
            .artifacts
            .pick(&key, TWO_QUESTIONS);
    });
    settle(&mut rt, 8);
    assert!(!mentions(&rt, "under Source"));
    assert!(shows_source(&rt));
    assert_eq!(host.drain(), []);
    assert_eq!(sealed(&host), []);
}
