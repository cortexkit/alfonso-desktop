//! Hold the new report until after the date control and the retained results have drawn.

use std::time::{Duration, Instant};

use alfonso_core::analytics::{Tab, Waiting};
use rune::Runtime;

use crate::analytics_scenes::held;
use crate::screen_tests::{click, rect_of, settle};
use crate::state::App;
use crate::test_support::touches::scene;
use crate::views::Component;

type Geometry = Vec<(String, [f32; 4], Option<String>)>;

fn results(rt: &Runtime<App>, key: &str) -> (f32, Geometry) {
    let elements = rt.elements();
    let root = elements
        .iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some(key))
        .expect("the results region stays mounted");
    let descendants = format!("{}/", root.path);
    let children = elements
        .iter()
        .filter(|element| !element.exiting && element.path.starts_with(&descendants))
        .filter(|element| element.key.is_some() || element.text.is_some())
        .map(|element| (element.path.clone(), element.rect, element.text.clone()))
        .collect();
    (root.opacity, children)
}

#[test]
fn analytics_keeps_dates_in_place_until_replacement_reports_answer() {
    for tab in [Tab::Overview, Tab::Explore] {
        let mut rt = scene("analytics-explore-dec24", (1280., 860.), None);
        rt.update(move |s, _| held::picture(s, tab == Tab::Overview, 0));
        settle(&mut rt, 4);
        let pane = rt
            .state
            .shown_panes(rt.state.windows.first_id())
            .into_iter()
            .find_map(|(id, component)| (component == Component::Analytics).then_some(id))
            .expect("Analytics is shown");
        let key = format!("analytics-{pane}-results");
        let (opacity, before) = results(&rt, &key);
        assert_eq!(opacity, 1.);
        assert!(
            before.len() > 5,
            "{tab:?}: check real figures, not a placeholder"
        );
        let version = rt.state.data.analytics.display_version();

        let arrow = rect_of(&rt, &format!("analytics-{pane}-range-earlier"))
            .expect("the earlier date arrow");
        click(&mut rt, arrow);
        settle(&mut rt, 2);
        assert_eq!(rt.state.data.analytics.span, held::day(23));

        // Plan the reads but keep their replies out of the model until they
        // have been held long enough for the window to paint the fade.
        let clock = Instant::now();
        let mut reads = Vec::new();
        rt.update(|s, _| {
            let at = crate::panes::analytics::at(s);
            reads = s.data.analytics.begin_reads(at, "UTC", clock).reports;
            s.data.analytics.advance_display(at, clock);
        });
        assert!(!reads.is_empty());
        settle(&mut rt, 2);
        assert_eq!(results(&rt, &key), (1., before.clone()));

        let faded = clock + Duration::from_millis(150);
        rt.update(move |s, _| {
            let at = crate::panes::analytics::at(s);
            s.data.analytics.advance_display(at, faded);
        });
        settle(&mut rt, 2);
        assert_eq!(rt.state.data.analytics.waiting(), Waiting::Faded);
        assert_eq!(results(&rt, &key), (0.55, before.clone()));
        assert_eq!(rt.state.data.analytics.display_version(), version);

        rt.update(move |s, _| {
            let at = crate::panes::analytics::at(s);
            for ask in reads {
                s.data
                    .analytics
                    .reports
                    .apply(&ask, Ok(held::reply(&ask, true)));
            }
            s.data.analytics.advance_display(at, faded);
        });
        settle(&mut rt, 3);
        let (opacity, after) = results(&rt, &key);
        assert_eq!(opacity, 1.);
        assert!(!after.is_empty());
        assert_ne!(after, before, "{tab:?}: the replacement figures must draw");
        assert_eq!(
            rt.state.data.analytics.drawn_selection().span,
            held::day(23)
        );
        assert_eq!(rt.state.data.analytics.display_version(), version + 1);
        settle(&mut rt, 3);
        assert_eq!(results(&rt, &key), (1., after));
        assert_eq!(rt.state.data.analytics.display_version(), version + 1);
    }
}
