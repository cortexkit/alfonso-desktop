//! Somebody else changes the opened memory while a person is changing it: its
//! newer text comes beside their own words, moves nothing of theirs, and a
//! save of theirs goes through once they have seen it.

use alfonso_core::app_update::Unfinished;
use alfonso_core::magic_context::changed::{LINES, NOW_SAYS, PRESS_SAVE_AGAIN};
use rune::TextEdit;
use serde_json::json;

use super::*;
use crate::screen_tests::{click, settle};

const SAYS: &str = "mc-says";
const BLOCK: &str = "mc-newer-text";
const USE: &str = "mc-use-newer";
const SAVE: &str = "mc-save";
const NEWER: &str = "The head is rebuilt every night.";
const STALE: &str =
    include_str!("../../../fixtures/mc-user-commands-samples-v4/preview-stale.json");

/// Memory 2 as Magic Context has it: what anybody's changes set, over the
/// recorded memory, and a version for each.
#[derive(Default)]
struct Stored {
    version: u64,
    set: serde_json::Map<String, Value>,
}

impl Stored {
    fn change(&mut self, set: Value) {
        self.version += 1;
        self.set.extend(set.as_object().unwrap().clone());
    }
}

type Shared = Rc<RefCell<Stored>>;

/// The recorded project with memory 2 open and the keyboard in its text. A
/// save changes the memory, unless it was changed after the save's preview.
fn opened() -> (Runtime<App>, Runs, Shared) {
    let stored = Shared::default();
    let shared = stored.clone();
    let (mut rt, runs) = window_replies(move |op, params| {
        let mut stored = shared.borrow_mut();
        let mut body: Value = serde_json::from_slice(&source::recorded_call(op, params)?).unwrap();
        let result = &mut body["result"];
        let version = format!("version-{}", stored.version);
        match op {
            Op::McMemoriesGet if params["id"] == 2 => {
                let memory = result["memory"].as_object_mut().unwrap();
                memory.extend(stored.set.clone());
            }
            Op::OccipitalCommandsPreview => result["version"] = version.into(),
            Op::OccipitalCommandsRun if params["preview_version"] != version => {
                *result = serde_json::from_str(STALE).unwrap();
            }
            Op::OccipitalCommandsRun => {
                stored.change(json!({"content": params["args"]["content"]}));
            }
            _ => {}
        }
        Some(serde_json::to_vec(&body).unwrap())
    });
    project(&mut rt);
    rt.update(|s, _| {
        let held = &*s.data.magic_context;
        s.windows.first_mut().magic.open(2, held);
        s.wake_for_poll();
    });
    until(&mut rt, |rt| {
        view(&rt.state).draft.is_some() && rect_of(rt, SAYS).is_some()
    });
    rt.update(|_, tx| tx.focus(SAYS, false));
    rt.frame(1. / 60.);
    assert_eq!(focus(&rt).as_deref(), Some(SAYS));
    (rt, runs, stored)
}

/// Somebody else changes the memory, and Magic Context tells of it.
fn elsewhere(rt: &mut Runtime<App>, stored: &Shared, set: Value) {
    stored.borrow_mut().change(set);
    rt.update(|s, _| source::memories_changed(s, "pj-atlas"));
}

fn typed(rt: &mut Runtime<App>, words: &str) {
    key(rt, Key::Text(words.into()));
}

fn text(rt: &Runtime<App>) -> &TextEdit {
    &view(&rt.state).draft.as_ref().unwrap().says
}

fn stands(rt: &Runtime<App>) -> bool {
    rect_of(rt, BLOCK).is_some()
}

fn says(rt: &Runtime<App>, words: &str) -> bool {
    let drawn = rt.elements();
    let mut drawn = drawn.iter().filter(|e| !e.exiting);
    drawn.any(|e| e.text.as_deref() == Some(words))
}

fn unfinished(rt: &Runtime<App>) -> bool {
    crate::unfinished::list(&rt.state).contains(&Unfinished::Form)
}

fn press(rt: &mut Runtime<App>, wanted: &str) {
    until(rt, |rt| {
        rect_of(rt, wanted).is_some() && drawn(rt, wanted).focusable
    });
    let at = rect_of(rt, wanted).unwrap();
    click(rt, at);
    rt.frame(1. / 60.);
}

#[test]
fn a_newer_text_comes_under_the_field_and_moves_nothing_of_the_persons() {
    let (mut rt, runs, stored) = opened();
    typed(&mut rt, " Always.");
    for _ in 0..3 {
        key(&mut rt, Key::Left);
    }
    let (own, caret) = (text(&rt).text.clone(), text(&rt).range());
    let field = rect_of(&rt, SAYS).unwrap();
    assert!(own.contains("Always.") && !stands(&rt));

    elsewhere(&mut rt, &stored, json!({"content": NEWER}));
    until(&mut rt, stands);
    assert!(says(&rt, NOW_SAYS) && says(&rt, NEWER));
    assert_eq!(focus(&rt).as_deref(), Some(SAYS));
    assert_eq!((&text(&rt).text, text(&rt).range()), (&own, caret));
    assert_eq!(rect_of(&rt, SAYS).unwrap(), field);
    // The next letter goes where the caret stood.
    typed(&mut rt, "x");
    let mut longer = own.clone();
    longer.insert(caret.0, 'x');
    assert_eq!(text(&rt).text, longer);

    // Tab goes on from the field to the block's button and past it.
    until(&mut rt, |rt| drawn(rt, SAVE).focusable);
    for wanted in [USE, "mc-edit-category", "mc-importance", SAVE] {
        key(&mut rt, Key::Tab);
        assert_eq!(focus(&rt).as_deref(), Some(wanted));
    }
    let tops = [SAYS, BLOCK, USE, "mc-edit-category", SAVE].map(|key| {
        let [_, top, ..] = rect_of(&rt, key).unwrap();
        top
    });
    assert!(tops.is_sorted(), "{tops:?}");
    assert!(runs.borrow().is_empty());
}

#[test]
fn a_line_says_which_of_the_other_fields_changed_too() {
    let (mut rt, _runs, stored) = opened();
    typed(&mut rt, " Always.");
    rt.update(|_, tx| tx.focus("mc-importance", false));
    rt.frame(1. / 60.);
    let line = "Category: Constraints · Importance: 80";
    let set = json!({"content": NEWER, "category": "swe:constraints", "importance": 80});
    elsewhere(&mut rt, &stored, set);
    until(&mut rt, |rt| stands(rt) && says(rt, line));
    // Those two fields the person had left alone, so they follow.
    let draft = view(&rt.state).draft.as_ref().unwrap();
    assert_eq!(draft.importance.text, "80");
    assert!(draft.category.is_none());
    assert_eq!(focus(&rt).as_deref(), Some("mc-importance"));
}

/// The box is eight lines high at most, and its button's arrows scroll it.
#[test]
fn a_long_newer_text_scrolls_in_its_own_box() {
    let (mut rt, _runs, stored) = opened();
    typed(&mut rt, " Always.");
    let long = vec![NEWER; 40].join("\n");
    elsewhere(&mut rt, &stored, json!({"content": long}));
    until(&mut rt, stands);
    let [_, top, _, height] = rect_of(&rt, BLOCK).unwrap();
    assert_eq!(height, LINES as f32 * 18.);
    let words_top = |rt: &Runtime<App>| {
        let drawn = rt.elements();
        let words = drawn.iter().find(|e| e.text.as_deref() == Some(&*long));
        words.expect("the whole text").rect[1]
    };
    assert_eq!(words_top(&rt), top);
    key(&mut rt, Key::Tab);
    key(&mut rt, Key::Down);
    settle(&mut rt, 3);
    assert_eq!(words_top(&rt), top - 18.);
    assert_eq!(focus(&rt).as_deref(), Some(USE));
}

/// A text the person left alone takes the newer one, and so does one they
/// typed back to what it was, once the keyboard is out of it.
#[test]
fn an_untouched_text_takes_the_newer_one_without_a_block() {
    let (mut rt, runs, stored) = opened();
    let first = text(&rt).text.clone();
    elsewhere(&mut rt, &stored, json!({"content": NEWER}));
    until(&mut rt, |rt| text(rt).text == NEWER);
    assert!(!stands(&rt) && !unfinished(&rt));
    assert_eq!(focus(&rt).as_deref(), Some(SAYS));

    typed(&mut rt, "x");
    assert_eq!(text(&rt).text, format!("{NEWER}x"));
    elsewhere(&mut rt, &stored, json!({"content": first}));
    until(&mut rt, stands);
    key(&mut rt, Key::Backspace);
    settle(&mut rt, 3);
    assert_eq!(text(&rt).text, NEWER, "not under the person's hands");
    assert!(!stands(&rt) && !unfinished(&rt));
    key(&mut rt, Key::Tab);
    until(&mut rt, |rt| text(rt).text == first);
    assert!(!stands(&rt) && !unfinished(&rt));
    assert!(runs.borrow().is_empty());
}

#[test]
fn use_this_text_takes_the_newer_text_and_one_undo_brings_the_own_words_back() {
    let (mut rt, runs, stored) = opened();
    typed(&mut rt, " Always.");
    let own = text(&rt).text.clone();
    elsewhere(&mut rt, &stored, json!({"content": NEWER}));
    until(&mut rt, stands);
    key(&mut rt, Key::Tab);
    assert_eq!(focus(&rt).as_deref(), Some(USE));
    key(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert_eq!(text(&rt).text, NEWER);
    assert!(!stands(&rt) && !unfinished(&rt));
    assert_eq!(focus(&rt).as_deref(), Some(SAYS));

    key(&mut rt, Key::Command('z'));
    settle(&mut rt, 3);
    assert_eq!(text(&rt).text, own);
    assert!(
        stands(&rt) && unfinished(&rt),
        "both stand side by side again"
    );

    // Words typed on after the newer text began from it, so it needn't
    // stand beside them.
    press(&mut rt, USE);
    typed(&mut rt, " And by day.");
    settle(&mut rt, 3);
    assert_eq!(text(&rt).text, format!("{NEWER} And by day."));
    assert!(!stands(&rt) && unfinished(&rt));
    assert!(runs.borrow().is_empty());
}

/// Escape takes the person's change back, to what the memory says now.
#[test]
fn escape_leaves_the_newer_text_in_the_field_and_the_keyboard_with_it() {
    let (mut rt, _runs, stored) = opened();
    typed(&mut rt, " Always.");
    elsewhere(&mut rt, &stored, json!({"content": NEWER}));
    until(&mut rt, stands);
    key(&mut rt, Key::Escape);
    settle(&mut rt, 3);
    assert_eq!(text(&rt).text, NEWER);
    assert!(!stands(&rt) && !unfinished(&rt));
    assert_eq!(focus(&rt).as_deref(), Some(SAYS));
}

/// Magic Context told nothing of the change, so the first Save is refused.
/// The memory is read again for it, and the second Save, made with the
/// newer text in sight, replaces that.
#[test]
fn a_refused_save_shows_the_newer_text_and_the_second_goes_through() {
    let (mut rt, runs, stored) = opened();
    typed(&mut rt, " Always.");
    let own = text(&rt).text.clone();
    until(&mut rt, |rt| drawn(rt, SAVE).focusable);
    stored.borrow_mut().change(json!({"content": NEWER}));
    press(&mut rt, SAVE);
    until(&mut rt, |rt| stands(rt) && says(rt, PRESS_SAVE_AGAIN));
    assert!(says(&rt, NEWER));
    assert_eq!(text(&rt).text, own);
    settle(&mut rt, 5);
    assert_eq!(runs.borrow().len(), 1, "nothing goes out by itself");

    press(&mut rt, SAVE);
    until(&mut rt, |rt| !stands(rt) && !unfinished(rt));
    assert!(!says(&rt, PRESS_SAVE_AGAIN));
    assert_eq!(stored.borrow().set["content"], own);
    let runs = runs.borrow();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0]["preview_version"], "version-0");
    assert_eq!(runs[1]["preview_version"], "version-1");
    assert_eq!(runs[1]["args"]["content"], own);
}

/// The person's own save is no change of somebody else's, also when they
/// typed on before it was read back.
#[test]
fn the_persons_own_save_never_stands_beside_what_they_type_next() {
    let (mut rt, runs, _stored) = opened();
    typed(&mut rt, " Always.");
    rt.update(|s, _| source::hold_answers(s, |op, _| op == Op::McMemoriesGet));
    press(&mut rt, SAVE);
    until(&mut rt, |_| runs.borrow().len() == 1);
    rt.update(|_, tx| tx.focus(SAYS, false));
    rt.frame(1. / 60.);
    typed(&mut rt, " Twice.");
    let own = text(&rt).text.clone();
    rt.update(|s, _| source::release_held(s));
    until(&mut rt, |rt| {
        let detail = rt.state.magic_context(crate::state::FIRST).detail();
        detail.unwrap().memory.content.ends_with("Always.")
    });
    settle(&mut rt, 3);
    assert!(own.ends_with(" Always. Twice."));
    assert_eq!(text(&rt).text, own);
    assert!(!stands(&rt) && unfinished(&rt));
}
