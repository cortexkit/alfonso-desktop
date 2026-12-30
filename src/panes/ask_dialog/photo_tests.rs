use std::cell::RefCell;
use std::future::{Future, ready};
use std::path::PathBuf;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use alfonso_core::{
    attachments,
    gate::Gate,
    model::Source,
    wire::{
        Op,
        asks::Refused,
        outbox::Upload,
        upload::{Failed, Started},
    },
};
use rune::{ClipboardContent, ClipboardImage, Runtime};
use serde_json::Value;

use super::*;
use crate::{
    AskScene, ask_scene,
    screen_tests::{
        click, labelled, physical_return, press_key, press_return, rect_of, settle, top_of,
        window_of,
    },
};

pub(super) struct Folder(pub(super) PathBuf);
impl Folder {
    pub(super) fn new() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "alfonso-ask-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn photo(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, attachments::sample_png(24, 24)).unwrap();
        path
    }

    fn text(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, "release notes").unwrap();
        path
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn open(rt: &mut Runtime<App>, scene: AskScene, takes: bool) -> String {
    rt.update(move |s, _| {
        ask_scene(s, scene);
        let Some(Dialog::Ask(opened)) = &*s.windows.first().dialog else {
            panic!("ask scene opened no dialog")
        };
        let id = opened.id.clone();
        let ask = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
        ask.answer_photos = takes;
        if let Some(form) = &mut ask.form {
            form.questions
                .retain(|question| matches!(question.kind, QuestionKind::Text));
            form.questions.truncate(1);
        }
        super::answer_tests::list_asks(s);
        super::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id,
        );
        s.model.source = Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(rt, 3);
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => opened.id.clone(),
        _ => panic!("ask is not open"),
    }
}

fn window(scene: AskScene, takes: bool) -> (Runtime<App>, String) {
    let mut rt = window_of((1728., 1080.));
    let id = open(&mut rt, scene, takes);
    (rt, id)
}

/// Drops `files` on the middle of the element `key`, and runs the frames
/// that deliver the drop.
///
/// Rune delivers a drop one frame late when the app's state changed at the
/// start of the drop's own frame, so that the drop lands on what is laid
/// out now. An earlier photo finishing its preparation is such a change.
/// The second frame delivers a drop the first one held back; without it a
/// wait that follows ([`take`]) can find nothing being prepared yet and
/// end before these files were read.
fn dropped(rt: &mut Runtime<App>, key: &str, files: Vec<PathBuf>) {
    let [x, y, w, h] = rect_of(rt, key).expect("drop target");
    rt.drop_files(files, Some((x + w / 2., y + h / 2.)));
    rt.frame(0.);
    rt.frame(0.);
}

fn pasted(rt: &mut Runtime<App>) {
    let image = ClipboardImage::from_png(attachments::sample_png(24, 24)).unwrap();
    rt.paste_content(ClipboardContent::new("").with_image(image));
    rt.frame(0.);
}

/// Waits while photos dropped or pasted on `ask` are being prepared. Their
/// preparation starts in the frame of the drop or paste, so there is
/// something to wait for from the start.
fn take(rt: &mut Runtime<App>, ask: &str) {
    let preparing = |s: &App| {
        [ANSWER, ASKED]
            .iter()
            .any(|field| photos::preparing(s, ask, field))
    };
    let start = Instant::now();
    while preparing(&rt.state) && start.elapsed() < Duration::from_secs(4) {
        std::thread::sleep(Duration::from_millis(5));
        rt.frame(0.);
    }
    assert!(
        !preparing(&rt.state),
        "photo preparation never reached the window"
    );
    settle(rt, 3);
}

/// Waits until the `count` photos a file dialog gave stand staged in
/// `field`. A dialog's files reach the app on the frame after it closes, so
/// right after the dialog nothing is being prepared yet. [`take`], which
/// waits only while something is being prepared, would return at once,
/// before the photos are read. A send pressed then does nothing, because a
/// send waits for photos that are being prepared.
fn picked(rt: &mut Runtime<App>, ask: &str, field: &str, count: usize) {
    let staged = |s: &App| {
        s.panes
            .ask_dialog
            .kept
            .get(&(ask.into(), field.into()))
            .is_some_and(|draft| draft.preparing.is_empty() && draft.staged.len() == count)
    };
    let start = Instant::now();
    while !staged(&rt.state) && start.elapsed() < Duration::from_secs(4) {
        std::thread::sleep(Duration::from_millis(5));
        rt.frame(0.);
    }
    assert!(
        staged(&rt.state),
        "the picked photos never reached the window"
    );
    settle(rt, 3);
}

fn held<'a>(rt: &'a Runtime<App>, id: &str, field: &str) -> &'a Kept {
    &rt.state.panes.ask_dialog.kept[&(id.into(), field.into())]
}

fn names<'a>(rt: &'a Runtime<App>, id: &str, field: &str) -> Vec<&'a str> {
    held(rt, id, field)
        .staged
        .iter()
        .map(|photo| photo.name.as_str())
        .collect()
}

fn point(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("no control {key}"));
    click(rt, rect);
}

fn words(rt: &mut Runtime<App>, key: &str, text: &str) {
    point(rt, key);
    rt.paste_content(ClipboardContent::new(text));
    settle(rt, 2);
}

#[test]
fn chat_removal_undo_restores_an_ask_photo_after_return_on_remove() {
    let (mut rt, id) = window(AskScene::Plain, true);
    words(&mut rt, OWN_WORDS, "My answer");
    pasted(&mut rt);
    picked(&mut rt, &id, ANSWER, 1);
    rt.update(|_, tx| tx.focus("ask-answer-remove-photo-0", true));
    press_key(&mut rt, rune::Key::Enter);
    assert!(names(&rt, &id, ANSWER).is_empty());
    rt.key(crate::test_support::shortcut('z'));
    settle(&mut rt, 2);
    assert_eq!(names(&rt, &id, ANSWER), ["Pasted image.png"]);
    let mut redo = crate::test_support::shortcut('z');
    redo.mods.shift = true;
    rt.key(redo);
    settle(&mut rt, 2);
    assert!(names(&rt, &id, ANSWER).is_empty());
}

#[test]
fn chat_removal_undo_restores_a_form_photo_from_its_text_field() {
    let (mut rt, id) = window(AskScene::Form, true);
    words(&mut rt, &parts::form_field(0), "The form's answer");
    pasted(&mut rt);
    picked(&mut rt, &id, ANSWER, 1);
    point(&mut rt, "ask-answer-remove-photo-0");
    assert!(names(&rt, &id, ANSWER).is_empty());
    rt.key(crate::test_support::shortcut('z'));
    settle(&mut rt, 2);
    assert_eq!(names(&rt, &id, ANSWER), ["Pasted image.png"]);
}

#[test]
fn dropped_and_pasted_ask_pictures_show_above_the_field_and_a_fifth_is_refused() {
    let dir = Folder::new();
    let (mut rt, id) = window(AskScene::Plain, true);
    dropped(&mut rt, OWN_WORDS, vec![dir.photo("first.png")]);
    point(&mut rt, OWN_WORDS);
    pasted(&mut rt);
    dropped(
        &mut rt,
        OWN_WORDS,
        vec![
            dir.photo("third.png"),
            dir.photo("fourth.png"),
            dir.photo("fifth.png"),
        ],
    );
    take(&mut rt, &id);
    assert_eq!(
        names(&rt, &id, ANSWER),
        ["first.png", "Pasted image.png", "third.png", "fourth.png"]
    );
    let field_y = rect_of(&rt, OWN_WORDS).unwrap()[1];
    for index in 0..4 {
        assert!(rect_of(&rt, &format!("ask-photo-{index}")).unwrap()[1] < field_y);
    }
    assert!(top_of(&rt, "An answer or question carries up to four photos.").is_some());
}

#[test]
fn a_dropped_photo_candidate_that_does_not_prepare_is_refused() {
    let dir = Folder::new();
    let (mut rt, id) = window(AskScene::Plain, true);
    dropped(&mut rt, OWN_WORDS, vec![dir.text("not-a-photo.tiff")]);
    take(&mut rt, &id);
    assert!(names(&rt, &id, ANSWER).is_empty());
    assert!(top_of(&rt, "Only photos can be attached here.").is_some());
    assert!(rt.state.panes.ask_dialog.written(&id, ANSWER).is_empty());
}

/// The reason a photo was refused stands in the question, whichever window
/// shows it: the first window hears of prepared photos before the others.
#[test]
fn a_photo_refused_for_a_question_in_a_second_window_says_why_there() {
    let (mut rt, second) = crate::screen_tests::window_draws::two_windows();
    let id = open(&mut rt, AskScene::Plain, true);
    let release = hold_photo(&mut rt, &id, ANSWER, "large.png");
    let (ask, key) = (id.clone(), second.clone());
    rt.update(move |s, _| {
        *s.windows.first_mut().dialog = None;
        let window = s.windows.id_of(Some(key.as_str()));
        super::open(s, crate::dialog::one_holder::By::Itself(window), &ask);
    });
    settle(&mut rt, 3);
    assert!(rt.state.windows.first().dialog.is_none());

    // The photo can't be read any more, which refuses it.
    drop(release);
    take(&mut rt, &id);
    let window = rt.state.windows.id_of(Some(second.as_str()));
    let Some(Dialog::Ask(opened)) = &*rt.state.windows.get(window).dialog else {
        panic!("the question is open in the second window")
    };
    let reason = opened.exchange.failure.clone().expect("why it was refused");
    let drawn = rt
        .with_window(&second, |window| {
            settle(window, 3);
            top_of(window, &reason).is_some()
        })
        .expect("the second window");
    assert!(drawn, "{reason}");
}

/// The same while one of the question's photos, opened large, covers it.
#[test]
fn a_photo_refused_while_another_dialog_covers_the_question_says_why_under_it() {
    let dir = Folder::new();
    let (mut rt, id) = window(AskScene::Plain, true);
    dropped(&mut rt, OWN_WORDS, vec![dir.photo("preview.png")]);
    take(&mut rt, &id);
    let release = hold_photo(&mut rt, &id, ANSWER, "large.png");
    let tile = labelled(&rt, "Open preview.png").unwrap();
    click(&mut rt, tile);
    settle(&mut rt, 3);
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::Document(_))
    ));
    drop(release);
    take(&mut rt, &id);
    let covered = &rt.state.windows.first().covered_dialogs;
    let Some((Dialog::Ask(opened), _)) = covered.first() else {
        panic!("the photo covers the question")
    };
    assert!(opened.exchange.failure.is_some(), "why it was refused");
}

fn wait_for(rt: &mut Runtime<App>, expected: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(4);
    while !expected(rt) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
        rt.frame(0.);
    }
}

#[test]
fn an_ask_question_drop_inserts_a_file_path_at_the_caret() {
    let dir = Folder::new();
    let file = dir.text("release notes.txt");
    let (mut rt, id) = window(AskScene::Plain, true);
    words(&mut rt, QUESTION, "Checkhere");
    let ask = id.clone();
    rt.update(move |s, _| super::edit_field(s, &ask, ASKED, |edit| edit.set_selection(5, 5)));
    dropped(&mut rt, QUESTION, vec![file.clone()]);
    let expected = format!("Check `{}` here", file.display());
    wait_for(&mut rt, |rt| {
        rt.state.panes.ask_dialog.written(&id, ASKED) == expected
    });
    assert_eq!(
        rt.state.panes.ask_dialog.written(&id, ASKED),
        expected,
        "the dropped file should go at the question caret"
    );
}

#[test]
fn an_ask_question_mixed_drop_adds_a_photo_and_a_path() {
    let dir = Folder::new();
    let text = dir.text("release notes.txt");
    let mut rt = window_of((1400., 1000.));
    let id = open(&mut rt, AskScene::Plain, true);
    words(&mut rt, QUESTION, "Can you check this?");
    rt.update(|_, tx| tx.focus(SURFACE, true));
    settle(&mut rt, 2);
    dropped(
        &mut rt,
        QUESTION,
        vec![dir.photo("preview.png"), text.clone()],
    );
    picked(&mut rt, &id, ASKED, 1);
    assert_eq!(names(&rt, &id, ASKED), ["preview.png"]);
    assert!(rect_of(&rt, "ask-photo-0").is_some());
    assert_eq!(
        rt.state.panes.ask_dialog.written(&id, ASKED),
        format!("Can you check this? `{}` ", text.display())
    );
    if let Some(output) = std::env::var_os("CAPTURE_ASK_PATHS") {
        let mut pictures = crate::screen_tests::gpu::Pictures::sized(1400, 1000);
        rune::render::write_png(
            &PathBuf::from(output),
            1400,
            1000,
            &pictures.capture(&mut rt),
        )
        .unwrap();
    }
}

#[test]
fn an_ask_without_photos_takes_both_files_as_paths() {
    let dir = Folder::new();
    let picture = dir.photo("preview.png");
    let text = dir.text("release notes.txt");
    let (mut rt, id) = window(AskScene::Plain, false);
    dropped(&mut rt, QUESTION, vec![picture.clone(), text.clone()]);
    let expected = format!("{} `{}` ", picture.display(), text.display());
    wait_for(&mut rt, |rt| {
        rt.state.panes.ask_dialog.written(&id, ASKED) == expected
    });
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), expected);
    assert!(rect_of(&rt, "ask-photo-0").is_none());
}

#[test]
fn an_ask_question_leaves_out_a_path_when_its_alfonso_is_elsewhere() {
    let dir = Folder::new();
    let (mut rt, id) = window(AskScene::Plain, true);
    let agent = rt
        .state
        .model
        .asks
        .iter()
        .find(|ask| ask.id == id)
        .unwrap()
        .agent
        .clone();
    let name = rt.state.model.agent(&agent).unwrap().name.clone();
    rt.update(move |s, _| {
        let place = alfonso_core::model::Place {
            agent_id: agent.clone(),
            status: "held_elsewhere".into(),
            holder_name: Some("Studio".into()),
            holder_box: None,
            archive_id: None,
            archived_on: None,
            archived_on_name: None,
            stale: false,
            moving: None,
        };
        s.data
            .apply_places(vec![(agent, "broca/home/active".into())], Some(vec![place]));
    });
    words(&mut rt, QUESTION, "Already here.");
    dropped(&mut rt, QUESTION, vec![dir.text("release notes.txt")]);
    let note = format!("{name} runs on Studio, so release notes.txt was left out.");
    wait_for(&mut rt, |rt| top_of(rt, &note).is_some());
    assert!(
        top_of(&rt, &note).is_some(),
        "the ask should say the file was left out: {note}"
    );
    assert_eq!(
        rt.state.panes.ask_dialog.written(&id, ASKED),
        "Already here."
    );
}

#[test]
fn an_ask_answer_takes_pasted_and_picked_file_paths() {
    let dir = Folder::new();
    let pasted = dir.text("pasted.txt");
    let selected = dir.text("picked notes.txt");
    let (mut rt, id) = window(AskScene::Plain, true);
    point(&mut rt, OWN_WORDS);
    rt.paste_content(ClipboardContent::new("not the text flavor").with_files([pasted.clone()]));
    let expected = format!("{} ", pasted.display());
    wait_for(&mut rt, |rt| {
        rt.state.panes.ask_dialog.written(&id, ANSWER) == expected
    });
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ANSWER), expected);

    point(&mut rt, &format!("{OWN_WORDS}-photos"));
    assert!(rt.file_dialog_multiple());
    rt.resolve_file_dialog_files(Some(vec![selected.clone()]))
        .unwrap();
    let expected = format!("{expected}`{}` ", selected.display());
    wait_for(&mut rt, |rt| {
        rt.state.panes.ask_dialog.written(&id, ANSWER) == expected
    });
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ANSWER), expected);
}

#[test]
fn an_ask_form_takes_paths_in_its_text_editor_not_in_the_photo_tray() {
    let dir = Folder::new();
    let text = dir.text("form.txt");
    let (mut rt, id) = window(AskScene::Form, true);
    let field = match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => {
            field_name(&opened.taken.form.as_ref().unwrap().questions[0]).unwrap()
        }
        _ => panic!("the form is open"),
    };
    let (ask, draft) = (id.clone(), field.clone());
    rt.update(move |s, tx| {
        super::edit_field(s, &ask, &draft, |edit| edit.replace_text("Review:"));
        tx.focus(SURFACE, true);
    });
    settle(&mut rt, 2);
    dropped(&mut rt, "form-photos", vec![text.clone()]);
    wait_for(&mut rt, |rt| {
        top_of(rt, "Only photos can be attached here.").is_some()
    });
    assert!(top_of(&rt, "Only photos can be attached here.").is_some());
    assert_eq!(rt.state.panes.ask_dialog.written(&id, &field), "Review:");

    dropped(&mut rt, &parts::form_field(0), vec![text.clone()]);
    let expected = format!("Review: {} ", text.display());
    wait_for(&mut rt, |rt| {
        rt.state.panes.ask_dialog.written(&id, &field) == expected
    });
    assert_eq!(rt.state.panes.ask_dialog.written(&id, &field), expected);
    assert!(rt.state.panes.ask_dialog.written(&id, ANSWER).is_empty());

    point(&mut rt, &parts::form_field(0));
    let (ask, draft, end) = (id.clone(), field.clone(), expected.len());
    rt.update(move |s, _| super::edit_field(s, &ask, &draft, |edit| edit.set_selection(end, end)));
    point(&mut rt, "form-photos");
    assert!(rt.file_dialog_multiple());
    let picked = dir.text("extra.txt");
    rt.resolve_file_dialog_files(Some(vec![picked.clone()]))
        .unwrap();
    let expected = format!("{expected}{} ", picked.display());
    wait_for(&mut rt, |rt| {
        rt.state.panes.ask_dialog.written(&id, &field) == expected
    });
    assert_eq!(rt.state.panes.ask_dialog.written(&id, &field), expected);
}

#[test]
fn taking_out_ask_photos_by_pointer_and_key_forgets_their_uploads() {
    let dir = Folder::new();
    let (mut rt, id) = window(AskScene::Plain, true);
    dropped(
        &mut rt,
        OWN_WORDS,
        vec![dir.photo("one.png"), dir.photo("two.png")],
    );
    take(&mut rt, &id);
    let ask = id.clone();
    rt.update(move |s, _| {
        let draft = s
            .panes
            .ask_dialog
            .kept
            .get_mut(&(ask, ANSWER.into()))
            .unwrap();
        draft.uploads = draft
            .staged
            .iter()
            .cloned()
            .map(|file| (file, Upload::Done("held".into())))
            .collect();
    });
    point(&mut rt, "ask-answer-remove-photo-0");
    assert_eq!(names(&rt, &id, ANSWER), ["two.png"]);
    assert_eq!(held(&rt, &id, ANSWER).uploads.len(), 1);
    rt.update(|_, tx| tx.focus("ask-answer-remove-photo-0", true));
    settle(&mut rt, 2);
    press_return(&mut rt, false);
    assert!(names(&rt, &id, ANSWER).is_empty());
    assert!(held(&rt, &id, ANSWER).uploads.is_empty());
}

#[derive(Debug, PartialEq, Eq)]
enum Call {
    Upload(String, Option<String>),
    Send(Op, Vec<u8>),
}

#[derive(Clone, Copy)]
enum Failure {
    None,
    LostReply,
    SecondUpload,
}

fn record(rt: &mut Runtime<App>, failure: Failure) -> Rc<RefCell<Vec<Call>>> {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let log = calls.clone();
    let mut attempt = 0;
    rt.update(move |s, _| {
        s.panes.ask_dialog.wire = Some(Box::new(move |_, photo_send| {
            let first = attempt == 0;
            attempt += 1;
            let delivery = photo_send.deliver_with(
                |file, earlier| {
                    let name = file.name;
                    log.borrow_mut().push(Call::Upload(
                        name.clone(),
                        earlier.map(|started| started.id),
                    ));
                    ready(
                        if first && matches!(failure, Failure::SecondUpload) && name == "two.png" {
                            Err((
                                Failed::stopped("two.png could not be sent: local upload stopped"),
                                Some(Started {
                                    id: "partial".into(),
                                    chunk: 32,
                                    prompt: None,
                                    checks_folder_until: None,
                                    refused: None,
                                }),
                            ))
                        } else {
                            Ok(format!("sent:{name}"))
                        },
                    )
                },
                |op, params| {
                    log.borrow_mut()
                        .push(Call::Send(op, serde_json::to_vec(&params).unwrap()));
                    ready(if first && matches!(failure, Failure::LostReply) {
                        let mut refused = Refused::new("No reply came back.");
                        refused.maybe_sent = true;
                        Err(refused)
                    } else {
                        Ok(None)
                    })
                },
            );
            match std::pin::pin!(delivery).poll(&mut Context::from_waker(Waker::noop())) {
                Poll::Ready(result) => Some(result),
                Poll::Pending => unreachable!("both fake calls are immediately ready"),
            }
        }));
    });
    calls
}

fn answer_with_two(rt: &mut Runtime<App>, id: &str) {
    let dir = Folder::new();
    words(rt, OWN_WORDS, "Use these.");
    dropped(
        rt,
        OWN_WORDS,
        vec![dir.photo("one.png"), dir.photo("two.png")],
    );
    take(rt, id);
    point(rt, &format!("{OWN_WORDS}-send"));
    settle(rt, 3);
}

#[test]
fn an_ask_answer_uploads_two_photos_in_order_then_names_them_under_the_same_gate_operation() {
    let (mut rt, id) = window(AskScene::Plain, true);
    let log = record(&mut rt, Failure::None);
    answer_with_two(&mut rt, &id);
    let log = log.borrow();
    let [first, second, Call::Send(Op::CoreAskAnswer, bytes)] = log.as_slice() else {
        panic!("expected two uploads, then one answer: {log:?}");
    };
    assert_eq!(first, &Call::Upload("one.png".into(), None));
    assert_eq!(second, &Call::Upload("two.png".into(), None));
    let params: Value = serde_json::from_slice(bytes).unwrap();
    assert_eq!(params["expectedRevision"], 1);
    assert_eq!(
        params["attachments"],
        serde_json::json!([
            {"attachment_id":"sent:one.png", "filename":"one.png"},
            {"attachment_id":"sent:two.png", "filename":"two.png"},
        ])
    );
    let (mut without, other_id) = window(AskScene::Plain, false);
    record(&mut without, Failure::None);
    words(&mut without, OWN_WORDS, "Use these.");
    point(&mut without, &format!("{OWN_WORDS}-send"));
    assert_eq!(id, other_id);
    let operation = Some(answer::answering(&id, "Use these."));
    assert_eq!(rt.state.panes.ask_dialog.last_answer_operation, operation);
    assert_eq!(
        rt.state.panes.ask_dialog.last_answer_operation,
        without.state.panes.ask_dialog.last_answer_operation
    );
}

#[test]
fn retry_after_a_lost_ask_reply_resends_the_same_bytes_without_uploading_twice() {
    let (mut rt, id) = window(AskScene::Plain, true);
    let log = record(&mut rt, Failure::LostReply);
    answer_with_two(&mut rt, &id);
    let frozen = &held(&rt, &id, ANSWER).send.as_ref().unwrap();
    assert_eq!(frozen.files.len(), 2);
    assert_eq!(
        frozen.uploads,
        [
            Upload::Done("sent:one.png".into()),
            Upload::Done("sent:two.png".into())
        ]
    );
    rt.update(|_, tx| tx.focus("retry-answer", true));
    settle(&mut rt, 3);
    physical_return(&mut rt);
    let log = log.borrow();
    assert_eq!(log.len(), 4, "retry must not upload again: {log:?}");
    assert_eq!(log[2], log[3]);
}

#[test]
fn a_failed_upload_keeps_the_ask_words_and_photos_and_the_next_press_resumes_it() {
    let (mut rt, id) = window(AskScene::Plain, true);
    let log = record(&mut rt, Failure::SecondUpload);
    answer_with_two(&mut rt, &id);
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ANSWER), "Use these.");
    assert_eq!(names(&rt, &id, ANSWER), ["one.png", "two.png"]);
    assert!(top_of(&rt, "two.png could not be sent: local upload stopped").is_some());
    assert_eq!(log.borrow().len(), 2);
    // A key is a separate press even if the pointer has not moved.
    point(&mut rt, OWN_WORDS);
    physical_return(&mut rt);
    let log = log.borrow();
    assert!(
        matches!(log.as_slice(), [_, _, Call::Upload(name, Some(id)), Call::Send(Op::CoreAskAnswer, _)] if name == "two.png" && id == "partial")
    );
}

/// Starts preparing one photo, `name`, for field `field` of the open ask.
/// It stays being prepared until the returned sender is used, or dropped.
fn hold_photo(
    rt: &mut Runtime<App>,
    id: &str,
    field: &'static str,
    name: &'static str,
) -> std::sync::mpsc::Sender<()> {
    let (release, wait) = std::sync::mpsc::channel();
    let ask = id.to_string();
    rt.update(move |s, _| {
        photos::prepare(s, crate::state::FIRST, &ask, field, vec![()], move |_| {
            wait.recv_timeout(Duration::from_secs(15))
                .map_err(|error| error.to_string())?;
            alfonso_core::panes::ask_dialog::photos::stage(name, attachments::sample_png(24, 24))
        });
    });
    settle(rt, 3);
    assert!(photos::preparing(&rt.state, id, field));
    release
}

/// How everything drawn inside the element `key` looks and takes presses:
/// its role, words, colours, size and whether it can be pressed or focused.
fn looks(rt: &Runtime<App>, key: &str) -> Vec<String> {
    let looks: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.split('/').any(|part| part == key))
        .map(|e| {
            format!(
                "{} {:?} {:?} {:?} {:?} {:?} focusable {} inert {} opacity {} {}x{}",
                e.role,
                e.label,
                e.text,
                e.fill,
                e.text_color,
                e.border_color,
                e.focusable,
                e.inert,
                e.opacity,
                e.rect[2],
                e.rect[3],
            )
        })
        .collect();
    assert!(!looks.is_empty(), "nothing is drawn inside {key}");
    looks
}

/// The words the element `key` shows.
fn shown_text(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.text)
}

/// Whether the window's screen reader announcement says `words`.
fn announced(rt: &Runtime<App>, words: &str) -> bool {
    rt.accessibility_tree().nodes.iter().any(|(_, node)| {
        node.live().is_some() && node.label().is_some_and(|said| said.starts_with(words))
    })
}

const WAIT: &str = alfonso_core::panes::ask_dialog::photos::WAIT_FOR_PHOTOS;

#[test]
fn a_forms_clarification_keeps_its_new_line_hint_only_in_the_shortcut_bar() {
    use alfonso_core::input::{KeyChoice, RETURN};
    let (mut rt, _) = window(AskScene::Form, true);
    words(&mut rt, QUESTION, "Which day?");
    for (choice, expected) in [
        (
            KeyChoice::Steer,
            vec!["Shift", RETURN, "New line", RETURN, "Send question"],
        ),
        (
            KeyChoice::NewLine,
            vec![RETURN, "New line", "Shift", RETURN, "Send question"],
        ),
    ] {
        rt.update(move |s, _| s.input.plain = choice);
        settle(&mut rt, 3);
        let all = rt.elements();
        let live = all.iter().filter(|e| !e.exiting);
        assert_eq!(
            live.clone()
                .filter(|e| e.text.as_deref() == Some("New line"))
                .count(),
            1
        );
        let hints: Vec<_> = live
            .filter(|e| e.path.split('/').any(|part| part == "dialog-hints"))
            .filter_map(|e| e.text.as_deref())
            .collect();
        assert!(hints.starts_with(&expected), "{hints:?}");
        assert!(hints.contains(&"Send answers"));
    }
}

#[test]
fn adding_ask_photos_changes_no_control_and_a_preparing_tile_keeps_the_trays_height() {
    let (mut rt, id) = window(AskScene::Form, true);
    record(&mut rt, Failure::None);
    words(&mut rt, &parts::form_field(0), "The form's answer");
    // Words in the question's box, which has the keyboard, so its send
    // button can send and the foot offers Return as well as the form's chord.
    words(&mut rt, QUESTION, "Can you check this?");
    let question_send = format!("{QUESTION}-send");
    // Colours ease from one to the next, so each look is taken at rest.
    let controls = |rt: &mut Runtime<App>| {
        settle(rt, 30);
        [
            looks(rt, send::SEND_ANSWERS),
            looks(rt, "dialog-hints"),
            looks(rt, &question_send),
        ]
    };
    let before = controls(&mut rt);
    assert!(before[1].iter().any(|hint| hint.contains("Send answers")));
    assert!(before[1].iter().any(|hint| hint.contains("Send question")));

    let answer = hold_photo(&mut rt, &id, ANSWER, "form.png");
    let question = hold_photo(&mut rt, &id, ASKED, "question.png");
    assert_eq!(
        controls(&mut rt),
        before,
        "preparing photos changed a control"
    );
    assert!(top_of(&rt, "Preparing photos…").is_none());
    assert!(top_of(&rt, WAIT).is_none(), "nothing was pressed yet");
    // Each photo holds its place at its tile's size while it is prepared.
    for field in [ANSWER, ASKED] {
        let tile = rect_of(&rt, &format!("ask-{field}-preparing-photo-0")).unwrap();
        assert_eq!([tile[2], tile[3]], [52., 52.]);
    }
    let trays = |rt: &Runtime<App>| {
        [ANSWER, ASKED].map(|field| rect_of(rt, &format!("ask-{field}-photo-tray")).unwrap()[3])
    };
    let preparing = trays(&rt);

    answer.send(()).unwrap();
    question.send(()).unwrap();
    picked(&mut rt, &id, ANSWER, 1);
    picked(&mut rt, &id, ASKED, 1);
    // The same place now shows the photo, which opens when pressed.
    wait_for(&mut rt, |rt| {
        labelled(rt, "Open form.png").is_some() && labelled(rt, "Open question.png").is_some()
    });
    assert!(labelled(&rt, "Open form.png").is_some());
    assert!(labelled(&rt, "Open question.png").is_some());
    assert!(rect_of(&rt, "ask-answer-preparing-photo-0").is_none());
    assert_eq!(
        trays(&rt),
        preparing,
        "a tray changed height when its photo was ready"
    );
    assert_eq!(controls(&mut rt), before);
}

#[test]
fn send_answers_pressed_while_its_photos_prepare_sends_nothing_and_says_why_until_they_are_ready() {
    let (mut rt, id) = window(AskScene::Form, true);
    let log = record(&mut rt, Failure::None);
    words(&mut rt, &parts::form_field(0), "The form's answer");
    let release = hold_photo(&mut rt, &id, ANSWER, "chosen.png");
    crate::gate::take_attempted();

    point(&mut rt, send::SEND_ANSWERS);
    assert!(log.borrow().is_empty());
    assert_eq!(shown_text(&rt, "ask-status").as_deref(), Some(WAIT));
    assert!(announced(&rt, WAIT), "a screen reader hears why");
    super::answer_tests::physical_chord(&mut rt);
    assert!(log.borrow().is_empty());
    assert_eq!(shown_text(&rt, "ask-status").as_deref(), Some(WAIT));
    // A press that waits asks nothing of the input gate, so it spends
    // nothing there.
    assert_eq!(crate::gate::take_attempted(), []);

    release.send(()).unwrap();
    picked(&mut rt, &id, ANSWER, 1);
    assert_eq!(
        shown_text(&rt, "ask-status"),
        None,
        "the line goes by itself"
    );
    settle(&mut rt, 10);
    assert!(log.borrow().is_empty(), "nothing is sent without a press");

    point(&mut rt, send::SEND_ANSWERS);
    assert_named(&log.borrow(), Op::CoreAskAnswer, "chosen.png");
}

#[test]
fn a_question_sent_while_its_photos_prepare_sends_nothing_and_says_why_under_its_box() {
    let (mut rt, id) = window(AskScene::Plain, true);
    let log = record(&mut rt, Failure::None);
    words(&mut rt, QUESTION, "Can you check this?");
    let note = shown_text(&rt, QUESTION_LINE);
    assert_eq!(note.as_deref(), Some(rules::QUESTION_NOTE));
    let release = hold_photo(&mut rt, &id, ASKED, "question.png");
    crate::gate::take_attempted();

    point(&mut rt, &format!("{QUESTION}-send"));
    assert!(log.borrow().is_empty());
    assert_eq!(shown_text(&rt, QUESTION_LINE).as_deref(), Some(WAIT));
    assert!(announced(&rt, WAIT), "a screen reader hears why");
    // Return in the box waits too, and the words stay in it.
    point(&mut rt, QUESTION);
    physical_return(&mut rt);
    assert!(log.borrow().is_empty());
    assert_eq!(
        rt.state.panes.ask_dialog.written(&id, ASKED),
        "Can you check this?"
    );
    assert_eq!(shown_text(&rt, QUESTION_LINE).as_deref(), Some(WAIT));
    assert_ne!(shown_text(&rt, "ask-status").as_deref(), Some(WAIT));
    assert_eq!(crate::gate::take_attempted(), []);

    release.send(()).unwrap();
    picked(&mut rt, &id, ASKED, 1);
    assert_eq!(
        shown_text(&rt, QUESTION_LINE),
        note,
        "the line goes by itself"
    );
    settle(&mut rt, 10);
    assert!(log.borrow().is_empty(), "nothing is sent without a press");

    point(&mut rt, &format!("{QUESTION}-send"));
    assert_named(&log.borrow(), Op::CoreAskClarify, "question.png");
}

/// A picture can say everything by itself, so the question goes without a
/// word, by the button and by Return, and its bubble holds no empty line.
#[test]
fn a_picture_alone_is_sent_as_a_question() {
    let dir = Folder::new();
    let (mut rt, _) = window(AskScene::Plain, true);
    let log = record(&mut rt, Failure::None);
    point(&mut rt, &format!("{QUESTION}-send"));
    assert!(log.borrow().is_empty(), "an empty box sends nothing");
    // A window of its own: two presses on one button at once are a double
    // click, whose second press never sends.
    for by_return in [false, true] {
        let (mut rt, id) = window(AskScene::Plain, true);
        let log = record(&mut rt, Failure::None);
        dropped(&mut rt, QUESTION, vec![dir.photo("alone.png")]);
        take(&mut rt, &id);
        assert!(log.borrow().is_empty(), "nothing is sent without a press");
        if by_return {
            point(&mut rt, QUESTION);
            physical_return(&mut rt);
            settle(&mut rt, 3);
        } else {
            point(&mut rt, &format!("{QUESTION}-send"));
        }
        assert_named(&log.borrow(), Op::CoreAskClarify, "alone.png");
        let calls = log.borrow();
        let [_, Call::Send(_, params)] = calls.as_slice() else {
            panic!("no send");
        };
        let params: Value = serde_json::from_slice(params).unwrap();
        assert_eq!(params["requestText"], "");
    }
}

#[test]
fn a_photo_preparing_for_one_send_never_holds_the_other() {
    // A question's photo being prepared doesn't hold the form's answers.
    let (mut rt, id) = window(AskScene::Form, true);
    let log = record(&mut rt, Failure::None);
    words(&mut rt, &parts::form_field(0), "The form's answer");
    let _question = hold_photo(&mut rt, &id, ASKED, "question.png");
    point(&mut rt, send::SEND_ANSWERS);
    assert!(
        matches!(log.borrow().as_slice(), [Call::Send(Op::CoreAskAnswer, _)]),
        "the answers go without the question's photo: {:?}",
        log.borrow()
    );

    // The answer's photo being prepared doesn't hold a question.
    let (mut rt, id) = window(AskScene::Form, true);
    let log = record(&mut rt, Failure::None);
    let _answer = hold_photo(&mut rt, &id, ANSWER, "form.png");
    words(&mut rt, QUESTION, "Can you check this?");
    point(&mut rt, &format!("{QUESTION}-send"));
    assert!(
        matches!(log.borrow().as_slice(), [Call::Send(Op::CoreAskClarify, _)]),
        "the question goes without the answer's photo: {:?}",
        log.borrow()
    );
    assert!(top_of(&rt, WAIT).is_none());
}

#[test]
fn form_answers_and_questions_send_photos_but_an_ask_that_takes_none_has_no_button() {
    let dir = Folder::new();
    let (mut form, id) = window(AskScene::Form, true);
    let log = record(&mut form, Failure::None);
    let attach = rect_of(&form, "form-photos").unwrap();
    click(&mut form, attach);
    assert!(form.file_dialog_multiple());
    form.resolve_file_dialog_files(Some(vec![dir.photo("form.png")]))
        .unwrap();
    picked(&mut form, &id, ANSWER, 1);
    point(&mut form, send::SEND_ANSWERS);
    // The pinned form requires values for some questions before sending.
    if log.borrow().is_empty() {
        let questions = match &*form.state.windows.first().dialog {
            Some(Dialog::Ask(opened)) => opened.taken.form.as_ref().unwrap().questions.clone(),
            _ => panic!("no form"),
        };
        form.update(move |s, _| {
            let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog else {
                return;
            };
            let mut answers = Vec::new();
            for (question, pick) in questions.iter().zip(&mut opened.picks) {
                if let Some(field) = field_name(question) {
                    let value = if matches!(question.kind, QuestionKind::Number { .. }) {
                        "3"
                    } else {
                        "The form's answer"
                    };
                    answers.push((field, value));
                }
                if let QuestionKind::Single(options) | QuestionKind::Multi(options) = &question.kind
                    && let Some(choice) = options.first()
                {
                    pick.choose(choice.id.clone());
                }
            }
            for (field, value) in answers {
                super::edit_field(s, &id, &field, |edit| edit.replace_text(value));
            }
        });
        super::answer_tests::physical_chord(&mut form);
        settle(&mut form, 3);
    }
    assert_named(&log.borrow(), Op::CoreAskAnswer, "form.png");

    let (mut question, id) = window(AskScene::Plain, true);
    let log = record(&mut question, Failure::None);
    words(&mut question, QUESTION, "Can you check this?");
    dropped(&mut question, QUESTION, vec![dir.photo("question.png")]);
    take(&mut question, &id);
    point(&mut question, &format!("{QUESTION}-send"));
    assert_named(&log.borrow(), Op::CoreAskClarify, "question.png");

    let (plain, _) = window(AskScene::Plain, false);
    assert!(labelled(&plain, "Attach photos to your answer").is_none());
    assert!(labelled(&plain, "Attach photos to your question").is_none());
}

fn assert_named(calls: &[Call], expected: Op, name: &str) {
    let [Call::Upload(file, None), Call::Send(op, params)] = calls else {
        panic!("expected upload then send: {calls:?}");
    };
    assert_eq!(op, &expected);
    assert_eq!(file, name);
    let params: Value = serde_json::from_slice(params).unwrap();
    assert_eq!(params["attachments"][0]["filename"], name);
}

#[test]
fn saving_an_ask_draft_restores_each_tray_without_sending_or_requiring_the_original() {
    let dir = Folder::new();
    let (mut rt, id) = window(AskScene::Plain, true);
    let config = dir.0.clone();
    rt.update(move |s, _| *s.drafts = DraftsFile::open(Some(&config)));
    words(&mut rt, OWN_WORDS, "Keep these words.");
    dropped(&mut rt, OWN_WORDS, vec![dir.photo("answer.png")]);
    take(&mut rt, &id);
    dropped(&mut rt, QUESTION, vec![dir.photo("clarification.png")]);
    take(&mut rt, &id);
    rt.update(|s, _| assert!(!crate::drafts::lost_by_closing(s)));
    drop(rt);
    let saved = std::fs::read_to_string(dir.0.join("drafts.json")).unwrap();
    assert!(saved.contains("Keep these words."));
    assert!(saved.contains("answer.png") && saved.contains("clarification.png"));
    assert!(saved.contains("sha256") && !saved.contains("iVBOR"));
    for file in ["answer.png", "clarification.png"] {
        std::fs::remove_file(dir.0.join(file)).unwrap();
    }
    let mut rt = window_of((1728., 1080.));
    let config = dir.0.clone();
    rt.update(move |s, _| *s.drafts = DraftsFile::open(Some(&config)));
    let calls = record(&mut rt, Failure::None);
    assert_eq!(open(&mut rt, AskScene::Plain, true), id);
    assert_eq!(names(&rt, &id, ANSWER), ["answer.png"]);
    assert_eq!(names(&rt, &id, ASKED), ["clarification.png"]);
    assert!(calls.borrow().is_empty());
    rt.update(|s, tx| {
        photos::remove(s, tx.window_key(), &id, ANSWER, 0);
        assert!(!crate::drafts::lost_by_closing(s));
    });
    let kept = DraftsFile::open(Some(&dir.0));
    assert!(kept.files(&ask_key(&id, ANSWER)).is_empty());
    assert_eq!(
        kept.files(&ask_key(&id, ASKED))[0].name(),
        "clarification.png"
    );
    assert!(calls.borrow().is_empty());
}

#[test]
fn a_missing_ask_photo_blocks_send_until_removed() {
    let dir = Folder::new();
    let (mut rt, id) = window(AskScene::Plain, true);
    rt.update(|s, _| *s.drafts = DraftsFile::open(Some(&dir.0)));
    words(&mut rt, OWN_WORDS, "Wait for the picture.");
    dropped(&mut rt, OWN_WORDS, vec![dir.photo("missing.png")]);
    take(&mut rt, &id);
    rt.update(|s, _| assert!(!crate::drafts::lost_by_closing(s)));
    drop(rt);
    let path = std::fs::read_dir(dir.0.join("drafts-files"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    std::fs::remove_file(path).unwrap();
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| *s.drafts = DraftsFile::open(Some(&dir.0)));
    assert_eq!(open(&mut rt, AskScene::Plain, true), id);
    let calls = record(&mut rt, Failure::None);
    assert!(
        labelled(
            &rt,
            &alfonso_core::panes::chat_files::remove_label("missing.png")
        )
        .is_some()
    );
    point(&mut rt, &format!("{OWN_WORDS}-send"));
    assert!(calls.borrow().is_empty());
    rt.update(|s, tx| photos::remove(s, tx.window_key(), &id, ANSWER, 0));
    settle(&mut rt, 3);
    point(&mut rt, &format!("{OWN_WORDS}-send"));
    wait_for(&mut rt, |_| !calls.borrow().is_empty());
    assert_eq!(calls.borrow().len(), 1);
}

#[test]
fn a_scripted_ask_can_stage_by_drop_but_opens_no_picker_uploads_nothing_and_sends_nothing() {
    let dir = Folder::new();
    let (mut rt, id) = window(AskScene::Plain, true);
    let log = record(&mut rt, Failure::None);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    point(&mut rt, &format!("{OWN_WORDS}-photos"));
    assert!(rt.file_dialog().is_none());
    words(&mut rt, OWN_WORDS, "Must not leave the window.");
    dropped(&mut rt, OWN_WORDS, vec![dir.photo("safe.png")]);
    take(&mut rt, &id);
    assert_eq!(names(&rt, &id, ANSWER), ["safe.png"]);
    point(&mut rt, &format!("{OWN_WORDS}-send"));
    physical_return(&mut rt);
    assert!(
        log.borrow().is_empty(),
        "script reached a wire call: {:?}",
        log.borrow()
    );
}

#[test]
fn an_ask_with_photos_staged_at_rest_requests_no_frame() {
    let dir = Folder::new();
    let (mut rt, id) = window(AskScene::Plain, true);
    dropped(&mut rt, OWN_WORDS, vec![dir.photo("still.png")]);
    take(&mut rt, &id);
    assert_eq!(names(&rt, &id, ANSWER), ["still.png"]);
    assert!(!rt.frame(1. / 60.), "an idle ask tray has no frame due");
}

#[test]
fn a_staged_photo_opens_in_the_reader_from_memory_even_after_the_original_is_gone() {
    let dir = Folder::new();
    let (mut rt, id) = window(AskScene::Plain, true);
    let picture = dir.photo("preview.png");
    dropped(&mut rt, OWN_WORDS, vec![picture.clone()]);
    take(&mut rt, &id);
    std::fs::remove_file(picture).unwrap();
    let tile = labelled(&rt, "Open preview.png").unwrap();
    click(&mut rt, tile);
    settle(&mut rt, 3);
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::Document(_))
    ));
    assert!(
        rect_of(&rt, "reader-image").is_some(),
        "the reader did not show the held bytes"
    );
    assert!(names(&rt, &id, ANSWER).contains(&"preview.png"));
}

fn layout(rt: &Runtime<App>) -> AskLayout {
    rt.state.panes.ask_dialog.layout
}

fn center(rt: &Runtime<App>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("no {key}"));
    assert!(w > 0. && h > 0., "{key} has no hit area");
    (x + w / 2., y + h / 2.)
}

fn drag(rt: &mut Runtime<App>, key: &str, dx: f32) {
    let (x, y) = center(rt, key);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + dx, y);
    rt.frame(0.);
    rt.pointer_up(x + dx, y);
    settle(rt, 2);
}

fn double_click(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = center(rt, key);
    rt.pointer_move(x, y);
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
    }
    settle(rt, 2);
}

#[test]
fn ask_edges_move_twice_the_pointer_delta_and_the_split_shares_columns_until_reset() {
    let (mut rt, _) = window(AskScene::Plain, false);
    drag(&mut rt, "ask-edge-right", 40.);
    assert_eq!(layout(&rt).width, Some(rules::WIDTH + 80.));
    drag(&mut rt, "ask-edge-left", -2500.);
    assert_eq!(layout(&rt).width, Some(rules::WIDEST));
    double_click(&mut rt, "ask-edge-left");
    assert_eq!(layout(&rt).width, None);
    drag(&mut rt, "ask-split", 75.);
    let expected = 0.5 - 75. / (rules::WIDTH - rules::SURFACE - rules::BETWEEN);
    assert!((layout(&rt).right_share() - expected).abs() < 0.001);
    double_click(&mut rt, "ask-split");
    assert_eq!(layout(&rt).right, None);
    drag(&mut rt, "ask-edge-right", -2500.);
    assert_eq!(layout(&rt).width, Some(rules::NARROWEST));
    assert!(rect_of(&rt, "ask-split").is_none());
}

fn key(rt: &mut Runtime<App>, key: Key, cmd: bool, alt: bool, shift: bool) {
    rt.key(KeyEvent {
        key,
        mods: Mods {
            cmd,
            alt,
            shift,
            ..Mods::default()
        },
    });
    settle(rt, 2);
}

#[test]
fn ask_resize_keys_work_in_a_focused_field_only_with_command_and_stack_at_cores_width() {
    let (mut rt, id) = window(AskScene::Plain, false);
    point(&mut rt, OWN_WORDS);
    key(&mut rt, Key::Command('='), true, false, false);
    assert_eq!(layout(&rt).width, Some(rules::WIDTH + rules::WIDTH_STEP));
    key(&mut rt, Key::Command('-'), true, false, false);
    assert_eq!(layout(&rt).width, Some(rules::WIDTH));
    key(&mut rt, Key::Left, true, true, false);
    assert_eq!(layout(&rt).right_share(), 0.5 + rules::SHARE_STEP);
    key(&mut rt, Key::Right, true, true, false);
    assert!((layout(&rt).right_share() - 0.5).abs() < 0.001);
    key(&mut rt, Key::Left, true, true, false);
    key(&mut rt, Key::Command('0'), true, false, false);
    assert_eq!(layout(&rt), AskLayout::default());
    assert!(rt.state.panes.ask_dialog.written(&id, ANSWER).is_empty());
    for symbol in ["=", "-", "0"] {
        key(&mut rt, Key::Text(symbol.into()), false, false, false);
    }
    for arrow in [Key::Left, Key::Right] {
        key(&mut rt, arrow, false, true, false);
    }
    assert_eq!(layout(&rt), AskLayout::default());
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ANSWER), "=-0");
    for _ in 0..3 {
        key(&mut rt, Key::Command('-'), true, false, false);
    }
    assert!(layout(&rt).width.unwrap_or(rules::WIDTH) < rules::TWO_COLUMNS);
    assert!(rect_of(&rt, "ask-split").is_none());
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ANSWER), "=-0");
}

#[test]
fn the_ask_dialog_writes_its_layout_at_drag_end_and_reopens_it() {
    let dir = Folder::new();
    let file = dir.0.join(rules::LAYOUT_FILE);
    let original = br#"{"width":1100.0,"right":0.6}"#;
    std::fs::create_dir_all(&dir.0).unwrap();
    std::fs::write(&file, original).unwrap();
    let (mut rt, _) = window(AskScene::Plain, false);
    rt.update(|s, _| s.panes.ask_dialog.load(Some(&dir.0)));
    settle(&mut rt, 2);
    assert_eq!(rect_of(&rt, SURFACE).unwrap()[2], 1100.);
    let (x, y) = center(&rt, "ask-edge-right");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 30., y);
    rt.frame(0.);
    assert_eq!(layout(&rt).width, Some(1160.));
    assert_eq!(std::fs::read(&file).unwrap(), original);
    rt.pointer_up(x + 30., y);
    settle(&mut rt, 2);
    let captured = std::fs::read(&file).unwrap();
    assert_eq!(
        serde_json::from_slice::<AskLayout>(&captured).unwrap(),
        layout(&rt)
    );
    key(&mut rt, Key::Left, true, true, false);
    let captured = std::fs::read(&file).unwrap();
    assert_eq!(
        serde_json::from_slice::<AskLayout>(&captured).unwrap(),
        layout(&rt)
    );

    let (mut again, _) = window(AskScene::Plain, false);
    again.update(|s, _| {
        s.panes.ask_dialog.load(Some(&dir.0));
        s.windows.first_mut().gate.look_only();
    });
    settle(&mut again, 2);
    assert_eq!(layout(&again), layout(&rt));
    key(&mut again, Key::Command('0'), true, false, false);
    assert_eq!(layout(&again), AskLayout::default());
    assert_eq!(std::fs::read(file).unwrap(), captured);
}

#[test]
fn right_clicking_an_ask_file_orders_the_commands_and_matches_the_row_shortcuts() {
    use crate::panes::document::outside::Action;
    use crate::screen_tests::menus::{labels, pick, secondary};
    use alfonso_core::panes::document::FileCommand;
    let commands = [
        (FileCommand::OpenIn, Some(('o', false, true))),
        (FileCommand::OpenInDefaultApp, Some(('o', false, false))),
        (FileCommand::ShowInFolder, None),
        (FileCommand::CopyPath, Some(('c', true, false))),
    ];
    let items: Vec<_> = commands
        .iter()
        .map(|(command, _)| {
            command.shortcut().map_or_else(
                || "Show in folder".to_string(),
                |key| format!("{}  {key}", command.label()),
            )
        })
        .collect();
    for ((command, shortcut), item) in commands.into_iter().zip(&items) {
        let make = || {
            let (mut rt, _) = window(AskScene::Files, false);
            rt.update(|s, _| s.documents.outside = Some(Vec::new()));
            rt
        };
        let mut pointer = make();
        let rect = rect_of(&pointer, "attachment-0").unwrap();
        secondary(&mut pointer, rect);
        assert_eq!(labels(&pointer), items);
        pick(&mut pointer, item);
        let expected = [Action::File(command, None)];
        assert_eq!(
            pointer.state.documents.outside.as_deref(),
            Some(expected.as_slice())
        );

        if let Some((letter, alt, shift)) = shortcut {
            let mut keyboard = make();
            keyboard.update(|_, tx| tx.focus("attachment-0", true));
            settle(&mut keyboard, 2);
            key(&mut keyboard, Key::Command(letter), true, alt, shift);
            assert_eq!(
                keyboard.state.documents.outside.as_deref(),
                Some(expected.as_slice())
            );
        }
    }
}
