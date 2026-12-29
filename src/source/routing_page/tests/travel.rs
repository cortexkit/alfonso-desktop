//! How the page's reads and the person's changes go out, and what the
//! connection, the watches and the windows do to them.

use alfonso_core::panes::settings::routing_page::draft::{Slider, Unused};
use alfonso_core::wire::settings::{EditAction, WatchEvent};

use super::*;
use crate::source::{settings_reads, settings_waiting};

fn row_changed(module: &str) -> WatchEvent {
    WatchEvent::Change {
        module_id: module.into(),
        project_id: None,
        workspace_id: None,
        approved_generation: None,
        active_generation: None,
        status: rows(true).modules[0].status.clone(),
        status_reason: None,
        schema_digest: Some("served".into()),
        pending_plan: None,
        file_error: None,
        view_problems: None,
    }
}

#[test]
fn a_change_goes_out_whole_and_the_next_one_with_its_edits() {
    let (mut s, window) = opened();
    let base = sample(PAGE)["base"].clone();
    assert!(presses::press(&mut s, window, &never(), By::Press));
    let (first, query) = page_asked(calls(&mut s));
    assert_eq!(
        query,
        json!({"base": base, "edits": [], "change": {
            "kind": "rule", "target": {"model": "openai/gpt-6.1-terra"},
            "task": DELEGATED, "state": "never"
        }})
    );
    // The next press waits for that reply.
    assert!(presses::press(&mut s, window, &best_effort(), By::Press));
    assert_eq!(sent(&mut s), []);
    let changed = sample(PAGE_CHANGE);
    answer_page(&mut s, first, &changed);
    let (second, query) = page_asked(sent(&mut s));
    assert_eq!(
        query,
        json!({"base": base, "edits": changed["edits"], "change": {
            "kind": "below_bar", "task": DELEGATED, "action": "best_effort"
        }})
    );
    // A failure keeps the page, and Try again sends the same once more.
    fail_page(&mut s, second, Failure::Unreachable);
    assert_eq!(sent(&mut s), []);
    assert_eq!(draft(&s).off(), Some(Off::Failed(second)));
    presses::try_again(&mut s, window, second);
    assert_eq!(page_asked(calls(&mut s)).1, query);
}

/// A minute after the last request, and not before. The window at rest is
/// woken for it once.
#[test]
fn the_page_in_sight_is_read_again_once_a_minute() {
    let (mut s, window) = opened();
    let due = |s: &App| s.data.routing_page.refresh_in(now(s));
    assert_eq!(due(&s), Some(REFRESH));
    later(&mut s, 59);
    assert_eq!(sent(&mut s), []);
    assert_eq!(due(&s), Some(Duration::from_secs(1)));
    later(&mut s, 1);
    let (id, query) = page_asked(sent(&mut s));
    assert_eq!(query, json!({}));
    answer_page(&mut s, id, &sample(PAGE));
    assert_eq!(due(&s), Some(REFRESH));

    look(&mut s, window, None);
    later(&mut s, 120);
    assert_eq!(sent(&mut s), []);
    assert_eq!(due(&s), None, "nothing wakes a window without the page");
}

#[test]
fn the_page_is_read_again_when_it_comes_into_sight() {
    let (mut s, window) = opened();
    look(&mut s, window, None);
    assert_eq!(sent(&mut s), []);
    look(&mut s, window, Some(Sight::default()));
    let (id, _) = page_asked(sent(&mut s));
    answer_page(&mut s, id, &sample(PAGE));

    // One more window, while the first one leaves the page: as many windows
    // show it as before.
    let other = another_window(&mut s);
    look(&mut s, other, Some(Sight::default()));
    look(&mut s, window, None);
    page_asked(sent(&mut s));
}

/// Both watches that Settings follows tell the page, about its own module
/// and after they start over.
#[test]
fn a_watch_makes_the_page_due_for_its_own_module_only() {
    type Watch = fn(&mut Data, WatchEvent);
    for take_watch in [settings_reads::take_watch, settings_waiting::take_watch] as [Watch; 2] {
        let (mut s, _) = opened();
        take_watch(&mut s.data, row_changed("spending"));
        assert_eq!(sent(&mut s), []);
        for event in [row_changed("striatum"), WatchEvent::Resync(rows(true))] {
            take_watch(&mut s.data, event);
            let (id, query) = page_asked(sent(&mut s));
            assert_eq!(query, json!({}));
            answer_page(&mut s, id, &sample(PAGE));
            assert_eq!(sent(&mut s), []);
        }
    }

    // With a draft it is the draft that is asked for.
    let (mut s, _) = drafted();
    settings_waiting::take_watch(&mut s.data, row_changed("striatum"));
    assert_eq!(page_asked(sent(&mut s)).1, draft_of(&sample(PAGE_CHANGE)));
}

/// The client connects again by itself and stays the same object, so the
/// app hears of the drop and the return together, before any poll.
#[test]
fn a_connection_that_came_back_is_another_one() {
    let (mut s, window) = opened();
    assert!(presses::press(&mut s, window, &never(), By::Press));
    let (old, _) = page_asked(calls(&mut s));
    let stood = draft(&s).page().cloned().unwrap();
    connection_reported(&mut s.data, ConnectionState::Dropped);
    connect(&mut s, 2);
    let (new, query) = page_asked(sent(&mut s));
    assert_eq!(query, json!({}), "the page is read from the start");
    assert_eq!(draft(&s).unused(), Some(Unused::LinkChanged));

    // The page as last read stands meanwhile, and the reply over the old
    // connection changes nothing.
    answer_page(&mut s, old, &sample(PAGE_CHANGE));
    assert!(Arc::ptr_eq(draft(&s).page().unwrap(), &stood));
    assert_eq!(sent(&mut s), []);
    answer_page(&mut s, new, &sample(PAGE));
    assert!(draft(&s).page().is_some());

    // A report of the same connection isn't a new one.
    connection_reported(&mut s.data, ConnectionState::Restored { epoch: 2 });
    s.data.apply_module_names(names(vec![both()]));
    assert_eq!(sent(&mut s), []);
    assert!(draft(&s).page().is_some());
}

/// A press held or a slider dragged in a window that goes would hold back
/// every other request for good.
#[test]
fn a_window_that_goes_takes_its_press_and_its_drag_along() {
    let (mut s, window) = opened();
    let other = another_window(&mut s);
    look(&mut s, other, Some(Sight::default()));
    let (id, _) = page_asked(sent(&mut s));
    answer_page(&mut s, id, &sample(PAGE));

    assert!(presses::hold(&mut s, other, &never()).is_some());
    let drag = presses::start_drag(&mut s, other, Slider::QualityScale).unwrap();
    presses::drag_to(&mut s, other, drag, Number::from(2000));
    let (first, query) = page_asked(calls(&mut s));
    assert_eq!(query["change"]["top_score"], json!(2000));
    presses::drag_to(&mut s, other, drag, Number::from(2100));
    assert!(presses::press(&mut s, window, &never(), By::Press));

    s.windows.remove(other);
    assert_eq!(sent(&mut s), []);
    answer_page(&mut s, first, &sample(PAGE));
    // What the drag did is taken back, and then the other window's press
    // goes.
    let base = sample(PAGE)["base"].clone();
    let (undone, query) = page_asked(sent(&mut s));
    assert_eq!(query, json!({"base": base, "edits": []}));
    answer_page(&mut s, undone, &sample(PAGE));
    let (_, query) = page_asked(sent(&mut s));
    assert_eq!(query["change"]["kind"], json!("rule"));
}

#[test]
fn a_drags_last_value_stays_and_escape_takes_all_of_it_back() {
    let (mut s, window) = opened();
    let drag = presses::start_drag(&mut s, window, Slider::QualityScale).unwrap();
    presses::drag_to(&mut s, window, drag, Number::from(2000));
    let (first, _) = page_asked(calls(&mut s));
    presses::end_drag(&mut s, window, drag, Number::from(2189));
    assert_eq!(calls(&mut s), []);
    answer_page(&mut s, first, &sample(PAGE_CHANGE));
    let (last, query) = page_asked(sent(&mut s));
    assert_eq!(
        query["change"],
        json!({"kind": "quality_scale", "top_score": 2189})
    );
    answer_page(&mut s, last, &sample(PAGE_CHANGE));

    let drag = presses::start_drag(&mut s, window, Slider::QualityScale).unwrap();
    presses::drag_to(&mut s, window, drag, Number::from(2100));
    let (first, _) = page_asked(calls(&mut s));
    presses::undo_drag(&mut s, window, drag);
    answer_page(&mut s, first, &sample(PAGE));
    assert_eq!(
        page_asked(sent(&mut s)).1,
        draft_of(&sample(PAGE_CHANGE)),
        "the draft from before the drag is asked for"
    );
}

/// A model keeps its colour from the reply that first gives it work, and
/// all of them go with the page.
#[test]
fn models_keep_their_colours_while_the_page_is_open() {
    let (mut s, window) = opened();
    let colour = |s: &App, model: &str| s.data.routing_page.colours().of(model);
    let before = colour(&s, "openai/gpt-6.2-sol");
    assert_ne!(before, Colour::Grey);
    change(&mut s, window);
    assert_eq!(colour(&s, "openai/gpt-6.2-sol"), before);
    presses::discard(&mut s, window);
    s.data.apply_module_names(names(Vec::new()));
    travel(&mut s);
    assert_eq!(colour(&s, "openai/gpt-6.2-sol"), Colour::Grey);
}

#[test]
fn a_held_press_is_sent_on_release_and_only_for_what_it_was_made_on() {
    let (mut s, window) = opened();
    let held = presses::hold(&mut s, window, &never()).unwrap();
    assert_eq!(sent(&mut s), []);
    assert!(presses::release(&mut s, window, held, &never()));
    let (id, _) = page_asked(calls(&mut s));
    answer_page(&mut s, id, &sample(PAGE));

    let held = presses::hold(&mut s, window, &never()).unwrap();
    assert!(!presses::release(&mut s, window, held, &best_effort()));
    let held = presses::hold(&mut s, window, &never()).unwrap();
    presses::let_go(&mut s, window, held);
    assert!(!presses::release(&mut s, window, held, &never()));
    assert_eq!(sent(&mut s), []);
}

/// The Advanced tab changes the same settings in a draft of its own. While
/// that one holds anything, no press here counts, and Discard empties only
/// this page's draft.
#[test]
fn a_draft_in_advanced_keeps_every_press_out() {
    let (mut s, window) = opened();
    saves::settings_read(&mut s);
    let (key, strategy) = (key(), EditAction::Set(json!("sticky")));
    let staged = s
        .data
        .settings
        .draft_forms(&key)
        .is_some_and(|mut forms| forms.stage(saves::STRATEGY, strategy));
    assert!(staged);
    assert!(presses::advanced_in_use(&s.data));
    assert!(!presses::press(&mut s, window, &never(), By::Press));
    assert_eq!(presses::hold(&mut s, window, &never()), None);
    let slider = Slider::QualityScale;
    assert_eq!(presses::start_drag(&mut s, window, slider), None);
    assert_eq!(calls(&mut s), []);

    s.data.settings.drafts.clear();
    assert!(!presses::advanced_in_use(&s.data));
    assert!(presses::press(&mut s, window, &never(), By::Press));
    presses::discard(&mut s, window);
    assert!(!draft(&s).holds_change());
}

/// A read for a page no window shows, or in a window that doesn't show it,
/// would come from a press left over from before.
#[test]
fn a_press_counts_only_in_a_window_that_shows_the_page() {
    let (mut s, _) = opened();
    let other = another_window(&mut s);
    assert!(!presses::press(&mut s, other, &never(), By::Press));
    assert_eq!(calls(&mut s), []);
}
