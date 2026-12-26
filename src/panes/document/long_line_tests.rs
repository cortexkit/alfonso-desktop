//! A data file written as one line, as programs save them, is laid out in
//! pieces near sight, and is one line for the person all the same.

use std::sync::Arc;

use alfonso_core::history::Document;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::{active, open};
use crate::screen_tests::menus::{pick, secondary};
use crate::screen_tests::{settle, window_of};
use crate::state::{App, FIRST};

fn data(orchards: usize) -> String {
    let mut data = String::from("[");
    for n in 0..orchards {
        data.push_str(&format!("{{\"orchard\":\"Hillside {n}\",\"trees\":{n}}},"));
    }
    data + "\"the last walk\"]"
}

fn reader(text: &str, line: Option<u32>) -> Runtime<App> {
    let mut rt = window_of((1250., 850.));
    let bytes: Arc<[u8]> = Arc::from(text.as_bytes());
    rt.update(move |s, tx| {
        let document = Document::Held {
            known: None,
            name: "orchards.json".into(),
            mime: "application/json".into(),
            bytes: bytes.clone(),
        };
        open(s, document, Some(tx));
        if let Some(line) = line {
            let dialog = &mut s.windows.get_mut(tx.window_key()).dialog;
            let view = super::active_mut(dialog).expect("the reader is open");
            view.body = super::Body::source(&bytes, Some(line));
        }
    });
    settle(&mut rt, 4);
    rt
}

/// The pieces drawn of the line numbered `number`, from the top down.
fn drawn(rt: &Runtime<App>, number: usize) -> Vec<(String, [f32; 4], [f32; 4])> {
    let key = format!("source-code-{number}");
    let mut all: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|el| !el.exiting && el.key.as_deref() == Some(&key))
        .map(|el| (el.text.unwrap_or_default(), el.rect, el.visible))
        .collect();
    all.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
    all
}

#[test]
fn one_long_line_lays_out_only_the_pieces_near_sight() {
    let text = data(20_000);
    assert!(text.len() > 700_000);
    let rt = reader(&text, None);
    let pieces = drawn(&rt, 1);
    let bytes: usize = pieces.iter().map(|(words, ..)| words.len()).sum();
    assert!(bytes < 60_000, "{bytes} bytes were laid out");
    let shown: String = pieces.iter().map(|(words, ..)| words.as_str()).collect();
    assert!(text.starts_with(&shown), "the pieces follow one another");
    let numbers = rt
        .elements()
        .iter()
        .filter(|el| el.text.as_deref() == Some("1") && el.rect[2] == 48.)
        .count();
    assert_eq!(numbers, 1, "the line has one number");
}

#[test]
fn find_steps_to_a_match_deep_in_a_long_line() {
    let mut rt = reader(&data(20_000), None);
    let press = |rt: &mut Runtime<App>, key: Key, cmd: bool| {
        let mods = Mods {
            cmd,
            ctrl: cmd && !cfg!(target_os = "macos"),
            logo: cmd && cfg!(target_os = "macos"),
            ..Mods::default()
        };
        rt.key(KeyEvent { key, mods });
        settle(rt, 3);
    };
    press(&mut rt, Key::Command('f'), true);
    press(&mut rt, Key::Text("the last walk".into()), false);
    let mark = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("document-find-match-0") && el.role == "mark")
        .expect("the match is marked");
    assert!(mark.visible[3] > 0., "the match is in sight");
}

/// A copy across the pieces is the file as it stands, whatever was never
/// laid out between its ends.
#[test]
fn a_copy_of_a_long_line_has_no_break_where_the_pieces_meet() {
    let text = format!("before\n{}\nafter", data(5_000));
    let mut rt = reader(&text, None);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let serial = active(&rt.state, FIRST).unwrap().serial;
    let list = format!("{}-lines", super::find::source_scroll(serial));
    rt.update(|_, tx| tx.select_all_text(list));
    settle(&mut rt, 2);
    let (_, _, at) = drawn(&rt, 2).remove(0);
    secondary(&mut rt, at);
    pick(&mut rt, "Copy");
    assert_eq!(clipboard.content().unwrap().text(), text);
}

#[test]
fn a_line_after_a_long_one_is_opened_in_sight() {
    let text = format!("{}\nsecond\nthe third one", data(20_000));
    let rt = reader(&text, Some(3));
    let [(words, _, visible)] = &drawn(&rt, 3)[..] else {
        panic!("the third line isn't drawn");
    };
    assert_eq!(words, "the third one");
    assert!(visible[3] > 0., "the third line is out of sight");
}
