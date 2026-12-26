//! What a form starts with, how it is reached and left by keyboard, and what
//! its choices do.

use super::*;
use crate::rail::quick_area::{self, AREA};
use crate::rail::quick_form::{
    CHANGE, CHOOSE_COMPUTER, CHOOSE_FOLDER, CHOOSE_PROJECT, missing_words,
};
use crate::source::quick_sessions::recorders::{personas_of, routing_catalog};
use crate::state::InWindow;

/// The status bar's keys for window 1's area.
pub(super) fn hints(rig: &Rig) -> Vec<(String, &'static str)> {
    quick_area::hints(&InWindow::new(
        &rig.rt.state,
        rig.rt.state.windows.first_id(),
    ))
    .expect("the area stands")
}

pub(super) fn strip(pairs: &[(&str, &'static str)]) -> Vec<(String, &'static str)> {
    pairs
        .iter()
        .map(|(key, does)| ((*key).to_owned(), *does))
        .collect()
}

#[test]
fn a_form_opens_with_the_keyboard_in_its_message_box_and_escape_goes_straight_back() {
    for by_key in [false, true] {
        let case = format!("by key {by_key}");
        let mut rig = connected((1280., 800.));
        rig.rt.update(|s, _| name_computers(s));
        let a = rig.pair("fa", A);
        serve(&a.script);
        rig.ready_paired(A, &a);
        rig.until("a ready computer", |rig| {
            rig.rail(1).is_some_and(|rail| rail.ready)
        });
        if by_key {
            focus(&mut rig.rt, NEW_BUTTON);
            press(&mut rig.rt, Key::Text(" ".into()));
            press(&mut rig.rt, Key::Down);
            press(&mut rig.rt, Key::Enter);
        } else {
            open(&mut rig);
        }
        let id = shown(&rig).expect("a form");
        settle(&mut rig.rt, 2);
        assert_eq!(keyboard(&rig.rt), Some(words_key(id)), "{case}");
        press(&mut rig.rt, Key::Text("Hello".into()));
        press(&mut rig.rt, Key::Escape);
        assert!(element(&rig.rt, AREA).is_none(), "{case}: Back to the page");
        let form = forms::form(&rig.rt.state, id).expect("the form is kept");
        assert_eq!(form.words().text, "Hello", "{case}: with its words");
        assert!(opens(&a).is_empty(), "{case}: nothing sent");

        // Back in the area goes to the form before, in its box again.
        let first = open(&mut rig);
        let second = open(&mut rig);
        press(&mut rig.rt, Key::Escape);
        assert_eq!(shown(&rig), Some(first), "{case}");
        settle(&mut rig.rt, 2);
        assert_eq!(keyboard(&rig.rt), Some(words_key(first)), "{case}");
        assert!(forms::form(&rig.rt.state, second).is_some(), "{case}");
    }
}

#[test]
fn a_new_form_on_this_computer_starts_with_hires_model_the_first_persona_and_the_fonsos_project() {
    // The window's Fonso works in a project this computer lists, or in one it
    // doesn't.
    for (project, field, folder) in [
        ("proj_two_roots", TWO_ROOTS, FIRST_FOLDER),
        ("proj_elsewhere", CHOOSE_PROJECT, CHOOSE_FOLDER),
    ] {
        let mut rig = connected((1280., 800.));
        rig.rt.update(|s, _| name_computers(s));
        let script = rig.service().script.clone();
        serve(&script);
        script.always("catalog.list", routing_catalog());
        rig.ready_here();
        rig.rt.update(move |s, tx| {
            let agent = s.current_agent(FIRST).expect("the page's Fonso").to_owned();
            // This window's live fleet has no Fonsos, so the sample's own
            // stands in, working in `project`.
            let mut held = alfonso_core::model::Model::sample(s.model.now)
                .agents
                .into_iter()
                .find(|held| held.id == agent)
                .expect("the sample has the page's Fonso");
            held.project_id = Some(project.into());
            s.model.agents.push(held);
            quick_area::start(s, tx);
        });
        let id = shown(&rig).expect("a form");
        rig.until("the model chosen", |rig| {
            forms::form(&rig.rt.state, id).is_some_and(|form| form.picks().model.is_some())
        });
        rig.until("the persona chosen", |rig| {
            forms::form(&rig.rt.state, id).is_some_and(|form| form.picks().persona.is_some())
        });
        let desk = Desk {
            rig,
            a: Recorder::new(),
            id,
        };
        assert_eq!(
            desk.says(COMPUTER).as_deref(),
            Some("Computer, Desk \u{b7} This computer")
        );
        assert_eq!(
            desk.says(PROJECT),
            Some(format!("Project, {field}")),
            "listed: {:?}, chosen: {:?}",
            forms::lists(&desk.rig.rt.state).projects(&key(HERE)),
            desk.form().picks()
        );
        assert_eq!(desk.says(FOLDER), Some(format!("Folder, {folder}")));
        assert_eq!(desk.says(RUNNER).as_deref(), Some("Harness, Model Runner"));
        // The first model a plan covers, not the first in the list, which is
        // charged by the token.
        let model = desk.form().picks().model.clone().unwrap();
        assert_eq!(model.model, "example-model");
        assert_eq!(desk.form().picks().persona.as_deref(), Some(CHAT));
        assert_eq!(
            desk.words_in(PERSONA_LINE),
            ["A quick-session persona for tests."]
        );
        // An empty message can't be sent.
        assert!(!desk.sends());
    }
}

#[test]
fn every_choice_is_reached_and_made_by_keyboard_alone() {
    let mut desk = unplaced();
    settle(&mut desk.rig.rt, 2);
    assert_eq!(
        desk.says(COMPUTER),
        Some(format!("Computer, {CHOOSE_COMPUTER}"))
    );
    let rt = &mut desk.rig.rt;
    // Tab leaves the message box, unlike a chat's, for the control after it
    // or, with Shift, the one before it.
    press_mods(rt, Key::Tab, true);
    assert_eq!(keyboard(rt).as_deref(), Some(COMPUTER), "back from the box");
    press(rt, Key::Tab);
    assert_eq!(keyboard(rt), Some(words_key(desk.id)), "and into it again");
    press_mods(rt, Key::Tab, true);

    // An open menu takes Escape before the form does.
    press(rt, Key::Enter);
    assert!(rt.state.windows.first().menu.is_some());
    press(rt, Key::Escape);
    assert!(rt.state.windows.first().menu.is_none());
    assert_eq!(shown(&desk.rig), Some(desk.id), "the form stays");
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(COMPUTER));
    press(&mut desk.rig.rt, Key::Enter);
    press(&mut desk.rig.rt, Key::Enter);
    assert_eq!(desk.says(COMPUTER), Some(format!("Computer, {STUDIO}")));
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(COMPUTER));
    desk.until_read();

    // The projects, in a list with a search field, which takes Escape too.
    press(&mut desk.rig.rt, Key::Tab);
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(PROJECT));
    press(&mut desk.rig.rt, Key::Enter);
    press(&mut desk.rig.rt, Key::Escape);
    assert_eq!(shown(&desk.rig), Some(desk.id), "the form stays");
    press(&mut desk.rig.rt, Key::Enter);
    press(&mut desk.rig.rt, Key::Text("two".into()));
    press(&mut desk.rig.rt, Key::Enter);
    assert_eq!(desk.says(PROJECT), Some(format!("Project, {TWO_ROOTS}")));
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(PROJECT));

    // The folder: its first is chosen with the project, and shown.
    assert_eq!(desk.says(FOLDER), Some(format!("Folder, {FIRST_FOLDER}")));
    press(&mut desk.rig.rt, Key::Tab);
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(FOLDER));
    press(&mut desk.rig.rt, Key::Down);
    press(&mut desk.rig.rt, Key::Down);
    press(&mut desk.rig.rt, Key::Enter);
    assert_eq!(desk.says(FOLDER), Some(format!("Folder, {SECOND_FOLDER}")));

    press(&mut desk.rig.rt, Key::Tab);
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(RUNNER));
    press(&mut desk.rig.rt, Key::Tab);
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(MODEL));
    press(&mut desk.rig.rt, Key::Enter);
    press(&mut desk.rig.rt, Key::Down);
    press(&mut desk.rig.rt, Key::Enter);
    assert_eq!(
        desk.form().picks().model.as_ref().unwrap().model,
        "example-other"
    );

    // The personas, by Tab and by the arrows.
    press(&mut desk.rig.rt, Key::Tab);
    assert_eq!(keyboard(&desk.rig.rt), Some(persona_key(0)));
    press(&mut desk.rig.rt, Key::Right);
    assert_eq!(keyboard(&desk.rig.rt), Some(persona_key(1)));
    assert_eq!(desk.form().picks().persona.as_deref(), Some(CODE));

    // Past Change personas… to the message box.
    press(&mut desk.rig.rt, Key::Tab);
    press(&mut desk.rig.rt, Key::Tab);
    assert_eq!(keyboard(&desk.rig.rt).as_deref(), Some(CHANGE));
    press(&mut desk.rig.rt, Key::Tab);
    assert_eq!(keyboard(&desk.rig.rt), Some(words_key(desk.id)));
    assert_eq!(
        hints(&desk.rig),
        strip(&[("Tab", "Next control"), ("Shift Return", "New line")])
    );
    press(&mut desk.rig.rt, Key::Text("Hello".into()));
    desk.until_sends();
    assert_eq!(
        hints(&desk.rig),
        strip(&[
            ("Tab", "Next control"),
            ("Return", "Send"),
            ("Shift Return", "New line")
        ])
    );
    press_mods(&mut desk.rig.rt, Key::Enter, true);
    press(&mut desk.rig.rt, Key::Text("again".into()));
    assert_eq!(desk.box_words(), "Hello\nagain");
    assert!(desk.sent().is_empty(), "no choice sent anything");
}

/// A key with Shift held or not, and the frames after it.
fn press_mods(rt: &mut Runtime<App>, key: Key, shift: bool) {
    rt.key(KeyEvent {
        key,
        mods: Mods {
            shift,
            ..Mods::default()
        },
    });
    settle(rt, 4);
}

/// Send takes no press before every choice is made, and the form says which one
/// is missing, once there are words that could go.
#[test]
fn words_that_cannot_go_yet_say_what_is_still_to_be_chosen() {
    const MISSING: &str = "Choose a computer to send this.";
    let mut desk = unplaced();
    settle(&mut desk.rig.rt, 2);
    assert!(!drawn_text(&desk.rig.rt, MISSING), "nothing is written yet");
    desk.types("Hello");
    settle(&mut desk.rig.rt, 2);
    assert!(!desk.sends());
    assert!(drawn_text(&desk.rig.rt, MISSING));
    let mut desk = desk.on_studio().with_recorded_choices();
    desk.until_sends();
    assert!(!drawn_text(&desk.rig.rt, MISSING));
}

#[test]
fn another_computer_keeps_every_choice_it_has_too() {
    let mut desk = unplaced();
    let b = desk.rig.pair("fb", B);
    serve(&b.script);
    desk.rig.ready_paired(B, &b);
    let mut desk = desk.on_studio().with_recorded_choices();
    desk.types("Hello");
    desk.until_sends();
    let before = desk.form().picks().clone();
    assert!(before.harness.is_some() && before.model.is_some());
    desk.choose(COMPUTER, WORKSHOP);
    assert_eq!(desk.says(COMPUTER), Some(format!("Computer, {WORKSHOP}")));
    // The project the person picked is chosen again, since Workshop has it,
    // in its first folder there. The program stays, and so does the model,
    // which Workshop offers as well.
    desk.until_on(PROJECT);
    desk.until_sends();
    let picks = desk.form().picks().clone();
    assert_eq!(
        (
            picks.project.as_deref(),
            picks.folder.as_deref(),
            picks.harness,
            picks.model
        ),
        (
            Some("proj_two_roots"),
            Some(FIRST_FOLDER),
            before.harness,
            before.model
        )
    );
    assert_eq!(desk.says(PROJECT), Some(format!("Project, {TWO_ROOTS}")));
    // The words stay, and so does the persona's exact selector, which
    // Workshop has among its three.
    assert_eq!(desk.box_words(), "Hello");
    assert_eq!(picks.persona.as_deref(), Some(CODE));

    // Send goes there alone.
    desk.choose(PROJECT, ONE_ROOT);
    desk.send();
    desk.rig.settle();
    assert!(desk.sent().is_empty(), "sent to Studio");
    let sent = opens(&b);
    assert_eq!(sent.len(), 1, "one open on Workshop");
    assert_eq!(sent[0]["folder"], FIRST_FOLDER);
}

#[test]
fn a_persona_is_picked_by_its_exact_selector_and_a_private_one_only_in_full() {
    let private = concat!(
        "local:persona-private-session@",
        "5a2415f826c53a0bd2474d05f515444ade545b7e633701b05832d16ba5fc64fb"
    );
    // Studio's three: a private persona with its digest, one without, and
    // one of the starters.
    let mut read = personas_of("read-default");
    let slots = read["result"]["slots"].as_array_mut().unwrap();
    slots[0] = json!({"persona": private, "state": "ready", "title": "Z private helper",
        "description": "Private quick-session persona.",
        "version": private.split('@').nth(1).unwrap()});
    slots[1] = json!({"persona": "local:persona-private-session", "state": "not_installed",
        "title": "Old private helper", "description": "Not installed on this computer."});
    let desk = unplaced();
    desk.a.script.always("session.personas", read);
    let mut desk = desk.on_studio();
    assert_eq!(desk.form().picks().persona.as_deref(), Some(private));
    desk.clicks(&persona_key(2));
    assert_eq!(
        desk.form().picks().persona.as_deref(),
        Some("@cortexkit/persona-session-code-web")
    );
    // A private persona named without its digest can't be picked at all.
    desk.clicks(&persona_key(1));
    let id = desk.id;
    desk.rig.rt.update(move |s, _| {
        forms::pick_persona(s, id, "local:persona-private-session");
        forms::pick_persona(s, id, "@example/session-custom");
    });
    assert_eq!(
        desk.form().picks().persona.as_deref(),
        Some("@cortexkit/persona-session-code-web"),
        "a selector not whole, or not one of the three, was picked"
    );
    desk.clicks(&persona_key(0));
    desk.choose(PROJECT, ONE_ROOT);
    desk.types("Hello");
    desk.send();
    desk.rig.settle();
    let sent = desk.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["persona"], private);
}

#[test]
fn a_slot_that_moves_or_goes_never_moves_the_picked_persona() {
    let mut desk = unplaced().on_studio();
    desk.clicks(&persona_key(1));
    assert_eq!(desk.form().picks().persona.as_deref(), Some(CODE));
    // Another window saved three others: Code is the third now.
    desk.a
        .script
        .always("session.personas", personas_of("read-stored"));
    let id = desk.id;
    desk.rig.rt.update(move |s, _| forms::read_again(s, id));
    desk.rig.until("the new three", |rig| {
        forms::slots(&rig.rt.state, id)
            .is_some_and(|(slots, now)| now && slots[2].slot.persona == CODE)
    });
    settle(&mut desk.rig.rt, 2);
    assert_eq!(desk.form().picks().persona.as_deref(), Some(CODE));
    let chosen: Vec<bool> = (0..3)
        .map(|at| {
            // The one picked lies raised in the groove.
            element(&desk.rig.rt, &persona_key(at))
                .expect("a persona")
                .fill
                == desk.rig.rt.state.palette.sheet
        })
        .collect();
    assert_eq!(chosen, [false, false, true]);

    // One picked that is no longer among the three: nothing stands in.
    desk.clicks(&persona_key(0));
    assert_eq!(
        desk.form().picks().persona.as_deref(),
        Some("@example/session-custom")
    );
    desk.choose(PROJECT, ONE_ROOT);
    desk.types("Hello");
    desk.until_sends();
    desk.a
        .script
        .always("session.personas", personas_of("read-default"));
    desk.rig.rt.update(move |s, _| forms::read_again(s, id));
    desk.until_says(&missing_words("My code helper", STUDIO));
    assert_eq!(
        desk.form().picks().persona.as_deref(),
        Some("@example/session-custom")
    );
    assert!(
        !desk.sends(),
        "Send with a persona that is not one of the three"
    );
    // An explicit pick unlocks it.
    desk.clicks(&persona_key(0));
    desk.until_sends();
    assert_eq!(desk.form().picks().persona.as_deref(), Some(CHAT));
}
