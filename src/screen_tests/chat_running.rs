//! The line at an open chat's end names the call Chat Views says runs now,
//! read through the same requests as the rest of the chat: on this
//! computer and on a paired one. The chat's answers are Occipital's
//! recorded `phone-reader-running-v1` and `-v2` sets and the
//! `phone-reader-view-summary-v1` set, served by recorders standing in for
//! the daemon.

use alfonso_chat::list::sample::Sample;
use alfonso_chat::list::shared::View;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::paired_reads::{
    Paired, WORKSHOP, WORKSHOP_BOX, computer, drawn, focus_agent, place_elsewhere, remote_home,
    window_with, window_with_recorder,
};
use super::rect_of;
use crate::chat::levels::Level;
use crate::chat::rows::{DOING_LINE, WORKING_LINE};
use crate::dialog::Dialog;
use crate::source::call_dialog::running::WORKED;
use crate::source::reach::fake::Recorder;
use crate::state::{App, FIRST};
use crate::views::Component;

const PAGE: &str = "session.transcript_page";

fn json_of(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// The recorded newest page while the `bash` call runs, with `sender`
/// added so that it grants this app `interrupt`, the permission to stop the
/// run. The recorded page carries no `sender` and so grants no such
/// permission, and without it the window offers no Stop.
fn running_page() -> Vec<u8> {
    let mut page = json_of(include_bytes!(
        "../../fixtures/phone-reader-running-v1/03-page-call-running.json"
    ));
    page["result"]["sender"] = json!({"interrupt": true, "modes": ["steer"]});
    bytes(&page)
}

/// The newer `read` call the v2 set starts while `bash` runs, with no pin.
fn newer_read() -> Value {
    json_of(include_bytes!(
        "../../fixtures/phone-reader-running-v2/03-simple-watch-newer-call-without-pin.json"
    ))["running"]
        .clone()
}

/// The chat goes on: `running` runs now, as a page names it, or nothing does.
fn runs(w: &Paired, page: &[u8], running: Value) {
    let page = json_of(page);
    let says = match running.is_null() {
        true => Value::Null,
        false => crate::source::reach::fake::chats::running(&page, &running),
    };
    let session = w.rt.state.data.chat_of(&w.agent).unwrap().1;
    w.here
        .chat_goes_on(&session, |chat| chat.stands(json!({"running": says})));
}

/// The words that the chat's moving line has, whether a pane draws it or not.
fn doing(rt: &Runtime<App>, agent: &str) -> Option<String> {
    let chat = rt.state.data.chat_of(agent)?;
    Some(
        rt.state
            .chats_beside
            .of(&alfonso_chat::list::screens::Reading::own(&chat))?
            .doing
            .clone(),
    )
}

/// The design sample's focused Alfonso alone in a chat pane at `level`, its
/// chat answered on this computer with `page`.
fn window(level: Level, page: Vec<u8>, more: impl FnOnce(&Recorder)) -> Paired {
    window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::Chat);
        s.chats.remove(agent);
        s.chat_pick(FIRST, agent, level);
        here.reply(PAGE, page);
        more(here);
    })
}

/// Whether the line at the chat's end reads `words`, with the line's one
/// trailing ellipsis.
fn line_says(rt: &Runtime<App>, words: &str) -> bool {
    let said = format!("{words}\u{2026}");
    texts_in_line(rt).contains(&said)
}

/// Waits until the line at the chat's end reads `words`.
#[track_caller]
fn line_becomes(w: &mut Paired, what: &str, words: &str) {
    for _ in 0..200 {
        if line_says(&w.rt, words) {
            return;
        }
        w.idle();
    }
    let reads = texts_in_line(&w.rt);
    panic!("{what}: the line reads {reads:?} in place of {words:?}");
}

/// The words drawn in the line at the chat's end; none while it isn't.
fn texts_in_line(rt: &Runtime<App>) -> Vec<String> {
    let Some([x, y, w, h]) = line_rect(rt) else {
        return Vec::new();
    };
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| {
            let [ex, ey, ..] = element.rect;
            let inside = ex >= x && ex <= x + w && ey >= y && ey <= y + h;
            element.text.filter(|text| inside && !text.is_empty())
        })
        .collect()
}

fn every_text(rt: &Runtime<App>) -> Vec<String> {
    let texts = rt.elements().into_iter().filter(|element| !element.exiting);
    texts.filter_map(|element| element.text).collect()
}

/// Where the line at the chat's end is drawn: the innermost element keyed
/// `now`, inside the row the chat's list gives it with the room above it.
fn line_rect(rt: &Runtime<App>) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .filter(|element| element.key.as_deref() == Some("now") && !element.exiting)
        .map(|element| element.rect)
        .min_by(|a, b| a[3].total_cmp(&b[3]))
}

/// The chat pane's id, from its list of rows.
fn chat_pane(rt: &Runtime<App>) -> u64 {
    rt.elements()
        .into_iter()
        .find_map(|element| element.key?.strip_prefix("rows-")?.parse().ok())
        .expect("the chat's rows are drawn")
}

fn press(w: &mut Paired, key: Key) {
    w.rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    w.rt.frame(0.);
}

/// How many entries of the chat are held.
fn entries(rt: &Runtime<App>, agent: &str) -> usize {
    let key = rt.state.data.chat_of(agent).unwrap();
    let held = rt.state.data.held_chat_list(&key).unwrap().held();
    held.runs(View::Full)
        .iter()
        .map(|run| run.entries.len())
        .sum()
}

#[test]
fn a_conversation_names_the_newest_running_call_until_the_run_ends() {
    let mut w = window(Level::Conversation, running_page(), |_| {});
    let agent = w.agent.clone();
    // The command's own description, from the message that holds the call.
    line_becomes(
        &mut w,
        "the running call named by its description",
        "Run the example tests",
    );
    let held = entries(&w.rt, &agent);
    // The line is in reach of the keyboard, as before.
    let pane = chat_pane(&w.rt);
    w.rt.update(|_, tx| tx.focus(crate::holder::pane_key(pane), false));
    w.idle();
    press(&mut w, Key::Up);
    assert_eq!(
        w.rt.state
            .chat_reader(FIRST, pane, &agent)
            .and_then(|chat| chat.ringed()),
        Some("now")
    );
    // A newer call starts that no message brought yet: its tool's name says
    // it.
    runs(&w, &running_page(), newer_read());
    line_becomes(&mut w, "the newer call named", "Using read");
    assert_eq!(entries(&w.rt, &agent), held);
    // It ends and the older one is named again.
    let page = running_page();
    let older = json_of(&page)["result"]["running"].clone();
    runs(&w, &page, older);
    line_becomes(
        &mut w,
        "the older call named again",
        "Run the example tests",
    );
    // The run ends: no line.
    let ended = json_of(include_bytes!(
        "../../fixtures/phone-reader-running-v1/06-watch-run-ended.json"
    ));
    let session = w.rt.state.data.chat_of(&agent).unwrap().1;
    let stands = |w: &Paired, activity: &str, run: Value| {
        let says = json!({"running": null, "lastRun": run, "activity": {"state": activity}});
        w.here.chat_goes_on(&session, |chat| chat.stands(says));
    };
    stands(&w, "idle", ended["lastRun"].clone());
    w.until("the line gone with the run", |rt| {
        rect_of(rt, "now").is_none()
    });
    // The next turn names nothing from the last one: no call is known yet,
    // so the Alfonso thinks.
    let next = json!({"runId": "run-next", "state": "active"});
    stands(&w, "busy", next);
    line_becomes(&mut w, "the next turn thinking", "Thinking");
}

#[test]
fn brief_calls_leave_only_the_newest_description_until_its_reading_time_ends() {
    use std::time::{Duration, Instant};
    let mut w = window(Level::Conversation, running_page(), |_| {});
    let start = Instant::now();
    let at = |ms| Some(start + Duration::from_millis(ms));
    w.rt.state.test_reveal_at = at(0);
    line_becomes(&mut w, "the first call", "Run the example tests");
    w.rt.state.test_reveal_at = at(80);
    runs(&w, &running_page(), Value::Null);
    let left = |w: &mut Paired| w.rt.state.draw_chat_lists().1;
    let key = w.rt.state.data.chat_of(&w.agent).unwrap();
    w.until("the first call ended", |rt| {
        rt.state
            .data
            .chat_drawn
            .now(&key)
            .is_some_and(|now| now.running().is_none())
    });
    assert!(line_says(&w.rt, "Run the example tests"));
    assert_eq!(left(&mut w), Some(Duration::from_millis(1420)));
    w.rt.state.test_reveal_at = at(115);
    runs(&w, &running_page(), newer_read());
    line_becomes(&mut w, "the next call, without waiting", "Using read");
    w.rt.state.test_reveal_at = at(200);
    runs(&w, &running_page(), Value::Null);
    w.until("the newer call ended", |rt| {
        rt.state
            .data
            .chat_drawn
            .now(&key)
            .is_some_and(|now| now.running().is_none())
    });
    assert_eq!(left(&mut w), Some(Duration::from_millis(1415)));
    w.rt.state.test_reveal_at = at(1614);
    assert_eq!(left(&mut w), Some(Duration::from_millis(1)));
    assert!(line_says(&w.rt, "Using read"));
    w.rt.state.test_reveal_at = at(1615);
    line_becomes(&mut w, "the deadline without a new chat event", "Thinking");
    assert!(left(&mut w).is_none());
}

#[test]
fn no_reading_delay_after_a_long_call_a_pause_a_new_turn_or_a_reply() {
    use std::time::{Duration, Instant};
    for case in ["long", "pause", "new", "reply"] {
        let mut w = window(Level::Conversation, running_page(), |_| {});
        let start = Instant::now();
        w.rt.state.test_reveal_at = Some(start);
        line_becomes(&mut w, "the running call", "Run the example tests");
        let key = w.rt.state.data.chat_of(&w.agent).unwrap();
        let ms = if case == "long" { 2200 } else { 70 };
        w.rt.state.test_reveal_at = Some(start + Duration::from_millis(ms));
        runs(&w, &running_page(), Value::Null);
        match case {
            "pause" | "new" => {
                let state = if case == "pause" { "paused" } else { "active" };
                let mut run = json_of(&running_page())["result"]["lastRun"].clone();
                run["state"] = state.into();
                if case == "new" {
                    run["runId"] = "different-run".into();
                }
                w.here
                    .chat_goes_on(&key.1, |list| list.stands(json!({"lastRun":run})));
            }
            "reply" => {
                // Conversation shows an assistant message while it is being
                // written. A passage between two calls is not a message.
                w.here.chat_goes_on(&key.1, |list| {
                    list.writes(&json!({
                        "messageId": "next", "role": "assistant", "replyMethod":"say",
                        "parts": [{"type":"message", "callId":"saying", "text":"I found it. "}]
                    }))
                });
                // Receiving the message starts the word clock. Advance it only
                // after receipt and well short of the call's reading deadline.
                w.until("the new message arrived", |rt| {
                    rt.state
                        .data
                        .held_chat_list(&key)
                        .is_some_and(|list| list.held().entry("next#csaying").is_some())
                });
                // A frame reveals only the next words due. Drive successive
                // frames rather than jumping once and leaving the clock stopped.
                let mut visible = false;
                for frame in 1..=50 {
                    w.rt.state.test_reveal_at =
                        Some(start + Duration::from_millis(ms + frame * 20));
                    w.rt.invalidate();
                    w.rt.frame(0.02);
                    if every_text(&w.rt)
                        .iter()
                        .any(|text| text.contains("I found it."))
                    {
                        visible = true;
                        break;
                    }
                }
                assert!(visible, "reply not shown: {:?}", every_text(&w.rt));
                assert_eq!(doing(&w.rt, &w.agent).as_deref(), Some("Thinking"));
            }
            _ => {}
        }
        let agent = w.agent.clone();
        w.until(case, |rt| doing(rt, &agent).as_deref() == Some("Thinking"));
        assert!(!line_says(&w.rt, "Run the example tests"), "{case}");
    }
}

#[test]
fn a_second_window_can_need_the_call_even_when_the_first_shows_the_work() {
    use alfonso_core::views::PageAction;

    let mut w = window(Level::Conversation, running_page(), |_| {});
    let agent = w.agent.clone();
    line_becomes(&mut w, "the first call", "Run the example tests");
    // Both windows would share a single page's detail setting. Give each a
    // different page on the same chat, with the second still at Conversation.
    w.rt.update(|s, tx| {
        s.open_test_window("second");
        crate::pages::act(s, PageAction::Duplicate, tx);
        s.chat_pick(FIRST, &agent, Level::Activity);
        assert_ne!(s.view_of(FIRST).id, s.view_of(Some("second")).id);
    });
    w.idle();
    assert!(drawn(&w.rt, "Working"));
    assert_eq!(
        doing(&w.rt, &agent).as_deref(),
        Some("Run the example tests")
    );
    assert!(
        texts_in_line(&w.rt)
            .iter()
            .all(|text| !text.contains("example tests"))
    );
    runs(&w, &running_page(), newer_read());
    w.until("the new call while the first window shows Activity", |rt| {
        doing(rt, &agent).as_deref() == Some("Using read") && drawn(rt, "Working")
    });
    assert!(!line_says(&w.rt, "Using read"));
    w.rt.set_window_key(Some("second"));
    w.rt.update(|s, _| {
        s.sync_chat_panes(Some("second"));
    });
    line_becomes(
        &mut w,
        "the second window's Conversation line",
        "Using read",
    );
    let worked = || WORKED.with(std::cell::Cell::get);
    let before = worked();
    for _ in 0..8 {
        w.rt.update(|s, _| _ = s.draw_chat_lists());
    }
    assert_eq!(worked(), before);
    w.rt.update(|s, _| s.chat_pick(Some("second"), &agent, Level::Activity));
    w.until(
        "the last Conversation window no longer needs the call",
        |rt| doing(rt, &agent).as_deref() == Some("Thinking") && drawn(rt, "Working"),
    );
    assert!(!line_says(&w.rt, "Using read"));
    // The moving line reads nothing. The stretch lines Activity shows read
    // their calls' views.
    assert!(w.here.asked().iter().all(|request| {
        !request.method.starts_with("display.") || request.method == "display.views"
    }));
}

#[test]
fn the_line_and_stop_fit_at_both_detail_levels() {
    let mut page = json_of(&running_page());
    // A tool's name can be long: a connected server's tools are named
    // after it.
    let long = "mcp__workshop_files__find_every_reference_to_a_symbol_across_the_repository";
    page["result"]["running"]["tool"] = json!(long);
    // No message brought this call yet, so the line names its tool.
    page["result"]["running"]["callKey"] = json!("not-in-the-page");
    page["result"]["running"]
        .as_object_mut()
        .unwrap()
        .remove("pin");
    let mut w = window(Level::Conversation, bytes(&page), |_| {});
    let agent = w.agent.clone();
    w.rt.set_viewport((640., 900.), 1.);
    let words = format!("Using {long}");
    line_becomes(&mut w, "the long call named", &words);
    w.until("Stop offered", |rt| rect_of(rt, "stop").is_some());
    let fits = |rt: &Runtime<App>, height: f32| {
        let line = line_rect(rt).unwrap();
        let stop = rect_of(rt, "stop").unwrap();
        let text = rt
            .elements()
            .into_iter()
            .find(|element| {
                !element.exiting
                    && element
                        .text
                        .as_deref()
                        .is_some_and(|text| text.starts_with("Using ") || text == "Working")
            })
            .unwrap()
            .rect;
        eprintln!("line {line:?}, its words {text:?}, stop {stop:?}");
        assert_eq!(line[3], height, "the line keeps its height");
        assert!(
            text[0] >= line[0] && text[0] + text[2] <= line[0] + line[2] + 0.5,
            "the words stand inside the line: {text:?} in {line:?}"
        );
        assert!(line[0] + line[2] <= 640. && stop[0] + stop[2] <= 640.);
        assert!(
            stop[1] >= line[1] + line[3],
            "Stop stands clear of the line: {stop:?} under {line:?}"
        );
    };
    fits(&w.rt, DOING_LINE);
    assert_eq!(
        w.rt.state.stop_look(FIRST, &agent).control,
        Some(alfonso_core::wire::stop::StopControl::Ready)
    );
    // Where the chat shows its work, the line only says it works, for how
    // long: the call's words stay off it.
    w.rt.update(|s, _| s.chat_pick(FIRST, &agent, Level::Activity));
    w.until("the working line", |rt| drawn(rt, "Working"));
    assert!(!drawn(&w.rt, &words));
    fits(&w.rt, WORKING_LINE);
    let chat = w.rt.state.data.chat_of(&agent).unwrap();
    if w.rt
        .state
        .model
        .agent(&agent)
        .is_some_and(|agent| agent.since > 0)
    {
        let beside =
            w.rt.state
                .chats_beside
                .of(&alfonso_chat::list::screens::Reading::own(&chat))
                .unwrap();
        assert!(beside.since().is_some(), "Working says for how long");
    }
}

#[test]
fn a_paired_computers_chat_names_its_running_call_through_the_same_reads() {
    let workshop = computer(&[&focus_agent()]);
    let session = remote_home(&focus_agent()).1;
    workshop.replace_reply_when(PAGE, json!({"session": session}), &running_page());
    let mut w = window_with(|s, agent| {
        s.show_pane_alone(agent.to_owned(), Component::Chat);
        s.chats.remove(agent);
        s.chat_pick(FIRST, agent, Level::Conversation);
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))],
            (WORKSHOP_BOX, "Workshop"),
        );
    });
    let agent = w.agent.clone();
    line_becomes(
        &mut w,
        "the paired chat's running call",
        "Run the example tests",
    );
    assert_eq!(w.rt.state.data.chat_of(&agent), Some(remote_home(&agent)));
    let watch = "session.chat_watch";
    assert!(workshop.asked().iter().any(|asked| asked.method == watch));
    assert_eq!(w.asked_here_about(&agent), Vec::<String>::new());
}

macro_rules! summary_set {
    ($file:literal) => {
        &include_bytes!(concat!(
            "../../fixtures/phone-reader-view-summary-v1/",
            $file
        ))[..]
    };
}

/// The view summary set's newest page, `cargo build` still running, as a
/// reader that asked for the running call is told: Chat Views names it.
fn building_page() -> Vec<u8> {
    let mut page = json_of(summary_set!("01-page.json"));
    let result = &mut page["result"];
    result["activity"] = json!("busy");
    result["lastRun"] = json!({"runId": "run-build", "state": "active"});
    result["running"] = json!({
        "callKey": "call-build", "tool": "command", "startedAtMs": 4000,
        "pin": "tp1:command:2fe5d5329a9a05fcd36f6fbb1182b95b3d58b2a084c0b986bea180654c1fe905:1",
    });
    bytes(&page)
}

fn open_call(w: &mut Paired, agent: &str, message: &str, call: &str) {
    let row = format!("row-{}", crate::chat::served::call(message, call));
    w.rt.update(|s, _| s.chat_pick(FIRST, agent, Level::Everything));
    w.until("the call's row", |rt| rect_of(rt, &row).is_some());
    let at = rect_of(&w.rt, &row).unwrap();
    super::click(&mut w.rt, at);
    w.until("the call dialog", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Call(_)))
    });
}

fn opened_display(rt: &Runtime<App>) -> &alfonso_core::wire::tool_display::ToolDisplay {
    let Some(Dialog::Call(opened)) = &*rt.state.windows.first().dialog else {
        panic!("a call dialog is open")
    };
    &opened.reads.display
}

#[test]
fn a_conversation_words_the_call_from_what_the_app_already_holds_of_it() {
    let mut list = Sample::of_page(&json_of(&building_page()));
    list.knows(&json_of(summary_set!("03-records-started.json")));
    let mut w = window(Level::Conversation, building_page(), |here| {
        let opening = serde_json::to_vec(&list.opening()).unwrap();
        here.reply("display.views", summary_set!("02-views.json").to_vec())
            .events("session.chat_watch", vec![opening]);
    });
    let agent = w.agent.clone();
    // Cold: nothing of the call's view or record is held, and nothing is
    // read to find them.
    line_becomes(&mut w, "the call named by its tool", "Using command");
    assert!(
        w.here
            .asked()
            .iter()
            .all(|asked| !asked.method.starts_with("display.")),
        "the line read a view"
    );
    // A call of the same view is opened and closed again: the call reader
    // keeps the view it accepted for that pin.
    open_call(&mut w, &agent, "m2", "call_read");
    let pin = "tp1:command:2fe5d5329a9a05fcd36f6fbb1182b95b3d58b2a084c0b986bea180654c1fe905:1";
    w.until("the view read", |rt| opened_display(rt).pin(pin).is_some());
    press(&mut w, Key::Escape);
    w.until("the dialog closed", |rt| {
        rt.state.windows.first().dialog.is_none()
    });
    // Warm: the view's summary words the call, with no dialog open. Its
    // start record isn't held, so nothing names what it runs.
    w.rt.update(|s, _| s.chat_pick(FIRST, &agent, Level::Conversation));
    line_becomes(&mut w, "the call worded by its view", "Running");
    // A poll that finds what the words come from unchanged works nothing out
    // again, at either level; a switch to a level that hides the work works
    // them out once.
    let worked = || WORKED.with(std::cell::Cell::get);
    let quiet = |w: &mut Paired| {
        let before = worked();
        for _ in 0..8 {
            w.rt.update(|s, _| _ = s.draw_chat_lists());
        }
        worked() - before
    };
    assert_eq!(quiet(&mut w), 0, "eight unchanged polls at Conversation");
    w.rt.update(|s, _| s.chat_pick(FIRST, &agent, Level::Activity));
    w.until("Working in its place", |rt| drawn(rt, "Working"));
    assert_eq!(quiet(&mut w), 0, "eight unchanged polls at Activity");
    let before = worked();
    w.rt.update(|s, _| s.chat_pick(FIRST, &agent, Level::Conversation));
    line_becomes(&mut w, "the call worded again", "Running");
    assert_eq!(quiet(&mut w), 0);
    assert_eq!(worked() - before, 1, "the switch worked the words out once");
    // The running call itself is opened: its dialog has its start record from the
    // chat's list, and that names what it runs.
    open_call(&mut w, &agent, "m4", "call_build");
    w.until("the call's start record held", |rt| {
        let key = rt.state.data.chat_of(&agent).unwrap();
        opened_display(rt).kept_start(&key, "call-build").is_some()
    });
    w.rt.update(|s, _| s.chat_pick(FIRST, &agent, Level::Conversation));
    w.until("the call worded by its own start record", |rt| {
        doing(rt, &agent).as_deref() == Some("Running cargo build")
    });
    press(&mut w, Key::Escape);
    w.until("the record let go with the dialog", |rt| {
        doing(rt, &agent).as_deref() == Some("Running")
    });
}

/// A Fonso that another one woke has said nothing to the person yet. At a level
/// that hides its work, the line that it works is all there is, and it stands
/// from the first frame to the turn's end, whatever comes in between.
#[test]
fn a_fonso_that_another_one_woke_never_shows_an_empty_chat_while_it_works() {
    use crate::chat::served::Served;

    let call = |id: &str, ended: bool| {
        let mut part = json!({"type": "tool", "tool": "bash", "callId": id, "partIndex": 0,
            "input": {"command": "cargo test"}, "startedAtMs": 10});
        if ended {
            part["finishedAtMs"] = json!(20);
        }
        json!({"messageId": id, "role": "assistant", "parts": [part]})
    };
    for level in Level::ALL {
        let mut rt = super::window_of((1200., 800.));
        let agent = rt.state.model.agents[0].id.clone();
        let chat = ("broca".to_owned(), "woken".to_owned());
        let page = json!({"messages": [], "activity": "busy",
            "lastRun": {"runId": "r1", "state": "active"}});
        let mut served = None;
        rt.update(|s, _| {
            served = Some(Served::new(s, &agent, &chat, &page));
            s.show_alone(agent.clone());
            s.chat_pick(FIRST, &agent, level);
        });
        let mut served = served.unwrap();
        let works = |rt: &mut Runtime<App>, what: &str| {
            for frame in 0..30 {
                rt.frame(1. / 60.);
                assert!(
                    rect_of(rt, "now").is_some(),
                    "{what} at {level:?}, frame {frame}: {:?}",
                    every_text(rt)
                );
            }
        };
        works(&mut rt, "before its first step");
        rt.update(|s, _| served.writes(s, &call("m1", false)));
        works(&mut rt, "its first call");
        rt.update(|s, _| served.stores(s, &[call("m1", true)]));
        works(&mut rt, "the call's end");
        rt.update(|s, _| served.writes(s, &call("m2", false)));
        works(&mut rt, "its second call");
        rt.update(|s, _| served.stores(s, &[call("m2", true)]));
        works(&mut rt, "that one's end");
    }
}
