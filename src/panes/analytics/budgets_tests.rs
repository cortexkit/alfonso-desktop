//! Budgets drawn and driven as a person sees it: its words in their order
//! on the page, the parts of the frame and the controls it leaves out, its keys,
//! and what each window's sight of it asks the daemon for.

use std::cell::Cell as Shared;
use std::rc::Rc;
use std::time::Instant;

use alfonso_core::analytics::{Tab, spend};
use alfonso_core::model::Source;
use alfonso_core::panes::settings::Page as SettingsPage;
use alfonso_core::panes::spending::{self as rules, computers, settings as limits, sync};
use alfonso_core::wire::Link;
use alfonso_core::wire::spend_limits::{self as wire, BACKSTOP};
use rune::{KeyEvent, Mods, Runtime};
use subc_client_rs::ConnectionState;

use super::super::budgets_scenes::{self, DAY_RESET, RECORDED, Sample};
use super::*;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::source::settings_reads::Request;
use crate::state::{FIRST, WindowId};

/// The second window's key.
const B: &str = "b";

fn ready(sample: Sample, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| budgets_scenes::stage(s, sample));
    settle(&mut rt, 3);
    rt
}

fn pane_of(rt: &Runtime<App>) -> u64 {
    rt.state
        .shown_panes(FIRST)
        .into_iter()
        .find_map(|(id, component)| (component == Component::Analytics).then_some(id))
        .expect("Analytics is in sight")
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn tops(seen: &[Seen], words: &[&str]) -> Vec<f32> {
    words
        .iter()
        .map(|words| {
            seen.iter()
                .find(|e| e.in_list && e.text.as_deref() == Some(*words))
                .unwrap_or_else(|| panic!("{words} is drawn"))
                .top
        })
        .collect()
}

/// An element the list built, with how far down the list its top sits:
/// where it was drawn plus how far the list was scrolled then.
struct Seen {
    top: f32,
    text: Option<String>,
    label: Option<String>,
    key: Option<String>,
    // The rail also says “Alfonsos”. Only descendants of the scroller
    // have positions in the budget list's reading order.
    in_list: bool,
    /// One of the list's lines itself, not an element inside one.
    line: bool,
}

impl Seen {
    fn says(&self, words: &str) -> bool {
        [&self.text, &self.label]
            .into_iter()
            .flatten()
            .any(|said| said.contains(words))
    }
}

/// Every element the window built while the list was scrolled from its
/// top to its end half a viewport at a time, each once: the list builds
/// only the lines near sight. An element's `scrolled` is how far the list
/// carried it, so its top in the list is that plus where it was drawn.
fn whole_list(rt: &mut Runtime<App>) -> Vec<Seen> {
    let scroller = super::super::scroll_key(pane_of(rt));
    let inside = format!("/{scroller}/");
    let list = format!("/{}", list_key(pane_of(rt)));
    let mut paths = std::collections::BTreeSet::new();
    let mut seen = Vec::new();
    let (mut asked, mut last) = (0., -1.);
    for _ in 0..400 {
        let to = scroller.clone();
        rt.update(move |_, tx| tx.scroll_to_instant(to, 0., asked));
        settle(rt, 2);
        let elements = rt.elements();
        let height = elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(scroller.as_str()))
            .expect("the list scrolls")
            .rect[3];
        let offset = elements
            .iter()
            .filter(|e| !e.exiting && e.path.contains(&inside))
            .map(|e| e.scrolled[1])
            .fold(0., f32::max);
        for e in elements.iter().filter(|e| !e.exiting) {
            if paths.insert(e.path.clone()) {
                seen.push(Seen {
                    top: e.rect[1] + e.scrolled[1],
                    text: e.text.clone(),
                    label: e.label.clone(),
                    key: e.key.clone(),
                    in_list: e.path.contains(&inside),
                    line: e
                        .path
                        .rsplit_once('/')
                        .is_some_and(|(parent, _)| parent.ends_with(&list)),
                });
            }
        }
        // A list that no longer moves is at its end.
        if offset <= last + 0.5 {
            return seen;
        }
        last = offset;
        asked = offset + height / 2.;
    }
    panic!("the list has no end")
}

fn anywhere(seen: &[Seen], words: &str) -> bool {
    seen.iter().any(|e| e.says(words))
}

/// The 100 extra rows in each named section, each a copy of a row the
/// sample has.
fn with_extra_rows(s: &mut App) {
    crate::shown::Shown::apply(&mut s.data.spending, |held| {
        let Some(Ok(read)) = held.read.as_mut() else {
            panic!("expected a report")
        };
        let status = &mut read.status;
        let sample = [&status.alfonso, &status.project, &status.sign_in]
            .into_iter()
            .flatten()
            .flat_map(|m| m.values())
            .next()
            .expect("a named limit")
            .clone();
        for rows in [
            &mut status.alfonso,
            &mut status.project,
            &mut status.sign_in,
        ] {
            let rows = rows.as_mut().expect("a readable section");
            for n in 0..100 {
                rows.insert(format!("extra-{n}"), sample.clone());
            }
        }
        true
    });
}

/// Rune's laid-out nodes once the window has committed its present state.
fn mounted(rt: &mut Runtime<App>) -> usize {
    rt.update(|_, _| {});
    rt.frame(0.);
    rt.stats.layout_nodes
}

const REMOTE: &str = "00000000000000000000000000000002";

#[test]
fn a_large_budget_list_mounts_only_the_rows_near_sight() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| {
        budgets_scenes::stage(s, Sample::InPeriod);
        with_extra_rows(s);
    });
    settle(&mut rt, 4);
    let Page::Shown(shown) = page(&rt.state) else {
        panic!("expected budgets")
    };
    assert!(
        shown.alfonsos.len() >= 100 && shown.projects.len() >= 100 && shown.sign_ins.len() >= 100
    );
    assert!(shows(&rt, "All paid usage"));
    let count = rt.stats.layout_nodes;
    println!(
        "{} budget rows, {count} mounted elements",
        shown.rows().count()
    );
    assert!(
        (1..=3_000).contains(&count),
        "Budgets mounted {count} elements"
    );

    // With a computer's Details open, at the top and at the far end.
    let pane = pane_of(&rt);
    let details = rect_of(&rt, &details_key(pane, REMOTE)).expect("Details");
    click(&mut rt, details);
    settle(&mut rt, 2);
    assert!(shows(&rt, computers::CHARGED), "the Details opened");
    let open = mounted(&mut rt);
    let rows = shown.rows().count();
    println!("{rows} budget rows with Details open: {open} mounted elements");
    assert!(
        (1..=3_000).contains(&open),
        "Budgets mounted {open} elements"
    );
    let scroller = super::super::scroll_key(pane);
    rt.update(move |_, tx| tx.scroll_to_instant(scroller, 0., 1e9));
    settle(&mut rt, 6);
    assert!(
        rect_of(&rt, &usage_key(pane)).is_some() && shows(&rt, rules::LIMITS_REACHED),
        "the far end is built"
    );
    let list = format!("/{}/", list_key(pane));
    let built: Vec<String> = rt
        .elements()
        .iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let (_, rest) = e.path.split_once(&list)?;
            (!rest.contains('/')).then(|| rest.to_owned())
        })
        .collect();
    let overall = format!("{}-row-overall", list_key(pane));
    assert!(!built.contains(&overall), "the top is let go: {built:?}");
    assert!(built.len() < rows / 2, "{} lines built", built.len());
    let end = mounted(&mut rt);
    println!("{rows} budget rows scrolled to the far end: {end} mounted elements");
    assert!((1..=3_000).contains(&end), "Budgets mounted {end} elements");

    // Scrolled from the top to the end, every row is built on the way, in
    // the order of the page's sections.
    let seen = whole_list(&mut rt);
    let prefix = format!("{}-row-", list_key(pane));
    let built: Vec<&str> = seen
        .iter()
        .filter(|e| e.line)
        .filter_map(|e| e.key.as_deref()?.strip_prefix(&prefix))
        .collect();
    assert_eq!(built.len(), rows, "{built:?}");
    let tops: Vec<f32> = seen
        .iter()
        .filter(|e| e.line && e.key.as_deref().is_some_and(|key| key.starts_with(&prefix)))
        .map(|e| e.top)
        .collect();
    let sections = [
        "overall",
        "every-alfonso",
        "alfonso-",
        "project-",
        "sign-in-",
    ];
    let section = |key: &str| sections.iter().position(|s| key.starts_with(s));
    let mut order: Vec<(f32, &str)> = tops.into_iter().zip(built).collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    let order: Vec<Option<usize>> = order.iter().map(|(_, key)| section(key)).collect();
    assert!(order.is_sorted() && !order.contains(&None), "{order:?}");

    // Back at the top the Details are still open, kept by the computer's
    // id while its line was let go, and the keyboard still reaches their
    // control and closes them.
    let scroller = super::super::scroll_key(pane);
    rt.update(move |_, tx| tx.scroll_to_instant(scroller, 0., 0.));
    settle(&mut rt, 6);
    assert!(shows(&rt, computers::CHARGED), "the Details stayed open");
    let control = details_key(pane, REMOTE);
    let focus = control.clone();
    rt.update(move |_, tx| tx.focus(focus, true));
    settle(&mut rt, 2);
    let elements = rt.elements();
    let focused = elements
        .iter()
        .find(|e| e.focused)
        .expect("a control holds the keyboard");
    assert_eq!(focused.key.as_deref(), Some(control.as_str()));
    assert_eq!(focused.label.as_deref(), Some("Details Workshop Desk"));
    key(&mut rt, Key::Text(" ".into()));
    assert!(!shows(&rt, computers::CHARGED), "Space closed the Details");
    assert!(rt.state.windows.get(FIRST).panes.budgets.open.is_empty());

    // With a row's editor open and its change held, under the bar pinned
    // below the list.
    let overall = rules::Scope::Overall;
    let opened = overall.clone();
    rt.update(move |s, tx| super::super::budget_edit::open_row(s, pane, &opened, tx));
    let window = rt.state.windows.first_id();
    let typed = overall.clone();
    rt.update(move |s, _| {
        let ticket = super::super::budget_edit::buffer(s, window, &typed)
            .expect("the editor is open")
            .ticket;
        super::super::budget_edit::typed(s, window, &typed, ticket, 0, "25".into());
    });
    settle(&mut rt, 3);
    let field = super::super::budget_edit::field_key(pane, &overall, 0);
    assert!(rect_of(&rt, &field).is_some(), "the editor is open");
    assert!(shows(&rt, "1 unsaved change"));
    let editing = mounted(&mut rt);
    println!("{rows} budget rows with an editor open: {editing} mounted elements");
    assert!(
        (1..=3_000).contains(&editing),
        "Budgets mounted {editing} elements"
    );
}

#[test]
fn budgets_shows_the_trackers_words_in_order() {
    let mut rt = ready(Sample::InPeriod, (1280., 800.));
    assert!(shows(&rt, "Daily reset at 00:00 \u{b7} UTC"));
    let pane = pane_of(&rt);
    let seen = whole_list(&mut rt);
    let order = [
        rules::BUDGETS_INTRO,
        rules::OVERALL,
        "All paid usage",
        computers::ACROSS_COMPUTERS,
        computers::BY_COMPUTER,
        computers::THIS_COMPUTER,
        "Workshop Desk",
        computers::ANOTHER_COMPUTER,
        rules::ALFONSOS,
        "Every Fonso",
        rules::EVERY_ALFONSO_ABOUT,
        rules::SUBSCRIPTIONS_SEE[0],
        rules::LIMITS_REACHED,
    ];
    let at = tops(&seen, &order);
    assert!(at.is_sorted(), "{order:?}\n{at:?}");
    assert!(anywhere(&seen, "Reported today at 08:00"));
    assert!(anywhere(&seen, "$11.00"), "the published total");
    // The link's words, and the link itself.
    assert!(anywhere(&seen, rules::SUBSCRIPTIONS_SEE[1]));
    assert!(
        seen.iter()
            .any(|e| e.key.as_deref() == Some(usage_key(pane).as_str()))
    );
    assert!(!anywhere(&seen, "Its own limits"));
}

#[test]
fn inherited_budgets_are_described_once_but_each_row_still_speaks_its_default() {
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| budgets_scenes::approved(s, budgets_scenes::State::Lower));
    settle(&mut rt, 3);
    let seen = whole_list(&mut rt);
    for words in [rules::EVERY_ALFONSO_ABOUT, rules::OWN_BUDGET] {
        assert!(seen.iter().any(|e| e.text.as_deref() == Some(words)));
    }
    assert!(
        !seen
            .iter()
            .any(|e| e.text.as_deref() == Some(rules::USES_DEFAULT))
    );
    assert!(seen.iter().any(|e| {
        e.label
            .as_deref()
            .is_some_and(|label| label.contains(rules::USES_DEFAULT))
    }));
}

#[test]
fn budgets_has_no_span_trail_or_time_note_and_mounts_its_edit_controls() {
    let mut rt = ready(Sample::InPeriod, (1280., 800.));
    let pane = pane_of(&rt);
    let elements = rt.elements();
    let range = format!("analytics-{pane}-range");
    assert!(
        !elements
            .iter()
            .any(|e| e.key.as_deref().is_some_and(|key| key.starts_with(&range))),
        "no date button or its arrows"
    );
    // Budgets is the sixth tab, with its key.
    let tab = elements
        .iter()
        .find(|e| e.key.as_deref() == Some(&format!("analytics-{pane}-tab-5")))
        .expect("the sixth tab");
    assert_eq!(tab.label.as_deref(), Some("Budgets"));
    // Budget rules… stands at the end of the tabs' line, pinned above the
    // list; Edit budget is in a row's own action column.
    let tab = rect_of(&rt, &format!("analytics-{pane}-tab-5")).unwrap();
    let rules_button =
        rect_of(&rt, &super::super::budget_draw::rules_key(pane)).expect("Budget rules…");
    assert!(rules_button[0] > tab[0] + tab[2], "after the tabs");
    assert!(
        (rules_button[1] + rules_button[3] / 2. - (tab[1] + tab[3] / 2.)).abs() < tab[3],
        "on the tabs' line"
    );
    let overall = super::super::budget_edit::edit_key(pane, &rules::Scope::Overall);
    let edit = rect_of(&rt, &overall).expect("Edit budget on the overall row");
    assert!(edit[1] > tab[1] + tab[3], "in the list, under the tabs");
    // Nowhere in the list, in words or a spoken label.
    let seen = whole_list(&mut rt);
    for words in ["Times in", spend::DRILL_HINT] {
        assert!(!anywhere(&seen, words), "{words}");
    }
    assert!(anywhere(&seen, "Edit budget"));
}

#[test]
fn budgets_keeps_the_title_and_tabs_above_its_scrolling_list() {
    let mut rt = ready(Sample::InPeriod, (1280., 640.));
    let pane = pane_of(&rt);
    let tab = rect_of(&rt, &format!("analytics-{pane}-tab-5")).unwrap();
    let reset = top_of(&rt, "Daily reset at 00:00 \u{b7} UTC").unwrap();
    let intro = top_of(&rt, rules::BUDGETS_INTRO).unwrap();
    rt.update(|_, tx| tx.scroll_to_instant(super::super::scroll_key(pane), 0., 300.));
    settle(&mut rt, 2);
    assert_eq!(rect_of(&rt, &format!("analytics-{pane}-tab-5")), Some(tab));
    assert_eq!(top_of(&rt, "Daily reset at 00:00 \u{b7} UTC"), Some(reset));
    assert!(
        top_of(&rt, rules::BUDGETS_INTRO).unwrap() < intro,
        "the list moved"
    );

    // Another tab keeps its frame in the list, as before.
    let overview = rect_of(&rt, &format!("analytics-{pane}-tab-0")).unwrap();
    click(&mut rt, overview);
    settle(&mut rt, 2);
    assert_eq!(rt.state.data.analytics.tab, Tab::Overview);
    assert!(rect_of(&rt, &format!("analytics-{pane}-range-earlier")).is_some());
    assert!(shows(&rt, "Times in"));
}

#[test]
fn budgets_says_none_is_set_in_its_own_words() {
    let mut rt = ready(Sample::NoLimits, (1280., 800.));
    assert!(shows(&rt, rules::BUDGETS_NONE_SET));
    assert!(rules::BUDGETS_NONE_SET.ends_with("To set one, choose Edit budget."));
    let seen = whole_list(&mut rt);
    assert!(!anywhere(&seen, rules::LIMITS_REACHED), "no empty section");
}

#[test]
fn budgets_show_a_damaged_tracker_instead_of_an_unread_list() {
    use alfonso_core::wire::{DamagedRead, spend_limits::Unread};
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        s.show_view_keyed("Analytics");
        s.data.analytics.tab = alfonso_core::analytics::Tab::Budgets;
        let damage = DamagedRead::from_refusal(
            "astrocyte",
            "store_damaged",
            "The spending limits are damaged.",
        )
        .unwrap();
        s.data.spending.take(Err(Unread::Damaged(damage)));
    });
    settle(&mut rt, 4);
    assert!(shows(&rt, "The spending limits are damaged."));
    assert!(rect_of(&rt, &crate::panes::damaged_doctor_key(pane_of(&rt))).is_some());
}

#[test]
fn budgets_shows_only_the_intro_and_a_notice_until_the_tracker_answers() {
    let mut rt = ready(Sample::Reading, (1280., 800.));
    assert!(shows(&rt, rules::BUDGETS_INTRO));
    assert!(shows(&rt, "Reading\u{2026}"));
    assert!(!shows(&rt, "All paid usage") && !shows(&rt, rules::OVERALL));
    rt.update(|s, _| {
        crate::shown::Shown::apply(&mut s.data.spending, |held| {
            held.take(Err(wire::Unread::NotRunning))
        });
    });
    settle(&mut rt, 2);
    assert!(shows(&rt, rules::NOT_RUNNING));
    assert!(!shows(&rt, "All paid usage"));
}

#[test]
fn budgets_says_each_gap_once_where_it_sits() {
    let mut rt = ready(Sample::Gaps, (1280., 800.));
    let seen = whole_list(&mut rt);
    let order = [
        "All paid usage",
        "Today \u{b7} This total couldn\u{2019}t be read.",
        computers::BY_COMPUTER,
        computers::LISTED_TWICE,
    ];
    assert!(tops(&seen, &order).is_sorted());
    assert!(anywhere(&seen, computers::AMOUNT_UNREAD));
    let said = |words: &str| {
        seen.iter()
            .filter(|e| e.text.as_deref() == Some(words))
            .count()
    };
    assert_eq!(said("Today \u{b7} This total couldn\u{2019}t be read."), 1);
    assert_eq!(said(computers::LISTED_TWICE), 1);
    // The month's total is the service's, whatever one computer's amount.
    assert!(anywhere(&seen, "$11.00"));
}

#[test]
fn an_ended_day_waits_for_its_new_total_and_the_month_stays() {
    let mut rt = ready(Sample::InPeriod, (1280., 800.));
    rt.update(|s, _| s.model.now = DAY_RESET);
    settle(&mut rt, 2);
    assert!(shows(&rt, rules::WAITING_TOTALS));
    assert!(shows(&rt, "$11.00"), "this month's total stays current");
}

#[test]
fn waiting_budget_cells_use_ellipses_and_share_one_visible_notice() {
    let mut rt = ready(Sample::InPeriod, (1280., 800.));
    assert!(!shows(&rt, rules::WAITING_TOTALS));
    rt.update(|s, _| s.model.now = DAY_RESET);
    settle(&mut rt, 2);
    let seen = whole_list(&mut rt);
    let count = |words| {
        seen.iter()
            .filter(|e| e.in_list && e.text.as_deref() == Some(words))
            .count()
    };
    assert_eq!(count(rules::WAITING_TOTALS), 1);
    assert_eq!(count(rules::WAITING), 0);
    assert!(count("\u{2026}") > 1);
    let order = [rules::BUDGETS_INTRO, rules::WAITING_TOTALS, rules::OVERALL];
    assert!(tops(&seen, &order).is_sorted());
    assert!(seen.iter().any(|e| {
        e.label
            .as_deref()
            .is_some_and(|label| label.contains("Today: Waiting for the new total."))
    }));
}

#[test]
fn the_sync_notice_shows_under_a_saved_stop() {
    let rt = ready(Sample::Stop, (1280., 800.));
    assert!(shows(&rt, sync::Sync::NotYet.lead()));
    assert!(shows(&rt, sync::STOPPED_UNTIL_SYNC));
}

#[test]
fn details_open_in_one_window_only() {
    let mut rt = ready(Sample::InPeriod, (1280., 800.));
    let pane = pane_of(&rt);
    let remote = "00000000000000000000000000000002";
    let details = rect_of(&rt, &details_key(pane, remote)).expect("Details");
    click(&mut rt, details);
    settle(&mut rt, 2);
    assert!(shows(&rt, computers::CHARGED) && shows(&rt, computers::DETAILS_NOTE));
    rt.update(|s, _| s.open_test_window(B));
    let b = second(&rt);
    assert!(
        rt.state
            .windows
            .get(FIRST)
            .panes
            .budgets
            .open
            .contains(&(pane, remote.into()))
    );
    assert!(rt.state.windows.get(b).panes.budgets.open.is_empty());
}

/// The Spending Tracker lists every Fonso that spent this month. One that is
/// archived can have no new budget, but its row has its name.
#[test]
fn an_archived_fonso_is_named_but_not_offered_a_budget() {
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        let agent = &mut s.model.agents[0];
        agent.place = Some(
            serde_json::from_value(serde_json::json!({
                "agent_id": agent.id,
                "status": "archived",
                "stale": false,
            }))
            .unwrap(),
        );
    });
    let agent = rt.state.model.agents[0].clone();
    crate::panes::settings::with_spending_inputs(&rt.state, |inputs| {
        assert!(inputs.agents.iter().all(|named| named.id != agent.id));
        assert!(
            inputs
                .every_agent
                .iter()
                .any(|named| named.id == agent.id && named.name == agent.name)
        );
    });
}

/// Key 5 shows Budgets; there the keys that move another tab's span,
/// pick, steps or chart do nothing, and key 1 finds them as they were.
#[test]
fn key_five_shows_budgets_and_leaves_every_other_tabs_choices() {
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| crate::analytics_scenes::live_analytics_scene(s));
    settle(&mut rt, 3);
    let pane = pane_of(&rt);
    let tab = rect_of(&rt, &format!("analytics-{pane}-tab-0")).unwrap();
    click(&mut rt, tab);
    key(&mut rt, Key::Down);
    let choices = |s: &App| {
        let held = &s.data.analytics;
        (
            held.choices(),
            held.filters(),
            held.picked.clone(),
            held.span,
        )
    };
    let before = choices(&rt.state);
    assert!(before.2.is_some(), "a row is picked");
    key(&mut rt, Key::Text("6".into()));
    assert_eq!(rt.state.data.analytics.tab, Tab::Budgets);
    for other in ["t", ",", ".", "m", "s", "c", "y", "x", "e", "j", "l"] {
        key(&mut rt, Key::Text(other.into()));
    }
    for other in [Key::Backspace, Key::Enter, Key::Down, Key::Right, Key::End] {
        key(&mut rt, other);
    }
    assert_eq!(rt.state.data.analytics.tab, Tab::Budgets);
    assert!(
        crate::panes::analytics::range::open_pane(&rt.state, crate::state::FIRST).is_none(),
        "no calendar opened"
    );
    key(&mut rt, Key::Text("1".into()));
    assert_eq!(rt.state.data.analytics.tab, Tab::Overview);
    let after = choices(&rt.state);
    assert_eq!(
        (after.0.span, after.0.metric, after.0.compare, after.0.split),
        (
            before.0.span,
            before.0.metric,
            before.0.compare,
            before.0.split
        )
    );
    assert_eq!((after.1, after.2, after.3), (before.1, before.2, before.3));
}

#[test]
fn layout_follows_the_panes_width_at_the_reference_sizes() {
    assert_eq!(layout(BUDGETS_REGULAR_MIN).amount, BUDGETS_AMOUNT);
    let compact = layout(BUDGETS_REGULAR_MIN - 1.);
    assert_eq!(
        (compact.amount, compact.wrapped),
        (BUDGETS_AMOUNT_COMPACT, false)
    );
    assert!(!layout(BUDGETS_COMPACT_MIN).wrapped);
    assert!(layout(BUDGETS_COMPACT_MIN - 1.).wrapped);
    for (size, regular) in [
        ((980., 640.), false),
        ((1280., 800.), true),
        ((1728., 1080.), true),
    ] {
        let rt = ready(Sample::InPeriod, size);
        let pane = pane_of(&rt);
        let [_, _, width, _] =
            rect_of(&rt, &crate::holder::pane_key(pane)).expect("the pane was laid out");
        let lay = layout(width);
        assert_eq!(lay.amount == BUDGETS_AMOUNT, regular, "{size:?}: {width}");
        assert!(!lay.wrapped, "{size:?}: {width}");
    }
}

fn second(rt: &Runtime<App>) -> WindowId {
    rt.state.windows.ids()[1]
}

/// What the Settings driver asked for since the calls were last cleared.
fn calls(rt: &Runtime<App>) -> &[Request] {
    rt.state.settings_reads.calls.as_deref().unwrap()
}

fn reads_of(calls: &[Request], key: &alfonso_core::wire::settings::DraftKey) -> usize {
    calls
        .iter()
        .filter(|call| matches!(call, Request::Shows(read) if read.key() == key))
        .count()
}

/// Nothing only the person may cause: no plan, apply or plan given back.
fn protected(calls: &[Request]) -> usize {
    calls
        .iter()
        .filter(|call| {
            matches!(
                call,
                Request::LevelPlan { .. } | Request::LevelApply { .. } | Request::Discard(_)
            )
        })
        .count()
}

/// Budgets staged in a window whose Settings calls are recorded, not sent,
/// showing another place and with no link yet. The sign-ins the sample
/// holds are dropped, so Budgets' entry finds them cold.
fn recorded_budgets() -> Runtime<App> {
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(Instant::now());
        budgets_scenes::stage(s, Sample::InPeriod);
        s.show_view_keyed("Rooms");
        s.data.settings.credential_keys = Default::default();
    });
    settle(&mut rt, 3);
    rt.update(|s, _| s.settings_reads.calls.as_mut().unwrap().clear());
    rt
}

fn link(s: &mut App) {
    *s.data.link = Link::Connected {
        modules: 5,
        ready: 5,
    };
}

/// Budgets in sight keeps the Spending Tracker's reads and watch going,
/// reads its settings and, on entry while none are held, the vault's
/// sign-ins once; hidden, it asks for nothing more.
#[test]
fn budgets_in_sight_reads_its_settings_and_the_sign_ins_once() {
    let mut rt = recorded_budgets();
    assert!(!in_sight(&rt.state), "not shown yet");
    rt.update(|s, _| {
        link(s);
        s.show_view_keyed("Analytics");
    });
    settle(&mut rt, 4);
    assert!(in_sight(&rt.state) && shown_in(&rt.state, FIRST));
    let spending = limits::key();
    assert_eq!(reads_of(calls(&rt), &spending), 1);
    let vault = |rt: &Runtime<App>| {
        calls(rt)
            .iter()
            .filter(|call| **call == Request::Connectors)
            .count()
    };
    assert_eq!(vault(&rt), 1, "the cold sign-in list is read on entry");
    settle(&mut rt, 6);
    assert_eq!(vault(&rt), 1, "and not again on a redraw");
    assert_eq!(reads_of(calls(&rt), &spending), 1);

    // Hidden: another tab, then another place.
    rt.update(|s, _| s.data.analytics.tab = Tab::Overview);
    assert!(!in_sight(&rt.state));
    rt.update(|s, _| s.data.analytics.tab = Tab::Budgets);
    assert!(in_sight(&rt.state));
    rt.update(|s, _| s.show_view_keyed("Rooms"));
    settle(&mut rt, 2);
    assert!(!in_sight(&rt.state));
    assert_eq!(protected(calls(&rt)), 0);
}

/// A window that only looks borrows no trust: Budgets there beside the
/// Spending Tracker's own Settings page in a trusted window, and the other
/// way round, makes nothing only the person may cause, before or after the
/// link comes back. The trusted window keeps its own reads when the other
/// only looks from then on, and when it closes.
#[test]
fn a_window_that_only_looks_makes_nothing_protected_beside_one_that_may() {
    let settings_shown = |rt: &Runtime<App>, window: WindowId| {
        rt.state
            .shown_panes(window)
            .iter()
            .any(|(_, part)| *part == crate::views::Component::Settings)
    };
    for looking_shows_budgets in [true, false] {
        let mut rt = recorded_budgets();
        rt.update(|s, _| s.open_test_window(B));
        let b = second(&rt);
        let (budgets, settings) = if looking_shows_budgets {
            (Some(B), None)
        } else {
            (None, Some(B))
        };
        rt.set_window_key(budgets);
        rt.update(|s, tx| {
            s.data.analytics.tab = Tab::Budgets;
            s.open_view("Analytics", tx);
        });
        rt.set_window_key(settings);
        rt.update(|s, tx| {
            crate::panes::settings::open(s, SettingsPage::Module(limits::MODULE.into()), tx);
            link(s);
        });
        let both = |rt: &mut Runtime<App>| {
            for window in [None, Some(B)] {
                rt.set_window_key(window);
                settle(rt, 3);
            }
            rt.set_window_key(None);
        };
        both(&mut rt);
        let settings_window = if looking_shows_budgets {
            rt.state.windows.first_id()
        } else {
            b
        };
        // From here on the second window only looks.
        rt.update(|s, _| s.windows.get_mut(b).gate.look_only());
        both(&mut rt);
        assert!(in_sight(&rt.state) && settings_shown(&rt, settings_window));
        assert_eq!(reads_of(calls(&rt), &limits::key()), 1, "one read for both");
        for state in [
            ConnectionState::Dropped,
            ConnectionState::Restored { epoch: 2 },
        ] {
            rt.update(|s, _| crate::source::connection::connection_changed(&mut s.data, state));
            both(&mut rt);
        }
        assert!(
            in_sight(&rt.state) && settings_shown(&rt, settings_window),
            "both are still wanted after the link returns"
        );
        assert_eq!(protected(calls(&rt)), 0);

        // The first window keeps its own sight when the other closes.
        rt.update(|s, _| s.windows.remove(b));
        settle(&mut rt, 3);
        if looking_shows_budgets {
            assert!(!in_sight(&rt.state));
            assert!(settings_shown(&rt, rt.state.windows.first_id()));
        } else {
            assert!(in_sight(&rt.state) && shown_in(&rt.state, FIRST));
        }
        assert_eq!(protected(calls(&rt)), 0);
    }
}

/// Another window showing Budgets keeps it in sight while this one shows
/// something else.
#[test]
fn budgets_in_another_window_keeps_its_reads() {
    let mut rt = recorded_budgets();
    rt.update(|s, _| {
        s.open_test_window(B);
        let b = s.windows.ids()[1];
        s.show_view_in(b, "Analytics");
    });
    let b = second(&rt);
    assert!(!shown_in(&rt.state, FIRST) && shown_in(&rt.state, b));
    assert!(in_sight(&rt.state));
    rt.update(|s, _| s.windows.remove(b));
    assert!(!in_sight(&rt.state));
}

/// A visible Budgets tab wakes at the reset and reads once. If the tracker
/// still reports the old period, wait for the usual refresh interval before
/// reading again. A hidden tab schedules no wake.
#[test]
fn a_passed_reset_reads_once_then_only_on_the_backstop() {
    let mut rt = ready(Sample::InPeriod, (1280., 800.));
    let clock = Rc::new(Shared::new(DAY_RESET - 5_000));
    rt.update(|s, _| {
        s.model.source = Source::Live;
        s.test_clock = Some(clock.clone());
    });
    let due = |rt: &mut Runtime<App>| {
        let mut due = Some(0);
        rt.update(|s, tx| due = clock_due(s, tx));
        due
    };
    assert_eq!(due(&mut rt), None, "not yet");
    clock.set(DAY_RESET);
    assert_eq!(due(&mut rt), Some(DAY_RESET));
    // Hidden: no wake and no clock of its own.
    rt.update(|s, _| s.data.analytics.tab = Tab::Overview);
    assert_eq!(due(&mut rt), None);

    let status = match rt.state.data.spending.read.as_ref() {
        Some(Ok(read)) => read.status.clone(),
        _ => panic!("the sample is held"),
    };
    assert_eq!(rules::ended_reset(&status, RECORDED), None);
    let ended = rules::ended_reset(&status, DAY_RESET);
    assert_eq!(ended, Some(DAY_RESET));
    let now = Instant::now();
    let held = &mut rt.state.data.spending;
    held.apply_watch(wire::WatchEvent::Attached);
    assert_eq!(held.due_after(now, None), None, "a quiet watch");
    assert!(
        held.begin_after(now, ended).is_some(),
        "one read at the reset"
    );
    assert!(held.begin_after(now, ended).is_none(), "one at a time");
    // The tracker hasn't started its new day yet: the same reply comes back.
    held.take(Ok(wire::Read {
        status,
        events: Vec::new(),
        cursor: None,
        unreadable: Vec::new(),
    }));
    assert_eq!(held.due_after(now, ended), Some(BACKSTOP));
    assert!(held.begin_after(now, ended).is_none(), "no loop");
    assert!(held.begin_after(now + BACKSTOP, ended).is_some());
}

/// Even the largest allowed limit must leave the next period legible.
#[test]
fn large_amounts_stay_in_their_period_column() {
    for (width, height) in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        let mut rt = window_of((width, height));
        rt.update(|s, _| {
            budgets_scenes::stage(s, Sample::InPeriod);
            let held = crate::shown::Shown::quiet(&mut s.data.spending);
            let overall = &mut held.read.as_mut().unwrap().as_mut().unwrap().status.overall;
            for value in [&mut overall.day, &mut overall.month] {
                let period = value.as_mut().expect("a current period");
                period.limit_nanos = Some(money::MAX_CENTS * money::NANOS_PER_CENT);
                period.priced_nanos = (money::MAX_CENTS - 1) * money::NANOS_PER_CENT;
                period.held_nanos = 0;
                period.estimated_nanos = 0;
            }
        });
        settle(&mut rt, 4);
        let pane = pane_of(&rt);
        let elements = rt.elements();
        for words in ["$999,999.99", "of $1,000,000.00"] {
            let mut cells: Vec<_> = elements
                .iter()
                .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
                .map(|e| e.rect)
                .collect();
            assert_eq!(cells.len(), 2, "{words}");
            cells.sort_by(|a, b| a[0].total_cmp(&b[0]));
            for (period, [left, _, w, _]) in ["day", "month"].into_iter().zip(cells) {
                let [x, _, column, _] =
                    rect_of(&rt, &format!("{}-row-overall-{period}-bar", list_key(pane))).unwrap();
                assert!(
                    w > 0. && left >= x - 1. && left + w <= x + column + 1.,
                    "{width} {period}: {words} at {left} width {w}, expected column at {x} width {column}"
                );
            }
        }
    }
}

/// A bar fills the share of its limit spent: nothing at all for nothing
/// spent, and the true share otherwise.
#[test]
fn a_meter_fills_exactly_its_share() {
    const SIZE: (u32, u32) = (1280, 1000);
    let mut rt = ready(Sample::InPeriod, (SIZE.0 as f32, SIZE.1 as f32));
    let pane = pane_of(&rt);
    let Page::Shown(shown) = page(&rt.state) else {
        panic!("expected budgets")
    };
    let empty = shown
        .alfonsos
        .iter()
        .find(|row| row.day.spent == rules::Spent::Cents(0) && row.day.bar.is_some())
        .expect("a limit with nothing spent today");
    let overall = &shown.overall[0];
    let part = overall.day.bar.expect("a bar").part;
    assert!(part > 0.5 && part < 1., "{part}");
    let bar = |row: &Row| format!("{}-row-{}-day", list_key(pane), scope_key(&row.scope));
    let track = |row: &Row| rect_of(&rt, &format!("{}-bar", bar(row))).expect("a track");
    let fill = |row: &Row| rect_of(&rt, &format!("{}-fill", bar(row)));
    assert_eq!(fill(empty), None, "nothing spent draws no fill");
    let [_, _, whole, _] = track(overall);
    let [_, _, filled, _] = fill(overall).expect("a fill");
    assert!(
        (filled / whole - part).abs() < 0.01,
        "{filled} of {whole} for {part}"
    );
    let (empty, full) = (track(empty), track(overall));

    // And as the pixels have it: the empty track's start looks like its
    // end, while the full one's start is the fill's colour.
    let image = crate::screen_tests::gpu::Pictures::sized(SIZE.0, SIZE.1).capture(&mut rt);
    let at = |x: f32, y: f32| {
        let start = (y.round() as usize * SIZE.0 as usize + x.round() as usize) * 4;
        <[u8; 3]>::try_from(&image[start..start + 3]).unwrap()
    };
    let ends = |[x, y, w, h]: [f32; 4]| {
        assert!(y + h < SIZE.1 as f32, "the bar is on screen");
        let middle = y + h / 2.;
        (at(x + S4, middle), at(x + w - S4, middle))
    };
    let (start, end) = ends(empty);
    assert_eq!(
        start, end,
        "nothing spent: the track is empty from end to end"
    );
    let (start, end) = ends(full);
    assert_ne!(start, end, "spent: the fill starts the track");
}
