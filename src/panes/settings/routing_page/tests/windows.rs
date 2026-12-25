//! Two real windows on the page at once, each drawing itself. They share one
//! draft and one save. The tab, the open task, the job tried and how far the
//! page is scrolled are each window's own.

use alfonso_core::panes::settings::routing_page::save::ApplyAnswer;

use super::super::super::{open, scroll};
use super::bar::{apply, reply};
use super::*;
use crate::screen_tests::window_draws::two_windows;
use crate::source::routing_page::Answer;

/// Two windows on the page's Tasks tab, with the page and the module's own
/// settings read. The second is known by its key.
fn both() -> (Runtime<App>, String) {
    let (mut rt, b) = two_windows();
    rt.update(|s, tx| {
        serve(s);
        open(s, routing_module(), tx);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    answer(&mut rt, &sample(PAGE));
    rt.update(|s, _| settings_read(s));
    in_b(&mut rt, &b, |window| {
        window.update(|s, tx| {
            open(s, routing_module(), tx);
            let which = tx.window_key();
            *s.windows.get_mut(which).gate = Gate::settled(crate::gate::now(s));
        });
    });
    refresh(&mut rt);
    draw(&mut rt, &b);
    (rt, b)
}

/// Does `act` with the second window, and draws both after it.
fn in_b<R>(rt: &mut Runtime<App>, b: &str, act: impl FnOnce(&mut Runtime<App>) -> R) -> R {
    let done = rt.with_window(b, act).expect("the second window is open");
    draw(rt, b);
    done
}

fn draw(rt: &mut Runtime<App>, b: &str) {
    rt.with_window(b, |window| settle(window, 3));
    settle(rt, 3);
    rt.with_window(b, |window| settle(window, 3));
}

/// The key of the page's part `name` in the second window.
fn part_in(rt: &Runtime<App>, b: &str, name: &str) -> String {
    part_key(pane(rt, Some(b)), name)
}

/// The person presses `name` in the second window.
fn press_in_b(rt: &mut Runtime<App>, b: &str, name: &str) {
    let key = part_in(rt, b, name);
    let view = scroll(pane(rt, Some(b)), "page");
    in_b(rt, b, move |window| {
        let to = key.clone();
        window.update(move |_, tx| tx.scroll_into_view_in(view, to));
        settle(window, 3);
        click_on(window, &key);
    });
}

/// The person presses `name` in the first window.
fn press_in_a(rt: &mut Runtime<App>, b: &str, name: &str) {
    let key = part(rt, name);
    let (view, to) = (scroll(pane(rt, FIRST), "page"), key.clone());
    rt.update(move |_, tx| tx.scroll_into_view_in(view, to));
    settle(rt, 3);
    click_on(rt, &key);
    draw(rt, b);
}

fn shown_in(rt: &Runtime<App>, b: &str) -> [(Option<Tab>, Option<String>); 2] {
    [FIRST, Some(b)].map(|which| {
        let place = &views(&rt.state, which).routing;
        (shown(&rt.state, which), place.task.clone())
    })
}

/// How far down each window's page is scrolled.
fn scrolled(rt: &mut Runtime<App>, b: &str) -> [f64; 2] {
    let place = |rt: &Runtime<App>, which: Option<&str>| {
        let view = scroll(settings_pane(&rt.state, which).unwrap(), "page");
        rt.scroll_offset_f64(&view).map_or(0., |(_, down)| down)
    };
    let in_b = rt.with_window(b, |window| place(window, Some(b))).unwrap();
    [place(rt, FIRST), in_b]
}

/// Whether each window says `words`.
fn both_say(rt: &mut Runtime<App>, b: &str, words: &str) -> [bool; 2] {
    let in_b = rt.with_window(b, |window| says(window, words)).unwrap();
    [says(rt, words), in_b]
}

#[test]
fn each_window_has_its_own_tab_task_job_and_scroll_place() {
    let (mut rt, b) = both();
    let tab = |tab: Tab| format!("tab-{}", tab.title());

    // The task each has open.
    press_in_b(&mut rt, &b, &tasks::task_part(SUMMARY));
    press_in_a(&mut rt, &b, &tasks::task_part(DELEGATED));
    let open = |id: &str| (Some(Tab::Tasks), Some(id.to_owned()));
    assert_eq!(shown_in(&rt, &b), [open(DELEGATED), open(SUMMARY)]);
    assert_eq!(both_say(&mut rt, &b, words::WHO_GETS_WHICH), [true, false]);
    assert_eq!(both_say(&mut rt, &b, words::YOUR_ORDER), [false, true]);

    // The job each tries.
    press_in_a(&mut rt, &b, &tab(Tab::Simulation));
    assert_eq!(
        shown_in(&rt, &b),
        [(Some(Tab::Simulation), None), open(SUMMARY)]
    );
    press_in_b(&mut rt, &b, &tab(Tab::Simulation));
    press_in_a(&mut rt, &b, "simulation-example-2");
    press_in_b(&mut rt, &b, "simulation-example-3");
    assert_eq!(both_say(&mut rt, &b, "90"), [true, false], "a hard bug");
    assert_eq!(both_say(&mut rt, &b, "45"), [false, true], "an email");

    // How far each is scrolled.
    press_in_a(&mut rt, &b, &tab(Tab::Tasks));
    press_in_b(&mut rt, &b, &tab(Tab::Tasks));
    let end = scroll(pane(&rt, FIRST), "page");
    rt.update(move |_, tx| tx.scroll_to_bottom_instant(&end));
    draw(&mut rt, &b);
    let [in_a, in_b] = scrolled(&mut rt, &b);
    assert!(in_a > 100., "the first went to its end: {in_a}");
    assert_eq!(in_b, 0., "the second stays at its top");

    refresh(&mut rt);
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
    assert!(!holds(&rt), "none of it is a change");
}

/// One save runs for both. The window that didn't press takes nothing
/// meanwhile, and shows the saved settings with the other.
#[test]
fn one_window_saves_and_the_other_follows() {
    let (mut rt, b) = both();
    press_in_b(&mut rt, &b, &format!("tab-{}", Tab::Plans.title()));
    refresh(&mut rt);
    press_never(&mut rt, FIRST);
    answer(&mut rt, &sample(PAGE_CHANGE));
    draw(&mut rt, &b);
    let bar = "1 rule for models changes.";
    assert_eq!(both_say(&mut rt, &b, bar), [true, true]);

    let id = apply(&mut rt);
    draw(&mut rt, &b);
    let waiting = alfonso_core::panes::settings::safety::waiting();
    assert_eq!(both_say(&mut rt, &b, waiting), [true, true]);
    let taken = in_b(&mut rt, &b, |window| {
        let mut taken = true;
        window.update(|s, tx| {
            taken = presses::press(s, tx.window_key(), &wire::best_effort(), By::Press);
            presses::discard(s, tx.window_key());
        });
        taken
    });
    assert!(!taken && holds(&rt), "nothing changes while a save runs");

    reply(&mut rt, Answer::Applied(id, ApplyAnswer::Applied));
    let mut saved = wire::with(PAGE, "/base", wire::newer_base());
    saved["quality_scale"]["top_score"]["value"] = json!(2189);
    saved["plans"][0]["keep_free_percent"]["value"] = json!(15);
    answer(&mut rt, &saved);
    draw(&mut rt, &b);
    assert_eq!(both_say(&mut rt, &b, words::SAVED), [true, true]);
    assert!(!holds(&rt));
    let kept = rt.with_window(&b, |window| says(window, &words::kept(15.)));
    assert_eq!(kept, Some(true), "the second shows what was saved");
    assert!(says(&rt, words::SCALE_STAYS), "and so does the first");

    // A press in the second takes the words away in both.
    press_in_b(&mut rt, &b, &format!("tab-{}", Tab::Tasks.title()));
    assert_eq!(both_say(&mut rt, &b, words::SAVED), [false, false]);
    let in_b = rt.with_window(&b, |window| says(window, words::SCALE_STAYS));
    assert_eq!(in_b, Some(true));
}

#[test]
fn discard_in_one_window_empties_the_draft_in_both() {
    let (mut rt, b) = both();
    press_never(&mut rt, FIRST);
    answer(&mut rt, &sample(PAGE_CHANGE));
    draw(&mut rt, &b);
    assert_eq!(both_say(&mut rt, &b, words::NOT_SAVED_YET), [true, true]);
    let discard = part_in(&rt, &b, super::super::bar::DISCARD);
    in_b(&mut rt, &b, move |window| click_on(window, &discard));
    assert!(!holds(&rt));
    assert_eq!(both_say(&mut rt, &b, words::NOT_SAVED_YET), [false, false]);
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
}
