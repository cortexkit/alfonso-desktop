//! Budgets' block of the keys no limit counts, drawn from its scenes: what
//! it says, where it sits, and which keys have a button.

use rune::{Runtime, accesskit};

use super::super::budget_uncounted_scenes::{Keys, NANO, WORK, stage};
use super::super::budgets::line_keys;
use super::*;
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::state::FIRST;
use crate::views::Component;
use alfonso_core::wire::spend_limits::Sent;

const WIDE: (f32, f32) = (1280., 800.);
/// A window whose page puts a row's action under its name.
const NARROW: (f32, f32) = (800., 800.);

fn drawn(keys: Keys, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| stage(s, keys));
    settle(&mut rt, 3);
    rt
}

fn pane(rt: &Runtime<App>) -> u64 {
    rt.state
        .shown_panes(FIRST)
        .into_iter()
        .find_map(|(id, component)| (component == Component::Analytics).then_some(id))
        .expect("Analytics is in sight")
}

fn button(rt: &Runtime<App>, id: &str) -> Option<[f32; 4]> {
    rect_of(rt, &say_key(pane(rt), id))
}

/// Every text the window draws, in the order of its elements.
fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

/// What the block's lines draw, from its title to the sentence under its
/// keys, without the buttons and what a line is called aloud.
fn block(rt: &Runtime<App>) -> Vec<String> {
    let texts = texts(rt);
    let Some(from) = texts.iter().position(|text| text == rules::TITLE) else {
        return Vec::new();
    };
    let to = texts.iter().position(|text| text == rules::WHY).unwrap();
    texts[from + 1..to]
        .iter()
        .filter(|text| !text.starts_with(rules::SAY) && !text.contains(", "))
        .cloned()
        .collect()
}

#[test]
fn the_block_names_the_recorded_keys_before_the_overall_figures() {
    let nano = ["NanoGPT", " \u{b7} 12 calls this month"];
    let work = ["My Provider work", " \u{b7} 3 calls this month"];
    for size in [WIDE, NARROW] {
        let rt = drawn(Keys::One, size);
        assert_eq!(block(&rt), nano);
        assert!(button(&rt, NANO).is_some());
        let rt = drawn(Keys::Two, size);
        assert_eq!(block(&rt), [nano, work].concat());
        assert_eq!(line_keys(&rt.state)[..2], ["uncounted", "head-overall"]);
        assert!(button(&rt, NANO).is_some() && button(&rt, WORK).is_some());
    }
}

#[test]
fn nothing_is_drawn_while_every_key_is_counted() {
    let rt = drawn(Keys::None, WIDE);
    assert!(!line_keys(&rt.state).contains(&"uncounted".to_owned()));
    assert!(!texts(&rt).iter().any(|text| text == rules::TITLE));
}

/// A key the vault doesn't list goes by its id and has no button, and the
/// keys after the third are only counted, by a link to Sign-ins & keys.
#[test]
fn the_keys_after_the_third_lead_to_sign_ins() {
    let mut rt = drawn(Keys::Seven, WIDE);
    let block = block(&rt);
    assert_eq!(block.last().map(String::as_str), Some("and 4 more keys"));
    assert!(!block.iter().any(|text| text.contains("mistral")));
    let link = rect_of(&rt, &more_key(pane(&rt))).expect("the link is drawn");
    click(&mut rt, link);
    settle(&mut rt, 3);
    assert!(
        rt.state
            .shown_panes(FIRST)
            .iter()
            .any(|(_, component)| *component == Component::SignIns)
    );
}

#[test]
fn a_key_whose_cost_is_not_set_here_has_no_button() {
    for size in [WIDE, NARROW] {
        let rt = drawn(Keys::Elsewhere, size);
        assert_eq!(
            block(&rt),
            [
                "NanoGPT",
                " \u{b7} 12 calls this month",
                "Say how it\u{2019}s paid on Workshop Desk.",
                "Groq",
                " \u{b7} 3 calls this month",
                "Say how it\u{2019}s paid on another computer.",
                "my-provider work",
                " \u{b7} 1 call this month",
            ]
        );
        for id in [NANO, "apikey:groq", WORK] {
            assert!(button(&rt, id).is_none(), "{id}");
        }
    }
}

/// A long name gives way: the calls and the button stay whole in the block.
#[test]
fn a_long_name_leaves_the_calls_and_the_button_in_sight() {
    for size in [WIDE, NARROW] {
        let rt = drawn(Keys::Long, size);
        let seen = rt.elements();
        let within = |rect: [f32; 4]| rect[0] >= 0. && rect[0] + rect[2] <= size.0;
        let calls = seen
            .iter()
            .find(|e| e.text.as_deref() == Some(" \u{b7} 1,204 calls this month"))
            .expect("the calls are drawn");
        assert!(
            calls.rect[2] > 100. && within(calls.rect),
            "{:?}",
            calls.rect
        );
        let button = button(&rt, NANO).expect("the button is drawn");
        assert!(button[2] > 100. && within(button), "{button:?}");
    }
}

/// Tab reaches each button and the link, and each is spoken with its key's
/// name.
#[test]
fn the_buttons_take_the_keyboard_and_say_whose_they_are() {
    let rt = drawn(Keys::Two, WIDE);
    for (id, name) in [(NANO, "NanoGPT"), (WORK, "My Provider work")] {
        let key = say_key(pane(&rt), id);
        let element = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key.as_str()))
            .expect("the button is drawn");
        assert!(element.focusable);
        assert_eq!(element.role, "button");
        assert_eq!(element.label, Some(format!("{} {name}", rules::SAY)));
    }
}

/// A key leaves the block once its cost is set. The keyboard then stands on the
/// next key's button, and on the pane once none is left.
#[test]
fn the_keyboard_moves_on_when_its_key_is_counted() {
    let mut rt = drawn(Keys::Two, WIDE);
    let pane = pane(&rt);
    let names = |rt: &mut Runtime<App>, ids: &[&str]| {
        rt.update(|s, _| {
            let Some(Ok(read)) = &mut s.data.spending.read else {
                panic!("the status is read")
            };
            let Sent::Read(listed) = &mut read.status.unknown_payer else {
                panic!("the keys are listed")
            };
            listed
                .items
                .retain(|key| ids.contains(&key.credential_id.as_str()));
        });
        settle(rt, 3);
    };
    let focused = |rt: &mut Runtime<App>| {
        let mut focused = None;
        rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
        focused
    };
    assert!(rt.accessibility_action(&say_key(pane, NANO), accesskit::Action::Focus, None));
    settle(&mut rt, 2);
    assert_eq!(focused(&mut rt), Some(say_key(pane, NANO)));
    names(&mut rt, &[WORK]);
    assert_eq!(focused(&mut rt), Some(say_key(pane, WORK)));
    names(&mut rt, &[]);
    assert_eq!(focused(&mut rt), Some(crate::holder::pane_key(pane)));
}
