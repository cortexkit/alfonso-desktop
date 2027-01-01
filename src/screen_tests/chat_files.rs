use super::*;
use alfonso_core::attachments;
use alfonso_core::wire::outbox::{Delivery, SendState, Upload};
use alfonso_core::wire::upload::Started;
use rune::{ClipboardContent, ClipboardImage};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

mod length;
mod local_pictures;

#[test]
fn a_timed_chat_refusal_wraps_without_clipping_or_losing_its_choices() {
    use crate::chat::scenes::{REFUSED_CHAT_ID, Refusal, pane_at, refusal};
    const LINE: &str =
        "Not sent: a service on this computer is starting or busy. Send again from 16:12";
    fn inside(inner: [f32; 4], outer: [f32; 4]) -> bool {
        let [x, y, w, h] = inner;
        let [a, b, c, d] = outer;
        x >= a - 0.5 && y >= b - 0.5 && x + w <= a + c + 0.5 && y + h <= b + d + 0.5
    }
    for (size, narrow) in [
        ((1400., 1000.), false),
        ((900., 700.), false),
        ((900., 700.), true),
    ] {
        let mut rt = window_of(size);
        rt.update(move |s, _| {
            s.windows.first_mut().gate.look_only();
            record_checks_and_sends(s);
            refusal(s, Refusal::Timed);
            if narrow {
                pane_at(s, 320.);
            }
        });
        settle(&mut rt, 4);
        let status = format!("sent-state-{REFUSED_CHAT_ID}");
        let discard = format!("sent-discard-{REFUSED_CHAT_ID}");
        let retry = format!("sent-retry-{REFUSED_CHAT_ID}");
        let column = at(&rt, &format!("user-{REFUSED_CHAT_ID}"));
        let pane = at(&rt, &pane_key(2));
        let elements = rt.elements();
        for key in [&status, &discard] {
            let e = elements
                .iter()
                .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .unwrap_or_else(|| panic!("missing {key} at {size:?}, narrow={narrow}"));
            assert!(
                inside(e.rect, pane) && inside(e.rect, column),
                "{key} outside {pane:?} or {column:?}: {:?}",
                e.rect
            );
            assert_eq!(
                e.visible, e.rect,
                "{key} is clipped at {size:?}, narrow={narrow}"
            );
        }
        let state = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(&status))
            .unwrap();
        assert_eq!(state.text.as_deref(), Some(LINE));
        assert!(
            elements
                .iter()
                .any(|e| e.key.as_deref() == Some("message-words-0")
                    && e.label.as_ref().is_some_and(|label| label.ends_with(LINE))),
            "the message's spoken label lost the status"
        );
        assert!(
            rect_of(&rt, &retry).is_none(),
            "Send again appeared before 16:12"
        );
        if narrow {
            assert!(
                state.rect[3] > 14.,
                "the longest real status did not wrap: {:?}",
                state.rect
            );
            let button = at(&rt, &discard);
            assert!(
                button[1] >= state.rect[1] + state.rect[3],
                "Discard must stand below the wrapped line"
            );
            assert!(
                (button[0] + button[2] - state.rect[0] - state.rect[2]).abs() < 1.,
                "the status and Discard have different right edges"
            );
        }

        // The newly available control can be pressed. The scripted window's
        // gate stays closed, so the press itself cannot send anything, and
        // a separate window the person uses shows the same click sends.
        rt.update(|s, _| ready_to_retry(s));
        settle(&mut rt, 3);
        let button = at(&rt, &retry);
        assert!(inside(button, pane));
        let _ = crate::gate::take_attempted();
        let before = rt.state.data.outbox.get(REFUSED_CHAT_ID);
        click(&mut rt, button);
        not_retried(&rt, before);
        let elements = rt.elements();
        let button_at = |key: &str, label: &str| {
            elements
                .iter()
                .position(|e| {
                    e.key.as_deref() == Some(key) && e.role == "button" && offers(e, label)
                })
                .expect("the choice has a spoken button role and label")
        };
        assert!(button_at(&retry, "Send again") < button_at(&discard, "Discard"));
        let button = at(&rt, &discard);
        click(&mut rt, button);
        assert!(
            rt.state.data.outbox.get(REFUSED_CHAT_ID).is_none(),
            "Discard could not be pressed"
        );

        let mut rt = window_of(size);
        rt.update(move |s, _| {
            record_checks_and_sends(s);
            refusal(s, Refusal::Timed);
            if narrow {
                pane_at(s, 320.);
            }
            ready_to_retry(s);
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        });
        settle(&mut rt, 4);
        let operation = refused_retry(&rt);
        let button = at(&rt, &retry);
        assert!(inside(button, at(&rt, &pane_key(2))));
        click(&mut rt, button);
        settle(&mut rt, 2);
        assert!(checks(&rt).asks.is_empty(), "the person's click asked");
        retried_once(&rt, operation);
    }
}

/// Has the window's computer checks go to a recorded connection on epoch
/// 8, and its chat sends to a list rather than a connection.
fn record_checks_and_sends(s: &mut App) {
    *s.data.link = alfonso_core::wire::Link::Connected {
        modules: 2,
        ready: 2,
    };
    s.data.sign_ins_transport_epoch = Some(8);
    s.screen_reader.recorded = Some(crate::source::screen_reader::Recorder::new(8));
    s.chat_sends = Some(Vec::new());
}

fn checks(rt: &Runtime<App>) -> &crate::source::screen_reader::Recorder {
    rt.state.screen_reader.recorded.as_ref().unwrap()
}

/// Ends the wait the refused sample message names, so Send again shows.
fn ready_to_retry(s: &mut App) {
    s.data
        .outbox
        .sent
        .iter_mut()
        .find(|sent| sent.id == crate::chat::scenes::REFUSED_CHAT_ID)
        .unwrap()
        .not_before = None;
}

/// What Send again on the refused sample message passes the gate with.
fn refused_retry(rt: &Runtime<App>) -> alfonso_core::gate::Operation {
    let sent = rt
        .state
        .data
        .outbox
        .get(crate::chat::scenes::REFUSED_CHAT_ID)
        .unwrap();
    alfonso_core::panes::chat_files::send_operation(&sent.session, &sent.text, &sent.files)
}

/// The refused sample message went again once, under its own id, with
/// `operation` through the gate.
fn retried_once(rt: &Runtime<App>, operation: alfonso_core::gate::Operation) {
    assert_eq!(
        rt.state.chat_send_operations,
        std::slice::from_ref(&operation)
    );
    assert_eq!(crate::gate::take_authorized(), [operation]);
    let sends = rt.state.chat_sends.as_ref().unwrap();
    assert_eq!(sends.len(), 1, "Send again did not go once");
    assert_eq!(sends[0].id, crate::chat::scenes::REFUSED_CHAT_ID);
}

/// A press on Send again changed nothing: no attempt at the gate, nothing
/// authorized, no computer check, nothing handed over, and the message as
/// it was (`before`).
fn not_retried(rt: &Runtime<App>, before: Option<alfonso_core::wire::outbox::Sent>) {
    assert!(
        crate::gate::take_attempted().is_empty(),
        "a scripted window offered the gate a send"
    );
    assert!(
        crate::gate::take_authorized().is_empty(),
        "a headless window authorized a send"
    );
    assert!(
        checks(rt).asks.is_empty(),
        "a scripted window asked the computer"
    );
    assert!(rt.state.chat_sends.as_ref().unwrap().is_empty());
    assert!(rt.state.chat_send_operations.is_empty());
    assert_eq!(
        rt.state
            .data
            .outbox
            .get(crate::chat::scenes::REFUSED_CHAT_ID),
        before
    );
}

/// Brings the chat ring of pane 2 to the control `target` with Arrow Up.
fn ring_to(rt: &mut Runtime<App>, agent: &str, target: &str) {
    let at = |rt: &Runtime<App>| {
        rt.state
            .chat_reader(crate::state::FIRST, 2, agent)
            .and_then(|chat| chat.ringed())
            .map(str::to_owned)
    };
    for _ in 0..12 {
        if at(rt).as_deref() == Some(target) {
            break;
        }
        press_key(rt, Key::Up);
    }
    assert_eq!(
        at(rt).as_deref(),
        Some(target),
        "Arrow Up never reached {target}"
    );
}

#[test]
fn the_chat_ring_reaches_and_acts_on_every_refusal_choice() {
    use crate::chat::items::Does;
    use crate::chat::scenes::{REFUSED_CHAT_ID, Refusal, refusal};
    let cases = [
        (Refusal::Passing, Does::TryAgain),
        (Refusal::Passing, Does::Discard),
        (Refusal::Timed, Does::Discard),
        (Refusal::Final, Does::Edit),
        (Refusal::Final, Does::Delete),
        // A refusal the app can't place is final, like one it knows.
        (Refusal::Unknown, Does::Edit),
        (Refusal::Unknown, Does::Delete),
    ];
    for (scene, action) in cases {
        let mut rt = window_of((900., 700.));
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        rt.update(move |s, tx| {
            s.windows.get_mut(tx.window_key()).gate.look_only();
            record_checks_and_sends(s);
            refusal(s, scene);
            tx.focus(pane_key(2), false);
        });
        settle(&mut rt, 4);
        let target = format!("sent-{}-{REFUSED_CHAT_ID}", action.key());
        ring_to(&mut rt, &agent, &target);
        let _ = crate::gate::take_attempted();
        let before = rt.state.data.outbox.get(REFUSED_CHAT_ID);
        press_key(&mut rt, Key::Enter);
        if action == Does::TryAgain {
            assert!(before.is_some());
            not_retried(&rt, before);
            ring_retries(&agent, &target);
        } else {
            assert!(
                rt.state.data.outbox.get(REFUSED_CHAT_ID).is_none(),
                "Return did not press {action:?}"
            );
            if action == Does::Edit {
                assert!(
                    rt.state
                        .composer(&agent)
                        .unwrap()
                        .draft
                        .text
                        .contains("Did the printer script")
                );
            }
        }
    }
}

/// Return on Send again in the ring of a window the person uses: from
/// their keyboard it goes at once; without a physical key it waits for
/// one computer check, then goes once.
fn ring_retries(agent: &str, target: &str) {
    use crate::chat::scenes::{Refusal, refusal};
    use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;
    for physical in [true, false] {
        let mut rt = window_of((900., 700.));
        rt.update(move |s, tx| {
            record_checks_and_sends(s);
            refusal(s, Refusal::Passing);
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            tx.focus(pane_key(2), false);
        });
        settle(&mut rt, 4);
        let operation = refused_retry(&rt);
        ring_to(&mut rt, agent, target);
        crate::gate::take_attempted();
        if physical {
            physical_return(&mut rt);
            settle(&mut rt, 2);
            assert!(checks(&rt).asks.is_empty(), "the person's Return asked");
            retried_once(&rt, operation);
            continue;
        }
        let before = rt
            .state
            .data
            .outbox
            .get(crate::chat::scenes::REFUSED_CHAT_ID);
        press_key(&mut rt, Key::Enter);
        let asks = &checks(&rt).asks;
        assert_eq!(asks.len(), 1, "a bare Return asked no check");
        assert_eq!(asks[0].summary, "Retry the selected chat message");
        assert!(!asks[0].reuse);
        not_retried_yet(&rt, before);
        let now = crate::gate::now(&rt.state);
        let recorded = rt.state.screen_reader.recorded.as_mut().unwrap();
        assert!(recorded.asks[0].answer(Outcome::Confirmed { window_ms: 0 }, now));
        settle(&mut rt, 4);
        assert_eq!(checks(&rt).admitted, [alfonso_core::gate::Press::Assistive]);
        retried_once(&rt, operation);
    }
}

/// A checked press waiting for its answer has changed nothing yet.
fn not_retried_yet(rt: &Runtime<App>, before: Option<alfonso_core::wire::outbox::Sent>) {
    assert!(crate::gate::take_attempted().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert!(checks(rt).admitted.is_empty());
    assert!(rt.state.chat_sends.as_ref().unwrap().is_empty());
    assert!(rt.state.chat_send_operations.is_empty());
    assert_eq!(
        rt.state
            .data
            .outbox
            .get(crate::chat::scenes::REFUSED_CHAT_ID),
        before
    );
}

pub(super) const SESSION: &str = "ses_chat_files";

pub(super) fn chat() -> (Runtime<App>, String) {
    let mut rt = window();
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let id = agent.clone();
    rt.update(move |s, _| {
        s.show_alone(id.clone());
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let row = serde_json::from_value(serde_json::json!({
            "agentId": id, "activity": "idle",
            "residence": { "harness": "broca", "session": SESSION, "state": "active" }
        }))
        .unwrap();
        s.data.residences.rows.insert(id, row);
        let key = ("broca".into(), SESSION.into());
        s.data
            .hold_chat_page(&key, &serde_json::json!({"messages": []}));
    });
    settle(&mut rt, 2);
    (rt, agent)
}

fn focus(rt: &mut Runtime<App>, agent: &str) {
    let label = format!("Message {}", rt.state.agent(agent).unwrap().name);
    let rect = labelled(rt, &label).expect("message field");
    click(rt, rect);
}

#[track_caller]
fn after_read(rt: &mut Runtime<App>, mut ready: impl FnMut(&App) -> bool) {
    let start = Instant::now();
    while !ready(&rt.state) && start.elapsed().as_secs() < 20 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        rt.frame(0.);
    }
    assert!(
        ready(&rt.state),
        "the background file work did not reach the window"
    );
    rt.frame(0.);
}

fn fixed(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path)
}

fn image() -> ClipboardImage {
    ClipboardImage::from_png(attachments::sample_png(40, 28)).unwrap()
}

fn names<'a>(s: &'a App, agent: &str) -> Vec<&'a str> {
    s.composer(agent)
        .unwrap()
        .files
        .staged
        .iter()
        .map(|file| file.name.as_str())
        .collect()
}

pub(super) fn stage(s: &mut App, agent: &str, name: &str) {
    s.composer_mut(agent)
        .unwrap()
        .files
        .staged
        .push(attachments::stage(name, b"the file".to_vec()).unwrap());
}

fn at(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rect_of(rt, key).unwrap_or_else(|| panic!("{key} isn't drawn"))
}

#[test]
fn a_stored_user_message_uses_the_palette_bubble_fill() {
    let (mut rt, _) = chat();
    rt.update(|s, _| {
        crate::chat::files::scene_chips(s, false);
    });
    rt.frame(0.);
    let bubble = rt
        .elements()
        .into_iter()
        .find(|node| node.key.as_deref() == Some("message-bubble") && !node.exiting)
        .expect("the stored person's bubble");
    assert_eq!(bubble.fill, rt.state.palette.bubble);
}

#[test]
fn attach_opens_the_multiple_picker_and_keeps_its_file_order() {
    let (mut rt, agent) = chat();
    let attach = labelled(&rt, "Attach files").unwrap();
    click(&mut rt, attach);
    assert!(rt.file_dialog_multiple());
    rt.resolve_file_dialog_files(Some(vec![fixed("STRUCTURE.md"), fixed("ARCHITECTURE.md")]))
        .unwrap();
    after_read(&mut rt, |s| names(s, &agent).len() == 2);
    assert_eq!(
        names(&rt.state, &agent),
        ["STRUCTURE.md", "ARCHITECTURE.md"]
    );
    assert!(at(&rt, "staged-0")[0] < at(&rt, "staged-1")[0]);
}

/// ⌘⇧A, or Ctrl+Shift+A off macOS, as the system reports it.
#[test]
fn the_shortcut_that_the_paperclip_names_opens_the_picker_from_the_box_and_the_chat() {
    let mac = cfg!(target_os = "macos");
    let chord = KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            shift: true,
            ctrl: !mac,
            logo: mac,
            alt: false,
        },
    };
    for in_box in [true, false] {
        let (mut rt, agent) = chat();
        focus(&mut rt, &agent);
        if !in_box {
            press_key(&mut rt, Key::Escape);
        }
        assert!(rt.file_dialog().is_none());
        rt.key(chord.clone());
        rt.frame(0.);
        assert!(rt.file_dialog_multiple(), "in the box: {in_box}");
    }
    let (rt, _) = chat();
    let mut elements = rt.elements().into_iter();
    let paperclip = elements.find(|it| it.label.as_deref() == Some("Attach files"));
    let keys = if mac { "⌘⇧A" } else { "Ctrl+Shift+A" };
    assert_eq!(
        paperclip.expect("the paperclip").help,
        Some(format!("Attach files ({keys})"))
    );
}

/// A chat whose Fonso can be sent to, with these files dropped on its box while
/// nothing is read of any file.
fn dropped(files: &[&str]) -> (Runtime<App>, String) {
    let (mut rt, agent) = chat();
    rt.update(|s, _| {
        s.chat_sends = Some(Vec::new());
        s.chat_files.hold_work_back();
    });
    focus(&mut rt, &agent);
    let field = at(&rt, "prompt-words");
    let point = Some((field[0] + 30., field[1] + 18.));
    let files: Vec<PathBuf> = files.iter().map(|file| fixed(file)).collect();
    rt.drag_files(files.clone(), point);
    rt.frame(0.);
    rt.drop_files(files, point);
    settle(&mut rt, 3);
    (rt, agent)
}

/// Ends the piece of work at `at` of those held back.
fn work_ends(rt: &mut Runtime<App>, at: usize) {
    rt.state.chat_files.do_held_back(at);
    settle(rt, 3);
}

fn square_of(rt: &Runtime<App>, file: &str) -> Option<[f32; 4]> {
    labelled(rt, &format!("Remove {file}"))
}

fn sends(rt: &Runtime<App>) -> &[alfonso_core::wire::outbox::Sent] {
    rt.state.chat_sends.as_ref().unwrap()
}

#[test]
fn a_message_waits_for_a_file_that_is_still_being_read() {
    let (mut rt, agent) = dropped(&["STRUCTURE.md"]);
    assert!(square_of(&rt, "STRUCTURE.md").is_some(), "nothing shows it");
    focus(&mut rt, &agent);
    press_text(&mut rt, "Read this");
    physical_return(&mut rt);
    settle(&mut rt, 2);
    assert!(sends(&rt).is_empty(), "the message went without the file");
    let words = |rt: &Runtime<App>| rt.state.composer(&agent).unwrap().draft.text.clone();
    assert_eq!(words(&rt), "Read this");
    let says = |rt: &Runtime<App>| {
        let named = ["Send", "Waiting for a file"].map(|label| super::is_named(rt, label));
        assert_ne!(named[0], named[1], "Send has one name");
        named[1]
    };
    assert!(says(&rt), "Send doesn't say why it does nothing");

    work_ends(&mut rt, 0);
    assert!(says(&rt), "it isn't prepared yet");
    assert!(names(&rt.state, &agent).is_empty(), "it isn't prepared yet");
    assert!(square_of(&rt, "STRUCTURE.md").is_some());
    work_ends(&mut rt, 0);
    assert_eq!(names(&rt.state, &agent), ["STRUCTURE.md"]);
    assert!(!says(&rt), "the file is ready");
    physical_return(&mut rt);
    settle(&mut rt, 2);
    let [sent] = sends(&rt) else {
        panic!("one message goes");
    };
    assert_eq!(sent.files[0].name, "STRUCTURE.md");
    assert_eq!(words(&rt), "");
}

/// A read from a folder that doesn't answer never ends. Its square goes by its
/// button or by Backspace, the message goes, and nothing comes after it.
#[test]
fn a_file_taken_out_while_it_is_read_lets_the_message_go_and_never_comes() {
    let (mut rt, agent) = dropped(&["STRUCTURE.md", "ARCHITECTURE.md"]);
    let remove = square_of(&rt, "STRUCTURE.md").unwrap();
    click(&mut rt, remove);
    settle(&mut rt, 2);
    assert!(square_of(&rt, "STRUCTURE.md").is_none());
    assert!(square_of(&rt, "ARCHITECTURE.md").is_some());
    focus(&mut rt, &agent);
    press_key(&mut rt, Key::Backspace);
    settle(&mut rt, 2);
    assert!(square_of(&rt, "ARCHITECTURE.md").is_none());

    press_text(&mut rt, "Never mind the files");
    physical_return(&mut rt);
    settle(&mut rt, 2);
    let [sent] = sends(&rt) else {
        panic!("one message goes");
    };
    assert!(sent.files.is_empty());

    for _ in 0..2 {
        work_ends(&mut rt, 0);
    }
    assert_eq!(
        rt.state.chat_files.held_back(),
        0,
        "it is prepared after all"
    );
    let files = &rt.state.composer(&agent).unwrap().files;
    assert!(files.staged.is_empty() && files.preparing() == 0);
    assert_eq!(files.note, None);
}

#[test]
fn a_file_waits_no_longer_for_one_that_was_taken_out() {
    let (mut rt, agent) = dropped(&["STRUCTURE.md", "ARCHITECTURE.md"]);
    work_ends(&mut rt, 1);
    let remove = square_of(&rt, "STRUCTURE.md").expect("it is still read");
    assert!(square_of(&rt, "ARCHITECTURE.md").is_some());
    click(&mut rt, remove);
    settle(&mut rt, 2);
    work_ends(&mut rt, 1);
    assert_eq!(names(&rt.state, &agent), ["ARCHITECTURE.md"]);
    assert!(rt.state.composer(&agent).unwrap().files.can_send(false));
}

#[test]
fn a_file_goes_to_the_box_it_was_dropped_on_whoever_is_shown_by_then() {
    let (mut rt, agent) = dropped(&["STRUCTURE.md"]);
    let other = crate::rail::order(&rt.state.model, None)[1].id.clone();
    let shown = other.clone();
    rt.update(|s, _| s.show_alone(shown));
    settle(&mut rt, 2);
    assert!(square_of(&rt, "STRUCTURE.md").is_none());
    for _ in 0..2 {
        work_ends(&mut rt, 0);
    }
    assert!(square_of(&rt, "STRUCTURE.md").is_none());
    let others = rt.state.composer(&other).map(|chat| &chat.files);
    assert!(others.is_none_or(|files| files.staged.is_empty() && files.preparing() == 0));
    assert_eq!(names(&rt.state, &agent), ["STRUCTURE.md"]);
    let back = agent.clone();
    rt.update(|s, _| s.show_alone(back));
    settle(&mut rt, 2);
    assert!(rect_of(&rt, "staged-0").is_some());
}

#[test]
fn a_script_driven_chat_opens_no_picker() {
    let (mut rt, _) = chat();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let attach = labelled(&rt, "Attach files").unwrap();
    click(&mut rt, attach);
    assert!(rt.file_dialog().is_none());
}

#[test]
fn chat_removal_undo_restores_a_pasted_picture_after_its_remove_button_and_sends_it() {
    let (mut rt, agent) = chat();
    rt.update(|s, _| s.chat_sends = Some(Vec::new()));
    focus(&mut rt, &agent);
    rt.paste_content(ClipboardContent::new("").with_image(image()));
    after_read(&mut rt, |s| names(s, &agent).len() == 1);
    let photo = rt.state.composer(&agent).unwrap().files.staged[0].clone();
    let remove = square_of(&rt, &photo.name).unwrap();
    click(&mut rt, remove);
    assert!(names(&rt.state, &agent).is_empty());

    undo_key(&mut rt, false);
    assert_eq!(names(&rt.state, &agent), [photo.name.as_str()]);
    assert!(rect_of(&rt, "open-staged-0").is_some());
    press_text(&mut rt, "Look at this");
    physical_return(&mut rt);
    assert_eq!(sends(&rt).len(), 1);
    assert_eq!(sends(&rt)[0].text, "Look at this");
    assert_eq!(sends(&rt)[0].files[0].name, photo.name);
}

pub(super) fn undo_key(rt: &mut Runtime<App>, redo: bool) {
    let mut key = crate::test_support::shortcut('z');
    key.mods.shift = redo;
    rt.key(key);
    settle(rt, 2);
}

#[test]
fn chat_removal_undo_restores_two_files_in_place_after_backspace() {
    let (mut rt, agent) = chat();
    let id = agent.clone();
    rt.update(move |s, _| {
        for name in ["one.txt", "two.txt", "three.txt"] {
            stage(s, &id, name);
        }
    });
    settle(&mut rt, 2);
    let middle = square_of(&rt, "two.txt").unwrap();
    click(&mut rt, middle);
    press_key(&mut rt, Key::Backspace);
    assert_eq!(names(&rt.state, &agent), ["one.txt"]);
    undo_key(&mut rt, false);
    assert_eq!(names(&rt.state, &agent), ["one.txt", "three.txt"]);
    undo_key(&mut rt, false);
    assert_eq!(
        names(&rt.state, &agent),
        ["one.txt", "two.txt", "three.txt"]
    );
    undo_key(&mut rt, true);
    assert_eq!(names(&rt.state, &agent), ["one.txt", "three.txt"]);
    if cfg!(target_os = "macos") {
        undo_key(&mut rt, true);
    } else {
        rt.key(crate::test_support::shortcut('y'));
        settle(&mut rt, 2);
    }
    assert_eq!(names(&rt.state, &agent), ["one.txt"]);
}

#[test]
fn chat_removal_undo_alternates_with_native_typing_history() {
    let (mut rt, agent) = chat();
    let id = agent.clone();
    rt.update(move |s, _| stage(s, &id, "one.txt"));
    focus(&mut rt, &agent);
    press_text(&mut rt, "before");
    let remove = square_of(&rt, "one.txt").unwrap();
    click(&mut rt, remove);
    press_text(&mut rt, " after");
    let words = |rt: &Runtime<App>| rt.state.composer(&agent).unwrap().draft.text.clone();
    assert_eq!(words(&rt), "before after");
    undo_key(&mut rt, false);
    assert_eq!(words(&rt), "before");
    assert!(names(&rt.state, &agent).is_empty());
    undo_key(&mut rt, false);
    assert_eq!(words(&rt), "before");
    assert_eq!(names(&rt.state, &agent), ["one.txt"]);
    undo_key(&mut rt, false);
    assert_eq!(words(&rt), "");
    assert_eq!(names(&rt.state, &agent), ["one.txt"]);
    undo_key(&mut rt, true);
    assert_eq!(words(&rt), "before");
    assert_eq!(names(&rt.state, &agent), ["one.txt"]);
    undo_key(&mut rt, true);
    assert_eq!(words(&rt), "before");
    assert!(names(&rt.state, &agent).is_empty());
    undo_key(&mut rt, true);
    assert_eq!(words(&rt), "before after");
}

#[test]
fn chat_removal_undo_reads_the_path_again_instead_of_accepting_the_old_result() {
    let (mut rt, agent) = dropped(&["STRUCTURE.md"]);
    let remove = square_of(&rt, "STRUCTURE.md").unwrap();
    click(&mut rt, remove);
    undo_key(&mut rt, false);
    assert!(square_of(&rt, "STRUCTURE.md").is_some());
    work_ends(&mut rt, 0);
    assert!(
        names(&rt.state, &agent).is_empty(),
        "the removed file's read finished late"
    );
    work_ends(&mut rt, 0);
    after_read(&mut rt, |s| names(s, &agent) == ["STRUCTURE.md"]);
    undo_key(&mut rt, true);
    assert!(names(&rt.state, &agent).is_empty());
}

#[test]
fn chat_removal_undo_prepares_an_unfinished_paste_from_its_original_bytes() {
    let (mut rt, agent) = chat();
    rt.update(|s, _| s.chat_files.hold_work_back());
    focus(&mut rt, &agent);
    rt.paste_content(ClipboardContent::new("").with_image(image()));
    settle(&mut rt, 2);
    let remove = square_of(&rt, "Pasted image.png").unwrap();
    click(&mut rt, remove);
    undo_key(&mut rt, false);
    assert!(square_of(&rt, "Pasted image.png").is_some());
    work_ends(&mut rt, 0);
    assert!(names(&rt.state, &agent).is_empty());
    work_ends(&mut rt, 0);
    after_read(&mut rt, |s| names(s, &agent) == ["Pasted image.png"]);
    assert!(rect_of(&rt, "open-staged-0").is_some());
}

#[test]
fn chat_removal_undo_keeps_a_refused_restore_until_there_is_room() {
    let (mut rt, agent) = chat();
    let key = rt.state.data.chat_of(&agent).unwrap();
    rt.update(move |s, _| {
        s.data.chat_says(
            &key,
            serde_json::json!({"attachments": {"maxFiles": 4, "maxImages": 1}}),
        );
    });
    focus(&mut rt, &agent);
    let paste = || ClipboardContent::new("").with_image(image());
    rt.paste_content(paste());
    after_read(&mut rt, |s| names(s, &agent).len() == 1);
    let original = rt.state.composer(&agent).unwrap().files.staged[0]
        .bytes
        .clone();
    press_key(&mut rt, Key::Backspace);
    rt.paste_content(paste());
    after_read(&mut rt, |s| names(s, &agent).len() == 1);
    undo_key(&mut rt, false);
    assert!(top_of(&rt, "A message carries up to 1 images, so 1 was left out.").is_some());
    assert!(!Arc::ptr_eq(
        &original,
        &rt.state.composer(&agent).unwrap().files.staged[0].bytes
    ));
    // The limit can change independently of the person's undo history.
    let key = rt.state.data.chat_of(&agent).unwrap();
    rt.update(move |s, _| {
        s.data.chat_says(
            &key,
            serde_json::json!({"attachments": {"maxFiles": 4, "maxImages": 2}}),
        );
    });
    undo_key(&mut rt, false);
    let files = &rt.state.composer(&agent).unwrap().files.staged;
    assert_eq!(files.len(), 2);
    assert!(Arc::ptr_eq(&original, &files[0].bytes));
}

#[test]
fn a_pasted_picture_is_a_tile_and_a_paste_with_text_stays_text() {
    let (mut rt, agent) = chat();
    focus(&mut rt, &agent);
    rt.paste_content(ClipboardContent::new("").with_image(image()));
    after_read(&mut rt, |s| names(s, &agent).len() == 1);
    assert_eq!(names(&rt.state, &agent), ["Pasted image.png"]);
    assert!(rt.state.composer(&agent).unwrap().draft.text.is_empty());
    assert!(rect_of(&rt, "staged-0").is_some());
    rt.paste_content(ClipboardContent::new("one "));
    rt.paste_content(ClipboardContent::new("two").with_image(image()));
    settle(&mut rt, 2);
    assert_eq!(rt.state.composer(&agent).unwrap().draft.text, "one two");
    assert_eq!(names(&rt.state, &agent).len(), 1);
}

fn types(rt: &mut Runtime<App>, agent: &str, types: &[&str]) {
    let key = rt.state.data.chat_of(agent).unwrap();
    let page = serde_json::json!({
        "messages": [], "acceptsAttachments": !types.is_empty(), "acceptedMimeTypes": types,
    });
    rt.update(move |s, _| s.data.hold_chat_page(&key, &page));
}

/// The chat pane a file is dragged over in the first window's message box.
fn file_over(rt: &Runtime<App>, agent: &str) -> Option<u64> {
    rt.state
        .chat_editor(crate::state::FIRST, agent)
        .and_then(|chat| chat.file_over)
}

#[test]
fn a_drop_stages_allowed_files_and_an_unaccepted_file_becomes_a_path_here() {
    let (mut rt, agent) = chat();
    focus(&mut rt, &agent);
    let field = at(&rt, "prompt-words");
    let point = Some((field[0] + 30., field[1] + 18.));
    let document = fixed("STRUCTURE.md");
    rt.drag_files(vec![document.clone()], point);
    rt.frame(0.);
    assert!(file_over(&rt, &agent).is_some());
    rt.drop_files(vec![document.clone()], point);
    after_read(&mut rt, |s| names(s, &agent).len() == 1);
    assert_eq!(names(&rt.state, &agent), ["STRUCTURE.md"]);
    assert!(file_over(&rt, &agent).is_none());
    types(&mut rt, &agent, &["image/png"]);
    rt.drop_files(vec![document.clone()], point);
    after_read(&mut rt, |s| {
        s.composer(&agent)
            .unwrap()
            .draft
            .text
            .contains("STRUCTURE.md")
    });
    assert_eq!(names(&rt.state, &agent).len(), 1);
}

#[test]
fn document_budget_refuses_the_second_file_but_keeps_send_ready() {
    use alfonso_core::wire::catalog;

    let (mut rt, agent) = chat();
    let key = rt.state.data.chat_of(&agent).unwrap();
    rt.update(move |s, _| {
        s.windows.first_mut().gate.look_only();
        let model = catalog::key("openai", "gpt-6.2-sol");
        s.data.hold_chat_page(&key, &budget_chat());
        let budget =
            br#"{"models":{"openai/gpt-6.2-sol":{"limit.document_bytes_per_request":400}}}"#;
        let reply = catalog::limits(budget, &model);
        s.data.catalog.read(model, reply, Instant::now());
    });
    focus(&mut rt, &agent);
    let drop = |rt: &mut Runtime<App>, name| {
        let field = at(rt, "prompt-words");
        rt.drop_files(vec![fixed(name)], Some((field[0] + 30., field[1] + 18.)));
    };
    drop(
        &mut rt,
        "fixtures/document-budget-v1/anthropic-claude-opus-5-5.json",
    );
    after_read(&mut rt, |s| names(s, &agent).len() == 1);
    drop(
        &mut rt,
        "fixtures/document-budget-v1/openai-gpt-5.4-mini.json",
    );
    after_read(&mut rt, |s| {
        let files = &s.composer(&agent).unwrap().files;
        files.note.is_some() || files.staged.len() == 2
    });
    let reason = "These files are more than GPT-6.2 Sol can take in one message (400 B together). Send them in separate messages.";
    assert!(
        top_of(&rt, reason).is_some(),
        "the budget notice is not drawn"
    );
    assert_eq!(names(&rt.state, &agent), ["anthropic-claude-opus-5-5.json"]);
    assert!(rect_of(&rt, "staged-0").is_some());
    assert!(rect_of(&rt, "staged-1").is_none());
    let send = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("send") && !e.exiting)
        .expect("the Send button is still drawn");
    assert_eq!(send.fill, rt.state.palette.main_fill, "Send is not ready");
}

#[test]
fn a_running_chat_refuses_a_file_over_the_hosts_combined_budget() {
    let (mut rt, agent) = chat();
    let key = rt.state.data.chat_of(&agent).unwrap();
    rt.update(move |s, _| {
        s.windows.first_mut().gate.look_only();
        s.data.hold_chat_page(&key, &budget_chat());
        let limits = serde_json::json!({"maxFiles": 4, "maxImages": 4, "filesBytes": 100});
        s.data
            .chat_says(&key, serde_json::json!({"attachments": limits}));
    });
    focus(&mut rt, &agent);
    let field = at(&rt, "prompt-words");
    rt.drop_files(
        vec![fixed(
            "fixtures/document-budget-v1/openai-gpt-5.4-mini.json",
        )],
        Some((field[0] + 30., field[1] + 18.)),
    );
    after_read(&mut rt, |s| {
        let files = &s.composer(&agent).unwrap().files;
        files.note.is_some() || !files.staged.is_empty()
    });
    assert!(names(&rt.state, &agent).is_empty());
    assert!(top_of(&rt, "These files are more than GPT-6.2 Sol can take in one message (100 B together). Send them in separate messages.").is_some());
}

fn budget_chat() -> serde_json::Value {
    serde_json::json!({
        "messages": [], "model": {"provider": "openai", "model": "gpt-6.2-sol"},
    })
}

#[test]
fn staged_and_preparing_images_together_hit_the_host_count() {
    let (mut rt, agent) = chat();
    let key = rt.state.data.chat_of(&agent).unwrap();
    rt.update(move |s, _| {
        let limits = serde_json::json!({"maxFiles": 4, "maxImages": 2});
        s.data
            .chat_says(&key, serde_json::json!({"attachments": limits}));
    });
    focus(&mut rt, &agent);
    let paste = || ClipboardContent::new("").with_image(image());
    rt.paste_content(paste());
    after_read(&mut rt, |s| names(s, &agent).len() == 1);
    rt.paste_content(paste());
    // Both pastes are pending in one Rune frame, before it can take results
    // back from the first preparation.
    rt.paste_content(paste());
    rt.frame(0.);
    let reason = "A message carries up to 2 images, so 1 was left out.";
    after_read(&mut rt, |s| {
        s.composer(&agent).unwrap().files.preparing() == 0
    });
    assert_eq!(names(&rt.state, &agent).len(), 2);
    assert!(top_of(&rt, reason).is_some());
}

#[test]
fn take_out_button_and_fresh_empty_backspace_remove_files_and_clear_the_note() {
    let (mut rt, agent) = chat();
    let id = agent.clone();
    rt.update(move |s, _| {
        stage(s, &id, "one.txt");
        stage(s, &id, "two.txt");
        s.composer_mut(&id).unwrap().files.note = Some("A file was left out.".into());
    });
    settle(&mut rt, 2);
    let remove = labelled(&rt, "Remove one.txt").unwrap();
    click(&mut rt, remove);
    assert_eq!(names(&rt.state, &agent), ["two.txt"]);
    assert!(top_of(&rt, "A file was left out.").is_none());
    focus(&mut rt, &agent);
    press_text(&mut rt, "x");
    press_key(&mut rt, Key::Backspace);
    assert!(rt.state.composer(&agent).unwrap().draft.text.is_empty());
    assert_eq!(names(&rt.state, &agent), ["two.txt"]);
    rt.repeat_key(KeyEvent {
        key: Key::Backspace,
        mods: Mods::default(),
    });
    rt.frame(0.);
    assert_eq!(names(&rt.state, &agent), ["two.txt"]);
    press_key(&mut rt, Key::Backspace);
    assert_eq!(names(&rt.state, &agent), ["two.txt"]);
    press_key(&mut rt, Key::Backspace);
    assert!(names(&rt.state, &agent).is_empty());
}

fn ready_to_send() -> (Runtime<App>, String) {
    let (mut rt, agent) = chat();
    let id = agent.clone();
    rt.update(move |s, _| {
        s.chat_sends = Some(Vec::new());
        stage(s, &id, "one.txt");
        stage(s, &id, "two.txt");
        s.chat_draft(crate::state::FIRST, &id).insert("Read these");
    });
    settle(&mut rt, 2);
    (rt, agent)
}

fn send(rt: &mut Runtime<App>) {
    let send = at(rt, "send");
    click(rt, send);
}

#[test]
fn one_press_hands_over_all_the_files_and_another_while_sending_does_nothing() {
    let (mut rt, agent) = ready_to_send();
    send(&mut rt);
    assert_eq!(rt.state.chat_sends.as_ref().unwrap().len(), 1);
    let sent = &rt.state.chat_sends.as_ref().unwrap()[0];
    assert!(!sent.id.is_empty());
    assert_eq!(sent.state, SendState::Sending);
    assert_eq!(
        sent.files
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>(),
        ["one.txt", "two.txt"]
    );
    assert_eq!(rt.state.chat_send_operations[0].target, SESSION);
    assert_eq!(
        rt.state.chat_send_operations[0].choice,
        "Read these\n[one.txt]\n[two.txt]"
    );
    // While its files are on their way, nothing under the message says so, so
    // that nothing moves when they have arrived.
    assert!(top_of(&rt, "Sending…").is_none());
    assert!(names(&rt.state, &agent).is_empty());
    focus(&mut rt, &agent);
    physical_return(&mut rt);
    assert_eq!(
        rt.state.chat_sends.as_ref().unwrap().len(),
        1,
        "a second press handed another send to the source"
    );
}

pub(super) fn reply(rt: &mut Runtime<App>, state: SendState, uploads: Vec<Upload>) -> String {
    let id = rt.state.chat_sends.as_ref().unwrap()[0].id.clone();
    let sent = id.clone();
    rt.update(move |s, _| {
        s.data.outbox.apply_delivery(
            &sent,
            Delivery {
                state,
                refusal: None,
                uploads,
                id: sent.clone(),
                renew: false,
                holder_changed: false,
                unreachable: false,
                for_now: None,
                wait: None,
            },
        );
    });
    settle(rt, 2);
    id
}

#[test]
fn a_count_refusal_restores_the_words_and_files_ahead_of_the_current_draft() {
    let (mut rt, agent) = ready_to_send();
    send(&mut rt);
    let id = agent.clone();
    rt.update(move |s, _| {
        s.chat_draft(crate::state::FIRST, &id).insert("Also read");
        stage(s, &id, "later.txt");
    });
    reply(
        &mut rt,
        SendState::TooManyFiles("Remove some files".into()),
        vec![Upload::NotDone; 2],
    );
    assert_eq!(
        rt.state.composer(&agent).unwrap().draft.text,
        "Read these\n\nAlso read"
    );
    assert_eq!(
        names(&rt.state, &agent),
        ["one.txt", "two.txt", "later.txt"]
    );
    assert!(top_of(&rt, "Remove some files").is_some());
    assert!(rt.state.data.outbox.sent.is_empty());
    assert_eq!(rt.state.chat_sends.as_ref().unwrap().len(), 1);
}

#[test]
fn a_combined_size_refusal_restores_the_message_with_the_hosts_budget_line() {
    use subc_client_rs::CallError;

    let (mut rt, agent) = ready_to_send();
    let key = rt.state.data.chat_of(&agent).unwrap();
    rt.update(move |s, _| s.data.hold_chat_page(&key, &budget_chat()));
    send(&mut rt);
    let id = agent.clone();
    rt.update(move |s, _| {
        s.chat_draft(crate::state::FIRST, &id).insert("Also read");
        stage(s, &id, "later.txt");
        let refused = serde_json::from_slice(include_bytes!(
            "../../fixtures/phone-attachments-v3/refusal-files_too_large.json"
        ))
        .unwrap();
        let sent = &s.chat_sends.as_ref().unwrap()[0];
        let id = sent.id.clone();
        let delivery = sent.recorded_delivery(Err(CallError::Module(refused)));
        s.data.outbox.apply_delivery(&id, delivery);
    });
    after_read(&mut rt, |s| s.data.outbox.sent.is_empty());
    assert_eq!(
        rt.state.composer(&agent).unwrap().draft.text,
        "Read these\n\nAlso read"
    );
    assert_eq!(
        names(&rt.state, &agent),
        ["one.txt", "two.txt", "later.txt"]
    );
    assert!(top_of(&rt, "These files are more than GPT-6.2 Sol can take in one message (50 MB together). Send them in separate messages.").is_some());
    assert_eq!(rt.state.chat_sends.as_ref().unwrap().len(), 1);
}

/// A message whose upload couldn't get through for now keeps its files and
/// waits; it goes again by itself under the same id, resuming its uploads
/// where they stopped, so a file Occipital already holds is never sent
/// again.
#[test]
fn a_message_whose_upload_waits_goes_again_by_itself_resuming_its_uploads() {
    let (mut rt, agent) = ready_to_send();
    send(&mut rt);
    let uploads = vec![
        Upload::Done("/project/one.txt".into()),
        Upload::Begun(Started {
            id: "second-file".into(),
            chunk: 512,
            prompt: None,
            checks_folder_until: None,
            refused: None,
        }),
    ];
    let id = reply(
        &mut rt,
        SendState::TryLater("the files could not be uploaded".into()),
        uploads.clone(),
    );
    assert!(names(&rt.state, &agent).is_empty());
    assert_eq!(rt.state.chat_sends.as_ref().unwrap().len(), 1);
    for _ in 0..6 {
        rt.frame(1.);
    }
    let attempts = rt.state.chat_sends.as_ref().unwrap();
    assert_eq!(attempts.len(), 2, "the waiting message didn't go again");
    assert_eq!(attempts[1].id, id, "it went again under a new id");
    assert_eq!(
        attempts[1].uploads_for_test(),
        uploads,
        "its uploads didn't resume where they stopped"
    );
    assert!(top_of(&rt, "Waiting for Chat Views").is_some());
}

/// A message refused for ten minutes stops waiting without a press or a new
/// answer: the window says it wasn't sent, tries it no more, and Send again
/// sends it under the same id.
#[test]
fn a_message_refused_for_ten_minutes_reads_as_not_sent_and_waits_for_a_press() {
    let (mut rt, _) = ready_to_send();
    send(&mut rt);
    let id = rt.state.chat_sends.as_ref().unwrap()[0].id.clone();
    let refused = id.clone();
    rt.update(move |s, _| {
        let delivery = Delivery {
            state: SendState::TryLater("a service on this computer is starting or busy".into()),
            refusal: None,
            uploads: Vec::new(),
            id: refused.clone(),
            renew: false,
            holder_changed: false,
            unreachable: false,
            for_now: Some(alfonso_core::wire::outbox::ForNow::default()),
            wait: None,
        };
        // Refused at the start of 1970, so its ten minutes are over.
        s.data.outbox.apply_delivery_at(&refused, delivery, 0);
    });
    settle(&mut rt, 2);
    assert!(
        top_of(
            &rt,
            "Not sent: a service on this computer is starting or busy"
        )
        .is_some()
    );
    for _ in 0..40 {
        rt.frame(1.);
    }
    assert_eq!(
        rt.state.chat_sends.as_ref().unwrap().len(),
        1,
        "it was tried again after the end"
    );
    let again = at(&rt, &format!("sent-retry-{id}"));
    click(&mut rt, again);
    let attempts = rt.state.chat_sends.as_ref().unwrap();
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[1].id, id);
}

#[test]
fn try_again_after_no_answer_hands_over_the_same_id_uploads_and_bytes() {
    let (mut rt, agent) = ready_to_send();
    send(&mut rt);
    let uploads = vec![
        Upload::Done("/project/one.txt".into()),
        Upload::Begun(Started {
            id: "second-file".into(),
            chunk: 512,
            prompt: None,
            checks_folder_until: None,
            refused: None,
        }),
    ];
    let id = reply(
        &mut rt,
        SendState::Unknown("no answer came back".into()),
        uploads.clone(),
    );
    assert!(top_of(&rt, alfonso_core::wire::unsent::MAY_NOT_HAVE_ARRIVED).is_some());
    assert!(top_of(&rt, alfonso_core::wire::unsent::POSTS_TWICE).is_some());
    assert!(names(&rt.state, &agent).is_empty());
    assert_eq!(
        rt.state.chat_sends.as_ref().unwrap().len(),
        1,
        "an uncertain message retried without a press"
    );
    let retry = at(&rt, &format!("sent-retry-{id}"));
    click(&mut rt, retry);
    let attempts = rt.state.chat_sends.as_ref().unwrap();
    assert_eq!(attempts.len(), 2);
    assert_eq!(
        attempts[1].id, id,
        "Send again did not reuse the message id"
    );
    assert_eq!(attempts[1].uploads_for_test(), uploads);
    assert_eq!(attempts[0].text, attempts[1].text);
    for (original, retried) in attempts[0].files.iter().zip(&attempts[1].files) {
        assert_eq!(original, retried);
        assert!(Arc::ptr_eq(&original.bytes, &retried.bytes));
    }
}

#[test]
fn a_script_driven_chat_hands_over_no_send_with_files() {
    let (mut rt, agent) = ready_to_send();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    send(&mut rt);
    assert!(
        rt.state.chat_sends.as_ref().unwrap().is_empty(),
        "a scripted press handed files to the source"
    );
    assert!(rt.state.chat_send_operations.is_empty());
    assert!(rt.state.data.outbox.sent.is_empty());
    assert_eq!(names(&rt.state, &agent), ["one.txt", "two.txt"]);
}

#[test]
fn a_staged_chat_picture_opens_from_held_bytes_by_press_and_return() {
    use alfonso_core::history::Document;

    let (mut rt, agent) = chat();
    focus(&mut rt, &agent);
    rt.paste_content(ClipboardContent::new("Keep these words"));
    let dir = std::env::temp_dir().join(format!("alfonso-chat-photo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("preview.png");
    std::fs::write(&path, attachments::sample_png(40, 28)).unwrap();
    rt.paste_content(ClipboardContent::new("").with_files([path.clone()]));
    after_read(&mut rt, |s| names(s, &agent).len() == 1);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
    let held = rt.state.composer(&agent).unwrap().files.staged[0].clone();
    rt.update(|s, _| s.chat_sends = Some(Vec::new()));

    for keyboard in [false, true] {
        if keyboard {
            rt.update(|_, tx| tx.focus("open-staged-0", true));
            assert_eq!(keyboard_at(&rt).as_deref(), Some("open-staged-0"));
            press_return(&mut rt, false);
        } else {
            let tile = labelled(&rt, "Show preview.png").expect("the picture is a control");
            click(&mut rt, tile);
        }
        settle(&mut rt, 3);
        let Some(crate::dialog::Dialog::Document(opened)) = &*rt.state.windows.first().dialog
        else {
            panic!("the staged picture was not opened (keyboard: {keyboard})");
        };
        assert!(
            matches!(&opened.original, Document::Held { name, mime, bytes, known: None }
            if name == &held.name && mime == &held.mime && Arc::ptr_eq(bytes, &held.bytes))
        );
        assert!(
            rect_of(&rt, "reader-image").is_some(),
            "the held bytes are drawn"
        );
        press_key(&mut rt, Key::Escape);
        assert!(rt.state.windows.first().dialog.is_none());
        assert_eq!(
            rt.state.composer(&agent).unwrap().files.staged.as_slice(),
            std::slice::from_ref(&held)
        );
        assert_eq!(
            rt.state.composer(&agent).unwrap().draft.text,
            "Keep these words"
        );
        assert!(rt.state.chat_sends.as_ref().unwrap().is_empty());
        assert!(rt.state.chat_send_operations.is_empty());
    }
}

#[test]
fn removing_a_staged_chat_picture_does_not_open_it() {
    let (mut rt, agent) = chat();
    focus(&mut rt, &agent);
    rt.paste_content(ClipboardContent::new("").with_image(image()));
    after_read(&mut rt, |s| names(s, &agent).len() == 1);
    rt.update(|s, _| s.chat_sends = Some(Vec::new()));
    let [x, y, w, _] = at(&rt, "open-staged-0");
    // Hit the part of the remove button that overlaps the picture.
    click(&mut rt, [x + w - 8., y + 2., 4., 4.]);
    assert!(names(&rt.state, &agent).is_empty());
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "Remove also opened the picture"
    );
    assert!(rt.state.chat_sends.as_ref().unwrap().is_empty());
}

#[test]
fn chat_removal_undo_keeps_the_preview_until_sending_forgets_the_removal() {
    let (mut rt, agent) = chat();
    focus(&mut rt, &agent);
    rt.paste_content(ClipboardContent::new("").with_image(image()));
    after_read(&mut rt, |s| names(s, &agent).len() == 1);
    let file = &rt.state.composer(&agent).unwrap().files.staged[0];
    let bytes = Arc::downgrade(&file.bytes);
    let image = crate::chat::files::picture_key(file);
    assert!(rt.state.chat_files.picture(image).is_some());
    let other = rt
        .state
        .chats
        .keys()
        .find(|id| **id != agent)
        .unwrap()
        .clone();
    rt.update(move |s, _| s.show_alone(other));
    settle(&mut rt, 2);
    assert!(rect_of(&rt, "staged-0").is_none());
    let owner = agent.clone();
    rt.update(move |s, _| s.show_alone(owner));
    settle(&mut rt, 2);
    let remove = labelled(&rt, "Remove Pasted image.png").unwrap();
    click(&mut rt, remove);
    settle(&mut rt, 2);
    assert!(bytes.upgrade().is_some());
    assert!(rt.state.chat_files.picture(image).is_some());
    rt.update(|s, _| s.chat_sends = Some(Vec::new()));
    press_text(&mut rt, "No picture");
    physical_return(&mut rt);
    undo_key(&mut rt, false);
    assert!(names(&rt.state, &agent).is_empty());
    // The draft lets the preview go after the poll looked for unused pictures.
    settle(&mut rt, 2);
    assert!(bytes.upgrade().is_none());
    assert!(rt.state.chat_files.picture(image).is_none());
}

#[test]
fn a_photo_upload_has_no_waiting_line_and_keeps_its_messages_room() {
    let (mut rt, agent) = chat();
    focus(&mut rt, &agent);
    press_text(&mut rt, "Look at this picture");
    rt.paste_content(ClipboardContent::new("").with_image(image()));
    after_read(&mut rt, |s| names(s, &agent).len() == 1);
    rt.update(|s, _| s.chat_sends = Some(Vec::new()));
    physical_return(&mut rt);
    let id = rt.state.chat_sends.as_ref().unwrap()[0].id.clone();
    let status = format!("sent-state-{id}");
    let photo_row = |rt: &Runtime<App>| {
        let elements = rt.elements();
        let photo = elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("message-file-0"))
            .unwrap();
        std::iter::successors(Some(photo), |el| el.parent.map(|at| &elements[at]))
            .find(|el| {
                el.parent.is_some_and(|at| {
                    elements[at]
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("rows-"))
                })
            })
            .expect("the photo is in a chat row")
            .rect
    };
    let before = photo_row(&rt);
    assert!(rect_of(&rt, &status).is_none());

    rt.update(|s, _| {
        let sent = &s.chat_sends.as_ref().unwrap()[0];
        let delivery =
            sent.recorded_delivery(Ok(br#"{"result":{"ok":true,"held":true}}"#.to_vec()));
        s.data.outbox.apply_delivery(&id, delivery);
    });
    for _ in 0..60 {
        if rect_of(&rt, &status).is_some() {
            break;
        }
        settle(&mut rt, 1);
    }
    assert!(rect_of(&rt, &status).is_some());
    assert_eq!(photo_row(&rt), before);
}

#[test]
fn a_photo_upload_is_released_when_its_message_leaves_the_outbox() {
    let (mut rt, agent) = chat();
    focus(&mut rt, &agent);
    rt.paste_content(ClipboardContent::new("").with_image(image()));
    after_read(&mut rt, |s| names(s, &agent).len() == 1);
    let file = &rt.state.composer(&agent).unwrap().files.staged[0];
    let bytes = Arc::downgrade(&file.bytes);
    let image = crate::chat::files::picture_key(file);
    rt.update(|s, _| s.chat_sends = Some(Vec::new()));
    physical_return(&mut rt);
    assert!(names(&rt.state, &agent).is_empty());
    assert!(rect_of(&rt, "message-file-0").is_some());
    rt.update(|s, _| {
        let sent = s.chat_sends.as_mut().unwrap().pop().unwrap();
        s.data.outbox.drop_ids(&[sent.id]);
    });
    settle(&mut rt, 2);
    assert!(bytes.upgrade().is_none());
    assert!(rt.state.chat_files.picture(image).is_none());
}

#[test]
fn clipboard_file_paths_take_precedence_over_its_text() {
    let (mut rt, agent) = chat();
    focus(&mut rt, &agent);
    rt.paste_content(
        ClipboardContent::new("this is not inserted").with_files([fixed("STRUCTURE.md")]),
    );
    after_read(&mut rt, |s| names(s, &agent).len() == 1);
    assert_eq!(names(&rt.state, &agent), ["STRUCTURE.md"]);
    assert!(rt.state.composer(&agent).unwrap().draft.text.is_empty());
}

#[test]
fn wrapping_the_tray_grows_the_box_and_the_chat_keeps_its_place() {
    let (mut rt, agent) = chat();
    let id = agent.clone();
    let words = |at: usize| match at {
        40 => "Please try it on a phone as well.".to_owned(),
        _ => format!("Note {at}"),
    };
    let rows: Vec<serde_json::Value> = (1..=40)
        .map(|at| {
            serde_json::json!({"messageId": format!("m{at}"), "ordinal": at, "role": "user",
                "parts": [{"type": "text", "text": words(at)}]})
        })
        .collect();
    rt.update(move |s, _| {
        let chat = s.data.chat_of(&id).unwrap();
        crate::chat::scenes::hold_page(s, &chat, &crate::chat::served::page(&rows));
        crate::chat::scenes::narrow_pane(s);
        for index in 0..4 {
            s.composer_mut(&id).unwrap().files.staged.push(
                attachments::stage(&format!("Map {index}.png"), attachments::sample_png(20, 20))
                    .unwrap(),
            );
        }
    });
    settle(&mut rt, 4);
    assert!((at(&rt, &pane_key(2))[2] - 420.).abs() < 1.);
    let before = at(&rt, "prompt-2");
    let list = at(&rt, &chat_area(&rt.state, 2));
    let first = at(&rt, "staged-0");
    assert!((at(&rt, "staged-3")[1] - first[1]).abs() < 1.);
    let last_message = "Please try it on a phone as well.";
    let last = top_of(&rt, last_message).expect("the last message is in sight");
    rt.update(move |s, _| {
        for index in 4..8 {
            s.composer_mut(&agent).unwrap().files.staged.push(
                attachments::stage(&format!("Map {index}.png"), attachments::sample_png(20, 20))
                    .unwrap(),
            );
        }
    });
    settle(&mut rt, 4);
    let after = at(&rt, "prompt-2");
    let shorter = at(&rt, &chat_area(&rt.state, 2));
    let second_row = at(&rt, "staged-7");
    let field = at(&rt, "prompt-words");
    assert!(second_row[1] > at(&rt, "staged-0")[1]);
    assert!(second_row[1] + second_row[3] <= field[1]);
    assert!(second_row[0] + second_row[2] <= after[0] + after[2]);
    assert!(after[3] > before[3]);
    assert!(
        (shorter[1] - list[1]).abs() < 1.,
        "the top of the list jumped"
    );
    assert!((list[3] - shorter[3] - (after[3] - before[3])).abs() < 1.);
    let last_after = top_of(&rt, last_message).expect("the last message is still in sight");
    assert!(
        (list[3] - shorter[3] - (last - last_after)).abs() <= 2.,
        "the list did not stay anchored to its end: {last} -> {last_after}"
    );
}

#[test]
fn edit_takes_a_host_refused_messages_words_and_files_back_without_sending() {
    let (mut rt, agent) = ready_to_send();
    send(&mut rt);
    let id = reply(
        &mut rt,
        SendState::HostRefused(Some("The host couldn't read a file.".into())),
        vec![Upload::NotDone; 2],
    );
    assert!(top_of(&rt, "The host couldn't read a file.").is_some());
    assert!(rect_of(&rt, &format!("sent-retry-{id}")).is_none());
    let agent_id = agent.clone();
    rt.update(move |s, _| {
        stage(s, &agent_id, "later.txt");
        s.chat_draft(crate::state::FIRST, &agent_id)
            .insert("Already here");
    });
    settle(&mut rt, 2);
    let edit = at(&rt, &format!("sent-edit-{id}"));
    click(&mut rt, edit);
    assert_eq!(
        rt.state.composer(&agent).unwrap().draft.text,
        "Already here\nRead these"
    );
    assert_eq!(
        names(&rt.state, &agent),
        ["later.txt", "one.txt", "two.txt"]
    );
    assert_eq!(rt.state.chat_sends.as_ref().unwrap().len(), 1);
}

/// A picture in the message box's tray whose decode fails after the chat
/// was built, as one can between a frame's poll and its build, leaves the
/// chat kept as it was, the same as the chat built again, until a poll has
/// recorded the failure; that poll builds the chat again with the mark that
/// says the picture can't be shown.
#[test]
fn a_picture_failing_after_the_chat_was_built_shows_its_mark_at_the_next_poll() {
    use alfonso_core::panes::reader::PICTURE_CANT_SHOW;
    use image::ImageEncoder;
    use std::time::Duration;

    let mark = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("picture-cannot-show"))
    };
    // The tray draws its display copy: a long strip cut short, whose decode
    // streams most of its rows before it fails, nearly always after the
    // chat that shows it has come to rest. A run where it failed sooner is
    // started again.
    let (width, height) = (30_000, 2_000);
    let mut broken = Vec::new();
    image::codecs::png::PngEncoder::new(&mut broken)
        .write_image(
            &vec![90; width * height],
            width as u32,
            height as u32,
            image::ExtendedColorType::L8,
        )
        .unwrap();
    broken.truncate(broken.len() * 19 / 20);
    for attempt in 1.. {
        assert!(
            attempt <= 10,
            "every decode failed before the chat came to rest"
        );
        let (mut rt, agent) = chat();
        let pane = rt
            .state
            .shown_panes(crate::state::FIRST)
            .into_iter()
            .find(|(_, component)| *component == crate::views::Component::Chat)
            .map(|(pane, _)| pane)
            .expect("the window shows the chat");
        let (png, owner) = (broken.clone(), agent.clone());
        rt.update(move |s, _| {
            crate::shown::Shown::quiet(&mut s.creatures).decode_in_background();
            let file =
                attachments::stage("Survey map.png", attachments::sample_png(40, 28)).unwrap();
            crate::chat::files::scene_picture_drawn_from(s, &file, png);
            s.composer_mut(&owner).unwrap().files.staged.push(file);
        });
        let picture = |rt: &Runtime<App>| {
            let file = &rt.state.composer(&agent)?.files.staged[0];
            rt.state
                .chat_files
                .picture(crate::chat::files::picture_key(file))
                .cloned()
        };
        // The frame whose poll asks for the decode draws the tray with it;
        // the chat settles in the frames after, until one builds nothing.
        let mut rest = false;
        for _ in 0..20 {
            let before = pane_cells::builds_of(pane);
            rt.frame(0.);
            if picture(&rt).is_some() && pane_cells::builds_of(pane) == before {
                rest = true;
                break;
            }
        }
        assert!(rest, "the chat comes to rest");
        assert!(
            rect_of(&rt, "open-staged-0").is_some(),
            "the tray shows the picture"
        );
        if mark(&rt).is_some() {
            continue;
        }
        let deadline = Instant::now() + Duration::from_secs(60);
        while !picture(&rt).is_some_and(|image| image.is_ready()) {
            assert!(Instant::now() < deadline, "the decode fails");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(
            picture(&rt).is_some_and(|image| image.error().is_some()),
            "the picture cut short fails to decode"
        );
        // The chat is kept in a frame that takes nothing new, so a debug
        // build compares it with the chat built again.
        let built = pane_cells::builds_of(pane);
        assert_kept_fresh(
            &mut rt,
            |_| {},
            "the picture failed after the chat was built",
        );
        assert_eq!(pane_cells::builds_of(pane), built, "the chat was kept");
        rt.frame(0.);
        let mark = mark(&rt).expect("the poll after the failure draws the mark");
        assert_eq!(mark.label.as_deref(), Some(PICTURE_CANT_SHOW));
        return;
    }
}
