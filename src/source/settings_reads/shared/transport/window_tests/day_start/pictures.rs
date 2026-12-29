//! What Budgets shows of the midnight that starts the day, each state brought
//! there by the presses a person makes, whole at every size. A `--scene`
//! picture can't show them: its window only looks, and offers no review.
//! `SHARED_BUDGET_CAPTURE` naming a folder, each is drawn there.

use super::*;

const LONDON: &str = "Europe/London";

/// A window of `size` on the limits for all computers, or on this computer's.
fn at(size: (f32, f32), samples: Samples, zone: &str, everywhere: bool) -> Window {
    let mut w = Window::at_size(CheckOutcome::Approved, samples, size);
    counts_in(&mut w, zone);
    if everywhere {
        pick_shared(&mut w.rt);
    } else {
        let pane = pane(&w.rt);
        button(&mut w.rt, &format!("budget-scope-{pane}-false"));
    }
    w
}

fn shared_in(zone: &str) -> Samples {
    let mut samples = Samples::new();
    samples.plans_zone(MADRID);
    samples.shares_zone(zone);
    samples
}

fn own_in_london() -> Samples {
    let mut samples = shared_in(MADRID);
    samples.day(2, 12, None);
    samples.own_zone(LONDON);
    samples
}

/// Picks Madrid from the open list by typing.
fn pick_madrid(rt: &mut Runtime<App>) {
    control(rt, crate::ui::picker::PANEL);
    key(rt, Key::Text("madrid".into()), Mods::default());
    until(rt, "Madrid alone in the list", |rt| {
        !has_text(rt, "Asia/Tokyo")
    });
    key(rt, Key::Enter, Mods::default());
}

fn line(size: (f32, f32)) -> Window {
    let mut w = at(size, shared_in(MADRID), MADRID, true);
    text(&mut w.rt, "The day starts at midnight in Europe/Madrid.");
    w
}

fn list(size: (f32, f32)) -> Window {
    let mut w = line(size);
    press_return(&mut w.rt, "budget-day-start-");
    control(&mut w.rt, crate::ui::picker::PANEL);
    w
}

fn first(size: (f32, f32)) -> Window {
    let mut samples = Samples::new();
    samples.absent_day();
    samples.plans_zone(MADRID);
    let mut w = at(size, samples, MADRID, true);
    stage(&mut w.rt);
    review(&mut w.rt);
    ready(&mut w.rt, &w.service);
    text(&mut w.rt, LINE);
    w
}

fn zone_review(size: (f32, f32)) -> Window {
    let mut w = at(size, shared_in(LONDON), LONDON, true);
    press_return(&mut w.rt, "budget-day-start-");
    pick_madrid(&mut w.rt);
    until(&mut w.rt, "the zone's review", |rt| {
        frame(&rt.state, Frame::Approvable)
    });
    w
}

fn elsewhere(size: (f32, f32)) -> Window {
    let mut samples = Samples::new();
    samples.plans_zone(MADRID);
    let mut w = at(size, samples, MADRID, true);
    others_differ(&mut w);
    text(&mut w.rt, OFFICE_APART);
    show_end(&mut w.rt, STUDIO_APART);
    w
}

/// The list as Use one midnight… opens it while no zone is shared.
fn list_from_elsewhere(size: (f32, f32)) -> Window {
    let mut w = elsewhere(size);
    let ways = ways_out(&w.rt);
    press_return(&mut w.rt, &ways[0]);
    control(&mut w.rt, crate::ui::picker::PANEL);
    text(&mut w.rt, "This computer");
    w
}

fn elsewhere_own(size: (f32, f32)) -> Window {
    let mut samples = shared_in(MADRID);
    samples.took_zone(json!([
        {"machine_id":STUDIO, "state":"applied_overridden", "result_at_ms":REGISTERED, "revision":1},
        {"machine_id":OFFICE, "state":"pending"},
    ]));
    let mut w = at(size, samples, MADRID, true);
    others_differ(&mut w);
    show_end(&mut w.rt, STUDIO_OWN);
    w
}

/// Brings `words`, which stand far down the page, into sight.
fn show_end(rt: &mut Runtime<App>, words: &str) {
    text(rt, words);
    let shown = element(rt, |e| e.text.as_deref() == Some(words)).unwrap();
    let key = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key.filter(|_| shown.path.starts_with(&e.path)))
        .next_back()
        .unwrap();
    rt.update(|_, tx| tx.scroll_into_view(key));
}

fn here(size: (f32, f32)) -> Window {
    let mut w = at(size, own_in_london(), LONDON, false);
    text(&mut w.rt, day_start::USE_SHARED);
    w
}

fn restore(size: (f32, f32)) -> Window {
    let mut w = here(size);
    let pane = pane(&w.rt);
    press_return(&mut w.rt, &format!("budget-restore-{pane}-day-start"));
    let (plan, _) = zone_plan(&w.rt);
    answer_zone_plan(&mut w.rt, &plan);
    w
}

type Picture = (&'static str, fn((f32, f32)) -> Window);

const PICTURES: [Picture; 9] = [
    ("1-line", line),
    ("2-picker", list),
    ("3-first-limit-review", first),
    ("4-zone-review", zone_review),
    ("5-another-hour", elsewhere),
    ("5-another-hour-picker", list_from_elsewhere),
    ("6-another-hour-own-zone", elsewhere_own),
    ("7-this-computer-own-zone", here),
    ("8-this-computer-review", restore),
];

#[test]
fn each_state_of_the_midnight_is_drawn_whole() {
    let out = std::env::var_os("SHARED_BUDGET_CAPTURE").map(std::path::PathBuf::from);
    for size in [(980., 640.), (1440., 900.)] {
        for (name, build) in PICTURES {
            let mut w = build(size);
            crate::screen_tests::settle(&mut w.rt, 6);
            let cut: Vec<_> =
                w.rt.elements()
                    .into_iter()
                    .filter(|e| !e.exiting && e.text_cut)
                    .filter_map(|e| e.text)
                    .filter(|words| words.contains("midnight") || words.contains("hour"))
                    .collect();
            assert!(cut.is_empty(), "{name} at {size:?} cuts {cut:?}");
            if let Some(out) = &out {
                std::fs::create_dir_all(out).unwrap();
                scenes::capture(&mut w.rt, size, out, &format!("{name}-{}", size.0));
            }
        }
    }
}
