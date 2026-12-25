use alfonso_core::panes::own_bot::{Bot, Run, Standing, Step};
use rune::{ClipboardContent, Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::dialog::{CLOSE_BUTTON, FOOT, details};
use crate::screen_tests::buttons::scene;
use crate::screen_tests::{click, keyboard_at, rect_of, settle};

const SIZE: (f32, f32) = (1440., 900.);
const ROW: &str = "details-github-row";

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn type_in(rt: &mut Runtime<App>, words: &str) {
    for letter in words.chars() {
        press(rt, Key::Text(letter.to_string()));
    }
}

fn held(rt: &Runtime<App>) -> &Bot {
    bot(&rt.state, rt.state.windows.first_id()).expect("the sheet is open")
}

/// Changes what the app holds as an answer from outside would.
fn hears(rt: &mut Runtime<App>, change: impl FnOnce(&mut Bot)) {
    rt.update(|s, _| {
        let window = s.windows.first_id();
        change(bot_mut(s, window).expect("the sheet is open"));
    });
    settle(rt, 2);
}

fn picked(rt: &Runtime<App>) -> Option<Pick> {
    held(rt).question.picked(&rt.state.data.own_bots.accounts)
}

fn can_continue(rt: &Runtime<App>) -> bool {
    let button = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(CONTINUE) && !e.exiting)
        .expect("the question has its Continue");
    button.focusable
}

fn at(rt: &Runtime<App>) -> Option<Step> {
    held(rt).run.as_ref().map(|run| run.at)
}

#[test]
fn the_row_shows_only_once_it_is_known_how_the_fonso_stands() {
    let rt = scene("details-rest", SIZE);
    assert!(rect_of(&rt, "details-folders-row").is_some());
    assert_eq!(rect_of(&rt, ROW), None);
    let rt = scene("own-bot-row-key", SIZE);
    let [_, folders, _, high] = rect_of(&rt, "details-folders-row").unwrap();
    let [_, github, _, _] = rect_of(&rt, ROW).unwrap();
    let [_, memory, _, _] = rect_of(&rt, "details-memory-row").unwrap();
    assert!(folders + high <= github && github < memory);
}

#[test]
fn the_row_is_as_high_with_a_button_as_without() {
    let height = |name: &str| rect_of(&scene(name, SIZE), ROW).unwrap()[3];
    let with = height("own-bot-row-key");
    for name in [
        "own-bot-row-no-key",
        "own-bot-row-unfinished",
        "own-bot-row-waiting",
        "own-bot-row-ready",
        "own-bot-row-nowhere",
        "own-bot-row-elsewhere",
    ] {
        assert_eq!(height(name), with, "{name}");
    }
}

#[test]
fn the_keyboard_alone_goes_from_the_row_to_the_first_step_and_back() {
    let mut rt = scene("own-bot-row-key", (1440., 1400.));
    crate::gate::take_authorized();
    // Past every control above it, as the arrows go through the details.
    for _ in 0..40 {
        if keyboard_at(&rt).as_deref() == Some(details::own_bot::BUTTON) {
            break;
        }
        press(&mut rt, Key::Down);
    }
    assert_eq!(
        keyboard_at(&rt).as_deref(),
        Some(details::own_bot::BUTTON),
        "the arrows reach the row's button"
    );
    press(&mut rt, Key::Enter);
    // Only the own account is known, so it is picked and Return goes on.
    assert_eq!(picked(&rt), Some(Pick::Own));
    assert_eq!(keyboard_at(&rt), Some(choice_key(0)));
    press(&mut rt, Key::Enter);
    assert_eq!(at(&rt), Some(Step::Create));
    assert_eq!(
        keyboard_at(&rt).as_deref(),
        Some(button_key(RunButton::OpenPageAgain))
    );
    press(&mut rt, Key::Escape);
    assert!(rect_of(&rt, STEPS).is_none(), "Esc closes the sheet");
    assert_eq!(
        keyboard_at(&rt).as_deref(),
        Some(details::own_bot::BUTTON),
        "the keyboard is back on the row"
    );
    // Closing stopped nothing: the sheet opens on the same step.
    press(&mut rt, Key::Enter);
    assert_eq!(at(&rt), Some(Step::Create));
    assert!(
        crate::gate::take_authorized().is_empty(),
        "nothing left the app"
    );
}

#[test]
fn arrows_go_through_the_accounts_into_the_field_and_out_again() {
    let mut rt = scene("own-bot-question-organization", SIZE);
    assert_eq!(picked(&rt), None);
    assert!(!can_continue(&rt));
    assert_eq!(keyboard_at(&rt), Some(choice_key(0)));
    press(&mut rt, Key::Down);
    assert_eq!(picked(&rt), Some(Pick::Known("acme".into())));
    assert_eq!(keyboard_at(&rt), Some(choice_key(1)));
    assert!(can_continue(&rt));
    press(&mut rt, Key::Down);
    assert_eq!(picked(&rt), Some(Pick::Typed));
    assert_eq!(keyboard_at(&rt).as_deref(), Some(FIELD));
    assert!(!can_continue(&rt), "a name is still to be typed");
    press(&mut rt, Key::Enter);
    assert_eq!(at(&rt), None, "Return goes nowhere before that");
    press(&mut rt, Key::Up);
    assert_eq!(keyboard_at(&rt), Some(choice_key(1)));
    press(&mut rt, Key::Down);
    type_in(&mut rt, "studio");
    assert_eq!(held(&rt).question.typed, "studio");
    assert!(can_continue(&rt));
    press(&mut rt, Key::Enter);
    assert_eq!(at(&rt), Some(Step::Create));
}

#[test]
fn return_picks_the_row_the_keyboard_is_on_before_it_goes_on() {
    let mut rt = scene("own-bot-question-organization", SIZE);
    press(&mut rt, Key::Tab);
    assert_eq!(keyboard_at(&rt), Some(choice_key(1)));
    assert_eq!(picked(&rt), None, "Tab only passes");
    press(&mut rt, Key::Enter);
    assert_eq!(picked(&rt), Some(Pick::Known("acme".into())));
    assert_eq!(at(&rt), None);
    press(&mut rt, Key::Enter);
    assert_eq!(at(&rt), Some(Step::Create));
}

#[test]
fn tab_passes_the_field_of_a_row_that_isnt_picked() {
    let mut rt = scene("own-bot-question", SIZE);
    press(&mut rt, Key::Tab);
    assert_eq!(keyboard_at(&rt), Some(choice_key(1)));
    press(&mut rt, Key::Tab);
    assert_eq!(keyboard_at(&rt).as_deref(), Some(CANCEL));
    assert_eq!(picked(&rt), Some(Pick::Own));
}

#[test]
fn a_click_in_the_field_or_on_its_row_picks_it_and_can_type() {
    for key in [FIELD.to_owned(), choice_key(1)] {
        let mut rt = scene("own-bot-question", SIZE);
        let rect = rect_of(&rt, &key).unwrap();
        click(&mut rt, rect);
        settle(&mut rt, 2);
        assert_eq!(picked(&rt), Some(Pick::Typed), "{key}");
        assert_eq!(keyboard_at(&rt).as_deref(), Some(FIELD), "{key}");
    }
}

#[test]
fn a_pasted_address_becomes_its_login_and_is_there_after_closing() {
    let mut rt = scene("own-bot-question", SIZE);
    press(&mut rt, Key::Down);
    assert_eq!(keyboard_at(&rt).as_deref(), Some(FIELD));
    rt.paste_content(ClipboardContent::new("https://github.com/acme"));
    settle(&mut rt, 2);
    let window = rt.state.windows.first_id();
    assert_eq!(opened(&rt.state, window).unwrap().typed.text, "acme");
    assert!(can_continue(&rt));
    press(&mut rt, Key::Escape);
    assert!(opened(&rt.state, window).is_none());
    rt.update(|s, _| scenes::open(s));
    settle(&mut rt, 3);
    assert_eq!(opened(&rt.state, window).unwrap().typed.text, "acme");
    assert_eq!(picked(&rt), Some(Pick::Typed));
}

#[test]
fn picking_an_account_moves_nothing() {
    let mut rt = scene("own-bot-question-organization", SIZE);
    let places = |rt: &Runtime<App>| {
        [CHOICES, FIELD, FOOT, SURFACE, CONTINUE]
            .map(|key| rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn")))
    };
    let before = places(&rt);
    for _ in 0..3 {
        press(&mut rt, Key::Down);
        assert_eq!(places(&rt), before, "{:?}", picked(&rt));
    }
}

#[test]
fn the_steps_and_the_ends_stand_in_the_same_places_at_the_same_height() {
    let places = |name: &str| {
        let rt = scene(name, SIZE);
        let place = |key: &str| rect_of(&rt, key).unwrap_or_else(|| panic!("{name}: {key}"));
        let steps = [0, 1, 2, 3].map(|at| place(&format!("own-bot-step-{at}")));
        (place(SURFACE), place(FOOT), steps)
    };
    let first = places("own-bot-step-create");
    for name in [
        "own-bot-step-repositories",
        "own-bot-step-allow-soon",
        "own-bot-step-allow",
        "own-bot-step-ready",
        "own-bot-end-too-long",
        "own-bot-end-no-repositories",
        "own-bot-end-not-known",
        "own-bot-end-elsewhere",
        "own-bot-end-exists",
        "own-bot-end-unsaved",
        "own-bot-end-accounts",
        "own-bot-end-declined",
        "own-bot-end-vault",
        "own-bot-end-other",
    ] {
        assert_eq!(places(name), first, "{name}");
    }
}

/// The steps go on without a press here. The keyboard was on the button of a
/// step that is over, and Return still presses the main button.
#[test]
fn return_presses_the_main_button_after_the_steps_went_on_by_themselves() {
    let mut rt = scene("own-bot-step-repositories", SIZE);
    assert_eq!(
        keyboard_at(&rt).as_deref(),
        Some(button_key(RunButton::OpenPageAgain))
    );
    hears(&mut rt, |bot| bot.run = Some(Run::at(Step::Allow)));
    hears(&mut rt, |bot| bot.run = Some(Run::at(Step::Ready)));
    press(&mut rt, Key::Enter);
    assert!(rect_of(&rt, STEPS).is_none(), "Done closes the sheet");
}

#[test]
fn start_again_goes_back_to_the_first_step_with_the_keyboard_on_its_button() {
    let mut rt = scene("own-bot-end-not-known", SIZE);
    assert_eq!(
        keyboard_at(&rt).as_deref(),
        Some(button_key(RunButton::StartAgain))
    );
    press(&mut rt, Key::Enter);
    assert_eq!(held(&rt).run, Some(Run::new()));
    assert_eq!(
        keyboard_at(&rt).as_deref(),
        Some(button_key(RunButton::OpenPageAgain))
    );
}

#[test]
fn the_sheet_opens_on_the_step_a_bot_begun_earlier_is_at() {
    let mut rt = scene("own-bot-row-unfinished", (1440., 1400.));
    let button = rect_of(&rt, details::own_bot::BUTTON).unwrap();
    click(&mut rt, button);
    settle(&mut rt, 2);
    assert_eq!(at(&rt), Some(Step::Repositories));
    // Once the bot is ready, the sheet has nothing to go on with.
    hears(&mut rt, |bot| {
        bot.standing = Some(Standing::NoBot { key: true });
        bot.run = Some(Run::at(Step::Ready));
    });
    let close = rect_of(&rt, CLOSE_BUTTON).unwrap();
    click(&mut rt, close);
    settle(&mut rt, 2);
    rt.update(|s, _| scenes::open(s));
    settle(&mut rt, 2);
    assert_eq!(at(&rt), None, "it asks the question");
}
