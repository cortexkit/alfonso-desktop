use alfonso_core::wire::context::SessionRef;

use super::*;
use crate::screen_tests::top_of;
use crate::views::Component;

const MOVED: &str = include_str!(
    "../../../fixtures/mc-app-read-local-move-samples-v2/context-states-session-moved.json"
);
const METHOD: &str = "session_data.read";

fn target() -> SessionRef {
    SessionRef {
        runner: "mock-runner".into(),
        harness: "claude-code".into(),
        session: "app-target".into(),
    }
}

fn context_window(setup: impl FnOnce(&Recorder, &SessionRef)) -> Paired {
    window_with_recorder(|s, agent, recorder| {
        s.show_pane_alone(agent.to_owned(), Component::Context);
        let home = s.data.chat_of(agent).expect("the fleet names a home chat");
        s.data.scene_head(agent, &home);
        s.data
            .apply_context_runner(home.clone(), Ok(Some("broca".into())), None, Instant::now());
        let old = s
            .data
            .runners
            .context_ref(home)
            .expect("the home has a runner");
        recorder
            .events("context.watch", Vec::new())
            .reply_when(
                METHOD,
                json!({"session": target(), "section": "token_breakdown"}),
                breakdown(),
            )
            .reply_when(
                METHOD,
                json!({"session": target(), "section": "meta"}),
                meta(),
            );
        setup(recorder, &old);
    })
}

/// The pinned refusal, naming the chat this window asked about: Magic Context
/// echoes the reference the request named in `detail.session`.
fn moved(old: &SessionRef) -> Vec<u8> {
    let mut refusal = json_of(MOVED);
    refusal["detail"]["session"] = json!(old);
    bytes(&refusal)
}

fn old_breakdown(session: &SessionRef) -> Value {
    json!({"session": session, "section": "token_breakdown"})
}

fn breakdown() -> Vec<u8> {
    bytes(
        &json_of(include_str!(
            "../../../fixtures/mc-app-read-samples-v18/token-breakdown.json"
        ))["response"],
    )
}

fn meta() -> Vec<u8> {
    bytes(
        &json_of(include_str!(
            "../../../fixtures/mc-app-read-samples-v18/meta.json"
        ))["response"],
    )
}

fn figures(rt: &Runtime<App>) -> bool {
    top_of(rt, "80").is_some() && top_of(rt, "/ 99k").is_some()
}

#[test]
fn returning_to_context_shows_its_figures_before_a_fresh_read_succeeds() {
    let mut old = None;
    let mut w = context_window(|recorder, session| {
        recorder
            .reply_when(METHOD, old_breakdown(session), breakdown())
            .reply_when(
                METHOD,
                json!({"session": session, "section": "meta"}),
                meta(),
            );
        old = Some(session.clone());
    });
    w.until("the first Context figures", figures);
    let agent = w.agent.clone();
    let old = old.unwrap();
    w.rt.update(|s, _| {
        let other = s
            .model
            .agents
            .iter()
            .find(|row| row.id != agent)
            .unwrap()
            .id
            .clone();
        s.show_pane_alone(other, Component::Context);
    });
    w.until("the first Fonso's Context demand to end", |rt| {
        !rt.state.data.breakdowns.asked(&old)
    });
    w.here.replace_with_refusal(
        METHOD,
        old_breakdown(&old),
        &bytes(&json!({
            "code": "store_unavailable", "message": "not ready"
        })),
    );
    w.rt.update(move |s, _| s.show_pane_alone(agent, Component::Context));
    w.until("the Context pane to draw", |rt| {
        crate::screen_tests::rect_of(rt, "context-live-scroll-2").is_some() || drawn(rt, "Reading…")
    });
    assert!(figures(&w.rt), "Context lost its figures on return");
}

#[test]
fn a_context_pane_follows_the_pinned_refusal_and_shows_the_new_chats_figures() {
    let mut w = context_window(|recorder, old| {
        recorder
            .refuse_when(METHOD, old_breakdown(old), &moved(old))
            .reply_when(METHOD, json!({"session": old, "section": "meta"}), meta());
    });
    w.until("the new chat's recorded figures in Context", figures);

    let old = w.rt.state.data.chat_of(&w.agent).unwrap().1;
    let asked = w.here.asked();
    let breakdowns = asked
        .iter()
        .filter(|ask| ask.method == METHOD && ask.params["section"] == "token_breakdown");
    let sessions: Vec<_> = breakdowns
        .map(|ask| &ask.params["session"]["session"])
        .collect();
    assert_eq!(
        sessions.first().and_then(|id| id.as_str()),
        Some(old.as_str())
    );
    assert!(sessions.iter().any(|id| **id == "app-target"));
    assert!(!drawn(&w.rt, "moved to claude-code"));
}

#[test]
fn a_change_on_the_old_context_watch_follows_the_refusal_and_replaces_the_watch() {
    let mut notice = None;
    let mut original = None;
    let mut w = context_window(|recorder, old| {
        recorder
            .reply_when(METHOD, old_breakdown(old), breakdown())
            .reply_when(METHOD, json!({"session": old, "section": "meta"}), meta());
        notice = Some(recorder.live_events("context.watch"));
        original = Some(old.clone());
    });
    let old = original.unwrap();
    let notice = notice.unwrap();
    let here = w.here.clone();
    w.until("the old Context figures with a live watch", |rt| {
        figures(rt) && here.watching() == 1 && here.watching_method("context.watch")
    });
    assert!(!here.asked().iter().any(|ask| ask.names("app-target")));

    here.replace_with_refusal(METHOD, old_breakdown(&old), &moved(&old));
    notice
        .send(bytes(&json!({"result": {
            "cursor": "move:1", "kind": "changes", "sessions": [old],
        }})))
        .expect("the old watch is still receiving notices");
    w.until(
        "the old watch to close and the new chat's watch to open",
        |_| {
            notice.is_closed()
                && here.asked().iter().any(|asked| {
                    asked.watch && asked.method == "context.watch" && asked.names("app-target")
                })
        },
    );
    let asked = here.asked();
    let watches: Vec<_> = asked
        .iter()
        .filter(|ask| ask.watch && ask.method == "context.watch")
        .collect();
    assert_eq!(watches.len(), 2);
    assert_eq!(watches[0].params["sessions"], json!([old]));
    assert_eq!(watches[1].params["sessions"], json!([target()]));
    assert!(
        asked
            .iter()
            .filter(|ask| ask.method == METHOD
                && ask.params["section"] == "token_breakdown"
                && ask.names(&old.session))
            .count()
            >= 2
    );
}
