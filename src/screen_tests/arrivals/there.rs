//! What another computer's flows build again when they change.

use rune::Runtime;

use super::{parts, reads, trace};
use crate::panes::flows;
use crate::screen_tests::{settle, window_of};
use crate::state::App;

const REEF: &str = "scene-computer";

/// The parts of the window built again once Reef's flows changed.
fn built(rt: &mut Runtime<App>) -> Vec<String> {
    settle(rt, 3);
    trace();
    rt.update(|s, _| s.data.change_flows(Some(REEF), |_| {}));
    settle(rt, 2);
    let names = parts(rt);
    let mut built: Vec<String> = reads()
        .keys()
        .filter_map(|key| names.get(key).cloned())
        .collect();
    built.sort();
    built
}

#[test]
fn another_computers_news_builds_only_what_shows_its_flows() {
    let mut rt = window_of((1440., 900.));
    let scenes = crate::scene_table::picture_scenes().iter();
    let (_, show) = *scenes
        .clone()
        .find(|(name, _)| *name == "flows-there")
        .expect("the scene of two computers");
    rt.update(|s, _| show(s));

    rt.update(|s, _| flows::pick(s, None, "word-checks-watch".into()));
    let list = built(&mut rt);
    assert_eq!(list.len(), 1, "a flow of this computer is open: {list:?}");
    assert!(list[0].starts_with("Automations "), "{list:?}");

    rt.update(|s, _| flows::pick(s, Some(REEF), "disk-space-watch".into()));
    let both = built(&mut rt);
    assert_eq!(both.len(), 2, "its own flow is open: {both:?}");

    rt.update(|s, _| s.show_view_keyed("Fleet"));
    assert_eq!(built(&mut rt), Vec::<String>::new(), "nothing shows them");
}
