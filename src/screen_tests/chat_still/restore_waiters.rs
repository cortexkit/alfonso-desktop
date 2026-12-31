use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use alfonso_chat::list::shared::{Answer, View};
use alfonso_core::drafts::sent_key;
use alfonso_core::views::{Component, Node};
use alfonso_core::wire::outbox::{Outbox, SendState, new_sent};
use alfonso_core::wire::transcript::Key as ChatKey;
use subc_client_rs::CallError;

use super::*;
use crate::chat::{served, subject::Subject};
use crate::source::quick_sessions::{area, chats};
use crate::state::{FIRST, Options};

mod outbox;

const LISTS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/fixtures/chat-restore-waiters-v1.2/thal-waiters-v1.2-468628ae.json"
));
const REFUSALS: &str =
    include_str!("../../../fixtures/chat-restore-unknown/thal-restore-ee2fbfe6.json");
const AT: i64 = 1_798_665_812_765;
const UNKNOWN: &str = "May not have arrived";

struct Saved(PathBuf);

impl Saved {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "alfonso-restore-waiters-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn keep(&self, outbox: &Outbox, owner: &str) {
        let kept = outbox.kept();
        let drafts = json!({ (sent_key(owner)): { "sent": kept[owner] }});
        std::fs::write(
            self.0.join("drafts.json"),
            serde_json::to_vec(&drafts).unwrap(),
        )
        .unwrap();
    }
}

impl Drop for Saved {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Window {
    rt: Runtime<App>,
    chat: ChatKey,
    owner: String,
    quick: bool,
}

impl Window {
    fn open(saved: &Saved, quick: bool, level: Level, list: &Answer) -> Self {
        let _ = crate::state::OPTIONS.set(Options {
            sample: true,
            ..Options::default()
        });
        let config = saved.0.clone();
        let mut rt = crate::app()
            .init(move || {
                App::with_config(
                    Options {
                        sample: true,
                        ..Options::default()
                    },
                    Some(&config),
                    true,
                )
            })
            .headless_runtime((1280., 920.), rune::Env::new(false, 1.));
        let (mut chat, mut owner) = (ChatKey::default(), String::new());
        rt.update(|s, _| {
            s.chat_sends = Some(Vec::new());
            if quick {
                let (_, scene) = crate::scene_table::picture_scenes()
                    .iter()
                    .find(|(name, _)| *name == "quick-session")
                    .unwrap();
                scene(s);
                let shown = area::visit(s, FIRST).expect("the quick session is open");
                let key = shown.shown.chat.clone();
                owner = Subject::quick(&key).key().to_owned();
                chat = key.listed();
                chats::set_level(s, FIRST, &key, level);
            } else {
                owner = s.model.agents[0].id.clone();
                chat = ("opencode2".into(), "restore-waiter".into());
                served::lives_in(s, &owner, &chat);
                s.show_alone(owner.clone());
                s.set_shown_root(Node::Group {
                    id: 1,
                    agent: owner.clone(),
                    root: Box::new(Node::pane(2, Component::Chat)),
                });
                s.chat_pick(FIRST, &owner, level);
            }
            s.data.hold_chat_as(&chat, list, AT);
        });
        Self {
            rt,
            chat,
            owner,
            quick,
        }
    }

    fn outbox(&self) -> &Outbox {
        let data = &self.rt.state.data;
        if self.quick {
            &data.quick_sessions.chats.sent
        } else {
            &data.outbox
        }
    }

    fn record_refusal(&mut self, id: &str, words: &str, answer: &Value) {
        self.rt.update(|s, _| {
            let outbox = if self.quick {
                &mut s.data.quick_sessions.chats.sent
            } else {
                &mut s.data.outbox
            };
            record_refusal(outbox, &self.owner, &self.chat, id, words, answer);
        });
    }

    fn shown(&self, words: &str) -> usize {
        self.rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
            .count()
    }

    #[track_caller]
    fn check(&mut self, list: &Answer, id: &str, words: &str, unknown: bool) {
        let state = unknown.then_some(SendState::Unconfirmed);
        let delete = format!("sent-delete-{id}");
        // The quick session here is read-only, so it draws status without buttons.
        let offers_delete = unknown && !self.quick;
        for _ in 0..60 {
            tick(&mut self.rt);
            if self.outbox().get(id).map(|sent| sent.state) == state
                && self.shown(words) == 1
                && rect_of(&self.rt, &delete).is_some() == offers_delete
                && self.shown(UNKNOWN) == usize::from(unknown)
            {
                break;
            }
        }
        let held = self
            .rt
            .state
            .data
            .held_chat_list(&self.chat)
            .unwrap()
            .held();
        assert_eq!(
            held.resume(list.view),
            Some((list.log.as_str(), list.as_of))
        );
        assert_eq!(
            held.entry(id).is_none(),
            unknown,
            "where the message came from"
        );
        assert_eq!(self.outbox().get(id).map(|sent| sent.state), state);
        assert_eq!(self.shown(words), 1, "the message must stand exactly once");
        assert_eq!(self.shown(UNKNOWN), usize::from(unknown));
        assert_eq!(rect_of(&self.rt, &delete).is_some(), offers_delete);
        for forbidden in ["Not sent", "Delivered", "Sending", "Send again"] {
            assert_eq!(self.shown(forbidden), 0, "unexpected {forbidden}");
        }
        assert!(self.rt.state.chat_send_operations.is_empty());
        assert!(self.rt.state.chat_sends.as_ref().unwrap().is_empty());
        assert!(crate::gate::take_attempted().is_empty());
        assert!(crate::gate::take_authorized().is_empty());
    }

    fn new_watch(&mut self, opening: &Answer) {
        self.rt.update(|s, _| {
            s.data.reconnect_chat_list(&self.chat);
            s.data.tell_sample_watch(&self.chat, opening);
        });
    }
}

fn record_refusal(
    outbox: &mut Outbox,
    owner: &str,
    chat: &ChatKey,
    id: &str,
    words: &str,
    answer: &Value,
) {
    let mut sent = new_sent(owner, chat, words.into(), Vec::new(), AT, false, None);
    sent.id = id.into();
    let reply = CallError::Module(serde_json::from_value(answer.clone()).unwrap());
    let delivery = sent.recorded_delivery(Err(reply));
    outbox.enqueue(sent);
    outbox.apply_delivery_at(id, delivery, AT);
}

fn replay(quick: bool) {
    let lists: Value = serde_json::from_str(LISTS).unwrap();
    let refusals: Value = serde_json::from_str(REFUSALS).unwrap();
    for form in ["held", "queued"] {
        let id = format!("app-{form}-waiting-at-backup");
        let words = format!("Sample {form}: waiting-at-backup");
        for (view, level) in [("full", Level::Everything), ("simple", Level::Conversation)] {
            let restored: Answer =
                serde_json::from_value(lists[form]["restore"][view].clone()).unwrap();
            let undone: Answer = serde_json::from_value(lists[form]["undo"][view].clone()).unwrap();
            assert_eq!(
                restored.view,
                if view == "full" {
                    View::Full
                } else {
                    View::Simple
                }
            );
            let saved = Saved::new();
            let mut shown = Window::open(&saved, quick, level, &restored);
            shown.record_refusal(&id, &words, &refusals["restore"][form]["direct"]);
            shown.check(&restored, &id, &words, true);
            saved.keep(shown.outbox(), &shown.owner);

            shown.new_watch(&undone);
            shown.check(&undone, &id, &words, false);
            drop(shown);

            let mut reopened = Window::open(&saved, quick, level, &restored);
            reopened.check(&restored, &id, &words, true);
            reopened.new_watch(&undone);
            reopened.check(&undone, &id, &words, false);
        }
    }
}

#[test]
fn chat_beside_replays_restore_waiters_through_undo_and_reopening() {
    replay(false);
}

#[test]
fn chat_beside_replays_restore_waiters_in_a_quick_session() {
    replay(true);
}

#[test]
fn chat_beside_quick_session_delete_puts_away_only_the_local_message() {
    use crate::source::quick_sessions::{
        recorders::{Archive, Kind, row},
        tests::{A, Rig, row_key},
    };

    let lists: Value = serde_json::from_str(LISTS).unwrap();
    let restore = &lists["held"]["restore"]["full"];
    let refusals: Value = serde_json::from_str(REFUSALS).unwrap();
    let id = "app-held-waiting-at-backup";
    let mut rig = Rig::with_service_sized((1280., 920.));
    rig.rt.update(|s, _| {
        crate::screen_tests::paired_reads::live_sample_fleet(s);
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 4,
            ready: 4,
        };
    });
    let recorder = rig.pair("fa", A);
    recorder.script.set_rows(vec![row(A, "Studio", "qs_a")]);
    rig.show_sessions(1, true);
    rig.until("the session listed", |rig| rig.rows(1, A) == ["qs_a"]);
    rig.ready_paired(A, &recorder);
    recorder
        .script
        .queue_made_watch("session.chat_watch", vec![restore.clone()]);
    recorder
        .script
        .queue_reply(Archive::ChatV2, "model-runner-02-details");
    rig.rt
        .update(|s, _| assert!(area::open_chat(s, FIRST, &row_key(A, "qs_a"))));
    let chat = area::visit(&rig.rt.state, FIRST)
        .unwrap()
        .shown
        .chat
        .clone();
    let listed = chat.listed();
    rig.until("the writable chat with the restored list", |rig| {
        let s = &rig.rt.state;
        chats::writes_in(s, FIRST, &chat)
            && s.data.held_chat_list(&listed).is_some_and(|follow| {
                follow
                    .held()
                    .resume(View::Full)
                    .is_some_and(|(log, _)| log == restore["log"])
            })
    });
    rig.rt.update(|s, _| {
        record_refusal(
            &mut s.data.quick_sessions.chats.sent,
            Subject::quick(&chat).key(),
            &listed,
            id,
            "Sample held: waiting-at-backup",
            &refusals["restore"]["held"]["direct"],
        );
    });
    let delete = format!("sent-delete-{id}");
    rig.until("Delete offered", |rig| rect_of(&rig.rt, &delete).is_some());
    let controls: Vec<_> = rig
        .rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role == "button")
        .filter_map(|e| e.key)
        .filter(|key| key.starts_with("sent-"))
        .collect();
    assert_eq!(controls.as_slice(), std::slice::from_ref(&delete));
    assert!(top_of(&rig.rt, UNKNOWN).is_some());

    let control = rect_of(&rig.rt, &delete).unwrap();
    click(&mut rig.rt, control);
    rig.until("the local copy removed", |rig| {
        rig.host().chats.sent.get(id).is_none() && rect_of(&rig.rt, &delete).is_none()
    });
    assert!(top_of(&rig.rt, "Sample held: waiting-at-backup").is_none());
    assert!(
        recorder
            .take_captured()
            .iter()
            .all(|request| !matches!(request.kind, Kind::Change(_)))
    );
    assert!(crate::gate::take_attempted().is_empty());
}
