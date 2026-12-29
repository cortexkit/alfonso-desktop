//! Dictation in a quick session's box: the microphone beside Send where
//! this computer's own recognizer can serve a box with no Alfonso, as in a
//! room; the strip in the words' place while a voice message records; and
//! its text going only into the words it was recorded for: that window's
//! own words for that very chat, with their revision raised, never sent by
//! itself, and dropped once that window is closed. Nothing records or
//! recognizes for real: the computer is said to, the microphone is fed
//! samples, and the engine's answer is handed in.

use alfonso_core::voice::engine::Recognizer;
use alfonso_core::voice::{Outcome, Phase};

use super::*;
use crate::chat::quick::voice_spot;
use crate::voice::{Arrival, Here, VoiceBox};

const MICROPHONE: &str = "quick-chat-microphone";
const STRIP: &str = "quick-chat-voice";
const DONE: &str = "quick-chat-voice-done";

/// This computer records and recognizes speech, or neither.
fn here(rig: &mut Rig, offers: bool) {
    let here = Here {
        records: offers,
        recognizer: if offers {
            Recognizer::Ready
        } else {
            Recognizer::Absent
        },
    };
    rig.rt.update(move |s, _| s.voice.here = Some(here));
    settle(&mut rig.rt, 2);
}

/// The voice box of window `which`'s words for `chat`.
fn at(rig: &Rig, which: Option<&str>, chat: &QuickChatKey) -> VoiceBox {
    voice_spot(rig.rt.state.windows.id(which).unwrap(), chat).at
}

fn phase(rig: &Rig, at: &VoiceBox) -> Option<Phase> {
    rig.rt
        .state
        .voice
        .held(at)
        .map(|held| held.session.phase.clone())
}

/// A second of sound from the microphone.
fn speak(rig: &mut Rig) {
    rig.rt.update(|s, _| {
        let recorder = s.voice.recorder().expect("the microphone records");
        recorder
            .captured()
            .lock()
            .unwrap()
            .push(&vec![0.25f32; 16_000], 16_000, 1);
    });
    settle(&mut rig.rt, 3);
}

/// The engine's text for the recording held for `at`.
fn transcribed(rig: &mut Rig, at: &VoiceBox, words: &str) {
    let recording = rig.rt.state.voice.held(at).expect("a recording").recording;
    let words = words.to_owned();
    rig.rt.update(move |s, _| {
        s.voice.arrive(Arrival::Transcribed {
            recording,
            outcome: Outcome::Text(words),
            routed: None,
        })
    });
    settle(&mut rig.rt, 3);
}

/// Window `number`'s words for `chat`, and their revision.
fn words(rig: &Rig, number: u64, chat: &QuickChatKey) -> (Option<String>, u64) {
    let chats = &rig.host().chats;
    (
        chats
            .draft(number, chat)
            .map(|draft| draft.words.after.text.clone()),
        chats.revision(number, chat).revision,
    )
}

#[test]
fn the_microphone_shows_only_where_this_computer_can_turn_speech_into_text() {
    let Chat {
        mut rig,
        a: _a,
        chat,
        ..
    } = opened(Runner::ModelRunner, Archive::ChatV1);
    here(&mut rig, false);
    assert!(
        element(&rig.rt, MICROPHONE).is_none(),
        "offered with no recognizer"
    );
    type_words(&mut rig.rt, &chat, "Before");
    settle_gate(&mut rig.rt);
    rig.rt.key(KeyEvent {
        key: Key::Command('m'),
        mods: chord(),
    });
    settle(&mut rig.rt, 2);
    assert_eq!(
        phase(&rig, &at(&rig, None, &chat)),
        None,
        "the chord recorded"
    );
    here(&mut rig, true);
    assert!(element(&rig.rt, MICROPHONE).is_some(), "not offered");
}

/// ⌘⇧M on macOS, Ctrl+Shift+M elsewhere, as the system reports it.
fn chord() -> Mods {
    let mac = cfg!(target_os = "macos");
    Mods {
        cmd: true,
        shift: true,
        ctrl: !mac,
        logo: mac,
        alt: false,
    }
}

/// By pointer: the microphone, a second of speech, Done; the text goes in
/// after the words already there, their revision goes up, and nothing is
/// sent.
#[test]
fn dictation_by_pointer_puts_its_text_in_the_box_and_sends_nothing() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::ModelRunner, Archive::ChatV1);
    here(&mut rig, true);
    type_words(&mut rig.rt, &chat, "Before");
    let (_, typed) = words(&rig, 1, &chat);
    a.take_captured();
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, MICROPHONE);
    let held = at(&rig, None, &chat);
    assert_eq!(phase(&rig, &held), Some(Phase::Recording));
    assert!(
        element(&rig.rt, STRIP).is_some(),
        "the strip in the words' place"
    );
    speak(&mut rig);
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, DONE);
    transcribed(&mut rig, &held, "the failing test");
    let (now, revision) = words(&rig, 1, &chat);
    assert_eq!(now.as_deref(), Some("Before the failing test"));
    assert!(revision > typed, "the words' revision stayed");
    assert_eq!(phase(&rig, &held), None);
    rig.settle();
    assert!(writes(&a).is_empty(), "dictation sent something");
    assert!(rig.host().chats.pending(&chat).next().is_none());
}

/// By keyboard: the chord in the box records, Return in the strip ends it.
#[test]
fn dictation_by_keyboard_records_from_the_box() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::ModelRunner, Archive::ChatV1);
    here(&mut rig, true);
    type_words(&mut rig.rt, &chat, "Before");
    a.take_captured();
    settle_gate(&mut rig.rt);
    rig.rt.key(KeyEvent {
        key: Key::Command('m'),
        mods: chord(),
    });
    settle(&mut rig.rt, 3);
    let held = at(&rig, None, &chat);
    assert_eq!(phase(&rig, &held), Some(Phase::Recording));
    speak(&mut rig);
    settle_gate(&mut rig.rt);
    crate::screen_tests::physical_return(&mut rig.rt);
    settle(&mut rig.rt, 2);
    transcribed(&mut rig, &held, "by keyboard");
    assert_eq!(
        words(&rig, 1, &chat).0.as_deref(),
        Some("Before by keyboard")
    );
    rig.settle();
    assert!(writes(&a).is_empty(), "dictation sent something");
}

/// Two windows over one chat, and a window that moves to another chat: the
/// text goes only into the words of the window, and of the chat, it was
/// recorded for; a window closed before the text came takes none, and no
/// other box does.
#[test]
fn dictation_goes_only_into_its_own_windows_words_for_its_own_chat() {
    let Chat {
        mut rig,
        a: _a,
        chat,
        ..
    } = opened(Runner::ModelRunner, Archive::ChatV1);
    here(&mut rig, true);
    rig.rt.update(|s, _| s.open_test_window("w2"));
    let shown = visit(&rig.rt).shown.clone();
    rig.rt.update(|s, _| {
        let w2 = s.windows.id(Some("w2")).unwrap();
        assert!(crate::source::quick_sessions::area::open_chat(
            s, w2, &shown.row
        ));
        crate::source::quick_sessions::chats::field(s, w2, &chat, None).insert("Second");
        crate::source::quick_sessions::chats::keep(s, w2, &chat);
    });
    let w2 = rig.rt.state.windows.number(Some("w2"));
    let w2_id = rig.rt.state.windows.id(Some("w2")).unwrap();

    // Window 1 records; its text goes in window 1's words alone.
    type_words(&mut rig.rt, &chat, "First");
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, MICROPHONE);
    let first = at(&rig, None, &chat);
    speak(&mut rig);
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, DONE);
    // Window 1 moves to another chat before the text comes.
    let mut row = crate::source::quick_sessions::recorders::row(A, "Studio", "qs_other");
    row["session"] = "another-session".into();
    let other = QuickChatKey::of_row(
        &serde_json::from_value::<alfonso_core::wire::quick_sessions::Row>(row).unwrap(),
    );
    assert_ne!(other, chat);
    let moved = crate::source::quick_sessions::chats::ShownChat {
        row: shown.row.clone(),
        chat: other.clone(),
    };
    rig.rt.update(move |s, _| area::enter(s, FIRST, moved));
    settle(&mut rig.rt, 2);
    transcribed(&mut rig, &first, "one");
    assert_eq!(words(&rig, 1, &chat).0.as_deref(), Some("First one"));
    assert_eq!(words(&rig, w2, &chat).0.as_deref(), Some("Second"));
    assert_eq!(
        words(&rig, 1, &other).0.unwrap_or_default(),
        "",
        "the text went into the chat the window moved to"
    );

    // Window w2's recording, whose window closes before the text comes:
    // no box takes it.
    let second = VoiceBox::Quick {
        window: w2_id,
        chat: chat.clone(),
    };
    // Its recording is being turned into text when the window closes.
    let spot = voice_spot(w2_id, &chat);
    rig.rt.update(move |s, _| {
        s.voice.show(
            spot,
            w2_id,
            alfonso_core::voice::Session {
                phase: Phase::Transcribing,
                ..alfonso_core::voice::Session::recording()
            },
        );
    });
    assert!(rig.rt.state.voice.held(&second).is_some(), "w2's recording");
    rig.rt
        .update(|s, _| crate::placement::forget_window(s, Some("w2")));
    settle(&mut rig.rt, 2);
    let recording = rig.rt.state.voice.held(&second).unwrap().recording;
    rig.rt.update(move |s, _| {
        s.voice.arrive(Arrival::Transcribed {
            recording,
            outcome: Outcome::Text("lost".into()),
            routed: None,
        })
    });
    settle(&mut rig.rt, 3);
    assert!(
        rig.rt.state.voice.held(&second).is_none(),
        "the closed window's text never came"
    );
    assert_eq!(words(&rig, 1, &chat).0.as_deref(), Some("First one"));
    assert_eq!(
        words(&rig, w2, &chat).0,
        None,
        "a closed window's words came back"
    );
}
