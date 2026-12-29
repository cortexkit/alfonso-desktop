//! What the bar says and offers in each state of the draft and of a save,
//! the press of Save changes at the input gate, and the draft kept while
//! routing can't take it.

use alfonso_core::panes::settings::routing_page::save::{ApplyAnswer, PlanAnswer, Request, StepId};
use alfonso_core::panes::settings::routing_page::words::Names;
use alfonso_core::wire::Link;
use subc_client_rs::ConnectionState;

use super::super::super::nav_pages;
use super::*;
use crate::source::connection::connection_changed;
use crate::source::routing_page::tests::saves::{plan, step};
use crate::source::routing_page::{Answer, take};

/// What the first window's bar starts with. None without a bar.
fn head(rt: &Runtime<App>) -> Option<String> {
    let key = part(rt, super::super::bar::HEAD);
    let drawn = rt.elements().into_iter();
    let head = drawn
        .filter(|e| !e.exiting)
        .find(|e| e.key.as_deref() == Some(key.as_str()))?;
    head.label.map(|label| label.to_string())
}

/// The buttons of the first window's bar that are drawn, and whether each
/// takes a press.
fn buttons(rt: &Runtime<App>) -> Vec<(&'static str, bool)> {
    ["again", DISCARD, SAVE]
        .into_iter()
        .filter(|name| draws(rt, &part(rt, name)))
        .map(|name| (name, works(rt, &part(rt, name))))
        .collect()
}

const DISCARD: &str = super::super::bar::DISCARD;
const SAVE: &str = super::super::bar::SAVE;

/// The save's next call.
#[track_caller]
pub(super) fn saving(rt: &mut Runtime<App>) -> Request {
    let mut request = None;
    rt.update(|s, _| request = Some(step(sent(s))));
    request.unwrap()
}

/// Gives the save its answer.
pub(super) fn reply(rt: &mut Runtime<App>, answer: Answer) {
    rt.update(move |s, _| take(&mut s.data, answer));
    settle(rt, 3);
}

pub(super) fn press_save(rt: &mut Runtime<App>) {
    let save = part(rt, SAVE);
    click_on(rt, &save);
}

/// The save up to its apply, which was sent.
pub(super) fn apply(rt: &mut Runtime<App>) -> StepId {
    apply_plan(rt, false)
}

/// The same with a plan that waits for a restart when `restart` says so.
pub(super) fn apply_plan(rt: &mut Runtime<App>, restart: bool) -> StepId {
    press_save(rt);
    let Request::Plan { id, .. } = saving(rt) else {
        panic!("the plan comes first");
    };
    // The plan of a computer whose own check guards its settings.
    let mut plan = plan();
    plan.unstamped = false;
    plan.tightening_only = false;
    for transition in &mut plan.transitions {
        transition.waits_for_daemon_restart = restart;
    }
    reply(rt, Answer::Planned(id, PlanAnswer::Plan(Box::new(plan))));
    let Request::Check { id, .. } = saving(rt) else {
        panic!("the check read follows the plan");
    };
    let same = wire::decoded(&sample(PAGE_CHANGE));
    reply(rt, Answer::Checked(id, Ok(same)));
    let Request::Apply { id, .. } = saving(rt) else {
        panic!("the apply follows the check read");
    };
    id
}

#[test]
fn the_bar_lists_what_the_draft_changes_and_discard_empties_it_in_every_window() {
    let mut rt = read();
    open_b(&mut rt, routing_module());
    assert_eq!(head(&rt), None);
    press_never(&mut rt, FIRST);
    assert_eq!(head(&rt).as_deref(), Some(words::NOT_SAVED_YET));
    assert_eq!(buttons(&rt), [(DISCARD, true), (SAVE, false)]);
    answer(&mut rt, &sample(PAGE_CHANGE));
    assert_eq!(buttons(&rt), [(DISCARD, true), (SAVE, true)]);
    let effect = [
        "Delegated work",
        "Claude Opus 5.6 344 jobs",
        "Claude Opus 5.6 28 jobs",
        "1 rule for models changes.",
    ];
    for line in effect {
        assert!(says(&rt, line), "{line}");
    }
    let warning = words::warning(
        &wire::decoded(&sample(PAGE_CHANGE)),
        &Names::of(&wire::decoded(&sample(PAGE_CHANGE))),
        &wire::decoded(&sample(PAGE_CHANGE))
            .changes
            .unwrap()
            .warnings[0],
    );
    assert!(warning.line().contains("3.3%"));
    assert!(says(&rt, &warning.line()));

    // Advanced has its own foot.
    show_tab(&mut rt, Tab::Advanced);
    assert_eq!(head(&rt), None);
    show_tab(&mut rt, Tab::Simulation);
    assert_eq!(head(&rt).as_deref(), Some(words::NOT_SAVED_YET));
    let discard = part(&rt, DISCARD);
    click_on(&mut rt, &discard);
    assert!(!holds(&rt));
    assert_eq!(head(&rt), None);
    assert_eq!(
        asked(&mut rt),
        Vec::<Value>::new(),
        "the saved page is held"
    );
}

/// More than four tasks fold, until the person asks for all of them.
#[test]
fn a_long_list_of_tasks_folds() {
    let mut rt = read();
    press_never(&mut rt, FIRST);
    let mut page = sample(PAGE_CHANGE);
    let one = page["changes"]["tasks"][0].clone();
    let ids = ["a", "b", "c", "d", "e", "f"];
    page["changes"]["tasks"] = ids
        .iter()
        .map(|id| {
            let mut task = one.clone();
            task["id"] = json!(id);
            task
        })
        .collect();
    answer(&mut rt, &page);
    assert!(says(&rt, "d") && !says(&rt, "e"));
    let all = part(&rt, super::super::bar::SHOW_ALL);
    click_on(&mut rt, &all);
    assert!(says(&rt, "f") && !draws(&rt, &all));
}

/// Each state in which only some of the bar's buttons go on from here.
#[test]
fn the_bar_says_what_keeps_the_page_from_taking_changes() {
    // The settings changed under the draft.
    let mut rt = drafted();
    press_best_effort(&mut rt);
    fail(&mut rt, wire::changed_settings());
    assert_eq!(head(&rt).as_deref(), Some(words::STALE));
    assert_eq!(buttons(&rt), [(DISCARD, true)]);
    let discard = part(&rt, DISCARD);
    click_on(&mut rt, &discard);
    assert_eq!(head(&rt).as_deref(), Some(words::READING));
    fail(&mut rt, Failure::Unreachable);
    assert_eq!(head(&rt).as_deref(), Some(words::READ_FAILED));
    assert_eq!(buttons(&rt), [("again", true)]);
    let again = part(&rt, "again");
    click_on(&mut rt, &again);
    assert_eq!(asked(&mut rt).len(), 1);

    // A change couldn't be worked out.
    let mut rt = drafted();
    press_best_effort(&mut rt);
    fail(&mut rt, Failure::Unreachable);
    assert_eq!(head(&rt).as_deref(), Some(words::CHANGE_FAILED));
    assert_eq!(buttons(&rt), [("again", true), (DISCARD, true)]);

    // A press was dropped with nothing drafted.
    let mut rt = read();
    press_never(&mut rt, FIRST);
    fail(&mut rt, wire::changed_settings());
    assert_eq!(head(&rt).as_deref(), Some(words::PRESS_DROPPED));
    assert_eq!(buttons(&rt), []);

    // The effect isn't known.
    let mut rt = read();
    press_never(&mut rt, FIRST);
    let mut page = sample(PAGE_CHANGE);
    page["changes"]["complete"] = json!(false);
    page["changes"]["unknown"] = json!(["price_unknown"]);
    answer(&mut rt, &page);
    assert_eq!(buttons(&rt), [(DISCARD, true), (SAVE, false)]);
    let why = "A price is missing, so the effect isn’t known.";
    assert!(says(&rt, why));

    // An edit made elsewhere can't be saved from here.
    let mut rt = read();
    press_never(&mut rt, FIRST);
    let mut page = sample(PAGE_CHANGE);
    page["changes"]["other"] = json!([{"path": "/runners"}]);
    answer(&mut rt, &page);
    assert_eq!(buttons(&rt), [(DISCARD, true), (SAVE, false)]);
    assert!(says(&rt, words::SAVE_IN_ADVANCED));
}

pub(super) fn press_best_effort(rt: &mut Runtime<App>) {
    rt.update(|s, _| assert!(presses::press(s, FIRST, &wire::best_effort(), By::Press)));
    settle(rt, 3);
}

/// Routing is uninstalled with a change held while every window is elsewhere.
/// The draft still has an entry, even from a project's scope, until Discard.
#[test]
fn a_draft_is_kept_and_found_again_while_routing_is_away() {
    let mut rt = drafted();
    in_window(&mut rt, FIRST, |s, tx| {
        let pane = settings_pane(s, FIRST).unwrap();
        go(s, pane, Page::Appearance, tx);
        select_level(s, pane, Level::Project("P".into()), tx);
    });
    routing_serves(&mut rt, false);
    rt.update(|s, _| s.data.health.set_roster(Ok(Vec::new())));
    let listed = |rt: &Runtime<App>| {
        nav_pages(&rt.state)
            .iter()
            .any(|item| item.page == routing_module())
    };
    assert!(listed(&rt));
    in_window(&mut rt, FIRST, |s, tx| {
        let pane = settings_pane(s, FIRST).unwrap();
        go(s, pane, routing_module(), tx);
    });
    assert_eq!(shown(&rt.state, FIRST), Some(Tab::Tasks));
    assert_eq!(head(&rt).as_deref(), Some(words::CANT_TAKE_CHANGES));
    assert_eq!(buttons(&rt), [(DISCARD, true)]);
    rt.update(|s, _| assert!(!presses::press(s, FIRST, &wire::best_effort(), By::Press)));
    let discard = part(&rt, DISCARD);
    click_on(&mut rt, &discard);
    assert!(!holds(&rt) && !listed(&rt));
    assert_eq!(shown(&rt.state, FIRST), None);
    assert!(says(&rt, rules::MODULE_GONE));
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
}

#[test]
fn a_press_the_gate_refuses_saves_nothing() {
    let mut rt = drafted();
    rt.update(|s, _| {
        let now = crate::gate::now(s);
        *s.windows.first_mut().gate = Gate::just_activated(now);
    });
    crate::gate::take_authorized();
    press_save(&mut rt);
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
    assert_eq!(crate::gate::take_authorized(), []);
    assert_eq!(buttons(&rt), [(DISCARD, true), (SAVE, true)]);
}

/// The pointer goes down on Save changes, a press changes the draft, and
/// the pointer comes up over the button for the other edits.
#[test]
fn a_press_held_while_the_edits_change_saves_nothing() {
    let mut rt = drafted();
    crate::gate::take_attempted();
    let [x, y, w, h] = rect_of(&rt, &part(&rt, SAVE)).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    press_best_effort(&mut rt);
    let mut page = sample(PAGE_CHANGE);
    page["edits"][0]["set"] = json!(2000);
    answer(&mut rt, &page);
    assert_eq!(buttons(&rt), [(DISCARD, true), (SAVE, true)]);
    let [left, top, w, h] = rect_of(&rt, &part(&rt, SAVE)).unwrap();
    assert!(x > left && x < left + w && y > top && y < top + h);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(asked(&mut rt), Vec::<Value>::new());
    assert_eq!(crate::gate::take_attempted(), []);
}

/// One press is one operation at the gate, for exactly the edits shown.
/// While its save runs nothing else on the bar takes a press.
#[test]
fn save_changes_is_one_operation_for_exactly_the_edits_shown() {
    let mut rt = drafted();
    crate::gate::take_authorized();
    let operation = presses::save_operation(&rt.state.data).unwrap();
    let save = part(&rt, SAVE);
    rt.update(move |_, tx| tx.focus(save, true));
    settle(&mut rt, 2);
    rt.repeat_key(KeyEvent::from(Key::Enter));
    settle(&mut rt, 3);
    assert_eq!(
        asked(&mut rt),
        Vec::<Value>::new(),
        "a held key saves nothing"
    );
    push(&mut rt, Key::Enter);
    let Request::Plan { edits, .. } = saving(&mut rt) else {
        panic!("the plan comes first");
    };
    assert_eq!(edits.len(), 2);
    assert_eq!(crate::gate::take_authorized(), [operation]);
    assert_eq!(head(&rt).as_deref(), Some(words::SAVING));
    assert_eq!(buttons(&rt), [(DISCARD, false), (SAVE, false)]);
    push(&mut rt, Key::Enter);
    assert_eq!(crate::gate::take_authorized(), []);
}

/// The words of a save that ended well are said once and stand in every
/// window until a press on one of the four tabs.
#[test]
fn saved_is_said_once_and_stands_until_the_next_press() {
    let mut rt = drafted();
    open_b(&mut rt, routing_module());
    let id = apply(&mut rt);
    let waiting = alfonso_core::panes::settings::safety::waiting();
    assert_eq!(head(&rt).as_deref(), Some(waiting));
    assert_eq!(buttons(&rt), [(DISCARD, false), (SAVE, false)]);
    reply(&mut rt, Answer::Applied(id, ApplyAnswer::Applied));
    let spoken = |rt: &Runtime<App>| {
        let said = &rt.state.panes.settings.routing_spoken;
        said.iter()
            .map(|(_, words)| words.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(spoken(&rt), [words::SAVED]);
    assert_eq!(head(&rt).as_deref(), Some(words::SAVED));
    assert_eq!(buttons(&rt), []);
    assert!(
        !says(&rt, "Claude Opus 5.6 28 jobs"),
        "nothing waits to be saved"
    );

    // The read that follows fails. Trying again keeps the words.
    fail(&mut rt, Failure::Unreachable);
    assert_eq!(head(&rt).as_deref(), Some(words::SAVED));
    assert!(says(&rt, words::READ_FAILED));
    let again = part(&rt, "again");
    click_on(&mut rt, &again);
    answer(&mut rt, &wire::with(PAGE, "/base", wire::newer_base()));

    // Leaving the page in B, or going to Advanced here, isn't a press on it.
    in_window(&mut rt, B, |s, tx| {
        let pane = settings_pane(s, B).unwrap();
        go(s, pane, Page::Appearance, tx);
    });
    show_tab(&mut rt, Tab::Advanced);
    show_tab(&mut rt, Tab::Tasks);
    assert_eq!(head(&rt).as_deref(), Some(words::SAVED));
    let task = part(&rt, &tasks::task_part(DELEGATED));
    let card = task.clone();
    rt.update(move |_, tx| tx.scroll_into_view(card));
    settle(&mut rt, 3);
    click_on(&mut rt, &task);
    assert_eq!(head(&rt), None);
    assert_eq!(spoken(&rt), [words::SAVED]);
}

/// The page closes with the apply still out. That the settings were saved
/// is said all the same.
#[test]
fn saved_is_said_also_when_the_page_has_gone() {
    let mut rt = drafted();
    let id = apply(&mut rt);
    routing_serves(&mut rt, false);
    reply(&mut rt, Answer::Applied(id, ApplyAnswer::Applied));
    assert_eq!(shown(&rt.state, FIRST), None);
    let said = &rt.state.panes.settings.routing_spoken;
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].1, words::SAVED);
}

/// The ends of a save that saved nothing keep the draft and say why. One
/// that can't be told leaves only Discard.
#[test]
fn a_save_that_saved_nothing_says_why() {
    for (answer, says) in [
        (ApplyAnswer::Declined, words::CHECK_DECLINED.to_owned()),
        (
            ApplyAnswer::Refused("The file is locked".into()),
            words::not_saved("The file is locked"),
        ),
    ] {
        let mut rt = drafted();
        let id = apply(&mut rt);
        reply(&mut rt, Answer::Applied(id, answer));
        assert_eq!(head(&rt), Some(says));
        assert!(holds(&rt));
        assert_eq!(buttons(&rt)[0], (DISCARD, true));
        assert_eq!(rt.state.panes.settings.routing_spoken, []);
    }

    let mut rt = drafted();
    apply(&mut rt);
    rt.update(|s, _| {
        connection_changed(&mut s.data, ConnectionState::Dropped);
        *s.data.link = Link::Unavailable("CortexKit is not running.".into());
    });
    settle(&mut rt, 3);
    assert_eq!(head(&rt).as_deref(), Some(words::CANT_TELL));
    assert_eq!(buttons(&rt), [(DISCARD, true)]);
    let discard = part(&rt, DISCARD);
    click_on(&mut rt, &discard);
    assert!(!holds(&rt));
}

/// The page keeps its changes apart from Settings' own. Alfonso doesn't open
/// itself again over them either after CortexKit's service restarted, the
/// question before a restart into a new version names them, and the bar says
/// what Alfonso waits for.
#[test]
fn unsaved_changes_hold_a_restart_until_they_are_discarded_from_the_bar() {
    use crate::module_health::recovery::restarted::tests::holds_until;
    use alfonso_core::app_update::Unfinished;

    let mut rt = drafted();
    assert_eq!(crate::unfinished::list(&rt.state), [Unfinished::Settings]);
    holds_until(&mut rt, Unfinished::Settings, |rt| {
        let waits = alfonso_core::service_restart::DISCARD_FIRST;
        assert_eq!(head(rt).as_deref(), Some(waits));
        assert_eq!(buttons(rt), [(DISCARD, true), (SAVE, false)]);
        assert!(crate::unfinished::in_a_bar(&rt.state, FIRST));
        let discard = part(rt, DISCARD);
        click_on(rt, &discard);
        assert!(!holds(rt));
    });
}
