//! Files in a quick session's message box: attaching one writes nothing;
//! the Send press that sends the message uploads each file into the prompt
//! in its steps, then sends the message naming them, all under that one
//! press. A file the model doesn't take, or a change of the computer's link
//! between steps, stops the press with nothing more written.

use std::path::PathBuf;

use serde_json::json;

use super::sends::next_id;
use super::*;
use crate::source::quick_sessions::chats::send::{SEND, press_send};
use crate::source::quick_sessions::chats::{self, Outcome};

/// A file named `name` holding `bytes`, in a folder of the test's own.
fn file(name: &str, bytes: &[u8]) -> PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "quick-chat-files-{}-{}",
        std::process::id(),
        alfonso_core::wire::outbox::new_id()
    ));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// A small picture, as a PNG.
fn picture() -> Vec<u8> {
    let image = image::RgbImage::from_fn(4, 4, |x, y| image::Rgb([x as u8 * 60, y as u8 * 60, 90]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// Stand-in bytes of `size` for the picture a runner's recordings upload,
/// whose bytes they don't keep, only its size: the upload's steps answer by
/// that size alone.
fn recorded_picture(size: usize) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.resize(size, 0);
    bytes
}

/// Puts in place of the files in window 1's box over `chat` the picture
/// `runner`'s recordings upload, as an edit of the files leaves it, and
/// gives it. The recorded picture's bytes are not kept, only its size, which
/// the chunk's recorded answer says the computer now holds, so the box holds
/// bytes of that very size in its place.
pub(in super::super) fn put_recorded_picture(
    rig: &mut Rig,
    chat: &QuickChatKey,
    runner: Runner,
) -> alfonso_core::attachments::Staged {
    let file = alfonso_core::attachments::Staged {
        name: "picture.png".into(),
        mime: "image/png".into(),
        bytes: recorded_picture(runner.picture_size()).into(),
    };
    let (exact, edited) = (file.clone(), chat.clone());
    rig.rt.update(move |s, _| {
        let chats = &mut s.data.quick_sessions.chats;
        chats.draft_mut(1, &edited).files.staged = vec![exact];
        chats.edited(1, &edited);
    });
    file
}

/// Drops the file at `path` on the chat's box, and waits until it is ready.
fn drop_on_box(rt: &mut Runtime<App>, path: PathBuf) {
    let_go_on_box(rt, path);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while waits(rt) {
        assert!(std::time::Instant::now() < end, "the file is never ready");
        std::thread::sleep(std::time::Duration::from_millis(5));
        settle(rt, 1);
    }
}

/// Drops the file at `path` on the chat's box.
fn let_go_on_box(rt: &mut Runtime<App>, path: PathBuf) {
    let rect = crate::screen_tests::rect_of(rt, &prompt(rt)).expect("the box drawn");
    rt.drop_files(vec![path], Some((rect[0] + 40., rect[1] + 30.)));
    settle(rt, 3);
}

/// Whether the box waits for a file that isn't ready.
fn waits(rt: &Runtime<App>) -> bool {
    let visit = crate::source::quick_sessions::area::visit(&rt.state, FIRST).expect("a session");
    let chats = &rt.state.data.quick_sessions.chats;
    chats
        .draft(1, &visit.shown.chat)
        .is_some_and(chats::QuickDraft::waits_for_file)
}

use crate::screen_tests::is_named;

/// What window 1's box over `chat` holds of its files.
fn box_files(rig: &Rig, chat: &QuickChatKey) -> Vec<alfonso_core::attachments::Staged> {
    rig.host()
        .chats
        .draft(1, chat)
        .map(|draft| draft.files.staged.clone())
        .unwrap_or_default()
}

#[test]
fn chat_removal_undo_restores_a_quick_sessions_picture() {
    let Chat { mut rig, chat, .. } = opened(RUNNERS[0], Archive::ChatV2);
    drop_on_box(&mut rig.rt, file("picture.png", &picture()));
    let expected = box_files(&rig, &chat);
    assert_eq!(expected.len(), 1);
    click_key(&mut rig.rt, "unstage-0");
    assert!(box_files(&rig, &chat).is_empty());
    crate::screen_tests::chat_files::undo_key(&mut rig.rt, false);
    assert_eq!(box_files(&rig, &chat), expected);
    crate::screen_tests::chat_files::undo_key(&mut rig.rt, true);
    assert!(box_files(&rig, &chat).is_empty());
}

#[test]
fn a_picture_goes_up_in_its_steps_then_with_its_message_under_one_press() {
    for runner in RUNNERS {
        let Chat {
            mut rig, a, chat, ..
        } = opened(runner, Archive::ChatV2);
        a.take_captured();
        drop_on_box(&mut rig.rt, file("picture.png", &picture()));
        let staged = box_files(&rig, &chat);
        assert_eq!(staged.len(), 1, "{runner:?}: the picture attached");
        assert!(writes(&a).is_empty(), "attaching a file wrote");
        assert_eq!(
            (staged[0].name.as_str(), staged[0].mime.as_str()),
            ("picture.png", "image/png")
        );
        let file = put_recorded_picture(&mut rig, &chat, runner);

        next_id(&mut rig, "quick-picture");
        let script = &a.script;
        let begin = script.queue_reply(Archive::ChatV2, &runner.sample("06-upload-begin"));
        let chunk = script.queue_reply(Archive::ChatV2, &runner.sample("07-upload-chunk"));
        let finish = script.queue_reply(Archive::ChatV2, &runner.sample("08-upload-finish"));
        let send = script.queue_reply(Archive::ChatV2, &runner.sample("09-send-picture"));
        type_words(&mut rig.rt, &chat, "What's on this picture?");
        settle_gate(&mut rig.rt);
        crate::gate::take_authorized();
        click_key(&mut rig.rt, SEND);
        until_accepted(&mut rig, &chat, "the picture's message accepted");
        assert!(
            box_files(&rig, &chat).is_empty(),
            "the picture stayed in the box"
        );
        let sent = writes(&a);
        let methods: Vec<&str> = sent.iter().map(|(method, _, _)| method.as_str()).collect();
        assert_eq!(
            methods,
            [
                "upload.begin",
                "upload.chunk",
                "upload.finish",
                "session.enqueue_user_message"
            ],
            "{runner:?}"
        );
        // The recorded picture's own size and digest stand where this one's go.
        let mut begin = for_chat(begin, &chat);
        begin["params"]["size"] = json!(file.bytes.len());
        begin["params"]["sha256"] = json!(alfonso_core::wire::upload::sha256(&file.bytes));
        assert_eq!(json!({"method": sent[0].0, "params": sent[0].1}), begin);
        assert_eq!(json!({"method": sent[1].0, "params": sent[1].1}), chunk);
        assert_eq!(sent[1].2.as_deref(), Some(&file.bytes[..]));
        assert_eq!(json!({"method": sent[2].0, "params": sent[2].1}), finish);
        assert_eq!(
            json!({"method": sent[3].0, "params": sent[3].1}),
            for_chat(send, &chat)
        );
        // Every step went under the one press's one authorization.
        assert_eq!(crate::gate::take_authorized().len(), 1, "{runner:?}");
    }
}

/// A photo has its square in the box as soon as it is dropped, however long its
/// file takes to be read, and the window goes on meanwhile. Until it is ready,
/// Send says what it waits for, and Return leaves the words where they are.
#[test]
fn a_dropped_photo_stands_in_the_box_at_once_and_the_message_waits_for_it() {
    let Chat { mut rig, a, chat } = opened(Runner::ModelRunner, Archive::ChatV2);
    a.take_captured();
    rig.rt.state.chat_files.hold_work_back();
    let_go_on_box(&mut rig.rt, file("picture.png", &picture()));
    type_words(&mut rig.rt, &chat, "What's on this picture?");
    settle_gate(&mut rig.rt);
    // First the file is read, then it is prepared.
    for step in ["read", "prepared"] {
        assert!(is_named(&rig.rt, "Remove picture.png"), "{step}");
        assert!(box_files(&rig, &chat).is_empty(), "{step}");
        assert!(!is_named(&rig.rt, "Send"), "{step}");
        assert!(is_named(&rig.rt, "Waiting for a file"), "{step}");
        click_key(&mut rig.rt, SEND);
        crate::screen_tests::physical_return(&mut rig.rt);
        rig.settle();
        assert!(writes(&a).is_empty(), "{step}: it went without the photo");
        assert_eq!(
            super::box_words(&rig, &chat).as_deref(),
            Some("What's on this picture?"),
            "{step}"
        );
        rig.rt.state.chat_files.do_held_back(0);
        settle(&mut rig.rt, 3);
    }
    assert_eq!(rig.rt.state.chat_files.held_back(), 0);
    assert_eq!(box_files(&rig, &chat).len(), 1);
    assert!(is_named(&rig.rt, "Remove picture.png"));
    assert!(!is_named(&rig.rt, "Waiting for a file"));
    assert!(is_named(&rig.rt, "Send"));
}

/// A file that was taken out before it was ready never comes, whether it was
/// still being read or already being prepared.
#[test]
fn a_photo_taken_out_before_it_is_ready_never_joins_the_message() {
    for done in [0, 1] {
        let Chat { mut rig, chat, .. } = opened(Runner::ModelRunner, Archive::ChatV2);
        rig.rt.state.chat_files.hold_work_back();
        let_go_on_box(&mut rig.rt, file("picture.png", &picture()));
        for _ in 0..done {
            rig.rt.state.chat_files.do_held_back(0);
            settle(&mut rig.rt, 3);
        }
        let square =
            crate::screen_tests::labelled(&rig.rt, "Remove picture.png").expect("its square");
        crate::screen_tests::click(&mut rig.rt, square);
        settle(&mut rig.rt, 2);
        assert!(!is_named(&rig.rt, "Remove picture.png"), "{done}");
        assert!(is_named(&rig.rt, "Send"), "{done}: Send still waits");
        while rig.rt.state.chat_files.held_back() > 0 {
            rig.rt.state.chat_files.do_held_back(0);
            settle(&mut rig.rt, 3);
        }
        assert!(box_files(&rig, &chat).is_empty(), "{done}: it came later");
        assert!(!is_named(&rig.rt, "Remove picture.png"), "{done}");
    }
}

#[test]
fn a_file_the_model_does_not_take_is_neither_uploaded_nor_sent() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::ModelRunner, Archive::ChatV2);
    a.take_captured();
    a.script
        .queue_reply(Archive::ChatV2, "model-runner-06-upload-begin");
    a.script
        .queue_reply(Archive::ChatV1, "model-runner-03-send");
    drop_on_box(&mut rig.rt, file("notes.txt", b"plain words"));
    assert_eq!(box_files(&rig, &chat).len(), 1);
    type_words(&mut rig.rt, &chat, "And the second shelf?");
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, SEND);
    settle_gate(&mut rig.rt);
    crate::screen_tests::physical_return(&mut rig.rt);
    rig.settle();
    assert!(writes(&a).is_empty(), "a file the model can't take went up");
    assert!(rig.host().chats.pending(&chat).next().is_none());
    assert!(drawn_text(
        &rig.rt,
        "notes.txt \u{b7} the model can\u{2019}t take this file"
    ));
}

/// The computer's link changes once the picture's upload has begun: no
/// further step goes over either link, the message may have arrived (one
/// step went), nothing is left sending, and the same words and file need
/// an edit before a new press sends them.
#[test]
fn a_link_change_between_upload_steps_writes_nothing_more() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::ModelRunner, Archive::ChatV2);
    drop_on_box(&mut rig.rt, file("picture.png", &picture()));
    type_words(&mut rig.rt, &chat, "What's on this picture?");
    a.take_captured();
    let script = &a.script;
    script.queue_reply(Archive::ChatV2, "model-runner-06-upload-begin");
    script.queue_reply(Archive::ChatV2, "model-runner-07-upload-chunk");
    script.queue_reply(Archive::ChatV2, "model-runner-08-upload-finish");
    script.queue_reply(Archive::ChatV2, "model-runner-09-send-picture");
    settle_gate(&mut rig.rt);
    let pressed = chat.clone();
    rig.rt.update(move |s, tx| {
        let at = chats::at(s, crate::state::FIRST, &pressed);
        assert!(press_send(s, &at, SEND, tx), "the first step went");
    });
    // The computer is paired again over a new link before the next step.
    let replaced = Recorder::new();
    replaced
        .script
        .set_rows(vec![row_of("open-chat", A, "Studio", "qs_a")]);
    rig.link("fa", Some(&replaced));
    rig.until("the message settled", |rig| {
        rig.host().chats.pending(&chat).next().is_none()
    });
    rig.settle();
    let sent = writes(&a);
    assert_eq!(
        sent.iter()
            .map(|(method, _, _)| method.as_str())
            .collect::<Vec<_>>(),
        ["upload.begin"],
        "a step went after the link changed"
    );
    assert!(
        writes(&replaced).is_empty(),
        "a step went over the new link"
    );
    let draft = rig.host().chats.draft(1, &chat).unwrap();
    assert_eq!(draft.outcome, Some(Outcome::PossiblyReceived));
    assert!(draft.possibly_received());
    assert_eq!(draft.files.staged.len(), 1, "the file left the box");
    assert!(!rig.host().chats.sending(1, &chat));
}
