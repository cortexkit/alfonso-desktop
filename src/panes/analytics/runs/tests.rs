//! The Runs tab as a window draws it, over made-up executions.

use alfonso_core::analytics::runs::live;
use alfonso_core::analytics::spend;
use alfonso_core::analytics::{Span, Tab};
use alfonso_core::wire::analytics::report::Grouping;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::super::runs_scenes;
use super::{about_key, group_key, try_again_key};
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::source::runs_tab;
use crate::state::{App, FIRST};
use crate::views::Component;

mod computers;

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

fn window(scene: fn(&mut App), size: (f32, f32)) -> (Runtime<App>, u64) {
    let mut rt = window_of(size);
    rt.update(|s, _| scene(s));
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
    settle(rt, 2);
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn selected(rt: &Runtime<App>) -> Option<usize> {
    let s = &rt.state;
    let listing = runs_tab::window(s, s.windows.first_id())?.listing()?;
    let key = listing.selected()?;
    listing.rows().position(|row| row.key == *key)
}

#[test]
fn the_tab_button_and_its_digit_go_to_the_same_runs() {
    let (mut rt, pane) = window(runs_scenes::day, (1400., 820.));
    let state = |rt: &Runtime<App>| {
        let s = &rt.state;
        (
            s.data.analytics.choices(),
            runs_tab::sight(s, s.windows.first_id()),
            runs_tab::window(s, s.windows.first_id())
                .and_then(|runs| runs.listing())
                .map(|listing| (listing.visit_number(), listing.len())),
        )
    };
    let shown = state(&rt);
    assert_eq!(shown.0.tab, Tab::Runs);
    // From the Overview, the digit and the button each resume the same Runs.
    press(&mut rt, Key::Text("1".into()));
    assert_eq!(rt.state.data.analytics.tab, Tab::Overview);
    press(&mut rt, Key::Text("3".into()));
    let by_digit = state(&rt);
    press(&mut rt, Key::Text("1".into()));
    let tab = rect_of(&rt, &format!("analytics-{pane}-tab-2")).expect("the Runs tab");
    click(&mut rt, tab);
    settle(&mut rt, 2);
    let by_button = state(&rt);
    assert_eq!(by_digit, shown);
    assert_eq!(by_button, shown);
    // From Explore, each enters with Explore's filters (none here) and
    // unmanaged usage hidden, whichever is used.
    let kept = |rt: &Runtime<App>| {
        runs_tab::window(&rt.state, rt.state.windows.first_id())
            .map(|runs| runs.kept())
            .expect("the window's Runs")
    };
    press(&mut rt, Key::Text("2".into()));
    assert_eq!(rt.state.data.analytics.tab, Tab::Explore);
    press(&mut rt, Key::Text("3".into()));
    let by_digit = kept(&rt);
    press(&mut rt, Key::Text("2".into()));
    click(&mut rt, tab);
    settle(&mut rt, 2);
    assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
    assert_eq!(kept(&rt), by_digit);
    assert!(!by_digit.include_unmanaged);
    // The tabs read in their order, each with its own digit beside it.
    for (at, (label, digit)) in [
        ("Overview", "1"),
        ("Explore", "2"),
        ("Runs", "3"),
        ("Plans and quota", "4"),
        ("Scores", "5"),
        ("Budgets", "6"),
    ]
    .into_iter()
    .enumerate()
    {
        let key = format!("analytics-{pane}-tab-{at}");
        let tab = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(&key))
            .unwrap_or_else(|| panic!("tab {at}"));
        assert_eq!(tab.label.as_deref(), Some(label));
        let [x, y, w, h] = tab.rect;
        assert!(
            rt.elements().iter().any(|e| {
                e.text.as_deref() == Some(digit)
                    && e.rect[0] >= x
                    && e.rect[0] + e.rect[2] <= x + w + 0.5
                    && e.rect[1] >= y
                    && e.rect[1] + e.rect[3] <= y + h + 0.5
            }),
            "{label} shows {digit}"
        );
    }
}

#[test]
fn runs_keys_come_before_analytics_own_and_only_digits_and_dates_keep_theirs() {
    let (mut rt, pane) = window(runs_scenes::day, (1400., 820.));
    rt.update(|s, _| {
        assert!(
            s.data
                .analytics
                .drill(Grouping::Model, &spend::Key::Named("beta".into()))
        );
        s.data.analytics.tab = Tab::Runs;
    });
    settle(&mut rt, 2);
    let analytics = |rt: &Runtime<App>| {
        let held = &rt.state.data.analytics;
        (
            held.choices(),
            held.filters(),
            held.picked.clone(),
            held.span,
        )
    };
    let before = analytics(&rt);
    for key in [
        Key::Backspace,
        Key::Enter,
        Key::Left,
        Key::Right,
        Key::Home,
        Key::End,
    ] {
        press(&mut rt, key);
    }
    for letter in ["h", "j", "k", "l", "m", "s", "c", "y", "x", "e", "f"] {
        press(&mut rt, Key::Text(letter.into()));
    }
    assert_eq!(analytics(&rt), before, "no other tab's choice moved");
    assert_eq!(rt.state.data.analytics.tab, Tab::Runs);
    assert_eq!(selected(&rt), None);
    // The last of them, f, opened the filters; Escape closes them again.
    assert!(crate::panes::analytics::runs_filters::is_open(
        &rt.state, FIRST
    ));
    press(&mut rt, Key::Escape);
    assert!(!crate::panes::analytics::runs_filters::is_open(
        &rt.state, FIRST
    ));

    // Up and Down select executions only, and stop at the last one: the
    // lines for calls outside any execution are not rows to select.
    press(&mut rt, Key::Down);
    assert_eq!(selected(&rt), Some(0));
    for _ in 0..20 {
        press(&mut rt, Key::Down);
    }
    assert_eq!(selected(&rt), Some(11));
    press(&mut rt, Key::Up);
    assert_eq!(selected(&rt), Some(10));

    // The date keys keep their meaning. Nothing is later than today.
    press(&mut rt, Key::Text(",".into()));
    assert_ne!(rt.state.data.analytics.span, before.3, "the span moved");
    press(&mut rt, Key::Text("t".into()));
    assert!(rect_of(&rt, "analytics-range-panel").is_some());
    press(&mut rt, Key::Escape);
    assert!(rect_of(&rt, "analytics-range-panel").is_none());
    let _ = pane;
    // So do the tabs' digits.
    press(&mut rt, Key::Text("6".into()));
    assert_eq!(rt.state.data.analytics.tab, Tab::Budgets);
}

#[test]
fn the_list_draws_executions_then_the_other_calls_then_fixed_totals() {
    let (mut rt, pane) = window(runs_scenes::day, (1400., 820.));
    for words in [
        "12 runs",
        "2 running",
        "Started \u{2193}",
        "Fonso",
        "Work type",
        "Model",
        "Harness",
        "Cache %",
        "Deduced cost",
        "Running",
        "Succeeded",
        "Plan",
        "No calls yet",
        "Partly covered",
        "$0.04",
        "Mason",
        "Gather",
        "Model Runner",
        "Earlier calls without run data",
        "Unmanaged usage",
        "Unallocated plan fees",
        "\u{2248} $0.50",
        "$0.77",
        "\u{2248} $3.87",
        "2 measurements awaiting prices \u{b7} Deduced cost covers 38 of 40 calls",
    ] {
        assert!(shows(&rt, words), "{words}");
    }
    let started = top_of(&rt, "Started \u{2193}").unwrap();
    let first = top_of(&rt, "Running").unwrap();
    let totals = top_of(&rt, "$0.77").unwrap();
    assert!(started < first && first < totals);

    // The groups start closed. A press, Return and Space each open or
    // close one, and Tab reaches it.
    let earlier = group_key(pane, live::Group::Earlier);
    assert!(!shows(&rt, "Calls outside a run"));
    let scroller = super::scroll_key(pane);
    rt.update(move |_, tx| tx.scroll_to_instant(scroller, 0., 1e9));
    settle(&mut rt, 4);
    let heading = rect_of(&rt, &earlier).expect("the earlier calls' heading");
    click(&mut rt, heading);
    settle(&mut rt, 2);
    assert!(shows(&rt, "Calls outside a run"));
    assert!(shows(&rt, "Calls recorded before run tracking"));
    rt.update(move |_, tx| tx.focus(earlier.clone(), true));
    settle(&mut rt, 2);
    press(&mut rt, Key::Enter);
    assert!(!shows(&rt, "Calls outside a run"));
    press(&mut rt, Key::Text(" ".into()));
    assert!(shows(&rt, "Calls outside a run"));
    let unmanaged = group_key(pane, live::Group::Unmanaged);
    press(&mut rt, Key::Tab);
    let focused = rt
        .elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key);
    assert_eq!(focused.as_deref(), Some(unmanaged.as_str()));
    press(&mut rt, Key::Enter);
    assert!(shows(&rt, "Codex") || shows(&rt, "codex"));
    assert!(shows(&rt, "Other program"));
    // Opening a group selects nothing.
    assert_eq!(selected(&rt), None);
}

#[test]
fn each_state_says_what_it_is_and_failures_offer_try_again() {
    let (rt, pane) = window(runs_scenes::reading, (1280., 800.));
    assert!(shows(&rt, live::READING));

    let (mut rt, pane_failed) = window(runs_scenes::failed, (1280., 800.));
    assert!(shows(&rt, live::READ_FAILED));
    let again = rect_of(&rt, &try_again_key(pane_failed)).expect("Try again");
    click(&mut rt, again);
    settle(&mut rt, 2);
    assert!(shows(&rt, live::READING), "Try again reads the list again");

    let (rt, pane_update) = window(runs_scenes::update_failed, (1280., 800.));
    assert!(shows(&rt, live::UPDATE_FAILED));
    assert!(rect_of(&rt, &try_again_key(pane_update)).is_some());
    assert!(shows(&rt, "12 runs"), "the list read before stays");

    let (rt, _) = window(runs_scenes::too_long, (1280., 800.));
    assert!(shows(&rt, live::TOO_LONG));
    let s = &rt.state;
    assert!(
        runs_tab::window(s, s.windows.first_id()).is_none_or(|runs| runs.listing().is_none()),
        "nothing is read for dates too long"
    );
    let _ = pane;
}

#[test]
fn runs_damaged_refresh_preserves_the_list_without_a_try_again_button() {
    let (rt, pane) = window(
        |s| {
            use alfonso_core::wire::{DamagedRead, runs::v2::Failure};
            runs_scenes::reading(s);
            let range = live::range(s.data.analytics.span, super::super::at(s)).unwrap();
            let page = runs_scenes::day_page(s);
            let damage = DamagedRead::from_refusal(
                "astrocyte",
                "store_damaged",
                "The run ledger is damaged.",
            )
            .unwrap();
            let window = s.windows.first_id();
            runs_tab::hold_for_scene(
                s,
                window,
                range,
                false,
                vec![Ok(page), Err(Failure::Damaged(damage))],
            );
        },
        (1280., 800.),
    );
    assert!(shows(&rt, "The run ledger is damaged."));
    assert!(shows(&rt, "12 runs"));
    assert!(rect_of(&rt, &try_again_key(pane)).is_none());
    assert!(rect_of(&rt, &crate::panes::damaged_doctor_key(pane)).is_some());
}

#[test]
fn the_popover_explains_the_figures_and_holds_the_unmanaged_check() {
    let (mut rt, pane) = window(runs_scenes::day, (1280., 800.));
    let button = rect_of(&rt, &about_key(pane)).expect("Usage in selected dates");
    click(&mut rt, button);
    settle(&mut rt, 2);
    assert!(super::about_open(&rt.state, FIRST));
    let cost = top_of(
        &rt,
        "Deduced cost adds the estimated share of subscription fees to any charges.",
    )
    .expect("the cost words");
    let check = rt
        .elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some("Show unmanaged usage"))
        .expect("the check");
    assert!(check.rect[1] > cost, "the check comes after the cost words");
    let s = &rt.state;
    assert!(
        runs_tab::window(s, s.windows.first_id())
            .unwrap()
            .include_unmanaged()
    );
    click(&mut rt, check.rect);
    settle(&mut rt, 2);
    let s = &rt.state;
    assert!(
        !runs_tab::window(s, s.windows.first_id())
            .unwrap()
            .include_unmanaged()
    );
    press(&mut rt, Key::Escape);
    assert!(!super::about_open(&rt.state, FIRST));
}

/// The rail can take space from both the tabs and the calendar.
#[test]
fn runs_keeps_the_six_tabs_and_calendar_reachable_with_the_rail_open() {
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        let (mut rt, pane) = window(runs_scenes::day, size);
        rt.update(|s, _| *s.windows.first_mut().rail_open = true);
        settle(&mut rt, 5);
        let [x, y, w, h] = rect_of(&rt, &crate::holder::pane_key(pane)).unwrap();
        let controls = [
            "tab-0",
            "tab-1",
            "tab-2",
            "tab-3",
            "tab-4",
            "tab-5",
            "range-earlier",
            "range",
            "range-later",
        ];
        let mut previous = Vec::<[f32; 4]>::new();
        for control in controls {
            let rect = rect_of(&rt, &format!("analytics-{pane}-{control}"))
                .unwrap_or_else(|| panic!("missing {control}"));
            let [a, b, width, height] = rect;
            assert!(
                a >= x - 0.5
                    && b >= y - 0.5
                    && width > 0.
                    && height > 0.
                    && a + width <= x + w + 0.5
                    && b + height <= y + h + 0.5,
                "{size:?}: {control} {rect:?} in {:?}",
                [x, y, w, h]
            );
            assert!(
                previous.iter().all(|[l, t, r, d]| a + width <= l + 0.5
                    || l + r <= a + 0.5
                    || b + height <= t + 0.5
                    || t + d <= b + 0.5),
                "{control} {rect:?} overlaps an earlier control at {size:?}"
            );
            previous.push(rect);
        }
        let [_, table_y, _, table_h] =
            rect_of(&rt, &format!("analytics-{pane}-runs-table")).unwrap();
        assert!(table_h > 0. && table_y + table_h <= y + h + 0.5);
        assert!(
            table_y
                > previous
                    .iter()
                    .map(|[_, top, _, height]| top + height)
                    .fold(0., f32::max)
        );
        assert!(top_of(&rt, "$0.77").is_some_and(|top| top >= table_y && top < table_y + table_h));
        click(&mut rt, previous[7]);
        settle(&mut rt, 2);
        assert!(rect_of(&rt, "analytics-range-panel").is_some());
    }
}

/// Every word of the pane stays inside it, at each of the reference sizes,
/// with the longest names too.
#[test]
fn nothing_is_cut_off_at_the_three_sizes() {
    for scene in [runs_scenes::day, runs_scenes::long] {
        for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
            let (rt, pane) = window(scene, size);
            let [x, y, w, h] = rect_of(&rt, &crate::holder::pane_key(pane)).expect("the pane");
            let table = rect_of(&rt, &format!("analytics-{pane}-runs-table")).expect("the table");
            let about = rect_of(&rt, &about_key(pane)).expect("the popover's control");
            for (what, [ex, ey, ew, eh]) in [("the table", table), ("the control", about)] {
                assert!(
                    ex >= x - 0.5 && ex + ew <= x + w + 0.5 && ey >= y && ey + eh <= y + h + 0.5,
                    "{size:?}: {what} at {:?} is not inside the pane at {:?}",
                    [ex, ey, ew, eh],
                    [x, y, w, h]
                );
            }
            let [tx, ty, tw, th] = table;
            for e in rt.elements() {
                if e.exiting || e.text.is_none() || e.rect[2] <= 0. {
                    continue;
                }
                let [ex, ey, ew, _] = e.rect;
                if ey < ty || ey >= ty + th || ex + ew <= tx || ex >= tx + tw {
                    // Not in the table, or scrolled out of its sight.
                    continue;
                }
                assert!(
                    ex >= tx - 0.5 && ex + ew <= tx + tw + 0.5,
                    "{size:?}: {:?} at {:?} runs out of the table at {:?}",
                    e.text,
                    e.rect,
                    table
                );
            }
            // The totals stay in sight under the table.
            assert!(
                top_of(&rt, "$0.77").is_some_and(|top| top < y + h),
                "{size:?}"
            );
        }
    }
}

/// A window a script drives reads Runs as the other Analytics tabs read,
/// since reads write nothing. The design sample reads nothing, and neither
/// does a window that stops showing the tab.
#[test]
fn a_scripted_live_window_reads_runs_and_the_sample_or_another_tab_does_not() {
    use crate::state::Options;

    let options = Options {
        sample: true,
        ..Options::default()
    };
    // A launch a script drives: its gate lets no write through.
    let mut s = App::with_config(options, None, true);
    let first = s.windows.first_id();
    assert!(s.windows.get(first).gate.looks_only());
    runs_scenes::day(&mut s);
    let range = live::range(s.data.analytics.span, crate::panes::analytics::at(&s));
    assert!(range.is_ok());
    assert_eq!(runs_tab::sights(&s), [(first, live::Sight::Shown(range))]);
    s.data.analytics.tab = Tab::Overview;
    assert_eq!(runs_tab::sights(&s), [(first, live::Sight::Hidden)]);
    s.data.analytics.tab = Tab::Runs;
    s.model.source = alfonso_core::model::Source::Sample;
    assert_eq!(runs_tab::sights(&s), [(first, live::Sight::Hidden)]);
}

#[test]
fn the_footer_qualifies_partial_cost_once_in_print_and_speech() {
    let (rt, _) = window(runs_scenes::day, (1280., 800.));
    let top = top_of(&rt, "$0.77").expect("the total cost");
    let mut printed = 0;
    let mut spoken = Vec::new();
    for element in rt.elements().into_iter().filter(|e| !e.exiting) {
        if element.rect[1] >= top - 1.0 {
            printed += element
                .text
                .as_deref()
                .unwrap_or_default()
                .matches("Known cost")
                .count();
        }
        if let Some(label) = element
            .label
            .filter(|words| words.contains("$0.77") && words.contains("12 runs"))
        {
            spoken.push(label);
        }
    }
    assert_eq!(printed, 1, "visible Known cost labels in the footer");
    assert_eq!(spoken.len(), 1, "one accessible total");
    assert_eq!(spoken[0].matches("Known cost").count(), 1);
    assert!(spoken[0].contains("2 measurements awaiting prices"));
}

#[test]
fn a_hidden_real_window_does_not_keep_runs_alive() {
    let mut s = App::with_config(
        crate::state::Options {
            sample: true,
            ..Default::default()
        },
        None,
        false,
    );
    let first = s.windows.first_id();
    runs_scenes::day(&mut s);
    assert!(!s.windows.get(first).gate.looks_only());
    s.windows.first_mut().on_screen = true;
    assert!(matches!(
        runs_tab::sights(&s)[0].1,
        live::Sight::Shown(Ok(_))
    ));
    s.windows.first_mut().on_screen = false;
    assert_eq!(runs_tab::sights(&s), [(first, live::Sight::Hidden)]);
}

#[test]
fn model_names_follow_the_visible_slice_of_the_runs_list() {
    let (mut rt, _) = window(runs_scenes::busy, (1280., 800.));
    let which = rt.state.windows.first_id();
    for index in [0, 301, 599] {
        runs_tab::in_sight(&mut rt.state, which, index..index + 1);
        let listing = runs_tab::window(&rt.state, which)
            .unwrap()
            .listing()
            .unwrap();
        let row = listing.rows().nth(index).unwrap();
        let model = &row.models[0];
        let id = alfonso_core::wire::model_names::id(
            model.model.as_ref().unwrap(),
            model.provider.as_deref(),
        );
        assert_eq!(
            runs_tab::model_ids(&rt.state, which),
            [id],
            "only the model in row {index} is in sight"
        );
    }
    runs_tab::in_sight(&mut rt.state, which, 0..0);
    assert!(runs_tab::model_ids(&rt.state, which).is_empty());
}

/// Check the first two rows against the table's minimum row height at
/// all three window sizes. Print the bounds for comparing with reference
/// pictures, including the totals and the note that must fit beneath them.
#[test]
fn the_frame_keeps_the_scales_heights_at_the_three_sizes() {
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        let (rt, pane) = window(runs_scenes::day, size);
        let rect = |key: &str| rect_of(&rt, key).unwrap_or_else(|| panic!("{size:?}: {key}"));
        let text = |starts: &str| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with(starts)))
                .map(|e| e.rect)
                .unwrap_or_else(|| panic!("{size:?}: {starts}"))
        };
        let s = &rt.state;
        let listing = runs_tab::window(s, s.windows.first_id())
            .and_then(|runs| runs.listing())
            .expect("the list");
        // The list keys each row it builds by its execution.
        let row = |at: usize| {
            let key = super::run_key(pane, &listing.rows().nth(at).expect("a row").key);
            rect_of(&rt, &key)
                .or_else(|| rect_of(&rt, &format!("{key}-row")))
                .unwrap_or_else(|| panic!("{size:?}: row {at}"))
        };
        let (first, second) = (row(0), row(1));
        let holder = rect(&crate::holder::pane_key(pane));
        let header = rect(&format!("analytics-{pane}-header"));
        let runs_tab = rect(&format!("analytics-{pane}-tab-2"));
        let date = rect(&format!("analytics-{pane}-range"));
        let summary = text("12 runs");
        let about = rect(&about_key(pane));
        let table = rect(&format!("analytics-{pane}-runs-table"));
        let heading = text("Started \u{2193}");
        let status = text("Running");
        let started = text("16:48");
        let day = text("28 Nov");
        let label = text("Known cost \u{b7}");
        let totals = text("$0.77");
        let note = text("2 measurements awaiting prices");
        println!("Runs frame at {size:?} (x, y, width, height):");
        for (what, at) in [
            ("pane", holder),
            ("title line", header),
            ("Runs tab", runs_tab),
            ("date button", date),
            ("run count", summary),
            ("usage control", about),
            ("table", table),
            ("first heading", heading),
            ("first row", first),
            ("second row", second),
            ("first start time", started),
            ("first start date", day),
            ("first status", status),
            ("totals label", label),
            ("totals cost", totals),
            ("totals note", note),
        ] {
            println!("  {what}: {at:?}");
        }
        for (what, row) in [("first", first), ("second", second)] {
            assert!(
                row[3] >= super::ROW_MIN - 0.5,
                "{size:?}: the {what} row is {}",
                row[3]
            );
        }
        let bottom = holder[1] + holder[3] + 0.5;
        for (what, at) in [("totals", totals), ("note", note)] {
            assert!(
                at[1] + at[3] <= bottom,
                "{size:?}: the {what} leave the pane"
            );
        }
        assert!(
            first[1] >= heading[1] + heading[3],
            "{size:?}: rows under the headings"
        );
    }
}

/// A busy month's list of 600 executions builds only the rows near sight,
/// at its start and scrolled to its end.
#[test]
fn a_busy_list_stays_within_the_mounted_element_budget() {
    const BUDGET: usize = 3_000;
    let (mut rt, pane) = window(runs_scenes::busy, (1728., 1080.));
    let s = &rt.state;
    let held = runs_tab::window(s, s.windows.first_id()).unwrap();
    assert_eq!(held.listing().unwrap().len(), 600);
    let count = |rt: &mut Runtime<App>| {
        rt.update(|_, _| {});
        rt.frame(0.);
        rt.stats.layout_nodes
    };
    let start = count(&mut rt);
    let scroller = super::scroll_key(pane);
    rt.update(move |_, tx| tx.scroll_to_instant(scroller, 0., 1e9));
    settle(&mut rt, 6);
    let end = count(&mut rt);
    println!(
        "Runs with 600 executions mounts {start} elements, {end} at its end (budget {BUDGET})"
    );
    for (at, count) in [("its start", start), ("its end", end)] {
        assert!(
            (1..=BUDGET).contains(&count),
            "Runs at {at} mounts {count} elements (budget {BUDGET})"
        );
    }
    assert!(shows(&rt, "Unallocated plan fees"), "the end is in sight");
}

/// Analytics' choices file read at launch: one that can't be read is left
/// as found, and nothing is saved over it in that launch; a missing one is
/// written once a choice changes.
#[test]
fn an_unreadable_choices_file_is_kept_as_found_and_a_missing_one_is_written() {
    use alfonso_core::analytics::CHOICES_FILE;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::state::Options;

    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!(
        "alfonso-runs-choices-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join(CHOICES_FILE);
    let options = || Options {
        sample: true,
        ..Options::default()
    };
    let change_and_keep = |s: &mut App| {
        crate::panes::analytics::keep_changed(s, FIRST);
        s.data.analytics.tab = Tab::Runs;
        s.data.analytics.set_span(Span::Month);
        crate::panes::analytics::keep_changed(s, FIRST);
    };

    let found = br#"{"tab": "explore", "compare": "yes"}"#;
    std::fs::write(&file, found).unwrap();
    let mut s = App::with_config(options(), Some(&folder), false);
    assert_eq!(s.data.analytics.choices(), Default::default());
    assert!(s.panes.analytics.choices_file.is_none(), "writes are off");
    change_and_keep(&mut s);
    assert_eq!(std::fs::read(&file).unwrap(), found, "the file is as found");

    std::fs::remove_file(&file).unwrap();
    let mut s = App::with_config(options(), Some(&folder), false);
    assert_eq!(
        s.panes.analytics.choices_file.as_deref(),
        Some(file.as_path())
    );
    change_and_keep(&mut s);
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).expect("the choices are saved")).unwrap();
    assert_eq!(saved["later_tab"], "runs");
    assert_eq!(saved["span"], "month");
    std::fs::remove_dir_all(&folder).ok();
}
