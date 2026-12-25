use alfonso_core::wire::transcript::Key;
use rune::Runtime;
use serde_json::json;

use super::paired_reads::{self, Paired, REMOTE_WORDS, drawn};
use crate::chat::levels::Level;
use crate::state::App;
use crate::views::{self, Component, Node};

const WORDS: &str = "This chat can't be shown in the app.";
const PAGE: &[u8] = include_bytes!("../../fixtures/phone-reader-chat-not-readable-v1/01-page.json");

/// The side beside a worker's transcript. It makes reads of its own (the
/// session's context, its facts), which this window's recorder refuses, and
/// whether one of those answers is drawn yet depends on timing. These tests
/// are about the chat, so they leave the side out.
const SIDE: &str = "work-side";

fn assert_notice(rt: &Runtime<App>, scope: &str) {
    let mut found = false;
    for element in rt
        .elements()
        .into_iter()
        .filter(|item| !item.exiting && item.path.contains(scope) && !item.path.contains(SIDE))
    {
        for words in [element.text, element.label].into_iter().flatten() {
            found |= words == WORDS;
            for private in [
                "broca",
                "scope_owner_mismatch",
                "chat_not_readable",
                "refused",
            ] {
                assert!(
                    !words.to_lowercase().contains(private),
                    "a refusal word was drawn or spoken: {words}"
                );
            }
        }
    }
    assert!(found, "the private chat's notice was not drawn");
}

fn reads(window: &Paired, key: &Key) -> usize {
    window
        .here
        .asked()
        .iter()
        .filter(|asked| {
            asked.names(&key.1)
                && (asked.method.starts_with("session.transcript_")
                    || matches!(
                        asked.method.as_str(),
                        "session.details" | "session.display_watch"
                    ))
        })
        .count()
}

fn ten_minutes_later(window: &mut Paired, key: &Key, scope: &str) {
    window.idle();
    let before = reads(window, key);
    window.rt.frame(600.);
    window.idle();
    assert_eq!(
        reads(window, key),
        before,
        "the window read the refused chat again"
    );
    assert_notice(&window.rt, scope);
}

fn group(id: u64, agent: &str, pane: u64, component: Component) -> views::Child {
    views::Child {
        node: Node::Group {
            id,
            agent: agent.into(),
            root: Box::new(Node::pane(pane, component)),
        },
        size: views::Extent::Fr(1.),
    }
}

#[test]
fn chat_not_readable_notice_replaces_chat_at_every_level_and_leaves_the_other_chat_alone() {
    let mut window = paired_reads::window_with_recorder(|s, agent, here| {
        let other = s
            .model
            .agents
            .iter()
            .find(|a| a.id != agent)
            .unwrap()
            .id
            .clone();
        s.set_shown_root(Node::Split {
            axis: views::Axis::Row,
            children: vec![
                group(1, agent, 2, Component::Chat),
                group(3, &other, 4, Component::Chat),
            ],
        });
        here.refuse_when("session.transcript_page", json!({"session": agent}), PAGE)
            .reply_when(
                "session.transcript_page",
                json!({"session": other}),
                include_bytes!(
                    "../../fixtures/phone-reader-broca-renumber-v1/02-after-newest-page.json"
                )
                .as_slice(),
            );
    });
    let key = ("broca".into(), window.agent.clone());
    window.until(
        "the refused page and the other chat's recorded message",
        |rt| rt.state.data.chat_refused(&key) && drawn(rt, REMOTE_WORDS),
    );
    assert!(reads(&window, &key) > 0);
    assert!(window.rt.state.data.transcript(&key).is_none());
    let agent = window.agent.clone();
    for level in Level::ALL {
        window
            .rt
            .update(|s, _| s.chat_pick(crate::state::FIRST, &agent, level));
        window.rt.frame(0.);
        assert_notice(&window.rt, "/pane-2/");
        assert!(drawn(&window.rt, REMOTE_WORDS));
        assert!(super::rect_of(&window.rt, &crate::chat::pane::prompt_key(2)).is_some());
    }
    ten_minutes_later(&mut window, &key, "/pane-2/");
}

#[test]
fn chat_not_readable_notice_replaces_the_step_log() {
    let mut window = paired_reads::window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::StepLog);
        here.refuse_when("session.transcript_page", json!({"session": agent}), PAGE);
    });
    let key = ("broca".into(), window.agent.clone());
    window.until("the step log's refused page", |rt| {
        rt.state.data.chat_refused(&key)
    });
    assert_notice(&window.rt, "/pane-2/");
    assert!(reads(&window, &key) > 0);
    ten_minutes_later(&mut window, &key, "/pane-2/");
}

#[test]
fn archived_chat_names_the_alfonso_and_stops_reading() {
    let mut window = paired_reads::window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::Chat);
        here.refuse_when(
            "session.transcript_page",
            json!({"session": agent}),
            include_bytes!("../../fixtures/phone-reader-archived-v1/01-page-archived.json"),
        );
    });
    let key = ("broca".into(), window.agent.clone());
    let name = &window.rt.state.model.agent(&window.agent).unwrap().name;
    let words = format!("{name} is archived.");
    window.until("the named archive refusal", |rt| drawn(rt, &words));
    assert!(window.rt.state.data.chat_refused(&key));
    window.idle();
    let before = reads(&window, &key);
    assert!(before > 0);
    window.rt.frame(600.);
    window.idle();
    assert!(drawn(&window.rt, &words));
    assert_eq!(
        reads(&window, &key),
        before,
        "the archived chat was read again"
    );
}

#[test]
fn chat_not_readable_notice_replaces_the_workers_transcript() {
    let key = ("broca".into(), crate::dialog::work::scene::FIRST.into());
    let mut window = paired_reads::window_with_recorder(|s, _, here| {
        crate::dialog::work::scene::show(s, "details");
        here.refuse_when("session.transcript_page", json!({"session": key.1}), PAGE);
    });
    window.until("the worker's refused page", |rt| {
        rt.state.data.chat_refused(&key)
    });
    assert_notice(&window.rt, "work-dialog-body");
    assert!(!drawn(&window.rt, "Reading the plan first."));
    assert!(window.rt.state.data.transcript(&key).is_none());
    assert!(reads(&window, &key) > 0);
    ten_minutes_later(&mut window, &key, "work-dialog-body");
    assert!(drawn(
        &window.rt,
        "Token counts are unavailable for this chat."
    ));
    assert!(drawn(&window.rt, "gpt-6.1-sol"));
}

#[test]
fn chat_not_readable_keeps_local_outbox_status_and_delete() {
    use alfonso_core::wire::outbox::{self, SendState};

    let mut window = paired_reads::window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::Chat);
        for (id, words, state) in [
            (
                "local-not-sent",
                "Please check the plan.",
                SendState::NotSent("the session did not take the message".into()),
            ),
            (
                "local-accepted",
                "Please check the notes too.",
                SendState::Taken,
            ),
        ] {
            let mut sent = outbox::refused(agent, words.into(), Vec::new(), "", s.model.now);
            sent.id = id.into();
            sent.session = agent.into();
            sent.harness = "broca".into();
            sent.state = state;
            s.data.outbox.sent.push(sent);
        }
        here.refuse_when("session.transcript_page", json!({"session": agent}), PAGE);
    });
    let key = ("broca".into(), window.agent.clone());
    window.until("the chat refusal", |rt| rt.state.data.chat_refused(&key));
    assert_notice(&window.rt, "/pane-2/");
    let failed = "The session did not take the message.";
    let line_y = super::top_of(&window.rt, WORDS).unwrap();
    let send_y = super::top_of(&window.rt, failed).expect("the outbox refusal line was not drawn");
    assert!(send_y > line_y);
    assert!(super::top_of(&window.rt, alfonso_core::wire::unsent::COULDNT_BE_SENT).is_some());
    assert!(super::rect_of(&window.rt, "sent-edit-local-not-sent").is_some());
    let delete =
        super::rect_of(&window.rt, "sent-delete-local-not-sent").expect("Delete is offered");
    super::click(&mut window.rt, delete);
    super::settle(&mut window.rt, 3);
    assert_notice(&window.rt, "/pane-2/");
    assert!(!drawn(&window.rt, failed));
    assert!(window.rt.state.data.outbox.get("local-not-sent").is_none());

    assert!(drawn(&window.rt, "Sent ·"));
    window.rt.frame(3600.);
    window.idle();
    assert!(drawn(&window.rt, "Please check the notes too."));
    assert!(drawn(&window.rt, "Sent ·"));
    assert!(!drawn(&window.rt, "May not have arrived"));
    assert_eq!(
        window
            .rt
            .state
            .data
            .outbox
            .get("local-accepted")
            .unwrap()
            .state,
        SendState::Taken
    );
}
