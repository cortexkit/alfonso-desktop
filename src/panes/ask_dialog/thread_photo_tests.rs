use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant};

use alfonso_core::gate::Gate;
use alfonso_core::model::{Attached, Attachment, Source, ThreadEntry};
use alfonso_core::wire::artifacts::{Address, Content, ReadContent};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::super::{ASKED, Kept, QUESTION, parts, scenes};
use super::*;
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::source::reader_reads::ReadReply;

#[derive(Clone, Default)]
pub(super) struct Reads(Rc<RefCell<Vec<Call>>>);

type Call = (
    Address,
    Option<Sender<ReadReply<Result<ReadContent, String>>>>,
);

impl Reads {
    pub(super) fn install(&self, s: &mut App) {
        let calls = self.0.clone();
        let files = Shown::quiet(&mut s.chat_files);
        files.by_artifact.stand_in.reads = Some(Box::new(move |address| {
            let (send, receive) = mpsc::channel();
            calls.borrow_mut().push((address, Some(send)));
            receive
        }));
    }

    pub(super) fn addresses(&self) -> Vec<Address> {
        self.0
            .borrow()
            .iter()
            .map(|(address, _)| address.clone())
            .collect()
    }

    pub(super) fn reply(&self, id: &str, content: Content) {
        self.answer(&Address::Artifact(id.into()), content.into());
    }

    pub(super) fn answer(&self, address: &Address, read: ReadContent) {
        let mut calls = self.0.borrow_mut();
        let (_, send) = calls
            .iter_mut()
            .find(|(entry, _)| entry == address)
            .expect("the preview read started");
        send.take()
            .expect("one reply to a read")
            .send(ReadReply {
                value: Ok(read),
                span: None,
            })
            .unwrap();
    }
}

pub(super) fn pointer(id: &str, mime: Option<&str>) -> Photo {
    Photo {
        artifact_id: id.into(),
        title: format!("{id}.file"),
        mime: mime.map(str::to_owned),
        byte_count: None,
        width: None,
        height: None,
    }
}

pub(super) fn entry(who: &str, words: &str, photos: Vec<Photo>, at_ms: i64) -> ThreadEntry {
    ThreadEntry {
        who: who.into(),
        text: words.into(),
        at_ms,
        attachments: photos,
        delivered_ms: None,
    }
}

pub(super) fn opened(rt: &Runtime<App>) -> &Opened {
    let Some(Dialog::Ask(opened)) = &*rt.state.windows.first().dialog else {
        panic!("expected the ask to be open")
    };
    opened
}

fn window(photos: Vec<Photo>) -> (Runtime<App>, Reads) {
    let (mut rt, reads) = unsettled(photos);
    settle(&mut rt, 5);
    (rt, reads)
}

/// [`window`] before any frame has drawn the ask.
fn unsettled(photos: Vec<Photo>) -> (Runtime<App>, Reads) {
    let reads = Reads::default();
    let mut rt = window_of((1400., 1000.));
    let read = reads.clone();
    rt.update(move |s, _| {
        let mut ask = scenes::long_ask(s, 0);
        ask.context = None;
        ask.why = None;
        ask.scope = None;
        ask.thread = vec![
            entry(
                "agent",
                "The pictures for the map.",
                photos,
                s.model.now - 1200,
            ),
            entry(
                "user",
                "This entry comes below the pictures.",
                vec![],
                s.model.now - 600,
            ),
        ];
        scenes::show_long(s, ask, 980., None);
        read.install(s);
    });
    (rt, reads)
}

/// A photo's tile reports that it came into sight in a frame of its own,
/// after that frame's first poll. The report asks for one more poll in its
/// frame, which starts the read: no frame boundary passes with the photo
/// in sight and its read not started.
#[test]
fn a_photo_coming_into_sight_is_read_in_the_frame_that_saw_it() {
    let (mut rt, reads) = unsettled(vec![pointer("arrival", None)]);
    for frame in 0..20 {
        rt.frame(0.);
        assert_eq!(
            opened(&rt).thread_photos.sight.borrow().is_empty(),
            reads.addresses().is_empty(),
            "frame {frame} saw the photo and left its read to a later frame's poll"
        );
        if !reads.addresses().is_empty() {
            break;
        }
    }
    assert_eq!(reads.addresses(), [Address::Artifact("arrival".into())]);
}

pub(super) fn bytes(file: &Staged) -> Content {
    Content::Bytes {
        mime: file.mime.clone(),
        bytes: Arc::new(file.bytes.to_vec()),
        sealed: true,
        at: Instant::now(),
    }
}

pub(super) fn failed() -> Content {
    Content::Failed {
        reason: "The test file could not be opened.".into(),
        at: Instant::now(),
    }
}

pub(super) fn paint(rt: &mut Runtime<App>, key: &str) {
    let until = Instant::now() + Duration::from_secs(6);
    let picture = format!("{key}-picture");
    while Instant::now() < until {
        rt.frame(0.);
        if rect_of(rt, &picture).is_some() {
            return;
        }
        std::thread::yield_now();
    }
    panic!("{key} did not draw a picture after its bytes were held");
}

pub(super) const PHOTO: &str = "ask-thread-photo-0-0";

pub(super) fn photo_rect(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rect_of(rt, key).expect("the photo control exists")
}

fn shows_after_read(which: usize, mime: &str, hint: Option<&str>) {
    let file = scenes::preview_image(which);
    assert_eq!(file.mime, mime);
    let (mut rt, reads) = window(vec![pointer("arrival", hint)]);
    assert_eq!(
        photo_rect(&rt, PHOTO)[2..],
        [240., 180.],
        "an unread picture of unknown size has the largest frame"
    );
    assert!(rect_of(&rt, &format!("{PHOTO}-picture")).is_none());
    assert_eq!(reads.addresses(), [Address::Artifact("arrival".into())]);
    reads.reply("arrival", bytes(&file));
    paint(&mut rt, PHOTO);
    assert_eq!(
        photo_rect(&rt, PHOTO)[2..],
        [240., 180.],
        "the frame keeps the size it was first drawn at"
    );
}

#[test]
fn stored_png_has_an_empty_frame_then_draws_the_picture() {
    shows_after_read(0, "image/png", Some("image/png"));
}

#[test]
fn stored_jpeg_has_an_empty_frame_then_draws_the_picture() {
    shows_after_read(1, "image/jpeg", None);
}

#[test]
fn a_scripted_window_reads_and_draws_the_picture_without_sending() {
    let (mut rt, reads) = window(vec![]);
    let ask = opened(&rt).id.clone();
    rt.update(move |s, _| {
        s.windows.first_mut().gate.look_only();
        s.model
            .asks
            .iter_mut()
            .find(|item| item.id == ask)
            .unwrap()
            .thread[0]
            .attachments = vec![pointer("script-photo", None)];
    });
    settle(&mut rt, 5);
    reads.reply("script-photo", bytes(&scenes::preview_image(0)));
    paint(&mut rt, PHOTO);
    assert!(rt.state.windows.first().gate.looks_only());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn a_non_picture_stays_a_named_chip_and_starts_no_preview_read() {
    let (mut rt, reads) = window(vec![pointer("notes", Some("application/pdf"))]);
    settle(&mut rt, 20);
    assert!(photo_rect(&rt, PHOTO)[3] < 40.);
    assert!(crate::screen_tests::labelled(&rt, "Open notes.file").is_some());
    assert!(
        reads.addresses().is_empty(),
        "a known non-image started a preview read"
    );
}

/// An agent's entry can carry a document; its chip shows the document's
/// kind, as the pinned strip does, not a picture's.
#[test]
fn a_document_in_the_thread_shows_its_kind_not_a_picture() {
    let (mut rt, reads) = window(vec![
        pointer("notes", Some("text/markdown")),
        pointer("unnamed", None),
    ]);
    settle(&mut rt, 5);
    let glyph_in = |rt: &Runtime<App>, tile: &str| {
        let elements = rt.elements();
        let found = elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(tile))
            .unwrap_or_else(|| panic!("no {tile} in the dialog"));
        let path = format!("{}/", found.path);
        elements
            .into_iter()
            .filter(|el| el.path.starts_with(&path))
            .filter_map(|el| el.key)
            .find(|key| key == crate::icons::FILE_TEXT.name || key == crate::icons::IMAGE.name)
    };
    assert_eq!(
        glyph_in(&rt, &format!("{PHOTO}-tile")).as_deref(),
        Some(crate::icons::FILE_TEXT.name),
        "a Markdown file's chip draws the document glyph"
    );
    assert!(
        reads
            .addresses()
            .iter()
            .all(|a| *a != Address::Artifact("notes".into()))
    );
}

#[test]
fn a_failed_preview_leaves_a_chip_in_its_frame_and_never_retries_on_later_frames() {
    let (mut rt, reads) = window(vec![pointer("missing", Some("image/png"))]);
    reads.reply("missing", failed());
    settle(&mut rt, 5);
    assert_eq!(photo_rect(&rt, PHOTO)[2..], [240., 180.]);
    let chip = rect_of(&rt, &format!("{PHOTO}-tile"));
    assert!(
        chip.is_some_and(|chip| chip[2] > 0.),
        "a failed preview must not leave an empty frame"
    );
    assert!(rect_of(&rt, &format!("{PHOTO}-picture")).is_none());
    settle(&mut rt, 20);
    assert_eq!(reads.addresses(), [Address::Artifact("missing".into())]);
}

#[test]
fn twenty_frames_ask_for_each_visible_photo_once_even_before_the_reply() {
    let (mut rt, reads) = window(vec![
        pointer("one", None),
        pointer("two", Some("image/jpeg")),
    ]);
    for _ in 0..20 {
        rt.update(|s, _| Shown::touch(&s.windows.first().dialog));
        rt.frame(0.);
    }
    let mut ids: Vec<_> = reads
        .addresses()
        .into_iter()
        .map(|addr| addr.key())
        .collect();
    ids.sort();
    assert_eq!(
        ids,
        ["one", "two"],
        "only one read per visible photo is due while a reply is outstanding"
    );
}

#[test]
fn an_entry_above_the_opening_position_is_not_read_until_scrolled_into_sight() {
    let reads = Reads::default();
    let wire = reads.clone();
    let mut rt = window_of((1400., 1000.));
    rt.update(move |s, _| {
        let mut ask = scenes::long_ask(s, 3);
        ask.thread[0].attachments = vec![pointer("above", None)];
        ask.thread[scenes::FIRST_NEW].attachments = vec![pointer("open-here", None)];
        let seen = ask.thread[scenes::FIRST_NEW - 1].at_ms;
        wire.install(s);
        scenes::show_long(s, ask, 740., Some(seen));
    });
    settle(&mut rt, 10);
    assert_eq!(
        reads.addresses(),
        [Address::Artifact("open-here".into())],
        "a clipped row must not read its photo"
    );
    rt.update(|_, tx| tx.scroll_key_to(parts::entry_key(0), 64.));
    settle(&mut rt, 5);
    assert_eq!(
        reads.addresses(),
        [
            Address::Artifact("open-here".into()),
            Address::Artifact("above".into())
        ]
    );
}

#[test]
fn a_pending_photo_uses_the_send_bytes_and_its_stored_replacement_keeps_the_picture() {
    let (mut rt, reads) = window(vec![]);
    let id = opened(&rt).id.clone();
    let file = scenes::preview_image(0);
    let weak = Arc::downgrade(&file.bytes);
    let sent = Rc::new(RefCell::new(false));
    let call = sent.clone();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.model.source = Source::Live;
        s.model
            .asks
            .iter_mut()
            .find(|ask| ask.id == id)
            .unwrap()
            .answer_photos = true;
        super::super::answer_tests::list_asks(s);
        s.panes
            .ask_dialog
            .replace_field(&mut s.drafts, &id, ASKED, "The route card on its way.");
        s.panes.ask_dialog.kept.insert(
            (id, ASKED.into()),
            Kept {
                staged: vec![file],
                ..Default::default()
            },
        );
        s.panes.ask_dialog.wire = Some(Box::new(move |_, send| {
            assert_eq!(send.files.len(), 1);
            *call.borrow_mut() = true;
            Some(Ok(None))
        }));
    });
    settle(&mut rt, 3);
    let send = rect_of(&rt, &format!("{QUESTION}-send")).unwrap();
    click(&mut rt, send);
    assert!(
        *sent.borrow(),
        "the question press never reached the test connection"
    );
    const PENDING: &str = "ask-thread-photo-pending-0";
    paint(&mut rt, PENDING);
    let id = opened(&rt).id.clone();
    let size = photo_rect(&rt, PENDING)[2..].to_vec();
    rt.update(move |s, _| {
        let now = s.model.now;
        s.model
            .asks
            .iter_mut()
            .find(|ask| ask.id == id)
            .unwrap()
            .thread
            .extend([
                entry(
                    "user",
                    "The route card on its way.",
                    vec![pointer("new-artifact", Some("image/png"))],
                    now,
                ),
                entry("agent", "I have the route card.", vec![], now + 1),
            ]);
    });
    rt.frame(0.);
    assert!(
        rect_of(&rt, "ask-thread-photo-2-0-picture").is_some(),
        "the stored copy blinked to an empty frame"
    );
    assert_eq!(photo_rect(&rt, "ask-thread-photo-2-0")[2..], size);
    assert!(rect_of(&rt, PENDING).is_none());
    let Some(file) = opened(&rt).thread_photos.originals.get("new-artifact") else {
        panic!("the handover did not keep the bytes")
    };
    assert!(weak.ptr_eq(&Arc::downgrade(&file.bytes)));
    settle(&mut rt, 20);
    assert!(
        reads.addresses().is_empty(),
        "locally sent photos do not need a read back"
    );
    crate::gate::take_authorized();
}

#[test]
fn a_closed_asks_answer_photos_draw_as_pictures_after_reading() {
    let mut rt = window_of((1400., 1000.));
    let reads = Reads::default();
    let wire = reads.clone();
    rt.update(move |s, _| {
        scenes::thread_photos(s, scenes::ThreadPhotos::Closed);
        let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog else {
            panic!("the closed ask did not open")
        };
        opened.thread_photos.settled.clear();
        wire.install(s);
    });
    settle(&mut rt, 8);
    for at in 0..2 {
        reads.reply(
            &format!("route-card-{at}"),
            bytes(&scenes::preview_image(at)),
        );
    }
    for at in 0..2 {
        paint(&mut rt, &format!("ask-thread-photo-outcome-{at}"));
    }
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

#[test]
fn pointer_return_and_space_open_the_same_photo_documents_without_asking_the_gate() {
    for (method, event) in [
        ("pointer", None),
        ("Return", Some(Key::Enter)),
        ("Space", Some(Key::Text(" ".into()))),
    ] {
        for (artifact, attached, held) in [
            ("attached", true, false),
            ("standalone", false, false),
            ("from-memory", true, true),
        ] {
            let file = scenes::preview_image(0);
            let (mut rt, reads) = window(vec![pointer(artifact, Some("image/png"))]);
            let ask_id = opened(&rt).id.clone();
            let id = ask_id.clone();
            rt.update(move |s, _| {
                *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
                if attached {
                    s.model
                        .asks
                        .iter_mut()
                        .find(|ask| ask.id == id)
                        .unwrap()
                        .attachments = vec![Attachment {
                        index: 8,
                        title: "Attachment row name".into(),
                        what: Attached::File {
                            artifact: artifact.into(),
                            mime: Some("image/png".into()),
                            bytes: None,
                            source_path: None,
                            attached_at_ms: None,
                            earlier: Vec::new(),
                        },
                    }];
                }
            });
            settle(&mut rt, 4);
            if held {
                reads.reply(artifact, bytes(&file));
                paint(&mut rt, PHOTO);
            } else if attached {
                reads.reply(artifact, failed());
                settle(&mut rt, 4);
            }
            if event.is_some() {
                rt.update(|_, tx| tx.focus(PHOTO, true));
                settle(&mut rt, 3);
            }
            let before = rect_of(&rt, &parts::entry_key(0)).unwrap();
            let gate_before = crate::gate::take_authorized();
            if let Some(key) = event.clone() {
                press(&mut rt, key);
            } else {
                let hit = photo_rect(&rt, PHOTO);
                click(&mut rt, hit);
            }
            let gate_after = crate::gate::take_authorized();
            assert_eq!(
                gate_before, gate_after,
                "opening a photo reached the input gate on {method}"
            );
            let Some(Dialog::Document(open)) = &*rt.state.windows.first().dialog else {
                panic!("{method} did not open {artifact}")
            };
            match &open.original {
                Document::Held {
                    name,
                    mime,
                    bytes,
                    known: None,
                } if held => {
                    assert_eq!(name, "from-memory.file");
                    assert_eq!(mime, &file.mime);
                    assert_eq!(bytes.as_ref(), file.bytes.as_ref());
                }
                Document::Attachment {
                    ask,
                    index,
                    artifact: id,
                    title,
                    ..
                } if attached && !held => {
                    assert_eq!(
                        (ask, *index, id.as_str(), title.as_str()),
                        (&ask_id, 8, artifact, "attached.file")
                    );
                }
                Document::Artifact { id } if !attached => assert_eq!(id, artifact),
                other => panic!("{method} opened the wrong document: {other:?}"),
            }
            rt.update(|s, _| s.close_dialog(crate::state::FIRST));
            settle(&mut rt, 4);
            assert_eq!(opened(&rt).id, ask_id);
            assert_eq!(
                rect_of(&rt, &parts::entry_key(0)).unwrap(),
                before,
                "closing the reader did not return to the same entry position"
            );
        }
    }
}

#[test]
fn a_picture_arriving_above_the_opening_position_keeps_the_entry_there() {
    let reads = Reads::default();
    let wire = reads.clone();
    let mut rt = window_of((1400., 1000.));
    rt.update(move |s, _| {
        let mut ask = scenes::long_ask(s, 3);
        ask.thread[scenes::FIRST_NEW - 1].attachments = vec![pointer("earlier", None)];
        let seen = ask.thread[scenes::FIRST_NEW - 1].at_ms;
        wire.install(s);
        scenes::show_long(s, ask, 740., Some(seen));
    });
    settle(&mut rt, 6);
    let key = parts::entry_key(scenes::FIRST_NEW);
    let y = rect_of(&rt, &key).unwrap()[1];
    let inset = rect_of(&rt, "ask-pinned-strip").unwrap()[3];
    // Bring the previous photo into sight so its read starts, then return
    // to the entry the ask originally opened at before its answer arrives.
    rt.update(|_, tx| tx.scroll_key_to(parts::entry_key(scenes::FIRST_NEW - 1), inset));
    settle(&mut rt, 4);
    rt.update(|_, tx| tx.scroll_key_to(parts::entry_key(scenes::FIRST_NEW), inset));
    settle(&mut rt, 4);
    assert!((rect_of(&rt, &key).unwrap()[1] - y).abs() < 1.);
    reads.reply("earlier", bytes(&scenes::preview_image(1)));
    paint(
        &mut rt,
        &format!("ask-thread-photo-{}-0", scenes::FIRST_NEW - 1),
    );
    assert!(
        (rect_of(&rt, &key).unwrap()[1] - y).abs() < 1.,
        "a photo above the opening scrolled the entry away"
    );
}

#[test]
fn closing_the_ask_releases_preview_originals_and_removes_the_images() {
    let (mut rt, reads) = window(vec![pointer("releasable", None)]);
    reads.reply("releasable", bytes(&scenes::preview_image(0)));
    paint(&mut rt, PHOTO);
    let Some(file) = opened(&rt).thread_photos.originals.get("releasable") else {
        panic!("no held photo")
    };
    let bytes = Arc::downgrade(&file.bytes);
    rt.update(|s, _| s.close_dialog(crate::state::FIRST));
    settle(&mut rt, 4);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(rect_of(&rt, &format!("{PHOTO}-picture")).is_none());
    assert!(
        bytes.upgrade().is_none(),
        "closing the ask retained the preview's original bytes"
    );
}

#[test]
fn dismissing_the_photo_reader_returns_to_the_scrolled_entry() {
    let reads = Reads::default();
    let wire = reads.clone();
    let mut rt = window_of((1400., 1000.));
    rt.update(move |s, _| {
        let mut ask = scenes::long_ask(s, 3);
        ask.thread[7].attachments = vec![pointer("scrolled-photo", None)];
        let seen = ask.thread[scenes::FIRST_NEW - 1].at_ms;
        wire.install(s);
        scenes::show_long(s, ask, 740., Some(seen));
    });
    settle(&mut rt, 6);
    let entry_key = parts::entry_key(7);
    let focus = entry_key.clone();
    rt.update(move |_, tx| tx.scroll_key_to(focus, 130.));
    settle(&mut rt, 5);
    reads.reply("scrolled-photo", bytes(&scenes::preview_image(0)));
    let key = "ask-thread-photo-7-0";
    paint(&mut rt, key);
    let before = rect_of(&rt, &entry_key).unwrap();
    let hit = photo_rect(&rt, key);
    click(&mut rt, hit);
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::Document(_))
    ));
    press(&mut rt, Key::Escape);
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::Ask(_))
    ));
    assert_eq!(rect_of(&rt, &entry_key), Some(before));
    assert_eq!(rect_of(&rt, key), Some(hit));
}
