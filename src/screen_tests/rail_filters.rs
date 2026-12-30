//! What the rail and Fleet show when the window's filter of workspaces and
//! projects matches no Alfonso, and what applying a filter leaves alone:
//! the pages every window shares, the Alfonsos the groups on them show, and
//! the rule that fills an empty group from the first window's rail.

use alfonso_core::panes::rail::{Choice, RailList, Sort};
use alfonso_core::wire::{Link, fleet::IdentityUpdate};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

use super::{click, settle, top_of, window_of};
use crate::rail::head::{FILTER_DOT, FILTER_GLYPH, LISTS_GLYPH};
use crate::rail::panel::{FILTER_BUTTON, LISTS_BUTTON};
use crate::rail::{CLEAR_FILTERS, FILTER_SUMMARY, NO_MATCHES, SHOW_ALL};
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

/// A clear control's key ends with a mark of the filter it was drawn for.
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
        s.show_pane_alone(String::new(), Component::RoomList);
        *s.frame = frame;
        *s.windows.first_mut().rail_open = open;
        *s.windows.first_mut().rail_list = unmatched("gone");
    });
    settle(&mut rt, 3);
    rt
}

#[test]
fn both_open_frames_offer_show_all_but_the_collapsed_rail_only_marks_the_filter() {
    for frame in [Frame::Own, Frame::Kit] {
        let mut rt = unmatched_window(frame, true);
        let button = control(&rt, SHOW_ALL).expect("a Show all button");
        assert!(!button.focused, "{frame:?}: it doesn't take the keyboard");
        assert_eq!(said(&rt, NO_MATCHES), 0, "{frame:?}");
        assert_eq!(button.role, "button");
        assert_eq!(button.label.as_deref(), Some("Show all"));
        if frame == Frame::Own {
            // With no rows ahead of it, the first stop after New is Show all.
            assert!(rt.accessibility_action(
                crate::rail::panel::NEW_BUTTON,
                rune::accesskit::Action::Focus,
                None,
            ));
            settle(&mut rt, 2);
            press_in(&mut rt, None, Key::Tab, false);
            assert!(control(&rt, SHOW_ALL).unwrap().focused);
        }
        click(&mut rt, button.rect);
        settle(&mut rt, 3);
        assert_eq!(*rt.state.windows.first().rail_list, every_by_name());
        assert!(control(&rt, SHOW_ALL).is_none(), "{frame:?}");
    }
    let rt = unmatched_window(Frame::Own, false);
    assert!(control(&rt, FILTER_DOT).is_some());
    assert!(control(&rt, SHOW_ALL).is_none());
    assert_eq!(said(&rt, NO_MATCHES), 0);
}

#[test]
fn the_rail_summary_counts_only_rows_left_out_as_fonsos_come_and_go() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| crate::rail::filter_scenes::open(s));
    settle(&mut rt, 3);
    assert_eq!(said(&rt, "9 more elsewhere"), 1);
    assert!(rt.elements().iter().any(|e| {
        !e.exiting
            && e.path.contains(FILTER_SUMMARY)
            && e.help.as_deref() == Some("9 more in other workspaces")
    }));

    rt.update(|s, _| {
        let mut agent = s.model.agent("field-0").unwrap().clone();
        agent.id = "another-field-fonso".into();
        s.model.agents.push(agent);
    });
    settle(&mut rt, 3);
    assert_eq!(said(&rt, "10 more elsewhere"), 1);

    rt.update(|s, _| {
        s.model.agents.retain(|a| {
            a.workspace
                .as_ref()
                .is_some_and(|w| matches!(w.id.as_str(), "cloud" | "cortexkit"))
                || a.id == "field-0"
        });
    });
    settle(&mut rt, 3);
    assert_eq!(said(&rt, "1 more elsewhere"), 1);

    rt.update(|s, _| s.model.agents.retain(|a| a.id != "field-0"));
    settle(&mut rt, 3);
    assert!(control(&rt, FILTER_SUMMARY).is_none());
    assert_eq!(
        control(&rt, FILTER_DOT).unwrap().fill,
        rt.state.palette.picked_mark
    );
}

#[test]
fn only_hidden_fonsos_that_wait_turn_the_rail_dot_amber() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| {
        crate::rail::filter_scenes::open(s);
        let visible = s
            .model
            .agents
            .iter_mut()
            .find(|a| a.workspace.as_ref().is_some_and(|w| w.id == "cloud"))
            .unwrap();
        visible.pending = Some(5);
    });
    settle(&mut rt, 3);
    assert_eq!(
        control(&rt, FILTER_DOT).unwrap().fill,
        rt.state.palette.picked_mark,
        "a visible Fonso waits"
    );

    rt.update(|s, _| {
        for agent in &mut s.model.agents {
            if matches!(agent.id.as_str(), "field-0" | "studio-0") {
                agent.pending = Some(3);
            }
        }
    });
    settle(&mut rt, 3);
    assert_eq!(said(&rt, "9 more, 2 wait for you"), 1);
    let tree = rt.accessibility_tree();
    assert!(
        tree.nodes.iter().any(|(_, node)| {
            node.label() == Some("9 more in other workspaces, 2 wait for you")
        })
    );

    for (open, key, glyph, words) in [
        (
            true,
            FILTER_BUTTON,
            FILTER_GLYPH,
            "Filter and sort. Showing CortexKit and Cloud. 2 hidden Fonsos wait for you.",
        ),
        (
            false,
            LISTS_BUTTON,
            LISTS_GLYPH,
            "Fonsos. Showing CortexKit and Cloud. 2 hidden Fonsos wait for you.",
        ),
    ] {
        rt.update(move |s, _| *s.windows.first_mut().rail_open = open);
        settle(&mut rt, 3);
        let button = control(&rt, key).unwrap();
        assert_eq!(button.label.as_deref(), Some(words));
        assert_eq!(button.help, button.label);
        let dot = control(&rt, FILTER_DOT).unwrap();
        let [x, y, w, _] = control(&rt, glyph).unwrap().rect;
        assert_eq!(dot.rect, [x + w - 3., y - 3., 6., 6.]);
        assert_eq!(dot.fill, rt.state.palette.ask_ink);
    }

    rt.update(|s, _| {
        let window = s.windows.first_mut();
        *window.rail_open = true;
        window.quick_sessions.sessions = true;
    });
    settle(&mut rt, 3);
    assert!(control(&rt, FILTER_DOT).is_none());
    assert!(control(&rt, FILTER_SUMMARY).is_none());

    rt.update(|s, _| {
        s.show_pane_alone("field-0".into(), Component::RoomList);
        let window = s.windows.first_mut();
        *window.rail_open = true;
        window.quick_sessions.sessions = false;
    });
    settle(&mut rt, 3);
    assert_eq!(said(&rt, "8 more, 1 waits for you"), 1);
    assert_eq!(
        control(&rt, FILTER_BUTTON).unwrap().label.as_deref(),
        Some("Filter and sort. Showing CortexKit and Cloud. 1 hidden Fonso waits for you.")
    );
}

/// A press that went down on Show all before another filter was
/// applied, and came up after, leaves the new filter as it is, though the
/// new one matches no one either and draws its own button in the same
/// place. A whole press on that button then clears it.
#[test]
fn a_press_begun_before_another_filter_was_applied_leaves_that_filter() {
    let mut rt = unmatched_window(Frame::Own, true);
    let rect = control(&rt, SHOW_ALL).expect("Show all").rect;
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.update(|s, _| *s.windows.first_mut().rail_list = unmatched("also-gone"));
    settle(&mut rt, 2);
    let moved = control(&rt, SHOW_ALL).expect("the new filter's Show all");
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
/// and Fleet mean nothing is known yet: the rail has no hidden count,
/// and Fleet says why it shows no card. With an answer, the rail counts the
/// hidden Fonso, and Fleet's clear button still clears the filter.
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
    assert!(control(&rt, FILTER_SUMMARY).is_none());

    let failed = "Fonsos and Projects didn’t answer in time.";
    rt.update(|s, _| {
        s.data
            .apply_fleet_identity(IdentityUpdate::Failed(failed.into()))
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, failed).is_some());
    assert_eq!(said(&rt, NO_MATCHES), 0, "after the read failed");
    assert!(control(&rt, FILTER_SUMMARY).is_none());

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
    // The window puts the newly arrived Fonso in an open pane; its row is
    // therefore still listed under Also in this view even though Fleet is empty.
    assert!(control(&rt, FILTER_SUMMARY).is_none());
    assert_eq!(said(&rt, NO_MATCHES), 1, "only Fleet");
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
    assert!(control(&rt, FILTER_SUMMARY).is_none());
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
