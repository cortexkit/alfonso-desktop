//! A reply another model answered in place of the one asked for, recorded by
//! the host's server on OpenCode 2 and on Pi, drawn in a window from the page
//! Chat Views serves for it (`fixtures/phone-reader-server-fallback-v1`,
//! built from Third-Party Harnesses' `thalamus-server-marker-display-v1`
//! pairs). The note under the reply names both models; the host's two empty
//! reasoning blocks never reach the page, so nothing of them is drawn, and
//! the reply is the model's words alone.

use std::time::Instant;

use alfonso_core::wire::model_names::{ModelName, Names};
use alfonso_core::wire::transcript::{Readable, Update, page};
use rune::Runtime;

use super::{rect_of, settle, window_of};
use crate::chat::levels::Level;
use crate::state::App;

/// One host's recorded page, and the note's words under its reply: by the
/// models' stored ids, and once the catalog names them.
struct Host {
    name: &'static str,
    harness: &'static str,
    page: &'static [u8],
    ids: [&'static str; 2],
    by_id: &'static str,
}

const HOSTS: [Host; 2] = [
    Host {
        name: "opencode-v2",
        harness: "opencode2",
        page: include_bytes!(
            "../../fixtures/phone-reader-server-fallback-v1/01-opencode2-page.json"
        ),
        ids: ["anthropic/claude-fable-5-2", "anthropic/claude-opus-4-8"],
        by_id: "Answered by anthropic/claude-opus-4-8 instead of anthropic/claude-fable-5-2.",
    },
    Host {
        name: "pi",
        harness: "pi",
        page: include_bytes!("../../fixtures/phone-reader-server-fallback-v1/02-pi-page.json"),
        ids: ["claude-fable-5-2", "claude-opus-4-8"],
        by_id: "Answered by claude-opus-4-8 instead of claude-fable-5-2.",
    },
];

/// The note once the catalog names both models, the same on either host.
const BY_NAME: &str = "Answered by Claude Opus 4.8 instead of Claude Fable 5.2.";

const REPLY: &str = "Synthetic reply.";
const THINKING: &str = "Ordinary thinking.";
const MESSAGE: &str = "msg_boundary";
const NOTE: &str = "line-msg_boundary:fallback";

/// The host blocks' text: one and two word joiners, which draw as nothing
/// and must never be joined to the reply.
const JOINER: char = '\u{2060}';

/// A window `size` big showing, on its own, the chat of an Alfonso whose
/// session on `host` holds the recorded reply, through the same reads and
/// making of the chat a followed session has.
///
/// The recorded page was read without asking how its turn ended. The app's
/// own reads ask Chat Views for that (`acceptTurnSaid`), and the answer
/// decides whether a reply of no recorded method is one the person reads.
/// With `answered`, the chat also holds Chat Views' answer that the turn
/// ended in a plain reply, sending no message.
fn chat_window(host: &Host, size: (f32, f32), answered: bool) -> (Runtime<App>, String) {
    let mut rt = window_of(size);
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let shown = agent.clone();
    let key = (host.harness.to_string(), "alfonso:head".to_string());
    let bytes = host.page;
    rt.update(move |s, _| {
        let row = serde_json::from_value(serde_json::json!({
            "agentId": shown, "activity": "idle",
            "residence": {"harness": key.0, "session": key.1, "state": "active"}
        }))
        .unwrap();
        s.data.residences.rows.insert(shown.clone(), row);
        s.show_alone(shown.clone());
        s.chats.remove(&shown);
        // A test clock has the window's poll make the chats in sight from
        // what the data layer holds, as a connected window's poll does.
        s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(s.model.now)));
        let chats = &mut s.data.transcripts;
        chats.apply_test(&key, Update::Readable(Readable::Ready));
        chats.apply_test(&key, Update::Page(page(bytes).unwrap()));
        if answered {
            let report = chats
                .of(&key)
                .unwrap()
                .speech_report_for_test(MESSAGE, false);
            chats.apply_test(&key, report);
        }
        let now = Instant::now();
        while let Some(asked) = chats.begin_wakes(&key, now) {
            chats.apply_wakes(&key, &asked, Ok(Default::default()), now);
        }
    });
    (rt, agent)
}

/// Whether some element `rt` draws has exactly the words `words`.
fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// Every text `rt` draws, to say what was drawn instead.
fn texts(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

/// Draws frames until `drawn` holds, for at most a second of frames.
fn until(rt: &mut Runtime<App>, drawn: impl Fn(&Runtime<App>) -> bool) -> bool {
    for _ in 0..60 {
        if drawn(rt) {
            return true;
        }
        rt.frame(1. / 60.);
    }
    drawn(rt)
}

/// The catalog's answer naming both of `host`'s models.
fn names(host: &Host) -> Names {
    host.ids
        .into_iter()
        .zip(["Claude Fable 5.2", "Claude Opus 4.8"])
        .map(|(id, name)| {
            let named = ModelName {
                name: name.into(),
                provider: Some("Anthropic".into()),
                variant: None,
            };
            (id.to_string(), Some(named))
        })
        .collect()
}

/// At every detail level the note under the reply names the model that
/// answered and the one asked for, by the ids the host recorded, in its own
/// line under the reply. The reply is drawn as the model's words alone, the
/// model's thinking where the level shows thinking, and nothing of the
/// host's two blocks anywhere.
#[test]
fn the_note_names_both_models_under_the_reply_on_opencode2_and_pi() {
    for host in &HOSTS {
        let (mut rt, agent) = chat_window(host, (1280., 800.), true);
        for (level, thinking) in [
            (Level::Conversation, false),
            (Level::Activity, false),
            (Level::Work, true),
            (Level::Everything, true),
        ] {
            let picked = agent.clone();
            rt.update(move |s, _| s.chat_pick(crate::state::FIRST, &picked, level));
            let at = format!("{} at {level:?}", host.name);
            assert!(
                until(&mut rt, |rt| shows(rt, level.name())
                    && shows(rt, host.by_id)
                    && shows(rt, REPLY)
                    && shows(rt, THINKING) == thinking),
                "{at} draws the note and the reply: {:?}",
                texts(&rt)
            );
            let note = rect_of(&rt, NOTE).unwrap_or_else(|| panic!("{at}: the note's line"));
            let reply = rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.text.as_deref() == Some(REPLY))
                .unwrap()
                .rect;
            assert!(
                note[1] >= reply[1] + reply[3],
                "{at}: the note stands under the reply"
            );
            let drawn = texts(&rt);
            assert!(
                !drawn.iter().any(|text| text.contains(JOINER)),
                "{at}: a host block is drawn: {drawn:?}"
            );
            assert_eq!(
                drawn.iter().filter(|text| text.contains(REPLY)).count(),
                1,
                "{at}: the reply is drawn once, alone: {drawn:?}"
            );
        }
    }
}

/// Until Chat Views says how the turn ended, a reply of no recorded method
/// is not yet one the person reads: the levels that show only replies draw
/// nothing of it, and the levels that show the work draw it as work, with
/// no note under it. The note comes with the answer (see the test above).
#[test]
fn without_the_turns_answer_the_reply_is_work_and_has_no_note() {
    for host in &HOSTS {
        let (mut rt, agent) = chat_window(host, (1280., 800.), false);
        for (level, drawn) in [
            (Level::Work, true),
            (Level::Everything, true),
            (Level::Conversation, false),
            (Level::Activity, false),
        ] {
            let picked = agent.clone();
            rt.update(move |s, _| s.chat_pick(crate::state::FIRST, &picked, level));
            let at = format!("{} at {level:?}", host.name);
            assert!(
                until(&mut rt, |rt| shows(rt, level.name())
                    && shows(rt, REPLY) == drawn
                    && shows(rt, THINKING) == drawn),
                "{at}: {:?}",
                texts(&rt)
            );
            settle(&mut rt, 4);
            assert_eq!(shows(&rt, REPLY), drawn, "{at}: {:?}", texts(&rt));
            assert!(
                !shows(&rt, host.by_id) && rect_of(&rt, NOTE).is_none(),
                "{at}: a note with no reply the person reads: {:?}",
                texts(&rt)
            );
        }
    }
}

/// The chat holds the model's thinking and its reply, and nothing the host
/// wrote: no host note, no host-written text, and no thinking block made
/// of the host's invisible characters.
#[test]
fn the_chat_holds_only_the_models_thinking_and_reply() {
    use alfonso_core::wire::transcript::Part;

    for host in &HOSTS {
        let (rt, _) = chat_window(host, (1280., 800.), true);
        let key = (host.harness.to_string(), "alfonso:head".to_string());
        let held = rt.state.data.transcripts.of(&key).unwrap();
        let [message] = &held.messages[..] else {
            panic!("{}: one message", host.name)
        };
        assert_eq!(
            message.parts,
            [
                Part::Reasoning {
                    text: THINKING.into(),
                    part_key: Some("1".into()),
                },
                Part::Text(REPLY.into()),
            ],
            "{}",
            host.name
        );
        assert!(message.host_frames.is_empty(), "{}", host.name);
    }
}

/// Once the catalog names both models, the note names them by those names.
#[test]
fn names_from_the_catalog_reword_the_note_on_both_hosts() {
    for host in &HOSTS {
        let (mut rt, _) = chat_window(host, (1280., 800.), true);
        assert!(
            until(&mut rt, |rt| shows(rt, host.by_id)),
            "{}: {:?}",
            host.name,
            texts(&rt)
        );
        let ids: Vec<String> = host.ids.map(String::from).into();
        let at = Instant::now();
        rt.update(|s, _| {
            assert!(
                s.data.begin_model_names(&ids, at).is_some(),
                "{}",
                host.name
            );
            assert!(s.data.finish_model_names(Ok(names(host)), at));
        });
        assert!(
            until(&mut rt, |rt| shows(rt, BY_NAME)),
            "{}: {:?}",
            host.name,
            texts(&rt)
        );
        assert!(!shows(&rt, host.by_id), "{}", host.name);
    }
}

/// Pictures of each host's chat at 1280 by 800, at the level a chat opens
/// at, into the folder `FALLBACK_CAPTURE` names: `<host>-1280.png` with
/// Chat Views' answer that the turn ended in a plain reply, and
/// `<host>-no-turn-answer-1280.png` without it.
#[test]
#[ignore = "captures each host's chat with the shared off-screen GPU"]
fn capture_each_hosts_note() {
    use rune::render::write_png;
    let path = std::path::PathBuf::from(std::env::var_os("FALLBACK_CAPTURE").unwrap());
    for host in &HOSTS {
        for (answered, name) in [(true, ""), (false, "-no-turn-answer")] {
            let (mut rt, _) = chat_window(host, (1280., 800.), answered);
            assert!(until(&mut rt, |rt| shows(rt, "Activity")
                && shows(rt, host.by_id) == answered));
            settle(&mut rt, 6);
            let mut pictures = crate::screen_tests::gpu::Pictures::sized(1280, 800);
            write_png(
                &path.join(format!("{}{name}-1280.png", host.name)),
                1280,
                800,
                &pictures.capture(&mut rt),
            )
            .unwrap();
        }
    }
}
