//! Pictures of the page for review, at 1280×800 and 980×640 and at 980×640
//! enlarged by half, which leaves the page the room that text half again as
//! large would. An ignored test draws them into the folder
//! `ALFONSO_ROUTING_PAGE_PICTURES` names. `ALFONSO_ROUTING_PAGE_ONLY`, when
//! set, holds the beginnings of the names to draw, with commas between them.
//!
//! The tabs and the tasks' pages are the page's own scenes. The states of
//! the bar are reached the way the person reaches them, with the test
//! standing in for the connection.

use std::path::PathBuf;

use alfonso_core::panes::settings::routing_page::save::{ApplyAnswer, PlanAnswer, Request, StepId};
use alfonso_core::wire::Link;
use rune::render::write_png;
use subc_client_rs::ConnectionState;

use super::super::super::scroll;
use super::bar::{apply, apply_plan, press_best_effort, press_save, reply, saving};
use super::*;
use crate::screen_tests::gpu::Pictures;
use crate::source::connection::connection_changed;
use crate::source::routing_page::Answer;

/// A picture's size in points, how many pixels a point takes, and what the
/// picture's name says of the size.
type Size = ((f32, f32), f32, &'static str);

pub(in super::super) const WIDE: Size = ((1280., 800.), 2., "1280x800");
pub(in super::super) const SMALL: Size = ((980., 640.), 2., "980x640");
/// The room that 980×640 has once everything on it is half again as large.
pub(in super::super) const ENLARGED: Size = ((980. / 1.5, 640. / 1.5), 3., "enlarged");

/// The folder the pictures go into, and which ones are wanted.
pub(in super::super) struct Album {
    folder: PathBuf,
    only: Option<String>,
}

impl Album {
    pub(in super::super) fn open() -> Self {
        let folder = std::env::var_os("ALFONSO_ROUTING_PAGE_PICTURES");
        let folder = PathBuf::from(folder.expect("ALFONSO_ROUTING_PAGE_PICTURES names a folder"));
        std::fs::create_dir_all(&folder).expect("the pictures' folder");
        Self {
            folder,
            only: std::env::var("ALFONSO_ROUTING_PAGE_ONLY").ok(),
        }
    }

    pub(in super::super) fn wants(&self, name: &str) -> bool {
        let only = self.only.as_deref();
        only.is_none_or(|only| only.split(',').any(|start| name.starts_with(start)))
    }

    /// Draws the window as it stands. A window's letters go to the first
    /// picture's device only, so each picture takes a window of its own.
    pub(in super::super) fn draw(&self, mut rt: Runtime<App>, name: &str, scale: f32) {
        let rt = &mut rt;
        let (width, height) = rt.viewport();
        let pixels = |points: f32| (points * scale).round() as u32;
        let (width, height) = (pixels(width), pixels(height));
        // Long enough for a tooltip to open and a fill to take its colour.
        settle(rt, 90);
        let picture = Pictures::sized(width, height).capture(rt);
        let file = self.folder.join(format!("{name}.png"));
        write_png(&file, width, height, &picture).expect("a picture");
    }
}

/// A window of `size` with the page's scene `name`.
pub(super) fn scene(name: &str, size: (f32, f32)) -> Runtime<App> {
    let name = format!("settings-routing-{name}");
    let mut rt = window_of(size);
    let (_, show) = scenes::SCENES
        .iter()
        .find(|(each, _)| *each == name)
        .unwrap_or_else(|| panic!("there is no scene {name}"));
    rt.update(|s, _| show(s));
    settle(&mut rt, 5);
    rt
}

/// How high a window as wide as `rt`'s has to be to show the whole page.
fn whole(mut rt: Runtime<App>) -> f32 {
    // A second time, because a table takes more room in a higher window.
    for _ in 0..2 {
        let view = scroll(pane(&rt, FIRST), "page");
        let elements = rt.elements();
        let at = elements
            .iter()
            .position(|e| !e.exiting && e.key.as_deref() == Some(&view))
            .expect("the page scrolls");
        let inside = elements.iter().filter(|e| e.parent == Some(at));
        let content = inside.map(|e| e.rect[3]).fold(0., f32::max);
        let hidden = content - elements[at].rect[3];
        let (width, height) = rt.viewport();
        rt.set_viewport((width, (height + hidden).clamp(height, 2600.)), 1.);
        settle(&mut rt, 5);
    }
    rt.viewport().1
}

type Act = fn(&mut Runtime<App>);

/// A scene, and what is pressed on it before the picture.
const PRESSED: [(&str, &str, Act); 6] = [
    ("task-rule", "task", |rt| {
        bring(rt, "rule-openai/gpt-6.2-sol")
    }),
    ("task-fold", "task", |rt| bring(rt, "fold")),
    ("order-level", "order", |rt| bring(rt, "order-1-level")),
    ("order-add", "order", |rt| bring(rt, "order-add")),
    ("reviewers-number", "reviewers", |rt| {
        bring(rt, "reviewers-0")
    }),
    ("simulation-tasks", "simulation", |rt| {
        bring(rt, "simulation-task")
    }),
];

/// Scrolls the page's part `name` into sight and presses it.
fn bring(rt: &mut Runtime<App>, name: &str) {
    let key = part(rt, name);
    let (view, to) = (scroll(pane(rt, FIRST), "page"), key.clone());
    rt.update(move |_, tx| tx.scroll_into_view_in(view, to));
    settle(rt, 3);
    click_on(rt, &key);
}

/* ------------------------------------------------------- the bar's states */

/// The sample's draft after its reply was changed.
fn drafted_with(change: impl FnOnce(&mut Value)) -> Runtime<App> {
    let mut rt = read();
    press_never(&mut rt, FIRST);
    let mut page = sample(PAGE_CHANGE);
    change(&mut page);
    answer(&mut rt, &page);
    rt
}

/// The same draft, which changes six tasks.
fn six_tasks() -> Runtime<App> {
    drafted_with(|page| {
        let one = page["changes"]["tasks"][0].clone();
        let ids = page["tasks"].as_array().unwrap().iter();
        let tasks = ids.map(|task| {
            let mut one = one.clone();
            one["id"] = task["id"].clone();
            one
        });
        page["changes"]["tasks"] = tasks.collect();
    })
}

/// The next call of a save is its plan.
#[track_caller]
fn planning(rt: &mut Runtime<App>) -> StepId {
    press_save(rt);
    match saving(rt) {
        Request::Plan { id, .. } => id,
        other => panic!("the plan comes first, not {other:?}"),
    }
}

/// A save whose plan was answered with `plan`.
fn planned(plan: PlanAnswer) -> Runtime<App> {
    let mut rt = drafted();
    let id = planning(&mut rt);
    reply(&mut rt, Answer::Planned(id, plan));
    rt
}

/// A save whose check read is answered with `page`.
fn checked(page: Result<Value, Failure>) -> Runtime<App> {
    let mut rt = planned(PlanAnswer::Plan(Box::new(wire::saves::plan())));
    let Request::Check { id, .. } = saving(&mut rt) else {
        panic!("the check read follows the plan");
    };
    let page = page.map(|page| wire::decoded(&page));
    reply(&mut rt, Answer::Checked(id, page));
    rt
}

/// A save whose apply was answered with `answer`.
fn applied(answer: ApplyAnswer, restart: bool) -> Runtime<App> {
    let mut rt = drafted();
    let id = apply_plan(&mut rt, restart);
    reply(&mut rt, Answer::Applied(id, answer));
    rt
}

/// This computer's connection goes.
fn disconnect(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        connection_changed(&mut s.data, ConnectionState::Dropped);
        *s.data.link = Link::Unavailable("CortexKit is not running.".into());
    });
    settle(rt, 3);
}

/// It comes back, as the next one.
fn reconnect(rt: &mut Runtime<App>) {
    rt.update(|s, _| wire::connect(s, 2));
    settle(rt, 3);
}

/// A state's name, and a window that was brought to it.
type State = (&'static str, fn() -> Runtime<App>);

/// Every state of the bar, and what the tabs say before the page was read
/// or while Advanced has changes of its own.
pub(super) const BARS: [State; 31] = [
    ("reading", unread),
    ("read-failed", || {
        let mut rt = unread();
        fail(&mut rt, Failure::Unreachable);
        rt
    }),
    ("pending", || {
        let mut rt = read();
        press_never(&mut rt, FIRST);
        rt
    }),
    ("not-saved-yet", drafted),
    ("more-than-four-tasks", six_tasks),
    ("all-tasks", || {
        let mut rt = six_tasks();
        let all = part(&rt, super::super::bar::SHOW_ALL);
        click_on(&mut rt, &all);
        rt
    }),
    ("not-counted", || {
        drafted_with(|page| {
            page["changes"]["tasks"] = json!([]);
            for task in page["tasks"].as_array_mut().unwrap() {
                task["jobs"] = Value::Null;
            }
        })
    }),
    ("no-other-model", || {
        drafted_with(|page| {
            page["changes"]["tasks"] = json!([]);
            page["changes"]["rules"] = json!([]);
            page["changes"]["warnings"] = json!([]);
            for task in page["tasks"].as_array_mut().unwrap() {
                if task["jobs"]["total"] == 0 {
                    task["jobs"]["total"] = json!(12);
                }
            }
        })
    }),
    ("no-recent-job", || {
        drafted_with(|page| {
            page["changes"]["tasks"] = json!([]);
            page["changes"]["warnings"] = json!([]);
        })
    }),
    ("effect-unknown", || {
        drafted_with(|page| {
            page["changes"]["complete"] = json!(false);
            page["changes"]["unknown"] = json!(["job_counts_unavailable", "price_unknown"]);
        })
    }),
    ("only-in-advanced", || {
        drafted_with(|page| page["changes"]["other"] = json!([{"path": "/runners"}]))
    }),
    ("cant-check-yet", || {
        let mut rt = drafted();
        rt.update(|s, _| s.data.settings.schemas.clear());
        settle(&mut rt, 3);
        rt
    }),
    ("press-dropped", || {
        let mut rt = read();
        press_never(&mut rt, FIRST);
        fail(&mut rt, wire::changed_settings());
        rt
    }),
    ("press-lost-with-the-connection", || {
        let mut rt = read();
        press_never(&mut rt, FIRST);
        assert_eq!(asked(&mut rt).len(), 1);
        disconnect(&mut rt);
        reconnect(&mut rt);
        answer(&mut rt, &sample(PAGE));
        rt
    }),
    ("stale", || {
        let mut rt = drafted();
        press_best_effort(&mut rt);
        fail(&mut rt, wire::changed_settings());
        rt
    }),
    ("change-failed", || {
        let mut rt = drafted();
        press_best_effort(&mut rt);
        fail(&mut rt, Failure::Unreachable);
        rt
    }),
    ("cant-take-changes", || {
        let mut rt = drafted();
        routing_serves(&mut rt, false);
        rt
    }),
    ("saving", || {
        let mut rt = drafted();
        planning(&mut rt);
        rt
    }),
    ("waiting-for-the-check", || {
        let mut rt = drafted();
        apply(&mut rt);
        rt
    }),
    ("saved", || {
        let mut rt = applied(ApplyAnswer::Applied, false);
        answer(&mut rt, &wire::with(PAGE, "/base", wire::newer_base()));
        rt
    }),
    ("saved-after-a-restart", || {
        let mut rt = applied(ApplyAnswer::Applied, true);
        answer(&mut rt, &wire::with(PAGE, "/base", wire::newer_base()));
        rt
    }),
    ("saved-and-read-failed", || {
        let mut rt = applied(ApplyAnswer::Applied, false);
        fail(&mut rt, Failure::Unreachable);
        rt
    }),
    ("declined", || applied(ApplyAnswer::Declined, false)),
    ("other-effect", || {
        let mut other = sample(PAGE_CHANGE);
        other["changes"]["warnings"] = json!([]);
        checked(Ok(other))
    }),
    ("unchecked", || checked(Err(Failure::Unreachable))),
    ("refused", || {
        let mut plan = wire::saves::plan();
        for message in ["The file is locked", "The value is out of range"] {
            plan.refusals.push(alfonso_core::wire::settings::Refusal {
                module_id: module().into(),
                path: "/quality_at_100".into(),
                code: "refused".into(),
                message: message.into(),
            });
        }
        planned(PlanAnswer::Plan(Box::new(plan)))
    }),
    ("plan-differs", || {
        let mut plan = wire::saves::plan();
        plan.fields.pop();
        planned(PlanAnswer::Plan(Box::new(plan)))
    }),
    ("no-answer", || planned(PlanAnswer::Lost)),
    ("connection-changed", || {
        let mut rt = drafted();
        planning(&mut rt);
        disconnect(&mut rt);
        reconnect(&mut rt);
        answer(&mut rt, &sample(PAGE_CHANGE));
        rt
    }),
    ("cant-tell", || {
        let mut rt = drafted();
        apply(&mut rt);
        disconnect(&mut rt);
        rt
    }),
    ("finish-in-advanced", || {
        let mut rt = read();
        show_tab(&mut rt, Tab::Advanced);
        assert!(stage(&mut rt, FIRST, STRATEGY, json!("sticky")));
        show_tab(&mut rt, Tab::Tasks);
        rt
    }),
];

/// The Advanced tab while the other tabs' draft holds a change.
fn locked_advanced() -> Runtime<App> {
    let mut rt = drafted();
    let tab = tabs::tab_key(pane(&rt, FIRST), Tab::Advanced);
    click_on(&mut rt, &tab);
    rt
}

#[test]
#[ignore = "draws the page's pictures into the folder ALFONSO_ROUTING_PAGE_PICTURES names"]
fn routing_page_pictures() {
    let album = Album::open();
    for (scene_name, _) in scenes::SCENES {
        let name = scene_name.trim_start_matches("settings-routing-");
        if !album.wants(name) {
            continue;
        }
        for (size, scale, said) in [WIDE, SMALL, ENLARGED] {
            let at = |size: (f32, f32)| {
                let mut rt = scene(name, size);
                rt.set_viewport(size, scale);
                settle(&mut rt, 3);
                rt
            };
            album.draw(at(size), &format!("{name}-{said}"), scale);
            let all = (size.0, whole(at(size)));
            album.draw(at(all), &format!("{name}-{said}-whole"), scale);
        }
    }
    for (name, from, press) in PRESSED {
        if !album.wants(name) {
            continue;
        }
        for (size, scale, said) in [WIDE, SMALL] {
            let mut rt = scene(from, size);
            rt.set_viewport(size, scale);
            settle(&mut rt, 3);
            press(&mut rt);
            album.draw(rt, &format!("{name}-{said}"), scale);
        }
    }
    let bars = BARS
        .into_iter()
        .chain([("finish-first", locked_advanced as _)]);
    for (name, reach) in bars {
        let name = format!("bar-{name}");
        if !album.wants(&name) {
            continue;
        }
        for (size, scale, said) in [WIDE, SMALL, ENLARGED] {
            let mut rt = reach();
            rt.update(|s, _| {
                // The test's list of modules gives no name to draw.
                let rows = s.data.settings.modules.iter_mut().flatten();
                for row in rows.flat_map(|rows| &mut rows.modules) {
                    row.display_name = Some(words::TITLE.into());
                }
            });
            rt.set_viewport(size, scale);
            settle(&mut rt, 3);
            album.draw(rt, &format!("{name}-{said}"), scale);
        }
    }
}
