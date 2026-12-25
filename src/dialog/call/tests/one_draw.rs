//! A chat holds a shortened copy of each call, and the call dialog reads the
//! whole call when it opens one. A call whose tool has a view of its own is
//! drawn once, from the whole call. A first open shows its transcript title,
//! but not provisional fields or outcome. A step keeps the previous view
//! until the destination can be drawn. A
//! call whose provider writes a page for it is drawn once too: its plain
//! fields wait until the page's reads say there is no page to draw.

use std::cell::RefCell;

use super::*;
use crate::dialog::call::scenes::aft::sample;

const FIRST: &str = "first-call";
const SECOND: &str = "second-call";

/// A window on the chat of the sample's first Alfonso, holding `messages`
/// as its transcript, with every read the dialog starts kept for the test to
/// answer.
fn open_chat(messages: impl FnOnce(&mut App) -> Vec<Message>) -> Runtime<App> {
    let mut rt = window_of((1180., 800.));
    rt.update(|s, _| {
        let agent = crate::rail::order(&s.model, None)[0];
        let (id, name) = (agent.id.clone(), agent.name.clone());
        let messages = messages(s);
        s.show_alone(id.clone());
        let home: alfonso_core::wire::residence::Residence = serde_json::from_value(json!({"agentId":id,"activity":"idle","pendingAskCount":0,"residence":{"harness":"opencode2","session":"call-dialog-test","state":"active"}})).unwrap();
        s.data.residences.rows.insert(home.agent_id.clone(), home);
        let chat = Chat::from_messages(&messages, &name, Level::Everything, s.zone());
        s.chats.insert(id.clone(), chat);
        let mut transcript = Transcript::default();
        transcript.messages = messages;
        transcript.readable = Readable::Ready;
        let key = s.data.chat_of(&id).unwrap();
        s.data.transcripts.hold_for_test(key, transcript);
        s.data.call_dialog_calls = Some(Vec::new());
    });
    settle(&mut rt, 4);
    rt
}

fn message(id: &str, ordinal: u64, part: Value) -> Message {
    serde_json::from_value(
        json!({"messageId":id,"ordinal":ordinal,"role":"assistant","parts":[part]}),
    )
    .unwrap()
}

/// A shell call the chat holds whole, in a message of its own before the
/// call under test, so stepping to it and back leaves that call's message.
/// A sent message has no row of its own in the chat, so the dialog reaches
/// it by stepping from this call.
fn neighbour() -> Message {
    message(FIRST, 1, neighbour_part())
}

fn neighbour_part() -> Value {
    json!({"type":"tool","tool":"bash","status":"completed","callKey":"ck_clock",
            "arguments":{"command":"date -u","description":"Show the station clock"},
            "content":"Tue Dec 5 09:00:00 UTC\n","startedAtMs":2000,"finishedAtMs":2100})
}

fn neighbour_drawn(rt: &Runtime<App>) -> bool {
    body_has(rt, "date -u")
}

fn body_has(rt: &Runtime<App>, needle: &str) -> bool {
    texts_in(rt, "call-dialog-body")
        .iter()
        .any(|text| text.contains(needle))
}

/// One key, and the frame after it.
fn key_frame(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

/// The texts drawn inside the element keyed `key`.
fn texts_in(rt: &Runtime<App>, key: &str) -> Vec<String> {
    let elements = rt.elements();
    let Some(root) = elements
        .iter()
        .position(|el| el.key.as_deref() == Some(key) && !el.exiting)
    else {
        return Vec::new();
    };
    let inside = |mut parent: Option<usize>| {
        while let Some(at) = parent {
            if at == root {
                return true;
            }
            parent = elements[at].parent;
        }
        false
    };
    elements
        .iter()
        .filter(|el| !el.exiting && inside(el.parent))
        .filter_map(|el| el.text.clone())
        .collect()
}

fn title(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("call-title") && !el.exiting)
        .and_then(|el| el.text)
}

fn whole_read_of(rt: &Runtime<App>, id: &str) -> usize {
    reads(rt)
        .iter()
        .filter(|read| matches!(read, Recorded::Exact(Request::Exact(_, _, message), _) if message == id))
        .count()
}

/// Answers the open call's read of the whole message `id` with `part`.
fn answer_whole(rt: &Runtime<App>, id: &str, ordinal: u64, part: Value) {
    let sender = reads(rt)
        .iter()
        .find_map(|read| match read {
            Recorded::Exact(Request::Exact(_, _, message), sender) if message == id => Some(sender),
            _ => None,
        })
        .expect("the open call's whole read");
    sender
        .send(Ok(ExactMessage {
            message: message(id, ordinal, part),
            unavailable: None,
        }))
        .unwrap();
}

/// A call under test: the copy the chat holds, the whole call the read
/// returns, words only the call's own view draws, and words only a view
/// built from the shorter copy draws.
struct Case {
    held: Value,
    whole: Value,
    own: String,
    never: Vec<String>,
}

/// How the dialog comes to the call under test.
#[derive(Clone, Copy, PartialEq)]
enum Reach {
    /// The call's own row in the chat opens it.
    Row,
    /// The dialog opens on the call before it and steps to it.
    Step,
}

/// Comes to the call, answers its whole read one frame later, and checks
/// every frame on the way that the dialog draws nothing in place of the
/// call's own view. Then steps to the call before and back: the view is
/// held, so it is drawn on the first frame, with no second read. Returns the
/// head's title.
fn drawn_once(reach: Reach, case: impl FnOnce(&mut App) -> Case) -> String {
    let held = RefCell::new(None);
    let mut rt = open_chat(|s| {
        let case = case(s);
        let messages = vec![neighbour(), message(SECOND, 2, case.held.clone())];
        *held.borrow_mut() = Some(case);
        messages
    });
    let case = held.into_inner().unwrap();
    let check = |rt: &Runtime<App>| {
        let body = texts_in(rt, "call-dialog-body");
        for word in case.never.iter().map(String::as_str) {
            assert!(
                !body.iter().any(|text| text.contains(word)),
                "the dialog drew {word:?} in place of the call's own view: {body:?}"
            );
        }
    };
    let own = |rt: &Runtime<App>| {
        texts_in(rt, "call-dialog-body")
            .iter()
            .any(|text| text.contains(&case.own))
    };
    let row = match reach {
        Reach::Row => SECOND,
        Reach::Step => FIRST,
    };
    let row = format!("row-{row}:0");
    reached(&mut rt, |rt| rect_of(rt, &row).is_some());
    let rect = rect_of(&rt, &row).unwrap();
    click(&mut rt, rect);
    if reach == Reach::Step {
        reached(&mut rt, |rt| whole_read_of(rt, FIRST) == 1);
        answer_whole(&rt, FIRST, 1, neighbour_part());
        reached(&mut rt, neighbour_drawn);
        reached(&mut rt, |rt| whole_read_of(rt, SECOND) == 1);
        let previous = title(&rt);
        key_frame(&mut rt, Key::Right);
        assert!(
            neighbour_drawn(&rt),
            "the old call disappeared before the new call was ready"
        );
        assert_eq!(title(&rt), previous);
        assert!(
            has_text(&rt, "2 of 2"),
            "the counter didn't move on the press"
        );
        assert!(
            rect_of(&rt, "call-progress").is_none(),
            "a newly pressed step flickered"
        );
    } else {
        assert!(
            title(&rt).is_some_and(|title| !title.is_empty()),
            "the open call's transcript title is missing"
        );
    }
    check(&rt);
    settle(&mut rt, 1);
    check(&rt);
    assert_eq!(
        opened(&rt).pending_step.as_ref().map_or_else(
            || opened(&rt).id.message.as_str(),
            |step| step.id.message.as_str()
        ),
        SECOND,
        "the call under test is open"
    );
    assert!(
        !own(&rt),
        "the view was drawn before its whole call was read"
    );
    reached(&mut rt, |rt| whole_read_of(rt, SECOND) == 1);
    answer_whole(&rt, SECOND, 2, case.whole.clone());
    let end = Instant::now() + Duration::from_secs(2);
    while !own(&rt) {
        assert!(Instant::now() < end, "the call's own view was never drawn");
        settle(&mut rt, 1);
        check(&rt);
        std::thread::sleep(Duration::from_millis(3));
    }
    let final_title = title(&rt).expect("the head has a title");
    assert!(!final_title.is_empty());
    if reach == Reach::Row {
        reached(&mut rt, |rt| whole_read_of(rt, FIRST) == 1);
        answer_whole(&rt, FIRST, 1, neighbour_part());
        reached(&mut rt, |rt| {
            opened(rt)
                .ahead
                .iter()
                .any(|(id, reads)| id.message == FIRST && reads.is_none())
        });
    }
    press(&mut rt, Key::Left);
    reached(&mut rt, neighbour_drawn);
    let before = reads(&rt).len();
    key_frame(&mut rt, Key::Right);
    check(&rt);
    assert!(own(&rt), "stepping back did not draw the view at once");
    assert_eq!(title(&rt).as_ref(), Some(&final_title));
    assert_eq!(
        reads(&rt).len(),
        before,
        "a cached step started a wire read"
    );
    assert_eq!(
        whole_read_of(&rt, SECOND),
        1,
        "stepping back read the call's message again"
    );
    final_title
}

/// A message to another Alfonso, named by its id. The chat holds the message
/// shortened, so only the whole read lets the message view be built, and its
/// title says the name the window knows for the id.
#[test]
fn a_message_to_another_alfonso_is_drawn_once_and_named() {
    const MESSAGE: &str = "The first set of station readings is ready. The time column now uses the clock the station reports, and empty periods no longer show a zero. The example with a station that reports on a fifteen-minute boundary is a useful one to check.";
    let title = drawn_once(Reach::Step, |s| {
        let to = crate::rail::order(&s.model, None)[1].id.clone();
        // The sample's Alfonsos are named by their ids. This one is named
        // apart from its id, as a live Alfonso is.
        s.model
            .agents
            .iter_mut()
            .find(|agent| agent.id == to)
            .unwrap()
            .name = "Stella".into();
        let input = |message: &str| json!({"agent":to,"reply_to_pmid":"pm_1234567890abcdef","message":message});
        let part = |extra: Value| {
            let mut part = json!({"type":"tool","tool":"peer_send","status":"completed","callKey":"ck_send",
                "content":"queued pmid=pm_abcdef1234567890","startedAtMs":3000,"finishedAtMs":3100});
            part.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            part
        };
        Case {
            held: part(json!({"input":input(&format!("{}…", &MESSAGE[..120])),
                "inputTruncatedFields":["/message"]})),
            whole: part(json!({"arguments":input(MESSAGE)})),
            own: MESSAGE[..40].into(),
            never: ["peer_send", "reply_to_pmid", "MESSAGE", to.as_str()]
                .map(String::from)
                .into(),
        }
    });
    assert_eq!(title, "To Stella");
}
/// A file read whose lines the chat left out. Only the whole read lets the
/// read's own card be built, with the head's line count in place of "Done".
#[test]
fn a_file_read_is_drawn_once() {
    drawn_once(Reach::Row, |_| {
        let read = sample("aft-read").unwrap();
        let answer = read.answer.unwrap();
        let part = json!({"type":"tool","tool":read.tool,"status":read.status,"callKey":"ck_read",
            "input":read.input,"outputBytes":answer.len(),"startedAtMs":3000,"finishedAtMs":3100});
        let mut whole = part.clone();
        whole["content"] = json!(answer);
        Case {
            held: part,
            whole,
            own: "Lines 136 to 262".into(),
            never: ["startLine", "endLine"].map(String::from).into(),
        }
    });
}

fn answer_context(rt: &Runtime<App>) {
    let reply = reads(rt)
        .iter()
        .find_map(|read| match read {
            Recorded::Context(_, reply) => Some(reply),
            _ => None,
        })
        .unwrap();
    reply
        .send(Ok(std::sync::Arc::new(alfonso_core::context_parts::Part {
            row: alfonso_core::context_parts::Row::ToolDefinitions,
            count: Some(0),
            tokens: None,
            at_ms: None,
            pending: false,
            notes: Vec::new(),
            body: alfonso_core::context_parts::Body::Entries(Vec::new()),
        })))
        .unwrap();
}

fn complete_read(rt: &mut Runtime<App>, id: &str, ordinal: u64, part: Value) {
    reached(rt, |rt| whole_read_of(rt, id) == 1);
    answer_whole(rt, id, ordinal, part);
}

#[test]
fn stepping_to_a_prefetched_call_and_reopening_it_send_no_reads() {
    let other = json!({"type":"tool","tool":"bash","status":"completed","callKey":"ck_second_clock",
        "arguments":{"command":"date -R","description":"Show the station date"},
        "content":"Wed Dec 6 09:00:00 UTC\n"});
    let mut shortened = other.clone();
    shortened.as_object_mut().unwrap().remove("content");
    let mut rt = open_chat(|_| vec![neighbour(), message(SECOND, 2, shortened)]);
    hit(&mut rt, "row-first-call:0");
    answer_context(&rt);
    complete_read(&mut rt, FIRST, 1, neighbour_part());
    complete_read(&mut rt, SECOND, 2, other);
    reached(&mut rt, |rt| {
        opened(rt)
            .ahead
            .iter()
            .any(|(id, reads)| id.message == SECOND && reads.is_none())
    });
    let before = reads(&rt).len();
    key_frame(&mut rt, Key::Right);
    assert!(
        body_has(&rt, "date -R"),
        "prefetched call did not draw on the step frame"
    );
    assert_eq!(reads(&rt).len(), before);
    press(&mut rt, Key::Escape);
    let row = rect_of(&rt, "row-second-call:0").unwrap();
    click(&mut rt, row);
    assert!(
        body_has(&rt, "date -R"),
        "a reopened call did not draw on the first frame"
    );
    settle(&mut rt, 4);
    assert_eq!(
        reads(&rt).len(),
        before,
        "a reopened call started a wire read"
    );
}

#[test]
fn a_reopened_running_call_keeps_its_view_until_the_refresh_lands() {
    let part = |status, output| {
        json!({"type":"tool","tool":"plain_tool","status":status,"callKey":"ck_running",
        "arguments":{"value":"original input"}, "content":output})
    };
    let running = || part("running", "working snapshot");
    let mut rt = open_chat(|_| vec![message(FIRST, 1, running())]);
    hit(&mut rt, "row-first-call:0");
    answer_context(&rt);
    complete_read(&mut rt, FIRST, 1, running());
    reached(&mut rt, |rt| {
        matches!(opened(rt).reads.exact, Some(ExactRead::Answer(Ok(_))))
    });
    assert!(body_has(&rt, "working snapshot"));
    press(&mut rt, Key::Escape);
    hit(&mut rt, "row-first-call:0");
    reached(&mut rt, |rt| whole_read_of(rt, FIRST) == 2);
    assert!(body_has(&rt, "working snapshot"));
    let reply = reads(&rt)
        .iter()
        .rev()
        .find_map(|read| match read {
            Recorded::Exact(_, reply) => Some(reply),
            _ => None,
        })
        .unwrap();
    reply
        .send(Ok(ExactMessage {
            message: message(FIRST, 1, part("completed", "finished answer")),
            unavailable: None,
        }))
        .unwrap();
    reached(&mut rt, |rt| body_has(rt, "finished answer"));
    assert!(!body_has(&rt, "working snapshot"));
}

/// Whether the edit's page, its file change, is drawn.
fn page_drawn(rt: &Runtime<App>) -> bool {
    rt.elements().iter().any(|el| {
        !el.exiting
            && el
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with("call-changes-"))
    })
}

/// Draws one frame at a time until `done`, checking each with `check`.
fn frames_until(
    rt: &mut Runtime<App>,
    check: &dyn Fn(&Runtime<App>),
    done: impl Fn(&Runtime<App>) -> bool,
) {
    let end = Instant::now() + Duration::from_secs(2);
    loop {
        check(rt);
        if done(rt) {
            return;
        }
        assert!(
            Instant::now() < end,
            "the window did not reach the expected state"
        );
        settle(rt, 1);
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// The sender of the open call's first recorded page read that `pick`
/// accepts.
fn page_read(
    rt: &Runtime<App>,
    pick: impl Fn(&Read) -> bool,
) -> Option<&std::sync::mpsc::Sender<Result<Vec<u8>, String>>> {
    reads(rt).iter().find_map(|one| match one {
        Recorded::Page(Request::Page(read), sender) if pick(read) => Some(sender),
        _ => None,
    })
}

/// The edit's plain fields, as the plain View draws them.
const PLAIN: &str = "path: src/main.rs";

/// An edit whose provider writes a page for it. The page is read in two
/// steps (the pin's view, then the page's template, record and detail), and
/// until both have answered the dialog draws its frame only: never the
/// edit's plain fields, which the page would then replace.
#[test]
fn a_call_with_a_provider_page_draws_the_page_once() {
    let mut rt = super::window((1180., 800.));
    let check = |rt: &Runtime<App>| {
        let body = texts_in(rt, "call-dialog-body");
        assert!(
            !body
                .iter()
                .any(|text| text.contains(PLAIN) || text.contains("Reading the view")),
            "the dialog drew something in place of the call's page: {body:?}"
        );
        if !page_drawn(rt) {
            assert!(
                body.is_empty(),
                "the body was drawn before the page: {body:?}"
            );
            assert!(
                title(rt).is_some_and(|title| !title.is_empty()),
                "the transcript title was hidden before the page was drawn"
            );
        }
    };
    let row = rect_of(&rt, super::SECOND).unwrap();
    click(&mut rt, row);
    check(&rt);
    settle(&mut rt, 1);
    check(&rt);
    assert_eq!(opened(&rt).id.part, 1, "the edit is open");

    let mut document: Value = serde_json::from_str::<Value>(include_str!(
        "../../../../fixtures/phone-reader-tool-display-v12/04-template.json"
    ))
    .unwrap()["result"]["template"]
        .clone();
    document["profile"] = json!("tool_page");
    document["source"] = json!("<Diff hunks={view.detail.hunks} />");
    let digest = template_digest(&document);
    page_read(&rt, |read| matches!(read, Read::Views(pins, _) if pins == &[EDIT_PIN]))
        .expect("the edit's view pin")
        .send(Ok(serde_json::to_vec(&json!({"result":{"views":{EDIT_PIN: {"provider":"aft","recordSchema":{},"reads":[],"templateRevision":1,"page":digest}}}})).unwrap()))
        .unwrap();
    frames_until(&mut rt, &check, |rt| {
        page_read(rt, |read| matches!(read, Read::Detail(..))).is_some()
    });
    let answers = [
        (
            page_read(&rt, |read| matches!(read, Read::Template(template) if template == &digest)),
            serde_json::to_vec(&json!({"result":{"template":document}})).unwrap(),
        ),
        (
            page_read(&rt, |read| matches!(read, Read::Records(_, calls) if calls == &["ck_edit"])),
            include_bytes!("../../../../fixtures/phone-reader-tool-display-v12/05-records.json")
                .to_vec(),
        ),
        (
            page_read(&rt, |read| matches!(read, Read::Detail(_, id) if id == "ck_edit")),
            serde_json::to_vec(&json!({"result":{"detail":{"hunks":[{"oldStart":12,"newStart":12,"lines":[{"kind":"delete","text":"let n = before;"},{"kind":"add","text":"let n = after;"}]}]}}})).unwrap(),
        ),
    ];
    for (sender, bytes) in answers {
        sender.expect("the page's reads").send(Ok(bytes)).unwrap();
    }
    frames_until(&mut rt, &check, page_drawn);
}

/// An edit whose page can't be read: once the read has failed, the plain
/// View is the call's view, and it is the first view drawn.
#[test]
fn a_call_whose_page_read_fails_draws_its_plain_view_once() {
    let mut rt = super::window((1180., 800.));
    let check = |rt: &Runtime<App>| {
        let body = texts_in(rt, "call-dialog-body");
        if !body.iter().any(|text| text.contains(PLAIN)) {
            assert!(
                body.is_empty(),
                "the body was drawn before its view: {body:?}"
            );
        }
    };
    let row = rect_of(&rt, super::SECOND).unwrap();
    click(&mut rt, row);
    check(&rt);
    settle(&mut rt, 1);
    check(&rt);
    assert!(
        texts_in(&rt, "call-dialog-body").is_empty(),
        "the plain View was drawn while the page was being read"
    );
    page_read(
        &rt,
        |read| matches!(read, Read::Views(pins, _) if pins == &[EDIT_PIN]),
    )
    .expect("the edit's view pin")
    .send(Err("The view could not be read.".into()))
    .unwrap();
    land_whole(&mut rt, Ok(whole("the whole result")));
    frames_until(&mut rt, &check, |rt| {
        texts_in(rt, "call-dialog-body")
            .iter()
            .any(|text| text.contains(PLAIN))
    });
}
