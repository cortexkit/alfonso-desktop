//! The times of running calls, and what a wait waits for, in a window: in the
//! chat's rows, in a step's card and on the calls' own pages.

use std::cell::Cell;
use std::rc::Rc;

use rune::Runtime;
use serde_json::json;

use super::*;
use crate::chat::levels::Level;
use crate::chat::scenes::running_call::{
    BASH, BEGAN, STEP, WAIT, WAITED_FOR, before, chat, page, step,
};
use crate::chat::served::{Served, call};
use crate::screen_tests::kept_rows::List;
use crate::screen_tests::{rect_of, settle, window_of};
use crate::views::Component;
use alfonso_core::panes::call_dialog::CallRef;

struct Desk {
    rt: Runtime<App>,
    clock: Rc<Cell<i64>>,
    agent: String,
    served: Served,
}

impl Desk {
    /// The chat of the first Fonso alone in a window, `after` its two calls began.
    fn new(level: Level, after: i64) -> Self {
        let mut rt = window_of((1180., 800.));
        rt.check_live_only(false);
        let clock = Rc::new(Cell::new(BEGAN + after));
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        let mut served = None;
        rt.update(|s, _| {
            s.test_clock = Some(clock.clone());
            s.chats.remove(&agent);
            s.show_pane_alone(agent.clone(), Component::Chat);
            served = Some(Served::new(s, &agent, &chat(), &page(None)));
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
    assert_eq!(desk.change_due(), None, "nothing counts any more");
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
    let times = texts.filter(|text| text.contains("12 s")).count();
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

#[test]
fn a_time_that_nothing_holds_goes_and_the_others_count_on() {
    let calls = |from: i64| ((from, ""), LiveText::new(""));
    let mut running = RunningCalls::default();
    running
        .texts
        .get_mut()
        .extend([calls(BEGAN), calls(BEGAN + 1)]);
    let held = running.texts.get_mut()[&(BEGAN, "")].clone();
    running.write(BEGAN + 12_000);
    assert_eq!(&*held.get(), "12 s");
    let left: Vec<Counts> = running.texts.get_mut().keys().copied().collect();
    assert_eq!(left, [(BEGAN, "")]);
    drop(held);
    running.write(BEGAN + 13_000);
    assert!(running.texts.get_mut().is_empty());
}
