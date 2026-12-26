//! The list of a Fonso's Memories pane while it is read again and searched,
//! and what a list says of a kind whose memories are still on their way.

use alfonso_core::magic_context::memories::{KindCount, NO_HITS};
use rune::TextEdit;

use super::edits::{KIND, long_list};
use super::*;
use crate::state::magic_context::PaneLine;

const PANE: u64 = 3;
const PROJECT: &str = "pj-atlas";
const CARD: &str = "mc-pane-3-memory-2";

/// How many of [`KIND`]'s memories the pane holds.
fn held(rt: &Runtime<App>) -> usize {
    let lists = rt.state.data.magic_context.pane_memories.values();
    let lists = lists.filter_map(|kinds| kinds.get(KIND));
    lists.map(|list| list.rows().len()).max().unwrap_or(0)
}

/// The kinds the pane lists, each with the number in its heading.
fn kinds(rt: &Runtime<App>) -> Vec<(String, KindCount)> {
    let filter = view(&rt.state).pane_filters.values().next().unwrap();
    let lines = rt.state.data.magic_context.pane_lines(filter);
    let kinds = lines.into_iter().filter_map(|line| match line {
        PaneLine::Category(kind, count, _) => Some((kind, count)),
        _ => None,
    });
    kinds.collect()
}

fn says(rt: &Runtime<App>, words: &str) -> bool {
    words_in(rt, PANE).iter().any(|said| said == words)
}

/// A Fonso at work changes a memory while somebody reads far down in its
/// pane: the list keeps its length until as many are read again.
#[test]
fn a_panes_list_read_again_never_gets_shorter() {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let log = asked.clone();
    let mut rt = group_panes(move |op, params| {
        if op == Op::McMemoriesPage && params["category"] == KIND {
            log.borrow_mut().push(params["cursor"].clone());
        }
        long_list(op, params, 30)
    });
    until(&mut rt, |rt| held(rt) == 12);
    for _ in 0..200 {
        if held(&rt) == 30 {
            break;
        }
        rt.update(|s, _| {
            for filter in view_mut(s).pane_filters.values_mut() {
                filter.sight = 0..1_000;
            }
            s.wake_for_poll();
        });
        rt.frame(1. / 60.);
    }
    assert_eq!(held(&rt), 30);
    let before = asked.borrow().len();
    rt.update(|s, _| source::memories_changed(s, PROJECT));
    until(&mut rt, |rt| {
        assert_eq!(held(rt), 30);
        asked.borrow().len() >= before + 3
    });
    let again: Vec<_> = asked.borrow()[before..before + 3].to_vec();
    assert_eq!(again, [Value::Null, "12".into(), "24".into()]);
    crate::screen_tests::settle(&mut rt, 5);
    assert_eq!(held(&rt), 30);
}

/// The pane's search asks once, after a pause, shows only the kinds with a
/// hit and how many, and says so when there is none.
#[test]
fn a_panes_search_waits_for_a_pause_and_counts_only_what_it_found() {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let log = asked.clone();
    let mut rt = group_panes(move |op, params| {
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
    until(&mut rt, |rt| rect_of(rt, CARD).is_some());
    let all = kinds(&rt).len();
    assert!(all > 1);
    let search = |rt: &mut Runtime<App>, words: &str| {
        let words = TextEdit::new(words);
        rt.update(move |s, _| {
            for filter in view_mut(s).pane_filters.values_mut() {
                filter.search = words.clone();
            }
            s.wake_for_poll();
        });
        rt.frame(1. / 60.);
    };
    for words in ["h", "he", "hea", "head"] {
        search(&mut rt, words);
        assert!(asked.borrow().is_empty(), "nothing goes while typing");
    }
    until(&mut rt, |rt| {
        asked.borrow().len() == all && !kinds(rt).is_empty()
    });
    assert!(asked.borrow().iter().all(|text| text == "head"));
    let found = KindCount::Hits {
        read: 1,
        more: false,
    };
    assert_eq!(kinds(&rt), [(KIND.to_owned(), found)]);
    assert!(!says(&rt, NO_HITS));
    search(&mut rt, "nowhere");
    until(&mut rt, |rt| says(rt, NO_HITS));
    assert!(kinds(&rt).is_empty());
}

/// While a kind's first page is on its way, the line under its heading says
/// so, in the place as in a pane; the other kinds show theirs meanwhile.
#[test]
fn a_kind_on_its_way_says_reading_under_its_heading() {
    let hold = |rt: &mut Runtime<App>| {
        rt.update(|s, _| {
            source::hold_answers(s, |op, params| {
                op == Op::McMemoriesPage && params["category"] == KIND
            });
        });
    };
    let reading = |rt: &Runtime<App>| {
        let drawn = rt.elements();
        let mut drawn = drawn.iter().filter(|e| !e.exiting);
        drawn.any(|e| e.text.as_deref() == Some("Reading…"))
    };
    let (mut rt, _runs) = window();
    hold(&mut rt);
    rt.update(|s, tx| {
        s.change_magic(tx.window_key(), |view, pages| {
            view.select(Destination::Project(PROJECT.into()), pages)
        });
        s.wake_for_poll();
    });
    until(&mut rt, |rt| {
        rect_of(rt, "mc-category-swe:architecture").is_some()
            && rect_of(rt, "mc-memory-6").is_some()
            && reading(rt)
    });
    assert!(rect_of(&rt, "mc-memory-2").is_none());
    rt.update(|s, _| source::release_held(s));
    until(&mut rt, |rt| {
        rect_of(rt, "mc-memory-2").is_some() && !reading(rt)
    });

    let mut rt = group_panes(source::recorded_call);
    hold(&mut rt);
    until(&mut rt, |rt| {
        rect_of(rt, "mc-pane-3-cat-swe:architecture").is_some() && says(rt, "Reading…")
    });
    assert!(rect_of(&rt, CARD).is_none());
    rt.update(|s, _| source::release_held(s));
    until(&mut rt, |rt| {
        rect_of(rt, CARD).is_some() && !says(rt, "Reading…")
    });
}
