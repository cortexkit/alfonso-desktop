use super::*;
use alfonso_core::wire::presence::State;

fn recorded(out: &mut Vec<Report>, report: Report) -> SendReport {
    out.push(report);
    let (send, recv) = std::sync::mpsc::channel();
    send.send(Ok(())).unwrap();
    recv
}

#[test]
fn presence_reports_at_the_first_look_and_when_the_window_loses_focus() {
    let mut look = Look::default();
    let at = Instant::now();
    let mut reports = Vec::new();
    let mut readings = 0;
    let mut step = |seconds, active| {
        look.poll(
            f64::from(seconds),
            at + Duration::from_secs(u64::from(seconds)),
            active,
            vec!["agent_one".into()],
            || {
                readings += 1;
                Computer::default()
            },
            |report| Some(recorded(&mut reports, report)),
        )
    };
    assert_eq!(step(0u32, true), Some(5.));
    assert_eq!(step(4, true), None);
    assert_eq!(step(5, true), Some(10.));
    assert_eq!(step(6, true), None);
    // Same state would normally not be reported twice within 30 seconds.
    assert_eq!(step(10, false), Some(15.));
    assert_eq!(step(11, false), None);
    assert_eq!(readings, 3);
    assert_eq!(
        reports.iter().map(|r| r.state).collect::<Vec<_>>(),
        [State::Active, State::Background]
    );
    assert_eq!(reports[0].focus, ["agent_one"]);
    assert!(reports[0].shows_inline.is_empty());
    assert!(reports[1].focus.is_empty());
}

#[test]
fn presence_names_only_drawn_alfonso_chats_and_claims_no_incomplete_inline_kinds() {
    let mut rt = crate::screen_tests::window();
    let agent = rt.state.model.agents[0].id.clone();
    *rt.state.windows.first_mut().window_active = true;
    assert!(rt.state.chats.contains_key(&agent));
    let key = ("broca".into(), "session".into());
    let drawn = rt.state.presence_chats(
        crate::state::FIRST,
        &[
            (Subject::Alfonso(agent.clone()), key.clone()),
            (Subject::Alfonso("agent_not_in_the_fleet".into()), key),
        ],
    );
    let mut look = Look::default();
    let mut reports = Vec::new();
    look.poll(
        0.,
        Instant::now(),
        true,
        drawn,
        Computer::default,
        |report| Some(recorded(&mut reports, report)),
    );
    assert_eq!(reports[0].focus, [agent]);
    assert!(reports[0].shows_inline.is_empty());
    assert!(reports[0].params().get("shows_inline").is_none());
}

/// A call dialog shows one call, not its chat's new messages: a chat that
/// only an open call shows counts as shown, so it is read, but it is not
/// reported as an open chat.
#[test]
fn a_chat_only_an_open_call_shows_is_not_reported_open() {
    use alfonso_core::{
        panes::call_dialog::CallId,
        wire::transcript::{Message, Readable, Transcript},
    };

    let mut rt = crate::screen_tests::window_of((1400., 1000.));
    rt.update(|s, tx| {
        let agent = s.model.agents[0].id.clone();
        s.show_pane_alone(agent.clone(), crate::views::Component::Board);
        let home = serde_json::from_value(serde_json::json!({
            "agentId": agent, "activity": "idle",
            "residence": {"harness": "broca", "session": "presence-call", "state": "active"},
        }))
        .unwrap();
        s.data.residences.rows.insert(agent.clone(), home);
        let key = s.data.chat_of(&agent).unwrap();
        let message: Message = serde_json::from_value(serde_json::json!({
            "messageId": "m1", "ordinal": 1, "role": "assistant",
            "parts": [{"type": "tool", "tool": "read", "status": "completed",
                "input": {"path": "north.csv"}}],
        }))
        .unwrap();
        let mut transcript = Transcript::default();
        transcript.messages.push(message);
        transcript.readable = Readable::Ready;
        s.data.transcripts.hold_for_test(key.clone(), transcript);
        *s.windows.first_mut().window_active = true;
        assert!(
            s.chats.contains_key(&agent),
            "the window holds the chat, which presence names when it is shown"
        );
        let call = CallId {
            message: "m1".into(),
            part: 0,
        };
        assert!(crate::dialog::call::reopen(s, &key, &call, tx));
        let shown = s.shown_chats(crate::state::FIRST);
        assert!(
            shown.iter().any(|(subject, chat)| *chat == key
                && matches!(subject, Subject::Alfonso(id) if *id == agent)),
            "the open call's chat counts as shown"
        );
        assert!(
            !s.presence_chats(crate::state::FIRST, &shown)
                .contains(&agent),
            "a chat only an open call shows was reported open"
        );
    });
}

#[test]
fn presence_wakes_the_poll_only_for_a_live_window_without_drawing_a_frame() {
    use crate::instance::Run;
    use rune::{AppSpec, Env};

    type Window = (Option<Look>, u32);
    let window = |mode: Run| {
        let spec = AppSpec {
            poll: Some(|state: &mut Window, _, tx: &mut Tx| {
                if let Some(look) = &mut state.0 {
                    let wake = look.poll(
                        tx.clock(),
                        Instant::now(),
                        false,
                        Vec::new(),
                        || {
                            state.1 += 1;
                            Computer::default()
                        },
                        |_| None,
                    );
                    if let Some(wake) = wake {
                        tx.wake_at(wake);
                    }
                }
                false
            }),
            ..AppSpec::new("Presence", (100., 100.), || (None, 0), |_, _| rune::el())
        };
        let mut window = rune::App::new(spec).headless_runtime((100., 100.), Env::new(false, 1.));
        window.update(|state, _| state.0 = mode.desktop(Look::default));
        window.frame(0.);
        window
    };
    let mut live = window(Run::classify(false, false, false, false, false));
    assert_eq!(live.state.1, 1);
    assert_eq!(live.wake_deadline(), Some(5.));
    assert!(!live.frame(4.));
    assert!(!live.frame(1.));
    assert_eq!(live.state.1, 2);
    assert_eq!(live.wake_deadline(), Some(10.));

    for mode in [
        Run::classify(false, true, false, false, false),
        Run::classify(false, false, true, false, false),
    ] {
        let mut non_live = window(mode);
        assert_eq!(non_live.wake_deadline(), None);
        assert!(!non_live.frame(6.));
        assert_eq!(non_live.state.1, 0);
    }
}
