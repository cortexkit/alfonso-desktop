//! Cards whose answers give permissions that count on several computers:
//! what stands under each answer, that one that can't be signed takes no
//! press while the others do, and that Allow waits while what the ticks
//! sign is being prepared.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use alfonso_core::gate::Gate;
use alfonso_core::model::Source;
use alfonso_core::panes::computer_check;
use alfonso_core::panes::lasting::{OnCard, Signs};
use alfonso_core::wire::consent::AnswerRequest;
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

use super::approval_view::signs;
use super::lasting_scenes::{self, LIST, said};
use super::picks_scenes;
use crate::screen_tests::buttons::scene;
use crate::screen_tests::{click, keyboard_at, settle, top_of, window_of};
use crate::state::App;

type Wire = Rc<RefCell<Vec<Arc<AnswerRequest>>>>;

fn element(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn answer(rt: &Runtime<App>, number: usize) -> ElementInfo {
    element(rt, &format!("option-{number}")).expect("the answer is drawn")
}

fn says(rt: &Runtime<App>, words: &[&str]) {
    for words in words {
        assert!(top_of(rt, words).is_some(), "{words:?} is not drawn");
    }
}

/// The window's card answers to the person, and records what it sends.
fn answerable(rt: &mut Runtime<App>) -> Wire {
    let wire = Wire::default();
    let output = wire.clone();
    rt.update(move |s, _| {
        s.model.source = Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            output.borrow_mut().push(request.clone());
            None
        }));
    });
    settle(rt, 2);
    let _ = crate::gate::take_attempted();
    let _ = crate::gate::take_authorized();
    wire
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn digit(rt: &mut Runtime<App>, digit: &str) {
    press(rt, Key::Text(digit.into()));
}

#[test]
fn an_answer_says_what_gets_signed_where_and_whether_it_checks() {
    let rt = scene("approval-lasting-email", (1440., 900.));
    let line = "Cedar may send email with Gmail to zoe@example.com \u{b7} on studio and laptop \u{b7} \
                Until you revoke it";
    says(&rt, &[line, "Always allow emails to zoe@example.com"]);
    let always = answer(&rt, 2);
    assert_eq!(
        always.label,
        Some(format!(
            "Always allow emails to zoe@example.com, {}, 2, {line}",
            computer_check::badge_spoken(computer_check::badge())
        ))
    );
    assert!(always.focusable);

    let rt = scene("approval-lasting-sites", (1440., 900.));
    let lines = [
        "Cedar may open example.com and everything below it",
        "Cedar may open www.example.org only",
        "Cedar may open example.net and everything below it",
        "On studio and laptop \u{b7} Until you revoke it",
    ];
    says(&rt, &lines);
    let tops: Vec<f32> = lines.iter().filter_map(|line| top_of(&rt, line)).collect();
    assert!(tops.is_sorted(), "they stand in this order: {tops:?}");
    assert!(
        top_of(&rt, computer_check::badge()).is_none(),
        "a press alone gives it"
    );

    let rt = scene("approval-lasting-first", (1440., 900.));
    says(
        &rt,
        &[
            "Cedar may open example.com and everything below it \u{b7} on studio and laptop \u{b7} \
             Until you revoke it. From then on, a press is enough for everyday permissions.",
            computer_check::badge(),
        ],
    );
    let rt = scene("approval-lasting-email-long", (980., 640.));
    let long = rt.elements().into_iter().any(|e| {
        e.text.as_deref().is_some_and(|text| {
            text.ends_with(
                "\u{b7} on studio, laptop and 1 computer that studio doesn\u{2019}t know \u{b7} \
                 Until you revoke it",
            )
        })
    });
    assert!(long, "the computer without a name is counted");
}

#[test]
fn an_answer_that_cant_be_signed_takes_no_press_and_the_others_do() {
    let mut rt = scene("approval-lasting-blocked", (1440., 900.));
    let wire = answerable(&mut rt);
    let reason = "Approvals aren\u{2019}t set up on this computer yet. Allow it once, and that \
                  sets them up.";
    says(&rt, &[reason]);
    let always = answer(&rt, 2);
    assert!(!always.focusable, "Tab passes it");
    assert!(
        always
            .label
            .as_deref()
            .is_some_and(|label| { label.contains(reason) && label.ends_with(", unavailable") })
    );
    click(&mut rt, always.rect);
    settle(&mut rt, 2);
    digit(&mut rt, "2");
    digit(&mut rt, "2");
    assert!(
        element(&rt, "option-2-tag").is_none(),
        "it is never readied"
    );
    assert!(wire.borrow().is_empty());
    assert!(crate::gate::take_attempted().is_empty());
    // The number of another answer goes on working.
    digit(&mut rt, "3");
    digit(&mut rt, "3");
    assert_eq!(wire.borrow().len(), 1, "Don't send goes out");
}

/// The installation's card with nothing ticked, in a window that answers.
fn install() -> (Runtime<App>, Wire) {
    let mut rt = window_of((1200., 1000.));
    rt.update(|s, _| {
        let now = s.model.now;
        let agent = s.model.agents.first().expect("a sample Fonso");
        let (agent, label) = (agent.id.clone(), agent.name.clone());
        let may = ["cedar", "marble", "juniper"];
        let record = lasting_scenes::install_record(&agent, &label, may, now);
        picks_scenes::install(s, &record);
        lasting_scenes::put(
            s,
            OnCard {
                signs: Signs::new([LIST.to_owned()]),
                ..OnCard::default()
            },
        );
    });
    settle(&mut rt, 3);
    let wire = answerable(&mut rt);
    (rt, wire)
}

fn hit(rt: &mut Runtime<App>, key: &str) {
    let rect = element(rt, key).unwrap_or_else(|| panic!("{key} is not drawn"));
    click(rt, rect.rect);
    settle(rt, 2);
}

#[test]
fn allow_waits_until_the_words_for_these_ticks_stand_there() {
    let (mut rt, wire) = install();
    assert!(element(&rt, signs::SIGNS).is_none());
    assert!(answer(&rt, 1).focusable, "nothing ticked signs nothing");

    hit(&mut rt, "approval-pick-gmail-cedar");
    says(&rt, &["Preparing the permissions\u{2026}"]);
    assert!(!answer(&rt, 1).focusable, "Allow waits");
    digit(&mut rt, "1");
    digit(&mut rt, "1");
    assert!(wire.borrow().is_empty());

    rt.update(|s, _| {
        lasting_scenes::prepared(s, Some(1), Some(said(&["Cedar may use Gmail"], &[])))
    });
    settle(&mut rt, 2);
    let line = "Cedar may use Gmail \u{b7} on studio and laptop \u{b7} Until you revoke it";
    says(&rt, &[line]);
    assert!(answer(&rt, 1).focusable);
    // The block stands between the ticks and the answers.
    let block = element(&rt, signs::SIGNS).unwrap().rect[1];
    let tick = element(&rt, "approval-pick-gmail-juniper").unwrap().rect[1];
    assert!(tick < block && block < answer(&rt, 1).rect[1]);

    hit(&mut rt, "approval-pick-gmail-marble");
    says(&rt, &[line]);
    assert!(!answer(&rt, 1).focusable, "the last words stand for less");

    // Preparing them failed: Try again stands beside the reason.
    rt.update(|s, _| lasting_scenes::prepared(s, Some(2), None));
    settle(&mut rt, 2);
    says(&rt, &["Couldn\u{2019}t prepare the permissions."]);
    assert!(top_of(&rt, line).is_none());
    assert!(!answer(&rt, 1).focusable);
    rt.update(|_, tx| tx.focus("approval-pick-gmail-juniper".to_owned(), false));
    settle(&mut rt, 2);
    press(&mut rt, Key::Tab);
    assert_eq!(keyboard_at(&rt).as_deref(), Some(signs::AGAIN));
    press(&mut rt, Key::Enter);
    says(&rt, &["Preparing the permissions\u{2026}"]);

    // Without a tick the installation needs none of it.
    hit(&mut rt, "approval-pick-gmail-cedar");
    hit(&mut rt, "approval-pick-gmail-marble");
    assert!(element(&rt, signs::SIGNS).is_none());
    assert!(answer(&rt, 1).focusable);
    digit(&mut rt, "1");
    digit(&mut rt, "1");
    assert_eq!(wire.borrow().len(), 1);
}

#[test]
fn an_allow_that_would_have_to_be_signed_never_goes_unsigned() {
    let (mut rt, wire) = install();
    hit(&mut rt, "approval-pick-gmail-cedar");
    rt.update(|s, _| {
        lasting_scenes::prepared(s, Some(1), Some(said(&["Cedar may use Gmail"], &[])))
    });
    settle(&mut rt, 2);
    digit(&mut rt, "1");
    digit(&mut rt, "1");
    assert!(wire.borrow().is_empty());
    assert!(crate::gate::take_attempted().is_empty());
}
