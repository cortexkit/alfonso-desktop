//! The sheet that changes the three personas a computer offers, opened from
//! the form as a person opens it. A test of the sheet itself puts another
//! persona in the draft by the step the list Replace… opens takes
//! ([`saves::choose`]).
//!
//! What is here: what the draft shows and holds, what leaves it unsaved, and
//! the keyboard. `outcomes` covers what a save comes to, `apart` what other
//! windows, the form under the sheet and another link do with it, `replace`
//! the list Replace… opens, `editor` the way from there to the persona editor
//! and back, and `keys` the sheet with no pointer.

use super::super::chat::shown as chat_shown;
use super::choices::{hints, strip};
use super::*;
use crate::dialog::{CLOSE_BUTTON, SURFACE};
use crate::rail::quick_form::{CHANGE, CHANGE_WORDS, missing_words};
use crate::rail::quick_personas::{
    CANCEL, EXPLAINS, LINE, REPLACE_WORDS, RESTORE, SAME, SAVE_WORDS, about_key, problem_words,
    replace_key, replaces_words, row_key,
};
use crate::shown::Shown;
use crate::source::quick_sessions::recorders::{Archive, personas_of};
use crate::source::quick_sessions::saves::{self, Problem, SAVE, Sheet};
use crate::state::Which;

mod apart;
mod editor;
mod keys;
mod outcomes;
mod replace;

pub(in crate::screen_tests::sessions_rail) use editor::serve_editor;

const WEB: &str = "@cortexkit/persona-session-code-web";
const CUSTOM: &str = "@example/session-custom";
const FORK: &str = "@example/session-z-code-fork";
const PRIVATE: &str = "local:persona-private-session@5a2415f826c53a0bd2474d05f515444ade545b7e633701b05832d16ba5fc64fb";
/// The three the recorded save stores, and what they are called.
const RECORDED: [&str; 3] = [CUSTOM, WEB, CODE];
const RECORDED_NAMES: [&str; 3] = ["My code helper", "Code and web", "Code"];
const STARTER_NAMES: [&str; 3] = ["Chat", "Code", "Code and web"];

/// The sheet over window `which`.
fn sheet_in(s: &App, which: impl Which) -> Option<&Sheet> {
    Shown::peek(&s.windows.get(which).dialog)
        .as_ref()
        .and_then(saves::opened)
}

fn sheet(rig: &Rig) -> Option<&Sheet> {
    sheet_in(&rig.rt.state, FIRST)
}

/// The names of the three the sheet shows.
#[track_caller]
fn names(rig: &Rig) -> [String; 3] {
    let rows = sheet(rig).expect("the sheet").rows();
    let names = rows.each_ref().map(|row| row.title.clone());
    for name in &names {
        assert!(drawn_text(&rig.rt, name), "{name:?} is not drawn");
    }
    names
}

/// Whether the control keyed `key` takes a press.
fn takes(rt: &Runtime<App>, key: &str) -> bool {
    element(rt, key).is_some_and(|control| control.focusable && !control.disabled)
}

/// What `recorder` carried as writes since last asked.
fn wrote(recorder: &Recorder) -> Vec<(String, Value)> {
    writes(recorder)
        .into_iter()
        .map(|(method, params, _)| (method, params))
        .collect()
}

/// A save of `three`, as [`wrote`] gives it.
fn stores(three: [&str; 3]) -> (String, Value) {
    (
        "session.set_personas".to_owned(),
        json!({ "personas": three }),
    )
}

/// The three personas `three` as slots in use, with what the recorded read
/// says of each.
fn slots_of(three: [&str; 3]) -> Value {
    let read = personas_of("read-default");
    let candidates = read["result"]["candidates"].as_array().unwrap();
    three
        .map(|selector| {
            let known = candidates
                .iter()
                .find(|candidate| candidate["persona"] == selector)
                .unwrap_or_else(|| panic!("{selector} is recorded"));
            json!({"persona": selector, "title": known["title"], "state": "ready",
                "description": known["description"], "version": known["version"]})
        })
        .to_vec()
        .into()
}

/// The recorded read of a computer whose three are `three`.
fn read_of(three: [&str; 3]) -> Value {
    let mut read = personas_of("read-default");
    read["result"]["slots"] = slots_of(three);
    read
}

/// Studio takes the next save, of `three`, and reads give those from then
/// on.
fn accepts(script: &Script, three: [&str; 3]) {
    script.queue_altered(Archive::Personas, "set-accepted", |reply| {
        reply["result"]["slots"] = slots_of(three);
    });
    script.always("session.personas", read_of(three));
}

impl Desk {
    /// Opens the sheet by its button.
    #[track_caller]
    fn change_personas(&mut self) {
        self.clicks(CHANGE);
        assert!(sheet(&self.rig).is_some(), "no sheet");
    }

    /// Puts the persona `selector` at `at` of the draft.
    #[track_caller]
    fn puts(&mut self, at: usize, selector: &str) {
        let (mut put, selector) = (false, selector.to_owned());
        self.rig
            .rt
            .update(|s, _| put = saves::choose(s, FIRST, at, &selector));
        assert!(put, "{selector} was not put at {at}");
        settle(&mut self.rig.rt, 2);
    }

    /// The sheet with the three the recorded save stores in its draft.
    #[track_caller]
    fn with_recorded_three(&mut self) {
        self.change_personas();
        for (at, selector) in RECORDED.into_iter().enumerate() {
            self.puts(at, selector);
        }
    }

    /// A press on Save in a window long settled, long enough after any press
    /// before it that the two are no double click.
    #[track_caller]
    fn saves(&mut self) {
        self.rig
            .until("Save takes a press", |rig| takes(&rig.rt, SAVE));
        settle_gate(&mut self.rig.rt);
        self.clicks(SAVE);
    }

    #[track_caller]
    fn until_closed(&mut self) {
        self.rig
            .until("the sheet closed", |rig| sheet(rig).is_none());
        settle(&mut self.rig.rt, 2);
    }

    /// Whether a persona Studio offers is one of the form's three now, read
    /// on its link.
    fn offers(&self, selector: &str) -> bool {
        forms::slots(&self.rig.rt.state, self.id).is_some_and(|(slots, now)| {
            now && slots.iter().any(|slot| slot.slot.persona == selector)
        })
    }
}

/// The draft starts as the three Studio has, with nothing to save. Each one
/// put in it says which it replaces, and nothing leaves until Save, whose one
/// press sends exactly the three shown, as recorded, and closes the sheet.
#[test]
fn save_stores_exactly_the_three_shown_under_one_press() {
    let mut desk = unplaced().on_studio().with_recorded_choices();
    desk.types("Hello");
    desk.until_sends();
    desk.a.take_captured();
    crate::gate::take_attempted();
    desk.change_personas();
    assert_eq!(names(&desk.rig), STARTER_NAMES);
    assert!(drawn_text(&desk.rig.rt, EXPLAINS));
    assert!(!takes(&desk.rig.rt, SAVE), "there is nothing to save");

    for (at, selector) in RECORDED.into_iter().enumerate() {
        desk.puts(at, selector);
        let replaced = replaces_words(STARTER_NAMES[at]);
        assert!(desk.words_in(&row_key(at)).contains(&replaced), "{at}");
    }
    assert_eq!(names(&desk.rig), RECORDED_NAMES);
    desk.rig.settle();
    assert!(wrote(&desk.a).is_empty(), "a draft was stored");
    assert!(crate::gate::take_attempted().is_empty());

    let recorded = desk.a.script.queue_reply(Archive::Personas, "set-accepted");
    let reads = desk.a.script.persona_reads();
    crate::gate::take_authorized();
    desk.saves();
    desk.until_closed();
    assert_eq!(recorded["params"], stores(RECORDED).1);
    assert_eq!(wrote(&desk.a), [stores(RECORDED)]);
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1, "one press, one authorization");
    assert_eq!(passed[0].kind, "session.set_personas");
    assert!(passed[0].target.contains(A), "{:?}", passed[0]);
    let at = RECORDED.map(|selector| passed[0].choice.find(selector).expect("a persona named"));
    assert!(at.is_sorted(), "in the order shown: {:?}", passed[0]);

    // The form stands as it was, on the three saved.
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(CHANGE));
    assert_eq!(desk.box_words(), "Hello");
    assert_eq!(desk.form().picks().persona.as_deref(), Some(CODE));
    assert!(RECORDED.into_iter().all(|selector| desk.offers(selector)));
    assert_eq!(
        desk.a.script.persona_reads(),
        reads,
        "the receipt is enough"
    );
    desk.rig.settle();
    assert!(wrote(&desk.a).is_empty(), "stored again");
}

/// A private persona goes in the draft, and out, only under its whole
/// selector.
#[test]
fn a_private_persona_is_chosen_only_in_full_and_an_unfit_one_not_at_all() {
    let mut desk = unplaced().on_studio();
    desk.change_personas();
    for (at, selector) in [
        (0, "local:persona-private-session"),
        (0, "@example/session-search"),
        (0, "@example/not-listed"),
        (3, CUSTOM),
    ] {
        desk.rig.rt.update(move |s, _| {
            assert!(!saves::choose(s, FIRST, at, selector), "{selector} at {at}");
        });
    }
    assert_eq!(names(&desk.rig), STARTER_NAMES);
    desk.puts(0, PRIVATE);
    assert_eq!(names(&desk.rig)[0], "Z private helper");
    let recorded = desk.a.script.queue_reply(Archive::Personas, "set-private");
    desk.puts(1, WEB);
    desk.puts(2, CODE);
    desk.a.take_captured();
    desk.saves();
    desk.until_closed();
    assert_eq!(recorded["params"], stores([PRIVATE, WEB, CODE]).1);
    assert_eq!(wrote(&desk.a), [stores([PRIVATE, WEB, CODE])]);
}

/// Escape, Cancel and the cross each close the sheet, once the person lets
/// the changed draft go, and store nothing. The form under it stays.
#[test]
fn every_way_of_leaving_the_sheet_stores_nothing() {
    let mut desk = unplaced().on_studio();
    desk.types("Hello");
    desk.a.take_captured();
    crate::gate::take_attempted();
    for way in ["Escape", CANCEL, CLOSE_BUTTON] {
        desk.change_personas();
        assert_eq!(names(&desk.rig), STARTER_NAMES, "{way}: a draft was kept");
        desk.puts(2, CUSTOM);
        assert!(takes(&desk.rig.rt, SAVE), "{way}");
        settle_gate(&mut desk.rig.rt);
        if way == "Escape" {
            press(&mut desk.rig.rt, Key::Escape);
        } else {
            desk.clicks(way);
        }
        assert!(
            sheet(&desk.rig).is_some(),
            "{way}: a changed draft went unasked"
        );
        crate::dialog::discard::let_go(&mut desk.rig.rt);
        assert!(sheet(&desk.rig).is_none(), "{way}");
        assert_eq!(shown(&desk.rig), Some(desk.id), "{way}: left the form");
        assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(CHANGE), "{way}");
    }
    desk.rig.settle();
    assert!(wrote(&desk.a).is_empty());
    assert!(crate::gate::take_attempted().is_empty());
    assert_eq!(desk.box_words(), "Hello");
}

/// Restore starters puts the three the recorded default read gives in the
/// draft, in that order, each as if chosen, and sends nothing. They are
/// stored like any other three, by Save.
#[test]
fn restore_starters_only_changes_the_draft() {
    let starters: Vec<String> = personas_of("read-default")["result"]["slots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|slot| slot["persona"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(starters, [CHAT, CODE, WEB]);
    let desk = unplaced();
    desk.a
        .script
        .always("session.personas", personas_of("read-stored"));
    let mut desk = desk.on_studio();
    desk.change_personas();
    assert_eq!(names(&desk.rig), RECORDED_NAMES);
    desk.a.take_captured();
    settle_gate(&mut desk.rig.rt);
    crate::gate::take_attempted();
    desk.clicks(RESTORE);
    assert_eq!(names(&desk.rig), STARTER_NAMES);
    for (at, was) in RECORDED_NAMES.into_iter().enumerate() {
        assert!(
            desk.words_in(&row_key(at)).contains(&replaces_words(was)),
            "{was}"
        );
    }
    desk.rig.settle();
    assert!(wrote(&desk.a).is_empty(), "Restore starters stored them");
    assert!(crate::gate::take_attempted().is_empty());

    accepts(&desk.a.script, [CHAT, CODE, WEB]);
    desk.saves();
    desk.until_closed();
    assert_eq!(wrote(&desk.a), [stores([CHAT, CODE, WEB])]);

    // On the starters already it changes nothing, so there is nothing to
    // save.
    desk.change_personas();
    desk.clicks(RESTORE);
    assert_eq!(names(&desk.rig), STARTER_NAMES);
    assert!(!takes(&desk.rig.rt, SAVE));
}

/// While two of the three are the same persona, or one can't be used there,
/// Save takes no press and the sheet says why at once.
#[test]
fn what_locks_save_is_said_before_any_press() {
    let mut desk = unplaced().on_studio();
    desk.change_personas();
    desk.puts(0, WEB);
    assert!(drawn_text(&desk.rig.rt, SAME));
    assert!(!takes(&desk.rig.rt, SAVE));
    desk.puts(0, FORK);
    assert!(element(&desk.rig.rt, LINE).is_none());
    assert!(takes(&desk.rig.rt, SAVE));
    desk.clicks(CANCEL);

    for (sample, problem) in [
        ("read-not-installed", Problem::Missing),
        ("read-unsupported", Problem::Unfit),
    ] {
        let desk = unplaced();
        desk.a
            .script
            .always("session.personas", personas_of(sample));
        let mut desk = desk.on_studio();
        desk.change_personas();
        assert_eq!(
            desk.words_in(&about_key(0)),
            [problem_words(problem, STUDIO)],
            "{sample}"
        );
        desk.puts(1, CHAT);
        assert!(!takes(&desk.rig.rt, SAVE), "{sample}: it is still there");
        desk.puts(0, FORK);
        assert!(takes(&desk.rig.rt, SAVE), "{sample}");
        desk.a.take_captured();
        accepts(&desk.a.script, [FORK, CHAT, CODE]);
        desk.saves();
        desk.until_closed();
        assert_eq!(wrote(&desk.a), [stores([FORK, CHAT, CODE])], "{sample}");
    }
}

/// By keyboard alone: Tab reaches Change personas… after the personas,
/// Return opens the sheet, Tab goes round its controls, Escape closes it
/// and gives the keyboard back, and Restore starters and Save take Return.
/// Return on the sheet itself does nothing.
#[test]
fn the_keyboard_alone_changes_the_personas() {
    let desk = unplaced();
    desk.a
        .script
        .always("session.personas", personas_of("read-stored"));
    let mut desk = desk.on_studio();
    desk.types("Hello");
    desk.a.take_captured();
    focus(&mut desk.rig.rt, &persona_key(2));
    press(&mut desk.rig.rt, Key::Tab);
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(CHANGE));
    assert_eq!(desk.says(CHANGE).as_deref(), Some(CHANGE_WORDS));
    press(&mut desk.rig.rt, Key::Enter);
    assert!(sheet(&desk.rig).is_some());
    assert_eq!(focused(&desk.rig.rt).as_deref(), Some(SURFACE));
    assert_eq!(hints(&desk.rig), strip(&[("Esc", "Cancel")]));
    settle_gate(&mut desk.rig.rt);
    press(&mut desk.rig.rt, Key::Enter);
    assert!(sheet(&desk.rig).is_some());
    assert_eq!(shown(&desk.rig), Some(desk.id));

    for (at, name) in RECORDED_NAMES.into_iter().enumerate() {
        let replace = element(&desk.rig.rt, &replace_key(at)).expect("Replace…");
        assert_eq!(replace.role, "button");
        assert!(!replace.disabled && replace.focusable, "{name}");
        assert_eq!(replace.label, Some(format!("Replace {name}\u{2026}")));
        assert!(desk.words_in(&row_key(at)).contains(&REPLACE_WORDS.into()));
    }

    // Round the sheet, which nothing under it is part of.
    let round = |desk: &mut Desk| {
        let mut reached = Vec::new();
        loop {
            press(&mut desk.rig.rt, Key::Tab);
            let at = focused(&desk.rig.rt).unwrap_or_default();
            if reached.contains(&at) || reached.len() > 8 {
                return reached;
            }
            reached.push(at);
        }
    };
    let reached = round(&mut desk);
    assert!(
        [CLOSE_BUTTON, RESTORE, CANCEL]
            .iter()
            .all(|key| reached.iter().any(|at| at == key)),
        "{reached:?}"
    );
    assert!(!reached.iter().any(|at| at == SAVE), "nothing to save");
    press(&mut desk.rig.rt, Key::Escape);
    assert!(sheet(&desk.rig).is_none(), "Escape cancels");
    assert_eq!(shown(&desk.rig), Some(desk.id), "Escape left the form");
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(CHANGE));

    let tab_to = |desk: &mut Desk, key: &str| {
        for _ in 0..8 {
            if focused(&desk.rig.rt).as_deref() == Some(key) {
                return;
            }
            press(&mut desk.rig.rt, Key::Tab);
        }
        panic!("Tab never reached {key}");
    };
    press(&mut desk.rig.rt, Key::Enter);
    tab_to(&mut desk, RESTORE);
    press(&mut desk.rig.rt, Key::Enter);
    assert_eq!(names(&desk.rig), STARTER_NAMES);
    assert_eq!(
        focused(&desk.rig.rt).as_deref(),
        Some(RESTORE),
        "the keyboard stays on what it pressed"
    );
    tab_to(&mut desk, SAVE);
    assert_eq!(desk.says(SAVE).as_deref(), Some(SAVE_WORDS));
    assert!(wrote(&desk.a).is_empty());
    accepts(&desk.a.script, [CHAT, CODE, WEB]);
    let held = desk.a.hold_next("session.set_personas");
    settle_gate(&mut desk.rig.rt);
    press(&mut desk.rig.rt, Key::Enter);
    // Save takes no press meanwhile, and Return reaches nothing behind it.
    assert_eq!(focused(&desk.rig.rt).as_deref(), Some(SURFACE));
    press(&mut desk.rig.rt, Key::Enter);
    held.send(()).unwrap();
    desk.until_closed();
    assert_eq!(wrote(&desk.a), [stores([CHAT, CODE, WEB])]);
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(CHANGE));
}

/// Without a computer ready for quick sessions, nothing opens the sheet, and
/// one already open saves nothing.
#[test]
fn a_computer_not_ready_has_no_personas_to_change() {
    let mut desk = unplaced();
    let id = desk.id;
    let opens = |desk: &mut Desk| {
        desk.rig.rt.update(move |s, tx| {
            assert!(!saves::offered(s, id));
            saves::open(s, id, tx);
        });
        assert!(sheet(&desk.rig).is_none());
        assert!(!takes(&desk.rig.rt, CHANGE));
    };
    // A form on no computer.
    opens(&mut desk);
    let mut desk = desk.on_studio();
    desk.change_personas();
    desk.puts(2, CUSTOM);
    // Studio's link goes, and nothing registers another as ready.
    desk.rig.link("fa", None);
    desk.until_says("Studio can\u{2019}t be reached.");
    assert!(!takes(&desk.rig.rt, SAVE));
    press(&mut desk.rig.rt, Key::Escape);
    crate::dialog::discard::let_go(&mut desk.rig.rt);
    // The button that opened it takes no press now, so the form's own box
    // has the keyboard.
    assert_eq!(keyboard(&desk.rig.rt), Some(words_key(id)));
    opens(&mut desk);
    desk.rig.settle();
    assert!(wrote(&desk.a).is_empty());
}
