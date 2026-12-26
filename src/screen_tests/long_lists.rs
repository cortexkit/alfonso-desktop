//! Lists that grow without end build only the rows near sight. The heights
//! of the rows above, which were never built, are a guess, so scrolling up
//! must move what is in sight by just what the wheel does.

use alfonso_core::views::Component;
use rune::Runtime;

use super::{busy_fleet, rect_of, settle, window_of};
use crate::state::{App, FIRST};

const BUDGET: usize = 3_000;
const MANY: usize = 1_000;
const WHEEL: f32 = 60.;

/// The rows built in the list `list`, by the last part of their paths, from
/// the top down.
fn rows(rt: &Runtime<App>, list: &str) -> Vec<(String, [f32; 4])> {
    let elements = rt.elements();
    let holder = elements
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(list))
        .unwrap_or_else(|| panic!("{list} isn't drawn"));
    let inside = format!("{}/", holder.path);
    let mut rows: Vec<_> = elements
        .iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| {
            let name = e.path.strip_prefix(&inside)?;
            (!name.contains('/')).then(|| (name.to_owned(), e.rect))
        })
        .collect();
    rows.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
    rows
}

/// `list` stands in the scrolling `viewport` and holds a thousand rows or
/// more.
fn builds_what_is_near_and_keeps_its_place(rt: &mut Runtime<App>, viewport: &str, list: &str) {
    settle(rt, 4);
    rt.update(|_, _| {});
    rt.frame(0.);
    let mounted = rt.stats.layout_nodes;
    let built = rows(rt, list).len();
    println!("{list}: {mounted} mounted elements, {built} rows built (budget {BUDGET})");
    assert!(mounted <= BUDGET, "{list}: {mounted} mounted elements");
    assert!((5..=100).contains(&built), "{list}: {built} rows built");

    let [x, y, w, h] = rect_of(rt, viewport).expect("the list's viewport");
    let middle = (x + w / 2., y + h / 2.);
    // To the far end, past everything that was never built.
    for _ in 0..3 {
        rt.wheel(middle.0, middle.1, -1_000_000.);
        settle(rt, 3);
    }
    let foot = rows(rt, list).last().map(|(_, [_, y, _, h])| y + h);
    assert!(foot.unwrap() <= y + h + 1., "{list}: not at its end");
    let mut heights = std::collections::BTreeSet::new();
    for step in 0..120 {
        let before = rows(rt, list);
        rt.wheel(middle.0, middle.1, WHEEL);
        rt.frame(0.);
        let after = rows(rt, list);
        let in_sight = |rect: &[f32; 4]| rect[1] >= y && rect[1] + rect[3] <= y + h;
        let mut kept = 0;
        for (name, was) in before.iter().filter(|(_, rect)| in_sight(rect)) {
            let Some((_, now)) = after.iter().find(|(other, _)| other == name) else {
                continue;
            };
            let moved = now[1] - was[1];
            assert!(
                (moved - WHEEL).abs() <= 1.,
                "{list}, step {step}: {name} moved by {moved}"
            );
            heights.insert(was[3].round() as i32);
            kept += 1;
        }
        assert!(kept > 0, "{list}, step {step}: nothing in sight stayed");
        let top = after.first().map(|(_, rect)| rect[1]);
        assert!(top.unwrap() <= y, "{list}, step {step}: a gap at the top");
    }
    assert!(heights.len() > 1, "{list}: every row has one height");
}

#[test]
fn a_thousand_pieces_of_work_build_only_the_rows_near_sight() {
    let mut rt = window_of((520., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(|s, _| {
        let like = s.model.work[&agent][0].clone();
        let work = (0..MANY).map(|n| {
            let mut work = like.clone();
            work.id = format!("bg_{n}");
            work.title = format!("Prepare handout {n}");
            (work.model, work.parent) = (None, None);
            work.note = (n % 3 > 0).then(|| "Reading the notes. ".repeat(1 + 4 * (n % 3 - 1)));
            work
        });
        s.model.work.insert(agent.clone(), work.collect());
        s.show_pane_alone(agent, Component::Work);
    });
    builds_what_is_near_and_keeps_its_place(&mut rt, "work-list-2", "work-rows-2");
}

#[test]
fn a_thousand_artifacts_build_only_the_cards_near_sight() {
    let mut rt = busy_fleet::window("Artifacts");
    settle(&mut rt, 2);
    let panes = rt.state.view_of(FIRST).root.panes();
    let (pane, _) = panes
        .into_iter()
        .find(|(_, component)| *component == Component::Artifacts)
        .expect("the page has an Artifacts pane");
    let key = crate::panes::artifacts::place_key(&rt.state, FIRST);
    let count = rt.state.data.artifacts.by_agent[&key].rows.len();
    assert_eq!(count, MANY);
    let (viewport, list) = (
        format!("artifacts-{pane}-{key}"),
        format!("artifacts-{pane}-rows"),
    );
    builds_what_is_near_and_keeps_its_place(&mut rt, &viewport, &list);
}

#[test]
fn a_thousand_notices_build_only_the_rows_near_sight() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| crate::notices_panel::scenes::many(s, MANY));
    builds_what_is_near_and_keeps_its_place(&mut rt, "notices-list", "notices-rows");
}
