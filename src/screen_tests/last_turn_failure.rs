use rune::{ElementInfo, Runtime};

use super::{rect_of, window_of};
use crate::{state::App, stopped_error_scenes as sample};

fn element(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|el| {
        !el.exiting && el.visible[2] > 0. && el.visible[3] > 0. && el.key.as_deref() == Some(key)
    })
}

fn wait_for(rt: &mut Runtime<App>, key: &str) -> ElementInfo {
    for _ in 0..20 {
        rt.frame(1. / 60.);
        if let Some(el) = element(rt, key) {
            return el;
        }
    }
    panic!("the window did not show {key}");
}

#[test]
fn last_turn_failure_changes_the_rail_line_and_collapsed_mark() {
    let mut rt = window_of((1440., 900.));
    let row = "rail-Stella";
    let line = "rail-stopped-by-error-Stella";
    rt.update(|s, _| sample::setup(s, true, false));
    assert_eq!(wait_for(&mut rt, row).label.as_deref(), Some("Stella"));
    assert!(
        element(&rt, line).is_none(),
        "older fleet rows do not mark a Fonso"
    );

    rt.update(|s, _| sample::setup(s, true, true));
    let stopped = wait_for(&mut rt, line);
    assert_eq!(stopped.text.as_deref(), Some("Stopped by an error"));
    assert_eq!(
        stopped.help.as_deref(),
        Some("The last turn ended in an error. Open the chat to see it.")
    );
    assert_eq!(
        element(&rt, row).unwrap().label.as_deref(),
        Some("Stella, Stopped by an error")
    );

    rt.update(|s, _| *s.windows.first_mut().rail_open = false);
    wait_for(&mut rt, "rail-hold-mark-Stella");
    assert!(element(&rt, line).is_none());
    assert_eq!(
        element(&rt, row).unwrap().help.as_deref(),
        Some("Stella · Stopped by an error")
    );
}

#[test]
fn last_turn_failure_fleet_shows_its_age_at_ordinary_width() {
    let mut rt = window_of((1440., 640.));
    rt.update(|s, _| {
        sample::setup(s, true, true);
        s.show_view_keyed("Fleet");
    });
    let pane = fleet_pane(&rt);
    checked_line(&mut rt, pane, "Stella", "Stopped by an error · 5h");
}

#[test]
fn last_turn_failure_at_minimum_card_width_leaves_the_long_name_room() {
    let mut rt = window_of((1018., 640.));
    rt.update(|s, _| {
        sample::setup(s, true, false);
        sample::name_for_narrow_card(s);
        s.show_view_keyed("Fleet");
    });
    let pane = fleet_pane(&rt);
    let card = format!("fleet-{pane}-card-Stella");
    let [_, _, w, h] = wait_for(&mut rt, &card).rect;
    assert!((236. ..=248.).contains(&w), "narrow card width {w}");
    let name = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|el| {
                !el.exiting
                    && el.visible[2] > 0.
                    && el.text.as_deref() == Some(sample::NARROW_NAME)
                    && el.rect[0] > 240.
            })
            .expect("the narrow card's long name")
    };
    let before = name(&rt);
    rt.update(|s, _| {
        let at = s.model.now - 5 * 60 * 60 * 1000;
        sample::report(s, sample::FONSO, Some(at));
    });
    let line = checked_line(&mut rt, pane, sample::NARROW_NAME, "Stopped by an error");
    let after = name(&rt);
    assert!(
        after.visible[2] >= before.visible[2],
        "the mark must not squeeze the name"
    );
    assert!(
        line.rect[1] >= after.rect[1] + after.rect[3],
        "the mark is below the heading"
    );
    assert_eq!(
        element(&rt, &card).unwrap().rect[3],
        h,
        "the card keeps its height"
    );
}

fn fleet_pane(rt: &Runtime<App>) -> u64 {
    rt.state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == alfonso_core::views::Component::Fleet)
        .unwrap()
        .0
}

fn checked_line(rt: &mut Runtime<App>, pane: u64, name: &str, words: &str) -> ElementInfo {
    let line = wait_for(rt, &format!("fleet-{pane}-stopped-by-error-Stella"));
    let card_key = format!("fleet-{pane}-card-Stella");
    let [x, y, w, h] = rect_of(rt, &card_key).unwrap();
    assert_eq!(line.label.as_deref(), Some(words));
    let label = format!("{name}, {words}");
    assert_eq!(
        element(rt, &card_key).unwrap().label.as_deref(),
        Some(label.as_str())
    );
    let [left, top, lw, lh] = line.rect;
    assert_eq!(lh, 18., "the mark has one line");
    assert!(left >= x && top >= y && left + lw <= x + w && top + lh <= y + h);
    assert_eq!(
        line.rect, line.visible,
        "the failure line must not be clipped"
    );
    line
}
