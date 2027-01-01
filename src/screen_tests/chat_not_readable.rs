use alfonso_core::wire::transcript::Key;
use rune::Runtime;
use serde_json::json;
use std::time::Duration;

use super::paired_reads::{self, Paired, REMOTE_WORDS, drawn};
use crate::chat::levels::Level;
use crate::shown::ShownBy;
use crate::source::reach::fake::refusal;
use crate::state::App;
use crate::views::{self, Component, Node};

const WORDS: &str = "This chat can’t be shown in the app.";
const PAGE: &[u8] = include_bytes!("../../fixtures/phone-reader-chat-not-readable-v1/01-page.json");
const UNKNOWN: &[u8] = include_bytes!(
    "../../fixtures/phone-reader-quick-session-v1/model-runner-07-page-never-held.json"
);
const WATCH: &str = "session.chat_watch";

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
                    || asked.method.starts_with("session.chat_")
                    || asked.method == "session.details")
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
        here.events("session.chat_watch", Vec::new());
        here.end_watch("session.chat_watch", Err(refusal(PAGE)));
    });
    let key = ("broca".into(), window.agent.clone());
    window.until("the step log's refused list", |rt| {
        rt.state.data.chat_list_is_forbidden(&key)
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
fn a_retired_fonsos_open_pane_stops_asking_for_its_chat() {
    use alfonso_core::wire::{fleet::IdentityUpdate, residence};

    let mut window = paired_reads::window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::Chat);
        s.chats.remove(agent);
        here.reply_when(
            "session.transcript_page",
            json!({"session": agent}),
            include_bytes!(
                "../../fixtures/phone-reader-broca-renumber-v1/02-after-newest-page.json"
            ),
        );
    });
    let agent = window.agent.clone();
    let key = ("broca".into(), agent.clone());
    let here = window.here.clone();
    window.until("the active chat and its watch", |rt| {
        drawn(rt, REMOTE_WORDS) && here.watching_method(WATCH)
    });
    window.idle();
    let before = reads(&window, &key);

    // The registry and Agent Coordination both stop listing the retired Fonso.
    let retired = agent.clone();
    window
        .rt
        .state
        .live
        .as_ref()
        .unwrap()
        .queue_for_test(move |data| {
            let remaining = data
                .fleet
                .agents
                .values()
                .filter(|row| row.agent_id != retired)
                .cloned()
                .collect();
            data.apply_fleet_identity(IdentityUpdate::Listed(remaining));
            let notice = json!({"kind": "changes", "cursor": "test:2", "final": true,
            "agents": [{"agentId": retired, "removed": true}]});
            data.apply_residences(residence::Update::Notice(residence::notice_for_tests(
                notice.to_string().as_bytes(),
            )));
        });
    window.until("the open pane no longer drawing the retired Fonso", |rt| {
        rt.state.agent(&agent).is_none() && !drawn(rt, REMOTE_WORDS)
    });
    assert!(super::rect_of(&window.rt, "pane-2").is_some());

    window.here.events(WATCH, Vec::new());
    window.here.end_watches();
    for _ in 0..4 {
        // The chat service no longer knows the retired Fonso's session.
        window.here.end_watch(
            WATCH,
            Err(alfonso_core::wire::conn::PairedError::Refused {
                code: "session_unknown".into(),
                message: "no such session".into(),
                detail: None,
            }),
        );
        window.idle();
        window
            .rt
            .update(|s, _| s.data.let_chat_lists_time_pass(Duration::from_secs(30)));
    }
    window.idle();
    assert_eq!(
        reads(&window, &key),
        before,
        "the retired chat was asked for again"
    );
    assert!(!drawn(&window.rt, "This chat is no longer kept."));
}

fn pass_chat_time(window: &mut Paired, seconds: u64) {
    window.idle();
    window.rt.update(|s, _| {
        s.data
            .let_chat_lists_time_pass(Duration::from_secs(seconds));
    });
}

fn watches(window: &Paired, session: &str) -> usize {
    window
        .here
        .asked()
        .iter()
        .filter(|asked| asked.method == WATCH && asked.names(session))
        .count()
}

#[test]
fn a_new_fonsos_chat_starts_following_when_the_session_is_created() {
    let mut window = paired_reads::window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::Chat);
        s.chats.remove(agent);
        s.data.pause_chat_list_clock();
        here.refuse_when(
            "session.transcript_page",
            json!({"session": agent}),
            UNKNOWN,
        );
    });
    let agent = window.agent.clone();
    let key = ("broca".into(), agent.clone());
    let here = window.here.clone();
    window.until("the first watch for the new Fonso", |_| {
        here.watching_method(WATCH)
    });
    pass_chat_time(&mut window, 2);
    window.until("Chat Views still not knowing the new session", |rt| {
        rt.state.data.chat_list_words(&key).is_some()
    });
    assert!(window.rt.state.data.fonso_chat_words(&key).is_none());
    assert_eq!(watches(&window, &agent), 2);

    here.replace_reply_when("session.transcript_page", json!({"session": agent}), CHAT);
    pass_chat_time(&mut window, 8);
    window.until("the new Fonso's chat", |rt| drawn(rt, REMOTE_WORDS));
    assert!(watches(&window, &agent) > 2);
}

#[test]
fn a_fonsos_chat_follows_again_after_its_service_restarts() {
    let mut window = paired_reads::window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::Chat);
        s.chats.remove(agent);
        s.data.pause_chat_list_clock();
        here.reply_when("session.transcript_page", json!({"session": agent}), CHAT);
    });
    let agent = window.agent.clone();
    let here = window.here.clone();
    window.until("the established chat", |rt| drawn(rt, REMOTE_WORDS));
    let before = watches(&window, &agent);
    let newest = "The chat service is back.";
    here.refuse_subscribe(WATCH, refusal(UNKNOWN));
    here.chat_watch_drops(&agent, |chat| {
        chat.stores(&[json!({
            "messageId": "after-restart", "role": "user",
            "parts": [{"type": "text", "text": newest}]
        })])
    });
    pass_chat_time(&mut window, 2);
    window.until("the first watch after the restart", |_| {
        here.asked()
            .iter()
            .filter(|asked| asked.method == WATCH && asked.names(&agent))
            .count()
            > before
    });
    assert!(!drawn(&window.rt, newest));
    let retries = watches(&window, &agent);
    pass_chat_time(&mut window, 8);
    window.until("the new message after the service returns", |rt| {
        drawn(rt, newest)
    });
    assert!(watches(&window, &agent) > retries);
}

#[test]
fn chat_not_readable_notice_replaces_the_workers_transcript() {
    let key = ("broca".into(), crate::dialog::work::scene::FIRST.into());
    let mut window = paired_reads::window_with_recorder(|s, _, here| {
        crate::dialog::work::scene::show(s, "details");
        // The scene holds the chat, which is read from the start here.
        ShownBy::quiet(&mut s.data.chat_lists).forget_all();
        here.refuse_when("session.transcript_page", json!({"session": key.1}), PAGE);
    });
    window.until("the worker's refused page", |rt| {
        rt.state.data.chat_refused(&key)
    });
    assert_notice(&window.rt, "work-dialog-body");
    assert!(!drawn(&window.rt, "Reading the plan first."));
    assert!(reads(&window, &key) > 0);
    ten_minutes_later(&mut window, &key, "work-dialog-body");
    assert!(drawn(
        &window.rt,
        "Token counts are unavailable for this chat."
    ));
    assert!(drawn(&window.rt, "GPT-6.1 Sol"));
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

const ARCHIVED: &[u8] =
    include_bytes!("../../fixtures/phone-reader-archived-v1/01-page-archived.json");
const CHAT: &[u8] =
    include_bytes!("../../fixtures/phone-reader-broca-renumber-v1/02-after-newest-page.json");

/// The focused Fonso's chat on screen, refused with `refusal`, once it says
/// `words`. From now on it could be read.
fn refused(refusal: &'static [u8], words: impl Fn(&str) -> String) -> (Paired, Key, String) {
    let mut window = paired_reads::window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::Chat);
        s.chats.remove(agent);
        here.refuse_when(
            "session.transcript_page",
            json!({"session": agent}),
            refusal,
        );
    });
    let key: Key = ("broca".into(), window.agent.clone());
    let words = words(&window.rt.state.model.agent(&window.agent).unwrap().name);
    window.until("the refusal", |rt| drawn(rt, &words));
    let pattern = json!({"session": window.agent});
    window
        .here
        .replace_reply_when("session.transcript_page", pattern, CHAT);
    window.idle();
    assert!(drawn(&window.rt, &words), "nobody asks by themselves");
    (window, key, words)
}

fn is_back(window: &mut Paired, words: &str) {
    window.until("the chat", |rt| {
        drawn(rt, REMOTE_WORDS) && !drawn(rt, words)
    });
    let agent = window.agent.clone();
    assert!(
        !window.rt.state.data.chat_refused(&("broca".into(), agent)),
        "what is read beside the list goes by the refusal still"
    );
}

/// Where the Fonso lives, as the fleet says it.
fn lives(window: &mut Paired, archive: Option<&str>) {
    let agent = window.agent.clone();
    let mut place = crate::source::reach::tests::elsewhere(&agent, "", "");
    (place.holder_name, place.holder_box) = (None, None);
    place.status = archive.map_or("held_here", |_| "archived").into();
    place.archive_id = archive.map(str::to_owned);
    assert_eq!(place.is_archived(), archive.is_some());
    window.rt.update(|s, _| {
        s.data.places.by_agent.insert(agent, place);
    });
    window.idle();
}

/// The restore was made in this app, which follows it to its end.
#[test]
fn an_archived_chat_on_screen_is_read_again_once_its_restore_has_ended() {
    use crate::source::archive_fleet::{Restore, RestoreStart, Track, frame};
    use alfonso_core::wire::archive::{Listing, Stage, Status, body};

    let (mut window, key, words) = refused(ARCHIVED, |name| format!("{name} is archived."));
    // A read beside the list has been refused, too.
    let file = "11112222333344445555666677778888";
    let agent = window.agent.clone();
    window.rt.update(|s, _| {
        s.data.refuse_chat_read(
            &key,
            alfonso_core::wire::transcript::NotReadable {
                op: "session.details",
                message: "this chat's agent is archived".into(),
                archive: Some(file.into()),
            },
        );
        let list = include_str!("../../fixtures/engram-archive-v1/list-account-archives.json");
        let list: serde_json::Value = serde_json::from_str(list).unwrap();
        let mut list: Listing = body(list["reply"].to_string().as_bytes()).unwrap();
        let mut restore = Restore::new(list.archives.remove(0), None);
        restore.start = RestoreStart::Tracking(Box::new(Track::new("cut".into(), agent.clone())));
        s.data.archive_fleet.restores.insert(file.into(), restore);
        let state = Stage::Done;
        let done = Status {
            cut_id: "cut".into(),
            agent_id: agent.clone(),
            state,
            kept_chat_copy: false,
        };
        frame(&mut s.data, file, done);
    });
    is_back(&mut window, &words);
}

/// The restore was made on another device, and this one hears of it only by where
/// the Fonso lives.
#[test]
fn an_archived_chat_on_screen_is_read_again_once_its_fonso_lives_somewhere() {
    let (mut window, _, words) = refused(ARCHIVED, |name| format!("{name} is archived."));
    lives(&mut window, Some("11112222333344445555666677778888"));
    let heading = words.trim_end_matches('.');
    assert!(
        drawn(&window.rt, heading),
        "the confirmed archive page is shown"
    );
    lives(&mut window, None);
    is_back(&mut window, heading);
}

/// Another Chat Views can answer behind a new link, as after an update.
#[test]
fn a_refused_chat_on_screen_is_asked_for_over_a_new_connection() {
    use subc_client_rs::ConnectionState;

    let (mut window, _, words) = refused(PAGE, |_| WORDS.into());
    let says = |window: &mut Paired, states: Vec<ConnectionState>| {
        window.rt.update(|s, _| {
            for state in states {
                crate::source::connection::connection_changed(&mut s.data, state);
            }
        });
    };
    // The number of the connection that the chat was refused over.
    says(&mut window, vec![ConnectionState::Restored { epoch: 1 }]);
    window.idle();
    assert!(drawn(&window.rt, &words), "it is the same connection");
    let again = ConnectionState::Restored { epoch: 2 };
    says(&mut window, vec![ConnectionState::Dropped, again]);
    is_back(&mut window, &words);
}
