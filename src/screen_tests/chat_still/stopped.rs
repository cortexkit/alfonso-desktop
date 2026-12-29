//! The words that the person stopped the Fonso at, in a real window over the
//! recorded chat of `fixtures/chat-list-stopped-v2`.

use std::collections::HashMap;

use alfonso_chat::list::shared::Answer;

use super::listed::{Played, Plays, at_every_level};
use super::*;
use crate::screen_tests::menus::{labels, secondary};
use crate::state::FIRST;

const WORDS: &str = "The second part is";
const LINE: &str = "Stopped. The model didn’t get this part of the reply.";

fn told() -> HashMap<String, Vec<Answer>> {
    let path = "/fixtures/chat-list-stopped-v2/stopped.json";
    let told = std::fs::read(format!("{}{path}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    serde_json::from_slice(&told).unwrap()
}

/// The words `text` where the chat shows them.
fn drawn(rt: &Runtime<App>, text: &str) -> Option<rune::ElementInfo> {
    let mut all = rt.elements().into_iter();
    all.find(|e| !e.exiting && e.text.as_deref().is_some_and(|own| own.trim() == text))
}

/// How strongly an element is drawn, with what it stands in.
fn strength(rt: &Runtime<App>, element: &rune::ElementInfo) -> f32 {
    let around = |e: &rune::ElementInfo| element.path.starts_with(&format!("{}/", e.path));
    let within = rt.elements().into_iter().filter(around);
    within.map(|e| e.opacity).product::<f32>() * element.opacity
}

#[test]
fn they_stand_faint_until_the_chat_goes_on_and_can_only_be_copied() {
    at_every_level(|level| {
        let told = told();
        let mut played = Played::new(&told["opened"][0], level);
        for (when, notices) in [("written", &told["written"]), ("stopped", &told["stopped"])] {
            for notice in notices {
                played.hears(notice);
                let what = format!("words that are {when} at {level:?}");
                let mut words = Words::default();
                let seen = watch_for(&mut played.rt, &what, 60, &mut words);
                assert!(seen.step <= STEP, "{what}: {} by {}", seen.row, seen.step);
                assert!(words.faults.is_empty(), "{:?}", words.faults);
            }
            if level == Level::Conversation {
                assert!(drawn(&played.rt, WORDS).is_none(), "{when}");
            }
        }
        played.rests();
        let rt = &mut played.rt;
        if level == Level::Conversation {
            // While a passage is written nobody knows yet whether it is for the
            // person, so this level never showed these words.
            assert!(drawn(rt, WORDS).is_none() && drawn(rt, LINE).is_none());
            return;
        }
        let words = drawn(rt, WORDS).unwrap_or_else(|| panic!("the words at {level:?}"));
        let line = drawn(rt, LINE).unwrap_or_else(|| panic!("the line at {level:?}"));
        assert!(strength(rt, &words) < 0.7, "{level:?}");
        assert!(strength(rt, &line) > 0.95, "the line reads as any other");
        assert!(line.rect[1] > words.rect[1], "the line is under them");

        secondary(rt, words.rect);
        assert_eq!(labels(rt), ["Copy message"], "{level:?}");
        press_key(rt, Key::Escape);
        settle(rt, 3);

        // The key that quotes the newest reply takes the one before them.
        rt.update(|_, tx| tx.focus(pane_key(2), true));
        settle(rt, 2);
        press_text(rt, "q");
        let quotes = &rt.state.chat_editor(FIRST, &played.agent).unwrap().editor;
        assert!(
            quotes
                .draft
                .quotes
                .iter()
                .all(|one| !one.quote.contains(WORDS)),
            "{level:?}"
        );

        for notice in &told["goesOn"] {
            played.hears(notice);
        }
        played.rests();
        let rt = &played.rt;
        assert!(drawn(rt, WORDS).is_none() && drawn(rt, LINE).is_none());
    });
}
