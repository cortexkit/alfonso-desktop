//! Closing a dialog that holds what the person typed or picked: Escape, the
//! close button, Cancel and a press beside it ask first, and only Discard
//! lets it go. One that holds nothing closes at once.

use alfonso_core::panes::rooms::creation;
use rune::{Key, KeyEvent, Mods, Runtime, Tx};

use super::discard::{DISCARD, KEEP};
use super::{CLOSE_BUTTON, Dialog, add_server, hire, new_room};
use crate::screen_tests::buttons::scene;
use crate::screen_tests::{click, rect_of, settle};
use crate::state::{App, FIRST};

const SIZE: (f32, f32) = (1280., 800.);

/// A form, how it opens, its first text field and what it asks.
struct Form {
    over: &'static str,
    open: fn(&mut App, &mut Tx),
    field: &'static str,
    cancel: Option<&'static str>,
    question: &'static str,
}

const FORMS: [Form; 3] = [
    Form {
        over: "projects-project",
        open: hire_form,
        field: hire::PURPOSE,
        cancel: Some("hire-cancel"),
        question: "Discard this Fonso?",
    },
    Form {
        over: "projects-project",
        open: add_server::open_picked,
        field: add_server::keys::PROGRAM_NAME,
        cancel: None,
        question: "Discard this server?",
    },
    Form {
        over: "projects-project",
        open: |s, _| new_room::open(s, FIRST),
        field: "room-title",
        cancel: None,
        question: "Discard this room?",
    },
];

/// New Fonso for the first project that can have one.
fn hire_form(s: &mut App, tx: &mut Tx) {
    let registry = s.data.projects.registry.as_ref();
    let projects = registry.and_then(|registry| registry.projects.as_ref());
    let ids: Vec<String> = (projects.into_iter().flatten())
        .filter_map(|project| Some(project.id()?.to_owned()))
        .collect();
    for id in ids {
        hire::open_project(s, &id, tx);
        if matches!(&*s.windows.first().dialog, Some(Dialog::Hire(_))) {
            return;
        }
        s.close_dialog(FIRST);
    }
    panic!("no project of the scene takes a Fonso");
}

fn opened(form: &Form) -> Runtime<App> {
    let mut rt = scene(form.over, SIZE);
    rt.update(form.open);
    settle(&mut rt, 4);
    assert!(rect_of(&rt, form.field).is_some(), "{}", form.question);
    rt
}

fn key(rt: &mut Runtime<App>, key: Key) {
    let mods = Mods::default();
    rt.key(KeyEvent { key, mods });
    settle(rt, 3);
}

fn press(rt: &mut Runtime<App>, control: &str) {
    let rect = rect_of(rt, control).unwrap_or_else(|| panic!("no {control}"));
    click(rt, rect);
    settle(rt, 3);
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    let elements = rt.elements();
    let mut texts = elements.iter().filter(|element| !element.exiting);
    texts.any(|element| element.text.as_deref() == Some(words))
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    let mut elements = rt.elements().into_iter();
    elements.find(|e| e.focused && !e.exiting)?.key
}

fn is_open(rt: &Runtime<App>) -> bool {
    let window = rt.state.windows.first();
    window.dialog.is_some() || !window.covered_dialogs.is_empty()
}

fn type_into(rt: &mut Runtime<App>, form: &Form) {
    press(rt, form.field);
    key(rt, Key::Text("Harbour".into()));
}

#[test]
fn a_form_nobody_changed_closes_at_once() {
    for form in &FORMS {
        let mut rt = opened(form);
        key(&mut rt, Key::Escape);
        assert!(!is_open(&rt), "{}", form.question);
        let mut rt = opened(form);
        press(&mut rt, CLOSE_BUTTON);
        assert!(!is_open(&rt), "{}", form.question);
    }
}

#[test]
fn typed_words_go_only_once_the_person_says_so() {
    for form in &FORMS {
        let mut rt = opened(form);
        type_into(&mut rt, form);
        let field = focused(&rt);

        key(&mut rt, Key::Escape);
        assert!(shows(&rt, form.question), "Escape: {}", form.question);
        assert_eq!(focused(&rt).as_deref(), Some(KEEP));
        // Escape there keeps editing, and the keyboard is where it was.
        key(&mut rt, Key::Escape);
        assert!(!shows(&rt, form.question));
        assert_eq!(focused(&rt), field, "{}", form.question);
        key(&mut rt, Key::Text("!".into()));

        press(&mut rt, CLOSE_BUTTON);
        assert!(shows(&rt, form.question), "×: {}", form.question);
        // So does its button, which has the keyboard.
        key(&mut rt, Key::Enter);
        assert!(!shows(&rt, form.question));

        // A press beside the form asks, and one beside the question takes the
        // question away.
        click(&mut rt, [4., 4., 2., 2.]);
        settle(&mut rt, 3);
        assert!(shows(&rt, form.question), "beside: {}", form.question);
        click(&mut rt, [4., 4., 2., 2.]);
        settle(&mut rt, 3);
        assert!(!shows(&rt, form.question) && is_open(&rt));

        if let Some(cancel) = form.cancel {
            press(&mut rt, cancel);
            assert!(shows(&rt, form.question), "Cancel: {}", form.question);
        } else {
            key(&mut rt, Key::Escape);
        }
        press(&mut rt, DISCARD);
        assert!(!is_open(&rt), "Discard: {}", form.question);

        // The next form of the kind starts empty and closes at once.
        rt.update(form.open);
        settle(&mut rt, 4);
        key(&mut rt, Key::Escape);
        assert!(!is_open(&rt), "again: {}", form.question);
    }
}

/// A tick is a change as much as a word is, and taking it back leaves
/// nothing to ask about.
#[test]
fn a_ticked_fonso_counts_until_it_is_unticked() {
    let form = &FORMS[2];
    let mut rt = opened(form);
    let agent = creation::agents(&rt.state.model).remove(0);
    let label = creation::invite_label(&agent.name);
    let row = |rt: &Runtime<App>| {
        let mut elements = rt.elements().into_iter();
        let found = elements.find(|e| !e.exiting && e.label.as_deref() == Some(&label));
        found.expect("the first Fonso's row").rect
    };
    let at = row(&rt);
    click(&mut rt, at);
    settle(&mut rt, 2);
    key(&mut rt, Key::Escape);
    assert!(shows(&rt, form.question));
    press(&mut rt, KEEP);
    let at = row(&rt);
    click(&mut rt, at);
    settle(&mut rt, 2);
    key(&mut rt, Key::Escape);
    assert!(!is_open(&rt));
}

/// What a form's own work ends closes without a question, also while one is
/// asked: the question goes with its dialog.
#[test]
fn a_form_that_closes_by_itself_takes_the_question_along() {
    let form = &FORMS[2];
    let mut rt = opened(form);
    type_into(&mut rt, form);
    key(&mut rt, Key::Escape);
    assert!(shows(&rt, form.question));
    rt.update(|s, _| s.close_dialog(FIRST));
    settle(&mut rt, 3);
    assert!(!is_open(&rt) && !shows(&rt, form.question));
    assert!(rt.state.windows.first().discard.is_none());
}
