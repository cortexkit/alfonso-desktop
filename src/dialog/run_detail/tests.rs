//! A Runs execution's detail as a window shows it, over Spending
//! Tracker's recorded replies. The test stands in for the connection: it
//! takes each detail read the window would send and answers it with the
//! recording made for it, late, or not at all.

use alfonso_core::analytics::runs::detail as rules;
use alfonso_core::analytics::runs::{list, live};
use alfonso_core::wire::runs::v2::{
    Detail, DetailPages, DetailRequest, DetailTicket, Failure, Refusal,
};
use rune::runtime::ElementInfo;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{CALLS_KEY, TITLE_KEY, TRY_AGAIN_KEY, call_key};
use crate::dialog::Dialog;
use crate::panes::analytics::runs_scenes::{
    self, MASON_RANGE, PAID_FIRST, PAID_NEXT, RECORDED, detail_key, recorded_list,
};
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::source::runs_tab;
use crate::state::{App, FIRST, WindowId};
use crate::views::Component;

const SIZE: (f32, f32) = (1280., 800.);

type DetailRead = (WindowId, DetailTicket, DetailRequest);

fn pane_id(rt: &Runtime<App>) -> u64 {
    rt.state
        .view_of(FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == Component::Analytics)
        .expect("Analytics is shown")
        .0
}

/// The Runs tab listing the recorded executions `details`, with the
/// keyboard in the list.
fn listed(details: &'static [&'static [u8]]) -> (Runtime<App>, u64) {
    let mut rt = window_of(SIZE);
    rt.update(move |s, _| runs_scenes::recorded_runs(s, details));
    settle(&mut rt, 4);
    let pane = pane_id(&rt);
    rt.update(move |_, tx| tx.focus(crate::holder::pane_key(pane), false));
    settle(&mut rt, 2);
    (rt, pane)
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

/// Selects the execution `body` is about, as a press on its row does.
fn select(rt: &mut Runtime<App>, body: &[u8]) {
    let key = detail_key(body);
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        runs_tab::edit(s, window, |runs| runs.select(key));
    });
    settle(rt, 2);
}

/// Selects the execution `body` is about and opens its detail with Return.
fn open(rt: &mut Runtime<App>, body: &[u8]) {
    select(rt, body);
    press(rt, Key::Enter);
    assert!(open_dialog(rt), "Return opened the detail");
}

fn open_dialog(rt: &Runtime<App>) -> bool {
    matches!(
        &*rt.state.windows.get(FIRST).dialog,
        Some(Dialog::RunDetail(_))
    )
}

fn pages(rt: &Runtime<App>) -> Option<&DetailPages> {
    runs_tab::window(&rt.state, rt.state.windows.first_id()).and_then(live::Window::detail)
}

fn calls(rt: &Runtime<App>) -> usize {
    pages(rt)
        .and_then(DetailPages::detail)
        .map_or(0, |detail| detail.items.len())
}

/// The detail reads the window would send now.
fn reads(rt: &mut Runtime<App>) -> Vec<DetailRead> {
    let mut taken = Vec::new();
    rt.update(|s, _| taken = runs_tab::take_detail_reads(s));
    taken
}

fn one_read(rt: &mut Runtime<App>) -> DetailRead {
    let mut taken = reads(rt);
    assert_eq!(taken.len(), 1, "one detail read at a time");
    taken.remove(0)
}

/// Answers `read` with `body`.
fn answer(rt: &mut Runtime<App>, read: DetailRead, body: &[u8]) {
    let (window, ticket, request) = read;
    let reply = Detail::decode(body, &request.key, request.range);
    deliver(rt, window, ticket, reply);
}

fn deliver(
    rt: &mut Runtime<App>,
    window: WindowId,
    ticket: DetailTicket,
    reply: Result<Detail, Failure>,
) {
    rt.update(move |s, _| runs_tab::answer_detail(s, window, ticket, reply));
    settle(rt, 3);
}

fn live_elements(rt: &Runtime<App>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    live_elements(rt)
        .iter()
        .any(|e| e.text.as_deref() == Some(words))
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    live_elements(rt)
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

/// Presses the control keyed `key`.
fn press_on(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is shown"));
    click(rt, rect);
    settle(rt, 3);
}

/// A recorded detail reply changed by `edit`, as a constructed case.
fn changed(body: &[u8], edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut reply: Value = serde_json::from_slice(body).unwrap();
    edit(&mut reply["result"]);
    serde_json::to_vec(&reply).unwrap()
}

fn cursor_of(body: &[u8]) -> Value {
    let reply: Value = serde_json::from_slice(body).unwrap();
    reply["result"]["next"].clone()
}

#[test]
fn return_opens_the_selected_runs_detail_and_escape_gives_the_keyboard_back_to_its_row() {
    let (mut rt, pane) = listed(&[PAID_FIRST, MASON_RANGE]);
    assert!(
        reads(&mut rt).is_empty(),
        "nothing is read for a detail unasked"
    );
    // Without a selection, Return opens nothing.
    press(&mut rt, Key::Enter);
    assert!(!open_dialog(&rt));
    open(&mut rt, PAID_FIRST);
    assert_eq!(focused(&rt).as_deref(), Some(TITLE_KEY));
    let (_, _, request) = one_read(&mut rt);
    let listing_range = runs_tab::window(&rt.state, rt.state.windows.first_id())
        .and_then(live::Window::listing)
        .map(|listing| listing.scope().query.range);
    assert_eq!(listing_range, Some(RECORDED));
    // The first read names the execution's exact key and the list's range.
    assert_eq!(request.key, detail_key(PAID_FIRST));
    assert_eq!(request.range, Some(RECORDED));
    assert_eq!(request.after, None);
    // The summary draws from the list's row before the read answers.
    assert!(shows(&rt, rules::FULL_RUN));
    assert!(shows(&rt, rules::READING));

    press(&mut rt, Key::Escape);
    assert!(!open_dialog(&rt));
    assert!(
        pages(&rt).is_none(),
        "the window stopped reading the detail"
    );
    assert_eq!(
        focused(&rt),
        Some(crate::holder::pane_key(pane)),
        "the list takes the keyboard back, on its selection"
    );
    let selected = runs_tab::window(&rt.state, rt.state.windows.first_id())
        .and_then(live::Window::listing)
        .and_then(|listing| listing.selected().cloned());
    assert_eq!(selected, Some(detail_key(PAID_FIRST)));
}

#[test]
fn a_press_on_a_row_selects_it_and_opens_its_detail_whether_or_not_it_was_selected() {
    let (mut rt, pane) = listed(&[PAID_FIRST, MASON_RANGE]);
    let row = |rt: &Runtime<App>, body: &[u8]| {
        let key = crate::panes::analytics::runs::run_key(pane, &detail_key(body));
        rect_of(rt, &key)
            .or_else(|| rect_of(rt, &format!("{key}-row")))
            .expect("the row")
    };
    let selected = |rt: &Runtime<App>| {
        runs_tab::window(&rt.state, rt.state.windows.first_id())
            .and_then(live::Window::listing)
            .and_then(|listing| listing.selected().cloned())
    };
    assert_eq!(selected(&rt), None);
    let rect = row(&rt, MASON_RANGE);
    click(&mut rt, rect);
    settle(&mut rt, 3);
    assert!(open_dialog(&rt), "one press opens an unselected row");
    assert_eq!(selected(&rt), Some(detail_key(MASON_RANGE)));
    let (_, _, request) = one_read(&mut rt);
    assert_eq!(request.key, detail_key(MASON_RANGE));
    press(&mut rt, Key::Escape);
    assert_eq!(focused(&rt), Some(crate::holder::pane_key(pane)));

    // The row is selected now; one press opens it again, read once.
    let rect = row(&rt, MASON_RANGE);
    click(&mut rt, rect);
    settle(&mut rt, 3);
    assert!(open_dialog(&rt));
    let (_, _, request) = one_read(&mut rt);
    assert_eq!(request.key, detail_key(MASON_RANGE));
    assert!(reads(&mut rt).is_empty());
}

#[test]
fn two_pages_of_calls_are_read_only_while_shown_with_the_last_in_sight() {
    let (mut rt, _) = listed(&[PAID_FIRST, MASON_RANGE]);
    open(&mut rt, PAID_FIRST);
    let first = one_read(&mut rt);
    answer(&mut rt, first, PAID_FIRST);
    assert_eq!(calls(&rt), 1);
    assert!(shows(&rt, rules::SHOW_CALLS));
    // The summary needs no page of calls: nothing more is read until the
    // calls show.
    assert!(reads(&mut rt).is_empty());
    assert!(rect_of(&rt, &call_key(0)).is_none());

    press_on(&mut rt, CALLS_KEY);
    assert!(shows(&rt, rules::HIDE_CALLS));
    assert!(
        rect_of(&rt, &call_key(0)).is_some(),
        "the loaded call shows"
    );
    // Its end is in sight, so the next page is read once, with the cursor
    // the first page gave, for the same key and range.
    let next = one_read(&mut rt);
    assert_eq!(next.2.key, detail_key(PAID_FIRST));
    assert_eq!(next.2.range, Some(RECORDED));
    assert_eq!(next.2.params().unwrap()["after"], cursor_of(PAID_FIRST));
    assert!(reads(&mut rt).is_empty(), "no double request");
    settle(&mut rt, 3);
    assert!(reads(&mut rt).is_empty(), "no repeated cursor");
    answer(&mut rt, next, PAID_NEXT);
    assert_eq!(calls(&rt), 2);
    assert!(rect_of(&rt, &call_key(1)).is_some());
    assert!(shows(&rt, rules::HIDE_CALLS), "the calls stay shown");
    assert!(reads(&mut rt).is_empty(), "the last page has no cursor");

    press_on(&mut rt, CALLS_KEY);
    assert!(shows(&rt, rules::SHOW_CALLS));
    assert!(rect_of(&rt, &call_key(0)).is_none());
    assert!(reads(&mut rt).is_empty());
}

#[test]
fn a_continuation_error_keeps_the_calls_and_list_and_try_again_resends_it_once() {
    let (mut rt, _) = listed(&[PAID_FIRST, MASON_RANGE]);
    let totals = |rt: &Runtime<App>| {
        runs_tab::window(&rt.state, rt.state.windows.first_id())
            .and_then(live::Window::listing)
            .map(|listing| (listing.len(), listing.totals().cloned()))
    };
    let before = totals(&rt);
    open(&mut rt, PAID_FIRST);
    let first = one_read(&mut rt);
    answer(&mut rt, first, PAID_FIRST);
    press_on(&mut rt, CALLS_KEY);
    let (window, ticket, request) = one_read(&mut rt);
    deliver(
        &mut rt,
        window,
        ticket,
        Err(Failure::Transport("the route closed".into())),
    );
    assert_eq!(calls(&rt), 1, "the loaded call stays");
    assert!(rect_of(&rt, &call_key(0)).is_some());
    assert!(shows(&rt, rules::CALLS_FAILED));
    assert!(rect_of(&rt, TRY_AGAIN_KEY).is_some(), "Try again in place");
    assert_eq!(totals(&rt), before, "the list and its totals stay");
    settle(&mut rt, 3);
    assert!(reads(&mut rt).is_empty(), "never sent again by itself");

    press_on(&mut rt, TRY_AGAIN_KEY);
    let again = one_read(&mut rt);
    assert_eq!(again.2, request, "the unanswered continuation, once more");
    answer(&mut rt, again, PAID_NEXT);
    assert_eq!(calls(&rt), 2);
    assert!(!shows(&rt, rules::CALLS_FAILED));
    assert!(reads(&mut rt).is_empty());
}

#[test]
fn a_late_answer_never_alters_a_closed_or_different_detail() {
    let (mut rt, _) = listed(&[PAID_FIRST, MASON_RANGE]);
    open(&mut rt, PAID_FIRST);
    let first = one_read(&mut rt);
    answer(&mut rt, first, PAID_FIRST);
    press_on(&mut rt, CALLS_KEY);
    let late_continuation = one_read(&mut rt);

    // Closing cancels it: nothing more is read, and its answer goes nowhere.
    press(&mut rt, Key::Escape);
    assert!(reads(&mut rt).is_empty());
    answer(&mut rt, late_continuation, PAID_NEXT);
    assert!(pages(&rt).is_none());
    assert!(!open_dialog(&rt));

    // Another execution's detail, opened while the first's first page was
    // still on its way, takes nothing that answer brings.
    press(&mut rt, Key::Enter);
    let late_first = one_read(&mut rt);
    press(&mut rt, Key::Escape);
    open(&mut rt, MASON_RANGE);
    let own = one_read(&mut rt);
    assert_eq!(own.2.key, detail_key(MASON_RANGE));
    answer(&mut rt, late_first, PAID_FIRST);
    assert!(
        pages(&rt).is_some_and(|pages| pages.detail().is_none()),
        "the old key's late answer is ignored"
    );
    assert_eq!(
        pages(&rt).map(|pages| pages.key().clone()),
        Some(detail_key(MASON_RANGE))
    );
    answer(&mut rt, own, MASON_RANGE);
    assert_eq!(calls(&rt), 2);
    assert_eq!(
        pages(&rt)
            .and_then(DetailPages::detail)
            .map(|detail| detail.row.key.clone()),
        Some(detail_key(MASON_RANGE))
    );
}

#[test]
fn one_page_of_calls_shows_and_hides_without_reads_and_none_says_so() {
    let (mut rt, _) = listed(&[PAID_FIRST, MASON_RANGE]);
    open(&mut rt, MASON_RANGE);
    let first = one_read(&mut rt);
    answer(&mut rt, first, MASON_RANGE);
    assert!(
        shows(&rt, rules::SHOW_CALLS),
        "offered for a single page too"
    );
    press_on(&mut rt, CALLS_KEY);
    assert!(rect_of(&rt, &call_key(1)).is_some());
    assert!(reads(&mut rt).is_empty());
    press_on(&mut rt, CALLS_KEY);
    assert!(shows(&rt, rules::SHOW_CALLS));
    assert!(reads(&mut rt).is_empty());
    press(&mut rt, Key::Escape);

    // No calls and no cursor: said, with no control.
    let none = changed(MASON_RANGE, |result| {
        result["items"] = json!([]);
    });
    open(&mut rt, MASON_RANGE);
    let first = one_read(&mut rt);
    answer(&mut rt, first, &none);
    assert!(shows(&rt, rules::NO_CALLS));
    assert!(rect_of(&rt, CALLS_KEY).is_none());
    press(&mut rt, Key::Escape);

    // A cursor with no calls yet still offers them; shown, the empty list's
    // end is in sight and the next page is read.
    let cursor = changed(PAID_FIRST, |result| {
        result["items"] = json!([]);
    });
    open(&mut rt, PAID_FIRST);
    let first = one_read(&mut rt);
    answer(&mut rt, first, &cursor);
    assert!(shows(&rt, rules::SHOW_CALLS));
    assert!(reads(&mut rt).is_empty(), "hidden, the end is not in sight");
    press_on(&mut rt, CALLS_KEY);
    let next = one_read(&mut rt);
    assert_eq!(next.2.params().unwrap()["after"], cursor_of(PAID_FIRST));
}

#[test]
fn a_changed_row_reads_the_first_page_again_and_keeps_the_calls_shown() {
    let (mut rt, _) = listed(&[PAID_FIRST, MASON_RANGE]);
    open(&mut rt, PAID_FIRST);
    let first = one_read(&mut rt);
    answer(&mut rt, first, PAID_FIRST);
    press_on(&mut rt, CALLS_KEY);
    let old_continuation = one_read(&mut rt);

    // A notice brings the row back changed: a new title.
    let renamed = changed(PAID_FIRST, |result| {
        result["row"]["title"] = json!("Renamed while open");
    });
    let list = recorded_list(&[&renamed, MASON_RANGE]);
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        runs_tab::notice_with_page(s, window, &list);
    });
    settle(&mut rt, 3);
    let again = one_read(&mut rt);
    assert_eq!(again.2.after, None, "the first page before any other");
    // The continuation asked before the change answers late and is not used.
    answer(&mut rt, old_continuation, PAID_NEXT);
    assert_eq!(calls(&rt), 1);
    answer(&mut rt, again, &renamed);
    assert!(shows(&rt, "Renamed while open"));
    assert!(
        shows(&rt, rules::HIDE_CALLS),
        "the same execution keeps its calls shown"
    );
    // The old cursor was dropped with the old page; the new first page's is
    // followed once its last call is in sight again.
    settle(&mut rt, 3);
    let next = one_read(&mut rt);
    assert_eq!(next.2.params().unwrap()["after"], cursor_of(PAID_FIRST));
}

/// A list page in which the recorded worker was retired into `to`, whose
/// row the page also holds.
fn replaced_list(to: &[u8]) -> Vec<u8> {
    let mut page: Value = serde_json::from_slice(&recorded_list(&[to])).unwrap();
    let from: Value = serde_json::from_slice(PAID_FIRST).unwrap();
    let into: Value = serde_json::from_slice(to).unwrap();
    page["result"]["retired"] = json!([{
        "key": from["result"]["row"]["key"],
        "replaced_by": into["result"]["row"]["key"],
    }]);
    serde_json::to_vec(&page).unwrap()
}

#[test]
fn a_confirmed_replacement_collapses_one_page_of_calls_without_reads_and_takes_the_title() {
    let (mut rt, _) = listed(&[PAID_FIRST]);
    // A worker whose only page of calls is loaded and shown.
    let one_page = changed(PAID_FIRST, |result| {
        result.as_object_mut().unwrap().remove("next");
    });
    open(&mut rt, PAID_FIRST);
    let first = one_read(&mut rt);
    answer(&mut rt, first, &one_page);
    press_on(&mut rt, CALLS_KEY);
    assert!(reads(&mut rt).is_empty());
    assert_eq!(focused(&rt).as_deref(), Some(CALLS_KEY));

    // Its replacement is confirmed in the same page that retires it.
    let into = changed(MASON_RANGE, |_| {});
    let list = replaced_list(&into);
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        runs_tab::notice_with_page(s, window, &list);
    });
    settle(&mut rt, 3);
    assert!(open_dialog(&rt), "the detail follows its replacement");
    assert_eq!(
        pages(&rt).map(|pages| pages.key().clone()),
        Some(detail_key(MASON_RANGE))
    );
    assert!(
        pages(&rt).is_some_and(|pages| !pages.expanded()),
        "the calls collapsed at once, before any read answered"
    );
    assert!(rect_of(&rt, &call_key(0)).is_none());
    assert_eq!(focused(&rt).as_deref(), Some(TITLE_KEY));
    // The replacement's own summary shows from the list's row; only its
    // first page is due, never a continuation of the old one.
    assert!(shows(&rt, "Update fixture docs"));
    let due = one_read(&mut rt);
    assert_eq!(
        (due.2.key.clone(), due.2.after.clone()),
        (detail_key(MASON_RANGE), None)
    );
}

#[test]
fn a_detail_whose_execution_the_service_no_longer_has_closes_to_the_next_row() {
    let (mut rt, pane) = listed(&[PAID_FIRST, MASON_RANGE]);
    open(&mut rt, PAID_FIRST);
    let (window, ticket, _) = one_read(&mut rt);
    deliver(
        &mut rt,
        window,
        ticket,
        Err(Failure::Refused {
            code: Refusal::NotFound,
            message: "no such execution".into(),
        }),
    );
    assert!(!open_dialog(&rt), "the detail closes");
    assert!(pages(&rt).is_none());
    let listing = runs_tab::window(&rt.state, rt.state.windows.first_id())
        .and_then(live::Window::listing)
        .expect("the list");
    assert!(listing.row(&detail_key(PAID_FIRST)).is_none());
    assert_eq!(listing.selected(), Some(&detail_key(MASON_RANGE)));
    assert_eq!(focused(&rt), Some(crate::holder::pane_key(pane)));
    assert!(reads(&mut rt).is_empty());
}

/// The words the detail draws, in order: only those on the dialog, not
/// the list's under it.
fn texts(rt: &Runtime<App>) -> Vec<String> {
    let [x, y, w, h] = rect_of(rt, crate::dialog::SURFACE).expect("the dialog");
    live_elements(rt)
        .into_iter()
        .filter(|e| {
            let [ex, ey, ew, eh] = e.rect;
            ex >= x && ey >= y && ex + ew <= x + w + 0.5 && ey + eh <= y + h + 0.5
        })
        .filter_map(|e| e.text)
        .collect()
}

#[test]
fn a_run_inside_the_dates_shows_its_duration_and_models_and_a_continued_one_its_period() {
    let (mut rt, _) = listed(&[PAID_FIRST, MASON_RANGE]);
    open(&mut rt, PAID_FIRST);
    let first = one_read(&mut rt);
    answer(&mut rt, first, PAID_FIRST);
    // The recorded run doesn't say when it ended, nor what it read from the
    // cache or wrote, and a field or line of its own would only show a dash.
    let recorded = texts(&rt);
    for words in [rules::DURATION, rules::READ_FROM_CACHE, rules::OUTPUT] {
        assert!(!recorded.iter().any(|text| text == words), "{words}");
    }
    press(&mut rt, Key::Escape);
    let counted = |body: &[u8]| {
        changed(body, |result| {
            result["row"]["ended_at_ms"] = json!(5_100);
            let tokens = &mut result["row"]["whole"]["tokens"];
            for (part, count) in [("cache_read", 5), ("cache_write", 7), ("output", 11)] {
                tokens[part] = json!(count);
            }
            // Its writes to the cache are no longer split by how long they last.
            for part in ["cache_write_5m", "cache_write_1h"] {
                tokens.as_object_mut().unwrap().remove(part);
            }
        })
    };
    open(&mut rt, PAID_FIRST);
    let first = one_read(&mut rt);
    answer(&mut rt, first, &counted(PAID_FIRST));
    let normal = texts(&rt);
    for words in [
        rules::DURATION,
        rules::MODEL,
        rules::FULL_RUN,
        rules::READ_FROM_CACHE,
        rules::OUTPUT,
        rules::FEE_SHARE,
        "Started \u{b7} UTC",
    ] {
        assert!(normal.iter().any(|text| text == words), "{words}");
    }
    assert!(!normal.iter().any(|text| text == rules::PERIOD));
    press(&mut rt, Key::Escape);

    // Only one of the job's two calls is in the dates: it continues past
    // them, so it says when it finished and shows the dates beside the
    // whole run. With one model, no table by model follows.
    open(&mut rt, MASON_RANGE);
    let first = one_read(&mut rt);
    answer(&mut rt, first, &counted(MASON_RANGE));
    let continued = texts(&rt);
    for words in [
        "Started \u{b7} UTC",
        "Finished \u{b7} UTC",
        rules::PERIOD,
        rules::FULL_RUN,
        rules::READ_FROM_CACHE,
        rules::OUTPUT,
    ] {
        assert!(continued.iter().any(|text| text == words), "{words}");
    }
    for words in [rules::DURATION, rules::FEE_SHARE] {
        assert!(!continued.iter().any(|text| text == words), "{words}");
    }
    assert!(
        !continued
            .iter()
            .any(|text| text == rules::FULL_RUN_BY_MODEL)
    );
    assert!(
        continued
            .iter()
            .any(|text| text.starts_with("Model \u{b7} ")),
        "one model is named with its runner"
    );
    press(&mut rt, Key::Escape);

    // Two models: the whole run follows by model.
    let two = changed(MASON_RANGE, |result| {
        let model = result["row"]["models"][0].clone();
        let mut other = model.clone();
        other["model"] = json!("second-sample-model");
        result["row"]["models"] = json!([model, other]);
    });
    open(&mut rt, MASON_RANGE);
    let first = one_read(&mut rt);
    answer(&mut rt, first, &two);
    let by_model = texts(&rt);
    assert!(by_model.iter().any(|text| text == rules::FULL_RUN_BY_MODEL));
    assert!(
        by_model.iter().any(|text| text == list::HARNESS),
        "with more than one model, the field names the runners"
    );
}

/// The figure row whose spoken label starts with `name`.
fn figure_row(rt: &Runtime<App>, name: &str) -> Option<String> {
    live_elements(rt)
        .into_iter()
        .filter(|e| e.role == "row")
        .filter_map(|e| e.label)
        .find(|label| label.starts_with(&format!("{name}, ")))
}

#[test]
fn a_missing_range_shows_dashes_for_the_dates_and_never_the_whole_runs_figures() {
    let (mut rt, _) = listed(&[PAID_FIRST, MASON_RANGE]);
    open(&mut rt, PAID_FIRST);
    // The detail was asked for the list's range, and the service left the
    // range's figures out; nor does it give a fee share, which stands on a
    // line of its own that is left out then. The start is only the first
    // call's.
    let missing = changed(PAID_FIRST, |result| {
        let row = &mut result["row"];
        row.as_object_mut().unwrap().remove("range");
        for model in row["models"].as_array_mut().unwrap() {
            model.as_object_mut().unwrap().remove("range");
        }
        row["whole"]["fee_share"] = Value::Null;
        row["start_source"] = json!("first_call");
    });
    let first = one_read(&mut rt);
    answer(&mut rt, first, &missing);
    let shown = texts(&rt);
    assert!(shown.iter().any(|text| text == rules::PERIOD));
    assert!(
        shown.iter().any(|text| text == "First call \u{b7} UTC"),
        "the start is labelled as the first call's"
    );
    assert!(!shown.iter().any(|text| text.starts_with("Started \u{b7}")));
    let period = rt
        .state
        .data
        .analytics
        .span
        .button_dates(crate::panes::analytics::at(&rt.state).date_naive());
    let period_row = figure_row(&rt, &period).expect("the dates' row");
    assert!(
        period_row.contains("Calls \u{2014}, Cache \u{2014}, Cost \u{2014}"),
        "{period_row}"
    );
    let whole = figure_row(&rt, rules::FULL_RUN).expect("the full run's row");
    assert!(whole.contains("Calls 2"), "{whole}");
    let fee = live_elements(&rt)
        .into_iter()
        .filter_map(|e| e.label)
        .find(|label| label.starts_with(rules::FEE_SHARE));
    assert_eq!(fee, None);
}

#[test]
fn a_running_executions_duration_follows_the_models_clock_and_never_goes_below_zero() {
    let (mut rt, _) = listed(&[PAID_FIRST, MASON_RANGE]);
    open(&mut rt, PAID_FIRST);
    let running = changed(PAID_FIRST, |result| {
        result["row"]["status"] = json!("running");
    });
    let first = one_read(&mut rt);
    answer(&mut rt, first, &running);
    let duration = |rt: &Runtime<App>| {
        live_elements(rt)
            .into_iter()
            .filter_map(|e| e.label)
            .find(|label| label.starts_with(rules::DURATION))
    };
    // The recorded run started 100 ms into the clock.
    // Before its start no duration is known, and the field is left out.
    for (now, shown) in [
        (90_100, Some("1 min 30 s")),
        (150_100, Some("2 min 30 s")),
        (50, None),
    ] {
        rt.update(move |s, _| s.model.now = now);
        settle(&mut rt, 2);
        assert_eq!(
            duration(&rt),
            shown.map(|shown| format!("{}: {shown}", rules::DURATION)),
            "at {now}"
        );
    }
}

/// The visit window `rt`'s list is in.
fn visit_of(rt: &Runtime<App>) -> u64 {
    runs_tab::window(&rt.state, rt.state.windows.first_id())
        .and_then(live::Window::listing)
        .map(|listing| listing.visit_number())
        .expect("the list")
}

/// A press on the row of the execution `body` is about, as one drawn in
/// visit `visit` and arriving now.
fn late_press(rt: &mut Runtime<App>, pane: u64, visit: u64, body: &[u8]) {
    let key = detail_key(body);
    rt.update(move |s, tx| {
        let window = s.windows.first_id();
        super::press_row(s, window, pane, visit, &key, tx);
    });
    settle(rt, 3);
}

#[test]
fn a_row_press_queued_before_the_tab_changed_opens_nothing_and_a_fresh_one_does() {
    let (mut rt, pane) = listed(&[PAID_FIRST, MASON_RANGE]);
    let visit = visit_of(&rt);
    press(&mut rt, Key::Text("1".into()));
    let row = crate::panes::analytics::runs::run_key(pane, &detail_key(PAID_FIRST));
    assert!(rect_of(&rt, &row).is_none(), "the Overview shows no runs");
    late_press(&mut rt, pane, visit, PAID_FIRST);
    assert!(!open_dialog(&rt));
    assert!(pages(&rt).is_none());
    assert!(reads(&mut rt).is_empty());

    // Back on Runs, a press on the row as drawn now opens its detail.
    press(&mut rt, Key::Text("3".into()));
    let rect = rect_of(&rt, &row)
        .or_else(|| rect_of(&rt, &format!("{row}-row")))
        .expect("the row");
    click(&mut rt, rect);
    settle(&mut rt, 3);
    assert!(open_dialog(&rt));
    let (_, _, request) = one_read(&mut rt);
    assert_eq!(request.key, detail_key(PAID_FIRST));
}

#[test]
fn a_row_press_arriving_under_an_open_detail_changes_nothing() {
    let (mut rt, pane) = listed(&[PAID_FIRST, MASON_RANGE]);
    open(&mut rt, PAID_FIRST);
    let first = one_read(&mut rt);
    answer(&mut rt, first, PAID_FIRST);
    let selected = |rt: &Runtime<App>| {
        runs_tab::window(&rt.state, rt.state.windows.first_id())
            .and_then(live::Window::listing)
            .and_then(|listing| listing.selected().cloned())
    };
    // A press on another row, drawn for this very visit, comes while the
    // detail covers the list.
    let visit = visit_of(&rt);
    late_press(&mut rt, pane, visit, MASON_RANGE);
    assert!(open_dialog(&rt));
    assert_eq!(
        pages(&rt).map(|pages| pages.key().clone()),
        Some(detail_key(PAID_FIRST)),
        "the open detail stays on its execution"
    );
    assert_eq!(calls(&rt), 1, "and keeps what it read");
    assert_eq!(selected(&rt), Some(detail_key(PAID_FIRST)));
    assert!(reads(&mut rt).is_empty(), "nothing more is read");
}

#[test]
fn a_first_page_read_again_with_as_many_calls_shows_their_new_words() {
    let (mut rt, _) = listed(&[MASON_RANGE]);
    open(&mut rt, MASON_RANGE);
    let first = one_read(&mut rt);
    answer(&mut rt, first, MASON_RANGE);
    press_on(&mut rt, CALLS_KEY);
    assert!(shows(
        &rt,
        "The Runs list counts 1 call in the selected period."
    ));
    assert_eq!(calls(&rt), 2, "the detail includes both calls");
    let spoken = |rt: &Runtime<App>| {
        live_elements(rt)
            .into_iter()
            .find(|e| e.key.as_deref() == Some(call_key(0).as_str()) && e.role == "text")
            .and_then(|e| e.label)
            .expect("the first call")
    };
    let before = spoken(&rt);
    let newer = changed(MASON_RANGE, |result| {
        result["row"]["title"] = json!("Revised sample");
        result["items"][0]["model"] = json!("other-reviewed-model");
        result["row"]["models"][0]["model"] = json!("other-reviewed-model");
    });
    let list = recorded_list(&[&newer]);
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        runs_tab::notice_with_page(s, window, &list);
    });
    settle(&mut rt, 3);
    let again = one_read(&mut rt);
    answer(&mut rt, again, &newer);
    assert!(shows(&rt, "Revised sample"));
    assert!(!before.contains("Other Reviewed Model"));
    assert!(
        spoken(&rt).contains("Other Reviewed Model"),
        "the call line shows its new model"
    );
}
