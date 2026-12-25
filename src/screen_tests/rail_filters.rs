//! What the rail and Fleet show when the window's filter of workspaces and
//! projects matches no Alfonso, and what applying a filter leaves alone:
//! the pages every window shares, the Alfonsos the groups on them show, and
//! the rule that fills an empty group from the first window's rail.

use alfonso_core::panes::rail::{Choice, RailList, Sort};
use alfonso_core::wire::{Link, fleet::IdentityUpdate};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

use super::{click, settle, top_of, window_of};
use crate::rail::{CLEAR_FILTERS, NO_MATCHES, NO_MATCHES_CLEAR, RAIL_CLEAR};
use crate::state::{App, FIRST, Frame};
use crate::views::Component;

/// A filter the fleet can't match, by name: a workspace no Alfonso is in,
/// as a file an earlier build wrote may hold one.
fn unmatched(id: &str) -> RailList {
    RailList {
        sort: Sort::Name,
        choices: vec![Choice::Workspace(id.into())],
    }
}

/// Every workspace again, still by name.
fn every_by_name() -> RailList {
    RailList {
        sort: Sort::Name,
        choices: Vec::new(),
    }
}

/// How many times the words `words` are drawn.
fn said(rt: &Runtime<App>, words: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|element| element.text.as_deref() == Some(words) && !element.exiting)
        .count()
}

/// The control whose key starts `base`, as drawn now: a Clear filters
/// button, whose key ends with a mark of the filter it was drawn for.
fn control(rt: &Runtime<App>, base: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|element| {
        !element.exiting
            && element
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with(base))
    })
}

/// The sample split over two workspaces, its rail open or not, in `frame`,
/// with a filter that matches no Alfonso.
fn unmatched_window(frame: Frame, open: bool) -> Runtime<App> {
    let mut rt = window_of((1440., 900.));
    rt.update(move |s, _| {
        crate::workspace_scene(s);
        *s.frame = frame;
        *s.windows.first_mut().rail_open = open;
        *s.windows.first_mut().rail_list = unmatched("gone");
    });
    settle(&mut rt, 3);
    rt
}

/// The collapsed rail has no room for words: one button says them when
/// spoken or pointed at, and clears the filter. Rune kit's frame says them
/// as the open rail does. Either keeps the order.
#[test]
fn the_collapsed_rail_and_the_kit_frame_offer_clear_filters_too() {
    for (frame, open) in [(Frame::Own, false), (Frame::Kit, true)] {
        let mut rt = unmatched_window(frame, open);
        let button = control(&rt, RAIL_CLEAR).expect("a Clear filters button");
        assert!(!button.focused, "{frame:?}: it doesn't take the keyboard");
        if open {
            assert_eq!(said(&rt, NO_MATCHES), 1, "{frame:?}");
            assert_eq!(button.label.as_deref(), Some(CLEAR_FILTERS));
        } else {
            assert_eq!(said(&rt, NO_MATCHES), 0, "no words fit collapsed");
            assert_eq!(button.role, "button");
            assert_eq!(button.label.as_deref(), Some(NO_MATCHES_CLEAR));
            assert_eq!(button.help.as_deref(), Some(NO_MATCHES_CLEAR));
        }
        click(&mut rt, button.rect);
        settle(&mut rt, 3);
        assert_eq!(*rt.state.windows.first().rail_list, every_by_name());
        assert!(control(&rt, RAIL_CLEAR).is_none(), "{frame:?}");
    }
}

/// A press that went down on Clear filters before another filter was
/// applied, and came up after, leaves the new filter as it is, though the
/// new one matches no one either and draws its own button in the same
/// place. A whole press on that button then clears it.
#[test]
fn a_press_begun_before_another_filter_was_applied_leaves_that_filter() {
    let mut rt = unmatched_window(Frame::Own, true);
    let rect = control(&rt, RAIL_CLEAR).expect("Clear filters").rect;
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.update(|s, _| *s.windows.first_mut().rail_list = unmatched("also-gone"));
    settle(&mut rt, 2);
    let moved = control(&rt, RAIL_CLEAR).expect("the new filter's Clear filters");
    assert_eq!(
        moved.rect, rect,
        "the new button stands where the old one was"
    );
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(*rt.state.windows.first().rail_list, unmatched("also-gone"));
    click(&mut rt, rect);
    settle(&mut rt, 3);
    assert_eq!(*rt.state.windows.first().rail_list, every_by_name());
}

/// Until the fleet's list has answered, and after it failed, an empty rail
/// and Fleet mean nothing is known yet: neither says that nothing matches,
/// and Fleet says why it shows no card. Once the list has answered, both
/// say that nothing matches, and Fleet's Clear filters clears the filter.
#[test]
fn nothing_matching_is_said_only_once_the_fleet_has_answered() {
    let mut rt = window_of((1100., 700.));
    rt.update(|s, _| {
        s.show_pane_alone(String::new(), Component::Fleet);
        *s.data.link = Link::Connected {
            modules: 1,
            ready: 1,
        };
        *s.model = crate::source::model(&s.data, 100_000);
        *s.windows.first_mut().rail_open = true;
        *s.windows.first_mut().rail_list = unmatched("gone");
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Reading…").is_some());
    assert_eq!(said(&rt, NO_MATCHES), 0, "while the fleet is read");

    let failed = "Fonsos and Projects didn’t answer in time.";
    rt.update(|s, _| {
        s.data
            .apply_fleet_identity(IdentityUpdate::Failed(failed.into()))
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, failed).is_some());
    assert_eq!(said(&rt, NO_MATCHES), 0, "after the read failed");

    // One Fonso, in no workspace the filter names. An empty list would put the
    // page for a person without a Fonso in Fleet's place.
    let one = serde_json::from_value(serde_json::json!({
        "agentId": "ada", "displayName": "Ada", "tag": "", "labels": [], "role": "head",
    }))
    .unwrap();
    rt.update(move |s, _| {
        s.data
            .apply_fleet_identity(IdentityUpdate::Listed(vec![one]))
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, failed).is_none());
    assert_eq!(said(&rt, NO_MATCHES), 2, "the rail and Fleet");
    let pane = rt
        .state
        .view_of(FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == Component::Fleet)
        .expect("the Fleet pane")
        .0;
    let button = control(&rt, &format!("fleet-{pane}-clear-filters")).expect("Fleet's button");
    assert_eq!(button.label.as_deref(), Some(CLEAR_FILTERS));
    click(&mut rt, button.rect);
    settle(&mut rt, 3);
    assert_eq!(*rt.state.windows.first().rail_list, every_by_name());
    assert_eq!(said(&rt, NO_MATCHES), 0);
}

/// Presses `key`, with the platform's shortcut key when `command`, in the
/// window `which`, and lets it settle.
fn press_in(rt: &mut Runtime<App>, which: Option<&str>, key: Key, command: bool) {
    let event = KeyEvent {
        key,
        mods: Mods {
            cmd: command,
            ..Mods::default()
        },
    };
    let press = |rt: &mut Runtime<App>| {
        rt.key(event.clone());
        settle(rt, 3);
    };
    match which {
        None => press(rt),
        Some(window) => rt.with_window(window, press).expect("the window is open"),
    }
}

/// Shows the workspace named `name` alone in window `which`, as the command
/// list's row for it does.
fn show_in(rt: &mut Runtime<App>, which: Option<&str>, name: &str) {
    press_in(rt, which, Key::Command('k'), false);
    press_in(rt, which, Key::Text(format!("Show {name}")), false);
    press_in(rt, which, Key::Enter, false);
}

/// The pages every window shares, as their file holds them, and the
/// Alfonsos each window's page shows.
fn layouts(s: &App, b: Option<&str>) -> (String, Vec<Vec<String>>) {
    let pages = s
        .pages
        .to_text()
        .expect("the pages as their file holds them");
    let shown = [None, b]
        .into_iter()
        .map(|which| {
            s.shown_agents(which)
                .into_iter()
                .map(str::to_owned)
                .collect()
        })
        .collect();
    (pages, shown)
}

/// The candidates for an empty group as the first window's rail gives them:
/// its focus, then its rail's Alfonsos in order, each once.
fn first_windows_candidates(s: &App) -> Vec<String> {
    let first = s.windows.first();
    let mut candidates: Vec<String> = Some(String::clone(&first.focus))
        .filter(|focus| !focus.is_empty())
        .into_iter()
        .collect();
    for agent in crate::rail::order(&s.model, Some(&first.rail_list)) {
        if !candidates.contains(&agent.id) {
            candidates.push(agent.id.clone());
        }
    }
    candidates
}

/// Applying a filter in either of two windows changes only that window's
/// list. No group on the pages they share shows another Alfonso, and the
/// pages themselves stay as they were. An empty group still takes the first
/// window's focus and then its rail's Alfonsos, so a filter in the second
/// window changes nothing there, and one in the first window narrows it.
#[test]
fn applying_a_filter_moves_no_pane_and_the_first_window_still_fills_empty_groups() {
    let (mut rt, b) = crate::screen_tests::window_draws::two_windows();
    let b = Some(b.as_str());
    rt.update(|s, _| crate::workspace_scene(s));
    settle(&mut rt, 3);
    let before = layouts(&rt.state, b);
    let candidates = rt.state.group_candidates();
    assert_eq!(candidates, first_windows_candidates(&rt.state));

    show_in(&mut rt, b, "Birch Lab");
    assert_eq!(
        rt.state.windows.get(b).rail_list.choices,
        [Choice::Workspace("birch".into())]
    );
    assert!(rt.state.windows.first().rail_list.is_all());
    assert_eq!(
        layouts(&rt.state, b),
        before,
        "a filter in the second window"
    );
    assert_eq!(rt.state.group_candidates(), candidates);

    show_in(&mut rt, None, "Alder Studio");
    assert_eq!(
        rt.state.windows.first().rail_list.choices,
        [Choice::Workspace("alder".into())]
    );
    assert_eq!(
        layouts(&rt.state, b),
        before,
        "a filter in the first window"
    );
    let narrowed = rt.state.group_candidates();
    assert_eq!(narrowed, first_windows_candidates(&rt.state));
    assert!(narrowed.len() > 1, "Alder Studio's Fonsos follow the focus");
    assert!(
        narrowed.iter().skip(1).all(|id| rt
            .state
            .model
            .agent(id)
            .and_then(|agent| agent.workspace.as_ref())
            .is_some_and(|workspace| workspace.id == "alder")),
        "past the focus, only Alder Studio's Fonsos: {narrowed:?}"
    );
}
