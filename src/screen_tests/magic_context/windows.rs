//! Two windows on the Magic Context page. Each shows its own project, tab,
//! search and picks; what the module said is read once and kept for both,
//! and what a write did shows in every window that lists its memories.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use alfonso_core::{
    gate::Gate,
    magic_context::{
        memories::PageKey,
        place::{Destination, TITLE, Tab},
    },
    wire::Op,
};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime, TextEdit, Tx};
use serde_json::Value;

use crate::{
    screen_tests::window_draws::{in_window, two_windows},
    source::magic_context as source,
    state::{App, magic_context::Slot},
};

/// The main window. A headless run has no window key, so a handler there
/// names its window `None`.
const A: Option<&str> = None;

/// The project the recorded samples are about.
const ATLAS: &str = "pj-atlas";

/// Every Magic Context call sent, by operation and parameters.
type Sent = Rc<RefCell<Vec<(Op, Value)>>>;

/// Two windows on the Magic Context page, their Magic Context calls
/// answered from the recorded samples and kept. Returns the second
/// window's key.
fn two_on_the_page() -> (Runtime<App>, String, Sent) {
    let (mut rt, b) = two_windows();
    let sent = Sent::default();
    let out = sent.clone();
    rt.update(move |s, _| {
        source::record_window(
            s,
            Box::new(move |op, params| {
                out.borrow_mut().push((op, params.clone()));
                source::recorded_call(op, &params)
            }),
        );
    });
    rt.update(|s, tx| s.open_view_keyed(TITLE, tx));
    in_window(&mut rt, &b, |s, tx| s.open_view_keyed(TITLE, tx));
    (rt, b, sent)
}

/// Runs `act` as a handler of the window `which`.
fn act_in(rt: &mut Runtime<App>, which: Option<&str>, act: impl FnOnce(&mut App, &mut Tx)) {
    match which {
        None => rt.update(act),
        Some(key) => in_window(rt, key, act),
    }
}

/// Shows the sample project in the window `which`, as picking it in the
/// page's left list does.
fn show_project(rt: &mut Runtime<App>, which: Option<&str>) {
    act_in(rt, which, |s, tx| {
        s.change_magic(tx.window_key(), |view, pages| {
            view.select(Destination::Project(ATLAS.into()), pages)
        });
        s.wake_for_poll();
    });
}

/// Types `words` into the memory search of the window `which`.
fn search(rt: &mut Runtime<App>, which: Option<&str>, words: &str) {
    let words = words.to_owned();
    act_in(rt, which, move |s, tx| {
        s.windows.get_mut(tx.window_key()).magic.search = TextEdit::new(&words);
        s.wake_for_poll();
    });
}

/// Sends `key` to the window `which`, as the person pressing it there.
fn press_key(rt: &mut Runtime<App>, which: Option<&str>, key: Key) {
    let event = KeyEvent {
        key,
        mods: Mods::default(),
    };
    match which {
        None => {
            rt.key(event);
            rt.frame(0.);
        }
        Some(window) => {
            rt.with_window(window, |runtime| {
                runtime.key(event);
                runtime.frame(0.);
            })
            .unwrap_or_else(|| panic!("no window {window:?} is open"));
        }
    }
}

/// Moves the keyboard to `control` in the window `which` and presses `key`.
fn press_on(rt: &mut Runtime<App>, which: Option<&str>, control: &str, key: Key) {
    let control = control.to_owned();
    act_in(rt, which, move |_, tx| tx.focus(control, true));
    match which {
        None => crate::screen_tests::settle(rt, 2),
        Some(window) => {
            rt.with_window(window, |runtime| crate::screen_tests::settle(runtime, 2));
        }
    }
    press_key(rt, which, key);
}

/// What the window `which` draws once it has settled.
fn drawn(rt: &mut Runtime<App>, which: Option<&str>) -> Vec<ElementInfo> {
    match which {
        None => {
            crate::screen_tests::settle(rt, 3);
            rt.elements()
        }
        Some(key) => rt
            .with_window(key, |runtime| {
                crate::screen_tests::settle(runtime, 3);
                runtime.elements()
            })
            .unwrap_or_else(|| panic!("no window {key:?} is open")),
    }
}

/// Draws the two windows in turn until what each draws satisfies `ready`,
/// for three seconds at most, and returns what A and then B drew.
fn until_drawn(
    rt: &mut Runtime<App>,
    b: &str,
    what: &str,
    ready: impl Fn(&App, &[ElementInfo], &[ElementInfo]) -> bool,
) -> (Vec<ElementInfo>, Vec<ElementInfo>) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let in_a = drawn(rt, A);
        let in_b = drawn(rt, Some(b));
        if ready(&rt.state, &in_a, &in_b) {
            return (in_a, in_b);
        }
        assert!(
            Instant::now() < deadline,
            "{what}: A draws {:?}, B draws {:?}",
            mc_keys(&in_a),
            mc_keys(&in_b)
        );
    }
}

fn mc_keys(drawn: &[ElementInfo]) -> Vec<&str> {
    drawn
        .iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| element.key.as_deref())
        .filter(|key| key.starts_with("mc-") && !key.starts_with("mc-project"))
        .collect()
}

fn has_key(drawn: &[ElementInfo], key: &str) -> bool {
    drawn
        .iter()
        .any(|element| !element.exiting && element.key.as_deref() == Some(key))
}

fn has_text_starting(drawn: &[ElementInfo], start: &str) -> bool {
    drawn.iter().any(|element| {
        !element.exiting
            && element
                .text
                .as_deref()
                .is_some_and(|text| text.starts_with(start))
    })
}

/// What the window `which` shows of Magic Context, as its own view keeps
/// it: its project, tab, query, picks, search words and the rows in sight.
fn view_state(
    s: &App,
    which: Option<&str>,
) -> (
    Destination,
    Tab,
    PageKey,
    Vec<u64>,
    String,
    std::ops::Range<usize>,
) {
    let view = &s.windows.get(which).magic;
    (
        view.destination.clone(),
        view.tab,
        view.memories.key().clone(),
        view.memories.picked().to_vec(),
        view.search.text.clone(),
        view.memory_sight.clone(),
    )
}

/// The sample project's memory pages sent with no search words, each by its
/// category.
fn plain_pages(sent: &Sent) -> Vec<String> {
    sent.borrow()
        .iter()
        .filter(|(op, params)| {
            *op == Op::McMemoriesPage
                && params["owner"] == ATLAS
                && params["text"].as_str().unwrap_or_default().is_empty()
        })
        .map(|(_, params)| params["category"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn two_windows_on_magic_context_each_draw_their_own_tab_and_search() {
    let (mut rt, b, _) = two_on_the_page();
    show_project(&mut rt, A);
    show_project(&mut rt, Some(&b));
    search(&mut rt, A, "threshold");
    act_in(&mut rt, Some(&b), |s, tx| {
        s.windows
            .get_mut(tx.window_key())
            .magic
            .select_tab(Tab::Dreamer);
        s.wake_for_poll();
    });
    let (in_a, in_b) = until_drawn(
        &mut rt,
        &b,
        "A should list its searched memories and B its Dreamer runs",
        |s, a, b| {
            // The words count once the person stopped typing for a moment.
            s.windows.get(A).magic.memories.key().text == "threshold"
                && has_key(a, "mc-memory-2")
                && has_key(b, "mc-run-2")
        },
    );
    assert!(
        !has_key(&in_a, "mc-run-2"),
        "A draws its own Memories tab, not B's Dreamer tab"
    );
    assert!(
        !has_key(&in_b, "mc-memory-2"),
        "B draws its own Dreamer tab, not A's memories"
    );
    let (a, b_view) = (view_state(&rt.state, A), view_state(&rt.state, Some(&b)));
    assert_eq!((a.1, a.2.text.as_str()), (Tab::Memories, "threshold"));
    assert_eq!((b_view.1, b_view.2.text.as_str()), (Tab::Dreamer, ""));

    // B goes back to its memories with a search of its own; A's view stays
    // exactly as it was.
    let before = view_state(&rt.state, A);
    act_in(&mut rt, Some(&b), |s, tx| {
        s.windows
            .get_mut(tx.window_key())
            .magic
            .select_tab(Tab::Memories);
    });
    search(&mut rt, Some(&b), "cues");
    until_drawn(
        &mut rt,
        &b,
        "B should list its own searched memories",
        |s, _, in_b| {
            has_key(in_b, "mc-memory-2")
                && s.windows.get(Some(b.as_str())).magic.memories.key().text == "cues"
        },
    );
    assert_eq!(view_state(&rt.state, A), before, "B's change left A's view");
}

#[test]
fn a_read_two_windows_share_serves_both_and_outlives_one_windows_change_of_search() {
    let (mut rt, b, sent) = two_on_the_page();
    show_project(&mut rt, A);
    show_project(&mut rt, Some(&b));
    until_drawn(
        &mut rt,
        &b,
        "both windows should list the project’s memories",
        |_, a, b| has_key(a, "mc-memory-2") && has_key(b, "mc-memory-2"),
    );
    let read = plain_pages(&sent);
    assert!(!read.is_empty(), "the project's pages were read");
    let mut once = read.clone();
    once.sort();
    once.dedup();
    assert_eq!(
        read.len(),
        once.len(),
        "each page both windows show was read once, not once per window: {read:?}"
    );

    // A searches. B still shows the query both read, so it keeps the rows
    // that one read brought, and nothing is read again for it.
    search(&mut rt, A, "threshold");
    let (_, in_b) = until_drawn(
        &mut rt,
        &b,
        "A should read its search while B keeps its rows",
        |_, a, _| {
            has_key(a, "mc-memory-2")
                && sent
                    .borrow()
                    .iter()
                    .any(|(op, params)| *op == Op::McMemoriesPage && params["text"] == "threshold")
        },
    );
    assert!(
        has_key(&in_b, "mc-memory-2"),
        "B keeps the rows of the query it still shows: {:?}",
        mc_keys(&in_b)
    );
    assert_eq!(
        plain_pages(&sent),
        read,
        "B's pages were not read again after A's search"
    );
}

#[test]
fn picking_in_one_window_leaves_the_other_windows_picks_alone() {
    let (mut rt, b, _) = two_on_the_page();
    show_project(&mut rt, A);
    show_project(&mut rt, Some(&b));
    until_drawn(
        &mut rt,
        &b,
        "both windows should list the project’s memories",
        |_, a, b| has_key(a, "mc-memory-2") && has_key(b, "mc-memory-2"),
    );
    let a_before = view_state(&rt.state, A);
    press_on(&mut rt, Some(&b), "mc-memory-2", Key::Text(" ".into()));
    let (in_a, _) = until_drawn(&mut rt, &b, "B should show its pick bar", |_, _, b| {
        has_key(b, "mc-selection")
    });
    assert_eq!(view_state(&rt.state, Some(&b)).3, [2], "B picked memory 2");
    assert!(!has_key(&in_a, "mc-selection"), "A shows no pick bar");
    assert_eq!(view_state(&rt.state, A), a_before, "B's pick left A's view");

    let b_before = view_state(&rt.state, Some(&b));
    press_on(&mut rt, A, "mc-memory-3", Key::Text(" ".into()));
    until_drawn(&mut rt, &b, "A should show its pick bar", |_, a, _| {
        has_key(a, "mc-selection")
    });
    assert_eq!(view_state(&rt.state, A).3, [3], "A picked memory 3");
    assert_eq!(
        view_state(&rt.state, Some(&b)),
        b_before,
        "A's pick left B's view"
    );
}

#[test]
fn a_bulk_run_from_one_window_shows_its_outcome_in_both_and_leaves_the_others_picks() {
    let (mut rt, b, sent) = two_on_the_page();
    show_project(&mut rt, A);
    show_project(&mut rt, Some(&b));
    rt.with_window(&b, |runtime| runtime.window_focus(true));
    act_in(&mut rt, Some(&b), |s, tx| {
        let now = crate::gate::now(s);
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(now);
    });
    until_drawn(
        &mut rt,
        &b,
        "both windows should list the project’s memories",
        |_, a, b| has_key(a, "mc-memory-2") && has_key(b, "mc-memory-2"),
    );
    press_on(&mut rt, Some(&b), "mc-memory-2", Key::Text(" ".into()));
    let (in_a, _) = until_drawn(
        &mut rt,
        &b,
        "B should offer Archive for its pick",
        |_, _, b| has_key(b, "mc-bulk-Archive"),
    );
    assert!(
        !has_key(&in_a, "mc-bulk-Archive"),
        "A, with no picks, offers no Archive"
    );
    assert!(
        !rt.state
            .windows
            .get(A)
            .magic
            .commands
            .contains_key(&Slot::Bulk),
        "A asked for no previews of B's pick"
    );
    let runs = |sent: &Sent| {
        sent.borrow()
            .iter()
            .filter(|(op, _)| *op == Op::OccipitalCommandsRun)
            .map(|(_, params)| params.clone())
            .collect::<Vec<_>>()
    };
    assert!(runs(&sent).is_empty());
    press_on(&mut rt, Some(&b), "mc-bulk-Archive", Key::Enter);
    let (in_a, in_b) = until_drawn(
        &mut rt,
        &b,
        "both windows should show what B's archive did",
        |_, a, b| {
            has_text_starting(a, "Memories archived") && has_text_starting(b, "Memories archived")
        },
    );
    let runs = runs(&sent);
    assert_eq!(runs.len(), 1, "B's press sent one run: {runs:?}");
    assert_eq!(runs[0]["id"], "project_memory_archive");
    assert_eq!(runs[0]["args"]["ids"], "2");
    // The list shows live memories only, so the archived one is not in it any
    // more. Left picked, it would go with B's next delete, unseen.
    assert!(!has_key(&in_b, "mc-selection"), "the archived is unpicked");
    assert!(view_state(&rt.state, Some(&b)).3.is_empty());
    assert!(!has_key(&in_a, "mc-selection"), "A still has no picks");
    assert!(view_state(&rt.state, A).3.is_empty());
}
