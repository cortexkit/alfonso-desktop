//! A brief call row has the byte count but no output. Chat and the Step log
//! must open the right step and show the result the model actually received.

use super::{click, paired_reads::window_with_recorder, press_key, press_return, rect_of};
use crate::{chat::levels::Level, panes::step_log, state::FIRST, views::Component};
use alfonso_chat::list::sample::Sample;
use rune::Key;
use serde_json::{Value, json};

const PAGE: &str = "session.transcript_page";

/// The page as the opening of the chat's list, which the step log reads.
pub(super) fn listed(page: &[u8]) -> Vec<u8> {
    let page = serde_json::from_slice(page).unwrap();
    serde_json::to_vec(&Sample::of_page(&page).opening()).unwrap()
}

fn replay(pane: Component, page: &[u8], exact: &[u8], failed: bool) {
    let reply: Value = serde_json::from_slice(exact).unwrap();
    let message = &reply["result"]["messages"][0];
    let id = message["messageId"].as_str().unwrap();
    let part = &message["parts"][0];
    assert_eq!(message["ordinal"], 2);
    assert_eq!(part["isError"], failed);
    let result = part["content"].as_str().unwrap();
    let notice = if failed {
        "code: tool_result_too_large"
    } else {
        "[The runner cut this result: 1 more lines (65537 bytes) were left out.]"
    };
    assert!(result.contains(notice));
    let mut w = window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), pane);
        s.chats.remove(agent);
        if pane == Component::Chat {
            s.chat_pick(FIRST, agent, Level::Everything);
        }
        here.reply_when(PAGE, json!({"messageOrdinal":2}), exact.to_vec())
            .reply(PAGE, page.to_vec())
            .events("session.chat_watch", vec![listed(page)]);
    });
    let row = if pane == Component::Chat {
        format!("row-{}", crate::chat::served::call(id, "cut-fixture"))
    } else {
        step_log::head_key(2, id)
    };
    w.until(&row, |rt| rect_of(rt, &row).is_some());
    let at = rect_of(&w.rt, &row).unwrap();
    click(&mut w.rt, at);
    if pane == Component::Chat {
        w.until("call dialog", |rt| {
            rect_of(rt, "call-dialog-body").is_some()
        });
        press_key(&mut w.rt, Key::Text("2".into()));
    } else if !failed {
        w.until("the shortened output's expansion control", |rt| {
            rt.elements().iter().any(|e| {
                !e.exiting
                    && e.label
                        .as_deref()
                        .is_some_and(|text| text.starts_with("Show all "))
            })
        });
        press_key(&mut w.rt, Key::Text("o".into()));
    }
    w.until(notice, |rt| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(notice)))
    });
    let asked = w.here.asked();
    let reads: Vec<_> = asked
        .iter()
        .filter(|r| r.method == PAGE && r.params.get("messageOrdinal").is_some())
        .collect();
    assert_eq!(reads.len(), 1);
    assert_eq!(reads[0].params["messageOrdinal"], 2);
    assert_eq!(reads[0].params["session"], w.agent);
    assert!(asked.iter().all(|r| !r.write));
}

fn check(pane: Component) {
    replay(
        pane,
        include_bytes!("../../fixtures/phone-reader-tool-result-cut-v1/01-cut-on-page.json"),
        include_bytes!("../../fixtures/phone-reader-tool-result-cut-v1/02-cut-on-exact.json"),
        false,
    );
    replay(
        pane,
        include_bytes!("../../fixtures/phone-reader-tool-result-cut-v1/03-cut-off-page.json"),
        include_bytes!("../../fixtures/phone-reader-tool-result-cut-v1/04-cut-off-exact.json"),
        true,
    );
}

#[test]
fn chat_raw_output_keeps_the_cut_notice_and_discard_error() {
    check(Component::Chat);
}

#[test]
fn step_log_keeps_the_cut_notice_and_discard_error() {
    check(Component::StepLog);
}

const NOTE: &str = "[The runner cut this result: ";

fn shows(rt: &rune::Runtime<crate::state::App>, want: impl Fn(&str) -> bool) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(&want))
}

fn show_all_control(rt: &rune::Runtime<crate::state::App>) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting
            && e.label.as_deref().is_some_and(|label| {
                label.starts_with("Show all ") || label.ends_with(", Show all")
            })
    })
}

/// The runner's note always stands on a line of its own. Opening the call must show
/// the whole text the model was given, note included, with nothing cut again by
/// this app. A text of many lines opens folded, as any long output does: the chat's
/// Raw tab keeps its first and last lines around a bar for the rest, and the step
/// log shows its first lines with a control for all of them. Once the person opens
/// that fold the whole text is drawn; a single long line is never folded.
fn replay_whole(pane: Component, page: &[u8], exact: &[u8], folded: bool) {
    let reply: Value = serde_json::from_slice(exact).unwrap();
    let message = &reply["result"]["messages"][0];
    let id = message["messageId"].as_str().unwrap();
    let part = &message["parts"][0];
    assert_eq!(message["ordinal"], 2);
    assert_eq!(part["isError"], false);
    let result = part["content"].as_str().unwrap();
    assert_eq!(part["outputBytes"], result.len());
    assert_eq!(result.matches(NOTE).count(), 1);
    let note = result.lines().last().unwrap();
    assert!(note.starts_with(NOTE));
    // Neither place re-indents text that isn't JSON, so the whole result is
    // drawn exactly as served.
    let (whole, json) = alfonso_core::step_log::laid_out(result);
    assert!(!json);
    assert_eq!(whole, result);
    let mut w = window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), pane);
        s.chats.remove(agent);
        if pane == Component::Chat {
            s.chat_pick(FIRST, agent, Level::Everything);
        }
        here.reply_when(PAGE, json!({"messageOrdinal":2}), exact.to_vec())
            .reply(PAGE, page.to_vec())
            .events("session.chat_watch", vec![listed(page)]);
    });
    let row = if pane == Component::Chat {
        format!("row-{}", crate::chat::served::call(id, "cut-fixture"))
    } else {
        step_log::head_key(2, id)
    };
    w.until(&row, |rt| rect_of(rt, &row).is_some());
    let at = rect_of(&w.rt, &row).unwrap();
    click(&mut w.rt, at);
    if pane == Component::Chat {
        w.until("call dialog", |rt| {
            rect_of(rt, "call-dialog-body").is_some()
        });
        // The Raw tab, which shows what the model was given.
        press_key(&mut w.rt, Key::Text("2".into()));
    }
    if folded {
        w.until("the folded output", show_all_control);
        if pane == Component::Chat {
            // The fold keeps the last lines, so the note is already in sight.
            assert!(shows(&w.rt, |text| text.ends_with(note)));
            assert!(shows(&w.rt, |text| text.ends_with("lines not shown")));
            w.rt.update(|_, tx| tx.focus("call-show-Output", false));
            press_return(&mut w.rt, false);
        } else {
            press_key(&mut w.rt, Key::Text("o".into()));
        }
    }
    w.until("the whole result", |rt| shows(rt, |text| text == whole));
    // Nothing stands in for part of the result: neither the call dialog's
    // bar for hidden lines and its "Shortened" mark, nor the step log's
    // control for showing the rest.
    assert!(!shows(&w.rt, |text| text.ends_with("lines not shown")
        || text.contains("Shortened")
        || text.starts_with("Show all ")));
    assert!(!show_all_control(&w.rt));
    let asked = w.here.asked();
    let reads: Vec<_> = asked
        .iter()
        .filter(|r| r.method == PAGE && r.params.get("messageOrdinal").is_some())
        .collect();
    assert_eq!(reads.len(), 1);
    assert_eq!(reads[0].params["messageOrdinal"], 2);
    assert_eq!(reads[0].params["session"], w.agent);
    assert!(asked.iter().all(|r| !r.write));
}

fn check_whole(pane: Component) {
    // 2,000 empty lines, then the note: the kept text ends a line, so the
    // note follows it directly.
    replay_whole(
        pane,
        include_bytes!("../../fixtures/phone-reader-tool-result-cut-v2/01-cut-on-page.json"),
        include_bytes!("../../fixtures/phone-reader-tool-result-cut-v2/02-cut-on-exact.json"),
        true,
    );
    // Part of one long line: the runner breaks the line before its note.
    replay_whole(
        pane,
        include_bytes!("../../fixtures/phone-reader-tool-result-cut-v2/03-cut-line-page.json"),
        include_bytes!("../../fixtures/phone-reader-tool-result-cut-v2/04-cut-line-exact.json"),
        false,
    );
}

#[test]
fn chat_raw_output_shows_the_whole_result_with_the_note_on_its_own_line() {
    check_whole(Component::Chat);
}

#[test]
fn step_log_shows_the_whole_result_with_the_note_on_its_own_line() {
    check_whole(Component::StepLog);
}
