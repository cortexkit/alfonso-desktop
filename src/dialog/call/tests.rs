use std::time::{Duration, Instant};

use alfonso_core::step_log::ExactRead;
use alfonso_core::wire::{
    tool_display::{Read, template_digest},
    transcript::{ExactMessage, Message},
};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

mod prefrontal;

use super::*;
use crate::{
    screen_tests::{click, press_return, rect_of, settle, top_of, window_of},
    source::call_dialog::{Recorded, Request},
};

mod aft;
mod aft_read_side;
mod diff;
mod file_actions;
mod file_content;
mod file_open;
mod heads;
mod list;
mod one_draw;
mod own_row;
mod page_parts;
mod pictures;
mod read_markdown;
mod rest;
mod selection;
mod shells;

const FIRST: &str = "row-dialog-step#k0:call";
const SECOND: &str = "row-dialog-step#k1:call";
const EDIT_PIN: &str =
    "tp1:edit:eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee:1";

fn conversation() -> Message {
    serde_json::from_value(json!({"messageId":"dialog-step","ordinal":7,"role":"assistant","parts":[
        { "type":"tool","tool":"board","status":"completed","callKey":"ck_board","input":{"verb":"update","item":"bounded…"},"inputTruncatedFields":["/item"],"outputBytes":350 },
        { "type":"tool","tool":"edit","status":"completed","callKey":"ck_edit","schemaPin":EDIT_PIN,"input":{"path":"src/main.rs"} }
    ]})).unwrap()
}

fn window(size: (f32, f32)) -> Runtime<App> {
    window_with_message(size, conversation())
}

fn window_with_message(size: (f32, f32), message: Message) -> Runtime<App> {
    window_for_session(size, message, "call-dialog-test")
}

fn window_for_session(size: (f32, f32), message: Message, session: &str) -> Runtime<App> {
    window_for_chat(size, message, "opencode2", session)
}

fn window_for_chat(
    size: (f32, f32),
    message: Message,
    harness: &str,
    session: &str,
) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| {
        let agent = crate::rail::order(&s.model, None)[0];
        let id = agent.id.clone();
        s.show_alone(id.clone());
        let home: alfonso_core::wire::residence::Residence = serde_json::from_value(json!({"agentId":id,"activity":"idle","pendingAskCount":0,"residence":{"harness":harness,"session":session,"state":"active"}})).unwrap();
        s.data.residences.rows.insert(home.agent_id.clone(), home);
        let key = s.data.chat_of(&id).unwrap();
        s.data.hold_messages(&key, &[message]);
        s.data.call_dialog_calls = Some(Vec::new());
        crate::shown::Shown::quiet(&mut s.data.shells).recorded = Some(Vec::new());
    });
    settle(&mut rt, 4);
    rt
}

/// Puts what a call's maker recorded on the call's entry in the chat's list.
#[track_caller]
fn record(rt: &mut Runtime<App>, call: &str, members: Value) {
    let call = call.to_owned();
    rt.update(move |s, _| {
        let agent = crate::rail::order(&s.model, None)[0].id.clone();
        let chat = s.data.chat_of(&agent).unwrap();
        s.data.record_call(&chat, &call, members);
        s.wake_for_poll();
    });
}

fn opened(rt: &Runtime<App>) -> &Opened {
    let Some(Dialog::Call(opened)) = &*rt.state.windows.first().dialog else {
        panic!("a call dialog is open")
    };
    opened
}

fn selected(rt: &Runtime<App>) -> Tab {
    let dialog = opened(rt);
    dialog.shown_tab(&dialog.view(&rt.state))
}

fn hit(rt: &mut Runtime<App>, node: &str) {
    let rect = rect_of(rt, node).unwrap_or_else(|| panic!("{node} was not drawn"));
    click(rt, rect);
    settle(rt, 3);
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

fn letter(rt: &mut Runtime<App>, key: &str) {
    press(rt, Key::Text(key.into()));
}

fn focus(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|el| el.focused && !el.exiting)
        .and_then(|el| el.key)
}

fn reads(rt: &Runtime<App>) -> &[Recorded] {
    rt.state.data.call_dialog_calls.as_deref().unwrap()
}

#[track_caller]
fn reached(rt: &mut Runtime<App>, expected: impl Fn(&Runtime<App>) -> bool) {
    let end = Instant::now() + Duration::from_secs(2);
    while !expected(rt) {
        assert!(
            Instant::now() < end,
            "the window did not reach the expected state"
        );
        settle(rt, 1);
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn land_whole(rt: &mut Runtime<App>, result: Result<ExactMessage, String>) {
    let exact = reads(rt)
        .iter()
        .find_map(|one| match one {
            Recorded::Exact(Request::Exact(_, 7, id), sender) if id == "dialog-step" => {
                Some(sender)
            }
            _ => None,
        })
        .expect("the open call's exact read");
    exact
        .send(result.map_err(alfonso_core::wire::transcript::ReadError::Failed))
        .unwrap();
    reached(rt, |rt| {
        matches!(opened(rt).reads.exact, Some(ExactRead::Answer(_)))
    });
}

fn whole(output: &str) -> ExactMessage {
    let mut message = conversation();
    let Part::Tool { content, .. } = &mut message.parts[0] else {
        unreachable!()
    };
    *content = Some(output.into());
    ExactMessage {
        message,
        unavailable: None,
    }
}

fn land_page(rt: &mut Runtime<App>) {
    land_diff_page(
        rt,
        json!({"hunks":[{"oldStart":12,"newStart":12,"lines":[{"kind":"delete","text":"let n = before;"},{"kind":"add","text":"let n = after;"}]}]}),
    );
}

fn land_diff_page(rt: &mut Runtime<App>, detail: Value) {
    land_page_source(rt, "<Diff hunks={view.detail.hunks} />", detail);
}

/// Puts the recorded edit's record on its entry. It says that there is a detail.
fn record_edit(rt: &mut Runtime<App>) {
    let records = include_str!("../../../fixtures/phone-reader-tool-display-v12/05-records.json");
    let records: Value = serde_json::from_str(records).unwrap();
    record(rt, "ck_edit", records["result"]["calls"]["ck_edit"].clone());
}

/// Opens the edit's page with a template of `source` over `detail`.
fn land_page_source(rt: &mut Runtime<App>, source: &str, detail: Value) {
    record_edit(rt);
    let mut document: Value = serde_json::from_str::<Value>(include_str!(
        "../../../fixtures/phone-reader-tool-display-v12/04-template.json"
    ))
    .unwrap()["result"]["template"]
        .clone();
    document["profile"] = json!("tool_page");
    document["source"] = json!(source);
    let digest = template_digest(&document);
    let view = reads(rt)
        .iter()
        .find_map(|one| match one {
            Recorded::Page(Request::Page(Read::Views(pins, _)), sender) if pins == &[EDIT_PIN] => {
                Some(sender)
            }
            _ => None,
        })
        .expect("exactly the opened edit's view pin");
    view.send(Ok(serde_json::to_vec(&json!({"result":{"views":{EDIT_PIN: {"provider":"aft","recordSchema":{},"reads":[],"templateRevision":1,"page":digest}}}})).unwrap())).unwrap();
    reached(rt, |rt| {
        reads(rt)
            .iter()
            .any(|one| matches!(one, Recorded::Page(Request::Page(Read::Detail(..)), _)))
    });
    for one in reads(rt) {
        let (bytes, sender) = match one {
            Recorded::Page(Request::Page(Read::Template(template)), sender)
                if template == &digest =>
            {
                (
                    serde_json::to_vec(&json!({"result":{"template":document}})).unwrap(),
                    sender,
                )
            }
            Recorded::Page(Request::Page(Read::Detail(_, id)), sender) if id == "ck_edit" => (
                serde_json::to_vec(&json!({"result":{"detail":detail}})).unwrap(),
                sender,
            ),
            _ => continue,
        };
        sender.send(Ok(bytes)).unwrap();
    }
    reached(rt, |rt| {
        rt.elements().iter().any(|el| {
            el.key
                .as_deref()
                .is_some_and(|key| key.starts_with("call-changes-"))
        })
    });
}

#[test]
fn pressing_a_call_with_a_page_opens_its_view() {
    let mut rt = window((1180., 800.));
    hit(&mut rt, SECOND);
    land_page(&mut rt);
    assert_eq!(selected(&rt), Tab::View);
    assert!(rect_of(&rt, "call-dialog-body").is_some());
}

#[test]
fn escape_closes_a_call_and_restores_the_chats_focus() {
    let mut rt = window((1180., 800.));
    let pane = crate::holder::pane_key(2);
    rt.update(|_, tx| tx.focus(pane.clone(), false));
    settle(&mut rt, 2);
    hit(&mut rt, FIRST);
    assert_eq!(opened(&rt).id.part, 0);
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(focus(&rt).as_deref(), Some(pane.as_str()));
}

#[test]
fn one_two_three_pick_view_raw_and_tool() {
    let mut rt = window((1180., 800.));
    hit(&mut rt, FIRST);
    for (key, tab) in [("1", Tab::View), ("2", Tab::Raw), ("3", Tab::Tool)] {
        letter(&mut rt, key);
        assert_eq!(selected(&rt), tab);
    }
    assert!(top_of(&rt, "Reading the session’s tools…").is_some());
    let sender = reads(&rt)
        .iter()
        .find_map(|read| match read {
            Recorded::Context(_, sender) => Some(sender),
            _ => None,
        })
        .unwrap();
    sender
        .send(Err("The session’s tools did not answer.".into()))
        .unwrap();
    reached(&mut rt, |rt| {
        top_of(rt, "The session’s tools did not answer.").is_some()
    });
}

#[test]
fn calls_step_in_order_and_stop_at_both_ends_without_rereading_the_plan() {
    let mut rt = window((1180., 800.));
    hit(&mut rt, FIRST);
    press(&mut rt, Key::Left);
    assert_eq!(opened(&rt).id.part, 0);
    press(&mut rt, Key::Right);
    assert!(has_text(&rt, "2 of 2"));
    press(&mut rt, Key::Right);
    assert!(has_text(&rt, "2 of 2"));
    let first_page = reads(&rt)
        .iter()
        .find_map(|read| match read {
            Recorded::Page(Request::Page(Read::Views(..)), sender) => Some(sender),
            _ => None,
        })
        .unwrap();
    first_page
        .send(Err("No provider view is available.".into()))
        .unwrap();
    let exact = reads(&rt)
        .iter()
        .find_map(|read| match read {
            Recorded::Exact(_, sender) => Some(sender),
            _ => None,
        })
        .unwrap();
    exact.send(Ok(whole("the whole result"))).unwrap();
    reached(&mut rt, |rt| opened(rt).id.part == 1);
    assert_eq!(opened(&rt).id.part, 1);
    press(&mut rt, Key::Left);
    reached(&mut rt, |rt| opened(rt).id.part == 0);
    assert_eq!(reads(&rt).iter().filter(|read| matches!(read, Recorded::Context(Request::Context(key), _) if key.1 == "call-dialog-test")).count(), 1);
}

/// A call that has ended can be opened before its output is stored: the
/// runner says how it ended first. The dialog never passes that off as an
/// empty output, and reads the call once more when the chat next changes
/// around it, whether its message did or another one followed.
#[test]
fn an_open_call_shows_its_output_once_it_is_stored() {
    const OUTPUT: &str = "\"updated\": true";
    let sent = |rt: &Runtime<App>| {
        reads(rt)
            .iter()
            .filter(|read| matches!(read, Recorded::Exact(..)))
            .count()
    };
    let land = |rt: &mut Runtime<App>, answer: ExactMessage| {
        let Some(Recorded::Exact(_, sender)) = reads(rt)
            .iter()
            .rfind(|read| matches!(read, Recorded::Exact(..)))
        else {
            panic!("no read of the whole call")
        };
        sender.send(Ok(answer.clone())).unwrap();
        reached(rt, |rt| opened(rt).reads.exact_message() == Some(&answer));
    };
    let change = |rt: &mut Runtime<App>, with: &dyn Fn(&mut Vec<Message>)| {
        rt.update(|s, _| {
            let key = opened_chat(s);
            let mut messages = s.data.told_messages(&key).to_vec();
            with(&mut messages);
            s.data.hold_messages(&key, &messages);
        });
        settle(rt, 4);
    };
    let unstored = || ExactMessage {
        message: conversation(),
        unavailable: Some("matching tool result not retained or not yet recorded for board".into()),
    };
    let mut rt = window((1180., 800.));
    hit(&mut rt, FIRST);
    land(&mut rt, unstored());
    settle(&mut rt, 4);
    assert!(!has_text(&rt, OUTPUT));
    assert_eq!(sent(&rt), 1, "nothing changed, so nothing is asked again");

    // The other call of the step ends.
    change(&mut rt, &|messages| {
        let Part::Tool { finished_at_ms, .. } = &mut messages[0].parts[1] else {
            unreachable!()
        };
        *finished_at_ms = Some(9_000);
    });
    assert_eq!(sent(&rt), 2);
    land(&mut rt, unstored());
    settle(&mut rt, 4);
    assert_eq!(sent(&rt), 2);

    // The Alfonso goes on, for which the step's results had to be stored. The
    // results are no entry of the chat's list, but the next step is.
    let follow = |id: &str, ordinal: u64| -> Message {
        serde_json::from_value(json!({"messageId":id,"ordinal":ordinal,"role":"assistant",
            "parts":[{"type":"text","text":"Going on."}]}))
        .unwrap()
    };
    change(&mut rt, &|messages| {
        messages.push(follow("results", 8));
    });
    assert_eq!(sent(&rt), 3);
    land(&mut rt, whole(r#"{"updated":true}"#));
    reached(&mut rt, |rt| has_text(rt, OUTPUT));
    change(&mut rt, &|messages| {
        messages.push(follow("later", 9));
    });
    assert_eq!(sent(&rt), 3, "an answered call is read no more");
}

/// The chat of the open call.
fn opened_chat(s: &App) -> alfonso_core::wire::transcript::Key {
    let Some(Dialog::Call(opened)) = &*s.windows.first().dialog else {
        panic!("a call dialog is open")
    };
    opened.chat.clone().unwrap()
}

#[test]
fn a_call_without_a_page_or_adapter_opens_the_plain_view() {
    let mut rt = window((1180., 800.));
    hit(&mut rt, FIRST);
    assert_eq!(selected(&rt), Tab::View);
    // The board's own view needs the whole input, which the chat shortened.
    // Until the whole call is read, the dialog draws no view in its place.
    assert!(top_of(&rt, "verb: update").is_none());
    let result = r#"{"updated":true}"#;
    land_whole(&mut rt, Ok(whole(result)));
    // The host returned the input shortened as well, so the board's view
    // can't be built, and the plain view is the one the call keeps.
    assert!(top_of(&rt, "verb: update").is_some());
    assert!(top_of(&rt, "OUTPUT").is_some());
    assert!(has_text(&rt, "\"updated\": true"));
    assert!(rect_of(&rt, "call-no-view").is_none());
}

#[test]
fn a_long_raw_value_shows_its_start_and_end_and_opens_the_middle() {
    let mut rt = window((1180., 800.));
    hit(&mut rt, FIRST);
    letter(&mut rt, "2");
    let output = (1..=30)
        .map(|i| format!("result line {i}:\n"))
        .collect::<String>();
    land_whole(&mut rt, Ok(whole(&output)));
    let rendered = |rt: &Runtime<App>, needle| {
        rt.elements()
            .iter()
            .any(|el| el.text.as_deref().is_some_and(|text| text.contains(needle)))
    };
    assert!(rendered(&rt, "result line 1:"));
    assert!(rendered(&rt, "result line 30:"));
    assert!(!rendered(&rt, "result line 20:"));
    assert!(rendered(&rt, "7 lines not shown"));
    rt.update(|_, tx| tx.focus("call-show-Output", false));
    press_return(&mut rt, false);
    assert!(rendered(&rt, "result line 20:"));
}

#[test]
fn file_changes_use_two_columns_only_at_the_wide_threshold() {
    for (size, wide) in [((1100., 850.), true), ((760., 850.), false)] {
        let mut rt = window(size);
        hit(&mut rt, SECOND);
        land_page(&mut rt);
        assert_eq!(
            rt.elements().iter().any(|el| el
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with("call-diff-pair-"))),
            wide
        );
        assert!(
            rt.elements()
                .iter()
                .any(|el| el.label.as_deref() == Some("Added: let n = after;"))
        );
    }
}

#[test]
fn a_failed_whole_read_says_why_and_preserves_the_shortened_input() {
    let mut rt = window((1180., 800.));
    hit(&mut rt, FIRST);
    letter(&mut rt, "2");
    let why = "Chat Views didn’t answer in time.";
    land_whole(&mut rt, Err(why.into()));
    assert!(top_of(&rt, why).is_some());
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.text.as_deref().is_some_and(|t| t.contains("bounded…")))
    );
    assert!(top_of(&rt, "Not reported · Shortened").is_some());
}

#[test]
fn drawing_calls_does_not_read_anything_until_one_is_opened() {
    let mut rt = window((1180., 800.));
    assert!(rect_of(&rt, FIRST).is_some());
    assert!(rect_of(&rt, SECOND).is_some());
    assert!(reads(&rt).is_empty(), "a closed call caused a read");
    hit(&mut rt, FIRST);
    assert!(
        reads(&rt)
            .iter()
            .any(|read| matches!(read, Recorded::Exact(..)))
    );
    assert!(
        !reads(&rt)
            .iter()
            .any(|read| matches!(read, Recorded::Page(..)))
    );
}

#[test]
fn a_script_driven_call_opens_and_reads_but_never_copies() {
    let mut rt = window((1180., 800.));
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("unchanged");
    rt.use_clipboard(&clipboard);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    hit(&mut rt, FIRST);
    letter(&mut rt, "2");
    land_whole(&mut rt, Ok(whole("the exact result")));
    letter(&mut rt, "c");
    hit(&mut rt, "call-copy-Output");
    assert_eq!(clipboard.content().unwrap().text(), "unchanged");
    rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s))
    });
    letter(&mut rt, "c");
    assert_eq!(clipboard.content().unwrap().text(), "the exact result");
}

fn has_text(rt: &Runtime<App>, needle: &str) -> bool {
    rt.elements()
        .iter()
        .any(|el| el.text.as_deref().is_some_and(|text| text.contains(needle)))
}

const COMMAND: &str = "cd /workspace/site && ./print-station";

fn shell_message() -> Message {
    serde_json::from_value(json!({"messageId":"dialog-step","ordinal":7,"role":"assistant","parts":[
        {"type":"tool","tool":"bash","status":"completed","arguments":{"command":COMMAND,"description":"Print the station observations"}},
        {"type":"tool","tool":"bash","status":"completed","arguments":{"command":"date -u","description":"Show the station clock"}}
    ]})).unwrap()
}

fn shell_result(output: &str) -> ExactMessage {
    let mut message = shell_message();
    let Part::Tool { content, .. } = &mut message.parts[0] else {
        unreachable!()
    };
    *content = Some(format!("{output}\n[task bash-0123456789abcdef]"));
    ExactMessage {
        message,
        unavailable: None,
    }
}

#[test]
fn a_shell_call_builds_view_first_from_the_reads_an_open_already_makes() {
    let mut rt = window_with_message((1180., 800.), shell_message());
    assert!(reads(&rt).is_empty());
    hit(&mut rt, FIRST);
    assert_eq!(selected(&rt), Tab::View);
    // The chat holds no output for the ended command, so its view waits for
    // the whole call rather than showing the command and then changing.
    assert!(top_of(&rt, "/workspace/site").is_none());
    land_whole(&mut rt, Ok(shell_result("one\ntwo\nthree")));
    reached(&mut rt, |rt| has_text(rt, "3 lines · Exit 0"));
    assert!(has_text(&rt, COMMAND));
    assert!(top_of(&rt, "/workspace/site").is_some());
    assert!(top_of(&rt, "Exit 0").is_some());
    assert_eq!(reads(&rt).len(), 2);
    assert!(
        reads(&rt)
            .iter()
            .any(|read| matches!(read, Recorded::Context(..)))
    );
    assert!(
        reads(&rt)
            .iter()
            .any(|read| matches!(read, Recorded::Exact(..)))
    );

    press(&mut rt, Key::Right);
    reached(&mut rt, |rt| has_text(rt, "date -u"));
    assert_eq!(selected(&rt), Tab::View);
    assert!(!has_text(&rt, COMMAND));
    assert!(!has_text(&rt, "one\ntwo\nthree"));
    assert_eq!(
        reads(&rt).len(),
        2,
        "stepping inside one message needs no new exact read"
    );
}

#[test]
fn command_and_output_copy_buttons_copy_only_their_exact_text() {
    let mut rt = window_with_message((1180., 800.), shell_message());
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.update(|s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s))
    });
    hit(&mut rt, FIRST);
    let printed = "  first line  \n\nsecond lineᚠ\n";
    land_whole(&mut rt, Ok(shell_result(printed)));
    reached(&mut rt, |rt| rect_of(rt, "call-view-3-copy").is_some());
    hit(&mut rt, "call-view-0-copy");
    assert_eq!(clipboard.content().unwrap().text(), COMMAND);
    rt.update(|_, tx| tx.focus("call-view-3-copy", false));
    press_return(&mut rt, false);
    assert_eq!(clipboard.content().unwrap().text(), printed);
    letter(&mut rt, "c");
    assert_eq!(
        clipboard.content().unwrap().text(),
        format!("COMMAND\n{COMMAND}\n/workspace/site\nOUTPUT · 3 lines · Exit 0\n{printed}")
    );
}

#[test]
fn long_command_output_keeps_the_tail_and_expands_in_the_dialog_viewport() {
    let output = (1..=5_000)
        .map(|i| format!("result line {i:04}\n"))
        .collect::<String>();
    let mut rt = window_with_message((900., 700.), shell_message());
    hit(&mut rt, FIRST);
    land_whole(&mut rt, Ok(shell_result(&output)));
    reached(&mut rt, |rt| rect_of(rt, "call-view-4-show").is_some());
    let elements = rt.elements();
    let output_card = elements
        .iter()
        .position(|el| el.key.as_deref() == Some("call-view-4"))
        .unwrap();
    let count = elements
        .iter()
        .filter(|el| {
            let mut parent = el.parent;
            while let Some(index) = parent {
                if index == output_card {
                    return true;
                }
                parent = elements[index].parent;
            }
            false
        })
        .count();
    let mounted_lines = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .filter(|element| {
                element
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("call-view-4-line-"))
            })
            .count()
    };
    assert!(count <= 12, "folded output mounted {count} descendants");
    assert!(has_text(&rt, "result line 0001"));
    assert!(has_text(&rt, "result line 5000"));
    assert!(!has_text(&rt, "result line 0130"));
    let header = rect_of(&rt, crate::dialog::HEAD).unwrap();
    let foot = rect_of(&rt, crate::dialog::FOOT).unwrap();
    rt.update(|_, tx| tx.focus("call-view-4-show", false));
    press_return(&mut rt, false);
    reached(&mut rt, |rt| mounted_lines(rt) > 0);
    assert!(
        mounted_lines(&rt) <= 64,
        "too many expanded rows mounted: {}",
        mounted_lines(&rt)
    );
    assert!(!has_text(&rt, "result line 5000"));
    let scroller = format!("call-scroll-{:?}-View", opened(&rt).call);
    rt.update(|_, tx| tx.scroll_to_instant(scroller, 0., 1_000_000.));
    reached(&mut rt, |rt| has_text(rt, "result line 5000"));
    assert!(!has_text(&rt, "result line 0001"));
    assert!(mounted_lines(&rt) <= 64);
    assert_eq!(rect_of(&rt, crate::dialog::HEAD), Some(header));
    assert_eq!(rect_of(&rt, crate::dialog::FOOT), Some(foot));
}

const VIEW_WORK: &str = "wi_aabbccdd";
const VIEW_ASK: &str = "ask_aabbccdd";
const WORDS_END: &str = "The very last sentence sits here.";

fn rich_view(action: Option<call_view::Action>) -> call_view::View {
    use call_view::{Fact, Part as ViewPart, View};
    let mut brief =
        "The sample covers the station's last good reading and why the chart kept it. ".repeat(80);
    brief.push_str("\n\n");
    brief.push_str(WORDS_END);
    View {
        head: None,
        action,
        parts: vec![
            ViewPart::Facts(vec![Fact {
                icon: None,
                label: None,
                text: "Sample station".into(),
                copies: None,
            }]),
            ViewPart::words(brief),
        ],
    }
}

fn window_with_view(action: Option<call_view::Action>) -> Runtime<App> {
    let mut rt = window((900., 700.));
    hit(&mut rt, FIRST);
    rt.update(|s, _| {
        active_mut(s, crate::state::FIRST).unwrap().scene_view = Some(rich_view(action))
    });
    reached(&mut rt, |rt| rect_of(rt, "call-view-1-show").is_some());
    rt
}

fn visible_text(rt: &Runtime<App>, text: &str) -> bool {
    rt.elements().iter().any(|element| {
        element
            .text
            .as_deref()
            .is_some_and(|value| value.contains(text))
            && element.visible[2] > 0.
            && element.visible[3] > 0.
    })
}

fn show_all_words(rt: &mut Runtime<App>) {
    rt.update(|_, tx| tx.focus("call-view-1-show", false));
    press_return(rt, false);
    reached(rt, |rt| rect_of(rt, "call-view-1-show").is_none());
}

#[test]
fn show_all_words_unfolds_in_place_and_keeps_the_end() {
    let mut rt = window_with_view(None);
    assert_eq!(rect_of(&rt, "call-view-1-preview").unwrap()[3], 232.);
    assert!(!visible_text(&rt, WORDS_END));
    let footer = rect_of(&rt, crate::dialog::FOOT);
    show_all_words(&mut rt);
    assert!(
        has_text(&rt, WORDS_END),
        "Show all lost the end of the words"
    );
    let scroll = format!("call-scroll-{:?}-View", opened(&rt).call);
    rt.update(|_, tx| tx.scroll_to_bottom_instant(scroll));
    reached(&mut rt, |rt| visible_text(rt, WORDS_END));
    assert_eq!(rect_of(&rt, crate::dialog::FOOT), footer);
}

const WORDS_WIDE: (f32, f32) = (1400., 1000.);
const WORDS_NARROW: (f32, f32) = (900., 700.);

fn note_words_window(size: (f32, f32)) -> (Runtime<App>, usize) {
    let mut rt = window_of(size);
    // The sample wraps near the preview cutoff. Use the same bundled face on every platform.
    rt.set_font_families("Inter", "ui-monospace");
    rt.update(|s, _| scenes::show(s, "note"));
    let index = opened(&rt)
        .scene_view
        .as_ref()
        .unwrap()
        .parts
        .iter()
        .position(|part| matches!(part, call_view::Part::Words { fold: Some(_), .. }))
        .expect("the note exceeds the character threshold");
    reached(&mut rt, |rt| opened(rt).words_heights.contains_key(&index));
    (rt, index)
}

fn assert_note_words_fit(rt: &Runtime<App>, index: usize) {
    let key = format!("call-view-{index}");
    assert!(
        rect_of(rt, &format!("{key}-show")).is_none(),
        "fitting words still offer Show all (measured {} points)",
        opened(rt).words_heights[&index]
    );
    assert!(rect_of(rt, &format!("{key}-preview")).is_none());
    let height = rect_of(rt, &key).expect("the note card is drawn")[3];
    assert!(
        height < 234.,
        "the note card still reserves the preview height: {height}"
    );
    assert!(visible_text(rt, "Leave the last reading on the chart."));
}

#[test]
fn note_words_that_fit_have_no_fold_or_fixed_height() {
    let (rt, index) = note_words_window(WORDS_WIDE);
    assert_note_words_fit(&rt, index);
}

#[test]
fn the_same_note_words_in_a_narrow_dialog_show_the_fold() {
    let (rt, index) = note_words_window(WORDS_NARROW);
    assert!(
        rect_of(&rt, &format!("call-view-{index}-show")).is_some(),
        "cut words do not offer Show all (measured {} points)",
        opened(&rt).words_heights[&index]
    );
    assert_eq!(
        rect_of(&rt, &format!("call-view-{index}-preview")).unwrap()[3],
        232.
    );
}

#[test]
fn widening_the_dialog_removes_the_words_fold_when_the_note_fits() {
    let (mut rt, index) = note_words_window(WORDS_NARROW);
    let height = opened(&rt).words_heights[&index];
    assert!(rect_of(&rt, &format!("call-view-{index}-show")).is_some());
    rt.set_viewport(WORDS_WIDE, 1.);
    reached(&mut rt, |rt| opened(rt).words_heights[&index] < height);
    assert_note_words_fit(&rt, index);
    rt.set_viewport(WORDS_NARROW, 1.);
    reached(&mut rt, |rt| opened(rt).words_heights[&index] == height);
    assert!(rect_of(&rt, &format!("call-view-{index}-show")).is_some());
}

#[test]
fn a_fitting_words_card_keeps_the_window_quiet_after_an_equal_report() {
    use alfonso_core::views::{Component, Node};

    let (mut rt, index) = note_words_window(WORDS_WIDE);
    // Keep the real dialog in the window, without the sample's filling lists behind it.
    rt.update(|s, _| {
        s.set_shown_root(Node::pane(1, Component::Empty));
        s.model.agents.clear();
    });
    // Measure app-driven builds, not the debug-only check of live-only handlers.
    rt.check_live_only(false);
    settle(&mut rt, 48);
    assert_note_words_fit(&rt, index);
    let key = format!("call-view-{index}");
    let before = rect_of(&rt, &key).unwrap();
    let version = crate::shown::Shown::version(&rt.state.windows.first().dialog);

    // Both windows give the dialog the same width, but centring moves the card and reports it again.
    rt.set_viewport((WORDS_WIDE.0 + 80., WORDS_WIDE.1), 1.);
    rt.frame(0.);
    let after = rect_of(&rt, &key).unwrap();
    assert!(after[0] > before[0]);
    assert_eq!(after[2..], before[2..]);
    settle(&mut rt, 48);
    assert_eq!(
        crate::shown::Shown::version(&rt.state.windows.first().dialog),
        version,
        "the equal-height layout report wrote the dialog"
    );
    let commits = rt.stats.commits;
    assert_eq!(
        rt.wake_deadline(),
        None,
        "the settled note scheduled a wake"
    );
    for _ in 0..3 {
        assert!(
            !rt.frame(1. / 60.),
            "the settled note asked for another frame"
        );
    }
    assert_eq!(
        rt.stats.commits, commits,
        "the settled note rebuilt the window"
    );
}

const TOOL_DESCRIPTION: &str = "call-tool-description-text";
const TOOL_SHOW_ALL: &str = "call-show-description";

fn tool_description_window() -> Runtime<App> {
    let mut rt = window_of((1400., 1000.));
    rt.set_font_families("Inter", "ui-monospace");
    rt.update(|s, _| scenes::show(s, "tool-fits"));
    assert!(
        opened(&rt)
            .info(&rt.state)
            .unwrap()
            .description
            .unwrap()
            .chars()
            .count()
            > 900
    );
    reached(&mut rt, |rt| opened(rt).description_height.is_some());
    rt
}

#[test]
fn a_fitting_tool_description_has_no_show_all() {
    let rt = tool_description_window();
    assert!(
        rect_of(&rt, TOOL_SHOW_ALL).is_none(),
        "a fitting tool description still offers Show all (measured {:?})",
        opened(&rt).description_height,
    );
    assert!(visible_text(
        &rt,
        "Wait for the result to finish before reading it."
    ));
}

#[test]
fn narrowing_and_widening_the_tool_tab_rechecks_its_description_fold() {
    let mut rt = tool_description_window();
    let wide = opened(&rt).description_height.unwrap();
    rt.set_viewport((560., 700.), 1.);
    reached(&mut rt, |rt| opened(rt).description_height.unwrap() > wide);
    assert!(
        rect_of(&rt, TOOL_SHOW_ALL).is_some(),
        "a cut tool description does not offer Show all (measured {:?})",
        opened(&rt).description_height,
    );
    rt.set_viewport((1400., 1000.), 1.);
    reached(&mut rt, |rt| opened(rt).description_height == Some(wide));
    assert!(rect_of(&rt, TOOL_SHOW_ALL).is_none());
}

#[test]
fn a_fitting_tool_description_keeps_the_window_quiet_after_an_equal_report() {
    let mut rt = tool_description_window();
    rt.update(|s, _| {
        s.set_shown_root(alfonso_core::views::Node::pane(
            1,
            crate::views::Component::Empty,
        ));
        s.model.agents.clear();
    });
    rt.check_live_only(false);
    settle(&mut rt, 48);
    let before = rect_of(&rt, TOOL_DESCRIPTION).unwrap();
    let version = crate::shown::Shown::version(&rt.state.windows.first().dialog);
    // The width stays capped, but centring the dialog moves the measured text.
    rt.set_viewport((1480., 1000.), 1.);
    rt.frame(0.);
    let after = rect_of(&rt, TOOL_DESCRIPTION).unwrap();
    assert!(after[0] > before[0]);
    assert_eq!(after[2..], before[2..]);
    settle(&mut rt, 48);
    assert_eq!(
        crate::shown::Shown::version(&rt.state.windows.first().dialog),
        version,
        "the equal-height Tool description report wrote the dialog",
    );
    let commits = rt.stats.commits;
    assert_eq!(rt.wake_deadline(), None, "the Tool tab scheduled a wake");
    assert!(
        !rt.frame(1. / 60.),
        "the settled Tool tab asked for a frame"
    );
    assert_eq!(rt.stats.commits, commits, "the Tool tab rebuilt the window");
}

fn list_action_destinations(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let agent = s.model.agents[0].id.clone();
        let item = serde_json::from_value(json!({"id":VIEW_WORK,"type":"Mason","title":"Sample station work","state":"done","session":{"runner":"broca","harness":"broca","session":"station-reader-review"}})).unwrap();
        s.model.work.entry(agent.clone()).or_default().push(item);
        s.model.closed_asks.entry(agent).or_default().push(alfonso_core::model::ClosedAsk {
            id: VIEW_ASK.into(), question: "Check the sample readings?".into(), outcome: "answered".into(),
            answer: Some("Yes".into()), closed_at: 60_000,
            ..alfonso_core::model::ClosedAsk::default()
        });
    });
}

fn assert_same_open_view(rt: &mut Runtime<App>, top: f32) {
    reached(rt, |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Call(_)))
            && (opened(rt).view_scroll.get() - top).abs() < 0.5
            && rt.elements().iter().any(|el| {
                el.key.as_deref() == Some("call-view-action") && (el.scrolled[1] - top).abs() < 0.5
            })
    });
    assert_eq!(selected(rt), Tab::View);
    assert!(opened(rt).expanded.contains(&1));
    assert!(rect_of(rt, "call-view-1-show").is_none());
}

fn move_view_down(rt: &mut Runtime<App>) -> f32 {
    let scroll = format!("call-scroll-{:?}-View", opened(rt).call);
    rt.update(|_, tx| tx.scroll_to_instant(scroll, 0., 12.));
    reached(rt, |rt| opened(rt).view_scroll.get() >= 11.);
    opened(rt).view_scroll.get()
}

#[test]
fn open_the_work_covers_the_call_without_asking_the_gate_and_back_or_escape_returns() {
    let mut rt = window_with_view(call_view::Action::from_ref(
        "Open the work",
        "work",
        VIEW_WORK,
    ));
    list_action_destinations(&mut rt);
    reached(&mut rt, |rt| rect_of(rt, "call-view-action").is_some());
    show_all_words(&mut rt);
    let top = move_view_down(&mut rt);
    crate::gate::take_authorized();
    hit(&mut rt, "call-view-action");
    reached(&mut rt, |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Work(_)))
            && rt.state.can_go(crate::state::FIRST, false)
    });
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(rt.state.windows.first().covered_dialogs.len(), 1);
    rt.update(|s, tx| s.go(false, tx));
    assert_same_open_view(&mut rt, top);
    rt.update(|s, tx| s.go(true, tx));
    reached(&mut rt, |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Work(_)))
    });
    press(&mut rt, Key::Escape);
    assert_same_open_view(&mut rt, top);

    rt.update(|s, tx| {
        let (agent, item) = s
            .model
            .work
            .iter()
            .find_map(|(agent, rows)| {
                rows.iter()
                    .find(|row| row.id == VIEW_WORK)
                    .map(|row| (agent.clone(), row.clone()))
            })
            .unwrap();
        assert!(crate::dialog::work::open_item(s, &agent, &item, tx));
    });
    press(&mut rt, Key::Escape);
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "ordinary Work opening no longer replaces the Call"
    );
}

#[test]
fn history_restores_looked_up_work_over_its_call_after_cache_eviction() {
    use crate::dialog::work::lookup;
    use alfonso_core::{history::Shown, wire::work_row};

    let mut rt = window_with_view(call_view::Action::from_ref(
        "Open the work",
        "work",
        VIEW_WORK,
    ));
    rt.update(|s, _| {
        s.work_row_reads = Some(Default::default());
        for rows in s.model.work.values_mut() {
            rows.retain(|row| row.id != VIEW_WORK);
        }
    });
    reached(&mut rt, |rt| rect_of(rt, "call-view-action").is_some());
    hit(&mut rt, "call-view-action");
    reached(&mut rt, |rt| {
        crate::screen_tests::top_of(rt, lookup::FINDING).is_some()
    });
    let owner = rt
        .state
        .model
        .agents
        .iter()
        .find(|agent| agent.id != *rt.state.windows.first().focus)
        .unwrap()
        .id
        .clone();
    rt.update(|s, _| {
        let reads = s.work_row_reads.as_mut().unwrap();
        assert_eq!(reads.calls.len(), 1);
        assert_eq!(
            reads.calls[0].1,
            json!({"method":"work.row", "params":{"id": VIEW_WORK}})
        );
        let mut sample: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/work-row-v1/worker-by-item.json"
        ))
        .unwrap();
        sample["reply"]["result"]["id"] = json!(VIEW_WORK);
        sample["reply"]["result"]["ownerAgentId"] = json!(&owner);
        // The recorded row has only an accounting entry. History needs a
        // worker whose chat was registered when the link was opened.
        sample["reply"]["result"]["session"] = json!({
            "runner":"thalamus-harness", "harness":"opencode2", "session":"session-bg_native"
        });
        reads
            .replies
            .pop_front()
            .unwrap()
            .send(work_row::reply(Ok(
                serde_json::to_vec(&sample["reply"]).unwrap()
            )))
            .unwrap();
    });
    let work_shown = |rt: &Runtime<App>| {
        matches!(rt.state.windows.first().dialog.as_ref().and_then(Dialog::reading),
        Some(Shown::Work(work)) if work.agent == owner && work.item == VIEW_WORK && work.snapshot.is_some())
    };
    reached(&mut rt, work_shown);
    assert_eq!(rt.state.windows.first().covered_dialogs.len(), 1);
    rt.update(|s, tx| s.go(false, tx));
    reached(&mut rt, |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Call(_)))
    });
    rt.update(|s, tx| {
        s.windows
            .get_mut(tx.window_key())
            .work_search
            .evict_found(VIEW_WORK);
        assert!(
            s.model
                .work
                .values()
                .flatten()
                .all(|work| work.id != VIEW_WORK)
        );
        s.go(true, tx);
    });
    reached(&mut rt, work_shown);
    assert_eq!(rt.state.windows.first().covered_dialogs.len(), 1);
    assert_eq!(
        rt.state.work_row_reads.as_ref().unwrap().calls.len(),
        1,
        "history must reopen from the snapshot without reading work.row"
    );
}

#[test]
fn open_the_ask_covers_the_call_but_the_chat_opener_still_replaces_it() {
    let mut rt = window_with_view(call_view::Action::from_ref("Open the ask", "ask", VIEW_ASK));
    list_action_destinations(&mut rt);
    reached(&mut rt, |rt| rect_of(rt, "call-view-action").is_some());
    show_all_words(&mut rt);
    let top = move_view_down(&mut rt);
    hit(&mut rt, "call-view-action");
    reached(&mut rt, |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Ask(_)))
    });
    press(&mut rt, Key::Escape);
    assert_same_open_view(&mut rt, top);

    rt.update(|s, _| {
        let agent = s.model.agents[0].id.clone();
        crate::panes::ask_dialog::open_from_chat(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &agent,
            &crate::chat::items::Opens {
                ask: VIEW_ASK.into(),
                outcome: "answered".into(),
                answer: Some("Yes".into()),
                closed_at: 60_000,
            },
            "Check the sample readings?",
        );
    });
    press(&mut rt, Key::Escape);
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "ordinary Ask opening no longer replaces the Call"
    );
}

#[test]
fn unsupported_link_kind_does_not_draw_an_action() {
    let rt = window_with_view(call_view::Action::from_ref(
        "Open in Rooms",
        "link",
        "room:weather-notes",
    ));
    assert!(
        rect_of(&rt, "call-view-action").is_none(),
        "an unsupported link was drawn as a View action"
    );
}

#[test]
fn chat_not_readable_exact_reply_releases_the_open_calls_contents() {
    use alfonso_core::wire::Op;
    use alfonso_core::wire::transcript::ReadError;

    let mut rt = window((1400., 1000.));
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    hit(&mut rt, FIRST);
    let chat = opened(&rt).chat.clone().unwrap();
    let raw =
        include_bytes!("../../../fixtures/phone-reader-chat-not-readable-v1/03-exact-read.json");
    let refusal = subc_client_rs::CallError::Module(serde_json::from_slice(raw).unwrap());
    let refusal =
        alfonso_core::wire::transcript::not_readable(Op::OccipitalTranscriptPage, &refusal)
            .unwrap();
    let exact = reads(&rt)
        .iter()
        .find_map(|read| match read {
            Recorded::Exact(_, reply) => Some(reply),
            _ => None,
        })
        .expect("an exact read of the opened call");
    exact.send(Err(ReadError::NotReadable(refusal))).unwrap();

    reached(&mut rt, |rt| {
        top_of(rt, "This chat can’t be shown in the app.").is_some()
    });
    assert!(!opened(&rt).holds_read_content());
    assert!(rt.state.data.exact_steps.of(&chat, "dialog-step").is_none());
    assert!(rect_of(&rt, "call-tabs").is_none());
    let count = reads(&rt).len();
    rt.frame(600.);
    settle(&mut rt, 3);
    assert_eq!(reads(&rt).len(), count);
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
}
