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

/// A short memory leaves most of its box empty. A press there puts the
/// keyboard into the words, as one on them does.
#[test]
fn a_press_below_a_memorys_words_writes_in_them() {
    let (mut rt, _) = window();
    project(&mut rt);
    open(&mut rt, 2);
    let saved = fields(&rt)[0].clone();
    let words = rect_of(&rt, "mc-says").unwrap();
    let below = [words[0], words[1] + words[3] + 20., words[2], 10.];
    let next = rect_of(&rt, "mc-importance").unwrap();
    assert!(below[1] + below[3] < next[1], "{below:?} is in the box");
    click(&mut rt, below);
    rt.frame(1. / 60.);
    key(&mut rt, Key::Text("!".into()));
    rt.frame(1. / 60.);
    let now = fields(&rt)[0].clone();
    assert_eq!((now.len(), now.contains('!')), (saved.len() + 1, true));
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

/// Occipital's answer when a command left and nothing came back.
const LOST: &[u8] = br#"{"code":"command_outcome_unknown","message":"no answer"}"#;

fn says(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// A window whose first run of a command gets a lost answer.
fn one_lost_answer() -> (Runtime<App>, Runs) {
    let first = std::cell::Cell::new(true);
    let (mut rt, runs) = window_replies(move |op, params| {
        if op == Op::OccipitalCommandsRun && first.replace(false) {
            Some(LOST.to_vec())
        } else {
            source::recorded_call(op, params)
        }
    });
    project(&mut rt);
    (rt, runs)
}

/// The answer to an Archive was lost. Its button sends the same request once
/// more; another memory's Archive waits, says for what, and leads there.
#[test]
fn a_lost_change_goes_out_again_from_its_memory_and_the_others_lead_to_it() {
    use alfonso_core::magic_context::dispatch::{OTHER_MEMORY_WAITS, SHOW_IT, TRY_AGAIN};
    const ARCHIVE: &str = "mc-detail-Archive";
    const SHOW: &str = "mc-show-open-action";

    let (mut rt, runs) = one_lost_answer();
    open(&mut rt, 2);
    press(&mut rt, ARCHIVE);
    until(&mut rt, |rt| says(rt, TRY_AGAIN));
    assert!(rect_of(&rt, SHOW).is_none());

    open(&mut rt, 3);
    until(&mut rt, |rt| {
        says(rt, OTHER_MEMORY_WAITS) && says(rt, SHOW_IT)
    });
    assert!(!says(&rt, TRY_AGAIN));
    assert!(!drawn(&rt, ARCHIVE).focusable, "Archive waits");
    assert_eq!(runs.borrow().len(), 1, "nothing goes out by itself");

    press(&mut rt, SHOW);
    until(&mut rt, |rt| {
        view(&rt.state).open_id() == Some(2) && says(rt, TRY_AGAIN)
    });
    press(&mut rt, ARCHIVE);
    until(&mut rt, |rt| !says(rt, TRY_AGAIN));
    let runs = runs.borrow();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0], runs[1], "the very same request");
}

/// Save was lost and the person typed on. Try again brings what was sent,
/// the field keeps the newer words, and Save is there for them.
#[test]
fn a_lost_save_keeps_the_words_typed_since() {
    use alfonso_core::magic_context::dispatch::TRY_AGAIN;

    let (mut rt, runs) = one_lost_answer();
    open(&mut rt, 2);
    change(&mut rt, WORDS, "85");
    press(&mut rt, SAVE);
    until(&mut rt, |rt| says(rt, TRY_AGAIN));
    let newer = format!("{WORDS} Twice.");
    change(&mut rt, &newer, "85");
    until(&mut rt, |rt| says(rt, TRY_AGAIN));
    press(&mut rt, SAVE);
    until(&mut rt, |rt| !says(rt, TRY_AGAIN));
    assert_eq!(fields(&rt)[0], newer);
    assert!(unfinished(&rt));
    press(&mut rt, SAVE);
    until(&mut rt, |_| runs.borrow().len() == 3);
    let runs = runs.borrow();
    assert_eq!(runs[0], runs[1]);
    assert_eq!(runs[2]["args"]["content"], newer);
    assert_ne!(runs[2]["request_id"], runs[0]["request_id"]);
}

/// The archive of the picked memories was lost and other memories are
/// picked: the bar says what waits, and leads back to those.
#[test]
fn a_lost_archive_of_several_leads_back_to_its_picks() {
    use alfonso_core::magic_context::dispatch::{EARLIER_CHANGE_WAITS, TRY_AGAIN};

    let (mut rt, runs) = one_lost_answer();
    let pick = |rt: &mut Runtime<App>, ids: &[u64]| {
        let ids = ids.to_vec();
        rt.update(move |s, tx| {
            s.change_magic(tx.window_key(), |view, pages| {
                view.memories.clear_pick(pages);
                for id in ids {
                    view.memories.toggle_pick(id, pages);
                }
            });
            s.wake_for_poll();
        });
    };
    pick(&mut rt, &[2, 6]);
    press(&mut rt, "mc-bulk-Archive");
    until(&mut rt, |rt| says(rt, TRY_AGAIN));
    pick(&mut rt, &[3]);
    until(&mut rt, |rt| says(rt, EARLIER_CHANGE_WAITS));
    press(&mut rt, "mc-show-open-picks");
    until(&mut rt, |rt| says(rt, TRY_AGAIN));
    assert_eq!(view(&rt.state).memories.picked(), [2, 6]);
    press(&mut rt, "mc-bulk-Archive");
    until(&mut rt, |_| runs.borrow().len() == 2);
    assert_eq!(runs.borrow()[0], runs.borrow()[1]);
}

/// Magic Context leaves out blanks at either end of what it is sent, and
/// keeps a memory about safety at 80 or more: neither leaves a saved memory
/// "not saved".
#[test]
fn a_save_that_magic_context_changed_a_little_is_a_save() {
    let (mut rt, _runs) = window();
    project(&mut rt);
    open(&mut rt, 2);
    let mut detail = rt.state.data.magic_context.details[&2].clone();
    let before = detail.memory.importance.unwrap().to_string();
    change(&mut rt, &format!("{WORDS} \n\n"), &before);
    {
        let sent = view(&rt.state).draft.as_ref().unwrap().edit().unwrap();
        assert_eq!(sent.words, Some(WORDS), "the blanks aren't sent");
    }
    detail.memory.content = WORDS.into();
    let read = detail.clone();
    rt.update(move |s, _| view_mut(s).accept_detail(&read));
    assert!(!unfinished(&rt), "only blanks differ");

    // The person types 55, a save brings it, and the memory says 80.
    change(&mut rt, WORDS, "55");
    assert!(unfinished(&rt));
    detail.memory.importance = Some(80);
    let read = detail.clone();
    rt.update(move |s, _| {
        view_mut(s).saved(2, Some(55));
        assert!(view(s).awaits_reading());
        view_mut(s).accept_detail(&read);
    });
    assert_eq!(fields(&rt)[1], "80");
    assert!(!unfinished(&rt) && !view(&rt.state).awaits_reading());
    // One typed after the save is the person's own.
    change(&mut rt, WORDS, "60");
    detail.memory.importance = Some(85);
    rt.update(move |s, _| {
        view_mut(s).saved(2, Some(55));
        view_mut(s).accept_detail(&detail);
    });
    assert_eq!(fields(&rt)[1], "60");
    assert!(unfinished(&rt));
}

/// The first noticed memory on a new computer comes with no category, and
/// none is in use yet: its button opens every one the command takes.
#[test]
fn a_noticed_memory_can_be_kept_while_no_category_is_in_use() {
    let (mut rt, runs) = window_replies(|op, params| {
        let mut body = source::recorded_call(op, params)?;
        if op == Op::McMemoriesStats && params["level"] == "global" {
            let mut stats: Value = serde_json::from_slice(&body).unwrap();
            stats["result"]["by_category"] = serde_json::json!({});
            stats["result"]["total"] = 0.into();
            body = serde_json::to_vec(&stats).unwrap();
        }
        Some(body)
    });
    press(&mut rt, "mc-keep-in-3");
    until(&mut rt, |rt| {
        rt.state.windows.first().menu.is_some() && says(rt, "Working style")
    });
    for label in ["Communication", "Identity", "Dev environment"] {
        assert!(says(&rt, label), "{label}");
    }
    assert!(!says(&rt, "Keep current"));
    let at = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some("Working style"))
        .unwrap()
        .rect;
    click(&mut rt, at);
    until(&mut rt, |rt| {
        view(&rt.state).keep_in.get(&3).map(String::as_str) == Some("base:working-style")
    });
    // Opened again, the menu starts on what was picked.
    press(&mut rt, "mc-keep-in-3");
    until(&mut rt, |rt| {
        let drawn = rt.elements();
        let mut focused = drawn.iter().filter(|e| e.focused && !e.exiting);
        focused.any(|e| e.label.as_deref() == Some("Working style"))
    });
    assert!(runs.borrow().is_empty());
}

/// Every kind's memories the list holds.
fn held(rt: &Runtime<App>, kind: &str) -> usize {
    let page = rt.state.magic_context(FIRST).page(Some(kind));
    page.and_then(|page| page.rows()).map_or(0, <[_]>::len)
}

pub(super) const KIND: &str = "swe:architecture";

/// The recorded project with `total` memories in [`KIND`], read as many at a
/// time as the read asks for, or 200.
pub(super) fn long_list(op: Op, params: &Value, total: u64) -> Option<Vec<u8>> {
    let mut body: Value = serde_json::from_slice(&source::recorded_call(op, params)?).unwrap();
    let result = &mut body["result"];
    match op {
        Op::McMemoriesStats if params["owner"] == "pj-atlas" => {
            result["by_category"][KIND]["active"] = total.into();
        }
        Op::McMemoriesPage if params["category"] == KIND => {
            let from: u64 = params["cursor"]
                .as_str()
                .map_or(0, |cursor| cursor.parse().unwrap());
            let to = from + params["limit"].as_u64().unwrap_or(200);
            let row = result["memories"][0].clone();
            let rows = (from..to.min(total)).map(|at| {
                let mut row = row.clone();
                if at > 0 {
                    row["id"] = (1_000 + at).into();
                }
                row
            });
            result["memories"] = rows.collect();
            if to < total {
                result["next"] = to.to_string().into();
            }
        }
        _ => {}
    }
    Some(serde_json::to_vec(&body).unwrap())
}

/// Saving a memory reads its list again. A list read far down stays as long
/// as it was throughout, and Archive stays with what is picked down there.
#[test]
fn a_list_read_again_never_gets_shorter() {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let log = asked.clone();
    let (mut rt, _runs) = window_replies(move |op, params| {
        if op == Op::McMemoriesPage && params["category"] == KIND {
            log.borrow_mut().push(params["cursor"].clone());
        }
        long_list(op, params, 450)
    });
    project(&mut rt);
    while held(&rt, KIND) < 450 {
        rt.update(|s, _| {
            view_mut(s).memory_sight = 0..1_000;
            s.wake_for_poll();
        });
        rt.frame(1. / 60.);
    }
    rt.update(|s, tx| {
        s.change_magic(tx.window_key(), |view, pages| {
            view.memories.toggle_pick(1_440, pages);
        });
        s.wake_for_poll();
    });
    until(&mut rt, |rt| rect_of(rt, "mc-bulk-Archive").is_some());
    let before = asked.borrow().len();
    assert_eq!(before, 3, "one read a page");
    open(&mut rt, 2);
    change(&mut rt, WORDS, "85");
    press(&mut rt, SAVE);
    until(&mut rt, |rt| {
        assert_eq!(held(rt, KIND), 450);
        assert!(rect_of(rt, "mc-bulk-Archive").is_some());
        asked.borrow().len() >= before + 3
    });
    let again: Vec<_> = asked.borrow()[before..before + 3].to_vec();
    assert_eq!(again, [Value::Null, "200".into(), "400".into()]);
    crate::screen_tests::settle(&mut rt, 5);
    assert_eq!(held(&rt, KIND), 450);
}

/// A search asks once, after the person paused; a kind shows with what was
/// found in it; and one that finds nothing says so.
#[test]
fn a_search_waits_for_a_pause_and_counts_only_what_it_found() {
    use crate::state::magic_context::Line;
    use alfonso_core::magic_context::memories::{KindCount, NO_HITS};

    let asked = Rc::new(RefCell::new(Vec::new()));
    let log = asked.clone();
    let (mut rt, _runs) = window_replies(move |op, params| {
        let body = source::recorded_call(op, params)?;
        let Some(text) = params["text"].as_str().filter(|_| op == Op::McMemoriesPage) else {
            return Some(body);
        };
        log.borrow_mut().push(text.to_owned());
        if params["category"] == KIND && text == "head" {
            return Some(body);
        }
        let mut body: Value = serde_json::from_slice(&body).unwrap();
        body["result"]["memories"] = serde_json::json!([]);
        Some(serde_json::to_vec(&body).unwrap())
    });
    project(&mut rt);
    let kinds = |rt: &Runtime<App>| -> Vec<(String, KindCount)> {
        let lines = rt.state.magic_context(FIRST).lines();
        let kinds = lines.into_iter().filter_map(|line| match line {
            Line::Category(kind, count) => Some((kind, count)),
            _ => None,
        });
        kinds.collect()
    };
    let all = kinds(&rt).len();
    assert!(all > 1);
    let kind = |rt: &mut Runtime<App>, words: &str| {
        let words = TextEdit::new(words);
        rt.update(move |s, _| {
            view_mut(s).search = words;
            s.wake_for_poll();
        });
        rt.frame(1. / 60.);
    };
    for words in ["h", "he", "hea", "head"] {
        kind(&mut rt, words);
        assert!(asked.borrow().is_empty(), "nothing goes while typing");
    }
    until(&mut rt, |rt| {
        asked.borrow().len() == all && view(&rt.state).memories.key().text == "head"
    });
    assert!(asked.borrow().iter().all(|text| text == "head"));
    let found = KindCount::Hits {
        read: 1,
        more: false,
    };
    assert_eq!(kinds(&rt), [(KIND.to_owned(), found)]);
    assert!(!says(&rt, NO_HITS));
    kind(&mut rt, "nowhere");
    until(&mut rt, |rt| says(rt, NO_HITS));
    assert!(kinds(&rt).is_empty());
}
