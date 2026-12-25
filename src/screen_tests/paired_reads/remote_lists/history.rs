//! The History tab of Permissions over this computer and the paired Shed:
//! each is asked for its own answers, only while the tab is in sight and only
//! where its Approvals keeps a history. Workshop is paired too and has a
//! CortexKit without one.

use alfonso_core::gate::Gate;
use alfonso_core::panes::permissions::history as rules;
use rune::{Key, KeyEvent, Mods};

use super::windows::named;
use super::*;
use crate::screen_tests::{click, labelled, rect_of};
use crate::views::Component;

const READ: &str = "consent.history";
const DELETE: &str = "consent.history_delete";
const PAGES: &str = include_str!("../../../../fixtures/answer-history-v1.1-pretag/pages.json");
const REMOVED: &str = include_str!("../../../../fixtures/answer-history-v1.1-pretag/removed.json");
const DELETED: &str = include_str!("../../../../fixtures/answer-history-v1.1-pretag/deleted.json");

/// The reply recorded as `story`.
fn reply(file: &str, story: &str) -> Value {
    let file = json_of(file);
    let mut steps = file["steps"].as_array().unwrap().iter();
    let step = steps.find(|step| step["story"] == story && step["reply"]["result"].is_object());
    step.unwrap_or_else(|| panic!("no {story}"))["reply"].clone()
}

fn asked(recorder: &Recorder, method: &str) -> Vec<Value> {
    recorder
        .asked()
        .into_iter()
        .filter(|asked| asked.method == method)
        .map(|asked| asked.params)
        .collect()
}

/// The window with Permissions in front, on Allowed now, and Shed.
fn permissions(offered_here: bool) -> (Paired, Arc<Recorder>, Arc<Recorder>) {
    let none = json!({"result": []});
    let (mut w, workshop, shed) = two_computers(&none, &none);
    workshop.offer(&[Op::AgentMoves]);
    shed.offer(&[Op::AgentMoves, Op::ConsentHistory, Op::ConsentHistoryDelete]);
    // The first reply that fits a request answers it, so the reply for the
    // older page is set before the reply that fits every read.
    w.here.reply_when(
        READ,
        json!({"before": "h1.1799928000000.8"}),
        bytes(&reply(PAGES, "last page")),
    );
    w.here.reply(READ, bytes(&reply(PAGES, "first page")));
    shed.reply(READ, bytes(&reply(REMOVED, "the removals")));
    w.rt.update(move |s, _| {
        s.data.computers.inventory = Some(named("Shed"));
        crate::panes::permissions::history::scenes::offer(s, offered_here);
        crate::pane_outside(s, Component::Permissions);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    w.idle();
    (w, workshop, shed)
}

fn open_tab(w: &mut Paired) {
    w.until("the tab", |rt| labelled(rt, "History").is_some());
    let tab = labelled(&w.rt, "History").unwrap();
    click(&mut w.rt, tab);
}

#[test]
fn nothing_is_asked_until_the_tab_is_in_sight_and_only_where_a_history_is_kept() {
    let (mut w, workshop, shed) = permissions(true);
    assert!(asked(&w.here, READ).is_empty() && asked(&shed, READ).is_empty());
    open_tab(&mut w);
    w.until("both computers' answers in one list", |rt| {
        drawn(rt, "Run: rm -r old-plans") && drawn(rt, "Removed: Send email from this account")
    });
    w.until("the line about the older computer", |rt| {
        drawn(rt, "needs an update to keep a history.")
    });
    assert_eq!(
        asked(&shed, READ),
        [json!({"limit": 50, "answered_by": "person"})]
    );
    assert!(asked(&workshop, READ).is_empty(), "never asked");

    // The older page's end is near in this tall window, so it was read too,
    // once.
    w.idle();
    let here = asked(&w.here, READ);
    assert_eq!(here.len(), 2, "{here:?}");
    assert_eq!(here[1]["before"], "h1.1799928000000.8");
    assert!(drawn(&w.rt, "Open your seed orders?"));

    let tab = labelled(&w.rt, "Allowed now").unwrap();
    click(&mut w.rt, tab);
    w.idle();
    assert_eq!(asked(&w.here, READ).len(), 2, "nothing out of sight");
}

#[test]
fn without_the_declaration_there_is_no_tab_and_no_request() {
    let (mut w, _, shed) = permissions(false);
    w.idle();
    assert!(labelled(&w.rt, "History").is_none());
    assert!(asked(&w.here, READ).is_empty() && asked(&shed, READ).is_empty());
}

#[test]
fn a_late_computer_adds_its_answers_and_the_same_answers_draw_the_same_frame() {
    let (mut w, _, shed) = permissions(true);
    shed.hold_replies(READ);
    open_tab(&mut w);
    w.until("this computer's answers alone", |rt| {
        drawn(rt, "Run: rm -r old-plans") && !drawn(rt, "Removed:")
    });
    shed.release_replies(READ);
    w.until("the other's take their places", |rt| {
        drawn(rt, "Removed: Send email from this account")
    });
    w.idle();
    let frame = |w: &Paired| {
        let elements = w.rt.elements();
        let shown = elements.iter().filter(|el| !el.exiting);
        shown
            .map(|el| (el.key.clone(), el.text.clone(), el.rect))
            .collect::<Vec<_>>()
    };
    let before = frame(&w);
    let version = crate::shown::Shown::version(&w.rt.state.data.answer_history);
    let reads = asked(&w.here, READ).len();
    w.rt.update(|s, _| {
        crate::shown::Shown::quiet(&mut s.data.answer_history)
            .lists
            .refresh(&None);
    });
    let here = w.here.clone();
    w.until("the newest page read again", |_| {
        asked(&here, READ).len() > reads
    });
    w.idle();
    assert_eq!(
        crate::shown::Shown::version(&w.rt.state.data.answer_history),
        version
    );
    assert!(frame(&w) == before, "nothing moved");
}

/// Opens the question for Shed's history.
fn ask_to_delete_on_shed(w: &mut Paired) {
    open_tab(w);
    w.until("Shed's answers", |rt| drawn(rt, "Removed:"));
    let press = |w: &mut Paired, label: &str| {
        w.until(label, |rt| labelled(rt, label).is_some());
        let at = labelled(&w.rt, label).unwrap();
        click(&mut w.rt, at);
    };
    press(w, "More");
    press(w, rules::DELETE);
    press(w, "Computer: This computer");
    press(w, "Shed");
    w.until("the question about Shed", |rt| {
        drawn(rt, "All answers kept on Shed are deleted.")
    });
}

fn confirm(w: &mut Paired) {
    w.rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    w.until("the red button", |rt| {
        labelled(rt, rules::DELETE_CONFIRM).is_some()
    });
    let button = labelled(&w.rt, rules::DELETE_CONFIRM).unwrap();
    click(&mut w.rt, button);
}

#[test]
fn a_declined_deletion_deletes_nothing_and_says_so_and_a_new_press_sends_again() {
    let (mut w, _, shed) = permissions(true);
    shed.refuse_when(
        DELETE,
        json!({}),
        br#"{"code":"elicitation_presence_required","message":"not verified"}"#,
    );
    ask_to_delete_on_shed(&mut w);
    assert!(asked(&shed, DELETE).is_empty(), "opening it sends nothing");
    confirm(&mut w);
    w.until("what became of it", |rt| drawn(rt, "Nothing was deleted"));
    w.idle();
    assert_eq!(asked(&shed, DELETE), [json!({})], "once, for one press");
    assert!(asked(&w.here, DELETE).is_empty(), "only the computer named");
    assert!(drawn(&w.rt, "Removed: Send email from this account"));

    shed.replace_reply_when(DELETE, json!({}), br#"{"result":{"deleted":3}}"#);
    shed.replace_reply_when(
        READ,
        json!({}),
        &bytes(&reply(DELETED, "the list after deleting")),
    );
    confirm(&mut w);
    w.until("the question closes and the list is read again", |rt| {
        !drawn(rt, rules::DELETE_TITLE) && drawn(rt, "History deleted")
    });
    assert!(!drawn(&w.rt, "Removed: Send email from this account"));
    assert_eq!(asked(&shed, DELETE).len(), 2);
}

#[test]
fn a_lost_answer_only_reads_again() {
    let (mut w, _, shed) = permissions(true);
    shed.fed_error(DELETE, alfonso_fed::LinkError::CannotBeReached);
    ask_to_delete_on_shed(&mut w);
    let reads = asked(&shed, READ).len();
    confirm(&mut w);
    w.until("what is known", |rt| drawn(rt, "No answer came"));
    w.idle();
    assert_eq!(asked(&shed, DELETE).len(), 1, "never sent again");
    assert!(asked(&shed, READ).len() > reads);
    w.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    w.until("the question closed", |rt| {
        rect_of(rt, "history-delete-computer").is_none()
    });
}
