//! What the person changes in a memory and hasn't saved. It stays with that
//! memory in its window, the list marks the memory, and the buttons under its
//! fields save it or take it back.

use alfonso_core::app_update::Unfinished;
use alfonso_core::magic_context::dispatch::ColumnChange;
use alfonso_core::magic_context::memories::WORDS_NOTE;
use rune::TextEdit;

use super::*;
use crate::screen_tests::{click, top_of};
use crate::state::FIRST;

const WORDS: &str = "Ask before the list is printed.";
const SAVE: &str = "mc-save";
const UNDO: &str = "mc-undo-edit";

/// Opens memory `id` in the detail column, and waits until its fields show.
fn open(rt: &mut Runtime<App>, id: u64) {
    rt.update(move |s, _| {
        let held = &*s.data.magic_context;
        s.windows.first_mut().magic.open(id, held);
        s.wake_for_poll();
    });
    until(rt, |rt| {
        let detail = rt.state.magic_context(FIRST).detail();
        detail.is_some_and(|detail| detail.memory.id == id)
            && view(&rt.state).draft.is_some()
            && rect_of(rt, "mc-says").is_some()
    });
}

/// Shows `destination` as picking it in the project menu does.
fn go(rt: &mut Runtime<App>, destination: Destination) {
    rt.update(move |s, tx| {
        s.change_magic(tx.window_key(), |view, pages| {
            view.select(destination, pages)
        });
        s.wake_for_poll();
    });
}

fn change(rt: &mut Runtime<App>, words: &str, importance: &str) {
    let (words, importance) = (TextEdit::new(words), TextEdit::new(importance));
    rt.update(move |s, _| {
        let draft = view_mut(s).draft.as_mut().unwrap();
        draft.says = words;
        draft.importance = importance;
    });
}

/// The words and the importance the fields hold.
fn fields(rt: &Runtime<App>) -> [String; 2] {
    let draft = view(&rt.state).draft.as_ref().unwrap();
    [draft.says.text.clone(), draft.importance.text.clone()]
}

fn marked(rt: &Runtime<App>, id: u64) -> bool {
    let row = drawn(rt, &format!("mc-memory-{id}"));
    row.label.unwrap().contains(", not saved")
}

fn unfinished(rt: &Runtime<App>) -> bool {
    crate::unfinished::list(&rt.state).contains(&Unfinished::Form)
}

fn press(rt: &mut Runtime<App>, key: &str) {
    until(rt, |rt| {
        rect_of(rt, key).is_some() && drawn(rt, key).focusable
    });
    let at = rect_of(rt, key).unwrap();
    click(rt, at);
    rt.frame(1. / 60.);
}

#[test]
fn a_changed_memory_keeps_its_change_until_it_is_taken_back() {
    let (mut rt, runs) = window();
    project(&mut rt);
    open(&mut rt, 2);
    let saved = fields(&rt);
    let changed = [WORDS.to_owned(), "85".to_owned()];
    assert!(!unfinished(&rt) && !marked(&rt, 2));
    assert!(top_of(&rt, WORDS_NOTE).is_some());
    assert!(rect_of(&rt, UNDO).is_none());
    let under = rect_of(&rt, "mc-history-toggle").unwrap();
    // Both texts fit the text box at its least height, so only the row under
    // the fields could move what follows.
    change(&mut rt, WORDS, "85");
    until(&mut rt, |rt| rect_of(rt, UNDO).is_some());
    assert_eq!(
        rect_of(&rt, "mc-history-toggle").unwrap(),
        under,
        "the buttons take the note's room and move nothing"
    );
    assert!(unfinished(&rt) && marked(&rt, 2));
    assert!(
        top_of(&rt, WORDS_NOTE).is_none(),
        "beside a change that isn't saved the note would say it is on its way"
    );

    // Over another memory, which has its own words and no mark.
    open(&mut rt, 3);
    assert_ne!(fields(&rt), changed);
    assert!(unfinished(&rt) && marked(&rt, 2) && !marked(&rt, 3));
    open(&mut rt, 2);
    assert_eq!(fields(&rt), changed);

    // Over closing it, and over another project's memories.
    rt.update(|s, _| view_mut(s).close());
    open(&mut rt, 2);
    assert_eq!(fields(&rt), changed);
    go(&mut rt, Destination::You);
    assert!(unfinished(&rt));
    go(&mut rt, Destination::Project("pj-atlas".into()));
    until(&mut rt, |rt| rect_of(rt, "mc-memory-2").is_some());
    assert!(marked(&rt, 2));
    open(&mut rt, 2);
    assert_eq!(fields(&rt), changed);

    // Escape takes back the one field, Undo changes all of them.
    rt.update(|_, tx| tx.focus("mc-importance", false));
    rt.frame(1. / 60.);
    key(&mut rt, Key::Escape);
    assert_eq!(fields(&rt), [changed[0].clone(), saved[1].clone()]);
    assert!(marked(&rt, 2));
    press(&mut rt, UNDO);
    assert_eq!(fields(&rt), saved);
    until(&mut rt, |rt| top_of(rt, WORDS_NOTE).is_some());
    assert!(!unfinished(&rt) && !marked(&rt, 2));
    assert!(runs.borrow().is_empty(), "nothing was sent");
}

/// One Save stands for the whole memory, so one press sends everything that
/// changed in one edit, and the key does the same from the text.
#[test]
fn save_sends_every_change_in_one_edit() {
    for by_key in [false, true] {
        let (mut rt, runs) = window();
        project(&mut rt);
        open(&mut rt, 2);
        change(&mut rt, WORDS, "85");
        rt.update(|s, tx| {
            view_mut(s).draft.as_mut().unwrap().category = Some("swe:naming".into());
            tx.focus("mc-says", false);
        });
        until(&mut rt, |rt| {
            rect_of(rt, SAVE).is_some() && drawn(rt, SAVE).focusable
        });
        if by_key {
            let mac = cfg!(target_os = "macos");
            let mods = Mods {
                cmd: mac,
                ctrl: !mac,
                ..Mods::default()
            };
            key_with(&mut rt, Key::Enter, mods);
        } else {
            press(&mut rt, SAVE);
        }
        until(&mut rt, |_| !runs.borrow().is_empty());
        let runs = runs.borrow();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0]["id"], "project_memory_edit");
        let sent = &runs[0]["args"];
        assert_eq!(sent["content"], WORDS);
        assert_eq!(sent["category"], "swe:naming");
        assert_eq!(sent["importance"], 85);
    }
}

/// What can't be saved leaves Save greyed, and nothing of the rest goes
/// without it.
#[test]
fn save_waits_while_a_field_cant_be_saved() {
    let (mut rt, runs) = window();
    project(&mut rt);
    open(&mut rt, 2);
    for (words, importance) in [(" ", "85"), (WORDS, "101"), (WORDS, "high"), (WORDS, "")] {
        change(&mut rt, words, importance);
        until(&mut rt, |rt| rect_of(rt, SAVE).is_some());
        for _ in 0..10 {
            rt.frame(1. / 60.);
        }
        assert!(drawn(&rt, SAVE).disabled, "{words:?}, {importance:?}");
        assert!(!drawn(&rt, UNDO).disabled);
    }
    assert!(runs.borrow().is_empty());
}

/// Once Magic Context has a change, it is no longer an unsaved one: neither
/// in the memory open, nor in one left before the answer came. What the
/// person typed since stays.
#[test]
fn a_saved_change_is_no_longer_an_unsaved_one() {
    let (mut rt, _runs) = window();
    project(&mut rt);
    open(&mut rt, 2);
    let mut detail = rt.state.data.magic_context.details[&2].clone();
    detail.memory.content = WORDS.into();
    detail.memory.importance = Some(85);
    let memory = detail.memory.clone();

    change(&mut rt, WORDS, "90");
    rt.update(move |s, _| view_mut(s).accept_detail(&detail));
    assert_eq!(fields(&rt)[1], "90");
    assert!(unfinished(&rt), "the importance was changed again");
    change(&mut rt, WORDS, "85");
    assert!(!unfinished(&rt));

    open(&mut rt, 3);
    open(&mut rt, 2);
    change(&mut rt, WORDS, "85");
    open(&mut rt, 3);
    assert!(unfinished(&rt));
    rt.update(move |s, _| assert!(view_mut(s).follow_list(&[memory])));
    assert!(!unfinished(&rt));
}

/// A memory that was deleted takes its change with it, and leaves the one
/// that is open alone.
#[test]
fn a_deleted_memory_takes_its_change_with_it() {
    let (mut rt, _runs) = window();
    project(&mut rt);
    open(&mut rt, 2);
    change(&mut rt, WORDS, "85");
    open(&mut rt, 3);
    change(&mut rt, WORDS, "85");
    let gone = ColumnChange::DeletedMemories {
        subject: view(&rt.state).destination.subject(),
        ids: vec![2],
    };
    rt.update(move |s, _| assert!(view_mut(s).forget_gone(&gone)));
    assert!(!view(&rt.state).holds_unsaved(2));
    assert!(view(&rt.state).holds_unsaved(3));
    assert_eq!(fields(&rt)[0], WORDS);
}
