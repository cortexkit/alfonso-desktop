//! The media card's two answers in the Ask dialog's flat button style:
//! Approve once as the primary command and Deny as a plain one, both at
//! the form height, whole and in sight at every reference window size. A
//! click readies an answer and moves the keyboard onto it, as before. While
//! an answer is on its way, or once the card takes no more answers, both
//! buttons keep their still face under the pointer and take no press.

use alfonso_core::panes::ask_dialog::SENDING_ANSWER;
use alfonso_core::panes::ask_dialog::approval::media::{APPROVE, DENY};

use super::*;
use crate::screen_tests::buttons::{FORM, assert_flat, command, scene, words_of};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::ACTION_MAX_WIDTH;

const APPROVE_KEY: &str = "option-1";
const DENY_KEY: &str = "option-2";
/// Half a second of frames: a button's new fill fades in over a few frames
/// before it holds its colour.
const FADE_FRAMES: usize = 30;

/// The width the shared button gives `words` at the form height, with room
/// for a glyph before them when `glyph` is true.
fn width(rt: &Runtime<App>, words: &str, weight: Weight, glyph: bool) -> f32 {
    // The room a glyph takes is the same for every icon, so any icon stands
    // in for the sending ring here.
    let icon = glyph.then_some(&crate::icons::CHECK);
    action::draw(
        &rt.state.palette,
        words,
        weight,
        Size::Form,
        icon,
        ACTION_MAX_WIDTH,
    )
    .1
}

/// The button keyed `key` as drawn under the pointer and then while held
/// there. The press is let go away from it, so it acts on nothing.
fn hover_and_hold(rt: &mut Runtime<App>, key: &str) -> (ElementInfo, ElementInfo) {
    let [x, y, w, h] = command(rt, key).rect;
    let (cx, cy) = (x + w / 2., y + h / 2.);
    rt.pointer_move(cx, cy);
    settle(rt, FADE_FRAMES);
    let over = command(rt, key);
    rt.pointer_down(cx, cy);
    settle(rt, FADE_FRAMES);
    let held = command(rt, key);
    rt.pointer_move(1., 1.);
    rt.pointer_up(1., 1.);
    settle(rt, 2);
    (over, held)
}

/// Checks that the disabled button keyed `key` keeps its fill and its
/// dimming under the pointer and while held, and takes no keyboard.
#[track_caller]
fn assert_still(rt: &mut Runtime<App>, at: &str, key: &str) {
    let rest = command(rt, key);
    assert!(
        rest.disabled && !rest.focusable,
        "{at}: {key} takes presses"
    );
    let (over, held) = hover_and_hold(rt, key);
    for (when, now) in [("under the pointer", &over), ("held", &held)] {
        assert_eq!(
            now.effective_fill, rest.effective_fill,
            "{at}: {key} changed its fill {when}"
        );
        assert_eq!(now.opacity, rest.opacity, "{at}: {key} lit up {when}");
        assert_eq!(now.rect, rest.rect, "{at}: {key} moved {when}");
    }
    assert!(!held.focused, "{at}: a click focused the disabled {key}");
}

#[test]
fn approve_once_and_deny_take_the_flat_form_face_at_every_size() {
    for size in SIZES {
        for case in [Case::DefaultAsk, Case::AllowanceExhausted] {
            let Shown { mut rt, .. } = show(size, false, case, |_, _| {});
            let at = format!("{case:?} at {size:?}");
            assert_flat(&mut rt, APPROVE_KEY, Weight::Primary, FORM);
            assert_flat(&mut rt, DENY_KEY, Weight::Plain, FORM);
            for (key, words, weight) in [
                (APPROVE_KEY, APPROVE, Weight::Primary),
                (DENY_KEY, DENY, Weight::Plain),
            ] {
                let button = command(&mut rt, key);
                assert_eq!(
                    button.rect[2],
                    width(&rt, words, weight, false),
                    "{at}: {key}'s width"
                );
                assert_eq!(words_of(&rt, key).text.as_deref(), Some(words), "{at}");
                assert!(button.focusable && !button.disabled, "{at}: {key}");
            }
            assert_buttons(&rt, &at, size);
        }
    }
}

#[test]
fn long_names_leave_both_answers_whole_and_in_sight() {
    for size in SIZES {
        let mut rt = scene("approval-media-long-names", size);
        let at = format!("at {size:?}");
        // Approve waits, quiet, until the end of the card was in sight.
        crate::screen_tests::read_card(&mut rt);
        settle(&mut rt, FADE_FRAMES);
        assert_flat(&mut rt, APPROVE_KEY, Weight::Primary, FORM);
        assert_flat(&mut rt, DENY_KEY, Weight::Plain, FORM);
        for (key, spoken) in [(APPROVE_KEY, "Approve once, 1"), (DENY_KEY, "Deny, 2")] {
            let label = command(&mut rt, key).label.unwrap_or_default();
            assert!(label.starts_with(spoken), "{at}: {key} is said {label:?}");
        }
        assert_buttons(&rt, &at, size);
    }
}

#[test]
fn a_click_readies_an_answer_and_moves_the_keyboard_onto_it() {
    for size in SIZES {
        let Shown { mut rt, wire, .. } = show(size, true, Case::DefaultAsk, |_, _| {});
        let at = format!("at {size:?}");
        assert!(!command(&mut rt, DENY_KEY).focused, "{at}");
        hit(&mut rt, DENY_KEY, 0.);
        assert!(
            wire.borrow().is_empty(),
            "{at}: the first press sent an answer"
        );
        assert_eq!(
            keyed(&rt, "option-2-tag").text.as_deref(),
            Some("Press again to answer"),
            "{at}"
        );
        assert!(
            command(&mut rt, DENY_KEY).focused,
            "{at}: the click left the keyboard where it was"
        );
        hit(&mut rt, DENY_KEY, 14.);
        assert_eq!(wire.borrow().len(), 1, "{at}");
        assert_eq!(sent(&wire)["params"]["choiceId"], "deny", "{at}");
    }
}

#[test]
fn an_answer_on_its_way_shows_the_ring_and_keeps_still_under_the_pointer() {
    for size in SIZES {
        let Shown { mut rt, wire, .. } = show(size, true, Case::DefaultAsk, |_, _| {});
        let at = format!("at {size:?}");
        number(&mut rt, "1");
        number(&mut rt, "1");
        assert_eq!(wire.borrow().len(), 1, "{at}");
        // A change of face fades in over a few frames.
        settle(&mut rt, FADE_FRAMES);
        let p = *rt.state.palette;
        let sending = command(&mut rt, APPROVE_KEY);
        assert_eq!(sending.rect[3], FORM, "{at}: height");
        assert_eq!(
            sending.rect[2],
            width(&rt, SENDING_ANSWER, Weight::Preparing, true),
            "{at}: width"
        );
        assert_eq!(sending.fill, p.rule_2, "{at}: the busy fill");
        assert_eq!(sending.border_color, None, "{at}");
        assert_eq!(sending.visible, sending.rect, "{at}: cut off");
        let label = sending.label.clone().unwrap_or_default();
        assert!(
            label.starts_with("Approve once, 1") && label.ends_with(SENDING_ANSWER),
            "{at}: said {label:?}"
        );
        let words = words_of(&rt, APPROVE_KEY);
        assert_eq!(words.text.as_deref(), Some(SENDING_ANSWER), "{at}");
        assert_eq!(words.text_color, Some(p.ink_3), "{at}: ink");
        assert!(!words.text_cut, "{at}: the sending words are cut");
        // The ring stands before the words, inside the button.
        assert!(
            words.rect[0] > sending.rect[0] + 14.,
            "{at}: no room for the ring before {:?}",
            words.rect
        );
        assert_still(&mut rt, &at, APPROVE_KEY);
        assert_still(&mut rt, &at, DENY_KEY);
        hit(&mut rt, APPROVE_KEY, 0.);
        number(&mut rt, "1");
        assert_eq!(wire.borrow().len(), 1, "{at}: sent again while sending");
    }
}

#[test]
fn a_card_answered_elsewhere_keeps_both_answers_dimmed_and_still() {
    for size in SIZES {
        let Shown { mut rt, wire, .. } = show(size, true, Case::DefaultAsk, |_, _| {});
        let at = format!("at {size:?}");
        number(&mut rt, "1");
        number(&mut rt, "1");
        let why = "This approval was already answered with another choice.";
        reply(&mut rt, &wire, Ok(Answered::Closed(why.into())));
        assert!(drawn(&rt, why).is_some(), "{at}");
        settle(&mut rt, FADE_FRAMES);
        let p = *rt.state.palette;
        // The primary answer takes the shared busy face; the plain one is
        // dimmed.
        let approve = command(&mut rt, APPROVE_KEY);
        assert_eq!(approve.rect[3], FORM, "{at}");
        assert_eq!(approve.fill, p.rule_2, "{at}: Approve once's fill");
        assert_eq!(
            words_of(&rt, APPROVE_KEY).text_color,
            Some(p.ink_3),
            "{at}: Approve once's ink"
        );
        let deny = command(&mut rt, DENY_KEY);
        assert_eq!(deny.rect[3], FORM, "{at}");
        assert_eq!(deny.fill, p.sheet, "{at}: Deny's fill");
        assert_eq!(deny.border_color, Some(p.action_rule), "{at}");
        assert_eq!(deny.opacity, 0.55, "{at}: Deny is not dimmed");
        for key in [APPROVE_KEY, DENY_KEY] {
            assert_still(&mut rt, &at, key);
            hit(&mut rt, key, 0.);
            hit(&mut rt, key, 4.);
        }
        assert_eq!(wire.borrow().len(), 1, "{at}: a closed card answered again");
    }
}
