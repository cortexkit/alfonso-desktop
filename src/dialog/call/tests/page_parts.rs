//! Provider pages holding the catalog's newer parts, opened as a person
//! opens a call: the dialog's own reads are answered with the published
//! template examples, and the View draws, copies and acts on the page they
//! evaluate to.

use super::*;

mod declined;
mod live;
mod loads;
mod new_only;
mod rules;
mod twins;
mod watched;

const PIN: &str =
    "tp1:fieldwork:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc:1";
const KEY: &str = "ck_page";
const PARTS: &str =
    include_str!("../../../../fixtures/occipital-template-rows-v25/template-call-page-parts.json");
const MORE_PARTS: &str = include_str!(
    "../../../../fixtures/occipital-template-rows-v26/template-call-page-more-parts.json"
);
/// The Copy of the published parts page: every block once, in order, each
/// payload as given.
const PARTS_COPY: &str = "Finished\nFolder: crates/occipital-module\nExit code: 0\nTags: slow, network\n\
     Output · 194 lines · Exit 0\nrunning 210 tests\n190 lines · 18204 bytes omitted\n\
     test result: ok\nStandard error\nwarning: unused import\n\nsrc/send.rs\n\
     12 café: send(sent).await;\nA memory\nSends are held while the runner restarts.\n\
     1 of 4 matches shown\nNo pictures came back.";
const MORE_PARTS_COPY: &str = "src/send.rs\n-send(sent);\n+send(sent).await;\ndocs/held.md\nNew file\n\
     +# Held messages\nsrc/sending.rs\nMoved from src/send_old.rs\n\
     fn send(sent: Message) {\n    queue.push(sent);\n}\n\n\
     12: fn send(sent: Message)\n88: fn hold(sent: Message)\n\
     Picture unavailable.\nCheck **every** held message, then restart the runner.\n\
     Write the release notes · Done\nCheck the held sends · Two left · Working\n\
     agent_a1 to agent_b2\nDelivered\nApp: Finder · com.apple.finder\nFlows: nightly, weekly\n\
     Held: Yes\nSize: 2 KiB\nCalls: 3";
/// A work item the window lists, so a page's row naming it can open it.
const WORK: &str = VIEW_WORK;

/// A published example: its template's source, the call's input and the
/// detail the template reads.
struct Example {
    source: String,
    input: Value,
    detail: Value,
}

fn example(vector: &str) -> Example {
    let vector: Value = serde_json::from_str(vector).unwrap();
    let context: Value =
        serde_json::from_str(vector["request"]["ctx_json"].as_str().unwrap()).unwrap();
    let tool = &context["context"]["tool"];
    Example {
        source: String::from_utf8(base64(vector["request"]["src"].as_str().unwrap())).unwrap(),
        input: tool["input"]["value"].clone(),
        detail: tool["view"]["value"]["detail"].clone(),
    }
}

/// Decodes the examples' standard base64, which the application itself has
/// no dependency for.
fn base64(text: &str) -> Vec<u8> {
    let digit = |byte: u8| -> u32 {
        u32::from(match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => panic!("not base64: {byte}"),
        })
    };
    let mut bytes = Vec::new();
    for chunk in text.trim_end_matches('=').as_bytes().chunks(4) {
        let mut value = 0;
        for (place, byte) in chunk.iter().enumerate() {
            value |= digit(*byte) << (18 - 6 * place);
        }
        bytes.extend(&value.to_be_bytes()[1..chunk.len()]);
    }
    bytes
}

/// A message holding the pinned call and, after it, an unpinned call to
/// step to.
fn message(tool: &str, input: Value, media: Value) -> Message {
    serde_json::from_value(
        json!({"messageId":"dialog-step","ordinal":7,"role":"assistant","parts":[
            {"type":"tool","tool":tool,"status":"completed","callKey":KEY,"schemaPin":PIN,
             "input":input,"content":"Done.","media":media},
            {"type":"tool","tool":"fieldwork","status":"completed","callKey":"ck_next",
             "input":{"folder":"next"},"content":"Next done."}
        ]}),
    )
    .unwrap()
}

/// Opens the pinned call and answers its whole-message read.
fn open(size: (f32, f32), message: Message) -> Runtime<App> {
    let mut rt = window_with_message(size, message.clone());
    list_action_destinations(&mut rt);
    hit(&mut rt, FIRST);
    land_whole(
        &mut rt,
        Ok(ExactMessage {
            message,
            unavailable: None,
        }),
    );
    rt
}

fn template(source: &str) -> (Value, String) {
    let mut document: Value = serde_json::from_str::<Value>(include_str!(
        "../../../../fixtures/phone-reader-tool-display-v12/04-template.json"
    ))
    .unwrap()["result"]["template"]
        .clone();
    document["profile"] = json!("tool_page");
    document["source"] = json!(source);
    let digest = template_digest(&document);
    (document, digest)
}

/// The page reads of the open call, in the order they were asked.
fn page_reads(rt: &Runtime<App>) -> Vec<Read> {
    reads(rt)
        .iter()
        .filter_map(|one| match one {
            Recorded::Page(Request::Page(read), _) => Some(read.clone()),
            _ => None,
        })
        .collect()
}

/// Waits for the read `wanted` names and gives it `reply`.
fn answer(rt: &mut Runtime<App>, wanted: impl Fn(&Read) -> bool, reply: Result<Value, String>) {
    reached(rt, |rt| page_reads(rt).iter().any(&wanted));
    // The latest such read: another window may have asked the same before.
    let sender = reads(rt)
        .iter()
        .rev()
        .find_map(|one| match one {
            Recorded::Page(Request::Page(read), sender) if wanted(read) => Some(sender.clone()),
            _ => None,
        })
        .unwrap();
    sender
        .send(reply.map(|value| serde_json::to_vec(&value).unwrap()))
        .unwrap();
}

fn views(rt: &mut Runtime<App>, digest: &str) {
    answer(
        rt,
        |read| matches!(read, Read::Views(pins, _) if pins == &[PIN]),
        Ok(json!({"result":{"views":{PIN: {
            "provider":"aft","recordSchema":{},"reads":[],"templateRevision":1,"page":digest
        }}}})),
    );
}

fn template_read(rt: &mut Runtime<App>, document: Value, digest: String) {
    answer(
        rt,
        move |read| matches!(read, Read::Template(asked) if *asked == digest),
        Ok(json!({"result":{"template":document}})),
    );
}

fn records(rt: &mut Runtime<App>, record: Value) {
    answer(
        rt,
        |read| matches!(read, Read::Records(_, calls) if calls == &[KEY]),
        Ok(
            json!({"result":{"calls":{KEY:{"detail":true,"record":record}},"loadingWindowMs":5000}}),
        ),
    );
}

fn detail(rt: &mut Runtime<App>, detail: Result<Value, String>) {
    answer(
        rt,
        |read| matches!(read, Read::Detail(_, call) if call == KEY),
        detail.map(|detail| json!({"result":{"detail":detail}})),
    );
}

/// Whether the View draws a provider page lowered to the dialog's parts.
fn page_drawn(rt: &Runtime<App>) -> bool {
    rt.elements().iter().any(|el| {
        el.key
            .as_deref()
            .is_some_and(|key| key.starts_with("call-page-"))
    })
}

/// Answers every page read of the open call with a template of `source`
/// over `detail`, and waits for the page.
fn land(rt: &mut Runtime<App>, source: &str, value: Value) {
    let (document, digest) = template(source);
    views(rt, &digest);
    template_read(rt, document, digest);
    records(rt, json!({}));
    detail(rt, Ok(value));
    reached(rt, |rt| !opened(rt).reads.reading_page() && page_drawn(rt));
}

/// Gives the open call a newer detail, as an accepted later read of it
/// would, without the dialog asking for it.
fn accept_detail(rt: &mut Runtime<App>, value: Value) {
    rt.update(move |s, _| {
        let opened = active_mut(s, crate::state::FIRST).unwrap();
        let chat = opened.chat.clone().unwrap();
        let bytes = serde_json::to_vec(&json!({"result":{"detail":value}})).unwrap();
        let errors = opened
            .reads
            .display
            .landed(&Read::Detail(chat, KEY.into()), Ok(bytes));
        assert!(errors.is_empty(), "{errors:?}");
    });
    settle(rt, 3);
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|el| !el.exiting && el.key.as_deref() == Some(key))
}

fn watch_clipboard(rt: &mut Runtime<App>) -> rune::clipboard::MemoryClipboard {
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    clipboard.set_text("unchanged");
    clipboard
}

fn copied(clipboard: &rune::clipboard::MemoryClipboard) -> String {
    clipboard.content().unwrap().text().to_owned()
}

fn scroller(rt: &Runtime<App>) -> String {
    format!("call-scroll-{:?}-View", opened(rt).id)
}

#[test]
fn the_published_pages_draw_every_newer_part_and_copy_it_whole() {
    let parts = [
        "Finished",
        "crates/occipital-module",
        "slow, network",
        "OUTPUT",
        "194 lines · Exit 0",
        "running 210 tests",
        "190 lines · 18204 bytes omitted",
        "test result: ok",
        "STANDARD ERROR",
        "warning: unused import",
        "src/send.rs",
        "café: send(sent).await;",
        "A memory",
        "Sends are held while the runner restarts.",
        "1 of 4 matches shown",
        "No pictures came back.",
    ];
    let more_parts = [
        "send.rs",
        "send(sent).await;",
        "held.md",
        "New file",
        "# Held messages",
        "sending.rs",
        "Moved from src/send_old.rs",
        "Lines 40–42 of 212",
        "    queue.push(sent);",
        "fn hold(sent: Message)",
        "Picture unavailable.",
        "every",
        "Write the release notes",
        "Two left",
        "Delivered",
        "com.apple.finder",
        "nightly, weekly",
        "2 KiB",
    ];
    for (vector, copy, texts) in [
        (PARTS, PARTS_COPY, &parts[..]),
        (MORE_PARTS, MORE_PARTS_COPY, &more_parts[..]),
    ] {
        let example = example(vector);
        let mut rt = open(
            (1180., 900.),
            message("fieldwork", example.input, json!([])),
        );
        let clipboard = watch_clipboard(&mut rt);
        land(&mut rt, &example.source, example.detail);
        for text in texts {
            assert!(has_text(&rt, text), "the page did not draw {text:?}");
        }
        // Each block is drawn at its place in the tree, in reading order.
        let tops: Vec<f32> = (0..)
            .map_while(|at| rect_of(&rt, &format!("call-page-[{at}]")))
            .map(|rect| rect[1])
            .collect();
        assert!(tops.len() >= 5 && tops.is_sorted(), "{tops:?}");
        // Looking, scrolling and moving the focus copy nothing.
        let scroll = scroller(&rt);
        rt.update(move |_, tx| tx.scroll_to_instant(scroll, 0., 400.));
        press(&mut rt, Key::Tab);
        settle(&mut rt, 2);
        assert_eq!(copied(&clipboard), "unchanged");

        letter(&mut rt, "c");
        assert_eq!(copied(&clipboard), copy);

        // Raw still shows the call's own input and result.
        letter(&mut rt, "2");
        assert_eq!(selected(&rt), Tab::Raw);
        assert!(has_text(&rt, "Done."));
        letter(&mut rt, "c");
        assert_eq!(copied(&clipboard), "Done.");
        hit(&mut rt, "call-copy-Input");
        let input: Value = serde_json::from_str(&copied(&clipboard)).unwrap();
        assert_eq!(&input, &example_input(vector));
    }
}

fn example_input(vector: &str) -> Value {
    example(vector).input
}

#[test]
fn a_memory_stays_words_while_a_work_item_opens_by_pointer_and_key() {
    let source = "<Rows rows={view.detail.rows} />\n<Matches groups={view.detail.groups} />";
    let value = json!({
        "rows": [
            {"label": "Check the held sends", "open": WORK},
            {"label": "Ask the other Fonso", "open": "peer:agent_b2"},
            {"label": "Recall the memory", "open": "memory:42"},
        ],
        "groups": [
            {"title": "A memory", "open": "memory:42", "lines": [{"text": "Sends are held."}]},
            {"title": "The held sends", "open": WORK, "lines": [{"n": 3, "text": "hold(sent)"}]},
        ],
    });
    let mut rt = open((1180., 900.), message("fieldwork", json!({}), json!([])));
    land(&mut rt, source, value);
    let row = "call-page-[0]-0-row-0";
    assert!(has_text(&rt, "Recall the memory") && has_text(&rt, "Ask the other Fonso"));
    // Only the work item is a control; the agent's thread and the memory
    // keep their words with nothing to press or focus.
    let controls: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|el| {
            el.role == "link"
                && el
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("call-page-"))
        })
        .filter_map(|el| el.label)
        .collect();
    assert_eq!(
        controls,
        ["Check the held sends, Open", "The held sends, Open"]
    );
    assert!(!has_key(&rt, "call-page-[0]-0-row-1") && !has_key(&rt, "call-page-[0]-0-row-2"));
    assert!(!has_key(&rt, "call-page-[1]-0-group-0-open"));

    crate::gate::take_authorized();
    hit(&mut rt, row);
    reached(&mut rt, |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Work(_)))
    });
    assert!(crate::gate::take_authorized().is_empty());
    press(&mut rt, Key::Escape);
    reached(&mut rt, |rt| has_key(rt, row));

    let group = "call-page-[1]-0-group-1-open";
    rt.update(move |_, tx| tx.focus(group, false));
    press_return(&mut rt, false);
    reached(&mut rt, |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Work(_)))
    });
}

#[test]
fn folds_open_in_place_by_pointer_and_key_and_copy_stays_whole() {
    let start: String = (1..=40).map(|line| format!("line {line:02}\n")).collect();
    let long = "a station word ".repeat(400);
    let source = "<Output streams={view.detail.streams} />\n<Fold text={view.detail.long} />";
    let value = json!({"streams": [{"name": "out", "start": start}], "long": long});
    let mut rt = open((1180., 900.), message("fieldwork", json!({}), json!([])));
    let clipboard = watch_clipboard(&mut rt);
    land(&mut rt, source, value);
    assert!(!has_text(&rt, "line 20"));
    let output_fold = "call-page-[0]-1-0-0-show";
    hit(&mut rt, output_fold);
    reached(&mut rt, |rt| has_text(rt, "line 20"));
    assert!(!has_key(&rt, output_fold));

    let words_fold = "call-page-[1]-0-show";
    reached(&mut rt, |rt| has_key(rt, words_fold));
    rt.update(move |_, tx| tx.focus(words_fold, false));
    press_return(&mut rt, false);
    reached(&mut rt, |rt| !has_key(rt, words_fold));

    letter(&mut rt, "c");
    assert_eq!(
        copied(&clipboard),
        format!("Output\n{start}\n{long}"),
        "Copy takes every line, folded or not"
    );
}

#[test]
fn a_long_page_scrolls_to_its_last_control_which_pointer_and_key_reach() {
    let rows: Vec<Value> = (1..=40)
        .map(|n| json!({"label": format!("Station {n:02}")}))
        .chain([json!({"label": "Open the held sends", "open": WORK})])
        .collect();
    let mut rt = open((900., 600.), message("fieldwork", json!({}), json!([])));
    land(
        &mut rt,
        "<Rows rows={view.detail.rows} />",
        json!({"rows": rows}),
    );
    let last = "call-page-[0]-0-row-40";
    assert!(!visible_text(&rt, "Open the held sends"));
    let scroll = scroller(&rt);
    rt.update(move |_, tx| tx.scroll_to_instant(scroll, 0., 100_000.));
    reached(&mut rt, |rt| visible_text(rt, "Open the held sends"));
    hit(&mut rt, last);
    reached(&mut rt, |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Work(_)))
    });
    press(&mut rt, Key::Escape);
    reached(&mut rt, |rt| has_key(rt, last));
    rt.update(move |_, tx| tx.focus(last, false));
    press_return(&mut rt, false);
    reached(&mut rt, |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Work(_)))
    });
}

/// Presses the control keyed `key` as it was last drawn, after `change`
/// has changed the window but before it is drawn again: the press reaches
/// the control the person saw.
fn press_after(rt: &mut Runtime<App>, key: &str, change: impl FnOnce(&mut App, &mut rune::Tx)) {
    let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("{key} was not drawn"));
    rt.update(change);
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt, 3);
}

fn work_open(rt: &Runtime<App>) -> bool {
    matches!(&*rt.state.windows.first().dialog, Some(Dialog::Work(_)))
}

const STALE_SOURCE: &str = "<Rows rows={view.detail.rows} />\n<Fold text={view.detail.long} />";

fn stale_detail(label: &str) -> Value {
    json!({
        "rows": [{"label": label, "open": WORK}],
        "long": format!("{label} ").repeat(120),
    })
}

#[test]
fn a_row_replaced_while_pressed_cannot_open_on_release() {
    let mut rt = open((1180., 900.), message("fieldwork", json!({}), json!([])));
    land(&mut rt, STALE_SOURCE, stale_detail("Check the held sends"));
    let row = "call-page-[0]-0-row-0";
    let [x, y, w, h] = rect_of(&rt, row).expect("first work item");
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(&mut rt, 2);
    assert!(!work_open(&rt));
    accept_detail(&mut rt, stale_detail("Recount the sends"));
    reached(&mut rt, |rt| has_text(rt, "Recount the sends"));
    let [a, b, w, h] = rect_of(&rt, row).expect("replacement work item");
    assert!((a..a + w).contains(&x) && (b..b + h).contains(&y));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(!work_open(&rt), "the held click opened a changed row");
    hit(&mut rt, row);
    reached(&mut rt, work_open);
}

#[test]
fn a_fold_replaced_while_pressed_stays_folded_until_a_fresh_press() {
    let mut rt = open((1180., 900.), message("fieldwork", json!({}), json!([])));
    land(&mut rt, STALE_SOURCE, stale_detail("Check the held sends"));
    let fold = "call-page-[1]-0-show";
    reached(&mut rt, |rt| has_key(rt, fold));
    let [x, y, w, h] = rect_of(&rt, fold).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(&mut rt, 2);
    assert!(opened(&rt).page_folds.is_empty());
    accept_detail(&mut rt, stale_detail("Recount the sends"));
    reached(&mut rt, |rt| has_text(rt, "Recount the sends"));
    let [a, b, w, h] = rect_of(&rt, fold).unwrap();
    assert!((a..a + w).contains(&x) && (b..b + h).contains(&y));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(
        opened(&rt).page_folds.is_empty(),
        "the held click opened the new folded words"
    );
    hit(&mut rt, fold);
    reached(&mut rt, |rt| !has_key(rt, fold));
    assert_eq!(opened(&rt).page_folds.len(), 1);
}

#[test]
fn a_control_drawn_for_a_block_does_nothing_once_the_block_changes() {
    let mut rt = open((1180., 900.), message("fieldwork", json!({}), json!([])));
    land(&mut rt, STALE_SOURCE, stale_detail("Check the held sends"));
    let row = "call-page-[0]-0-row-0";
    press_after(&mut rt, row, |s, _| {
        let opened = active_mut(s, crate::state::FIRST).unwrap();
        let chat = opened.chat.clone().unwrap();
        let bytes = serde_json::to_vec(
            &json!({"result":{"detail":stale_detail("Recount the held sends")}}),
        )
        .unwrap();
        opened
            .reads
            .display
            .landed(&Read::Detail(chat, KEY.into()), Ok(bytes));
    });
    assert!(!work_open(&rt), "a row from before the page changed opened");
    assert!(has_text(&rt, "Recount the held sends"));
    let fold = "call-page-[1]-0-show";
    reached(&mut rt, |rt| has_key(rt, fold));
    press_after(&mut rt, fold, |s, _| {
        let opened = active_mut(s, crate::state::FIRST).unwrap();
        let chat = opened.chat.clone().unwrap();
        let bytes =
            serde_json::to_vec(&json!({"result":{"detail":stale_detail("Hold the sends")}}))
                .unwrap();
        opened
            .reads
            .display
            .landed(&Read::Detail(chat, KEY.into()), Ok(bytes));
    });
    assert!(
        opened(&rt).page_folds.is_empty(),
        "a stale Show all unfolded"
    );
    assert!(has_key(&rt, fold));

    // The row drawn for the page as it is now opens.
    hit(&mut rt, row);
    reached(&mut rt, work_open);
}

#[test]
fn a_control_drawn_for_one_call_does_nothing_after_stepping_to_another() {
    let mut rt = open((1180., 900.), message("fieldwork", json!({}), json!([])));
    land(&mut rt, STALE_SOURCE, stale_detail("Check the held sends"));
    let fold = "call-page-[1]-0-show";
    reached(&mut rt, |rt| has_key(rt, fold));
    hit(&mut rt, fold);
    assert_eq!(opened(&rt).page_folds.len(), 1);
    let row = "call-page-[0]-0-row-0";
    press_after(&mut rt, row, |s, tx| super::super::step(s, tx, true));
    assert!(!work_open(&rt), "a row of the previous call opened");
    reached(&mut rt, |rt| has_text(rt, "Next done."));
    assert!(
        opened(&rt).page_folds.is_empty(),
        "a fold of the previous call carried over"
    );
}

#[test]
fn a_pointer_selection_in_a_page_part_copies_only_what_it_selects() {
    let example = example(PARTS);
    let mut rt = open(
        (1180., 900.),
        message("fieldwork", example.input, json!([])),
    );
    let clipboard = watch_clipboard(&mut rt);
    land(&mut rt, &example.source, example.detail);
    let node = rt
        .elements()
        .into_iter()
        .find(|el| el.text.as_deref() == Some("warning: unused import\n"))
        .expect("the error stream's text");
    let [x, y, _, _] = node.rect;
    let [width, _] = node.text_size.expect("measured text");
    rt.pointer_move(x + 0.5, y + 8.);
    rt.pointer_down(x + 0.5, y + 8.);
    rt.frame(0.);
    rt.pointer_move(x + width - 0.5, y + 8.);
    rt.frame(0.);
    rt.pointer_up(x + width - 0.5, y + 8.);
    settle(&mut rt, 2);
    let mut selection = None;
    rt.update(|_, tx| selection = tx.text_selection().map(|chosen| chosen.text().to_owned()));
    let selection = selection.expect("the drag selected text");
    assert!(selection.starts_with("warning: unused"), "{selection:?}");
    letter(&mut rt, "c");
    assert_eq!(copied(&clipboard), selection);
}

/// Answers every page read asked after the first `from`, each by its kind,
/// with a template of `source` over `value`. Returns how many have been
/// answered.
fn answer_since(rt: &mut Runtime<App>, from: usize, source: &str, value: &Value) -> usize {
    let (document, digest) = template(source);
    let asked: Vec<_> = reads(rt)
        .iter()
        .filter_map(|one| match one {
            Recorded::Page(Request::Page(read), sender) => Some((read.clone(), sender.clone())),
            _ => None,
        })
        .collect();
    for (read, sender) in &asked[from..] {
        let reply = match read {
            Read::Views(..) => json!({"result":{"views":{PIN: {
                "provider":"aft","recordSchema":{},"reads":[],"templateRevision":1,"page":digest
            }}}}),
            Read::Template(_) => json!({"result":{"template":document}}),
            Read::Records(..) => json!({"result":{"calls":{KEY:{"detail":true,"record":{}}},
                                        "loadingWindowMs":5000}}),
            Read::Detail(..) => json!({"result":{"detail":value}}),
        };
        sender
            .send(Ok(serde_json::to_vec(&reply).unwrap()))
            .unwrap();
    }
    asked.len()
}

/// The dialog the shared window `key` shows, if it is a call's.
fn opened_in<'a>(rt: &'a Runtime<App>, key: &str) -> Option<&'a Opened> {
    match &*rt.state.windows.get(Some(key)).dialog {
        Some(Dialog::Call(opened)) => Some(opened),
        _ => None,
    }
}

fn settle_both(rt: &mut Runtime<App>, other: &str) {
    settle(rt, 1);
    rt.with_window(other, |window| settle(window, 1));
}

#[test]
fn the_same_call_in_two_windows_keeps_each_windows_folds_and_controls() {
    use crate::screen_tests::window_draws::in_window;
    crate::windows::let_tests_open_windows();
    let mut rt = open((1180., 900.), message("fieldwork", json!({}), json!([])));
    land(&mut rt, STALE_SOURCE, stale_detail("Check the held sends"));
    rt.update(crate::windows::new_window);
    settle(&mut rt, 2);
    let b = rt.shared_window_keys()[0].to_owned();
    let (chat, id) = (opened(&rt).chat.clone().unwrap(), opened(&rt).id.clone());
    in_window(&mut rt, &b, move |s, tx| {
        assert!(super::super::reopen(s, &chat, &id, tx));
    });
    let row = "call-page-[0]-0-row-0";
    let fold = "call-page-[1]-0-show";
    let shows = |rt: &mut Runtime<App>, key: &str, b: &str| {
        rt.with_window(b, |window| has_key(window, key)).unwrap()
    };
    let mut answered = page_reads(&rt).len();
    for _ in 0..200 {
        settle_both(&mut rt, &b);
        if shows(&mut rt, fold, &b) {
            break;
        }
        // The other window asks for what it doesn't already hold.
        answered = answer_since(
            &mut rt,
            answered,
            STALE_SOURCE,
            &stale_detail("Check the held sends"),
        );
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    assert!(shows(&mut rt, fold, &b), "the second window drew the page");

    // Showing a fold whole in one window leaves the other's folded.
    reached(&mut rt, |rt| has_key(rt, fold));
    hit(&mut rt, fold);
    settle_both(&mut rt, &b);
    assert_eq!(opened(&rt).page_folds.len(), 1);
    assert!(opened_in(&rt, &b).unwrap().page_folds.is_empty());
    assert!(shows(&mut rt, fold, &b));

    // The second window steps away; a press it held for the call it left
    // does nothing there, and the first window is untouched.
    let held = rt
        .with_window(&b, |window| rect_of(window, row))
        .flatten()
        .expect("the second window's row");
    rt.with_window(&b, move |window| {
        window.update(|s, tx| super::super::step(s, tx, true));
        let (x, y) = (held[0] + held[2] / 2., held[1] + held[3] / 2.);
        window.pointer_move(x, y);
        window.pointer_down(x, y);
        window.pointer_up(x, y);
        settle(window, 3);
    });
    settle_both(&mut rt, &b);
    assert!(
        opened_in(&rt, &b).is_some(),
        "the second window opened something"
    );
    assert!(opened_in(&rt, &b).unwrap().page_folds.is_empty());
    assert_eq!(opened(&rt).page_folds.len(), 1);
    assert!(has_key(&rt, row));

    // The first window's row still opens, in the first window alone.
    hit(&mut rt, row);
    reached(&mut rt, work_open);
    assert!(opened_in(&rt, &b).is_some());
}
