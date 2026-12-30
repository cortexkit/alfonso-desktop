//! The times of running calls and of a chat's turn, and what a wait waits for, in a
//! window: in the chat's rows, in a step's card and on the calls' own pages.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use rune::Runtime;
use rune::accesskit::Action;
use serde_json::json;

use super::*;
use crate::chat::levels::Level;
use crate::chat::scenes::running_call::{
    BASH, BEGAN, STEP, WAIT, WAITED_FOR, before, chat, page, step,
};
use crate::chat::served::{Served, call};
use crate::screen_tests::kept_rows::List;
use crate::screen_tests::{quiet_motion, rect_of, settle, window_of};
use crate::views::Component;
use alfonso_core::model::AgentState;
use alfonso_core::panes::call_dialog::CallRef;
use alfonso_core::wire::consent::{AnswerDelivery, AnswerRequest, Answered};
use subc_client_rs::AppConfirmScreenReaderOutcome;

/// When the turn began that the two calls belong to.
const TURN: i64 = BEGAN - 120_000;

struct Desk {
    rt: Runtime<App>,
    clock: Rc<Cell<i64>>,
    agent: String,
    served: Served,
}

impl Desk {
    /// The chat of the first Fonso alone in a window, `after` its two calls began.
    fn new(level: Level, after: i64) -> Self {
        Self::on(level, after, &page(None), TURN)
    }

    /// The same with `page` for its chat, whose turn began at `turn`.
    fn on(level: Level, after: i64, page: &serde_json::Value, turn: i64) -> Self {
        let mut rt = window_of((1180., 800.));
        rt.check_live_only(false);
        let clock = Rc::new(Cell::new(BEGAN + after));
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        let mut served = None;
        rt.update(|s, _| {
            s.test_clock = Some(clock.clone());
            s.chats.remove(&agent);
            s.show_pane_alone(agent.clone(), Component::Chat);
            served = Some(Served::new(s, &agent, &chat(), page));
            let mut agents = s.model.agents.iter_mut();
            if let Some(fonso) = agents.find(|fonso| fonso.id == agent) {
                (fonso.state, fonso.since) = (AgentState::Working, turn);
            }
            s.chat_pick(crate::state::FIRST, &agent, level);
        });
        settle(&mut rt, 8);
        let served = served.unwrap();
        Self {
            rt,
            clock,
            agent,
            served,
        }
    }

    /// Lets the clock go on to `after` the calls began.
    fn at(&mut self, after: i64) {
        self.clock.set(BEGAN + after);
        settle(&mut self.rt, 3);
    }

    fn ends(&mut self, took: i64) {
        self.clock.set(BEGAN + took);
        let served = &mut self.served;
        self.rt.update(|s, _| {
            served.stores(s, &[step(Some(took))]);
        });
        settle(&mut self.rt, 8);
    }

    /// Where each text that reads `words` stands inside the element `key`.
    fn places(&self, key: &str, words: &str) -> Vec<[f32; 4]> {
        let elements = self.rt.elements();
        let within = elements
            .iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting);
        let within = within.unwrap_or_else(|| panic!("{key} isn't drawn"));
        let path = format!("{}/", within.path);
        elements
            .iter()
            .filter(|element| element.path.starts_with(&path) && !element.exiting)
            .filter(|element| element.text.as_deref() == Some(words))
            .map(|element| element.rect)
            .collect()
    }

    fn reads(&self, key: &str, words: &str) -> bool {
        !self.places(key, words).is_empty()
    }

    fn change_due(&self) -> Option<i64> {
        let due = self.rt.state.running_change(self.clock.get());
        due.map(|due| due.as_millis() as i64)
    }

    fn opens_page(&mut self, key: &str) {
        let call = CallRef::Key {
            key: key.into(),
            message: None,
        };
        self.rt.update(|s, tx| {
            assert!(crate::dialog::call::reopen(s, &chat(), &call, tx));
        });
        settle(&mut self.rt, 8);
    }

    fn opens_step(&mut self) {
        let (window, name) = (crate::state::FIRST, "Clio".to_owned());
        self.rt.update(|s, _| {
            crate::dialog::step::stage(s, window, 2, chat(), STEP.into(), name);
        });
        settle(&mut self.rt, 8);
    }
}

fn row(key: &str) -> String {
    format!("row-{}", call(STEP, key))
}

const DIALOG: &str = "dialog-levels";

#[test]
fn a_running_call_says_for_how_long_from_its_third_second_on() {
    // With a column for the times, the number stands in it, and otherwise after
    // the turning ring that says the call runs.
    for level in [Level::Everything, Level::Work] {
        let mut desk = Desk::new(level, 2_000);
        let bash = row(BASH);
        let holds = |desk: &Desk| {
            let elements = desk.rt.elements();
            let path = elements.iter().find(|it| it.key.as_deref() == Some(&*bash));
            let path = format!("{}/", path.expect("the row is drawn").path);
            let inside = elements.iter().filter(|it| it.path.starts_with(&path));
            let words = inside.filter_map(|it| it.text.as_deref().map(str::to_owned));
            words
                .filter(|words| words.ends_with(" s"))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            holds(&desk),
            [""; 0],
            "a call of 2 s shows a number at {level:?}"
        );
        desk.at(12_400);
        assert_eq!(holds(&desk), ["12 s"], "{level:?}");
        assert!(desk.reads(&row(WAIT), "12 s"), "so does the wait");
        desk.at(2_465_000);
        assert!(desk.reads(&bash, "41 m 05 s"), "{level:?}");
    }
}

#[test]
fn a_call_that_ends_sooner_never_shows_a_number() {
    let mut desk = Desk::new(Level::Everything, 1_000);
    desk.at(2_900);
    assert!(!desk.reads(&row(BASH), "2 s"));
    desk.ends(2_900);
    assert!(desk.reads(&row(BASH), "2.9 s"), "the time it took");
}

#[test]
fn the_finished_time_stands_where_the_number_stood_and_nothing_moves() {
    let mut desk = Desk::new(Level::Everything, 12_000);
    let (bash, title) = (row(BASH), "Checking the order page in three browsers");
    let [counted] = desk.places(&bash, "12 s")[..] else {
        panic!("one number");
    };
    let before = (rect_of(&desk.rt, &bash), desk.places(&bash, title));
    desk.ends(12_000);
    let [took] = desk.places(&bash, "12 s")[..] else {
        panic!("one time");
    };
    assert_eq!(took, counted);
    let after = (rect_of(&desk.rt, &bash), desk.places(&bash, title));
    assert_eq!(after, before);
    let s = &desk.rt.state;
    let counts = s.running_in_sight(s.windows.first_id());
    assert_eq!(
        counts,
        [TURN],
        "the calls count no more, and the turn goes on"
    );
}

#[test]
fn a_second_that_passes_builds_nothing_again() {
    type Opens = fn(&mut Desk);
    let looks: [(&str, Opens); 4] = [
        ("rows", |_| {}),
        ("the call's page", |desk| desk.opens_page(BASH)),
        ("the wait's page", |desk| desk.opens_page(WAIT)),
        ("the step", Desk::opens_step),
    ];
    for (what, opens) in looks {
        let mut desk = Desk::new(Level::Work, 12_000);
        opens(&mut desk);
        settle(&mut desk.rt, 60);
        let built = |desk: &Desk| (List::Chat.count(), desk.rt.stats.commits);
        let before = built(&desk);
        for second in 13..20 {
            desk.at(second * 1_000);
            assert!(desk.reads(&row(BASH), &format!("{second} s")), "{what}");
        }
        assert_eq!(built(&desk), before, "{what}: rows and views built");
    }
}

#[test]
fn a_page_and_a_step_say_the_same_time_as_the_row() {
    let mut desk = Desk::new(Level::Work, 1_000);
    desk.opens_page(BASH);
    assert!(desk.reads(DIALOG, "Running"), "until a number says more");
    desk.at(12_900);
    assert!(desk.reads(DIALOG, "12 s") && desk.reads(&row(BASH), "12 s"));
    let elements = desk.rt.elements();
    let texts = elements.iter().filter_map(|it| it.text.as_deref());
    let times = texts.filter(|text| *text == "12 s").count();
    assert_eq!(times, 3, "both rows say it, and the page says it once");
    desk.at(3_905_000);
    assert!(desk.reads(DIALOG, "1 h 05 m") && desk.reads(&row(BASH), "1 h 05 m"));
    desk.ends(3_905_000);
    assert!(desk.reads(DIALOG, "took 1 h 05 m"));

    let mut desk = Desk::new(Level::Work, 1_000);
    desk.opens_step();
    assert_eq!(
        desk.places(DIALOG, "\u{2014}").len(),
        2,
        "one for each call"
    );
    desk.at(12_900);
    assert_eq!(desk.places(DIALOG, "12 s").len(), 2);
    assert!(desk.reads(DIALOG, WAITED_FOR), "what the wait waits for");
}

/// The call that began the command comes with an older part of the chat, and
/// the wait's row changes where it stands.
#[test]
fn a_wait_is_named_once_the_command_is_known() {
    let mut desk = Desk::new(Level::Work, 12_000);
    let [asks, begins] = before();
    let alone = json!({"messages": [asks, step(None)], "activity": "busy",
        "lastRun": {"runId": "r1", "state": "active"}});
    let served = &mut desk.served;
    desk.rt.update(|s, _| served.is_now(s, &alone));
    settle(&mut desk.rt, 8);
    let (wait, task) = (row(WAIT), "bash-2f9c41d07be3a123");
    assert!(desk.reads(&wait, task) && !desk.reads(&wait, WAITED_FOR));

    let served = &mut desk.served;
    desk.rt.update(|s, _| served.stores(s, &[begins]));
    settle(&mut desk.rt, 8);
    assert!(desk.reads(&wait, WAITED_FOR) && !desk.reads(&wait, task));
    assert!(desk.reads(&wait, "Wait for a background command"));
    desk.opens_page(WAIT);
    assert!(desk.reads(DIALOG, WAITED_FOR), "its page is named so, too");
}

#[test]
fn a_window_wakes_for_a_number_only_while_it_shows_one() {
    let mut desk = Desk::new(Level::Work, 12_400);
    desk.rt
        .update(|s, _| s.windows.first_mut().on_screen = true);
    assert_eq!(desk.change_due(), Some(600), "the next second");
    desk.at(3_700_000);
    assert_eq!(desk.change_due(), Some(20_000), "the next minute");

    // Minimised, or behind other windows.
    desk.rt
        .update(|s, _| s.windows.first_mut().on_screen = false);
    assert_eq!(desk.rt.state.running_change(desk.clock.get()), None);
    desk.rt.set_live_visible(false);
    desk.at(3_705_000);
    assert_eq!(desk.change_due(), None);
    // Its first frame after that has the right number.
    desk.clock.set(BEGAN + 3_905_000);
    desk.rt.set_live_visible(true);
    desk.rt.frame(1. / 60.);
    assert!(desk.reads(&row(BASH), "1 h 05 m"));
    assert_eq!(desk.change_due(), Some(55_000));

    // A level that shows no call, and a page over the chat that does.
    let agent = desk.agent.clone();
    desk.rt
        .update(|s, _| s.chat_pick(crate::state::FIRST, &agent, Level::Conversation));
    settle(&mut desk.rt, 8);
    assert_eq!(desk.change_due(), None);
    desk.opens_page(WAIT);
    assert_eq!(desk.change_due(), Some(55_000));
    desk.rt.update(|s, tx| {
        crate::dialog::close(s, tx);
    });
    settle(&mut desk.rt, 8);
    assert_eq!(desk.change_due(), None);
}

/// The model thinks and sends nothing: no call runs, and nothing comes in.
fn silent() -> serde_json::Value {
    let [asks, _] = before();
    json!({"messages": [asks], "activity": "busy",
        "lastRun": {"runId": "r1", "state": "active"}})
}

fn feedback_desk() -> (Desk, crate::source::screen_reader::Recorder) {
    let mut desk = Desk::on(Level::Everything, 180, &page(None), BEGAN);
    let recorder = crate::source::screen_reader::Recorder::new(8);
    desk.rt.update(|s, tx| {
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 2,
            ready: 2,
        };
        s.data.sign_ins_transport_epoch = Some(8);
        crate::gate::focus(s, true, tx);
    });
    desk.rt.frame(0.6);
    (desk, recorder)
}

fn file_permission(desk: &mut Desk) {
    use alfonso_core::wire::consent::{self, Update};
    let agent = desk.agent.clone();
    desk.rt.update(|s, _| {
        let mut card = consent::card(&json!({
            "elicitationId":"example", "state":"pending", "kind":"consent",
            "title":"Allow access", "prompt":"Review this site.",
            "subject":{"headAgentId":agent, "agentId":"worker", "viaWorker":true},
            "target":{"kind":"website", "label":"console.example.org"},
            "requesterLabel":"reserved:cerebellum", "createdAtMs":s.model.now,
            "urgency":"high", "onExpiry":"deny", "default":"deny",
            "options":[{"id":"allow_30m","label":"Allow for 30 minutes","effect":"grant"},
                       {"id":"deny","label":"Don’t allow","effect":"decline"}]
        }))
        .unwrap();
        card.expires_at = Some(s.app_clock_ms() + 600_000);
        s.data.apply_approval(Update::All(vec![card]));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    settle(&mut desk.rt, 5);
}

fn reader_press(desk: &mut Desk, key: &str) {
    assert!(
        desk.rt.accessibility_action(key, Action::Click, None),
        "missing {key}"
    );
    settle(&mut desk.rt, 3);
}

fn approval_opener(desk: &Desk) -> String {
    let pane = desk.rt.state.shown_chat_panes(crate::state::FIRST)[0].0;
    let review = desk
        .rt
        .state
        .agent_model(&desk.agent)
        .approval_header()
        .unwrap()
        .review;
    crate::chat::approval::key(pane, &review)
}

fn speech(desk: &Desk) -> &[String] {
    &desk
        .rt
        .state
        .screen_reader
        .recorded
        .as_ref()
        .unwrap()
        .announced
}

fn assert_focus_within(desk: &mut Desk, key: &str) {
    let mut within = false;
    desk.rt.update(|_, tx| within = tx.focus_within(key));
    assert!(
        within,
        "expected focus at {key}; focused elements: {:?}",
        desk.rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.focused)
            .map(|e| (e.key, e.label))
            .collect::<Vec<_>>()
    );
}

type ApprovalWire = Rc<RefCell<Vec<Arc<AnswerRequest>>>>;

fn approval_waiting_for_confirmation(allow: bool) -> (Desk, ApprovalWire) {
    let (mut desk, recorder) = feedback_desk();
    let sent = ApprovalWire::default();
    let wire = sent.clone();
    desk.rt.update(|s, _| {
        s.model.source = alfonso_core::model::Source::Live;
        s.screen_reader.recorded = Some(recorder);
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            wire.borrow_mut().push(request.clone());
            None
        }));
    });
    file_permission(&mut desk);
    let opener = approval_opener(&desk);
    assert!(desk.rt.accessibility_action(&opener, Action::Focus, None));
    reader_press(&mut desk, &opener);
    let option = if allow { "option-1" } else { "option-2" };
    reader_press(&mut desk, option);
    assert!(sent.borrow().is_empty());
    assert!(
        desk.rt
            .state
            .screen_reader
            .recorded
            .as_ref()
            .unwrap()
            .asks
            .is_empty()
    );
    if !allow {
        assert!(
            speech(&desk)
                .iter()
                .any(|line| line == "Press again to answer")
        );
    }
    reader_press(&mut desk, option);
    assert!(sent.borrow().is_empty());
    (desk, sent)
}

fn confirm_approval(desk: &mut Desk, change_round: bool) {
    desk.rt.update(|s, _| {
        let now = crate::gate::now(s);
        let asks = &mut s.screen_reader.recorded.as_mut().unwrap().asks;
        assert_eq!(asks.len(), 1);
        assert!(asks[0].answer(
            AppConfirmScreenReaderOutcome::Confirmed { window_ms: 0 },
            now
        ));
        if change_round {
            s.data.approvals.cards.get_mut("example").unwrap().round += 1;
        }
    });
    settle(&mut desk.rt, 4);
}

fn take_approval(desk: &mut Desk, sent: &ApprovalWire, result: AnswerDelivery) {
    let sent = sent.borrow();
    assert_eq!(sent.len(), 1);
    let request = sent[0].clone();
    assert_eq!(request.choice(), "deny");
    desk.rt.update(|s, _| {
        s.data
            .approval_replies
            .push(crate::source::ApprovalReply { request, result });
    });
    settle(&mut desk.rt, 5);
}

#[test]
fn screen_reader_feedback_announces_new_permission_once_without_moving_focus() {
    let (mut desk, recorder) = feedback_desk();
    let pane = desk.rt.state.shown_chat_panes(crate::state::FIRST)[0].0;
    let chat_key = crate::holder::pane_key(pane);
    desk.rt
        .update(|s, _| s.screen_reader.recorded = Some(recorder));
    assert!(desk.rt.accessibility_action(&chat_key, Action::Focus, None));
    settle(&mut desk.rt, 3);
    file_permission(&mut desk);
    let name = desk.rt.state.model.agent(&desk.agent).unwrap().name.clone();
    desk.at(72_000);
    desk.at(99_000);
    assert_focus_within(&mut desk, &chat_key);
    let agent = desk.agent.clone();
    desk.rt
        .update(|s, _| s.show_pane_alone(agent, Component::Chat));
    settle(&mut desk.rt, 3);
    assert_eq!(
        speech(&desk),
        [format!(
            "{name}: approval needed. {} opens it.",
            crate::approvals_shortcut_label()
        )]
    );
}

#[test]
fn screen_reader_can_tab_between_the_chat_message_and_review() {
    let (mut desk, recorder) = feedback_desk();
    desk.rt.update(|s, _| {
        s.model.source = alfonso_core::model::Source::Live;
        s.screen_reader.recorded = Some(recorder);
    });
    file_permission(&mut desk);
    let pane = desk.rt.state.shown_chat_panes(crate::state::FIRST)[0].0;
    let message = crate::chat::composer::words_key(pane, &desk.agent);
    let review = approval_opener(&desk);
    assert!(desk.rt.accessibility_action(&review, Action::Focus, None));
    settle(&mut desk.rt, 2);
    assert_focus_within(&mut desk, &review);
    desk.rt.key(rune::KeyEvent {
        key: rune::Key::Tab,
        mods: rune::Mods::default(),
    });
    settle(&mut desk.rt, 2);
    assert_focus_within(&mut desk, &message);
    let field = desk.rt.accessibility_tree().focus;
    desk.rt.key(rune::KeyEvent {
        key: rune::Key::Tab,
        mods: rune::Mods {
            shift: true,
            ..Default::default()
        },
    });
    settle(&mut desk.rt, 2);
    assert_focus_within(&mut desk, &review);
    desk.rt.key(rune::KeyEvent {
        key: rune::Key::Tab,
        mods: rune::Mods::default(),
    });
    settle(&mut desk.rt, 2);
    assert_focus_within(&mut desk, &message);
    assert_eq!(desk.rt.accessibility_tree().focus, field);
}

#[test]
fn screen_reader_feedback_confirmation_finishes_both_answers() {
    for (allow, changed) in [(false, false), (true, false), (false, true)] {
        let (mut desk, sent) = approval_waiting_for_confirmation(allow);
        confirm_approval(&mut desk, changed);
        assert_eq!(sent.borrow().len(), usize::from(!changed));
        if !changed {
            assert_eq!(
                sent.borrow()[0].choice(),
                if allow { "allow_30m" } else { "deny" }
            );
        }
        if changed {
            assert!(
                speech(&desk)
                    .iter()
                    .any(|line| line == "This request changed. Read it again.")
            );
        }
    }
}

#[test]
fn screen_reader_feedback_reports_only_the_answer_the_service_confirmed() {
    for (reply, words) in [
        (
            AnswerDelivery::Settled(Answered::Taken),
            "Answered: Don’t allow.",
        ),
        (
            AnswerDelivery::Uncertain("lost reply".into()),
            "Alfonso can’t tell whether your answer arrived",
        ),
    ] {
        let (mut desk, sent) = approval_waiting_for_confirmation(false);
        confirm_approval(&mut desk, false);
        assert!(!speech(&desk).iter().any(|line| line == words));
        take_approval(&mut desk, &sent, reply);
        assert_eq!(
            speech(&desk).iter().filter(|line| *line == words).count(),
            1
        );
    }
}

#[test]
fn screen_reader_feedback_focus_returns_to_the_chat_after_its_approval_closes() {
    let (mut desk, sent) = approval_waiting_for_confirmation(false);
    confirm_approval(&mut desk, false);
    take_approval(&mut desk, &sent, AnswerDelivery::Settled(Answered::Taken));
    let pane = desk.rt.state.shown_chat_panes(crate::state::FIRST)[0].0;
    let box_key = crate::chat::composer::words_key(pane, &desk.agent);
    assert_focus_within(&mut desk, &box_key);
}

#[test]
fn the_time_beside_working_goes_on_while_the_model_is_silent() {
    for level in [Level::Everything, Level::Work, Level::Activity] {
        let mut desk = Desk::on(level, 1_000, &silent(), BEGAN);
        settle(&mut desk.rt, 60);
        assert!(desk.reads("now", "Working"), "{level:?}");
        assert!(!desk.reads("now", "1 s"), "a number that would only flash");
        let built = |desk: &Desk| (List::Chat.count(), desk.rt.stats.commits);
        let before = built(&desk);
        for (after, words) in [
            (3_000, "3 s"),
            (4_000, "4 s"),
            (41_300, "41 s"),
            (75_000, "1 m 15 s"),
        ] {
            desk.at(after);
            assert!(desk.reads("now", words), "{words} at {level:?}");
        }
        assert_eq!(built(&desk), before, "rows and views built at {level:?}");
    }
}

#[test]
fn a_window_wakes_every_second_for_a_turn_in_sight_and_for_no_other() {
    let mut desk = Desk::on(Level::Work, 41_300, &silent(), BEGAN);
    // The ring that turns beside "Working" asks for frames of its own.
    quiet_motion(&mut desk.rt);
    let wakes = |desk: &mut Desk| {
        // The scroll bar of a pane that came goes after a while.
        desk.rt.frame(2.);
        settle(&mut desk.rt, 60);
        let clock = desk.rt.clock();
        let mut wakes = Vec::new();
        // The clock of the window goes on with the one that the words go by.
        while let Some(at) = desk.rt.wake_deadline().filter(|at| *at < clock + 3.5) {
            let passes = (at - desk.rt.clock()).max(0.);
            let now = desk.clock.get() + (passes * 1_000.).round() as i64;
            desk.clock.set(now);
            desk.rt.frame(passes);
            wakes.push(((at - clock) * 1_000.) as i64);
            assert!(wakes.len() < 20, "the window never rests: {wakes:?}");
        }
        wakes
    };
    let woke = wakes(&mut desk);
    assert!((3..=4).contains(&woke.len()), "once a second: {woke:?}");

    desk.rt.set_live_visible(false);
    let woke = wakes(&mut desk);
    assert_eq!(woke, [0; 0], "a hidden window rests");
    desk.rt.set_live_visible(true);
    desk.rt.frame(1. / 60.);
    assert!(!wakes(&mut desk).is_empty(), "it goes on");

    // Another page over the chat, and the end of the turn.
    let agent = desk.agent.clone();
    desk.rt
        .update(|s, _| s.show_pane_alone(agent.clone(), Component::Board));
    assert_eq!(wakes(&mut desk), [0; 0], "no chat is in sight");
    desk.rt
        .update(|s, _| s.show_pane_alone(agent, Component::Chat));
    assert!(!wakes(&mut desk).is_empty());
    let [asks, _] = before();
    let served = &mut desk.served;
    let ended = json!({"messages": [asks], "activity": "idle",
        "lastRun": {"runId": "r1", "state": "completed"}});
    desk.rt.update(|s, _| served.is_now(s, &ended));
    assert_eq!(wakes(&mut desk), [0; 0], "the turn is over");
}

#[test]
fn a_time_that_nothing_holds_goes_and_the_others_count_on() {
    let calls = |from: i64| ((from, Says::After("")), LiveText::new(""));
    let mut running = RunningCalls::default();
    running
        .texts
        .get_mut()
        .extend([calls(BEGAN), calls(BEGAN + 1)]);
    let held = running.texts.get_mut()[&(BEGAN, Says::After(""))].clone();
    running.write(BEGAN + 12_000);
    assert_eq!(&*held.get(), "12 s");
    let left: Vec<Counts> = running.texts.get_mut().keys().copied().collect();
    assert_eq!(left, [(BEGAN, Says::After(""))]);
    drop(held);
    running.write(BEGAN + 13_000);
    assert!(running.texts.get_mut().is_empty());
}
