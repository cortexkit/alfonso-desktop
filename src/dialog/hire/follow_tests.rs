//! A hire whose first note failed, in the window, while Prefrontal carries it
//! on by itself: the fleet watch's notices end in what a `started` answer
//! ends in, once.

use alfonso_core::panes::new_alfonso::{Flow as Rules, Space, Spot};
use alfonso_core::wire::Op;
use alfonso_core::wire::residence::{Update, notice_for_tests};
use rune::Runtime;
use serde_json::{Value, json};

use super::tests::{Calls, fill, focused, press, reef, sent, shown_text, until, window};
use super::*;
use crate::panes::ask_dialog::proposal;
use crate::panes::projects::{SampleHead, place_heads};
use crate::screen_tests::settle;
use crate::state::FIRST;

/// The Fonso both samples name: the failed answer and the started one.
const AGENT: &str = "agent_00000004";
const STANDS: &str = "hiree has its chat, but doesn't know yet who hired it.";
const TRIED_AGAIN: &str =
    "hiree has its chat, but doesn't know yet who hired it. It's tried again by itself.";

fn watch(rt: &mut Runtime<App>, kind: &str, row: Value) {
    let notice = json!({"kind": kind, "cursor": "e:1", "final": true, "agents": [row]});
    rt.update(move |s, _| {
        s.data.apply_residences(Update::Notice(notice_for_tests(
            notice.to_string().as_bytes(),
        )));
        s.wake_for_poll();
    });
    settle(rt, 3);
}

fn tried_again(agent: &str) -> Value {
    json!({"agentId": agent, "activity": "idle", "status": {
        "state": "failed", "code": "note_failed", "text": "Its first note didn't arrive.",
        "retrying": true,
    }})
}

fn gone(agent: &str) -> Value {
    json!({"agentId": agent, "status": null})
}

/// The seven seconds the first note took in a real try.
fn seven_seconds(rt: &mut Runtime<App>) {
    for _ in 0..140 {
        rt.frame(0.05);
    }
}

fn making(s: &App) -> Option<&Making> {
    match &opened(s, FIRST)?.page {
        Page::Making(making) => Some(making),
        _ => None,
    }
}

fn started(s: &App) -> bool {
    making(s).is_some_and(|making| making.started().is_some())
}

/// One element as drawn: its key, words, place and whether it holds the
/// keyboard.
type Drawn = (Option<String>, Option<String>, [i32; 4], bool);

/// Everything drawn of the dialog. What stands behind it goes on by itself.
fn drawn(rt: &Runtime<App>) -> Vec<Drawn> {
    let elements = rt.elements();
    let dialog = elements
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(crate::dialog::SURFACE))
        .expect("the dialog")
        .path
        .clone();
    let drawn: Vec<_> = elements
        .into_iter()
        .filter(|e| !e.exiting && e.path.starts_with(&dialog))
        .map(|e| {
            let place = e.rect.map(|side| (side * 10.).round() as i32);
            (e.key, e.text, place, e.focused)
        })
        .collect();
    for key in [CLOSE, "hire-summary", "hire-step-4"] {
        assert!(drawn.iter().any(|(held, ..)| held.as_deref() == Some(key)));
    }
    drawn
}

#[test]
fn a_first_note_that_arrives_later_ends_in_the_picture_of_a_started_hire() {
    let (mut answered, _) = window(&["hire-supervised-resumed"]);
    fill(&mut answered, reef(), "hiree", || "hiree".into());
    press(&mut answered, HIRE);
    until(&mut answered, "the hire started", started);
    settle(&mut answered, 3);

    let (mut rt, calls) = window(&["hire-first-note-failed"]);
    fill(&mut rt, reef(), "hiree", || "hiree".into());
    press(&mut rt, HIRE);
    until(&mut rt, "the note failed", |s| {
        making(s).is_some_and(Making::can_retry)
    });
    settle(&mut rt, 3);
    assert!(shown_text(&rt, STANDS));
    watch(&mut rt, "resync", tried_again(AGENT));
    assert!(shown_text(&rt, TRIED_AGAIN));
    assert!(shown_text(&rt, "Its first note didn't arrive."));
    assert_eq!(focused(&rt).as_deref(), Some(RETRY), "Try again stays");
    seven_seconds(&mut rt);
    watch(&mut rt, "changes", gone(AGENT));
    seven_seconds(&mut rt);
    assert!(shown_text(&rt, "hiree is hired."));
    assert_eq!(drawn(&rt), drawn(&answered));
    assert_eq!(sent(&calls, Op::CoreAgentHire).len(), 1, "sent once");
}

/// The form as New Fonso's last step, on a project that is already made.
fn fill_in_steps(rt: &mut Runtime<App>) {
    super::start_tests::list_reef(rt, &["/work/hire-app/project"]);
    rt.update(|s, tx| {
        place_heads(
            s,
            ("ws", "Workspace"),
            &[
                SampleHead::workspace(AGENT, "hiree", None),
                SampleHead::workspace("agent_other", "Other", None),
            ],
        );
        let mut rules = Rules::new("");
        rules.enter_project(
            Space::Listed {
                id: "ws".into(),
                name: "Workspace".into(),
            },
            "",
        );
        rules.enter_hire(
            Spot::Project {
                id: "project-reef".into(),
                name: "reef".into(),
            },
            "reef",
        );
        let mut form = Opened::in_steps(s, reef(), None);
        form.key = || "hiree".into();
        form.name = TextEdit::new("hiree");
        form.purpose = TextEdit::new("Triage new GitHub issues for this project.");
        let which = s.windows.id_of(tx.window_key());
        show_in_steps(s, which, form, steps::Flow::standing(rules), tx);
    });
    until(rt, "the form can hire", super::tests::form_ready);
}

/// New Fonso ends on the new Fonso's page, once: news after that takes the
/// person nowhere.
#[test]
fn a_hire_carried_on_opens_the_new_fonso_once() {
    let (mut rt, calls) = window(&["hire-first-note-failed"]);
    fill_in_steps(&mut rt);
    press(&mut rt, HIRE);
    until(&mut rt, "the note failed", |s| {
        making(s).is_some_and(Making::can_retry)
    });
    watch(&mut rt, "resync", tried_again(AGENT));
    assert!(opened(&rt.state, FIRST).is_some());
    watch(&mut rt, "changes", gone(AGENT));
    until(&mut rt, "the new Fonso's page", |s| {
        opened(s, FIRST).is_none() && s.windows.get(FIRST).focus.as_str() == AGENT
    });
    rt.update(|s, tx| s.show_alfonso("agent_other", tx));
    settle(&mut rt, 3);
    watch(&mut rt, "changes", tried_again(AGENT));
    watch(&mut rt, "changes", gone(AGENT));
    seven_seconds(&mut rt);
    assert_eq!(rt.state.windows.get(FIRST).focus.as_str(), "agent_other");
    assert_eq!(sent(&calls, Op::CoreAgentHire).len(), 1);
}

/// A closed window shows nothing more, and nothing is followed for it.
#[test]
fn a_closed_window_takes_no_news() {
    let (mut rt, _) = window(&["hire-first-note-failed"]);
    fill_in_steps(&mut rt);
    press(&mut rt, HIRE);
    until(&mut rt, "the note failed", |s| {
        making(s).is_some_and(Making::can_retry)
    });
    watch(&mut rt, "resync", tried_again(AGENT));
    let before = rt.state.windows.get(FIRST).focus.to_string();
    assert_eq!(rt.state.data.hire_follows.openings().count(), 1);
    rt.update(|s, tx| {
        let window = s.windows.id_of(tx.window_key());
        s.close_dialog(window);
        s.wake_for_poll();
    });
    settle(&mut rt, 3);
    assert_eq!(rt.state.data.hire_follows.openings().count(), 0);
    watch(&mut rt, "changes", gone(AGENT));
    assert!(opened(&rt.state, FIRST).is_none());
    assert_eq!(rt.state.windows.get(FIRST).focus.as_str(), before);
}

fn proposed(hires: &'static [&'static str]) -> (Runtime<App>, Calls) {
    let (mut rt, calls) = window(hires);
    super::start_tests::list_reef(&mut rt, &["/work/hire-app/project"]);
    super::tests::proposal(&mut rt, 0);
    press(&mut rt, proposal::CHANGE);
    until(&mut rt, "the changed proposal can hire", |s| {
        opened(s, FIRST)
            .and_then(|held| dispatch_control(s, held, false))
            .is_some()
    });
    press(&mut rt, HIRE);
    (rt, calls)
}

/// A proposal the person changed first is followed the same way, and is
/// closed to a second hire once its Fonso runs.
#[test]
fn a_changed_proposals_hire_is_carried_on_and_settles_the_proposal() {
    let agent = "agent_00000006";
    let (mut rt, calls) = proposed(&["hire-start-failed"]);
    until(&mut rt, "the chat failed", |s| {
        making(s).is_some_and(Making::can_retry)
    });
    let may_send = |rt: &Runtime<App>| {
        let held = opened(&rt.state, FIRST).unwrap();
        rt.state.data.proposal_operations.may_send(
            &held.changed.as_ref().unwrap().review,
            making(&rt.state).unwrap().request(),
        )
    };
    assert!(may_send(&rt), "Try again may send it again");
    watch(&mut rt, "resync", tried_again(agent));
    assert!(shown_text(
        &rt,
        &format!("{} It's tried again by itself.", rules::HIRE_UNCONFIRMED)
    ));
    watch(&mut rt, "changes", gone(agent));
    until(&mut rt, "the hire started", started);
    settle(&mut rt, 3);
    assert!(shown_text(&rt, "proposed-alfonso is hired."));
    assert!(!may_send(&rt), "the proposal is settled");
    assert_eq!(sent(&calls, Op::CoreAgentHire).len(), 1);
}
