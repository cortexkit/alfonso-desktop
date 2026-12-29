use std::time::Duration;

use super::engine::{
    Audio, Decision, Engine, Offer, Recognizer, Routed, before_recording, choose, offered,
};
use super::*;

fn heard_for(session: &mut Session, length: Duration) -> bool {
    session.heard(length, &[0.5])
}

#[test]
fn done_turns_a_recording_into_text_and_a_recording_under_half_a_second_is_dropped() {
    let mut short = Session::recording();
    heard_for(&mut short, Duration::from_millis(499));
    assert_eq!(short.done(), Done::Dropped);

    let mut spoken = Session::recording();
    heard_for(&mut spoken, SHORTEST);
    assert_eq!(spoken.done(), Done::Transcribe);
    assert_eq!(spoken.phase, Phase::Transcribing);
    // Done again while it turns into text does nothing.
    assert_eq!(spoken.done(), Done::Ignored);
}

#[test]
fn a_recording_stops_at_ten_minutes_and_waits_for_done() {
    let mut session = Session::recording();
    assert!(!heard_for(
        &mut session,
        LONGEST - Duration::from_millis(100)
    ));
    assert_eq!(session.phase, Phase::Recording);
    assert!(heard_for(&mut session, LONGEST + Duration::from_millis(40)));
    assert_eq!(session.phase, Phase::Stopped);
    assert_eq!(session.heard, LONGEST);
    // Audio that still arrives after the stop is not counted.
    assert!(!heard_for(&mut session, LONGEST + Duration::from_secs(1)));
    assert_eq!(session.heard, LONGEST);
    assert_eq!(clock(session.heard), "10:00");
    assert_eq!(session.done(), Done::Transcribe);
}

#[test]
fn the_strip_keeps_the_latest_levels() {
    let mut session = Session::recording();
    let levels: Vec<f32> = (0..BARS + 5).map(|i| i as f32 / 100.).collect();
    session.heard(Duration::from_secs(2), &levels);
    assert_eq!(session.levels.len(), BARS);
    assert_eq!(session.levels[0], 0.05);
    assert_eq!(*session.levels.last().unwrap(), (BARS + 4) as f32 / 100.);
}

#[test]
fn text_ends_the_session_and_anything_else_ends_in_the_strip() {
    let transcribing = || {
        let mut session = Session::recording();
        heard_for(&mut session, Duration::from_secs(3));
        session.done();
        session
    };
    let mut session = transcribing();
    assert_eq!(
        session.transcribed(Outcome::Text("  Open the project. \n".into())),
        Some("Open the project.".into())
    );

    let mut silent = transcribing();
    assert_eq!(silent.transcribed(Outcome::Text(" \n".into())), None);
    assert_eq!(silent.phase, Phase::Ended(End::NoSpeech));

    let mut failed = transcribing();
    assert_eq!(failed.transcribed(Outcome::Ended(End::Failed)), None);
    assert_eq!(failed.phase, Phase::Ended(End::Failed));
    // Try again sends the same recording again.
    assert!(failed.try_again());
    assert_eq!(failed.phase, Phase::Transcribing);

    // An answer after the person cancelled or tried again is not this one.
    let mut recording = Session::recording();
    assert_eq!(recording.transcribed(Outcome::Text("late".into())), None);
    assert_eq!(recording.phase, Phase::Recording);
}

#[test]
fn only_an_ending_that_kept_its_recording_can_be_tried_again() {
    for end in [End::Failed, End::NoEngine, End::NoSpeech] {
        let mut session = Session::refused(end.clone());
        assert!(session.try_again(), "{end:?}");
    }
    for end in [End::MicrophoneOff, End::SpeechOff] {
        let mut session = Session::refused(end.clone());
        assert!(!session.try_again(), "{end:?}");
        assert_eq!(session.phase, Phase::Ended(end));
    }
}

#[test]
fn each_phase_offers_its_buttons_and_the_permission_lines_open_settings_where_the_system_can() {
    use Control::*;
    let mac = System::Mac;
    assert_eq!(controls(&Phase::Recording, mac), [Cancel, Done]);
    assert_eq!(controls(&Phase::Stopped, mac), [Cancel, Done]);
    assert_eq!(controls(&Phase::Transcribing, mac), [Cancel]);
    for end in [End::Failed, End::NoEngine, End::NoSpeech] {
        assert_eq!(controls(&Phase::Ended(end), mac), [Discard, TryAgain]);
    }
    assert_eq!(
        controls(&Phase::Ended(End::MicrophoneOff), mac),
        [Discard, OpenSettings]
    );
    assert_eq!(
        controls(&Phase::Ended(End::SpeechOff), mac),
        [Discard, OpenSettings]
    );
    assert_eq!(
        controls(&Phase::Ended(End::MicrophoneOff), System::Windows),
        [Discard, OpenSettings]
    );
    assert_eq!(
        controls(&Phase::Ended(End::SpeechOff), System::Windows),
        [Discard]
    );
    assert_eq!(
        controls(&Phase::Ended(End::MicrophoneOff), System::Linux),
        [Discard]
    );
}

#[test]
fn return_is_done_while_recording_and_esc_cancels_or_discards() {
    use StripKey::*;
    assert_eq!(key(&Phase::Recording, Return), Some(Control::Done));
    assert_eq!(key(&Phase::Stopped, Return), Some(Control::Done));
    assert_eq!(key(&Phase::Recording, Escape), Some(Control::Cancel));
    assert_eq!(key(&Phase::Transcribing, Escape), Some(Control::Cancel));
    assert_eq!(key(&Phase::Transcribing, Return), None);
    assert_eq!(
        key(&Phase::Ended(End::Failed), Escape),
        Some(Control::Discard)
    );
    // Once it has ended, Return is the focused button's own.
    assert_eq!(key(&Phase::Ended(End::Failed), Return), None);
}

#[test]
fn the_permission_lines_name_each_systems_settings_and_read_as_settings_not_failures() {
    assert!(
        End::MicrophoneOff
            .words(true)
            .ends_with("in System Settings.")
    );
    assert!(
        End::MicrophoneOff
            .words(false)
            .ends_with("You can turn it on in Settings.")
    );
    assert!(!End::MicrophoneOff.is_failure());
    assert!(!End::SpeechOff.is_failure());
    assert!(End::Failed.is_failure());
    assert_eq!(
        End::Failed.words(true),
        "Couldn\u{2019}t turn the recording into text."
    );
}

#[test]
fn words_go_in_at_the_caret_after_a_space_when_the_text_before_needs_one() {
    assert_eq!(at_caret("", "Hello there"), "Hello there");
    assert_eq!(at_caret("Look at", "the file"), " the file");
    assert_eq!(at_caret("Look at ", "the file"), "the file");
    assert_eq!(at_caret("First line\n", "second"), "second");
    assert_eq!(at_caret("Done.", "Next"), " Next");
}

#[test]
fn the_time_reads_minutes_and_seconds() {
    assert_eq!(clock(Duration::ZERO), "0:00");
    assert_eq!(clock(Duration::from_millis(12_900)), "0:12");
    assert_eq!(clock(Duration::from_secs(61)), "1:01");
    assert_eq!(recording_spoken(Duration::from_secs(12)), "Recording, 0:12");
}

#[test]
fn levels_run_from_silence_to_full_scale_on_a_decibel_scale() {
    assert_eq!(level(&[]), 0.);
    assert_eq!(level(&[0; 160]), 0.);
    assert!((level(&[i16::MAX; 160]) - 1.).abs() < 0.001);
    // A tenth of full scale is 20 decibels below it: three fifths of the
    // way up.
    assert!((level(&[3277; 160]) - 0.6).abs() < 0.01);
    assert_eq!(bar_height(0.), 4.);
    assert_eq!(bar_height(1.), 24.);
}

#[test]
fn the_microphones_frames_become_mono_samples_at_sixteen_kilohertz() {
    // A second of 48 kHz stereo, left and right apart, makes a second of
    // 16 kHz mono at their mean.
    let mut resampler = Resampler::new(48_000, 2);
    let frames: Vec<f32> = (0..48_000).flat_map(|_| [0.5, 0.25]).collect();
    let mut out = Vec::new();
    resampler.push(&frames[..30_000], &mut out);
    resampler.push(&frames[30_000..], &mut out);
    assert_eq!(out.len(), 16_000);
    assert!(
        out.iter()
            .all(|sample| *sample == (0.375f64 * 32767.).round() as i16)
    );
    assert_eq!(length(out.len()), Duration::from_secs(1));

    // 44.1 kHz doesn't divide evenly and still keeps time.
    let mut resampler = Resampler::new(44_100, 1);
    let mut out = Vec::new();
    resampler.push(&vec![0.; 44_100], &mut out);
    assert_eq!(out.len(), 16_000);

    // A slower microphone repeats its samples.
    let mut resampler = Resampler::new(8_000, 1);
    let mut out = Vec::new();
    resampler.push(&[1., -1.], &mut out);
    assert_eq!(out, [32767, 32767, -32767, -32767]);
}

#[test]
fn a_recording_is_a_plain_wav_file_like_the_one_voice_and_media_takes() {
    use base64::Engine as _;
    let framed: serde_json::Value = serde_json::from_str(fixture!(
        "desktop-voice-message-v1/upload_append_framed.json"
    ))
    .unwrap();
    let sample = base64::engine::general_purpose::STANDARD
        .decode(framed["request"]["payload_b64"].as_str().unwrap())
        .unwrap();
    assert_eq!(wav(&[0, 1200, -1200, 0], 8_000), sample);
    // Ten minutes at this module's rate is the 19.2 MB routing sizes by.
    assert_eq!(wav(&[], SAMPLE_RATE).len(), 44);
    assert_eq!(recorded_length(&wav(&[], SAMPLE_RATE)), Duration::ZERO);
    let recording = wav(&vec![0; 16_400], SAMPLE_RATE);
    assert_eq!(recorded_length(&recording), Duration::from_millis(1025));
    assert_eq!(crate::wire::voice::longest_wav(), 44 + 19_200_000);
}

fn offer() -> Offer {
    Offer {
        records: true,
        recognizer: Recognizer::Absent,
        audio: None,
        routing_refused_at: None,
        now: 10_000_000,
    }
}

#[test]
fn the_microphone_shows_only_where_the_app_records_and_an_engine_could_transcribe() {
    let here = Offer {
        recognizer: Recognizer::Ready,
        ..offer()
    };
    assert!(offered(&here));
    // No recording here (Linux, or a bundle without its usage strings).
    assert!(!offered(&Offer {
        records: false,
        ..here
    }));
    // Without a recognizer here, only Voice & Media could, and only where
    // the Alfonso's privacy lets audio leave.
    assert!(!offered(&offer()));
    assert!(!offered(&Offer {
        audio: Some(Audio::StaysHere),
        ..offer()
    }));
    assert!(offered(&Offer {
        audio: Some(Audio::MayLeave),
        ..offer()
    }));
    // A recognizer the person turned off still shows it, to say so.
    assert!(offered(&Offer {
        recognizer: Recognizer::Refused,
        ..offer()
    }));
}

#[test]
fn routings_refusal_hides_a_microphone_only_voice_and_media_serves_for_an_hour() {
    let refused_at = offer().now;
    let remote = Offer {
        audio: Some(Audio::MayLeave),
        routing_refused_at: Some(refused_at),
        ..offer()
    };
    assert!(!offered(&remote));
    let almost = Offer {
        now: refused_at + ROUTING_REFUSAL_HIDES.as_millis() as i64 - 1,
        ..remote
    };
    assert!(!offered(&almost));
    let later = Offer {
        now: refused_at + ROUTING_REFUSAL_HIDES.as_millis() as i64,
        ..remote
    };
    assert!(offered(&later));
    // A recognizer here keeps it shown whatever routing says.
    assert!(offered(&Offer {
        recognizer: Recognizer::Ready,
        ..remote
    }));
}

#[test]
fn a_recognizer_turned_off_with_nothing_else_says_so_before_recording() {
    let off = Offer {
        recognizer: Recognizer::Refused,
        ..offer()
    };
    assert_eq!(before_recording(&off), Some(End::SpeechOff));
    assert_eq!(
        before_recording(&Offer {
            audio: Some(Audio::MayLeave),
            ..off
        }),
        None
    );
    assert_eq!(
        before_recording(&Offer {
            recognizer: Recognizer::Ready,
            ..offer()
        }),
        None
    );
}

#[test]
fn the_engine_is_routings_pick_and_this_computers_recognizer_while_routing_refuses() {
    use Recognizer::*;
    let decision = Decision {
        decision_id: "dec_1".into(),
        model: "gpt-transcribe".into(),
        module: Some("colliculus".into()),
        runs_here: None,
    };
    assert_eq!(
        choose(Routed::Remote(decision.clone()), Ready),
        Ok(Engine::Remote(decision.clone()))
    );
    assert_eq!(
        choose(Routed::Remote(decision.clone()), Absent),
        Ok(Engine::Remote(decision))
    );
    assert_eq!(choose(Routed::Local, Ready), Ok(Engine::Local));
    for routed in [Routed::NotOwned, Routed::NotAsked, Routed::Unreachable] {
        assert_eq!(
            choose(routed.clone(), Ready),
            Ok(Engine::Local),
            "{routed:?}"
        );
        assert_eq!(
            choose(routed.clone(), Refused),
            Err(End::SpeechOff),
            "{routed:?}"
        );
    }
    assert_eq!(choose(Routed::NotOwned, Absent), Err(End::NoEngine));
    assert_eq!(choose(Routed::NotAsked, Absent), Err(End::NoEngine));
    // Routing unreachable with nothing here: worth trying again.
    assert_eq!(choose(Routed::Unreachable, Absent), Err(End::Failed));
    assert_eq!(choose(Routed::NoRoute, Ready), Err(End::NoEngine));
    assert_eq!(choose(Routed::NoRoute, Refused), Err(End::SpeechOff));
    assert!(engine::refuses_desktop(&Routed::NotOwned));
    assert!(!engine::refuses_desktop(&Routed::NoRoute));
}
