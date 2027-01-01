use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use alfonso_core::{gate::Gate, magic_context::place::Destination, wire::Op};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::Value;

use crate::{
    screen_tests::{labelled, rect_of, window_of},
    source::magic_context as source,
    state::{App, window::MagicView},
};

#[path = "magic_context/changed.rs"]
mod changed;
#[path = "magic_context/edits.rs"]
mod edits;
#[path = "magic_context/memory_content_stays.rs"]
mod memory_content_stays;
#[path = "magic_context/pane_lists.rs"]
mod pane_lists;
#[path = "magic_context/removed.rs"]
mod removed;
#[path = "magic_context/simulator.rs"]
mod simulator;
#[path = "magic_context/windows.rs"]
mod windows;
#[path = "magic_context/workspaces.rs"]
mod workspaces;

/// The Magic Context view of the one window these tests open.
fn view(s: &App) -> &MagicView {
    &s.windows.first().magic
}

fn view_mut(s: &mut App) -> &mut MagicView {
    &mut s.windows.first_mut().magic
}

#[test]
fn magic_context_cards_measure_their_words() {
    use alfonso_core::{magic_context::memories::PageStep, wire::memories::MemoryPage};

    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| {
        source::scene(s, "opened");
        let held = &mut *s.data.magic_context;
        let view = &s.windows.first().magic;
        let category = Some("swe:architecture");
        let mut memories = view
            .memories
            .page(&held.pages, category)
            .unwrap()
            .rows()
            .unwrap()
            .to_vec();
        memories.iter_mut().find(|row| row.id == 2).unwrap().content =
            "First line.\nSecond line.\nThird line.\nFourth line.\nThe fifth should not make the card taller."
                .into();
        let owner = view.destination.owner();
        let asked = view
            .memories
            .begin_page(&mut held.pages, category, PageStep::Refresh)
            .unwrap();
        assert!(held.pages.apply_page(
            &asked,
            Ok(MemoryPage {
                owner: owner.owner.unwrap(),
                level: owner.level,
                memories,
                next: None,
            })
        ));
    });
    until(&mut rt, |rt| {
        [
            "mc-memory-2",
            "mc-memory-3",
            "mc-memory-7",
            "mc-close-memory",
        ]
        .iter()
        .all(|key| rect_of(rt, key).is_some_and(|rect| rect[3] > 0.))
    });
    let long = rect_of(&rt, "mc-memory-2").unwrap();
    let heading = rect_of(&rt, "mc-category-swe:architecture").unwrap();
    let elements = rt.elements();
    let words = elements
        .iter()
        .find(|e| {
            e.path.contains("mc-memory-2")
                && e.text
                    .as_deref()
                    .is_some_and(|text| text.contains("Fourth line."))
        })
        .unwrap();
    assert!(
        !words.text.as_deref().unwrap().contains("fifth"),
        "a memory's words past its fourth line never reach the list"
    );
    assert!(
        (words.rect[3] - 36.).abs() < 1.,
        "a memory's words in the list measure 18 points a line, two lines at most: {:?}",
        words.rect
    );
    assert!(
        (words.rect[1] - long[1] - 12.).abs() < 1. && (words.rect[0] - long[0] - 14.).abs() < 1.,
        "a memory's words stand 14 points across and 12 down inside its place: words {:?}, \
         place {:?}",
        words.rect,
        long
    );
    assert!(
        (long[3] - 88.).abs() < 1.,
        "a memory's place in the list is 88 points high: {long:?}"
    );
    assert!(
        (long[1] - (heading[1] + heading[3]) - 10.).abs() < 1.,
        "the first memory stands 10 points under its kind's heading: memory {long:?}, heading \
         {heading:?}"
    );
    let color = |key: &str, words: &str| {
        elements
            .iter()
            .find(|e| e.path.contains(key) && e.text.as_deref() == Some(words))
            .and_then(|e| e.text_color)
    };
    let p = &rt.state.palette;
    assert_eq!(color("mc-memory-7", "Safety"), Some(p.danger));
    assert_eq!(color("mc-memory-3", "80"), Some(p.ink));
    assert_eq!(color("mc-memory-2", "50"), Some(p.ink_3));
    assert_eq!(
        color("mc-detail-Hold to delete", "Hold to delete"),
        Some(p.danger)
    );
    assert!(
        elements
            .iter()
            .any(|e| e.text.as_deref() == Some("1 time · 0 times"))
    );
    assert!(
        elements
            .iter()
            .any(|e| e.key.as_deref() == Some("mc-close-memory")
                && e.label.as_deref() == Some("Close")
                && e.focusable)
    );
    assert!(
        !elements
            .iter()
            .any(|e| e.path.contains("mc-close-memory") && e.text.is_some())
    );
    println!(
        "Magic Context crop frames: root {:?}, left {:?}, detail {:?}",
        rect_of(&rt, "magic-context-place"),
        rect_of(&rt, "mc-destinations"),
        rect_of(&rt, "mc-detail")
    );
}

/// A memory can run to a long paragraph. Its words box grows to a limit and
/// then scrolls, so the words never draw over the rows below it.
#[test]
fn magic_context_long_memory_words_stay_inside_their_box() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| source::scene(s, "opened"));
    until(&mut rt, |rt| rect_of(rt, "mc-says").is_some());
    let long = "The order page's live prices and pickup times rest on the kitchen's \
                opening hours list, which accepts a new order only when the \
                oven plan and the printed slip agree. "
        .repeat(8);
    rt.update(|s, _| {
        view_mut(s).draft.as_mut().unwrap().says = rune::TextEdit::new(&long);
    });
    for _ in 0..30 {
        rt.frame(1. / 60.);
    }
    let elements = rt.elements();
    let says = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("mc-says"))
        .unwrap();
    let viewport = elements
        .iter()
        .filter(|e| {
            e.key.as_deref() == Some("scroll")
                && says.path.starts_with(&e.path)
                && says.path != e.path
        })
        .max_by_key(|e| e.path.len())
        .expect("the words box scrolls");
    let below = rect_of(&rt, "mc-edit-category").unwrap();
    let bottom = viewport.rect[1] + viewport.rect[3];
    assert!(
        bottom <= below[1],
        "the words box ends at {bottom}, below the picker under it at {}",
        below[1]
    );
    assert!(
        says.rect[3] > viewport.rect[3],
        "the long words scroll inside the box: words {:?}, box {:?}",
        says.rect,
        viewport.rect
    );
}

type Runs = Rc<RefCell<Vec<Value>>>;

/// Runs frames until `ready` holds. The deadline is a ceiling for a test that
/// will never get there, not a timing the test relies on: a state that needs
/// several reads in turn (the Simulator's paging) takes many frames, and a
/// loaded CI machine draws them slowly.
pub(super) fn until(rt: &mut Runtime<App>, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        rt.frame(1. / 60.);
        if ready(rt) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "Magic Context didn't reach the expected state; view {}, focus {:?}, row {:?}, left {:?}, list {:?}; tab {:?}, rows in sight {:?}, controls {:?}",
            rt.state.view_of(crate::state::FIRST).id,
            focus(rt),
            view(&rt.state).row_focus,
            rect_of(rt, "mc-destinations"),
            rect_of(rt, "mc-memories"),
            view(&rt.state).tab,
            view(&rt.state).tabs.sight,
            rt.elements()
                .into_iter()
                .filter_map(|element| element.key)
                .filter(|key| key.starts_with("mc-") && !key.starts_with("mc-project"))
                .collect::<Vec<_>>(),
        );
    }
}

fn key(rt: &mut Runtime<App>, key: Key) {
    key_with(rt, key, Mods::default());
}

fn key_with(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.);
}

fn focus(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

fn focus_within(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.focused && !element.exiting && element.path.contains(key))
}

fn tab_to(rt: &mut Runtime<App>, wanted: &str) {
    for _ in 0..28 {
        if focus(rt).as_deref() == Some(wanted) {
            return;
        }
        key(rt, Key::Tab);
    }
    panic!("keyboard could not reach {wanted}; focus {:?}", focus(rt));
}

fn window() -> (Runtime<App>, Runs) {
    window_replies(source::recorded_call)
}

fn window_replies(
    mut reply: impl FnMut(Op, &Value) -> Option<Vec<u8>> + 'static,
) -> (Runtime<App>, Runs) {
    let mut rt = window_of((1440., 900.));
    rt.window_focus(true);
    let runs = Runs::default();
    let out = runs.clone();
    rt.update(move |s, _| {
        let now = crate::gate::now(s);
        *s.windows.first_mut().gate = Gate::settled(now);
        source::record_window(
            s,
            Box::new(move |op, params| {
                if op == Op::OccipitalCommandsRun {
                    out.borrow_mut().push(params.clone());
                }
                reply(op, &params)
            }),
        );
    });
    key(&mut rt, Key::Command('k'));
    key(&mut rt, Key::Text("Go to Memories".into()));
    until(&mut rt, |rt| labelled(rt, "Go to Memories").is_some());
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        rt.state.view_of(crate::state::FIRST).id == "Memories" && rect_of(rt, CHOOSE).is_some()
    });
    (rt, runs)
}

const CHOOSE: &str = "mc-choose-project";
const FIND: &str = "mc-find-project";

fn projects(rt: &mut Runtime<App>) {
    tab_to(rt, CHOOSE);
    key(rt, Key::Enter);
    assert!(
        view(&rt.state).project_cursor.is_some(),
        "Return did not open the project menu"
    );
    until(rt, |rt| {
        focus(rt).as_deref() == Some(FIND) && rect_of(rt, "mc-you").is_some()
    });
}

#[test]
fn the_memory_header_and_menu_fit_the_smallest_and_widest_windows() {
    for (width, height) in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        let mut rt = window_of((width, height));
        rt.update(|s, _| source::scene(s, "story-switch"));
        until(&mut rt, |rt| rect_of(rt, "mc-project-pj-atlas").is_some());
        let header = rect_of(&rt, "mc-heading").unwrap();
        let menu = rect_of(&rt, "mc-project-menu").unwrap();
        let list = rect_of(&rt, "mc-previews").unwrap();
        let tab = rect_of(&rt, "mc-tab-Dreamer").unwrap();
        let button = rect_of(&rt, CHOOSE).unwrap();
        println!(
            "{width}: header {header:?}, list {list:?}, button {button:?}, menu {menu:?}, final tab {tab:?}"
        );
        assert!((header[3] - 61.).abs() < 1.);
        assert!(
            (header[1] - 49.).abs() < 1.,
            "the project name replaces the old pane heading"
        );
        let empty = rect_of(&rt, "mc-empty-projects")
            .expect("the empty group stays visible below a long list");
        assert!(empty[1] > rect_of(&rt, "mc-project-pj-atlas").unwrap()[1]);
        assert!(empty[1] + empty[3] <= menu[1] + menu[3]);
        assert!((list[1] - header[1] - 62.).abs() < 1.);
        assert!((list[2] - (header[2] * 0.405).min(434.)).abs() < 1.);
        assert!(tab[0] + tab[2] <= header[0] + header[2]);
        assert!(button[0] + button[2] < rect_of(&rt, "mc-tab-Memories").unwrap()[0]);
        assert!((menu[0] - button[0]).abs() < 1. && (menu[2] - 320.).abs() < 1.);
        assert!(menu[1] >= button[1] + button[3] - 1. && menu[1] + menu[3] < height);
        assert!(
            rect_of(&rt, "mc-project-story-19").is_none(),
            "offscreen rows must not mount"
        );
    }
}

fn project(rt: &mut Runtime<App>) {
    projects(rt);
    key(rt, Key::Text("Atlas".into()));
    until(rt, |rt| rect_of(rt, "mc-project-pj-atlas").is_some());
    key(rt, Key::Enter);
    until(rt, |rt| {
        focus(rt).as_deref() == Some(CHOOSE)
            && view(&rt.state).project() == Some("pj-atlas")
            && rect_of(rt, "mc-memory-2").is_some()
    });
}

fn open_tab(rt: &mut Runtime<App>, name: &str) {
    let key_id = format!("mc-tab-{name}");
    tab_to(rt, &key_id);
    key(rt, Key::Enter);
    assert_eq!(focus(rt).as_deref(), Some(key_id.as_str()));
}

#[test]
fn returning_to_a_memory_query_shows_its_cards_while_it_refreshes() {
    let pause = Rc::new(std::cell::Cell::new(false));
    let paused = pause.clone();
    let (mut rt, _) = window_replies(move |op, params| {
        if paused.get() && op == Op::McMemoriesPage {
            return None;
        }
        source::recorded_call(op, params)
    });
    project(&mut rt);
    for query in ["", "no match", ""] {
        rt.update(|s, _| {
            s.change_magic(crate::state::FIRST, |view, pages| {
                view.search = rune::TextEdit::new(query);
                view.filter(
                    view.memories.key().status,
                    Some("swe:architecture".into()),
                    pages,
                );
            });
        });
        crate::screen_tests::settle(&mut rt, 3);
        assert!(
            rect_of(&rt, "mc-memory-2").is_some(),
            "an unanswered search and a return to the original query both keep the card"
        );
        pause.set(true);
    }
}

#[test]
fn magic_context_dreamer_keyboard_runs_the_shown_task_once() {
    let (mut rt, runs) = window();
    project(&mut rt);
    open_tab(&mut rt, "Dreamer");
    until(&mut rt, |rt| rect_of(rt, "mc-run-now-1").is_some());
    assert!(labelled(&rt, "Run now: Shorten memory cues").is_some());
    assert!(
        rect_of(&rt, "mc-run-now-0").is_none(),
        "the task holding the project has no Run now control"
    );
    assert!(runs.borrow().is_empty());
    tab_to(&mut rt, "mc-run-now-1");
    key(&mut rt, Key::Enter);
    until(&mut rt, |_| !runs.borrow().is_empty());
    let runs = runs.borrow();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["id"], "dreamer_run_now");
    assert_eq!(runs[0]["args"]["task"], "compress-cues");
}

#[test]
fn magic_context_dreamer_has_no_run_now_for_a_kind_not_offered() {
    use crate::state::magic_context::Slot;

    let (mut rt, runs) = window_replies(|op, params| {
        let bytes = source::recorded_call(op, params)?;
        if op != Op::OccipitalCommandsList {
            return Some(bytes);
        }
        let mut reply: Value = serde_json::from_slice(&bytes).unwrap();
        let body = reply["result"]["commands"].as_array_mut().unwrap();
        let dreamer = body
            .iter_mut()
            .find(|row| row["command"]["id"] == "dreamer_run_now")
            .unwrap();
        let choices = dreamer["command"]["args"][0]["options"]
            .as_array_mut()
            .unwrap();
        choices.retain(|option| option["value"] != "compress-cues");
        Some(reply.to_string().into_bytes())
    });
    project(&mut rt);
    open_tab(&mut rt, "Dreamer");
    until(&mut rt, |rt| {
        rect_of(rt, "mc-run-2").is_some()
            && view(&rt.state)
                .commands
                .get(&Slot::Task(1))
                .is_some_and(|dispatch| dispatch.list().is_some())
    });
    assert!(rect_of(&rt, "mc-run-now-1").is_none());
    assert!(runs.borrow().is_empty());
}

#[test]
fn magic_context_dreamer_shows_a_cue_only_run_without_an_undo_control_or_preview() {
    use crate::state::magic_context::Slot;

    let (mut rt, sent) = window_replies(|op, params| {
        let bytes = source::recorded_call(op, params)?;
        if op != Op::McDreamerRuns {
            return Some(bytes);
        }
        let page = runs_page(&bytes, &[(2, CUES), (3, CUES)], None);
        let mut reply: Value = serde_json::from_slice(&page).unwrap();
        let run = &mut reply["result"]["runs"][0];
        run["applied"] = 17.into();
        run["proposed"] = 23.into();
        run["changes"] = serde_json::json!({"written":0,"merged":0,"archived":0});
        Some(reply.to_string().into_bytes())
    });
    project(&mut rt);
    open_tab(&mut rt, "Dreamer");
    tab_to(&mut rt, "mc-task-1");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        rect_of(rt, "mc-run-2").is_some() && rect_of(rt, "mc-undo-run-3").is_some()
    });
    tab_to(&mut rt, "mc-run-2");
    assert!(rect_of(&rt, "mc-undo-run-2").is_none());
    assert!(!view(&rt.state).commands.contains_key(&Slot::Run(2)));
    key(&mut rt, Key::Tab);
    assert_eq!(focus(&rt).as_deref(), Some("mc-run-3"));
    assert!(sent.borrow().is_empty());
}

#[test]
fn magic_context_opened_run_keyboard_links_changed_memory_and_undoes_once() {
    let (mut rt, runs) = window();
    project(&mut rt);
    open_tab(&mut rt, "Dreamer");
    until(&mut rt, |rt| rect_of(rt, "mc-run-2").is_some());
    tab_to(&mut rt, "mc-run-2");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        rt.state
            .magic_context(crate::state::FIRST)
            .run_detail()
            .is_some()
            && rect_of(rt, "mc-change-3").is_some()
    });
    assert_eq!(focus(&rt).as_deref(), Some("mc-run-2"));
    let has_text = |rt: &Runtime<App>, label: &str| {
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(label))
    };
    // The opened run's captions say how many rows each part has.
    let has_caption = |rt: &Runtime<App>, caption: &str| {
        rt.elements().iter().any(|e| {
            e.text
                .as_deref()
                .is_some_and(|text| text.starts_with(&format!("{caption} · ")))
        })
    };
    assert!(has_caption(&rt, "CHANGED"));
    assert!(has_caption(&rt, "NOT APPLIED"));
    let why = "memory 4 changed after the batch read it (revision 1, now 2)";
    assert!(
        !has_text(&rt, why),
        "the producer's reason is behind Details"
    );
    tab_to(&mut rt, "mc-run-details-0");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| has_text(rt, why));
    assert_eq!(focus(&rt).as_deref(), Some("mc-run-details-0"));
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| !has_text(rt, why));
    rt.update(|_, tx| tx.scroll_into_view_in("mc-tab-list", "slot-mc-run-models"));
    until(&mut rt, |rt| {
        crate::source::model_name_reads::wanted(&rt.state, crate::state::FIRST)
            .contains(&"anthropic/claude-haiku-4-5".to_owned())
    });
    rt.update(|s, _| {
        use alfonso_core::wire::model_names::ModelName;
        s.data.model_names.insert(
            "anthropic/claude-haiku-4-5".into(),
            Some(ModelName {
                name: "Claude Haiku 4.5".into(),
                provider: None,
                variant: None,
            }),
        );
    });
    until(&mut rt, |rt| {
        has_text(rt, "Model: Claude Haiku 4.5, openai/gpt-5-mini")
    });
    rt.update(|_, tx| tx.scroll_into_view_in("mc-tab-list", "slot-mc-change-3"));
    until(&mut rt, |rt| rect_of(rt, "mc-change-3").is_some());
    let change = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("mc-change-3") && e.focusable)
        .unwrap();
    assert_eq!(
        change.label.as_deref(),
        Some("Rewritten “The provider caps a request at 200 000 tokens.”")
    );
    assert!(runs.borrow().is_empty());
    tab_to(&mut rt, "mc-undo-run-2");
    assert_eq!(
        rect_of(&rt, "mc-undo-run-2").unwrap()[3],
        crate::ui::scale::CONTROL_SMALL
    );
    key(&mut rt, Key::Enter);
    until(&mut rt, |_| !runs.borrow().is_empty());
    assert_eq!(runs.borrow().len(), 1);
    assert_eq!(runs.borrow()[0]["id"], "dreamer_undo_run");
    tab_to(&mut rt, "mc-change-3");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| view(&rt.state).open_id() == Some(3));
    assert!(
        !crate::source::model_name_reads::wanted(&rt.state, crate::state::FIRST)
            .contains(&"anthropic/claude-haiku-4-5".to_owned())
    );
}

#[test]
fn magic_context_run_rows_when_another_run_is_opened_with_its_read_held() {
    use crate::state::FIRST;

    let seen = Rc::new(std::cell::Cell::new(false));
    let reading = seen.clone();
    let second = |op: Op, params: &Value| op == Op::McDreamerRun && params["id"] == 2;
    let (mut rt, _) = window_replies(move |op, params| {
        let body = source::recorded_call(op, params)?;
        if second(op, params) {
            reading.set(true);
        }
        Some(body)
    });
    project(&mut rt);
    open_tab(&mut rt, "Dreamer");
    until(&mut rt, |rt| rect_of(rt, "mc-run-3").is_some());
    tab_to(&mut rt, "mc-run-3");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        rt.state.magic_context(FIRST).run_detail().is_some()
    });
    assert!(!seen.get(), "second run must have no answer yet");
    let positions = |rt: &Runtime<App>| [rect_of(rt, "mc-run-2"), rect_of(rt, "mc-run-3")];
    let detail = |rt: &Runtime<App>| {
        rt.elements().into_iter().find(|e| {
            !e.exiting
                && e.path.contains("slot-mc-run-changed/")
                && e.text.is_some()
                && e.visible[3] > 0.
        })
    };
    rt.update(|s, _| source::hold_answers(s, second));
    tab_to(&mut rt, "mc-run-2");
    let before = positions(&rt);
    assert!(before.iter().all(Option::is_some));
    let old_detail = detail(&rt).expect("the previous run's caption is in view");
    assert_eq!(old_detail.opacity, 1.);
    key(&mut rt, Key::Enter);
    until(&mut rt, |_| seen.get());
    for _ in 0..66 {
        rt.frame(1. / 60.);
    }
    assert_eq!(view(&rt.state).tabs.run, Some(2));
    assert!(rt.state.magic_context(FIRST).run_detail().is_none());
    assert_eq!(positions(&rt), before);
    let held = detail(&rt).expect("the previous caption remains in view");
    assert_eq!((held.path, held.rect), (old_detail.path, old_detail.rect));
    assert_eq!(held.opacity, 0.55);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some("mc-run-2"))
    );
    rt.update(|s, _| source::release_held(s));
    until(&mut rt, |rt| rect_of(rt, "mc-change-3").is_some());
}

/// A memory of a run's details whose read failed is read again after a pause
/// while the details show; one Magic Context says is gone is not.
#[test]
fn magic_context_a_run_memory_that_could_not_be_read_is_read_again() {
    const UNREAD: &str = "Rewritten “A memory that can’t be read now”";
    const READ: &str = "Rewritten “The provider caps a request at 200 000 tokens.”";
    let refuses = Rc::new(std::cell::Cell::new(true));
    let asked = Rc::new(RefCell::new(Vec::new()));
    let (on, seen) = (refuses.clone(), asked.clone());
    let (mut rt, _) = window_replies(move |op, params| {
        let refused = |code: &str| {
            let error = serde_json::json!({"error": {"code": code, "message": "no"}});
            Some(error.to_string().into_bytes())
        };
        let id = params["id"].as_u64();
        if op == Op::McMemoriesGet {
            seen.borrow_mut().extend(id);
        }
        match (op, id) {
            (Op::McMemoriesGet, Some(3)) if on.get() => refused("storage_error"),
            (Op::McMemoriesGet, Some(4)) => refused("memory_not_found"),
            // The lists of memories don't hold the two, so the details read
            // them alone.
            (Op::McMemoriesPage, _) => {
                let body = source::recorded_call(op, params)?;
                let mut page: Value = serde_json::from_slice(&body).unwrap();
                page["result"]["memories"]
                    .as_array_mut()
                    .unwrap()
                    .retain(|row| row["id"] != 3 && row["id"] != 4);
                Some(page.to_string().into_bytes())
            }
            _ => source::recorded_call(op, params),
        }
    });
    let count = |id| asked.borrow().iter().filter(|&&seen| seen == id).count();
    let shows = |rt: &Runtime<App>, words: &str| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(words))
    };
    project(&mut rt);
    open_tab(&mut rt, "Dreamer");
    until(&mut rt, |rt| rect_of(rt, "mc-run-2").is_some());
    tab_to(&mut rt, "mc-run-2");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| shows(rt, UNREAD));
    assert_eq!(count(3), 1);
    for _ in 0..25 {
        rt.frame(1.);
    }
    assert_eq!(count(3), 1, "read again before its pause ended");
    refuses.set(false);
    for _ in 0..7 {
        rt.frame(1.);
    }
    until(&mut rt, |rt| shows(rt, READ));
    for _ in 0..10 {
        rt.frame(100.);
    }
    assert_eq!(count(3), 2, "an answered memory was read again");
    assert!(count(4) <= 1, "a memory that is gone was asked for again");
}

#[test]
fn magic_context_not_applied_summaries_are_shown_verbatim() {
    let sample: Value = serde_json::from_str(include_str!(
        "../../fixtures/mc-app-read-samples-v29/dreamer-run.json"
    ))
    .unwrap();
    let rows = sample["response"]["result"]["run"]["dropped"]
        .as_array()
        .unwrap();
    let mut rt = window_of((1440., 1400.));
    rt.window_focus(true);
    rt.update(|s, _| {
        source::scene(s, "run");
        s.data.magic_context.run_memories.insert(9, None);
    });
    until(&mut rt, |rt| rect_of(rt, "mc-run-details-12").is_some());

    let elements = rt.elements();
    let texts: Vec<_> = elements.iter().filter_map(|e| e.text.as_deref()).collect();
    for row in rows {
        let reason = row["reason"].as_str().unwrap();
        assert!(
            !texts.iter().any(|text| text.contains(reason)),
            "reason must be hidden until Details opens: {reason:?}"
        );
        let expected = match (row["summary"].as_str(), row["memory_id"].as_u64()) {
            (Some(summary), Some(id)) => {
                let words = match id {
                    4 => "“Call the long-lived agent the head, never the main agent.”",
                    7 => "“Never push to main without a review.”",
                    9 => "A memory that can’t be read now",
                    _ => "Reading…",
                };
                format!("{summary} · {words}")
            }
            (Some(summary), None) => summary.to_owned(),
            (None, _) => "Not applied".to_owned(),
        };
        assert!(
            texts.contains(&expected.as_str()),
            "missing row: {expected:?}"
        );
    }

    for at in [0, rows.len() - 1] {
        let reason = rows[at]["reason"].as_str().unwrap();
        let disclosed = |rt: &Runtime<App>| {
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some(reason) && !e.exiting)
        };
        tab_to(&mut rt, &format!("mc-run-details-{at}"));
        key(&mut rt, Key::Enter);
        until(&mut rt, disclosed);
        key(&mut rt, Key::Enter);
        until(&mut rt, |rt| !disclosed(rt));
    }
}

#[test]
fn magic_context_dreamer_idle_opens_magic_context_settings() {
    use alfonso_core::{
        magic_context::dreamer,
        panes::settings::{MAGIC_CONTEXT, Page},
    };

    let (mut rt, runs) = window_replies(|op, params| {
        let body = source::recorded_call(op, params)?;
        let mut reply: Value = match op {
            Op::McDreamerStatus | Op::McDreamerRuns => serde_json::from_slice(&body).unwrap(),
            _ => return Some(body),
        };
        if op == Op::McDreamerStatus {
            reply["result"]["tasks"] = serde_json::json!([]);
            reply["result"]["lock"] = Value::Null;
        } else {
            reply["result"]["runs"] = serde_json::json!([]);
            reply["result"].as_object_mut().unwrap().remove("next");
        }
        Some(reply.to_string().into_bytes())
    });
    project(&mut rt);
    open_tab(&mut rt, "Dreamer");
    until(&mut rt, |rt| {
        let held = rt.state.magic_context(crate::state::FIRST);
        held.held
            .dreamer
            .get("pj-atlas")
            .is_some_and(|status| status.tasks.is_empty())
            && held.runs().is_some_and(|page| page.runs.is_empty())
    });
    rt.frame(0.);
    assert!(
        rect_of(&rt, "mc-dreamer-idle").is_some(),
        "empty replies should replace both tables with the idle view"
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(dreamer::IDLE_TITLE))
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(dreamer::IDLE_NOTE))
    );
    assert!(rect_of(&rt, "mc-tasks").is_none());
    assert!(rect_of(&rt, "mc-runs").is_none());

    tab_to(&mut rt, "mc-dreamer-open-settings");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        rt.state.view_of(crate::state::FIRST).id == "Settings"
    });
    assert_eq!(
        rt.state.windows.first().panes.settings.page,
        Page::Module(MAGIC_CONTEXT.into())
    );
    assert!(runs.borrow().is_empty());
}

#[test]
fn magic_context_dreamer_idle_on_the_maintenance_list_says_not_scheduled_yet() {
    use alfonso_core::magic_context::dreamer;

    let (mut rt, _) = window_replies(|op, params| {
        let body = source::recorded_call(op, params)?;
        let mut reply: Value = match op {
            Op::McDreamerStatus | Op::McDreamerRuns => serde_json::from_slice(&body).unwrap(),
            _ => return Some(body),
        };
        if op == Op::McDreamerStatus {
            reply["result"]["tasks"] = serde_json::json!([]);
            reply["result"]["lock"] = Value::Null;
            reply["result"]["included"] = Value::Bool(true);
        } else {
            reply["result"]["runs"] = serde_json::json!([]);
            reply["result"].as_object_mut().unwrap().remove("next");
        }
        Some(reply.to_string().into_bytes())
    });
    project(&mut rt);
    open_tab(&mut rt, "Dreamer");
    until(&mut rt, |rt| {
        rt.state
            .data
            .magic_context
            .dreamer
            .get("pj-atlas")
            .is_some_and(|status| status.tasks.is_empty() && status.included == Some(true))
    });
    rt.frame(0.);
    let shown = |text: &str| {
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(text))
    };
    assert!(rect_of(&rt, "mc-dreamer-idle").is_some());
    assert!(shown(dreamer::UNSCHEDULED_TITLE));
    assert!(shown(dreamer::UNSCHEDULED_NOTE));
    assert!(!shown(dreamer::IDLE_TITLE));
}

const CLASSIFY: &str = "swe:classify-memories";
const CUES: &str = "swe:compress-cues";

/// A page of Dreamer runs as Magic Context answers it, in the envelope of
/// the recorded page `sample`: one finished run for each `(id, task)`, a
/// higher id started a minute earlier, and `next` while older pages remain.
fn runs_page(sample: &[u8], runs: &[(u64, &str)], next: Option<&str>) -> Vec<u8> {
    let mut reply: Value = serde_json::from_slice(sample).unwrap();
    reply["result"]["runs"] = runs
        .iter()
        .map(|&(id, task)| {
            let started = 1_700_003_600_000 - id as i64 * 60_000;
            serde_json::json!({
                "id": id,
                "task": task,
                "kind": task.trim_start_matches("swe:"),
                "started_at": started,
                "ended_at": started + 90_000,
                "duration_ms": 90_000,
                "outcome": "applied",
                "tokens": {"input": 5400, "output": 800},
                "proposed": 3,
                "applied": 1,
                "changes": {"written": 1, "merged": 0, "archived": 0},
                "models": ["anthropic/claude-haiku-4-5"],
            })
        })
        .collect();
    let result = reply["result"].as_object_mut().unwrap();
    match next {
        Some(next) => {
            result.insert("next".into(), next.into());
        }
        None => {
            result.remove("next");
        }
    }
    reply.to_string().into_bytes()
}

/// Picking a task shows its runs by its id: the run opened for another
/// task closes and the runs go back to their top, and nothing is run. A
/// task Magic Context no longer lists stays reachable after the others by
/// the runs that name it, with no Run now. A press anywhere on a card picks
/// it.
#[test]
fn magic_context_dreamer_picks_a_task_by_id_and_keeps_a_removed_tasks_runs() {
    const RETIRED: &str = "swe:retired-task";
    let (mut rt, runs) = window_replies(|op, params| {
        let body = source::recorded_call(op, params)?;
        if op != Op::McDreamerRuns {
            return Some(body);
        }
        let page: Vec<(u64, &str)> = (100..130)
            .map(|id| (id, CLASSIFY))
            .chain((140..170).map(|id| (id, CUES)))
            .chain([(200, RETIRED)])
            .collect();
        Some(runs_page(&body, &page, None))
    });
    project(&mut rt);
    open_tab(&mut rt, "Dreamer");
    until(&mut rt, |rt| {
        rect_of(rt, "mc-run-100").is_some() && rect_of(rt, "mc-past-task-0").is_some()
    });
    assert!(labelled(&rt, "Retired task").is_some());
    assert!(
        rect_of(&rt, "mc-run-140").is_none(),
        "the first task's runs show until another is picked"
    );

    tab_to(&mut rt, "mc-run-100");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| view(&rt.state).tabs.run == Some(100));
    rt.update(|_, tx| tx.scroll_into_view_in("mc-tab-list", "slot-mc-run-129"));
    until(&mut rt, |rt| {
        rect_of(rt, "mc-run-129").is_some() && rect_of(rt, "slot-mc-runs").is_none()
    });

    // Back from the runs to the second task: Shift-Tab, past the removed
    // task's card and the second task's Run now.
    for _ in 0..6 {
        if focus(&rt).as_deref() == Some("mc-task-1") {
            break;
        }
        key_with(
            &mut rt,
            Key::Tab,
            Mods {
                shift: true,
                ..Mods::default()
            },
        );
    }
    assert_eq!(focus(&rt).as_deref(), Some("mc-task-1"));
    key(&mut rt, Key::Enter);
    let at_top = |rt: &Runtime<App>| {
        let (Some(list), Some(heading)) = (rect_of(rt, "mc-tab-list"), rect_of(rt, "slot-mc-runs"))
        else {
            return false;
        };
        (heading[1] - list[1] - crate::ui::scale::S24).abs() < 1.
    };
    until(&mut rt, |rt| {
        view(&rt.state).tabs.task.as_deref() == Some(CUES)
    });
    crate::screen_tests::settle(&mut rt, 5);
    assert!(
        at_top(&rt),
        "the picked task's runs start at their top: heading {:?}, list {:?}",
        rect_of(&rt, "slot-mc-runs"),
        rect_of(&rt, "mc-tab-list")
    );
    assert!(rect_of(&rt, "mc-run-140").is_some());
    let tabs = &view(&rt.state).tabs;
    assert_eq!(tabs.task.as_deref(), Some(CUES));
    assert_eq!(tabs.run, None, "the run opened for another task closes");
    assert!(rect_of(&rt, "mc-run-100").is_none());
    assert_eq!(focus(&rt).as_deref(), Some("mc-task-1"));

    // A press on the words of the removed task's card picks it.
    let words = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.path.contains("slot-mc-past-task-0") && e.text.as_deref() == Some("Retired task")
        })
        .expect("the removed task's name")
        .rect;
    crate::screen_tests::click(&mut rt, words);
    until(&mut rt, |rt| rect_of(rt, "mc-run-200").is_some());
    assert_eq!(view(&rt.state).tabs.task.as_deref(), Some(RETIRED));
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Retired task · Runs"))
    );
    assert!(
        rect_of(&rt, "mc-run-now-2").is_none(),
        "a removed task can't be run"
    );
    assert!(runs.borrow().is_empty(), "picking a task runs nothing");
}

/// Runs are read for the whole project and listed by task, so a page can
/// bring none of the picked task's runs. The list reads on by itself the
/// first time its end is in sight, and after a page that brings none it
/// waits for a press, which reads one page: two such pages in a row take
/// two presses, and no page is read twice.
#[test]
fn magic_context_dreamer_older_runs_wait_for_a_press_after_a_page_without_the_task() {
    use alfonso_core::magic_context::dreamer::{READING_MORE_RUNS, SHOW_OLDER_RUNS};

    let older = Rc::new(RefCell::new(Vec::<String>::new()));
    let asked = older.clone();
    let (mut rt, runs) = window_replies(move |op, params| {
        let body = source::recorded_call(op, params)?;
        if op != Op::McDreamerRuns {
            return Some(body);
        }
        let cursor = params["cursor"].as_str();
        if let Some(cursor) = cursor {
            asked.borrow_mut().push(cursor.to_owned());
        }
        let first: Vec<(u64, &str)> = (100..130).map(|id| (id, CLASSIFY)).collect();
        Some(match cursor {
            None => runs_page(&body, &first, Some("p2")),
            Some("p2") => runs_page(&body, &[(200, CLASSIFY)], Some("p3")),
            Some("p3") => runs_page(&body, &[(300, CLASSIFY)], Some("p4")),
            Some(_) => runs_page(&body, &[(400, CUES)], None),
        })
    });
    project(&mut rt);
    open_tab(&mut rt, "Dreamer");
    until(&mut rt, |rt| {
        rect_of(rt, "mc-run-100").is_some() && rect_of(rt, "mc-task-1").is_some()
    });
    crate::screen_tests::settle(&mut rt, 10);
    assert!(
        older.borrow().is_empty(),
        "the end of the first task's long list is out of sight"
    );

    let shown = |rt: &Runtime<App>, words: &str| {
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(words) && !e.exiting)
    };
    tab_to(&mut rt, "mc-task-1");
    key(&mut rt, Key::Enter);
    // Wait for the page the first sight reads, and for whatever follows
    // it: the button, or the task's run if pages went on being read.
    until(&mut rt, |rt| {
        labelled(rt, SHOW_OLDER_RUNS).is_some() || rect_of(rt, "mc-run-400").is_some()
    });
    crate::screen_tests::settle(&mut rt, 10);
    assert_eq!(
        *older.borrow(),
        ["p2"],
        "the first sight of the end reads on once, then waits for a press"
    );
    assert!(labelled(&rt, SHOW_OLDER_RUNS).is_some());
    assert!(!shown(&rt, READING_MORE_RUNS));

    tab_to(&mut rt, "mc-more-runs");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        older.borrow().len() == 2 && labelled(rt, SHOW_OLDER_RUNS).is_some()
    });
    crate::screen_tests::settle(&mut rt, 10);
    assert_eq!(*older.borrow(), ["p2", "p3"], "a press reads one page");

    tab_to(&mut rt, "mc-more-runs");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| rect_of(rt, "mc-run-400").is_some());
    crate::screen_tests::settle(&mut rt, 10);
    assert_eq!(*older.borrow(), ["p2", "p3", "p4"]);
    assert!(
        rect_of(&rt, "slot-mc-more-runs").is_none(),
        "no older page remains"
    );
    assert!(runs.borrow().is_empty());
}

/// The Dreamer tab at three window sizes, with a task whose name runs long: every
/// part of each list stays inside it, so a long name gives way and Run now and Undo
/// run keep their room.
#[test]
fn magic_context_dreamer_fits_its_lists_at_every_window_size() {
    let long =
        "Rewrite the cues of every memory that the memory mural shows, however many there are";
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        let mut rt = window_of(size);
        rt.window_focus(true);
        rt.update(|s, _| {
            source::scene(s, "run");
            let status = s.data.magic_context.dreamer.get_mut("pj-atlas").unwrap();
            status.tasks[1].title = Some(long.into());
        });
        until(&mut rt, |rt| rect_of(rt, "mc-run-2").is_some());
        crate::screen_tests::settle(&mut rt, 3);
        let elements = rt.elements();
        let mut lists = 0;
        for list in ["mc-dreamer-tasks", "mc-tab-list"] {
            let Some(bounds) = rect_of(&rt, list) else {
                continue;
            };
            lists += 1;
            let (left, right) = (bounds[0], bounds[0] + bounds[2]);
            let outside: Vec<_> = elements
                .iter()
                .filter(|e| e.path.contains(list) && !e.exiting && e.rect[2] > 0.)
                .filter(|e| e.rect[0] < left - 0.5 || e.rect[0] + e.rect[2] > right + 0.5)
                .map(|e| (e.key.clone(), e.text.clone(), e.rect))
                .collect();
            assert!(
                outside.is_empty(),
                "at {size:?}, parts of {list} ({left}..{right}) reach outside it: {outside:?}"
            );
        }
        assert_eq!(
            lists, 2,
            "at {size:?} the tasks and the runs are side by side"
        );
        for key in ["mc-run-now-1", "mc-undo-run-2"] {
            assert!(rect_of(&rt, key).is_some(), "at {size:?}, {key} is drawn");
        }
        let name = elements
            .iter()
            .find(|e| e.text.as_deref() == Some(long))
            .expect("the long name");
        assert!(name.text_cut, "at {size:?} the long name gives way");
    }
}

/// Tab reaches a task far down a long list of tasks and brings its card
/// into sight, though its row was not built. The page's keyboard order
/// scrolls the list of tasks with `dreamer::task_slot`; until it does,
/// this test fails.
#[test]
fn magic_context_dreamer_tab_reveals_a_task_far_down_the_list() {
    let (mut rt, _) = window_replies(|op, params| {
        let body = source::recorded_call(op, params)?;
        if op != Op::McDreamerStatus {
            return Some(body);
        }
        let mut reply: Value = serde_json::from_slice(&body).unwrap();
        let tasks = reply["result"]["tasks"].as_array_mut().unwrap();
        let first = tasks[0].clone();
        for at in 0..30 {
            let mut task = first.clone();
            task["task"] = format!("swe:task-{at}").into();
            task["title"] = format!("Task {at}").into();
            tasks.push(task);
        }
        Some(reply.to_string().into_bytes())
    });
    project(&mut rt);
    open_tab(&mut rt, "Dreamer");
    until(&mut rt, |rt| rect_of(rt, "mc-task-0").is_some());
    assert!(
        rect_of(&rt, "mc-task-31").is_none(),
        "the last card starts out of sight"
    );
    let wanted = "mc-task-31";
    for _ in 0..80 {
        if focus(&rt).as_deref() == Some(wanted) {
            break;
        }
        key(&mut rt, Key::Tab);
    }
    until(&mut rt, |rt| focus(rt).as_deref() == Some(wanted));
    let list = rect_of(&rt, "mc-dreamer-tasks").unwrap();
    let card = rect_of(&rt, wanted).unwrap();
    assert!(
        card[1] >= list[1] - 0.5 && card[1] + card[3] <= list[1] + list[3] + 0.5,
        "the focused card {card:?} is in sight in {list:?}"
    );
}

#[test]
fn magic_context_group_panes_keyboard_opens_memory_in_its_project() {
    let mut rt = window_of((1440., 900.));
    let reads = Rc::new(RefCell::new(Vec::new()));
    let calls = reads.clone();
    rt.update(move |s, _| {
        source::record_window(
            s,
            Box::new(move |op, params| {
                calls.borrow_mut().push((op, params.clone()));
                source::recorded_call(op, &params)
            }),
        );
        source::pane_scene(s);
    });
    until(&mut rt, |rt| {
        rect_of(rt, "mc-pane-3-memory-2").is_some() && rect_of(rt, "mc-group-dreamer-4").is_some()
    });
    key(&mut rt, Key::Text("g".into()));
    key(&mut rt, Key::Text("s".into()));
    assert_eq!(focus(&rt).as_deref(), Some("pane-3"));
    key(&mut rt, Key::Tab);
    assert_eq!(focus(&rt).as_deref(), Some("mc-pane-3-search"));
    key(&mut rt, Key::Tab);
    assert!(focus_within(&rt, "mc-pane-3-memory-status"));
    key(&mut rt, Key::Right);
    let archived = |rt: &Runtime<App>| {
        let page = rt.state.view_of(crate::state::FIRST).id.clone();
        view(&rt.state).pane_filters[&(page, 3)].archived
    };
    assert!(archived(&rt));
    key(&mut rt, Key::Left);
    assert!(!archived(&rt));
    until(&mut rt, |rt| rect_of(rt, "mc-pane-3-memory-2").is_some());
    key(&mut rt, Key::Tab);
    until(&mut rt, |rt| {
        focus(rt).as_deref() == Some("mc-pane-3-cat-swe:architecture")
    });
    key(&mut rt, Key::Down);
    until(&mut rt, |rt| {
        focus(rt).is_some_and(|key| key.starts_with("mc-pane-3-memory-"))
    });
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        rt.state.view_of(crate::state::FIRST).id == "Memories"
            && view(&rt.state).open_id().is_some()
    });
    assert_eq!(view(&rt.state).project(), Some("pj-atlas"));
    assert!(
        !reads
            .borrow()
            .iter()
            .any(|(op, _)| *op == Op::OccipitalCommandsRun)
    );
}

#[test]
fn magic_context_group_panes_without_a_project_show_only_placement_words() {
    use alfonso_core::views::{Axis, Child, Component, Extent, Node};
    let mut rt = window_of((1440., 900.));
    let requests = Rc::new(RefCell::new(Vec::new()));
    let calls = requests.clone();
    rt.update(move |s, _| {
        source::record_window(
            s,
            Box::new(move |op, params| {
                calls.borrow_mut().push(op);
                source::recorded_call(op, &params)
            }),
        );
        s.set_shown_root(Node::Split {
            axis: Axis::Row,
            children: [Component::Memories, Component::Dreamer]
                .into_iter()
                .enumerate()
                .map(|(at, component)| Child {
                    node: Node::pane(at as u64 + 2, component),
                    size: Extent::Fr(1.),
                })
                .collect(),
        });
    });
    until(&mut rt, |rt| {
        rt.elements().iter().any(|e| {
            e.text.as_deref()
                == Some("Place this pane in a Fonso’s group to see its project’s dreamer.")
        })
    });
    assert!(rt.elements().iter().any(|e| e.text.as_deref()
        == Some("Place this pane in a Fonso’s group to see its project’s memories.")));
    assert!(!rt.elements().iter().any(|e| {
        e.focusable
            && e.key
                .as_deref()
                .is_some_and(|key| key.starts_with("mc-pane-"))
    }));
    assert!(
        requests.borrow().is_empty(),
        "unbound panes must not mount reads"
    );
}

/// The Focus page's sample Alfonso, on the project pj-atlas, with a Chat,
/// a Memories pane (3) and a Dreamer pane (4) in its group, reading
/// Magic Context's answers through `reply`.
fn group_panes(reply: impl Fn(Op, &Value) -> Option<Vec<u8>> + 'static) -> Runtime<App> {
    let mut rt = window_of((1440., 900.));
    rt.update(move |s, _| {
        source::record_window(s, Box::new(move |op, params| reply(op, &params)));
        source::pane_scene(s);
    });
    rt
}

/// The words drawn in pane `pane`.
fn words_in(rt: &Runtime<App>, pane: u64) -> Vec<String> {
    let pane = format!("pane-{pane}");
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.split('/').any(|part| part == pane))
        .filter_map(|e| e.text)
        .collect()
}

/// A Dreamer pane whose project's dreamer has no tasks says why, as the
/// Memories place's Dreamer tab does, and is never a blank pane: for a
/// project on the maintenance list, that its tasks aren't scheduled yet.
#[test]
fn magic_context_dreamer_pane_with_no_tasks_says_they_are_not_scheduled_yet() {
    use alfonso_core::magic_context::dreamer;

    let mut rt = group_panes(|op, params| {
        let body = source::recorded_call(op, params)?;
        if op != Op::McDreamerStatus {
            return Some(body);
        }
        let mut reply: Value = serde_json::from_slice(&body).unwrap();
        reply["result"]["tasks"] = serde_json::json!([]);
        reply["result"]["lock"] = Value::Null;
        reply["result"]["included"] = Value::Bool(true);
        Some(reply.to_string().into_bytes())
    });
    until(&mut rt, |rt| {
        rt.state
            .data
            .magic_context
            .dreamer
            .get("pj-atlas")
            .is_some_and(|status| status.tasks.is_empty())
    });
    rt.frame(0.);
    let words = words_in(&rt, 4);
    let shown = |text: &str| words.iter().any(|said| said == text);
    assert!(shown(dreamer::UNSCHEDULED_TITLE), "{words:?}");
    assert!(shown(dreamer::UNSCHEDULED_NOTE), "{words:?}");
    assert!(!shown("Reading…"), "{words:?}");
}

/// Magic Context answers `project_unknown` for a project it has no chat
/// in, so no dreamer status will ever come. The Dreamer pane says so in a
/// plain sentence, never "Reading…" forever, and no read failed.
#[test]
fn magic_context_dreamer_pane_for_a_project_it_does_not_know_says_so() {
    let mut rt = group_panes(|op, params| {
        if op == Op::McDreamerStatus {
            Some(br#"{"error":{"code":"project_unknown","message":"Unknown project."}}"#.to_vec())
        } else {
            source::recorded_call(op, params)
        }
    });
    until(&mut rt, |rt| {
        rt.state
            .data
            .magic_context
            .dreamer_unknown
            .contains("pj-atlas")
    });
    rt.frame(0.);
    let words = words_in(&rt, 4);
    assert!(
        words
            .iter()
            .any(|said| said.starts_with("Magic Context has no chat in ")
                && said.ends_with(", so there’s no upkeep to show.")),
        "{words:?}"
    );
    assert!(!words.iter().any(|said| said == "Reading…"), "{words:?}");
    assert!(
        !words
            .iter()
            .any(|said| said == alfonso_core::magic_context::READ_FAILED),
        "{words:?}"
    );
}

/// A Memories pane in a group draws its memories as the Memories place's
/// white cards on the grey ground, in one column, and its head's corner
/// says whose memories they are; the Dreamer pane's says whose upkeep.
#[test]
fn magic_context_memories_pane_draws_cards_and_says_whose_they_are() {
    let mut rt = group_panes(source::recorded_call);
    until(&mut rt, |rt| rect_of(rt, "mc-pane-3-memory-2").is_some());
    let p = &rt.state.palette;
    let elements = rt.elements();
    let keyed = |key: &str| {
        elements
            .iter()
            .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
            .unwrap_or_else(|| panic!("no {key}"))
    };
    let card = keyed("mc-pane-3-memory-2");
    assert_eq!(card.fill, p.sheet, "a memory is a white card");
    assert_eq!(card.radius, 12.);
    let list = keyed("mc-group-memory-rows-3");
    assert_eq!(list.fill, p.paper, "the cards lie on the grey ground");
    assert!(
        card.rect[2] > list.rect[2] / 2.,
        "the cards stand in one column: card {:?}, list {:?}",
        card.rect,
        list.rect
    );
    let words = words_in(&rt, 3);
    assert!(
        words.iter().any(|said| said.ends_with("’s memories")),
        "{words:?}"
    );
    let words = words_in(&rt, 4);
    assert!(
        words.iter().any(|said| said.ends_with("’s upkeep")),
        "{words:?}"
    );
}

/// A project named at length gives way in the head's corner: the words
/// stay inside the pane, and the pane's own title keeps room to be read.
#[test]
fn magic_context_pane_corner_gives_way_to_a_long_project_name() {
    const LONG: &str =
        "an-uncommonly-long-project-name-that-runs-well-past-the-width-of-any-pane-it-sits-in";
    let mut rt = group_panes(source::recorded_call);
    rt.update(|s, _| s.model.agents[0].project_id = Some(LONG.into()));
    let corner = |rt: &Runtime<App>, pane: u64| {
        let pane_key = format!("pane-{pane}");
        rt.elements().into_iter().find(|e| {
            !e.exiting
                && e.path.split('/').any(|part| part == pane_key)
                && e.text.as_deref().is_some_and(|text| text.starts_with(LONG))
        })
    };
    until(&mut rt, |rt| {
        corner(rt, 3).is_some() && corner(rt, 4).is_some()
    });
    for (pane, title) in [(3, "MEMORIES"), (4, "DREAMER")] {
        let sheet = rect_of(&rt, &format!("pane-{pane}")).unwrap();
        let words = corner(&rt, pane).unwrap().rect;
        assert!(
            words[0] + words[2] <= sheet[0] + sheet[2] + 0.5,
            "the corner stays inside pane {pane}: {words:?} in {sheet:?}"
        );
        let title = rt
            .elements()
            .into_iter()
            .find(|e| !e.exiting && e.text.as_deref() == Some(title))
            .unwrap();
        assert!(
            title.rect[2] > 40. && title.rect[0] + title.rect[2] <= words[0],
            "the title keeps its room before the corner: {:?}, corner {words:?}",
            title.rect
        );
    }
}

#[test]
fn magic_context_project_it_has_no_chat_in_is_neither_empty_nor_a_failed_read() {
    // Magic Context answers `project_unknown` for a registered project it
    // has no chat in, and lists none of its memories. The project can have
    // some all the same, as one shared from another computer does, so its
    // page says why nothing is listed, and the fold it goes into doesn't say
    // that it has none. The You page must not say a read failed because of
    // it.
    let (mut rt, _) = window_replies(|op, params| {
        if matches!(op, Op::McMemoriesStats | Op::McDreamerStatus)
            && (params["owner"] == "pj-notes" || params["project"] == "pj-notes")
        {
            Some(br#"{"error":{"code":"project_unknown","message":"Unknown project."}}"#.to_vec())
        } else {
            source::recorded_call(op, params)
        }
    });
    project(&mut rt);
    // The test window receives no live updates, so select the unknown project
    // to read its counts and then look at the updated menu.
    projects(&mut rt);
    key(&mut rt, Key::Text("notes".into()));
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| view(&rt.state).project() == Some("pj-notes"));
    let says = |rt: &Runtime<App>, words: &dyn Fn(&str) -> bool| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref().is_some_and(words))
    };
    until(&mut rt, |rt| {
        says(rt, &|text| {
            text.starts_with("Magic Context has no chat in ")
                && text.ends_with(" on this computer yet, so it can’t list its memories.")
        })
    });
    assert!(!says(&rt, &|text| text == "No memories"));
    projects(&mut rt);
    until(&mut rt, |rt| {
        labelled(rt, "1 project with no known memories").is_some()
    });
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(alfonso_core::magic_context::READ_FAILED)),
        "a project Magic Context doesn't know is not a failed read"
    );
}

#[test]
fn magic_context_memories_are_reached_from_the_keyboard() {
    let (mut rt, runs) = window();
    until(&mut rt, |rt| rect_of(rt, "mc-memory-21").is_some());
    // The sample's memories about you have no importance, so their cards show none.
    let numbers_in = |rt: &Runtime<App>, key: &str| {
        rt.elements()
            .iter()
            .filter(|e| {
                e.path.split('/').any(|part| part == key)
                    && e.text.as_deref().is_some_and(|text| {
                        !text.is_empty() && text.chars().all(|c| c.is_ascii_digit())
                    })
            })
            .count()
    };
    assert_eq!(numbers_in(&rt, "mc-memory-21"), 0);
    project(&mut rt);
    assert_eq!(
        view(&rt.state).destination,
        Destination::Project("pj-atlas".into())
    );
    assert_eq!(focus(&rt).as_deref(), Some(CHOOSE));
    assert!(rect_of(&rt, "mc-search").is_some());
    assert!(rect_of(&rt, "mc-tab-Memories").is_some());
    assert!(rect_of(&rt, "mc-tab-Dreamer").is_some());
    assert!(rect_of(&rt, "mc-tab-Sessions").is_none());
    assert_eq!(numbers_in(&rt, "mc-memory-2"), 1);
    assert!(runs.borrow().is_empty());
}

#[test]
fn magic_context_place_filters_status_with_one_tab_stop() {
    use alfonso_core::magic_context::memories::StatusFilter;

    let (mut rt, runs) = window();
    project(&mut rt);
    // The filters take the keyboard in the order they stand: the search,
    // then the kinds' picker and the statuses' picker beside it.
    tab_to(&mut rt, "mc-search");
    key(&mut rt, Key::Tab);
    assert_eq!(focus(&rt).as_deref(), Some("mc-category"));
    key(&mut rt, Key::Tab);
    assert_eq!(focus(&rt).as_deref(), Some("mc-memory-status"));
    let status = drawn(&rt, "mc-memory-status");
    assert_eq!(status.label.as_deref(), Some("Memory status, Live"));
    assert_eq!(status.expanded, Some(false));
    // Return opens the statuses' menu on the one shown; an arrow and Return
    // pick another, and the keyboard comes back to the picker.
    let pick = |rt: &mut Runtime<App>, shown: &str, arrow: Key| {
        key(rt, Key::Enter);
        until(rt, |rt| menu_row(rt).as_deref() == Some(shown));
        assert_eq!(drawn(rt, "mc-memory-status").expanded, Some(true));
        key(rt, arrow);
        key(rt, Key::Enter);
        until(rt, |rt| {
            rt.state.windows.first().menu.is_none()
                && focus(rt).as_deref() == Some("mc-memory-status")
        });
    };
    for (shown, arrow, picked) in [
        ("Live", Key::Down, StatusFilter::Archived),
        ("Archived", Key::Down, StatusFilter::All),
        ("All", Key::Up, StatusFilter::Archived),
    ] {
        pick(&mut rt, shown, arrow);
        assert_eq!(view(&rt.state).chosen_memories().status, picked);
    }
    // Esc closes the menu with no pick.
    key(&mut rt, Key::Down);
    until(&mut rt, |rt| rt.state.windows.first().menu.is_some());
    key(&mut rt, Key::Escape);
    until(&mut rt, |rt| {
        rt.state.windows.first().menu.is_none() && focus(rt).as_deref() == Some("mc-memory-status")
    });
    assert_eq!(
        view(&rt.state).chosen_memories().status,
        StatusFilter::Archived
    );
    pick(&mut rt, "Archived", Key::Up);
    assert_eq!(view(&rt.state).chosen_memories().status, StatusFilter::Live);
    // One Tab leaves the filter for the list.
    key(&mut rt, Key::Tab);
    assert!(
        focus(&rt).is_some_and(|key| key.starts_with("mc-category-")),
        "focus {:?}",
        focus(&rt)
    );
    assert!(runs.borrow().is_empty());
}

/// The control the element keyed `key` draws, as it stands now.
fn drawn(rt: &Runtime<App>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("nothing drawn is keyed {key}"))
}

/// The label of the menu row that holds the keyboard, while a menu is open.
fn menu_row(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting && e.path.contains(crate::menu::SURFACE))
        .and_then(|e| e.label)
}

#[test]
fn magic_context_category_is_the_shared_dropdown_and_its_menu_filters() {
    use alfonso_core::magic_context::{category_words, memories::ANY_CATEGORY};

    // The Flows place's Alfonso picker, the app's shared dropdown, to
    // compare with.
    let flows = {
        let mut rt = window_of((1400., 820.));
        rt.update(|s, _| crate::panes::flows::scenes::story(s, "rest"));
        crate::screen_tests::settle(&mut rt, 3);
        rt.elements()
            .into_iter()
            .find(|e| {
                !e.exiting
                    && e.key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("flows-") && key.ends_with("-alfonso"))
            })
            .expect("the Flows picker")
    };
    let (mut rt, runs) = window();
    project(&mut rt);
    let category = drawn(&rt, "mc-category");
    assert_eq!((category.role, category.focusable), (flows.role, true));
    assert_eq!(category.label.as_deref(), Some(ANY_CATEGORY));
    assert_eq!(category.expanded, Some(false));
    // The shared dropdown's face, at the height of every field on the page: a regular
    // control's.
    assert!(
        (category.rect[3] - crate::ui::scale::CONTROL_REGULAR).abs() < 0.5,
        "the category control is {} points high, a regular field {}",
        category.rect[3],
        crate::ui::scale::CONTROL_REGULAR
    );
    assert_eq!(
        (category.fill, category.border_color, category.radius),
        (flows.fill, flows.border_color, flows.radius),
        "the category control's face differs from the Flows picker's"
    );
    // The search box above it stands as high, with the same edge and fill.
    // Its colours are read once they have come to rest: just after the
    // project opens, they were seen still on their way in, the fill and the
    // edge both at a twentieth of their alpha.
    let search_box = |rt: &Runtime<App>| {
        let field = drawn(rt, "mc-search").rect;
        rt.elements()
            .into_iter()
            .filter(|e| {
                !e.exiting
                    && e.border_color.is_some()
                    && e.rect[0] <= field[0]
                    && e.rect[0] + e.rect[2] >= field[0] + field[2]
                    && e.rect[1] <= field[1]
                    && e.rect[1] + e.rect[3] >= field[1] + field[3]
            })
            .min_by(|a, b| (a.rect[2] * a.rect[3]).total_cmp(&(b.rect[2] * b.rect[3])))
            .expect("the search field sits in a box")
    };
    for _ in 0..60 {
        let search = search_box(&rt);
        if (search.fill, search.border_color) == (category.fill, category.border_color) {
            break;
        }
        rt.frame(1. / 60.);
    }
    let search = search_box(&rt);
    assert!(
        (search.rect[3] - category.rect[3]).abs() < 0.5,
        "the search box is {} points high, the category control {}",
        search.rect[3],
        category.rect[3]
    );
    assert_eq!(
        (search.fill, search.border_color),
        (category.fill, category.border_color),
        "the search box's edge or fill differs from the category control's (its opacity {})",
        search.opacity
    );

    // Return opens the menu on "Any category", and ↓ then Return picks the
    // first category, which the list then shows alone.
    tab_to(&mut rt, "mc-category");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        menu_row(rt).as_deref() == Some(ANY_CATEGORY)
            && drawn(rt, "mc-category").expanded == Some(true)
    });
    key(&mut rt, Key::Down);
    let picked = menu_row(&rt).expect("a category row holds the keyboard");
    assert_ne!(picked, ANY_CATEGORY);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        rt.state.windows.first().menu.is_none()
            && view(&rt.state)
                .memories
                .key()
                .category
                .as_deref()
                .map(category_words)
                == Some(picked.clone())
    });
    until(&mut rt, |rt| {
        drawn(rt, "mc-category").label.as_deref() == Some(picked.as_str())
    });
    assert_eq!(focus(&rt).as_deref(), Some("mc-category"));

    // ↓ opens the menu too, and Esc closes it without a pick, handing the
    // keyboard back to the control.
    key(&mut rt, Key::Down);
    until(&mut rt, |rt| rt.state.windows.first().menu.is_some());
    key(&mut rt, Key::Escape);
    until(&mut rt, |rt| {
        rt.state.windows.first().menu.is_none() && focus(rt).as_deref() == Some("mc-category")
    });
    assert_eq!(
        view(&rt.state)
            .memories
            .key()
            .category
            .as_deref()
            .map(category_words),
        Some(picked)
    );
    assert!(runs.borrow().is_empty());
}

#[test]
fn magic_context_find_project_filters_the_menu_without_switching_while_typing() {
    let (mut rt, runs) = window();
    assert!(rect_of(&rt, "mc-destinations").is_none());
    projects(&mut rt);
    until(&mut rt, |rt| {
        rect_of(rt, "mc-project-pj-atlas").is_some() && rect_of(rt, "mc-project-pj-notes").is_some()
    });
    key(&mut rt, Key::Text("NoTeS".into()));
    until(&mut rt, |rt| {
        rect_of(rt, "mc-project-pj-atlas").is_none() && rect_of(rt, "mc-project-pj-notes").is_some()
    });
    assert_eq!(focus(&rt).as_deref(), Some(FIND));
    assert_eq!(view(&rt.state).destination, Destination::You);
    key(&mut rt, Key::Escape);
    until(&mut rt, |rt| rect_of(rt, "mc-project-pj-atlas").is_some());
    for row in ["mc-workspace-wk-studio", "mc-project-pj-atlas"] {
        key(&mut rt, Key::Down);
        assert_eq!(view(&rt.state).project_cursor.as_deref(), Some(row));
    }
    assert_eq!(view(&rt.state).destination, Destination::You);
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        view(&rt.state).project() == Some("pj-atlas") && focus(rt).as_deref() == Some(CHOOSE)
    });
    projects(&mut rt);
    key(&mut rt, Key::Text("not a real project".into()));
    key(&mut rt, Key::Enter);
    assert_eq!(view(&rt.state).project(), Some("pj-atlas"));
    assert_eq!(focus(&rt).as_deref(), Some(FIND));
    key(&mut rt, Key::Escape);
    key(&mut rt, Key::Escape);
    until(&mut rt, |rt| {
        focus(rt).as_deref() == Some(CHOOSE) && rect_of(rt, "mc-destinations").is_none()
    });
    assert!(view(&rt.state).left_sight.is_empty());
    assert!(runs.borrow().is_empty());
}

#[test]
fn magic_context_empty_projects_fold_opens_and_closes_from_the_keyboard() {
    let (mut rt, _) = window_replies(|op, params| {
        if op == Op::McMemoriesStats && params["owner"] == "pj-notes" {
            let body = source::recorded_call(op, &serde_json::json!({"owner": "pj-atlas"}))?;
            let mut reply: Value = serde_json::from_slice(&body).unwrap();
            reply["result"]["owner"] = "pj-notes".into();
            reply["result"]["total"] = 0.into();
            reply["result"]["by_category"] = serde_json::json!({});
            Some(reply.to_string().into_bytes())
        } else {
            source::recorded_call(op, params)
        }
    });
    const FOLD: &str = "mc-empty-projects";
    project(&mut rt);
    projects(&mut rt);
    assert!(rect_of(&rt, "mc-project-pj-notes").is_some());
    // The test window receives no updates for other projects.
    // Selecting the unknown project asks for its count directly.
    key(&mut rt, Key::Down);
    assert_eq!(
        view(&rt.state).project_cursor.as_deref(),
        Some("mc-project-pj-notes")
    );
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        view(&rt.state).project() == Some("pj-notes")
            && rt
                .state
                .data
                .magic_context
                .project_stats
                .get("pj-notes")
                .is_some_and(|s| s.total == 0)
    });
    projects(&mut rt);
    until(&mut rt, |rt| rect_of(rt, FOLD).is_some());
    assert!(labelled(&rt, "1 project with no memories").is_some());
    assert!(rect_of(&rt, "mc-project-pj-notes").is_none());
    assert!(rect_of(&rt, "mc-project-pj-atlas").is_some());

    assert_eq!(view(&rt.state).project_cursor.as_deref(), Some(FOLD));
    key(&mut rt, Key::Enter);
    assert!(
        view(&rt.state).show_empty_projects,
        "Return should expand the focused fold"
    );
    until(&mut rt, |rt| rect_of(rt, "mc-project-pj-notes").is_some());
    assert_eq!(focus(&rt).as_deref(), Some(FIND));
    assert_eq!(view(&rt.state).project_cursor.as_deref(), Some(FOLD));
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| rect_of(rt, "mc-project-pj-notes").is_none());
}

#[test]
fn magic_context_opened_memory_keeps_keyboard_on_the_list() {
    let (mut rt, runs) = window();
    project(&mut rt);
    tab_to(&mut rt, "mc-memory-2");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        rt.state
            .magic_context(crate::state::FIRST)
            .detail()
            .is_some()
            && rect_of(rt, "mc-says").is_some()
    });
    assert_eq!(focus(&rt).as_deref(), Some("mc-memory-2"));
    assert_eq!(view(&rt.state).open_id(), Some(2));
    // The memory's history starts closed: no revision is listed, and its
    // disclosure says so.
    assert!(rect_of(&rt, "mc-history-0").is_none());
    assert_eq!(drawn(&rt, "mc-history-toggle").expanded, Some(false));
    // Return on the disclosure lists the opened memory's revisions and
    // leaves the keyboard on it.
    tab_to(&mut rt, "mc-history-toggle");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| rect_of(rt, "mc-history-0").is_some());
    assert_eq!(drawn(&rt, "mc-history-toggle").expanded, Some(true));
    assert_eq!(view(&rt.state).history_open, Some(2));
    assert_eq!(focus(&rt).as_deref(), Some("mc-history-toggle"));
    assert!(rect_of(&rt, "mc-detail-Hold to delete").is_some());
    assert!(rect_of(&rt, "mc-detail-Archive").is_some());
    // A history opened for another memory lists nothing here.
    rt.update(|s, _| view_mut(s).history_open = Some(9_999));
    until(&mut rt, |rt| rect_of(rt, "mc-history-0").is_none());
    assert_eq!(drawn(&rt, "mc-history-toggle").expanded, Some(false));
    tab_to(&mut rt, "mc-edit-category");
    key(&mut rt, Key::Enter);
    // The menu has every category a memory can be put in, in the order
    // Magic Context lists them, and opens on the one this memory is in.
    until(&mut rt, |rt| {
        rt.state.windows.first().menu.is_some()
            && rt.elements().iter().any(|e| {
                e.focused
                    && e.path.contains("alfonso-menu")
                    && e.label.as_deref() == Some("Architecture")
            })
    });
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| rt.state.windows.first().menu.is_none());
    assert!(
        view(&rt.state).draft.as_ref().unwrap().category.is_none(),
        "choosing the current category leaves the selector available"
    );
    tab_to(&mut rt, "mc-memory-2");
    key(&mut rt, Key::Escape);
    until(&mut rt, |rt| rect_of(rt, "mc-detail").is_none());
    assert!(runs.borrow().is_empty());
}

/// Hold to delete acts only when held for its whole time: a press let go at
/// once sends nothing, and a held one sends one delete of the opened memory.
#[test]
fn magic_context_opened_memory_deletes_only_when_held() {
    use alfonso_core::magic_context::dispatch::HOLD;

    let (mut rt, runs) = window();
    project(&mut rt);
    tab_to(&mut rt, "mc-memory-2");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        rt.state
            .magic_context(crate::state::FIRST)
            .detail()
            .is_some()
            && rect_of(rt, "mc-says").is_some()
    });
    let enter = KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    let frames = (HOLD.as_secs_f32() * 60.).ceil() as usize;
    tab_to(&mut rt, "mc-detail-Hold to delete");
    rt.key(enter.clone());
    rt.frame(1. / 60.);
    rt.key_up(enter.clone());
    for _ in 0..frames + 30 {
        rt.frame(1. / 60.);
    }
    assert!(
        runs.borrow().is_empty(),
        "a press let go at once deletes nothing"
    );
    rt.key(enter.clone());
    for _ in 0..frames + 30 {
        rt.frame(1. / 60.);
    }
    rt.key_up(enter);
    until(&mut rt, |_| !runs.borrow().is_empty());
    for _ in 0..30 {
        rt.frame(1. / 60.);
    }
    let runs = runs.borrow();
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert!(
        runs[0]["id"]
            .as_str()
            .is_some_and(|id| id.contains("delete")),
        "{runs:?}"
    );
    assert_eq!(runs[0]["args"]["ids"], "2");
}

#[test]
fn magic_context_selected_range_archives_only_on_the_recorded_press() {
    let (mut rt, runs) = window();
    project(&mut rt);
    tab_to(&mut rt, "mc-memory-2");
    key(&mut rt, Key::Text(" ".into()));
    // Each kind here holds one memory, so every card stands in a row of its
    // own and Down reaches the next kind's.
    for _ in 0..2 {
        key_with(
            &mut rt,
            Key::Down,
            Mods {
                shift: true,
                ..Mods::default()
            },
        );
    }
    until(&mut rt, |rt| {
        view(&rt.state).memories.picked().len() == 3 && rect_of(rt, "mc-bulk-Archive").is_some()
    });
    assert_eq!(focus(&rt).as_deref(), Some("mc-memory-3"));
    assert!(runs.borrow().is_empty());
    tab_to(&mut rt, "mc-bulk-Archive");
    key(&mut rt, Key::Enter);
    until(&mut rt, |_| !runs.borrow().is_empty());
    let runs = runs.borrow();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["id"], "project_memory_archive");
    assert_eq!(runs[0]["args"]["ids"], "2,6,3");
}

/// The narrowest window has no line for the words and all three buttons: the
/// buttons go under the words, each whole.
#[test]
fn magic_context_pick_bar_keeps_every_button_and_its_words_whole() {
    for size in [(980., 640.), (1440., 900.)] {
        let mut rt = crate::screen_tests::window_of(size);
        rt.update(|s, _| crate::source::magic_context::scene(s, "selected"));
        until(&mut rt, |rt| rect_of(rt, "mc-bulk-Archive").is_some());
        let bar = rect_of(&rt, "mc-selection").unwrap();
        let right = bar[0] + bar[2];
        let texts = rt.elements();
        let mut drawn: Vec<(&str, [f32; 4])> = Vec::new();
        for words in [
            "3 picked",
            "Up to 200 at once",
            "Archive",
            "Hold to delete",
            "Clear",
        ] {
            let one = texts
                .iter()
                .find(|element| element.text.as_deref() == Some(words) && !element.exiting)
                .unwrap_or_else(|| panic!("{size:?}: {words:?} is drawn"));
            let [x, _, w, _] = one.rect;
            assert!(!one.text_cut && w > 20., "{size:?}: {words:?} is {w} wide");
            assert!(x + w <= right, "{size:?}: {words:?} stays in the bar");
            for (other, [left, top, width, height]) in &drawn {
                let [x, y, w, h] = one.rect;
                assert!(
                    x >= left + width || left >= &(x + w) || y >= top + height || top >= &(y + h),
                    "{size:?}: {words:?} is drawn over {other:?}"
                );
            }
            drawn.push((words, one.rect));
        }
        let [_, _, _, count] = drawn[0].1;
        let [_, _, _, hint] = drawn[1].1;
        assert!(hint <= count + 2., "{size:?}: the hint is on one line");
    }
}

/// The memories of the first kind the list shows, in reading order.
fn first_kind(s: &App) -> Vec<u64> {
    use crate::state::magic_context::Line;
    s.magic_context(crate::state::FIRST)
        .lines()
        .iter()
        .skip(1)
        .map_while(|line| match line {
            Line::Memory(_, _, id) => Some(*id),
            _ => None,
        })
        .collect()
}

fn card_key(id: u64) -> String {
    format!("mc-memory-{id}")
}

/// The memories scene with five memories in its first kind, copies of the
/// one it has with ids 100 to 104, one under another. The keyboard is on
/// the first.
fn five_in_the_first_kind(size: (f32, f32)) -> Runtime<App> {
    use alfonso_core::{
        magic_context::memories::PageStep,
        wire::memories::{Memory, MemoryPage},
    };

    let mut rt = window_of(size);
    rt.window_focus(true);
    rt.update(|s, _| {
        source::scene(s, "memories");
        let held = &mut *s.data.magic_context;
        let view = &s.windows.first().magic;
        let category = Some("swe:architecture");
        let sample = view
            .memories
            .page(&held.pages, category)
            .unwrap()
            .rows()
            .unwrap()[0]
            .clone();
        let memories = (100..105)
            .map(|id| Memory {
                id,
                ..sample.clone()
            })
            .collect();
        let owner = view.destination.owner();
        let asked = view
            .memories
            .begin_page(&mut held.pages, category, PageStep::Refresh)
            .unwrap();
        assert!(held.pages.apply_page(
            &asked,
            Ok(MemoryPage {
                owner: owner.owner.unwrap(),
                level: owner.level,
                memories,
                next: None,
            })
        ));
    });
    until(&mut rt, |rt| rect_of(rt, "mc-memory-104").is_some());
    assert_eq!(first_kind(&rt.state), [100, 101, 102, 103, 104]);
    tab_to(&mut rt, "mc-memory-100");
    rt
}

#[test]
fn magic_context_arrows_move_among_cards_by_where_they_stand() {
    let mut rt = five_in_the_first_kind((1440., 900.));
    let rects: Vec<_> = (100..105)
        .map(|id| rect_of(&rt, &card_key(id)).unwrap())
        .collect();
    // However wide the list, the memories stand one under another, each
    // as wide as the others and 90 points below the one above.
    for pair in rects.windows(2) {
        let (above, below) = (pair[0], pair[1]);
        assert!(
            (below[0] - above[0]).abs() < 1.
                && (below[2] - above[2]).abs() < 1.
                && (below[1] - above[1] - 90.).abs() < 1.,
            "one memory to a row, 90 points apart: {above:?}, {below:?}"
        );
    }
    // 100
    // 101
    // 102
    // 103
    // 104
    for (arrow, to) in [
        (Key::Right, 100),
        (Key::Down, 101),
        (Key::Down, 102),
        (Key::Left, 102),
        (Key::Down, 103),
        (Key::Down, 104),
        (Key::Up, 103),
        (Key::Right, 103),
        (Key::Up, 102),
        (Key::Up, 101),
        (Key::Up, 100),
        (Key::Up, 100),
    ] {
        key(&mut rt, arrow.clone());
        let wanted = card_key(to);
        until(&mut rt, |rt| focus(rt).as_deref() == Some(wanted.as_str()));
        assert_eq!(view(&rt.state).row_focus, Some(to), "after {arrow:?}");
    }
    assert!(view(&rt.state).memories.picked().is_empty());
    // A range runs in reading order, down the column and back.
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Text(" ".into()));
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    for _ in 0..2 {
        key_with(&mut rt, Key::Down, shift);
    }
    until(&mut rt, |rt| focus(rt).as_deref() == Some("mc-memory-103"));
    assert_eq!(view(&rt.state).memories.picked(), [101, 102, 103]);
    key_with(&mut rt, Key::Up, shift);
    until(&mut rt, |rt| focus(rt).as_deref() == Some("mc-memory-102"));
    assert_eq!(view(&rt.state).memories.picked(), [101, 102]);
    assert!(view(&rt.state).open_id().is_none());
}

#[test]
fn magic_context_memories_stand_in_one_column_when_the_list_is_narrow() {
    use alfonso_core::magic_context::cards::TWO_COLUMNS_FROM;

    let mut rt = five_in_the_first_kind((960., 900.));
    let list = rect_of(&rt, "mc-memories").unwrap();
    assert!(
        list[2] < TWO_COLUMNS_FROM,
        "the window leaves the list narrow: {list:?}"
    );
    let rects: Vec<_> = (100..105)
        .map(|id| rect_of(&rt, &card_key(id)).unwrap())
        .collect();
    for pair in rects.windows(2) {
        let (above, below) = (pair[0], pair[1]);
        assert!(
            (above[0] - (list[0] + 8.)).abs() < 1.
                && (above[2] - (list[2] - 16.)).abs() < 1.
                && (below[0] - above[0]).abs() < 1.
                && (below[1] - above[1] - 90.).abs() < 1.,
            "one memory to a row, the list's width inside its margins, 90 points apart: \
             {above:?}, {below:?}, list {list:?}"
        );
    }
    // With one memory to a row, left and right have nowhere to go.
    for arrow in [Key::Right, Key::Left] {
        key(&mut rt, arrow);
        assert_eq!(focus(&rt).as_deref(), Some("mc-memory-100"));
    }
    key(&mut rt, Key::Down);
    until(&mut rt, |rt| focus(rt).as_deref() == Some("mc-memory-101"));
    assert!(view(&rt.state).open_id().is_none());
}

/// However long a memory's words, the list shows two lines of them, cut
/// with an ellipsis, and its place keeps its height. The opened memory's
/// place takes the picked wash; the others take none.
#[test]
fn magic_context_long_memories_keep_two_lines_in_the_list() {
    let mut rt = window_of((960., 900.));
    rt.update(|s, _| source::scene(s, "story-memories"));
    until(&mut rt, |rt| rect_of(rt, "mc-memory-3").is_some());
    let words_of = |rt: &Runtime<App>, id: u64| {
        let place = format!("/{}/", card_key(id));
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting && e.text.is_some() && e.path.contains(&place))
            .max_by(|a, b| a.rect[3].total_cmp(&b.rect[3]))
            .unwrap()
    };
    for id in [1, 2, 3] {
        let place = rect_of(&rt, &card_key(id)).unwrap();
        let words = words_of(&rt, id);
        assert!(
            (place[3] - 88.).abs() < 1. && (words.rect[3] - 36.).abs() < 1.,
            "memory {id} keeps two lines in an 88-point place: words {:?}, place {place:?}",
            words.rect
        );
        assert!(
            words.text_cut && words.text.as_deref().is_some_and(|text| text.len() > 150),
            "memory {id}'s long words are cut short: {:?}",
            words.text
        );
    }
    rt.update(|s, _| {
        let held = &s.data.magic_context;
        s.windows.first_mut().magic.open(2, held);
    });
    let wash = rt.state.palette.picked_wash;
    until(&mut rt, |rt| drawn(rt, "mc-memory-2").fill == wash);
    for id in [1, 3] {
        assert_ne!(drawn(&rt, &card_key(id)).fill, wash, "memory {id}");
    }
    assert_eq!(
        drawn(&rt, "mc-memory-2").label.as_deref(),
        Some(&*format!("{}, opened", words_of(&rt, 2).text.unwrap()))
    );
}

#[test]
fn magic_context_you_dismisses_one_observation_with_a_recorded_press() {
    let (mut rt, runs) = window();
    tab_to(&mut rt, CHOOSE);
    assert_eq!(focus(&rt).as_deref(), Some(CHOOSE));
    assert_eq!(view(&rt.state).destination, Destination::You);
    assert!(rt.elements().iter().any(|e| e.label.as_deref()
        == Some("Keep, choose a category first")
        && !e.focusable
        && !e.exiting));
    assert!(rect_of(&rt, "mc-noticed-3").is_some());
    assert!(runs.borrow().is_empty());
    tab_to(&mut rt, "mc-observation-Dismiss-3");
    key(&mut rt, Key::Enter);
    until(&mut rt, |_| !runs.borrow().is_empty());
    let runs = runs.borrow();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["id"], "observation_dismiss");
    assert_eq!(runs[0]["args"]["ids"], "3");
}

/// The words drawn inside the control keyed `key` that read `words`.
fn words_inside(rt: &Runtime<App>, key: &str, words: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.text.as_deref() == Some(words)
                && e.path.split('/').any(|part| part == key)
        })
        .unwrap_or_else(|| panic!("no {words:?} inside {key}"))
}

/// The History row ends with when the opened memory's words last changed,
/// in the date helper's words and whole. A memory whose words never changed
/// says nothing there, however recently it was updated or seen.
#[test]
fn magic_context_history_says_when_the_words_last_changed() {
    const HOUR: i64 = 3_600_000;
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| {
        source::scene(s, "opened");
        let now = s.model.now;
        let memory = &mut s.data.magic_context.details.get_mut(&2).unwrap().memory;
        memory.text_changed_at = Some(now - 30 * HOUR);
    });
    let caption = |rt: &Runtime<App>| {
        rt.elements().into_iter().find(|e| {
            !e.exiting
                && e.text
                    .as_deref()
                    .is_some_and(|words| words.starts_with("Last changed"))
        })
    };
    until(&mut rt, |rt| {
        caption(rt).is_some() && rect_of(rt, "mc-history-toggle").is_some()
    });
    let words = caption(&rt).unwrap();
    assert_eq!(words.text.as_deref(), Some("Last changed yesterday"));
    assert!(!words.text_cut, "the date is never cut: {:?}", words.rect);
    let toggle = drawn(&rt, "mc-history-toggle");
    assert_eq!(toggle.label.as_deref(), Some("History"));
    let says = rect_of(&rt, "mc-says").unwrap();
    let (end, middle) = (
        words.rect[0] + words.rect[2],
        words.rect[1] + words.rect[3] / 2.,
    );
    assert!(
        end <= says[0] + says[2] + 12.5 && end > toggle.rect[0] + toggle.rect[2],
        "the date stands at the row's end, within the fields' width: {:?}, words box {says:?}",
        words.rect
    );
    assert!(
        (middle - (toggle.rect[1] + toggle.rect[3] / 2.)).abs() < 1.,
        "the date shares the History row's middle: {:?}, {:?}",
        words.rect,
        toggle.rect
    );
    rt.update(|s, _| {
        let now = s.model.now;
        let memory = &mut s.data.magic_context.details.get_mut(&2).unwrap().memory;
        memory.text_changed_at = None;
        memory.updated_at = now - HOUR;
        memory.last_seen_at = now - HOUR;
    });
    until(&mut rt, |rt| caption(rt).is_none());
    assert_eq!(
        drawn(&rt, "mc-history-toggle").label.as_deref(),
        Some("History")
    );
}

/// A kind's name of any length: the pickers that show it wrap it onto more
/// lines and grow, never cutting it or pushing aside what stands beside
/// them, and a kind's heading cuts it short on its one line.
#[test]
fn magic_context_long_category_names_wrap_in_pickers_and_cut_in_headings() {
    use crate::ui::scale::{CONTROL_REGULAR, CONTROL_SMALL};
    use alfonso_core::magic_context::category_words;

    const LONG: &str =
        "swe:an-uncommonly-long-kind-of-memory-whose-name-runs-well-past-the-width-of-any-picker";
    let name = category_words(LONG);
    let mut rt = window_of((960., 900.));
    rt.update(|s, _| {
        source::scene(s, "opened");
        let project = s.windows.first().magic.project().unwrap().to_owned();
        let held = &mut *s.data.magic_context;
        let stats = held.project_stats.get_mut(&project).unwrap();
        let count = stats.by_category.values().next().unwrap().clone();
        stats.by_category.insert(LONG.into(), count);
        held.details.get_mut(&2).unwrap().memory.category = LONG.into();
        s.change_magic(crate::state::FIRST, |view, pages| {
            let status = view.memories.key().status;
            view.filter(status, Some(LONG.into()), pages);
        });
    });
    let heading_key = format!("mc-category-{LONG}");
    until(&mut rt, |rt| {
        rect_of(rt, &heading_key).is_some() && rect_of(rt, "mc-edit-category").is_some()
    });
    let filter = drawn(&rt, "mc-category");
    let status = drawn(&rt, "mc-memory-status");
    assert!(
        filter.rect[3] > CONTROL_REGULAR + 1.
            && filter.rect[0] + filter.rect[2] <= status.rect[0]
            && (status.rect[3] - CONTROL_REGULAR).abs() < 0.5
            && (status.rect[1] - filter.rect[1]).abs() < 0.5,
        "the kinds picker grows under the long name and the status picker keeps its place: \
         {:?}, {:?}",
        filter.rect,
        status.rect
    );
    let edit = drawn(&rt, "mc-edit-category");
    let importance = rect_of(&rt, "mc-importance").unwrap();
    assert!(
        edit.rect[3] > CONTROL_REGULAR + 1. && edit.rect[0] + edit.rect[2] <= importance[0],
        "the opened memory's kind picker grows and leaves the importance field its room: \
         {:?}, {importance:?}",
        edit.rect
    );
    for key in ["mc-category", "mc-edit-category"] {
        let words = words_inside(&rt, key, &name);
        assert!(
            !words.text_cut,
            "{key} shows the whole name: {:?}",
            words.rect
        );
    }
    let heading = drawn(&rt, &heading_key);
    let list = rect_of(&rt, "mc-memories").unwrap();
    let words = words_inside(&rt, &heading_key, &name);
    assert!(
        (heading.rect[3] - CONTROL_SMALL).abs() < 0.5
            && words.text_cut
            && words.rect[0] + words.rect[2] <= list[0] + list[2],
        "the heading cuts the long name on one line: heading {:?}, words {:?}, list {list:?}",
        heading.rect,
        words.rect
    );

    // A noticed memory's kind picker grows beside its buttons the same way.
    let mut rt = window_of((960., 900.));
    rt.update(|s, _| {
        source::scene(s, "you");
        let id = s.data.magic_context.observations.as_ref().unwrap()[0].id;
        s.windows.first_mut().magic.keep_in.insert(id, LONG.into());
    });
    let id = rt.state.data.magic_context.observations.as_ref().unwrap()[0].id;
    let picker_key = format!("mc-keep-in-{id}");
    until(&mut rt, |rt| rect_of(rt, &picker_key).is_some());
    let picker = drawn(&rt, &picker_key);
    let words = words_inside(&rt, &picker_key, &name);
    assert!(
        picker.rect[3] > CONTROL_REGULAR + 1. && !words.text_cut,
        "the noticed memory's kind picker grows under the whole name: {:?}",
        picker.rect
    );
    for action in ["Dismiss", "Keep"] {
        let button = drawn(&rt, &format!("mc-observation-{action}-{id}")).rect;
        assert!(
            button[0] >= picker.rect[0] + picker.rect[2]
                || button[1] >= picker.rect[1] + picker.rect[3],
            "{action} stands clear of the picker: {button:?}, {:?}",
            picker.rect
        );
    }
}
