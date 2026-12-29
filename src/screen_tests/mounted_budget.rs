use alfonso_core::views::{Component, FIRST_PAGES, places};
use rune::Runtime;

use super::{busy_fleet, settle};
use crate::test_support::at_rest::MOUNTED as BUDGET;
use crate::{holder::pane_key, state::App};

#[path = "magic_context.rs"]
mod magic_context;

// A page listed here exceeds the usual budget. Its ceiling leaves 10%
// headroom, rounded up to the next hundred; shrink the panes, not the budget.
const EXCEPTIONS: &[(&str, usize, &str)] = &[];

#[test]
fn ask_dialog_with_155_entries_stays_within_the_mounted_budget() {
    use std::time::Instant;

    use crate::panes::ask_dialog::scenes;

    let start = Instant::now();
    let mut rt = super::window_of((1400., 1000.));
    rt.update(|s, _| {
        let ask = scenes::busy_thread(s);
        assert_eq!(ask.thread.len(), 155);
        let seen = ask.thread[3].at_ms;
        scenes::show_long(s, ask, 1260., Some(seen));
    });
    settle(&mut rt, 4);
    let open = start.elapsed();
    let landed = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some("ask-entry-4") && e.visible[3] > 1.)
    };
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    while !landed(&rt) && Instant::now() < deadline {
        rt.frame(0.);
    }
    assert!(landed(&rt), "the ask did not open on its first new reply");
    let elements = rt.elements();
    let surface = elements
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(crate::dialog::SURFACE))
        .expect("the ask dialog did not open");
    let inside = format!("{}/", surface.path);
    let count = elements
        .iter()
        .filter(|e| !e.exiting && (e.path == surface.path || e.path.starts_with(&inside)))
        .count();
    let timing = if cfg!(debug_assertions) {
        String::new()
    } else {
        let [x, y, w, h] = super::rect_of(&rt, "ask-details").expect("no thread viewport");
        let mut scroll = std::time::Duration::ZERO;
        const FRAMES: u32 = 40;
        for _ in 0..FRAMES {
            rt.wheel(x + w / 2., y + h / 2., -120.);
            let start = Instant::now();
            rt.frame(1. / 60.);
            scroll += start.elapsed();
        }
        format!(
            "; open {:.1} ms; mean scroll frame {:.2} ms ({FRAMES} frames)",
            open.as_secs_f64() * 1000.,
            (scroll / FRAMES).as_secs_f64() * 1000.,
        )
    };
    const ASK_BUDGET: usize = 1_000;
    println!("The ask dialog mounts {count} elements (budget {ASK_BUDGET}){timing}");
    assert!(
        (1..=ASK_BUDGET).contains(&count),
        "The ask dialog mounts {count} elements (budget {ASK_BUDGET}){timing}"
    );
}

#[test]
fn magic_context_busy_memories_stay_within_the_mounted_element_budget() {
    let mut rt = super::window_of((1440., 900.));
    rt.update(|s, _| crate::source::magic_context::busy(s));
    magic_context::until(&mut rt, |rt| {
        super::rect_of(rt, "mc-history-0").is_some()
            && super::rect_of(rt, "mc-pick-count").is_some()
            && super::rect_of(rt, "mc-memory-1").is_some()
    });
    rt.update(|_, _| {});
    rt.frame(0.);
    let count = rt.stats.layout_nodes;
    assert_eq!(rt.state.view_of(crate::state::FIRST).id, "Memories");
    let held = rt.state.magic_context(crate::state::FIRST);
    assert_eq!(held.view.memories.picked().len(), 200);
    assert_eq!(held.categories().collect::<Vec<_>>().len(), 6);
    assert_eq!(held.lines().len(), 6 * 501);
    assert_eq!(held.detail().unwrap().history.len(), 50);
    let registry = rt.state.data.projects.registry.as_ref().unwrap();
    assert_eq!(registry.projects.as_ref().unwrap().len(), 40);
    assert_eq!(registry.workspaces.as_ref().unwrap().len(), 8);
    assert!(rt.stats.commits > 0);
    assert!(
        (1..=BUDGET).contains(&count),
        "Magic Context mounts {count} elements (budget {BUDGET})"
    );
    println!("Magic Context mounts {count} elements (budget {BUDGET})");
}

#[test]
fn magic_context_busy_tabs_and_panes_stay_within_the_mounted_element_budget() {
    for (state, visible) in [("run", "mc-run-2"), ("panes", "mc-group-dreamer-4")] {
        let mut rt = super::window_of((1440., 900.));
        rt.update(|s, _| crate::source::magic_context::busy_tabs(s, state));
        magic_context::until(&mut rt, |rt| super::rect_of(rt, visible).is_some());
        let held = rt.state.magic_context(crate::state::FIRST);
        match state {
            "run" => assert_eq!(held.run_detail().unwrap().changed_memory_ids.len(), 100),
            _ => assert!(super::rect_of(&rt, "mc-group-memories-3").is_some()),
        }
        let count = rt.stats.layout_nodes;
        assert!(
            (1..=BUDGET).contains(&count),
            "Magic Context {state} mounts {count} elements (budget {BUDGET})"
        );
        println!("Magic Context {state} mounts {count} elements (budget {BUDGET})");
    }
}

/// The Simulator tab with both sections unfolded over a project of a
/// thousand memories builds only the rows near sight.
#[test]
fn magic_context_simulator_stays_within_the_mounted_element_budget() {
    use crate::source::magic_context::simulator::{Story, scene};
    use alfonso_core::magic_context::simulator::Section;

    let mut rt = super::window_of((1440., 900.));
    rt.update(|s, _| {
        scene(s, Story::Rest);
        let simulator = &mut s.windows.first_mut().magic.simulator;
        simulator.unfolded.extend([Section::In, Section::Out]);
    });
    magic_context::until(&mut rt, |rt| super::rect_of(rt, "mc-sim-row-1").is_some());
    rt.frame(0.);
    let count = rt.stats.layout_nodes;
    assert!(
        (1..=BUDGET).contains(&count),
        "The Simulator mounts {count} elements (budget {BUDGET})"
    );
    println!("The Simulator mounts {count} elements (budget {BUDGET})");
}

/// Every page of the reworked Settings as its pictures draw it, and the
/// page with names long enough to wrap wherever a name goes, at each
/// picture's size, at the top of its rows and scrolled to their end, builds
/// no more than the budget.
#[test]
fn settings_rework_pages_stay_within_the_mounted_budget() {
    let mut drawn: Vec<(String, (f32, f32))> = crate::panes::settings::rework_pictures()
        .into_iter()
        .map(|picture| (picture.scene, picture.size))
        .collect();
    for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
        drawn.push(("settings-rework-long".into(), size));
    }
    let mut heaviest = (0, String::new());
    for (scene, size) in drawn {
        let mut rt = super::nothing_touches::scene(&scene, size, None);
        let rows = rt
            .elements()
            .into_iter()
            .find_map(|e| e.key.filter(|key| key.starts_with("settings-page-")))
            .expect("the Settings page's rows");
        for end in [false, true] {
            if end {
                let rows = rows.clone();
                rt.update(move |_, tx| tx.scroll_to_instant(rows, 0., 100_000.));
                settle(&mut rt, 4);
            }
            rt.update(|_, _| {});
            rt.frame(0.);
            let count = rt.stats.layout_nodes;
            let at = format!("{scene} at {size:?}{}", if end { ", scrolled" } else { "" });
            assert!(
                (1..=BUDGET).contains(&count),
                "{at} mounts {count} elements (budget {BUDGET})"
            );
            if count > heaviest.0 {
                heaviest = (count, at);
            }
        }
    }
    println!(
        "The heaviest Settings page, {}, mounts {} elements (budget {BUDGET})",
        heaviest.1, heaviest.0
    );
}

/// The Licenses page over more projects than a real download lists, and a
/// project's page over a text longer than any of theirs, at the top and
/// scrolled to their end.
#[test]
fn settings_licenses_stay_within_the_mounted_budget() {
    for (name, held) in [("the list", false), ("one project", true)] {
        let mut rt = super::window_of((1728., 1080.));
        rt.update(|s, _| crate::panes::settings::large_licenses(s, 900, 8_000, held));
        settle(&mut rt, 8);
        let page = rt
            .elements()
            .into_iter()
            .find_map(|e| e.key.filter(|key| key.starts_with("settings-page-")))
            .expect("the Settings page's rows");
        for end in [false, true] {
            if end {
                let page = page.clone();
                rt.update(move |_, tx| tx.scroll_to_bottom_instant(page));
                settle(&mut rt, 4);
            }
            rt.update(|_, _| {});
            rt.frame(0.);
            let count = rt.stats.layout_nodes;
            assert!(
                (1..=BUDGET).contains(&count),
                "{name}, at its end: {end}, mounts {count} elements (budget {BUDGET})"
            );
            println!("Licenses, {name}, at its end: {end}, mounts {count} elements");
        }
    }
}

/// The Models tab of AI Model Routing's page with `tasks` tasks and 400
/// models, most of them of one plan, which shows them all. Every request is
/// kept for the test and none is sent.
fn routing_models(tasks: usize) -> Runtime<App> {
    use serde_json::json;

    use crate::source::routing_page::tests as wire;

    let mut page = wire::sample(wire::PAGE);
    let models = page["models"].as_array_mut().unwrap();
    let like = models.iter().find(|model| model["id"] == "xai/grok-4.7");
    let like = like.unwrap().clone();
    for at in models.len()..400 {
        let mut model = like.clone();
        model["id"] = json!(format!("openai/extra-{at}"));
        model["name"] = json!(format!("Extra {at}"));
        model["plan"] = json!("openai");
        models.push(model);
    }
    let served = page["tasks"].as_array_mut().unwrap();
    let like = served.iter().find(|task| task["id"] == wire::DELEGATED);
    let like = like.unwrap().clone();
    for at in served.len()..tasks {
        let mut task = like.clone();
        task["id"] = json!(format!("extra.task-{at}"));
        task["title"] = json!(format!("Extra task {at}"));
        page["tasks"].as_array_mut().unwrap().push(task);
        for list in ["plans", "models"] {
            for row in page[list].as_array_mut().unwrap() {
                let rule = row["tasks"][wire::DELEGATED].clone();
                row["tasks"][format!("extra.task-{at}")] = rule;
            }
        }
    }
    let mut rt = super::window_of((1728., 1080.));
    rt.update(|s, tx| {
        s.show_view_keyed(crate::views::SETTINGS_PLACE);
        wire::serve(s);
        let module = alfonso_core::wire::Op::RoutingSettingsPage.module();
        let page = alfonso_core::panes::settings::Page::Module(module.into());
        crate::panes::settings::open(s, page, tx);
        let now = crate::gate::now(s);
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(now);
    });
    settle(&mut rt, 4);
    rt.update(|s, _| {
        let (id, _) = wire::page_asked(wire::calls(s));
        wire::answer_page(s, id, &page);
    });
    settle(&mut rt, 4);
    for (role, control) in [("tab", "Models"), ("button", "Show 392 models")] {
        let at = rt.elements().into_iter().find(|e| {
            let named = e.label.as_deref() == Some(control);
            named && e.role == role && !e.exiting
        });
        let at = at.unwrap_or_else(|| panic!("no {control}")).rect;
        super::click(&mut rt, at);
        settle(&mut rt, 4);
    }
    rt.update(|s, _| {
        wire::calls(s);
    });
    rt
}

/// The key of the Models tab's table.
fn routing_table(rt: &Runtime<App>) -> String {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "grid")
        .and_then(|e| e.key)
        .expect("the table is drawn")
}

/// AI Model Routing's table of 400 models, the largest plan's all shown, at
/// its top, all the way down and at its last column.
#[test]
fn routing_models_stay_within_the_mounted_budget() {
    for tasks in [6, 20] {
        let mut rt = routing_models(tasks);
        let table = routing_table(&rt);
        let mut most = (0, 0.);
        let mut built = 0;
        let mut at = 0.;
        let mut seen = 0.;
        loop {
            let to = table.clone();
            rt.update(move |_, tx| tx.scroll_to_instant(to, 5_000., at));
            settle(&mut rt, 3);
            rt.update(|_, _| {});
            rt.frame(0.);
            most = if rt.stats.layout_nodes > most.0 {
                (rt.stats.layout_nodes, at)
            } else {
                most
            };
            let elements = rt.elements();
            let rows = elements.iter().filter(|e| !e.exiting && e.role == "row");
            built = built.max(rows.count());
            let now = scrolled(&rt, &table).expect("the table scrolls");
            if now < at - 1. {
                break;
            }
            seen = now;
            at += 450.;
        }
        println!(
            "The Models tab with {tasks} tasks and 400 models mounts at most {} elements (at \
             {}), with {built} rows built (budget {BUDGET})",
            most.0, most.1
        );
        assert!(seen > 10_000., "{tasks} tasks: the table ends at {seen}");
        assert!((10..100).contains(&built), "{tasks} tasks: {built} rows");
        assert!(
            (1..=BUDGET).contains(&most.0),
            "The Models tab with {tasks} tasks mounts {} elements (budget {BUDGET})",
            most.0
        );
    }
}

/// By key to a cell far down the table's last column and back to the first
/// models: each time the cell in sight has the keyboard, and its menu sends
/// its own rule.
#[test]
fn a_far_routing_cell_and_the_first_ones_send_their_own_rule() {
    use rune::{Key, KeyEvent, Mods};
    use serde_json::json;

    use crate::source::routing_page::tests as wire;

    let mut rt = routing_models(20);
    let table = routing_table(&rt);
    let to = table.clone();
    rt.update(move |_, tx| tx.focus(to, true));
    settle(&mut rt, 3);
    let push = |rt: &mut Runtime<App>, key: Key| {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(rt, 3);
    };
    // The model and the task the cell with the keyboard names.
    let here = |rt: &Runtime<App>| {
        let cell = rt.elements().into_iter().find(|e| e.focused && !e.exiting);
        let cell = cell.expect("a cell has the keyboard");
        assert_eq!(cell.role, "gridcell");
        let [_, _, w, h] = cell.visible;
        assert!(w > 0. && h > 0., "{:?} is out of sight", cell.label);
        let words = cell.label.unwrap().to_string();
        let (names, _) = words.split_once(": ").unwrap();
        let (model, task) = names.rsplit_once(", ").unwrap();
        (model.to_owned(), task.to_owned())
    };
    // Return opens the menu at the rule the cell has. Both cells are at
    // Automatic, the first of the three, and Never is the last.
    let never = |rt: &mut Runtime<App>| {
        push(rt, Key::Enter);
        push(rt, Key::Down);
        push(rt, Key::Down);
        push(rt, Key::Enter);
        let mut sent = Vec::new();
        rt.update(|s, _| sent = wire::calls(s));
        let (id, body) = wire::page_asked(sent);
        let failure = alfonso_core::wire::routing_page::Failure::InvalidChange(None);
        rt.update(move |s, _| wire::fail_page(s, id, failure));
        settle(rt, 3);
        body["change"].clone()
    };
    let rule = |model: &str, task: &str| json!({"kind": "rule", "target": {"model": model}, "task": task, "state": "never"});
    push(&mut rt, Key::End);
    for _ in 0..30 {
        push(&mut rt, Key::PageDown);
    }
    let (model, task) = here(&rt);
    let number = model.strip_prefix("Extra ").expect("one of the many");
    assert_eq!(task, "Extra task 19");
    let sent = never(&mut rt);
    assert_eq!(
        sent,
        rule(&format!("openai/extra-{number}"), "extra.task-19")
    );
    assert_eq!(here(&rt), (model, task), "the keyboard is back at the cell");

    for _ in 0..31 {
        push(&mut rt, Key::PageUp);
    }
    push(&mut rt, Key::Home);
    // From the first plan's row down to OpenAI's Terra, two columns on.
    for _ in 0..10 {
        if here(&rt).0 == "GPT-6.1 Terra" {
            break;
        }
        push(&mut rt, Key::Down);
    }
    assert_eq!(here(&rt).0, "GPT-6.1 Terra");
    push(&mut rt, Key::Right);
    push(&mut rt, Key::Right);
    assert_eq!(here(&rt).1, "Delegated work");
    let sent = never(&mut rt);
    assert_eq!(sent, rule("openai/gpt-6.1-terra", wire::DELEGATED));
}

struct Floor {
    page: &'static str,
    nodes: usize,
    // In a page with several panes of a kind, compare their counts heaviest first.
    panes: &'static [(Component, &'static [usize])],
}

use Component::{Alfonso, Asks, Breakdown, Cache, Computers, Context};
use Component::{DeviceApprovals, Timeline};
use Component::{Room, RoomList, RoomMembers};

// Rune's laid-out nodes per page and inspector elements per pane, measured
// on a fleet of 43 made-up Alfonsos at 1728 × 1080.
// Fleet has no floor: its card list now builds only the cards in sight.
// A Board pane has no floor either: it now builds only the lanes in sight.
// Nor has a Chat, a Transcript or a Step log pane: at its end, where it
// rests, each builds only what its viewport and its reach need. So does a
// Work pane, and an Artifacts pane, each with a thousand rows here.
// A page's floor leaves out what those panes measured, named beside it.
const FLOORS: &[Floor] = &[
    // The board measured 355, the chat 329, the step log 271 and the work 213
    // of this page's 2,834.
    Floor {
        page: busy_fleet::REARRANGED_FOCUS,
        nodes: 1_666,
        panes: &[
            (Cache, &[710]),
            (Timeline, &[106]),
            (Breakdown, &[93]),
            (Asks, &[14]),
            (Alfonso, &[14]),
            (Context, &[13]),
        ],
    },
    // The eight transcripts measured 467 and seven times 262 of this page's
    // 3,771.
    Floor {
        page: busy_fleet::EIGHT_CHATS,
        nodes: 1_470,
        panes: &[(Cache, &[32, 16, 16, 16, 16, 16, 16, 16])],
    },
    // The four boards measured 1,162, 978, 790 and 331 of this page's 4,362.
    Floor {
        page: busy_fleet::FOUR_BOARDS,
        nodes: 1_101,
        panes: &[(Asks, &[168, 78, 63, 33])],
    },
    // A Room pane builds only what its viewport and its reach need, so this
    // floor leaves it out by its own count (`FLOOR_LEAVES_OUT`); the page
    // test checks instead that it shows the room's newest post. The page
    // measured 2,238, the Room pane 257 of it. The busy list has one room more
    // than it did when the rail still had a Runs row, to keep at least that
    // much work on screen.
    Floor {
        page: "Rooms",
        nodes: 1_981,
        panes: &[(RoomList, &[1_277]), (RoomMembers, &[17])],
    },
    // The list builds only the cards near sight: it measured 127 of this
    // page's 1,058, and the page's floor is the rest.
    Floor {
        page: "Artifacts",
        nodes: 931,
        panes: &[],
    },
    // Flows has no floor: its flat list used to mount every flow card.
    // Permissions has no floor: its list now builds only the cards in sight.
    // It measured 1,839 of this page's 2,603, and the page's floor is the rest.
    // Computers measures 57 inspector elements with its rows closed, instead
    // of mounting one computer's full details as soon as the page opens.
    Floor {
        page: "Computers",
        nodes: 764,
        panes: &[(Computers, &[57]), (DeviceApprovals, &[8])],
    },
    Floor {
        page: "Usage",
        nodes: 1_221,
        panes: &[],
    },
    Floor {
        page: "Analytics",
        nodes: 1_178,
        panes: &[],
    },
    // Most of AFT's descriptions are one sentence, so few rows draw a More
    // control: the page measured 922, and 965 when more of them were longer.
    Floor {
        page: "Settings",
        nodes: 905,
        panes: &[],
    },
];

// Panes a page's floor leaves out by their own count: the page's count less
// theirs, as the test measures both, is compared with the floor.
const FLOOR_LEAVES_OUT: &[(&str, Component)] = &[("Rooms", Room)];

/// The Projects place with a workspace of as many projects as a real
/// registry holds: its cards stand three to a row in a virtual list, which
/// builds the rows near sight (at this size, two viewports either side
/// reach every row). The busy fleet's own registry is never read, so the
/// page list below shows this place still reading.
#[test]
fn projects_cards_stay_within_the_mounted_budget() {
    let mut rt = super::window_of((1728., 1080.));
    rt.update(|s, _| crate::panes::projects::scene(s, "many"));
    settle(&mut rt, 4);
    rt.update(|_, _| {});
    rt.frame(0.);
    let count = rt.stats.layout_nodes;
    let cards = rt
        .elements()
        .iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("projects-project:"))
        })
        .count();
    let listed = rt.state.data.projects.registry.as_ref().unwrap();
    assert_eq!(listed.projects.as_ref().unwrap().len(), 42);
    assert!(cards > 0, "the place drew no cards");
    println!("Projects mounts {count} elements with {cards} of 42 cards built (budget {BUDGET})");
    assert!(
        (1..=BUDGET).contains(&count),
        "Projects mounts {count} elements (budget {BUDGET})"
    );
}

/// The Budgets tab in Analytics, with more than a hundred agents,
/// projects and sign-ins that charge per use, each with its limit: its one
/// list builds only the lines near sight. Counted with a computer's
/// Details open, with a row's editor open and its change held in the bar
/// under the list, and with the list scrolled to its far end.
#[test]
fn budgets_with_a_hundred_limits_of_each_kind_stays_within_the_mounted_budget() {
    use alfonso_core::analytics::Tab;
    use alfonso_core::panes::spending::{Page, Scope};

    use crate::panes::analytics::budgets_scenes::{self, State, WORKSHOP_DESK};
    use crate::panes::analytics::{budget_edit, budgets};

    let mut rt = super::window_of((1440., 900.));
    rt.update(|s, _| {
        budgets_scenes::approved(s, State::Home);
        // A hundred more of each, each a copy of the row of its kind the
        // sample has, under its own id.
        crate::shown::Shown::apply(&mut s.data.spending, |held| {
            let Some(Ok(read)) = held.read.as_mut() else {
                panic!("the sample's report")
            };
            let status = &mut read.status;
            for rows in [
                &mut status.alfonso,
                &mut status.project,
                &mut status.sign_in,
            ] {
                let rows = rows.as_mut().expect("a readable section");
                let sample = rows.values().next().expect("a named limit").clone();
                for n in 0..100 {
                    rows.insert(format!("extra-{n}"), sample.clone());
                }
            }
            true
        });
        let window = s.windows.first_id();
        let pane = budget_edit::pane_of(s, window).expect("Analytics is shown");
        s.windows
            .get_mut(window)
            .panes
            .budgets
            .open_details(pane, WORKSHOP_DESK);
    });
    settle(&mut rt, 4);
    assert_eq!(rt.state.data.analytics.tab, Tab::Budgets);
    let Page::Shown(shown) = budgets::page(&rt.state) else {
        panic!("Budgets shows the report")
    };
    let kinds = [
        shown.alfonsos.len(),
        shown.projects.len(),
        shown.sign_ins.len(),
    ];
    assert!(kinds.iter().all(|rows| *rows > 100), "{kinds:?}");
    let count = |rt: &mut Runtime<App>| {
        rt.update(|_, _| {});
        rt.frame(0.);
        rt.stats.layout_nodes
    };
    let window = rt.state.windows.first_id();
    let pane = budget_edit::pane_of(&rt.state, window).expect("Analytics is shown");
    let opened = rt.elements().iter().any(|e| {
        !e.exiting && e.text.as_deref() == Some(alfonso_core::panes::spending::computers::CHARGED)
    });
    assert!(opened, "Workshop Desk's Details are open");
    let details = count(&mut rt);

    let edit = super::rect_of(&rt, &budget_edit::edit_key(pane, &Scope::Overall))
        .expect("the overall row's Edit budget");
    super::click(&mut rt, edit);
    settle(&mut rt, 3);
    let day = budget_edit::field_key(pane, &Scope::Overall, budget_edit::DAY);
    assert!(super::rect_of(&rt, &day).is_some(), "the editor is open");
    for (key, cmd) in [
        (rune::Key::Command('a'), true),
        (rune::Key::Text("5".into()), false),
    ] {
        rt.key(rune::KeyEvent {
            key,
            mods: rune::Mods {
                cmd,
                ..rune::Mods::default()
            },
        });
        settle(&mut rt, 3);
    }
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some("1 unsaved change")),
        "the change is held"
    );
    let editing = count(&mut rt);

    let scroller = format!("analytics-scroll-{pane}");
    rt.update(move |_, tx| tx.scroll_to_instant(scroller, 0., 1e9));
    settle(&mut rt, 6);
    let end = count(&mut rt);
    println!(
        "Budgets with {kinds:?} Fonsos, projects and sign-ins mounts {details} elements with \
         Details open, {editing} with an editor open and {end} scrolled to its end (budget \
         {BUDGET})"
    );
    for (what, count) in [
        ("Details open", details),
        ("an editor open", editing),
        ("its end", end),
    ] {
        assert!(
            (1..=BUDGET).contains(&count),
            "Budgets with {what} mounts {count} elements (budget {BUDGET})"
        );
    }
}

/// The scroll position of the element keyed `key`, as a screen reader
/// is told it.
fn scrolled(rt: &Runtime<App>, key: &str) -> Option<f32> {
    fn at<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
        if node["key"].as_str() == Some(key) {
            return Some(node);
        }
        node["children"]
            .as_array()?
            .iter()
            .find_map(|child| at(child, key))
    }
    let tree = rt.accessibility_json();
    at(&tree, key)?["scroll"][1].as_f64().map(|y| y as f32)
}

/// Budgets with three hundred Generated media rules, each with what it
/// has left or one that asks, beside a hundred Alfonsos', projects' and
/// sign-ins' limits: its one list builds only the lines near sight. Counted
/// at every step of a scroll from the top to the far end, and with a rule's
/// dialog open over the middle of the media rules.
#[test]
fn budgets_with_hundreds_of_media_rules_stays_within_the_mounted_budget() {
    use alfonso_core::panes::spending::Page;
    use serde_json::json;

    use crate::panes::analytics::budget_media_scenes::{self as scenes, Sample, State};
    use crate::panes::analytics::{budget_edit, budget_media, budgets};

    const RULES: usize = 300;
    const KINDS: [(&str, &str); 6] = [
        ("image", "image"),
        ("video", "video"),
        ("speech", "speech"),
        ("transcription", "transcription"),
        ("music", "music"),
        // A rule for every kind is `all` in the settings, `media` in the
        // status.
        ("all", "media"),
    ];
    let mut rt = super::window_of((1440., 900.));
    // A window the person uses, whose settings calls are recorded, not
    // sent: its Edit buttons can open a rule.
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(std::time::Instant::now());
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 5,
            ready: 5,
        };
        let now = crate::gate::now(s);
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(now);
    });
    settle(&mut rt, 4);
    rt.update(|s, _| {
        scenes::media(s, State::Limits);
        let ids = scenes::ids(s);
        let mut user = scenes::saved(Sample::Rules, &ids);
        let mut reply = scenes::status_reply(Sample::Rules, &ids);
        let status = &mut reply["result"];
        let day_reset = status["overall"]["day"]["resets_at_ms"].clone();
        let month_reset = status["overall"]["month"]["resets_at_ms"].clone();
        // Each Alfonso has one rule for each kind: every rule's target and
        // kind are its own. A third ask; the others are daily or monthly
        // allowances the status counts.
        for n in 0..RULES {
            let (kind, covers) = KINDS[n % KINDS.len()];
            let id = format!("busy-rule-{n}");
            let agent = format!("busy-alfonso-{}", n / KINDS.len());
            let (mode, row) = match n % 3 {
                0 => (
                    json!("ask"),
                    json!({"covers": covers, "mode": "ask", "rule_id": id, "scope": "alfonso", "id": agent}),
                ),
                at => {
                    let (period, reset) = if at == 1 {
                        ("day", &day_reset)
                    } else {
                        ("month", &month_reset)
                    };
                    (
                        json!({"limit": 5, "period": period}),
                        json!({
                            "covers": covers, "estimated_nanos": 0, "held_nanos": 0,
                            "id": agent, "limit_nanos": 5_000_000_000_u64, "mode": "limit",
                            "period": period, "priced_nanos": 1_000_000_000_u64,
                            "reached": false, "resets_at_ms": reset, "rule_id": id,
                            "scope": "alfonso", "spent_nanos": 1_000_000_000_u64
                        }),
                    )
                }
            };
            user["spend_limits"]["media"]
                .as_array_mut()
                .expect("the published rules")
                .push(json!({"id": id, "kind": kind, "mode": mode, "scope": {"alfonso": agent}}));
            status["media"]
                .as_array_mut()
                .expect("the published status's rules")
                .push(row);
        }
        // A hundred more of each other limit, each a copy of the
        // published Alfonso's row under its own id.
        let sample = status["alfonso"][ids.agent.as_str()].clone();
        for (map, name) in [
            ("alfonso", "busy-alfonso"),
            ("project", "busy-project"),
            ("sign_in", "busy-sign-in"),
        ] {
            for n in 0..100 {
                status[map][format!("{name}-limit-{n}")] = sample.clone();
            }
        }
        scenes::install_settings(s, &user);
        let status = scenes::read_status(&reply);
        crate::shown::Shown::apply(&mut s.data.spending, |held| {
            let Some(Ok(read)) = held.read.as_mut() else {
                panic!("the published status")
            };
            read.status = status;
            true
        });
    });
    settle(&mut rt, 4);
    let section = budget_media::shown(&rt.state).section;
    assert_eq!(section.rows.len(), RULES + 6);
    assert!(section.default_row.is_some() && !section.incomplete);
    let counted = section.rows.iter().filter(|row| row.balance.is_some());
    assert!(
        counted.count() >= RULES / 2,
        "the status counts the busy rules"
    );
    let Page::Shown(shown) = budgets::page(&rt.state) else {
        panic!("Budgets shows the report")
    };
    let kinds = [
        shown.alfonsos.len(),
        shown.projects.len(),
        shown.sign_ins.len(),
    ];
    assert!(kinds.iter().all(|rows| *rows >= 100), "{kinds:?}");

    let count = |rt: &mut Runtime<App>| {
        rt.update(|_, _| {});
        rt.frame(0.);
        rt.stats.layout_nodes
    };
    let window = rt.state.windows.first_id();
    let pane = budget_edit::pane_of(&rt.state, window).expect("Analytics is shown");
    let scroller = format!("analytics-scroll-{pane}");
    let rule_prefix = format!("analytics-{pane}-budgets-media-busy-rule-");
    let rule_keys = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .filter(|e| {
                !e.exiting
                    && e.key
                        .as_deref()
                        .is_some_and(|key| key.starts_with(&rule_prefix))
            })
            .count()
    };
    // Down the whole list, a screen at a time, to its far end, noting
    // where a rule in the middle of the media rules is in sight.
    let middle = format!("busy-rule-{}", RULES / 2 + 1);
    let edit = budget_media::slot_key(pane, &middle);
    let mut middle_at = None;
    let mut most = (0, 0.);
    let mut rules_seen = 0;
    let mut at = 0.;
    let mut steps = 0;
    loop {
        let to = scroller.clone();
        rt.update(move |_, tx| tx.scroll_to_instant(to, 0., at));
        settle(&mut rt, 3);
        let mounted = count(&mut rt);
        if mounted > most.0 {
            most = (mounted, at);
        }
        rules_seen += rule_keys(&rt);
        if middle_at.is_none() && super::rect_of(&rt, &edit).is_some() {
            middle_at = Some(at);
        }
        let now = scrolled(&rt, &scroller).expect("the list scrolls");
        steps += 1;
        if now < at - 1. || steps > 400 {
            break;
        }
        at += 700.;
    }
    assert!(steps > 40, "the list is a long one: {steps} screens");
    assert!(rules_seen > 0, "the scroll passes the media rules");

    // A rule's dialog open over the middle of the media rules, by its Edit
    // and the keyboard.
    let middle_at = middle_at.expect("the scroll passes the middle rule");
    let to = scroller.clone();
    rt.update(move |_, tx| tx.scroll_to_instant(to, 0., middle_at));
    settle(&mut rt, 6);
    assert!(
        super::rect_of(&rt, &edit).is_some(),
        "the middle rule's Edit is in sight at {middle_at}"
    );
    let target = edit.clone();
    rt.update(move |_, tx| tx.focus(&target, true));
    settle(&mut rt, 4);
    let slot = budget_media::shown(&rt.state)
        .section
        .rows
        .into_iter()
        .find(|row| row.id == middle)
        .map(|row| row.slot);
    let keyboard = rt
        .elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .map(|e| (e.key, e.disabled, e.label));
    assert_eq!(
        keyboard.as_ref().and_then(|(key, _, _)| key.as_deref()),
        Some(edit.as_str()),
        "the keyboard is in the middle rule's Edit: {keyboard:?}, {slot:?}"
    );
    super::press_return(&mut rt, false);
    settle(&mut rt, 4);
    let open = budget_edit::editors(&rt.state)
        .media()
        .and_then(|dialog| dialog.rule.clone());
    assert_eq!(
        open.as_deref(),
        Some(middle.as_str()),
        "Return on its Edit opens it"
    );
    let dialog = count(&mut rt);
    println!(
        "Budgets with {} media rules and {kinds:?} Fonsos, projects and sign-ins mounts at \
         most {} elements over {steps} scroll steps (at {}), and {dialog} with a rule's dialog \
         open (budget {BUDGET})",
        RULES + 6,
        most.0,
        most.1
    );
    for (what, count) in [("scrolling", most.0), ("a rule's dialog open", dialog)] {
        assert!(
            (1..=BUDGET).contains(&count),
            "Budgets with hundreds of media rules mounts {count} elements while {what} (budget \
             {BUDGET})"
        );
    }
}

/// An existing Alfonso's 300 skills, each with every control a row may have:
/// only the rows near sight are built, wherever the list stands. The
/// keyboard goes from the tab to the first skill, to the last one in one
/// press, and from there to that skill's own choices.
#[test]
fn a_page_of_three_hundred_skills_stays_within_the_mounted_budget() {
    use rune::{Key, KeyEvent};

    let (_, scene) = crate::dialog::persona_config::scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "persona-config-skills-many")
        .expect("the scene of many skills");
    for size in [(1440., 900.), (980., 640.)] {
        let mut rt = super::window_of(size);
        rt.update(|s, _| scene(s));
        settle(&mut rt, 8);
        let row = |at: usize, part: &str| format!("persona-config-skill-synthetic:{at}-{part}");
        let within = |rt: &mut Runtime<App>, place: &str| {
            rt.update(|_, _| {});
            rt.frame(0.);
            let count = rt.stats.layout_nodes;
            let built = rt
                .elements()
                .iter()
                .filter(|e| {
                    let key = e.key.as_deref().unwrap_or_default();
                    !e.exiting
                        && key.starts_with("persona-config-skill-")
                        && key.ends_with("-words")
                })
                .count();
            println!(
                "300 skills at {size:?}, {place}: {count} elements, {built} rows built (budget \
                 {BUDGET})"
            );
            assert!(
                (1..60).contains(&built),
                "{size:?}, {place}: {built} rows built"
            );
            assert!(
                (1..=BUDGET).contains(&count),
                "300 skills at {size:?}, {place}, mount {count} elements (budget {BUDGET})"
            );
        };
        within(&mut rt, "at the top");
        let focused = |rt: &Runtime<App>| {
            let elements = rt.elements();
            elements.into_iter().find(|e| e.focused).expect("a focus")
        };
        rt.update(|_, tx| crate::ui::focus(tx, "persona-config-tab-skills"));
        settle(&mut rt, 3);
        rt.key(KeyEvent::from(Key::Tab));
        settle(&mut rt, 3);
        assert_eq!(focused(&rt).key, Some(row(0, "reset")), "{size:?}");
        rt.key(KeyEvent::from(Key::End));
        settle(&mut rt, 6);
        let last = focused(&rt);
        assert_eq!(last.key, Some(row(299, "words")), "{size:?}");
        let [_, top, _, height] =
            super::rect_of(&rt, "persona-config-list-skills").expect("the panel");
        assert!(
            last.rect[1] >= top && last.rect[1] + last.rect[3] <= top + height,
            "{size:?}: the last skill is out of sight"
        );
        within(&mut rt, "at the end");
        for _ in 0..2 {
            rt.key(KeyEvent::from(Key::Tab));
            settle(&mut rt, 3);
        }
        let choice = focused(&rt);
        assert_eq!(
            (choice.role, choice.label.as_deref()),
            ("radio", Some("Search"))
        );
        assert!(choice.path.contains("synthetic:299"), "{}", choice.path);
    }
}

/// The status page with a module's details open at their busiest: 256
/// processes and a log of 5,000 lines, beside the list in a wide window and
/// over it in a narrow one. Each list builds only the rows near sight.
#[test]
fn status_page_busy_details_stay_within_the_mounted_budget() {
    let (_, scene) = crate::panes::status_page::scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "status-page-details-busy")
        .expect("the busy details scene");
    for size in [(1440., 900.), (900., 900.)] {
        let mut rt = super::window_of(size);
        rt.update(|s, _| scene(s));
        settle(&mut rt, 4);
        rt.update(|_, _| {});
        rt.frame(0.);
        let count = rt.stats.layout_nodes;
        let built = |prefix: &str| {
            rt.elements()
                .iter()
                .filter(|e| {
                    !e.exiting && e.key.as_deref().is_some_and(|key| key.starts_with(prefix))
                })
                .count()
        };
        let (processes, lines) = (built("status-process-"), built("status-log-line-"));
        let width = size.0;
        println!(
            "The status page's busy details at {width} wide mount {count} elements, with \
             {processes} of 256 processes and {lines} of 5,000 log lines built (budget {BUDGET})"
        );
        assert!(
            (1..256).contains(&processes),
            "{width} wide: {processes} process rows built"
        );
        assert!(
            (1..5_000).contains(&lines),
            "{width} wide: {lines} log lines built"
        );
        assert!(
            (1..=BUDGET).contains(&count),
            "The status page's busy details at {width} wide mount {count} elements (budget \
             {BUDGET})"
        );
    }
}

#[test]
fn the_doctor_over_the_busy_focus_page_stays_within_the_mounted_budget() {
    let mut rt = busy_fleet::window("Focus");
    settle(&mut rt, 4);
    rt.update(|s, _| crate::dialog::doctor::scenes::show(s, "doctor-found"));
    settle(&mut rt, 4);
    rt.update(|_, _| {});
    rt.frame(0.);
    let count = rt.stats.layout_nodes;
    assert_eq!(rt.state.view_of(crate::state::FIRST).id, "Focus");
    assert!(rt.stats.commits > 0, "the window did not commit");
    assert!(
        (1..=BUDGET).contains(&count),
        "the doctor over Focus mounts {count} elements (budget {BUDGET})"
    );
    println!("the doctor over Focus mounts {count} elements (budget {BUDGET})");
}

#[test]
fn doctor_talk_over_the_busy_focus_page_stays_within_the_mounted_budget() {
    let mut rt = busy_fleet::window("Focus");
    settle(&mut rt, 4);
    rt.update(|s, _| crate::dialog::doctor::talk_scenes::show(s, "doctor-talk-long"));
    settle(&mut rt, 4);
    rt.update(|_, _| {});
    rt.frame(0.);
    let count = rt.stats.layout_nodes;
    assert_eq!(rt.state.view_of(crate::state::FIRST).id, "Focus");
    assert!(rt.stats.commits > 0, "the window did not commit");
    assert!(
        (1..=BUDGET).contains(&count),
        "doctor talk over Focus mounts {count} elements (budget {BUDGET})"
    );
    println!("doctor talk over Focus mounts {count} elements (budget {BUDGET})");
}

#[test]
fn busy_fleet_pages_stay_within_the_mounted_element_budget() {
    let mut floor_failures = Vec::new();
    let mut budget_failures = Vec::new();
    println!(
        "{:<18} {:>8} {:>8} {:>8}  panes (floor in parentheses)",
        "Page", "Mounted", "Ceiling", "Floor"
    );
    for page in FIRST_PAGES
        .into_iter()
        // The page of an area above this library is measured in its crate.
        .chain(places().into_iter().filter_map(|(title, root, _)| {
            let panes = root().panes();
            let area = panes.iter().any(|(_, shown)| crate::area::draws(*shown));
            (!area).then_some(title)
        }))
        .chain(busy_fleet::CUSTOM_PAGES)
    {
        let mut rt = busy_fleet::window(page);
        settle(&mut rt, 4);
        let shown = rt.state.view_of(crate::state::FIRST);
        // A page made for the test has a new page's id and the test's name as its title.
        assert!(
            shown.id == page || shown.title() == page,
            "wrong view drawn for {page}"
        );
        // Force a commit after the page has its measured size. The layout
        // count includes every node, not just the subset in the inspector.
        rt.update(|_, _| {});
        rt.frame(0.);
        assert!(rt.stats.commits > 0, "{page} did not commit");
        let count = rt.stats.layout_nodes;
        assert!(count > 0, "{page} did not report layout nodes");
        let panes = pane_counts(&rt);
        if page == busy_fleet::REARRANGED_FOCUS {
            let elements = rt.elements();
            let mut keys = elements
                .iter()
                .filter(|e| !e.exiting)
                .filter_map(|e| e.key.as_deref());
            let parts: std::collections::BTreeSet<_> = keys
                .clone()
                .filter_map(|key| key.strip_prefix("breakdown-part-7-"))
                .collect();
            assert_eq!(parts.len(), 16, "missing legend rows: {parts:?}");
            assert!(parts.contains("unattributed"));
            assert!(
                !keys.any(|key| key.starts_with("breakdown-measure-")),
                "invisible text copies inflate the scroll range and mounted count"
            );
        }
        let left_out: usize = panes
            .iter()
            .filter(|&&(component, _)| FLOOR_LEAVES_OUT.contains(&(page, component)))
            .map(|&(_, count)| count)
            .sum();
        if page == "Flows" {
            let rows = rt
                .elements()
                .iter()
                .filter(|e| {
                    e.key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("flows-slot-") && key.contains("-flow-"))
                })
                .count();
            assert!(
                (1..=35).contains(&rows),
                "Flows built {rows} cards for 139 installed flows"
            );
        }
        let floor = FLOORS.iter().find(|floor| floor.page == page);
        let exception = EXCEPTIONS.iter().find(|(title, ..)| *title == page);
        let ceiling = exception.map_or(BUDGET, |(_, ceiling, _)| *ceiling);
        let reason = exception.map_or("", |(_, _, reason)| *reason);
        let panes = describe_panes(page, &panes, floor, &mut floor_failures);
        let page_floor = floor.map_or(0, |floor| floor.nodes);
        let floor_label = floor.map_or_else(|| "—".into(), |f| f.nodes.to_string());
        println!("{page:<18} {count:>8} {ceiling:>8} {floor_label:>8}  {panes}");
        if !reason.is_empty() {
            println!("  Exception: {reason}");
        }
        if count.saturating_sub(left_out) < page_floor {
            floor_failures.push(if left_out == 0 {
                format!("{page}: {count} mounted elements is below its floor of {page_floor}")
            } else {
                format!(
                    "{page}: {count} mounted elements less {left_out} in panes its floor leaves \
                     out is below its floor of {page_floor}"
                )
            });
        }
        if count > ceiling {
            budget_failures.push(format!(
                "{page}: {count} mounted elements exceeds {ceiling}; panes: {panes}"
            ));
        }
        if exception.is_some() && count < BUDGET {
            budget_failures.push(format!(
                "{page}: {count} mounted elements is under {BUDGET}; remove its exception"
            ));
        }
        if page == "Rooms" {
            assert_rooms_page_shows_the_newest_post(&mut rt);
        }
    }
    assert!(
        floor_failures.is_empty(),
        "Mounted element floors:\n{}",
        floor_failures.join("\n")
    );
    assert!(
        budget_failures.is_empty(),
        "Mounted element budget:\n{}",
        budget_failures.join("\n")
    );
}

/// Analytics' Runs tab with a busy month's list and its newest execution's
/// detail open over it, every call of that execution shown: more runs and
/// as many calls as the busy example of the Runs place the tab replaced,
/// which read 300 runs and a detail of 226 calls. The list and the calls
/// build only the rows near sight.
#[test]
fn busy_runs_with_a_detail_of_its_calls_stay_within_the_mounted_budget() {
    use alfonso_core::wire::runs::v2::DetailPages;

    use crate::dialog::run_detail;
    use crate::panes::analytics::runs_scenes::{self, BUSY_CALLS};

    let mut rt = super::window_of((1728., 1080.));
    rt.update(|s, _| runs_scenes::busy_detail(s));
    settle(&mut rt, 6);
    let s = &rt.state;
    let window = s.windows.first_id();
    let runs = crate::source::runs_tab::window(s, window).expect("the Runs tab");
    let listed = runs.listing().expect("the list").len();
    assert!(listed >= 300, "{listed} runs listed");
    let calls = runs
        .detail()
        .and_then(DetailPages::detail)
        .expect("the detail")
        .items
        .len();
    assert_eq!(calls, BUSY_CALLS);
    assert!(
        run_detail::opened(s, window).is_some(),
        "the detail is open"
    );
    rt.update(|_, _| {});
    rt.frame(0.);
    let count = rt.stats.layout_nodes;
    let built = rt
        .elements()
        .iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("run-detail-call-"))
        })
        .count();
    println!(
        "Runs with {listed} runs and a detail of {calls} calls mounts {count} elements, \
         {built} call lines built (budget {BUDGET})"
    );
    assert!(
        super::rect_of(&rt, &run_detail::call_key(0)).is_some(),
        "the detail shows its first call"
    );
    assert!(
        (1..calls).contains(&built),
        "{built} of {calls} call lines built"
    );
    assert!(
        (1..=BUDGET).contains(&count),
        "Runs with a detail mounts {count} elements (budget {BUDGET})"
    );
}

/// The run chart with one of its steps open over it. The chart stays drawn
/// under the step, so the window mounts both. Printed beside the total: the
/// chart's own elements under the step, the window with the chart alone
/// before the step opened, and the window with the step alone over the page
/// after the chart is let go, which is all the window drew of the two
/// before covered dialogs were drawn.
#[test]
fn a_step_over_the_run_chart_stays_within_the_mounted_budget() {
    let mut rt = super::window_of((1728., 1080.));
    let nodes = |rt: &mut Runtime<App>| {
        settle(rt, 12);
        rt.update(|_, _| {});
        rt.frame(0.);
        assert!(rt.stats.commits > 0, "the window did not commit");
        rt.stats.layout_nodes
    };
    rt.update(|s, _| crate::panes::run_chart::scene::show(s, "seat-steps"));
    let alone = nodes(&mut rt);
    rt.update(|s, _| crate::panes::run_chart::scene::open_first_step(s));
    let count = nodes(&mut rt);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::Step(_))
    ));
    let chart = rt
        .elements()
        .iter()
        .filter(|e| !e.exiting && e.path.split('/').any(|part| part == "dialog-level-0"))
        .count();
    rt.update(|s, _| s.windows.first_mut().covered_dialogs.clear());
    let step_alone = nodes(&mut rt);
    println!(
        "A step over the run chart mounts {count} elements, {chart} of them in the chart's \
         inspector tree; the chart alone mounts {alone}, and the step alone {step_alone} \
         (budget {BUDGET})"
    );
    assert!(
        (1..=BUDGET).contains(&count),
        "a step over the run chart mounts {count} elements (budget {BUDGET})"
    );
}

/// Whether the post the busy room's dialog opened at is in sight.
fn opened_post_in_sight(rt: &Runtime<App>) -> bool {
    rt.elements().iter().any(|element| {
        !element.exiting
            && element.visible[3] > 1.
            && element.label.as_deref() == Some("Opened post 100")
    })
}

/// The busy fleet's Rooms page with the dialog of its 200-post room open
/// at post 100, as soon as that post is in sight.
fn busy_room_dialog() -> Runtime<App> {
    let mut rt = busy_fleet::window("Rooms");
    rt.update(|s, tx| crate::dialog::room::open(s, "test-room-00", Some(100), None, None, tx));
    for _ in 0..20 {
        if opened_post_in_sight(&rt) {
            break;
        }
        rt.frame(0.);
    }
    assert!(
        opened_post_in_sight(&rt),
        "the budget must include the room dialog's posts"
    );
    rt
}

#[test]
fn busy_rooms_with_a_room_dialog_stay_within_the_mounted_element_budget() {
    let mut rt = busy_room_dialog();
    rt.update(|_, _| {});
    rt.frame(0.);
    assert!(rt.stats.commits > 0);
    let count = rt.stats.layout_nodes;
    println!("Rooms and room dialog: {count} mounted elements (ceiling {BUDGET})");
    assert!(
        (1..=BUDGET).contains(&count),
        "Rooms and room dialog mounted {count} elements (ceiling {BUDGET})"
    );
    // The post list goes on building posts near sight for some frames after
    // the opened post lands, so what it keeps once it settles counts too.
    settle(&mut rt, 30);
    rt.update(|_, _| {});
    rt.frame(0.);
    assert!(
        opened_post_in_sight(&rt),
        "the opened post left sight as the posts settled"
    );
    let settled = rt.stats.layout_nodes;
    println!("Rooms and room dialog, settled: {settled} mounted elements (ceiling {BUDGET})");
    assert!(
        (1..=BUDGET).contains(&settled),
        "Rooms and room dialog mounted {settled} elements once settled (ceiling {BUDGET})"
    );
}

/// Fails when part of the post viewport of the busy room in `pane` (a Room
/// pane or the room dialog) shows none of the list's rows, as it would where
/// the posts scrolled into sight were not built yet. `after` names what
/// moved the posts.
fn assert_posts_fill_their_viewport(rt: &Runtime<App>, pane: u64, after: &str) {
    let [_, top, _, height] = super::rect_of(rt, &format!("room-history-{pane}-test-room-00"))
        .expect("the busy room's posts are shown");
    let elements = rt.elements();
    let list = format!("room-posts-{pane}-test-room-00");
    let list = elements
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(list.as_str()))
        .expect("the busy room's post list is drawn");
    let inside = format!("{}/", list.path);
    let mut rows: Vec<[f32; 4]> = elements
        .iter()
        .filter(|e| {
            !e.exiting
                && e.path
                    .strip_prefix(&inside)
                    .is_some_and(|rest| !rest.contains('/'))
        })
        .map(|e| e.rect)
        .collect();
    rows.sort_by(|a, b| a[1].total_cmp(&b[1]));
    let foot = top + height;
    let mut edge = top;
    for [_, y, _, h] in rows {
        if y >= foot || y + h <= top {
            continue;
        }
        assert!(
            y <= edge + 1.,
            "after {after}: no post drawn at {edge}..{y}"
        );
        edge = edge.max(y + h);
    }
    assert!(
        edge >= foot - 1.,
        "after {after}: no post drawn at {edge}..{foot}, the viewport's foot"
    );
}

/// How far the busy room's posts in `pane` are scrolled, as Rune reports it
/// on their list.
fn posts_position(rt: &Runtime<App>, pane: u64) -> f32 {
    let list = format!("room-posts-{pane}-test-room-00");
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(list.as_str()))
        .expect("the busy room's post list is drawn")
        .scrolled[1]
}

/// The Rooms page's Room pane shows the busy room's newest post, post 200,
/// with posts filling its viewport, and still fills it after a fast scroll
/// back. A missing or empty Room pane fails here, whatever the rest of the
/// page mounts.
fn assert_rooms_page_shows_the_newest_post(rt: &mut Runtime<App>) {
    let pane = rt
        .state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find_map(|(id, component)| (component == Room).then_some(id))
        .expect("the Rooms page has a Room pane");
    let list = format!("room-posts-{pane}-test-room-00/");
    let in_sight: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.visible[3] > 1.
                && e.path
                    .split_once(&list)
                    .is_some_and(|(_, rest)| !rest.contains('/'))
        })
        .filter_map(|e| e.key)
        .collect();
    assert!(
        in_sight.iter().any(|key| key == "post-200"),
        "the Rooms page's Room pane does not show the newest post, post-200; in sight: {in_sight:?}"
    );
    assert_posts_fill_their_viewport(rt, pane, "opening the Rooms page");
    let [x, y, w, h] = super::rect_of(rt, &format!("room-history-{pane}-test-room-00"))
        .expect("the busy room's posts are shown");
    let before = posts_position(rt, pane);
    rt.wheel(x + w / 2., y + h / 2., 2.5 * h);
    rt.frame(0.);
    let after = posts_position(rt, pane);
    assert!(
        before - after > h,
        "the wheel moved the Rooms page's posts from {before} to {after}, viewport {h}"
    );
    assert_posts_fill_their_viewport(rt, pane, "a wheel up on the Rooms page");
}

#[test]
fn a_fast_scroll_or_a_jump_in_a_busy_room_dialog_draws_posts_in_its_frame() {
    let mut rt = busy_room_dialog();
    settle(&mut rt, 30);
    let pane = crate::dialog::room::PANE;
    let view = format!("room-history-{pane}-test-room-00");
    let [x, y, w, h] = super::rect_of(&rt, &view).expect("the room dialog shows its posts");
    assert_posts_fill_their_viewport(&rt, pane, "opening");
    // Each move goes well past the half viewport of posts built on each
    // side of sight, and is checked in the frame that makes it.
    for direction in [1., -1.] {
        let before = posts_position(&rt, pane);
        rt.wheel(x + w / 2., y + h / 2., -direction * 2.5 * h);
        rt.frame(0.);
        let after = posts_position(&rt, pane);
        assert!(
            direction * (after - before) > h,
            "the wheel moved the posts from {before} to {after}, viewport {h}"
        );
        assert_posts_fill_their_viewport(&rt, pane, &format!("a wheel {direction} from {before}"));
    }
    for seq in [30, 170] {
        let before = posts_position(&rt, pane);
        let key = format!("room-posts-{pane}-test-room-00/post-{seq}");
        rt.update(|_, tx| tx.scroll_key_to(key, 0.));
        rt.frame(0.);
        let after = posts_position(&rt, pane);
        assert!(
            (after - before).abs() > 2. * h,
            "the jump to post {seq} moved the posts from {before} to {after}, viewport {h}"
        );
        assert_posts_fill_their_viewport(&rt, pane, &format!("a jump to post {seq}"));
    }
}

fn describe_panes(
    page: &str,
    panes: &[(Component, usize)],
    floor: Option<&Floor>,
    failures: &mut Vec<String>,
) -> String {
    let mut report = Vec::new();
    for &(component, floors) in floor.map_or(&[][..], |floor| floor.panes) {
        let name = component.title();
        let mut counts = panes
            .iter()
            .filter_map(|&(kind, count)| (kind == component).then_some(count));
        for (rank, &floor) in floors.iter().enumerate() {
            let count = counts.next().unwrap_or(0);
            let label = if floors.len() == 1 {
                name.into()
            } else {
                format!("{name} #{}", rank + 1)
            };
            report.push(format!("{label} {count} ({floor})"));
            if count < floor {
                failures.push(format!(
                    "{page}, {label}: {count} inspector elements is below its floor of {floor}"
                ));
            }
        }
    }
    if report.is_empty() {
        report.extend(
            panes
                .iter()
                .take(5)
                .map(|(kind, count)| format!("{} {count}", kind.title())),
        );
    }
    report.join(", ")
}

fn pane_counts(rt: &Runtime<App>) -> Vec<(Component, usize)> {
    // The inspector gives element paths for each pane. Its projection can
    // omit nodes or add inline links and highlights that aren't layout nodes.
    let elements = rt.elements();
    let mut counts: Vec<_> = rt
        .state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .map(|(id, component)| {
            let key = pane_key(id);
            let pane = elements
                .iter()
                .find(|el| el.key.as_deref() == Some(key.as_str()));
            let count = pane.map_or(0, |pane| {
                elements
                    .iter()
                    .filter(|el| {
                        el.path == pane.path
                            || el
                                .path
                                .strip_prefix(&pane.path)
                                .is_some_and(|rest| rest.starts_with('/'))
                    })
                    .count()
            });
            (component, count)
        })
        .collect();
    counts.sort_by_key(|(kind, count)| (std::cmp::Reverse(*count), kind.title()));
    counts
}

/// A busy fleet in three workspaces and forty projects, the rail grouped by
/// project, stays within the budget: the rail builds only the rows near
/// sight, under their headings. So it does with one project of each
/// workspace applied, and with Filter and sort open over it, its tree
/// showing every project of those workspaces, and with the New menu open.
#[test]
fn a_busy_fleet_grouped_by_project_with_the_rails_panels_open_stays_within_the_budget() {
    use alfonso_core::model::Workspace;
    use alfonso_core::panes::rail::{Choice, Sort};

    use crate::rail::panel::{self, FILTER_BUTTON, NEW_BUTTON};

    let mut rt = busy_fleet::window("Focus");
    rt.update(|s, _| {
        for (n, agent) in s.model.agents.iter_mut().enumerate() {
            agent.workspace = Some(Workspace {
                id: format!("w{}", n % 3),
                name: format!("Workspace {}", n % 3),
            });
            agent.project_id = Some(format!("p{:02}", n % 40));
            agent.project = format!("Project {:02}", n % 40);
        }
        s.windows.first_mut().rail_list.sort = Sort::Project;
    });
    settle(&mut rt, 4);
    let mut over = Vec::new();
    let mut measure = |rt: &mut Runtime<App>, case: &str, rows: bool| {
        rt.update(|_, _| {});
        rt.frame(0.);
        let count = rt.stats.layout_nodes;
        let drawn = rt
            .elements()
            .iter()
            .filter(|e| {
                !e.exiting
                    && e.key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("rail-tick-"))
            })
            .count();
        println!("{case}: {count} mounted elements, {drawn} rows of the tree built");
        if count > BUDGET {
            over.push(format!("{case}: {count} mounted elements exceeds {BUDGET}"));
        }
        assert_eq!(drawn > 0, rows, "{case}: the tree's rows");
    };
    measure(&mut rt, "grouped by project", false);

    rt.update(|s, _| {
        s.windows.first_mut().rail_list.choices = ["p00", "p01", "p02"]
            .map(|id| Choice::Project(id.into()))
            .to_vec();
    });
    settle(&mut rt, 4);
    measure(&mut rt, "three projects applied", false);

    rt.update(|s, tx| panel::toggle_filter(s, FILTER_BUTTON, tx));
    settle(&mut rt, 4);
    assert!(
        rt.state.windows.first().rail_panel.filtering(),
        "Filter and sort opened"
    );
    measure(&mut rt, "Filter and sort open", true);

    rt.update(|s, tx| panel::toggle_new(s, NEW_BUTTON, tx));
    settle(&mut rt, 4);
    assert!(
        rt.state.windows.first().rail_panel.new_open(),
        "the New menu opened"
    );
    measure(&mut rt, "the New menu open", false);
    assert!(
        over.is_empty(),
        "Mounted element budget:\n{}",
        over.join("\n")
    );
}
