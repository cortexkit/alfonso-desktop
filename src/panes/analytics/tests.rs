use super::*;
use alfonso_core::{model::Source, wire::analytics::report::Grouping};
use rune::Runtime;

use crate::screen_tests::{click, press_return, recessed, rect_of, settle, top_of, window_of};

fn pane_id(rt: &Runtime<App>) -> u64 {
    rt.state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == Component::Analytics)
        .unwrap()
        .0
}

#[test]
fn analytics_damaged_first_read_keeps_tabs_and_calls_the_doctor() {
    use crate::dialog::Dialog;

    let words = "The spending records can't be opened, because their database is damaged. New spending isn't recorded, and spending limits can't be checked.";
    for keyboard in [false, true] {
        let mut rt = window_of((1160., 700.));
        rt.update(|s, _| crate::analytics_scenes::damaged(s, false));
        settle(&mut rt, 3);
        let pane = pane_id(&rt);
        let key = crate::panes::damaged_doctor_key(pane);
        assert!(
            top_of(&rt, words).expect("damaged notice") > top_of(&rt, "Explore").expect("kept tab")
        );
        if keyboard {
            rt.update(move |_, tx| tx.focus(crate::holder::pane_key(pane), false));
            settle(&mut rt, 2);
            press(&mut rt, Key::Tab);
            press(&mut rt, Key::Tab);
            press_return(&mut rt, false);
        } else {
            let button = rect_of(&rt, &key).expect("Call the doctor");
            click(&mut rt, button);
        }
        settle(&mut rt, 3);
        assert!(matches!(
            &*rt.state.windows.first().dialog,
            Some(Dialog::Doctor(_))
        ));
        assert!(top_of(&rt, "Called from Analytics.").is_some());
    }
}

#[test]
fn analytics_damaged_refresh_keeps_the_values_until_a_good_read_heals_it() {
    let mut rt = window_of((1160., 700.));
    let ask = std::rc::Rc::new(std::cell::RefCell::new(None));
    let saved = ask.clone();
    rt.update(move |s, _| {
        *saved.borrow_mut() = Some(crate::analytics_scenes::replay_damaged(s, true))
    });
    settle(&mut rt, 3);
    let pane = pane_id(&rt);
    let key = crate::panes::damaged_doctor_key(pane);
    assert!(rect_of(&rt, &key).is_some());
    let metric = format!("analytics-{pane}-metric-Deduced cost");
    assert!(rect_of(&rt, &metric).is_some());

    let ask = ask.borrow_mut().take().unwrap();
    rt.update(move |s, _| {
        s.data
            .analytics
            .reports
            .apply(&ask, Ok(crate::analytics_scenes::damaged_scene_values()));
    });
    settle(&mut rt, 3);
    assert!(rect_of(&rt, &key).is_none());
    assert!(rect_of(&rt, &metric).is_some());
}

#[test]
fn an_estimated_analytics_scale_label_stays_one_line() {
    let mut rt = window_of((1000., 700.));
    rt.update(|s, _| crate::analytics_scenes::analytics_estimate_scene(s));
    settle(&mut rt, 3);
    let pane = pane_id(&rt);
    let elements = rt.elements();
    let label = |index| {
        let key = format!("analytics-{pane}-scale-{index}");
        elements
            .iter()
            .find(|el| el.key.as_deref() == Some(&key))
            .unwrap()
    };
    assert_eq!(label(0).text.as_deref(), Some("≈ $125.40"));
    assert_eq!(
        label(0).rect[3],
        label(2).rect[3],
        "the scale's estimate wrapped"
    );
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

/// A live window has no recorded time, so the days of the chart are counted
/// from the model's clock. That clock is in milliseconds: read as seconds it
/// lands tens of thousands of years ahead, and every day drawn is empty.
#[test]
fn a_live_window_counts_its_days_from_the_models_clock() {
    let mut rt = window_of((1400., 820.));
    let at_ms = 1_800_000_046_000;
    rt.update(|s, _| {
        s.panes.analytics.replay_at = None;
        s.model.now = at_ms;
    });
    assert_eq!(at(&rt.state).timestamp_millis(), at_ms);
}

#[test]
fn pinned_overview_draws_ledger_figures_chart_and_lists_in_order() {
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| crate::analytics_scenes::live_analytics_scene(s));
    settle(&mut rt, 3);
    let pane = pane_id(&rt);
    assert!(recessed(&rt, pane));
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.label.as_deref() == Some("Deduced cost: about $0.65")),
        "the served sum is spoken as an estimate"
    );
    let card = top_of(&rt, "≈ $0.65").expect("cost draw from totals");
    // Every call of the sample names whom it was for, so nothing is said of it.
    assert!(!rt.elements().iter().any(|el| {
        let words = el.text.as_deref().unwrap_or_default();
        words.contains("which Fonso or project")
    }));
    let chart = top_of(&rt, "Deduced cost per day").expect("chart header");
    let lists = top_of(&rt, "Fonsos").expect("first ranked list");
    assert!(card < chart && chart < lists);
    assert!(
        rt.elements().iter().any(|el| {
            el.key
                .as_ref()
                .is_some_and(|key| key.starts_with(&format!("analytics-{pane}-bar-")))
                && el
                    .label
                    .as_ref()
                    .is_some_and(|label| label.contains("beta: ≈ $0.43"))
        }),
        "the chart labels one stack with the pinned model's share"
    );
    assert!(top_of(&rt, "Biggest changes").is_some());
}

#[test]
fn arrows_and_letter_keys_reach_rows_and_every_frame_choice() {
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| crate::analytics_scenes::live_analytics_scene(s));
    settle(&mut rt, 3);
    let pane = pane_id(&rt);
    let tab = rect_of(&rt, &format!("analytics-{pane}-tab-0")).expect("Overview tab");
    click(&mut rt, tab);
    let expected = rt.state.data.analytics.targets(at(&rt.state));
    assert!(expected.len() > 2);
    press(&mut rt, Key::Down);
    assert_eq!(rt.state.data.analytics.picked.as_ref(), expected.first());
    press(&mut rt, Key::Right);
    assert_eq!(rt.state.data.analytics.picked.as_ref(), expected.get(1));
    press(&mut rt, Key::End);
    assert_eq!(rt.state.data.analytics.picked.as_ref(), expected.last());
    press(&mut rt, Key::Home);
    assert_eq!(rt.state.data.analytics.picked.as_ref(), expected.first());
    for (key, index) in [("j", 1), ("k", 0), ("l", 1), ("h", 0)] {
        press(&mut rt, Key::Text(key.into()));
        assert_eq!(rt.state.data.analytics.picked.as_ref(), expected.get(index));
    }

    press(&mut rt, Key::Text("m".into()));
    assert!(top_of(&rt, "At API list price per day").is_some());
    press(&mut rt, Key::Text("c".into()));
    assert!(rt.state.data.analytics.compare);
    press(&mut rt, Key::Text("s".into()));
    assert_eq!(rt.state.data.analytics.split(), Grouping::Alfonso);
    press(&mut rt, Key::Text("2".into()));
    assert_eq!(rt.state.data.analytics.tab, Tab::Explore);
    assert!(top_of(&rt, "Fonsos").is_none());
    press(&mut rt, Key::Text("y".into()));
    assert_eq!(
        rt.state.data.analytics.explore(),
        (Grouping::Alfonso, Grouping::Harness)
    );
    press(&mut rt, Key::Text("x".into()));
    assert_eq!(
        rt.state.data.analytics.explore(),
        (Grouping::Alfonso, Grouping::Runner)
    );
    press(&mut rt, Key::Text("4".into()));
    assert_eq!(rt.state.data.analytics.tab, Tab::Plans);
    press(&mut rt, Key::Text("1".into()));
    assert_eq!(rt.state.data.analytics.tab, Tab::Overview);
    press(&mut rt, Key::Text("t".into()));
    assert!(rect_of(&rt, "analytics-range-panel").is_some());
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.data.analytics.span, rules::Span::Month);
}

#[test]
fn plain_unread_and_refused_states_keep_the_frame_and_speak_core_words() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| crate::pane_alone(s, Component::Analytics));
    settle(&mut rt, 2);
    let pane = pane_id(&rt);
    assert!(top_of(&rt, "Spend appears once the app reaches CortexKit.").is_some());
    assert!(top_of(&rt, "Reading…").is_none());
    rt.update(|s, _| s.model.source = Source::Live);
    settle(&mut rt, 2);
    assert!(top_of(&rt, "Reading…").is_some());
    assert!(recessed(&rt, pane));

    let refusal = "Spending Tracker can’t split by that yet.";
    rt.update(|s, _| {
        let ledger = &mut s.data.analytics;
        let key = ledger.key(vec![ledger.split()], false, rules::spend::RowUse::Buckets);
        let ask = ledger.reports.begin(&key, rules::now(), "UTC").unwrap();
        ledger.reports.apply(
            &ask,
            Err(alfonso_core::wire::analytics::Failure::Transport(
                refusal.into(),
            )),
        );
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, refusal).is_some());
    assert!(top_of(&rt, "Reading…").is_none());
    assert!(recessed(&rt, pane));
    assert!(rect_of(&rt, &format!("analytics-{pane}-tab-0")).is_some());
}

#[test]
fn a_bar_shows_the_exact_bucket_words_on_pointer_entry_without_waiting() {
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| crate::analytics_scenes::live_analytics_scene(s));
    settle(&mut rt, 3);
    let prefix = format!("analytics-{}-bar-", pane_id(&rt));
    let bar = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_ref().is_some_and(|key| key.starts_with(&prefix)))
        .expect("a recorded bucket");
    let [x, y, w, h] = bar.rect;
    rt.pointer_move(x + w / 2., y + h / 2.);
    rt.frame(0.);
    let (help, _) = rt
        .help_tooltip()
        .expect("the plot help appears without advancing the clock");
    assert!(help.contains("beta: ≈ $0.43\nalpha: ≈ $0.22"));
    rt.pointer_move(0., 0.);
    rt.frame(0.);
    assert!(rt.help_tooltip().is_none());
}

#[test]
fn a_saved_tab_opens_as_saved() {
    let folder = std::env::temp_dir().join(format!("alfonso-analytics-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for (name, tab) in [("explore", Tab::Explore), ("plans", Tab::Plans)] {
        std::fs::write(
            folder.join(rules::CHOICES_FILE),
            format!(r#"{{"span": "today", "tab": "{name}", "metric": "tokens", "compare": true}}"#),
        )
        .unwrap();
        let mut held = Analytics::default();
        assert_eq!(
            load(Some(&folder), &mut held),
            Some(folder.join(rules::CHOICES_FILE))
        );
        assert_eq!(held.tab, tab);
        assert_eq!(held.span, rules::Span::Today);
        assert!(held.compare);
    }
    std::fs::remove_dir_all(&folder).ok();
}

/// Checks the recorded cells, including empty intersections, and all three kinds of total.
#[test]
fn pinned_explore_draws_the_crossed_report_and_totals() {
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| crate::analytics_scenes::analytics_explore_scene(s));
    settle(&mut rt, 3);
    let pane = pane_id(&rt);
    assert!(recessed(&rt, pane));
    let heading = top_of(&rt, "Model ↓ Fonso →").unwrap();
    let first = top_of(&rt, "beta").unwrap();
    let second = top_of(&rt, "alpha").unwrap();
    // The table's own total is the last of its figure: the line over the
    // table, which Show runs opens, says the same total with nothing picked.
    let total = rt
        .elements()
        .iter()
        .filter(|el| !el.exiting && el.text.as_deref() == Some("≈ $0.65"))
        .map(|el| el.rect[1])
        .fold(f32::MIN, f32::max);
    assert!(heading < first && first < second && second < total);
    for (words, count) in [("≈ $0.43", 3), ("≈ $0.22", 3), ("≈ $0.65", 2)] {
        assert_eq!(
            rt.elements()
                .iter()
                .filter(|el| el.text.as_deref() == Some(words))
                .count(),
            count,
            "{words}"
        );
    }
    let spoken: Vec<_> = rt
        .elements()
        .into_iter()
        .filter_map(|el| el.label)
        .collect();
    assert!(
        spoken
            .iter()
            .any(|words| words.starts_with("beta, No Fonso named:"))
    );
    assert!(
        spoken
            .iter()
            .any(|words| words == "beta, agent_fixture: none")
    );

    let values = rect_of(&rt, &format!("analytics-{pane}-values")).unwrap();
    click(&mut rt, values);
    assert!(top_of(&rt, "At API list price").is_some());
}

fn explore_window(size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| crate::analytics_scenes::analytics_explore_scene(s));
    settle(&mut rt, 3);
    rt
}

#[test]
fn explore_picks_keep_the_controls_and_figures_in_place() {
    use rune::accesskit::Action;

    for width in [1440., 1100., 820., 420.] {
        let mut rt = explore_window((width, 900.));
        let pane = pane_id(&rt);
        let keys = [
            format!("analytics-{pane}-rows"),
            format!("analytics-{pane}-columns"),
            format!("analytics-{pane}-values"),
            super::explore::show_runs_key(pane),
            format!("analytics-{pane}-explore-grid"),
        ];
        let rects = |rt: &Runtime<App>| {
            keys.each_ref()
                .map(|key| rect_of(rt, key).unwrap_or_else(|| panic!("{key} at {width}")))
        };
        let before = rects(&rt);
        if width == 420. {
            assert!(
                before[3][1] >= before[2][1] + before[2][3],
                "Show runs has its own row"
            );
        } else {
            let center_y = |r: [f32; 4]| r[1] + r[3] / 2.;
            assert_eq!(
                center_y(before[3]),
                center_y(before[2]),
                "one line at {width}"
            );
        }
        let model = spend::explore(
            &rt.state.data.analytics,
            &spend::Names::of(&rt.state.data.fleet),
            &rt.state.data.machines(),
            rt.state.sample(),
        )
        .table
        .unwrap();
        for pick in [&model.rows[0].heading.pick, &model.rows[0].cells[0].pick] {
            let target = &pick.as_ref().unwrap().target;
            let key = target_key(pane, target);
            assert!(
                rt.accessibility_action(&key, Action::Click, None),
                "{key} at {width}"
            );
            for _ in 0..10 {
                settle(&mut rt, 1);
                if rt.state.data.analytics.picked.as_ref() == Some(target) {
                    break;
                }
            }
            assert_eq!(rt.state.data.analytics.picked.as_ref(), Some(target));
            assert_eq!(
                rects(&rt),
                before,
                "picking {target:?} moved the layout at {width}"
            );
        }
    }
}

#[test]
fn explore_puts_its_notes_below_the_table_in_reading_order() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| crate::analytics_scenes::analytics_explore_notes_scene(s));
    let notes = [
        "Not included: Workshop is offline.",
        "The monthly credit for January and February 2025 isn’t taken off, because your computers have different settings for 2 keys.",
        "Paid credit before adjustments: $0.01",
        "1 of 19 calls doesn’t say which Fonso or project it was for.",
    ];
    for _ in 0..10 {
        if top_of(&rt, notes[3]).is_some() {
            break;
        }
        settle(&mut rt, 1);
    }
    let pane = pane_id(&rt);
    let grid = rect_of(&rt, &format!("analytics-{pane}-explore-grid")).unwrap();
    let tops =
        notes.map(|words| top_of(&rt, words).unwrap_or_else(|| panic!("missing note: {words}")));
    assert!(tops[0] > grid[1] + grid[3]);
    assert!(tops.windows(2).all(|pair| pair[0] < pair[1]), "{tops:?}");
}

#[test]
fn the_notice_that_the_figures_are_old_stays_above_them() {
    use alfonso_core::wire::analytics::{Failure, report::report};

    for tab in [Tab::Overview, Tab::Explore] {
        let mut rt = window_of((1440., 900.));
        rt.update(move |s, _| {
            s.show_view_keyed("Analytics");
            let now = at(s);
            let held = &mut s.data.analytics;
            held.tab = tab;
            let report = report(include_bytes!(
                "../../../fixtures/analytics-reads-v4/plan.json"
            ))
            .unwrap();
            for key in held.wanted().into_iter().filter(|key| !key.previous) {
                let ask = held.reports.begin(&key, now, "UTC").unwrap();
                held.reports.apply(&ask, Ok(report.clone()));
                held.reports
                    .apply(&ask, Err(Failure::Transport("Test read failed.".into())));
            }
        });
        let notice = "Showing the last read. The latest failed: Test read failed.";
        for _ in 0..10 {
            if top_of(&rt, notice).is_some() {
                break;
            }
            settle(&mut rt, 1);
        }
        let pane = pane_id(&rt);
        let key = if tab == Tab::Explore {
            format!("analytics-{pane}-explore-grid")
        } else {
            format!("analytics-{pane}-metric-Deduced cost")
        };
        let [_, figures, _, _] = rect_of(&rt, &key).expect("figures from the last read");
        assert!(top_of(&rt, notice).unwrap() < figures, "{tab:?}");
    }
}

#[test]
fn analytics_explore_draws_the_held_table_and_coverage_in_the_first_frame_back() {
    use alfonso_core::wire::analytics::{computers::Computers, report::report_scoped};
    use chrono::{TimeZone as _, Utc};
    use std::time::{Duration, Instant};

    let at = Utc.with_ymd_and_hms(2026, 11, 20, 12, 0, 0).unwrap();
    let clock = Instant::now();
    let cases: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/analytics-fleet-v1/cases.json"
    ))
    .unwrap();
    let case = cases["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "peer-offline")
        .unwrap();
    let bytes = serde_json::to_vec(&case["exchanges"][0]["reply"]).unwrap();
    let reply = report_scoped(&bytes, Computers::All).unwrap();
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| {
        crate::pane_alone(s, Component::Analytics);
        s.model.source = Source::Live;
        s.panes.analytics.replay_at = Some(at.with_timezone(&s.zone()));
        let held = &mut s.data.analytics;
        held.apply_shortcut(Shortcut::Tab(Tab::Explore));
        held.set_computers(Computers::All);
        held.set_span(rules::Span::ThisMonth);
        held.set_dimension(true, Grouping::Model);
        held.set_dimension(false, Grouping::Workload);
        let read = held
            .begin_reads_on(at, "UTC", clock, 1)
            .reports
            .pop()
            .unwrap();
        assert!(held.apply_report_received(&read, Ok(reply.clone()), 1, at, "UTC", clock));
    });
    settle(&mut rt, 3);
    let pane = pane_id(&rt);
    let total = format!("analytics-{pane}-grand-total");
    let coverage = spend::explore(
        &rt.state.data.analytics,
        &spend::Names::default(),
        &rt.state.data.machines(),
        false,
    )
    .computers
    .unwrap()
    .words;
    assert!(top_of(&rt, "alpha").is_some());
    assert!(top_of(&rt, &coverage).is_some());

    let choose_row = |rt: &mut Runtime<App>, name| {
        click_control(rt, &format!("analytics-{pane}-rows"));
        let item = rt
            .elements()
            .into_iter()
            .find(|item| {
                !item.exiting && item.role == "menuitemradio" && item.label.as_deref() == Some(name)
            })
            .expect("row dimension in menu");
        click(rt, item.rect);
    };
    choose_row(&mut rt, "Provider");
    assert!(
        rect_of(&rt, &total).is_none(),
        "the other table has no answer yet"
    );
    rt.update(|s, _| {
        let held = &mut s.data.analytics;
        let read = held
            .begin_reads_on(at, "UTC", clock, 1)
            .reports
            .pop()
            .unwrap();
        assert!(held.apply_report_received(&read, Ok(reply), 1, at, "UTC", clock));
    });
    rt.frame(0.);
    assert!(rect_of(&rt, &total).is_some());
    assert!(top_of(&rt, "alpha").is_none());

    choose_row(&mut rt, "Model");
    assert!(top_of(&rt, "alpha").is_some());
    assert!(top_of(&rt, &coverage).is_some());
    assert!(top_of(&rt, "Reading the ledger…").is_none());
    rt.update(|s, _| {
        assert!(
            s.data
                .analytics
                .begin_reads_on(at, "UTC", clock + Duration::from_secs(60), 1)
                .reports
                .is_empty()
        );
    });
}

#[test]
fn explore_usage_switch_drops_the_old_table_and_never_opens_runs_for_an_outside_total() {
    let mut rt = explore_window((1400., 820.));
    let pane = pane_id(&rt);
    let origin = format!("analytics-{pane}-origin");
    assert!(rect_of(&rt, &origin).is_none());
    rt.update(|s, _| {
        let now = super::at(s);
        let held = &mut s.data.analytics;
        let key = held.wanted().pop().unwrap();
        let example = held.reports.get(&key).unwrap().as_ref().unwrap().clone();
        held.set_separates_usage(true);
        let key = held.wanted().pop().unwrap();
        let ask = held.reports.begin(&key, now, "UTC").unwrap();
        held.reports.apply(&ask, Ok(example));
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "≈ $0.65").is_some());
    let stale = super::runs_entry::Figure::of(&rt.state, Vec::new());
    click_control(&mut rt, &origin);
    assert!(rt.state.data.analytics.unmanaged());
    assert!(top_of(&rt, "Unmanaged").is_some());
    assert!(top_of(&rt, "≈ $0.65").is_none());
    assert!(rect_of(&rt, &super::explore::show_runs_key(pane)).is_none());
    rt.update(move |s, tx| super::runs_entry::show_runs(s, s.windows.first_id(), pane, &stale, tx));
    assert_eq!(rt.state.data.analytics.tab, Tab::Explore);
    for label in ["At API list price", "Tokens", "Model calls"] {
        assert!(top_of(&rt, label).is_some(), "{label}");
        press(&mut rt, Key::Text("m".into()));
    }
    press(&mut rt, Key::Text("u".into()));
    assert!(!rt.state.data.analytics.unmanaged());
    assert!(top_of(&rt, "beta").is_some());
}

fn click_control(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("missing control {key}"));
    click(rt, rect);
    settle(rt, 2);
}

fn assert_face_before(rt: &Runtime<App>, key: &str, name: &str) {
    let face = rect_of(rt, key).unwrap_or_else(|| panic!("missing avatar {key}"));
    assert!(
        rt.elements().iter().any(|element| {
            !element.exiting
                && element.text.as_deref() == Some(name)
                && element.rect[0] >= face[0] + face[2] - 0.5
                && ((element.rect[1] + element.rect[3] / 2.) - (face[1] + face[3] / 2.)).abs() < 2.
        }),
        "{name:?} does not stand beside {key}"
    );
}

#[test]
fn standalone_fonso_names_carry_ids_and_known_avatars_but_unknown_names_stay_alone() {
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| crate::analytics_scenes::analytics_changes_scene(s));
    settle(&mut rt, 4);
    let pane = pane_id(&rt);
    let names = spend::Names::of(&rt.state.data.fleet);
    let model = spend::overview(
        &rt.state.data.analytics,
        &names,
        &rt.state.data.machines(),
        rt.state.sample(),
        at(&rt.state),
    )
    .unwrap();
    let ranked = model
        .lists
        .iter()
        .find_map(|list| {
            list.body
                .as_ref()
                .ok()?
                .rows
                .iter()
                .find(|row| row.agent.as_deref() == Some("agent_fixture"))
        })
        .expect("the ranked Fonso carries its id");
    assert_eq!(ranked.name, "agent_fixture");
    let changes = model.changes.body.as_ref().expect("changes are read");
    let changed = changes
        .iter()
        .find(|row| row.agent.as_deref() == Some("agent_fixture"))
        .expect("the changed Fonso carries its id");
    assert_eq!(changed.name, "agent_fixture");
    assert!(
        model.lists.iter().any(|list| {
            list.body.as_ref().is_ok_and(|body| {
                body.rows
                    .iter()
                    .any(|row| row.name == "No Fonso named" && row.agent.is_none())
            })
        }),
        "an unnamed group carries no Fonso id"
    );
    let ranked_key = format!("analytics-{pane}-ranked-avatar-Alfonso-agent_fixture");
    let changed_key = format!("analytics-{pane}-changes-avatar-agent_fixture");
    assert_face_before(&rt, &ranked_key, "agent_fixture");
    assert_face_before(&rt, &changed_key, "agent_fixture");
    rt.update(|s, _| s.model.agents.retain(|agent| agent.id != "agent_fixture"));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, &ranked_key).is_none());
    assert!(rect_of(&rt, &changed_key).is_none());
    assert!(top_of(&rt, "agent_fixture").is_some());

    let mut rt = explore_window((1400., 900.));
    let pane = pane_id(&rt);
    let names = spend::Names::of(&rt.state.data.fleet);
    let table = spend::explore(
        &rt.state.data.analytics,
        &names,
        &rt.state.data.machines(),
        rt.state.sample(),
    )
    .table
    .unwrap();
    let heading = table
        .columns
        .iter()
        .find(|heading| heading.agent.as_deref() == Some("agent_fixture"))
        .expect("the Explore column carries its id");
    assert_eq!(heading.name, "agent_fixture");
    let target = heading.pick.clone().unwrap().target;
    let column_key = format!("analytics-{pane}-explore-column-avatar-agent_fixture");
    assert_face_before(&rt, &column_key, "agent_fixture");
    click_control(&mut rt, &target_key(pane, &target));
    let path_key = format!("analytics-{pane}-explore-path-avatar");
    assert_face_before(&rt, &path_key, "agent_fixture");
    let table = spend::explore(
        &rt.state.data.analytics,
        &spend::Names::of(&rt.state.data.fleet),
        &rt.state.data.machines(),
        rt.state.sample(),
    )
    .table
    .unwrap();
    assert_eq!(table.path.agent.as_deref(), Some("agent_fixture"));
    click_control(&mut rt, &format!("analytics-{pane}-swap"));
    let row_key = format!("analytics-{pane}-explore-row-avatar-agent_fixture");
    assert_face_before(&rt, &row_key, "agent_fixture");
    rt.update(|s, _| s.model.agents.retain(|agent| agent.id != "agent_fixture"));
    settle(&mut rt, 3);
    for key in [&column_key, &row_key, &path_key] {
        assert!(rect_of(&rt, key).is_none(), "unknown Fonso still has {key}");
    }
    assert!(top_of(&rt, "agent_fixture").is_some());

    let mut rt = window_of((560., 650.));
    rt.update(|s, _| runs_scenes::day(s));
    settle(&mut rt, 4);
    let pane = pane_id(&rt);
    let held = crate::source::runs_tab::window(&rt.state, rt.state.windows.first_id()).unwrap();
    let execution = held
        .listing()
        .unwrap()
        .rows()
        .find(|row| {
            row.attribution
                .alfonso
                .as_deref()
                .is_some_and(|id| rt.state.agent(id).is_some())
        })
        .expect("a run attributed to a known Fonso");
    let id = execution.attribution.alfonso.clone().unwrap();
    let name = rt.state.agent(&id).unwrap().name.clone();
    let avatar_key = format!("{}-avatar", runs::run_key(pane, &execution.key));
    assert_face_before(&rt, &avatar_key, &name);
    rt.update(move |s, _| s.model.agents.retain(|agent| agent.id != id));
    settle(&mut rt, 3);
    assert!(rect_of(&rt, &avatar_key).is_none());
    assert!(top_of(&rt, &name).is_some());
}

#[test]
fn explore_swap_transposes_the_selected_figure_with_mouse_and_keyboard() {
    let mut rt = explore_window((1400., 820.));
    let pane = pane_id(&rt);
    let key = format!("analytics-{pane}-swap");
    let [rx, _, rw, _] = rect_of(&rt, &format!("analytics-{pane}-rows")).unwrap();
    let [cx, _, _, _] = rect_of(&rt, &format!("analytics-{pane}-columns")).unwrap();
    let [x, _, w, _] = rect_of(&rt, &key).unwrap();
    assert!(rx + rw <= x && x + w <= cx);
    assert!(rt.elements().iter().any(|e| !e.exiting
        && e.key.as_deref() == Some(&key)
        && e.label.as_deref() == Some("Swap rows and columns")));

    let held = &rt.state.data.analytics;
    let before = held.choices();
    let table = spend::explore(
        held,
        &spend::Names::default(),
        &rt.state.data.machines(),
        true,
    )
    .table
    .unwrap();
    let first = table.rows[0].cells[0].pick.as_ref().unwrap().target.clone();
    click_control(&mut rt, &target_key(pane, &first));
    assert_eq!(rt.state.data.analytics.picked.as_ref(), Some(&first));
    click_control(&mut rt, &key);
    assert!(top_of(&rt, "Fonso ↓ Model →").is_some());
    assert!(top_of(&rt, "Model ↓ Fonso →").is_none());
    let held = &rt.state.data.analytics;
    assert_eq!(held.explore(), (Grouping::Alfonso, Grouping::Model));
    let swapped = spend::explore(
        held,
        &spend::Names::default(),
        &rt.state.data.machines(),
        true,
    )
    .table
    .unwrap();
    assert_eq!(swapped.total, table.total);
    assert_eq!(swapped.path.figure, table.rows[0].cells[0].value.words);
    assert_eq!(
        swapped.path.steps,
        [first.steps[1].clone(), first.steps[0].clone()]
    );

    rt.update(move |_, tx| tx.focus(crate::holder::pane_key(pane), true));
    settle(&mut rt, 2);
    press(&mut rt, Key::Tab);
    press(&mut rt, Key::Tab);
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.focused && e.key.as_deref() == Some(&key))
    );
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.data.analytics.choices(), before);
    assert_eq!(rt.state.data.analytics.picked.as_ref(), Some(&first));
    assert!(top_of(&rt, "Model ↓ Fonso →").is_some());
    press(&mut rt, Key::Text(" ".into()));
    assert!(top_of(&rt, "Fonso ↓ Model →").is_some());
    assert!(rt.state.data.analytics.filters().is_empty());
}

#[test]
fn explore_swap_keeps_the_same_subtotal_and_fits_the_narrow_pane() {
    let mut rt = explore_window((560., 650.));
    let pane = pane_id(&rt);
    let key = format!("analytics-{pane}-swap");
    let table = spend::explore(
        &rt.state.data.analytics,
        &spend::Names::default(),
        &rt.state.data.machines(),
        true,
    )
    .table
    .unwrap();
    let row = table.rows[0].heading.pick.as_ref().unwrap().target.clone();
    click_control(&mut rt, &target_key(pane, &row));
    for _ in 0..2 {
        let [x, _, w, _] = rect_of(&rt, &key).unwrap();
        assert!(x > 0. && w > 0. && x + w <= 560.);
        click_control(&mut rt, &key);
        let held = &rt.state.data.analytics;
        assert_eq!(held.picked.as_ref().unwrap().steps, row.steps);
        let current = spend::explore(
            held,
            &spend::Names::default(),
            &rt.state.data.machines(),
            true,
        )
        .table
        .unwrap();
        assert_eq!(current.path.figure, table.rows[0].total.words);
    }
    assert_eq!(rt.state.data.analytics.picked, Some(row));
}

#[test]
fn each_dimension_menu_checks_the_current_choice_and_omits_the_other_in_core_order() {
    use rune::accesskit::{Role, Toggled};

    let mut rt = explore_window((1400., 820.));
    let pane = pane_id(&rt);
    for (side, omitted) in [("rows", "Fonso"), ("columns", "Model")] {
        let model = spend::explore_controls(&rt.state.data.analytics);
        let picker = if side == "rows" {
            model.rows
        } else {
            model.columns
        };
        let button = format!("analytics-{pane}-{side}");
        let [x, y, _, h] = rect_of(&rt, &button).unwrap();
        click_control(&mut rt, &button);
        let [left, top, _, _] =
            rect_of(&rt, crate::menu::SURFACE).expect("the button opens a menu");
        assert!((left - x).abs() < 1. && (top - y - h - 4.).abs() < 1.);
        let words: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|el| el.role == "menuitemradio" && !el.exiting)
            .map(|el| el.label.unwrap())
            .collect();
        assert!(
            !words.iter().any(|word| word == omitted),
            "{side} menu includes the other dimension: {omitted}"
        );
        assert_eq!(
            words,
            picker
                .choices
                .iter()
                .map(|choice| choice.name)
                .collect::<Vec<_>>()
        );

        let tree = rt.accessibility_tree();
        let checked: Vec<_> = tree
            .nodes
            .iter()
            .filter(|(_, node)| {
                node.role() == Role::MenuItemRadio && node.toggled() == Some(Toggled::True)
            })
            .map(|(_, node)| node.label().unwrap())
            .collect();
        assert_eq!(checked, [picker.name]);
        press(&mut rt, Key::Escape);
    }
}

#[test]
fn a_focused_dimension_button_opens_its_menu_with_return_and_space() {
    use rune::accesskit::Action;

    let mut rt = explore_window((1400., 820.));
    let pane = pane_id(&rt);
    for (side, key) in [("rows", Key::Enter), ("columns", Key::Text(" ".into()))] {
        let button = format!("analytics-{pane}-{side}");
        assert!(rt.accessibility_action(&button, Action::Focus, None));
        rt.frame(0.);
        assert!(
            rt.elements()
                .iter()
                .any(|el| el.focused && el.key.as_deref() == Some(&button))
        );
        press(&mut rt, key);
        assert!(
            rt.state
                .windows
                .first()
                .menu
                .as_ref()
                .is_some_and(|menu| menu.anchored_to(&button))
        );
        press(&mut rt, Key::Escape);
    }
}

#[test]
fn escape_and_an_outside_press_leave_the_pair_and_give_the_keyboard_back_to_the_pane() {
    let mut rt = explore_window((1400., 820.));
    let pane = pane_id(&rt);
    let pair = (Grouping::Model, Grouping::Alfonso);
    for escape in [true, false] {
        click_control(&mut rt, &format!("analytics-{pane}-rows"));
        assert!(
            rt.elements()
                .iter()
                .any(|el| el.focused && el.role == "menuitemradio")
        );
        if escape {
            press(&mut rt, Key::Escape);
        } else {
            click_control(&mut rt, &format!("analytics-{pane}-tab-0"));
        }
        assert!(rect_of(&rt, crate::menu::SURFACE).is_none());
        assert_eq!(rt.state.data.analytics.explore(), pair);
        assert_eq!(
            rt.state.data.analytics.tab,
            Tab::Explore,
            "the outside press reached the tab behind the menu"
        );
        assert!(
            rt.elements()
                .iter()
                .any(|el| el.focused && el.key.as_deref() == Some(&crate::holder::pane_key(pane)))
        );
    }
    press(&mut rt, Key::Text("y".into()));
    assert_eq!(
        rt.state.data.analytics.explore(),
        (Grouping::ParentAlfonso, Grouping::Alfonso)
    );
}

#[test]
fn a_menu_from_the_lower_narrow_pane_stays_inside_the_window() {
    use crate::views::{Axis, Child, Extent, Node};

    let (width, height) = (560., 650.);
    let mut rt = explore_window((width, height));
    rt.update(|s, _| {
        s.set_shown_root(Node::Split {
            axis: Axis::Column,
            children: [2, 3]
                .into_iter()
                .map(|pane| Child {
                    size: Extent::Fr(1.),
                    node: Node::pane(pane, Component::Analytics),
                })
                .collect(),
        });
    });
    settle(&mut rt, 3);
    let trigger = "analytics-3-columns";
    let [_, y, _, _] = rect_of(&rt, trigger).unwrap();
    assert!(y > height / 2.);
    click_control(&mut rt, trigger);
    let [x, top, w, h] = rect_of(&rt, crate::menu::SURFACE).unwrap();
    assert!(x >= 0. && x + w <= width && top >= 0. && top + h <= height);
    assert!(y + h > height, "this geometry must need an adjustment");
}

#[test]
fn an_open_dimension_menu_at_rest_requests_no_frame() {
    let mut rt = explore_window((760., 600.));
    settle(&mut rt, 48);
    let before = rt.wake_deadline();
    assert!(!rt.frame(1. / 60.), "the window is quiet before opening");
    let button = format!("analytics-{}-rows", pane_id(&rt));
    click_control(&mut rt, &button);
    assert!(rect_of(&rt, crate::menu::SURFACE).is_some());
    settle(&mut rt, 48);
    assert_eq!(rt.wake_deadline(), before);
    assert!(!rt.frame(1. / 60.), "the open menu keeps the window quiet");
}

/// Return opens the picked model and the next frame draws the held report, not the fleet.
#[test]
fn return_opens_the_picked_model_and_backspace_restores_the_fleet() {
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| crate::analytics_scenes::live_analytics_scene(s));
    settle(&mut rt, 3);
    let pane = pane_id(&rt);
    let tab = rect_of(&rt, &format!("analytics-{pane}-tab-0")).unwrap();
    click(&mut rt, tab);
    press(&mut rt, Key::Down);
    assert!(matches!(
        rt.state
            .data
            .analytics
            .picked
            .as_ref()
            .map(|target| &target.place),
        Some(rules::Place::Legend)
    ));
    press_return(&mut rt, false);
    assert_eq!(
        rt.state.data.analytics.page(),
        rules::Page::Model(Some("beta".into())),
        "Return opens the picked model"
    );
    assert!(top_of(&rt, "Model: beta").is_some());
    assert!(top_of(&rt, "Every Fonso’s work on this model").is_some());
    assert!(top_of(&rt, "≈ $0.43").is_some());
    assert!(top_of(&rt, "≈ $0.65").is_none());
    press(&mut rt, Key::Backspace);
    assert_eq!(rt.state.data.analytics.page(), rules::Page::Fleet);
    assert!(top_of(&rt, "Model: beta").is_none());
    assert!(top_of(&rt, "≈ $0.65").is_some());
}

/// A press picks both dimensions for Show runs. A second press opens them
/// in Overview, where each chip removes only its own step.
#[test]
fn explore_picks_hold_both_dimensions_and_the_trail_can_undo_them() {
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| crate::analytics_scenes::analytics_explore_scene(s));
    settle(&mut rt, 3);
    let pane = pane_id(&rt);
    let tab = rect_of(&rt, &format!("analytics-{pane}-tab-1")).unwrap();
    click(&mut rt, tab);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Right);
    let first_cell = rt.state.data.analytics.picked.clone().unwrap();
    assert_eq!(first_cell.steps.len(), 2);
    press(&mut rt, Key::Down);
    let second_row = rt.state.data.analytics.picked.as_ref().unwrap();
    assert_eq!(
        second_row.steps[1], first_cell.steps[1],
        "down keeps the column"
    );
    assert_ne!(second_row.steps[0], first_cell.steps[0]);
    press(&mut rt, Key::Up);
    assert_eq!(rt.state.data.analytics.picked.as_ref(), Some(&first_cell));
    press(&mut rt, Key::Left);
    assert_eq!(
        rt.state.data.analytics.picked.as_ref().unwrap().steps.len(),
        1
    );
    let cell = rect_of(&rt, &target_key(pane, &first_cell)).unwrap();
    click(&mut rt, cell);
    settle(&mut rt, 2);
    assert_eq!(rt.state.data.analytics.tab, Tab::Explore);
    assert_eq!(rt.state.data.analytics.picked.as_ref(), Some(&first_cell));
    assert!(rt.state.data.analytics.filters().is_empty());
    assert!(rect_of(&rt, &explore::show_runs_key(pane)).is_some());
    click_control(&mut rt, &target_key(pane, &first_cell));
    assert_eq!(rt.state.data.analytics.tab, Tab::Overview);
    assert_eq!(
        rt.state.data.analytics.filters(),
        vec![
            (Grouping::Model, Some("beta".into())),
            (Grouping::Alfonso, None)
        ]
    );
    assert!(top_of(&rt, "Fonso: No Fonso named").is_some());
    let drop = rect_of(&rt, &format!("analytics-{pane}-trail-drop-1")).unwrap();
    click(&mut rt, drop);
    assert_eq!(
        rt.state.data.analytics.page(),
        rules::Page::Model(Some("beta".into()))
    );
    let all = rect_of(&rt, &format!("analytics-{pane}-trail-all")).unwrap();
    click(&mut rt, all);
    assert!(rt.state.data.analytics.filters().is_empty());
}

#[test]
fn explore_totals_pick_one_axis_and_the_grand_total_and_escape_clear_the_pick() {
    let mut rt = explore_window((1400., 820.));
    let pane = pane_id(&rt);
    let held = &rt.state.data.analytics;
    let table = spend::explore(
        held,
        &spend::Names::of(&rt.state.data.fleet),
        &rt.state.data.machines(),
        rt.state.sample(),
    )
    .table
    .unwrap();
    let row = table.rows[0].heading.pick.as_ref().unwrap().target.clone();
    let column = table.columns[0].pick.as_ref().unwrap().target.clone();
    for target in [&row, &column] {
        click_control(&mut rt, &format!("subtotal-{}", target_key(pane, target)));
        assert_eq!(rt.state.data.analytics.picked.as_ref(), Some(target));
        assert_eq!(rt.state.data.analytics.tab, Tab::Explore);
        press(&mut rt, Key::Escape);
        assert!(rt.state.data.analytics.picked.is_none());
        click_control(&mut rt, &target_key(pane, target));
        assert_eq!(rt.state.data.analytics.picked.as_ref(), Some(target));
        click_control(&mut rt, &format!("analytics-{pane}-grand-total"));
        assert!(rt.state.data.analytics.picked.is_none());
        assert!(rt.state.data.analytics.filters().is_empty());
    }
    click_control(&mut rt, &target_key(pane, &row));
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.data.analytics.tab, Tab::Overview);
    assert_eq!(rt.state.data.analytics.filters().len(), 1);
}

/// The two independently recorded Plans sections expose the exact plan and quota values.
#[test]
fn pinned_plans_draw_the_fee_trend_and_three_quota_plots() {
    let mut rt = window_of((1400., 1300.));
    rt.update(|s, _| crate::analytics_scenes::analytics_plans_scene(s));
    settle(&mut rt, 3);
    let pane = pane_id(&rt);
    assert!(recessed(&rt, pane));
    let title = top_of(&rt, "What each plan’s fee bought").unwrap();
    let fee = top_of(&rt, "$7.00").unwrap();
    let charts = top_of(&rt, "Quota used over time").unwrap();
    assert!(title < fee && fee < charts);
    for words in [
        "1.0×",
        "2.4×",
        "Fee multiple by day",
        "142%",
        "65%",
        "Claude · 5-hour",
        "Claude · weekly",
        "Codex · 5-hour",
    ] {
        assert!(top_of(&rt, words).is_some(), "{words}");
    }
    let [first, second, third] =
        [0, 1, 2].map(|i| rect_of(&rt, &format!("analytics-{pane}-quota-chart-{i}")).unwrap());
    assert!(
        first[0] < second[0] && second[0] < third[0],
        "quota card boxes: {first:?}, {second:?}, {third:?}; pane box: {:?}",
        rect_of(&rt, &crate::holder::pane_key(pane))
    );
    assert_eq!(first[1], third[1]);
    rt.update(|s, _| s.data.analytics.quota.failed = Some("Quota read refused.".into()));
    settle(&mut rt, 2);
    assert!(
        top_of(
            &rt,
            "Showing the last reading. The latest read failed: Quota read refused."
        )
        .is_some()
    );
    assert!(top_of(&rt, "Claude · 5-hour").is_some());
}

/// Reasons for unavailable multiples open on entry without a timed frame.
#[test]
fn plans_show_low_resolution_and_explain_an_unestablished_multiple() {
    use alfonso_core::wire::analytics::multiplier::full_table as report;

    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| {
        crate::analytics_scenes::analytics_plans_scene(s);
        s.data
            .analytics
            .plans
            .result
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .report = report(include_bytes!(
            "../../../fixtures/spend-multiplier-report-v1/low-resolution.json"
        ))
        .unwrap()
        .into();
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "low resolution").is_some());
    rt.update(|s, _| {
        s.data
            .analytics
            .plans
            .result
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .report = report(include_bytes!(
            "../../../fixtures/spend-multiplier-report-v1/quota-unestablished.json"
        ))
        .unwrap()
        .into();
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, "Not established").is_some());
    let expected = rules::plan_table(&rt.state.data.analytics, false, &Default::default())
        .unwrap()
        .rows[0]
        .tooltip
        .clone()
        .unwrap();
    let [x, y, w, h] = rect_of(&rt, &format!("analytics-{}-plan-quota-0", pane_id(&rt))).unwrap();
    rt.pointer_move(x + w / 2., y + h / 2.);
    rt.frame(0.);
    assert_eq!(rt.help_tooltip().unwrap().0, expected);
}

/// A limit's models are named as the catalog names them, and by the end of
/// their id until it has. A limit on many models names two and counts the
/// rest on its line; the pointer resting on the line names them all.
#[test]
fn a_limits_models_take_their_catalog_names_and_many_are_counted() {
    use alfonso_core::wire::analytics::multiplier::full_table as report;
    use alfonso_core::wire::model_names::ModelName;

    let models = [
        "example/first-1",
        "example/second-2",
        "example/third-3",
        "example/fourth-4",
    ];
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| {
        crate::analytics_scenes::analytics_plans_scene(s);
        let mut read = report(include_bytes!(
            "../../../fixtures/spend-multiplier-report-v3/pool-heads.json"
        ))
        .unwrap();
        // The sample's limits each name one model family; this one names four.
        let head = read
            .latest
            .iter_mut()
            .find(|head| head.pool_models.as_ref().is_some_and(|m| !m.is_empty()))
            .unwrap();
        head.pool_models = Some(models.map(String::from).to_vec());
        s.data
            .analytics
            .plans
            .result
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .report = read.into();
    });
    settle(&mut rt, 3);
    // What the table needs named is asked of the catalog with the chats' models.
    let wanted = crate::source::model_name_reads::wanted(&rt.state, crate::state::FIRST);
    for id in models {
        assert!(wanted.iter().any(|held| held == id), "{id} isn't asked for");
    }
    // Before the catalog answers, each model is the end of its id.
    assert!(top_of(&rt, "first-1, second-2 and 2 more, each week").is_some());

    rt.update(|s, _| {
        s.data.model_names.insert(
            models[0].into(),
            Some(ModelName {
                name: "Example First".into(),
                provider: None,
                variant: None,
            }),
        );
        // The catalog answered that it has no name for this one.
        s.data.model_names.insert(models[1].into(), None);
    });
    settle(&mut rt, 2);
    let line = "Example First, second-2 and 2 more, each week";
    assert!(
        top_of(&rt, line).is_some(),
        "the catalog's name isn't drawn"
    );

    let pane = pane_id(&rt);
    let row = (0..12)
        .find(|i| rect_of(&rt, &format!("analytics-{pane}-plan-models-{i}")).is_some())
        .expect("a line that counts its models offers them all");
    let [x, y, _, h] = rect_of(&rt, &format!("analytics-{pane}-plan-models-{row}")).unwrap();
    rt.pointer_move(x + 40., y + h / 2.);
    rt.frame(0.);
    assert_eq!(
        rt.help_tooltip().unwrap().0,
        "Example First, second-2, third-3, fourth-4, each week"
    );
}

/// Each tab retains its own frame and notices before and after its first refusal.
#[test]
fn explore_and_plans_keep_their_controls_and_say_why_reads_are_missing() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        crate::pane_alone(s, Component::Analytics);
        s.model.source = Source::Live;
        *s.data.analytics = Analytics::this_computer();
        s.data.analytics.tab = Tab::Explore;
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, "Rows").is_some());
    assert!(top_of(&rt, "Reading…").is_some());
    rt.update(|s, _| {
        let held = &mut s.data.analytics;
        let key = held.wanted().pop().unwrap();
        let ask = held.reports.begin(&key, rules::now(), "UTC").unwrap();
        held.reports.apply(
            &ask,
            Err(alfonso_core::wire::analytics::Failure::Transport(
                "Spending Tracker can’t split by those two together.".into(),
            )),
        );
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, "Spending Tracker can’t split by those two together.").is_some());
    assert!(top_of(&rt, "Rows").is_some());
    assert!(top_of(&rt, "Total").is_none());
    rt.update(|s, _| s.data.analytics.tab = Tab::Plans);
    settle(&mut rt, 2);
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|el| el.text.as_deref() == Some("Reading…"))
            .count(),
        2
    );
    rt.update(|s, _| {
        let held = &mut s.data.analytics;
        let plans = held.begin_plans(rules::now()).unwrap();
        held.apply_plans(plans, Err("Plans read refused.".into()));
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, "Plans read refused.").is_some());
    assert!(top_of(&rt, "Reading…").is_some());
    rt.update(|s, _| {
        let held = &mut s.data.analytics;
        let quota = held.begin_quota(rules::now()).unwrap();
        held.apply_quota(quota, Err("Quota read refused.".into()));
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, "Plans read refused.").is_some());
    assert!(top_of(&rt, "Quota read refused.").is_some());
    assert!(top_of(&rt, "Reading…").is_none());
}

#[test]
fn date_picker_pointer_open_does_not_show_a_ring() {
    let mut rt = explore_window((600., 900.));
    let button = format!("analytics-{}-range", pane_id(&rt));
    let rect = rect_of(&rt, &button).expect("the date button is drawn");
    click(&mut rt, rect);
    for _ in 0..12 {
        if let Some(row) = rt
            .elements()
            .into_iter()
            .find(|el| el.path.contains("/analytics-range-panel/") && el.focused)
        {
            assert!(!row.focus_visible, "pointer open ringed a date option");
            return;
        }
        rt.frame(1. / 60.);
    }
    panic!("the date picker did not take focus");
}

#[test]
fn the_narrow_date_button_opens_by_key_and_an_outside_press_leaves_the_span() {
    use rune::accesskit::Action;
    let mut rt = explore_window((600., 900.));
    let button = format!("analytics-{}-range", pane_id(&rt));
    for key in [Key::Enter, Key::Text(" ".into())] {
        assert!(rt.accessibility_action(&button, Action::Focus, None));
        rt.frame(0.);
        assert!(
            rt.elements()
                .iter()
                .any(|el| el.focused && el.key.as_deref() == Some(&button))
        );
        press(&mut rt, key.clone());
        assert!(
            rect_of(&rt, "analytics-range-panel").is_some(),
            "{key:?} did not open the date panel"
        );
        assert!(top_of(&rt, at(&rt.state).format("%B %Y").to_string().as_str()).is_some());
        assert!(
            top_of(
                &rt,
                (at(&rt.state) - chrono::Days::new(35))
                    .format("%B %Y")
                    .to_string()
                    .as_str()
            )
            .is_none()
        );
        click(&mut rt, [90., 770., 16., 20.]);
        settle(&mut rt, 2);
        assert!(rect_of(&rt, "analytics-range-panel").is_none());
        assert_eq!(rt.state.data.analytics.span, rules::Span::Week);
    }
}

#[test]
fn the_computer_switch_takes_one_tab_stop_and_its_arrows_never_open_a_row() {
    use alfonso_core::wire::analytics::computers::Computers;
    use rune::accesskit::{Action, Role, Toggled};

    for tab in [Tab::Overview, Tab::Explore, Tab::Plans, Tab::Runs] {
        let mut rt = window_of((1250., 820.));
        rt.update(move |s, _| {
            s.show_view_keyed("Analytics");
            s.data.analytics.tab = tab;
            s.data.analytics.set_computers(Computers::All);
        });
        settle(&mut rt, 4);
        let pane = pane_id(&rt);
        let body = crate::holder::pane_key(pane);
        let all = format!("analytics-{pane}-computers-All");
        let this = format!("analytics-{pane}-computers-This");
        rt.update(move |_, tx| tx.focus(crate::holder::pane_key(pane), true));
        settle(&mut rt, 2);
        let focus = |rt: &Runtime<App>| {
            rt.elements()
                .into_iter()
                .find(|e| e.focused && !e.exiting)
                .and_then(|e| e.key)
        };
        assert_eq!(focus(&rt).as_ref(), Some(&body));
        press(&mut rt, Key::Tab);
        assert_eq!(focus(&rt).as_ref(), Some(&all), "{tab:?}");
        let before = rt.state.data.analytics.scope_visit();
        press(&mut rt, Key::Right);
        assert_eq!(focus(&rt).as_ref(), Some(&this), "{tab:?}");
        assert_eq!(rt.state.data.analytics.computers(), Computers::This);
        press(&mut rt, Key::Right);
        press(&mut rt, Key::Enter);
        assert_eq!(rt.state.data.analytics.scope_visit(), before + 1);
        assert!(rt.state.windows.first().dialog.is_none());
        assert!(rt.state.data.analytics.picked.is_none());
        let tree = rt.accessibility_tree();
        for (words, state) in [
            ("All computers", Toggled::False),
            ("This computer", Toggled::True),
        ] {
            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.role() == Role::RadioButton
                        && node.label() == Some(words)
                        && node.toggled() == Some(state)),
                "{tab:?}: {words}"
            );
        }
        press(&mut rt, Key::Left);
        assert_eq!(focus(&rt).as_ref(), Some(&all));
        assert_eq!(rt.state.data.analytics.computers(), Computers::All);
        press(&mut rt, Key::Tab);
        let after = focus(&rt);
        assert!(
            after.as_ref() != Some(&this) && after.as_ref() != Some(&all),
            "{tab:?}: {after:?}"
        );
        assert!(rt.accessibility_action(&this, Action::Click, None));
        settle(&mut rt, 3);
        assert_eq!(rt.state.data.analytics.computers(), Computers::This);
    }
}

fn recorded_reply(name: &str) -> Vec<u8> {
    let rows: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/analytics-fleet-v1/cases.json"
    ))
    .unwrap();
    let case = rows["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == name)
        .unwrap();
    serde_json::to_vec(&case["exchanges"][0]["reply"]).unwrap()
}

#[test]
fn shared_credit_note_is_spoken_once_and_leaves_with_the_all_computers_total() {
    use crate::analytics_scenes::{SHARED_CREDIT_REPORT, shared_credit_report};
    use alfonso_core::wire::analytics::computers::Computers;
    use serde_json::{Value, json};

    fn wait_for_note(rt: &mut Runtime<App>, note: &str, present: bool) {
        for _ in 0..10 {
            if top_of(rt, note).is_some() == present {
                return;
            }
            settle(rt, 1);
        }
        assert_eq!(top_of(rt, note).is_some(), present, "{note}");
    }

    let mut reply: Value = serde_json::from_slice(SHARED_CREDIT_REPORT).unwrap();
    reply["result"]["computers"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "computer": "ffffffffffffffffffffffffffffffff", "name": "Workshop",
            "included": false, "reason": "offline"
        }));
    let reply = serde_json::to_vec(&reply).unwrap();
    let missing = "Not included: Workshop is offline.";
    for tab in [Tab::Overview, Tab::Explore, Tab::Runs] {
        let mut rt = window_of((1440., 900.));
        rt.update(|s, _| {
            if tab == Tab::Runs {
                super::runs_scenes::shared_credit(s);
            } else {
                shared_credit_report(s, tab, &reply);
            }
        });
        let note = if tab == Tab::Runs {
            "The monthly credit for January 2025 isn’t taken off, because your computers have different settings for 1 key."
        } else {
            "The monthly credit for January and February 2025 isn’t taken off, because your computers have different settings for 2 keys."
        };
        wait_for_note(&mut rt, note, true);
        if tab != Tab::Runs {
            assert!(top_of(&rt, missing).unwrap() < top_of(&rt, note).unwrap());
        }
        assert_eq!(
            rt.accessibility_tree()
                .nodes
                .iter()
                .filter(|(_, node)| node.label() == Some(note))
                .count(),
            1,
            "{tab:?}"
        );
        let button = rect_of(&rt, &format!("analytics-{}-computers-This", pane_id(&rt))).unwrap();
        click(&mut rt, button);
        wait_for_note(&mut rt, note, false);
        assert_eq!(rt.state.data.analytics.computers(), Computers::This);
        assert!(
            !rt.accessibility_tree()
                .nodes
                .iter()
                .any(|(_, node)| node.label() == Some(note))
        );
    }
}

#[test]
fn the_computer_note_follows_its_figures_and_leaves_with_them() {
    use alfonso_core::wire::analytics::{computers::Computers, report::report_scoped};
    for (width, height) in [(980., 640.), (1400., 820.), (1728., 1080.)] {
        for tab in [Tab::Overview, Tab::Explore] {
            let mut rt = window_of((width, height));
            rt.update(move |s, _| {
                s.show_view_keyed("Analytics");
                let now = at(s);
                let held = &mut s.data.analytics;
                held.set_computers(Computers::All);
                held.tab = tab;
                held.split = Some(Grouping::Model);
                held.compare = true;
                let reads =
                    held.begin_reads_with_picker(now, "UTC", std::time::Instant::now(), 1, false);
                let main = report_scoped(&recorded_reply("peer-offline"), Computers::All).unwrap();
                let complete = report_scoped(
                    &recorded_reply("shared-vault-different-start-times"),
                    Computers::All,
                )
                .unwrap();
                for ask in &reads.reports {
                    let reply = if ask.key.previous { &complete } else { &main };
                    assert!(held.apply_report_at(ask, Ok(reply.clone()), 1, now, "UTC"));
                }
            });
            settle(&mut rt, 4);
            let notice = "Not included: Desktop is offline.";
            let y = top_of(&rt, notice).expect("missing computer must be named");
            assert!(
                rt.accessibility_tree()
                    .nodes
                    .iter()
                    .any(|(_, n)| n.label() == Some(notice))
            );
            if tab == Tab::Overview {
                let amount = top_of(&rt, "≈ $0.75").expect("combined amount from the service");
                assert!(amount < y && amount < height);
                assert!(
                    rt.elements()
                        .iter()
                        .any(|e| e.text.as_deref().is_some_and(|s| s.starts_with(
                            "Can’t compare periods that include different computers."
                        )))
                );
            } else {
                let key = format!("analytics-{}-explore-grid", pane_id(&rt));
                let grid = rect_of(&rt, &key).unwrap();
                assert!(grid[1] + grid[3] < y);
            }
            let button =
                rect_of(&rt, &format!("analytics-{}-computers-This", pane_id(&rt))).unwrap();
            click(&mut rt, button);
            settle(&mut rt, 3);
            assert_eq!(rt.state.data.analytics.computers(), Computers::This);
            assert!(top_of(&rt, notice).is_none());
            assert!(top_of(&rt, "≈ $0.75").is_none());
        }
    }
}

#[test]
fn narrowing_quota_does_not_describe_the_plan_fee_as_local() {
    use alfonso_core::wire::analytics::{computers::Computers, history_scoped};
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| {
        crate::analytics_scenes::analytics_plans_scene(s);
        let now = at(s);
        let held = &mut s.data.analytics;
        held.set_computers(Computers::All);
        let reads = held.begin_reads_with_picker(now, "UTC", std::time::Instant::now(), 1, false);
        let history = history_scoped(
            &recorded_reply("quota-freshest-computer-per-series"),
            Computers::All,
        )
        .unwrap();
        assert!(held.apply_quota_at(reads.quota_scoped.unwrap(), Ok(history), 1, now, "UTC"));
    });
    settle(&mut rt, 5);
    let note = "Plan multiples use calls from all computers.";
    let names = "Includes This computer and Desktop.";
    assert!(top_of(&rt, note).is_none());
    assert!(top_of(&rt, names).unwrap() > top_of(&rt, "Quota used over time").unwrap());
    for label in ["This computer · local-login", "Desktop · shared-login"] {
        assert!(top_of(&rt, label).is_some(), "{label}");
    }
    let button = rect_of(&rt, &format!("analytics-{}-computers-This", pane_id(&rt))).unwrap();
    click(&mut rt, button);
    settle(&mut rt, 4);
    assert_eq!(rt.state.data.analytics.computers(), Computers::This);
    assert!(top_of(&rt, names).is_none());
    assert!(top_of(&rt, note).unwrap() < top_of(&rt, "$7.00").unwrap());
}

#[test]
fn the_computer_switch_fits_as_one_unit_and_skips_scores_and_budgets() {
    use alfonso_core::wire::analytics::computers::Computers;

    for width in [600., 980., 1280., 1728.] {
        let mut rt = window_of((width, 800.));
        rt.update(|s, _| {
            s.show_view_keyed("Analytics");
            s.data.analytics.set_computers(Computers::This);
        });
        settle(&mut rt, 4);
        let pane = pane_id(&rt);
        let all = format!("analytics-{pane}-computers-All");
        let this = format!("analytics-{pane}-computers-This");
        let a = rect_of(&rt, &all).unwrap();
        let b = rect_of(&rt, &this).unwrap();
        assert!(
            (a[1] - b[1]).abs() < 1. && a[0] + a[2] <= b[0] + 1. && b[0] + b[2] <= width,
            "{width}: {a:?}, {b:?}"
        );
        click(&mut rt, a);
        settle(&mut rt, 3);
        assert_eq!(rt.state.data.analytics.computers(), Computers::All);
        for tab in [Tab::Scores, Tab::Budgets, Tab::Overview] {
            rt.update(move |s, _| s.data.analytics.tab = tab);
            settle(&mut rt, 4);
            assert_eq!(rect_of(&rt, &all).is_some(), tab == Tab::Overview);
            assert_eq!(rect_of(&rt, &this).is_some(), tab == Tab::Overview);
            assert_eq!(rt.state.data.analytics.computers(), Computers::All);
        }
    }
}

/// The date button stays at the end of the tabs' line, below the title,
/// computer choice and time-zone note.
#[test]
fn the_date_button_sits_on_the_tabs_line() {
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| s.show_view_keyed("Analytics"));
    settle(&mut rt, 4);
    let pane = pane_id(&rt);
    let button = rect_of(&rt, &format!("analytics-{pane}-range")).unwrap();
    let last_tab = rect_of(&rt, &format!("analytics-{pane}-tab-2")).unwrap();
    let middle = |r: [f32; 4]| r[1] + r[3] / 2.;
    assert!(
        (middle(button) - middle(last_tab)).abs() < 2.,
        "the date button stands at {button:?}, off the tabs' line at {last_tab:?}"
    );
    assert!(button[0] > last_tab[0] + last_tab[2]);
    assert!(rect_of(&rt, &format!("analytics-{pane}-time-zone")).is_some());
}

/// Where the title's line has no room for the time-zone note, the note goes
/// into the calendar the date button opens. In any pane wide enough for the
/// button, it is never squeezed: it moves under the tabs when their line is
/// full. Only a pane narrower than the button itself can narrow it.
#[test]
fn the_time_note_moves_into_the_calendar_when_the_title_line_is_full() {
    use chrono::TimeZone as _;
    let now = Zone::Utc
        .with_ymd_and_hms(2026, 11, 28, 12, 0, 0)
        .single()
        .unwrap();
    let (mut hidden, mut shown) = (false, false);
    for width in [1000., 600., 520., 460., 420.] {
        let mut rt = window_of((width, 900.));
        rt.update(|s, _| {
            s.show_view_keyed("Analytics");
            s.panes.analytics.replay_at = Some(now);
        });
        settle(&mut rt, 4);
        let pane = pane_id(&rt);
        let note = rect_of(&rt, &format!("analytics-{pane}-time-zone")).is_some();
        let rect = rect_of(&rt, &format!("analytics-{pane}-range")).unwrap();
        if width >= 600. {
            assert!(
                rect[2] > 200.,
                "at {width} points the date button was squeezed to {} points",
                rect[2]
            );
        }
        click(&mut rt, rect);
        settle(&mut rt, 3);
        assert_eq!(
            rect_of(&rt, "analytics-range-zone").is_some(),
            !note,
            "at {width} points the note must show in exactly one place"
        );
        hidden |= !note;
        shown |= note;
    }
    assert!(hidden && shown, "the widths must cover both cases");
}

/// Steps frames until `holds`, or fails naming `what` after half a second.
fn until(rt: &mut Runtime<App>, what: &str, holds: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..30 {
        if holds(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    panic!("{what} did not happen");
}

/// The arrows beside the date button move the span by its own length: from
/// Today the earlier one goes to yesterday and then the day before. The
/// later one is disabled while the span ends today, and its tooltip names
/// where it goes. `,` and `.` move the span as the arrow on their side does.
#[test]
fn the_range_arrows_step_a_day_at_a_time_and_never_past_today() {
    use rules::range::Step;
    use rune::accesskit::{Action, Role};
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        s.show_view_keyed("Analytics");
        s.data.analytics.set_span(rules::Span::Today);
    });
    settle(&mut rt, 4);
    let pane = pane_id(&rt);
    let today = at(&rt.state).date_naive();
    let days_ago = |back| {
        let day = today - chrono::Days::new(back);
        rules::range::Dates::ordered(day, day).span()
    };
    let key = |step| {
        format!(
            "analytics-{pane}-range-{}",
            if step == Step::Earlier {
                "earlier"
            } else {
                "later"
            }
        )
    };
    let disabled = |rt: &Runtime<App>, step: Step| {
        rt.accessibility_tree()
            .nodes
            .into_iter()
            .find(|(_, node)| node.role() == Role::Button && node.label() == Some(step.name()))
            .unwrap_or_else(|| panic!("no {} arrow", step.name()))
            .1
            .is_disabled()
    };
    let help = |rt: &Runtime<App>, step| {
        rt.elements()
            .into_iter()
            .find(|el| el.key.as_deref() == Some(key(step).as_str()))
            .and_then(|el| el.help)
    };
    let span = |rt: &Runtime<App>| rt.state.data.analytics.span;

    // The arrows stand on either side of the date button, apart from it.
    let button = rect_of(&rt, &format!("analytics-{pane}-range")).unwrap();
    // The earlier days are on the left, as in a calendar.
    let left = rect_of(&rt, &key(Step::Earlier)).unwrap();
    let right = rect_of(&rt, &key(Step::Later)).unwrap();
    assert!(
        left[0] + left[2] + S8 <= button[0] + 0.5,
        "{left:?} {button:?}"
    );
    assert!(
        button[0] + button[2] + S8 <= right[0] + 0.5,
        "{button:?} {right:?}"
    );
    assert_eq!((left[3], right[3]), (button[3], button[3]));

    assert!(disabled(&rt, Step::Later), "Today has no later day");
    assert_eq!(help(&rt, Step::Later), None);
    assert_eq!(
        help(&rt, Step::Earlier).as_deref(),
        Some(rules::Span::Yesterday.button_words(today).as_str())
    );
    for (back, landed) in [(1, rules::Span::Yesterday), (2, days_ago(2))] {
        let earlier = rect_of(&rt, &key(Step::Earlier)).unwrap();
        click(&mut rt, earlier);
        until(&mut rt, "the step earlier", |rt| span(rt) == landed);
        assert_eq!(span(&rt).dates(today), days_ago(back).dates(today));
        assert!(!disabled(&rt, Step::Later));
    }
    assert_eq!(
        help(&rt, Step::Later).as_deref(),
        Some(rules::Span::Yesterday.button_words(today).as_str())
    );

    // The keys, with the pane holding the keyboard.
    assert!(rt.accessibility_action(&crate::holder::pane_key(pane), Action::Focus, None));
    rt.frame(0.);
    let key_for = |step| {
        if step == Step::Earlier { "," } else { "." }
    };
    press(&mut rt, Key::Text(key_for(Step::Earlier).into()));
    until(&mut rt, "the earlier key", |rt| span(rt) == days_ago(3));
    for landed in [days_ago(2), rules::Span::Yesterday, rules::Span::Today] {
        press(&mut rt, Key::Text(key_for(Step::Later).into()));
        until(&mut rt, "the later key", |rt| span(rt) == landed);
    }
    press(&mut rt, Key::Text(key_for(Step::Later).into()));
    assert_eq!(span(&rt), rules::Span::Today, "a step passed today");
    assert!(disabled(&rt, Step::Later));
}

fn help_over(rt: &mut Runtime<App>, key: &str) -> Option<String> {
    let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x + w / 2., y + h / 2.);
    rt.frame(0.);
    rt.help_tooltip().map(|(help, _)| help.to_owned())
}

/// A plan's fee for today comes when the day is over. The cards say what is
/// known until then and why there is no more.
#[test]
fn the_overview_says_what_todays_missing_fee_leaves_open() {
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| crate::analytics_scenes::analytics_open_day_scene(s));
    settle(&mut rt, 3);
    assert!(top_of(&rt, "at least").is_some());
    let until = top_of(&rt, "until 24 Dec").expect("the days the saving covers");
    let note = rt
        .elements()
        .into_iter()
        .filter(|el| !el.exiting)
        .find(|el| {
            el.text.as_deref().is_some_and(|words| {
                words.starts_with("A plan’s fee for today is added when the day has ended, at ")
            })
        })
        .expect("why the cost is a lower bound");
    let plot = top_of(&rt, "Deduced cost per day").expect("the plot");
    assert!(until < plot && plot < note.rect[1]);
}

/// "Not yet valued" doesn't fit a column of the table, which shows a dash: the
/// pointer and a screen reader get the words, and the total says them.
#[test]
fn a_dash_in_explore_says_what_it_stands_for() {
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| crate::analytics_scenes::analytics_explore_open_day_scene(s));
    settle(&mut rt, 3);
    let pane = pane_id(&rt);
    let names = spend::Names::default();
    let table = spend::explore(
        &rt.state.data.analytics,
        &names,
        &rt.state.data.machines(),
        false,
    )
    .table
    .unwrap();
    let (cell, row) = table
        .rows
        .iter()
        .flat_map(|row| row.cells.iter().map(move |cell| (cell, row)))
        .find(|(cell, _)| cell.value.help.is_some())
        .expect("work of a plan, not valued yet");
    assert_eq!(cell.value.words, "—");
    let key = target_key(pane, &cell.pick.as_ref().unwrap().target);
    assert_eq!(help_over(&mut rt, &key).as_deref(), Some("Not yet valued"));
    let total = format!(
        "subtotal-{}",
        target_key(pane, &row.heading.pick.as_ref().unwrap().target)
    );
    assert_eq!(
        help_over(&mut rt, &total).as_deref(),
        Some("Not yet valued")
    );
    assert!(rt.elements().iter().any(|el| {
        !el.exiting
            && el
                .label
                .as_deref()
                .is_some_and(|label| label.ends_with(": Not yet valued"))
    }));
    // What the API key was charged is known, so the total says it is a part.
    assert!(table.total.starts_with("≥ $"), "{}", table.total);
}

/// A finished project has work and no Fonso, so Overview and Explore ask for
/// the list of projects, which has its name.
#[test]
fn overview_names_a_project_no_fonso_works_in() {
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| crate::analytics_scenes::analytics_open_day_scene(s));
    settle(&mut rt, 3);
    assert!(top_of(&rt, "pj-bakery").is_some(), "no list yet");
    for (tab, wanted) in [
        (Tab::Overview, true),
        (Tab::Explore, true),
        (Tab::Plans, false),
    ] {
        rt.state.data.analytics.tab = tab;
        assert_eq!(wants_registry(&rt.state), wanted, "{tab:?}");
    }
    rt.update(|s, _| {
        s.data.analytics.tab = Tab::Overview;
        s.data.projects.registry = Some(
            serde_json::from_value(serde_json::json!({
                "workspaces": [],
                "projects": [{"projectId": "pj-bakery", "name": "Bakery"}],
            }))
            .unwrap(),
        );
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Bakery").is_some());
    assert!(top_of(&rt, "pj-bakery").is_none());
}

/// In India the hours of a day can't be counted, so Today is shown by the
/// day. There is nothing whole to compare it with, and the switch says so.
#[test]
fn the_compare_switch_says_why_a_day_in_progress_cannot_be_compared() {
    use alfonso_core::wire::analytics::computers::Computers;
    use alfonso_core::wire::analytics::report::{Grain, report_scoped};

    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        crate::analytics_scenes::analytics_open_day_scene(s);
        let now = at(s);
        let (zone, clock) = ("Asia/Kolkata", std::time::Instant::now());
        let held: &mut Analytics = &mut s.data.analytics;
        *held = Analytics::this_computer();
        held.set_span(rules::Span::Today);
        for ask in held.begin_reads_on(now, zone, clock, 1).reports {
            if ask.request.grain() == Grain::Hour {
                let refusal = include_bytes!(
                    "../../../fixtures/analytics-reads-v7/hour-timezone-unsupported.json"
                );
                let refusal = report_scoped(refusal, Computers::This);
                assert!(!held.apply_report_at(&ask, refusal, 1, now, zone));
            }
        }
        let by_day = held.begin_reads_on(now, zone, clock, 1).reports;
        assert_eq!(by_day.len(), 2, "today and the day before");
        for ask in by_day {
            let day = include_bytes!("../../../fixtures/analytics-reads-v7/plan.json");
            let day = report_scoped(day, Computers::This);
            assert!(held.apply_report_at(&ask, day, 1, now, zone));
        }
    });
    settle(&mut rt, 3);
    let note = "Shown by the day: this computer’s time zone can’t be counted by the hour.";
    assert!(top_of(&rt, note).is_some());
    let why = "Compare needs figures by the hour, which this computer’s time zone doesn’t allow.";
    let switch = format!("analytics-{}-compare", pane_id(&rt));
    assert_eq!(help_over(&mut rt, &switch).as_deref(), Some(why));
    let spoken = format!("Compare with the period before. {why}");
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.label.as_deref() == Some(&spoken))
    );
}

/// Two windows on the Analytics page: each opens and closes its own calendar.
#[test]
fn a_calendar_opens_only_in_the_window_that_asked_for_it() {
    use crate::screen_tests::window_draws::{in_window, two_windows};

    let (mut rt, b) = two_windows();
    rt.update(|s, _| crate::analytics_scenes::live_analytics_scene(s));
    let page = rt.state.windows.first().pages.shown.clone();
    in_window(&mut rt, &b, |s, tx| s.open_view(&page, tx));
    settle(&mut rt, 3);
    let button = format!("analytics-{}-range", pane_id(&rt));
    let shows = |rt: &Runtime<App>| rect_of(rt, "analytics-range-panel").is_some();
    let open = |rt: &mut Runtime<App>| {
        settle(rt, 3);
        let at = rect_of(rt, &button).expect("the date button");
        click(rt, at);
        settle(rt, 2);
        assert!(shows(rt));
    };
    rt.with_window(&b, open).expect("window b is open");
    settle(&mut rt, 3);
    assert!(!shows(&rt), "the calendar opened in both windows");

    open(&mut rt);
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert!(!shows(&rt));
    rt.with_window(&b, |window| {
        settle(window, 2);
        assert!(shows(window), "the other window's Escape closed it");
    })
    .expect("window b is open");
}
