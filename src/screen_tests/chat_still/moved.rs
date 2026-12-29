//! A Fonso moves to another computer while somebody reads its chat. That
//! computer's Chat Views counts anew, gives every entry another place, and has
//! other names for what it stored. What stands on the screen stays there.

use alfonso_chat::list::shared::{Answer, Stretch, View};

use super::listed::{Played, Plays, Seen, at_every_level, recorded};
use super::*;

/// How many entries the new computer sends first. So few that a pane that stands
/// further up has to have its place read.
const FIRST: usize = 5;

/// The whole chat as the other computer has it.
fn elsewhere(played: &Played) -> Answer {
    let list = played.rt.state.data.held_chat_list(&played.chat).unwrap();
    let held = list.held();
    let runs = held.runs(View::Full);
    let entries = runs.iter().flat_map(|run| run.entries.iter().copied());
    let mut answer = Answer::default();
    answer.log = "another computer".into();
    answer.stretches = vec![Stretch::new(None, None)];
    answer.entries = entries.cloned().collect();
    for (at, entry) in answer.entries.iter_mut().enumerate() {
        assert!(entry.message.is_some(), "{} is stored", entry.id);
        entry.id.push('\'');
        entry.place = format!("{at:06}");
    }
    answer.entries.extend(held.chat().cloned());
    for (entry, rev) in answer.entries.iter_mut().zip(1..) {
        entry.rev = rev;
    }
    answer.as_of = answer.entries.len() as u64;
    answer
}

/// The words in sight and where they stand.
fn words(seen: Vec<Seen>) -> Vec<(String, [i32; 4])> {
    let words = seen.into_iter().filter(|(_, words, _)| !words.is_empty());
    words.map(|(_, words, place)| (words, place)).collect()
}

fn moves(name: &str, level: Level, up: f32) {
    let (opened, notices) = recorded(name);
    let mut played = Played::new(&opened, level);
    for notice in &notices {
        played.hears(notice);
    }
    played.rests();
    if up > 0. {
        let scrolls = move |s: &mut App, tx: &mut rune::Tx| {
            tx.scroll_by(chat_area(s, 2), 0., -up);
        };
        played.rt.update(scrolls);
        settle(&mut played.rt, 6);
        assert_eq!(
            played.rt.scroll_at_bottom(&chat_area(&played.rt.state, 2)),
            Some(false)
        );
    }
    let before = words(played.in_sight());
    assert!(before.len() > 2, "{before:?}");

    let whole = elsewhere(&played);
    let chat = played.chat.clone();
    played.rt.update(|s, _| {
        s.data.reconnect_chat_list(&chat);
        s.data.open_chat_list_again(&chat, &whole, FIRST);
    });
    for frame in 0..60 {
        played
            .rt
            .update(|s, _| _ = s.data.serve_chat_list(&chat, &whole));
        tick(&mut played.rt);
        let now = words(played.in_sight());
        assert_eq!(now, before, "{name} at {level:?}, {up} up, frame {frame}");
    }
    let list = played.rt.state.data.held_chat_list(&chat).unwrap();
    let runs = list.held().runs(View::Full);
    let mut entries = runs.iter().flat_map(|run| &run.entries);
    assert!(
        entries.all(|entry| entry.id.ends_with('\'')),
        "it has moved"
    );
}

#[test]
fn a_chat_read_further_up_stands_still_when_its_fonso_moves() {
    at_every_level(|level| {
        for name in ["claude-code", "openai-responses", "pi"] {
            for up in [160., 330., 520., 900.] {
                moves(name, level, up);
            }
        }
    });
}

#[test]
fn a_chat_at_its_end_stands_still_when_its_fonso_moves() {
    at_every_level(|level| {
        for name in ["claude-code", "openai-responses", "pi"] {
            moves(name, level, 0.);
        }
    });
}
