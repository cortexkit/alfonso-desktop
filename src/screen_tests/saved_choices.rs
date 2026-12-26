//! A place's choices reach their file when they change, and the next launch
//! opens with them.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use alfonso_core::views::Component;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

use super::settle;
use crate::holder::pane_key;
use crate::state::{self, App, Options};

/// A configuration folder of the test's own, removed when the test ends.
struct Config {
    dir: PathBuf,
}

impl Config {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "alfonso-choices-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self { dir }
    }

    /// A launch with this folder, as a person's window: not scripted, so it
    /// saves what it would save.
    fn launch(&self) -> Runtime<App> {
        let options = || Options {
            sample: true,
            ..Options::default()
        };
        let _ = state::OPTIONS.set(options());
        let config = self.dir.clone();
        let mut rt = crate::app()
            .init(move || App::with_config(options(), Some(&config), false))
            .headless_runtime((1728., 1080.), Env::new(false, 1.));
        rt.frame(0.);
        rt
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

/// Opens the place's page, gives its pane the keyboard and types `letters`.
fn type_in_place(rt: &mut Runtime<App>, view: &'static str, place: Component, letters: &str) {
    rt.update(move |s, _| s.show_view_keyed(view));
    settle(rt, 2);
    let (pane, _) = rt
        .state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == place)
        .expect("the place's pane");
    rt.update(move |_, tx| tx.focus(pane_key(pane), false));
    settle(rt, 2);
    for letter in letters.chars() {
        rt.key(KeyEvent {
            key: Key::Text(letter.to_string()),
            mods: Mods::default(),
        });
        rt.frame(0.);
    }
    settle(rt, 2);
}

#[test]
fn the_asks_place_keeps_its_layout_and_order_across_launches() {
    use alfonso_core::panes::needs::{LAYOUT_KEY, NeedsSettings, ORDER_KEY};
    let config = Config::new();
    let mut first = config.launch();
    let default = first.state.panes.needs.settings();
    assert_eq!(default, NeedsSettings::default());
    type_in_place(
        &mut first,
        "Needs you",
        Component::Needs,
        &format!("{LAYOUT_KEY}{ORDER_KEY}"),
    );
    let chosen = first.state.panes.needs.settings();
    assert_ne!(chosen.layout, default.layout);
    assert_ne!(chosen.order, default.order);
    drop(first);

    let second = config.launch();
    assert_eq!(
        second.state.panes.needs.settings(),
        chosen,
        "the next launch lost the Asks place's choices"
    );
}

#[test]
fn analytics_keeps_every_choice_across_launches_not_only_its_span() {
    use alfonso_core::analytics::scores::Difficulty;
    use alfonso_core::wire::analytics::computers::Computers;

    let config = Config::new();
    let mut first = config.launch();
    let default = first.state.data.analytics.choices();
    // The figure, the comparison and the split, none of which is the span.
    type_in_place(&mut first, "Analytics", Component::Analytics, "mcs");
    let difficulty = Difficulty::new(40, 80).unwrap();
    first.update(|s, _| {
        s.data.analytics.set_score_difficulty(difficulty);
        s.data.analytics.set_computers(Computers::This);
    });
    settle(&mut first, 2);
    let chosen = first.state.data.analytics.choices();
    assert_ne!(chosen.metric, default.metric);
    assert_ne!(chosen.compare, default.compare);
    assert_ne!(chosen.split, default.split);
    assert_eq!(chosen.span, default.span);
    assert_eq!(chosen.score_difficulty, difficulty);
    assert_eq!(default.computers, Computers::All);
    assert_eq!(chosen.computers, Computers::This);
    drop(first);

    let second = config.launch();
    assert_eq!(
        second.state.data.analytics.choices(),
        chosen,
        "the next launch lost Analytics' choices"
    );
}
