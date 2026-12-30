use super::*;

use crate::screen_tests::{rect_of, settle, window_of};
use crate::source::catalog_reads::CheckState;

#[test]
fn settings_updates_open_without_predicting_a_result_or_moving_the_checked_line() {
    let start = Instant::now();
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| {
        crate::panes::settings::sample::setup(s, super::super::Page::Updates);
        let _ = crate::panes::settings::scenes::updates::install(
            s,
            crate::panes::settings::scenes::updates::unavailable(None),
        );
        s.data.updates.as_mut().unwrap().opening = Some(Opening::default());
        s.settings_reads.now = Some(start);
    });
    let pane = rt
        .state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .find_map(|(id, part)| (part == crate::views::Component::Settings).then_some(id))
        .unwrap();
    let checked_key = format!("settings-updates-last-checked-{pane}");
    rt.frame(0.);
    let checked_rect = rect_of(&rt, &checked_key).expect("space for the last check from frame one");
    let title = heading_key(pane, Part::Computer);
    assert!(rect_of(&rt, &title).is_none());

    let asserts_no_result = |rt: &rune::Runtime<App>| {
        for line in [
            rules::UP_TO_DATE,
            rules::UNAVAILABLE,
            alfonso_core::panes::catalog::update::automatic::UNAVAILABLE,
        ] {
            assert!(
                !rt.elements()
                    .iter()
                    .any(|e| e.text.as_deref() == Some(line)),
                "{line}"
            );
        }
    };
    asserts_no_result(&rt);
    rt.update(|s, _| {
        s.settings_reads.now = Some(start + Duration::from_millis(400));
    });
    rt.frame(0.);
    let computer_rect = rect_of(&rt, &title).expect("the waiting section is shown");
    let catalog_title = heading_key(pane, Part::Catalog);
    let catalog_rect = rect_of(&rt, &catalog_title).unwrap();
    asserts_no_result(&rt);

    // The catalog answers first, but the computer's hanging read could
    // still put a taller section before it.
    rt.update(|s, _| {
        s.data.cloud_catalog.installed_check.state = CheckState::Checked;
        s.data.updates.as_mut().unwrap().facts.catalog = Section::Known(Vec::new());
        s.settings_reads.now = Some(start + Duration::from_millis(500));
    });
    rt.frame(0.);
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(rules::UP_TO_DATE))
    );

    rt.update(|s, _| {
        let checked_at = s.app_clock_ms();
        let source = s.data.updates.as_mut().unwrap();
        source.facts.computer = Section::Known(Default::default());
        source.facts.checked_at = Some(checked_at);
        source.software_answered();
        s.settings_reads.now = Some(start + Duration::from_millis(700));
    });
    settle(&mut rt, 3);
    assert_eq!(rect_of(&rt, &checked_key), Some(checked_rect));
    assert_eq!(rect_of(&rt, &title), Some(computer_rect));
    assert_eq!(rect_of(&rt, &catalog_title), Some(catalog_rect));
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(rules::UP_TO_DATE))
    );
}
