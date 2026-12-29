//! A call pressed in a quick session's chat opens the page a Fonso's opens,
//! read over the session's own link: its input and output whole, the tool's
//! own page, the calls beside it. What was read of one session's call is
//! never shown for another's, though both have the same harness and session
//! id, and nothing lands once the session is no longer proved or is deleted.
//!
//! `SESSIONS_CAPTURE=<folder> cargo test -p alfonso-desktop --lib -- \
//!  --ignored capture_quick_call`
//!
//! writes pictures of that page, on a computer with a graphics device.

use std::cell::RefCell;

use alfonso_chat::list::sample::Sample;
use alfonso_core::history::Document;
use alfonso_core::panes::call_dialog::{CallRef, Tab};
use alfonso_core::wire::tool_display::template_digest;

use super::super::press;
use super::*;
use crate::dialog::Dialog;
use crate::dialog::call::Opened;
use crate::source::quick_sessions::recorders::row;
use crate::source::quick_sessions::tests::B;

/// The view the runner names for the sample's edit.
const EDIT_PIN: &str =
    "tp1:edit:eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee:1";
/// What the sample's first call read, as its whole message gives it.
const OUTPUT: &str = "1: Count the loaves before noon";
const FILE: &str = "notes/bakery-plan.md";

fn fixture(path: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(path);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// Puts two calls before the words of the recorded chat's answer: a file
/// read, whose output the page leaves out as a chat's pages do, and an edit,
/// whose tool has a page of its own.
pub(in super::super) fn with_calls(page: &mut Value) {
    let answer = page["result"]["messages"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|message| message["role"] == "assistant")
        .expect("the recorded answer");
    let mut parts = vec![
        json!({"type": "tool", "tool": "read", "partIndex": 0, "partKey": "tool-0",
            "callId": "call-one", "callKey": "ck_one", "status": "completed",
            "input": {"filePath": FILE}, "arguments": json!({"filePath": FILE}).to_string(),
            "argumentsTruncated": false, "outputBytes": OUTPUT.len()}),
        json!({"type": "tool", "tool": "edit", "partIndex": 1, "partKey": "tool-1",
            "callId": "call-two", "callKey": "ck_edit", "status": "completed",
            "schemaPin": EDIT_PIN, "detail": true,
            "record": {"added": 1, "durationMs": 12, "outcome": "success", "removed": 1},
            "input": {"path": "src/main.rs"},
            "arguments": json!({"path": "src/main.rs"}).to_string(),
            "argumentsTruncated": false, "outputBytes": 12}),
    ];
    let mut words = answer["parts"][0].clone();
    words["partIndex"] = json!(2);
    words["partKey"] = json!("2");
    if words.get("order").is_some() {
        for (at, part) in parts.iter_mut().enumerate() {
            part["order"] = json!(at);
        }
        words["order"] = json!(2);
    }
    parts.push(words);
    answer["parts"] = Value::Array(parts);
}

/// The answer to a read of `runner`'s chat: its page, or the message asked
/// for whole, whose first call then gives `output`.
fn page(runner: Runner, output: &str, params: &Value) -> Value {
    let mut page = fixture(&format!(
        "phone-reader-quick-session-v1/{}.json",
        runner.sample("01-page")
    ));
    with_calls(&mut page);
    let result = &mut page["result"];
    if let Some(ordinal) = params.get("messageOrdinal") {
        result["fullContent"] = json!(true);
        let messages = result["messages"].as_array_mut().unwrap();
        messages.retain(|message| message["ordinal"] == *ordinal);
        for message in messages {
            for (part, said) in message["parts"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .zip([output, "The file was changed."])
            {
                part["content"] = json!(said);
            }
        }
    }
    page
}

/// Has `recorder` answer what `runner`'s chat with its two calls is read
/// with, and what the page of each call reads.
pub(in super::super) fn serve(recorder: &Recorder, runner: Runner, output: &'static str) {
    let script = &recorder.script;
    // The chat's list, for each time the page of a call opens it.
    let list = Sample::of_page(&page(runner, output, &Value::Null)).opening();
    for _ in 0..3 {
        script.queue_made_watch("session.chat_watch", vec![json!(list)]);
    }
    script.queue_reply(Archive::ChatV2, &runner.sample("02-details"));
    // Served and never queued: the chat's page and one message of it are
    // asked for by one method, in an order the test doesn't settle.
    script.serve("session.transcript_page", move |params| {
        page(runner, output, params)
    });
    let mut document =
        fixture("phone-reader-tool-display-v12/04-template.json")["result"]["template"].clone();
    document["profile"] = json!("tool_page");
    document["source"] = json!("<Diff hunks={view.detail.hunks} />");
    let views = json!({"result": {"views": {EDIT_PIN: {"provider": "aft", "recordSchema": {},
        "reads": [], "templateRevision": 1, "page": template_digest(&document)}}}});
    script.serve("display.views", move |_| views.clone());
    script.serve(
        "display.template",
        move |_| json!({"result": {"template": document}}),
    );
    script.serve("session.tool_detail", |_| {
        json!({"result": {"detail": {"hunks": [{"oldStart": 12, "newStart": 12, "lines": [
            {"kind": "delete", "text": "let shelf = before;"},
            {"kind": "add", "text": "let shelf = after;"}]}]}}})
    });
}

/// A window showing `runner`'s quick session, whose chat has the two calls.
pub(in super::super) fn showing(runner: Runner) -> Chat {
    let (mut rig, a) = listed(runner);
    serve(&a, runner, OUTPUT);
    click_row(&mut rig.rt, A, "qs_a");
    let chat = shown(&rig).expect("the row's chat shows");
    until_drawn(&mut rig, runner.reply());
    Chat { rig, a, chat }
}

/// The keys of the rows of the calls `chat` holds, in order.
pub(in super::super) fn call_rows(rig: &Rig, chat: &QuickChatKey) -> Vec<String> {
    use crate::chat::items::Entry;
    use crate::chat::rows::Thing;
    let of = alfonso_chat::list::screens::Reading::own(&chat.listed());
    let things = rig.rt.state.data.chat_drawn.things(&of);
    let calls = things.filter_map(|thing| match thing {
        Thing::Entry(entry) => match &**entry {
            Entry::Call(call) => Some(format!("row-{}", call.id)),
            _ => None,
        },
        Thing::Item(_) => None,
    });
    calls.collect()
}

pub(in super::super) fn call_page(rig: &Rig) -> Option<&Opened> {
    match &*rig.rt.state.windows.first().dialog {
        Some(Dialog::Call(opened)) => Some(opened),
        _ => None,
    }
}

/// Whether something drawn has `words` in it.
fn says(rig: &Rig, words: &str) -> bool {
    drawn_texts(&rig.rt)
        .iter()
        .any(|drawn| drawn.contains(words))
}

#[track_caller]
fn until_says(rig: &mut Rig, words: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !says(rig, words) {
        assert!(
            std::time::Instant::now() < deadline,
            "{words:?} not drawn; drawn: {:?}",
            drawn_texts(&rig.rt)
        );
        rig.rt.frame(1. / 60.);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// Presses the `at`th call of `chat`.
fn press_call(rig: &mut Rig, chat: &QuickChatKey, at: usize) {
    let rows = call_rows(rig, chat);
    click_key(&mut rig.rt, &rows[at]);
    assert!(call_page(rig).is_some(), "no call page opened");
}

/// What `recorder` was asked since the last look: each request's method and its
/// parameters.
fn reads(recorder: &Recorder) -> Vec<(String, Value)> {
    recorder
        .take_captured()
        .into_iter()
        .map(|got| serde_json::from_slice::<Value>(&got.body).unwrap_or_default())
        .filter_map(|body| Some((body["method"].as_str()?.to_owned(), body["params"].clone())))
        .collect()
}

/// Whether the page shows the tool's own page, a change with its lines.
fn shows_the_change(rig: &Rig) -> bool {
    rig.rt.elements().iter().any(|e| {
        e.key
            .as_deref()
            .is_some_and(|key| key.starts_with("call-changes-"))
    })
}

/// Waits for the tool's own page; else fails, saying what the session's
/// computer was asked and what is drawn.
#[track_caller]
fn until_the_change(rig: &mut Rig, recorder: &Recorder) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !shows_the_change(rig) {
        assert!(
            std::time::Instant::now() < deadline,
            "no page of the tool's own; asked {:#?}, drawn {:?}",
            reads(recorder),
            drawn_texts(&rig.rt)
        );
        rig.rt.frame(1. / 60.);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// The first call opens with what it was asked and what came back, both in
/// full, as one of the session's two, under the session's own title.
#[test]
fn a_call_opens_with_its_input_and_output_and_its_place_among_the_calls() {
    for runner in RUNNERS {
        let Chat { mut rig, a, chat } = showing(runner);
        a.take_captured();
        press_call(&mut rig, &chat, 0);
        until_says(&mut rig, "1 of 2");
        press(&mut rig.rt, Key::Text("2".into()));
        until_says(&mut rig, OUTPUT);
        assert!(says(&rig, FILE), "{runner:?}: no input");
        assert!(!says(&rig, "Not reported"), "{runner:?}");
        let title = row_of(runner.receipt(), A, "Studio", "qs_a")["title"].clone();
        let whose = title
            .as_str()
            .unwrap_or(crate::chat::subject::QUICK_SPEAKER);
        assert!(says(&rig, whose), "{runner:?}: {whose:?} not in the head");
        // Each read names the session as its row does, over its own link.
        let whole: Vec<Value> = reads(&a)
            .into_iter()
            .filter(|(_, params)| params.get("messageOrdinal").is_some())
            .map(|(_, params)| params)
            .collect();
        assert_eq!(whole.len(), 1, "{runner:?}: the message was read once");
        assert_eq!(whole[0]["session"], json!(chat.session()));

        press(&mut rig.rt, Key::Escape);
        assert!(call_page(&rig).is_none());
        assert_eq!(shown(&rig), Some(chat), "the session went with its page");
    }
}

/// The arrows step to the next call and back, and a tool that has a page of
/// its own shows it.
#[test]
fn stepping_reaches_the_next_call_whose_tool_has_its_own_page() {
    let Chat { mut rig, a, chat } = showing(Runner::OpenCode);
    press_call(&mut rig, &chat, 0);
    until_says(&mut rig, "1 of 2");
    press(&mut rig.rt, Key::Right);
    until_says(&mut rig, "2 of 2");
    until_the_change(&mut rig, &a);
    assert!(says(&rig, "let shelf = after;"));
    press(&mut rig.rt, Key::Left);
    until_says(&mut rig, "1 of 2");
    // The page of the tool itself reads the session's tools.
    press(&mut rig.rt, Key::Text("3".into()));
    let opened = call_page(&rig).unwrap();
    assert_eq!(opened.chosen_tab(), Some(Tab::Tool));
}

/// The page belongs to the session's visit: it is no step of the page's
/// history, and Back closes it and shows the session.
#[test]
fn back_closes_a_call_and_leaves_the_session_shown() {
    let Chat { mut rig, chat, .. } = showing(Runner::OpenCode);
    let steps = rig.rt.state.place().dialogs.len();
    press_call(&mut rig, &chat, 0);
    rig.frames(3);
    let s = &rig.rt.state;
    assert_eq!(s.place().dialogs.len(), steps, "a step of the page's");
    assert!(
        s.shown_chats(FIRST)
            .iter()
            .all(|(_, key)| *key != chat.pair()),
        "an ordinary chat read for it"
    );
    // A page opened over the call leads back to it, by Back and by Escape.
    for back in [true, false] {
        rig.rt.update(|s, tx| {
            let id = "art_plan".into();
            crate::panes::document::open(s, Document::Artifact { id }, Some(tx));
        });
        rig.frames(3);
        assert!(call_page(&rig).is_none(), "the page is on top");
        if back {
            rig.rt.update(|s, tx| s.go(false, tx));
        } else {
            press(&mut rig.rt, Key::Escape);
        }
        rig.frames(3);
        assert!(call_page(&rig).is_some(), "back to the call, {back}");
    }
    rig.rt.update(|s, tx| s.go(false, tx));
    rig.frames(3);
    assert!(call_page(&rig).is_none());
    assert_eq!(shown(&rig), Some(chat));
}

/// Two computers hold sessions with the same harness and session id. Each
/// one's call is read over its own computer's link and shows its own output,
/// also when the other's was just read, and an ordinary chat of that pair
/// holds neither.
#[test]
fn two_computers_sessions_with_one_id_never_share_a_calls_answers() {
    const THERE: &str = "1: Sweep the workshop floor";
    let mut rig = connected((1280., 800.));
    let a = rig.pair("fa", A);
    let b = rig.pair("fb", B);
    a.script.set_rows(vec![row(A, "Studio", "qs_a")]);
    b.script.set_rows(vec![row(B, "Desk", "qs_b")]);
    rig.until("both rows listed", |rig| {
        rig.rows(1, A) == ["qs_a"] && rig.rows(1, B) == ["qs_b"]
    });
    rig.ready_paired(A, &a);
    rig.ready_paired(B, &b);
    serve(&a, Runner::ModelRunner, OUTPUT);
    serve(&b, Runner::ModelRunner, THERE);
    let mut pairs = Vec::new();
    for (owner, id, said, unsaid) in [(A, "qs_a", OUTPUT, THERE), (B, "qs_b", THERE, OUTPUT)] {
        click_row(&mut rig.rt, owner, id);
        let chat = shown(&rig).expect("the chat");
        until_drawn(&mut rig, Runner::ModelRunner.reply());
        a.take_captured();
        b.take_captured();
        press_call(&mut rig, &chat, 0);
        press(&mut rig.rt, Key::Text("2".into()));
        until_says(&mut rig, said);
        assert!(!says(&rig, unsaid), "{id} showed the other computer's call");
        let (own, other) = if owner == A { (&a, &b) } else { (&b, &a) };
        let whole = |recorder: &Recorder| {
            reads(recorder)
                .iter()
                .filter(|(_, params)| params.get("messageOrdinal").is_some())
                .count()
        };
        assert_eq!((whole(own), whole(other)), (1, 0), "{id}");
        press(&mut rig.rt, Key::Escape);
        pairs.push(chat);
    }
    assert_eq!(pairs[0].pair(), pairs[1].pair());
    assert_ne!(pairs[0], pairs[1]);
}

/// Once another row claims the session's id, nothing read before counts: the
/// answer still on its way is dropped, and the page asks nothing more. When
/// the claim goes, the page reads the call afresh.
#[test]
fn a_call_read_under_a_lost_proof_is_dropped_and_read_again_once_proved() {
    let Chat { mut rig, a, chat } = showing(Runner::ModelRunner);
    let named = identity(&rig.rt);
    let held = a.hold_next("session.transcript_page");
    press_call(&mut rig, &chat, 0);
    press(&mut rig.rt, Key::Text("2".into()));
    rig.frames(3);
    also_listed(
        &mut rig,
        &a,
        1,
        proof::rival("qs_rival", Some("thalamus-harness")),
    );
    a.take_captured();
    // The request may have been given up already, and then no answer is taken.
    let _ = held.send(());
    rig.settle();
    assert!(!says(&rig, OUTPUT), "a late answer landed");
    assert!(
        reads(&a)
            .iter()
            .all(|(_, params)| params.get("messageOrdinal").is_none()),
        "asked while the session wasn't proved"
    );
    serve(&a, Runner::ModelRunner, OUTPUT);
    a.script.set_rows(vec![row_of(
        Runner::ModelRunner.receipt(),
        A,
        "Studio",
        "qs_a",
    )]);
    a.notice(&json!({"version": 2, "changed": ["qs_a"], "deleted": ["qs_rival"]}));
    rig.until("the row proved again", |rig| identity(&rig.rt) == named);
    assert!(call_page(&rig).is_some(), "the page closed");
    until_says(&mut rig, OUTPUT);
}

/// A session deleted while one of its calls is open: the page lets go of
/// what it read and says that the chat can't be shown, as for a chat whose
/// reader refused it.
#[test]
fn a_deleted_sessions_open_call_lets_go_of_what_it_read() {
    use alfonso_core::wire::transcript::NotReadable;
    let Chat { mut rig, a, chat } = showing(Runner::ModelRunner);
    press_call(&mut rig, &chat, 0);
    press(&mut rig.rt, Key::Text("2".into()));
    until_says(&mut rig, OUTPUT);
    a.script.set_rows(vec![]);
    a.notice(&json!({"version": 1, "deleted": ["qs_a"]}));
    rig.until("the page closed or emptied", |rig| {
        call_page(rig).is_none_or(|opened| !opened.holds_read_content())
    });
    rig.frames(3);
    assert!(!says(&rig, OUTPUT));
    assert!(
        call_page(&rig).is_none() || says(&rig, &NotReadable::words(sentences::Language::English))
    );
}

/// A call opened by its key alone, as history opens one, is looked for in the
/// list of the session's own computer.
#[test]
fn a_call_of_a_quick_session_is_read_on_its_own_computer() {
    let mut rig = connected((1280., 800.));
    let a = rig.pair("fa", A);
    let b = rig.pair("fb", B);
    a.script.set_rows(vec![row(A, "Studio", "qs_a")]);
    b.script.set_rows(vec![row(B, "Desk", "qs_b")]);
    rig.until("both rows listed", |rig| {
        rig.rows(1, A) == ["qs_a"] && rig.rows(1, B) == ["qs_b"]
    });
    rig.ready_paired(A, &a);
    rig.ready_paired(B, &b);
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    click_row(&mut rig.rt, A, "qs_a");
    let studio = shown(&rig).expect("Studio's chat");
    rig.settle();
    let opened = reads(&a);
    let mut its = opened
        .iter()
        .filter(|(method, _)| method == "session.chat_watch");
    let (_, watched) = its.next().expect("the list is watched on Studio");
    assert_eq!(watched["session"], "quick-session-chat");
    b.take_captured();

    let page = json!({"messages": [{"messageId": "m1", "ordinal": 4, "role": "assistant",
        "parts": [{"type": "tool", "tool": "read", "callId": "c", "callKey": "run:3",
            "input": {"path": "north.csv"}, "startedAtMs": 1, "finishedAtMs": 2}]}]});
    let chat = studio.listed();
    rig.rt.update(|s, tx| {
        let call = CallRef::Key {
            key: "run:3".into(),
            message: Some("m1".into()),
        };
        assert!(crate::dialog::call::reopen(s, &chat, &call, tx));
    });
    settle(&mut rig.rt, 4);
    rig.settle();
    let asked_studio = |method: &str| {
        let calls = reads(&a);
        let mut its = calls.iter().filter(|(asked, _)| asked == method);
        let (_, session) = its
            .next()
            .unwrap_or_else(|| panic!("no {method}: {calls:?}"));
        assert_eq!(session["session"], "quick-session-chat");
    };
    rig.rt
        .update(|s, _| s.data.hold_chat_list(&chat, &Sample::of_page(&page)));
    settle(&mut rig.rt, 4);
    rig.settle();
    let Some(Dialog::Call(opened)) = &*rig.rt.state.windows.first().dialog else {
        panic!("the call is open")
    };
    assert!(opened.entry().is_some());
    asked_studio("session.transcript_page");
    let of_a_chat = |(method, _): &(String, Value)| method.starts_with("session.chat");
    assert!(
        !reads(&b).iter().any(of_a_chat),
        "read on the other computer"
    );
}

/// The digest of the picture the person's message carries in the next test.
const PICTURE: &str = "1111111111111111111111111111111111111111111111111111111111111111";

/// Has the recorded question carry a picture, and the answer send one stored
/// on the session's computer and link to a file stored there.
fn with_pictures(page: &mut Value) {
    let messages = page["result"]["messages"].as_array_mut().unwrap();
    // The recording's first message was sent by a module, which draws as a
    // delivery. This one is the person's.
    messages[0].as_object_mut().unwrap().remove("sentBy");
    let parts = messages[0]["parts"].as_array_mut().unwrap();
    parts.push(
        json!({"type": "file", "partIndex": parts.len(), "partKey": "picture",
        "filename": "shelf.png", "mime": "image/png", "byteCount": 64, "sha256": PICTURE,
        "width": 640, "height": 480}),
    );
    let parts = messages[1]["parts"].as_array_mut().unwrap();
    parts.push(
        json!({"type": "message", "partIndex": parts.len(), "partKey": "said",
        "callId": "call-say", "callKey": "key-say", "level": "chat", "text": "The shelf.",
        "media": [
            {"kind": "image", "artifact": "art_shelf", "mime": "image/png", "width": 640,
                "height": 480, "byteCount": 64},
            {"kind": "file", "artifact": "art_plan", "name": "plan.md",
                "mime": "text/markdown", "byteCount": 64}]}),
    );
}

/// What a session's messages carry is read where the session runs: the
/// person's picture as its chat's, and what the answer sent from that
/// computer's store, which no list of the app names.
#[test]
fn a_sessions_pictures_and_files_are_read_from_its_own_computer() {
    let mut rig = connected((1280., 800.));
    let a = rig.pair("fa", A);
    let b = rig.pair("fb", B);
    a.script.set_rows(vec![row(A, "Studio", "qs_a")]);
    rig.until("the row listed", |rig| rig.rows(1, A) == ["qs_a"]);
    rig.ready_paired(A, &a);
    queue_chat_with(&a, Runner::ModelRunner, Archive::ChatV2, with_pictures);
    click_row(&mut rig.rt, A, "qs_a");
    let chat = shown(&rig).expect("the row's chat shows");
    let (here, there) = (RefCell::default(), RefCell::default());
    let asked = |recorder: &Recorder, all: &RefCell<Vec<String>>, words: &str| {
        let mut all = all.borrow_mut();
        let got = recorder.take_captured().into_iter();
        all.extend(got.map(|got| String::from_utf8_lossy(&got.body).into_owned()));
        all.iter().any(|body| body.contains(words))
    };
    for picture in [PICTURE, "art_shelf"] {
        rig.until("the picture asked for", |_| asked(&a, &here, picture));
    }
    let whose = |body: &String| body.contains(PICTURE) && body.contains(chat.session());
    assert!(here.borrow().iter().any(whose), "asked of no chat");
    let file = rig
        .rt
        .elements()
        .into_iter()
        .find(|e| e.label.as_deref() == Some("Open file: plan.md"))
        .and_then(|e| e.key)
        .expect("the sent file");
    click_key(&mut rig.rt, &file);
    rig.until("the file asked for", |_| asked(&a, &here, "art_plan"));
    for read in [PICTURE, "art_shelf", "art_plan"] {
        assert!(!asked(&b, &there, read), "{read} asked of another");
    }
}

/// A quick session's call page as its window draws it, with its input and
/// output and with the tool's own page, for looking at.
#[test]
#[ignore = "writes pictures, on a computer with a graphics device"]
fn capture_quick_call() {
    let size: (u32, u32) = (1440, 900);
    let out = std::path::PathBuf::from(
        std::env::var_os("SESSIONS_CAPTURE").expect("set SESSIONS_CAPTURE"),
    );
    std::fs::create_dir_all(&out).unwrap();
    // One drawing surface for all: the window sends each letter's shape to a
    // surface only the first time it draws the letter.
    let mut pictures = crate::screen_tests::gpu::Pictures::sized(size.0, size.1);
    let mut draw = |rig: &mut Rig, name: &str| {
        rig.rt.pointer_leave();
        settle(&mut rig.rt, 6);
        let pixels = pictures.capture(&mut rig.rt);
        let file = out.join(format!("{name}.png"));
        rune::render::write_png(&file, size.0, size.1, &pixels).unwrap();
    };
    let mut rig = connected((size.0 as f32, size.1 as f32));
    let a = rig.pair("fa", A);
    let mut listed = row(A, "Studio", "qs_a");
    listed["title"] = json!("Plan the bakery's morning");
    a.script.set_rows(vec![listed]);
    rig.until("the row listed", |rig| rig.rows(1, A) == ["qs_a"]);
    rig.ready_paired(A, &a);
    serve(&a, Runner::ModelRunner, OUTPUT);
    click_row(&mut rig.rt, A, "qs_a");
    until_drawn(&mut rig, Runner::ModelRunner.reply());
    let chat = shown(&rig).unwrap();
    press_call(&mut rig, &chat, 0);
    until_says(&mut rig, OUTPUT);
    draw(&mut rig, "quick-call-view");
    press(&mut rig.rt, Key::Text("2".into()));
    until_says(&mut rig, OUTPUT);
    draw(&mut rig, "quick-call-raw");
    press(&mut rig.rt, Key::Right);
    until_the_change(&mut rig, &a);
    draw(&mut rig, "quick-call-tool-page");
}
