//! A step log scrolled far up in a long chat. The app holds only so much of a
//! chat, so what stands between the rows in sight and the chat's end can go
//! while somebody reads there. The rows must stay as they are, and the log must
//! still lead back to the chat's end.

use alfonso_chat::list::sample::Sample;
use alfonso_chat::list::shared::{Answer, Stretch, View};
use alfonso_core::wire::transcript::Key as ChatKey;
use rune::{Key, Runtime};
use serde_json::{Value, json};

use super::paired_reads::{drawn, window_with_recorder};
use super::{press_key, rect_of};
use crate::panes::step_log;
use crate::state::App;
use crate::views::Component;

const READ: &str = "session.chat_read";
const WATCH: &str = "session.chat_watch";

/// Replies with these numbers, as rows of a page.
fn replies(from: u64, to: u64) -> Vec<Value> {
    let row = |at: u64| {
        json!({
            "messageId": format!("m{at}"), "ordinal": at, "role": "assistant",
            "parts": [{"type": "text", "text": format!("Reply {at}")}],
        })
    };
    (from..=to).map(row).collect()
}

fn bytes(answer: &Answer) -> Vec<u8> {
    serde_json::to_vec(answer).unwrap()
}

/// The numbers of the steps that have a row, each with where the row stands.
fn rows(rt: &Runtime<App>, prefix: &str) -> Vec<(u64, [f32; 4])> {
    let elements = rt.elements().into_iter();
    let mut rows: Vec<_> = elements
        .filter(|element| !element.exiting)
        .filter_map(|element| {
            let number = element.key.as_deref()?.strip_prefix(prefix)?;
            Some((number.parse().ok()?, element.rect))
        })
        .collect();
    rows.sort_by_key(|(number, _)| *number);
    rows
}

/// The stretches of the chat that are held, each by where it begins and ends.
fn stretches(rt: &Runtime<App>, chat: &ChatKey) -> Vec<Stretch> {
    let follow = rt.state.data.chat_list(chat).expect("the chat is held");
    let runs = follow.held().runs(View::Full);
    runs.into_iter().map(|run| run.stretch).collect()
}

#[test]
fn a_log_scrolled_up_keeps_its_rows_when_the_chat_below_them_is_let_go() {
    for in_dialog in [false, true] {
        // The app holds 3,000 entries of a chat.
        let mut sample = Sample::of_page(&json!({"messages": replies(1, 2_950)}));
        let mut watch = None;
        let mut w = window_with_recorder(|s, agent, here| {
            s.show_pane_alone(agent.to_owned(), Component::StepLog);
            let sender = here.live_events(WATCH);
            sender.send(bytes(&sample.opening())).unwrap();
            watch = Some(sender);
        });
        let chat = w.rt.state.data.chat_of(&w.agent).unwrap();
        let newest = |n: u64| step_log::head_key(2, &format!("m{n}"));
        w.until("the log at its end", |rt| {
            rect_of(rt, &newest(2_950)).is_some()
        });
        let prefix = match in_dialog {
            true => "step-dialog-row-m",
            false => "step-log-head-2-m",
        };
        if in_dialog {
            let (chat, step) = (chat.clone(), "m100".to_owned());
            w.rt.update(|s, tx| {
                crate::dialog::step::open(s, 2, chat, step, "Clio".into(), tx);
            });
        } else {
            w.rt.update(|_, tx| crate::ui::focus(tx, crate::holder::pane_key(2)));
            press_key(&mut w.rt, Key::Home);
            for _ in 0..4 {
                press_key(&mut w.rt, Key::PageDown);
            }
        }
        w.until("a place far up", |rt| {
            rows(rt, prefix)
                .first()
                .is_some_and(|(first, _)| (10..200).contains(first))
        });
        w.idle();
        let before = rows(&w.rt, prefix);

        let entries = sample.opening().entries;
        let newer = sample.stores(&replies(2_951, 3_100));
        watch.as_ref().unwrap().send(bytes(&newer)).unwrap();
        for _ in 0..200 {
            w.rt.frame(0.);
            assert_eq!(rows(&w.rt, prefix), before, "in the dialog: {in_dialog}");
            if stretches(&w.rt, &chat).len() == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let held = stretches(&w.rt, &chat);
        assert_eq!(held.len(), 2, "the part in between was let go: {held:?}");
        for _ in 0..30 {
            w.rt.frame(0.);
            assert_eq!(rows(&w.rt, prefix), before, "in the dialog: {in_dialog}");
        }
        assert!(!drawn(&w.rt, "Reading\u{2026}"));

        // On the way down the hole is read again, and the log is at the chat's
        // end once more.
        let hole = Stretch::new(held[0].before.clone(), held[1].from.clone());
        let mut again = Answer::told(&newer.log, View::Full, newer.as_of, newer.as_of);
        again.after = None;
        again.entries = entries;
        again.entries.retain(|entry| hole.covers(&entry.place));
        assert!(!again.entries.is_empty());
        again.stretches = vec![hole];
        w.here.reply(READ, bytes(&again));
        if in_dialog {
            let list = rect_of(&w.rt, "step-dialog-list").unwrap();
            let [x, y, wide, high] = list;
            w.until("the chat in one piece", |_| true);
            for _ in 0..400 {
                w.rt.wheel(x + wide / 2., y + high / 2., -20. * high);
                w.rt.frame(0.);
                std::thread::sleep(std::time::Duration::from_millis(2));
                if rect_of(&w.rt, "step-dialog-row-m3100").is_some() {
                    break;
                }
            }
        } else {
            for _ in 0..400 {
                press_key(&mut w.rt, Key::End);
                w.rt.frame(0.);
                std::thread::sleep(std::time::Duration::from_millis(2));
                if rect_of(&w.rt, &newest(3_100)).is_some() {
                    break;
                }
            }
        }
        let last = rows(&w.rt, prefix).last().map(|(last, _)| *last);
        assert_eq!(last, Some(3_100), "in the dialog: {in_dialog}");
        assert_eq!(stretches(&w.rt, &chat).len(), 1);
    }
}
