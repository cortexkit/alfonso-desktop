//! Voice input in the message boxes, in windows with no screen: the
//! microphone where an engine can transcribe, the strip's keys and buttons,
//! the bounds of a recording, where its text goes, and the input gate.
//! The computer records and recognizes as a test says; the microphone is
//! fed samples and the engines' answers are handed in, so nothing records
//! or transcribes for real.

use alfonso_core::gate::Operation;
use alfonso_core::voice::engine::{Audio, Recognizer, Routed};
use alfonso_core::voice::{End, Outcome, Phase};
use alfonso_core::wire::voice::{Availability, Pack};

use super::*;
use crate::voice::{Arrival, Here, VoiceBox};

/// The design sample's first Alfonso alone, on a computer that records and
/// recognizes speech, its window's gate letting presses through. Gives the
/// Alfonso and its chat's pane.
fn chat() -> (Runtime<App>, String, u64) {
    let mut rt = window_of((1100., 900.));
    rt.update(|s, _| {
        crate::voice::scenes::chat(s, None);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    let pane = rt
        .state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .find(|(_, component)| component.is_chat())
        .expect("the chat is drawn")
        .0;
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let _ = crate::gate::take_authorized();
    (rt, agent, pane)
}

fn at(agent: &str) -> VoiceBox {
    VoiceBox::Chat {
        agent: agent.into(),
    }
}

fn microphone(rt: &Runtime<App>, pane: u64) -> Option<[f32; 4]> {
    rect_of(rt, &format!("chat-{pane}-microphone"))
}

fn control(rt: &Runtime<App>, pane: u64, control: alfonso_core::voice::Control) -> [f32; 4] {
    rect_of(rt, &format!("chat-{pane}-{}", control.key()))
        .unwrap_or_else(|| panic!("the strip shows {}", control.label()))
}

fn phase(rt: &Runtime<App>, agent: &str) -> Option<Phase> {
    rt.state
        .voice
        .held(&at(agent))
        .map(|held| held.session.phase.clone())
}

fn recording(rt: &Runtime<App>, agent: &str) -> u64 {
    rt.state
        .voice
        .held(&at(agent))
        .expect("a recording")
        .recording
}

fn draft(rt: &Runtime<App>, agent: &str) -> String {
    rt.state.composer(agent).unwrap().draft.text.clone()
}

fn set_here(rt: &mut Runtime<App>, here: Here) {
    rt.update(move |s, _| s.voice.here = Some(here));
    settle(rt, 2);
}

/// Whether a screen reader hears `label` anywhere in the window.
fn spoken(rt: &Runtime<App>, label: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.label.as_deref() == Some(label) && !element.exiting)
}

/// Whether a text field has the keyboard, its caret showing.
fn caret_in_box(rt: &Runtime<App>) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.focused && element.caret.is_some())
}

/// `seconds` of sound from the microphone, at 16 kHz.
fn speak(rt: &mut Runtime<App>, seconds: f64) {
    rt.update(move |s, _| {
        let recorder = s.voice.recorder().expect("the microphone records");
        let frames = vec![0.25f32; (seconds * 16_000.) as usize];
        recorder.captured().lock().unwrap().push(&frames, 16_000, 1);
    });
    settle(rt, 3);
}

/// The engine's answer for recording `recording`.
fn answer(rt: &mut Runtime<App>, recording: u64, outcome: Outcome, routed: Option<Routed>) {
    rt.update(move |s, _| {
        s.voice.arrive(Arrival::Transcribed {
            recording,
            outcome,
            routed,
        })
    });
    settle(rt, 3);
}

/// ⌘⇧M on macOS, Ctrl+Shift+M elsewhere, as the system reports it.
fn record_chord() -> KeyEvent {
    let mac = cfg!(target_os = "macos");
    KeyEvent {
        key: Key::Command('m'),
        mods: Mods {
            cmd: true,
            shift: true,
            ctrl: !mac,
            logo: mac,
            alt: false,
        },
    }
}

/// Clicks the microphone and checks the strip took the box's words' place
/// with the keyboard on Done.
fn start(rt: &mut Runtime<App>, agent: &str, pane: u64) {
    let rect = microphone(rt, pane).expect("the box offers the microphone");
    click(rt, rect);
    settle(rt, 3);
    assert_eq!(phase(rt, agent), Some(Phase::Recording));
    assert!(rect_of(rt, &format!("chat-{pane}-voice")).is_some());
    assert_eq!(keyboard_at(rt), Some(format!("chat-{pane}-voice-done")));
}

#[test]
fn the_microphone_shows_only_where_an_engine_can_turn_a_recording_into_text() {
    let (mut rt, agent, pane) = chat();
    assert!(
        microphone(&rt, pane).is_some(),
        "this computer's recognizer"
    );
    assert_eq!(
        labelled(&rt, "Record a voice message"),
        microphone(&rt, pane),
        "spoken"
    );

    set_here(
        &mut rt,
        Here {
            records: false,
            recognizer: Recognizer::Ready,
        },
    );
    assert!(microphone(&rt, pane).is_none(), "no recording here");

    // Without a recognizer, only Voice & Media could, where the Alfonso's
    // privacy lets audio leave the computer.
    set_here(
        &mut rt,
        Here {
            records: true,
            recognizer: Recognizer::Absent,
        },
    );
    assert!(microphone(&rt, pane).is_none(), "no word list read yet");
    let pack = |audio| Pack {
        audio,
        version: None,
        bias_remote: false,
        terms: Vec::new(),
    };
    let leaves = agent.clone();
    rt.update(move |s, _| s.voice.set_pack(&leaves, pack(Audio::StaysHere)));
    settle(&mut rt, 2);
    assert!(microphone(&rt, pane).is_none(), "audio stays here");
    let leaves = agent.clone();
    rt.update(move |s, _| s.voice.set_pack(&leaves, pack(Audio::MayLeave)));
    settle(&mut rt, 2);
    assert!(microphone(&rt, pane).is_some(), "Voice & Media");
}

fn checking() -> (Runtime<App>, String, u64) {
    let (mut rt, agent, pane) = chat();
    set_here(
        &mut rt,
        Here {
            records: true,
            recognizer: Recognizer::Absent,
        },
    );
    let leaves = agent.clone();
    rt.update(move |s, _| {
        *s.windows.first_mut().window_active = true;
        s.voice.set_pack(
            &leaves,
            Pack {
                audio: Audio::MayLeave,
                version: None,
                bias_remote: false,
                terms: Vec::new(),
            },
        )
    });
    settle(&mut rt, 2);
    let mic = microphone(&rt, pane).unwrap();
    click(&mut rt, mic);
    settle(&mut rt, 4);
    assert_eq!(phase(&rt, &agent), Some(Phase::Checking));
    assert!(rt.state.voice.recorder().is_none());
    assert!(crate::gate::take_authorized().is_empty());
    (rt, agent, pane)
}

fn preview(rt: &mut Runtime<App>, recording: u64, result: Availability) {
    rt.update(|s, _| {
        s.voice.arrive(Arrival::Preview {
            recording,
            result,
            audio: Audio::MayLeave,
            bias: false,
        })
    });
    settle(rt, 5);
}

#[test]
fn a_missing_speech_engine_offers_setup_and_a_retry_without_recording() {
    use alfonso_core::voice::Control;
    let (mut rt, agent, pane) = checking();
    let first = recording(&rt, &agent);
    preview(&mut rt, first, Availability::NoMatch);
    assert_eq!(phase(&rt, &agent), Some(Phase::Ended(End::NoMatch)));
    assert!(rt.state.voice.recorder().is_none());
    control(&rt, pane, Control::SpeechSetup);
    let again = control(&rt, pane, Control::CheckAgain);
    click(&mut rt, again);
    settle(&mut rt, 5);
    let second = recording(&rt, &agent);
    assert_ne!(first, second);
    preview(&mut rt, first, Availability::Ready);
    assert!(rt.state.voice.recorder().is_none());
    preview(&mut rt, second, Availability::Unknown);
    assert_eq!(phase(&rt, &agent), Some(Phase::Ended(End::CheckFailed)));
    assert!(rt.state.voice.recorder().is_none());
    control(&rt, pane, Control::CheckAgain);
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn a_background_window_never_starts_recording_after_an_answer() {
    let (mut rt, agent, _) = checking();
    let number = recording(&rt, &agent);
    rt.update(|s, _| *s.windows.first_mut().window_active = false);
    preview(&mut rt, number, Availability::Ready);
    assert_eq!(phase(&rt, &agent), Some(Phase::Ended(End::CheckFailed)));
    assert!(rt.state.voice.recorder().is_none());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn a_late_system_permission_still_needs_the_same_foreground_composer() {
    for (active, changed, starts) in [
        (true, false, true),
        (true, true, false),
        (false, false, false),
    ] {
        let (mut rt, agent, pane) = checking();
        rt.update(|s, tx| {
            let spot = s.voice.held(&at(&agent)).unwrap().spot.clone();
            let window = s.windows.first_id();
            s.voice
                .show(spot, window, alfonso_core::voice::Session::recording());
            tx.focus(format!("chat-{pane}-voice-done"), true);
        });
        settle(&mut rt, 3);
        let number = recording(&rt, &agent);
        rt.update(|s, _| {
            *s.windows.first_mut().window_active = active;
            if changed {
                s.voice.set_pack(
                    &agent,
                    Pack {
                        audio: Audio::StaysHere,
                        version: None,
                        bias_remote: false,
                        terms: vec![],
                    },
                );
            }
            s.voice.arrive(Arrival::Microphone {
                recording: number,
                granted: true,
                preview: Some((Audio::MayLeave, false)),
            });
        });
        settle(&mut rt, 4);
        assert_eq!(
            rt.state.voice.recorder().is_some(),
            starts,
            "active={active}, changed={changed}"
        );
        assert!(crate::gate::take_authorized().is_empty());
    }
}

#[test]
fn an_old_speech_check_cannot_start_the_microphone() {
    for cancel in [true, false] {
        let (mut rt, agent, pane) = checking();
        let number = recording(&rt, &agent);
        if cancel {
            let button = control(&rt, pane, alfonso_core::voice::Control::Cancel);
            click(&mut rt, button);
        } else {
            rt.update(|s, _| {
                s.voice.set_pack(
                    &agent,
                    Pack {
                        audio: Audio::StaysHere,
                        version: None,
                        bias_remote: false,
                        terms: vec![],
                    },
                )
            });
        }
        settle(&mut rt, 4);
        preview(&mut rt, number, Availability::Ready);
        assert!(rt.state.voice.recorder().is_none());
        assert!(crate::gate::take_authorized().is_empty());
    }
}

#[test]
fn routings_refusal_hides_a_microphone_only_voice_and_media_serves_for_an_hour() {
    let (mut rt, agent, pane) = checking();
    let number = recording(&rt, &agent);
    preview(&mut rt, number, Availability::Ready);
    assert_eq!(phase(&rt, &agent), Some(Phase::Recording));
    assert_eq!(keyboard_at(&rt), Some(format!("chat-{pane}-voice-done")));
    speak(&mut rt, 2.);
    press_return(&mut rt, false);
    let number = recording(&rt, &agent);
    answer(
        &mut rt,
        number,
        Outcome::Ended(End::NoEngine),
        Some(Routed::NotOwned),
    );
    assert_eq!(phase(&rt, &agent), Some(Phase::Ended(End::NoEngine)));
    assert!(
        top_of(&rt, "No transcription engine can handle this recording.").is_some(),
        "the strip says so, and keeps the recording"
    );
    let rect = control(&rt, pane, alfonso_core::voice::Control::Discard);
    click(&mut rt, rect);
    settle(&mut rt, 3);
    assert!(microphone(&rt, pane).is_none(), "hidden after the refusal");

    rt.update(|s, _| s.model.now += 3_600_000);
    settle(&mut rt, 2);
    assert!(microphone(&rt, pane).is_some(), "back after an hour");
}

#[test]
fn done_turns_the_recording_into_text_through_the_gate_and_it_goes_in_at_the_caret() {
    let (mut rt, agent, pane) = chat();
    focus_message_box(&mut rt);
    press_text(&mut rt, "Look at");
    start(&mut rt, &agent, pane);
    speak(&mut rt, 12.4);
    assert!(
        top_of(&rt, "0:12").is_some(),
        "the time from the audio heard"
    );
    assert!(top_of(&rt, "Esc cancels").is_some());
    assert!(spoken(&rt, "Recording, 0:12"), "spoken");

    press_return(&mut rt, false);
    let number = recording(&rt, &agent);
    assert_eq!(phase(&rt, &agent), Some(Phase::Transcribing));
    assert_eq!(
        crate::gate::take_authorized(),
        [Operation::transcribe(number)],
        "Return is Done, which passes the gate once"
    );
    assert_eq!(rt.state.voice.started, [number]);
    assert!(
        rt.state.voice.recorder().is_none(),
        "the microphone stopped"
    );
    assert!(top_of(&rt, "Turning it into text\u{2026}").is_some());
    assert_eq!(draft(&rt, &agent), "Look at", "nothing yet");

    answer(
        &mut rt,
        number,
        Outcome::Text("the failing test".into()),
        None,
    );
    assert_eq!(phase(&rt, &agent), None, "the box rests");
    assert_eq!(draft(&rt, &agent), "Look at the failing test");
    assert!(
        rt.state.chat_sends.as_ref().is_none_or(Vec::is_empty),
        "never sent by itself"
    );
    assert!(caret_in_box(&rt), "the keyboard is back in the box");
}

/// Turning a recording into text can take a while. Whoever writes in another box
/// by then goes on writing there, whether the text came or couldn't be made.
#[test]
fn what_comes_of_a_recording_leaves_the_keyboard_in_another_box() {
    use alfonso_core::views::{Component, Extent::Fr, Node, row};

    for outcome in [
        Outcome::Text("the failing test".into()),
        Outcome::Ended(End::Failed),
    ] {
        let (mut rt, agent, _) = chat();
        let other = crate::rail::order(&rt.state.model, None)[1].id.clone();
        rt.update(|s, _| {
            let group = |id: u64, agent: &str| Node::Group {
                id,
                agent: agent.to_owned(),
                root: Box::new(Node::pane(id + 10, Component::Chat)),
            };
            let groups = [group(1, &agent), group(2, &other)];
            s.set_shown_root(row(groups.map(|group| (group, Fr(1.))).to_vec()));
        });
        settle(&mut rt, 3);
        start(&mut rt, &agent, 11);
        speak(&mut rt, 2.);
        press_return(&mut rt, false);
        let number = recording(&rt, &agent);

        let field = format!("Message {}", rt.state.agent(&other).unwrap().name);
        let field = labelled(&rt, &field).expect("the other box");
        click(&mut rt, field);
        press_text(&mut rt, "Wait");
        answer(&mut rt, number, outcome.clone(), None);
        press_text(&mut rt, " for me");
        assert_eq!(draft(&rt, &other), "Wait for me", "{outcome:?}");
        match outcome {
            Outcome::Text(words) => assert_eq!(draft(&rt, &agent), words),
            Outcome::Ended(end) => assert_eq!(phase(&rt, &agent), Some(Phase::Ended(end))),
        }
    }
}

#[test]
fn a_recording_under_half_a_second_is_dropped_without_a_word() {
    let (mut rt, agent, pane) = chat();
    start(&mut rt, &agent, pane);
    speak(&mut rt, 0.3);
    press_return(&mut rt, false);
    settle(&mut rt, 2);
    assert_eq!(phase(&rt, &agent), None);
    assert!(rt.state.voice.started.is_empty(), "nothing to transcribe");
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(draft(&rt, &agent), "");
}

#[test]
fn esc_and_cancel_throw_the_recording_away_and_leave_the_words_typed() {
    let (mut rt, agent, pane) = chat();
    focus_message_box(&mut rt);
    press_text(&mut rt, "Keep these words");
    rt.key(record_chord());
    settle(&mut rt, 3);
    assert_eq!(
        phase(&rt, &agent),
        Some(Phase::Recording),
        "the chord records"
    );
    speak(&mut rt, 3.);
    press_key(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert_eq!(phase(&rt, &agent), None);
    assert!(rt.state.voice.recorder().is_none());
    assert_eq!(draft(&rt, &agent), "Keep these words");
    assert!(caret_in_box(&rt), "the keyboard is back in the box");

    start(&mut rt, &agent, pane);
    speak(&mut rt, 2.);
    press_return(&mut rt, false);
    assert_eq!(phase(&rt, &agent), Some(Phase::Transcribing));
    let rect = control(&rt, pane, alfonso_core::voice::Control::Cancel);
    click(&mut rt, rect);
    settle(&mut rt, 2);
    assert_eq!(phase(&rt, &agent), None, "Cancel while it turns into text");
    assert_eq!(draft(&rt, &agent), "Keep these words");
}

/// The system answers on a thread of its own, when it likes. A draw goes by
/// what it said last.
#[test]
fn the_microphone_follows_what_the_system_last_said() {
    let (mut rt, _, _) = chat();
    let says = |rt: &mut Runtime<App>, records| {
        rt.update(move |s, _| {
            s.voice.here = None;
            s.voice.arrive(Arrival::System(Here {
                records,
                recognizer: crate::voice::scenes::here().recognizer,
            }));
        });
        settle(rt, 3);
        spoken(rt, alfonso_core::voice::MICROPHONE)
    };
    assert!(says(&mut rt, true));
    assert!(!says(&mut rt, false));
    assert!(says(&mut rt, true));
}

#[test]
fn the_chord_opens_the_model_picker_where_the_box_offers_no_microphone() {
    let (mut rt, agent, _) = chat();
    super::chat_shortcuts::give_a_model(&mut rt, &agent);
    set_here(
        &mut rt,
        Here {
            records: false,
            recognizer: Recognizer::Absent,
        },
    );
    focus_message_box(&mut rt);
    rt.key(record_chord());
    settle(&mut rt, 3);
    assert_eq!(phase(&rt, &agent), None);
    assert!(
        matches!(
            *rt.state.windows.first().dialog,
            Some(crate::dialog::Dialog::Model(_))
        ),
        "the model picker's chord as before"
    );
    // Where the box offers the microphone, the same chord records.
    set_here(&mut rt, crate::voice::scenes::here());
    rt.update(|s, _| *s.windows.first_mut().dialog = None);
    settle(&mut rt, 3);
    focus_message_box(&mut rt);
    rt.key(record_chord());
    settle(&mut rt, 3);
    assert_eq!(phase(&rt, &agent), Some(Phase::Recording));
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "no picker this time"
    );
}

#[test]
fn ten_minutes_stops_the_recording_and_waits_for_done() {
    let (mut rt, agent, pane) = chat();
    start(&mut rt, &agent, pane);
    for _ in 0..10 {
        speak(&mut rt, 60.);
    }
    assert_eq!(phase(&rt, &agent), Some(Phase::Stopped));
    assert!(
        rt.state.voice.recorder().is_none(),
        "the microphone stopped"
    );
    assert!(top_of(&rt, "Stopped at ten minutes.").is_some());
    assert!(rt.state.voice.started.is_empty(), "it waits for Done");
    assert_eq!(
        keyboard_at(&rt),
        Some(format!("chat-{pane}-voice-done")),
        "Done keeps the keyboard"
    );
    let rect = control(&rt, pane, alfonso_core::voice::Control::Done);
    click(&mut rt, rect);
    settle(&mut rt, 2);
    assert_eq!(phase(&rt, &agent), Some(Phase::Transcribing));
    assert_eq!(rt.state.voice.started.len(), 1);
}

#[test]
fn a_failure_offers_discard_and_try_again_which_sends_the_same_recording_again() {
    let (mut rt, agent, pane) = chat();
    start(&mut rt, &agent, pane);
    speak(&mut rt, 2.);
    press_return(&mut rt, false);
    let number = recording(&rt, &agent);
    let _ = crate::gate::take_authorized();
    answer(&mut rt, number, Outcome::Ended(End::Failed), None);
    assert!(top_of(&rt, "Couldn\u{2019}t turn the recording into text.").is_some());
    assert_eq!(
        keyboard_at(&rt),
        Some(format!("chat-{pane}-voice-try-again"))
    );
    // Return presses the focused Try again, through the gate again.
    press_return(&mut rt, false);
    assert_eq!(phase(&rt, &agent), Some(Phase::Transcribing));
    assert_eq!(rt.state.voice.started, [number, number]);
    assert_eq!(
        crate::gate::take_authorized(),
        [Operation::transcribe(number)]
    );

    answer(&mut rt, number, Outcome::Ended(End::NoSpeech), None);
    assert!(top_of(&rt, "No speech was heard.").is_some());
    press_key(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert_eq!(phase(&rt, &agent), None, "Esc discards");
}

#[test]
fn a_script_driven_window_records_nothing() {
    let (mut rt, agent, pane) = chat();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    settle(&mut rt, 2);
    let rect = microphone(&rt, pane).expect("the microphone shows");
    click(&mut rt, rect);
    settle(&mut rt, 2);
    assert_eq!(phase(&rt, &agent), None);
    assert!(rt.state.voice.recorder().is_none());
}

#[test]
fn a_rooms_box_offers_this_computers_recognizer_only() {
    let mut rt = window_of((1100., 900.));
    rt.update(|s, _| crate::voice::scenes::room(s, None));
    settle(&mut rt, 4);
    let pane = rt
        .state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .find(|(_, component)| *component == crate::views::Component::Room)
        .expect("the room is drawn")
        .0;
    let key = format!("room-{pane}-microphone");
    assert!(rect_of(&rt, &key).is_some(), "this computer's recognizer");
    // A room names no Alfonso, so Voice & Media is no candidate there.
    set_here(
        &mut rt,
        Here {
            records: true,
            recognizer: Recognizer::Absent,
        },
    );
    assert!(rect_of(&rt, &key).is_none());
}

#[test]
fn an_asks_question_and_own_words_boxes_carry_the_microphone() {
    let mut rt = window_of((1100., 900.));
    rt.update(|s, _| {
        crate::ask_scene(s, crate::AskScene::Plain);
        s.voice.here = Some(crate::voice::scenes::here());
    });
    settle(&mut rt, 4);
    let question = rect_of(&rt, "ask-question-field-microphone");
    let answer = rect_of(&rt, "ask-own-words-microphone");
    assert!(
        question.is_some() || answer.is_some(),
        "the ask's message boxes offer the microphone"
    );
    let send = |key: &str| rect_of(&rt, key);
    if let (Some(microphone), Some(send)) = (question, send("ask-question-field-send")) {
        assert!(microphone[0] < send[0], "beside Send, before it");
    }
    if let (Some(microphone), Some(send)) = (answer, send("ask-own-words-send")) {
        assert!(microphone[0] < send[0], "beside Send, before it");
    }
}

#[test]
fn recording_buttons_stay_inside_the_field_and_clear_of_send() {
    let assert_fits = |rt: &Runtime<App>, prefix: &str, send: Option<&str>| {
        let rect = |suffix: &str| rect_of(rt, &format!("{prefix}-voice{suffix}")).expect(prefix);
        let [left, top, width, height] = rect("");
        let cancel = rect("-cancel");
        let done = rect("-done");
        let right = done[0] + done[2];
        let info = format!(
            "{prefix}: field {:?}, Cancel {cancel:?}, Done {done:?}",
            rect("")
        );
        assert!(
            cancel[0] + cancel[2] <= done[0] || cancel[1] + cancel[3] <= done[1],
            "{info}"
        );
        if let Some(send) = send {
            let arrow = rect_of(rt, send).unwrap();
            assert!(right < arrow[0], "{info}, Send {arrow:?}");
        }
        for [x, y, w, h] in [cancel, done] {
            assert!(
                w > 0. && h > 0. && x >= left - 0.5 && x + w <= left + width + 0.5,
                "{info}"
            );
            assert!(y >= top - 0.5 && y + h <= top + height + 0.5, "{info}");
        }
        if width >= 350. {
            assert_eq!(height, 28., "keep the usual one-line field: {info}");
        }
    };
    for (answer, field) in [(true, "ask-own-words"), (false, "ask-question-field")] {
        let mut rt = window_at_scale((1080., 960.), 2.);
        rt.update(|s, _| {
            crate::ask_scene(s, crate::AskScene::Plain);
            let ask = s.model.asks.last_mut().unwrap();
            ask.answer_photos = true;
            let spot = crate::voice::Spot {
                at: VoiceBox::Ask {
                    ask: ask.id.clone(),
                    answer,
                },
                alfonso: Some(ask.agent.clone()),
                prefix: field.into(),
                field: field.into(),
            };
            crate::voice::scenes::show(s, spot, Some(crate::voice::scenes::recording()));
        });
        for width in [1080., 1018., 980., 830.] {
            rt.set_viewport((width, 960.), 2.);
            settle(&mut rt, 5);
            assert_fits(&rt, field, Some(&format!("{field}-send")));
        }
        for _ in 0..5 {
            press_with(
                &mut rt,
                if answer { Key::Left } else { Key::Right },
                Mods {
                    cmd: true,
                    alt: true,
                    ..Mods::default()
                },
            );
            settle(&mut rt, 3);
            assert_fits(&rt, field, Some(&format!("{field}-send")));
        }
        let strip = rect_of(&rt, &format!("{field}-voice")).unwrap();
        assert!(
            strip[2] < 160. && strip[3] > 28.,
            "expected a wrapped strip: {strip:?}"
        );
        let cancel = rect_of(&rt, &format!("{field}-voice-cancel")).unwrap();
        click(&mut rt, cancel);
        settle(&mut rt, 3);
        assert!(rect_of(&rt, &format!("{field}-voice")).is_none());
        assert!(rect_of(&rt, &format!("{field}-microphone")).is_some());
    }
    for room in [true, false] {
        let mut rt = window_of((420., 760.));
        rt.update(|s, _| {
            let recording = Some(crate::voice::scenes::recording());
            if room {
                crate::voice::scenes::room(s, recording);
            } else {
                crate::voice::scenes::chat(s, recording);
            }
        });
        settle(&mut rt, 5);
        if room {
            assert_fits(&rt, "room-2", Some("room-send"));
        } else {
            assert_fits(&rt, "chat-2", None);
        }
    }
}

#[test]
fn the_microphone_stands_beside_send_in_the_chat() {
    let (rt, _, pane) = chat();
    let microphone = microphone(&rt, pane).unwrap();
    let send = labelled(&rt, "Send").expect("Send");
    assert!(microphone[0] + microphone[2] <= send[0], "before Send");
    assert!(
        (microphone[1] + microphone[3] / 2. - (send[1] + send[3] / 2.)).abs() < 1.,
        "on Send's line"
    );
}
