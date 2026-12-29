//! A pinned document through the real reader window, without a daemon.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use alfonso_core::anchor;
use alfonso_core::drafts::Drafts;
use alfonso_core::gate::Gate;
use alfonso_core::wire::{Op, reviews::Passage};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::Value;

use super::check_support::physical_send_chord;
use super::*;
use crate::panes::document::{self, Reply, scenes};
use crate::screen_tests::{
    click, labelled, let_pass, press_return, rect_of, settle, top_of, window_of,
};
use crate::state::Options;

mod checks;
mod moved;

const DOC: &str = include_str!("example.md");
const PATH: &str = "/Work/garden/path-notes.md";

#[test]
fn a_formatted_note_quotes_rendered_words_without_changing_the_source() {
    let mut rt = crate::screen_tests::window_starting((1280., 800.), |s| {
        scene::note_scene(s, scene::NoteScene::Refused)
    });
    settle(&mut rt, 4);
    let note_has = |rt: &Runtime<App>, words| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.path.contains("note-d:d1") && e.text.as_deref() == Some(words))
    };
    assert!(note_has(&rt, "bold tail"));
    assert!(!note_has(&rt, "bold** tail"));
    let exact = |rt: &Runtime<App>| {
        let (view, source) = shown(&rt.state, crate::state::FIRST).expect("formatted notes");
        let cards = rules::cards(
            &view.subject,
            source,
            view.sample_notes.as_ref(),
            false,
            None,
        );
        let first = cards.iter().find(|card| card.id == "d:d1").unwrap();
        assert_eq!(first.quote.as_deref(), Some("bold** tail"));
        assert_eq!(&source[first.found.clone().unwrap()], "bold** tail");
    };
    exact(&rt);
    let source = rect_of(&rt, "document-face-Source").expect("Source tab");
    click(&mut rt, source);
    settle(&mut rt, 4);
    assert!(top_of(&rt, "First **bold** tail.").is_some());
    let formatted = rect_of(&rt, "document-face-Formatted").expect("Formatted tab");
    click(&mut rt, formatted);
    settle(&mut rt, 4);
    exact(&rt);
    assert!(note_has(&rt, "bold tail"));
}

#[test]
fn notes_and_find_reuse_the_rendered_text_until_the_document_changes() {
    let mut rt = crate::screen_tests::window_starting((1280., 800.), |s| {
        scene::note_scene(s, scene::NoteScene::Cards)
    });
    let builds = |rt: &Runtime<App>| {
        document::active(&rt.state, crate::state::FIRST)
            .unwrap()
            .rendered
            .builds
            .get()
    };
    let note_has = |rt: &Runtime<App>, words| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.path.contains("note-d:d1") && e.text.as_deref() == Some(words))
    };
    settle(&mut rt, 4);
    assert!(note_has(&rt, "bold tail"));
    assert_eq!(builds(&rt), 1);

    rt.update(|s, _| {
        let view = active_mut(&mut s.windows.first_mut().dialog).unwrap();
        let notes = view.notes.as_mut().unwrap().sample_notes.as_mut().unwrap();
        let id = notes.drafts[0].client_id.clone();
        notes.edit(&id, Some("An edited note".into()), None);
        view.sample_find("tail", 0);
    });
    settle(&mut rt, 4);
    assert!(note_has(&rt, "An edited note") && note_has(&rt, "bold tail"));
    assert_eq!(
        builds(&rt),
        1,
        "redrawing the note and using Find share the map"
    );

    escape(&mut rt);
    for face in ["document-face-Source", "document-face-Formatted"] {
        let at = rect_of(&rt, face).expect("the document's face switch");
        click(&mut rt, at);
        settle(&mut rt, 4);
    }
    assert!(note_has(&rt, "bold tail"));
    assert_eq!(
        builds(&rt),
        1,
        "the face switch does not change the document"
    );

    rt.update(|s, _| {
        let view = active_mut(&mut s.windows.first_mut().dialog).unwrap();
        let notes = view.notes.as_mut().unwrap().sample_notes.take();
        // Use single emphasis so one of the two closing asterisks is visible.
        // The exact quoted bytes and their position in the file stay the same.
        let next = DOC.replace("First **", "First  *");
        view.show(
            Reply::File(next.into_bytes().into()),
            (&s.data, &s.drafts),
            &s.model,
        );
        view.notes.as_mut().unwrap().sample_notes = notes;
    });
    settle(&mut rt, 4);
    let (view, source) = shown(&rt.state, crate::state::FIRST).expect("the updated note view");
    let cards = rules::cards(
        &view.subject,
        source,
        view.sample_notes.as_ref(),
        false,
        None,
    );
    assert!(cards[0].found.is_some(), "the quote is still anchored");
    assert!(note_has(&rt, "bold* tail"));
    assert!(!note_has(&rt, "bold tail"));
    assert_eq!(builds(&rt), 2);
}

#[test]
fn a_suggested_changes_draft_status_is_not_cut_by_its_controls() {
    for size in [(1280., 800.), (980., 640.)] {
        let mut rt = crate::screen_tests::window_starting(size, |s| {
            scene::note_scene(s, scene::NoteScene::Refused)
        });
        settle(&mut rt, 4);
        let elements = rt.elements();
        let find = |words| {
            elements
                .iter()
                .find(|e| {
                    !e.exiting && e.path.contains("note-d:d3") && e.text.as_deref() == Some(words)
                })
                .expect("the suggested change card")
        };
        let state = find("Draft");
        assert!(
            !state.truncate && !state.text_cut,
            "{size:?}: Draft must stay whole at {:?}",
            state.rect
        );
        assert!(
            state.rect[2] + 0.5
                >= rune::text::measure(
                    "Draft",
                    &[],
                    rune::TextStyle::new(11., crate::ui::REGULAR),
                    None
                )
                .0
        );
    }
}

fn linked_file(rt: &mut Runtime<App>, key: (String, String)) {
    rt.update(move |s, tx| {
        s.documents
            .samples
            .insert(PATH.into(), Reply::File(DOC.as_bytes().to_vec().into()));
        document::open(
            s,
            Document::File {
                path: PATH.into(),
                from: Some(key),
                line: None,
                last_line: None,
            },
            Some(tx),
        );
    });
    settle(rt, 5);
    assert!(
        matches!(active(&rt.state, crate::state::FIRST).map(|d| &d.body), Some(Body::Markdown(source)) if source == DOC)
    );
}

fn lookups(rt: &mut Runtime<App>) -> tokio::sync::mpsc::UnboundedReceiver<(String, String)> {
    let (send, receive) = tokio::sync::mpsc::unbounded_channel();
    let (refresh, _) = tokio::sync::mpsc::unbounded_channel();
    rt.update(move |s, _| s.data.owners.connect(send, refresh));
    receive
}

#[test]
fn opening_a_former_chat_file_finds_its_recipient_once_without_reopening() {
    use alfonso_core::wire::fleet::Owner;
    let samples: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/agent-sessions-v1/session-for-runner.json"
    ))
    .unwrap();
    let ended = &samples[1]["reply"]["result"];
    assert!(ended["ended_at_ms"].is_number());
    let key = (
        ended["runner"].as_str().unwrap().to_string(),
        ended["session"].as_str().unwrap().to_string(),
    );
    let agent = ended["agent_id"].as_str().unwrap().to_string();
    let mut rt = window_of((1280., 800.));
    let mut asks = lookups(&mut rt);
    settle(&mut rt, 3);
    assert!(asks.is_empty());
    linked_file(&mut rt, key.clone());
    assert!(rect_of(&rt, "notes-margin").is_none());
    assert_eq!(asks.try_recv().ok().as_ref(), Some(&key));
    rt.update(|s, _| {
        s.data
            .owners
            .apply_answer(key.clone(), Some(Owner::Agent(agent.clone())), false)
    });
    settle(&mut rt, 5);
    assert!(rect_of(&rt, "notes-margin").is_some());
    assert!(
        matches!(&shown(&rt.state,crate::state::FIRST).unwrap().0.subject, Subject::File{agent: recipient,path,..} if recipient==&agent && path==PATH)
    );
    escape(&mut rt);
    linked_file(&mut rt, key);
    assert!(rect_of(&rt, "notes-margin").is_some());
    assert!(asks.is_empty());
}

/// One file opened from two Fonsos' chats holds two sets of notes: what the
/// person wrote for the first neither shows nor goes with the second's, and
/// the first's review isn't the one the second's notes join.
#[test]
fn a_files_notes_stay_with_the_fonso_whose_chat_opened_it() {
    use alfonso_core::wire::fleet::Owner;
    let mut rt = window_of((1280., 850.));
    let _asked = lookups(&mut rt);
    let chat = |name: &str| ("pi".to_owned(), name.to_owned());
    for agent in ["agent_first", "agent_second"] {
        rt.update(|s, _| {
            let owner = Some(Owner::Agent(agent.into()));
            s.data.owners.apply_answer(chat(agent), owner, false);
        });
    }
    let calls = wire(&mut rt, vec![taken()], true);
    linked_file(&mut rt, chat("agent_first"));
    whole(&mut rt);
    text(&mut rt, "For the first.");
    escape(&mut rt);
    let first = held(&rt).clone();
    let key = shown(&rt.state, crate::state::FIRST).unwrap().0.key.clone();
    rt.update(|s, _| {
        let found = Ok(Some("rv_first".into()));
        s.documents.notes.activity.found(&key, &found);
    });
    escape(&mut rt);

    linked_file(&mut rt, chat("agent_second"));
    let (view, _) = shown(&rt.state, crate::state::FIRST).unwrap();
    assert!(
        rt.state.drafts.notes(&view.key).is_none(),
        "the first's note"
    );
    whole(&mut rt);
    text(&mut rt, "For the second.");
    escape(&mut rt);
    hit(&mut rt, SEND);
    let calls = calls.borrow();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, Op::CoreReviewCreate);
    let sent = params(&calls[0]);
    assert_eq!(sent["agent"], "agent_second");
    assert_eq!(sent["notes"].as_array().unwrap().len(), 1);
    assert_eq!(sent["notes"][0]["text"], "For the second.");
    escape(&mut rt);

    linked_file(&mut rt, chat("agent_first"));
    assert_eq!(*held(&rt), first, "the first's note still waits");
}

#[test]
fn a_late_owner_or_failed_lookup_leaves_the_other_file_readable_without_notes() {
    use alfonso_core::wire::fleet::Owner;
    let mut rt = window_of((1280., 800.));
    let mut asks = lookups(&mut rt);
    let first = ("pi".into(), "prior".into());
    let next = ("pi".into(), "next".into());
    linked_file(&mut rt, first.clone());
    assert_eq!(asks.try_recv().ok().as_ref(), Some(&first));
    escape(&mut rt);
    linked_file(&mut rt, next.clone());
    assert_eq!(asks.try_recv().ok().as_ref(), Some(&next));
    rt.update(|s, _| {
        s.data
            .owners
            .apply_answer(first, Some(Owner::Agent("previous".into())), false);
        s.data.owners.apply_answer(next, None, false);
    });
    settle(&mut rt, 5);
    assert!(
        matches!(active(&rt.state, crate::state::FIRST).map(|d| &d.body), Some(Body::Markdown(source)) if source == DOC)
    );
    assert!(rect_of(&rt, "notes-margin").is_none());
    assert!(asks.is_empty(), "a failed lookup must not spin");
}

fn open(rt: &mut Runtime<App>) {
    open_document(rt, DOC.to_owned());
}

fn open_document(rt: &mut Runtime<App>, source: String) {
    rt.update(move |s, tx| {
        scenes::files(s, 1);
        s.documents
            .samples
            .insert(PATH.into(), Reply::File(source.into_bytes().into()));
        document::open(s, scenes::file(PATH, None, true), Some(tx));
    });
    settle(rt, 5);
    assert!(
        rect_of(rt, "notes-margin").is_some(),
        "the document takes notes"
    );
}

fn reader(w: f32) -> Runtime<App> {
    let mut rt = window_of((w, 850.));
    open(&mut rt);
    rt
}

fn hit(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("no {key} control"));
    click(rt, rect);
    settle(rt, 3);
}

fn key(rt: &mut Runtime<App>, k: Key, mods: Mods) {
    rt.key(KeyEvent { key: k, mods });
    settle(rt, 3);
}

fn text(rt: &mut Runtime<App>, k: &str) {
    key(rt, Key::Text(k.into()), Mods::default());
}

fn whole(rt: &mut Runtime<App>) {
    key(
        rt,
        Key::Text("c".into()),
        Mods {
            alt: true,
            ..Mods::default()
        },
    );
}

fn escape(rt: &mut Runtime<App>) {
    key(rt, Key::Escape, Mods::default());
}

fn root(rt: &Runtime<App>) -> &str {
    &shown(&rt.state, crate::state::FIRST).unwrap().0.root
}

fn held(rt: &Runtime<App>) -> &Notes {
    let (view, _) = shown(&rt.state, crate::state::FIRST).unwrap();
    rt.state.drafts.notes(&view.key).expect("the draft is held")
}

fn piece(
    rt: &Runtime<App>,
    within: &str,
    drawn: &str,
) -> (String, std::ops::Range<usize>, [f32; 4]) {
    let root = format!("/{}/", root(rt));
    let el = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.path.contains(&root)
                && e.path.contains(within)
                && e.text.as_deref().is_some_and(|words| words.contains(drawn))
        })
        .unwrap_or_else(|| panic!("{drawn:?} not drawn inside {within:?}"));
    let at = el.text.as_deref().unwrap().find(drawn).unwrap();
    (el.path, at..at + drawn.len(), el.visible)
}

fn select(rt: &mut Runtime<App>, within: &str, drawn: &str) {
    let (path, range, _) = piece(rt, within, drawn);
    rt.update(|_, tx| tx.select_text(path, range));
    settle(rt, 3);
}

fn assert_anchor(rt: &Runtime<App>, drawn: &str, range: std::ops::Range<usize>) {
    let selected = rt.selection().expect("the window has a selection");
    assert_eq!(selected.text(), drawn);
    assert_eq!(
        rune_kit::markdown::selection_source(DOC, &selected, root(rt)),
        Some(range)
    );
}

fn recorded(rt: &Runtime<App>) -> &Passage {
    held(rt)
        .drafts
        .last()
        .unwrap()
        .passage
        .as_ref()
        .expect("a passage was quoted")
}

#[test]
fn keyboard_selection_keeps_the_document_note_keys_and_extends_the_passage() {
    let mut rt = reader(1280.);
    let start = DOC.find("Second").unwrap();
    for (shortcut, kind) in [
        ("c", Kind::Comment),
        ("q", Kind::Question),
        ("s", Kind::Change),
    ] {
        select(&mut rt, "/b1", "Secon");
        assert_anchor(&rt, "Secon", start..start + 5);
        key(
            &mut rt,
            Key::Right,
            Mods {
                shift: true,
                ..Mods::default()
            },
        );
        assert_anchor(&rt, "Second", start..start + 6);
        text(&mut rt, shortcut);
        assert_eq!(held(&rt).drafts.last().unwrap().kind, kind);
        assert_eq!(*recorded(&rt), anchor::make(DOC, start..start + 6).unwrap());
        escape(&mut rt);
    }
    select(&mut rt, "/b1", "Second");
    rt.key_with(
        KeyEvent {
            key: Key::Text("Ç".into()),
            mods: Mods {
                alt: true,
                shift: true,
                ..Mods::default()
            },
        },
        rune::PhysicalKeyCode::KeyC,
        Some('c'),
    );
    settle(&mut rt, 3);
    let note = held(&rt).drafts.last().unwrap();
    assert_eq!(held(&rt).drafts.len(), 4);
    assert_eq!(note.kind, Kind::Comment);
    assert!(note.passage.is_none());
}

#[test]
fn a_window_selection_anchors_source_bytes_in_paragraph_list_second_cell_code_and_across_blocks() {
    let mut rt = reader(1280.);
    let second_stone = DOC.rfind("Stone").unwrap();
    for (within, drawn, exact, start) in [
        ("/b0", "bold tail", "bold** tail", DOC.find("bold").unwrap()),
        (
            "/i0/",
            "the path",
            "the path",
            DOC.find("the path").unwrap(),
        ),
        ("/r0/c1", "Stone", "Stone", second_stone),
        ("/b4/", "east", "east", DOC.find("east").unwrap()),
    ] {
        select(&mut rt, within, drawn);
        let range = start..start + exact.len();
        assert_anchor(&rt, drawn, range.clone());
        text(&mut rt, "c");
        assert_eq!(
            *recorded(&rt),
            anchor::make(DOC, range).unwrap(),
            "selection must become the source anchor for {exact:?}"
        );
        assert_eq!(recorded(&rt).exact, exact);
        escape(&mut rt);
    }
    let (_, _, first) = piece(&rt, "/b0", "First");
    let (_, _, second) = piece(&rt, "/b1", "Second");
    let (x0, y0) = (first[0] + 0.1, first[1] + first[3] / 2.);
    let (x1, y1) = (second[0] + second[2] - 0.1, second[1] + second[3] / 2.);
    rt.pointer_move(x0, y0);
    rt.pointer_down(x0, y0);
    for i in 1..=6 {
        let f = i as f32 / 6.;
        rt.pointer_move(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f);
        rt.frame(0.);
    }
    rt.pointer_up(x1, y1);
    settle(&mut rt, 3);
    let exact = "First **bold** tail.\n\nSecond block.";
    let range = 0..exact.len();
    assert_anchor(&rt, "First bold tail.\n\nSecond block.", range.clone());
    text(&mut rt, "q");
    assert_eq!(*recorded(&rt), anchor::make(DOC, range).unwrap());
    assert_eq!(recorded(&rt).exact, exact);
}

#[test]
fn a_window_selection_maps_source_across_a_shortcut_chip_and_literal_html() {
    let source = "Before `⌥⌘K` after.\n\n<div>literal html</div>\n\nEnd.";
    let mut rt = window_of((1280., 850.));
    open_document(&mut rt, source.into());
    let root = root(&rt).to_owned();
    assert!(rt.elements().iter().any(|e| e.path.contains("/sc0/k")));
    rt.update(|_, tx| tx.select_all_text(root.clone()));
    settle(&mut rt, 3);

    let selected = rt.selection().expect("the window has a selection");
    assert!(selected.text().contains("Before ⌥⌘K after."));
    assert!(selected.text().contains("<div>literal html</div>"));
    assert_eq!(
        rune_kit::markdown::selection_source(source, &selected, &root),
        Some(0..source.len())
    );
}

#[test]
fn a_note_after_front_matter_keeps_its_anchor_and_mark() {
    let source = format!("---\r\ntitle: Élan\r\n---\r\n{DOC}");
    let mut rt = window_of((1280., 850.));
    open_document(&mut rt, source.clone());
    select(&mut rt, "/b1", "Second");
    let start = source.find("Second").unwrap();
    text(&mut rt, "c");
    assert_eq!(
        *recorded(&rt),
        anchor::make(&source, start..start + 6).unwrap()
    );

    let (_, _, words) = piece(&rt, "/b1", "Second");
    let prefix = format!("{}-passage-", root(&rt));
    assert!(
        rt.elements().iter().any(|el| {
            el.key
                .as_deref()
                .is_some_and(|key| key.starts_with(&prefix))
                && el.visible[3] > 0.
                && el.rect[1] >= words[1] - 1.
                && el.rect[1] < words[1] + words[3]
        }),
        "the note marks the selected body passage"
    );
}

#[test]
fn each_passage_kind_has_a_key_and_button_and_only_whole_comment_needs_no_selection() {
    let mut rt = reader(1280.);
    for key_text in ["c", "q", "s"] {
        text(&mut rt, key_text);
    }
    assert!(
        rt.state
            .drafts
            .notes(&shown(&rt.state, crate::state::FIRST).unwrap().0.key)
            .is_none()
    );
    for (key_text, kind) in [
        ("c", Kind::Comment),
        ("q", Kind::Question),
        ("s", Kind::Change),
    ] {
        for pointer in [false, true] {
            select(&mut rt, "/b1", "Second");
            if pointer {
                hit(&mut rt, &format!("bar-{}", key_text.to_uppercase()));
            } else {
                text(&mut rt, key_text);
            }
            assert_eq!(held(&rt).drafts.last().unwrap().kind, kind);
            assert_eq!(recorded(&rt).exact, "Second");
            assert!(rt.selection().is_none());
            assert!(
                rect_of(
                    &rt,
                    if kind == Kind::Change {
                        "note-replacement"
                    } else {
                        "note-text"
                    }
                )
                .is_some()
            );
            let focus = rt
                .elements()
                .into_iter()
                .find(|el| el.focused)
                .and_then(|el| el.key);
            escape(&mut rt);
            assert!(
                shown(&rt.state, crate::state::FIRST).is_some(),
                "Escape closed {kind:?} opened by pointer={pointer}; focus was {focus:?}"
            );
        }
    }
    rt.key_with(
        KeyEvent {
            key: Key::Text("ç".into()),
            mods: Mods {
                alt: true,
                ..Mods::default()
            },
        },
        rune::PhysicalKeyCode::KeyC,
        Some('c'),
    );
    settle(&mut rt, 3);
    let comment = held(&rt).drafts.last().unwrap();
    assert_eq!(comment.kind, Kind::Comment);
    assert!(comment.passage.is_none());
    escape(&mut rt);
    hit(&mut rt, "comment-whole-document");
    assert_eq!(held(&rt).drafts.len(), 8);
    assert!(held(&rt).drafts.last().unwrap().passage.is_none());
}

#[test]
fn the_passage_is_underlined_and_the_card_stands_beside_it_or_below_the_document() {
    for (width, beside) in [(1280., true), (650., false)] {
        let mut rt = reader(width);
        select(&mut rt, "/b1", "Second");
        text(&mut rt, "c");
        text(&mut rt, "Open with this distinction.");
        escape(&mut rt);
        // In the narrow reader the editor was below the document. Put the
        // passage in sight again before checking its paint.
        rt.update(|_, tx| tx.scroll_to_instant("reader-markdown", 0., 0.));
        settle(&mut rt, 3);
        let (view, source) = shown(&rt.state, crate::state::FIRST).unwrap();
        let cards = rules::cards(&view.subject, source, Some(held(&rt)), false, None);
        let passage = rt
            .find(&format!("{}-passage-{}", view.root, cards[0].tag))
            .expect("the underline has a layout box");
        let card = rect_of(&rt, "note-d:d1").unwrap();
        let document = rect_of(&rt, "noted-document").unwrap();
        if beside {
            assert!(card[0] >= document[0] + document[2]);
            assert!(
                (card[1]..=card[1] + 18.).contains(&passage.1),
                "card {card:?} and passage {passage:?}"
            );
        } else {
            assert!(card[1] >= document[1] + document[3]);
        }
        let ink = rt.state.palette.ink;
        let painted = if rt.srgb_blend() {
            ink.premul_srgb(1.)
        } else {
            ink.premul(1.)
        };
        let dashes = rt
            .instances
            .iter()
            .filter(|i| {
                i.rect[3] == 1.
                    && (passage.1 - 2. ..passage.1 + 12.).contains(&i.rect[1])
                    && i.fill
                        .iter()
                        .zip(painted)
                        .all(|(actual, expected)| (*actual - expected).abs() < 0.0005)
            })
            .count();
        assert!(
            dashes >= 2,
            "the passage draws a dashed underline at {width} points"
        );
    }
}

struct Config(PathBuf);

impl Config {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Self(std::env::temp_dir().join(format!(
            "alfonso-note-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }

    fn file(&self) -> PathBuf {
        self.0.join("drafts.json")
    }

    fn decoded(&self) -> Drafts {
        Drafts::decode(&std::fs::read_to_string(self.file()).unwrap()).unwrap()
    }

    fn window(&self, script: bool) -> Runtime<App> {
        let _ = crate::state::OPTIONS.set(Options {
            sample: true,
            ..Options::default()
        });
        let location = self.0.clone();
        let mut rt = crate::app()
            .init(move || {
                let mut app = App::with_config(
                    Options {
                        sample: true,
                        ..Options::default()
                    },
                    Some(&location),
                    script,
                );
                if script {
                    app.windows.first_mut().gate.look_only();
                }
                app
            })
            .headless_runtime((1280., 850.), Env::new(false, 1.));
        rt.frame(0.);
        open(&mut rt);
        rt
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn pointer_edit_and_keep_move_focus_without_a_ring() {
    let mut rt = reader(1200.);
    draft(&mut rt);
    for (control, target) in [
        ("edit-d:d1", "note-text"),
        ("keep-d:d1", crate::dialog::SURFACE),
    ] {
        hit(&mut rt, control);
        let focused = rt
            .elements()
            .into_iter()
            .find(|el| el.key.as_deref() == Some(target) && el.focused)
            .unwrap_or_else(|| panic!("{control} did not focus {target}"));
        assert!(!focused.focus_visible, "{control} made focus visible");
    }
}

#[test]
fn note_drafts_reopen_from_the_document_and_from_its_file_and_removing_one_forgets_it() {
    let config = Config::new();
    let mut rt = config.window(false);
    whole(&mut rt);
    text(&mut rt, "Check the sensor first.");
    escape(&mut rt);
    let key = shown(&rt.state, crate::state::FIRST).unwrap().0.key.clone();
    let expected = held(&rt).clone();
    assert_eq!(expected.drafts[0].text, "Check the sensor first.");
    settle(&mut rt, 35);
    assert_eq!(config.decoded().notes[&key], expected);
    escape(&mut rt);
    assert!(rt.state.windows.first().dialog.is_none());
    open(&mut rt);
    assert_eq!(held(&rt), &expected);
    assert!(top_of(&rt, "Check the sensor first.").is_some());
    drop(rt);
    let mut rt = config.window(false);
    assert_eq!(held(&rt), &expected);
    hit(&mut rt, "edit-d:d1");
    text(&mut rt, " Then measure the drift.");
    assert_eq!(
        held(&rt).drafts[0].text,
        "Check the sensor first. Then measure the drift."
    );
    hit(&mut rt, "keep-d:d1");
    hit(&mut rt, "remove-d:d1");
    settle(&mut rt, 35);
    assert!(config.decoded().notes.is_empty());
    assert!(rect_of(&rt, "note-d:d1").is_none());
}

#[derive(Clone)]
struct Call(Operation, Op, Vec<u8>);

type Calls = Rc<RefCell<Vec<Call>>>;

fn wire(rt: &mut Runtime<App>, replies: Vec<Result<Sent, NotSent>>, settled: bool) -> Calls {
    let calls: Calls = Default::default();
    let seen = calls.clone();
    let mut replies = VecDeque::from(replies);
    rt.update(|s, _| {
        if settled {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        }
        s.documents.notes.wire = Some(Box::new(move |op, method, bytes| {
            seen.borrow_mut().push(Call(op.clone(), method, bytes));
            replies
                .pop_front()
                .expect("an unexpected send left the window")
        }));
    });
    calls
}

fn taken() -> Result<Sent, NotSent> {
    Ok(Sent {
        review: "review_path".into(),
        notes: Default::default(),
        replies: Vec::new(),
        states: Vec::new(),
        round: Some(1),
        replayed: false,
        detail: None,
    })
}

fn draft(rt: &mut Runtime<App>) {
    whole(rt);
    text(rt, "Read this first.");
    escape(rt);
}

fn params(call: &Call) -> Value {
    serde_json::from_slice::<Value>(&call.2).unwrap()["params"].clone()
}

#[test]
fn one_gated_round_sends_every_ready_note_and_taken_removes_the_drafts_without_answering_the_ask() {
    let mut rt = window_of((1400., 900.));
    rt.update(|s, tx| {
        crate::ask_scene(s, crate::AskScene::Form);
        let form = s
            .model
            .asks
            .iter()
            .find_map(|ask| ask.form.clone())
            .expect("sample form");
        let id = scenes::ask(s);
        s.model
            .asks
            .iter_mut()
            .find(|ask| ask.id == id)
            .unwrap()
            .form = Some(form);
        crate::panes::ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), &id);
        crate::panes::ask_dialog::set_reading(s, Some(0), Some(tx));
        tx.focus(crate::dialog::SURFACE, false);
    });
    settle(&mut rt, 5);
    draft(&mut rt);
    whole(&mut rt);
    text(&mut rt, "Check the west side too.");
    let key = shown(&rt.state, crate::state::FIRST).unwrap().0.key.clone();
    let addressee = shown(&rt.state, crate::state::FIRST)
        .unwrap()
        .0
        .addressee
        .clone();
    let calls = wire(&mut rt, vec![taken()], true);
    // The note field itself holds the keyboard when the person's own send
    // chord is pressed.
    physical_send_chord(&mut rt, false);
    settle(&mut rt, 3);
    assert!(rt.state.drafts.notes(&key).is_none());
    assert!(rt.state.data.ask_replies.is_empty());
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::Ask(_))
    ));
    let line = alfonso_core::panes::review_send::sent_line(
        &addressee,
        Some(rt.state.app_clock_ms()),
        rt.state.zone(),
    );
    assert!(top_of(&rt, &line).is_some(), "{line}");
    let calls = calls.borrow();
    let Call(operation, op, _) = &calls[0];
    assert_eq!(calls.len(), 1);
    assert_eq!(operation.kind, "review.round");
    assert_eq!(operation.target, key);
    assert_eq!(operation.choice, "2 notes");
    assert_eq!(*op, Op::CoreReviewCreate);
    let p = params(&calls[0]);
    assert_eq!(p["notes"][0]["text"], "Read this first.");
    assert_eq!(p["notes"][1]["text"], "Check the west side too.");
    assert_eq!(p["notes"].as_array().unwrap().len(), 2);
    assert!(!p["sendId"].as_str().unwrap().is_empty());
}

#[test]
fn a_slow_review_lookup_sends_only_the_notes_approved_by_the_press() {
    let mut rt = reader(1280.);
    draft(&mut rt);
    whole(&mut rt);
    text(&mut rt, "Keep this wording too.");
    escape(&mut rt);
    let key = shown(&rt.state, crate::state::FIRST).unwrap().0.key.clone();
    let calls = wire(&mut rt, vec![taken()], true);
    rt.update(|s, _| s.documents.notes.hold_lookup = true);
    hit(&mut rt, SEND);
    assert!(
        calls.borrow().is_empty(),
        "the review lookup has not answered"
    );
    assert!(rt.state.documents.notes.activity.sending(&key));
    let locked_controls_hidden =
        rect_of(&rt, "edit-d:d1").is_none() && rect_of(&rt, "remove-d:d2").is_none();

    rt.update(|s, tx| edit(s, "d1", tx));
    settle(&mut rt, 3);
    if rect_of(&rt, "note-text").is_some() {
        text(&mut rt, " Late edit.");
        escape(&mut rt);
    }
    rt.update(|s, tx| remove(s, "d2", tx));
    whole(&mut rt);
    text(&mut rt, "A note for the next round.");
    escape(&mut rt);

    review_arrives(&mut rt, &key, Ok(Some("review_path".into())));
    let calls = calls.borrow();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0.choice, "2 notes");
    assert_eq!(calls[0].1, Op::CoreReviewRound);
    let sent = params(&calls[0]);
    let words: Vec<_> = sent["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|note| note["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        words,
        ["Read this first.", "Keep this wording too."],
        "the lookup must not change the authorized round"
    );
    assert_eq!(held(&rt).drafts.len(), 1);
    assert_eq!(held(&rt).drafts[0].text, "A note for the next round.");
    assert!(
        locked_controls_hidden,
        "the frozen notes still offered edit or removal"
    );
}

fn review_arrives(rt: &mut Runtime<App>, key: &str, result: Result<Option<String>, String>) {
    let key = key.to_owned();
    rt.update(move |s, _| {
        let (_, place) = s.documents.notes.held_lookup.as_ref().expect("send lookup");
        s.data.document_notes.push(DocumentNotesReply::Found {
            key,
            for_send: Some(place.clone()),
            result,
        });
        s.wake_for_poll();
    });
    settle(rt, 3);
}

#[test]
fn a_delayed_attachment_lookup_cannot_send_notes_on_another_link() {
    delayed_attachment(false, true);
}

#[test]
fn a_delayed_attachment_lookup_cannot_spend_a_replacement_paired_link() {
    delayed_attachment(true, true);
}

#[test]
fn a_delayed_attachment_lookup_can_still_send_one_round_on_its_own_link() {
    delayed_attachment(false, false);
    delayed_attachment(true, false);
}

fn delayed_attachment(paired: bool, replace: bool) {
    use alfonso_core::wire::{asks, snapshot::Update};

    fn list_on_shed(s: &mut App, id: &str) {
        let agent = &s.model.asks.iter().find(|row| row.id == id).unwrap().agent;
        let list = serde_json::json!({"result":[{
            "requestID":id, "question":"Plant peas?", "askedAt":10,
            "askerAgentID":agent, "revision":1
        }]});
        let (rows, skipped) = asks::pending(list.to_string().as_bytes()).unwrap();
        assert!(skipped.is_empty());
        s.data.scene_paired("shed");
        s.data
            .asks
            .apply_there("shed", Update::All { rows, at: None });
        assert_eq!(s.data.asks.computer_of(id), Some(Some("shed")));
    }

    let mut rt = window_of((1400., 900.));
    rt.update(move |s, tx| {
        let id = scenes::ask(s);
        if paired {
            list_on_shed(s, &id);
        }
        crate::panes::ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), &id);
        crate::panes::ask_dialog::set_reading(s, Some(0), Some(tx));
        tx.focus(crate::dialog::SURFACE, false);
    });
    settle(&mut rt, 5);
    draft(&mut rt);
    let view = shown(&rt.state, crate::state::FIRST).unwrap().0;
    let key = view.key.clone();
    let Subject::Artifact { ask, .. } = &view.subject else {
        panic!("expected attachment")
    };
    let ask = ask.clone();
    let calls = wire(&mut rt, vec![taken()], true);
    let original = rt.state.data.ask_at(&ask);
    rt.update(|s, _| s.documents.notes.hold_lookup = true);
    hit(&mut rt, SEND);
    assert!(calls.borrow().is_empty());
    assert!(held(&rt).in_flight("d1"));
    if !replace {
        review_arrives(&mut rt, &key, Ok(None));
        assert_eq!(calls.borrow().len(), 1);
        assert_eq!(
            params(&calls.borrow()[0])["notes"][0]["text"],
            "Read this first."
        );
        assert!(rt.state.drafts.notes(&key).is_none());
        return;
    }
    rt.update(move |s, _| {
        list_on_shed(s, &ask);
        assert_ne!(s.data.ask_at(&ask), original);
        assert_eq!(s.data.asks.computer_of(&ask), Some(Some("shed")));
    });
    review_arrives(&mut rt, &key, Ok(None));
    assert!(
        calls.borrow().is_empty(),
        "the lookup used the replacement link"
    );
    assert!(!sending(&rt.state, &key));
    assert!(!held(&rt).in_flight("d1"));
    assert!(held(&rt).round.is_none());
    assert_eq!(held(&rt).drafts[0].text, "Read this first.");
    assert!(rt.state.data.ask_replies.is_empty());
}

#[test]
fn a_failed_review_lookup_unlocks_the_drafts_without_sending() {
    let mut rt = reader(1280.);
    draft(&mut rt);
    let key = shown(&rt.state, crate::state::FIRST).unwrap().0.key.clone();
    let calls = wire(&mut rt, vec![], true);
    rt.update(|s, _| s.documents.notes.hold_lookup = true);
    hit(&mut rt, SEND);
    assert!(held(&rt).in_flight("d1"));
    review_arrives(&mut rt, &key, Err("Lookup did not answer".into()));
    assert!(calls.borrow().is_empty());
    assert!(!rt.state.documents.notes.activity.sending(&key));
    assert!(!held(&rt).in_flight("d1"));
    assert_eq!(held(&rt).drafts[0].text, "Read this first.");
    assert!(matches!(
        &held(&rt).last,
        Some(alfonso_core::wire::notes::Last::Refused(reason)) if reason.contains("Lookup did not answer")
    ));
    hit(&mut rt, "edit-d:d1");
    text(&mut rt, " A new version.");
    assert_eq!(held(&rt).drafts[0].text, "Read this first. A new version.");
}

#[test]
fn losing_the_answer_keeps_the_round_and_only_another_press_sends_identical_bytes_and_id() {
    let config = Config::new();
    let mut rt = config.window(false);
    draft(&mut rt);
    let calls = wire(
        &mut rt,
        vec![Err(NotSent::Unknown("timed out".into())), taken()],
        true,
    );
    hit(&mut rt, SEND);
    let key = shown(&rt.state, crate::state::FIRST).unwrap().0.key.clone();
    let persisted = config.decoded();
    let saved = persisted.notes[&key]
        .round
        .as_ref()
        .expect("the round was saved before going out");
    assert_eq!(saved.params, params(&calls.borrow()[0]));
    assert!(held(&rt).round.is_some());
    assert!(
        top_of(
            &rt,
            "No answer came, so the notes may have arrived. Sending again sends the same notes."
        )
        .is_some()
    );
    let_pass(&mut rt, 120.);
    settle(&mut rt, 5);
    assert_eq!(calls.borrow().len(), 1, "time passing resent the round");
    physical_send_chord(&mut rt, false);
    settle(&mut rt, 3);
    let calls = calls.borrow();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].2, calls[1].2,
        "a retry must keep the exact request bytes"
    );
    assert_eq!(params(&calls[0])["sendId"], params(&calls[1])["sendId"]);
    assert!(rt.state.drafts.notes(&key).is_none());
}

#[test]
fn a_refused_round_shows_the_reason_and_keeps_the_draft() {
    let mut rt = reader(1280.);
    draft(&mut rt);
    let reason = "These notes couldn’t be taken yet.";
    let calls = wire(&mut rt, vec![Err(NotSent::Refused(reason.into()))], true);
    hit(&mut rt, SEND);
    assert_eq!(calls.borrow().len(), 1);
    assert!(top_of(&rt, reason).is_some());
    assert!(held(&rt).round.is_none());
    assert_eq!(held(&rt).drafts[0].text, "Read this first.");
}

#[test]
fn the_second_click_and_a_held_keys_repeat_send_nothing_even_after_a_refusal() {
    let mut rt = reader(1280.);
    draft(&mut rt);
    let calls = wire(
        &mut rt,
        vec![Err(NotSent::Refused("No".into())), taken()],
        true,
    );
    let at = rect_of(&rt, SEND).unwrap();
    hit(&mut rt, SEND);
    assert_eq!(calls.borrow().len(), 1);
    click(&mut rt, at);
    settle(&mut rt, 3);
    assert_eq!(calls.borrow().len(), 1, "a double click sent twice");
    rt.repeat_key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(&mut rt, 3);
    assert_eq!(calls.borrow().len(), 1, "a held key's repeat sent");
    physical_send_chord(&mut rt, false);
    settle(&mut rt, 3);
    assert_eq!(
        calls.borrow().len(),
        2,
        "a new press was not offered after refusal"
    );
}

#[test]
fn a_scripted_window_keeps_no_new_drafts_and_cannot_send_existing_ones() {
    let config = Config::new();
    let mut rt = config.window(true);
    let key = shown(&rt.state, crate::state::FIRST).unwrap().0.key.clone();
    assert!(rt.state.windows.first().gate.looks_only());
    whole(&mut rt);
    hit(&mut rt, "comment-whole-document");
    settle(&mut rt, 35);
    assert!(
        rt.state.drafts.notes(&key).is_none(),
        "the scripted window kept a draft"
    );
    assert!(
        !config.file().exists(),
        "the scripted window wrote drafts to disk"
    );
    // A script can open a document which already had an unsent draft.
    let mut existing = Notes::new(
        shown(&rt.state, crate::state::FIRST)
            .unwrap()
            .0
            .subject
            .clone(),
    );
    let id = existing.add(Kind::Comment, None);
    existing.edit(&id, Some("Already written.".into()), None);
    drop(rt);
    let mut persisted = Drafts::default();
    persisted.notes.insert(key.clone(), existing.clone());
    persisted.write(&config.file()).unwrap();
    let mut rt = config.window(true);
    let calls = wire(&mut rt, vec![taken(), taken()], false);
    press_return(&mut rt, true);
    hit(&mut rt, SEND);
    hit(&mut rt, "remove-d:d1");
    settle(&mut rt, 35);
    assert!(calls.borrow().is_empty(), "the scripted window sent notes");
    assert_eq!(held(&rt), &existing);
    assert_eq!(config.decoded().notes[&key], existing);
}

#[test]
fn selectable_source_tracking_does_not_change_the_documents_picture() {
    fn draw(view: &(App, bool), _: &mut rune::Cx<(App, bool)>) -> rune::El {
        use crate::panes::document::draw::markdown_with;
        // The same reader Markdown and fonts, only source bookkeeping toggled.
        markdown_with(
            &crate::state::InWindow::new(&view.0, crate::state::FIRST),
            (DOC, None),
            rune_kit::markdown::Markdown::new(DOC).track_source(view.1),
            |_, _, _| {},
        )
        .key("parity-markdown")
    }
    let app = || {
        App::with_config(
            Options {
                sample: true,
                ..Options::default()
            },
            None,
            false,
        )
    };
    let window = |track| {
        let mut rt = Runtime::new((app(), track), draw, (700., 520.), Env::new(false, 1.));
        rt.frame(0.);
        rt.frame(0.);
        rt
    };
    let before = window(false);
    let after = window(true);
    assert_eq!(before.instances.len(), after.instances.len());
    for (a, b) in before.instances.iter().zip(after.instances.iter()) {
        assert_eq!(
            (a.rect, a.fill, a.border, a.params),
            (b.rect, b.fill, b.border, b.params)
        );
    }
    let text = |rt: &Runtime<_>| {
        rt.elements()
            .into_iter()
            .map(|e| (e.key, e.text, e.rect))
            .collect::<Vec<_>>()
    };
    assert_eq!(text(&before), text(&after));
    assert!(
        text(&after)
            .iter()
            .any(|(_, text, _)| text.as_deref() == Some("First bold tail."))
    );
}

#[test]
fn earlier_rounds_and_replies_stay_visible_and_only_certain_passages_move_to_a_new_version() {
    use alfonso_core::wire::reviews as review;

    let mut rt = reader(1280.);
    // Keep the sample's independently virtualised cache rows out of the
    // idle-frame check for this document.
    rt.update(|s, _| crate::pane_alone(s, alfonso_core::views::Component::Alfonso));
    let (view, _) = shown(&rt.state, crate::state::FIRST).unwrap();
    let key = view.key.clone();
    let Subject::File { sha256, .. } = &view.subject else {
        unreachable!()
    };
    let version = sha256.clone();
    let notes = [
        ("path", "the path", 5, "Move the marker."),
        ("line", "Second block.", 3, "Which reading was last?"),
    ]
    .map(|(id, exact, line, text)| review::Note {
        id: id.into(),
        kind: "question".into(),
        round: 1,
        anchor: Some(review::Anchor {
            exact: Some(exact.into()),
            start_line: Some(line),
            end_line: Some(line),
        }),
        text: text.into(),
        replacement: None,
        state: "open".into(),
        reason: None,
        replies: vec![review::Reply {
            id: format!("reply-{id}"),
            agent: true,
            text: "The measurements agree.".into(),
            at: 0,
        }],
    });
    let id = "review_path".to_string();
    rt.update(|s, _| {
        s.documents
            .notes
            .activity
            .found(&key, &Ok(Some(id.clone())));
        let detail = review::Detail {
            id: id.clone(),
            document: review::Document::File { path: PATH.into() },
            subject: None,
            rounds: vec![review::Round {
                number: 1,
                version: Some(version),
                snapshot: review::Snapshot::Unavailable("not kept".into()),
            }],
            notes: notes.into(),
        };
        s.data.reviews.apply_read(id, Ok((detail, Vec::new())));
    });
    settle(&mut rt, 5);
    let [path, line] = ["path", "line"].map(|id| {
        let (view, source) = shown(&rt.state, crate::state::FIRST).unwrap();
        let cards = rules::cards(
            &view.subject,
            source,
            None,
            false,
            rt.state.data.reviews.by_id["review_path"].detail.as_ref(),
        );
        let card = cards
            .iter()
            .find(|card| card.id == format!("s:{id}"))
            .unwrap();
        format!("{}-passage-{}", view.root, card.tag)
    });
    assert!(top_of(&rt, "The measurements agree.").is_some());
    assert!(rt.find(&path).is_some() && rt.find(&line).is_some());
    rt.update(|s, tx| {
        s.close_dialog(tx.window_key());
        s.documents.samples.insert(
            PATH.into(),
            Reply::File(
                format!("# Revision\n\nInspect the path.\n\n{DOC}")
                    .into_bytes()
                    .into(),
            ),
        );
        document::open(s, scenes::file(PATH, None, true), Some(tx));
    });
    settle(&mut rt, 8);
    let (view, _) = shown(&rt.state, crate::state::FIRST).unwrap();
    let update_key =
        |old: &str| format!("{}-passage-{}", view.root, old.rsplit_once('-').unwrap().1);
    assert!(
        rt.find(&update_key(&path)).is_none(),
        "a now-ambiguous quote must not move to either place"
    );
    assert!(
        rt.find(&update_key(&line)).is_some(),
        "the unique quote moved to its new line"
    );
    assert!(
        top_of(&rt, "Move the marker.").is_some(),
        "the old note is still readable"
    );
    assert!(top_of(&rt, "The measurements agree.").is_some());
    settle(&mut rt, 48);
    assert!(!rt.frame(1. / 60.), "the reader requests no frame at rest");
}

/// The computer a review is on can be away when Send is pressed. Nothing was
/// sent then, so the notes can be changed and removed, unlike those of a round
/// that may have arrived at an earlier try.
#[test]
fn notes_that_couldnt_leave_stay_the_persons_to_change() {
    use alfonso_core::wire::notes::Last;

    const REVIEW: &str = "review_path";
    let mut rt = reader(1280.);
    draft(&mut rt);
    let key = shown(&rt.state, crate::state::FIRST).unwrap().0.key.clone();
    // A window of a test has no link to any computer.
    let press = move |rt: &mut Runtime<App>| {
        let key = key.clone();
        rt.update(move |s, tx| {
            let mut notes = s.drafts.notes(&key).cloned().unwrap();
            notes.freeze_round(None);
            save(s, tx.window_key(), &key, notes);
            dispatch(s, tx.window_key(), key, Some(REVIEW.into()), None, None);
        });
        settle(rt, 3);
    };
    let said = |rt: &Runtime<App>| match &held(rt).last {
        Some(Last::Refused(why)) => why.clone(),
        last => panic!("{last:?}"),
    };
    rt.update(|s, _| {
        s.data.scene_paired("shed");
        s.data.review_found(REVIEW, Some("shed"), None);
    });
    press(&mut rt);
    assert!(held(&rt).round.is_none() && !held(&rt).in_flight("d1"));
    assert!(rect_of(&rt, "edit-d:d1").is_some(), "Edit is offered");
    let refusal = said(&rt);
    assert_eq!(
        refusal,
        "Another computer can\u{2019}t be reached right now. Your notes weren\u{2019}t sent."
    );
    assert!(top_of(&rt, &refusal).is_some(), "{refusal}");

    rt.update(|s, _| s.data.review_found(REVIEW, None, None));
    press(&mut rt);
    assert_eq!(said(&rt), sending::NO_LINK, "this computer's own link");
    assert!(!held(&rt).in_flight("d1"));

    // A round whose answer was lost is kept whole for the next press.
    rt.update(|s, tx| {
        let (view, _) = shown(s, tx.window_key()).unwrap();
        let key = view.key.clone();
        let mut notes = s.drafts.notes(&key).cloned().unwrap();
        notes.round_to_send(Some(REVIEW), "send_1").unwrap();
        save(s, tx.window_key(), &key, notes);
    });
    press(&mut rt);
    assert!(held(&rt).round.is_some() && held(&rt).in_flight("d1"));
}

/// The Fonso answers a note while the document stays open: its review is
/// among those the poll reads again until the document closes.
#[test]
fn the_review_beside_an_open_document_is_read_again_while_it_shows() {
    use crate::source::reader_reads;

    let mut rt = reader(1280.);
    let wanted = |rt: &Runtime<App>| crate::panes::reader::wanted(&rt.state);
    let review = "review_path".to_owned();
    assert!(!wanted(&rt).reviews.contains(&review), "none is found yet");
    let key = shown(&rt.state, crate::state::FIRST).unwrap().0.key.clone();
    let found = Ok(Some(review.clone()));
    rt.update(move |s, _| s.documents.notes.activity.found(&key, &found));
    let wants = wanted(&rt);
    assert!(wants.reviews.contains(&review));
    let due = reader_reads::due(&rt.state.data, &wants, None);
    assert!(due.reviews.contains(&review));
    escape(&mut rt);
    assert!(!wanted(&rt).reviews.contains(&review), "it closed");
}

fn document_with_sent_note() -> Runtime<App> {
    use alfonso_core::wire::reviews as review;

    let mut rt = reader(1280.);
    let drafts = shown(&rt.state, crate::state::FIRST).unwrap().0.key.clone();
    let id = "review_path".to_string();
    let note = review::Note {
        id: "path".into(),
        kind: "question".into(),
        round: 1,
        anchor: None,
        text: "Which marker did the survey use?".into(),
        replacement: None,
        state: "open".into(),
        reason: None,
        replies: Vec::new(),
    };
    rt.update(|s, _| {
        s.documents
            .notes
            .activity
            .found(&drafts, &Ok(Some(id.clone())));
        let detail = review::Detail {
            id: id.clone(),
            document: review::Document::File { path: PATH.into() },
            subject: None,
            rounds: vec![review::Round {
                number: 1,
                version: None,
                snapshot: review::Snapshot::Unavailable("not kept".into()),
            }],
            notes: vec![note],
        };
        s.data.reviews.apply_read(id, Ok((detail, Vec::new())));
    });
    settle(&mut rt, 5);
    rt
}

/// A sent note in the margin takes a reply and Done as drafts, which wait
/// with the document's other drafts and go to its review in one round.
#[test]
fn a_reply_and_done_on_a_sent_note_wait_in_the_margin_and_go_in_one_round() {
    let mut rt = document_with_sent_note();
    let drafts = shown(&rt.state, crate::state::FIRST).unwrap().0.key.clone();
    let calls = wire(&mut rt, vec![taken()], true);
    hit(&mut rt, "reply-path");
    assert!(rect_of(&rt, REPLY_FIELD).is_some(), "Reply opens the field");
    text(&mut rt, "The second one.");
    key(&mut rt, Key::Enter, Mods::default());
    assert!(
        rect_of(&rt, REPLY_FIELD).is_none(),
        "Return adds the reply and closes the field"
    );
    hit(&mut rt, "state-path");
    let waiting = held(&rt);
    assert_eq!(waiting.replies[0].text, "The second one.");
    assert_eq!(waiting.marks[0].state, MarkState::Done);
    assert!(top_of(&rt, "1 reply and 1 mark not sent").is_some());
    assert!(
        top_of(&rt, "Done \u{b7} not sent").is_some(),
        "the note's state waits"
    );

    hit(&mut rt, SEND);
    settle(&mut rt, 3);
    let calls = calls.borrow();
    assert_eq!(calls.len(), 1, "one round");
    assert_eq!(calls[0].0.choice, "1 reply and 1 mark");
    let p = params(&calls[0]);
    assert_eq!(p["review"], "review_path");
    assert_eq!(
        p["replies"],
        serde_json::json!([{ "note": "path", "text": "The second one." }])
    );
    assert_eq!(
        p["states"],
        serde_json::json!([{ "note": "path", "state": "done" }])
    );
    assert!(
        rt.state.drafts.notes(&drafts).is_none(),
        "the round took both"
    );
}

#[test]
fn multiline_document_reply_keeps_both_lines_in_one_draft() {
    let mut rt = document_with_sent_note();
    rt.update(|s, _| s.input.plain = alfonso_core::input::KeyChoice::NewLine);
    let calls = wire(&mut rt, vec![], true);
    hit(&mut rt, "reply-path");
    text(&mut rt, "The second one.");
    key(&mut rt, Key::Enter, Mods::default());
    assert!(rect_of(&rt, REPLY_FIELD).is_some());
    let (view, _) = shown(&rt.state, crate::state::FIRST).unwrap();
    assert!(
        rt.state
            .drafts
            .notes(&view.key)
            .is_none_or(|notes| notes.replies.is_empty())
    );
    text(&mut rt, "By the gate.");
    key(
        &mut rt,
        Key::Enter,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert!(rect_of(&rt, REPLY_FIELD).is_none());
    assert!(
        calls.borrow().is_empty(),
        "adding a reply does not send its round"
    );
    let replies = &held(&rt).replies;
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].text, "The second one.\nBy the gate.");
}

#[test]
fn a_note_being_written_records_a_voice_message_whose_words_go_into_its_text() {
    use alfonso_core::voice::{Outcome, Phase};

    let mut rt = reader(1000.);
    rt.update(|s, _| {
        s.voice.here = Some(crate::voice::scenes::here());
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    whole(&mut rt);
    text(&mut rt, "Shorter");
    let microphone = rect_of(&rt, "note-microphone").expect("the microphone");
    let keep = labelled(&rt, rules::KEEP_DRAFT).expect("Keep");
    assert!(
        microphone[0] + microphone[2] <= keep[0],
        "beside Keep, before it"
    );

    click(&mut rt, microphone);
    settle(&mut rt, 3);
    let [x, y, w, h] = rect_of(&rt, "note-voice").expect("the strip");
    for key in ["note-voice-cancel", "note-voice-done"] {
        let [left, top, width, height] = rect_of(&rt, key).expect(key);
        assert!(left >= x && left + width <= x + w + 0.5, "{key}");
        assert!(top >= y && top + height <= y + h + 0.5, "{key}");
    }
    assert!(rect_of(&rt, "note-text").is_none(), "in place of the words");
    let note = shown(&rt.state, crate::state::FIRST)
        .and_then(|(view, _)| view.editing.as_ref())
        .map(|editing| editing.id.clone())
        .expect("the note being written");
    let at = crate::voice::VoiceBox::Note {
        window: rt.state.windows.first_id(),
        note,
    };
    rt.update(|s, _| {
        s.voice
            .recorder()
            .expect("the microphone records")
            .captured()
            .lock()
            .unwrap()
            .push(&[0.25; 32_000], 16_000, 1);
    });
    settle(&mut rt, 3);
    press_return(&mut rt, false);
    settle(&mut rt, 2);
    let held = rt.state.voice.held(&at).expect("the recording");
    assert_eq!(held.session.phase, Phase::Transcribing, "Return is Done");
    let recording = held.recording;
    rt.update(move |s, _| {
        s.voice.arrive(crate::voice::Arrival::Transcribed {
            recording,
            outcome: Outcome::Text("please".into()),
            routed: None,
        })
    });
    settle(&mut rt, 3);
    let words = shown(&rt.state, crate::state::FIRST)
        .and_then(|(view, _)| view.editing.as_ref())
        .map(|editing| editing.text.text.clone());
    assert_eq!(words.as_deref(), Some("Shorter please"));
    assert!(rect_of(&rt, "note-text").is_some(), "the words are back");
}
