//! The command list opened over a session: it offers no command of the Fonso
//! on the page underneath and reads none, and a choice made just before the
//! session opened changes nothing on that page, while what goes elsewhere
//! still goes.

use alfonso_core::commands::Action;

use super::*;
use crate::dialog::Dialog;
use crate::dialog::command_sheet::scenes::{Scene, draw};
use crate::panes::commands::{Pending, open};
use crate::screen_tests::top_of;
use crate::views::{Component, Reach};

/// The recorded chat's command the palette lists first.
const FLUSH: &str = "Flush context";

/// Queues `action` as a row picked in the command list leaves it, and opens
/// a session over the page before the poll that would run it.
fn queued_then_covered(rt: &mut Runtime<App>, action: Pending) {
    rt.update(|s, tx| {
        let at = tx.clock();
        *s.windows.first_mut().pending_command = Some((action, at));
        cover(s, tx);
    });
    for _ in 0..4 {
        rt.frame(1. / 60.);
    }
    let window = rt.state.windows.first();
    assert!(window.pending_command.is_none(), "it is no longer queued");
}

#[test]
fn the_command_list_over_a_session_offers_and_reads_no_fonso_command() {
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| draw(s, Scene::Palette));
    settle(&mut rt, 3);
    assert!(top_of(&rt, FLUSH).is_some(), "listed over the page");
    let id = rt.state.windows.first_id();
    let (chat, previews) = rt.state.commands_shown(id);
    assert!(chat.is_some() && !previews.is_empty(), "and read there");

    // The session opens under the list, as from a key.
    rt.update(cover);
    settle(&mut rt, 3);
    assert!(top_of(&rt, FLUSH).is_none(), "still listed over a session");
    assert_eq!(rt.state.commands_shown(id), (None, Vec::new()));

    // The list opened over the session from the start.
    rt.update(|s, _| {
        *s.windows.first_mut().dialog = None;
        open(s, FIRST);
    });
    settle(&mut rt, 3);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::Commands(_))
    ));
    assert!(top_of(&rt, FLUSH).is_none());
    assert_eq!(rt.state.commands_shown(id), (None, Vec::new()));

    // The page shows again: its Fonso's commands are offered as before.
    rt.update(|s, tx| {
        *s.windows.first_mut().dialog = None;
        uncover(s, tx);
        open(s, FIRST);
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, FLUSH).is_some());
    assert!(rt.state.commands_shown(id).0.is_some());
}

#[test]
fn a_choice_for_the_page_made_before_the_session_opened_is_dropped() {
    let mut rt = window_of((1280., 800.));
    let (pane, absent) = {
        let s = &rt.state;
        let shown = s.shown_agents(FIRST);
        let absent = s
            .model
            .agents
            .iter()
            .find(|agent| !shown.contains(&agent.id.as_str()))
            .expect("a Fonso the page doesn't show");
        (s.shown_panes(FIRST)[0].0, absent.id.clone())
    };
    let command = Action::Command {
        chat: ("opencode2".into(), "ses_example".into()),
        module: "magic-context".into(),
        id: "flush".into(),
    };
    for action in [
        Pending::Component(pane, Component::Timeline),
        Pending::Group(absent),
        Pending::Command(command),
    ] {
        let before = rt.state.page_of(FIRST).root.clone();
        queued_then_covered(&mut rt, action);
        assert_eq!(rt.state.page_of(FIRST).root, before);
        assert!(rt.state.windows.first().dialog.is_none(), "a sheet opened");
        assert!(rt.state.covered(FIRST));
        rt.update(uncover);
        settle(&mut rt, 2);
        assert_eq!(rt.state.page_of(FIRST).root, before, "after Back");
    }
}

#[test]
fn going_to_a_page_and_the_approvals_work_over_a_session() {
    let mut rt = window_of((1280., 800.));
    queued_then_covered(&mut rt, Pending::Approvals);
    assert!(rt.state.windows.first().approvals_panel.is_some());
    assert!(rt.state.covered(FIRST), "the session stays under the panel");

    let mut rt = window_of((1280., 800.));
    let shown = rt.state.windows.first().pages.shown.clone();
    let other = rt
        .state
        .views()
        .iter()
        .find(|view| view.reach() == Some(Reach::Tab) && view.id != shown)
        .expect("a second page")
        .id
        .clone();
    queued_then_covered(&mut rt, Pending::Command(Action::View(other.clone())));
    assert_eq!(rt.state.windows.first().pages.shown, other);
    assert!(
        !rt.state.covered(FIRST),
        "the page took the session's place"
    );
}
