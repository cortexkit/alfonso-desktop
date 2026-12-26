//! Tool results the runner cut before the model saw them, as Chat Views
//! serves them for OpenCode 2, Claude Code and Antigravity. The text the
//! model was given ends with the runner's note on what was left out. Opening
//! the call, in the chat at the most technical level and in the step log,
//! must show that whole text, note included, with nothing cut again by this
//! app.

use super::{
    chat_result_cut::listed, click, paired_reads::window_with_recorder, press_key, rect_of,
};
use crate::chat::served;
use crate::{chat::levels::Level, panes::step_log, state::FIRST, views::Component};
use alfonso_chat::list::shared::Kind;
use alfonso_core::step_log::laid_out;
use rune::Key;
use serde_json::{Value, json};

const PAGE: &str = "session.transcript_page";
const NOTE: &str = "[The runner cut this result: ";

struct Case {
    page: &'static [u8],
    exact: &'static [u8],
    failed: bool,
}

/// One case per host shape: OpenCode 2 cut by bytes, Claude Code's
/// fallback for a refusal too long to show, and an Antigravity cut error.
fn cases() -> [Case; 3] {
    [
        Case {
            page: include_bytes!(
                "../../fixtures/phone-reader-tool-result-cut-hosts-v2/01-opencode2-bytes-first-page.json"
            ),
            exact: include_bytes!(
                "../../fixtures/phone-reader-tool-result-cut-hosts-v2/02-opencode2-bytes-first-exact.json"
            ),
            failed: false,
        },
        Case {
            page: include_bytes!(
                "../../fixtures/phone-reader-tool-result-cut-hosts-v2/25-claude-code-fallback-first-page.json"
            ),
            exact: include_bytes!(
                "../../fixtures/phone-reader-tool-result-cut-hosts-v2/26-claude-code-fallback-first-exact.json"
            ),
            failed: true,
        },
        Case {
            page: include_bytes!(
                "../../fixtures/phone-reader-tool-result-cut-hosts-v2/29-antigravity-error-first-page.json"
            ),
            exact: include_bytes!(
                "../../fixtures/phone-reader-tool-result-cut-hosts-v2/30-antigravity-error-first-exact.json"
            ),
            failed: true,
        },
    ]
}

fn shows(rt: &rune::Runtime<crate::state::App>, want: impl Fn(&str) -> bool) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(&want))
}

fn replay(pane: Component, case: &Case) {
    let reply: Value = serde_json::from_slice(case.exact).unwrap();
    let message = &reply["result"]["messages"][0];
    let id = message["messageId"].as_str().unwrap();
    let ordinal = message["ordinal"].as_u64().unwrap();
    let part = message["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|part| part["type"] == "tool")
        .unwrap();
    let call_id = part["callId"].as_str().unwrap();
    assert_eq!(part["isError"], case.failed);
    let result = part["content"].as_str().unwrap();
    assert_eq!(result.matches(NOTE).count(), 1);
    // Both places lay JSON out with indents and leave other text as it came;
    // either way every line of the result, the note's included, is shown.
    let (whole, json) = laid_out(result);
    assert!(whole.contains(NOTE));
    if !json {
        assert_eq!(whole, result);
    }
    let mut w = window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), pane);
        s.chats.remove(agent);
        if pane == Component::Chat {
            s.chat_pick(FIRST, agent, Level::Everything);
        }
        here.reply_when(
            PAGE,
            json!({"messageOrdinal": ordinal}),
            case.exact.to_vec(),
        )
        .reply(PAGE, case.page.to_vec())
        .events("session.chat_watch", vec![listed(case.page)]);
    });
    let row = if pane == Component::Chat {
        match part["order"].as_u64() {
            Some(order) => format!("row-{}", served::numbered(id, order, Kind::Call)),
            None => format!("row-{}", served::call(id, call_id)),
        }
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
    w.until("the whole result", |rt| shows(rt, |text| text == whole));
    // Nothing stands in for part of the result: neither the call dialog's
    // bar for hidden lines and its "Shortened" mark, nor the step log's
    // control for showing the rest.
    assert!(!shows(&w.rt, |text| text.ends_with("lines not shown")
        || text.contains("Shortened")
        || text.starts_with("Show all ")));
    assert!(w.rt.elements().iter().all(|e| {
        e.exiting
            || !e.label.as_deref().is_some_and(|label| {
                label.starts_with("Show all ") || label.ends_with(", Show all")
            })
    }));
    let asked = w.here.asked();
    let reads: Vec<_> = asked
        .iter()
        .filter(|r| r.method == PAGE && r.params.get("messageOrdinal").is_some())
        .collect();
    assert_eq!(reads.len(), 1);
    assert_eq!(reads[0].params["messageOrdinal"], ordinal);
    assert_eq!(reads[0].params["session"], w.agent);
    assert!(asked.iter().all(|r| !r.write));
}

#[test]
fn chat_raw_output_shows_each_host_s_whole_cut_result() {
    for case in &cases() {
        replay(Component::Chat, case);
    }
}

#[test]
fn step_log_shows_each_host_s_whole_cut_result() {
    for case in &cases() {
        replay(Component::StepLog, case);
    }
}
