use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

use alfonso_core::gate::Gate;
use alfonso_core::model::{Closing, ThreadEntry};
use rune::{Env, Runtime};
use serde_json::{Value, json};

use super::*;
use crate::{
    AskScene, ask_scene,
    screen_tests::{rect_of, settle},
    state::Options,
};

const FILE: &str = "ask-replies-seen.json";

struct Config {
    root: PathBuf,
}

impl Config {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "alfonso-ask-seen-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        Self { root }
    }

    fn file(&self) -> PathBuf {
        self.root.join(FILE)
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn window(config: &Config, scripted: bool) -> Runtime<App> {
    let root = config.root.clone();
    let options = Options {
        sample: true,
        ..Options::default()
    };
    let _ = crate::state::OPTIONS.set(options.clone());
    crate::app()
        .init(move || {
            let mut s = App::with_config(options, Some(&root), scripted);
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(&s));
            if scripted {
                s.windows.first_mut().gate.look_only();
            }
            s
        })
        .headless_runtime((1400., 900.), Env::new(false, 1.))
}

fn marked(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key.filter(|k| k.starts_with("ask-new-")))
        .collect()
}

fn shown(rt: &Runtime<App>) -> (String, i64) {
    let ask = rt.state.model.asks.last().unwrap();
    (ask.id.clone(), ask.thread.last().unwrap().at_ms)
}

#[test]
fn opening_a_new_reply_clears_its_new_mark_and_saves_the_seen_time() {
    let config = Config::new();
    let mut rt = window(&config, false);
    assert!(!config.file().exists());
    rt.update(|s, _| {
        ask_scene(s, AskScene::Replied);
        s.close_dialog(crate::state::FIRST);
    });
    settle(&mut rt, 3);
    let (id, at) = shown(&rt);
    let replied = format!("ask-replied-{id}");
    assert!(
        rect_of(&rt, &replied).is_some(),
        "the Needs card marks the unseen reply"
    );
    let first = id.clone();
    rt.update(move |s, _| {
        assert!(open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &first
        ))
    });
    settle(&mut rt, 3);
    assert!(
        !marked(&rt).is_empty(),
        "the first opening marks the unseen reply"
    );

    let reopen = id.clone();
    rt.update(move |s, _| {
        s.close_dialog(crate::state::FIRST);
        open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &reopen,
        );
    });
    settle(&mut rt, 3);
    assert!(
        marked(&rt).is_empty(),
        "a seen reply is still marked New on reopening"
    );
    assert!(
        rect_of(&rt, &replied).is_none(),
        "the Needs card still marks the seen reply"
    );
    assert!(rt.state.panes.needs.reply_seen(&id, at));
    assert_eq!(
        serde_json::from_slice::<Value>(&std::fs::read(config.file()).unwrap()).unwrap(),
        json!({(id.clone()): at})
    );
    let reopened = window(&config, false);
    assert!(reopened.state.panes.needs.reply_seen(&id, at));
}

// An Alfonso's own Asks pane lists the same asks as the Asks page. It read
// every reply as seen, so its cards never said who had replied.
#[test]
fn an_alfonsos_asks_pane_marks_a_reply_until_its_ask_is_opened() {
    let config = Config::new();
    let mut rt = window(&config, false);
    rt.update(|s, _| {
        ask_scene(s, AskScene::Replied);
        s.close_dialog(crate::state::FIRST);
        let agent = s.model.asks.last().unwrap().agent.clone();
        s.show_pane_alone(agent, alfonso_core::views::Component::Asks);
    });
    settle(&mut rt, 3);
    let (id, _) = shown(&rt);
    let replied = format!("ask-replied-{id}");
    assert!(
        rect_of(&rt, &replied).is_some(),
        "the Asks pane's card does not mark the unseen reply"
    );
    let opens = id.clone();
    rt.update(move |s, _| {
        assert!(open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &opens
        ))
    });
    settle(&mut rt, 3);
    rt.update(|s, _| s.close_dialog(crate::state::FIRST));
    settle(&mut rt, 3);
    assert!(
        rect_of(&rt, &replied).is_none(),
        "the Asks pane's card still marks a reply that was opened"
    );
}

#[test]
fn a_newer_ask_reply_is_new_again_but_an_older_thread_cannot_move_the_mark_back() {
    let config = Config::new();
    let mut rt = window(&config, false);
    rt.update(|s, _| ask_scene(s, AskScene::Replied));
    settle(&mut rt, 3);
    let (id, first) = shown(&rt);
    let next = first + 30_000;
    let reopen = id.clone();
    rt.update(move |s, _| {
        s.close_dialog(crate::state::FIRST);
        s.model.asks.last_mut().unwrap().thread.push(ThreadEntry {
            who: "agent".into(),
            text: "A newer note arrived.".into(),
            at_ms: next,
            attachments: Vec::new(),
            delivered_ms: None,
        });
        assert!(open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &reopen
        ));
    });
    settle(&mut rt, 3);
    let last = rt.state.model.asks.last().unwrap().thread.len() - 1;
    assert_eq!(marked(&rt), [format!("ask-new-{last}")]);
    assert_eq!(rt.state.panes.needs.seen_replies.get(&id), Some(next));
    let reopen = id.clone();
    rt.update(move |s, _| {
        s.close_dialog(crate::state::FIRST);
        s.model.asks.last_mut().unwrap().thread.pop();
        assert!(open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &reopen
        ));
    });
    settle(&mut rt, 3);
    assert!(marked(&rt).is_empty());
    assert_eq!(rt.state.panes.needs.seen_replies.get(&id), Some(next));
}

#[test]
fn a_temporarily_unlisted_open_question_keeps_both_reply_marks() {
    let config = Config::new();
    let mut rt = window(&config, false);
    let first = String::from("ask_example_a");
    let second = String::from("ask_example_b");
    let open_named = |s: &mut App, id: &str| {
        assert!(open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            id
        ));
    };
    rt.update(|s, _| {
        ask_scene(s, AskScene::Replied);
        s.close_dialog(crate::state::FIRST);
        let ask = s.model.asks.last_mut().unwrap();
        ask.id = first.clone();
        let mut next = ask.thread.last().unwrap().clone();
        assert_eq!(next.who, "agent");
        next.text = "Second reply".into();
        next.at_ms += 1000;
        ask.thread.push(next);
        open_named(s, &first);
    });
    settle(&mut rt, 4);
    let (_, at) = shown(&rt);
    assert!(rt.state.panes.needs.reply_seen(&first, at));
    rt.update(|s, _| {
        s.close_dialog(crate::state::FIRST);
        open_named(s, &first);
    });
    settle(&mut rt, 4);
    assert!(marked(&rt).is_empty());
    let saved = rt.state.model.asks.last().unwrap().clone();
    rt.update(|s, _| {
        s.close_dialog(crate::state::FIRST);
        s.model.asks.last_mut().unwrap().id = second.clone();
        open_named(s, &second);
    });
    settle(&mut rt, 4);
    assert!(rt.state.panes.needs.reply_seen(&second, at));
    rt.update(|s, _| {
        s.close_dialog(crate::state::FIRST);
        s.model.asks.push(saved.clone());
        open_named(s, &first);
    });
    settle(&mut rt, 4);
    let badges = marked(&rt);
    assert!(
        badges.is_empty(),
        "previously read replies marked New after temporary omission: {badges:?}"
    );
}

#[test]
fn an_unseen_reply_in_a_closed_ask_is_not_marked_new() {
    let config = Config::new();
    let mut rt = window(&config, false);
    rt.update(|s, _| {
        ask_scene(s, AskScene::Replied);
        let ask = s.model.asks.pop().unwrap();
        let row = ClosedAsk {
            id: ask.id.clone(),
            question: ask.q.clone(),
            outcome: "dismissed".into(),
            answer: None,
            closed_at: s.model.now,
            ..ClosedAsk::default()
        };
        open_closed(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &ask.agent,
            &row,
        );
        read_asked(s, crate::state::FIRST, true);
        let closing = Closing::Dismissed {
            at: row.closed_at,
            note: None,
        };
        land_closed(s, &row.id, Ok(Some((ask, closing))));
    });
    settle(&mut rt, 3);
    assert!(
        rect_of(&rt, "ask-bubble-1").is_some(),
        "the reply was drawn"
    );
    assert!(marked(&rt).is_empty());
}

#[test]
fn a_scripted_ask_dialog_writes_no_seen_file_and_leaves_the_reply_new() {
    let config = Config::new();
    let mut rt = window(&config, true);
    assert!(rt.state.windows.first().gate.looks_only());
    rt.update(|s, _| ask_scene(s, AskScene::Replied));
    settle(&mut rt, 3);
    let (id, at) = shown(&rt);
    assert!(!marked(&rt).is_empty());
    assert!(!rt.state.panes.needs.reply_seen(&id, at));
    assert!(!config.file().exists());
}
